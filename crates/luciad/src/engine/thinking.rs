//! 생각 틱(결정 0071)의 실행 쪽. 규칙은 `crate::thinking`(값·점수·결정)과 `crate::situation`(상황판).
//!
//! 작업 큐 밖에서 한 번에 하나 돈다(신호 2단계와 같다). 흐름:
//! ① 코드: 만료 → 캘린더 비추기 → 사용자 상태 → 발동 조건(diff, 시간 조건, 상태 변화). 없으면 모델 0번.
//! ② 코드: 낱말 겹침으로 기억·`concern`을 꺼낸다.
//! ③④ 작은 모델: 새 세션, 보고 도구만, 입력은 외부 데이터. 생각 후보와 평가(JSON).
//! ⑤ 코드: 결정. 그림자 모드에서는 말하기·하기를 기록만 하고, 보류는 실제로 `concern`에 남긴다.

use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;
use std::sync::atomic::Ordering;

use chrono::{DateTime, Duration, Utc};
use lucia_store::{EpisodeKind, NewSituationItem, NewThought, SituationEdit, SituationItem};
use serde_json::json;
use uuid::Uuid;

use super::{AgentRunner, ChannelAdapter, Engine, RunProfile, SessionStart, failure_reason};
use crate::situation::{self as sit, UserState, kind, source};
use crate::thinking::{self as th, Mode, Params, keys};

/// 틱 하나의 결과.
#[derive(Debug, Clone, PartialEq)]
pub enum ThinkOutcome {
    /// 꺼져 있다.
    Off,
    /// 발동 조건이 없다(모델 0번).
    Quiet,
    /// 상한에 닿아 모델을 부르지 않았다.
    Capped(String),
    /// 생각 로그 한 줄을 남겼다.
    Thought { id: i64, decision: String },
}

/// 발동 이유 하나.
#[derive(Debug, Clone)]
struct Reason {
    /// `diff` | `time` | `state`.
    kind: &'static str,
    text: String,
}

impl<R: AgentRunner, C: ChannelAdapter> Engine<R, C> {
    /// 틱할 때가 됐고 지금 생각 중이 아니면 맡는다(`true`면 끝나고 [`Self::end_think`]).
    pub fn begin_think(&self) -> bool {
        let now = self.clock.now();
        let due = {
            let store = self.store();
            let p = Params::load(&store);
            p.mode != Mode::Off
                && store
                    .setting(keys::LAST_TICK)
                    .ok()
                    .flatten()
                    .and_then(|t| DateTime::parse_from_rfc3339(&t).ok())
                    .is_none_or(|t| {
                        // 5분 간격의 확인에 맞물리게 30초 여유를 둔다.
                        now - t.with_timezone(&Utc)
                            >= Duration::minutes(p.interval_minutes) - Duration::seconds(30)
                    })
        };
        due && self
            .thinking
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    pub fn end_think(&self) {
        self.thinking.store(false, Ordering::Release);
    }

    /// 생각 틱 하나.
    pub async fn think_tick(&self) -> anyhow::Result<ThinkOutcome> {
        let now = self.clock.now();
        let tz = self.cfg.timezone;
        let today = now.with_timezone(&tz).format("%Y-%m-%d").to_string();
        let p = Params::load(&self.store());
        if p.mode == Mode::Off {
            return Ok(ThinkOutcome::Off);
        }
        {
            let store = self.store();
            let _ = store.set_setting(keys::LAST_TICK, &now.to_rfc3339(), now);
            th::bump_day(&store, &today, now, |d| d.ticks += 1);
            let _ = store.expire_situation(now);
            let _ = store.prune_situation(now);
        }
        self.sync_today_calendar(now).await;
        // 이벤트는 입력(개선안 P1): 쌓인 데몬 소식(감시, 루틴, 마감, 점검 등)과 맡은 목표의 진행을 상황판에 비춘다.
        {
            let store = self.store();
            sit::mirror_notices(&store, now);
            sit::sync_goals(&store, now, tz);
            // 계기가 모두 닫힌 걸리는 것은 내려놓는다(목표·만료로 닫힌 것까지 보도록 비추기 뒤에).
            let n = sit::close_orphan_concerns(&store, now);
            if n > 0 {
                tracing::info!(n, "계기가 닫힌 걸리는 것을 내려놓았다");
            }
            // 숙고가 켜져 있으면 생각 틱이 걸어 둔 걸리는 것을 의제로 옮긴다(결정 0078 A2-라 라-2). 없으면 아무것도 않는다.
            if p.mode == Mode::Live && crate::ponder::on(&store) {
                let moved = crate::agenda::adopt_concerns(&store, now);
                if moved > 0 {
                    tracing::info!(moved, "걸리는 것을 의제로 옮겼다");
                }
            }
        }
        let (state, awake, transition) = self.refresh_user_state(now);

        // ① 발동 조건.
        let mut reasons: Vec<Reason> = Vec::new();
        let (diff_lines, diff_items) = self.collect_diff(&mut reasons);
        let (time_lines, due_reviews) = self.collect_time(now, &mut reasons);
        let (concerns, pending_say) = {
            let store = self.store();
            let concerns: Vec<SituationItem> = store
                .open_situation()
                .unwrap_or_default()
                .into_iter()
                .filter(|i| i.kind == kind::CONCERN)
                .collect();
            let pending = store
                .thoughts_since(now - Duration::hours(12))
                .unwrap_or_default()
                .into_iter()
                .filter(|t| t.deliver.as_deref() == Some("when_available"))
                .count();
            (concerns, pending)
        };
        if let Some((a, b)) = transition
            && (!concerns.is_empty() || pending_say > 0)
        {
            reasons.push(Reason {
                kind: "state",
                text: format!("사용자 상태: {} → {}", a.label(), b.label()),
            });
        }
        if reasons.is_empty() {
            return Ok(ThinkOutcome::Quiet);
        }

        // 상한: 닿으면 시간 조건이 있는 틱만(알림은 하루 한 번).
        let day = th::day(&self.store(), &today);
        let over = if day.calls >= p.daily_calls {
            Some(format!("오늘 생각 틱 모델 호출 상한({}번)", p.daily_calls))
        } else if p.daily_cost.is_some_and(|c| day.cost_usd >= c) {
            Some(format!(
                "오늘 생각 틱 비용 상한(${:.2})",
                p.daily_cost.unwrap_or_default()
            ))
        } else {
            crate::autonomy::over_budget(&self.store(), tz, now)
        };
        if let Some(why) = over {
            let has_time = reasons.iter().any(|r| r.kind == "time");
            let hard = day.calls >= p.daily_calls.saturating_mul(2).max(2);
            if !day.alerted {
                th::bump_day(&self.store(), &today, now, |d| d.alerted = true);
                self.alert(format!(
                    "생각 틱이 {why}에 닿았습니다. 오늘은 시간 조건(일정 직전·마감·다시 볼 생각)이 있을 때만 판단합니다."
                ))
                .await;
            }
            if !has_time || hard {
                return Ok(ThinkOutcome::Capped(why));
            }
            reasons.retain(|r| r.kind == "time");
        }

        // ② 기억 꺼내기.
        let query: String = reasons
            .iter()
            .map(|r| r.text.as_str())
            .chain(diff_lines.iter().map(String::as_str))
            .collect::<Vec<_>>()
            .join(" ");
        // 임베딩 서버가 있으면 의미로, 없거나 응답하지 않으면 낱말 겹침으로(결정 0071).
        let words = th::words(&query);
        let memories = self.store().memories().unwrap_or_default();
        let semantic = match &self.embeddings {
            Some(e) => {
                let docs: Vec<String> = memories
                    .iter()
                    .map(th::memory_doc)
                    .chain(concerns.iter().map(|c| c.summary.clone()))
                    .collect();
                e.similarities(&query, &docs).await
            }
            None => None,
        };
        let (picked, recalled, retrieval) = match &semantic {
            Some(sims) => {
                let (m, c) = sims.split_at(memories.len());
                (
                    th::rank_memories_by(m, &memories, now, 5),
                    th::rank_concerns_by(c, &concerns, &due_reviews, now, 5),
                    "임베딩",
                )
            }
            None => (
                th::retrieve_memories(&words, &memories, now, 5),
                th::retrieve_concerns(&words, &concerns, &due_reviews, now, 5),
                "낱말 겹침",
            ),
        };
        tracing::debug!(
            retrieval,
            memories = picked.len(),
            concerns = recalled.len(),
            "생각 틱: 기억 꺼내기"
        );
        // 꺼내 쓴 기억을 적는다(결정 0079 B2): 꿈의 통합이 "안 쓰는 항목"을 가릴 때 읽기와 함께 본다.
        {
            let slugs: Vec<&str> = picked.iter().map(|(m, _)| m.slug.as_str()).collect();
            crate::dream::record_recall(&self.store(), &slugs, now);
        }

        // 입력(외부 데이터): 지금, 사용자 상태, 바뀐 것, 시간 조건, 기억, 걸려 있던 것.
        let mut known: HashSet<String> = HashSet::new();
        let mut input = String::new();
        let _ = writeln!(
            input,
            "지금: {}",
            now.with_timezone(&tz).format("%Y-%m-%d (%a) %H:%M")
        );
        let _ = writeln!(
            input,
            "사용자 상태: {}{}",
            state.label(),
            if awake {
                " · 방해 금지 시간대인데 깨어 있음"
            } else {
                ""
            }
        );
        if !diff_lines.is_empty() {
            input.push_str("\n## 상황판에서 바뀐 것\n");
            for l in &diff_lines {
                input.push_str(l);
                input.push('\n');
            }
        }
        if !time_lines.is_empty() {
            input.push_str("\n## 다가온 시간 조건\n");
            for l in &time_lines {
                input.push_str(l);
                input.push('\n');
            }
        }
        if let Some(r) = reasons.iter().find(|r| r.kind == "state") {
            let _ = writeln!(input, "\n## 상태 변화\n- {}", r.text);
        }
        if !picked.is_empty() {
            input.push_str("\n## 관련 기억\n");
            for (m, _) in &picked {
                known.insert(format!("memory:{}", m.slug));
                let _ = writeln!(
                    input,
                    "- [memory:{}] {} — {}",
                    m.slug,
                    crate::context::escape(&m.title),
                    crate::context::escape(&m.summary)
                );
            }
        }
        if !recalled.is_empty() {
            input.push_str("\n## 마음에 걸려 있던 것(concern)\n");
            for c in &recalled {
                let _ = writeln!(
                    input,
                    "{}{}",
                    sit::line(c, tz),
                    if due_reviews.contains(&c.id) {
                        " · 다시 볼 때가 됐다"
                    } else {
                        ""
                    }
                );
            }
        }
        // 바뀌지 않은 열린 항목도 짧게(같은 일을 같은 계기로 가리키게). 앞에 이미 나온 것과 사용자 상태는 뺀다.
        let rest: Vec<String> = self
            .store()
            .open_situation()
            .unwrap_or_default()
            .into_iter()
            .filter(|i| i.kind != kind::USER_STATE && i.kind != kind::CONCERN)
            .filter(|i| !input.contains(&format!("[{}]", i.id)))
            .take(15)
            .map(|i| format!("{} · {}", sit::kind_label(&i.kind), sit::line(&i, tz)))
            .collect();
        if !rest.is_empty() {
            input.push_str("\n## 그 밖의 열린 상황판 항목\n");
            for l in &rest {
                input.push_str(l);
                input.push('\n');
            }
        }
        let input = clip_chars(&input, th::INPUT_MAX_CHARS);
        {
            let store = self.store();
            for item in store.open_situation().unwrap_or_default() {
                if input.contains(&format!("[{}]", item.id)) {
                    known.insert(item.id.clone());
                }
            }
            for n in store.open_nudges().unwrap_or_default() {
                let id = format!("nudge:{}", n.id);
                if input.contains(&format!("[{id}]")) {
                    known.insert(id);
                }
            }
        }
        let tainted_input = {
            let store = self.store();
            known.iter().any(|id| {
                store
                    .situation_item(id)
                    .ok()
                    .flatten()
                    .is_some_and(|i| i.tainted)
            })
        };
        let diff_summary = clip_chars(&diff_lines.join("\n"), 2000);
        let reasons_json = json!(
            reasons
                .iter()
                .map(|r| format!("{}: {}", r.kind, r.text))
                .chain(std::iter::once(format!(
                    "기억 꺼내기({retrieval}): 기억 {}개, 걸려 있던 것 {}개",
                    picked.len(),
                    recalled.len()
                )))
                .collect::<Vec<_>>()
        );

        // ③ 생각 만들기.
        let mut calls = 0i64;
        let mut cost = 0.0f64;
        let generated = self
            .think_call(
                "think_generate",
                format!(
                    "{}\n\n{}",
                    crate::mcp::external("생각 틱 입력", &input),
                    th::GENERATE_INSTRUCTIONS
                ),
                &mut calls,
                &mut cost,
            )
            .await;
        let cands = th::parse_candidates(&generated, &known);
        let base_items: Vec<String> = diff_items.clone();
        if cands.is_empty() {
            let id = self.log_thought(
                &p,
                NewThought {
                    reasons: reasons_json,
                    diff: &diff_summary,
                    user_state: state.as_str(),
                    candidates: json!([]),
                    decision: "silent",
                    decision_reason: if generated.is_empty() {
                        "생각 만들기 결과가 없다"
                    } else {
                        "떠오른 생각이 없다"
                    },
                    items: json!(base_items),
                    calls,
                    cost_usd: cost,
                    ..NewThought::default()
                },
                &today,
                now,
            );
            return Ok(ThinkOutcome::Thought {
                id,
                decision: "silent".into(),
            });
        }

        // ④ 평가.
        let mut listed = input.clone();
        listed.push_str("\n## 생각 후보\n");
        for (i, c) in cands.iter().enumerate() {
            let _ = writeln!(
                listed,
                "{}. {} (계기: {})",
                i + 1,
                crate::context::escape(&c.text),
                if c.stimulus.is_empty() {
                    "-".into()
                } else {
                    c.stimulus.join(", ")
                }
            );
        }
        let judged_text = self
            .think_call(
                "think_evaluate",
                format!(
                    "{}\n\n{}",
                    crate::mcp::external("생각 틱 평가 입력", &listed),
                    th::EVALUATE_INSTRUCTIONS
                ),
                &mut calls,
                &mut cost,
            )
            .await;
        let evals = th::parse_evaluations(&judged_text, cands.len());

        // ⑤ 결정.
        let said = th::stamps(&self.store(), keys::SAID);
        let said_before: Vec<bool> = cands
            .iter()
            .map(|c| said_keys(c).iter().any(|k| said.contains_key(k)))
            .collect();
        let last_spoke = {
            let store = self.store();
            let setting = store
                .setting(keys::LAST_SPOKE)
                .ok()
                .flatten()
                .and_then(|t| DateTime::parse_from_rfc3339(&t).ok())
                .map(|t| t.with_timezone(&Utc));
            let briefing = store.last_episode_at(EpisodeKind::Briefing).ok().flatten();
            setting.max(briefing)
        };
        let bonus = th::elapsed_bonus(last_spoke, now);
        let judged: Vec<Option<th::Judged<'_>>> = (0..cands.len())
            .map(|i| {
                evals.get(&(i + 1)).map(|eval| th::Judged {
                    eval,
                    said_before: said_before[i],
                })
            })
            .collect();
        let mut d = th::decide(&p, &judged, bonus, state);

        // 숙고(결정 0078 A2-라): 켜져 있고 live면 문지기가 숙고를 깨울지만 정한다. 숙고가 막혔으면(자율 멈춤, 예산,
        // 비용 상한) 지금의 결정으로 정하되 말하기만 남긴다(멈춰도 알림과 말하기는 남는다, 계획서 4.11).
        let ponder_on = p.mode == Mode::Live && crate::ponder::on(&self.store());
        if ponder_on {
            match self.ponder_blocked(now) {
                Some(why) => th::keep_speaking(&mut d, &why),
                None => {
                    let has_time = reasons.iter().any(|r| r.kind == "time");
                    let (id, decision) = self.gate_tick(GateTick {
                        p: &p,
                        cands: &cands,
                        evals: &evals,
                        judged: &judged,
                        said_before: &said_before,
                        bonus,
                        has_time,
                        reasons: reasons_json,
                        diff: &diff_summary,
                        user_state: state.as_str(),
                        items: base_items,
                        calls,
                        cost,
                        today: &today,
                        now,
                    });
                    return Ok(ThinkOutcome::Thought { id, decision });
                }
            }
        }

        // 결과: 보류는 실제로 concern에, 말하기·하기는 그림자라 기록만.
        let mut touched: Vec<String> = base_items;
        for &i in &d.holds {
            let score = evals
                .get(&(i + 1))
                .map(|e| th::weighted(&p, &e.scores) + bonus);
            if let Some(id) = self.hold(&cands[i], score, tainted_input, &concerns, now) {
                touched.push(id);
            }
        }
        if matches!(d.decision, "say" | "do")
            && let Some(top) = d.top
        {
            let store = self.store();
            let mut said = said;
            for k in said_keys(&cands[top]) {
                said.insert(k, now);
            }
            // concern이 계기면 그 concern이 잇는 항목도 말한 것으로 친다(같은 일을 다른 계기로 다시 말하지 않게).
            for s in &cands[top].stimulus {
                if let Ok(Some(item)) = store.situation_item(s) {
                    for l in &item.links {
                        if let Some(id) = l.strip_prefix("item:") {
                            said.insert(format!("stim:{id}"), now);
                        } else if l.starts_with("nudge:") {
                            said.insert(format!("stim:{l}"), now);
                        }
                    }
                }
            }
            th::save_stamps(&store, keys::SAID, said, Duration::days(14), now);
            // 그림자에서는 말했을 때를 말한 때로 친다. live에서는 실제로 보낸 때에 적는다.
            if p.mode == Mode::Shadow {
                let _ = store.set_setting(keys::LAST_SPOKE, &now.to_rfc3339(), now);
            }
            // 말한 생각의 계기가 된 concern은 닫는다(같은 말을 두 번 하지 않게).
            for s in &cands[top].stimulus {
                if let Ok(Some(item)) = store.situation_item(s)
                    && item.kind == kind::CONCERN
                    && item.source_kind == source::THINK
                    && store
                        .close_situation(&item.id, "resolved", now)
                        .unwrap_or(false)
                {
                    touched.push(item.id);
                }
            }
        }
        for c in &cands {
            touched.extend(c.stimulus.iter().filter(|s| s.starts_with("sit-")).cloned());
        }
        touched.sort();
        touched.dedup();
        let stimulus = d
            .top
            .map(|i| json!(cands[i].stimulus))
            .unwrap_or_else(|| json!([]));
        let decision = d.decision.to_owned();
        // live: 말하기·하기는 작업 큐 안에서 전달한다([`Self::deliver_thoughts`]). 낮은 수준은 다음 브리핑으로.
        let delivery = match (p.mode, d.decision, d.deliver) {
            (Mode::Live, "say", Some("briefing")) => Some("briefing"),
            (Mode::Live, "say" | "do", _) => Some("pending"),
            _ => None,
        };
        let id = self.log_thought(
            &p,
            NewThought {
                reasons: reasons_json,
                diff: &diff_summary,
                user_state: state.as_str(),
                candidates: th::candidates_json(&p, &cands, &evals, &said_before, bonus, d.top),
                decision: d.decision,
                decision_reason: &d.reason,
                level: d.level,
                deliver: d.deliver,
                score: d.score,
                bonus,
                stimulus,
                items: json!(touched),
                calls,
                cost_usd: cost,
                delivery,
                ..NewThought::default()
            },
            &today,
            now,
        );
        Ok(ThinkOutcome::Thought { id, decision })
    }

    /// 캘린더의 오늘 일정을 상황판에 비춘다(30분마다, 모델 없음).
    async fn sync_today_calendar(&self, now: DateTime<Utc>) {
        let Some(read) = &self.calendar_read else {
            return;
        };
        let fresh = self
            .store()
            .setting(keys::LAST_CALENDAR)
            .ok()
            .flatten()
            .and_then(|t| DateTime::parse_from_rfc3339(&t).ok())
            .is_some_and(|t| now - t.with_timezone(&Utc) < Duration::minutes(th::CALENDAR_MINUTES));
        if fresh {
            return;
        }
        let tz = self.cfg.timezone;
        match read
            .upcoming(now - Duration::hours(12), sit::end_of_day(now, tz))
            .await
        {
            Ok(events) => {
                let store = self.store();
                sit::sync_calendar(&store, &events, now, tz);
                let _ = store.set_setting(keys::LAST_CALENDAR, &now.to_rfc3339(), now);
            }
            Err(err) => tracing::warn!(%err, "생각 틱: 오늘 일정을 읽지 못했다"),
        }
    }

    /// 이미 있는 신호로 사용자 상태를 정해 상황판에 둔다. (상태, 방해 금지 시간대에 깨어 있음, 바뀜).
    fn refresh_user_state(
        &self,
        now: DateTime<Utc>,
    ) -> (UserState, bool, Option<(UserState, UserState)>) {
        let tz = self.cfg.timezone;
        let store = self.store();
        let except = crate::signals::parse_interests(
            &store
                .setting(crate::autonomy::keys::QUIET_CALENDAR_EXCEPT)
                .ok()
                .flatten()
                .unwrap_or_default(),
        );
        let gw = self.app.as_ref().and_then(|slot| slot.get());
        let (pc_active, zone) = gw.map(|g| g.activity_now()).unwrap_or_default();
        let inputs = sit::StateInputs {
            app: gw.and_then(|g| g.best_presence()),
            pc_active,
            zone,
            discord: self.discord_presence.as_ref().and_then(|f| f()),
            last_owner_message: store
                .last_episode_at(EpisodeKind::UserMessage)
                .ok()
                .flatten(),
            in_quiet_hours: crate::autonomy::fixed_quiet_hours(&store)
                .is_some_and(|q| q.contains(now, tz)),
            busy_with: sit::busy_now(&store, &except, now),
        };
        let (state, awake) = sit::compute_state(&inputs, now);
        let transition = sit::set_state(&store, state, awake, now);
        (state, awake, transition)
    }

    /// 지난 틱 이후 상황판에서 바뀐 것(틱이 쓴 concern과 사용자 상태는 빼고). (입력 줄, 항목 ID).
    fn collect_diff(&self, reasons: &mut Vec<Reason>) -> (Vec<String>, Vec<String>) {
        let tz = self.cfg.timezone;
        let store = self.store();
        let seq = store
            .setting(keys::SEQ)
            .ok()
            .flatten()
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(0);
        let changes = store.situation_changes_since(seq).unwrap_or_default();
        if let Some((last, _)) = changes.last() {
            let _ = store.set_setting(keys::SEQ, &last.seq.to_string(), last.at);
        }
        // 같은 항목은 마지막 바뀐 것 하나로.
        let mut latest: BTreeMap<String, (String, SituationItem)> = BTreeMap::new();
        for (c, item) in changes {
            let Some(item) = item else { continue };
            if item.source_kind == source::THINK || item.source_kind == source::STATE {
                continue;
            }
            latest.insert(item.id.clone(), (c.change, item));
        }
        let mut lines = Vec::new();
        let mut ids = Vec::new();
        for (id, (change, item)) in &latest {
            let what = match change.as_str() {
                "add" => "새로",
                "update" => "바뀜",
                "resolve" => "끝남",
                // "만료"라 쓰면 일의 마감이 지난 것으로 읽힌다. 상황판에서 내린 것뿐이다.
                "expire" => "상황판에서 내림",
                _ => "바뀜",
            };
            lines.push(format!(
                "{what} · {} · {}",
                sit::kind_label(&item.kind),
                sit::line(item, tz)
            ));
            ids.push(id.clone());
        }
        if !lines.is_empty() {
            reasons.push(Reason {
                kind: "diff",
                text: format!("상황판에서 {}개가 바뀌었다", lines.len()),
            });
        }
        (lines, ids)
    }

    /// 시간 조건(각각 한 번): 일정 2시간 전, 마감 하루 전·3시간 전, concern 재평가 시각. (입력 줄, 재평가할 concern).
    fn collect_time(
        &self,
        now: DateTime<Utc>,
        reasons: &mut Vec<Reason>,
    ) -> (Vec<String>, HashSet<String>) {
        let tz = self.cfg.timezone;
        let store = self.store();
        let mut fired = th::stamps(&store, keys::FIRED);
        let mut lines = Vec::new();
        let mut due = HashSet::new();
        let mut fire = |key: String, line: String, fired: &mut BTreeMap<String, DateTime<Utc>>| {
            if fired.contains_key(&key) {
                return false;
            }
            fired.insert(key, now);
            lines.push(line);
            true
        };
        for item in store.open_situation().unwrap_or_default() {
            match item.kind.as_str() {
                kind::SCHEDULE => {
                    if let Some(start) = item.starts_at
                        && start > now
                        && start - now <= Duration::minutes(th::SCHEDULE_LEAD_MINUTES)
                    {
                        let mins = (start - now).num_minutes();
                        fire(
                            format!("schedule:{}", item.id),
                            format!("일정 {mins}분 전 · {}", sit::line(&item, tz)),
                            &mut fired,
                        );
                    }
                }
                kind::CONCERN => {
                    if let Some(at) = item.review_at
                        && at <= now
                        && fire(
                            format!("review:{}:{}", item.id, at.timestamp()),
                            format!("다시 볼 때가 된 생각 · {}", sit::line(&item, tz)),
                            &mut fired,
                        )
                    {
                        due.insert(item.id.clone());
                        // 모델이 실패해도 매 틱 다시 불리지 않게 다음 재평가로 미룬다.
                        let _ = store.edit_situation(
                            &item.id,
                            &SituationEdit {
                                review_at: Some(Some(now + Duration::hours(th::REVIEW_HOURS))),
                                ..SituationEdit::default()
                            },
                            now,
                        );
                    }
                }
                _ => {}
            }
        }
        for n in store.open_nudges().unwrap_or_default() {
            let left = n.due_at - now;
            if left <= Duration::zero() {
                continue;
            }
            let stage = if left <= Duration::hours(3) {
                "h3"
            } else if left <= Duration::hours(24) {
                "d1"
            } else {
                continue;
            };
            fire(
                format!("nudge:{}:{stage}", n.id),
                format!(
                    "- [nudge:{}] 마감 {} 남음 · {} · {}",
                    n.id,
                    if stage == "h3" {
                        "3시간 안"
                    } else {
                        "하루 안"
                    },
                    n.due_at.with_timezone(&tz).format("%m-%d %H:%M"),
                    crate::context::escape(&n.title)
                ),
                &mut fired,
            );
        }
        th::save_stamps(&store, keys::FIRED, fired, Duration::days(3), now);
        if !lines.is_empty() {
            reasons.push(Reason {
                kind: "time",
                text: format!("시간 조건 {}개", lines.len()),
            });
        }
        (lines, due)
    }

    /// 작은 모델을 한 번 부른다(새 세션, 보고 도구만). 실패하면 빈 글.
    async fn think_call(
        &self,
        purpose: &str,
        prompt: String,
        calls: &mut i64,
        cost: &mut f64,
    ) -> String {
        let run_id = format!("think-{}", Uuid::new_v4().simple());
        *calls += 1;
        match self
            .run_plain(
                &run_id,
                SessionStart::New(Uuid::new_v4()),
                prompt,
                RunProfile::ReportOnly,
                self.cfg.classify_model.clone(),
                purpose,
            )
            .await
        {
            Ok((response, _)) => {
                *cost += response.usage.cost_usd;
                let text = response
                    .single_report()
                    .map(|r| r.summary.clone())
                    .unwrap_or_default();
                if text.is_empty() {
                    tracing::warn!(run = %run_id, why = %failure_reason(&response), "생각 틱: 모델 결과가 없다");
                }
                text
            }
            Err(err) => {
                tracing::warn!(%err, "생각 틱: 모델 실행 실패");
                String::new()
            }
        }
    }

    /// 보류: concern에 남긴다. 같은 계기나 많이 겹치는 열린 concern이 있으면 그것을 고친다(생각의 변화).
    fn hold(
        &self,
        c: &th::Candidate,
        score: Option<f64>,
        tainted: bool,
        concerns: &[SituationItem],
        now: DateTime<Utc>,
    ) -> Option<String> {
        let tz = self.cfg.timezone;
        // 외부 글을 입력으로 만든 생각일 수 있다. 지시처럼 보이면 상황판에 남기지 않는다.
        if let Some(why) = crate::autonomy::injection(&c.text) {
            tracing::warn!(why, "생각 틱: 지시처럼 보이는 생각이라 보류하지 않는다");
            return None;
        }
        let store = self.store();
        let text = crate::mask::global().mask(&c.text);
        let words = th::words(&c.text);
        // 생각 틱이 쓴 것만 고친다(목표·이벤트에서 온 concern은 그쪽이 다시 비추므로 건드리지 않는다).
        let same = concerns
            .iter()
            .filter(|k| k.source_kind == source::THINK)
            .find(|k| {
                c.stimulus
                    .iter()
                    .any(|s| s == &k.id || k.links.contains(&link_of(s)))
                    || (!words.is_empty() && {
                        let hit = words
                            .iter()
                            .filter(|w| k.summary.to_lowercase().contains(w.as_str()))
                            .count();
                        hit * 10 >= words.len() * 6
                    })
            });
        let review = Some(now + Duration::hours(th::REVIEW_HOURS));
        if let Some(k) = same {
            let _ = store.edit_situation(
                &k.id,
                &SituationEdit {
                    summary: Some(&text),
                    review_at: Some(review),
                    score: Some(score),
                    tainted: (tainted && !k.tainted).then_some(true),
                    ..SituationEdit::default()
                },
                now,
            );
            return Some(k.id.clone());
        }
        let links: Vec<String> = c
            .stimulus
            .iter()
            .map(|s| link_of(s))
            .filter(|l| !l.is_empty())
            .collect();
        let id = sit::new_id();
        let new = NewSituationItem {
            id: &id,
            kind: kind::CONCERN,
            summary: &text,
            source_kind: source::THINK,
            tainted,
            links: &links,
            expires_at: sit::default_expiry(kind::CONCERN, now, tz),
            review_at: review,
            score,
            ..NewSituationItem::default()
        };
        store.put_situation(&new, now).ok().map(|_| id)
    }

    fn log_thought(
        &self,
        p: &Params,
        mut t: NewThought<'_>,
        today: &str,
        now: DateTime<Utc>,
    ) -> i64 {
        // 문지기 줄(결정 0078 A2-라)은 부르는 쪽이 정한 mode를 쓴다.
        if t.mode.is_empty() {
            t.mode = p.mode.as_str();
        }
        let store = self.store();
        th::bump_day(&store, today, now, |d| {
            d.calls += t.calls;
            d.cost_usd += t.cost_usd;
        });
        let _ = store.add_activity(
            "thought",
            &crate::mask::global().mask(&format!(
                "생각 틱({}): {} — {}",
                t.mode, t.decision, t.decision_reason
            )),
            None,
            now,
        );
        store.add_thought(&t, now).unwrap_or_else(|err| {
            tracing::warn!(%err, "생각 로그를 남기지 못했다");
            0
        })
    }

    /// 문지기(결정 0078 A2-라): 깨울지만 정해 생각 로그에 한 줄(`mode` gate)을 남기고, 깨우면 깨움을 넣는다.
    /// 보류(concern)·말하기·하기는 하지 않는다. (생각 로그 ID, 결정).
    fn gate_tick(&self, g: GateTick<'_>) -> (i64, String) {
        let now = g.now;
        let p = g.p;
        let gp = Params {
            theta_wake: crate::ponder::wake_theta(
                p.theta_wake,
                crate::ponder::streak(&self.store()),
            ),
            ..p.clone()
        };
        // 같은 자극으로 24시간 안에 깨운 후보. 시간 조건이 낀 틱은 거르지 않는다(마감의 하루 전과 3시간 전은 같은
        // 자극으로 21시간쯤 떨어져 온다). 자극이 없는 후보는 글의 낱말로 본다.
        let woke = th::stamps(&self.store(), crate::ponder::keys::WOKE);
        let woke_before: Vec<bool> = g
            .cands
            .iter()
            .map(|c| {
                let keys = said_keys(c);
                !g.has_time
                    && !keys.is_empty()
                    && keys.iter().all(|k| {
                        woke.get(k)
                            .is_some_and(|t| now - *t < Duration::hours(crate::ponder::WOKE_HOURS))
                    })
            })
            .collect();
        let d = th::gate(&gp, g.judged, g.bonus, &woke_before);
        let mut candidates =
            th::candidates_json(&gp, g.cands, g.evals, g.said_before, g.bonus, d.top);
        if let Some(list) = candidates.as_array_mut() {
            for (c, w) in list.iter_mut().zip(&woke_before) {
                c["woke_before"] = json!(w);
            }
        }
        let mut touched = g.items;
        for c in g.cands {
            touched.extend(c.stimulus.iter().filter(|s| s.starts_with("sit-")).cloned());
        }
        touched.sort();
        touched.dedup();
        let stimulus = d
            .top
            .map(|i| json!(g.cands[i].stimulus))
            .unwrap_or_else(|| json!([]));
        let id = self.log_thought(
            p,
            NewThought {
                mode: th::GATE_MODE,
                reasons: g.reasons,
                diff: g.diff,
                user_state: g.user_state,
                candidates,
                decision: d.decision,
                decision_reason: &d.reason,
                level: d.level,
                score: d.score,
                bonus: g.bonus,
                stimulus,
                items: json!(touched),
                calls: g.calls,
                cost_usd: g.cost,
                // 빈손으로 올라간 만큼(결정 0079 B4). 다시 계산이 이것을 쓴다.
                lift: (gp.theta_wake - p.theta_wake).max(0.0),
                ..NewThought::default()
            },
            g.today,
            now,
        );
        if d.decision == "wake" {
            // 깨울 글: 점수 높은 후보 셋(점수와 함께). 문턱을 넘은 후보의 자극을 깨운 것으로 찍는다(3일 보관).
            let mut ranked: Vec<(usize, f64)> = (0..g.cands.len())
                .filter_map(|i| {
                    g.evals
                        .get(&(i + 1))
                        .map(|e| (i, th::weighted(&gp, &e.scores) + g.bonus))
                })
                .collect();
            ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
            ranked.truncate(3);
            let text = ranked
                .iter()
                .map(|(i, s)| format!("{} ({s:.1})", g.cands[*i].text))
                .collect::<Vec<_>>()
                .join(" / ");
            self.ponder_wake(
                "gate",
                &format!("gate:{id}"),
                &text,
                d.level == Some("urgent"),
                true,
            );
            let mut woke = woke;
            for (i, s) in &ranked {
                if Some(*i) == d.top || *s >= gp.theta_wake {
                    for k in said_keys(&g.cands[*i]) {
                        woke.insert(k, now);
                    }
                }
            }
            th::save_stamps(
                &self.store(),
                crate::ponder::keys::WOKE,
                woke,
                Duration::days(3),
                now,
            );
        }
        (id, d.decision.to_owned())
    }
}

/// 문지기 한 번의 입력(생각 틱의 ④까지 만든 것).
struct GateTick<'a> {
    p: &'a Params,
    cands: &'a [th::Candidate],
    evals: &'a BTreeMap<usize, th::Evaluation>,
    judged: &'a [Option<th::Judged<'a>>],
    said_before: &'a [bool],
    bonus: f64,
    has_time: bool,
    reasons: serde_json::Value,
    diff: &'a str,
    user_state: &'a str,
    items: Vec<String>,
    calls: i64,
    cost: f64,
    today: &'a str,
    now: DateTime<Utc>,
}

/// 같은 말을 가리는 열쇠: 계기마다 하나, 계기가 없으면 글.
fn said_keys(c: &th::Candidate) -> Vec<String> {
    th::said_keys(&c.text, &c.stimulus)
}

/// 계기 ID → 상황판 잇기(`item:…`, `nudge:…`). 기억은 잇지 않는다.
fn link_of(s: &str) -> String {
    if s.starts_with("sit-") {
        format!("item:{s}")
    } else if s.starts_with("nudge:") {
        s.to_owned()
    } else {
        String::new()
    }
}

fn clip_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_owned()
    } else {
        let mut s: String = text.chars().take(max).collect();
        s.push_str("\n…(잘림)");
        s
    }
}
