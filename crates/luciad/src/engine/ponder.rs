//! 숙고(결정 0078 A2-라)의 실행 쪽: 깨움 줄, "지금 깰까"의 형편 읽기, 숙고 턴. 규칙(설정, "지금 깰까", 지침)은
//! `crate::ponder`, 문지기는 생각 틱(`super::thinking`).
//!
//! - 깨움 줄: [`Engine::ponder_wake`]. 문지기(생각 틱), Lucia가 정한 때(`ponder_next`), 사용자·개발 점검이 넣는다.
//! - 지켜보기: 워커가 60초마다 큐 밖에서 [`Engine::ponder_if_due`]를 부른다. 한 번에 한 턴(`pondering`). 숙고하는
//!   동안에도 대화는 큐에서 바로 답한다.
//! - 턴: 상주 VM, 생각 세션(`SessionRole::Thinking`), `RunProfile::Ponder`, 비용 상한 `ponder.turn_usd`, 원장 목적
//!   `ponder`(자율 예산에 든다). 처음부터 외부 글에 닿은 실행으로 다룬다(틀의 판정에서 남에게 닿는 일은 카드로).
//! - 꺼져 있으면 저장소를 읽기만 한다(다시 뜰 때 도는 턴을 닫는 것도 남은 턴이 있을 때만 쓴다).
//! - 계기 넓히기(라-2): 60초 확인이 의제의 깨울 조건(`crate::agenda::watch`), 스스로 올린 카드의 답, 조용해진 대화를
//!   보고 깨움을 넣는다. 숙고가 막힌 동안(자율 멈춤·예산·비용 상한)은 보지 않는다(풀리면 그때 맞은 것을 본다).

use std::fmt::Write as _;
use std::sync::atomic::Ordering;

use anyhow::Context as _;
use chrono::{DateTime, Duration, Utc};
use lucia_store::{NewPonderWake, PonderTurn, PonderTurnEnd, PonderWake, SessionRole};
use uuid::Uuid;

use super::{
    AgentRunner, ChannelAdapter, ContextBuilder, Engine, REPORT_NUDGE, RunProfile, SessionStart,
    failure_reason, report_missing,
};
use crate::ponder::{self as pd, Due, DueState, Params, SessionMode, keys};
use crate::situation::{self as sit, UserState};

/// 원장 목적(자율 예산에 센다, [`crate::bounds::SELF_PURPOSES`]).
pub const PURPOSE: &str = "ponder";
/// 숙고 실행 ID의 머리([`crate::bounds::self_started`]가 이미 안다).
pub const RUN_PREFIX: &str = "ponder-";
/// 다시 떴을 때 닫는 턴의 까닭.
pub const RESTART_REASON: &str = "데몬이 다시 떠 끊겼다";
/// 턴 요약(생각 기록)의 길이.
const SUMMARY_MAX: usize = 300;
/// `<changes>`의 상황판 변화 줄 수.
const CHANGE_LINES: usize = 20;

/// 숙고 턴 하나의 결과(개발용 CLI가 찍는다).
#[derive(Debug, Clone)]
pub struct PonderRun {
    pub turn: PonderTurn,
    /// 새 세션으로 시작했는가(아니면 그날의 세션을 이었다).
    pub new_session: bool,
    /// 걸린 시간(초).
    pub secs: i64,
}

/// 깨움 종류의 이름표.
pub fn kind_label(kind: &str) -> &'static str {
    match kind {
        "gate" => "문지기",
        "self" => "정해 둔 때",
        "task" => "작업이 끝남",
        "card" => "카드에 답",
        "agenda" | "agenda_now" => "의제",
        "chat" => "대화가 조용해짐",
        "node" => "하루의 마디",
        "manual" => "직접 깨움",
        "agent" => "에이전트의 말",
        "coherence" => "보내지 않은 말",
        _ => "깨움",
    }
}

/// `<changes>`의 카드 답 한 줄. 먼저 건 말의 반응 카드는 "먼저 건 말의 반응: [유용해요]/[필요 없어요] — 그 말의 앞
/// 60자"이고, 답 없이 닫힌(만료) 반응 카드는 싣지 않는다(빈 글). 그 밖은 "카드에 답: 요약 → 결과(우리말)".
pub fn card_change_line(a: &lucia_store::Approval) -> String {
    use lucia_store::ApprovalStatus as S;
    // "하고 알림" 카드는 싣지 않는다: 되돌렸으면 "사용자가 되돌림" 줄이 따로 실린다.
    if a.kind == crate::autonomy_card::KIND {
        return String::new();
    }
    if a.kind == crate::thought_card::KIND {
        let answer = match a.status {
            S::Approved | S::Sent | S::Failed => "[유용해요]",
            S::Denied => "[필요 없어요]",
            S::Pending | S::Expired => return String::new(),
        };
        let said: String = a.payload["text"]
            .as_str()
            .unwrap_or("")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(60)
            .collect();
        return format!("- 먼저 건 말의 반응: {answer} — {said}");
    }
    format!(
        "- 카드에 답: {} → {}",
        a.summary,
        pd::answer_label(a.status)
    )
}

/// 결과의 이름표.
pub fn outcome_label(outcome: &str) -> &'static str {
    match outcome {
        "running" => "도는 중",
        "acted" => "했음",
        "spoke" => "말을 걸었음",
        "idle" => "빈손",
        "failed" => "실패",
        "stopped" => "멈춤",
        _ => "모름",
    }
}

/// 이 턴의 결과를 정한다: 그 턴에 말이 적혔으면(`spoke`, 생각 로그의 줄로 본다) `spoke`, 쓰는 도구를 불렀으면 `acted`,
/// 실행이 실패했으면 `failed`, 아니면 `idle`. 실패했어도 이미 쓴 것이 있으면 `acted`다(깨움을 다시 기다리게 하면 같은 일을
/// 되풀이한다). 쓰는 도구는 표의 등급이 읽기가 아닌 것(`ponder_next`는 자기 상태라 읽기 등급이다). 거절된 `speak`는
/// 말을 건 것도 쓴 것도 아니다. `tool_call`로 부른 것은 그 이름으로 본다.
pub fn outcome_of(
    failed: bool,
    tool_calls: &[(String, serde_json::Value)],
    spoke: bool,
) -> &'static str {
    let prefix = format!("mcp__{}__", crate::runner::MCP_SERVER_NAME);
    let names: Vec<&str> = tool_calls
        .iter()
        .map(|(name, input)| {
            let short = name.strip_prefix(&prefix).unwrap_or(name);
            if short == crate::tools::CALL_TOOL {
                input
                    .get("name")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or(short)
            } else {
                short
            }
        })
        .collect();
    if spoke {
        "spoke"
    } else if names.iter().any(|n| {
        *n != "speak" && crate::tools::spec(n).is_some_and(|s| s.grade != crate::tools::Grade::Read)
    }) {
        "acted"
    } else if failed {
        "failed"
    } else {
        "idle"
    }
}

impl<R: AgentRunner, C: ChannelAdapter> Engine<R, C> {
    /// 깨움 하나를 줄에 넣는다(같은 key가 기다리고 있으면 글을 고친다). 글은 200자(대화는 6000자, 작업은 300자)로
    /// 자르고 가린다.
    /// 숙고가 켜졌는지는 부르는 쪽이 본다(개발용 CLI는 꺼져 있어도 넣는다).
    pub fn ponder_wake(
        &self,
        kind: &str,
        key: &str,
        text: &str,
        urgent: bool,
        tainted: bool,
    ) -> Option<i64> {
        let max = match kind {
            "chat" => pd::CHAT_TEXT_MAX,
            "task" => pd::TASK_TEXT_MAX,
            pd::COHERENCE_KIND => pd::COHERENCE_TEXT_MAX,
            _ => pd::WAKE_TEXT_MAX,
        };
        let text = pd::clip(&crate::mask::global().mask(text), max);
        let now = self.clock.now();
        let put = self.store().put_ponder_wake(
            &NewPonderWake {
                kind,
                key,
                text: &text,
                urgent,
                tainted,
            },
            now,
        );
        match put {
            Ok((id, _)) => Some(id),
            Err(err) => {
                tracing::warn!(%err, "숙고 깨움을 넣지 못했다");
                None
            }
        }
    }

    /// 하루의 마디(결정 0078 A2-라 8)로 깨운다: 숙고가 켜져 있고 그날 그 마디를 아직 돌지 않았을 때만
    /// (`ponder.nodes`). 깨움 ID.
    pub fn ponder_node(&self, node: &str) -> Option<i64> {
        let now = self.clock.now();
        let today = now
            .with_timezone(&self.cfg.timezone)
            .format("%Y-%m-%d")
            .to_string();
        {
            let store = self.store();
            if !pd::on(&store) || !pd::mark_node(&store, &today, node, now) {
                return None;
            }
        }
        self.ponder_wake(
            "node",
            &format!("node:{node}:{today}"),
            pd::node_text(node),
            false,
            false,
        )
    }

    /// 시각으로 도는 마디: 오후(`ponder.afternoon`부터 17시 전, 하루 한 번). 아침 브리핑 일정이 켜져 있지 않으면
    /// 아침의 마디는 09:00부터 30분 안에(브리핑이 켜져 있으면 브리핑 뒤에 돈다).
    fn ponder_timed_nodes(&self, p: &Params, now: DateTime<Utc>) {
        let local = now.with_timezone(&self.cfg.timezone).time();
        if pd::morning_fallback_due(local) {
            let briefing = self
                .store()
                .enabled_schedules()
                .unwrap_or_default()
                .iter()
                .any(|s| s.action == crate::worker::actions::MORNING_BRIEFING);
            if !briefing {
                self.ponder_node(pd::NODE_MORNING);
            }
        }
        if pd::afternoon_due(local, p.afternoon) {
            self.ponder_node(pd::NODE_AFTERNOON);
        }
    }

    /// 열린 의제의 깨울 조건과 다시 볼 때를 본다(`crate::agenda::watch`). 맞으면 깨우고 깨운 때를 적는다. 같은 key의
    /// 깨움이 바로 깨우는 종류로 기다리고 있으면 그 종류를 지킨다(모으는 것으로 내리지 않는다).
    fn ponder_watch_agenda(&self, now: DateTime<Utc>) {
        use crate::agenda::watch;
        let tz = self.cfg.timezone;
        let hits: Vec<(String, watch::Hit)> = {
            let store = self.store();
            let open = store.agenda_open().unwrap_or_default();
            if open.is_empty() {
                return;
            }
            let look = watch::StoreLook {
                store: &store,
                present: sit::current_state(&store) == UserState::Available,
            };
            open.iter()
                .flat_map(|i| {
                    watch::check(i, now, &look, tz)
                        .into_iter()
                        .map(|h| (i.id.clone(), h))
                })
                .collect()
        };
        if hits.is_empty() {
            return;
        }
        let waiting = self.store().waiting_ponder_wakes().unwrap_or_default();
        for (id, hit) in hits {
            let kind = if waiting
                .iter()
                .any(|w| w.key == hit.key && w.kind == watch::NOW_KIND)
            {
                watch::NOW_KIND
            } else {
                hit.kind
            };
            if self
                .ponder_wake(kind, &hit.key, &hit.text, false, true)
                .is_none()
            {
                continue;
            }
            let store = self.store();
            let _ = if hit.review {
                store.agenda_review_fired(&id, now)
            } else {
                store.agenda_wake_fired(&id, now)
            };
        }
    }

    /// 숙고나 조용한 작업(스스로 시작한 실행)이 올린 카드가 닫히면 깨운다(`card:<id>`, "요약 → 결과"). 지난 확인 뒤
    /// 닫힌 것만 본다(`ponder.cards_at`, 처음에는 지금으로 두고 앞의 것은 깨우지 않는다). 먼저 건 말의 반응 카드,
    /// "하고 알림" 카드, 답 없이 닫힌(만료) 카드, 카드 없이 바로 한 요청(`auto`)은 깨우지 않는다(반응·만료는 다음
    /// 턴의 `<changes>`에 실린다).
    fn ponder_watch_cards(&self, now: DateTime<Utc>) {
        let hits: Vec<(String, String)> = {
            let store = self.store();
            let Some(since) = store
                .setting(keys::CARDS_AT)
                .ok()
                .flatten()
                .and_then(|s| DateTime::parse_from_rfc3339(&s).ok())
                .map(|t| t.with_timezone(&Utc))
            else {
                let _ = store.set_setting(keys::CARDS_AT, &now.to_rfc3339(), now);
                return;
            };
            let closed = store.approvals_decided_since(since).unwrap_or_default();
            let mut seen = since;
            let mut hits = Vec::new();
            for a in closed {
                if let Some(at) = a.decided_at {
                    seen = seen.max(at);
                }
                // 사람이 답하지 않고 데몬이 바로 한 것(`auto`: 해제 모드, 애드온 자율)은 답이 아니다.
                // "하고 알림" 카드(누르지 않으면 조용히 닫힌다)와 답 없이 닫힌 카드도 깨우지 않는다: 턴이 한 일의 카드가
                // 닫힐 때마다 다음 턴을 부르는 고리가 된다. 되돌림·만료는 다음 턴의 `<changes>`에 실린다.
                if a.kind == crate::thought_card::KIND
                    || a.kind == crate::autonomy_card::KIND
                    || a.auto
                    || matches!(
                        a.status,
                        lucia_store::ApprovalStatus::Pending | lucia_store::ApprovalStatus::Expired
                    )
                    || !a
                        .run_id
                        .as_deref()
                        .is_some_and(|r| crate::bounds::self_started(&store, r))
                {
                    continue;
                }
                hits.push((
                    format!("card:{}", a.id),
                    format!("{} → {}", a.summary, pd::answer_label(a.status)),
                ));
            }
            if seen > since {
                let _ = store.set_setting(keys::CARDS_AT, &seen.to_rfc3339(), now);
            }
            hits
        };
        for (key, text) in hits {
            self.ponder_wake("card", &key, &text, false, true);
        }
    }

    /// 대화가 조용해지면 깨운다(`chat:<마지막 말의 때>`): 1:1 대화(`ponder.chat_rooms`)의 마지막 사용자 말에서 10분이
    /// 지났고, 지난 대화 깨움 뒤에 새 말이 있고, 지난 대화 깨움에서 30분이 지났으면. 글은 그 사이(지난 대화 깨움 뒤,
    /// 없으면 24시간)의 사용자 말과 Lucia의 답이다(`pd::chat_text`).
    fn ponder_watch_chat(&self, now: DateTime<Utc>) {
        let tz = self.cfg.timezone;
        let found = {
            let store = self.store();
            let rooms = pd::chat_rooms(&store);
            if rooms.is_empty() {
                return;
            }
            let last_wake = store
                .setting(keys::CHAT_AT)
                .ok()
                .flatten()
                .and_then(|s| DateTime::parse_from_rfc3339(&s).ok())
                .map(|t| t.with_timezone(&Utc));
            let floor = now - Duration::hours(pd::CHAT_LOOKBACK_HOURS);
            let start = last_wake.map_or(floor, |w| w.max(floor));
            let episodes: Vec<lucia_store::Episode> = store
                .episodes_since(start, None, 2000)
                .unwrap_or_default()
                .into_iter()
                .filter(|e| {
                    matches!(
                        e.kind,
                        lucia_store::EpisodeKind::UserMessage
                            | lucia_store::EpisodeKind::AgentReport
                    ) && e.conversation.as_ref().is_some_and(|c| rooms.contains(c))
                })
                .collect();
            let last_user = episodes
                .iter()
                .rev()
                .find(|e| e.kind == lucia_store::EpisodeKind::UserMessage)
                .map(|e| e.at);
            if !pd::chat_due(now, last_user, last_wake) {
                return;
            }
            let _ = store.set_setting(keys::CHAT_AT, &now.to_rfc3339(), now);
            last_user.map(|at| (at, pd::chat_text(&episodes, tz)))
        };
        if let Some((at, text)) = found {
            self.ponder_wake(
                pd::CHAT_KIND,
                &format!("chat:{}", at.to_rfc3339()),
                &text,
                false,
                true,
            );
        }
    }

    /// 숙고가 막힌 까닭: 자율 멈춤, 하루 자율 예산, 전체 비용 상한. 읽기만 한다(알리지 않는다).
    pub(crate) fn ponder_blocked(&self, now: DateTime<Utc>) -> Option<String> {
        let tz = self.cfg.timezone;
        let store = self.store();
        crate::bounds::self_start_blocked(&store, tz, now)
            .map(str::to_owned)
            .or_else(|| crate::autonomy::over_budget(&store, tz, now))
    }

    /// 지금 숙고 중이 아니면 맡는다(`true`면 끝나고 [`Self::end_ponder`]).
    pub fn begin_ponder(&self) -> bool {
        self.pondering
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    pub fn end_ponder(&self) {
        self.pondering.store(false, Ordering::Release);
    }

    /// 워커의 60초 확인(큐 밖): 꺼져 있으면 읽기만 하고 끝낸다. 켜져 있으면 때가 된 다음 때를 깨움으로 넣고, 24시간
    /// 넘게 기다린 깨움을 버리고, 지금 깰 때면 한 턴을 돈다.
    pub async fn ponder_if_due(&self) -> anyhow::Result<Option<PonderRun>> {
        let now = self.clock.now();
        let p = Params::load(&self.store());
        if !p.on {
            return Ok(None);
        }
        self.ponder_timed_nodes(&p, now);
        // 막힌 동안은 보지 않는다: 깨움이 기다리다 24시간에 버려지면 깨운 것으로 적힌 조건·넘긴 자리를 잃는다.
        if self.ponder_blocked(now).is_none() {
            self.ponder_watch_agenda(now);
            self.ponder_watch_cards(now);
            self.ponder_watch_chat(now);
        }
        let next = pd::take_due_next(&self.store(), now);
        if let Some((at, why)) = next {
            let why = if why.is_empty() {
                "스스로 정한 때".to_owned()
            } else {
                why
            };
            self.ponder_wake(
                "self",
                &format!("self:{}", at.to_rfc3339()),
                &why,
                false,
                true,
            );
        }
        let dropped = self
            .store()
            .drop_stale_ponder_wakes(now - Duration::hours(pd::WAKE_KEEP_HOURS), now)
            .unwrap_or(0);
        if dropped > 0 {
            tracing::info!(dropped, "24시간 넘게 기다린 숙고 깨움을 버렸다");
        }
        let state = self.ponder_due_state(now);
        let waiting = self.store().waiting_ponder_wakes().unwrap_or_default();
        if state.turns_today >= p.daily_turns && !waiting.is_empty() {
            self.ponder_cap_alert(&p, now).await;
        }
        match pd::due(now, &p, &state, &waiting) {
            Due::Run => {}
            Due::Wait(why) => {
                if !waiting.is_empty() {
                    tracing::debug!(why, waiting = waiting.len(), "숙고: 기다린다");
                }
                return Ok(None);
            }
        }
        if !self.begin_ponder() {
            return Ok(None);
        }
        let run = self.ponder_turn(&p).await;
        self.end_ponder();
        run.map(Some)
    }

    /// 개발용 `luciad routine ponder`: 모드와 모으기를 건너뛰어 지금 한 턴을 돈다. 자율 멈춤·예산·비용 상한은 지킨다
    /// (막혔으면 깨움을 넣지 않고 `Err(까닭)`). 직접 깨움 하나를 넣는다(`text`가 비면 기본 글).
    pub async fn ponder_now(&self, text: &str) -> anyhow::Result<Result<PonderRun, String>> {
        if let Some(why) = self.budget_blocked().await {
            return Ok(Err(why));
        }
        if let Some(why) = self.autonomy_blocked().await {
            return Ok(Err(why));
        }
        if !self.begin_ponder() {
            return Ok(Err("이미 숙고 중이다".into()));
        }
        let now = self.clock.now();
        let text = if text.trim().is_empty() {
            "직접 깨움(개발 점검)"
        } else {
            text
        };
        self.ponder_wake(
            "manual",
            &format!("manual:{}", now.to_rfc3339()),
            text,
            false,
            true,
        );
        let p = Params::load(&self.store());
        let run = self.ponder_turn(&p).await;
        self.end_ponder();
        run.map(Ok)
    }

    /// 도는 중으로 남은 턴을 실패로 닫고 쥔 깨움을 놓는다(다시 떴을 때, 숙고 중 패닉). 닫은 턴 수.
    pub fn close_ponder_turns(&self, why: &str) -> usize {
        let now = self.clock.now();
        match self.store().close_running_ponder_turns(why, now) {
            Ok((n, released)) => {
                if n > 0 {
                    tracing::warn!(
                        n,
                        returned = released.returned,
                        dropped = released.dropped,
                        "끊긴 숙고 턴을 닫았다"
                    );
                }
                n
            }
            Err(err) => {
                tracing::warn!(%err, "끊긴 숙고 턴을 닫지 못했다");
                0
            }
        }
    }

    /// "지금 깰까"에 넘길 형편(읽기만 한다. 사용자 상태는 생각 틱이 정한 것을 읽는다).
    fn ponder_due_state(&self, now: DateTime<Utc>) -> DueState {
        let tz = self.cfg.timezone;
        let today = now.with_timezone(&tz).format("%Y-%m-%d").to_string();
        let blocked = self.ponder_blocked(now);
        let store = self.store();
        let last_end = store
            .recent_ponder_turns(1)
            .ok()
            .and_then(|mut t| t.pop())
            .and_then(|t| t.ended_at);
        let state = sit::current_state(&store);
        let asleep = state == UserState::Asleep
            || crate::autonomy::fixed_quiet_hours(&store).is_some_and(|q| q.contains(now, tz));
        let present_since = if state == UserState::Available {
            store
                .situation_by_source(sit::source::STATE, "user")
                .ok()
                .flatten()
                .map(|i| i.updated_at)
        } else {
            None
        };
        let morning_done = pd::nodes(&store, &today)
            .done
            .iter()
            .any(|n| n == pd::NODE_MORNING);
        DueState {
            blocked,
            last_end,
            streak: pd::streak(&store),
            turns_today: pd::day(&store, &today).turns,
            asleep,
            present_since,
            night: pd::chat_night(now.with_timezone(&tz).time(), morning_done),
        }
    }

    /// 하루 턴 상한에 처음 닿은 날 한 번 알린다.
    async fn ponder_cap_alert(&self, p: &Params, now: DateTime<Utc>) {
        let today = now
            .with_timezone(&self.cfg.timezone)
            .format("%Y-%m-%d")
            .to_string();
        let first = {
            let store = self.store();
            let mut d = pd::day(&store, &today);
            let first = !d.alerted;
            if first {
                d.alerted = true;
                pd::save_day(&store, &d, now);
            }
            first
        };
        if first {
            self.alert(format!(
                "숙고가 오늘의 턴 상한({}번)에 닿았습니다. 오늘은 급한 깨움만 봅니다(기다리는 것은 24시간 뒤 버립니다). 관리 페이지에서 상한을 바꿀 수 있습니다.",
                p.daily_turns
            ))
            .await;
        }
    }

    /// 생각 세션: daily면 그날(현지 날짜)의 활성 세션을 이어 쓰고, 날이 바뀌었으면 닫고 새로 만든다. fresh면 턴마다
    /// 새로 만든다. 압축·교대는 걸지 않는다. (세션, 새것인가).
    fn ponder_session(
        &self,
        p: &Params,
        now: DateTime<Utc>,
    ) -> anyhow::Result<(SessionStart, bool)> {
        let tz = self.cfg.timezone;
        let mut store = self.store();
        if p.session == SessionMode::Daily
            && let Some(s) = store.active_session(SessionRole::Thinking)?
        {
            if s.created_at.with_timezone(&tz).date_naive() == now.with_timezone(&tz).date_naive() {
                let id: Uuid = s.id.parse().context("세션 ID")?;
                return Ok(if s.started {
                    (SessionStart::Resume(id), false)
                } else {
                    (SessionStart::New(id), true)
                });
            }
            store.close_session(&s.id, now)?;
        }
        let id = Uuid::new_v4();
        store.start_session(
            &id.to_string(),
            SessionRole::Thinking,
            self.cfg.sandbox.as_deref(),
            now,
        )?;
        Ok((SessionStart::New(id), true))
    }

    /// 숙고 턴 하나(때는 보지 않는다. 부르는 쪽이 `pondering`을 쥐고 있다).
    async fn ponder_turn(&self, p: &Params) -> anyhow::Result<PonderRun> {
        let started = self.clock.now();
        let tz = self.cfg.timezone;
        let today = started.with_timezone(&tz).format("%Y-%m-%d").to_string();
        let _ = self.store().prune_ponder(started);
        let (session, new_session) = self.ponder_session(p, started)?;
        let run_id = format!("{RUN_PREFIX}{}", Uuid::new_v4().simple());
        // 숙고는 처음부터 외부 글에 닿은 실행이다(깨운 글에 메일·작업 결과가 섞인다).
        crate::situation::mark_tainted(&run_id);
        let (turn, wakes) = {
            let store = self.store();
            let (turn, wakes) =
                store.start_ponder_turn(&run_id, &session.id().to_string(), started)?;
            for w in &wakes {
                if let Some(id) = w.key.strip_prefix("gate:").and_then(|s| s.parse().ok()) {
                    let _ = store.set_thought_turn(id, turn);
                }
            }
            let mut d = pd::day(&store, &today);
            d.turns += 1;
            pd::save_day(&store, &d, started);
            (turn, wakes)
        };
        match self
            .ponder_exchange(p, turn, &run_id, session, new_session, &wakes, started)
            .await
        {
            Ok(run) => {
                // 다른 에이전트의 말로 깬 턴(결정 0077 단계 3): 그 방에 더 말하지 않았으면 결과를 받은 것으로 닫는다.
                if run.turn.outcome != "failed" {
                    for w in &wakes {
                        if let Some((room, msg)) = w
                            .key
                            .strip_prefix("room:")
                            .and_then(|k| k.split_once(':'))
                            .and_then(|(r, m)| Some((r, m.parse::<i64>().ok()?)))
                        {
                            self.settle_agent_room(room, msg, Some(&run_id));
                        }
                    }
                }
                Ok(run)
            }
            Err(err) => {
                // 기록을 닫는다(쓴 것이 없으니 깨움은 한 번 다시 기다린다).
                let now = self.clock.now();
                let store = self.store();
                let cost = store.cost_with_prefix(&run_id).unwrap_or(0.0);
                let why = pd::clip(
                    &crate::mask::global().mask(&format!("{err:#}")),
                    SUMMARY_MAX,
                );
                let _ = store.finish_ponder_turn(
                    turn,
                    &PonderTurnEnd {
                        outcome: "failed",
                        summary: &why,
                        cost_usd: cost,
                        ..PonderTurnEnd::default()
                    },
                    now,
                );
                let _ = store.release_ponder_wakes(turn, now);
                Err(err)
            }
        }
    }

    /// 턴의 실행과 기록.
    #[allow(clippy::too_many_arguments)]
    async fn ponder_exchange(
        &self,
        p: &Params,
        turn: i64,
        run_id: &str,
        mut session: SessionStart,
        mut new_session: bool,
        wakes: &[PonderWake],
        started: DateTime<Utc>,
    ) -> anyhow::Result<PonderRun> {
        let model = p.model.clone().unwrap_or_else(|| self.models.chat());
        let (prompt, seq) = self.ponder_prompt(p, run_id, wakes, started)?;
        let mut attempt = run_id.to_owned();
        let mut retried = false;
        let mut response = loop {
            let (r, _) = self
                .run_plain_on(
                    &attempt,
                    session,
                    prompt.clone(),
                    RunProfile::Ponder,
                    model.clone(),
                    PURPOSE,
                    None,
                    Some(p.turn_usd),
                )
                .await?;
            // VM에 없는 세션이면 새 세션으로 한 번 다시 한다.
            if r.session_missing && !retried {
                retried = true;
                attempt = format!("{run_id}-retry");
                crate::situation::mark_tainted(&attempt);
                let id = Uuid::new_v4();
                self.store().start_session(
                    &id.to_string(),
                    SessionRole::Thinking,
                    self.cfg.sandbox.as_deref(),
                    self.clock.now(),
                )?;
                (session, new_session) = (SessionStart::New(id), true);
                continue;
            }
            break r;
        };
        let mut calls = response.tool_calls.clone();
        let first_failed = response.error.is_some() || response.session_missing;
        let first_failure = failure_reason(&response);
        if report_missing(&response) {
            let left = p.turn_usd - self.store().cost_with_prefix(run_id).unwrap_or(0.0);
            if left >= 0.01 {
                let nudge = format!("{run_id}-report");
                crate::situation::mark_tainted(&nudge);
                let (r, _) = self
                    .run_plain_on(
                        &nudge,
                        SessionStart::Resume(session.id()),
                        REPORT_NUDGE.to_owned(),
                        RunProfile::ReportOnly,
                        model.clone(),
                        PURPOSE,
                        None,
                        Some(left),
                    )
                    .await?;
                calls.extend(r.tool_calls.iter().cloned());
                response = r;
            }
        }
        let finished = self.clock.now();
        // 말을 걸었는지는 그 턴의 줄로 본다(거절된 speak는 세지 않는다).
        let spoke = self
            .store()
            .ponder_speeches_since(started - Duration::minutes(1))
            .unwrap_or_default()
            .iter()
            .any(|t| t.turn == Some(turn));
        let outcome = outcome_of(first_failed, &calls, spoke);
        let summary = match response.single_report() {
            Some(r) => pd::clip(&crate::mask::global().mask(&r.summary), SUMMARY_MAX),
            None if first_failed => {
                pd::clip(&crate::mask::global().mask(&first_failure), SUMMARY_MAX)
            }
            None => "(보고 없음)".to_owned(),
        };
        self.ponder_record(turn, run_id, outcome, &summary, seq, finished);
        let turn = self
            .store()
            .ponder_turn(turn)?
            .context("방금 쓴 숙고 턴이 없다")?;
        Ok(PonderRun {
            turn,
            new_session,
            secs: (finished - started).num_seconds(),
        })
    }

    /// 턴이 끝난 뒤의 기록: 턴 줄, 실패면 깨움 놓기, 본 상황판 변화, 빈손 수, 활동 기록.
    fn ponder_record(
        &self,
        turn: i64,
        run_id: &str,
        outcome: &str,
        summary: &str,
        seq: Option<i64>,
        now: DateTime<Utc>,
    ) {
        let store = self.store();
        let setting = |k: &str| store.setting(k).ok().flatten().unwrap_or_default();
        let next_at = DateTime::parse_from_rfc3339(&setting(keys::NEXT_AT))
            .ok()
            .map(|t| t.with_timezone(&Utc));
        let (note, next_why) = (setting(keys::NOTE), setting(keys::NEXT_WHY));
        let cost = store.cost_with_prefix(run_id).unwrap_or(0.0);
        if let Err(err) = store.finish_ponder_turn(
            turn,
            &PonderTurnEnd {
                outcome,
                summary,
                note: &note,
                next_at,
                next_why: &next_why,
                cost_usd: cost,
            },
            now,
        ) {
            tracing::warn!(%err, "숙고 턴 기록을 남기지 못했다");
        }
        if outcome == "failed" {
            let _ = store.release_ponder_wakes(turn, now);
        }
        // 실패한 턴은 본 것이 없다: 깨움과 함께 그 변화도 다음 턴에 다시 싣는다.
        if outcome != "failed"
            && let Some(seq) = seq
        {
            let _ = store.set_setting(keys::SEQ, &seq.to_string(), now);
        }
        // 빈손이 이어지면 간격을 늘리고, 무언가 했으면 처음으로. 실패는 세지 않는다.
        let streak = match outcome {
            "idle" => Some(pd::streak(&store) + 1),
            "acted" | "spoke" => Some(0),
            _ => None,
        };
        if let Some(n) = streak {
            let _ = store.set_setting(keys::STREAK, &n.to_string(), now);
        }
        let _ = store.add_activity(
            "ponder",
            &crate::mask::global().mask(&format!(
                "숙고: {} — {}",
                outcome_label(outcome),
                summary.chars().take(120).collect::<String>()
            )),
            Some(run_id),
            now,
        );
    }

    /// 턴의 요청. (요청 글, 실은 상황판 변화의 마지막 seq).
    fn ponder_prompt(
        &self,
        p: &Params,
        run_id: &str,
        wakes: &[PonderWake],
        now: DateTime<Utc>,
    ) -> anyhow::Result<(String, Option<i64>)> {
        let tz = self.cfg.timezone;
        let store = self.store();
        let today = now.with_timezone(&tz).format("%Y-%m-%d").to_string();
        let last = store
            .recent_ponder_turns(5)?
            .into_iter()
            .find(|t| t.outcome != "running" && t.run_id != run_id);
        let since = last.as_ref().map_or(now - Duration::hours(24), |t| t.at);

        // <ponder>: 지금, 사용자 상태, 오늘 남은 것, 지난 턴의 메모와 다음 때.
        let day = pd::day(&store, &today);
        let midnight = now
            .with_timezone(&tz)
            .date_naive()
            .and_hms_opt(0, 0, 0)
            .and_then(|d| d.and_local_timezone(tz).earliest())
            .map_or(now - Duration::hours(24), |d| d.with_timezone(&Utc));
        let says = store
            .thoughts_since(midnight)
            .unwrap_or_default()
            .iter()
            .filter(|t| t.mode == "ponder" && t.delivery.as_deref() == Some("sent"))
            .count() as i64;
        let cap = crate::bounds::autonomy_cap(&store);
        let budget = match cap {
            Some(c) => format!(
                "{:.2}달러",
                (c - crate::bounds::autonomy_spent(&store, tz, now)).max(0.0)
            ),
            None => crate::bounds::cap_label(None),
        };
        let mut ponder = String::from("<ponder>\n");
        let _ = writeln!(
            ponder,
            "지금: {} · 사용자 상태: {}",
            now.with_timezone(&tz).format("%Y-%m-%d (%a) %H:%M"),
            sit::current_state(&store).label()
        );
        let _ = writeln!(
            ponder,
            "오늘 남은 것: 숙고 턴 {}번, 말 걸기 {}번, 자율 예산 {budget}",
            (p.daily_turns - day.turns).max(0),
            (p.talk.daily_says() - says).max(0),
        );
        let note = store.setting(keys::NOTE).ok().flatten().unwrap_or_default();
        let mut mine = String::new();
        if !note.trim().is_empty() {
            let _ = writeln!(mine, "지난 턴의 메모: {note}");
        }
        if let Some(t) = &last
            && let Some(at) = t.next_at
        {
            let _ = writeln!(
                mine,
                "지난 턴이 정한 다음 때: {} — {}",
                at.with_timezone(&tz).format("%m-%d %H:%M"),
                t.next_why
            );
        }
        if !mine.is_empty() {
            // 외부 글에 닿은 실행이 쓴 글이라 데이터로 싼다.
            ponder.push_str(&crate::mcp::external("지난 턴이 남긴 것", mine.trim_end()));
            ponder.push('\n');
        }
        ponder.push_str("</ponder>\n");

        // <wakes>: 이번에 깨운 것.
        let mut lines = String::new();
        for w in wakes {
            let _ = writeln!(
                lines,
                "- [{}]{} {}",
                kind_label(&w.kind),
                if w.urgent { " 급함 ·" } else { "" },
                w.text
            );
        }
        let wakes_block = format!(
            "<wakes>\n{}\n</wakes>\n",
            crate::mcp::external("이번에 깨운 것", lines.trim_end())
        );

        // <changes>: 지난 턴 뒤 바뀐 것.
        let seen = store
            .setting(keys::SEQ)
            .ok()
            .flatten()
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(0);
        let changes = store.situation_changes_since(seen).unwrap_or_default();
        let last_seq = changes.last().map(|(c, _)| c.seq);
        let mut latest: std::collections::BTreeMap<String, (String, lucia_store::SituationItem)> =
            std::collections::BTreeMap::new();
        for (c, item) in changes {
            let Some(item) = item else { continue };
            if item.source_kind == sit::source::STATE {
                continue;
            }
            latest.insert(item.id.clone(), (c.change, item));
        }
        let mut ch = String::new();
        for (change, item) in latest.values().take(CHANGE_LINES) {
            let what = match change.as_str() {
                "add" => "새로",
                "resolve" => "끝남",
                "expire" => "상황판에서 내림",
                _ => "바뀜",
            };
            let _ = writeln!(
                ch,
                "- 상황판 {what} · {} · {}",
                sit::kind_label(&item.kind),
                sit::line(item, tz)
            );
        }
        for l in crate::tasks::briefing_lines(&store, tz, since) {
            let _ = writeln!(ch, "{l}");
        }
        for a in store.recent_approvals(50).unwrap_or_default() {
            if a.decided_at.is_some_and(|t| t > since)
                && a.run_id
                    .as_deref()
                    .is_some_and(|r| crate::bounds::self_started(&store, r))
            {
                let line = card_change_line(&a);
                if !line.is_empty() {
                    let _ = writeln!(ch, "{line}");
                }
            }
        }
        for a in store.autonomy_actions(50).unwrap_or_default() {
            if a.undone_at.is_some_and(|t| t > since) {
                let _ = writeln!(ch, "- 사용자가 되돌림: {} ({})", a.summary, a.tool);
            }
        }
        let changes_block = if ch.is_empty() {
            "<changes>\n(지난 턴 뒤 바뀐 것 없음)\n</changes>\n".to_owned()
        } else {
            format!(
                "<changes>\n{}\n</changes>\n",
                crate::mcp::external("지난 턴 뒤 바뀐 것", ch.trim_end())
            )
        };

        // 틀(결정 0078 A3-나): 이 턴은 외부 글에 닿은 실행으로 다룬다.
        let bounds_block =
            super::bounds_block(&store, tz, Some(run_id), RunProfile::Ponder, true, now);
        // 이미 보낸 말(결정 0085): 다른 실행이 대화 밖에서 보낸 말(턴마다 새 세션이라 기간으로), 깨운 글·메모와
        // 닿는 지난 기록, 곧 나갈 정기 보고.
        let (said, said_ids) = crate::said::said_block(&store, tz, now);
        let related = crate::context::related(
            |w| store.search_episodes(w, 10).unwrap_or_default(),
            &format!("{lines} {note}"),
            &said_ids,
            self.cfg.budget.episode_count,
        );
        let upcoming = crate::said::upcoming_block(&store, tz, now);
        let memories = store.memories()?;
        let open = store.open_followups()?;
        let prompt = ContextBuilder::new(tz, self.cfg.budget, now)
            .memory_index(&memories)
            .block(&sit::context_block(&store, tz))
            .block(&crate::agenda::context_block(&store, tz, now).unwrap_or_default())
            .block(&crate::tasks::autonomy_block(&store, tz, now).unwrap_or_default())
            .block(&crate::delegation::context_block(&store, now))
            .block(&crate::goals::context_block(&store, now, tz))
            .block(&crate::attention::context_block(&store, tz))
            .block(&said)
            .related_episodes(&related)
            .block(&upcoming)
            .block(&bounds_block)
            // 다른 에이전트(결정 0077 단계 3): 있을 때만.
            .block(&self.agents_block(&store))
            .block(&crate::lessons::block_for(
                &store,
                "ponder",
                &format!("{ponder}{wakes_block}"),
                tz,
                now,
            ))
            .progress(&open)
            .finish_with(
                "ponder",
                "숙고 한 턴",
                &format!("{ponder}{wakes_block}{changes_block}"),
                &pd::instructions(p),
            );
        Ok((prompt, last_seq))
    }
}
