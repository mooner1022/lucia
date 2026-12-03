//! 기다리는 로그인 점검(결정 0080 C4, `LUCIA_BROWSER_CHECK_ONLY=wait`로 이것만): 시험 서버의 /login28은 비밀번호 뒤
//! "앱에서 승인해 주세요" 화면을 보이고 12초 뒤 저절로 승인한다(`never=1`이면 오지 않는다, `qr=1`이면 QR 그림).
//! 실제 브라우저가 그 화면을 `NeedsApproval`로 알아보는지, 실제 로그인 관리자가 따로 기다려 승인이 오면 로그인됨으로
//! 적는지, 오지 않으면 "사람 필요"인지, 밤에는 기다리지도 알리지도 않는지, 녹화에 승인 기다리기 단계가 적히는지 본다.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::super::logins::{LoginsConfig, Notifier, SavedLogin, SiteLogins};
use super::super::recipe::Step;
use super::super::recorder::{FinishArgs, Recorder, StepArgs, Stepped};
use super::super::{BoxFut, Browser, LoginResult, PageView, Pointer, SiteProfile};
use super::{
    CheckSecrets, FIXTURE, FIXTURE_PASSWORD, FIXTURE_USER, SbxBrowser, activity_of, check,
    fixture_generic_at,
};

/// 보낸 알림을 모아 둔다(밖으로 보내지 않는다).
#[derive(Default)]
struct Notes(Mutex<Vec<String>>);

impl Notifier for Notes {
    fn notify(&self, text: String) -> BoxFut<'_, bool> {
        self.0.lock().unwrap().push(text);
        Box::pin(async { true })
    }
}

impl Notes {
    fn all(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }
}

type Store = Arc<std::sync::Mutex<lucia_store::Store>>;

/// 실제 로그인 관리자(메모리 저장소)에 시험 계정의 로그인을 저장한다. 기다림은 `wait`초, 3초마다 본다.
async fn logins_for(
    browser: &Arc<SbxBrowser>,
    site: &SiteProfile,
    wait: u64,
) -> anyhow::Result<(Arc<SiteLogins>, Arc<Notes>, Store)> {
    let store = Arc::new(std::sync::Mutex::new(lucia_store::Store::open_in_memory()?));
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let shared: Arc<dyn Browser> = browser.clone();
    let notes = Arc::new(Notes::default());
    let logins = Arc::new(SiteLogins::new(
        shared,
        Arc::new(CheckSecrets::default()),
        store.clone(),
        notes.clone(),
        Some(tx),
        vec![site.clone()],
        LoginsConfig {
            form_base: "http://127.0.0.1:8780/".into(),
            input_ttl: chrono::Duration::minutes(10),
            approval_ttl: chrono::Duration::minutes(30),
        },
    ));
    logins.bind();
    logins.set_approval_timing(wait, 3);
    logins
        .save_for_check(site, FIXTURE_USER, FIXTURE_PASSWORD)
        .await?;
    // "로그인됨" 표지는 계정 줄이 정한다(프로필의 것은 덮인다). 시험 서버의 로그인 쿠키 이름은 표지 후보의
    // 낱말(sess, auth …)에 들지 않으므로 표지가 정해진 계정으로 본다.
    store.lock().expect("store lock").set_site_account_marker(
        &site.id,
        Some("lucia_fixture"),
        chrono::Utc::now(),
    )?;
    Ok((logins, notes, store))
}

fn site_at(path: &str) -> SiteProfile {
    let mut site = fixture_generic_at(path);
    site.id = "wait-fixture".into();
    site.name = "시험 승인".into();
    site
}

async fn reset(browser: &SbxBrowser) {
    let _ = browser.open(&format!("{FIXTURE}/logout"), None).await;
    let _ = browser.open(&format!("{FIXTURE}/via-reset"), None).await;
}

/// 기다림이 끝날 때까지(최대 `secs`초).
async fn until_done(logins: &SiteLogins, secs: u64) -> u64 {
    let started = Instant::now();
    while logins.approval_waiting() && started.elapsed() < Duration::from_secs(secs) {
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    started.elapsed().as_secs()
}

fn account_state(store: &Store, id: &str) -> (String, String) {
    store
        .lock()
        .unwrap()
        .site_account(id)
        .ok()
        .flatten()
        .map(|a| (format!("{:?}", a.state), a.state_note))
        .unwrap_or_default()
}

fn pick(view: &PageView, kinds: &[&str], needle: &str) -> anyhow::Result<Option<Pointer>> {
    let fits = |k: &str| kinds.is_empty() || kinds.contains(&k);
    view.elements
        .iter()
        .filter(|e| fits(&e.kind))
        .find(|e| e.label.contains(needle))
        .map(|e| Some(Pointer::Ref(e.r.clone())))
        .ok_or_else(|| anyhow::anyhow!("요소 {needle:?} 없음"))
}

pub(super) async fn section(browser: &Arc<SbxBrowser>) -> anyhow::Result<()> {
    // ----- 알아보기: 실제 브라우저의 로그인 -----
    reset(browser).await;
    let r = browser
        .login(&site_at("/login28"), FIXTURE_USER, FIXTURE_PASSWORD)
        .await?;
    check(
        matches!(&r, LoginResult::NeedsApproval { qr: false, .. }),
        "기다리는 로그인: 비밀번호 뒤 앱 승인 화면을 알아봄",
        format!("{r:?}"),
    )?;
    reset(browser).await;
    let r = browser
        .login(&site_at("/login28?qr=1"), FIXTURE_USER, FIXTURE_PASSWORD)
        .await?;
    check(
        matches!(&r, LoginResult::NeedsApproval { qr: true, .. }),
        "기다리는 로그인: QR 그림이 있으면 QR로 알아봄",
        format!("{r:?}"),
    )?;
    // 캡차 화면(/login13)은 승인 대기가 아니다(사람 필요).
    reset(browser).await;
    let mut captcha = fixture_generic_at("/login13");
    captcha.login.remember = None;
    let r = browser
        .login(&captcha, FIXTURE_USER, FIXTURE_PASSWORD)
        .await?;
    check(
        !matches!(&r, LoginResult::NeedsApproval { .. }),
        "기다리는 로그인: 캡차 화면은 승인 대기로 보지 않음",
        format!("{r:?}"),
    )?;

    // ----- 사람이 승인한 다시 로그인: 따로 기다리고 바로 답한다. 승인이 오면 로그인됨 -----
    reset(browser).await;
    let site = site_at("/login28");
    let (logins, notes, store) = logins_for(browser, &site, 40).await?;
    let started = Instant::now();
    let r = logins.login_saved(&site.id).await;
    let answered = started.elapsed().as_secs();
    let waiting = logins.approval_waiting();
    let busy = logins.login_saved(&site.id).await;
    check(
        matches!(&r, Ok(SavedLogin::Waiting(_)))
            && waiting
            && matches!(&busy, Ok(SavedLogin::Waiting(n)) if n.contains("이미"))
            && notes.all().iter().any(|n| n.contains("휴대폰에서 승인")),
        "기다리는 로그인: 사람이 있으면 따로 기다리고 바로 답함(한 번에 하나)",
        format!("{r:?} · {answered}초 · 다시 부름 {busy:?}"),
    )?;
    let took = until_done(&logins, 60).await;
    let home = browser.open(&format!("{FIXTURE}/"), None).await?;
    let (state, note) = account_state(&store, &site.id);
    check(
        state == "Ok"
            && home.text.contains("로그인됨")
            && notes
                .all()
                .last()
                .is_some_and(|n| n.contains("로그인됐습니다")),
        "기다리는 로그인: 승인이 오면 로그인됨으로 적고 알림",
        format!(
            "{took}초 · {state} {note:?} · 알림 {:?} · 활동 {}",
            notes.all(),
            activity_of(&store)
        ),
    )?;

    // ----- 승인이 오지 않음: 시간이 지나면 사람 필요와 넘겨받기 안내 -----
    reset(browser).await;
    let site = site_at("/login28?never=1");
    let (logins, notes, store) = logins_for(browser, &site, 9).await?;
    let r = logins.login_saved(&site.id).await;
    let took = until_done(&logins, 40).await;
    // 기다림을 내려놓은 뒤에 상태를 적고 안내를 보낸다: 그 안내가 나갈 때까지 잠깐 더 본다.
    for _ in 0..20 {
        if notes
            .all()
            .last()
            .is_some_and(|n| n.contains("/browser/handover"))
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
    let (state, note) = account_state(&store, &site.id);
    check(
        matches!(&r, Ok(SavedLogin::Waiting(_)))
            && state == "NeedsHuman"
            && notes
                .all()
                .last()
                .is_some_and(|n| n.contains("/browser/handover")),
        "기다리는 로그인: 시간 안에 승인이 없으면 사람 필요와 넘겨받기 안내",
        format!("{r:?} · {took}초 · {state} {note:?}"),
    )?;

    // ----- 밤 점검: 기다리지도 알리지도 않는다 -----
    reset(browser).await;
    let (logins, notes, store) = logins_for(browser, &site, 9).await?;
    let r = super::super::session_check::quietly(logins.login_saved(&site.id)).await;
    let (state, note) = account_state(&store, &site.id);
    check(
        r.is_err() && !logins.approval_waiting() && notes.all().is_empty() && state == "NeedsHuman",
        "기다리는 로그인: 밤에는 기다리지도 알리지도 않고 사람 필요",
        format!("{r:?} · {state} {note:?}"),
    )?;

    // ----- 녹화: 승인 화면이 나오면 승인 기다리기 단계를 적는다. 재생도 승인 대기로 멈춘다 -----
    // (마치기는 로그인됨을 보므로 저절로 오는 승인을 기다린 뒤 부른다.)
    reset(browser).await;
    let site = site_at("/login28");
    let (mut rec, first) = Recorder::start(browser.as_ref(), &site, FIXTURE_USER, FIXTURE_PASSWORD)
        .await
        .map_err(|e| anyhow::anyhow!("녹화 시작: {e}"))?;
    let Stepped::View(mut v) = first else {
        anyhow::bail!("녹화 시작: 화면이 아니다");
    };
    let mut last = None;
    for (kind, kinds, needle) in [
        ("username", &[][..], "아이디"),
        ("password", &["password"][..], "비밀번호"),
        ("choose", &["checkbox"][..], "로그인 상태 유지"),
        ("click", &["button", "submit"][..], "로그인"),
    ] {
        let args = StepArgs {
            kind: kind.into(),
            pointer: pick(&v, kinds, needle)?,
            ..StepArgs::default()
        };
        match rec
            .step(
                browser.as_ref(),
                &site,
                &args,
                FIXTURE_USER,
                FIXTURE_PASSWORD,
            )
            .await
            .map_err(|e| anyhow::anyhow!("{kind}: {e}"))?
        {
            Stepped::View(next) => v = next,
            other => {
                last = Some(other);
                break;
            }
        }
    }
    check(
        matches!(&last, Some(Stepped::Approval(..))),
        "기다리는 로그인: 녹화 중 승인 화면이 나오면 승인 기다리기 단계를 적음",
        format!("{last:?}"),
    )?;
    tokio::time::sleep(Duration::from_secs(16)).await;
    let steps = rec
        .finish(
            browser.as_ref(),
            &site,
            &FinishArgs {
                cookie: Some("lucia_fixture".into()),
                ..FinishArgs::default()
            },
            FIXTURE_PASSWORD,
        )
        .await
        .map_err(|e| anyhow::anyhow!("마치기: {e}"))?;
    reset(browser).await;
    let r = browser
        .play_recipe(&site, &steps, FIXTURE_USER, FIXTURE_PASSWORD)
        .await?;
    check(
        steps.iter().any(|s| matches!(s, Step::Approval { .. }))
            && matches!(&r, LoginResult::NeedsApproval { .. }),
        "기다리는 로그인: 승인 단계가 든 레시피의 재생은 승인 대기로 멈춤",
        format!(
            "{} · {r:?}",
            super::super::recipe::describe(&steps).join(" / ")
        ),
    )?;
    reset(browser).await;
    Ok(())
}
