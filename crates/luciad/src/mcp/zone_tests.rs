//! 맡은 구역 만들기(결정 0078 A4): 사람 없는 실행이 구역을 만들려 하면 틀과 상관없이 묻기 카드가 된다.

use std::sync::{Arc, Mutex};

use axum::http::request::Parts;
use chrono::Utc;
use lucia_store::{GoalKind, Store};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::{LuciaMcp, MemoryAccess, RunGrants, RunId};
use crate::agent::RunProfile;
use crate::approvals::{ApprovalKind, KindCtx};
use crate::asks::{self, BoundsAskKind};
use crate::bounds::{Item, Level};

const TZ: chrono_tz::Tz = chrono_tz::Asia::Seoul;

fn server(store: &Arc<Mutex<Store>>) -> (LuciaMcp, mpsc::UnboundedReceiver<String>) {
    let (tx, _rx) = mpsc::unbounded_channel();
    let (posts, posted) = mpsc::unbounded_channel();
    let memory = MemoryAccess {
        posts: Some(posts),
        ..MemoryAccess::new(store.clone())
    };
    let mcp = LuciaMcp::new(
        tx,
        None,
        std::time::Duration::from_secs(1),
        Some(memory),
        None,
        None,
        None,
    );
    (mcp, posted)
}

fn parts_for(run: &str, grants: RunGrants) -> Parts {
    let (mut parts, ()) = axum::http::Request::builder()
        .body(())
        .unwrap()
        .into_parts();
    parts.extensions.insert(RunId(run.into()));
    parts.extensions.insert(grants);
    parts
}

fn call(mcp: &LuciaMcp, tool: &str, run: &str, grants: RunGrants, args: Value) -> String {
    let parts = parts_for(run, grants);
    let c = mcp.ask_call(tool, args.clone(), Some(&parts));
    let actor = crate::bounds::Actor {
        run: Some(run.to_owned()),
        human: grants.human,
        tz: TZ,
    };
    crate::bounds::ACTOR.sync_scope(actor, || {
        asks::CALL.sync_scope(c, || mcp.dispatch_replay(tool, &args, parts).unwrap())
    })
}

fn set_bound(store: &Mutex<Store>, item: Item, level: Level) {
    let s = store.lock().unwrap();
    let mut b = crate::bounds::load(&s);
    b.set(item, level).unwrap();
    crate::bounds::save(&s, &b, "시험", Utc::now()).unwrap();
}

#[tokio::test]
async fn an_unattended_zone_creation_becomes_a_card_even_when_the_bounds_are_quiet() {
    let store = Arc::new(Mutex::new(Store::open_in_memory().unwrap()));
    let (mcp, mut posted) = server(&store);
    set_bound(&store, Item::GoalCreate, Level::Quiet);
    let args = json!({
        "title": "집 관리",
        "purpose": "관리비·수리를 챙긴다",
        "kind": "zone",
        "interests": ["관리사무소"],
    });
    let out = call(
        &mcp,
        "goal_create",
        "briefing-zone1",
        RunProfile::Background.grants(),
        args,
    );
    assert_eq!(out, asks::POSTED_TEXT);
    assert!(
        store.lock().unwrap().goals(false).unwrap().is_empty(),
        "카드라 아직 만들지 않았다"
    );
    let id = posted.try_recv().expect("카드를 데스크에 넘긴다");
    let a = store.lock().unwrap().approval(&id).unwrap().unwrap();
    assert_eq!(a.kind, asks::KIND_BOUNDS_ASK);
    assert_eq!(
        a.summary,
        "맡은 구역으로: 집 관리 — 점검 24시간마다, 관심사 관리사무소"
    );
    assert!(
        a.payload["widen"].is_null(),
        "[앞으로 이런 건 알아서]가 없다"
    );
    assert_eq!(a.payload["zone_create"], true);
    // [앞으로 …]로 눌러도 이번만 한다(구역 만들기는 늘 사용자가 정한다).
    let kind = BoundsAskKind {
        replay: Some(Arc::new(mcp.clone())),
    };
    let ctx = KindCtx {
        store: store.clone(),
        tz: TZ,
    };
    let done = kind.execute_always(&a, &ctx).await;
    assert!(done.ok, "{}", done.record);
    assert!(
        format!("{} {}", done.record, done.status).contains("이번만"),
        "{} {}",
        done.record,
        done.status
    );
    let goals = store.lock().unwrap().goals(false).unwrap();
    assert_eq!(goals.len(), 1);
    assert_eq!(goals[0].kind, GoalKind::Zone);
    assert_eq!(
        crate::bounds::load(&store.lock().unwrap()).chosen(Item::GoalCreate),
        Some(Level::Quiet),
        "틀은 그대로"
    );
    let row = store.lock().unwrap().autonomy_actions(1).unwrap().remove(0);
    assert_eq!(row.level, asks::APPROVED);
}

#[tokio::test]
async fn a_plain_goal_and_a_zone_made_in_chat_follow_the_existing_rules() {
    let store = Arc::new(Mutex::new(Store::open_in_memory().unwrap()));
    let (mcp, mut posted) = server(&store);
    set_bound(&store, Item::GoalCreate, Level::Quiet);
    let out = call(
        &mcp,
        "goal_create",
        "briefing-zone2",
        RunProfile::Background.grants(),
        json!({"title": "원서", "purpose": "", "success": "접수 메일"}),
    );
    assert!(out.starts_with("목표 goal-"), "{out}");
    let out = call(
        &mcp,
        "goal_create",
        "chat-zone3",
        RunProfile::Chat.grants(),
        json!({"title": "건강 챙기기", "purpose": "", "kind": "zone"}),
    );
    assert!(out.starts_with("맡은 구역 goal-"), "{out}");
    assert!(posted.try_recv().is_err(), "카드 없음");
    assert_eq!(store.lock().unwrap().goals(false).unwrap().len(), 2);
}
