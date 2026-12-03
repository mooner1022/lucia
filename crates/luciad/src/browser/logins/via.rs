//! 다른 계정으로 로그인(결정 0080 C4, 계획서 6.7): "카카오로 로그인" 같은 길. 길은 레시피가 싣고, 그 회사 계정의
//! 세션이 열쇠다. 서비스 계정에는 아이디·비밀번호가 없다(`site_accounts.via`가 그 회사 계정을 가리킨다).
//!
//! - 정하기: 관리 화면 "로그인"의 로그인 수단, 또는 `login_recipe start`의 `via`(사람이 대화 중일 때만 되는 도구).
//!   자기 자신·없는 계정·사슬은 거절한다. 그 회사 계정을 잊으면 `via`를 비우고 "사람 필요"로 적는다.
//! - 영역: 그 회사의 인증 호스트는 다른 등록 도메인이라 지금의 영역 확인 카드로 든다(카드에 경고 한 줄을 더한다).
//! - 녹화: 그 회사 호스트의 화면에서 누르기는 데몬이 하지 않고 동의 카드(`login_consent`)로 묻는다. 허락하면 누르고
//!   처음에만 나오는 단계(`optional`)로 적는다. 서비스 호스트의 "○○로 로그인" 단추는 카드 없이 누른다.
//! - 재생: 그 회사 계정이 살아 있는지 먼저 보고(표지 쿠키, 브라우저 쿠키만 읽는다) 풀렸으면 지금 문맥(사람 승인·위임·밤)의
//!   규칙 그대로 그 계정부터 한 번 다시 로그인한다. 그다음 서비스의 레시피를 비밀 없이 재생한다.

use lucia_store::RecipeState;

use super::super::recipe::{self, FrameSel, Target};
use super::super::recorder::{StepArgs, Stepped};
use super::*;

/// 로그인 수단의 경고(관리 화면, 영역 확인 카드, 동의 카드).
pub const VIA_WARNING: &str = "그 회사 계정의 세션은 그 회사의 다른 서비스(메일 등)에도 통합니다. 브라우저가 갈 수 있는 곳은 차단 목록과 사이트 위임이 정합니다";
/// 레시피가 없는 `via` 계정의 로그인 요청에 대한 답.
pub const NEEDS_RECIPE: &str = "레시피가 필요하다(login_recipe로 길을 남긴다)";
/// 동의 카드가 사는 시간 [제안]. 녹화를 하던 사람이 보는 카드라 녹화 시간과 같게 둔다.
pub const CONSENT_CARD_MINUTES: i64 = recipes::RECORDING_MINUTES;
/// 동의 카드에 싣는 화면 글의 길이.
const EXCERPT_MAX: usize = 600;

/// 화면의 글을 카드에 실을 꼴로: 공백을 줄이고 자르고 가린다. 인젝션 검사에 걸리면 싣지 않는다.
fn excerpt(text: &str, max: usize) -> String {
    let t: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if crate::autonomy::injection(&t).is_some() {
        return "(화면 글이 인젝션 검사에 걸려 싣지 않았다)".to_owned();
    }
    crate::mask::global().mask(&t.chars().take(max).collect::<String>())
}

fn host_of(url: &str) -> Option<String> {
    Url::parse(url).ok().and_then(|u| {
        u.host_str()
            .map(|h| h.trim_end_matches('.').to_ascii_lowercase())
    })
}

impl SiteLogins {
    /// 이 계정이 로그인할 때 쓰는 그 회사 계정의 ID.
    pub fn via_of(&self, id: &str) -> Option<String> {
        self.account(id).and_then(|a| a.via)
    }

    /// 로그인 수단을 정한다(관리 화면·도구). `None`이나 빈 글이면 아이디·비밀번호로 돌아간다.
    pub fn set_via(&self, id: &str, via: Option<&str>) -> Result<(), String> {
        let site = self.site(id).ok_or_else(|| format!("모르는 계정: {id}"))?;
        let via = via.map(str::trim).filter(|v| !v.is_empty());
        let company = match via {
            Some(v) => Some(self.site(v).ok_or_else(|| format!("모르는 계정: {v}"))?),
            None => None,
        };
        if let Some(c) = &company {
            // 내장 사이트처럼 계정 줄이 아직 없는 것도 둔다(저장소가 없는 계정을 거절하므로).
            self.ensure_account(c);
        }
        self.ensure_account(&site);
        let store = self.store();
        store
            .set_site_account_via(
                &site.id,
                company.as_ref().map(|c| c.id.as_str()),
                Utc::now(),
            )
            .map_err(|e| e.to_string())?;
        drop(store);
        let text = match &company {
            Some(c) => format!("{}의 로그인 수단: {} 계정으로", site.display(), c.name),
            None => format!("{}의 로그인 수단: 아이디·비밀번호", site.display()),
        };
        self.activity("login_via", &text, None);
        Ok(())
    }

    /// `via` 계정이고 쓸 레시피가 있다(저장된 로그인처럼 다시 로그인할 수 있다).
    pub(super) fn via_ready(&self, id: &str) -> bool {
        self.via_of(id).is_some()
            && self
                .store()
                .login_recipe(id)
                .ok()
                .flatten()
                .is_some_and(|r| r.state != RecipeState::NeedsCheck)
    }

    /// 로그인 요청(`request_with`): `via` 계정인데 레시피가 없으면 그 까닭(입력을 청하지 않는다).
    pub(super) fn via_unready(&self, id: &str) -> Option<String> {
        let via = self.via_of(id)?;
        if self.via_ready(id) {
            return None;
        }
        let name = self.site(&via).map_or(via, |s| s.name);
        Some(format!(
            "이 계정은 {name} 계정으로 로그인한다. {NEEDS_RECIPE}"
        ))
    }

    /// 재로그인 카드에 아이디 대신 보일 글(`via` 계정).
    pub(super) fn via_label(&self, id: &str) -> Option<String> {
        let via = self.via_of(id)?;
        self.via_ready(id)
            .then(|| format!("{} 계정으로", self.site(&via).map_or(via, |s| s.name)))
    }

    /// 영역 확인 카드에 더할 경고(`via` 계정).
    pub(super) fn via_warning(&self, id: &str) -> Option<&'static str> {
        self.via_of(id).map(|_| VIA_WARNING)
    }

    /// 밤 점검이 보류할 까닭: 그 회사 계정이 "사람 필요"다.
    pub fn via_hold(&self, id: &str) -> Option<String> {
        let via = self.via_of(id)?;
        let company = self.account(&via)?;
        (company.state == SessionState::NeedsHuman).then(|| {
            format!(
                "{} 계정이 사람이 풀어야 하는 단계에 있음",
                self.site(&via).map_or(via, |s| s.name)
            )
        })
    }

    /// 그 회사 계정을 잊었다: 그것을 `via`로 둔 계정의 `via`를 비우고 "사람 필요"로 적는다.
    pub(super) fn via_release(&self, id: &str, name: &str) {
        let note = format!("로그인 수단이던 {name} 계정을 잊음");
        let gone = self
            .store()
            .release_site_account_via(id, &note, Utc::now())
            .unwrap_or_default();
        for g in gone {
            self.activity("login_via", &format!("{g}: {note}"), None);
        }
    }

    /// 그 회사 계정이 살아 있는가: 표지 쿠키가 브라우저에 있다(표지가 없으면 상태가 로그인됨인가).
    async fn company_alive(&self, company: &SiteProfile) -> bool {
        match &company.login.marker_cookie {
            Some(marker) => self
                .browser
                .cookie_names(&company.login.url)
                .await
                .is_ok_and(|names| names.contains(marker)),
            None => self
                .account(&company.id)
                .is_some_and(|a| a.state == SessionState::Ok),
        }
    }

    /// 서비스 계정을 "사람 필요"로 적고 까닭을 돌려준다.
    fn via_stop(&self, site: &SiteProfile, note: &str, more: &str) -> String {
        self.mark(site, SessionState::NeedsHuman, note, false);
        self.activity(
            "login_challenge",
            &format!("{} 로그인: {note}{more}", site.name),
            None,
        );
        format!("{note}{more}")
    }

    /// `via` 계정의 로그인(결정 0080 C4): 그 회사 계정부터(풀렸으면 한 번 다시 로그인), 그다음 레시피를 비밀 없이 재생.
    pub(super) async fn login_via(
        &self,
        site: &SiteProfile,
        via: &str,
        delegated: Option<&str>,
    ) -> Result<SavedLogin, String> {
        let started = factors::now();
        let Some(company) = self.site(via) else {
            return Err(self.via_stop(site, "로그인 수단인 계정이 없음", ""));
        };
        let row = self.store().login_recipe(&site.id).ok().flatten();
        let Some(row) = row else {
            return Err(format!(
                "이 계정은 {} 계정으로 로그인한다. {NEEDS_RECIPE}",
                company.name
            ));
        };
        if row.state == RecipeState::NeedsCheck {
            self.mark(
                site,
                SessionState::NeedsHuman,
                recipes::RECIPE_CHECK_NOTE,
                false,
            );
            return Err("레시피 확인 필요(재생이 두 번 이어 맞지 않아 쓰지 않는다). 관리 페이지 \"로그인\"에서 다시 써 보거나 지운다".into());
        }
        let steps = match recipe::parse(&row.steps).and_then(|s| {
            recipe::check_via(&s, site)
                .map(|()| s)
                .map_err(|e| e.to_string())
        }) {
            Ok(s) => s,
            Err(e) => {
                self.recipe_failed(site, false, 0, &e);
                return Err(recipes::failed_note(0, &e));
            }
        };
        // 1. 그 회사 계정이 살아 있는가. 풀렸으면 지금 문맥의 규칙 그대로 한 번만 다시 로그인한다.
        if !self.company_alive(&company).await {
            let lost = format!("{} 계정의 로그인이 풀림", company.name);
            if delegated.is_some() {
                let host = company.login_host();
                let allowed = {
                    let store = self.store();
                    !crate::security::strict(&store)
                        && crate::delegation::grant_for(&store, &host, Utc::now())
                            .is_some_and(|g| g.login)
                };
                if !allowed {
                    return Err(self.via_stop(
                        site,
                        &lost,
                        &format!(" (그 회사 호스트 {host}의 위임이 로그인을 허용하지 않아 다시 로그인하지 않음)"),
                    ));
                }
            }
            if !self.has_saved(&company.id) {
                return Err(self.via_stop(site, &lost, " (그 계정에 저장된 로그인이 없음)"));
            }
            self.activity(
                "login_via",
                &format!("{} 로그인: {lost}. 그 계정부터 다시 로그인한다", site.name),
                None,
            );
            match Box::pin(self.login_saved_as(&company.id, delegated)).await {
                Ok(SavedLogin::LoggedIn(_)) => {}
                Ok(SavedLogin::NeedsCode(note)) => {
                    return Ok(SavedLogin::NeedsCode(format!(
                        "먼저 {} 계정에 다시 로그인하는 중이다: {note} 그 뒤에 {}에 다시 로그인한다.",
                        company.name, site.name
                    )));
                }
                Ok(SavedLogin::Waiting(note)) => {
                    return Ok(SavedLogin::Waiting(format!(
                        "먼저 {} 계정에 다시 로그인하는 중이다: {note} 그 뒤에 {}에 다시 로그인한다.",
                        company.name, site.name
                    )));
                }
                Err(e) => return Err(self.via_stop(site, &lost, &format!(" ({e})"))),
            }
        }
        // 2. 서비스의 레시피를 비밀 없이 재생한다.
        let got = self.browser.play_recipe(site, &steps, "", "").await;
        let how = match delegated {
            Some(by) => format!("{} 계정으로, 사람에게 묻지 않고: {by}", company.name),
            None => format!("{} 계정으로, 사용자 승인", company.name),
        };
        match got {
            Ok(LoginResult::LoggedIn | LoginResult::AlreadyLoggedIn) => {
                let _ = self.store().login_recipe_ok(&site.id, Utc::now());
                self.logged_in(site);
                self.activity(
                    if delegated.is_some() {
                        "login_delegated"
                    } else {
                        "login_ok"
                    },
                    &format!("{} 로그인({how})", site.name),
                    None,
                );
                self.episode(&format!(
                    "[로그인] {}에 다시 로그인했다({how}). 멈췄던 일을 이어서 할 수 있다.",
                    site.name
                ));
                Ok(SavedLogin::LoggedIn(format!(
                    "로그인했습니다({} 계정으로). 하던 일을 다시 말씀해 주세요.",
                    company.name
                )))
            }
            Ok(LoginResult::NeedsApproval { why, qr }) => {
                let human =
                    delegated.is_none() || crate::delegation::caller().is_some_and(|c| c.human);
                self.approval_step(site, &why, qr, human)
                    .await
                    .map(SavedLogin::Waiting)
            }
            Ok(LoginResult::NeedsHuman { why }) => Err(self.human_step(site, &why).await),
            Ok(LoginResult::Elsewhere { host }) => {
                Err(self.realm_step(site, &host, None, delegated.is_some()))
            }
            Ok(LoginResult::NeedsCode { hint }) => {
                self.code_step_saved(site, &hint, delegated, started).await
            }
            Ok(LoginResult::RecipeFailed { step, why }) => {
                // 그 회사 호스트의 모르는 화면(로그인 폼, 새 동의)에서 멈췄으면 길이 깨진 것이 아니다: 사람에게 넘긴다.
                if let Some(host) = self.on_company_host(site, &company).await {
                    return Err(self
                        .human_step(
                            site,
                            &format!("{host}에서 모르는 화면(로그인 폼이나 새 동의)이 나옴"),
                        )
                        .await);
                }
                self.recipe_failed(site, false, step, &why);
                Err(recipes::failed_note(step, &why))
            }
            Ok(LoginResult::Rejected(reason)) => {
                // 비밀번호를 넣지 않았으니 "거절"은 로그인 칸이 남았다는 뜻이다(대개 그 회사의 로그인 폼).
                let host = self
                    .on_company_host(site, &company)
                    .await
                    .unwrap_or_else(|| site.login_host());
                Err(self
                    .human_step(site, &format!("{host}의 로그인 화면에서 멈춤({reason})"))
                    .await)
            }
            Err(e) => Err(crate::mask::global().mask(&e.to_string())),
        }
    }

    /// 지금 화면이 그 회사 호스트(서비스와 다른 등록 도메인)면 그 호스트.
    async fn on_company_host(&self, site: &SiteProfile, company: &SiteProfile) -> Option<String> {
        let view = self.browser.view().await.ok()?;
        let host = host_of(&view.url)?;
        (company.in_realm(&host) && !lucia_store::same_site(&host, &site.login_host()))
            .then_some(host)
    }

    /// 녹화(`login_recipe step`)의 동의 화면 문(결정 0080 C4): `via` 계정의 흐름이 그 회사 호스트의 화면에서 누르려
    /// 하면 누르지 않고 `login_consent` 카드를 올린다. 올렸으면 도구의 답.
    pub(super) async fn consent_gate(
        &self,
        site: &SiteProfile,
        ctx: &recipe::Ctx,
        args: &StepArgs,
        run_id: Option<&str>,
    ) -> Result<Option<String>, String> {
        if args.kind != "click" {
            return Ok(None);
        }
        let Some(via) = self.via_of(&site.id) else {
            return Ok(None);
        };
        let Some(company) = self.site(&via) else {
            return Ok(None);
        };
        let masked = |e: crate::browser::BrowserError| crate::mask::global().mask(&e.to_string());
        let pointer = args
            .pointer
            .as_ref()
            .ok_or("click에는 짚을 요소(ref 또는 x,y)가 필요하다")?;
        let view = self.browser.recipe_view(ctx).await.map_err(masked)?;
        let host = match &ctx.frame {
            Some(f) => Some(f.host.clone()),
            None => host_of(&view.url),
        };
        let Some(host) =
            host.filter(|h| company.in_realm(h) && !lucia_store::same_site(h, &site.login_host()))
        else {
            return Ok(None);
        };
        let (target, frame) = self
            .browser
            .recipe_target(ctx, pointer)
            .await
            .map_err(|e| format!("누를 요소: {}", masked(e)))?;
        self.post_consent_card(
            site,
            &company,
            &host,
            &target,
            frame.as_ref(),
            &view.text,
            run_id,
        )?;
        self.activity(
            "login_recipe",
            &format!(
                "{} 레시피 녹화: {host}의 화면을 누르기 전에 동의 확인 카드를 올렸다",
                site.display()
            ),
            run_id,
        );
        Ok(Some(format!(
            "누르지 않았다. {host}은(는) {} 계정의 화면이라 사용자에게 동의 확인 카드를 올렸다. 사용자가 허락하면 데몬이 누르고 처음에만 나오는 단계로 적는다(거절하면 적지 않는다). 사용자가 답했다고 하면 화면을 다시 보고 녹화를 이어 간다.",
            company.name
        )))
    }

    #[allow(clippy::too_many_arguments)]
    fn post_consent_card(
        &self,
        site: &SiteProfile,
        company: &SiteProfile,
        host: &str,
        target: &Target,
        frame: Option<&FrameSel>,
        text: &str,
        run_id: Option<&str>,
    ) -> Result<(), String> {
        let Some(posts) = &self.approval_posts else {
            return Err("승인 카드를 올릴 수 없다(승인 데스크 없음)".into());
        };
        let now = Utc::now();
        let id = Uuid::new_v4().simple().to_string();
        self.store()
            .create_approval(
                &NewApproval {
                    id: id.clone(),
                    kind: crate::approvals::KIND_LOGIN_CONSENT.into(),
                    payload: json!({
                        "account": site.id,
                        "site_name": site.name,
                        "origin": site.origin,
                        "via": company.id,
                        "via_name": company.name,
                        "host": host,
                        "label": excerpt(&target.label, recipe::LABEL_MAX),
                        "excerpt": excerpt(text, EXCERPT_MAX),
                        "warning": VIA_WARNING,
                        "target": target,
                        "frame": frame,
                    }),
                    summary: format!("로그인 동의 → {}: {host}", site.display()),
                    run_id: run_id.map(str::to_owned),
                    expires_at: now + Duration::minutes(CONSENT_CARD_MINUTES),
                },
                now,
            )
            .map_err(|e| format!("승인 요청 저장: {e}"))?;
        posts
            .send(id)
            .map_err(|_| "승인 데스크가 멈췄다".to_owned())
    }

    /// 동의 카드가 승인됐다: 녹화 중이면 그 요소를 이름으로 다시 찾아 누르고 처음에만 나오는 단계로 적는다.
    pub async fn confirm_consent(&self, payload: &serde_json::Value) -> Result<String, String> {
        let account = payload["account"].as_str().unwrap_or_default();
        let host = payload["host"].as_str().unwrap_or_default().to_owned();
        let site = self
            .site(account)
            .ok_or_else(|| format!("모르는 계정: {account}"))?;
        let target: Target = serde_json::from_value(payload["target"].clone())
            .map_err(|e| format!("카드의 요소를 읽지 못했다: {e}"))?;
        let frame: Option<FrameSel> =
            serde_json::from_value(payload["frame"].clone()).unwrap_or(None);
        if self.handed_over() {
            return Err(HANDOVER_BUSY.into());
        }
        let got = {
            let mut slot = self.recording.lock().await;
            let rec = slot
                .as_mut()
                .filter(|r| r.expires > Utc::now() && r.rec.site_id == site.id && r.rec.via)
                .ok_or("녹화가 끝나 누르지 않았다(Lucia에게 login_recipe start부터 다시 해 달라고 해 주세요)")?;
            rec.rec
                .consent_click(self.browser.as_ref(), &site, target, frame)
                .await?
        };
        self.activity(
            "login_recipe",
            &format!(
                "{} 레시피 녹화: 사용자가 {host}의 동의 화면 누르기를 허락해 눌렀다(처음에만 나오는 단계로 적음)",
                site.display()
            ),
            None,
        );
        self.episode(&format!(
            "[로그인] 사용자가 {}의 로그인 레시피 녹화 중 {host}의 동의 화면 누르기를 허락했다. 데몬이 눌렀고 처음에만 나오는 단계로 적었다. login_recipe step으로 이어 가고, 로그인되면 finish를 부른다.",
            site.name
        ));
        let tail = match got {
            Stepped::View(_) => String::new(),
            Stepped::Code(hint) => format!(" {}", self.request_code(&site, &hint)),
            Stepped::Human(why) => format!(" {}", self.human_step(&site, &why).await),
            Stepped::Approval(why, qr) => match self.approval_step(&site, &why, qr, true).await {
                Ok(n) | Err(n) => format!(" {n}"),
            },
            Stepped::Elsewhere(h) => format!(" {}", self.realm_step(&site, &h, None, false)),
        };
        Ok(format!(
            "눌렀습니다. 처음에만 나오는 단계로 적었습니다.{tail}"
        ))
    }

    /// 동의 카드가 거절·만료로 닫혔다: 적지 않는다(녹화는 이어 간다). Lucia가 다음 대화에서 알게 남긴다.
    pub fn consent_closed(&self, payload: &serde_json::Value) {
        let name = payload["site_name"].as_str().unwrap_or_default();
        let host = payload["host"].as_str().unwrap_or_default();
        self.activity(
            "login_recipe",
            &format!(
                "{name} 레시피 녹화: {host}의 동의 화면 누르기를 하지 않았다(거절·만료, 적지 않음)"
            ),
            None,
        );
        self.episode(&format!(
            "[로그인] {name}의 로그인 레시피 녹화 중 {host}의 동의 화면 누르기를 사용자가 허락하지 않았다(적지 않았다). 다른 길을 짚거나 login_recipe cancel로 그만둔다."
        ));
    }
}
