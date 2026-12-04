//! 실행 백엔드.
//!
//! - 하네스 계약([`harness`]): 하네스 종류·능력 선언·공통 이벤트·하네스와 상관없는 실행 요청. 데몬이 띄우는 다른
//!   에이전트의 실행이 거친다. 어댑터는 Claude Code와 Antigravity CLI다(결정 0077)
//! - 줄 읽는 실행기([`command`]): 자식 띄우기, 표준 입력, 첫 끝 이벤트 뒤 마감, 시간 초과, 기록, VM에 파일 넣기와
//!   끝난 뒤 정리. 하네스와 상관없다
//! - `claude -p` 호출 조합([`claude`]): Lucia 자신의 실행은 지금처럼 이것을 쓴다
//! - stream-json 파서: 테스트는 tools/fake-claude가 기록된 출력을 재생해 한다
//! - sbx 래퍼: 상주 작업 공간, 임시 샌드박스
//!
//! `--bare`는 쓰지 않는다. 훅을 건너뛰고 구독 인증을 읽지 않기 때문이다(docs/PLAN.md §2.2).

pub mod claude;
pub mod command;
pub mod harness;
pub mod report_stream;
pub mod stream_json;

pub use claude::{ClaudeCommand, RunOutput, SessionMode, sbx_exec_prefix};
pub use command::{CommandLine, LinesOutput, RunError, VmFile, VmTarget};
pub use harness::{
    AntigravityHarness, Capabilities, ClaudeCodeHarness, Common, End, FailKind, Harness,
    HarnessKind, McpEndpoint, Outcome, Provider, RunSpec, SbxExec, SystemPromptVia, TokenUsage,
};
pub use stream_json::{ApiRetry, Event, ParseError, RunResult, parse_line};
