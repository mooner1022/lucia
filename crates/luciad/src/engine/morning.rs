//! 아침의 묶음 카드(결정 0079 B3-나)를 올리는 쪽: 아침 브리핑 뒤와, 브리핑이 없는 날의 08:00 뒤 첫 유휴. 무엇을 올릴지와
//! 카드는 [`crate::morning`]이 정한다.

use super::{AgentRunner, ChannelAdapter, Engine};

impl<R: AgentRunner, C: ChannelAdapter> Engine<R, C> {
    /// 지금 올릴 묶음이 있으면 올린다(브리핑 뒤). 올린 카드 ID.
    pub fn dream_bundle_now(&self) -> Option<String> {
        // 올릴 곳이 없으면 만들지 않는다(만들어 두면 카드 없이 닫힌다).
        if self.approvals.is_none() || self.notify_target().is_none() || !self.channel.ready() {
            return None;
        }
        let now = self.clock.now();
        let tz = self.cfg.timezone;
        let id = {
            let store = self.store();
            match crate::morning::due(&store, tz, now) {
                Ok(list) => crate::morning::request(&store, tz, &list, now)?,
                Err(why) => {
                    tracing::debug!(why, "밤사이 묶음 카드를 올리지 않음");
                    return None;
                }
            }
        };
        if let Some(posts) = &self.approvals {
            let _ = posts.send(id.clone());
        }
        Some(id)
    }

    /// 워커의 유휴 확인: 브리핑이 꺼져 있거나 없는 날은 08:00 뒤 첫 유휴 때(오늘 아직 돌 브리핑 일정이 있으면 기다린다).
    pub fn dream_bundle_if_due(&self) -> Option<String> {
        let now = self.clock.now();
        if !crate::morning::fallback_due(&self.store(), self.cfg.timezone, now) {
            return None;
        }
        self.dream_bundle_now()
    }
}
