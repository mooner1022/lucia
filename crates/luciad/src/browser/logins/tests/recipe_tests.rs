//! 로그인 레시피(결정 0080 C2)의 재생 분기·녹화·확인 카드. 가짜 브라우저로 본다.

use super::super::recipes::{RECIPE_CHECK_NOTE, RecipeReply};
use super::*;
use crate::browser::recipe::{self, Step};
use crate::browser::recorder::{FinishArgs, StepArgs};
use lucia_store::{RecipeSource, RecipeState};

const SSO: &str = "sso.school.ac.kr";
const PW: &str = "rcp-Secret-77";

fn steps() -> Vec<Step> {
    vec![
        Step::Open {
            url: format!("https://{SSO}/login"),
        },
        Step::Password { target: None },
        Step::LoggedIn {
            cookie: Some("SESSION".into()),
            target: None,
            url_has: None,
        },
    ]
}

/// 저장된 로그인과 승인된 레시피가 있는 일반 계정.
fn with_recipe(s: &Setup) {
    {
        let store = s.store.lock().unwrap();
        seed_saved(&store, SSO, "site-sso", "stu");
        let st = steps();
        store
            .put_login_recipe(
                SSO,
                &recipe::to_json(&st),
                &recipe::hash(&st),
                RecipeSource::Lucia,
                Utc::now(),
            )
            .unwrap();
    }
    s.secrets
        .0
        .lock()
        .unwrap()
        .insert("site-sso".into(), json!({ "password": PW }).to_string());
}

fn recipe_of(s: &Setup, id: &str) -> Option<lucia_store::LoginRecipe> {
    s.store.lock().unwrap().login_recipe(id).unwrap()
}

#[tokio::test]
async fn saved_logins_replay_the_recipe_and_two_failures_in_a_row_need_a_check() {
    let s = setup();
    with_recipe(&s);
    // 성공: 재생했고 실패 수는 0.
    assert!(matches!(
        s.logins.login_saved(SSO).await,
        Ok(SavedLogin::LoggedIn(_))
    ));
    assert_eq!(s.browser.played.lock().unwrap().len(), 1);
    assert_eq!(s.browser.played.lock().unwrap()[0], steps());
    assert!(recipe_of(&s, SSO).unwrap().last_ok_at.is_some());
    // 한 번 실패: 그 호출만 실패로 답한다.
    let failed = || {
        Ok(LoginResult::RecipeFailed {
            step: 2,
            why: "비밀번호 칸이 보이지 않는다".into(),
        })
    };
    s.browser.recipes.lock().unwrap().push_back(failed());
    let e = s.logins.login_saved(SSO).await.unwrap_err();
    assert!(e.contains("2번째 단계"), "{e}");
    let r = recipe_of(&s, SSO).unwrap();
    assert_eq!((r.fail_count, r.state), (1, RecipeState::Approved));
    // 성공하면 0으로, 그 뒤 두 번 이어 실패하면 확인 필요.
    s.logins.login_saved(SSO).await.unwrap();
    assert_eq!(recipe_of(&s, SSO).unwrap().fail_count, 0);
    s.browser.recipes.lock().unwrap().push_back(failed());
    s.browser.recipes.lock().unwrap().push_back(failed());
    assert!(s.logins.login_saved(SSO).await.is_err());
    assert!(s.logins.login_saved(SSO).await.is_err());
    let r = recipe_of(&s, SSO).unwrap();
    assert_eq!((r.fail_count, r.state), (2, RecipeState::NeedsCheck));
    let st = s.logins.status().into_iter().find(|x| x.id == SSO).unwrap();
    assert_eq!(
        (st.state, st.state_note.as_str()),
        (SessionState::NeedsHuman, RECIPE_CHECK_NOTE)
    );
    assert_eq!(st.recipe.unwrap().state, RecipeState::NeedsCheck);
    // 확인 필요면 재생하지 않는다.
    let played = s.browser.played.lock().unwrap().len();
    let e = s.logins.login_saved(SSO).await.unwrap_err();
    assert!(e.contains(RECIPE_CHECK_NOTE), "{e}");
    assert_eq!(s.browser.played.lock().unwrap().len(), played);
    // 다시 써 보기: 횟수를 0으로, "사람 필요"를 푼다.
    assert!(s.logins.retry_recipe(SSO).unwrap());
    let r = recipe_of(&s, SSO).unwrap();
    assert_eq!((r.fail_count, r.state), (0, RecipeState::Approved));
    let st = s.logins.status().into_iter().find(|x| x.id == SSO).unwrap();
    assert_eq!(st.state, SessionState::Expired);
    // 코드 필요·영역 밖은 지금처럼.
    s.browser
        .recipes
        .lock()
        .unwrap()
        .push_back(Ok(LoginResult::NeedsCode {
            hint: "인증 번호".into(),
        }));
    assert!(matches!(
        s.logins.login_saved(SSO).await,
        Ok(SavedLogin::NeedsCode(_))
    ));
    s.logins.code.lock().unwrap().take();
    s.browser
        .recipes
        .lock()
        .unwrap()
        .push_back(Ok(LoginResult::Elsewhere {
            host: "idp.partner.com".into(),
        }));
    let e = s.logins.login_saved(SSO).await.unwrap_err();
    assert!(e.contains("idp.partner.com"), "{e}");
    assert_eq!(
        recipe_of(&s, SSO).unwrap().fail_count,
        0,
        "길이 깨진 것만 센다"
    );
    // 비밀번호는 브라우저에만 갔다.
    assert!(s.browser.passwords.lock().unwrap().iter().all(|p| p == PW));
    assert_absent_from_store(&s, PW, true);
    // 지우면 일반 규칙으로 돌아간다.
    assert!(s.logins.delete_recipe(SSO).unwrap());
    let played = s.browser.played.lock().unwrap().len();
    s.logins.login_saved(SSO).await.unwrap();
    assert_eq!(s.browser.played.lock().unwrap().len(), played);
}

#[tokio::test]
async fn the_builtin_recipe_is_seeded_and_falls_back_to_the_old_path_once() {
    let s = setup();
    let r = recipe_of(&s, "quasarzone").expect("시작할 때 넣는다");
    assert_eq!(
        (r.source, r.state),
        (RecipeSource::Builtin, RecipeState::Approved)
    );
    let info = s.logins.recipe_info("quasarzone").unwrap();
    assert!(
        info.lines
            .iter()
            .any(|l| l.contains("‘로그인’을(를) 누른다")),
        "{:?}",
        info.lines
    );
    {
        let store = s.store.lock().unwrap();
        store
            .set_site_account_username("quasarzone", Some("me"), Utc::now())
            .unwrap();
    }
    s.secrets.0.lock().unwrap().insert(
        "site-quasarzone".into(),
        json!({ "password": PW }).to_string(),
    );
    // 내장 레시피가 맞지 않으면 옛 길로 한 번 더 해 본다.
    s.browser
        .recipes
        .lock()
        .unwrap()
        .push_back(Ok(LoginResult::RecipeFailed {
            step: 4,
            why: "누를 요소가 없다".into(),
        }));
    assert!(matches!(
        s.logins.login_saved("quasarzone").await,
        Ok(SavedLogin::LoggedIn(_))
    ));
    assert_eq!(s.browser.played.lock().unwrap().len(), 1);
    let logins = s
        .browser
        .calls
        .lock()
        .unwrap()
        .iter()
        .filter(|(k, _)| k == "login")
        .count();
    assert_eq!(logins, 2, "재생 한 번과 옛 길 한 번");
    assert_eq!(recipe_of(&s, "quasarzone").unwrap().fail_count, 1);
    let st = s
        .logins
        .status()
        .into_iter()
        .find(|x| x.id == "quasarzone")
        .unwrap();
    assert_eq!(
        st.state,
        SessionState::Ok,
        "내장은 옛 길이 있어 사람 필요로 두지 않는다"
    );
    // 지우면 다음 로그인 때 다시 생긴다.
    assert!(s.logins.delete_recipe("quasarzone").unwrap());
    s.logins.login_saved("quasarzone").await.unwrap();
    assert_eq!(
        recipe_of(&s, "quasarzone").unwrap().source,
        RecipeSource::Builtin
    );
    // 레시피가 없는 계정은 일반 규칙 그대로.
    let s = setup();
    {
        let store = s.store.lock().unwrap();
        seed_saved(&store, SSO, "site-sso", "stu");
    }
    s.secrets
        .0
        .lock()
        .unwrap()
        .insert("site-sso".into(), json!({ "password": PW }).to_string());
    s.logins.login_saved(SSO).await.unwrap();
    assert!(s.browser.played.lock().unwrap().is_empty());
}

fn note_of(r: RecipeReply) -> String {
    match r {
        RecipeReply::Note(n) | RecipeReply::View(_, n) => n,
    }
}

#[tokio::test]
async fn recording_keeps_values_out_of_replies_and_saves_only_the_approved_hash() {
    let mut s = setup();
    with_recipe(&s);
    s.store.lock().unwrap().delete_login_recipe(SSO).unwrap();
    let site = s.logins.site(SSO).unwrap();
    let started = s.logins.recipe_start(&site, Some("chat-1")).await.unwrap();
    assert!(matches!(started, RecipeReply::View(..)));
    // 비밀번호를 넣은 화면의 주소가 카드의 "비밀번호가 들어가는 곳"이 된다.
    let mut sso_page = crate::browser::fake::FakeBrowser::page("로그인", true);
    sso_page.url = format!("https://{SSO}/login");
    s.browser.pages.lock().unwrap().push_back(Ok(sso_page));
    let r = s
        .logins
        .recipe_step(
            &StepArgs {
                kind: "password".into(),
                ..StepArgs::default()
            },
            Some("chat-1"),
        )
        .await
        .unwrap();
    assert!(!note_of(r).contains(PW));
    assert!(s.logins.recipe_typing(), "비밀번호를 넣은 화면");
    // 로그인됨이 지금 화면에서 맞아야 카드를 올린다.
    assert!(
        s.logins
            .recipe_finish(&FinishArgs::default(), None)
            .await
            .is_err()
    );
    s.browser
        .step_ends
        .lock()
        .unwrap()
        .push_back(Ok(crate::browser::recipe::StepEnd::End(
            LoginResult::LoggedIn,
        )));
    s.browser
        .names
        .lock()
        .unwrap()
        .push_back(vec!["SESSION".into()]);
    let done = s
        .logins
        .recipe_finish(&FinishArgs::default(), Some("chat-1"))
        .await
        .unwrap();
    assert!(done.contains("확인 카드"), "{done}");
    assert!(!s.logins.recipe_typing(), "녹화는 끝났다");
    assert!(recipe_of(&s, SSO).is_none(), "승인 전에는 저장하지 않는다");
    let id = s.posts.try_recv().unwrap();
    let card = s.store.lock().unwrap().approval(&id).unwrap().unwrap();
    assert_eq!(card.kind, crate::approvals::KIND_LOGIN_RECIPE);
    let names: Vec<&str> = card.payload["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["kind"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["open", "password", "logged_in"]);
    assert_eq!(
        card.payload["steps"][2]["cookie"], "SESSION",
        "새로 생긴 쿠키 가운데 표지 후보"
    );
    assert_eq!(card.payload["password_host"], SSO);
    // 카드의 단계가 바뀌면 저장하지 않는다.
    let mut tampered = card.payload.clone();
    tampered["steps"][0]["url"] = json!("https://sso.school.ac.kr/other");
    assert!(s.logins.confirm_recipe(&tampered).await.is_err());
    assert!(recipe_of(&s, SSO).is_none());
    let note = s.logins.confirm_recipe(&card.payload).await.unwrap();
    assert!(note.contains("저장"), "{note}");
    let r = recipe_of(&s, SSO).unwrap();
    assert_eq!(Some(r.hash.as_str()), card.payload["hash"].as_str());
    assert_eq!(r.source, RecipeSource::Lucia);
    assert_absent_from_store(&s, PW, true);
    // 15분이 지난 녹화는 이어 하지 않는다.
    s.logins.recipe_start(&site, None).await.unwrap();
    s.logins.expire_recording().await;
    let e = s
        .logins
        .recipe_step(
            &StepArgs {
                kind: "password".into(),
                ..StepArgs::default()
            },
            None,
        )
        .await
        .unwrap_err();
    assert!(e.contains("녹화 중인"), "{e}");
    assert!(!s.logins.recipe_typing());
    assert!(
        s.browser
            .calls
            .lock()
            .unwrap()
            .iter()
            .any(|(k, _)| k == "recipe_abort"),
        "만료된 녹화는 넣은 값을 비운다"
    );
}

#[tokio::test]
async fn values_asked_for_a_recording_are_held_in_memory_and_saved_with_the_recipe() {
    let mut s = setup();
    {
        let store = s.store.lock().unwrap();
        seed_saved(&store, SSO, "site-sso", "stu");
        store
            .set_site_account_username(SSO, None, Utc::now())
            .unwrap();
    }
    let site = s.logins.site(SSO).unwrap();
    let asked = note_of(s.logins.recipe_start(&site, None).await.unwrap());
    assert!(asked.contains("start를 다시"), "{asked}");
    let link = s.notes.0.lock().unwrap().last().unwrap().clone();
    let token = token_from(&link);
    // 받은 값으로 로그인하지 않고 메모리에 둔다.
    let out = s.logins.form_submit(&token, "stu", PW, false).await;
    assert!(matches!(out, FormOutcome::Done { .. }), "{out:?}");
    assert!(
        !s.browser
            .calls
            .lock()
            .unwrap()
            .iter()
            .any(|(k, _)| k == "login"),
        "로그인하지 않았다"
    );
    assert!(
        s.secrets.0.lock().unwrap().is_empty(),
        "아직 저장하지 않았다"
    );
    // 이제 녹화가 된다.
    assert!(matches!(
        s.logins.recipe_start(&site, None).await.unwrap(),
        RecipeReply::View(..)
    ));
    s.logins
        .recipe_step(
            &StepArgs {
                kind: "password".into(),
                ..StepArgs::default()
            },
            None,
        )
        .await
        .unwrap();
    assert!(s.browser.passwords.lock().unwrap().iter().any(|p| p == PW));
    s.browser
        .step_ends
        .lock()
        .unwrap()
        .push_back(Ok(crate::browser::recipe::StepEnd::End(
            LoginResult::LoggedIn,
        )));
    s.logins
        .recipe_finish(
            &FinishArgs {
                url_has: Some("/main".into()),
                ..FinishArgs::default()
            },
            None,
        )
        .await
        .unwrap();
    let id = s.posts.try_recv().unwrap();
    let card = s.store.lock().unwrap().approval(&id).unwrap().unwrap();
    assert_eq!(card.payload["held"], true);
    // 승인: 레시피와 받은 값을 저장하고 로그인됨으로 적는다.
    s.logins.confirm_recipe(&card.payload).await.unwrap();
    let saved = s.secrets.0.lock().unwrap()["site-sso"].clone();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&saved).unwrap()["password"],
        PW
    );
    let st = s.logins.status().into_iter().find(|x| x.id == SSO).unwrap();
    assert_eq!(
        (st.state, st.username.as_deref()),
        (SessionState::Ok, Some("stu"))
    );
    assert_absent_from_store(&s, PW, true);
    // 거절·만료면 받아 둔 값을 버린다.
    let s = setup();
    {
        let store = s.store.lock().unwrap();
        seed_saved(&store, SSO, "site-sso", "stu");
        store
            .set_site_account_username(SSO, None, Utc::now())
            .unwrap();
    }
    let site = s.logins.site(SSO).unwrap();
    s.logins.recipe_start(&site, None).await.unwrap();
    let token = token_from(&s.notes.0.lock().unwrap().last().unwrap().clone());
    s.logins.form_submit(&token, "stu", PW, true).await;
    s.logins.recipe_closed(SSO);
    let again = note_of(s.logins.recipe_start(&site, None).await.unwrap());
    assert!(
        again.contains("start를 다시"),
        "버렸으니 다시 청한다: {again}"
    );
}

#[test]
fn the_tool_is_human_only_and_blocked_in_scripts() {
    let spec = crate::tools::spec("login_recipe").unwrap();
    let login = crate::tools::spec("browser_login").unwrap();
    assert!(spec.human_only);
    assert_eq!(spec.grade, login.grade);
    assert!(crate::script::never_from_script("login_recipe"));
}
