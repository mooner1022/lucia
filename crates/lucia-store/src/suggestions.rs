//! 꿈의 제안(결정 0079 B3-나): 꿈이 스스로 고칠 수 없는 것을 사용자에게 묻는 줄. 판단(만들 조건, 진행이 하는 일)은
//! 데몬(`luciad::suggestions`)이 하고, 여기는 저장과 제안의 재료가 되는 조회만 한다.

use chrono::{DateTime, Utc};
use rusqlite::{OptionalExtension as _, params};
use serde_json::Value;

use crate::{Result, Store, StoreError, parse_opt_ts, parse_ts, ts};

/// 맞지 않은 반응 규칙: (열쇠, 규칙, 이름, 마지막으로 맞은 때).
pub type UnmatchedRule = (String, String, String, Option<DateTime<Utc>>);

/// 제안의 상태.
pub mod suggestion_status {
    pub const OPEN: &str = "open";
    /// 진행함(구조 제안은 [확인]도 이것).
    pub const DONE: &str = "done";
    /// 넘김.
    pub const SKIPPED: &str = "skipped";
    /// 열린 채 기한이 지남(무시로 센다).
    pub const EXPIRED: &str = "expired";
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct DreamSuggestion {
    pub id: i64,
    pub night: String,
    pub kind: String,
    pub key: String,
    pub title: String,
    pub detail: String,
    pub payload: Value,
    pub status: String,
    pub run_id: Option<String>,
    pub created_at: DateTime<Utc>,
    pub decided_at: Option<DateTime<Utc>>,
    pub decided_by: Option<String>,
    pub outcome_note: String,
}

/// 새 제안.
#[derive(Debug, Clone)]
pub struct NewSuggestion<'a> {
    pub night: &'a str,
    pub kind: &'a str,
    pub key: &'a str,
    pub title: &'a str,
    pub detail: &'a str,
    pub payload: &'a Value,
    pub run_id: Option<&'a str>,
}

const COLUMNS: &str = "id, night, kind, key, title, detail, payload, status, run_id, created_at, decided_at, decided_by, outcome_note";

type Raw = (
    i64,
    String,
    String,
    String,
    String,
    String,
    String,
    String,
    Option<String>,
    String,
    Option<String>,
    Option<String>,
    String,
);

fn raw(r: &rusqlite::Row<'_>) -> rusqlite::Result<Raw> {
    Ok((
        r.get(0)?,
        r.get(1)?,
        r.get(2)?,
        r.get(3)?,
        r.get(4)?,
        r.get(5)?,
        r.get(6)?,
        r.get(7)?,
        r.get(8)?,
        r.get(9)?,
        r.get(10)?,
        r.get(11)?,
        r.get(12)?,
    ))
}

fn suggestion(r: Raw) -> Result<DreamSuggestion> {
    Ok(DreamSuggestion {
        id: r.0,
        night: r.1,
        kind: r.2,
        key: r.3,
        title: r.4,
        detail: r.5,
        payload: serde_json::from_str(&r.6).unwrap_or(Value::Null),
        status: r.7,
        run_id: r.8,
        created_at: parse_ts(&r.9)?,
        decided_at: parse_opt_ts(r.10)?,
        decided_by: r.11,
        outcome_note: r.12,
    })
}

impl Store {
    fn suggestions_where(
        &self,
        sql: &str,
        args: &[&dyn rusqlite::ToSql],
    ) -> Result<Vec<DreamSuggestion>> {
        let mut stmt = self
            .conn
            .prepare(&format!("SELECT {COLUMNS} FROM dream_suggestions {sql}"))?;
        let rows = stmt.query_map(args, raw)?;
        rows.map(|r| suggestion(r?)).collect()
    }

    /// 제안을 적고 그 번호를 돌려준다.
    pub fn add_suggestion(&self, new: &NewSuggestion<'_>, now: DateTime<Utc>) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO dream_suggestions (night, kind, key, title, detail, payload, status, run_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'open', ?7, ?8)",
            params![
                new.night,
                new.kind,
                new.key,
                new.title,
                new.detail,
                new.payload.to_string(),
                new.run_id,
                ts(now)
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn suggestion(&self, id: i64) -> Result<Option<DreamSuggestion>> {
        self.conn
            .query_row(
                &format!("SELECT {COLUMNS} FROM dream_suggestions WHERE id = ?1"),
                [id],
                raw,
            )
            .optional()?
            .map(suggestion)
            .transpose()
    }

    /// 열린 제안(최근 것부터).
    pub fn open_suggestions(&self) -> Result<Vec<DreamSuggestion>> {
        self.suggestions_where("WHERE status = 'open' ORDER BY id DESC", &[])
    }

    /// `since` 뒤에 정해진 제안(최근 것부터, 200개까지).
    pub fn suggestions_decided_since(&self, since: DateTime<Utc>) -> Result<Vec<DreamSuggestion>> {
        self.suggestions_where(
            "WHERE status != 'open' AND decided_at >= ?1 ORDER BY decided_at DESC, id DESC LIMIT 200",
            &[&ts(since)],
        )
    }

    /// 그 밤에 만든 제안(만든 순서).
    pub fn suggestions_of_night(&self, night: &str) -> Result<Vec<DreamSuggestion>> {
        self.suggestions_where("WHERE night = ?1 ORDER BY id", &[&night])
    }

    /// `since` 뒤에 만든 제안(만든 순서).
    pub fn suggestions_created_since(&self, since: DateTime<Utc>) -> Result<Vec<DreamSuggestion>> {
        self.suggestions_where("WHERE created_at >= ?1 ORDER BY id", &[&ts(since)])
    }

    /// 같은 열쇠의 제안이 열려 있거나 `since` 뒤에 정해졌다(다시 만들지 않는다).
    pub fn suggestion_key_taken(&self, key: &str, since: DateTime<Utc>) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM dream_suggestions WHERE key = ?1
                 AND (status = 'open' OR decided_at >= ?2))",
            params![key, ts(since)],
            |r| r.get::<_, bool>(0),
        )?)
    }

    /// 열린 제안을 정한다(이미 정해졌으면 `false`).
    pub fn decide_suggestion(
        &self,
        id: i64,
        status: &str,
        by: &str,
        note: &str,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        if status == suggestion_status::OPEN {
            return Err(StoreError::Invalid("열린 상태로는 정하지 않는다".into()));
        }
        Ok(self.conn.execute(
            "UPDATE dream_suggestions SET status = ?2, decided_at = ?3, decided_by = ?4, outcome_note = ?5
             WHERE id = ?1 AND status = 'open'",
            params![id, status, ts(now), by, note],
        )? == 1)
    }

    /// `before` 전에 만든 열린 제안을 기한 지남으로 닫는다. 닫은 번호.
    pub fn expire_suggestions(
        &self,
        before: DateTime<Utc>,
        now: DateTime<Utc>,
    ) -> Result<Vec<i64>> {
        let mut stmt = self.conn.prepare(
            "SELECT id FROM dream_suggestions WHERE status = 'open' AND created_at < ?1 ORDER BY id",
        )?;
        let ids: Vec<i64> = stmt
            .query_map([ts(before)], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for id in &ids {
            self.conn.execute(
                "UPDATE dream_suggestions SET status = 'expired', decided_at = ?2, decided_by = 'daemon',
                    outcome_note = '기한 안에 정하지 않음' WHERE id = ?1 AND status = 'open'",
                params![id, ts(now)],
            )?;
        }
        Ok(ids)
    }

    // ---- 제안의 재료 ----

    /// 그 종류의 카드 가운데 `since` 뒤에 사람이 거절한 것(카드가 실제로 올라간 것만: 올리지 못해 닫힌 요청은 뺀다).
    /// (고정된 내용, 정한 때).
    pub fn denied_cards_since(
        &self,
        kind: &str,
        since: DateTime<Utc>,
    ) -> Result<Vec<(Value, DateTime<Utc>)>> {
        let mut stmt = self.conn.prepare(
            "SELECT payload, decided_at FROM approvals
             WHERE kind = ?1 AND status = 'denied' AND card_ref IS NOT NULL AND decided_at >= ?2
             ORDER BY decided_at",
        )?;
        let rows = stmt.query_map(params![kind, ts(since)], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        let mut out = Vec::new();
        for r in rows {
            let (payload, at) = r?;
            out.push((
                serde_json::from_str(&payload).unwrap_or(Value::Null),
                parse_ts(&at)?,
            ));
        }
        Ok(out)
    }

    /// 반응 규칙을 읽고, 있으면 맞은 때를 적는다(신호 거르기가 부른다).
    pub fn notice_rule_hit(&self, key: &str, now: DateTime<Utc>) -> Result<Option<String>> {
        let rule = self.notice_rule(key)?;
        if rule.is_some() {
            self.conn.execute(
                "UPDATE notice_rules SET last_matched_at = ?2 WHERE key = ?1",
                params![key, ts(now)],
            )?;
        }
        Ok(rule)
    }

    /// `before` 전에 만들었고 그 뒤로 맞은 적이 없는(또는 마지막으로 맞은 때가 `before` 전인) 규칙. (열쇠, 규칙, 이름,
    /// 마지막으로 맞은 때).
    pub fn unmatched_notice_rules(&self, before: DateTime<Utc>) -> Result<Vec<UnmatchedRule>> {
        let mut stmt = self.conn.prepare(
            "SELECT key, rule, label, last_matched_at FROM notice_rules
             WHERE created_at < ?1 AND (last_matched_at IS NULL OR last_matched_at < ?1)
             ORDER BY coalesce(last_matched_at, created_at) LIMIT 50",
        )?;
        let rows = stmt.query_map([ts(before)], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
            ))
        })?;
        let mut out = Vec::new();
        for r in rows {
            let (key, rule, label, at) = r?;
            out.push((key, rule, label, parse_opt_ts(at)?));
        }
        Ok(out)
    }
}

impl Store {
    /// 꿈 제안으로 내려놓은 목표를 되돌린다(되돌리기 장부, 결정 0079 B3-나). 내려놓음(abandoned)인 목표만, 그 뒤 고쳐지지
    /// 않았을 때만(`updated_at`이 내려놓은 때 그대로) 앞 상태로 연다. 하위 목표는 다시 열지 않는다.
    pub fn reopen_abandoned_goal(
        &self,
        id: &str,
        status: &str,
        closed_at: DateTime<Utc>,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        if !matches!(status, "active" | "waiting") {
            return Ok(false);
        }
        let n = self.conn.execute(
            "UPDATE goals SET status = ?2, updated_at = ?4, closed_at = NULL
             WHERE id = ?1 AND status = 'abandoned' AND updated_at = ?3",
            params![id, status, ts(closed_at), ts(now)],
        )?;
        Ok(n == 1)
    }
}

/// 묻기 카드에 사람이 한 답 하나: (틀 항목 id, 외부 글을 읽은 실행이 청했나, 승인 상태, 정한 때).
pub type AskDecision = (String, bool, String, DateTime<Utc>);

impl Store {
    /// 그 승인 종류의 꼬리표 달린 카드(사람 없는 실행이 청한 것) 가운데 `since` 뒤에 사람이 답한 것을 정한 때 순서로
    /// (틀 넓히기 제안의 재료, 결정 0079 B4). 승인(그 뒤 했든 못 했든: `approved`·`sent`·`failed`)과 거절(`denied`)만.
    /// 만료·대기는 사람이 답하지 않은 것이라 뺀다.
    pub fn ask_decisions_since(
        &self,
        kind: &str,
        since: DateTime<Utc>,
    ) -> Result<Vec<AskDecision>> {
        let mut stmt = self.conn.prepare(
            "SELECT c.item, c.tainted, a.status, a.decided_at FROM ask_cards c
             JOIN approvals a ON a.id = c.approval_id
             WHERE a.kind = ?1 AND a.decided_at >= ?2
               AND a.status IN ('approved', 'sent', 'failed', 'denied')
             ORDER BY a.decided_at, a.rowid",
        )?;
        let rows = stmt.query_map(params![kind, ts(since)], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, bool>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?;
        let mut out = Vec::new();
        for r in rows {
            let (item, tainted, status, at) = r?;
            out.push((item, tainted, status, parse_ts(&at)?));
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    fn at(s: &str) -> DateTime<Utc> {
        s.parse().unwrap()
    }

    #[test]
    fn suggestions_are_added_decided_expired_and_keyed() {
        let store = Store::open_in_memory().unwrap();
        let now = at("2026-12-02T19:40:00Z");
        let payload = serde_json::json!({ "goal": "goal-1" });
        let new = |key: &'static str| NewSuggestion {
            night: "2026-12-03",
            kind: "stalled_goal",
            key,
            title: "목표 정리",
            detail: "14일 동안 진행이 없다",
            payload: &payload,
            run_id: None,
        };
        let a = store.add_suggestion(&new("goal:goal-1"), now).unwrap();
        let b = store
            .add_suggestion(&new("goal:goal-2"), now - Duration::days(20))
            .unwrap();
        assert!(store.suggestion_key_taken("goal:goal-1", now).unwrap());
        assert!(!store.suggestion_key_taken("goal:goal-9", now).unwrap());
        assert_eq!(store.open_suggestions().unwrap().len(), 2);
        assert_eq!(store.suggestion(a).unwrap().unwrap().payload, payload);
        // 기한: 14일 전보다 먼저 만든 열린 제안만.
        assert_eq!(
            store
                .expire_suggestions(now - Duration::days(14), now)
                .unwrap(),
            [b]
        );
        assert!(
            store
                .decide_suggestion(a, suggestion_status::DONE, "admin", "닫았다", now)
                .unwrap()
        );
        assert!(
            !store
                .decide_suggestion(a, suggestion_status::SKIPPED, "admin", "", now)
                .unwrap(),
            "이미 정해졌다"
        );
        assert!(
            store
                .decide_suggestion(a, suggestion_status::OPEN, "admin", "", now)
                .is_err()
        );
        let decided = store
            .suggestions_decided_since(now - Duration::days(30))
            .unwrap();
        assert_eq!(decided.len(), 2);
        // 같은 때에 정해지면 나중 ID가 먼저(b는 기한으로 데몬이 닫았다).
        assert_eq!(decided[0].decided_by.as_deref(), Some("daemon"));
        assert_eq!(decided[1].id, a);
        assert_eq!(decided[1].decided_by.as_deref(), Some("admin"));
        // 정해진 지 30일 안이면 같은 열쇠를 다시 만들지 않는다.
        assert!(
            store
                .suggestion_key_taken("goal:goal-1", now - Duration::days(30))
                .unwrap()
        );
        assert!(
            !store
                .suggestion_key_taken("goal:goal-1", now + Duration::days(1))
                .unwrap()
        );
        assert_eq!(store.suggestions_of_night("2026-12-03").unwrap().len(), 2);
    }

    #[test]
    fn rule_hits_are_tracked() {
        let store = Store::open_in_memory().unwrap();
        let now = at("2026-12-02T19:40:00Z");
        store
            .set_notice_rule("a@x.com", "mute", "A", now - Duration::days(400))
            .unwrap();
        store
            .set_notice_rule("b@x.com", "mute", "B", now - Duration::days(400))
            .unwrap();
        assert_eq!(
            store
                .notice_rule_hit("a@x.com", now - Duration::days(2))
                .unwrap()
                .as_deref(),
            Some("mute")
        );
        assert_eq!(store.notice_rule_hit("c@x.com", now).unwrap(), None);
        let old = store
            .unmatched_notice_rules(now - Duration::days(365))
            .unwrap();
        assert_eq!(old.len(), 1);
        assert_eq!(old[0].0, "b@x.com");
    }
}
