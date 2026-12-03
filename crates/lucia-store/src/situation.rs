//! 상황판과 생각 로그(결정 0071). 판단(만료 기본값, 맥락, 생각 틱)은 데몬이 하고, 여기는 저장만 한다.
//!
//! - 항목을 바꾸면 `situation_changes`에 한 줄을 남긴다. 내용이 같은 고치기는 남기지 않는다(변화가 없으면
//!   생각 틱의 diff도 없다).
//! - 같은 출처 참조(`source_kind`, `source_ref`)는 한 항목이다. 다시 들어오면 그 항목을 고친다.

use chrono::{DateTime, Duration, Utc};
use rusqlite::{OptionalExtension as _, params};
use serde_json::Value;

use crate::{Result, Store, parse_ts, ts};

/// 닫힌 항목과 생각 로그를 남겨 두는 날 수.
const KEEP_CLOSED_DAYS: i64 = 30;
const KEEP_THOUGHT_DAYS: i64 = 90;

/// 상황판 항목 하나.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct SituationItem {
    pub id: String,
    pub kind: String,
    pub summary: String,
    pub source_kind: String,
    pub source_ref: Option<String>,
    pub tainted: bool,
    pub links: Vec<String>,
    pub status: String,
    pub run_id: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub expires_at: Option<DateTime<Utc>>,
    pub starts_at: Option<DateTime<Utc>>,
    pub ends_at: Option<DateTime<Utc>>,
    pub review_at: Option<DateTime<Utc>>,
    pub score: Option<f64>,
}

/// 새 항목(같은 출처 참조가 있으면 그 항목을 고친다).
#[derive(Debug, Clone, Default)]
pub struct NewSituationItem<'a> {
    pub id: &'a str,
    pub kind: &'a str,
    pub summary: &'a str,
    pub source_kind: &'a str,
    pub source_ref: Option<&'a str>,
    pub tainted: bool,
    pub links: &'a [String],
    pub run_id: Option<&'a str>,
    pub expires_at: Option<DateTime<Utc>>,
    pub starts_at: Option<DateTime<Utc>>,
    pub ends_at: Option<DateTime<Utc>>,
    pub review_at: Option<DateTime<Utc>>,
    pub score: Option<f64>,
}

/// 고칠 것. `None`이면 그대로 둔다.
#[derive(Debug, Clone, Default)]
pub struct SituationEdit<'a> {
    pub summary: Option<&'a str>,
    pub expires_at: Option<Option<DateTime<Utc>>>,
    pub review_at: Option<Option<DateTime<Utc>>>,
    pub score: Option<Option<f64>>,
    pub links: Option<&'a [String]>,
    pub tainted: Option<bool>,
    pub starts_at: Option<Option<DateTime<Utc>>>,
    pub ends_at: Option<Option<DateTime<Utc>>>,
}

/// 바뀐 것 한 줄.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct SituationChange {
    pub seq: i64,
    pub item_id: String,
    pub change: String,
    pub at: DateTime<Utc>,
}

/// 생각 로그 한 줄.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Thought {
    pub id: i64,
    pub at: DateTime<Utc>,
    pub mode: String,
    pub reasons: Value,
    pub diff: String,
    pub user_state: String,
    pub candidates: Value,
    pub decision: String,
    pub decision_reason: String,
    pub level: Option<String>,
    pub deliver: Option<String>,
    pub score: Option<f64>,
    pub bonus: f64,
    pub stimulus: Value,
    pub items: Value,
    pub calls: i64,
    pub cost_usd: f64,
    pub label: Option<String>,
    pub labeled_at: Option<DateTime<Utc>>,
    /// 실제 전달(`live`): pending | briefing | sent | quiet | briefed | dropped | failed | done.
    pub delivery: Option<String>,
    pub delivered_at: Option<DateTime<Utc>>,
    pub delivery_note: Option<String>,
    /// 숙고가 건 말(`mode "ponder"`, `speak`의 글. 결정 0078 A2-라). 다른 줄은 비어 있다.
    pub speech: Option<String>,
    /// 이 줄을 만든·쓴 숙고 턴.
    pub turn: Option<i64>,
    /// 문지기 판정 때 문턱에 더해진 값(빈손 올림, 결정 0079 B4). 옛 줄과 문지기가 아닌 줄은 0.
    pub lift: f64,
}

/// 새 생각 로그.
#[derive(Debug, Clone, Default)]
pub struct NewThought<'a> {
    pub mode: &'a str,
    pub reasons: Value,
    pub diff: &'a str,
    pub user_state: &'a str,
    pub candidates: Value,
    pub decision: &'a str,
    pub decision_reason: &'a str,
    pub level: Option<&'a str>,
    pub deliver: Option<&'a str>,
    pub score: Option<f64>,
    pub bonus: f64,
    pub stimulus: Value,
    pub items: Value,
    pub calls: i64,
    pub cost_usd: f64,
    /// `live`에서 전달을 기다리면 `pending`·`briefing`.
    pub delivery: Option<&'a str>,
    /// 숙고가 건 말(`mode "ponder"`).
    pub speech: Option<&'a str>,
    /// 이 줄을 만든 숙고 턴.
    pub turn: Option<i64>,
    /// 문지기 판정 때 문턱에 더해진 값(결정 0079 B4).
    pub lift: f64,
}

const ITEM_COLUMNS: &str = "id, kind, summary, source_kind, source_ref, tainted, links, status, run_id, \
     created_at, updated_at, expires_at, starts_at, ends_at, review_at, score";

fn opt_ts(v: Option<String>) -> Option<DateTime<Utc>> {
    v.and_then(|s| parse_ts(&s).ok())
}

fn item_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<SituationItem> {
    let links: String = r.get(6)?;
    let created: String = r.get(9)?;
    let updated: String = r.get(10)?;
    Ok(SituationItem {
        id: r.get(0)?,
        kind: r.get(1)?,
        summary: r.get(2)?,
        source_kind: r.get(3)?,
        source_ref: r.get(4)?,
        tainted: r.get::<_, i64>(5)? != 0,
        links: serde_json::from_str(&links).unwrap_or_default(),
        status: r.get(7)?,
        run_id: r.get(8)?,
        created_at: parse_ts(&created).unwrap_or_default(),
        updated_at: parse_ts(&updated).unwrap_or_default(),
        expires_at: opt_ts(r.get(11)?),
        starts_at: opt_ts(r.get(12)?),
        ends_at: opt_ts(r.get(13)?),
        review_at: opt_ts(r.get(14)?),
        score: r.get(15)?,
    })
}

const THOUGHT_COLUMNS: &str = "id, at, mode, reasons, diff, user_state, candidates, decision, decision_reason, \
     level, deliver, score, bonus, stimulus, items, calls, cost_usd, label, labeled_at, delivery, delivered_at, delivery_note, \
     speech, turn, lift";

fn json_col(r: &rusqlite::Row<'_>, i: usize) -> rusqlite::Result<Value> {
    let s: String = r.get(i)?;
    Ok(serde_json::from_str(&s).unwrap_or(Value::Null))
}

fn thought_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Thought> {
    let at: String = r.get(1)?;
    Ok(Thought {
        id: r.get(0)?,
        at: parse_ts(&at).unwrap_or_default(),
        mode: r.get(2)?,
        reasons: json_col(r, 3)?,
        diff: r.get(4)?,
        user_state: r.get(5)?,
        candidates: json_col(r, 6)?,
        decision: r.get(7)?,
        decision_reason: r.get(8)?,
        level: r.get(9)?,
        deliver: r.get(10)?,
        score: r.get(11)?,
        bonus: r.get(12)?,
        stimulus: json_col(r, 13)?,
        items: json_col(r, 14)?,
        calls: r.get(15)?,
        cost_usd: r.get(16)?,
        label: r.get(17)?,
        labeled_at: opt_ts(r.get(18)?),
        delivery: r.get(19)?,
        delivered_at: opt_ts(r.get(20)?),
        delivery_note: r.get(21)?,
        speech: r.get(22)?,
        turn: r.get(23)?,
        lift: r.get(24)?,
    })
}

fn links_json(links: &[String]) -> String {
    serde_json::to_string(links).unwrap_or_else(|_| "[]".into())
}

impl Store {
    fn record_situation_change(&self, item: &str, change: &str, now: DateTime<Utc>) -> Result<()> {
        self.conn.execute(
            "INSERT INTO situation_changes (item_id, change, at) VALUES (?1, ?2, ?3)",
            params![item, change, ts(now)],
        )?;
        Ok(())
    }

    /// 항목을 넣는다. 같은 출처 참조가 있으면 그 항목을 새 값으로 고치고(닫혀 있었으면 다시 연다) 그 ID를
    /// 돌려준다. 두 번째 값은 실제로 바뀐 것이 있는가.
    pub fn put_situation(
        &self,
        new: &NewSituationItem<'_>,
        now: DateTime<Utc>,
    ) -> Result<(String, bool)> {
        if let Some(r) = new.source_ref
            && let Some(old) = self.situation_by_source(new.source_kind, r)?
        {
            let same = old.kind == new.kind
                && old.summary == new.summary
                && old.tainted == new.tainted
                && old.expires_at == new.expires_at
                && old.starts_at == new.starts_at
                && old.ends_at == new.ends_at;
            // 내용이 같으면 그대로 둔다. 닫힌 항목도 다시 열지 않는다(사람이나 Lucia가 닫은 일정이 다시 비출
            // 때마다 열리면 안 된다). 내용이 바뀌었을 때만 다시 연다.
            if same {
                return Ok((old.id, false));
            }
            self.conn.execute(
                "UPDATE situation_items SET kind = ?2, summary = ?3, tainted = ?4, status = 'open',
                    updated_at = ?5, expires_at = ?6, starts_at = ?7, ends_at = ?8
                 WHERE id = ?1",
                params![
                    old.id,
                    new.kind,
                    new.summary,
                    new.tainted as i64,
                    ts(now),
                    new.expires_at.map(ts),
                    new.starts_at.map(ts),
                    new.ends_at.map(ts),
                ],
            )?;
            self.record_situation_change(&old.id, "update", now)?;
            return Ok((old.id, true));
        }
        self.conn.execute(
            "INSERT INTO situation_items (id, kind, summary, source_kind, source_ref, tainted, links, status,
                run_id, created_at, updated_at, expires_at, starts_at, ends_at, review_at, score)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'open', ?8, ?9, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                new.id,
                new.kind,
                new.summary,
                new.source_kind,
                new.source_ref,
                new.tainted as i64,
                links_json(new.links),
                new.run_id,
                ts(now),
                new.expires_at.map(ts),
                new.starts_at.map(ts),
                new.ends_at.map(ts),
                new.review_at.map(ts),
                new.score,
            ],
        )?;
        self.record_situation_change(new.id, "add", now)?;
        Ok((new.id.to_owned(), true))
    }

    /// 열린 항목을 고친다. 실제로 바뀐 것이 있으면 `true`(바뀐 것으로 남긴다). 재평가 시각·점수만 바꾸는
    /// 고치기는 바뀐 것으로 남기지 않는다(생각 틱의 살림이라 diff가 아니다).
    pub fn edit_situation(
        &self,
        id: &str,
        edit: &SituationEdit<'_>,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let Some(old) = self.situation_item(id)? else {
            return Ok(false);
        };
        if old.status != "open" {
            return Ok(false);
        }
        let summary = edit.summary.unwrap_or(&old.summary);
        let expires = edit.expires_at.unwrap_or(old.expires_at);
        let review = edit.review_at.unwrap_or(old.review_at);
        let score = edit.score.unwrap_or(old.score);
        let links = edit
            .links
            .map(<[String]>::to_vec)
            .unwrap_or(old.links.clone());
        let tainted = edit.tainted.unwrap_or(old.tainted);
        let starts = edit.starts_at.unwrap_or(old.starts_at);
        let ends = edit.ends_at.unwrap_or(old.ends_at);
        let visible = summary != old.summary
            || expires != old.expires_at
            || links != old.links
            || tainted != old.tainted
            || starts != old.starts_at
            || ends != old.ends_at;
        let quiet = review != old.review_at || score != old.score;
        if !visible && !quiet {
            return Ok(false);
        }
        self.conn.execute(
            "UPDATE situation_items SET summary = ?2, expires_at = ?3, review_at = ?4, score = ?5, links = ?6,
                tainted = ?7, starts_at = ?8, ends_at = ?9, updated_at = ?10
             WHERE id = ?1",
            params![
                id,
                summary,
                expires.map(ts),
                review.map(ts),
                score,
                links_json(&links),
                tainted as i64,
                starts.map(ts),
                ends.map(ts),
                ts(now),
            ],
        )?;
        if visible {
            self.record_situation_change(id, "update", now)?;
        }
        Ok(visible)
    }

    /// 닫는다(`resolved`/`expired`). 열려 있던 것만.
    pub fn close_situation(&self, id: &str, status: &str, now: DateTime<Utc>) -> Result<bool> {
        let n = self.conn.execute(
            "UPDATE situation_items SET status = ?2, updated_at = ?3 WHERE id = ?1 AND status = 'open'",
            params![id, status, ts(now)],
        )?;
        if n > 0 {
            let change = if status == "expired" {
                "expire"
            } else {
                "resolve"
            };
            self.record_situation_change(id, change, now)?;
        }
        Ok(n > 0)
    }

    pub fn situation_item(&self, id: &str) -> Result<Option<SituationItem>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {ITEM_COLUMNS} FROM situation_items WHERE id = ?1"),
                params![id],
                item_row,
            )
            .optional()?)
    }

    pub fn situation_by_source(
        &self,
        source_kind: &str,
        source_ref: &str,
    ) -> Result<Option<SituationItem>> {
        Ok(self
            .conn
            .query_row(
                &format!(
                    "SELECT {ITEM_COLUMNS} FROM situation_items WHERE source_kind = ?1 AND source_ref = ?2"
                ),
                params![source_kind, source_ref],
                item_row,
            )
            .optional()?)
    }

    /// 열린 항목(종류, 최근에 고친 것부터).
    pub fn open_situation(&self) -> Result<Vec<SituationItem>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {ITEM_COLUMNS} FROM situation_items WHERE status = 'open'
             ORDER BY kind, updated_at DESC, id"
        ))?;
        let rows = stmt.query_map([], item_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// 최근에 닫힌 항목(관리 화면).
    pub fn closed_situation(&self, limit: usize) -> Result<Vec<SituationItem>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {ITEM_COLUMNS} FROM situation_items WHERE status != 'open'
             ORDER BY updated_at DESC, id LIMIT ?1"
        ))?;
        let rows = stmt.query_map(params![limit as i64], item_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// 기한이 지난 열린 항목을 `expired`로 닫고 그 ID를 돌려준다.
    pub fn expire_situation(&self, now: DateTime<Utc>) -> Result<Vec<String>> {
        let ids: Vec<String> = {
            let mut stmt = self.conn.prepare(
                "SELECT id FROM situation_items WHERE status = 'open' AND expires_at IS NOT NULL
                   AND expires_at <= ?1",
            )?;
            let rows = stmt.query_map(params![ts(now)], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for id in &ids {
            self.close_situation(id, "expired", now)?;
        }
        Ok(ids)
    }

    /// `seq` 다음부터의 바뀐 것과 그 항목(지금 상태).
    pub fn situation_changes_since(
        &self,
        seq: i64,
    ) -> Result<Vec<(SituationChange, Option<SituationItem>)>> {
        let changes: Vec<SituationChange> = {
            let mut stmt = self.conn.prepare(
                "SELECT seq, item_id, change, at FROM situation_changes WHERE seq > ?1 ORDER BY seq",
            )?;
            let rows = stmt.query_map(params![seq], |r| {
                let at: String = r.get(3)?;
                Ok(SituationChange {
                    seq: r.get(0)?,
                    item_id: r.get(1)?,
                    change: r.get(2)?,
                    at: parse_ts(&at).unwrap_or_default(),
                })
            })?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        changes
            .into_iter()
            .map(|c| {
                let item = self.situation_item(&c.item_id)?;
                Ok((c, item))
            })
            .collect()
    }

    /// 항목 하나가 `since` 뒤(포함하지 않음)에 바뀐 것(오래된 것부터). 의제의 상황판 깨울 조건(결정 0078 A2-라)이 본다.
    pub fn situation_changes_of(
        &self,
        item_id: &str,
        since: DateTime<Utc>,
    ) -> Result<Vec<SituationChange>> {
        let mut stmt = self.conn.prepare(
            "SELECT seq, item_id, change, at FROM situation_changes WHERE item_id = ?1 AND at > ?2
             ORDER BY seq",
        )?;
        let rows = stmt.query_map(params![item_id, ts(since)], |r| {
            let at: String = r.get(3)?;
            Ok(SituationChange {
                seq: r.get(0)?,
                item_id: r.get(1)?,
                change: r.get(2)?,
                at: parse_ts(&at).unwrap_or_default(),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// 지금까지의 마지막 일련번호.
    pub fn situation_last_seq(&self) -> Result<i64> {
        Ok(self.conn.query_row(
            "SELECT COALESCE(MAX(seq), 0) FROM situation_changes",
            [],
            |r| r.get(0),
        )?)
    }

    /// 닫힌 지 오래된 항목과 그 바뀐 것, 오래된 생각 로그를 지운다.
    pub fn prune_situation(&self, now: DateTime<Utc>) -> Result<usize> {
        let before = ts(now - Duration::days(KEEP_CLOSED_DAYS));
        let n = self.conn.execute(
            "DELETE FROM situation_items WHERE status != 'open' AND updated_at < ?1",
            params![before],
        )?;
        self.conn.execute(
            "DELETE FROM situation_changes WHERE at < ?1",
            params![before],
        )?;
        self.conn.execute(
            "DELETE FROM thoughts WHERE at < ?1",
            params![ts(now - Duration::days(KEEP_THOUGHT_DAYS))],
        )?;
        // 숙고의 턴과 깨움 기록도 생각 로그와 같이 90일(결정 0078 A2-라).
        self.prune_ponder(now)?;
        Ok(n)
    }

    pub fn add_thought(&self, t: &NewThought<'_>, now: DateTime<Utc>) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO thoughts (at, mode, reasons, diff, user_state, candidates, decision, decision_reason,
                level, deliver, score, bonus, stimulus, items, calls, cost_usd, delivery, speech, turn, lift)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)",
            params![
                ts(now),
                t.mode,
                t.reasons.to_string(),
                t.diff,
                t.user_state,
                t.candidates.to_string(),
                t.decision,
                t.decision_reason,
                t.level,
                t.deliver,
                t.score,
                t.bonus,
                t.stimulus.to_string(),
                t.items.to_string(),
                t.calls,
                t.cost_usd,
                t.delivery,
                t.speech,
                t.turn,
                t.lift,
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn thought(&self, id: i64) -> Result<Option<Thought>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {THOUGHT_COLUMNS} FROM thoughts WHERE id = ?1"),
                params![id],
                thought_row,
            )
            .optional()?)
    }

    /// 최근 생각(새것부터).
    pub fn recent_thoughts(&self, limit: usize) -> Result<Vec<Thought>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {THOUGHT_COLUMNS} FROM thoughts ORDER BY id DESC LIMIT ?1"
        ))?;
        let rows = stmt.query_map(params![limit as i64], thought_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// `since` 뒤의 생각(오래된 것부터).
    pub fn thoughts_since(&self, since: DateTime<Utc>) -> Result<Vec<Thought>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {THOUGHT_COLUMNS} FROM thoughts WHERE at >= ?1 ORDER BY id"
        ))?;
        let rows = stmt.query_map(params![ts(since)], thought_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// 전달을 기다리는 생각(`delivery`가 그 값인 것, 오래된 것부터).
    pub fn thoughts_with_delivery(&self, delivery: &str) -> Result<Vec<Thought>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {THOUGHT_COLUMNS} FROM thoughts WHERE delivery = ?1 ORDER BY id"
        ))?;
        let rows = stmt.query_map(params![delivery], thought_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// 전달 상태를 바꾼다. `from`일 때만(두 곳에서 같은 생각을 두 번 보내지 않게). 바꿨으면 `true`.
    pub fn set_thought_delivery(
        &self,
        id: i64,
        from: &str,
        to: &str,
        note: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let n = self.conn.execute(
            "UPDATE thoughts SET delivery = ?3, delivered_at = ?4, delivery_note = COALESCE(?5, delivery_note)
             WHERE id = ?1 AND delivery = ?2",
            params![id, from, to, ts(now), note],
        )?;
        Ok(n > 0)
    }

    /// `since` 뒤에 그 상태가 된 생각 수(하루 상한).
    pub fn count_thought_delivery_since(
        &self,
        deliveries: &[&str],
        since: DateTime<Utc>,
    ) -> Result<i64> {
        let mut n = 0;
        for d in deliveries {
            n += self.conn.query_row(
                "SELECT COUNT(*) FROM thoughts WHERE delivery = ?1 AND delivered_at >= ?2",
                params![d, ts(since)],
                |r| r.get::<_, i64>(0),
            )?;
        }
        Ok(n)
    }

    /// 라벨을 단다(`None`이면 뗀다). 그 생각이 있으면 `true`.
    pub fn label_thought(&self, id: i64, label: Option<&str>, now: DateTime<Utc>) -> Result<bool> {
        let n = self.conn.execute(
            "UPDATE thoughts SET label = ?2, labeled_at = ?3 WHERE id = ?1",
            params![id, label, label.map(|_| ts(now))],
        )?;
        Ok(n > 0)
    }

    /// 숙고가 건 말(`mode "ponder"`) 가운데 `since` 뒤에 만든 것(오래된 것부터).
    pub fn ponder_speeches_since(&self, since: DateTime<Utc>) -> Result<Vec<Thought>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {THOUGHT_COLUMNS} FROM thoughts WHERE mode = 'ponder' AND at >= ?1 ORDER BY id"
        ))?;
        let rows = stmt.query_map(params![ts(since)], thought_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// 라벨이 달린 생각(보정 화면).
    pub fn labeled_thoughts(&self, limit: usize) -> Result<Vec<Thought>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {THOUGHT_COLUMNS} FROM thoughts WHERE label IS NOT NULL ORDER BY id DESC LIMIT ?1"
        ))?;
        let rows = stmt.query_map(params![limit as i64], thought_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(s: &str) -> DateTime<Utc> {
        parse_ts(s).unwrap()
    }

    fn new<'a>(id: &'a str, kind: &'a str, summary: &'a str) -> NewSituationItem<'a> {
        NewSituationItem {
            id,
            kind,
            summary,
            source_kind: "run",
            ..NewSituationItem::default()
        }
    }

    #[test]
    fn same_source_is_one_item_and_unchanged_puts_leave_no_change() {
        let s = Store::open_in_memory().unwrap();
        let t = at("2026-11-24T09:00:00Z");
        let mut a = new("sit-1", "schedule", "10:00 회의");
        a.source_kind = "calendar";
        a.source_ref = Some("ev1");
        assert_eq!(s.put_situation(&a, t).unwrap(), ("sit-1".into(), true));
        assert_eq!(s.situation_last_seq().unwrap(), 1);
        // 같은 내용이면 바뀐 것이 없다.
        let mut again = a.clone();
        again.id = "sit-2";
        assert_eq!(s.put_situation(&again, t).unwrap(), ("sit-1".into(), false));
        assert_eq!(s.situation_last_seq().unwrap(), 1);
        // 바뀐 내용이면 같은 항목을 고친다.
        again.summary = "11:00 회의";
        assert_eq!(s.put_situation(&again, t).unwrap(), ("sit-1".into(), true));
        let changes = s.situation_changes_since(1).unwrap();
        assert_eq!(changes.len(), 1);
        // 닫은 뒤 같은 내용이 다시 들어오면 열지 않고, 바뀐 것도 남기지 않는다.
        assert!(s.close_situation("sit-1", "resolved", t).unwrap());
        let seq = s.situation_last_seq().unwrap();
        assert_eq!(s.put_situation(&again, t).unwrap(), ("sit-1".into(), false));
        assert_eq!(s.situation_last_seq().unwrap(), seq);
        assert!(s.open_situation().unwrap().is_empty());
        // 내용이 바뀌었으면 다시 연다(일정이 옮겨졌다).
        again.summary = "12:00 회의";
        assert_eq!(s.put_situation(&again, t).unwrap(), ("sit-1".into(), true));
        assert_eq!(s.open_situation().unwrap().len(), 1);
        assert_eq!(changes[0].0.change, "update");
        assert_eq!(changes[0].1.as_ref().unwrap().summary, "11:00 회의");
    }

    #[test]
    fn edits_close_expiry_and_quiet_fields() {
        let s = Store::open_in_memory().unwrap();
        let t = at("2026-11-24T09:00:00Z");
        let mut a = new("sit-1", "concern", "회의 자료가 없다");
        a.expires_at = Some(at("2026-11-24T10:00:00Z"));
        s.put_situation(&a, t).unwrap();
        let seq = s.situation_last_seq().unwrap();
        // 재평가 시각·점수만 바꾸면 바뀐 것이 아니다.
        let quiet = SituationEdit {
            review_at: Some(Some(at("2026-11-24T12:00:00Z"))),
            score: Some(Some(2.7)),
            ..SituationEdit::default()
        };
        assert!(!s.edit_situation("sit-1", &quiet, t).unwrap());
        assert_eq!(s.situation_last_seq().unwrap(), seq);
        let item = s.situation_item("sit-1").unwrap().unwrap();
        assert_eq!(item.score, Some(2.7));
        // 글을 바꾸면 바뀐 것이다.
        let loud = SituationEdit {
            summary: Some("회의 자료가 아직 없다"),
            ..SituationEdit::default()
        };
        assert!(s.edit_situation("sit-1", &loud, t).unwrap());
        // 기한이 지나면 닫힌다. 닫힌 것은 고치지 않는다.
        assert_eq!(
            s.expire_situation(at("2026-11-24T10:00:00Z")).unwrap(),
            vec!["sit-1".to_owned()]
        );
        assert!(!s.edit_situation("sit-1", &loud, t).unwrap());
        assert!(s.open_situation().unwrap().is_empty());
        assert_eq!(s.closed_situation(5).unwrap()[0].status, "expired");
        let all = s.situation_changes_since(0).unwrap();
        let kinds: Vec<&str> = all.iter().map(|(c, _)| c.change.as_str()).collect();
        assert_eq!(kinds, ["add", "update", "expire"]);
    }

    #[test]
    fn thoughts_are_logged_and_labeled() {
        let s = Store::open_in_memory().unwrap();
        let t = at("2026-11-24T09:00:00Z");
        let id = s
            .add_thought(
                &NewThought {
                    mode: "shadow",
                    reasons: serde_json::json!(["diff 1"]),
                    diff: "새 항목",
                    user_state: "unknown",
                    candidates: serde_json::json!([{"text": "가"}]),
                    decision: "hold",
                    decision_reason: "기준 미달",
                    score: Some(2.8),
                    ..NewThought::default()
                },
                t,
            )
            .unwrap();
        assert!(s.label_thought(id, Some("ok"), t).unwrap());
        let got = s.thought(id).unwrap().unwrap();
        assert_eq!(got.label.as_deref(), Some("ok"));
        assert_eq!(got.candidates[0]["text"], "가");
        assert_eq!(s.labeled_thoughts(5).unwrap().len(), 1);
        assert_eq!(s.thoughts_since(t).unwrap().len(), 1);
        // 90일이 지나면 지운다.
        s.prune_situation(t + Duration::days(91)).unwrap();
        assert!(s.recent_thoughts(5).unwrap().is_empty());
    }
}
