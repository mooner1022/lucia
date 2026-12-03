//! 세션 지키기의 기록(결정 0080 C3): 계정마다 세션 쿠키 수명, 갈무리·되살리기의 때와 개수, 밤의 로그인 점검 결과.
//!
//! 쿠키의 값도 이름도 여기 두지 않는다. 갈무리한 쿠키는 호스트의 자격 증명 파일에만 있고, 여기는 화면에
//! 보일 사실(언제, 몇 개)만 남긴다.

use chrono::{DateTime, Utc};
use rusqlite::{OptionalExtension as _, params};

use crate::{Result, Store, StoreError, parse_opt_ts, ts};

/// 세션 쿠키 수명으로 고를 수 있는 날 수의 끝 [제안].
pub const KEEP_DAYS_MAX: u32 = 90;
const NOTE_MAX: usize = 200;

/// 밤의 로그인 점검이 계정 하나에 낸 결과.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionCheck {
    /// 아직 본 적이 없다.
    None,
    /// 로그인이 살아 있었다.
    Alive,
    /// 풀려 있어서 저장된 로그인으로 다시 로그인했다.
    Relogin,
    /// 풀려 있다(다시 로그인하지 않았거나 할 수 없었다).
    Expired,
    /// 사람이 풀어야 하는 단계가 남았다.
    NeedsHuman,
    /// 저장된 로그인이 거절됐다(사람이 로그인할 때까지 다시 시도하지 않는다).
    Rejected,
    /// 보지 못했다(브라우저 오류 등).
    Failed,
    /// 이번에는 건너뛰었다.
    Skipped,
}

impl SessionCheck {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "",
            Self::Alive => "alive",
            Self::Relogin => "relogin",
            Self::Expired => "expired",
            Self::NeedsHuman => "needs_human",
            Self::Rejected => "rejected",
            Self::Failed => "failed",
            Self::Skipped => "skipped",
        }
    }

    fn parse(s: &str) -> Self {
        match s {
            "alive" => Self::Alive,
            "relogin" => Self::Relogin,
            "expired" => Self::Expired,
            "needs_human" => Self::NeedsHuman,
            "rejected" => Self::Rejected,
            "failed" => Self::Failed,
            "skipped" => Self::Skipped,
            _ => Self::None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SiteSession {
    pub account: String,
    /// 세션 쿠키 수명(날 수). `None`이면 기본값.
    pub keep_days: Option<u32>,
    pub stashed_at: Option<DateTime<Utc>>,
    pub stash_count: u32,
    pub restored_at: Option<DateTime<Utc>>,
    pub restore_count: u32,
    pub checked_at: Option<DateTime<Utc>>,
    pub check: SessionCheck,
    pub check_note: String,
}

const COLUMNS: &str = "account, keep_days, stashed_at, stash_count, restored_at, restore_count, checked_at, check_result, check_note";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<SiteSession> {
    let bad = |i: usize, e: StoreError| {
        rusqlite::Error::FromSqlConversionFailure(
            i,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::other(e.to_string())),
        )
    };
    let check: String = r.get(7)?;
    Ok(SiteSession {
        account: r.get(0)?,
        keep_days: r.get(1)?,
        stashed_at: parse_opt_ts(r.get(2)?).map_err(|e| bad(2, e))?,
        stash_count: r.get(3)?,
        restored_at: parse_opt_ts(r.get(4)?).map_err(|e| bad(4, e))?,
        restore_count: r.get(5)?,
        checked_at: parse_opt_ts(r.get(6)?).map_err(|e| bad(6, e))?,
        check: SessionCheck::parse(&check),
        check_note: r.get(8)?,
    })
}

impl Store {
    pub fn site_sessions(&self) -> Result<Vec<SiteSession>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM site_sessions ORDER BY account"
        ))?;
        let rows = stmt.query_map([], row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn site_session(&self, account: &str) -> Result<Option<SiteSession>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {COLUMNS} FROM site_sessions WHERE account = ?1"),
                [account],
                row,
            )
            .optional()?)
    }

    fn touch_site_session(&self, account: &str, now: DateTime<Utc>) -> Result<()> {
        self.conn.execute(
            "INSERT INTO site_sessions (account, updated_at) VALUES (?1, ?2)
             ON CONFLICT (account) DO UPDATE SET updated_at = excluded.updated_at",
            params![account, ts(now)],
        )?;
        Ok(())
    }

    /// 세션 쿠키 수명(날 수)을 정한다. `None`이면 기본값으로 돌린다.
    pub fn set_site_session_keep(
        &self,
        account: &str,
        days: Option<u32>,
        now: DateTime<Utc>,
    ) -> Result<()> {
        if days.is_some_and(|d| d == 0 || d > KEEP_DAYS_MAX) {
            return Err(StoreError::Invalid(format!(
                "세션 쿠키 수명은 1일에서 {KEEP_DAYS_MAX}일까지다"
            )));
        }
        self.touch_site_session(account, now)?;
        self.conn.execute(
            "UPDATE site_sessions SET keep_days = ?2 WHERE account = ?1",
            params![account, days],
        )?;
        Ok(())
    }

    /// 쿠키를 갈무리했다(개수와 때만 적는다).
    pub fn note_site_stash(&self, account: &str, count: u32, now: DateTime<Utc>) -> Result<()> {
        self.touch_site_session(account, now)?;
        self.conn.execute(
            "UPDATE site_sessions SET stashed_at = ?2, stash_count = ?3 WHERE account = ?1",
            params![account, ts(now), count],
        )?;
        Ok(())
    }

    /// 갈무리를 지웠다. 있던 것을 지웠으면 `true`.
    pub fn clear_site_stash(&self, account: &str, now: DateTime<Utc>) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE site_sessions SET stashed_at = NULL, stash_count = 0, updated_at = ?2 WHERE account = ?1 AND stashed_at IS NOT NULL",
            params![account, ts(now)],
        )? > 0)
    }

    /// 갈무리한 쿠키를 브라우저에 되살렸다.
    pub fn note_site_restore(&self, account: &str, count: u32, now: DateTime<Utc>) -> Result<()> {
        self.touch_site_session(account, now)?;
        self.conn.execute(
            "UPDATE site_sessions SET restored_at = ?2, restore_count = ?3 WHERE account = ?1",
            params![account, ts(now), count],
        )?;
        Ok(())
    }

    /// 밤의 로그인 점검 결과를 적는다.
    pub fn note_site_check(
        &self,
        account: &str,
        check: SessionCheck,
        note: &str,
        now: DateTime<Utc>,
    ) -> Result<()> {
        let note: String = note.chars().take(NOTE_MAX).collect();
        self.touch_site_session(account, now)?;
        self.conn.execute(
            "UPDATE site_sessions SET checked_at = ?2, check_result = ?3, check_note = ?4 WHERE account = ?1",
            params![account, ts(now), check.as_str(), note],
        )?;
        Ok(())
    }

    /// 계정을 잊을 때 그 줄을 지운다.
    pub fn delete_site_session(&self, account: &str) -> Result<bool> {
        Ok(self
            .conn
            .execute("DELETE FROM site_sessions WHERE account = ?1", [account])?
            > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::at;

    #[test]
    fn sessions_keep_lifetime_stash_restore_and_check() {
        let s = Store::open_in_memory().unwrap();
        assert!(s.site_sessions().unwrap().is_empty());
        assert!(s.site_session("lms.example.org").unwrap().is_none());

        s.set_site_session_keep("lms.example.org", Some(30), at(9, 0))
            .unwrap();
        s.note_site_stash("lms.example.org", 12, at(9, 5)).unwrap();
        s.note_site_restore("lms.example.org", 5, at(9, 10))
            .unwrap();
        s.note_site_check(
            "lms.example.org",
            SessionCheck::Relogin,
            "다시 로그인함",
            at(9, 20),
        )
        .unwrap();
        let got = s.site_session("lms.example.org").unwrap().unwrap();
        assert_eq!(got.keep_days, Some(30));
        assert_eq!(got.stashed_at, Some(at(9, 5)));
        assert_eq!(got.stash_count, 12);
        assert_eq!(got.restored_at, Some(at(9, 10)));
        assert_eq!(got.restore_count, 5);
        assert_eq!(got.checked_at, Some(at(9, 20)));
        assert_eq!(got.check, SessionCheck::Relogin);
        assert_eq!(got.check_note, "다시 로그인함");

        // 수명을 기본값으로 돌려도 다른 칸은 그대로다.
        s.set_site_session_keep("lms.example.org", None, at(9, 30))
            .unwrap();
        let got = s.site_session("lms.example.org").unwrap().unwrap();
        assert_eq!(got.keep_days, None);
        assert_eq!(got.stash_count, 12);

        // 갈무리를 지우면 때와 개수가 비고, 두 번째는 지울 것이 없다.
        assert!(s.clear_site_stash("lms.example.org", at(9, 40)).unwrap());
        assert!(!s.clear_site_stash("lms.example.org", at(9, 41)).unwrap());
        let got = s.site_session("lms.example.org").unwrap().unwrap();
        assert_eq!(got.stashed_at, None);
        assert_eq!(got.stash_count, 0);
        assert_eq!(got.check, SessionCheck::Relogin);

        assert!(s.delete_site_session("lms.example.org").unwrap());
        assert!(!s.delete_site_session("lms.example.org").unwrap());
        assert!(s.site_sessions().unwrap().is_empty());
    }

    #[test]
    fn lifetime_is_bounded_and_notes_are_cut() {
        let s = Store::open_in_memory().unwrap();
        for bad in [0, KEEP_DAYS_MAX + 1] {
            assert!(matches!(
                s.set_site_session_keep("a.example.com", Some(bad), at(9, 0)),
                Err(StoreError::Invalid(_))
            ));
        }
        assert!(s.site_session("a.example.com").unwrap().is_none());
        s.set_site_session_keep("a.example.com", Some(KEEP_DAYS_MAX), at(9, 0))
            .unwrap();
        s.note_site_check(
            "a.example.com",
            SessionCheck::Failed,
            &"가".repeat(500),
            at(9, 1),
        )
        .unwrap();
        let got = s.site_session("a.example.com").unwrap().unwrap();
        assert_eq!(got.check_note.chars().count(), 200);
        // 모르는 결과 글은 "본 적 없음"으로 읽는다.
        assert_eq!(SessionCheck::parse("whatever"), SessionCheck::None);
        for c in [
            SessionCheck::Alive,
            SessionCheck::Relogin,
            SessionCheck::Expired,
            SessionCheck::NeedsHuman,
            SessionCheck::Rejected,
            SessionCheck::Failed,
            SessionCheck::Skipped,
        ] {
            assert_eq!(SessionCheck::parse(c.as_str()), c);
        }
    }
}
