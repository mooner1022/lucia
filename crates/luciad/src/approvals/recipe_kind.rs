//! 로그인 레시피 확인 카드(결정 0080 C2). 카드에 고정한 단계와 해시만 저장한다. 비밀번호는 카드에 없다.

use std::sync::Arc;

use chrono::{DateTime, Utc};
use lucia_core::{Card, CardButton, CardField, CardTone, ConversationId};
use lucia_store::Approval;

use super::kinds::{ApprovalKind, Executed, KindCtx};
use super::{CardState, KIND_LOGIN_RECIPE, SiteLoginExec, action, escape_markdown};
use crate::browser::BoxFut;

/// 레시피 확인 카드. 단계의 글은 데몬이 만든 것이고(요소 이름은 인젝션 검사를 거쳤다), 그래도 칸 값은 이스케이프한다.
pub fn recipe_card(
    approval: &Approval,
    conversation: ConversationId,
    tz: chrono_tz::Tz,
    state: CardState<'_>,
) -> Card {
    let e = escape_markdown;
    let p = &approval.payload;
    let text = |k: &str| p[k].as_str().unwrap_or("").to_owned();
    let site_name = match text("site_name") {
        n if n.is_empty() => "사이트".to_owned(),
        n => n,
    };
    let short_id: String = approval.id.chars().take(8).collect();
    let when = |t: DateTime<Utc>| t.with_timezone(&tz).format("%m-%d %H:%M").to_string();
    let replaces = p["replaces"].as_bool().unwrap_or(false);
    let (headline, tone, buttons, footer) = match state {
        CardState::Open => (
            format!(
                "🧭 **{}의 로그인 길(레시피)을 저장할까요?**{}",
                e(&site_name),
                if replaces {
                    " 지금 것을 바꿉니다."
                } else {
                    ""
                }
            ),
            CardTone::Pending,
            vec![
                CardButton {
                    action: action(&approval.id, true),
                    label: "저장".into(),
                    primary: true,
                    prompt: None,
                    form: None,
                },
                CardButton {
                    action: action(&approval.id, false),
                    label: "안 함".into(),
                    primary: false,
                    prompt: None,
                    form: None,
                },
            ],
            format!(
                "요청 {short_id} · {}까지 답이 없으면 저장하지 않고 닫습니다",
                when(approval.expires_at)
            ),
        ),
        CardState::Closed { status, tone } => (
            status.to_owned(),
            tone,
            Vec::new(),
            match approval.decided_at {
                Some(t) => format!("요청 {short_id} · {} 처리", when(t)),
                None => format!("요청 {short_id}"),
            },
        ),
    };
    let field = |name: &str, value: String, inline: bool| CardField {
        name: name.to_owned(),
        value,
        inline,
    };
    let lines: Vec<String> = p["lines"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|l| l.as_str())
        .map(e)
        .collect();
    let mut fields = vec![
        field(
            "계정",
            match text("origin") {
                o if o.is_empty() => e(&site_name),
                o => format!("{} · {}", e(&site_name), e(&o)),
            },
            false,
        ),
        field("비밀번호가 들어가는 곳", e(&text("password_host")), true),
        field("단계", lines.join("\n"), false),
    ];
    if replaces {
        fields.push(field(
            "바뀌는 것",
            "이 계정에 이미 있는 레시피를 지금 것으로 바꾼다".to_owned(),
            false,
        ));
    }
    // 넘겨받기에서 남긴 순서(결정 0080 C4): Lucia가 아니라 사람이 화면에서 한 조작이다.
    let from_handover = p["from_handover"].as_bool().unwrap_or(false);
    if from_handover {
        fields.push(field(
            "남긴 곳",
            "넘겨받기에서 남긴 순서(사람이 화면에서 한 누르기와 저장된 값 넣기)".to_owned(),
            false,
        ));
        let mut gaps = Vec::new();
        if p["skipped"].as_bool().unwrap_or(false) {
            gaps.push("적지 못한 단계가 있다(새 창의 누르기, 이름으로 바꾸지 못한 누르기)");
        }
        if p["text_skipped"].as_bool().unwrap_or(false) {
            gaps.push("직접 넣은 글은 적지 않았다");
        }
        if !gaps.is_empty() {
            fields.push(field("빠진 것", gaps.join("\n"), false));
        }
    }
    if p["held"].as_bool().unwrap_or(false) {
        fields.push(field(
            "함께 저장",
            "녹화에 쓰려고 받아 둔 아이디·비밀번호".to_owned(),
            false,
        ));
    }
    Card {
        conversation,
        headline,
        title: "로그인 레시피 확인".to_owned(),
        fields,
        body: format!(
            "{} 저장하면 다음 로그인부터 데몬이 이 단계 그대로 합니다(모델 없이, 단계마다 로그인 영역과 칸 종류를 다시 봅니다). 단계나 비밀번호가 들어가는 곳이 이상하면 [안 함]을 누르세요. 비밀번호는 Lucia(모델)에게 가지 않습니다.",
            if from_handover {
                "화면을 넘겨받은 동안 하신 로그인을 한 단계씩 남겼습니다."
            } else {
                "Lucia가 이 사이트에 로그인하는 길을 한 단계씩 남겼습니다."
            }
        ),
        footer: Some(footer),
        tone,
        buttons,
    }
}

/// 로그인 레시피 확인(결정 0080 C2). 승인하면 카드의 단계를 그 계정의 레시피로 저장한다.
pub struct LoginRecipeKind {
    pub exec: Option<Arc<dyn SiteLoginExec>>,
}

impl ApprovalKind for LoginRecipeKind {
    fn kind(&self) -> &'static str {
        KIND_LOGIN_RECIPE
    }
    fn label(&self) -> &'static str {
        "로그인 레시피"
    }
    fn not_done(&self) -> &'static str {
        "저장하지 않았습니다"
    }
    fn card(
        &self,
        approval: &Approval,
        conversation: ConversationId,
        tz: chrono_tz::Tz,
        state: CardState<'_>,
    ) -> Card {
        recipe_card(approval, conversation, tz, state)
    }
    fn execute<'a>(
        &'a self,
        approval: &'a Approval,
        _ctx: &'a KindCtx,
        _input: Option<&'a lucia_core::SecretText>,
    ) -> BoxFut<'a, Executed> {
        Box::pin(async move {
            let result = match &self.exec {
                Some(exec) => exec.confirm_recipe(&approval.payload).await,
                None => Err("브라우저가 꺼져 있다".to_owned()),
            };
            Executed::simple(result, "login_recipe", "login_failed")
        })
    }
    fn closed(&self, approval: &Approval, _why: &str, _ctx: &KindCtx) {
        if let Some(exec) = &self.exec {
            exec.recipe_closed(approval.payload["account"].as_str().unwrap_or_default());
        }
    }
    fn interrupted(&self) -> (&'static str, &'static str, &'static str) {
        (
            "login_failed",
            "로그인 레시피 저장 도중 데몬이 멈춤",
            "⚠️ 처리 도중 데몬이 멈췄습니다. 관리 페이지 \"로그인\"에서 레시피를 확인해 주세요.",
        )
    }
    fn resume_wanted(&self, _approval: &Approval) -> bool {
        false
    }
}
