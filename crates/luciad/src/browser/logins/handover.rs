//! 화면 넘겨받기와 로그인(결정 0080 C4): 끝날 때의 판정(사용자가 시작한 넘겨받기도), 확인 카드
//! `login_confirm`, 저장된 값 넣기, 넘겨받기 순서를 레시피 초안으로.
//!
//! - **끝날 때 판정**: 넘겨받기를 시작할 때 계정마다(저장소의 계정과 로그인 주소가 있는 내장 사이트) 로그인 주소의
//!   쿠키 이름을 떠 둔다. 끝날 때(탭을 닫기 전) 사람 확인 단계에서 멈춰 있던 계정, 넘겨받는 동안 로그인 주소를 연
//!   계정, 순서를 남기던 계정, 열린 탭의 호스트가 영역에 드는 계정마다 본다: 표지가 있으면 그 쿠키가 있는가, 없으면
//!   넘겨받는 동안 새로 생긴 쿠키에서 표지 후보를 찾는다. 로그인됐으면 기록·`mark(Ok)`·알림. 가리지 못했는데 로그인을
//!   하려던 흔적(앞의 셋)이 있으면 확인 카드 `login_confirm`으로 묻는다. 흔적이 없는 계정은 조용히 둔다.
//! - **저장된 값 넣기**: 값은 데몬 안에서만 읽어 브라우저에 넘긴다. 그 화면의 호스트가 계정의 로그인 영역 안일 때만,
//!   비밀번호는 비밀번호 칸에만. 활동 기록에는 종류만 남는다.
//! - **순서 남기기**(사용자가 켰을 때만): 누르기와 저장된 값 넣기만 레시피 단계로 적는다(실행하지 않는다). 넣은 글·키·
//!   스크롤·끌기는 적지 않는다. 끝날 때 로그인된 것이 확인되고 초안이 검증을 지나면 레시피 확인 카드를 올린다.

use std::collections::{HashMap, HashSet};

use super::super::recipe::{self, FrameSel, Step, Target};
use super::super::recorder::Recorder;
use super::*;
use crate::approvals::KIND_LOGIN_CONFIRM;
use crate::browser::{FillKind, HandFocus};

/// 로그인 확인 카드가 사는 시간 [제안]. 영역 확인 카드와 같다.
pub const CONFIRM_CARD_HOURS: i64 = 12;
/// 인증 코드를 넣을 때 칸에 이만큼도 안 남았으면 다음 칸을 기다린다(2단계 수단의 TOTP와 같다).
const FILL_MIN_LEFT: i64 = 5;

/// 넘겨받기 화면의 넣기 단추: 지금 탭의 호스트에 맞는 계정과 넣을 수 있는 값.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FillOptions {
    pub account: String,
    pub account_name: String,
    /// 넣을 수 있는 것(아이디가 저장돼 있으면 아이디, 비밀번호가 있으면 비밀번호, TOTP 비밀이 있으면 인증 코드).
    pub kinds: Vec<FillKind>,
}

/// 넣을 값 하나(데몬 안에서만 산다. 응답·기록에 싣지 않는다).
pub struct FillValue {
    pub account: String,
    pub account_name: String,
    /// 넣을 문서의 호스트(브라우저가 넣기 직전에 다시 본다).
    pub host: String,
    /// 비밀번호 칸에만 넣는다.
    pub password: bool,
    pub kind: FillKind,
    pub value: String,
}

impl std::fmt::Debug for FillValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "FillValue({}, {}, …)", self.account, self.kind.as_str())
    }
}

/// 넘겨받기 녹화의 지금 상태(화면에 보인다).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordState {
    pub account: String,
    pub account_name: String,
    /// 적은 단계 수(처음의 로그인 주소 열기를 넣어 센다).
    pub steps: usize,
    /// 적지 못한 누르기·넣기가 있었다(새 창, 이름으로 바꾸지 못함, 검증에 걸림).
    pub skipped: bool,
    /// 글을 넣었다(적지 않는다).
    pub text_skipped: bool,
}

/// 녹화 중 사람이 한 조작 하나(부르는 쪽이 누르기 전에 좌표를 이름으로 바꿔 넘긴다).
#[derive(Debug, Clone)]
pub enum HandNote {
    /// 누르기. 바꾸지 못했으면 그 까닭.
    Click(Result<(Target, Option<FrameSel>), String>),
    /// 저장된 값 넣기(대상은 초점이 있던 요소).
    Fill(FillKind, Result<(Target, Option<FrameSel>), String>),
    /// 글을 넣었다(적지 않는다).
    Text,
}

/// 넘겨받기에서 남긴 순서의 표시(레시피 확인 카드에 보인다).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FromHandover {
    pub skipped: bool,
    pub text_skipped: bool,
}

/// 넘겨받기 하나에 딸린 로그인 쪽 상태(`SiteLogins`의 칸).
#[derive(Default)]
pub struct HandoverWatch {
    watch: Mutex<Option<Watch>>,
    record: Mutex<Option<HandRecording>>,
}

#[derive(Default)]
struct Watch {
    /// 시작할 때 뜬 계정별 쿠키 이름(읽지 못했으면 `None`: 새로 생긴 쿠키로는 가리지 않는다).
    before: HashMap<String, Option<Vec<String>>>,
    /// 넘겨받는 동안 로그인 주소를 연 계정.
    opened: HashSet<String>,
}

struct HandRecording {
    account: String,
    account_name: String,
    rec: Recorder,
    skipped: bool,
    text_skipped: bool,
    /// 마지막으로 비밀번호를 넣은 문서의 호스트.
    fill_host: Option<String>,
}

fn host_of(url: &str) -> Option<String> {
    Url::parse(url)
        .ok()?
        .host_str()
        .map(|h| h.trim_end_matches('.').to_ascii_lowercase())
}

impl SiteLogins {
    /// 넘겨받기에서 볼 계정들: 로그인 주소가 있는 내장 사이트와 저장소의 계정(영역과 표지를 입힌 프로필).
    fn hand_profiles(&self) -> Vec<SiteProfile> {
        let accounts = self.store().site_accounts().unwrap_or_default();
        let mut out: Vec<SiteProfile> = self
            .sites
            .iter()
            .filter(|s| !s.login.url.is_empty())
            .map(|s| {
                accounts
                    .iter()
                    .find(|a| a.id == s.id)
                    .and_then(|a| self.profile_of(a))
                    .unwrap_or_else(|| s.clone())
            })
            .collect();
        out.extend(
            accounts
                .iter()
                .filter(|a| !self.sites.iter().any(|s| s.id == a.id))
                .filter_map(|a| self.profile_of(a)),
        );
        out
    }

    /// 이 주소가 그 계정의 로그인 주소인가(호스트가 같고 로그인 경로이거나 그 아래).
    fn is_login_page(site: &SiteProfile, url: &str) -> bool {
        let Ok(u) = Url::parse(url) else {
            return false;
        };
        host_of(url).is_some_and(|h| h == site.login_host()) && site.is_login_path(&u)
    }

    /// 넘겨받기 시작: 계정마다 쿠키 이름을 떠 둔다(표지가 없는 계정은 끝날 때 새로 생긴 쿠키로 가린다).
    pub async fn handover_began(&self) {
        let mut before = HashMap::new();
        for site in self.hand_profiles() {
            let names = self.browser.cookie_names(&site.login.url).await.ok();
            before.insert(site.id.clone(), names);
        }
        *self.hand.watch.lock().expect("hand watch lock") = Some(Watch {
            before,
            opened: HashSet::new(),
        });
        *self.hand.record.lock().expect("hand record lock") = None;
    }

    /// 넘겨받는 동안 본 탭 주소들(그 계정의 로그인 주소를 연 계정을 적어 둔다).
    pub fn handover_seen(&self, urls: &[String]) {
        let opened: Vec<String> = self
            .hand_profiles()
            .into_iter()
            .filter(|s| urls.iter().any(|u| Self::is_login_page(s, u)))
            .map(|s| s.id)
            .collect();
        if opened.is_empty() {
            return;
        }
        let mut watch = self.hand.watch.lock().expect("hand watch lock");
        watch
            .get_or_insert_with(Watch::default)
            .opened
            .extend(opened);
    }

    /// 지금 쿠키로 이 계정이 로그인됐는지 가린다(결정 0080): 표지가 있으면 그 쿠키가 있는가, 없으면 `before` 뒤에
    /// 새로 생긴 쿠키에서 표지 후보를 찾아 잡는다(`before`를 모르면 가리지 않는다). 쿠키를 읽지 못하면 거짓.
    pub(super) async fn logged_in_by_cookies(
        &self,
        site: &SiteProfile,
        before: Option<&[String]>,
    ) -> bool {
        let Ok(names) = self.browser.cookie_names(&site.login.url).await else {
            return false;
        };
        if let Some(marker) = &site.login.marker_cookie {
            return names.contains(marker);
        }
        let Some(before) = before else {
            return false;
        };
        let fresh: Vec<String> = names.into_iter().filter(|n| !before.contains(n)).collect();
        let Some(name) = marker_candidate(&fresh) else {
            return false;
        };
        self.ensure_account(site);
        let _ = self
            .store()
            .set_site_account_marker(&site.id, Some(&name), Utc::now());
        true
    }

    /// 넘겨받기 끝(탭을 닫기 전). `urls`는 열린 탭의 주소들. 순서 남기기도 여기서 끝난다.
    pub async fn handover_finished(&self, urls: &[String]) {
        self.handover_seen(urls);
        let watch = self
            .hand
            .watch
            .lock()
            .expect("hand watch lock")
            .take()
            .unwrap_or_default();
        let waiting = self
            .awaiting
            .lock()
            .expect("awaiting lock")
            .take()
            .filter(|w| Utc::now() - w.since < Duration::hours(AWAITING_HOURS));
        let mut recording = self.hand.record.lock().expect("hand record lock").take();
        let hosts: Vec<String> = urls.iter().filter_map(|u| host_of(u)).collect();
        // 볼 계정: 기다리던 것, 로그인 주소를 연 것, 순서를 남기던 것, 열린 탭의 호스트가 영역에 드는 것.
        let mut ids: Vec<String> = Vec::new();
        let mut add = |id: &str| {
            if !ids.iter().any(|x| x == id) {
                ids.push(id.to_owned());
            }
        };
        if let Some(w) = &waiting {
            add(&w.account);
        }
        let mut opened: Vec<&String> = watch.opened.iter().collect();
        opened.sort();
        for id in opened {
            add(id);
        }
        if let Some(r) = &recording {
            add(&r.account);
        }
        for site in self.hand_profiles() {
            if hosts.iter().any(|h| site.in_realm(h)) {
                add(&site.id);
            }
        }
        for id in ids {
            let Some(site) = self.site(&id) else {
                continue;
            };
            let was_waiting = waiting.as_ref().is_some_and(|w| w.account == id);
            let rec = recording.take_if(|r| r.account == id);
            let tried = was_waiting || watch.opened.contains(&id) || rec.is_some();
            let before = match &waiting {
                Some(w) if was_waiting => Some(w.names.clone()),
                _ => watch.before.get(&id).cloned().flatten(),
            };
            let state = self.account(&id).map(|a| a.state);
            let ok = self.logged_in_by_cookies(&site, before.as_deref()).await;
            // 표지를 새로 잡았을 수 있다.
            let site = self.site(&id).unwrap_or(site);
            if ok {
                if tried || state != Some(SessionState::Ok) {
                    self.handover_logged_in(&site).await;
                }
                if let Some(rec) = rec {
                    self.handover_recipe(&site, rec).await;
                }
            } else if tried {
                let draft = match rec {
                    Some(rec) => self.handover_draft(&site, &rec).await,
                    None => None,
                };
                self.ask_logged_in(&site, was_waiting, draft).await;
            }
        }
    }

    /// 넘겨받기로 로그인된 것을 확인했다.
    async fn handover_logged_in(&self, site: &SiteProfile) {
        self.mark(site, SessionState::Ok, "화면 넘겨받기로 마침", true);
        self.activity(
            "login_ok",
            &format!("{} 로그인(사람이 화면을 넘겨받아 마침)", site.name),
            None,
        );
        self.episode(&format!(
            "[로그인] 사용자가 화면을 넘겨받아 {} 로그인을 마쳤다. 멈췄던 일을 이어서 할 수 있다.",
            site.name
        ));
        self.notifier
            .notify(format!(
                "✅ {}에 로그인된 것을 확인했습니다. 하던 일을 다시 말씀해 주세요.",
                site.name
            ))
            .await;
    }

    /// 넘겨받기 뒤 로그인됐는지 가리지 못했다: 확인 카드로 묻는다(카드를 올리지 못하면 알림 글로 관리 화면 단추를
    /// 안내한다). 사람 확인 단계에서 멈춰 있던 계정은 "사람 필요"로 적는다.
    async fn ask_logged_in(
        &self,
        site: &SiteProfile,
        waiting: bool,
        draft: Option<serde_json::Value>,
    ) {
        if waiting {
            self.mark(
                site,
                SessionState::NeedsHuman,
                "넘겨받기가 끝났지만 로그인된 것을 확인하지 못함",
                false,
            );
        }
        self.activity(
            "login_challenge",
            &format!(
                "{} 로그인: 넘겨받기가 끝났지만 로그인됐는지 확인하지 못함",
                site.name
            ),
            None,
        );
        let posted = self.post_confirm_card(site, waiting, draft);
        self.episode(&format!(
            "[로그인] 화면 넘겨받기가 끝났지만 {}에 로그인됐는지 확인하지 못했다.{} 사용자가 로그인했다고 하면 그대로 이어 하고, 아니면 다시 로그인을 요청한다.",
            site.name,
            if posted.is_ok() {
                " 사용자에게 확인 카드로 물었다."
            } else {
                ""
            }
        ));
        if posted.is_err() {
            self.notifier
                .notify(format!(
                    "🧩 {}: 넘겨받기가 끝났지만 로그인됐는지 확인하지 못했습니다. 로그인하셨다면 관리 페이지 \"로그인\"에서 [로그인됨으로 표시]를 눌러 주세요: {}/logins",
                    site.name,
                    self.cfg.form_base.trim_end_matches('/')
                ))
                .await;
        }
    }

    /// 이 계정의 로그인 확인 카드가 이미 기다리고 있는가.
    fn pending_confirm(&self, account: &str, now: DateTime<Utc>) -> bool {
        self.store()
            .recent_approvals(50)
            .unwrap_or_default()
            .iter()
            .any(|a| {
                a.kind == KIND_LOGIN_CONFIRM
                    && a.status == ApprovalStatus::Pending
                    && a.expires_at > now
                    && a.payload["account"].as_str() == Some(account)
            })
    }

    /// 로그인 확인 카드를 올린다. 같은 계정의 카드가 이미 있으면 다시 올리지 않는다(`Ok(false)`).
    fn post_confirm_card(
        &self,
        site: &SiteProfile,
        waiting: bool,
        draft: Option<serde_json::Value>,
    ) -> Result<bool, String> {
        let now = Utc::now();
        if self.pending_confirm(&site.id, now) {
            return Ok(false);
        }
        let Some(posts) = &self.approval_posts else {
            return Err("승인 데스크 없음".into());
        };
        let id = Uuid::new_v4().simple().to_string();
        self.store()
            .create_approval(
                &NewApproval {
                    id: id.clone(),
                    kind: KIND_LOGIN_CONFIRM.into(),
                    payload: json!({
                        "account": site.id,
                        "site_name": site.name,
                        "origin": site.origin,
                        "why": if waiting { "awaiting" } else { "opened" },
                        "recipe": draft,
                    }),
                    summary: format!("로그인 확인 → {}", site.display()),
                    run_id: None,
                    expires_at: now + Duration::hours(CONFIRM_CARD_HOURS),
                },
                now,
            )
            .map_err(|e| e.to_string())?;
        posts
            .send(id)
            .map_err(|_| "승인 데스크가 멈췄다".to_owned())?;
        Ok(true)
    }

    /// 로그인 확인 카드의 [로그인됐어요](결정 0080 C4): 로그인됨으로 적고, 넘겨받기에서 남긴 순서가 실려 있으면
    /// 레시피 확인 카드를 올린다. 카드에 보일 문구.
    pub fn confirm_handover_login(&self, payload: &serde_json::Value) -> Result<String, String> {
        let account = payload["account"].as_str().unwrap_or_default();
        self.confirm_logged_in(account)?;
        let site = self
            .site(account)
            .ok_or_else(|| format!("모르는 계정: {account}"))?;
        let mut note = format!("{}에 로그인된 것으로 적었습니다.", site.name);
        if let Some(r) = payload.get("recipe").filter(|r| r.is_object()) {
            match self.recipe_from_confirm(&site, r) {
                Ok(()) => note.push_str(
                    " 넘겨받기에서 남긴 순서를 레시피로 저장할지 묻는 카드를 따로 올렸습니다.",
                ),
                Err(e) => note.push_str(&format!(
                    " 넘겨받기에서 남긴 순서는 레시피로 쓰지 못했습니다: {e}"
                )),
            }
        }
        Ok(note)
    }

    /// 확인 카드에 실어 둔 초안을 다시 검증해 레시피 확인 카드로 올린다.
    fn recipe_from_confirm(&self, site: &SiteProfile, r: &serde_json::Value) -> Result<(), String> {
        let steps: Vec<Step> = serde_json::from_value(r["steps"].clone())
            .map_err(|e| format!("카드의 단계를 읽지 못했다: {e}"))?;
        if r["hash"].as_str() != Some(recipe::hash(&steps).as_str()) {
            return Err("카드의 단계가 남긴 것과 다르다".into());
        }
        recipe::check(&steps, site).map_err(|e| e.to_string())?;
        let host = r["password_host"]
            .as_str()
            .filter(|h| !h.is_empty())
            .map_or_else(|| site.login_host(), str::to_owned);
        let from = FromHandover {
            skipped: r["skipped"].as_bool().unwrap_or(false),
            text_skipped: r["text_skipped"].as_bool().unwrap_or(false),
        };
        self.post_recipe_card(site, &steps, &host, None, Some(from))?;
        self.activity(
            "login_recipe",
            &format!(
                "{} 넘겨받기에서 남긴 순서({}단계)의 레시피 확인 카드를 올렸다",
                site.display(),
                steps.len()
            ),
            None,
        );
        Ok(())
    }

    /// 로그인 확인 카드의 [아니요]: "사람 필요"로 둔다.
    pub fn handover_login_denied(&self, account: &str) {
        let Some(site) = self.site(account) else {
            return;
        };
        self.mark(
            &site,
            SessionState::NeedsHuman,
            "사용자가 로그인되지 않았다고 답함",
            false,
        );
        self.activity(
            "login_challenge",
            &format!("{} 로그인: 사용자가 로그인되지 않았다고 답함", site.name),
            None,
        );
        self.episode(&format!(
            "[로그인] 넘겨받기 뒤 사용자가 {}에 로그인되지 않았다고 답했다. 그 사이트를 쓰려면 다시 로그인을 요청한다.",
            site.name
        ));
    }

    /// 녹화한 순서에 로그인됨 확인을 붙인 초안(표지가 있으면 그 쿠키, 없으면 일반 규칙).
    fn hand_steps(site: &SiteProfile, rec: &HandRecording) -> Result<Vec<Step>, String> {
        let last = |cookie: Option<String>| Step::LoggedIn {
            cookie,
            target: None,
            url_has: None,
        };
        rec.rec
            .draft(site, last(site.login.marker_cookie.clone()))
            .or_else(|e| match site.login.marker_cookie {
                Some(_) => rec.rec.draft(site, last(None)),
                None => Err(e),
            })
    }

    /// 순서를 레시피 초안으로 쓰지 못했다: 까닭을 알리고 버린다.
    async fn hand_draft_failed(&self, site: &SiteProfile, why: &str) {
        self.activity(
            "login_recipe",
            &format!(
                "{} 넘겨받기에서 남긴 순서를 레시피 초안으로 쓰지 못해 버림: {why}",
                site.display()
            ),
            None,
        );
        self.notifier
            .notify(crate::mask::global().mask(&format!(
                "🧭 {}: 넘겨받기에서 남긴 순서를 레시피 초안으로 쓰지 못해 버렸습니다({why}). 저장된 값 넣기 단추로 넣은 아이디·비밀번호와 누르기만 적습니다.",
                site.name
            )))
            .await;
    }

    /// 로그인 확인 카드에 실을 초안(검증을 지나지 못하면 알리고 `None`).
    async fn handover_draft(
        &self,
        site: &SiteProfile,
        rec: &HandRecording,
    ) -> Option<serde_json::Value> {
        match Self::hand_steps(site, rec) {
            Ok(steps) => Some(json!({
                "hash": recipe::hash(&steps),
                "lines": recipe::describe(&steps),
                "password_host": rec
                    .rec
                    .password_host()
                    .map_or_else(|| site.login_host(), str::to_owned),
                "skipped": rec.skipped,
                "text_skipped": rec.text_skipped,
                "steps": steps,
            })),
            Err(why) => {
                self.hand_draft_failed(site, &why).await;
                None
            }
        }
    }

    /// 로그인된 것을 확인한 계정의 순서: 검증을 지나면 레시피 확인 카드를 올린다.
    async fn handover_recipe(&self, site: &SiteProfile, rec: HandRecording) {
        let steps = match Self::hand_steps(site, &rec) {
            Ok(steps) => steps,
            Err(why) => return self.hand_draft_failed(site, &why).await,
        };
        let host = rec
            .rec
            .password_host()
            .map_or_else(|| site.login_host(), str::to_owned);
        let from = FromHandover {
            skipped: rec.skipped,
            text_skipped: rec.text_skipped,
        };
        match self.post_recipe_card(site, &steps, &host, None, Some(from)) {
            Ok(_) => self.activity(
                "login_recipe",
                &format!(
                    "{} 넘겨받기에서 남긴 순서({}단계)의 레시피 확인 카드를 올렸다",
                    site.display(),
                    steps.len()
                ),
                None,
            ),
            Err(why) => self.hand_draft_failed(site, &why).await,
        }
    }

    /// 이 주소에 맞는 계정과 그 프로필. 호스트가 그 계정의 로그인 영역 안이 아니면 `Err(계정 이름)`.
    fn fill_account(&self, url: &str) -> Option<Result<(SiteAccount, SiteProfile), String>> {
        let host = host_of(url)?;
        let id = self.account_for_host(&host)?;
        let site = self.site(&id)?;
        if !site.in_realm(&host) {
            return Some(Err(site.name));
        }
        let account = self.account(&id)?;
        Some(Ok((account, site)))
    }

    /// 이 주소(초점 문서나 탭)에서 보일 넣기 단추. 넣을 것이 하나도 없으면 `None`.
    pub fn handover_fill_options(&self, url: &str) -> Option<FillOptions> {
        let (account, site) = self.fill_account(url)?.ok()?;
        let mut kinds = Vec::new();
        if account.username.is_some() {
            kinds.push(FillKind::Username);
        }
        if self.secrets.exists(&account.credential) {
            kinds.push(FillKind::Password);
        }
        if self
            .secrets
            .exists(&factors::totp_credential(&account.credential))
        {
            kinds.push(FillKind::Code);
        }
        (!kinds.is_empty()).then(|| FillOptions {
            account: site.id.clone(),
            account_name: site.name.clone(),
            kinds,
        })
    }

    /// 넣을 값을 읽는다: 그 호스트가 계정의 로그인 영역 안일 때만, 비밀번호는 초점이 비밀번호 칸일 때만.
    pub async fn handover_fill_value(
        &self,
        focus: &HandFocus,
        kind: FillKind,
    ) -> Result<FillValue, String> {
        let host = host_of(&focus.url).ok_or("초점이 있는 화면의 주소를 읽지 못했다")?;
        let (account, site) = match self.fill_account(&focus.url) {
            Some(Ok(found)) => found,
            Some(Err(name)) => return Err(format!("이 화면은 {name}의 로그인 영역이 아니다")),
            None => return Err(format!("이 화면({host})에 맞는 저장된 계정이 없다")),
        };
        if !focus.editable {
            return Err("초점이 글을 넣을 수 있는 칸에 있지 않다(넣을 칸을 먼저 누른다)".into());
        }
        if kind == FillKind::Password && !focus.password {
            return Err("비밀번호는 비밀번호 칸에만 넣는다(다른 칸이면 화면에 드러난다)".into());
        }
        let value = match kind {
            FillKind::Username => account.username.clone().ok_or("저장된 아이디가 없다")?,
            FillKind::Password => {
                let raw = self
                    .secrets
                    .read(&account.credential)
                    .await
                    .map_err(|e| crate::mask::global().mask(&e.to_string()))?
                    .ok_or("저장된 비밀번호가 없다")?;
                let password = serde_json::from_str::<serde_json::Value>(&raw)
                    .ok()
                    .and_then(|v| v["password"].as_str().map(str::to_owned))
                    .ok_or("저장된 비밀번호를 읽을 수 없다")?;
                crate::mask::global().register(&password);
                password
            }
            FillKind::Code => {
                let name = factors::totp_credential(&account.credential);
                if !self.secrets.exists(&name) {
                    return Err("이 계정에는 TOTP 비밀이 없다".into());
                }
                let secret = self
                    .secrets
                    .read(&name)
                    .await
                    .ok()
                    .flatten()
                    .ok_or("TOTP 비밀을 읽지 못했다")?;
                crate::mask::global().register(&secret);
                let t = factors::now().timestamp();
                let left = crate::totp::seconds_left(t);
                let step = if left < FILL_MIN_LEFT {
                    tokio::time::sleep(std::time::Duration::from_secs(left.max(0) as u64)).await;
                    crate::totp::step_of(t) + 1
                } else {
                    crate::totp::step_of(t)
                };
                let code = crate::totp::code_for_step(&secret, step)
                    .ok_or("TOTP 비밀이 base32가 아니다")?;
                crate::mask::global().register(&code);
                code
            }
        };
        Ok(FillValue {
            account: site.id.clone(),
            account_name: site.name.clone(),
            host,
            password: kind == FillKind::Password,
            kind,
            value,
        })
    }

    /// 값을 넣었다: 활동 기록에 종류만 남긴다.
    pub fn handover_filled(&self, value: &FillValue) {
        let what = match value.kind {
            FillKind::Username => "저장된 아이디를",
            FillKind::Password => "저장된 비밀번호를",
            FillKind::Code => "TOTP 인증 코드를",
        };
        self.activity(
            "handover_fill",
            &format!("넘겨받기에서 {what} 넣음({})", value.account_name),
            None,
        );
        if value.password
            && let Some(r) = self
                .hand
                .record
                .lock()
                .expect("hand record lock")
                .as_mut()
                .filter(|r| r.account == value.account)
        {
            r.fill_host = Some(value.host.clone());
        }
    }

    /// 넘겨받기 순서를 레시피 초안으로 남기기를 켜거나 끈다(넘겨받는 중일 때만, 계정 하나만).
    pub fn handover_record(&self, account: &str, on: bool) -> Result<(), String> {
        if !on {
            let old = self.hand.record.lock().expect("hand record lock").take();
            if let Some(old) = old {
                self.activity(
                    "handover_record",
                    &format!(
                        "넘겨받기 순서 남기기를 끔({}, 적은 것은 버림)",
                        old.account_name
                    ),
                    None,
                );
            }
            return Ok(());
        }
        if !self.handed_over() {
            return Err("화면을 넘겨받는 중일 때만 순서를 남길 수 있다".into());
        }
        let site = self
            .hand_profiles()
            .into_iter()
            .find(|s| s.id == account)
            .ok_or_else(|| format!("모르는 계정: {account}"))?;
        {
            let mut slot = self.hand.record.lock().expect("hand record lock");
            match slot.as_ref() {
                Some(r) if r.account == site.id => return Ok(()),
                Some(r) => {
                    return Err(format!(
                        "이미 {}의 순서를 남기는 중이다(끄고 다시 고른다)",
                        r.account_name
                    ));
                }
                None => {}
            }
            *slot = Some(HandRecording {
                account: site.id.clone(),
                account_name: site.name.clone(),
                rec: Recorder::noting(&site),
                skipped: false,
                text_skipped: false,
                fill_host: None,
            });
        }
        self.activity(
            "handover_record",
            &format!(
                "넘겨받기 순서를 레시피 초안으로 남기기 켬({})",
                site.display()
            ),
            None,
        );
        Ok(())
    }

    /// 녹화 중이면 그 상태.
    pub fn handover_recording(&self) -> Option<RecordState> {
        self.hand
            .record
            .lock()
            .expect("hand record lock")
            .as_ref()
            .map(|r| RecordState {
                account: r.account.clone(),
                account_name: r.account_name.clone(),
                steps: r.rec.steps().len(),
                skipped: r.skipped,
                text_skipped: r.text_skipped,
            })
    }

    /// 녹화할 계정 선택지(ID, 이름).
    pub fn handover_record_choices(&self) -> Vec<(String, String)> {
        self.hand_profiles()
            .into_iter()
            .map(|s| (s.id, s.name))
            .collect()
    }

    /// 녹화 중이면 조작 하나를 적는다(실행하지 않는다). 적지 못한 것은 표시만 한다.
    pub fn handover_note(&self, note: HandNote) {
        let account = match self.hand.record.lock().expect("hand record lock").as_ref() {
            Some(r) => r.account.clone(),
            None => return,
        };
        let Some(site) = self.site(&account) else {
            return;
        };
        let mut slot = self.hand.record.lock().expect("hand record lock");
        let Some(r) = slot.as_mut().filter(|r| r.account == account) else {
            return;
        };
        let noted = match note {
            HandNote::Text => {
                r.text_skipped = true;
                return;
            }
            HandNote::Click(Ok((target, frame))) => r.rec.note(
                &site,
                Step::Click {
                    target,
                    optional: false,
                },
                frame,
                None,
            ),
            HandNote::Fill(kind, Ok((target, frame))) => {
                let target = Some(target);
                let step = match kind {
                    FillKind::Username => Step::Username { target },
                    FillKind::Password => Step::Password { target },
                    FillKind::Code => Step::Code { target },
                };
                let host = r.fill_host.clone();
                r.rec.note(&site, step, frame, host.as_deref())
            }
            HandNote::Click(Err(why)) | HandNote::Fill(_, Err(why)) => Err(why),
        };
        if noted.is_err() {
            r.skipped = true;
        }
    }
}
