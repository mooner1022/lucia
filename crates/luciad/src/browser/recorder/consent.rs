//! 동의 화면의 누르기(결정 0080 C4): 다른 계정으로 로그인하는 계정의 녹화에서 그 회사 호스트의 화면을 누르려 하면
//! 데몬은 누르지 않고 사용자에게 카드로 묻는다(`login_consent`). 허락되면 여기서 이름으로 다시 찾아 누르고 처음에만
//! 나오는 단계(`optional`)로 적는다. 거절이면 아무것도 적지 않는다(부르지 않는다).

use super::*;

/// 녹화에서 승인 대기 화면이 나왔을 때 적는 기다리기 단계(결정 0080 C4).
pub(super) fn approval_step() -> Step {
    Step::Approval {
        secs: crate::browser::logins::waiting::APPROVAL_WAIT_SECS as u32,
    }
}

impl Recorder {
    /// 지금 단계를 하는 자리(동의 카드가 그 화면의 호스트·글을 읽는다).
    pub fn ctx(&self) -> &Ctx {
        &self.ctx
    }

    /// 사용자가 카드로 허락한 누르기를 한다: 이름으로 다시 찾아 누르고 처음에만 나오는 단계로 적는다. 비밀은 넣지 않는다.
    pub async fn consent_click(
        &mut self,
        browser: &dyn Browser,
        site: &SiteProfile,
        target: Target,
        frame: Option<FrameSel>,
    ) -> Result<Stepped, String> {
        let mut todo = Vec::new();
        if !self.ctx.popup && frame != self.ctx.frame {
            todo.push(Step::Frame { frame });
        }
        todo.push(Step::Click {
            target,
            optional: true,
        });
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
                .recipe_step(site, &ctx, &s, "", "")
                .await
                .map_err(|e| masked(&e))?;
            match end {
                StepEnd::Next(next) => {
                    ctx = next;
                    done.push(s);
                }
                StepEnd::End(LoginResult::LoggedIn | LoginResult::AlreadyLoggedIn) => done.push(s),
                StepEnd::End(LoginResult::NeedsCode { hint }) => {
                    done.push(s);
                    done.push(Step::Code { target: None });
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
                    done.push(approval_step());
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
}
