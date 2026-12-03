//! 결정 0080 C4: 기다리는 로그인(다른 기기의 승인)과 다른 계정으로 로그인(`via`). 가짜 브라우저로 본다.

use super::super::via::{NEEDS_RECIPE, VIA_WARNING};
use super::super::waiting::APPROVAL_NOTE;
use super::*;
use crate::browser::Pointer;
use crate::browser::recipe::{self, FrameSel, Step, Target};
use crate::browser::recorder::StepArgs;
use lucia_store::RecipeSource;

const KAKAO: &str = "accounts.kakao.com";
const SHOP: &str = "shop.example.net";

fn approval(qr: bool) -> Result<LoginResult, BrowserError> {
    Ok(LoginResult::NeedsApproval {
        why: "앱에서 승인".into(),
        qr,
    })
}

fn names(s: &Setup, list: &[&[&str]]) {
    *s.browser.names.lock().unwrap() = list
        .iter()
        .map(|l| l.iter().map(|n| (*n).to_owned()).collect())
        .collect();
}

fn state_of(s: &Setup, id: &str) -> (SessionState, String) {
    let a = s.store.lock().unwrap().site_account(id).unwrap().unwrap();
    (a.state, a.state_note)
}

fn notes(s: &Setup) -> Vec<String> {
    s.notes.0.lock().unwrap().clone()
}

/// 승인을 기다리는 계정(sso)에 bind와 짧은 시간.
fn waiting_setup() -> Setup {
    let s = sso_setup();
    s.logins.bind();
    s.logins.set_approval_timing(9, 3);
    s
}

/// 사람이 승인한 재로그인: 기다림을 따로 띄우고 바로 답한다(알림도). 기다리는 동안 브라우저를 붙잡는다. 표지가
/// 나타나면 로그인됨으로 적고 알린다.
#[tokio::test(start_paused = true)]
async fn approval_waits_with_a_human_answers_at_once_and_sees_the_marker() {
    let s = waiting_setup();
    names(
        &s,
        &[
            &["JSESSIONID"],
            &["JSESSIONID"],
            &["JSESSIONID", "SSO_AUTH"],
        ],
    );
    s.browser.logins.lock().unwrap().push_back(approval(false));
    let out = s.logins.login_saved(SSO).await.unwrap();
    let SavedLogin::Waiting(note) = out else {
        panic!("{out:?}");
    };
    assert!(note.contains("휴대폰에서 승인해 주세요"), "{note}");
    assert!(
        !note.contains("/browser/handover"),
        "QR이 아니면 넘겨받기 링크는 없다"
    );
    assert!(notes(&s).last().unwrap().contains("휴대폰에서 승인"));
    assert!(s.logins.approval_waiting());
    assert!(s.logins.code_pending(), "기다리는 동안 브라우저를 붙잡는다");
    assert!(s.logins.held_by_human());
    let st = s.logins.status().into_iter().find(|x| x.id == SSO).unwrap();
    assert!(st.approval_left.is_some());
    // 기다리는 작업이 표지를 본다.
    tokio::time::sleep(std::time::Duration::from_secs(8)).await;
    assert!(!s.logins.approval_waiting());
    assert_eq!(state_of(&s, SSO).0, SessionState::Ok);
    assert_eq!(
        s.logins.site(SSO).unwrap().login.marker_cookie.as_deref(),
        Some("SSO_AUTH")
    );
    assert!(notes(&s).last().unwrap().contains("로그인됐습니다"));
    assert!(
        s.store
            .lock()
            .unwrap()
            .recent_activity(20)
            .unwrap()
            .iter()
            .any(|a| a.kind == "login_ok")
    );
}

/// 시간 안에 승인이 오지 않으면 "사람 필요"로 적고 넘겨받기 안내를 보낸다. QR이면 처음 안내에 넘겨받기 링크가 있다
/// (QR 그림은 보내지 않는다).
#[tokio::test(start_paused = true)]
async fn approval_timeout_needs_a_human_and_points_to_the_handover() {
    let s = waiting_setup();
    names(&s, &[&["JSESSIONID"]]);
    s.browser.logins.lock().unwrap().push_back(approval(true));
    let SavedLogin::Waiting(note) = s.logins.login_saved(SSO).await.unwrap() else {
        panic!("기다려야 한다");
    };
    assert!(
        note.contains("QR은 브라우저 화면 넘겨받기에서 보입니다"),
        "{note}"
    );
    assert!(note.ends_with("/browser/handover"), "{note}");
    tokio::time::sleep(std::time::Duration::from_secs(15)).await;
    assert!(!s.logins.approval_waiting());
    let (state, why) = state_of(&s, SSO);
    assert_eq!(state, SessionState::NeedsHuman);
    assert!(why.contains("시간 안에 오지 않음"), "{why}");
    let last = notes(&s).last().cloned().unwrap();
    assert!(
        last.contains("🧩") && last.contains("/browser/handover"),
        "{last}"
    );
}

/// 사람이 없는 길(위임된 재로그인을 사람 없는 실행이 부름)과 밤 점검은 기다리지도 알리지도 않는다: "사람 필요".
#[tokio::test(start_paused = true)]
async fn no_human_or_night_neither_waits_nor_notifies() {
    let s = waiting_setup();
    names(&s, &[&["JSESSIONID"]]);
    s.browser.logins.lock().unwrap().push_back(approval(false));
    let e = s.logins.login_delegated(SSO, "시험").await.unwrap_err();
    assert!(e.contains("사람 필요"), "{e}");
    assert!(!s.logins.approval_waiting());
    assert!(notes(&s).is_empty(), "{:?}", notes(&s));
    assert_eq!(
        state_of(&s, SSO),
        (SessionState::NeedsHuman, APPROVAL_NOTE.to_owned())
    );
    // 밤 점검: 사람이 승인한 길이어도 기다리지 않는다.
    s.browser.logins.lock().unwrap().push_back(approval(false));
    let e = crate::browser::session_check::quietly(s.logins.login_saved(SSO))
        .await
        .unwrap_err();
    assert!(e.contains("사람 필요"), "{e}");
    assert!(!s.logins.approval_waiting());
    assert!(notes(&s).is_empty());
    assert!(s.posts.is_empty(), "카드도 없다");
}

/// 한 번에 하나만 기다린다: 기다리는 동안 다른 로그인은 브라우저를 건드리지 않고 "이미 기다리는 중"으로 답한다.
#[tokio::test(start_paused = true)]
async fn only_one_approval_is_awaited_at_a_time() {
    let s = waiting_setup();
    names(&s, &[&["JSESSIONID"]]);
    s.browser.logins.lock().unwrap().push_back(approval(false));
    assert!(matches!(
        s.logins.login_saved(SSO).await,
        Ok(SavedLogin::Waiting(_))
    ));
    let logins_before = s
        .browser
        .calls
        .lock()
        .unwrap()
        .iter()
        .filter(|(k, _)| k == "login")
        .count();
    let again = s.logins.login_saved("quasarzone").await;
    let Ok(SavedLogin::Waiting(busy)) = again else {
        panic!("{again:?}");
    };
    assert!(busy.contains("이미"), "{busy}");
    let logins_after = s
        .browser
        .calls
        .lock()
        .unwrap()
        .iter()
        .filter(|(k, _)| k == "login")
        .count();
    assert_eq!(logins_before, logins_after);
}

/// 입력한 로그인(링크·카드)도 승인 대기면 결과 화면은 "아직 끝나지 않음"이고 기다린다.
#[tokio::test(start_paused = true)]
async fn typed_logins_waiting_for_approval_are_pending() {
    let s = setup();
    s.logins.bind();
    s.logins.set_approval_timing(9, 3);
    names(&s, &[&["PHPSESSID"]]);
    s.logins.request("quasarzone", "처음", None).await.unwrap();
    let token = super::token_from(&notes(&s)[0]);
    s.browser.logins.lock().unwrap().push_back(approval(false));
    let out = s.logins.form_submit(&token, "me", "pw-1", false).await;
    let FormOutcome::Pending {
        note, code_link, ..
    } = out
    else {
        panic!("{out:?}");
    };
    assert!(note.contains("휴대폰에서 승인"), "{note}");
    assert_eq!(code_link, None);
    assert!(s.logins.approval_waiting());
}

// ---------- 다른 계정으로 로그인 ----------

/// 그 회사 계정(저장된 로그인, 표지 KAKAO_AUTH)과 그 계정으로 들어가는 서비스 계정(레시피).
fn via_setup() -> Setup {
    let s = setup();
    {
        let store = s.store.lock().unwrap();
        seed_saved(&store, KAKAO, "site-kakao", "me@example.com");
        store
            .set_site_account_label(KAKAO, "카카오", Utc::now())
            .unwrap();
        store
            .set_site_account_marker(KAKAO, Some("KAKAO_AUTH"), Utc::now())
            .unwrap();
        store
            .ensure_site_account(
                &NewSiteAccount {
                    id: SHOP,
                    site: SHOP,
                    login_url: Some("https://shop.example.net/login"),
                    credential: "site-shop",
                },
                Utc::now(),
            )
            .unwrap();
        store
            .add_site_account_host(SHOP, "kauth.kakao.com", Utc::now())
            .unwrap();
    }
    s.secrets.0.lock().unwrap().insert(
        "site-kakao".into(),
        json!({ "password": "kakao-pw-9" }).to_string(),
    );
    s.logins.set_via(SHOP, Some(KAKAO)).unwrap();
    s
}

fn target(label: &str) -> Target {
    Target {
        css: format!("#{}", label.len()),
        tag: "BUTTON".into(),
        kind: "button".into(),
        label: label.into(),
    }
}

fn via_steps() -> Vec<Step> {
    vec![
        Step::Open {
            url: format!("https://{SHOP}/login"),
        },
        Step::Click {
            target: target("카카오로 로그인"),
            optional: false,
        },
        Step::Click {
            target: target("동의하고 계속하기"),
            optional: true,
        },
        Step::LoggedIn {
            cookie: Some("SHOP_SESSION".into()),
            target: None,
            url_has: None,
        },
    ]
}

fn with_via_recipe(s: &Setup) {
    let st = via_steps();
    s.store
        .lock()
        .unwrap()
        .put_login_recipe(
            SHOP,
            &recipe::to_json(&st),
            &recipe::hash(&st),
            RecipeSource::Lucia,
            Utc::now(),
        )
        .unwrap();
}

/// 자기 자신·사슬은 거절한다. 레시피가 없는 `via` 계정의 로그인 요청은 레시피가 필요하다고 답한다.
#[tokio::test]
async fn via_refuses_itself_and_chains_and_needs_a_recipe() {
    let s = via_setup();
    assert!(s.logins.set_via(SHOP, Some(SHOP)).is_err());
    assert!(s.logins.set_via(KAKAO, Some(SHOP)).is_err(), "사슬");
    assert!(s.logins.set_via("quasarzone", Some(SHOP)).is_err(), "사슬");
    let e = s.logins.request(SHOP, "시험", None).await.unwrap_err();
    assert!(e.contains(NEEDS_RECIPE), "{e}");
    assert!(notes(&s).is_empty(), "아이디·비밀번호를 청하지 않는다");
    assert!(!s.logins.has_saved(SHOP));
    with_via_recipe(&s);
    assert!(s.logins.has_saved(SHOP));
    // 레시피가 있으면 재로그인 카드: 아이디 자리에 그 회사 계정.
    assert_eq!(
        s.logins.request(SHOP, "시험", None).await.unwrap(),
        Requested::ApprovalCard
    );
}

/// `via` 계정의 레시피: 비밀 단계는 거절하고 로그인됨 확인이 꼭 있어야 한다.
#[test]
fn via_recipes_refuse_secret_steps_and_need_logged_in() {
    let site = SiteProfile::generic(&Url::parse("https://shop.example.net/login").unwrap())
        .unwrap()
        .with_account(&["kauth.kakao.com".into()], None);
    assert!(recipe::check_via(&via_steps(), &site).is_ok());
    assert!(
        recipe::check(&via_steps(), &site).is_err(),
        "아이디·비밀번호 계정이면 비밀번호가 꼭 있다"
    );
    let mut secret = via_steps();
    secret.insert(1, Step::Password { target: None });
    assert!(recipe::check_via(&secret, &site).is_err());
    let mut no_check = via_steps();
    no_check.pop();
    assert!(recipe::check_via(&no_check, &site).is_err());
    // optional은 해시가 옛 레시피와 같게 거짓일 때 싣지 않는다.
    let json = recipe::to_json(&via_steps());
    assert_eq!(json.matches("optional").count(), 1, "{json}");
}

/// 재생: 그 회사 계정이 살아 있으면 비밀 없이 서비스의 레시피만. 풀렸으면 그 계정부터 한 번 다시 로그인한다.
#[tokio::test]
async fn via_replays_without_secrets_and_relogs_the_company_first_once() {
    let s = via_setup();
    with_via_recipe(&s);
    // 1. 그 회사 세션이 살아 있다.
    names(&s, &[&["KAKAO_AUTH"]]);
    let out = s.logins.login_saved(SHOP).await.unwrap();
    assert!(
        matches!(out, SavedLogin::LoggedIn(ref n) if n.contains("카카오 계정으로")),
        "{out:?}"
    );
    assert_eq!(s.browser.played.lock().unwrap().len(), 1);
    assert_eq!(s.browser.played.lock().unwrap()[0], via_steps());
    assert_eq!(
        s.browser.passwords.lock().unwrap().as_slice(),
        [String::new()]
    );
    assert_eq!(state_of(&s, SHOP).0, SessionState::Ok);
    // 2. 풀렸다: 그 회사 계정에 저장된 로그인으로 먼저(한 번) 다시 로그인하고 서비스로.
    names(&s, &[&["OTHER"]]);
    let out = s.logins.login_saved(SHOP).await.unwrap();
    assert!(matches!(out, SavedLogin::LoggedIn(_)), "{out:?}");
    let calls: Vec<String> = s
        .browser
        .calls
        .lock()
        .unwrap()
        .iter()
        .filter(|(k, _)| k == "login")
        .map(|(_, a)| a.clone())
        .collect();
    assert_eq!(
        calls,
        vec![
            format!("{SHOP}:"),
            format!("{KAKAO}:me@example.com"),
            format!("{SHOP}:"),
        ]
    );
    // 3. 그 회사 계정의 재로그인이 안 되면 "사람 필요"(까닭에 그 계정)로 끝내고 서비스는 재생하지 않는다.
    s.browser
        .logins
        .lock()
        .unwrap()
        .push_back(Ok(LoginResult::Rejected("비밀번호가 틀렸다".into())));
    let played = s.browser.played.lock().unwrap().len();
    let e = s.logins.login_saved(SHOP).await.unwrap_err();
    assert!(e.contains("카카오 계정의 로그인이 풀림"), "{e}");
    assert_eq!(s.browser.played.lock().unwrap().len(), played);
    let (state, why) = state_of(&s, SHOP);
    assert_eq!(state, SessionState::NeedsHuman);
    assert!(why.contains("카카오 계정의 로그인이 풀림"), "{why}");
    // 밤 점검은 그 회사 계정이 "사람 필요"면 서비스 계정도 보류한다.
    s.store
        .lock()
        .unwrap()
        .set_site_account_state(KAKAO, SessionState::NeedsHuman, "캡차", false, Utc::now())
        .unwrap();
    assert!(s.logins.via_hold(SHOP).is_some());
}

/// 위임된 재로그인이면 그 회사 호스트의 위임도 로그인을 허용해야 그 계정부터 다시 로그인한다.
#[tokio::test]
async fn delegated_via_logins_need_the_company_grant_to_relog_it() {
    let s = via_setup();
    with_via_recipe(&s);
    names(&s, &[&["OTHER"]]);
    let e = s.logins.login_delegated(SHOP, "시험").await.unwrap_err();
    assert!(e.contains("위임이 로그인을 허용하지 않아"), "{e}");
    assert!(s.browser.played.lock().unwrap().is_empty());
    assert!(
        !s.browser
            .calls
            .lock()
            .unwrap()
            .iter()
            .any(|(k, a)| k == "login" && a.starts_with(KAKAO))
    );
}

/// 녹화: 그 회사 호스트의 화면에서 누르기는 카드 없이는 일어나지 않는다. 승인하면 누르고 optional로 적는다.
/// 거절하면 적지 않는다. 비밀 단계는 두지 않는다.
#[tokio::test]
async fn consent_clicks_wait_for_a_card_and_refusal_records_nothing() {
    let mut s = via_setup();
    let page = |url: &str| crate::browser::PageView {
        url: url.into(),
        text: "카카오 계정으로 쇼핑에 로그인합니다. 제공 항목: 닉네임, 이메일".into(),
        ..crate::browser::PageView::default()
    };
    let shop = s.logins.site(SHOP).unwrap();
    s.browser
        .pages
        .lock()
        .unwrap()
        .push_back(Ok(page("https://shop.example.net/login")));
    let start = s.logins.recipe_start(&shop, None).await.unwrap();
    assert!(matches!(
        start,
        super::super::recipes::RecipeReply::View(..)
    ));
    assert!(
        s.browser.passwords.lock().unwrap().is_empty(),
        "비밀을 넣지 않는다"
    );
    // 비밀 단계는 거절.
    let pw = StepArgs {
        kind: "password".into(),
        ..StepArgs::default()
    };
    assert!(s.logins.recipe_step(&pw, None).await.is_err());
    // 서비스 호스트의 "카카오로 로그인"은 카드 없이 누른다.
    s.browser
        .pages
        .lock()
        .unwrap()
        .push_back(Ok(page("https://shop.example.net/login")));
    s.browser
        .targets
        .lock()
        .unwrap()
        .push_back(Ok((target("카카오로 로그인"), None)));
    s.browser
        .pages
        .lock()
        .unwrap()
        .push_back(Ok(page("https://kauth.kakao.com/oauth/authorize")));
    let click = StepArgs {
        kind: "click".into(),
        pointer: Some(Pointer::Ref("e1".into())),
        ..StepArgs::default()
    };
    s.logins.recipe_step(&click, None).await.unwrap();
    assert!(s.posts.is_empty());
    let clicks = |s: &Setup| {
        s.browser
            .calls
            .lock()
            .unwrap()
            .iter()
            .filter(|(k, a)| k == "recipe_step" && a == "click")
            .count()
    };
    assert_eq!(clicks(&s), 1);
    // 그 회사 호스트의 동의 화면: 누르지 않고 카드.
    s.browser
        .pages
        .lock()
        .unwrap()
        .push_back(Ok(page("https://kauth.kakao.com/oauth/authorize")));
    s.browser
        .targets
        .lock()
        .unwrap()
        .push_back(Ok((target("동의하고 계속하기"), None)));
    let got = s.logins.recipe_step(&click, None).await.unwrap();
    let super::super::recipes::RecipeReply::Note(note) = got else {
        panic!("카드를 올렸다고 답한다");
    };
    assert!(note.contains("누르지 않았다"), "{note}");
    assert_eq!(clicks(&s), 1, "카드 없이 누르지 않는다");
    let id = s.posts.try_recv().unwrap();
    let card = s.store.lock().unwrap().approval(&id).unwrap().unwrap();
    assert_eq!(card.kind, crate::approvals::KIND_LOGIN_CONSENT);
    assert_eq!(card.payload["host"], "kauth.kakao.com");
    assert_eq!(card.payload["label"], "동의하고 계속하기");
    assert!(
        card.payload["excerpt"]
            .as_str()
            .unwrap()
            .contains("제공 항목")
    );
    assert_eq!(card.payload["warning"], VIA_WARNING);
    // 거절: 적지 않는다.
    s.logins.consent_closed(&card.payload);
    assert_eq!(clicks(&s), 1);
    // 승인: 누르고 optional로 적는다.
    s.browser
        .pages
        .lock()
        .unwrap()
        .push_back(Ok(page("https://shop.example.net/")));
    let done = s.logins.confirm_consent(&card.payload).await.unwrap();
    assert!(done.contains("눌렀습니다"), "{done}");
    assert_eq!(clicks(&s), 2);
    let steps = {
        let slot = s.logins.recording.lock().await;
        slot.as_ref().unwrap().rec.steps().to_vec()
    };
    assert!(matches!(
        steps.last(),
        Some(Step::Click { optional: true, target }) if target.label == "동의하고 계속하기"
    ));
    let _: Option<FrameSel> = None;
}

/// 그 회사 계정을 잊으면 그것을 `via`로 둔 계정의 `via`가 비고 "사람 필요"가 된다.
#[tokio::test]
async fn forgetting_the_company_clears_via_and_needs_a_human() {
    let s = via_setup();
    s.logins.forget(KAKAO).await.unwrap();
    assert_eq!(s.logins.via_of(SHOP), None);
    let (state, why) = state_of(&s, SHOP);
    assert_eq!(state, SessionState::NeedsHuman);
    assert!(why.contains("잊음"), "{why}");
}

/// `via` 계정의 영역 확인 카드에는 경고 한 줄이 더 있다.
#[tokio::test]
async fn realm_cards_of_via_accounts_carry_the_warning() {
    let mut s = via_setup();
    with_via_recipe(&s);
    names(&s, &[&["KAKAO_AUTH"]]);
    s.browser
        .recipes
        .lock()
        .unwrap()
        .push_back(Ok(LoginResult::Elsewhere {
            host: "accounts.other.com".into(),
        }));
    assert!(s.logins.login_saved(SHOP).await.is_err());
    let id = s.posts.try_recv().unwrap();
    let card = s.store.lock().unwrap().approval(&id).unwrap().unwrap();
    assert_eq!(card.kind, crate::approvals::KIND_LOGIN_REALM);
    assert_eq!(card.payload["via_warning"], VIA_WARNING);
}
