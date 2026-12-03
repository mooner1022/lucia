//! 세션 지키기 점검(결정 0080 C3, PoC PR5): `LUCIA_BROWSER_CHECK_ONLY=stash`로 이것만 돈다.
//!
//! 실제 브라우저 샌드박스와 실제 자격 증명 암호화(`systemd-creds`)로 본다. 계정도 쿠키도 시험용이다.
//! 저장소와 자격 증명 파일은 임시 디렉터리에 두고 끝나면 지운다(설정의 `data_dir`·`credentials_dir`를 쓰지 않는다).
//!
//! 1. 시험 페이지의 로그인 쿠키를 세션 쿠키(창을 닫으면 사라지는 것)로 심는다. 속성이 다른 쿠키 몇 개와 영역
//!    밖의 쿠키 하나도 심는다. 앞선 점검이 남긴 쿠키는 먼저 지운다.
//! 2. 갈무리: 영역 안의 쿠키만, 암호화해서. 저장소 파일과 자격 증명 파일에 쿠키 값이 글로 남지 않는지 본다.
//! 3. 브라우저를 정상 종료 없이 죽인다.
//!    - 갈무리를 끄면 다시 떠도 손님이다(죽이면 세션 쿠키가 정말 사라지는지: 이 점검이 헛돌지 않게).
//!    - 풀렸다고 아는 계정은 되살리지 않는다.
//!    - "로그인됨"인 계정은 다시 뜰 때 되살려 로그인이 이어지고, 쿠키의 속성이 그대로다. 영역 밖의 쿠키는 돌아오지 않는다.
//! 4. 수명: 정상으로 닫을 때 계정 영역의 세션 쿠키에는 고른 날 수가, 나머지에는 24시간이 붙는다.
//! 5. 갈무리 지우기.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use chrono::Utc;
use lucia_store::{NewSiteAccount, SessionState, Store};
use serde_json::{Value, json};

use super::super::stash::{self, Kept, SessionBrowser, Stash, Vault};
use super::{Browser, FIXTURE, SbxBrowser, check, fixture_realm_at};

const ACCOUNT: &str = "127.0.0.1";
const CREDENTIAL: &str = "site-stash-check";
const MARKER: &str = "lucia_fixture";
/// 영역에 넣는 다른 호스트(닿지 않는다. 도메인 쿠키·Secure 쿠키의 속성을 보려고 쓴다).
const REALM_HOST: &str = "lucia-fixture.test";
const OUTSIDE_HOST: &str = "outside-fixture.test";

/// 임시 디렉터리(끝나면 지운다).
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 디렉터리 안 파일들에 이 글이 그대로 들어 있는가.
fn dir_contains(dir: &Path, needle: &str) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().any(|e| {
        let path = e.path();
        if path.is_dir() {
            return dir_contains(&path, needle);
        }
        std::fs::read(&path)
            .is_ok_and(|bytes| bytes.windows(needle.len()).any(|w| w == needle.as_bytes()))
    })
}

/// 쿠키의 겉모양(값은 뺀다). 기한은 초까지만 본다.
fn shape(c: &Value) -> Value {
    json!({
        "name": c["name"], "domain": c["domain"], "path": c["path"],
        "secure": c["secure"], "httpOnly": c["httpOnly"], "sameSite": c["sameSite"],
        "session": c["session"],
        "expires": if c["session"] == true { -1 } else { c["expires"].as_f64().unwrap_or(0.0).round() as i64 },
        "partitioned": !c["partitionKey"].is_null(),
    })
}

fn named<'a>(all: &'a [Value], name: &str) -> Option<&'a Value> {
    all.iter().find(|c| c["name"] == name)
}

fn shapes(all: &[Value], names: &[&str]) -> Vec<Value> {
    names
        .iter()
        .map(|n| named(all, n).map_or(Value::Null, shape))
        .collect()
}

async fn dump(browser: &SbxBrowser) -> anyhow::Result<Vec<Value>> {
    SessionBrowser::dump(browser)
        .await
        .ok_or_else(|| anyhow::anyhow!("브라우저의 쿠키를 읽지 못했다"))
}

async fn home(browser: &SbxBrowser) -> anyhow::Result<String> {
    Ok(browser.open(&format!("{FIXTURE}/"), None).await?.text)
}

/// 이 점검이 심는 쿠키를 모두 지운다(앞선 점검이 남긴 것 포함). 도메인 쿠키는 점이 붙은 도메인으로 지워야 한다.
async fn clear(browser: &SbxBrowser) {
    let dotted = format!(".{REALM_HOST}");
    for (name, domain) in [
        (MARKER, "127.0.0.1"),
        ("lf_persist", "127.0.0.1"),
        ("lf_domain", dotted.as_str()),
        ("lf_domain", REALM_HOST),
        ("lf_host", REALM_HOST),
        ("lf_outside", OUTSIDE_HOST),
    ] {
        let _ = browser
            .check_call(
                "Network.deleteCookies",
                json!({"name": name, "domain": domain}),
            )
            .await;
    }
}

/// 점검을 돌리고, 통과하든 못 하든 심은 쿠키를 치운다(부른 쪽이 이어서 브라우저를 정상으로 닫는다).
pub(super) async fn section(browser: &Arc<SbxBrowser>) -> anyhow::Result<()> {
    let r = checks(browser).await;
    clear(browser).await;
    r
}

async fn checks(browser: &Arc<SbxBrowser>) -> anyhow::Result<()> {
    let scratch =
        Scratch(std::env::temp_dir().join(format!("lucia-stash-check-{}", uuid::Uuid::new_v4())));
    std::fs::create_dir_all(scratch.0.join("credentials"))?;
    let store = Arc::new(Mutex::new(Store::open(scratch.0.join("check.db"))?));
    let vault: Arc<dyn Vault> = Arc::new(crate::credentials::Credentials::new(
        scratch.0.join("credentials"),
        crate::mask::global().clone(),
    ));
    let site = fixture_realm_at("/login2", &["localhost", REALM_HOST], Some(MARKER));
    let now = Utc::now();
    {
        let s = store.lock().expect("store lock");
        s.ensure_site_account(
            &NewSiteAccount {
                id: ACCOUNT,
                site: ACCOUNT,
                login_url: Some(&site.login.url),
                credential: CREDENTIAL,
            },
            now,
        )?;
        s.set_site_account_marker(ACCOUNT, Some(MARKER), now)?;
    }
    let set_state = |state: SessionState| -> anyhow::Result<()> {
        store.lock().expect("store lock").set_site_account_state(
            ACCOUNT,
            state,
            "",
            false,
            Utc::now(),
        )?;
        Ok(())
    };
    let accounts = {
        let (store, site) = (store.clone(), site.clone());
        move || {
            let account = store
                .lock()
                .expect("store lock")
                .site_account(ACCOUNT)
                .ok()
                .flatten();
            account
                .map(|account| Kept {
                    account,
                    site: site.clone(),
                })
                .into_iter()
                .collect::<Vec<_>>()
        }
    };
    let keeper = Stash::new(browser.clone(), vault.clone(), store.clone(), accounts);
    browser.set_keeper(keeper.clone());
    // 앞선 점검이 남긴 시험 쿠키를 지우고 정상으로 닫는다(디스크의 쿠키 저장소에서도 지워지게). 기한이 붙은 옛
    // 쿠키가 디스크에 남아 있으면 브라우저를 죽인 뒤 그것이 살아나 결과가 흐려진다. 이 점검 앞에 떠 있던 브라우저는
    // 세션 지키기 없이 뜬 것이기도 하다.
    let _ = browser.open(&format!("{FIXTURE}/logout"), None).await;
    clear(browser).await;
    browser.shutdown().await;

    // ----- 로그인 쿠키를 세션 쿠키로 심는다 -----
    // 폼으로 로그인하지 않는다: 시험 서버의 로그인 쿠키는 기한이 있어 디스크에 남을 수 있고, 그러면 죽인 뒤에도
    // 로그인이 남아 대조군이 헛돈다. 시험 서버는 쿠키만 보므로 세션 쿠키를 바로 심는다.
    let guest = home(browser).await?;
    check(guest.contains("손님"), "처음에는 손님", guest)?;
    set_state(SessionState::Ok)?;
    // 값에 표식을 넣어 둔다: 저장소와 자격 증명 파일에 글로 남지 않는지 볼 때 찾는다.
    let canary = format!("c3canary{}", uuid::Uuid::new_v4().simple());
    let month = (Utc::now().timestamp() + 30 * 24 * 3600) as f64;
    browser
        .check_call(
            "Network.deleteCookies",
            json!({"name": MARKER, "domain": "127.0.0.1"}),
        )
        .await?;
    let plant = json!({"cookies": [
        // 로그인 표지: 호스트 쿠키, 세션, HttpOnly, Lax.
        {"name": MARKER, "value": "ok", "url": FIXTURE, "path": "/", "httpOnly": true, "sameSite": "Lax"},
        // 기한이 있는 쿠키, 경로가 있고 Strict.
        {"name": "lf_persist", "value": canary, "url": format!("{FIXTURE}/act"), "path": "/act", "expires": month, "sameSite": "Strict"},
        // 도메인 쿠키, Secure, SameSite=None, 세션.
        {"name": "lf_domain", "value": canary, "domain": format!(".{REALM_HOST}"), "path": "/", "secure": true, "httpOnly": true, "sameSite": "None"},
        // Secure 호스트 쿠키, 세션.
        {"name": "lf_host", "value": canary, "url": format!("https://{REALM_HOST}/"), "path": "/", "secure": true, "sameSite": "Lax"},
        // 영역 밖의 세션 쿠키: 갈무리하지도 되살리지도 않는다.
        {"name": "lf_outside", "value": canary, "url": format!("https://{OUTSIDE_HOST}/"), "path": "/", "secure": true},
    ]});
    browser.check_call("Network.setCookies", plant).await?;
    const KEPT: [&str; 4] = [MARKER, "lf_persist", "lf_domain", "lf_host"];
    let before = dump(browser).await?;
    let before_shapes = shapes(&before, &KEPT);
    let text = home(browser).await?;
    check(
        text.contains("로그인됨")
            && named(&before, MARKER).is_some_and(|c| c["session"] == true)
            && before_shapes.iter().all(|s| !s.is_null())
            && named(&before, "lf_outside").is_some(),
        "세션 쿠키를 심으면 로그인됨(속성이 다른 쿠키 넷과 영역 밖 쿠키 하나)",
        format!("브라우저의 쿠키 {}개", before.len()),
    )?;

    // ----- 갈무리 -----
    let saved = keeper.save_all().await;
    let session = store.lock().expect("store lock").site_session(ACCOUNT)?;
    let file = scratch
        .0
        .join("credentials")
        .join(format!("{}.cred", stash::secret_name(CREDENTIAL)));
    let stashed = vault
        .read(&stash::secret_name(CREDENTIAL))
        .await?
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .map(|v| v["cookies"].as_array().cloned().unwrap_or_default())
        .unwrap_or_default();
    let mut stashed_names: Vec<&str> = stashed.iter().filter_map(|c| c["name"].as_str()).collect();
    stashed_names.sort_unstable();
    let mut want = KEPT.to_vec();
    want.sort_unstable();
    check(
        saved == 1
            && session
                .as_ref()
                .is_some_and(|s| s.stashed_at.is_some() && s.stash_count == KEPT.len() as u32)
            && stashed_names == want,
        "갈무리: 계정의 로그인 영역 안의 쿠키만",
        format!(
            "계정 {saved}곳 · 쿠키 {}개 {stashed_names:?} · 파일 {} 바이트",
            session.as_ref().map_or(0, |s| s.stash_count),
            std::fs::metadata(&file).map(|m| m.len()).unwrap_or(0)
        ),
    )?;
    // 찾는 방법이 눈먼 것이 아닌지: 계정 ID는 저장소 파일에 글로 있다.
    check(
        file.exists()
            && dir_contains(&scratch.0, ACCOUNT)
            && !dir_contains(&scratch.0, &canary)
            && !dir_contains(&scratch.0.join("credentials"), "lf_domain"),
        "쿠키 값은 저장소 파일에도 자격 증명 파일에도 글로 없음(자격 증명 파일은 암호문)",
        "저장소 파일·자격 증명 디렉터리를 통째로 뒤짐".into(),
    )?;
    let again = keeper.save_all().await;
    check(
        again == 0,
        "같은 내용은 다시 쓰지 않음",
        format!("{again}곳"),
    )?;

    // ----- 죽이기: 갈무리를 끄면 세션이 사라진다(이 점검이 헛돌지 않는지) -----
    let off = |v: &str| -> anyhow::Result<()> {
        store
            .lock()
            .expect("store lock")
            .set_setting(stash::STASH_KEY, v, Utc::now())?;
        Ok(())
    };
    off("off")?;
    browser.check_kill().await?;
    let text = home(browser).await?;
    let all = dump(browser).await?;
    check(
        text.contains("손님") && named(&all, MARKER).is_none(),
        "갈무리를 끄면: 브라우저가 죽은 뒤 다시 떠도 손님(세션 쿠키가 사라짐)",
        format!(
            "{text} · 남은 것 {:?}",
            KEPT.iter()
                .filter(|n| named(&all, n).is_some())
                .collect::<Vec<_>>()
        ),
    )?;
    off("on")?;

    // ----- 풀렸다고 아는 계정은 되살리지 않는다 -----
    set_state(SessionState::Expired)?;
    browser.check_kill().await?;
    let text = home(browser).await?;
    check(
        text.contains("손님"),
        "풀렸다고 아는 계정은 되살리지 않음(로그아웃을 되돌리지 않음)",
        text,
    )?;

    // ----- 되살리기 -----
    set_state(SessionState::Ok)?;
    let epoch = SessionBrowser::session_epoch(&**browser);
    browser.check_kill().await?;
    let text = home(browser).await?;
    let after = dump(browser).await?;
    let after_shapes = shapes(&after, &KEPT);
    let session = store.lock().expect("store lock").site_session(ACCOUNT)?;
    check(
        text.contains("로그인됨"),
        "되살리기: 브라우저가 죽은 뒤 다시 뜰 때 쿠키를 되살려 로그인이 이어짐",
        format!(
            "{text} · 되살린 쿠키 {}개",
            session.as_ref().map_or(0, |s| s.restore_count)
        ),
    )?;
    check(
        after_shapes == before_shapes,
        "되살린 쿠키의 속성이 그대로(도메인·경로·Secure·HttpOnly·SameSite·세션 여부·기한)",
        format!("{after_shapes:?}"),
    )?;
    let activity = store.lock().expect("store lock").recent_activity(10)?;
    let noted: Vec<String> = activity
        .iter()
        .filter(|a| a.kind == "login_restore")
        .map(|a| a.summary.clone())
        .collect();
    check(
        named(&after, "lf_outside").is_none()
            && SessionBrowser::session_epoch(&**browser) > epoch
            && session
                .as_ref()
                .is_some_and(|s| s.restored_at.is_some() && s.restore_count > 0)
            && noted.len() == 1
            && !noted[0].contains(MARKER)
            && !dir_contains(&scratch.0, &canary),
        "영역 밖의 쿠키는 돌아오지 않고, 로그인 차례가 오르고, 기록에는 개수만 남음",
        format!("{noted:?}"),
    )?;
    let again = keeper.save_all().await;
    check(
        again == 0,
        "되살린 뒤의 쿠키는 갈무리한 것과 같음(다시 쓰지 않음)",
        format!("{again}곳"),
    )?;

    // ----- 수명: 정상으로 닫을 때 계정 영역의 세션 쿠키에는 고른 날 수, 나머지에는 24시간 -----
    store
        .lock()
        .expect("store lock")
        .set_site_session_keep(ACCOUNT, Some(30), Utc::now())?;
    browser
        .check_call(
            "Network.setCookies",
            json!({"cookies": [{"name": "lf_outside", "value": "x", "url": format!("https://{OUTSIDE_HOST}/"), "path": "/", "secure": true}]}),
        )
        .await?;
    let closing = Utc::now().timestamp() as f64;
    browser.shutdown().await;
    let text = home(browser).await?;
    let all = dump(browser).await?;
    let days = |name: &str| {
        named(&all, name)
            .filter(|c| c["session"] == false)
            .and_then(|c| c["expires"].as_f64())
            .map(|e| (e - closing) / 86400.0)
    };
    let (marker, domain, outside, persist) = (
        days(MARKER),
        days("lf_domain"),
        days("lf_outside"),
        days("lf_persist"),
    );
    let near = |got: Option<f64>, want: f64| got.is_some_and(|d| (d - want).abs() < 0.05);
    check(
        text.contains("로그인됨") && near(marker, 30.0) && near(domain, 30.0) && near(outside, 1.0),
        "수명: 닫을 때 계정 영역의 세션 쿠키에는 고른 30일, 영역 밖에는 24시간",
        format!(
            "표지 {marker:.2?}일 · 도메인 쿠키 {domain:.2?}일 · 영역 밖 {outside:.2?}일 · 기한 있던 쿠키 {persist:.2?}일(그대로)"
        ),
    )?;
    let restores = store
        .lock()
        .expect("store lock")
        .recent_activity(10)?
        .iter()
        .filter(|a| a.kind == "login_restore")
        .count();
    check(
        restores == 1,
        "표지가 브라우저에 남아 있으면 되살리지 않음(브라우저 것이 더 새것)",
        format!("되살림 기록 {restores}줄"),
    )?;

    // ----- 갈무리 지우기 -----
    let had = keeper.drop_stash(ACCOUNT, CREDENTIAL, false).await?;
    let session = store.lock().expect("store lock").site_session(ACCOUNT)?;
    check(
        had && !file.exists()
            && session
                .as_ref()
                .is_some_and(|s| s.stashed_at.is_none() && s.keep_days == Some(30)),
        "갈무리 지우기: 자격 증명 파일과 기록이 지워지고 수명은 남음",
        format!(
            "{:?}",
            session.map(|s| (s.stashed_at, s.stash_count, s.keep_days))
        ),
    )?;

    Ok(())
}
