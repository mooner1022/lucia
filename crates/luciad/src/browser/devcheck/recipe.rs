//! 로그인 레시피 점검(결정 0080 C2, `LUCIA_BROWSER_CHECK_ONLY=recipe`로 이것만): 모델 없이 녹화 API([`Recorder`])를
//! 직접 불러 화면의 요소 참조(프레임 안은 좌표)로 레시피를 만들고, 로그아웃한 뒤 재생해 로그인되는지 본다.
//! 고르는 대화상자 뒤의 폼(/login25), 같은 사이트의 프레임(/login16), 로그인 영역 안의 다른 호스트 프레임(/login17),
//! 새 창의 폼(/login18 → /login19). 요소를 없앤 변형(/login26)에서는 `RecipeFailed`, 영역에서 호스트를 빼면
//! `Elsewhere`로 멈추는지, 돌려받은 화면·단계·글·실패 글에 비밀번호가 없는지 본다.

use super::super::recipe::{self, Step};
use super::super::recorder::{FinishArgs, Recorder, StepArgs, Stepped};
use super::super::{Browser, LoginResult, PageView, Point, Pointer, SiteProfile};
use super::{
    FIXTURE, FIXTURE_PASSWORD, FIXTURE_USER, SbxBrowser, check, fixture_generic_at,
    fixture_realm_at,
};

/// 돌려받은 화면 어디에도 비밀번호가 없다.
fn clean(view: &PageView) -> bool {
    !format!("{view:?}").contains(FIXTURE_PASSWORD)
}

/// 이름에 `needle`이 든 요소(같은 이름이 먼저). `kinds`가 비면 종류를 보지 않는다.
fn pick(view: &PageView, kinds: &[&str], needle: &str) -> anyhow::Result<Option<Pointer>> {
    let fits = |k: &str| kinds.is_empty() || kinds.contains(&k);
    let all = || view.elements.iter().filter(|e| fits(&e.kind));
    all()
        .find(|e| e.label.trim() == needle)
        .or_else(|| all().find(|e| e.label.contains(needle)))
        .map(|e| Some(Pointer::Ref(e.r.clone())))
        .ok_or_else(|| {
            anyhow::anyhow!(
                "요소 {needle:?} 없음: {:?}",
                view.elements
                    .iter()
                    .map(|e| (&e.kind, &e.label))
                    .collect::<Vec<_>>()
            )
        })
}

/// 주소에 `frame`이 든 프레임 안의 요소 좌표(결정 0023: 프레임 안은 좌표로 짚는다).
fn pick_in(
    view: &PageView,
    frame: &str,
    kinds: &[&str],
    needle: &str,
) -> anyhow::Result<Option<Pointer>> {
    let fits = |k: &str| kinds.is_empty() || kinds.contains(&k);
    let all = || {
        view.frames
            .iter()
            .filter(|f| f.url.contains(frame))
            .flat_map(|f| f.elements.iter())
            .filter(|(_, e)| fits(&e.kind))
    };
    all()
        .find(|(_, e)| e.label.trim() == needle)
        .or_else(|| all().find(|(_, e)| e.label.contains(needle)))
        .map(|(p, _)| Some(Pointer::At(Point { x: p.x, y: p.y })))
        .ok_or_else(|| {
            anyhow::anyhow!(
                "프레임({frame}) 요소 {needle:?} 없음: {:?}",
                view.frames
                    .iter()
                    .map(|f| (
                        &f.url,
                        f.elements.iter().map(|(_, e)| &e.label).collect::<Vec<_>>()
                    ))
                    .collect::<Vec<_>>()
            )
        })
}

fn view_of(what: &str, s: Stepped) -> anyhow::Result<PageView> {
    match s {
        Stepped::View(v) => {
            anyhow::ensure!(clean(&v), "{what} 뒤 돌려받은 화면에 비밀번호가 보인다");
            Ok(v)
        }
        other => anyhow::bail!("{what}: 화면 대신 {other:?}"),
    }
}

async fn start(browser: &SbxBrowser, site: &SiteProfile) -> anyhow::Result<(Recorder, PageView)> {
    let (rec, first) = Recorder::start(browser, site, FIXTURE_USER, FIXTURE_PASSWORD)
        .await
        .map_err(|e| anyhow::anyhow!("녹화 시작: {e}"))?;
    Ok((rec, view_of("녹화 시작", first)?))
}

async fn step(
    browser: &SbxBrowser,
    site: &SiteProfile,
    rec: &mut Recorder,
    kind: &str,
    pointer: Option<Pointer>,
    option: Option<&str>,
) -> anyhow::Result<PageView> {
    let args = StepArgs {
        kind: kind.into(),
        pointer,
        option: option.map(str::to_owned),
        ..StepArgs::default()
    };
    let s = rec
        .step(browser, site, &args, FIXTURE_USER, FIXTURE_PASSWORD)
        .await
        .map_err(|e| anyhow::anyhow!("{kind}: {e}"))?;
    view_of(kind, s)
}

async fn finish(
    browser: &SbxBrowser,
    site: &SiteProfile,
    rec: &mut Recorder,
    args: FinishArgs,
    what: &str,
) -> anyhow::Result<Vec<Step>> {
    let steps = rec
        .finish(browser, site, &args, FIXTURE_PASSWORD)
        .await
        .map_err(|e| anyhow::anyhow!("{what}: 마치기: {e}"))?;
    let lines = recipe::describe(&steps);
    check(
        !lines.join("\n").contains(FIXTURE_PASSWORD)
            && !recipe::to_json(&steps).contains(FIXTURE_PASSWORD)
            && !recipe::to_json(&steps).contains(FIXTURE_USER),
        &format!("{what}: 녹화(단계·글에 아이디·비밀번호 없음)"),
        lines.join(" / "),
    )?;
    Ok(steps)
}

pub(super) async fn recipe_section(browser: &SbxBrowser) -> anyhow::Result<()> {
    let logout = async || {
        let _ = browser.open(&format!("{FIXTURE}/logout"), None).await;
    };
    let clear_other = async || {
        let _ = browser
            .check_call(
                "Network.deleteCookies",
                serde_json::json!({"name": "lucia_fixture", "domain": "localhost"}),
            )
            .await;
    };
    let home_logged = async || {
        browser
            .open(&format!("{FIXTURE}/"), None)
            .await
            .is_ok_and(|h| h.text.contains("로그인됨"))
    };
    let buttons: &[&str] = &["button", "submit"];

    // ----- 고르는 대화상자 뒤의 폼(/login25): 요소 참조로 짚는다 -----
    logout().await;
    let chooser = fixture_generic_at("/login25");
    let (mut rec, v) = start(browser, &chooser).await?;
    check(
        !v.elements.iter().any(|e| e.kind == "password"),
        "고르는 대화상자: 고르기 전에는 로그인 폼이 없다",
        v.elements
            .iter()
            .map(|e| format!("{}:{}", e.kind, e.label))
            .collect::<Vec<_>>()
            .join(", "),
    )?;
    let v = step(
        browser,
        &chooser,
        &mut rec,
        "choose",
        pick(&v, &["select"], "학교")?,
        Some("시험 학교"),
    )
    .await?;
    let v = step(
        browser,
        &chooser,
        &mut rec,
        "click",
        pick(&v, buttons, "다음")?,
        None,
    )
    .await?;
    let v = step(
        browser,
        &chooser,
        &mut rec,
        "username",
        pick(&v, &[], "아이디")?,
        None,
    )
    .await?;
    let v = step(
        browser,
        &chooser,
        &mut rec,
        "password",
        pick(&v, &["password"], "비밀번호")?,
        None,
    )
    .await?;
    check(
        rec.typed() && rec.password_host() == Some("127.0.0.1"),
        "녹화: 비밀번호를 넣은 곳",
        format!("{:?}", rec.password_host()),
    )?;
    let v = step(
        browser,
        &chooser,
        &mut rec,
        "choose",
        pick(&v, &["checkbox"], "로그인 상태 유지")?,
        None,
    )
    .await?;
    step(
        browser,
        &chooser,
        &mut rec,
        "click",
        pick(&v, buttons, "로그인")?,
        None,
    )
    .await?;
    let steps = finish(
        browser,
        &chooser,
        &mut rec,
        FinishArgs {
            cookie: Some("lucia_fixture".into()),
            ..FinishArgs::default()
        },
        "고르는 대화상자",
    )
    .await?;
    logout().await;
    let r = browser
        .play_recipe(&chooser, &steps, FIXTURE_USER, FIXTURE_PASSWORD)
        .await?;
    check(
        r == LoginResult::LoggedIn && home_logged().await,
        "고르는 대화상자: 로그아웃 뒤 재생으로 로그인",
        format!("{r:?}"),
    )?;
    // 같은 레시피를 [다음] 단추를 없앤 변형에 돌리면 그 단계에서 깨진다(비밀번호를 넣기 전).
    logout().await;
    let broken_site = fixture_generic_at("/login26");
    let mut broken = steps.clone();
    broken[0] = Step::Open {
        url: format!("{FIXTURE}/login26"),
    };
    let r = browser
        .play_recipe(&broken_site, &broken, FIXTURE_USER, FIXTURE_PASSWORD)
        .await?;
    check(
        matches!(&r, LoginResult::RecipeFailed { step, why } if *step == 3 && !why.contains(FIXTURE_PASSWORD)),
        "요소를 없앤 변형: 그 단계에서 RecipeFailed(비밀번호 없음)",
        format!("{r:?}"),
    )?;
    check(
        !home_logged().await,
        "요소를 없앤 변형: 로그인되지 않았다",
        String::new(),
    )?;

    // ----- 같은 사이트의 프레임 안의 폼(/login16): 좌표로 짚는다 -----
    logout().await;
    let framed = fixture_generic_at("/login16");
    let (mut rec, v) = start(browser, &framed).await?;
    let f = "127.0.0.1:8000/login2";
    let v = step(
        browser,
        &framed,
        &mut rec,
        "username",
        pick_in(&v, f, &[], "아이디")?,
        None,
    )
    .await?;
    let v = step(
        browser,
        &framed,
        &mut rec,
        "password",
        pick_in(&v, f, &["password"], "비밀번호")?,
        None,
    )
    .await?;
    let v = step(
        browser,
        &framed,
        &mut rec,
        "choose",
        pick_in(&v, f, &["checkbox"], "로그인 상태 유지")?,
        None,
    )
    .await?;
    step(
        browser,
        &framed,
        &mut rec,
        "click",
        pick_in(&v, f, buttons, "로그인")?,
        None,
    )
    .await?;
    let steps16 = finish(
        browser,
        &framed,
        &mut rec,
        FinishArgs::default(),
        "프레임 안의 폼",
    )
    .await?;
    check(
        steps16
            .iter()
            .any(|s| matches!(s, Step::Frame { frame: Some(_) })),
        "프레임 안의 폼: 프레임으로 들어가는 단계를 스스로 적음",
        recipe::describe(&steps16).join(" / "),
    )?;
    logout().await;
    let r = browser
        .play_recipe(&framed, &steps16, FIXTURE_USER, FIXTURE_PASSWORD)
        .await?;
    check(
        r == LoginResult::LoggedIn && home_logged().await,
        "프레임 안의 폼: 재생으로 로그인",
        format!("{r:?}"),
    )?;

    // ----- 로그인 영역 안의 다른 호스트 프레임(/login17), 영역에서 빼면 Elsewhere -----
    logout().await;
    clear_other().await;
    let realm = fixture_realm_at("/login17", &["localhost"], None);
    let (mut rec, v) = start(browser, &realm).await?;
    let f = "localhost:8000/login2";
    let v = step(
        browser,
        &realm,
        &mut rec,
        "username",
        pick_in(&v, f, &[], "아이디")?,
        None,
    )
    .await?;
    let v = step(
        browser,
        &realm,
        &mut rec,
        "password",
        pick_in(&v, f, &["password"], "비밀번호")?,
        None,
    )
    .await?;
    check(
        rec.password_host() == Some("localhost"),
        "다른 호스트의 프레임: 비밀번호를 넣은 곳은 그 프레임의 호스트",
        format!("{:?}", rec.password_host()),
    )?;
    let v = step(
        browser,
        &realm,
        &mut rec,
        "choose",
        pick_in(&v, f, &["checkbox"], "로그인 상태 유지")?,
        None,
    )
    .await?;
    step(
        browser,
        &realm,
        &mut rec,
        "click",
        pick_in(&v, f, buttons, "로그인")?,
        None,
    )
    .await?;
    let steps17 = finish(
        browser,
        &realm,
        &mut rec,
        FinishArgs::default(),
        "다른 호스트의 프레임",
    )
    .await?;
    logout().await;
    clear_other().await;
    let r = browser
        .play_recipe(&realm, &steps17, FIXTURE_USER, FIXTURE_PASSWORD)
        .await?;
    check(
        r == LoginResult::LoggedIn,
        "다른 호스트의 프레임: 재생으로 로그인",
        format!("{r:?}"),
    )?;
    logout().await;
    clear_other().await;
    let narrowed = fixture_generic_at("/login17");
    let r = browser
        .play_recipe(&narrowed, &steps17, FIXTURE_USER, FIXTURE_PASSWORD)
        .await?;
    check(
        matches!(&r, LoginResult::Elsewhere { host } if host == "localhost"),
        "영역에서 호스트를 빼면 Elsewhere로 멈춤(비밀번호를 넣지 않음)",
        format!("{r:?}"),
    )?;
    clear_other().await;

    // ----- 새 창의 폼(/login18 → /login19): 로그인 단추가 연 창의 요소 참조로 짚는다 -----
    logout().await;
    let opener = fixture_generic_at("/login18");
    let (mut rec, v) = start(browser, &opener).await?;
    let v = step(
        browser,
        &opener,
        &mut rec,
        "click",
        pick(&v, &["link", "button"], "로그인")?,
        None,
    )
    .await?;
    check(
        v.url.contains("/login19"),
        "새 창의 폼: 누른 뒤 돌려받은 화면은 새 창",
        v.url.clone(),
    )?;
    let v = step(
        browser,
        &opener,
        &mut rec,
        "username",
        pick(&v, &[], "아이디")?,
        None,
    )
    .await?;
    let v = step(
        browser,
        &opener,
        &mut rec,
        "password",
        pick(&v, &["password"], "비밀번호")?,
        None,
    )
    .await?;
    let v = step(
        browser,
        &opener,
        &mut rec,
        "choose",
        pick(&v, &["checkbox"], "로그인 상태 유지")?,
        None,
    )
    .await?;
    step(
        browser,
        &opener,
        &mut rec,
        "click",
        pick(&v, buttons, "로그인")?,
        None,
    )
    .await?;
    let steps18 = finish(
        browser,
        &opener,
        &mut rec,
        FinishArgs::default(),
        "새 창의 폼",
    )
    .await?;
    logout().await;
    let r = browser
        .play_recipe(&opener, &steps18, FIXTURE_USER, FIXTURE_PASSWORD)
        .await?;
    let tabs = browser.handover_tabs().await?;
    check(
        r == LoginResult::LoggedIn && home_logged().await && tabs.len() == 1,
        "새 창의 폼: 재생으로 로그인하고 창을 닫음",
        format!("{r:?} · 탭 {}개", tabs.len()),
    )?;
    logout().await;
    Ok(())
}
