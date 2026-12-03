//! 세션 지키기(결정 0080 C3): 쿠키 갈무리와 되살리기, 세션 쿠키의 수명.
//!
//! 가장 좋은 로그인은 하지 않아도 되는 로그인이다. 브라우저가 죽거나 샌드박스를 다시 만들어도 로그인이
//! 이어지게, 계정의 쿠키를 호스트에 갈무리해 두었다가 되살린다.
//!
//! - **갈무리**: 계정의 로그인 영역 쿠키를 호스트의 자격 증명 파일(systemd-creds)에 암호화해 둔다. 로그인
//!   차례가 바뀌었을 때(로그인됨, 넘겨받기 끝), 브라우저를 쓴 뒤(2분에 한 번까지), 밤의 로그인 점검 뒤에 한다.
//!   브라우저가 떠 있을 때만 한다(갈무리하려고 띄우지 않는다). "로그인됨"으로 알고 있고 표지가 있는 계정만
//!   갈무리한다(풀린 세션의 쿠키로 살아 있던 갈무리를 덮지 않게).
//! - **되살리기**: 브라우저가 뜬 직후에, "로그인됨"으로 알고 있는 계정의 갈무리한 쿠키 가운데 브라우저에 없는
//!   것만 심는다(브라우저가 죽어 세션 쿠키를 잃었거나 샌드박스를 다시 만들었을 때). 있는 쿠키는 덮지 않는다
//!   (브라우저 것이 더 새것이다). 풀렸다고 알고 있는 계정은 되살리지 않는다(사용자가 일부러 로그아웃한 것을
//!   되돌리지 않게).
//! - **수명**: 브라우저를 닫을 때 세션 쿠키에 붙이는 기한(결정 0069)을 계정마다 고른다. 계정 영역의 쿠키는
//!   기본 7일 [제안], 영역 밖의 쿠키는 그 결정의 24시간 그대로다.
//! - **쿠키는 비밀이다**: 값은 이 모듈과 브라우저 구현 사이에서만 오가고 자격 증명 파일에만 남는다. 저장소·
//!   로그·활동 기록·모델에는 개수와 때만 간다. 마스킹 목록에도 올리지 않는다(값이 수백 개고 자주 바뀐다:
//!   그래서 값을 글로 만드는 곳이 이 모듈에 없어야 한다).
//! - **영역**: 갈무리할 때도 되살릴 때도 그 계정의 로그인 영역 안의 쿠키만 다룬다(영역이 줄었으면 되살릴 때
//!   빠진다).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::Utc;
use lucia_store::{SessionState, SiteAccount, Store};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use super::{BoxFut, SiteProfile};

/// 계정 영역의 세션 쿠키를 남기는 날 수의 기본값 [제안].
pub const KEEP_DEFAULT_DAYS: u32 = 7;
/// 관리 화면에서 고르는 값.
pub const KEEP_CHOICES: [u32; 4] = [1, 7, 30, 90];
/// 계정 하나에 갈무리하는 쿠키 수와 크기의 끝(넘으면 갈무리하지 않는다. 자격 증명 파일은 1 MiB까지다).
const STASH_MAX_COOKIES: usize = 400;
const STASH_MAX_BYTES: usize = 384 * 1024;
/// 브라우저를 쓰는 동안 다시 갈무리하는 간격.
const SAVE_GAP: Duration = Duration::from_secs(120);
/// 갈무리할 때가 됐는지 보는 간격.
const TICK: Duration = Duration::from_secs(30);
/// 설정: 쿠키 갈무리·되살리기를 끈다("off"). 없으면 켜져 있다.
pub const STASH_KEY: &str = "browser.stash";

/// 계정과 그 로그인 프로필(영역과 표지를 입힌 것).
#[derive(Debug, Clone)]
pub struct Kept {
    pub account: SiteAccount,
    pub site: SiteProfile,
}

/// 브라우저의 쿠키 통로. **값이 오간다**: 이 모듈과 브라우저 구현만 쓴다.
pub trait CookiePort: Send + Sync {
    /// 브라우저의 쿠키 전부(CDP `Storage.getCookies`의 모양).
    fn all(&self) -> BoxFut<'_, Result<Vec<Value>, String>>;
    /// 쿠키를 심는다(CDP `Storage.setCookies`의 `CookieParam`). 하나라도 받지 않으면 묶음 전체가 실패한다.
    fn set(&self, cookies: Vec<Value>) -> BoxFut<'_, Result<(), String>>;
}

/// 갈무리가 브라우저에서 보는 것.
pub trait SessionBrowser: Send + Sync {
    fn running(&self) -> bool;
    /// 로그인 차례(결정 0069): 로그인했거나 넘겨받기가 끝나면 오른다.
    fn session_epoch(&self) -> u64;
    /// 조작 차례(결정 0069): 쓸 때마다 오른다.
    fn activity(&self) -> u64;
    /// 떠 있는 브라우저의 쿠키 전부. 떠 있지 않거나 다른 조작이 브라우저를 쥐고 있으면 `None`
    /// (띄우지도 기다리지도 않고, 쓴 것으로 세지도 않는다).
    fn dump(&self) -> BoxFut<'_, Option<Vec<Value>>>;
}

/// 갈무리한 쿠키를 두는 곳. 자격 증명 파일이되, 값을 마스킹 목록에 올리지 않는다.
pub trait Vault: Send + Sync {
    fn read<'a>(&'a self, name: &'a str) -> BoxFut<'a, anyhow::Result<Option<String>>>;
    fn write<'a>(&'a self, name: &'a str, value: &'a str) -> BoxFut<'a, anyhow::Result<()>>;
    fn remove<'a>(&'a self, name: &'a str) -> BoxFut<'a, anyhow::Result<()>>;
}

impl Vault for crate::credentials::Credentials {
    fn read<'a>(&'a self, name: &'a str) -> BoxFut<'a, anyhow::Result<Option<String>>> {
        Box::pin(self.read_raw(name))
    }
    fn write<'a>(&'a self, name: &'a str, value: &'a str) -> BoxFut<'a, anyhow::Result<()>> {
        Box::pin(self.write_raw(name, value))
    }
    fn remove<'a>(&'a self, name: &'a str) -> BoxFut<'a, anyhow::Result<()>> {
        Box::pin(crate::credentials::Credentials::remove(self, name))
    }
}

/// 브라우저가 뜨고 닫힐 때 부르는 것([`super::sandbox::SbxBrowser`]).
pub trait Keeper: Send + Sync {
    /// 브라우저가 뜬 직후: 빠진 쿠키를 되살린다. 되살린 쿠키 수.
    fn restore<'a>(&'a self, port: &'a dyn CookiePort) -> BoxFut<'a, usize>;
    /// 닫기 전: 세션 쿠키를 남길 기한별로 묶는다((쿠키들, 기한의 유닉스 초)). 계정 영역의 쿠키는 그 계정의
    /// 수명, 나머지는 `default_secs`다. 세션 쿠키가 아닌 것은 넣지 않는다.
    fn keep_plan(&self, cookies: &[Value], now: f64, default_secs: u64) -> Vec<(Vec<Value>, f64)>;
}

/// 갈무리한 쿠키의 자격 증명 이름(그 계정의 비밀번호 이름에 붙인다).
pub fn secret_name(credential: &str) -> String {
    let name = format!("{credential}-cookies");
    if crate::credentials::valid_name(&name) {
        return name;
    }
    let hash = Sha256::digest(credential.as_bytes());
    format!(
        "site-cookies-{}",
        hash.iter()
            .take(12)
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    )
}

/// 쿠키의 도메인(앞의 점을 뗀 호스트).
fn domain_of(c: &Value) -> Option<String> {
    let d = c["domain"]
        .as_str()?
        .trim_start_matches('.')
        .to_ascii_lowercase();
    (!d.is_empty()).then_some(d)
}

/// 같은 쿠키인가를 가리는 열쇠: 이름, 도메인(점 포함 그대로), 경로, 분할 키.
fn key_of(c: &Value) -> (String, String, String, String) {
    (
        c["name"].as_str().unwrap_or("").to_owned(),
        c["domain"].as_str().unwrap_or("").to_ascii_lowercase(),
        c["path"].as_str().unwrap_or("/").to_owned(),
        match &c["partitionKey"] {
            Value::Null => String::new(),
            v => v.to_string(),
        },
    )
}

/// 갈무리에 남기는 칸(브라우저가 주는 그 밖의 칸은 버린다).
const KEPT_FIELDS: [&str; 13] = [
    "name",
    "value",
    "domain",
    "path",
    "expires",
    "httpOnly",
    "secure",
    "session",
    "sameSite",
    "priority",
    "sourceScheme",
    "sourcePort",
    "partitionKey",
];

/// 이 계정의 로그인 영역에 드는 쿠키만(열쇠 순으로, 남기는 칸만).
fn realm_cookies(site: &SiteProfile, all: &[Value]) -> Vec<Value> {
    let mut out: Vec<Value> = all
        .iter()
        .filter(|c| c["name"].is_string() && c["value"].is_string())
        .filter(|c| domain_of(c).is_some_and(|d| site.in_realm(&d)))
        .map(|c| {
            let mut kept = serde_json::Map::new();
            for k in KEPT_FIELDS {
                if !c[k].is_null() {
                    kept.insert(k.to_owned(), c[k].clone());
                }
            }
            Value::Object(kept)
        })
        .collect();
    out.sort_by_key(key_of);
    out
}

fn is_session(c: &Value) -> bool {
    c["session"] == true || c["expires"].as_f64().is_none_or(|e| e <= 0.0)
}

/// 쿠키 하나를 브라우저에 심을 값(`CookieParam`). 기한이 지난 것은 `None`. 세션 쿠키는 기한 없이 심는다
/// (`expires`가 있으면 그 기한으로). 호스트에만 가는 쿠키(도메인이 점으로 시작하지 않는다)는 `url`로 써서
/// 도메인 쿠키로 바뀌지 않게 한다.
fn cookie_param(c: &Value, now: f64, expires: Option<f64>) -> Option<Value> {
    let domain = c["domain"].as_str()?;
    let path = c["path"].as_str().unwrap_or("/");
    let mut p = json!({
        "name": c["name"].as_str()?,
        "value": c["value"].as_str()?,
        "path": path,
        "secure": c["secure"] == true,
        "httpOnly": c["httpOnly"] == true,
    });
    match expires {
        Some(e) => p["expires"] = json!(e),
        None if is_session(c) => {}
        None => {
            let e = c["expires"].as_f64()?;
            if e <= now {
                return None;
            }
            p["expires"] = json!(e);
        }
    }
    if domain.starts_with('.') {
        p["domain"] = json!(domain);
    } else {
        let scheme = if c["secure"] == true || c["sourceScheme"] == "Secure" {
            "https"
        } else {
            "http"
        };
        p["url"] = json!(format!("{scheme}://{domain}{path}"));
    }
    for k in [
        "sameSite",
        "priority",
        "sourceScheme",
        "sourcePort",
        "partitionKey",
    ] {
        if !c[k].is_null() {
            p[k] = c[k].clone();
        }
    }
    Some(p)
}

/// 갈무리한 것 가운데 지금 되살릴 것: 영역 안이고, 기한이 남았고, 브라우저에 없는 것.
fn restorable(site: &SiteProfile, stashed: &[Value], present: &[Value], now: f64) -> Vec<Value> {
    let have: HashSet<_> = present.iter().map(key_of).collect();
    realm_cookies(site, stashed)
        .iter()
        .filter(|c| !have.contains(&key_of(c)))
        .filter_map(|c| cookie_param(c, now, None))
        .collect()
}

fn digest(cookies: &[Value]) -> [u8; 32] {
    let mut h = Sha256::new();
    for c in cookies {
        h.update(c.to_string().as_bytes());
        h.update([0]);
    }
    h.finalize().into()
}

/// 묶음으로 심고, 묶음이 거절되면 하나씩 심는다. 심은 수.
async fn set_all(port: &dyn CookiePort, params: Vec<Value>) -> usize {
    if params.is_empty() {
        return 0;
    }
    let n = params.len();
    if port.set(params.clone()).await.is_ok() {
        return n;
    }
    let mut done = 0;
    for p in params {
        if port.set(vec![p]).await.is_ok() {
            done += 1;
        }
    }
    done
}

#[derive(Default)]
struct Seen {
    epoch: u64,
    activity: u64,
    saved: Option<Instant>,
    /// 계정마다 마지막으로 갈무리한 내용의 지문(같으면 다시 쓰지 않는다).
    digests: HashMap<String, [u8; 32]>,
}

type Accounts = Box<dyn Fn() -> Vec<Kept> + Send + Sync>;

pub struct Stash {
    browser: Arc<dyn SessionBrowser>,
    vault: Arc<dyn Vault>,
    store: Arc<Mutex<Store>>,
    accounts: Accounts,
    seen: Mutex<Seen>,
}

impl Stash {
    /// `accounts`: 지금의 계정과 그 프로필. 저장소를 스스로 잠갔다 푼다(부르는 쪽은 저장소를 쥐지 않는다).
    pub fn new(
        browser: Arc<dyn SessionBrowser>,
        vault: Arc<dyn Vault>,
        store: Arc<Mutex<Store>>,
        accounts: impl Fn() -> Vec<Kept> + Send + Sync + 'static,
    ) -> Arc<Self> {
        let seen = Seen {
            epoch: browser.session_epoch(),
            activity: browser.activity(),
            ..Seen::default()
        };
        Arc::new(Self {
            browser,
            vault,
            store,
            accounts: Box::new(accounts),
            seen: Mutex::new(seen),
        })
    }

    fn store(&self) -> std::sync::MutexGuard<'_, Store> {
        self.store.lock().expect("store lock")
    }

    /// 갈무리·되살리기가 켜져 있는가(관리 화면에서 끌 수 있다).
    pub fn enabled(&self) -> bool {
        enabled(&self.store())
    }

    /// 주기적으로 본다: 로그인 차례가 바뀌었거나, 브라우저를 쓴 뒤 간격이 지났으면 갈무리한다.
    pub fn spawn(self: &Arc<Self>, cancel: tokio_util::sync::CancellationToken) {
        let me = self.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = cancel.cancelled() => return,
                    _ = tokio::time::sleep(TICK) => {
                        me.tick().await;
                    }
                }
            }
        });
    }

    /// 갈무리할 때가 됐으면 한다. 갈무리한 계정 수.
    pub async fn tick(&self) -> usize {
        if !self.browser.running() {
            return 0;
        }
        let (epoch, activity) = (self.browser.session_epoch(), self.browser.activity());
        let due = {
            let seen = self.seen.lock().expect("seen lock");
            seen.epoch != epoch
                || (seen.activity != activity && seen.saved.is_none_or(|t| t.elapsed() >= SAVE_GAP))
        };
        if !due {
            return 0;
        }
        self.save(epoch, activity).await.unwrap_or_default()
    }

    /// 지금 갈무리한다(브라우저가 떠 있을 때만). 새로 쓴 계정 수.
    pub async fn save_all(&self) -> usize {
        let (epoch, activity) = (self.browser.session_epoch(), self.browser.activity());
        self.save(epoch, activity).await.unwrap_or(0)
    }

    /// 쿠키를 읽지 못했으면(떠 있지 않다, 바쁘다) `None`: 다음에 다시 본다.
    async fn save(&self, epoch: u64, activity: u64) -> Option<usize> {
        if !self.enabled() {
            return Some(0);
        }
        let all = self.browser.dump().await?;
        let mut saved = 0;
        for kept in (self.accounts)() {
            if self.save_one(&kept, &all).await {
                saved += 1;
            }
        }
        let mut seen = self.seen.lock().expect("seen lock");
        seen.epoch = epoch;
        seen.activity = activity;
        seen.saved = Some(Instant::now());
        Some(saved)
    }

    async fn save_one(&self, kept: &Kept, all: &[Value]) -> bool {
        let id = &kept.account.id;
        if kept.account.state != SessionState::Ok {
            return false;
        }
        let cookies = realm_cookies(&kept.site, all);
        let marked = match &kept.account.marker_cookie {
            Some(marker) => cookies.iter().any(|c| c["name"] == marker.as_str()),
            None => !cookies.is_empty(),
        };
        if !marked {
            return false;
        }
        let fingerprint = digest(&cookies);
        if self.seen.lock().expect("seen lock").digests.get(id) == Some(&fingerprint) {
            return false;
        }
        let count = cookies.len();
        let body = json!({ "v": 1, "cookies": cookies }).to_string();
        if count > STASH_MAX_COOKIES || body.len() > STASH_MAX_BYTES {
            tracing::warn!(account = %id, count, bytes = body.len(), "쿠키가 너무 많아 갈무리하지 않았다");
            return false;
        }
        match self
            .vault
            .write(&secret_name(&kept.account.credential), &body)
            .await
        {
            Ok(()) => {
                let _ = self.store().note_site_stash(id, count as u32, Utc::now());
                self.seen
                    .lock()
                    .expect("seen lock")
                    .digests
                    .insert(id.clone(), fingerprint);
                tracing::info!(account = %id, count, "계정의 쿠키를 갈무리했다");
                true
            }
            Err(e) => {
                tracing::warn!(account = %id, error = %format!("{e:#}"), "쿠키를 갈무리하지 못했다");
                false
            }
        }
    }

    /// 갈무리한 쿠키를 읽는다(없거나 읽지 못하면 `None`).
    async fn read(&self, kept: &Kept) -> Option<Vec<Value>> {
        let id = &kept.account.id;
        let raw = match self
            .vault
            .read(&secret_name(&kept.account.credential))
            .await
        {
            Ok(raw) => raw?,
            Err(e) => {
                tracing::warn!(account = %id, error = %format!("{e:#}"), "갈무리한 쿠키를 읽지 못했다");
                return None;
            }
        };
        let body: Value = serde_json::from_str(&raw).ok()?;
        if body["v"] != 1 {
            return None;
        }
        body["cookies"].as_array().cloned()
    }

    /// 갈무리를 지운다(계정을 잊을 때, 관리 화면의 "갈무리 지우기"). `forget`이면 그 계정의 기록 줄도 지운다.
    /// 지울 것이 있었으면 `true`.
    pub async fn drop_stash(
        &self,
        account: &str,
        credential: &str,
        forget: bool,
    ) -> anyhow::Result<bool> {
        self.vault.remove(&secret_name(credential)).await?;
        self.seen.lock().expect("seen lock").digests.remove(account);
        let store = self.store();
        let had = store.clear_site_stash(account, Utc::now())?;
        if forget {
            store.delete_site_session(account)?;
        }
        Ok(had)
    }
}

/// 갈무리·되살리기가 켜져 있는가.
pub fn enabled(store: &Store) -> bool {
    store.setting(STASH_KEY).ok().flatten().as_deref() != Some("off")
}

/// 이 계정 영역의 세션 쿠키를 남기는 날 수(고르지 않았으면 기본값).
pub fn keep_days(store: &Store, account: &str) -> u32 {
    store
        .site_session(account)
        .ok()
        .flatten()
        .and_then(|s| s.keep_days)
        .unwrap_or(KEEP_DEFAULT_DAYS)
}

impl Keeper for Stash {
    fn restore<'a>(&'a self, port: &'a dyn CookiePort) -> BoxFut<'a, usize> {
        Box::pin(async move {
            if !self.enabled() {
                return 0;
            }
            let stashed: HashSet<String> = self
                .store()
                .site_sessions()
                .unwrap_or_default()
                .into_iter()
                .filter(|s| s.stashed_at.is_some())
                .map(|s| s.account)
                .collect();
            let wanted: Vec<Kept> = (self.accounts)()
                .into_iter()
                .filter(|k| k.account.state == SessionState::Ok && stashed.contains(&k.account.id))
                .collect();
            if wanted.is_empty() {
                return 0;
            }
            let present = match port.all().await {
                Ok(all) => all,
                Err(e) => {
                    tracing::warn!(error = %e, "되살리기 전에 브라우저의 쿠키를 읽지 못했다");
                    return 0;
                }
            };
            let now = Utc::now();
            let mut total = 0;
            for kept in wanted {
                let have = realm_cookies(&kept.site, &present);
                // 표지가 브라우저에 남아 있으면 세션이 그대로다: 손대지 않는다.
                if let Some(marker) = &kept.account.marker_cookie
                    && have.iter().any(|c| c["name"] == marker.as_str())
                {
                    continue;
                }
                let Some(saved) = self.read(&kept).await else {
                    continue;
                };
                let params = restorable(&kept.site, &saved, &have, now.timestamp() as f64);
                let n = set_all(port, params).await;
                if n == 0 {
                    continue;
                }
                total += n;
                let store = self.store();
                let _ = store.note_site_restore(&kept.account.id, n as u32, now);
                let _ = store.add_activity(
                    "login_restore",
                    &format!(
                        "{}: 브라우저가 다시 떠서 갈무리한 쿠키 {n}개를 되살림",
                        kept.site.name
                    ),
                    None,
                    now,
                );
                tracing::info!(account = %kept.account.id, count = n, "갈무리한 쿠키를 되살렸다");
            }
            total
        })
    }

    fn keep_plan(&self, cookies: &[Value], now: f64, default_secs: u64) -> Vec<(Vec<Value>, f64)> {
        let rules: Vec<(SiteProfile, u64)> = {
            let accounts = (self.accounts)();
            let store = self.store();
            accounts
                .into_iter()
                .map(|k| {
                    let days = keep_days(&store, &k.account.id);
                    (k.site, u64::from(days) * 24 * 3600)
                })
                .collect()
        };
        let mut groups: Vec<(u64, Vec<Value>)> = Vec::new();
        for c in cookies.iter().filter(|c| c["session"] == true) {
            let secs = domain_of(c)
                .and_then(|d| rules.iter().find(|(site, _)| site.in_realm(&d)))
                .map_or(default_secs, |(_, secs)| *secs);
            match groups.iter_mut().find(|(s, _)| *s == secs) {
                Some((_, list)) => list.push(c.clone()),
                None => groups.push((secs, vec![c.clone()])),
            }
        }
        groups
            .into_iter()
            .map(|(secs, list)| (list, now + secs as f64))
            .collect()
    }
}

#[cfg(test)]
pub mod testing {
    //! 시험용 가짜: 쿠키 단지, 브라우저, 금고.
    use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

    use super::*;

    /// 브라우저의 쿠키 단지(열쇠가 같으면 덮는다).
    #[derive(Default)]
    pub struct Jar {
        pub cookies: Mutex<Vec<Value>>,
        /// 묶음 심기를 거절한다(하나씩은 받는다).
        pub reject_batches: AtomicBool,
        /// 이 이름의 쿠키는 받지 않는다.
        pub reject_name: Mutex<Option<String>>,
        pub sets: AtomicUsize,
    }

    impl Jar {
        pub fn with(cookies: Vec<Value>) -> Arc<Self> {
            Arc::new(Self {
                cookies: Mutex::new(cookies),
                ..Self::default()
            })
        }

        pub fn names(&self) -> Vec<String> {
            let mut names: Vec<String> = self
                .cookies
                .lock()
                .unwrap()
                .iter()
                .map(|c| c["name"].as_str().unwrap_or("").to_owned())
                .collect();
            names.sort();
            names
        }

        pub fn get(&self, name: &str) -> Option<Value> {
            self.cookies
                .lock()
                .unwrap()
                .iter()
                .find(|c| c["name"] == name)
                .cloned()
        }
    }

    /// 심는 값(`CookieParam`)을 브라우저가 돌려주는 모양으로 바꾼다.
    fn as_cookie(p: &Value) -> Value {
        let mut c = p.clone();
        if c["domain"].is_null()
            && let Some(u) = c["url"].as_str().and_then(|u| url::Url::parse(u).ok())
        {
            c["domain"] = json!(u.host_str().unwrap_or(""));
        }
        c.as_object_mut().unwrap().remove("url");
        if c["expires"].is_null() {
            c["expires"] = json!(-1);
            c["session"] = json!(true);
        } else {
            c["session"] = json!(false);
        }
        c
    }

    impl CookiePort for Jar {
        fn all(&self) -> BoxFut<'_, Result<Vec<Value>, String>> {
            Box::pin(async move { Ok(self.cookies.lock().unwrap().clone()) })
        }
        fn set(&self, cookies: Vec<Value>) -> BoxFut<'_, Result<(), String>> {
            Box::pin(async move {
                self.sets.fetch_add(1, Ordering::SeqCst);
                if cookies.len() > 1 && self.reject_batches.load(Ordering::SeqCst) {
                    return Err("묶음을 받지 않는다".into());
                }
                let bad = self.reject_name.lock().unwrap().clone();
                if cookies
                    .iter()
                    .any(|c| Some(c["name"].as_str().unwrap_or("")) == bad.as_deref())
                {
                    return Err("받지 않는 쿠키".into());
                }
                let mut jar = self.cookies.lock().unwrap();
                for p in &cookies {
                    let c = as_cookie(p);
                    jar.retain(|old| key_of(old) != key_of(&c));
                    jar.push(c);
                }
                Ok(())
            })
        }
    }

    pub struct FakeSession {
        pub jar: Arc<Jar>,
        pub running: AtomicBool,
        pub busy: AtomicBool,
        pub epoch: AtomicU64,
        pub activity: AtomicU64,
        pub dumps: AtomicUsize,
    }

    impl FakeSession {
        pub fn new(jar: Arc<Jar>) -> Arc<Self> {
            Arc::new(Self {
                jar,
                running: AtomicBool::new(true),
                busy: AtomicBool::new(false),
                epoch: AtomicU64::new(0),
                activity: AtomicU64::new(0),
                dumps: AtomicUsize::new(0),
            })
        }
    }

    impl SessionBrowser for FakeSession {
        fn running(&self) -> bool {
            self.running.load(Ordering::SeqCst)
        }
        fn session_epoch(&self) -> u64 {
            self.epoch.load(Ordering::SeqCst)
        }
        fn activity(&self) -> u64 {
            self.activity.load(Ordering::SeqCst)
        }
        fn dump(&self) -> BoxFut<'_, Option<Vec<Value>>> {
            Box::pin(async move {
                if !self.running() || self.busy.load(Ordering::SeqCst) {
                    return None;
                }
                self.dumps.fetch_add(1, Ordering::SeqCst);
                Some(self.jar.cookies.lock().unwrap().clone())
            })
        }
    }

    /// 금고 가짜(이름 → 값).
    #[derive(Default)]
    pub struct MemVault {
        pub values: Mutex<HashMap<String, String>>,
        pub writes: AtomicUsize,
        pub fail_writes: AtomicBool,
    }

    impl Vault for MemVault {
        fn read<'a>(&'a self, name: &'a str) -> BoxFut<'a, anyhow::Result<Option<String>>> {
            Box::pin(async move { Ok(self.values.lock().unwrap().get(name).cloned()) })
        }
        fn write<'a>(&'a self, name: &'a str, value: &'a str) -> BoxFut<'a, anyhow::Result<()>> {
            Box::pin(async move {
                anyhow::ensure!(!self.fail_writes.load(Ordering::SeqCst), "쓸 수 없다");
                self.writes.fetch_add(1, Ordering::SeqCst);
                self.values
                    .lock()
                    .unwrap()
                    .insert(name.to_owned(), value.to_owned());
                Ok(())
            })
        }
        fn remove<'a>(&'a self, name: &'a str) -> BoxFut<'a, anyhow::Result<()>> {
            Box::pin(async move {
                self.values.lock().unwrap().remove(name);
                Ok(())
            })
        }
    }

    /// 저장소의 계정을 일반 프로필로 읽는다(시험용: 내장 사이트는 없다).
    pub fn accounts_from(
        store: &Arc<Mutex<Store>>,
    ) -> impl Fn() -> Vec<Kept> + Send + Sync + 'static {
        let store = store.clone();
        move || {
            store
                .lock()
                .unwrap()
                .site_accounts()
                .unwrap_or_default()
                .into_iter()
                .filter_map(|a| {
                    let url = a
                        .login_url
                        .clone()
                        .unwrap_or_else(|| format!("https://{}/", a.site));
                    let site = SiteProfile::generic(&url::Url::parse(&url).ok()?)
                        .ok()?
                        .with_account(&a.realm, a.marker_cookie.as_deref());
                    Some(Kept { account: a, site })
                })
                .collect()
        }
    }

    /// 브라우저가 주는 모양의 쿠키.
    pub fn cookie(name: &str, value: &str, domain: &str, session: bool) -> Value {
        json!({
            "name": name,
            "value": value,
            "domain": domain,
            "path": "/",
            "expires": if session { -1.0 } else { 4_102_444_800.0 },
            "size": name.len() + value.len(),
            "httpOnly": true,
            "secure": true,
            "session": session,
            "sameSite": "Lax",
            "priority": "Medium",
            "sourceScheme": "Secure",
            "sourcePort": 443,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering;

    use lucia_store::NewSiteAccount;

    use super::testing::*;
    use super::*;

    const SID: &str = "s3cr3t-session-value-0001";
    const CSRF: &str = "csrf-token-value-0002";

    struct TempDir(std::path::PathBuf);

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    struct World {
        /// 저장소 파일이 든 곳(비밀이 저장소에 남지 않았는지 파일째로 뒤진다).
        dir: TempDir,
        store: Arc<Mutex<Store>>,
        jar: Arc<Jar>,
        browser: Arc<FakeSession>,
        vault: Arc<MemVault>,
        stash: Arc<Stash>,
    }

    /// 계정 하나(lms.example.org, 표지 `sid`, 로그인됨)와 그 쿠키가 든 브라우저.
    fn world() -> World {
        let dir = TempDir(
            std::env::temp_dir().join(format!("lucia-stash-{}", uuid::Uuid::new_v4().simple())),
        );
        std::fs::create_dir_all(&dir.0).unwrap();
        let store = Arc::new(Mutex::new(Store::open(dir.0.join("lucia.sqlite")).unwrap()));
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
            s.set_site_account_marker("lms.example.org", Some("sid"), now)
                .unwrap();
            s.set_site_account_state("lms.example.org", SessionState::Ok, "", true, now)
                .unwrap();
        }
        let jar = Jar::with(vec![
            cookie("sid", SID, "lms.example.org", true),
            cookie("csrf", CSRF, ".example.org", false),
            cookie(
                "other",
                "elsewhere-value-0003",
                "tracker.example.net",
                false,
            ),
        ]);
        let browser = FakeSession::new(jar.clone());
        let vault = Arc::new(MemVault::default());
        let stash = Stash::new(
            browser.clone(),
            vault.clone(),
            store.clone(),
            accounts_from(&store),
        );
        World {
            dir,
            store,
            jar,
            browser,
            vault,
            stash,
        }
    }

    fn session(w: &World) -> lucia_store::SiteSession {
        w.store
            .lock()
            .unwrap()
            .site_session("lms.example.org")
            .unwrap()
            .unwrap()
    }

    /// 저장소 어디에도 그 글이 없다: 저장소 파일(과 그 곁의 기록 파일)을 통째로 뒤진다.
    fn assert_absent_from_store(w: &World, needle: &str) {
        let mut files = 0;
        for entry in std::fs::read_dir(&w.dir.0).unwrap() {
            let bytes = std::fs::read(entry.unwrap().path()).unwrap();
            files += 1;
            assert!(
                !bytes
                    .windows(needle.len())
                    .any(|part| part == needle.as_bytes()),
                "저장소에 비밀이 남았다"
            );
        }
        assert!(files > 0, "저장소 파일이 있어야 뒤진 것이다");
    }

    #[tokio::test]
    async fn stash_keeps_only_realm_cookies_and_never_touches_the_store() {
        let w = world();
        assert_eq!(w.stash.save_all().await, 1);
        let name = secret_name("site-lms-example-org-00000000");
        assert_eq!(name, "site-lms-example-org-00000000-cookies");
        let raw = w.vault.values.lock().unwrap().get(&name).cloned().unwrap();
        let body: Value = serde_json::from_str(&raw).unwrap();
        let names: Vec<&str> = body["cookies"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["name"].as_str().unwrap())
            .collect();
        // 영역(같은 등록 도메인) 안의 것만, 열쇠 순으로. 다른 곳의 쿠키는 없다.
        assert_eq!(names, ["csrf", "sid"]);
        assert!(!raw.contains("elsewhere-value-0003"));
        assert!(body["cookies"][0]["size"].is_null(), "남기는 칸만 둔다");
        // 저장소에는 개수와 때만 있다.
        let s = session(&w);
        assert_eq!(s.stash_count, 2);
        assert!(s.stashed_at.is_some());
        for secret in [SID, CSRF] {
            assert_absent_from_store(&w, secret);
        }
        // 뒤지는 방법이 눈먼 것이 아닌지: 저장소에 적은 글은 찾아낸다.
        w.store
            .lock()
            .unwrap()
            .add_activity("test", "canary-0000-in-the-store", None, Utc::now())
            .unwrap();
        let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            assert_absent_from_store(&w, "canary-0000-in-the-store")
        }));
        assert!(found.is_err(), "저장소에 적은 글을 찾지 못했다");
    }

    #[tokio::test]
    async fn unchanged_cookies_are_not_written_again_and_ticks_follow_epoch_and_activity() {
        let w = world();
        // 브라우저가 뜨고 아무 일도 없었다: 볼 것이 없다.
        assert_eq!(w.stash.tick().await, 0);
        assert_eq!(w.browser.dumps.load(Ordering::SeqCst), 0);
        // 로그인 차례가 바뀌면 바로 갈무리한다.
        w.browser.epoch.store(1, Ordering::SeqCst);
        assert_eq!(w.stash.tick().await, 1);
        assert_eq!(w.vault.writes.load(Ordering::SeqCst), 1);
        // 그 뒤 그대로면 읽지도 않는다.
        assert_eq!(w.stash.tick().await, 0);
        assert_eq!(w.browser.dumps.load(Ordering::SeqCst), 1);
        // 브라우저를 썼어도 간격 안이면 기다린다.
        w.browser.activity.store(5, Ordering::SeqCst);
        assert_eq!(w.stash.tick().await, 0);
        assert_eq!(w.browser.dumps.load(Ordering::SeqCst), 1);
        // 간격이 지난 것으로 치면 읽는다. 내용이 같으면 쓰지 않는다.
        w.stash.seen.lock().unwrap().saved = Some(Instant::now() - SAVE_GAP);
        assert_eq!(w.stash.tick().await, 0);
        assert_eq!(w.browser.dumps.load(Ordering::SeqCst), 2);
        assert_eq!(w.vault.writes.load(Ordering::SeqCst), 1);
        // 쿠키가 바뀌었으면 쓴다.
        w.jar.cookies.lock().unwrap().push(cookie(
            "fresh",
            "fresh-value-0004",
            "lms.example.org",
            true,
        ));
        w.browser.activity.store(6, Ordering::SeqCst);
        w.stash.seen.lock().unwrap().saved = Some(Instant::now() - SAVE_GAP);
        assert_eq!(w.stash.tick().await, 1);
        assert_eq!(session(&w).stash_count, 3);
        // 다른 조작이 브라우저를 쥐고 있으면 건너뛰고, 다음에 다시 본다.
        w.browser.epoch.store(2, Ordering::SeqCst);
        w.browser.busy.store(true, Ordering::SeqCst);
        assert_eq!(w.stash.tick().await, 0);
        w.browser.busy.store(false, Ordering::SeqCst);
        w.jar
            .cookies
            .lock()
            .unwrap()
            .retain(|c| c["name"] != "fresh");
        assert_eq!(w.stash.tick().await, 1);
        // 꺼진 브라우저는 띄우지 않는다.
        w.browser.running.store(false, Ordering::SeqCst);
        w.browser.epoch.store(3, Ordering::SeqCst);
        assert_eq!(w.stash.tick().await, 0);
        assert_eq!(w.stash.save_all().await, 0);
    }

    #[tokio::test]
    async fn only_sessions_known_to_be_logged_in_are_stashed() {
        let w = world();
        // 표지가 브라우저에 없으면 갈무리하지 않는다(풀린 쿠키로 덮지 않는다).
        w.jar.cookies.lock().unwrap().retain(|c| c["name"] != "sid");
        assert_eq!(w.stash.save_all().await, 0);
        assert!(w.vault.values.lock().unwrap().is_empty());
        // 풀렸다고 알고 있는 계정도 갈무리하지 않는다.
        w.jar
            .cookies
            .lock()
            .unwrap()
            .push(cookie("sid", SID, "lms.example.org", true));
        w.store
            .lock()
            .unwrap()
            .set_site_account_state(
                "lms.example.org",
                SessionState::Expired,
                "",
                false,
                Utc::now(),
            )
            .unwrap();
        assert_eq!(w.stash.save_all().await, 0);
        // 끄면 하지 않는다.
        w.store
            .lock()
            .unwrap()
            .set_site_account_state("lms.example.org", SessionState::Ok, "", false, Utc::now())
            .unwrap();
        w.store
            .lock()
            .unwrap()
            .set_setting(STASH_KEY, "off", Utc::now())
            .unwrap();
        assert!(!w.stash.enabled());
        assert_eq!(w.stash.save_all().await, 0);
        w.store
            .lock()
            .unwrap()
            .set_setting(STASH_KEY, "on", Utc::now())
            .unwrap();
        // 금고에 쓰지 못하면 적지 않는다.
        w.vault.fail_writes.store(true, Ordering::SeqCst);
        assert_eq!(w.stash.save_all().await, 0);
        assert!(
            w.store
                .lock()
                .unwrap()
                .site_session("lms.example.org")
                .unwrap()
                .is_none()
        );
        w.vault.fail_writes.store(false, Ordering::SeqCst);
        assert_eq!(w.stash.save_all().await, 1);
    }

    #[tokio::test]
    async fn restore_brings_back_only_what_is_missing_inside_the_realm() {
        let w = world();
        assert_eq!(w.stash.save_all().await, 1);
        // 브라우저가 죽어 세션 쿠키를 잃었다(기한 있는 것은 남았고, 그 사이 값이 바뀌었다).
        *w.jar.cookies.lock().unwrap() = vec![
            cookie("csrf", "newer-csrf-value-0005", ".example.org", false),
            cookie(
                "other",
                "elsewhere-value-0003",
                "tracker.example.net",
                false,
            ),
        ];
        assert_eq!(w.stash.restore(w.jar.as_ref()).await, 1);
        assert_eq!(w.jar.names(), ["csrf", "other", "sid"]);
        let sid = w.jar.get("sid").unwrap();
        assert_eq!(sid["value"], SID);
        assert_eq!(sid["session"], true, "세션 쿠키는 세션 쿠키로 돌아온다");
        assert_eq!(
            sid["domain"], "lms.example.org",
            "호스트 쿠키는 호스트 쿠키로"
        );
        assert_eq!(sid["httpOnly"], true);
        assert_eq!(sid["secure"], true);
        assert_eq!(sid["sameSite"], "Lax");
        // 브라우저에 있던 것은 덮지 않는다.
        assert_eq!(w.jar.get("csrf").unwrap()["value"], "newer-csrf-value-0005");
        let s = session(&w);
        assert_eq!(s.restore_count, 1);
        assert!(s.restored_at.is_some());
        // 활동 기록에는 개수만 남는다.
        for secret in [SID, CSRF] {
            assert_absent_from_store(&w, secret);
        }
        // 표지가 남아 있으면 손대지 않는다(금고도 읽지 않는다).
        let before = w.jar.sets.load(Ordering::SeqCst);
        assert_eq!(w.stash.restore(w.jar.as_ref()).await, 0);
        assert_eq!(w.jar.sets.load(Ordering::SeqCst), before);
    }

    #[tokio::test]
    async fn restore_skips_logged_out_accounts_shrunk_realms_and_expired_cookies() {
        let w = world();
        w.jar.cookies.lock().unwrap().push(json!({
            "name": "old", "value": "expired-value-0006", "domain": "lms.example.org", "path": "/",
            "expires": 1_000.0, "httpOnly": false, "secure": true, "session": false,
        }));
        assert_eq!(w.stash.save_all().await, 1);
        *w.jar.cookies.lock().unwrap() = Vec::new();
        // 풀렸다고 알고 있으면 되살리지 않는다(사용자가 로그아웃한 것을 되돌리지 않는다).
        w.store
            .lock()
            .unwrap()
            .set_site_account_state(
                "lms.example.org",
                SessionState::Expired,
                "",
                false,
                Utc::now(),
            )
            .unwrap();
        assert_eq!(w.stash.restore(w.jar.as_ref()).await, 0);
        assert!(w.jar.names().is_empty());
        // 끄면 되살리지 않는다.
        w.store
            .lock()
            .unwrap()
            .set_site_account_state("lms.example.org", SessionState::Ok, "", false, Utc::now())
            .unwrap();
        w.store
            .lock()
            .unwrap()
            .set_setting(STASH_KEY, "off", Utc::now())
            .unwrap();
        assert_eq!(w.stash.restore(w.jar.as_ref()).await, 0);
        w.store.lock().unwrap().delete_setting(STASH_KEY).unwrap();
        // 기한이 지난 것은 빼고 되살린다. 묶음이 거절되면 하나씩 심는다.
        w.jar.reject_batches.store(true, Ordering::SeqCst);
        assert_eq!(w.stash.restore(w.jar.as_ref()).await, 2);
        assert_eq!(w.jar.names(), ["csrf", "sid"]);
        // 영역 밖이 된 쿠키는 되살리지 않는다: 금고의 것에 영역 밖 쿠키를 끼워 넣어 본다.
        let name = secret_name("site-lms-example-org-00000000");
        let mut body: Value = serde_json::from_str(&w.vault.values.lock().unwrap()[&name]).unwrap();
        body["cookies"].as_array_mut().unwrap().push(cookie(
            "planted",
            "planted-value-0007",
            "evil.example.net",
            true,
        ));
        w.vault
            .values
            .lock()
            .unwrap()
            .insert(name.clone(), body.to_string());
        *w.jar.cookies.lock().unwrap() = Vec::new();
        assert_eq!(w.stash.restore(w.jar.as_ref()).await, 2);
        assert!(w.jar.get("planted").is_none());
        // 읽을 수 없는 갈무리는 건너뛴다.
        w.vault
            .values
            .lock()
            .unwrap()
            .insert(name, "{broken".into());
        *w.jar.cookies.lock().unwrap() = Vec::new();
        assert_eq!(w.stash.restore(w.jar.as_ref()).await, 0);
    }

    #[tokio::test]
    async fn dropping_a_stash_removes_the_secret_and_the_record() {
        let w = world();
        assert_eq!(w.stash.save_all().await, 1);
        w.store
            .lock()
            .unwrap()
            .set_site_session_keep("lms.example.org", Some(30), Utc::now())
            .unwrap();
        // 갈무리만 지운다: 수명 설정은 남는다.
        assert!(
            w.stash
                .drop_stash("lms.example.org", "site-lms-example-org-00000000", false)
                .await
                .unwrap()
        );
        assert!(w.vault.values.lock().unwrap().is_empty());
        let s = session(&w);
        assert_eq!(
            (s.stashed_at, s.stash_count, s.keep_days),
            (None, 0, Some(30))
        );
        assert!(
            !w.stash
                .drop_stash("lms.example.org", "site-lms-example-org-00000000", false)
                .await
                .unwrap()
        );
        // 지운 뒤에는 같은 쿠키라도 다시 갈무리한다(지문을 잊었다).
        assert_eq!(w.stash.save_all().await, 1);
        // 계정을 잊으면 줄까지 지운다.
        assert!(
            w.stash
                .drop_stash("lms.example.org", "site-lms-example-org-00000000", true)
                .await
                .unwrap()
        );
        assert!(
            w.store
                .lock()
                .unwrap()
                .site_session("lms.example.org")
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn session_cookies_get_the_account_lifetime_and_others_the_default() {
        let w = world();
        let cookies = vec![
            cookie("sid", SID, "lms.example.org", true),
            cookie("sso", "sso-value-0008", ".example.org", true),
            cookie("csrf", CSRF, ".example.org", false),
            cookie("guest", "guest-value-0009", "shop.example.net", true),
        ];
        let day = 24.0 * 3600.0;
        let names = |list: &[Value]| -> Vec<String> {
            list.iter()
                .map(|c| c["name"].as_str().unwrap().to_owned())
                .collect()
        };
        // 고르지 않았으면 계정 영역은 7일, 나머지는 준 기본값이다. 기한 있는 쿠키는 넣지 않는다.
        let plan = w.stash.keep_plan(&cookies, 1_000.0, 24 * 3600);
        assert_eq!(plan.len(), 2);
        assert_eq!(names(&plan[0].0), ["sid", "sso"]);
        assert_eq!(plan[0].1, 1_000.0 + 7.0 * day);
        assert_eq!(names(&plan[1].0), ["guest"]);
        assert_eq!(plan[1].1, 1_000.0 + day);
        // 계정마다 고른 값을 쓴다.
        w.store
            .lock()
            .unwrap()
            .set_site_session_keep("lms.example.org", Some(30), Utc::now())
            .unwrap();
        assert_eq!(keep_days(&w.store.lock().unwrap(), "lms.example.org"), 30);
        let plan = w.stash.keep_plan(&cookies, 0.0, 24 * 3600);
        assert_eq!(plan[0].1, 30.0 * day);
        // 계정 수명이 기본값과 같으면 한 묶음이 된다.
        w.store
            .lock()
            .unwrap()
            .set_site_session_keep("lms.example.org", Some(1), Utc::now())
            .unwrap();
        let plan = w.stash.keep_plan(&cookies, 0.0, 24 * 3600);
        assert_eq!(plan.len(), 1);
        assert_eq!(names(&plan[0].0), ["sid", "sso", "guest"]);
    }

    #[test]
    fn cookie_params_keep_host_only_domain_and_expiry_shapes() {
        let now = 2_000_000_000.0;
        // 호스트 쿠키: url로 쓴다(도메인 쿠키로 바뀌지 않게). 세션 쿠키는 기한이 없다.
        let p = cookie_param(&cookie("sid", "v", "lms.example.org", true), now, None).unwrap();
        assert_eq!(p["url"], "https://lms.example.org/");
        assert!(p["domain"].is_null());
        assert!(p["expires"].is_null());
        assert_eq!(p["sourcePort"], 443);
        // 도메인 쿠키: domain으로 쓴다. 기한은 그대로.
        let p = cookie_param(&cookie("csrf", "v", ".example.org", false), now, None).unwrap();
        assert_eq!(p["domain"], ".example.org");
        assert!(p["url"].is_null());
        assert_eq!(p["expires"], 4_102_444_800.0);
        // 기한이 지났으면 심지 않는다.
        let mut old = cookie("old", "v", "lms.example.org", false);
        old["expires"] = json!(now - 1.0);
        assert!(cookie_param(&old, now, None).is_none());
        // 안전하지 않은 호스트 쿠키는 http로.
        let mut plain = cookie("plain", "v", "lms.example.org", true);
        plain["secure"] = json!(false);
        plain["sourceScheme"] = json!("NonSecure");
        assert_eq!(
            cookie_param(&plain, now, None).unwrap()["url"],
            "http://lms.example.org/"
        );
        // 분할 키가 다르면 다른 쿠키다.
        let mut parted = cookie("sid", "v", "lms.example.org", true);
        parted["partitionKey"] =
            json!({"topLevelSite": "https://example.net", "hasCrossSiteAncestor": true});
        assert_ne!(
            key_of(&parted),
            key_of(&cookie("sid", "v", "lms.example.org", true))
        );
        assert_eq!(
            cookie_param(&parted, now, None).unwrap()["partitionKey"]["topLevelSite"],
            "https://example.net"
        );
        // 이름이 길어 자격 증명 이름이 될 수 없으면 지문으로 바꾼다.
        let long = secret_name(&"a".repeat(125));
        assert!(crate::credentials::valid_name(&long));
        assert!(long.starts_with("site-cookies-"));
    }
}
