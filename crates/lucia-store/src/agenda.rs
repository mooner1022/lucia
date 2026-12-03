//! 의제(결정 0078 A2-나): Lucia가 하려는 것의 목록. 판단(검증, 맥락, 틀)은 데몬(`luciad::agenda`)이 하고, 여기는
//! 저장만 한다.
//!
//! - 열린 항목(하려 함·하는 중·기다림)은 [`MAX_OPEN_AGENDA`]개까지다. 넘으면 [`StoreError::Full`].
//! - 끝·접음으로 바꾸면 닫힌 때(`closed_at`)를 적고, 다시 열면 지운다(되돌리기가 닫은 고치기를 되돌릴 때).
//! - 순서(`position`)를 바꾸는 것은 "고친 것"이 아니다: 고친 때(`updated_at`)를 건드리지 않는다(되돌리기의 "그 뒤에
//!   다시 고쳤나"와 오래 멈춘 항목 찾기가 사용자의 순서 바꾸기에 흔들리지 않게).

use chrono::{DateTime, Utc};
use rusqlite::{OptionalExtension as _, params};
use serde_json::Value;

use crate::{Result, Store, StoreError, parse_ts, ts};

/// 열린 항목 상한 [제안](계획서 4.6).
pub const MAX_OPEN_AGENDA: usize = 30;

/// 상태(저장 값). 앞의 셋이 열린 상태다.
pub const AGENDA_STATUSES: [&str; 5] = ["planned", "doing", "waiting", "done", "dropped"];

/// 열린 상태인가(하려 함·하는 중·기다림).
pub fn agenda_open_status(status: &str) -> bool {
    matches!(status, "planned" | "doing" | "waiting")
}

/// 의제 항목 하나.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct AgendaItem {
    pub id: String,
    pub title: String,
    pub why: String,
    pub next_step: String,
    pub status: String,
    pub review_at: Option<DateTime<Utc>>,
    /// 깨울 조건(JSON 배열).
    pub wake: Value,
    pub links: Vec<String>,
    pub note: String,
    pub position: i64,
    /// `lucia` | `user`.
    pub origin: String,
    pub tainted: bool,
    pub run_id: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub closed_at: Option<DateTime<Utc>>,
    /// 깨울 조건을 건 때(넣을 때, wake를 고칠 때). 메일·상황판 조건은 이 뒤의 것만 본다.
    pub wake_set_at: Option<DateTime<Utc>>,
    /// 깨울 조건이 한 번 깨운 때. wake를 다시 걸면 비운다.
    pub wake_fired_at: Option<DateTime<Utc>>,
    /// 다시 볼 때(review_at)가 지나 한 번 깨운 때. review_at을 고치면 비운다.
    pub review_fired_at: Option<DateTime<Utc>>,
}

impl AgendaItem {
    pub fn is_open(&self) -> bool {
        agenda_open_status(&self.status)
    }
}

/// 새 항목. 순서는 맨 아래로 정한다.
#[derive(Debug, Clone)]
pub struct NewAgendaItem<'a> {
    pub id: &'a str,
    pub title: &'a str,
    pub why: &'a str,
    pub next_step: &'a str,
    /// 열린 상태여야 한다(보통 `planned`).
    pub status: &'a str,
    pub review_at: Option<DateTime<Utc>>,
    pub wake: &'a Value,
    pub links: &'a [String],
    pub note: &'a str,
    pub origin: &'a str,
    pub tainted: bool,
    pub run_id: Option<&'a str>,
}

/// 고칠 것. `None`이면 그대로 둔다. `review_at`의 `Some(None)`은 지운다.
#[derive(Debug, Clone, Default)]
pub struct AgendaPatch<'a> {
    pub title: Option<&'a str>,
    pub why: Option<&'a str>,
    pub next_step: Option<&'a str>,
    pub status: Option<&'a str>,
    pub review_at: Option<Option<DateTime<Utc>>>,
    pub wake: Option<&'a Value>,
    pub links: Option<&'a [String]>,
    pub note: Option<&'a str>,
    /// 외부 글 출처 표시. 상황판처럼 켜기만 쓴다(호출자가 정한다). 다른 칸이 바뀔 때만 함께 적는다(이것만으로는
    /// 고친 것이 아니다: 같은 값을 다시 보낸 실행이 표시만 바꾸지 않게).
    pub tainted: Option<bool>,
}

const COLUMNS: &str = "id, title, why, next_step, status, review_at, wake, links, note, position, origin, \
     tainted, run_id, created_at, updated_at, closed_at, wake_set_at, wake_fired_at, review_fired_at";

fn opt_ts(v: Option<String>) -> Option<DateTime<Utc>> {
    v.and_then(|s| parse_ts(&s).ok())
}

fn item_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<AgendaItem> {
    let wake: String = r.get(6)?;
    let links: String = r.get(7)?;
    let created: String = r.get(13)?;
    let updated: String = r.get(14)?;
    Ok(AgendaItem {
        id: r.get(0)?,
        title: r.get(1)?,
        why: r.get(2)?,
        next_step: r.get(3)?,
        status: r.get(4)?,
        review_at: opt_ts(r.get(5)?),
        wake: serde_json::from_str(&wake).unwrap_or_else(|_| Value::Array(Vec::new())),
        links: serde_json::from_str(&links).unwrap_or_default(),
        note: r.get(8)?,
        position: r.get(9)?,
        origin: r.get(10)?,
        tainted: r.get::<_, i64>(11)? != 0,
        run_id: r.get(12)?,
        created_at: parse_ts(&created).unwrap_or_default(),
        updated_at: parse_ts(&updated).unwrap_or_default(),
        closed_at: opt_ts(r.get(15)?),
        wake_set_at: opt_ts(r.get(16)?),
        wake_fired_at: opt_ts(r.get(17)?),
        review_fired_at: opt_ts(r.get(18)?),
    })
}

fn check_status(status: &str) -> Result<()> {
    if AGENDA_STATUSES.contains(&status) {
        Ok(())
    } else {
        Err(StoreError::Invalid(format!(
            "의제 상태는 {} 가운데 하나다({status})",
            AGENDA_STATUSES.join(", ")
        )))
    }
}

fn full() -> StoreError {
    StoreError::Full(format!(
        "열린 의제가 {MAX_OPEN_AGENDA}개라 더 넣지 않았다. 끝난 것을 닫거나 접은 뒤 다시 넣는다"
    ))
}

impl Store {
    fn agenda_open_count(&self) -> Result<usize> {
        let n: i64 = self.conn.query_row(
            "SELECT count(*) FROM agenda_items WHERE status IN ('planned', 'doing', 'waiting')",
            [],
            |r| r.get(0),
        )?;
        Ok(n as usize)
    }

    /// 항목을 넣는다(맨 아래로). 열린 항목이 상한이면 [`StoreError::Full`].
    pub fn agenda_add(&self, new: &NewAgendaItem<'_>, now: DateTime<Utc>) -> Result<AgendaItem> {
        check_status(new.status)?;
        if !agenda_open_status(new.status) {
            return Err(StoreError::Invalid(
                "새 의제는 열린 상태(planned, doing, waiting)로 넣는다".into(),
            ));
        }
        if self.agenda_open_count()? >= MAX_OPEN_AGENDA {
            return Err(full());
        }
        let position: i64 = self.conn.query_row(
            "SELECT COALESCE(MAX(position), 0) + 1 FROM agenda_items",
            [],
            |r| r.get(0),
        )?;
        self.conn.execute(
            &format!(
                "INSERT INTO agenda_items ({COLUMNS})
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?14, NULL, ?14, NULL, NULL)"
            ),
            params![
                new.id,
                new.title,
                new.why,
                new.next_step,
                new.status,
                new.review_at.map(ts),
                new.wake.to_string(),
                serde_json::to_string(new.links)?,
                new.note,
                position,
                new.origin,
                new.tainted as i64,
                new.run_id,
                ts(now),
            ],
        )?;
        self.agenda_item(new.id)?
            .ok_or_else(|| StoreError::Corrupt(format!("넣은 의제를 찾지 못했다: {}", new.id)))
    }

    pub fn agenda_item(&self, id: &str) -> Result<Option<AgendaItem>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {COLUMNS} FROM agenda_items WHERE id = ?1"),
                params![id],
                item_row,
            )
            .optional()?)
    }

    /// 열린 항목(순서대로).
    pub fn agenda_open(&self) -> Result<Vec<AgendaItem>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM agenda_items WHERE status IN ('planned', 'doing', 'waiting')
             ORDER BY position, created_at, id"
        ))?;
        let rows = stmt.query_map([], item_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// 최근에 닫힌 항목(닫은 때 최근 것부터).
    pub fn agenda_recent_closed(&self, limit: usize) -> Result<Vec<AgendaItem>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM agenda_items WHERE status IN ('done', 'dropped')
             ORDER BY COALESCE(closed_at, updated_at) DESC, id LIMIT ?1"
        ))?;
        let rows = stmt.query_map(params![limit as i64], item_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// `since` 뒤로 고친 것이 없는 열린 항목(오래 멈춘 의제, 꿈이 쓴다).
    pub fn agenda_stale(&self, since: DateTime<Utc>) -> Result<Vec<AgendaItem>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM agenda_items WHERE status IN ('planned', 'doing', 'waiting')
               AND updated_at < ?1
             ORDER BY position, created_at, id"
        ))?;
        let rows = stmt.query_map(params![ts(since)], item_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// 항목을 고치고 고치기 전 값을 돌려준다(되돌릴 자료). 없는 항목이면 `None`. 바뀐 것이 없으면 아무것도 쓰지
    /// 않는다(고친 때도 그대로). 끝·접음으로 바꾸면 닫힌 때를 적고, 닫힌 항목을 다시 열면 지운다(그때 열린 항목이
    /// 상한이면 [`StoreError::Full`]). 열린 항목만 고치게 하는 규칙은 호출자가 둔다(되돌리기는 닫힌 항목도 다시 연다).
    ///
    /// wake를 주면 깨울 조건을 다시 건다(건 때를 지금으로, 깨운 때를 비운다): 값이 다르거나, 같아도 이미 한 번
    /// 깨웠으면(Lucia가 같은 조건을 다시 거는 것). review_at이 바뀌면 그때의 깨운 때를 비운다.
    pub fn agenda_update(
        &self,
        id: &str,
        patch: &AgendaPatch<'_>,
        now: DateTime<Utc>,
    ) -> Result<Option<AgendaItem>> {
        let Some(old) = self.agenda_item(id)? else {
            return Ok(None);
        };
        if let Some(s) = patch.status {
            check_status(s)?;
        }
        let title = patch.title.unwrap_or(&old.title);
        let why = patch.why.unwrap_or(&old.why);
        let next_step = patch.next_step.unwrap_or(&old.next_step);
        let status = patch.status.unwrap_or(&old.status);
        let review_at = patch.review_at.unwrap_or(old.review_at);
        let wake = patch.wake.cloned().unwrap_or_else(|| old.wake.clone());
        let links = patch
            .links
            .map(<[String]>::to_vec)
            .unwrap_or_else(|| old.links.clone());
        let note = patch.note.unwrap_or(&old.note);
        let tainted = patch.tainted.unwrap_or(old.tainted);
        let rearm = patch
            .wake
            .is_some_and(|w| *w != old.wake || old.wake_fired_at.is_some());
        let changed = rearm
            || title != old.title
            || why != old.why
            || next_step != old.next_step
            || status != old.status
            || review_at != old.review_at
            || wake != old.wake
            || links != old.links
            || note != old.note;
        if !changed {
            return Ok(Some(old));
        }
        let was_open = old.is_open();
        let now_open = agenda_open_status(status);
        if !was_open && now_open && self.agenda_open_count()? >= MAX_OPEN_AGENDA {
            return Err(full());
        }
        let closed_at = match (was_open, now_open) {
            (true, false) => Some(now),
            (false, false) => old.closed_at,
            (_, true) => None,
        };
        let (wake_set_at, wake_fired_at) = if rearm {
            (Some(now), None)
        } else {
            (old.wake_set_at, old.wake_fired_at)
        };
        let review_fired_at = if review_at == old.review_at {
            old.review_fired_at
        } else {
            None
        };
        self.conn.execute(
            "UPDATE agenda_items SET title = ?2, why = ?3, next_step = ?4, status = ?5, review_at = ?6,
                wake = ?7, links = ?8, note = ?9, tainted = ?10, updated_at = ?11, closed_at = ?12,
                wake_set_at = ?13, wake_fired_at = ?14, review_fired_at = ?15
             WHERE id = ?1",
            params![
                id,
                title,
                why,
                next_step,
                status,
                review_at.map(ts),
                wake.to_string(),
                serde_json::to_string(&links)?,
                note,
                tainted as i64,
                ts(now),
                closed_at.map(ts),
                wake_set_at.map(ts),
                wake_fired_at.map(ts),
                review_fired_at.map(ts),
            ],
        )?;
        Ok(Some(old))
    }

    /// 깨울 조건이 깨웠다고 적는다(다시 걸 때까지 다시 깨우지 않는다). 고친 때는 그대로 둔다.
    pub fn agenda_wake_fired(&self, id: &str, now: DateTime<Utc>) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE agenda_items SET wake_fired_at = ?2 WHERE id = ?1",
            params![id, ts(now)],
        )? > 0)
    }

    /// 다시 볼 때(review_at)가 지나 깨웠다고 적는다(같은 review_at으로는 다시 깨우지 않는다). 고친 때는 그대로 둔다.
    pub fn agenda_review_fired(&self, id: &str, now: DateTime<Utc>) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE agenda_items SET review_fired_at = ?2 WHERE id = ?1",
            params![id, ts(now)],
        )? > 0)
    }

    /// 열린 항목 하나를 바로 위(`up`) 또는 아래 이웃과 자리를 바꾼다. 움직였으면 `true`(맨 위·맨 아래거나 열린
    /// 항목이 아니면 `false`). 고친 때는 그대로 둔다.
    pub fn agenda_move(&self, id: &str, up: bool) -> Result<bool> {
        let open = self.agenda_open()?;
        let Some(i) = open.iter().position(|a| a.id == id) else {
            return Ok(false);
        };
        let j = if up {
            match i.checked_sub(1) {
                Some(j) => j,
                None => return Ok(false),
            }
        } else if i + 1 < open.len() {
            i + 1
        } else {
            return Ok(false);
        };
        let (a, b) = (&open[i], &open[j]);
        // 같은 자리(옛 자료)면 이웃 자리를 하나 비켜 준다.
        let (pa, pb) = if a.position == b.position {
            if up {
                (b.position, b.position + 1)
            } else {
                (b.position + 1, b.position)
            }
        } else {
            (b.position, a.position)
        };
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "UPDATE agenda_items SET position = ?2 WHERE id = ?1",
            params![a.id, pa],
        )?;
        tx.execute(
            "UPDATE agenda_items SET position = ?2 WHERE id = ?1",
            params![b.id, pb],
        )?;
        tx.commit()?;
        Ok(true)
    }

    /// 순서 값을 바로 정한다. 없는 항목이면 `false`. 고친 때는 그대로 둔다.
    pub fn agenda_set_position(&self, id: &str, position: i64) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE agenda_items SET position = ?2 WHERE id = ?1",
            params![id, position],
        )? > 0)
    }

    /// 항목을 지운다(사용자만 쓴다). 지웠으면 `true`.
    pub fn agenda_delete(&self, id: &str) -> Result<bool> {
        Ok(self
            .conn
            .execute("DELETE FROM agenda_items WHERE id = ?1", params![id])?
            > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, TimeZone};

    fn at(h: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 3, h, 0, 0).unwrap()
    }

    fn add(store: &Store, id: &str, title: &str, now: DateTime<Utc>) -> Result<AgendaItem> {
        let wake = serde_json::json!([{"type": "present"}]);
        let links = vec!["task:task-1".to_owned()];
        store.agenda_add(
            &NewAgendaItem {
                id,
                title,
                why: "까닭",
                next_step: "다음",
                status: "planned",
                review_at: None,
                wake: &wake,
                links: &links,
                note: "",
                origin: "lucia",
                tainted: false,
                run_id: Some("briefing-1"),
            },
            now,
        )
    }

    #[test]
    fn open_items_are_capped_and_new_ones_go_to_the_bottom() {
        let store = Store::open_in_memory().unwrap();
        for i in 0..MAX_OPEN_AGENDA {
            let item = add(&store, &format!("ag-{i}"), &format!("일 {i}"), at(1)).unwrap();
            assert_eq!(item.position, i as i64 + 1);
            assert_eq!(item.wake[0]["type"], "present");
            assert_eq!(item.links, vec!["task:task-1".to_owned()]);
        }
        let err = add(&store, "ag-over", "하나 더", at(1)).unwrap_err();
        assert!(matches!(err, StoreError::Full(_)), "{err:?}");
        assert!(err.to_string().contains("30개"), "{err}");
        // 하나를 닫으면 다시 넣을 수 있다.
        store
            .agenda_update(
                "ag-0",
                &AgendaPatch {
                    status: Some("done"),
                    ..AgendaPatch::default()
                },
                at(2),
            )
            .unwrap();
        add(&store, "ag-over", "하나 더", at(2)).unwrap();
        assert_eq!(store.agenda_open().unwrap().len(), MAX_OPEN_AGENDA);
        // 닫힌 것을 다시 열면 상한을 넘으므로 받지 않는다.
        let reopen = store
            .agenda_update(
                "ag-0",
                &AgendaPatch {
                    status: Some("doing"),
                    ..AgendaPatch::default()
                },
                at(3),
            )
            .unwrap_err();
        assert!(matches!(reopen, StoreError::Full(_)));
        // 닫힌 상태로 넣거나 모르는 상태는 받지 않는다.
        let wake = serde_json::json!([]);
        let bad = store.agenda_add(
            &NewAgendaItem {
                id: "ag-bad",
                title: "x",
                why: "",
                next_step: "",
                status: "done",
                review_at: None,
                wake: &wake,
                links: &[],
                note: "",
                origin: "user",
                tainted: false,
                run_id: None,
            },
            at(3),
        );
        assert!(matches!(bad, Err(StoreError::Invalid(_))));
    }

    #[test]
    fn moving_swaps_neighbours_and_keeps_the_edit_time() {
        let store = Store::open_in_memory().unwrap();
        for id in ["ag-a", "ag-b", "ag-c"] {
            add(&store, id, id, at(1)).unwrap();
        }
        let order = || {
            store
                .agenda_open()
                .unwrap()
                .into_iter()
                .map(|a| a.id)
                .collect::<Vec<_>>()
        };
        assert!(store.agenda_move("ag-c", true).unwrap());
        assert_eq!(order(), ["ag-a", "ag-c", "ag-b"]);
        assert!(!store.agenda_move("ag-a", true).unwrap(), "맨 위");
        assert!(!store.agenda_move("ag-b", false).unwrap(), "맨 아래");
        assert!(store.agenda_move("ag-a", false).unwrap());
        assert_eq!(order(), ["ag-c", "ag-a", "ag-b"]);
        assert!(!store.agenda_move("없음", true).unwrap());
        // 순서 바꾸기는 고친 것이 아니다.
        assert!(
            store
                .agenda_open()
                .unwrap()
                .iter()
                .all(|a| a.updated_at == at(1))
        );
        // 같은 자리에 있던 옛 자료도 움직인다.
        assert!(store.agenda_set_position("ag-b", 0).unwrap());
        assert!(store.agenda_set_position("ag-c", 0).unwrap());
        let first = order()[0].clone();
        assert!(store.agenda_move(&order()[1], true).unwrap());
        assert_ne!(order()[0], first);
        // 닫힌 항목은 움직이지 않는다.
        store
            .agenda_update(
                "ag-a",
                &AgendaPatch {
                    status: Some("dropped"),
                    ..AgendaPatch::default()
                },
                at(2),
            )
            .unwrap();
        assert!(!store.agenda_move("ag-a", true).unwrap());
    }

    #[test]
    fn status_changes_set_and_clear_the_close_time() {
        let store = Store::open_in_memory().unwrap();
        add(&store, "ag-1", "보고서", at(1)).unwrap();
        let set = |status: &'static str, when: DateTime<Utc>| {
            store
                .agenda_update(
                    "ag-1",
                    &AgendaPatch {
                        status: Some(status),
                        ..AgendaPatch::default()
                    },
                    when,
                )
                .unwrap()
                .unwrap()
        };
        set("doing", at(2));
        assert!(
            store
                .agenda_item("ag-1")
                .unwrap()
                .unwrap()
                .closed_at
                .is_none()
        );
        set("done", at(3));
        let done = store.agenda_item("ag-1").unwrap().unwrap();
        assert_eq!(done.closed_at, Some(at(3)));
        assert!(!done.is_open());
        assert!(store.agenda_open().unwrap().is_empty());
        assert_eq!(store.agenda_recent_closed(5).unwrap()[0].id, "ag-1");
        // 닫힌 채로 접음으로 바꾸면 닫힌 때는 그대로다.
        set("dropped", at(4));
        assert_eq!(
            store.agenda_item("ag-1").unwrap().unwrap().closed_at,
            Some(at(3))
        );
        // 다시 열면 닫힌 때가 지워진다.
        set("waiting", at(5));
        let open = store.agenda_item("ag-1").unwrap().unwrap();
        assert!(open.closed_at.is_none() && open.is_open());
        assert!(store.agenda_recent_closed(5).unwrap().is_empty());
        // 모르는 상태는 받지 않는다.
        assert!(
            store
                .agenda_update(
                    "ag-1",
                    &AgendaPatch {
                        status: Some("finished"),
                        ..AgendaPatch::default()
                    },
                    at(6),
                )
                .is_err()
        );
        // 지우기.
        assert!(store.agenda_delete("ag-1").unwrap());
        assert!(!store.agenda_delete("ag-1").unwrap());
        assert!(store.agenda_item("ag-1").unwrap().is_none());
    }

    #[test]
    fn a_patch_returns_the_previous_value_and_touches_only_what_changed() {
        let store = Store::open_in_memory().unwrap();
        let first = add(&store, "ag-1", "보고서 쓰기", at(1)).unwrap();
        assert!(
            store
                .agenda_update("없음", &AgendaPatch::default(), at(2))
                .unwrap()
                .is_none()
        );
        let wake = serde_json::json!([{"type": "task", "id": "task-9"}]);
        let before = store
            .agenda_update(
                "ag-1",
                &AgendaPatch {
                    next_step: Some("목차 정하기"),
                    review_at: Some(Some(at(9))),
                    wake: Some(&wake),
                    links: Some(&[]),
                    note: Some("메모"),
                    tainted: Some(true),
                    ..AgendaPatch::default()
                },
                at(2),
            )
            .unwrap()
            .unwrap();
        assert_eq!(before, first, "고치기 전 값");
        let after = store.agenda_item("ag-1").unwrap().unwrap();
        assert_eq!(after.title, "보고서 쓰기");
        assert_eq!(after.next_step, "목차 정하기");
        assert_eq!(after.review_at, Some(at(9)));
        assert_eq!(after.wake, wake);
        assert!(after.links.is_empty());
        assert_eq!(after.note, "메모");
        assert!(after.tainted);
        assert_eq!(after.updated_at, at(2));
        assert_eq!(after.created_at, at(1));
        // 외부 글 출처 표시만으로는 고친 것이 아니다(같은 값을 다시 보낸 실행).
        let same = store
            .agenda_update(
                "ag-1",
                &AgendaPatch {
                    next_step: Some("목차 정하기"),
                    tainted: Some(false),
                    ..AgendaPatch::default()
                },
                at(3),
            )
            .unwrap()
            .unwrap();
        assert_eq!(same, after);
        assert_eq!(store.agenda_item("ag-1").unwrap().unwrap(), after);
        // 다시 볼 때 지우기.
        store
            .agenda_update(
                "ag-1",
                &AgendaPatch {
                    review_at: Some(None),
                    ..AgendaPatch::default()
                },
                at(3),
            )
            .unwrap();
        assert_eq!(store.agenda_item("ag-1").unwrap().unwrap().review_at, None);
        // 바뀐 것이 없으면 고친 때도 그대로다.
        let same = store
            .agenda_update(
                "ag-1",
                &AgendaPatch {
                    title: Some("보고서 쓰기"),
                    ..AgendaPatch::default()
                },
                at(4),
            )
            .unwrap()
            .unwrap();
        assert_eq!(same.updated_at, at(3));
        assert_eq!(
            store.agenda_item("ag-1").unwrap().unwrap().updated_at,
            at(3)
        );
    }

    #[test]
    fn the_dream_prunes_only_items_closed_before_the_limit() {
        let store = Store::open_in_memory().unwrap();
        let close = |id: &str, when: DateTime<Utc>| {
            store
                .agenda_update(
                    id,
                    &AgendaPatch {
                        status: Some("dropped"),
                        ..AgendaPatch::default()
                    },
                    when,
                )
                .unwrap();
        };
        add(&store, "ag-old", "오래전에 접은 일", at(1)).unwrap();
        close("ag-old", at(2));
        add(&store, "ag-recent", "최근에 접은 일", at(1)).unwrap();
        close("ag-recent", at(2) + Duration::days(190));
        add(&store, "ag-open", "아직 하는 일", at(1)).unwrap();
        let removed = store
            .prune_old_records(&crate::PruneBefore {
                old_closed: Some(at(2) + Duration::days(180)),
                ..crate::PruneBefore::default()
            })
            .unwrap();
        assert_eq!(
            removed.iter().find(|r| r.0 == "agenda_items").map(|r| r.1),
            Some(1)
        );
        assert!(store.agenda_item("ag-old").unwrap().is_none());
        assert!(store.agenda_item("ag-recent").unwrap().is_some());
        assert!(
            store.agenda_item("ag-open").unwrap().is_some(),
            "열린 것은 남긴다"
        );
    }

    #[test]
    fn stale_items_are_open_ones_without_a_recent_edit() {
        let store = Store::open_in_memory().unwrap();
        add(&store, "ag-old", "오래된 일", at(1)).unwrap();
        add(&store, "ag-new", "새 일", at(1) + Duration::days(20)).unwrap();
        add(&store, "ag-closed", "끝난 일", at(1)).unwrap();
        store
            .agenda_update(
                "ag-closed",
                &AgendaPatch {
                    status: Some("done"),
                    ..AgendaPatch::default()
                },
                at(2),
            )
            .unwrap();
        let stale = store.agenda_stale(at(1) + Duration::days(14)).unwrap();
        assert_eq!(
            stale.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
            ["ag-old"]
        );
    }

    #[test]
    fn wake_rearms_on_change_or_after_a_fire_and_review_fires_once_per_time() {
        let store = Store::open_in_memory().unwrap();
        let item = add(&store, "ag-w", "깨울 것", at(1)).unwrap();
        // 넣을 때 건 때를 적는다.
        assert_eq!(
            (item.wake_set_at, item.wake_fired_at, item.review_fired_at),
            (Some(at(1)), None, None)
        );
        assert!(store.agenda_wake_fired("ag-w", at(2)).unwrap());
        let fired = store.agenda_item("ag-w").unwrap().unwrap();
        assert_eq!(fired.wake_fired_at, Some(at(2)));
        assert_eq!(fired.updated_at, at(1), "깨운 것은 고친 것이 아니다");
        // 다른 칸만 고치면 깨운 때는 그대로다.
        let note = AgendaPatch {
            note: Some("메모"),
            ..AgendaPatch::default()
        };
        store.agenda_update("ag-w", &note, at(3)).unwrap();
        assert_eq!(
            store.agenda_item("ag-w").unwrap().unwrap().wake_fired_at,
            Some(at(2))
        );
        // 같은 조건을 다시 걸어도(이미 깨웠으면) 다시 건다.
        let same = fired.wake.clone();
        let again = AgendaPatch {
            wake: Some(&same),
            ..AgendaPatch::default()
        };
        store.agenda_update("ag-w", &again, at(4)).unwrap();
        let rearmed = store.agenda_item("ag-w").unwrap().unwrap();
        assert_eq!(
            (rearmed.wake_set_at, rearmed.wake_fired_at),
            (Some(at(4)), None)
        );
        // 깨우기 전에 같은 조건을 다시 보내면 아무것도 쓰지 않는다.
        store.agenda_update("ag-w", &again, at(5)).unwrap();
        let unchanged = store.agenda_item("ag-w").unwrap().unwrap();
        assert_eq!(
            (unchanged.wake_set_at, unchanged.updated_at),
            (Some(at(4)), at(4))
        );
        // review_at이 바뀌면 그때의 깨운 때를 비운다.
        store.agenda_review_fired("ag-w", at(6)).unwrap();
        assert_eq!(
            store.agenda_item("ag-w").unwrap().unwrap().review_fired_at,
            Some(at(6))
        );
        let review = AgendaPatch {
            review_at: Some(Some(at(9))),
            ..AgendaPatch::default()
        };
        store.agenda_update("ag-w", &review, at(7)).unwrap();
        assert_eq!(
            store.agenda_item("ag-w").unwrap().unwrap().review_fired_at,
            None
        );
    }
}
