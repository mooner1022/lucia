//! 애드온 서비스 시험: 실제 python3 프로세스(시험용 echo 애드온)로 설치 → 확인 → 켜기 → 부르기 → 카드 → 실행을 본다.
//! 시험 바이너리에는 런처 하위 명령이 없어 python3을 바로 띄운다([`UNSANDBOXED`]). 격리는 `poc/addons`의 확인과
//! `luciad addon check`(실제 런처)가 본다.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lucia_store::Store;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::policy::Grade;
use super::*;
use crate::tools::{Grade as ToolGrade, Group, Policy};

/// 시험에서 런처 없이 띄운다.
pub static UNSANDBOXED: AtomicBool = AtomicBool::new(false);

pub fn direct_args(spec: &sandbox::RunnerSpec) -> Vec<std::ffi::OsString> {
    vec![
        "-I".into(),
        "-u".into(),
        "-X".into(),
        "utf8".into(),
        "-c".into(),
        sandbox::BOOTSTRAP.into(),
        spec.package.clone().into(),
        spec.sdk.clone().into(),
        spec.entry.clone().into(),
    ]
}

/// 메모리 비밀 보관. 이름은 실제 자격 증명 저장소(systemd-creds)와 같은 규칙으로 검사한다.
#[derive(Default)]
struct MemSecrets(Mutex<std::collections::HashMap<String, String>>);

fn checked(name: &str) -> Result<(), String> {
    if crate::credentials::valid_name(name) {
        Ok(())
    } else {
        Err(format!("자격 증명 이름이 잘못됐다: {name:?}"))
    }
}

impl SecretStore for MemSecrets {
    fn read<'a>(
        &'a self,
        name: &'a str,
    ) -> crate::browser::BoxFut<'a, Result<Option<String>, String>> {
        let v = checked(name).map(|()| self.0.lock().unwrap().get(name).cloned());
        Box::pin(async move { v })
    }
    fn write<'a>(
        &'a self,
        name: &'a str,
        value: &'a str,
    ) -> crate::browser::BoxFut<'a, Result<(), String>> {
        let r = checked(name).map(|()| {
            self.0
                .lock()
                .unwrap()
                .insert(name.to_owned(), value.to_owned());
        });
        Box::pin(async move { r })
    }
    fn remove<'a>(&'a self, name: &'a str) -> crate::browser::BoxFut<'a, Result<(), String>> {
        self.0.lock().unwrap().remove(name);
        Box::pin(async { Ok(()) })
    }
    fn exists(&self, name: &str) -> bool {
        self.0.lock().unwrap().contains_key(name)
    }
}

struct Env {
    secrets: Arc<MemSecrets>,
    addons: Arc<Addons>,
    store: Arc<Mutex<Store>>,
    posts: mpsc::UnboundedReceiver<String>,
    root: PathBuf,
}

impl Drop for Env {
    fn drop(&mut self) {
        install::remove_tree(&self.root);
    }
}

fn echo_source() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../addons/echo")
}

async fn env() -> Env {
    env_with(Duration::from_secs(15)).await
}

async fn env_with(model_wait: Duration) -> Env {
    UNSANDBOXED.store(true, std::sync::atomic::Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!("lucia-addons-{}", uuid::Uuid::new_v4().simple()));
    let store = Arc::new(Mutex::new(Store::open_in_memory().unwrap()));
    let secrets = Arc::new(MemSecrets::default());
    let addons = Addons::new(
        store.clone(),
        Some(secrets.clone() as Arc<dyn SecretStore>),
        AddonsCfg {
            enabled: true,
            root: root.clone(),
            tz: chrono_tz::Asia::Seoul,
            approval_wait: Duration::from_secs(5),
            model_wait,
        },
    );
    let egress = Arc::new(crate::browser::egress::Egress::default());
    addons.set_net(
        crate::script::net::ScriptNet::new(crate::browser::proxy::Proxy::system(egress.clone())),
        "127.0.0.1:1".parse().unwrap(),
    );
    addons.set_egress(egress);
    let (tx, posts) = mpsc::unbounded_channel();
    addons.set_posts(tx);
    Env {
        secrets,
        addons,
        store,
        posts,
        root,
    }
}

fn chat() -> CallCtx {
    CallCtx {
        policy: Policy::new(
            &[Group::Addons, Group::AddonReads],
            ToolGrade::ExternalWrite,
            true,
        ),
        run: None,
    }
}

fn task() -> CallCtx {
    CallCtx {
        policy: Policy::new(
            &[Group::Addons, Group::AddonReads],
            ToolGrade::ExternalWrite,
            false,
        ),
        run: None,
    }
}

fn briefing() -> CallCtx {
    CallCtx {
        policy: Policy::new(&[Group::AddonReads], ToolGrade::LocalWrite, false),
        run: None,
    }
}

async fn wait_running(a: &Arc<Addons>, id: &str) {
    for _ in 0..100 {
        if a.run_state(id) == RunState::Running && a.proc_of(id).is_some() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!(
        "애드온이 돌지 않는다: {:?} / {:?}",
        a.run_state(id),
        a.runtime(id).log
    );
}

/// 설치하고 선언대로 확인하고 켠다.
async fn installed(e: &Env) {
    install::install(&e.root, &e.store, &echo_source()).unwrap();
    e.addons.confirm("echo", "0.2.0", true).await.unwrap();
    e.addons.set_enabled("echo", true).await.unwrap();
    wait_running(&e.addons, "echo").await;
}

fn done(c: Result<Called, String>) -> (Reply, bool) {
    match c {
        Ok(Called::Done { reply, private, .. }) => (reply, private),
        other => panic!("끝난 결과가 아니다: {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn install_review_enable_and_read() {
    let e = env().await;
    install::install(&e.root, &e.store, &echo_source()).unwrap();
    let err = e
        .addons
        .call("echo.say", json!({"text": "hi"}), &chat())
        .await
        .unwrap_err();
    assert!(
        err.contains("꺼져"),
        "검토·켜기 전에는 부르지 못한다: {err}"
    );
    assert!(
        e.addons.set_enabled("echo", true).await.is_err(),
        "검토 전에는 켜지 않는다"
    );

    // 선언대로 받지 않고 확인하면 도구는 확인 전이다.
    e.addons.confirm("echo", "0.2.0", false).await.unwrap();
    e.addons.set_enabled("echo", true).await.unwrap();
    wait_running(&e.addons, "echo").await;
    let err = e
        .addons
        .call("echo.say", json!({"text": "hi"}), &chat())
        .await
        .unwrap_err();
    assert!(err.contains("확인하지 않아"), "{err}");

    e.addons
        .set_tool("echo", "echo.say", "read", false, false)
        .unwrap();
    let (reply, private) = done(
        e.addons
            .call("echo.say", json!({"text": "hi"}), &chat())
            .await,
    );
    assert!(reply.ok);
    assert_eq!(reply.text.as_deref(), Some("에코: hi"));
    assert_eq!(reply.data["initiator"], "human");
    assert!(!private);

    // 애드온이 거절한 것은 결과로(실패 표시와 까닭).
    let (bad, _) = done(e.addons.call("echo.say", json!({}), &chat()).await);
    assert!(!bad.ok);
    assert_eq!(bad.error.unwrap().0, "bad_params");

    // 설정을 바꾸면 도는 애드온에 바로 간다.
    let mut form = std::collections::BTreeMap::new();
    form.insert("greeting".to_owned(), "안녕".to_owned());
    form.insert("price".to_owned(), "1500".to_owned());
    e.addons.save_settings("echo", &form).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    let (reply, _) = done(
        e.addons
            .call("echo.say", json!({"text": "x"}), &chat())
            .await,
    );
    assert_eq!(reply.text.as_deref(), Some("안녕: x"));
    form.insert("price".to_owned(), "1.2.3".to_owned());
    assert!(
        e.addons.save_settings("echo", &form).await.is_err(),
        "소수 칸은 소수만"
    );

    // 끄면 부르지 못한다.
    e.addons.set_enabled("echo", false).await.unwrap();
    assert_eq!(e.addons.run_state("echo"), RunState::Stopped);
    assert!(
        e.addons
            .call("echo.say", json!({"text": "x"}), &chat())
            .await
            .is_err()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn columns_gate_reads_and_actions() {
    let e = env().await;
    installed(&e).await;
    // 사람 없는 실행은 "사람 없이도"를 켠 읽기만.
    let err = e
        .addons
        .call("echo.say", json!({"text": "x"}), &briefing())
        .await
        .unwrap_err();
    assert!(err.contains("사람 없이"), "{err}");
    e.addons
        .set_tool("echo", "echo.say", "read", true, false)
        .unwrap();
    done(
        e.addons
            .call("echo.say", json!({"text": "x"}), &briefing())
            .await,
    );
    // 스크립트(대화의 code_run)는 읽기만.
    let script = CallCtx {
        policy: chat().policy.for_script(),
        run: None,
    };
    done(
        e.addons
            .call("echo.say", json!({"text": "x"}), &script)
            .await,
    );
    assert!(
        e.addons
            .call("echo.note", json!({"line": "x"}), &script)
            .await
            .is_err()
    );
    // 돈은 사람이 대화 중일 때만.
    let err = e
        .addons
        .call("echo.buy", json!({"item": "a", "qty": 1}), &task())
        .await
        .unwrap_err();
    assert!(err.contains("대화 중"), "{err}");
    // 돈 등급은 내리지 못하고, 쓰기는 읽기로 내릴 수 있다.
    assert!(
        e.addons
            .set_tool("echo", "echo.buy", "read", false, false)
            .is_err()
    );
    assert!(
        e.addons
            .set_tool("echo", "echo.note", "read", false, false)
            .is_ok()
    );
    // 사람 없이도는 읽기에만 붙는다.
    e.addons
        .set_tool("echo", "echo.note", "write", true, false)
        .unwrap();
    let grades = e.store.lock().unwrap().addon_tool_grades("echo").unwrap();
    assert!(
        !grades
            .iter()
            .find(|g| g.name == "echo.note")
            .unwrap()
            .unattended
    );
    // 목록도 같은 판정을 따른다.
    let names: Vec<String> = e
        .addons
        .usable_tools(&briefing())
        .into_iter()
        .map(|t| t.1.name)
        .collect();
    assert_eq!(names, vec!["echo.say"]);
    let all: Vec<String> = e
        .addons
        .usable_tools(&chat())
        .into_iter()
        .map(|t| t.1.name)
        .collect();
    assert_eq!(all.len(), 4);
}

/// 카드를 올린 뒤 데스크 대신 실행한다(승인을 누른 것처럼).
async fn approve(e: &mut Env) -> (String, Value) {
    let id = tokio::time::timeout(Duration::from_secs(10), e.posts.recv())
        .await
        .expect("카드가 올라온다")
        .unwrap();
    let approval = e.store.lock().unwrap().approval(&id).unwrap().unwrap();
    assert_eq!(approval.kind, KIND);
    (id, approval.payload)
}

#[tokio::test(flavor = "multi_thread")]
async fn write_goes_through_a_card_and_commits_the_shown_payload() {
    let mut e = env().await;
    installed(&e).await;
    let addons = e.addons.clone();
    let call = tokio::spawn(async move {
        addons
            .call("echo.note", json!({"line": "우유 사기"}), &chat())
            .await
    });
    let (id, payload) = approve(&mut e).await;
    assert_eq!(payload["title"], "메모 남기기: 우유 사기");
    assert_eq!(payload["payload"], json!({"line": "우유 사기"}));
    assert!(
        payload["payload_text"]
            .as_str()
            .unwrap()
            .contains("우유 사기")
    );
    assert_eq!(
        payload["resume"],
        Value::Null,
        "실행 id가 없는 호출은 이어 하기 정보가 없다"
    );
    let out = e.addons.commit(&id, &payload).await.unwrap();
    assert_eq!(out, "메모를 남겼다");
    match call.await.unwrap() {
        Ok(Called::Carded(text)) => assert!(
            text.contains("[사용자가 승인해 실행했다]")
                && text.contains("<external_data source=\"애드온 결과\">")
                && text.contains("메모를 남겼다"),
            "{text}"
        ),
        other => panic!("{other:?}"),
    }
    assert!(
        e.addons.delivered_live(&id),
        "기다리던 호출이 받았으니 이어 하기를 걸지 않는다"
    );
    let notes =
        std::fs::read_to_string(install::data_dir(&e.root, "echo").join("notes.txt")).unwrap();
    assert_eq!(notes, "우유 사기\n");

    // 애드온이 "받았는지 모른다"(unknown_result)고 하면 결과 모름이다.
    let mut unknown = payload.clone();
    unknown["payload"] = json!({"line": "결과 모름"});
    let err = e.addons.commit("u", &unknown).await.unwrap_err();
    assert!(err.starts_with("결과 모름"), "{err}");

    // 카드에 보인 것과 다른 판이면 하지 않는다.
    let mut changed = payload.clone();
    changed["version"] = json!("9.9.9");
    let err = e.addons.commit("x", &changed).await.unwrap_err();
    assert!(err.contains("바뀌어"), "{err}");
    // 도구 등급을 끄면 하지 않는다.
    e.addons
        .set_tool("echo", "echo.note", "off", false, false)
        .unwrap();
    let err = e.addons.commit("y", &payload).await.unwrap_err();
    assert!(err.contains("등급"), "{err}");
}

#[tokio::test(flavor = "multi_thread")]
async fn money_card_is_private_and_refused_in_public_rooms() {
    let mut e = env().await;
    installed(&e).await;
    let run = format!("chat-{}", uuid::Uuid::new_v4().simple());
    crate::runctx::register(
        &run,
        crate::runctx::RunCtx {
            chat: Some("discord:guild:1:2".into()),
            public: true,
            ..Default::default()
        },
    );
    let public = CallCtx {
        run: Some(run.clone()),
        ..chat()
    };
    let err = e
        .addons
        .call("echo.buy", json!({"item": "사과", "qty": 3}), &public)
        .await
        .unwrap_err();
    assert!(err.contains("비공개"), "{err}");

    // DM에서는 카드. 준비가 계산한 금액이 카드에 그대로 보인다.
    let run2 = format!("chat-{}", uuid::Uuid::new_v4().simple());
    crate::runctx::register(
        &run2,
        crate::runctx::RunCtx {
            chat: Some("discord:dm:1".into()),
            ..Default::default()
        },
    );
    let ctx = CallCtx {
        run: Some(run2.clone()),
        ..chat()
    };
    let addons = e.addons.clone();
    let call = tokio::spawn(async move {
        addons
            .call("echo.buy", json!({"item": "사과", "qty": 3}), &ctx)
            .await
    });
    let (id, payload) = approve(&mut e).await;
    assert_eq!(payload["effect"], "money");
    assert_eq!(payload["payload"]["total"], "3000");
    assert_eq!(payload["resume"]["origin"], "chat");
    assert_eq!(payload["resume"]["conversation"], "discord:dm:1");
    // 승인하지 않고 닫힌다(거절).
    e.addons.closed(&id, "사용자가 거절했다");
    match call.await.unwrap() {
        Ok(Called::Carded(text)) => assert!(
            text.contains("하지 않았다") && text.contains("사용자가 거절했다"),
            "{text}"
        ),
        other => panic!("{other:?}"),
    }
    assert!(
        !install::data_dir(&e.root, "echo")
            .join("receipts.jsonl")
            .exists()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn late_results_and_unknown_outcome() {
    let e = env_with(Duration::from_secs(2)).await;
    installed(&e).await;
    // 2초 안에 답하지 않으면 부탁 id, 그 뒤 addon_result로 받는다.
    let pending = e
        .addons
        .call("echo.slow", json!({"seconds": 3}), &chat())
        .await
        .unwrap();
    let Called::Pending { id, .. } = pending else {
        panic!("{pending:?}")
    };
    let mut got = None;
    for _ in 0..5 {
        match e.addons.result(&id).await.unwrap() {
            Called::Done { reply, .. } => {
                got = Some(reply);
                break;
            }
            Called::Pending { id: again, .. } => assert_eq!(again, id),
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(got.unwrap().text.as_deref(), Some("늦게 답했다"));
    assert!(e.addons.result(&id).await.is_err(), "받아 간 id는 지운다");

    // 답하기 전에 프로세스가 끝나면 그렇게 알리고, 감독이 다시 띄운다.
    let addons = e.addons.clone();
    let slow = tokio::spawn(async move {
        addons
            .call("echo.slow", json!({"seconds": 1}), &chat())
            .await
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    e.addons.proc_of("echo").unwrap().kill("시험");
    let err = slow.await.unwrap().unwrap_err();
    assert!(err.contains("끝났다"), "{err}");
    wait_running(&e.addons, "echo").await;
    done(
        e.addons
            .call("echo.say", json!({"text": "back"}), &chat())
            .await,
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn proposals_must_fit_the_card() {
    let long = process::Proposal {
        title: "x".into(),
        lines: vec![],
        payload: json!({"blob": "가".repeat(PAYLOAD_MAX)}),
        confirm: false,
    };
    assert!(
        check_proposal(&long)
            .unwrap_err()
            .contains("카드에 다 보이지")
    );
    let empty = process::Proposal {
        title: " ".into(),
        lines: vec![],
        payload: json!({}),
        confirm: false,
    };
    assert!(check_proposal(&empty).is_err());
    let none = process::Proposal {
        title: "t".into(),
        lines: vec![],
        payload: Value::Null,
        confirm: false,
    };
    assert!(check_proposal(&none).is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn reserved_hosts_follow_enabled_addons() {
    let e = env().await;
    // echo는 호스트가 없으니, 선언만 바꾼 사본으로 본다.
    let src = e.root.join("src-reserved");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::copy(echo_source().join("main.py"), src.join("main.py")).unwrap();
    let toml = std::fs::read_to_string(echo_source().join("addon.toml"))
        .unwrap()
        .replace("hosts = []", "hosts = [\"api.example.com\"]");
    std::fs::write(src.join("addon.toml"), toml).unwrap();
    install::install(&e.root, &e.store, &src).unwrap();
    e.addons.confirm("echo", "0.2.0", true).await.unwrap();
    let egress = e.addons.egress.get().unwrap().clone();
    assert!(
        egress.check_name("api.example.com").is_ok(),
        "꺼진 애드온의 호스트는 막지 않는다"
    );
    e.addons.set_enabled("echo", true).await.unwrap();
    let err = egress.check_name("api.example.com").unwrap_err();
    assert!(err.contains("애드온 전용"), "{err}");
    assert!(egress.check_name_for_addon("api.example.com").is_ok());
    e.addons.set_enabled("echo", false).await.unwrap();
    assert!(egress.check_name("api.example.com").is_ok());
    let _ = Grade::Read;
}

/// 선언을 바꾼 echo 사본을 만든다.
fn echo_variant(e: &Env, name: &str, edit: impl Fn(String) -> String) -> PathBuf {
    let src = e.root.join(name);
    std::fs::create_dir_all(&src).unwrap();
    std::fs::copy(echo_source().join("main.py"), src.join("main.py")).unwrap();
    let toml = edit(std::fs::read_to_string(echo_source().join("addon.toml")).unwrap());
    std::fs::write(src.join("addon.toml"), toml).unwrap();
    src
}

#[tokio::test(flavor = "multi_thread")]
async fn required_secret_is_delivered_only_on_stdin_and_restarts_on_change() {
    let e = env().await;
    let src = echo_variant(&e, "src-secret", |t| {
        t.replace(
            "about = \"비밀 전달 시험용",
            "required = true\nabout = \"비밀 전달 시험용",
        )
    });
    install::install(&e.root, &e.store, &src).unwrap();
    e.addons.confirm("echo", "0.2.0", true).await.unwrap();
    e.addons.set_enabled("echo", true).await.unwrap();
    // 필수 비밀이 없으면 띄우지 않는다(멈춤과 까닭).
    for _ in 0..50 {
        if matches!(e.addons.run_state("echo"), RunState::Failed { .. }) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    match e.addons.run_state("echo") {
        RunState::Failed { why } => assert!(why.contains("시험 토큰"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert!(!e.addons.secret_present("echo", "token"));
    e.addons
        .set_secret("echo", "token", "s3cr3t-value")
        .await
        .unwrap();
    assert!(e.secrets.exists("addon-echo-token"));
    wait_running(&e.addons, "echo").await;
    let (reply, _) = done(
        e.addons
            .call("echo.say", json!({"text": "x"}), &chat())
            .await,
    );
    assert_eq!(reply.data["has_token"], true, "비밀이 애드온에 갔다");
    assert!(
        !reply.data.to_string().contains("s3cr3t"),
        "결과에 비밀이 없다"
    );
    // 프로세스 명령줄에는 비밀이 없다(첫 줄 표준 입력으로만).
    let pid = e.addons.runtime("echo").pid.unwrap();
    let cmdline = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap();
    assert!(!String::from_utf8_lossy(&cmdline).contains("s3cr3t"));
    let environ = std::fs::read(format!("/proc/{pid}/environ")).unwrap_or_default();
    assert!(!String::from_utf8_lossy(&environ).contains("s3cr3t"));
}

#[tokio::test(flavor = "multi_thread")]
async fn routine_woken_runs_count_as_unattended_and_money_needs_a_known_dm() {
    let e = env().await;
    installed(&e).await;
    let run = format!("routine-{}", uuid::Uuid::new_v4().simple());
    crate::runctx::register(
        &run,
        crate::runctx::RunCtx {
            routine: Some("r1".into()),
            ..Default::default()
        },
    );
    // 루틴이 깨운 실행은 후속 조치 범위(애드온 갈래 있음)로 돌지만 사람 없는 실행으로 본다.
    let woken = CallCtx {
        run: Some(run.clone()),
        ..task()
    };
    assert_eq!(Addons::column_for(&woken), Some(Column::Unattended));
    let err = e
        .addons
        .call("echo.say", json!({"text": "x"}), &woken)
        .await
        .unwrap_err();
    assert!(err.contains("사람 없이"), "{err}");
    assert!(
        e.addons
            .call("echo.note", json!({"line": "x"}), &woken)
            .await
            .is_err()
    );
    // 그 실행의 스크립트(-code)도 같다.
    let script = CallCtx {
        run: Some(format!("{run}-code")),
        policy: task().policy.for_script(),
    };
    assert_eq!(Addons::column_for(&script), Some(Column::Unattended));
    // 돈은 어느 대화인지 모르면 하지 않는다.
    let err = e
        .addons
        .call("echo.buy", json!({"item": "a", "qty": 1}), &chat())
        .await
        .unwrap_err();
    assert!(err.contains("확인하지 못해"), "{err}");
}

/// 자율로 두고, 데스크가 하듯 바로 실행한다(카드 없이). 돌려준 승인 id.
async fn auto_run(e: &mut Env) -> (String, Value) {
    let (id, payload) = approve(e).await;
    let a = e.store.lock().unwrap().approval(&id).unwrap().unwrap();
    assert!(a.auto, "카드 없이 바로 하는 요청으로 만든다");
    assert_eq!(payload["autonomous"], true);
    e.addons.commit(&id, &payload).await.unwrap();
    (id, payload)
}

#[tokio::test(flavor = "multi_thread")]
async fn autonomous_tools_run_without_a_card_within_the_addon_limits() {
    let mut e = env().await;
    installed(&e).await;
    // 한도를 선언하지 않은 도구(읽기)는 자율로 둘 수 없다.
    assert!(
        e.addons
            .set_tool("echo", "echo.say", "read", false, true)
            .is_err()
    );
    e.addons
        .set_tool("echo", "echo.note", "write", false, true)
        .unwrap();
    e.addons
        .set_tool("echo", "echo.buy", "money", true, true)
        .unwrap();

    // 대화: 카드 없이 바로 하고 결과를 같은 호출로 받는다.
    let addons = e.addons.clone();
    let call = tokio::spawn(async move {
        addons
            .call("echo.note", json!({"line": "자율 메모"}), &chat())
            .await
    });
    auto_run(&mut e).await;
    let (reply, _) = done(call.await.unwrap());
    assert!(
        reply.text.unwrap().starts_with("[자율로 실행했다"),
        "같은 호출이 결과를 받는다"
    );

    // 루틴이 깨운 실행(사람 없음): "사람 없이도"를 켠 돈 도구만.
    let run = format!("routine-{}", uuid::Uuid::new_v4().simple());
    crate::runctx::register(
        &run,
        crate::runctx::RunCtx {
            routine: Some("r1".into()),
            ..Default::default()
        },
    );
    let woken = CallCtx {
        run: Some(run.clone()),
        ..task()
    };
    let err = e
        .addons
        .call("echo.note", json!({"line": "x"}), &woken)
        .await
        .unwrap_err();
    assert!(err.contains("사람 없이"), "{err}");
    let addons = e.addons.clone();
    let w = woken.clone();
    let call = tokio::spawn(async move {
        addons
            .call("echo.buy", json!({"item": "사과", "qty": 2}), &w)
            .await
    });
    let (_, payload) = auto_run(&mut e).await;
    assert_eq!(payload["payload"]["total"], "2000");
    done(call.await.unwrap());
    let receipts =
        std::fs::read_to_string(install::data_dir(&e.root, "echo").join("receipts.jsonl")).unwrap();
    assert!(
        receipts.contains("\"autonomous\": true"),
        "애드온에 자율이 알려진다: {receipts}"
    );

    // 한도 밖(6개)은 애드온이 카드를 청한다: 사람 없는 실행이면 하지 않는다.
    let err = e
        .addons
        .call("echo.buy", json!({"item": "사과", "qty": 6}), &woken)
        .await
        .unwrap_err();
    assert!(err.contains("승인을 거쳐야"), "{err}");

    // 스크립트는 자율 동작을 하지 않는다(읽기만).
    let script = CallCtx {
        run: Some(format!("{run}-code")),
        policy: task().policy.for_script(),
    };
    assert!(
        e.addons
            .call("echo.buy", json!({"item": "a", "qty": 1}), &script)
            .await
            .is_err()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn autonomy_falls_back_to_cards_and_never_double_runs() {
    let mut e = env().await;
    installed(&e).await;
    e.addons
        .set_tool("echo", "echo.buy", "money", false, true)
        .unwrap();
    let dm = format!("chat-{}", uuid::Uuid::new_v4().simple());
    crate::runctx::register(
        &dm,
        crate::runctx::RunCtx {
            chat: Some("discord:dm:1".into()),
            ..Default::default()
        },
    );
    let ctx = CallCtx {
        run: Some(dm.clone()),
        ..chat()
    };
    // 한도 밖(6개): 대화면 카드로 돌아간다(자율로 두었어도).
    let addons = e.addons.clone();
    let c = ctx.clone();
    let call = tokio::spawn(async move {
        addons
            .call("echo.buy", json!({"item": "배", "qty": 6}), &c)
            .await
    });
    let (id, payload) = approve(&mut e).await;
    assert_eq!(payload["autonomous"], false);
    assert!(!e.store.lock().unwrap().approval(&id).unwrap().unwrap().auto);
    // 같은 내용을 다시 청하면(재시도) 새 요청을 만들지 않는다.
    let again = e
        .addons
        .call("echo.buy", json!({"item": "배", "qty": 6}), &ctx)
        .await
        .unwrap_err();
    assert!(again.contains("같은 내용"), "{again}");
    e.addons.closed(&id, "거절");
    let _ = call.await;

    // 엄격 모드면 자율이 꺼져 카드로 간다.
    crate::security::set_mode(
        &e.store.lock().unwrap(),
        crate::security::Mode::Strict,
        "시험",
        chrono::Utc::now(),
    )
    .unwrap();
    let addons = e.addons.clone();
    let c = ctx.clone();
    let call = tokio::spawn(async move {
        addons
            .call("echo.buy", json!({"item": "감", "qty": 1}), &c)
            .await
    });
    let (id, payload) = approve(&mut e).await;
    assert_eq!(payload["autonomous"], false, "엄격 모드는 카드");
    e.addons.closed(&id, "거절");
    let _ = call.await;
    crate::security::set_mode(
        &e.store.lock().unwrap(),
        crate::security::Mode::Standard,
        "시험",
        chrono::Utc::now(),
    )
    .unwrap();

    // 자율로 만든 요청인데 실행 전에 자율이 꺼지면 하지 않는다.
    let addons = e.addons.clone();
    let c = ctx.clone();
    let call = tokio::spawn(async move {
        addons
            .call("echo.buy", json!({"item": "귤", "qty": 1}), &c)
            .await
    });
    let (id, payload) = approve(&mut e).await;
    assert_eq!(payload["autonomous"], true);
    e.addons
        .set_tool("echo", "echo.buy", "money", false, false)
        .unwrap();
    let err = e.addons.commit(&id, &payload).await.unwrap_err();
    assert!(err.contains("자율 실행이 꺼져"), "{err}");
    let _ = call.await;
}

/// 레포의 애드온이 선언한 비밀은 모두 실제 자격 증명 이름이 된다(토스의 `client_id`처럼 밑줄이 든 칸 이름:
/// 2026-11-27 운영에서 비밀 저장이 "자격 증명 이름이 잘못됐다"로 실패했다).
#[test]
fn declared_secrets_become_valid_credential_names() {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../addons");
    let mut seen = 0;
    for dir in ["echo", "tossinvest"] {
        let text = std::fs::read_to_string(base.join(dir).join("addon.toml")).unwrap();
        let m = manifest::parse(&text).unwrap();
        for s in &m.secrets {
            let key = secret_name(&m.id, &s.name);
            assert!(crate::credentials::valid_name(&key), "{key}");
            seen += 1;
        }
    }
    assert!(seen >= 3, "토스 둘, 에코 하나");
    // 선언 규칙(소문자로 시작, 소문자·숫자·밑줄)이 허용하는 끝값.
    let id = format!("a{}", "_9".repeat(11)) + "_"; // 24자
    let name = format!("z{}", "_".repeat(31)); // 32자
    assert_eq!((id.len(), name.len()), (24, 32));
    assert!(crate::credentials::valid_name(&secret_name(&id, &name)));
}
