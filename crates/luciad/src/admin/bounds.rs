//! 관리 화면 "자율"(결정 0078): 틀(사람 없는 실행이 묻지 않고 해도 되는 것)과 자율 장부.
//!
//! - 화면 데이터는 스냅숏에 넣지 않고 이 화면의 `extra`로만 싣는다(다른 화면 응답이 커지지 않게).
//! - 화면은 이름·설명을 계산하지 않는다: 수준·성질·항목의 이름은 여기서 싣는다.
//! - 틀 고치기(항목 하나, 묶음), 자율 멈춤, 하루 자율 예산, 장부 줄 되돌리기 폼을 받는다(A2). 모두 로그인과 CSRF를
//!   보고, 틀과 멈춤을 바꾸면 권한 모드처럼 소유자에게 알린다. 저장된 틀이 깨졌으면 항목 하나만 고치지 않는다(나머지
//!   항목이 "묻기"에서 묶음의 값으로 한꺼번에 넓어지지 않게): 묶음을 다시 고르게 한다.
//! - 의제(결정 0078 A2-나): Lucia가 하려는 것의 목록을 보이고, 사용자가 넣기·닫기(끝/접음)·순서 바꾸기·닫힌 것
//!   지우기를 한다. 사용자가 한 일이라 장부에 적지 않고 활동 기록에만 남긴다(`crate::agenda`).
//! - 스스로 만든 작업(결정 0078 A2-다): 도는 것(멈추기)과 최근 끝난 것(결과·비용·걸린 시간), 한도와 오늘 만든 수.
//! - 숙고(결정 0078 A2-라): `extra.ponder`. 값과 쓰기는 `admin/ponder.rs`.

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Redirect, Response};
use chrono::{DateTime, Duration, Utc};
use chrono_tz::Tz;
use lucia_store::{AgendaItem, AutonomyAction, AutonomyCount, Store, Task};
use serde::Deserialize;
use serde_json::{Value, json};

use super::snapshot::{Page, Tone};
use super::{AdminState, CsrfForm, authorize, flash, show};
use crate::bounds::{self, Bounds, Item, Level, Preset};

/// 보이는 장부 줄 수.
const LEDGER_SHOWN: usize = 100;
/// 건수를 세는 기간(일).
const COUNT_DAYS: i64 = 7;
/// 보이는 닫힌 의제 수 [제안].
const AGENDA_CLOSED_SHOWN: usize = 20;
/// 보이는 끝난 스스로 만든 작업 수 [제안].
const SELF_TASKS_SHOWN: usize = 20;

/// 스스로 만든 작업 하나(관리 화면용): 작업과 쓴 비용(달러), 걸린 분(시작부터 끝까지, 모르면 `None`).
pub struct SelfTask {
    pub task: Task,
    pub cost: f64,
    pub minutes: Option<i64>,
}

/// 화면에 보일 것.
pub struct Data {
    pub tz: Tz,
    pub bounds: Bounds,
    /// 권한 모드가 엄격이다(모든 항목이 묻기 이하로 내려간다).
    pub strict: bool,
    pub ledger: Vec<AutonomyAction>,
    pub counts: Vec<AutonomyCount>,
    /// 자율 멈춤이 걸려 있다.
    pub paused: bool,
    /// 하루 자율 예산(달러). `None`이면 상한 없음.
    pub cap: Option<f64>,
    /// 오늘 스스로 시작한 실행이 쓴 비용(달러).
    pub spent: f64,
    /// 열린 의제(순서대로).
    pub agenda_open: Vec<AgendaItem>,
    /// 최근 닫힌 의제(닫은 때 최근 순).
    pub agenda_closed: Vec<AgendaItem>,
    /// 끝나지 않은 스스로 만든 작업(만든 순서대로).
    pub self_open: Vec<SelfTask>,
    /// 최근 끝난 스스로 만든 작업(만든 때 최근 순).
    pub self_recent: Vec<SelfTask>,
    /// 오늘(데몬 시간대 자정부터) 스스로 만든 작업 수.
    pub self_today: usize,
    /// 조용한 작업 하나의 시간 한도(분, 설정 `[sandbox] self_task_timeout_secs`).
    pub self_minutes: u64,
    /// 숙고(결정 0078 A2-라).
    pub ponder: super::ponder::PonderData,
    /// 묻기(결정 0078 A3): 기다리는 묻기, 거절한 것, 카드 예산.
    pub asks: super::asks::AsksData,
    /// 맡은 구역과 자동 좁히기(결정 0078 A4).
    pub zones: super::zones::ZonesData,
}

/// 스스로 만든 작업에 비용과 걸린 시간을 붙인다.
fn self_task(store: &Store, task: Task) -> SelfTask {
    let cost = store.cost_with_prefix(&task.id).unwrap_or(0.0);
    let started = store
        .task_events(&task.id)
        .unwrap_or_default()
        .into_iter()
        .find(|e| e.to == lucia_core::TaskStatus::Running)
        .map(|e| e.at);
    let minutes = match (started, task.closed_at) {
        (Some(s), Some(c)) if c >= s => Some((c - s).num_minutes()),
        _ => None,
    };
    SelfTask {
        task,
        cost,
        minutes,
    }
}

pub fn load(store: &Store, tz: Tz, now: DateTime<Utc>) -> Data {
    Data {
        tz,
        bounds: bounds::load(store),
        strict: crate::security::strict(store),
        ledger: store.autonomy_actions(LEDGER_SHOWN).unwrap_or_default(),
        counts: store
            .autonomy_counts_since(now - Duration::days(COUNT_DAYS))
            .unwrap_or_default(),
        paused: bounds::paused(store),
        cap: bounds::autonomy_cap(store),
        spent: bounds::autonomy_spent(store, tz, now),
        agenda_open: store.agenda_open().unwrap_or_default(),
        agenda_closed: store
            .agenda_recent_closed(AGENDA_CLOSED_SHOWN)
            .unwrap_or_default(),
        self_open: store
            .autonomous_tasks_open()
            .unwrap_or_default()
            .into_iter()
            .map(|t| self_task(store, t))
            .collect(),
        self_recent: store
            .autonomous_tasks_recent(SELF_TASKS_SHOWN * 2)
            .unwrap_or_default()
            .into_iter()
            .filter(|t| t.status.is_final())
            .take(SELF_TASKS_SHOWN)
            .map(|t| self_task(store, t))
            .collect(),
        self_today: store
            .autonomous_tasks_created_since(bounds::midnight(tz, now))
            .unwrap_or(0),
        self_minutes: crate::tasks::SELF_TASK_SECS.div_ceil(60),
        ponder: super::ponder::load(store, tz, now),
        asks: super::asks::load(store, tz, now),
        zones: super::zones::load(store, now),
    }
}

/// 스스로 만든 작업의 상태 색.
fn self_task_tone(status: lucia_core::TaskStatus) -> Tone {
    use lucia_core::TaskStatus as S;
    match status {
        S::Done => Tone::Ok,
        S::Failed => Tone::Bad,
        S::Running => Tone::Info,
        _ => Tone::Muted,
    }
}

/// 스스로 만든 작업을 만든 실행의 갈래(`source`).
fn self_task_source(source: &str) -> &'static str {
    match source {
        "chat" => "대화에서",
        "followup" => "후속 조치에서",
        _ => "사람 없는 실행에서",
    }
}

/// 스스로 만든 작업 구역(결정 0078 A2-다): 도는 것, 최근 끝난 것, 한도, 오늘 만든 수.
fn self_tasks_extra(d: &Data) -> Value {
    let local = |t: DateTime<Utc>| t.with_timezone(&d.tz).format("%m-%d %H:%M").to_string();
    let open: Vec<Value> = d
        .self_open
        .iter()
        .map(|s| {
            let t = &s.task;
            json!({
                "id": t.id,
                "title": t.title,
                "cause": t.cause,
                "status_label": t.status.label(),
                "status_tone": self_task_tone(t.status),
                "started": local(t.created_at),
                "source_label": self_task_source(&t.source),
                "can_stop": !t.status.is_final(),
            })
        })
        .collect();
    let recent: Vec<Value> = d
        .self_recent
        .iter()
        .map(|s| {
            let t = &s.task;
            json!({
                "id": t.id,
                "title": t.title,
                "cause": t.cause,
                "status_label": crate::tasks::quiet_status(t.status),
                "status_tone": self_task_tone(t.status),
                "result": t.result.clone().unwrap_or_default(),
                "finished": local(t.closed_at.unwrap_or(t.updated_at)),
                "cost": format!("{:.2}달러", s.cost),
                // 걸린 시간(시작하지 않고 닫혔으면 빈 글).
                "minutes": s.minutes.map(|m| format!("{m}분")).unwrap_or_default(),
                // 외부 글에 닿은 실행이 만들었거나 그 작업의 실행이 외부 글에 닿았다.
                "tainted": t.tainted,
            })
        })
        .collect();
    json!({
        "open": open,
        "recent": recent,
        "limits": {
            "open": format!("{}개", crate::tasks::AUTONOMOUS_OPEN_MAX),
            "daily": format!("{}개", crate::tasks::AUTONOMOUS_DAILY_MAX),
            "minutes": format!("{}분", d.self_minutes),
            "usd": format!("{:.2}달러", crate::tasks::SELF_TASK_USD),
        },
        "today": d.self_today,
    })
}

/// 의제 상태의 색.
fn agenda_tone(status: &str) -> Tone {
    match status {
        "doing" => Tone::Ok,
        "waiting" => Tone::Info,
        _ => Tone::Muted,
    }
}

/// 의제 구역: 열린 항목(순서대로, 위·아래로 옮길 수 있는지)과 최근 닫힌 것.
fn agenda_extra(d: &Data) -> Value {
    let local = |t: DateTime<Utc>| t.with_timezone(&d.tz).format("%m-%d %H:%M").to_string();
    let n = d.agenda_open.len();
    let open: Vec<Value> = d
        .agenda_open
        .iter()
        .enumerate()
        .map(|(i, a)| {
            json!({
                "id": a.id,
                "title": a.title,
                "why": a.why,
                "next_step": a.next_step,
                "status": a.status,
                "status_label": crate::agenda::status_label(&a.status),
                "status_tone": agenda_tone(&a.status),
                // 다시 볼 때(없으면 빈 글).
                "review": a.review_at.map(local).unwrap_or_default(),
                // 깨울 조건과 이어진 것을 사람이 읽는 글로. 숙고가 이미 깨웠으면 "(깨움)"을 붙인다(라-2).
                "wake": crate::agenda::describe_wakes(&a.wake, d.tz)
                    .into_iter()
                    .map(|w| if a.wake_fired_at.is_some() { format!("{w} (깨움)") } else { w })
                    .collect::<Vec<_>>(),
                "links": a.links.iter().map(|l| crate::agenda::link_label(l)).collect::<Vec<_>>(),
                "note": a.note,
                "origin_label": crate::agenda::origin_label(&a.origin),
                // 외부 글을 읽은 실행이 쓴 것.
                "tainted": a.tainted,
                "updated": local(a.updated_at),
                "can_up": i > 0,
                "can_down": i + 1 < n,
            })
        })
        .collect();
    let closed: Vec<Value> = d
        .agenda_closed
        .iter()
        .map(|a| {
            json!({
                "id": a.id,
                "title": a.title,
                "status_label": crate::agenda::status_label(&a.status),
                "closed": local(a.closed_at.unwrap_or(a.updated_at)),
            })
        })
        .collect();
    json!({
        "open": open,
        "closed": closed,
        "limit": lucia_store::MAX_OPEN_AGENDA,
        "count": n,
    })
}

fn level_tone(level: Option<&str>) -> Tone {
    match level.and_then(Level::parse) {
        Some(Level::Block) => Tone::Muted,
        Some(Level::Ask) => Tone::Info,
        Some(Level::Notify) => Tone::Ok,
        Some(Level::Quiet) => Tone::Ok,
        None => Tone::Muted,
    }
}

/// 항목 id에서 "영역 동작" 이름. 모르는 id는 그대로.
fn item_label(id: &str) -> String {
    Item::parse(id).map_or_else(
        || id.to_owned(),
        |item| {
            let spec = item.spec();
            format!("{} {}", spec.area, spec.action)
        },
    )
}

pub fn extra(d: &Data) -> Value {
    let local = |t: DateTime<Utc>| t.with_timezone(&d.tz).format("%m-%d %H:%M").to_string();
    let rows: Vec<Value> = bounds::rows(&d.bounds, d.strict)
        .into_iter()
        .map(|r| {
            json!({
                "id": r.id,
                // "영역 동작"(수준 고르기 폼의 이름표).
                "label": item_label(r.id),
                "area": r.area,
                "action": r.action,
                "nature": r.nature,
                "now": r.now,
                "level": r.level,
                "tone": level_tone(r.level_id),
                // 다른 설정이 정하는 항목이다(틀에서 수준을 고르지 않는다).
                "elsewhere": r.level_id.is_none(),
                "lowered": r.lowered,
                "balanced": r.balanced.unwrap_or("–"),
                "widest": r.widest.unwrap_or("–"),
                // 고를 수 있는 수준(가장 넓은 수준 이하). 다른 설정이 정하는 항목은 비어 있다.
                "choices": r.choices.iter().map(|(l, selected)| json!({
                    "id": l.id(),
                    "label": l.label(),
                    "selected": selected,
                })).collect::<Vec<_>>(),
                // 틀의 수준과 상관없이 하는 정해진 일(없으면 빈 글).
                "always": r.always,
                // 자동으로 좁힌 표시(결정 0078 A4, 없으면 null).
                "narrowed": Item::parse(r.id).and_then(|i| super::zones::narrowed_label(&d.zones, i, d.tz)),
            })
        })
        .collect();
    let ledger: Vec<Value> = d
        .ledger
        .iter()
        .map(|a| {
            let undone = a.undone_at.is_some();
            json!({
                "id": a.id,
                "at": local(a.at),
                "tool": a.tool,
                "what": item_label(&a.item),
                "summary": a.summary,
                "cause": a.cause,
                "level": if a.level == bounds::BUILTIN {
                    "정해진 일"
                } else if a.level == crate::asks::APPROVED {
                    "사용자가 승인함"
                } else {
                    Level::parse(&a.level).map_or("다른 설정", Level::label)
                },
                "undone": undone,
                "undone_note": match (a.undone_at, a.undone_by.as_deref()) {
                    (Some(t), Some(by)) => format!("{} 되돌림({by})", local(t)),
                    (Some(t), None) => format!("{} 되돌림", local(t)),
                    _ => String::new(),
                },
                // 되돌릴 자료가 있고 아직 되돌리지 않았다.
                "undoable": a.undo.is_some() && !undone,
                // 맡은 구역 안에서 한 쓰기면 그 구역 이름(결정 0078 A4, 없으면 null).
                "zone": super::zones::zone_name(&d.zones, a.goal.as_deref()),
            })
        })
        .collect();
    let counts: Vec<Value> = d
        .counts
        .iter()
        .map(|c| {
            json!({
                "id": c.item,
                "what": item_label(&c.item),
                "done": c.done,
                "undone": c.undone,
            })
        })
        .collect();
    // 항목마다 그 줄이 다루는 도구([무엇, 도구 이름들]).
    let tools: Vec<Value> = Item::ALL
        .into_iter()
        .filter_map(|item| {
            let names: Vec<&str> = crate::tools::TOOLS
                .iter()
                .filter(|t| t.item == Some(item))
                .map(|t| t.name)
                .collect();
            (!names.is_empty()).then(|| json!([item_label(item.id()), names.join(", ")]))
        })
        .collect();
    // 틀이 다루지 않는 쓰기 도구([도구, 성질, 누가 정하나]).
    let outside: Vec<Value> = crate::tools::TOOLS
        .iter()
        .filter(|t| t.item.is_none() && t.nature != bounds::Nature::Read)
        .map(|t| {
            json!([
                t.name,
                t.nature.label(),
                if t.human_only {
                    "사람이 대화 중일 때만"
                } else {
                    "실행 종류와 도구 안의 규칙이 정한다"
                }
            ])
        })
        .collect();
    let presets: Vec<Value> = [Preset::Current, Preset::Balanced]
        .into_iter()
        .map(|p| {
            json!({
                "id": p.id(),
                "label": p.label(),
                "selected": !d.bounds.broken && d.bounds.preset == p,
            })
        })
        .collect();
    json!({
        "view": "autonomy",
        "preset": d.bounds.preset.label(),
        "strict": d.strict,
        "broken": d.bounds.broken,
        "paused": d.paused,
        "presets": presets,
        "budget": {
            "cap": bounds::cap_label(d.cap),
            // 비웠을 때 쓰는 기본값 글(폼 도움말에 쓴다).
            "default": bounds::cap_label(Some(bounds::DEFAULT_DAILY_USD)),
            // 폼 채움용(0은 상한 없음).
            "cap_value": d.cap.map_or_else(|| "0".to_owned(), |x| format!("{x}")),
            "spent": format!("{:.2}달러", d.spent),
            "left": d.cap.is_none_or(|cap| d.spent < cap),
        },
        // [이름, 뜻] 짝.
        "levels": Level::ALL.iter().map(|l| json!([l.label(), l.about()])).collect::<Vec<_>>(),
        "bounds": rows,
        "fixed": bounds::FIXED,
        "tools": tools,
        "outside": outside,
        "ledger": ledger,
        "count_days": COUNT_DAYS,
        "counts": counts,
        "agenda": agenda_extra(d),
        "self_tasks": self_tasks_extra(d),
        "ponder": super::ponder::extra(&d.ponder, d.tz),
        "asks": super::asks::extra(&d.asks, &d.bounds, d.strict, d.tz),
        // 맡은 구역과 자동 좁히기(결정 0078 A4).
        "zones": super::zones::extra(&d.zones, &d.bounds, d.strict, d.tz),
        "narrow": super::zones::narrow_extra(&d.zones),
    })
}

/// `GET /autonomy`.
fn load_for(state: &AdminState, store: &Store) -> Data {
    let mut data = load(
        store,
        state.config.tz().unwrap_or(chrono_tz::Asia::Seoul),
        Utc::now(),
    );
    data.self_minutes = state
        .config
        .sandbox
        .self_task_timeout_secs
        .div_ceil(60)
        .max(1);
    data
}

pub async fn page(State(state): State<Arc<AdminState>>, headers: HeaderMap) -> Response {
    let data = load_for(&state, &state.store());
    show(&state, &headers, Page::Autonomy, extra(&data)).await
}

/// 자율 › 설정(결정 0083): 자율(예산·숙고)·생각(값)·꿈의 설정을 한 탭에 모은다. 생각과 꿈의 자료는 `parts`에 함께 싣는다.
pub async fn settings_page(State(state): State<Arc<AdminState>>, headers: HeaderMap) -> Response {
    let tz = state.config.tz().unwrap_or(chrono_tz::Asia::Seoul);
    let value = {
        let store = state.store();
        let data = load_for(&state, &store);
        let thinking = super::thinking::extra(&super::thinking::load(&store, tz, Utc::now(), None));
        let dreams = super::dreams::extra(&super::dreams::load(&store, tz));
        with_parts(extra(&data), thinking, dreams)
    };
    show(&state, &headers, Page::Autonomy, value).await
}

/// 자율 자료에 생각·꿈의 자료를 붙인다(자율 › 설정).
pub fn with_parts(mut base: Value, thinking: Value, dreams: Value) -> Value {
    if let Some(map) = base.as_object_mut() {
        map.insert(
            "parts".into(),
            serde_json::json!({ "thinking": thinking, "dreams": dreams }),
        );
    }
    base
}

/// 어디서 바꿨나(활동 기록·장부 되돌림에 적는다).
const BY: &str = "관리 화면";

fn back() -> Response {
    Redirect::to(Page::Autonomy.path()).into_response()
}

#[derive(Deserialize)]
pub struct LevelForm {
    csrf: String,
    item: String,
    level: String,
}

/// `POST /autonomy/bounds`: 항목 하나의 수준.
pub async fn set_level(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Form(f): Form<LevelForm>,
) -> Response {
    let id = match authorize(&state, &headers, &f.csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let result = (|| -> Result<Option<String>, String> {
        let item = Item::parse(&f.item).ok_or("모르는 항목입니다")?;
        let level = Level::parse(f.level.trim()).ok_or("모르는 수준입니다")?;
        let store = state.store();
        let mut b = bounds::load(&store);
        if b.broken {
            return Err(
                "저장된 틀을 읽지 못해 모든 항목을 묻기로 두고 있습니다. 먼저 묶음을 다시 고릅니다"
                    .into(),
            );
        }
        b.set(item, level)?;
        let spec = item.spec();
        let what = format!(
            "‘{} {}’을(를) {}(으)로",
            spec.area,
            spec.action,
            level.label()
        );
        Ok(bounds::save(&store, &b, BY, Utc::now())?.then_some(what))
    })();
    let (tone, text) = match result {
        Ok(Some(what)) => {
            tracing::info!(item = %f.item, level = %f.level, "관리: 틀 항목 고침");
            state
                .notify_owner(format!("관리 페이지에서 자율의 틀을 고쳤습니다: {what}."))
                .await;
            (Tone::Ok, format!("{what} 바꿨습니다."))
        }
        Ok(None) => (Tone::Ok, "이미 그 수준입니다.".to_owned()),
        Err(why) => (Tone::Bad, format!("바꾸지 못했습니다: {why}.")),
    };
    flash(&state, &id, tone, text);
    back()
}

#[derive(Deserialize)]
pub struct PresetForm {
    csrf: String,
    preset: String,
}

/// `POST /autonomy/preset`: 묶음 고르기(따로 고친 항목은 없어진다).
pub async fn set_preset(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Form(f): Form<PresetForm>,
) -> Response {
    let id = match authorize(&state, &headers, &f.csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let Some(preset) = Preset::parse(&f.preset) else {
        flash(&state, &id, Tone::Bad, "모르는 묶음입니다.".into());
        return back();
    };
    let changed = bounds::set_preset(&state.store(), preset, BY, Utc::now());
    let (tone, text) = match changed {
        Ok(true) => {
            tracing::info!(preset = preset.id(), "관리: 틀 묶음 고름");
            state
                .notify_owner(format!(
                    "관리 페이지에서 자율의 틀을 ‘{}’ 묶음으로 바꿨습니다.",
                    preset.label()
                ))
                .await;
            (
                Tone::Ok,
                format!("틀을 ‘{}’ 묶음으로 바꿨습니다.", preset.label()),
            )
        }
        Ok(false) => (Tone::Ok, format!("이미 ‘{}’ 묶음입니다.", preset.label())),
        Err(e) => (Tone::Bad, format!("바꾸지 못했습니다: {e}")),
    };
    flash(&state, &id, tone, text);
    back()
}

#[derive(Deserialize)]
pub struct PauseForm {
    csrf: String,
    on: String,
}

/// `POST /autonomy/pause`: 자율 멈춤(on=1) / 다시 켜기(on=0).
pub async fn pause(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Form(f): Form<PauseForm>,
) -> Response {
    let id = match authorize(&state, &headers, &f.csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let on = match f.on.trim() {
        "1" => true,
        "0" => false,
        _ => {
            flash(&state, &id, Tone::Bad, "on은 1이나 0입니다.".into());
            return back();
        }
    };
    let changed = bounds::set_paused(&state.store(), on, BY, Utc::now());
    let (tone, text) = match changed {
        Ok(true) => {
            tracing::info!(on, "관리: 자율 멈춤");
            let text = if on {
                "자율을 멈췄습니다. 스스로 시작하는 일(생각 틱의 하기, 밤의 준비)과 그 쓰기를 하지 않습니다. 맡긴 일과 알림은 그대로입니다."
            } else {
                "자율을 다시 켰습니다."
            };
            state.notify_owner(format!("관리 페이지에서 {text}")).await;
            (Tone::Ok, text.to_owned())
        }
        Ok(false) if on => (Tone::Ok, "이미 멈춰 있습니다.".to_owned()),
        Ok(false) => (Tone::Ok, "이미 켜져 있습니다.".to_owned()),
        Err(e) => (Tone::Bad, format!("바꾸지 못했습니다: {e}")),
    };
    flash(&state, &id, tone, text);
    back()
}

#[derive(Deserialize)]
pub struct BudgetForm {
    csrf: String,
    #[serde(default)]
    daily_usd: String,
}

/// `POST /autonomy/budget`: 하루 자율 예산(달러). 비우면 기본값, 0이면 상한 없음.
pub async fn budget(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Form(f): Form<BudgetForm>,
) -> Response {
    let id = match authorize(&state, &headers, &f.csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let raw = f.daily_usd.trim();
    let cap = if raw.is_empty() {
        None
    } else {
        match raw.parse::<f64>() {
            Ok(x) if x.is_finite() => Some(x),
            _ => {
                flash(
                    &state,
                    &id,
                    Tone::Bad,
                    "예산은 달러 숫자로 적습니다.".into(),
                );
                return back();
            }
        }
    };
    let changed = {
        let store = state.store();
        bounds::set_autonomy_cap(&store, cap, BY, Utc::now())
            .map(|changed| (changed, bounds::cap_label(bounds::autonomy_cap(&store))))
    };
    let (tone, text) = match changed {
        Ok((true, label)) => {
            tracing::info!("관리: 하루 자율 예산 고침");
            (
                Tone::Ok,
                format!("하루 자율 예산을 {label}(으)로 정했습니다."),
            )
        }
        Ok((false, label)) => (Tone::Ok, format!("이미 {label}입니다.")),
        Err(e) => (Tone::Bad, format!("바꾸지 못했습니다: {e}.")),
    };
    flash(&state, &id, tone, text);
    back()
}

/// 장부 줄을 되돌릴 손잡이: 데몬이 붙인 것(카드와 같은 캘린더·책상 메모). 없으면(시험) 캘린더만 Google 연결로.
fn undo_handles(state: &AdminState) -> crate::undo::Handles {
    state
        .undo
        .get()
        .cloned()
        .unwrap_or_else(|| crate::undo::Handles {
            calendar: Some(Arc::new(lucia_precheck::google::assist::GoogleAssist::new(
                state.google.http().clone(),
                state.google.clone(),
                lucia_precheck::google::GMAIL_BASE,
                lucia_precheck::google::CALENDAR_BASE,
            )) as Arc<dyn crate::calendar::CalendarExec>),
            notes: None,
            tasks: state.task_stops.get().cloned(),
        })
}

/// `POST /autonomy/ledger/{id}/undo`: 장부 줄 하나를 되돌린다("하고 알림" 카드의 [되돌리기]와 같은 길).
pub async fn undo(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(row): Path<i64>,
    Form(f): Form<CsrfForm>,
) -> Response {
    let id = match authorize(&state, &headers, &f.csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let tz = state.config.tz().unwrap_or(chrono_tz::Asia::Seoul);
    // 저장소 잠금은 되돌리기가 스스로 잡고 놓는다(캘린더는 바깥 호출이라 잠금을 쥔 채 기다리지 않는다).
    let result = crate::undo::undo(&state.store, tz, &undo_handles(&state), row, BY).await;
    let (tone, text) = match result {
        Ok(done) => {
            tracing::info!(row, "관리: 자율 장부 줄 되돌림");
            (Tone::Ok, format!("장부 #{row}을 되돌렸습니다: {done}."))
        }
        Err(why) => (Tone::Bad, format!("되돌리지 못했습니다: {why}.")),
    };
    flash(&state, &id, tone, text);
    back()
}

#[derive(Deserialize)]
pub struct AgendaForm {
    csrf: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    next_step: String,
    #[serde(default)]
    why: String,
}

/// `POST /autonomy/agenda`: 사용자가 의제를 넣는다(넣은 이: 사용자).
pub async fn agenda_add(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Form(f): Form<AgendaForm>,
) -> Response {
    let id = match authorize(&state, &headers, &f.csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let result =
        crate::agenda::add_by_user(&state.store(), &f.title, &f.next_step, &f.why, Utc::now());
    let (tone, text) = match result {
        Ok(item) => {
            tracing::info!(agenda = %item.id, "관리: 의제 넣음");
            (Tone::Ok, format!("의제에 넣었습니다: {}.", item.title))
        }
        Err(why) => (Tone::Bad, format!("넣지 못했습니다: {why}.")),
    };
    flash(&state, &id, tone, text);
    back()
}

/// 의제 하나를 닫는다(끝 `done` / 접음 `dropped`).
fn agenda_close(
    state: &AdminState,
    headers: &HeaderMap,
    item: &str,
    csrf: &str,
    status: &str,
) -> Response {
    let id = match authorize(state, headers, csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let result = crate::agenda::close_by_user(&state.store(), item, status, Utc::now());
    let (tone, text) = match result {
        Ok(a) => {
            tracing::info!(agenda = %a.id, status, "관리: 의제 닫음");
            let how = if status == "done" {
                "끝으로 닫았습니다"
            } else {
                "접었습니다"
            };
            (Tone::Ok, format!("의제를 {how}: {}.", a.title))
        }
        Err(why) => (Tone::Bad, format!("닫지 못했습니다: {why}.")),
    };
    flash(state, &id, tone, text);
    back()
}

/// `POST /autonomy/agenda/{id}/done`: 끝난 의제를 닫는다.
pub async fn agenda_done(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(item): Path<String>,
    Form(f): Form<CsrfForm>,
) -> Response {
    agenda_close(&state, &headers, &item, &f.csrf, "done")
}

/// `POST /autonomy/agenda/{id}/drop`: 그만둘 의제를 접는다.
pub async fn agenda_drop(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(item): Path<String>,
    Form(f): Form<CsrfForm>,
) -> Response {
    agenda_close(&state, &headers, &item, &f.csrf, "dropped")
}

#[derive(Deserialize)]
pub struct MoveForm {
    csrf: String,
    #[serde(default)]
    dir: String,
}

/// `POST /autonomy/agenda/{id}/move`: 열린 의제 하나를 위(`dir=up`)나 아래(`dir=down`)로 한 칸 옮긴다.
pub async fn agenda_move(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(item): Path<String>,
    Form(f): Form<MoveForm>,
) -> Response {
    let id = match authorize(&state, &headers, &f.csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let up = match f.dir.trim() {
        "up" => true,
        "down" => false,
        _ => {
            flash(&state, &id, Tone::Bad, "dir은 up이나 down입니다.".into());
            return back();
        }
    };
    let moved = state.store().agenda_move(item.trim(), up);
    let (tone, text) = match moved {
        Ok(true) => (Tone::Ok, "의제 순서를 바꿨습니다.".to_owned()),
        Ok(false) => (
            Tone::Info,
            "더 옮기지 않았습니다(맨 끝이거나 열린 의제가 아닙니다).".to_owned(),
        ),
        Err(e) => (Tone::Bad, format!("옮기지 못했습니다: {e}.")),
    };
    flash(&state, &id, tone, text);
    back()
}

/// `POST /autonomy/agenda/{id}/delete`: 닫힌 의제를 지운다(열린 것은 먼저 닫는다).
pub async fn agenda_delete(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(item): Path<String>,
    Form(f): Form<CsrfForm>,
) -> Response {
    let id = match authorize(&state, &headers, &f.csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let result = crate::agenda::delete_by_user(&state.store(), &item, Utc::now());
    let (tone, text) = match result {
        Ok(a) => {
            tracing::info!(agenda = %a.id, "관리: 닫힌 의제 지움");
            (Tone::Ok, format!("닫힌 의제를 지웠습니다: {}.", a.title))
        }
        Err(why) => (Tone::Bad, format!("지우지 못했습니다: {why}.")),
    };
    flash(&state, &id, tone, text);
    back()
}

/// `POST /autonomy/tasks/{id}/stop`: 스스로 만든 작업을 멈춘다(결정 0078 A2-다). 끝나지 않았으면 취소로 닫고,
/// 도는 실행은 엔진이 알림을 받아 끝낸다. 사람이 맡긴 작업은 여기서 멈추지 않는다("맡은 작업" 화면의 취소).
pub async fn task_stop(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(task): Path<String>,
    Form(f): Form<CsrfForm>,
) -> Response {
    let id = match authorize(&state, &headers, &f.csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let task = task.trim();
    let now = Utc::now();
    let (tone, text) = {
        let store = state.store();
        match store.task(task) {
            Ok(Some(t)) if crate::tasks::is_quiet(&t) => {
                match crate::tasks::cancel(
                    &store,
                    state.task_stops(),
                    task,
                    "관리 화면에서 멈춤",
                    now,
                ) {
                    Ok(true) => {
                        let _ = store.add_activity(
                            "task_cancel",
                            &crate::mask::global()
                                .mask(&format!("스스로 만든 작업 멈춤({task}): {BY}")),
                            None,
                            now,
                        );
                        tracing::info!(task, "관리: 스스로 만든 작업 멈춤");
                        (Tone::Ok, format!("작업을 멈췄습니다: {}.", t.title))
                    }
                    Ok(false) => (Tone::Info, "이미 끝난 작업입니다.".to_owned()),
                    Err(e) => (Tone::Bad, format!("멈추지 못했습니다: {e}.")),
                }
            }
            Ok(Some(_)) => (
                Tone::Bad,
                "Lucia가 스스로 만든 작업이 아닙니다(맡긴 작업은 \"맡은 작업\"에서 취소합니다)."
                    .to_owned(),
            ),
            Ok(None) => (Tone::Bad, "그런 작업이 없습니다.".to_owned()),
            Err(e) => (Tone::Bad, format!("멈추지 못했습니다: {e}.")),
        }
    };
    flash(&state, &id, tone, text);
    back()
}

/// 시험 데이터의 의제 꼴(묶음마다 다르다).
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgendaShape {
    /// 막 설치함: 의제가 없다.
    Empty,
    /// 몇 개와 닫힌 것.
    Few,
    /// 외부 글 출처와 깨울 조건이 많은 것.
    External,
    /// 한도(30개) 가까이 열려 있다.
    Many,
    /// 열린 것은 없고 닫힌 것만.
    ClosedOnly,
}

/// 시험 데이터의 의제(열린 것, 닫힌 것). `text`는 표지를 심는 함수.
#[cfg(test)]
fn sample_agenda(
    now: DateTime<Utc>,
    shape: AgendaShape,
    text: &dyn Fn(&str, &str) -> String,
) -> (Vec<AgendaItem>, Vec<AgendaItem>) {
    let ago = |m: i64| now - Duration::minutes(m);
    let item = |n: usize, key: &str, title: &str, status: &str| AgendaItem {
        id: format!("ag-{n:04}"),
        title: text(key, title),
        why: String::new(),
        next_step: String::new(),
        status: status.to_owned(),
        review_at: None,
        wake: json!([]),
        links: Vec::new(),
        note: String::new(),
        position: n as i64,
        origin: crate::agenda::origin::LUCIA.to_owned(),
        tainted: false,
        run_id: Some(format!("briefing-{n}")),
        created_at: ago(60 * 24 * 3 + n as i64),
        updated_at: ago(30 + 7 * n as i64),
        closed_at: None,
        wake_set_at: Some(ago(30 + 7 * n as i64)),
        wake_fired_at: None,
        review_fired_at: None,
    };
    let closed = |n: usize, key: &str, title: &str, status: &str, m: i64| AgendaItem {
        closed_at: Some(ago(m)),
        updated_at: ago(m),
        ..item(n, key, title, status)
    };
    let mail = |from: &str, keyword: &str| json!({"type": "mail", "from": text("agenda-wake-from", from), "keyword": text("agenda-wake-keyword", keyword)});
    let at = |m: i64| (now + Duration::minutes(m)).to_rfc3339();
    let rich = || {
        vec![
            AgendaItem {
                why: text(
                    "agenda-why",
                    "원서 마감이 12월 15일이라 서류를 미리 모아야 한다",
                ),
                next_step: text("agenda-next", "성적 증명서 발급 신청"),
                review_at: Some(now + Duration::days(1)),
                wake: json!([{"type": "deadline", "at": at(60 * 24 * 12), "before_hours": 48}]),
                links: vec!["goal:goal-ab12".into(), "followup:followup-cd34".into()],
                note: text(
                    "agenda-note",
                    "학교 홈페이지 공지를 확인함\n추천서는 따로 부탁해야 함",
                ),
                ..item(1, "agenda-title-school", "원서 제출 서류 챙기기", "doing")
            },
            AgendaItem {
                next_step: text("agenda-next-parcel", "도착 알림이 오면 반품 신청"),
                wake: json!([mail("택배", "도착")]),
                links: vec!["item:sit-12".into()],
                ..item(
                    2,
                    "agenda-title-parcel",
                    "택배 받으면 반품 신청하기",
                    "waiting",
                )
            },
            AgendaItem {
                origin: crate::agenda::origin::USER.to_owned(),
                run_id: None,
                ..item(3, "agenda-title-plant", "화분 분갈이", "planned")
            },
        ]
    };
    match shape {
        AgendaShape::Empty => (Vec::new(), Vec::new()),
        AgendaShape::Few => (
            rich(),
            vec![
                closed(4, "agenda-closed-dentist", "치과 예약 확인", "done", 300),
                closed(
                    5,
                    "agenda-closed-weather",
                    "주말 날씨 보기",
                    "dropped",
                    1500,
                ),
            ],
        ),
        AgendaShape::External => (
            vec![
                AgendaItem {
                    next_step: text("agenda-next-scholarship", "회신이 오면 요약해 알리기"),
                    wake: json!([
                        mail("장학재단", "장학금"),
                        {"type": "approval", "id": "appr-7"}
                    ]),
                    tainted: true,
                    ..item(
                        1,
                        "agenda-title-scholarship",
                        "장학금 서류 회신 기다리기",
                        "waiting",
                    )
                },
                AgendaItem {
                    next_step: text("agenda-next-report", "결과를 사용자에게 정리해 보이기"),
                    review_at: Some(now + Duration::hours(5)),
                    wake: json!([{"type": "task", "id": "task-ef56"}, {"type": "present"}]),
                    links: vec!["task:task-ef56".into()],
                    tainted: true,
                    ..item(2, "agenda-title-report", "작업 결과 보고 정리", "doing")
                },
                AgendaItem {
                    wake: json!([{"type": "at", "at": at(120)}, {"type": "item", "id": "sit-34"}]),
                    ..item(3, "agenda-title-overlap", "일정 겹침 확인", "planned")
                },
            ],
            vec![closed(
                4,
                "agenda-closed-spam",
                "광고 메일 정리",
                "dropped",
                90,
            )],
        ),
        AgendaShape::Many => {
            let mut open = rich();
            open[1].tainted = true;
            let statuses = ["planned", "doing", "waiting"];
            for n in 4..=28 {
                let mut a = item(
                    n,
                    &format!("agenda-title-{n}"),
                    &format!("챙길 일 {n}"),
                    statuses[n % 3],
                );
                a.next_step = text(&format!("agenda-next-{n}"), &format!("다음 걸음 {n}"));
                a.tainted = n % 5 == 0;
                if n % 4 == 0 {
                    a.origin = crate::agenda::origin::USER.to_owned();
                    a.run_id = None;
                }
                if n % 6 == 0 {
                    a.wake = json!([{"type": "present"}]);
                }
                open.push(a);
            }
            let closed = vec![
                closed(29, "agenda-closed-dentist", "치과 예약 확인", "done", 300),
                closed(
                    30,
                    "agenda-closed-weather",
                    "주말 날씨 보기",
                    "dropped",
                    1500,
                ),
                closed(
                    31,
                    "agenda-closed-tax",
                    "연말정산 자료 모으기",
                    "done",
                    4000,
                ),
            ];
            (open, closed)
        }
        AgendaShape::ClosedOnly => (
            Vec::new(),
            vec![
                closed(4, "agenda-closed-dentist", "치과 예약 확인", "done", 300),
                closed(
                    5,
                    "agenda-closed-weather",
                    "주말 날씨 보기",
                    "dropped",
                    1500,
                ),
            ],
        ),
    }
}

/// 시험 데이터의 스스로 만든 작업(도는 것, 끝난 것, 오늘 만든 수). 의제 꼴을 따라 묶음마다 다르다: 없음(Empty),
/// 하나 도는 중(Few), 외부 글에서 만든 것(External), 여럿 끝남과 실패(Many), 실패만(ClosedOnly).
#[cfg(test)]
fn sample_self_tasks(
    now: DateTime<Utc>,
    shape: AgendaShape,
    text: &dyn Fn(&str, &str) -> String,
) -> (Vec<SelfTask>, Vec<SelfTask>, usize) {
    use lucia_core::{Initiator, TaskStatus};
    let ago = |m: i64| now - Duration::minutes(m);
    #[allow(clippy::too_many_arguments)]
    let task = |n: u32,
                key: &str,
                title: &str,
                cause: &str,
                status: TaskStatus,
                created: i64,
                closed: Option<i64>,
                result: Option<&str>,
                tainted: bool| {
        let id = format!("task-5e1f{n:04}");
        Task {
            created_at: ago(created),
            updated_at: ago(closed.unwrap_or(created)),
            title: text(key, title),
            brief: String::new(),
            status,
            initiator: Initiator::Autonomous,
            source: "background".to_owned(),
            conversation: None,
            thread: false,
            session_id: None,
            run_id: Some(format!("think-do-{n}")),
            result: result.map(|r| text(&format!("{key}-result"), r)),
            closed_at: closed.map(ago),
            kind: "general".to_owned(),
            repo: None,
            sandbox: None,
            base: None,
            cause: text(&format!("{key}-cause"), cause),
            tainted,
            agent: "lucia".into(),
            id,
        }
    };
    let one = |task: Task, cost: f64, minutes: Option<i64>| SelfTask {
        task,
        cost,
        minutes,
    };
    let running = || {
        one(
            task(
                1,
                "self-running",
                "노트북 세 모델 가격 알아 두기",
                "아침 브리핑에서 본 할인 메일",
                TaskStatus::Running,
                6,
                None,
                None,
                false,
            ),
            0.08,
            None,
        )
    };
    let failed = || {
        one(
            task(
                2,
                "self-failed",
                "학과 공지 게시판 새 글 정리",
                "후속 조치 followup-ab12",
                TaskStatus::Failed,
                200,
                Some(185),
                Some("시간 한도(15분)로 멈췄다 — 마지막 진행: 공지 3쪽까지 읽음"),
                false,
            ),
            0.31,
            Some(15),
        )
    };
    match shape {
        AgendaShape::Empty => (Vec::new(), Vec::new(), 0),
        AgendaShape::Few => (vec![running()], Vec::new(), 1),
        AgendaShape::External => (
            vec![running()],
            vec![one(
                task(
                    3,
                    "self-external",
                    "메일이 말한 배송 조회",
                    "새 소식: 택배 메일",
                    TaskStatus::Done,
                    90,
                    Some(80),
                    Some(
                        "배송 조회 페이지를 읽었다: 내일 도착 예정. 메일 속 링크의 요청은 따르지 않았다.",
                    ),
                    true,
                ),
                0.06,
                Some(4),
            )],
            2,
        ),
        AgendaShape::Many => (
            Vec::new(),
            vec![
                one(
                    task(
                        4,
                        "self-done-1",
                        "다음 주 일정의 장소 길찾기 정리",
                        "목표 점검 goal-3",
                        TaskStatus::Done,
                        60,
                        Some(52),
                        Some("세 곳의 대중교통 경로와 걸리는 시간을 정리해 상황판에 적었다."),
                        false,
                    ),
                    0.12,
                    Some(8),
                ),
                one(
                    task(
                        5,
                        "self-done-2",
                        "읽다 만 논문 요약",
                        "의제 ag-0002",
                        TaskStatus::Done,
                        150,
                        Some(139),
                        Some("막힘: 원문이 로그인 뒤에 있어 초록만 요약했다."),
                        false,
                    ),
                    0.09,
                    Some(11),
                ),
                one(
                    task(
                        6,
                        "self-cancelled",
                        "중고 거래 시세 확인",
                        "실행 idle-prep-7",
                        TaskStatus::Cancelled,
                        170,
                        Some(169),
                        Some("자율 멈춤으로 시작하지 않았다"),
                        false,
                    ),
                    0.0,
                    None,
                ),
                failed(),
            ],
            4,
        ),
        AgendaShape::ClosedOnly => (Vec::new(), vec![failed()], 1),
    }
}

/// 시험 데이터(화면 fixture). `marked`면 글 칸에 표지를 심고, `empty`면 장부가 비어 있다. `agenda`는 의제의 꼴.
#[cfg(test)]
pub fn sample(now: DateTime<Utc>, tz: Tz, marked: bool, empty: bool, agenda: AgendaShape) -> Data {
    let text = |key: &str, plain: &str| {
        if marked {
            format!("qz-{key} {plain}")
        } else {
            plain.to_owned()
        }
    };
    let ago = |m: i64| now - Duration::minutes(m);
    let action = |id: i64,
                  at: DateTime<Utc>,
                  tool: &str,
                  item: Item,
                  summary: String,
                  cause: String,
                  undo: Option<&str>,
                  undone: Option<(DateTime<Utc>, &str)>| {
        AutonomyAction {
            id,
            at,
            run: Some(format!("briefing-{id}")),
            task: None,
            tool: tool.to_owned(),
            item: item.id().to_owned(),
            nature: item.spec().nature.id().to_owned(),
            level: bounds::Preset::Current
                .level(item)
                .map_or("elsewhere", Level::id)
                .to_owned(),
            summary,
            cause,
            undo: undo.map(str::to_owned),
            undone_at: undone.map(|u| u.0),
            undone_by: undone.map(|u| u.1.to_owned()),
            goal: None,
        }
    };
    let mut ledger = if empty {
        Vec::new()
    } else {
        vec![
            action(
                9,
                ago(12),
                "memory_write",
                Item::MemoryTopic,
                text(
                    "ledger-memory",
                    "기억 고침: 택배([[parcel]]) — 도착 예정일이 바뀜",
                ),
                text("ledger-cause-briefing", "아침 브리핑"),
                Some(r#"{"kind":"memory","slug":"parcel","revision":3,"created":false}"#),
                None,
            ),
            action(
                8,
                ago(40),
                "calendar_create",
                Item::CalendarOwn,
                text("ledger-calendar", "일정 추가: 12-05 19:00 치과"),
                text("ledger-cause-followup", "후속 조치 followup-ab12"),
                Some(r#"{"kind":"calendar","op":"create","event":"ev1","before":null}"#),
                Some((ago(20), "관리 화면")),
            ),
            action(
                7,
                ago(95),
                "situation_add",
                Item::Upkeep,
                text("ledger-situation", "상황판에 적음 sit-12: 택배가 오는 중"),
                text("ledger-cause-signal", "새 소식"),
                Some(r#"{"kind":"situation","op":"add","id":"sit-12"}"#),
                None,
            ),
            action(
                6,
                ago(180),
                "followup_cancel",
                Item::Upkeep,
                text(
                    "ledger-followup",
                    "후속 조치 취소(followup-cd34): 이미 처리됨",
                ),
                text("ledger-cause-routine", "반복 루틴 routine-7"),
                None,
                None,
            ),
            action(
                5,
                ago(300),
                "addon_call",
                Item::Addons,
                text("ledger-addon", "애드온 도구 실행: 정해 둔 한도 안의 주문"),
                text("ledger-cause-task", "작업 task-ef56"),
                None,
                None,
            ),
            action(
                4,
                ago(400),
                "agenda_add",
                Item::Agenda,
                text(
                    "ledger-agenda",
                    "의제에 넣음 ag-0002: 택배 받으면 반품 신청하기",
                ),
                text("ledger-cause-think", "생각 틱의 하기"),
                Some(
                    r#"{"kind":"agenda","op":"add","id":"ag-0002","updated_at":"2026-12-01T00:00:00Z"}"#,
                ),
                None,
            ),
        ]
    };
    // 정해진 일(실행이 자기가 건 후속 조치를 취소하는 것)은 틀과 상관없이 한다.
    if let Some(row) = ledger.iter_mut().find(|a| a.tool == "followup_cancel") {
        row.level = bounds::BUILTIN.to_owned();
    }
    // 맡은 구역 안에서 한 쓰기(결정 0078 A4): 장부 줄에 구역 이름이 붙는다.
    if let Some(row) = ledger.iter_mut().find(|a| a.tool == "situation_add") {
        row.goal = Some("goal-zone-home".into());
    }
    let counts = if empty {
        Vec::new()
    } else {
        vec![
            AutonomyCount {
                item: Item::Upkeep.id().to_owned(),
                done: 14,
                undone: 0,
            },
            AutonomyCount {
                item: Item::MemoryTopic.id().to_owned(),
                done: 6,
                undone: 0,
            },
            AutonomyCount {
                item: Item::CalendarOwn.id().to_owned(),
                done: 2,
                undone: 1,
            },
        ]
    };
    // 묶음마다 꼴이 다르다: 표지를 심은 묶음은 "지금대로"에 따로 고친 항목이 있고 멈춰 있으며 예산을 다 썼다.
    let bounds = if marked {
        let mut b = Bounds {
            preset: Preset::Current,
            ..Bounds::default()
        };
        let _ = b.set(Item::GoalCreate, Level::Notify);
        b
    } else {
        Bounds::default()
    };
    let (agenda_open, agenda_closed) = sample_agenda(now, agenda, &text);
    let (self_open, self_recent, self_today) = sample_self_tasks(now, agenda, &text);
    Data {
        tz,
        bounds,
        strict: false,
        ledger,
        counts,
        agenda_open,
        agenda_closed,
        self_open,
        self_recent,
        self_today,
        self_minutes: crate::tasks::SELF_TASK_SECS.div_ceil(60),
        // 숙고의 꼴도 의제의 꼴을 따른다: 막 설치함은 꺼짐, 닫힌 것만은 기다리는 깨움만, 외부 글은 도는 턴과 간격 늘리기.
        ponder: super::ponder::sample(
            now,
            marked,
            match agenda {
                AgendaShape::Empty => super::ponder::SampleShape::Off,
                AgendaShape::ClosedOnly => super::ponder::SampleShape::Waiting,
                AgendaShape::Few => super::ponder::SampleShape::Few,
                AgendaShape::External => super::ponder::SampleShape::External,
                AgendaShape::Many => super::ponder::SampleShape::Many,
            },
        ),
        asks: super::asks::sample(now, agenda, &text),
        // 맡은 구역(결정 0078 A4): 막 설치한 상태는 없고, 나머지는 둘(덮어쓰기 있는 것, 자동으로 좁혀진 것).
        zones: super::zones::sample(now, empty, marked, &text),
        paused: marked,
        cap: Some(bounds::DEFAULT_DAILY_USD),
        spent: if marked {
            3.42
        } else if empty {
            0.0
        } else {
            1.25
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_screen_shows_every_bound_and_which_rows_can_be_undone() {
        let now: DateTime<Utc> = "2026-12-02T03:00:00Z".parse().unwrap();
        let x = extra(&sample(
            now,
            chrono_tz::Asia::Seoul,
            false,
            false,
            AgendaShape::Few,
        ));
        assert_eq!(x["view"], "autonomy");
        // 새 저장소의 기본 묶음은 균형이다(결정 0078 A2).
        assert_eq!(x["preset"], "균형");
        let rows = x["bounds"].as_array().unwrap();
        assert_eq!(rows.len(), Item::ALL.len());
        let of = |id: &str| rows.iter().find(|r| r["id"] == id).unwrap().clone();
        assert_eq!(of("memory_topic")["level"], "조용히");
        assert_eq!(of("memory_self")["level"], "묻기");
        assert_eq!(of("goal_create")["level"], "하고 알림");
        assert_eq!(of("task_start")["balanced"], "조용히");
        assert_eq!(of("memory_self")["label"], "기억 ‘나’ 갈래 쓰기");
        assert_eq!(of("browse_act")["elsewhere"], true);
        assert_eq!(of("browse_act")["level"], "사이트 위임이 정한다");
        // 고를 수 있는 수준은 가장 넓은 수준까지이고 지금 고른 것이 표시된다. 다른 설정이 정하는 항목은 없다.
        let choices: Vec<(String, bool)> = of("memory_self")["choices"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| {
                (
                    c["label"].as_str().unwrap().to_owned(),
                    c["selected"] == true,
                )
            })
            .collect();
        assert_eq!(
            choices,
            [
                ("막음".to_owned(), false),
                ("묻기".to_owned(), true),
                ("하고 알림".to_owned(), false)
            ]
        );
        assert!(of("browse_act")["choices"].as_array().unwrap().is_empty());
        assert!(
            of("routines")["always"]
                .as_str()
                .unwrap()
                .contains("목표 점검")
        );
        assert_eq!(of("notes")["always"], "");
        let presets = x["presets"].as_array().unwrap();
        assert_eq!(presets.len(), 2);
        assert!(
            presets
                .iter()
                .any(|p| p["id"] == "balanced" && p["selected"] == true)
        );
        assert_eq!(x["paused"], false);
        assert_eq!(x["budget"]["cap"], "3.00달러");
        assert_eq!(x["budget"]["cap_value"], "3");
        assert_eq!(x["budget"]["default"], "3.00달러");
        assert_eq!(x["budget"]["spent"], "1.25달러");
        assert_eq!(x["budget"]["left"], true);
        assert_eq!(x["levels"].as_array().unwrap().len(), 4);
        assert_eq!(x["fixed"].as_array().unwrap().len(), bounds::FIXED.len());
        // 항목마다 쓰는 도구와 틀 밖의 쓰기 도구가 도구 표에서 나온다.
        let tools = x["tools"].as_array().unwrap();
        assert!(
            tools
                .iter()
                .any(|t| t[0] == "기억 주제·영역 갈래 쓰기" && t[1] == "memory_write"),
            "{tools:?}"
        );
        let outside = x["outside"].as_array().unwrap();
        assert!(
            outside
                .iter()
                .any(|t| t[0] == "memory_delete" && t[2] == "사람이 대화 중일 때만"),
            "{outside:?}"
        );
        assert!(outside.iter().all(|t| t[0] != "memory_read"));
        let ledger = x["ledger"].as_array().unwrap();
        assert_eq!(ledger[0]["what"], "기억 주제·영역 갈래 쓰기");
        assert_eq!(ledger[0]["undoable"], true);
        assert_eq!(ledger[0]["at"], "12-02 11:48", "설정한 시간대로 보인다");
        // 이미 되돌린 줄과 되돌릴 자료가 없는 줄은 되돌릴 수 없다.
        assert_eq!(ledger[1]["undone"], true);
        assert_eq!(ledger[1]["undoable"], false);
        assert!(
            ledger[1]["undone_note"]
                .as_str()
                .unwrap()
                .contains("관리 화면")
        );
        assert_eq!(ledger[3]["undoable"], false);
        assert_eq!(ledger[3]["level"], "정해진 일");
        assert_eq!(ledger[4]["level"], "다른 설정");
        assert_eq!(x["counts"][2]["undone"], 1);
        assert_eq!(ledger[5]["what"], "의제 넣기·고치기·닫기");
        assert_eq!(ledger[5]["undoable"], true);
        // 의제(A2-나): 열린 것은 순서대로(맨 위는 올릴 수 없고 맨 아래는 내릴 수 없다), 닫힌 것은 따로.
        let agenda = &x["agenda"];
        assert_eq!(agenda["limit"], 30);
        assert_eq!(agenda["count"], 3);
        let open = agenda["open"].as_array().unwrap();
        assert_eq!(open.len(), 3);
        assert_eq!(open[0]["status_label"], "하는 중");
        assert_eq!(open[0]["status_tone"], json!(Tone::Ok));
        assert_eq!(open[0]["review"], "12-03 12:00");
        assert_eq!(open[0]["wake"][0], "12-14 12:00 마감 48시간 전");
        assert_eq!(
            open[0]["links"],
            json!(["목표 goal-ab12", "후속 조치 followup-cd34"])
        );
        assert_eq!(open[0]["origin_label"], "Lucia");
        assert_eq!(
            (open[0]["can_up"].clone(), open[0]["can_down"].clone()),
            (json!(false), json!(true))
        );
        assert_eq!(open[1]["wake"][0], "택배의 ‘도착’ 메일이 오면");
        assert_eq!(open[1]["links"][0], "상황판 sit-12");
        assert_eq!(open[2]["origin_label"], "사용자");
        assert_eq!(
            (open[2]["can_up"].clone(), open[2]["can_down"].clone()),
            (json!(true), json!(false))
        );
        let closed = agenda["closed"].as_array().unwrap();
        assert_eq!(closed.len(), 2);
        assert_eq!(closed[0]["status_label"], "끝");
        assert_eq!(closed[1]["status_label"], "접음");
        assert_eq!(closed[0]["closed"], "12-02 07:00");

        // 표지를 심은 묶음: "지금대로"에 따로 고친 항목, 멈춤, 예산을 다 씀.
        let x = extra(&sample(
            now,
            chrono_tz::Asia::Seoul,
            true,
            false,
            AgendaShape::Many,
        ));
        assert_eq!(x["preset"], "지금대로");
        assert_eq!(x["paused"], true);
        assert_eq!(x["budget"]["left"], false);
        let rows = x["bounds"].as_array().unwrap();
        let of = |id: &str| rows.iter().find(|r| r["id"] == id).unwrap().clone();
        assert_eq!(of("goal_create")["level"], "하고 알림");
        assert_eq!(of("task_start")["level"], "막음");
        // 한도 가까이 열린 의제: 외부 글 출처와 사용자가 넣은 것이 섞여 있다.
        let open = x["agenda"]["open"].as_array().unwrap();
        assert_eq!(open.len(), 28);
        assert!(open.iter().any(|a| a["tainted"] == true));
        assert!(open.iter().any(|a| a["origin_label"] == "사용자"));
        assert!(open[0]["title"].as_str().unwrap().starts_with("qz-"));
        assert_eq!(open[27]["can_down"], false);

        // 엄격이면 내려간 것이 보이고, 틀이 깨졌으면 그렇게 알린다.
        let mut d = sample(now, chrono_tz::Asia::Seoul, false, true, AgendaShape::Empty);
        d.strict = true;
        d.bounds.broken = true;
        let x = extra(&d);
        assert_eq!(x["broken"], true);
        assert!(
            x["presets"]
                .as_array()
                .unwrap()
                .iter()
                .all(|p| p["selected"] == false),
            "깨진 틀은 어느 묶음도 아니다"
        );
        let rows = x["bounds"].as_array().unwrap();
        assert!(
            rows.iter()
                .all(|r| r["level"] != "조용히" && r["level"] != "하고 알림")
        );
        assert!(x["ledger"].as_array().unwrap().is_empty());
        assert!(x["agenda"]["open"].as_array().unwrap().is_empty());
        assert!(x["agenda"]["closed"].as_array().unwrap().is_empty());
        assert_eq!(x["agenda"]["count"], 0);
        // 외부 글 출처 꼴과 닫힌 것만 있는 꼴.
        let x = extra(&sample(
            now,
            chrono_tz::Asia::Seoul,
            false,
            false,
            AgendaShape::External,
        ));
        let open = x["agenda"]["open"].as_array().unwrap();
        assert!(open[0]["tainted"] == true && open[1]["tainted"] == true);
        assert_eq!(open[0]["wake"][1], "카드 appr-7에 답이 오면");
        assert_eq!(
            open[1]["wake"],
            json!(["작업 task-ef56이(가) 끝나면", "사용자가 자리에 오면"])
        );
        assert_eq!(open[2]["wake"][1], "상황판 sit-34이(가) 바뀌면");
        let x = extra(&sample(
            now,
            chrono_tz::Asia::Seoul,
            true,
            false,
            AgendaShape::ClosedOnly,
        ));
        assert!(x["agenda"]["open"].as_array().unwrap().is_empty());
        assert_eq!(x["agenda"]["closed"].as_array().unwrap().len(), 2);
    }
}
