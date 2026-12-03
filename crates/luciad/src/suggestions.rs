//! 꿈의 제안(결정 0079 B3-나): 꿈은 스스로 고칠 수 없는 것을 **제안**만 한다. 사용자가 [진행]하면 데몬의 정해진 코드가
//! payload에 고정한 대상 하나에 정해진 일 하나를 한다. 틀·위임·권한·캐릭터·훅·코드를 고치는 길은 없다.
//!
//! - 만드는 이: 꿈의 코드 부분([`nightly`], 모델을 부르기 전. 모델 단계를 미루거나 건너뛰는 밤에도)과 평가 실행의
//!   `lessons_submit` 연산 `suggest`([`from_eval`]: 스킬 합치기, 구조, 맡은 구역).
//! - 같은 열쇠의 제안은 열려 있거나 최근 [`REPEAT_DAYS`]일 안에 정해졌으면 다시 만들지 않는다. 한 밤에 새 제안은
//!   [`NIGHT_MAX`]개까지(코드 제안은 근거가 오래된 것부터). 열린 제안은 [`OPEN_DAYS`]일 뒤 기한 지남(무시로 센다).
//! - 결과(진행·넘기기·무시)는 다음 평가의 성적표에 사람이 준 신호로 실린다([`scorecard_events`]).
//! - 진행한 일은 자율 장부에 정해진 일(`builtin`)로 남긴다(되돌릴 수 있는 것은 되돌릴 자료와 함께).

use std::collections::BTreeMap;

use chrono::{DateTime, Duration, Utc};
use chrono_tz::Tz;
use lucia_store::{DreamSuggestion, NewSuggestion, ReviewItem, Store, suggestion_status as st};
use serde_json::{Value, json};

#[cfg(test)]
mod tests;
pub mod widen;

/// 제안의 종류.
pub mod kind {
    /// 한 발신자에게 [필요 없어요]가 되풀이됐다: 그 발신자의 알림을 조용히 하는 규칙.
    pub const MUTE_SENDER: &str = "mute_sender";
    /// 1년 동안 맞지 않은 반응 규칙: 지운다.
    pub const DROP_RULE: &str = "drop_rule";
    /// 오래 쓰지 않은 사이트 위임: 거둔다.
    pub const REVOKE_GRANT: &str = "revoke_grant";
    /// 진행 기록이 없는 목표: 닫는다(보관).
    pub const STALLED_GOAL: &str = "stalled_goal";
    /// 오래 멈춘 루틴: 지운다.
    pub const STOP_ROUTINE: &str = "stop_routine";
    /// 멈춘 감시: 지운다.
    pub const STOP_WATCH: &str = "stop_watch";
    /// 비슷한 두 스킬(평가 실행): Lucia의 의제에 합치기를 넣는다.
    pub const SKILL_MERGE: &str = "skill_merge";
    /// 코드·훅·캐릭터를 고쳐야 풀리는 문제(평가 실행): 글로만. 진행할 것이 없다.
    pub const STRUCTURE: &str = "structure";
    /// 틀 넓히기(결정 0079 B4): 같은 항목의 묻기 카드를 최근 30일에 다섯 번 연달아 [이번만]으로 승인했다.
    /// [진행]은 카드의 [앞으로 이런 건 알아서]와 같은 일(그 항목 한 단계, 묻기 → 하고 알림)을 한다.
    pub const WIDEN_BOUNDS: &str = "widen_bounds";
    /// 깨우는 문턱 조정(결정 0079 B4): 라벨 달린 문지기 줄을 격자로 다시 계산해 더 덜 어긋나는 값(주 1회).
    pub const GATE_THRESHOLD: &str = "gate_threshold";
    /// 맡은 구역 제안(결정 0079 B4, 평가 실행): 글뿐이다. 구역은 관리 화면 "자율"에서 사용자가 만든다.
    pub const ZONE: &str = "zone";

    pub const ALL: [&str; 11] = [
        MUTE_SENDER,
        DROP_RULE,
        REVOKE_GRANT,
        STALLED_GOAL,
        STOP_ROUTINE,
        STOP_WATCH,
        SKILL_MERGE,
        STRUCTURE,
        WIDEN_BOUNDS,
        GATE_THRESHOLD,
        ZONE,
    ];
}

/// 한 밤에 새로 만드는 제안 수.
pub const NIGHT_MAX: usize = 5;
/// 열린 제안의 기한(일). 지나면 무시로 닫는다.
pub const OPEN_DAYS: i64 = 14;
/// 같은 열쇠를 다시 묻지 않는 날 수(정해진 뒤).
pub const REPEAT_DAYS: i64 = 30;
/// 관리 화면에 보이는 정해진 제안(최근 날 수).
pub const DECIDED_SHOWN_DAYS: i64 = 30;
/// 제목·글의 길이(문자).
pub const TITLE_MAX: usize = 100;
pub const DETAIL_MAX: usize = 600;
/// [필요 없어요]가 이만큼(최근 [`MUTE_DAYS`]일) 되풀이되면 조용히 하기를 제안한다.
pub const MUTE_MIN: usize = 3;
pub const MUTE_DAYS: i64 = 30;
/// 이 날 수 동안 맞지 않은 반응 규칙은 지우기를 제안한다.
pub const RULE_IDLE_DAYS: i64 = 365;
/// 규칙이 맞은 때를 적기 시작한 때(설정 키). 그 뒤로 [`RULE_IDLE_DAYS`]가 지나야 지우기를 제안한다.
pub const RULE_SINCE_KEY: &str = "dream.rule_match_since";
/// 장부의 도구 칸.
pub const TOOL: &str = "dream_suggestion";
/// 활동 기록의 종류.
pub const ACTIVITY: &str = "dream_suggestion";

/// 정한 이.
pub mod by {
    pub const ADMIN: &str = "admin";
    pub const CARD: &str = "card";
    pub const DAEMON: &str = "daemon";
}

/// 종류의 이름.
pub fn kind_label(k: &str) -> &'static str {
    match k {
        kind::MUTE_SENDER => "알림 조용히",
        kind::DROP_RULE => "안 맞는 규칙 지우기",
        kind::REVOKE_GRANT => "안 쓰는 위임 거두기",
        kind::STALLED_GOAL => "진행 없는 목표",
        kind::STOP_ROUTINE => "멈춘 루틴 지우기",
        kind::STOP_WATCH => "멈춘 감시 지우기",
        kind::SKILL_MERGE => "스킬 합치기",
        kind::STRUCTURE => "구조 제안",
        kind::WIDEN_BOUNDS => "틀 넓히기",
        kind::GATE_THRESHOLD => "깨우는 문턱 조정",
        kind::ZONE => "맡은 구역 제안",
        _ => "제안",
    }
}

/// [진행]이 하는 일(관리 화면·카드의 글).
pub fn apply_note(k: &str) -> &'static str {
    match k {
        kind::MUTE_SENDER => {
            "진행하면 이 보낸 곳의 알림을 앞으로 보내지 않는 반응 규칙을 만듭니다(관리 페이지에서 지웁니다)."
        }
        kind::DROP_RULE => "진행하면 이 반응 규칙을 지웁니다.",
        kind::REVOKE_GRANT => "진행하면 이 사이트 위임을 거둡니다(다음에 필요하면 다시 묻습니다).",
        kind::STALLED_GOAL => {
            "진행하면 이 목표를 닫습니다. 넘기면 그대로 두고 30일 동안 다시 묻지 않습니다."
        }
        kind::STOP_ROUTINE => {
            "진행하면 멈춰 둔 이 루틴을 지웁니다(자율 장부에서 되돌릴 수 있습니다)."
        }
        kind::STOP_WATCH => "진행하면 멈춘 이 감시를 지웁니다(자율 장부에서 되돌릴 수 있습니다).",
        kind::SKILL_MERGE => {
            "진행하면 Lucia의 의제에 두 스킬을 합치는 일을 넣습니다. 합치기는 Lucia가 대화나 작업에서 합니다."
        }
        kind::STRUCTURE => {
            "코드·훅·캐릭터를 고쳐야 풀리는 문제입니다. 진행할 것은 없고, 읽은 뒤 [확인]을 누릅니다(주간 보고에 실립니다)."
        }
        kind::WIDEN_BOUNDS => {
            "진행하면 이 항목을 한 단계 넓힙니다(묻기 → 하고 알림, 묻기 카드의 [앞으로 이런 건 알아서]와 같습니다). 관리 화면 \"자율\"에서 되돌릴 수 있습니다."
        }
        kind::GATE_THRESHOLD => {
            "진행하면 제안의 문턱·가중치를 생각 설정에 씁니다. 그 사이 값을 바꾸셨으면 하지 않습니다(관리 화면 \"생각\"에서 언제든 고칩니다)."
        }
        kind::ZONE => {
            "글뿐인 제안입니다. 관리 화면 자율 → 맡은 구역에서 만들 수 있습니다. 읽은 뒤 [확인]을 누릅니다."
        }
        _ => "",
    }
}

/// 진행할 것이 있는 종류인가(구조·맡은 구역은 글뿐이다).
pub fn can_apply(k: &str) -> bool {
    !matches!(k, kind::STRUCTURE | kind::ZONE)
}

/// 상태의 이름.
pub fn status_label(status: &str, k: &str) -> &'static str {
    match status {
        st::OPEN => "기다림",
        st::DONE if !can_apply(k) => "확인함",
        st::DONE => "진행함",
        st::SKIPPED => "넘김",
        st::EXPIRED => "무시(기한 지남)",
        _ => "?",
    }
}

/// 정한 이의 이름.
pub fn by_label(b: Option<&str>) -> &'static str {
    match b {
        Some(by::ADMIN) => "관리 화면",
        Some(by::CARD) => "아침 묶음 카드",
        Some(by::DAEMON) => "기한",
        _ => "",
    }
}

fn one_line(text: &str, max: usize) -> String {
    let one = crate::lessons::one_line(text);
    let mut out: String = one.chars().take(max).collect();
    if one.chars().count() > max {
        out.push('…');
    }
    out
}

/// 저장할 글: 가리고 길이를 자른다.
fn clean(text: &str, max: usize) -> String {
    one_line(&crate::mask::global().mask(text), max)
}

fn activity(store: &Store, text: &str, run: Option<&str>, now: DateTime<Utc>) {
    let _ = store.add_activity(ACTIVITY, &crate::mask::global().mask(text), run, now);
}

/// 만들 제안 하나(코드).
#[derive(Debug, Clone, PartialEq)]
pub struct Draft {
    pub kind: &'static str,
    pub key: String,
    pub title: String,
    pub detail: String,
    pub payload: Value,
    /// 근거의 때(오래된 것부터 고른다).
    pub since: DateTime<Utc>,
}

/// 제안을 적는다(같은 열쇠가 열려 있거나 최근에 정해졌으면 적지 않는다). 적은 번호.
#[allow(clippy::too_many_arguments)]
fn insert(
    store: &Store,
    night: &str,
    k: &str,
    key: &str,
    title: &str,
    detail: &str,
    payload: &Value,
    run: Option<&str>,
    now: DateTime<Utc>,
) -> Result<Option<i64>, String> {
    let taken = store
        .suggestion_key_taken(key, now - Duration::days(REPEAT_DAYS))
        .map_err(|e| e.to_string())?;
    if taken {
        return Ok(None);
    }
    let id = store
        .add_suggestion(
            &NewSuggestion {
                night,
                kind: k,
                key,
                title: &clean(title, TITLE_MAX),
                detail: &clean(detail, DETAIL_MAX),
                payload,
                run_id: run,
            },
            now,
        )
        .map_err(|e| e.to_string())?;
    activity(
        store,
        &format!("꿈 제안 #{id}({}): {}", kind_label(k), one_line(title, 80)),
        run,
        now,
    );
    Ok(Some(id))
}

/// 그 밤에 이미 만든 제안 수.
fn made_tonight(store: &Store, night: &str) -> usize {
    store
        .suggestions_of_night(night)
        .map(|l| l.len())
        .unwrap_or(0)
}

// ---- 코드가 만드는 제안 ----

/// 꿈의 코드 부분이 한 일.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Nightly {
    /// 기한으로 닫은 제안 수.
    pub expired: usize,
    /// 새로 만든 제안 번호.
    pub made: Vec<i64>,
    /// 일기에 덧붙일 한 줄들(예: 깨우는 문턱의 계산 결과, 결정 0079 B4).
    pub notes: Vec<String>,
}

impl Nightly {
    /// 일기에 덧붙일 글(없으면 빈 글).
    pub fn text(&self) -> String {
        let mut parts = Vec::new();
        if !self.made.is_empty() {
            parts.push(format!("새 제안 {}개", self.made.len()));
        }
        if self.expired > 0 {
            parts.push(format!("기한 지난 제안 {}개 닫음", self.expired));
        }
        parts.extend(self.notes.iter().cloned());
        parts.join("·")
    }
}

/// 꿈마다 코드가 하는 것(모델과 상관없이): 기한 지난 제안 닫기와 코드 제안 만들기. `review`는 그 밤의 돌아볼 것.
pub fn nightly(store: &Store, night: &str, review: &[ReviewItem], now: DateTime<Utc>) -> Nightly {
    let expired = store
        .expire_suggestions(now - Duration::days(OPEN_DAYS), now)
        .map(|l| l.len())
        .unwrap_or(0);
    let mut drafts = drafts(store, review, now);
    // 깨우는 문턱의 계산(결정 0079 B4, 주 1회): 제안이거나 일기 한 줄.
    let (gate, gate_note) = crate::tuning::nightly(store, night, now);
    drafts.extend(gate);
    let notes: Vec<String> = gate_note.into_iter().collect();
    // 근거가 오래된 것부터.
    drafts.sort_by(|a, b| a.since.cmp(&b.since).then_with(|| a.key.cmp(&b.key)));
    let mut made = Vec::new();
    for d in drafts {
        if made_tonight(store, night) >= NIGHT_MAX {
            break;
        }
        match insert(
            store, night, d.kind, &d.key, &d.title, &d.detail, &d.payload, None, now,
        ) {
            Ok(Some(id)) => made.push(id),
            Ok(None) => {}
            Err(err) => tracing::warn!(%err, key = %d.key, "꿈 제안을 적지 못했다"),
        }
    }
    Nightly {
        expired,
        made,
        notes,
    }
}

/// 코드 제안의 후보(아직 열쇠를 거르지 않았다).
pub fn drafts(store: &Store, review: &[ReviewItem], now: DateTime<Utc>) -> Vec<Draft> {
    let mut out = mute_drafts(store, now);
    out.extend(drop_rule_drafts(store, now));
    // 틀 넓히기(결정 0079 B4): 다섯 번 연달아 [이번만]으로 승인한 묻기 항목.
    out.extend(widen::drafts(store, now));
    for r in review {
        if let Some(d) = review_draft(store, r) {
            out.push(d);
        }
    }
    out
}

/// 발신자마다 [필요 없어요]를 센다: 알림 반응 카드의 거절(보낸 곳마다)과, 먼저 건 말에 [필요 없어요]가 붙은 생각의
/// 계기가 된 신호의 보낸 곳. (열쇠 → (이름, 수, 가장 이른 때)).
pub fn mute_counts(
    store: &Store,
    since: DateTime<Utc>,
) -> BTreeMap<String, (String, usize, DateTime<Utc>)> {
    let mut counts: BTreeMap<String, (String, usize, DateTime<Utc>)> = BTreeMap::new();
    let mut add = |key: &str, label: &str, at: DateTime<Utc>| {
        let e = counts
            .entry(key.to_owned())
            .or_insert_with(|| (label.to_owned(), 0, at));
        e.1 += 1;
        e.2 = e.2.min(at);
    };
    for (payload, at) in store
        .denied_cards_since(crate::attention::FEEDBACK_KIND, since)
        .unwrap_or_default()
    {
        for s in payload["senders"].as_array().into_iter().flatten() {
            if let (Some(key), Some(label)) = (s["key"].as_str(), s["label"].as_str()) {
                add(key, label, at);
            }
        }
    }
    for t in store.thoughts_since(since).unwrap_or_default() {
        if t.label.as_deref() != Some("should_not") {
            continue;
        }
        let at = t.labeled_at.unwrap_or(t.at);
        let mut seen: Vec<String> = Vec::new();
        for sit in t.stimulus.as_array().into_iter().flatten() {
            let Some(item) = sit
                .as_str()
                .and_then(|id| store.situation_item(id).ok().flatten())
            else {
                continue;
            };
            if item.source_kind != crate::situation::source::SIGNAL {
                continue;
            }
            let Some(signal) = item
                .source_ref
                .as_deref()
                .and_then(|r| r.strip_prefix("signal:"))
                .and_then(|n| n.parse::<i64>().ok())
                .and_then(|n| store.signal(n).ok().flatten())
            else {
                continue;
            };
            if let Some((key, label)) =
                crate::attention::sender_key(&signal.source, &signal.payload)
                && !seen.contains(&key)
            {
                add(&key, &label, at);
                seen.push(key);
            }
        }
    }
    counts
}

fn mute_drafts(store: &Store, now: DateTime<Utc>) -> Vec<Draft> {
    mute_counts(store, now - Duration::days(MUTE_DAYS))
        .into_iter()
        .filter(|(key, (_, n, _))| {
            *n >= MUTE_MIN && store.notice_rule(key).ok().flatten().is_none()
        })
        .map(|(key, (label, n, since))| Draft {
            kind: kind::MUTE_SENDER,
            title: format!("{label}의 알림을 조용히 할까요?"),
            detail: format!(
                "최근 {MUTE_DAYS}일 동안 {label}에서 온 알림·먼저 건 말에 [필요 없어요]가 {n}번 있었고, 이 보낸 곳의 반응 규칙은 지금 없습니다."
            ),
            payload: json!({ "key": key, "label": label }),
            key: format!("mute:{key}"),
            since,
        })
        .collect()
}

fn drop_rule_drafts(store: &Store, now: DateTime<Utc>) -> Vec<Draft> {
    // 규칙이 맞은 때는 이 마디부터 적는다: 적기 시작한 지 1년이 지나야 "1년 동안 맞지 않음"을 안다.
    let since = match store
        .setting(RULE_SINCE_KEY)
        .ok()
        .flatten()
        .and_then(|s| s.parse::<DateTime<Utc>>().ok())
    {
        Some(t) => t,
        None => {
            let _ = store.set_setting(RULE_SINCE_KEY, &now.to_rfc3339(), now);
            now
        }
    };
    let cut = now - Duration::days(RULE_IDLE_DAYS);
    if since > cut {
        return Vec::new();
    }
    store
        .unmatched_notice_rules(cut)
        .unwrap_or_default()
        .into_iter()
        .map(|(key, rule, label, last)| Draft {
            kind: kind::DROP_RULE,
            title: format!("{label}의 반응 규칙을 지울까요?"),
            detail: format!(
                "\"{}\" 규칙이 {RULE_IDLE_DAYS}일 동안 한 번도 맞지 않았습니다{}.",
                crate::attention::rule::label(&rule),
                if last.is_some() {
                    ""
                } else {
                    "(맞은 기록 없음)"
                }
            ),
            payload: json!({ "key": key, "rule": rule, "label": label }),
            key: format!("drop_rule:{key}"),
            since: last.unwrap_or(cut),
        })
        .collect()
}

/// 돌아볼 것 하나를 제안으로(B1의 목록: 멈춘 루틴·멈춘 감시·안 쓰는 위임·진행 없는 목표).
fn review_draft(store: &Store, r: &ReviewItem) -> Option<Draft> {
    match r.kind.as_str() {
        "grant_idle" => {
            let g = store.site_grant(&r.id).ok().flatten()?;
            if g.revoked_at.is_some() {
                return None;
            }
            let last = g.last_used_at.unwrap_or(g.created_at);
            Some(Draft {
                kind: kind::REVOKE_GRANT,
                key: format!("grant:{}", g.id),
                title: format!("{} 위임을 거둘까요?", g.host),
                detail: format!(
                    "{}일 넘게 쓰지 않은 사이트 위임입니다{}.",
                    crate::dream::GRANT_IDLE_DAYS,
                    if g.uses == 0 {
                        "(한 번도 쓰지 않음)".to_owned()
                    } else {
                        format!("(지금까지 {}번 씀)", g.uses)
                    }
                ),
                payload: json!({ "grant": g.id, "host": g.host }),
                since: last,
            })
        }
        "goal_idle" => {
            let g = store.goal(&r.id).ok().flatten()?;
            if !g.status.open() {
                return None;
            }
            Some(Draft {
                kind: kind::STALLED_GOAL,
                key: format!("goal:{}", g.id),
                title: format!("목표 \"{}\"를 닫을까요?", one_line(&g.title, 60)),
                detail: format!(
                    "{}일 동안 진행 기록이 없는 목표입니다. 계속할 것이면 넘기고, 끝났거나 그만둘 것이면 진행합니다.",
                    crate::dream::GOAL_IDLE_DAYS
                ),
                payload: json!({ "goal": g.id, "updated_at": g.updated_at }),
                since: g.updated_at,
            })
        }
        "routine_paused" => {
            let rt = store.routine(&r.id).ok().flatten()?;
            if rt.status != lucia_store::RoutineStatus::Paused {
                return None;
            }
            Some(Draft {
                kind: kind::STOP_ROUTINE,
                key: format!("routine:{}", rt.id),
                title: format!("멈춘 루틴 \"{}\"를 지울까요?", one_line(&rt.name, 60)),
                detail: format!(
                    "{}일 넘게 멈춰 있는 루틴입니다. 다시 쓸 것이면 넘기고 관리 페이지 \"루틴\"에서 켭니다.",
                    crate::dream::ROUTINE_PAUSED_DAYS
                ),
                payload: json!({ "routine": rt.id, "updated_at": rt.updated_at }),
                since: rt.updated_at,
            })
        }
        "watch_paused" => {
            let w = store.watch(&r.id).ok().flatten()?;
            if w.status != lucia_store::WatchStatus::Paused {
                return None;
            }
            Some(Draft {
                kind: kind::STOP_WATCH,
                key: format!("watch:{}", w.id),
                title: format!("멈춘 감시 \"{}\"를 지울까요?", one_line(&w.what, 60)),
                detail: format!(
                    "{}일 넘게 멈춰 있는 감시입니다. 다시 쓸 것이면 넘기고 관리 페이지 \"감시\"에서 다시 켭니다.",
                    crate::dream::WATCH_PAUSED_DAYS
                ),
                payload: json!({ "watch": w.id, "updated_at": w.updated_at }),
                since: w.updated_at,
            })
        }
        _ => None,
    }
}

// ---- 평가 실행이 내는 제안(lessons_submit의 suggest) ----

/// 평가 실행이 낸 제안 하나를 검증하고 적는다. 답은 한 줄(`Ok`: 적음, `Err`: 버린 까닭).
#[allow(clippy::too_many_arguments)]
pub fn from_eval(
    store: &Store,
    run: &str,
    night: &str,
    k: &str,
    skills: &[String],
    title: Option<&str>,
    detail: Option<&str>,
    why: &str,
    now: DateTime<Utc>,
) -> Result<String, String> {
    if made_tonight(store, night) >= NIGHT_MAX {
        return Err(format!("오늘 밤 제안 상한({NIGHT_MAX}개)에 닿았다"));
    }
    let model_text = |t: &str| crate::lessons::one_line(&crate::context::unescape(t));
    let (key, title, detail, payload) = match k {
        kind::SKILL_MERGE => {
            let mut names: Vec<String> = skills
                .iter()
                .map(|s| {
                    s.trim()
                        .trim_start_matches("[[")
                        .trim_end_matches("]]")
                        .to_owned()
                })
                .filter(|s| !s.is_empty())
                .collect();
            names.sort();
            names.dedup();
            if names.len() != 2 {
                return Err("skills에 서로 다른 스킬 이름 둘을 쓴다".into());
            }
            for n in &names {
                match store.skill(n) {
                    Ok(Some(s)) if s.status != lucia_store::SkillStatus::Archived => {}
                    Ok(Some(_)) => return Err(format!("{n}은(는) 보관된 스킬이다")),
                    _ => return Err(format!("없는 스킬이다: {n}")),
                }
            }
            let why = model_text(why);
            if let Some(w) = crate::autonomy::injection(&why) {
                return Err(format!("why가 지시문처럼 보인다({w})"));
            }
            (
                format!("skill_merge:{}+{}", names[0], names[1]),
                format!("스킬 {}와(과) {}를 합칠까요?", names[0], names[1]),
                if why.is_empty() {
                    "꿈의 평가가 두 스킬이 비슷하다고 보았습니다.".to_owned()
                } else {
                    why
                },
                json!({ "skills": names }),
            )
        }
        // 맡은 구역 제안(결정 0079 B4)도 구조 제안처럼 글뿐이라 같은 검사를 거친다.
        kind::STRUCTURE | kind::ZONE => {
            let title = model_text(title.unwrap_or(""));
            let detail = model_text(detail.unwrap_or(""));
            if title.is_empty() || detail.is_empty() {
                return Err(format!("{k}에는 title과 detail을 쓴다"));
            }
            if title.chars().count() > TITLE_MAX || detail.chars().count() > DETAIL_MAX {
                return Err(format!(
                    "title은 {TITLE_MAX}자, detail은 {DETAIL_MAX}자까지다"
                ));
            }
            for t in [&title, &detail] {
                if let Some(w) = crate::autonomy::injection(t) {
                    return Err(format!("지시문처럼 보이는 글이다({w})"));
                }
                if let Some(w) = crate::lessons::address_or_code(t) {
                    return Err(format!("제안이 될 수 없는 글이다({w})"));
                }
            }
            let words: Vec<String> = crate::consolidate::word_set(&title).into_iter().collect();
            (format!("{k}:{}", words.join(" ")), title, detail, json!({}))
        }
        kind::WIDEN_BOUNDS => {
            return Err("틀 넓히기는 평가가 내지 않는다(데몬이 묻기 기록으로 만든다)".into());
        }
        other => {
            return Err(format!(
                "모르는 제안 종류다: {other}(skill_merge·structure·zone)"
            ));
        }
    };
    match insert(
        store,
        night,
        k,
        &key,
        &title,
        &detail,
        &payload,
        Some(run),
        now,
    )? {
        Some(id) => Ok(format!(
            "제안 #{id}({}): {}",
            kind_label(k),
            one_line(&title, 80)
        )),
        None => Err("같은 제안이 열려 있거나 최근 30일 안에 정해졌다".into()),
    }
}

// ---- 진행·넘기기 ----

/// 이미 달라져 하지 않았을 때의 결과 글.
pub const CHANGED: &str = "이미 달라져 하지 않았다";

/// 열린 제안 하나를 진행한다(payload에 고정한 대상에만). 대상이 그 사이 바뀌었으면 하지 않고 "이미 달라져 하지 않았다"로
/// 닫는다. 진행한 일은 자율 장부에 정해진 일로 남긴다. `by`: [`by::ADMIN`]·[`by::CARD`].
pub fn apply(
    store: &mut Store,
    tz: Tz,
    id: i64,
    who: &str,
    now: DateTime<Utc>,
) -> Result<String, String> {
    let s = open(store, id)?;
    if !can_apply(&s.kind) {
        return Err("진행할 것이 없는 제안이다([확인]으로 닫는다)".into());
    }
    let outcome = act(store, &s, now);
    let (note, ledger) = match outcome {
        Ok(done) => done,
        Err(Changed(why)) => {
            let note = format!("{CHANGED}: {why}");
            decide(store, &s, st::DONE, who, &note, now)?;
            return Ok(format!("{}: {note}.", kind_label(&s.kind)));
        }
    };
    decide(store, &s, st::DONE, who, &note, now)?;
    if let Some((item, undo)) = ledger {
        crate::bounds::record_quietly(
            store,
            tz,
            None,
            crate::bounds::Did {
                tool: TOOL,
                item,
                summary: &format!("꿈 제안 #{} 진행: {note}", s.id),
                undo,
                level: None,
                builtin: true,
            },
            now,
        );
    }
    Ok(format!("{}: {note}.", kind_label(&s.kind)))
}

/// 열린 제안 하나를 넘긴다(구조 제안은 [확인]: 읽고 닫는다).
pub fn skip(store: &Store, id: i64, who: &str, now: DateTime<Utc>) -> Result<String, String> {
    let s = open(store, id)?;
    if can_apply(&s.kind) {
        let note = if s.kind == kind::STALLED_GOAL {
            format!("그대로 둠({REPEAT_DAYS}일 동안 다시 묻지 않음)")
        } else {
            "그대로 둠".to_owned()
        };
        decide(store, &s, st::SKIPPED, who, &note, now)?;
        Ok(format!("{}: 넘겼습니다.", kind_label(&s.kind)))
    } else {
        decide(store, &s, st::DONE, who, "확인함", now)?;
        Ok(format!("{}: 확인했습니다.", kind_label(&s.kind)))
    }
}

fn open(store: &Store, id: i64) -> Result<DreamSuggestion, String> {
    let s = store
        .suggestion(id)
        .map_err(|e| e.to_string())?
        .ok_or("그런 제안이 없다")?;
    if s.status != st::OPEN {
        return Err("이미 정해진 제안이다".into());
    }
    Ok(s)
}

fn decide(
    store: &Store,
    s: &DreamSuggestion,
    status: &str,
    who: &str,
    note: &str,
    now: DateTime<Utc>,
) -> Result<(), String> {
    let note = clean(note, 300);
    if !store
        .decide_suggestion(s.id, status, who, &note, now)
        .map_err(|e| e.to_string())?
    {
        return Err("이미 정해진 제안이다".into());
    }
    activity(
        store,
        &format!(
            "꿈 제안 #{} {}({}): {}",
            s.id,
            status_label(status, &s.kind),
            by_label(Some(who)),
            note
        ),
        None,
        now,
    );
    Ok(())
}

/// 대상이 그 사이 바뀌었다(까닭).
struct Changed(String);

type Acted = (String, Option<(crate::bounds::Item, Option<Value>)>);

fn text_of<'a>(p: &'a Value, key: &str) -> Result<&'a str, Changed> {
    p[key]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Changed(format!("제안 자료에 {key}이(가) 없다")))
}

fn time_of(v: &Value) -> Option<DateTime<Utc>> {
    serde_json::from_value(v.clone()).ok()
}

/// 진행의 몸통: (결과 글, 장부에 적을 것(항목, 되돌릴 자료)).
fn act(store: &mut Store, s: &DreamSuggestion, now: DateTime<Utc>) -> Result<Acted, Changed> {
    use crate::bounds::Item;
    let p = &s.payload;
    let err = |e: lucia_store::StoreError| Changed(e.to_string());
    match s.kind.as_str() {
        kind::MUTE_SENDER => {
            let key = text_of(p, "key")?;
            let label = p["label"].as_str().unwrap_or(key);
            if let Some(rule) = store.notice_rule(key).map_err(err)? {
                return Err(Changed(format!(
                    "이 보낸 곳에 이미 \"{}\" 규칙이 있다",
                    crate::attention::rule::label(&rule)
                )));
            }
            store
                .set_notice_rule(key, crate::attention::rule::MUTE, label, now)
                .map_err(err)?;
            Ok((
                format!("{label}의 알림을 조용히 하는 규칙을 만들었다"),
                Some((
                    Item::Upkeep,
                    Some(
                        json!({ "kind": "notice_rule", "op": "set", "key": key, "rule": crate::attention::rule::MUTE }),
                    ),
                )),
            ))
        }
        kind::DROP_RULE => {
            let key = text_of(p, "key")?;
            let rule = text_of(p, "rule")?;
            let label = p["label"].as_str().unwrap_or(key);
            match store.notice_rule(key).map_err(err)? {
                Some(r) if r == rule => {}
                Some(_) => return Err(Changed("규칙이 그 사이 바뀌었다".into())),
                None => return Err(Changed("규칙이 이미 없다".into())),
            }
            store.delete_notice_rule(key).map_err(err)?;
            Ok((
                format!("{label}의 반응 규칙을 지웠다"),
                Some((
                    Item::Upkeep,
                    Some(
                        json!({ "kind": "notice_rule", "op": "delete", "key": key, "rule": rule, "label": label }),
                    ),
                )),
            ))
        }
        kind::REVOKE_GRANT => {
            let grant = text_of(p, "grant")?;
            let g = store
                .site_grant(grant)
                .map_err(err)?
                .ok_or_else(|| Changed("위임이 이미 없다".into()))?;
            if g.revoked_at.is_some() {
                return Err(Changed("위임을 이미 거뒀다".into()));
            }
            if !store.revoke_site_grant(grant, now).map_err(err)? {
                return Err(Changed("위임을 이미 거뒀다".into()));
            }
            let _ = store.add_activity(
                "site_revoked",
                &format!("사이트 위임 거둠(꿈 제안): {}", g.host),
                None,
                now,
            );
            // 위임을 다시 주는 것은 넓히기라 되돌릴 자료를 두지 않는다(관리 페이지에서 다시 준다).
            Ok((
                format!("{} 위임을 거뒀다", g.host),
                Some((Item::BrowseGranted, None)),
            ))
        }
        kind::STALLED_GOAL => {
            let id = text_of(p, "goal")?;
            let g = store
                .goal(id)
                .map_err(err)?
                .ok_or_else(|| Changed("목표가 없다".into()))?;
            if !g.status.open() {
                return Err(Changed("목표가 이미 닫혔다".into()));
            }
            if time_of(&p["updated_at"]) != Some(g.updated_at) {
                return Err(Changed("목표가 그 사이 고쳐졌다".into()));
            }
            let before = g.status.as_str();
            crate::goals::close(
                store,
                id,
                lucia_store::GoalStatus::Abandoned,
                "꿈 제안: 진행이 없는 목표를 닫음",
                now,
            )
            .map_err(Changed)?;
            let after = store.goal(id).ok().flatten().map(|g| g.updated_at);
            Ok((
                format!("목표 \"{}\"를 닫았다", one_line(&g.title, 60)),
                Some((
                    Item::GoalProgress,
                    Some(
                        json!({ "kind": "goal", "op": "reopen", "id": id, "status": before, "updated_at": after }),
                    ),
                )),
            ))
        }
        kind::STOP_ROUTINE => {
            let id = text_of(p, "routine")?;
            let r = store
                .routine(id)
                .map_err(err)?
                .ok_or_else(|| Changed("루틴이 이미 없다".into()))?;
            if r.status != lucia_store::RoutineStatus::Paused
                || time_of(&p["updated_at"]) != Some(r.updated_at)
            {
                return Err(Changed("루틴이 그 사이 바뀌었다".into()));
            }
            let before = crate::undo::routine_before(&r);
            crate::routines::disarm(store, id).map_err(err)?;
            if !store.delete_routine(id).map_err(err)? {
                return Err(Changed("루틴이 이미 없다".into()));
            }
            Ok((
                format!("멈춘 루틴 \"{}\"를 지웠다", one_line(&r.name, 60)),
                Some((
                    Item::Routines,
                    Some(json!({ "kind": "routine", "op": "delete", "id": id, "before": before })),
                )),
            ))
        }
        kind::STOP_WATCH => {
            let id = text_of(p, "watch")?;
            let w = store
                .watch(id)
                .map_err(err)?
                .ok_or_else(|| Changed("감시가 없다".into()))?;
            if w.status != lucia_store::WatchStatus::Paused
                || time_of(&p["updated_at"]) != Some(w.updated_at)
            {
                return Err(Changed("감시가 그 사이 바뀌었다".into()));
            }
            store
                .set_watch_status(id, lucia_store::WatchStatus::Removed, now)
                .map_err(err)?;
            Ok((
                format!("멈춘 감시 \"{}\"를 지웠다", one_line(&w.what, 60)),
                Some((
                    Item::Watches,
                    Some(json!({ "kind": "watch", "op": "remove", "id": id })),
                )),
            ))
        }
        kind::SKILL_MERGE => {
            let names: Vec<String> = p["skills"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect();
            if names.len() != 2 {
                return Err(Changed("제안 자료에 스킬 둘이 없다".into()));
            }
            for n in &names {
                match store.skill(n).map_err(err)? {
                    Some(sk) if sk.status != lucia_store::SkillStatus::Archived => {}
                    _ => return Err(Changed(format!("스킬 {n}이(가) 없거나 보관됐다"))),
                }
            }
            let item = crate::agenda::add_by_user(
                store,
                &format!("스킬 {}와(과) {}를 합친다", names[0], names[1]),
                "두 스킬을 읽고 하나로 합쳐 skill_save로 남긴 뒤 남은 하나를 정리한다",
                &format!("꿈의 제안 #{}을 사용자가 진행함", s.id),
                now,
            )
            .map_err(Changed)?;
            Ok((
                format!("의제에 스킬 합치기를 넣었다({})", item.id),
                Some((Item::Agenda, Some(crate::agenda::undo_add(&item)))),
            ))
        }
        kind::GATE_THRESHOLD => {
            // 사용자가 누른 값 바꾸기: 자율 장부에 "조용히 한 일"로 적지 않고 활동 기록에 남긴다.
            let note = crate::tuning::apply(store, s.id, p, now).map_err(Changed)?;
            Ok((note, None))
        }
        kind::WIDEN_BOUNDS => {
            let note = crate::suggestions::widen::apply(store, p, now).map_err(Changed)?;
            Ok((note, None))
        }
        _ => Err(Changed("진행할 것이 없는 제안이다".into())),
    }
}

// ---- 성적표·화면·아침이 읽는 것 ----

/// 지난 평가 뒤에 정해진 제안을 성적표 사건으로: (열쇠, 때, 글). 사람이 정한 것(진행·넘기기·확인)과 기한 지남(무시).
pub fn scorecard_events(
    store: &Store,
    since: DateTime<Utc>,
    until: DateTime<Utc>,
) -> Vec<(String, DateTime<Utc>, String)> {
    store
        .suggestions_decided_since(since)
        .unwrap_or_default()
        .into_iter()
        .filter(|s| s.decided_at.is_some_and(|t| t <= until))
        .map(|s| {
            (
                format!("sugg:{}", s.id),
                s.decided_at.unwrap_or(until),
                format!(
                    "꿈 제안({}) \"{}\" → {}{}",
                    kind_label(&s.kind),
                    s.title,
                    status_label(&s.status, &s.kind),
                    if s.outcome_note.is_empty() {
                        String::new()
                    } else {
                        format!(": {}", s.outcome_note)
                    }
                ),
            )
        })
        .collect()
}

/// 평가 실행의 프롬프트에 싣는 열린 제안(`<suggestions_open>`, 다시 내지 않게). 없으면 빈 글.
pub fn open_block(store: &Store) -> String {
    let list = store.open_suggestions().unwrap_or_default();
    if list.is_empty() {
        return String::new();
    }
    let mut out = String::from("<suggestions_open>\n");
    for s in list.iter().take(20) {
        out.push_str(&format!(
            "- [{}] {}\n",
            kind_label(&s.kind),
            crate::context::escape(&s.title)
        ));
    }
    out.push_str("</suggestions_open>\n");
    out
}

/// 제안의 결과 수(진행, 넘기기, 무시) — 주간 보고.
pub fn outcome_counts(list: &[DreamSuggestion]) -> (usize, usize, usize) {
    let c = |status: &str| list.iter().filter(|s| s.status == status).count();
    (c(st::DONE), c(st::SKIPPED), c(st::EXPIRED))
}
