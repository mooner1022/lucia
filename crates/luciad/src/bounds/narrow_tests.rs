//! 자동 좁히기 시험(결정 0078 A4 4절).

use std::sync::{Arc, Mutex};

use chrono::{Duration, Utc};
use lucia_store::{NewAutonomyAction, Store};

use super::*;
use crate::bounds::{Item, Level};

const TZ: chrono_tz::Tz = chrono_tz::Asia::Seoul;

fn store() -> Store {
    Store::open_in_memory().unwrap()
}

/// 목표 만들기 장부 줄 하나(되돌리면 그 목표를 닫는다).
fn goal_line(s: &Store, n: usize, level: &str, goal: Option<&str>) -> i64 {
    let now = Utc::now();
    let id = format!("goal-nar{n:04}");
    s.create_goal(
        &id,
        &lucia_store::NewGoal {
            title: "할 일",
            purpose: "",
            success: "끝",
            deadline: None,
            interests: "",
            review_every_hours: 24,
            next_review_at: now + Duration::hours(24),
            conversation: None,
            kind: lucia_store::GoalKind::Goal,
        },
        now,
    )
    .unwrap()
    .unwrap();
    let undo = serde_json::json!({"kind": "goal", "op": "create", "id": id}).to_string();
    s.add_autonomy_action(
        &NewAutonomyAction {
            run: Some("think-do-1"),
            task: None,
            tool: "goal_create",
            item: Item::GoalCreate.id(),
            nature: "own_reversible",
            level,
            summary: "목표 만듦",
            cause: "생각",
            undo: Some(&undo),
            goal,
        },
        now,
    )
    .unwrap()
}

async fn undo(shared: &Arc<Mutex<Store>>, row: i64, by: &str) -> String {
    crate::undo::undo(shared, TZ, &crate::undo::Handles::default(), row, by)
        .await
        .unwrap()
}

fn level(shared: &Arc<Mutex<Store>>) -> Option<Level> {
    crate::bounds::load(&shared.lock().unwrap()).chosen(Item::GoalCreate)
}

fn alerts(shared: &Arc<Mutex<Store>>) -> Vec<String> {
    shared
        .lock()
        .unwrap()
        .recent_alerts(20)
        .unwrap()
        .into_iter()
        .map(|a| a.text)
        .collect()
}

#[tokio::test]
async fn two_human_undos_narrow_one_step_and_alert_once() {
    let s = store();
    let rows: Vec<i64> = (0..3).map(|n| goal_line(&s, n, "notify", None)).collect();
    let shared = Arc::new(Mutex::new(s));
    assert_eq!(level(&shared), Some(Level::Notify), "균형 묶음");
    let first = undo(&shared, rows[0], "관리 화면").await;
    assert!(!first.contains("내렸다"), "{first}");
    assert_eq!(level(&shared), Some(Level::Notify));
    let second = undo(&shared, rows[1], "카드").await;
    assert!(second.contains("한 단계 내렸다"), "{second}");
    assert_eq!(level(&shared), Some(Level::Ask));
    let sent = alerts(&shared);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(sent[0].contains("관리 페이지 \"자율\""), "{}", sent[0]);
    let m = marks(&shared.lock().unwrap());
    let m = &m[&Item::GoalCreate];
    assert_eq!(
        (m.from.as_str(), m.to.as_str(), m.undos),
        ("notify", "ask", 2)
    );
    // 묻기 아래로는 내리지 않는다.
    let third = undo(&shared, rows[2], "관리 화면").await;
    assert!(!third.contains("내렸다"), "{third}");
    assert_eq!(level(&shared), Some(Level::Ask));
    assert_eq!(alerts(&shared).len(), 1);
}

#[tokio::test]
async fn undos_before_a_narrowing_are_not_counted_again() {
    let s = store();
    let mut b = crate::bounds::load(&s);
    b.set(Item::GoalCreate, Level::Quiet).unwrap();
    crate::bounds::save(&s, &b, "시험", Utc::now()).unwrap();
    let rows: Vec<i64> = (0..4)
        .map(|n| goal_line(&s, 10 + n, "quiet", None))
        .collect();
    let shared = Arc::new(Mutex::new(s));
    undo(&shared, rows[0], "관리 화면").await;
    undo(&shared, rows[1], "관리 화면").await;
    assert_eq!(level(&shared), Some(Level::Notify));
    // 좁힌 뒤 한 번: 앞의 두 번은 세지 않는다.
    undo(&shared, rows[2], "관리 화면").await;
    assert_eq!(level(&shared), Some(Level::Notify));
    undo(&shared, rows[3], "관리 화면").await;
    assert_eq!(level(&shared), Some(Level::Ask));
}

#[test]
fn undos_by_the_dream_and_lines_written_by_approval_are_not_counted() {
    let s = store();
    let now = Utc::now();
    let a = goal_line(&s, 20, "notify", None);
    let b = goal_line(&s, 21, "notify", None);
    s.mark_autonomy_undone(a, "꿈 밤 되돌리기(2026-12-02)", now)
        .unwrap();
    s.mark_autonomy_undone(b, "관리 화면", now).unwrap();
    let row_b = s.autonomy_action(b).unwrap().unwrap();
    assert!(
        after_undo(&s, &row_b, "관리 화면", now).is_none(),
        "꿈의 되돌림은 세지 않는다"
    );
    let row_a = s.autonomy_action(a).unwrap().unwrap();
    assert!(after_undo(&s, &row_a, "꿈 밤 되돌리기(2026-12-02)", now).is_none());
    let c = goal_line(&s, 22, crate::asks::APPROVED, None);
    s.mark_autonomy_undone(c, "카드", now).unwrap();
    let row_c = s.autonomy_action(c).unwrap().unwrap();
    assert!(
        after_undo(&s, &row_c, "카드", now).is_none(),
        "승인으로 한 쓰기의 되돌림은 세지 않는다"
    );
    assert_eq!(
        crate::bounds::load(&s).chosen(Item::GoalCreate),
        Some(Level::Notify)
    );
    // 끄면 세지 않는다.
    set_settings(
        &s,
        Settings {
            on: false,
            ..Settings::default()
        },
        "시험",
        now,
    )
    .unwrap();
    let d = goal_line(&s, 23, "notify", None);
    s.mark_autonomy_undone(d, "카드", now).unwrap();
    let row_d = s.autonomy_action(d).unwrap().unwrap();
    assert!(after_undo(&s, &row_d, "카드", now).is_none());
}

#[test]
fn a_zone_override_is_removed_before_the_global_bounds_narrow() {
    let s = store();
    let now = Utc::now();
    crate::bounds::zones::tests::zone(&s, "goal-zone-n", "집 관리", r#"{"goal_create":"quiet"}"#);
    let a = goal_line(&s, 30, "quiet", Some("goal-zone-n"));
    let b = goal_line(&s, 31, "quiet", Some("goal-zone-n"));
    s.mark_autonomy_undone(a, "카드", now).unwrap();
    s.mark_autonomy_undone(b, "카드", now).unwrap();
    let row = s.autonomy_action(b).unwrap().unwrap();
    let n = after_undo(&s, &row, "카드", now).unwrap();
    assert_eq!(n.mark.zone.as_deref(), Some("goal-zone-n"));
    assert!(n.notice.contains("맡은 구역 ‘집 관리’"), "{}", n.notice);
    assert!(
        crate::bounds::zones::zone_of_goal(&s, "goal-zone-n")
            .unwrap()
            .overrides
            .is_empty()
    );
    assert_eq!(
        crate::bounds::load(&s).chosen(Item::GoalCreate),
        Some(Level::Notify),
        "전역 틀은 그대로"
    );
}

#[test]
fn raising_the_level_again_clears_the_narrowed_mark() {
    let s = store();
    let now = Utc::now();
    let a = goal_line(&s, 40, "notify", None);
    let b = goal_line(&s, 41, "notify", None);
    s.mark_autonomy_undone(a, "카드", now).unwrap();
    s.mark_autonomy_undone(b, "카드", now).unwrap();
    let row = s.autonomy_action(b).unwrap().unwrap();
    after_undo(&s, &row, "카드", now).unwrap();
    assert!(marks(&s)[&Item::GoalCreate].shown());
    let mut bounds = crate::bounds::load(&s);
    bounds.set(Item::GoalCreate, Level::Notify).unwrap();
    crate::bounds::save(&s, &bounds, "관리 화면", now + Duration::seconds(1)).unwrap();
    let m = &marks(&s)[&Item::GoalCreate];
    assert!(!m.shown(), "사용자가 다시 올리면 표시를 지운다");
    // 다시 올리기 전의 되돌림은 다시 세지 않는다.
    let c = goal_line(&s, 42, "notify", None);
    s.mark_autonomy_undone(c, "카드", now + Duration::seconds(2))
        .unwrap();
    let row = s.autonomy_action(c).unwrap().unwrap();
    assert!(after_undo(&s, &row, "카드", now + Duration::seconds(2)).is_none());
}

#[test]
fn settings_keep_their_ranges() {
    let s = store();
    let now = Utc::now();
    assert_eq!(settings(&s), Settings::default());
    assert!(
        set_settings(
            &s,
            Settings {
                on: true,
                undos: 1,
                days: 7
            },
            "시험",
            now
        )
        .is_err()
    );
    assert!(
        set_settings(
            &s,
            Settings {
                on: true,
                undos: 3,
                days: 14
            },
            "시험",
            now
        )
        .unwrap()
    );
    assert_eq!(
        settings(&s),
        Settings {
            on: true,
            undos: 3,
            days: 14
        }
    );
}
