//! 자동 좁히기(결정 0078 A4 4절): 사용자가 같은 항목의 자율 쓰기를 짧은 기간에 여러 번 되돌리면 그 항목을 한 단계
//! 좁히고 알린다. 다시 올리는 것은 사용자뿐이다(관리 화면, 카드의 [앞으로 이런 건 알아서]).
//!
//! - 언제: 사람의 되돌리기가 성공한 직후([`crate::undo::undo`]). 주기 작업은 없다.
//! - 무엇을 세나: 그 항목의 장부 줄 가운데 기간 안에 **사람이** 되돌린 것([`HUMAN_UNDO`]). 데몬이 한 되돌림(꿈 밤
//!   되돌리기 등), 카드로 승인해서 한 쓰기(`approved`), 정해진 일(`builtin`)·다른 설정이 정하는 항목(`elsewhere`)은 세지
//!   않는다. 마지막으로 그 항목을 좁힌 때(또는 사용자가 다시 올린 때)보다 앞선 되돌림도 세지 않는다.
//! - 정한 수에 닿으면: 센 줄이 모두 같은 구역의 것이고 그 구역에 그 항목의 덮어쓰기가 있으면 그 덮어쓰기를 지운다(구역만
//!   좁힌다). 아니면 전역 틀에서 한 단계 내린다(조용히 → 하고 알림 → 묻기). 묻기 아래로는 내리지 않는다.

use std::collections::BTreeMap;

use chrono::{DateTime, Duration, Utc};
use lucia_store::{AutonomyAction, Store};
use serde::{Deserialize, Serialize};

use super::{Item, Level};

/// 설정 키: `{"undos":2,"days":7}` 또는 "off".
pub const KEY: &str = "autonomy.narrow";
/// 설정 키: 자동으로 좁힌 기록(항목마다 [`Mark`]).
pub const NARROWED_KEY: &str = "autonomy.narrowed";
/// 틀·덮어쓰기 변경 기록에 남는 이름.
pub const BY: &str = "자동 좁히기";
/// 사람의 되돌림으로 세는 `undone_by` 값: "하고 알림" 카드, 관리 화면 "자율"의 장부, 관리 화면 "꿈"의 연산 되돌리기.
/// 앱에는 되돌리기 길이 아직 없다.
pub const HUMAN_UNDO: &[&str] = &["카드", "관리 화면", "관리 화면 꿈"];
/// 기본값 [제안]: 7일 안에 두 번.
pub const DEFAULT_UNDOS: u32 = 2;
pub const DEFAULT_DAYS: i64 = 7;
/// 고를 수 있는 범위.
pub const UNDOS_RANGE: (u32, u32) = (2, 10);
pub const DAYS_RANGE: (i64, i64) = (1, 30);

/// 좁히기 설정.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    pub on: bool,
    pub undos: u32,
    pub days: i64,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            on: true,
            undos: DEFAULT_UNDOS,
            days: DEFAULT_DAYS,
        }
    }
}

/// 지금 설정. 없거나 깨졌으면 기본값, "off"면 끔.
pub fn settings(store: &Store) -> Settings {
    let Ok(Some(text)) = store.setting(KEY) else {
        return Settings::default();
    };
    if text.trim() == "off" {
        return Settings {
            on: false,
            ..Settings::default()
        };
    }
    let v: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    let undos = v["undos"]
        .as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| (UNDOS_RANGE.0..=UNDOS_RANGE.1).contains(n))
        .unwrap_or(DEFAULT_UNDOS);
    let days = v["days"]
        .as_i64()
        .filter(|n| (DAYS_RANGE.0..=DAYS_RANGE.1).contains(n))
        .unwrap_or(DEFAULT_DAYS);
    Settings {
        on: true,
        undos,
        days,
    }
}

/// 설정을 고친다(관리 화면). 범위 밖이면 까닭. 바뀌었으면 `true`, 활동 기록에 남긴다. 끄면 "off"만 저장한다(켤 때 횟수·날
/// 수를 다시 받는다).
pub fn set_settings(
    store: &Store,
    next: Settings,
    by: &str,
    now: DateTime<Utc>,
) -> Result<bool, String> {
    if !(UNDOS_RANGE.0..=UNDOS_RANGE.1).contains(&next.undos) {
        return Err(format!(
            "되돌림 횟수는 {}~{}번이다",
            UNDOS_RANGE.0, UNDOS_RANGE.1
        ));
    }
    if !(DAYS_RANGE.0..=DAYS_RANGE.1).contains(&next.days) {
        return Err(format!("날 수는 {}~{}일이다", DAYS_RANGE.0, DAYS_RANGE.1));
    }
    let before = settings(store);
    if before == next || (!before.on && !next.on) {
        return Ok(false);
    }
    let text = if next.on {
        serde_json::json!({"undos": next.undos, "days": next.days}).to_string()
    } else {
        "off".to_owned()
    };
    store
        .set_setting(KEY, &text, now)
        .map_err(|e| e.to_string())?;
    let _ = store.add_activity(
        "bounds",
        &format!("자동 좁히기를 고쳤다({by}): {}", describe(next)),
        None,
        now,
    );
    Ok(true)
}

/// 설정 한 줄(관리 화면·활동 기록).
pub fn describe(s: Settings) -> String {
    if s.on {
        format!("{}일 안에 {}번 되돌리면 한 단계 좁힌다", s.days, s.undos)
    } else {
        "끔".to_owned()
    }
}

/// 자동으로 좁힌 기록 한 줄.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    pub at: DateTime<Utc>,
    /// 좁히기 전 수준(구역이면 그 덮어쓰기).
    pub from: String,
    /// 좁힌 뒤 수준(구역이면 그 구역에서 이제 적용되는 전역 수준).
    pub to: String,
    /// 구역의 덮어쓰기를 지웠으면 그 구역 id와 이름.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zone_title: Option<String>,
    /// 센 되돌림 수.
    #[serde(default)]
    pub undos: u32,
    /// 사용자가 다시 올려 표시를 지운 때(기록은 남긴다: 그 앞의 되돌림은 다시 세지 않는다).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cleared_at: Option<DateTime<Utc>>,
}

impl Mark {
    /// 아직 보일 표시인가(사용자가 다시 올리지 않았다).
    pub fn shown(&self) -> bool {
        self.cleared_at.is_none()
    }
}

/// 항목마다 마지막으로 좁힌 기록.
pub fn marks(store: &Store) -> BTreeMap<Item, Mark> {
    let Ok(Some(text)) = store.setting(NARROWED_KEY) else {
        return BTreeMap::new();
    };
    let raw: BTreeMap<String, Mark> = serde_json::from_str(&text).unwrap_or_default();
    raw.into_iter()
        .filter_map(|(id, m)| Some((Item::parse(&id)?, m)))
        .collect()
}

fn save_marks(store: &Store, marks: &BTreeMap<Item, Mark>, now: DateTime<Utc>) {
    let raw: BTreeMap<&str, &Mark> = marks.iter().map(|(i, m)| (i.id(), m)).collect();
    if let Ok(text) = serde_json::to_string(&raw) {
        let _ = store.set_setting(NARROWED_KEY, &text, now);
    }
}

/// 사용자가 그 항목을 다시 올렸다: 좁힘 표시를 지운다(기록의 때는 남긴다).
pub fn clear(store: &Store, item: Item, now: DateTime<Utc>) {
    let mut all = marks(store);
    if let Some(m) = all.get_mut(&item).filter(|m| m.shown()) {
        m.cleared_at = Some(now);
        save_marks(store, &all, now);
    }
}

/// 묶음을 골랐다: 모든 좁힘 표시를 지운다.
pub fn clear_all(store: &Store, now: DateTime<Utc>) {
    let mut all = marks(store);
    let mut changed = false;
    for m in all.values_mut().filter(|m| m.shown()) {
        m.cleared_at = Some(now);
        changed = true;
    }
    if changed {
        save_marks(store, &all, now);
    }
}

/// 틀을 저장했다([`super::save`]): 사용자가 고친 것이면(자동 좁히기가 아니면) 넓어진 항목의 좁힘 표시를 지운다. 묶음을
/// 바꿨으면 모두 지운다.
pub fn on_saved(
    store: &Store,
    before: &super::Bounds,
    after: &super::Bounds,
    by: &str,
    now: DateTime<Utc>,
) {
    if by == BY {
        return;
    }
    if before.preset != after.preset {
        clear_all(store, now);
        return;
    }
    for item in Item::ALL {
        if let (Some(a), Some(b)) = (before.chosen(item), after.chosen(item))
            && b > a
        {
            clear(store, item, now);
        }
    }
}

/// 자동으로 좁힌 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Narrowed {
    pub item: Item,
    pub mark: Mark,
    /// 사용자에게 보낼 알림 글.
    pub notice: String,
    /// 되돌리기 결과 뒤에 붙일 짧은 글.
    pub short: String,
}

/// 장부 줄이 셀 줄인가: 틀이 정한 쓰기(조용히·하고 알림)만.
fn counted(row: &AutonomyAction) -> bool {
    row.level == Level::Quiet.id() || row.level == Level::Notify.id()
}

/// 한 단계 아래(묻기 아래로는 내리지 않는다).
fn one_down(level: Level) -> Option<Level> {
    match level {
        Level::Quiet => Some(Level::Notify),
        Level::Notify => Some(Level::Ask),
        Level::Ask | Level::Block => None,
    }
}

/// 사람의 되돌리기가 성공한 직후: 그 항목을 세고, 정한 수에 닿았으면 좁힌다. 좁혔으면 그 결과(알리는 것은 부르는 쪽).
pub fn after_undo(
    store: &Store,
    row: &AutonomyAction,
    by: &str,
    now: DateTime<Utc>,
) -> Option<Narrowed> {
    if !HUMAN_UNDO.contains(&by) || !counted(row) {
        return None;
    }
    let s = settings(store);
    if !s.on {
        return None;
    }
    let item = Item::parse(&row.item)?;
    let mut all = marks(store);
    let mut since = now - Duration::days(s.days);
    if let Some(m) = all.get(&item) {
        since = since.max(m.at).max(m.cleared_at.unwrap_or(m.at));
    }
    let rows: Vec<AutonomyAction> = store
        .autonomy_user_undone_since(item.id(), since, HUMAN_UNDO)
        .ok()?
        .into_iter()
        .filter(counted)
        .filter(|r| r.undone_at.is_some_and(|t| t > since))
        .collect();
    let n = u32::try_from(rows.len()).unwrap_or(u32::MAX);
    if n < s.undos {
        return None;
    }
    let spec = item.spec();
    let label = format!("{} {}", spec.area, spec.action);
    // 센 줄이 모두 같은 구역이고 그 구역에 이 항목의 덮어쓰기가 있으면 그것부터 지운다.
    let same_goal = rows
        .first()
        .and_then(|r| r.goal.clone())
        .filter(|g| rows.iter().all(|r| r.goal.as_deref() == Some(g.as_str())));
    let zone = same_goal
        .and_then(|g| super::zones::zone_of_goal(store, &g))
        .filter(|z| z.overrides.contains_key(&item));
    let bounds = super::load(store);
    let (mark, notice, short) = if let Some(zone) = zone {
        let from = zone.overrides[&item];
        super::zones::remove(store, &zone.id, item, BY, now).ok()?;
        let to = bounds.chosen(item).unwrap_or(Level::Ask);
        let mark = Mark {
            at: now,
            from: from.id().into(),
            to: to.id().into(),
            zone: Some(zone.id.clone()),
            zone_title: Some(zone.title.clone()),
            undos: n,
            cleared_at: None,
        };
        let notice = format!(
            "맡은 구역 ‘{}’에서 ‘{label}’의 묻지 않고 한 쓰기를 {}일 안에 {n}번 되돌리셔서, 이 구역에서 넓혀 둔 것({})을 지웠습니다. 이제 이 구역에서도 틀대로({}) 합니다. 다시 넓히려면 관리 페이지 \"자율\"의 \"맡은 구역\"에서 고칩니다.",
            zone.title,
            s.days,
            from.label(),
            to.label()
        );
        let short = format!(
            "{n}번째 되돌림이라 구역 ‘{}’에서 넓혀 둔 ‘{label}’을 지웠다.",
            zone.title
        );
        (mark, notice, short)
    } else {
        let from = bounds.chosen(item)?;
        let to = one_down(from)?;
        let mut next = bounds.clone();
        next.set(item, to).ok()?;
        super::save(store, &next, BY, now).ok()?;
        let mark = Mark {
            at: now,
            from: from.id().into(),
            to: to.id().into(),
            zone: None,
            zone_title: None,
            undos: n,
            cleared_at: None,
        };
        let notice = format!(
            "‘{label}’의 묻지 않고 한 쓰기를 {}일 안에 {n}번 되돌리셔서 틀에서 이 항목을 ‘{}’에서 ‘{}’(으)로 한 단계 내렸습니다. 다시 올리려면 관리 페이지 \"자율\"의 \"틀\"에서 고칩니다.",
            s.days,
            from.label(),
            to.label()
        );
        let short = format!(
            "{n}번째 되돌림이라 틀에서 ‘{label}’을 {}(으)로 한 단계 내렸다.",
            to.label()
        );
        (mark, notice, short)
    };
    let _ = store.add_activity(
        "bounds",
        &crate::mask::global().mask(&format!("자동으로 좁혔다: {short}")),
        None,
        now,
    );
    all.insert(item, mark.clone());
    save_marks(store, &all, now);
    Some(Narrowed {
        item,
        mark,
        notice,
        short,
    })
}

// ---- 알리기 ----

fn alerts() -> &'static std::sync::OnceLock<tokio::sync::mpsc::UnboundedSender<String>> {
    static A: std::sync::OnceLock<tokio::sync::mpsc::UnboundedSender<String>> =
        std::sync::OnceLock::new();
    &A
}

/// 사람에게 알릴 길을 붙인다(데몬이 엔진의 알림으로 잇는다, 한 번만).
pub fn set_alerts(tx: tokio::sync::mpsc::UnboundedSender<String>) {
    let _ = alerts().set(tx);
}

/// 좁힌 것을 사용자에게 한 번 알린다. 알릴 길이 없으면(시험, 데몬 밖) 알림 기록(상태 화면)에만 남긴다.
pub fn alert(store: &Store, narrowed: &Narrowed, now: DateTime<Utc>) {
    if let Some(tx) = alerts().get()
        && tx.send(narrowed.notice.clone()).is_ok()
    {
        return;
    }
    let _ = store.add_alert(&crate::mask::global().mask(&narrowed.notice), false, now);
}

#[cfg(test)]
#[path = "narrow_tests.rs"]
mod tests;
