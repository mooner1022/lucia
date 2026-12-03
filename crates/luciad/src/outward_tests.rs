//! 밖으로 나가는 카드 시험(결정 0078 A3-나 1절).

use super::*;
use crate::agent::RunProfile;
use crate::tools::{OUTWARD_CARD_TOOLS, TOOLS};
use lucia_core::Grade;

/// 사람 없는 실행의 범위들(대화와 "기억해 줘"는 사람이 있다).
const UNATTENDED: &[RunProfile] = &[
    RunProfile::Background,
    RunProfile::ReportOnly,
    RunProfile::Followup,
    RunProfile::FollowupLimited,
    RunProfile::PromiseCheck,
    RunProfile::Task,
    RunProfile::TaskLimited,
    RunProfile::Wrapup,
    RunProfile::Retro,
    RunProfile::Dev,
    RunProfile::GoalReview,
    RunProfile::Ponder,
    RunProfile::Dream,
    RunProfile::DreamEval,
];

/// 사람 없는 실행에 열린 남에게 닿는 도구 가운데 [`OUTWARD_CARD_TOOLS`]가 아닌 것과 그 길. 새 도구가 생기면 이 표에
/// 까닭을 적어야 시험이 지나간다(카드 없이 밖으로 나가는 길이 몰래 생기지 않게).
const OTHER_PATHS: &[(&str, &str)] = &[
    // 사이트 위임이 정한다(위임의 "동작"·"로그인"이 있는 사이트만, 결제·제출은 브라우저 동작 카드).
    ("browser_click", "사이트 위임의 동작 + 브라우저 동작 카드"),
    ("browser_type", "사이트 위임의 동작 + 브라우저 동작 카드"),
    (
        "browser_click_at",
        "사이트 위임의 동작 + 브라우저 동작 카드",
    ),
    (
        "browser_type_text",
        "사이트 위임의 동작 + 브라우저 동작 카드",
    ),
    ("browser_key", "사이트 위임의 동작 + 브라우저 동작 카드"),
    ("browser_login", "사이트 위임의 로그인(저장된 로그인만)"),
    // 애드온 화면에서 도구마다 정한다(쓰기·돈은 카드, 사용자가 켠 자율 도구만 애드온 한도 안에서).
    ("addon_call", "애드온의 도구별 설정"),
    // 개발 작업의 push는 늘 승인 카드다.
    ("dev_push", "git push 승인 카드"),
    // 숙고의 말 걸기는 사용자에게 가는 말이다(하루 횟수).
    ("speak", "사용자에게 먼저 말하기(하루 횟수)"),
    // 안드로이드 기기는 맡긴 작업에만 열린다(결정 0073): 바깥에 남는 동작은 기기 동작 승인 카드(`android::gate`).
    ("android_tap", "맡긴 작업만 + 기기 동작 승인 카드"),
    ("android_type", "맡긴 작업만 + 기기 동작 승인 카드"),
    ("android_swipe", "맡긴 작업만 + 기기 동작 승인 카드"),
    ("android_key", "맡긴 작업만 + 기기 동작 승인 카드"),
    ("android_launch", "맡긴 작업만 + 기기 동작 승인 카드"),
];

#[test]
fn no_unattended_run_reaches_outside_without_a_card() {
    let mut unknown = Vec::new();
    for p in UNATTENDED {
        let g = p.grants();
        assert!(!g.human, "{p:?}");
        for t in TOOLS.iter().filter(|t| g.allows_spec(t)) {
            let outward =
                t.grade >= Grade::ExternalWrite || t.nature == crate::bounds::Nature::Outward;
            if outward
                && !OUTWARD_CARD_TOOLS.contains(&t.name)
                && !OTHER_PATHS.iter().any(|(n, _)| *n == t.name)
            {
                unknown.push(format!("{p:?}:{}", t.name));
            }
        }
    }
    assert!(
        unknown.is_empty(),
        "카드 길을 확인하지 않은 도구: {unknown:?}"
    );
}

#[test]
fn outward_tools_open_by_name_only_and_never_for_scripts() {
    let g = RunProfile::Background.grants();
    for name in OUTWARD_CARD_TOOLS {
        assert!(g.allows(name), "{name}");
    }
    // 같은 갈래·등급의 다른 도구는 열리지 않는다.
    for name in [
        "browser_click",
        "browser_type",
        "discord_manage",
        "android_look",
        "android_tap",
        "memory_delete",
    ] {
        assert!(!g.allows(name), "{name}");
    }
    assert!(g.outward_cards());
    // 스크립트 다리로는 열지 않는다.
    let s = g.for_script();
    assert!(!s.outward_cards());
    assert!(OUTWARD_CARD_TOOLS.iter().all(|n| !s.allows(n)));
    // 카드에 고정한 범위로 되살려도 같다.
    let back = crate::tools::Policy::from_json(&g.to_json().unwrap()).unwrap();
    assert_eq!(back, g);
    // 사람이 있는 대화에는 상관없다(원래 길).
    assert!(!RunProfile::Chat.grants().outward_cards());
}

/// 안드로이드 기기 동작은 카드 길로 열지 않는다: 안드로이드 갈래가 없는 사람 없는 실행에는 android_* 가 하나도 없다
/// (화면 보기 없이 누르기만 열리지 않게, 결정 0073).
#[test]
fn android_tools_never_open_by_the_outward_path() {
    for p in UNATTENDED {
        let g = p.grants();
        if g.has_group(crate::tools::Group::Android) {
            continue;
        }
        for t in TOOLS.iter().filter(|t| t.name.starts_with("android_")) {
            assert!(!g.allows_spec(t), "{p:?}: {}", t.name);
        }
    }
    assert!(!OUTWARD_CARD_TOOLS.iter().any(|n| n.starts_with("android_")));
    // 맡긴 작업은 갈래로 가진다(카드 길이 아니다).
    let task = RunProfile::Task.grants();
    assert!(task.allows("android_tap") && !task.outward_only("android_tap"));
}

/// 카드 길로만 받은 도구인가: 갈래·등급으로 원래 가진 실행(대화, 후속 조치, 맡긴 작업)은 아니다.
#[test]
fn outward_only_marks_tools_received_only_through_the_card_path() {
    let only = |p: RunProfile, tool: &str| p.grants().outward_only(tool);
    assert!(only(RunProfile::Background, "mail_send"));
    assert!(only(RunProfile::Background, "discord_post"));
    assert!(only(RunProfile::Ponder, "mail_send"));
    assert!(only(RunProfile::Followup, "discord_post"));
    assert!(!only(RunProfile::Followup, "mail_send"));
    assert!(!only(RunProfile::Task, "mail_send"));
    assert!(!only(RunProfile::Task, "discord_post"));
    assert!(!only(RunProfile::Chat, "mail_send"));
    // 열리지 않은 도구와 카드 길이 아닌 도구는 아니다.
    assert!(!only(RunProfile::ReportOnly, "mail_send"));
    assert!(!only(RunProfile::Background, "discord_manage"));
    assert!(
        !RunProfile::Background
            .grants()
            .for_script()
            .outward_only("mail_send")
    );
}

#[test]
fn keys_and_card_text() {
    assert_eq!(
        mail_key(&["B@x.com".into(), " a@x.com".into()], &["b@x.com".into()]),
        "a@x.com,b@x.com"
    );
    assert_eq!(post_key(&json!({"op": "post", "channel": "42"})), "42");
    assert_eq!(post_key(&json!({"op": "kick", "user": "7"})), "kick:7");
    let long = "가".repeat(700);
    let shown = mail_body_shown(&long);
    assert!(shown.contains("본문 전체 700자 가운데 앞 600자"), "{shown}");
    assert!(
        shown.starts_with(&"가".repeat(MAIL_BODY_SHOWN))
            && !shown.starts_with(&"가".repeat(MAIL_BODY_SHOWN + 1))
    );
    assert!(mail_body_shown("짧은 글").contains("본문 전체 4자"));
    assert_eq!(card_note(&json!({})), None);
    let note = card_note(&json!({"unattended": {"tainted": true}})).unwrap();
    assert!(note.contains(crate::asks::TAINTED_NOTE), "{note}");
    assert!(
        !card_note(&json!({"unattended": {"tainted": false}}))
            .unwrap()
            .contains(crate::asks::TAINTED_NOTE)
    );
}

#[test]
fn a_pause_raises_no_card() {
    let store = Store::open_in_memory().unwrap();
    let tz = chrono_tz::Asia::Seoul;
    let now = Utc::now();
    let ok = admit(
        &store,
        tz,
        Item::MailSend,
        "a@x.com",
        "mail_send",
        Some("briefing-1"),
        now,
    );
    assert!(
        matches!(ok, Ok(Some(ref k)) if !k.deferred),
        "{:?}",
        ok.as_ref().err()
    );
    crate::bounds::set_paused(&store, true, "시험", now).unwrap();
    // 지금의 멈춤 규칙: 스스로 시작한 실행(숙고·생각의 하기·스스로 만든 작업)은 카드도 올리지 않는다.
    let paused = admit(
        &store,
        tz,
        Item::MailSend,
        "b@x.com",
        "mail_send",
        Some("ponder-1"),
        now,
    );
    assert_eq!(paused.err().as_deref(), Some(PAUSED_TEXT));
    // 사용자가 정한 실행(브리핑)은 멈춤으로 서지 않는다.
    let briefing = admit(
        &store,
        tz,
        Item::MailSend,
        "c@x.com",
        "mail_send",
        Some("briefing-2"),
        now,
    );
    assert!(briefing.is_ok());
}
