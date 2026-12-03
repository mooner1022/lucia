//! 성적표 시험(결정 0079 B3-가).

use super::*;

fn row(kind: &'static str, tag: &str, detail: &str, run: &str) -> SignalRow {
    SignalRow {
        kind,
        at: Utc::now(),
        key: format!("{kind}:1"),
        title: "제목".into(),
        detail: detail.into(),
        tag: tag.into(),
        run: run.into(),
    }
}

#[test]
fn each_signal_becomes_an_event_of_its_kind_and_weight() {
    use weight::*;
    let kind = |r: SignalRow| classify(&r).map(|(k, w, _)| (k, w));
    assert_eq!(
        kind(row("thought_label", "should_not", "", "")),
        Some(("thought_label", STRONG))
    );
    assert_eq!(
        kind(row("ponder_label", "bad", "", "")),
        Some(("ponder_label", STRONG))
    );
    assert_eq!(
        kind(row("notice_rule", "mute", "", "")),
        Some(("notice_rule", STRONG))
    );
    // 카드: 사람 없는 실행이 올린 것의 거절만. 대화 중의 카드, 만료, 따로 세는 종류는 사건이 아니다.
    let card = |status: &str, kind: &str, run: &str| SignalRow {
        tag: kind.into(),
        detail: status.into(),
        run: run.into(),
        ..row("approval", "", "", "")
    };
    assert_eq!(
        classify(&card("denied", "mail_send", "routine-1")).map(|x| x.0),
        Some("card_denied")
    );
    assert_eq!(classify(&card("denied", "mail_send", "chat-1")), None);
    assert_eq!(classify(&card("expired", "mail_send", "routine-1")), None);
    assert_eq!(
        counted_kind(&card("expired", "mail_send", "routine-1")),
        Some("card_expired")
    );
    assert_eq!(
        classify(&card("denied", crate::thought_card::KIND, "think-1")),
        None
    );
    assert_eq!(
        classify(&card("denied", crate::approvals::KIND_TASK_DONE, "task-1")).map(|x| x.0),
        Some("task_not_yet")
    );
    assert_eq!(
        classify(&card("approved", crate::reports::SUGGESTION_KIND, "")).map(|x| x.0),
        Some("suggestion")
    );
    assert_eq!(
        kind(row("autonomy_undone", "user", "", "ponder-1")),
        Some(("autonomy_undone", STRONG))
    );
    // 꿈이 한 일의 되돌림은 꿈 쪽 사건으로 센다.
    assert_eq!(
        kind(row("autonomy_undone", "user", "", "consolidate-1")),
        None
    );
    assert_eq!(
        kind(row("dream_op", "undone", "", "")),
        Some(("dream_op_undone", STRONG))
    );
    assert_eq!(
        kind(row("memory_user", "", "관리 화면에서 고침", "")),
        Some(("memory_user", STRONG))
    );
    assert_eq!(
        kind(row("memory_user", "", "꿈 밤 되돌림(2026-12-02)", "")),
        None
    );
    assert_eq!(
        kind(row("memory_user", "", "자율 장부 되돌림: 3", "")),
        None
    );
    assert_eq!(kind(row("blocked", "", "", "")), Some(("blocked", MEDIUM)));
    assert_eq!(
        kind(row("routine_failed", "", "오류", "")),
        Some(("routine_failed", MEDIUM))
    );
    assert_eq!(
        kind(row("speech", "no_reply", "", "")),
        Some(("speech_reply", WEAK))
    );
    assert_eq!(kind(row("speech", "open", "", "")), None);
}

#[test]
fn a_scorecard_collects_new_signals_and_counts_corrections() {
    let store = Store::open_in_memory().unwrap();
    let tz = chrono_tz::Asia::Seoul;
    let now = Utc::now();
    let since = now - Duration::hours(1);
    // 재료를 읽는 질의가 지금의 표에 맞는다(빈 저장소에서도).
    assert!(store.signal_rows(since, now).unwrap().is_empty());
    let empty = collect(&store, tz, "2026-12-03", since, now);
    assert!(empty.is_empty() && empty.events.is_empty());
    assert!(empty.text(tz).contains("(사건 없음)"));
    assert_eq!(empty.corrections_text(), "");

    let t = now - Duration::minutes(10);
    store
        .add_activity(
            "blocked",
            "로그인이 막혀 메일을 읽지 못함",
            Some("routine-1"),
            t,
        )
        .unwrap();
    for i in 0..2 {
        store
            .record_run(&lucia_store::RunRecord::without_model(
                &format!("followup-{i}"),
                "routine",
                "followup",
                t,
                t,
                "error",
            ))
            .unwrap();
    }
    for (slug, reason) in [
        ("drinks", "관리 화면에서 고침"),
        ("food", "꿈 밤 되돌림(2026-12-02)"),
    ] {
        store
            .write_memory(
                &lucia_store::MemoryWrite {
                    slug,
                    section: lucia_store::MemorySection::Topic,
                    title: slug,
                    summary: slug,
                    body: "본문",
                },
                None,
                lucia_store::MemoryAuthor::User,
                None,
                reason,
                t,
            )
            .unwrap();
    }
    // 지난 평가 전의 것은 사건이 아니다.
    store
        .add_activity("blocked", "옛 막힘", None, since - Duration::minutes(5))
        .unwrap();
    store.begin_dream("2026-12-03", t).unwrap();
    store
        .add_dream_corrections(
            "2026-12-03",
            &["택배 접수 알림은 말하지 않아도 된다".to_owned()],
            10,
        )
        .unwrap();

    let sc = collect(&store, tz, "2026-12-03", since, now);
    let kinds: Vec<&str> = sc.events.iter().map(|e| e.kind.as_str()).collect();
    assert_eq!(
        kinds.iter().filter(|k| **k == "blocked").count(),
        1,
        "{kinds:?}"
    );
    assert_eq!(
        kinds.iter().filter(|k| **k == "memory_user").count(),
        1,
        "꿈의 되돌림은 빼고"
    );
    assert_eq!(
        kinds.iter().filter(|k| **k == "run_failed").count(),
        1,
        "목적별로 묶는다"
    );
    assert_eq!(kinds.last(), Some(&"correction"), "정정은 끝에");
    assert!(sc.events.iter().enumerate().all(|(i, e)| e.n == i + 1));
    assert!(sc.events.iter().any(|e| e.text.contains("followup 2번")));
    assert!(!sc.is_empty());
    assert_eq!(sc.weights().0, 1);
    assert_eq!(
        sc.counts_7d.get("blocked"),
        Some(&2),
        "최근 7일 건수는 지난 평가 전 것도 센다"
    );
    let text = sc.text(tz);
    assert!(
        text.starts_with("<scorecard>") && text.contains("막힘 보고"),
        "{text}"
    );
    assert!(!text.contains("택배"), "정정은 따로 싣는다");
    assert!(sc.corrections_text().contains("택배 접수 알림"));
}

#[test]
fn only_weak_events_leave_nothing_to_evaluate() {
    let sc = Scorecard {
        events: vec![Event {
            n: 1,
            kind: "speech_reply".into(),
            weight: weight::WEAK.into(),
            at: Utc::now(),
            text: "먼저 건 말에 답이 있었음".into(),
            key: "speech:1".into(),
        }],
        ..Scorecard::default()
    };
    assert!(sc.is_empty());
}

#[test]
fn a_day_whose_cost_jumps_is_an_event() {
    let until = "2026-12-03T00:00:00Z".parse::<DateTime<Utc>>().unwrap();
    let since = until - Duration::hours(24);
    let mut spend: Vec<(String, String, f64)> = (3..=9)
        .map(|d| (format!("2026-11-{:02}", 20 + d), "chat".to_owned(), 0.3))
        .collect();
    spend.push(("2026-12-02".into(), "chat".into(), 1.5));
    spend.push(("2026-12-02".into(), "briefing".into(), 0.4));
    let spikes = cost_spikes(&spend, since, until);
    assert_eq!(spikes.len(), 1, "{spikes:?}");
    assert_eq!(spikes[0].0, "cost:2026-12-02:chat");
    assert!(spikes[0].2.contains("$1.50"));
    // 끝나지 않은 날과 지난 평가 전에 끝난 날은 보지 않는다.
    assert!(cost_spikes(&spend, until, until + Duration::hours(1)).is_empty());
}

/// 묻기 거절(결정 0078 A3)은 강한 사건이다: 지난 평가 뒤에 적은 것만, 지운 것도 넣는다(A3-나 0-5).
#[test]
fn ask_refusals_become_strong_events() {
    let store = Store::open_in_memory().unwrap();
    let now = Utc::now();
    let add = |key: &str, at: DateTime<Utc>| {
        store
            .add_ask_refusal(
                &lucia_store::NewAskRefusal {
                    item: "goal_create",
                    tool: "goal_create",
                    key,
                    summary: &format!("목표 만들기: {key}"),
                    run_id: Some("briefing-r1"),
                    card_id: None,
                },
                at,
            )
            .unwrap()
    };
    add("지난 것", now - Duration::hours(30));
    let id = add("마라톤", now - Duration::hours(2));
    assert!(
        store
            .clear_ask_refusal(id, now - Duration::hours(1))
            .unwrap()
    );
    let rows = ask_refusals(&store, now - Duration::hours(24), now);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0].0, format!("refusal:{id}"));
    assert_eq!(rows[0].2, "묻기 거절: 목표 만들기 — 목표 만들기: 마라톤");
}
