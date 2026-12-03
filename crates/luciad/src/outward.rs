//! 사람 없는 실행의 밖으로 나가는 카드(결정 0078 A3-나 1절): 메일 보내기, 일정 지우기·참석자 있는 일정, Discord 글
//! 올리기. 사람 없는 실행에 이 도구들을 보이되 부를 때마다 카드다([`crate::tools::OUTWARD_CARD_TOOLS`]).
//! 안드로이드 기기 동작은 여기에 없다: 기기는 대화와 맡긴 작업에서만 쓰고(결정 0073), 그 카드 길 그대로다.
//!
//! 메일·Discord 글은 이 길로만 받은 실행([`crate::tools::Policy::outward_only`])만 아래를 거친다. 갈래·등급으로 원래 그
//! 도구를 가진 실행(사용자가 맡긴 후속 조치·작업)은 예전 승인 카드 길 그대로다(문지기 없음).
//!
//! - 자율 멈춤이면 카드도 올리지 않는다([`admit`], 지금의 멈춤 규칙대로 스스로 시작한 실행).
//! - 묻기 문지기(거절 기억·같은 것 기다림·카드 예산, [`crate::asks::keep`])를 거친다. 열쇠: 메일은 받는 사람 전부를
//!   정렬한 것, 글은 채널, 일정은 일정 id(새 일정은 제목 앞부분).
//! - 카드 내용에 `unattended`(외부 글을 읽은 실행인지)·`defer_quiet`(방해 금지 시간에는 미룸)·`resume`(이어 하기)을
//!   싣고, 만료는 사람 없는 실행의 카드 길이다([`crate::delegation::unattended_card`]).
//! - 카드 글에는 외부 글 표시([`crate::asks::TAINTED_NOTE`])를 붙이고, [앞으로] 같은 계속 허용 버튼은 없다.

use chrono::{DateTime, Utc};
use lucia_store::Store;
use serde_json::{Value, json};

use crate::asks::Kept;
use crate::bounds::Item;

/// 자율 멈춤 중의 답.
pub const PAUSED_TEXT: &str = "하지 않았다: 자율 멈춤이 걸려 있어 사람 없는 실행은 밖으로 나가는 카드도 올리지 않는다. 필요하면 보고에 남긴다.";

/// 메일 카드에 보이는 본문 길이(글자).
pub const MAIL_BODY_SHOWN: usize = 600;

/// 사람 없는 실행이 밖으로 나가는 카드를 만들기 전에 본다: 자율 멈춤이면 거절(지금의 멈춤 규칙: 스스로 시작한
/// 실행만, [`crate::bounds::facts`]와 같다), 그다음 문지기.
#[allow(clippy::too_many_arguments)]
pub fn admit(
    store: &Store,
    tz: chrono_tz::Tz,
    item: Item,
    key: &str,
    tool: &'static str,
    run: Option<&str>,
    now: DateTime<Utc>,
) -> Result<Option<Kept>, String> {
    let mine = run.is_some_and(|r| !r.is_empty() && crate::bounds::self_started(store, r));
    if mine && crate::bounds::paused(store) {
        return Err(PAUSED_TEXT.to_owned());
    }
    crate::asks::keep(store, tz, item, key, tool, run, false, now)
}

/// 카드 내용에 사람 없는 실행 표시를 싣는다.
pub fn mark(payload: &mut Value, kept: Option<&Kept>, run: Option<&str>) {
    let tainted = kept.is_some_and(Kept::tainted)
        || run.is_some_and(|r| {
            crate::situation::is_tainted(r)
                || crate::situation::is_tainted(crate::runctx::parent(r))
        });
    payload["unattended"] = json!({ "tainted": tainted });
    payload["defer_quiet"] = json!(true);
    if let Some(run) = run {
        let resume = crate::delegation::resume_of(run);
        if !resume.is_null() {
            payload["resume"] = resume;
        }
    }
}

/// 사람 없는 실행의 카드 만료(미룬 것은 3일).
pub fn expires(
    store: &Store,
    tz: chrono_tz::Tz,
    kept: Option<&Kept>,
    now: DateTime<Utc>,
) -> DateTime<Utc> {
    let normal = crate::delegation::unattended_card(store, tz, now);
    kept.map_or(normal, |k| k.expires(normal, now))
}

/// 사람 없는 실행이 올린 카드인가, 그렇다면 외부 글을 읽은 실행인가.
pub fn unattended(payload: &Value) -> Option<bool> {
    payload
        .get("unattended")
        .filter(|v| v.is_object())
        .map(|v| v["tainted"].as_bool().unwrap_or(false))
}

/// 카드 끝에 붙일 줄(사람 없는 실행의 카드만): 누가 청했는지와 외부 글 표시.
pub fn card_note(payload: &Value) -> Option<String> {
    let tainted = unattended(payload)?;
    let mut s = String::from("사람 없는 실행이 청했습니다.");
    if tainted {
        s.push(' ');
        s.push_str(crate::asks::TAINTED_NOTE);
    }
    Some(s)
}

/// 사람 없는 실행이 청한 카드를 마무리한다: 계속 허용 단추를 빼고, 끝에 누가 청했는지와 외부 글 표시를 붙인다
/// (메일 카드는 본문 끝에 이미 붙였다).
pub fn finish_card(
    approval: &lucia_store::Approval,
    mut card: lucia_core::Card,
) -> lucia_core::Card {
    let Some(note) = card_note(&approval.payload) else {
        return card;
    };
    card.buttons.retain(|b| !b.action.ends_with(":always"));
    if approval.kind != crate::approvals::KIND_MAIL_SEND {
        let note = crate::approvals::escape_markdown(&note);
        card.body = if card.body.trim().is_empty() {
            note
        } else {
            format!("{}\n\n{note}", card.body)
        };
    }
    card
}

/// 메일의 열쇠: 받는 사람(받는 사람·참조) 전부를 소문자로 정렬해 잇는다.
pub fn mail_key(to: &[String], cc: &[String]) -> String {
    let mut all: Vec<String> = to
        .iter()
        .chain(cc)
        .map(|a| a.trim().to_lowercase())
        .filter(|a| !a.is_empty())
        .collect();
    all.sort();
    all.dedup();
    all.join(",")
}

/// Discord 카드의 열쇠: 글은 채널, 관리 동작은 동작과 대상.
pub fn post_key(payload: &Value) -> String {
    let s = |k: &str| payload[k].as_str().unwrap_or("").trim().to_owned();
    if s("op") == "post" {
        return s("channel");
    }
    let target = ["channel", "user", "role", "message"]
        .into_iter()
        .map(s)
        .find(|v| !v.is_empty())
        .unwrap_or_default();
    format!("{}:{target}", s("op"))
}

/// 메일 본문의 카드 글: 앞 600자와 전체 길이.
pub fn mail_body_shown(body: &str) -> String {
    let total = body.chars().count();
    if total <= MAIL_BODY_SHOWN {
        return format!("{body}\n\n(본문 전체 {total}자)");
    }
    let head: String = body.chars().take(MAIL_BODY_SHOWN).collect();
    format!("{head}…\n\n(본문 전체 {total}자 가운데 앞 {MAIL_BODY_SHOWN}자)")
}

#[cfg(test)]
#[path = "outward_tests.rs"]
mod tests;
