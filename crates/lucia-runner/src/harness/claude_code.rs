//! Claude Code 어댑터(첫 하네스, PoC P1~P7).
//!
//! 명령은 [`ClaudeCommand`]로 만든다(인자 조립을 두 벌로 두지 않는다). 출력은 stream-json이고
//! [`stream_json::parse_line`]으로 읽어 공통 이벤트로 바꾼다.

use serde_json::Value;

use super::{
    Capabilities, Common, End, FailKind, Harness, HarnessKind, Outcome, RunSpec, SystemPromptVia,
    TokenUsage,
};
use crate::claude::{ClaudeCommand, sbx_exec_prefix, user_message_line};
use crate::command::CommandLine;
use crate::stream_json::{self, Event, ParseError, RunResult};

/// VM 안 claude에 늘 주는 환경 변수. 값과 까닭은 데몬의 Lucia 실행(`luciad` runner.rs)과 같다.
/// 데몬이 [`super::SbxExec::env`]에 같은 이름을 넣었으면 그 값을 쓴다.
const CLAUDE_ENV: &[(&str, &str)] = &[
    ("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1"),
    // 2분 넘은 MCP 호출이 백그라운드로 넘어가 -p에서 결과를 잃지 않게(PoC P6).
    ("CLAUDE_CODE_MCP_AUTO_BACKGROUND_MS", "0"),
    // 쉘 명령을 뒤로 넘기지 않게(결정 0076). 뒤로 넘긴 명령이 있으면 결과 뒤에도 닫히지 않는다.
    ("CLAUDE_CODE_DISABLE_BACKGROUND_TASKS", "1"),
    // API가 응답 머리를 주지 않을 때 첫 시도를 기다리는 시간(2026-11-19 실측: 기본으로 186초를 기다렸다).
    ("CLAUDE_STREAM_FIRST_BYTE_TIMEOUT_MS", "90000"),
];

/// Claude Code 하네스.
#[derive(Debug, Clone, Copy, Default)]
pub struct ClaudeCodeHarness;

impl Harness for ClaudeCodeHarness {
    fn kind(&self) -> HarnessKind {
        HarnessKind::ClaudeCode
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            mcp_http_token: true,
            session_resume: true,
            system_prompt: SystemPromptVia::AppendArg,
            builtin_allowlist: true,
            hooks: true,
            cost_report: true,
            budget_flag: true,
            partial_stream: true,
        }
    }

    fn common_events(&self, line: &str) -> Result<Vec<Common>, ParseError> {
        let Some(event) = stream_json::parse_line(line)? else {
            return Ok(Vec::new());
        };
        Ok(match event {
            Event::Init(init) => vec![Common::Start {
                session: init.session_id,
                model: init.model,
                version: init.claude_code_version,
            }],
            Event::Assistant(raw) => assistant_events(&raw),
            Event::ApiRetry(r) => vec![Common::Retry {
                attempt: r.attempt,
                max_retries: r.max_retries,
                status: r.status,
                error: r.error,
            }],
            Event::Result(r) => vec![Common::End(end_of(&r))],
            Event::User(_)
            | Event::RateLimit(_)
            | Event::StreamEvent(_)
            | Event::CompactBoundary(_)
            | Event::Other { .. } => Vec::new(),
        })
    }

    fn command(&self, spec: &RunSpec) -> CommandLine {
        let program = spec
            .sbx
            .as_ref()
            .map_or_else(|| "claude".into(), |sbx| sbx.sbx.clone());
        let mut cmd = ClaudeCommand::new(program, &spec.host_cwd, spec.session);
        let mut env: Vec<(String, String)> = CLAUDE_ENV
            .iter()
            .filter(|(key, _)| {
                !spec
                    .sbx
                    .as_ref()
                    .is_some_and(|sbx| sbx.env.iter().any(|(k, _)| k == key))
            })
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        match &spec.sbx {
            // 샌드박스 안 claude의 환경은 호스트 환경이 아니라 `-e`로만 넘어간다.
            Some(sbx) => {
                env.extend(sbx.env.iter().cloned());
                cmd.prefix = sbx_exec_prefix(&sbx.sandbox, sbx.workdir.as_deref(), &env);
            }
            None => cmd.env = env,
        }
        cmd.model = spec.model.clone();
        cmd.effort = spec.effort.clone();
        let server = &spec.mcp.server;
        cmd.mcp_config = Some(
            serde_json::json!({
                "mcpServers": { server.as_str(): {
                    "type": "http",
                    "url": spec.mcp.url,
                    "headers": { "Authorization": format!("Bearer {}", spec.mcp.token) },
                }}
            })
            .to_string(),
        );
        cmd.restricted = true;
        cmd.permission_prompts = Some("none".into());
        cmd.tools = Some(spec.builtin_tools.clone());
        cmd.allowed_tools = spec
            .mcp_tools
            .iter()
            .map(|tool| format!("mcp__{server}__{tool}"))
            .chain(spec.builtin_tools.iter().cloned())
            .collect();
        cmd.plugin_dirs = spec.plugin_dirs.clone();
        cmd.append_system_prompt = spec.system_append.clone();
        if let Some(budget) = spec.budget_usd {
            cmd.extra_args
                .extend(["--max-budget-usd".to_owned(), format!("{budget:.2}")]);
        }
        cmd.timeout = spec.timeout;
        cmd.after_result = spec.after_result;
        cmd.command_line(user_message_line(&spec.prompt, &[]))
    }
}

/// assistant 메시지의 내용 블록을 순서대로: 글 → `Text`, 도구 호출 → `ToolCall`(부르기 도구는 펼친다).
fn assistant_events(raw: &Value) -> Vec<Common> {
    raw.pointer("/message/content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|block| match block.get("type").and_then(Value::as_str)? {
            "text" => {
                let text = block.get("text").and_then(Value::as_str)?;
                (!text.is_empty()).then(|| Common::Text(text.to_owned()))
            }
            "tool_use" => {
                let (name, input) = stream_json::tool_calls(&serde_json::json!({
                    "message": { "content": [block] }
                }))
                .pop()?;
                Some(Common::ToolCall { name, input })
            }
            _ => None,
        })
        .collect()
}

/// `result` → 끝 요약.
fn end_of(r: &RunResult) -> End {
    End {
        outcome: outcome_of(r),
        session: Some(r.session_id.clone()),
        turns: r.num_turns,
        duration_ms: r.duration_ms,
        cost_usd: r.total_cost_usd,
        usage: TokenUsage {
            input: r.usage.input_tokens,
            output: r.usage.output_tokens,
            cache_read: r.usage.cache_read_input_tokens,
            cache_creation: r.usage.cache_creation_input_tokens,
            context: r.context_tokens(),
        },
        message: r.result.clone(),
    }
}

/// 끝난 갈래. `is_error`를 먼저 본다: 로그인 오류는 `subtype=success`에 `is_error=true`로 온다(PoC P1).
/// 다른 오류 종료는 `subtype`(`error_*`)과 `terminal_reason`으로 나뉜다(PoC P7: 예산은 `error_max_budget_usd`).
fn outcome_of(r: &RunResult) -> Outcome {
    if !r.is_error {
        return Outcome::Success;
    }
    let text = r.result.as_deref().unwrap_or("");
    let lower = text.to_lowercase();
    let status = r.api_error_status.as_ref().and_then(|v| match v {
        Value::Number(n) => n.as_u64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    });
    let kind = if text.contains("Not logged in")
        || text.contains("/login")
        || matches!(status, Some(401 | 403))
    {
        FailKind::Auth
    } else if status == Some(429) || lower.contains("usage limit") || lower.contains("rate limit") {
        FailKind::RateLimit
    } else if r.subtype == "error_max_budget_usd" {
        FailKind::Budget
    } else {
        FailKind::Other
    };
    Outcome::Failed(kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result(subtype: &str, is_error: bool, text: Option<&str>, status: Value) -> RunResult {
        serde_json::from_value(serde_json::json!({
            "type": "result", "subtype": subtype, "is_error": is_error, "session_id": "s",
            "result": text, "api_error_status": status,
        }))
        .unwrap()
    }

    #[test]
    fn end_classification() {
        let cases = [
            (
                result("success", false, Some("끝"), Value::Null),
                Outcome::Success,
            ),
            // PoC P1 실측 모양.
            (
                result(
                    "success",
                    true,
                    Some("Not logged in · Please run /login"),
                    Value::Null,
                ),
                Outcome::Failed(FailKind::Auth),
            ),
            (
                result("success", true, Some("Please run /login"), Value::Null),
                Outcome::Failed(FailKind::Auth),
            ),
            (
                result("success", true, Some("x"), serde_json::json!(401)),
                Outcome::Failed(FailKind::Auth),
            ),
            (
                result("success", true, Some("x"), serde_json::json!("403")),
                Outcome::Failed(FailKind::Auth),
            ),
            (
                result("success", true, Some("x"), serde_json::json!(429)),
                Outcome::Failed(FailKind::RateLimit),
            ),
            (
                result(
                    "success",
                    true,
                    Some("Claude AI Usage Limit reached"),
                    Value::Null,
                ),
                Outcome::Failed(FailKind::RateLimit),
            ),
            (
                result("success", true, Some("Rate limit exceeded"), Value::Null),
                Outcome::Failed(FailKind::RateLimit),
            ),
            (
                result("error_max_budget_usd", true, None, Value::Null),
                Outcome::Failed(FailKind::Budget),
            ),
            (
                result("error_max_turns", true, None, Value::Null),
                Outcome::Failed(FailKind::Other),
            ),
            (
                result(
                    "success",
                    true,
                    Some("API Error: 500"),
                    serde_json::json!(500),
                ),
                Outcome::Failed(FailKind::Other),
            ),
        ];
        for (r, want) in cases {
            assert_eq!(outcome_of(&r), want, "{:?} {:?}", r.subtype, r.result);
        }
    }

    fn spec() -> RunSpec {
        RunSpec {
            run_id: "run-1".into(),
            sbx: Some(super::super::SbxExec {
                sbx: "/usr/bin/sbx".into(),
                sandbox: "lucia".into(),
                workdir: Some("/work".into()),
                env: vec![
                    ("CLAUDE_STREAM_FIRST_BYTE_TIMEOUT_MS".into(), "1000".into()),
                    ("LUCIA_BUILTIN_TOOLS".into(), "WebSearch".into()),
                ],
            }),
            host_cwd: "/host/work".into(),
            session: crate::SessionMode::New(uuid::Uuid::from_u128(3)),
            model: Some("sonnet".into()),
            effort: Some("high".into()),
            mcp: super::super::McpEndpoint {
                server: "lucia".into(),
                url: "http://host.docker.internal:47810/mcp".into(),
                token: "tok".into(),
            },
            system_append: Some("캐릭터".into()),
            builtin_tools: vec!["WebSearch".into()],
            mcp_tools: vec!["report_result".into(), "memory_search".into()],
            plugin_dirs: vec!["/plugin".into()],
            budget_usd: Some(0.5),
            prompt: "안녕".into(),
            timeout: std::time::Duration::from_secs(7),
            after_result: std::time::Duration::from_secs(2),
        }
    }

    /// 명령의 모양은 데몬의 Lucia 실행(`luciad` runner.rs `command()`)과 같은 꼴이다.
    #[test]
    fn command_in_a_sandbox() {
        let line = ClaudeCodeHarness.command(&spec());
        assert_eq!(line.program, std::path::PathBuf::from("/usr/bin/sbx"));
        assert_eq!(line.cwd, std::path::PathBuf::from("/host/work"));
        assert!(line.env.is_empty(), "샌드박스 안 환경은 -e로만");
        assert!(line.files.is_empty());
        assert_eq!(
            (line.timeout.as_secs(), line.after_result.as_secs()),
            (7, 2)
        );
        let args = line.args.join(" ");
        assert!(args.starts_with(
            "exec -i -w /work -e CLAUDE_CODE_DISABLE_AUTO_MEMORY=1 -e CLAUDE_CODE_MCP_AUTO_BACKGROUND_MS=0 \
             -e CLAUDE_CODE_DISABLE_BACKGROUND_TASKS=1 -e CLAUDE_STREAM_FIRST_BYTE_TIMEOUT_MS=1000 \
             -e LUCIA_BUILTIN_TOOLS=WebSearch lucia claude -p "
        ), "{args}");
        let pair = |flag: &str| {
            let i = line
                .args
                .iter()
                .position(|a| a == flag)
                .unwrap_or_else(|| panic!("{flag}"));
            line.args[i + 1].clone()
        };
        assert!(line.args.contains(&"--restricted".to_owned()));
        assert!(line.args.contains(&"--strict-mcp-config".to_owned()));
        assert_eq!(pair("--model"), "sonnet");
        assert_eq!(pair("--effort"), "high");
        assert_eq!(pair("--permission-prompts"), "none");
        assert_eq!(pair("--tools"), "WebSearch");
        assert_eq!(
            pair("--allowedTools"),
            "mcp__lucia__report_result,mcp__lucia__memory_search,WebSearch"
        );
        assert_eq!(pair("--append-system-prompt"), "캐릭터");
        assert_eq!(pair("--plugin-dir"), "/plugin");
        assert_eq!(pair("--max-budget-usd"), "0.50");
        assert_eq!(pair("--session-id"), uuid::Uuid::from_u128(3).to_string());
        let mcp: Value = serde_json::from_str(&pair("--mcp-config")).unwrap();
        assert_eq!(
            mcp,
            serde_json::json!({"mcpServers": {"lucia": {
                "type": "http",
                "url": "http://host.docker.internal:47810/mcp",
                "headers": {"Authorization": "Bearer tok"},
            }}})
        );
        let stdin: Value = serde_json::from_str(line.stdin.trim_end()).unwrap();
        assert_eq!(stdin["message"]["content"], "안녕");
    }

    #[test]
    fn command_on_the_host() {
        let mut spec = spec();
        spec.sbx = None;
        let line = ClaudeCodeHarness.command(&spec);
        assert_eq!(line.program, std::path::PathBuf::from("claude"));
        assert_eq!(line.args[0], "-p");
        assert_eq!(line.env.len(), CLAUDE_ENV.len());
    }

    #[test]
    fn assistant_blocks_keep_order_and_unwrap_call_through() {
        let line = serde_json::json!({"type": "assistant", "message": {"content": [
            {"type": "text", "text": "먼저"},
            {"type": "tool_use", "name": "mcp__lucia__tool_call",
             "input": {"name": "mail_send", "arguments": {"to": "a"}}},
            {"type": "thinking", "thinking": "..."},
            {"type": "text", "text": ""},
            {"type": "tool_use", "name": "WebSearch", "input": {"query": "q"}},
        ]}})
        .to_string();
        let events = ClaudeCodeHarness.common_events(&line).unwrap();
        assert_eq!(
            events,
            [
                Common::Text("먼저".into()),
                Common::ToolCall {
                    name: "mcp__lucia__mail_send".into(),
                    input: serde_json::json!({"to": "a"})
                },
                Common::ToolCall {
                    name: "WebSearch".into(),
                    input: serde_json::json!({"query": "q"})
                },
            ]
        );
    }

    #[test]
    fn retry_and_quiet_lines() {
        let retry = r#"{"type":"system","subtype":"api_retry","attempt":2,"max_retries":10,"error_status":429,"error":"rate_limit"}"#;
        assert_eq!(
            ClaudeCodeHarness.common_events(retry).unwrap(),
            [Common::Retry {
                attempt: 2,
                max_retries: 10,
                status: Some(429),
                error: "rate_limit".into()
            }]
        );
        for quiet in [
            "",
            r#"{"type":"stream_event","event":{}}"#,
            r#"{"type":"rate_limit_event","rate_limit_info":{}}"#,
            r#"{"type":"user","message":{}}"#,
            r#"{"type":"system","subtype":"compact_boundary","compact_metadata":{}}"#,
            r#"{"type":"brand_new"}"#,
        ] {
            assert!(
                ClaudeCodeHarness.common_events(quiet).unwrap().is_empty(),
                "{quiet}"
            );
        }
        assert!(ClaudeCodeHarness.common_events("{").is_err());
    }
}
