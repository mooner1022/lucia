//! 묻기 카드의 승인 종류(결정 0078 A3). 승인 = 데몬이 고정한 그 호출을 그대로 한다(모델을 다시 부르지 않는다).

use std::sync::Arc;

use chrono::Utc;
use lucia_core::{Card, CardButton, CardField, ConversationId};
use lucia_store::Approval;

use super::call::{Replay, replayer, stamp};
use super::{KIND_BOUNDS_ASK, TAINTED_NOTE, item_label, widen_offer};
use crate::approvals::{CardState, Executed, KindCtx, escape_markdown};
use crate::bounds::{Item, Level};
use crate::browser::BoxFut;

/// 카드에서 넓힐 때 틀 변경 기록에 남는 이름.
pub const WIDENED_BY: &str = "카드에서 사용자가 넓힘";

/// 묻기 카드. `replay`가 없으면 데몬의 MCP 서버([`super::call::set_replayer`])로 다시 한다.
#[derive(Default)]
pub struct BoundsAskKind {
    pub replay: Option<Arc<dyn Replay>>,
}

fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_owned();
    }
    let mut out: String = s.chars().take(max).collect();
    out.push('…');
    out
}

impl BoundsAskKind {
    async fn run(&self, approval: &Approval, ctx: &KindCtx, widen: bool) -> Executed {
        let fail = |why: String| Executed::simple(Err(why), "ask_approved", "ask_failed");
        let p = &approval.payload;
        let (Some(tool), Some(run), Some(item)) = (
            p["tool"].as_str(),
            p["run"].as_str(),
            p["item"].as_str().and_then(Item::parse),
        ) else {
            return fail("카드의 내용이 이상해 하지 않았습니다.".into());
        };
        let args = &p["args"];
        let grants = &p["grants"];
        // 그 사이 대상이 바뀌었으면 하지 않는다(사용자가 본 것과 다른 일을 하지 않게).
        let now_stamp = stamp(&ctx.store(), tool, args);
        if now_stamp.as_deref() != p["stamp"].as_str() {
            return Executed {
                ok: false,
                activity: "ask_stale",
                record: "그 사이 대상이 바뀌어 하지 않았다".into(),
                status: "⚠️ 그 사이 대상이 바뀌어 하지 않았습니다. 필요하면 Lucia가 다시 청합니다."
                    .into(),
                tone: lucia_core::CardTone::Warning,
            };
        }
        let Some(replay) = self.replay.clone().or_else(replayer) else {
            return fail("이 데몬에서는 승인한 호출을 다시 할 길이 없어 하지 않았습니다.".into());
        };
        // 실행 맥락(목표·루틴·후속 조치)이 지워졌으면 카드에 고정한 것으로 되살린다(장부의 계기, 목표 범위).
        if crate::runctx::get(run).is_none() {
            let c = &p["ctx"];
            let s = |k: &str| c[k].as_str().map(str::to_owned);
            crate::runctx::register(
                run,
                crate::runctx::RunCtx {
                    followup: s("followup"),
                    routine: s("routine"),
                    goal: s("goal"),
                    goal_review: c["goal_review"].as_bool().unwrap_or(false),
                    ..Default::default()
                },
            );
        }
        // 외부 글을 읽은 실행이었으면 다시 할 때도 그 표시를 지킨다(데몬이 다시 떴으면 메모리의 표시가 없다).
        if p["tainted"].as_bool() == Some(true) {
            crate::situation::mark_tainted(run);
        }
        let done = match replay.replay(tool, args, run, grants, item).await {
            Err(why) => return fail(format!("하지 못했습니다: {why}")),
            Ok(r) if r.wrote.is_none() => {
                return fail(format!(
                    "하지 못했습니다(그 사이 바뀌었을 수 있습니다): {}",
                    clip(r.text.trim(), 300)
                ));
            }
            Ok(_) => format!("승인하신 일을 했습니다: {}", approval.summary),
        };
        if !widen {
            return Executed::simple(Ok(done), "ask_approved", "ask_failed");
        }
        // 구역 만들기 카드에는 넓히기가 없고, 구역 안의 실행이 올린 카드는 그 구역의 덮어쓰기에만 적는다(결정 0078 A4).
        if let Some(note) = crate::bounds::zones::widen_from_card(&ctx.store(), p, item) {
            return Executed::simple(Ok(format!("{done}{note}")), "ask_approved", "ask_failed");
        }
        // [앞으로 이런 건 알아서]: 누른 때의 틀로 다시 보고 넓힌다(보인 그대로만: 그 항목, 묻기 → 하고 알림).
        let store = ctx.store();
        let mut bounds = crate::bounds::load(&store);
        let strict = crate::security::strict(&store);
        let tainted = p["tainted"].as_bool().unwrap_or(false);
        let note = match widen_offer(&bounds, strict, item, tainted) {
            Some(_) => match bounds
                .set(item, Level::Notify)
                .and_then(|()| crate::bounds::save(&store, &bounds, WIDENED_BY, Utc::now()))
            {
                Ok(_) => format!(
                    " 앞으로 ‘{}’은(는) 묻지 않고 하고, 한 뒤에 알립니다(관리 화면 ‘자율’에서 되돌릴 수 있습니다).",
                    item_label(item.id())
                ),
                Err(why) => format!(" 틀은 넓히지 못했습니다({why}). 이번만 했습니다."),
            },
            None => {
                " 지금 틀에서는 넓힐 수 없어(엄격 모드이거나 이미 바뀌었습니다) 이번만 했습니다."
                    .to_owned()
            }
        };
        Executed::simple(Ok(format!("{done}{note}")), "ask_approved", "ask_failed")
    }
}

impl crate::approvals::ApprovalKind for BoundsAskKind {
    fn kind(&self) -> &'static str {
        KIND_BOUNDS_ASK
    }
    fn label(&self) -> &'static str {
        "묻기 카드"
    }
    fn not_done(&self) -> &'static str {
        "하지 않았습니다"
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
        let what = item_label(&text("item"));
        let (headline, tone, mut buttons, footer) = crate::approvals::open_or_closed(
            approval,
            tz,
            state,
            format!(
                "❔ **{}이(가) 틀 밖의 일을 물어봅니다** {}",
                e(&text("run_kind")),
                e(&approval.summary)
            ),
            "이번만",
            "안 됨",
            "하지 않고 닫습니다",
        );
        let widen = p["widen"].as_str().filter(|s| !s.is_empty());
        if !buttons.is_empty() && widen.is_some() {
            buttons.insert(
                1,
                CardButton {
                    action: crate::approvals::action_always(&approval.id),
                    label: "앞으로 이런 건 알아서".into(),
                    primary: false,
                    prompt: None,
                    form: None,
                },
            );
        }
        let mut fields = vec![
            CardField {
                name: "할 일".into(),
                value: e(&approval.summary),
                inline: false,
            },
            CardField {
                name: "항목".into(),
                value: e(&what),
                inline: true,
            },
        ];
        let cause = text("cause");
        if !cause.is_empty() {
            fields.push(CardField {
                name: "계기".into(),
                value: e(&cause),
                inline: true,
            });
        }
        let mut body = String::new();
        if p["tainted"].as_bool() == Some(true) {
            body.push_str(&format!("⚠️ {TAINTED_NOTE}\n"));
        }
        body.push_str(
            "틀에서 이 일은 묻기라 하지 않고 물어봅니다. 하던 나머지 일은 계속했습니다.\n",
        );
        body.push_str("• 이번만: 카드에 보인 그 일만 데몬이 그대로 합니다.\n");
        if let Some(note) = widen {
            body.push_str(&format!(
                "• 앞으로 이런 건 알아서: 이번 일을 하고, {}\n",
                e(note)
            ));
        }
        body.push_str("• 안 됨: 하지 않습니다. 같은 것은 30일 동안 다시 묻지 않습니다.");
        Card {
            conversation,
            headline,
            title: "묻기 카드".into(),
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
        Box::pin(self.run(approval, ctx, false))
    }
    fn execute_always<'a>(
        &'a self,
        approval: &'a Approval,
        ctx: &'a KindCtx,
    ) -> BoxFut<'a, Executed> {
        Box::pin(self.run(approval, ctx, true))
    }
    fn interrupted(&self) -> (&'static str, &'static str, &'static str) {
        (
            "ask_failed",
            "승인한 일을 하는 도중 데몬이 멈췄다",
            "⚠️ 하는 도중 멈췄습니다. 관리 페이지에서 확인해 주세요.",
        )
    }
}
