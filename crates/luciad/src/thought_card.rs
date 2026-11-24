//! 먼저 건 말의 반응 카드(결정 0071): Lucia가 생각 틱으로 먼저 말을 건 뒤 작은 카드를 올린다.
//! [유용해요] / [필요 없어요]. 누른 반응은 그 생각의 라벨이 되어 관리 화면 "생각"의 다시 계산에 쓰인다.
//! 누르지 않아도 되고, 누르지 않으면 조용히 닫힌다(라벨 없음).
//!
//! 반응 = 라벨: [유용해요] → `ok`(괜찮다), [필요 없어요] → `should_not`(안 했어야 했다).

use chrono::{DateTime, Duration, Utc};
use chrono_tz::Tz;
use lucia_core::{Card, CardField, ConversationId};
use lucia_store::{Approval, Store};
use serde_json::json;

use crate::approvals::{ApprovalKind, CardState, Executed, KindCtx, clip_raw, escape_markdown};
use crate::browser::BoxFut;

pub const KIND: &str = "thought_feedback";
/// 카드 수명(시간).
pub const HOURS: i64 = 12;

/// 반응 카드를 저장한다. 올릴 카드 ID를 돌려준다.
pub fn request(
    store: &Store,
    thought: i64,
    text: &str,
    run: Option<&str>,
    now: DateTime<Utc>,
) -> Option<String> {
    let id = uuid::Uuid::new_v4().simple().to_string();
    store
        .create_approval(
            &lucia_store::NewApproval {
                id: id.clone(),
                kind: KIND.into(),
                payload: json!({ "thought": thought, "text": text }),
                summary: format!("먼저 건 말 반응: 생각 {thought}"),
                run_id: run.map(str::to_owned),
                expires_at: now + Duration::hours(HOURS),
            },
            now,
        )
        .ok()?;
    Some(id)
}

fn label(ctx: &KindCtx, approval: &Approval, label: &str) -> Result<String, String> {
    let thought = approval.payload["thought"]
        .as_i64()
        .ok_or("생각 번호가 없다")?;
    let store = ctx.store();
    store
        .label_thought(thought, Some(label), Utc::now())
        .map_err(|e| e.to_string())?;
    let _ = store.add_activity(
        "thinking",
        &format!("먼저 건 말(생각 {thought})에 반응: {label}"),
        None,
        Utc::now(),
    );
    Ok(match label {
        "ok" => "알려 줘서 고마워요. 이런 건 앞으로도 먼저 말할게요.".to_owned(),
        _ => "알겠어요. 이런 건 먼저 말하지 않도록 기준을 다듬을게요.".to_owned(),
    })
}

pub struct ThoughtFeedbackKind;

impl ApprovalKind for ThoughtFeedbackKind {
    fn kind(&self) -> &'static str {
        KIND
    }
    fn label(&self) -> &'static str {
        "먼저 건 말 반응"
    }
    fn not_done(&self) -> &'static str {
        "필요 없었던 것으로 남깁니다"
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
            "💬 **방금 먼저 말을 건 것, 도움이 됐나요?**".to_owned(),
            "유용해요",
            "필요 없어요",
            "그대로 둡니다",
        );
        let text = approval.payload["text"].as_str().unwrap_or("");
        Card {
            conversation,
            headline,
            title: "먼저 건 말 반응".into(),
            fields: vec![CardField {
                name: "그때 한 생각".into(),
                value: escape_markdown(&clip_raw(text, 200)),
                inline: false,
            }],
            body: "누르지 않아도 됩니다. 누르면 Lucia가 언제 먼저 말을 걸지 정하는 기준을 다듬는 데 씁니다(관리 페이지 \"생각\")."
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
        Box::pin(
            async move { Executed::simple(label(ctx, approval, "ok"), "thinking", "thinking") },
        )
    }
    fn closed(&self, approval: &Approval, _why: &str, ctx: &KindCtx) {
        if approval.status == lucia_store::ApprovalStatus::Denied {
            let _ = label(ctx, approval, "should_not");
        }
    }
    fn interrupted(&self) -> (&'static str, &'static str, &'static str) {
        (
            "thinking",
            "처리 도중 데몬이 멈춤",
            "⚠️ 처리 도중 데몬이 멈췄습니다.",
        )
    }
}
