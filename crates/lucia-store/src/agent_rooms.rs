//! 대화방과 말(멀티 에이전트 계획서 4.8~4.12, 결정 0077 단계 3).
//!
//! 방 하나는 Lucia와 다른 에이전트 하나가 일 하나를 두고 주고받는 자리다. 저장소는 값 목록(CHECK), 끝난 방을
//! 다시 열지 않기, 본문 길이만 지킨다. 본문 가리기·한도·깨우기는 데몬이 한다.

use chrono::{DateTime, Utc};
use rusqlite::{OptionalExtension as _, params};

use crate::{Result, Store, StoreError, parse_opt_ts, parse_ts, ts};

/// 말 본문의 상한(바이트). 넘으면 잘라 끝에 [`TRUNCATED`]를 붙인다.
///
/// 8KB였다(마이그레이션 0055의 주석). 한글은 글자당 3바이트라 2,700자쯤에서 에이전트의 보고가 잘려 32KB로 올렸다
/// (2026-12-09). 본문은 도구 결과로도 Lucia에게 가므로(`agent_ask`·`agent_result`) 더 올릴 때는 하네스의 도구
/// 결과 상한을 본다. 이것을 넘는 에이전트의 보고는 데몬이 전체 글을 파일로 붙인다([`clip_agent_message_to`]).
pub const AGENT_MESSAGE_MAX_BYTES: usize = 32 * 1024;
/// 잘린 본문 끝에 붙는 글.
pub const TRUNCATED: &str = "…(잘림)";
/// 끝난 방의 상태. 끝난 방은 다시 열지 않는다.
pub const ROOM_FINAL: [&str; 4] = ["done", "failed", "cancelled", "expired"];
/// 열린 방의 상태.
pub const ROOM_OPEN: [&str; 3] = ["queued", "running", "waiting_lucia"];

/// 방 하나.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct AgentRoom {
    pub id: String,
    pub agent: String,
    /// assign | ask
    pub kind: String,
    /// human_chat | human_task | self
    pub root: String,
    pub origin_run: Option<String>,
    /// resident | task:<id> | ponder
    pub origin: String,
    pub conversation: Option<String>,
    pub task_id: Option<String>,
    pub title: String,
    pub session_id: Option<String>,
    pub cost_usd: f64,
    /// 상대 에이전트의 차례 수.
    pub turns: i64,
    pub budget_usd: f64,
    /// queued | running | waiting_lucia | done | failed | cancelled | expired
    pub status: String,
    pub status_note: String,
    pub tainted: bool,
    /// 사용자의 참여(단계 5). 지금은 늘 watching.
    pub participation: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub closed_at: Option<DateTime<Utc>>,
}

impl AgentRoom {
    pub fn is_open(&self) -> bool {
        ROOM_OPEN.contains(&self.status.as_str())
    }
}

/// 새 방. id는 데몬이 만든다('r' + 8자).
#[derive(Debug, Clone)]
pub struct NewAgentRoom<'a> {
    pub id: &'a str,
    pub agent: &'a str,
    pub kind: &'a str,
    pub root: &'a str,
    pub origin_run: Option<&'a str>,
    pub origin: &'a str,
    pub conversation: Option<&'a str>,
    pub task_id: Option<&'a str>,
    pub title: &'a str,
    pub budget_usd: f64,
    pub tainted: bool,
}

/// 말 하나.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct AgentMessage {
    pub id: i64,
    pub room: String,
    pub at: DateTime<Utc>,
    /// 에이전트 id | user | daemon
    pub sender: String,
    pub recipient: Option<String>,
    /// instruction | request | message | question | progress | report | advice | user | notice
    pub kind: String,
    pub body: String,
    pub files: Vec<String>,
    pub run_id: Option<String>,
    pub external: bool,
    pub woke_at: Option<DateTime<Utc>>,
}

/// 새 말. 본문은 부르는 쪽이 가린 뒤 준다.
#[derive(Debug, Clone)]
pub struct NewAgentMessage<'a> {
    pub room: &'a str,
    pub sender: &'a str,
    pub recipient: Option<&'a str>,
    pub kind: &'a str,
    pub body: &'a str,
    pub files: &'a [String],
    pub run_id: Option<&'a str>,
    pub external: bool,
}

const ROOM_COLUMNS: &str = "id, agent, kind, root, origin_run, origin, conversation, task_id, title, session_id, cost_usd, turns, budget_usd, status, status_note, tainted, participation, created_at, updated_at, closed_at";
const MESSAGE_COLUMNS: &str =
    "id, room, at, sender, recipient, kind, body, files, run_id, external, woke_at";

fn room_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Result<AgentRoom>> {
    let created: String = r.get(17)?;
    let updated: String = r.get(18)?;
    let closed: Option<String> = r.get(19)?;
    let room = AgentRoom {
        id: r.get(0)?,
        agent: r.get(1)?,
        kind: r.get(2)?,
        root: r.get(3)?,
        origin_run: r.get(4)?,
        origin: r.get(5)?,
        conversation: r.get(6)?,
        task_id: r.get(7)?,
        title: r.get(8)?,
        session_id: r.get(9)?,
        cost_usd: r.get(10)?,
        turns: r.get(11)?,
        budget_usd: r.get(12)?,
        status: r.get(13)?,
        status_note: r.get(14)?,
        tainted: r.get::<_, i64>(15)? != 0,
        participation: r.get(16)?,
        created_at: chrono::DateTime::<Utc>::MIN_UTC,
        updated_at: chrono::DateTime::<Utc>::MIN_UTC,
        closed_at: None,
    };
    Ok((|| {
        Ok(AgentRoom {
            created_at: parse_ts(&created)?,
            updated_at: parse_ts(&updated)?,
            closed_at: parse_opt_ts(closed)?,
            ..room
        })
    })())
}

fn message_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Result<AgentMessage>> {
    let id: i64 = r.get(0)?;
    let at: String = r.get(2)?;
    let files: String = r.get(7)?;
    let woke: Option<String> = r.get(10)?;
    let msg = AgentMessage {
        id,
        room: r.get(1)?,
        at: chrono::DateTime::<Utc>::MIN_UTC,
        sender: r.get(3)?,
        recipient: r.get(4)?,
        kind: r.get(5)?,
        body: r.get(6)?,
        files: Vec::new(),
        run_id: r.get(8)?,
        external: r.get::<_, i64>(9)? != 0,
        woke_at: None,
    };
    Ok((|| {
        Ok(AgentMessage {
            at: parse_ts(&at)?,
            files: serde_json::from_str(&files)
                .map_err(|e| StoreError::Corrupt(format!("말 {id}의 파일: {e}")))?,
            woke_at: parse_opt_ts(woke)?,
            ..msg
        })
    })())
}

/// 본문을 상한 안으로 자른다(글자 경계에서).
pub fn clip_agent_message(body: &str) -> String {
    clip_agent_message_to(body, TRUNCATED)
}

/// 상한을 넘는 본문을 잘라 끝에 `tail`을 붙인다(합쳐서 상한 안). 넘지 않으면 그대로다. 데몬이 전체 글을 파일로
/// 남겼을 때 그 파일을 알리는 끝 글을 붙이는 데 쓴다.
pub fn clip_agent_message_to(body: &str, tail: &str) -> String {
    if body.len() <= AGENT_MESSAGE_MAX_BYTES {
        return body.to_owned();
    }
    let mut end = AGENT_MESSAGE_MAX_BYTES.saturating_sub(tail.len());
    while !body.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{tail}", &body[..end])
}

impl Store {
    pub fn create_agent_room(&self, room: &NewAgentRoom<'_>, now: DateTime<Utc>) -> Result<()> {
        self.conn.execute(
            "INSERT INTO agent_rooms (id, agent, kind, root, origin_run, origin, conversation, task_id, title,
                                      budget_usd, status, tainted, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 'queued', ?11, ?12, ?12)",
            params![
                room.id,
                room.agent,
                room.kind,
                room.root,
                room.origin_run,
                room.origin,
                room.conversation,
                room.task_id,
                room.title,
                room.budget_usd,
                room.tainted as i64,
                ts(now)
            ],
        )?;
        Ok(())
    }

    pub fn agent_room(&self, id: &str) -> Result<Option<AgentRoom>> {
        self.conn
            .query_row(
                &format!("SELECT {ROOM_COLUMNS} FROM agent_rooms WHERE id = ?1"),
                params![id],
                room_from_row,
            )
            .optional()?
            .transpose()
    }

    /// 방 목록: 열린 방이 먼저, 그 안에서 최근에 바뀐 순. `agent`를 주면 그 에이전트의 방만.
    pub fn agent_rooms(&self, agent: Option<&str>, limit: usize) -> Result<Vec<AgentRoom>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {ROOM_COLUMNS} FROM agent_rooms WHERE (?1 IS NULL OR agent = ?1)
             ORDER BY (status IN ('queued', 'running', 'waiting_lucia')) DESC, updated_at DESC, id DESC
             LIMIT ?2"
        ))?;
        let rows = stmt.query_map(params![agent, limit as i64], room_from_row)?;
        rows.map(|r| r?).collect()
    }

    /// 관리 화면의 방 목록 한 쪽: 열린 방이 먼저, 그 안에서 최근에 바뀐 순. `agent`를 주면 그 에이전트의 방만,
    /// `open`을 주면 열린 방(true)이나 끝난 방(false)만.
    pub fn agent_rooms_page(
        &self,
        agent: Option<&str>,
        open: Option<bool>,
        offset: usize,
        limit: usize,
    ) -> Result<Vec<AgentRoom>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {ROOM_COLUMNS} FROM agent_rooms
             WHERE (?1 IS NULL OR agent = ?1)
               AND (?2 IS NULL OR (status IN ('queued', 'running', 'waiting_lucia')) = ?2)
             ORDER BY (status IN ('queued', 'running', 'waiting_lucia')) DESC, updated_at DESC, id DESC
             LIMIT ?3 OFFSET ?4"
        ))?;
        let rows = stmt.query_map(
            params![agent, open, limit as i64, offset as i64],
            room_from_row,
        )?;
        rows.map(|r| r?).collect()
    }

    /// [`Self::agent_rooms_page`]와 같은 거르기의 방 수.
    pub fn agent_rooms_count(&self, agent: Option<&str>, open: Option<bool>) -> Result<usize> {
        let n: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM agent_rooms
             WHERE (?1 IS NULL OR agent = ?1)
               AND (?2 IS NULL OR (status IN ('queued', 'running', 'waiting_lucia')) = ?2)",
            params![agent, open],
            |r| r.get(0),
        )?;
        Ok(n as usize)
    }

    /// 방 한 쪽을 커서로(앱 접속 API `rooms.list`, 결정 0077). 차례는 [`Store::agent_rooms`]와 같다(열린 방이 먼저,
    /// 그 안에서 최근에 바뀐 순, 같으면 id 역순). `after`(앞 쪽 마지막 방의 열림·바뀐 때·id)를 주면 그 뒤의 것만 준다.
    /// `agent`를 주면 그 에이전트의 방만, `open`을 주면 열린 방만(`true`)이나 끝난 방만(`false`).
    pub fn agent_rooms_after(
        &self,
        agent: Option<&str>,
        open: Option<bool>,
        after: Option<(bool, DateTime<Utc>, &str)>,
        limit: usize,
    ) -> Result<Vec<AgentRoom>> {
        let (after_open, after_at, after_id) = match after {
            Some((o, at, id)) => (Some(o as i64), Some(ts(at)), Some(id)),
            None => (None, None, None),
        };
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {ROOM_COLUMNS} FROM (
                 SELECT *, (status IN ('queued', 'running', 'waiting_lucia')) AS open FROM agent_rooms
             )
             WHERE (?1 IS NULL OR agent = ?1) AND (?2 IS NULL OR open = ?2)
               AND (?3 IS NULL OR open < ?3
                    OR (open = ?3 AND (updated_at < ?4 OR (updated_at = ?4 AND id < ?5))))
             ORDER BY open DESC, updated_at DESC, id DESC
             LIMIT ?6"
        ))?;
        let rows = stmt.query_map(
            params![
                agent,
                open.map(|o| o as i64),
                after_open,
                after_at,
                after_id,
                limit as i64
            ],
            room_from_row,
        )?;
        rows.map(|r| r?).collect()
    }

    /// 작업 레코드에 이어진 방(맡긴 일).
    pub fn agent_room_for_task(&self, task_id: &str) -> Result<Option<AgentRoom>> {
        self.conn
            .query_row(
                &format!(
                    "SELECT {ROOM_COLUMNS} FROM agent_rooms WHERE task_id = ?1 ORDER BY created_at DESC LIMIT 1"
                ),
                params![task_id],
                room_from_row,
            )
            .optional()?
            .transpose()
    }

    /// 열린 방의 수(`agent`를 주면 그 에이전트의 것만).
    pub fn open_agent_room_count(&self, agent: Option<&str>) -> Result<usize> {
        let n: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM agent_rooms
             WHERE status IN ('queued', 'running', 'waiting_lucia') AND (?1 IS NULL OR agent = ?1)",
            params![agent],
            |r| r.get(0),
        )?;
        Ok(n as usize)
    }

    /// 데몬이 다시 떴을 때 이어 볼 방: 줄에 있던 것(queued)과 돌던 것(running).
    pub fn interrupted_agent_rooms(&self) -> Result<Vec<AgentRoom>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {ROOM_COLUMNS} FROM agent_rooms WHERE status IN ('queued', 'running') ORDER BY created_at, id"
        ))?;
        let rows = stmt.query_map([], room_from_row)?;
        rows.map(|r| r?).collect()
    }

    /// 방의 상태를 바꾼다. 끝난 방은 바꾸지 않고 false. 끝난 상태로 가면 닫은 때를 적는다.
    pub fn set_agent_room_status(
        &self,
        id: &str,
        status: &str,
        note: &str,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let closed = ROOM_FINAL.contains(&status).then(|| ts(now));
        Ok(self.conn.execute(
            "UPDATE agent_rooms SET status = ?2, status_note = ?3, updated_at = ?4, closed_at = ?5
             WHERE id = ?1 AND status IN ('queued', 'running', 'waiting_lucia')",
            params![id, status, note, ts(now), closed],
        )? > 0)
    }

    /// 상대 에이전트의 차례를 시작한다: 차례 수를 하나 늘리고 running으로. 새 차례 번호(1부터). 끝난 방이면 None.
    pub fn begin_agent_room_turn(&self, id: &str, now: DateTime<Utc>) -> Result<Option<i64>> {
        let changed = self.conn.execute(
            "UPDATE agent_rooms SET turns = turns + 1, status = 'running', status_note = '', updated_at = ?2
             WHERE id = ?1 AND status IN ('queued', 'running', 'waiting_lucia')",
            params![id, ts(now)],
        )?;
        if changed == 0 {
            return Ok(None);
        }
        Ok(Some(self.conn.query_row(
            "SELECT turns FROM agent_rooms WHERE id = ?1",
            params![id],
            |r| r.get(0),
        )?))
    }

    /// 실행 비용을 방에 더한다.
    pub fn add_agent_room_cost(&self, id: &str, cost_usd: f64, now: DateTime<Utc>) -> Result<()> {
        self.conn.execute(
            "UPDATE agent_rooms SET cost_usd = cost_usd + ?2, updated_at = ?3 WHERE id = ?1",
            params![id, cost_usd.max(0.0), ts(now)],
        )?;
        Ok(())
    }

    /// 방의 세션을 정한다. 세션 표에도 그 에이전트의 작업 세션으로 넣는다(원장이 세션 누적 비용의 차이를 센다).
    pub fn set_agent_room_session(
        &self,
        id: &str,
        session_id: &str,
        now: DateTime<Utc>,
    ) -> Result<()> {
        self.conn.execute(
            "UPDATE agent_rooms SET session_id = ?2 WHERE id = ?1",
            params![id, session_id],
        )?;
        self.conn.execute(
            "INSERT OR IGNORE INTO sessions (id, role, sandbox, status, created_at, agent)
             SELECT ?2, 'task', NULL, 'active', ?3, agent FROM agent_rooms WHERE id = ?1",
            params![id, session_id, ts(now)],
        )?;
        Ok(())
    }

    /// 외부 글에 닿은 실행이 방에 말했다(한번 서면 내리지 않는다).
    pub fn mark_agent_room_tainted(&self, id: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE agent_rooms SET tainted = 1 WHERE id = ?1",
            params![id],
        )?;
        Ok(())
    }

    /// 말을 남긴다. 본문은 상한에서 자른다. 새 말의 id.
    pub fn add_agent_message(&self, msg: &NewAgentMessage<'_>, now: DateTime<Utc>) -> Result<i64> {
        let body = clip_agent_message(msg.body);
        let files = serde_json::to_string(msg.files).unwrap_or_else(|_| "[]".into());
        self.conn.execute(
            "INSERT INTO agent_messages (room, at, sender, recipient, kind, body, files, run_id, external)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                msg.room,
                ts(now),
                msg.sender,
                msg.recipient,
                msg.kind,
                body,
                files,
                msg.run_id,
                msg.external as i64
            ],
        )?;
        let id = self.conn.last_insert_rowid();
        self.conn.execute(
            "UPDATE agent_rooms SET updated_at = ?2 WHERE id = ?1",
            params![msg.room, ts(now)],
        )?;
        Ok(id)
    }

    /// 방의 말을 오래된 순으로. `before`를 주면 그 id보다 앞의 것 중 마지막 `limit`개(관리 화면이 위로 넘길 때).
    pub fn agent_messages(
        &self,
        room: &str,
        before: Option<i64>,
        limit: usize,
    ) -> Result<Vec<AgentMessage>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {MESSAGE_COLUMNS} FROM (
                 SELECT {MESSAGE_COLUMNS} FROM agent_messages WHERE room = ?1 AND (?2 IS NULL OR id < ?2)
                 ORDER BY id DESC LIMIT ?3
             ) ORDER BY id"
        ))?;
        let rows = stmt.query_map(params![room, before, limit as i64], message_from_row)?;
        rows.map(|r| r?).collect()
    }

    /// 방의 `after` 뒤 말(오래된 순). 다음 차례의 요청에 새 말을 실을 때 쓴다.
    pub fn agent_messages_after(&self, room: &str, after: i64) -> Result<Vec<AgentMessage>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {MESSAGE_COLUMNS} FROM agent_messages WHERE room = ?1 AND id > ?2 ORDER BY id"
        ))?;
        let rows = stmt.query_map(params![room, after], message_from_row)?;
        rows.map(|r| r?).collect()
    }

    /// 방의 마지막 결과(보고·조언). 없으면 None.
    pub fn last_agent_report(&self, room: &str) -> Result<Option<AgentMessage>> {
        self.conn
            .query_row(
                &format!(
                    "SELECT {MESSAGE_COLUMNS} FROM agent_messages
                     WHERE room = ?1 AND kind IN ('report', 'advice') ORDER BY id DESC LIMIT 1"
                ),
                params![room],
                message_from_row,
            )
            .optional()?
            .transpose()
    }

    /// 방의 마지막 말(`sender`를 주면 그가 한 것 중).
    pub fn last_agent_message(
        &self,
        room: &str,
        sender: Option<&str>,
    ) -> Result<Option<AgentMessage>> {
        self.conn
            .query_row(
                &format!(
                    "SELECT {MESSAGE_COLUMNS} FROM agent_messages
                     WHERE room = ?1 AND (?2 IS NULL OR sender = ?2) ORDER BY id DESC LIMIT 1"
                ),
                params![room, sender],
                message_from_row,
            )
            .optional()?
            .transpose()
    }

    /// 이 말로 Lucia를 깨웠다고 적는다.
    pub fn mark_agent_message_woke(&self, id: i64, now: DateTime<Utc>) -> Result<()> {
        self.conn.execute(
            "UPDATE agent_messages SET woke_at = ?2 WHERE id = ?1",
            params![id, ts(now)],
        )?;
        Ok(())
    }

    /// `since` 뒤 에이전트의 말로 Lucia를 깨운 횟수(하루 깨우기 한도).
    pub fn agent_wakes_since(&self, since: DateTime<Utc>) -> Result<usize> {
        let n: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM agent_messages WHERE woke_at >= ?1",
            params![ts(since)],
            |r| r.get(0),
        )?;
        Ok(n as usize)
    }

    /// `before` 전부터 바뀐 것이 없는 열린 방(돌고 있는 것은 빼고)을 expired로 닫고 그 방들을 돌려준다.
    pub fn expire_stale_agent_rooms(
        &mut self,
        before: DateTime<Utc>,
        now: DateTime<Utc>,
    ) -> Result<Vec<AgentRoom>> {
        let tx = self.conn.transaction()?;
        let rooms: Vec<AgentRoom> = {
            let mut stmt = tx.prepare(&format!(
                "SELECT {ROOM_COLUMNS} FROM agent_rooms
                 WHERE status IN ('queued', 'waiting_lucia') AND updated_at < ?1 ORDER BY created_at, id"
            ))?;
            let rows = stmt.query_map(params![ts(before)], room_from_row)?;
            rows.map(|r| r?).collect::<Result<_>>()?
        };
        for r in &rooms {
            tx.execute(
                "UPDATE agent_rooms SET status = 'expired', status_note = ?2, updated_at = ?3, closed_at = ?3
                 WHERE id = ?1",
                params![r.id, "오래 답이 없어 닫았다", ts(now)],
            )?;
        }
        tx.commit()?;
        Ok(rooms
            .into_iter()
            .map(|r| AgentRoom {
                status: "expired".into(),
                status_note: "오래 답이 없어 닫았다".into(),
                updated_at: now,
                closed_at: Some(now),
                ..r
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::at;

    fn room<'a>(id: &'a str, agent: &'a str) -> NewAgentRoom<'a> {
        NewAgentRoom {
            id,
            agent,
            kind: "assign",
            root: "human_chat",
            origin_run: Some("chat-1"),
            origin: "resident",
            conversation: Some("dm"),
            task_id: Some("t1"),
            title: "가격 조사",
            budget_usd: 3.0,
            tainted: false,
        }
    }

    fn say<'a>(
        room: &'a str,
        sender: &'a str,
        kind: &'a str,
        body: &'a str,
    ) -> NewAgentMessage<'a> {
        NewAgentMessage {
            room,
            sender,
            recipient: None,
            kind,
            body,
            files: &[],
            run_id: None,
            external: false,
        }
    }

    #[test]
    fn rooms_roundtrip_and_open_rooms_come_first() {
        let store = Store::open_in_memory().unwrap();
        store
            .create_agent_room(&room("r1", "scout"), at(9, 0))
            .unwrap();
        store
            .create_agent_room(&room("r2", "scout"), at(9, 5))
            .unwrap();
        store
            .create_agent_room(
                &NewAgentRoom {
                    kind: "ask",
                    root: "self",
                    task_id: None,
                    conversation: None,
                    origin: "ponder",
                    tainted: true,
                    ..room("r3", "sage")
                },
                at(9, 10),
            )
            .unwrap();
        let r1 = store.agent_room("r1").unwrap().unwrap();
        assert_eq!(
            (
                r1.status.as_str(),
                r1.turns,
                r1.cost_usd,
                r1.participation.as_str()
            ),
            ("queued", 0, 0.0, "watching")
        );
        assert!(r1.is_open() && !r1.tainted && r1.closed_at.is_none());
        assert!(store.agent_room("r3").unwrap().unwrap().tainted);
        assert_eq!(store.open_agent_room_count(None).unwrap(), 3);
        assert_eq!(store.open_agent_room_count(Some("scout")).unwrap(), 2);
        assert!(
            store
                .set_agent_room_status("r3", "done", "끝", at(9, 20))
                .unwrap()
        );
        let order: Vec<String> = store
            .agent_rooms(None, 10)
            .unwrap()
            .into_iter()
            .map(|r| r.id)
            .collect();
        assert_eq!(order, ["r2", "r1", "r3"], "열린 방이 먼저, 최근 순");
        assert_eq!(store.agent_rooms(Some("sage"), 10).unwrap().len(), 1);
        // 관리 화면의 쪽 나누기와 거르기.
        let ids = |rooms: Vec<AgentRoom>| rooms.into_iter().map(|r| r.id).collect::<Vec<_>>();
        assert_eq!(
            ids(store.agent_rooms_page(None, None, 1, 2).unwrap()),
            ["r1", "r3"]
        );
        assert_eq!(
            ids(store.agent_rooms_page(None, Some(false), 0, 10).unwrap()),
            ["r3"]
        );
        assert_eq!(
            ids(store
                .agent_rooms_page(Some("scout"), Some(true), 0, 10)
                .unwrap()),
            ["r2", "r1"]
        );
        assert_eq!(store.agent_rooms_count(None, None).unwrap(), 3);
        assert_eq!(store.agent_rooms_count(None, Some(true)).unwrap(), 2);
        assert_eq!(
            store.agent_rooms_count(Some("sage"), Some(true)).unwrap(),
            0
        );
        assert_eq!(store.agent_room_for_task("t1").unwrap().unwrap().id, "r2");
        // 끝난 방은 다시 열지 않는다.
        assert!(
            !store
                .set_agent_room_status("r3", "running", "", at(9, 30))
                .unwrap()
        );
        let r3 = store.agent_room("r3").unwrap().unwrap();
        assert_eq!(
            (r3.status.as_str(), r3.closed_at),
            ("done", Some(at(9, 20)))
        );
        assert_eq!(store.begin_agent_room_turn("r3", at(9, 30)).unwrap(), None);
    }

    #[test]
    fn room_pages_follow_the_list_order_and_filters() {
        let store = Store::open_in_memory().unwrap();
        // 열린 방 셋(r1·r2·r3), 끝난 방 둘(r4·r5). r2와 r3은 바뀐 때가 같아 id 역순.
        for (id, agent, minute) in [
            ("r1", "scout", 1),
            ("r2", "scout", 2),
            ("r3", "sage", 2),
            ("r4", "scout", 3),
            ("r5", "scout", 4),
        ] {
            store
                .create_agent_room(&room(id, agent), at(9, minute))
                .unwrap();
        }
        for (id, minute) in [("r4", 3), ("r5", 4)] {
            store
                .set_agent_room_status(id, "done", "", at(9, minute))
                .unwrap();
        }
        let ids = |rooms: Vec<AgentRoom>| rooms.into_iter().map(|r| r.id).collect::<Vec<_>>();
        let all = store.agent_rooms_after(None, None, None, 10).unwrap();
        assert_eq!(ids(all.clone()), ["r3", "r2", "r1", "r5", "r4"]);
        assert_eq!(
            ids(store.agent_rooms(None, 10).unwrap()),
            ids(all),
            "목록과 같은 차례"
        );
        // 쪽 나누기: 앞 쪽 마지막 방 뒤의 것만.
        let first = store.agent_rooms_after(None, None, None, 2).unwrap();
        assert_eq!(ids(first.clone()), ["r3", "r2"]);
        let last = first.last().unwrap();
        let cursor = (last.is_open(), last.updated_at, last.id.as_str());
        let second = store
            .agent_rooms_after(None, None, Some(cursor), 2)
            .unwrap();
        assert_eq!(ids(second.clone()), ["r1", "r5"]);
        let last = second.last().unwrap();
        let cursor = (last.is_open(), last.updated_at, last.id.as_str());
        assert_eq!(
            ids(store
                .agent_rooms_after(None, None, Some(cursor), 2)
                .unwrap()),
            ["r4"]
        );
        // 거르기.
        assert_eq!(
            ids(store.agent_rooms_after(None, Some(true), None, 10).unwrap()),
            ["r3", "r2", "r1"]
        );
        assert_eq!(
            ids(store
                .agent_rooms_after(None, Some(false), None, 10)
                .unwrap()),
            ["r5", "r4"]
        );
        assert_eq!(
            ids(store
                .agent_rooms_after(Some("scout"), Some(true), None, 10)
                .unwrap()),
            ["r2", "r1"]
        );
    }

    #[test]
    fn turns_cost_session_and_interrupted() {
        let store = Store::open_in_memory().unwrap();
        store
            .create_agent_room(&room("r1", "scout"), at(9, 0))
            .unwrap();
        assert_eq!(
            store.begin_agent_room_turn("r1", at(9, 1)).unwrap(),
            Some(1)
        );
        store.add_agent_room_cost("r1", 0.25, at(9, 2)).unwrap();
        store.set_agent_room_session("r1", "s-1", at(9, 2)).unwrap();
        assert!(
            store
                .set_agent_room_status("r1", "waiting_lucia", "", at(9, 3))
                .unwrap()
        );
        assert_eq!(
            store.begin_agent_room_turn("r1", at(9, 4)).unwrap(),
            Some(2)
        );
        store.add_agent_room_cost("r1", 0.5, at(9, 5)).unwrap();
        let r = store.agent_room("r1").unwrap().unwrap();
        assert_eq!(
            (r.turns, r.cost_usd, r.session_id.as_deref()),
            (2, 0.75, Some("s-1"))
        );
        assert_eq!(r.status, "running");
        let agent: String = store
            .conn
            .query_row("SELECT agent FROM sessions WHERE id = 's-1'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(agent, "scout", "세션 표에 그 에이전트의 세션으로");
        store
            .create_agent_room(&room("r2", "scout"), at(9, 6))
            .unwrap();
        let ids: Vec<String> = store
            .interrupted_agent_rooms()
            .unwrap()
            .into_iter()
            .map(|r| r.id)
            .collect();
        assert_eq!(ids, ["r1", "r2"]);
        store.mark_agent_room_tainted("r2").unwrap();
        assert!(store.agent_room("r2").unwrap().unwrap().tainted);
    }

    #[test]
    fn messages_page_clip_and_count_wakes() {
        let store = Store::open_in_memory().unwrap();
        store
            .create_agent_room(&room("r1", "scout"), at(9, 0))
            .unwrap();
        let files = vec!["f-1".to_owned()];
        let first = store
            .add_agent_message(
                &NewAgentMessage {
                    recipient: Some("scout"),
                    files: &files,
                    run_id: Some("chat-1"),
                    ..say("r1", "lucia", "instruction", "조사해 줘")
                },
                at(9, 1),
            )
            .unwrap();
        let long = "가".repeat(AGENT_MESSAGE_MAX_BYTES / 3 + 1);
        let second = store
            .add_agent_message(&say("r1", "scout", "report", &long), at(9, 2))
            .unwrap();
        let third = store
            .add_agent_message(&say("r1", "scout", "progress", "반쯤"), at(9, 3))
            .unwrap();
        let all = store.agent_messages("r1", None, 50).unwrap();
        assert_eq!(
            all.iter().map(|m| m.id).collect::<Vec<_>>(),
            [first, second, third]
        );
        assert_eq!(all[0].files, files);
        assert_eq!(all[0].recipient.as_deref(), Some("scout"));
        assert!(all[1].body.len() <= AGENT_MESSAGE_MAX_BYTES);
        assert!(all[1].body.ends_with(TRUNCATED));
        // 위로 넘기기: third 앞의 마지막 하나.
        let page = store.agent_messages("r1", Some(third), 1).unwrap();
        assert_eq!(page.iter().map(|m| m.id).collect::<Vec<_>>(), [second]);
        assert_eq!(store.agent_messages_after("r1", first).unwrap().len(), 2);
        assert_eq!(store.last_agent_report("r1").unwrap().unwrap().id, second);
        assert_eq!(
            store
                .last_agent_message("r1", Some("lucia"))
                .unwrap()
                .unwrap()
                .id,
            first
        );
        assert_eq!(
            store.last_agent_message("r1", None).unwrap().unwrap().id,
            third
        );
        assert_eq!(store.agent_wakes_since(at(0, 0)).unwrap(), 0);
        store.mark_agent_message_woke(second, at(9, 4)).unwrap();
        assert_eq!(store.agent_wakes_since(at(0, 0)).unwrap(), 1);
        assert_eq!(store.agent_wakes_since(at(10, 0)).unwrap(), 0);
        // 방의 바뀐 때는 마지막 말의 때다.
        assert_eq!(
            store.agent_room("r1").unwrap().unwrap().updated_at,
            at(9, 3)
        );
        assert_eq!(clip_agent_message("짧다"), "짧다");
        // 예전 상한(8KB)을 넘는 글(한글 5,000자 = 15KB)은 그대로 남는다.
        let whole = "가".repeat(5000);
        assert_eq!(clip_agent_message(&whole), whole);
        // 끝 글을 골라 자르기: 글자 경계에서 자르고, 합쳐서 상한 안이다. 넘지 않는 글에는 붙이지 않는다.
        let tail = "…(잘림: 전체 글은 붙인 파일 f_1에 있다)";
        let clipped = clip_agent_message_to(&long, tail);
        assert!(clipped.len() <= AGENT_MESSAGE_MAX_BYTES && clipped.ends_with(tail));
        assert!(clipped.len() > AGENT_MESSAGE_MAX_BYTES - 3);
        assert_eq!(clip_agent_message_to(&whole, tail), whole);
    }

    #[test]
    fn stale_open_rooms_expire_but_running_ones_do_not() {
        let mut store = Store::open_in_memory().unwrap();
        store
            .create_agent_room(&room("old", "scout"), at(1, 0))
            .unwrap();
        store
            .create_agent_room(&room("busy", "scout"), at(1, 0))
            .unwrap();
        store.begin_agent_room_turn("busy", at(1, 0)).unwrap();
        store
            .create_agent_room(&room("fresh", "scout"), at(9, 0))
            .unwrap();
        store
            .create_agent_room(&room("closed", "scout"), at(1, 0))
            .unwrap();
        store
            .set_agent_room_status("closed", "done", "", at(1, 0))
            .unwrap();
        let expired = store.expire_stale_agent_rooms(at(5, 0), at(10, 0)).unwrap();
        assert_eq!(
            expired.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            ["old"]
        );
        let old = store.agent_room("old").unwrap().unwrap();
        assert_eq!(
            (old.status.as_str(), old.closed_at),
            ("expired", Some(at(10, 0)))
        );
        assert_eq!(store.agent_room("busy").unwrap().unwrap().status, "running");
    }
}
