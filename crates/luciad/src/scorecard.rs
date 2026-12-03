//! 성적표(결정 0079 B3): 지난 평가 뒤의 신호를 사건으로 모은다(모델 없음). 꿈의 평가 단계가 프롬프트의 `<scorecard>`와
//! `<corrections>`로 싣고, 평가 실행이 낸 교훈 연산의 근거 번호를 이것으로 푼다.
//!
//! - 무게: 사람이 준 것(strong), 대화에서 읽은 정정·시스템이 본 것(medium), 결과(weak).
//! - 만료된 카드는 사건이 아니다(무시와 못 봄을 가릴 수 없다). 최근 7일 종류별 건수에만 센다.
//! - 꿈의 되돌리기·보류 적용과 자율 장부의 되돌리기가 사용자 이름으로 쓴 기억의 판은 "사용자가 고친 기억"이 아니다
//!   ([`NOT_BY_HAND`]).
//! - 글은 가리고(`mask`) 200자로 자른다. 프롬프트에 실을 때 꺾쇠를 가린다.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use chrono::{DateTime, Duration, NaiveDate, Utc};
use chrono_tz::Tz;
use lucia_store::{SignalRow, Store};
use serde::{Deserialize, Serialize};

use crate::context::escape;

/// 사건의 무게.
pub mod weight {
    pub const STRONG: &str = "strong";
    pub const MEDIUM: &str = "medium";
    pub const WEAK: &str = "weak";
}

/// 사건 글의 길이 상한(문자).
pub const TEXT_MAX: usize = 200;
/// 프롬프트의 `<scorecard>` 크기 상한(바이트). 넘으면 strong부터 싣고 나머지는 건수로.
pub const BLOCK_BYTES: usize = 6 * 1024;
/// 목적별 하루 비용이 최근 7일 평균의 이 배를 넘고 [`COST_SPIKE_MIN_USD`]를 넘으면 사건.
pub const COST_SPIKE_RATIO: f64 = 2.0;
pub const COST_SPIKE_MIN_USD: f64 = 0.5;
/// 지난 평가가 없으면 이만큼 앞부터 본다(시간).
pub const FIRST_HOURS: i64 = 24;
/// 최근 건수의 기간(일).
pub const COUNT_DAYS: i64 = 7;

/// 사용자 이름으로 적혔지만 사람이 손으로 고친 것이 아닌 기억의 판(까닭의 머리). 꿈 통합의 되돌림·밤 되돌림·보류 적용
/// (`consolidate.rs`: "꿈 통합 되돌림", "꿈 밤 되돌림", "꿈 통합(사용자 확인)")과 자율 장부의 되돌리기(`undo.rs`).
pub const NOT_BY_HAND: &[&str] = &["꿈 ", "자율 장부 되돌림"];

/// 거절해도 따로 세는 카드 종류: 그 거절은 이미 다른 사건이다(먼저 건 말의 반응, 하고 알림의 되돌리기, 작업·목표의
/// [아직], 주간 제안).
const COUNTED_ELSEWHERE: &[&str] = &[
    crate::thought_card::KIND,
    crate::autonomy_card::KIND,
    crate::approvals::KIND_TASK_DONE,
    crate::approvals::KIND_GOAL_DONE,
    crate::reports::SUGGESTION_KIND,
    crate::morning::KIND,
];

/// 사건 하나.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    /// 이 밤 안의 번호(1부터). 평가 실행이 근거로 댄다.
    pub n: usize,
    pub kind: String,
    pub weight: String,
    pub at: DateTime<Utc>,
    /// 한 줄(가림, 200자).
    pub text: String,
    /// 같은 사건을 가리는 열쇠(근거를 두 번 세지 않게).
    pub key: String,
}

/// 성적표.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Scorecard {
    /// 사건(시각 순, 정정은 끝에). 번호가 매겨져 있다.
    pub events: Vec<Event>,
    /// 최근 7일의 종류별 건수(만료된 카드 포함).
    pub counts_7d: BTreeMap<String, usize>,
    pub since: DateTime<Utc>,
    pub until: DateTime<Utc>,
}

/// 사건 종류의 이름.
pub fn kind_label(kind: &str) -> &'static str {
    match kind {
        "thought_label" => "생각의 라벨",
        "ponder_label" => "숙고 턴 평가",
        "notice_rule" => "알림 반응 규칙",
        "card_denied" => "카드 거절",
        "task_not_yet" => "작업 [아직]",
        "autonomy_undone" => "스스로 한 일 되돌림",
        "dream_op_undone" => "꿈 연산 되돌림·버림",
        "memory_user" => "사용자가 고친 기억",
        "suggestion" => "주간 제안의 결과",
        "correction" => "대화 속 정정",
        "blocked" => "막힘 보고",
        "run_failed" => "실패한 실행",
        "routine_failed" => "루틴 실패",
        "cost_spike" => "비용이 크게 는 날",
        "speech_reply" => "먼저 건 말의 답",
        "card_expired" => "만료된 카드",
        "ask_refused" => "묻기 거절",
        "skill_failed" => "스킬 실패",
        "dream_suggestion" => "꿈 제안의 결과",
        _ => "그 밖",
    }
}

fn weight_label(w: &str) -> &'static str {
    match w {
        weight::STRONG => "강",
        weight::MEDIUM => "중",
        _ => "약",
    }
}

/// 가리고 한 줄로 200자.
pub fn clean(text: &str) -> String {
    let one = crate::lessons::one_line(&crate::mask::global().mask(text));
    let mut out: String = one.chars().take(TEXT_MAX).collect();
    if one.chars().count() > TEXT_MAX {
        out.push('…');
    }
    out
}

/// 사용자가 손으로 고친 기억의 판인가(까닭으로 가린다).
pub fn by_hand(reason: &str) -> bool {
    !NOT_BY_HAND.iter().any(|p| reason.starts_with(p))
}

/// 꿈의 실행(통합·평가)이 남긴 장부 줄인가: 그 되돌림은 꿈 연산·교훈 쪽 사건으로 센다.
fn from_dream_run(run: &str) -> bool {
    run.starts_with(crate::consolidate::RUN_PREFIX) || run.starts_with(crate::lessons::RUN_PREFIX)
}

/// 재료 한 줄을 사건으로(종류, 무게, 글). 사건이 아니면 `None`(만료된 카드는 [`counted_kind`]가 따로 센다).
pub fn classify(r: &SignalRow) -> Option<(&'static str, &'static str, String)> {
    use weight::*;
    match r.kind {
        "thought_label" => {
            let what = match r.tag.as_str() {
                "ok" => "좋았음(유용해요)",
                "should_not" => "필요 없었음",
                "should_say" => "말했어야 했음",
                _ => "라벨",
            };
            Some((
                "thought_label",
                STRONG,
                format!("생각·먼저 건 말에 사용자 라벨 '{what}': {}", r.title),
            ))
        }
        "ponder_label" => {
            let what = if r.tag == "good" { "좋음" } else { "나쁨" };
            Some((
                "ponder_label",
                STRONG,
                format!("숙고 턴에 사용자 평가 '{what}': {}", r.title),
            ))
        }
        "notice_rule" => {
            let what = match r.tag.as_str() {
                "useful" => "유용해요",
                "briefing" => "브리핑에만",
                "mute" => "필요 없어요",
                _ => "반응",
            };
            Some((
                "notice_rule",
                STRONG,
                format!("알림에 반응 '{what}'(규칙: {})", r.title),
            ))
        }
        "approval" => {
            let (kind, status) = (r.tag.as_str(), r.detail.as_str());
            if status == "expired" {
                return None;
            }
            if kind == crate::approvals::KIND_TASK_DONE {
                return (status == "denied").then(|| {
                    (
                        "task_not_yet",
                        STRONG,
                        format!("작업 완료 확인에 [아직]: {}", r.title),
                    )
                });
            }
            if kind == crate::reports::SUGGESTION_KIND {
                let what = match status {
                    "denied" => "넘김",
                    "approved" | "sent" => "진행",
                    _ => return None,
                };
                return Some((
                    "suggestion",
                    STRONG,
                    format!("주간 제안을 사용자가 {what}: {}", r.title),
                ));
            }
            if COUNTED_ELSEWHERE.contains(&kind) || status != "denied" {
                return None;
            }
            // 사람 없는 실행이 올린 카드만(대화 중의 카드는 그 자리에서 사람이 판단했다).
            if r.run.is_empty() || r.run.starts_with("chat-") {
                return None;
            }
            Some((
                "card_denied",
                STRONG,
                format!(
                    "{}이(가) 올린 카드를 사용자가 거절: {}",
                    crate::bounds::cause_of(&r.run),
                    r.title
                ),
            ))
        }
        "autonomy_undone" => {
            if from_dream_run(&r.run) || r.tag.starts_with("꿈 밤 되돌리기") {
                return None;
            }
            Some((
                "autonomy_undone",
                STRONG,
                format!(
                    "묻지 않고 한 일을 사용자가 되돌림({}): {}",
                    r.detail, r.title
                ),
            ))
        }
        "dream_op" => {
            let what = if r.tag == "undone" {
                "되돌림"
            } else {
                "버림"
            };
            Some((
                "dream_op_undone",
                STRONG,
                format!("꿈 통합 연산을 사용자가 {what}: {}", r.title),
            ))
        }
        "memory_user" => by_hand(&r.detail).then(|| {
            (
                "memory_user",
                STRONG,
                format!("사용자가 기억 [[{}]]을 직접 고침({})", r.title, r.detail),
            )
        }),
        "blocked" => Some(("blocked", MEDIUM, format!("막힘 보고: {}", r.title))),
        "routine_failed" => Some((
            "routine_failed",
            MEDIUM,
            format!("루틴 {} 실패: {}", r.title, r.detail),
        )),
        "speech" => match r.tag.as_str() {
            "replied" => Some((
                "speech_reply",
                WEAK,
                format!("먼저 건 말에 30분 안에 답이 있었음: {}", r.title),
            )),
            "no_reply" => Some((
                "speech_reply",
                WEAK,
                format!("먼저 건 말에 30분 안에 답이 없었음: {}", r.title),
            )),
            _ => None,
        },
        // 실패한 실행은 목적별로 묶는다([`collect`]).
        _ => None,
    }
}

/// 건수에 넣는 종류(사건이 아닌 만료 카드도 센다).
fn counted_kind(r: &SignalRow) -> Option<&'static str> {
    if r.kind == "approval" && r.detail == "expired" {
        return Some("card_expired");
    }
    if r.kind == "run_failed" {
        return Some("run_failed");
    }
    classify(r).map(|(k, ..)| k)
}

/// 목적별로 묶은 실패한 실행.
fn failed_runs(rows: &[&SignalRow]) -> Vec<(String, &'static str, DateTime<Utc>, String, String)> {
    let mut by: BTreeMap<&str, Vec<&SignalRow>> = BTreeMap::new();
    for r in rows.iter().filter(|r| r.kind == "run_failed") {
        by.entry(r.title.as_str()).or_default().push(r);
    }
    by.into_iter()
        .map(|(purpose, list)| {
            let last = list.last().expect("비지 않은 묶음");
            let errors = list.iter().filter(|r| r.tag == "error").count();
            let silent = list.len() - errors;
            let text = format!(
                "실패한 실행 {purpose} {}번(오류 {errors}·보고 없음 {silent}). 마지막: {}",
                list.len(),
                if last.detail.is_empty() {
                    "-"
                } else {
                    last.detail.as_str()
                }
            );
            (
                format!("fail:{purpose}:{}", last.run),
                weight::MEDIUM,
                last.at,
                text,
                purpose.to_owned(),
            )
        })
        .collect()
}

/// 목적별 하루 비용이 크게 는 날(UTC 날짜). `since`~`until` 안에 끝난 날만 본다.
pub fn cost_spikes(
    spend: &[(String, String, f64)],
    since: DateTime<Utc>,
    until: DateTime<Utc>,
) -> Vec<(String, DateTime<Utc>, String)> {
    let mut by: BTreeMap<(&str, NaiveDate), f64> = BTreeMap::new();
    for (day, purpose, cost) in spend {
        if let Ok(d) = NaiveDate::parse_from_str(day, "%Y-%m-%d") {
            *by.entry((purpose.as_str(), d)).or_default() += cost;
        }
    }
    let mut out = Vec::new();
    for (&(purpose, day), &cost) in &by {
        let Some(end) = day.succ_opt().and_then(|d| d.and_hms_opt(0, 0, 0)) else {
            continue;
        };
        let end = end.and_utc();
        if end <= since || end > until {
            continue;
        }
        let before: f64 = (1..=COUNT_DAYS)
            .filter_map(|k| day.checked_sub_signed(Duration::days(k)))
            .map(|d| by.get(&(purpose, d)).copied().unwrap_or(0.0))
            .sum();
        let avg = before / COUNT_DAYS as f64;
        if cost > COST_SPIKE_MIN_USD && cost > avg * COST_SPIKE_RATIO {
            out.push((
                format!("cost:{day}:{purpose}"),
                end,
                format!("비용이 크게 는 날: {day} {purpose} ${cost:.2}(최근 7일 평균 ${avg:.2})"),
            ));
        }
    }
    out
}

/// 지난 평가 뒤의 묻기 거절(결정 0078 A3, 표 `ask_refusals`): 사건 "묻기 거절: {항목} — {요약}". 사용자가 지운 거절도
/// 사건이다(그때는 거절했다).
pub fn ask_refusals(
    store: &Store,
    since: DateTime<Utc>,
    until: DateTime<Utc>,
) -> Vec<(String, DateTime<Utc>, String)> {
    store
        .ask_refusals_since(since)
        .unwrap_or_default()
        .into_iter()
        .filter(|r| r.at > since && r.at <= until)
        .map(|r| {
            (
                format!("refusal:{}", r.id),
                r.at,
                format!(
                    "묻기 거절: {} — {}",
                    crate::asks::item_label(&r.item),
                    crate::mask::global().mask(&r.summary)
                ),
            )
        })
        .collect()
}

/// 지난 평가의 끝(`dream.evaluated_until`). 없거나 읽지 못하면 `until`의 24시간 전.
pub fn since_of(store: &Store, until: DateTime<Utc>) -> DateTime<Utc> {
    store
        .setting(crate::dream::EVALUATED_UNTIL_KEY)
        .ok()
        .flatten()
        .and_then(|s| s.parse::<DateTime<Utc>>().ok())
        .filter(|t| *t < until)
        .unwrap_or(until - Duration::hours(FIRST_HOURS))
}

/// 성적표를 모은다: `since` 뒤 `until`까지의 사건과 최근 7일 건수. 정정은 `since` 뒤에 시작한 밤(과 `night`)의 일기에서.
pub fn collect(
    store: &Store,
    tz: Tz,
    night: &str,
    since: DateTime<Utc>,
    until: DateTime<Utc>,
) -> Scorecard {
    let _ = tz;
    let from = since.min(until - Duration::days(COUNT_DAYS));
    let rows = store.signal_rows(from, until).unwrap_or_default();
    let week = until - Duration::days(COUNT_DAYS);
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for r in rows.iter().filter(|r| r.at > week) {
        if let Some(k) = counted_kind(r) {
            *counts.entry(k.to_owned()).or_default() += 1;
        }
    }
    let recent: Vec<&SignalRow> = rows.iter().filter(|r| r.at > since).collect();
    // (열쇠, 종류, 무게, 때, 글)
    let mut raw: Vec<(String, &str, &str, DateTime<Utc>, String)> = recent
        .iter()
        .filter_map(|r| classify(r).map(|(k, w, t)| (r.key.clone(), k, w, r.at, t)))
        .collect();
    for (key, w, at, text, _) in failed_runs(&recent) {
        raw.push((key, "run_failed", w, at, text));
    }
    let spend = store
        .spend_by_purpose_day(until - Duration::days(COUNT_DAYS + 2))
        .unwrap_or_default();
    for (key, at, text) in cost_spikes(&spend, since, until) {
        *counts.entry("cost_spike".into()).or_default() += 1;
        raw.push((key, "cost_spike", weight::MEDIUM, at, text));
    }
    for (key, at, text) in ask_refusals(store, since, until) {
        raw.push((key, "ask_refused", weight::STRONG, at, text));
    }
    // 스킬 돌보기와 꿈의 제안(결정 0079 B3-나): 스킬의 실패(중), 지난 평가 뒤에 정해진 제안(사람의 신호, 강).
    for (key, at, text) in crate::skill_care::scorecard_events(store, since, until) {
        *counts.entry("skill_failed".into()).or_default() += 1;
        raw.push((key, "skill_failed", weight::MEDIUM, at, text));
    }
    for (key, at, text) in crate::suggestions::scorecard_events(store, since, until) {
        *counts.entry("dream_suggestion".into()).or_default() += 1;
        raw.push((key, "dream_suggestion", weight::STRONG, at, text));
    }
    raw.sort_by(|a, b| a.3.cmp(&b.3).then_with(|| a.0.cmp(&b.0)));
    // 정정: 지난 평가 뒤에 시작한 밤(평가가 건너뛴 밤의 것도)과 이 밤.
    let mut corrections = Vec::new();
    for d in store.dreams(14).unwrap_or_default().into_iter().rev() {
        if d.started_at <= since && d.night != night {
            continue;
        }
        for (i, line) in d.corrections.iter().enumerate() {
            corrections.push((
                format!("corr:{}:{i}", d.night),
                "correction",
                weight::MEDIUM,
                d.finished_at.unwrap_or(d.started_at),
                format!("정정({}): {line}", d.night),
            ));
        }
    }
    *counts.entry("correction".into()).or_default() += corrections.len();
    raw.extend(corrections);
    let events = raw
        .into_iter()
        .enumerate()
        .map(|(i, (key, kind, w, at, text))| Event {
            n: i + 1,
            kind: kind.to_owned(),
            weight: w.to_owned(),
            at,
            text: clean(&text),
            key,
        })
        .collect();
    counts.retain(|_, n| *n > 0);
    Scorecard {
        events,
        counts_7d: counts,
        since,
        until,
    }
}

impl Scorecard {
    /// 볼 것이 없다: medium 이상의 새 사건이 없다(정정 포함).
    pub fn is_empty(&self) -> bool {
        !self.events.iter().any(|e| e.weight != weight::WEAK)
    }

    /// 무게별 수(강, 중, 약).
    pub fn weights(&self) -> (usize, usize, usize) {
        let c = |w: &str| self.events.iter().filter(|e| e.weight == w).count();
        (c(weight::STRONG), c(weight::MEDIUM), c(weight::WEAK))
    }

    /// 프롬프트의 `<scorecard>`(정정 빼고): [`BLOCK_BYTES`]까지 strong부터 싣고, 못 실은 것은 건수로.
    pub fn text(&self, tz: Tz) -> String {
        let local = |t: DateTime<Utc>| t.with_timezone(&tz).format("%m-%d %H:%M").to_string();
        let list: Vec<&Event> = self
            .events
            .iter()
            .filter(|e| e.kind != "correction")
            .collect();
        let line = |e: &Event| {
            format!(
                "[{}] {} · {} · {} · {}\n",
                e.n,
                weight_label(&e.weight),
                local(e.at),
                kind_label(&e.kind),
                escape(&e.text)
            )
        };
        let mut used = 0;
        let mut shown = std::collections::BTreeSet::new();
        for w in [weight::STRONG, weight::MEDIUM, weight::WEAK] {
            for e in list.iter().filter(|e| e.weight == w) {
                let l = line(e).len();
                if used + l > BLOCK_BYTES {
                    continue;
                }
                used += l;
                shown.insert(e.n);
            }
        }
        let mut out = String::from("<scorecard>\n");
        let (s, m, w) = (
            list.iter().filter(|e| e.weight == weight::STRONG).count(),
            list.iter().filter(|e| e.weight == weight::MEDIUM).count(),
            list.iter().filter(|e| e.weight == weight::WEAK).count(),
        );
        let _ = writeln!(
            out,
            "지난 평가 뒤({} ~ {})의 사건 {}건(강 {s}·중 {m}·약 {w}). 강은 사람이 준 신호, 중은 시스템이 본 것, 약은 결과다. 번호를 lessons_submit의 evidence에 쓴다.",
            local(self.since),
            local(self.until),
            list.len()
        );
        if list.is_empty() {
            out.push_str("(사건 없음)\n");
        }
        for e in list.iter().filter(|e| shown.contains(&e.n)) {
            out.push_str(&line(e));
        }
        let left: Vec<&&Event> = list.iter().filter(|e| !shown.contains(&e.n)).collect();
        if !left.is_empty() {
            let c = |w: &str| left.iter().filter(|e| e.weight == w).count();
            let _ = writeln!(
                out,
                "(길어서 싣지 못한 사건: 강 {}건, 중 {}건, 약 {}건)",
                c(weight::STRONG),
                c(weight::MEDIUM),
                c(weight::WEAK)
            );
        }
        if !self.counts_7d.is_empty() {
            let parts: Vec<String> = self
                .counts_7d
                .iter()
                .map(|(k, n)| format!("{} {n}", kind_label(k)))
                .collect();
            let _ = writeln!(
                out,
                "최근 {COUNT_DAYS}일 종류별 건수: {}",
                parts.join(" · ")
            );
        }
        out.push_str("</scorecard>\n");
        out
    }

    /// 프롬프트의 `<corrections>`: 되새김이 대화에서 읽은 정정(번호와 함께). 없으면 빈 글.
    pub fn corrections_text(&self) -> String {
        let list: Vec<&Event> = self
            .events
            .iter()
            .filter(|e| e.kind == "correction")
            .collect();
        if list.is_empty() {
            return String::new();
        }
        let mut out = String::from(
            "<corrections>\n대화에서 사용자가 Lucia를 바로잡은 곳(되새김이 요지만 옮김):\n",
        );
        for e in list {
            let _ = writeln!(out, "[{}] {}", e.n, escape(&e.text));
        }
        out.push_str("</corrections>\n");
        out
    }
}

#[cfg(test)]
mod tests;
