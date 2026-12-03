//! 넘겨받기 고치기 점검(결정 0080 C4, PoC PR6): `LUCIA_BROWSER_CHECK_ONLY=handover`로 이것만 돈다. 기본 실행에도 든다.
//!
//! 실제 브라우저 샌드박스와 VM 루프백의 시험 페이지로 본다. 넣는 값은 모두 가짜(`devcheck-…`)다.
//!
//! 1. 끌기: `/login29` 슬라이더(pointer 이벤트로 끝까지, 움직임 세 번 이상 끌어야 통과)를 `HandInput::Drag`로. 끝을
//!    누르기만 하면 통과하지 않는 것도 본다.
//! 2. `/login30`에서 오른쪽 누르기(contextmenu)와 길게 누르기(누른 시간)를 페이지가 알아보는지, 넘겨받기의 새 키
//!    (left·right·home·end).
//! 3. 화면 밀어 주기(`Page.startScreencast`): 첫 프레임까지, 가만히 있을 때의 프레임 수, 누른 뒤 다음 프레임까지(재기만).
//! 4. 가상 인증기(`WebAuthn`): 127.0.0.1과 localhost에서 `navigator.credentials.create`/`get`이 되는지(재기만).
//! 5. 저장된 값 넣기: 아이디·비밀번호 칸에 들어가는지, 비밀번호 칸이 아닌데 비밀번호면 거절, 호스트가 다르면 거절,
//!    넣을 수 없는 곳이면 거절, 다른 사이트 iframe 안의 칸, 넘겨받기에서 열린 새 창의 칸.
//! 6. 녹화의 이름 짓기: 좌표·초점을 레시피 이름으로, 새 창 탭이면 거절.
//!
//! 1·2·5·6은 실패하면 ✗로 적고 끝에 실패로 돌려준다(나머지를 다 재고 나서). 3·4는 잰 값만 `·`로 적는다.

use std::time::Duration;

use serde::Deserialize;

use super::{Browser, FIXTURE, SbxBrowser};
use crate::browser::{HandInput, Point};

/// 넣는 가짜 값.
const USER: &str = "devcheck-user";
const PASSWORD: &str = "devcheck-pw";
/// 가만히 있을 때 프레임을 세는 시간.
const IDLE: Duration = Duration::from_secs(5);
/// 패스키 시험 페이지에서 돌리는 식.
const PASSKEY: &str = "window.passkeyProbe()";

/// 결과를 모은다: 실패도 적고 이어 간다.
#[derive(Default)]
struct Tally {
    failed: Vec<String>,
}

impl Tally {
    fn check(&mut self, ok: bool, what: &str, detail: impl Into<String>) {
        println!("{} {what}: {}", if ok { "✓" } else { "✗" }, detail.into());
        if !ok {
            self.failed.push(what.to_owned());
        }
    }

    fn measure(&self, what: &str, detail: impl Into<String>) {
        println!("· {what}: {}", detail.into());
    }
}

/// 원래 탭의 요소 한가운데(화면 좌표).
async fn center(browser: &SbxBrowser, tab: &str, sel: &str) -> anyhow::Result<(u32, u32)> {
    let js = format!(
        "(() => {{ const e = document.querySelector({}); if (!e) return JSON.stringify(null); const r = e.getBoundingClientRect(); return JSON.stringify([Math.round(r.left + r.width / 2), Math.round(r.top + r.height / 2)]); }})()",
        serde_json::to_string(sel)?
    );
    let at: Option<(u32, u32)> = browser.probe_eval(tab, &js).await?;
    at.ok_or_else(|| anyhow::anyhow!("{sel}이(가) 없다"))
}

/// 탭의 식 하나(JSON 문자열을 돌려주는 식).
async fn eval<T: for<'de> Deserialize<'de>>(
    browser: &SbxBrowser,
    tab: &str,
    js: &str,
) -> anyhow::Result<T> {
    Ok(browser.probe_eval(tab, js).await?)
}

/// 칸의 값이 그 글인가(값은 찍지 않는다).
async fn value_is(browser: &SbxBrowser, tab: &str, sel: &str, want: &str) -> bool {
    let js = format!(
        "JSON.stringify(document.querySelector({}).value === {})",
        serde_json::to_string(sel).unwrap_or_default(),
        serde_json::to_string(want).unwrap_or_default()
    );
    eval::<bool>(browser, tab, &js).await.unwrap_or(false)
}

async fn click(browser: &SbxBrowser, tab: &str, (x, y): (u32, u32)) -> anyhow::Result<()> {
    browser
        .handover_input(tab, &HandInput::Click { x, y })
        .await?;
    tokio::time::sleep(Duration::from_millis(300)).await;
    Ok(())
}

fn point((x, y): (u32, u32)) -> Point {
    Point {
        x: x as i32,
        y: y as i32,
    }
}

/// `/login30`의 누르기 기록.
#[derive(Debug, Deserialize)]
struct Pad {
    context: u32,
    right: u32,
    clicks: u32,
    hold_ms: Option<u64>,
}

async fn pad(browser: &SbxBrowser, tab: &str) -> anyhow::Result<Pad> {
    let text: String = eval(
        browser,
        tab,
        "JSON.stringify(document.getElementById('r').textContent)",
    )
    .await?;
    Ok(serde_json::from_str(&text)?)
}

pub async fn section(browser: &SbxBrowser) -> anyhow::Result<()> {
    let mut t = Tally::default();
    let r = run(browser, &mut t).await;
    let _ = browser.set_handover(false).await;
    r?;
    anyhow::ensure!(
        t.failed.is_empty(),
        "넘겨받기 점검 실패: {}",
        t.failed.join(", ")
    );
    Ok(())
}

async fn run(browser: &SbxBrowser, t: &mut Tally) -> anyhow::Result<()> {
    // ----- 1. 끌기 -----
    let _ = browser.open(&format!("{FIXTURE}/login29"), None).await?;
    browser.set_handover(true).await?;
    let main = browser.handover_tabs().await?[0].id.clone();
    let knob = center(browser, &main, "#knob").await?;
    let track: (u32, u32, u32) = eval(
        browser,
        &main,
        "(() => { const r = document.getElementById('track').getBoundingClientRect(); return JSON.stringify([Math.round(r.left), Math.round(r.right), Math.round(r.top + r.height / 2)]); })()",
    )
    .await?;
    let result = || {
        eval::<String>(
            browser,
            &main,
            "JSON.stringify(document.getElementById('r').textContent)",
        )
    };
    // 끝을 누르기만 하면 통과하지 않는다(이 페이지가 헛돌지 않게).
    click(browser, &main, (track.1 - 10, track.2)).await?;
    let only_click = result().await?;
    t.check(
        !only_click.starts_with("통과"),
        "끌기: 슬라이더 끝을 누르기만 하면 통과하지 않음",
        only_click,
    );
    let started = std::time::Instant::now();
    let dragged = browser
        .handover_input(
            &main,
            &HandInput::Drag {
                from: knob,
                to: (track.1 + 10, knob.1),
            },
        )
        .await;
    let took = started.elapsed().as_millis();
    tokio::time::sleep(Duration::from_millis(200)).await;
    let after = result().await?;
    t.check(
        dragged.is_ok() && after.starts_with("통과"),
        "끌기: 손잡이를 끝까지 끌어 슬라이더 통과(pointer 이벤트)",
        format!("{dragged:?} · {after} · {took}ms"),
    );
    browser.set_handover(false).await?;

    // ----- 2. 오른쪽·길게 누르기, 새 키 -----
    let _ = browser.open(&format!("{FIXTURE}/login30"), None).await?;
    browser.set_handover(true).await?;
    let main = browser.handover_tabs().await?[0].id.clone();
    let spot = center(browser, &main, "#pad").await?;
    let r = browser
        .handover_input(
            &main,
            &HandInput::RightClick {
                x: spot.0,
                y: spot.1,
            },
        )
        .await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    let p = pad(browser, &main).await?;
    t.check(
        r.is_ok() && p.context >= 1 && p.right >= 1 && p.clicks == 0,
        "오른쪽 누르기: 페이지가 contextmenu와 오른쪽 단추로 알아봄",
        format!("{r:?} · {p:?}"),
    );
    click(browser, &main, spot).await?;
    let quick = pad(browser, &main).await?;
    let r = browser
        .handover_input(
            &main,
            &HandInput::Hold {
                x: spot.0,
                y: spot.1,
                ms: 1200,
            },
        )
        .await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    let p = pad(browser, &main).await?;
    t.check(
        r.is_ok()
            && quick.hold_ms.is_some_and(|ms| ms < 300)
            && p.hold_ms.is_some_and(|ms| (1100..2500).contains(&ms)),
        "길게 누르기: 누른 시간을 페이지가 잼(보통 누르기와 구별)",
        format!(
            "{r:?} · 보통 {:?}ms · 길게(1200) {:?}ms",
            quick.hold_ms, p.hold_ms
        ),
    );
    let user = center(browser, &main, "#u").await?;
    click(browser, &main, user).await?;
    let typed = browser
        .handover_input(&main, &HandInput::Text("bc".into()))
        .await
        .is_ok();
    let mut keys = Vec::new();
    for (key, text) in [("home", "a"), ("end", "d"), ("left", "x"), ("right", "y")] {
        keys.push(
            browser
                .handover_input(&main, &HandInput::Key(key.into()))
                .await
                .is_ok()
                && browser
                    .handover_input(&main, &HandInput::Text(text.into()))
                    .await
                    .is_ok(),
        );
    }
    // bc → abc(home) → abcd(end) → abcxd(left) → abcxdy(right).
    let moved = value_is(browser, &main, "#u", "abcxdy").await;
    t.check(
        typed && keys.iter().all(|k| *k) && moved,
        "넘겨받기 키 left·right·home·end",
        format!("{keys:?}"),
    );
    let _ = eval::<bool>(
        browser,
        &main,
        "(() => { document.getElementById('u').value = ''; document.activeElement.blur(); return JSON.stringify(true); })()",
    )
    .await;

    // ----- 3. 화면 밀어 주기(재기만) -----
    let poke = center(browser, &main, "#poke").await?;
    match browser.probe_screencast(&main, poke, IDLE).await {
        Ok(c) => t.measure(
            "화면 밀어 주기(Page.startScreencast)",
            format!(
                "첫 프레임 {:?}ms · 가만히 {}초 동안 {}장 · 누른 뒤 다음 프레임 {:?}ms · 평균 {}바이트",
                c.first_ms, c.idle_secs, c.idle_frames, c.after_input_ms, c.frame_bytes
            ),
        ),
        Err(e) => t.measure("화면 밀어 주기(Page.startScreencast)", format!("안 됨: {e}")),
    }
    // 칸에 초점이 있으면 커서가 깜빡여 가만히 있어도 프레임이 온다.
    click(browser, &main, user).await?;
    match browser.probe_screencast(&main, poke, IDLE).await {
        Ok(c) => t.measure(
            "화면 밀어 주기, 칸에 초점(커서 깜빡임)",
            format!(
                "첫 프레임 {:?}ms · 가만히 {}초 동안 {}장 · 누른 뒤 다음 프레임 {:?}ms · 평균 {}바이트",
                c.first_ms, c.idle_secs, c.idle_frames, c.after_input_ms, c.frame_bytes
            ),
        ),
        Err(e) => t.measure("화면 밀어 주기, 칸에 초점", format!("안 됨: {e}")),
    }
    let frame = browser.handover_frame(&main).await?;
    t.measure(
        "지금의 한 장 받기(Page.captureScreenshot)",
        format!("{}바이트", frame.jpeg.len()),
    );

    // ----- 5. 저장된 값 넣기 -----
    click(browser, &main, user).await?;
    let f = browser.handover_focus(&main).await;
    t.check(
        f.as_ref()
            .is_ok_and(|f| f.url.contains("127.0.0.1:8000/login30") && f.editable && !f.password),
        "넣기: 아이디 칸의 초점(문서 주소·넣을 수 있음·비밀번호 칸 아님)",
        format!("{f:?}"),
    );
    let r = browser.handover_fill(&main, "127.0.0.1", USER, false).await;
    let ok = value_is(browser, &main, "#u", USER).await;
    t.check(
        r.is_ok() && ok,
        "넣기: 아이디 칸에 값이 들어감",
        format!("{r:?}"),
    );
    let r = browser
        .handover_fill(&main, "127.0.0.1", PASSWORD, true)
        .await;
    let kept = value_is(browser, &main, "#u", USER).await;
    t.check(
        r.is_err() && kept,
        "넣기: 비밀번호 칸이 아니면 비밀번호를 넣지 않음",
        format!("{r:?}"),
    );
    let r = browser
        .handover_fill(&main, "localhost", "devcheck-x", false)
        .await;
    let kept = value_is(browser, &main, "#u", USER).await;
    t.check(
        r.is_err() && kept,
        "넣기: 초점 문서의 호스트가 다르면 넣지 않음",
        format!("{r:?}"),
    );
    let pw = center(browser, &main, "#p").await?;
    click(browser, &main, pw).await?;
    let f = browser.handover_focus(&main).await;
    let r = browser
        .handover_fill(&main, "127.0.0.1", PASSWORD, true)
        .await;
    let ok = value_is(browser, &main, "#p", PASSWORD).await;
    t.check(
        f.as_ref().is_ok_and(|f| f.password) && r.is_ok() && ok,
        "넣기: 비밀번호 칸에 비밀번호가 들어감",
        format!("{f:?} · {r:?}"),
    );
    let msg = format!("{r:?}");
    t.check(
        !msg.contains(PASSWORD),
        "넣기: 값이 결과 글에 없음",
        String::new(),
    );
    // 비밀번호 칸 초점 → 녹화 이름.
    let named = browser.handover_focus_target(&main).await;
    t.check(
        named
            .as_ref()
            .is_ok_and(|(n, f)| n.css == "#p" && n.kind == "password" && f.is_none()),
        "녹화: 초점이 있는 칸의 이름",
        format!("{named:?}"),
    );
    let named = browser.handover_target(&main, point(user)).await;
    t.check(
        named
            .as_ref()
            .is_ok_and(|(n, f)| n.css == "#u" && f.is_none()),
        "녹화: 누른 좌표의 이름(누르기 전에)",
        format!("{named:?}"),
    );
    click(browser, &main, spot).await?;
    let r = browser.handover_fill(&main, "127.0.0.1", USER, false).await;
    t.check(
        r.is_err(),
        "넣기: 글을 넣을 수 없는 곳이면 넣지 않음",
        format!("{r:?}"),
    );
    // 다른 사이트 iframe(localhost:8000/login30?form=1) 안의 아이디 칸: 메모 칸에서 Tab으로 들어간다.
    let memo = center(browser, &main, "#memo").await?;
    click(browser, &main, memo).await?;
    browser
        .handover_input(&main, &HandInput::Key("tab".into()))
        .await?;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let f = browser.handover_focus(&main).await;
    t.check(
        f.as_ref()
            .is_ok_and(|f| f.url.contains("localhost:8000/login30?form=1") && f.editable),
        "넣기: 다른 사이트 iframe 안의 초점(그 문서 주소)",
        format!("{f:?}"),
    );
    let wrong = browser.handover_fill(&main, "127.0.0.1", USER, false).await;
    let right = browser.handover_fill(&main, "localhost", USER, false).await;
    t.check(
        wrong.is_err() && right.is_ok(),
        "넣기: iframe 안이면 그 프레임의 호스트로만 넣음",
        format!("{wrong:?} · {right:?}"),
    );
    let named = browser.handover_focus_target(&main).await;
    t.check(
        named
            .as_ref()
            .is_ok_and(|(_, f)| f.as_ref().is_some_and(|f| f.host == "localhost")),
        "녹화: iframe 안 초점 칸의 이름과 프레임",
        format!("{named:?}"),
    );

    // ----- 6. 넘겨받기에서 열린 새 창 -----
    let open = center(browser, &main, "#open").await?;
    click(browser, &main, open).await?;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let tabs = browser.handover_tabs().await?;
    let Some(popup) = tabs.iter().find(|x| x.id != main).map(|x| x.id.clone()) else {
        t.check(
            false,
            "새 창: 넘겨받기에서 연 새 창이 탭으로 남음",
            format!("{tabs:?}"),
        );
        return Ok(());
    };
    let field = center(browser, &popup, "input[name=login_id]").await?;
    click(browser, &popup, field).await?;
    let f = browser.handover_focus(&popup).await;
    let r = browser
        .handover_fill(&popup, "127.0.0.1", USER, false)
        .await;
    let ok = value_is(browser, &popup, "input[name=login_id]", USER).await;
    t.check(
        f.as_ref().is_ok_and(|f| f.editable) && r.is_ok() && ok,
        "새 창: 초점 칸 확인과 값 넣기",
        format!("{f:?} · {r:?}"),
    );
    let at = browser.handover_target(&popup, point(field)).await;
    let focus = browser.handover_focus_target(&popup).await;
    t.check(
        at.is_err() && focus.is_err(),
        "새 창: 녹화 이름 짓기는 거절(원래 탭만)",
        format!("{:?} · {:?}", at.err(), focus.err()),
    );
    browser.set_handover(false).await?;
    let r = browser.handover_focus(&main).await;
    t.check(
        r.is_err(),
        "넘겨받지 않으면 초점 읽기·넣기를 받지 않음",
        format!("{r:?}"),
    );

    // ----- 4. 가상 인증기(재기만) -----
    for url in [
        format!("{FIXTURE}/webauthn"),
        "http://localhost:8002/webauthn".to_owned(),
    ] {
        match browser.probe_webauthn(&url, PASSKEY).await {
            Ok(p) => t.measure(
                &format!("가상 인증기 {url}"),
                format!(
                    "인증기 {:?} · 페이지 {} · 남은 자격 증명 {:?}",
                    p.authenticator, p.page, p.credentials
                ),
            ),
            Err(e) => t.measure(&format!("가상 인증기 {url}"), format!("안 됨: {e}")),
        }
    }
    Ok(())
}
