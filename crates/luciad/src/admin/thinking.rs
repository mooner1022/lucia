//! 관리 화면 "생각"(결정 0071): 생각 틱의 모드와 값, 상황판의 지금 상태, 생각 로그와 라벨, 다시 계산.
//!
//! - 화면 데이터는 스냅숏에 넣지 않고 이 화면의 `extra`로만 싣는다(다른 화면 응답이 커지지 않게).
//! - 화면은 이름·설명을 계산하지 않는다: 종류·결정·전달의 이름은 여기서 싣는다.
//! - 다시 계산은 저장된 점수로 결정만 다시 낸다(모델을 부르지 않는다). 값을 고르고 저장하는 것은 소유자다.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Redirect, Response};
use chrono::{DateTime, Duration, Utc};
use chrono_tz::Tz;
use lucia_store::{SituationItem, Store, Thought};
use serde::Deserialize;
use serde_json::{Value, json};

use super::snapshot::{Page, Tone};
use super::{AdminState, CsrfForm, authorize, flash, show};
use crate::situation::{self as sit, UserState};
use crate::thinking::{self as th, Mode, Params, keys};

/// 보이는 생각 로그 수.
const THOUGHTS_SHOWN: usize = 50;
/// 보이는 닫힌 항목 수.
const CLOSED_SHOWN: usize = 20;
/// 다시 계산에 쓰는 기간.
const REPLAY_DAYS: i64 = 30;
/// 다시 계산에서 보이는 달라진 결정 수.
const REPLAY_SHOWN: usize = 50;

// 값의 범위: 저장 검사와 화면 입력의 `min`·`max`가 같은 값을 쓴다(화면에는 `extra.limits`로 간다).
const INTERVAL_RANGE: (f64, f64) = (5.0, 240.0);
const WEIGHT_RANGE: (f64, f64) = (0.0, 10.0);
const THETA_RANGE: (f64, f64) = (1.0, 6.0);
const DAILY_CALLS_RANGE: (f64, f64) = (0.0, 2000.0);
const DAILY_COST_RANGE: (f64, f64) = (0.01, 100.0);
const DAILY_SAYS_RANGE: (f64, f64) = (0.0, 100.0);
const DAILY_DOS_RANGE: (f64, f64) = (0.0, 200.0);

/// `live`를 고르기 전에 읽을 안내(화면의 모드 고르기 곁).
const LIVE_NOTE: &str = "live(기본)는 생각 틱이 실제로 말을 걸고(급함은 바로, 보통은 자리에 올 때, 낮음은 다음 브리핑) 읽기만으로 할 수 있는 준비를 합니다. 먼저 건 말에 붙는 [유용해요]/[필요 없어요]가 그 생각의 라벨이 되고, 라벨이 쌓이면 다시 계산으로 가중치·임계값을 다듬습니다. 그림자로 바꾸면 기록만 하고, 기다리던 말하기·하기는 버립니다.";

/// 화면 하나를 그릴 자료(처리기는 저장소에서, 시험 데이터는 표본에서 만든다).
pub struct ThinkingData {
    pub tz: Tz,
    pub now: DateTime<Utc>,
    pub params: Params,
    pub today: th::Day,
    pub state: UserState,
    pub open: Vec<SituationItem>,
    pub closed: Vec<SituationItem>,
    pub thoughts: Vec<Thought>,
    /// 다시 계산(입력이 있을 때만).
    pub replay: Option<ReplayData>,
    /// 유휴 시간 준비의 결과(다음 아침 브리핑이 보낸 뒤 지운다).
    pub prepared: Option<th::Prepared>,
    /// 사용자 상태의 신호원(결정 0071 C). 저장소 밖(Discord·접속 API)의 값은 처리기가 채운다.
    pub signals: Signals,
}

/// 사용자 상태의 신호원: Discord 상태 받기와 기기·앱이 알린 활동.
#[derive(Default)]
pub struct Signals {
    /// 소유자의 Discord 상태를 받기로 했나(설정 `user_state.discord_presence`).
    pub discord_presence: bool,
    /// Discord가 상태 intent를 거절해 그것 없이 붙어 있다.
    pub presence_refused: bool,
    /// 마지막으로 받은 소유자의 Discord 상태.
    pub owner_presence: Option<lucia_channel::discord::OwnerPresence>,
    /// 접속 API에 닿을 수 있나(없으면 기기 신호를 모른다).
    pub gateway: bool,
    /// PC를 쓰는 중인가(앱이 알린 것, 모르면 `None`).
    pub pc: Option<bool>,
    /// 휴대폰이 알린 구역.
    pub zone: Option<sit::Zone>,
}

/// 저장소에서 읽을 수 있는 신호원 값(나머지는 처리기가 채운다).
fn presence_on(store: &Store) -> bool {
    store
        .setting(crate::discord_ctl::PRESENCE_KEY)
        .ok()
        .flatten()
        .as_deref()
        == Some("on")
}

fn presence_status_label(s: &str) -> &'static str {
    match s {
        "online" => "온라인",
        "idle" => "자리 비움",
        "dnd" => "방해 금지",
        "offline" => "오프라인",
        _ => "모름",
    }
}

fn signals_json(g: &Signals, tz: Tz) -> Value {
    json!({
        "discord_presence": g.discord_presence,
        "presence_refused": g.presence_refused,
        "presence_refused_text": g.presence_refused.then_some(
            "Discord가 상태 받기를 거절했습니다. Discord 개발자 포털의 봇 설정에서 Presence Intent를 켜야 합니다. 켠 뒤 이 화면에서 다시 저장하면 다시 붙습니다."
        ),
        "presence": g.owner_presence.as_ref().map(|p| json!({
            "status": p.status,
            "status_label": presence_status_label(&p.status),
            "game": p.game,
            "at": local(Some(p.at), tz),
        })),
        "presence_note": "소유자가 봇과 같은 Discord 서버에 있어야 상태가 옵니다(DM만으로는 오지 않습니다).",
        "gateway": g.gateway,
        "pc_label": match g.pc {
            Some(true) => "PC 사용 중",
            Some(false) => "PC 쓰지 않음",
            None => "모름",
        },
        "zone_label": g.zone.map(sit::Zone::label),
    })
}

pub struct ReplayData {
    pub params: Params,
    pub rows: Vec<th::Replay>,
    /// 다시 낸 결정 수, 라벨이 달린 수, 라벨과 어긋나는 수(지금 값 / 넣은 값).
    pub total: usize,
    pub labeled: usize,
    pub disagree_before: usize,
    pub disagree_after: usize,
}

/// 저장소에서 읽는다. `overrides`가 있으면 그 값으로 다시 계산한다.
pub fn load(
    store: &Store,
    tz: Tz,
    now: DateTime<Utc>,
    overrides: Option<&BTreeMap<String, String>>,
) -> ThinkingData {
    let params = Params::load(store);
    let today = th::day(
        store,
        &now.with_timezone(&tz).format("%Y-%m-%d").to_string(),
    );
    let replay = overrides.map(|o| {
        let thoughts = store
            .thoughts_since(now - Duration::days(REPLAY_DAYS))
            .unwrap_or_default();
        replay(&params, &params.with_overrides(o), &thoughts)
    });
    ThinkingData {
        tz,
        now,
        today,
        state: sit::current_state(store),
        open: store.open_situation().unwrap_or_default(),
        closed: store.closed_situation(CLOSED_SHOWN).unwrap_or_default(),
        thoughts: store.recent_thoughts(THOUGHTS_SHOWN).unwrap_or_default(),
        replay,
        prepared: th::prepared(store, now),
        signals: Signals {
            discord_presence: presence_on(store),
            ..Signals::default()
        },
        params,
    }
}

/// 지금 값과 넣은 값으로 다시 낸 결정을 견준다.
pub fn replay(current: &Params, next: &Params, thoughts: &[Thought]) -> ReplayData {
    let mut rows = Vec::new();
    let (mut total, mut labeled, mut before, mut after) = (0, 0, 0, 0);
    for t in thoughts {
        let (Some(now), Some(new)) = (th::replay(current, t), th::replay(next, t)) else {
            continue;
        };
        total += 1;
        if t.label.is_some() {
            labeled += 1;
            if th::disagrees(t.label.as_deref(), &now.after, &t.decision) {
                before += 1;
            }
            if th::disagrees(t.label.as_deref(), &new.after, &t.decision) {
                after += 1;
            }
        }
        if new.after != now.after {
            rows.push(th::Replay {
                before: now.after,
                score_before: now.score_after,
                ..new
            });
        }
    }
    rows.reverse();
    rows.truncate(REPLAY_SHOWN);
    ReplayData {
        params: next.clone(),
        rows,
        total,
        labeled,
        disagree_before: before,
        disagree_after: after,
    }
}

fn mode_label(m: Mode) -> &'static str {
    match m {
        Mode::Off => "꺼짐",
        Mode::Shadow => "그림자(기록만, 보내지 않음)",
        Mode::Live => "실제로 말하고 함(live)",
    }
}

fn decision_label(d: &str) -> &'static str {
    match d {
        "say" => "말하기",
        "do" => "하기",
        "hold" => "보류",
        "silent" => "침묵",
        // 숙고의 문지기(결정 0078 A2-라)가 숙고를 깨웠다.
        "wake" => "깨움",
        _ => "모름",
    }
}

fn decision_tone(d: &str) -> &'static str {
    match d {
        "say" | "do" => "ok",
        "hold" => "warn",
        _ => "muted",
    }
}

fn level_label(l: &str) -> &'static str {
    match l {
        "urgent" => "급함",
        "normal" => "보통",
        "low" => "낮음",
        _ => "",
    }
}

fn deliver_label(d: &str) -> &'static str {
    match d {
        "now" => "지금 보냄",
        "when_available" => "자리에 올 때 보냄",
        "briefing" => "다음 브리핑에 넣음",
        _ => "",
    }
}

/// 실제 전달(`live`)의 상태 이름. `None`은 그림자에서 남긴 생각(보내지 않음)이다.
/// 생각 로그 줄의 갈래 이름(결정 0078 A2-라).
fn thought_kind_label(mode: &str) -> &'static str {
    match mode {
        crate::ponder::SPEECH_MODE => "숙고가 건 말",
        th::GATE_MODE => "숙고의 문지기",
        _ => "생각 틱",
    }
}

pub(super) fn delivery_label(d: Option<&str>) -> &'static str {
    match d {
        None => "그림자(보내지 않음)",
        Some("pending") => "보낼 차례를 기다림",
        Some("sending") => "보내는 중",
        Some("briefing") => "다음 브리핑에 넣음",
        Some("sent") => "보냄",
        Some("quiet") => "확인해 보니 말하지 않음",
        Some("briefed") => "브리핑에 넣었음",
        Some("dropped") => "버림",
        Some("failed") => "실패",
        Some("running") => "하는 중",
        Some("done") => "해 둠",
        Some(_) => "모름",
    }
}

/// 라벨 키와 이름(화면의 단추).
pub const LABELS: [(&str, &str); 3] = [
    ("should_say", "말했어야 했다"),
    ("should_not", "안 했어야 했다"),
    ("ok", "괜찮다"),
];

fn label_text(l: &str) -> &'static str {
    LABELS.iter().find(|(k, _)| *k == l).map_or("", |(_, v)| v)
}

/// 문지기 줄의 라벨 이름(결정 0079 B4): 키는 [`LABELS`]와 같고 글만 "깨움"으로 읽는다.
pub const GATE_LABELS: [(&str, &str); 3] = [
    ("should_say", "깨웠어야 했다"),
    ("should_not", "깨울 일이 아니었다"),
    ("ok", "괜찮다"),
];

/// 줄의 갈래에 맞는 라벨 이름표(문지기 줄은 [`GATE_LABELS`]).
fn labels_for(mode: &str) -> &'static [(&'static str, &'static str); 3] {
    if mode == th::GATE_MODE {
        &GATE_LABELS
    } else {
        &LABELS
    }
}

fn label_text_for(mode: &str, l: &str) -> &'static str {
    labels_for(mode)
        .iter()
        .find(|(k, _)| *k == l)
        .map_or("", |(_, v)| v)
}

fn source_label(s: &str) -> &'static str {
    match s {
        sit::source::CONVERSATION => "대화",
        sit::source::RUN => "사람 없는 실행",
        sit::source::CALENDAR => "캘린더",
        sit::source::SIGNAL => "메일·신호",
        sit::source::THINK => "생각 틱",
        sit::source::STATE => "데몬(사용자 상태)",
        sit::source::PICKUP => "대화에서 주움",
        sit::source::PREP => "준비·하기",
        sit::source::EVENT => "데몬 소식·점검",
        sit::source::GOAL => "목표",
        _ => "기타",
    }
}

fn local(t: Option<DateTime<Utc>>, tz: Tz) -> Value {
    t.map_or(Value::Null, |t| {
        json!(t.with_timezone(&tz).format("%m-%d %H:%M").to_string())
    })
}

fn item(i: &SituationItem, tz: Tz, thoughts: &[Thought]) -> Value {
    let from: Vec<i64> = thoughts
        .iter()
        .filter(|t| {
            t.items
                .as_array()
                .is_some_and(|a| a.iter().any(|v| v.as_str() == Some(&i.id)))
        })
        .map(|t| t.id)
        .collect();
    json!({
        "id": i.id,
        "kind": i.kind,
        "kind_label": sit::kind_label(&i.kind),
        "summary": i.summary,
        "source_kind": i.source_kind,
        "source_label": source_label(&i.source_kind),
        "tainted": i.tainted,
        "links": i.links,
        "status": i.status,
        "status_label": match i.status.as_str() {
            "open" => "열림",
            "resolved" => "끝남",
            _ => "만료",
        },
        "updated": local(Some(i.updated_at), tz),
        "expires": local(i.expires_at, tz),
        "starts": local(i.starts_at, tz),
        "review": local(i.review_at, tz),
        "score": i.score,
        "thoughts": from,
        // 사용자 상태는 데몬이 쓰므로 닫는 단추를 두지 않는다.
        "closable": i.status == "open" && i.kind != sit::kind::USER_STATE,
        // 대화에서 주운 떡밥만 버린다(같은 글은 90일 동안 다시 줍지 않는다).
        "discardable": i.status == "open" && i.source_kind == sit::source::PICKUP,
    })
}

/// 모델 입력용으로 이스케이프한 글(`context::escape`)을 화면용으로 되돌린다. 화면은 글로만 넣으므로 안전하다.
fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn thought(t: &Thought, tz: Tz) -> Value {
    let candidates: Vec<Value> = t
        .candidates
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|c| {
            let scores: Vec<Value> = th::CRITERIA
                .iter()
                .enumerate()
                .map(|(i, (key, name))| {
                    let e = &c["eval"];
                    json!({
                        "key": key,
                        "label": name,
                        "score": e["scores"][i],
                        "say": e["why"][i][0],
                        "hold": e["why"][i][1],
                    })
                })
                .collect();
            json!({
                "text": c["text"],
                "stimulus": c["stimulus"],
                "said_before": c["said_before"],
                "score": c["score"],
                "rank": c["eval"]["rank"],
                "action": c["eval"]["action"],
                "action_label": c["eval"]["action"].as_str().map(decision_label),
                "evaluated": !c["eval"].is_null(),
                "scores": scores,
            })
        })
        .collect();
    // 발동 이유는 "종류: 글"로 저장된다. 화면에는 종류 이름(diff·time·state)을 뗀 글만 보인다.
    let reason_texts: Vec<String> = t
        .reasons
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(|r| {
                    unescape(
                        ["diff: ", "time: ", "state: "]
                            .iter()
                            .find_map(|p| r.strip_prefix(p))
                            .unwrap_or(r),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    json!({
        "id": t.id,
        "at": t.at.with_timezone(&tz).format("%m-%d %H:%M").to_string(),
        "mode": t.mode,
        // 줄의 갈래(결정 0078 A2-라): 숙고가 건 말, 문지기, 생각 틱.
        "kind_label": thought_kind_label(&t.mode),
        // 숙고가 건 말(그 줄만 글이 있다. 바깥 글에 닿은 실행이 쓴 글이라 글로만 보인다).
        "speech": t.speech,
        "reasons": t.reasons,
        "reason_texts": reason_texts,
        "diff": unescape(&t.diff),
        "user_state": t.user_state,
        "user_state_label": UserState::parse(&t.user_state).label(),
        "candidates": candidates,
        "decision": t.decision,
        "decision_label": decision_label(&t.decision),
        "decision_tone": decision_tone(&t.decision),
        "decision_reason": t.decision_reason,
        "level_label": t.level.as_deref().map(level_label),
        "deliver_label": t.deliver.as_deref().map(deliver_label),
        "score": t.score,
        "bonus": t.bonus,
        "items": t.items,
        "calls": t.calls,
        "cost_usd": t.cost_usd,
        "label": t.label,
        "label_text": t.label.as_deref().map(|l| label_text_for(&t.mode, l)),
        // 이 줄의 라벨 단추(결정 0079 B4: 문지기 줄은 "깨웠어야 했다 / 깨울 일이 아니었다 / 괜찮다").
        "labels": labels_for(&t.mode).iter().map(|(k, l)| json!({"value": k, "label": l})).collect::<Vec<_>>(),
        "delivery": t.delivery,
        "delivery_label": delivery_label(t.delivery.as_deref()),
        "delivered_at": local(t.delivered_at, tz),
        "delivery_note": t.delivery_note,
    })
}

fn params_json(p: &Params) -> Value {
    json!({
        "mode": p.mode.as_str(),
        "interval_minutes": p.interval_minutes,
        "w_urgency": p.weights[0],
        "w_gap": p.weights[1],
        "w_effect": p.weights[2],
        "w_relevance": p.weights[3],
        "theta_say": p.theta_say,
        "theta_urgent": p.theta_urgent,
        "theta_hold": p.theta_hold,
        // 숙고의 문지기 문턱(결정 0078 A2-라).
        "theta_wake": p.theta_wake,
        "daily_calls": p.daily_calls,
        "daily_cost_usd": p.daily_cost,
        "replace_signals": p.replace_signals,
        "pickup": p.pickup,
        "idle_prep": p.idle_prep,
        "daily_says": p.daily_says,
        "daily_dos": p.daily_dos,
    })
}

/// 화면의 `extra`.
pub fn extra(d: &ThinkingData) -> Value {
    let kinds: Vec<Value> = [
        sit::kind::USER_STATE,
        sit::kind::SCHEDULE,
        sit::kind::WAITING,
        sit::kind::OPEN_TOPIC,
        sit::kind::CONCERN,
    ]
    .iter()
    .map(|k| {
        let items: Vec<Value> = d
            .open
            .iter()
            .filter(|i| i.kind == *k)
            .map(|i| item(i, d.tz, &d.thoughts))
            .collect();
        json!({ "kind": k, "label": sit::kind_label(k), "items": items })
    })
    .collect();
    let replay = d.replay.as_ref().map(|r| {
        let rows: Vec<Value> = r
            .rows
            .iter()
            .map(|x| {
                json!({
                    "id": x.id,
                    "at": x.at.with_timezone(&d.tz).format("%m-%d %H:%M").to_string(),
                    "text": x.text,
                    "before": x.before,
                    "before_label": decision_label(&x.before),
                    "after": x.after,
                    "after_label": decision_label(&x.after),
                    "score_before": x.score_before,
                    "score_after": x.score_after,
                    "label_text": x.label.as_deref().map(label_text),
                })
            })
            .collect();
        json!({
            "params": params_json(&r.params),
            "rows": rows,
            "total": r.total,
            "changed": r.rows.len(),
            "labeled": r.labeled,
            "disagree_before": r.disagree_before,
            "disagree_after": r.disagree_after,
        })
    });
    let modes: Vec<Value> = [Mode::Shadow, Mode::Live, Mode::Off]
        .iter()
        .map(|m| json!({"value": m.as_str(), "label": mode_label(*m)}))
        .collect();
    json!({
        "view": "thinking",
        "mode": d.params.mode.as_str(),
        "mode_label": mode_label(d.params.mode),
        "modes": modes,
        "live_note": LIVE_NOTE,
        "signals": signals_json(&d.signals, d.tz),
        "prepared": d.prepared.as_ref().map(|p| json!({"date": p.date, "text": p.text})),
        "params": params_json(&d.params),
        "criteria": th::CRITERIA.iter().map(|(k, l)| json!({"key": k, "label": l})).collect::<Vec<_>>(),
        "labels": LABELS.iter().map(|(k, l)| json!({"value": k, "label": l})).collect::<Vec<_>>(),
        "today": {
            "ticks": d.today.ticks,
            "calls": d.today.calls,
            "cost_usd": d.today.cost_usd,
            "capped": d.today.alerted,
        },
        "user_state": {"state": d.state.as_str(), "label": d.state.label()},
        "kinds": kinds,
        "open_count": d.open.len(),
        "closed": d.closed.iter().map(|i| item(i, d.tz, &d.thoughts)).collect::<Vec<_>>(),
        "thoughts": d.thoughts.iter().map(|t| thought(t, d.tz)).collect::<Vec<_>>(),
        "replay": replay,
        "now": d.now.with_timezone(&d.tz).format("%Y-%m-%d %H:%M").to_string(),
        "limits": {
            "interval_minutes": [INTERVAL_RANGE.0, INTERVAL_RANGE.1],
            "weight": [WEIGHT_RANGE.0, WEIGHT_RANGE.1],
            "theta": [THETA_RANGE.0, THETA_RANGE.1],
            "daily_calls": [DAILY_CALLS_RANGE.0, DAILY_CALLS_RANGE.1],
            "daily_cost_usd": [DAILY_COST_RANGE.0, DAILY_COST_RANGE.1],
            "daily_says": [DAILY_SAYS_RANGE.0, DAILY_SAYS_RANGE.1],
            "daily_dos": [DAILY_DOS_RANGE.0, DAILY_DOS_RANGE.1],
        },
    })
}

fn tz(state: &AdminState) -> Tz {
    state.config.tz().unwrap_or(chrono_tz::Asia::Seoul)
}

/// `GET /thinking`. 질의에 값(`w_*`, `theta_*`)이 있으면 그 값으로 다시 계산한다.
pub async fn page(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Query(q): Query<BTreeMap<String, String>>,
) -> Response {
    let wanted: BTreeMap<String, String> = q
        .into_iter()
        .filter(|(k, v)| (k.starts_with("w_") || k.starts_with("theta_")) && !v.trim().is_empty())
        .collect();
    let mut data = {
        let store = state.store();
        load(
            &store,
            tz(&state),
            Utc::now(),
            (!wanted.is_empty()).then_some(&wanted),
        )
    };
    data.signals.presence_refused = state.discord.presence_refused();
    data.signals.owner_presence = state.discord.owner_presence();
    if let Some(g) = state.gateway.get() {
        let (pc, zone) = g.activity_now();
        data.signals.gateway = true;
        data.signals.pc = pc;
        data.signals.zone = zone;
    }
    show(&state, &headers, Page::Thinking, extra(&data)).await
}

#[derive(Deserialize)]
pub struct SettingsForm {
    csrf: String,
    mode: String,
    interval_minutes: String,
    w_urgency: String,
    w_gap: String,
    w_effect: String,
    w_relevance: String,
    theta_say: String,
    theta_urgent: String,
    theta_hold: String,
    daily_calls: String,
    #[serde(default)]
    daily_cost_usd: String,
    daily_says: String,
    daily_dos: String,
    /// 문지기의 문턱(결정 0078 A2-라). 비우면(폼에 칸이 없으면) 그대로 둔다.
    #[serde(default)]
    theta_wake: String,
    // 체크 칸: 켜면 값이 오고, 끄면 칸이 오지 않는다.
    #[serde(default)]
    replace_signals: Option<String>,
    #[serde(default)]
    pickup: Option<String>,
    #[serde(default)]
    idle_prep: Option<String>,
    #[serde(default)]
    discord_presence: Option<String>,
}

fn number(text: &str, name: &str, range: std::ops::RangeInclusive<f64>) -> Result<f64, String> {
    let v: f64 = text
        .trim()
        .parse()
        .map_err(|_| format!("{name}: 숫자가 아닙니다."))?;
    if !v.is_finite() || !range.contains(&v) {
        return Err(format!(
            "{name}: {}~{} 사이여야 합니다.",
            range.start(),
            range.end()
        ));
    }
    Ok(v)
}

/// 값 저장(소유자가 고른다). 재시작 없이 다음 틱부터. Discord 상태 받기를 바꿨으면 참(처리기가 다시 붙는다).
pub fn save_settings(store: &Store, f: &SettingsForm, now: DateTime<Utc>) -> Result<bool, String> {
    let mode = match f.mode.trim() {
        "off" => "off",
        "shadow" => "shadow",
        "live" => "live",
        _ => return Err("모드는 그림자, live, 꺼짐 가운데 하나입니다.".into()),
    };
    let w = (WEIGHT_RANGE.0..=WEIGHT_RANGE.1, "가중치");
    let theta = THETA_RANGE.0..=THETA_RANGE.1;
    let checked = [
        (
            keys::INTERVAL,
            number(
                &f.interval_minutes,
                "틱 간격(분)",
                INTERVAL_RANGE.0..=INTERVAL_RANGE.1,
            )?
            .round(),
        ),
        (keys::W_URGENCY, number(&f.w_urgency, w.1, w.0.clone())?),
        (keys::W_GAP, number(&f.w_gap, w.1, w.0.clone())?),
        (keys::W_EFFECT, number(&f.w_effect, w.1, w.0.clone())?),
        (keys::W_RELEVANCE, number(&f.w_relevance, w.1, w.0.clone())?),
        (
            keys::THETA_SAY,
            number(&f.theta_say, "말하기 임계값", theta.clone())?,
        ),
        (
            keys::THETA_URGENT,
            number(&f.theta_urgent, "급함 임계값", theta.clone())?,
        ),
        (
            keys::THETA_HOLD,
            number(&f.theta_hold, "보류 임계값", theta)?,
        ),
        (
            keys::DAILY_CALLS,
            number(
                &f.daily_calls,
                "하루 모델 호출",
                DAILY_CALLS_RANGE.0..=DAILY_CALLS_RANGE.1,
            )?
            .round(),
        ),
        (
            keys::DAILY_SAYS,
            number(
                &f.daily_says,
                "하루 말하기",
                DAILY_SAYS_RANGE.0..=DAILY_SAYS_RANGE.1,
            )?
            .round(),
        ),
        (
            keys::DAILY_DOS,
            number(
                &f.daily_dos,
                "하루 하기",
                DAILY_DOS_RANGE.0..=DAILY_DOS_RANGE.1,
            )?
            .round(),
        ),
    ];
    if checked[1..5].iter().all(|(_, v)| *v == 0.0) {
        return Err("가중치가 모두 0이면 점수를 낼 수 없습니다.".into());
    }
    let (say, urgent, hold) = (checked[5].1, checked[6].1, checked[7].1);
    if hold > say || say > urgent {
        return Err("임계값은 보류 ≤ 말하기 ≤ 급함 순서여야 합니다.".into());
    }
    let wake = match f.theta_wake.trim() {
        "" => None,
        t => Some(number(t, "깨움 임계값", THETA_RANGE.0..=THETA_RANGE.1)?),
    };
    let cost = match f.daily_cost_usd.trim() {
        "" => None,
        t => Some(number(
            t,
            "하루 비용(달러)",
            DAILY_COST_RANGE.0..=DAILY_COST_RANGE.1,
        )?),
    };
    store
        .set_setting(keys::MODE, mode, now)
        .map_err(|e| e.to_string())?;
    for (k, v) in checked {
        store
            .set_setting(k, &v.to_string(), now)
            .map_err(|e| e.to_string())?;
    }
    match cost {
        Some(c) => store.set_setting(keys::DAILY_COST, &c.to_string(), now),
        None => store.delete_setting(keys::DAILY_COST),
    }
    .map_err(|e| e.to_string())?;
    if let Some(w) = wake {
        store
            .set_setting(keys::THETA_WAKE, &w.to_string(), now)
            .map_err(|e| e.to_string())?;
    }
    // 플래그: 이벤트는 입력·떡밥 줍기·유휴 시간 준비는 모두 기본 켜짐이고 "off"일 때만 꺼진다.
    // 기본값과 같으면 설정을 지운다.
    let flags = [
        (
            keys::REPLACE_SIGNALS,
            f.replace_signals.is_none().then_some("off"),
        ),
        (keys::PICKUP, f.pickup.is_none().then_some("off")),
        (keys::IDLE_PREP, f.idle_prep.is_none().then_some("off")),
    ];
    for (k, v) in flags {
        match v {
            Some(v) => store.set_setting(k, v, now),
            None => store.delete_setting(k),
        }
        .map_err(|e| e.to_string())?;
    }
    // Discord 상태 받기(기본 꺼짐, "on"일 때만 켜진다).
    let presence = f.discord_presence.is_some();
    let presence_changed = presence != presence_on(store);
    if presence {
        store.set_setting(crate::discord_ctl::PRESENCE_KEY, "on", now)
    } else {
        store.delete_setting(crate::discord_ctl::PRESENCE_KEY)
    }
    .map_err(|e| e.to_string())?;
    let _ = store.add_activity(
        "thinking",
        &format!("생각 틱 값을 바꿨다(관리 페이지, 모드 {mode})"),
        None,
        now,
    );
    Ok(presence_changed)
}

pub async fn settings(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Form(f): Form<SettingsForm>,
) -> Response {
    let id = match authorize(&state, &headers, &f.csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let result = save_settings(&state.store(), &f, Utc::now());
    let (tone, text) = match result {
        Ok(false) => (
            Tone::Ok,
            "생각 틱 값을 저장했습니다. 다음 틱부터 적용됩니다.".to_owned(),
        ),
        // Discord 상태 받기를 바꿨다: 그 intent로 다시 붙는다.
        Ok(true) => match state.discord.retry_presence().await {
            Ok(()) => (
                Tone::Ok,
                "생각 틱 값을 저장했습니다. Discord 상태 받기를 바꿔 Discord에 다시 붙습니다."
                    .to_owned(),
            ),
            Err(e) => (
                Tone::Warn,
                format!("생각 틱 값을 저장했습니다. 다만 Discord에 다시 붙지 못했습니다: {e}"),
            ),
        },
        Err(e) => (Tone::Bad, e),
    };
    flash(&state, &id, tone, text);
    Redirect::to(Page::Thinking.path()).into_response()
}

#[derive(Deserialize)]
pub struct LabelForm {
    csrf: String,
    /// `should_say` | `should_not` | `ok` | 빈 값(떼기).
    #[serde(default)]
    label: String,
}

pub async fn label(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(tid): Path<i64>,
    Form(f): Form<LabelForm>,
) -> Response {
    let id = match authorize(&state, &headers, &f.csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let label = f.label.trim();
    let result = if label.is_empty() || LABELS.iter().any(|(k, _)| *k == label) {
        let chosen = (!label.is_empty()).then_some(label);
        match state.store().label_thought(tid, chosen, Utc::now()) {
            Ok(true) => Ok(match chosen {
                Some(l) => format!("생각 {tid}에 [{}]를 달았습니다.", label_text(l)),
                None => format!("생각 {tid}의 라벨을 뗐습니다."),
            }),
            Ok(false) => Err("없는 생각입니다.".to_owned()),
            Err(e) => Err(e.to_string()),
        }
    } else {
        Err("모르는 라벨입니다.".to_owned())
    };
    let (tone, text) = match result {
        Ok(t) => (Tone::Ok, t),
        Err(e) => (Tone::Bad, e),
    };
    flash(&state, &id, tone, text);
    Redirect::to(&format!("{}#thought-{tid}", Page::Thinking.path())).into_response()
}

/// 대화에서 주운 떡밥을 버린다(결정 0071 §7): 닫고, 같은 글을 90일 동안 다시 줍지 않게 적어 둔다.
pub fn discard_item(store: &Store, iid: &str, now: DateTime<Utc>) -> Result<SituationItem, String> {
    let item = store
        .situation_item(iid)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "없는 항목입니다.".to_owned())?;
    if item.source_kind != sit::source::PICKUP {
        return Err("대화에서 주운 항목만 버릴 수 있습니다.".into());
    }
    if item.status != "open" {
        return Err("이미 닫힌 항목입니다.".into());
    }
    let item = sit::resolve(store, iid, now)?;
    th::discard(store, &item.summary, now);
    let _ = store.add_activity(
        "situation",
        &crate::mask::global().mask(&format!(
            "주운 항목을 버림 {}(관리 페이지): {}",
            item.id, item.summary
        )),
        None,
        now,
    );
    Ok(item)
}

/// `POST /situation/{id}/discard`.
pub async fn discard(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(iid): Path<String>,
    Form(f): Form<CsrfForm>,
) -> Response {
    let id = match authorize(&state, &headers, &f.csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let result = discard_item(&state.store(), &iid, Utc::now());
    let (tone, text) = match result {
        Ok(_) => (
            Tone::Ok,
            "주운 항목을 버렸습니다. 같은 글은 90일 동안 다시 줍지 않습니다.".to_owned(),
        ),
        Err(e) => (Tone::Bad, format!("버리지 못했습니다: {e}")),
    };
    flash(&state, &id, tone, text);
    Redirect::to(Page::Thinking.path()).into_response()
}

/// 상황판 항목을 사람이 닫는다(사용자 상태는 빼고).
pub async fn resolve(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(iid): Path<String>,
    Form(f): Form<CsrfForm>,
) -> Response {
    let id = match authorize(&state, &headers, &f.csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let now = Utc::now();
    let result = {
        let store = state.store();
        match sit::resolve(&store, &iid, now) {
            Ok(item) => {
                let _ = store.add_activity(
                    "situation",
                    &crate::mask::global().mask(&format!(
                        "상황판에서 닫음 {}(관리 페이지): {}",
                        item.id, item.summary
                    )),
                    None,
                    now,
                );
                Ok("상황판 항목을 닫았습니다.".to_owned())
            }
            Err(e) => Err(format!("닫지 못했습니다: {e}")),
        }
    };
    let (tone, text) = match result {
        Ok(t) => (Tone::Ok, t),
        Err(e) => (Tone::Bad, e),
    };
    flash(&state, &id, tone, text);
    Redirect::to(Page::Thinking.path()).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form(mode: &str, say: &str, urgent: &str, hold: &str) -> SettingsForm {
        SettingsForm {
            csrf: String::new(),
            mode: mode.into(),
            interval_minutes: "10".into(),
            w_urgency: "1.5".into(),
            w_gap: "1".into(),
            w_effect: "1".into(),
            w_relevance: "1".into(),
            theta_say: say.into(),
            theta_urgent: urgent.into(),
            theta_hold: hold.into(),
            daily_calls: "100".into(),
            daily_cost_usd: String::new(),
            daily_says: "8".into(),
            daily_dos: "20".into(),
            theta_wake: String::new(),
            replace_signals: None,
            pickup: Some("on".into()),
            idle_prep: Some("on".into()),
            discord_presence: None,
        }
    }

    #[test]
    fn settings_are_checked_and_apply_without_restart() {
        let s = Store::open_in_memory().unwrap();
        let now = Utc::now();
        assert!(save_settings(&s, &form("loud", "3.5", "4.2", "2.5"), now).is_err());
        assert!(
            save_settings(&s, &form("shadow", "4.5", "4.2", "2.5"), now).is_err(),
            "순서"
        );
        assert!(save_settings(&s, &form("shadow", "x", "4.2", "2.5"), now).is_err());
        assert!(!save_settings(&s, &form("off", "3.2", "4.0", "2.0"), now).unwrap());
        let p = Params::load(&s);
        assert_eq!(p.mode, Mode::Off);
        assert_eq!(p.weights[0], 1.5);
        assert_eq!(p.theta_say, 3.2);
        assert_eq!(p.daily_calls, 100);
        assert_eq!(p.daily_cost, None);
        // 체크 칸이 오지 않은 "이벤트는 입력"은 꺼짐("off"로 저장), 기본값과 같은 플래그는 저장하지 않는다.
        assert_eq!(
            (p.replace_signals, p.pickup, p.idle_prep),
            (false, true, true)
        );
        assert_eq!((p.daily_says, p.daily_dos), (8, 20));
        assert_eq!(s.setting(keys::PICKUP).unwrap(), None);
        assert_eq!(
            s.setting(keys::REPLACE_SIGNALS).unwrap().as_deref(),
            Some("off")
        );

        // live와 플래그: 체크 칸이 오지 않으면 꺼짐이다.
        let mut f = form("live", "3.5", "4.2", "2.5");
        f.replace_signals = Some("on".into());
        f.pickup = None;
        f.idle_prep = None;
        f.daily_says = "3".into();
        f.daily_dos = "0".into();
        f.discord_presence = Some("on".into());
        assert!(save_settings(&s, &f, now).unwrap(), "상태 받기를 켰다");
        assert_eq!(
            s.setting(crate::discord_ctl::PRESENCE_KEY)
                .unwrap()
                .as_deref(),
            Some("on")
        );
        assert!(
            !save_settings(&s, &f, now).unwrap(),
            "그대로면 다시 붙지 않는다"
        );
        let p = Params::load(&s);
        assert_eq!(p.mode, Mode::Live);
        assert_eq!(
            (p.replace_signals, p.pickup, p.idle_prep),
            (true, false, false)
        );
        assert_eq!((p.daily_says, p.daily_dos), (3, 0));
        let mut f = form("shadow", "3.5", "4.2", "2.5");
        f.daily_says = "101".into();
        assert!(save_settings(&s, &f, now).is_err(), "하루 말하기 범위");
    }

    #[test]
    fn only_picked_up_items_are_discarded_and_remembered() {
        let s = Store::open_in_memory().unwrap();
        let now = Utc::now();
        for (id, source) in [
            ("sit-pick0001", sit::source::PICKUP),
            ("sit-conv0001", sit::source::CONVERSATION),
        ] {
            s.put_situation(
                &lucia_store::NewSituationItem {
                    id,
                    kind: sit::kind::OPEN_TOPIC,
                    summary: "다음 주 여행 숙소",
                    source_kind: source,
                    source_ref: Some(id),
                    ..lucia_store::NewSituationItem::default()
                },
                now,
            )
            .unwrap();
        }
        assert!(discard_item(&s, "sit-conv0001", now).is_err());
        assert!(discard_item(&s, "sit-none0001", now).is_err());
        discard_item(&s, "sit-pick0001", now).unwrap();
        assert_eq!(
            s.situation_item("sit-pick0001").unwrap().unwrap().status,
            "resolved"
        );
        assert_eq!(th::discarded(&s), vec!["다음 주 여행 숙소".to_owned()]);
        assert!(discard_item(&s, "sit-pick0001", now).is_err(), "이미 닫힘");
        let d = load(&s, chrono_tz::Asia::Seoul, now, None);
        let v = extra(&d);
        let topic = &v["kinds"][3]["items"][0];
        assert_eq!(topic["id"], "sit-conv0001");
        assert_eq!(topic["discardable"], false);
    }

    #[test]
    fn extra_links_items_to_thoughts_and_names_everything() {
        let s = Store::open_in_memory().unwrap();
        let now = Utc::now();
        let id = sit::new_id();
        s.put_situation(
            &lucia_store::NewSituationItem {
                id: &id,
                kind: sit::kind::WAITING,
                summary: "택배",
                source_kind: sit::source::CONVERSATION,
                ..lucia_store::NewSituationItem::default()
            },
            now,
        )
        .unwrap();
        let eval = json!({"scores": [3, 3, 3, 3], "why": [["a", "b"], ["", ""], ["", ""], ["", ""]], "rank": 1, "action": "say"});
        let tid = s
            .add_thought(
                &lucia_store::NewThought {
                    mode: "shadow",
                    reasons: json!(["diff: 1개"]),
                    candidates: json!([{"text": "택배가 늦다", "stimulus": [id], "said_before": false, "eval": eval, "score": 3.0}]),
                    decision: "hold",
                    decision_reason: "기준 미달",
                    score: Some(3.0),
                    items: json!([id]),
                    calls: 2,
                    ..lucia_store::NewThought::default()
                },
                now,
            )
            .unwrap();
        s.label_thought(tid, Some("should_say"), now).unwrap();
        let mut o = BTreeMap::new();
        o.insert("theta_say".to_owned(), "2.9".to_owned());
        let d = load(&s, chrono_tz::Asia::Seoul, now, Some(&o));
        let v = extra(&d);
        let waiting = &v["kinds"][2];
        assert_eq!(waiting["kind"], "waiting");
        assert_eq!(waiting["items"][0]["thoughts"], json!([tid]));
        assert_eq!(v["thoughts"][0]["decision_label"], "보류");
        assert_eq!(v["thoughts"][0]["label_text"], "말했어야 했다");
        assert_eq!(
            v["thoughts"][0]["candidates"][0]["scores"][0]["label"],
            "긴급성"
        );
        assert_eq!(v["replay"]["changed"], 1);
        assert_eq!(v["replay"]["rows"][0]["after_label"], "말하기");
        assert_eq!(
            (
                v["replay"]["disagree_before"].clone(),
                v["replay"]["disagree_after"].clone()
            ),
            (json!(1), json!(0))
        );
    }

    /// 문지기의 문턱(결정 0078 A2-라): 저장 폼에 칸이 오면 범위를 보고 저장하고, 비면 그대로 둔다. 화면 값과 다시
    /// 계산에도 실린다. 숙고가 건 말은 이름표와 글(`speech`)로 보이고 다시 계산에서 빠진다.
    #[test]
    fn theta_wake_is_saved_and_ponder_speeches_are_named() {
        let s = Store::open_in_memory().unwrap();
        let now = Utc::now();
        let mut f = form("live", "4", "5", "2.5");
        f.theta_wake = "3.5".into();
        save_settings(&s, &f, now).unwrap();
        assert!((Params::load(&s).theta_wake - 3.5).abs() < 1e-9);
        f.theta_wake = String::new();
        save_settings(&s, &f, now).unwrap();
        assert!(
            (Params::load(&s).theta_wake - 3.5).abs() < 1e-9,
            "비면 그대로"
        );
        f.theta_wake = "7".into();
        assert!(save_settings(&s, &f, now).is_err());
        assert!((Params::load(&s).theta_wake - 3.5).abs() < 1e-9);
        let id = s
            .add_thought(
                &lucia_store::NewThought {
                    mode: crate::ponder::SPEECH_MODE,
                    decision: "say",
                    candidates: json!([]),
                    speech: Some("과제 마감이 내일이야"),
                    delivery: Some("pending"),
                    ..lucia_store::NewThought::default()
                },
                now,
            )
            .unwrap();
        s.label_thought(id, Some("ok"), now).unwrap();
        let mut o = BTreeMap::new();
        o.insert("theta_wake".to_owned(), "2.5".to_owned());
        let v = extra(&load(&s, chrono_tz::Asia::Seoul, now, Some(&o)));
        assert_eq!(v["params"]["theta_wake"], json!(3.5));
        assert_eq!(v["replay"]["params"]["theta_wake"], json!(2.5));
        assert_eq!(
            v["replay"]["total"], 0,
            "숙고가 건 말은 다시 계산하지 않는다"
        );
        let row = &v["thoughts"][0];
        assert_eq!(row["kind_label"], "숙고가 건 말");
        assert_eq!(row["speech"], "과제 마감이 내일이야");
        assert_eq!(row["delivery_label"], "보낼 차례를 기다림");
        assert_eq!(row["labels"][0]["label"], "말했어야 했다");
    }

    /// 결정 0079 B4: 문지기 줄의 라벨 단추 글은 "깨웠어야 했다 / 깨울 일이 아니었다 / 괜찮다"(키는 그대로).
    #[test]
    fn gate_rows_carry_wake_label_texts() {
        let s = Store::open_in_memory().unwrap();
        let now = Utc::now();
        let id = s
            .add_thought(
                &lucia_store::NewThought {
                    mode: th::GATE_MODE,
                    decision: "silent",
                    candidates: json!([]),
                    ..lucia_store::NewThought::default()
                },
                now,
            )
            .unwrap();
        s.label_thought(id, Some("should_not"), now).unwrap();
        let v = extra(&load(&s, chrono_tz::Asia::Seoul, now, None));
        let row = &v["thoughts"][0];
        let labels: Vec<(&str, &str)> = row["labels"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| (l["value"].as_str().unwrap(), l["label"].as_str().unwrap()))
            .collect();
        assert_eq!(
            labels,
            [
                ("should_say", "깨웠어야 했다"),
                ("should_not", "깨울 일이 아니었다"),
                ("ok", "괜찮다")
            ]
        );
        assert_eq!(row["label_text"], "깨울 일이 아니었다");
        assert_eq!(
            v["labels"][0]["label"], "말했어야 했다",
            "전역 목록은 그대로"
        );
    }
}
