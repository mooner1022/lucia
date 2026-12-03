//! 의제의 깨울 조건과 다시 볼 때를 코드가 지켜본다(결정 0078 A2-라 라-2, 모델 없음). 숙고가 켜져 있을 때 워커의
//! 60초 확인(`engine::ponder`)이 부른다.
//!
//! - 조건이 맞으면 숙고를 깨우고(`agenda:<id>`) 깨운 때(`wake_fired_at`)를 적는다. Lucia가 wake를 다시 걸 때까지
//!   다시 깨우지 않는다(저장소가 wake를 고칠 때 비운다).
//! - 시각·마감·작업·카드는 바로 깨우고(`agenda_now`), 메일·상황판·자리에 옴은 모은다(`agenda`).
//! - 다시 볼 때(`review_at`)가 지난 열린 항목은 그 review_at마다 한 번 깨운다(`agenda:<id>:review:<때>`, 모은다).
//! - 가리키는 작업·카드·상황판 항목이 없어졌으면 맞은 것으로 보고 "가리키던 것이 없어졌다"로 깨운다.
//! - 메일·상황판 조건은 조건을 건 때(`wake_set_at`) 뒤의 것만 본다.
//!
//! 판단은 순수 함수([`matched`], [`check`])이고 저장소를 읽는 것은 [`Look`] 뒤에 둔다(시험이 가짜로 바꾼다).

use chrono::{DateTime, Duration, Utc};
use chrono_tz::Tz;
use lucia_core::TaskStatus;
use lucia_store::{AgendaItem, ApprovalStatus, Store};

use super::{Wake, local, wakes_of};

/// 바로 깨우는 의제 깨움의 종류.
pub const NOW_KIND: &str = "agenda_now";
/// 모으는 의제 깨움의 종류.
pub const GATHER_KIND: &str = "agenda";
/// 메일 조건이 한 번에 보는 메일 수(최근 것부터).
const MAIL_SCAN: usize = 500;
/// 깨움 글에 싣는 메일 보낸 사람·제목의 길이.
const MAIL_FIELD_MAX: usize = 60;

/// 메일 신호 하나(보낸 사람, 제목, 요약).
#[derive(Debug, Clone, Default)]
pub struct Mail {
    pub from: String,
    pub subject: String,
    pub summary: String,
}

/// 조건을 보는 데 필요한 사실. `Err`는 읽지 못한 것이다(그 조건은 이번 확인에서 건너뛴다).
/// `Ok(None)`은 가리키는 것이 없다는 뜻이다.
pub trait Look {
    fn task(&self, id: &str) -> Result<Option<TaskStatus>, String>;
    fn approval(&self, id: &str) -> Result<Option<ApprovalStatus>, String>;
    /// `since` 뒤에 받은 메일 신호(최근 것부터).
    fn mails_since(&self, since: DateTime<Utc>) -> Vec<Mail>;
    /// 상황판 항목이 `since` 뒤에 바뀐 것(바뀜 종류, 오래된 것부터). 항목이 없으면 `Ok(None)`.
    fn item_changes(&self, id: &str, since: DateTime<Utc>) -> Result<Option<Vec<String>>, String>;
    /// 사용자가 지금 자리에 있나(상태 Available).
    fn present(&self) -> bool;
}

/// 저장소로 보는 [`Look`].
pub struct StoreLook<'a> {
    pub store: &'a Store,
    pub present: bool,
}

impl Look for StoreLook<'_> {
    fn task(&self, id: &str) -> Result<Option<TaskStatus>, String> {
        self.store
            .task(id)
            .map(|t| t.map(|t| t.status))
            .map_err(|e| e.to_string())
    }

    fn approval(&self, id: &str) -> Result<Option<ApprovalStatus>, String> {
        self.store
            .approval(id)
            .map(|a| a.map(|a| a.status))
            .map_err(|e| e.to_string())
    }

    fn mails_since(&self, since: DateTime<Utc>) -> Vec<Mail> {
        self.store
            .signals_since(lucia_precheck::google::GMAIL_SOURCE, since, MAIL_SCAN)
            .unwrap_or_default()
            .into_iter()
            .map(|s| {
                let field = |k: &str| s.payload[k].as_str().unwrap_or("").to_owned();
                Mail {
                    from: field("from"),
                    subject: field("subject"),
                    summary: s.summary.clone(),
                }
            })
            .collect()
    }

    fn item_changes(&self, id: &str, since: DateTime<Utc>) -> Result<Option<Vec<String>>, String> {
        let item = self.store.situation_item(id).map_err(|e| e.to_string())?;
        if item.is_none() {
            return Ok(None);
        }
        let changes = self
            .store
            .situation_changes_of(id, since)
            .map_err(|e| e.to_string())?;
        Ok(Some(changes.into_iter().map(|c| c.change).collect()))
    }

    fn present(&self) -> bool {
        self.present
    }
}

/// 시각·마감·작업·카드 조건은 바로 깨운다.
pub fn immediate(wake: &Wake) -> bool {
    matches!(
        wake,
        Wake::At(_) | Wake::Deadline { .. } | Wake::Task(_) | Wake::Approval(_)
    )
}

fn contains(hay: &str, needle: &str) -> bool {
    hay.to_lowercase().contains(&needle.to_lowercase())
}

fn short(text: &str) -> String {
    super::one_line(text, MAIL_FIELD_MAX)
}

fn gone(what: &str, id: &str) -> String {
    format!("{what} {id}: 가리키던 것이 없어졌다")
}

/// 조건 하나가 맞았으면 무엇이 맞았는지 한 줄. `since`는 조건을 건 때(메일·상황판은 그 뒤의 것만).
pub fn matched(
    wake: &Wake,
    since: DateTime<Utc>,
    now: DateTime<Utc>,
    look: &dyn Look,
    tz: Tz,
) -> Option<String> {
    match wake {
        Wake::At(at) => (now >= *at).then(|| format!("정한 때({})가 됐다", local(*at, tz))),
        Wake::Deadline { at, before_hours } => (now >= *at - Duration::hours(*before_hours))
            .then(|| format!("마감({}) {before_hours}시간 전이 됐다", local(*at, tz))),
        Wake::Task(id) => match look.task(id).ok()? {
            None => Some(gone("작업", id)),
            Some(s) if s.is_final() => Some(format!("작업 {id}이(가) 끝났다({})", s.label())),
            Some(_) => None,
        },
        Wake::Approval(id) => match look.approval(id).ok()? {
            None => Some(gone("카드", id)),
            Some(ApprovalStatus::Pending) => None,
            Some(s) => Some(format!(
                "카드 {id}에 답이 왔다({})",
                crate::ponder::answer_label(s)
            )),
        },
        Wake::Mail { from, keyword } => {
            if from.trim().is_empty() && keyword.trim().is_empty() {
                return None;
            }
            look.mails_since(since)
                .into_iter()
                .find(|m| {
                    (from.trim().is_empty() || contains(&m.from, from.trim()))
                        && (keyword.trim().is_empty()
                            || contains(&m.subject, keyword.trim())
                            || contains(&m.summary, keyword.trim()))
                })
                .map(|m| {
                    format!(
                        "{}의 메일 ‘{}’이(가) 왔다",
                        short(&m.from),
                        short(&m.subject)
                    )
                })
        }
        Wake::Item(id) => match look.item_changes(id, since).ok()? {
            None => Some(gone("상황판", id)),
            Some(changes) => changes.last().map(|c| match c.as_str() {
                "resolve" => format!("상황판 {id}이(가) 끝났다"),
                "expire" => format!("상황판 {id}이(가) 내려졌다"),
                _ => format!("상황판 {id}이(가) 바뀌었다"),
            }),
        },
        Wake::Present => look.present().then(|| "사용자가 자리에 왔다".to_owned()),
    }
}

/// 깨울 것 하나.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    /// [`NOW_KIND`] 또는 [`GATHER_KIND`].
    pub kind: &'static str,
    pub key: String,
    pub text: String,
    /// 다시 볼 때로 깨운 것이면 `true`(적는 칸이 다르다).
    pub review: bool,
}

/// 깨움 글의 머리: "ag-id 제목".
fn head(item: &AgendaItem) -> String {
    format!(
        "{} {}",
        item.id,
        super::one_line(&item.title, super::TITLE_MAX)
    )
}

/// 열린 의제 항목 하나를 본다: 깨울 조건(아직 깨우지 않았으면)과 다시 볼 때(그 때에 아직 깨우지 않았으면).
pub fn check(item: &AgendaItem, now: DateTime<Utc>, look: &dyn Look, tz: Tz) -> Vec<Hit> {
    let mut out = Vec::new();
    if !item.is_open() {
        return out;
    }
    if item.wake_fired_at.is_none() {
        let since = item.wake_set_at.unwrap_or(item.updated_at);
        let mut what = Vec::new();
        let mut now_kind = false;
        for w in wakes_of(&item.wake) {
            if let Some(line) = matched(&w, since, now, look, tz) {
                now_kind |= immediate(&w);
                what.push(line);
            }
        }
        if !what.is_empty() {
            out.push(Hit {
                kind: if now_kind { NOW_KIND } else { GATHER_KIND },
                key: format!("agenda:{}", item.id),
                text: format!("{} — {}", head(item), what.join("; ")),
                review: false,
            });
        }
    }
    if let Some(at) = item.review_at
        && at <= now
        && item.review_fired_at.is_none_or(|f| f < at)
    {
        out.push(Hit {
            kind: GATHER_KIND,
            key: format!("agenda:{}:review:{}", item.id, at.to_rfc3339()),
            text: format!("{} — 다시 볼 때({})가 됐다", head(item), local(at, tz)),
            review: true,
        });
    }
    out
}

#[cfg(test)]
mod tests;
