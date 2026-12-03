//! "하고 알림" 카드(결정 0078 A2): 사람 없는 실행이 틀에서 ‘하고 알림’으로 둔 일을 묻지 않고 한 뒤 올리는 작은 카드.
//! [되돌리기] / [그대로 두기]. 누르지 않아도 되고, 누르지 않으면 조용히 닫힌다(한 일은 그대로 남는다).
//!
//! 장부를 적는 자리([`crate::bounds::record`])에는 Parts도 카드 통로도 없다. 그래서 여기서는 저장소에 승인 줄만 만들고
//! (`defer_quiet`), 올리는 것은 승인 데스크가 미뤄 둔 카드를 올리는 길(1분마다, 방해 금지 시간에는 끝난 뒤)이 한다.

use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use lucia_core::{Card, CardField, ConversationId};
use lucia_store::{Approval, ApprovalStatus, Store};
use serde_json::json;

use crate::approvals::{ApprovalKind, CardState, Executed, KindCtx, clip_raw, escape_markdown};
use crate::browser::BoxFut;

pub const KIND: &str = "autonomy_done";
/// 한 실행이 열어 둘 수 있는 카드 수. 넘으면 장부에만 남긴다(관리 화면에서 되돌린다).
pub const PER_RUN: usize = 3;

/// 알림 카드를 저장한다(올리는 것은 데스크가 한다). 만든 카드 ID. 같은 실행의 열린 카드가 [`PER_RUN`]장이면 만들지 않는다.
pub fn request(
    store: &Store,
    tz: Tz,
    action: i64,
    summary: &str,
    cause: &str,
    run: Option<&str>,
    now: DateTime<Utc>,
) -> Option<String> {
    let open = store
        .recent_approvals(200)
        .unwrap_or_default()
        .into_iter()
        .filter(|a| {
            a.kind == KIND && a.status == ApprovalStatus::Pending && a.run_id.as_deref() == run
        })
        .count();
    if open >= PER_RUN {
        return None;
    }
    let id = uuid::Uuid::new_v4().simple().to_string();
    store
        .create_approval(
            &lucia_store::NewApproval {
                id: id.clone(),
                kind: KIND.into(),
                payload: json!({
                    "action": action,
                    "summary": summary,
                    "cause": cause,
                    "defer_quiet": true,
                }),
                summary: format!("묻지 않고 한 일: 장부 #{action}"),
                run_id: run.map(str::to_owned),
                expires_at: crate::delegation::unattended_card(store, tz, now),
            },
            now,
        )
        .ok()?;
    Some(id)
}

/// 알림 카드. 되돌리기에 쓸 손잡이(캘린더, 책상 메모)는 데몬이 붙인다.
#[derive(Default)]
pub struct AutonomyDoneKind {
    pub handles: crate::undo::Handles,
}

impl ApprovalKind for AutonomyDoneKind {
    fn kind(&self) -> &'static str {
        KIND
    }
    fn label(&self) -> &'static str {
        "묻지 않고 한 일"
    }
    fn not_done(&self) -> &'static str {
        "해 둔 일은 그대로 둡니다"
    }
    fn card(
        &self,
        approval: &Approval,
        conversation: ConversationId,
        tz: Tz,
        state: CardState<'_>,
    ) -> Card {
        let (headline, tone, buttons, footer) = crate::approvals::open_or_closed(
            approval,
            tz,
            state,
            "✅ **묻지 않고 해 둔 일이 있어요**".to_owned(),
            "되돌리기",
            "그대로 두기",
            "그대로 둡니다",
        );
        let text = |key: &str| {
            escape_markdown(&clip_raw(approval.payload[key].as_str().unwrap_or(""), 300))
        };
        let mut fields = vec![CardField {
            name: "한 일".into(),
            value: text("summary"),
            inline: false,
        }];
        let cause = text("cause");
        if !cause.is_empty() {
            fields.push(CardField {
                name: "계기".into(),
                value: cause,
                inline: false,
            });
        }
        Card {
            conversation,
            headline,
            title: "해 둔 일".into(),
            fields,
            body: "틀에서 ‘하고 알림’으로 둔 일입니다. 되돌리면 직전 상태로 돌립니다. 그대로 두려면 누르지 않아도 됩니다(관리 페이지 \"자율\"의 장부에서도 되돌릴 수 있습니다)."
                .into(),
            footer: Some(footer),
            tone,
            buttons,
        }
    }
    fn execute<'a>(
        &'a self,
        approval: &'a Approval,
        ctx: &'a KindCtx,
        _input: Option<&'a lucia_core::SecretText>,
    ) -> BoxFut<'a, Executed> {
        Box::pin(async move {
            let result = match approval.payload["action"].as_i64() {
                Some(action) => {
                    crate::undo::undo(&ctx.store, ctx.tz, &self.handles, action, "카드").await
                }
                None => Err("장부 줄 번호가 없다".to_owned()),
            };
            // 되돌린 일 자체는 undo가 활동 기록("autonomy_undo")에 남긴다. 여기는 카드의 결과.
            Executed::simple(result, KIND, KIND)
        })
    }
    fn interrupted(&self) -> (&'static str, &'static str, &'static str) {
        (
            KIND,
            "되돌리는 도중 데몬이 멈춤",
            "⚠️ 되돌리는 도중 데몬이 멈췄습니다. 관리 페이지 \"자율\"의 장부에서 확인해 주세요.",
        )
    }
    fn resume_wanted(&self, _approval: &Approval) -> bool {
        false
    }
}
