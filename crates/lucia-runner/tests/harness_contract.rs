//! 어댑터 공통 계약 시험(계획서 4.17): 모든 [`HarnessKind::ALL`]가 같은 시험을 지난다.
//! 채널 어댑터의 계약 시험과 같은 생각이다. 새 하네스를 더하면 [`fixtures`] 표에 기록을 더한다.

use std::path::PathBuf;
use std::time::Duration;

use lucia_runner::harness::{self, Common, FailKind, HarnessKind, Outcome};
use lucia_runner::{McpEndpoint, RunSpec, SbxExec, SessionMode};
use uuid::Uuid;

/// 하네스마다 쓰는 기록과 내장 도구를 모두 끄는 인자.
struct Fixtures {
    /// 성공한 실행의 기록(데몬 MCP의 report_result를 부른 것).
    success: &'static str,
    /// 로그인 실패 기록.
    auth_failed: &'static str,
    /// `builtin_tools`가 비었을 때 인자에 이어서 나와야 하는 것.
    builtin_off: &'static [&'static str],
}

fn fixtures(kind: HarnessKind) -> Fixtures {
    match kind {
        HarnessKind::ClaudeCode => Fixtures {
            success: "host-2.1.325-poc-request1.jsonl",
            // 실제 기록이 레포에 없어 poc/RESULTS.md P1의 실측 메모(로그인 전 `claude -p`: subtype=success,
            // is_error=true, result="Not logged in · Please run /login", terminal_reason=api_error, 모델 <synthetic>)대로
            // 다시 만든 파일이다. 세션 id·uuid는 지어낸 값이다.
            auth_failed: "host-2.1.325-not-logged-in.jsonl",
            builtin_off: &["--tools", ""],
        },
        HarnessKind::Antigravity => Fixtures {
            // agy 1.5.23 실측(2026-12-04, lucia-agy-dev). eager로 적은 report_result를 부른 실행.
            success: "vm-agy-1.5.23-success.jsonl",
            auth_failed: "vm-agy-1.5.23-not-logged-in.jsonl",
            // 허용 목록이 없다(builtin_allowlist false라 이 항목은 보지 않는다).
            builtin_off: &[],
        },
    }
}

const TOKEN: &str = "run-token-7f3a9c";
const SESSION: Uuid = Uuid::from_u128(0x1234_5678_9abc_4def_8123_4567_89ab_cdef);

fn spec(session: SessionMode) -> RunSpec {
    RunSpec {
        run_id: "run-1".into(),
        sbx: Some(SbxExec {
            sbx: PathBuf::from("sbx"),
            sandbox: "lucia".into(),
            workdir: Some("/work".into()),
            env: vec![("LUCIA_BUILTIN_TOOLS".into(), String::new())],
        }),
        host_cwd: PathBuf::from("/work"),
        session,
        model: Some("sonnet".into()),
        effort: None,
        mcp: McpEndpoint {
            server: "lucia".into(),
            url: "http://host.docker.internal:47810/mcp".into(),
            token: TOKEN.into(),
        },
        system_append: Some("캐릭터".into()),
        builtin_tools: Vec::new(),
        mcp_tools: vec!["report_result".into()],
        plugin_dirs: Vec::new(),
        budget_usd: None,
        prompt: "안녕".into(),
        timeout: Duration::from_secs(60),
        after_result: Duration::from_secs(5),
    }
}

fn lines(fixture: &str) -> Vec<String> {
    let path = format!("{}/tests/fixtures/{fixture}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path)
        .expect("fixture")
        .lines()
        .map(str::to_owned)
        .collect()
}

fn common(kind: HarnessKind, fixture: &str) -> Vec<Common> {
    let adapter = kind.adapter();
    lines(fixture)
        .iter()
        .flat_map(|line| adapter.common_events(line).expect("파싱 실패"))
        .collect()
}

#[test]
fn the_run_token_goes_into_the_command_but_not_stdin() {
    for &kind in HarnessKind::ALL {
        let line = kind.adapter().command(&spec(SessionMode::New(SESSION)));
        let in_args = line.args.iter().any(|a| a.contains(TOKEN));
        let in_files = line.files.iter().any(|f| f.content.contains(TOKEN));
        assert!(in_args || in_files, "{kind:?}: 실행별 토큰이 명령에 없다");
        assert!(
            !line.stdin.contains(TOKEN),
            "{kind:?}: 토큰이 표준 입력에 있다"
        );
        assert!(
            line.stdin.contains("안녕"),
            "{kind:?}: 요청 글이 표준 입력에 있다"
        );
        assert!(
            !format!("{:?}", spec(SessionMode::New(SESSION))).contains(TOKEN),
            "{kind:?}: 요청의 Debug에 토큰이 보인다"
        );
    }
}

#[test]
fn a_recorded_run_has_exactly_one_end() {
    for &kind in HarnessKind::ALL {
        let events = common(kind, fixtures(kind).success);
        let ends: Vec<_> = events
            .iter()
            .filter(|e| matches!(e, Common::End(_)))
            .collect();
        assert_eq!(ends.len(), 1, "{kind:?}");
        assert!(
            matches!(events.first(), Some(Common::Start { .. })),
            "{kind:?}: 시작이 먼저"
        );
        assert!(
            matches!(events.last(), Some(Common::End(_))),
            "{kind:?}: 끝이 마지막"
        );
        let end = harness::end_of(&events).unwrap();
        assert_eq!(end.outcome, Outcome::Success, "{kind:?}");
        assert!(
            end.usage.input + end.usage.cache_read + end.usage.cache_creation > 0,
            "{kind:?}"
        );
        assert!(
            events.iter().any(
                |e| matches!(e, Common::ToolCall { name, .. } if name == "mcp__lucia__report_result")
            ),
            "{kind:?}: report_result 호출"
        );
    }
}

#[test]
fn an_auth_failure_is_recognized() {
    for &kind in HarnessKind::ALL {
        let events = common(kind, fixtures(kind).auth_failed);
        let end = harness::end_of(&events).expect("끝 이벤트");
        assert_eq!(end.outcome, Outcome::Failed(FailKind::Auth), "{kind:?}");
    }
}

#[test]
fn declared_session_resume_is_real() {
    for &kind in HarnessKind::ALL {
        let adapter = kind.adapter();
        if !adapter.capabilities().session_resume {
            continue;
        }
        let line = adapter.command(&spec(SessionMode::Resume(SESSION)));
        assert!(
            line.args.iter().any(|a| a.contains(&SESSION.to_string())),
            "{kind:?}: 이어 갈 세션 id가 명령에 없다"
        );
    }
}

#[test]
fn empty_builtin_tools_turn_them_all_off() {
    for &kind in HarnessKind::ALL {
        let adapter = kind.adapter();
        if !adapter.capabilities().builtin_allowlist {
            continue;
        }
        let want = fixtures(kind).builtin_off;
        let line = adapter.command(&spec(SessionMode::New(SESSION)));
        assert!(
            line.args.windows(want.len()).any(|w| w == want),
            "{kind:?}: {want:?}가 인자에 없다: {:?}",
            line.args
        );
    }
}

/// 실행기를 거쳐도 같다: 기록을 내보내는 가짜 실행 파일로 돌리면 공통 이벤트가 줄마다 바꾼 것과 같다.
#[tokio::test]
async fn running_through_the_executor_gives_the_same_events() {
    for &kind in HarnessKind::ALL {
        let adapter = kind.adapter();
        let path = format!(
            "{}/tests/fixtures/{}",
            env!("CARGO_MANIFEST_DIR"),
            fixtures(kind).success
        );
        let mut line = adapter.command(&spec(SessionMode::New(SESSION)));
        line.program = PathBuf::from("/bin/sh");
        line.args = vec![
            "-c".into(),
            "cat >/dev/null; cat \"$1\"".into(),
            "sh".into(),
            path,
        ];
        line.cwd = std::env::temp_dir();
        line.env.clear();
        // VM에 둘 파일과 정리는 실행기 시험(command.rs)이 따로 본다. 여기서는 가짜 실행 파일만 돌린다.
        line.files.clear();
        line.vm = None;
        line.cleanup.clear();
        let mut seen = 0;
        let out = harness::run_command(adapter, &line, None, |_| seen += 1)
            .await
            .expect("실행");
        assert_eq!(out.events, common(kind, fixtures(kind).success), "{kind:?}");
        assert_eq!(seen, out.events.len());
        assert_eq!((out.exit_code, out.held_open), (Some(0), false));
        assert!(out.parse_errors.is_empty());
    }
}

#[test]
fn every_kind_needs_the_mcp_token_capability() {
    // 데몬 MCP에 실행별 토큰으로 붙지 못하는 하네스는 목록에 넣지 않는다(계획서 4.5: 필수).
    for &kind in HarnessKind::ALL {
        assert!(kind.adapter().capabilities().mcp_http_token, "{kind:?}");
        for effort in kind.efforts() {
            let mut s = spec(SessionMode::New(SESSION));
            s.effort = Some((*effort).to_owned());
            assert!(kind.adapter().command(&s).args.iter().any(|a| a == effort));
        }
    }
}
