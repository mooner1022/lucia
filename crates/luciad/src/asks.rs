//! 묻기(결정 0078 A3): 사람 없는 실행이 틀 밖의 일을 카드로 청하는 길.
//!
//! - **묻기 카드**([`KIND_BOUNDS_ASK`]): 틀이 "묻기"인데 카드 길이 없던 도구가 그 호출을 고정해 카드로 올리고 곧바로
//!   답한다(실행은 멈추지 않는다). 승인하면 데몬이 고정한 그 호출을 그대로 한다(`kind`). 단추는 [이번만] /
//!   [앞으로 이런 건 알아서](넓힐 수 있을 때만, [`widen_offer`]) / [안 됨].
//! - **문지기**([`admit`]): 사람 없는 실행이 확인 카드(묻기 카드, 위임 밖 사이트, 보류한 쓰기, 캘린더 묻기, 감시 제안,
//!   브라우저 동작)를 올리기 전에 본다: 30일 안에 거절한 같은 종류(`(item, key)`)면 카드 없이 거절 사실로 답하고,
//!   같은 종류가 이미 기다리면 새로 만들지 않고, 카드 예산(실행·작업 하나에 [`DEFAULT_PER_RUN`]장, 하루
//!   [`DEFAULT_PER_DAY`]장)을 넘으면 미룬다. 사람이 대화 중인 실행의 카드는 문지기를 거치지 않는다(꼬리표가 없다).
//! - **꼬리표**(`ask_cards`): 문지기를 지난 카드에 붙인다. 거절([`note_refusal`])·예산·관리 화면 "자율"의 "묻기"가
//!   이것을 본다. 미룬 것은 다음 날 예산이 열리면 오래된 것부터 카드로 올린다([`release_deferred`]).

mod call;
mod kind;
pub mod wait;

pub use call::{
    CALL, Call, REPLAY, Replay, Replayed, Replaying, askable, note_written, on_card, outcome,
    replay_gate, replaying, set_replayer, written,
};
pub use kind::BoundsAskKind;

use chrono::{DateTime, Duration, Utc};
use lucia_store::{Approval, AskCard, AskRefusal, NewAskCard, NewAskRefusal, Store};

use crate::bounds::{Bounds, Item, Kind, Level};

/// 묻기 카드(결정 0078 A3): 틀이 "묻기"인 도구 호출 하나. 승인 = 데몬이 그 호출을 그대로 한다, 거절 = 하지 않고
/// 거절 기억에 적는다, 만료 = 하지 않는다(거절이 아니다).
pub const KIND_BOUNDS_ASK: &str = "bounds_ask";

/// 거절을 기억하는 날 수.
pub const REFUSAL_DAYS: i64 = 30;
/// 예산을 넘어 미룬 것의 수명(일).
pub const DEFERRED_DAYS: i64 = 3;

/// 설정 키: 실행(작업) 하나가 올릴 수 있는 확인 카드 수.
pub const PER_RUN_KEY: &str = "asks.per_run";
/// 설정 키: 하루에 올릴 수 있는 확인 카드 수.
pub const PER_DAY_KEY: &str = "asks.per_day";
/// 실행(작업) 하나의 카드 수 기본값(계획서 4.8 [제안]).
pub const DEFAULT_PER_RUN: usize = 5;
/// 하루 카드 수 기본값(계획서 4.8 [제안]).
pub const DEFAULT_PER_DAY: usize = 10;
/// 고를 수 있는 실행 하나의 카드 수.
pub const PER_RUN_RANGE: (usize, usize) = (1, 20);
/// 고를 수 있는 하루 카드 수.
pub const PER_DAY_RANGE: (usize, usize) = (1, 50);

/// 사용자가 카드로 승인해 데몬이 한 일의 장부 수준 칸(`autonomy_actions.level`).
pub const APPROVED: &str = "approved";

fn limit(store: &Store, key: &str, default: usize, range: (usize, usize)) -> usize {
    store
        .setting(key)
        .ok()
        .flatten()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .filter(|n| (range.0..=range.1).contains(n))
        .unwrap_or(default)
}

/// 실행(작업) 하나가 올릴 수 있는 확인 카드 수.
pub fn per_run(store: &Store) -> usize {
    limit(store, PER_RUN_KEY, DEFAULT_PER_RUN, PER_RUN_RANGE)
}

/// 하루에 올릴 수 있는 확인 카드 수.
pub fn per_day(store: &Store) -> usize {
    limit(store, PER_DAY_KEY, DEFAULT_PER_DAY, PER_DAY_RANGE)
}

/// 카드 예산을 고친다(관리 화면). 범위 밖이면 까닭. 바뀌었으면 `true`, 활동 기록에 남긴다.
pub fn set_limits(
    store: &Store,
    per_run_cards: usize,
    per_day_cards: usize,
    by: &str,
    now: DateTime<Utc>,
) -> Result<bool, String> {
    let (rmin, rmax) = PER_RUN_RANGE;
    let (dmin, dmax) = PER_DAY_RANGE;
    if !(rmin..=rmax).contains(&per_run_cards) {
        return Err(format!("실행 하나의 카드 수는 {rmin}~{rmax}장이다"));
    }
    if !(dmin..=dmax).contains(&per_day_cards) {
        return Err(format!("하루 카드 수는 {dmin}~{dmax}장이다"));
    }
    if per_run(store) == per_run_cards && per_day(store) == per_day_cards {
        return Ok(false);
    }
    store
        .set_setting(PER_RUN_KEY, &per_run_cards.to_string(), now)
        .and_then(|()| store.set_setting(PER_DAY_KEY, &per_day_cards.to_string(), now))
        .map_err(|e| e.to_string())?;
    let _ = store.add_activity(
        "bounds",
        &format!("카드 예산을 고쳤다({by}): 실행 하나에 {per_run_cards}장, 하루 {per_day_cards}장"),
        None,
        now,
    );
    Ok(true)
}

/// 오늘(데몬 시간대 자정부터) 올린 확인 카드 수.
pub fn today_count(store: &Store, tz: chrono_tz::Tz, now: DateTime<Utc>) -> usize {
    store
        .asks_asked_since(crate::bounds::midnight(tz, now))
        .unwrap_or(0)
}

/// 카드 예산을 세는 단위: 작업의 실행이면 작업 id(이어 연 실행도 같은 작업으로 센다), 아니면 뿌리 실행 id.
pub fn scope_of(run: &str) -> String {
    let base = crate::runctx::parent(run);
    crate::tasks::task_of_run(base)
        .map(str::to_owned)
        .unwrap_or_else(|| base.to_owned())
}

/// 승인 종류의 이름(관리 화면 "묻기"의 줄).
pub fn kind_label(kind: &str) -> &'static str {
    match kind {
        KIND_BOUNDS_ASK => "묻기 카드",
        crate::delegation::KIND_SITE_EGRESS => "사이트 열기",
        crate::approvals::KIND_HELD_WRITE => "보류한 쓰기",
        crate::approvals::KIND_BROWSER_ACTION => "브라우저 동작",
        crate::approvals::KIND_WATCH_REVIEW => "감시 제안",
        crate::calendar::KIND => "캘린더",
        // 밖으로 나가는 카드(결정 0078 A3-나 1절).
        crate::approvals::KIND_MAIL_SEND => "메일 보내기",
        crate::discord_tools::KIND_DISCORD_ACTION => "Discord 글",
        crate::approvals::KIND_ANDROID_ACTION => "기기 동작",
        // 한 번에 묻기(결정 0078 A3 2절).
        crate::bounds_request::KIND => "한 번에 묻기",
        _ => "확인 카드",
    }
}

/// 항목 이름("영역 동작"). 모르는 id는 그대로.
pub fn item_label(id: &str) -> String {
    Item::parse(id).map_or_else(
        || id.to_owned(),
        |item| {
            let spec = item.spec();
            format!("{} {}", spec.area, spec.action)
        },
    )
}

/// [앞으로 이런 건 알아서]를 보일 수 있으면 카드에 보일 글. 넓히는 단위는 항목 하나이고, 묻기 → 하고 알림 한 단계다.
/// 그 항목의 가장 넓은 수준이 하고 알림 이상이고, 지금 묻기이고, 외부 글을 읽은 실행이 청한 것이 아니고, 엄격 모드가
/// 아니고, 틀이 깨지지 않았을 때만.
pub fn widen_offer(bounds: &Bounds, strict: bool, item: Item, tainted: bool) -> Option<String> {
    if strict || tainted || bounds.broken {
        return None;
    }
    let Kind::Leveled { widest, .. } = item.spec().kind else {
        return None;
    };
    if widest.min(item.spec().nature.widest()) < Level::Notify {
        return None;
    }
    if bounds.chosen(item)? != Level::Ask {
        return None;
    }
    Some(format!(
        "앞으로 ‘{}’은(는) 묻지 않고 하고, 한 뒤에 알립니다(되돌릴 수 있습니다). 관리 화면 ‘자율’에서 되돌릴 수 있습니다.",
        item_label(item.id())
    ))
}

/// 외부 글을 읽은 실행이 청한 카드에 붙이는 한 줄.
pub const TAINTED_NOTE: &str =
    "밖에서 온 글(메일·웹)을 읽은 실행이 청했습니다. 내용을 확인하고 정해 주세요.";

/// 30일 안에 거절한 같은 종류(지운 것은 빼고).
pub fn refused(store: &Store, item: Item, key: &str, now: DateTime<Utc>) -> Option<AskRefusal> {
    store
        .ask_refused_since(item.id(), key, now - Duration::days(REFUSAL_DAYS))
        .ok()
        .flatten()
}

/// 거절한 것을 다시 청했을 때 모델에게 돌려줄 말.
pub fn refused_text(r: &AskRefusal, tz: chrono_tz::Tz) -> String {
    format!(
        "하지 않았다: 사용자가 {}에 같은 것을 거절했다. 같은 것을 다시 청하지 않는다. 필요하면 다음 대화에서 사용자에게 말로 묻는다.",
        r.at.with_timezone(&tz).format("%Y-%m-%d")
    )
}

/// 카드를 올렸을 때 모델에게 돌려줄 말.
pub const POSTED_TEXT: &str = "카드를 올렸다(사용자가 정한다). 이 부분은 접어 두고 나머지를 계속한다. 같은 것을 다시 청하지 않는다.";
/// 예산을 넘어 미뤘을 때 모델에게 돌려줄 말.
pub const DEFERRED_TEXT: &str =
    "오늘은 물을 수 있는 수를 넘었다. 아침에 모아서 묻는다. 이 부분은 접어 두고 나머지를 한다.";
/// 같은 종류가 이미 기다릴 때 모델에게 돌려줄 말.
pub const PENDING_TEXT: &str = "같은 것을 묻는 카드가 이미 사용자에게 가 있다(이미 물어 두었다). 다시 청하지 않고 나머지를 계속한다.";

/// 대상이 없는 호출의 같은 종류 열쇠: 도구 이름 + 주된 글을 정규화(소문자, 공백 접기)한 앞 40자(가린 뒤). 글이 없으면
/// 도구 이름.
pub fn text_key(tool: &str, text: &str) -> String {
    let norm = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    let head: String = norm.chars().take(TEXT_KEY_CHARS).collect();
    if head.is_empty() {
        return tool.to_owned();
    }
    format!("{tool}:{}", crate::mask::global().mask(&head))
}

/// [`text_key`]가 쓰는 글자 수.
pub const TEXT_KEY_CHARS: usize = 40;

/// 사람 없는 실행이 청하는 확인 카드 하나.
#[derive(Debug, Clone)]
pub struct Ask<'a> {
    pub item: Item,
    /// 같은 종류 열쇠(대상의 이름·id·호스트, 없으면 항목 id).
    pub key: &'a str,
    pub tool: &'a str,
    pub run: &'a str,
    pub tainted: bool,
}

/// 문지기의 답.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Admit {
    /// 카드로 올린다.
    Post,
    /// 예산을 넘어 미룬다(승인 줄은 만든다).
    Defer,
    /// 30일 안에 거절했다: 카드 없이 이 말로 답한다.
    Refused(String),
    /// 같은 종류가 이미 기다린다(그 승인 id).
    Pending(String),
}

/// 사람 없는 실행의 확인 카드를 올리기 전에 본다: 거절 기억, 같은 종류의 기다리는 카드, 카드 예산.
pub fn admit(store: &Store, tz: chrono_tz::Tz, ask: &Ask<'_>, now: DateTime<Utc>) -> Admit {
    if let Some(r) = refused(store, ask.item, ask.key, now) {
        return Admit::Refused(refused_text(&r, tz));
    }
    if let Ok(Some(id)) = store.ask_pending_same(ask.item.id(), ask.key) {
        return Admit::Pending(id);
    }
    let scope = scope_of(ask.run);
    let in_scope = store.asks_asked_in_scope(&scope).unwrap_or(0);
    if in_scope >= per_run(store) || today_count(store, tz, now) >= per_day(store) {
        return Admit::Defer;
    }
    Admit::Post
}

/// 문지기를 지난 카드에 꼬리표를 붙인다(`deferred`면 미룬 것으로).
pub fn tag(store: &Store, approval_id: &str, ask: &Ask<'_>, deferred: bool, now: DateTime<Utc>) {
    let scope = scope_of(ask.run);
    let tagged = store.add_ask_card(
        &NewAskCard {
            approval_id,
            item: ask.item.id(),
            key: ask.key,
            tool: ask.tool,
            scope: &scope,
            run_id: Some(ask.run),
            tainted: ask.tainted,
            deferred,
        },
        now,
    );
    if let Err(err) = tagged {
        tracing::warn!(%err, approval_id, "묻기 꼬리표를 붙이지 못했다");
    }
}

/// 미룬 요청의 만료(3일).
pub fn deferred_expiry(now: DateTime<Utc>) -> DateTime<Utc> {
    now + Duration::days(DEFERRED_DAYS)
}

/// 거절된 확인 카드를 거절 기억에 적는다(꼬리표가 있는 것만: 사람 없는 실행이 청한 것). 만료는 부르지 않는다.
pub fn note_refusal(store: &Store, approval: &Approval, now: DateTime<Utc>) {
    // 한 번에 묻기(결정 0078 A3 2절): 묶음의 항목마다 적는다.
    if approval.kind == crate::bounds_request::KIND {
        crate::bounds_request::note_refusals(store, approval, now);
        return;
    }
    let Ok(Some(card)) = store.ask_card(&approval.id) else {
        return;
    };
    let summary = crate::mask::global().mask(&approval.summary);
    let noted = store.add_ask_refusal(
        &NewAskRefusal {
            item: &card.item,
            tool: &card.tool,
            key: &card.key,
            summary: &summary,
            run_id: approval.run_id.as_deref(),
            card_id: Some(&approval.id),
        },
        now,
    );
    if let Err(err) = noted {
        tracing::warn!(%err, id = %approval.id, "거절을 기억하지 못했다");
    }
}

/// 다음 날 예산이 열렸으면 어제까지 미룬 것을 오래된 것부터 올릴 차례로 둔다(꼬리표에 올린 때를 적는다). 오늘 미룬
/// 것은 오늘 올리지 않는다(실행 하나의 상한으로 미룬 것도 다음 날 아침에 모아 묻는다). 올릴 승인 id들.
pub fn release_deferred(store: &Store, tz: chrono_tz::Tz, now: DateTime<Utc>) -> Vec<String> {
    if !release_time(store, tz, now) {
        return Vec::new();
    }
    let cap = per_day(store);
    let today = crate::bounds::midnight(tz, now);
    let mut used = today_count(store, tz, now);
    let mut out = Vec::new();
    for card in store.asks_deferred().unwrap_or_default() {
        if used >= cap {
            break;
        }
        if card.deferred_at.is_none_or(|t| t >= today) {
            continue;
        }
        if store.release_ask(&card.approval_id, now).unwrap_or(false) {
            used += 1;
            out.push(card.approval_id);
        }
    }
    out
}

/// 미룬 것을 올릴 때가 됐는가(카드 종류와 상관없이 같은 규칙): 방해 금지 시간이 아니고, 아침 브리핑 일정이 켜져
/// 있으면 오늘 브리핑이 돈 뒤. 브리핑이 오늘 돌지 않았으면(꺼졌거나 실패) 정오부터는 올린다(3일 만료까지 쌓이지 않게).
pub fn release_time(store: &Store, tz: chrono_tz::Tz, now: DateTime<Utc>) -> bool {
    use chrono::Timelike as _;
    if crate::autonomy::quiet_hours(store).is_some_and(|q| q.contains(now, tz)) {
        return false;
    }
    let briefing = crate::worker::actions::MORNING_BRIEFING;
    let scheduled = store
        .enabled_schedules()
        .unwrap_or_default()
        .iter()
        .any(|s| s.action == briefing);
    if !scheduled {
        return true;
    }
    let ran_today = store
        .setting(&crate::worker::last_run_key(briefing))
        .ok()
        .flatten()
        .and_then(|json| serde_json::from_str::<crate::worker::LastRun>(&json).ok())
        .is_some_and(|r| r.at >= crate::bounds::midnight(tz, now));
    ran_today || now.with_timezone(&tz).hour() >= RELEASE_FALLBACK_HOUR
}

/// 아침 브리핑이 오늘 돌지 않았을 때 미룬 것을 올리기 시작하는 시(데몬 시간대).
pub const RELEASE_FALLBACK_HOUR: u32 = 12;

/// 관리 화면 "자율"의 "묻기"에서 누른 단추.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verb {
    /// [이번만]: 그 일만 한다.
    Once,
    /// [앞으로 이런 건 알아서](묻기 카드) / [이 사이트 계속 허용](위임 밖 사이트).
    Always,
    /// [안 됨]: 하지 않고 거절 기억에 적는다.
    Deny,
}

/// 관리 화면에서 기다리는 묻기에 답하는 길(승인 데스크가 붙인다). 답한 결과 글 또는 까닭.
pub trait Decider: Send + Sync {
    fn decide<'a>(
        &'a self,
        id: &'a str,
        verb: Verb,
    ) -> crate::browser::BoxFut<'a, Result<String, String>>;
}

fn decider_slot() -> &'static std::sync::OnceLock<std::sync::Arc<dyn Decider>> {
    static D: std::sync::OnceLock<std::sync::Arc<dyn Decider>> = std::sync::OnceLock::new();
    &D
}

/// 데몬의 승인 데스크를 관리 화면의 답하는 길로 붙인다(한 번만).
pub fn set_decider(desk: std::sync::Arc<dyn Decider>) {
    let _ = decider_slot().set(desk);
}

/// 붙어 있는 답하는 길.
pub fn decider() -> Option<std::sync::Arc<dyn Decider>> {
    decider_slot().get().cloned()
}

/// 미뤄 두고 아직 올리지 않은 요청인가(승인 데스크가 카드를 올리기 전에 본다).
pub fn held_back(store: &Store, approval_id: &str) -> bool {
    store
        .ask_card(approval_id)
        .ok()
        .flatten()
        .is_some_and(|c| c.deferred())
}

// ---- 아침 브리핑(카드 예산을 넘어 미룬 것) ----

/// 기다리는 묻기 가운데 예산을 넘어 미뤘던 것(아직 미룬 것과, 미뤘다가 오늘 올린 것).
fn deferred_pending(store: &Store) -> Vec<(AskCard, Approval)> {
    store
        .asks_pending()
        .unwrap_or_default()
        .into_iter()
        .filter(|c| c.deferred_at.is_some())
        .filter_map(|c| {
            let a = store.approval(&c.approval_id).ok().flatten()?;
            Some((c, a))
        })
        .collect()
}

/// 브리핑의 `<autonomy>` 블록에 "묻지 못하고 미룬 것 N건" 줄과 한 줄들을 더한다. 없으면 그대로.
pub fn with_deferred(store: &Store, tz: chrono_tz::Tz, block: Option<String>) -> Option<String> {
    let rows = deferred_pending(store);
    if rows.is_empty() {
        return block;
    }
    let lines: Vec<String> = rows
        .iter()
        .take(5)
        .map(|(c, a)| {
            format!(
                "- {} ({}, {} 청함)",
                crate::context::escape(&a.summary),
                crate::context::escape(&item_label(&c.item)),
                a.requested_at.with_timezone(&tz).format("%m-%d %H:%M")
            )
        })
        .collect();
    let text = format!(
        "묻지 못하고 미룬 것 {}건(카드 예산을 넘어 미뤘다가 아침에 모아 묻는다. 관리 페이지 \"자율\"의 \"묻기\"에서도 답할 수 있다):\n{}",
        rows.len(),
        lines.join("\n")
    );
    Some(match block {
        Some(b) => format!("{b}\n{text}"),
        None => text,
    })
}

/// 새 소식이 없는 아침의 한 줄에 미룬 묻기의 건수를 더한다.
pub fn with_deferred_line(store: &Store, line: Option<String>) -> Option<String> {
    let n = deferred_pending(store).len();
    if n == 0 {
        return line;
    }
    let text = format!(
        "카드 예산을 넘어 묻지 못하고 미룬 것 {n}건을 아침에 모아 묻습니다(관리 페이지 \"자율\"의 \"묻기\"에서도 답할 수 있습니다)."
    );
    Some(match line {
        Some(l) => format!("{l} {text}"),
        None => text,
    })
}

// ---- 이어 가기: 사용자가 맡긴 작업의 "카드 기다림" ----

/// 작업 세션을 카드 결과로 이어 열 때 요청 글의 머리(작업 줄이 사용자 말과 가른다).
pub const RESUME_MARK: &str = "[카드 결과] ";

/// 작업의 실행이 끝났을 때 그 작업이 카드로 올리고 답을 기다리는 것이 있는가(미룬 것은 기다리지 않는다).
pub fn task_waits(store: &Store, task: &str) -> bool {
    store.asks_open_in_scope(task).unwrap_or(0) > 0
}

/// "카드 기다림"인 작업을 이어 열 때인가: 기다리는 카드가 없고 알리지 않은 결과가 있다(알린 것으로 적지 않는다).
/// 승인되어 데몬이 아직 실행하는 중인 카드가 있으면 그 결과가 적힐 때까지 기다린다.
pub fn task_ready(store: &Store, task: &str) -> bool {
    if task_waits(store, task) {
        return false;
    }
    let cards = store.asks_unreported_in_scope(task).unwrap_or_default();
    let now = Utc::now();
    !cards.is_empty()
        && !cards.iter().any(|c| {
            store
                .approval(&c.approval_id)
                .ok()
                .flatten()
                .is_some_and(|a| executing(&a, now))
        })
}

fn queued() -> &'static std::sync::Mutex<std::collections::HashSet<String>> {
    static Q: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<String>>> =
        std::sync::OnceLock::new();
    Q.get_or_init(Default::default)
}

/// 이어 열기를 작업 줄에 넣는다고 적는다. 이미 넣었으면 `false`(주기 점검이 두 번 넣지 않게. 데몬이 다시 뜨면 비어서
/// 다시 넣는다).
pub fn queue_resume(task: &str) -> bool {
    queued()
        .lock()
        .map(|mut q| q.insert(task.to_owned()))
        .unwrap_or(false)
}

/// 작업 줄이 이어 열기를 받아 들었다.
pub fn resume_taken(task: &str) {
    if let Ok(mut q) = queued().lock() {
        q.remove(task);
    }
}

/// 승인된 카드를 데몬이 아직 실행하는 중으로 보는 시간(승인 → 실행 → 결과 적기 사이). 이 안에는 결과를 알리지 않고
/// 기다린다.
const EXECUTING_SECS: i64 = 90;

/// 답이 왔지만 데몬이 아직 실행하는 중인가(승인됨, 결과는 아직).
pub(crate) fn executing(a: &Approval, now: DateTime<Utc>) -> bool {
    a.status == lucia_store::ApprovalStatus::Approved
        && a.decided_at
            .is_some_and(|at| now - at < Duration::seconds(EXECUTING_SECS))
}

/// 이 작업이 올린 카드 가운데 답이 왔고 아직 알리지 않은 것의 결과 줄들. 알린 것으로 적는다. 데몬이 아직 실행하는
/// 중인 것은 건너뛴다(다음에 알린다).
pub(crate) fn result_lines(store: &Store, task: &str, now: DateTime<Utc>) -> Vec<String> {
    let cards = store.asks_unreported_in_scope(task).unwrap_or_default();
    let mut lines = Vec::new();
    for c in &cards {
        let Ok(Some(a)) = store.approval(&c.approval_id) else {
            continue;
        };
        if executing(&a, now) {
            continue;
        }
        let result = crate::mask::global().mask(a.result.as_deref().unwrap_or(""));
        let line = match a.status {
            lucia_store::ApprovalStatus::Denied => format!("거절됐다(하지 않았다): {}", a.summary),
            lucia_store::ApprovalStatus::Expired => {
                format!("답이 없어 만료됐다(하지 않았다): {}", a.summary)
            }
            lucia_store::ApprovalStatus::Sent => format!("승인되어 했다: {} — {result}", a.summary),
            _ => format!("승인됐지만 하지 못했다: {} — {result}", a.summary),
        };
        lines.push(format!("- {line}"));
        let _ = store.mark_ask_reported(&c.approval_id, now);
    }
    lines
}

/// 작업의 실행이 끝났을 때: 실행 도중에 승인된 카드가 있는데 그 결과를 그 실행이 받지 못했는가(결정 0084). 그러면
/// 완료 확인으로 넘기지 않고 그 결과로 같은 세션을 이어 연다. 거절·만료만 남았으면 이어 열 까닭이 없으니 알린 것으로
/// 적고 `false`.
pub fn task_missed_approval(store: &Store, task: &str, now: DateTime<Utc>) -> bool {
    let cards = store.asks_unreported_in_scope(task).unwrap_or_default();
    let approved = cards.iter().any(|c| {
        store
            .approval(&c.approval_id)
            .ok()
            .flatten()
            .is_some_and(|a| {
                matches!(
                    a.status,
                    lucia_store::ApprovalStatus::Approved
                        | lucia_store::ApprovalStatus::Sent
                        | lucia_store::ApprovalStatus::Failed
                )
            })
    });
    if !approved {
        for c in &cards {
            let _ = store.mark_ask_reported(&c.approval_id, now);
        }
    }
    approved
}

/// "카드 기다림"인 작업의 카드가 모두 정해졌으면 이어 열 요청 글(머리 [`RESUME_MARK`]). 알린 것으로 적는다(작업 줄이
/// 이어 열 때 부른다).
pub fn task_results(store: &Store, task: &str, now: DateTime<Utc>) -> Option<String> {
    if task_waits(store, task) {
        return None;
    }
    let lines = result_lines(store, task, now);
    // 알릴 결과가 없으면 열지 않는다(이미 넣은 이어 열기를 주기 점검이 다시 넣지 않게).
    if lines.is_empty() {
        return None;
    }
    Some(format!(
        "{RESUME_MARK}이 작업이 올린 카드에 답이 왔다. {RESULT_RULE} 이 결과로 이어서 마무리하고 보고한다.\n{}",
        lines.join("\n")
    ))
}

/// 카드 결과를 받은 실행이 할 일(이어 열 때와 도구 호출 안에서 기다렸을 때 같은 글).
pub const RESULT_RULE: &str = "승인되어 데몬이 한 일(메일·글·일정·브라우저 동작 등)은 다시 하지 않는다. 허용만 받은 것(사이트 열기, 이 작업에만 허용)은 이제 통하니 막혔던 호출을 다시 한다. 거절·만료된 것은 하지 않는다.";

// ---- 이미 있던 확인 카드 종류의 문지기(위임 밖 사이트, 보류한 쓰기, 캘린더, 감시 제안, 브라우저 동작) ----

/// 문지기를 지난 사람 없는 실행의 카드 한 장(만든 뒤 [`Kept::tag`]로 꼬리표를 붙인다).
#[derive(Debug, Clone)]
pub struct Kept {
    item: Item,
    key: String,
    tool: &'static str,
    run: String,
    tainted: bool,
    /// 카드 예산을 넘어 미룬다(카드를 올리지 않는다).
    pub deferred: bool,
}

impl Kept {
    /// 승인 요청의 만료: 미룬 것은 3일.
    pub fn expires(&self, normal: DateTime<Utc>, now: DateTime<Utc>) -> DateTime<Utc> {
        if self.deferred {
            deferred_expiry(now).max(normal)
        } else {
            normal
        }
    }

    /// 외부 글을 읽은 실행이 청했다.
    pub fn tainted(&self) -> bool {
        self.tainted
    }

    /// 만든 승인 요청에 꼬리표를 붙인다. 미룬 것이면 만료를 3일 뒤까지 늦춘다(다음 날 올라간 뒤에도 답할 시간이 있게).
    pub fn tag(&self, store: &Store, approval_id: &str, now: DateTime<Utc>) {
        if self.deferred {
            let _ = store.extend_approval_expiry(approval_id, deferred_expiry(now));
        }
        let ask = Ask {
            item: self.item,
            key: &self.key,
            tool: self.tool,
            run: &self.run,
            tainted: self.tainted,
        };
        tag(store, approval_id, &ask, self.deferred, now);
    }
}

/// 사람 없는 실행이 확인 카드를 만들기 전에 본다. 사람이 대화 중이거나 실행을 모르면 `Ok(None)`(문지기를 거치지 않고
/// 꼬리표도 없다). 거절 기억·같은 종류가 기다림이면 모델에게 돌려줄 말.
#[allow(clippy::too_many_arguments)]
pub fn keep(
    store: &Store,
    tz: chrono_tz::Tz,
    item: Item,
    key: &str,
    tool: &'static str,
    run: Option<&str>,
    human: bool,
    now: DateTime<Utc>,
) -> Result<Option<Kept>, String> {
    let Some(run) = run.filter(|r| !r.is_empty() && !human) else {
        return Ok(None);
    };
    let key = if key.trim().is_empty() {
        tool
    } else {
        key.trim()
    };
    let tainted = call::tainted(run);
    let ask = Ask {
        item,
        key,
        tool,
        run,
        tainted,
    };
    let deferred = match admit(store, tz, &ask, now) {
        Admit::Refused(text) => return Err(text),
        Admit::Pending(_) => return Err(PENDING_TEXT.to_owned()),
        Admit::Post => false,
        Admit::Defer => true,
    };
    Ok(Some(Kept {
        item,
        key: key.to_owned(),
        tool,
        run: run.to_owned(),
        tainted,
        deferred,
    }))
}

/// 지금 도구 호출이 사람 없는 실행의 것이면 그 실행 id(장부의 호출자에서).
pub fn unattended_run() -> Option<String> {
    crate::bounds::ACTOR
        .try_with(|a| (!a.human).then(|| a.run.clone()).flatten())
        .ok()
        .flatten()
}

/// 보류한 쓰기(인젝션 검사에 걸린 기억·후속 조치 쓰기)의 문지기. 기억은 이름, 후속 조치는 도구 이름이 열쇠다.
pub fn held_write_keep(
    store: &Store,
    tz: chrono_tz::Tz,
    payload: &serde_json::Value,
    now: DateTime<Utc>,
) -> Result<Option<Kept>, String> {
    let Some(run) = unattended_run() else {
        return Ok(None);
    };
    let memory = payload["type"].as_str() == Some("memory");
    let (item, key) = if memory {
        let item = if payload["section"].as_str() == Some("me") {
            Item::MemorySelf
        } else {
            Item::MemoryTopic
        };
        (item, payload["name"].as_str().unwrap_or("").to_owned())
    } else {
        (
            Item::Upkeep,
            text_key("followup_create", payload["task"].as_str().unwrap_or("")),
        )
    };
    keep(
        store,
        tz,
        item,
        &key,
        crate::approvals::KIND_HELD_WRITE,
        Some(&run),
        false,
        now,
    )
}

#[cfg(test)]
mod tests;
