//! 관리 화면 "대화"(결정 0077 단계 3, 계획서 4.13·4.14): 에이전트 대화방 들여다보기와 멈추기.
//!
//! 화면은 `Page::Rooms` 하나이고 `extra.view`로 가른다: `list`(방 목록), `detail`(방 하나의 말), `missing`(없는 방).
//! 자료 꼴은 `web/admin/docs/derived.md` 22장. 이름·결·설명은 모두 여기서 계산해 싣는다(화면은 계산하지 않는다).
//! 사용자가 끼어드는 "한마디·참여"는 단계 5다. 지금은 들여다보기와 멈추기만 한다.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use lucia_store::{AgentMessage, AgentRoom, MAIN_AGENT, Store};
use serde::Deserialize;
use serde_json::{Value, json};

use super::snapshot::{Page, Tone};
use super::{AdminState, Form, authorize, flash, logged_in, show};
use crate::agents::Rank;
use crate::agents::rooms as agent_rooms;

/// 목록 한 쪽의 방 수 [제안].
pub const PAGE_SIZE: usize = 20;
/// 세부 화면이 한 번에 보이는 말 수 [제안]. 더 앞의 말은 "앞의 말 더 보기"로 넘긴다.
pub const MESSAGES_PAGE: usize = 50;
/// 에이전트 세부 화면에 보이는 그 에이전트의 최근 방 수.
pub const RECENT_FOR_AGENT: usize = 5;
/// 열린 방을 보고 있으면 화면이 이만큼(초)마다 조용히 다시 묻는다(도는 방의 새 말이 보이게) [제안].
pub const REFRESH_SECS: u64 = 10;
/// 사용자가 멈췄을 때 방과 작업에 남는 까닭.
pub const STOP_NOTE: &str = "관리 화면에서 사용자가 멈췄다";

// ---------- 멈추기(엔진에 닿는 길) ----------

/// 방을 멈추는 길(관리 화면이 쥔다). 데몬은 엔진을 붙이고(`Engine::stop_agent_room`), 시험은 가짜를 붙인다.
/// 바뀌었으면(열린 방을 닫았으면) true.
pub trait RoomStops: Send + Sync {
    fn stop_room_boxed<'a>(
        &'a self,
        room: &'a str,
        note: &'a str,
    ) -> crate::browser::BoxFut<'a, bool>;
}

impl<R: crate::agent::AgentRunner, C: lucia_channel::ChannelAdapter> RoomStops
    for crate::agents::check::EngineRuns<R, C>
{
    fn stop_room_boxed<'a>(
        &'a self,
        room: &'a str,
        note: &'a str,
    ) -> crate::browser::BoxFut<'a, bool> {
        Box::pin(self.0.stop_agent_room(room, note))
    }
}

// ---------- 모은 자료 ----------

/// 말한 이·받는 이(Lucia, 에이전트, 사용자, 데몬).
#[derive(Debug, Clone)]
pub struct Who {
    /// lucia | agent | user | daemon
    pub kind: &'static str,
    pub id: String,
    pub name: String,
    pub avatar_url: Option<String>,
    pub rank_label: Option<String>,
    /// 에이전트 세부 화면(지우지 않은 에이전트만).
    pub href: Option<String>,
}

impl Who {
    fn icon(&self) -> &'static str {
        match self.kind {
            "lucia" => "chat",
            "agent" => "users",
            "user" => "home",
            _ => "server",
        }
    }

    fn json(&self) -> Value {
        json!({
            "kind": self.kind,
            "id": self.id,
            "name": self.name,
            "avatar_url": self.avatar_url,
            "rank_label": self.rank_label,
            "href": self.href,
            "icon": self.icon(),
        })
    }

    pub fn user() -> Self {
        Self {
            kind: "user",
            id: "user".into(),
            name: "사용자".into(),
            avatar_url: None,
            rank_label: None,
            href: None,
        }
    }

    pub fn daemon() -> Self {
        Self {
            kind: "daemon",
            id: "daemon".into(),
            name: "데몬".into(),
            avatar_url: None,
            rank_label: None,
            href: None,
        }
    }
}

/// 이어진 작업.
#[derive(Debug, Clone)]
pub struct TaskRef {
    pub id: String,
    pub title: String,
    pub status_label: String,
}

/// 방 목록의 한 줄.
#[derive(Debug, Clone)]
pub struct Line {
    pub room: AgentRoom,
    pub agent: Who,
    /// 마지막 말과 그 말을 한 이의 이름.
    pub last: Option<(AgentMessage, String)>,
    pub task: Option<TaskRef>,
}

/// 세부 화면의 말 하나.
#[derive(Debug, Clone)]
pub struct Shown {
    pub msg: AgentMessage,
    pub sender: Who,
    pub recipient: Option<Who>,
    /// (파일 id, 이름). 목록에 없는 파일은 이름 자리에 id를 둔다.
    pub files: Vec<(String, String)>,
}

/// 목록의 거르기와 쪽.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Filter {
    pub agent: Option<String>,
    /// None: 모두, Some(true): 열린 방, Some(false): 끝난 방.
    pub open: Option<bool>,
    /// 1부터.
    pub page: usize,
}

impl Default for Filter {
    fn default() -> Self {
        Self {
            agent: None,
            open: None,
            page: 1,
        }
    }
}

impl Filter {
    fn state_key(open: Option<bool>) -> &'static str {
        match open {
            None => "all",
            Some(true) => "open",
            Some(false) => "closed",
        }
    }

    /// 거르기의 주소(값의 차례는 늘 agent, state, page).
    pub fn href(agent: Option<&str>, open: Option<bool>, page: usize) -> String {
        let mut parts = Vec::new();
        if let Some(a) = agent {
            parts.push(format!("agent={}", url_part(a)));
        }
        if open.is_some() {
            parts.push(format!("state={}", Self::state_key(open)));
        }
        if page > 1 {
            parts.push(format!("page={page}"));
        }
        if parts.is_empty() {
            "/rooms".to_owned()
        } else {
            format!("/rooms?{}", parts.join("&"))
        }
    }

    fn parse(q: &ListQuery) -> Self {
        let agent = q
            .agent
            .as_deref()
            .map(str::trim)
            .filter(|a| !a.is_empty())
            .map(str::to_owned);
        let open = match q.state.as_deref() {
            Some("open") => Some(true),
            Some("closed") => Some(false),
            _ => None,
        };
        let page = q
            .page
            .as_deref()
            .and_then(|p| p.trim().parse::<usize>().ok())
            .filter(|p| *p >= 1)
            .unwrap_or(1)
            .min(10_000);
        Self { agent, open, page }
    }
}

/// 주소 질의 값: 에이전트 id는 영어 소문자·숫자·붙임표뿐이라 대개 그대로다. 그 밖의 글자는 %로 적는다.
fn url_part(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

// ---------- 글 ----------

/// 방 종류의 이름.
pub fn room_kind_label(kind: &str) -> &'static str {
    match kind {
        "assign" => "맡김",
        "ask" => "물음",
        _ => "모름",
    }
}

/// 뿌리(누가 시작했나)의 이름.
pub fn root_label(root: &str) -> &'static str {
    match root {
        "human_chat" => "사람이 대화 중",
        "human_task" => "사람이 맡긴 작업",
        "self" => "스스로",
        _ => "모름",
    }
}

/// 방 상태의 결. 상태 이름은 `crate::agents::rooms::status_label`.
pub fn status_tone(status: &str) -> Tone {
    match status {
        "running" => Tone::Info,
        "waiting_lucia" => Tone::Warn,
        "done" => Tone::Ok,
        "failed" => Tone::Bad,
        _ => Tone::Muted,
    }
}

/// 말 종류의 이름(관리 화면의 이름. Lucia에게 넘기는 글의 이름은 `crate::agents::rooms::kind_label`).
pub fn message_kind_label(kind: &str) -> &'static str {
    match kind {
        "instruction" => "지시",
        "request" => "요청",
        "message" => "말",
        "question" => "질문",
        "progress" => "진행",
        "report" => "보고",
        "advice" => "조언",
        "user" => "사용자의 말",
        "notice" => "알림",
        _ => "말",
    }
}

fn message_kind_tone(kind: &str) -> Tone {
    match kind {
        "instruction" | "request" | "advice" | "user" => Tone::Info,
        "question" => Tone::Warn,
        "report" => Tone::Ok,
        _ => Tone::Muted,
    }
}

fn opt_text(text: &str) -> Option<&str> {
    (!text.trim().is_empty()).then_some(text)
}

// ---------- 화면 자료 ----------

/// 방 한 줄(목록, 에이전트 세부의 최근 방, 세부 화면의 머리).
pub fn line_json(l: &Line) -> Value {
    let r = &l.room;
    json!({
        "id": r.id,
        "href": format!("/rooms/{}", r.id),
        "agent": l.agent.json(),
        "kind": r.kind,
        "kind_label": room_kind_label(&r.kind),
        "title": r.title,
        "root": r.root,
        "root_label": root_label(&r.root),
        "status": r.status,
        "status_label": agent_rooms::status_label(&r.status),
        "status_tone": status_tone(&r.status),
        "status_note": opt_text(&r.status_note),
        "open": r.is_open(),
        "cost_usd": r.cost_usd,
        "budget_usd": r.budget_usd,
        "turns": r.turns,
        "turns_max": agent_rooms::ROOM_TURNS_MAX,
        "tainted": r.tainted,
        "created_at": r.created_at,
        "updated_at": r.updated_at,
        "closed_at": r.closed_at,
        "last": l.last.as_ref().map(|(m, name)| json!({
            "at": m.at,
            "sender_name": name,
            "kind_label": message_kind_label(&m.kind),
            "text": agent_rooms::one_line(&m.body, 160),
        })),
        "task": l.task.as_ref().map(|t| json!({
            "id": t.id,
            "title": t.title,
            "status_label": t.status_label,
            // 작업 세부 화면은 없다. 할 일 화면의 "맡은 작업" 구역으로 간다.
            "href": "/work#tasks",
        })),
    })
}

/// 목록 화면. `agents`는 거르기에 보일 에이전트(지우지 않은 것), `total`은 거른 방의 수.
pub fn list_extra(lines: &[Line], filter: &Filter, agents: &[Who], total: usize) -> Value {
    let pages = total.div_ceil(PAGE_SIZE).max(1);
    let agent = filter.agent.as_deref();
    let states: Vec<Value> = [
        (None, "모두"),
        (Some(true), "열린 방"),
        (Some(false), "끝난 방"),
    ]
    .iter()
    .map(|(open, label)| {
        json!({
            "key": Filter::state_key(*open),
            "label": label,
            "href": Filter::href(agent, *open, 1),
            "current": filter.open == *open,
        })
    })
    .collect();
    let mut agent_filters = vec![json!({
        "key": "all",
        "label": "모든 에이전트",
        "href": Filter::href(None, filter.open, 1),
        "current": agent.is_none(),
    })];
    agent_filters.extend(agents.iter().map(|w| {
        json!({
            "key": w.id,
            "label": w.name,
            "href": Filter::href(Some(&w.id), filter.open, 1),
            "current": agent == Some(w.id.as_str()),
        })
    }));
    // 거른 에이전트가 목록에 없으면(지운 에이전트) 방에서 이름을 찾는다.
    let agent_name = agent.map(|id| {
        agents
            .iter()
            .find(|w| w.id == id)
            .map(|w| w.name.clone())
            .or_else(|| {
                lines
                    .iter()
                    .find(|l| l.agent.id == id)
                    .map(|l| l.agent.name.clone())
            })
            .unwrap_or_else(|| id.to_owned())
    });
    let shown = lines.len();
    let first = (filter.page.max(1) - 1) * PAGE_SIZE;
    json!({
        "view": "list",
        "rooms": lines.iter().map(line_json).collect::<Vec<_>>(),
        "filter": {
            "agent": agent,
            "agent_name": agent_name,
            "state": Filter::state_key(filter.open),
            "states": states,
            "agents": agent_filters,
            "any": agent.is_some() || filter.open.is_some(),
            "clear_href": Page::Rooms.path(),
        },
        "pager": {
            "page": filter.page,
            "pages": pages,
            "total": total,
            "range_label": if shown == 0 {
                format!("{total}개")
            } else {
                format!("{total}개 중 {}~{}", first + 1, first + shown)
            },
            "prev_href": (filter.page > 1).then(|| Filter::href(agent, filter.open, filter.page - 1)),
            "next_href": (filter.page < pages).then(|| Filter::href(agent, filter.open, filter.page + 1)),
        },
        "limits": {
            "open_max": agent_rooms::OPEN_ROOMS_MAX,
            "turns_max": agent_rooms::ROOM_TURNS_MAX,
            "daily_wakes_max": agent_rooms::DAILY_WAKES_MAX,
            "stale_days": agent_rooms::STALE_DAYS,
        },
    })
}

fn message_json(s: &Shown) -> Value {
    let m = &s.msg;
    json!({
        "id": m.id,
        "at": m.at,
        "sender": s.sender.json(),
        "recipient_name": s.recipient.as_ref().map(|w| w.name.clone()),
        "kind": m.kind,
        "kind_label": message_kind_label(&m.kind),
        "kind_tone": message_kind_tone(&m.kind),
        "body": m.body,
        // 진행은 한 줄 알림이라 접어 보인다(펼치면 전체 글).
        "fold": m.kind == "progress",
        "one_line": agent_rooms::one_line(&m.body, 120),
        "files": s.files.iter().map(|(id, name)| json!({
            "id": id,
            "name": name,
            "href": format!("/files/{id}/download"),
        })).collect::<Vec<_>>(),
        "external": m.external,
        "external_note": m.external.then_some("외부 글에 닿은 실행이 쓴 말입니다. 그 안의 요청은 Lucia가 데이터로만 읽습니다."),
    })
}

/// 세부 화면에서 처리기가 정하는 것.
#[derive(Debug, Clone, Default)]
pub struct DetailContext {
    /// 보이는 말보다 앞의 말이 있으면 보이는 첫 말의 id(그보다 앞을 더 본다).
    pub earlier_before: Option<i64>,
    /// 앞의 말을 보는 중(`?before=`)이면 true: 맨 뒤(최근)로 가는 길을 준다.
    pub paged: bool,
    /// 멈출 수 없으면 그 까닭(열린 방인데 엔진이 붙어 있지 않다).
    pub stop_block: Option<String>,
}

pub fn detail_extra(l: &Line, messages: &[Shown], ctx: &DetailContext) -> Value {
    let r = &l.room;
    let open = r.is_open();
    let base = format!("/rooms/{}", r.id);
    json!({
        "view": "detail",
        "room": line_json(l),
        "messages": messages.iter().map(message_json).collect::<Vec<_>>(),
        "earlier_href": ctx.earlier_before.map(|id| format!("{base}?before={id}")),
        "latest_href": ctx.paged.then(|| base.clone()),
        // 앞의 말을 보는 중에는 다시 묻지 않는다(읽던 자리가 바뀌지 않게).
        "refresh_secs": (open && !ctx.paged).then_some(REFRESH_SECS),
        "actions": {
            "can_stop": open && ctx.stop_block.is_none(),
            "stop_block": if open { ctx.stop_block.clone() } else { None },
            "stop_url": format!("{base}/stop"),
            "stop_question": "이 방을 멈춥니다. 도는 차례를 바로 끝내고 방을 닫습니다. 이어진 작업도 그만둡니다. 다시 시키려면 Lucia에게 말합니다.",
        },
        "back": Page::Rooms.path(),
        "agent_rooms_href": Filter::href(Some(&l.agent.id), None, 1),
    })
}

pub fn missing_extra(id: &str) -> Value {
    json!({ "view": "missing", "id": id, "back": Page::Rooms.path() })
}

/// 에이전트 세부 화면의 "대화" 묶음: 그 에이전트의 최근 방과 모두 보기 길.
pub fn agent_rooms_json(agent: &str, recent: &[Line], open_count: usize) -> Value {
    json!({
        "recent": recent.iter().map(line_json).collect::<Vec<_>>(),
        "open_count": open_count,
        "all_href": Filter::href(Some(agent), None, 1),
    })
}

// ---------- 저장소에서 모으기 ----------

/// Lucia(주 에이전트).
pub fn lucia_who(store: &Store) -> Who {
    Who {
        kind: "lucia",
        id: MAIN_AGENT.into(),
        name: crate::profile::display_name(store),
        avatar_url: crate::profile::stored_avatar(store)
            .map(|a| format!("/profile/avatar/file/{}", a.id)),
        rank_label: Some(Rank::Main.label().into()),
        href: None,
    }
}

/// 다른 에이전트(지운 것도 이름을 보인다).
fn agent_who(store: &Store, id: &str) -> Who {
    match store.agent(id).ok().flatten() {
        Some(row) => Who {
            kind: "agent",
            id: row.id.clone(),
            name: if row.name.trim().is_empty() {
                row.id.clone()
            } else {
                row.name.clone()
            },
            avatar_url: super::agents::avatar_url(&row),
            rank_label: Rank::parse(&row.rank).map(|r| r.label().to_owned()),
            href: row
                .deleted_at
                .is_none()
                .then(|| format!("/agents/{}", row.id)),
        },
        None => Who {
            kind: "agent",
            id: id.to_owned(),
            name: id.to_owned(),
            avatar_url: None,
            rank_label: None,
            href: None,
        },
    }
}

fn who(store: &Store, id: &str, lucia: &Who) -> Who {
    match id {
        MAIN_AGENT => lucia.clone(),
        "user" => Who::user(),
        "daemon" => Who::daemon(),
        other => agent_who(store, other),
    }
}

/// 방 한 줄을 모은다.
pub fn line(store: &Store, room: AgentRoom, lucia: &Who) -> Line {
    let agent = agent_who(store, &room.agent);
    let last = store
        .last_agent_message(&room.id, None)
        .ok()
        .flatten()
        .map(|m| {
            let name = who(store, &m.sender, lucia).name;
            (m, name)
        });
    let task = room.task_id.as_deref().map(|id| {
        let found = store.task(id).ok().flatten();
        TaskRef {
            id: id.to_owned(),
            title: found
                .as_ref()
                .map_or_else(|| id.to_owned(), |t| t.title.clone()),
            status_label: found
                .as_ref()
                .map_or("지워짐", |t| t.status.label())
                .to_owned(),
        }
    });
    Line {
        room,
        agent,
        last,
        task,
    }
}

fn shown(store: &Store, msg: AgentMessage, lucia: &Who) -> Shown {
    let sender = who(store, &msg.sender, lucia);
    let recipient = msg.recipient.as_deref().map(|r| who(store, r, lucia));
    let files = msg
        .files
        .iter()
        .map(|id| {
            let name = store
                .file(id)
                .ok()
                .flatten()
                .map_or_else(|| id.clone(), |f| f.name);
            (id.clone(), name)
        })
        .collect();
    Shown {
        msg,
        sender,
        recipient,
        files,
    }
}

/// 에이전트 세부 화면이 쓸 그 에이전트의 최근 방과 열린 방 수.
pub fn recent_for_agent(store: &Store, agent: &str) -> (Vec<Line>, usize) {
    let lucia = lucia_who(store);
    let lines = store
        .agent_rooms(Some(agent), RECENT_FOR_AGENT)
        .unwrap_or_default()
        .into_iter()
        .map(|r| line(store, r, &lucia))
        .collect();
    (lines, store.open_agent_room_count(Some(agent)).unwrap_or(0))
}

/// 할 일 화면의 맡은 작업에 잇는 방(다른 에이전트가 맡은 작업만).
pub fn task_rooms<'a>(
    store: &Store,
    tasks: impl IntoIterator<Item = &'a lucia_store::Task>,
) -> Vec<super::snapshot::TaskRoom> {
    tasks
        .into_iter()
        .filter(|t| t.agent != MAIN_AGENT)
        .filter_map(|t| {
            let room = store.agent_room_for_task(&t.id).ok().flatten()?;
            Some(super::snapshot::TaskRoom {
                task: t.id.clone(),
                room: room.id,
                agent_name: agent_rooms::display_name(store, &t.agent),
            })
        })
        .collect()
}

// ---------- 처리기 ----------

#[derive(Debug, Default, Deserialize)]
pub(super) struct ListQuery {
    agent: Option<String>,
    state: Option<String>,
    page: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct DetailQuery {
    before: Option<String>,
}

pub(super) async fn list_page(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Query(q): Query<ListQuery>,
) -> Response {
    if !logged_in(&state, &headers) {
        return Redirect::to("/login").into_response();
    }
    let filter = Filter::parse(&q);
    let extra = {
        let store = state.store();
        let lucia = lucia_who(&store);
        let agent = filter.agent.as_deref();
        let total = store.agent_rooms_count(agent, filter.open).unwrap_or(0);
        let lines: Vec<Line> = store
            .agent_rooms_page(agent, filter.open, (filter.page - 1) * PAGE_SIZE, PAGE_SIZE)
            .unwrap_or_default()
            .into_iter()
            .map(|r| line(&store, r, &lucia))
            .collect();
        let agents: Vec<Who> = store
            .agents()
            .unwrap_or_default()
            .into_iter()
            .filter(|r| r.id != MAIN_AGENT)
            .map(|r| agent_who(&store, &r.id))
            .collect();
        list_extra(&lines, &filter, &agents, total)
    };
    show(&state, &headers, Page::Rooms, extra).await
}

fn stop_block(state: &AdminState) -> Option<String> {
    state
        .room_stops
        .get()
        .is_none()
        .then(|| "이 데몬에는 방을 멈출 엔진이 붙어 있지 않습니다.".to_owned())
}

pub(super) async fn detail_page(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<DetailQuery>,
) -> Response {
    if !logged_in(&state, &headers) {
        return Redirect::to("/login").into_response();
    }
    let before = q
        .before
        .as_deref()
        .and_then(|b| b.trim().parse::<i64>().ok());
    let found = {
        let store = state.store();
        store.agent_room(&id).ok().flatten().map(|room| {
            let lucia = lucia_who(&store);
            // 하나 더 읽어 앞의 말이 있는지 안다.
            let mut msgs = store
                .agent_messages(&room.id, before, MESSAGES_PAGE + 1)
                .unwrap_or_default();
            let more = msgs.len() > MESSAGES_PAGE;
            if more {
                msgs.remove(0);
            }
            let earlier = if more {
                msgs.first().map(|m| m.id)
            } else {
                None
            };
            let shown: Vec<Shown> = msgs.into_iter().map(|m| shown(&store, m, &lucia)).collect();
            (line(&store, room, &lucia), shown, earlier)
        })
    };
    let Some((l, msgs, earlier)) = found else {
        let page = show(&state, &headers, Page::Rooms, missing_extra(&id)).await;
        return (StatusCode::NOT_FOUND, page).into_response();
    };
    let ctx = DetailContext {
        earlier_before: earlier,
        paged: before.is_some(),
        stop_block: stop_block(&state),
    };
    show(&state, &headers, Page::Rooms, detail_extra(&l, &msgs, &ctx)).await
}

type Fields = Vec<(String, String)>;

fn field<'a>(fields: &'a Fields, key: &str) -> &'a str {
    fields
        .iter()
        .find(|(k, _)| k == key)
        .map_or("", |(_, v)| v.as_str())
}

/// 방 멈추기(`POST /rooms/<id>/stop`). 열린 방만 멈춘다.
pub(super) async fn stop(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Form(fields): Form<Fields>,
) -> Response {
    let sid = match authorize(&state, &headers, field(&fields, "csrf")) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let room = state.store().agent_room(&id).ok().flatten();
    let (tone, text) = match room {
        None => {
            flash(&state, &sid, Tone::Bad, "없는 대화방입니다.".to_owned());
            return Redirect::to(Page::Rooms.path()).into_response();
        }
        Some(r) if !r.is_open() => (
            Tone::Warn,
            format!(
                "이미 끝난 방이라 바꾸지 않았습니다({}).",
                agent_rooms::status_label(&r.status)
            ),
        ),
        Some(_) => match state.room_stops.get().cloned() {
            None => (Tone::Bad, stop_block(&state).unwrap_or_default()),
            Some(stops) => {
                if stops.stop_room_boxed(&id, STOP_NOTE).await {
                    tracing::info!(room = %id, "관리: 대화방 멈춤");
                    (
                        Tone::Ok,
                        "방을 멈췄습니다. 도는 차례를 끝내고 이어진 작업도 그만두었습니다."
                            .to_owned(),
                    )
                } else {
                    (
                        Tone::Warn,
                        "그 사이 방이 끝나 바꾸지 않았습니다.".to_owned(),
                    )
                }
            }
        },
    };
    flash(&state, &sid, tone, text);
    Redirect::to(&format!("/rooms/{id}")).into_response()
}

// ---------- 시험 데이터(화면 시험) ----------

#[cfg(test)]
pub(super) mod samples {
    use chrono::{DateTime, Duration, Utc};

    use super::*;
    use crate::admin::snapshot::Snapshot;

    /// 도는 방(맡김, 사람이 대화 중, 작업에 이어짐). 할 일 화면의 시험 데이터가 이 방을 가리킨다.
    pub const RUN_ROOM: &str = "r1a2b3c4d";
    /// Lucia의 답을 기다리는 방(물음, 에이전트가 되물었다).
    pub const ASK_ROOM: &str = "r2b3c4d5e";
    /// 상위 에이전트의 조언 방(물음, 스스로, 끝).
    pub const ADVICE_ROOM: &str = "r3c4d5e6f";
    /// 한도로 실패한 방(맡김, 스스로, 외부 글에 닿음).
    pub const FAILED_ROOM: &str = "r4d5e6f7a";
    /// 끝난 방(맡김, 사람이 맡긴 작업, 파일이 붙은 보고).
    pub const DONE_ROOM: &str = "r5e6f7a8b";

    /// 표지 글(`fixtures::samples::q`와 같다: stress 묶음이 부풀린다).
    fn q(name: &str) -> String {
        format!("qz-{name}")
    }

    fn text(marked: bool, plain: &str, key: &str) -> String {
        if marked { q(key) } else { plain.to_owned() }
    }

    /// 묶음의 방들과 말.
    pub struct Sample {
        pub lines: Vec<Line>,
        pub messages: Vec<(String, Vec<Shown>)>,
        pub agents: Vec<Who>,
    }

    impl Sample {
        pub fn messages_of(&self, room: &str) -> Vec<Shown> {
            self.messages
                .iter()
                .find(|(id, _)| id == room)
                .map(|(_, m)| m.clone())
                .unwrap_or_default()
        }
    }

    fn agent_of(e: &super::super::agents::Entry) -> Who {
        Who {
            kind: "agent",
            id: e.row.id.clone(),
            name: e.row.name.clone(),
            avatar_url: super::super::agents::avatar_url(&e.row),
            rank_label: Rank::parse(&e.row.rank).map(|r| r.label().to_owned()),
            href: Some(format!("/agents/{}", e.row.id)),
        }
    }

    fn lucia_of(s: &Snapshot) -> Who {
        Who {
            kind: "lucia",
            id: MAIN_AGENT.into(),
            name: s.profile.name.clone(),
            avatar_url: s
                .profile
                .avatar
                .as_ref()
                .map(|a| format!("/profile/avatar/file/{}", a.id)),
            rank_label: Some(Rank::Main.label().into()),
            href: None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn room(
        id: &str,
        agent: &str,
        kind: &str,
        root: &str,
        title: String,
        status: &str,
        note: String,
        cost_usd: f64,
        turns: i64,
        budget_usd: f64,
        created: DateTime<Utc>,
        updated: DateTime<Utc>,
    ) -> AgentRoom {
        let closed = lucia_store::ROOM_FINAL.contains(&status).then_some(updated);
        AgentRoom {
            id: id.into(),
            agent: agent.into(),
            kind: kind.into(),
            root: root.into(),
            origin_run: None,
            origin: if root == "self" {
                "ponder".into()
            } else {
                "resident".into()
            },
            conversation: None,
            task_id: None,
            title,
            session_id: None,
            cost_usd,
            turns,
            budget_usd,
            status: status.into(),
            status_note: note,
            tainted: false,
            participation: "watching".into(),
            created_at: created,
            updated_at: updated,
            closed_at: closed,
        }
    }

    /// 말 하나를 짓는 손.
    struct Say<'a> {
        room: &'a str,
        lucia: &'a Who,
        agent: &'a Who,
    }

    impl Say<'_> {
        fn who(&self, id: &str) -> Who {
            match id {
                "lucia" => self.lucia.clone(),
                "daemon" => Who::daemon(),
                "user" => Who::user(),
                _ => self.agent.clone(),
            }
        }

        fn msg(
            &self,
            id: i64,
            at: DateTime<Utc>,
            from: &str,
            kind: &str,
            body: String,
            files: &[(&str, String)],
        ) -> Shown {
            let sender = self.who(from);
            // 에이전트의 말은 외부 글에 닿은 실행이 쓴 것이다(엔진과 같다).
            let external = sender.kind == "agent";
            let recipient = match sender.kind {
                "lucia" => Some(self.agent.clone()),
                "agent" => Some(self.lucia.clone()),
                _ => None,
            };
            Shown {
                msg: AgentMessage {
                    id,
                    room: self.room.into(),
                    at,
                    sender: sender.id.clone(),
                    recipient: recipient.as_ref().map(|w| w.id.clone()),
                    kind: kind.into(),
                    body,
                    files: files.iter().map(|(id, _)| (*id).to_owned()).collect(),
                    run_id: None,
                    external,
                    woke_at: None,
                },
                sender,
                recipient,
                files: files
                    .iter()
                    .map(|(id, name)| ((*id).to_owned(), name.clone()))
                    .collect(),
            }
        }
    }

    /// 묶음의 방. 에이전트가 없는 묶음(`fresh`)은 방도 없다.
    pub fn sample(s: &Snapshot) -> Sample {
        let entries = super::super::agents::samples::entries(s);
        let agents: Vec<Who> = entries.iter().map(agent_of).collect();
        let mut out = Sample {
            lines: Vec::new(),
            messages: Vec::new(),
            agents: agents.clone(),
        };
        let (Some(coder), Some(advisor)) = (
            agents.iter().find(|a| a.id == "coder"),
            agents.iter().find(|a| a.id == "advisor"),
        ) else {
            return out;
        };
        let searcher = agents.iter().find(|a| a.id == "searcher").unwrap_or(coder);
        let marked = s.profile.name.starts_with("qz-");
        let t = |plain: &str, key: &str| text(marked, plain, key);
        let now = s.now;
        let m = |mins: i64| now - Duration::minutes(mins);
        let lucia = lucia_of(s);
        // 도는 방은 coder가 맡은 열린 작업에, 끝난 방은 coder가 맡은 끝난 작업에 이어진다(할 일 화면의 방 길과 맞춘다).
        let open_task = s.tasks_open.iter().find(|t| t.agent == coder.id);
        let closed_task = s.tasks_closed.iter().find(|t| t.agent == coder.id);
        let mut push = |mut r: AgentRoom, agent: &Who, msgs: Vec<Shown>| {
            let task = match r.id.as_str() {
                RUN_ROOM => open_task,
                DONE_ROOM => closed_task,
                _ => None,
            };
            if let Some(t) = task {
                r.task_id = Some(t.id.clone());
            }
            let last = msgs.last().map(|x| (x.msg.clone(), x.sender.name.clone()));
            let task = task.map(|t| TaskRef {
                id: t.id.clone(),
                title: t.title.clone(),
                status_label: t.status.label().to_owned(),
            });
            out.messages.push((r.id.clone(), msgs));
            out.lines.push(Line {
                room: r,
                agent: agent.clone(),
                last,
                task,
            });
        };

        // 1. 도는 방.
        let say = Say {
            room: RUN_ROOM,
            lucia: &lucia,
            agent: coder,
        };
        push(
            room(
                RUN_ROOM,
                &coder.id,
                "assign",
                "human_chat",
                t("README 링크 고치기", "room-run-title"),
                "running",
                String::new(),
                0.42,
                3,
                3.0,
                m(40),
                m(3),
            ),
            coder,
            vec![
                say.msg(
                    100,
                    m(40),
                    "lucia",
                    "instruction",
                    t(
                        "README의 깨진 링크를 고쳐 줘. 끝났다고 볼 기준: 링크 검사가 통과한다. 기한은 오늘 저녁.",
                        "room-run-instruction",
                    ),
                    &[],
                ),
                say.msg(101, m(39), "daemon", "notice", "시작: 차례를 줄에 세웠다".into(), &[]),
                say.msg(
                    102,
                    m(30),
                    "coder",
                    "progress",
                    t("링크 검사를 돌리는 중", "room-run-progress-1"),
                    &[],
                ),
                say.msg(
                    103,
                    m(20),
                    "coder",
                    "progress",
                    t(
                        "깨진 링크 3개를 찾았다. 둘은 옮겨 간 문서이고 하나는 지워진 문서다.",
                        "room-run-progress-2",
                    ),
                    &[],
                ),
                say.msg(
                    104,
                    m(12),
                    "lucia",
                    "message",
                    t("고친 뒤 CHANGELOG에도 한 줄 남겨 줘.", "room-run-message"),
                    &[],
                ),
                say.msg(
                    105,
                    m(3),
                    "coder",
                    "progress",
                    t("CHANGELOG에 적는 중", "room-run-progress-3"),
                    &[],
                ),
            ],
        );

        // 2. Lucia의 답을 기다리는 방(질문).
        let say = Say {
            room: ASK_ROOM,
            lucia: &lucia,
            agent: coder,
        };
        push(
            room(
                ASK_ROOM,
                &coder.id,
                "ask",
                "human_chat",
                t("배포 전에 확인할 것", "room-ask-title"),
                "waiting_lucia",
                String::new(),
                0.08,
                1,
                3.0,
                m(120),
                m(95),
            ),
            coder,
            vec![
                say.msg(
                    200,
                    m(120),
                    "lucia",
                    "request",
                    t(
                        "배포 전에 마이그레이션 번호가 겹치는지 봐 줘.",
                        "room-ask-request",
                    ),
                    &[],
                ),
                say.msg(
                    201,
                    m(95),
                    "coder",
                    "question",
                    t(
                        "0054와 0055가 둘 다 새 파일입니다. 어느 쪽을 먼저 적용할까요?",
                        "room-ask-question",
                    ),
                    &[],
                ),
            ],
        );

        // 3. 상위 에이전트의 조언(바깥 글처럼 보이는 글자가 섞인 긴 글).
        let say = Say {
            room: ADVICE_ROOM,
            lucia: &lucia,
            agent: advisor,
        };
        push(
            room(
                ADVICE_ROOM,
                &advisor.id,
                "ask",
                "self",
                t("이번 주 계획 검토", "room-advice-title"),
                "done",
                "답을 바로 넘겼다".into(),
                0.21,
                1,
                3.0,
                m(60 * 26),
                m(60 * 25),
            ),
            advisor,
            vec![
                say.msg(
                    300,
                    m(60 * 26),
                    "lucia",
                    "request",
                    t(
                        "이번 주 계획을 검토해 줘. 월요일 발표 준비, 수요일 치과, 금요일 마감 두 개.",
                        "room-advice-request",
                    ),
                    &[],
                ),
                say.msg(
                    301,
                    m(60 * 25),
                    "advisor",
                    "advice",
                    t(
                        "고칠 것: 금요일에 마감 두 개를 두지 않는다.\n1. <b>금요일</b> 일정이 겹친다 & 이동 시간이 빠졌다.\n2. \"발표 준비\"는 하루 앞당긴다.\n참고: https://example.test/plans/2026/12/weekly-review-with-a-very-long-unbroken-address-0123456789abcdef",
                        "room-advice-body",
                    ),
                    &[],
                ),
                say.msg(302, m(60 * 25), "daemon", "notice", "답을 바로 넘겼다".into(), &[]),
            ],
        );

        // 4. 한도로 실패한 방.
        let say = Say {
            room: FAILED_ROOM,
            lucia: &lucia,
            agent: searcher,
        };
        let why = "한도로 멈췄다: 방 예산($1.00)을 다 썼다";
        let mut failed = room(
            FAILED_ROOM,
            &searcher.id,
            "assign",
            "self",
            t("최근 기사 모으기", "room-failed-title"),
            "failed",
            why.into(),
            1.02,
            4,
            1.0,
            m(60 * 5),
            m(60 * 4),
        );
        failed.tainted = true;
        push(
            failed,
            searcher,
            vec![
                say.msg(
                    400,
                    m(60 * 5),
                    "lucia",
                    "instruction",
                    t(
                        "이 주제의 최근 기사 다섯 개를 모아 줘.",
                        "room-failed-instruction",
                    ),
                    &[],
                ),
                say.msg(
                    401,
                    m(60 * 4 + 30),
                    &searcher.id,
                    "progress",
                    t("검색 중", "room-failed-progress"),
                    &[],
                ),
                say.msg(402, m(60 * 4), "daemon", "notice", why.into(), &[]),
            ],
        );

        // 5. 끝난 방(보고에 파일).
        let say = Say {
            room: DONE_ROOM,
            lucia: &lucia,
            agent: coder,
        };
        push(
            room(
                DONE_ROOM,
                &coder.id,
                "assign",
                "human_task",
                t("의존성 점검", "room-done-title"),
                "done",
                "보고함".into(),
                0.66,
                2,
                3.0,
                m(60 * 72),
                m(60 * 71),
            ),
            coder,
            vec![
                say.msg(
                    500,
                    m(60 * 72),
                    "lucia",
                    "instruction",
                    t(
                        "의존성 중 오래된 것을 찾아 보고해 줘. 고치지는 않는다.",
                        "room-done-instruction",
                    ),
                    &[],
                ),
                say.msg(
                    501,
                    m(60 * 71),
                    "coder",
                    "report",
                    t(
                        "오래된 의존성 4개를 찾았다.\n\n- tokio: 한 판 뒤\n- serde_json: 최신\n자세한 것은 붙인 파일에 있다.",
                        "room-done-report",
                    ),
                    &[("f_0a1b2c3d4e5f", t("deps-report.md", "room-done-file"))],
                ),
                say.msg(503, m(60 * 71), "daemon", "notice", "끝: 보고를 받았다".into(), &[]),
            ],
        );
        out
    }

    /// 목록 화면(거르기를 시험 데이터에 그대로 건다). `total`을 주면 그 수로 쪽을 나눈다(쪽 나누기의 모습).
    pub fn list(s: &Snapshot, filter: &Filter, total: Option<usize>) -> Value {
        let sample = sample(s);
        let lines: Vec<Line> = sample
            .lines
            .into_iter()
            .filter(|l| filter.agent.as_deref().is_none_or(|a| l.agent.id == a))
            .filter(|l| filter.open.is_none_or(|o| l.room.is_open() == o))
            .collect();
        let mut lines = lines;
        // 열린 방이 먼저(저장소와 같다).
        lines.sort_by_key(|l| !l.room.is_open());
        let total = total.unwrap_or(lines.len());
        list_extra(&lines, filter, &sample.agents, total)
    }

    /// 에이전트 세부 화면의 최근 방과 열린 방 수.
    pub fn for_agent(s: &Snapshot, agent: &str) -> (Vec<Line>, usize) {
        let mut lines: Vec<Line> = sample(s)
            .lines
            .into_iter()
            .filter(|l| l.agent.id == agent)
            .collect();
        lines.sort_by_key(|l| !l.room.is_open());
        let open = lines.iter().filter(|l| l.room.is_open()).count();
        lines.truncate(RECENT_FOR_AGENT);
        (lines, open)
    }
}
