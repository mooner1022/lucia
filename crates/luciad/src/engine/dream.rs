//! 꿈(결정 0079)의 실행 쪽: 코드 단계(`crate::dream`) 사이에 모델 단계(되새김·통합)를 끼워 한 밤을 돌고, 미룬 모델
//! 단계를 조용해지면 잇는다.
//!
//! - 04:30(루틴)과 "지금 꾸기"(`manual`)는 작업 큐 안에서 돈다: 모델 단계가 도는 몇 분 동안 대화가 기다린다(지금의 하루
//!   정리와 같다). 그래서 04:30에 사용자가 깨어 있으면(마지막 말에서 45분 안) 모델 단계를 미루고(`dreams.pending`),
//!   워커의 5분 유휴 확인이 [`Engine::dream_resume_if_due`]로 조용해질 때 잇는다. 그날 18시까지 틈이 없으면 건너뛴다.
//! - 밤 예산(`night_usd`): 그 밤의 실행들(`dreams.runs`)의 원장 합. 실행 도중에 끊는 상한은 걸지 않고(한 일이 버려진다)
//!   단계 앞에서 남은 것만 본다. 꿈의 비용은 자율 예산에 세지 않는다.
//! - 꿈은 한 번에 하나(`dreaming`): "지금 꾸기"와 04:30, 미룬 단계 잇기가 겹치지 않게.

use std::sync::atomic::{AtomicBool, Ordering};

use uuid::Uuid;

use crate::agent::{RunProfile, SessionStart};
use crate::consolidate;
use crate::dream::{self, Night, Stage, stage};

use super::wrapup::Reflected;

mod tomorrow;
use super::{AgentRunner, ChannelAdapter, Engine};

/// 도는 꿈의 표지. 놓으면(끝나거나 패닉) 다음 꿈이 돌 수 있다.
struct Dreaming<'a>(&'a AtomicBool);

impl Drop for Dreaming<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl<R: AgentRunner, C: ChannelAdapter> Engine<R, C> {
    fn begin_dreaming(&self) -> Option<Dreaming<'_>> {
        self.dreaming
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| Dreaming(&self.dreaming))
    }

    /// 꿈을 한 번 꾼다(04:30 루틴, `manual`이면 관리 화면·개발 CLI의 "지금 꾸기"). `manual`은 꺼져 있어도, 이미 꾼
    /// 밤이어도, 사용자가 깨어 있어도 모든 단계를 한다(밤 예산은 본다).
    pub async fn dream(&self, manual: bool) -> dream::Outcome {
        let now = self.clock.now();
        let night = dream::night_of(now, self.cfg.timezone);
        let Some(_dreaming) = self.begin_dreaming() else {
            return dream::Outcome {
                night,
                skipped: Some("꿈이 이미 도는 중".into()),
                ok: true,
                text: "건너뜀: 꿈이 이미 도는 중".into(),
                removed: Vec::new(),
                review: 0,
                pending: false,
                cost_usd: 0.0,
            };
        };
        let opened = dream::open(&self.store(), self.cfg.timezone, now, manual);
        let mut n = match opened {
            Ok(n) => n,
            Err(out) => return out,
        };
        if let Some(text) = n.alert.take() {
            self.alert(text).await;
        }
        // 스킬 돌보기(결정 0079 B3-나)는 스킬 나이 먹이기(청소의 나머지) 앞에.
        dream::care_skills(&self.store(), &mut n, now);
        self.dream_cleanup_rest(&mut n);
        {
            let store = self.store();
            dream::review(&store, &mut n, now);
            // 꿈의 제안(결정 0079 B3-나)의 코드 부분: 모델 단계를 미루는 밤에도 한다.
            dream::suggest(&store, &mut n, now);
            dream::save_progress(&store, &n);
        }
        let awake = !manual && n.wants_model() && dream::awake(&self.store(), now);
        if awake {
            n.defer();
        } else {
            self.dream_model_stages(&mut n).await;
            // 꿈 끝의 압축(결정 0079 B4): 모델 단계가 다 끝난 뒤 한 번.
            self.dream_compact(&mut n).await;
        }
        let pondering = self.pondering.load(Ordering::Acquire);
        let end = self.clock.now();
        dream::close(&self.store(), n, end, pondering)
    }

    /// 워커의 5분 유휴 확인: 미룬 모델 단계가 있으면, 조용해졌을 때(마지막 사용자 말에서 45분) 잇고 일기를 고쳐 쓴다. 그 밤
    /// 날짜의 18시가 지났거나 꿈이 꺼졌으면 하지 않고 닫는다(되새김의 `wrapup.last_at`은 그대로 두어 다음 밤에 모아서
    /// 한다). 한 번 이어 하면 결과와 상관없이 미룸을 푼다(실패하는 단계를 5분마다 되풀이하지 않게). 데몬이 다시 떠도 미룸은
    /// 저장소에 있으므로 이어진다. 한 일이 있으면 그 결과.
    pub async fn dream_resume_if_due(&self) -> Option<dream::Outcome> {
        let pending = match self.store().pending_dreams() {
            Ok(list) if !list.is_empty() => list,
            Ok(_) => return None,
            Err(err) => {
                tracing::warn!(%err, "미룬 꿈을 읽지 못했다");
                return None;
            }
        };
        let _dreaming = self.begin_dreaming()?;
        let tz = self.cfg.timezone;
        let mut last = None;
        for d in pending {
            let now = self.clock.now();
            let deadline = dream::resume_deadline(&d.night, tz);
            let mut n = dream::resume(&self.store(), d, tz);
            if !n.settings.enabled {
                n.give_up("꿈이 꺼져 있어 건너뜀");
            } else if deadline.is_none_or(|t| now >= t) {
                n.give_up(dream::NO_GAP_TEXT);
            } else if dream::awake(&self.store(), now) {
                continue;
            } else {
                self.dream_model_stages(&mut n).await;
                self.dream_compact(&mut n).await;
            }
            n.pending = false;
            let pondering = self.pondering.load(Ordering::Acquire);
            let end = self.clock.now();
            last = Some(dream::close(&self.store(), n, end, pondering));
        }
        last
    }

    /// 청소의 나머지(하루 정리에서 옮김): 스킬 나이 먹이기와 대화 원본 지우기. 둘 다 꿈의 청소 스위치와 상관없이 제
    /// 규칙대로 한다(스킬은 매일 늙고, 원본은 사용자가 보관 기간을 정했을 때만 지운다. 아직 되새기지 않은 대화는 남긴다).
    fn dream_cleanup_rest(&self, n: &mut Night) {
        let now = self.clock.now();
        let (staled, archived) = self.age_skills();
        if staled + archived > 0 {
            n.append(
                stage::CLEANUP,
                &format!("스킬 오래됨 {staled}개·보관 {archived}개"),
                false,
            );
        }
        match self
            .wrapup_since(now)
            .and_then(|since| self.prune_episodes(since, now))
        {
            Ok(deleted) => {
                if deleted > 0 {
                    n.append(
                        stage::CLEANUP,
                        &format!("대화 원본 {deleted}건 지움"),
                        false,
                    );
                    n.add_removed("episodes", deleted);
                }
            }
            Err(err) => n.append(
                stage::CLEANUP,
                &format!("대화 원본을 지우지 못했다: {err:#}"),
                true,
            ),
        }
    }

    /// 모델 단계: 되새김 → 통합. 한 단계가 실패해도 다음 단계를 한다. 단계마다 새 세션.
    async fn dream_model_stages(&self, n: &mut Night) {
        let (reflected, summary) = self.dream_reflect(n).await;
        n.set(stage::REFLECT, reflected);
        dream::save_progress(&self.store(), n);
        let consolidated = self.dream_consolidate_stage(n, summary.as_deref()).await;
        n.set(stage::CONSOLIDATE, consolidated);
        dream::save_progress(&self.store(), n);
        let evaluated = self.dream_evaluate_stage(n).await;
        n.set(stage::EVALUATE, evaluated);
        dream::save_progress(&self.store(), n);
        // 내일 준비(결정 0079 B4): 모델 단계와 같이 미뤄지고 같이 잇는다.
        let tomorrow = self.dream_tomorrow_stage(n).await;
        n.set(stage::TOMORROW, tomorrow);
    }

    /// 되새김: 하루 정리의 몸통 그대로(실행 id `wrapup-`). 꺼져 있거나 남은 밤 예산이 모자라면 건너뛴다. (단계, 보고의
    /// 요약: 통합의 입력).
    async fn dream_reflect(&self, n: &Night) -> (Stage, Option<String>) {
        if !n.settings.reflect {
            return (Stage::skipped("꺼져 있어 건너뜀"), None);
        }
        let left = n.settings.night_usd - dream::night_spent(&self.store(), &n.night);
        if left < dream::REFLECT_MIN_LEFT_USD {
            return (Stage::skipped(over_night_budget(left)), None);
        }
        let now = self.clock.now();
        let since = match self.wrapup_since(now) {
            Ok(t) => t,
            Err(err) => return (Stage::failed(masked(&format!("{err:#}"))), None),
        };
        match self.wrapup_reflect(now, since, Some(&n.night)).await {
            Ok(Reflected::Nothing) => (Stage::skipped("새 대화 없음"), None),
            Ok(Reflected::Skipped(why)) => (Stage::skipped(format!("건너뜀: {why}")), None),
            Ok(Reflected::Done { summary, .. }) => (Stage::done(summary.clone()), Some(summary)),
            Err(err) => (Stage::failed(masked(&format!("{err:#}"))), None),
        }
    }

    /// 통합의 문: 꺼짐, 설정을 읽지 못함, 기준점이 없음, 자율 멈춤, 밤 예산, 비용 상한, 쓰는 기억이 적음이면 모델을 부르지
    /// 않고 그 까닭으로 건너뛴다. 넘으면 [`Self::dream_consolidate`].
    async fn dream_consolidate_stage(&self, n: &Night, reflected: Option<&str>) -> Stage {
        let s = &n.settings;
        if !s.consolidate {
            return Stage::skipped("꺼져 있어 건너뜀");
        }
        if s.broken {
            return Stage::skipped("꿈 설정을 읽지 못해 건너뜀");
        }
        // 밤 통째 되돌리기가 기준점으로 돌아가므로, 기준점 없이 기억을 고치지 않는다.
        if !n.stage_ok(stage::PREPARE) {
            return Stage::skipped("되돌리기 기준점이 없어 건너뜀");
        }
        let (paused, spent, live) = {
            let store = self.store();
            (
                crate::bounds::paused(&store),
                dream::night_spent(&store, &n.night),
                store.memories().map(|m| m.len()).unwrap_or(0),
            )
        };
        if paused {
            return Stage::skipped("자율 멈춤이라 건너뜀");
        }
        let left = s.night_usd - spent;
        if left < dream::CONSOLIDATE_MIN_LEFT_USD {
            return Stage::skipped(over_night_budget(left));
        }
        if let Some(why) = self.budget_blocked().await {
            return Stage::skipped(format!("건너뜀: {why}"));
        }
        if live < dream::CONSOLIDATE_MIN_MEMORIES {
            return Stage::skipped(format!(
                "쓰는 기억이 {}개보다 적어 건너뜀",
                dream::CONSOLIDATE_MIN_MEMORIES
            ));
        }
        self.dream_consolidate(n, reflected).await
    }

    /// 통합: 중복·안 쓰는 것·큰 항목 후보를 뽑고, 없으면 모델을 부르지 않고 "볼 것이 없어 건너뜀". 있으면 새 세션으로
    /// `consolidate-<uuid>` 실행(`RunProfile::Dream`, 모델은 `n.settings.model`이 비면 주 모델)을 돌기 전에 그 id를
    /// 밤의 실행 목록에 더한다(밤의 비용·되돌리기가 읽는다). 실행에는 폭주만 막는 상한을 건다. 연산은 실행 도중에
    /// `memory_consolidate`가 하나씩 검증·적용하므로 실행이 실패해도 낸 연산은 남는다. `reflected`는 되새김 보고의 요약
    /// (없으면 되새김이 아무것도 바꾸지 않았다).
    async fn dream_consolidate(&self, n: &Night, reflected: Option<&str>) -> Stage {
        let now = self.clock.now();
        let tz = self.cfg.timezone;
        let inputs = consolidate::candidate_inputs(&self.store(), now);
        let (entries, usages, usage_since, recall_since, fixed) = match inputs {
            Ok(v) => v,
            Err(err) => return Stage::failed(masked(&format!("후보를 고르지 못했다: {err}"))),
        };
        let seen = consolidate::seen(&self.store(), now);
        let candidates = consolidate::candidates_unseen(
            &entries,
            &usages,
            usage_since,
            recall_since,
            &fixed,
            &seen,
            self.embeddings.as_deref(),
            now,
        )
        .await;
        if candidates.is_empty() {
            return Stage::skipped("볼 것이 없어 건너뜀");
        }
        let prompt = {
            let store = self.store();
            consolidate::prompt(
                &store,
                tz,
                self.cfg.budget,
                &n.night,
                n.settings.max_ops,
                &candidates,
                reflected,
                now,
            )
        };
        let prompt = match prompt {
            Ok(p) => p,
            Err(err) => return Stage::failed(masked(&format!("맥락을 만들지 못했다: {err}"))),
        };
        let run_id = format!("{}{}", consolidate::RUN_PREFIX, Uuid::new_v4().simple());
        let added = self.store().add_dream_run(&n.night, &run_id);
        if let Err(err) = added {
            return Stage::failed(masked(&format!("실행을 밤에 적지 못했다: {err}")));
        }
        let model = match n.settings.model.trim() {
            "" => self.models.chat(),
            m => m.to_owned(),
        };
        let result = self
            .run_plain_on(
                &run_id,
                SessionStart::New(Uuid::new_v4()),
                prompt,
                RunProfile::Dream,
                model,
                consolidate::PURPOSE,
                None,
                Some(consolidate::RUN_USD),
            )
            .await;
        let (_, tally) = consolidate::tally(&self.store(), &n.night, &run_id);
        let head = format!("{} → {tally}", candidates.text());
        match result {
            Err(err) => Stage::failed(masked(&format!("{head} · 실행 실패: {err:#}"))),
            Ok((response, _)) => match &response.error {
                Some(err) => Stage::failed(masked(&format!("{head} · 실행 실패: {err}"))),
                None => {
                    // 끝까지 돈 실행이 본 후보는 30일 동안 다시 보여 주지 않는다(그대로 둔 후보가 밤마다 실행을 일으키지 않게).
                    // 하룻밤 상한에 닿았으면 다 보지 못한 것이므로 적지 않고, 연산이 버려진 항목의 후보도 적지 않는다.
                    let marked = {
                        let store = self.store();
                        let capped = store
                            .dream_ops_taken(&n.night)
                            .is_ok_and(|taken| taken >= n.settings.max_ops);
                        let discarded: std::collections::BTreeSet<String> = store
                            .dream_ops_of_night(&n.night)
                            .unwrap_or_default()
                            .into_iter()
                            .filter(|o| {
                                o.run_id.as_deref() == Some(run_id.as_str())
                                    && o.status == consolidate::status::DISCARDED
                            })
                            .flat_map(|o| o.slugs)
                            .collect();
                        if capped {
                            Ok(())
                        } else {
                            let seen = candidates.without(&discarded);
                            consolidate::mark_seen(&store, &seen, &entries, now)
                        }
                    };
                    if let Err(err) = marked {
                        tracing::warn!("통합: 본 후보를 적지 못했다: {err}");
                    }
                    Stage::done(head)
                }
            },
        }
    }
}

impl<R: AgentRunner, C: ChannelAdapter> Engine<R, C> {
    /// 자기 평가의 문(결정 0079 B3-가): 꺼짐, 설정을 읽지 못함, 자율 멈춤, 밤 예산, 비용 상한이면 모델을 부르지 않고 그
    /// 까닭으로 건너뛴다. 지난 평가 뒤에 볼 것(중 이상의 사건이나 정정)이 없으면 평가한 때만 옮기고 건너뛴다. 넘으면
    /// [`Self::dream_evaluate`].
    async fn dream_evaluate_stage(&self, n: &Night) -> Stage {
        let s = &n.settings;
        if !s.evaluate {
            return Stage::skipped("꺼져 있어 건너뜀");
        }
        if s.broken {
            return Stage::skipped("꿈 설정을 읽지 못해 건너뜀");
        }
        let (paused, spent) = {
            let store = self.store();
            (
                crate::bounds::paused(&store),
                dream::night_spent(&store, &n.night),
            )
        };
        if paused {
            return Stage::skipped("자율 멈춤이라 건너뜀");
        }
        let left = s.night_usd - spent;
        if left < dream::EVALUATE_MIN_LEFT_USD {
            return Stage::skipped(over_night_budget(left));
        }
        if let Some(why) = self.budget_blocked().await {
            return Stage::skipped(format!("건너뜀: {why}"));
        }
        self.dream_evaluate(n, left).await
    }

    /// 평가: 지난 평가 뒤의 성적표를 모으고, 볼 것이 없으면 모델을 부르지 않는다. 있으면 성적표를 이 실행의 것으로 적고
    /// (도구가 근거 번호를 이것으로 푼다) `evaluate-<uuid>` 실행(`RunProfile::DreamEval`, 모델은 `n.settings.model`이 비면
    /// 주 모델)의 id를 밤의 실행 목록에 먼저 더한 뒤 돈다. 실행 상한은 남은 밤 예산과 [`dream::EVALUATE_RUN_USD`] 가운데
    /// 작은 것. 연산은 실행 도중에 `lessons_submit`이 하나씩 검증·적용하므로 실행이 실패해도 낸 연산은 남는다. 평가한 때
    /// (`dream.evaluated_until`)는 끝까지 돈 실행만 옮긴다(실패하면 다음 밤이 같은 사건을 다시 본다).
    async fn dream_evaluate(&self, n: &Night, left: f64) -> Stage {
        let now = self.clock.now();
        let tz = self.cfg.timezone;
        let sc = {
            let store = self.store();
            let since = crate::scorecard::since_of(&store, now);
            crate::scorecard::collect(&store, tz, &n.night, since, now)
        };
        let mark = |store: &lucia_store::Store| {
            if let Err(err) = store.set_setting(dream::EVALUATED_UNTIL_KEY, &now.to_rfc3339(), now)
            {
                tracing::warn!(%err, "평가: 평가한 때를 적지 못했다");
            }
        };
        if sc.is_empty() {
            mark(&self.store());
            return Stage::skipped("볼 것이 없어 건너뜀");
        }
        let run_id = format!("{}{}", crate::lessons::RUN_PREFIX, Uuid::new_v4().simple());
        let prompt = {
            let store = self.store();
            if let Err(err) = crate::lessons::save_snapshot(&store, &run_id, &n.night, &sc, now) {
                return Stage::failed(masked(&format!("성적표를 적지 못했다: {err}")));
            }
            if let Err(err) = store.add_dream_run(&n.night, &run_id) {
                return Stage::failed(masked(&format!("실행을 밤에 적지 못했다: {err}")));
            }
            crate::lessons::prompt(
                &store,
                tz,
                self.cfg.budget,
                &n.night,
                &sc,
                n.review_items(),
                now,
            )
        };
        let model = match n.settings.model.trim() {
            "" => self.models.chat(),
            m => m.to_owned(),
        };
        let result = self
            .run_plain_on(
                &run_id,
                SessionStart::New(Uuid::new_v4()),
                prompt,
                RunProfile::DreamEval,
                model,
                crate::lessons::PURPOSE,
                None,
                Some(dream::EVALUATE_RUN_USD.min(left)),
            )
            .await;
        let (strong, _, _) = sc.weights();
        let changed = {
            let store = self.store();
            let revs: Vec<lucia_store::LessonRevision> = store
                .lesson_revisions_of_night(&n.night)
                .unwrap_or_default()
                .into_iter()
                .filter(|r| r.run_id.as_deref() == Some(run_id.as_str()))
                .collect();
            match crate::lessons::night_line(&revs) {
                l if l.is_empty() && revs.is_empty() => "낸 연산 없음".to_owned(),
                l if l.is_empty() => format!("근거·부정 신호 {}건", revs.len()),
                l => l,
            }
        };
        let head = format!("사건 {}건(강 {strong}) → {changed}", sc.events.len());
        match result {
            Err(err) => Stage::failed(masked(&format!("{head} · 실행 실패: {err:#}"))),
            Ok((response, _)) => match &response.error {
                Some(err) => Stage::failed(masked(&format!("{head} · 실행 실패: {err}"))),
                None => {
                    mark(&self.store());
                    Stage::done(head)
                }
            },
        }
    }
}

fn over_night_budget(left: f64) -> String {
    format!("밤 예산이 모자라 건너뜀(남은 ${:.2})", left.max(0.0))
}

fn masked(text: &str) -> String {
    crate::mask::global().mask(text).chars().take(300).collect()
}
