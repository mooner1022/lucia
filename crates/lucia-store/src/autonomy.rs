//! 자율 장부(결정 0078): 사람 없는 실행이 묻지 않고 한 쓰기. 판단은 데몬이 하고, 여기는 저장만 한다.

use chrono::{DateTime, Utc};
use rusqlite::{OptionalExtension as _, params};

use crate::{Result, Store, parse_opt_ts, parse_ts, ts};

/// 요약 길이 상한(글자).
pub const SUMMARY_MAX: usize = 300;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewAutonomyAction<'a> {
    pub run: Option<&'a str>,
    pub task: Option<&'a str>,
    pub tool: &'a str,
    pub item: &'a str,
    pub nature: &'a str,
    pub level: &'a str,
    pub summary: &'a str,
    pub cause: &'a str,
    /// 되돌릴 자료(JSON 글). 없으면 되돌릴 수 없다.
    pub undo: Option<&'a str>,
    /// 그 쓰기를 한 실행이 속한 목표·구역(결정 0078 A4). 없으면 `None`.
    pub goal: Option<&'a str>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct AutonomyAction {
    pub id: i64,
    pub at: DateTime<Utc>,
    pub run: Option<String>,
    pub task: Option<String>,
    pub tool: String,
    pub item: String,
    pub nature: String,
    pub level: String,
    pub summary: String,
    pub cause: String,
    pub undo: Option<String>,
    pub undone_at: Option<DateTime<Utc>>,
    pub undone_by: Option<String>,
    /// 그 쓰기를 한 실행이 속한 목표·구역(결정 0078 A4).
    pub goal: Option<String>,
}

/// 목표·구역별 건수(결정 0078 A4, 주간 보고·관리 화면).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct GoalAutonomyCount {
    pub goal: String,
    pub done: i64,
    pub undone: i64,
}

/// 묻기 카드(꼬리표가 붙은 확인 카드)의 결과 건수(결정 0078 A4, 주간 보고).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
pub struct AskCounts {
    /// 카드로 올린 수(하루 예산에 센 것).
    pub asked: i64,
    /// 승인한 수(이번만·앞으로 알아서).
    pub approved: i64,
    /// 거절한 수.
    pub denied: i64,
    /// 예산을 넘어 미룬 수.
    pub deferred: i64,
}

/// 항목별 건수(주간 보고·자동 좁히기용).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct AutonomyCount {
    pub item: String,
    pub done: i64,
    pub undone: i64,
}

const COLUMNS: &str = "id, at, run_id, task_id, tool, item, nature, level, summary, cause, undo, undone_at, undone_by, goal";

type Raw = (
    i64,
    String,
    Option<String>,
    Option<String>,
    String,
    String,
    String,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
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
        r.get(13)?,
    ))
}

fn action(r: Raw) -> Result<AutonomyAction> {
    Ok(AutonomyAction {
        id: r.0,
        at: parse_ts(&r.1)?,
        run: r.2,
        task: r.3,
        tool: r.4,
        item: r.5,
        nature: r.6,
        level: r.7,
        summary: r.8,
        cause: r.9,
        undo: r.10,
        undone_at: parse_opt_ts(r.11)?,
        undone_by: r.12,
        goal: r.13,
    })
}

impl Store {
    /// 장부에 한 줄을 적고 그 번호를 돌려준다.
    pub fn add_autonomy_action(
        &self,
        new: &NewAutonomyAction<'_>,
        now: DateTime<Utc>,
    ) -> Result<i64> {
        let summary: String = new.summary.chars().take(SUMMARY_MAX).collect();
        self.conn.execute(
            "INSERT INTO autonomy_actions (at, run_id, task_id, tool, item, nature, level, summary, cause, undo, goal)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                ts(now),
                new.run,
                new.task,
                new.tool,
                new.item,
                new.nature,
                new.level,
                summary,
                new.cause,
                new.undo,
                new.goal
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// 최근 것부터.
    pub fn autonomy_actions(&self, limit: usize) -> Result<Vec<AutonomyAction>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM autonomy_actions ORDER BY id DESC LIMIT ?1"
        ))?;
        let rows = stmt.query_map([limit as i64], raw)?;
        rows.map(|r| action(r?)).collect()
    }

    /// 그 뒤로 적은 줄(최근 것부터, 500줄까지).
    pub fn autonomy_actions_since(&self, since: DateTime<Utc>) -> Result<Vec<AutonomyAction>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM autonomy_actions WHERE at >= ?1 ORDER BY id DESC LIMIT 500"
        ))?;
        let rows = stmt.query_map([ts(since)], raw)?;
        rows.map(|r| action(r?)).collect()
    }

    /// 이 실행들이 남긴 줄(꿈의 밤 통째 되돌리기가 되돌린 것으로 표시한다, 결정 0079 B2-나).
    pub fn autonomy_actions_of_runs(&self, runs: &[String]) -> Result<Vec<AutonomyAction>> {
        if runs.is_empty() {
            return Ok(Vec::new());
        }
        let marks = vec!["?"; runs.len()].join(", ");
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM autonomy_actions WHERE run_id IN ({marks}) ORDER BY id"
        ))?;
        let rows = stmt.query_map(rusqlite::params_from_iter(runs.iter()), raw)?;
        rows.map(|r| action(r?)).collect()
    }

    pub fn autonomy_action(&self, id: i64) -> Result<Option<AutonomyAction>> {
        self.conn
            .query_row(
                &format!("SELECT {COLUMNS} FROM autonomy_actions WHERE id = ?1"),
                [id],
                raw,
            )
            .optional()?
            .map(action)
            .transpose()
    }

    /// 되돌렸다고 적는다. 이미 되돌렸거나 없는 줄이면 `false`.
    pub fn mark_autonomy_undone(&self, id: i64, by: &str, now: DateTime<Utc>) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE autonomy_actions SET undone_at = ?2, undone_by = ?3
             WHERE id = ?1 AND undone_at IS NULL",
            params![id, ts(now), by],
        )? > 0)
    }

    /// 그 뒤로 한 항목에서 사람이 되돌린 줄(자동 좁히기가 센다, 결정 0078 A4). `by`: 사람의 되돌림으로 셀
    /// `undone_by` 값들. 최근 것부터.
    pub fn autonomy_user_undone_since(
        &self,
        item: &str,
        since: DateTime<Utc>,
        by: &[&str],
    ) -> Result<Vec<AutonomyAction>> {
        if by.is_empty() {
            return Ok(Vec::new());
        }
        let marks: Vec<String> = (0..by.len()).map(|i| format!("?{}", i + 3)).collect();
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM autonomy_actions
             WHERE item = ?1 AND undone_at >= ?2 AND undone_by IN ({})
             ORDER BY undone_at DESC, id DESC",
            marks.join(", ")
        ))?;
        let mut values: Vec<String> = vec![item.to_owned(), ts(since)];
        values.extend(by.iter().map(|s| (*s).to_owned()));
        let rows = stmt.query_map(rusqlite::params_from_iter(values.iter()), raw)?;
        rows.map(|r| action(r?)).collect()
    }

    /// 그 뒤로 목표·구역마다 한 수와 되돌린 수(목표가 있는 줄만, 많은 순).
    pub fn autonomy_counts_by_goal_since(
        &self,
        since: DateTime<Utc>,
    ) -> Result<Vec<GoalAutonomyCount>> {
        let mut stmt = self.conn.prepare(
            "SELECT goal, count(*), sum(undone_at IS NOT NULL) FROM autonomy_actions
             WHERE at >= ?1 AND goal IS NOT NULL GROUP BY goal ORDER BY count(*) DESC, goal",
        )?;
        let rows = stmt.query_map([ts(since)], |r| {
            Ok(GoalAutonomyCount {
                goal: r.get(0)?,
                done: r.get(1)?,
                undone: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// 그 뒤로 꼬리표가 붙은 확인 카드(사람 없는 실행이 청한 것)의 결과 건수. 올린 것은 올린 때, 미룬 것은 미룬
    /// 때, 승인·거절은 정한 때로 센다.
    pub fn ask_counts_since(&self, since: DateTime<Utc>) -> Result<AskCounts> {
        let since = ts(since);
        let one =
            |sql: &str| -> Result<i64> { Ok(self.conn.query_row(sql, [&since], |r| r.get(0))?) };
        Ok(AskCounts {
            asked: one("SELECT count(*) FROM ask_cards WHERE asked_at >= ?1")?,
            deferred: one("SELECT count(*) FROM ask_cards WHERE deferred_at >= ?1")?,
            approved: one(
                "SELECT count(*) FROM ask_cards c JOIN approvals a ON a.id = c.approval_id
                 WHERE a.decided_at >= ?1 AND a.status IN ('approved', 'sent', 'failed')",
            )?,
            denied: one(
                "SELECT count(*) FROM ask_cards c JOIN approvals a ON a.id = c.approval_id
                 WHERE a.decided_at >= ?1 AND a.status = 'denied'",
            )?,
        })
    }

    /// 그 뒤로 항목마다 한 수와 되돌린 수(많은 순).
    pub fn autonomy_counts_since(&self, since: DateTime<Utc>) -> Result<Vec<AutonomyCount>> {
        let mut stmt = self.conn.prepare(
            "SELECT item, count(*), sum(undone_at IS NOT NULL) FROM autonomy_actions
             WHERE at >= ?1 GROUP BY item ORDER BY count(*) DESC, item",
        )?;
        let rows = stmt.query_map([ts(since)], |r| {
            Ok(AutonomyCount {
                item: r.get(0)?,
                done: r.get(1)?,
                undone: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new<'a>(item: &'a str, summary: &'a str, undo: Option<&'a str>) -> NewAutonomyAction<'a> {
        NewAutonomyAction {
            run: Some("briefing-1"),
            task: None,
            tool: "memory_write",
            item,
            nature: "own_reversible",
            level: "quiet",
            summary,
            cause: "아침 브리핑",
            undo,
            goal: None,
        }
    }

    #[test]
    fn the_ledger_keeps_actions_and_marks_an_undo_once() {
        let store = Store::open_in_memory().unwrap();
        let t0: DateTime<Utc> = "2026-12-02T00:00:00Z".parse().unwrap();
        let a = store
            .add_autonomy_action(
                &new("memory_topic", "기억 고침", Some("{\"kind\":\"memory\"}")),
                t0,
            )
            .unwrap();
        let long = "가".repeat(SUMMARY_MAX + 50);
        let b = store
            .add_autonomy_action(
                &new("calendar_own", &long, None),
                t0 + chrono::Duration::hours(1),
            )
            .unwrap();
        let all = store.autonomy_actions(10).unwrap();
        assert_eq!(
            all.iter().map(|x| x.id).collect::<Vec<_>>(),
            [b, a],
            "최근 것부터"
        );
        assert_eq!(all[0].summary.chars().count(), SUMMARY_MAX, "요약은 자른다");
        assert_eq!(all[1].undo.as_deref(), Some("{\"kind\":\"memory\"}"));
        assert!(all[1].undone_at.is_none());

        let t1 = t0 + chrono::Duration::hours(2);
        assert!(store.mark_autonomy_undone(a, "관리 화면", t1).unwrap());
        assert!(
            !store.mark_autonomy_undone(a, "관리 화면", t1).unwrap(),
            "두 번은 안 된다"
        );
        assert!(!store.mark_autonomy_undone(999, "관리 화면", t1).unwrap());
        let got = store.autonomy_action(a).unwrap().unwrap();
        assert_eq!(got.undone_at, Some(t1));
        assert_eq!(got.undone_by.as_deref(), Some("관리 화면"));
        assert!(store.autonomy_action(999).unwrap().is_none());

        let human = ["관리 화면", "카드"];
        assert_eq!(
            store
                .autonomy_user_undone_since("memory_topic", t0, &human)
                .unwrap()
                .len(),
            1
        );
        assert!(
            store
                .autonomy_user_undone_since("memory_topic", t0, &["꿈 밤 되돌리기(x)"])
                .unwrap()
                .is_empty(),
            "사람이 아닌 되돌림은 세지 않는다"
        );
        assert!(
            store
                .autonomy_user_undone_since(
                    "memory_topic",
                    t1 + chrono::Duration::seconds(1),
                    &human
                )
                .unwrap()
                .is_empty()
        );
        assert!(
            store
                .autonomy_user_undone_since("calendar_own", t0, &human)
                .unwrap()
                .is_empty()
        );
        let counts = store.autonomy_counts_since(t0).unwrap();
        assert_eq!(counts.len(), 2);
        let memory = counts.iter().find(|c| c.item == "memory_topic").unwrap();
        assert_eq!((memory.done, memory.undone), (1, 1));
    }

    #[test]
    fn lines_carry_their_goal_and_are_counted_per_goal() {
        let store = Store::open_in_memory().unwrap();
        let t0: DateTime<Utc> = "2026-12-02T00:00:00Z".parse().unwrap();
        let zoned = |summary| NewAutonomyAction {
            goal: Some("goal-zone"),
            ..new("notes", summary, None)
        };
        let a = store.add_autonomy_action(&zoned("하나"), t0).unwrap();
        store.add_autonomy_action(&zoned("둘"), t0).unwrap();
        store
            .add_autonomy_action(&new("notes", "구역 밖", None), t0)
            .unwrap();
        store.mark_autonomy_undone(a, "카드", t0).unwrap();
        assert_eq!(
            store.autonomy_action(a).unwrap().unwrap().goal.as_deref(),
            Some("goal-zone")
        );
        assert_eq!(
            store.autonomy_counts_by_goal_since(t0).unwrap(),
            vec![GoalAutonomyCount {
                goal: "goal-zone".into(),
                done: 2,
                undone: 1
            }]
        );
        assert_eq!(store.ask_counts_since(t0).unwrap(), AskCounts::default());
    }
}
