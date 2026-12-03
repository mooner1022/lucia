//! 관리 화면 "자율"의 "맡은 구역"과 자동 좁히기(결정 0078 A4 6절).
//!
//! - `extra.zones`: 구역마다 이름·목적·관심사·점검 주기·다음 점검·최근 기록·지난 7일 건수·덮어쓰기·자동으로 좁힌 표시와
//!   덮어쓰기 고치기 폼의 선택지(항목마다 "틀대로"와 전역보다 넓은 수준만). 이름·선택지·확인 문구는 여기서 싣는다.
//! - `extra.narrow`: 자동 좁히기 설정과 폼 값. 틀 항목 줄의 "자동으로 좁힘" 글과 장부 줄의 구역 이름은 [`narrowed_label`]·
//!   [`zone_name`]으로 `admin/bounds.rs`가 싣는다.
//! - 폼: 만들기(`POST /autonomy/zones`), 덮어쓰기(`POST /autonomy/zones/{id}/overrides`), 그만 맡기기(`…/close`), 지금
//!   점검(`…/review`), 좁히기 설정(`POST /autonomy/narrow`). 모두 로그인과 CSRF를 보고, 사용자가 한 일이라 장부에 적지
//!   않고 활동 기록에 남긴다.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Redirect, Response};
use chrono::{DateTime, Duration, Utc};
use chrono_tz::Tz;
use lucia_store::{Goal, GoalKind, GoalLog, GoalStatus, Store};
use serde::Deserialize;
use serde_json::{Value, json};

use super::snapshot::{Page, Tone};
use super::{AdminState, CsrfForm, authorize, flash};
use crate::bounds::narrow::{self, Mark, Settings};
use crate::bounds::{Bounds, Item, Kind, Level, zones};

/// 구역마다 보이는 최근 기록 수.
const LOG_SHOWN: usize = 5;
/// 건수를 세는 기간(일).
const COUNT_DAYS: i64 = 7;
/// 어디서 바꿨나.
const BY: &str = "관리 화면";

/// 구역 하나.
pub struct ZoneRow {
    pub goal: Goal,
    pub log: Vec<GoalLog>,
    /// 지난 7일 묻지 않고 한 쓰기와 되돌림.
    pub done: i64,
    pub undone: i64,
}

/// 화면에 보일 것.
pub struct ZonesData {
    /// 열린 구역(최근 것부터).
    pub zones: Vec<ZoneRow>,
    /// 열린 목표·구역 수(함께 센다).
    pub open_goals: usize,
    pub narrow: Settings,
    pub marks: BTreeMap<Item, Mark>,
    /// 목표·구역 id → 이름(장부 줄의 구역 이름).
    pub titles: HashMap<String, String>,
    /// 자율 멈춤이 걸려 있다(덮어쓰기를 쓰지 않는다).
    pub paused: bool,
}

pub fn load(store: &Store, now: DateTime<Utc>) -> ZonesData {
    let goals = store.goals(true).unwrap_or_default();
    let counts: HashMap<String, (i64, i64)> = store
        .autonomy_counts_by_goal_since(now - Duration::days(COUNT_DAYS))
        .unwrap_or_default()
        .into_iter()
        .map(|c| (c.goal, (c.done, c.undone)))
        .collect();
    let zones = goals
        .iter()
        .filter(|g| g.kind == GoalKind::Zone && g.status.open())
        .map(|g| {
            let (done, undone) = counts.get(&g.id).copied().unwrap_or((0, 0));
            ZoneRow {
                goal: g.clone(),
                log: store.goal_log(&g.id, LOG_SHOWN).unwrap_or_default(),
                done,
                undone,
            }
        })
        .collect();
    ZonesData {
        zones,
        open_goals: goals.iter().filter(|g| g.status.open()).count(),
        narrow: narrow::settings(store),
        marks: narrow::marks(store),
        titles: goals
            .iter()
            .filter(|g| g.kind == GoalKind::Zone)
            .map(|g| (g.id.clone(), g.title.clone()))
            .collect(),
        paused: crate::bounds::paused(store),
    }
}

fn local(t: DateTime<Utc>, tz: Tz) -> String {
    t.with_timezone(&tz).format("%m-%d %H:%M").to_string()
}

fn item_label(item: Item) -> String {
    let spec = item.spec();
    format!("{} {}", spec.area, spec.action)
}

fn level_label(id: &str) -> String {
    Level::parse(id).map_or_else(|| id.to_owned(), |l| l.label().to_owned())
}

/// 틀 항목 줄의 "자동으로 좁힘" 글(전역에서 좁힌 것, 아직 표시가 남은 것만). 없으면 `None`.
pub fn narrowed_label(d: &ZonesData, item: Item, tz: Tz) -> Option<String> {
    let m = d
        .marks
        .get(&item)
        .filter(|m| m.shown() && m.zone.is_none())?;
    Some(format!(
        "자동으로 좁힘: {}, 되돌림 {}번({} → {})",
        local(m.at, tz),
        m.undos,
        level_label(&m.from),
        level_label(&m.to)
    ))
}

/// 장부 줄의 구역 이름(구역 안에서 한 쓰기만).
pub fn zone_name(d: &ZonesData, goal: Option<&str>) -> Option<String> {
    goal.and_then(|g| d.titles.get(g)).cloned()
}

/// 덮어쓰기 고치기 폼의 줄: 전역보다 넓힐 수 있는 항목만. 선택지는 "틀대로"와 전역보다 넓은 수준.
fn override_form(bounds: &Bounds, zone: &zones::Zone) -> Vec<Value> {
    Item::ALL
        .into_iter()
        .filter_map(|item| {
            let Kind::Leveled { .. } = item.spec().kind else {
                return None;
            };
            let widest = zones::widest(item)?;
            let global = bounds.chosen(item)?;
            if widest <= global {
                return None;
            }
            let current = zone.overrides.get(&item).copied().filter(|l| *l > global);
            let mut choices = vec![json!({
                "id": "",
                "label": format!("틀대로({})", global.label()),
                "selected": current.is_none(),
            })];
            choices.extend(
                Level::ALL
                    .into_iter()
                    .filter(|l| *l > global && *l <= widest)
                    .map(|l| {
                        json!({
                            "id": l.id(),
                            "label": l.label(),
                            "selected": current == Some(l),
                        })
                    }),
            );
            Some(json!({
                "item": item.id(),
                "label": item_label(item),
                "global": global.label(),
                "choices": choices,
            }))
        })
        .collect()
}

/// 덮어쓰기를 지금 쓰지 않는 까닭(쓰면 `None`).
fn inactive(d: &ZonesData, bounds: &Bounds, strict: bool) -> Option<&'static str> {
    if strict {
        Some("권한 모드가 엄격이라 지금은 구역의 덮어쓰기를 쓰지 않습니다(모두 틀대로, 묻기 이하).")
    } else if d.paused {
        Some("자율 멈춤이 걸려 있어 지금은 구역의 덮어쓰기를 쓰지 않습니다(모두 틀대로).")
    } else if bounds.broken {
        Some("저장된 틀을 읽지 못해 지금은 구역의 덮어쓰기를 쓰지 않습니다.")
    } else {
        None
    }
}

/// `extra.zones`.
pub fn extra(d: &ZonesData, bounds: &Bounds, strict: bool, tz: Tz) -> Value {
    let items: Vec<Value> = d
        .zones
        .iter()
        .map(|r| {
            let g = &r.goal;
            let zone = zones::from_goal(g).unwrap_or(zones::Zone {
                id: g.id.clone(),
                title: g.title.clone(),
                overrides: BTreeMap::new(),
            });
            let overrides: Vec<Value> = zones::effective(bounds, &zone)
                .iter()
                .map(|(item, level)| {
                    json!({
                        "item": item.id(),
                        "label": item_label(*item),
                        "level": level.label(),
                        "global": bounds.chosen(*item).map_or("–", Level::label),
                    })
                })
                .collect();
            let narrowed: Vec<String> = d
                .marks
                .iter()
                .filter(|(_, m)| m.shown() && m.zone.as_deref() == Some(g.id.as_str()))
                .map(|(item, m)| {
                    format!(
                        "자동으로 좁힘: {} — {}, 되돌림 {}번(넓혀 둔 {}을(를) 지웠습니다)",
                        item_label(*item),
                        local(m.at, tz),
                        m.undos,
                        level_label(&m.from)
                    )
                })
                .collect();
            json!({
                "id": g.id,
                "title": g.title,
                "purpose": g.purpose,
                "interests": crate::signals::parse_interests(&g.interests),
                "review_every": format!("{}시간마다", g.review_every_hours),
                "next_review": g.next_review_at.map(|t| local(t, tz)).unwrap_or_default(),
                "status_label": g.status.label(),
                "log": r.log.iter().map(|l| json!({
                    "at": local(l.at, tz),
                    "text": l.text,
                })).collect::<Vec<_>>(),
                "week": format!("지난 {COUNT_DAYS}일 묻지 않고 한 쓰기 {}건, 되돌림 {}건", r.done, r.undone),
                "done": r.done,
                "undone": r.undone,
                "overrides": overrides,
                "narrowed": narrowed,
                "override_form": override_form(bounds, &zone),
                "close_question": format!(
                    "‘{}’을(를) 그만 맡깁니다. 이 구역의 하위 후속 조치·루틴·감시를 끝내고 덮어쓰기도 쓰이지 않습니다. 사이트 위임은 그대로 둡니다.",
                    g.title
                ),
                "review_question": "이 구역을 곧(1분 안) 점검합니다. 오늘 점검 상한에 닿았으면 내일로 미뤄집니다.",
            })
        })
        .collect();
    json!({
        "items": items,
        "count": d.zones.len(),
        "open_goals": d.open_goals,
        "limit": lucia_store::MAX_OPEN_GOALS,
        // 목표와 구역은 함께 센다.
        "can_create": d.open_goals < lucia_store::MAX_OPEN_GOALS,
        "inactive": inactive(d, bounds, strict),
        "about": "맡은 구역은 끝이 없는 목표입니다(예: 집 관리, 건강 챙기기). Lucia가 점검 주기마다 챙기고, 이 구역 안의 실행에서만 아래 덮어쓰기만큼 틀이 넓어집니다. 덮어쓰기는 넓히기만 하고, 남에게 닿는 일·돈은 넓어지지 않습니다.",
        "create": {
            "review_default": crate::goals::REVIEW_EVERY_DEFAULT,
            "review_min": *crate::goals::REVIEW_EVERY_RANGE.start(),
            "review_max": *crate::goals::REVIEW_EVERY_RANGE.end(),
        },
    })
}

/// `extra.narrow`.
pub fn narrow_extra(d: &ZonesData) -> Value {
    json!({
        "on": d.narrow.on,
        "undos": d.narrow.undos,
        "days": d.narrow.days,
        "label": narrow::describe(d.narrow),
        "undos_min": narrow::UNDOS_RANGE.0,
        "undos_max": narrow::UNDOS_RANGE.1,
        "days_min": narrow::DAYS_RANGE.0,
        "days_max": narrow::DAYS_RANGE.1,
        "about": "사용자가 같은 항목의 묻지 않고 한 쓰기를 정한 기간 안에 정한 번 되돌리면 그 항목을 한 단계 좁히고(조용히 → 하고 알림 → 묻기) 알립니다. 구역에서 넓혀 둔 것이면 그 덮어쓰기부터 지웁니다. 다시 올리는 것은 사용자만 합니다.",
    })
}

fn back() -> Response {
    Redirect::to(Page::Autonomy.path()).into_response()
}

#[derive(Deserialize)]
pub struct CreateForm {
    csrf: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    purpose: String,
    /// 줄마다 하나.
    #[serde(default)]
    interests: String,
    #[serde(default)]
    review_every_hours: String,
}

/// `POST /autonomy/zones`: 사용자가 구역을 만든다.
pub async fn create(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Form(f): Form<CreateForm>,
) -> Response {
    let id = match authorize(&state, &headers, &f.csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let tz = state.config.tz().unwrap_or(chrono_tz::Asia::Seoul);
    let every = match f.review_every_hours.trim() {
        "" => None,
        s => match s.parse::<i64>() {
            Ok(n) => Some(n),
            Err(_) => {
                flash(&state, &id, Tone::Bad, "점검 주기는 시간 수입니다.".into());
                return back();
            }
        },
    };
    let args = crate::goals::GoalCreate {
        title: f.title.clone(),
        purpose: f.purpose.clone(),
        success: String::new(),
        deadline: None,
        interests: Some(f.interests.lines().map(str::to_owned).collect()),
        review_every_hours: every,
        kind: Some("zone".into()),
    };
    let (text, made) = {
        let store = state.store();
        let conversation = crate::gateway::NotifyTarget::notify_conversation(&*store);
        crate::goals::create_by(&store, &args, conversation.as_deref(), Utc::now(), tz, None)
    };
    let (tone, text) = match made {
        Some(zone) => {
            tracing::info!(%zone, "관리: 맡은 구역 만듦");
            (
                Tone::Ok,
                format!("맡은 구역을 만들었습니다: {}.", f.title.trim()),
            )
        }
        None => (
            Tone::Bad,
            text.replace("만들지 않았다", "만들지 못했습니다"),
        ),
    };
    flash(&state, &id, tone, text);
    back()
}

/// `POST /autonomy/zones/{id}/overrides`: 덮어쓰기를 통째로 고친다. 필드는 항목 id마다 수준 id(빈 값이면 틀대로).
pub async fn overrides(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(zone): Path<String>,
    Form(f): Form<HashMap<String, String>>,
) -> Response {
    let id = match authorize(&state, &headers, f.get("csrf").map_or("", String::as_str)) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let result = (|| -> Result<bool, String> {
        let mut raw = BTreeMap::new();
        for (key, value) in &f {
            if key == "csrf" || value.trim().is_empty() {
                continue;
            }
            let item = Item::parse(key).ok_or_else(|| format!("모르는 항목입니다({key})"))?;
            let level = Level::parse(value).ok_or_else(|| format!("모르는 수준입니다({value})"))?;
            raw.insert(item, level);
        }
        zones::save(&state.store(), &zone, &raw, BY, Utc::now())
    })();
    let (tone, text) = match result {
        Ok(true) => {
            tracing::info!(%zone, "관리: 구역 덮어쓰기 고침");
            state
                .notify_owner(format!(
                    "관리 페이지에서 맡은 구역 {zone}의 덮어쓰기를 고쳤습니다."
                ))
                .await;
            (Tone::Ok, "덮어쓰기를 고쳤습니다.".to_owned())
        }
        Ok(false) => (Tone::Ok, "바뀐 것이 없습니다.".to_owned()),
        Err(why) => (Tone::Bad, format!("고치지 못했습니다: {why}.")),
    };
    flash(&state, &id, tone, text);
    back()
}

/// 열린 구역인가.
fn open_zone(store: &Store, zone: &str) -> Result<Goal, String> {
    store
        .goal(zone)
        .ok()
        .flatten()
        .filter(|g| g.kind == GoalKind::Zone && g.status.open())
        .ok_or_else(|| "열린 맡은 구역이 아닙니다".to_owned())
}

/// `POST /autonomy/zones/{id}/close`: 그만 맡긴다(포기로 닫고 하위 항목을 정리한다).
pub async fn close(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(zone): Path<String>,
    Form(f): Form<CsrfForm>,
) -> Response {
    let id = match authorize(&state, &headers, &f.csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let result = {
        let store = state.store();
        open_zone(&store, &zone).and_then(|g| {
            crate::goals::close(
                &store,
                &zone,
                GoalStatus::Abandoned,
                "관리 페이지에서 사용자가 그만 맡김",
                Utc::now(),
            )
            .map(|t| (g.title, t))
        })
    };
    let (tone, text) = match result {
        Ok((title, t)) => {
            tracing::info!(%zone, "관리: 맡은 구역 그만 맡김");
            (Tone::Ok, format!("‘{title}’을(를) 그만 맡겼습니다. {t}"))
        }
        Err(why) => (Tone::Warn, format!("그만 맡기지 못했습니다: {why}.")),
    };
    flash(&state, &id, tone, text);
    back()
}

/// `POST /autonomy/zones/{id}/review`: 곧 점검한다.
pub async fn review(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(zone): Path<String>,
    Form(f): Form<CsrfForm>,
) -> Response {
    let id = match authorize(&state, &headers, &f.csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let now = Utc::now();
    let result = {
        let store = state.store();
        open_zone(&store, &zone).and_then(|_| {
            let _ = store.update_goal(&zone, None, None, None, None, None, Some(now), now);
            crate::goals::arm(&store, &zone, now).map_err(|e| e.to_string())
        })
    };
    let (tone, text) = match result {
        Ok(()) => (Tone::Ok, "곧 점검합니다(1분 안).".to_owned()),
        Err(why) => (Tone::Warn, format!("점검을 걸지 못했습니다: {why}.")),
    };
    flash(&state, &id, tone, text);
    back()
}

#[derive(Deserialize)]
pub struct NarrowForm {
    csrf: String,
    /// "1" 켬, "0" 끔.
    on: String,
    #[serde(default)]
    undos: String,
    #[serde(default)]
    days: String,
}

/// `POST /autonomy/narrow`: 자동 좁히기 설정. 비운 칸은 기본값.
pub async fn narrow_settings(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Form(f): Form<NarrowForm>,
) -> Response {
    let id = match authorize(&state, &headers, &f.csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let result = (|| -> Result<(bool, Settings), String> {
        let on = match f.on.trim() {
            "1" => true,
            "0" => false,
            _ => return Err("on은 1이나 0입니다".into()),
        };
        let undos = match f.undos.trim() {
            "" => narrow::DEFAULT_UNDOS,
            s => s.parse().map_err(|_| "되돌림 횟수는 수입니다".to_owned())?,
        };
        let days = match f.days.trim() {
            "" => narrow::DEFAULT_DAYS,
            s => s.parse().map_err(|_| "날 수는 수입니다".to_owned())?,
        };
        let next = Settings { on, undos, days };
        Ok((
            narrow::set_settings(&state.store(), next, BY, Utc::now())?,
            next,
        ))
    })();
    let (tone, text) = match result {
        Ok((true, next)) => {
            tracing::info!(on = next.on, "관리: 자동 좁히기 고침");
            (
                Tone::Ok,
                format!("자동 좁히기를 고쳤습니다: {}.", narrow::describe(next)),
            )
        }
        Ok((false, _)) => (Tone::Ok, "바뀐 것이 없습니다.".to_owned()),
        Err(why) => (Tone::Bad, format!("고치지 못했습니다: {why}.")),
    };
    flash(&state, &id, tone, text);
    back()
}

/// 시험 데이터(화면 fixture): 구역 둘(덮어쓰기가 있는 것, 자동으로 좁혀진 것). `empty`면 구역이 없다.
#[cfg(test)]
pub fn sample(
    now: DateTime<Utc>,
    empty: bool,
    paused: bool,
    text: &dyn Fn(&str, &str) -> String,
) -> ZonesData {
    let goal = |id: &str, title: String, purpose: String, interests: &str, overrides: &str| Goal {
        id: id.to_owned(),
        title,
        purpose,
        success: String::new(),
        deadline: None,
        status: GoalStatus::Active,
        interests: interests.to_owned(),
        review_every_hours: 24,
        next_review_at: Some(now + Duration::hours(6)),
        conversation: None,
        created_at: now - Duration::days(20),
        updated_at: now - Duration::hours(3),
        closed_at: None,
        kind: GoalKind::Zone,
        overrides: overrides.to_owned(),
    };
    let log = |m: i64, t: String| GoalLog {
        at: now - Duration::minutes(m),
        kind: "review".into(),
        text: t,
    };
    if empty {
        return ZonesData {
            zones: Vec::new(),
            open_goals: 0,
            narrow: Settings::default(),
            marks: BTreeMap::new(),
            titles: HashMap::new(),
            paused: false,
        };
    }
    let home = goal(
        "goal-zone-home",
        text("zone-home", "집 관리"),
        text("zone-home-purpose", "관리비·수리·택배를 챙긴다"),
        "관리사무소\n택배",
        r#"{"goal_create":"quiet","notes":"quiet","memory_self":"notify"}"#,
    );
    let health = goal(
        "goal-zone-health",
        text("zone-health", "건강 챙기기"),
        text("zone-health-purpose", "병원 예약과 약 먹을 때를 챙긴다"),
        "병원",
        "{}",
    );
    let mut marks = BTreeMap::new();
    marks.insert(
        Item::MemorySelf,
        Mark {
            at: now - Duration::hours(30),
            from: "notify".into(),
            to: "ask".into(),
            zone: Some("goal-zone-health".into()),
            zone_title: Some(health.title.clone()),
            undos: 2,
            cleared_at: None,
        },
    );
    marks.insert(
        Item::Upkeep,
        Mark {
            at: now - Duration::hours(50),
            from: "quiet".into(),
            to: "notify".into(),
            zone: None,
            zone_title: None,
            undos: 2,
            cleared_at: None,
        },
    );
    let titles = [&home, &health]
        .iter()
        .map(|g| (g.id.clone(), g.title.clone()))
        .collect();
    ZonesData {
        zones: vec![
            ZoneRow {
                log: vec![
                    log(
                        180,
                        text("zone-home-log", "관리비 고지서가 왔다. 지난달과 같다"),
                    ),
                    log(1620, text("zone-home-log2", "달라진 것 없음")),
                ],
                goal: home,
                done: 5,
                undone: 1,
            },
            ZoneRow {
                log: vec![log(
                    300,
                    text("zone-health-log", "치과 예약 확인 메일을 읽었다"),
                )],
                goal: health,
                done: 2,
                undone: 2,
            },
        ],
        open_goals: 4,
        narrow: Settings::default(),
        marks,
        titles,
        paused,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(_: &str, s: &str) -> String {
        s.to_owned()
    }

    #[test]
    fn the_zones_section_shows_overrides_choices_and_narrowed_marks() {
        let now: DateTime<Utc> = "2026-12-02T03:00:00Z".parse().unwrap();
        let tz = chrono_tz::Asia::Seoul;
        let d = sample(now, false, false, &plain);
        let x = extra(&d, &Bounds::default(), false, tz);
        assert_eq!(x["count"], 2);
        assert_eq!(x["can_create"], true);
        assert!(x["inactive"].is_null());
        let home = &x["items"][0];
        assert_eq!(home["title"], "집 관리");
        assert_eq!(home["interests"], json!(["관리사무소", "택배"]));
        // 균형 묶음에서 책상 메모는 이미 조용히라 덮어쓰기가 뜻이 없다(보이지 않는다).
        let labels: Vec<&str> = home["overrides"]
            .as_array()
            .unwrap()
            .iter()
            .map(|o| o["label"].as_str().unwrap())
            .collect();
        assert_eq!(labels, ["기억 ‘나’ 갈래 쓰기", "목표 만들기"]);
        // 폼은 전역보다 넓힐 수 있는 항목만, 선택지는 "틀대로"와 넓은 수준만.
        let form = home["override_form"].as_array().unwrap();
        let goal = form.iter().find(|r| r["item"] == "goal_create").unwrap();
        let choices: Vec<(&str, bool)> = goal["choices"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| (c["id"].as_str().unwrap(), c["selected"] == true))
            .collect();
        assert_eq!(choices, [("", false), ("quiet", true)]);
        assert!(
            form.iter()
                .all(|r| r["item"] != "notes" && r["item"] != "mail_send")
        );
        let health = &x["items"][1];
        assert!(
            health["narrowed"][0]
                .as_str()
                .unwrap()
                .starts_with("자동으로 좁힘: 기억"),
            "{}",
            health["narrowed"]
        );
        assert!(
            narrowed_label(&d, Item::Upkeep, tz)
                .unwrap()
                .starts_with("자동으로 좁힘:")
        );
        assert!(
            narrowed_label(&d, Item::MemorySelf, tz).is_none(),
            "구역의 것은 틀 줄에 보이지 않는다"
        );
        assert_eq!(
            zone_name(&d, Some("goal-zone-home")).as_deref(),
            Some("집 관리")
        );
        let strict = extra(&d, &Bounds::default(), true, tz);
        assert!(strict["inactive"].as_str().unwrap().contains("엄격"));
        assert_eq!(
            narrow_extra(&d)["label"],
            "7일 안에 2번 되돌리면 한 단계 좁힌다"
        );
        let held = extra(
            &sample(now, false, true, &plain),
            &Bounds::default(),
            false,
            tz,
        );
        assert!(held["inactive"].as_str().unwrap().contains("자율 멈춤"));
    }
}
