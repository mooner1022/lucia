//! 관리 화면 "에이전트"(결정 0077 단계 2): 목록, 만들기, 세부(구역별 고치기·캐릭터·그림·점검·인사), 캐릭터 개정.
//!
//! 네 화면 모두 `Page::Agents`이고 `extra.view`로 가른다. 자료 꼴은 `web/admin/docs/derived.md` 18장. 고치는 일은
//! `crate::agents::registry`가 하고, 여기서는 폼을 읽고 안내를 남긴다. `lucia`는 이 화면에서 고치지 않는다.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use chrono::{DateTime, Utc};
use lucia_runner::HarnessKind;
use lucia_store::{AgentIntro, AgentRow, CharacterRevision, MAIN_AGENT, Store};
use serde_json::{Value, json};

use super::snapshot::{Page, Tone};
use super::{AdminState, Form, authorize, flash, logged_in, show};
use crate::agents::check::{self as agent_check, CheckRecord};
use crate::agents::registry::{self, AgentRecord};
use crate::agents::sandbox;
use crate::agents::{AGENT_GRADES, AGENT_TOOLS, AgentStatus, DataBoundary, Isolation, Rank};

/// 에이전트 하나의 화면 자료(저장소에서 모은 것).
#[derive(Debug, Clone)]
pub struct Entry {
    pub row: AgentRow,
    pub spend_today_usd: f64,
    pub record: AgentRecord,
    pub check: CheckRecord,
}

/// 저장소에서 에이전트 하나의 화면 자료를 모은다.
pub fn entry(store: &Store, row: AgentRow, since: DateTime<Utc>) -> Entry {
    Entry {
        spend_today_usd: store.agent_spend_since(&row.id, since).unwrap_or(0.0),
        record: registry::record(store, &row.id),
        check: agent_check::stored(store, &row.id),
        row,
    }
}

// ---------- 글 ----------

fn rank_about(rank: Rank) -> &'static str {
    match rank {
        Rank::Main => "사용자와 말하는 주 에이전트입니다.",
        Rank::Superior => {
            "Lucia보다 큰 모델·깊은 판단을 맡깁니다. Lucia는 이 에이전트의 판단을 받아들일지 스스로 정합니다."
        }
        Rank::Subordinate => "Lucia가 맡기는 작고 분명한 일을 합니다.",
    }
}

fn isolation_about(isolation: Isolation) -> &'static str {
    match isolation {
        Isolation::Shared => {
            "데몬 도구만 쓰는 에이전트입니다. 같은 하네스끼리 상주 샌드박스를 나눠 쓰고, 쉘·파일 도구는 주지 않습니다."
        }
        Isolation::Own => {
            "쉘·파일을 쓰는 에이전트입니다. 자기 VM(lucia-agent-<id>)을 만들어 그 안에서만 일합니다. 만든 뒤 바꿀 수 없습니다."
        }
    }
}

fn boundary_about(boundary: DataBoundary, provider: &str) -> String {
    match boundary {
        DataBoundary::Allow => format!(
            "비공개 자료(기억·메일·일정)를 이 에이전트에게 줍니다. 자료는 {provider}의 모델로 갑니다."
        ),
        DataBoundary::Block => {
            "비공개 자료를 주지 않습니다. Lucia가 맡기는 글에도 넣지 않습니다.".into()
        }
        DataBoundary::Ask => "비공개 자료가 들어간 일을 맡길 때마다 카드로 묻습니다.".into(),
    }
}

fn grade_about(grade: crate::tools::Grade) -> &'static str {
    use crate::tools::Grade;
    match grade {
        Grade::Read => "켠 도구 가운데 읽기만 씁니다.",
        Grade::LocalWrite => {
            "되돌릴 수 있는 자기 쪽 쓰기(기억 메모, 파일)까지 씁니다. 바깥으로 나가는 쓰기는 주지 않습니다."
        }
        _ => "",
    }
}

fn status_tone(status: &str) -> &'static str {
    match AgentStatus::parse(status) {
        Some(AgentStatus::On) => "ok",
        Some(AgentStatus::Attention) => "warn",
        _ => "muted",
    }
}

fn status_label(status: &str) -> String {
    AgentStatus::parse(status).map_or_else(|| status.to_owned(), |s| s.label().to_owned())
}

fn model_label(model: Option<&str>) -> String {
    use lucia_runner::harness::antigravity::MODELS;
    match model.filter(|m| !m.is_empty()) {
        None => "기본".into(),
        Some(m) => crate::models::CHOICES
            .iter()
            .find(|c| c.key == m)
            .map(|c| c.label.to_owned())
            // Antigravity CLI의 slug는 표시 이름으로(`gemini-4-neon-high` → "Gemini 4 Neon (High)").
            .or_else(|| {
                MODELS
                    .iter()
                    .find(|(slug, _)| *slug == m)
                    .map(|(_, label)| (*label).to_owned())
            })
            .unwrap_or_else(|| m.to_owned()),
    }
}

/// 하네스의 모델 선택지(맨 앞은 "기본").
fn harness_models(h: HarnessKind) -> Vec<Value> {
    match h {
        // Lucia의 모델 목록과 같다(`agents::validate_model`).
        HarnessKind::ClaudeCode => {
            let mut models = vec![json!({
                "value": "", "label": "기본", "about": "하네스의 기본 모델을 씁니다."
            })];
            models.extend(
                crate::models::CHOICES
                    .iter()
                    .map(|c| json!({ "value": c.key, "label": c.label, "about": c.about })),
            );
            models
        }
        // 계정의 `agy models` 목록(노력 수준이 slug에 들어 있다). 계정에 실제로 있는지는 점검이 본다.
        HarnessKind::Antigravity => {
            let mut models = vec![json!({
                "value": "", "label": "기본",
                "about": "Antigravity CLI가 정한 기본 모델을 씁니다. 어느 모델인지 실행 기록에 나오지 않아 비용은 중간 단가로 어림합니다.",
            })];
            models.extend(
                lucia_runner::harness::antigravity::MODELS
                    .iter()
                    .map(|(slug, label)| json!({ "value": slug, "label": label, "about": "" })),
            );
            models
        }
    }
}

/// 하네스마다 다른 안내: (자기 샌드박스를 고를 수 있나, 그 까닭, 내장 도구, 비용).
fn harness_notes(h: HarnessKind) -> (bool, &'static str, &'static str, &'static str) {
    match h {
        HarnessKind::ClaudeCode => (true, "", "", ""),
        HarnessKind::Antigravity => (
            registry::own_isolation(h),
            "Antigravity CLI는 로그인 토큰이 VM마다 따로 있어 지금은 나눠 쓰는 샌드박스만 됩니다.",
            "쉘·파일 쓰기·파일 읽기·웹 읽기는 늘 막습니다. Antigravity의 내장 웹 검색(search_web)과 그림 만들기는 끌 수 없습니다(그 요청은 Google로 갑니다).",
            "구독이라 청구는 없지만, 예산은 토큰 수로 어림한 금액으로 셉니다.",
        ),
    }
}

fn harness_label(harness: &str) -> String {
    HarnessKind::parse(harness).map_or_else(|| harness.to_owned(), |h| h.label().to_owned())
}

/// 그림 주소(없으면 `None`: 화면이 기본 모습을 그린다).
pub fn avatar_url(row: &AgentRow) -> Option<String> {
    registry::stored_avatar(row).map(|a| format!("/agents/{}/avatar/{}", row.id, a.id))
}

fn opt_text(text: &str) -> Option<&str> {
    (!text.is_empty()).then_some(text)
}

// ---------- 선택지 ----------

/// 만들기·세부 화면의 선택지.
pub fn options() -> Value {
    let harnesses: Vec<Value> = HarnessKind::ALL
        .iter()
        .map(|&h| {
            let provider = h.provider();
            let models = harness_models(h);
            let (own_isolation, isolation_note, builtin_note, cost_note) = harness_notes(h);
            let mut efforts = vec![json!({ "value": "", "label": "기본" })];
            efforts.extend(h.efforts().iter().map(|e| json!({ "value": e, "label": e })));
            json!({
                "value": h.id(),
                "label": h.label(),
                "provider": provider.id(),
                "provider_label": provider.label(),
                "same_provider": registry::same_provider(h),
                "models": models,
                "efforts": efforts,
                "data_boundaries": registry::boundaries_for(h)
                    .iter()
                    .map(|b| json!({
                        "value": b.id(),
                        "label": b.label(),
                        "about": boundary_about(*b, provider.label()),
                    }))
                    .collect::<Vec<_>>(),
                "tools_note": format!("켠 도구가 읽은 자료는 {}의 모델로 갑니다.", provider.label()),
                "own_isolation": own_isolation,
                "isolation_note": isolation_note,
                "builtin_note": builtin_note,
                "cost_note": cost_note,
            })
        })
        .collect();
    use registry::limits::*;
    json!({
        "ranks": ([Rank::Subordinate, Rank::Superior]
            .iter()
            .map(|r| json!({ "value": r.id(), "label": r.label(), "about": rank_about(*r) }))
            .collect::<Vec<_>>()),
        "harnesses": harnesses,
        "isolations": ([Isolation::Shared, Isolation::Own]
            .iter()
            .map(|i| json!({ "value": i.id(), "label": i.label(), "about": isolation_about(*i) }))
            .collect::<Vec<_>>()),
        "tools": AGENT_TOOLS
            .iter()
            .map(|t| json!({ "value": t.id, "label": t.label, "about": t.about }))
            .collect::<Vec<_>>(),
        "tools_always": "보고와 작업 진행은 늘 열려 있습니다.",
        "grades": AGENT_GRADES
            .iter()
            .map(|g| json!({
                "value": g.as_str(),
                "label": registry::grade_label(*g),
                "about": grade_about(*g),
            }))
            .collect::<Vec<_>>(),
        "memory_mib": {
            "default": sandbox::MEMORY_DEFAULT_MIB,
            "min": sandbox::MEMORY_MIN_MIB,
            "max": sandbox::MEMORY_MAX_MIB,
        },
        "limits": {
            "room_budget_usd": { "default": ROOM_BUDGET_DEFAULT, "min": ROOM_BUDGET_MIN, "max": ROOM_BUDGET_MAX },
            "run_timeout_secs": { "default": RUN_TIMEOUT_DEFAULT, "min": RUN_TIMEOUT_MIN, "max": RUN_TIMEOUT_MAX },
            "daily_budget_usd": { "default": Value::Null, "min": DAILY_BUDGET_MIN, "max": DAILY_BUDGET_MAX },
        },
        "id_rule": format!(
            "영어 소문자·숫자·붙임표 {}~{}자. 만든 뒤 바꿀 수 없습니다.",
            crate::agents::ID_MIN,
            crate::agents::ID_MAX
        ),
        "name_rule": "1~24자. 다른 에이전트·Lucia와 겹치지 않게.",
    })
}

// ---------- 목록 ----------

/// 목록의 맨 앞 Lucia 카드(고치기 없음, 길만).
pub fn lucia_card(name: &str, avatar: Option<&crate::profile::Avatar>, model_label: &str) -> Value {
    json!({
        "name": name,
        "avatar_url": avatar.map(|a| format!("/profile/avatar/file/{}", a.id)),
        "rank_label": Rank::Main.label(),
        "one_line": "사용자와 말하는 주 에이전트입니다. 캐릭터와 이름·그림은 아래 화면에서 고칩니다.",
        "model_label": model_label,
        "links": [
            { "label": "캐릭터", "href": Page::Character.path() },
            { "label": "이름·그림(초기 설정)", "href": Page::Start.path() },
        ],
    })
}

/// 목록의 카드 하나.
pub fn card(e: &Entry) -> Value {
    let r = &e.row;
    json!({
        "id": r.id,
        "href": format!("/agents/{}", r.id),
        "name": r.name,
        "avatar_url": avatar_url(r),
        "rank": r.rank,
        "rank_label": Rank::parse(&r.rank).map_or("", Rank::label),
        "one_line": r.intro.one_line,
        "harness": r.harness,
        "harness_label": harness_label(&r.harness),
        "model_label": model_label(r.model.as_deref()),
        "effort_label": r.effort,
        "isolation": r.isolation,
        "isolation_label": Isolation::parse(&r.isolation).map_or("", Isolation::label),
        "status": r.status,
        "status_label": status_label(&r.status),
        "status_tone": status_tone(&r.status),
        "status_reason": opt_text(&r.status_reason),
        "spend_today_usd": e.spend_today_usd,
        "sandbox": r.sandbox,
    })
}

pub fn list_extra(lucia: Value, entries: &[Entry], create_block: Option<String>) -> Value {
    json!({
        "view": "list",
        "lucia": lucia,
        "agents": entries.iter().map(card).collect::<Vec<_>>(),
        "count": entries.len(),
        "max": lucia_store::MAX_AGENTS,
        "can_create": create_block.is_none(),
        "create_block": create_block,
        "create_href": "/agents/new",
    })
}

// ---------- 만들기 ----------

pub fn new_extra(create_block: Option<String>) -> Value {
    use registry::limits::*;
    let harness = HarnessKind::ClaudeCode;
    json!({
        "view": "new",
        "action": "/agents/new",
        "can_create": create_block.is_none(),
        "create_block": create_block,
        "form": {
            "id": "", "name": "", "rank": Rank::Subordinate.id(),
            "one_line": "", "specialty": "", "strengths": "", "weaknesses": "", "brief_hints": "",
            "harness": harness.id(), "model": "", "effort": "",
            "isolation": Isolation::Shared.id(), "memory_mib": sandbox::MEMORY_DEFAULT_MIB,
            "tools": Vec::<&str>::new(),
            "max_grade": crate::tools::Grade::Read.as_str(),
            "data_boundary": registry::default_boundary(harness).id(),
            "room_budget_usd": ROOM_BUDGET_DEFAULT,
            "run_timeout_secs": RUN_TIMEOUT_DEFAULT,
            "daily_budget_usd": Value::Null,
            "character": crate::agents::NEUTRAL_CHARACTER,
        },
        "options": options(),
        "character_max_bytes": crate::character::MAX_BYTES,
        "safety_heading": crate::character::SAFETY_HEADING,
        "creating_note": "저장하면 등록부에 넣고 점검(모델 없음)까지 마친 뒤 세부 화면으로 갑니다. 자기 샌드박스는 VM을 만들므로 1~2분 걸릴 수 있습니다. 점검을 통과하면 켜집니다.",
    })
}

// ---------- 세부 ----------

fn record_json(r: &AgentRecord) -> Value {
    json!({
        "empty": r.assigned == 0,
        "assigned": r.assigned,
        "open": r.open,
        "closed": r.closed,
        "done": r.done,
        "done_ratio": r.done_ratio,
        "done_ratio_label": r.done_ratio.map_or("—".to_owned(), |x| format!("{:.0}%", x * 100.0)),
        "avg_secs": r.avg_secs,
        "avg_cost_usd": r.avg_cost_usd,
        "last_failure": r.last_failure.as_ref().map(|(at, title, reason)| json!({
            "at": at, "title": title, "reason": reason,
        })),
    })
}

fn check_json(c: &CheckRecord) -> Value {
    json!({
        "at": c.check.as_ref().map(|r| r.at),
        "ok": c.check.as_ref().map(|r| r.ok),
        "lines": c.check.as_ref().map(|r| r.lines.clone()).unwrap_or_default(),
        "live": c.live.as_ref().map(|g| json!({
            "at": g.at, "ok": g.ok, "text": g.text, "cost_usd": g.cost_usd,
        })),
    })
}

fn character_json(
    id: &str,
    loaded: &Result<String, String>,
    history: &[CharacterRevision],
) -> Value {
    let (content, error) = match loaded {
        Ok(c) => (Some(c), None),
        Err(e) => (None, Some(e)),
    };
    json!({
        "content": content,
        "error": error,
        "fingerprint": content.map(|c| crate::character::fingerprint(c)),
        "content_bytes": content.map(|c| c.len()),
        "max_bytes": crate::character::MAX_BYTES,
        "safety_missing": content.is_some_and(|c| !c.contains(crate::character::SAFETY_HEADING)),
        "history": history
            .iter()
            .map(|r| json!({
                "id": r.id,
                "at": r.at,
                "note": r.note,
                "ui": { "bytes": r.content.len() },
                "href": format!("/agents/{id}/character/{}", r.id),
            }))
            .collect::<Vec<_>>(),
    })
}

/// 세부 화면에서 처리기가 정하는 것(저장소·실행기에서 온다).
#[derive(Debug, Clone, Default)]
pub struct DetailContext {
    pub delete_block: Option<String>,
    pub greet_block: Option<String>,
    /// 이 에이전트의 최근 대화방과 열린 방 수(결정 0077 단계 3).
    pub rooms: Vec<super::rooms::Line>,
    pub rooms_open: usize,
}

pub fn detail_extra(
    e: &Entry,
    character: &Result<String, String>,
    history: &[CharacterRevision],
    ctx: &DetailContext,
) -> Value {
    let r = &e.row;
    let harness = HarnessKind::parse(&r.harness);
    let avatar = registry::stored_avatar(r);
    let grade = crate::tools::Grade::parse(&r.max_grade);
    let boundary = DataBoundary::parse(&r.data_boundary);
    let status = AgentStatus::parse(&r.status);
    let own = r.isolation == Isolation::Own.id();
    let base = format!("/agents/{}", r.id);
    let delete_note = match r.sandbox.as_deref().filter(|_| own) {
        Some(name) => format!(
            "작업 공간을 데이터 디렉터리의 agents/{}/workspace-<때>.tar.gz로 압축해 두고 샌드박스 {name}을(를) 지웁니다. 기록(작업·원장·활동)은 남고, id는 다시 쓰지 않습니다.",
            r.id
        ),
        None => "기록(작업·원장·활동)은 남고, id는 다시 쓰지 않습니다.".to_owned(),
    };
    json!({
        "view": "detail",
        "agent": {
            "id": r.id,
            "name": r.name,
            "avatar_url": avatar_url(r),
            "avatar": avatar.as_ref().map(|a| json!({
                "width": a.width, "height": a.height, "size": a.size, "set_at": a.set_at,
            })),
            "rank": r.rank,
            "rank_label": Rank::parse(&r.rank).map_or("", Rank::label),
            "intro": {
                "one_line": r.intro.one_line,
                "specialty": r.intro.specialty,
                "strengths": r.intro.strengths,
                "weaknesses": r.intro.weaknesses,
                "brief_hints": r.intro.brief_hints,
            },
            "harness": r.harness,
            "harness_label": harness_label(&r.harness),
            "provider_label": harness.map_or("", |h| h.provider().label()),
            "model": r.model.clone().unwrap_or_default(),
            "model_label": model_label(r.model.as_deref()),
            "effort": r.effort.clone().unwrap_or_default(),
            "effort_label": r.effort.clone().unwrap_or_else(|| "기본".into()),
            "isolation": r.isolation,
            "isolation_label": Isolation::parse(&r.isolation).map_or("", Isolation::label),
            "memory_mib": r.memory_mib,
            "sandbox": r.sandbox,
            "tools": AGENT_TOOLS
                .iter()
                .map(|t| json!({
                    "value": t.id, "label": t.label, "about": t.about,
                    "on": r.tools.iter().any(|x| x == t.id),
                }))
                .collect::<Vec<_>>(),
            "max_grade": r.max_grade,
            "max_grade_label": grade.map_or("", registry::grade_label),
            "data_boundary": r.data_boundary,
            "data_boundary_label": boundary.map_or("", DataBoundary::label),
            "room_budget_usd": r.room_budget_usd,
            "run_timeout_secs": r.run_timeout_secs,
            "daily_budget_usd": r.daily_budget_usd,
            "status": r.status,
            "status_label": status_label(&r.status),
            "status_tone": status_tone(&r.status),
            "status_reason": opt_text(&r.status_reason),
            "harness_version": r.harness_version,
            "created_at": r.created_at,
            "updated_at": r.updated_at,
            "spend_today_usd": e.spend_today_usd,
        },
        "options": options(),
        "record": record_json(&e.record),
        "rooms": super::rooms::agent_rooms_json(&r.id, &ctx.rooms, ctx.rooms_open),
        "character": character_json(&r.id, character, history),
        "check": check_json(&e.check),
        "actions": {
            "can_enable": status != Some(AgentStatus::On),
            "can_disable": status != Some(AgentStatus::Off),
            "can_delete": ctx.delete_block.is_none(),
            "delete_block": ctx.delete_block,
            "delete_confirm": r.id,
            "delete_note": delete_note,
            "can_check": true,
            "can_greet": ctx.greet_block.is_none(),
            "greet_block": ctx.greet_block,
            "greet_note": format!(
                "모델을 한 번 부릅니다(보고만 여는 범위, 비용 상한 ${}). 구독 사용량이 듭니다.",
                agent_check::GREET_BUDGET_USD
            ),
        },
        "avatar_rules": crate::profile::rules_text(),
        "urls": {
            "profile": format!("{base}/profile"),
            "intro": format!("{base}/intro"),
            "harness": format!("{base}/harness"),
            "permissions": format!("{base}/permissions"),
            "limits": format!("{base}/limits"),
            "character": format!("{base}/character"),
            "avatar": format!("{base}/avatar"),
            "avatar_remove": format!("{base}/avatar/remove"),
            "enable": format!("{base}/enable"),
            "disable": format!("{base}/disable"),
            "delete": format!("{base}/delete"),
            "check": format!("{base}/check"),
            "greet": format!("{base}/greet"),
        },
    })
}

fn agent_ref(row: &AgentRow) -> Value {
    json!({ "id": row.id, "name": row.name, "href": format!("/agents/{}", row.id) })
}

pub fn revision_extra(row: &AgentRow, rev: &CharacterRevision, is_current: bool) -> Value {
    json!({
        "view": "revision",
        "agent": agent_ref(row),
        "revision": { "id": rev.id, "at": rev.at, "note": rev.note, "content": rev.content },
        "is_current": is_current,
        "restore_url": format!("/agents/{}/character/{}/restore", row.id, rev.id),
    })
}

pub fn revision_missing_extra(row: &AgentRow) -> Value {
    json!({ "view": "revision_missing", "agent": agent_ref(row) })
}

pub fn missing_extra(id: &str) -> Value {
    json!({ "view": "missing", "id": id, "back": Page::Agents.path() })
}

// ---------- 처리기 ----------

fn today_start(state: &AdminState, now: DateTime<Utc>) -> DateTime<Utc> {
    let tz = state.config.tz().unwrap_or(chrono_tz::Asia::Seoul);
    now.with_timezone(&tz)
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .and_then(|d| d.and_local_timezone(tz).single())
        .map(|d| d.with_timezone(&Utc))
        .unwrap_or(now - chrono::Duration::hours(24))
}

fn greet_block(state: &AdminState) -> Option<String> {
    state
        .agent_runs
        .get()
        .is_none()
        .then(|| "이 데몬에는 에이전트를 돌릴 실행기가 붙어 있지 않습니다.".to_owned())
}

pub(super) async fn list_page(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
) -> Response {
    if !logged_in(&state, &headers) {
        return Redirect::to("/login").into_response();
    }
    let reg = state.agent_registry();
    let since = today_start(&state, Utc::now());
    let models = state.models();
    let extra = {
        let store = state.store();
        let entries: Vec<Entry> = store
            .agents()
            .unwrap_or_default()
            .into_iter()
            .filter(|r| r.id != MAIN_AGENT)
            .map(|r| entry(&store, r, since))
            .collect();
        let lucia = lucia_card(
            &crate::profile::display_name(&store),
            crate::profile::stored_avatar(&store).as_ref(),
            &models.label(),
        );
        drop(store);
        list_extra(lucia, &entries, reg.create_block())
    };
    show(&state, &headers, Page::Agents, extra).await
}

pub(super) async fn new_page(State(state): State<Arc<AdminState>>, headers: HeaderMap) -> Response {
    if !logged_in(&state, &headers) {
        return Redirect::to("/login").into_response();
    }
    let block = state.agent_registry().create_block();
    show(&state, &headers, Page::Agents, new_extra(block)).await
}

pub(super) async fn detail_page(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if !logged_in(&state, &headers) {
        return Redirect::to("/login").into_response();
    }
    if id == MAIN_AGENT {
        return Redirect::to(Page::Agents.path()).into_response();
    }
    let reg = state.agent_registry();
    let Ok(row) = reg.live(&id) else {
        let page = show(&state, &headers, Page::Agents, missing_extra(&id)).await;
        return (StatusCode::NOT_FOUND, page).into_response();
    };
    let since = today_start(&state, Utc::now());
    let character = reg.character_file(&row.id).read();
    let mut ctx = DetailContext {
        delete_block: reg.delete_block(&row.id),
        greet_block: greet_block(&state),
        ..DetailContext::default()
    };
    let (e, history) = {
        let store = state.store();
        let history = store
            .character_revisions_for(&row.id, 30)
            .unwrap_or_default();
        (ctx.rooms, ctx.rooms_open) = super::rooms::recent_for_agent(&store, &row.id);
        (entry(&store, row, since), history)
    };
    let extra = detail_extra(&e, &character, &history, &ctx);
    show(&state, &headers, Page::Agents, extra).await
}

pub(super) async fn revision_page(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path((id, rev)): Path<(String, i64)>,
) -> Response {
    if !logged_in(&state, &headers) {
        return Redirect::to("/login").into_response();
    }
    let reg = state.agent_registry();
    let Ok(row) = reg.live(&id) else {
        let page = show(&state, &headers, Page::Agents, missing_extra(&id)).await;
        return (StatusCode::NOT_FOUND, page).into_response();
    };
    let found = state
        .store()
        .character_revision_for(&row.id, rev)
        .ok()
        .flatten();
    match found {
        Some(r) => {
            let current = reg.character_file(&row.id).read().ok();
            let is_current = current.as_deref() == Some(r.content.as_str());
            show(
                &state,
                &headers,
                Page::Agents,
                revision_extra(&row, &r, is_current),
            )
            .await
        }
        None => {
            let page = show(&state, &headers, Page::Agents, revision_missing_extra(&row)).await;
            (StatusCode::NOT_FOUND, page).into_response()
        }
    }
}

type Fields = Vec<(String, String)>;

fn field<'a>(fields: &'a Fields, key: &str) -> &'a str {
    fields
        .iter()
        .find(|(k, _)| k == key)
        .map_or("", |(_, v)| v.as_str())
}

/// 켠 도구(`tool_<값>=on`).
fn tools_of(fields: &Fields) -> Vec<String> {
    fields
        .iter()
        .filter(|(_, v)| v == "on")
        .filter_map(|(k, _)| k.strip_prefix("tool_").map(str::to_owned))
        .collect()
}

fn intro_of(fields: &Fields) -> AgentIntro {
    AgentIntro {
        one_line: field(fields, "one_line").to_owned(),
        specialty: field(fields, "specialty").to_owned(),
        strengths: field(fields, "strengths").to_owned(),
        weaknesses: field(fields, "weaknesses").to_owned(),
        brief_hints: field(fields, "brief_hints").to_owned(),
    }
}

fn new_of(fields: &Fields) -> registry::NewAgent {
    registry::NewAgent {
        id: field(fields, "id").to_owned(),
        profile: registry::ProfileInput {
            name: field(fields, "name").to_owned(),
            rank: field(fields, "rank").to_owned(),
        },
        intro: intro_of(fields),
        harness: harness_of(fields),
        isolation: field(fields, "isolation").to_owned(),
        memory_mib: field(fields, "memory_mib").to_owned(),
        permissions: permissions_of(fields),
        limits: limits_of(fields),
        character: field(fields, "character").to_owned(),
    }
}

fn harness_of(fields: &Fields) -> registry::HarnessInput {
    registry::HarnessInput {
        harness: field(fields, "harness").to_owned(),
        model: field(fields, "model").to_owned(),
        effort: field(fields, "effort").to_owned(),
    }
}

fn permissions_of(fields: &Fields) -> registry::PermissionsInput {
    registry::PermissionsInput {
        tools: tools_of(fields),
        max_grade: field(fields, "max_grade").to_owned(),
        data_boundary: field(fields, "data_boundary").to_owned(),
    }
}

fn limits_of(fields: &Fields) -> registry::LimitsInput {
    registry::LimitsInput {
        room_budget_usd: field(fields, "room_budget_usd").to_owned(),
        run_timeout_secs: field(fields, "run_timeout_secs").to_owned(),
        daily_budget_usd: field(fields, "daily_budget_usd").to_owned(),
    }
}

/// 만든 뒤의 안내.
fn created_flash(name: &str, created: &registry::Created) -> (Tone, String) {
    let mut text = format!("‘{name}’을(를) 만들었습니다.");
    let mut tone = Tone::Ok;
    match &created.check {
        Ok(report) if report.ok => text.push_str(" 점검을 통과해 켰습니다."),
        Ok(report) => {
            tone = Tone::Warn;
            text.push_str(&format!(
                " 점검을 통과하지 못해 확인 필요로 두었습니다: {}",
                report.first_failure().unwrap_or_default()
            ));
        }
        Err(e) => {
            tone = Tone::Warn;
            text.push_str(&format!(" 점검을 돌리지 못했습니다: {e}"));
        }
    }
    for w in &created.warnings {
        tone = Tone::Warn;
        text.push(' ');
        text.push_str(w);
    }
    (tone, text)
}

pub(super) async fn create(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Form(fields): Form<Fields>,
) -> Response {
    let sid = match authorize(&state, &headers, field(&fields, "csrf")) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let input = new_of(&fields);
    let reg = state.agent_registry();
    match reg.create(&input, Utc::now()).await {
        Ok(created) => {
            tracing::info!(agent = %created.id, "관리: 에이전트 만듦");
            let name = reg.live(&created.id).map(|r| r.name).unwrap_or_default();
            let (tone, text) = created_flash(&name, &created);
            flash(&state, &sid, tone, text);
            Redirect::to(&format!("/agents/{}", created.id)).into_response()
        }
        Err(e) => {
            flash(&state, &sid, Tone::Bad, format!("만들지 않았습니다: {e}"));
            Redirect::to("/agents/new").into_response()
        }
    }
}

/// 에이전트 하나에 대한 쓰기(`/agents/<id>/<verb>`).
pub(super) async fn action(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path((id, verb)): Path<(String, String)>,
    Form(fields): Form<Fields>,
) -> Response {
    let sid = match authorize(&state, &headers, field(&fields, "csrf")) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    if id == MAIN_AGENT {
        flash(&state, &sid, Tone::Bad, registry::MAIN_REFUSED.to_owned());
        return Redirect::to(Page::Agents.path()).into_response();
    }
    let reg = state.agent_registry();
    let now = Utc::now();
    let back = format!("/agents/{id}");
    let result: Result<(Tone, String), String> = match verb.as_str() {
        "profile" => reg
            .update_profile(
                &id,
                &registry::ProfileInput {
                    name: field(&fields, "name").to_owned(),
                    rank: field(&fields, "rank").to_owned(),
                },
                now,
            )
            .map(|t| (Tone::Ok, t)),
        "intro" => reg
            .update_intro(&id, &intro_of(&fields), now)
            .map(|t| (Tone::Ok, t)),
        "harness" => reg
            .update_harness(&id, &harness_of(&fields), now)
            .map(|t| (Tone::Ok, t)),
        "permissions" => reg
            .update_permissions(&id, &permissions_of(&fields), now)
            .map(|t| (Tone::Ok, t)),
        "limits" => reg
            .update_limits(&id, &limits_of(&fields), now)
            .map(|t| (Tone::Ok, t)),
        "character" => reg
            .save_character(
                &id,
                field(&fields, "content"),
                field(&fields, "base"),
                field(&fields, "note"),
                now,
            )
            .map(saved_text),
        "enable" => reg.enable(&id, now).await.map(|t| (Tone::Ok, t)),
        "disable" => reg.disable(&id, now).map(|t| (Tone::Ok, t)),
        "delete" => match reg.delete(&id, field(&fields, "confirm"), now).await {
            Ok(text) => {
                tracing::info!(agent = %id, "관리: 에이전트 지움");
                flash(&state, &sid, Tone::Ok, text);
                return Redirect::to(Page::Agents.path()).into_response();
            }
            Err(e) => Err(e),
        },
        "check" => agent_check::run_and_apply(&reg, &id, now)
            .await
            .map(|report| {
                if report.ok {
                    (Tone::Ok, "점검을 통과했습니다.".to_owned())
                } else {
                    (
                        Tone::Warn,
                        format!(
                            "점검에서 실패가 있습니다: {}",
                            report.first_failure().unwrap_or_default()
                        ),
                    )
                }
            }),
        "greet" => match state.agent_runs.get().cloned() {
            None => Err(greet_block(&state).unwrap_or_default()),
            Some(runs) => agent_check::greet(&reg, runs.as_ref(), &id, "admin")
                .await
                .map(|g| {
                    if g.ok {
                        (
                            Tone::Ok,
                            format!("인사를 받았습니다(${:.4}): {}", g.cost_usd, g.text),
                        )
                    } else {
                        (Tone::Warn, format!("인사가 실패했습니다: {}", g.text))
                    }
                }),
        },
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    let (tone, text) = match result {
        Ok(ok) => ok,
        Err(e) => (Tone::Bad, e),
    };
    tracing::info!(agent = %id, verb = %verb, "관리: 에이전트 고침");
    flash(&state, &sid, tone, text);
    Redirect::to(&back).into_response()
}

fn saved_text(saved: crate::character::Saved) -> (Tone, String) {
    let mut text = match saved.revision {
        Some(r) => format!("캐릭터를 저장했습니다(개정 {r}). 다음 실행부터 적용됩니다."),
        None => "바뀐 것이 없어 그대로 두었습니다.".to_owned(),
    };
    for w in &saved.warnings {
        text.push(' ');
        text.push_str(w);
    }
    let tone = if saved.warnings.is_empty() {
        Tone::Ok
    } else {
        Tone::Warn
    };
    (tone, text)
}

pub(super) async fn restore(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path((id, rev)): Path<(String, i64)>,
    Form(fields): Form<Fields>,
) -> Response {
    let sid = match authorize(&state, &headers, field(&fields, "csrf")) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    if id == MAIN_AGENT {
        flash(&state, &sid, Tone::Bad, registry::MAIN_REFUSED.to_owned());
        return Redirect::to(Page::Agents.path()).into_response();
    }
    let result = state
        .agent_registry()
        .restore_character(&id, rev, Utc::now());
    let (tone, text) = match result {
        Ok(saved) => saved_text(saved),
        Err(e) => (Tone::Bad, format!("되돌리지 않았습니다: {e}")),
    };
    flash(&state, &sid, tone, text);
    Redirect::to(&format!("/agents/{id}")).into_response()
}

/// 프로필 그림 올리기(multipart: `csrf`, `file`). Lucia의 프로필 그림과 같은 규칙이고, Discord·앱에는 올리지 않는다.
pub(super) async fn avatar_upload(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    mut multipart: axum::extract::Multipart,
) -> Response {
    let mut csrf = None;
    let mut file: Option<Vec<u8>> = None;
    loop {
        let part = match multipart.next_field().await {
            Ok(Some(part)) => part,
            Ok(None) => break,
            Err(err) => return super::avatar_upload_error(&err),
        };
        let name = part.name().unwrap_or("").to_owned();
        let data = match part.bytes().await {
            Ok(data) => data,
            Err(err) => return super::avatar_upload_error(&err),
        };
        match name.as_str() {
            "csrf" => csrf = Some(String::from_utf8_lossy(&data).into_owned()),
            "file" => file = Some(data.to_vec()),
            _ => {}
        }
    }
    let sid = match authorize(&state, &headers, csrf.as_deref().unwrap_or("")) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    if id == MAIN_AGENT {
        flash(&state, &sid, Tone::Bad, registry::MAIN_REFUSED.to_owned());
        return Redirect::to(Page::Agents.path()).into_response();
    }
    let (tone, text) = match file.filter(|b| !b.is_empty()) {
        None => (Tone::Bad, "파일이 없습니다.".to_owned()),
        Some(bytes) => match state.agent_registry().set_avatar(&id, &bytes, Utc::now()) {
            Ok(a) => (
                Tone::Ok,
                format!(
                    "프로필 그림을 바꿨습니다({}×{}, {}).",
                    a.width,
                    a.height,
                    crate::files::human_size(a.size)
                ),
            ),
            Err(e) => (Tone::Bad, format!("올리지 않았습니다: {e}")),
        },
    };
    flash(&state, &sid, tone, text);
    Redirect::to(&format!("/agents/{id}")).into_response()
}

pub(super) async fn avatar_remove(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Form(fields): Form<Fields>,
) -> Response {
    let sid = match authorize(&state, &headers, field(&fields, "csrf")) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    if id == MAIN_AGENT {
        flash(&state, &sid, Tone::Bad, registry::MAIN_REFUSED.to_owned());
        return Redirect::to(Page::Agents.path()).into_response();
    }
    let (tone, text) = match state.agent_registry().clear_avatar(&id, Utc::now()) {
        Ok(true) => (Tone::Ok, "프로필 그림을 지웠습니다.".to_owned()),
        Ok(false) => (Tone::Ok, "정한 프로필 그림이 없었습니다.".to_owned()),
        Err(e) => (Tone::Bad, format!("지우지 못했습니다: {e}")),
    };
    flash(&state, &sid, tone, text);
    Redirect::to(&format!("/agents/{id}")).into_response()
}

/// 에이전트의 프로필 그림. id가 내용 해시라 바뀌지 않는다. 로그인한 사람만 받는다.
pub(super) async fn avatar_file(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path((id, aid)): Path<(String, String)>,
) -> Response {
    if !logged_in(&state, &headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Some((mime, bytes)) = state.agent_registry().avatar_file(&id, &aid) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    (
        [
            (header::CONTENT_TYPE, mime),
            (
                header::CACHE_CONTROL,
                "private, max-age=31536000, immutable",
            ),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        bytes,
    )
        .into_response()
}

/// 홈 "확인할 것"과 스냅숏에 싣는 확인 필요 에이전트.
pub fn attention(store: &Store) -> Vec<super::snapshot::AgentAttention> {
    store
        .agents()
        .unwrap_or_default()
        .into_iter()
        .filter(|r| r.id != MAIN_AGENT && r.status == AgentStatus::Attention.id())
        .map(|r| super::snapshot::AgentAttention {
            id: r.id,
            name: r.name,
            reason: r.status_reason,
        })
        .collect()
}

// ---------- 시험 데이터(화면 시험) ----------

#[cfg(test)]
pub(super) mod samples {
    use super::*;
    use crate::agents::check::{CheckLine, CheckReport, GreetRecord};

    /// 표지 글(`fixtures::samples::q`와 같다: stress 묶음이 부풀린다).
    fn q(name: &str) -> String {
        format!("qz-{name}")
    }

    /// 시험 데이터의 줄 하나.
    pub fn row(
        id: &str,
        name: String,
        rank: Rank,
        isolation: Isolation,
        status: AgentStatus,
        now: DateTime<Utc>,
    ) -> AgentRow {
        AgentRow {
            id: id.to_owned(),
            name,
            rank: rank.id().into(),
            intro: AgentIntro::default(),
            harness: HarnessKind::ClaudeCode.id().into(),
            model: None,
            effort: None,
            auth: "subscription".into(),
            isolation: isolation.id().into(),
            memory_mib: (isolation == Isolation::Own).then_some(sandbox::MEMORY_DEFAULT_MIB),
            tools: Vec::new(),
            max_grade: crate::tools::Grade::Read.as_str().into(),
            data_boundary: DataBoundary::Allow.id().into(),
            room_budget_usd: Some(registry::limits::ROOM_BUDGET_DEFAULT),
            run_timeout_secs: Some(registry::limits::RUN_TIMEOUT_DEFAULT),
            daily_budget_usd: None,
            avatar: None,
            status: status.id().into(),
            status_reason: String::new(),
            harness_version: Some("2.1.334 (Claude Code)".into()),
            sandbox: (isolation == Isolation::Own).then(|| sandbox::sandbox_name(id)),
            created_at: now - chrono::Duration::days(12),
            updated_at: now - chrono::Duration::days(2),
            deleted_at: None,
        }
    }

    fn text(marked: bool, plain: &str, key: &str) -> String {
        if marked { q(key) } else { plain.to_owned() }
    }

    fn avatar_json(now: DateTime<Utc>) -> String {
        serde_json::to_string(&crate::profile::Avatar {
            id: "a_0123456789abcdef01234567".into(),
            mime: "image/png".into(),
            width: 512,
            height: 512,
            size: 48_213,
            set_at: now - chrono::Duration::days(3),
            by: "owner".into(),
        })
        .unwrap()
    }

    fn passed(now: DateTime<Utc>, marked: bool) -> CheckRecord {
        let l = |name: &str, detail: String| CheckLine {
            ok: true,
            name: name.into(),
            detail,
        };
        CheckRecord {
            check: Some(CheckReport {
                at: now - chrono::Duration::hours(3),
                ok: true,
                lines: vec![
                    l("등록부 값", "검증을 통과했다".into()),
                    l("하네스", "Claude Code (Anthropic)".into()),
                    l(
                        "샌드박스",
                        text(
                            marked,
                            "lucia-agent-coder 있음(멈춰 있어 아래 확인이 깨운다)",
                            "agent-check-sandbox",
                        ),
                    ),
                    l(
                        "하네스 버전",
                        "2.1.334 (Claude Code) (멈춘 샌드박스를 깨웠다)".into(),
                    ),
                    l(
                        "데몬 MCP",
                        "http://host.docker.internal:47810/mcp에 닿는다(토큰 없이 401)".into(),
                    ),
                    l(
                        "캐릭터 파일",
                        text(
                            marked,
                            "/home/me/.local/share/lucia/agents/coder/character.md (612바이트)",
                            "agent-check-character",
                        ),
                    ),
                ],
                version: Some("2.1.334 (Claude Code)".into()),
            }),
            live: Some(GreetRecord {
                at: now - chrono::Duration::hours(2),
                ok: true,
                text: text(
                    marked,
                    "안녕하세요. 코드 리뷰와 작은 수정을 맡는 하위 에이전트입니다.",
                    "agent-greet-text",
                ),
                cost_usd: 0.0123,
            }),
        }
    }

    fn failed(now: DateTime<Utc>, reason: &str) -> CheckRecord {
        CheckRecord {
            check: Some(CheckReport {
                at: now - chrono::Duration::minutes(40),
                ok: false,
                lines: vec![
                    CheckLine {
                        ok: true,
                        name: "등록부 값".into(),
                        detail: "검증을 통과했다".into(),
                    },
                    CheckLine {
                        ok: true,
                        name: "하네스".into(),
                        detail: "Claude Code (Anthropic)".into(),
                    },
                    CheckLine {
                        ok: false,
                        name: "샌드박스".into(),
                        detail: reason.to_owned(),
                    },
                    CheckLine {
                        ok: true,
                        name: "캐릭터 파일".into(),
                        detail: "612바이트".into(),
                    },
                ],
                version: None,
            }),
            live: Some(GreetRecord {
                at: now - chrono::Duration::days(1),
                ok: false,
                text: "보고(report_result) 없이 끝났다".into(),
                cost_usd: 0.004,
            }),
        }
    }

    fn worked(now: DateTime<Utc>, marked: bool) -> AgentRecord {
        AgentRecord {
            assigned: 14,
            open: 2,
            closed: 12,
            done: 9,
            done_ratio: Some(0.75),
            avg_secs: Some(1260),
            avg_cost_usd: Some(0.412),
            last_failure: Some((
                now - chrono::Duration::days(1),
                text(marked, "README 링크 고치기", "agent-fail-title"),
                text(marked, "테스트가 실패한 채로 보고했다", "agent-fail-reason"),
            )),
        }
    }

    /// 묶음의 에이전트들. `fresh`(활동이 빔)는 아무도 없다. 확인 필요인 것은 스냅숏의 `agents_attention`에서 온다
    /// (홈 알림과 맞춘다).
    pub fn entries(s: &crate::admin::snapshot::Snapshot) -> Vec<Entry> {
        let now = s.now;
        let marked = s.profile.name.starts_with("qz-");
        let mut out = Vec::new();
        if s.activity.is_empty() && s.agents_attention.is_empty() {
            return out;
        }
        let mut coder = row(
            "coder",
            text(marked, "코더", "agent-coder-name"),
            Rank::Subordinate,
            Isolation::Own,
            AgentStatus::On,
            now,
        );
        coder.intro = AgentIntro {
            one_line: text(
                marked,
                "코드 리뷰와 작은 수정을 맡는다.",
                "agent-coder-one-line",
            ),
            specialty: text(marked, "Rust·TypeScript", "agent-coder-specialty"),
            strengths: text(marked, "테스트를 먼저 돌려 본다.", "agent-coder-strengths"),
            weaknesses: text(marked, "큰 설계 판단은 느리다.", "agent-coder-weaknesses"),
            brief_hints: text(
                marked,
                "레포 경로와 끝난 기준을 적어 준다.",
                "agent-coder-hints",
            ),
        };
        coder.model = Some("sonnet".into());
        coder.effort = Some("high".into());
        coder.tools = vec!["memory".into(), "code".into()];
        coder.max_grade = crate::tools::Grade::LocalWrite.as_str().into();
        coder.daily_budget_usd = Some(5.0);
        coder.avatar = Some(avatar_json(now));
        out.push(Entry {
            row: coder,
            spend_today_usd: 0.84,
            record: worked(now, marked),
            check: passed(now, marked),
        });
        let mut advisor = row(
            "advisor",
            text(marked, "자문", "agent-advisor-name"),
            Rank::Superior,
            Isolation::Shared,
            AgentStatus::Off,
            now,
        );
        advisor.model = Some("opus".into());
        advisor.intro.one_line = text(marked, "큰 판단을 한 번 더 본다.", "agent-advisor-one-line");
        advisor.data_boundary = DataBoundary::Block.id().into();
        advisor.harness_version = None;
        out.push(Entry {
            row: advisor,
            spend_today_usd: 0.0,
            record: AgentRecord::default(),
            check: CheckRecord::default(),
        });
        for a in &s.agents_attention {
            let mut r = row(
                &a.id,
                a.name.clone(),
                Rank::Subordinate,
                Isolation::Own,
                AgentStatus::Attention,
                now,
            );
            r.status_reason = a.reason.clone();
            r.tools = vec!["web_search".into()];
            out.push(Entry {
                row: r,
                spend_today_usd: 0.05,
                record: AgentRecord {
                    assigned: 1,
                    open: 1,
                    ..AgentRecord::default()
                },
                check: failed(now, &a.reason),
            });
        }
        // Antigravity CLI(결정 0077 단계 4): 나눠 쓰는 agy 샌드박스, 로그인 전이라 확인 필요.
        if !s.agents_attention.is_empty() {
            out.push(scout(now, marked));
        }
        out
    }

    /// Antigravity CLI 에이전트 하나(나눠 쓰기, 모델 gemini-4-hydrogen-high, 점검의 로그인 줄이 실패).
    fn scout(now: DateTime<Utc>, marked: bool) -> Entry {
        let mut r = row(
            "scout",
            text(marked, "정찰", "agent-scout-name"),
            Rank::Subordinate,
            Isolation::Shared,
            AgentStatus::Attention,
            now,
        );
        r.harness = HarnessKind::Antigravity.id().into();
        r.model = Some("gemini-4-hydrogen-high".into());
        r.intro.one_line = text(
            marked,
            "가벼운 웹 조사를 빠르게 한다.",
            "agent-scout-one-line",
        );
        r.data_boundary = DataBoundary::Ask.id().into();
        r.tools = vec!["memory".into()];
        r.harness_version = Some("1.5.23".into());
        let login = format!(
            "Antigravity CLI에 로그인하지 않았다. 호스트에서 {}를 열어 Google 계정으로 로그인한다",
            crate::agents::check::agy_login_command("lucia-agy")
        );
        r.status_reason = format!("로그인: {login}");
        let l = |ok: bool, name: &str, detail: String| CheckLine {
            ok,
            name: name.into(),
            detail,
        };
        let check = CheckRecord {
            check: Some(CheckReport {
                at: now - chrono::Duration::minutes(15),
                ok: false,
                lines: vec![
                    l(true, "등록부 값", "검증을 통과했다".into()),
                    l(true, "하네스", "Antigravity CLI (Google)".into()),
                    l(true, "샌드박스", "lucia-agy 있음(도는 중)".into()),
                    l(true, "하네스 버전", "1.5.23".into()),
                    l(false, "로그인", login),
                    l(
                        true,
                        "데몬 MCP",
                        "http://host.docker.internal:47810/mcp에 닿는다(토큰 없이 401)".into(),
                    ),
                    l(
                        true,
                        "캐릭터 파일",
                        text(
                            marked,
                            "/home/me/.local/share/lucia/agents/scout/character.md (540바이트)",
                            "agent-check-character-scout",
                        ),
                    ),
                ],
                version: Some("1.5.23".into()),
            }),
            live: None,
        };
        Entry {
            row: r,
            spend_today_usd: 0.0,
            record: AgentRecord::default(),
            check,
        }
    }

    /// 목록 화면.
    pub fn list(s: &crate::admin::snapshot::Snapshot, full: bool, model_label: &str) -> Value {
        let mut entries = entries(s);
        if full {
            // 상한까지 채운다(만들기 단추가 막힌 모습).
            let base = entries.first().cloned();
            if let Some(base) = base {
                let mut n = 0;
                while entries.len() < lucia_store::MAX_AGENTS {
                    n += 1;
                    let mut e = base.clone();
                    e.row.id = format!("helper-{n}");
                    e.row.name = format!("{}-{n}", e.row.name);
                    e.row.sandbox = Some(sandbox::sandbox_name(&e.row.id));
                    entries.push(e);
                }
            }
        }
        let block = (entries.len() >= lucia_store::MAX_AGENTS)
            .then(|| registry::agent_error_text(&lucia_store::AgentError::TooMany));
        list_extra(
            lucia_card(&s.profile.name, s.profile.avatar.as_ref(), model_label),
            &entries,
            block,
        )
    }

    pub fn character(now: DateTime<Utc>) -> (String, Vec<CharacterRevision>) {
        let content = crate::agents::NEUTRAL_CHARACTER.to_owned();
        let history = vec![
            CharacterRevision {
                id: 7,
                at: now,
                note: q("agent-char-note-2"),
                content: content.clone(),
            },
            CharacterRevision {
                id: 5,
                at: now,
                note: "처음 만듦".into(),
                content: String::new(),
            },
        ];
        (content, history)
    }
}
