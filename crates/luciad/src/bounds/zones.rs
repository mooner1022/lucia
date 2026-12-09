//! 맡은 구역의 덮어쓰기(결정 0078 A4 3절): 사용자는 구역 하나에 한해 틀의 수준을 올려 줄 수 있다.
//!
//! - 덮어쓰기는 **넓히기만** 한다: 구역 안의 실행에서 항목의 수준 = `max(전역, 덮어쓰기)`를 그 항목의 가장 넓은
//!   수준으로 깎은 것. 권한 모드가 엄격이거나, 자율 멈춤이거나, 틀이 깨졌으면 덮어쓰기를 쓰지 않는다(전역만 본다).
//! - 고를 수 있는 항목은 수준을 고르는 항목([`Kind::Leveled`])뿐이다. 저장할 때 모르는 항목·가장 넓은 수준을 넘는 값·
//!   전역보다 넓지 않은 값은 버린다. 읽을 때도 같은 규칙으로 깎는다(전역이 나중에 넓어지면 덮어쓰기는 뜻이 없어질 뿐이다).
//! - 구역 안의 실행: 실행 맥락(`runctx`)의 목표가 열린 구역인 실행(구역 점검, 구역의 하위 루틴·감시·후속 조치), 그리고
//!   그런 실행이 시작한 작업의 실행(`tasks.goal`).
//! - 덮어쓰기를 고치는 길은 사용자뿐이다: 관리 화면 "자율"과, 구역 안의 실행이 올린 묻기 카드의 [앞으로 이런 건 알아서].

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use lucia_store::{Goal, GoalKind, Store};

use super::{Bounds, Item, Kind, Level};

/// 카드에서 구역을 넓힐 때 변경 기록에 남는 이름(전역 틀의 것과 같은 글).
pub const WIDENED_BY: &str = "카드에서 사용자가 넓힘";

/// 구역 하나(열린 것)와 그 덮어쓰기(읽을 때 깎은 것).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Zone {
    pub id: String,
    pub title: String,
    /// 저장된 덮어쓰기(가장 넓은 수준으로 깎은 것). 전역보다 넓은지는 [`effective`]가 본다.
    pub overrides: BTreeMap<Item, Level>,
}

/// 항목이 고를 수 있는 가장 넓은 수준(항목과 성질 둘 다 본다). 다른 설정이 정하는 항목은 `None`.
pub fn widest(item: Item) -> Option<Level> {
    // 맡긴 작업의 읽기(결정 0084)는 구역이 넓히는 것이 아니다: 구역 안의 실행은 사람이 맡긴 작업이 아니다.
    if item == Item::BrowseTask {
        return None;
    }
    match item.spec().kind {
        Kind::Leveled { widest, .. } => Some(widest.min(item.spec().nature.widest())),
        Kind::Elsewhere(_) => None,
    }
}

/// 저장된 글을 읽는다: 모르는 항목·고를 수 없는 항목·모르는 수준은 버리고, 가장 넓은 수준을 넘으면 깎는다.
pub fn parse(json: &str) -> BTreeMap<Item, Level> {
    let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(json) else {
        return BTreeMap::new();
    };
    map.iter()
        .filter_map(|(id, level)| {
            let item = Item::parse(id)?;
            let level = level.as_str().and_then(Level::parse)?;
            Some((item, level.min(widest(item)?)))
        })
        .collect()
}

/// 저장할 글(항목 id 순).
pub fn to_json(overrides: &BTreeMap<Item, Level>) -> String {
    let map: serde_json::Map<String, serde_json::Value> = overrides
        .iter()
        .map(|(item, level)| (item.id().to_owned(), level.id().into()))
        .collect();
    serde_json::Value::Object(map).to_string()
}

/// 저장하기 전에 거른다: 고를 수 없는 항목, 가장 넓은 수준을 넘는 값, 전역(사용자가 고른 수준)보다 넓지 않은 값은 버린다.
pub fn clean(bounds: &Bounds, raw: &BTreeMap<Item, Level>) -> BTreeMap<Item, Level> {
    raw.iter()
        .filter(|(item, level)| {
            widest(**item).is_some_and(|w| **level <= w)
                && bounds.chosen(**item).is_some_and(|global| **level > global)
        })
        .map(|(i, l)| (*i, *l))
        .collect()
}

/// 지금 뜻이 있는 덮어쓰기: 전역(사용자가 고른 수준)보다 넓은 것만.
pub fn effective(bounds: &Bounds, zone: &Zone) -> BTreeMap<Item, Level> {
    clean(bounds, &zone.overrides)
}

/// 목표가 열린 구역이면 그 구역.
pub fn zone_of_goal(store: &Store, goal: &str) -> Option<Zone> {
    let g = store.goal(goal).ok().flatten()?;
    from_goal(&g)
}

/// 목표 줄에서(열린 구역만).
pub fn from_goal(g: &Goal) -> Option<Zone> {
    (g.kind == GoalKind::Zone && g.status.open()).then(|| Zone {
        id: g.id.clone(),
        title: g.title.clone(),
        overrides: parse(&g.overrides),
    })
}

/// 실행이 속한 목표·구역: 실행 맥락의 목표, 없으면 그 실행이 작업의 것이면 작업을 시작한 실행의 목표(`tasks.goal`).
pub fn goal_of_run(store: &Store, run: &str) -> Option<String> {
    if run.is_empty() {
        return None;
    }
    if let Some(goal) = crate::runctx::get(run).and_then(|c| c.goal) {
        return Some(goal);
    }
    let task = crate::tasks::task_of_run(crate::runctx::parent(run))?;
    store.task_goal(task).ok().flatten()
}

/// 실행이 구역 안이면 그 구역.
pub fn zone_of_run(store: &Store, run: Option<&str>) -> Option<Zone> {
    let goal = goal_of_run(store, run?)?;
    zone_of_goal(store, &goal)
}

/// 덮어쓰기를 쓸 수 있는 때인가: 엄격 모드·자율 멈춤·깨진 틀이면 쓰지 않는다.
pub fn usable(store: &Store, bounds: &Bounds, strict: bool) -> bool {
    !strict && !bounds.broken && !super::paused(store)
}

/// 구역을 보고 항목에 적용되는 수준(권한 모드까지 본 것). 구역이 없거나 덮어쓰기를 쓸 수 없으면 전역 그대로.
pub fn level_in(
    bounds: &Bounds,
    strict: bool,
    usable: bool,
    zone: Option<&Zone>,
    item: Item,
) -> Option<Level> {
    let global = bounds.level(item, strict)?;
    let Some(zone) = zone.filter(|_| usable) else {
        return Some(global);
    };
    let Some(over) = zone.overrides.get(&item) else {
        return Some(global);
    };
    Some(global.max(*over).min(widest(item)?))
}

/// 실행 하나에서 항목에 적용되는 수준(틀의 판정이 쓴다). 구역 밖이면 [`super::level`]과 같다.
pub fn level_for_run(store: &Store, run: Option<&str>, item: Item) -> Option<Level> {
    let bounds = super::load(store);
    let strict = crate::security::strict(store);
    let zone = zone_of_run(store, run);
    let usable = zone.is_some() && usable(store, &bounds, strict);
    level_in(&bounds, strict, usable, zone.as_ref(), item)
}

/// 틀 블록에 더할 한 줄: 이 구역에서 넓어진 것. 쓸 수 없거나 없으면 `None`.
pub fn block_line(store: &Store, bounds: &Bounds, strict: bool, zone: &Zone) -> Option<String> {
    if !usable(store, bounds, strict) {
        return None;
    }
    let widened: Vec<String> = effective(bounds, zone)
        .iter()
        .map(|(item, level)| {
            let spec = item.spec();
            format!("{} {} → {}", spec.area, spec.action, level.label())
        })
        .collect();
    (!widened.is_empty()).then(|| {
        format!(
            "이 구역(‘{}’)에서 넓어진 것: {}.",
            crate::context::escape(&zone.title),
            widened.join(", ")
        )
    })
}

/// 덮어쓰기를 바꾼 기록(활동 기록 `bounds`).
fn note(store: &Store, zone: &Zone, text: &str, by: &str, now: DateTime<Utc>) {
    let _ = store.add_activity(
        "bounds",
        &crate::mask::global().mask(&format!(
            "구역 ‘{}’({})의 덮어쓰기를 고쳤다({by}): {text}",
            zone.title, zone.id
        )),
        None,
        now,
    );
}

fn describe(overrides: &BTreeMap<Item, Level>) -> String {
    if overrides.is_empty() {
        return "모두 틀대로".to_owned();
    }
    overrides
        .iter()
        .map(|(item, level)| {
            let spec = item.spec();
            format!("{} {} → {}", spec.area, spec.action, level.label())
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// 구역의 덮어쓰기를 통째로 바꾼다(사용자: 관리 화면). 거른 뒤 저장한다. 바뀌었으면 `true`. 넓어진 항목의 좁힘 표시는
/// 지운다(사용자가 다시 올렸다).
pub fn save(
    store: &Store,
    zone: &str,
    raw: &BTreeMap<Item, Level>,
    by: &str,
    now: DateTime<Utc>,
) -> Result<bool, String> {
    let z = zone_of_goal(store, zone).ok_or("열린 맡은 구역이 아니다")?;
    let bounds = super::load(store);
    let next = clean(&bounds, raw);
    let before = effective(&bounds, &z);
    if next == z.overrides {
        return Ok(false);
    }
    store
        .set_goal_overrides(zone, &to_json(&next), now)
        .map_err(|e| e.to_string())?;
    note(store, &z, &describe(&next), by, now);
    for (item, level) in &next {
        if before.get(item).is_none_or(|b| b < level) {
            super::narrow::clear(store, *item, now);
        }
    }
    Ok(true)
}

/// 구역에서 항목 하나를 넓힌다(묻기 카드의 [앞으로 이런 건 알아서]: 그 구역의 덮어쓰기에 "하고 알림"). 바뀌었으면 `true`.
pub fn widen(
    store: &Store,
    zone: &str,
    item: Item,
    level: Level,
    by: &str,
    now: DateTime<Utc>,
) -> Result<bool, String> {
    let z = zone_of_goal(store, zone).ok_or("열린 맡은 구역이 아니다")?;
    let mut raw = z.overrides.clone();
    raw.insert(item, level);
    let bounds = super::load(store);
    if !clean(&bounds, &raw).contains_key(&item) {
        return Err("이 항목은 이 구역에서 그만큼 넓힐 수 없다".into());
    }
    save(store, zone, &raw, by, now)
}

/// 덮어쓰기에서 항목 하나를 지운다(자동 좁히기). 지웠으면 `true`.
pub fn remove(
    store: &Store,
    zone: &str,
    item: Item,
    by: &str,
    now: DateTime<Utc>,
) -> Result<bool, String> {
    let z = zone_of_goal(store, zone).ok_or("열린 맡은 구역이 아니다")?;
    let mut next = z.overrides.clone();
    if next.remove(&item).is_none() {
        return Ok(false);
    }
    store
        .set_goal_overrides(zone, &to_json(&next), now)
        .map_err(|e| e.to_string())?;
    note(store, &z, &describe(&next), by, now);
    Ok(true)
}

/// 구역 만들기 카드에 보일 한 줄(결정 0078 A4): "맡은 구역으로: <이름> — 점검 주기, 관심사".
pub fn create_summary(args: &serde_json::Value) -> Option<String> {
    if args["kind"].as_str().map(str::trim) != Some("zone") {
        return None;
    }
    let title = args["title"].as_str().unwrap_or("").trim();
    let every = args["review_every_hours"]
        .as_i64()
        .unwrap_or(crate::goals::REVIEW_EVERY_DEFAULT);
    let interests: Vec<&str> = args["interests"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let interests = if interests.is_empty() {
        "관심사 없음".to_owned()
    } else {
        format!("관심사 {}", interests.join(", "))
    };
    let title: String = title.chars().take(crate::goals::TITLE_MAX).collect();
    Some(format!(
        "맡은 구역으로: {title} — 점검 {every}시간마다, {interests}"
    ))
}

/// 묻기 카드의 [앞으로 이런 건 알아서]를 정한다(`asks::call`이 카드를 만들 때). 구역 만들기 카드면 넓히기 없음,
/// 구역 안의 실행이면 그 구역의 덮어쓰기로 넓히는 글, 아니면 전역 그대로(`global`). 둘째 값은 넓힐 구역 id.
pub fn ask_widen(
    store: &Store,
    run: &str,
    tool: &str,
    args: &serde_json::Value,
    item: Item,
    tainted: bool,
    global: Option<String>,
) -> (Option<String>, Option<String>) {
    // 구역 만들기는 늘 사용자가 정한다: [앞으로 이런 건 알아서]를 두지 않는다.
    if tool == "goal_create" && create_summary(args).is_some() {
        return (None, None);
    }
    let Some(zone) = zone_of_run(store, Some(run)) else {
        return (global, None);
    };
    let bounds = super::load(store);
    let strict = crate::security::strict(store);
    if tainted || !usable(store, &bounds, strict) {
        return (None, None);
    }
    let Some(w) = widest(item) else {
        return (None, None);
    };
    let now_level = level_in(&bounds, strict, true, Some(&zone), item);
    if w < Level::Notify || now_level != Some(Level::Ask) {
        return (None, None);
    }
    (
        Some(format!(
            "구역 ‘{}’ 안에서만 앞으로 ‘{}’은(는) 묻지 않고 하고, 한 뒤에 알립니다(되돌릴 수 있습니다). 관리 화면 ‘자율’의 ‘맡은 구역’에서 되돌릴 수 있습니다.",
            zone.title,
            crate::asks::item_label(item.id())
        )),
        Some(zone.id),
    )
}

/// 묻기 카드의 [앞으로 이런 건 알아서]를 눌렀을 때 구역과 이어진 카드면 여기서 끝낸다: 구역 만들기 카드는 넓히지 않고,
/// 구역 안의 실행이 올린 카드는 그 구역의 덮어쓰기에 "하고 알림"을 적는다. 카드 결과 뒤에 붙일 글. 구역과 상관없는
/// 카드면 `None`(전역 틀을 넓힌다).
pub fn widen_from_card(store: &Store, payload: &serde_json::Value, item: Item) -> Option<String> {
    if payload["zone_create"].as_bool() == Some(true) {
        return Some(" 맡은 구역 만들기는 늘 사용자가 정하므로 이번만 했습니다.".to_owned());
    }
    let zone = payload["zone"].as_str().filter(|z| !z.is_empty())?;
    let title = zone_of_goal(store, zone).map(|z| z.title);
    let Some(title) = title else {
        return Some(" 그 구역이 닫혀 넓히지 않았습니다. 이번만 했습니다.".to_owned());
    };
    let tainted = payload["tainted"].as_bool().unwrap_or(false);
    let bounds = super::load(store);
    let strict = crate::security::strict(store);
    if tainted || !usable(store, &bounds, strict) {
        return Some(
            " 지금은 구역을 넓힐 수 없어(엄격 모드이거나 자율 멈춤입니다) 이번만 했습니다."
                .to_owned(),
        );
    }
    Some(
        match widen(store, zone, item, Level::Notify, WIDENED_BY, Utc::now()) {
            Ok(_) => format!(
                " 앞으로 구역 ‘{title}’ 안에서는 ‘{}’을(를) 묻지 않고 하고, 한 뒤에 알립니다(관리 화면 ‘자율’의 ‘맡은 구역’에서 되돌릴 수 있습니다).",
                crate::asks::item_label(item.id())
            ),
            Err(why) => format!(" 구역은 넓히지 못했습니다({why}). 이번만 했습니다."),
        },
    )
}

/// 관리 화면 "묻기"의 [앞으로 …] 단추: 구역과 이어진 카드(구역 만들기, 구역 안의 실행)면 카드에 고정한 글(없으면 단추
/// 없음). 구역과 상관없는 카드면 `None`(전역 규칙대로).
pub fn card_widen(payload: &serde_json::Value) -> Option<Option<String>> {
    let zoned = payload["zone"].as_str().is_some_and(|z| !z.is_empty())
        || payload["zone_create"].as_bool() == Some(true);
    zoned.then(|| {
        payload["widen"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    })
}

#[cfg(test)]
#[path = "zones_tests.rs"]
pub(crate) mod tests;
