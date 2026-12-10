//! 보내기 전 앞뒤 맞추기의 실행(결정 0085). 규칙은 `crate::coherence`에 있다.
//!
//! - **사람 없는 실행의 보고**(후속 조치, 아침 브리핑, 저녁 미리보기·주간 보고, 루틴): 실행이 끝난 뒤 보내기 전에
//!   본다. 어긋나면 같은 상주 세션에 한 번 고쳐 달라고 하고(보고 없이 끝났을 때 다시 청하는 길과 같다), 고친 보고를
//!   보낸다. 고친 보고는 다시 검사하지 않는다. 사용자가 맡긴 일이라 그래도 보낸다.
//! - **숙고가 먼저 건 말**: 실제로 보내는 순간에 본다(적힌 뒤 늦게 나갈 수 있다). 어긋나면 보내지 않고
//!   `superseded`로 적고, 다음 숙고 턴을 깨운다.
//! - 판정기가 실패하거나, 꺼졌거나, 하루 상한·비용 상한이면 검사하지 않고 보낸다(기록은 남긴다).
//! - 대화는 보지 않는다: 쓰는 동안 이미 흘려 보내고, 사람이 그 자리에서 고친다.

use chrono::{DateTime, Utc};
use lucia_store::{NewCoherenceCheck, Thought};
use uuid::Uuid;

use super::{AgentRunner, ChannelAdapter, Engine, RunProfile, SessionStart};
use crate::agent::AgentResponse;
use crate::coherence::{self as rules, Candidate, Conflict};

/// 검사 결과.
pub(crate) enum Gate {
    /// 보낸다(검사하지 않았거나 어긋나지 않는다).
    Pass,
    /// 어긋난다.
    Conflict {
        log: i64,
        conflicts: Vec<Conflict>,
        cands: Vec<Candidate>,
    },
}

/// 앞 말 번호들의 에피소드 ID(한 에피소드의 여러 문장이 걸려도 한 번만, 처음 나온 차례대로).
fn episodes_of(indexes: &[usize], cands: &[Candidate]) -> Vec<i64> {
    let mut out: Vec<i64> = Vec::new();
    for e in indexes
        .iter()
        .filter_map(|i| cands.get(*i))
        .map(|c| c.episode)
    {
        if !out.contains(&e) {
            out.push(e);
        }
    }
    out
}

/// 보고의 글(요약과 자세히).
fn report_text(r: &crate::mcp::ReportResult) -> String {
    match r.details.as_deref() {
        Some(d) => format!("{}\n{d}", r.summary),
        None => r.summary.clone(),
    }
}

/// 보낼 것이 없는 보고(비었거나 `-`).
fn quiet(text: &str) -> bool {
    let t = text.trim();
    t.is_empty() || t == "-"
}

fn json_ids(ids: impl Iterator<Item = i64>) -> String {
    serde_json::to_string(&ids.collect::<Vec<_>>()).unwrap_or_else(|_| "[]".into())
}

impl<R: AgentRunner, C: ChannelAdapter> Engine<R, C> {
    /// 보내려는 말을 앞서 오간 말과 맞춰 본다(같은 주제의 앞 말이 없으면 판정기를 부르지 않는다).
    pub(crate) async fn coherence_check(
        &self,
        point: &str,
        purpose: &str,
        run_id: Option<&str>,
        draft: &str,
    ) -> Gate {
        let now = self.clock.now();
        let tz = self.cfg.timezone;
        let (cands, skip) = {
            let store = self.store();
            if !rules::enabled(&store) {
                return Gate::Pass;
            }
            let cands = rules::candidates(&store, draft, now);
            if cands.is_empty() {
                return Gate::Pass;
            }
            let midnight = crate::ponder::day_start(now, tz);
            let skip = if store.coherence_judged_since(midnight).unwrap_or(0) >= rules::DAILY_MAX {
                Some(format!("하루 상한({}번)", rules::DAILY_MAX))
            } else {
                crate::autonomy::over_budget(&store, tz, now)
            };
            (cands, skip)
        };
        let masked =
            crate::mask::global().mask(&crate::ponder::clip(draft, rules::DRAFT_LOG_CHARS));
        let all: Vec<usize> = (0..cands.len()).collect();
        let ids = json_ids(episodes_of(&all, &cands).into_iter());
        let log = |verdict: &str,
                   conflicts: &str,
                   repeats: &str,
                   note: &str,
                   cost: f64,
                   outcome: &str| {
            self.store()
                .add_coherence_check(
                    &NewCoherenceCheck {
                        point,
                        run_id,
                        purpose,
                        draft: &masked,
                        candidates: &ids,
                        verdict,
                        conflicts,
                        repeats,
                        note,
                        cost_usd: cost,
                        outcome,
                    },
                    self.clock.now(),
                )
                .ok()
        };
        if let Some(why) = skip {
            log("skipped", "[]", "[]", &why, 0.0, "sent");
            return Gate::Pass;
        }
        let (verdict, cost, why) = self.coherence_judge(draft, &cands, now).await;
        let Some(verdict) = verdict else {
            tracing::warn!(%why, "앞뒤 맞추기 판정을 읽지 못했다, 검사 없이 보낸다");
            let note = crate::mask::global().mask(&crate::ponder::clip(&why, 200));
            log("failed", "[]", "[]", &note, cost, "sent");
            return Gate::Pass;
        };
        let repeats = json_ids(episodes_of(&verdict.repeats, &cands).into_iter());
        if verdict.conflicts.is_empty() {
            log("ok", "[]", &repeats, "", cost, "sent");
            return Gate::Pass;
        }
        let conflicts = serde_json::to_string(
            &verdict
                .conflicts
                .iter()
                .filter_map(|c| {
                    cands.get(c.candidate).map(|e| {
                        serde_json::json!({
                            "episode": e.episode,
                            "claim": crate::mask::global().mask(&c.claim),
                        })
                    })
                })
                .collect::<Vec<_>>(),
        )
        .unwrap_or_else(|_| "[]".into());
        match log("conflict", &conflicts, &repeats, "", cost, "") {
            Some(id) => Gate::Conflict {
                log: id,
                conflicts: verdict.conflicts,
                cands,
            },
            // 기록을 못 남기면 결과도 적을 수 없다: 막지 않는다.
            None => Gate::Pass,
        }
    }

    /// 판정기 한 번(작은 모델, 새 세션, 도구 없음). (판정, 비용, 실패했으면 까닭). 개발용 점검도 이것을 부른다.
    pub(crate) async fn coherence_judge(
        &self,
        draft: &str,
        cands: &[Candidate],
        now: DateTime<Utc>,
    ) -> (Option<rules::Verdict>, f64, String) {
        let judge = format!("coherence-{}", Uuid::new_v4().simple());
        let session = Uuid::new_v4();
        let prompt = rules::judge_prompt(draft, cands, now, self.cfg.timezone);
        let run = |id: String, start: SessionStart, prompt: String| async move {
            self.run_plain(
                &id,
                start,
                prompt,
                RunProfile::ReportOnly,
                self.cfg.classify_model.clone(),
                "coherence_judge",
            )
            .await
        };
        let mut result = run(judge.clone(), SessionStart::New(session), prompt).await;
        // 글로만 답하고 끝났으면 같은 세션에 한 번 더 청한다(보고 실행의 다시 청하기와 같다).
        if let Ok((first, _)) = &result
            && super::report_missing(first)
        {
            let spent = first.usage.cost_usd;
            result = run(
                format!("{judge}-report"),
                SessionStart::Resume(session),
                rules::JUDGE_NUDGE.to_owned(),
            )
            .await
            .map(|(mut r, f)| {
                r.usage.cost_usd += spent;
                (r, f)
            });
        }
        match result {
            Ok((response, _)) => {
                let text = response
                    .single_report()
                    .map(|r| r.summary.clone())
                    .unwrap_or_default();
                let why = if text.is_empty() {
                    super::failure_reason(&response)
                } else {
                    format!("읽지 못한 답: {}", crate::ponder::clip(&text, 120))
                };
                (
                    rules::parse(&text, cands.len()),
                    response.usage.cost_usd,
                    why,
                )
            }
            Err(err) => (None, 0.0, err.to_string()),
        }
    }

    /// 사람 없는 실행의 보고를 보내기 전에 맞춰 본다. 어긋나면 같은 세션에 한 번 고쳐 달라고 하고, 고친 글을 쓴다.
    /// (실행 ID, 응답, 끝난 때). 고쳤으면 받은 응답에서 보고의 글(요약·자세히)만 고친 것으로 바꾼다: 실행 ID·첨부·
    /// 상태는 처음 실행의 것이다(고치는 실행은 report_result만 쓸 수 있어 첨부를 다시 싣지 못한다). 고친 글이 비었거나
    /// `-`이거나 처음 것의 3분의 1보다 짧으면 고치지 못한 것으로 보고 받은 그대로 보낸다(사용자가 맡긴 일이다).
    pub(crate) async fn gate_report(
        &self,
        purpose: &str,
        session: Uuid,
        run_id: String,
        mut response: AgentResponse,
        finished: DateTime<Utc>,
        model: String,
    ) -> (String, AgentResponse, DateTime<Utc>) {
        let Some(draft) = response.single_report().map(report_text) else {
            return (run_id, response, finished);
        };
        if quiet(&draft) {
            return (run_id, response, finished);
        }
        let Gate::Conflict {
            log,
            conflicts,
            cands,
        } = self
            .coherence_check("report", purpose, Some(&run_id), &draft)
            .await
        else {
            return (run_id, response, finished);
        };
        let prompt = rules::bounce_text(&conflicts, &cands, self.cfg.timezone);
        let fixed = self
            .run_plain(
                &format!("{run_id}-fix"),
                SessionStart::Resume(session),
                prompt,
                RunProfile::ReportOnly,
                model,
                purpose,
            )
            .await;
        let usable = match &fixed {
            Ok((r, f)) => r
                .single_report()
                .filter(|x| {
                    let text = report_text(x);
                    !quiet(&text) && text.chars().count() * 3 >= draft.chars().count()
                })
                .map(|x| (x.summary.clone(), x.details.clone(), *f)),
            Err(_) => None,
        };
        match usable {
            Some((summary, details, f)) => {
                if let Some(report) = response.reports.first_mut() {
                    report.summary = summary;
                    report.details = details;
                }
                let _ = self.store().set_coherence_outcome(log, "fixed");
                (run_id, response, f)
            }
            None => {
                tracing::warn!(run = %run_id, "앞뒤가 어긋난 보고를 고치지 못했다, 받은 그대로 보낸다");
                let _ = self.store().set_coherence_outcome(log, "sent_unfixed");
                (run_id, response, finished)
            }
        }
    }

    /// 숙고가 먼저 건 말을 보내기 직전에 맞춰 본다. 어긋나면 보내지 않고(`superseded`) 다음 숙고 턴을 깨운다.
    /// 보내지 않았으면 `true`.
    pub(crate) async fn gate_speech(&self, t: &Thought) -> bool {
        let speech = crate::thinking::chosen_text(t);
        if speech.trim().is_empty() {
            return false;
        }
        let run = t
            .turn
            .and_then(|id| self.store().ponder_turn(id).ok().flatten())
            .map(|turn| turn.run_id);
        let Gate::Conflict {
            log,
            conflicts,
            cands,
        } = self
            .coherence_check("speech", "ponder", run.as_deref(), &speech)
            .await
        else {
            return false;
        };
        let now = self.clock.now();
        let note = crate::mask::global().mask(&crate::ponder::clip(
            &conflicts
                .iter()
                .map(|c| c.claim.as_str())
                .collect::<Vec<_>>()
                .join(" / "),
            200,
        ));
        let withheld = self
            .store()
            .set_thought_delivery(
                t.id,
                "pending",
                "superseded",
                Some(&format!("앞서 보낸 말과 어긋남: {note}")),
                now,
            )
            .unwrap_or(false);
        if !withheld {
            // 그사이 다른 길로 상태가 바뀌었다: 손대지 않는다.
            return false;
        }
        // 오늘 이미 상한만큼 깨웠으면 이 말은 기록만 한다(세기 전에 본다).
        let wake = {
            let store = self.store();
            let midnight = crate::ponder::day_start(now, self.cfg.timezone);
            crate::ponder::on(&store)
                && store
                    .coherence_outcomes_since(midnight, "withheld")
                    .unwrap_or(0)
                    < rules::WITHHELD_WAKES_MAX
        };
        let _ = self.store().set_coherence_outcome(log, "withheld");
        if wake {
            self.ponder_wake(
                crate::ponder::COHERENCE_KIND,
                &format!("coherence:{}", t.id),
                &rules::wake_text(&speech, &conflicts, &cands, self.cfg.timezone),
                // 급한 말이었으면 모으기·하루 턴 상한을 기다리지 않고 다시 본다.
                t.level.as_deref() == Some("urgent"),
                true,
            );
        }
        let _ = self.store().add_activity(
            "thinking",
            &format!(
                "먼저 건 말(생각 {})을 보내지 않음: 앞서 보낸 말과 어긋남",
                t.id
            ),
            run.as_deref(),
            now,
        );
        true
    }

    /// 개발용 점검(결정 0085): 사례마다 이 저장소에서 앞의 말을 찾고(`candidates`) 실제 판정기를 한 번 부른다.
    /// 찍을 줄들. 운영 기록으로 보려면 운영 저장소의 사본을 가리키는 개발 설정으로 돈다.
    pub async fn coherence_devcheck(&self, cases: Vec<DevCase>) -> Vec<String> {
        let tz = self.cfg.timezone;
        let mut out = Vec::new();
        let (mut right, mut judged, mut cost) = (0, 0, 0.0);
        for case in cases {
            let Some((draft, at)) = self.devcase_draft(&case) else {
                out.push(format!("== {}: 보내려는 말을 찾지 못했다", case.name));
                continue;
            };
            // 보낸 말 자신은 빼고 찾는다.
            let cands = rules::candidates(&self.store(), &draft, at - chrono::Duration::seconds(1));
            let hit: Vec<i64> = case
                .want
                .iter()
                .copied()
                .filter(|w| cands.iter().any(|c| c.episode == *w))
                .collect();
            out.push(format!(
                "== {}: 앞의 말 {}개, 찾은 것 {hit:?} / 찾아야 할 것 {:?}",
                case.name,
                cands.len(),
                case.want
            ));
            if cands.is_empty() {
                out.push("   판정기를 부르지 않는다(앞의 말 없음)".into());
                continue;
            }
            let (verdict, c, why) = self.coherence_judge(&draft, &cands, at).await;
            cost += c;
            let got = match &verdict {
                None => {
                    out.push(format!("   판정 실패: {why}"));
                    "failed"
                }
                Some(v) => {
                    for x in &v.conflicts {
                        let e = &cands[x.candidate];
                        out.push(format!(
                            "   모순: 에피소드 {} [{} {}] — {}",
                            e.episode,
                            e.at.with_timezone(&tz).format("%m-%d %H:%M"),
                            e.who,
                            x.claim
                        ));
                    }
                    let reps = episodes_of(&v.repeats, &cands);
                    if !reps.is_empty() {
                        out.push(format!("   반복: {reps:?}"));
                    }
                    if v.conflicts.is_empty() {
                        "ok"
                    } else {
                        "conflict"
                    }
                }
            };
            judged += 1;
            match case.expect.as_deref() {
                Some(want) if want == got => {
                    right += 1;
                    out.push(format!("   판정 {got} (기대와 같다) · ${c:.4}"));
                }
                Some(want) => out.push(format!("   판정 {got} (기대 {want}와 다르다) · ${c:.4}")),
                None => out.push(format!("   판정 {got} · ${c:.4}")),
            }
        }
        out.push(format!(
            "판정 {judged}건 가운데 기대와 같은 것 {right}건 · 비용 ${cost:.4}"
        ));
        out
    }

    /// 사례의 (보내려는 말, 보낸 때).
    fn devcase_draft(&self, case: &DevCase) -> Option<(String, DateTime<Utc>)> {
        let store = self.store();
        if let Some(id) = case.thought {
            let t = store.thought(id).ok().flatten()?;
            return Some((
                crate::thinking::chosen_text(&t),
                t.delivered_at.unwrap_or(t.at),
            ));
        }
        if let Some(id) = case.episode {
            let e = store.episode(id).ok().flatten()?;
            return Some((e.body, e.at));
        }
        let at = DateTime::parse_from_rfc3339(case.at.as_deref()?).ok()?;
        Some((case.draft.clone()?, at.with_timezone(&Utc)))
    }
}

/// 개발용 점검의 사례 하나. 보내려는 말은 저장소의 생각(`thought`)·에피소드(`episode`)에서 가져오거나
/// 글(`draft`, RFC3339 `at`)로 준다. `want`는 찾아야 할 앞의 말(에피소드 ID), `expect`는 `conflict`나 `ok`.
#[derive(serde::Deserialize)]
pub struct DevCase {
    pub name: String,
    #[serde(default)]
    pub thought: Option<i64>,
    #[serde(default)]
    pub episode: Option<i64>,
    #[serde(default)]
    pub draft: Option<String>,
    #[serde(default)]
    pub at: Option<String>,
    #[serde(default)]
    pub want: Vec<i64>,
    #[serde(default)]
    pub expect: Option<String>,
}
