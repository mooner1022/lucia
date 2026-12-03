//! 다른 계정으로 로그인 점검(결정 0080 C4, `LUCIA_BROWSER_CHECK_ONLY=via`로 이것만): 시험 서버의 서비스(127.0.0.1의
//! /svc-login)는 "회사로 로그인" 단추로 그 회사(localhost, 다른 사이트)의 /oauth로 간다. 그 회사 세션이 없으면 그 회사
//! 로그인(/company-login), 처음이면 동의 화면, 동의 뒤 서비스로 돌아와 `svc_session` 쿠키가 생긴다.
//! 실제 로그인 관리자로: 그 회사 계정에 로그인을 저장하고 로그인 → 서비스 계정을 그 회사 계정으로 정하고 녹화(비밀
//! 단계 거절, 동의 화면의 누르기는 카드 없이는 일어나지 않음, 카드 승인으로 누르고 optional로 적음) → 확인 카드로
//! 저장 → 서비스만 로그아웃하고 재생(동의는 건너뜀) → 그 회사도 로그아웃하고 재생(그 회사부터 다시 로그인)을 본다.

use std::sync::Arc;

use super::super::logins::recipes::RecipeReply;
use super::super::logins::{LoginsConfig, SavedLogin, SiteLogins};
use super::super::recipe::Step;
use super::super::recorder::{FinishArgs, StepArgs};
use super::super::{Browser, PageView, Pointer, SiteProfile};
use super::{
    CheckNotes, CheckSecrets, FIXTURE, FIXTURE_PASSWORD, FIXTURE_USER, SbxBrowser, activity_of,
    check, fixture_generic_at,
};

const COMPANY_ORIGIN: &str = "http://localhost:8000";

fn company() -> SiteProfile {
    let mut s = fixture_generic_at("/company-login");
    s.id = "localhost".into();
    s.name = "시험 회사".into();
    s.origin = COMPANY_ORIGIN.into();
    s.hosts = vec!["localhost".into()];
    s.login.url = format!("{COMPANY_ORIGIN}/company-login");
    s.login.remember = None;
    s.login.marker_cookie = Some("lucia_company".into());
    s
}

fn service() -> SiteProfile {
    let mut s = fixture_generic_at("/svc-login");
    s.id = "svc-fixture".into();
    s.name = "시험 쇼핑".into();
    s.hosts = vec!["127.0.0.1".into(), "localhost".into()];
    s.login.marker_cookie = Some("svc_session".into());
    s
}

fn pick(view: &PageView, needle: &str) -> anyhow::Result<Option<Pointer>> {
    view.elements
        .iter()
        .find(|e| e.label.contains(needle))
        .map(|e| Some(Pointer::Ref(e.r.clone())))
        .ok_or_else(|| {
            anyhow::anyhow!(
                "요소 {needle:?} 없음: {} {:?}",
                view.url,
                view.elements.iter().map(|e| &e.label).collect::<Vec<_>>()
            )
        })
}

fn click(pointer: Option<Pointer>) -> StepArgs {
    StepArgs {
        kind: "click".into(),
        pointer,
        ..StepArgs::default()
    }
}

async fn forget_cookie(browser: &SbxBrowser, name: &str, domain: &str) {
    let _ = browser
        .check_call(
            "Network.deleteCookies",
            serde_json::json!({"name": name, "domain": domain}),
        )
        .await;
}

fn view_of(what: &str, r: Result<RecipeReply, String>) -> anyhow::Result<PageView> {
    match r {
        Ok(RecipeReply::View(v, _)) => Ok(*v),
        other => anyhow::bail!("{what}: 화면 대신 {other:?}"),
    }
}

pub(super) async fn section(browser: &Arc<SbxBrowser>) -> anyhow::Result<()> {
    let _ = browser.open(&format!("{FIXTURE}/via-reset"), None).await;
    forget_cookie(browser, "svc_session", "127.0.0.1").await;
    forget_cookie(browser, "lucia_company", "localhost").await;
    let (company, service) = (company(), service());
    let store = Arc::new(std::sync::Mutex::new(lucia_store::Store::open_in_memory()?));
    let (tx, mut posts) = tokio::sync::mpsc::unbounded_channel();
    let shared: Arc<dyn Browser> = browser.clone();
    let logins = Arc::new(SiteLogins::new(
        shared,
        Arc::new(CheckSecrets::default()),
        store.clone(),
        Arc::new(CheckNotes),
        Some(tx),
        vec![company.clone(), service.clone()],
        LoginsConfig {
            form_base: "http://127.0.0.1:8780/".into(),
            input_ttl: chrono::Duration::minutes(10),
            approval_ttl: chrono::Duration::minutes(30),
        },
    ));
    logins.bind();
    logins
        .save_for_check(&company, FIXTURE_USER, FIXTURE_PASSWORD)
        .await?;
    // "로그인됨" 표지는 계정 줄이 정한다(프로필의 것은 덮인다): 그 회사 세션이 살아 있는지를 이 쿠키로 본다.
    store.lock().expect("store lock").set_site_account_marker(
        &company.id,
        Some("lucia_company"),
        chrono::Utc::now(),
    )?;

    // ----- 정하기: 자기 자신·사슬은 거절, 레시피가 없으면 로그인 요청은 레시피가 필요하다고 답한다 -----
    logins
        .set_via(&service.id, Some(&company.id))
        .map_err(|e| anyhow::anyhow!(e))?;
    let chain = logins.set_via(&company.id, Some(&service.id));
    let asked = logins.request_with(&service.id, "점검", None, None).await;
    check(
        chain.is_err()
            && asked
                .as_ref()
                .is_err_and(|e| e.contains("레시피가 필요하다")),
        "다른 계정으로 로그인: 사슬 거절, 레시피 없으면 입력을 청하지 않음",
        format!("{chain:?} · {asked:?}"),
    )?;

    // ----- 그 회사 계정에 로그인(저장된 로그인) -----
    let r = logins.login_saved(&company.id).await;
    check(
        matches!(&r, Ok(SavedLogin::LoggedIn(_))),
        "다른 계정으로 로그인: 그 회사 계정 로그인",
        format!("{r:?}"),
    )?;

    // ----- 녹화 -----
    let v = view_of("녹화 시작", logins.recipe_start(&service, None).await)?;
    let pw = StepArgs {
        kind: "password".into(),
        ..StepArgs::default()
    };
    let refused = logins.recipe_step(&pw, None).await;
    let v = view_of(
        "회사로 로그인",
        logins
            .recipe_step(&click(pick(&v, "회사로 로그인")?), None)
            .await,
    )?;
    let no_card = posts.try_recv().is_err();
    check(
        refused.is_err() && no_card && v.url.contains("localhost:8000/oauth"),
        "다른 계정으로 로그인: 녹화(비밀 단계 거절, 서비스의 단추는 카드 없이 누름)",
        format!("{refused:?} · {}", v.url),
    )?;
    let gate = logins
        .recipe_step(&click(pick(&v, "동의하고 계속하기")?), None)
        .await;
    let card = posts.try_recv().ok();
    let still = browser.view().await?;
    check(
        matches!(&gate, Ok(RecipeReply::Note(n)) if n.contains("누르지 않았다"))
            && card.is_some()
            && still.url.contains("/oauth"),
        "다른 계정으로 로그인: 동의 화면의 누르기는 카드 없이는 일어나지 않음",
        format!("{gate:?} · {}", still.url),
    )?;
    let card = card.unwrap_or_default();
    let approval = store
        .lock()
        .unwrap()
        .approval(&card)?
        .ok_or_else(|| anyhow::anyhow!("동의 카드가 저장소에 없다"))?;
    check(
        approval.kind == crate::approvals::KIND_LOGIN_CONSENT
            && approval.payload["host"] == "localhost"
            && approval.payload["excerpt"]
                .as_str()
                .is_some_and(|t| t.contains("닉네임")),
        "다른 계정으로 로그인: 동의 카드(호스트·요소·화면 글 발췌)",
        format!(
            "{} · {} · {}",
            approval.payload["host"], approval.payload["label"], approval.payload["excerpt"]
        ),
    )?;
    let done = logins.confirm_consent(&approval.payload).await;
    let after = browser.view().await?;
    check(
        done.is_ok() && after.url.contains("/svc-home"),
        "다른 계정으로 로그인: 카드 승인으로 누르고 처음에만 나오는 단계로 적음",
        format!("{done:?} · {}", after.url),
    )?;
    let note = logins
        .recipe_finish(
            &FinishArgs {
                cookie: Some("svc_session".into()),
                ..FinishArgs::default()
            },
            None,
        )
        .await
        .map_err(|e| anyhow::anyhow!("마치기: {e}"))?;
    let card = posts
        .try_recv()
        .map_err(|_| anyhow::anyhow!("레시피 확인 카드가 없다: {note}"))?;
    let payload = store
        .lock()
        .unwrap()
        .approval(&card)?
        .ok_or_else(|| anyhow::anyhow!("레시피 카드가 저장소에 없다"))?
        .payload;
    let steps: Vec<Step> = serde_json::from_value(payload["steps"].clone())?;
    let saved = logins.confirm_recipe(&payload).await;
    check(
        saved.is_ok()
            && steps
                .iter()
                .any(|s| matches!(s, Step::Click { optional: true, .. }))
            && !steps
                .iter()
                .any(|s| matches!(s, Step::Username { .. } | Step::Password { .. }))
            && !serde_json::to_string(&payload)?.contains(FIXTURE_PASSWORD),
        "다른 계정으로 로그인: 레시피(비밀 단계 없음, 동의는 optional) 저장",
        format!(
            "{saved:?} · {}",
            super::super::recipe::describe(&steps).join(" / ")
        ),
    )?;

    // ----- 재생: 서비스만 로그아웃(그 회사 세션은 산다). 동의는 이미 했으니 건너뛴다 -----
    forget_cookie(browser, "svc_session", "127.0.0.1").await;
    let started = std::time::Instant::now();
    let r = logins.login_saved(&service.id).await;
    let home = browser.open(&format!("{FIXTURE}/svc-home"), None).await?;
    check(
        matches!(&r, Ok(SavedLogin::LoggedIn(_))) && home.text.contains("쇼핑 로그인됨"),
        "다른 계정으로 로그인: 재생(그 회사 세션으로 비밀 없이, 동의 단계는 건너뜀)",
        format!("{r:?} · {}초", started.elapsed().as_secs()),
    )?;

    // ----- 그 회사 세션도 풀림: 그 회사 계정부터 한 번 다시 로그인하고 재생 -----
    forget_cookie(browser, "svc_session", "127.0.0.1").await;
    forget_cookie(browser, "lucia_company", "localhost").await;
    let r = logins.login_saved(&service.id).await;
    let home = browser.open(&format!("{FIXTURE}/svc-home"), None).await?;
    let company_home = browser
        .open(&format!("{COMPANY_ORIGIN}/company-home"), None)
        .await?;
    let acts = activity_of(&store);
    check(
        matches!(&r, Ok(SavedLogin::LoggedIn(_)))
            && home.text.contains("쇼핑 로그인됨")
            && company_home.text.contains("회사 로그인됨")
            && !acts.contains(FIXTURE_PASSWORD),
        "다른 계정으로 로그인: 그 회사 세션이 풀렸으면 그 계정부터 다시 로그인",
        format!("{r:?} · 활동 {acts}"),
    )?;

    // ----- 그 회사 계정을 잊으면 서비스 계정의 수단이 비고 사람 필요 -----
    logins
        .forget(&company.id)
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    let st = store.lock().unwrap().site_account(&service.id)?;
    check(
        logins.via_of(&service.id).is_none()
            && st.is_some_and(|a| a.state == lucia_store::SessionState::NeedsHuman),
        "다른 계정으로 로그인: 그 회사 계정을 잊으면 수단이 비고 사람 필요",
        String::new(),
    )?;
    let _ = browser.open(&format!("{FIXTURE}/via-reset"), None).await;
    forget_cookie(browser, "svc_session", "127.0.0.1").await;
    forget_cookie(browser, "lucia_company", "localhost").await;
    Ok(())
}
