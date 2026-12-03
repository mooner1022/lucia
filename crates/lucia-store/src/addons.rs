//! 애드온 설치본·설정·도구 등급(제안 `docs/proposals/addons.md`, 마이그레이션 0035).

use chrono::{DateTime, Utc};
use rusqlite::{OptionalExtension as _, params};

use crate::{Result, Store, parse_ts, ts};

/// 애드온 하나.
#[derive(Debug, Clone, PartialEq)]
pub struct AddonRow {
    pub id: String,
    pub enabled: bool,
    /// 설정 칸의 값(JSON 객체 글).
    pub settings: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// 설치한 판 하나.
#[derive(Debug, Clone, PartialEq)]
pub struct AddonVersion {
    pub addon_id: String,
    pub version: String,
    pub dir: String,
    pub hash: String,
    /// 선언(JSON 글).
    pub manifest: String,
    /// `review` | `active` | `previous` | `retired`.
    pub status: String,
    pub installed_at: DateTime<Utc>,
    pub reviewed_at: Option<DateTime<Utc>>,
}

/// 사용자가 확정한 도구 등급.
#[derive(Debug, Clone, PartialEq)]
pub struct AddonToolGrade {
    pub addon_id: String,
    pub name: String,
    pub decl_hash: String,
    /// `read` | `write` | `money` | `off`.
    pub grade: String,
    pub unattended: bool,
    /// 카드 없이 애드온의 한도 안에서 실행한다(쓰기·돈, 결정 0075).
    pub autonomous: bool,
    pub updated_at: DateTime<Utc>,
}

fn addon_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<AddonRow> {
    let created: String = r.get(3)?;
    let updated: String = r.get(4)?;
    Ok(AddonRow {
        id: r.get(0)?,
        enabled: r.get::<_, i64>(1)? != 0,
        settings: r.get(2)?,
        created_at: parse_ts(&created).unwrap_or_default(),
        updated_at: parse_ts(&updated).unwrap_or_default(),
    })
}

fn version_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<AddonVersion> {
    let installed: String = r.get(6)?;
    let reviewed: Option<String> = r.get(7)?;
    Ok(AddonVersion {
        addon_id: r.get(0)?,
        version: r.get(1)?,
        dir: r.get(2)?,
        hash: r.get(3)?,
        manifest: r.get(4)?,
        status: r.get(5)?,
        installed_at: parse_ts(&installed).unwrap_or_default(),
        reviewed_at: reviewed.and_then(|t| parse_ts(&t).ok()),
    })
}

fn grade_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<AddonToolGrade> {
    let updated: String = r.get(5)?;
    Ok(AddonToolGrade {
        addon_id: r.get(0)?,
        name: r.get(1)?,
        decl_hash: r.get(2)?,
        grade: r.get(3)?,
        unattended: r.get::<_, i64>(4)? != 0,
        autonomous: r.get::<_, i64>(6)? != 0,
        updated_at: parse_ts(&updated).unwrap_or_default(),
    })
}

const VERSION_COLUMNS: &str =
    "addon_id, version, dir, hash, manifest, status, installed_at, reviewed_at";

impl Store {
    /// 판 하나를 검토 대기로 넣는다. 애드온이 없으면 꺼진 채로 만든다. 같은 판이 이미 검토 대기면 바꾼다.
    /// 같은 판이 이미 쓰는 중(active·previous)이면 거절한다(판 번호를 올려서 설치한다).
    pub fn addon_install(
        &self,
        id: &str,
        version: &str,
        dir: &str,
        hash: &str,
        manifest: &str,
        now: DateTime<Utc>,
    ) -> Result<()> {
        let existing: Option<String> = self
            .conn
            .query_row(
                "SELECT status FROM addon_versions WHERE addon_id = ?1 AND version = ?2",
                params![id, version],
                |r| r.get(0),
            )
            .optional()?;
        if matches!(existing.as_deref(), Some("active" | "previous")) {
            return Err(crate::StoreError::Invalid(format!(
                "{id} {version}은(는) 이미 설치되어 쓰고 있다. 판 번호(version)를 올려서 설치한다"
            )));
        }
        self.conn.execute(
            "INSERT INTO addons (id, created_at, updated_at) VALUES (?1, ?2, ?2)
             ON CONFLICT (id) DO UPDATE SET updated_at = excluded.updated_at",
            params![id, ts(now)],
        )?;
        // 검토를 기다리는 다른 판은 하나만 둔다(새것이 옛것을 대신한다).
        self.conn.execute(
            "UPDATE addon_versions SET status = 'retired' WHERE addon_id = ?1 AND status = 'review' AND version <> ?2",
            params![id, version],
        )?;
        self.conn.execute(
            "INSERT INTO addon_versions (addon_id, version, dir, hash, manifest, status, installed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 'review', ?6)
             ON CONFLICT (addon_id, version) DO UPDATE SET dir = excluded.dir, hash = excluded.hash,
                 manifest = excluded.manifest, status = 'review', installed_at = excluded.installed_at,
                 reviewed_at = NULL",
            params![id, version, dir, hash, manifest, ts(now)],
        )?;
        Ok(())
    }

    pub fn addons(&self) -> Result<Vec<AddonRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, enabled, settings, created_at, updated_at FROM addons ORDER BY id",
        )?;
        let rows = stmt.query_map([], addon_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn addon(&self, id: &str) -> Result<Option<AddonRow>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id, enabled, settings, created_at, updated_at FROM addons WHERE id = ?1",
                [id],
                addon_row,
            )
            .optional()?)
    }

    /// 애드온의 판들(최근 설치 먼저). 치운 판(`retired`)은 뺀다.
    pub fn addon_versions(&self, id: &str) -> Result<Vec<AddonVersion>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {VERSION_COLUMNS} FROM addon_versions WHERE addon_id = ?1 AND status <> 'retired' ORDER BY installed_at DESC"
        ))?;
        let rows = stmt.query_map([id], version_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// 치운 판까지 모두(디렉터리 정리용).
    pub fn addon_retired_versions(&self) -> Result<Vec<AddonVersion>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {VERSION_COLUMNS} FROM addon_versions WHERE status = 'retired'"
        ))?;
        let rows = stmt.query_map([], version_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// 치운 판의 줄을 지운다(디렉터리를 지운 뒤).
    pub fn addon_forget_version(&self, id: &str, version: &str) -> Result<()> {
        self.conn.execute(
            "DELETE FROM addon_versions WHERE addon_id = ?1 AND version = ?2 AND status = 'retired'",
            params![id, version],
        )?;
        Ok(())
    }

    /// 상태로 판 하나.
    pub fn addon_version_in(&self, id: &str, status: &str) -> Result<Option<AddonVersion>> {
        Ok(self
            .conn
            .query_row(
                &format!(
                    "SELECT {VERSION_COLUMNS} FROM addon_versions WHERE addon_id = ?1 AND status = ?2 ORDER BY installed_at DESC LIMIT 1"
                ),
                params![id, status],
                version_row,
            )
            .optional()?)
    }

    /// 검토 대기 판을 쓰는 판으로 올린다. 쓰던 판은 바로 앞 판이 되고, 그 전의 앞 판은 치운다.
    pub fn addon_confirm(&self, id: &str, version: &str, now: DateTime<Utc>) -> Result<bool> {
        let tx = self.conn.unchecked_transaction()?;
        let waiting: Option<String> = tx
            .query_row(
                "SELECT status FROM addon_versions WHERE addon_id = ?1 AND version = ?2",
                params![id, version],
                |r| r.get(0),
            )
            .optional()?;
        if waiting.as_deref() != Some("review") {
            return Ok(false);
        }
        tx.execute(
            "UPDATE addon_versions SET status = 'retired' WHERE addon_id = ?1 AND status = 'previous'",
            [id],
        )?;
        tx.execute(
            "UPDATE addon_versions SET status = 'previous' WHERE addon_id = ?1 AND status = 'active'",
            [id],
        )?;
        tx.execute(
            "UPDATE addon_versions SET status = 'active', reviewed_at = ?3 WHERE addon_id = ?1 AND version = ?2",
            params![id, version, ts(now)],
        )?;
        tx.execute(
            "UPDATE addons SET updated_at = ?2 WHERE id = ?1",
            params![id, ts(now)],
        )?;
        tx.commit()?;
        Ok(true)
    }

    /// 검토 대기 판을 버린다(설치를 받지 않음).
    pub fn addon_reject(&self, id: &str, version: &str) -> Result<bool> {
        let n = self.conn.execute(
            "UPDATE addon_versions SET status = 'retired' WHERE addon_id = ?1 AND version = ?2 AND status = 'review'",
            params![id, version],
        )?;
        // 쓰는 판이 하나도 없는 애드온(첫 설치를 거절)은 남길 것이 없다.
        let any: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM addon_versions WHERE addon_id = ?1 AND status IN ('active', 'previous', 'review')",
            [id],
            |r| r.get(0),
        )?;
        if any == 0 {
            self.conn
                .execute("UPDATE addons SET enabled = 0 WHERE id = ?1", [id])?;
        }
        Ok(n > 0)
    }

    /// 바로 앞 판으로 되돌린다. 쓰던(새) 판은 치운다: 다시 쓰려면 다시 설치하고 검토한다.
    pub fn addon_rollback(&self, id: &str, now: DateTime<Utc>) -> Result<bool> {
        let tx = self.conn.unchecked_transaction()?;
        let has_prev: i64 = tx.query_row(
            "SELECT COUNT(*) FROM addon_versions WHERE addon_id = ?1 AND status = 'previous'",
            [id],
            |r| r.get(0),
        )?;
        if has_prev == 0 {
            return Ok(false);
        }
        tx.execute(
            "UPDATE addon_versions SET status = 'retired' WHERE addon_id = ?1 AND status = 'active'",
            [id],
        )?;
        tx.execute(
            "UPDATE addon_versions SET status = 'active' WHERE addon_id = ?1 AND status = 'previous'",
            [id],
        )?;
        tx.execute(
            "UPDATE addons SET updated_at = ?2 WHERE id = ?1",
            params![id, ts(now)],
        )?;
        tx.commit()?;
        Ok(true)
    }

    pub fn addon_set_enabled(&self, id: &str, enabled: bool, now: DateTime<Utc>) -> Result<bool> {
        let n = self.conn.execute(
            "UPDATE addons SET enabled = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, enabled as i64, ts(now)],
        )?;
        Ok(n > 0)
    }

    pub fn addon_set_settings(&self, id: &str, settings: &str, now: DateTime<Utc>) -> Result<bool> {
        let n = self.conn.execute(
            "UPDATE addons SET settings = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, settings, ts(now)],
        )?;
        Ok(n > 0)
    }

    pub fn addon_tool_grades(&self, id: &str) -> Result<Vec<AddonToolGrade>> {
        let mut stmt = self.conn.prepare(
            "SELECT addon_id, name, decl_hash, grade, unattended, updated_at, autonomous FROM addon_tool_grades WHERE addon_id = ?1 ORDER BY name",
        )?;
        let rows = stmt.query_map([id], grade_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn addon_set_tool_grade(
        &self,
        id: &str,
        name: &str,
        decl_hash: &str,
        grade: &str,
        unattended: bool,
        autonomous: bool,
        now: DateTime<Utc>,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO addon_tool_grades (addon_id, name, decl_hash, grade, unattended, updated_at, autonomous)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (addon_id, name) DO UPDATE SET decl_hash = excluded.decl_hash, grade = excluded.grade,
                 unattended = excluded.unattended, updated_at = excluded.updated_at, autonomous = excluded.autonomous",
            params![id, name, decl_hash, grade, unattended as i64, ts(now), autonomous as i64],
        )?;
        Ok(())
    }

    /// 애드온을 지운다(판·등급 줄도 함께). 디렉터리와 비밀은 데몬이 지운다.
    pub fn addon_remove(&self, id: &str) -> Result<Vec<AddonVersion>> {
        let versions = {
            let mut stmt = self.conn.prepare(&format!(
                "SELECT {VERSION_COLUMNS} FROM addon_versions WHERE addon_id = ?1"
            ))?;
            let rows = stmt.query_map([id], version_row)?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        self.conn
            .execute("DELETE FROM addon_tool_grades WHERE addon_id = ?1", [id])?;
        self.conn
            .execute("DELETE FROM addon_versions WHERE addon_id = ?1", [id])?;
        self.conn
            .execute("DELETE FROM addons WHERE id = ?1", [id])?;
        Ok(versions)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> DateTime<Utc> {
        "2026-11-27T01:00:00Z".parse().unwrap()
    }

    #[test]
    fn install_confirm_update_and_rollback() {
        let s = Store::open_in_memory().unwrap();
        s.addon_install("echo", "0.1.0", "/a/echo/0.1.0", "h1", "{}", now())
            .unwrap();
        let a = s.addon("echo").unwrap().unwrap();
        assert!(!a.enabled, "설치만으로는 켜지지 않는다");
        assert_eq!(s.addon_versions("echo").unwrap()[0].status, "review");
        assert!(s.addon_version_in("echo", "active").unwrap().is_none());

        assert!(s.addon_confirm("echo", "0.1.0", now()).unwrap());
        assert_eq!(
            s.addon_version_in("echo", "active")
                .unwrap()
                .unwrap()
                .version,
            "0.1.0"
        );
        assert!(
            s.addon_install("echo", "0.1.0", "/x", "h", "{}", now())
                .is_err(),
            "쓰는 판과 같은 번호는 다시 설치하지 않는다"
        );

        s.addon_install("echo", "0.2.0", "/a/echo/0.2.0", "h2", "{}", now())
            .unwrap();
        assert_eq!(
            s.addon_version_in("echo", "active")
                .unwrap()
                .unwrap()
                .version,
            "0.1.0",
            "검토 전에는 옛 판을 그대로 쓴다"
        );
        assert!(s.addon_confirm("echo", "0.2.0", now()).unwrap());
        assert_eq!(
            s.addon_version_in("echo", "previous")
                .unwrap()
                .unwrap()
                .version,
            "0.1.0"
        );

        assert!(s.addon_rollback("echo", now()).unwrap());
        assert_eq!(
            s.addon_version_in("echo", "active")
                .unwrap()
                .unwrap()
                .version,
            "0.1.0"
        );
        assert!(
            s.addon_version_in("echo", "previous").unwrap().is_none(),
            "되돌린 뒤의 새 판은 치운다(다시 쓰려면 다시 설치한다)"
        );
        assert!(!s.addon_rollback("echo", now()).unwrap());
        assert_eq!(s.addon_retired_versions().unwrap().len(), 1);
    }

    #[test]
    fn review_versions_replace_each_other_and_reject() {
        let s = Store::open_in_memory().unwrap();
        s.addon_install("t", "1", "/1", "h", "{}", now()).unwrap();
        s.addon_install("t", "2", "/2", "h", "{}", now()).unwrap();
        let v = s.addon_versions("t").unwrap();
        assert_eq!(v.len(), 1, "검토 대기는 하나만");
        assert_eq!(v[0].version, "2");
        assert!(s.addon_reject("t", "2").unwrap());
        assert!(s.addon_versions("t").unwrap().is_empty());
    }

    #[test]
    fn settings_enabled_grades_and_remove() {
        let s = Store::open_in_memory().unwrap();
        s.addon_install("t", "1", "/1", "h", "{}", now()).unwrap();
        assert!(s.addon_set_enabled("t", true, now()).unwrap());
        assert!(s.addon_set_settings("t", r#"{"a":1}"#, now()).unwrap());
        s.addon_set_tool_grade("t", "t.quote", "d1", "read", true, false, now())
            .unwrap();
        s.addon_set_tool_grade("t", "t.quote", "d2", "write", false, true, now())
            .unwrap();
        let g = s.addon_tool_grades("t").unwrap();
        assert_eq!(g.len(), 1);
        assert_eq!(
            (g[0].grade.as_str(), g[0].decl_hash.as_str()),
            ("write", "d2")
        );
        assert!(!g[0].unattended);
        assert!(g[0].autonomous);
        let a = s.addon("t").unwrap().unwrap();
        assert!(a.enabled && a.settings.contains("\"a\""));
        let removed = s.addon_remove("t").unwrap();
        assert_eq!(removed.len(), 1);
        assert!(s.addon("t").unwrap().is_none());
        assert!(s.addon_tool_grades("t").unwrap().is_empty());
    }
}
