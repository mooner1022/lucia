//! 2단계 수단(결정 0080, C2-나): 로그인에 인증 코드 단계가 나오면 계정의 수단을 차례로 해 본다.
//!
//! - **TOTP**: 사용자가 관리 화면에서 넣어 둔 비밀(계정의 자격 증명 이름에 `-totp`를 붙인 자격 증명)로 데몬이
//!   지금 칸의 코드를 만들어 넣는다. 칸이 5초도 안 남았으면 다음 칸을 기다린다. 사이트가 받지 않으면 다음 칸을
//!   기다려 한 번만 다시 하고, 또 받지 않으면 다음 수단으로 간다.
//! - **메일**: 로그인을 시작한 때(30초 여유) 뒤에 계정의 발신자에게서 온 가장 새 메일에서 코드를 뽑는다(Gmail,
//!   모델 없음). 10초마다, 3분까지 기다린다. Gmail이 연결돼 있지 않거나 발신자가 비었으면 건너뛴다.
//!   메일의 확인 링크는 열지 않는다(코드만).
//! - **카드**: 늘 맨 끝이다. 사람이 대화 중인 길에서만 지금의 코드 카드를 올린다. 사람 없는 재로그인(위임·감시)은
//!   자동 수단으로 넘지 못하면 "사람 필요"로 남는다. 수단을 하나도 고르지 않은 계정은 전과 같다(어느 길이든 카드).
//!
//! 비밀과 코드는 마스킹에 등록하고 어디에도 남기지 않는다. 활동 기록과 답에는 수단의 이름만 남는다. 자동 수단을
//! 해 보는 동안은 코드 대기처럼 브라우저를 붙잡는다(다른 실행이 페이지를 옮기지 않게).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use lucia_store::AccountFactors;

use super::*;

/// TOTP 비밀의 자격 증명 이름 = 계정의 자격 증명 이름 + 이것.
pub const TOTP_SUFFIX: &str = "-totp";

/// 계정의 TOTP 자격 증명 이름.
pub fn totp_credential(credential: &str) -> String {
    format!("{credential}{TOTP_SUFFIX}")
}

/// 관리 화면의 순서 고르기: (보내는 값, 수단, 이름). 카드는 늘 맨 끝이라 목록에 없다.
pub const ORDERS: [(&str, &[&str], &str); 5] = [
    ("card", &[], "카드만"),
    ("totp", &["totp"], "TOTP → 카드"),
    ("mail", &["mail"], "메일 → 카드"),
    ("totp_mail", &["totp", "mail"], "TOTP → 메일 → 카드"),
    ("mail_totp", &["mail", "totp"], "메일 → TOTP → 카드"),
];

/// 관리 화면의 알림 글.
pub const TOTP_NOTE: &str =
    "TOTP 비밀을 넣으면 이 계정의 2단계가 비밀번호와 같은 금고에 들어갑니다.";
pub const MAIL_NOTE: &str =
    "메일을 켜면 로그인할 때 데몬이 그 발신자의 메일을 읽어 코드를 뽑습니다(모델은 보지 않습니다).";

/// 수단 목록의 순서 값(`ORDERS`의 첫 칸). 맞는 것이 없으면 `card`.
pub fn order_key(factors: &[String]) -> &'static str {
    ORDERS
        .iter()
        .find(|(_, f, _)| f.len() == factors.len() && f.iter().zip(factors).all(|(a, b)| a == b))
        .map_or("card", |(k, _, _)| k)
}

/// 수단의 사람 이름.
fn factor_name(f: &str) -> &'static str {
    match f {
        "totp" => "TOTP",
        _ => "메일",
    }
}

/// 상태 화면에 싣는 수단(비밀은 없다: TOTP 비밀은 들어 있는지만).
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize)]
pub struct FactorStatus {
    /// `totp`·`mail`, 해 볼 차례대로(카드는 늘 끝).
    pub factors: Vec<String>,
    pub mail_sender: String,
    /// TOTP 비밀이 들어 있다.
    pub totp: bool,
}

/// 메일 수단이 코드를 찾는 곳(실제는 Gmail).
pub trait MailCodes: Send + Sync {
    /// 지금 쓸 수 있는가(Gmail이 연결돼 있다).
    fn ready(&self) -> bool;
    /// `sender`에게서 `since` 뒤에 온 가장 새 메일의 코드. 값은 데몬만 쓴다.
    fn code_from<'a>(
        &'a self,
        sender: &'a str,
        since: DateTime<Utc>,
    ) -> BoxFut<'a, Result<Option<String>, String>>;
}

/// Gmail로 찾는 [`MailCodes`].
pub struct GmailCodes {
    pub assist: lucia_precheck::google::assist::GoogleAssist<crate::google_auth::GoogleAuth>,
    pub auth: Arc<crate::google_auth::GoogleAuth>,
}

impl MailCodes for GmailCodes {
    fn ready(&self) -> bool {
        self.auth.connected()
    }

    fn code_from<'a>(
        &'a self,
        sender: &'a str,
        since: DateTime<Utc>,
    ) -> BoxFut<'a, Result<Option<String>, String>> {
        Box::pin(async move {
            self.assist
                .login_code_from(sender, since)
                .await
                .map_err(|e| e.to_string())
        })
    }
}

/// [`SiteLogins`]가 들고 있는 수단의 상태.
#[derive(Default)]
pub struct FactorState {
    mail: OnceLock<Arc<dyn MailCodes>>,
    /// 자동 수단을 해 보는 중(브라우저를 붙잡는다).
    hold: AtomicBool,
}

/// 붙잡기를 끝낸다(어떻게 끝나든, 취소돼도).
struct Hold<'a>(&'a AtomicBool);

impl<'a> Hold<'a> {
    fn new(flag: &'a AtomicBool) -> Self {
        flag.store(true, Ordering::SeqCst);
        Self(flag)
    }
}

impl Drop for Hold<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// 메일을 기다리는 시간과 간격, 로그인 시작 앞의 여유 [제안: 설계서].
const MAIL_WAIT_SECS: i64 = 180;
const MAIL_POLL_SECS: i64 = 10;
const MAIL_GRACE_SECS: i64 = 30;
/// TOTP 칸이 이만큼도 안 남았으면 다음 칸을 기다린다.
const TOTP_MIN_LEFT: i64 = 5;

#[cfg(test)]
thread_local! {
    /// 시험의 시계: (시작 시각, 그때의 tokio 시각). 멈춘 tokio 시계와 함께 흐른다.
    pub(super) static FAKE_NOW: std::cell::Cell<Option<(DateTime<Utc>, tokio::time::Instant)>> =
        const { std::cell::Cell::new(None) };
}

/// 지금 시각(시험은 멈춘 tokio 시계를 따른다).
pub(super) fn now() -> DateTime<Utc> {
    #[cfg(test)]
    if let Some((base, at)) = FAKE_NOW.with(std::cell::Cell::get) {
        return base + Duration::from_std(at.elapsed()).unwrap_or_default();
    }
    Utc::now()
}

async fn sleep_secs(secs: i64) {
    if secs > 0 {
        tokio::time::sleep(std::time::Duration::from_secs(secs as u64)).await;
    }
}

/// 수단 하나를 해 본 결과.
enum Try {
    Passed,
    /// 넘지 못했다(다음 수단으로). 사람에게 보일 까닭(값은 없다).
    Skip(String),
    /// 사이트가 코드를 받지 않았다(다음 수단으로).
    Refused(String),
    /// 코드를 넣은 뒤 사이트가 다른 단계를 띄웠다(사람 확인, 영역 밖): 더 하지 않는다.
    Stop(LoginResult),
}

/// 2단계를 해 본 결과.
pub(super) enum Second {
    /// 자동 수단으로 넘었다(수단의 이름).
    Passed(&'static str),
    /// 카드를 올렸다(사람이 대화 중인 길). 사람에게 보일 안내.
    Card(String),
    /// 자동 수단으로 넘지 못했고 사람이 없다: "사람 필요"로 남겼다. 까닭.
    Unattended(String),
    /// 코드를 넣은 뒤 사이트가 다른 단계를 띄웠다.
    Stop(LoginResult),
}

impl SiteLogins {
    /// 메일 수단이 쓸 Gmail을 단다(데몬이 Google과 함께 뜰 때 한 번).
    pub fn set_mail(&self, mail: Arc<dyn MailCodes>) {
        let _ = self.factors.mail.set(mail);
    }

    /// 자동 수단을 해 보는 중인가(브라우저를 붙잡는다).
    pub(super) fn factor_hold(&self) -> bool {
        self.factors.hold.load(Ordering::SeqCst)
    }

    fn account_factors(&self, id: &str) -> AccountFactors {
        self.store()
            .site_account_factors(id)
            .ok()
            .flatten()
            .unwrap_or_default()
    }

    /// 계정의 수단(상태 화면). `credential`은 계정의 자격 증명 이름.
    pub(super) fn factor_status(&self, id: &str, credential: &str) -> FactorStatus {
        let f = self.account_factors(id);
        FactorStatus {
            factors: f.factors,
            mail_sender: f.mail_sender,
            totp: self.secrets.exists(&totp_credential(credential)),
        }
    }

    /// 사람 없이 해 볼 수 있는 2단계 수단이 있는가: 메일 수단을 골랐거나, 비밀이 들어 있는 TOTP 수단을 골랐다.
    /// (밤의 로그인 점검이 코드 단계에 닿았던 계정을 다시 로그인할지 가를 때 쓴다.)
    pub(in crate::browser) fn has_auto_factor(&self, site: &SiteProfile) -> bool {
        self.account_factors(&site.id)
            .factors
            .iter()
            .any(|f| match f.as_str() {
                "totp" => self
                    .secrets
                    .exists(&totp_credential(&self.credential(site))),
                _ => true,
            })
    }

    /// 수단을 다 해 보는 데 더 줄 시간(입력한 로그인의 시간 한도에 더한다. 기다림은 한도에서 빼고 센다).
    pub(super) fn factor_allowance(&self, site: &SiteProfile) -> std::time::Duration {
        let secs: i64 = self
            .account_factors(&site.id)
            .factors
            .iter()
            .map(|f| match f.as_str() {
                "totp" => 3 * crate::totp::step_secs(),
                _ => MAIL_WAIT_SECS + 2 * MAIL_POLL_SECS,
            })
            .sum();
        std::time::Duration::from_secs(secs.max(0) as u64)
    }

    /// 개발 점검(`browser-check`의 otp 분기)이 시험 계정의 로그인을 저장할 때 쓴다. 운영 경로는 부르지 않는다.
    pub async fn save_for_check(
        &self,
        site: &SiteProfile,
        username: &str,
        password: &str,
    ) -> anyhow::Result<()> {
        self.save(site, username, password).await
    }

    /// 수단의 순서와 메일 발신자를 바꾼다(관리 화면). `order`는 [`ORDERS`]의 값.
    pub fn set_factors(&self, id: &str, order: &str, mail_sender: &str) -> Result<(), String> {
        let site = self.site(id).ok_or_else(|| format!("모르는 계정: {id}"))?;
        let factors = ORDERS
            .iter()
            .find(|(k, _, _)| *k == order)
            .map(|(_, f, _)| *f)
            .ok_or("모르는 순서다")?;
        let sender = mail_sender.trim();
        if !sender.is_empty() && !lucia_precheck::google::assist::valid_sender(sender) {
            return Err(
                "발신자는 주소(name@example.com)나 도메인(@example.com)으로 넣어 주세요".into(),
            );
        }
        if factors.contains(&"mail") && sender.is_empty() {
            return Err("메일 수단을 쓰려면 발신자를 넣어 주세요".into());
        }
        self.ensure_account(&site);
        self.store()
            .set_site_account_factors(&site.id, factors, sender, Utc::now())
            .map_err(|e| e.to_string())?;
        self.activity(
            "login_factor",
            &format!(
                "{}의 2단계 수단을 바꿈: {}",
                site.display(),
                ORDERS
                    .iter()
                    .find(|(k, _, _)| *k == order)
                    .map_or("", |(_, _, n)| n)
            ),
            None,
        );
        Ok(())
    }

    /// TOTP 비밀을 넣는다(관리 화면, 집 안에서만). 받은 글은 base32나 `otpauth://totp/…` 주소다. 값은 금고에만 둔다.
    pub async fn set_totp_secret(&self, id: &str, input: &str) -> Result<(), String> {
        let site = self.site(id).ok_or_else(|| format!("모르는 계정: {id}"))?;
        // 거절하더라도 받은 글이 어디에도 새지 않게 먼저 가림 목록에 넣는다(빈 글·짧은 글은 넣지 않는다).
        let raw = input.trim();
        if raw.chars().count() >= 8 {
            crate::mask::global().register(raw);
        }
        let secret = crate::totp::site_secret(raw)?;
        crate::mask::global().register(&secret);
        self.ensure_account(&site);
        let name = totp_credential(&self.credential(&site));
        self.secrets
            .write(&name, &secret)
            .await
            .map_err(|e| crate::mask::global().mask(&format!("저장하지 못했다: {e}")))?;
        self.activity(
            "login_factor",
            &format!("{}의 TOTP 비밀을 넣음(관리 화면)", site.display()),
            None,
        );
        Ok(())
    }

    /// TOTP 비밀을 지운다(관리 화면). 없었으면 `false`.
    pub async fn remove_totp_secret(&self, id: &str) -> Result<bool, String> {
        let site = self.site(id).ok_or_else(|| format!("모르는 계정: {id}"))?;
        let name = totp_credential(&self.credential(&site));
        if !self.secrets.exists(&name) {
            return Ok(false);
        }
        self.secrets
            .remove(&name)
            .await
            .map_err(|e| format!("지우지 못했다: {e}"))?;
        self.activity(
            "login_factor",
            &format!("{}의 TOTP 비밀을 지움(관리 화면)", site.display()),
            None,
        );
        Ok(true)
    }

    /// 계정을 잊을 때: TOTP 비밀을 지우고 수단을 처음대로 둔다(내장 사이트는 계정 줄이 남는다).
    pub(super) async fn forget_factors(&self, site: &SiteProfile) -> anyhow::Result<()> {
        let name = totp_credential(&self.credential(site));
        if self.secrets.exists(&name) {
            self.secrets.remove(&name).await?;
        }
        self.store()
            .set_site_account_factors(&site.id, &[], "", Utc::now())?;
        Ok(())
    }

    /// 코드 단계가 나왔다: 계정의 수단을 차례로 해 보고, 넘지 못하면 사람이 대화 중일 때만 카드를 올린다.
    /// `started`는 이 로그인을 시작한 때(메일은 그 뒤의 것만 본다).
    pub(super) async fn second_factor(
        &self,
        site: &SiteProfile,
        hint: &str,
        human: bool,
        started: DateTime<Utc>,
    ) -> Second {
        let account = self.account_factors(&site.id);
        if account.factors.is_empty() {
            // 수단을 고르지 않은 계정: 전과 같다(어느 길이든 카드).
            return Second::Card(self.request_code(site, hint));
        }
        let mut why: Vec<String> = Vec::new();
        let mut totp_refused = false;
        {
            let _hold = Hold::new(&self.factors.hold);
            for f in &account.factors {
                let tried = match f.as_str() {
                    "totp" => self.try_totp(site).await,
                    _ => self.try_mail(site, &account.mail_sender, started).await,
                };
                totp_refused |= f == "totp" && matches!(tried, Try::Refused(_));
                match tried {
                    Try::Passed => {
                        let how = if f == "totp" {
                            "TOTP로 2단계를 넘었다"
                        } else {
                            "메일의 코드로 2단계를 넘었다"
                        };
                        self.logged_in(site);
                        return Second::Passed(how);
                    }
                    Try::Skip(reason) | Try::Refused(reason) => {
                        self.activity(
                            "login_factor",
                            &format!("{} 2단계: {} 건너뜀({reason})", site.name, factor_name(f)),
                            None,
                        );
                        why.push(format!("{}: {reason}", factor_name(f)));
                    }
                    Try::Stop(r) => return Second::Stop(r),
                }
            }
        }
        let why = why.join(" · ");
        if human {
            self.activity(
                "login_code",
                &if totp_refused {
                    format!("{} 2단계: TOTP가 거절돼 카드로 묻는다", site.name)
                } else {
                    format!("{} 2단계: 자동 수단으로 넘지 못해 카드로 묻는다", site.name)
                },
                None,
            );
            return Second::Card(format!(
                "자동 수단으로 2단계를 넘지 못했습니다({why}). {}",
                self.request_code(site, hint)
            ));
        }
        let note = format!("2단계 인증을 자동 수단으로 넘지 못함({why})");
        self.mark(site, SessionState::NeedsHuman, &note, false);
        self.activity(
            "login_challenge",
            &format!(
                "{} 로그인: {note}. 사람이 없어 카드를 올리지 않음",
                site.name
            ),
            None,
        );
        self.episode(&format!(
            "[로그인] {}에 다시 로그인하다 2단계 인증을 자동 수단으로 넘지 못했다({why}). 사람이 대화 중일 때 다시 로그인을 요청하면 코드 카드로 묻는다.",
            site.name
        ));
        Second::Unattended(format!("{note}. 사람이 없어 코드를 묻지 않았다(사람 필요)"))
    }

    /// 지금(또는 다음) 칸의 TOTP 코드를 넣는다. 받지 않으면 다음 칸을 기다려 한 번만 다시 한다.
    async fn try_totp(&self, site: &SiteProfile) -> Try {
        let name = totp_credential(&self.credential(site));
        if !self.secrets.exists(&name) {
            return Try::Skip("TOTP 비밀이 들어 있지 않다".into());
        }
        let secret = match self.secrets.read(&name).await {
            Ok(Some(s)) => s,
            _ => return Try::Skip("TOTP 비밀을 읽지 못했다".into()),
        };
        crate::mask::global().register(&secret);
        let mut last: Option<i64> = None;
        for _ in 0..2 {
            let t = now().timestamp();
            let step = match last {
                // 받지 않았다: 다음 칸을 기다린다(같은 칸의 코드는 같다).
                Some(prev) => {
                    sleep_secs((prev + 1) * crate::totp::step_secs() - t).await;
                    prev + 1
                }
                None if crate::totp::seconds_left(t) < TOTP_MIN_LEFT => {
                    sleep_secs(crate::totp::seconds_left(t)).await;
                    crate::totp::step_of(t) + 1
                }
                None => crate::totp::step_of(t),
            };
            let Some(code) = crate::totp::code_for_step(&secret, step) else {
                return Try::Skip("TOTP 비밀이 base32가 아니다".into());
            };
            crate::mask::global().register(&code);
            match self.browser.submit_code(site, &code).await {
                Ok(LoginResult::LoggedIn | LoginResult::AlreadyLoggedIn) => return Try::Passed,
                Ok(LoginResult::Rejected(_) | LoginResult::NeedsCode { .. }) => last = Some(step),
                Ok(other) => return Try::Stop(other),
                Err(e) => {
                    return Try::Skip(format!(
                        "코드 칸에 넣지 못했다: {}",
                        crate::mask::global().mask(&e.to_string())
                    ));
                }
            }
        }
        Try::Refused("사이트가 TOTP 코드를 두 번 받지 않았다".into())
    }

    /// 계정의 발신자에게서 온 메일의 코드를 기다려 넣는다.
    async fn try_mail(&self, site: &SiteProfile, sender: &str, started: DateTime<Utc>) -> Try {
        if sender.trim().is_empty() {
            return Try::Skip("메일 발신자가 비어 있다".into());
        }
        let Some(mail) = self.factors.mail.get().filter(|m| m.ready()) else {
            return Try::Skip("Gmail이 연결돼 있지 않다".into());
        };
        let since = started - Duration::seconds(MAIL_GRACE_SECS);
        let until = now() + Duration::seconds(MAIL_WAIT_SECS);
        loop {
            match mail.code_from(sender, since).await {
                Ok(Some(code)) => {
                    crate::mask::global().register(&code);
                    return match self.browser.submit_code(site, &code).await {
                        Ok(LoginResult::LoggedIn | LoginResult::AlreadyLoggedIn) => Try::Passed,
                        Ok(LoginResult::Rejected(_) | LoginResult::NeedsCode { .. }) => {
                            Try::Refused("사이트가 메일의 코드를 받지 않았다".into())
                        }
                        Ok(other) => Try::Stop(other),
                        Err(e) => Try::Skip(format!(
                            "코드 칸에 넣지 못했다: {}",
                            crate::mask::global().mask(&e.to_string())
                        )),
                    };
                }
                Ok(None) => {}
                Err(e) => {
                    tracing::warn!(site = %site.id, err = %crate::mask::global().mask(&e), "인증 메일을 찾지 못했다(다시 본다)");
                }
            }
            if now() + Duration::seconds(MAIL_POLL_SECS) > until {
                return Try::Skip(format!(
                    "{}분 안에 코드 메일이 오지 않았다",
                    MAIL_WAIT_SECS / 60
                ));
            }
            sleep_secs(MAIL_POLL_SECS).await;
        }
    }

    /// 입력한 로그인(사람이 대화 중)에서 코드 단계가 나왔다: 수단을 해 보고 결과 화면의 답을 만든다.
    /// `saved`는 넣은 로그인을 저장했는가, `save`는 저장하기로 했는가.
    pub(super) async fn code_step_form(
        &self,
        site: &SiteProfile,
        hint: &str,
        save: bool,
        saved: bool,
        started: DateTime<Utc>,
    ) -> FormOutcome {
        let saved_note = if saved {
            " 로그인 정보는 저장했습니다."
        } else {
            ""
        };
        match self.second_factor(site, hint, true, started).await {
            Second::Passed(how) => {
                if !save {
                    let _ = self.forget_saved(site).await;
                }
                self.activity(
                    "login_ok",
                    &format!("{} 로그인(입력, {how})", site.name),
                    None,
                );
                self.episode(&format!(
                    "[로그인] {}에 로그인했다(사용자 입력, {how}). 로그인이 필요해 멈췄던 일을 이어서 할 수 있다.",
                    site.name
                ));
                let note = format!(
                    "{how}.{}",
                    if save {
                        if saved {
                            " 다음부터는 저장된 로그인을 승인만 하면 됩니다."
                        } else {
                            " 로그인은 됐지만 저장하지 못했습니다."
                        }
                    } else {
                        " 저장하지 않았습니다."
                    }
                );
                self.notifier
                    .notify(format!(
                        "✅ {}에 로그인했습니다. {note} 하던 일을 다시 말씀해 주세요.",
                        site.name
                    ))
                    .await;
                FormOutcome::Done {
                    site_name: site.name.clone(),
                    note,
                }
            }
            Second::Card(note) | Second::Unattended(note) => FormOutcome::Pending {
                site_name: site.name.clone(),
                note: format!("{note}{saved_note}"),
                code_link: self.code_link(),
            },
            Second::Stop(LoginResult::NeedsHuman { why }) => FormOutcome::Pending {
                site_name: site.name.clone(),
                note: format!("{}{saved_note}", self.human_step(site, &why).await),
                code_link: Some(self.handover_link()),
            },
            Second::Stop(LoginResult::Elsewhere { host }) => FormOutcome::Failed {
                reason: self.realm_step(site, &host, None, false),
                retry_token: None,
            },
            // 코드 뒤 다른 기기의 승인(결정 0080 C4): 사람이 넣은 로그인이라 기다린다.
            Second::Stop(LoginResult::NeedsApproval { why, qr }) => FormOutcome::Pending {
                site_name: site.name.clone(),
                note: format!(
                    "{}{saved_note}",
                    match self.approval_step(site, &why, qr, true).await {
                        Ok(n) | Err(n) => n,
                    }
                ),
                code_link: qr.then(|| self.handover_link()),
            },
            Second::Stop(other) => FormOutcome::Failed {
                reason: format!("2단계 뒤 알 수 없는 결과: {other:?}"),
                retry_token: None,
            },
        }
    }

    /// 저장된 로그인(승인·위임·감시)에서 코드 단계가 나왔다. `delegated`면 사람이 카드를 누르지 않은 재로그인이고,
    /// 그때는 지금 도구를 부른 실행이 사람과 대화 중일 때만 카드를 올린다.
    pub(super) async fn code_step_saved(
        &self,
        site: &SiteProfile,
        hint: &str,
        delegated: Option<&str>,
        started: DateTime<Utc>,
    ) -> Result<SavedLogin, String> {
        let human = delegated.is_none() || crate::delegation::caller().is_some_and(|c| c.human);
        match self.second_factor(site, hint, human, started).await {
            Second::Passed(how) => {
                let by = match delegated {
                    Some(by) => format!("저장된 로그인, 사람에게 묻지 않고: {by}, {how}"),
                    None => format!("저장된 로그인, 사용자 승인, {how}"),
                };
                self.activity(
                    if delegated.is_some() {
                        "login_delegated"
                    } else {
                        "login_ok"
                    },
                    &format!("{} 로그인({by})", site.name),
                    None,
                );
                self.episode(&format!(
                    "[로그인] {}에 다시 로그인했다({by}). 멈췄던 일을 이어서 할 수 있다.",
                    site.name
                ));
                Ok(SavedLogin::LoggedIn(format!(
                    "로그인했습니다({how}). 하던 일을 다시 말씀해 주세요."
                )))
            }
            Second::Card(note) => Ok(SavedLogin::NeedsCode(note)),
            Second::Unattended(why) => Err(why),
            Second::Stop(LoginResult::NeedsHuman { why }) => Err(self.human_step(site, &why).await),
            Second::Stop(LoginResult::Elsewhere { host }) => {
                Err(self.realm_step(site, &host, None, delegated.is_some()))
            }
            Second::Stop(LoginResult::NeedsApproval { why, qr }) => self
                .approval_step(site, &why, qr, human)
                .await
                .map(SavedLogin::Waiting),
            Second::Stop(other) => Err(format!("2단계 뒤 알 수 없는 결과: {other:?}")),
        }
    }
}
