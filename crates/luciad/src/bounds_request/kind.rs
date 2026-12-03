//! 한 번에 묻기의 승인 종류(결정 0078 A3 2절). 승인 = 카드에 보인 것을 그 작업에만 허용한다(`task_grants`), 거절 =
//! 묶음의 항목마다 거절 기억에 적는다([`super::note_refusals`], 데스크가 [`crate::asks::note_refusal`]로 부른다),
//! 만료 = 하지 않는다.

use lucia_core::{Card, CardField, ConversationId};
use lucia_store::Approval;

use super::{KIND, Wanted, numbered};
use crate::approvals::{CardState, Executed, KindCtx, escape_markdown};
use crate::bounds::{Item, Level};
use crate::browser::BoxFut;

/// 한 번에 묻기 카드.
pub struct BoundsRequestKind;

fn needs(approval: &Approval) -> Vec<Wanted> {
    approval.payload["needs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Wanted::from_json)
        .collect()
}

impl BoundsRequestKind {
    fn run(&self, approval: &Approval, ctx: &KindCtx) -> Executed {
        let fail = |why: String| Executed::simple(Err(why), "task_grant", "task_grant_failed");
        let p = &approval.payload;
        let Some(task_id) = p["task"].as_str() else {
            return fail("카드의 내용이 이상해 허용하지 않았습니다.".into());
        };
        let store = ctx.store();
        let task = store.task(task_id).ok().flatten();
        let Some(task) = task.filter(|t| !t.status.is_final()) else {
            return fail("작업이 이미 끝나 허용하지 않았습니다.".into());
        };
        let wanted = needs(approval);
        if wanted.is_empty() {
            return fail("카드에 허용할 것이 없어 하지 않았습니다.".into());
        }
        // 누른 때의 틀로 다시 본다: 그 사이 막음이 된 것은 허용하지 않는다(보인 것 밖으로는 넓히지 않는다).
        let now = chrono::Utc::now();
        let mut given = Vec::new();
        let mut skipped = Vec::new();
        for w in &wanted {
            let blocked = match w {
                Wanted::Site(_) => {
                    crate::bounds::level(&store, Item::BrowseOther) == Some(Level::Block)
                }
                Wanted::Item(i) => crate::bounds::level(&store, *i) == Some(Level::Block),
            };
            if blocked {
                skipped.push(w.label());
                continue;
            }
            let (kind, key) = w.kind_key();
            match store.add_task_grant(&task.id, kind, &key, Some(&approval.id), now) {
                Ok(_) => given.push(w.label()),
                Err(e) => return fail(format!("허용을 적지 못했습니다: {e}")),
            }
        }
        if given.is_empty() {
            return fail("그 사이 틀에서 막음이 되어 아무것도 허용하지 않았습니다.".into());
        }
        let mut note = format!("이 작업에만 허용했습니다: {}", numbered(&given));
        if !skipped.is_empty() {
            note.push_str(&format!(
                " (그 사이 틀에서 막음이 되어 뺀 것: {})",
                skipped.join(", ")
            ));
        }
        Executed::simple(Ok(note), "task_grant", "task_grant_failed")
    }
}

impl crate::approvals::ApprovalKind for BoundsRequestKind {
    fn kind(&self) -> &'static str {
        KIND
    }
    fn label(&self) -> &'static str {
        "한 번에 묻기"
    }
    fn not_done(&self) -> &'static str {
        "허용하지 않았습니다"
    }
    fn card(
        &self,
        approval: &Approval,
        conversation: ConversationId,
        tz: chrono_tz::Tz,
        state: CardState<'_>,
    ) -> Card {
        let p = &approval.payload;
        let e = escape_markdown;
        let text = |k: &str| p[k].as_str().unwrap_or("").to_owned();
        let labels: Vec<String> = needs(approval).iter().map(Wanted::label).collect();
        let (headline, tone, buttons, footer) = crate::approvals::open_or_closed(
            approval,
            tz,
            state,
            format!(
                "❔ **{}이(가) 틀 밖의 것을 한 번에 청합니다** {}",
                e(&text("run_kind")),
                e(&text("title"))
            ),
            "이 작업에만 허용",
            "안 됨",
            "허용하지 않고 닫습니다",
        );
        let mut fields = vec![
            CardField {
                name: "작업".into(),
                value: e(&text("title")),
                inline: false,
            },
            CardField {
                name: "필요한 것".into(),
                value: e(&format!(
                    "이 일에는 이것이 필요합니다: {}",
                    numbered(&labels)
                )),
                inline: false,
            },
        ];
        let why = text("why");
        if !why.is_empty() {
            fields.push(CardField {
                name: "까닭".into(),
                value: e(&why),
                inline: false,
            });
        }
        let mut body = String::new();
        if p["tainted"].as_bool() == Some(true) {
            body.push_str(&format!("⚠️ {}\n", crate::asks::TAINTED_NOTE));
        }
        body.push_str(
            "• 이 작업에만 허용: 이 작업의 실행에서만 통합니다. 사이트는 위임한 것처럼 읽고(하위 주소 포함, 로그인·폼 제출은 아닙니다), 틀 항목은 묻지 않고 하고 나서 알립니다(장부에 남고 되돌릴 수 있습니다). 작업이 끝나면 쓰이지 않습니다.\n",
        );
        body.push_str("• 안 됨: 허용하지 않습니다. 같은 것은 30일 동안 다시 묻지 않습니다.");
        let dropped: Vec<String> = p["dropped"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|d| d["label"].as_str().map(str::to_owned))
            .collect();
        if !dropped.is_empty() {
            body.push_str(&format!(
                "\n• 묶음에 넣지 않은 것(필요하면 그때 따로 묻습니다): {}",
                e(&dropped.join(", "))
            ));
        }
        Card {
            conversation,
            headline,
            title: "한 번에 묻기".into(),
            fields,
            body,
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
        Box::pin(async move { self.run(approval, ctx) })
    }
    fn interrupted(&self) -> (&'static str, &'static str, &'static str) {
        (
            "task_grant_failed",
            "작업에만 허용을 적는 도중 데몬이 멈췄다",
            "⚠️ 허용을 적는 도중 멈췄습니다. 관리 페이지에서 확인해 주세요.",
        )
    }
    fn resume_wanted(&self, _approval: &Approval) -> bool {
        false
    }
}
