//! 묻기 카드의 길(결정 0078 A3): 틀의 판정이 "묻기"인 도구 호출 하나를 고정해 카드로 올리고, 승인되면 데몬이 그
//! 호출을 그대로 다시 한다.
//!
//! - MCP 서버가 도구 호출 하나 동안 [`CALL`]에 그 호출(도구 이름, 인자, 실행의 범위, 카드 통로)을 싣는다.
//! - 틀([`crate::bounds::gate`])이 카드 길을 낸 도구([`ASKABLE`])의 그 항목에서 "묻기"로 판정하면 [`on_card`]가
//!   문지기([`super::admit`])를 거쳐 카드를 만들고, 모델에게 돌려줄 말을 남긴다([`outcome`]). 도구는 지금처럼
//!   [`crate::bounds::no_card_path`]로 답하고, 그 말이 이 말로 바뀐다(도구마다 고치지 않는다).
//! - 승인하면 [`REPLAY`] 안에서 같은 처리기를 같은 실행 id·범위로 다시 부른다. 그 동안 틀은 그 항목을 열고
//!   ([`replay_gate`]), 장부는 "사용자가 승인함"으로 적고 알림 카드를 만들지 않는다.

use std::cell::{Cell, RefCell};
use std::sync::{Arc, OnceLock};

use chrono::{DateTime, Utc};
use lucia_store::{NewApproval, Store};
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;

use super::{Admit, Ask, DEFERRED_TEXT, KIND_BOUNDS_ASK, PENDING_TEXT, POSTED_TEXT};
use crate::bounds::{Gate, Item, Level};

/// 카드 길을 낸 도구와 그 도구가 보는 틀의 항목. 여기에 없는 도구는 지금처럼 거절한다.
pub const ASKABLE: &[(&str, Item)] = &[
    ("file_create", Item::Files),
    ("file_keep", Item::Files),
    ("situation_add", Item::Upkeep),
    ("situation_update", Item::Upkeep),
    ("situation_resolve", Item::Upkeep),
    ("note_add", Item::Notes),
    ("note_update", Item::Notes),
    ("memory_archive", Item::MemoryArchive),
    ("skill_save", Item::SkillSave),
    ("task_start", Item::TaskStart),
    ("followup_create", Item::Upkeep),
    ("nudge_create", Item::Upkeep),
    ("nudge_done", Item::Upkeep),
    ("goal_create", Item::GoalCreate),
    ("goal_update", Item::GoalProgress),
    ("agenda_add", Item::Agenda),
    ("agenda_update", Item::Agenda),
];

/// 카드 길을 낸 도구면 그 항목.
pub fn askable(tool: &str) -> Option<Item> {
    ASKABLE.iter().find(|(t, _)| *t == tool).map(|(_, i)| *i)
}

/// 도구 호출 하나(MCP 서버가 싣는다).
pub struct Call {
    pub tool: String,
    pub args: Value,
    /// 실행의 범위(`tools::Policy::to_json`). 이름으로 좁힌 실행이면 `None`(카드로 묻지 않는다).
    pub grants: Option<Value>,
    /// 승인 데스크의 카드 통로. 없으면 카드 길이 없다(지금처럼 거절).
    pub posts: Option<UnboundedSender<String>>,
    outcome: RefCell<Option<String>>,
}

impl Call {
    pub fn new(
        tool: String,
        args: Value,
        grants: Option<Value>,
        posts: Option<UnboundedSender<String>>,
    ) -> Self {
        Self {
            tool,
            args,
            grants,
            posts,
            outcome: RefCell::new(None),
        }
    }
}

tokio::task_local! {
    /// MCP 도구 호출 하나 동안의 호출.
    pub static CALL: Call;
}

/// 이 호출에서 묻기 카드를 다뤘으면 모델에게 돌려줄 말.
pub fn outcome() -> Option<String> {
    CALL.try_with(|c| c.outcome.borrow().clone()).ok().flatten()
}

/// 틀이 "묻기"로 판정했다: 카드 길을 낸 도구의 그 항목이면 카드를 만든다(문지기를 거친다). 저장소를 잠근 채 부른다.
pub fn on_card(
    store: &Store,
    tz: chrono_tz::Tz,
    run: Option<&str>,
    item: Item,
    why: &str,
    now: DateTime<Utc>,
) {
    let _ = CALL.try_with(|call| {
        if call.outcome.borrow().is_some() || askable(&call.tool) != Some(item) {
            return;
        }
        let (Some(run), Some(grants), Some(posts)) =
            (run, call.grants.as_ref(), call.posts.as_ref())
        else {
            return;
        };
        let text = raise(
            store,
            tz,
            &Raised {
                tool: &call.tool,
                args: &call.args,
                grants,
                item,
                why,
                run,
            },
            posts,
            now,
        );
        *call.outcome.borrow_mut() = Some(text);
    });
}

struct Raised<'a> {
    tool: &'a str,
    args: &'a Value,
    grants: &'a Value,
    item: Item,
    why: &'a str,
    run: &'a str,
}

/// 외부 글을 읽은 실행인가.
pub fn tainted(run: &str) -> bool {
    crate::situation::is_tainted(run) || crate::situation::is_tainted(crate::runctx::parent(run))
}

/// 카드에 이어 하기 정보를 실을지: 사용자가 맡긴 작업(세션 잇기)과 스스로 시작한 실행(숙고 깨움)은 싣지 않는다.
fn resume_for(store: &Store, run: &str) -> Value {
    let base = crate::runctx::parent(run);
    if crate::tasks::task_of_run(base).is_some() || crate::bounds::self_started(store, run) {
        return Value::Null;
    }
    crate::delegation::resume_of(run)
}

fn raise(
    store: &Store,
    tz: chrono_tz::Tz,
    r: &Raised<'_>,
    posts: &UnboundedSender<String>,
    now: DateTime<Utc>,
) -> String {
    // 꼴이 틀린 호출은 카드로 고정하지 않는다: 승인해도 할 수 없는 카드가 된다. 평소의 인자 오류로 답한다.
    if let Some(replay) = replayer()
        && let Err(why) = replay.check(r.tool, r.args)
    {
        return format!("하지 않았다: 인자를 읽지 못했다({why}). 인자를 고쳐 다시 부른다.");
    }
    let key = key_of(r.tool, r.args);
    let tainted = tainted(r.run);
    let ask = Ask {
        item: r.item,
        key: &key,
        tool: r.tool,
        run: r.run,
        tainted,
    };
    let deferred = match super::admit(store, tz, &ask, now) {
        Admit::Refused(text) => return text,
        Admit::Pending(_) => return PENDING_TEXT.to_owned(),
        Admit::Post => false,
        Admit::Defer => true,
    };
    let id = uuid::Uuid::new_v4().simple().to_string();
    let summary = summary_of(r.tool, r.args);
    let ctx = crate::runctx::get(r.run).unwrap_or_default();
    let strict = crate::security::strict(store);
    let widen = super::widen_offer(&crate::bounds::load(store), strict, r.item, tainted);
    // 구역 안의 실행이면 그 구역에서만 넓힌다. 구역 만들기 카드에는 넓히기가 없다(결정 0078 A4).
    let (widen, zone) =
        crate::bounds::zones::ask_widen(store, r.run, r.tool, r.args, r.item, tainted, widen);
    let zone_create =
        r.tool == "goal_create" && crate::bounds::zones::create_summary(r.args).is_some();
    let payload = json!({
        "tool": r.tool,
        "args": r.args,
        "item": r.item.id(),
        "key": key,
        "why": r.why,
        "run": r.run,
        "grants": r.grants,
        "tainted": tainted,
        "cause": crate::bounds::cause_of(r.run),
        "run_kind": crate::delegation::run_kind(r.run),
        "stamp": stamp(store, r.tool, r.args),
        "ctx": {
            "followup": ctx.followup,
            "routine": ctx.routine,
            "goal": ctx.goal,
            "goal_review": ctx.goal_review,
        },
        "widen": widen,
        "zone": zone,
        "zone_create": zone_create,
        "defer_quiet": true,
        "resume": resume_for(store, r.run),
    });
    let expires_at = if deferred {
        super::deferred_expiry(now)
    } else {
        crate::delegation::unattended_card(store, tz, now)
    };
    let created = store.create_approval(
        &NewApproval {
            id: id.clone(),
            kind: KIND_BOUNDS_ASK.into(),
            payload,
            summary: summary.clone(),
            run_id: Some(r.run.to_owned()),
            expires_at,
        },
        now,
    );
    if let Err(e) = created {
        return format!("하지 않았다: {}. 묻는 카드도 만들지 못했다: {e}.", r.why);
    }
    super::tag(store, &id, &ask, deferred, now);
    let _ = store.add_activity(
        "ask_card",
        &format!(
            "{}: {summary}",
            if deferred {
                "카드 예산을 넘어 미룬 묻기"
            } else {
                "묻기 카드"
            }
        ),
        Some(r.run),
        now,
    );
    if deferred {
        return DEFERRED_TEXT.to_owned();
    }
    let _ = posts.send(id);
    POSTED_TEXT.to_owned()
}

fn clip(s: &str, max: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= max {
        return s.to_owned();
    }
    let mut out: String = s.chars().take(max).collect();
    out.push('…');
    out
}

/// 같은 종류 열쇠: 대상이 있으면 대상(파일은 디렉터리, 기억·스킬은 이름, 목표는 제목, 고치기는 id), 없으면 도구 이름과
/// 주된 글(제목·요약·본문의 첫 칸)의 앞 40자([`super::text_key`]: 한 번 거절해도 그 도구 전체가 막히지 않게). 글은 가려서
/// 넣는다.
pub fn key_of(tool: &str, args: &Value) -> String {
    let s = |k: &str| args[k].as_str().unwrap_or("").trim().to_owned();
    let key = match tool {
        "file_create" => {
            let name = s("name");
            match name.rsplit_once('/') {
                Some((dir, _)) if !dir.is_empty() => format!("{dir}/"),
                _ => "/".to_owned(),
            }
        }
        "memory_archive" | "skill_save" => s("name"),
        "goal_create" => s("title"),
        "file_keep" | "situation_update" | "situation_resolve" | "note_update" | "nudge_done"
        | "goal_update" | "agenda_update" => s("id"),
        _ => {
            let main = ["title", "summary", "text", "task", "body"]
                .iter()
                .map(|k| s(k))
                .find(|t| !t.is_empty())
                .unwrap_or_default();
            return super::text_key(tool, &main);
        }
    };
    if key.is_empty() {
        tool.to_owned()
    } else {
        clip(&key, 200)
    }
}

/// 카드에 보일 한 줄(데몬이 인자에서 만든다. 모델이 쓴 글은 자르고 가린다. 카드는 따로 이스케이프한다).
pub fn summary_of(tool: &str, args: &Value) -> String {
    let s = |k: &str| clip(args[k].as_str().unwrap_or(""), 120);
    let text = match tool {
        "file_create" => format!("파일 만들기: {}", s("name")),
        "file_keep" => format!("파일 보관 고치기: {}", s("id")),
        "situation_add" => format!("상황판에 더하기: {}", s("summary")),
        "situation_update" => format!("상황판 고치기 {}: {}", s("id"), s("summary")),
        "situation_resolve" => format!("상황판 항목 닫기: {}", s("id")),
        "note_add" => format!("책상 메모 더하기: {}", s("text")),
        "note_update" => format!("책상 메모 고치기: {}", s("id")),
        "memory_archive" => {
            if args["restore"].as_bool() == Some(true) {
                format!("보관한 기억 되살리기: {}", s("name"))
            } else {
                format!("기억을 보관함으로: {}", s("name"))
            }
        }
        "skill_save" => format!("스킬 저장: {} — {}", s("name"), s("title")),
        "task_start" => format!("작업 시작: {}", s("title")),
        "followup_create" => format!("후속 조치({}): {}", s("when"), s("task")),
        "nudge_create" => format!("마감 알림 만들기: {}({})", s("title"), s("due")),
        "nudge_done" => format!("마감 알림 끝냄: {}", s("id")),
        "goal_create" => crate::bounds::zones::create_summary(args)
            .map(|z| clip(&z, 200))
            .unwrap_or_else(|| format!("목표 만들기: {}", s("title"))),
        "goal_update" => format!("목표 고치기: {}", s("id")),
        "agenda_add" => format!("의제 더하기: {}", s("title")),
        "agenda_update" => format!("의제 고치기: {}", s("id")),
        other => other.to_owned(),
    };
    crate::mask::global().mask(&clip(&text, 300))
}

/// 고치는 도구의 대상 상태 도장(대상의 지금 모습을 줄인 것). 승인 때 다시 재어 다르면 하지 않는다. 대상이 없는 도구는 `None`.
pub fn stamp(store: &Store, tool: &str, args: &Value) -> Option<String> {
    let id = args["id"].as_str()?;
    // 내용 칸만 잰다: 데몬이 스스로 바꾸는 칸(다음 점검 때, 깨움·점검이 울린 때, 순서, 점수, 알림 단계, 고친 때)은 뺀다.
    let (row, keys): (Value, &[&str]) = match tool {
        "file_keep" => (serde_json::to_value(store.file(id).ok()?).ok()?, &[]),
        "situation_update" | "situation_resolve" => (
            serde_json::to_value(store.situation_item(id).ok()?).ok()?,
            &[
                "kind",
                "summary",
                "links",
                "status",
                "expires_at",
                "starts_at",
                "ends_at",
                "review_at",
            ],
        ),
        "note_update" => (
            serde_json::to_value(store.note(id).ok()?).ok()?,
            &["text", "color", "rev", "removed"],
        ),
        "nudge_done" => (
            serde_json::to_value(store.nudge(id).ok()?).ok()?,
            &["title", "due_at", "note", "status"],
        ),
        "goal_update" => (
            serde_json::to_value(store.goal(id).ok()?).ok()?,
            &[
                "title",
                "purpose",
                "success",
                "deadline",
                "status",
                "interests",
                "review_every_hours",
            ],
        ),
        "agenda_update" => (
            serde_json::to_value(store.agenda_item(id).ok()?).ok()?,
            &[
                "title",
                "why",
                "next_step",
                "status",
                "review_at",
                "wake",
                "links",
                "note",
            ],
        ),
        _ => return None,
    };
    if row.is_null() {
        return Some("없음".to_owned());
    }
    let row = if keys.is_empty() {
        row.to_string()
    } else {
        keys.iter()
            .map(|k| format!("{k}={}", row[*k]))
            .collect::<Vec<_>>()
            .join("\u{1f}")
    };
    // FNV-1a(실행마다 같은 값).
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in row.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    Some(format!("{h:016x}"))
}

// ---- 승인한 호출을 다시 하기 ----

/// 승인한 호출을 다시 하는 동안의 표시.
pub struct Replaying {
    pub item: Item,
    wrote: Cell<Option<i64>>,
}

impl Replaying {
    pub fn new(item: Item) -> Self {
        Self {
            item,
            wrote: Cell::new(None),
        }
    }
}

tokio::task_local! {
    /// 승인한 호출을 다시 하는 동안(데몬이 처리기를 부른다).
    pub static REPLAY: Replaying;
}

/// 승인한 호출을 다시 하는 동안 그 항목의 판정: 사용자가 승인했으니 한다(그 사이 틀이 막음으로 바뀌었으면 막는다).
pub fn replay_gate(store: &Store, item: Item) -> Option<Gate> {
    if !REPLAY.try_with(|r| r.item == item).unwrap_or(false) {
        return None;
    }
    if crate::bounds::level(store, item) == Some(Level::Block) {
        return None;
    }
    Some(Gate::Do(Level::Quiet))
}

/// 승인한 호출을 다시 하는 중인가.
pub fn replaying() -> bool {
    REPLAY.try_with(|_| ()).is_ok()
}

/// 다시 한 호출이 장부에 적었다(한 일이 있다는 표시).
pub fn note_written(id: i64) {
    let _ = REPLAY.try_with(|r| r.wrote.set(Some(id)));
}

/// 다시 한 호출이 장부에 적은 줄.
pub fn written() -> Option<i64> {
    REPLAY.try_with(|r| r.wrote.get()).ok().flatten()
}

/// 다시 한 결과: 처리기의 답과 장부 줄(없으면 하지 못한 것).
#[derive(Debug, Clone)]
pub struct Replayed {
    pub text: String,
    pub wrote: Option<i64>,
}

/// 승인한 호출을 같은 처리기로 다시 하는 길(MCP 서버가 구현한다).
pub trait Replay: Send + Sync {
    fn replay<'a>(
        &'a self,
        tool: &'a str,
        args: &'a Value,
        run: &'a str,
        grants: &'a Value,
        item: Item,
    ) -> crate::browser::BoxFut<'a, Result<Replayed, String>>;

    /// 카드를 올리기 전에 인자를 그 도구의 인자 타입으로 읽어 본다(A3-나 0-3: 꼴이 틀린 호출은 카드가 되지 않는다).
    /// 읽지 못하면 까닭.
    fn check(&self, tool: &str, args: &Value) -> Result<(), String> {
        let _ = (tool, args);
        Ok(())
    }
}

fn slot() -> &'static OnceLock<Arc<dyn Replay>> {
    static R: OnceLock<Arc<dyn Replay>> = OnceLock::new();
    &R
}

/// 데몬의 MCP 서버를 다시 하는 길로 붙인다(한 번만).
pub fn set_replayer(r: Arc<dyn Replay>) {
    let _ = slot().set(r);
}

/// 붙어 있는 다시 하는 길.
pub fn replayer() -> Option<Arc<dyn Replay>> {
    slot().get().cloned()
}
