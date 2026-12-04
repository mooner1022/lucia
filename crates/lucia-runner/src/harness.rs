//! 하네스 계약(계획서 4.5, 결정 0077).
//!
//! 하네스는 모델을 돌리는 에이전트 CLI다(Claude Code, 나중에 Antigravity CLI·Codex). 하네스 하나가 하는 일은 셋이다.
//!
//! 1. 실행 명령을 만든다([`Harness::command`]: 인자, 환경, 표준 입력, VM에 둘 파일).
//! 2. 출력 한 줄을 공통 이벤트로 바꾼다([`Harness::common_events`]). 데몬은 공통 이벤트만 본다.
//! 3. 능력을 선언한다([`Harness::capabilities`]). 능력이 없으면 데몬이 낮춰 쓴다(계획서 4.5의 표).
//!
//! 보고는 하네스와 상관없이 데몬 MCP의 `report_result`로 받는다. 하네스의 자유 글은 사용자에게 흘리지 않는다.
//! Lucia 자신의 실행은 이 계약을 거치지 않고 [`crate::ClaudeCommand`]를 그대로 쓴다(결정 0077 "실행의 두 길").

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::claude::SessionMode;
use crate::command::{self, CommandLine, LinesOutput, RunError};
use crate::stream_json::ParseError;

mod claude_code;

pub use claude_code::ClaudeCodeHarness;

/// 하네스 종류. 코드에 든 목록이다(사용자가 임의 명령을 고르지 않는다, 결정 0077).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HarnessKind {
    ClaudeCode,
}

impl HarnessKind {
    pub const ALL: &'static [HarnessKind] = &[HarnessKind::ClaudeCode];

    /// 저장소·설정에 쓰는 값.
    pub fn id(self) -> &'static str {
        match self {
            HarnessKind::ClaudeCode => "claude-code",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|k| k.id() == id)
    }

    /// 화면에 보이는 이름.
    pub fn label(self) -> &'static str {
        match self {
            HarnessKind::ClaudeCode => "Claude Code",
        }
    }

    pub fn provider(self) -> Provider {
        match self {
            HarnessKind::ClaudeCode => Provider::Anthropic,
        }
    }

    /// 고를 수 있는 노력 수준(없으면 빈 목록).
    pub fn efforts(self) -> &'static [&'static str] {
        match self {
            // `claude --help`의 --effort.
            HarnessKind::ClaudeCode => &["low", "medium", "high", "xhigh", "max"],
        }
    }

    pub fn adapter(self) -> &'static dyn Harness {
        match self {
            HarnessKind::ClaudeCode => &ClaudeCodeHarness,
        }
    }
}

/// 모델 제공자. 인증(sbx 서비스 시크릿)과 네트워크 허용이 제공자마다 다르다(계획서 4.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Provider {
    Anthropic,
    Google,
    OpenAi,
}

impl Provider {
    pub fn id(self) -> &'static str {
        match self {
            Provider::Anthropic => "anthropic",
            Provider::Google => "google",
            Provider::OpenAi => "openai",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Provider::Anthropic => "Anthropic",
            Provider::Google => "Google",
            Provider::OpenAi => "OpenAI",
        }
    }
}

/// 능력 선언(계획서 4.5의 표). 없는 능력은 데몬이 낮춰 쓴다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capabilities {
    /// 데몬 MCP에 실행별 토큰으로 붙기(Streamable HTTP). 필수다: 없으면 그 하네스는 쓰지 못한다.
    pub mcp_http_token: bool,
    /// 세션 이어 가기. 없으면 매번 새 세션으로 돌리고 대화방 기록의 요약을 요청 앞에 싣는다.
    pub session_resume: bool,
    /// 캐릭터·지침을 넣는 길.
    pub system_prompt: SystemPromptVia,
    /// 내장 도구 허용 목록. 없으면 경계는 VM·네트워크 정책과 데몬 MCP의 범위 확인이다.
    pub builtin_allowlist: bool,
    /// 훅. 없으면 훅에 기대는 승인(결정 0059)을 그 하네스에 열지 않는다.
    pub hooks: bool,
    /// 비용 보고. 없으면 토큰 수로 어림하거나 "모름"으로 남긴다.
    pub cost_report: bool,
    /// 예산 상한 인자. 없으면 데몬이 사용량을 보고 끝낸다.
    pub budget_flag: bool,
    /// 중간 글 흘리기. 없으면 진행 표시 없이 결과만.
    pub partial_stream: bool,
}

/// 시스템 프롬프트에 덧붙이는 길.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemPromptVia {
    /// 실행 인자(Claude Code의 `--append-system-prompt`).
    AppendArg,
    /// 하네스의 지침 파일(읽기 전용으로 둔다).
    InstructionFile,
    /// 요청 앞부분.
    PromptPrefix,
}

/// 공통 이벤트. 데몬은 이것만 본다.
#[derive(Debug, Clone, PartialEq)]
pub enum Common {
    /// 실행 시작(세션, 모델, 하네스 버전).
    Start {
        session: String,
        model: Option<String>,
        version: Option<String>,
    },
    /// 모델의 글(자유 글이라 사용자에게 흘리지 않는다).
    Text(String),
    /// 도구 호출(하네스가 보인 이름 그대로, 예: `mcp__lucia__report_result`).
    ToolCall {
        name: String,
        input: serde_json::Value,
    },
    /// API 요청을 다시 보낸다.
    Retry {
        attempt: u64,
        max_retries: u64,
        status: Option<u64>,
        error: String,
    },
    /// 실행 끝. 한 실행에 하나다(계약 시험).
    End(End),
}

/// 실행 끝 요약.
#[derive(Debug, Clone, PartialEq)]
pub struct End {
    pub outcome: Outcome,
    pub session: Option<String>,
    pub turns: u32,
    pub duration_ms: u64,
    /// 하네스가 보고한 비용(없으면 `None`).
    pub cost_usd: Option<f64>,
    pub usage: TokenUsage,
    /// 끝 글(성공이면 모델의 마지막 글, 실패면 오류 글).
    pub message: Option<String>,
}

/// 토큰 사용량. `input`·`output`·캐시는 실행 전체 합계, `context`는 마지막 턴의 입력(지금 맥락 크기).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TokenUsage {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_creation: u64,
    pub context: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Success,
    Failed(FailKind),
}

/// 실패 갈래. 데몬이 알림·재시도·한도를 이것으로 고른다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailKind {
    /// 로그인이 없거나 만료됐다.
    Auth,
    /// 구독 사용량·속도 한도.
    RateLimit,
    /// 예산 상한에 닿았다.
    Budget,
    Other,
}

/// 하네스와 상관없는 실행 요청. 데몬이 채운다.
#[derive(Debug, Clone)]
pub struct RunSpec {
    /// `Some`이면 `sbx exec -i [-w 디렉터리] [-e K=V].. <샌드박스> <하네스 실행 파일>`로 돈다.
    pub sbx: Option<SbxExec>,
    /// 호스트 프로세스의 작업 디렉터리.
    pub host_cwd: PathBuf,
    pub session: SessionMode,
    pub model: Option<String>,
    /// 노력 수준([`HarnessKind::efforts`] 중 하나).
    pub effort: Option<String>,
    pub mcp: McpEndpoint,
    /// 시스템 프롬프트에 덧붙일 글(캐릭터 + 데몬 지침).
    pub system_append: Option<String>,
    /// 내장 도구(빈 목록 = 모두 끔).
    pub builtin_tools: Vec<String>,
    /// 허용할 데몬 MCP 도구(서버 이름을 붙이기 전 이름, 예: `report_result`).
    pub mcp_tools: Vec<String>,
    /// 훅·plugin을 받는 하네스([`Capabilities::hooks`])만 쓴다. 못 받으면 무시한다.
    pub plugin_dirs: Vec<String>,
    /// 예산 상한. [`Capabilities::budget_flag`]가 없으면 무시한다(데몬이 사용량으로 끝낸다).
    pub budget_usd: Option<f64>,
    pub prompt: String,
    pub timeout: Duration,
    /// 끝 이벤트 뒤 닫히기를 기다리는 시간([`CommandLine::after_result`]).
    pub after_result: Duration,
}

/// 샌드박스 실행(`sbx exec`).
#[derive(Debug, Clone)]
pub struct SbxExec {
    /// sbx 실행 파일.
    pub sbx: PathBuf,
    pub sandbox: String,
    /// VM 안 작업 디렉터리.
    pub workdir: Option<String>,
    /// VM 안 하네스에 `-e`로 넘길 변수. 비밀은 넣지 않는다(실행별 토큰은 실행이 끝나면 거둔다).
    pub env: Vec<(String, String)>,
}

/// 데몬 MCP 서버(Streamable HTTP)와 이 실행의 토큰.
#[derive(Clone, PartialEq, Eq)]
pub struct McpEndpoint {
    /// 하네스 설정에 쓰는 서버 이름(도구 이름 앞에 붙는다).
    pub server: String,
    pub url: String,
    /// 실행별 토큰(`Authorization: Bearer`).
    pub token: String,
}

impl std::fmt::Debug for McpEndpoint {
    // 토큰은 로그에 남기지 않는다.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpEndpoint")
            .field("server", &self.server)
            .field("url", &self.url)
            .field("token", &"<가림>")
            .finish()
    }
}

/// 하네스 어댑터.
pub trait Harness: Send + Sync {
    fn kind(&self) -> HarnessKind;
    fn capabilities(&self) -> Capabilities;
    /// 출력 한 줄 → 공통 이벤트(빈 줄·모르는 줄·진행 이벤트는 빈 목록). 한 줄이 여러 이벤트가 될 수 있다(도구 호출 여럿).
    fn common_events(&self, line: &str) -> Result<Vec<Common>, ParseError>;
    /// 실행 명령(프로그램, 인자, 환경, 표준 입력, VM에 둘 파일).
    fn command(&self, spec: &RunSpec) -> CommandLine;
}

/// 계약을 거쳐 한 번 실행한다. `on_event`는 공통 이벤트가 올 때마다 불린다. `record`가 있으면 stdout 원본 줄을 남긴다.
pub async fn run(
    harness: &dyn Harness,
    spec: &RunSpec,
    record: Option<&Path>,
    on_event: impl FnMut(&Common) + Send,
) -> Result<LinesOutput<Common>, RunError> {
    run_command(harness, &harness.command(spec), record, on_event).await
}

/// 이미 만든 명령으로 실행한다(시험이나 명령을 손본 뒤에).
pub async fn run_command(
    harness: &dyn Harness,
    line: &CommandLine,
    record: Option<&Path>,
    mut on_event: impl FnMut(&Common) + Send,
) -> Result<LinesOutput<Common>, RunError> {
    // 한 줄이 여러 이벤트가 되므로 줄 단위 묶음으로 읽고 뒤에서 편다.
    let out = command::run_lines(
        line,
        record,
        |text| {
            harness
                .common_events(text)
                .map(|events| (!events.is_empty()).then_some(events))
        },
        |events: &Vec<Common>| events.iter().any(|e| matches!(e, Common::End(_))),
        |_| true,
        |events| events.iter().for_each(&mut on_event),
    )
    .await?;
    Ok(LinesOutput {
        events: out.events.into_iter().flatten().collect(),
        parse_errors: out.parse_errors,
        exit_code: out.exit_code,
        stderr: out.stderr,
        held_open: out.held_open,
    })
}

/// 끝 이벤트(있으면 첫 것).
pub fn end_of(events: &[Common]) -> Option<&End> {
    events.iter().find_map(|e| match e {
        Common::End(end) => Some(end),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_round_trip_and_are_unique() {
        let mut ids: Vec<&str> = HarnessKind::ALL.iter().map(|k| k.id()).collect();
        for kind in HarnessKind::ALL {
            assert_eq!(HarnessKind::parse(kind.id()), Some(*kind));
            assert_eq!(kind.adapter().kind(), *kind);
            assert!(!kind.label().is_empty());
        }
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), HarnessKind::ALL.len());
        assert_eq!(HarnessKind::parse("claude"), None);
        assert_eq!(HarnessKind::ClaudeCode.provider().id(), "anthropic");
    }

    #[test]
    fn mcp_token_is_not_in_debug() {
        let mcp = McpEndpoint {
            server: "lucia".into(),
            url: "http://host.docker.internal:47810/mcp".into(),
            token: "tok-secret".into(),
        };
        assert!(!format!("{mcp:?}").contains("tok-secret"));
    }
}
