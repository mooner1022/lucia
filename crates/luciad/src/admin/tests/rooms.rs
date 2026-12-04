//! 관리 화면 "대화"(결정 0077 단계 3): 방 목록(열린 방 먼저·거르기·쪽), 세부(말·앞의 말), 없는 방, 멈추기,
//! 에이전트 세부의 최근 방, 할 일 화면의 방 길.

use super::*;
use crate::admin::rooms::RoomStops;
use crate::agents::{AgentStatus, Isolation, Rank};
use lucia_store::{NewAgentMessage, NewAgentRoom};

/// 멈추기를 적어 두고 저장소의 방을 닫는 가짜(엔진 대신).
struct FakeStops {
    store: Arc<Mutex<Store>>,
    calls: Mutex<Vec<(String, String)>>,
}

impl RoomStops for FakeStops {
    fn stop_room_boxed<'a>(
        &'a self,
        room: &'a str,
        note: &'a str,
    ) -> crate::browser::BoxFut<'a, bool> {
        Box::pin(async move {
            self.calls
                .lock()
                .unwrap()
                .push((room.to_owned(), note.to_owned()));
            self.store
                .lock()
                .unwrap()
                .set_agent_room_status(room, "cancelled", note, chrono::Utc::now())
                .unwrap()
        })
    }
}

fn seed_agent(f: &Fixture, id: &str, name: &str, rank: Rank) {
    let row = crate::admin::agents::samples::row(
        id,
        name.into(),
        rank,
        Isolation::Shared,
        AgentStatus::On,
        chrono::Utc::now(),
    );
    f.state.store().insert_agent(&row).unwrap();
}

fn seed_room(f: &Fixture, id: &str, agent: &str, kind: &str, task: Option<&str>, minutes_ago: i64) {
    let at = chrono::Utc::now() - chrono::Duration::minutes(minutes_ago);
    f.state
        .store()
        .create_agent_room(
            &NewAgentRoom {
                id,
                agent,
                kind,
                root: "human_chat",
                origin_run: Some("chat-1"),
                origin: "resident",
                conversation: Some("dm"),
                task_id: task,
                title: &format!("{id} 제목"),
                budget_usd: 3.0,
                tainted: false,
            },
            at,
        )
        .unwrap();
}

fn say(f: &Fixture, room: &str, sender: &str, kind: &str, body: &str, files: &[String]) -> i64 {
    f.state
        .store()
        .add_agent_message(
            &NewAgentMessage {
                room,
                sender,
                recipient: None,
                kind,
                body,
                files,
                run_id: None,
                external: sender != "lucia" && sender != "daemon",
            },
            chrono::Utc::now(),
        )
        .unwrap()
}

#[tokio::test]
async fn rooms_list_puts_open_rooms_first_and_filters_by_agent_and_state() {
    let f = fixture().await;
    f.log_in();
    seed_agent(&f, "coder", "코더", Rank::Subordinate);
    seed_agent(&f, "sage", "현자", Rank::Superior);
    seed_room(&f, "r00000001", "coder", "assign", None, 30);
    seed_room(&f, "r00000002", "sage", "ask", None, 20);
    seed_room(&f, "r00000003", "coder", "ask", None, 10);
    f.state
        .store()
        .set_agent_room_status("r00000003", "done", "끝", chrono::Utc::now())
        .unwrap();
    say(&f, "r00000001", "lucia", "instruction", "조사해 줘", &[]);
    say(&f, "r00000001", "coder", "progress", "반쯤", &[]);

    let v = page_json(&f, "/rooms").await;
    assert_eq!(v["page"], "rooms");
    assert_eq!(v["title"], "대화");
    let x = &v["extra"];
    assert_eq!(x["view"], "list");
    let ids: Vec<&str> = x["rooms"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        ids,
        ["r00000001", "r00000002", "r00000003"],
        "열린 방이 먼저, 최근에 바뀐 순"
    );
    let first = &x["rooms"][0];
    assert_eq!(first["href"], "/rooms/r00000001");
    assert_eq!(first["agent"]["name"], "코더");
    assert_eq!(first["agent"]["rank_label"], "하위");
    assert_eq!(first["agent"]["href"], "/agents/coder");
    assert_eq!(first["kind_label"], "맡김");
    assert_eq!(first["root_label"], "사람이 대화 중");
    assert_eq!(first["status_label"], "차례 기다림");
    assert_eq!(first["status_tone"], "muted");
    assert_eq!(first["open"], true);
    assert_eq!(first["turns_max"], crate::agents::rooms::ROOM_TURNS_MAX);
    assert_eq!(first["last"]["sender_name"], "코더");
    assert_eq!(first["last"]["kind_label"], "진행");
    assert_eq!(first["last"]["text"], "반쯤");
    assert_eq!(x["rooms"][1]["kind_label"], "물음");
    assert_eq!(x["rooms"][1]["agent"]["rank_label"], "상위");
    assert_eq!(x["rooms"][1]["last"], Value::Null);
    assert_eq!(x["rooms"][2]["status_label"], "끝");
    assert_eq!(x["rooms"][2]["status_tone"], "ok");
    assert_eq!(x["rooms"][2]["open"], false);
    assert_eq!(x["pager"]["total"], 3);
    assert_eq!(x["pager"]["prev_href"], Value::Null);
    assert_eq!(x["pager"]["next_href"], Value::Null);
    assert_eq!(x["filter"]["any"], false);
    let agents: Vec<&str> = x["filter"]["agents"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["href"].as_str().unwrap())
        .collect();
    assert_eq!(
        agents,
        ["/rooms", "/rooms?agent=coder", "/rooms?agent=sage"]
    );

    let v = page_json(&f, "/rooms?agent=coder&state=open").await;
    let x = &v["extra"];
    assert_eq!(x["rooms"].as_array().unwrap().len(), 1);
    assert_eq!(x["rooms"][0]["id"], "r00000001");
    assert_eq!(x["filter"]["agent"], "coder");
    assert_eq!(x["filter"]["agent_name"], "코더");
    assert_eq!(x["filter"]["state"], "open");
    assert_eq!(x["filter"]["any"], true);
    // 상태 거르기는 에이전트 거르기를 지킨다.
    let states: Vec<&str> = x["filter"]["states"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["href"].as_str().unwrap())
        .collect();
    assert_eq!(
        states,
        [
            "/rooms?agent=coder",
            "/rooms?agent=coder&state=open",
            "/rooms?agent=coder&state=closed"
        ]
    );
    let v = page_json(&f, "/rooms?state=closed").await;
    assert_eq!(v["extra"]["rooms"][0]["id"], "r00000003");
    // 이상한 쪽 번호는 첫 쪽으로 읽는다.
    let v = page_json(&f, "/rooms?page=abc").await;
    assert_eq!(v["extra"]["pager"]["page"], 1);
    // 로그인이 없으면 열리지 않는다.
    let r = f.send(get("/rooms", false)).await;
    assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn rooms_list_pages_by_twenty() {
    let f = fixture().await;
    f.log_in();
    seed_agent(&f, "coder", "코더", Rank::Subordinate);
    for i in 0..25 {
        seed_room(&f, &format!("r{i:08}"), "coder", "ask", None, 100 - i);
    }
    let v = page_json(&f, "/rooms").await;
    let x = &v["extra"];
    assert_eq!(x["rooms"].as_array().unwrap().len(), 20);
    assert_eq!(x["pager"]["pages"], 2);
    assert_eq!(x["pager"]["next_href"], "/rooms?page=2");
    assert_eq!(x["pager"]["range_label"], "25개 중 1~20");
    let v = page_json(&f, "/rooms?page=2").await;
    let x = &v["extra"];
    assert_eq!(x["rooms"].as_array().unwrap().len(), 5);
    assert_eq!(x["pager"]["prev_href"], "/rooms");
    assert_eq!(x["pager"]["next_href"], Value::Null);
    assert_eq!(x["pager"]["range_label"], "25개 중 21~25");
}

#[tokio::test]
async fn room_detail_shows_messages_oldest_first_with_earlier_pages_and_missing_is_404() {
    let f = fixture().await;
    f.log_in();
    seed_agent(&f, "coder", "코더", Rank::Subordinate);
    f.state
        .store()
        .create_task(
            &lucia_store::NewTask {
                id: "t-1",
                title: "링크 고치기",
                brief: "README",
                initiator: lucia_core::Initiator::Human,
                source: "discord",
                run_id: None,
                cause: "",
                tainted: false,
            },
            chrono::Utc::now(),
        )
        .unwrap();
    f.state.store().set_task_agent("t-1", "coder").unwrap();
    seed_room(&f, "r00000001", "coder", "assign", Some("t-1"), 30);
    let first = say(
        &f,
        "r00000001",
        "lucia",
        "instruction",
        "고쳐 줘 <b>지금</b>",
        &[],
    );
    for i in 0..(crate::admin::rooms::MESSAGES_PAGE + 2) {
        say(
            &f,
            "r00000001",
            "coder",
            "progress",
            &format!("진행 {i}"),
            &[],
        );
    }
    let last = say(
        &f,
        "r00000001",
        "coder",
        "report",
        "끝났다",
        &["f-missing".to_owned()],
    );
    let v = page_json(&f, "/rooms/r00000001").await;
    let x = &v["extra"];
    assert_eq!(x["view"], "detail");
    assert_eq!(x["room"]["id"], "r00000001");
    assert_eq!(x["room"]["task"]["title"], "링크 고치기");
    assert_eq!(x["room"]["task"]["href"], "/work#tasks");
    let msgs = x["messages"].as_array().unwrap();
    assert_eq!(msgs.len(), crate::admin::rooms::MESSAGES_PAGE);
    assert_eq!(
        msgs.last().unwrap()["id"],
        last,
        "오래된 것부터, 끝이 가장 최근"
    );
    let report = msgs.last().unwrap();
    assert_eq!(report["kind_label"], "보고");
    assert_eq!(report["kind_tone"], "ok");
    assert_eq!(report["sender"]["kind"], "agent");
    assert_eq!(report["sender"]["name"], "코더");
    assert_eq!(report["external"], true);
    assert_eq!(
        report["files"][0]["name"], "f-missing",
        "목록에 없는 파일은 id를 이름으로"
    );
    assert_eq!(report["files"][0]["href"], "/files/f-missing/download");
    assert_eq!(msgs[0]["fold"], true, "진행은 접는다");
    assert_eq!(msgs[0]["kind_label"], "진행");
    let earliest_shown = msgs[0]["id"].as_i64().unwrap();
    assert_eq!(
        x["earlier_href"],
        format!("/rooms/r00000001?before={earliest_shown}")
    );
    assert_eq!(x["latest_href"], Value::Null);
    assert_eq!(x["refresh_secs"], crate::admin::rooms::REFRESH_SECS);
    assert_eq!(x["actions"]["can_stop"], false, "엔진이 붙어 있지 않다");
    assert!(
        x["actions"]["stop_block"]
            .as_str()
            .unwrap()
            .contains("엔진이 붙어 있지 않습니다")
    );
    assert_eq!(x["actions"]["stop_url"], "/rooms/r00000001/stop");
    assert_eq!(x["agent_rooms_href"], "/rooms?agent=coder");

    // 앞의 말: 맨 처음 말(Lucia의 지시)까지 닿고, 더 앞은 없다.
    let v = page_json(&f, &format!("/rooms/r00000001?before={earliest_shown}")).await;
    let x = &v["extra"];
    let msgs = x["messages"].as_array().unwrap();
    assert_eq!(msgs[0]["id"], first);
    assert_eq!(msgs[0]["sender"]["kind"], "lucia");
    assert_eq!(msgs[0]["sender"]["rank_label"], "주");
    assert_eq!(msgs[0]["kind_label"], "지시");
    assert_eq!(msgs[0]["body"], "고쳐 줘 <b>지금</b>", "본문은 글 그대로");
    assert_eq!(msgs[0]["external"], false);
    assert_eq!(x["earlier_href"], Value::Null);
    assert_eq!(x["latest_href"], "/rooms/r00000001");
    assert_eq!(
        x["refresh_secs"],
        Value::Null,
        "앞의 말을 보는 중에는 다시 묻지 않는다"
    );

    let r = f.send(get("/rooms/rnosuchrm", true)).await;
    assert_eq!(r.status(), StatusCode::NOT_FOUND);
    let v = json(r).await;
    assert_eq!(v["page"], "rooms");
    assert_eq!(v["extra"]["view"], "missing");
    assert_eq!(v["extra"]["back"], "/rooms");
    let r = f.send(get_html("/rooms/r00000001", true)).await;
    assert_eq!(r.status(), StatusCode::OK, "주소로 들어오면 틀을 내준다");
}

#[tokio::test]
async fn stopping_a_room_goes_to_the_engine_only_for_open_rooms() {
    let f = fixture().await;
    f.log_in();
    seed_agent(&f, "coder", "코더", Rank::Subordinate);
    seed_room(&f, "r00000001", "coder", "assign", None, 30);
    seed_room(&f, "r00000002", "coder", "ask", None, 20);
    f.state
        .store()
        .set_agent_room_status("r00000002", "done", "끝", chrono::Utc::now())
        .unwrap();
    let stop = |room: &str| {
        post(
            &format!("/rooms/{room}/stop"),
            true,
            &form(&[("csrf", CSRF)]),
        )
    };

    // 엔진이 없으면 멈추지 못한다(방은 그대로).
    let r = f.send(stop("r00000001")).await;
    assert_eq!(location(&r), "/rooms/r00000001");
    let v = page_json(&f, "/rooms/r00000001").await;
    assert_eq!(v["flash"]["tone"], "bad");
    assert!(flash_text(&v).contains("엔진이 붙어 있지 않습니다"));
    assert_eq!(v["extra"]["room"]["status"], "queued");

    let fake = Arc::new(FakeStops {
        store: f.state.store.clone(),
        calls: Mutex::new(Vec::new()),
    });
    f.state.set_room_stops(fake.clone());
    let v = page_json(&f, "/rooms/r00000001").await;
    assert_eq!(v["extra"]["actions"]["can_stop"], true);
    assert_eq!(v["extra"]["actions"]["stop_block"], Value::Null);

    // csrf가 틀리면 거절한다.
    let r = f
        .send(post(
            "/rooms/r00000001/stop",
            true,
            &form(&[("csrf", "bad")]),
        ))
        .await;
    assert_eq!(r.status(), StatusCode::FORBIDDEN);
    assert!(fake.calls.lock().unwrap().is_empty());

    let r = f.send(stop("r00000001")).await;
    assert_eq!(location(&r), "/rooms/r00000001");
    let v = page_json(&f, "/rooms/r00000001").await;
    assert_eq!(v["flash"]["tone"], "ok");
    assert!(
        flash_text(&v).starts_with("방을 멈췄습니다."),
        "{}",
        flash_text(&v)
    );
    assert_eq!(
        fake.calls.lock().unwrap().as_slice(),
        [(
            "r00000001".to_owned(),
            crate::admin::rooms::STOP_NOTE.to_owned()
        )]
    );
    let x = &v["extra"];
    assert_eq!(x["room"]["status"], "cancelled");
    assert_eq!(x["actions"]["can_stop"], false);
    assert_eq!(x["actions"]["stop_block"], Value::Null);
    assert_eq!(x["refresh_secs"], Value::Null);

    // 끝난 방은 엔진에 가지 않는다.
    let r = f.send(stop("r00000002")).await;
    assert_eq!(location(&r), "/rooms/r00000002");
    let v = page_json(&f, "/rooms/r00000002").await;
    assert_eq!(v["flash"]["tone"], "warn");
    assert!(flash_text(&v).contains("이미 끝난 방"));
    assert_eq!(fake.calls.lock().unwrap().len(), 1);

    // 없는 방은 목록으로.
    let r = f.send(stop("rnosuchrm")).await;
    assert_eq!(location(&r), "/rooms");
}

#[tokio::test]
async fn agent_detail_and_work_link_to_rooms() {
    let f = fixture().await;
    f.log_in();
    seed_agent(&f, "coder", "코더", Rank::Subordinate);
    f.state
        .store()
        .create_task(
            &lucia_store::NewTask {
                id: "t-1",
                title: "링크 고치기",
                brief: "README",
                initiator: lucia_core::Initiator::Human,
                source: "discord",
                run_id: None,
                cause: "",
                tainted: false,
            },
            chrono::Utc::now(),
        )
        .unwrap();
    f.state.store().set_task_agent("t-1", "coder").unwrap();
    seed_room(&f, "r00000001", "coder", "assign", Some("t-1"), 30);
    seed_room(&f, "r00000002", "coder", "ask", None, 20);
    f.state
        .store()
        .set_agent_room_status("r00000002", "done", "끝", chrono::Utc::now())
        .unwrap();

    let v = page_json(&f, "/agents/coder").await;
    let rooms = &v["extra"]["rooms"];
    assert_eq!(rooms["all_href"], "/rooms?agent=coder");
    assert_eq!(rooms["open_count"], 1);
    let ids: Vec<&str> = rooms["recent"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["r00000001", "r00000002"]);

    let v = page_json(&f, "/work").await;
    let task = &v["snapshot"]["tasks_open"][0];
    assert_eq!(task["id"], "t-1");
    assert_eq!(task["ui"]["agent_name"], "코더");
    assert_eq!(task["ui"]["room_href"], "/rooms/r00000001");
}
