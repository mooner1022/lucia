//! 꿈의 "내일 준비" 단계와 꿈 끝의 압축(결정 0079 B4).
//!
//! - 내일 준비: ① 밤의 로그인 점검(모델 없음, 시간대 검사 없이 하루 한 번) ② 유휴 시간 준비(모델, 지금의 몸통 그대로:
//!   `RunProfile::Background`, 목적 `idle_prep`, 자율 멈춤·자율 예산·전체 비용 상한 검사, `think.idle_prep` 스위치,
//!   `think.prep_date` 도장). 준비의 비용은 꿈의 밤 예산이 아니라 지금처럼 자율 예산에 센다. 그날의 아침 브리핑이 이미
//!   나갔으면 준비는 하지 않는다(준비한 것은 브리핑이 쓴다).
//! - 꿈 끝의 압축: 모델 단계가 끝난 뒤 사용자가 깨어 있지 않으면 상주 대화 세션을 한 번 정리한다(유휴 시간 조건은 보지
//!   않는다). 크기 하한은 `idle_compact_min_tokens`.

use chrono::{DateTime, Duration, Utc};
use lucia_store::{EpisodeKind, SessionRole};

use crate::dream::{self, Night, Stage};
use crate::engine::{CompactOutcome, CompactReason};
use crate::thinking::{Params, keys};

use super::super::{AgentRunner, ChannelAdapter, Engine};

/// 준비를 건너뛸 까닭(모델을 부르기 전). 없으면 `None`.
pub(crate) fn prep_skip(
    store: &lucia_store::Store,
    tz: chrono_tz::Tz,
    now: DateTime<Utc>,
) -> Option<&'static str> {
    if !Params::load(store).idle_prep {
        return Some("꺼져 있음");
    }
    let today = now.with_timezone(&tz).format("%Y-%m-%d").to_string();
    let recent = store
        .setting(keys::PREP_AT)
        .ok()
        .flatten()
        .and_then(|t| DateTime::parse_from_rfc3339(&t).ok())
        .is_some_and(|t| now - t.with_timezone(&Utc) < Duration::hours(12));
    if recent || store.setting(keys::PREP_DATE).ok().flatten().as_deref() == Some(&today) {
        return Some("오늘 이미 함");
    }
    let briefed = store
        .last_episode_at(EpisodeKind::Briefing)
        .ok()
        .flatten()
        .is_some_and(|t| t.with_timezone(&tz).format("%Y-%m-%d").to_string() == today);
    if briefed {
        return Some("오늘 아침 브리핑이 이미 나감");
    }
    None
}

impl<R: AgentRunner, C: ChannelAdapter> Engine<R, C> {
    /// 내일 준비 단계: 로그인 점검 → 유휴 시간 준비. 둘의 결과를 한 줄씩 단계 글에 싣는다.
    pub(super) async fn dream_tomorrow_stage(&self, n: &Night) -> Stage {
        if !n.settings.tomorrow {
            return Stage::skipped("꺼져 있어 건너뜀");
        }
        let mut parts: Vec<String> = Vec::new();
        // 1. 로그인 점검(브라우저가 있을 때만). 미뤄져 낮에 이어도 한다(하루 한 번 도장이 지킨다).
        if let Some(text) = self.dream_logins().await {
            parts.push(text.trim_start_matches("밤의 ").to_owned());
        }
        // 2. 유휴 시간 준비.
        let now = self.clock.now();
        let skip = prep_skip(&self.store(), self.cfg.timezone, now);
        let mut failed = false;
        match skip {
            Some(why) => parts.push(format!("내일 준비: 건너뜀({why})")),
            None => match self.idle_prep_run().await {
                Ok(r) if r.ran => {
                    let line: String = r.text.chars().take(160).collect();
                    parts.push(format!("내일 준비: {line} (${:.2})", r.cost_usd));
                }
                Ok(r) => parts.push(format!("내일 준비: {}", r.text)),
                Err(err) => {
                    failed = true;
                    parts.push(format!("내일 준비를 하지 못했다: {err:#}"));
                }
            },
        }
        let text = parts.join(" · ");
        if failed {
            Stage::failed(text)
        } else {
            Stage::done(text)
        }
    }

    /// 꿈 끝의 압축 조건(결정 0079 B4): 스위치 둘(꿈의 `compact`, `session.compaction`), 깨어 있지 않음, 전체 비용 상한,
    /// 시작된 상주 세션, 마지막 압축 뒤 실행, 맥락 토큰 하한. 할 것이면 `Ok(())`, 아니면 마무리 글에 실을 까닭.
    async fn dream_compact_due(&self, n: &Night) -> Result<(), String> {
        if !n.settings.compact {
            return Err("꺼져 있음".into());
        }
        let Some(policy) = self.cfg.compaction else {
            return Err("세션 정리가 꺼져 있음".into());
        };
        if dream::awake(&self.store(), self.clock.now()) {
            return Err("사용자가 깨어 있음".into());
        }
        let session = self
            .store()
            .active_session(SessionRole::Resident)
            .ok()
            .flatten()
            .filter(|s| s.started);
        let Some(session) = session else {
            return Err("상주 세션 없음".into());
        };
        if session.runs_since_compact == 0 {
            return Err("지난 정리 뒤 대화 없음".into());
        }
        if session.last_context_tokens < policy.idle_min_tokens {
            return Err(format!("맥락 {}토큰으로 작음", session.last_context_tokens));
        }
        if let Some(why) = self.budget_blocked().await {
            return Err(format!("비용 상한: {why}"));
        }
        Ok(())
    }

    /// 꿈 끝의 압축을 (조건이 맞으면) 한 번 하고 결과를 마무리 글에 싣는다.
    pub(super) async fn dream_compact(&self, n: &mut Night) {
        let text = match self.dream_compact_due(n).await {
            Err(why) => format!("압축 안 함({why})"),
            Ok(()) => match self.compact_resident(CompactReason::Dream).await {
                Ok(CompactOutcome::Compacted { pre, post }) => {
                    format!("상주 세션 압축 {pre} → {post}토큰")
                }
                Ok(CompactOutcome::NoSession) => "압축 안 함(상주 세션 없음)".to_owned(),
                Ok(CompactOutcome::Failed(why)) => {
                    let why: String = why.chars().take(120).collect();
                    format!("압축 실패(새 세션으로 넘어감): {why}")
                }
                Err(err) => format!("압축 실패: {err:#}"),
            },
        };
        n.note_finish(text);
    }
}
