//! 묻기(결정 0078 A3): 사람 없는 실행이 올린 확인 카드의 꼬리표와 거절 기억. 판단은 데몬(`luciad::asks`)이 하고,
//! 여기는 저장만 한다.
//!
//! - 꼬리표(`ask_cards`)는 승인 요청 하나에 한 줄이다: 틀의 항목, 같은 종류 열쇠, 예산을 세는 단위, 올린 때·미룬 때.
//! - 거절(`ask_refusals`)은 지워도 줄이 남는다(`cleared_at`).

use chrono::{DateTime, Utc};
use rusqlite::{OptionalExtension as _, params};

use crate::{Result, Store, parse_opt_ts, parse_ts, ts};

/// 거절 요약 길이 상한(글자).
pub const ASK_SUMMARY_MAX: usize = 300;

/// 새 꼬리표.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewAskCard<'a> {
    pub approval_id: &'a str,
    pub item: &'a str,
    pub key: &'a str,
    pub tool: &'a str,
    pub scope: &'a str,
    pub run_id: Option<&'a str>,
    pub tainted: bool,
    /// 예산을 넘어 미룬다(카드로 올리지 않는다).
    pub deferred: bool,
}

/// 사람 없는 실행이 올린 확인 카드의 꼬리표.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct AskCard {
    pub approval_id: String,
    pub item: String,
    pub key: String,
    pub tool: String,
    pub scope: String,
    pub run_id: Option<String>,
    pub tainted: bool,
    pub asked_at: Option<DateTime<Utc>>,
    pub deferred_at: Option<DateTime<Utc>>,
    pub reported_at: Option<DateTime<Utc>>,
}

impl AskCard {
    /// 예산을 넘어 미뤄 두고 아직 카드로 올리지 않았다.
    pub fn deferred(&self) -> bool {
        self.asked_at.is_none()
    }
}

/// 거절 하나.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct AskRefusal {
    pub id: i64,
    pub at: DateTime<Utc>,
    pub item: String,
    pub tool: String,
    pub key: String,
    pub summary: String,
    pub run_id: Option<String>,
    pub card_id: Option<String>,
    pub cleared_at: Option<DateTime<Utc>>,
}

/// 새 거절.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewAskRefusal<'a> {
    pub item: &'a str,
    pub tool: &'a str,
    pub key: &'a str,
    pub summary: &'a str,
    pub run_id: Option<&'a str>,
    pub card_id: Option<&'a str>,
}

const CARD_COLUMNS: &str = "c.approval_id, c.item, c.key, c.tool, c.scope, c.run_id, c.tainted, c.asked_at, \
                            c.deferred_at, c.reported_at";

type CardRaw = (
    String,
    String,
    String,
    String,
    String,
    Option<String>,
    i64,
    Option<String>,
    Option<String>,
    Option<String>,
);

fn card_raw(r: &rusqlite::Row<'_>) -> rusqlite::Result<CardRaw> {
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
    ))
}

fn card(r: CardRaw) -> Result<AskCard> {
    Ok(AskCard {
        approval_id: r.0,
        item: r.1,
        key: r.2,
        tool: r.3,
        scope: r.4,
        run_id: r.5,
        tainted: r.6 != 0,
        asked_at: parse_opt_ts(r.7)?,
        deferred_at: parse_opt_ts(r.8)?,
        reported_at: parse_opt_ts(r.9)?,
    })
}

const REFUSAL_COLUMNS: &str = "id, at, item, tool, key, summary, run_id, card_id, cleared_at";

type RefusalRaw = (
    i64,
    String,
    String,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
);

fn refusal_raw(r: &rusqlite::Row<'_>) -> rusqlite::Result<RefusalRaw> {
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
    ))
}

fn refusal(r: RefusalRaw) -> Result<AskRefusal> {
    Ok(AskRefusal {
        id: r.0,
        at: parse_ts(&r.1)?,
        item: r.2,
        tool: r.3,
        key: r.4,
        summary: r.5,
        run_id: r.6,
        card_id: r.7,
        cleared_at: parse_opt_ts(r.8)?,
    })
}

impl Store {
    /// 꼬리표를 붙인다. 미루지 않으면 지금 올린 것으로(예산에 센다) 적는다.
    pub fn add_ask_card(&self, new: &NewAskCard<'_>, now: DateTime<Utc>) -> Result<()> {
        let (asked, deferred) = if new.deferred {
            (None, Some(ts(now)))
        } else {
            (Some(ts(now)), None)
        };
        self.conn.execute(
            "INSERT INTO ask_cards (approval_id, item, key, tool, scope, run_id, tainted, asked_at, deferred_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                new.approval_id,
                new.item,
                new.key,
                new.tool,
                new.scope,
                new.run_id,
                i64::from(new.tainted),
                asked,
                deferred
            ],
        )?;
        Ok(())
    }

    /// 승인 요청의 꼬리표(사람 없는 실행의 확인 카드가 아니면 `None`).
    pub fn ask_card(&self, approval_id: &str) -> Result<Option<AskCard>> {
        self.conn
            .query_row(
                &format!("SELECT {CARD_COLUMNS} FROM ask_cards c WHERE c.approval_id = ?1"),
                [approval_id],
                card_raw,
            )
            .optional()?
            .map(card)
            .transpose()
    }

    /// `since` 뒤로 카드로 올린(하루 예산에 센) 수.
    pub fn asks_asked_since(&self, since: DateTime<Utc>) -> Result<usize> {
        let n: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM ask_cards WHERE asked_at >= ?1",
            [ts(since)],
            |r| r.get(0),
        )?;
        Ok(n as usize)
    }

    /// 이 단위(작업·실행)가 카드로 올린 수(미룬 것은 세지 않는다).
    pub fn asks_asked_in_scope(&self, scope: &str) -> Result<usize> {
        let n: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM ask_cards WHERE scope = ?1 AND asked_at IS NOT NULL",
            [scope],
            |r| r.get(0),
        )?;
        Ok(n as usize)
    }

    /// 같은 `(item, key)`로 기다리는(답이 오지 않은) 카드. 미룬 것도 기다리는 것이다.
    pub fn ask_pending_same(&self, item: &str, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT c.approval_id FROM ask_cards c JOIN approvals a ON a.id = c.approval_id
                 WHERE c.item = ?1 AND c.key = ?2 AND a.status = 'pending'
                 ORDER BY a.requested_at LIMIT 1",
                params![item, key],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// 답을 기다리는 꼬리표(미룬 것 포함), 청한 때 순서로.
    pub fn asks_pending(&self) -> Result<Vec<AskCard>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {CARD_COLUMNS} FROM ask_cards c JOIN approvals a ON a.id = c.approval_id
             WHERE a.status = 'pending' ORDER BY a.requested_at, a.rowid"
        ))?;
        let rows = stmt.query_map([], card_raw)?;
        rows.map(|r| card(r?)).collect()
    }

    /// 예산을 넘어 미뤄 두고 아직 올리지 않은 것, 미룬 때 순서로(오래된 것부터).
    pub fn asks_deferred(&self) -> Result<Vec<AskCard>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {CARD_COLUMNS} FROM ask_cards c JOIN approvals a ON a.id = c.approval_id
             WHERE a.status = 'pending' AND c.asked_at IS NULL
             ORDER BY c.deferred_at, a.requested_at, a.rowid"
        ))?;
        let rows = stmt.query_map([], card_raw)?;
        rows.map(|r| card(r?)).collect()
    }

    /// 미뤄 둔 것을 지금 카드로 올린다고 적는다(오늘 예산에 센다). 이미 올렸으면 `false`.
    pub fn release_ask(&self, approval_id: &str, now: DateTime<Utc>) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE ask_cards SET asked_at = ?2 WHERE approval_id = ?1 AND asked_at IS NULL",
            params![approval_id, ts(now)],
        )? == 1)
    }

    /// 기다리는 승인 요청의 만료를 늦춘다(이미 그보다 늦으면 그대로). 늦췄으면 `true`.
    pub fn extend_approval_expiry(&self, approval_id: &str, at: DateTime<Utc>) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE approvals SET expires_at = ?2
             WHERE id = ?1 AND status = 'pending' AND expires_at < ?2",
            params![approval_id, ts(at)],
        )? == 1)
    }

    /// 이 단위(작업)가 카드로 올리고 아직 답이 오지 않은 수(예산을 넘어 미룬 것은 빼고: 그것을 기다리며 서지 않는다).
    pub fn asks_open_in_scope(&self, scope: &str) -> Result<usize> {
        let n: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM ask_cards c JOIN approvals a ON a.id = c.approval_id
             WHERE c.scope = ?1 AND a.status = 'pending' AND c.asked_at IS NOT NULL",
            [scope],
            |r| r.get(0),
        )?;
        Ok(n as usize)
    }

    /// 이 단위(작업)가 카드로 올리고 아직 답이 오지 않은 승인 id들(미룬 것은 빼고), 청한 때 순서로.
    pub fn asks_open_ids_in_scope(&self, scope: &str) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT c.approval_id FROM ask_cards c JOIN approvals a ON a.id = c.approval_id
             WHERE c.scope = ?1 AND a.status = 'pending' AND c.asked_at IS NOT NULL
             ORDER BY a.requested_at, a.rowid",
        )?;
        let rows = stmt.query_map([scope], |r| r.get::<_, String>(0))?;
        rows.map(|r| Ok(r?)).collect()
    }

    /// 이 단위(작업)가 올렸고 답(승인·거절·만료)이 왔지만 아직 그 작업에 알리지 않은 꼬리표, 청한 때 순서로.
    pub fn asks_unreported_in_scope(&self, scope: &str) -> Result<Vec<AskCard>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {CARD_COLUMNS} FROM ask_cards c JOIN approvals a ON a.id = c.approval_id
             WHERE c.scope = ?1 AND a.status != 'pending' AND c.reported_at IS NULL
             ORDER BY a.requested_at, a.rowid"
        ))?;
        let rows = stmt.query_map([scope], card_raw)?;
        rows.map(|r| card(r?)).collect()
    }

    /// 결과를 작업에 알렸다고 적는다.
    pub fn mark_ask_reported(&self, approval_id: &str, now: DateTime<Utc>) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE ask_cards SET reported_at = ?2 WHERE approval_id = ?1 AND reported_at IS NULL",
            params![approval_id, ts(now)],
        )? == 1)
    }

    /// 거절을 적고 그 번호를 돌려준다.
    pub fn add_ask_refusal(&self, new: &NewAskRefusal<'_>, now: DateTime<Utc>) -> Result<i64> {
        let summary: String = new.summary.chars().take(ASK_SUMMARY_MAX).collect();
        self.conn.execute(
            "INSERT INTO ask_refusals (at, item, tool, key, summary, run_id, card_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                ts(now),
                new.item,
                new.tool,
                new.key,
                summary,
                new.run_id,
                new.card_id
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// `since` 뒤로 같은 `(item, key)`를 거절했고 지우지 않은 것(가장 최근 것).
    pub fn ask_refused_since(
        &self,
        item: &str,
        key: &str,
        since: DateTime<Utc>,
    ) -> Result<Option<AskRefusal>> {
        self.conn
            .query_row(
                &format!(
                    "SELECT {REFUSAL_COLUMNS} FROM ask_refusals
                     WHERE item = ?1 AND key = ?2 AND at >= ?3 AND cleared_at IS NULL
                     ORDER BY at DESC, id DESC LIMIT 1"
                ),
                params![item, key, ts(since)],
                refusal_raw,
            )
            .optional()?
            .map(refusal)
            .transpose()
    }

    /// 최근 거절(지운 것 포함), 최근 것부터.
    pub fn ask_refusals(&self, limit: usize) -> Result<Vec<AskRefusal>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {REFUSAL_COLUMNS} FROM ask_refusals ORDER BY at DESC, id DESC LIMIT ?1"
        ))?;
        let rows = stmt.query_map([limit as i64], refusal_raw)?;
        rows.map(|r| refusal(r?)).collect()
    }

    /// `since` 뒤로 적은 거절(꿈의 평가 재료), 오래된 것부터.
    pub fn ask_refusals_since(&self, since: DateTime<Utc>) -> Result<Vec<AskRefusal>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {REFUSAL_COLUMNS} FROM ask_refusals WHERE at >= ?1 ORDER BY at, id"
        ))?;
        let rows = stmt.query_map([ts(since)], refusal_raw)?;
        rows.map(|r| refusal(r?)).collect()
    }

    pub fn ask_refusal(&self, id: i64) -> Result<Option<AskRefusal>> {
        self.conn
            .query_row(
                &format!("SELECT {REFUSAL_COLUMNS} FROM ask_refusals WHERE id = ?1"),
                [id],
                refusal_raw,
            )
            .optional()?
            .map(refusal)
            .transpose()
    }

    /// 거절을 지운다(다시 물어도 된다). 줄은 남는다. 이미 지웠거나 없으면 `false`.
    pub fn clear_ask_refusal(&self, id: i64, now: DateTime<Utc>) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE ask_refusals SET cleared_at = ?2 WHERE id = ?1 AND cleared_at IS NULL",
            params![id, ts(now)],
        )? == 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NewApproval;
    use crate::test_util::at;

    fn approval(store: &Store, id: &str, now: DateTime<Utc>) {
        store
            .create_approval(
                &NewApproval {
                    id: id.into(),
                    kind: "bounds_ask".into(),
                    payload: serde_json::json!({}),
                    summary: format!("묻기 {id}"),
                    run_id: Some("briefing-1".into()),
                    expires_at: now + chrono::Duration::hours(12),
                },
                now,
            )
            .unwrap();
    }

    fn tag(store: &Store, id: &str, key: &str, scope: &str, deferred: bool, now: DateTime<Utc>) {
        approval(store, id, now);
        store
            .add_ask_card(
                &NewAskCard {
                    approval_id: id,
                    item: "goal_create",
                    key,
                    tool: "goal_create",
                    scope,
                    run_id: Some("briefing-1"),
                    tainted: false,
                    deferred,
                },
                now,
            )
            .unwrap();
    }

    #[test]
    fn cards_count_by_day_and_scope_and_deferred_ones_wait_their_turn() {
        let store = Store::open_in_memory().unwrap();
        tag(&store, "a1", "k1", "briefing-1", false, at(9, 0));
        tag(&store, "a2", "k2", "briefing-1", false, at(9, 1));
        tag(&store, "a3", "k3", "task-x", true, at(9, 2));
        tag(&store, "a4", "k4", "task-x", true, at(9, 3));
        assert_eq!(store.asks_asked_since(at(0, 0)).unwrap(), 2);
        assert_eq!(store.asks_asked_since(at(9, 1)).unwrap(), 1);
        assert_eq!(store.asks_asked_in_scope("briefing-1").unwrap(), 2);
        assert_eq!(store.asks_asked_in_scope("task-x").unwrap(), 0);
        assert_eq!(
            store.asks_open_in_scope("task-x").unwrap(),
            0,
            "미룬 것은 기다리지 않는다"
        );
        let deferred = store.asks_deferred().unwrap();
        assert_eq!(
            deferred
                .iter()
                .map(|c| c.approval_id.as_str())
                .collect::<Vec<_>>(),
            ["a3", "a4"],
            "오래된 것부터"
        );
        assert!(deferred[0].deferred());
        assert_eq!(store.asks_pending().unwrap().len(), 4);
        assert_eq!(
            store
                .ask_pending_same("goal_create", "k3")
                .unwrap()
                .as_deref(),
            Some("a3")
        );
        assert!(store.release_ask("a3", at(10, 0)).unwrap());
        assert!(!store.release_ask("a3", at(10, 1)).unwrap(), "한 번만");
        assert_eq!(store.asks_asked_since(at(9, 30)).unwrap(), 1);
        assert_eq!(store.asks_deferred().unwrap().len(), 1);
        // 답이 오면 기다리는 것에서 빠지고, 작업에 알릴 것으로 남는다.
        store.decide_approval("a3", false, at(10, 5)).unwrap();
        assert!(
            store
                .ask_pending_same("goal_create", "k3")
                .unwrap()
                .is_none()
        );
        assert_eq!(
            store.asks_open_in_scope("task-x").unwrap(),
            0,
            "남은 a4는 미룬 것이라 기다리지 않는다"
        );
        let done = store.asks_unreported_in_scope("task-x").unwrap();
        assert_eq!(done.len(), 1);
        assert!(store.mark_ask_reported("a3", at(10, 6)).unwrap());
        assert!(store.asks_unreported_in_scope("task-x").unwrap().is_empty());
        assert!(store.ask_card("nope").unwrap().is_none());
        assert_eq!(store.ask_card("a1").unwrap().unwrap().scope, "briefing-1");
    }

    #[test]
    fn refusals_are_found_until_cleared_and_kept_after() {
        let store = Store::open_in_memory().unwrap();
        let id = store
            .add_ask_refusal(
                &NewAskRefusal {
                    item: "goal_create",
                    tool: "goal_create",
                    key: "원서",
                    summary: "목표 만들기: 원서",
                    run_id: Some("briefing-1"),
                    card_id: Some("a1"),
                },
                at(9, 0),
            )
            .unwrap();
        let found = store
            .ask_refused_since("goal_create", "원서", at(0, 0))
            .unwrap()
            .unwrap();
        assert_eq!(found.id, id);
        assert!(
            store
                .ask_refused_since("goal_create", "원서", at(9, 1))
                .unwrap()
                .is_none(),
            "기간이 지난 거절은 걸리지 않는다"
        );
        assert!(
            store
                .ask_refused_since("goal_create", "다른 것", at(0, 0))
                .unwrap()
                .is_none()
        );
        assert!(store.clear_ask_refusal(id, at(10, 0)).unwrap());
        assert!(!store.clear_ask_refusal(id, at(10, 1)).unwrap());
        assert!(
            store
                .ask_refused_since("goal_create", "원서", at(0, 0))
                .unwrap()
                .is_none()
        );
        let all = store.ask_refusals(10).unwrap();
        assert_eq!(all.len(), 1, "지워도 줄은 남는다");
        assert!(all[0].cleared_at.is_some());
        assert_eq!(store.ask_refusals_since(at(0, 0)).unwrap().len(), 1);
        assert_eq!(store.ask_refusal(id).unwrap().unwrap().key, "원서");
    }
}
