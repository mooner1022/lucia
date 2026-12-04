//! Antigravity CLI(agy) 어댑터(두 번째 하네스, 결정 0077 단계 4).
//!
//! agy 1.5.23 실측(2026-12-04, 개발 샌드박스 lucia-agy-dev)에 맞췄다.
//!
//! - 헤드리스 한 턴: `agy --input-format stream-json --output-format stream-json [--model m] [--conversation id]
//!   --settings <json> -p=`에 표준 입력으로 user 이벤트 한 줄을 쓰고 닫는다. `-p`는 값을 받는 플래그라 맨 뒤에 `-p=`
//!   (빈 값을 붙임)로 둔다: `-p`만 두면 "flag needs an argument", 뒤에 다른 플래그가 오면 그것을 프롬프트로 먹는다.
//! - 시스템 프롬프트 인자가 없다. 작업 디렉터리의 `.agents/AGENTS.md`를 지침으로 늘 읽으므로 실행마다 디렉터리
//!   ([`run_dir`])를 만들어 거기에 지침과 MCP 설정(`.agents/mcp_config.json`, 실행별 토큰이 든다)을 둔다.
//!   실행이 어떻게 끝나든 그 디렉터리를 지운다([`cleanup_script`]): 토큰은 그 파일에만 남는다(실측: VM 전체 grep).
//! - MCP 도구는 eager로 적어야 `mcp_<서버>_<도구>` 이름으로 바로 불린다. eager가 아니면 내장 `call_mcp_tool`로
//!   부르고 그 전에 도구 설명 파일을 read_file로 읽는데, read_file은 막으므로 허용할 데몬 도구는 모두 eager로 적는다.
//! - 내장 도구는 허용 목록이 없고 막기 목록(`--settings`의 permissions.deny)만 있다. 막힌 도구는 실행을 멈추지 않고
//!   그 단계가 ERROR로 끝난다. search_web·generate_image·invoke_subagent처럼 권한 이름공간이 없는 도구는 끌 수 없다.
//! - 출력은 NDJSON(키 `event`: init, step_update, result). 비용 금액은 없다.
//! - 새 대화의 id는 agy가 정한다(정한 id를 쓰게 하는 인자가 없다). 이어 가기는 `--conversation <id>`.

use serde_json::{Value, json};

use super::{
    Capabilities, Common, End, FailKind, Harness, HarnessKind, Outcome, RunSpec, SystemPromptVia,
    TokenUsage,
};
use crate::claude::{DEFAULT_ENV_PASSTHROUGH, SessionMode};
use crate::command::{CommandLine, VmFile, VmTarget};
use crate::stream_json::ParseError;

/// VM 안 agy 실행 파일.
pub const AGY_BIN: &str = "/home/agent/.local/bin/agy";

/// 실행 디렉터리 이름 앞머리. 정리 스크립트는 `/tmp/<이것>`으로 시작하는 디렉터리만 지운다.
pub const RUN_DIR_PREFIX: &str = "lucia-run-";

/// VM 안 agy에 늘 주는 환경 변수. 데몬이 [`super::SbxExec::env`]에 같은 이름을 넣었으면 그 값을 쓴다.
const AGY_ENV: &[(&str, &str)] = &[
    // 실행 중에 스스로 고쳐 깔지 않게(판이 바뀌면 출력 꼴이 바뀔 수 있다).
    ("AGY_CLI_DISABLE_AUTO_UPDATE", "true"),
];

/// 막는 내장 도구(권한 이름공간). 실측으로 막히는 것을 확인했다(PoC 기록 r3, r7).
const DENY: &[&str] = &[
    "command(*)",
    "write_file(*)",
    "read_file(*)",
    "read_url(*)",
    "execute_url(*)",
    "download_url(*)",
];

/// 고를 수 있는 모델(slug, 표시 이름). `agy models`(1.5.23, 2026-12-04)의 순서 그대로다. 노력 수준은 slug에 들어 있다.
pub const MODELS: &[(&str, &str)] = &[
    ("gemini-4-neon-high", "Gemini 4 Neon (High)"),
    ("gemini-4-neon-xhigh", "Gemini 4 Neon (XHigh)"),
    ("gemini-4-neon-medium", "Gemini 4 Neon (Medium)"),
    ("gemini-4-neon-low", "Gemini 4 Neon (Low)"),
    ("gemini-4-carbon-medium", "Gemini 4 Carbon (Medium)"),
    ("gemini-4-carbon-high", "Gemini 4 Carbon (High)"),
    ("gemini-4-carbon-low", "Gemini 4 Carbon (Low)"),
    ("gemini-4-hydrogen-high", "Gemini 4 Hydrogen (High)"),
    ("gemini-4-hydrogen-xhigh", "Gemini 4 Hydrogen (XHigh)"),
    ("gemini-4-hydrogen-medium", "Gemini 4 Hydrogen (Medium)"),
    ("gemini-4-hydrogen-low", "Gemini 4 Hydrogen (Low)"),
    ("gemini-pro-orchestrator-neon", "Orchestrator (Neon)"),
    ("gemini-pro-orchestrator", "Orchestrator (Carbon)"),
    ("gemini-pro-orchestrator-argon", "Orchestrator (Argon)"),
    ("claude-opus-5-5-low", "Claude Opus 5.5 (Low)"),
    ("claude-opus-5-5-medium", "Claude Opus 5.5 (Medium)"),
    ("claude-opus-5-5-high", "Claude Opus 5.5 (High)"),
    ("claude-sonnet-5-5-low", "Claude Sonnet 5.5 (Low)"),
    ("claude-sonnet-5-5-medium", "Claude Sonnet 5.5 (Medium)"),
    ("claude-sonnet-5-5-high", "Claude Sonnet 5.5 (High)"),
];

/// 실행 디렉터리: `<workdir>/lucia-run-<run_id>`. run_id의 [A-Za-z0-9._-] 밖 글자는 `_`로 바꾼다
/// (경로를 벗어나거나 셸 글로 읽히지 않게).
pub fn run_dir(workdir: &str, run_id: &str) -> String {
    let base = workdir.trim_end_matches('/');
    let id: String = run_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("{base}/{RUN_DIR_PREFIX}{id}")
}

/// 정리 스크립트가 받는 디렉터리인가. `/tmp/lucia-run-` 뒤가 [A-Za-z0-9._-*]만이고 `..`가 없어야 한다.
/// `*`는 셸 glob으로 펼친다(다시 뜰 때 남은 디렉터리를 정리할 때).
fn cleanup_target_ok(dir: &str) -> bool {
    let Some(rest) = dir.strip_prefix(&format!("/tmp/{RUN_DIR_PREFIX}")) else {
        return false;
    };
    !rest.is_empty()
        && !dir.contains("..")
        && rest
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '*'))
}

/// VM 안에서 돌릴 정리 sh 글. 디렉터리마다 cwd가 그 디렉터리(이거나 그 아래)인 프로세스에 TERM, 2초 뒤 남은
/// 것에 KILL, 그다음 `rm -rf`. `/tmp/lucia-run-`으로 시작하지 않거나 `..`가 든 항목은 건너뛴다(안전장치).
pub fn cleanup_script(dirs: &[String]) -> String {
    // 받은 글자는 [A-Za-z0-9._/-*]뿐이라 따옴표 없이 두어도 셸이 다르게 읽지 않는다. `*`만 glob으로 펼쳐진다.
    let targets: Vec<&str> = dirs
        .iter()
        .map(String::as_str)
        .filter(|d| cleanup_target_ok(d))
        .collect();
    if targets.is_empty() {
        return "exit 0".to_owned();
    }
    format!(
        r#"set -- {targets}
scan() {{
  pids=""
  for p in /proc/[0-9]*; do
    pid=${{p#/proc/}}
    [ "$pid" = "$$" ] && continue
    c=$(readlink "$p/cwd" 2>/dev/null) || continue
    for d in "$@"; do
      case "$c" in "$d"|"$d"/*) pids="$pids $pid"; break;; esac
    done
  done
}}
scan "$@"
if [ -n "$pids" ]; then
  kill -TERM $pids 2>/dev/null
  sleep 2
  scan "$@"
  [ -n "$pids" ] && kill -KILL $pids 2>/dev/null
fi
for d in "$@"; do
  case "$d" in /tmp/{prefix}*) [ -e "$d" ] && rm -rf -- "$d";; esac
done
exit 0
"#,
        targets = targets.join(" "),
        prefix = RUN_DIR_PREFIX,
    )
}

/// `agy models` 읽기 실패.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ModelsError {
    /// 로그인 전이다(그 VM에서 `agy`를 띄워 로그인한다).
    #[error("Antigravity CLI에 로그인하지 않았다")]
    SignIn,
    #[error("모델 목록을 읽지 못했다: {0}")]
    Other(String),
}

/// `agy models`의 출력(`<slug>\t<표시 이름>` 줄)을 읽는다. 로그인 전 안내는 exit 0으로 올 수 있어 글로 본다.
pub fn parse_models(stdout: &str) -> Result<Vec<(String, String)>, ModelsError> {
    let lower = stdout.to_lowercase();
    if ["please sign in", "authentication required", "not logged"]
        .iter()
        .any(|p| lower.contains(p))
    {
        return Err(ModelsError::SignIn);
    }
    let models: Vec<(String, String)> = stdout
        .lines()
        .filter_map(|line| {
            let (slug, label) = line.split_once('\t')?;
            let (slug, label) = (slug.trim(), label.trim());
            (!slug.is_empty() && !slug.contains(char::is_whitespace))
                .then(|| (slug.to_owned(), label.to_owned()))
        })
        .collect();
    if models.is_empty() {
        let first = stdout.lines().map(str::trim).find(|l| !l.is_empty());
        return Err(ModelsError::Other(
            first.unwrap_or("빈 출력").chars().take(200).collect(),
        ));
    }
    Ok(models)
}

/// Antigravity CLI 하네스.
#[derive(Debug, Clone, Copy, Default)]
pub struct AntigravityHarness;

impl Harness for AntigravityHarness {
    fn kind(&self) -> HarnessKind {
        HarnessKind::Antigravity
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            // 인자가 아니라 실행 디렉터리의 설정 파일로 토큰을 준다.
            mcp_http_token: true,
            session_resume: true,
            system_prompt: SystemPromptVia::InstructionFile,
            // 막기 목록만 있다(끌 수 없는 내장 도구가 남는다).
            builtin_allowlist: false,
            hooks: false,
            cost_report: false,
            budget_flag: false,
            partial_stream: true,
        }
    }

    fn common_events(&self, line: &str) -> Result<Vec<Common>, ParseError> {
        let line = line.trim();
        if line.is_empty() {
            return Ok(Vec::new());
        }
        let value: Value = serde_json::from_str(line)?;
        Ok(match value.get("event").and_then(Value::as_str) {
            Some("init") => vec![Common::Start {
                session: str_at(&value, "/conversation_id").unwrap_or_default(),
                model: str_at(&value, "/init/model"),
                version: None,
            }],
            Some("step_update") => value
                .get("step_update")
                .map(step_events)
                .unwrap_or_default(),
            Some("result") => value
                .get("result")
                .map(|r| vec![Common::End(end_of(r))])
                .unwrap_or_default(),
            _ => Vec::new(),
        })
    }

    fn command(&self, spec: &RunSpec) -> CommandLine {
        // 쓰지 않는 요청 칸(능력 선언대로): builtin_tools(허용 목록이 없다. 막기 목록은 아래 고정),
        // plugin_dirs(훅이 없다), budget_usd(예산 인자가 없다. 데몬이 사용량으로 끝낸다), effort(노력은 모델 slug에 든다).
        let workdir = spec
            .sbx
            .as_ref()
            .and_then(|sbx| sbx.workdir.as_deref())
            .unwrap_or("/tmp");
        let dir = run_dir(workdir, &spec.run_id);
        let server = spec.mcp.server.as_str();

        let mut agy_args = vec![
            "--input-format".to_owned(),
            "stream-json".to_owned(),
            "--output-format".to_owned(),
            "stream-json".to_owned(),
        ];
        if let Some(model) = &spec.model {
            agy_args.extend(["--model".to_owned(), model.clone()]);
        }
        // 새 대화의 id는 agy가 정하므로 SessionMode::New의 id는 넘기지 않는다(시작 이벤트의 id를 데몬이 적는다).
        if let SessionMode::Resume(id) = spec.session {
            agy_args.extend(["--conversation".to_owned(), id.to_string()]);
        }
        let settings = json!({
            "toolPermission": "request-review",
            "permissions": {
                "allow": [format!("mcp({server}/*)")],
                "deny": DENY,
            },
        });
        agy_args.extend(["--settings".to_owned(), settings.to_string()]);
        // 맨 뒤. 요청은 표준 입력으로 간다.
        agy_args.push("-p=".to_owned());

        let mut files = Vec::new();
        if let Some(text) = &spec.system_append {
            files.push(VmFile {
                path: format!("{dir}/.agents/AGENTS.md"),
                content: text.clone(),
            });
        }
        let tools: serde_json::Map<String, Value> = spec
            .mcp_tools
            .iter()
            .map(|tool| (tool.clone(), json!({ "eager": true })))
            .collect();
        files.push(VmFile {
            path: format!("{dir}/.agents/mcp_config.json"),
            content: json!({
                "mcpServers": { server: {
                    "serverUrl": spec.mcp.url,
                    "headers": { "Authorization": format!("Bearer {}", spec.mcp.token) },
                    "tools": tools,
                }}
            })
            .to_string(),
        });

        let mut env: Vec<(String, String)> = AGY_ENV
            .iter()
            .filter(|(key, _)| {
                !spec
                    .sbx
                    .as_ref()
                    .is_some_and(|sbx| sbx.env.iter().any(|(k, _)| k == key))
            })
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();

        let stdin = format!(
            "{}\n",
            json!({ "event": "user", "message": { "content": spec.prompt } })
        );

        match &spec.sbx {
            Some(sbx) => {
                env.extend(sbx.env.iter().cloned());
                let mut args = vec![
                    "exec".to_owned(),
                    "-i".to_owned(),
                    "-w".to_owned(),
                    dir.clone(),
                ];
                for (key, value) in &env {
                    args.extend(["-e".to_owned(), format!("{key}={value}")]);
                }
                args.extend([sbx.sandbox.clone(), AGY_BIN.to_owned()]);
                args.extend(agy_args);
                CommandLine {
                    program: sbx.sbx.clone(),
                    args,
                    cwd: spec.host_cwd.clone(),
                    // sbx CLI가 자기 데몬을 찾는 데 쓴다(HOME 등). VM 안 agy에는 넘어가지 않는다.
                    env_passthrough: passthrough(),
                    // 샌드박스 안 환경은 -e로만 넘어간다.
                    env: Vec::new(),
                    stdin,
                    files,
                    vm: Some(VmTarget {
                        sbx: sbx.sbx.clone(),
                        sandbox: sbx.sandbox.clone(),
                    }),
                    cleanup: vec![dir],
                    timeout: spec.timeout,
                    after_result: spec.after_result,
                }
            }
            // 호스트 실행(시험용). 파일을 둘 VM이 없으니 files를 채운 채 vm 없이 둔다: 실행기가 거절한다
            // (지침·MCP 설정을 조용히 빼고 돌리지 않는다).
            None => CommandLine {
                program: "agy".into(),
                args: agy_args,
                cwd: spec.host_cwd.clone(),
                env_passthrough: passthrough(),
                env,
                stdin,
                files,
                vm: None,
                cleanup: Vec::new(),
                timeout: spec.timeout,
                after_result: spec.after_result,
            },
        }
    }
}

fn passthrough() -> Vec<String> {
    DEFAULT_ENV_PASSTHROUGH
        .iter()
        .map(|s| (*s).to_owned())
        .collect()
}

fn str_at(value: &Value, pointer: &str) -> Option<String> {
    value
        .pointer(pointer)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// step_update 하나 → 공통 이벤트. 사용량이 실렸으면 `StepUsage`(결과 줄의 사용량은 대화 누적이라 이번 실행
/// 몫은 이것을 더해 센다), 그다음 단계의 이벤트([`step_event`]).
fn step_events(step: &Value) -> Vec<Common> {
    let mut events = Vec::new();
    if let (Some(usage), Some(index)) = (
        step.get("usage").filter(|u| u.is_object()),
        step.get("step_index").and_then(Value::as_u64),
    ) {
        events.push(Common::StepUsage {
            step: index,
            usage: usage_of(usage),
        });
    }
    events.extend(step_event(step));
    events
}

/// agy의 사용량 객체 → 공통 꼴. 생각 토큰은 출력에 넣는다. 캐시에서 읽은 입력은 `input_tokens`에 들지 않는다
/// (실측: `total_tokens` = 입력 + 출력).
fn usage_of(usage: &Value) -> TokenUsage {
    let num = |key: &str| usage.get(key).and_then(Value::as_u64).unwrap_or(0);
    TokenUsage {
        input: num("input_tokens"),
        output: num("output_tokens") + num("thinking_tokens"),
        cache_read: num("cache_read_tokens"),
        cache_creation: 0,
        context: 0,
    }
}

/// 단계의 이벤트(없으면 `None`). 모델 글 조각은 `Text`, 도구 단계는 호출(ACTIVE)일 때만 `ToolCall`.
/// 도구 단계는 ACTIVE(호출) 뒤 DONE/ERROR(결과)로 두 번 오므로 결과 쪽은 버린다. 막힌 도구도 호출은 보인다.
fn step_event(step: &Value) -> Option<Common> {
    match step.get("step_type").and_then(Value::as_str)? {
        "agent_response" => {
            let text = step.get("text_delta").and_then(Value::as_str)?;
            (!text.is_empty()).then(|| Common::Text(text.to_owned()))
        }
        "tool" if step.get("state").and_then(Value::as_str) == Some("ACTIVE") => {
            let info = step.get("tool_info");
            let name = info
                .and_then(|i| i.get("name"))
                .and_then(Value::as_str)
                .or_else(|| step.get("tool_name").and_then(Value::as_str))?;
            let params = info
                .and_then(|i| i.get("parameters"))
                .cloned()
                .unwrap_or(Value::Null);
            Some(tool_call(name, params))
        }
        _ => None,
    }
}

/// 도구 이름을 공통 꼴(`mcp__<서버>__<도구>`)로. eager 도구는 `mcp_<서버>_<도구>`(서버 이름은 첫 `_`까지),
/// lazy 도구는 `call_mcp_tool` {ServerName, ToolName, Arguments}. 그 밖의 내장 도구는 이름 그대로.
fn tool_call(name: &str, params: Value) -> Common {
    if name == "call_mcp_tool" {
        let server = params.get("ServerName").and_then(Value::as_str);
        let tool = params.get("ToolName").and_then(Value::as_str);
        if let (Some(server), Some(tool)) = (server, tool) {
            return Common::ToolCall {
                name: format!("mcp__{server}__{tool}"),
                input: params.get("Arguments").cloned().unwrap_or(Value::Null),
            };
        }
    } else if let Some((server, tool)) = name
        .strip_prefix("mcp_")
        .and_then(|rest| rest.split_once('_'))
        .filter(|(server, tool)| !server.is_empty() && !tool.is_empty())
    {
        return Common::ToolCall {
            name: format!("mcp__{server}__{tool}"),
            input: params,
        };
    }
    Common::ToolCall {
        name: name.to_owned(),
        input: params,
    }
}

/// `result` → 끝 요약. 사용량·턴 수는 대화 누적이다(이어 간 실행이면 앞 실행의 값이 들어 있다).
fn end_of(r: &Value) -> End {
    let status = r.get("status").and_then(Value::as_str).unwrap_or("");
    let error = str_at(r, "/error");
    let outcome = if status == "SUCCESS" {
        Outcome::Success
    } else {
        Outcome::Failed(fail_kind(error.as_deref().unwrap_or(status)))
    };
    let num = |p: &str| r.pointer(p).and_then(Value::as_u64).unwrap_or(0);
    let duration_ms = r
        .get("duration_seconds")
        .and_then(Value::as_f64)
        .map_or(0, |s| (s * 1000.0).round().max(0.0) as u64);
    End {
        outcome,
        session: str_at(r, "/conversation_id"),
        turns: u32::try_from(num("/num_turns")).unwrap_or(u32::MAX),
        duration_ms,
        cost_usd: None,
        usage: r.get("usage").map(usage_of).unwrap_or_default(),
        message: if outcome == Outcome::Success {
            str_at(r, "/response")
        } else {
            error.or_else(|| (!status.is_empty()).then(|| status.to_owned()))
        },
    }
}

/// 실패 글 → 갈래. 실측 글: 로그인 없음 "authentication failed or timed out", 없는 대화
/// `conversation "<id>" not found`, 없는 모델 "invalid model selection …"(그 밖).
fn fail_kind(error: &str) -> FailKind {
    let lower = error.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| lower.contains(w));
    if lower.contains("conversation \"") && lower.contains("\" not found") {
        FailKind::SessionMissing
    } else if has(&[
        "authentication",
        "not logged",
        "sign in",
        "log in",
        "unauthenticated",
        "401",
    ]) {
        FailKind::Auth
    } else if has(&[
        "quota",
        "rate limit",
        "resource_exhausted",
        "resource exhausted",
        "429",
        "too many requests",
    ]) {
        FailKind::RateLimit
    } else {
        FailKind::Other
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::harness::{McpEndpoint, SbxExec};

    const TOKEN: &str = "tok-unit-9c1e";
    /// 성공 기록의 끝 글(백틱이 든다).
    const SUCCESS_TEXT: &str = "\u{60}report_result\u{60}로 숫자 7을 보고했습니다.\n";

    fn spec(session: SessionMode) -> RunSpec {
        RunSpec {
            run_id: "run-42".into(),
            sbx: Some(SbxExec {
                sbx: "/usr/bin/sbx".into(),
                sandbox: "lucia-agy".into(),
                workdir: Some("/tmp/".into()),
                env: vec![
                    ("AGY_CLI_DISABLE_AUTO_UPDATE".into(), "1".into()),
                    ("LUCIA_X".into(), "y".into()),
                ],
            }),
            host_cwd: "/host/work".into(),
            session,
            model: Some("gemini-4-neon-high".into()),
            effort: Some("high".into()),
            mcp: McpEndpoint {
                server: "lucia".into(),
                url: "http://host.docker.internal:47810/mcp".into(),
                token: TOKEN.into(),
            },
            system_append: Some("너는 정찰이다".into()),
            builtin_tools: vec!["WebSearch".into()],
            mcp_tools: vec!["report_result".into(), "memory_search".into()],
            plugin_dirs: vec!["/plugin".into()],
            budget_usd: Some(0.5),
            prompt: "안녕 \"따옴표\"\n둘째 줄".into(),
            timeout: std::time::Duration::from_secs(7),
            after_result: std::time::Duration::from_secs(2),
        }
    }

    fn fixture(name: &str) -> Vec<Common> {
        let path = format!(
            "{}/tests/fixtures/vm-agy-1.5.23-{name}.jsonl",
            env!("CARGO_MANIFEST_DIR")
        );
        std::fs::read_to_string(path)
            .unwrap()
            .lines()
            .flat_map(|l| AntigravityHarness.common_events(l).unwrap())
            .collect()
    }

    fn end(events: &[Common]) -> End {
        super::super::end_of(events).cloned().expect("끝 이벤트")
    }

    fn tool_calls(events: &[Common]) -> Vec<(String, Value)> {
        events
            .iter()
            .filter_map(|e| match e {
                Common::ToolCall { name, input } => Some((name.clone(), input.clone())),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn command_in_a_sandbox() {
        let line = AntigravityHarness.command(&spec(SessionMode::New(uuid::Uuid::from_u128(3))));
        assert_eq!(line.program, std::path::PathBuf::from("/usr/bin/sbx"));
        assert_eq!(line.cwd, std::path::PathBuf::from("/host/work"));
        assert!(line.env.is_empty(), "샌드박스 안 환경은 -e로만");
        assert_eq!(
            (line.timeout.as_secs(), line.after_result.as_secs()),
            (7, 2)
        );
        let settings = json!({
            "toolPermission": "request-review",
            "permissions": {"allow": ["mcp(lucia/*)"], "deny": DENY},
        })
        .to_string();
        let want: Vec<String> = [
            "exec",
            "-i",
            "-w",
            "/tmp/lucia-run-run-42",
            "-e",
            "AGY_CLI_DISABLE_AUTO_UPDATE=1",
            "-e",
            "LUCIA_X=y",
            "lucia-agy",
            AGY_BIN,
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--model",
            "gemini-4-neon-high",
            "--settings",
            &settings,
            "-p=",
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
        assert_eq!(line.args, want, "New면 --conversation이 없고 -p=가 맨 뒤");
        assert!(
            !line.args.iter().any(|a| a.contains(TOKEN)),
            "토큰은 인자에 없다"
        );
        // 쓰지 않는 칸: 노력·예산·plugin·내장 도구 허용.
        for absent in ["--effort", "high", "/plugin", "WebSearch", "0.50"] {
            assert!(!line.args.iter().any(|a| a == absent), "{absent}");
        }
        assert_eq!(
            line.vm,
            Some(VmTarget {
                sbx: "/usr/bin/sbx".into(),
                sandbox: "lucia-agy".into()
            })
        );
        assert_eq!(line.cleanup, ["/tmp/lucia-run-run-42"]);

        let stdin: Value = serde_json::from_str(line.stdin.strip_suffix('\n').unwrap()).unwrap();
        assert_eq!(
            stdin,
            json!({"event": "user", "message": {"content": "안녕 \"따옴표\"\n둘째 줄"}})
        );
        assert_eq!(line.stdin.matches('\n').count(), 1, "한 줄");
    }

    #[test]
    fn default_env_and_resume() {
        let mut s = spec(SessionMode::Resume(uuid::Uuid::from_u128(9)));
        s.sbx.as_mut().unwrap().env.clear();
        s.sbx.as_mut().unwrap().workdir = None;
        s.model = None;
        let line = AntigravityHarness.command(&s);
        let args = line.args.join(" ");
        assert!(
            args.starts_with(&format!(
                "exec -i -w /tmp/lucia-run-run-42 -e AGY_CLI_DISABLE_AUTO_UPDATE=true lucia-agy {AGY_BIN} "
            )),
            "{args}"
        );
        assert!(!line.args.iter().any(|a| a == "--model"));
        let i = line
            .args
            .iter()
            .position(|a| a == "--conversation")
            .unwrap();
        assert_eq!(line.args[i + 1], uuid::Uuid::from_u128(9).to_string());
        assert_eq!(line.args.last().unwrap(), "-p=");
    }

    #[test]
    fn files_carry_instructions_and_the_token_only_in_mcp_config() {
        let line = AntigravityHarness.command(&spec(SessionMode::New(uuid::Uuid::from_u128(3))));
        assert_eq!(line.files.len(), 2);
        let agents = &line.files[0];
        assert_eq!(agents.path, "/tmp/lucia-run-run-42/.agents/AGENTS.md");
        assert_eq!(agents.content, "너는 정찰이다");
        let mcp = &line.files[1];
        assert_eq!(mcp.path, "/tmp/lucia-run-run-42/.agents/mcp_config.json");
        let config: Value = serde_json::from_str(&mcp.content).unwrap();
        assert_eq!(
            config,
            json!({"mcpServers": {"lucia": {
                "serverUrl": "http://host.docker.internal:47810/mcp",
                "headers": {"Authorization": format!("Bearer {TOKEN}")},
                "tools": {"report_result": {"eager": true}, "memory_search": {"eager": true}},
            }}})
        );
        assert!(!agents.content.contains(TOKEN));
        assert!(!line.stdin.contains(TOKEN));
        assert!(!format!("{line:?}").contains(TOKEN), "Debug에 토큰이 없다");

        // 지침이 없으면 MCP 설정만.
        let mut s = spec(SessionMode::New(uuid::Uuid::from_u128(3)));
        s.system_append = None;
        let line = AntigravityHarness.command(&s);
        assert_eq!(line.files.len(), 1);
        assert!(line.files[0].path.ends_with("/mcp_config.json"));
    }

    #[test]
    fn command_on_the_host_keeps_files_and_no_vm() {
        let mut s = spec(SessionMode::New(uuid::Uuid::from_u128(3)));
        s.sbx = None;
        let line = AntigravityHarness.command(&s);
        assert_eq!(line.program, std::path::PathBuf::from("agy"));
        assert_eq!(line.cwd, std::path::PathBuf::from("/host/work"));
        assert_eq!(line.args[0], "--input-format");
        assert_eq!(line.args.last().unwrap(), "-p=");
        assert_eq!(
            line.env,
            [("AGY_CLI_DISABLE_AUTO_UPDATE".to_owned(), "true".to_owned())]
        );
        assert_eq!(line.files.len(), 2, "조용히 빼지 않는다(실행기가 거절한다)");
        assert!(line.vm.is_none());
        assert!(line.cleanup.is_empty());
    }

    #[test]
    fn run_dir_is_tidied() {
        assert_eq!(run_dir("/tmp", "abc-1.2_3"), "/tmp/lucia-run-abc-1.2_3");
        assert_eq!(run_dir("/tmp///", "x"), "/tmp/lucia-run-x");
        assert_eq!(run_dir("/tmp", "../a b/*$"), "/tmp/lucia-run-.._a_b___");
        assert_eq!(run_dir("/work", "한글"), "/work/lucia-run-__");
    }

    #[test]
    fn cleanup_script_skips_unsafe_entries() {
        assert_eq!(cleanup_script(&[]), "exit 0");
        let refused: Vec<String> = [
            "/tmp/other",
            "/tmp/lucia-run-",
            "/home/agent/lucia-run-x",
            "/tmp/lucia-run-../etc",
            "/tmp/lucia-run-..",
            "/tmp/lucia-run-a/../../etc",
            "/tmp/lucia-run-a b",
            "/tmp/lucia-run-$(reboot)",
            "/tmp/lucia-run-a;rm",
            "tmp/lucia-run-a",
            "/tmp/lucia-run-a/b",
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
        assert_eq!(cleanup_script(&refused), "exit 0");

        let script = cleanup_script(&[
            "/tmp/lucia-run-run-42".to_owned(),
            "/etc".to_owned(),
            "/tmp/lucia-run-*".to_owned(),
        ]);
        assert!(
            script.starts_with("set -- /tmp/lucia-run-run-42 /tmp/lucia-run-*\n"),
            "{script}"
        );
        assert!(!script.contains("/etc"));
        assert!(script.contains("kill -TERM"));
        assert!(script.contains("sleep 2"));
        assert!(script.contains("kill -KILL"));
        assert!(script.contains(r#"rm -rf -- "$d""#));
    }

    /// 정리 스크립트를 실제 sh로 돌린다: 그 디렉터리에 머무는 프로세스를 끝내고 디렉터리를 지운다. glob도 펼친다.
    #[test]
    fn cleanup_script_runs_in_sh() {
        let tag = format!("unit{}", std::process::id());
        let a = format!("/tmp/lucia-run-{tag}-a");
        let b = format!("/tmp/lucia-run-{tag}-b");
        let keep = format!("/tmp/lucia-keep-{tag}");
        for d in [&a, &b, &keep] {
            std::fs::create_dir_all(format!("{d}/.agents")).unwrap();
            std::fs::write(format!("{d}/.agents/mcp_config.json"), "{}").unwrap();
        }
        // a 안에 머무는 프로세스(agy 대신).
        let mut child = std::process::Command::new("sleep")
            .arg("30")
            .current_dir(format!("{a}/.agents"))
            .spawn()
            .unwrap();
        let script = cleanup_script(&[a.clone(), format!("/tmp/lucia-run-{tag}-*")]);
        let out = std::process::Command::new("sh")
            .args(["-c", &script])
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        let status = child.wait().unwrap();
        assert!(!status.success(), "머물던 프로세스가 끝났다");
        assert!(!std::path::Path::new(&a).exists());
        assert!(!std::path::Path::new(&b).exists(), "glob으로 펼쳐 지운다");
        assert!(std::path::Path::new(&keep).exists());
        std::fs::remove_dir_all(&keep).unwrap();
        // 아무것도 맞지 않는 glob도 괜찮다.
        let out = std::process::Command::new("sh")
            .args(["-c", &cleanup_script(&[format!("/tmp/lucia-run-{tag}-*")])])
            .output()
            .unwrap();
        assert!(out.status.success());
    }

    #[test]
    fn models_are_parsed() {
        let stdout: String = MODELS
            .iter()
            .map(|(slug, label)| format!("{slug}\t{label}\n"))
            .collect();
        let models = parse_models(&stdout).unwrap();
        assert_eq!(models.len(), 20);
        assert_eq!(
            models[0],
            (
                "gemini-4-neon-high".to_owned(),
                "Gemini 4 Neon (High)".to_owned()
            )
        );
        assert_eq!(models[13].1, "Orchestrator (Argon)");
        assert_eq!(
            parse_models(
                "Error: Please sign in to view available models. Launch the CLI without arguments to sign in.\n"
            ),
            Err(ModelsError::SignIn)
        );
        assert_eq!(
            parse_models("Error: authentication required. Run 'agy' to log in, then retry."),
            Err(ModelsError::SignIn)
        );
        assert!(matches!(parse_models(""), Err(ModelsError::Other(_))));
        assert!(matches!(
            parse_models("뭔가 이상하다\n"),
            Err(ModelsError::Other(m)) if m == "뭔가 이상하다"
        ));
    }

    #[test]
    fn success_with_an_eager_tool() {
        let events = fixture("success");
        assert_eq!(
            events.first(),
            Some(&Common::Start {
                session: "0f1e2d3c-4b5a-4968-8776-655443322110".into(),
                model: Some("gemini-4-hydrogen-low".into()),
                version: None,
            })
        );
        assert_eq!(
            tool_calls(&events),
            [(
                "mcp__lucia__report_result".to_owned(),
                json!({"summary": "7"})
            )],
            "결과 단계(DONE)는 다시 세지 않는다"
        );
        let text: String = events
            .iter()
            .filter_map(|e| match e {
                Common::Text(t) => Some(t.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(text, SUCCESS_TEXT);
        let end = end(&events);
        assert_eq!(end.outcome, Outcome::Success);
        assert_eq!(
            end.session.as_deref(),
            Some("0f1e2d3c-4b5a-4968-8776-655443322110")
        );
        assert_eq!(end.turns, 1);
        assert_eq!(end.duration_ms, 5940);
        assert_eq!(end.cost_usd, None);
        assert_eq!(
            end.usage,
            TokenUsage {
                input: 13476,
                output: 141 + 93,
                cache_read: 9198,
                cache_creation: 0,
                context: 0,
            }
        );
        assert_eq!(end.message.as_deref(), Some(SUCCESS_TEXT));
        // 첫 실행이면 단계의 합 = 결과 줄의 값.
        let step = crate::harness::step_tokens(&events).expect("단계 사용량");
        assert_eq!(
            (step.input, step.output, step.cache_read),
            (end.usage.input, end.usage.output, end.usage.cache_read)
        );
        assert_eq!(step.context, 2229 + 9198, "맥락은 마지막 단계의 입력");
    }

    #[test]
    fn lazy_call_is_unwrapped() {
        let calls = tool_calls(&fixture("lazy-mcp"));
        assert_eq!(
            calls,
            [
                (
                    "read_file".to_owned(),
                    json!({"Path": "/home/agent/.gemini/antigravity-cli/mcp/lucia/report_result.json"})
                ),
                (
                    "mcp__lucia__report_result".to_owned(),
                    json!({"summary": "인사 끝"})
                ),
            ]
        );
    }

    #[test]
    fn denied_tools_still_show_and_the_run_succeeds() {
        let events = fixture("denied");
        let names: Vec<String> = tool_calls(&events).into_iter().map(|(n, _)| n).collect();
        assert_eq!(
            names,
            [
                "run_command",
                "write_file",
                "read_file",
                "mcp__lucia__report_result"
            ]
        );
        assert_eq!(end(&events).outcome, Outcome::Success);
    }

    #[test]
    fn resume_keeps_the_conversation() {
        let events = fixture("resume");
        let end = end(&events);
        assert_eq!(end.outcome, Outcome::Success);
        assert_eq!(end.turns, 2);
        assert_eq!(
            end.session.as_deref(),
            Some("6a1f0c2e-3b4d-4e5f-8a6b-7c8d9e0f1a2b"),
            "lazy-mcp 기록과 같은 대화"
        );
        assert!(tool_calls(&events).is_empty());
        // 결과 줄의 사용량은 대화 누적이다(앞 실행 15618 + 이번 단계 2304). 이번 실행 몫은 단계의 합이다.
        assert_eq!(end.usage.input, 17922);
        let step = crate::harness::step_tokens(&events).expect("단계 사용량");
        assert_eq!(step.input, 2304);
        assert_eq!(
            end.usage.input,
            crate::harness::step_tokens(&fixture("lazy-mcp"))
                .unwrap()
                .input
                + step.input
        );
    }

    #[test]
    fn step_usage_keeps_the_last_value_of_each_step() {
        let line = |step: u64, state: &str, input: u64| {
            format!(
                r#"{{"event":"step_update","step_update":{{"step_index":{step},"state":"{state}","step_type":"agent_response","usage":{{"input_tokens":{input},"output_tokens":1,"thinking_tokens":2,"cache_read_tokens":3}}}}}}"#
            )
        };
        let adapter = AntigravityHarness;
        let events: Vec<Common> = [
            line(1, "ACTIVE", 10),
            line(1, "DONE", 15),
            line(3, "DONE", 7),
        ]
        .iter()
        .flat_map(|l| adapter.common_events(l).unwrap())
        .collect();
        let sum = crate::harness::step_tokens(&events).unwrap();
        assert_eq!((sum.input, sum.output, sum.cache_read), (15 + 7, 6, 6));
        assert_eq!(
            crate::harness::step_tokens(&[]),
            None,
            "단계 사용량이 없으면 None"
        );
    }

    #[test]
    fn failures_are_classified() {
        let bad_model = end(&fixture("bad-model"));
        assert_eq!(bad_model.outcome, Outcome::Failed(FailKind::Other));
        assert_eq!(bad_model.session, None, "빈 대화 id는 None");
        assert!(
            bad_model
                .message
                .unwrap()
                .starts_with("invalid model selection")
        );
        let missing = end(&fixture("missing-conversation"));
        assert_eq!(missing.outcome, Outcome::Failed(FailKind::SessionMissing));
        let unauth = end(&fixture("not-logged-in"));
        assert_eq!(unauth.outcome, Outcome::Failed(FailKind::Auth));
        assert_eq!(
            unauth.message.as_deref(),
            Some("authentication failed or timed out")
        );
        // 실측이 없는 한도 오류는 지어낸 줄로.
        let line = json!({"event": "result", "result": {"conversation_id": "", "status": "ERROR", "response": "",
            "error": "RESOURCE_EXHAUSTED: Quota exceeded for this account", "duration_seconds": 0.4, "num_turns": 0}})
        .to_string();
        let limited = end(&AntigravityHarness.common_events(&line).unwrap());
        assert_eq!(limited.outcome, Outcome::Failed(FailKind::RateLimit));
        assert_eq!(limited.duration_ms, 400);
        // 오류 글이 없으면 status를 끝 글로.
        let line = r#"{"event":"result","result":{"status":"CANCELED"}}"#;
        let canceled = end(&AntigravityHarness.common_events(line).unwrap());
        assert_eq!(canceled.outcome, Outcome::Failed(FailKind::Other));
        assert_eq!(canceled.message.as_deref(), Some("CANCELED"));
        for (text, want) in [
            ("Error: authentication required", FailKind::Auth),
            ("user is not logged in", FailKind::Auth),
            ("HTTP 401 Unauthorized", FailKind::Auth),
            ("rate limit exceeded", FailKind::RateLimit),
            ("429 Too Many Requests", FailKind::RateLimit),
            ("conversation \"abc\" not found", FailKind::SessionMissing),
            (
                "Eligibility check failed: Approval required for x",
                FailKind::Other,
            ),
        ] {
            assert_eq!(fail_kind(text), want, "{text}");
        }
    }

    #[test]
    fn quiet_and_bad_lines() {
        for quiet in [
            "",
            "   ",
            r#"{"event":"step_update","step_update":{"step_type":"user_input","state":"DONE"}}"#,
            r#"{"event":"step_update","step_update":{"step_type":"checkpoint","state":"DONE"}}"#,
            r#"{"event":"step_update","step_update":{"step_type":"agent_response","state":"DONE","usage":{}}}"#,
            r#"{"event":"step_update","step_update":{"step_type":"agent_response","state":"ACTIVE","text_delta":""}}"#,
            r#"{"event":"step_update","step_update":{"step_type":"tool","state":"DONE","tool_name":"x"}}"#,
            r#"{"event":"brand_new"}"#,
            r#"{"no_event":1}"#,
        ] {
            assert!(
                AntigravityHarness.common_events(quiet).unwrap().is_empty(),
                "{quiet}"
            );
        }
        assert!(AntigravityHarness.common_events("{").is_err());
        // tool_info가 없으면 tool_name으로, 서버 이름은 첫 _까지.
        let line = r#"{"event":"step_update","step_update":{"step_type":"tool","state":"ACTIVE","tool_name":"mcp_lucia_memory_search"}}"#;
        assert_eq!(
            AntigravityHarness.common_events(line).unwrap(),
            [Common::ToolCall {
                name: "mcp__lucia__memory_search".into(),
                input: Value::Null
            }]
        );
    }

    #[test]
    fn capabilities_match_the_measurements() {
        let caps = AntigravityHarness.capabilities();
        assert!(caps.mcp_http_token && caps.session_resume && caps.partial_stream);
        assert!(!caps.builtin_allowlist && !caps.hooks && !caps.cost_report && !caps.budget_flag);
        assert_eq!(caps.system_prompt, SystemPromptVia::InstructionFile);
        assert_eq!(MODELS.len(), 20);
    }
}
