//! 한 번에 묻기(결정 0078 A3 2절)를 MCP 처리기로: 작업의 실행에만 열리고, 허용한 항목은 그 작업에서 묻지 않고 하고
//! 알린다(장부에 "하고 알림"으로 남는다).

use std::sync::{Arc, Mutex};

use axum::http::request::Parts;
use chrono::Utc;
use lucia_core::Initiator;
use lucia_store::{NewTask, Store};
use rmcp::handler::server::tool::Extension;
use rmcp::handler::server::wrapper::Parameters;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::{LuciaMcp, MemoryAccess, RunGrants, RunId};
use crate::agent::RunProfile;
use crate::approvals::{ApprovalKind, KindCtx};
use crate::bounds::{Item, Level};
use crate::bounds_request::{BoundsRequestArgs, BoundsRequestKind, Need};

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
    )
    .with_notes(Some(crate::notes::Notes::new(store.clone())));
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

/// MCP 서버가 도구 하나를 부르는 모양 그대로(호출과 실행을 싣고) 처리기를 부른다.
fn call(mcp: &LuciaMcp, tool: &str, run: &str, grants: RunGrants, args: Value) -> String {
    let parts = parts_for(run, grants);
    let c = mcp.ask_call(tool, args.clone(), Some(&parts));
    let actor = crate::bounds::Actor {
        run: Some(run.to_owned()),
        human: grants.human,
        tz: TZ,
    };
    crate::bounds::ACTOR.sync_scope(actor, || {
        crate::asks::CALL.sync_scope(c, || mcp.dispatch_replay(tool, &args, parts).unwrap())
    })
}

fn ask(mcp: &LuciaMcp, run: &str, grants: RunGrants) -> String {
    mcp.bounds_request(
        Extension(parts_for(run, grants)),
        Parameters(BoundsRequestArgs {
            needs: vec![Need {
                site: None,
                item: Some("notes".into()),
            }],
            why: "비교 메모를 책상에 붙이려고".into(),
        }),
    )
}

/// 작업의 실행(맡긴 작업·스스로 만든 작업)에만 열린다. 허용하면 그 작업에서는 묻기인 항목을 묻지 않고 하고, 장부에
/// "하고 알림"으로 남아 알림 카드(되돌리기)가 생긴다. 같은 항목도 다른 작업에서는 묻기 카드다.
#[tokio::test]
async fn the_tool_opens_only_in_task_runs_and_granted_items_are_done_and_noted() {
    for p in [RunProfile::Task, RunProfile::TaskLimited] {
        assert!(p.grants().allows("bounds_request"), "{p:?}");
    }
    for p in [
        RunProfile::Chat,
        RunProfile::Background,
        RunProfile::Followup,
        RunProfile::Ponder,
        RunProfile::GoalReview,
    ] {
        assert!(!p.grants().allows("bounds_request"), "{p:?}");
    }
    assert!(
        !RunProfile::Task
            .grants()
            .for_script()
            .allows("bounds_request")
    );

    let store = Arc::new(Mutex::new(Store::open_in_memory().unwrap()));
    let (mcp, mut posted) = server(&store);
    {
        let s = store.lock().unwrap();
        let mut b = crate::bounds::load(&s);
        b.set(Item::Notes, Level::Ask).unwrap();
        crate::bounds::save(&s, &b, "시험", Utc::now()).unwrap();
        for id in ["task-bm1", "task-bm2"] {
            s.create_task(
                &NewTask {
                    id,
                    title: "자료 정리",
                    brief: "정리",
                    initiator: Initiator::Human,
                    source: "chat",
                    run_id: None,
                    cause: "",
                    tainted: false,
                },
                Utc::now(),
            )
            .unwrap();
        }
    }
    let briefing = ask(&mcp, "briefing-bm", RunProfile::Background.grants());
    assert!(briefing.contains("쓸 수 없다"), "{briefing}");
    let run = crate::tasks::new_run_id("task-bm1");
    let task = RunProfile::Task.grants();
    let out = ask(&mcp, &run, task);
    assert!(out.starts_with("카드 한 장으로 청했다"), "{out}");
    let id = posted.try_recv().unwrap();
    let approval = store.lock().unwrap().approval(&id).unwrap().unwrap();
    let ctx = KindCtx {
        store: store.clone(),
        tz: TZ,
    };
    let done = BoundsRequestKind.execute(&approval, &ctx, None).await;
    assert!(done.ok, "{}", done.record);

    let added = call(&mcp, "note_add", &run, task, json!({"text": "비교 메모"}));
    assert!(!added.contains("카드"), "묻지 않고 한다: {added}");
    assert_eq!(store.lock().unwrap().live_notes().unwrap().len(), 1);
    let rows = store.lock().unwrap().autonomy_actions(5).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (rows[0].tool.as_str(), rows[0].level.as_str()),
        ("note_add", "notify")
    );
    assert!(
        store
            .lock()
            .unwrap()
            .recent_approvals(20)
            .unwrap()
            .iter()
            .any(|a| a.kind == crate::autonomy_card::KIND),
        "하고 알림: 되돌리기 카드"
    );
    // 다른 작업에서는 그대로 묻기 카드다.
    let other = call(
        &mcp,
        "note_add",
        &crate::tasks::new_run_id("task-bm2"),
        task,
        json!({"text": "다른 메모"}),
    );
    assert_eq!(other, crate::asks::POSTED_TEXT);
    assert_eq!(store.lock().unwrap().live_notes().unwrap().len(), 1);
}
