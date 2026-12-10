//! 이미 보낸 말 넘기기와 보내기 전 앞뒤 맞추기(결정 0085).

use super::*;
use crate::engine::continuity::Delivered;

/// 주제와 상관없는 사용자 말을 넉넉히 쌓는다. 앞의 말 찾기는 드문 글자 쌍(문장의 약 2% 미만)만 보므로, 운영처럼
/// 기록이 쌓여 있어야 같은 주제의 말이 드물게 남는다(운영은 14일에 8천 문장쯤).
fn crowd(w: &World) {
    let store = w.store.lock().unwrap();
    for i in 0..1000 {
        store
            .add_episode(&lucia_store::NewEpisode::user(
                "dm",
                &format!("오늘 점심 메뉴 {i}번은 김치찌개와 계란말이로 정했어."),
                kst(23, 12, (i % 60) as u32),
            ))
            .unwrap();
    }
}

/// Lucia가 대화 밖에서 보낸 말 하나.
fn sent_before(w: &World, at: DateTime<Utc>, run: &str, body: &str) -> i64 {
    w.store
        .lock()
        .unwrap()
        .add_episode(&lucia_store::NewEpisode {
            at,
            kind: EpisodeKind::AgentReport,
            origin: Origin::Agent,
            conversation: Some("dm".into()),
            session_id: None,
            run_id: Some(run.into()),
            body: body.into(),
        })
        .unwrap()
}

fn followup(w: &World, id: &str, run: &str, task: &str) {
    w.store
        .lock()
        .unwrap()
        .create_followup(
            &lucia_store::NewFollowup {
                id,
                due_at: w.clock.now(),
                task,
                detail: "",
                conversation: None,
                run_id: Some(run),
                origin: "chat",
            },
            w.clock.now() - chrono::Duration::hours(3),
        )
        .unwrap();
}

fn last_check(w: &World) -> lucia_store::CoherenceCheck {
    w.store
        .lock()
        .unwrap()
        .recent_coherence_checks(1)
        .unwrap()
        .remove(0)
}

/// 12/10 저녁: 20:41에 숙고가 건 말과 20:46의 반응을 21:00 저녁 미리보기가 보고(되풀이하지 말라는 말과 함께),
/// 한 번 넘긴 것은 다음 보고에 다시 싣지 않는다.
#[tokio::test]
async fn evening_preview_sees_the_ponder_speech_and_its_reaction_once() {
    let w = world(kst(24, 20, 40));
    set(&w, crate::ponder::keys::MODE, "on");
    let id = speak_in_turn(
        &w,
        "ponder-e1",
        "내일 10시 열역학 기말이에요. 일찍 주무세요.",
        None,
    );
    assert_eq!(
        w.engine.deliver_thoughts().await.unwrap(),
        Delivered::Sent(id)
    );
    w.clock.set(kst(24, 20, 46));
    w.store
        .lock()
        .unwrap()
        .label_thought(id, Some("ok"), w.clock.now())
        .unwrap();
    w.clock.set(kst(24, 21, 0));
    w.runner
        .then(FakeRunner::reply("내일 23:59 과제 마감이에요."));
    assert!(matches!(
        w.engine.run_evening_preview().await.unwrap(),
        reports::ReportOutcome::Sent { .. }
    ));
    let prompt = w.runner.last_prompt();
    assert!(prompt.contains("<spoken>"), "{prompt}");
    assert!(prompt.contains("내일 10시 열역학 기말이에요"));
    assert!(prompt.contains("사용자 반응: 유용했다"));
    assert!(prompt.contains("되풀이하지 말고"));
    let store = w.store.lock().unwrap();
    assert_eq!(
        crate::said::report_spoken(&store, w.engine.cfg.timezone, kst(24, 21, 5)).0,
        "",
        "넘긴 말과 반응은 다시 싣지 않는다"
    );
}

/// 숙고는 다른 실행이 대화 밖에서 보낸 말(<said>)을 본다: 대화의 답은 빼고, 출처를 붙인다.
#[tokio::test]
async fn a_ponder_turn_sees_what_other_runs_already_said() {
    let w = world(kst(24, 10, 30));
    ponder_on(&w);
    sent_before(
        &w,
        kst(24, 7, 0),
        "followup-a1",
        "[후속 조치: 파업 확인] 지하철은 평소대로 다녀요.",
    );
    sent_before(&w, kst(24, 9, 0), "chat-b1", "대화에서 한 답");
    manual_turn(&w, "확인", ponder_reply("-", &[], 0.01)).await;
    let prompt = w.runner.last_prompt();
    assert!(prompt.contains("<said>"), "{prompt}");
    assert!(prompt.contains("후속 조치] [후속 조치: 파업 확인] 지하철은 평소대로 다녀요."));
    assert!(!prompt.contains("대화에서 한 답"));
    assert!(prompt.contains("<said>는 다른 실행이 이미 사용자에게 보낸 말이다"));
}

/// 다시 건 후속 조치는 사슬의 앞선 보고(<chain>)를 본다.
#[tokio::test]
async fn a_reregistered_followup_sees_the_chain_so_far() {
    let w = world(kst(24, 10, 0));
    sent_before(
        &w,
        kst(23, 10, 0),
        "followup-run-a",
        "[후속 조치: 공고 확인] 1차 공고가 나왔어요.",
    );
    followup(&w, "fu-b", "followup-run-a", "공고 확인");
    w.runner.then(FakeRunner::reply("새 공고는 없어요."));
    assert_eq!(
        w.engine.run_followup("fu-b").await.unwrap(),
        FollowupOutcome::Done
    );
    let prompt = w.runner.last_prompt();
    assert!(prompt.contains("<chain>"), "{prompt}");
    assert!(prompt.contains("1차 공고가 나왔어요."));
}

/// 사람 없는 실행의 보고가 앞서 보낸 말과 어긋나면, 같은 세션에 한 번 고쳐 달라고 하고 고친 보고를 보낸다
/// (12/10 파업: 07:00에 "파업 안 해요"라고 보낸 뒤 "확인 안 돼요, 일찍 나가세요").
#[tokio::test]
async fn a_conflicting_report_is_fixed_once_before_it_goes_out() {
    let w = world(kst(24, 10, 30));
    crowd(&w);
    sent_before(
        &w,
        kst(24, 7, 0),
        "followup-a1",
        "[후속 조치: 파업 확인] 지하철노조가 밤사이 합의해서 파업을 안 해요.",
    );
    followup(&w, "fu-x", "chat-x", "파업 다시 확인");
    w.runner
        .then(FakeRunner::reply(
            "지하철노조 파업이 시작됐는지 확인이 안 돼요. 일찍 나가세요.",
        ))
        .then(FakeRunner::reply("conflict | 1 | 파업 여부 확인 안 됨"))
        .then(FakeRunner::reply(
            "지하철노조는 밤사이 합의해서 파업을 안 해요. 평소처럼 나가셔도 돼요.",
        ));
    assert_eq!(
        w.engine.run_followup("fu-x").await.unwrap(),
        FollowupOutcome::Done
    );
    let reqs = w.runner.requests.lock().unwrap().clone();
    assert_eq!(reqs.len(), 3);
    assert_eq!(reqs[1].profile, RunProfile::ReportOnly);
    assert_eq!(reqs[1].model, "classify-model");
    assert!(
        matches!(reqs[1].session, SessionStart::New(_)),
        "판정기는 새 세션"
    );
    assert!(reqs[1].prompt.contains("<draft>") && reqs[1].prompt.contains("파업을 안 해요"));
    assert!(reqs[2].run_id.ends_with("-fix"));
    assert!(matches!(reqs[2].profile, RunProfile::ReportOnly));
    assert_eq!(reqs[2].session, SessionStart::Resume(reqs[0].session.id()));
    assert!(reqs[2].prompt.contains("보내지 않았다"));
    let sent = sent_bodies(&w).join("\n");
    assert!(sent.contains("평소처럼 나가셔도 돼요"), "{sent}");
    assert!(!sent.contains("일찍 나가세요"));
    let check = last_check(&w);
    assert_eq!(
        (
            check.point.as_str(),
            check.verdict.as_str(),
            check.outcome.as_str()
        ),
        ("report", "conflict", "fixed")
    );
    let f = w.store.lock().unwrap().followup("fu-x").unwrap().unwrap();
    assert!(f.result.unwrap_or_default().contains("파업을 안 해요"));
}

/// 숙고가 건 말이 앞서 보낸 말과 어긋나면 보내지 않고(`superseded`) 다음 숙고 턴을 깨운다.
#[tokio::test]
async fn a_conflicting_ponder_speech_is_withheld_and_wakes_the_next_turn() {
    let w = world(kst(24, 10, 30));
    crowd(&w);
    sent_before(
        &w,
        kst(24, 7, 0),
        "followup-a1",
        "[후속 조치: 파업 확인] 지하철노조가 밤사이 합의해서 파업을 안 해요.",
    );
    set(&w, crate::ponder::keys::MODE, "on");
    let id = speak_in_turn(
        &w,
        "ponder-c1",
        "지하철노조 파업이 실제로 시작됐는지 확인이 안 돼요. 일찍 나가세요.",
        None,
    );
    w.runner
        .then(FakeRunner::reply("conflict | 1 | 파업 여부 확인 안 됨"));
    assert_eq!(
        w.engine.deliver_thoughts().await.unwrap(),
        Delivered::Nothing
    );
    assert!(sent_bodies(&w).is_empty());
    assert_eq!(delivery_of(&w, id).0.as_deref(), Some("superseded"));
    let wakes = waiting(&w);
    let wake = wakes
        .iter()
        .find(|x| x.kind == crate::ponder::COHERENCE_KIND)
        .expect("다음 턴을 깨운다");
    assert!(wake.text.contains("보내지 않은 말") && wake.text.contains("파업을 안 해요"));
    assert!(!wake.urgent, "보통 말은 보통 깨움");
    assert_eq!(last_check(&w).outcome, "withheld");
}

/// 반복만이면 막지 않고 기록한다. 판정기가 답을 못 하면 검사 없이 보낸다.
#[tokio::test]
async fn repeats_and_judge_failures_do_not_block_a_ponder_speech() {
    let w = world(kst(24, 21, 0));
    crowd(&w);
    let earlier = sent_before(
        &w,
        kst(24, 20, 41),
        "ponder-r0",
        "[먼저 말 걸기] 내일 열역학 기말은 본관 B207호예요.",
    );
    set(&w, crate::ponder::keys::MODE, "on");
    let id = speak_in_turn(&w, "ponder-r1", "내일 열역학 기말은 본관 B207호예요.", None);
    w.runner.then(FakeRunner::reply("repeat | 1"));
    assert_eq!(
        w.engine.deliver_thoughts().await.unwrap(),
        Delivered::Sent(id)
    );
    let check = last_check(&w);
    assert_eq!(check.verdict, "ok");
    assert_eq!(check.repeats, format!("[{earlier}]"));

    w.clock.set(kst(24, 22, 0));
    let id = speak_in_turn(
        &w,
        "ponder-r2",
        "내일 열역학 기말 끝나고 오후 3시에 팀 회의가 잡혀 있어요. 장소는 공학관 세미나실이에요.",
        None,
    );
    w.runner.then(FakeRunner::reply("잘 모르겠어요"));
    assert_eq!(
        w.engine.deliver_thoughts().await.unwrap(),
        Delivered::Sent(id)
    );
    assert_eq!(last_check(&w).verdict, "failed");
}

/// 꺼 두면 판정기를 부르지 않는다.
#[tokio::test]
async fn coherence_off_calls_no_judge() {
    let w = world(kst(24, 10, 30));
    crowd(&w);
    sent_before(
        &w,
        kst(24, 7, 0),
        "followup-a1",
        "[후속 조치: 파업 확인] 지하철노조가 밤사이 합의해서 파업을 안 해요.",
    );
    set(&w, crate::coherence::KEY, "off");
    set(&w, crate::ponder::keys::MODE, "on");
    let id = speak_in_turn(
        &w,
        "ponder-o1",
        "지하철노조 파업이 시작됐는지 확인이 안 돼요.",
        None,
    );
    assert_eq!(
        w.engine.deliver_thoughts().await.unwrap(),
        Delivered::Sent(id)
    );
    assert_eq!(w.runner.calls(), 0);
}

/// 판정기가 글로만 답하고 끝나면 같은 세션에 한 번 더 청하고, 그 판정을 쓴다.
#[tokio::test]
async fn a_judge_that_forgot_to_report_is_asked_once_more() {
    let w = world(kst(24, 10, 30));
    crowd(&w);
    sent_before(
        &w,
        kst(24, 7, 0),
        "followup-a1",
        "[후속 조치: 파업 확인] 지하철노조가 밤사이 합의해서 파업을 안 해요.",
    );
    set(&w, crate::ponder::keys::MODE, "on");
    let id = speak_in_turn(
        &w,
        "ponder-n1",
        "지하철노조 파업이 실제로 시작됐는지 확인이 안 돼요. 일찍 나가세요.",
        None,
    );
    let mut silent = FakeRunner::reply("");
    silent.reports.clear();
    w.runner
        .then(silent)
        .then(FakeRunner::reply("conflict | 1 | 파업 여부 확인 안 됨"));
    assert_eq!(
        w.engine.deliver_thoughts().await.unwrap(),
        Delivered::Nothing
    );
    let reqs = w.runner.requests.lock().unwrap().clone();
    assert_eq!(reqs.len(), 2);
    assert!(reqs[1].run_id.ends_with("-report"));
    assert_eq!(reqs[1].session, SessionStart::Resume(reqs[0].session.id()));
    assert_eq!(delivery_of(&w, id).0.as_deref(), Some("superseded"));
}

/// 보내지 않은 말이 숙고를 깨우는 것은 하루 상한까지다(고친 말이 또 걸리는 되풀이를 끊는다).
#[tokio::test]
async fn withheld_speeches_wake_ponder_only_up_to_the_daily_cap() {
    let w = world(kst(24, 9, 0));
    crowd(&w);
    sent_before(
        &w,
        kst(24, 7, 0),
        "followup-a1",
        "[후속 조치: 파업 확인] 지하철노조가 밤사이 합의해서 파업을 안 해요.",
    );
    set(&w, crate::ponder::keys::MODE, "on");
    let texts = [
        "지하철노조 파업이 실제로 시작됐는지 확인이 안 돼요. 일찍 나가세요.",
        "지하철노조가 오늘 아침 파업에 들어갔을 수 있어요. 서둘러 출발하세요.",
        "지하철노조 파업 여부가 아직 불분명해요. 버스로 가시는 게 안전해요.",
        "지하철노조 파업 소식을 다시 봤는데 여전히 불확실해요. 택시를 타세요.",
    ];
    for (i, text) in texts.iter().enumerate() {
        w.clock.set(kst(24, 9 + i as u32, 0));
        let id = speak_in_turn(&w, &format!("ponder-cap{i}"), text, None);
        w.runner
            .then(FakeRunner::reply("conflict | 1 | 파업 여부 확인 안 됨"));
        assert_eq!(
            w.engine.deliver_thoughts().await.unwrap(),
            Delivered::Nothing
        );
        assert_eq!(delivery_of(&w, id).0.as_deref(), Some("superseded"));
        // 이 말의 깨움(다음 턴이 시작되면 그 턴이 가져가므로 지금 본다).
        let woke = waiting(&w)
            .iter()
            .any(|x| x.key == format!("coherence:{id}"));
        assert_eq!(woke, i < 3, "{i}번째");
    }
}

/// 고친 보고는 글만 바꾼다: 실행 ID와 첨부는 처음 실행의 것이다(고치는 실행은 첨부를 다시 싣지 못한다).
/// 고친 글이 `-`이거나 너무 짧으면 고치지 못한 것으로 보고 받은 그대로 둔다.
#[tokio::test]
async fn a_fixed_report_keeps_the_run_and_attachments_and_rejects_empty_fixes() {
    let w = world(kst(24, 10, 30));
    crowd(&w);
    sent_before(
        &w,
        kst(24, 7, 0),
        "followup-a1",
        "[후속 조치: 파업 확인] 지하철노조가 밤사이 합의해서 파업을 안 해요.",
    );
    let original = || {
        let mut r =
            FakeRunner::reply("지하철노조 파업이 시작됐는지 확인이 안 돼요. 일찍 나가세요.");
        r.reports[0].attachments = vec!["f_0a1b2c3d4e5f".into()];
        r
    };
    let session = Uuid::new_v4();
    let gate = |r| {
        w.engine.gate_report(
            "followup",
            session,
            "followup-g1".into(),
            r,
            w.clock.now(),
            "chat-model".into(),
        )
    };
    w.runner
        .then(FakeRunner::reply("conflict | 1 | 파업 여부 확인 안 됨"))
        .then(FakeRunner::reply(
            "지하철노조는 밤사이 합의해서 파업을 안 해요. 평소처럼 나가셔도 돼요.",
        ));
    let (run, r, _) = gate(original()).await;
    assert_eq!(run, "followup-g1");
    assert!(r.reports[0].summary.contains("평소처럼"));
    assert_eq!(r.reports[0].attachments, vec!["f_0a1b2c3d4e5f".to_owned()]);
    assert_eq!(last_check(&w).outcome, "fixed");

    for bad in ["-", "네."] {
        w.runner
            .then(FakeRunner::reply("conflict | 1 | 파업 여부 확인 안 됨"))
            .then(FakeRunner::reply(bad));
        let (run, r, _) = gate(original()).await;
        assert_eq!(run, "followup-g1");
        assert!(r.reports[0].summary.contains("일찍 나가세요"), "{bad}");
        assert_eq!(last_check(&w).outcome, "sent_unfixed", "{bad}");
    }
}
