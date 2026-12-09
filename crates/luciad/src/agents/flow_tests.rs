//! 대화방 흐름 시험(결정 0077 단계 3): 가짜 실행기·메모리 채널·메모리 SQLite. 모델·sbx를 부르지 않는다.

use std::sync::{Arc, Mutex};

use chrono::{DateTime, Duration, TimeZone, Utc};
use lucia_channel::memory::{MemoryChannel, MemoryHandle, PLATFORM};
use lucia_core::{Allowlist, Initiator, TaskStatus, UserId};
use lucia_store::{AgentIntro, AgentRow, NewAgentMessage, NewAgentRoom, NewTask, Store};
use tokio::sync::mpsc;

use super::rooms::{self, AgentJob, RoomAccess, RoomStop};
use crate::agent::{AgentRunOutcome, FakeRunner, RunProfile};
use crate::engine::{Access, Engine, EngineConfig, parse_task_wake};
use crate::mcp::ReportStatus;
use crate::scheduler::{Clock, ManualClock};
use crate::tasks::TaskJob;

fn at() -> DateTime<Utc> {
    chrono_tz::Asia::Seoul
        .with_ymd_and_hms(2026, 12, 3, 10, 0, 0)
        .unwrap()
        .with_timezone(&Utc)
}

pub(crate) fn agent_row(id: &str, name: &str, rank: &str) -> AgentRow {
    let now = at();
    AgentRow {
        id: id.into(),
        name: name.into(),
        rank: rank.into(),
        intro: AgentIntro {
            one_line: "웹 조사를 맡는다".into(),
            ..AgentIntro::default()
        },
        harness: "claude-code".into(),
        model: None,
        effort: None,
        auth: "subscription".into(),
        isolation: "shared".into(),
        memory_mib: None,
        tools: Vec::new(),
        max_grade: "read".into(),
        data_boundary: "ask".into(),
        room_budget_usd: None,
        run_timeout_secs: None,
        daily_budget_usd: None,
        avatar: None,
        status: "on".into(),
        status_reason: String::new(),
        harness_version: None,
        sandbox: None,
        created_at: now,
        updated_at: now,
        deleted_at: None,
    }
}

pub(crate) fn env() -> super::AgentEnv {
    super::AgentEnv {
        data_dir: std::env::temp_dir().join(format!("lucia-rooms-{}", uuid::Uuid::new_v4())),
        resident_sandbox: "lucia-test".into(),
        antigravity_sandbox: "lucia-agy".into(),
    }
}

struct World {
    engine: Arc<Engine<FakeRunner, MemoryChannel>>,
    runner: FakeRunner,
    channel: MemoryHandle,
    clock: Arc<ManualClock>,
    store: Arc<Mutex<Store>>,
    access: RoomAccess,
    jobs: mpsc::UnboundedReceiver<AgentJob>,
    _stops: mpsc::UnboundedReceiver<RoomStop>,
    tasks: mpsc::UnboundedReceiver<TaskJob>,
    cards: mpsc::UnboundedReceiver<String>,
    _inbound: mpsc::Receiver<lucia_core::Inbound>,
}

fn world_with(runner: FakeRunner, agents: bool) -> World {
    world_built(runner, agents, None)
}

/// `files_dir`을 주면 그 디렉터리에 파일 저장소를 붙인다(긴 보고를 파일로 남기는 길).
fn world_built(runner: FakeRunner, agents: bool, files_dir: Option<std::path::PathBuf>) -> World {
    let store = Arc::new(Mutex::new(Store::open_in_memory().unwrap()));
    if agents {
        let s = store.lock().unwrap();
        s.insert_agent(&agent_row("scout", "스카우트", "subordinate"))
            .unwrap();
        s.insert_agent(&agent_row("sage", "세이지", "superior"))
            .unwrap();
    }
    let (access, jobs, stops) = RoomAccess::new(store.clone(), env(), chrono_tz::Asia::Seoul);
    let (tx, inbound) = mpsc::channel(8);
    let (adapter, channel) = MemoryChannel::new(2000, tx);
    let clock = Arc::new(ManualClock::new(at()));
    let (task_tx, tasks) = mpsc::unbounded_channel();
    let (card_tx, cards) = mpsc::unbounded_channel();
    let mut engine = Engine::new(
        EngineConfig::for_tests(),
        store.clone(),
        runner.clone(),
        Arc::new(adapter),
        Access::Fixed(Allowlist::new().allow(PLATFORM, "user-1", UserId("me".into()))),
        clock.clone(),
    )
    .with_approvals(card_tx)
    .with_task_jobs(task_tx)
    .with_agent_rooms(Some(access.clone()));
    if let Some(dir) = files_dir {
        engine = engine.with_files(Arc::new(crate::files::FileStore::new(
            dir,
            reqwest::Client::new(),
            store.clone(),
        )));
    }
    World {
        engine: Arc::new(engine),
        runner,
        channel,
        clock,
        store,
        access,
        jobs,
        _stops: stops,
        tasks,
        cards,
        _inbound: inbound,
    }
}

fn world() -> World {
    world_with(FakeRunner::default(), true)
}

/// 방 하나를 연다(`agent_assign`·`agent_ask`가 하는 것과 같게). 맡긴 일이면 작업 레코드도.
fn open(w: &World, agent: &str, kind: &str, root: &str, origin: &str) -> (String, Option<String>) {
    let store = w.store.lock().unwrap();
    let now = w.clock.now();
    let task = (kind == "assign").then(|| {
        let id = crate::tasks::new_task_id();
        store
            .create_task(
                &NewTask {
                    id: &id,
                    title: "가격 조사",
                    brief: "세 쇼핑몰의 최저가를 표로",
                    initiator: if root == "self" {
                        Initiator::Autonomous
                    } else {
                        Initiator::Human
                    },
                    source: "agent",
                    run_id: Some("chat-1"),
                    cause: "",
                    tainted: false,
                },
                now,
            )
            .unwrap();
        store.set_task_agent(&id, agent).unwrap();
        id
    });
    let room = rooms::new_room_id();
    store
        .create_agent_room(
            &NewAgentRoom {
                id: &room,
                agent,
                kind,
                root,
                origin_run: Some("chat-1"),
                origin,
                conversation: None,
                task_id: task.as_deref(),
                title: "가격 조사",
                budget_usd: rooms::ROOM_BUDGET_USD,
                tainted: false,
            },
            now,
        )
        .unwrap();
    store
        .add_agent_message(
            &NewAgentMessage {
                room: &room,
                sender: "lucia",
                recipient: Some(agent),
                kind: if kind == "assign" {
                    "instruction"
                } else {
                    "request"
                },
                body: "세 쇼핑몰(가·나·다)의 최저가를 표로 정리해 줘",
                files: &[],
                run_id: Some("chat-1"),
                external: false,
            },
            now,
        )
        .unwrap();
    (room, task)
}

fn said(summary: &str, status: ReportStatus) -> AgentRunOutcome {
    let mut response = FakeRunner::reply(summary);
    response.reports[0].status = status;
    AgentRunOutcome {
        response,
        fail: None,
        harness_version: None,
        session: None,
    }
}

fn room(w: &World, id: &str) -> lucia_store::AgentRoom {
    w.store.lock().unwrap().agent_room(id).unwrap().unwrap()
}

fn task_status(w: &World, id: &str) -> TaskStatus {
    w.store.lock().unwrap().task(id).unwrap().unwrap().status
}

fn last(w: &World, id: &str) -> lucia_store::AgentMessage {
    w.store
        .lock()
        .unwrap()
        .last_agent_message(id, None)
        .unwrap()
        .unwrap()
}

fn wake_schedule(w: &World, msg: i64) -> Option<lucia_store::Schedule> {
    w.store
        .lock()
        .unwrap()
        .schedule(&format!("agent-wake-{msg}"))
        .unwrap()
}

/// 다른 에이전트가 없으면 예전 그대로다: 맡기기 갈래가 열리지 않고 `<agents>` 블록도 빈 글이다.
#[test]
fn without_other_agents_nothing_changes() {
    let w = world_with(FakeRunner::default(), false);
    assert!(!w.engine.agents_on());
    assert_eq!(rooms::context_block(&w.store.lock().unwrap(), &env()), "");
    // 통로가 있어도 에이전트가 없으면 범위에 Agents가 없다(요청의 agents는 엔진이 정한다).
    let base = |profile: RunProfile, agents: bool| crate::agent::AgentRequest {
        run_id: "chat-1".into(),
        session: crate::agent::SessionStart::New(uuid::Uuid::new_v4()),
        model: String::new(),
        prompt: String::new(),
        blocks: Vec::new(),
        events: None,
        profile,
        target: None,
        budget_usd: None,
        code_mode: false,
        agents,
    };
    let off = base(RunProfile::Chat, false).grants();
    assert!(!off.has_group(crate::tools::Group::Agents));
    assert_eq!(off, RunProfile::Chat.grants());
    assert!(
        base(RunProfile::Chat, true)
            .grants()
            .has_group(crate::tools::Group::Agents)
    );
    // 다른 에이전트의 실행·보고 청하기에는 열리지 않는다(깊이 1).
    for p in [
        RunProfile::AgentTask,
        RunProfile::AgentAsk,
        RunProfile::ReportOnly,
    ] {
        assert!(
            !base(p, true)
                .grants()
                .has_group(crate::tools::Group::Agents),
            "{p:?}"
        );
    }
    // 다른 에이전트의 범위: 작업 도구·틀 밖 청하기·맡기기가 없다.
    for p in [RunProfile::AgentTask, RunProfile::AgentAsk] {
        let g = p.grants();
        for tool in [
            "task_start",
            "task_message",
            "bounds_request",
            "agent_assign",
            "agent_ask",
        ] {
            assert!(!g.allows(tool), "{p:?} {tool}");
        }
        assert!(
            g.allows("report_result") && g.allows("task_update"),
            "{p:?}"
        );
    }
    assert!(!RunProfile::AgentAsk.grants().allows("memory_update"));

    let w = world();
    assert!(w.engine.agents_on());
    let block = rooms::context_block(&w.store.lock().unwrap(), &env());
    assert!(
        block.contains("스카우트") && block.contains("scout"),
        "{block}"
    );
}

/// 긴 보고(2026-12-09: 8KB에서 잘리던 것): 예전 상한을 넘어도 상한 안이면 그대로 남는다. 상한을 넘으면 전체 글을
/// 파일로 붙이고 본문은 앞부분과 그 파일을 알리는 끝 글이다. 파일 저장소가 없으면 저장소가 끝을 자른다.
#[tokio::test]
async fn a_long_report_stays_whole_or_spills_into_a_file() {
    use lucia_store::{AGENT_MESSAGE_MAX_BYTES, AGENT_MESSAGE_TRUNCATED};
    let dir = std::env::temp_dir().join(format!("lucia-rooms-files-{}", uuid::Uuid::new_v4()));
    let w = world_built(FakeRunner::default(), true, Some(dir.clone()));

    // 한글 5,000자(15KB): 그대로.
    let (id, _) = open(&w, "scout", "assign", "human_chat", "resident");
    let whole = "가".repeat(5000);
    w.runner.then_agent(said(&whole, ReportStatus::Done));
    w.engine.run_agent_job(&id).await.unwrap();
    let m = last(&w, &id);
    assert_eq!(
        (m.kind.as_str(), m.body.as_str()),
        ("report", whole.as_str())
    );
    assert!(m.files.is_empty());

    // 상한을 넘는 글: 전체는 파일에, 본문은 앞부분 + 안내.
    let (id, _) = open(&w, "scout", "assign", "human_chat", "resident");
    let long = format!("{}끝", "나".repeat(AGENT_MESSAGE_MAX_BYTES / 3 + 10));
    let mut out = said(&long, ReportStatus::Done);
    out.response.reports[0].attachments = vec!["f_made".into()];
    w.runner.then_agent(out);
    w.engine.run_agent_job(&id).await.unwrap();
    let m = last(&w, &id);
    assert_eq!(m.files.len(), 2, "에이전트가 붙인 파일 뒤에 전체 글");
    assert_eq!(m.files[0], "f_made");
    let tail = format!("\n…(잘림: 전체 글은 붙인 파일 {}에 있다)", m.files[1]);
    assert!(m.body.len() <= AGENT_MESSAGE_MAX_BYTES && m.body.ends_with(&tail));
    assert!(m.body.starts_with("나나"));
    let files = w.engine.files().unwrap();
    let f = files.get(&m.files[1]).expect("전체 글 파일");
    assert_eq!(f.name, format!("보고-{id}-01.md"));
    assert_eq!(String::from_utf8(files.read(&f).unwrap()).unwrap(), long);
    // Lucia를 깨우는 글에 그 파일이 보인다.
    let r = room(&w, &id);
    let wrapped = rooms::wrap(&w.store.lock().unwrap(), &r, &m);
    assert!(wrapped.contains(&format!("파일: f_made, {}", m.files[1])));
    let _ = std::fs::remove_dir_all(&dir);

    // 파일 저장소가 없으면 예전처럼 끝을 자른다.
    let w = world();
    let (id, _) = open(&w, "scout", "assign", "human_chat", "resident");
    w.runner.then_agent(said(&long, ReportStatus::Done));
    w.engine.run_agent_job(&id).await.unwrap();
    let m = last(&w, &id);
    assert!(m.files.is_empty() && m.body.ends_with(AGENT_MESSAGE_TRUNCATED));
    assert!(m.body.len() <= AGENT_MESSAGE_MAX_BYTES);
}

/// 에이전트에게 가는 새 말은 줄이지 않는다: 4,000자를 넘는 맡긴 글도 끝(끝났다고 볼 기준)까지 간다.
#[tokio::test]
async fn a_long_instruction_reaches_the_agent_whole() {
    let w = world();
    let (id, _) = open(&w, "scout", "assign", "human_chat", "resident");
    let extra = format!("{}\n\n끝났다고 볼 기준: 표 하나", "조".repeat(4200));
    w.store
        .lock()
        .unwrap()
        .add_agent_message(
            &NewAgentMessage {
                room: &id,
                sender: "lucia",
                recipient: Some("scout"),
                kind: "message",
                body: &extra,
                files: &[],
                run_id: Some("chat-1"),
                external: false,
            },
            w.clock.now(),
        )
        .unwrap();
    w.runner.then_agent(said("했다", ReportStatus::Done));
    w.engine.run_agent_job(&id).await.unwrap();
    let reqs = w.runner.agent_requests.lock().unwrap().clone();
    assert!(reqs[0].0.prompt.contains("끝났다고 볼 기준: 표 하나"));
}

/// 맡긴 일: 차례 한 번 → 보고 → 상주로 깨움 → Lucia가 사용자에게 전함 → 작업 "보고함" + 완료 확인 카드, 방 닫힘.
#[tokio::test]
async fn an_assigned_job_reports_wakes_lucia_and_closes_with_a_done_card() {
    let mut w = world();
    let (id, task) = open(&w, "scout", "assign", "human_chat", "resident");
    let task = task.unwrap();
    w.runner
        .then_agent(said("가가 12,000원으로 가장 싸다", ReportStatus::Done));
    w.engine.run_agent_job(&id).await.unwrap();

    let reqs = w.runner.agent_requests.lock().unwrap().clone();
    assert_eq!(reqs.len(), 1);
    let (req, agent) = &reqs[0];
    assert_eq!(agent, "scout");
    assert_eq!(req.run_id, format!("agent-{id}-01"));
    assert_eq!(req.profile, RunProfile::AgentTask);
    assert!(!req.agents, "다른 에이전트는 다시 맡기지 못한다");
    assert!(req.prompt.contains("최저가를 표로"), "{}", req.prompt);

    let r = room(&w, &id);
    assert_eq!((r.status.as_str(), r.turns), ("waiting_lucia", 1));
    assert!(r.cost_usd > 0.0, "차례의 비용이 방에 쌓인다");
    let m = last(&w, &id);
    assert_eq!(
        (m.kind.as_str(), m.sender.as_str(), m.external),
        ("report", "scout", true)
    );
    let wake = wake_schedule(&w, m.id).expect("상주 줄로 깨운다");
    assert_eq!(wake.action, rooms::WAKE_ACTION);
    assert_eq!(wake.payload["room"], id.as_str());

    w.runner
        .then(FakeRunner::reply("스카우트가 찾았어요: 가가 제일 싸요"));
    w.engine.run_agent_wake(&id, m.id).await.unwrap();
    let prompt = w.runner.last_prompt();
    assert!(
        prompt.contains("<agent_message from=\"스카우트(scout)\""),
        "{prompt}"
    );
    assert!(prompt.contains("rank="), "{prompt}");
    let last_req = w.runner.requests.lock().unwrap().last().cloned().unwrap();
    assert_eq!(
        last_req.profile,
        RunProfile::Followup,
        "사람이 뿌리면 대화의 후속 범위"
    );
    assert!(
        crate::situation::is_tainted(&last_req.run_id),
        "에이전트의 말로 깬 실행은 외부 글에 닿았다"
    );
    let sent = w.channel.take_sent();
    assert!(
        sent.iter().any(|(_, t)| t.contains("가가 제일 싸요")),
        "{sent:?}"
    );

    assert_eq!(room(&w, &id).status, "done");
    assert_eq!(
        task_status(&w, &task),
        TaskStatus::Reported,
        "사람이 확인한다"
    );
    assert!(w.cards.try_recv().is_ok(), "완료 확인 카드");
}

/// 질문 왕복: 질문은 방을 열어 둔다 → Lucia가 답하면 같은 세션으로 다시 돈다.
#[tokio::test]
async fn a_question_waits_for_lucia_and_the_answer_runs_the_next_turn() {
    let w = world();
    let (id, task) = open(&w, "scout", "assign", "human_chat", "resident");
    let task = task.unwrap();
    w.runner.then_agent(said(
        "어느 지역 배송 기준으로 볼까요?",
        ReportStatus::NeedsInput,
    ));
    w.engine.run_agent_job(&id).await.unwrap();
    let q = last(&w, &id);
    assert_eq!(q.kind, "question");
    assert_eq!(task_status(&w, &task), TaskStatus::WaitingInput);
    // 깬 실행이 답하지 않고 끝나도 질문 방은 닫지 않는다.
    w.engine.settle_agent_room(&id, q.id, None);
    assert_eq!(room(&w, &id).status, "waiting_lucia");

    // Lucia가 답한다(agent_message가 하는 것).
    {
        let store = w.store.lock().unwrap();
        store
            .add_agent_message(
                &NewAgentMessage {
                    room: &id,
                    sender: "lucia",
                    recipient: Some("scout"),
                    kind: "message",
                    body: "서울 기준으로",
                    files: &[],
                    run_id: None,
                    external: false,
                },
                w.clock.now(),
            )
            .unwrap();
        store
            .set_agent_room_status(&id, "queued", "", w.clock.now())
            .unwrap();
    }
    w.runner
        .then_agent(said("서울 기준 가가 가장 싸다", ReportStatus::Done));
    w.engine.run_agent_job(&id).await.unwrap();
    let reqs = w.runner.agent_requests.lock().unwrap().clone();
    assert_eq!(reqs.len(), 2);
    assert_eq!(reqs[1].0.run_id, format!("agent-{id}-02"));
    assert!(
        matches!(reqs[1].0.session, crate::agent::SessionStart::Resume(_)),
        "같은 세션을 잇는다"
    );
    assert!(
        reqs[1].0.prompt.contains("서울 기준으로"),
        "{}",
        reqs[1].0.prompt
    );
    assert!(
        !reqs[1].0.prompt.contains("최저가를 표로"),
        "지난 말은 세션에 있다"
    );
    assert_eq!(last(&w, &id).kind, "report");
    assert_eq!(room(&w, &id).status, "waiting_lucia");
}

/// 하네스가 새 대화의 id를 스스로 정하면(Antigravity CLI) 방의 세션을 그 id로 바꾼다: 보고 재촉과 다음 차례가
/// 데몬이 처음 정한 id가 아니라 그 id를 잇는다.
#[tokio::test]
async fn a_session_the_harness_chose_becomes_the_room_session() {
    let w = world();
    let (id, _) = open(&w, "scout", "assign", "human_chat", "resident");
    let theirs = uuid::Uuid::new_v4();
    // 첫 차례는 보고 없이 끝난다(재촉이 붙는다). 하네스는 자기가 정한 대화 id를 돌려준다.
    // 비용은 세션 누적값이다(Antigravity의 어림도 대화 누적 사용량으로 한다): 0.01 → 0.03 → 0.05.
    let mut silent = said("", ReportStatus::Done);
    silent.response.reports.clear();
    silent.session = Some(theirs.to_string());
    silent.response.usage.cost_usd = 0.01;
    w.runner.then_agent(silent);
    let mut asked = said("어느 지역 배송 기준으로 볼까요?", ReportStatus::NeedsInput);
    asked.session = Some(theirs.to_string());
    asked.response.usage.cost_usd = 0.03;
    w.runner.then_agent(asked);
    w.engine.run_agent_job(&id).await.unwrap();
    let reqs = w.runner.agent_requests.lock().unwrap().clone();
    assert_eq!(reqs.len(), 2);
    let ours = reqs[0].0.session;
    assert!(matches!(ours, crate::agent::SessionStart::New(_)));
    assert_ne!(ours.id(), theirs);
    assert_eq!(reqs[1].0.run_id, format!("agent-{id}-01-report"));
    assert_eq!(
        reqs[1].0.session,
        crate::agent::SessionStart::Resume(theirs),
        "재촉은 하네스의 대화를 잇는다"
    );
    let theirs_text = theirs.to_string();
    assert_eq!(
        room(&w, &id).session_id.as_deref(),
        Some(theirs_text.as_str())
    );
    assert_eq!(last(&w, &id).kind, "question");
    // 첫 차례도 하네스의 대화 밑에 적혀서, 재촉은 그 차이(0.02)만 센다(데몬이 정한 id 밑에 적으면 0.03을 다시 센다).
    let cost = |prefix: &str| w.store.lock().unwrap().cost_with_prefix(prefix).unwrap();
    assert!((cost(&format!("agent-{id}-01")) - 0.03).abs() < 1e-9);

    // Lucia가 답하면 다음 차례도 그 대화를 잇는다. 하네스가 같은 id를 돌려주면 그대로 둔다.
    {
        let store = w.store.lock().unwrap();
        store
            .set_agent_room_status(&id, "queued", "", w.clock.now())
            .unwrap();
    }
    let mut done = said("서울 기준 가가 가장 싸다", ReportStatus::Done);
    done.session = Some(theirs.to_string());
    done.response.usage.cost_usd = 0.05;
    w.runner.then_agent(done);
    w.engine.run_agent_job(&id).await.unwrap();
    let reqs = w.runner.agent_requests.lock().unwrap().clone();
    assert_eq!(reqs.len(), 3);
    assert_eq!(
        reqs[2].0.session,
        crate::agent::SessionStart::Resume(theirs)
    );
    assert_eq!(
        room(&w, &id).session_id.as_deref(),
        Some(theirs_text.as_str())
    );
    assert!((cost(&format!("agent-{id}-02")) - 0.02).abs() < 1e-9);
    assert!(
        (room(&w, &id).cost_usd - 0.05).abs() < 1e-9,
        "방의 비용은 누적값과 같다"
    );
}

/// 상위 에이전트의 답은 조언이다. 스스로 연 방은 사용자에게 보내지 않고 Lucia가 닫는다(작업은 바로 끝).
#[tokio::test]
async fn a_self_root_room_never_reaches_the_user_and_closes_itself() {
    let w = world();
    let (id, task) = open(&w, "scout", "assign", "self", "ponder");
    let task = task.unwrap();
    w.runner.then_agent(said("정리했다", ReportStatus::Done));
    w.engine.run_agent_job(&id).await.unwrap();
    let m = last(&w, &id);
    // 숙고가 꺼져 있으면 상주 줄에서, 사람 없는 범위로.
    assert!(wake_schedule(&w, m.id).is_some());
    w.runner.then(FakeRunner::reply("받았다"));
    w.engine.run_agent_wake(&id, m.id).await.unwrap();
    let last_req = w.runner.requests.lock().unwrap().last().cloned().unwrap();
    assert_eq!(last_req.profile, RunProfile::FollowupLimited);
    assert!(w.channel.take_sent().is_empty(), "사용자에게 보내지 않는다");
    assert_eq!(room(&w, &id).status, "done");
    assert_eq!(task_status(&w, &task), TaskStatus::Done);

    let (ask, _) = open(&w, "sage", "ask", "self", "ponder");
    w.runner
        .then_agent(said("둘째 안이 낫다", ReportStatus::Done));
    w.engine.run_agent_job(&ask).await.unwrap();
    assert_eq!(last(&w, &ask).kind, "advice");
    let reqs = w.runner.agent_requests.lock().unwrap().clone();
    assert_eq!(reqs.last().unwrap().0.profile, RunProfile::AgentAsk);
}

/// 작업에서 연 방은 그 작업 세션을 깨운다(작업 줄 입력). 작업이 끝났으면 상주로.
#[tokio::test]
async fn a_room_opened_by_a_task_wakes_that_task() {
    let mut w = world();
    let parent = crate::tasks::new_task_id();
    {
        let store = w.store.lock().unwrap();
        store
            .create_task(
                &NewTask {
                    id: &parent,
                    title: "여행 계획",
                    brief: "다음 달 여행",
                    initiator: Initiator::Human,
                    source: "chat",
                    run_id: Some("chat-1"),
                    cause: "",
                    tainted: false,
                },
                w.clock.now(),
            )
            .unwrap();
        store
            .move_task(&parent, TaskStatus::Running, "", w.clock.now())
            .unwrap();
    }
    let (id, _) = open(&w, "scout", "ask", "human_task", &format!("task:{parent}"));
    w.runner
        .then_agent(said("항공권은 화요일이 싸다", ReportStatus::Done));
    w.engine.run_agent_job(&id).await.unwrap();
    let job = w.tasks.try_recv().expect("작업 줄로 깨운다");
    assert_eq!(job.id, parent);
    let input = job.input.unwrap();
    let (room_id, msg) = parse_task_wake(&input).unwrap();
    assert_eq!((room_id.as_str(), msg), (id.as_str(), last(&w, &id).id));
    assert!(wake_schedule(&w, msg).is_none());
}

/// 한도: 차례 수에 닿으면 돌리지 않고 실패로 닫고, 오늘의 깨우기 한도를 넘으면 깨우지 않고 소식으로 알린다.
#[tokio::test]
async fn limits_stop_turns_and_wakes() {
    let w = world();
    let (id, task) = open(&w, "scout", "assign", "human_chat", "resident");
    {
        let store = w.store.lock().unwrap();
        for _ in 0..rooms::ROOM_TURNS_MAX {
            store.begin_agent_room_turn(&id, w.clock.now()).unwrap();
        }
        store
            .set_agent_room_status(&id, "queued", "", w.clock.now())
            .unwrap();
    }
    w.engine.run_agent_job(&id).await.unwrap();
    assert!(w.runner.agent_requests.lock().unwrap().is_empty());
    let r = room(&w, &id);
    assert_eq!(r.status, "failed");
    assert!(r.status_note.contains("차례 한도"), "{}", r.status_note);
    assert!(matches!(
        task_status(&w, &task.unwrap()),
        TaskStatus::Failed | TaskStatus::Cancelled
    ));

    // 오늘 깨우기 한도를 채운다.
    let (other, _) = open(&w, "scout", "ask", "human_chat", "resident");
    {
        let store = w.store.lock().unwrap();
        for _ in 0..rooms::DAILY_WAKES_MAX {
            let m = store
                .add_agent_message(
                    &NewAgentMessage {
                        room: &other,
                        sender: "scout",
                        recipient: Some("lucia"),
                        kind: "report",
                        body: "보고",
                        files: &[],
                        run_id: None,
                        external: true,
                    },
                    w.clock.now(),
                )
                .unwrap();
            store.mark_agent_message_woke(m, w.clock.now()).unwrap();
        }
    }
    let (id, _) = open(&w, "scout", "ask", "human_chat", "resident");
    w.runner.then_agent(said("답", ReportStatus::Done));
    w.engine.run_agent_job(&id).await.unwrap();
    let report = w
        .store
        .lock()
        .unwrap()
        .agent_messages(&id, None, 50)
        .unwrap()
        .into_iter()
        .find(|m| m.kind == "report")
        .unwrap();
    assert!(wake_schedule(&w, report.id).is_none(), "깨우지 않는다");
    assert_eq!(last(&w, &id).kind, "notice");
    let notices = w.store.lock().unwrap().pending_notices().unwrap();
    assert!(notices.iter().any(|n| n.kind == "agents"), "{notices:?}");
}

/// 멈추기: 도는 차례를 끝내고 방과 작업을 그만둠으로 둔다. Lucia를 깨우지 않는다.
#[tokio::test]
async fn stopping_a_room_kills_the_running_turn() {
    let w = world_with(
        FakeRunner::with_delay(std::time::Duration::from_secs(10)),
        true,
    );
    let (id, task) = open(&w, "scout", "assign", "human_chat", "resident");
    let engine = w.engine.clone();
    let room_id = id.clone();
    let turn = tokio::spawn(async move { engine.run_agent_job(&room_id).await });
    for _ in 0..200 {
        if !w.runner.agent_requests.lock().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    assert!(w.engine.stop_agent_room(&id, "사용자가 멈춤").await);
    turn.await.unwrap().unwrap();
    assert!(
        w.runner
            .stopped
            .lock()
            .unwrap()
            .contains(&format!("agent-{id}-01"))
    );
    assert_eq!(room(&w, &id).status, "cancelled");
    assert_eq!(task_status(&w, &task.unwrap()), TaskStatus::Cancelled);
    let msgs = w
        .store
        .lock()
        .unwrap()
        .agent_messages(&id, None, 50)
        .unwrap();
    assert!(msgs.iter().all(|m| m.kind != "report"));
    assert!(msgs.iter().all(|m| m.woke_at.is_none()), "깨우지 않는다");
}

/// 다시 떴을 때: 돌던 방은 실패로 닫고 Lucia를 깨우고, 줄에 있던 방은 다시 세운다. 다른 에이전트의 작업은
/// 작업 복구가 건드리지 않는다.
#[tokio::test]
async fn restart_recovery_fails_running_rooms_and_requeues_queued_ones() {
    let w = world();
    let (running, task) = open(&w, "scout", "assign", "human_chat", "resident");
    let (queued, _) = open(&w, "scout", "ask", "human_chat", "resident");
    w.store
        .lock()
        .unwrap()
        .begin_agent_room_turn(&running, w.clock.now())
        .unwrap();
    let again = w.engine.recover_agent_rooms().await;
    assert_eq!(again, vec![queued.clone()]);
    let r = room(&w, &running);
    assert_eq!(r.status, "failed");
    let n = last(&w, &running);
    assert_eq!(n.kind, "notice");
    assert!(
        wake_schedule(&w, n.id).is_some(),
        "끊긴 것을 Lucia에게 알린다"
    );
    assert!(matches!(
        task_status(&w, task.as_deref().unwrap()),
        TaskStatus::Failed | TaskStatus::Cancelled
    ));
    // 닫힌 방의 실패 알림이어도 깨운 실행은 돈다.
    w.runner.then(FakeRunner::reply("스카우트가 끊겼어요"));
    w.engine.run_agent_wake(&running, n.id).await.unwrap();
    assert_eq!(w.runner.calls(), 1);
    assert_eq!(room(&w, &queued).status, "queued");
}

/// 오래 답이 없는 방은 닫힌다(작업도 만료).
#[tokio::test]
async fn stale_rooms_expire() {
    let w = world();
    let (id, task) = open(&w, "scout", "assign", "human_chat", "resident");
    w.runner
        .then_agent(said("어느 쪽?", ReportStatus::NeedsInput));
    w.engine.run_agent_job(&id).await.unwrap();
    w.clock
        .set(at() + Duration::days(rooms::STALE_DAYS) - Duration::hours(1));
    w.engine.expire_stale_agent_rooms();
    assert_eq!(room(&w, &id).status, "waiting_lucia");
    w.clock
        .set(at() + Duration::days(rooms::STALE_DAYS) + Duration::hours(1));
    w.engine.expire_stale_agent_rooms();
    assert_eq!(room(&w, &id).status, "expired");
    assert!(matches!(
        task_status(&w, &task.unwrap()),
        TaskStatus::Expired | TaskStatus::Cancelled
    ));
}

/// 인증 실패: 그 에이전트를 "확인 필요"로 두고 한 번만 알린다. 방은 실패로 닫는다.
#[tokio::test]
async fn auth_failures_mark_the_agent_and_alert_once() {
    let w = world();
    let (id, _) = open(&w, "scout", "assign", "human_chat", "resident");
    let mut failed = AgentRunOutcome::error("401 인증 만료");
    failed.fail = Some(lucia_runner::FailKind::Auth);
    w.runner.then_agent(failed);
    w.engine.run_agent_job(&id).await.unwrap();
    let row = w.store.lock().unwrap().agent("scout").unwrap().unwrap();
    assert_eq!(row.status, "attention");
    assert_eq!(room(&w, &id).status, "failed");
    let alerts = w.channel.take_sent();
    assert_eq!(
        alerts.iter().filter(|(_, t)| t.contains("인증")).count(),
        1,
        "{alerts:?}"
    );

    // 확인 필요인 에이전트는 돌리지 않는다(다시 알리지 않는다).
    let (id2, _) = open(&w, "scout", "ask", "human_chat", "resident");
    w.engine.run_agent_job(&id2).await.unwrap();
    assert_eq!(room(&w, &id2).status, "failed");
    assert_eq!(
        w.runner.agent_requests.lock().unwrap().len(),
        1,
        "실패한 차례는 보고를 다시 청하지 않는다"
    );
    assert!(
        w.channel
            .take_sent()
            .iter()
            .all(|(_, t)| !t.contains("인증"))
    );
}

/// 보고 없이 끝난 차례는 같은 세션에 보고만 한 번 청한다.
#[tokio::test]
async fn a_turn_without_a_report_is_nudged_once() {
    let w = world();
    let (id, _) = open(&w, "scout", "ask", "human_chat", "resident");
    let mut silent = said("", ReportStatus::Done);
    silent.response.reports.clear();
    w.runner.then_agent(silent);
    w.runner.then_agent(said("가가 싸다", ReportStatus::Done));
    w.engine.run_agent_job(&id).await.unwrap();
    let reqs = w.runner.agent_requests.lock().unwrap().clone();
    assert_eq!(reqs.len(), 2);
    assert_eq!(reqs[1].0.profile, RunProfile::ReportOnly);
    assert_eq!(reqs[1].0.run_id, format!("agent-{id}-01-report"));
    let m = last(&w, &id);
    assert_eq!(
        (m.kind.as_str(), m.run_id.as_deref()),
        ("report", Some(reqs[1].0.run_id.as_str()))
    );
}

/// Lucia의 작업 줄로 온 말(task_message)은 다른 에이전트의 작업이면 그 방으로 간다.
#[tokio::test]
async fn task_messages_for_an_agent_task_go_to_its_room() {
    let mut w = world();
    let (id, task) = open(&w, "scout", "assign", "human_chat", "resident");
    w.runner
        .then_agent(said("어느 쪽?", ReportStatus::NeedsInput));
    w.engine.run_agent_job(&id).await.unwrap();
    while w.jobs.try_recv().is_ok() {}
    w.engine
        .run_task(TaskJob {
            id: task.clone().unwrap(),
            input: Some("서울 기준".into()),
        })
        .await
        .unwrap();
    assert_eq!(w.runner.calls(), 0, "작업 세션을 열지 않는다");
    let m = last(&w, &id);
    assert_eq!((m.sender.as_str(), m.kind.as_str()), ("lucia", "message"));
    assert_eq!(room(&w, &id).status, "queued");
    assert_eq!(w.jobs.try_recv().unwrap().room, id);
    // 작업을 멈추면 방도 멈춘다.
    w.engine.stop_task(task.as_deref().unwrap(), "그만").await;
    assert_eq!(room(&w, &id).status, "cancelled");
    let _ = &w.access;
}
