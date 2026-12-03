use chrono::{DateTime, Duration, Utc};
use lucia_store::{NewThought, Store, Thought};
use serde_json::json;

use super::*;
use crate::thinking::{Evaluation, GATE_MODE};

fn ev(s: u8) -> Evaluation {
    Evaluation {
        scores: [s; 4],
        why: Default::default(),
        rank: 1,
        action: "hold".into(),
    }
}

fn cands(s: u8) -> Value {
    json!([{"text": "마감이 바뀜", "stimulus": [], "said_before": false, "woke_before": false,
        "eval": ev(s), "score": f64::from(s)}])
}

fn row(id: i64, s: u8, decision: &str, label: &str, lift: f64) -> Thought {
    Thought {
        id,
        at: Utc::now(),
        mode: GATE_MODE.into(),
        reasons: json!([]),
        diff: String::new(),
        user_state: "available".into(),
        candidates: cands(s),
        decision: decision.into(),
        decision_reason: String::new(),
        level: None,
        deliver: None,
        score: Some(f64::from(s)),
        bonus: 0.0,
        stimulus: json!([]),
        items: json!([]),
        calls: 2,
        cost_usd: 0.0,
        label: Some(label.into()),
        labeled_at: None,
        delivery: None,
        delivered_at: None,
        delivery_note: None,
        speech: None,
        turn: None,
        lift,
    }
}

/// 점수 3인 줄 n개는 [깨웠어야 했다], 점수 2인 줄 m개는 [깨울 일이 아니었다]. 문턱 3.5에서는 모두 깨우지 않았다.
fn rows(say: usize, quiet: usize) -> Vec<Thought> {
    let mut out = Vec::new();
    for i in 0..say {
        out.push(row(i as i64, 3, "silent", "should_say", 0.0));
    }
    for i in 0..quiet {
        out.push(row((say + i) as i64, 2, "silent", "should_not", 0.0));
    }
    out
}

fn at(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
}

/// 저장소에 라벨 단 문지기 줄을 넣는다.
fn seed(store: &Store, list: &[Thought], now: DateTime<Utc>) {
    for (i, t) in list.iter().enumerate() {
        let when = now - Duration::days(2) + Duration::minutes(i as i64);
        let id = store
            .add_thought(
                &NewThought {
                    mode: GATE_MODE,
                    user_state: "available",
                    candidates: t.candidates.clone(),
                    decision: &t.decision,
                    score: t.score,
                    lift: t.lift,
                    ..NewThought::default()
                },
                when,
            )
            .unwrap();
        store.label_thought(id, t.label.as_deref(), when).unwrap();
    }
}

/// lift가 저장되고, 다시 계산은 문지기 줄에서 후보 문턱 + lift(상한 4.0)를 쓴다. 옛 줄(0)은 후보 문턱 그대로.
#[test]
fn replay_uses_the_stored_lift() {
    let store = Store::open_in_memory().unwrap();
    let now = at("2026-12-03T01:00:00Z");
    let id = store
        .add_thought(
            &NewThought {
                mode: GATE_MODE,
                candidates: cands(3),
                decision: "silent",
                lift: 0.5,
                ..NewThought::default()
            },
            now,
        )
        .unwrap();
    let t = store.thought(id).unwrap().unwrap();
    assert!((t.lift - 0.5).abs() < 1e-9);
    let p = Params {
        theta_wake: 2.8,
        ..Params::default()
    };
    // 2.8 + 0.5 = 3.3 > 3.0: 그때처럼 깨우지 않는다.
    assert_eq!(th::replay(&p, &t).unwrap().after, "silent");
    let old = Thought {
        lift: 0.0,
        ..t.clone()
    };
    assert_eq!(th::replay(&p, &old).unwrap().after, "wake");
    // 상한: 3.9 + 0.5는 4.0에서 멈춘다. 후보 문턱이 상한보다 높으면 그대로.
    assert!((th::lifted_theta(3.9, 0.5) - 4.0).abs() < 1e-9);
    assert!((th::lifted_theta(4.5, 0.5) - 4.5).abs() < 1e-9);
    assert!((th::lifted_theta(3.0, 0.0) - 3.0).abs() < 1e-9);
}

#[test]
fn too_few_labels_compute_nothing() {
    let p = Params::default();
    assert_eq!(compute(&p, &rows(10, 9)), Outcome::TooFew(19));
    assert!(matches!(compute(&p, &rows(10, 10)), Outcome::Propose(_)));
}

/// 격자는 어긋남이 가장 적은 값을 고르고, 동률이면 지금 값에 가장 가까운 것(문턱 2.5~3.0이 모두 0건 → 3.0, 가중치는
/// 점수가 고르게 같아 상관없으니 지금 값 그대로).
#[test]
fn grid_picks_the_fewest_misses_and_the_nearest_on_ties() {
    let p = Params::default();
    assert_eq!(grid().len(), 16 * 81);
    let Outcome::Propose(prop) = compute(&p, &rows(10, 10)) else {
        panic!("제안해야 한다");
    };
    assert_eq!(
        (prop.labels, prop.misses_before, prop.misses_after),
        (20, 10, 0)
    );
    assert!((prop.next.theta_wake - 3.0).abs() < 1e-9, "{prop:?}");
    assert_eq!(prop.next.weights, [1.0; 4]);
    assert!((prop.current.theta_wake - 3.5).abs() < 1e-9);
    assert_eq!(
        prop.detail(),
        "라벨 20개 가운데 어긋남 10 → 0. 문턱 3.5 → 3.0. 라벨 단 문지기 판정을 새 값으로 다시 계산한 결과입니다."
    );
    // 지금 값이 격자 밖(가중치 2.0)이면 가장 가까운 격자 값(1.5)을 고른다.
    let off = Params {
        weights: [2.0, 1.0, 1.0, 1.0],
        ..Params::default()
    };
    let Outcome::Propose(prop) = compute(&off, &rows(10, 10)) else {
        panic!("제안해야 한다");
    };
    assert_eq!(prop.next.weights, [1.5, 1.0, 1.0, 1.0]);
    assert!(
        prop.detail().contains("가중치 긴급성 2.0"),
        "{}",
        prop.detail()
    );
}

/// 개선이 2건보다 적거나 지금의 10%보다 적으면 제안하지 않는다.
#[test]
fn small_gains_are_not_proposed() {
    let p = Params::default();
    // 19개는 점수 4로 맞게 깨웠고 하나만 어긋난다: 1건 개선.
    let mut list: Vec<Thought> = (0..19).map(|i| row(i, 4, "wake", "ok", 0.0)).collect();
    list.push(row(19, 3, "silent", "should_say", 0.0));
    assert_eq!(
        compute(&p, &list),
        Outcome::Keep {
            labels: 20,
            misses: 1,
            best: 0
        }
    );
    // 어긋남 30 → 28: 2건이지만 10%(3건)보다 적다.
    let mut list = rows(30, 0);
    list.extend((0..28).map(|i| row(100 + i, 3, "silent", "should_not", 0.0)));
    assert!(matches!(
        compute(&p, &list),
        Outcome::Keep {
            misses: 30,
            best: 28,
            ..
        }
    ));
}

/// 꿈의 코드 점검: 주 1회(같은 주에는 다시 계산하지 않는다), 열린 문턱 제안이 있으면 새로 만들지 않는다. 라벨이 모자라면
/// 주 도장을 찍지 않는다.
#[test]
fn nightly_proposes_once_a_week() {
    let store = Store::open_in_memory().unwrap();
    let now = at("2026-12-03T01:00:00Z");
    seed(&store, &rows(10, 9), now);
    assert_eq!(nightly(&store, "2026-12-03", now), (None, None));
    assert_eq!(store.setting(WEEK_KEY).unwrap(), None);
    seed(&store, &rows(0, 1), now);
    let (draft, note) = nightly(&store, "2026-12-03", now);
    let draft = draft.expect("제안");
    assert!(note.is_none());
    assert_eq!(draft.key, "gate_threshold:2026-W49");
    assert_eq!(draft.kind, crate::suggestions::kind::GATE_THRESHOLD);
    assert_eq!(draft.payload["misses_before"], 10);
    assert_eq!(draft.payload["next"]["theta_wake"], 3.0);
    // 같은 주에는 다시 하지 않는다.
    assert_eq!(nightly(&store, "2026-12-04", now), (None, None));
    // 꿈의 nightly가 적는다: 제목·글은 코드가 만든다.
    let n = crate::suggestions::nightly(&store, "2026-12-10", &[], now + Duration::days(7));
    // 다음 주: 계산해서 제안을 적는다.
    assert_eq!(n.made.len(), 1, "{n:?}");
    let s = store.suggestion(n.made[0]).unwrap().unwrap();
    assert_eq!(s.title, "깨우는 문턱을 3.5에서 3.0로 바꿀까요?");
    assert!(s.detail.starts_with("라벨 20개 가운데 어긋남 10 → 0."));
    // 열린 제안이 있으면 그다음 주에도 새로 계산하지 않는다.
    assert_eq!(
        nightly(&store, "2026-12-17", now + Duration::days(14)),
        (None, None)
    );
}

/// 지금 값이 가장 나으면 일기에 한 줄.
#[test]
fn nightly_notes_when_the_current_values_are_best() {
    let store = Store::open_in_memory().unwrap();
    let now = at("2026-12-03T01:00:00Z");
    let list: Vec<Thought> = (0..20).map(|i| row(i, 4, "wake", "ok", 0.0)).collect();
    seed(&store, &list, now);
    let (draft, note) = nightly(&store, "2026-12-03", now);
    assert!(draft.is_none());
    assert_eq!(
        note.as_deref(),
        Some("깨우는 문턱: 지금 값이 가장 낫다(라벨 20개, 어긋남 0)")
    );
}

/// [진행]은 payload의 값을 설정에 쓰고 활동 기록에 남긴다. 그 사이 값이 바뀌었으면 하지 않는다.
#[test]
fn apply_writes_the_settings_unless_they_changed() {
    let mut store = Store::open_in_memory().unwrap();
    let now = at("2026-12-03T01:00:00Z");
    seed(&store, &rows(10, 10), now);
    let n = crate::suggestions::nightly(&store, "2026-12-03", &[], now);
    let id = n.made[0];
    let tz = chrono_tz::Asia::Seoul;
    let out =
        crate::suggestions::apply(&mut store, tz, id, crate::suggestions::by::ADMIN, now).unwrap();
    assert!(out.contains("깨우는 문턱을 3.5에서 3.0로 바꿨다"), "{out}");
    let p = Params::load(&store);
    assert!((p.theta_wake - 3.0).abs() < 1e-9);
    assert_eq!(p.weights, [1.0; 4]);
    let acts = store.recent_activity(20).unwrap();
    assert!(
        acts.iter()
            .any(|a| a.kind == "thinking" && a.summary.contains(&format!("꿈 제안 #{id}")))
    );
    // 자율 장부에는 적지 않는다(사용자가 누른 것).
    assert!(store.autonomy_actions(10).unwrap().is_empty());

    // 그 사이 사용자가 값을 바꿨다.
    let mut store = Store::open_in_memory().unwrap();
    seed(&store, &rows(10, 10), now);
    let n = crate::suggestions::nightly(&store, "2026-12-03", &[], now);
    store.set_setting(keys::THETA_WAKE, "3.8", now).unwrap();
    let out = crate::suggestions::apply(
        &mut store,
        tz,
        n.made[0],
        crate::suggestions::by::ADMIN,
        now,
    )
    .unwrap();
    assert!(out.contains(crate::suggestions::CHANGED), "{out}");
    assert!((Params::load(&store).theta_wake - 3.8).abs() < 1e-9);
}
