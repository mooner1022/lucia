//! 맡은 구역의 덮어쓰기 시험(결정 0078 A4 3절).

use std::collections::BTreeMap;

use chrono::Utc;
use lucia_store::{GoalKind, NewGoal, Store};

use super::*;
use crate::bounds::{BlockFor, Did, Item, Level};

const TZ: chrono_tz::Tz = chrono_tz::Asia::Seoul;

fn store() -> Store {
    Store::open_in_memory().unwrap()
}

/// 구역 하나를 만들고 덮어쓰기를 날 글 그대로 적는다.
pub(crate) fn zone(s: &Store, id: &str, title: &str, overrides: &str) {
    let now = Utc::now();
    s.create_goal(
        id,
        &NewGoal {
            title,
            purpose: "집안일을 챙긴다",
            success: "",
            deadline: None,
            interests: "관리사무소",
            review_every_hours: 24,
            next_review_at: now + chrono::Duration::hours(24),
            conversation: None,
            kind: GoalKind::Zone,
        },
        now,
    )
    .unwrap()
    .unwrap();
    assert!(s.set_goal_overrides(id, overrides, now).unwrap());
}

fn in_zone(run: &str, goal: &str) {
    crate::runctx::register(
        run,
        crate::runctx::RunCtx {
            goal: Some(goal.into()),
            goal_review: true,
            ..Default::default()
        },
    );
}

#[test]
fn overrides_widen_only_inside_the_zone_and_never_past_the_widest_level() {
    let s = store();
    zone(
        &s,
        "goal-zone-a",
        "집 관리",
        r#"{"goal_create":"quiet","calendar_delete":"quiet","notes":"block","speak":"quiet","nope":"quiet"}"#,
    );
    in_zone("goal-zone-a-run", "goal-zone-a");
    let inside = Some("goal-zone-a-run");
    // 균형 묶음에서 목표 만들기는 하고 알림이다: 구역 안에서만 조용히로 넓어진다.
    assert_eq!(
        level_for_run(&s, inside, Item::GoalCreate),
        Some(Level::Quiet)
    );
    assert_eq!(
        level_for_run(&s, Some("briefing-1"), Item::GoalCreate),
        Some(Level::Notify)
    );
    assert_eq!(
        level_for_run(&s, None, Item::GoalCreate),
        Some(Level::Notify)
    );
    // 가장 넓은 수준을 넘지 못하고(캘린더 지우기는 묻기까지), 좁히지도 않는다(책상 메모의 막음은 쓰이지 않는다).
    assert_eq!(
        level_for_run(&s, inside, Item::CalendarDelete),
        Some(Level::Ask)
    );
    assert_eq!(level_for_run(&s, inside, Item::Notes), Some(Level::Quiet));
    // 다른 설정이 정하는 항목은 덮어쓰지 않는다.
    assert_eq!(level_for_run(&s, inside, Item::Speak), None);
    // 저장할 때는 고를 수 없는 것·넘는 것·넓지 않은 것을 버린다.
    let z = zone_of_goal(&s, "goal-zone-a").unwrap();
    let kept = effective(&crate::bounds::load(&s), &z);
    assert_eq!(kept, BTreeMap::from([(Item::GoalCreate, Level::Quiet)]));
    let mut raw = BTreeMap::new();
    raw.insert(Item::CalendarDelete, Level::Quiet);
    raw.insert(Item::Notes, Level::Block);
    raw.insert(Item::MemorySelf, Level::Notify);
    assert_eq!(
        clean(&crate::bounds::load(&s), &raw)
            .into_iter()
            .collect::<Vec<_>>(),
        vec![(Item::MemorySelf, Level::Notify)]
    );
}

#[test]
fn overrides_are_not_used_in_strict_mode_or_while_autonomy_is_paused() {
    let s = store();
    let now = Utc::now();
    zone(&s, "goal-zone-b", "집 관리", r#"{"goal_create":"quiet"}"#);
    in_zone("goal-zone-b-run", "goal-zone-b");
    let inside = Some("goal-zone-b-run");
    crate::bounds::set_paused(&s, true, "시험", now).unwrap();
    assert_eq!(
        level_for_run(&s, inside, Item::GoalCreate),
        Some(Level::Notify),
        "멈춤이면 전역만"
    );
    crate::bounds::set_paused(&s, false, "시험", now).unwrap();
    assert_eq!(
        level_for_run(&s, inside, Item::GoalCreate),
        Some(Level::Quiet)
    );
    crate::security::set_mode(&s, crate::security::Mode::Strict, "시험", now).unwrap();
    assert_eq!(
        level_for_run(&s, inside, Item::GoalCreate),
        Some(Level::Ask),
        "엄격이면 묻기 이하"
    );
}

#[test]
fn a_closed_zone_or_a_plain_goal_widens_nothing() {
    let s = store();
    let now = Utc::now();
    zone(&s, "goal-zone-c", "집 관리", r#"{"goal_create":"quiet"}"#);
    in_zone("goal-zone-c-run", "goal-zone-c");
    crate::goals::close(
        &s,
        "goal-zone-c",
        lucia_store::GoalStatus::Abandoned,
        "시험",
        now,
    )
    .unwrap();
    assert_eq!(
        level_for_run(&s, Some("goal-zone-c-run"), Item::GoalCreate),
        Some(Level::Notify)
    );
}

#[test]
fn a_task_started_by_a_zone_review_is_inside_the_zone() {
    let s = store();
    let now = Utc::now();
    zone(&s, "goal-zone-d", "집 관리", r#"{"goal_create":"quiet"}"#);
    s.create_task(
        &lucia_store::NewTask {
            id: "task-zoned01",
            title: "관리비 비교",
            brief: "b",
            initiator: lucia_core::Initiator::Autonomous,
            source: "background",
            run_id: Some("goal-zone-d-run"),
            cause: "구역 점검",
            tainted: false,
        },
        now,
    )
    .unwrap();
    assert_eq!(
        level_for_run(&s, Some("task-zoned01-r1"), Item::GoalCreate),
        Some(Level::Notify),
        "작업에 구역이 적히기 전에는 구역 밖"
    );
    assert!(s.set_task_goal("task-zoned01", "goal-zone-d").unwrap());
    assert_eq!(
        level_for_run(&s, Some("task-zoned01-r1"), Item::GoalCreate),
        Some(Level::Quiet)
    );
    assert_eq!(
        goal_of_run(&s, "task-zoned01-r1-code").as_deref(),
        Some("goal-zone-d")
    );
}

#[test]
fn the_bounds_block_shows_what_the_zone_widened_and_is_unchanged_outside() {
    let s = store();
    let now = Utc::now();
    zone(&s, "goal-zone-e", "집 관리", r#"{"goal_create":"quiet"}"#);
    let at = BlockFor {
        run: None,
        grants: None,
        tainted: false,
    };
    let plain = crate::bounds::block(&s, TZ, at, now);
    assert_eq!(crate::bounds::block_in(&s, TZ, at, None, now), plain);
    let z = zone_of_goal(&s, "goal-zone-e").unwrap();
    let zoned = crate::bounds::block_in(&s, TZ, at, Some(&z), now);
    assert!(
        zoned.contains("이 구역(‘집 관리’)에서 넓어진 것: 목표"),
        "{zoned}"
    );
    assert!(!plain.contains("이 구역"), "{plain}");
}

#[test]
fn ledger_lines_written_inside_a_zone_carry_the_zone() {
    let s = store();
    let now = Utc::now();
    zone(&s, "goal-zone-f", "집 관리", "{}");
    in_zone("goal-zone-f-run", "goal-zone-f");
    let did = || Did {
        tool: "note_add",
        item: Item::Notes,
        summary: "메모",
        undo: None,
        level: Some(Level::Quiet),
        builtin: false,
    };
    crate::bounds::record(&s, TZ, false, Some("goal-zone-f-run"), did(), now);
    crate::bounds::record(&s, TZ, false, Some("briefing-1"), did(), now);
    let rows = s.autonomy_actions(10).unwrap();
    assert_eq!(rows[1].goal.as_deref(), Some("goal-zone-f"));
    assert_eq!(rows[0].goal, None);
}

#[test]
fn widening_from_a_card_raised_inside_a_zone_writes_only_that_zone() {
    let s = store();
    zone(&s, "goal-zone-g", "집 관리", "{}");
    in_zone("goal-zone-g-run", "goal-zone-g");
    // 기억의 ‘나’ 갈래는 균형에서 묻기, 가장 넓은 수준이 하고 알림이다.
    let (widen, zone_id) = ask_widen(
        &s,
        "goal-zone-g-run",
        "memory_write",
        &serde_json::json!({}),
        Item::MemorySelf,
        false,
        Some("전역".into()),
    );
    assert_eq!(zone_id.as_deref(), Some("goal-zone-g"));
    assert!(widen.unwrap().contains("구역 ‘집 관리’ 안에서만"));
    let (outside, none) = ask_widen(
        &s,
        "briefing-1",
        "memory_write",
        &serde_json::json!({}),
        Item::MemorySelf,
        false,
        Some("전역".into()),
    );
    assert_eq!((outside.as_deref(), none), (Some("전역"), None));
    let payload = serde_json::json!({"zone": "goal-zone-g", "tainted": false});
    let note = widen_from_card(&s, &payload, Item::MemorySelf).unwrap();
    assert!(note.contains("구역 ‘집 관리’ 안에서는"), "{note}");
    assert_eq!(
        crate::bounds::load(&s).chosen(Item::MemorySelf),
        Some(Level::Ask),
        "전역 틀은 그대로"
    );
    assert_eq!(
        zone_of_goal(&s, "goal-zone-g")
            .unwrap()
            .overrides
            .get(&Item::MemorySelf),
        Some(&Level::Notify)
    );
    assert_eq!(
        level_for_run(&s, Some("goal-zone-g-run"), Item::MemorySelf),
        Some(Level::Notify)
    );
    // 구역 밖의 카드는 여기서 다루지 않는다(전역 길).
    assert!(widen_from_card(&s, &serde_json::json!({}), Item::MemorySelf).is_none());
}

#[test]
fn a_zone_creation_card_never_offers_to_widen() {
    let s = store();
    let args = serde_json::json!({"title": "집 관리", "kind": "zone", "interests": ["관리사무소"]});
    assert_eq!(
        create_summary(&args).as_deref(),
        Some("맡은 구역으로: 집 관리 — 점검 24시간마다, 관심사 관리사무소")
    );
    let (widen, zone) = ask_widen(
        &s,
        "briefing-1",
        "goal_create",
        &args,
        Item::GoalCreate,
        false,
        Some("전역".into()),
    );
    assert_eq!((widen, zone), (None, None));
    let note = widen_from_card(
        &s,
        &serde_json::json!({"zone_create": true}),
        Item::GoalCreate,
    )
    .unwrap();
    assert!(note.contains("이번만"), "{note}");
    assert_eq!(
        card_widen(&serde_json::json!({"zone_create": true, "widen": null})),
        Some(None)
    );
}
