//! 로그인 레시피 녹화(결정 0080 C2): Lucia가 화면의 요소를 짚으면 데몬이 그 단계를 검증하고 실제로 한 뒤 오래 가는
//! 이름으로 적는다. 비밀은 부르는 쪽이 매번 넘기고 여기에는 남기지 않는다. 저장은 하지 않는다(확인 카드가 한다).
//! 데몬 없이도 쓸 수 있게(`luciad browser-check`) 계정·카드와 떨어져 있다.

use super::recipe::{self, CheckError, Ctx, FrameSel, Step, StepEnd, Target};
use super::{Browser, BrowserError, LoginResult, PageView, Pointer, SiteProfile};

/// 동의 화면의 누르기(결정 0080 C4): 사용자가 카드로 허락한 클릭을 처음에만 나오는 단계로 적는다.
mod consent;

/// 녹화 중 단계 하나의 인자(도구의 인자 그대로).
#[derive(Debug, Clone, Default)]
pub struct StepArgs {
    /// open, click, choose, username, password, code, wait, frame.
    pub kind: String,
    pub pointer: Option<Pointer>,
    pub option: Option<String>,
    pub url: Option<String>,
    pub url_has: Option<String>,
    pub secs: Option<u32>,
}

/// 로그인됨 확인(finish)의 인자. 아무것도 없으면 표지 후보 쿠키나 일반 규칙.
#[derive(Debug, Clone, Default)]
pub struct FinishArgs {
    pub cookie: Option<String>,
    pub pointer: Option<Pointer>,
    pub url_has: Option<String>,
}

/// 단계를 한 결과.
#[derive(Debug, Clone)]
pub enum Stepped {
    /// 했다: 새 화면.
    View(PageView),
    /// 인증 코드 칸이 나왔다(코드 카드로 넣는다).
    Code(String),
    /// 사람이 풀 단계가 나왔다.
    Human(String),
    /// 영역 밖의 호스트다(사용자가 영역에 넣을 수 있다). 적지 않았다.
    Elsewhere(String),
    /// 다른 기기의 승인을 기다리는 화면이 나왔다(결정 0080 C4). 승인 기다리기 단계까지 적었다. (문구, QR인가).
    Approval(String, bool),
}

pub struct Recorder {
    pub site_id: String,
    steps: Vec<Step>,
    ctx: Ctx,
    /// 녹화를 시작할 때의 쿠키 이름(로그인됨 표지 후보를 가린다).
    pub before: Vec<String>,
    /// 비밀번호를 넣은 문서의 호스트(카드에 보인다).
    password_host: Option<String>,
    /// 다른 계정으로 로그인하는 계정의 녹화다(결정 0080 C4): 아이디·비밀번호 없이 마친다.
    pub via: bool,
}

fn masked(e: &BrowserError) -> String {
    crate::mask::global().mask(&e.to_string())
}

fn host_of(url: &str) -> Option<String> {
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_ascii_lowercase))
}

impl Recorder {
    /// 로그인 주소를 열고 녹화를 시작한다.
    pub async fn start(
        browser: &dyn Browser,
        site: &SiteProfile,
        username: &str,
        password: &str,
    ) -> Result<(Self, Stepped), String> {
        let before = browser
            .cookie_names(&site.login.url)
            .await
            .unwrap_or_default();
        let mut me = Self {
            site_id: site.id.clone(),
            steps: Vec::new(),
            ctx: Ctx::default(),
            before,
            password_host: None,
            via: false,
        };
        let open = StepArgs {
            kind: "open".into(),
            url: Some(site.login.url.clone()),
            ..StepArgs::default()
        };
        let first = me.step(browser, site, &open, username, password).await?;
        Ok((me, first))
    }

    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    /// 비밀번호를 넣었다(그 화면에서 스크립트를 돌리지 않는다).
    pub fn typed(&self) -> bool {
        self.ctx.typed
    }

    pub fn password_host(&self) -> Option<&str> {
        self.password_host.as_deref()
    }

    /// 짚은 요소의 이름과 그 프레임.
    async fn target(
        &self,
        browser: &dyn Browser,
        pointer: Option<&Pointer>,
        what: &str,
    ) -> Result<Option<(Target, Option<FrameSel>)>, String> {
        let Some(p) = pointer else {
            return Ok(None);
        };
        browser
            .recipe_target(&self.ctx, p)
            .await
            .map(Some)
            .map_err(|e| format!("{what}: {}", masked(&e)))
    }

    /// 단계 하나를 검증하고 실제로 한 뒤 적는다.
    pub async fn step(
        &mut self,
        browser: &dyn Browser,
        site: &SiteProfile,
        args: &StepArgs,
        username: &str,
        password: &str,
    ) -> Result<Stepped, String> {
        let pointer = args.pointer.as_ref();
        let need = |what: &str| format!("{what}에는 짚을 요소(ref 또는 x,y)가 필요하다");
        let (step, frame): (Step, Option<Option<FrameSel>>) = match args.kind.as_str() {
            "open" => {
                let url = args.url.clone().ok_or("open에는 url이 필요하다")?;
                (Step::Open { url }, None)
            }
            "click" => {
                let (target, frame) = self
                    .target(browser, pointer, "누를 요소")
                    .await?
                    .ok_or_else(|| need("click"))?;
                (
                    Step::Click {
                        target,
                        optional: false,
                    },
                    Some(frame),
                )
            }
            "choose" => {
                let (target, frame) = self
                    .target(browser, pointer, "고를 요소")
                    .await?
                    .ok_or_else(|| need("choose"))?;
                (
                    Step::Choose {
                        target,
                        option: args.option.clone(),
                    },
                    Some(frame),
                )
            }
            "username" | "password" | "code" => {
                let found = self.target(browser, pointer, "칸").await?;
                let frame = found.as_ref().map(|(_, f)| f.clone());
                let target = found.map(|(t, _)| t);
                let step = match args.kind.as_str() {
                    "username" => Step::Username { target },
                    "password" => Step::Password { target },
                    _ => Step::Code { target },
                };
                (step, frame)
            }
            "wait" => {
                let found = self.target(browser, pointer, "기다릴 요소").await?;
                let frame = found.as_ref().map(|(_, f)| f.clone());
                (
                    Step::Wait {
                        target: found.map(|(t, _)| t),
                        url_has: args.url_has.clone(),
                        secs: args.secs.unwrap_or(10),
                    },
                    frame,
                )
            }
            "frame" => {
                let frame = match self.target(browser, pointer, "프레임 안의 요소").await? {
                    Some((_, Some(f))) => Some(f),
                    Some((_, None)) => return Err("그 자리는 프레임 안이 아니다".into()),
                    None => None,
                };
                (Step::Frame { frame }, None)
            }
            "approval" => {
                return Err(
                    "앱·QR 승인 기다리기는 지금 남기지 않는다(그런 사이트는 화면 넘겨받기로 사람이 푼다)".into(),
                );
            }
            "logged_in" => return Err("로그인됨 확인은 finish로 남긴다".into()),
            other => return Err(format!("모르는 단계 종류다: {other}")),
        };
        // 짚은 요소가 지금과 다른 문서(프레임)에 있으면 프레임 들어가기·나오기를 먼저 적는다.
        let mut todo = Vec::new();
        if let Some(frame) = frame
            && !self.ctx.popup
            && frame != self.ctx.frame
        {
            todo.push(Step::Frame { frame });
        }
        todo.push(step);
        let mut all = self.steps.clone();
        for s in &todo {
            all.push(s.clone());
            match recipe::check_step(s, site, all.len()) {
                Ok(()) => {}
                Err(CheckError::Outside(host)) => return Ok(Stepped::Elsewhere(host)),
                Err(CheckError::Bad(why)) => return Err(why),
            }
        }
        recipe::check_shape(&all, false).map_err(|e| e.to_string())?;
        let mut ctx = self.ctx.clone();
        let mut done = Vec::new();
        for s in todo {
            let end = browser
                .recipe_step(site, &ctx, &s, username, password)
                .await
                .map_err(|e| masked(&e))?;
            match end {
                StepEnd::Next(next) => {
                    if matches!(s, Step::Password { .. }) {
                        self.password_host = match &next.frame {
                            Some(f) => Some(f.host.clone()),
                            None => browser
                                .recipe_view(&next)
                                .await
                                .ok()
                                .and_then(|v| host_of(&v.url)),
                        };
                    }
                    ctx = next;
                    done.push(s);
                }
                StepEnd::End(LoginResult::NeedsCode { hint }) => {
                    let coded = matches!(s, Step::Code { .. });
                    done.push(s);
                    if !coded {
                        done.push(Step::Code { target: None });
                    }
                    self.steps.extend(done);
                    self.ctx = ctx;
                    return Ok(Stepped::Code(hint));
                }
                StepEnd::End(LoginResult::NeedsHuman { why }) => {
                    done.push(s);
                    self.steps.extend(done);
                    self.ctx = ctx;
                    return Ok(Stepped::Human(why));
                }
                StepEnd::End(LoginResult::NeedsApproval { why, qr }) => {
                    done.push(s);
                    done.push(consent::approval_step());
                    self.steps.extend(done);
                    self.ctx = ctx;
                    return Ok(Stepped::Approval(why, qr));
                }
                StepEnd::End(LoginResult::Elsewhere { host }) => {
                    self.steps.extend(done);
                    self.ctx = ctx;
                    return Ok(Stepped::Elsewhere(host));
                }
                StepEnd::End(LoginResult::RecipeFailed { why, .. }) => {
                    self.steps.extend(done);
                    self.ctx = ctx;
                    return Err(format!("그 단계를 하지 못해 적지 않았다: {why}"));
                }
                StepEnd::End(LoginResult::Rejected(why)) => {
                    self.steps.extend(done);
                    self.ctx = ctx;
                    return Err(format!("사이트가 받지 않았다: {why}"));
                }
                StepEnd::End(LoginResult::LoggedIn | LoginResult::AlreadyLoggedIn) => {
                    done.push(s);
                }
            }
        }
        self.steps.extend(done);
        self.ctx = ctx;
        let view = browser
            .recipe_view(&self.ctx)
            .await
            .map_err(|e| masked(&e))?;
        Ok(Stepped::View(view))
    }

    /// 로그인됨 확인을 적고 지금 화면에서 맞는지 본다. 정적 검증을 지난 레시피 전체.
    pub async fn finish(
        &mut self,
        browser: &dyn Browser,
        site: &SiteProfile,
        args: &FinishArgs,
        password: &str,
    ) -> Result<Vec<Step>, String> {
        let target = self
            .target(browser, args.pointer.as_ref(), "로그인됨을 보일 요소")
            .await?
            .map(|(t, _)| t);
        let last = Step::LoggedIn {
            cookie: args.cookie.clone(),
            target,
            url_has: args.url_has.clone(),
        };
        let mut steps = self.steps.clone();
        steps.push(last.clone());
        if self.via {
            recipe::check_via(&steps, site).map_err(|e| e.to_string())?;
        } else {
            recipe::check(&steps, site).map_err(|e| e.to_string())?;
        }
        let end = browser
            .recipe_step(site, &self.ctx, &last, "", password)
            .await
            .map_err(|e| masked(&e))?;
        match end {
            StepEnd::End(LoginResult::LoggedIn) => Ok(steps),
            StepEnd::End(LoginResult::NeedsCode { .. }) => {
                Err("인증 코드 칸이 보인다. 코드를 넣어 로그인한 뒤 finish를 다시 부른다".into())
            }
            StepEnd::End(LoginResult::NeedsHuman { why }) => Err(format!(
                "사람이 풀 단계가 보인다({why}). 풀린 뒤 finish를 다시 부른다"
            )),
            StepEnd::End(LoginResult::Rejected(why)) => {
                Err(format!("로그인 칸이 그대로라 로그인되지 않았다: {why}"))
            }
            StepEnd::End(LoginResult::RecipeFailed { why, .. }) => {
                Err(format!("지금 화면에서 로그인됨이 확인되지 않는다: {why}"))
            }
            StepEnd::End(other) => Err(format!(
                "지금 화면에서 로그인됨이 확인되지 않는다: {other:?}"
            )),
            StepEnd::Next(_) => Err("지금 화면에서 로그인됨이 확인되지 않는다".into()),
        }
    }

    /// 녹화를 그만둔다: 넣은 값을 비우고 로그인 창을 닫는다.
    pub async fn abort(&self, browser: &dyn Browser, site: &SiteProfile) {
        browser.recipe_abort(site, &self.ctx).await;
    }

    /// 넘겨받기 녹화(결정 0080 C4): 계정의 로그인 주소 열기 하나로 시작한다. 아무것도 실행하지 않는다(사람이 이미
    /// 화면에서 한 것을 [`Self::note`]로 적기만 한다).
    pub fn noting(site: &SiteProfile) -> Self {
        Self {
            site_id: site.id.clone(),
            steps: vec![Step::Open {
                url: site.login.url.clone(),
            }],
            ctx: Ctx::default(),
            before: Vec::new(),
            password_host: None,
            via: false,
        }
    }

    /// 사람이 이미 한 단계를 적기만 한다(실행하지 않는다). `frame`은 짚은 요소가 든 프레임(최상위면 `None`):
    /// 지금과 다르면 프레임 들어가기·나오기를 먼저 적는다. `password_host`는 비밀번호를 넣은 문서의 호스트(프레임
    /// 밖일 때 카드에 보인다). 검증에 걸리면 아무것도 적지 않고 까닭을 돌려준다.
    pub fn note(
        &mut self,
        site: &SiteProfile,
        step: Step,
        frame: Option<FrameSel>,
        password_host: Option<&str>,
    ) -> Result<(), String> {
        let mut todo = Vec::new();
        if frame != self.ctx.frame {
            todo.push(Step::Frame {
                frame: frame.clone(),
            });
        }
        todo.push(step);
        let mut all = self.steps.clone();
        for s in &todo {
            all.push(s.clone());
            recipe::check_step(s, site, all.len()).map_err(|e| e.to_string())?;
        }
        recipe::check_shape(&all, false).map_err(|e| e.to_string())?;
        if todo.iter().any(|s| matches!(s, Step::Password { .. })) {
            self.password_host = match &frame {
                Some(f) => Some(f.host.clone()),
                None => password_host.map(str::to_ascii_lowercase),
            };
        }
        self.ctx.frame = frame;
        self.steps = all;
        Ok(())
    }

    /// 적은 단계에 로그인됨 확인을 붙인 초안. 전체 정적 검증(`recipe::check`)을 지나야 한다.
    pub fn draft(&self, site: &SiteProfile, last: Step) -> Result<Vec<Step>, String> {
        let mut steps = self.steps.clone();
        steps.push(last);
        recipe::check(&steps, site).map_err(|e| e.to_string())?;
        Ok(steps)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::fake::{FakeBrowser, element};
    use super::super::recipe::Target;
    use super::*;

    fn site() -> SiteProfile {
        SiteProfile::generic(&url::Url::parse("https://www.school.ac.kr/login").unwrap())
            .unwrap()
            .with_account(&["auth.partner.com".into()], None)
    }

    fn target(tag: &str, kind: &str, label: &str) -> Target {
        Target {
            css: format!("#{label}"),
            tag: tag.into(),
            kind: kind.into(),
            label: label.into(),
        }
    }

    fn page(url: &str) -> PageView {
        PageView {
            url: url.into(),
            elements: vec![element("e1", "button", "학교 선택")],
            ..PageView::default()
        }
    }

    #[tokio::test]
    async fn recording_walks_points_frames_and_finishes_without_secrets() {
        let b = Arc::new(FakeBrowser::default());
        let s = site();
        b.pages
            .lock()
            .unwrap()
            .push_back(Ok(page("https://www.school.ac.kr/login")));
        let (mut r, first) = Recorder::start(b.as_ref(), &s, "me", "pw-secret-1")
            .await
            .unwrap();
        assert!(matches!(first, Stepped::View(_)));
        // 최상위의 단추, 그다음 프레임 안의 칸(좌표): 프레임 들어가기가 먼저 적힌다.
        b.targets
            .lock()
            .unwrap()
            .push_back(Ok((target("BUTTON", "button", "school"), None)));
        let click = StepArgs {
            kind: "click".into(),
            pointer: Some(Pointer::Ref("e1".into())),
            ..StepArgs::default()
        };
        assert!(matches!(
            r.step(b.as_ref(), &s, &click, "me", "pw-secret-1")
                .await
                .unwrap(),
            Stepped::View(_)
        ));
        let frame = FrameSel {
            host: "auth.partner.com".into(),
            path: "/sso".into(),
        };
        b.targets
            .lock()
            .unwrap()
            .push_back(Ok((target("INPUT", "password", "pw"), Some(frame.clone()))));
        let pw = StepArgs {
            kind: "password".into(),
            pointer: Some(Pointer::At(super::super::Point { x: 10, y: 20 })),
            ..StepArgs::default()
        };
        r.step(b.as_ref(), &s, &pw, "me", "pw-secret-1")
            .await
            .unwrap();
        assert_eq!(r.password_host(), Some("auth.partner.com"));
        let names: Vec<&str> = r.steps().iter().map(Step::name).collect();
        assert_eq!(names, ["open", "click", "frame", "password"]);
        // 영역 밖의 주소는 적지 않는다.
        let out = StepArgs {
            kind: "open".into(),
            url: Some("https://evil.example.net/login".into()),
            ..StepArgs::default()
        };
        assert!(matches!(
            r.step(b.as_ref(), &s, &out, "me", "pw-secret-1").await.unwrap(),
            Stepped::Elsewhere(h) if h == "evil.example.net"
        ));
        assert_eq!(r.steps().len(), 4);
        // 하지 못한 단계는 적지 않는다.
        b.targets.lock().unwrap().push_back(Ok((
            target("BUTTON", "submit", "login"),
            Some(frame.clone()),
        )));
        b.step_ends
            .lock()
            .unwrap()
            .push_back(Ok(StepEnd::End(LoginResult::RecipeFailed {
                step: 0,
                why: "누를 요소가 없다".into(),
            })));
        let submit = StepArgs {
            kind: "click".into(),
            pointer: Some(Pointer::At(super::super::Point { x: 10, y: 60 })),
            ..StepArgs::default()
        };
        assert!(
            r.step(b.as_ref(), &s, &submit, "me", "pw-secret-1")
                .await
                .is_err()
        );
        assert_eq!(r.steps().len(), 4);
        b.targets
            .lock()
            .unwrap()
            .push_back(Ok((target("BUTTON", "submit", "login"), Some(frame))));
        r.step(b.as_ref(), &s, &submit, "me", "pw-secret-1")
            .await
            .unwrap();
        // 끝: 로그인됨 확인을 지금 화면에서 본다.
        b.step_ends
            .lock()
            .unwrap()
            .push_back(Ok(StepEnd::End(LoginResult::LoggedIn)));
        let steps = r
            .finish(
                b.as_ref(),
                &s,
                &FinishArgs {
                    cookie: Some("SESSION".into()),
                    ..FinishArgs::default()
                },
                "pw-secret-1",
            )
            .await
            .unwrap();
        assert!(recipe::check(&steps, &s).is_ok());
        let json = recipe::to_json(&steps);
        assert!(!json.contains("pw-secret-1") && !json.contains("\"me\""));
    }

    /// 넘겨받기 녹화(결정 0080 C4): 실행하지 않고 적기만 하고, 프레임을 따라가며, 검증에 걸리면 적지 않는다.
    #[test]
    fn noting_only_writes_steps_and_keeps_the_shape() {
        let s = site();
        let mut r = Recorder::noting(&s);
        assert_eq!(r.steps().len(), 1);
        r.note(
            &s,
            Step::Click {
                target: target("BUTTON", "button", "school"),
                optional: false,
            },
            None,
            None,
        )
        .unwrap();
        let frame = FrameSel {
            host: "auth.partner.com".into(),
            path: "/sso".into(),
        };
        r.note(
            &s,
            Step::Password {
                target: Some(target("INPUT", "password", "pw")),
            },
            Some(frame.clone()),
            Some("www.school.ac.kr"),
        )
        .unwrap();
        assert_eq!(r.password_host(), Some("auth.partner.com"));
        let names: Vec<&str> = r.steps().iter().map(Step::name).collect();
        assert_eq!(names, ["open", "click", "frame", "password"]);
        // 두 번째 비밀번호, 영역 밖의 프레임, 글 칸이 아닌 아이디는 적지 않는다.
        assert!(
            r.note(
                &s,
                Step::Password { target: None },
                Some(frame.clone()),
                None
            )
            .is_err()
        );
        let out = FrameSel {
            host: "evil.example.net".into(),
            path: "/".into(),
        };
        assert!(
            r.note(
                &s,
                Step::Click {
                    target: target("BUTTON", "button", "x"),
                    optional: false,
                },
                Some(out),
                None,
            )
            .is_err()
        );
        assert!(
            r.note(
                &s,
                Step::Username {
                    target: Some(target("BUTTON", "button", "id")),
                },
                Some(frame),
                None,
            )
            .is_err()
        );
        assert_eq!(r.steps().len(), 4);
        // 최상위로 돌아오면 프레임 나오기를 먼저 적는다.
        r.note(
            &s,
            Step::Click {
                target: target("BUTTON", "submit", "login"),
                optional: false,
            },
            None,
            None,
        )
        .unwrap();
        let names: Vec<&str> = r.steps().iter().map(Step::name).collect();
        assert_eq!(
            names,
            ["open", "click", "frame", "password", "frame", "click"]
        );
        let steps = r
            .draft(
                &s,
                Step::LoggedIn {
                    cookie: None,
                    target: None,
                    url_has: None,
                },
            )
            .unwrap();
        assert!(recipe::check(&steps, &s).is_ok());
        // 비밀번호를 넣지 않은 순서는 초안이 되지 않는다.
        let bare = Recorder::noting(&s);
        assert!(
            bare.draft(
                &s,
                Step::LoggedIn {
                    cookie: None,
                    target: None,
                    url_has: None,
                },
            )
            .is_err()
        );
    }

    #[tokio::test]
    async fn finish_needs_the_logged_in_check_to_hold_now() {
        let b = Arc::new(FakeBrowser::default());
        let s = site();
        let (mut r, _) = Recorder::start(b.as_ref(), &s, "me", "pw").await.unwrap();
        r.step(
            b.as_ref(),
            &s,
            &StepArgs {
                kind: "password".into(),
                ..StepArgs::default()
            },
            "me",
            "pw",
        )
        .await
        .unwrap();
        // 가짜 브라우저의 기본(넘어간다)은 로그인됨이 아니다.
        assert!(
            r.finish(b.as_ref(), &s, &FinishArgs::default(), "pw")
                .await
                .is_err()
        );
        // 승인 기다리기·로그인됨 단계는 step으로 남기지 않는다.
        for kind in ["approval", "logged_in", "nope"] {
            let args = StepArgs {
                kind: kind.into(),
                ..StepArgs::default()
            };
            assert!(r.step(b.as_ref(), &s, &args, "me", "pw").await.is_err());
        }
        // 비밀번호 넣기는 한 번만.
        let again = StepArgs {
            kind: "password".into(),
            ..StepArgs::default()
        };
        assert!(r.step(b.as_ref(), &s, &again, "me", "pw").await.is_err());
    }
}
