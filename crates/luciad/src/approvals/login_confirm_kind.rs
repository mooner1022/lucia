//! 로그인 확인 카드(결정 0080 C4): 화면 넘겨받기가 끝났는데 로그인됐는지 데몬이 가리지 못했을 때 사용자에게 묻는다.
//! [로그인됐어요] = 로그인됨으로 적는다(넘겨받기에서 남긴 순서가 실려 있으면 레시피 확인 카드를 따로 올린다),
//! [아니요] = "사람 필요"로 둔다, 만료 = 그대로 둔다.

use std::sync::Arc;

use chrono::{DateTime, Utc};
use lucia_core::{Card, CardButton, CardField, CardTone, ConversationId};
use lucia_store::{Approval, ApprovalStatus};

use super::kinds::{ApprovalKind, Executed, KindCtx};
use super::{CardState, KIND_LOGIN_CONFIRM, SiteLoginExec, action, escape_markdown};
use crate::browser::BoxFut;

/// 로그인 확인 카드. 단계의 글은 데몬이 만든 것이고(요소 이름은 인젝션 검사를 거쳤다), 그래도 칸 값은 이스케이프한다.
pub fn confirm_card(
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
    let recipe = p.get("recipe").filter(|r| r.is_object());
    let (headline, tone, buttons, footer) = match state {
        CardState::Open => (
            format!("🔐 **{}에 로그인되셨나요?**", e(&site_name)),
            CardTone::Pending,
            vec![
                CardButton {
                    action: action(&approval.id, true),
                    label: "로그인됐어요".into(),
                    primary: true,
                    prompt: None,
                    form: None,
                },
                CardButton {
                    action: action(&approval.id, false),
                    label: "아니요".into(),
                    primary: false,
                    prompt: None,
                    form: None,
                },
            ],
            format!(
                "요청 {short_id} · {}까지 답이 없으면 그대로 둡니다",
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
    let mut fields = vec![
        field(
            "계정",
            match text("origin") {
                o if o.is_empty() => e(&site_name),
                o => format!("{} · {}", e(&site_name), e(&o)),
            },
            false,
        ),
        field(
            "까닭",
            if text("why") == "awaiting" {
                "사람 확인 단계에서 멈춘 로그인을 화면 넘겨받기로 이어 했습니다".to_owned()
            } else {
                "화면을 넘겨받은 동안 이 계정의 로그인 페이지를 열었습니다".to_owned()
            },
            false,
        ),
    ];
    if let Some(r) = recipe {
        let lines: Vec<String> = r["lines"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|l| l.as_str())
            .map(e)
            .collect();
        fields.push(field("넘겨받기에서 남긴 순서", lines.join("\n"), false));
        fields.push(field(
            "그다음",
            "[로그인됐어요]를 누르면 이 순서를 레시피로 저장할지 묻는 카드가 따로 옵니다"
                .to_owned(),
            false,
        ));
    }
    Card {
        conversation,
        headline,
        title: "로그인 확인".to_owned(),
        fields,
        body: "화면 넘겨받기가 끝났는데 로그인됐는지 데몬이 가리지 못했습니다(이 계정의 \"로그인됨\" 쿠키가 보이지 않거나 아직 정해지지 않았습니다). 로그인하셨으면 [로그인됐어요]를, 아니면 [아니요]를 누르세요. [아니요]를 누르면 이 계정은 \"사람 필요\"로 남아 다시 로그인해야 합니다.".to_owned(),
        footer: Some(footer),
        tone,
        buttons,
    }
}

/// 로그인 확인(결정 0080 C4).
pub struct LoginConfirmKind {
    pub exec: Option<Arc<dyn SiteLoginExec>>,
}

impl ApprovalKind for LoginConfirmKind {
    fn kind(&self) -> &'static str {
        KIND_LOGIN_CONFIRM
    }
    fn label(&self) -> &'static str {
        "로그인 확인"
    }
    fn not_done(&self) -> &'static str {
        "로그인됨으로 적지 않았습니다"
    }
    fn card(
        &self,
        approval: &Approval,
        conversation: ConversationId,
        tz: chrono_tz::Tz,
        state: CardState<'_>,
    ) -> Card {
        confirm_card(approval, conversation, tz, state)
    }
    fn execute<'a>(
        &'a self,
        approval: &'a Approval,
        _ctx: &'a KindCtx,
        _input: Option<&'a lucia_core::SecretText>,
    ) -> BoxFut<'a, Executed> {
        Box::pin(async move {
            let result = match &self.exec {
                Some(exec) => exec.confirm_handover_login(&approval.payload),
                None => Err("브라우저가 꺼져 있다".to_owned()),
            };
            Executed::simple(result, "login_ok", "login_failed")
        })
    }
    fn closed(&self, approval: &Approval, _why: &str, _ctx: &KindCtx) {
        // 만료는 답이 아니다: 그대로 둔다.
        if approval.status == ApprovalStatus::Denied
            && let Some(exec) = &self.exec
        {
            exec.handover_login_denied(approval.payload["account"].as_str().unwrap_or_default());
        }
    }
    fn interrupted(&self) -> (&'static str, &'static str, &'static str) {
        (
            "login_failed",
            "로그인 확인 도중 데몬이 멈춤",
            "⚠️ 처리 도중 데몬이 멈췄습니다. 로그인하셨다면 관리 페이지 \"로그인\"에서 [로그인됨으로 표시]를 눌러 주세요.",
        )
    }
    fn resume_wanted(&self, _approval: &Approval) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use lucia_store::Store;

    use super::*;

    #[derive(Default)]
    struct FakeConfirm {
        confirmed: Mutex<Vec<String>>,
        denied: Mutex<Vec<String>>,
    }

    impl SiteLoginExec for FakeConfirm {
        fn login_saved<'a>(
            &'a self,
            _site: &'a str,
        ) -> BoxFut<'a, Result<crate::browser::logins::SavedLogin, String>> {
            Box::pin(async { Err("쓰지 않는다".to_owned()) })
        }
        fn submit_code<'a>(
            &'a self,
            _site: &'a str,
            _code: &'a str,
        ) -> BoxFut<'a, Result<String, String>> {
            Box::pin(async { Err("쓰지 않는다".to_owned()) })
        }
        fn submit_input(
            self: Arc<Self>,
            _token: &str,
            _username: String,
            _password: String,
            _save: bool,
        ) -> Result<String, String> {
            Err("쓰지 않는다".to_owned())
        }
        fn cancel_input(&self, _token: &str) {}
        fn confirm_handover_login(&self, payload: &serde_json::Value) -> Result<String, String> {
            self.confirmed
                .lock()
                .unwrap()
                .push(payload["account"].as_str().unwrap_or_default().to_owned());
            Ok("학교에 로그인된 것으로 적었습니다.".to_owned())
        }
        fn handover_login_denied(&self, account: &str) {
            self.denied.lock().unwrap().push(account.to_owned());
        }
    }

    fn approval(status: ApprovalStatus, recipe: serde_json::Value) -> Approval {
        Approval {
            id: "c0ffee00c0ffee00".into(),
            kind: KIND_LOGIN_CONFIRM.into(),
            payload: serde_json::json!({
                "account": "sso.school.ac.kr",
                "site_name": "학교",
                "origin": "https://sso.school.ac.kr",
                "why": "opened",
                "recipe": recipe,
            }),
            summary: "로그인 확인 → 학교".into(),
            status,
            requested_at: Utc::now(),
            expires_at: Utc::now() + chrono::Duration::hours(12),
            decided_at: None,
            run_id: None,
            conversation: None,
            card_ref: None,
            result: None,
            auto: false,
        }
    }

    fn ctx() -> KindCtx {
        KindCtx {
            store: Arc::new(Mutex::new(Store::open_in_memory().unwrap())),
            tz: chrono_tz::Asia::Seoul,
        }
    }

    /// 두 단추의 글, 승인은 로그인됨으로, 거절만 "사람 필요"로(만료는 그대로).
    #[tokio::test]
    async fn the_two_answers_confirm_or_leave_it_needing_a_human() {
        let exec = Arc::new(FakeConfirm::default());
        let kind = LoginConfirmKind {
            exec: Some(exec.clone()),
        };
        let open = approval(ApprovalStatus::Pending, serde_json::Value::Null);
        let card = kind.card(
            &open,
            ConversationId("dm".into()),
            chrono_tz::Asia::Seoul,
            CardState::Open,
        );
        assert!(
            card.headline.contains("로그인되셨나요"),
            "{}",
            card.headline
        );
        let labels: Vec<&str> = card.buttons.iter().map(|b| b.label.as_str()).collect();
        assert_eq!(labels, ["로그인됐어요", "아니요"]);
        assert!(
            !card
                .fields
                .iter()
                .any(|f| f.name == "넘겨받기에서 남긴 순서")
        );

        let done = kind.execute(&open, &ctx(), None).await;
        assert!(done.ok, "{}", done.status);
        assert_eq!(*exec.confirmed.lock().unwrap(), ["sso.school.ac.kr"]);

        kind.closed(
            &approval(ApprovalStatus::Expired, serde_json::Value::Null),
            "만료",
            &ctx(),
        );
        assert!(exec.denied.lock().unwrap().is_empty(), "만료는 답이 아니다");
        kind.closed(
            &approval(ApprovalStatus::Denied, serde_json::Value::Null),
            "거절",
            &ctx(),
        );
        assert_eq!(*exec.denied.lock().unwrap(), ["sso.school.ac.kr"]);

        // 남긴 순서가 실려 있으면 그 단계와 "그다음"이 보인다.
        let with = approval(
            ApprovalStatus::Pending,
            serde_json::json!({"lines": ["① https://sso.school.ac.kr/login 을(를) 연다"], "steps": [], "hash": "h"}),
        );
        let card = kind.card(
            &with,
            ConversationId("dm".into()),
            chrono_tz::Asia::Seoul,
            CardState::Open,
        );
        assert!(
            card.fields
                .iter()
                .any(|f| f.name == "넘겨받기에서 남긴 순서")
        );
        assert!(card.fields.iter().any(|f| f.name == "그다음"));
    }
}
