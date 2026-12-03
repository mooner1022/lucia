//! 캘린더 쓰기(결정 0033, 소유자 결정: "바로 추가, 삭제는 카드").
//!
//! - **참석자 없는 내 일정**의 만들기·고치기는 로컬 쓰기다: 묻지 않고 하고, 직전 상태를 `calendar_edits`에
//!   남기고, 사람 없는 실행이면 소식으로 알린다.
//! - **참석자가 있는 일정**(만들 때 참석자를 주거나, 고칠 일정에 이미 참석자가 있거나 내가 주최하지 않은 일정)과
//!   **지우기**는 승인 카드(`calendar_write`)다. 카드에 보인 그대로 데몬이 한다. 외부 쓰기라 외부 쓰기까지 열린
//!   실행(대화, 대화 사슬의 후속 조치, 작업)에서만 요청할 수 있다.
//! - 초대 메일은 보내지 않는다(`sendUpdates=none`). Lucia가 만든 일정에는 표지(`extendedProperties.private.lucia`)를
//!   달아, 증분 확인으로 돌아온 변화를 신호 처리가 버리게 한다(결정 0031).
//! - 판단은 모두 데몬이 한다(모델이 "참석자 없음"이라고 말해도 믿지 않고 일정을 다시 읽는다).

use chrono::{DateTime, Duration, NaiveDate, Utc};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::browser::BoxFut;

/// 승인 카드 종류.
pub const KIND: &str = "calendar_write";
/// 카드 수명.
pub const CARD_HOURS: i64 = 24;
pub const TITLE_MAX: usize = 200;
pub const TEXT_MAX: usize = 2000;
pub const ATTENDEES_MAX: usize = 20;

/// `calendar_create` 인자.
#[derive(Debug, Clone, Default, Serialize, Deserialize, schemars::JsonSchema)]
pub struct CalendarCreate {
    /// 일정 제목.
    pub title: String,
    /// 시작(현지 시각 `YYYY-MM-DD HH:MM`, 하루 종일이면 `YYYY-MM-DD`).
    pub start: String,
    /// 끝(선택, 같은 꼴). 없으면 1시간(하루 종일이면 그날 하루).
    #[serde(default)]
    pub end: Option<String>,
    #[serde(default)]
    pub location: Option<String>,
    /// 메모(출처 메일 제목 등).
    #[serde(default)]
    pub description: Option<String>,
    /// 참석자 메일 주소. 주면 사용자 승인 카드로 간다(초대 메일은 보내지 않는다).
    #[serde(default)]
    pub attendees: Option<Vec<String>>,
}

/// `calendar_update` 인자. 바꿀 칸만 준다.
#[derive(Debug, Clone, Default, Serialize, Deserialize, schemars::JsonSchema)]
pub struct CalendarUpdate {
    /// 일정 ID(calendar_events의 id).
    pub id: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub start: Option<String>,
    #[serde(default)]
    pub end: Option<String>,
    #[serde(default)]
    pub location: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
}

/// `calendar_delete` 인자.
#[derive(Debug, Clone, Default, Serialize, Deserialize, schemars::JsonSchema)]
pub struct CalendarDelete {
    pub id: String,
    /// 지우는 까닭 한 줄(카드에 보인다).
    pub reason: String,
}

/// 캘린더 쓰기를 쓸 수 있는가(동의 범위). 다시 연결하기 전에는 지침에서 빼고 사용자에게 알리게 한다.
pub fn can_write(store: &lucia_store::Store) -> bool {
    store
        .setting(lucia_store::keys::GOOGLE_SCOPES)
        .ok()
        .flatten()
        .is_some_and(|g| {
            g.split_whitespace()
                .any(|x| x == crate::google_auth::SCOPE_CALENDAR_WRITE)
        })
}

/// 맥락에 붙는 캘린더 쓰기 안내(`calendar_note`).
pub fn write_note(store: &lucia_store::Store) -> String {
    if can_write(store) {
        "<calendar_note>메일 속 마감·약속이 캘린더에 없으면 calendar_create로 넣는다(참석자 없는 내 일정은 바로 된다).</calendar_note>\n".into()
    } else {
        "<calendar_note>캘린더 쓰기 권한이 아직 없다(관리 페이지에서 Google을 다시 연결해야 한다). 캘린더를 고치지 말고, 넣을 만한 일정은 알림에 적는다.</calendar_note>\n".into()
    }
}

/// 시각 하나: 하루 종일(날짜)인가 시각인가.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum When {
    Day(NaiveDate),
    At(DateTime<Utc>),
}

fn parse(text: &str, tz: Tz) -> Result<When, String> {
    let t = text.trim();
    if let Ok(d) = NaiveDate::parse_from_str(t, "%Y-%m-%d") {
        return Ok(When::Day(d));
    }
    crate::autonomy::parse_when(t, tz).map(When::At)
}

fn when_json(w: When, tz: Tz) -> Value {
    match w {
        When::Day(d) => json!({ "date": d.format("%Y-%m-%d").to_string() }),
        When::At(t) => json!({
            "dateTime": t.with_timezone(&tz).to_rfc3339(),
            "timeZone": tz.name(),
        }),
    }
}

/// 시작·끝 칸을 만든다. 끝이 없으면 1시간(하루 종일이면 다음 날, 끝 날짜는 Google 규칙대로 하루 뒤).
fn span(start: &str, end: Option<&str>, tz: Tz) -> Result<(Value, Value), String> {
    let s = parse(start, tz)?;
    let e = match end.map(str::trim).filter(|e| !e.is_empty()) {
        Some(e) => parse(e, tz)?,
        None => match s {
            When::Day(d) => When::Day(d),
            When::At(t) => When::At(t + Duration::hours(1)),
        },
    };
    let e = match (s, e) {
        (When::Day(_), When::Day(d)) => When::Day(d + Duration::days(1)),
        (When::At(a), When::At(b)) if b > a => When::At(b),
        (When::At(_), When::At(_)) => return Err("끝이 시작보다 뒤여야 한다".into()),
        _ => return Err("시작과 끝은 둘 다 날짜이거나 둘 다 시각이어야 한다".into()),
    };
    if let (When::Day(a), When::Day(b)) = (s, e)
        && b <= a
    {
        return Err("끝 날짜가 시작보다 뒤여야 한다".into());
    }
    Ok((when_json(s, tz), when_json(e, tz)))
}

fn clip(text: &str, max: usize) -> String {
    text.trim().chars().take(max).collect()
}

/// 만들 일정의 본문. Lucia 표지를 단다.
pub fn create_body(args: &CalendarCreate, tz: Tz) -> Result<Value, String> {
    let title = clip(&args.title, TITLE_MAX);
    if title.is_empty() {
        return Err("제목이 필요하다".into());
    }
    let (start, end) = span(&args.start, args.end.as_deref(), tz)?;
    let mut body = json!({
        "summary": title,
        "start": start,
        "end": end,
        "extendedProperties": { "private": { lucia_precheck::google::LUCIA_EVENT_MARK: "1" } },
    });
    if let Some(l) = args
        .location
        .as_deref()
        .map(|l| clip(l, TITLE_MAX))
        .filter(|l| !l.is_empty())
    {
        body["location"] = json!(l);
    }
    if let Some(d) = args
        .description
        .as_deref()
        .map(|d| clip(d, TEXT_MAX))
        .filter(|d| !d.is_empty())
    {
        body["description"] = json!(d);
    }
    let attendees: Vec<String> = args
        .attendees
        .as_deref()
        .unwrap_or_default()
        .iter()
        .map(|a| a.trim().to_owned())
        .filter(|a| !a.is_empty())
        .collect();
    if attendees.len() > ATTENDEES_MAX {
        return Err(format!("참석자는 {ATTENDEES_MAX}명까지다"));
    }
    if let Some(bad) = attendees
        .iter()
        .find(|a| !lucia_precheck::google::assist::valid_address(a))
    {
        return Err(format!("메일 주소가 아니다: {bad}"));
    }
    if !attendees.is_empty() {
        body["attendees"] = Value::Array(attendees.iter().map(|a| json!({ "email": a })).collect());
    }
    Ok(body)
}

/// 고칠 칸만 담은 본문.
pub fn patch_body(args: &CalendarUpdate, current: &Value, tz: Tz) -> Result<Value, String> {
    let mut body = json!({});
    if let Some(t) = args.title.as_deref() {
        let t = clip(t, TITLE_MAX);
        if t.is_empty() {
            return Err("빈 제목".into());
        }
        body["summary"] = json!(t);
    }
    if args.start.is_some() || args.end.is_some() {
        // 하나만 주면 나머지는 지금 값으로(길이를 지킨다).
        let cur = |k: &str| -> Option<String> {
            current
                .pointer(&format!("/{k}/dateTime"))
                .and_then(Value::as_str)
                .and_then(|t| DateTime::parse_from_rfc3339(t).ok())
                .map(|t| t.with_timezone(&tz).format("%Y-%m-%d %H:%M").to_string())
                .or_else(|| {
                    current
                        .pointer(&format!("/{k}/date"))
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                })
        };
        let start = args
            .start
            .clone()
            .or_else(|| cur("start"))
            .ok_or("지금 시작 시각을 모른다")?;
        let end = match (&args.start, &args.end) {
            (_, Some(e)) => Some(e.clone()),
            // 시작만 옮기면 길이를 지킨다.
            (Some(new_start), None) => {
                let old_s = cur("start").and_then(|s| parse(&s, tz).ok());
                let old_e = cur("end").and_then(|s| parse(&s, tz).ok());
                match (old_s, old_e, parse(new_start, tz)?) {
                    (Some(When::At(a)), Some(When::At(b)), When::At(n)) => Some(
                        (n + (b - a))
                            .with_timezone(&tz)
                            .format("%Y-%m-%d %H:%M")
                            .to_string(),
                    ),
                    _ => None,
                }
            }
            _ => None,
        };
        let (s, e) = span(&start, end.as_deref(), tz)?;
        body["start"] = s;
        body["end"] = e;
    }
    if let Some(l) = args.location.as_deref() {
        body["location"] = json!(clip(l, TITLE_MAX));
    }
    if let Some(d) = args.description.as_deref() {
        body["description"] = json!(clip(d, TEXT_MAX));
    }
    if body.as_object().is_some_and(|o| o.is_empty()) {
        return Err("바꿀 칸이 없다".into());
    }
    Ok(body)
}

/// 이 일정을 묻지 않고 고칠 수 있는가: 참석자가 없고 내가 주최한 일정. 아니면 그 까닭.
pub fn needs_card(event: &Value) -> Option<&'static str> {
    let attendees = event
        .get("attendees")
        .and_then(Value::as_array)
        .is_some_and(|a| {
            a.iter()
                .any(|x| x.get("self").and_then(Value::as_bool) != Some(true))
        });
    if attendees {
        return Some("참석자가 있는 일정");
    }
    let organizer_self = event
        .pointer("/organizer/self")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    (!organizer_self).then_some("내가 주최하지 않은 일정")
}

/// 사람이 읽을 일정 한 줄(제목, 시작).
pub fn line(event: &Value, tz: Tz) -> String {
    let title = event
        .get("summary")
        .and_then(Value::as_str)
        .unwrap_or("(제목 없음)");
    let start = event
        .pointer("/start/dateTime")
        .and_then(Value::as_str)
        .and_then(|t| DateTime::parse_from_rfc3339(t).ok())
        .map(|t| t.with_timezone(&tz).format("%m-%d %H:%M").to_string())
        .or_else(|| {
            event
                .pointer("/start/date")
                .and_then(Value::as_str)
                .map(|d| format!("{d} 하루 종일"))
        })
        .unwrap_or_default();
    format!("{} ({start})", clip(title, 80))
}

/// 카드 한 장을 저장한다(보이는 것 = 하는 것: 연산·일정 ID·본문을 고정).
/// 만료와 카드 내용 더하기를 받는다(사람 없는 실행의 카드, 결정 0078 A3-나).
#[allow(clippy::too_many_arguments)]
pub fn request_card_with(
    store: &lucia_store::Store,
    op: &str,
    event_id: Option<&str>,
    body: &Value,
    before: Option<&Value>,
    why: &str,
    run: Option<&str>,
    now: DateTime<Utc>,
    tz: Tz,
    expires_at: DateTime<Utc>,
    extra: impl FnOnce(&mut Value),
) -> Result<String, String> {
    let id = uuid::Uuid::new_v4().simple().to_string();
    let mut payload = json!({
        "op": op,
        "event": event_id,
        "body": body,
        "before": before,
        "why": clip(why, 300),
    });
    extra(&mut payload);
    let shown = match op {
        "create" => line(body, tz),
        _ => before.map(|b| line(b, tz)).unwrap_or_default(),
    };
    let label = match op {
        "create" => "일정 추가",
        "update" => "일정 고치기",
        _ => "일정 지우기",
    };
    store
        .create_approval(
            &lucia_store::NewApproval {
                id: id.clone(),
                kind: KIND.into(),
                payload,
                summary: format!("{label}: {shown}"),
                run_id: run.map(str::to_owned),
                expires_at,
            },
            now,
        )
        .map_err(|e| format!("저장하지 못했다: {e}"))?;
    Ok(id)
}

/// 직전 상태를 남기고 활동 기록에 적는다.
#[allow(clippy::too_many_arguments)]
pub fn record(
    store: &lucia_store::Store,
    op: &str,
    event_id: &str,
    before: Option<&Value>,
    after: Option<&Value>,
    run: Option<&str>,
    now: DateTime<Utc>,
    tz: Tz,
) {
    let _ = store.add_calendar_edit(op, event_id, before, after, run, now);
    let what = after.or(before).map(|e| line(e, tz)).unwrap_or_default();
    let label = match op {
        "create" => "일정 추가",
        "update" => "일정 고침",
        _ => "일정 지움",
    };
    // 자율 장부(결정 0078)는 여기서 적지 않는다: 묻지 않고 한 쓰기는 도구([`Tool::done`])가 판정의 수준으로 적고,
    // 카드 승인 뒤의 쓰기는 사람이 시킨 일이다.
    let _ = store.add_activity(
        "calendar_write",
        &crate::mask::global().mask(&format!("{label}: {what}")),
        run,
        now,
    );
}

/// 카드가 승인되면 데몬이 한다.
pub trait CalendarExec: Send + Sync + 'static {
    fn apply<'a>(
        &'a self,
        op: &'a str,
        event: Option<&'a str>,
        body: &'a Value,
    ) -> BoxFut<'a, Result<Option<Value>, String>>;
}

impl<T: lucia_precheck::google::TokenProvider> CalendarExec
    for lucia_precheck::google::assist::GoogleAssist<T>
{
    fn apply<'a>(
        &'a self,
        op: &'a str,
        event: Option<&'a str>,
        body: &'a Value,
    ) -> BoxFut<'a, Result<Option<Value>, String>> {
        Box::pin(async move {
            match (op, event) {
                ("create", _) => self.create_event(body).await.map(Some),
                ("update", Some(id)) => self.patch_event(id, body).await.map(Some),
                ("delete", Some(id)) => self.delete_event(id).await.map(|_| None),
                _ => return Err("알 수 없는 캘린더 요청".to_owned()),
            }
            .map_err(|e| e.to_string())
        })
    }
}

// ---------- 도구 ----------

/// 틀(결정 0078)에서 일정 쓰기가 묻기일 때 카드의 까닭.
const BOUNDS_ASK: &str = "틀에서 묻기로 둔 일정 쓰기";

/// 도구 하나의 결과에 필요한 것(MCP 서버가 넘긴다).
pub struct Tool<'a> {
    pub assist: &'a lucia_precheck::google::assist::GoogleAssist<crate::google_auth::GoogleAuth>,
    pub store: &'a std::sync::Mutex<lucia_store::Store>,
    pub posts: &'a tokio::sync::mpsc::UnboundedSender<String>,
    pub grants: crate::mcp::RunGrants,
    pub run: Option<String>,
    pub tz: Tz,
}

impl Tool<'_> {
    /// 권한 모드가 엄격이면 참석자 없는 내 일정도 카드로 묻는다(결정 0040).
    fn strict(&self) -> bool {
        self.store.lock().is_ok_and(|s| crate::security::strict(&s))
    }

    /// 카드를 요청할 수 있는 실행인가(외부 쓰기까지 열린 실행).
    fn may_ask(&self) -> bool {
        self.grants
            .allows_grade(lucia_core::Grade::ExternalWrite, false)
            // 사람 없는 실행의 밖으로 나가는 카드(결정 0078 A3-나 1절): 지우기·참석자 있는 일정.
            || self.grants.outward_cards()
    }

    fn card(
        &self,
        op: &str,
        event: Option<&str>,
        body: &Value,
        before: Option<&Value>,
        why: &str,
    ) -> String {
        if !self.may_ask() {
            return format!(
                "{why}이라 사용자 승인이 필요한데, 이 실행에서는 승인 카드를 올릴 수 없다. 사용자에게 알려 대화에서 하게 한다."
            );
        }
        let deferred;
        let created = match self.store.lock() {
            Ok(store) => {
                let now = Utc::now();
                // 문지기(결정 0078 A3): 사람 없는 실행이면 거절 기억·같은 종류·카드 예산을 본다.
                // 새 일정은 대상이 없어 제목의 앞부분으로 가린다(A3-나: 한 번 거절해도 일정 만들기 전체가 막히지 않게).
                let created_key;
                let (item, key) = match (op, event) {
                    ("delete", Some(e)) => (crate::bounds::Item::CalendarDelete, e),
                    (_, Some(e)) => (crate::bounds::Item::CalendarOwn, e),
                    _ => {
                        created_key = crate::asks::text_key(
                            "calendar_create",
                            body["summary"].as_str().unwrap_or(""),
                        );
                        (crate::bounds::Item::CalendarOwn, created_key.as_str())
                    }
                };
                // 남에게 닿는 것(지우기, 참석자 있는 일정)은 사람 없는 실행이면 자율 멈춤에 카드도 올리지 않는다.
                let outward = !self.grants.human
                    && (op == "delete"
                        || body["attendees"].as_array().is_some_and(|a| !a.is_empty())
                        || before
                            .and_then(|b| b["attendees"].as_array())
                            .is_some_and(|a| !a.is_empty()));
                let kept = if outward {
                    crate::outward::admit(
                        &store,
                        self.tz,
                        item,
                        key,
                        KIND,
                        self.run.as_deref(),
                        now,
                    )
                } else {
                    crate::asks::keep(
                        &store,
                        self.tz,
                        item,
                        key,
                        KIND,
                        self.run.as_deref(),
                        self.grants.human,
                        now,
                    )
                };
                let kept = match kept {
                    Ok(kept) => kept,
                    Err(text) => {
                        return format!("{why}이라 사용자 승인이 필요한데 묻지 않았다. {text}");
                    }
                };
                deferred = kept.as_ref().is_some_and(|k| k.deferred);
                let expires_at = if outward {
                    crate::outward::expires(&store, self.tz, kept.as_ref(), now)
                } else {
                    now + Duration::hours(CARD_HOURS)
                };
                let run = self.run.as_deref();
                request_card_with(
                    &store,
                    op,
                    event,
                    body,
                    before,
                    why,
                    run,
                    now,
                    self.tz,
                    expires_at,
                    |p| {
                        if outward {
                            crate::outward::mark(p, kept.as_ref(), run);
                        }
                    },
                )
                .inspect(|id| {
                    if let Some(k) = &kept {
                        k.tag(&store, id, now);
                    }
                })
            }
            Err(_) => return "저장소를 쓸 수 없다.".into(),
        };
        match created {
            Ok(_) if deferred => format!(
                "{why}이라 사용자 승인이 필요하다. {}",
                crate::asks::DEFERRED_TEXT
            ),
            Ok(id) => {
                // 권한 모드(결정 0040): 해제이고 사람이 대화 중이면 카드 없이 데스크가 바로 한다.
                let auto = self.store.lock().is_ok_and(|store| {
                    let auto = crate::security::auto_approve(&store, KIND, self.grants.human);
                    if auto {
                        crate::security::mark_auto(&store, &id);
                    }
                    auto
                });
                let _ = self.posts.send(id);
                crate::security::requested_note(
                    auto,
                    &format!(
                        "{why}이라 사용자에게 Discord 카드로 물었다. 승인되면 데몬이 한다(초대 메일은 보내지 않는다)."
                    ),
                )
            }
            Err(e) => format!("카드를 올리지 못했다: {e}"),
        }
    }

    /// 사람 없는 실행의 쓰기 하나를 틀로 판정한다(결정 0078 A2).
    fn gate(&self, item: crate::bounds::Item) -> crate::bounds::Gate {
        match self.store.lock() {
            Ok(store) => crate::bounds::gate(
                &store,
                self.tz,
                self.run.as_deref(),
                self.grants.human,
                item,
                Utc::now(),
            ),
            Err(_) if self.grants.human => crate::bounds::Gate::Free,
            Err(_) => crate::bounds::Gate::Deny("저장소를 읽지 못해 틀을 볼 수 없다".into()),
        }
    }

    /// 묻지 않고 한 쓰기를 남기고, 사람 없는 실행이면 장부에 적고 소식으로 알린다.
    fn done(
        &self,
        op: &str,
        id: &str,
        before: Option<&Value>,
        after: Option<&Value>,
        level: Option<crate::bounds::Level>,
    ) {
        let now = Utc::now();
        let Ok(store) = self.store.lock() else {
            return;
        };
        record(
            &store,
            op,
            id,
            before,
            after,
            self.run.as_deref(),
            now,
            self.tz,
        );
        let what = after
            .or(before)
            .map(|e| line(e, self.tz))
            .unwrap_or_default();
        crate::bounds::record(
            &store,
            self.tz,
            self.grants.human,
            self.run.as_deref(),
            crate::bounds::Did {
                tool: if op == "create" {
                    "calendar_create"
                } else {
                    "calendar_update"
                },
                item: crate::bounds::Item::CalendarOwn,
                summary: &format!(
                    "{}: {what}",
                    if op == "create" {
                        "일정 추가"
                    } else {
                        "일정 고침"
                    }
                ),
                undo: Some(json!({"kind": "calendar", "op": op, "event": id, "before": before})),
                level,
                builtin: false,
            },
            now,
        );
        if !self.grants.human {
            let what = after
                .or(before)
                .map(|e| line(e, self.tz))
                .unwrap_or_default();
            let label = if op == "create" { "추가" } else { "고침" };
            let _ = store.add_notice(
                "calendar",
                None,
                &crate::mask::global().mask(&format!("📅 Lucia가 일정을 {label}했습니다: {what}")),
                now,
                now,
            );
        }
    }

    pub async fn create(&self, args: &CalendarCreate) -> String {
        let gate = self.gate(crate::bounds::Item::CalendarOwn);
        if let Some(why) = gate.denied() {
            return why;
        }
        let body = match create_body(args, self.tz) {
            Ok(b) => b,
            Err(e) => return format!("만들지 않았다: {e}"),
        };
        if body.get("attendees").is_some() {
            return self.card("create", None, &body, None, "참석자가 있는 일정");
        }
        if self.strict() {
            return self.card("create", None, &body, None, "권한 모드가 엄격");
        }
        if let crate::bounds::Gate::Card(_) = gate {
            return self.card("create", None, &body, None, BOUNDS_ASK);
        }
        match self.assist.create_event(&body).await {
            Ok(created) => {
                let id = created
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                self.done("create", &id, None, Some(&created), gate.level());
                format!("일정을 추가했다: {} (id {id}).", line(&created, self.tz))
            }
            Err(e) => crate::mask::global().mask(&format!("추가하지 못했다: {e}")),
        }
    }

    pub async fn update(&self, args: &CalendarUpdate) -> String {
        let gate = self.gate(crate::bounds::Item::CalendarOwn);
        if let Some(why) = gate.denied() {
            return why;
        }
        let id = args.id.trim();
        let current = match self.assist.get_event(id).await {
            Ok(Some(e)) => e,
            Ok(None) => return format!("그 일정이 없다: {id}"),
            Err(e) => return crate::mask::global().mask(&format!("일정을 읽지 못했다: {e}")),
        };
        let body = match patch_body(args, &current, self.tz) {
            Ok(b) => b,
            Err(e) => return format!("고치지 않았다: {e}"),
        };
        if let Some(why) = needs_card(&current) {
            return self.card("update", Some(id), &body, Some(&current), why);
        }
        if self.strict() {
            return self.card(
                "update",
                Some(id),
                &body,
                Some(&current),
                "권한 모드가 엄격",
            );
        }
        if let crate::bounds::Gate::Card(_) = gate {
            return self.card("update", Some(id), &body, Some(&current), BOUNDS_ASK);
        }
        match self.assist.patch_event(id, &body).await {
            Ok(after) => {
                self.done("update", id, Some(&current), Some(&after), gate.level());
                format!("일정을 고쳤다: {}.", line(&after, self.tz))
            }
            Err(e) => crate::mask::global().mask(&format!("고치지 못했다: {e}")),
        }
    }

    pub async fn delete(&self, args: &CalendarDelete) -> String {
        if let Some(why) = self.gate(crate::bounds::Item::CalendarDelete).denied() {
            return why;
        }
        let id = args.id.trim();
        let current = match self.assist.get_event(id).await {
            Ok(Some(e)) => e,
            Ok(None) => return format!("그 일정이 없다: {id}"),
            Err(e) => return crate::mask::global().mask(&format!("일정을 읽지 못했다: {e}")),
        };
        let why = format!("일정 지우기({})", clip(&args.reason, 200));
        self.card("delete", Some(id), &json!({}), Some(&current), &why)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tz() -> Tz {
        chrono_tz::Asia::Seoul
    }

    /// 결정 0078 A2: 사람 없는 실행의 일정 쓰기는 틀을 먼저 본다. 막음이면 Google을 부르지 않고 거절하고, 묻기면
    /// 카드로 묻는다(카드를 올릴 수 있는 실행만). 지우기도 막음이면 카드 없이 거절한다. 스스로 시작한 실행은
    /// 자율 멈춤에 걸린다.
    #[tokio::test]
    async fn unattended_calendar_writes_follow_the_bounds() {
        use crate::bounds::{Item, Level};
        let dir = std::env::temp_dir().join(format!(
            "lucia-calendar-bounds-{}",
            uuid::Uuid::new_v4().simple()
        ));
        let creds = std::sync::Arc::new(crate::credentials::Credentials::new(
            dir.clone(),
            crate::mask::global().clone(),
        ));
        let http = reqwest::Client::new();
        // 닿지 않는 주소: 틀에서 멈추거나 카드로 가면 Google을 부르지 않는다.
        let assist = lucia_precheck::google::assist::GoogleAssist::new(
            http.clone(),
            crate::google_auth::GoogleAuth::new(creds, http),
            "http://127.0.0.1:9/gmail",
            "http://127.0.0.1:9/calendar",
        );
        let store = std::sync::Mutex::new(lucia_store::Store::open_in_memory().unwrap());
        let (posts, mut posted) = tokio::sync::mpsc::unbounded_channel();
        let tool = |grants, run: &str| Tool {
            assist: &assist,
            store: &store,
            posts: &posts,
            grants,
            run: Some(run.to_owned()),
            tz: tz(),
        };
        let set = |item: Item, level: Level| {
            let s = store.lock().unwrap();
            let mut b = crate::bounds::load(&s);
            b.set(item, level).unwrap();
            crate::bounds::save(&s, &b, "시험", Utc::now()).unwrap();
        };
        let create = CalendarCreate {
            title: "치과".into(),
            start: "2026-12-05 19:00".into(),
            end: None,
            location: None,
            description: None,
            attendees: None,
        };
        let followup = crate::agent::RunProfile::Followup.grants();
        set(Item::CalendarOwn, Level::Block);
        let out = tool(followup, "followup-c1").create(&create).await;
        assert!(out.contains("하지 않았다") && out.contains("막음"), "{out}");
        set(Item::CalendarOwn, Level::Ask);
        let out = tool(followup, "followup-c2").create(&create).await;
        assert!(out.contains("Discord 카드로 물었다"), "{out}");
        assert!(posted.try_recv().is_ok());
        // 브리핑도 카드를 올릴 수 있다(결정 0078 A3-나): 같은 일정을 묻는 카드가 이미 있어 다시 묻지 않는다.
        let out = tool(crate::agent::RunProfile::Background.grants(), "briefing-c3")
            .create(&create)
            .await;
        assert!(out.contains("이미 물어 두었다"), "{out}");
        set(Item::CalendarDelete, Level::Block);
        let out = tool(followup, "followup-c4")
            .delete(&CalendarDelete {
                id: "ev1".into(),
                reason: "취소됨".into(),
            })
            .await;
        assert!(out.contains("하지 않았다") && out.contains("막음"), "{out}");
        crate::bounds::set_paused(&store.lock().unwrap(), true, "시험", Utc::now()).unwrap();
        let out = tool(followup, "think-do-c5").create(&create).await;
        assert!(out.contains("자율 멈춤"), "{out}");
        assert_eq!(
            store.lock().unwrap().recent_approvals(10).unwrap().len(),
            1,
            "카드는 묻기 한 번뿐"
        );
        assert!(
            store
                .lock()
                .unwrap()
                .autonomy_actions(5)
                .unwrap()
                .is_empty()
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// 결정 0078 A3-나 1절: 사람 없는 실행(브리핑 범위)의 참석자 있는 일정은 카드로만 간다. 카드에는 사람 없는 실행
    /// 표시가 있고 사람 없는 실행의 만료(12시간 이상)다. 엄격 모드에서도 카드다. 지울 일정 카드는 참석자 수를 보인다.
    #[tokio::test]
    async fn unattended_attendee_events_go_only_through_a_card() {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let dir = std::env::temp_dir().join(format!(
            "lucia-calendar-outward-{}",
            uuid::Uuid::new_v4().simple()
        ));
        let creds = std::sync::Arc::new(crate::credentials::Credentials::new(
            dir.clone(),
            crate::mask::global().clone(),
        ));
        let http = reqwest::Client::new();
        let assist = lucia_precheck::google::assist::GoogleAssist::new(
            http.clone(),
            crate::google_auth::GoogleAuth::new(creds, http),
            "http://127.0.0.1:9/gmail",
            "http://127.0.0.1:9/calendar",
        );
        let store = std::sync::Mutex::new(lucia_store::Store::open_in_memory().unwrap());
        let (posts, mut posted) = tokio::sync::mpsc::unbounded_channel();
        crate::security::set_mode(
            &store.lock().unwrap(),
            crate::security::Mode::Strict,
            "시험",
            Utc::now(),
        )
        .unwrap();
        crate::situation::mark_tainted("briefing-out1");
        let tool = Tool {
            assist: &assist,
            store: &store,
            posts: &posts,
            grants: crate::agent::RunProfile::Background.grants(),
            run: Some("briefing-out1".to_owned()),
            tz: tz(),
        };
        let out = tool
            .create(&CalendarCreate {
                title: "면담".into(),
                start: "2026-12-05 15:00".into(),
                end: None,
                location: None,
                description: None,
                attendees: Some(vec!["prof@example.com".into()]),
            })
            .await;
        assert!(out.contains("카드로 물었다"), "{out}");
        let id = posted.try_recv().unwrap();
        let a = store.lock().unwrap().approval(&id).unwrap().unwrap();
        assert_eq!(a.payload["unattended"]["tainted"], true, "{}", a.payload);
        assert_eq!(a.payload["defer_quiet"], true);
        assert!(a.expires_at > Utc::now() + Duration::hours(11));
        let card = crate::outward::finish_card(
            &a,
            crate::approvals::calendar_card(
                &a,
                lucia_core::ConversationId("dm".into()),
                tz(),
                crate::approvals::CardState::Open,
            ),
        );
        assert!(card.body.contains("밖에서 온 글"), "{}", card.body);
        assert!(
            card.fields.iter().any(|f| f.name == "참석자"),
            "{:?}",
            card.fields
        );
        // 지울 일정 카드: 제목·때·참석자 수.
        let mut del = a.clone();
        del.payload = json!({
            "op": "delete",
            "event": "ev1",
            "body": {},
            "before": {"summary": "면담", "start": {"dateTime": "2026-12-05T15:00:00+09:00"},
                       "attendees": [{"email": "x@example.com"}, {"email": "y@example.com"}]},
            "why": "취소",
        });
        let card = crate::approvals::calendar_card(
            &del,
            lucia_core::ConversationId("dm".into()),
            tz(),
            crate::approvals::CardState::Open,
        );
        assert!(
            card.fields
                .iter()
                .any(|f| f.name == "참석자" && f.value == "2명"),
            "{:?}",
            card.fields
        );
        assert!(
            card.fields.iter().any(|f| f.value.contains("면담")),
            "{:?}",
            card.fields
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn bodies_carry_the_mark_and_sane_spans() {
        let b = create_body(
            &CalendarCreate {
                title: "과제 마감".into(),
                start: "2026-12-05 18:00".into(),
                ..Default::default()
            },
            tz(),
        )
        .unwrap();
        assert_eq!(b["extendedProperties"]["private"]["lucia"], "1");
        assert_eq!(b["start"]["dateTime"], "2026-12-05T18:00:00+09:00");
        assert_eq!(b["end"]["dateTime"], "2026-12-05T19:00:00+09:00");
        assert!(b.get("attendees").is_none());
        let day = create_body(
            &CalendarCreate {
                title: "원서 접수".into(),
                start: "2026-12-05".into(),
                ..Default::default()
            },
            tz(),
        )
        .unwrap();
        assert_eq!(
            day["end"]["date"], "2026-12-06",
            "하루 종일은 끝 날짜가 다음 날"
        );
        assert!(
            create_body(
                &CalendarCreate {
                    title: "x".into(),
                    start: "2026-12-05 18:00".into(),
                    end: Some("2026-12-05 17:00".into()),
                    ..Default::default()
                },
                tz()
            )
            .is_err()
        );
        let with = create_body(
            &CalendarCreate {
                title: "회의".into(),
                start: "2026-12-05 10:00".into(),
                attendees: Some(vec!["a@example.com".into()]),
                ..Default::default()
            },
            tz(),
        )
        .unwrap();
        assert_eq!(with["attendees"][0]["email"], "a@example.com");
    }

    #[test]
    fn moving_the_start_keeps_the_length() {
        let current = json!({
            "start": {"dateTime": "2026-12-05T10:00:00+09:00"},
            "end": {"dateTime": "2026-12-05T11:30:00+09:00"},
        });
        let p = patch_body(
            &CalendarUpdate {
                id: "e1".into(),
                start: Some("2026-12-06 14:00".into()),
                ..Default::default()
            },
            &current,
            tz(),
        )
        .unwrap();
        assert_eq!(p["end"]["dateTime"], "2026-12-06T15:30:00+09:00");
        assert!(
            patch_body(
                &CalendarUpdate {
                    id: "e1".into(),
                    ..Default::default()
                },
                &current,
                tz()
            )
            .is_err()
        );
    }

    #[test]
    fn attendees_or_foreign_organizers_need_a_card() {
        assert_eq!(needs_card(&json!({"organizer": {"self": true}})), None);
        assert_eq!(
            needs_card(&json!({"attendees": [{"self": true}]})),
            None,
            "나만 있는 참석자 목록"
        );
        assert!(
            needs_card(&json!({"attendees": [{"self": true}, {"email": "b@x.com"}]})).is_some()
        );
        assert!(needs_card(&json!({"organizer": {"self": false}})).is_some());
    }
}
