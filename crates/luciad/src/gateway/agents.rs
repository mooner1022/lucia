//! 멀티 에이전트를 앱에 보이기(결정 0077, 계획서 4.13). 범위가 필요 없다(소유자의 일이다, `tasks.list`와 같다).
//!
//! - `agents.list`·`GET /v1/agents`: 지우지 않은 에이전트. 맨 앞은 Lucia(`main: true`, 이름·그림은 프로필).
//!   이름·서열·한 줄 소개·상태·그림만 싣는다. 소개서의 나머지·모델·권한·한도·캐릭터는 싣지 않는다.
//! - `GET /v1/agents/{id}/avatar/{file}`: 다른 에이전트의 그림(관리 화면이 정한다, http.rs).
//! - `rooms.list`·`rooms.get`: 대화방과 말을 **읽기만** 한다. 방에 말하기·멈추기는 관리 화면에서 한다(끼어들기는
//!   단계 5).
//! - 번호 없는 `agents`·`rooms` 프레임: 10초마다(앱이 연결되어 있을 때만) 지문을 견주어 바뀌었으면 알린다.
//!   내용은 없고 앱이 다시 부른다(`tasks` 프레임과 같다).
//!
//! 다른 에이전트는 사용자와 직접 말하지 않는다(사용자 결정 2026-12-03). 그래서 앱의 대화(`history`, `message` 프레임)에는
//! 바뀌는 것이 없고, 에이전트끼리의 말은 여기서만 읽는다. 관리 화면과 같은 기록(`agent_rooms`, `agent_messages`)이다.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, SecondsFormat, Utc};
use lucia_store::{AgentMessage, AgentRoom, MAIN_AGENT, Store, StoreError};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use super::Gateway;
use super::methods::{AppMethod, CallContext, CallError, CallFuture};
use super::tasks::line;
use crate::agents::rooms::{self as agent_rooms, ROOM_TURNS_MAX};
use crate::agents::{AgentStatus, Rank};

/// 등록부·대화방이 바뀌었는지 보는 간격(= `agents`·`rooms` 프레임의 가장 짧은 간격). `tasks`와 같다.
const POLL: Duration = Duration::from_secs(10);
/// `rooms.list`의 한 쪽: 기본과 상한 [제안].
const ROOMS_DEFAULT: usize = 20;
const ROOMS_MAX: usize = 50;
/// `rooms.get`의 말: 기본과 상한(`history`와 같다).
const MESSAGES_DEFAULT: usize = 50;
const MESSAGES_MAX: usize = 100;
/// 한 줄 소개·방 제목·마지막 말 한 줄의 글자 수.
const LINE_MAX: usize = 120;
/// 방 상태의 까닭 한 줄.
const NOTE_MAX: usize = 200;
/// `rooms` 프레임의 지문에 넣는 방(최근에 바뀐 것부터).
const WATCH_ROOMS: usize = 50;

/// 등록부를 잇고 메서드를 등록하고 바뀌는지 보는 일을 띄운다. 한 번만 부른다([`Gateway::start_agents`]).
pub(super) fn register(
    gw: &Arc<Gateway>,
    registry: crate::agents::registry::Registry,
    cancel: CancellationToken,
) {
    if gw.agent_registry.set(registry).is_err() {
        return;
    }
    gw.register(Arc::new(AgentsList));
    gw.register(Arc::new(RoomsList));
    gw.register(Arc::new(RoomsGet));
    tokio::spawn(watch(Arc::downgrade(gw), cancel, POLL));
}

/// 앱이 하나라도 연결되어 있으면 `every`마다 등록부 목록과 방 목록의 지문을 만들어, 지난번과 다르면 프레임을 보낸다.
async fn watch(gw: std::sync::Weak<Gateway>, cancel: CancellationToken, every: Duration) {
    let mut agents_last: Option<String> = None;
    let mut rooms_last: Option<String> = None;
    loop {
        tokio::select! {
            _ = cancel.cancelled() => return,
            _ = tokio::time::sleep(every) => {}
        }
        let Some(gw) = gw.upgrade() else { return };
        if !gw.has_connection() {
            continue;
        }
        match list(&gw) {
            Ok(items) => {
                let fingerprint = Value::Array(items).to_string();
                if agents_last.as_deref() != Some(&fingerprint) {
                    agents_last = Some(fingerprint);
                    gw.broadcast(json!({"type": "agents"}));
                }
            }
            Err(err) => tracing::warn!(%err, "에이전트 목록을 만들지 못했다"),
        }
        let rooms = rooms_fingerprint(&gw.store.lock().expect("store lock"));
        match rooms {
            Ok(fingerprint) => {
                if rooms_last.as_deref() != Some(&fingerprint) {
                    rooms_last = Some(fingerprint);
                    gw.broadcast(json!({"type": "rooms"}));
                }
            }
            Err(err) => tracing::warn!(%err, "대화방 목록을 보지 못했다"),
        }
    }
}

/// 방 목록의 지문: 최근에 바뀐 방들의 상태·바뀐 때·비용·차례. 말이 더해지면 방의 바뀐 때가 바뀌므로 새 말도 잡힌다.
fn rooms_fingerprint(store: &Store) -> Result<String, StoreError> {
    let rooms = store.agent_rooms(None, WATCH_ROOMS)?;
    Ok(rooms
        .iter()
        .map(|r| {
            format!(
                "{}|{}|{}|{}|{}",
                r.id,
                r.status,
                stamp(r.updated_at),
                r.cost_usd,
                r.turns
            )
        })
        .collect::<Vec<_>>()
        .join("\n"))
}

/// 앱에 주는 시각(초 단위 RFC 3339, UTC). `tasks.list`와 같다.
fn stamp(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Secs, true)
}

// ---------- 에이전트 목록 ----------

/// `agents.list`: 지우지 않은 에이전트(맨 앞은 Lucia).
struct AgentsList;

impl AppMethod for AgentsList {
    fn name(&self) -> &'static str {
        "agents.list"
    }

    fn call<'a>(&'a self, ctx: CallContext<'a>, _params: Value) -> CallFuture<'a> {
        Box::pin(async move {
            let agents =
                list(ctx.gateway).map_err(|e| CallError::owned("failed", &e.to_string()))?;
            Ok(json!({"agents": agents}))
        })
    }
}

/// 그림 하나: 프로필 그림의 꼴(8.7)에 받을 주소(`url`)를 더한다.
fn avatar_json(a: &crate::profile::Avatar, url: String) -> Value {
    json!({
        "id": a.id,
        "url": url,
        "mime": a.mime,
        "width": a.width,
        "height": a.height,
        "size": a.size,
        "updated_at": stamp(a.set_at),
    })
}

/// 에이전트 목록(`agents.list`, `GET /v1/agents`). 차례는 저장소의 것(Lucia 먼저, 그다음 만든 순).
pub(super) fn list(gw: &Gateway) -> Result<Vec<Value>, StoreError> {
    // Lucia의 이름·그림은 프로필에서(그쪽이 저장소를 잠그므로 저장소를 쥐기 전에 읽는다).
    let lucia = gw.profile().map(|p| (p.name(), p.avatar()));
    let store = gw.store.lock().expect("store lock");
    let (lucia_name, lucia_avatar) = lucia.unwrap_or_else(|| {
        (
            crate::profile::display_name(&store),
            crate::profile::stored_avatar(&store),
        )
    });
    let mut out = Vec::new();
    for row in store.agents()? {
        let main = row.id == MAIN_AGENT;
        let rank = Rank::parse(&row.rank).unwrap_or(Rank::Subordinate);
        let status = AgentStatus::parse(&row.status).unwrap_or(AgentStatus::Attention);
        let (name, avatar) = if main {
            (
                lucia_name.clone(),
                lucia_avatar
                    .as_ref()
                    .map(|a| avatar_json(a, format!("/v1/profile/avatar/{}", a.id))),
            )
        } else {
            (
                agent_rooms::display_name(&store, &row.id),
                crate::agents::registry::stored_avatar(&row)
                    .map(|a| avatar_json(&a, format!("/v1/agents/{}/avatar/{}", row.id, a.id))),
            )
        };
        out.push(json!({
            "id": row.id,
            "name": name,
            "main": main,
            "rank": rank.id(),
            "rank_label": rank.label(),
            "one_line": line(&row.intro.one_line, LINE_MAX),
            "status": status.id(),
            "status_label": status.label(),
            "avatar": avatar,
        }));
    }
    Ok(out)
}

// ---------- 대화방 ----------

/// 방의 종류 이름.
fn room_kind_label(kind: &str) -> &'static str {
    match kind {
        "assign" => "맡긴 일",
        "ask" => "묻기",
        _ => "모름",
    }
}

/// 방의 뿌리(누가 시작했나) 이름.
fn root_label(root: &str) -> &'static str {
    match root {
        "human_chat" => "사람이 대화 중",
        "human_task" => "사람이 맡김",
        "self" => "스스로",
        _ => "모름",
    }
}

/// 말한 이·받는 이의 이름을 한 번만 읽는다(한 답 안에서).
struct Names<'s> {
    store: &'s Store,
    cache: HashMap<String, String>,
}

impl<'s> Names<'s> {
    fn new(store: &'s Store) -> Self {
        Self {
            store,
            cache: HashMap::new(),
        }
    }

    fn name(&mut self, id: &str) -> String {
        if let Some(n) = self.cache.get(id) {
            return n.clone();
        }
        let n = agent_rooms::display_name(self.store, id);
        self.cache.insert(id.to_owned(), n.clone());
        n
    }

    /// 말한 이·받는 이: `{kind, id, name}`. kind는 lucia | agent | user | daemon.
    fn party(&mut self, id: &str) -> Value {
        match id {
            MAIN_AGENT => json!({"kind": "lucia", "id": MAIN_AGENT, "name": self.name(MAIN_AGENT)}),
            "user" => json!({"kind": "user", "id": "user", "name": "사용자"}),
            "daemon" => json!({"kind": "daemon", "id": "daemon", "name": "데몬"}),
            other => json!({"kind": "agent", "id": other, "name": self.name(other)}),
        }
    }

    /// 방의 상대 에이전트: `{id, name}`(지운 에이전트도 이름이 남는다).
    fn agent(&mut self, id: &str) -> Value {
        json!({"id": id, "name": self.name(id)})
    }
}

/// 방 하나(`rooms.list`의 항목, `rooms.get`의 `room`).
fn room_view(store: &Store, names: &mut Names<'_>, room: &AgentRoom) -> Result<Value, StoreError> {
    let last = store.last_agent_message(&room.id, None)?.map(|m| {
        json!({
            "at": stamp(m.at),
            "from": names.party(&m.sender),
            "kind": m.kind,
            "kind_label": agent_rooms::kind_label(&m.kind),
            "line": line(&m.body, LINE_MAX).unwrap_or_default(),
        })
    });
    Ok(json!({
        "id": room.id,
        "agent": names.agent(&room.agent),
        "kind": room.kind,
        "kind_label": room_kind_label(&room.kind),
        "title": line(&room.title, LINE_MAX).unwrap_or_default(),
        "root": room.root,
        "root_label": root_label(&room.root),
        "status": room.status,
        "status_label": agent_rooms::status_label(&room.status),
        "note": line(&room.status_note, NOTE_MAX),
        "open": room.is_open(),
        "cost_usd": room.cost_usd,
        "budget_usd": room.budget_usd,
        "turns": room.turns,
        "turn_limit": ROOM_TURNS_MAX,
        "task": room.task_id.as_ref().map(|t| format!("t-{t}")),
        "created_at": stamp(room.created_at),
        "updated_at": stamp(room.updated_at),
        "closed_at": room.closed_at.map(stamp),
        "last": last,
    }))
}

/// 말 하나. 본문은 가림 필터를 거친다(저장할 때도 가렸지만, 그 뒤에 등록한 비밀도 가린다).
fn message_view(
    gw: &Gateway,
    store: &Store,
    client: &lucia_store::Client,
    names: &mut Names<'_>,
    m: &AgentMessage,
) -> Value {
    json!({
        "id": m.id,
        "at": stamp(m.at),
        "from": names.party(&m.sender),
        "to": m.recipient.as_deref().map(|r| names.party(r)),
        "kind": m.kind,
        "kind_label": agent_rooms::kind_label(&m.kind),
        "body": crate::mask::global().mask(&m.body),
        "files": m
            .files
            .iter()
            .map(|f| super::methods::file_by_id(gw, store, client, f))
            .collect::<Vec<_>>(),
        "external": m.external,
    })
}

/// 쪽 나누기 커서: 앞 쪽 마지막 방의 (열림, 바뀐 때, id). 앱은 해석하지 않고 되돌려 보낸다.
fn cursor_of(room: &AgentRoom) -> String {
    format!(
        "{}~{}~{}",
        u8::from(room.is_open()),
        room.updated_at.to_rfc3339_opts(SecondsFormat::Millis, true),
        room.id
    )
}

fn parse_cursor(s: &str) -> Option<(bool, DateTime<Utc>, &str)> {
    let mut parts = s.splitn(3, '~');
    let open = match parts.next()? {
        "1" => true,
        "0" => false,
        _ => return None,
    };
    let at = DateTime::parse_from_rfc3339(parts.next()?)
        .ok()?
        .with_timezone(&Utc);
    let id = parts.next().filter(|id| !id.is_empty())?;
    Some((open, at, id))
}

/// `rooms.list {agent?, open?, before?, limit?}`: 방 목록. 열린 방이 먼저, 그 안에서 최근에 바뀐 순.
struct RoomsList;

impl AppMethod for RoomsList {
    fn name(&self) -> &'static str {
        "rooms.list"
    }

    fn call<'a>(&'a self, ctx: CallContext<'a>, params: Value) -> CallFuture<'a> {
        Box::pin(async move { rooms_list(ctx.gateway, &params) })
    }
}

fn rooms_list(gw: &Gateway, params: &Value) -> Result<Value, CallError> {
    let agent = match &params["agent"] {
        Value::Null => None,
        Value::String(s) => Some(s.as_str()),
        _ => return Err(CallError::new("bad_params", "agent는 에이전트 id(문자열)")),
    };
    let open = match &params["open"] {
        Value::Null => None,
        Value::Bool(b) => Some(*b),
        _ => return Err(CallError::new("bad_params", "open은 참·거짓")),
    };
    let after = match &params["before"] {
        Value::Null => None,
        Value::String(s) => Some(
            parse_cursor(s)
                .ok_or_else(|| CallError::new("bad_params", "before는 앞 답의 next 값"))?,
        ),
        _ => return Err(CallError::new("bad_params", "before는 앞 답의 next 값")),
    };
    let limit = params["limit"]
        .as_u64()
        .map_or(ROOMS_DEFAULT, |l| l as usize)
        .clamp(1, ROOMS_MAX);
    let store = gw.store.lock().expect("store lock");
    let failed = |e: StoreError| CallError::owned("failed", &e.to_string());
    // 하나 더 읽어 다음 쪽이 있는지 본다.
    let mut rooms = store
        .agent_rooms_after(agent, open, after, limit + 1)
        .map_err(failed)?;
    let more = rooms.len() > limit;
    rooms.truncate(limit);
    let next = more.then(|| rooms.last().map(cursor_of)).flatten();
    let mut names = Names::new(&store);
    let items = rooms
        .iter()
        .map(|r| room_view(&store, &mut names, r))
        .collect::<Result<Vec<_>, _>>()
        .map_err(failed)?;
    Ok(json!({"rooms": items, "next": next}))
}

/// `rooms.get {id, before?, limit?}`: 방 하나와 그 말(오래된 것부터). `before`는 말 id(`history`와 같은 쪽 나누기).
struct RoomsGet;

impl AppMethod for RoomsGet {
    fn name(&self) -> &'static str {
        "rooms.get"
    }

    fn call<'a>(&'a self, ctx: CallContext<'a>, params: Value) -> CallFuture<'a> {
        Box::pin(async move { rooms_get(ctx.gateway, ctx.client, &params) })
    }
}

fn rooms_get(
    gw: &Gateway,
    client: &lucia_store::Client,
    params: &Value,
) -> Result<Value, CallError> {
    let Some(id) = params["id"].as_str() else {
        return Err(CallError::new("bad_params", "id(방 id)가 있어야 한다"));
    };
    let before = match &params["before"] {
        Value::Null => None,
        v => Some(
            v.as_i64()
                .ok_or_else(|| CallError::new("bad_params", "before는 말 id(정수)"))?,
        ),
    };
    let limit = params["limit"]
        .as_u64()
        .map_or(MESSAGES_DEFAULT, |l| l as usize)
        .clamp(1, MESSAGES_MAX);
    let store = gw.store.lock().expect("store lock");
    let failed = |e: StoreError| CallError::owned("failed", &e.to_string());
    let room = store
        .agent_room(id)
        .map_err(failed)?
        .ok_or_else(|| CallError::new("not_found", "없는 대화방"))?;
    // 하나 더 읽어 더 앞이 있는지 본다.
    let mut messages = store
        .agent_messages(&room.id, before, limit + 1)
        .map_err(failed)?;
    let more = messages.len() > limit;
    if more {
        messages.remove(0);
    }
    let mut names = Names::new(&store);
    let view = room_view(&store, &mut names, &room).map_err(failed)?;
    let items: Vec<Value> = messages
        .iter()
        .map(|m| message_view(gw, &store, client, &mut names, m))
        .collect();
    Ok(json!({"room": view, "messages": items, "more": more}))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Mutex;

    use axum::body::Body;
    use axum::extract::ConnectInfo;
    use chrono::Duration as Span;
    use lucia_store::{NewAgentMessage, NewAgentRoom};
    use tower::ServiceExt as _;

    use super::super::methods::dispatch;
    use super::*;
    use crate::agents::registry::{Registry, tests::input, validate_new};

    /// 사양서(docs/app-api.md 6.10)의 `agents.list` 예시. 실제 답과 꼴(키·값의 종류)이 같아야 한다.
    fn doc_agents() -> Value {
        json!({"agents": [
          {"id": "lucia", "name": "Lucia", "main": true, "rank": "main", "rank_label": "주", "one_line": null,
           "status": "on", "status_label": "켜짐",
           "avatar": {"id": "a_cfc0dacd5dcd71abf496c418", "url": "/v1/profile/avatar/a_cfc0dacd5dcd71abf496c418",
                      "mime": "image/png", "width": 800, "height": 800, "size": 579183,
                      "updated_at": "2026-11-20T04:43:07Z"}},
          {"id": "scout", "name": "스카우트", "main": false, "rank": "subordinate", "rank_label": "하위",
           "one_line": "웹에서 값을 찾아 표로 정리한다.", "status": "on", "status_label": "켜짐", "avatar": null}]})
    }

    /// 사양서 6.11의 `rooms.list` 예시.
    fn doc_rooms() -> Value {
        json!({"rooms": [
          {"id": "r3f9a0c12", "agent": {"id": "scout", "name": "스카우트"},
           "kind": "assign", "kind_label": "맡긴 일", "title": "노트북 세 모델 가격 비교",
           "root": "human_chat", "root_label": "사람이 대화 중",
           "status": "running", "status_label": "도는 중", "note": null, "open": true,
           "cost_usd": 0.42, "budget_usd": 3.0, "turns": 2, "turn_limit": 12,
           "task": "t-5f1c2a9e", "created_at": "2026-12-04T01:10:00Z", "updated_at": "2026-12-04T01:14:31Z",
           "closed_at": null,
           "last": {"at": "2026-12-04T01:14:31Z", "from": {"kind": "agent", "id": "scout", "name": "스카우트"},
                    "kind": "progress", "kind_label": "진행", "line": "두 번째 모델의 가격을 찾는 중"}}],
         "next": "1~2026-12-04T01:14:31.204Z~r3f9a0c12"})
    }

    /// 사양서 6.11의 `rooms.get` 예시(`room`은 `rooms.list`의 항목과 같다).
    fn doc_room() -> Value {
        json!({"room": doc_rooms()["rooms"][0].clone(),
         "messages": [
           {"id": 311, "at": "2026-12-04T01:10:00Z",
            "from": {"kind": "lucia", "id": "lucia", "name": "Lucia"},
            "to": {"kind": "agent", "id": "scout", "name": "스카우트"},
            "kind": "instruction", "kind_label": "맡김",
            "body": "노트북 세 모델 가격 비교\n\n아래 세 모델의 최저가를 표로 정리해 줘.",
            "files": [{"id": "f_9c1e0a7b2d4f", "name": "모델.txt", "size": 120, "mime": "text/plain",
                       "kind": "text", "reachable": true}],
            "external": false},
           {"id": 314, "at": "2026-12-04T01:14:31Z",
            "from": {"kind": "agent", "id": "scout", "name": "스카우트"},
            "to": {"kind": "lucia", "id": "lucia", "name": "Lucia"},
            "kind": "progress", "kind_label": "진행", "body": "두 번째 모델의 가격을 찾는 중",
            "files": [], "external": true}],
         "more": false})
    }

    /// 꼴이 같은가: 객체는 키가 같고, 배열은 앞에서부터 짝지어, 나머지는 값의 종류가 같다.
    fn same_shape(doc: &Value, real: &Value, at: &str) {
        match (doc, real) {
            (Value::Object(d), Value::Object(r)) => {
                let dk: Vec<&String> = d.keys().collect();
                let rk: Vec<&String> = r.keys().collect();
                assert_eq!(dk, rk, "{at}의 키");
                for (k, v) in d {
                    same_shape(v, &r[k], &format!("{at}.{k}"));
                }
            }
            (Value::Array(d), Value::Array(r)) => {
                assert!(r.len() >= d.len(), "{at}: 실제 답의 항목이 모자라다");
                for (i, (dv, rv)) in d.iter().zip(r).enumerate() {
                    same_shape(dv, rv, &format!("{at}[{i}]"));
                }
            }
            (Value::Number(_), Value::Number(_))
            | (Value::String(_), Value::String(_))
            | (Value::Bool(_), Value::Bool(_))
            | (Value::Null, Value::Null) => {}
            _ => panic!("{at}: 문서 {doc} / 실제 {real}"),
        }
    }

    struct Setup {
        gw: Arc<Gateway>,
        client: lucia_store::Client,
        token: String,
        data: PathBuf,
    }

    impl Drop for Setup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.data);
        }
    }

    impl Setup {
        fn store(&self) -> std::sync::MutexGuard<'_, Store> {
            self.gw.store.lock().unwrap()
        }

        async fn call(&self, method: &str, params: Value) -> Result<Value, CallError> {
            dispatch(&self.gw, &self.client, method, params).await
        }

        async fn get(
            &self,
            path: &str,
            token: Option<&str>,
        ) -> (u16, Vec<u8>, axum::http::HeaderMap) {
            let mut req = axum::http::Request::get(path);
            if let Some(t) = token {
                req = req.header("authorization", format!("Bearer {t}"));
            }
            let mut req = req.body(Body::empty()).unwrap();
            req.extensions_mut()
                .insert(ConnectInfo(std::net::SocketAddr::from((
                    [127, 0, 0, 1],
                    40000,
                ))));
            let r = self.gw.router().oneshot(req).await.unwrap();
            let status = r.status().as_u16();
            let headers = r.headers().clone();
            let body = axum::body::to_bytes(r.into_body(), usize::MAX)
                .await
                .unwrap()
                .to_vec();
            (status, body, headers)
        }

        fn add_agent(&self, id: &str, name: &str, rank: &str) {
            // 만든 순서가 목록 순서다: 같은 밀리초에 둘을 만들면 id 순으로 갈리므로 앞의 것보다 늦게 둔다.
            let last = self
                .store()
                .agents()
                .unwrap()
                .iter()
                .map(|a| a.created_at)
                .max();
            let now = last.map_or_else(Utc::now, |t| {
                t.max(Utc::now()) + chrono::Duration::milliseconds(1)
            });
            let mut new = input(id, "shared");
            new.profile.name = name.into();
            new.profile.rank = rank.into();
            new.intro.one_line = "웹에서 값을 찾아\n표로 정리한다.".into();
            let row = validate_new(&new, "Lucia", now).unwrap();
            let store = self.store();
            store.insert_agent(&row).unwrap();
            store.set_agent_status(id, "on", "", now).unwrap();
        }

        fn registry(&self) -> &Registry {
            self.gw.agent_registry.get().unwrap()
        }
    }

    /// 앱 하나(cl-1)와 등록부를 이은 접속 API. `start`이 거짓이면 등록부를 잇지 않는다(기능이 없는 데몬).
    fn setup(start: bool) -> Setup {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let store = Arc::new(Mutex::new(Store::open_in_memory().unwrap()));
        let token = super::super::new_token();
        store
            .lock()
            .unwrap()
            .create_client(
                "cl-1",
                "시험 앱",
                "app",
                &super::super::token_hash(&token),
                Utc::now(),
            )
            .unwrap();
        let client = store
            .lock()
            .unwrap()
            .active_client("cl-1")
            .unwrap()
            .unwrap();
        let (itx, _irx) = tokio::sync::mpsc::channel(8);
        let (ptx, _prx) = tokio::sync::mpsc::channel(8);
        let gw = Gateway::new(store.clone(), itx, ptx);
        let data =
            std::env::temp_dir().join(format!("lucia-gw-agents-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&data).unwrap();
        gw.set_files(Arc::new(crate::files::FileStore::new(
            data.join("files"),
            reqwest::Client::new(),
            store.clone(),
        )));
        if start {
            let registry = Registry {
                store: store.clone(),
                env: crate::agents::AgentEnv {
                    data_dir: data.clone(),
                    resident_sandbox: "lucia".into(),
                    antigravity_sandbox: "lucia-agy".into(),
                },
                sandboxes: crate::agents::sandbox::AgentSandboxes {
                    sbx: "/nonexistent/sbx".into(),
                    data_dir: data.clone(),
                    mcp_port: 47899,
                },
                mcp_url: "http://127.0.0.1:1/mcp".into(),
            };
            gw.start_agents(registry, CancellationToken::new());
        }
        Setup {
            gw,
            client,
            token,
            data,
        }
    }

    fn room<'a>(id: &'a str, agent: &'a str, task: Option<&'a str>) -> NewAgentRoom<'a> {
        NewAgentRoom {
            id,
            agent,
            kind: "assign",
            root: "human_chat",
            origin_run: None,
            origin: "resident",
            conversation: None,
            task_id: task,
            title: "노트북 세 모델\n가격 비교",
            budget_usd: 3.0,
            tainted: false,
        }
    }

    fn say<'a>(
        room: &'a str,
        sender: &'a str,
        recipient: Option<&'a str>,
        kind: &'a str,
        body: &'a str,
        files: &'a [String],
    ) -> NewAgentMessage<'a> {
        NewAgentMessage {
            room,
            sender,
            recipient,
            kind,
            body,
            files,
            run_id: None,
            external: sender != MAIN_AGENT,
        }
    }

    /// 목록: 맨 앞은 Lucia(프로필의 이름·그림), 그다음 만든 순. 앱에 필요한 것만 싣고, 지운 에이전트는 빠진다.
    #[tokio::test]
    async fn the_agent_list_puts_lucia_first_and_carries_only_what_the_app_needs() {
        let s = setup(true);
        let profile_dir = s.data.join("profile");
        let profile = crate::profile::Profile::new(s.gw.store.clone(), profile_dir);
        s.gw.set_profile(profile.clone());
        let lucia_avatar = profile
            .set(&crate::profile::tests::jpeg(512, 512), "lucia", Utc::now())
            .unwrap();
        s.add_agent("scout", "스카우트", "subordinate");
        s.add_agent("sage", "현자", "superior");
        s.store()
            .set_agent_status("sage", "attention", "인증이 만료됐다", Utc::now())
            .unwrap();

        let r = s.call("agents.list", Value::Null).await.unwrap();
        same_shape(&doc_agents(), &r, "agents.list");
        let list = r["agents"].as_array().unwrap();
        assert_eq!(list.len(), 3);
        assert_eq!(
            (&list[0]["id"], &list[0]["main"], &list[0]["rank_label"]),
            (&json!("lucia"), &json!(true), &json!("주"))
        );
        assert_eq!(list[0]["name"], "Lucia");
        assert_eq!(
            list[0]["avatar"]["url"],
            format!("/v1/profile/avatar/{}", lucia_avatar.id)
        );
        assert_eq!(list[1]["id"], "scout");
        assert_eq!(list[1]["name"], "스카우트");
        assert_eq!(
            list[1]["one_line"], "웹에서 값을 찾아 표로 정리한다.",
            "한 줄로"
        );
        assert_eq!(
            (&list[1]["status"], &list[1]["status_label"]),
            (&json!("on"), &json!("켜짐"))
        );
        assert_eq!(
            (&list[2]["rank"], &list[2]["rank_label"]),
            (&json!("superior"), &json!("상위"))
        );
        assert_eq!(
            (&list[2]["status"], &list[2]["status_label"]),
            (&json!("attention"), &json!("확인 필요"))
        );
        // 소개서의 나머지·모델·권한·한도·캐릭터·상태의 까닭은 싣지 않는다.
        for key in [
            "model",
            "harness",
            "tools",
            "max_grade",
            "intro",
            "character",
            "status_reason",
        ] {
            assert!(list[1].get(key).is_none(), "{key}");
        }
        // HTTP도 같다.
        let (status, body, headers) = s.get("/v1/agents", Some(&s.token)).await;
        assert_eq!(status, 200);
        assert_eq!(serde_json::from_slice::<Value>(&body).unwrap(), r);
        assert_eq!(headers["cache-control"], "private, no-cache");
        assert_eq!(s.get("/v1/agents", None).await.0, 401);

        // 지우면 목록에서 빠진다.
        s.store().delete_agent("scout", Utc::now()).unwrap();
        let r = s.call("agents.list", Value::Null).await.unwrap();
        let ids: Vec<&str> = r["agents"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, ["lucia", "sage"]);
    }

    /// 그림: 프로필 그림과 같은 머리(내용 해시 id, 영구 캐시). 지금 id만 받고, 지운 에이전트의 그림도 준다.
    #[tokio::test]
    async fn agent_pictures_are_served_like_the_profile_picture() {
        let s = setup(true);
        s.add_agent("scout", "스카우트", "subordinate");
        let picture = crate::profile::tests::jpeg(256, 256);
        let avatar = s
            .registry()
            .set_avatar("scout", &picture, Utc::now())
            .unwrap();
        let r = s.call("agents.list", Value::Null).await.unwrap();
        let shown = &r["agents"][1]["avatar"];
        let path = format!("/v1/agents/scout/avatar/{}", avatar.id);
        assert_eq!(shown["url"], path.as_str());
        assert_eq!(
            (
                shown["id"].as_str(),
                shown["mime"].as_str(),
                shown["width"].as_u64()
            ),
            (Some(avatar.id.as_str()), Some("image/jpeg"), Some(256))
        );
        assert_eq!(s.get(&path, None).await.0, 401);
        let (status, body, headers) = s.get(&path, Some(&s.token)).await;
        assert_eq!(status, 200);
        assert_eq!(body, picture);
        assert_eq!(headers["content-type"], "image/jpeg");
        assert_eq!(headers["etag"], format!("\"{}\"", avatar.id).as_str());
        assert_eq!(headers["x-content-type-options"], "nosniff");
        assert!(
            headers["cache-control"]
                .to_str()
                .unwrap()
                .contains("immutable")
        );
        for missing in [
            "/v1/agents/scout/avatar/a_000000000000000000000000".to_owned(),
            "/v1/agents/scout/avatar/..%2Fx".to_owned(),
            format!("/v1/agents/nobody/avatar/{}", avatar.id),
            // Lucia의 그림은 /v1/profile/avatar/{id}다.
            format!("/v1/agents/lucia/avatar/{}", avatar.id),
        ] {
            assert_eq!(s.get(&missing, Some(&s.token)).await.0, 404, "{missing}");
        }
        s.store().delete_agent("scout", Utc::now()).unwrap();
        assert_eq!(
            s.get(&path, Some(&s.token)).await.0,
            200,
            "지난 방에 보이도록"
        );

        // 등록부를 잇지 않은 데몬: 목록은 501, 그림은 404.
        let bare = setup(false);
        assert_eq!(bare.get("/v1/agents", Some(&bare.token)).await.0, 501);
        assert_eq!(bare.get(&path, Some(&bare.token)).await.0, 404);
    }

    /// 기능이 있는 데몬만 `welcome.capabilities.agents`가 참이고 메서드가 보인다.
    #[tokio::test]
    async fn welcome_shows_the_feature_only_when_the_registry_is_attached() {
        let conv = super::super::conversation("cl-1");
        let bare = setup(false);
        let w = super::super::welcome_frame(&bare.gw, &bare.client, &conv, 0, &[]);
        assert_eq!(w["capabilities"]["agents"], false);
        assert!(!bare.gw.method_names(&bare.client).contains(&"agents.list"));
        assert_eq!(
            bare.call("rooms.list", Value::Null).await.unwrap_err().code,
            "unknown_method"
        );

        let s = setup(true);
        let w = super::super::welcome_frame(&s.gw, &s.client, &conv, 0, &[]);
        assert_eq!(w["capabilities"]["agents"], true);
        let methods = s.gw.method_names(&s.client);
        for m in ["agents.list", "rooms.list", "rooms.get"] {
            assert!(methods.contains(&m), "{m}");
        }
    }

    /// 방 목록: 열린 방이 먼저, 최근에 바뀐 순. 커서로 쪽을 넘기고, 에이전트·열림으로 거른다.
    #[tokio::test]
    async fn the_room_list_pages_with_open_rooms_first_and_filters() {
        let s = setup(true);
        s.add_agent("scout", "스카우트", "subordinate");
        s.add_agent("sage", "현자", "superior");
        let base: DateTime<Utc> = "2026-12-04T01:00:00Z".parse().unwrap();
        let at = |m: i64| base + Span::minutes(m);
        {
            let store = s.store();
            for (id, agent, task, minute) in [
                ("r1", "scout", Some("task-1"), 1),
                ("r2", "scout", None, 2),
                ("r3", "sage", None, 3),
                ("r4", "scout", None, 4),
                ("r5", "scout", None, 5),
            ] {
                store
                    .create_agent_room(
                        &NewAgentRoom {
                            kind: if task.is_some() { "assign" } else { "ask" },
                            root: if id == "r3" { "self" } else { "human_chat" },
                            ..room(id, agent, task)
                        },
                        at(minute),
                    )
                    .unwrap();
            }
            store.begin_agent_room_turn("r1", at(10)).unwrap();
            store.add_agent_room_cost("r1", 0.42, at(10)).unwrap();
            store
                .add_agent_message(
                    &say("r1", MAIN_AGENT, Some("scout"), "instruction", "맡김", &[]),
                    at(10),
                )
                .unwrap();
            store
                .add_agent_message(
                    &say(
                        "r1",
                        "scout",
                        Some(MAIN_AGENT),
                        "progress",
                        "두 번째 모델의\n가격을 찾는 중",
                        &[],
                    ),
                    at(11),
                )
                .unwrap();
            store
                .set_agent_room_status("r4", "done", "", at(12))
                .unwrap();
            store
                .set_agent_room_status("r5", "failed", "예산을 다 썼다", at(13))
                .unwrap();
        }
        let r = s.call("rooms.list", Value::Null).await.unwrap();
        same_shape(
            &doc_rooms()["rooms"][0],
            &r["rooms"][0],
            "rooms.list.rooms[0]",
        );
        assert!(r["next"].is_null(), "한 쪽에 다 들어간다");
        let ids = |v: &Value| -> Vec<String> {
            v["rooms"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| r["id"].as_str().unwrap().to_owned())
                .collect()
        };
        assert_eq!(ids(&r), ["r1", "r3", "r2", "r5", "r4"]);
        let r1 = &r["rooms"][0];
        assert_eq!(r1["agent"], json!({"id": "scout", "name": "스카우트"}));
        assert_eq!(
            (&r1["kind"], &r1["kind_label"], &r1["root_label"]),
            (
                &json!("assign"),
                &json!("맡긴 일"),
                &json!("사람이 대화 중")
            )
        );
        assert_eq!(r1["title"], "노트북 세 모델 가격 비교");
        assert_eq!(
            (&r1["status"], &r1["status_label"], &r1["open"]),
            (&json!("running"), &json!("도는 중"), &json!(true))
        );
        assert_eq!(
            (&r1["cost_usd"], &r1["turns"], &r1["turn_limit"]),
            (&json!(0.42), &json!(1), &json!(ROOM_TURNS_MAX))
        );
        assert_eq!(r1["task"], "t-task-1");
        assert_eq!(r1["updated_at"], "2026-12-04T01:11:00Z");
        assert_eq!(r1["last"]["line"], "두 번째 모델의 가격을 찾는 중");
        assert_eq!(r1["last"]["from"]["kind"], "agent");
        assert_eq!(r["rooms"][1]["root_label"], "스스로");
        assert_eq!(r["rooms"][1]["kind_label"], "묻기");
        assert!(r["rooms"][1]["task"].is_null() && r["rooms"][1]["last"].is_null());
        let r5 = &r["rooms"][3];
        assert_eq!(
            (&r5["status_label"], &r5["note"], &r5["open"]),
            (&json!("실패"), &json!("예산을 다 썼다"), &json!(false))
        );
        assert_eq!(r5["closed_at"], "2026-12-04T01:13:00Z");

        // 쪽 나누기: 두 개씩.
        let mut seen = Vec::new();
        let mut before = Value::Null;
        for _ in 0..5 {
            let page = s
                .call("rooms.list", json!({"limit": 2, "before": before}))
                .await
                .unwrap();
            seen.extend(ids(&page));
            before = page["next"].clone();
            if before.is_null() {
                break;
            }
        }
        assert_eq!(seen, ["r1", "r3", "r2", "r5", "r4"]);

        // 거르기.
        let open = s.call("rooms.list", json!({"open": true})).await.unwrap();
        assert_eq!(ids(&open), ["r1", "r3", "r2"]);
        let closed = s.call("rooms.list", json!({"open": false})).await.unwrap();
        assert_eq!(ids(&closed), ["r5", "r4"]);
        let sage = s
            .call("rooms.list", json!({"agent": "sage"}))
            .await
            .unwrap();
        assert_eq!(ids(&sage), ["r3"]);
        let none = s
            .call("rooms.list", json!({"agent": "nobody"}))
            .await
            .unwrap();
        assert!(ids(&none).is_empty());

        // 잘못된 인자.
        for bad in [
            json!({"before": "아무 글"}),
            json!({"before": 3}),
            json!({"open": "yes"}),
            json!({"agent": 1}),
        ] {
            assert_eq!(
                s.call("rooms.list", bad.clone()).await.unwrap_err().code,
                "bad_params",
                "{bad}"
            );
        }
        // 한 쪽 크기는 1~50으로 맞춘다.
        let one = s.call("rooms.list", json!({"limit": 0})).await.unwrap();
        assert_eq!(ids(&one).len(), 1);
    }

    /// 방 하나: 말은 오래된 것부터, `before`로 앞을 읽는다. 본문은 가리고, 파일은 기록의 규칙대로.
    #[tokio::test]
    async fn a_room_reads_its_messages_with_paging_masking_and_files() {
        let s = setup(true);
        s.add_agent("scout", "스카우트", "subordinate");
        let files = s.gw.files.get().unwrap().clone();
        let now = Utc::now();
        // 앱 대화로 오간 파일은 받을 수 있고, 다른 곳의 파일은 받을 수 없다. 기록이 없는 ID도 있다.
        let mine = files
            .save(
                "in",
                "모델.txt",
                "모델 셋".as_bytes(),
                Some("app:cl-1"),
                now,
            )
            .unwrap();
        let elsewhere = files
            .save("out", "표.csv", "a,b".as_bytes(), None, now)
            .unwrap();
        let attached = vec![
            mine.id.clone(),
            elsewhere.id.clone(),
            "f_000000000000".to_owned(),
        ];
        let one = vec![mine.id.clone()];
        let secret = "시험용-방-비밀-0987654321";
        let ids: Vec<i64> = {
            let store = s.store();
            store
                .create_agent_room(&room("r1", "scout", Some("task-1")), now)
                .unwrap();
            vec![
                store
                    .add_agent_message(
                        &say(
                            "r1",
                            MAIN_AGENT,
                            Some("scout"),
                            "instruction",
                            "노트북 세 모델 가격 비교",
                            &one,
                        ),
                        now,
                    )
                    .unwrap(),
                store
                    .add_agent_message(
                        &say(
                            "r1",
                            "scout",
                            Some(MAIN_AGENT),
                            "progress",
                            "두 번째 모델의 가격을 찾는 중",
                            &[],
                        ),
                        now,
                    )
                    .unwrap(),
                store
                    .add_agent_message(
                        &say(
                            "r1",
                            MAIN_AGENT,
                            Some("scout"),
                            "message",
                            "표도 붙여 줘",
                            &attached,
                        ),
                        now,
                    )
                    .unwrap(),
                store
                    .add_agent_message(
                        &say(
                            "r1",
                            "scout",
                            Some(MAIN_AGENT),
                            "report",
                            &format!("끝났다. 키는 {secret}였다"),
                            &[],
                        ),
                        now,
                    )
                    .unwrap(),
                store
                    .add_agent_message(
                        &say("r1", "daemon", None, "notice", "방을 닫았다", &[]),
                        now,
                    )
                    .unwrap(),
                store
                    .add_agent_message(
                        &say("r1", "user", Some(MAIN_AGENT), "user", "고마워", &[]),
                        now,
                    )
                    .unwrap(),
            ]
        };
        // 저장한 뒤에 등록한 비밀도 읽을 때 가린다.
        crate::mask::global().register(secret);

        let all = s.call("rooms.get", json!({"id": "r1"})).await.unwrap();
        same_shape(&doc_room(), &all, "rooms.get");
        assert_eq!(all["more"], false);
        let msgs = all["messages"].as_array().unwrap();
        assert_eq!(
            msgs.iter()
                .map(|m| m["id"].as_i64().unwrap())
                .collect::<Vec<_>>(),
            ids
        );
        assert_eq!(
            msgs[0]["from"],
            json!({"kind": "lucia", "id": "lucia", "name": "Lucia"})
        );
        assert_eq!(
            msgs[0]["to"],
            json!({"kind": "agent", "id": "scout", "name": "스카우트"})
        );
        assert_eq!(
            (&msgs[0]["kind_label"], &msgs[0]["external"]),
            (&json!("맡김"), &json!(false))
        );
        assert_eq!(msgs[1]["external"], true);
        // 파일: 받을 수 있는 것, 받을 수 없는 것, 기록이 없는 것.
        let f = msgs[2]["files"].as_array().unwrap();
        assert_eq!(
            (&f[0]["name"], &f[0]["reachable"]),
            (&json!("모델.txt"), &json!(true))
        );
        assert!(f[0].get("gone").is_none());
        assert_eq!(
            (&f[1]["name"], &f[1]["reachable"]),
            (&json!("표.csv"), &json!(false))
        );
        assert_eq!(
            f[2],
            json!({"id": "f_000000000000", "name": "f_000000000000", "gone": true, "reachable": false})
        );
        // 가림: 본문과 방 목록의 마지막 말 한 줄.
        let report = msgs[3]["body"].as_str().unwrap();
        assert!(
            !report.contains(secret) && report.starts_with("끝났다."),
            "{report}"
        );
        assert_eq!(msgs[3]["kind_label"], "보고");
        assert_eq!(
            (
                &msgs[4]["from"]["kind"],
                &msgs[4]["to"],
                &msgs[4]["kind_label"]
            ),
            (&json!("daemon"), &Value::Null, &json!("데몬 알림"))
        );
        assert_eq!(
            msgs[5]["from"],
            json!({"kind": "user", "id": "user", "name": "사용자"})
        );

        // 쪽 나누기: 마지막 둘, 그 앞 넷.
        let tail = s
            .call("rooms.get", json!({"id": "r1", "limit": 2}))
            .await
            .unwrap();
        assert_eq!(tail["more"], true);
        let tail_ids: Vec<i64> = tail["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["id"].as_i64().unwrap())
            .collect();
        assert_eq!(tail_ids, ids[4..]);
        let head = s
            .call("rooms.get", json!({"id": "r1", "before": ids[4]}))
            .await
            .unwrap();
        assert_eq!(head["more"], false);
        assert_eq!(head["messages"].as_array().unwrap().len(), 4);

        // 오류.
        assert_eq!(
            s.call("rooms.get", json!({"id": "rzzzzzzzz"}))
                .await
                .unwrap_err()
                .code,
            "not_found"
        );
        assert_eq!(
            s.call("rooms.get", Value::Null).await.unwrap_err().code,
            "bad_params"
        );
        assert_eq!(
            s.call("rooms.get", json!({"id": "r1", "before": "x"}))
                .await
                .unwrap_err()
                .code,
            "bad_params"
        );
        // 방 목록의 마지막 말은 사용자의 말이다.
        let list = s.call("rooms.list", Value::Null).await.unwrap();
        assert_eq!(list["rooms"][0]["last"]["line"], "고마워");
        drop(files);
    }

    /// 지운 에이전트: 목록에서 빠지지만 지난 방에는 이름이 남는다.
    #[tokio::test]
    async fn a_deleted_agent_leaves_the_list_but_keeps_its_name_in_past_rooms() {
        let s = setup(true);
        s.add_agent("scout", "스카우트", "subordinate");
        let now = Utc::now();
        {
            let store = s.store();
            store
                .create_agent_room(&room("r1", "scout", None), now)
                .unwrap();
            store
                .add_agent_message(
                    &say("r1", "scout", Some(MAIN_AGENT), "report", "끝", &[]),
                    now,
                )
                .unwrap();
            store.set_agent_room_status("r1", "done", "", now).unwrap();
            store.delete_agent("scout", now).unwrap();
        }
        let agents = s.call("agents.list", Value::Null).await.unwrap();
        assert_eq!(agents["agents"].as_array().unwrap().len(), 1);
        let rooms = s.call("rooms.list", Value::Null).await.unwrap();
        assert_eq!(rooms["rooms"][0]["agent"]["name"], "스카우트");
        let one = s.call("rooms.get", json!({"id": "r1"})).await.unwrap();
        assert_eq!(one["room"]["agent"]["name"], "스카우트");
        assert_eq!(one["messages"][0]["from"]["name"], "스카우트");
    }

    /// 앱이 연결되어 있을 때만 보고, 등록부나 방이 바뀐 때만 그 프레임을 한 번 보낸다.
    #[tokio::test]
    async fn agents_and_rooms_frames_are_sent_only_when_something_changed() {
        let s = setup(false);
        let cancel = CancellationToken::new();
        tokio::spawn(watch(
            Arc::downgrade(&s.gw),
            cancel.clone(),
            Duration::from_millis(40),
        ));
        let wait = |ms: u64| tokio::time::sleep(Duration::from_millis(ms));
        let drain = |rx: &mut tokio::sync::mpsc::UnboundedReceiver<Value>| {
            let mut got = Vec::new();
            while let Ok(v) = rx.try_recv() {
                got.push(v["type"].as_str().unwrap().to_owned());
            }
            got
        };

        // 연결되면 처음 한 번씩 알린다. 그대로면 더 보내지 않는다.
        wait(100).await;
        let (_, mut rx) = s.gw.attach_for_test("cl-1");
        wait(150).await;
        assert_eq!(drain(&mut rx), ["agents", "rooms"]);
        wait(150).await;
        assert!(drain(&mut rx).is_empty());

        // 에이전트가 생기면 agents만.
        s.add_agent("scout", "스카우트", "subordinate");
        wait(150).await;
        assert_eq!(drain(&mut rx), ["agents"]);

        // 방이 생기고 말이 더해지면 rooms만.
        s.store()
            .create_agent_room(&room("r1", "scout", None), Utc::now())
            .unwrap();
        wait(150).await;
        assert_eq!(drain(&mut rx), ["rooms"]);
        s.store()
            .add_agent_message(
                &say("r1", "scout", Some(MAIN_AGENT), "progress", "반쯤", &[]),
                Utc::now() + Span::seconds(1),
            )
            .unwrap();
        wait(150).await;
        assert_eq!(drain(&mut rx), ["rooms"]);

        // 상태가 바뀌어도 한 번.
        s.store()
            .set_agent_status("scout", "off", "", Utc::now())
            .unwrap();
        wait(150).await;
        assert_eq!(drain(&mut rx), ["agents"]);

        cancel.cancel();
        wait(100).await;
        s.add_agent("sage", "현자", "superior");
        wait(150).await;
        assert!(drain(&mut rx).is_empty(), "멈춘 뒤에는 보내지 않는다");
    }
}
