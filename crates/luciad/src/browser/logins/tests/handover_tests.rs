//! 화면 넘겨받기와 로그인(결정 0080 C4): 끝날 때의 판정, 확인 카드 `login_confirm`, 저장된 값 넣기, 순서를 레시피
//! 초안으로. 가짜 브라우저로 본다.

use chrono::TimeZone as _;

use super::*;
use crate::approvals::{KIND_LOGIN_CONFIRM, KIND_LOGIN_RECIPE};
use crate::browser::logins::factors::{FAKE_NOW, totp_credential};
use crate::browser::logins::handover::HandNote;
use crate::browser::recipe::{Step, Target};
use crate::browser::{FillKind, HandFocus};

const LOGIN_URL: &str = "https://sso.school.ac.kr/auth/login";
/// 시험용 TOTP 비밀(RFC 6238 부록 B의 것. 실제 비밀이 아니다).
const SECRET: &str = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";

/// 로그인 주소의 쿠키 이름을 차례로 둔다(넘겨받기 시작 때 하나, 끝날 때 하나).
fn cookies(s: &Setup, seq: &[&[&str]]) {
    s.browser.names_at.lock().unwrap().insert(
        LOGIN_URL.into(),
        seq.iter()
            .map(|n| n.iter().map(|x| (*x).to_owned()).collect())
            .collect(),
    );
}

fn state(s: &Setup) -> (SessionState, bool) {
    let x = s.logins.status().into_iter().find(|x| x.id == SSO).unwrap();
    (x.state, x.marked)
}

/// 올라간 카드(승인 데스크로 보낸 것)를 차례로 꺼낸다.
fn cards(s: &mut Setup) -> Vec<lucia_store::Approval> {
    let mut out = Vec::new();
    while let Ok(id) = s.posts.try_recv() {
        out.push(s.store.lock().unwrap().approval(&id).unwrap().unwrap());
    }
    out
}

fn activity(s: &Setup) -> Vec<String> {
    s.store
        .lock()
        .unwrap()
        .recent_activity(50)
        .unwrap()
        .into_iter()
        .map(|a| format!("{} {}", a.kind, a.summary))
        .collect()
}

async fn begin(s: &Setup) {
    s.logins.set_handover(true);
    s.logins.handover_began().await;
}

async fn end(s: &Setup, urls: &[&str]) {
    let urls: Vec<String> = urls.iter().map(|u| (*u).to_owned()).collect();
    s.logins.set_handover(false);
    s.logins.handover_finished(&urls).await;
}

fn target(tag: &str, kind: &str, label: &str) -> Target {
    Target {
        css: format!("#{label}"),
        tag: tag.into(),
        kind: kind.into(),
        label: label.into(),
    }
}

/// 사용자가 스스로 시작한 넘겨받기도 끝날 때 판정한다: 표지가 있으면 그 쿠키, 없으면 새로 생긴 쿠키.
#[tokio::test]
async fn user_started_handovers_are_judged_by_marker_or_fresh_cookie() {
    // 1. 표지가 있는 계정: 로그인 페이지를 열고 마친 뒤 그 쿠키가 생겼다.
    let s = sso_setup();
    s.store
        .lock()
        .unwrap()
        .set_site_account_marker(SSO, Some("SSO_AUTH"), Utc::now())
        .unwrap();
    cookies(&s, &[&["JSESSIONID"], &["JSESSIONID", "SSO_AUTH"]]);
    begin(&s).await;
    s.logins.handover_seen(&[LOGIN_URL.to_owned()]);
    end(&s, &["https://sso.school.ac.kr/main"]).await;
    assert_eq!(state(&s), (SessionState::Ok, true));
    assert!(
        s.notes
            .0
            .lock()
            .unwrap()
            .last()
            .unwrap()
            .contains("로그인된 것을 확인")
    );

    // 2. 표지가 없는 계정: 영역 안을 돌다 끝났고 새 세션 쿠키가 생겼다 → 로그인됨, 그 쿠키를 표지로.
    let s = sso_setup();
    cookies(
        &s,
        &[&["JSESSIONID", "_ga"], &["JSESSIONID", "_ga", "SSO_AUTH"]],
    );
    begin(&s).await;
    end(&s, &["https://lms.school.ac.kr/course"]).await;
    assert_eq!(state(&s), (SessionState::Ok, true));
    assert_eq!(
        s.logins.site(SSO).unwrap().login.marker_cookie.as_deref(),
        Some("SSO_AUTH")
    );

    // 3. 이미 로그인됨인 계정이 그대로면 다시 알리지 않는다.
    let notes = s.notes.0.lock().unwrap().len();
    cookies(&s, &[&["SSO_AUTH"], &["SSO_AUTH"]]);
    begin(&s).await;
    end(&s, &["https://lms.school.ac.kr/course"]).await;
    assert_eq!(s.notes.0.lock().unwrap().len(), notes);
}

/// 가리지 못했고 로그인을 하려던 흔적(로그인 주소를 열었다)이 있으면 확인 카드를 올린다(같은 계정에 하나만).
/// 흔적이 없는 계정은 조용히 둔다.
#[tokio::test]
async fn undecided_logins_get_one_confirm_card_and_untried_ones_stay_quiet() {
    let mut s = sso_setup();
    cookies(&s, &[&["JSESSIONID"]]);
    // 흔적 없음: 아무것도 하지 않는다.
    begin(&s).await;
    end(&s, &["https://lms.school.ac.kr/"]).await;
    assert!(cards(&mut s).is_empty());
    assert_eq!(state(&s).0, SessionState::Unknown);
    assert!(s.notes.0.lock().unwrap().is_empty());

    // 로그인 주소를 열었다: 카드. 상태는 바꾸지 않고 알림 글은 보내지 않는다.
    begin(&s).await;
    s.logins.handover_seen(&[format!("{LOGIN_URL}?next=/x")]);
    end(&s, &["https://lms.school.ac.kr/"]).await;
    let got = cards(&mut s);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].kind, KIND_LOGIN_CONFIRM);
    assert_eq!(got[0].payload["account"], SSO);
    assert_eq!(got[0].payload["why"], "opened");
    assert!(got[0].payload["recipe"].is_null());
    assert!(got[0].expires_at > Utc::now() + Duration::hours(11));
    assert_eq!(state(&s).0, SessionState::Unknown);
    assert!(
        s.notes.0.lock().unwrap().is_empty(),
        "카드가 알림 글을 대신한다"
    );

    // 같은 계정의 카드가 기다리는 동안 다시 올리지 않는다.
    begin(&s).await;
    s.logins.handover_seen(&[LOGIN_URL.to_owned()]);
    end(&s, &[]).await;
    assert!(cards(&mut s).is_empty());
}

/// 사람 확인 단계에서 멈춘 계정: 가리지 못하면 "사람 필요"로 적고 카드로 묻는다. 카드를 올리지 못하면 지금의
/// 알림 글(관리 화면 단추 안내)로.
#[tokio::test]
async fn waiting_logins_that_stay_undecided_ask_or_fall_back_to_the_note() {
    let mut s = sso_setup();
    s.store
        .lock()
        .unwrap()
        .set_site_account_marker(SSO, Some("SSO_AUTH"), Utc::now())
        .unwrap();
    cookies(&s, &[&["JSESSIONID"]]);
    let human = || {
        Ok(LoginResult::NeedsHuman {
            why: "추가 보안 확인".into(),
        })
    };
    s.browser.logins.lock().unwrap().push_back(human());
    assert!(s.logins.login_saved(SSO).await.is_err());
    begin(&s).await;
    end(&s, &["https://example.org/"]).await;
    let got = cards(&mut s);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].payload["why"], "awaiting");
    assert_eq!(state(&s).0, SessionState::NeedsHuman);
    assert!(
        !s.notes
            .0
            .lock()
            .unwrap()
            .last()
            .unwrap()
            .contains("/logins")
    );

    // 승인 데스크가 멈췄으면 알림 글로 안내한다.
    let (_, dead) = mpsc::unbounded_channel();
    s.posts = dead;
    s.store
        .lock()
        .unwrap()
        .decide_approval(&got[0].id, false, Utc::now())
        .ok();
    s.browser.logins.lock().unwrap().push_back(human());
    assert!(s.logins.login_saved(SSO).await.is_err());
    begin(&s).await;
    end(&s, &[]).await;
    let last = s.notes.0.lock().unwrap().last().cloned().unwrap();
    assert!(
        last.contains("확인하지 못했습니다") && last.contains("/logins"),
        "{last}"
    );
}

/// 확인 카드의 두 답: [로그인됐어요]는 로그인됨, [아니요]는 "사람 필요".
#[tokio::test]
async fn confirm_answers_mark_logged_in_or_needing_a_human() {
    let mut s = sso_setup();
    let note = s
        .logins
        .confirm_handover_login(&json!({ "account": SSO, "recipe": null }))
        .unwrap();
    assert!(note.contains("로그인된 것으로"), "{note}");
    assert_eq!(state(&s).0, SessionState::Ok);
    assert!(cards(&mut s).is_empty(), "순서가 없으면 레시피 카드도 없다");
    s.logins.handover_login_denied(SSO);
    assert_eq!(state(&s).0, SessionState::NeedsHuman);
    assert!(
        s.logins
            .confirm_handover_login(&json!({ "account": "nope" }))
            .is_err()
    );
}

/// 넣기는 그 계정의 로그인 영역 안에서만, 비밀번호는 비밀번호 칸에만. 값은 응답(오류 글)과 활동 기록에 없다.
#[tokio::test]
async fn fills_stay_in_the_realm_and_passwords_go_only_to_password_fields() {
    let s = sso_setup();
    let opts = s.logins.handover_fill_options(LOGIN_URL).unwrap();
    assert_eq!(opts.account, SSO);
    assert_eq!(opts.kinds, [FillKind::Username, FillKind::Password]);
    assert!(
        s.logins
            .handover_fill_options("https://evil.example.net/login")
            .is_none()
    );
    let focus = |url: &str, editable: bool, password: bool| HandFocus {
        url: url.into(),
        editable,
        password,
    };
    let mut errors = Vec::new();
    // 계정이 없는 화면.
    errors.push(
        s.logins
            .handover_fill_value(
                &focus("https://evil.example.net/login", true, true),
                FillKind::Password,
            )
            .await
            .unwrap_err(),
    );
    // 글을 넣을 수 없는 자리.
    errors.push(
        s.logins
            .handover_fill_value(&focus(LOGIN_URL, false, false), FillKind::Username)
            .await
            .unwrap_err(),
    );
    // 비밀번호 칸이 아니다.
    let e = s
        .logins
        .handover_fill_value(&focus(LOGIN_URL, true, false), FillKind::Password)
        .await
        .unwrap_err();
    assert!(e.contains("비밀번호 칸에만"), "{e}");
    errors.push(e);
    // TOTP 비밀이 없다.
    errors.push(
        s.logins
            .handover_fill_value(&focus(LOGIN_URL, true, false), FillKind::Code)
            .await
            .unwrap_err(),
    );
    assert!(errors.iter().all(|e| !e.contains("sso-pw-1")), "{errors:?}");

    let id = s
        .logins
        .handover_fill_value(&focus(LOGIN_URL, true, false), FillKind::Username)
        .await
        .unwrap();
    assert_eq!((id.value.as_str(), id.password), ("stu", false));
    let pw = s
        .logins
        .handover_fill_value(
            &focus("https://lms.school.ac.kr/sso", true, true),
            FillKind::Password,
        )
        .await
        .unwrap();
    assert_eq!(pw.value, "sso-pw-1");
    assert!(pw.password);
    assert_eq!(pw.host, "lms.school.ac.kr");
    assert!(!format!("{pw:?}").contains("sso-pw-1"));
    s.logins.handover_filled(&pw);
    let acts = activity(&s);
    assert!(
        acts.iter().any(|a| a.contains("저장된 비밀번호를 넣음")),
        "{acts:?}"
    );
    assert!(acts.iter().all(|a| !a.contains("sso-pw-1")));
}

/// 인증 코드는 TOTP 비밀이 있을 때만, 칸에 5초도 안 남았으면 다음 칸의 코드.
#[tokio::test(start_paused = true)]
async fn codes_wait_for_the_next_step_when_less_than_five_seconds_are_left() {
    let s = sso_setup();
    let credential = s
        .store
        .lock()
        .unwrap()
        .site_account(SSO)
        .unwrap()
        .unwrap()
        .credential;
    s.secrets
        .0
        .lock()
        .unwrap()
        .insert(totp_credential(&credential), SECRET.into());
    assert!(
        s.logins
            .handover_fill_options(LOGIN_URL)
            .unwrap()
            .kinds
            .contains(&FillKind::Code)
    );
    let base = Utc.with_ymd_and_hms(2026, 12, 3, 10, 0, 0).unwrap(); // 칸의 시작
    let focus = HandFocus {
        url: LOGIN_URL.into(),
        editable: true,
        password: false,
    };
    let step = crate::totp::step_of(base.timestamp());
    FAKE_NOW.with(|c| {
        c.set(Some((
            base + Duration::seconds(10),
            tokio::time::Instant::now(),
        )))
    });
    let now = s
        .logins
        .handover_fill_value(&focus, FillKind::Code)
        .await
        .unwrap();
    assert_eq!(now.value, crate::totp::code_for_step(SECRET, step).unwrap());
    FAKE_NOW.with(|c| {
        c.set(Some((
            base + Duration::seconds(27),
            tokio::time::Instant::now(),
        )))
    });
    let next = s
        .logins
        .handover_fill_value(&focus, FillKind::Code)
        .await
        .unwrap();
    assert_eq!(
        next.value,
        crate::totp::code_for_step(SECRET, step + 1).unwrap()
    );
    FAKE_NOW.with(|c| c.set(None));
}

/// 순서 남기기는 넘겨받는 중에 켰을 때만, 하나만. 누르기와 저장된 값 넣기만 적고 글은 적지 않는다. 로그인된 것이
/// 확인되고 초안이 검증을 지나야 레시피 확인 카드가 오른다(넘겨받기에서 남긴 순서로 보인다).
#[tokio::test]
async fn recording_writes_only_when_on_and_needs_a_valid_draft_for_a_card() {
    let mut s = sso_setup();
    assert!(
        s.logins.handover_record(SSO, true).is_err(),
        "넘겨받는 중에만"
    );
    s.store
        .lock()
        .unwrap()
        .set_site_account_marker(SSO, Some("SSO_AUTH"), Utc::now())
        .unwrap();

    // 켜지 않았으면 아무것도 적지 않는다.
    cookies(&s, &[&["JSESSIONID"], &["SSO_AUTH"]]);
    begin(&s).await;
    s.logins.handover_note(HandNote::Click(Ok((
        target("BUTTON", "button", "로그인"),
        None,
    ))));
    assert!(s.logins.handover_recording().is_none());
    end(&s, &[LOGIN_URL]).await;
    assert!(cards(&mut s).iter().all(|c| c.kind != KIND_LOGIN_RECIPE));

    // 켠다: 계정 하나만.
    cookies(&s, &[&["JSESSIONID"], &["SSO_AUTH"]]);
    begin(&s).await;
    assert!(
        s.logins
            .handover_record_choices()
            .iter()
            .any(|(id, _)| id == SSO)
    );
    assert!(s.logins.handover_record("nope.example.net", true).is_err());
    s.logins.handover_record(SSO, true).unwrap();
    assert!(s.logins.handover_record("quasarzone", true).is_err());
    s.logins.handover_note(HandNote::Text);
    s.logins
        .handover_note(HandNote::Click(Err("새 창이다".into())));
    s.logins.handover_note(HandNote::Fill(
        FillKind::Username,
        Ok((target("INPUT", "text", "아이디"), None)),
    ));
    let pw = s
        .logins
        .handover_fill_value(
            &HandFocus {
                url: LOGIN_URL.into(),
                editable: true,
                password: true,
            },
            FillKind::Password,
        )
        .await
        .unwrap();
    s.logins.handover_filled(&pw);
    s.logins.handover_note(HandNote::Fill(
        FillKind::Password,
        Ok((target("INPUT", "password", "비밀번호"), None)),
    ));
    s.logins.handover_note(HandNote::Click(Ok((
        target("BUTTON", "submit", "로그인"),
        None,
    ))));
    let st = s.logins.handover_recording().unwrap();
    assert_eq!(st.steps, 4, "열기, 아이디, 비밀번호, 누르기");
    assert!(st.skipped && st.text_skipped);
    end(&s, &["https://sso.school.ac.kr/main"]).await;
    assert!(
        s.logins.handover_recording().is_none(),
        "넘겨받기가 끝나면 녹화도 끝난다"
    );
    let recipe_cards: Vec<_> = cards(&mut s)
        .into_iter()
        .filter(|c| c.kind == KIND_LOGIN_RECIPE)
        .collect();
    assert_eq!(recipe_cards.len(), 1);
    let p = &recipe_cards[0].payload;
    assert_eq!(p["from_handover"], true);
    assert_eq!(
        (p["skipped"].as_bool(), p["text_skipped"].as_bool()),
        (Some(true), Some(true))
    );
    assert_eq!(p["password_host"], "sso.school.ac.kr");
    let steps: Vec<Step> = serde_json::from_value(p["steps"].clone()).unwrap();
    let names: Vec<&str> = steps.iter().map(Step::name).collect();
    assert_eq!(
        names,
        ["open", "username", "password", "click", "logged_in"]
    );
    assert!(!p.to_string().contains("sso-pw-1") && !p.to_string().contains("\"stu\""));

    // 비밀번호를 넣지 않은 순서는 카드가 되지 않는다(까닭을 알린다).
    cookies(&s, &[&["JSESSIONID"], &["SSO_AUTH"]]);
    begin(&s).await;
    s.logins.handover_record(SSO, true).unwrap();
    s.logins.handover_note(HandNote::Click(Ok((
        target("BUTTON", "submit", "로그인"),
        None,
    ))));
    end(&s, &[LOGIN_URL]).await;
    assert!(cards(&mut s).iter().all(|c| c.kind != KIND_LOGIN_RECIPE));
    assert!(
        s.notes
            .0
            .lock()
            .unwrap()
            .last()
            .unwrap()
            .contains("레시피 초안으로 쓰지 못해")
    );
}

/// 가리지 못한 계정의 순서는 확인 카드에 실리고, [로그인됐어요]를 누르면 레시피 확인 카드가 따로 오른다.
#[tokio::test]
async fn an_undecided_recording_rides_on_the_confirm_card() {
    let mut s = sso_setup();
    cookies(&s, &[&["JSESSIONID"]]);
    begin(&s).await;
    s.logins.handover_record(SSO, true).unwrap();
    s.logins.handover_note(HandNote::Fill(
        FillKind::Password,
        Ok((target("INPUT", "password", "비밀번호"), None)),
    ));
    end(&s, &[]).await;
    let got = cards(&mut s);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].kind, KIND_LOGIN_CONFIRM);
    let recipe = &got[0].payload["recipe"];
    assert!(
        recipe["lines"].as_array().is_some_and(|l| l.len() == 3),
        "{recipe}"
    );
    s.logins.confirm_handover_login(&got[0].payload).unwrap();
    assert_eq!(state(&s).0, SessionState::Ok);
    let next = cards(&mut s);
    assert_eq!(next.len(), 1);
    assert_eq!(next[0].kind, KIND_LOGIN_RECIPE);
    assert_eq!(next[0].payload["from_handover"], true);
}
