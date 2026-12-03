//! lucia-runner의 `ClaudeCommand::run`을 fake-claude로 돌려 본다. 모델은 부르지 않는다.

use std::path::PathBuf;
use std::time::Duration;

use lucia_runner::{ClaudeCommand, SessionMode};
use uuid::Uuid;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../crates/lucia-runner/tests/fixtures")
        .join(name)
}

fn scratch_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("fake-claude-test-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[tokio::test(flavor = "current_thread")]
async fn run_replays_fixture_and_builds_args() {
    let dir = scratch_dir();
    let args_out = dir.join("args.txt");
    let record = dir.join("record.jsonl");
    let session = Uuid::new_v4();

    let mut cmd = ClaudeCommand::new(
        env!("CARGO_BIN_EXE_fake-claude"),
        &dir,
        SessionMode::Resume(session),
    );
    cmd.model = Some("haiku".into());
    cmd.mcp_config = Some(r#"{"mcpServers":{}}"#.into());
    cmd.restricted = true;
    cmd.permission_prompts = Some("none".into());
    cmd.plugin_dirs = vec!["/opt/lucia/plugin".into()];
    cmd.settings = Some("/opt/lucia/settings.json".into());
    cmd.tools = Some(Vec::new());
    cmd.allowed_tools = vec![
        "mcp__lucia__report_result".into(),
        "mcp__lucia__memory_search".into(),
    ];
    cmd.setting_sources = Some("project".into());
    cmd.timeout = Duration::from_secs(30);
    cmd.env = vec![
        (
            "FAKE_CLAUDE_FIXTURE".into(),
            fixture("host-2.1.325-poc-request2.jsonl")
                .display()
                .to_string(),
        ),
        (
            "FAKE_CLAUDE_ARGS_OUT".into(),
            args_out.display().to_string(),
        ),
    ];

    let out = cmd.run("요청", Some(&record)).await.expect("run");

    assert_eq!(out.exit_code, Some(0));
    assert!(out.parse_errors.is_empty(), "{:?}", out.parse_errors);
    assert!(out.init().is_some_and(|i| i.mcp_connected("lucia")));
    assert_eq!(out.tool_uses(), ["mcp__lucia__report_result"]);
    assert_eq!(out.result().map(|r| r.subtype.as_str()), Some("success"));
    assert!(!out.held_open, "결과 뒤 곧 끝났다");

    // 원본 기록은 픽스처와 같아야 한다.
    let recorded = std::fs::read_to_string(&record).unwrap();
    let original = std::fs::read_to_string(fixture("host-2.1.325-poc-request2.jsonl")).unwrap();
    assert_eq!(recorded.trim_end(), original.trim_end());

    // 실제로 넘어간 인자 조합.
    let args: Vec<String> = std::fs::read_to_string(&args_out)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    let pair = |flag: &str| {
        let i = args
            .iter()
            .position(|a| a == flag)
            .unwrap_or_else(|| panic!("{flag} 없음: {args:?}"));
        args[i + 1].clone()
    };
    assert_eq!(args[0], "-p");
    assert_eq!(pair("--input-format"), "stream-json");
    assert_eq!(pair("--output-format"), "stream-json");
    assert!(args.contains(&"--verbose".to_owned()));
    assert_eq!(pair("--resume"), session.to_string());
    assert!(!args.contains(&"--session-id".to_owned()));
    assert_eq!(pair("--model"), "haiku");
    assert!(args.contains(&"--strict-mcp-config".to_owned()));
    assert_eq!(pair("--mcp-config"), r#"{"mcpServers":{}}"#);
    assert!(args.contains(&"--restricted".to_owned()));
    assert_eq!(pair("--permission-prompts"), "none");
    assert_eq!(pair("--plugin-dir"), "/opt/lucia/plugin");
    assert_eq!(pair("--settings"), "/opt/lucia/settings.json");
    assert_eq!(pair("--tools"), "");
    assert_eq!(
        pair("--allowedTools"),
        "mcp__lucia__report_result,mcp__lucia__memory_search"
    );
    assert_eq!(pair("--setting-sources"), "project");
    assert!(!args.contains(&"--bare".to_owned()));

    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test(flavor = "current_thread")]
async fn child_env_is_cleared() {
    // 자식은 허용 목록(passthrough)과 명시한 변수(env)만 받아야 한다.
    // 이 테스트 프로세스에는 HOME, CARGO_* 같은 다른 변수가 있으므로, 환경을 비우지 않으면 실패한다.
    assert!(
        std::env::vars_os().count() > 1,
        "테스트 전제: 부모 환경에 PATH 말고도 변수가 있어야 한다"
    );

    let dir = scratch_dir();
    let env_out = dir.join("env.txt");
    let mut cmd = ClaudeCommand::new(
        env!("CARGO_BIN_EXE_fake-claude"),
        &dir,
        SessionMode::New(Uuid::new_v4()),
    );
    cmd.env_passthrough = vec!["PATH".into()];
    cmd.env = vec![
        (
            "FAKE_CLAUDE_FIXTURE".into(),
            fixture("host-2.1.325-pong.jsonl").display().to_string(),
        ),
        ("FAKE_CLAUDE_ENV_OUT".into(), env_out.display().to_string()),
    ];
    cmd.timeout = Duration::from_secs(30);

    let out = cmd.run("요청", None).await.expect("run");
    assert_eq!(out.exit_code, Some(0));

    let names: Vec<String> = std::fs::read_to_string(&env_out)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    let mut expected = vec!["FAKE_CLAUDE_ENV_OUT", "FAKE_CLAUDE_FIXTURE"];
    if std::env::var_os("PATH").is_some() {
        expected.push("PATH");
    }
    expected.sort();
    assert_eq!(names, expected);

    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test(flavor = "current_thread")]
async fn sbx_prefix_comes_before_claude_args() {
    // 샌드박스 실행: `sbx exec -i -w <dir> -e K=V <샌드박스> claude -p ...` 순서여야 한다.
    let dir = scratch_dir();
    let args_out = dir.join("args.txt");
    let session = Uuid::new_v4();
    let mut cmd = ClaudeCommand::new(
        env!("CARGO_BIN_EXE_fake-claude"),
        &dir,
        SessionMode::New(session),
    );
    cmd.prefix = lucia_runner::sbx_exec_prefix(
        "lucia-poc",
        Some("/work"),
        &[("CLAUDE_CODE_DISABLE_AUTO_MEMORY".into(), "1".into())],
    );
    cmd.timeout = Duration::from_secs(30);
    cmd.env = vec![
        (
            "FAKE_CLAUDE_FIXTURE".into(),
            fixture("host-2.1.325-pong.jsonl").display().to_string(),
        ),
        (
            "FAKE_CLAUDE_ARGS_OUT".into(),
            args_out.display().to_string(),
        ),
    ];

    let out = cmd.run("요청", None).await.expect("run");
    assert_eq!(out.exit_code, Some(0));

    let args: Vec<String> = std::fs::read_to_string(&args_out)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(
        &args[..9],
        [
            "exec",
            "-i",
            "-w",
            "/work",
            "-e",
            "CLAUDE_CODE_DISABLE_AUTO_MEMORY=1",
            "lucia-poc",
            "claude",
            "-p"
        ]
    );
    let i = args.iter().position(|a| a == "--session-id").unwrap();
    assert_eq!(args[i + 1], session.to_string());

    std::fs::remove_dir_all(&dir).ok();
}

/// 결정 0076: 결과를 낸 뒤에도 닫히지 않는 실행(뒤로 넘긴 쉘 명령을 기다리는 `claude -p`)을 끝까지 기다리지
/// 않는다. 결과는 그대로 받고, 기다리기를 그만둔 것을 알린다.
#[tokio::test(flavor = "current_thread")]
async fn a_run_that_stays_open_after_its_result_is_cut_off() {
    let dir = scratch_dir();
    let mut cmd = ClaudeCommand::new(
        env!("CARGO_BIN_EXE_fake-claude"),
        &dir,
        SessionMode::New(Uuid::new_v4()),
    );
    cmd.timeout = Duration::from_secs(30);
    cmd.after_result = Duration::from_millis(300);
    cmd.env = vec![
        (
            "FAKE_CLAUDE_FIXTURE".into(),
            fixture("host-2.1.325-pong.jsonl").display().to_string(),
        ),
        ("FAKE_CLAUDE_HOLD_SECS".into(), "60".into()),
    ];

    let started = std::time::Instant::now();
    let out = cmd
        .run("요청", None)
        .await
        .expect("결과가 있으면 실패로 끝내지 않는다");
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "결과 뒤 60초를 기다리지 않는다: {:?}",
        started.elapsed()
    );
    assert!(out.held_open);
    assert_eq!(out.result().map(|r| r.subtype.as_str()), Some("success"));
    assert_ne!(out.exit_code, Some(0), "기다리지 않고 끝냈다");

    // 결과 뒤 곧 끝나는 보통 실행은 그대로다.
    cmd.env.retain(|(k, _)| k != "FAKE_CLAUDE_HOLD_SECS");
    cmd.after_result = Duration::from_secs(5);
    let out = cmd.run("요청", None).await.expect("run");
    assert!(!out.held_open);
    assert_eq!(out.exit_code, Some(0));

    std::fs::remove_dir_all(&dir).ok();
}

/// 결과가 오기 전에는 마감이 없다: 결과 없이 머무는 실행은 전체 시간 한도까지 기다린다(긴 쉘 명령, 승인 대기).
#[tokio::test(flavor = "current_thread")]
async fn a_run_without_a_result_waits_for_the_whole_time_limit() {
    let dir = scratch_dir();
    let only_init = dir.join("init-only.jsonl");
    let first = std::fs::read_to_string(fixture("host-2.1.325-pong.jsonl"))
        .unwrap()
        .lines()
        .next()
        .unwrap()
        .to_owned();
    std::fs::write(&only_init, format!("{first}\n")).unwrap();
    let mut cmd = ClaudeCommand::new(
        env!("CARGO_BIN_EXE_fake-claude"),
        &dir,
        SessionMode::New(Uuid::new_v4()),
    );
    cmd.timeout = Duration::from_secs(2);
    cmd.after_result = Duration::from_millis(100);
    cmd.env = vec![
        (
            "FAKE_CLAUDE_FIXTURE".into(),
            only_init.display().to_string(),
        ),
        ("FAKE_CLAUDE_HOLD_SECS".into(), "60".into()),
    ];

    let started = std::time::Instant::now();
    let err = cmd
        .run("요청", None)
        .await
        .expect_err("결과가 없으면 시간 한도");
    assert!(matches!(err, lucia_runner::RunError::Timeout(_)), "{err:?}");
    assert!(started.elapsed() >= Duration::from_secs(2));

    std::fs::remove_dir_all(&dir).ok();
}
