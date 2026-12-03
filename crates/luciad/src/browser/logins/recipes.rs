//! 계정의 로그인 레시피(결정 0080 C2): 재생(일반 규칙 대신), 실패 세기와 "확인 필요", 내장 레시피와 옛 길 안전망,
//! 사람이 대화 중일 때의 녹화(메모리에 하나, 15분), 녹화에 쓸 아이디·비밀번호(입력 카드로 받아 메모리에만 두고 레시피가
//! 승인될 때 저장), 확인 카드의 실행, 관리 화면의 지우기·다시 써 보기.

use lucia_store::{LoginRecipe, RecipeSource, RecipeState};

use super::super::PageView;
use super::super::recipe::{self, Step};
use super::super::recorder::{FinishArgs, Recorder, StepArgs, Stepped};
use super::*;
use crate::browser::BrowserError;

/// 녹화 하나가 사는 시간.
pub const RECORDING_MINUTES: i64 = 15;
/// 레시피 확인 카드가 사는 시간 [제안]. 녹화를 막 마친 사람이 보는 카드라 짧게 둔다.
pub const RECIPE_CARD_HOURS: i64 = 1;
/// 재생이 두 번 이어 실패한 계정의 상태 글.
pub const RECIPE_CHECK_NOTE: &str = "레시피 확인 필요";
/// 레시피 녹화를 위해 아이디·비밀번호를 청할 때의 까닭.
const RECIPE_INPUT_WHY: &str = "Lucia가 이 사이트의 로그인 길(레시피)을 남기려고 합니다. 넣은 값은 레시피를 저장할 때 함께 저장합니다.";
const NO_RECORDING: &str =
    "녹화 중인 로그인 레시피가 없다(15분이 지났거나 시작하지 않았다). login_recipe start부터 한다.";

/// 녹화 중인 것.
pub struct Recording {
    pub(super) rec: Recorder,
    pub(super) expires: DateTime<Utc>,
}

/// 녹화에 쓰려고 받아 둔 아이디·비밀번호(메모리에만, 레시피가 승인되면 저장한다).
pub struct Held {
    username: String,
    password: String,
    expires: DateTime<Utc>,
}

impl std::fmt::Debug for Held {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Held").finish_non_exhaustive()
    }
}

/// 관리 화면에 보일 레시피(비밀 없음).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct RecipeInfo {
    pub state: RecipeState,
    pub source: RecipeSource,
    /// 단계의 글(`recipe::describe`).
    pub lines: Vec<String>,
    pub approved_at: DateTime<Utc>,
    pub fail_count: u32,
    pub last_ok_at: Option<DateTime<Utc>>,
    pub last_fail_at: Option<DateTime<Utc>>,
    pub last_fail_note: String,
}

impl RecipeInfo {
    fn of(r: &LoginRecipe) -> Self {
        Self {
            state: r.state,
            source: r.source,
            lines: recipe::parse(&r.steps)
                .map(|s| recipe::describe(&s))
                .unwrap_or_else(|e| vec![e]),
            approved_at: r.approved_at,
            fail_count: r.fail_count,
            last_ok_at: r.last_ok_at,
            last_fail_at: r.last_fail_at,
            last_fail_note: r.last_fail_note.clone(),
        }
    }
}

/// 녹화 도구의 답: 데몬의 말, 또는 새 화면과 데몬의 말.
#[derive(Debug, Clone)]
pub enum RecipeReply {
    Note(String),
    View(Box<PageView>, String),
}

/// 레시피가 맞지 않았을 때의 글.
pub fn failed_note(step: usize, why: &str) -> String {
    if step == 0 {
        format!("로그인 레시피가 맞지 않았다: {why}")
    } else {
        format!("로그인 레시피의 {step}번째 단계가 맞지 않았다: {why}")
    }
}

impl SiteLogins {
    /// 내장 사이트의 레시피를 둔다(표에 없을 때만). 데몬이 뜰 때.
    pub(super) fn seed_builtin_recipes(&self) {
        for site in self.sites.clone() {
            if site.is_builtin() && self.store().login_recipe(&site.id).ok().flatten().is_none() {
                self.seed_builtin(&site);
            }
        }
    }

    fn seed_builtin(&self, site: &SiteProfile) -> Option<LoginRecipe> {
        let steps = super::super::sites::builtin_recipe(site)?;
        self.ensure_account(site);
        let store = self.store();
        store
            .put_login_recipe(
                &site.id,
                &recipe::to_json(&steps),
                &recipe::hash(&steps),
                RecipeSource::Builtin,
                Utc::now(),
            )
            .ok()?;
        store.login_recipe(&site.id).ok().flatten()
    }

    /// 로그인 한 번: 계정에 쓰는 레시피가 있으면 그것을 재생하고, 없으면 일반 규칙(`Browser::login`). 재생이 이어
    /// 실패하면 "확인 필요"로 두고 재생하지 않는다. 내장 레시피가 맞지 않으면 옛 길로 한 번 더 해 본다.
    pub(super) async fn sign_in(
        &self,
        site: &SiteProfile,
        username: &str,
        password: &str,
    ) -> Result<LoginResult, BrowserError> {
        let row = self.store().login_recipe(&site.id).ok().flatten();
        let row = match row {
            Some(r) => Some(r),
            None if site.is_builtin() => self.seed_builtin(site),
            None => None,
        };
        let Some(row) = row else {
            return self.browser.login(site, username, password).await;
        };
        let builtin = row.source == RecipeSource::Builtin;
        if row.state == RecipeState::NeedsCheck {
            if builtin {
                return self.browser.login(site, username, password).await;
            }
            self.mark(site, SessionState::NeedsHuman, RECIPE_CHECK_NOTE, false);
            return Ok(LoginResult::RecipeFailed {
                step: 0,
                why: "레시피 확인 필요(재생이 두 번 이어 맞지 않아 쓰지 않는다). 관리 페이지 \"로그인\"에서 다시 써 보거나 지운다".into(),
            });
        }
        let steps = match recipe::parse(&row.steps) {
            Ok(s) => s,
            Err(e) => {
                self.recipe_failed(site, builtin, 0, &e);
                if builtin {
                    return self.browser.login(site, username, password).await;
                }
                return Ok(LoginResult::RecipeFailed { step: 0, why: e });
            }
        };
        let got = self
            .browser
            .play_recipe(site, &steps, username, password)
            .await;
        match &got {
            Ok(LoginResult::LoggedIn | LoginResult::AlreadyLoggedIn) => {
                let _ = self.store().login_recipe_ok(&site.id, Utc::now());
            }
            Ok(LoginResult::RecipeFailed { step, why }) => {
                self.recipe_failed(site, builtin, *step, why);
                if builtin {
                    // 운영에서 돌던 로그인을 깨뜨리지 않는 안전망: 고정 선택자의 옛 길로 한 번 더.
                    self.activity(
                        "login_recipe",
                        &format!(
                            "{} 내장 레시피가 맞지 않아 옛 길로 한 번 더 해 본다",
                            site.name
                        ),
                        None,
                    );
                    return self.browser.login(site, username, password).await;
                }
            }
            _ => {}
        }
        got
    }

    /// 재생 실패를 센다. 이어 실패해 "확인 필요"가 되면 계정을 "사람 필요"로 적는다(내장은 옛 길이 있어 적지 않는다).
    pub(super) fn recipe_failed(&self, site: &SiteProfile, builtin: bool, step: usize, why: &str) {
        let note = failed_note(step, why);
        let after = self
            .store()
            .login_recipe_failed(&site.id, &crate::mask::global().mask(&note), Utc::now())
            .ok()
            .flatten();
        self.activity("login_failed", &format!("{} {note}", site.name), None);
        if !builtin && after.is_some_and(|r| r.state == RecipeState::NeedsCheck) {
            self.mark(site, SessionState::NeedsHuman, RECIPE_CHECK_NOTE, false);
            self.activity(
                "login_recipe",
                &format!(
                    "{} 로그인 레시피가 두 번 이어 맞지 않아 쓰지 않는다(확인 필요)",
                    site.name
                ),
                None,
            );
        }
    }

    /// 관리 화면: 계정의 레시피.
    pub fn recipe_info(&self, id: &str) -> Option<RecipeInfo> {
        self.store()
            .login_recipe(id)
            .ok()
            .flatten()
            .map(|r| RecipeInfo::of(&r))
    }

    /// 관리 화면: 레시피를 지운다(일반 규칙으로 돌아간다. 내장은 다음 로그인 때 다시 생긴다).
    pub fn delete_recipe(&self, id: &str) -> Result<bool, String> {
        let store = self.store();
        let gone = store.delete_login_recipe(id).map_err(|e| e.to_string())?;
        if gone {
            drop(store);
            self.clear_recipe_check(id);
            self.activity(
                "login_recipe",
                &format!("{id} 로그인 레시피를 지웠다(관리 페이지)"),
                None,
            );
        }
        Ok(gone)
    }

    /// 관리 화면: "다시 써 보기"(확인 필요를 풀고 실패 수를 0으로).
    pub fn retry_recipe(&self, id: &str) -> Result<bool, String> {
        let done = self
            .store()
            .login_recipe_retry(id, Utc::now())
            .map_err(|e| e.to_string())?;
        if done {
            self.clear_recipe_check(id);
            self.activity(
                "login_recipe",
                &format!("{id} 로그인 레시피를 다시 써 보기로 했다(관리 페이지)"),
                None,
            );
        }
        Ok(done)
    }

    /// 레시피 때문에 "사람 필요"였던 계정을 풀림으로 돌린다.
    fn clear_recipe_check(&self, id: &str) {
        let store = self.store();
        if let Some(a) = store.site_account(id).ok().flatten()
            && a.state == SessionState::NeedsHuman
            && a.state_note == RECIPE_CHECK_NOTE
        {
            let _ = store.set_site_account_state(id, SessionState::Expired, "", false, Utc::now());
        }
    }

    /// 녹화에 쓸 아이디·비밀번호: 받아 둔 것, 아니면 저장된 것.
    async fn recipe_creds(&self, site: &SiteProfile) -> Option<(String, String)> {
        let held = {
            let mut held = self.held.lock().expect("held lock");
            held.retain(|_, h| h.expires > Utc::now());
            held.get(&site.id)
                .map(|h| (h.username.clone(), h.password.clone()))
        };
        if let Some(found) = held {
            crate::mask::global().register(&found.1);
            return Some(found);
        }
        let account = self.account(&site.id)?;
        let username = account.username.clone()?;
        let raw = self.secrets.read(&account.credential).await.ok()??;
        let password = serde_json::from_str::<serde_json::Value>(&raw)
            .ok()
            .and_then(|v| v["password"].as_str().map(str::to_owned))?;
        crate::mask::global().register(&password);
        Some((username, password))
    }

    /// 녹화에 쓸 값을 사용자에게 청한다(입력 카드나 링크). 받은 값은 [`Self::hold_for_recipe`]가 메모리에 둔다.
    async fn recipe_ask_input(
        &self,
        site: &SiteProfile,
        run_id: Option<&str>,
    ) -> Result<String, String> {
        let before: Vec<String> = self
            .inputs
            .lock()
            .expect("inputs lock")
            .keys()
            .cloned()
            .collect();
        let how = self.ask_input(site, RECIPE_INPUT_WHY, run_id).await?;
        for (token, p) in self.inputs.lock().expect("inputs lock").iter_mut() {
            if p.site == site.id && !before.contains(token) {
                p.recipe = true;
            }
        }
        let by = match how {
            Requested::InputCard => "입력 카드를 올렸다",
            _ => "입력 링크를 보냈다",
        };
        Ok(format!(
            "{}에 저장된 아이디·비밀번호가 없어 사용자에게 {by}. 받은 값은 메모리에만 두고 레시피를 저장할 때 함께 저장한다. 사용자가 넣었다고 하면 login_recipe start를 다시 부른다.",
            site.display()
        ))
    }

    /// 레시피 녹화용으로 청한 입력이면 로그인하지 않고 값을 받아 둔다. 그 입력의 결과.
    pub(super) async fn hold_for_recipe(
        &self,
        token: &str,
        site: &SiteProfile,
        username: &str,
        password: &str,
    ) -> Option<FormOutcome> {
        let wanted = self
            .inputs
            .lock()
            .expect("inputs lock")
            .get(token)
            .is_some_and(|p| p.recipe);
        if !wanted {
            return None;
        }
        if !password.is_empty() {
            crate::mask::global().register(password);
        }
        let username = username.trim();
        if username.is_empty()
            || password.is_empty()
            || username.chars().count() > USERNAME_MAX
            || password.chars().count() > PASSWORD_MAX
            || username.contains(['\r', '\n'])
        {
            return Some(FormOutcome::Failed {
                reason: "아이디와 비밀번호를 확인해 주세요(빈 칸이나 너무 긴 값)".into(),
                retry_token: self.release(token, false),
            });
        }
        self.held.lock().expect("held lock").insert(
            site.id.clone(),
            Held {
                username: username.to_owned(),
                password: password.to_owned(),
                expires: Utc::now()
                    + Duration::minutes(RECORDING_MINUTES)
                    + Duration::hours(RECIPE_CARD_HOURS),
            },
        );
        self.activity(
            "login_recipe",
            &format!(
                "{} 레시피 녹화에 쓸 로그인 정보를 받았다(메모리에만, 아직 저장하지 않음)",
                site.name
            ),
            None,
        );
        let note =
            "받았습니다. Lucia가 로그인 길을 남긴 뒤 확인 카드로 저장할지 묻습니다.".to_owned();
        self.notifier
            .notify(format!("✅ {}: {note}", site.name))
            .await;
        Some(FormOutcome::Done {
            site_name: site.name.clone(),
            note,
        })
    }

    /// 녹화 결과를 도구의 답으로.
    async fn stepped(
        &self,
        site: &SiteProfile,
        got: Stepped,
        run_id: Option<&str>,
        note: &str,
    ) -> RecipeReply {
        match got {
            Stepped::View(view) => RecipeReply::View(Box::new(view), note.to_owned()),
            Stepped::Code(hint) => RecipeReply::Note(format!(
                "인증 코드 칸이 나와 그 단계까지 적었다. {} 사용자가 코드를 넣어 로그인되면 login_recipe finish를 부른다.",
                self.request_code(site, &hint)
            )),
            Stepped::Human(why) => RecipeReply::Note(format!(
                "그 단계까지 적었다. {} 풀린 뒤 login_recipe finish를 부른다.",
                self.human_step(site, &why).await
            )),
            Stepped::Elsewhere(host) => RecipeReply::Note(format!(
                "적지 않았다. {} 사용자가 영역에 넣으면 같은 단계를 다시 짚는다.",
                self.realm_step(site, &host, run_id, false)
            )),
            // 다른 기기의 승인(결정 0080 C4): 승인 기다리기 단계까지 적었다. 사람이 대화 중이라 데몬이 따로 기다린다.
            Stepped::Approval(why, qr) => RecipeReply::Note(format!(
                "그 단계와 승인 기다리기 단계까지 적었다. {} 로그인되면 login_recipe finish를 부른다.",
                match self.approval_step(site, &why, qr, true).await {
                    Ok(n) | Err(n) => n,
                }
            )),
        }
    }

    /// 녹화를 시작한다: 계정을 두고, 아이디·비밀번호가 없으면 입력을 청하고, 있으면 로그인 주소를 연다.
    pub async fn recipe_start(
        &self,
        site: &SiteProfile,
        run_id: Option<&str>,
    ) -> Result<RecipeReply, String> {
        if self.handed_over() {
            return Err(HANDOVER_BUSY.into());
        }
        self.ensure_account(site);
        let site = self.site(&site.id).unwrap_or_else(|| site.clone());
        self.recipe_drop().await;
        // 다른 계정으로 로그인하는 계정(결정 0080 C4)은 아이디·비밀번호 없이 남긴다.
        let via = self.via_of(&site.id).is_some();
        let creds = if via {
            Some((String::new(), String::new()))
        } else {
            self.recipe_creds(&site).await
        };
        let Some((username, password)) = creds else {
            return self
                .recipe_ask_input(&site, run_id)
                .await
                .map(RecipeReply::Note);
        };
        let (mut rec, first) =
            Recorder::start(self.browser.as_ref(), &site, &username, &password).await?;
        rec.via = via;
        *self.recording.lock().await = Some(Recording {
            rec,
            expires: Utc::now() + Duration::minutes(RECORDING_MINUTES),
        });
        self.activity(
            "login_recipe",
            &format!("{} 로그인 레시피 녹화를 시작했다", site.display()),
            run_id,
        );
        Ok(self
            .stepped(
                &site,
                first,
                run_id,
                "녹화를 시작했다(로그인 주소를 열었다). 로그인까지 가는 단계를 하나씩 login_recipe step으로 짚는다. 로그인되면 login_recipe finish.",
            )
            .await)
    }

    /// 녹화: 단계 하나.
    pub async fn recipe_step(
        &self,
        args: &StepArgs,
        run_id: Option<&str>,
    ) -> Result<RecipeReply, String> {
        if self.handed_over() {
            return Err(HANDOVER_BUSY.into());
        }
        let mut slot = self.recording.lock().await;
        if slot.as_ref().is_some_and(|r| r.expires <= Utc::now())
            && let Some(old) = slot.take()
            && let Some(site) = self.site(&old.rec.site_id)
        {
            old.rec.abort(self.browser.as_ref(), &site).await;
        }
        let Some(rec) = slot.as_mut() else {
            return Err(NO_RECORDING.into());
        };
        let site = self
            .site(&rec.rec.site_id)
            .ok_or("녹화하던 계정이 사라졌다")?;
        let (username, password) = if rec.rec.via {
            // 다른 계정으로 로그인하는 계정(결정 0080 C4): 비밀을 넣을 일이 없다. 그 회사 화면의 누르기는 카드로 묻는다.
            if matches!(args.kind.as_str(), "username" | "password") {
                return Err(
                    "이 계정은 다른 계정으로 로그인한다: 아이디·비밀번호 단계를 두지 않는다".into(),
                );
            }
            if let Some(note) = self
                .consent_gate(&site, rec.rec.ctx(), args, run_id)
                .await?
            {
                return Ok(RecipeReply::Note(note));
            }
            (String::new(), String::new())
        } else {
            self.recipe_creds(&site)
                .await
                .ok_or("녹화에 쓸 아이디·비밀번호가 없다(login_recipe start부터)")?
        };
        let got = rec
            .rec
            .step(self.browser.as_ref(), &site, args, &username, &password)
            .await?;
        let done = format!("적었다({}단계).", rec.rec.steps().len());
        drop(slot);
        Ok(self.stepped(&site, got, run_id, &done).await)
    }

    /// 녹화를 마친다: 로그인됨 확인을 적고 지금 화면에서 맞는지 본 뒤 확인 카드를 올린다.
    pub async fn recipe_finish(
        &self,
        args: &FinishArgs,
        run_id: Option<&str>,
    ) -> Result<String, String> {
        let mut slot = self.recording.lock().await;
        let Some(mut rec) = slot.take().filter(|r| r.expires > Utc::now()) else {
            return Err(NO_RECORDING.into());
        };
        let site = self
            .site(&rec.rec.site_id)
            .ok_or("녹화하던 계정이 사라졌다")?;
        let password = self
            .recipe_creds(&site)
            .await
            .map(|(_, p)| p)
            .unwrap_or_default();
        let mut args = args.clone();
        if args.cookie.is_none() && args.pointer.is_none() && args.url_has.is_none() {
            // 녹화를 시작한 뒤 새로 생긴 쿠키 가운데 로그인 세션으로 보이는 이름(C1의 표지 후보 규칙).
            let fresh: Vec<String> = self
                .browser
                .cookie_names(&site.login.url)
                .await
                .unwrap_or_default()
                .into_iter()
                .filter(|n| !rec.rec.before.contains(n))
                .collect();
            args.cookie = marker_candidate(&fresh);
        }
        let steps = match rec
            .rec
            .finish(self.browser.as_ref(), &site, &args, &password)
            .await
        {
            Ok(s) => s,
            Err(e) => {
                *slot = Some(rec);
                return Err(e);
            }
        };
        drop(slot);
        let host = match self.via_of(&site.id) {
            Some(via) if rec.rec.via => format!(
                "없음({} 계정으로 로그인한다)",
                self.site(&via).map_or(via, |s| s.name)
            ),
            _ => rec
                .rec
                .password_host()
                .map_or_else(|| site.login_host(), str::to_owned),
        };
        self.post_recipe_card(&site, &steps, &host, run_id, None)?;
        self.activity(
            "login_recipe",
            &format!(
                "{} 로그인 레시피({}단계)의 확인 카드를 올렸다",
                site.display(),
                steps.len()
            ),
            run_id,
        );
        Ok(format!(
            "{} 로그인 레시피({}단계)의 확인 카드를 올렸다. 사용자가 [저장]을 누르면 다음 로그인부터 이 길로 한다.",
            site.display(),
            steps.len()
        ))
    }

    /// 녹화를 그만둔다.
    pub async fn recipe_cancel(&self) -> String {
        if self.recipe_drop().await {
            "녹화를 그만뒀다(적은 단계는 버렸다).".into()
        } else {
            "녹화 중인 것이 없다.".into()
        }
    }

    /// 녹화가 있으면 버리고 넣은 값을 비운다.
    async fn recipe_drop(&self) -> bool {
        let old = self.recording.lock().await.take();
        let Some(old) = old else {
            return false;
        };
        if let Some(site) = self.site(&old.rec.site_id) {
            old.rec.abort(self.browser.as_ref(), &site).await;
        }
        true
    }

    /// 녹화 중이고 비밀번호를 넣은 화면이다(그 화면에서 스크립트를 돌리지 않는다). 단계를 하는 중이어도 그렇다.
    pub fn recipe_typing(&self) -> bool {
        match self.recording.try_lock() {
            Ok(slot) => slot
                .as_ref()
                .is_some_and(|r| r.expires > Utc::now() && r.rec.typed()),
            Err(_) => true,
        }
    }

    /// 레시피 확인 카드를 올린다. `from`이 있으면 넘겨받기에서 사람이 한 조작을 남긴 순서다(결정 0080 C4: 카드에 그렇게
    /// 보이고, 적지 못한 단계·적지 않은 글 넣기가 있었는지도 보인다).
    pub(super) fn post_recipe_card(
        &self,
        site: &SiteProfile,
        steps: &[Step],
        password_host: &str,
        run_id: Option<&str>,
        from: Option<super::handover::FromHandover>,
    ) -> Result<String, String> {
        let Some(posts) = &self.approval_posts else {
            return Err("승인 카드를 올릴 수 없다(승인 데스크 없음)".into());
        };
        let now = Utc::now();
        let hash = recipe::hash(steps);
        let replaces = self
            .store()
            .login_recipe(&site.id)
            .ok()
            .flatten()
            .is_some_and(|r| r.hash != hash);
        let held = {
            let mut held = self.held.lock().expect("held lock");
            match held.get_mut(&site.id) {
                Some(h) => {
                    h.expires = h.expires.max(now + Duration::hours(RECIPE_CARD_HOURS));
                    true
                }
                None => false,
            }
        };
        let id = Uuid::new_v4().simple().to_string();
        self.store()
            .create_approval(
                &NewApproval {
                    id: id.clone(),
                    kind: crate::approvals::KIND_LOGIN_RECIPE.into(),
                    payload: json!({
                        "account": site.id,
                        "site_name": site.name,
                        "origin": site.origin,
                        "steps": steps,
                        "hash": hash,
                        "lines": recipe::describe(steps),
                        "password_host": password_host,
                        "replaces": replaces,
                        "held": held,
                        "from_handover": from.is_some(),
                        "skipped": from.is_some_and(|f| f.skipped),
                        "text_skipped": from.is_some_and(|f| f.text_skipped),
                    }),
                    summary: format!("로그인 레시피 → {}", site.display()),
                    run_id: run_id.map(str::to_owned),
                    expires_at: now + Duration::hours(RECIPE_CARD_HOURS),
                },
                now,
            )
            .map_err(|e| format!("승인 요청 저장: {e}"))?;
        posts
            .send(id.clone())
            .map_err(|_| "승인 데스크가 멈췄다".to_owned())?;
        Ok(id)
    }

    /// 확인 카드가 승인됐다: 카드에 고정한 단계(해시가 맞는 것)만 저장하고, 받아 둔 아이디·비밀번호가 있으면 함께
    /// 저장하고, 계정을 로그인됨으로 적는다.
    pub async fn confirm_recipe(&self, payload: &serde_json::Value) -> Result<String, String> {
        let account = payload["account"].as_str().unwrap_or_default();
        let site = self
            .site(account)
            .ok_or_else(|| format!("모르는 계정: {account}"))?;
        let steps: Vec<Step> = serde_json::from_value(payload["steps"].clone())
            .map_err(|e| format!("카드의 단계를 읽지 못했다: {e}"))?;
        let hash = recipe::hash(&steps);
        if payload["hash"].as_str() != Some(hash.as_str()) {
            return Err("카드의 단계가 확인한 것과 다르다(저장하지 않았다)".into());
        }
        // 다른 계정으로 로그인하는 계정(결정 0080 C4)의 레시피는 아이디·비밀번호 단계가 없어야 한다.
        if self.via_of(&site.id).is_some() {
            recipe::check_via(&steps, &site)
        } else {
            recipe::check(&steps, &site)
        }
        .map_err(|e| format!("저장하지 않았다: {e}"))?;
        self.store()
            .put_login_recipe(
                &site.id,
                &recipe::to_json(&steps),
                &hash,
                RecipeSource::Lucia,
                Utc::now(),
            )
            .map_err(|e| format!("저장하지 못했다: {e}"))?;
        let held = self
            .held
            .lock()
            .expect("held lock")
            .remove(&site.id)
            .filter(|h| h.expires > Utc::now());
        let saved = match held {
            Some(h) => self.save(&site, &h.username, &h.password).await.is_ok(),
            None => false,
        };
        self.clear_recipe_check(&site.id);
        self.logged_in(&site);
        self.episode(&format!(
            "[로그인] {}의 로그인 레시피를 사용자가 확인해 저장했다. 다음 로그인부터 이 길로 한다.",
            site.name
        ));
        Ok(format!(
            "로그인 레시피를 저장했습니다{}. 다음 로그인부터 이 길로 합니다.",
            if saved {
                "(받은 아이디·비밀번호도 저장)"
            } else {
                ""
            }
        ))
    }

    /// 확인 카드가 거절·만료로 닫혔다: 받아 둔 값을 버린다.
    pub fn recipe_closed(&self, account: &str) {
        self.held.lock().expect("held lock").remove(account);
    }

    /// 시험용: 녹화의 만료를 앞당긴다.
    #[cfg(test)]
    pub(super) async fn expire_recording(&self) {
        if let Some(r) = self.recording.lock().await.as_mut() {
            r.expires = Utc::now() - Duration::seconds(1);
        }
    }
}
