//! 밤의 로그인 점검을 조용한 시간에 건다(결정 0080 C3).
//!
//! 점검 자체는 `browser/session_check.rs`에 있다(모델을 쓰지 않는다). 여기는 때만 맞춘다: 유휴 시간 준비와
//! 같은 자리(작업 큐 안, 조용할 때)에서 부르고, 밤에 하루 한 번인지는 점검 쪽이 가린다. 유휴 시간 준비를
//! 꺼 두어도, 비용 상한에 걸려도 한다(모델 비용이 없다). 자율을 멈췄으면 하지 않는다.
//! 꿈이 내일 준비를 맡으면(결정 0079 B4, `dream::owns_tomorrow`) 이 길은 비키고 꿈의 "내일 준비" 단계가
//! [`DreamLogins`]로 시간대 검사 없이 부른다.

use std::sync::Arc;

use chrono::{DateTime, Utc};

use super::{AgentRunner, ChannelAdapter, Engine};

/// 때가 됐으면 밤의 로그인 점검을 돌리고 한 줄 요약을 준다(돌리지 않았으면 `None`).
pub type NightLogins =
    Arc<dyn Fn(DateTime<Utc>) -> crate::browser::BoxFut<'static, Option<String>> + Send + Sync>;

/// 꿈의 "내일 준비" 단계가 부르는 로그인 점검(결정 0079 B4): 시간대 검사가 없다. 단계 글에 실을 한 줄을 준다
/// (돌리지 않았으면 그 까닭).
pub type DreamLogins =
    Arc<dyn Fn(DateTime<Utc>) -> crate::browser::BoxFut<'static, String> + Send + Sync>;

impl<R: AgentRunner, C: ChannelAdapter> Engine<R, C> {
    pub fn with_night_logins(mut self, check: Option<NightLogins>) -> Self {
        self.night_logins = check;
        self
    }

    pub fn with_dream_logins(mut self, check: Option<DreamLogins>) -> Self {
        self.dream_logins = check;
        self
    }

    /// 꿈의 내일 준비가 부른다. 브라우저가 없으면 `None`(건너뛴다).
    pub async fn dream_logins(&self) -> Option<String> {
        let check = self.dream_logins.as_ref()?;
        Some(check(self.clock.now()).await)
    }

    /// 조용할 때마다 부른다. 돌렸으면 `true`.
    pub async fn night_logins_if_due(&self) -> bool {
        let Some(check) = &self.night_logins else {
            return false;
        };
        match check(self.clock.now()).await {
            Some(summary) => {
                tracing::info!(%summary, "밤의 로그인 점검을 했다");
                true
            }
            None => false,
        }
    }
}
