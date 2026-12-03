//! 꿈의 내일 준비와 꿈 끝의 압축(결정 0079 B4).

use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

/// 가짜 로그인 점검: 부른 수를 세고 정한 한 줄을 준다.
fn with_logins(mut w: World, line: &'static str) -> (World, Arc<AtomicUsize>) {
    let calls = Arc::new(AtomicUsize::new(0));
    let c = calls.clone();
    let check: crate::engine::login_night::DreamLogins = Arc::new(move |_now| {
        c.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move { line.to_owned() })
    });
    w.engine = w.engine.with_dream_logins(Some(check));
    (w, calls)
}

/// 밤의 로그인 점검(유휴 틱의 옛 길)도 센다.
fn with_night_logins(mut w: World) -> (World, Arc<AtomicUsize>) {
    let calls = Arc::new(AtomicUsize::new(0));
    let c = calls.clone();
    let check: crate::engine::login_night::NightLogins = Arc::new(move |_now| {
        c.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move { Some("밤의 로그인 점검: 살아 있음 1곳".to_owned()) })
    });
    w.engine = w.engine.with_night_logins(Some(check));
    (w, calls)
}

/// 내일 준비만 켠 꿈(되새김·통합·평가는 끔: 모델 호출은 준비 하나뿐).
fn tomorrow_only(w: &World) {
    set_dream(w, |s| {
        s.reflect = false;
        s.consolidate = false;
        s.evaluate = false;
        s.tomorrow = true;
    });
}

const LOGIN_LINE: &str = "밤의 로그인 점검: 살아 있음 3곳, 사람 필요 1곳";

/// 내일 준비 단계는 로그인 점검과 유휴 시간 준비를 차례로 하고 결과를 단계 글에 남긴다. 준비는 지금의 몸통 그대로
/// (Background, 새 세션, idle-prep 실행, 준비해 둔 것과 도장).
#[tokio::test]
async fn the_tomorrow_stage_checks_logins_then_prepares_and_writes_both() {
    let w = world(kst(18, 4, 30));
    let (w, logins) = with_logins(w, LOGIN_LINE);
    tomorrow_only(&w);
    put_item(&w, "schedule", "10:00 팀 회의", "calendar", false);
    w.runner
        .then(FakeRunner::reply("회의 자료가 어젯밤 메일로 와 있음"));
    let out = w.engine.dream(false).await;
    assert!(out.ok && !out.pending, "{out:?}");
    assert_eq!(logins.load(Ordering::SeqCst), 1);
    assert_eq!(w.runner.calls(), 1);
    let req = w.runner.requests.lock().unwrap()[0].clone();
    assert!(req.run_id.starts_with("idle-prep-"), "{}", req.run_id);
    assert_eq!(req.profile, RunProfile::Background);
    assert!(matches!(req.session, SessionStart::New(_)));
    assert!(req.prompt.contains("10:00 팀 회의"));
    let d = diary(&w, "2026-11-18");
    let (state, text) = stage_of(&d, "tomorrow");
    assert_eq!(state, "done", "{}", d.stages);
    assert_eq!(
        text,
        "로그인 점검: 살아 있음 3곳, 사람 필요 1곳 · 내일 준비: 회의 자료가 어젯밤 메일로 와 있음 ($0.00)"
    );
    // 준비의 비용은 밤 예산(꿈의 실행 목록)에 세지 않는다.
    assert!(d.runs.is_empty());
    let store = w.store.lock().unwrap();
    assert_eq!(
        store
            .setting(crate::thinking::keys::PREP_DATE)
            .unwrap()
            .as_deref(),
        Some("2026-11-18")
    );
    assert!(crate::thinking::prepared(&store, kst(18, 5, 0)).is_some());
    // 단계 순서: 평가 뒤, 마무리 앞.
    let keys: Vec<&str> = crate::dream::STAGES.to_vec();
    let at = |k: &str| keys.iter().position(|x| *x == k).unwrap();
    assert_eq!(at("tomorrow"), at("evaluate") + 1);
    assert_eq!(at("finish"), at("tomorrow") + 1);
}

/// 꿈이 맡으면 유휴 틱의 유휴 시간 준비와 밤의 로그인 점검은 돌지 않는다. 꿈을 끄면(또는 내일 준비를 끄면) 지금대로 돈다.
#[tokio::test]
async fn the_idle_tick_steps_aside_while_the_dream_owns_tomorrow() {
    let w = world(kst(24, 2, 10));
    let (w, night) = with_night_logins(w);
    put_item(&w, "schedule", "10:00 팀 회의", "calendar", false);
    set_dream(&w, |s| s.tomorrow = true);
    assert!(crate::dream::owns_tomorrow(&w.store.lock().unwrap()));
    assert!(!w.engine.idle_prep_if_due().await.unwrap());
    assert_eq!(night.load(Ordering::SeqCst), 0);
    assert_eq!(w.runner.calls(), 0);
    // 꿈을 끄면 지금대로.
    set_dream(&w, |s| s.enabled = false);
    assert!(!crate::dream::owns_tomorrow(&w.store.lock().unwrap()));
    w.runner.then(FakeRunner::reply("- 준비함"));
    assert!(w.engine.idle_prep_if_due().await.unwrap());
    assert_eq!(night.load(Ordering::SeqCst), 1);
    assert_eq!(w.runner.calls(), 1);
}

/// 하루에 두 번 돌지 않는다: 유휴 틱이 이미 준비한 날 꿈의 내일 준비는 준비를 건너뛰고, 꿈이 준비한 날 꿈을 꺼도 유휴 틱은
/// 다시 하지 않는다.
#[tokio::test]
async fn preparation_runs_at_most_once_a_day_across_both_paths() {
    // 유휴 틱(꿈 끔) → 꿈(지금 꾸기).
    let w = world(kst(18, 2, 10));
    set_dream(&w, |s| s.enabled = false);
    w.runner.then(FakeRunner::reply("- 준비함"));
    assert!(w.engine.idle_prep_if_due().await.unwrap());
    tomorrow_only(&w);
    set_dream(&w, |s| s.enabled = true);
    w.clock.set(kst(18, 4, 30));
    w.engine.dream(false).await;
    assert_eq!(w.runner.calls(), 1, "준비는 한 번");
    let d = diary(&w, "2026-11-18");
    assert_eq!(
        stage_of(&d, "tomorrow").1,
        "내일 준비: 건너뜀(오늘 이미 함)"
    );

    // 꿈 → 유휴 틱(꿈을 껐다).
    let w = world(kst(18, 4, 30));
    tomorrow_only(&w);
    w.runner.then(FakeRunner::reply("- 준비함"));
    w.engine.dream(false).await;
    assert_eq!(w.runner.calls(), 1);
    set_dream(&w, |s| s.enabled = false);
    w.clock.set(kst(18, 5, 0));
    assert!(!w.engine.idle_prep_if_due().await.unwrap());
    assert_eq!(w.runner.calls(), 1, "같은 날 두 번 하지 않는다");
}

/// 그날의 아침 브리핑이 이미 나갔으면 준비하지 않는다(로그인 점검은 한다).
#[tokio::test]
async fn no_preparation_after_the_morning_briefing() {
    let w = world(kst(18, 9, 0));
    let (w, logins) = with_logins(w, LOGIN_LINE);
    tomorrow_only(&w);
    w.store
        .lock()
        .unwrap()
        .add_episode(&lucia_store::NewEpisode {
            at: kst(18, 7, 30),
            kind: EpisodeKind::Briefing,
            origin: Origin::Agent,
            conversation: Some("dm".into()),
            session_id: None,
            run_id: None,
            body: "좋은 아침".into(),
        })
        .unwrap();
    w.engine.dream(true).await;
    assert_eq!(w.runner.calls(), 0);
    assert_eq!(logins.load(Ordering::SeqCst), 1);
    let d = diary(&w, "2026-11-18");
    assert!(
        stage_of(&d, "tomorrow")
            .1
            .ends_with("내일 준비: 건너뜀(오늘 아침 브리핑이 이미 나감)"),
        "{}",
        d.stages
    );
}

/// 사용자가 깨어 있으면 내일 준비도 모델 단계와 같이 미루고, 조용해지면 잇는다. 그날 18시까지 틈이 없으면 건너뛴다.
#[tokio::test]
async fn the_tomorrow_stage_defers_while_awake_and_resumes_when_quiet() {
    let w = world(kst(18, 4, 30));
    let (w, logins) = with_logins(w, LOGIN_LINE);
    tomorrow_only(&w);
    add_user(&w, "아직 안 잤어", kst(18, 4, 10));
    let out = w.engine.dream(false).await;
    assert!(out.pending, "{out:?}");
    assert_eq!(logins.load(Ordering::SeqCst), 0);
    assert_eq!(w.runner.calls(), 0);
    let d = diary(&w, "2026-11-18");
    assert_eq!(
        stage_of(&d, "tomorrow"),
        ("deferred", crate::dream::DEFERRED_TEXT)
    );
    w.clock.set(kst(18, 6, 0));
    w.runner.then(FakeRunner::reply("- 준비함"));
    let out = w.engine.dream_resume_if_due().await.expect("이어서 한다");
    assert!(out.ok && !out.pending, "{out:?}");
    assert_eq!(logins.load(Ordering::SeqCst), 1);
    assert_eq!(w.runner.calls(), 1);
    let d = diary(&w, "2026-11-18");
    assert_eq!(stage_of(&d, "tomorrow").0, "done");
    assert!(
        stage_of(&d, "tomorrow").1.contains("내일 준비: - 준비함"),
        "{}",
        d.stages
    );

    // 18시까지 틈이 없으면 건너뛴다.
    let w = world(kst(18, 4, 30));
    tomorrow_only(&w);
    add_user(&w, "밤새 일하는 중", kst(18, 4, 20));
    assert!(w.engine.dream(false).await.pending);
    w.clock.set(kst(18, 18, 5));
    w.engine.dream_resume_if_due().await.expect("닫는다");
    let d = diary(&w, "2026-11-18");
    assert_eq!(
        stage_of(&d, "tomorrow"),
        ("skipped", crate::dream::NO_GAP_TEXT)
    );
    assert_eq!(w.runner.calls(), 0);
}

// ---- 꿈 끝의 압축 ----

fn compact_policy() -> CompactionPolicy {
    CompactionPolicy {
        at_tokens: 5_000,
        idle_after: Duration::minutes(60),
        idle_min_tokens: 3_000,
    }
}

/// 03:40에 대화(맥락 `context`토큰)가 있었던 세계에서 04:30의 꿈(50분 전: 깨어 있지 않고, 유휴 60분도 아니다). 모델
/// 단계는 모두 끈다.
async fn chatted(context: u64, policy: Option<CompactionPolicy>) -> World {
    let mut cfg = EngineConfig::for_tests();
    cfg.compaction = policy;
    let w = world_with(kst(18, 3, 40), cfg);
    w.runner.then(reply_with(context, 0.01));
    w.engine
        .handle_inbound(says(ME, "길게 얘기하자"))
        .await
        .unwrap();
    set_dream(&w, |s| {
        s.reflect = false;
        s.consolidate = false;
        s.evaluate = false;
        s.tomorrow = false;
    });
    w.clock.set(kst(18, 4, 30));
    w
}

fn finish_text(w: &World) -> String {
    let d = diary(w, "2026-11-18");
    stage_of(&d, "finish").1.to_owned()
}

/// 조건이 맞으면 꿈의 끝에서 상주 세션을 한 번 압축하고 앞뒤 토큰을 마무리 글에 남긴다(유휴 60분은 보지 않는다).
#[tokio::test]
async fn the_dream_compacts_the_resident_session_at_its_end() {
    let w = chatted(4_000, Some(compact_policy())).await;
    assert_eq!(
        w.engine.compaction_due(),
        None,
        "유휴·크기 조건으로는 아직 아니다"
    );
    w.runner
        .then(FakeRunner::compacted(4_000, 600, "Summary:\n라떼 이야기"));
    let out = w.engine.dream(false).await;
    assert!(out.ok, "{out:?}");
    assert_eq!(w.runner.calls(), 2);
    let req = w.runner.requests.lock().unwrap().last().cloned().unwrap();
    assert!(req.prompt.starts_with("/compact "), "{}", req.prompt);
    assert!(
        finish_text(&w).contains("상주 세션 압축 4000 → 600토큰"),
        "{}",
        finish_text(&w)
    );
    assert_eq!(resident(&w).runs_since_compact, 0);
    assert_eq!(CompactReason::Dream.label(), "꿈의 끝");
}

/// 압축하지 않는 조건: 상주 세션 없음, 맥락이 작음, 사용자가 깨어 있음, 꺼짐(꿈의 스위치·세션 정리).
#[tokio::test]
async fn the_dream_end_compaction_skips_when_not_due() {
    // 상주 세션 없음.
    let mut cfg = EngineConfig::for_tests();
    cfg.compaction = Some(compact_policy());
    let w = world_with(kst(18, 4, 30), cfg);
    w.engine.dream(false).await;
    assert!(
        finish_text(&w).contains("압축 안 함(상주 세션 없음)"),
        "{}",
        finish_text(&w)
    );
    assert_eq!(w.runner.calls(), 0);

    // 작음.
    let w = chatted(2_000, Some(compact_policy())).await;
    w.engine.dream(false).await;
    assert!(
        finish_text(&w).contains("압축 안 함(맥락 2000토큰으로 작음)"),
        "{}",
        finish_text(&w)
    );
    assert_eq!(w.runner.calls(), 1);

    // 깨어 있음.
    let w = chatted(4_000, Some(compact_policy())).await;
    add_user(&w, "아직 안 잤어", kst(18, 4, 20));
    w.engine.dream(false).await;
    assert!(
        finish_text(&w).contains("압축 안 함(사용자가 깨어 있음)"),
        "{}",
        finish_text(&w)
    );
    assert_eq!(w.runner.calls(), 1);

    // 꿈의 스위치를 껐다.
    let w = chatted(4_000, Some(compact_policy())).await;
    set_dream(&w, |s| s.compact = false);
    w.engine.dream(false).await;
    assert!(
        finish_text(&w).contains("압축 안 함(꺼져 있음)"),
        "{}",
        finish_text(&w)
    );
    assert_eq!(w.runner.calls(), 1);

    // 세션 정리(session.compaction)가 꺼져 있다.
    let w = chatted(4_000, None).await;
    w.engine.dream(false).await;
    assert!(
        finish_text(&w).contains("압축 안 함(세션 정리가 꺼져 있음)"),
        "{}",
        finish_text(&w)
    );
    assert_eq!(w.runner.calls(), 1);
}

// ---- 문지기 줄의 lift ----

/// 빈손이 이어져 문턱이 오른 채 판정한 문지기 줄에는 그 올림(lift)이 적힌다. 다시 계산은 그것을 쓴다.
#[tokio::test]
async fn the_gate_row_records_the_lift_it_judged_with() {
    use crate::engine::thinking::ThinkOutcome;
    let w = world(kst(24, 10, 0));
    ponder_on(&w);
    // 빈손 턴 셋: 문턱 3.5 + 0.25 × 2 = 4.0(상한).
    w.store
        .lock()
        .unwrap()
        .set_setting(crate::ponder::keys::STREAK, "3", kst(24, 9, 0))
        .unwrap();
    let id = put_item(&w, "open_topic", "새 메일: 과제 마감 변경", "signal", true);
    w.runner.then(generate(&[(
        "과제 마감이 바뀌었으니 의제에 올리자",
        &[id.as_str()],
    )]));
    w.runner.then(evaluate(&[([4, 4, 4, 4], 1, "say")]));
    let thought = match tick(&w).await {
        ThinkOutcome::Thought { id, decision } if decision == "wake" => id,
        other => panic!("{other:?}"),
    };
    let t = w.store.lock().unwrap().thought(thought).unwrap().unwrap();
    assert_eq!(t.mode, crate::thinking::GATE_MODE);
    assert!((t.lift - 0.5).abs() < 1e-9, "{}", t.lift);
    let p = crate::thinking::Params::load(&w.store.lock().unwrap());
    assert_eq!(crate::thinking::replay(&p, &t).unwrap().after, "wake");
    // 후보 문턱 3.6이면 그때처럼 0.5를 더해 4.0(상한)에서 다시 낸다: 점수 4.0은 여전히 깨운다. 3.7부터는 상한 4.0 위로
    // 올라가지 않으므로 같은 결과이고, 후보 문턱이 상한보다 높으면(4.1) 그대로 4.1이라 깨우지 않는다.
    let high = crate::thinking::Params {
        theta_wake: 4.1,
        ..p
    };
    assert_eq!(crate::thinking::replay(&high, &t).unwrap().after, "silent");
}
