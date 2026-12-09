//! 한 번에 묻기(결정 0078 A3 2절): 묶음 카드 한 장, 그 작업에만 통함, 밖으로 나가는 항목 빼기, 외부 글을 읽은 실행은
//! 사이트만, 두 번째 요청 거절, 거절하면 항목마다 거절 기억.

use std::sync::{Arc, Mutex};

use chrono::Utc;
use lucia_channel::memory::MemoryChannel;
use lucia_core::{Allowlist, ConversationId, Initiator, TaskStatus, UserId};
use lucia_store::{NewTask, Store};
use serde_json::json;
use tokio::sync::mpsc;

use super::*;
use crate::approvals::{ApprovalDesk, ApprovalKind, CardState};
use crate::asks::{Decider, Verb};
use crate::bounds::{Gate, Item, Level};

const TZ: chrono_tz::Tz = chrono_tz::Asia::Seoul;

/// 사이트를 카드로 청하는 길을 보는 저장소: 맡긴 작업의 위임 밖 읽기(결정 0084)를 묻기로 내려 둔다. 기본 수준은
/// [`delegated_tasks_read_sites_without_asking`]이 본다.
fn store() -> Arc<Mutex<Store>> {
    let store = Arc::new(Mutex::new(Store::open_in_memory().unwrap()));
    set_bound(&store, Item::BrowseTask, Level::Ask);
    store
}

fn task(store: &Mutex<Store>, id: &str, initiator: Initiator) {
    store
        .lock()
        .unwrap()
        .create_task(
            &NewTask {
                id,
                title: "세 곳 가격 비교",
                brief: "세 쇼핑몰의 최저가",
                initiator,
                source: "chat",
                run_id: None,
                cause: "",
                tainted: false,
            },
            Utc::now(),
        )
        .unwrap();
}

fn set_bound(store: &Mutex<Store>, item: Item, level: Level) {
    let s = store.lock().unwrap();
    let mut b = crate::bounds::load(&s);
    b.set(item, level).unwrap();
    crate::bounds::save(&s, &b, "시험", Utc::now()).unwrap();
}

fn args(needs: &[(&str, &str)]) -> BoundsRequestArgs {
    BoundsRequestArgs {
        needs: needs
            .iter()
            .map(|(k, v)| match *k {
                "site" => Need {
                    site: Some((*v).to_owned()),
                    item: None,
                },
                _ => Need {
                    site: None,
                    item: Some((*v).to_owned()),
                },
            })
            .collect(),
        why: "가격표를 읽고 비교한 메모를 남기려고".into(),
    }
}

fn ask(
    store: &Mutex<Store>,
    posts: &mpsc::UnboundedSender<String>,
    run: &str,
    a: &BoundsRequestArgs,
) -> String {
    request(
        &store.lock().unwrap(),
        TZ,
        Some(posts),
        Some(run),
        false,
        a,
        Utc::now(),
    )
}

fn desk(store: &Arc<Mutex<Store>>) -> ApprovalDesk<MemoryChannel> {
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
    .register(BoundsRequestKind)
    .register(crate::delegation::SiteEgressKind)
}

fn gate(store: &Mutex<Store>, run: &str, item: Item) -> Gate {
    crate::bounds::gate(
        &store.lock().unwrap(),
        TZ,
        Some(run),
        false,
        item,
        Utc::now(),
    )
}

/// 묶음 카드 한 장: 사이트와 묻기인 항목을 모아 카드 하나로 올리고, 예산에서는 한 장으로 세며, 맡긴 작업은 그 카드를
/// 기다린다. 허용하면 그 작업의 실행(자식 실행 포함)에서만 통하고 다른 작업에는 안 통하며, 작업이 끝나면 안 통한다.
#[tokio::test]
async fn one_card_grants_only_this_task_until_it_ends() {
    let store = store();
    set_bound(&store, Item::Notes, Level::Ask);
    set_bound(&store, Item::GoalCreate, Level::Ask);
    task(&store, "task-br1", Initiator::Human);
    task(&store, "task-br2", Initiator::Human);
    let (posts, mut posted) = mpsc::unbounded_channel();
    let run = crate::tasks::new_run_id("task-br1");
    let out = ask(
        &store,
        &posts,
        &run,
        &args(&[
            ("site", "https://shop.example.com/list"),
            ("item", "책상 메모 붙이기·고치기"),
            ("item", "goal_create"),
            ("site", "shop.example.com"),
        ]),
    );
    assert!(out.starts_with("카드 한 장으로 청했다"), "{out}");
    assert!(out.contains("① shop.example.com 읽기"), "{out}");
    let id = posted.try_recv().expect("카드 한 장");
    assert!(posted.try_recv().is_err(), "한 장만");
    let a = store.lock().unwrap().approval(&id).unwrap().unwrap();
    assert_eq!(a.kind, KIND);
    assert_eq!(a.payload["task"], "task-br1");
    assert_eq!(
        a.payload["needs"].as_array().unwrap().len(),
        3,
        "같은 사이트는 한 번"
    );
    assert_eq!(a.payload["defer_quiet"], true);
    assert!(a.payload["resume"].is_null(), "작업은 세션을 잇는다");
    assert!(
        a.summary.contains("② 책상 메모 붙이기·고치기"),
        "{}",
        a.summary
    );
    {
        let s = store.lock().unwrap();
        let tag = s.ask_card(&id).unwrap().unwrap();
        assert_eq!(tag.key, "bounds_request:task-br1");
        assert_eq!(tag.scope, "task-br1");
        assert_eq!(
            s.asks_asked_in_scope("task-br1").unwrap(),
            1,
            "예산에서 한 장"
        );
        assert!(crate::asks::task_waits(&s, "task-br1"), "카드 기다림");
    }
    // 카드: 단추 둘과 필요한 것 목록.
    let card = BoundsRequestKind.card(&a, ConversationId("dm-1".into()), TZ, CardState::Open);
    let labels: Vec<&str> = card.buttons.iter().map(|b| b.label.as_str()).collect();
    assert_eq!(labels, ["이 작업에만 허용", "안 됨"]);
    assert!(
        card.fields
            .iter()
            .any(|f| f.name == "필요한 것" && f.value.contains("① shop\\.example\\.com 읽기")),
        "{:?}",
        card.fields
    );
    // 허용하기 전: 묻기 그대로, 사이트도 위임되지 않았다.
    assert!(matches!(gate(&store, &run, Item::Notes), Gate::Card(_)));
    assert!(!site_granted(
        &store.lock().unwrap(),
        &run,
        "shop.example.com"
    ));

    let said = desk(&store).decide(&id, Verb::Once).await.unwrap();
    assert!(said.contains("이 작업에만 허용했습니다"), "{said}");
    {
        let s = store.lock().unwrap();
        assert_eq!(s.task_grants("task-br1").unwrap().len(), 3);
        assert!(!crate::asks::task_waits(&s, "task-br1"));
        let text = crate::asks::task_results(&s, "task-br1", Utc::now()).unwrap();
        assert!(text.contains("승인되어 했다"), "{text}");
    }
    // 그 작업의 실행(이어 연 실행·자식 실행 포함): 항목은 하고 알림, 사이트는 위임된 것처럼.
    let again = crate::tasks::new_run_id("task-br1");
    for r in [run.clone(), again.clone(), format!("{again}-code")] {
        assert_eq!(
            gate(&store, &r, Item::Notes),
            Gate::Do(Level::Notify),
            "{r}"
        );
        assert_eq!(
            gate(&store, &r, Item::GoalCreate),
            Gate::Do(Level::Notify),
            "{r}"
        );
        let s = store.lock().unwrap();
        assert!(site_granted(&s, &r, "shop.example.com"), "{r}");
        assert!(site_granted(&s, &r, "m.shop.example.com"), "하위 도메인");
        assert!(!site_granted(&s, &r, "example.com"), "위 도메인은 아니다");
        assert!(!site_granted(&s, &r, "other.example.org"));
    }
    // 허용하지 않은 항목은 그대로 묻기.
    set_bound(&store, Item::Watches, Level::Ask);
    assert!(matches!(gate(&store, &run, Item::Watches), Gate::Card(_)));
    // 다른 작업과 작업이 아닌 실행에는 안 통한다.
    let other = crate::tasks::new_run_id("task-br2");
    assert!(matches!(gate(&store, &other, Item::Notes), Gate::Card(_)));
    assert!(matches!(
        gate(&store, "briefing-br", Item::Notes),
        Gate::Card(_)
    ));
    assert!(!site_granted(
        &store.lock().unwrap(),
        &other,
        "shop.example.com"
    ));
    // 틀의 막음은 넘지 못한다.
    set_bound(&store, Item::GoalCreate, Level::Block);
    assert!(matches!(
        gate(&store, &run, Item::GoalCreate),
        Gate::Deny(_)
    ));
    set_bound(&store, Item::BrowseOther, Level::Block);
    assert!(!site_granted(
        &store.lock().unwrap(),
        &run,
        "shop.example.com"
    ));
    set_bound(&store, Item::BrowseOther, Level::Ask);
    // 작업이 끝나면 쓰이지 않는다.
    assert!(
        store
            .lock()
            .unwrap()
            .move_task("task-br1", TaskStatus::Cancelled, "시험", Utc::now())
            .unwrap()
    );
    assert!(matches!(gate(&store, &run, Item::Notes), Gate::Card(_)));
    assert!(!site_granted(
        &store.lock().unwrap(),
        &run,
        "shop.example.com"
    ));
}

/// 가장 넓은 수준이 묻기인 항목(밖으로 나가는 것, 되돌리기 어려운 것)과 막음·이미 틀 안인 항목은 묶음에서 빠지고, 그것만
/// 남으면 카드가 없다(한 번에 묻기를 쓴 것으로 세지 않는다). 외부 글을 읽은 실행은 사이트만 청한다.
#[test]
fn outward_items_and_tainted_runs_are_cut_from_the_bundle() {
    let store = store();
    task(&store, "task-br3", Initiator::Human);
    set_bound(&store, Item::Notes, Level::Ask);
    set_bound(&store, Item::GoalCreate, Level::Block);
    let (posts, mut posted) = mpsc::unbounded_channel();
    let run = crate::tasks::new_run_id("task-br3");
    let out = ask(
        &store,
        &posts,
        &run,
        &args(&[
            ("item", "mail_send"),
            ("item", "calendar_delete"),
            ("item", "goal_create"),
            ("item", "files"),
            ("item", "speak"),
            ("item", "없는 항목"),
            ("site", "not a host"),
        ]),
    );
    assert!(out.starts_with("청할 것이 없어"), "{out}");
    assert!(
        out.contains("메일 보내기: 가장 넓은 수준이 묻기인 항목"),
        "{out}"
    );
    assert!(out.contains("그건 그때 카드로 묻는다"), "{out}");
    assert!(
        out.contains("캘린더 지우기: 가장 넓은 수준이 묻기"),
        "{out}"
    );
    assert!(out.contains("목표 만들기: 틀에서 막음"), "{out}");
    assert!(out.contains("파일 만들기·보관: 이미 틀 안"), "{out}");
    assert!(
        out.contains("말 걸기 먼저 말하기: 틀이 정하지 않는"),
        "{out}"
    );
    assert!(out.contains("없는 항목: 모르는 틀 항목"), "{out}");
    assert!(posted.try_recv().is_err());

    // 섞여 있으면 그것만 빼고 카드로(빠진 것은 카드에도 보인다).
    let out = ask(
        &store,
        &posts,
        &run,
        &args(&[("item", "mail_send"), ("item", "notes")]),
    );
    assert!(
        out.starts_with("카드 한 장으로 청했다"),
        "빈 카드는 한 번으로 세지 않는다: {out}"
    );
    assert!(out.contains("묶음에서 뺀 것:\n- 메일 보내기"), "{out}");
    let id = posted.try_recv().unwrap();
    let a = store.lock().unwrap().approval(&id).unwrap().unwrap();
    assert_eq!(a.payload["needs"][0]["key"], "notes");
    let card = BoundsRequestKind.card(&a, ConversationId("dm".into()), TZ, CardState::Open);
    assert!(card.body.contains("메일 보내기"), "{}", card.body);

    // 외부 글을 읽은 실행: 항목은 빼고 사이트만.
    task(&store, "task-br4", Initiator::Human);
    let tainted = crate::tasks::new_run_id("task-br4");
    crate::situation::mark_tainted(&tainted);
    let out = ask(
        &store,
        &posts,
        &tainted,
        &args(&[("item", "notes"), ("site", "docs.example.net")]),
    );
    assert!(out.contains("외부 글을 읽은 실행이라 틀 항목은"), "{out}");
    let id = posted.try_recv().unwrap();
    let a = store.lock().unwrap().approval(&id).unwrap().unwrap();
    let needs = a.payload["needs"].as_array().unwrap();
    assert_eq!(needs.len(), 1);
    assert_eq!(needs[0]["kind"], "site");
    assert_eq!(a.payload["tainted"], true);
    let card = BoundsRequestKind.card(&a, ConversationId("dm".into()), TZ, CardState::Open);
    assert!(card.body.contains("밖에서 온 글"), "{}", card.body);
}

/// 작업 하나에 한 번만(답이 오기 전에도, 답한 뒤에도). 거절하면 묶음의 항목마다 거절 기억에 적고, 그 사이트는 위임 밖
/// 사이트 카드로도 다시 묻지 않으며, 다른 작업의 묶음에서도 빠진다.
#[tokio::test]
async fn once_per_task_and_refusals_are_remembered_per_need() {
    let store = store();
    task(&store, "task-br5", Initiator::Human);
    task(&store, "task-br6", Initiator::Human);
    set_bound(&store, Item::Notes, Level::Ask);
    let (posts, mut posted) = mpsc::unbounded_channel();
    let run = crate::tasks::new_run_id("task-br5");
    let a = args(&[("site", "news.example.com"), ("item", "notes")]);
    assert!(ask(&store, &posts, &run, &a).starts_with("카드 한 장으로"));
    let id = posted.try_recv().unwrap();
    let second = ask(&store, &posts, &crate::tasks::new_run_id("task-br5"), &a);
    assert!(second.starts_with("이미 한 번 물었다"), "{second}");
    assert!(posted.try_recv().is_err());

    desk(&store).decide(&id, Verb::Deny).await.unwrap();
    let refusals = store.lock().unwrap().ask_refusals(10).unwrap();
    let mut keys: Vec<(String, String, String)> = refusals
        .iter()
        .map(|r| (r.item.clone(), r.key.clone(), r.tool.clone()))
        .collect();
    keys.sort();
    assert_eq!(
        keys,
        [
            (
                "browse_other".into(),
                "news.example.com".into(),
                TOOL.into()
            ),
            ("notes".into(), "notes".into(), TOOL.into()),
        ]
    );
    assert!(
        refusals
            .iter()
            .all(|r| r.card_id.as_deref() == Some(id.as_str()))
    );
    assert!(
        store
            .lock()
            .unwrap()
            .task_grants("task-br5")
            .unwrap()
            .is_empty()
    );
    let third = ask(&store, &posts, &run, &a);
    assert!(
        third.starts_with("이미 한 번 물었다"),
        "거절한 뒤에도: {third}"
    );
    // 위임 밖 사이트 카드: 거절한 호스트는 다시 묻지 않는다.
    let said = crate::delegation::request_egress(
        &store,
        Some(&posts),
        TZ,
        "news.example.com",
        "https://news.example.com/a",
        "읽어 보려고",
        &crate::tasks::new_run_id("task-br6"),
    );
    assert!(said.contains("거절했다"), "{said}");
    // 다른 작업의 묶음에서도 빠진다.
    let out = ask(&store, &posts, &crate::tasks::new_run_id("task-br6"), &a);
    assert!(out.starts_with("청할 것이 없어"), "{out}");
    assert!(out.contains("거절했다"), "{out}");
}

/// 받지 않는 실행: 사람이 대화 중, 작업이 아닌 실행, 개발 작업, 끝난 작업, 자율 멈춤 중의 스스로 만든 작업. 데스크가
/// 없으면 카드를 만들지 않는다. 스스로 만든 작업은 멈춤이 아니면 받는다(답을 기다리지 않는다고 알린다).
#[test]
fn who_may_ask() {
    let store = store();
    set_bound(&store, Item::Notes, Level::Ask);
    let (posts, mut posted) = mpsc::unbounded_channel();
    let a = args(&[("item", "notes")]);
    let s = || store.lock().unwrap();
    let human = request(&s(), TZ, Some(&posts), Some("chat-1"), true, &a, Utc::now());
    assert!(human.starts_with("사람이 대화 중"), "{human}");
    let briefing = ask(&store, &posts, "briefing-br7", &a);
    assert!(briefing.starts_with("작업 세션의 실행에서만"), "{briefing}");
    task(&store, "task-br8", Initiator::Human);
    s().set_task_dev("task-br8", "lucia").unwrap();
    let dev = ask(&store, &posts, &crate::tasks::new_run_id("task-br8"), &a);
    assert!(dev.starts_with("작업 세션의 실행에서만"), "{dev}");
    task(&store, "task-br9", Initiator::Human);
    s().move_task("task-br9", TaskStatus::Cancelled, "시험", Utc::now())
        .unwrap();
    let done = ask(&store, &posts, &crate::tasks::new_run_id("task-br9"), &a);
    assert!(done.starts_with("이미 끝난 작업"), "{done}");
    task(&store, "task-br10", Initiator::Autonomous);
    let quiet_run = crate::tasks::new_run_id("task-br10");
    let no_desk = request(&s(), TZ, None, Some(&quiet_run), false, &a, Utc::now());
    assert!(no_desk.contains("카드를 올릴 길이 없어"), "{no_desk}");
    crate::bounds::set_paused(&s(), true, "시험", Utc::now()).unwrap();
    let paused = ask(&store, &posts, &quiet_run, &a);
    assert!(paused.contains("자율 멈춤"), "{paused}");
    assert!(posted.try_recv().is_err());
    crate::bounds::set_paused(&s(), false, "시험", Utc::now()).unwrap();
    let quiet = ask(&store, &posts, &quiet_run, &a);
    assert!(
        quiet.contains("조용한 작업은 답을 기다리지 않는다"),
        "{quiet}"
    );
    let id = posted.try_recv().unwrap();
    let approval = s().approval(&id).unwrap().unwrap();
    assert_eq!(approval.payload["run_kind"], "조용한 작업");
    assert_eq!(approval.payload["quiet"], json!(true));
}

/// 항목 글은 id, "영역 동작", 하나만 맞는 동작 글로 받는다.
#[test]
fn items_parse_by_id_or_label() {
    assert_eq!(parse_item("memory_self"), Some(Item::MemorySelf));
    assert_eq!(parse_item("기억  ‘나’ 갈래 쓰기"), Some(Item::MemorySelf));
    assert_eq!(parse_item("붙이기·고치기"), Some(Item::Notes));
    assert_eq!(parse_item("만들기·고치기·닫기"), Some(Item::Upkeep));
    assert_eq!(parse_item("만들기"), Some(Item::GoalCreate));
    assert_eq!(parse_item("아무거나"), None);
    assert_eq!(widest(Item::MailSend), Some(Level::Ask));
    assert_eq!(widest(Item::CalendarDelete), Some(Level::Ask));
    assert_eq!(widest(Item::MemorySelf), Some(Level::Notify));
    assert_eq!(widest(Item::Speak), None);
}

/// 맡긴 작업(결정 0084): 틀의 기본 수준에서는 위임하지 않은 사이트를 청하지 않아도 읽으므로 묶음에서 빠진다(카드도,
/// 한 번에 묻기의 한 번도 쓰지 않는다). 스스로 만든 작업은 예전대로 청한다. 막음이면 열 수 없다고 답한다.
#[tokio::test]
async fn delegated_tasks_read_sites_without_asking() {
    let store = Arc::new(Mutex::new(Store::open_in_memory().unwrap()));
    task(&store, "task-fr1", Initiator::Human);
    task(&store, "task-fr2", Initiator::Autonomous);
    let (posts, mut posted) = mpsc::unbounded_channel();
    let run = crate::tasks::new_run_id("task-fr1");
    let out = ask(&store, &posts, &run, &args(&[("site", "shop.example.com")]));
    assert!(
        out.starts_with("청할 것이 없어 카드를 올리지 않았다"),
        "{out}"
    );
    assert!(out.contains("맡긴 작업이라 묻지 않고 읽는다"), "{out}");
    assert!(posted.try_recv().is_err(), "카드 없음");
    // 틀 항목은 그대로 청한다(사이트만 빠진다).
    set_bound(&store, Item::Notes, Level::Ask);
    let out = ask(
        &store,
        &posts,
        &run,
        &args(&[("site", "shop.example.com"), ("item", "notes")]),
    );
    assert!(out.starts_with("카드 한 장으로 청했다"), "{out}");
    assert!(!out.contains("① shop.example.com"), "{out}");
    assert!(posted.try_recv().is_ok());
    // 스스로 만든 조용한 작업은 예전대로 사이트를 카드로 청한다.
    let quiet = crate::tasks::new_run_id("task-fr2");
    let out = ask(
        &store,
        &posts,
        &quiet,
        &args(&[("site", "shop.example.com")]),
    );
    assert!(out.contains("① shop.example.com 읽기"), "{out}");
    // 막음이면 청하지도 열지도 못한다.
    task(&store, "task-fr3", Initiator::Human);
    set_bound(&store, Item::BrowseTask, Level::Block);
    let run = crate::tasks::new_run_id("task-fr3");
    let out = ask(
        &store,
        &posts,
        &run,
        &args(&[("site", "other.example.com")]),
    );
    assert!(out.contains("막음이라 열 수 없다"), "{out}");
}
