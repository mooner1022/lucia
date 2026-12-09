//! 한 번에 묻기(결정 0078 A3 2절): 작업의 실행이 일을 시작할 때 틀 밖의 것(위임하지 않은 사이트 읽기, 틀이 묻기인
//! 항목)을 모아 **카드 한 장**으로 청한다([`TOOL`]). 단추는 [이 작업에만 허용] / [안 됨].
//!
//! - 허용하면 그 작업에만 통한다(저장소 `task_grants`): 그 작업의 실행(자식 실행 포함)에서 그 호스트 읽기는 위임된
//!   것처럼([`site_granted`]), 그 항목은 묻기 대신 "하고 알림"처럼([`item_gate`]: 장부에 남고 되돌릴 수 있다) 다룬다.
//!   틀의 막음은 넘지 못한다. 작업이 끝나면(완료·실패·취소·만료) 쓰이지 않는다.
//! - 가장 넓은 수준이 묻기인 항목(밖으로 나가는 것, 되돌리기 어려운 것)은 묶음에 넣지 않는다: 그 항목만 빼고 "그건 그때
//!   카드로 묻는다"로 답한다. 외부 글을 읽은 실행이 청한 묶음은 사이트 읽기만 받는다.
//! - 작업 하나에 한 번만. 카드는 묻기 문지기([`crate::asks::keep`])를 지나고 예산에서는 한 장으로 센다(열쇠
//!   `bounds_request:<작업 id>`). 카드가 기다리는 동안 맡긴 작업은 "카드 기다림"으로 서고 답이 오면 같은 세션이 이어
//!   간다(A3-가, [`crate::asks::task_results`]). 거절하면 묶음의 항목마다 거절 기억에 적는다([`note_refusals`]).
//! - 자율 멈춤 중에는 스스로 만든 작업의 청도 받지 않는다([`crate::outward::admit`]과 같은 규칙).

mod kind;

pub use kind::BoundsRequestKind;

use chrono::{DateTime, Utc};
use lucia_store::{
    Approval, NewApproval, NewAskRefusal, Store, TASK_GRANT_ITEM, TASK_GRANT_SITE, Task,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;

use crate::bounds::{Decision, Gate, Item, Kind, Level};

/// 도구 이름.
pub const TOOL: &str = "bounds_request";
/// 승인 종류: 작업 하나가 청한 묶음 카드.
pub const KIND: &str = "bounds_request";
/// 한 번에 청할 수 있는 것의 수.
pub const NEEDS_MAX: usize = 10;
/// 까닭의 길이(글자).
pub const WHY_MAX: usize = 300;

/// 필요한 것 하나: `site`나 `item` 하나.
#[derive(Debug, Clone, Default, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Need {
    /// 위임하지 않은 사이트의 호스트(예: "www.example.com", 주소를 줘도 된다). 그 사이트를 읽어야 할 때.
    #[serde(default)]
    pub site: Option<String>,
    /// 틀의 항목: <bounds> 블록에 보이는 "영역 동작"(예: "기억 ‘나’ 갈래 쓰기") 또는 항목 id(예: "memory_self").
    /// 틀이 카드(묻기)인 일을 해야 할 때.
    #[serde(default)]
    pub item: Option<String>,
}

/// `bounds_request` 인자.
#[derive(Debug, Clone, Default, Serialize, Deserialize, schemars::JsonSchema)]
pub struct BoundsRequestArgs {
    /// 필요한 것들(10개까지). 하나에 site나 item 하나만 준다.
    pub needs: Vec<Need>,
    /// 이 일에 왜 필요한지 한두 줄(300자까지). 사용자에게 카드로 그대로 간다.
    pub why: String,
}

/// 묶음에 든 것 하나.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wanted {
    Site(String),
    Item(Item),
}

impl Wanted {
    /// 저장소의 종류와 열쇠.
    pub fn kind_key(&self) -> (&'static str, String) {
        match self {
            Wanted::Site(h) => (TASK_GRANT_SITE, h.clone()),
            Wanted::Item(i) => (TASK_GRANT_ITEM, i.id().to_owned()),
        }
    }

    /// 카드에 보이는 이름.
    pub fn label(&self) -> String {
        match self {
            Wanted::Site(h) => format!("{h} 읽기"),
            Wanted::Item(i) => crate::asks::item_label(i.id()),
        }
    }

    /// 거절 기억의 `(항목, 열쇠)`: 사이트는 위임 밖 사이트 카드와 같은 `(browse_other, 호스트)`, 항목은 `(항목, 항목 id)`.
    fn refusal_key(&self) -> (Item, String) {
        match self {
            Wanted::Site(h) => (Item::BrowseOther, h.clone()),
            Wanted::Item(i) => (*i, i.id().to_owned()),
        }
    }

    fn to_json(&self) -> Value {
        let (kind, key) = self.kind_key();
        json!({"kind": kind, "key": key, "label": self.label()})
    }

    /// 카드 내용의 한 줄에서.
    pub fn from_json(v: &Value) -> Option<Wanted> {
        let key = v["key"].as_str()?;
        match v["kind"].as_str()? {
            TASK_GRANT_SITE => Some(Wanted::Site(key.to_owned())),
            TASK_GRANT_ITEM => Item::parse(key).map(Wanted::Item),
            _ => None,
        }
    }
}

/// 원 숫자(①…⑩), 넘으면 "(n)".
pub fn numbered(labels: &[String]) -> String {
    const MARKS: [&str; 10] = ["①", "②", "③", "④", "⑤", "⑥", "⑦", "⑧", "⑨", "⑩"];
    labels
        .iter()
        .enumerate()
        .map(|(i, l)| match MARKS.get(i) {
            Some(m) => format!("{m} {l}"),
            None => format!("({}) {l}", i + 1),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// 항목이 묶음으로 열 수 있는 가장 넓은 수준(틀이 정하는 가장 넓은 수준과 성질의 가장 넓은 수준 가운데 좁은 것).
/// 다른 설정이 정하는 항목은 `None`.
pub fn widest(item: Item) -> Option<Level> {
    match item.spec().kind {
        Kind::Leveled { widest, .. } => Some(widest.min(item.spec().nature.widest())),
        Kind::Elsewhere(_) => None,
    }
}

fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// 항목 글: id, "영역 동작", 또는 (하나만 맞으면) 동작 글.
pub fn parse_item(text: &str) -> Option<Item> {
    let t = squash(text);
    if let Some(i) = Item::parse(&t) {
        return Some(i);
    }
    if let Some(i) = Item::ALL.into_iter().find(|i| {
        let s = i.spec();
        squash(&format!("{} {}", s.area, s.action)) == t
    }) {
        return Some(i);
    }
    let by_action: Vec<Item> = Item::ALL
        .into_iter()
        .filter(|i| squash(i.spec().action) == t)
        .collect();
    (by_action.len() == 1).then(|| by_action[0])
}

/// 사이트 글을 호스트로(주소면 그 호스트). 받을 수 없으면 까닭.
fn parse_site(text: &str) -> Result<String, String> {
    let t = text.trim();
    let host = if t.contains("://") {
        crate::delegation::host_of(t).ok_or_else(|| format!("주소를 읽지 못했다: {t}"))?
    } else {
        t.split('/').next().unwrap_or("").to_owned()
    };
    lucia_store::valid_host(&host)
}

/// 이 실행의 작업(자식 실행 포함). 개발 작업은 뺀다.
fn task_of(store: &Store, run: &str) -> Option<Task> {
    let id = crate::tasks::task_of_run(crate::runctx::parent(run))?;
    store.task(id).ok().flatten().filter(|t| t.kind != "dev")
}

/// 이 실행의 끝나지 않은 작업 id(작업에만 허용한 것이 통하는 작업).
fn open_task(store: &Store, run: &str) -> Option<String> {
    task_of(store, run)
        .filter(|t| !t.status.is_final())
        .map(|t| t.id)
}

/// 외부 글을 읽은 실행인가(이 실행, 뿌리 실행, 또는 작업이 외부 글에 닿았다).
fn tainted(run: &str, task: &Task) -> bool {
    task.tainted
        || crate::situation::is_tainted(run)
        || crate::situation::is_tainted(crate::runctx::parent(run))
}

/// 묶음에서 뺀 것 하나(이름, 까닭).
type Dropped = (String, String);

/// 필요한 것들을 묶음에 넣을 것과 뺄 것으로 가른다(같은 것은 한 번).
fn sort_needs(
    store: &Store,
    needs: &[Need],
    tainted: bool,
    task_read: Option<Level>,
    now: DateTime<Utc>,
) -> (Vec<Wanted>, Vec<Dropped>) {
    let mut wanted: Vec<Wanted> = Vec::new();
    let mut dropped: Vec<Dropped> = Vec::new();
    let browse_blocked = crate::bounds::level(store, Item::BrowseOther) == Some(Level::Block);
    for need in needs.iter().take(NEEDS_MAX) {
        let site = need
            .site
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let item = need
            .item
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let w = match (site, item) {
            (Some(s), None) => match parse_site(s) {
                Ok(host) => Wanted::Site(host),
                Err(why) => {
                    dropped.push((s.to_owned(), why));
                    continue;
                }
            },
            (None, Some(i)) => match parse_item(i) {
                Some(item) => Wanted::Item(item),
                None => {
                    dropped.push((i.to_owned(), "모르는 틀 항목이다".to_owned()));
                    continue;
                }
            },
            _ => {
                dropped.push(("(빈 줄)".to_owned(), "site나 item 하나만 준다".to_owned()));
                continue;
            }
        };
        if wanted.contains(&w) {
            continue;
        }
        let label = w.label();
        let (ritem, rkey) = w.refusal_key();
        let why: Option<String> = match &w {
            Wanted::Site(host) => {
                if crate::delegation::grant_for(store, host, now).is_some() {
                    Some("이미 위임한 사이트라 묻지 않고 읽는다".to_owned())
                } else if task_read == Some(Level::Block) {
                    Some(
                        "틀에서 맡긴 작업의 위임하지 않은 사이트 읽기가 막음이라 열 수 없다"
                            .to_owned(),
                    )
                } else if task_read.is_some_and(|l| l >= Level::Notify)
                    && crate::asks::refused(store, Item::BrowseOther, host, now).is_none()
                {
                    // 맡긴 작업(결정 0084): 청하지 않아도 읽는다.
                    Some("맡긴 작업이라 묻지 않고 읽는다(청하지 않아도 된다)".to_owned())
                } else if browse_blocked {
                    Some("틀에서 위임하지 않은 사이트 읽기가 막음이라 열 수 없다".to_owned())
                } else {
                    None
                }
            }
            Wanted::Item(item) => {
                let level = crate::bounds::level(store, *item);
                if tainted {
                    Some(
                        "외부 글을 읽은 실행이라 틀 항목은 묶음으로 청하지 않는다. 그건 그때 카드로 묻는다"
                            .to_owned(),
                    )
                } else if widest(*item).is_none() {
                    Some("틀이 정하지 않는 항목이다(따로 정한 대로 한다)".to_owned())
                } else if level == Some(Level::Block) {
                    Some("틀에서 막음이라 할 수 없다".to_owned())
                } else if widest(*item).is_some_and(|w| w <= Level::Ask) {
                    Some(
                        "가장 넓은 수준이 묻기인 항목이라 묶음에 넣지 않는다. 그건 그때 카드로 묻는다"
                            .to_owned(),
                    )
                } else if level.is_some_and(|l| l >= Level::Notify) {
                    Some("이미 틀 안이라 묻지 않고 한다".to_owned())
                } else {
                    None
                }
            }
        };
        let why = why.or_else(|| {
            crate::asks::refused(store, ritem, &rkey, now).map(|r| {
                format!(
                    "사용자가 {}에 거절했다. 다시 청하지 않는다",
                    r.at.format("%Y-%m-%d")
                )
            })
        });
        match why {
            Some(why) => dropped.push((label, why)),
            None => wanted.push(w),
        }
    }
    if needs.len() > NEEDS_MAX {
        dropped.push((
            format!("{NEEDS_MAX}개 넘는 것"),
            format!("한 번에 {NEEDS_MAX}개까지만 청한다"),
        ));
    }
    (wanted, dropped)
}

fn dropped_text(dropped: &[Dropped]) -> String {
    if dropped.is_empty() {
        return String::new();
    }
    let lines: Vec<String> = dropped
        .iter()
        .map(|(l, why)| format!("- {l}: {why}"))
        .collect();
    format!("\n묶음에서 뺀 것:\n{}", lines.join("\n"))
}

fn clip(s: &str, max: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= max {
        return s.to_owned();
    }
    let mut out: String = s.chars().take(max).collect();
    out.push('…');
    out
}

/// 묶음 카드의 같은 종류 열쇠.
pub fn key_of(task: &str) -> String {
    format!("{TOOL}:{task}")
}

/// `bounds_request` 도구: 작업의 실행이 틀 밖의 것을 카드 한 장으로 청한다. 모델에게 돌려줄 말.
pub fn request(
    store: &Store,
    tz: chrono_tz::Tz,
    posts: Option<&UnboundedSender<String>>,
    run: Option<&str>,
    human: bool,
    args: &BoundsRequestArgs,
    now: DateTime<Utc>,
) -> String {
    if human {
        return "사람이 대화 중인 실행에서는 쓰지 않는다. 필요한 것은 말로 묻는다.".into();
    }
    let Some(run) = run.filter(|r| !r.is_empty()) else {
        return "이 실행의 ID를 알 수 없어 청하지 않았다.".into();
    };
    let Some(task) = task_of(store, run) else {
        return "작업 세션의 실행에서만 쓴다(개발 작업은 빼고).".into();
    };
    if task.status.is_final() {
        return "이미 끝난 작업이라 청하지 않았다.".into();
    }
    // 자율 멈춤(결정 0078 A2): 스스로 만든 작업의 청은 받지 않는다(밖으로 나가는 카드와 같은 규칙).
    if crate::bounds::self_started(store, run) && crate::bounds::paused(store) {
        return "하지 않았다: 자율 멈춤이 걸려 있어 스스로 만든 작업은 카드로 청하지 않는다. 틀 안에서 할 수 있는 만큼 하고 막힌 것을 보고에 남긴다.".into();
    }
    if store
        .asked_with_tool_in_scope(&task.id, TOOL)
        .unwrap_or(false)
    {
        return "이미 한 번 물었다. 더 필요한 것은 그 일을 할 때 그때 카드로 묻는다(같은 것을 다시 청하지 않는다).".into();
    }
    let why = clip(&crate::mask::global().mask(&args.why), WHY_MAX);
    if why.is_empty() {
        return "why가 비었다: 이 일에 왜 필요한지 한두 줄로 적는다.".into();
    }
    if args.needs.is_empty() {
        return "needs가 비었다: 필요한 사이트(site)나 틀 항목(item)을 적는다.".into();
    }
    let Some(posts) = posts else {
        return "이 데몬에서는 카드를 올릴 길이 없어 청하지 않았다. 틀 안에서 할 수 있는 만큼 하고 막힌 것을 보고에 남긴다.".into();
    };
    let tainted = tainted(run, &task);
    // 맡긴 작업(결정 0084)이면 위임하지 않은 사이트 읽기가 따르는 수준. 스스로 만든 작업은 예전대로다.
    let task_read = (!crate::tasks::is_quiet(&task))
        .then(|| crate::bounds::level(store, Item::BrowseTask))
        .flatten();
    let (wanted, dropped) = sort_needs(store, &args.needs, tainted, task_read, now);
    if wanted.is_empty() {
        return format!(
            "청할 것이 없어 카드를 올리지 않았다(한 번에 묻기는 아직 쓰지 않은 것으로 둔다).{}",
            dropped_text(&dropped)
        );
    }
    let key = key_of(&task.id);
    let first = match &wanted[0] {
        Wanted::Site(_) => Item::BrowseOther,
        Wanted::Item(i) => *i,
    };
    let kept = match crate::asks::keep(store, tz, first, &key, TOOL, Some(run), false, now) {
        Ok(k) => k,
        Err(text) => return format!("청하지 않았다. {text}{}", dropped_text(&dropped)),
    };
    let labels: Vec<String> = wanted.iter().map(Wanted::label).collect();
    let list = numbered(&labels);
    let summary = crate::mask::global().mask(&clip(&format!("이 작업에 필요한 것: {list}"), 300));
    let quiet = crate::tasks::is_quiet(&task);
    let id = uuid::Uuid::new_v4().simple().to_string();
    let payload = json!({
        "task": task.id,
        "title": crate::mask::global().mask(&task.title),
        "needs": wanted.iter().map(Wanted::to_json).collect::<Vec<_>>(),
        "dropped": dropped.iter().map(|(l, w)| json!({"label": l, "why": w})).collect::<Vec<_>>(),
        "why": why,
        "run": run,
        "run_kind": if quiet { "조용한 작업" } else { crate::delegation::run_kind(run) },
        "cause": crate::bounds::cause_of(run),
        "tainted": tainted,
        "quiet": quiet,
        "defer_quiet": true,
        "resume": Value::Null,
    });
    let normal = crate::delegation::unattended_card(store, tz, now);
    let expires_at = kept.as_ref().map_or(normal, |k| k.expires(normal, now));
    let created = store.create_approval(
        &NewApproval {
            id: id.clone(),
            kind: KIND.into(),
            payload,
            summary,
            run_id: Some(run.to_owned()),
            expires_at,
        },
        now,
    );
    if let Err(e) = created {
        return format!("카드를 만들지 못했다: {e}. 틀 안에서 할 수 있는 만큼 한다.");
    }
    let deferred = kept.as_ref().is_some_and(|k| k.deferred);
    if let Some(k) = &kept {
        k.tag(store, &id, now);
    }
    let _ = store.add_activity(
        "bounds_request",
        &format!(
            "{}({} {}): {list}",
            if deferred {
                "카드 예산을 넘어 미룬 한 번에 묻기"
            } else {
                "한 번에 묻기"
            },
            task.id,
            crate::mask::global().mask(&task.title),
        ),
        Some(run),
        now,
    );
    if deferred {
        return format!(
            "아직 묻지 않았다(카드 예산을 넘어 미뤘다). {}{}",
            crate::asks::DEFERRED_TEXT,
            dropped_text(&dropped)
        );
    }
    let _ = posts.send(id);
    let wait = if quiet {
        "조용한 작업은 답을 기다리지 않는다: 이 실행 안에 답이 오면 그때부터 통한다. 그것 없이 할 수 있는 만큼 하고, 꼭 있어야 하는 부분은 막힌 것으로 report_result에 적는다."
    } else {
        "답이 오기 전에는 이것 없이 할 수 있는 나머지를 하고, 꼭 있어야 하는 부분은 접어 둔다. 보고하면 작업은 카드 기다림으로 서고, 답이 오면 그 결과로 같은 세션에서 이어 간다."
    };
    format!(
        "카드 한 장으로 청했다: {list}. 사용자가 [이 작업에만 허용]을 누르면 이 작업에서만 통한다(사이트는 위임한 것처럼 읽고, 항목은 하고 나서 알린다). {wait}{}",
        dropped_text(&dropped)
    )
}

/// 틀의 판정([`crate::bounds::gate`])에서: 이 실행의 작업에 그 항목을 허용했으면 묻기 대신 하고 알림. 틀의 막음,
/// 멈춤·예산 거절은 넘지 못한다(그때는 `None`이라 평소 판정대로).
pub fn item_gate(
    store: &Store,
    tz: chrono_tz::Tz,
    run: Option<&str>,
    item: Item,
    now: DateTime<Utc>,
) -> Option<Gate> {
    let run = run.filter(|r| !r.is_empty())?;
    if widest(item).is_none_or(|w| w < Level::Notify) {
        return None;
    }
    let task = open_task(store, run)?;
    if !store
        .task_granted(&task, TASK_GRANT_ITEM, item.id())
        .unwrap_or(false)
    {
        return None;
    }
    let level = crate::bounds::level(store, item);
    if level != Some(Level::Ask) {
        return None;
    }
    let facts = crate::bounds::facts(store, tz, Some(run), false, now);
    match crate::bounds::decide(item, level, facts) {
        Decision::Card(_) => Some(Gate::Do(Level::Notify)),
        _ => None,
    }
}

/// 브라우저의 위임 검사에서: 이 실행의 작업에 이 호스트 읽기를 허용했는가(허용한 호스트와 그 하위 도메인). 틀에서
/// 위임하지 않은 사이트 읽기가 막음이면 통하지 않는다.
pub fn site_granted(store: &Store, run: &str, host: &str) -> bool {
    let Some(task) = open_task(store, run) else {
        return false;
    };
    if crate::bounds::level(store, Item::BrowseOther) == Some(Level::Block) {
        return false;
    }
    store
        .task_grants(&task)
        .unwrap_or_default()
        .iter()
        .any(|g| g.kind == TASK_GRANT_SITE && lucia_store::host_covers(&g.key, host))
}

/// 묶음 카드를 거절했을 때: 묶음의 항목마다 거절 기억에 적는다(사이트는 위임 밖 사이트 카드와 같은 열쇠).
pub fn note_refusals(store: &Store, approval: &Approval, now: DateTime<Utc>) {
    let p = &approval.payload;
    let title = p["title"].as_str().unwrap_or("");
    for w in p["needs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Wanted::from_json)
    {
        let (item, key) = w.refusal_key();
        let summary = crate::mask::global().mask(&clip(
            &format!("{} — 작업 ‘{title}’의 한 번에 묻기", w.label()),
            lucia_store::ASK_SUMMARY_MAX,
        ));
        let noted = store.add_ask_refusal(
            &NewAskRefusal {
                item: item.id(),
                tool: TOOL,
                key: &key,
                summary: &summary,
                run_id: approval.run_id.as_deref(),
                card_id: Some(&approval.id),
            },
            now,
        );
        if let Err(err) = noted {
            tracing::warn!(%err, id = %approval.id, "한 번에 묻기의 거절을 기억하지 못했다");
        }
    }
}

#[cfg(test)]
mod tests;
