//! 묻기의 문지기와 아침 브리핑 줄.

use chrono::Utc;
use lucia_store::{NewApproval, NewAskRefusal, Store};
use serde_json::json;

use super::*;

const TZ: chrono_tz::Tz = chrono_tz::Asia::Seoul;

fn pending(store: &Store, id: &str, run: &str, key: &str, deferred: bool) {
    let now = Utc::now();
    store
        .create_approval(
            &NewApproval {
                id: id.into(),
                kind: KIND_BOUNDS_ASK.into(),
                payload: json!({}),
                summary: format!("목표 만들기: {key}"),
                run_id: Some(run.into()),
                expires_at: now + Duration::hours(12),
            },
            now,
        )
        .unwrap();
    tag(
        store,
        id,
        &Ask {
            item: Item::GoalCreate,
            key,
            tool: "goal_create",
            run,
            tainted: false,
        },
        deferred,
        now,
    );
}

/// 사람이 대화 중인 실행의 카드는 문지기를 거치지 않는다: 거절 기억이 있고 예산을 다 써도 그대로 만들고 꼬리표가 없다.
/// 사람 없는 실행은 같은 조건에서 거절 사실로 답한다.
#[test]
fn humans_skip_the_gatekeeper_and_unattended_runs_do_not() {
    let store = Store::open_in_memory().unwrap();
    let now = Utc::now();
    set_limits(&store, 1, 1, "시험", now).unwrap();
    pending(&store, "a1", "briefing-k1", "가득", false);
    store
        .add_ask_refusal(
            &NewAskRefusal {
                item: "browse_other",
                tool: "site_egress",
                key: "x.example.org",
                summary: "사이트 열기",
                run_id: None,
                card_id: None,
            },
            now,
        )
        .unwrap();
    let human = keep(
        &store,
        TZ,
        Item::BrowseOther,
        "x.example.org",
        "site_egress",
        Some("chat-k1"),
        true,
        now,
    );
    assert!(matches!(human, Ok(None)), "{human:?}");
    let unattended = keep(
        &store,
        TZ,
        Item::BrowseOther,
        "x.example.org",
        "site_egress",
        Some("briefing-k2"),
        false,
        now,
    );
    assert!(unattended.is_err_and(|t| t.contains("거절했다")));
    let budget = keep(
        &store,
        TZ,
        Item::BrowseOther,
        "y.example.org",
        "site_egress",
        Some("briefing-k3"),
        false,
        now,
    )
    .unwrap()
    .unwrap();
    assert!(budget.deferred, "하루 상한을 넘어 미룬다");
    assert_eq!(today_count(&store, TZ, now), 1, "사람 카드는 세지 않는다");
}

/// 아침 브리핑: 예산을 넘어 미뤘던 묻기의 건수와 한 줄들이 `<autonomy>` 블록과 모델 없는 한 줄에 실린다.
#[test]
fn the_briefing_carries_deferred_asks() {
    let store = Store::open_in_memory().unwrap();
    assert_eq!(with_deferred(&store, TZ, None), None);
    assert_eq!(with_deferred_line(&store, None), None);
    pending(&store, "d1", "briefing-k4", "미룬 목표", true);
    pending(&store, "p1", "briefing-k4", "올린 목표", false);
    let block = with_deferred(&store, TZ, Some("앞 줄".into())).unwrap();
    assert!(
        block.starts_with("앞 줄\n묻지 못하고 미룬 것 1건"),
        "{block}"
    );
    assert!(
        block.contains("미룬 목표") && !block.contains("올린 목표"),
        "{block}"
    );
    let line = with_deferred_line(&store, None).unwrap();
    assert!(line.contains("미룬 것 1건"), "{line}");
    let whole =
        crate::bounds::briefing_block(&store, TZ, Utc::now() - Duration::hours(12)).unwrap();
    assert!(
        whole.contains("<autonomy>") && whole.contains("미룬 목표"),
        "{whole}"
    );
}

/// 미룬 것은 밤에 올리지 않는다(A3-나 0-1): 방해 금지 시간이면 올리지 않고, 아침 브리핑 일정이 있으면 오늘 브리핑이 돈 뒤에
/// 올린다(정오부터는 브리핑이 돌지 않았어도 올린다). 일정이 없으면 방해 금지 밖에서 바로.
#[test]
fn deferred_asks_wait_for_quiet_hours_and_the_morning_briefing() {
    use chrono::TimeZone as _;
    let store = Store::open_in_memory().unwrap();
    let at = |h: u32| {
        TZ.with_ymd_and_hms(2026, 12, 3, h, 0, 0)
            .unwrap()
            .with_timezone(&Utc)
    };
    assert!(
        release_time(&store, TZ, at(3)),
        "방해 금지·브리핑 없으면 올린다"
    );
    store
        .set_setting(crate::autonomy::keys::QUIET_HOURS, "23:00-07:00", at(1))
        .unwrap();
    assert!(
        !release_time(&store, TZ, at(3)),
        "방해 금지 시간에는 올리지 않는다"
    );
    assert!(release_time(&store, TZ, at(8)));
    store
        .upsert_schedule(&lucia_store::Schedule {
            id: "briefing".into(),
            kind: lucia_store::ScheduleKind::Cron,
            spec: "0 30 8 * * *".into(),
            timezone: "Asia/Seoul".into(),
            action: crate::worker::actions::MORNING_BRIEFING.into(),
            payload: json!({}),
            max_delay_secs: 3600,
            next_due_at: None,
            last_fired_at: None,
            enabled: true,
        })
        .unwrap();
    assert!(
        !release_time(&store, TZ, at(8)),
        "브리핑 전에는 올리지 않는다"
    );
    assert!(
        release_time(&store, TZ, at(12)),
        "정오부터는 브리핑 없이도 올린다"
    );
    let ran = crate::worker::LastRun {
        at: at(9),
        ok: true,
        text: "브리핑을 보냄".into(),
    };
    store
        .set_setting(
            &crate::worker::last_run_key(crate::worker::actions::MORNING_BRIEFING),
            &serde_json::to_string(&ran).unwrap(),
            at(9),
        )
        .unwrap();
    assert!(release_time(&store, TZ, at(10)), "오늘 브리핑 뒤에 올린다");
    // 미룬 것이 있어도 방해 금지 시간이면 하나도 올리지 않는다.
    pending(&store, "d1", "briefing-k9", "밤", true);
    assert!(release_deferred(&store, TZ, at(23) + Duration::days(1)).is_empty());
}
