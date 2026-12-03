//! 감시가 페이지를 받는 세 방식(결정 0036): 쿠키 없이 HTTP, 로그인 세션을 빌려 HTTP, 브라우저 감시 탭.
//!
//! - **세션 빌려 읽기**: 로그인된 브라우저에서 그 주소로 갈 쿠키만 꺼내(CDP `Network.getCookies`) 데몬이 HTTP로 읽는다.
//!   - 쿠키는 이 메모리에만 둔다. 디스크·로그·저장소에 남기지 않고, 데몬이 다시 뜨면 비어 처음 쓸 때 다시 꺼낸다.
//!   - 쿠키는 그 호스트(위임이 덮는 범위)로만 붙인다. 넘겨주기가 밖으로 가면 붙이지 않는다.
//!   - 응답이 준 쿠키(넘겨주기 칸 포함)는 이 상자만 고친다(브라우저에 되쓰지 않는다). 지우라는 쿠키는 뺀다.
//!   - 브라우저의 사용자 에이전트를 그대로 쓴다.
//! - **브라우저에서 로그인하면 다시 꺼낸다**(결정 0069): 브라우저가 로그인했거나 넘겨받기가 끝나면(로그인 차례가
//!   바뀌면) 다음에 쓸 때 상자를 버리고 다시 꺼낸다.
//! - **다시 받기**(로그인이 풀렸을 때): 브라우저에서 쿠키를 다시 꺼내 지난번에 꺼낸 것과 견주어, 브라우저 쪽이
//!   바뀌었으면 그것을 쓴다. 같으면 위임에 로그인이 있고 저장된 로그인이 있을 때만 브라우저로 다시 로그인한다
//!   (호스트당 6시간에 한 번, 계정 잠금을 피하려고).
//! - **브라우저 읽기**: 대화용 탭과 따로 둔 감시 탭에서 연다. 다른 조작이 브라우저를 쥐고 있으면 그 회차는 건너뛴다.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Duration, Utc};
use lucia_store::Store;

use crate::browser::logins::{SavedLogin, SiteLogins};
use crate::browser::{BoxFut, Browser, BrowserError};
use crate::watch::{Fetch, FetchError, SafeFetch, Via};

/// 같은 호스트에 위임된 로그인을 다시 하는 간격 [제안].
pub const RELOGIN_GAP_HOURS: i64 = 6;

#[derive(Clone, Default)]
struct Jar {
    /// 지금 보내는 쿠키(꺼낸 것에 응답이 준 것을 덮은 것).
    cookies: Vec<(String, String)>,
    /// 브라우저에서 마지막으로 꺼낸 그대로. 다시 받을 때 브라우저 쪽이 바뀌었는지 이것과 견준다.
    exported: Vec<(String, String)>,
    /// 꺼낼 때의 브라우저 로그인 차례([`Browser::session_epoch`]). 다르면 다시 꺼낸다.
    epoch: u64,
    /// 꺼낼 때의 브라우저 조작 차례([`Browser::activity`]). 꺼진 브라우저가 그대로면 다시 꺼내지 않는다.
    activity: u64,
    /// 응답으로 달라진 상자가 실패해 브라우저 것으로 되돌린 상자다(다음 실패는 다시 로그인으로 간다).
    reverted: bool,
    user_agent: String,
}

impl Jar {
    fn header(&self) -> String {
        self.cookies
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("; ")
    }

    /// 응답이 준 쿠키 중 이 호스트로 가는 것을 덮는다(지우라는 것은 뺀다).
    fn merge(&mut self, host: &str, set: &[crate::watch::SetCookie]) {
        for c in set.iter().filter(|c| c.applies_to(host)) {
            self.cookies.retain(|(n, _)| *n != c.name);
            if !c.removed {
                self.cookies.push((c.name.clone(), c.value.clone()));
            }
        }
    }

    /// 브라우저에서 새로 꺼낸 것을 받아들인다(결정 0069). 지난번에 꺼낸 것에 없던 이름·값만 덮는다. 브라우저에서
    /// 빠진 쿠키는 상자에서 빼지 않는다: 다시 뜬 브라우저가 세션 쿠키를 잃었을 때 상자에만 살아 있는 세션을
    /// 버리지 않으려는 것이다. 덮은 것이 있으면 참.
    fn absorb(&mut self, fresh: Jar) -> bool {
        let news: Vec<(String, String)> = fresh
            .exported
            .iter()
            .filter(|c| !self.exported.contains(c))
            .cloned()
            .collect();
        for (k, v) in &news {
            self.cookies.retain(|(n, _)| n != k);
            self.cookies.push((k.clone(), v.clone()));
        }
        self.exported = fresh.exported;
        self.epoch = fresh.epoch;
        self.activity = fresh.activity;
        if !fresh.user_agent.is_empty() {
            self.user_agent = fresh.user_agent;
        }
        if !news.is_empty() {
            self.reverted = false;
        }
        !news.is_empty()
    }
}

pub struct WatchReader {
    plain: Arc<SafeFetch>,
    browser: Option<Arc<dyn Browser>>,
    logins: Option<Arc<SiteLogins>>,
    store: Arc<Mutex<Store>>,
    jars: Mutex<HashMap<String, Jar>>,
    relogins: Mutex<HashMap<String, DateTime<Utc>>>,
}

impl WatchReader {
    pub fn new(
        plain: Arc<SafeFetch>,
        browser: Option<Arc<dyn Browser>>,
        logins: Option<Arc<SiteLogins>>,
        store: Arc<Mutex<Store>>,
    ) -> Self {
        Self {
            plain,
            browser,
            logins,
            store,
            jars: Mutex::default(),
            relogins: Mutex::default(),
        }
    }

    fn host(url: &str) -> Result<String, FetchError> {
        url::Url::parse(url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_ascii_lowercase))
            .ok_or_else(|| FetchError::Other("호스트가 없다".into()))
    }

    /// 브라우저의 로그인 차례(브라우저가 없으면 0).
    fn epoch(&self) -> u64 {
        self.browser.as_ref().map_or(0, |b| b.session_epoch())
    }

    /// 브라우저에서 그 주소의 쿠키를 꺼낸다.
    async fn export(&self, url: &str) -> Result<Jar, FetchError> {
        let browser = self.browser.as_ref().ok_or_else(|| {
            FetchError::Other("브라우저가 꺼져 있어 로그인 세션을 쓸 수 없다".into())
        })?;
        // 꺼내는 사이에 로그인이 끝나면 다음에 한 번 더 꺼내게, 차례를 먼저 읽는다.
        let epoch = browser.session_epoch();
        let got = browser.cookies(url).await.map_err(browser_err)?;
        Ok(Jar {
            exported: got.cookies.clone(),
            cookies: got.cookies,
            epoch,
            activity: got.activity,
            reverted: false,
            user_agent: got.user_agent,
        })
    }

    /// 이 호스트에 보낼 상자. 없으면 꺼낸다. 꺼낸 뒤에 브라우저가 로그인했으면(차례가 바뀌었으면) 다시 꺼내
    /// 새 값만 받아들인다([`Jar::absorb`]). 차례는 브라우저 전체에 하나라 다른 사이트의 로그인에도 오르므로,
    /// 상자에만 살아 있는 세션(브라우저 쪽은 낡거나 잃은)을 버리지 않는다.
    async fn current_jar(&self, host: &str, url: &str) -> Result<Jar, FetchError> {
        let epoch = self.epoch();
        let cached = self.jars.lock().expect("jars lock").get(host).cloned();
        if let Some(j) = &cached
            && j.epoch == epoch
        {
            return Ok(j.clone());
        }
        let fresh = self.export(url).await?;
        let mut jars = self.jars.lock().expect("jars lock");
        match jars.get_mut(host) {
            Some(old) => {
                old.absorb(fresh);
                Ok(old.clone())
            }
            None => {
                jars.insert(host.to_owned(), fresh.clone());
                Ok(fresh)
            }
        }
    }

    async fn read_session(&self, url: &str) -> Result<String, FetchError> {
        let got = self.session_request(url, None).await?;
        Ok(crate::watch::decode_body(&got.bytes, &got.content_type))
    }

    /// 로그인 세션으로 GET. `file_max`가 있으면 파일로 받는다(종류를 가리지 않는다, 결정 0057).
    async fn session_request(
        &self,
        url: &str,
        file_max: Option<u64>,
    ) -> Result<crate::watch::FetchedFile, FetchError> {
        let host = Self::host(url)?;
        let jar = self.current_jar(&host, url).await?;
        // 쿠키는 그 호스트와, 위임이 덮는 호스트로 넘겨질 때만 붙인다(스킴이 내려가면 붙이지 않는다).
        let grant = {
            let store = self.store.lock().expect("store lock");
            crate::delegation::grant_for(&store, &host, Utc::now()).map(|g| g.host)
        };
        let origin = url::Url::parse(url).map_err(|e| FetchError::Other(e.to_string()))?;
        let header = jar.header();
        // 빈 머리도 넘긴다: 앞 넘겨주기 칸이 준 쿠키는 붙여 보낸다(`SafeFetch`가 덮는다).
        let cookie =
            |hop: &url::Url| cookie_allowed(&origin, grant.as_deref(), hop).then(|| header.clone());
        let ua = (!jar.user_agent.is_empty()).then_some(jar.user_agent.as_str());
        let got = match file_max {
            Some(max) => self.plain.request_file(url, ua, cookie, max).await?,
            None => self.plain.request_page(url, ua, cookie).await?,
        };
        // 그사이 상자가 다시 꺼내졌으면(로그인) 그 상자는 건드리지 않는다.
        if !got.set_cookies.is_empty()
            && let Some(j) = self.jars.lock().expect("jars lock").get_mut(&host)
            && j.exported == jar.exported
        {
            j.merge(&host, &got.set_cookies);
        }
        Ok(got)
    }

    async fn read_browser(&self, url: &str) -> Result<String, FetchError> {
        let browser = self
            .browser
            .as_ref()
            .ok_or_else(|| FetchError::Other("브라우저가 꺼져 있다".into()))?;
        let (html, arrived) = browser.read_page(url).await.map_err(browser_err)?;
        if url::Url::parse(&arrived).is_ok_and(|u| crate::watch::looks_like_login_url(&u)) {
            return Err(FetchError::Login("로그인 페이지로 넘어감".into()));
        }
        Ok(html)
    }

    async fn do_refresh(&self, url: &str) -> Result<(), FetchError> {
        let host = Self::host(url)?;
        // 1. 브라우저 쪽 세션이 더 새것일 수 있다(지난번에 꺼낸 뒤 브라우저에서 다시 로그인했다).
        //    응답이 덮은 쿠키가 아니라 지난번에 꺼낸 그대로와 견준다(결정 0069).
        //    - 브라우저 쪽에 새 값이 있으면 그것을 덮는다([`Jar::absorb`]). 빠지기만 했으면(다시 뜬 브라우저) 새것이 아니다.
        //    - 그대로인데 상자만 응답으로 달라졌으면, 브라우저 것으로 한 번만 되돌려 본다(경로가 다른 같은 이름의
        //      쿠키를 응답이 지웠을 수도 있다). 이미 되돌려 봤으면 2로 간다.
        //    브라우저가 꺼져 있고 지난번에 꺼낸 뒤로 쓰인 적이 없으면 쿠키도 그대로다: 브라우저를 깨우지 않는다.
        //    (풀린 세션으로 도는 루틴이 회차마다 브라우저를 띄우지 않게.)
        let untouched = self.browser.as_ref().is_some_and(|b| {
            !b.running()
                && self
                    .jars
                    .lock()
                    .expect("jars lock")
                    .get(&host)
                    .is_some_and(|j| j.activity == b.activity())
        });
        let fresh = if untouched {
            None
        } else {
            Some(self.export(url).await?)
        };
        {
            let mut jars = self.jars.lock().expect("jars lock");
            if let Some(fresh) = fresh {
                match jars.get_mut(&host) {
                    None if !fresh.cookies.is_empty() => {
                        jars.insert(host.clone(), fresh);
                        return Ok(());
                    }
                    None => {}
                    // 새 값이 없어도 방금 본 차례는 적힌다(다음에 꺼진 브라우저를 다시 깨우지 않게).
                    Some(old) => {
                        if old.absorb(fresh) {
                            return Ok(());
                        }
                    }
                }
            }
            // 되돌리기는 브라우저에 상자에 없는 값이 있을 때만(응답이 바꾸거나 지운 것). 브라우저가 잃기만 했으면
            // 되돌려 봐야 쿠키가 줄 뿐이다.
            if let Some(old) = jars.get_mut(&host)
                && old.exported.iter().any(|c| !old.cookies.contains(c))
                && !old.reverted
            {
                old.cookies = old.exported.clone();
                old.reverted = true;
                return Ok(());
            }
        }
        // 2. 위임에 로그인이 있고 저장된 로그인이 있을 때만, 묻지 않고 다시 로그인한다.
        let now = Utc::now();
        let delegated = {
            let store = self.store.lock().expect("store lock");
            // 권한 모드 엄격(결정 0040)이면 위임의 "로그인"을 쓰지 않는다.
            !crate::security::strict(&store)
                && crate::delegation::grant_for(&store, &host, now).is_some_and(|g| g.login)
        };
        let logins = self
            .logins
            .as_ref()
            .ok_or_else(|| FetchError::Login("로그인을 다룰 수 없다".into()))?;
        // 이 호스트의 세션을 주는 계정(결정 0080): 로그인을 다른 호스트에서 하는 사이트(통합 로그인)도
        // 내용 호스트로 찾는다. 전에는 내용 호스트의 이름으로 저장된 로그인을 찾아 빈손으로 돌아왔다.
        let account = logins.account_for_host(&host);
        if let Some(account) = &account {
            logins.session_lost(account);
        }
        let Some(account) = account.filter(|a| delegated && logins.has_saved(a)) else {
            return Err(FetchError::Login(
                "로그인을 위임하지 않았거나 저장된 로그인이 없다".into(),
            ));
        };
        {
            // 다시 로그인해 보는 간격은 계정마다 센다(같은 계정의 여러 호스트가 저마다 로그인하지 않게).
            let mut tried = self.relogins.lock().expect("relogins lock");
            if tried
                .get(&account)
                .is_some_and(|t| now - *t < Duration::hours(RELOGIN_GAP_HOURS))
            {
                return Err(FetchError::Login(format!(
                    "{RELOGIN_GAP_HOURS}시간 안에 이미 다시 로그인해 봤다"
                )));
            }
            tried.insert(account.clone(), now);
        }
        match logins
            .login_delegated(&account, "로그인 위임(페이지 감시)")
            .await
        {
            Ok(SavedLogin::LoggedIn(_)) => {
                let jar = self.export(url).await?;
                self.jars.lock().expect("jars lock").insert(host, jar);
                Ok(())
            }
            Ok(SavedLogin::NeedsCode(_)) => Err(FetchError::Login(
                "다시 로그인하려면 인증 코드가 필요하다".into(),
            )),
            Ok(SavedLogin::Waiting(_)) => Err(FetchError::Login(
                "다시 로그인하려면 다른 기기의 승인이 필요하다".into(),
            )),
            Err(e) => Err(FetchError::Login(format!("다시 로그인하지 못했다: {e}"))),
        }
    }
}

/// 빌린 쿠키를 이 주소(넘겨준 곳 포함)에 붙여도 되는가: 처음 주소와 같은 호스트이거나 위임이 덮는 호스트이고,
/// https에서 꺼낸 쿠키를 http로 보내지 않는다.
pub fn cookie_allowed(origin: &url::Url, grant: Option<&str>, hop: &url::Url) -> bool {
    if origin.scheme() == "https" && hop.scheme() != "https" {
        return false;
    }
    let (Some(o), Some(h)) = (origin.host_str(), hop.host_str()) else {
        return false;
    };
    let (o, h) = (o.to_ascii_lowercase(), h.to_ascii_lowercase());
    h == o || grant.is_some_and(|g| lucia_store::host_covers(g, &h))
}

fn browser_err(e: BrowserError) -> FetchError {
    match e {
        BrowserError::Busy => FetchError::Busy,
        other => FetchError::Other(other.to_string()),
    }
}

impl Fetch for WatchReader {
    fn fetch<'a>(&'a self, url: &'a str) -> BoxFut<'a, Result<String, String>> {
        self.plain.fetch(url)
    }

    fn fetch_via<'a>(&'a self, url: &'a str, via: Via) -> BoxFut<'a, Result<String, FetchError>> {
        Box::pin(async move {
            match via {
                Via::Plain => self.plain.request(url, None, |_| None).await,
                Via::Session => self.read_session(url).await,
                Via::Browser => self.read_browser(url).await,
            }
        })
    }

    fn download<'a>(
        &'a self,
        url: &'a str,
        via: Via,
        max: u64,
    ) -> BoxFut<'a, Result<crate::watch::FetchedFile, FetchError>> {
        Box::pin(async move {
            match via {
                Via::Plain => self.plain.request_file(url, None, |_| None, max).await,
                Via::Session => self.session_request(url, Some(max)).await,
                Via::Browser => Err(FetchError::Other(
                    "파일은 로그인 없이 또는 로그인 세션으로만 받는다".into(),
                )),
            }
        })
    }

    fn refresh<'a>(&'a self, url: &'a str) -> BoxFut<'a, Result<(), FetchError>> {
        Box::pin(self.do_refresh(url))
    }

    fn keep_browser(&self, on: bool) {
        if let Some(b) = &self.browser {
            b.set_keep_alive(on);
        }
    }

    fn browser_running(&self) -> bool {
        self.browser.as_ref().is_some_and(|b| b.running())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::SessionCookies;
    use crate::browser::fake::{FakeBrowser, FakeNotifier, FakeSecrets};
    use crate::browser::logins::LoginsConfig;

    struct Setup {
        reader: WatchReader,
        browser: Arc<FakeBrowser>,
        store: Arc<Mutex<Store>>,
    }

    fn setup(secrets: FakeSecrets) -> Setup {
        let store = Arc::new(Mutex::new(Store::open_in_memory().unwrap()));
        let browser = Arc::new(FakeBrowser::default());
        let logins = Arc::new(SiteLogins::new(
            browser.clone(),
            Arc::new(secrets),
            store.clone(),
            Arc::new(FakeNotifier::default()),
            None,
            crate::browser::sites::builtin(),
            LoginsConfig {
                form_base: "http://192.168.0.2:8780".into(),
                input_ttl: chrono::Duration::minutes(10),
                approval_ttl: chrono::Duration::minutes(30),
            },
        ));
        let egress = Arc::new(crate::browser::egress::Egress::new(vec![]));
        let plain = Arc::new(SafeFetch {
            proxy: crate::browser::proxy::Proxy::system(egress.clone()),
            egress,
        });
        Setup {
            reader: WatchReader::new(plain, Some(browser.clone()), Some(logins), store.clone()),
            browser,
            store,
        }
    }

    fn session(v: &str) -> SessionCookies {
        SessionCookies {
            cookies: vec![("sid".into(), v.into())],
            user_agent: "Mozilla/5.0 Chrome".into(),
            ..SessionCookies::default()
        }
    }

    const URL: &str = "https://quasarzone.com/bbs/qb_saleinfo";

    #[test]
    fn cookies_go_only_to_the_same_host_or_the_grant() {
        let u = |s: &str| url::Url::parse(s).unwrap();
        let origin = u("https://cafe.example.com/board");
        assert!(cookie_allowed(
            &origin,
            None,
            &u("https://cafe.example.com/login?x=1")
        ));
        assert!(
            !cookie_allowed(&origin, None, &u("https://m.example.com/")),
            "위임 없으면 같은 호스트만"
        );
        assert!(cookie_allowed(
            &origin,
            Some("example.com"),
            &u("https://m.example.com/")
        ));
        assert!(!cookie_allowed(
            &origin,
            Some("example.com"),
            &u("https://evil-example.com/")
        ));
        assert!(!cookie_allowed(
            &origin,
            Some("example.com"),
            &u("https://example.com.evil.net/")
        ));
        assert!(
            !cookie_allowed(&origin, None, &u("http://cafe.example.com/board")),
            "https 쿠키를 http로 보내지 않는다"
        );
        let plain = u("http://old.example.com/");
        assert!(cookie_allowed(&plain, None, &u("http://old.example.com/b")));
    }

    /// 로그인이 풀리면: 브라우저 쪽 세션이 새것이면 그것을, 같으면 위임된 로그인(저장된 로그인)을, 6시간에 한 번.
    #[tokio::test]
    async fn refresh_takes_a_newer_session_then_relogs_only_when_delegated() {
        let secrets = FakeSecrets::default();
        secrets
            .0
            .lock()
            .unwrap()
            .insert("site-quasarzone".into(), r#"{"password":"pw"}"#.into());
        let s = setup(secrets);
        s.browser.sessions.lock().unwrap().push_back(session("a"));
        assert!(s.reader.refresh(URL).await.is_ok(), "처음 받은 세션");
        // 같은 세션이고 로그인을 위임하지 않았다.
        let r = s.reader.refresh(URL).await;
        assert!(
            matches!(&r, Err(FetchError::Login(w)) if w.contains("위임")),
            "{r:?}"
        );
        {
            let store = s.store.lock().unwrap();
            crate::browser::logins::seed_saved(&store, "quasarzone", "site-quasarzone", "me");
            store
                .grant_site(
                    &lucia_store::NewSiteGrant {
                        id: "g1",
                        host: "quasarzone.com",
                        login: true,
                        actions: false,
                        purpose: "장터 감시",
                        origin: "admin",
                        expires_at: None,
                    },
                    chrono::Utc::now(),
                )
                .unwrap();
        }
        assert!(s.reader.refresh(URL).await.is_ok(), "위임된 로그인");
        assert!(
            s.browser
                .calls
                .lock()
                .unwrap()
                .iter()
                .any(|(k, a)| k == "login" && a == "quasarzone:me")
        );
        let r = s.reader.refresh(URL).await;
        assert!(
            matches!(&r, Err(FetchError::Login(w)) if w.contains("6시간")),
            "{r:?}"
        );
    }

    /// 결정 0080: 내용 호스트의 세션이 풀리면 그 호스트를 로그인 영역에 둔 계정으로 다시 로그인한다. 전에는
    /// 내용 호스트의 이름으로 저장된 로그인을 찾아, 로그인을 다른 호스트에서 하는 사이트는 빈손이었다.
    #[tokio::test]
    async fn refresh_relogs_through_the_account_that_logs_in_on_another_host() {
        let cred = crate::browser::SiteProfile::generic(
            &url::Url::parse("https://sso.school.ac.kr/login").unwrap(),
        )
        .unwrap()
        .credential_name();
        let secrets = FakeSecrets::default();
        secrets
            .0
            .lock()
            .unwrap()
            .insert(cred.clone(), r#"{"password":"pw"}"#.into());
        let s = setup(secrets);
        let content = "https://lms.school.ac.kr/course/1";
        s.browser.sessions.lock().unwrap().push_back(session("a"));
        assert!(s.reader.refresh(content).await.is_ok(), "처음 받은 세션");
        {
            let store = s.store.lock().unwrap();
            crate::browser::logins::seed_saved(&store, "sso.school.ac.kr", &cred, "stu");
            store
                .grant_site(
                    &lucia_store::NewSiteGrant {
                        id: "g1",
                        host: "lms.school.ac.kr",
                        login: true,
                        actions: false,
                        purpose: "과제 확인",
                        origin: "admin",
                        expires_at: None,
                    },
                    chrono::Utc::now(),
                )
                .unwrap();
        }
        assert!(s.reader.refresh(content).await.is_ok(), "위임된 로그인");
        assert!(
            s.browser
                .calls
                .lock()
                .unwrap()
                .iter()
                .any(|(k, a)| k == "login" && a == "sso.school.ac.kr:stu"),
            "내용 호스트의 위임으로, 로그인 호스트의 계정으로"
        );
        // 같은 계정은 6시간에 한 번만 다시 로그인해 본다(영역의 다른 호스트로 물어도).
        s.browser.sessions.lock().unwrap().push_back(session("a"));
        let r = s.reader.refresh("https://sso.school.ac.kr/my").await;
        assert!(r.is_ok(), "처음 보는 호스트의 세션은 받는다: {r:?}");
    }

    fn exports(s: &Setup) -> usize {
        s.browser
            .calls
            .lock()
            .unwrap()
            .iter()
            .filter(|(k, _)| k == "cookies")
            .count()
    }

    fn sent(s: &Setup) -> Vec<(String, String)> {
        s.reader.jars.lock().unwrap()["quasarzone.com"]
            .cookies
            .clone()
    }

    /// 결정 0069: 쿠키는 처음 한 번 꺼내 두고 쓰되, 브라우저가 로그인하면(차례가 오르면) 버리고 다시 꺼낸다.
    /// 예전에는 데몬이 다시 뜰 때까지 처음 꺼낸 쿠키를 썼다(브라우저에서 다시 로그인해도 낡은 쿠키로 401).
    #[tokio::test]
    async fn a_browser_login_makes_the_jar_take_the_cookies_again() {
        use std::sync::atomic::Ordering::SeqCst;
        let s = setup(FakeSecrets::default());
        {
            let mut q = s.browser.sessions.lock().unwrap();
            q.push_back(session("old"));
            q.push_back(session("new"));
        }
        let host = "quasarzone.com";
        let jar = s.reader.current_jar(host, URL).await.unwrap();
        assert_eq!(jar.header(), "sid=old");
        s.reader.current_jar(host, URL).await.unwrap();
        assert_eq!(exports(&s), 1, "차례가 그대로면 들고 있던 것을 쓴다");
        s.browser.epoch.fetch_add(1, SeqCst);
        let jar = s.reader.current_jar(host, URL).await.unwrap();
        assert_eq!((jar.header().as_str(), exports(&s)), ("sid=new", 2));
        s.reader.current_jar(host, URL).await.unwrap();
        assert_eq!(exports(&s), 2);
        // 다른 사이트의 로그인으로 차례만 올랐다(이 호스트의 브라우저 쿠키는 그대로): 응답으로 살아 있는 상자를
        // 버리지 않는다.
        let rotated = crate::watch::SetCookie::parse(host, "sid=rotated", Utc::now()).unwrap();
        s.reader
            .jars
            .lock()
            .unwrap()
            .get_mut(host)
            .unwrap()
            .merge(host, std::slice::from_ref(&rotated));
        s.browser.epoch.fetch_add(1, SeqCst);
        let jar = s.reader.current_jar(host, URL).await.unwrap();
        assert_eq!((jar.header().as_str(), exports(&s)), ("sid=rotated", 3));
        s.reader.current_jar(host, URL).await.unwrap();
        assert_eq!(exports(&s), 3, "새 차례를 적어 두어 다시 꺼내지 않는다");
    }

    /// 결정 0069: 다시 뜬 브라우저가 세션 쿠키를 잃었으면(분석 쿠키만 바뀌었다) 새 값만 받아들이고, 상자에만
    /// 살아 있는 로그인 쿠키는 버리지 않는다. 브라우저에서 다시 로그인했으면 새 로그인 쿠키를 쓴다.
    #[tokio::test]
    async fn a_restarted_browser_that_lost_the_login_does_not_wipe_the_jar() {
        use std::sync::atomic::Ordering::SeqCst;
        let cookies = |pairs: &[(&str, &str)]| SessionCookies {
            cookies: pairs
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
            ..SessionCookies::default()
        };
        let s = setup(FakeSecrets::default());
        s.browser
            .sessions
            .lock()
            .unwrap()
            .push_back(cookies(&[("sid", "live"), ("_ga", "1")]));
        let host = "quasarzone.com";
        s.reader.current_jar(host, URL).await.unwrap();
        // 브라우저가 다시 떴다: 로그인 쿠키는 없고 분석 쿠키만 바뀌었다. 다른 사이트의 로그인으로 차례가 올랐다.
        {
            let mut q = s.browser.sessions.lock().unwrap();
            q.clear();
            q.push_back(cookies(&[("_ga", "2")]));
        }
        s.browser.epoch.fetch_add(1, SeqCst);
        let jar = s.reader.current_jar(host, URL).await.unwrap();
        assert_eq!(jar.header(), "sid=live; _ga=2");
        // 다시 받기도 빠진 것만으로는 새것으로 보지 않는다(위임이 없어 다시 로그인 쪽에서 실패).
        let r = s.reader.refresh(URL).await;
        assert!(matches!(&r, Err(FetchError::Login(_))), "{r:?}");
        assert_eq!(
            sent(&s),
            vec![
                ("sid".to_owned(), "live".to_owned()),
                ("_ga".to_owned(), "2".to_owned())
            ]
        );
        // 브라우저에서 다시 로그인했다: 새 로그인 쿠키를 쓴다.
        {
            let mut q = s.browser.sessions.lock().unwrap();
            q.clear();
            q.push_back(cookies(&[("sid", "new"), ("_ga", "2")]));
        }
        assert!(s.reader.refresh(URL).await.is_ok());
        assert_eq!(
            s.reader.jars.lock().unwrap()[host].header(),
            "_ga=2; sid=new"
        );
    }

    /// 응답이 준 쿠키: 이 호스트로 가는 것만 덮고, 지우라는 것은 뺀다.
    #[test]
    fn the_jar_takes_only_its_hosts_cookies_and_drops_removed_ones() {
        let now = Utc::now();
        let set = |host: &str, raw: &str| crate::watch::SetCookie::parse(host, raw, now).unwrap();
        let mut jar = Jar {
            cookies: vec![("sid".into(), "a".into()), ("theme".into(), "dark".into())],
            ..Jar::default()
        };
        jar.merge(
            "lms.example.com",
            &[
                set("lms.example.com", "sid=b; Path=/; HttpOnly"),
                set("sso.example.com", "SSO=s; Domain=example.com"),
                set("sso.example.com", "only_sso=x"),
                set("lms.example.com", "theme=; Max-Age=0"),
            ],
        );
        assert_eq!(jar.header(), "sid=b; SSO=s");
    }

    /// 결정 0069: 다시 받기는 지난번에 꺼낸 그대로와 견준다. 브라우저가 그대로면 낡은 세션을 다시 쓰지 않고
    /// 다시 로그인 쪽으로 간다(예전에는 응답이 덮은 상자와 견주어 같은 낡은 세션을 "새것"으로 다시 썼다).
    /// 응답으로만 달라진 상자는 브라우저 것으로 한 번만 되돌려 본다.
    #[tokio::test]
    async fn refresh_compares_with_what_the_browser_gave_last_time() {
        let s = setup(FakeSecrets::default());
        s.browser.sessions.lock().unwrap().push_back(session("a"));
        let host = "quasarzone.com";
        s.reader.current_jar(host, URL).await.unwrap();
        let not_delegated = |r: &Result<(), FetchError>| matches!(r, Err(FetchError::Login(w)) if w.contains("위임"));
        // 브라우저도 상자도 그대로: 바로 다시 로그인 쪽(여기서는 위임이 없어 실패).
        let r = s.reader.refresh(URL).await;
        assert!(not_delegated(&r), "{r:?}");
        // 응답이 쿠키를 덮은 상자: 브라우저 것으로 한 번 되돌린다. 두 번째는 다시 로그인 쪽.
        let now = Utc::now();
        let rotated = crate::watch::SetCookie::parse(host, "sid=b", now).unwrap();
        s.reader
            .jars
            .lock()
            .unwrap()
            .get_mut(host)
            .unwrap()
            .merge(host, std::slice::from_ref(&rotated));
        assert!(s.reader.refresh(URL).await.is_ok());
        assert_eq!(sent(&s), vec![("sid".to_owned(), "a".to_owned())]);
        s.reader
            .jars
            .lock()
            .unwrap()
            .get_mut(host)
            .unwrap()
            .merge(host, &[rotated]);
        let r = s.reader.refresh(URL).await;
        assert!(not_delegated(&r), "{r:?}");
        // 브라우저에서 다시 로그인했다: 그것을 쓴다.
        s.browser.sessions.lock().unwrap().push_back(session("c"));
        s.browser.sessions.lock().unwrap().pop_front();
        assert!(s.reader.refresh(URL).await.is_ok());
        assert_eq!(sent(&s), vec![("sid".to_owned(), "c".to_owned())]);
    }

    /// 결정 0069: 꺼진 브라우저가 쿠키를 꺼낸 뒤로 쓰인 적이 없으면, 다시 받으려고 깨우지 않는다(풀린 세션으로 도는
    /// 루틴이 회차마다 브라우저를 띄우지 않게). 그사이 쓰였으면 깨워서 꺼낸다.
    #[tokio::test]
    async fn refresh_does_not_wake_a_browser_nobody_used_since() {
        use std::sync::atomic::Ordering::SeqCst;
        let s = setup(FakeSecrets::default());
        s.browser.sessions.lock().unwrap().push_back(session("a"));
        let host = "quasarzone.com";
        s.reader.current_jar(host, URL).await.unwrap();
        s.browser.stopped.store(true, SeqCst);
        let r = s.reader.refresh(URL).await;
        assert!(matches!(&r, Err(FetchError::Login(_))), "{r:?}");
        assert_eq!(exports(&s), 1, "깨우지 않았다");
        // 응답으로만 달라진 상자는 깨우지 않고도 지난번에 꺼낸 것으로 되돌린다.
        let rotated = crate::watch::SetCookie::parse(host, "sid=b", Utc::now()).unwrap();
        s.reader
            .jars
            .lock()
            .unwrap()
            .get_mut(host)
            .unwrap()
            .merge(host, std::slice::from_ref(&rotated));
        assert!(s.reader.refresh(URL).await.is_ok());
        assert_eq!(
            (sent(&s), exports(&s)),
            (vec![("sid".to_owned(), "a".to_owned())], 1)
        );
        // 그사이 브라우저가 쓰였다(차례가 다르다): 깨워서 꺼낸다.
        s.browser.sessions.lock().unwrap().push_back(session("c"));
        s.browser.sessions.lock().unwrap().pop_front();
        s.reader
            .jars
            .lock()
            .unwrap()
            .get_mut(host)
            .unwrap()
            .activity = 7;
        assert!(s.reader.refresh(URL).await.is_ok());
        assert_eq!(
            (sent(&s), exports(&s)),
            (vec![("sid".to_owned(), "c".to_owned())], 2)
        );
    }

    /// 브라우저 읽기: 로그인 페이지로 넘어가면 로그인 문제, 바쁘면 건너뛰기.
    #[tokio::test]
    async fn browser_reads_report_login_and_busy() {
        let s = setup(FakeSecrets::default());
        {
            let mut reads = s.browser.reads.lock().unwrap();
            reads.push_back(Ok((
                "<input type=password>".into(),
                "https://quasarzone.com/login?next=x".into(),
            )));
            reads.push_back(Ok(("<a href='/bbs/1'>글</a>".into(), URL.into())));
            reads.push_back(Err(BrowserError::Busy));
        }
        assert!(matches!(
            s.reader.fetch_via(URL, Via::Browser).await,
            Err(FetchError::Login(_))
        ));
        assert!(s.reader.fetch_via(URL, Via::Browser).await.is_ok());
        assert_eq!(
            s.reader.fetch_via(URL, Via::Browser).await,
            Err(FetchError::Busy)
        );
        s.reader.keep_browser(true);
        assert!(
            s.browser
                .keep_alive
                .load(std::sync::atomic::Ordering::SeqCst)
        );
    }
}
