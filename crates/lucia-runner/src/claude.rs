//! `claude -p` 한 번 실행.
//!
//! 입출력은 stream-json이다. 요청은 stdin에 user 메시지 한 줄로 쓰고 닫는다.
//! 자식 띄우기·줄 읽기·마감은 하네스와 상관없는 실행기([`crate::command`])가 한다. 환경 변수를 비우고
//! 허용한 것만 넘기는 것도 거기서 한다.

use std::path::{Path, PathBuf};
use std::time::Duration;

use uuid::Uuid;

pub use crate::command::RunError;
use crate::command::{self, CommandLine};
use crate::stream_json::{self, Event, Init, RunResult};

/// 세션을 새로 열지, 이어 붙일지.
#[derive(Debug, Clone, Copy)]
pub enum SessionMode {
    /// `--session-id <uuid>`
    New(Uuid),
    /// `-r <uuid>`
    Resume(Uuid),
}

/// 자식 프로세스로 넘기는 환경 변수 기본값.
pub const DEFAULT_ENV_PASSTHROUGH: &[&str] = &["HOME", "PATH", "LANG", "USER", "LOGNAME"];

#[derive(Debug, Clone)]
pub struct ClaudeCommand {
    /// 실행 파일. 호스트에서 직접 돌리면 `claude`, 샌드박스면 `sbx`.
    pub program: PathBuf,
    /// claude 인자 앞에 붙는 인자. 샌드박스 실행이면 [`sbx_exec_prefix`]로 만든다.
    pub prefix: Vec<String>,
    /// 호스트 프로세스의 작업 디렉터리. 샌드박스 안 작업 디렉터리는 `prefix`에서 정한다.
    pub cwd: PathBuf,
    pub session: SessionMode,
    pub model: Option<String>,
    /// `--mcp-config`: 파일 경로나 JSON 문자열. 넣으면 `--strict-mcp-config`도 붙는다.
    pub mcp_config: Option<String>,
    /// `--tools`: 내장 도구 목록. `Some(vec![])`이면 내장 도구를 모두 끈다.
    pub tools: Option<Vec<String>>,
    /// `--allowedTools`
    pub allowed_tools: Vec<String>,
    /// `--restricted`: 관리형 설정과 `--settings`만 읽는다. 작업 공간에 심은 프로젝트 설정을 막는다.
    pub restricted: bool,
    /// `--settings`: 파일 경로나 JSON 문자열.
    pub settings: Option<String>,
    /// `--plugin-dir`(여러 개 가능).
    pub plugin_dirs: Vec<String>,
    /// `--permission-prompts`: `host` 또는 `none`.
    pub permission_prompts: Option<String>,
    /// `--permission-prompt-tool`: 권한 확인을 맡길 MCP 도구(`mcp__<서버>__<도구>`).
    pub permission_prompt_tool: Option<String>,
    /// `--setting-sources`. `restricted`와 함께 쓰지 않는다.
    pub setting_sources: Option<String>,
    pub append_system_prompt_file: Option<PathBuf>,
    /// `--append-system-prompt`: 시스템 프롬프트에 덧붙일 글. 데몬이 띄우는 다른 에이전트는 상주 VM을 같이 쓰므로
    /// (마운트는 만들 때만 정한다) 캐릭터를 파일이 아니라 글로 넣는다(결정 0077).
    /// [`Self::append_system_prompt_file`]이 함께 있으면 파일만 넣는다. 둘을 함께 쓸 수 있는지 문서에 없다.
    pub append_system_prompt: Option<String>,
    /// `--effort`: 노력 수준(`claude --help`: low, medium, high, xhigh, max).
    pub effort: Option<String>,
    /// `--include-hook-events`
    pub include_hook_events: bool,
    /// `--include-partial-messages`: 텍스트·도구 입력 델타를 `stream_event`로 받는다.
    pub include_partial_messages: bool,
    pub extra_args: Vec<String>,
    /// 데몬 환경에서 그대로 넘길 변수 이름.
    pub env_passthrough: Vec<String>,
    /// 값을 지정해 넘길 변수. 비밀은 넣지 않는다.
    pub env: Vec<(String, String)>,
    pub timeout: Duration,
    /// 첫 `result`를 받은 뒤 프로세스가 끝나기를 기다리는 시간. 넘으면 기다리기를 그만두고 이 프로세스를 끝낸다
    /// ([`RunOutput::held_open`]). `claude -p`는 뒤로 넘긴 쉘 명령이 끝날 때까지 결과 뒤에도 닫히지 않는다
    /// (공식 문서 headless "Background tasks at exit").
    pub after_result: Duration,
}

impl ClaudeCommand {
    pub fn new(program: impl Into<PathBuf>, cwd: impl Into<PathBuf>, session: SessionMode) -> Self {
        Self {
            program: program.into(),
            prefix: Vec::new(),
            cwd: cwd.into(),
            session,
            model: None,
            mcp_config: None,
            tools: None,
            allowed_tools: Vec::new(),
            restricted: false,
            settings: None,
            plugin_dirs: Vec::new(),
            permission_prompts: None,
            permission_prompt_tool: None,
            setting_sources: None,
            append_system_prompt_file: None,
            append_system_prompt: None,
            effort: None,
            include_hook_events: false,
            include_partial_messages: false,
            extra_args: Vec::new(),
            env_passthrough: DEFAULT_ENV_PASSTHROUGH
                .iter()
                .map(|s| s.to_string())
                .collect(),
            env: Vec::new(),
            timeout: Duration::from_secs(300),
            after_result: Duration::from_secs(30),
        }
    }

    /// 프로그램 이름을 뺀 인자 목록(접두 인자 포함).
    pub fn args(&self) -> Vec<String> {
        let mut args = self.prefix.clone();
        args.extend(
            [
                "-p",
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "--verbose",
            ]
            .iter()
            .map(|s| s.to_string()),
        );
        if self.restricted {
            args.push("--restricted".into());
        }
        if self.include_hook_events {
            args.push("--include-hook-events".into());
        }
        if self.include_partial_messages {
            args.push("--include-partial-messages".into());
        }

        match self.session {
            SessionMode::New(id) => args.extend(["--session-id".into(), id.to_string()]),
            SessionMode::Resume(id) => args.extend(["--resume".into(), id.to_string()]),
        }
        if let Some(model) = &self.model {
            args.extend(["--model".into(), model.clone()]);
        }
        if let Some(config) = &self.mcp_config {
            args.extend([
                "--mcp-config".into(),
                config.clone(),
                "--strict-mcp-config".into(),
            ]);
        }
        if let Some(settings) = &self.settings {
            args.extend(["--settings".into(), settings.clone()]);
        }
        for dir in &self.plugin_dirs {
            args.extend(["--plugin-dir".into(), dir.clone()]);
        }
        if let Some(target) = &self.permission_prompts {
            args.extend(["--permission-prompts".into(), target.clone()]);
        }
        if let Some(tool) = &self.permission_prompt_tool {
            args.extend(["--permission-prompt-tool".into(), tool.clone()]);
        }
        if let Some(tools) = &self.tools {
            args.push("--tools".into());
            args.push(tools.join(","));
        }
        if !self.allowed_tools.is_empty() {
            // 가변 인자 옵션이라 값 하나로 묶어 넘긴다(뒤 인자를 도구 이름으로 먹지 않게).
            args.push("--allowedTools".into());
            args.push(self.allowed_tools.join(","));
        }
        if let Some(sources) = &self.setting_sources {
            args.extend(["--setting-sources".into(), sources.clone()]);
        }
        if let Some(path) = &self.append_system_prompt_file {
            args.extend([
                "--append-system-prompt-file".into(),
                path.display().to_string(),
            ]);
        } else if let Some(text) = &self.append_system_prompt {
            args.extend(["--append-system-prompt".into(), text.clone()]);
        }
        if let Some(effort) = &self.effort {
            args.extend(["--effort".into(), effort.clone()]);
        }
        args.extend(self.extra_args.iter().cloned());
        args
    }

    /// 요청 하나를 보내고 끝날 때까지 기다린다. `record`가 있으면 stdout 원본 줄을 그 파일에 쓴다.
    pub async fn run(&self, prompt: &str, record: Option<&Path>) -> Result<RunOutput, RunError> {
        self.run_streaming(prompt, &[], record, |_| {}).await
    }

    /// 요청 하나를 보낸다. `blocks`는 글 뒤에 붙는 내용 블록(이미지·PDF 등)이다. `on_event`는 이벤트가 올 때마다
    /// 바로 불린다(나눠 보내기, 도구 사용 알림). `stream_event`는 넘기기만 하고 결과에 모아 두지 않는다.
    pub async fn run_streaming(
        &self,
        prompt: &str,
        blocks: &[serde_json::Value],
        record: Option<&Path>,
        on_event: impl FnMut(&Event) + Send,
    ) -> Result<RunOutput, RunError> {
        let line = self.command_line(user_message_line(prompt, blocks));
        let out = command::run_lines(
            &line,
            record,
            stream_json::parse_line,
            |event| matches!(event, Event::Result(_)),
            |event| !matches!(event, Event::StreamEvent(_)),
            on_event,
        )
        .await?;
        Ok(RunOutput {
            events: out.events,
            parse_errors: out.parse_errors,
            exit_code: out.exit_code,
            stderr: out.stderr,
            held_open: out.held_open,
        })
    }

    /// 하네스와 상관없는 실행 명령으로 바꾼다. `stdin`은 표준 입력에 쓸 글(보통 [`user_message_line`]).
    pub fn command_line(&self, stdin: String) -> CommandLine {
        CommandLine {
            program: self.program.clone(),
            args: self.args(),
            cwd: self.cwd.clone(),
            env_passthrough: self.env_passthrough.clone(),
            env: self.env.clone(),
            stdin,
            files: Vec::new(),
            vm: None,
            cleanup: Vec::new(),
            timeout: self.timeout,
            after_result: self.after_result,
        }
    }
}

/// `sbx exec -i [-w 디렉터리] [-e KEY=VALUE]... <샌드박스> claude` 접두 인자.
///
/// 샌드박스 안 claude의 환경 변수는 호스트 환경이 아니라 `-e`로만 넘어간다. 비밀은 넣지 않는다.
pub fn sbx_exec_prefix(
    sandbox: &str,
    workdir: Option<&str>,
    env: &[(String, String)],
) -> Vec<String> {
    let mut prefix = vec!["exec".to_owned(), "-i".to_owned()];
    if let Some(dir) = workdir {
        prefix.extend(["-w".to_owned(), dir.to_owned()]);
    }
    for (key, value) in env {
        prefix.extend(["-e".to_owned(), format!("{key}={value}")]);
    }
    prefix.extend([sandbox.to_owned(), "claude".to_owned()]);
    prefix
}

/// stdin에 쓰는 user 메시지 한 줄(끝에 줄바꿈).
pub fn user_message_line(prompt: &str, blocks: &[serde_json::Value]) -> String {
    let content = if blocks.is_empty() {
        serde_json::Value::String(prompt.to_owned())
    } else {
        let mut all = vec![serde_json::json!({ "type": "text", "text": prompt })];
        all.extend(blocks.iter().cloned());
        serde_json::Value::Array(all)
    };
    let value = serde_json::json!({
        "type": "user",
        "message": { "role": "user", "content": content },
    });
    format!("{value}\n")
}

#[derive(Debug)]
pub struct RunOutput {
    pub events: Vec<Event>,
    pub parse_errors: Vec<String>,
    pub exit_code: Option<i32>,
    pub stderr: String,
    /// 결과를 낸 뒤 [`ClaudeCommand::after_result`] 안에 끝나지 않아 기다리기를 그만두고 끝냈다.
    pub held_open: bool,
}

impl RunOutput {
    pub fn init(&self) -> Option<&Init> {
        self.events.iter().find_map(|e| match e {
            Event::Init(init) => Some(init.as_ref()),
            _ => None,
        })
    }

    pub fn result(&self) -> Option<&RunResult> {
        self.events.iter().rev().find_map(|e| match e {
            Event::Result(result) => Some(result.as_ref()),
            _ => None,
        })
    }

    /// compact 결과(있으면 마지막 것).
    pub fn compact_boundary(&self) -> Option<&stream_json::CompactBoundary> {
        self.events.iter().rev().find_map(|e| match e {
            Event::CompactBoundary(b) => Some(b.as_ref()),
            _ => None,
        })
    }

    /// compact 요약 본문(앞뒤 안내 문구 포함, 있으면 마지막 것).
    pub fn compact_summary(&self) -> Option<&str> {
        self.events.iter().rev().find_map(|e| match e {
            Event::User(raw) => stream_json::compact_summary(raw),
            _ => None,
        })
    }

    /// 이 실행에서 모델이 부른 도구(이름, 입력)(순서대로).
    pub fn tool_calls(&self) -> Vec<(String, serde_json::Value)> {
        self.events
            .iter()
            .filter_map(|e| match e {
                Event::Assistant(raw) => Some(stream_json::tool_calls(raw)),
                _ => None,
            })
            .flatten()
            .collect()
    }

    /// 이 실행에서 모델이 부른 도구 이름(순서대로).
    pub fn tool_uses(&self) -> Vec<&str> {
        self.events
            .iter()
            .filter_map(|e| match e {
                Event::Assistant(raw) => Some(stream_json::tool_uses(raw)),
                _ => None,
            })
            .flatten()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> ClaudeCommand {
        let mut cmd = ClaudeCommand::new("sbx", "/work", SessionMode::New(Uuid::from_u128(1)));
        cmd.prefix = sbx_exec_prefix("lucia", Some("/work"), &[]);
        cmd.model = Some("sonnet".into());
        cmd.tools = Some(Vec::new());
        cmd.extra_args = vec!["--max-budget-usd".into(), "1.00".into()];
        cmd
    }

    /// 새 필드를 비워 두면 인자가 예전과 같다.
    #[test]
    fn args_without_new_fields_are_unchanged() {
        let args = base().args();
        assert_eq!(
            args,
            [
                "exec",
                "-i",
                "-w",
                "/work",
                "lucia",
                "claude",
                "-p",
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "--verbose",
                "--session-id",
                "00000000-0000-0000-0000-000000000001",
                "--model",
                "sonnet",
                "--tools",
                "",
                "--max-budget-usd",
                "1.00",
            ]
        );
    }

    #[test]
    fn append_system_prompt_and_effort_go_before_extra_args() {
        let mut cmd = base();
        cmd.append_system_prompt = Some("캐릭터".into());
        cmd.effort = Some("high".into());
        let args = cmd.args();
        let tail: Vec<&str> = args[args.len() - 6..].iter().map(String::as_str).collect();
        assert_eq!(
            tail,
            [
                "--append-system-prompt",
                "캐릭터",
                "--effort",
                "high",
                "--max-budget-usd",
                "1.00"
            ]
        );
    }

    #[test]
    fn append_system_prompt_file_wins_over_text() {
        let mut cmd = base();
        cmd.append_system_prompt_file = Some(PathBuf::from("/character/character.md"));
        cmd.append_system_prompt = Some("캐릭터".into());
        let args = cmd.args();
        assert!(args.contains(&"--append-system-prompt-file".to_owned()));
        assert!(!args.contains(&"--append-system-prompt".to_owned()));
        assert!(!args.contains(&"캐릭터".to_owned()));
    }

    /// 실행기로 옮긴 뒤에도: stream_event는 on_event에만 넘기고 모으지 않는다, 결과 뒤 닫히지 않으면 끊는다.
    #[tokio::test]
    async fn run_streaming_keeps_its_behaviour() {
        let script = r#"read line; case "$line" in *'"content":"안녕"'*) ;; *) exit 9;; esac
echo '{"type":"system","subtype":"init","session_id":"s"}'
echo '{"type":"stream_event","event":{"type":"message_start"}}'
echo 'not json'
echo '{"type":"result","subtype":"success","is_error":false,"session_id":"s","result":"끝"}'
exec sleep 10"#;
        let mut cmd = ClaudeCommand::new(
            "/bin/sh",
            std::env::temp_dir(),
            SessionMode::New(Uuid::from_u128(2)),
        );
        // 뒤에 붙는 claude 인자는 sh의 위치 인자가 되어 쓰이지 않는다.
        cmd.prefix = vec!["-c".into(), script.into(), "sh".into()];
        cmd.after_result = Duration::from_millis(200);
        let mut seen = Vec::new();
        let out = cmd
            .run_streaming("안녕", &[], None, |e| {
                seen.push(matches!(e, Event::StreamEvent(_)))
            })
            .await
            .unwrap();
        assert_eq!(seen, [false, true, false]);
        assert_eq!(out.events.len(), 2, "stream_event는 모으지 않는다");
        assert_eq!(out.result().and_then(|r| r.result.as_deref()), Some("끝"));
        assert_eq!(out.parse_errors.len(), 1);
        assert!(out.held_open);
    }
}
