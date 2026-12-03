//! 로그인 동의 확인 카드(결정 0080 C4): 다른 계정으로 로그인하는 계정의 레시피 녹화에서 그 회사 호스트의 화면(동의
//! 화면)을 누르기 전에 묻는다. 화면의 글은 바깥 글이라 글로만 싣는다(이스케이프). 비밀은 카드에 없다.

use std::sync::Arc;

use chrono::{DateTime, Utc};
use lucia_core::{Card, CardButton, CardField, CardTone, ConversationId};
use lucia_store::Approval;

use super::kinds::{ApprovalKind, Executed, KindCtx};
use super::{CardState, KIND_LOGIN_CONSENT, SiteLoginExec, action, escape_markdown};
use crate::browser::BoxFut;

/// 동의 확인 카드: 호스트, 누르려는 요소의 이름, 화면의 글 발췌(무엇을 내주는지), 경고.
pub fn consent_card(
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
    let via_name = match text("via_name") {
        n if n.is_empty() => "그 회사".to_owned(),
        n => n,
    };
    let host = text("host");
    let short_id: String = approval.id.chars().take(8).collect();
    let when = |t: DateTime<Utc>| t.with_timezone(&tz).format("%m-%d %H:%M").to_string();
    let (headline, tone, buttons, footer) = match state {
        CardState::Open => (
            format!(
                "🤝 **{}에 {} 계정으로 로그인하려면 {}의 화면을 눌러야 합니다.** 눌러도 될까요?",
                e(&site_name),
                e(&via_name),
                e(&host)
            ),
            CardTone::Pending,
            vec![
                CardButton {
                    action: action(&approval.id, true),
                    label: "눌러도 됨".into(),
                    primary: true,
                    prompt: None,
                    form: None,
                },
                CardButton {
                    action: action(&approval.id, false),
                    label: "거절".into(),
                    primary: false,
                    prompt: None,
                    form: None,
                },
            ],
            format!(
                "요청 {short_id} · {}까지 답이 없으면 누르지 않고 닫습니다",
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
    let label = match text("label") {
        l if l.is_empty() => "(이름 없는 요소)".to_owned(),
        l => l,
    };
    let mut fields = vec![
        field(
            "계정",
            match text("origin") {
                o if o.is_empty() => e(&site_name),
                o => format!("{} · {}", e(&site_name), e(&o)),
            },
            false,
        ),
        field("로그인 수단", format!("{} 계정", e(&via_name)), true),
        field("화면의 호스트", e(&host), true),
        field("누르려는 것", e(&label), false),
    ];
    let excerpt = text("excerpt");
    if !excerpt.is_empty() {
        fields.push(field("화면의 글(발췌)", e(&excerpt), false));
    }
    let warning = text("warning");
    if !warning.is_empty() {
        fields.push(field("주의", e(&warning), false));
    }
    Card {
        conversation,
        headline,
        title: "로그인 동의 확인".to_owned(),
        fields,
        body: "Lucia가 이 사이트의 로그인 길(레시피)을 남기는 중입니다. 그 회사 계정이 이 사이트에 무엇을 내주는지(이름, 이메일, 연락처 등) 화면의 글을 확인하고, 괜찮으면 [눌러도 됨]을 누르세요. 데몬이 그 단추를 누르고 \"처음에만 나오는 단계\"로 적습니다. 거절하면 누르지도 적지도 않습니다. 화면의 글은 그 사이트가 보인 것이며 Lucia가 쓴 것이 아닙니다.".to_owned(),
        footer: Some(footer),
        tone,
        buttons,
    }
}

/// 로그인 동의 확인(결정 0080 C4). 승인하면 녹화 중인 계정의 그 요소를 누르고 적는다.
pub struct LoginConsentKind {
    pub exec: Option<Arc<dyn SiteLoginExec>>,
}

impl ApprovalKind for LoginConsentKind {
    fn kind(&self) -> &'static str {
        KIND_LOGIN_CONSENT
    }
    fn label(&self) -> &'static str {
        "로그인 동의"
    }
    fn not_done(&self) -> &'static str {
        "누르지 않았습니다"
    }
    fn card(
        &self,
        approval: &Approval,
        conversation: ConversationId,
        tz: chrono_tz::Tz,
        state: CardState<'_>,
    ) -> Card {
        consent_card(approval, conversation, tz, state)
    }
    fn execute<'a>(
        &'a self,
        approval: &'a Approval,
        _ctx: &'a KindCtx,
        _input: Option<&'a lucia_core::SecretText>,
    ) -> BoxFut<'a, Executed> {
        Box::pin(async move {
            let result = match &self.exec {
                Some(exec) => exec.confirm_consent(&approval.payload).await,
                None => Err("브라우저가 꺼져 있다".to_owned()),
            };
            Executed::simple(result, "login_recipe", "login_failed")
        })
    }
    fn closed(&self, approval: &Approval, _why: &str, _ctx: &KindCtx) {
        if let Some(exec) = &self.exec {
            exec.consent_closed(&approval.payload);
        }
    }
    fn interrupted(&self) -> (&'static str, &'static str, &'static str) {
        (
            "login_failed",
            "로그인 동의 처리 도중 데몬이 멈춤",
            "⚠️ 처리 도중 데몬이 멈췄습니다. Lucia에게 녹화를 다시 해 달라고 해 주세요.",
        )
    }
    fn resume_wanted(&self, _approval: &Approval) -> bool {
        false
    }
}
