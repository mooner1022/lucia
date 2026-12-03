//! 아침(결정 0079 B3-나) 시험: 묶음 카드를 올릴 때(새 항목·하루 한 장·방해 금지·올리지 못한 카드), [모두 진행]의
//! 줄마다 결과, [모두 넘기기]가 남기는 것, 브리핑의 "밤사이".

use chrono::{DateTime, Duration, TimeZone, Utc};
use lucia_store::{NewDreamOp, ReviewItem, Store};
use serde_json::json;

use super::*;

const NIGHT: &str = "2026-12-03";

fn tz() -> Tz {
    chrono_tz::Asia::Seoul
}

/// 2026-12-03 08:40(KST).
fn t0() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 2, 23, 40, 0).unwrap()
}

fn dream_op(
    store: &Store,
    kind: &str,
    status: &str,
    summary: &str,
    payload: serde_json::Value,
) -> i64 {
    store
        .add_dream_op(
            &NewDreamOp {
                night: NIGHT,
                run_id: None,
                kind,
                slugs: &["home".to_owned()],
                summary,
                payload: &payload,
                status,
                reason: "",
                undo: None,
            },
            t0() - Duration::hours(4),
        )
        .unwrap()
}

fn goal(store: &Store, id: &str) {
    let at = t0() - Duration::days(30);
    store
        .create_goal(
            id,
            &lucia_store::NewGoal {
                title: "목표",
                purpose: "",
                success: "",
                deadline: None,
                interests: "",
                review_every_hours: 24,
                next_review_at: at + Duration::hours(24),
                conversation: None,
                kind: lucia_store::GoalKind::Goal,
            },
            at,
        )
        .unwrap()
        .unwrap();
}

/// 보류 하나, 물어보기 하나, 진행할 수 있는 제안 하나(목표), 구조 제안 하나.
fn four(store: &Store) {
    store.begin_dream(NIGHT, t0() - Duration::hours(4)).unwrap();
    dream_op(
        store,
        "rewrite",
        op_status::HELD,
        "고쳐쓰기([[home]])",
        json!({}),
    );
    dream_op(
        store,
        "ask",
        op_status::ASK,
        "물어보기([[home]])",
        json!({ "question": "이사한 곳이 판교인가요?" }),
    );
    goal(store, "g1");
    let item = ReviewItem {
        kind: "goal_idle".into(),
        id: "g1".into(),
        text: String::new(),
    };
    crate::suggestions::nightly(store, NIGHT, &[item], t0() - Duration::hours(4));
    crate::suggestions::from_eval(
        store,
        "eval-1",
        NIGHT,
        crate::suggestions::kind::STRUCTURE,
        &[],
        Some("브리핑 재료가 겹친다"),
        Some("같은 소식이 두 블록에 실린다"),
        "",
        t0() - Duration::hours(4),
    )
    .unwrap();
}

#[test]
fn a_bundle_goes_once_a_day_and_only_with_new_items() {
    let store = Store::open_in_memory().unwrap();
    assert_eq!(due(&store, tz(), t0()), Err("확인이 필요한 것이 없음"));
    four(&store);
    let list = due(&store, tz(), t0()).unwrap();
    assert_eq!(list.len(), 4);
    assert_eq!(
        list.iter().filter(|i| i.can_apply).count(),
        2,
        "보류와 목표 제안만 진행할 수 있다"
    );
    let id = request(&store, tz(), &list, t0()).unwrap();
    let a = store.approval(&id).unwrap().unwrap();
    assert_eq!(a.kind, KIND);
    assert_eq!(a.expires_at, t0() + Duration::hours(BUNDLE_HOURS));
    assert_eq!(
        due(&store, tz(), t0() + Duration::hours(1)),
        Err("오늘 이미 올림")
    );
    // 다음 날: 새 항목이 없으면 올리지 않는다.
    let tomorrow = t0() + Duration::days(1);
    assert_eq!(
        due(&store, tz(), tomorrow),
        Err("지난 묶음 뒤로 새 항목이 없음")
    );
    // 새 제안이 생기면 다시 올린다(지난 항목도 함께 싣는다).
    crate::suggestions::from_eval(
        &store,
        "eval-2",
        "2026-12-04",
        crate::suggestions::kind::STRUCTURE,
        &[],
        Some("알림 규칙이 두 곳에 있다"),
        Some("반응 규칙과 관심사가 겹친다"),
        "",
        tomorrow,
    )
    .unwrap();
    assert_eq!(due(&store, tz(), tomorrow).unwrap().len(), 5);
    // 방해 금지 시간에는 올리지 않는다.
    store
        .set_setting(crate::autonomy::keys::QUIET_HOURS, "08:00-10:00", tomorrow)
        .unwrap();
    assert_eq!(due(&store, tz(), tomorrow), Err("방해 금지 시간"));
}

#[test]
fn a_bundle_that_could_not_be_posted_does_not_use_up_the_day() {
    let store = Store::open_in_memory().unwrap();
    four(&store);
    let list = due(&store, tz(), t0()).unwrap();
    let id = request(&store, tz(), &list, t0()).unwrap();
    // 올리는 쪽이 카드를 올리지 못하면 카드 없이 거절로 닫는다.
    store.decide_approval(&id, false, t0()).unwrap();
    // 유휴 확인마다 다시 만들지 않는다: 조금 기다린 뒤 다시 올린다.
    assert_eq!(
        due(&store, tz(), t0() + Duration::minutes(5)),
        Err("올리지 못한 묶음을 다시 올리기를 기다림")
    );
    let retry = t0() + Duration::minutes(RETRY_MINUTES);
    assert_eq!(due(&store, tz(), retry).unwrap().len(), 4);
    // 올라간 카드는 거절돼도 그날 몫이다.
    let id = request(&store, tz(), &list, retry).unwrap();
    store.set_approval_card(&id, "c", "m-1").unwrap();
    store
        .decide_approval(&id, false, retry + Duration::minutes(1))
        .unwrap();
    assert_eq!(
        due(&store, tz(), retry + Duration::minutes(2)),
        Err("오늘 이미 올림")
    );
}

#[test]
fn applying_all_reports_each_line_and_leaves_asks_and_structure() {
    let mut store = Store::open_in_memory().unwrap();
    four(&store);
    let list = items(&store);
    let lines = apply_all(&mut store, tz(), &list, t0());
    assert_eq!(lines.len(), 4);
    let line_of = |needle: &str| {
        lines
            .iter()
            .find(|l| l.contains(needle))
            .unwrap_or_else(|| panic!("{needle}: {lines:?}"))
            .clone()
    };
    assert!(line_of("물어볼 것").contains("그대로 남김"));
    assert!(line_of("구조 제안").contains("그대로 남김"));
    assert!(line_of("진행 없는 목표").contains("목표"), "{lines:?}");
    assert!(line_of("보류한 기억 정리").contains(" → "), "{lines:?}");
    assert_eq!(
        store.goal("g1").unwrap().unwrap().status,
        lucia_store::GoalStatus::Abandoned
    );
    let decided = store
        .suggestions_decided_since(t0() - Duration::days(1))
        .unwrap();
    assert_eq!(decided.len(), 1);
    assert_eq!(
        decided[0].decided_by.as_deref(),
        Some(crate::suggestions::by::CARD)
    );
    let left: Vec<String> = items(&store).into_iter().map(|i| i.source).collect();
    assert!(left.contains(&source::ASK.to_owned()), "{left:?}");
    assert!(
        left.contains(&source::SUGGESTION.to_owned()),
        "구조 제안은 남는다: {left:?}"
    );
}

#[test]
fn skipping_all_drops_held_ops_and_skips_suggestions_but_keeps_asks_and_structure() {
    let store = Store::open_in_memory().unwrap();
    four(&store);
    let list = items(&store);
    assert_eq!(skip_all(&store, &list, t0()), 2);
    let left = items(&store);
    assert_eq!(left.len(), 2, "{left:?}");
    assert!(left.iter().all(|i| !i.can_apply));
}

#[test]
fn the_fallback_waits_for_eight_and_for_a_briefing_still_due_today() {
    let store = Store::open_in_memory().unwrap();
    let seven = Utc.with_ymd_and_hms(2026, 12, 2, 22, 0, 0).unwrap();
    assert!(!fallback_due(&store, tz(), seven));
    assert!(fallback_due(&store, tz(), t0()));
}

#[test]
fn overnight_counts_what_the_nights_did_and_what_waits() {
    let store = Store::open_in_memory().unwrap();
    assert_eq!(overnight(&store, &[]), Overnight::default());
    four(&store);
    dream_op(&store, "merge", op_status::APPLIED, "합치기", json!({}));
    let nights = store.dreams(10).unwrap();
    let o = overnight(&store, &nights);
    assert!(
        o.block.iter().any(|l| l == "한 일: 기억 1개를 합침"),
        "{o:?}"
    );
    assert!(o.block.iter().any(|l| l == "새 제안 2개"), "{o:?}");
    assert!(
        o.block
            .iter()
            .any(|l| l.starts_with("확인이 필요한 것 4개")),
        "{o:?}"
    );
    assert_eq!(o.quiet.len(), 1, "교훈이 없으면 확인할 것 한 줄: {o:?}");
}

#[test]
fn the_weekly_block_sums_the_nights_lessons_ops_and_suggestions() {
    let store = Store::open_in_memory().unwrap();
    assert_eq!(week_block(&store, t0(), tz()), "");
    four(&store);
    dream_op(&store, "merge", op_status::APPLIED, "합치기", json!({}));
    let goal_s = store
        .open_suggestions()
        .unwrap()
        .into_iter()
        .find(|s| s.kind == crate::suggestions::kind::STALLED_GOAL)
        .unwrap()
        .id;
    crate::suggestions::skip(&store, goal_s, crate::suggestions::by::ADMIN, t0()).unwrap();
    let block = week_block(&store, t0() + Duration::hours(1), tz());
    assert!(block.starts_with("<dreams_week>\n"), "{block}");
    assert!(block.contains("밤: 1번(비용 합계 $0.00)"), "{block}");
    assert!(block.contains("- 2026-12-03: 청소만 ($0.00)"), "{block}");
    assert!(
        block.contains("기억 통합: 적용 1개 가운데 되돌림 0개(0%)"),
        "{block}"
    );
    assert!(
        block.contains("제안의 결과: 진행 0 · 넘김 1 · 무시(기한) 0"),
        "{block}"
    );
    assert!(
        block.contains("구조 제안(기다림): 브리핑 재료가 겹친다"),
        "{block}"
    );
    assert!(block.trim_end().ends_with("</dreams_week>"), "{block}");
}

#[test]
fn the_bundle_card_lists_eight_lines_and_points_to_the_dreams_page() {
    let store = Store::open_in_memory().unwrap();
    let list: Vec<Item> = (0..10)
        .map(|i| Item {
            source: source::SUGGESTION.into(),
            id: i,
            key: format!("sugg:{i}"),
            line: format!("제안 *{i}*"),
            can_apply: i % 2 == 0,
            at: t0(),
        })
        .collect();
    let id = request(&store, tz(), &list, t0()).unwrap();
    let approval = store.approval(&id).unwrap().unwrap();
    let card = BundleKind.card(
        &approval,
        lucia_core::ConversationId("c".into()),
        tz(),
        crate::approvals::CardState::Open,
    );
    assert!(card.headline.contains("10개"), "{}", card.headline);
    assert_eq!(card.body.matches("• ").count(), LINES_MAX);
    assert!(card.body.contains("그 밖에 2개"), "{}", card.body);
    assert!(card.body.contains(WAITING_HREF), "{}", card.body);
    assert!(
        card.body.contains("(남음)"),
        "진행할 것이 없는 줄은 남는다고 적는다"
    );
    assert!(
        !card.body.contains("제안 *0*"),
        "바깥 글은 이스케이프한다: {}",
        card.body
    );
    assert_eq!(card.buttons.len(), 2);
}

#[test]
fn accounts_the_night_check_left_for_a_person_are_listed_until_someone_logs_in() {
    use lucia_store::{NewSiteAccount, SessionCheck, SessionState};
    let store = Store::open_in_memory().unwrap();
    let at = t0() - Duration::hours(5);
    for id in ["a.example.com", "b.example.com", "c.example.com"] {
        store
            .ensure_site_account(
                &NewSiteAccount {
                    id,
                    site: id,
                    login_url: None,
                    credential: "site-x",
                },
                at,
            )
            .unwrap();
    }
    store
        .set_site_account_label("a.example.com", "학교", at)
        .unwrap();
    store
        .set_site_account_state("a.example.com", SessionState::NeedsHuman, "", false, at)
        .unwrap();
    store
        .set_site_account_state("b.example.com", SessionState::Expired, "", false, at)
        .unwrap();
    store
        .note_site_check(
            "a.example.com",
            SessionCheck::NeedsHuman,
            "인증 코드가 필요함",
            at,
        )
        .unwrap();
    store
        .note_site_check("b.example.com", SessionCheck::Rejected, "", at)
        .unwrap();
    // 살아 있던 계정은 싣지 않는다.
    store
        .note_site_check("c.example.com", SessionCheck::Alive, "", at)
        .unwrap();
    let list = items(&store);
    let lines: Vec<&str> = list.iter().map(|i| i.line.as_str()).collect();
    assert_eq!(list.len(), 2, "{lines:?}");
    assert!(
        list.iter()
            .all(|i| i.source == source::LOGIN && !i.can_apply)
    );
    assert!(lines[0].contains("학교") && lines[0].contains("사람이 로그인해야"));
    assert!(lines[1].contains("b.example.com") && lines[1].contains("거절"));
    // 묶음 카드의 [모두 진행]·[모두 넘기기]는 이 줄을 건드리지 않는다.
    assert_eq!(skip_all(&store, &list, t0()), 0);
    // 사람이 다시 로그인하면 빠진다.
    store
        .set_site_account_state("a.example.com", SessionState::Ok, "", true, t0())
        .unwrap();
    assert_eq!(items(&store).len(), 1);
}
