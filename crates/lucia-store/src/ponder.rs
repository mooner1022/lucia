//! 숙고(결정 0078 A2-라): Lucia가 스스로 깨어 생각하는 턴(`ponder_turns`)과 그 턴을 깨운 것(`ponder_wakes`, 깨움 줄).
//! 언제 깰지·무엇을 할지는 데몬(`luciad::ponder`, `luciad::engine::ponder`)이 정하고, 여기는 저장만 한다.
//!
//! - 기다리는 깨움(턴이 비었고 버리지 않은 것) 가운데 같은 `key`는 하나뿐이다. 같은 key를 다시 넣으면 글을 새로
//!   고치고(급함·외부 글 표시는 더하기만 한다), 기다리기 시작한 때(`at`)는 그대로 둔다(모으기는 가장 오래 기다린 것으로 잰다).
//! - 턴이 시작할 때 기다리는 깨움을 모두 집어 그 턴을 찍는다([`Store::start_ponder_turn`]).
//! - 턴이 실패하면 쥔 깨움을 한 번만 다시 기다리게 돌려놓는다. 두 번째 실패면 버린다. 돌려놓을 때 같은 key가 이미 새로
//!   기다리고 있으면 돌려놓을 것을 버린다(새것이 더 새 글이다).
//! - 턴과 깨움 기록은 [`KEEP_PONDER_DAYS`]일 남긴다(생각 로그와 같다).

use chrono::{DateTime, Duration, Utc};
use rusqlite::{OptionalExtension as _, params};
use serde_json::{Value, json};

use crate::{Result, Store, parse_opt_ts, parse_ts, ts};

/// 턴과 깨움 기록을 남기는 날 수.
pub const KEEP_PONDER_DAYS: i64 = 90;
/// 깨움 하나를 쥔 턴이 이만큼 실패하면 버린다(한 번은 다시 기다린다).
pub const PONDER_WAKE_MAX_TRIES: i64 = 2;

/// 깨움 하나.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct PonderWake {
    pub id: i64,
    pub at: DateTime<Utc>,
    /// `gate` | `self` | `task` | `card` | `agenda` | `chat` | `node` | `manual`.
    pub kind: String,
    pub key: String,
    pub text: String,
    pub urgent: bool,
    pub tainted: bool,
    /// 쓴 턴. 비었으면 기다리는 중.
    pub turn: Option<i64>,
    pub dropped_at: Option<DateTime<Utc>>,
    /// 이 깨움을 쥔 턴이 실패한 횟수.
    pub tries: i64,
}

/// 새 깨움.
#[derive(Debug, Clone)]
pub struct NewPonderWake<'a> {
    pub kind: &'a str,
    pub key: &'a str,
    pub text: &'a str,
    pub urgent: bool,
    pub tainted: bool,
}

/// 숙고 턴 하나.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct PonderTurn {
    pub id: i64,
    pub at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
    pub run_id: String,
    pub session: String,
    /// 이 턴이 집은 깨움(JSON: `[{kind, key, text, urgent}]`).
    pub wakes: Value,
    /// `running` | `acted` | `spoke` | `idle` | `failed` | `stopped`.
    pub outcome: String,
    pub summary: String,
    pub note: String,
    pub next_at: Option<DateTime<Utc>>,
    pub next_why: String,
    pub cost_usd: f64,
    pub label: Option<String>,
    pub labeled_at: Option<DateTime<Utc>>,
}

/// 끝난 턴의 기록.
#[derive(Debug, Clone, Default)]
pub struct PonderTurnEnd<'a> {
    pub outcome: &'a str,
    pub summary: &'a str,
    pub note: &'a str,
    pub next_at: Option<DateTime<Utc>>,
    pub next_why: &'a str,
    pub cost_usd: f64,
}

/// 쥔 깨움을 놓은 결과: 다시 기다리게 한 수, 버린 수.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PonderReleased {
    pub returned: usize,
    pub dropped: usize,
}

const WAKE_COLUMNS: &str = "id, at, kind, key, text, urgent, tainted, turn, dropped_at, tries";
const TURN_COLUMNS: &str = "id, at, ended_at, run_id, session, wakes, outcome, summary, note, next_at, next_why, \
     cost_usd, label, labeled_at";

struct RawWake {
    id: i64,
    at: String,
    kind: String,
    key: String,
    text: String,
    urgent: bool,
    tainted: bool,
    turn: Option<i64>,
    dropped_at: Option<String>,
    tries: i64,
}

fn raw_wake(r: &rusqlite::Row<'_>) -> rusqlite::Result<RawWake> {
    Ok(RawWake {
        id: r.get(0)?,
        at: r.get(1)?,
        kind: r.get(2)?,
        key: r.get(3)?,
        text: r.get(4)?,
        urgent: r.get(5)?,
        tainted: r.get(6)?,
        turn: r.get(7)?,
        dropped_at: r.get(8)?,
        tries: r.get(9)?,
    })
}

impl RawWake {
    fn parse(self) -> Result<PonderWake> {
        Ok(PonderWake {
            id: self.id,
            at: parse_ts(&self.at)?,
            kind: self.kind,
            key: self.key,
            text: self.text,
            urgent: self.urgent,
            tainted: self.tainted,
            turn: self.turn,
            dropped_at: parse_opt_ts(self.dropped_at)?,
            tries: self.tries,
        })
    }
}

struct RawTurn {
    id: i64,
    at: String,
    ended_at: Option<String>,
    run_id: String,
    session: String,
    wakes: String,
    outcome: String,
    summary: String,
    note: String,
    next_at: Option<String>,
    next_why: String,
    cost_usd: f64,
    label: Option<String>,
    labeled_at: Option<String>,
}

fn raw_turn(r: &rusqlite::Row<'_>) -> rusqlite::Result<RawTurn> {
    Ok(RawTurn {
        id: r.get(0)?,
        at: r.get(1)?,
        ended_at: r.get(2)?,
        run_id: r.get(3)?,
        session: r.get(4)?,
        wakes: r.get(5)?,
        outcome: r.get(6)?,
        summary: r.get(7)?,
        note: r.get(8)?,
        next_at: r.get(9)?,
        next_why: r.get(10)?,
        cost_usd: r.get(11)?,
        label: r.get(12)?,
        labeled_at: r.get(13)?,
    })
}

impl RawTurn {
    fn parse(self) -> Result<PonderTurn> {
        Ok(PonderTurn {
            id: self.id,
            at: parse_ts(&self.at)?,
            ended_at: parse_opt_ts(self.ended_at)?,
            run_id: self.run_id,
            session: self.session,
            wakes: serde_json::from_str(&self.wakes)?,
            outcome: self.outcome,
            summary: self.summary,
            note: self.note,
            next_at: parse_opt_ts(self.next_at)?,
            next_why: self.next_why,
            cost_usd: self.cost_usd,
            label: self.label,
            labeled_at: parse_opt_ts(self.labeled_at)?,
        })
    }
}

impl Store {
    /// 깨움을 넣는다. 같은 key가 기다리고 있으면 글과 종류를 새로 고친다(급함·외부 글 표시는 더하기만. 종류를 내리지
    /// 않는 것은 부르는 쪽이 본다: 의제가 모으는 `agenda`에서 바로 깨우는 `agenda_now`로 오른다). (깨움 ID, 새로 넣었나).
    pub fn put_ponder_wake(
        &self,
        w: &NewPonderWake<'_>,
        now: DateTime<Utc>,
    ) -> Result<(i64, bool)> {
        let waiting: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM ponder_wakes WHERE key = ?1 AND turn IS NULL AND dropped_at IS NULL",
                params![w.key],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(id) = waiting {
            self.conn.execute(
                "UPDATE ponder_wakes SET text = ?2, urgent = MAX(urgent, ?3), tainted = MAX(tainted, ?4),
                    kind = ?5
                 WHERE id = ?1",
                params![id, w.text, w.urgent, w.tainted, w.kind],
            )?;
            return Ok((id, false));
        }
        self.conn.execute(
            "INSERT INTO ponder_wakes (at, kind, key, text, urgent, tainted) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![ts(now), w.kind, w.key, w.text, w.urgent, w.tainted],
        )?;
        Ok((self.conn.last_insert_rowid(), true))
    }

    /// 기다리는 깨움(오래 기다린 것부터).
    pub fn waiting_ponder_wakes(&self) -> Result<Vec<PonderWake>> {
        self.ponder_wakes_where("turn IS NULL AND dropped_at IS NULL", params![])
    }

    /// 턴 하나가 쥐었던 깨움.
    pub fn ponder_wakes_of_turn(&self, turn: i64) -> Result<Vec<PonderWake>> {
        self.ponder_wakes_where("turn = ?1", params![turn])
    }

    fn ponder_wakes_where(
        &self,
        cond: &str,
        args: &[&dyn rusqlite::ToSql],
    ) -> Result<Vec<PonderWake>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {WAKE_COLUMNS} FROM ponder_wakes WHERE {cond} ORDER BY at, id"
        ))?;
        let raw = stmt
            .query_map(args, raw_wake)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        raw.into_iter().map(RawWake::parse).collect()
    }

    /// `before`보다 먼저 기다리기 시작한 깨움을 버린다. 버린 수.
    pub fn drop_stale_ponder_wakes(
        &self,
        before: DateTime<Utc>,
        now: DateTime<Utc>,
    ) -> Result<usize> {
        Ok(self.conn.execute(
            "UPDATE ponder_wakes SET dropped_at = ?2 WHERE turn IS NULL AND dropped_at IS NULL AND at < ?1",
            params![ts(before), ts(now)],
        )?)
    }

    /// 턴을 시작한다: 기록을 `running`으로 만들고 기다리는 깨움을 모두 집는다. (턴 ID, 집은 깨움).
    pub fn start_ponder_turn(
        &self,
        run_id: &str,
        session: &str,
        now: DateTime<Utc>,
    ) -> Result<(i64, Vec<PonderWake>)> {
        let tx = self.conn.unchecked_transaction()?;
        let wakes = self.waiting_ponder_wakes()?;
        let list: Vec<Value> = wakes
            .iter()
            .map(|w| json!({"kind": w.kind, "key": w.key, "text": w.text, "urgent": w.urgent}))
            .collect();
        tx.execute(
            "INSERT INTO ponder_turns (at, run_id, session, wakes, outcome) VALUES (?1, ?2, ?3, ?4, 'running')",
            params![ts(now), run_id, session, Value::Array(list).to_string()],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "UPDATE ponder_wakes SET turn = ?1 WHERE turn IS NULL AND dropped_at IS NULL",
            params![id],
        )?;
        tx.commit()?;
        let wakes = wakes
            .into_iter()
            .map(|w| PonderWake {
                turn: Some(id),
                ..w
            })
            .collect();
        Ok((id, wakes))
    }

    /// 끝난 턴을 적는다.
    pub fn finish_ponder_turn(
        &self,
        id: i64,
        end: &PonderTurnEnd<'_>,
        now: DateTime<Utc>,
    ) -> Result<()> {
        self.conn.execute(
            "UPDATE ponder_turns SET ended_at = ?2, outcome = ?3, summary = ?4, note = ?5, next_at = ?6,
                next_why = ?7, cost_usd = ?8
             WHERE id = ?1",
            params![
                id,
                ts(now),
                end.outcome,
                end.summary,
                end.note,
                end.next_at.map(ts),
                end.next_why,
                end.cost_usd,
            ],
        )?;
        Ok(())
    }

    /// 턴이 쥔 깨움을 놓는다(실패한 턴): 처음 실패면 다시 기다리게, 두 번째면 버린다. 같은 key가 이미 새로 기다리고
    /// 있으면 돌려놓을 것을 버린다.
    pub fn release_ponder_wakes(&self, turn: i64, now: DateTime<Utc>) -> Result<PonderReleased> {
        let tx = self.conn.unchecked_transaction()?;
        let mut out = PonderReleased::default();
        for w in self.ponder_wakes_where("turn = ?1 AND dropped_at IS NULL", params![turn])? {
            let tries = w.tries + 1;
            let newer: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM ponder_wakes
                        WHERE key = ?1 AND turn IS NULL AND dropped_at IS NULL)",
                params![w.key],
                |r| r.get(0),
            )?;
            if tries >= PONDER_WAKE_MAX_TRIES || newer {
                tx.execute(
                    "UPDATE ponder_wakes SET tries = ?2, dropped_at = ?3 WHERE id = ?1",
                    params![w.id, tries, ts(now)],
                )?;
                out.dropped += 1;
            } else {
                tx.execute(
                    "UPDATE ponder_wakes SET tries = ?2, turn = NULL WHERE id = ?1",
                    params![w.id, tries],
                )?;
                out.returned += 1;
            }
        }
        tx.commit()?;
        Ok(out)
    }

    /// 아직 `running`인 턴을 모두 `failed`로 닫고(까닭은 요약에) 쥔 깨움을 놓는다(데몬이 다시 떴을 때). (닫은 턴 수, 놓은 결과).
    pub fn close_running_ponder_turns(
        &self,
        why: &str,
        now: DateTime<Utc>,
    ) -> Result<(usize, PonderReleased)> {
        let ids: Vec<i64> = {
            let mut stmt = self
                .conn
                .prepare("SELECT id FROM ponder_turns WHERE outcome = 'running' ORDER BY id")?;
            stmt.query_map([], |r| r.get(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        let mut released = PonderReleased::default();
        for id in &ids {
            self.conn.execute(
                "UPDATE ponder_turns SET outcome = 'failed', ended_at = ?2, summary = ?3 WHERE id = ?1",
                params![id, ts(now), why],
            )?;
            let r = self.release_ponder_wakes(*id, now)?;
            released.returned += r.returned;
            released.dropped += r.dropped;
        }
        Ok((ids.len(), released))
    }

    pub fn ponder_turn(&self, id: i64) -> Result<Option<PonderTurn>> {
        let raw = self
            .conn
            .query_row(
                &format!("SELECT {TURN_COLUMNS} FROM ponder_turns WHERE id = ?1"),
                params![id],
                raw_turn,
            )
            .optional()?;
        raw.map(RawTurn::parse).transpose()
    }

    /// 최근 턴(새것부터).
    pub fn recent_ponder_turns(&self, limit: usize) -> Result<Vec<PonderTurn>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {TURN_COLUMNS} FROM ponder_turns ORDER BY at DESC, id DESC LIMIT ?1"
        ))?;
        let raw = stmt
            .query_map(params![limit as i64], raw_turn)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        raw.into_iter().map(RawTurn::parse).collect()
    }

    /// `since` 뒤에 시작한 턴(오래된 것부터). 꿈의 되새김이 그날의 숙고를 재료로 읽는다(결정 0079 B2).
    pub fn ponder_turns_since(&self, since: DateTime<Utc>) -> Result<Vec<PonderTurn>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {TURN_COLUMNS} FROM ponder_turns WHERE at >= ?1 ORDER BY at, id"
        ))?;
        let raw = stmt
            .query_map(params![ts(since)], raw_turn)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        raw.into_iter().map(RawTurn::parse).collect()
    }

    /// 실행 하나가 속한 턴(그 턴의 실행이거나 그 실행에 이어 붙인 `-retry`·`-report` 실행). 가장 최근 턴.
    pub fn ponder_turn_of_run(&self, run_id: &str) -> Result<Option<PonderTurn>> {
        let raw = self
            .conn
            .query_row(
                &format!(
                    "SELECT {TURN_COLUMNS} FROM ponder_turns
                     WHERE run_id = ?1 OR (length(?1) > length(run_id) AND substr(?1, 1, length(run_id) + 1) = run_id || '-')
                     ORDER BY at DESC, id DESC LIMIT 1"
                ),
                params![run_id],
                raw_turn,
            )
            .optional()?;
        raw.map(RawTurn::parse).transpose()
    }

    /// 턴에 라벨을 단다(`None`이면 뗀다). 그 턴이 있으면 `true`.
    pub fn label_ponder_turn(
        &self,
        id: i64,
        label: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE ponder_turns SET label = ?2, labeled_at = ?3 WHERE id = ?1",
            params![id, label, label.map(|_| ts(now))],
        )? > 0)
    }

    /// 생각 로그 한 줄에 그 줄을 만든·쓴 숙고 턴을 적는다. 바뀌었으면 `true`.
    pub fn set_thought_turn(&self, thought: i64, turn: i64) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE thoughts SET turn = ?2 WHERE id = ?1",
            params![thought, turn],
        )? > 0)
    }

    /// 생각 로그 한 줄의 숙고 턴.
    pub fn thought_turn(&self, thought: i64) -> Result<Option<i64>> {
        Ok(self
            .conn
            .query_row(
                "SELECT turn FROM thoughts WHERE id = ?1",
                params![thought],
                |r| r.get::<_, Option<i64>>(0),
            )
            .optional()?
            .flatten())
    }

    /// 오래된 턴과 깨움 기록을 지운다(도는 턴과 기다리는 깨움은 두고). 지운 턴 수.
    pub fn prune_ponder(&self, now: DateTime<Utc>) -> Result<usize> {
        let before = ts(now - Duration::days(KEEP_PONDER_DAYS));
        let n = self.conn.execute(
            "DELETE FROM ponder_turns WHERE at < ?1 AND outcome != 'running'",
            params![before],
        )?;
        self.conn.execute(
            "DELETE FROM ponder_wakes WHERE at < ?1 AND (turn IS NOT NULL OR dropped_at IS NOT NULL)",
            params![before],
        )?;
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::at;

    fn wake<'a>(kind: &'a str, key: &'a str, text: &'a str, urgent: bool) -> NewPonderWake<'a> {
        NewPonderWake {
            kind,
            key,
            text,
            urgent,
            tainted: true,
        }
    }

    #[test]
    fn waking_keeps_one_waiting_row_per_key_and_its_first_time() {
        let s = Store::open_in_memory().unwrap();
        let (a, new_a) = s
            .put_ponder_wake(&wake("gate", "gate:1", "첫 글", false), at(9, 0))
            .unwrap();
        assert!(new_a);
        let (b, new_b) = s
            .put_ponder_wake(&wake("self", "self:x", "정한 때", false), at(9, 5))
            .unwrap();
        assert!(new_b && b != a);
        // 같은 key를 다시 넣으면 글만 새로 고치고 급함은 더한다. 기다리기 시작한 때는 그대로다.
        let (again, new_again) = s
            .put_ponder_wake(&wake("gate", "gate:1", "새 글", true), at(9, 10))
            .unwrap();
        assert_eq!((again, new_again), (a, false));
        let waiting = s.waiting_ponder_wakes().unwrap();
        assert_eq!(waiting.len(), 2);
        let first = waiting.iter().find(|w| w.key == "gate:1").unwrap();
        assert_eq!(first.text, "새 글");
        assert!(first.urgent && first.tainted);
        assert_eq!(first.at, at(9, 0));
        assert_eq!(waiting[0].key, "gate:1", "오래 기다린 것부터");
        // 급하지 않게 다시 넣어도 급함은 내려가지 않는다.
        s.put_ponder_wake(&wake("gate", "gate:1", "또", false), at(9, 11))
            .unwrap();
        assert!(
            s.waiting_ponder_wakes()
                .unwrap()
                .iter()
                .any(|w| w.key == "gate:1" && w.urgent)
        );
    }

    #[test]
    fn a_turn_takes_every_waiting_wake_and_keeps_its_record() {
        let s = Store::open_in_memory().unwrap();
        s.put_ponder_wake(&wake("gate", "gate:1", "메일 셋", false), at(9, 0))
            .unwrap();
        s.put_ponder_wake(&wake("manual", "manual:1", "점검", true), at(9, 1))
            .unwrap();
        let (turn, took) = s
            .start_ponder_turn("ponder-a", "sess-1", at(9, 20))
            .unwrap();
        assert_eq!(took.len(), 2);
        assert!(took.iter().all(|w| w.turn == Some(turn)));
        assert!(s.waiting_ponder_wakes().unwrap().is_empty());
        // 턴이 도는 동안 온 깨움은 다음 턴의 것이다.
        s.put_ponder_wake(&wake("self", "self:2", "다음", false), at(9, 21))
            .unwrap();
        assert_eq!(s.waiting_ponder_wakes().unwrap().len(), 1);
        let t = s.ponder_turn(turn).unwrap().unwrap();
        assert_eq!(t.outcome, "running");
        assert_eq!(
            (t.run_id.as_str(), t.session.as_str()),
            ("ponder-a", "sess-1")
        );
        let kinds: Vec<&str> = t
            .wakes
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|w| w["kind"].as_str())
            .collect();
        assert!(kinds.contains(&"gate") && kinds.contains(&"manual"));
        s.finish_ponder_turn(
            turn,
            &PonderTurnEnd {
                outcome: "acted",
                summary: "의제를 고쳤다",
                note: "내일 아침에 다시",
                next_at: Some(at(12, 0)),
                next_why: "점심 뒤 확인",
                cost_usd: 0.04,
            },
            at(9, 22),
        )
        .unwrap();
        let t = s.ponder_turn(turn).unwrap().unwrap();
        assert_eq!(t.outcome, "acted");
        assert_eq!(t.ended_at, Some(at(9, 22)));
        assert_eq!(t.next_at, Some(at(12, 0)));
        assert_eq!(
            (t.note.as_str(), t.next_why.as_str()),
            ("내일 아침에 다시", "점심 뒤 확인")
        );
        assert!((t.cost_usd - 0.04).abs() < 1e-9);
        assert_eq!(s.ponder_wakes_of_turn(turn).unwrap().len(), 2);
        assert_eq!(s.recent_ponder_turns(5).unwrap()[0].id, turn);
    }

    #[test]
    fn failed_turns_return_their_wakes_once_then_drop_them() {
        let s = Store::open_in_memory().unwrap();
        s.put_ponder_wake(&wake("gate", "gate:1", "첫", false), at(9, 0))
            .unwrap();
        s.put_ponder_wake(&wake("task", "task:t1", "작업 끝", false), at(9, 1))
            .unwrap();
        let (t1, _) = s.start_ponder_turn("ponder-1", "s", at(9, 10)).unwrap();
        // 턴이 도는 동안 같은 key가 새로 왔다: 실패한 턴의 것은 돌려놓지 않고 버린다.
        s.put_ponder_wake(&wake("gate", "gate:1", "새 글", false), at(9, 11))
            .unwrap();
        let r = s.release_ponder_wakes(t1, at(9, 12)).unwrap();
        assert_eq!(
            r,
            PonderReleased {
                returned: 1,
                dropped: 1
            }
        );
        let waiting = s.waiting_ponder_wakes().unwrap();
        assert_eq!(waiting.len(), 2);
        assert!(
            waiting
                .iter()
                .any(|w| w.key == "gate:1" && w.text == "새 글" && w.tries == 0)
        );
        let task = waiting.iter().find(|w| w.key == "task:t1").unwrap();
        assert_eq!((task.tries, task.turn), (1, None));
        assert_eq!(task.at, at(9, 1), "돌려놓아도 기다리기 시작한 때는 그대로");
        // 두 번째 실패면 버린다.
        let (t2, took) = s.start_ponder_turn("ponder-2", "s", at(9, 20)).unwrap();
        assert_eq!(took.len(), 2);
        let r = s.release_ponder_wakes(t2, at(9, 21)).unwrap();
        assert_eq!(
            r,
            PonderReleased {
                returned: 1,
                dropped: 1
            }
        );
        let waiting = s.waiting_ponder_wakes().unwrap();
        assert_eq!(waiting.len(), 1);
        assert_eq!((waiting[0].key.as_str(), waiting[0].tries), ("gate:1", 1));
        let dropped = s
            .ponder_wakes_of_turn(t2)
            .unwrap()
            .into_iter()
            .find(|w| w.key == "task:t1")
            .unwrap();
        assert_eq!(dropped.dropped_at, Some(at(9, 21)));
    }

    #[test]
    fn restart_closes_running_turns_and_returns_their_wakes() {
        let s = Store::open_in_memory().unwrap();
        s.put_ponder_wake(&wake("self", "self:1", "정한 때", false), at(9, 0))
            .unwrap();
        let (done, _) = s.start_ponder_turn("ponder-done", "s", at(8, 0)).unwrap();
        s.finish_ponder_turn(
            done,
            &PonderTurnEnd {
                outcome: "idle",
                ..PonderTurnEnd::default()
            },
            at(8, 1),
        )
        .unwrap();
        s.put_ponder_wake(&wake("self", "self:2", "다음 때", false), at(9, 0))
            .unwrap();
        let (running, _) = s.start_ponder_turn("ponder-run", "s", at(9, 5)).unwrap();
        let (n, r) = s
            .close_running_ponder_turns("데몬이 다시 떠 끊겼다", at(9, 30))
            .unwrap();
        assert_eq!((n, r.returned, r.dropped), (1, 1, 0));
        let t = s.ponder_turn(running).unwrap().unwrap();
        assert_eq!(t.outcome, "failed");
        assert_eq!(t.summary, "데몬이 다시 떠 끊겼다");
        assert_eq!(t.ended_at, Some(at(9, 30)));
        assert_eq!(s.ponder_turn(done).unwrap().unwrap().outcome, "idle");
        let waiting = s.waiting_ponder_wakes().unwrap();
        assert_eq!(waiting.len(), 1);
        assert_eq!(waiting[0].key, "self:2");
        assert_eq!(s.close_running_ponder_turns("x", at(9, 31)).unwrap().0, 0);
    }

    #[test]
    fn stale_wakes_are_dropped_and_old_records_pruned() {
        let s = Store::open_in_memory().unwrap();
        let old = at(9, 0) - Duration::days(91);
        s.put_ponder_wake(&wake("gate", "gate:old", "옛 것", false), old)
            .unwrap();
        let (t, _) = s.start_ponder_turn("ponder-old", "s", old).unwrap();
        s.finish_ponder_turn(
            t,
            &PonderTurnEnd {
                outcome: "idle",
                ..PonderTurnEnd::default()
            },
            old,
        )
        .unwrap();
        s.put_ponder_wake(
            &wake("gate", "gate:a", "어제", false),
            at(9, 0) - Duration::hours(25),
        )
        .unwrap();
        s.put_ponder_wake(&wake("gate", "gate:b", "오늘", false), at(9, 0))
            .unwrap();
        assert_eq!(
            s.drop_stale_ponder_wakes(at(9, 30) - Duration::hours(24), at(9, 30))
                .unwrap(),
            1
        );
        let waiting = s.waiting_ponder_wakes().unwrap();
        assert_eq!(waiting.len(), 1);
        assert_eq!(waiting[0].key, "gate:b");
        assert_eq!(s.prune_ponder(at(9, 30)).unwrap(), 1);
        assert!(s.ponder_turn(t).unwrap().is_none());
        assert!(s.ponder_wakes_of_turn(t).unwrap().is_empty());
        // 기다리는 깨움과 최근 것은 남는다.
        assert_eq!(s.waiting_ponder_wakes().unwrap().len(), 1);
    }

    #[test]
    fn thoughts_carry_their_turn_and_agenda_has_the_fired_column() {
        let s = Store::open_in_memory().unwrap();
        let id = s
            .add_thought(
                &crate::NewThought {
                    mode: "gate",
                    decision: "wake",
                    ..crate::NewThought::default()
                },
                at(9, 0),
            )
            .unwrap();
        assert_eq!(s.thought_turn(id).unwrap(), None);
        assert!(s.set_thought_turn(id, 7).unwrap());
        assert_eq!(s.thought_turn(id).unwrap(), Some(7));
        assert!(!s.set_thought_turn(id + 100, 7).unwrap());
        let has = |table: &str, col: &str| -> bool {
            s.conn
                .prepare(&format!("SELECT {col} FROM {table} LIMIT 1"))
                .is_ok()
        };
        assert!(has("agenda_items", "wake_fired_at"));
        assert!(has("agenda_items", "wake_set_at"));
        assert!(has("agenda_items", "review_fired_at"));
        assert!(has("thoughts", "speech"));
    }

    /// 라-1b: 실행 ID로 턴을 찾고(이어 붙인 실행도), 턴에 라벨을 달고, 숙고가 건 말은 글과 턴을 지닌다.
    #[test]
    fn turns_are_found_by_their_runs_and_speeches_keep_their_text() {
        let s = Store::open_in_memory().unwrap();
        let (a, _) = s.start_ponder_turn("ponder-aa", "sess", at(9, 0)).unwrap();
        let (b, _) = s.start_ponder_turn("ponder-aab", "sess", at(9, 5)).unwrap();
        let find = |run: &str| s.ponder_turn_of_run(run).unwrap().map(|t| t.id);
        assert_eq!(find("ponder-aa"), Some(a));
        assert_eq!(find("ponder-aa-retry"), Some(a));
        assert_eq!(find("ponder-aa-retry-report"), Some(a));
        assert_eq!(find("ponder-aab"), Some(b));
        assert_eq!(find("ponder-a"), None);
        assert_eq!(find("chat-1"), None);

        assert!(s.label_ponder_turn(a, Some("good"), at(10, 0)).unwrap());
        let t = s.ponder_turn(a).unwrap().unwrap();
        assert_eq!(t.label.as_deref(), Some("good"));
        assert!(t.labeled_at.is_some());
        assert!(s.label_ponder_turn(a, None, at(10, 1)).unwrap());
        let t = s.ponder_turn(a).unwrap().unwrap();
        assert!(t.label.is_none() && t.labeled_at.is_none());
        assert!(
            !s.label_ponder_turn(b + 100, Some("bad"), at(10, 2))
                .unwrap()
        );

        let said = s
            .add_thought(
                &crate::NewThought {
                    mode: "ponder",
                    decision: "say",
                    candidates: json!([]),
                    speech: Some("오늘 마감 잊지 마"),
                    turn: Some(a),
                    delivery: Some("pending"),
                    ..crate::NewThought::default()
                },
                at(9, 1),
            )
            .unwrap();
        s.add_thought(
            &crate::NewThought {
                mode: "gate",
                decision: "wake",
                ..crate::NewThought::default()
            },
            at(9, 2),
        )
        .unwrap();
        let got = s.thought(said).unwrap().unwrap();
        assert_eq!(got.speech.as_deref(), Some("오늘 마감 잊지 마"));
        assert_eq!(got.turn, Some(a));
        assert_eq!(got.score, None);
        let speeches = s.ponder_speeches_since(at(9, 0)).unwrap();
        assert_eq!(speeches.len(), 1);
        assert_eq!(speeches[0].id, said);
        assert!(s.ponder_speeches_since(at(9, 2)).unwrap().is_empty());
    }
}
