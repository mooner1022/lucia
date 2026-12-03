//! 관리 화면 "자율"의 "묻기"(결정 0078 A3): 오늘 올린 확인 카드 수와 상한, 기다리는 묻기(미룬 것 포함), 거절한 것,
//! 카드 예산. 자료는 `extra.asks`, 판단과 쓰기는 `crate::asks`.
//!
//! - 기다리는 묻기는 여기서 바로 답한다([이번만] / [앞으로 …] / [안 됨]). 답은 승인 데스크가 카드 단추와 같은 길로
//!   한다(`crate::asks::Decider`). 미룬 것(카드가 아직 없는 것)도 같다.
//! - 거절한 것은 [지우기]로 다시 물어도 되게 한다. 줄은 남는다(꿈의 평가 재료).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Redirect, Response};
use chrono::{DateTime, Duration, Utc};
use chrono_tz::Tz;
use lucia_store::{Approval, AskCard, AskRefusal, Store};
use serde::Deserialize;
use serde_json::{Value, json};

use super::snapshot::{Page, Tone};
use super::{AdminState, CsrfForm, authorize, flash};
use crate::asks::{self, Verb};
use crate::bounds::{Bounds, Item};

/// 보이는 거절 줄 수.
const REFUSALS_SHOWN: usize = 50;

/// 기다리는 묻기 하나.
pub struct PendingAsk {
    pub approval: Approval,
    pub card: AskCard,
}

/// "묻기" 구역에 보일 것.
pub struct AsksData {
    pub now: DateTime<Utc>,
    /// 오늘(데몬 시간대 자정부터) 올린 확인 카드 수.
    pub today: usize,
    pub per_day: usize,
    pub per_run: usize,
    /// 기다리는 묻기(미룬 것 포함), 청한 때 순서로.
    pub pending: Vec<PendingAsk>,
    /// 최근 거절(지운 것 포함), 최근 것부터.
    pub refusals: Vec<AskRefusal>,
}

pub fn load(store: &Store, tz: Tz, now: DateTime<Utc>) -> AsksData {
    let pending = store
        .asks_pending()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|card| {
            let approval = store.approval(&card.approval_id).ok().flatten()?;
            Some(PendingAsk { approval, card })
        })
        .collect();
    AsksData {
        now,
        today: asks::today_count(store, tz, now),
        per_day: asks::per_day(store),
        per_run: asks::per_run(store),
        pending,
        refusals: store.ask_refusals(REFUSALS_SHOWN).unwrap_or_default(),
    }
}

/// 기다리는 묻기 한 줄의 계기: 카드에 적어 둔 것, 없으면 청한 실행 id에서.
fn cause(a: &Approval) -> String {
    a.payload["cause"]
        .as_str()
        .filter(|c| !c.is_empty())
        .map(str::to_owned)
        .or_else(|| a.run_id.as_deref().map(crate::bounds::cause_of))
        .unwrap_or_default()
}

/// [앞으로 …] 단추의 이름과 글(없으면 `None`).
fn always(
    a: &Approval,
    card: &AskCard,
    bounds: &Bounds,
    strict: bool,
) -> Option<(&'static str, String)> {
    match a.kind.as_str() {
        asks::KIND_BOUNDS_ASK => {
            // 구역과 이어진 카드(구역 만들기, 구역 안의 실행)는 카드에 고정한 글대로(결정 0078 A4).
            if let Some(note) = crate::bounds::zones::card_widen(&a.payload) {
                return note.map(|note| ("앞으로 이런 건 알아서", note));
            }
            let item = Item::parse(&card.item)?;
            asks::widen_offer(bounds, strict, item, card.tainted)
                .map(|note| ("앞으로 이런 건 알아서", note))
        }
        crate::delegation::KIND_SITE_EGRESS => Some((
            "이 사이트 계속 허용",
            "앞으로 사람 없이 이 사이트를 읽습니다(로그인·폼 제출은 포함하지 않습니다). 관리 화면 브라우저의 \"사이트 위임\"에서 거둘 수 있습니다.".to_owned(),
        )),
        _ => None,
    }
}

pub fn extra(d: &AsksData, bounds: &Bounds, strict: bool, tz: Tz) -> Value {
    let local = |t: DateTime<Utc>| t.with_timezone(&tz).format("%m-%d %H:%M").to_string();
    let mask = crate::mask::global();
    let pending: Vec<Value> = d
        .pending
        .iter()
        .map(|p| {
            let (a, c) = (&p.approval, &p.card);
            let (state, state_label, state_tone) = if c.deferred() {
                ("deferred", "미룸(카드 예산을 넘음)", Tone::Muted)
            } else if a.card_ref.is_some() {
                ("posted", "카드로 물음", Tone::Info)
            } else {
                (
                    "waiting",
                    "카드를 올릴 차례(방해 금지 시간이면 끝난 뒤)",
                    Tone::Muted,
                )
            };
            let always = always(a, c, bounds, strict);
            json!({
                "id": a.id,
                "kind_label": asks::kind_label(&a.kind),
                "summary": mask.mask(&a.summary),
                "what": asks::item_label(&c.item),
                "cause": cause(a),
                "at": local(a.requested_at),
                "expires": local(a.expires_at),
                "state": state,
                "state_label": state_label,
                "state_tone": state_tone,
                "tainted": c.tainted,
                "tainted_note": if c.tainted { asks::TAINTED_NOTE } else { "" },
                "once_label": "이번만",
                "deny_label": "안 됨",
                "always": always.is_some(),
                "always_label": always.as_ref().map_or("", |x| x.0),
                "always_note": always.map(|x| x.1).unwrap_or_default(),
            })
        })
        .collect();
    let refusals: Vec<Value> = d
        .refusals
        .iter()
        .map(|r| {
            let until = r.at + Duration::days(asks::REFUSAL_DAYS);
            let active = r.cleared_at.is_none() && until > d.now;
            let state_label = match r.cleared_at {
                Some(t) => format!("{} 지움(다시 물어도 됨)", local(t)),
                None if active => format!("{}까지 다시 묻지 않음", local(until)),
                None => "기간 지남(다시 물어도 됨)".to_owned(),
            };
            json!({
                "id": r.id,
                "at": local(r.at),
                "what": asks::item_label(&r.item),
                "tool": r.tool,
                "summary": mask.mask(&r.summary),
                "until": local(until),
                "active": active,
                "state_label": state_label,
                "can_clear": active,
            })
        })
        .collect();
    let deferred = d.pending.iter().filter(|p| p.card.deferred()).count();
    json!({
        "today": d.today,
        "per_day": d.per_day,
        "per_run": d.per_run,
        "today_label": format!("오늘 {}장 / 하루 {}장", d.today, d.per_day),
        "left": d.today < d.per_day,
        "deferred_count": deferred,
        "pending": pending,
        "refusals": refusals,
        "refusal_days": asks::REFUSAL_DAYS,
        "form": {
            "per_run": d.per_run.to_string(),
            "per_day": d.per_day.to_string(),
            "per_run_min": asks::PER_RUN_RANGE.0,
            "per_run_max": asks::PER_RUN_RANGE.1,
            "per_day_min": asks::PER_DAY_RANGE.0,
            "per_day_max": asks::PER_DAY_RANGE.1,
            "per_run_help": format!(
                "실행(작업) 하나가 올릴 수 있는 확인 카드 수({}~{}장, 기본 {}장).",
                asks::PER_RUN_RANGE.0,
                asks::PER_RUN_RANGE.1,
                asks::DEFAULT_PER_RUN
            ),
            "per_day_help": format!(
                "하루에 올릴 수 있는 확인 카드 수({}~{}장, 기본 {}장). 넘으면 미뤘다가 다음 날 오래된 것부터 올립니다.",
                asks::PER_DAY_RANGE.0,
                asks::PER_DAY_RANGE.1,
                asks::DEFAULT_PER_DAY
            ),
        },
    })
}

/// 어디서 바꿨나(활동 기록에 적는다).
const BY: &str = "관리 화면";

fn back() -> Response {
    Redirect::to(Page::Autonomy.path()).into_response()
}

/// 기다리는 묻기 하나에 답한다(승인 데스크가 카드 단추와 같은 길로 한다).
async fn answer(
    state: &AdminState,
    headers: &HeaderMap,
    id: &str,
    csrf: &str,
    verb: Verb,
) -> Response {
    let sid = match authorize(state, headers, csrf) {
        Ok(sid) => sid,
        Err(r) => return r.into_response(),
    };
    let known = state.store().ask_card(id.trim()).ok().flatten().is_some();
    let (tone, text) = match (known, state.asks.get()) {
        (false, _) => (Tone::Bad, "기다리는 묻기가 아닙니다.".to_owned()),
        (true, None) => (
            Tone::Bad,
            "이 데몬에서는 여기서 답할 수 없습니다(카드에서 답해 주세요).".to_owned(),
        ),
        (true, Some(desk)) => match desk.decide(id.trim(), verb).await {
            Ok(done) => {
                tracing::info!(id, ?verb, "관리: 묻기에 답함");
                (Tone::Ok, done)
            }
            Err(why) => (Tone::Bad, format!("답하지 못했습니다: {why}.")),
        },
    };
    flash(state, &sid, tone, text);
    back()
}

/// `POST /autonomy/asks/{id}/once`: [이번만].
pub async fn once(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Form(f): Form<CsrfForm>,
) -> Response {
    answer(&state, &headers, &id, &f.csrf, Verb::Once).await
}

/// `POST /autonomy/asks/{id}/always`: [앞으로 이런 건 알아서] / [이 사이트 계속 허용].
pub async fn always_answer(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Form(f): Form<CsrfForm>,
) -> Response {
    answer(&state, &headers, &id, &f.csrf, Verb::Always).await
}

/// `POST /autonomy/asks/{id}/deny`: [안 됨].
pub async fn deny(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Form(f): Form<CsrfForm>,
) -> Response {
    answer(&state, &headers, &id, &f.csrf, Verb::Deny).await
}

/// `POST /autonomy/asks/refusals/{id}/clear`: 거절을 지운다(다시 물어도 된다, 줄은 남는다).
pub async fn clear_refusal(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(row): Path<i64>,
    Form(f): Form<CsrfForm>,
) -> Response {
    let sid = match authorize(&state, &headers, &f.csrf) {
        Ok(sid) => sid,
        Err(r) => return r.into_response(),
    };
    let now = Utc::now();
    let (tone, text) = {
        let store = state.store();
        match store.clear_ask_refusal(row, now) {
            Ok(true) => {
                let what = store
                    .ask_refusal(row)
                    .ok()
                    .flatten()
                    .map(|r| asks::item_label(&r.item))
                    .unwrap_or_default();
                let _ = store.add_activity(
                    "ask_refusal_cleared",
                    &format!("거절을 지움 #{row}({what}): {BY}"),
                    None,
                    now,
                );
                tracing::info!(row, "관리: 거절 지움");
                (
                    Tone::Ok,
                    format!("거절을 지웠습니다: {what}. 다시 물어도 됩니다."),
                )
            }
            Ok(false) => (Tone::Info, "이미 지웠거나 없는 거절입니다.".to_owned()),
            Err(e) => (Tone::Bad, format!("지우지 못했습니다: {e}.")),
        }
    };
    flash(&state, &sid, tone, text);
    back()
}

#[derive(Deserialize)]
pub struct LimitsForm {
    csrf: String,
    #[serde(default)]
    per_run: String,
    #[serde(default)]
    per_day: String,
}

/// `POST /autonomy/asks/budget`: 카드 예산(실행 하나, 하루). 비운 칸은 기본값.
pub async fn budget(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Form(f): Form<LimitsForm>,
) -> Response {
    let sid = match authorize(&state, &headers, &f.csrf) {
        Ok(sid) => sid,
        Err(r) => return r.into_response(),
    };
    let parse = |raw: &str, default: usize| -> Option<usize> {
        let raw = raw.trim();
        if raw.is_empty() {
            Some(default)
        } else {
            raw.parse::<usize>().ok()
        }
    };
    let (Some(per_run), Some(per_day)) = (
        parse(&f.per_run, asks::DEFAULT_PER_RUN),
        parse(&f.per_day, asks::DEFAULT_PER_DAY),
    ) else {
        flash(&state, &sid, Tone::Bad, "카드 수는 숫자로 적습니다.".into());
        return back();
    };
    let changed = asks::set_limits(&state.store(), per_run, per_day, BY, Utc::now());
    let (tone, text) = match changed {
        Ok(true) => {
            tracing::info!(per_run, per_day, "관리: 카드 예산 고침");
            (
                Tone::Ok,
                format!("카드 예산을 실행 하나에 {per_run}장, 하루 {per_day}장으로 정했습니다."),
            )
        }
        Ok(false) => (Tone::Ok, "이미 그 예산입니다.".to_owned()),
        Err(why) => (Tone::Bad, format!("바꾸지 못했습니다: {why}.")),
    };
    flash(&state, &sid, tone, text);
    back()
}

/// 시험 데이터(화면 fixture). 꼴은 의제의 꼴을 따른다: 막 설치함은 비어 있고, 몇 개는 카드로 물은 것·미룬 것, 외부 글은
/// 외부 글을 읽은 실행이 청한 것과 위임 밖 사이트, 많음은 한도 가까이와 거절 여럿, 닫힌 것만은 거절만.
#[cfg(test)]
pub fn sample(
    now: DateTime<Utc>,
    shape: super::bounds::AgendaShape,
    text: &dyn Fn(&str, &str) -> String,
) -> AsksData {
    use super::bounds::AgendaShape;
    let ago = |m: i64| now - Duration::minutes(m);
    #[allow(clippy::too_many_arguments)]
    let ask = |n: usize,
               kind: &str,
               item: Item,
               key: &str,
               summary: String,
               run: &str,
               tainted: bool,
               deferred: bool,
               posted: bool| {
        let id = format!("ask{n:04}aa11bb22cc33dd44ee55ff66");
        let at = ago(30 + 9 * n as i64);
        PendingAsk {
            approval: Approval {
                id: id.clone(),
                kind: kind.to_owned(),
                payload: json!({"cause": crate::bounds::cause_of(run)}),
                summary,
                status: lucia_store::ApprovalStatus::Pending,
                requested_at: at,
                expires_at: if deferred {
                    at + Duration::days(asks::DEFERRED_DAYS)
                } else {
                    at + Duration::hours(crate::delegation::UNATTENDED_CARD_HOURS)
                },
                decided_at: None,
                run_id: Some(run.to_owned()),
                conversation: posted.then(|| "discord:1".to_owned()),
                card_ref: posted.then(|| format!("m-{n}")),
                result: None,
                auto: false,
            },
            card: AskCard {
                approval_id: id,
                item: item.id().to_owned(),
                key: key.to_owned(),
                tool: kind.to_owned(),
                scope: run.to_owned(),
                run_id: Some(run.to_owned()),
                tainted,
                asked_at: (!deferred).then_some(at),
                deferred_at: deferred.then_some(at),
                reported_at: None,
            },
        }
    };
    let refusal =
        |n: i64, item: Item, key: &str, summary: String, days: i64, cleared: bool| AskRefusal {
            id: n,
            at: now - Duration::days(days),
            item: item.id().to_owned(),
            tool: item.id().to_owned(),
            key: key.to_owned(),
            summary,
            run_id: Some(format!("briefing-{n}")),
            card_id: Some(format!("ask{n:04}")),
            cleared_at: cleared.then(|| now - Duration::days(days) + Duration::hours(3)),
        };
    let goal = || {
        ask(
            1,
            asks::KIND_BOUNDS_ASK,
            Item::GoalCreate,
            "원서 제출",
            text("ask-goal", "목표 만들기: 12월 원서 제출 챙기기"),
            "briefing-1",
            false,
            false,
            true,
        )
    };
    let note = || {
        ask(
            2,
            asks::KIND_BOUNDS_ASK,
            Item::MemorySelf,
            "me",
            text("ask-memory-self", "기억 ‘나’ 갈래 쓰기: 아침 운동을 시작함"),
            "think-do-3",
            false,
            true,
            false,
        )
    };
    let refused = || {
        refusal(
            1,
            Item::GoalCreate,
            "중고 거래",
            text("refusal-goal", "목표 만들기: 중고 노트북 팔기"),
            2,
            false,
        )
    };
    let (pending, refusals, today) = match shape {
        AgendaShape::Empty => (Vec::new(), Vec::new(), 0),
        AgendaShape::Few => (vec![goal(), note()], vec![refused()], 3),
        AgendaShape::External => (
            vec![
                ask(
                    3,
                    asks::KIND_BOUNDS_ASK,
                    Item::Upkeep,
                    "followup",
                    text(
                        "ask-followup",
                        "후속 조치 등록: 택배사 메일의 링크로 반품 신청",
                    ),
                    "signal-4",
                    true,
                    false,
                    true,
                ),
                ask(
                    4,
                    crate::delegation::KIND_SITE_EGRESS,
                    Item::BrowseOther,
                    "parcel.example.com",
                    text("ask-egress", "사이트 열기 → parcel.example.com"),
                    "briefing-5",
                    true,
                    false,
                    true,
                ),
                ask(
                    5,
                    crate::approvals::KIND_HELD_WRITE,
                    Item::MemoryTopic,
                    "parcel",
                    text("ask-held", "보류: 기억 [[parcel]](지시문처럼 보이는 글)"),
                    "signal-6",
                    true,
                    false,
                    false,
                ),
            ],
            vec![refused()],
            4,
        ),
        AgendaShape::Many => {
            let mut pending = vec![goal(), note()];
            for n in 6..18 {
                pending.push(ask(
                    n,
                    asks::KIND_BOUNDS_ASK,
                    if n % 2 == 0 {
                        Item::SkillSave
                    } else {
                        Item::GoalCreate
                    },
                    &format!("key-{n}"),
                    text(
                        &format!("ask-many-{n}"),
                        &format!("청한 일 {n}: 스킬 저장 또는 목표 만들기"),
                    ),
                    &format!("task-ab{n:02}"),
                    n % 5 == 0,
                    n > 9,
                    n <= 9,
                ));
            }
            let refusals = (1..=12)
                .map(|n| {
                    refusal(
                        n,
                        Item::ALL[(n as usize) % Item::ALL.len()],
                        &format!("key-{n}"),
                        text(&format!("refusal-{n}"), &format!("거절한 일 {n}")),
                        n * 3,
                        n % 4 == 0,
                    )
                })
                .collect();
            (pending, refusals, 10)
        }
        AgendaShape::ClosedOnly => (
            Vec::new(),
            vec![
                refused(),
                refusal(
                    2,
                    Item::SkillSave,
                    "가격 비교",
                    text("refusal-skill", "스킬 저장: 가격 비교 절차"),
                    5,
                    true,
                ),
                refusal(
                    3,
                    Item::BrowseOther,
                    "ads.example.com",
                    text("refusal-egress", "사이트 열기 → ads.example.com"),
                    40,
                    false,
                ),
            ],
            0,
        ),
    };
    AsksData {
        now,
        today,
        per_day: asks::DEFAULT_PER_DAY,
        per_run: asks::DEFAULT_PER_RUN,
        pending,
        refusals,
    }
}

#[cfg(test)]
mod tests {
    use super::super::bounds::AgendaShape;
    use super::*;

    fn plain(_: &str, s: &str) -> String {
        s.to_owned()
    }

    #[test]
    fn the_asks_section_shows_pending_deferred_and_refused_cards() {
        let now: DateTime<Utc> = "2026-12-02T03:00:00Z".parse().unwrap();
        let tz = chrono_tz::Asia::Seoul;
        let bounds = Bounds::default();
        let x = extra(&sample(now, AgendaShape::Few, &plain), &bounds, false, tz);
        assert_eq!(x["today_label"], "오늘 3장 / 하루 10장");
        assert_eq!(x["left"], true);
        assert_eq!(x["deferred_count"], 1);
        let pending = x["pending"].as_array().unwrap();
        assert_eq!(pending.len(), 2);
        // 균형 묶음에서 목표 만들기는 하고 알림이라 넓힐 것이 없다. '나' 갈래 쓰기는 묻기이고 하고 알림까지 열 수 있다.
        assert_eq!(pending[0]["what"], "목표 만들기");
        assert_eq!(pending[0]["state"], "posted");
        assert_eq!(pending[0]["always"], false);
        assert_eq!(pending[0]["cause"], "아침 브리핑");
        assert_eq!(pending[1]["state"], "deferred");
        assert_eq!(pending[1]["always"], true);
        assert_eq!(pending[1]["always_label"], "앞으로 이런 건 알아서");
        assert!(
            pending[1]["always_note"]
                .as_str()
                .unwrap()
                .contains("‘기억 ‘나’ 갈래 쓰기’은(는) 묻지 않고 하고")
        );
        // 엄격 모드에서는 넓히지 않는다.
        let x = extra(&sample(now, AgendaShape::Few, &plain), &bounds, true, tz);
        assert_eq!(x["pending"][1]["always"], false);
        let refusals = x["refusals"].as_array().unwrap();
        assert_eq!(refusals[0]["active"], true);
        assert_eq!(refusals[0]["can_clear"], true);
        assert!(
            refusals[0]["state_label"]
                .as_str()
                .unwrap()
                .contains("까지 다시 묻지 않음")
        );
        // 외부 글을 읽은 실행이 청한 것: 넓히지 않고 한 줄을 붙인다. 위임 밖 사이트는 "이 사이트 계속 허용".
        let x = extra(
            &sample(now, AgendaShape::External, &plain),
            &bounds,
            false,
            tz,
        );
        let pending = x["pending"].as_array().unwrap();
        assert_eq!(pending[0]["tainted_note"], asks::TAINTED_NOTE);
        assert_eq!(pending[0]["always"], false);
        assert_eq!(pending[1]["always_label"], "이 사이트 계속 허용");
        assert_eq!(pending[1]["kind_label"], "사이트 열기");
        assert_eq!(pending[2]["always"], false);
        // 지운 거절과 기간이 지난 거절은 지울 것이 없다.
        let x = extra(
            &sample(now, AgendaShape::ClosedOnly, &plain),
            &bounds,
            false,
            tz,
        );
        let refusals = x["refusals"].as_array().unwrap();
        assert_eq!(refusals.len(), 3);
        assert_eq!(refusals[1]["can_clear"], false);
        assert!(
            refusals[1]["state_label"]
                .as_str()
                .unwrap()
                .contains("지움")
        );
        assert_eq!(refusals[2]["can_clear"], false);
        assert!(
            refusals[2]["state_label"]
                .as_str()
                .unwrap()
                .contains("기간 지남")
        );
        let x = extra(&sample(now, AgendaShape::Many, &plain), &bounds, false, tz);
        assert_eq!(x["left"], false);
        assert!(x["pending"].as_array().unwrap().len() >= 10);
        let x = extra(&sample(now, AgendaShape::Empty, &plain), &bounds, false, tz);
        assert!(x["pending"].as_array().unwrap().is_empty());
        assert_eq!(x["form"]["per_run"], "5");
        assert_eq!(x["form"]["per_day_max"], 50);
    }
}
