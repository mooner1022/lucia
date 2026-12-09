//! 묻기(결정 0078 A3): 묻기 카드, 단추 셋, 거절 기억, 카드 예산, 이어 가기를 실제 처리기와 승인 종류로 본다.
//! 도구 호출은 MCP 서버의 `call_tool`과 같이 [`crate::asks::CALL`]·[`crate::bounds::ACTOR`]를 싣고 부른다.

use std::sync::{Arc, Mutex};

use axum::http::request::Parts;
use chrono::{Duration as ChronoDuration, Utc};
use lucia_channel::memory::MemoryChannel;
use lucia_core::{Allowlist, ConversationId, UserId};
use lucia_store::{ApprovalStatus, Store};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::{LuciaMcp, MemoryAccess, RunGrants, RunId};
use crate::agent::RunProfile;
use crate::approvals::{ApprovalDesk, ApprovalKind, CardState, KindCtx};
use crate::asks::{self, BoundsAskKind, Decider, Verb};
use crate::bounds::{Item, Level};

const TZ: chrono_tz::Tz = chrono_tz::Asia::Seoul;

fn store() -> Arc<Mutex<Store>> {
    Arc::new(Mutex::new(Store::open_in_memory().unwrap()))
}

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
        asks::CALL.sync_scope(c, || mcp.dispatch_replay(tool, &args, parts).unwrap())
    })
}

fn unattended() -> RunGrants {
    RunProfile::Background.grants()
}

fn human() -> RunGrants {
    RunProfile::Chat.grants()
}

fn set_bound(store: &Mutex<Store>, item: Item, level: Level) {
    let s = store.lock().unwrap();
    let mut b = crate::bounds::load(&s);
    b.set(item, level).unwrap();
    crate::bounds::save(&s, &b, "시험", Utc::now()).unwrap();
}

fn asks_of(store: &Mutex<Store>) -> Vec<lucia_store::Approval> {
    store
        .lock()
        .unwrap()
        .recent_approvals(100)
        .unwrap()
        .into_iter()
        .filter(|a| a.kind == asks::KIND_BOUNDS_ASK)
        .collect()
}

fn approval(store: &Mutex<Store>, id: &str) -> lucia_store::Approval {
    store.lock().unwrap().approval(id).unwrap().unwrap()
}

fn kind(mcp: &LuciaMcp) -> BoundsAskKind {
    BoundsAskKind {
        replay: Some(Arc::new(mcp.clone())),
    }
}

fn ctx(store: &Arc<Mutex<Store>>) -> KindCtx {
    KindCtx {
        store: store.clone(),
        tz: TZ,
    }
}

fn desk(store: &Arc<Mutex<Store>>, mcp: &LuciaMcp) -> ApprovalDesk<MemoryChannel> {
    let (tx, _rx) = mpsc::channel(4);
    let (ptx, _prx) = mpsc::channel(4);
    let (adapter, _handle) = MemoryChannel::with_buttons(2000, tx, ptx);
    ApprovalDesk::new(
        store.clone(),
        Arc::new(adapter),
        crate::engine::Access::Fixed(Allowlist::new().allow("memory", "42", UserId("me".into()))),
        TZ,
        Some(ConversationId("dm-1".into())),
    )
    .register(kind(mcp))
    .register(crate::delegation::SiteEgressKind)
}

fn goal(title: &str) -> Value {
    json!({"title": title, "purpose": "기한 안에", "success": "끝냄"})
}

/// 묻기인 항목의 도구가 사람 없는 실행에서 카드를 올리고 곧바로 답한다(실행은 이어 간다). 카드는 호출을 고정하고,
/// [이번만]을 누르면 데몬이 그 호출을 그대로 해 장부에 "사용자가 승인함"으로 남긴다(알림 카드는 없다).
#[tokio::test]
async fn an_ask_bound_raises_a_card_and_approval_applies_the_frozen_call() {
    let store = store();
    let (mcp, mut posted) = server(&store);
    set_bound(&store, Item::Notes, Level::Ask);
    let out = call(
        &mcp,
        "note_add",
        "briefing-ask1",
        unattended(),
        json!({"text": "우유 사기"}),
    );
    assert_eq!(out, asks::POSTED_TEXT);
    assert!(
        store.lock().unwrap().live_notes().unwrap().is_empty(),
        "묻기라 아직 하지 않았다"
    );
    let id = posted.try_recv().expect("카드를 데스크에 넘긴다");
    let a = approval(&store, &id);
    assert_eq!(a.kind, asks::KIND_BOUNDS_ASK);
    assert_eq!(a.payload["tool"], "note_add");
    assert_eq!(a.payload["args"]["text"], "우유 사기");
    assert_eq!(a.payload["item"], "notes");
    assert_eq!(a.payload["cause"], "아침 브리핑");
    assert_eq!(a.payload["defer_quiet"], true);
    assert!(a.summary.contains("우유 사기"), "{}", a.summary);
    let hours = (a.expires_at - a.requested_at).num_hours();
    assert!((11..=12).contains(&hours), "12시간 수명: {hours}");
    let tag = store.lock().unwrap().ask_card(&id).unwrap().unwrap();
    assert!(!tag.deferred());

    let done = kind(&mcp).execute(&a, &ctx(&store), None).await;
    assert!(done.ok, "{}", done.record);
    let notes = store.lock().unwrap().live_notes().unwrap();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].text, "우유 사기");
    let rows = store.lock().unwrap().autonomy_actions(5).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (
            rows[0].tool.as_str(),
            rows[0].level.as_str(),
            rows[0].run.as_deref()
        ),
        ("note_add", asks::APPROVED, Some("briefing-ask1"))
    );
    assert!(
        !store
            .lock()
            .unwrap()
            .recent_approvals(20)
            .unwrap()
            .iter()
            .any(|a| a.kind == crate::autonomy_card::KIND),
        "방금 승인했으니 알림 카드는 없다"
    );
}

/// 카드 길이 없는 실행(데스크 없음)은 지금처럼 거절하고, 사람이 대화 중인 실행은 틀이 보지 않는다.
#[test]
fn without_a_desk_the_old_refusal_stays_and_humans_are_untouched() {
    let store = store();
    let (tx, _rx) = mpsc::unbounded_channel();
    let bare = LuciaMcp::new(
        tx,
        None,
        std::time::Duration::from_secs(1),
        Some(MemoryAccess::new(store.clone())),
        None,
        None,
        None,
    )
    .with_notes(Some(crate::notes::Notes::new(store.clone())));
    set_bound(&store, Item::Notes, Level::Ask);
    let out = call(
        &bare,
        "note_add",
        "briefing-ask2",
        unattended(),
        json!({"text": "a"}),
    );
    assert!(out.contains("카드로 물을 길이 아직 없다"), "{out}");
    assert!(asks_of(&store).is_empty());
    let out = call(
        &bare,
        "note_add",
        "chat-ask2",
        human(),
        json!({"text": "b"}),
    );
    assert!(!out.contains("하지 않았다"), "{out}");
    assert!(store.lock().unwrap().asks_pending().unwrap().is_empty());
}

/// 카드를 올린 뒤 대상이 바뀌면 승인해도 하지 않는다(사용자가 본 것과 다른 일을 하지 않게).
#[tokio::test]
async fn a_target_changed_after_the_card_is_not_applied() {
    let store = store();
    let (mcp, mut posted) = server(&store);
    let made = call(
        &mcp,
        "note_add",
        "chat-ask3",
        human(),
        json!({"text": "처음"}),
    );
    let note = store.lock().unwrap().live_notes().unwrap()[0].clone();
    assert!(!made.is_empty());
    set_bound(&store, Item::Notes, Level::Ask);
    let out = call(
        &mcp,
        "note_update",
        "briefing-ask3",
        unattended(),
        json!({"id": note.id, "text": "Lucia가 고침"}),
    );
    assert_eq!(out, asks::POSTED_TEXT);
    let id = posted.try_recv().unwrap();
    call(
        &mcp,
        "note_update",
        "chat-ask3",
        human(),
        json!({"id": note.id, "text": "사람이 고침"}),
    );
    let done = kind(&mcp)
        .execute(&approval(&store, &id), &ctx(&store), None)
        .await;
    assert!(!done.ok);
    assert!(done.status.contains("바뀌어"), "{}", done.status);
    assert_eq!(
        store.lock().unwrap().note(&note.id).unwrap().unwrap().text,
        "사람이 고침"
    );
}

/// [앞으로 이런 건 알아서]는 넓힐 수 있을 때만 나오고, 누르면 그 항목만 하고 알림이 된다. 외부 글을 읽은 실행의
/// 카드에는 나오지 않고 한 줄이 붙는다. 누른 때 엄격 모드면 이번만 하고 틀은 그대로다.
#[tokio::test]
async fn the_always_button_widens_only_that_item_and_only_when_allowed() {
    let store = store();
    let (mcp, mut posted) = server(&store);
    set_bound(&store, Item::Notes, Level::Ask);
    set_bound(&store, Item::GoalCreate, Level::Ask);
    let before = crate::bounds::load(&store.lock().unwrap());

    call(
        &mcp,
        "note_add",
        "briefing-ask4",
        unattended(),
        json!({"text": "넓힘"}),
    );
    let id = posted.try_recv().unwrap();
    let a = approval(&store, &id);
    assert!(
        a.payload["widen"]
            .as_str()
            .is_some_and(|s| s.contains("묻지 않고 하고"))
    );
    let card = kind(&mcp).card(&a, ConversationId("dm-1".into()), TZ, CardState::Open);
    let labels: Vec<_> = card.buttons.iter().map(|b| b.label.as_str()).collect();
    assert_eq!(labels, ["이번만", "앞으로 이런 건 알아서", "안 됨"]);
    let done = kind(&mcp).execute_always(&a, &ctx(&store)).await;
    assert!(done.ok && done.record.contains("앞으로"), "{}", done.record);
    let after = crate::bounds::load(&store.lock().unwrap());
    assert_eq!(after.chosen(Item::Notes), Some(Level::Notify));
    for item in Item::ALL {
        if item != Item::Notes {
            assert_eq!(after.chosen(item), before.chosen(item), "{item:?}");
        }
    }
    assert_eq!(store.lock().unwrap().live_notes().unwrap().len(), 1);

    // 외부 글을 읽은 실행: 셋째 단추 없이 한 줄.
    crate::situation::mark_tainted("briefing-ask4t");
    call(
        &mcp,
        "goal_create",
        "briefing-ask4t",
        unattended(),
        goal("외부 글 목표"),
    );
    let id = posted.try_recv().unwrap();
    let a = approval(&store, &id);
    assert!(a.payload["widen"].is_null());
    let card = kind(&mcp).card(&a, ConversationId("dm-1".into()), TZ, CardState::Open);
    assert_eq!(card.buttons.len(), 2);
    assert!(card.body.contains(asks::TAINTED_NOTE));

    // 누른 때 엄격 모드: 이번만.
    call(
        &mcp,
        "goal_create",
        "briefing-ask4s",
        unattended(),
        goal("엄격 목표"),
    );
    let id = posted.try_recv().unwrap();
    crate::security::set_mode(
        &store.lock().unwrap(),
        crate::security::Mode::Strict,
        "시험",
        Utc::now(),
    )
    .unwrap();
    let done = kind(&mcp)
        .execute_always(&approval(&store, &id), &ctx(&store))
        .await;
    assert!(done.ok && done.record.contains("이번만"), "{}", done.record);
    assert_eq!(
        crate::bounds::load(&store.lock().unwrap()).chosen(Item::GoalCreate),
        Some(Level::Ask)
    );
}

/// [안 됨]은 거절 기억에 적는다. 30일 동안 같은 열쇠는 카드 없이 거절 사실로 답하고, 다른 열쇠·사람이 있는 실행·지운
/// 뒤에는 다시 묻는다. 있던 카드 종류(위임 밖 사이트)의 거절도 적히고, 만료는 거절이 아니다.
#[tokio::test]
async fn refusals_are_remembered_per_key_for_thirty_days() {
    let store = store();
    let (mcp, mut posted) = server(&store);
    let desk = desk(&store, &mcp);
    set_bound(&store, Item::GoalCreate, Level::Ask);
    call(
        &mcp,
        "goal_create",
        "briefing-ask5",
        unattended(),
        goal("마라톤"),
    );
    let id = posted.try_recv().unwrap();
    let said = desk.decide(&id, Verb::Deny).await.unwrap();
    assert!(said.contains("거절"), "{said}");
    let refusals = store.lock().unwrap().ask_refusals(10).unwrap();
    assert_eq!(refusals.len(), 1);
    assert_eq!(
        (
            refusals[0].item.as_str(),
            refusals[0].key.as_str(),
            refusals[0].tool.as_str()
        ),
        ("goal_create", "마라톤", "goal_create")
    );

    // 같은 열쇠: 카드 없이 거절 사실로.
    let again = call(
        &mcp,
        "goal_create",
        "briefing-ask5b",
        unattended(),
        goal("마라톤"),
    );
    assert!(
        again.contains("거절했다") && again.contains("다시 청하지 않는다"),
        "{again}"
    );
    assert!(posted.try_recv().is_err());
    // 다른 열쇠는 묻는다.
    let other = call(
        &mcp,
        "goal_create",
        "briefing-ask5c",
        unattended(),
        goal("수영"),
    );
    assert_eq!(other, asks::POSTED_TEXT);
    let _ = posted.try_recv().unwrap();
    // 사람이 대화 중이면 거절 기억이 걸리지 않는다.
    let by_human = call(&mcp, "goal_create", "chat-ask5", human(), goal("마라톤"));
    assert!(by_human.starts_with("목표 goal-"), "{by_human}");
    // 30일이 지나면 다시 묻는다.
    {
        let s = store.lock().unwrap();
        assert!(asks::refused(&s, Item::GoalCreate, "마라톤", Utc::now()).is_some());
        assert!(
            asks::refused(
                &s,
                Item::GoalCreate,
                "마라톤",
                Utc::now() + ChronoDuration::days(31)
            )
            .is_none()
        );
        // 지우면 다시 묻는다(줄은 남는다).
        assert!(s.clear_ask_refusal(refusals[0].id, Utc::now()).unwrap());
    }
    let cleared = call(
        &mcp,
        "goal_create",
        "briefing-ask5d",
        unattended(),
        goal("마라톤"),
    );
    assert_eq!(cleared, asks::POSTED_TEXT);
    assert_eq!(store.lock().unwrap().ask_refusals(10).unwrap().len(), 1);

    // 있던 종류: 위임 밖 사이트 카드의 거절도 같은 표에. 만료는 적지 않는다.
    let (ptx, mut prx) = mpsc::unbounded_channel();
    let said = crate::delegation::request_egress(
        &store,
        Some(&ptx),
        TZ,
        "blocked.example.org",
        "https://blocked.example.org/a",
        "읽어 보려고",
        "briefing-ask5e",
    );
    assert!(said.contains("카드를 올렸다"), "{said}");
    let egress = prx.try_recv().unwrap();
    desk.decide(&egress, Verb::Deny).await.unwrap();
    let refusals = store.lock().unwrap().ask_refusals(10).unwrap();
    assert_eq!(refusals[0].tool, crate::delegation::KIND_SITE_EGRESS);
    assert_eq!(refusals[0].key, "blocked.example.org");
    let again = crate::delegation::request_egress(
        &store,
        Some(&ptx),
        TZ,
        "blocked.example.org",
        "https://blocked.example.org/b",
        "다시",
        "briefing-ask5f",
    );
    assert!(again.contains("거절했다"), "{again}");
    // 만료(데스크의 정리): 거절 기억에 넣지 않는다.
    let old = Utc::now() - ChronoDuration::hours(13);
    {
        let s = store.lock().unwrap();
        s.create_approval(
            &lucia_store::NewApproval {
                id: "ask-expired".into(),
                kind: asks::KIND_BOUNDS_ASK.into(),
                payload: json!({"tool": "goal_create", "item": "goal_create"}),
                summary: "목표 만들기: 지난 것".into(),
                run_id: Some("briefing-ask5g".into()),
                expires_at: old + ChronoDuration::hours(12),
            },
            old,
        )
        .unwrap();
        asks::tag(
            &s,
            "ask-expired",
            &asks::Ask {
                item: Item::GoalCreate,
                key: "지난 것",
                tool: "goal_create",
                run: "briefing-ask5g",
                tainted: false,
            },
            false,
            old,
        );
    }
    desk.sweep().await;
    assert_eq!(
        approval(&store, "ask-expired").status,
        ApprovalStatus::Expired
    );
    assert_eq!(
        store.lock().unwrap().ask_refusals(10).unwrap().len(),
        2,
        "만료는 거절이 아니다"
    );
}

/// 카드 예산: 실행 하나·하루 상한을 넘으면 카드 없이 미루고(승인 줄은 만든다), 다음 날 오래된 것부터 올린다. 같은
/// 열쇠의 카드가 기다리면 새로 만들지 않는다. 사람이 대화 중인 실행은 예산과 상관없다.
#[tokio::test]
async fn the_card_budget_defers_and_releases_the_next_day_oldest_first() {
    let store = store();
    let (mcp, mut posted) = server(&store);
    set_bound(&store, Item::GoalCreate, Level::Ask);
    asks::set_limits(&store.lock().unwrap(), 2, 3, "시험", Utc::now()).unwrap();
    for t in ["가", "나"] {
        assert_eq!(
            call(&mcp, "goal_create", "briefing-ask6", unattended(), goal(t)),
            asks::POSTED_TEXT
        );
        posted.try_recv().unwrap();
    }
    // 같은 실행의 셋째: 미룬다.
    let third = call(
        &mcp,
        "goal_create",
        "briefing-ask6",
        unattended(),
        goal("다"),
    );
    assert_eq!(third, asks::DEFERRED_TEXT);
    assert!(
        posted.try_recv().is_err(),
        "미룬 것은 데스크에 넘기지 않는다"
    );
    // 같은 열쇠가 기다리면 새로 만들지 않는다.
    let dup = call(
        &mcp,
        "goal_create",
        "briefing-ask6b",
        unattended(),
        goal("가"),
    );
    assert_eq!(dup, asks::PENDING_TEXT);
    // 다른 실행은 하루 상한(3)까지.
    assert_eq!(
        call(
            &mcp,
            "goal_create",
            "briefing-ask6b",
            unattended(),
            goal("라")
        ),
        asks::POSTED_TEXT
    );
    posted.try_recv().unwrap();
    assert_eq!(
        call(
            &mcp,
            "goal_create",
            "briefing-ask6b",
            unattended(),
            goal("마")
        ),
        asks::DEFERRED_TEXT
    );
    // 사람은 예산과 상관없고 꼬리표도 없다.
    let by_human = call(&mcp, "goal_create", "chat-ask6", human(), goal("바"));
    assert!(by_human.starts_with("목표 goal-"), "{by_human}");
    let s = store.lock().unwrap();
    assert_eq!(asks::today_count(&s, TZ, Utc::now()), 3);
    let deferred = s.asks_deferred().unwrap();
    assert_eq!(deferred.len(), 2);
    assert!(asks::held_back(&s, &deferred[0].approval_id));
    let days = (s
        .approval(&deferred[0].approval_id)
        .unwrap()
        .unwrap()
        .expires_at
        - Utc::now())
    .num_hours();
    assert!(days >= 70, "미룬 것은 3일: {days}");
    // 오늘 미룬 것은 오늘 올리지 않는다. 다음 날 오래된 것부터.
    assert!(asks::release_deferred(&s, TZ, Utc::now()).is_empty());
    let released = asks::release_deferred(&s, TZ, Utc::now() + ChronoDuration::days(1));
    assert_eq!(
        released,
        deferred
            .iter()
            .map(|c| c.approval_id.clone())
            .collect::<Vec<_>>()
    );
    assert!(!asks::held_back(&s, &released[0]));
}

/// 이어 가기: 맡긴 작업의 실행이 올린 카드는 이어 하기 정보를 싣지 않고(세션을 잇는다), 그 카드가 기다리는 동안
/// 작업은 기다리고, 모두 정해지면 결과 글로 이어 연다(알린 것으로 적어 두 번 싣지 않는다). 상주 세션의 실행(후속
/// 조치)이 올린 카드는 이어 하기 정보를 싣는다.
#[tokio::test]
async fn task_cards_hold_the_task_and_standing_runs_carry_resume() {
    let store = store();
    let (mcp, mut posted) = server(&store);
    let desk = desk(&store, &mcp);
    set_bound(&store, Item::GoalCreate, Level::Ask);
    let run = crate::tasks::new_run_id("task-ask7");
    assert_eq!(
        call(&mcp, "goal_create", &run, unattended(), goal("작업 목표")),
        asks::POSTED_TEXT
    );
    let id = posted.try_recv().unwrap();
    let a = approval(&store, &id);
    assert!(a.payload["resume"].is_null(), "작업은 세션을 잇는다");
    assert_eq!(a.payload["cause"], "작업 task-ask7");
    {
        let s = store.lock().unwrap();
        assert!(asks::task_waits(&s, "task-ask7"));
        assert!(!asks::task_ready(&s, "task-ask7"));
        assert!(asks::task_results(&s, "task-ask7", Utc::now()).is_none());
    }
    desk.decide(&id, Verb::Once).await.unwrap();
    {
        let s = store.lock().unwrap();
        assert!(!asks::task_waits(&s, "task-ask7"));
        assert!(asks::task_ready(&s, "task-ask7"));
        let text = asks::task_results(&s, "task-ask7", Utc::now()).unwrap();
        assert!(text.starts_with(asks::RESUME_MARK), "{text}");
        assert!(
            text.contains("승인되어 했다") && text.contains("작업 목표"),
            "{text}"
        );
        assert!(!asks::task_ready(&s, "task-ask7"), "한 번만 싣는다");
        assert_eq!(s.goals(false).unwrap().len(), 1, "승인한 것은 데몬이 했다");
    }

    // 상주 세션의 실행(후속 조치): 이어 하기 정보를 싣는다.
    crate::runctx::register(
        "followup-ask7",
        crate::runctx::RunCtx {
            followup: Some("followup-7".into()),
            resume: Some(crate::runctx::Resume {
                task: "약국 찾기".into(),
                origin: "chat".into(),
                conversation: None,
                depth: 0,
            }),
            ..Default::default()
        },
    );
    call(
        &mcp,
        "goal_create",
        "followup-ask7",
        unattended(),
        goal("후속 목표"),
    );
    let id = posted.try_recv().unwrap();
    let a = approval(&store, &id);
    assert_eq!(a.payload["resume"]["task"], "약국 찾기");
    assert_eq!(a.payload["ctx"]["followup"], "followup-7");
}

/// 관리 화면의 [이번만]은 미룬 것(카드가 아직 없는 것)에도 답한다.
#[tokio::test]
async fn the_admin_answers_deferred_asks_too() {
    let store = store();
    let (mcp, mut posted) = server(&store);
    let desk = desk(&store, &mcp);
    set_bound(&store, Item::GoalCreate, Level::Ask);
    asks::set_limits(&store.lock().unwrap(), 1, 10, "시험", Utc::now()).unwrap();
    call(
        &mcp,
        "goal_create",
        "briefing-ask8",
        unattended(),
        goal("하나"),
    );
    posted.try_recv().unwrap();
    assert_eq!(
        call(
            &mcp,
            "goal_create",
            "briefing-ask8",
            unattended(),
            goal("둘")
        ),
        asks::DEFERRED_TEXT
    );
    let deferred = store.lock().unwrap().asks_deferred().unwrap()[0]
        .approval_id
        .clone();
    let said = desk.decide(&deferred, Verb::Once).await.unwrap();
    assert!(said.contains("했습니다"), "{said}");
    let goals = store.lock().unwrap().goals(false).unwrap();
    assert!(goals.iter().any(|g| g.title == "둘"), "{goals:?}");
    assert!(
        desk.decide(&deferred, Verb::Once).await.is_err(),
        "두 번은 답하지 않는다"
    );
}

/// 카드 길을 낸 도구마다: 묻기에서 카드를 올리고 아무것도 쓰지 않으며, 승인하면 그 호출을 그대로 해서 장부에
/// "사용자가 승인함"으로 남는다(파일·스킬·작업 도구는 그 접근이 있는 서버가 따로 필요해 아래 시험이 본다).
#[tokio::test]
async fn every_askable_tool_round_trips_through_its_card() {
    let store = store();
    let (mcp, mut posted) = server(&store);
    asks::set_limits(&store.lock().unwrap(), 5, 50, "시험", Utc::now()).unwrap();
    let base = crate::bounds::load(&store.lock().unwrap());
    let restore = |s: &Arc<Mutex<Store>>| {
        crate::bounds::save(&s.lock().unwrap(), &base, "시험", Utc::now()).unwrap();
    };
    // 고칠 대상을 사람 없는 실행이 묻지 않고 만들고(장부의 되돌릴 자료에서 id를 얻는다) 돌려준다.
    let made = |tool: &str, args: Value| -> String {
        let out = call(&mcp, tool, "briefing-rt-prep", unattended(), args);
        let rows = store.lock().unwrap().autonomy_actions(1).unwrap();
        assert_eq!(rows[0].tool, tool, "{out}");
        let undo: Value = serde_json::from_str(rows[0].undo.as_deref().unwrap_or("null")).unwrap();
        undo["id"]
            .as_str()
            .unwrap_or_else(|| panic!("{tool}: {out} / {undo}"))
            .to_owned()
    };
    {
        let s = store.lock().unwrap();
        s.write_memory(
            &lucia_store::MemoryWrite {
                slug: "old-trip",
                section: lucia_store::MemorySection::Topic,
                title: "지난 여행",
                summary: "작년 여행",
                body: "- 부산",
            },
            None,
            lucia_store::MemoryAuthor::Agent,
            None,
            "시험",
            Utc::now(),
        )
        .unwrap();
    }
    let sit = made(
        "situation_add",
        json!({"kind": "waiting", "summary": "택배"}),
    );
    let sit2 = made(
        "situation_add",
        json!({"kind": "waiting", "summary": "등기"}),
    );
    let due = |days: i64| {
        (Utc::now() + ChronoDuration::days(days))
            .with_timezone(&TZ)
            .format("%Y-%m-%d 18:00")
            .to_string()
    };
    let nudge = made("nudge_create", json!({"title": "서류 내기", "due": due(1)}));
    let goal_id = made("goal_create", goal("고칠 목표"));
    let agenda = made("agenda_add", json!({"title": "고칠 의제"}));
    let note = made("note_add", json!({"text": "고칠 메모"}));
    let cases: Vec<(&str, Value)> = vec![
        (
            "situation_add",
            json!({"kind": "waiting", "summary": "새 택배"}),
        ),
        (
            "situation_update",
            json!({"id": sit, "summary": "택배 내일 옴"}),
        ),
        ("situation_resolve", json!({"id": sit2})),
        ("note_add", json!({"text": "새 메모"})),
        ("note_update", json!({"id": note, "text": "고친 메모"})),
        (
            "memory_archive",
            json!({"name": "old-trip", "restore": false, "reason": "지난 일"}),
        ),
        (
            "followup_create",
            json!({
                "when": (Utc::now() + ChronoDuration::days(2)).with_timezone(&TZ).format("%Y-%m-%d 09:00").to_string(),
                "task": "택배 확인"
            }),
        ),
        ("nudge_create", json!({"title": "새 마감", "due": due(2)})),
        ("nudge_done", json!({"id": nudge})),
        ("goal_create", goal("새 목표")),
        ("goal_update", json!({"id": goal_id, "note": "반쯤 했다"})),
        ("agenda_add", json!({"title": "새 의제"})),
        (
            "agenda_update",
            json!({"id": agenda, "next_step": "다음 걸음"}),
        ),
    ];
    for (n, (tool, args)) in cases.into_iter().enumerate() {
        let item = asks::askable(tool).unwrap();
        set_bound(&store, item, Level::Ask);
        let run = format!("briefing-rt{n}");
        if tool == "goal_update" {
            // 목표 점검 실행: 맡은 목표만 고친다(카드에 그 맥락이 고정된다).
            crate::runctx::register(
                &run,
                crate::runctx::RunCtx {
                    goal: Some(goal_id.clone()),
                    goal_review: true,
                    ..Default::default()
                },
            );
        }
        let rows = store.lock().unwrap().autonomy_actions(100).unwrap().len();
        let out = call(&mcp, tool, &run, unattended(), args);
        assert_eq!(out, asks::POSTED_TEXT, "{tool}");
        let id = posted.try_recv().unwrap_or_else(|_| panic!("{tool}: 카드"));
        assert!(posted.try_recv().is_err(), "{tool}: 카드는 한 장");
        assert_eq!(
            store.lock().unwrap().autonomy_actions(100).unwrap().len(),
            rows,
            "{tool}: 묻기에서는 쓰지 않는다"
        );
        let done = kind(&mcp)
            .execute(&approval(&store, &id), &ctx(&store), None)
            .await;
        assert!(done.ok, "{tool}: {}", done.record);
        let last = store.lock().unwrap().autonomy_actions(1).unwrap()[0].clone();
        assert_eq!(
            (last.tool.as_str(), last.level.as_str(), last.run.as_deref()),
            (tool, asks::APPROVED, Some(run.as_str())),
            "{tool}"
        );
        restore(&store);
    }
}

/// 파일·스킬·작업 도구도 카드 → 승인 왕복이 된다(A3-나 0-4): 그 접근이 있는 서버로 묻기에서 카드를 올리고 아무것도 쓰지
/// 않으며, 승인하면 고정한 호출을 그대로 해 장부에 "사용자가 승인함"으로 남는다.
#[tokio::test]
async fn file_skill_and_task_tools_round_trip_through_their_cards() {
    use crate::tools::{Grade, Group, Policy};
    let _ = rustls::crypto::ring::default_provider().install_default();
    let store = store();
    let dir = std::env::temp_dir().join(format!("lucia-ask-rt-{}", uuid::Uuid::new_v4().simple()));
    let files = Arc::new(crate::files::FileStore::new(
        dir.join("files"),
        reqwest::Client::new(),
        store.clone(),
    ));
    let (tx, _rx) = mpsc::unbounded_channel();
    let (posts, mut posted) = mpsc::unbounded_channel();
    let (jobs, mut job_rx) = mpsc::unbounded_channel();
    let (notes, _note_rx) = mpsc::unbounded_channel();
    let mcp = LuciaMcp::new(
        tx,
        None,
        std::time::Duration::from_secs(1),
        Some(MemoryAccess {
            posts: Some(posts.clone()),
            ..MemoryAccess::new(store.clone())
        }),
        None,
        Some(files.clone()),
        None,
    )
    .with_skills(Some(crate::skills::SkillAccess {
        store: store.clone(),
        files: crate::skills::SkillFiles {
            dir: dir.join("skills"),
        },
        posts: Some(posts),
    }))
    .with_tasks(Some(crate::tasks::TaskAccess {
        store: store.clone(),
        jobs,
        notes,
        dev: None,
        posts: None,
        stops: None,
    }));
    asks::set_limits(&store.lock().unwrap(), 5, 50, "시험", Utc::now()).unwrap();
    // 사람 없는 실행의 범위(파일·스킬 쓰기·작업 갈래). 스킬 쓰기를 여는 사람 없는 실행 종류는 회고뿐이라(정해진 일)
    // 범위를 직접 짓는다.
    let grants = Policy::new(
        &[
            Group::Report,
            Group::Files,
            Group::SkillWrite,
            Group::Skills,
            Group::Tasks,
        ],
        Grade::LocalWrite,
        false,
    );
    // 보관할 파일은 사람이 먼저 만든다.
    let made = call(
        &mcp,
        "file_create",
        "chat-rt-f",
        human(),
        json!({"name": "메모.txt", "content": "보관할 것"}),
    );
    let file_id = made
        .split("id=")
        .nth(1)
        .and_then(|r| r.split_whitespace().next())
        .map(str::to_owned)
        .unwrap_or_else(|| panic!("파일 id: {made}"));
    let cases: Vec<(&str, Value)> = vec![
        (
            "file_create",
            json!({"name": "정리/목록.md", "content": "- 하나"}),
        ),
        ("file_keep", json!({"id": file_id, "title": "보관 메모"})),
        (
            "skill_save",
            json!({
                "name": "count-mail",
                "title": "메일 세기",
                "description": "메일을 셀 때",
                "body": "1. 센다",
                "revision": 0,
                "reason": "자주 한다"
            }),
        ),
        (
            "task_start",
            json!({"title": "최저가 비교", "brief": "세 곳 최저가 비교"}),
        ),
    ];
    for (n, (tool, args)) in cases.into_iter().enumerate() {
        let item = asks::askable(tool).unwrap();
        set_bound(&store, item, Level::Ask);
        let run = format!("briefing-rtf{n}");
        let rows = store.lock().unwrap().autonomy_actions(100).unwrap().len();
        let out = call(&mcp, tool, &run, grants, args);
        assert_eq!(out, asks::POSTED_TEXT, "{tool}");
        let id = posted.try_recv().unwrap_or_else(|_| panic!("{tool}: 카드"));
        assert_eq!(
            store.lock().unwrap().autonomy_actions(100).unwrap().len(),
            rows,
            "{tool}: 묻기에서는 쓰지 않는다"
        );
        assert!(
            job_rx.try_recv().is_err(),
            "{tool}: 묻기에서는 작업을 넣지 않는다"
        );
        let done = kind(&mcp)
            .execute(&approval(&store, &id), &ctx(&store), None)
            .await;
        assert!(done.ok, "{tool}: {}", done.record);
        let last = store.lock().unwrap().autonomy_actions(1).unwrap()[0].clone();
        assert_eq!(
            (last.tool.as_str(), last.level.as_str(), last.run.as_deref()),
            (tool, asks::APPROVED, Some(run.as_str())),
            "{tool}"
        );
        // 승인 뒤에 쌓인 다른 카드(스킬 알림 등)는 비운다.
        while posted.try_recv().is_ok() {}
    }
    assert!(
        job_rx.try_recv().is_ok(),
        "승인한 작업은 작업 줄에 들어간다"
    );
    assert!(store.lock().unwrap().skill("count-mail").unwrap().is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

/// 꼴이 틀린 호출은 카드가 되지 않는다(A3-나 0-3): 틀이 묻기여도 카드를 만들지 않고 인자 오류로 답한다(승인해도 할 수
/// 없는 카드가 남지 않게).
#[test]
fn malformed_calls_do_not_become_cards() {
    let store = store();
    let (mcp, mut posted) = server(&store);
    asks::set_replayer(Arc::new(mcp.clone()));
    set_bound(&store, Item::GoalCreate, Level::Ask);
    let run = "briefing-bad1";
    let parts = parts_for(run, unattended());
    // 제목이 숫자인 호출(도구의 인자 타입으로 읽히지 않는다).
    let c = mcp.ask_call("goal_create", json!({"title": 7}), Some(&parts));
    let actor = crate::bounds::Actor {
        run: Some(run.to_owned()),
        human: false,
        tz: TZ,
    };
    let said = crate::bounds::ACTOR.sync_scope(actor, || {
        asks::CALL.sync_scope(c, || {
            let s = store.lock().unwrap();
            let gate = crate::bounds::gate(&s, TZ, Some(run), false, Item::GoalCreate, Utc::now());
            gate.stop().unwrap()
        })
    });
    assert!(said.contains("인자를 읽지 못했다"), "{said}");
    assert!(asks_of(&store).is_empty(), "카드를 만들지 않는다");
    assert!(posted.try_recv().is_err());
    // 바른 호출은 그대로 카드가 된다.
    assert_eq!(
        call(
            &mcp,
            "goal_create",
            "briefing-bad2",
            unattended(),
            goal("바른 목표")
        ),
        asks::POSTED_TEXT
    );
}

/// 결정 0084: 맡긴 작업의 실행이 부른 도구가 카드를 올리면 MCP 서버가 그 도구의 답을 돌려주기 전에 카드의 답을 기다렸다가
/// 결과를 답 뒤에 붙인다. 보고(`report_result`), 사람이 대화 중인 실행, 작업이 아닌 실행에는 붙이지 않는다.
#[tokio::test(start_paused = true)]
async fn a_delegated_task_call_returns_with_the_answer_to_its_card() {
    use rmcp::model::{CallToolResponse, CallToolResult, ContentBlock};
    let store = store();
    let (mcp, _posted) = server(&store);
    let now = Utc::now();
    store
        .lock()
        .unwrap()
        .create_task(
            &lucia_store::NewTask {
                id: "task-cw1",
                title: "조사",
                brief: "조사한다",
                initiator: lucia_core::Initiator::Human,
                source: "chat",
                run_id: None,
                cause: "",
                tainted: false,
            },
            now,
        )
        .unwrap();
    let run = "task-cw1-r1";
    assert!(
        mcp.card_wait_before("report_result", Some(run), false)
            .is_none()
    );
    assert!(
        mcp.card_wait_before("browser_open", Some(run), true)
            .is_none()
    );
    assert!(
        mcp.card_wait_before("browser_open", Some("followup-1"), false)
            .is_none()
    );
    let waiting = mcp
        .card_wait_before("browser_open", Some(run), false)
        .expect("맡긴 작업의 실행");
    // 도구가 도는 동안 올린 카드(위임 밖 사이트).
    let (ptx, mut prx) = mpsc::unbounded_channel();
    set_bound(&store, Item::BrowseTask, Level::Ask);
    let said = crate::delegation::request_egress(
        &store,
        Some(&ptx),
        TZ,
        "shop.example.org",
        "https://shop.example.org/list",
        "Lucia가 열려던 주소",
        run,
    );
    let card = prx.try_recv().expect("카드 한 장");
    let answering = store.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(20)).await;
        let s = answering.lock().unwrap();
        s.decide_approval(&card, true, Utc::now()).unwrap();
        s.finish_approval(&card, true, "12시간 동안 열도록 했습니다.", Utc::now())
            .unwrap();
    });
    let started = tokio::time::Instant::now();
    let out = mcp
        .card_wait_after(
            Some(waiting),
            Ok(CallToolResult::success(vec![ContentBlock::text(said)]).into()),
        )
        .await
        .unwrap();
    assert!(started.elapsed() >= std::time::Duration::from_secs(20));
    let CallToolResponse::Complete(result) = out else {
        panic!("끝난 답이어야 한다");
    };
    let texts: Vec<String> = result
        .content
        .iter()
        .filter_map(|c| c.as_text().map(|t| t.text.clone()))
        .collect();
    assert_eq!(texts.len(), 2, "{texts:?}");
    assert!(texts[0].contains("카드를 올렸다"), "{texts:?}");
    assert!(
        texts[1].starts_with("[카드 결과]")
            && texts[1].contains("승인되어 했다: 사이트 열기 → shop.example.org"),
        "{texts:?}"
    );
}
