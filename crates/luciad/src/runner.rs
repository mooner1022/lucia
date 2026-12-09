//! 실제 에이전트 실행기: 상주 샌드박스에서 `sbx exec … claude -p`(PoC P2·P4에서 정한 조합).
//!
//! 실행마다 MCP 토큰을 발급해 `--mcp-config`에 넣고, 끝나면 회수한다. 그 토큰으로 들어온 보고만
//! 이 실행의 보고로 친다.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lucia_runner::{ClaudeCommand, HarnessKind, RunOutput, SessionMode, sbx_exec_prefix};
use tokio::sync::mpsc;

use crate::agent::{
    AgentRequest, AgentResponse, AgentRunOutcome, AgentRunner, RunEvent, RunProfile, RunUsage,
    SessionStart,
};
use crate::agents::{AgentRun, Isolation};
use crate::mcp::{Report, ReportResult, RunGrants, RunId, RunTokens};

pub const MCP_SERVER_NAME: &str = "lucia";

/// 모든 실행에 여는 내장 도구: 웹 검색(Anthropic 서버가 검색하므로 VM 네트워크 출구가 필요 없다, 결정 0003).
pub const BUILTIN_TOOLS: &[&str] = &["WebSearch"];

/// 사람이 대화 중인 실행에 여는 Claude Code 내장 도구(결정 0059): 쉘과 파일. 상주 VM 안에서 돈다.
/// 어느 실행에 무엇을 열었는지는 환경 변수 `LUCIA_BUILTIN_TOOLS`로 훅(`plugin/hooks/`)에 알린다(훅은 그 이름만
/// 통과시킨다). 웹 페이지 열기(WebFetch)는 열지 않는다: Claude Code 자신의 연결이라 출구 프록시를 타지 않는다.
pub const CHAT_TOOLS: &[&str] = &["Bash", "Read", "Edit", "Write", "Glob", "Grep"];

/// 쉘·파일 도구가 목록에만 있고 닫힌 실행(사람 없는 실행)의 요청 글 끝에 붙이는 한 줄(결정 0004 "정리 실행의 캐시").
pub const CLOSED_NATIVE_NOTE: &str = "(이 실행에는 사람이 없어 쉘·파일 내장 도구(Bash·Read·Edit·Write·Glob·Grep)가 닫혀 있다. 부르면 거절되니 부르지 않는다.)";

/// 상주 VM의 내장 도구에 딸린 것(결정 0059).
pub struct NativeTools {
    /// VM 안의 Bash 환경 파일(`CLAUDE_ENV_FILE`): 통행증이 있으면 쉘 명령을 출구 프록시로 보낸다.
    pub env_file: Option<String>,
    /// 출구 프록시(결정 0058)와 VM에서 본 그 주소. 없으면 쉘은 바깥에 나가지 못한다.
    pub net: Option<(Arc<crate::script::net::ScriptNet>, String)>,
    pub store: Arc<Mutex<lucia_store::Store>>,
}

/// 개발 작업(결정 0020)의 임시 샌드박스에서 여는 내장 도구. 경계는 VM과 네트워크 정책이다.
pub const DEV_TOOLS: &[&str] = &["Bash", "Read", "Edit", "Write", "Glob", "Grep", "WebSearch"];

/// 범위 → 데몬 MCP 도구 이름(서버 이름을 붙이기 전): 도구 선언([`crate::tools::TOOLS`])과 범위로 계산한다
/// (결정 0013). MCP 서버도 같은 계산으로 다시 확인한다. Lucia의 실행과 다른 에이전트의 실행이 함께 쓴다.
pub fn mcp_tool_names(grants: &RunGrants) -> Vec<&'static str> {
    let mut tools: Vec<&'static str> = grants.tool_names().collect();
    // 도구 찾기·부르기(결정 0022): 보고 말고도 쓸 도구가 있는 실행. 찾은 도구는 서버가 실행 범위로 다시 본다.
    // 이름으로 좁힌 실행(꿈의 통합)은 열린 도구만 바로 본다.
    if !grants.narrowed() && grants.tool_names().any(|t| t != "report_result") {
        tools.extend([crate::tools::SEARCH_TOOL, crate::tools::CALL_TOOL]);
    }
    tools
}

/// 데몬 실행에서 허용하는 도구: 실행 종류의 범위로 계산한 이름([`mcp_tool_names`])에 서버 이름을 붙이고 내장 웹
/// 검색을 더한다.
// 실행기는 실행의 범위([`allowed_tools_for`])로 계산한다. 이것은 실행 종류만 보는 시험이 쓴다.
#[cfg_attr(not(test), allow(dead_code))]
pub fn allowed_tools(profile: RunProfile, web_search: bool) -> Vec<String> {
    allowed_tools_for(&profile.grants(), web_search)
}

/// 실행의 범위(`AgentRequest::grants`)로 계산한 허용 도구. Code mode의 실행 도구는 뺀다: 실행기가 끝에 따로 붙인다.
/// 다른 에이전트가 없으면(맡기기 갈래가 없으면) [`allowed_tools`]와 같다.
pub fn allowed_tools_for(grants: &RunGrants, web_search: bool) -> Vec<String> {
    let grants = *grants;
    let mut tools: Vec<String> = mcp_tool_names(&grants)
        .into_iter()
        .filter(|t| crate::tools::spec(t).is_none_or(|s| s.group != crate::tools::Group::Repl))
        .map(|t| format!("mcp__{MCP_SERVER_NAME}__{t}"))
        .collect();
    // 내장 웹 검색은 읽기다. 보고만 하거나 후속 조치만 등록하는 실행에는 주지 않는다.
    if web_search && grants.has_group(crate::tools::Group::Google) {
        tools.extend(BUILTIN_TOOLS.iter().map(|t| (*t).to_owned()));
    }
    tools
}

/// 재개하려던 세션이 VM에 없을 때의 모습(2026-11-16 실측): `result` 한 줄,
/// `subtype=error_during_execution`, `num_turns=0`, stderr에 `No conversation found with session ID`.
pub fn is_missing_session(out: &RunOutput) -> bool {
    out.stderr.contains("No conversation found with session ID")
        && out.result().is_none_or(|r| r.is_error && r.num_turns == 0)
}

/// 실행별 보고함. MCP 서버의 보고를 실행 ID로 나눠 담는다.
#[derive(Clone, Default)]
pub struct ReportInbox(Arc<Mutex<HashMap<RunId, Vec<ReportResult>>>>);

impl ReportInbox {
    /// MCP 서버가 보내는 보고를 받아 담는 작업을 띄운다.
    pub fn spawn_collector(&self, mut rx: mpsc::UnboundedReceiver<Report>) {
        let inbox = self.0.clone();
        tokio::spawn(async move {
            while let Some(report) = rx.recv().await {
                match report.run {
                    Some(run) => inbox
                        .lock()
                        .expect("inbox lock")
                        .entry(run)
                        .or_default()
                        .push(report.result),
                    None => tracing::warn!("실행 ID 없는 보고를 버렸다"),
                }
            }
        });
    }

    pub fn take(&self, run: &RunId) -> Vec<ReportResult> {
        self.0
            .lock()
            .expect("inbox lock")
            .remove(run)
            .unwrap_or_default()
    }
}

pub struct ClaudeAgentRunner {
    pub sbx: PathBuf,
    pub sandbox: String,
    pub workdir: String,
    pub plugin_dir: Option<String>,
    pub character_file: Option<String>,
    /// VM 안에서 본 MCP URL(`http://host.docker.internal:<포트>/mcp`).
    pub mcp_url: String,
    pub tokens: RunTokens,
    pub inbox: ReportInbox,
    pub timeout: Duration,
    /// 작업 세션 실행의 시간 제한(결정 0014: 조사·여러 사이트 확인은 채팅보다 길다).
    pub task_timeout: Duration,
    /// 스스로 만든 작업(조용한 작업, 결정 0078 A2-다)의 실행 한 번의 시간 제한(`sandbox.self_task_timeout_secs`).
    pub self_task_timeout: Duration,
    /// 숙고 턴(결정 0078 A2-라)의 실행 한 번의 시간 제한(`sandbox.ponder_timeout_secs`).
    pub ponder_timeout: Duration,
    /// 내장 웹 검색을 열지(`sandbox.web_search`).
    pub web_search: bool,
    /// 사람이 대화 중인 실행의 시간 제한(결정 0059: 쉘로 하는 긴 일을 끊지 않게 따로 둔다).
    pub chat_timeout: Duration,
    /// 사람이 대화 중인 실행에 내장 도구를 연다(`sandbox.native_tools`). `None`이면 열지 않는다.
    pub native: Option<NativeTools>,
    /// Code mode(결정 0070): 실행 맥락을 적고, 실행이 끝나면 그 실행의 포그라운드 프로그램을 멈춘다.
    pub repl: Option<Arc<crate::repl::Repl>>,
    /// 도는 실행이 어느 샌드박스에 있는지(실행 ID → 샌드박스). 임시 샌드박스에서 도는 실행(결정 0020)을
    /// 멈출 때 그 샌드박스에서 끝내려고 적어 둔다.
    pub running: RunSandboxes,
    /// Antigravity CLI 에이전트가 나눠 쓰는 샌드박스(설정 `[agents] antigravity_sandbox`). 다시 뜰 때 남은 실행
    /// 디렉터리를 정리한다(돌고 있을 때만).
    pub antigravity_sandbox: String,
}

/// 도는 실행의 샌드박스 이름.
pub type RunSandboxes = Arc<Mutex<HashMap<String, String>>>;

/// 첫 시도에서 API 응답 머리를 기다리는 시간(밀리초) [제안]. 공식 문서(env-vars, errors): 설정하지 않으면 직접 API는
/// 180초 + 요청 본문 32KB마다 1초, 설정하면 10초~30분. 긴 생각은 머리 뒤의 본문이라 이 시간과 상관없다.
/// 상주 세션의 큰 요청(그림이 쌓인 수백 KB)도 머리가 늦지 않게 넉넉히 90초로 둔다.
const FIRST_BYTE_TIMEOUT_MS: &str = "90000";
/// 맡긴 작업의 실행에서 MCP 도구 호출 하나가 답할 때까지의 한도(밀리초, 결정 0084). 데몬은 카드의 답을
/// [`crate::asks::wait::CARD_WAIT`]만큼만 기다리므로 그보다 넉넉하면 된다. 실측(2026-12-09, Claude Code 2.1.325): 이 값이
/// 없으면 60초에 "The operation timed out", 있으면 150초 걸린 호출의 결과가 돌아왔고, 소식 없이 300초를 넘기면 끊겼다.
const CARD_WAIT_TOOL_TIMEOUT_MS: &str = "300000";

impl ClaudeAgentRunner {
    /// 이 실행에 내장 도구를 여는가: 사람이 대화 중인 상주 VM의 실행만(결정 0059).
    fn native_for(&self, request: &AgentRequest) -> Option<&NativeTools> {
        self.native
            .as_ref()
            .filter(|_| request.profile == RunProfile::Chat && request.target.is_none())
    }

    /// 이 실행이 도는 샌드박스: 임시 샌드박스를 받았으면 그것, 아니면 상주 샌드박스.
    fn sandbox_for<'a>(&'a self, request: &'a AgentRequest) -> &'a str {
        request
            .target
            .as_ref()
            .map_or(self.sandbox.as_str(), |t| t.sandbox.as_str())
    }

    /// 이 실행의 도구 목록(`--tools`)에 두는 Claude Code 내장 도구. 상주 VM에서 도는 Lucia의 실행은 모두 같다
    /// (결정 0004 "정리 실행의 캐시"): 내장 도구 목록이 다르면 요청의 맨 앞이 달라져, 같은 세션을 이어 쓰는 실행도
    /// 맥락 전체를 캐시 없이 다시 쓴다(2026-12-09 실측: 캐시를 가르는 것은 이 목록이고 데몬 MCP 도구 목록은 아니다).
    /// 부를 수 있는 것은 [`Self::callable_builtin`]이 따로 정한다.
    fn builtin_for(&self, request: &AgentRequest) -> Vec<String> {
        let mut builtin: Vec<String> = if self.web_search {
            BUILTIN_TOOLS.iter().map(|t| (*t).to_owned()).collect()
        } else {
            Vec::new()
        };
        if self.native.is_some() && request.target.is_none() {
            builtin.extend(CHAT_TOOLS.iter().map(|t| (*t).to_owned()));
        }
        builtin
    }

    /// 이 실행이 부를 수 있는 내장 도구(훅에 알리는 이름, 결정 0059): 쉘·파일은 사람이 대화 중인 실행만이다. 다른
    /// 실행에서는 목록에 보여도 허용 목록에 없고(권한 물음이 꺼져 있어 거절된다) 훅도 통과시키지 않는다.
    fn callable_builtin(&self, request: &AgentRequest) -> Vec<String> {
        let mut builtin = self.builtin_for(request);
        if self.native_for(request).is_none() {
            builtin.retain(|t| !CHAT_TOOLS.contains(&t.as_str()));
        }
        builtin
    }

    /// 쉘·파일 도구가 목록에는 있으나 닫힌 실행인가(사람 없는 실행). 요청 글 끝에 [`CLOSED_NATIVE_NOTE`]를 붙인다.
    /// 세션 정리(`/compact`)는 글이 명령이라 붙이지 않는다.
    fn native_closed(&self, request: &AgentRequest) -> bool {
        self.native.is_some()
            && request.target.is_none()
            && self.native_for(request).is_none()
            && request.profile != RunProfile::Compact
    }

    /// claude 실행의 환경 변수. Code mode의 셸·훅도 같은 것으로 돈다(결정 0070).
    fn env_for(
        &self,
        request: &AgentRequest,
        token: &str,
        proxy: Option<&str>,
    ) -> Vec<(String, String)> {
        let native = self.native_for(request);
        let builtin = self.callable_builtin(request);
        let mut env: Vec<(String, String)> = [
            ("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1"),
            // 2분 넘은 MCP 호출이 백그라운드로 넘어가 -p에서 결과를 잃지 않게(문서, PoC P6).
            ("CLAUDE_CODE_MCP_AUTO_BACKGROUND_MS", "0"),
            // 쉘 명령을 뒤로 넘기지 않게(결정 0076). `claude -p`는 뒤로 넘긴 명령이 끝날 때까지(최대 2시간) 결과를
            // 낸 뒤에도 닫히지 않아, 그동안 대화가 "입력 중"으로 막힌다(2026-12-01 운영). 이 값이면 Bash의
            // `run_in_background`가 없어지고, 시간 한도에 닿은 명령은 뒤로 넘어가지 않고 멈춘다(공식 문서 env-vars).
            ("CLAUDE_CODE_DISABLE_BACKGROUND_TASKS", "1"),
            // API가 응답 머리를 주지 않을 때 첫 시도를 기다리는 시간(2026-11-19 실측: 기본으로 186초를 기다린 뒤에야
            // 다시 보냈다). 공식 문서의 CLAUDE_STREAM_FIRST_BYTE_TIMEOUT_MS. 다시 보낼 때의 대기는 Claude Code가 정한다.
            ("CLAUDE_STREAM_FIRST_BYTE_TIMEOUT_MS", FIRST_BYTE_TIMEOUT_MS),
        ]
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .to_vec();
        // 훅이 통과시킬 내장 도구(결정 0059). 훅은 이 값이 없으면 WebSearch만 통과시킨다.
        env.push(("LUCIA_BUILTIN_TOOLS".to_owned(), builtin.join(",")));
        // 맡긴 작업은 도구 호출 안에서 카드의 답을 기다린다(결정 0084). HTTP MCP 요청은 기본 60초에 끊기므로
        // 그 실행에만 한도를 늘린다(공식 문서 MCP_TOOL_TIMEOUT. 소식 없는 호출은 그래도 300초에 끊긴다).
        if request.waits_for_cards() {
            env.push((
                "MCP_TOOL_TIMEOUT".to_owned(),
                CARD_WAIT_TOOL_TIMEOUT_MS.to_owned(),
            ));
        }
        if let Some(native) = native {
            if let Some(file) = &native.env_file {
                env.push(("CLAUDE_ENV_FILE".to_owned(), file.clone()));
            }
            // 훅이 되돌릴 수 없는 쉘 명령의 승인을 데몬에 묻는 창구와, 이 실행의 토큰.
            env.push((
                "LUCIA_APPROVAL_URL".to_owned(),
                format!("{}/approval", self.mcp_url.trim_end_matches("/mcp")),
            ));
            env.push(("LUCIA_RUN_TOKEN".to_owned(), token.to_owned()));
            // 쉘 명령이 쓸 출구 프록시(통행증 포함). 환경 파일이 HTTPS_PROXY로 옮긴다. claude 자신은 쓰지 않는다.
            if let Some(proxy) = proxy {
                env.push(("LUCIA_PROXY".to_owned(), proxy.to_owned()));
            }
        }
        env
    }

    fn command(&self, request: &AgentRequest, token: &str, proxy: Option<&str>) -> ClaudeCommand {
        let mode = match request.session {
            SessionStart::New(id) => SessionMode::New(id),
            SessionStart::Resume(id) => SessionMode::Resume(id),
        };
        let native = self.native_for(request);
        let builtin = self.builtin_for(request);
        let env = self.env_for(request, token, proxy);
        let mut cmd = ClaudeCommand::new(&self.sbx, &self.workdir, mode);
        cmd.prefix = sbx_exec_prefix(&self.sandbox, Some(&self.workdir), &env);
        cmd.model = Some(request.model.clone());
        cmd.mcp_config = Some(
            serde_json::json!({
                "mcpServers": { MCP_SERVER_NAME: {
                    "type": "http",
                    "url": self.mcp_url,
                    "headers": { "Authorization": format!("Bearer {token}") },
                }}
            })
            .to_string(),
        );
        cmd.restricted = true;
        cmd.tools = Some(builtin);
        cmd.allowed_tools = allowed_tools_for(&request.grants(), self.web_search);
        // Code mode 세션의 대화(결정 0070): 실행 도구와 이어 기다리기. 세션 정리는 목록만 같고 허용하지 않는다.
        if request.grants().has_group(crate::tools::Group::Repl) && !request.grants().list_only() {
            for t in [crate::repl::TOOL, crate::repl::WAIT_TOOL] {
                cmd.allowed_tools
                    .push(format!("mcp__{MCP_SERVER_NAME}__{t}"));
            }
        }
        if native.is_some() {
            cmd.allowed_tools
                .extend(CHAT_TOOLS.iter().map(|t| (*t).to_owned()));
        }
        cmd.permission_prompts = Some("none".into());
        cmd.plugin_dirs = self.plugin_dir.iter().cloned().collect();
        cmd.append_system_prompt_file = self.character_file.as_ref().map(PathBuf::from);
        // 개발 작업(결정 0020): 임시 샌드박스에서, 코드 도구를 열고, 상주 샌드박스의 plugin·캐릭터 마운트는 없다.
        if let Some(target) = &request.target {
            cmd.prefix = sbx_exec_prefix(&target.sandbox, Some(&target.workdir), &env);
            cmd.cwd = PathBuf::from(&self.workdir);
            cmd.plugin_dirs = Vec::new();
            cmd.append_system_prompt_file = None;
            if request.profile == RunProfile::Dev {
                cmd.tools = Some(DEV_TOOLS.iter().map(|t| (*t).to_owned()).collect());
                cmd.allowed_tools
                    .extend(DEV_TOOLS.iter().map(|t| (*t).to_owned()));
            }
        }
        if let Some(budget) = request.budget_usd {
            cmd.extra_args
                .extend(["--max-budget-usd".to_owned(), format!("{budget:.2}")]);
        }
        cmd.timeout = match request.profile {
            RunProfile::Task | RunProfile::Dev => self.task_timeout,
            // 스스로 만든 작업(사람 없이 시작한 작업)은 짧게 둔다(결정 0078 A2-다).
            RunProfile::TaskLimited => self.self_task_timeout,
            // 숙고는 짧은 한 턴이다(긴 일은 조용한 작업으로 넘긴다, 결정 0078 A2-라).
            RunProfile::Ponder => self.ponder_timeout,
            // 사람이 보고 있는 대화는 길게 둔다(멈추려면 "그만", 결정 0051). 정기 실행은 예전 상한 그대로다:
            // 멈춘 브리핑이 줄을 오래 막지 않게.
            RunProfile::Chat => self.chat_timeout,
            _ => self.timeout,
        };
        cmd
    }
}

/// stream-json 결과를 사용량과 오류 사유로 바꾼다.
pub fn summarize(out: &RunOutput) -> (RunUsage, Option<String>) {
    let Some(r) = out.result() else {
        let stderr: String = out.stderr.lines().take(3).collect::<Vec<_>>().join(" | ");
        return (
            RunUsage::default(),
            Some(format!(
                "결과 이벤트 없이 끝났다(종료 코드 {:?}): {stderr}",
                out.exit_code
            )),
        );
    };
    let usage = RunUsage {
        model: out.init().and_then(|i| i.model.clone()),
        input_tokens: r.usage.input_tokens,
        output_tokens: r.usage.output_tokens,
        cache_read_tokens: r.usage.cache_read_input_tokens,
        cache_creation_tokens: r.usage.cache_creation_input_tokens,
        context_tokens: r.context_tokens(),
        cost_usd: r.total_cost_usd.unwrap_or(0.0),
        duration_ms: r.duration_ms,
        num_turns: r.num_turns,
    };
    // 로그인 오류는 subtype=success에 is_error=true로 온다(PoC P1). is_error를 먼저 본다.
    let error = r.is_error.then(|| {
        format!(
            "{} / {}: {}",
            r.subtype,
            r.terminal_reason.as_deref().unwrap_or("?"),
            r.result.as_deref().unwrap_or("")
        )
    });
    (usage, error)
}

impl AgentRunner for ClaudeAgentRunner {
    async fn kill_orphans(&self) {
        self.kill_leftovers().await;
    }

    async fn stop(&self, run_id: &str) -> bool {
        // 그 실행의 Code mode 프로그램도 멈춘다(결정 0070). 뒤로 넘긴 것은 그대로 돈다.
        if let Some(repl) = &self.repl {
            repl.stop_run(run_id);
        }
        // 그 실행이 도는 샌드박스에서 끝낸다(임시 샌드박스의 실행을 상주 샌드박스에서 찾지 않게).
        let sandbox = self
            .running
            .lock()
            .expect("running lock")
            .get(run_id)
            .cloned()
            .unwrap_or_else(|| self.sandbox.clone());
        let Some(token) = self.tokens.token_of(run_id) else {
            return false;
        };
        if sandbox == self.antigravity_sandbox {
            // Antigravity CLI는 명령줄에 토큰이 없다. 실행 디렉터리를 cwd로 둔 프로세스를 끝내고 디렉터리를 지운다
            // (나눠 쓰기만 되므로 실행 디렉터리는 늘 `/tmp/lucia-run-<id>`다). 실행 쪽 정리가 한 번 더 돌아도 괜찮다.
            let dir =
                lucia_runner::harness::antigravity::run_dir(crate::agents::SHARED_WORKDIR, run_id);
            return self.agy_cleanup(&sandbox, &[dir]).await;
        }
        self.kill_in_vm(&sandbox, &token).await == "끝냄"
    }

    async fn run(&self, request: AgentRequest) -> AgentResponse {
        let run = RunId(request.run_id.clone());
        let token = self.tokens.issue_with(run.clone(), request.grants());
        let sandbox = self.sandbox_for(&request).to_owned();
        self.running
            .lock()
            .expect("running lock")
            .insert(request.run_id.clone(), sandbox.clone());
        // 쉘의 인터넷 통행증(결정 0058·0059): 내장 도구를 여는 실행에만, 나가는 글 검사가 "막기"가 아닐 때
        // (프록시는 TLS 안을 보지 못한다). 실행이 끝나면 거두고 열린 연결도 끊는다.
        let pass = self.native_for(&request).and_then(|native| {
            let (net, daemon) = native.net.as_ref()?;
            let blocked = native
                .store
                .lock()
                .map_or(true, |store| crate::leak::blocking(&store));
            (!blocked).then(|| (net.issue(), daemon.clone()))
        });
        let proxy = pass.as_ref().map(|(p, daemon)| p.proxy_url(daemon));
        let mut cmd = self.command(&request, &token, proxy.as_deref());
        // Code mode 세션의 대화(결정 0070): 프로그램의 셸·훅이 이 실행과 같은 환경으로 돌게 맥락을 적는다.
        let code_mode =
            request.grants().has_group(crate::tools::Group::Repl) && !request.grants().list_only();
        if let (Some(repl), true) = (&self.repl, code_mode) {
            repl.register_run(
                &request.run_id,
                crate::repl::RunContext {
                    sandbox: self.sandbox.clone(),
                    workdir: self.workdir.clone(),
                    plugin_dir: self.plugin_dir.clone(),
                    env: self.env_for(&request, &token, proxy.as_deref()),
                    events: request.events.clone(),
                    session: request.session.id().to_string(),
                    native: self.native_for(&request).is_some(),
                },
            );
        }
        // 받을 곳이 있으면(채팅) 부분 메시지를 켜서 report_result의 summary를 받는 대로 넘긴다(결정 0005).
        cmd.include_partial_messages = request.events.is_some();
        let sink = request.events.clone();
        let mut report = lucia_runner::report_stream::ReportStream::new(
            &format!("mcp__{MCP_SERVER_NAME}__report_result"),
            "summary",
        );
        // 개발용: stdout 원본을 기록한다(픽스처 만들기). 운영 데몬에서는 설정하지 않는다.
        let record = std::env::var_os("LUCIA_RECORD_DIR")
            .map(|d| PathBuf::from(d).join(format!("{}.jsonl", request.run_id)));
        let prompt = if self.native_closed(&request) {
            format!("{}\n\n{CLOSED_NATIVE_NOTE}", request.prompt)
        } else {
            request.prompt.clone()
        };
        let result = cmd
            .run_streaming(&prompt, &request.blocks, record.as_deref(), |event| {
                // API 다시 보내기는 받을 곳이 없어도(브리핑·루틴) 로그에 남긴다.
                if let lucia_runner::Event::ApiRetry(r) = event {
                    tracing::warn!(
                        run = %request.run_id,
                        attempt = r.attempt,
                        max = r.max_retries,
                        status = ?r.status,
                        waited_ms = ?r.waited_ms,
                        error = %r.error,
                        "모델 API 요청을 다시 보낸다"
                    );
                }
                let Some(sink) = &sink else { return };
                match event {
                    lucia_runner::Event::ApiRetry(r) => {
                        let _ = sink.send(RunEvent::Retrying {
                            attempt: r.attempt,
                            max_retries: r.max_retries,
                            waited_ms: r.waited_ms,
                            error: r.error.clone(),
                        });
                    }
                    lucia_runner::Event::StreamEvent(ev) => {
                        if let Some(so_far) = report.feed(ev) {
                            let _ = sink.send(RunEvent::ReportSoFar(so_far));
                        }
                    }
                    lucia_runner::Event::Assistant(raw) => {
                        for (name, input) in lucia_runner::stream_json::tool_calls(raw) {
                            let _ = sink.send(RunEvent::ToolUse { name, input });
                        }
                    }
                    _ => {}
                }
            })
            .await;
        // 프로그램 안에서 한 호출은 stream-json에 없다: 가져와 이 실행의 도구 호출에 더한다(결정 0070).
        let inner = match (&self.repl, code_mode) {
            (Some(repl), true) => {
                let calls = repl.take_inner_calls(&request.run_id);
                repl.end_run(&request.run_id);
                calls
            }
            _ => Vec::new(),
        };
        // 결과를 낸 뒤에도 닫히지 않은 실행(결정 0076): 호스트의 sbx exec는 끝냈지만 VM 안의 claude와 그것이
        // 띄운 명령은 남는다. 실행별 토큰으로 골라 끝낸다. 결과는 이미 받았으므로 실행은 보통대로 닫는다.
        if let Ok(out) = &result
            && out.held_open
        {
            let cleanup = self.kill_in_vm(&sandbox, &token).await;
            tracing::warn!(run = %request.run_id, %cleanup, "결과를 낸 뒤에도 실행이 닫히지 않아 끝냈다");
        }
        self.tokens.revoke(&token);
        // 쉘이 나간 곳을 활동 기록에 남기고 통행증을 거둔다.
        if let (Some((pass, _)), Some(native)) = (pass, self.native.as_ref()) {
            let (hosts, blocked) = (pass.hosts(), pass.blocked());
            drop(pass);
            if (!hosts.is_empty() || !blocked.is_empty())
                && let Ok(store) = native.store.lock()
            {
                let mut text = format!(
                    "쉘이 나간 곳: {}",
                    if hosts.is_empty() {
                        "없음".to_owned()
                    } else {
                        hosts.join(", ").chars().take(300).collect()
                    }
                );
                if !blocked.is_empty() {
                    text.push_str(&format!(
                        " · 막은 연결 {}개({})",
                        blocked.len(),
                        blocked[0].chars().take(80).collect::<String>()
                    ));
                }
                let _ = store.add_activity(
                    "shell_net",
                    &crate::mask::global().mask(&text),
                    Some(&request.run_id),
                    chrono::Utc::now(),
                );
            }
        }
        self.running
            .lock()
            .expect("running lock")
            .remove(&request.run_id);
        let reports = self.inbox.take(&run);
        match result {
            Ok(out) => {
                let (usage, mut error) = summarize(&out);
                let session_missing = is_missing_session(&out);
                if session_missing {
                    error = Some("재개할 세션이 VM에 없다(No conversation found)".into());
                }
                if !out.parse_errors.is_empty() {
                    tracing::warn!(count = out.parse_errors.len(), "stream-json 파싱 오류");
                }
                let compaction = out.compact_boundary().map(|b| crate::agent::Compaction {
                    pre_tokens: b.pre_tokens,
                    post_tokens: b.post_tokens,
                    summary: out.compact_summary().map(str::to_owned),
                });
                let mut tool_calls = out.tool_calls();
                // 보고를 여러 번 했으면 하나로 합친다(모델의 실수를 실패로 만들지 않는다).
                let given = reports.len();
                let reports = crate::agent::merge_reports(reports, &tool_calls);
                tool_calls.extend(inner);
                if given > 1 {
                    tracing::warn!(run = %request.run_id, given, "보고가 여러 번 와서 첫 보고를 기준으로 합쳤다");
                }
                AgentResponse {
                    reports,
                    usage,
                    error,
                    session_missing,
                    compaction,
                    tool_calls,
                }
            }
            Err(err) => {
                // 호스트의 sbx exec를 끝내도 VM 안 claude는 끝까지 돈다(2026-11-16 실측: 시간 초과 7초 뒤까지
                // 실행해 토큰을 쓰고 세션에 턴을 남겼다). 실행마다 다른 토큰이 명령줄에 있으므로 그것으로 골라 끝낸다.
                let cleanup = if matches!(err, lucia_runner::RunError::Timeout(_)) {
                    self.kill_in_vm(&sandbox, &token).await
                } else {
                    "정리 안 함".into()
                };
                AgentResponse {
                    reports: crate::agent::merge_reports(reports, &[]),
                    usage: RunUsage::default(),
                    error: Some(format!("실행 실패: {err} (VM 안 프로세스: {cleanup})")),
                    session_missing: false,
                    compaction: None,
                    tool_calls: Vec::new(),
                }
            }
        }
    }

    /// 다른 에이전트의 실행(결정 0077 단계 1). Lucia의 [`Self::run`]과 달리 하네스 계약을 거친다: 그 에이전트의 하네스
    /// 어댑터가 명령을 만들고, 데몬은 공통 이벤트로 사용량·실패 갈래·하네스 버전을 읽는다. 보고는 같은 보고함으로 받는다.
    ///
    /// 범위는 부른 쪽의 범위와 에이전트 상한의 교집합이다(부른 쪽이 넓게 줘도 상한을 넘지 않는다). 토큰은 이 실행과
    /// 에이전트에 묶이고 끝나면 거둔다.
    ///
    /// VM 안에서 끝내기: Claude Code는 [`kill_tree_script`]가 명령줄의 `Bearer <토큰>`으로 프로세스를 고른다
    /// (`--mcp-config` 인자에 토큰이 있다). Antigravity CLI는 설정 파일로만 MCP를 받아 명령줄에 토큰이 없으므로 실행
    /// 디렉터리(cwd)로 고른다: 하네스 어댑터가 단 정리를 `run_lines`가 늘 돌리고, 멈추기·다시 뜰 때는
    /// [`Self::agy_cleanup`]이 같은 정리를 돌린다(결정 0077 단계 4).
    async fn run_agent(&self, request: AgentRequest, agent: Arc<AgentRun>) -> AgentRunOutcome {
        use lucia_runner::harness::{self, Common};
        let run = RunId(request.run_id.clone());
        let grants = request.grants().intersect(&agent.cap.policy);
        let token = self.tokens.issue_for(run.clone(), grants, &agent.id);
        self.running
            .lock()
            .expect("running lock")
            .insert(request.run_id.clone(), agent.sandbox.clone());
        if !request.blocks.is_empty() {
            // 다른 에이전트에게 파일은 파일 id로 간다(단계 3). 내용 블록은 넘기지 않는다.
            tracing::warn!(
                run = %request.run_id,
                agent = %agent.id,
                blocks = request.blocks.len(),
                "다른 에이전트의 실행에는 내용 블록을 넘기지 않아 버렸다"
            );
        }
        let spec = self.agent_spec(&request, &agent, &grants, &token);
        // 개발용: stdout 원본을 기록한다(픽스처 만들기). 운영 데몬에서는 설정하지 않는다.
        let record = std::env::var_os("LUCIA_RECORD_DIR")
            .map(|d| PathBuf::from(d).join(format!("{}.jsonl", request.run_id)));
        let result = harness::run(agent.harness.adapter(), &spec, record.as_deref(), |event| {
            if let Common::Retry {
                attempt,
                max_retries,
                status,
                error,
            } = event
            {
                tracing::warn!(
                    run = %request.run_id,
                    agent = %agent.id,
                    attempt,
                    max = max_retries,
                    status = ?status,
                    %error,
                    "모델 API 요청을 다시 보낸다"
                );
            }
        })
        .await;
        // 결과를 낸 뒤에도 닫히지 않았거나 시간을 넘겼으면 VM 안의 하네스를 끝낸다(결정 0076, 2026-11-16 실측).
        //
        // Antigravity CLI는 MCP 토큰을 실행 디렉터리의 설정 파일로 받아 명령줄에 토큰이 없다. 그래서 토큰으로 찾는
        // [`Self::kill_in_vm`]은 부르지 않는다. 대신 하네스 어댑터가 명령에 정리(`CommandLine::cleanup`: 실행 디렉터리를
        // cwd로 둔 프로세스를 끝내고 디렉터리를 지운다)를 달고, `lucia_runner::command::run_lines`가 실행이 어떻게
        // 끝나든(성공, 실패, 시간 초과, 결과 뒤 닫히지 않음 = held_open, 이 future를 버림) 그것을 돌린다. 토큰이 든
        // 설정 파일도 그때 같이 지워진다.
        let by_token = match agent.harness {
            HarnessKind::ClaudeCode => true,
            HarnessKind::Antigravity => false,
        };
        let cleanup = if by_token {
            match &result {
                Ok(out) if out.held_open => {
                    let cleanup = self.kill_in_vm(&agent.sandbox, &token).await;
                    tracing::warn!(run = %request.run_id, agent = %agent.id, %cleanup, "결과를 낸 뒤에도 실행이 닫히지 않아 끝냈다");
                    None
                }
                Err(lucia_runner::RunError::Timeout(_)) => {
                    Some(self.kill_in_vm(&agent.sandbox, &token).await)
                }
                Err(_) => Some("정리 안 함".to_owned()),
                Ok(_) => None,
            }
        } else {
            match &result {
                Ok(out) => {
                    if out.held_open {
                        tracing::warn!(run = %request.run_id, agent = %agent.id, "결과를 낸 뒤에도 실행이 닫히지 않아 실행 디렉터리 정리로 끝냈다");
                    }
                    None
                }
                Err(_) => Some("실행 디렉터리 정리로 끝냄".to_owned()),
            }
        };
        self.tokens.revoke(&token);
        self.running
            .lock()
            .expect("running lock")
            .remove(&request.run_id);
        let reports = self.inbox.take(&run);
        match result {
            Ok(out) => {
                if !out.parse_errors.is_empty() {
                    tracing::warn!(agent = %agent.id, count = out.parse_errors.len(), "하네스 출력 파싱 오류");
                }
                // 비용을 보고하지 않는 하네스는 토큰 수로 어림한다(`agents::price`, 구독이라 실제 청구는 없다).
                let estimate = (!agent.harness.adapter().capabilities().cost_report)
                    .then(|| agent.model.as_deref());
                agent_outcome(&out, reports, estimate)
            }
            Err(err) => {
                let mut outcome = AgentRunOutcome::error(&format!(
                    "실행 실패: {err} (VM 안 프로세스: {})",
                    cleanup.unwrap_or_default()
                ));
                outcome.response.reports = crate::agent::merge_reports(reports, &[]);
                outcome
            }
        }
    }
}

// 다른 에이전트의 실행은 단계 3(맡기기)부터 엔진이 부른다. 지금은 시험만 부른다.
#[cfg_attr(not(test), allow(dead_code))]
impl ClaudeAgentRunner {
    /// 다른 에이전트의 실행 요청(하네스와 상관없다). `grants`는 이미 상한과 겹친 범위다.
    fn agent_spec(
        &self,
        request: &AgentRequest,
        agent: &AgentRun,
        grants: &RunGrants,
        token: &str,
    ) -> lucia_runner::RunSpec {
        let builtin: Vec<String> = if agent.cap.web_search && self.web_search {
            BUILTIN_TOOLS.iter().map(|t| (*t).to_owned()).collect()
        } else {
            Vec::new()
        };
        // 상주 VM을 같이 쓰면 상주의 plugin(훅)이 같이 지킨다. 훅은 `LUCIA_BUILTIN_TOOLS`에 적은 내장 도구만 통과시킨다.
        // 훅·plugin은 Claude Code의 것이다: Antigravity CLI는 훅이 없고, 내장 도구는 어댑터가 설정(deny)으로 막는다.
        let (env, plugin_dirs) = match agent.harness {
            HarnessKind::ClaudeCode => {
                let shared_resident =
                    agent.isolation == Isolation::Shared && agent.sandbox == self.sandbox;
                (
                    vec![("LUCIA_BUILTIN_TOOLS".to_owned(), builtin.join(","))],
                    if shared_resident {
                        self.plugin_dir.iter().cloned().collect()
                    } else {
                        Vec::new()
                    },
                )
            }
            HarnessKind::Antigravity => (Vec::new(), Vec::new()),
        };
        lucia_runner::RunSpec {
            // Antigravity CLI는 이 id로 VM 안 실행 디렉터리(`<workdir>/lucia-run-<id>`)를 만든다.
            run_id: request.run_id.clone(),
            sbx: Some(lucia_runner::SbxExec {
                sbx: self.sbx.clone(),
                sandbox: agent.sandbox.clone(),
                workdir: Some(agent.workdir.clone()),
                env,
            }),
            host_cwd: PathBuf::from(&self.workdir),
            session: match request.session {
                SessionStart::New(id) => SessionMode::New(id),
                SessionStart::Resume(id) => SessionMode::Resume(id),
            },
            model: agent.model.clone(),
            effort: agent.effort.clone(),
            mcp: lucia_runner::McpEndpoint {
                server: MCP_SERVER_NAME.to_owned(),
                url: self.mcp_url.clone(),
                token: token.to_owned(),
            },
            // 정체성 줄 + 캐릭터 + 함께 일하는 규칙(결정 0077 단계 3). 방의 차례도 인사 한 번도 같은 글을 받는다.
            system_append: Some(crate::agents::prompt::system_append(agent)),
            builtin_tools: builtin,
            mcp_tools: mcp_tool_names(grants)
                .into_iter()
                .map(str::to_owned)
                .collect(),
            plugin_dirs,
            budget_usd: request.budget_usd.or(agent.budget_usd),
            prompt: request.prompt.clone(),
            timeout: agent.run_timeout.unwrap_or(self.task_timeout),
            after_result: Duration::from_secs(30),
        }
    }
}

/// 실패 갈래의 이름(오류 글 앞머리).
#[cfg_attr(not(test), allow(dead_code))]
fn fail_label(kind: lucia_runner::FailKind) -> &'static str {
    use lucia_runner::FailKind::*;
    match kind {
        Auth => "인증",
        RateLimit => "속도 제한",
        Budget => "예산",
        SessionMissing => "이어 갈 대화 없음",
        Other => "그 밖",
    }
}

/// 공통 이벤트 → 다른 에이전트의 실행 결과. 보고는 보고함에서 꺼낸 것이고, 도구 호출 순서로 합친다.
///
/// `estimate`가 `Some(모델)`이면(비용을 보고하지 않는 하네스) 하네스가 비용을 주지 않았을 때 토큰 수로 어림한다
/// ([`crate::agents::price`]). 모델이 `None`이면 하네스가 알린 모델 이름으로 어림한다.
#[cfg_attr(not(test), allow(dead_code))]
fn agent_outcome(
    out: &lucia_runner::LinesOutput<lucia_runner::Common>,
    reports: Vec<ReportResult>,
    estimate: Option<Option<&str>>,
) -> AgentRunOutcome {
    use lucia_runner::{Common, Outcome};
    let start = out.events.iter().find_map(|e| match e {
        Common::Start {
            session,
            model,
            version,
        } => Some((session, model, version)),
        _ => None,
    });
    let end = lucia_runner::harness::end_of(&out.events);
    let tool_calls: Vec<(String, serde_json::Value)> = out
        .events
        .iter()
        .filter_map(|e| match e {
            Common::ToolCall { name, input } => Some((name.clone(), input.clone())),
            _ => None,
        })
        .collect();
    let usage = end.map_or_else(RunUsage::default, |end| {
        let mut usage = RunUsage {
            model: start.and_then(|(_, model, _)| model.clone()),
            input_tokens: end.usage.input,
            output_tokens: end.usage.output,
            cache_read_tokens: end.usage.cache_read,
            cache_creation_tokens: end.usage.cache_creation,
            context_tokens: end.usage.context,
            cost_usd: end.cost_usd.unwrap_or(0.0),
            duration_ms: end.duration_ms,
            num_turns: end.turns,
        };
        if let (None, Some(model)) = (end.cost_usd, estimate) {
            // 원장은 비용을 세션 누적값의 차이로 센다(결정 0004, `session_cost_delta`). 그래서 어림도 끝 이벤트의
            // 사용량(Antigravity는 대화 누적)으로 해서 누적 비용을 만든다.
            usage.cost_usd = crate::agents::price::estimate_usd(model, &usage);
        }
        // 토큰은 이번 실행 몫으로 적는다. 단계별 사용량을 알리는 하네스(Antigravity)는 끝 이벤트의 값이 대화 누적이라
        // 단계의 값을 더한다.
        if let Some(step) = lucia_runner::harness::step_tokens(&out.events) {
            usage.input_tokens = step.input;
            usage.output_tokens = step.output;
            usage.cache_read_tokens = step.cache_read;
            usage.cache_creation_tokens = step.cache_creation;
            usage.context_tokens = step.context;
        }
        usage
    });
    let fail = end.and_then(|end| match end.outcome {
        Outcome::Failed(kind) => Some(kind),
        Outcome::Success => None,
    });
    // Claude Code는 stderr로(끝 이벤트는 그 밖의 실패), 다른 하네스는 어댑터가 정한 실패 갈래로 안다.
    let session_missing = out.stderr.contains("No conversation found with session ID")
        || fail == Some(lucia_runner::FailKind::SessionMissing);
    let error = if session_missing {
        Some("재개할 세션이 VM에 없다(No conversation found)".to_owned())
    } else {
        match (end, fail) {
            (Some(end), Some(kind)) => Some(format!(
                "{}: {}",
                fail_label(kind),
                end.message.as_deref().unwrap_or("")
            )),
            (Some(_), None) => None,
            (None, _) => {
                let stderr: String = out.stderr.lines().take(3).collect::<Vec<_>>().join(" | ");
                Some(format!(
                    "끝 이벤트 없이 끝났다(종료 코드 {:?}): {stderr}",
                    out.exit_code
                ))
            }
        }
    };
    let given = reports.len();
    let reports = crate::agent::merge_reports(reports, &tool_calls);
    if given > 1 {
        tracing::warn!(
            given,
            "다른 에이전트의 보고가 여러 번 와서 첫 보고를 기준으로 합쳤다"
        );
    }
    AgentRunOutcome {
        response: AgentResponse {
            reports,
            usage,
            error,
            session_missing,
            compaction: None,
            tool_calls,
        },
        fail,
        harness_version: start.and_then(|(_, _, version)| version.clone()),
        session: end
            .and_then(|end| end.session.clone())
            .or_else(|| start.map(|(session, _, _)| session.clone())),
    }
}

impl ClaudeAgentRunner {
    /// 다시 뜰 때: VM에 남은 예전 실행을 모두 끝낸다(결정 0050). 호스트의 `sbx exec`가 죽어도 VM 안의 claude는
    /// 끝까지 돌아 세션에 턴을 남긴다. 데몬이 띄운 실행은 명령줄에 실행별 토큰(16진수 64자)이 있다.
    async fn kill_leftovers(&self) {
        self.kill_leftovers_in(&self.sandbox).await;
        // 다른 에이전트의 자기 샌드박스(결정 0077 단계 2): 도는 것만 본다(멈춘 것을 깨우지 않는다).
        let listed = tokio::time::timeout(
            std::time::Duration::from_secs(30),
            tokio::process::Command::new(&self.sbx)
                .args(["ls", "--json"])
                .kill_on_drop(true)
                .output(),
        )
        .await;
        if let Ok(Ok(o)) = listed
            && o.status.success()
        {
            let json = String::from_utf8_lossy(&o.stdout);
            for name in crate::agents::sandbox::running_agent_sandboxes(&json) {
                self.kill_leftovers_in(&name).await;
            }
            // Antigravity CLI의 샌드박스(결정 0077 단계 4): 도는 것만 본다(멈춘 것을 깨우지 않는다). 명령줄에 토큰이
            // 없으므로 남은 실행 디렉터리(`/tmp/lucia-run-*`)로 찾아 끝내고 지운다(토큰이 든 설정 파일도 함께).
            if crate::agents::sandbox::parse_ls_json(&json)
                .iter()
                .any(|s| s.running && s.name == self.antigravity_sandbox)
            {
                let pattern = format!(
                    "{}/{}*",
                    crate::agents::SHARED_WORKDIR,
                    lucia_runner::harness::antigravity::RUN_DIR_PREFIX
                );
                if self
                    .agy_cleanup(&self.antigravity_sandbox, &[pattern])
                    .await
                {
                    tracing::info!(sandbox = %self.antigravity_sandbox, "앞선 데몬이 남긴 Antigravity 실행 디렉터리를 정리했다");
                }
            }
        }
    }

    /// Antigravity CLI의 실행 디렉터리 정리(`lucia_runner::harness::antigravity::cleanup_script`)를 VM에서 돌린다.
    /// 정리 스크립트가 끝까지 돌았으면 `true`.
    async fn agy_cleanup(&self, sandbox: &str, dirs: &[String]) -> bool {
        let script = lucia_runner::harness::antigravity::cleanup_script(dirs);
        let output = tokio::time::timeout(
            std::time::Duration::from_secs(30),
            tokio::process::Command::new(&self.sbx)
                .args(["exec", sandbox, "sh", "-c", &script])
                .kill_on_drop(true)
                .output(),
        )
        .await;
        match output {
            Ok(Ok(o)) if o.status.success() => true,
            Ok(Ok(o)) => {
                tracing::warn!(sandbox, status = %o.status, "Antigravity 실행 디렉터리 정리가 실패했다");
                false
            }
            Ok(Err(err)) => {
                tracing::warn!(%err, sandbox, "Antigravity 실행 디렉터리 정리를 띄우지 못했다");
                false
            }
            Err(_) => {
                tracing::warn!(
                    sandbox,
                    "Antigravity 실행 디렉터리 정리가 시간 안에 끝나지 않았다"
                );
                false
            }
        }
    }

    async fn kill_leftovers_in(&self, sandbox: &str) {
        let output = tokio::time::timeout(
            std::time::Duration::from_secs(30),
            tokio::process::Command::new(&self.sbx)
                .args(["exec", sandbox, "pkill", "-f", "--", "Bearer [0-9a-f]{64}"])
                .kill_on_drop(true)
                .output(),
        )
        .await;
        match output {
            Ok(Ok(o)) if o.status.code() == Some(0) => {
                tracing::warn!(sandbox, "앞선 데몬이 남긴 실행을 VM에서 끝냈다");
            }
            Ok(Ok(_)) => {}
            Ok(Err(err)) => tracing::warn!(%err, sandbox, "남은 실행을 확인하지 못했다"),
            Err(_) => tracing::warn!(sandbox, "남은 실행 확인이 시간 안에 끝나지 않았다"),
        }
    }

    /// VM 안에서 이 실행의 claude와 그것이 띄운 프로세스(쉘 명령, 결정 0059)를 끝낸다. 명령줄의 실행별 토큰으로
    /// claude를 고르고, 그 자식들을 따라 내려가 함께 끝낸다. 스스로 떨어져 나간 프로세스(setsid 등)는 남을 수 있다.
    ///
    /// `sandbox`는 그 실행이 도는 샌드박스다. 예전에는 늘 상주 샌드박스에서 찾아, 임시 샌드박스의 실행은 시간 초과나
    /// 멈추기에도 VM 안에서 끝까지 돌았다.
    async fn kill_in_vm(&self, sandbox: &str, token: &str) -> String {
        let output = tokio::process::Command::new(&self.sbx)
            .args(["exec", sandbox, "sh", "-c", &kill_tree_script(token)])
            .output()
            .await;
        match output.map(|o| o.status.code()) {
            Ok(Some(0)) => "끝냄".into(),
            Ok(Some(1)) => "이미 없음".into(),
            Ok(code) => format!("끝내기 실패(코드 {code:?})"),
            Err(err) => format!("끝내기 실행 실패: {err}"),
        }
    }
}

/// 토큰이 명령줄에 있는 프로세스와 그 자손을 모두 끝내는 sh 스크립트. 없으면 1로 끝난다.
/// 첫 글자를 `[ ]`로 감싸 이 스크립트를 돌리는 sh 자신의 명령줄은 걸리지 않게 한다.
fn kill_tree_script(token: &str) -> String {
    format!(
        "roots=$(pgrep -f -- '[B]earer {token}') || exit 1\n\
         all=\"$roots\"; frontier=\"$roots\"\n\
         while [ -n \"$frontier\" ]; do\n\
           next=\"\"\n\
           for p in $frontier; do next=\"$next $(pgrep -P \"$p\" | tr '\\n' ' ')\"; done\n\
           frontier=$(echo $next)\n\
           all=\"$all $frontier\"\n\
         done\n\
         kill -9 $all 2>/dev/null\n\
         exit 0"
    )
}

#[cfg(test)]
mod tests {
    use lucia_runner::stream_json::parse_line;

    use super::*;

    /// 훅(`plugin/hooks/`)을 실제로 돌려 본다: 데몬이 알려 준 도구만 통과시키고, 바깥에 쓰는 쉘 명령은 승인으로
    /// 돌린다(결정 0059). 승인 창구가 없으면 막는다.
    #[test]
    fn the_hook_lets_through_only_listed_tools_and_gates_risky_shell_commands() {
        use std::io::Write as _;
        if !crate::script::tests::have_python() {
            eprintln!("python3가 없어 건너뜀");
            return;
        }
        let hook = format!(
            "{}/../../plugin/hooks/only-lucia-tools.sh",
            env!("CARGO_MANIFEST_DIR")
        );
        let run = |tools: Option<&str>, event: serde_json::Value| -> (i32, String) {
            let mut cmd = std::process::Command::new("sh");
            cmd.arg(&hook)
                .env_remove("LUCIA_BUILTIN_TOOLS")
                .env_remove("LUCIA_APPROVAL_URL")
                .env_remove("LUCIA_RUN_TOKEN")
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::piped());
            if let Some(tools) = tools {
                cmd.env("LUCIA_BUILTIN_TOOLS", tools);
            }
            let mut child = cmd.spawn().unwrap();
            child
                .stdin
                .take()
                .unwrap()
                .write_all(event.to_string().as_bytes())
                .unwrap();
            let out = child.wait_with_output().unwrap();
            (
                out.status.code().unwrap_or(-1),
                String::from_utf8_lossy(&out.stderr).into_owned(),
            )
        };
        let bash = |command: &str| serde_json::json!({"tool_name": "Bash", "tool_input": {"command": command}});
        let chat = Some("WebSearch,Bash,Read,Edit,Write,Glob,Grep");
        // 데몬이 알려 주지 않으면 예전 규칙: 데몬 도구와 웹 검색만.
        assert_eq!(
            run(
                None,
                serde_json::json!({"tool_name": "mcp__lucia__report_result"})
            )
            .0,
            0
        );
        assert_eq!(
            run(None, serde_json::json!({"tool_name": "WebSearch"})).0,
            0
        );
        assert_eq!(run(None, bash("ls")).0, 2);
        assert_eq!(run(None, serde_json::json!({})).0, 2);
        // 사람 없는 실행(웹 검색만 알림)과 대화.
        assert_eq!(run(Some("WebSearch"), bash("ls")).0, 2);
        assert_eq!(
            run(Some(""), serde_json::json!({"tool_name": "WebSearch"})).0,
            2
        );
        assert_eq!(run(chat, serde_json::json!({"tool_name": "Read"})).0, 0);
        assert_eq!(run(chat, serde_json::json!({"tool_name": "WebFetch"})).0, 2);
        for fine in [
            "ls -la && git status && git log -3",
            "git clone https://github.com/a/b && git pull --rebase && git commit -m fix",
            "curl -fsSL https://example.com/a.json -o a.json",
            "gh pr view 3 && gh repo list && gh api repos/a/b/issues",
            "sudo apt-get install -y ffmpeg && pip install requests",
            "grep -r ssh_config . | wc -l",
        ] {
            assert_eq!(run(chat, bash(fine)).0, 0, "{fine}");
        }
        // 바깥에 쓰는 명령은 승인으로 간다. 승인 창구가 없으면 막는다.
        for risky in [
            "git push origin main",
            "cd repo && git -C . push",
            "gh release create v1.0",
            "gh pr merge 3",
            "gh api -X POST /repos/a/b/issues",
            "gh api repos/a/b/issues -f title=x",
            "npm publish",
            "cargo publish",
            "docker push a/b",
            "twine upload dist/*",
            "curl -X POST https://x.example/api -d a=1",
            "curl -F file=@a https://x.example",
            "curl --json '{}' https://x.example",
            "wget --post-data=a=1 https://x.example",
            "ssh user@host ls",
            "rsync -a . host:/srv",
            "kubectl apply -f a.yaml",
            "http POST https://x.example a=1",
        ] {
            let (code, why) = run(chat, bash(risky));
            assert_eq!(code, 2, "{risky}");
            assert!(why.contains("승인"), "{risky}: {why}");
        }
    }

    /// 같은 설정의 실행기를 하나 더(필드를 바꿔 보려고).
    fn runner_like(r: &ClaudeAgentRunner) -> ClaudeAgentRunner {
        ClaudeAgentRunner {
            sbx: r.sbx.clone(),
            sandbox: r.sandbox.clone(),
            workdir: r.workdir.clone(),
            plugin_dir: r.plugin_dir.clone(),
            character_file: r.character_file.clone(),
            mcp_url: r.mcp_url.clone(),
            tokens: r.tokens.clone(),
            inbox: r.inbox.clone(),
            timeout: r.timeout,
            task_timeout: r.task_timeout,
            self_task_timeout: r.self_task_timeout,
            ponder_timeout: r.ponder_timeout,
            web_search: r.web_search,
            chat_timeout: r.chat_timeout,
            native: None,
            repl: None,
            running: RunSandboxes::default(),
            antigravity_sandbox: "lucia-agy".into(),
        }
    }

    /// 멈추기는 그 실행이 도는 샌드박스에서 끝낸다. 임시 샌드박스에서 도는 실행(개발 작업)을 상주 샌드박스에서
    /// 찾던 결함이 있었다: 시간 초과나 멈추기에도 VM 안에서 끝까지 돌았다.
    #[tokio::test]
    async fn stop_kills_the_run_in_its_own_sandbox() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = std::env::temp_dir().join(format!("lucia-kill-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let (log, sbx) = (dir.join("args"), dir.join("sbx"));
        // 가짜 sbx: 받은 앞의 두 인자(exec, 샌드박스 이름)를 적고 "끝냄"(0)으로 끝난다.
        std::fs::write(
            &sbx,
            format!("#!/bin/sh\necho \"$1 $2\" >> '{}'\nexit 0\n", log.display()),
        )
        .unwrap();
        std::fs::set_permissions(&sbx, std::fs::Permissions::from_mode(0o755)).unwrap();
        let runner = ClaudeAgentRunner {
            sbx: sbx.clone(),
            sandbox: "lucia".into(),
            workdir: "/work".into(),
            plugin_dir: None,
            character_file: None,
            mcp_url: "http://host.docker.internal:47810/mcp".into(),
            tokens: RunTokens::default(),
            inbox: ReportInbox::default(),
            timeout: Duration::from_secs(30),
            task_timeout: Duration::from_secs(30),
            self_task_timeout: Duration::from_secs(30),
            ponder_timeout: Duration::from_secs(30),
            web_search: false,
            chat_timeout: Duration::from_secs(30),
            native: None,
            repl: None,
            running: RunSandboxes::default(),
            antigravity_sandbox: "lucia-agy".into(),
        };
        // 임시 샌드박스에서 도는 실행과 상주 샌드박스에서 도는 실행.
        runner.tokens.issue(RunId("dev-run".into()));
        runner.tokens.issue(RunId("chat-run".into()));
        runner
            .running
            .lock()
            .unwrap()
            .insert("dev-run".into(), "lucia-task-ab12cd34".into());
        assert!(runner.stop("dev-run").await);
        assert!(runner.stop("chat-run").await);
        assert!(
            !runner.stop("없는 실행").await,
            "토큰이 없으면 끝내지 않는다"
        );
        let seen = std::fs::read_to_string(&log).unwrap();
        assert_eq!(
            seen.lines().collect::<Vec<_>>(),
            ["exec lucia-task-ab12cd34", "exec lucia"]
        );
        // 요청이 임시 샌드박스를 받았으면 그 이름이다.
        let mut request = AgentRequest {
            run_id: "r".into(),
            session: SessionStart::New(uuid::Uuid::nil()),
            model: "sonnet".into(),
            prompt: "q".into(),
            blocks: Vec::new(),
            events: None,
            profile: RunProfile::Dev,
            target: None,
            budget_usd: None,
            code_mode: false,
            agents: false,
        };
        assert_eq!(runner.sandbox_for(&request), "lucia");
        request.target = Some(crate::agent::RunTarget {
            sandbox: "lucia-task-ab12cd34".into(),
            workdir: "/work".into(),
        });
        assert_eq!(runner.sandbox_for(&request), "lucia-task-ab12cd34");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn fixture(name: &str) -> RunOutput {
        let path = format!(
            "{}/../lucia-runner/tests/fixtures/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        let events = std::fs::read_to_string(path)
            .unwrap()
            .lines()
            .filter_map(|l| parse_line(l).unwrap())
            .collect();
        RunOutput {
            events,
            parse_errors: vec![],
            exit_code: Some(0),
            stderr: String::new(),
            held_open: false,
        }
    }

    #[test]
    fn summarize_success_uses_last_turn_for_context() {
        let (usage, error) = summarize(&fixture("host-2.1.325-poc-request1.jsonl"));
        assert!(error.is_none());
        assert_eq!(usage.context_tokens, 4740);
        assert_eq!(
            usage.input_tokens + usage.cache_read_tokens + usage.cache_creation_tokens,
            9275
        );
        assert!(usage.cost_usd > 0.0);
        assert_eq!(usage.model.as_deref(), Some("claude-haiku-5-5"));
    }

    #[test]
    fn summarize_reports_missing_result() {
        let out = RunOutput {
            events: vec![],
            parse_errors: vec![],
            exit_code: Some(1),
            stderr: "Error: bypassPermissions not supported in restricted mode\n".into(),
            held_open: false,
        };
        let (_, error) = summarize(&out);
        assert!(error.unwrap().contains("restricted mode"));
    }

    #[tokio::test]
    async fn inbox_routes_reports_by_run() {
        let inbox = ReportInbox::default();
        let (tx, rx) = mpsc::unbounded_channel();
        inbox.spawn_collector(rx);
        let report = |run: &str, s: &str| Report {
            run: Some(RunId(run.into())),
            result: ReportResult {
                status: crate::mcp::ReportStatus::Done,
                summary: s.into(),
                details: None,
                attachments: Vec::new(),
                blocked: None,
            },
        };
        tx.send(report("a", "첫째")).unwrap();
        tx.send(report("b", "둘째")).unwrap();
        tx.send(report("a", "셋째")).unwrap();
        tokio::time::sleep(Duration::from_millis(20)).await;
        let a = inbox.take(&RunId("a".into()));
        assert_eq!(
            a.iter().map(|r| r.summary.as_str()).collect::<Vec<_>>(),
            ["첫째", "셋째"]
        );
        assert_eq!(inbox.take(&RunId("b".into())).len(), 1);
        assert!(
            inbox.take(&RunId("a".into())).is_empty(),
            "꺼낸 뒤에는 비어 있다"
        );
    }

    #[test]
    fn command_uses_the_poc_profile() {
        let runner = ClaudeAgentRunner {
            sbx: "sbx".into(),
            sandbox: "lucia".into(),
            workdir: "/work".into(),
            plugin_dir: Some("/opt/lucia/plugin".into()),
            character_file: Some("/opt/lucia/character/character.md".into()),
            mcp_url: "http://host.docker.internal:47810/mcp".into(),
            tokens: RunTokens::default(),
            inbox: ReportInbox::default(),
            timeout: Duration::from_secs(30),
            task_timeout: Duration::from_secs(1800),
            self_task_timeout: Duration::from_secs(900),
            ponder_timeout: Duration::from_secs(120),
            web_search: true,
            chat_timeout: Duration::from_secs(3600),
            native: Some(NativeTools {
                env_file: Some("/opt/lucia/plugin/env/bash-env.sh".into()),
                net: None,
                store: Arc::new(Mutex::new(lucia_store::Store::open_in_memory().unwrap())),
            }),
            repl: None,
            running: RunSandboxes::default(),
            antigravity_sandbox: "lucia-agy".into(),
        };
        let request = AgentRequest {
            run_id: "r".into(),
            session: SessionStart::Resume(uuid::Uuid::nil()),
            model: "sonnet".into(),
            prompt: "q".into(),
            blocks: Vec::new(),
            events: None,
            profile: RunProfile::Background,
            target: None,
            budget_usd: None,
            code_mode: false,
            agents: false,
        };
        let args = runner.command(&request, "tok", None).args();
        let joined = args.join(" ");
        assert!(joined.starts_with("exec -i -w /work -e CLAUDE_CODE_DISABLE_AUTO_MEMORY=1"));
        for must in [
            // 결정 0076: 어느 실행이든 쉘 명령을 뒤로 넘기지 않는다(뒤로 넘기면 claude -p가 닫히지 않는다).
            "-e CLAUDE_CODE_DISABLE_BACKGROUND_TASKS=1 ",
            "--restricted",
            "--strict-mcp-config",
            "--permission-prompts none",
            "--plugin-dir /opt/lucia/plugin",
            "--append-system-prompt-file /opt/lucia/character/character.md",
            "--resume 00000000-0000-0000-0000-000000000000",
            "--model sonnet",
        ] {
            assert!(joined.contains(must), "{must} 없음: {joined}");
        }
        assert!(!joined.contains("dangerously"), "bypass는 쓰지 않는다");
        // 결정 0004(정리 실행의 캐시): 내장 도구 목록은 어느 실행이든 같다(요청의 맨 앞이 같아야 캐시를 읽는다).
        // 사람 없는 실행은 쉘·파일을 목록에서만 보고, 허용 목록과 훅에 알리는 이름에는 없다.
        let i = args.iter().position(|a| a == "--tools").unwrap();
        assert_eq!(args[i + 1], "WebSearch,Bash,Read,Edit,Write,Glob,Grep");
        let i = args.iter().position(|a| a == "--allowedTools").unwrap();
        for tool in ["Bash", "Read", "Write", "Edit", "Glob", "Grep"] {
            assert!(
                !args[i + 1].split(',').any(|t| t == tool),
                "사람 없는 실행은 {tool}을 부르지 못한다"
            );
        }
        assert!(runner.native_closed(&request));
        assert!(
            joined.contains("-e LUCIA_BUILTIN_TOOLS=WebSearch ")
                && !joined.contains("CLAUDE_ENV_FILE")
                && !joined.contains("LUCIA_PROXY")
                && !joined.contains("LUCIA_RUN_TOKEN"),
            "훅에는 웹 검색만 알리고, 쉘 환경·통행증·승인 창구는 주지 않는다: {joined}"
        );
        assert_eq!(
            runner.command(&request, "tok", None).timeout,
            Duration::from_secs(30)
        );
        // 맡긴 작업은 작업 시간 제한, 스스로 만든 작업(결정 0078 A2-다)은 그보다 짧은 따로 정한 제한이다.
        let mut task_req = request.clone();
        task_req.profile = RunProfile::Task;
        assert_eq!(
            runner.command(&task_req, "tok", None).timeout,
            Duration::from_secs(1800)
        );
        // 결정 0084: 맡긴 작업의 실행만 도구 호출 안에서 카드의 답을 기다리므로, 그 실행에만 MCP 호출 한도를 늘린다.
        let waits = |r: &AgentRequest| {
            runner
                .env_for(r, "tok", None)
                .into_iter()
                .find(|(k, _)| k == "MCP_TOOL_TIMEOUT")
                .map(|(_, v)| v)
        };
        assert_eq!(waits(&task_req).as_deref(), Some("300000"));
        assert_eq!(waits(&request), None, "그 밖의 실행은 60초 그대로다");
        task_req.profile = RunProfile::TaskLimited;
        assert_eq!(waits(&task_req), None, "스스로 만든 작업은 기다리지 않는다");
        task_req.budget_usd = Some(0.5);
        let quiet = runner.command(&task_req, "tok", None);
        assert_eq!(quiet.timeout, Duration::from_secs(900));
        assert!(
            quiet.args().join(" ").contains("--max-budget-usd 0.50"),
            "비용 한도를 실행에 싣는다"
        );
        // 결정 0059: 사람이 대화 중인 실행에는 쉘과 파일 도구를 열고, 훅에 알리고, 쉘에만 통행증을 준다.
        // 시간 제한은 따로 길게 둔다.
        let mut chat_req = request.clone();
        chat_req.profile = RunProfile::Chat;
        let chat = runner.command(
            &chat_req,
            "tok",
            Some("http://lucia:pass@host.docker.internal:47812"),
        );
        assert_eq!(chat.timeout, Duration::from_secs(3600));
        let chat_args = chat.args();
        let chat_joined = chat_args.join(" ");
        let i = chat_args.iter().position(|a| a == "--tools").unwrap();
        assert_eq!(chat_args[i + 1], "WebSearch,Bash,Read,Edit,Write,Glob,Grep");
        let i = chat_args
            .iter()
            .position(|a| a == "--allowedTools")
            .unwrap();
        for tool in [
            "Bash",
            "Read",
            "Write",
            "Edit",
            "mcp__lucia__approval_request",
        ] {
            assert!(chat_args[i + 1].split(',').any(|t| t == tool), "{tool}");
        }
        for must in [
            "-e LUCIA_BUILTIN_TOOLS=WebSearch,Bash,Read,Edit,Write,Glob,Grep ",
            "-e CLAUDE_ENV_FILE=/opt/lucia/plugin/env/bash-env.sh ",
            "-e LUCIA_APPROVAL_URL=http://host.docker.internal:47810/approval ",
            "-e LUCIA_RUN_TOKEN=tok ",
            "-e LUCIA_PROXY=http://lucia:pass@host.docker.internal:47812 ",
            "-e CLAUDE_CODE_DISABLE_BACKGROUND_TASKS=1 ",
            "--restricted",
            "--permission-prompts none",
        ] {
            assert!(chat_joined.contains(must), "{must} 없음: {chat_joined}");
        }
        assert!(
            !chat_joined.contains("HTTPS_PROXY") && !chat_joined.contains("WebFetch"),
            "claude 자신의 프록시는 건드리지 않는다"
        );
        assert!(!runner.native_closed(&chat_req), "대화에는 열려 있다");
        // 세션 정리도 같은 내장 도구 목록을 보이되, 허용 목록·훅·쉘 환경·통행증에는 아무것도 없다. 글이 명령
        // (`/compact`)이라 닫혔다는 줄도 붙이지 않는다.
        let mut compact_req = request.clone();
        compact_req.profile = RunProfile::Compact;
        let compact = runner.command(
            &compact_req,
            "tok",
            Some("http://lucia:pass@host.docker.internal:47812"),
        );
        assert_eq!(compact.timeout, Duration::from_secs(30));
        let compact_args = compact.args();
        let compact_joined = compact_args.join(" ");
        let i = compact_args.iter().position(|a| a == "--tools").unwrap();
        assert_eq!(
            compact_args[i + 1],
            "WebSearch,Bash,Read,Edit,Write,Glob,Grep"
        );
        assert!(
            !compact_args.iter().any(|a| a == "--allowedTools"),
            "허용한 도구가 없다: {compact_joined}"
        );
        assert!(
            compact_joined.contains("-e LUCIA_BUILTIN_TOOLS=WebSearch ")
                && !compact_joined.contains("CLAUDE_ENV_FILE")
                && !compact_joined.contains("LUCIA_PROXY")
                && !compact_joined.contains("LUCIA_RUN_TOKEN"),
            "훅은 쉘·파일 도구를 통과시키지 않고, 쉘 환경·통행증·승인 창구도 없다: {compact_joined}"
        );
        assert!(!runner.native_closed(&compact_req));
        // 임시 샌드박스의 실행(개발 작업)은 상주 VM의 목록과 상관없다.
        let mut dev_req = request.clone();
        dev_req.target = Some(crate::agent::RunTarget {
            sandbox: "lucia-task-ab12cd34".into(),
            workdir: "/work".into(),
        });
        let dev = runner.command(&dev_req, "tok", None).args();
        let i = dev.iter().position(|a| a == "--tools").unwrap();
        assert_eq!(dev[i + 1], "WebSearch");
        assert!(!runner.native_closed(&dev_req));
        // 통행증이 없으면(끔, 엄격, 나가는 글 막기) 쉘은 열리되 바깥에 나가지 못한다.
        assert!(
            !runner
                .command(&chat_req, "tok", None)
                .args()
                .join(" ")
                .contains("LUCIA_PROXY")
        );
        // 내장 도구를 끄면 대화도 웹 검색만이다.
        let closed = ClaudeAgentRunner {
            native: None,
            ..runner_like(&runner)
        };
        let closed_args = closed.command(&chat_req, "tok", None).args();
        let i = closed_args.iter().position(|a| a == "--tools").unwrap();
        assert_eq!(closed_args[i + 1], "WebSearch");
        assert!(
            kill_tree_script("abc").contains("[B]earer abc")
                && kill_tree_script("abc").contains("pgrep -P")
        );
        assert!(joined.contains("Bearer tok"));
        let i = args.iter().position(|a| a == "--allowedTools").unwrap();
        let allowed: Vec<&str> = args[i + 1].split(',').collect();
        assert!(allowed.contains(&"mcp__lucia__mail_read"));
        assert!(allowed.contains(&"WebSearch"));
        // 결정 0078 A3-나 1절: 백그라운드 실행도 발송을 청할 수 있지만 카드로만(도구가 본다).
        assert!(allowed.contains(&"mcp__lucia__mail_send"));
        assert!(!allowed.contains(&"mcp__lucia__browser_click"));
        assert!(
            allowed_tools(RunProfile::Chat, false).contains(&"mcp__lucia__mail_send".to_owned())
        );
        assert!(!allowed_tools(RunProfile::Chat, false).contains(&"WebSearch".to_owned()));
        assert!(
            allowed_tools(RunProfile::Chat, false).contains(&"mcp__lucia__browser_open".to_owned())
        );
        let background = allowed_tools(RunProfile::Background, true);
        assert!(
            background.contains(&"mcp__lucia__browser_open".to_owned())
                && !background
                    .iter()
                    .any(|t| t.contains("browser_click") || t.contains("browser_type")),
            "브리핑은 위임 사이트를 읽기만 한다(결정 0028)"
        );
        // 결정 0011: 채팅에서 등록한 후속 조치는 브라우저(로그인 요청 빼고), 브리핑에서 시작한 것은 없음.
        let followup = allowed_tools(RunProfile::Followup, true);
        assert!(followup.contains(&"mcp__lucia__browser_open".to_owned()));
        assert!(followup.contains(&"mcp__lucia__browser_click".to_owned()));
        assert!(
            followup.contains(&"mcp__lucia__mail_send".to_owned()),
            "결정 0013: 승인 카드를 거치는 메일 발송 요청은 쓴다"
        );
        // 후속 조치 취소는 줄이는 동작이라 열고, 서버가 자기 것만 받는다(결정 0028 I2).
        assert!(followup.contains(&"mcp__lucia__followup_cancel".to_owned()));
        // 로그인 요청은 허용 목록에 있고, 서버가 위임으로 로그인을 허용한 사이트만 받는다(결정 0028).
        assert!(followup.contains(&"mcp__lucia__browser_login".to_owned()));
        for absent in ["memory_delete", "site_grant_propose"] {
            assert!(
                !followup.contains(&format!("mcp__lucia__{absent}")),
                "후속 조치 실행에 {absent} 없음"
            );
        }
        assert!(followup.contains(&"mcp__lucia__followup_create".to_owned()));
        assert!(
            !allowed_tools(RunProfile::FollowupLimited, true)
                .iter()
                .any(|t| t.contains("browser_click") || t.contains("browser_type")),
            "브리핑에서 시작한 후속 조치는 위임 사이트를 읽기만 한다(결정 0028)"
        );
        let chat = allowed_tools(RunProfile::Chat, false);
        assert!(chat.contains(&"mcp__lucia__browser_login".to_owned()));
        assert!(chat.contains(&"mcp__lucia__followup_cancel".to_owned()));
        assert_eq!(
            allowed_tools(RunProfile::ReportOnly, true),
            ["mcp__lucia__report_result"],
            "보고를 다시 청할 때는 보고만 할 수 있다"
        );
        let grants = RunProfile::ReportOnly.grants();
        assert!(!grants.allows("memory_write") && !grants.allows("mail_send"));
        assert!(
            allowed_tools(RunProfile::Chat, false)
                .contains(&"mcp__lucia__memory_delete".to_owned())
        );
        assert!(
            !allowed_tools(RunProfile::Background, true)
                .contains(&"mcp__lucia__memory_delete".to_owned()),
            "외부 글을 읽는 백그라운드 실행은 기억을 지우지 못한다"
        );
        // 결정 0020: 개발 작업은 임시 샌드박스에서 코드 도구를 쓰고, 상주의 plugin·캐릭터는 없다. 비용 상한을 붙인다.
        let mut dev_req = request.clone();
        dev_req.profile = RunProfile::Dev;
        dev_req.target = Some(crate::agent::RunTarget {
            sandbox: "lucia-task-ab12cd34".into(),
            workdir: "/data/devwork/task-ab12cd34".into(),
        });
        dev_req.budget_usd = Some(1.25);
        let dev_args = runner.command(&dev_req, "tok", None).args();
        let dev_joined = dev_args.join(" ");
        assert!(dev_joined.starts_with("exec -i -w /data/devwork/task-ab12cd34"));
        assert!(dev_joined.contains("lucia-task-ab12cd34"));
        assert!(!dev_joined.contains("--plugin-dir") && !dev_joined.contains("character.md"));
        assert!(dev_joined.contains("--max-budget-usd 1.25"));
        let i = dev_args.iter().position(|a| a == "--tools").unwrap();
        assert!(dev_args[i + 1].contains("Bash") && dev_args[i + 1].contains("Edit"));
        let i = dev_args.iter().position(|a| a == "--allowedTools").unwrap();
        assert!(
            dev_args[i + 1].contains("mcp__lucia__dev_push") && dev_args[i + 1].contains("Bash")
        );
        assert!(
            !dev_args[i + 1].contains("browser_open") && !dev_args[i + 1].contains("mail_send")
        );
        // 사람 없는 상주 실행은 코드 도구를 목록(`--tools`)에서만 본다(결정 0004): 허용 목록과 훅에 알리는 이름에는 없다.
        let i = args.iter().position(|a| a == "--allowedTools").unwrap();
        assert!(!args[i + 1].split(',').any(|t| t == "Bash"));
        assert!(!joined.contains("LUCIA_BUILTIN_TOOLS=WebSearch,Bash"));
        let remember = allowed_tools(RunProfile::Remember, true);
        assert!(remember.contains(&"mcp__lucia__memory_delete".to_owned()));
        assert!(
            remember.iter().all(|t| t.contains("memory_")
                // 책상 메모 도구(결정 0066)는 기억과 같은 갈래라 함께 열린다.
                || t.contains("__note_")
                // 상황판 도구(결정 0071)도 기억 갈래다.
                || t.contains("__situation_")
                // 의제 도구(결정 0078 A2-나)도 기억 갈래다.
                || t.contains("__agenda_")
                || t.ends_with("report_result")
                || t.ends_with("__tool_search")
                || t.ends_with("__tool_call")),
            "기억·메모 도구와 찾기·부르기만: {remember:?}"
        );
        // 보고만 하는 실행에는 찾기·부르기도 없다(찾을 도구가 없다).
        assert!(
            !allowed_tools(RunProfile::ReportOnly, true)
                .iter()
                .any(|t| t.ends_with("__tool_call"))
        );
        for tool in &allowed {
            assert!(
                tool.starts_with("mcp__lucia__") || BUILTIN_TOOLS.contains(tool),
                "허용 목록 밖의 도구: {tool}"
            );
        }
    }

    /// 숙고(결정 0078 A2-라)는 사람 없는 실행이다: 내장 도구는 웹 검색만, 쉘 환경·통행증·승인 창구가 없고(출구
    /// 프록시 주소를 받아도), 시간 제한은 따로 짧게, 턴 비용 상한을 싣는다. 도구는 숙고 범위(브라우저·코드 없음).
    #[test]
    fn ponder_runs_are_unattended_short_and_capped() {
        let runner = ClaudeAgentRunner {
            sbx: "sbx".into(),
            sandbox: "lucia".into(),
            workdir: "/work".into(),
            plugin_dir: Some("/opt/lucia/plugin".into()),
            character_file: Some("/opt/lucia/character/character.md".into()),
            mcp_url: "http://host.docker.internal:47810/mcp".into(),
            tokens: RunTokens::default(),
            inbox: ReportInbox::default(),
            timeout: Duration::from_secs(30),
            task_timeout: Duration::from_secs(1800),
            self_task_timeout: Duration::from_secs(900),
            ponder_timeout: Duration::from_secs(120),
            web_search: true,
            chat_timeout: Duration::from_secs(3600),
            native: Some(NativeTools {
                env_file: Some("/opt/lucia/plugin/env/bash-env.sh".into()),
                net: None,
                store: Arc::new(Mutex::new(lucia_store::Store::open_in_memory().unwrap())),
            }),
            repl: None,
            running: RunSandboxes::default(),
            antigravity_sandbox: "lucia-agy".into(),
        };
        let request = AgentRequest {
            run_id: "ponder-r".into(),
            session: SessionStart::Resume(uuid::Uuid::nil()),
            model: "sonnet".into(),
            prompt: "q".into(),
            blocks: Vec::new(),
            events: None,
            profile: RunProfile::Ponder,
            target: None,
            budget_usd: Some(0.15),
            code_mode: false,
            agents: false,
        };
        let cmd = runner.command(
            &request,
            "tok",
            Some("http://lucia:pass@host.docker.internal:47812"),
        );
        assert_eq!(cmd.timeout, Duration::from_secs(120));
        let args = cmd.args();
        let joined = args.join(" ");
        assert!(joined.contains("--max-budget-usd 0.15"), "{joined}");
        // 내장 도구 목록은 다른 실행과 같고(결정 0004: 맨 앞의 캐시를 나눈다), 쉘·파일은 닫혀 있다.
        let i = args.iter().position(|a| a == "--tools").unwrap();
        assert_eq!(args[i + 1], "WebSearch,Bash,Read,Edit,Write,Glob,Grep");
        assert!(runner.native_closed(&request));
        assert!(
            joined.contains("-e LUCIA_BUILTIN_TOOLS=WebSearch ")
                && !joined.contains("CLAUDE_ENV_FILE")
                && !joined.contains("LUCIA_PROXY")
                && !joined.contains("LUCIA_RUN_TOKEN"),
            "{joined}"
        );
        let i = args.iter().position(|a| a == "--allowedTools").unwrap();
        let allowed: Vec<&str> = args[i + 1].split(',').collect();
        for must in [
            "mcp__lucia__ponder_next",
            "mcp__lucia__task_start",
            "WebSearch",
        ] {
            assert!(allowed.contains(&must), "{must}");
        }
        for never in [
            "Bash",
            "Write",
            "mcp__lucia__browser_open",
            "mcp__lucia__code_run",
            "mcp__lucia__approval_request",
        ] {
            assert!(!allowed.contains(&never), "{never}");
        }
    }

    #[test]
    fn detects_missing_session_shape() {
        let line = r#"{"type":"result","subtype":"error_during_execution","is_error":true,"num_turns":0,"session_id":"x","total_cost_usd":0}"#;
        let out = RunOutput {
            events: vec![parse_line(line).unwrap().unwrap()],
            parse_errors: vec![],
            exit_code: Some(1),
            stderr: "  ✓ sandbox lucia — started\nNo conversation found with session ID: x\n"
                .into(),
            held_open: false,
        };
        assert!(is_missing_session(&out));
        let other = RunOutput {
            stderr: "something else".into(),
            ..out
        };
        assert!(!is_missing_session(&other));
    }

    // ---------- 다른 에이전트의 실행(결정 0077 단계 1) ----------

    /// 가짜 sbx. `exec -i …`(실행)이면 인자를 NUL로 나눠 적고 표준 입력을 적은 뒤, `wait`이면 `go` 파일이 생길 때까지
    /// 기다렸다가 기록을 stdout으로 낸다. 그 밖(VM 안 끝내기)이면 인자를 `kills`에 적고 0으로 끝난다.
    fn fake_agent_sbx(dir: &std::path::Path, fixture: &str, wait: bool) -> PathBuf {
        use std::os::unix::fs::PermissionsExt as _;
        let fixture = format!(
            "{}/../lucia-runner/tests/fixtures/{fixture}",
            env!("CARGO_MANIFEST_DIR")
        );
        let d = dir.display();
        let wait = if wait {
            format!(
                "n=0; while [ ! -f '{d}/go' ] && [ $n -lt 400 ]; do sleep 0.05; n=$((n+1)); done\n"
            )
        } else {
            String::new()
        };
        let script = format!(
            "#!/bin/sh\n\
             if [ \"$2\" != \"-i\" ]; then echo \"$1 $2\" >> '{d}/kills'; exit 0; fi\n\
             printf '%s\\0' \"$@\" > '{d}/args'\n\
             cat > '{d}/stdin'\n\
             {wait}cat '{fixture}'\n"
        );
        let sbx = dir.join("sbx");
        std::fs::write(&sbx, script).unwrap();
        std::fs::set_permissions(&sbx, std::fs::Permissions::from_mode(0o755)).unwrap();
        sbx
    }

    fn agent_runner(dir: &std::path::Path, sbx: PathBuf) -> ClaudeAgentRunner {
        ClaudeAgentRunner {
            sbx,
            sandbox: "lucia".into(),
            workdir: dir.display().to_string(),
            plugin_dir: Some("/opt/lucia/plugin".into()),
            character_file: Some("/opt/lucia/character/character.md".into()),
            mcp_url: "http://host.docker.internal:47810/mcp".into(),
            tokens: RunTokens::default(),
            inbox: ReportInbox::default(),
            timeout: Duration::from_secs(30),
            task_timeout: Duration::from_secs(30),
            self_task_timeout: Duration::from_secs(30),
            ponder_timeout: Duration::from_secs(30),
            web_search: true,
            chat_timeout: Duration::from_secs(30),
            native: None,
            repl: None,
            running: RunSandboxes::default(),
            antigravity_sandbox: "lucia-agy".into(),
        }
    }

    fn agent_request(run_id: &str) -> AgentRequest {
        AgentRequest {
            run_id: run_id.into(),
            session: SessionStart::New(uuid::Uuid::from_u128(7)),
            // 에이전트의 실행은 요청의 모델이 아니라 에이전트의 모델을 쓴다.
            model: "fable".into(),
            prompt: "조사해 줘".into(),
            blocks: vec![serde_json::json!({"type": "image"})],
            events: None,
            // 부른 쪽은 넓게 준다(외부 쓰기, 메일·브라우저). 상한이 좁힌다.
            profile: RunProfile::Task,
            target: None,
            budget_usd: None,
            code_mode: false,
            agents: false,
        }
    }

    fn read_args(dir: &std::path::Path) -> Vec<String> {
        let raw = std::fs::read_to_string(dir.join("args")).unwrap();
        let mut args: Vec<String> = raw.split('\0').map(str::to_owned).collect();
        if args.last().is_some_and(String::is_empty) {
            args.pop();
        }
        args
    }

    fn pair(args: &[String], flag: &str) -> Option<String> {
        let i = args.iter().position(|a| a == flag)?;
        args.get(i + 1).cloned()
    }

    #[tokio::test]
    async fn run_agent_goes_through_the_harness_contract() {
        let dir = std::env::temp_dir().join(format!("lucia-agent-run-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let sbx = fake_agent_sbx(&dir, "host-2.1.325-poc-request1.jsonl", true);
        let runner = agent_runner(&dir, sbx);
        let (tx, rx) = mpsc::unbounded_channel();
        runner.inbox.spawn_collector(rx);
        let mut agent = crate::agents::AgentRun::for_test("scout");
        agent.model = Some("sonnet".into());
        agent.effort = Some("high".into());
        agent.character = "# 조사원\n짧게 말한다.\n".into();
        agent.budget_usd = Some(0.75);
        let agent = Arc::new(agent);

        let run = runner.run_agent(agent_request("agent-run-1"), agent.clone());
        let during = async {
            // 실행 중: 토큰이 이 실행과 에이전트에 묶여 있고, 그 토큰으로 MCP를 부르면 처리기는 이 에이전트를 안다.
            let token = loop {
                if let Some(t) = runner.tokens.token_of("agent-run-1")
                    && dir.join("args").exists()
                {
                    break t;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            };
            assert_eq!(
                crate::mcp::agent_of_token(&runner.tokens, &token)
                    .await
                    .as_deref(),
                Ok("scout agent-run-1")
            );
            assert_eq!(
                runner
                    .running
                    .lock()
                    .unwrap()
                    .get("agent-run-1")
                    .map(String::as_str),
                Some("lucia")
            );
            tx.send(Report {
                run: Some(RunId("agent-run-1".into())),
                result: ReportResult {
                    status: crate::mcp::ReportStatus::Done,
                    summary: "찾았습니다.".into(),
                    details: None,
                    attachments: Vec::new(),
                    blocked: None,
                },
            })
            .unwrap();
            tokio::time::sleep(Duration::from_millis(20)).await;
            std::fs::write(dir.join("go"), "").unwrap();
            token
        };
        let (outcome, token) = tokio::join!(run, during);

        // 명령: 상주 샌드박스, 작업 디렉터리 /tmp, 내장 도구 없음(훅에도 알린다), 캐릭터는 인자로.
        let args = read_args(&dir);
        let joined = args.join(" ");
        assert!(joined.starts_with("exec -i -w /tmp -e "), "{joined}");
        assert!(
            joined.contains(" -e LUCIA_BUILTIN_TOOLS= lucia claude -p "),
            "{joined}"
        );
        // 정체성 줄 + 캐릭터 + 공통 규칙(실행기가 붙인다).
        let append = pair(&args, "--append-system-prompt").unwrap();
        assert_eq!(append, crate::agents::prompt::system_append(&agent));
        assert!(
            append.starts_with("너의 이름은 ‘scout’(id scout)이다. 너는 Lucia이(가) 아니다"),
            "{append}"
        );
        assert!(append.contains("# 조사원\n짧게 말한다."), "{append}");
        assert!(append.contains(crate::agents::prompt::COMMON_RULES));
        assert!(
            !args.iter().any(|a| a == "--append-system-prompt-file"),
            "Lucia의 캐릭터 파일이 아니다"
        );
        assert_eq!(
            pair(&args, "--tools").as_deref(),
            Some(""),
            "내장 도구를 모두 끈다"
        );
        assert_eq!(pair(&args, "--model").as_deref(), Some("sonnet"));
        assert_eq!(pair(&args, "--effort").as_deref(), Some("high"));
        assert_eq!(
            pair(&args, "--plugin-dir").as_deref(),
            Some("/opt/lucia/plugin"),
            "나눠 쓰면 훅이 같이 지킨다"
        );
        assert_eq!(
            pair(&args, "--max-budget-usd").as_deref(),
            Some("0.75"),
            "에이전트의 예산"
        );
        assert!(
            args.iter().any(|a| a == "--restricted")
                && args.iter().any(|a| a == "--strict-mcp-config")
        );
        let mcp: serde_json::Value =
            serde_json::from_str(&pair(&args, "--mcp-config").unwrap()).unwrap();
        assert_eq!(
            mcp["mcpServers"]["lucia"]["headers"]["Authorization"],
            format!("Bearer {token}"),
            "이 실행의 토큰"
        );
        // 범위: 부른 쪽이 넓게 줘도 기본 상한(보고·진행)을 넘지 않는다. 찾기·부르기는 지금 규칙대로 붙는다.
        let allowed = pair(&args, "--allowedTools").unwrap();
        let allowed: Vec<&str> = allowed.split(',').collect();
        for must in [
            "mcp__lucia__report_result",
            "mcp__lucia__task_update",
            "mcp__lucia__tool_search",
            "mcp__lucia__tool_call",
        ] {
            assert!(allowed.contains(&must), "{must}: {allowed:?}");
        }
        for t in &allowed {
            let name = t
                .strip_prefix("mcp__lucia__")
                .unwrap_or_else(|| panic!("내장 도구 {t}"));
            assert!(
                [crate::tools::SEARCH_TOOL, crate::tools::CALL_TOOL].contains(&name)
                    || crate::tools::spec(name).is_some_and(|s| matches!(
                        s.group,
                        crate::tools::Group::Report | crate::tools::Group::TaskRun
                    )),
                "상한 밖의 도구: {t}"
            );
        }
        // 요청 글만 간다(내용 블록은 버린다).
        let stdin: serde_json::Value = serde_json::from_str(
            std::fs::read_to_string(dir.join("stdin"))
                .unwrap()
                .trim_end(),
        )
        .unwrap();
        assert_eq!(stdin["message"]["content"], "조사해 줘");

        // 결과: 기록의 공통 이벤트에서 사용량·버전·세션, 보고함에서 보고.
        let r = &outcome.response;
        assert_eq!(r.error, None);
        assert_eq!(outcome.fail, None);
        assert_eq!(outcome.harness_version.as_deref(), Some("2.1.325"));
        assert_eq!(
            outcome.session.as_deref(),
            Some("ec9ff6dd-ed28-4a45-a1fc-61ec607a0b58")
        );
        assert_eq!(r.usage.model.as_deref(), Some("claude-haiku-5-5"));
        assert_eq!(r.usage.context_tokens, 4740);
        assert!(r.usage.cost_usd > 0.0 && r.usage.num_turns > 0);
        assert_eq!(
            r.single_report().map(|x| x.summary.as_str()),
            Some("찾았습니다.")
        );
        assert!(
            r.tool_calls
                .iter()
                .any(|(n, _)| n == "mcp__lucia__report_result")
        );
        assert!(!r.session_missing);

        // 끝나면 토큰을 거두고 실행 표에서 지운다. VM 안 끝내기는 하지 않았다.
        assert!(runner.tokens.token_of("agent-run-1").is_none());
        assert_eq!(
            crate::mcp::agent_of_token(&runner.tokens, &token).await,
            Err(401)
        );
        assert!(runner.running.lock().unwrap().is_empty());
        assert!(!dir.join("kills").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn run_agent_in_its_own_sandbox_reads_auth_failures() {
        let dir = std::env::temp_dir().join(format!("lucia-agent-run-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let sbx = fake_agent_sbx(&dir, "host-2.1.325-not-logged-in.jsonl", false);
        let runner = agent_runner(&dir, sbx);
        let mut agent = crate::agents::AgentRun::for_test("coder");
        agent.isolation = crate::agents::Isolation::Own;
        agent.sandbox = "lucia-agent-coder".into();
        agent.workdir = "/data/agents/coder/workspace".into();
        agent.cap.web_search = true;
        let mut request = agent_request("agent-run-2");
        request.budget_usd = Some(0.2);
        let outcome = runner.run_agent(request, Arc::new(agent)).await;

        let args = read_args(&dir);
        let joined = args.join(" ");
        assert!(
            joined.starts_with("exec -i -w /data/agents/coder/workspace "),
            "{joined}"
        );
        assert!(
            joined.contains(" -e LUCIA_BUILTIN_TOOLS=WebSearch lucia-agent-coder claude -p "),
            "{joined}"
        );
        assert_eq!(pair(&args, "--tools").as_deref(), Some("WebSearch"));
        assert!(
            pair(&args, "--allowedTools")
                .unwrap()
                .split(',')
                .any(|t| t == "WebSearch")
        );
        assert!(
            !args.iter().any(|a| a == "--plugin-dir"),
            "자기 샌드박스에는 상주의 plugin이 없다"
        );
        assert_eq!(pair(&args, "--model"), None, "비면 하네스 기본");
        assert_eq!(
            pair(&args, "--max-budget-usd").as_deref(),
            Some("0.20"),
            "요청의 예산이 먼저"
        );

        assert_eq!(outcome.fail, Some(lucia_runner::FailKind::Auth));
        let error = outcome.response.error.unwrap();
        assert!(error.starts_with("인증: Not logged in"), "{error}");
        assert_eq!(outcome.harness_version.as_deref(), Some("2.1.325"));
        assert!(outcome.response.reports.is_empty());
        assert!(
            runner.tokens.token_of("agent-run-2").is_none(),
            "실패해도 토큰을 거둔다"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 시간을 넘기면 그 에이전트의 샌드박스에서 VM 안 하네스를 끝내고 토큰을 거둔다.
    #[tokio::test]
    async fn run_agent_timeout_kills_in_the_agents_sandbox() {
        let dir = std::env::temp_dir().join(format!("lucia-agent-run-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let sbx = fake_agent_sbx(&dir, "host-2.1.325-pong.jsonl", true);
        let runner = agent_runner(&dir, sbx);
        let mut agent = crate::agents::AgentRun::for_test("slow");
        agent.sandbox = "lucia-agent-slow".into();
        agent.isolation = crate::agents::Isolation::Own;
        agent.run_timeout = Some(Duration::from_millis(300));
        let outcome = runner
            .run_agent(agent_request("agent-run-3"), Arc::new(agent))
            .await;
        let error = outcome.response.error.unwrap();
        assert!(
            error.contains("끝나지 않았다") && error.contains("끝냄"),
            "{error}"
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("kills")).unwrap().trim(),
            "exec lucia-agent-slow"
        );
        assert!(runner.tokens.token_of("agent-run-3").is_none());
        assert!(runner.running.lock().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn agent_outcome_without_an_end_event() {
        let out = lucia_runner::LinesOutput {
            events: Vec::new(),
            parse_errors: Vec::new(),
            exit_code: Some(1),
            stderr: "하나\n둘\n셋\n넷\n".into(),
            held_open: false,
        };
        let outcome = agent_outcome(&out, Vec::new(), None);
        assert_eq!(
            outcome.response.error.as_deref(),
            Some("끝 이벤트 없이 끝났다(종료 코드 Some(1)): 하나 | 둘 | 셋")
        );
        assert_eq!(
            (outcome.fail, outcome.harness_version, outcome.session),
            (None, None, None)
        );
        let missing = lucia_runner::LinesOutput {
            stderr: "No conversation found with session ID: x\n".into(),
            ..out
        };
        let outcome = agent_outcome(&missing, Vec::new(), None);
        assert!(outcome.response.session_missing);
    }

    // ---------- Antigravity CLI(결정 0077 단계 4) ----------

    /// Antigravity CLI: 훅 환경 변수·plugin 없이, run_id로 VM 안 실행 디렉터리를 만들고 끝나면 그 디렉터리를 정리한다
    /// (명령줄에 토큰이 없어 토큰으로 찾아 끝내지 않는다). 비용은 토큰 수로 어림하고, 세션은 agy가 정한 대화 id다.
    #[tokio::test]
    async fn run_agent_on_antigravity_cleans_its_run_dir_and_estimates_the_cost() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = std::env::temp_dir().join(format!("lucia-agy-run-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let fixture = format!(
            "{}/../lucia-runner/tests/fixtures/vm-agy-1.5.23-success.jsonl",
            env!("CARGO_MANIFEST_DIR")
        );
        let d = dir.display();
        // 파일 넣기(`exec -i <샌드박스> sh -c … sh <경로>`), 실행(`exec -i -w …`), 그 밖(정리)을 가른다.
        let script = format!(
            "#!/bin/sh\n\
             if [ \"$2\" = \"-i\" ] && [ \"$4\" = \"sh\" ]; then echo \"put $8\" >> '{d}/puts'; cat > /dev/null; exit 0; fi\n\
             if [ \"$2\" = \"-i\" ]; then printf '%s\\0' \"$@\" > '{d}/args'; cat > '{d}/stdin'; cat '{fixture}'; exit 0; fi\n\
             printf '%s\\n---\\n' \"$*\" >> '{d}/after'\n\
             exit 0\n"
        );
        let sbx = dir.join("sbx");
        std::fs::write(&sbx, script).unwrap();
        std::fs::set_permissions(&sbx, std::fs::Permissions::from_mode(0o755)).unwrap();
        let runner = agent_runner(&dir, sbx);
        let mut agent = crate::agents::AgentRun::for_test("scout");
        agent.harness = HarnessKind::Antigravity;
        agent.sandbox = "lucia-agy".into();
        agent.model = Some("gemini-4-hydrogen-low".into());
        agent.cap.web_search = true;
        let outcome = runner
            .run_agent(agent_request("agent-run-9"), Arc::new(agent.clone()))
            .await;

        let args = read_args(&dir);
        let joined = args.join(" ");
        assert!(
            joined.starts_with("exec -i -w /tmp/lucia-run-agent-run-9 "),
            "{joined}"
        );
        assert!(
            joined.contains(
                " -e AGY_CLI_DISABLE_AUTO_UPDATE=true lucia-agy /home/agent/.local/bin/agy "
            ),
            "{joined}"
        );
        assert!(
            !joined.contains("LUCIA_BUILTIN_TOOLS"),
            "훅이 없는 하네스: {joined}"
        );
        assert!(!args.iter().any(|a| a == "--plugin-dir"), "{joined}");
        assert_eq!(
            pair(&args, "--model").as_deref(),
            Some("gemini-4-hydrogen-low")
        );
        assert!(!joined.contains("Bearer"), "토큰은 명령줄에 없다");
        let puts = std::fs::read_to_string(dir.join("puts")).unwrap();
        assert_eq!(
            puts.lines().collect::<Vec<_>>(),
            [
                "put /tmp/lucia-run-agent-run-9/.agents/AGENTS.md",
                "put /tmp/lucia-run-agent-run-9/.agents/mcp_config.json",
            ]
        );
        // 끝난 뒤에는 실행 디렉터리 정리 한 번뿐이다(토큰으로 찾는 끝내기는 하지 않는다).
        let after = std::fs::read_to_string(dir.join("after")).unwrap();
        assert_eq!(after.matches("\n---\n").count(), 1, "{after}");
        assert!(after.starts_with("exec lucia-agy sh -c "), "{after}");
        assert!(after.contains("/tmp/lucia-run-agent-run-9"), "{after}");
        assert!(!after.contains("Bearer"), "{after}");

        let r = &outcome.response;
        assert_eq!(r.error, None);
        assert_eq!(outcome.fail, None);
        assert!(!r.session_missing);
        assert_eq!(
            outcome.session.as_deref(),
            Some("0f1e2d3c-4b5a-4968-8776-655443322110"),
            "agy가 정한 대화 id"
        );
        assert_eq!(r.usage.model.as_deref(), Some("gemini-4-hydrogen-low"));
        assert!(r.usage.input_tokens > 0);
        let estimated = crate::agents::price::estimate_usd(agent.model.as_deref(), &r.usage);
        assert!(estimated > 0.0);
        assert!((r.usage.cost_usd - estimated).abs() < 1e-12, "비용은 어림");
        assert!(runner.tokens.token_of("agent-run-9").is_none());
        assert!(runner.running.lock().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// agy가 이어 갈 대화를 모르면 세션 없음으로 본다(방이 새 세션으로 한 번 다시 한다).
    #[test]
    fn agent_outcome_reads_session_missing_from_the_fail_kind() {
        let line = std::fs::read_to_string(format!(
            "{}/../lucia-runner/tests/fixtures/vm-agy-1.5.23-missing-conversation.jsonl",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        let harness = HarnessKind::Antigravity.adapter();
        let events: Vec<lucia_runner::Common> = line
            .lines()
            .flat_map(|l| harness.common_events(l).unwrap())
            .collect();
        let out = lucia_runner::LinesOutput {
            events,
            parse_errors: Vec::new(),
            exit_code: Some(1),
            stderr: String::new(),
            held_open: false,
        };
        let outcome = agent_outcome(&out, Vec::new(), Some(None));
        assert_eq!(outcome.fail, Some(lucia_runner::FailKind::SessionMissing));
        assert!(outcome.response.session_missing);
        assert!(
            outcome
                .response
                .error
                .as_deref()
                .is_some_and(|e| e.contains("재개할 세션")),
            "{:?}",
            outcome.response.error
        );
        assert_eq!(outcome.response.usage.cost_usd, 0.0, "토큰이 없으면 0");
    }

    /// 이어 간 agy 실행: 결과 줄의 사용량은 대화 누적이다. 원장의 토큰은 이번 실행 몫(단계의 합)으로 적고, 어림 비용은
    /// 누적 사용량으로 내서 원장이 세션 누적값의 차이로 세게 한다(결정 0004).
    #[test]
    fn agent_outcome_counts_this_runs_tokens_and_a_cumulative_estimate() {
        let line = std::fs::read_to_string(format!(
            "{}/../lucia-runner/tests/fixtures/vm-agy-1.5.23-resume.jsonl",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        let harness = HarnessKind::Antigravity.adapter();
        let events: Vec<lucia_runner::Common> = line
            .lines()
            .flat_map(|l| harness.common_events(l).unwrap())
            .collect();
        let end = lucia_runner::harness::end_of(&events).unwrap().clone();
        let out = lucia_runner::LinesOutput {
            events,
            parse_errors: Vec::new(),
            exit_code: Some(0),
            stderr: String::new(),
            held_open: false,
        };
        let outcome = agent_outcome(&out, Vec::new(), Some(Some("gemini-4-hydrogen-low")));
        let u = &outcome.response.usage;
        assert_eq!(u.input_tokens, 2304, "이번 단계의 입력만");
        assert!(u.input_tokens < end.usage.input);
        let cumulative = crate::agent::RunUsage {
            input_tokens: end.usage.input,
            output_tokens: end.usage.output,
            cache_read_tokens: end.usage.cache_read,
            ..crate::agent::RunUsage::default()
        };
        let expected =
            crate::agents::price::estimate_usd(Some("gemini-4-hydrogen-low"), &cumulative);
        assert!(
            (u.cost_usd - expected).abs() < 1e-12,
            "비용은 누적 사용량의 어림"
        );
    }

    /// 멈추기와 다시 뜰 때: Antigravity 샌드박스에서는 실행 디렉터리로 정리한다. 다시 뜰 때는 그 샌드박스가 돌고
    /// 있을 때만 남은 디렉터리(`/tmp/lucia-run-*`)를 본다(멈춘 것은 깨우지 않는다).
    #[tokio::test]
    async fn antigravity_stop_and_leftovers_use_the_run_dirs() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = std::env::temp_dir().join(format!("lucia-agy-left-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let d = dir.display();
        let script = format!(
            "#!/bin/sh\n\
             case \"$1\" in\n\
               ls) cat '{d}/ls' ;;\n\
               exec) echo \"$2 $3\" >> '{d}/execs'; if [ \"$4\" = \"-c\" ]; then printf '%s\\n' \"$5\" >> '{d}/scripts'; fi ;;\n\
             esac\n\
             exit 0\n"
        );
        let sbx = dir.join("sbx");
        std::fs::write(&sbx, script).unwrap();
        std::fs::set_permissions(&sbx, std::fs::Permissions::from_mode(0o755)).unwrap();
        let runner = agent_runner(&dir, sbx);
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap_or_default();
        let reset = || {
            let _ = std::fs::remove_file(dir.join("execs"));
            let _ = std::fs::remove_file(dir.join("scripts"));
        };

        // 멈춘 Antigravity 샌드박스는 건드리지 않는다.
        std::fs::write(
            dir.join("ls"),
            r#"[{"name":"lucia","status":"running"},{"name":"lucia-agy","status":"stopped"}]"#,
        )
        .unwrap();
        runner.kill_orphans().await;
        assert_eq!(read("execs").trim(), "lucia pkill", "{}", read("execs"));

        // 돌고 있으면 남은 실행 디렉터리를 정리한다.
        reset();
        std::fs::write(
            dir.join("ls"),
            r#"[{"name":"lucia","status":"running"},{"name":"lucia-agy","status":"running"}]"#,
        )
        .unwrap();
        runner.kill_orphans().await;
        assert_eq!(
            read("execs").lines().collect::<Vec<_>>(),
            ["lucia pkill", "lucia-agy sh"]
        );
        assert!(
            read("scripts").contains("set -- /tmp/lucia-run-*"),
            "{}",
            read("scripts")
        );

        // 멈추기: 그 실행의 디렉터리를 정리한다.
        reset();
        runner.tokens.issue(RunId("agent-r1-01".into()));
        runner
            .running
            .lock()
            .unwrap()
            .insert("agent-r1-01".into(), "lucia-agy".into());
        assert!(runner.stop("agent-r1-01").await);
        assert_eq!(read("execs").trim(), "lucia-agy sh");
        assert!(
            read("scripts").contains("/tmp/lucia-run-agent-r1-01"),
            "{}",
            read("scripts")
        );
        assert!(!read("scripts").contains("Bearer"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Antigravity CLI의 실행 요청: run_id가 실리고, 훅 환경·plugin이 없다.
    #[test]
    fn agent_spec_for_antigravity_has_the_run_id_and_no_hook_env() {
        let dir = std::env::temp_dir();
        let runner = agent_runner(&dir, PathBuf::from("/bin/false"));
        let mut agent = crate::agents::AgentRun::for_test("scout");
        agent.harness = HarnessKind::Antigravity;
        agent.sandbox = "lucia-agy".into();
        agent.cap.web_search = true;
        let request = agent_request("agent-r2-03");
        let grants = request.grants().intersect(&agent.cap.policy);
        let spec = runner.agent_spec(&request, &agent, &grants, "tok");
        assert_eq!(spec.run_id, "agent-r2-03");
        let sbx = spec.sbx.unwrap();
        assert_eq!(sbx.sandbox, "lucia-agy");
        assert_eq!(sbx.workdir.as_deref(), Some("/tmp"));
        assert!(sbx.env.is_empty(), "{:?}", sbx.env);
        assert!(spec.plugin_dirs.is_empty());
        // 같은 요청이 Claude Code(상주 VM 나눠 쓰기)면 훅 환경과 plugin이 붙는다.
        agent.harness = HarnessKind::ClaudeCode;
        agent.sandbox = "lucia".into();
        let spec = runner.agent_spec(&request, &agent, &grants, "tok");
        assert_eq!(
            spec.sbx.unwrap().env,
            [("LUCIA_BUILTIN_TOOLS".to_owned(), "WebSearch".to_owned())]
        );
        assert_eq!(spec.plugin_dirs, ["/opt/lucia/plugin"]);
    }
}
