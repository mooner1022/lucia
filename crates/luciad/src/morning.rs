//! 아침(결정 0079 B3-나): 밤사이 "확인이 필요한 것"을 한곳에서 모으고([`items`]), 하루 한 장의 묶음 카드
//! ([`BundleKind`])로 올리며, 아침 브리핑의 "밤사이" 재료([`overnight`])를 만든다.
//!
//! - 항목의 원천: 꿈 통합의 보류 연산(진행 = 지금의 적용 함수가 판을 다시 본다), 물어보기(진행할 것 없음: 아침 맥락에 실려
//!   Lucia가 대화에서 묻는다), 열린 제안(구조 제안은 진행할 것 없음). 밤의 로그인 점검이 "사람 필요"로 남긴 계정
//!   ([`login_needs`], 진행할 것 없음). A3의 미룬 묻기는 싣지 않는다([`deferred_asks`]: 각자의 카드로 다시 올라간다).
//! - 묶음 카드: 아침 브리핑이 끝난 뒤(브리핑이 꺼져 있거나 없는 날은 08:00 뒤 첫 유휴 때), 열린 항목이 있고 **지난 묶음
//!   뒤로 새 항목이 생겼을 때만**, 하루 한 장. 방해 금지 시간에는 올리지 않는다. 연산마다 카드를 올리지 않는다(B2의 조용한
//!   연산 기록 원칙). [모두 진행]은 진행할 수 있는 항목만 하고 줄마다 결과를 적는다. [모두 넘기기]는 보류를 버리고 제안을
//!   넘긴다(물어보기와 구조 제안은 남긴다). 하나씩 보기는 관리 화면 "꿈"의 "확인이 필요한 것"([`WAITING_HREF`]).

use std::fmt::Write as _;

use chrono::{DateTime, Duration, Utc};
use chrono_tz::Tz;
use lucia_core::{Card, CardTone, ConversationId};
use lucia_store::{Approval, Store};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::approvals::{ApprovalKind, CardState, Executed, KindCtx, clip_raw, escape_markdown};
use crate::browser::BoxFut;
use crate::consolidate::status as op_status;

#[cfg(test)]
mod tests;

/// 관리 화면 "꿈"의 "확인이 필요한 것"(묶음 카드의 [하나씩 보기]가 가리키는 곳).
pub const WAITING_HREF: &str = "/dreams#dream-waiting";
/// 관리 화면에 싣는 묶음 카드의 설명.
pub const BUNDLE_NOTE: &str = "확인이 필요한 것이 있으면 아침 브리핑 뒤(브리핑이 없는 날은 08:00 뒤) 하루 한 장의 묶음 카드로 올립니다. 지난 카드 뒤로 새 항목이 생겼을 때만 올리고, 방해 금지 시간에는 올리지 않습니다. [모두 진행]은 진행할 수 있는 항목만 하고, [모두 넘기기]는 보류를 버리고 제안을 넘깁니다. 물어볼 것과 구조 제안은 어느 쪽이든 그대로 남습니다.";
/// 승인 종류.
pub const KIND: &str = "dream_bundle";
/// 카드 수명(시간).
pub const BUNDLE_HOURS: i64 = 24;
/// 카드에 싣는 항목 줄 수(넘으면 "그 밖에 m개").
pub const LINES_MAX: usize = 8;
/// 마지막 묶음(설정 키, JSON: 날, 때, 항목 열쇠).
pub const LAST_KEY: &str = "dream.bundle_last";
/// 브리핑이 없는 날 묶음을 올려도 되는 첫 시각(데몬 시간대).
pub const FALLBACK_HOUR: u32 = 8;
/// 활동 기록의 종류.
pub const ACTIVITY: &str = "dream_bundle";
/// 카드를 올리지 못한 묶음을 다시 올리기까지 기다리는 분.
pub const RETRY_MINUTES: i64 = 60;

/// 항목의 원천.
pub mod source {
    /// 꿈 통합의 보류 연산.
    pub const HELD: &str = "held";
    /// 꿈 통합의 물어보기.
    pub const ASK: &str = "ask";
    /// 꿈의 제안.
    pub const SUGGESTION: &str = "suggestion";
    /// 밤의 로그인 점검에서 사람이 필요하다고 남은 계정(결정 0080 C3). 진행할 것은 없다.
    pub const LOGIN: &str = "login";
}

/// 확인이 필요한 것 하나.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub source: String,
    pub id: i64,
    /// 묶음 사이에 새 항목인지 가리는 열쇠.
    pub key: String,
    /// 카드·화면의 한 줄.
    pub line: String,
    /// [모두 진행]이 할 것이 있다.
    pub can_apply: bool,
    pub at: DateTime<Utc>,
}

fn line(text: &str) -> String {
    clip_raw(&crate::lessons::one_line(text), 140)
}

/// 확인이 필요한 것 전부(오래된 것부터).
pub fn items(store: &Store) -> Vec<Item> {
    let mut out: Vec<Item> = store
        .dream_ops_with_status(&[op_status::HELD, op_status::ASK])
        .unwrap_or_default()
        .into_iter()
        .map(|op| {
            let ask = op.status == op_status::ASK;
            Item {
                source: if ask { source::ASK } else { source::HELD }.to_owned(),
                id: op.id,
                key: format!("op:{}", op.id),
                line: if ask {
                    line(&format!(
                        "물어볼 것: {}",
                        op.payload["question"].as_str().unwrap_or(&op.summary)
                    ))
                } else {
                    line(&format!("보류한 기억 정리: {}", op.summary))
                },
                can_apply: !ask,
                at: op.at,
            }
        })
        .collect();
    out.extend(
        store
            .open_suggestions()
            .unwrap_or_default()
            .into_iter()
            .map(|s| Item {
                source: source::SUGGESTION.to_owned(),
                id: s.id,
                key: format!("sugg:{}", s.id),
                line: line(&format!(
                    "제안({}): {}",
                    crate::suggestions::kind_label(&s.kind),
                    s.title
                )),
                can_apply: crate::suggestions::can_apply(&s.kind),
                at: s.created_at,
            }),
    );
    out.extend(deferred_asks(store));
    out.extend(login_needs(store));
    out.sort_by(|a, b| a.at.cmp(&b.at).then_with(|| a.key.cmp(&b.key)));
    out
}

/// A3의 미룬 묻기는 묶음에 싣지 않는다: 브리핑 뒤에 각자의 카드로 다시 올라가고(`asks::release_deferred`), 몇 건인지는
/// 브리핑이 말한다. 같은 것을 두 곳에서 묻지 않게 비워 둔다.
pub fn deferred_asks(_store: &Store) -> Vec<Item> {
    Vec::new()
}

/// 밤의 로그인 점검(결정 0080 C3)이 "사람 필요"·"저장된 로그인 거절"로 남긴 계정 가운데 아직 로그인되지 않은 것.
/// 레시피 확인 필요도 "사람 필요"로 온다. 사람이 다시 로그인하면(상태가 로그인됨) 빠진다. 진행할 것은 없다
/// (관리 화면 "로그인"에서 푼다).
pub fn login_needs(store: &Store) -> Vec<Item> {
    use lucia_store::{SessionCheck, SessionState};
    store
        .site_sessions()
        .unwrap_or_default()
        .into_iter()
        .filter(|s| matches!(s.check, SessionCheck::NeedsHuman | SessionCheck::Rejected))
        .filter_map(|s| {
            let at = s.checked_at?;
            let account = store.site_account(&s.account).ok().flatten()?;
            if account.state == SessionState::Ok {
                return None;
            }
            let name = if account.label.trim().is_empty() {
                account.id.as_str()
            } else {
                account.label.as_str()
            };
            let what = if s.check == SessionCheck::Rejected {
                "저장된 로그인이 거절됐습니다"
            } else {
                "사람이 로그인해야 합니다"
            };
            Some(Item {
                source: source::LOGIN.to_owned(),
                id: 0,
                key: format!("login:{}", s.account),
                line: line(&format!("로그인: {name} — {what}(관리 페이지 \"로그인\")")),
                can_apply: false,
                at,
            })
        })
        .collect()
}

/// 마지막 묶음.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Last {
    /// 올린 날(YYYY-MM-DD, 데몬 시간대).
    pub day: String,
    pub at: Option<DateTime<Utc>>,
    pub keys: Vec<String>,
    /// 그 묶음의 카드(승인) ID. 카드를 올리지 못해 닫혔으면 그 묶음은 없던 것으로 본다.
    #[serde(default)]
    pub id: Option<String>,
}

impl Last {
    /// 카드를 올리지 못해 닫힌 묶음이다(사람이 보지 못했다).
    fn never_posted(&self, store: &Store) -> bool {
        self.id
            .as_deref()
            .and_then(|id| store.approval(id).ok().flatten())
            .is_some_and(|a| {
                a.card_ref.is_none() && a.status != lucia_store::ApprovalStatus::Pending
            })
    }
}

pub fn last(store: &Store) -> Last {
    store
        .setting(LAST_KEY)
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn day_of(t: DateTime<Utc>, tz: Tz) -> String {
    t.with_timezone(&tz).format("%Y-%m-%d").to_string()
}

/// 지금 묶음을 올릴지: 올릴 항목, 아니면 그 까닭.
pub fn due(store: &Store, tz: Tz, now: DateTime<Utc>) -> Result<Vec<Item>, &'static str> {
    if crate::autonomy::quiet_hours(store).is_some_and(|q| q.contains(now, tz)) {
        return Err("방해 금지 시간");
    }
    let list = items(store);
    if list.is_empty() {
        return Err("확인이 필요한 것이 없음");
    }
    let prev = last(store);
    if prev.never_posted(store) {
        // 올리지 못한 카드는 그날 몫으로 세지 않는다. 다만 유휴 확인마다 다시 만들지 않게 조금 기다린다.
        if prev
            .at
            .is_some_and(|t| now - t < Duration::minutes(RETRY_MINUTES))
        {
            return Err("올리지 못한 묶음을 다시 올리기를 기다림");
        }
        return Ok(list);
    }
    if prev.day == day_of(now, tz) {
        return Err("오늘 이미 올림");
    }
    if !list.iter().any(|i| !prev.keys.contains(&i.key)) {
        return Err("지난 묶음 뒤로 새 항목이 없음");
    }
    Ok(list)
}

/// 브리핑이 없는 날의 묶음: 08:00이 지났고, 오늘 아직 돌 아침 브리핑 일정이 없다.
pub fn fallback_due(store: &Store, tz: Tz, now: DateTime<Utc>) -> bool {
    use chrono::Timelike as _;
    let local = now.with_timezone(&tz);
    if local.hour() < FALLBACK_HOUR {
        return false;
    }
    let today = day_of(now, tz);
    !store
        .enabled_schedules()
        .unwrap_or_default()
        .iter()
        .filter(|s| s.action == "morning_briefing")
        .any(|s| {
            s.next_due_at
                .is_some_and(|t| t > now && day_of(t, tz) == today)
        })
}

/// 묶음 카드를 저장한다(올리는 것은 엔진이 승인 데스크로). 마지막 묶음을 적는다. 올릴 카드 ID.
pub fn request(store: &Store, tz: Tz, list: &[Item], now: DateTime<Utc>) -> Option<String> {
    if list.is_empty() {
        return None;
    }
    let id = uuid::Uuid::new_v4().simple().to_string();
    store
        .create_approval(
            &lucia_store::NewApproval {
                id: id.clone(),
                kind: KIND.into(),
                payload: json!({ "items": list }),
                summary: format!("밤사이 확인이 필요한 것 {}개", list.len()),
                run_id: None,
                expires_at: now + Duration::hours(BUNDLE_HOURS),
            },
            now,
        )
        .ok()?;
    let last = Last {
        day: day_of(now, tz),
        at: Some(now),
        keys: list.iter().map(|i| i.key.clone()).collect(),
        id: Some(id.clone()),
    };
    if let Ok(json) = serde_json::to_string(&last) {
        let _ = store.set_setting(LAST_KEY, &json, now);
    }
    let _ = store.add_activity(
        ACTIVITY,
        &format!(
            "밤사이 확인이 필요한 것 {}개를 묶음 카드로 올림",
            list.len()
        ),
        None,
        now,
    );
    Some(id)
}

fn items_of(approval: &Approval) -> Vec<Item> {
    serde_json::from_value(approval.payload["items"].clone()).unwrap_or_default()
}

/// [모두 진행]: 진행할 수 있는 항목만(보류는 지금의 적용 함수가 판을 다시 본다), 줄마다 결과.
pub fn apply_all(store: &mut Store, tz: Tz, list: &[Item], now: DateTime<Utc>) -> Vec<String> {
    list.iter()
        .map(|i| {
            let result = if !i.can_apply {
                Ok("그대로 남김(진행할 것이 없음)".to_owned())
            } else if i.source == source::HELD {
                crate::consolidate::apply_held(store, i.id, now)
            } else if i.source == source::SUGGESTION {
                crate::suggestions::apply(store, tz, i.id, crate::suggestions::by::CARD, now)
            } else {
                Ok("그대로 남김".to_owned())
            };
            match result {
                Ok(done) => format!("{} → {}", i.line, crate::lessons::one_line(&done)),
                Err(why) => format!("{} → 하지 못함: {}", i.line, crate::lessons::one_line(&why)),
            }
        })
        .collect()
}

/// [모두 넘기기]: 보류는 버리고 제안은 넘긴다. 물어보기와 진행할 것 없는 제안(구조)은 남긴다. 넘긴 수.
pub fn skip_all(store: &Store, list: &[Item], now: DateTime<Utc>) -> usize {
    list.iter()
        .filter(|i| i.can_apply)
        .filter(|i| {
            if i.source == source::HELD {
                crate::consolidate::dismiss(store, i.id, now).is_ok()
            } else if i.source == source::SUGGESTION {
                crate::suggestions::skip(store, i.id, crate::suggestions::by::CARD, now).is_ok()
            } else {
                false
            }
        })
        .count()
}

/// 밤사이 확인이 필요한 것의 묶음 카드.
pub struct BundleKind;

impl ApprovalKind for BundleKind {
    fn kind(&self) -> &'static str {
        KIND
    }
    fn label(&self) -> &'static str {
        "밤사이 확인"
    }
    fn not_done(&self) -> &'static str {
        "모두 넘겼습니다(물어볼 것과 구조 제안은 남겨 둡니다)"
    }
    fn card(
        &self,
        approval: &Approval,
        conversation: ConversationId,
        tz: Tz,
        state: CardState<'_>,
    ) -> Card {
        let e = escape_markdown;
        let list = items_of(approval);
        let (headline, tone, buttons, footer) = crate::approvals::open_or_closed(
            approval,
            tz,
            state,
            format!("🌙 **밤사이 확인이 필요한 것 {}개**", list.len()),
            "모두 진행",
            "모두 넘기기",
            "그대로 둡니다",
        );
        let mut body = String::new();
        for i in list.iter().take(LINES_MAX) {
            let mark = if i.can_apply { "" } else { " (남음)" };
            let _ = writeln!(body, "• {}{mark}", e(&i.line));
        }
        if list.len() > LINES_MAX {
            let _ = writeln!(body, "그 밖에 {}개", list.len() - LINES_MAX);
        }
        let _ = write!(
            body,
            "\n하나씩 보려면 관리 페이지 \"꿈\"의 \"확인이 필요한 것\"({WAITING_HREF})에서 봅니다. [모두 진행]은 진행할 수 있는 것만 하고, 물어볼 것과 구조 제안은 그대로 남습니다."
        );
        Card {
            conversation,
            headline,
            title: "밤사이 확인".into(),
            fields: Vec::new(),
            body,
            footer: Some(footer),
            tone,
            buttons,
        }
    }
    fn execute<'a>(
        &'a self,
        approval: &'a Approval,
        ctx: &'a KindCtx,
        _input: Option<&'a lucia_core::SecretText>,
    ) -> BoxFut<'a, Executed> {
        Box::pin(async move {
            let list = items_of(approval);
            let now = Utc::now();
            let lines = {
                let mut store = ctx.store();
                apply_all(&mut store, ctx.tz, &list, now)
            };
            let text = lines.join("\n");
            Executed {
                ok: true,
                activity: ACTIVITY,
                record: format!("모두 진행: {}", text.replace('\n', " / ")),
                status: format!("✅ 모두 진행했습니다.\n{text}"),
                tone: CardTone::Success,
            }
        })
    }
    fn closed(&self, approval: &Approval, _why: &str, ctx: &KindCtx) {
        // 사람이 [모두 넘기기]를 누른 것만(카드를 올리지 못해 닫힌 요청과 만료는 아무것도 하지 않는다).
        if approval.status == lucia_store::ApprovalStatus::Denied && approval.card_ref.is_some() {
            let list = items_of(approval);
            let store = ctx.store();
            let n = skip_all(&store, &list, Utc::now());
            let _ = store.add_activity(
                ACTIVITY,
                &format!("밤사이 묶음 카드: 모두 넘김({n}개)"),
                None,
                Utc::now(),
            );
        }
    }
    fn interrupted(&self) -> (&'static str, &'static str, &'static str) {
        (
            ACTIVITY,
            "처리 도중 데몬이 멈춤",
            "⚠️ 처리 도중 데몬이 멈췄습니다. 관리 페이지 \"꿈\"에서 확인해 주세요.",
        )
    }
}

// ---- 주간 보고의 "꿈" ----

/// 주간 보고(결정 0079 B3-나)에 싣는 지난 7일의 꿈(`<dreams_week>`): 밤 수와 비용, 교훈의 변화와 쓰임, 통합의 되돌림 비율,
/// 제안의 결과와 구조 제안의 글. 꾼 밤도 정해진 제안도 없으면 빈 글.
pub fn week_block(store: &Store, now: DateTime<Utc>, tz: Tz) -> String {
    let since = now - Duration::days(7);
    let since_night = day_of(since, tz);
    let nights: Vec<lucia_store::Dream> = store
        .dreams(14)
        .unwrap_or_default()
        .into_iter()
        .filter(|d| d.night >= since_night)
        .collect();
    let decided = store.suggestions_decided_since(since).unwrap_or_default();
    let structure: Vec<lucia_store::DreamSuggestion> = store
        .suggestions_created_since(since)
        .unwrap_or_default()
        .into_iter()
        .filter(|s| s.kind == crate::suggestions::kind::STRUCTURE)
        .collect();
    if nights.is_empty() && decided.is_empty() && structure.is_empty() {
        return String::new();
    }
    let e = crate::context::escape;
    let mut out = String::from("<dreams_week>\n");
    let cost: f64 = nights.iter().map(|d| d.cost_usd).sum();
    let waited = nights.iter().filter(|d| d.pending).count();
    let _ = writeln!(
        out,
        "밤: {}번(비용 합계 ${cost:.2}{})",
        nights.len(),
        if waited > 0 {
            format!(", 모델 단계를 기다리는 밤 {waited}")
        } else {
            String::new()
        }
    );
    // 밤마다 한 줄: 모델 단계(되새김·통합·평가)의 결과와 그 밤의 비용. 단계 글은 싣지 않는다(바깥 글이 섞인다).
    let mut by_night: Vec<&lucia_store::Dream> = nights.iter().collect();
    by_night.sort_by(|a, b| a.night.cmp(&b.night));
    for d in by_night {
        use crate::dream::{StageState, stage, stage_label};
        let states: Vec<String> = [stage::REFLECT, stage::CONSOLIDATE, stage::EVALUATE]
            .iter()
            .filter_map(|name| {
                let s = d.stages.get(*name)?;
                let state = match StageState::of(s) {
                    StageState::Done => "함",
                    StageState::Skipped => "건너뜀",
                    StageState::Deferred => "미룸",
                    StageState::Failed => "실패",
                };
                Some(format!("{} {state}", stage_label(name)))
            })
            .collect();
        let _ = writeln!(
            out,
            "- {}: {} (${:.2})",
            d.night,
            if states.is_empty() {
                "청소만".to_owned()
            } else {
                states.join(" · ")
            },
            d.cost_usd
        );
    }
    // 교훈의 변화(사용자가 한 것은 빼고 꿈이 한 것만).
    let mut changes: std::collections::BTreeMap<&'static str, usize> = Default::default();
    for d in &nights {
        for r in store
            .lesson_revisions_of_night(&d.night)
            .unwrap_or_default()
        {
            if r.author == lucia_store::lesson_author::USER {
                continue;
            }
            let name = match r.action.as_str() {
                "add" => "새 교훈",
                "revise" => "고침",
                "retire" => "내림",
                "support" => "근거 더함",
                "contradict" => "부정 신호",
                "firm" => "굳힘",
                "undo" => "되돌림",
                _ => "그 밖",
            };
            *changes.entry(name).or_default() += 1;
        }
    }
    if !changes.is_empty() {
        let list: Vec<String> = changes.iter().map(|(k, n)| format!("{k} {n}")).collect();
        let _ = writeln!(out, "교훈 변화: {}", list.join(" · "));
    }
    let active = store.active_lessons().unwrap_or_default();
    if !active.is_empty() {
        let shown_week = active
            .iter()
            .filter(|l| l.last_shown_at.is_some_and(|t| t >= since))
            .count();
        let negatives: i64 = active.iter().map(|l| l.negative_count).sum();
        let _ = writeln!(
            out,
            "쓰는 교훈 {}개: 이번 주에 실린 것 {shown_week}개, 부정 신호 합 {negatives}",
            active.len()
        );
        let mut worst: Vec<&lucia_store::Lesson> =
            active.iter().filter(|l| l.negative_count > 0).collect();
        worst.sort_by(|a, b| b.negative_count.cmp(&a.negative_count));
        for l in worst.iter().take(2) {
            let _ = writeln!(
                out,
                "- 실림 {}번에 부정 신호 {}: {}",
                l.shown_count,
                l.negative_count,
                e(&crate::lessons::one_line(&l.text))
            );
        }
    }
    if let Ok((applied, undone)) = store.dream_op_counts(&since_night, None)
        && applied > 0
    {
        let _ = writeln!(
            out,
            "기억 통합: 적용 {applied}개 가운데 되돌림 {undone}개({:.0}%)",
            f64::from(undone) * 100.0 / f64::from(applied)
        );
    }
    let (done, skipped, expired) = crate::suggestions::outcome_counts(&decided);
    if done + skipped + expired > 0 {
        let _ = writeln!(
            out,
            "제안의 결과: 진행 {done} · 넘김 {skipped} · 무시(기한) {expired}"
        );
    }
    for s in structure.iter().take(5) {
        let _ = writeln!(
            out,
            "- 구조 제안({}): {} — {}",
            crate::suggestions::status_label(&s.status, &s.kind),
            e(&s.title),
            e(&clip_raw(&crate::lessons::one_line(&s.detail), 300))
        );
    }
    out.push_str("</dreams_week>\n");
    out
}

// ---- 브리핑의 "밤사이" ----

/// 아침의 "밤사이" 재료: 브리핑 맥락의 `<dream>` 블록 머리 줄들과, "새 소식 없음" 글에 붙일 한두 줄.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Overnight {
    pub block: Vec<String>,
    pub quiet: Vec<String>,
}

/// 새로 적용한 교훈 글을 이만큼까지 그대로 싣는다.
pub const LESSONS_SHOWN: usize = 2;

/// 지난 브리핑 뒤에 끝난 밤들(`nights`)의 "밤사이": 한 일(합친 기억·보관함으로 옮긴 것·지운 줄 수), 새로 적용한 교훈
/// (글 그대로 2개까지)과 내린 교훈, 새 제안, 확인이 필요한 것의 수.
pub fn overnight(store: &Store, nights: &[lucia_store::Dream]) -> Overnight {
    if nights.is_empty() {
        return Overnight::default();
    }
    let (mut merged, mut archived, mut other, mut removed) = (0usize, 0usize, 0usize, 0u64);
    let mut applied: Vec<String> = Vec::new();
    let mut retired = 0usize;
    let mut made = 0usize;
    for d in nights {
        for op in store.dream_ops_of_night(&d.night).unwrap_or_default() {
            if op.status != op_status::APPLIED {
                continue;
            }
            match op.kind.as_str() {
                crate::consolidate::kind::MERGE => merged += 1,
                crate::consolidate::kind::ARCHIVE => archived += 1,
                _ => other += 1,
            }
        }
        removed += d
            .removed
            .as_object()
            .into_iter()
            .flatten()
            .map(|(_, v)| v.as_u64().unwrap_or(0))
            .sum::<u64>();
        for r in store
            .lesson_revisions_of_night(&d.night)
            .unwrap_or_default()
        {
            if r.author == lucia_store::lesson_author::USER || r.action == "undo" {
                continue;
            }
            let up = r.action == "add" && r.status != lucia_store::lesson_status::HYPOTHESIS
                || r.action == "support"
                    && r.status == lucia_store::lesson_status::APPLIED
                    && r.before
                        .as_ref()
                        .is_some_and(|b| b.status == lucia_store::lesson_status::HYPOTHESIS);
            if up && !applied.contains(&r.text) {
                applied.push(r.text.clone());
            }
            if r.action == "retire" {
                retired += 1;
            }
        }
        made += store
            .suggestions_of_night(&d.night)
            .map(|l| l.len())
            .unwrap_or(0);
    }
    let waiting = items(store).len();
    let mut block = Vec::new();
    let mut did = Vec::new();
    if merged > 0 {
        did.push(format!("기억 {merged}개를 합침"));
    }
    if archived > 0 {
        did.push(format!("기억 {archived}개를 보관함으로 옮김"));
    }
    if other > 0 {
        did.push(format!("기억 {other}개를 고침"));
    }
    if removed > 0 {
        did.push(format!("기한 지난 기록 {removed}줄을 지움"));
    }
    if !did.is_empty() {
        block.push(format!("한 일: {}", did.join(", ")));
    }
    let quote = |list: &[String]| {
        list.iter()
            .take(LESSONS_SHOWN)
            .map(|t| format!("“{t}”"))
            .collect::<Vec<_>>()
            .join(" ")
    };
    if !applied.is_empty() {
        block.push(format!(
            "새로 적용한 교훈 {}개: {}",
            applied.len(),
            quote(&applied)
        ));
    }
    if retired > 0 {
        block.push(format!("내린 교훈 {retired}개"));
    }
    if made > 0 {
        block.push(format!("새 제안 {made}개"));
    }
    if waiting > 0 {
        block.push(format!(
            "확인이 필요한 것 {waiting}개(관리 화면 \"꿈\", 묶음 카드로도 올린다)"
        ));
    }
    // 조용한 아침에 데몬이 붙이는 줄: 적용한 교훈이나 확인이 필요한 것이 있을 때만.
    let mut quiet = Vec::new();
    if !applied.is_empty() {
        quiet.push(format!(
            "밤사이 일하는 요령을 {}개 새로 익혔습니다: {}",
            applied.len(),
            quote(&applied)
        ));
    }
    if waiting > 0 {
        quiet.push(format!(
            "확인이 필요한 것이 {waiting}개 있습니다(관리 페이지 \"꿈\"의 \"확인이 필요한 것\")."
        ));
    }
    Overnight { block, quiet }
}
