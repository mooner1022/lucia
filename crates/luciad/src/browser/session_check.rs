//! 밤의 로그인 점검(결정 0080 C3): 위임한 계정의 로그인이 살아 있는지 밤에 한 번 보고, 풀렸으면 다시 로그인한다.
//!
//! - **누구를**: 사이트 위임(결정 0030)이 덮는 계정만 본다. 위임이 없는 곳은 사람 없이 열지 않는다.
//! - **어떻게**: 브라우저로 그 계정의 로그인 페이지를 열어 본다. 로그인 칸이 없고 "로그인됨" 표지가 있으면
//!   살아 있다. 세션을 빌린 가벼운 읽기(결정 0037)로는 보지 않는다: 그 읽기는 응답이 바꿔 준 쿠키를
//!   브라우저에 되쓰지 않아서, 돌려 쓰는 토큰을 어긋나게 할 수 있고 미끄러지는 만료도 늘리지 못한다.
//!   브라우저로 한 번 들르는 것이 세션을 지키는 쪽이다.
//! - **풀렸으면**: 위임이 로그인을 허용하고 저장된 로그인이 있을 때만 다시 로그인한다(사다리: 살아 있는 세션 →
//!   갈무리한 쿠키(브라우저가 뜰 때 이미 되살린다) → 저장된 아이디·비밀번호). 하룻밤에 계정마다 한 번만
//!   시도한다. 저장된 로그인이 거절됐으면 사람이 다시 로그인할 때까지 밤마다 되풀이하지 않는다(계정 잠금).
//!   2단계 수단(TOTP·메일)을 고른 계정은 밤에도 수단을 해 본다(메일은 3분까지 기다린다). 수단이 없는 계정이
//!   밤에 코드 단계에 닿았으면 그 사실을 설정에 적어 두고, 90일 안에는(지금도 자동 수단이 없으면) 밤에 다시
//!   로그인하지 않는다: 다시 로그인할 때마다 사이트가 문자·메일로 코드를 보내 새벽에 사람을 깨우기 때문이다.
//! - **사람이 필요하면**: 밤에는 사람을 깨우지 않는다. 코드 카드·입력 링크·넘겨받기 알림·로그인 영역 확인 카드를
//!   보내지 않고 계정 상태("사람 필요")와 점검 결과에만 남긴다. 아침에 한 장으로 묶어 알리는 것은 아침 묶음
//!   카드(결정 0079 B3, `morning::login_needs`)가 싣는다.
//! - 모델을 쓰지 않는다. 끝나면 살아 있는 계정의 쿠키를 갈무리한다.

use std::future::Future;
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Utc};
use lucia_store::{SessionCheck, SessionState, SiteGrant, Store};
use url::Url;

use super::logins::{SavedLogin, SiteLogins};
use super::stash::Kept;
use super::{Browser, BrowserError, SiteProfile};

/// 설정: 밤의 로그인 점검을 끈다("off"). 없으면 켜져 있다.
pub const NIGHT_KEY: &str = "browser.night_check";
/// 그날 점검을 했다는 표시(현지 날짜).
pub const NIGHT_DATE_KEY: &str = "browser.night_check.date";
/// 코드 단계에 닿았던 계정의 표시(설정 키 앞부분, 뒤에 계정 ID). 값은 그때의 시각(RFC3339).
pub const NIGHT_CODE_KEY: &str = "browser.night_check.code.";
/// 그 표시가 힘을 쓰는 기간.
const CODE_MARK_DAYS: i64 = 90;
/// 점검하는 시간대(현지 시각, 유휴 시간 준비와 같다) [제안].
pub const NIGHT_FROM_HOUR: u32 = 2;
pub const NIGHT_UNTIL_HOUR: u32 = 6;
/// 코드 단계에 닿았던 계정을 밤에 다시 로그인하지 않는 보류 까닭.
const CODE_HOLD: &str = "인증 코드가 필요한 계정(자동 수단 없음): 밤에는 다시 로그인하지 않음";
/// 위임 재로그인 기록에 남는 까닭.
const BY: &str = "밤의 로그인 점검";

tokio::task_local! {
    /// 사람을 깨우지 않는 실행 안이다.
    static QUIET: ();
}

/// 지금 밤의 로그인 점검 안인가: 사람에게 가는 알림(코드 카드, 입력 링크, 넘겨받기 알림)을 보내지 않는다.
pub fn quiet() -> bool {
    QUIET.try_with(|_| ()).is_ok()
}

/// 사람을 깨우지 않고 돌린다.
pub async fn quietly<F: Future>(f: F) -> F::Output {
    QUIET.scope((), f).await
}

pub fn enabled(store: &Store) -> bool {
    store.setting(NIGHT_KEY).ok().flatten().as_deref() != Some("off")
}

/// 계정 하나의 결과.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub account: String,
    pub name: String,
    pub check: SessionCheck,
    pub note: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    pub lines: Vec<Line>,
    /// 끝에 쿠키를 새로 갈무리한 계정 수.
    pub stashed: usize,
    /// 통째로 건너뛴 까닭.
    pub skipped: Option<String>,
}

impl Report {
    fn count(&self, check: SessionCheck) -> usize {
        self.lines.iter().filter(|l| l.check == check).count()
    }

    /// 사람이 풀어야 하는 계정의 이름.
    pub fn needs_human(&self) -> Vec<&str> {
        self.lines
            .iter()
            .filter(|l| matches!(l.check, SessionCheck::NeedsHuman | SessionCheck::Rejected))
            .map(|l| l.name.as_str())
            .collect()
    }

    /// 활동 기록에 남길 한 줄.
    pub fn summary(&self) -> String {
        if let Some(why) = &self.skipped {
            return format!("밤의 로그인 점검을 건너뜀: {why}");
        }
        if self.lines.is_empty() {
            return "밤의 로그인 점검: 위임한 계정이 없음".to_owned();
        }
        let mut parts = Vec::new();
        for (check, label) in [
            (SessionCheck::Alive, "살아 있음"),
            (SessionCheck::Relogin, "다시 로그인함"),
            (SessionCheck::Expired, "풀림"),
            (SessionCheck::NeedsHuman, "사람 필요"),
            (SessionCheck::Rejected, "저장된 로그인 거절"),
            (SessionCheck::Failed, "보지 못함"),
            (SessionCheck::Skipped, "건너뜀"),
        ] {
            let n = self.count(check);
            if n > 0 {
                parts.push(format!("{label} {n}곳"));
            }
        }
        let mut out = format!("밤의 로그인 점검: {}", parts.join(", "));
        let humans = self.needs_human();
        if !humans.is_empty() {
            out.push_str(&format!("(사람이 풀 곳: {})", humans.join(", ")));
        }
        out
    }
}

/// 이 계정을 덮는 위임. 로그인을 허용하는 것을 먼저 고른다.
fn grant_of(store: &Store, site: &SiteProfile, now: DateTime<Utc>) -> Option<SiteGrant> {
    let mut found: Vec<SiteGrant> = site
        .hosts
        .iter()
        .map(|h| h.trim_start_matches("*."))
        .filter_map(|h| crate::delegation::grant_for(store, h, now))
        .collect();
    found.extend(
        store
            .site_grants()
            .unwrap_or_default()
            .into_iter()
            .filter(|g| g.active(now) && site.in_realm(&g.host)),
    );
    found.sort_by_key(|g| !g.login);
    found.into_iter().next()
}

enum Probe {
    Alive,
    /// 로그인 칸이 보이거나 표지가 없다.
    Dead,
    /// 가리지 못했다(로그인해 보면 안다).
    Unsure(&'static str),
    Busy,
    Failed(String),
}

/// 로그인 페이지를 열어 로그인이 살아 있는지 본다(아무것도 넣지 않는다).
async fn probe(browser: &dyn Browser, site: &SiteProfile) -> Probe {
    let view = match browser.open(&site.login.url, Some(site)).await {
        Ok(view) => view,
        Err(BrowserError::Busy) => return Probe::Busy,
        Err(e) => return Probe::Failed(crate::mask::global().mask(&e.to_string())),
    };
    let Ok(arrived) = Url::parse(&view.url) else {
        return Probe::Failed("도착한 주소를 읽지 못함".into());
    };
    if !site.allows(&arrived) {
        return Probe::Unsure("로그인 페이지가 영역 밖으로 넘어감");
    }
    if view.login_form {
        return Probe::Dead;
    }
    let at_login = site.is_login_path(&arrived);
    match &site.login.marker_cookie {
        Some(marker) => match browser.cookie_names(&view.url).await {
            Ok(names) if !names.contains(marker) => Probe::Dead,
            // 표지는 있는데 로그인 주소에 그대로 있다: 서버 쪽에서 끝난 세션의 쿠키가 남았을 수 있다.
            Ok(_) if at_login => Probe::Unsure("표지는 있지만 로그인 주소에 그대로 있음"),
            Ok(_) => Probe::Alive,
            Err(_) => Probe::Unsure("표지를 읽지 못함"),
        },
        None if at_login => Probe::Unsure("로그인 주소에 그대로 있고 확인할 표지가 없음"),
        None => Probe::Alive,
    }
}

/// 이 계정이 밤에 코드 단계에 닿았던 적이 있다고 적혀 있는가(표시가 `CODE_MARK_DAYS`일 안의 것).
fn code_marked(store: &Arc<Mutex<Store>>, id: &str, now: DateTime<Utc>) -> bool {
    store
        .lock()
        .expect("store lock")
        .setting(&format!("{NIGHT_CODE_KEY}{id}"))
        .ok()
        .flatten()
        .and_then(|v| DateTime::parse_from_rfc3339(&v).ok())
        .is_some_and(|at| now.signed_duration_since(at) < chrono::Duration::days(CODE_MARK_DAYS))
}

fn cut(text: &str) -> String {
    crate::mask::global().mask(text).chars().take(160).collect()
}

/// 계정 하나를 본다.
async fn check_one(
    logins: &SiteLogins,
    store: &Arc<Mutex<Store>>,
    kept: &Kept,
    grant: &SiteGrant,
) -> (SessionCheck, String) {
    let id = &kept.account.id;
    let before = &kept.account;
    let last = store
        .lock()
        .expect("store lock")
        .site_session(id)
        .ok()
        .flatten();
    let why_dead = match probe(logins.browser().as_ref(), &kept.site).await {
        Probe::Alive => {
            if before.state != SessionState::Ok {
                let _ = store.lock().expect("store lock").set_site_account_state(
                    id,
                    SessionState::Ok,
                    "밤의 로그인 점검에서 확인함",
                    false,
                    Utc::now(),
                );
            }
            return (SessionCheck::Alive, String::new());
        }
        Probe::Busy => {
            return (SessionCheck::Skipped, "브라우저가 다른 일로 바빴음".into());
        }
        Probe::Failed(e) => return (SessionCheck::Failed, cut(&e)),
        Probe::Dead => None,
        Probe::Unsure(why) => Some(why),
    };
    // 다시 로그인해도 되는가.
    let rejected_before = last.as_ref().is_some_and(|l| {
        l.check == SessionCheck::Rejected
            && l.checked_at
                .is_some_and(|at| before.last_login_at.is_none_or(|login| login < at))
    });
    // 코드 단계에 닿았던 계정이고 지금도 자동 수단이 없으면 밤에는 다시 로그인하지 않는다(자동 수단이 생기면 시도한다).
    let code_held = code_marked(store, id, Utc::now()) && !logins.has_auto_factor(&kept.site);
    let via_hold = logins.via_hold(id);
    let hold = if !grant.login {
        Some("위임이 로그인을 허용하지 않음")
    } else if !logins.has_saved(id) {
        Some("저장된 로그인이 없음")
    } else if before.state == SessionState::NeedsHuman {
        Some("사람이 풀어야 하는 단계가 남아 있음")
    } else if let Some(why) = via_hold.as_deref() {
        // 다른 계정으로 로그인하는 계정(결정 0080 C4): 그 회사 계정이 "사람 필요"면 보류한다.
        Some(why)
    } else if rejected_before {
        Some("지난 점검에서 저장된 로그인이 거절됨(사람이 다시 로그인할 때까지 시도하지 않음)")
    } else if code_held {
        Some(CODE_HOLD)
    } else {
        None
    };
    if let Some(hold) = hold {
        return match why_dead {
            // 가리지 못했고 로그인해 볼 수도 없다: 상태를 바꾸지 않는다.
            Some(unsure) => (SessionCheck::Skipped, format!("{unsure}. {hold}")),
            None => {
                if matches!(before.state, SessionState::Ok | SessionState::Unknown) {
                    let _ = store.lock().expect("store lock").set_site_account_state(
                        id,
                        SessionState::Expired,
                        "밤의 로그인 점검에서 풀린 것을 봄",
                        false,
                        Utc::now(),
                    );
                }
                let check = if rejected_before {
                    SessionCheck::Rejected
                } else if before.state == SessionState::NeedsHuman
                    || hold == CODE_HOLD
                    || via_hold.as_deref() == Some(hold)
                {
                    SessionCheck::NeedsHuman
                } else {
                    SessionCheck::Expired
                };
                (check, hold.to_owned())
            }
        };
    }
    let got = quietly(logins.login_delegated(id, BY)).await;
    let after = store
        .lock()
        .expect("store lock")
        .site_account(id)
        .ok()
        .flatten();
    let after_state = after.as_ref().map_or(before.state, |a| a.state);
    match got {
        Ok(SavedLogin::LoggedIn(_)) => {
            let relogged = after
                .as_ref()
                .is_some_and(|a| a.last_login_at != before.last_login_at);
            if relogged {
                (SessionCheck::Relogin, String::new())
            } else {
                (SessionCheck::Alive, String::new())
            }
        }
        Ok(SavedLogin::NeedsCode(_)) => {
            // 자동 수단이 없는 계정이 코드 단계에 닿았다(사이트가 코드를 보냈을 것이다): 다음부터 밤에는 다시 넣지 않는다.
            let now = Utc::now();
            let _ = store.lock().expect("store lock").set_setting(
                &format!("{NIGHT_CODE_KEY}{id}"),
                &now.to_rfc3339(),
                now,
            );
            (SessionCheck::NeedsHuman, "인증 코드가 필요함".to_owned())
        }
        // 다른 기기의 승인(결정 0080 C4): 밤에는 기다리지 않으므로 대개 오지 않는다. 오면 사람 필요로 본다.
        Ok(SavedLogin::Waiting(_)) => (
            SessionCheck::NeedsHuman,
            super::logins::waiting::APPROVAL_NOTE.to_owned(),
        ),
        Err(e) if after_state == SessionState::NeedsHuman => (
            SessionCheck::NeedsHuman,
            after
                .map(|a| a.state_note)
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| cut(&e)),
        ),
        Err(e)
            if after_state == SessionState::Expired
                && e.starts_with("사이트가 받지 않았습니다") =>
        {
            (SessionCheck::Rejected, cut(&e))
        }
        Err(e) => (SessionCheck::Failed, cut(&e)),
    }
}

/// 위임한 계정을 차례로 본다. 결과는 계정마다 저장소에 적고, 한 줄 요약을 활동 기록에 남긴다.
pub async fn run(logins: &SiteLogins, store: &Arc<Mutex<Store>>) -> Report {
    let mut report = Report::default();
    if !enabled(&store.lock().expect("store lock")) {
        report.skipped = Some("꺼져 있음".into());
        return report;
    }
    if logins.held_by_human() {
        report.skipped = Some("사람이 브라우저를 쓰는 중".into());
        return report;
    }
    let now = Utc::now();
    let targets: Vec<(Kept, SiteGrant)> = {
        let accounts = logins.kept_accounts();
        let store = store.lock().expect("store lock");
        accounts
            .into_iter()
            .filter_map(|k| grant_of(&store, &k.site, now).map(|g| (k, g)))
            .collect()
    };
    for (kept, grant) in &targets {
        // 도는 사이에 사람이 브라우저를 넘겨받았으면 비킨다.
        let (check, note) = if logins.held_by_human() {
            (
                SessionCheck::Skipped,
                "사람이 브라우저를 쓰는 중".to_owned(),
            )
        } else {
            check_one(logins, store, kept, grant).await
        };
        let _ = store.lock().expect("store lock").note_site_check(
            &kept.account.id,
            check,
            &note,
            Utc::now(),
        );
        report.lines.push(Line {
            account: kept.account.id.clone(),
            name: kept.site.name.clone(),
            check,
            note,
        });
    }
    if !targets.is_empty()
        && let Some(stash) = logins.stash()
    {
        report.stashed = stash.save_all().await;
    }
    let _ = store.lock().expect("store lock").add_activity(
        "login_check",
        &crate::mask::global().mask(&report.summary()),
        None,
        Utc::now(),
    );
    report
}

/// 밤에 하루 한 번, 때가 됐으면 돌린다(유휴 시간 준비와 같은 시간대). 돌렸으면 결과.
pub async fn run_if_due(
    logins: &SiteLogins,
    store: &Arc<Mutex<Store>>,
    tz: chrono_tz::Tz,
    now: DateTime<Utc>,
) -> Option<Report> {
    use chrono::Timelike as _;
    let local = now.with_timezone(&tz);
    let today = local.format("%Y-%m-%d").to_string();
    {
        let store = store.lock().expect("store lock");
        if !enabled(&store)
            || !(NIGHT_FROM_HOUR..NIGHT_UNTIL_HOUR).contains(&local.hour())
            || store.setting(NIGHT_DATE_KEY).ok().flatten().as_deref() == Some(&today)
            // 자율을 멈췄으면 사람 없는 재로그인도 하지 않는다(결정 0078). 예산은 상관없다: 모델을 쓰지 않는다.
            || crate::bounds::paused(&store)
        {
            return None;
        }
    }
    let report = run(logins, store).await;
    // 사람이 브라우저를 쓰고 있어 통째로 건너뛰었으면 그날 표시를 하지 않는다(시간대 안에서 다시 본다).
    if report.skipped.is_none() {
        let _ = store
            .lock()
            .expect("store lock")
            .set_setting(NIGHT_DATE_KEY, &today, now);
    }
    Some(report)
}

/// 꿈의 "내일 준비" 단계(결정 0079 B4)가 부른다: [`run_if_due`]에서 시간대(02~06시) 검사만 뺐다. 꺼짐·오늘 이미
/// 함·자율 멈춤이면 돌리지 않고 그 까닭을 준다. 날짜 도장과 사람을 깨우지 않는 것은 그대로다.
pub async fn run_for_dream(
    logins: &SiteLogins,
    store: &Arc<Mutex<Store>>,
    tz: chrono_tz::Tz,
    now: DateTime<Utc>,
) -> Result<Report, &'static str> {
    let today = now.with_timezone(&tz).format("%Y-%m-%d").to_string();
    {
        let store = store.lock().expect("store lock");
        if !enabled(&store) {
            return Err("꺼져 있음");
        }
        if store.setting(NIGHT_DATE_KEY).ok().flatten().as_deref() == Some(&today) {
            return Err("오늘 이미 함");
        }
        if crate::bounds::paused(&store) {
            return Err("자율을 멈춤");
        }
    }
    let report = run(logins, store).await;
    if report.skipped.is_none() {
        let _ = store
            .lock()
            .expect("store lock")
            .set_setting(NIGHT_DATE_KEY, &today, now);
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering;

    use chrono::TimeZone as _;
    use lucia_store::NewSiteAccount;
    use tokio::sync::mpsc;

    use super::super::fake::{FakeBrowser, FakeNotifier, FakeSecrets};
    use super::super::logins::LoginsConfig;
    use super::super::stash::testing::{FakeSession, Jar, MemVault, cookie};
    use super::super::stash::{Stash, secret_name};
    use super::*;
    use crate::browser::LoginResult;

    const PASSWORD: &str = "p4ssw0rd-night-0001";

    struct Setup {
        logins: Arc<SiteLogins>,
        browser: Arc<FakeBrowser>,
        notes: Arc<FakeNotifier>,
        posts: mpsc::UnboundedReceiver<String>,
        store: Arc<Mutex<Store>>,
    }

    /// 계정 하나(lms.example.org, 표지 `sid`, 로그인됨, 저장된 로그인 있음)와 그 호스트의 위임.
    async fn setup(grant_login: bool) -> Setup {
        let store = Arc::new(Mutex::new(Store::open_in_memory().unwrap()));
        let browser = Arc::new(FakeBrowser::default());
        let secrets = Arc::new(FakeSecrets::default());
        let notes = Arc::new(FakeNotifier::default());
        let (tx, rx) = mpsc::unbounded_channel();
        let logins = Arc::new(SiteLogins::new(
            browser.clone(),
            secrets.clone(),
            store.clone(),
            notes.clone(),
            Some(tx),
            crate::browser::sites::builtin(),
            LoginsConfig {
                form_base: "http://192.168.0.2:8780/".into(),
                input_ttl: chrono::Duration::minutes(10),
                approval_ttl: chrono::Duration::minutes(30),
            },
        ));
        {
            let s = store.lock().unwrap();
            let now = Utc::now();
            s.ensure_site_account(
                &NewSiteAccount {
                    id: "lms.example.org",
                    site: "lms.example.org",
                    login_url: Some("https://lms.example.org/login"),
                    credential: "site-lms-example-org-00000000",
                },
                now,
            )
            .unwrap();
            s.set_site_account_username("lms.example.org", Some("me"), now)
                .unwrap();
            s.set_site_account_marker("lms.example.org", Some("sid"), now)
                .unwrap();
            s.set_site_account_state("lms.example.org", SessionState::Ok, "", true, now)
                .unwrap();
            s.grant_site(
                &lucia_store::NewSiteGrant {
                    id: "g-lms",
                    host: "lms.example.org",
                    login: grant_login,
                    actions: false,
                    purpose: "시험",
                    origin: "chat",
                    expires_at: None,
                },
                now,
            )
            .unwrap();
        }
        use crate::browser::logins::SecretStore as _;
        secrets
            .write(
                "site-lms-example-org-00000000",
                &serde_json::json!({ "password": PASSWORD }).to_string(),
            )
            .await
            .unwrap();
        Setup {
            logins,
            browser,
            notes,
            posts: rx,
            store,
        }
    }

    fn page(url: &str, login_form: bool) -> Result<crate::browser::PageView, BrowserError> {
        let mut view = FakeBrowser::page("본문", login_form);
        view.url = url.into();
        Ok(view)
    }

    fn session(s: &Setup) -> lucia_store::SiteSession {
        s.store
            .lock()
            .unwrap()
            .site_session("lms.example.org")
            .unwrap()
            .unwrap()
    }

    fn account(s: &Setup) -> lucia_store::SiteAccount {
        s.store
            .lock()
            .unwrap()
            .site_account("lms.example.org")
            .unwrap()
            .unwrap()
    }

    fn calls(s: &Setup, kind: &str) -> usize {
        s.browser
            .calls
            .lock()
            .unwrap()
            .iter()
            .filter(|(k, _)| k == kind)
            .count()
    }

    #[tokio::test]
    async fn live_sessions_are_left_alone_and_recorded() {
        let s = setup(true).await;
        // 로그인 주소를 열었더니 안쪽으로 넘어갔고 표지가 있다.
        s.browser
            .pages
            .lock()
            .unwrap()
            .push_back(page("https://lms.example.org/home", false));
        s.browser
            .names
            .lock()
            .unwrap()
            .push_back(vec!["sid".into()]);
        let report = run(&s.logins, &s.store).await;
        assert_eq!(report.lines.len(), 1);
        assert_eq!(report.lines[0].check, SessionCheck::Alive);
        assert_eq!(report.summary(), "밤의 로그인 점검: 살아 있음 1곳");
        assert_eq!(calls(&s, "login"), 0, "살아 있으면 아무것도 넣지 않는다");
        assert_eq!(
            s.browser.calls.lock().unwrap()[0],
            (
                "open".to_owned(),
                "https://lms.example.org/login".to_owned()
            )
        );
        assert_eq!(session(&s).check, SessionCheck::Alive);
        assert_eq!(account(&s).state, SessionState::Ok);
        let activity = s.store.lock().unwrap().recent_activity(10).unwrap();
        assert!(activity.iter().any(|a| a.kind == "login_check"));
        assert!(s.notes.0.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn expired_sessions_log_in_again_when_the_grant_allows() {
        let mut s = setup(true).await;
        s.browser
            .pages
            .lock()
            .unwrap()
            .push_back(page("https://lms.example.org/login", true));
        let before = account(&s).last_login_at;
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        let report = run(&s.logins, &s.store).await;
        assert_eq!(report.lines[0].check, SessionCheck::Relogin);
        assert_eq!(calls(&s, "login"), 1);
        assert_eq!(s.browser.passwords.lock().unwrap().as_slice(), [PASSWORD]);
        assert_ne!(account(&s).last_login_at, before);
        assert_eq!(account(&s).state, SessionState::Ok);
        assert_eq!(report.summary(), "밤의 로그인 점검: 다시 로그인함 1곳");
        // 비밀번호는 점검 결과에도 활동 기록에도 없다.
        let all = format!(
            "{:?}{:?}{:?}",
            report,
            session(&s),
            s.store.lock().unwrap().recent_activity(20).unwrap()
        );
        assert!(!all.contains(PASSWORD));
        assert!(s.posts.try_recv().is_err(), "카드를 올리지 않는다");
    }

    #[tokio::test]
    async fn without_login_permission_an_expired_session_is_only_marked() {
        let s = setup(false).await;
        s.browser
            .pages
            .lock()
            .unwrap()
            .push_back(page("https://lms.example.org/login", true));
        let report = run(&s.logins, &s.store).await;
        assert_eq!(report.lines[0].check, SessionCheck::Expired);
        assert_eq!(report.lines[0].note, "위임이 로그인을 허용하지 않음");
        assert_eq!(calls(&s, "login"), 0);
        assert_eq!(account(&s).state, SessionState::Expired);
        // 표지가 없어진 것도 풀린 것이다(로그인 칸이 보이지 않아도).
        let s = setup(false).await;
        s.browser
            .pages
            .lock()
            .unwrap()
            .push_back(page("https://lms.example.org/home", false));
        s.browser
            .names
            .lock()
            .unwrap()
            .push_back(vec!["other".into()]);
        let report = run(&s.logins, &s.store).await;
        assert_eq!(report.lines[0].check, SessionCheck::Expired);
        // 가리지 못했으면(로그인 주소에 그대로, 표지는 있음) 상태를 바꾸지 않는다.
        let s = setup(false).await;
        s.browser
            .pages
            .lock()
            .unwrap()
            .push_back(page("https://lms.example.org/login", false));
        s.browser
            .names
            .lock()
            .unwrap()
            .push_back(vec!["sid".into()]);
        let report = run(&s.logins, &s.store).await;
        assert_eq!(report.lines[0].check, SessionCheck::Skipped);
        assert_eq!(account(&s).state, SessionState::Ok);
    }

    #[tokio::test]
    async fn the_night_check_never_wakes_a_person() {
        // 인증 코드가 필요하다: 코드 카드를 올리지 않고 "사람 필요"로 남긴다.
        let mut s = setup(true).await;
        s.browser
            .pages
            .lock()
            .unwrap()
            .push_back(page("https://lms.example.org/login", true));
        s.browser
            .logins
            .lock()
            .unwrap()
            .push_back(Ok(LoginResult::NeedsCode {
                hint: "문자".into(),
            }));
        let report = run(&s.logins, &s.store).await;
        assert_eq!(report.lines[0].check, SessionCheck::NeedsHuman);
        assert_eq!(account(&s).state, SessionState::NeedsHuman);
        assert!(
            !s.logins.code_pending(),
            "코드를 기다리며 브라우저를 붙잡지 않는다"
        );
        assert!(s.posts.try_recv().is_err());
        assert!(s.notes.0.lock().unwrap().is_empty());
        assert_eq!(report.needs_human(), ["lms.example.org"]);
        assert!(report.summary().contains("사람이 풀 곳: lms.example.org"));

        // 다음 밤: 사람이 풀 단계가 남아 있으면 다시 넣어 보지 않는다.
        s.browser
            .pages
            .lock()
            .unwrap()
            .push_back(page("https://lms.example.org/login", true));
        let report = run(&s.logins, &s.store).await;
        assert_eq!(report.lines[0].check, SessionCheck::NeedsHuman);
        assert_eq!(calls(&s, "login"), 1, "한 번만 넣었다");

        // 사람 확인(캡차 등): 넘겨받기 알림을 보내지 않는다.
        let mut s = setup(true).await;
        s.browser
            .pages
            .lock()
            .unwrap()
            .push_back(page("https://lms.example.org/login", true));
        s.browser
            .logins
            .lock()
            .unwrap()
            .push_back(Ok(LoginResult::NeedsHuman {
                why: "추가 보안 확인".into(),
            }));
        s.browser.names.lock().unwrap().push_back(vec![]);
        let report = run(&s.logins, &s.store).await;
        assert_eq!(report.lines[0].check, SessionCheck::NeedsHuman);
        assert_eq!(report.lines[0].note, "추가 보안 확인");
        assert!(s.notes.0.lock().unwrap().is_empty());
        assert!(s.posts.try_recv().is_err());
    }

    #[tokio::test]
    async fn a_night_login_that_leaves_the_realm_raises_no_card() {
        // 로그인이 영역 밖의 호스트로 넘어갔다: 영역 확인 카드를 올리지 않고(방해 금지 시간이 없어도) "사람 필요"로 남긴다.
        let mut s = setup(true).await;
        s.browser
            .pages
            .lock()
            .unwrap()
            .push_back(page("https://lms.example.org/login", true));
        s.browser
            .logins
            .lock()
            .unwrap()
            .push_back(Ok(LoginResult::Elsewhere {
                host: "sso.example.net".into(),
            }));
        let report = run(&s.logins, &s.store).await;
        assert_eq!(report.lines[0].check, SessionCheck::NeedsHuman);
        assert_eq!(account(&s).state, SessionState::NeedsHuman);
        assert!(
            account(&s).state_note.contains("밤에는 묻지 않음"),
            "{}",
            account(&s).state_note
        );
        assert_eq!(approvals(&s), 0, "밤에는 영역 확인 카드를 올리지 않는다");
        assert!(s.posts.try_recv().is_err());
        assert!(s.notes.0.lock().unwrap().is_empty());
        assert_eq!(report.needs_human(), ["lms.example.org"]);
        // 아침 묶음이 그 계정을 싣는다.
        let items = crate::morning::login_needs(&s.store.lock().unwrap());
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].key, "login:lms.example.org");
    }

    #[tokio::test]
    async fn a_rejected_saved_login_is_not_retried_every_night() {
        let mut s = setup(true).await;
        s.browser
            .pages
            .lock()
            .unwrap()
            .push_back(page("https://lms.example.org/login", true));
        s.browser
            .logins
            .lock()
            .unwrap()
            .push_back(Ok(LoginResult::Rejected("비밀번호가 틀렸습니다".into())));
        let report = run(&s.logins, &s.store).await;
        assert_eq!(report.lines[0].check, SessionCheck::Rejected);
        assert_eq!(account(&s).state, SessionState::Expired);
        assert!(
            s.notes.0.lock().unwrap().is_empty(),
            "밤에는 다시 넣어 달라고 청하지 않는다"
        );
        assert!(s.posts.try_recv().is_err());
        // 다음 밤: 다시 넣어 보지 않는다.
        s.browser
            .pages
            .lock()
            .unwrap()
            .push_back(page("https://lms.example.org/login", true));
        let report = run(&s.logins, &s.store).await;
        assert_eq!(report.lines[0].check, SessionCheck::Rejected);
        assert_eq!(calls(&s, "login"), 1);
        // 사람이 다시 로그인한 뒤에 또 풀리면 그때는 시도한다.
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        s.store
            .lock()
            .unwrap()
            .set_site_account_state("lms.example.org", SessionState::Ok, "", true, Utc::now())
            .unwrap();
        s.browser
            .pages
            .lock()
            .unwrap()
            .push_back(page("https://lms.example.org/login", true));
        let report = run(&s.logins, &s.store).await;
        assert_eq!(report.lines[0].check, SessionCheck::Relogin);
        assert_eq!(calls(&s, "login"), 2);
    }

    #[tokio::test]
    async fn accounts_without_a_grant_are_not_visited_and_humans_come_first() {
        let s = setup(true).await;
        s.store
            .lock()
            .unwrap()
            .revoke_site_grant("g-lms", Utc::now())
            .unwrap();
        let report = run(&s.logins, &s.store).await;
        assert!(report.lines.is_empty());
        assert_eq!(calls(&s, "open"), 0, "위임이 없는 곳은 열지 않는다");
        assert_eq!(report.summary(), "밤의 로그인 점검: 위임한 계정이 없음");
        // 사람이 브라우저를 넘겨받아 쓰는 중이면 통째로 비킨다.
        let s = setup(true).await;
        s.logins.set_handover(true);
        let report = run(&s.logins, &s.store).await;
        assert_eq!(report.skipped.as_deref(), Some("사람이 브라우저를 쓰는 중"));
        assert_eq!(calls(&s, "open"), 0);
        // 꺼 두면 하지 않는다.
        let s = setup(true).await;
        s.store
            .lock()
            .unwrap()
            .set_setting(NIGHT_KEY, "off", Utc::now())
            .unwrap();
        assert_eq!(
            run(&s.logins, &s.store).await.skipped.as_deref(),
            Some("꺼져 있음")
        );
        // 브라우저가 바쁘거나 열지 못하면 그 계정만 넘어간다(상태는 그대로).
        let s = setup(true).await;
        s.browser
            .pages
            .lock()
            .unwrap()
            .push_back(Err(BrowserError::Busy));
        let report = run(&s.logins, &s.store).await;
        assert_eq!(report.lines[0].check, SessionCheck::Skipped);
        s.browser
            .pages
            .lock()
            .unwrap()
            .push_back(Err(BrowserError::Unavailable("샌드박스가 없다".into())));
        let report = run(&s.logins, &s.store).await;
        assert_eq!(report.lines[0].check, SessionCheck::Failed);
        assert_eq!(account(&s).state, SessionState::Ok);
    }

    #[tokio::test]
    async fn the_check_runs_once_a_night_inside_its_hours_and_stashes_after() {
        let s = setup(true).await;
        // 갈무리를 건다: 점검 끝에 살아 있는 계정의 쿠키를 갈무리한다.
        let jar = Jar::with(vec![cookie(
            "sid",
            "night-session-value-0002",
            "lms.example.org",
            true,
        )]);
        let vault = Arc::new(MemVault::default());
        let stash = Stash::new(FakeSession::new(jar), vault.clone(), s.store.clone(), {
            let logins = Arc::downgrade(&s.logins);
            move || {
                logins
                    .upgrade()
                    .map(|l| l.kept_accounts())
                    .unwrap_or_default()
            }
        });
        s.logins.set_stash(stash);
        let tz = chrono_tz::Asia::Seoul;
        let at = |h: u32| {
            tz.with_ymd_and_hms(2026, 12, 4, h, 10, 0)
                .unwrap()
                .with_timezone(&Utc)
        };
        let alive = || {
            s.browser
                .pages
                .lock()
                .unwrap()
                .push_back(page("https://lms.example.org/home", false));
        };
        s.browser
            .names
            .lock()
            .unwrap()
            .push_back(vec!["sid".into()]);
        // 낮에는 하지 않는다.
        assert!(run_if_due(&s.logins, &s.store, tz, at(14)).await.is_none());
        // 자율을 멈췄으면 하지 않는다.
        s.store
            .lock()
            .unwrap()
            .set_setting(crate::bounds::PAUSED_KEY, "on", Utc::now())
            .unwrap();
        let paused = crate::bounds::paused(&s.store.lock().unwrap());
        if paused {
            assert!(run_if_due(&s.logins, &s.store, tz, at(3)).await.is_none());
        }
        s.store
            .lock()
            .unwrap()
            .delete_setting(crate::bounds::PAUSED_KEY)
            .unwrap();
        // 밤에 한 번 한다.
        alive();
        let report = run_if_due(&s.logins, &s.store, tz, at(3)).await.unwrap();
        assert_eq!(report.lines[0].check, SessionCheck::Alive);
        assert_eq!(report.stashed, 1);
        assert!(
            vault
                .values
                .lock()
                .unwrap()
                .contains_key(&secret_name("site-lms-example-org-00000000"))
        );
        assert_eq!(calls(&s, "open"), 1);
        // 같은 밤에 다시 하지 않는다.
        assert!(run_if_due(&s.logins, &s.store, tz, at(4)).await.is_none());
        assert_eq!(calls(&s, "open"), 1);
        // 사람이 브라우저를 쓰고 있어 건너뛴 밤은 표시하지 않는다: 같은 밤에 다시 본다.
        let next = |h: u32| {
            tz.with_ymd_and_hms(2026, 12, 5, h, 10, 0)
                .unwrap()
                .with_timezone(&Utc)
        };
        s.logins.set_handover(true);
        assert!(
            run_if_due(&s.logins, &s.store, tz, next(2))
                .await
                .unwrap()
                .skipped
                .is_some()
        );
        s.logins.set_handover(false);
        alive();
        assert!(
            run_if_due(&s.logins, &s.store, tz, next(3))
                .await
                .unwrap()
                .skipped
                .is_none()
        );
        assert_eq!(calls(&s, "open"), 2);
        let _ = Ordering::SeqCst;
    }

    fn approvals(s: &Setup) -> usize {
        s.store.lock().unwrap().recent_approvals(50).unwrap().len()
    }

    fn code_mark(s: &Setup) -> Option<String> {
        s.store
            .lock()
            .unwrap()
            .setting(&format!("{NIGHT_CODE_KEY}lms.example.org"))
            .unwrap()
    }

    fn push_needs_code(s: &Setup) {
        s.browser
            .logins
            .lock()
            .unwrap()
            .push_back(Ok(LoginResult::NeedsCode {
                hint: "문자".into(),
            }));
    }

    async fn human_logs_in_again(s: &Setup) {
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        s.store
            .lock()
            .unwrap()
            .set_site_account_state("lms.example.org", SessionState::Ok, "", true, Utc::now())
            .unwrap();
    }

    #[tokio::test]
    async fn an_account_without_auto_factors_is_not_logged_in_again_after_reaching_the_code_step() {
        let mut s = setup(true).await;
        s.browser
            .pages
            .lock()
            .unwrap()
            .push_back(page("https://lms.example.org/login", true));
        push_needs_code(&s);
        let report = run(&s.logins, &s.store).await;
        assert_eq!(report.lines[0].check, SessionCheck::NeedsHuman);
        assert_eq!(account(&s).state, SessionState::NeedsHuman);
        assert_eq!(approvals(&s), 0, "밤에는 코드 카드를 올리지 않는다");
        assert!(s.notes.0.lock().unwrap().is_empty());
        assert!(s.posts.try_recv().is_err());
        let mark = code_mark(&s).expect("코드 단계에 닿았다는 표시");
        assert!(DateTime::parse_from_rfc3339(&mark).is_ok(), "{mark}");
        assert_eq!(calls(&s, "login"), 1);

        // 사람이 다시 로그인해 둔 뒤 또 풀린 밤: 사이트가 또 코드를 보내지 않게 로그인하지 않는다.
        human_logs_in_again(&s).await;
        s.browser
            .pages
            .lock()
            .unwrap()
            .push_back(page("https://lms.example.org/login", true));
        let report = run(&s.logins, &s.store).await;
        assert_eq!(calls(&s, "login"), 1, "다시 로그인을 시도하지 않는다");
        assert_eq!(report.lines[0].check, SessionCheck::NeedsHuman);
        assert_eq!(report.lines[0].note, CODE_HOLD);
        assert_eq!(report.needs_human(), ["lms.example.org"]);
        assert_eq!(approvals(&s), 0);
        assert!(s.notes.0.lock().unwrap().is_empty());
        assert!(s.posts.try_recv().is_err());

        // 가리지 못한 밤(로그인 주소에 그대로, 표지는 있음)은 상태를 바꾸지 않고 건너뛴다.
        human_logs_in_again(&s).await;
        s.browser
            .pages
            .lock()
            .unwrap()
            .push_back(page("https://lms.example.org/login", false));
        s.browser
            .names
            .lock()
            .unwrap()
            .push_back(vec!["sid".into()]);
        let report = run(&s.logins, &s.store).await;
        assert_eq!(report.lines[0].check, SessionCheck::Skipped);
        assert!(report.lines[0].note.ends_with(CODE_HOLD));
        assert_eq!(account(&s).state, SessionState::Ok);
        assert_eq!(calls(&s, "login"), 1);

        // 자동 수단을 고르면 표시가 있어도 시도한다(메일은 Gmail이 없어 건너뛰고 "사람 필요").
        s.logins
            .set_factors("lms.example.org", "mail", "noreply@example.org")
            .unwrap();
        human_logs_in_again(&s).await;
        s.browser
            .pages
            .lock()
            .unwrap()
            .push_back(page("https://lms.example.org/login", true));
        push_needs_code(&s);
        let report = run(&s.logins, &s.store).await;
        assert_eq!(calls(&s, "login"), 2, "자동 수단이 있으면 시도한다");
        assert_eq!(report.lines[0].check, SessionCheck::NeedsHuman);
        assert_ne!(report.lines[0].note, CODE_HOLD);
        assert_eq!(approvals(&s), 0);
        assert!(s.notes.0.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn the_code_step_mark_expires_after_ninety_days() {
        let s = setup(true).await;
        let key = format!("{NIGHT_CODE_KEY}lms.example.org");
        let set = |days: i64| {
            let at = Utc::now() - chrono::Duration::days(days);
            s.store
                .lock()
                .unwrap()
                .set_setting(&key, &at.to_rfc3339(), Utc::now())
                .unwrap();
        };
        // 89일 된 표시는 아직 힘이 있다.
        set(89);
        s.browser
            .pages
            .lock()
            .unwrap()
            .push_back(page("https://lms.example.org/login", true));
        let report = run(&s.logins, &s.store).await;
        assert_eq!(report.lines[0].note, CODE_HOLD);
        assert_eq!(calls(&s, "login"), 0);
        // 91일 된 표시는 힘이 없다: 다시 로그인한다.
        set(91);
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        s.browser
            .pages
            .lock()
            .unwrap()
            .push_back(page("https://lms.example.org/login", true));
        let report = run(&s.logins, &s.store).await;
        assert_eq!(report.lines[0].check, SessionCheck::Relogin);
        assert_eq!(calls(&s, "login"), 1);
        // 고치지 못할 글이 적혀 있어도 막지 않는다.
        s.store
            .lock()
            .unwrap()
            .set_setting(&key, "엉망", Utc::now())
            .unwrap();
        s.browser
            .pages
            .lock()
            .unwrap()
            .push_back(page("https://lms.example.org/login", true));
        let report = run(&s.logins, &s.store).await;
        assert_eq!(calls(&s, "login"), 2);
        assert_ne!(report.lines[0].note, CODE_HOLD);
    }

    #[tokio::test]
    async fn a_chosen_factor_that_cannot_pass_at_night_leaves_no_card_and_no_mark() {
        let mut s = setup(true).await;
        // TOTP를 골랐지만 비밀이 들어 있지 않다: 건너뛰고, 카드도 알림도 없이 "사람 필요".
        s.logins.set_factors("lms.example.org", "totp", "").unwrap();
        s.browser
            .pages
            .lock()
            .unwrap()
            .push_back(page("https://lms.example.org/login", true));
        push_needs_code(&s);
        let report = run(&s.logins, &s.store).await;
        assert_eq!(report.lines[0].check, SessionCheck::NeedsHuman);
        assert!(
            report.lines[0]
                .note
                .contains("2단계 인증을 자동 수단으로 넘지 못함"),
            "{}",
            report.lines[0].note
        );
        assert_eq!(account(&s).state, SessionState::NeedsHuman);
        assert_eq!(approvals(&s), 0, "승인 카드가 없다");
        assert!(s.notes.0.lock().unwrap().is_empty(), "알림이 없다");
        assert!(s.posts.try_recv().is_err());
        assert!(!s.logins.code_pending());
        assert_eq!(code_mark(&s), None, "수단을 고른 계정은 표시하지 않는다");
        assert_eq!(calls(&s, "code"), 0, "넣을 코드가 없었다");
    }

    #[tokio::test]
    async fn a_recipe_that_did_not_fit_fails_the_night_and_is_tried_again() {
        let s = setup(true).await;
        s.browser
            .pages
            .lock()
            .unwrap()
            .push_back(page("https://lms.example.org/login", true));
        s.browser
            .logins
            .lock()
            .unwrap()
            .push_back(Ok(LoginResult::RecipeFailed {
                step: 0,
                why: "로그인 칸이 없다".into(),
            }));
        let report = run(&s.logins, &s.store).await;
        assert_eq!(report.lines[0].check, SessionCheck::Failed);
        assert_ne!(report.lines[0].check, SessionCheck::Rejected);
        assert!(
            report.lines[0].note.contains("레시피가 맞지 않았다"),
            "{}",
            report.lines[0].note
        );
        assert_eq!(session(&s).check, SessionCheck::Failed);
        assert_eq!(account(&s).state, SessionState::Ok);
        assert_eq!(code_mark(&s), None);
        // 다음 밤: 거절이 아니므로 다시 시도한다.
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        s.browser
            .pages
            .lock()
            .unwrap()
            .push_back(page("https://lms.example.org/login", true));
        let report = run(&s.logins, &s.store).await;
        assert_eq!(calls(&s, "login"), 2, "다음 밤에 다시 시도한다");
        assert_eq!(report.lines[0].check, SessionCheck::Relogin);
    }

    #[tokio::test]
    async fn forgetting_an_account_drops_its_stash() {
        let s = setup(true).await;
        let jar = Jar::with(vec![cookie(
            "sid",
            "night-session-value-0003",
            "lms.example.org",
            true,
        )]);
        let vault = Arc::new(MemVault::default());
        let stash = Stash::new(FakeSession::new(jar), vault.clone(), s.store.clone(), {
            let logins = Arc::downgrade(&s.logins);
            move || {
                logins
                    .upgrade()
                    .map(|l| l.kept_accounts())
                    .unwrap_or_default()
            }
        });
        s.logins.set_stash(stash.clone());
        assert_eq!(stash.save_all().await, 1);
        assert_eq!(vault.values.lock().unwrap().len(), 1);
        s.logins.forget("lms.example.org").await.unwrap();
        assert!(vault.values.lock().unwrap().is_empty());
        assert!(
            s.store
                .lock()
                .unwrap()
                .site_session("lms.example.org")
                .unwrap()
                .is_none()
        );
        assert!(
            s.store
                .lock()
                .unwrap()
                .site_account("lms.example.org")
                .unwrap()
                .is_none()
        );
    }
}
