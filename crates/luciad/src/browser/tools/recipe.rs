//! `login_recipe`(결정 0080 C2): 로그인 레시피 녹화. 사람이 대화 중일 때만 한다. 계정·녹화·카드는
//! [`super::super::logins::SiteLogins`]가 맡고, 여기는 인자를 풀고 답을 화면 글로 만든다.

use chrono::Utc;

use super::super::Point;
use super::super::Pointer;
use super::super::logins::recipes::RecipeReply;
use super::super::recorder::{FinishArgs, StepArgs};
use super::{BrowserTools, Reply};

impl BrowserTools {
    /// 짚는 법: 요소 참조나 좌표 하나.
    fn recipe_pointer(args: &crate::mcp::LoginRecipe) -> Result<Option<Pointer>, String> {
        match (&args.r#ref, args.x, args.y) {
            (Some(_), Some(_), _) | (Some(_), _, Some(_)) => {
                Err("ref와 x,y 가운데 하나로만 짚는다".into())
            }
            (Some(r), None, None) => Ok(Some(Pointer::Ref(r.trim().to_owned()))),
            (None, Some(x), Some(y)) => Ok(Some(Pointer::At(Point { x, y }))),
            (None, None, None) => Ok(None),
            _ => Err("좌표는 x와 y를 함께 준다".into()),
        }
    }

    fn recipe_reply(
        &self,
        got: Result<RecipeReply, String>,
        since: chrono::DateTime<Utc>,
    ) -> Reply {
        match got {
            Ok(RecipeReply::Note(note)) => Reply::Note(note),
            Ok(RecipeReply::View(view, note)) => match self.page(&view, false, since) {
                Reply::Page(page) => Reply::PageWithNote { page, note },
                other => other,
            },
            Err(why) => Reply::Note(format!("하지 않았다: {why}")),
        }
    }

    /// `login_recipe` 도구.
    pub async fn login_recipe(&self, args: &crate::mcp::LoginRecipe, run: Option<&str>) -> Reply {
        if !crate::delegation::caller().is_some_and(|c| c.human) {
            return Reply::Note(
                "로그인 레시피는 사용자가 대화 중일 때만 남긴다. 로그인이 필요하다고 사용자에게 알린다.".into(),
            );
        }
        let since = Utc::now();
        match args.action.trim() {
            "start" => {
                let arg = args.site.as_deref().unwrap_or_default().trim();
                if arg.is_empty() {
                    return Reply::Note(
                        "start에는 site(로그인 페이지 주소나 내장 사이트 ID)가 필요하다.".into(),
                    );
                }
                let site = if arg.contains("://") {
                    let url = match self.egress.check_url(arg) {
                        Ok(u) => u,
                        Err(why) => return Reply::Note(format!("열 수 없는 주소다: {why}")),
                    };
                    match self.logins.profile_for(&url) {
                        Ok(s) => s,
                        Err(why) => return Reply::Note(format!("레시피를 남길 수 없다: {why}")),
                    }
                } else {
                    match self.logins.site(arg) {
                        Some(s) => s,
                        None => return Reply::Note(format!("모르는 사이트다: {arg}")),
                    }
                };
                // 다른 계정으로 로그인(결정 0080 C4): 그 회사 계정으로 정하고 아이디·비밀번호 없이 남긴다.
                if let Some(via) = args.via.as_deref().map(str::trim).filter(|v| !v.is_empty())
                    && let Err(why) = self.logins.set_via(&site.id, Some(via))
                {
                    return Reply::Note(format!("로그인 수단을 정하지 못했다: {why}"));
                }
                self.recipe_reply(self.logins.recipe_start(&site, run).await, since)
            }
            "step" => {
                let pointer = match Self::recipe_pointer(args) {
                    Ok(p) => p,
                    Err(why) => return Reply::Note(why),
                };
                let step = StepArgs {
                    kind: args.kind.clone().unwrap_or_default().trim().to_owned(),
                    pointer,
                    option: args.option.clone(),
                    url: args.url.clone(),
                    url_has: args.url_has.clone(),
                    secs: args.secs,
                };
                self.recipe_reply(self.logins.recipe_step(&step, run).await, since)
            }
            "finish" => {
                let pointer = match Self::recipe_pointer(args) {
                    Ok(p) => p,
                    Err(why) => return Reply::Note(why),
                };
                let finish = FinishArgs {
                    cookie: args.cookie.clone(),
                    pointer,
                    url_has: args.url_has.clone(),
                };
                match self.logins.recipe_finish(&finish, run).await {
                    Ok(note) => Reply::Note(note),
                    Err(why) => Reply::Note(format!("카드를 올리지 않았다: {why}")),
                }
            }
            "cancel" => Reply::Note(self.logins.recipe_cancel().await),
            other => Reply::Note(format!(
                "모르는 action이다: {other}. start·step·finish·cancel 가운데 하나다."
            )),
        }
    }
}
