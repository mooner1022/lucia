//! 관리 화면 "자율"의 "묻기"에서 답하는 길(결정 0078 A3). 카드 단추와 같은 처리를 하되, 누른 사람과 카드 참조 검사는
//! 관리 화면의 로그인이 대신한다(예산을 넘어 미룬 것은 카드가 아직 없다).

use chrono::Utc;
use lucia_channel::ChannelAdapter;
use lucia_core::CardTone;
use lucia_store::Decided;

use super::ApprovalDesk;
use crate::asks::{Decider, Verb};
use crate::browser::BoxFut;

impl<C: ChannelAdapter> Decider for ApprovalDesk<C> {
    fn decide<'a>(&'a self, id: &'a str, verb: Verb) -> BoxFut<'a, Result<String, String>> {
        Box::pin(async move {
            let approve = verb != Verb::Deny;
            if approve && let Ok(Some(a)) = self.store().approval(id) {
                let kind = self.kind_of(&a);
                if kind.needs_input() || kind.needs_form() {
                    return Err("값을 받아야 하는 요청이라 카드에서 답해 주세요".to_owned());
                }
            }
            let now = Utc::now();
            let decided = self.store().decide_approval(id, approve, now);
            let approval = match decided {
                Ok(Decided::Changed(a)) => *a,
                Ok(Decided::AlreadyFinal(_)) => {
                    return Err("이미 정해졌거나 만료된 요청이다".to_owned());
                }
                Ok(Decided::NotFound) => return Err("없는 요청이다".to_owned()),
                Err(err) => return Err(err.to_string()),
            };
            let kind = self.kind_of(&approval);
            if !approve {
                self.record(&approval, "approval_denied", "거절함(관리 화면)", now);
                crate::asks::note_refusal(&self.store(), &approval, now);
                kind.closed(&approval, "사용자가 거절했다", &self.ctx);
                let status = format!("🚫 거절했습니다. {}.", kind.not_done());
                self.close(&approval, &status, CardTone::Neutral).await;
                return Ok(status);
            }
            let done = if verb == Verb::Always {
                kind.execute_always(&approval, &self.ctx).await
            } else {
                kind.execute(&approval, &self.ctx, None).await
            };
            let now = Utc::now();
            let mask = crate::mask::global();
            let (record, status) = (mask.mask(&done.record), mask.mask(&done.status));
            let _ = self
                .store()
                .finish_approval(&approval.id, done.ok, &record, now);
            self.record(&approval, done.activity, &record, now);
            if !approval.payload["resume"].is_null() && kind.resume_wanted(&approval) {
                let done_text = format!("{} → {}", approval.summary, record);
                let _ = crate::delegation::resume_after(
                    &self.store(),
                    &approval.payload,
                    &done_text,
                    self.tz,
                    now,
                );
            }
            self.close(&approval, &status, done.tone).await;
            Ok(status)
        })
    }
}
