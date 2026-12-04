//! 에이전트 점검(결정 0077 단계 2): `luciad agent-check <id> [--live]`와 관리 화면의 "지금 점검"·"인사 한 번".
//!
//! - 모델 없음: 등록부 값, 하네스를 아는가, 샌드박스가 있는가(`sbx ls --json`), 하네스 버전(`sbx exec … claude
//!   --version`, 멈춘 샌드박스는 깨운다), VM에서 데몬 MCP에 닿는가(토큰 없이 불러 401), 캐릭터 파일. Antigravity CLI는
//!   나눠 쓰는 agy 샌드박스(`[agents] antigravity_sandbox`)에서 보고, 로그인(`agy models`가 목록을 주는가)과 고른 모델이
//!   계정 목록에 있는가를 더 본다(결정 0077 단계 4). 결과를 반영한다:
//!   하네스 버전을 적고, 실패면 확인 필요와 까닭, 통과면 확인 필요를 풀어 켠다(꺼 둔 에이전트는 꺼짐 그대로).
//! - `--live`(모델 사용): 짧은 인사 한 번. 보고만 여는 범위, 비용 상한 [`GREET_BUDGET_USD`], 새 세션. 원장과 활동
//!   기록에 남긴다.

use std::sync::Arc;

use chrono::{DateTime, Utc};
use lucia_runner::HarnessKind;
use lucia_store::{AgentRow, MAIN_AGENT, RunRecord, Store};
use serde::{Deserialize, Serialize};

use super::registry::{self, Registry};
use super::{AgentStatus, DataBoundary, Isolation, Rank};
use crate::agent::{AgentRequest, AgentRunOutcome, AgentRunner, RunProfile, SessionStart};

/// 인사 한 번의 비용 상한(USD) [제안].
pub const GREET_BUDGET_USD: f64 = 0.2;
/// 인사 요청 글.
pub const GREET_PROMPT: &str = "관리 화면에서 사용자가 너를 점검하고 있다. 너의 캐릭터로 자기소개를 한두 문장으로 하고, \
그 글을 report_result(status: done, summary: 자기소개)로 보고하라. 다른 도구는 쓰지 않는다.";

/// 점검 한 줄.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckLine {
    pub ok: bool,
    pub name: String,
    pub detail: String,
}

fn line(ok: bool, name: &str, detail: impl Into<String>) -> CheckLine {
    CheckLine {
        ok,
        name: name.to_owned(),
        detail: detail.into(),
    }
}

/// 점검 결과(모델 없음).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckReport {
    pub at: DateTime<Utc>,
    pub ok: bool,
    pub lines: Vec<CheckLine>,
    /// 읽은 하네스 버전.
    pub version: Option<String>,
}

impl CheckReport {
    /// 첫 실패 줄("이름: 까닭").
    pub fn first_failure(&self) -> Option<String> {
        self.lines
            .iter()
            .find(|l| !l.ok)
            .map(|l| format!("{}: {}", l.name, l.detail))
    }

    /// 터미널에 찍을 줄.
    pub fn print_lines(&self) -> Vec<String> {
        self.lines
            .iter()
            .map(|l| {
                format!(
                    "{} {:<16} {}",
                    if l.ok { "✓" } else { "✗" },
                    l.name,
                    l.detail
                )
            })
            .collect()
    }
}

/// 마지막 인사 결과.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GreetRecord {
    pub at: DateTime<Utc>,
    pub ok: bool,
    /// 보고 글이나 실패 까닭.
    pub text: String,
    pub cost_usd: f64,
}

/// 저장소에 두는 마지막 점검·인사(설정 `agents.check.<id>`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CheckRecord {
    #[serde(default)]
    pub check: Option<CheckReport>,
    #[serde(default)]
    pub live: Option<GreetRecord>,
}

/// 저장된 마지막 점검·인사.
pub fn stored(store: &Store, id: &str) -> CheckRecord {
    store
        .setting(&registry::check_key(id))
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn save_record(store: &Store, id: &str, record: &CheckRecord, now: DateTime<Utc>) {
    if let Ok(raw) = serde_json::to_string(record) {
        let _ = store.set_setting(&registry::check_key(id), &raw, now);
    }
}

/// 등록부 값을 다시 검증한다(저장소는 CHECK만 지킨다). 까닭 목록(비면 통과).
pub fn row_problems(row: &AgentRow) -> Vec<String> {
    let mut out = Vec::new();
    if let Err(e) = super::validate_id(&row.id) {
        out.push(e);
    }
    if Rank::parse(&row.rank).is_none_or(|r| r == Rank::Main) {
        out.push(format!("서열 {}", row.rank));
    }
    if Isolation::parse(&row.isolation).is_none() {
        out.push(format!("격리 {}", row.isolation));
    }
    if let Err(e) = super::validate_intro(&row.intro) {
        out.push(e);
    }
    if let Some(h) = HarnessKind::parse(&row.harness) {
        if row.isolation == Isolation::Own.id() && !registry::own_isolation(h) {
            out.push(format!("{}는 자기 샌드박스로 돌 수 없다", h.label()));
        }
        if let Err(e) = super::validate_model(h, row.model.as_deref()) {
            out.push(e);
        }
        if let Err(e) = super::validate_effort(h, row.effort.as_deref()) {
            out.push(e);
        }
        if DataBoundary::parse(&row.data_boundary)
            .is_none_or(|b| !registry::boundaries_for(h).contains(&b))
        {
            out.push(format!("자료 경계 {}", row.data_boundary));
        }
    }
    for t in &row.tools {
        if !super::AGENT_TOOLS.iter().any(|a| a.id == t) {
            out.push(format!("모르는 도구 {t}"));
        }
    }
    if crate::tools::Grade::parse(&row.max_grade).is_none_or(|g| !super::AGENT_GRADES.contains(&g))
    {
        out.push(format!("최대 등급 {}", row.max_grade));
    }
    out
}

/// 호스트에서 사용자가 Antigravity CLI에 로그인하는 명령(Google OAuth). `SSH_CLIENT`를 주면 agy가 브라우저를 열지 않고
/// 주소를 찍어 준다(원격 로그인 흐름).
pub fn agy_login_command(sandbox: &str) -> String {
    format!(
        "sbx exec -it -e SSH_CLIENT='127.0.0.1 0 0' -e {} {sandbox} {}",
        super::sandbox::AGY_ENV,
        lucia_runner::harness::antigravity::AGY_BIN
    )
}

/// Antigravity CLI의 로그인·모델 줄(모델을 부르지 않는다): `agy models`가 목록을 주면 로그인된 것이다.
async fn antigravity_lines(reg: &Registry, row: &AgentRow, sandbox: &str) -> Vec<CheckLine> {
    use lucia_runner::harness::antigravity::ModelsError;
    match reg.sandboxes.agy_models(sandbox).await {
        Ok(list) => {
            let model = match row
                .model
                .as_deref()
                .map(str::trim)
                .filter(|m| !m.is_empty())
            {
                None => line(true, "모델", "기본 모델(Antigravity가 정한다)"),
                Some(m) => match list.iter().find(|(slug, _)| slug == m) {
                    Some((_, label)) => line(true, "모델", format!("{m} ({label})")),
                    None => line(
                        false,
                        "모델",
                        format!(
                            "{m}이(가) 이 계정의 모델 목록에 없다(하네스 구역에서 다른 모델을 고른다)"
                        ),
                    ),
                },
            };
            vec![
                line(
                    true,
                    "로그인",
                    format!("Google 계정으로 로그인됨(모델 {}개)", list.len()),
                ),
                model,
            ]
        }
        Err(ModelsError::SignIn) => vec![line(
            false,
            "로그인",
            format!(
                "Antigravity CLI에 로그인하지 않았다. 호스트에서 {}를 열어 Google 계정으로 로그인한다",
                agy_login_command(sandbox)
            ),
        )],
        Err(ModelsError::Other(e)) => vec![line(
            false,
            "로그인",
            format!("모델 목록을 읽지 못해 로그인을 확인하지 못했다: {e}"),
        )],
    }
}

/// 점검을 돌린다(모델 없음). 반영은 하지 않는다.
pub async fn run(reg: &Registry, id: &str, now: DateTime<Utc>) -> Result<CheckReport, String> {
    let row = reg.live(id)?;
    let mut lines = Vec::new();
    let problems = row_problems(&row);
    lines.push(line(
        problems.is_empty(),
        "등록부 값",
        if problems.is_empty() {
            "검증을 통과했다".to_owned()
        } else {
            format!("맞지 않는 값: {}", problems.join(", "))
        },
    ));
    let harness = HarnessKind::parse(&row.harness);
    lines.push(match harness {
        Some(h) => line(
            true,
            "하네스",
            format!("{} ({})", h.label(), h.provider().label()),
        ),
        None => line(false, "하네스", format!("모르는 하네스: {}", row.harness)),
    });
    // 도는 샌드박스: 자기 샌드박스면 그것, 나눠 쓰면 그 하네스의 나눠 쓰는 샌드박스(Claude Code는 상주 샌드박스,
    // Antigravity CLI는 설정 [agents] antigravity_sandbox).
    let sandbox = match Isolation::parse(&row.isolation) {
        Some(Isolation::Own) => row.sandbox.clone().filter(|s| !s.is_empty()),
        Some(Isolation::Shared) => Some(harness.map_or_else(
            || reg.env.resident_sandbox.clone(),
            |h| reg.env.shared_sandbox(h),
        )),
        None => None,
    };
    let mut version = None;
    match &sandbox {
        None => lines.push(line(
            false,
            "샌드박스",
            "자기 샌드박스를 아직 만들지 않았다(지우고 다시 만들거나 관리자에게)",
        )),
        Some(name) => match reg.sandboxes.find(name).await {
            Err(e) => lines.push(line(false, "샌드박스", format!("sbx ls 실패: {e}"))),
            Ok(None) if harness == Some(HarnessKind::Antigravity) => lines.push(line(
                false,
                "샌드박스",
                format!(
                    "{name}이(가) 없다. deploy/create-agy-sandbox.sh로 만들고 그 안에서 Google 계정으로 로그인합니다\
                     (이 설정: LUCIA_AGY_SANDBOX={name} LUCIA_MCP_PORT={})",
                    reg.sandboxes.mcp_port
                ),
            )),
            Ok(None) => lines.push(line(false, "샌드박스", format!("{name}이(가) 없다"))),
            Ok(Some(listed)) => {
                let woke = !listed.running;
                lines.push(line(
                    true,
                    "샌드박스",
                    if woke {
                        format!("{name} 있음(멈춰 있어 아래 확인이 깨운다)")
                    } else {
                        format!("{name} 있음(도는 중)")
                    },
                ));
                if let Some(h) = harness {
                    match reg.sandboxes.harness_version(name, h).await {
                        Ok(v) => {
                            let changed = row
                                .harness_version
                                .as_deref()
                                // 예전 꼴(`2.1.325 (Claude Code)`)로 적힌 값도 번호로 견준다.
                                .filter(|old| old.split_whitespace().next() != Some(v.as_str()))
                                .map(|old| format!(", 전에 본 버전 {old}에서 바뀌었다"))
                                .unwrap_or_default();
                            lines.push(line(
                                true,
                                "하네스 버전",
                                format!(
                                    "{v}{changed}{}",
                                    if woke {
                                        " (멈춘 샌드박스를 깨웠다)"
                                    } else {
                                        ""
                                    }
                                ),
                            ));
                            version = Some(v);
                        }
                        Err(e) => {
                            lines.push(line(false, "하네스 버전", format!("읽지 못했다: {e}")))
                        }
                    }
                    if h == HarnessKind::Antigravity {
                        lines.extend(antigravity_lines(reg, &row, name).await);
                    }
                }
                lines.push(match reg.sandboxes.mcp_status(name, &reg.mcp_url).await {
                    Ok(code) if code == "401" => line(
                        true,
                        "데몬 MCP",
                        format!("{}에 닿는다(토큰 없이 401)", reg.mcp_url),
                    ),
                    Ok(code) if code == "000" => line(
                        false,
                        "데몬 MCP",
                        format!(
                            "{}에 닿지 않는다(000): 데몬이 떠 있지 않거나 샌드박스 정책이 MCP 포트를 막는다",
                            reg.mcp_url
                        ),
                    ),
                    Ok(code) => line(
                        false,
                        "데몬 MCP",
                        format!("{}: 토큰 없이 {code}(401이어야 한다)", reg.mcp_url),
                    ),
                    Err(e) => line(false, "데몬 MCP", format!("확인하지 못했다: {e}")),
                });
            }
        },
    }
    let path = super::character_path(&reg.env.data_dir, &row.id);
    lines.push(match std::fs::read_to_string(&path) {
        Ok(text) if text.trim().is_empty() => line(
            false,
            "캐릭터 파일",
            format!("{}: 비어 있다", path.display()),
        ),
        Ok(text) if text.len() > crate::character::MAX_BYTES => line(
            false,
            "캐릭터 파일",
            format!(
                "{}: {}바이트로 상한({})을 넘는다",
                path.display(),
                text.len(),
                crate::character::MAX_BYTES
            ),
        ),
        Ok(text) => line(
            true,
            "캐릭터 파일",
            format!("{} ({}바이트)", path.display(), text.len()),
        ),
        Err(e) => line(false, "캐릭터 파일", format!("{}: {e}", path.display())),
    });
    Ok(CheckReport {
        at: now,
        ok: lines.iter().all(|l| l.ok),
        lines,
        version,
    })
}

/// 점검 결과를 반영한다: 하네스 버전, 상태(꺼 둔 에이전트는 꺼짐 그대로, 까닭만 고친다), 마지막 점검, 활동 기록.
pub fn apply(store: &Store, id: &str, report: &CheckReport, now: DateTime<Utc>) {
    let Ok(Some(row)) = store.agent(id) else {
        return;
    };
    if row.deleted_at.is_some() || row.id == MAIN_AGENT {
        return;
    }
    if let Some(v) = &report.version {
        let _ = store.set_agent_harness_version(id, Some(v), now);
    }
    let reason = report.first_failure().unwrap_or_default();
    let reason: String = reason.chars().take(300).collect();
    let status = match AgentStatus::parse(&row.status) {
        Some(AgentStatus::Off) => AgentStatus::Off,
        _ if report.ok => AgentStatus::On,
        _ => AgentStatus::Attention,
    };
    let _ = store.set_agent_status(id, status.id(), &reason, now);
    let mut record = stored(store, id);
    record.check = Some(report.clone());
    save_record(store, id, &record, now);
    let _ = store.add_activity(
        "agent_check",
        &if report.ok {
            format!("에이전트 {id} 점검: 통과")
        } else {
            format!("에이전트 {id} 점검: 실패({reason})")
        },
        None,
        now,
    );
}

/// 점검을 돌리고 반영한다.
pub async fn run_and_apply(
    reg: &Registry,
    id: &str,
    now: DateTime<Utc>,
) -> Result<CheckReport, String> {
    let report = run(reg, id, now).await?;
    apply(
        &reg.store.lock().expect("store lock"),
        id,
        &report,
        Utc::now(),
    );
    Ok(report)
}

// ---------- 인사 한 번(모델 사용) ----------

/// 다른 에이전트를 돌리는 실행기(관리 화면이 쥔다). 데몬은 엔진의 실행기를 붙이고, 시험은 가짜를 붙인다.
pub trait AgentRuns: Send + Sync {
    fn run_agent_boxed(
        &self,
        request: AgentRequest,
        agent: Arc<super::AgentRun>,
    ) -> crate::browser::BoxFut<'_, AgentRunOutcome>;
}

impl<R: AgentRunner> AgentRuns for R {
    fn run_agent_boxed(
        &self,
        request: AgentRequest,
        agent: Arc<super::AgentRun>,
    ) -> crate::browser::BoxFut<'_, AgentRunOutcome> {
        Box::pin(AgentRunner::run_agent(self, request, agent))
    }
}

/// 엔진이 쥔 실행기를 쓴다(데몬이 관리 화면에 붙인다).
pub struct EngineRuns<R, C>(pub Arc<crate::engine::Engine<R, C>>);

impl<R: AgentRunner, C: lucia_channel::ChannelAdapter> AgentRuns for EngineRuns<R, C> {
    fn run_agent_boxed(
        &self,
        request: AgentRequest,
        agent: Arc<super::AgentRun>,
    ) -> crate::browser::BoxFut<'_, AgentRunOutcome> {
        Box::pin(AgentRunner::run_agent(self.0.runner(), request, agent))
    }
}

/// 인사 한 번을 돌리고 남긴다(원장·활동 기록·마지막 인사). `origin`은 원장의 출처(`admin`·`cli`).
pub async fn greet(
    reg: &Registry,
    runs: &dyn AgentRuns,
    id: &str,
    origin: &str,
) -> Result<GreetRecord, String> {
    if id == MAIN_AGENT {
        return Err(registry::MAIN_REFUSED.into());
    }
    let agent = {
        let store = reg.store.lock().expect("store lock");
        super::resolve(&store, &reg.env, id, super::Purpose::Check)?
    };
    let started = Utc::now();
    let run_id = format!(
        "agent-check-{id}-{}",
        &uuid::Uuid::new_v4().simple().to_string()[..8]
    );
    let request = AgentRequest {
        run_id: run_id.clone(),
        session: SessionStart::New(uuid::Uuid::new_v4()),
        model: agent.model.clone().unwrap_or_default(),
        prompt: GREET_PROMPT.to_owned(),
        blocks: Vec::new(),
        events: None,
        // 보고만 연다(에이전트 상한과 겹쳐도 보고뿐이다).
        profile: RunProfile::ReportOnly,
        target: None,
        budget_usd: Some(GREET_BUDGET_USD),
        code_mode: false,
        // 다른 에이전트에게는 Agents 갈래가 없다(깊이 1).
        agents: false,
    };
    let outcome = runs.run_agent_boxed(request, Arc::new(agent)).await;
    let finished = Utc::now();
    let response = &outcome.response;
    let report = response
        .single_report()
        .map(|r| r.summary.trim().to_owned());
    let (ok, text) = match (&response.error, report) {
        (None, Some(summary)) if !summary.is_empty() => (true, summary),
        (Some(e), _) => (false, e.clone()),
        (None, _) => (false, "보고(report_result) 없이 끝났다".to_owned()),
    };
    let text = crate::mask::global().mask(&text);
    let u = &response.usage;
    let store = reg.store.lock().expect("store lock");
    let _ = store.record_run(&RunRecord {
        run_id: run_id.clone(),
        origin: origin.to_owned(),
        purpose: "agent_check".to_owned(),
        started_at: started,
        finished_at: finished,
        called_model: u.input_tokens
            + u.output_tokens
            + u.cache_read_tokens
            + u.cache_creation_tokens
            > 0,
        model: u.model.clone(),
        session_id: outcome.session.clone(),
        input_tokens: u.input_tokens,
        output_tokens: u.output_tokens,
        cache_read_tokens: u.cache_read_tokens,
        cache_creation_tokens: u.cache_creation_tokens,
        context_tokens: u.context_tokens,
        cost_usd: u.cost_usd,
        duration_ms: u.duration_ms,
        outcome: if ok { "ok" } else { "error" }.to_owned(),
        detail: (!ok).then(|| text.clone()),
        num_turns: u.num_turns,
        tool_calls: response.tool_calls.len() as u32,
    });
    let _ = store.set_ledger_agent(&run_id, id);
    if let Some(v) = &outcome.harness_version {
        let _ = store.set_agent_harness_version(id, Some(v), finished);
    }
    // 인증 실패는 쓸 수 없는 상태다(꺼 둔 에이전트는 그대로).
    if outcome.fail == Some(lucia_runner::FailKind::Auth)
        && let Ok(Some(row)) = store.agent(id)
        && row.status != AgentStatus::Off.id()
    {
        let _ = store.set_agent_status(
            id,
            AgentStatus::Attention.id(),
            "하네스 인증이 실패했다(로그인을 확인한다)",
            finished,
        );
    }
    let greet = GreetRecord {
        at: finished,
        ok,
        text: text.chars().take(2000).collect(),
        cost_usd: u.cost_usd,
    };
    let mut record = stored(&store, id);
    record.live = Some(greet.clone());
    save_record(&store, id, &record, finished);
    let _ = store.add_activity(
        "agent_greet",
        &format!(
            "에이전트 {id} 인사 한 번: {}",
            if ok {
                "보고 받음".to_owned()
            } else {
                format!("실패({})", greet.text.chars().take(200).collect::<String>())
            }
        ),
        Some(&run_id),
        finished,
    );
    Ok(greet)
}

// ---------- 명령 `luciad agent-check` ----------

/// `luciad agent-check <id> [--live]`. 저장소를 열어 마이그레이션하므로 운영 설정으로 돌리지 않는다.
///
/// 점검의 "데몬 MCP" 줄이 서버를 보게, 실행기·데몬 MCP·보고함을 `luciad ask`처럼 이 명령 안에서 먼저 띄운다. 같은
/// MCP 포트를 다른 데몬이 쥐고 있으면 모델 없는 점검은 그 서버로 하고, `--live`는 멈춘다(인사의 실행별 토큰은 이
/// 명령의 서버에만 있다).
pub async fn cmd(cfg: &crate::config::Config, id: &str, live: bool) -> anyhow::Result<()> {
    let store = crate::app::open_store(cfg)?;
    let reg = Registry::from_config(cfg, store.clone());
    let runtime = match crate::dev_runtime(cfg).await {
        Ok(r) => Some(r),
        Err(err) => {
            let text = format!("{err:#}");
            let taken = text.contains("Address already in use") || text.contains("os error 98");
            if !taken {
                return Err(err);
            }
            anyhow::ensure!(
                !live,
                "데몬 MCP 포트 {}를 이미 다른 프로세스가 쥐고 있다(운영 데몬일 수 있다). \
                 --live는 이 명령 안에서 MCP 서버를 띄우므로 [mcp] bind가 다른 개발 설정으로 돌린다: {text}",
                cfg.mcp.bind
            );
            println!(
                "데몬 MCP 포트 {}를 다른 데몬이 쥐고 있어 그 서버로 확인한다",
                cfg.mcp.bind
            );
            None
        }
    };
    let result = check_and_greet(&reg, runtime.as_ref().map(|(r, _)| r), id, live).await;
    if let Some((runtime, _handle)) = &runtime {
        runtime.mcp.cancel.cancel();
    }
    result
}

async fn check_and_greet(
    reg: &Registry,
    runtime: Option<&crate::app::Runtime<lucia_channel::memory::MemoryChannel>>,
    id: &str,
    live: bool,
) -> anyhow::Result<()> {
    let report = run_and_apply(reg, id, Utc::now())
        .await
        .map_err(|e| anyhow::anyhow!(e))?;
    println!("에이전트 {id} 점검(모델 없음)");
    for l in report.print_lines() {
        println!("{l}");
    }
    let row = reg.store.lock().expect("store lock").agent(id)?;
    if let Some(row) = &row {
        let status = AgentStatus::parse(&row.status)
            .map_or_else(|| row.status.clone(), |s| s.label().to_owned());
        if row.status_reason.is_empty() {
            println!("상태: {status}");
        } else {
            println!("상태: {status}({})", row.status_reason);
        }
    }
    if let (true, Some(runtime)) = (live, runtime) {
        println!("인사 한 번(모델 사용, 비용 상한 ${GREET_BUDGET_USD})…");
        let greet = greet(reg, runtime.engine.runner(), id, "cli")
            .await
            .map_err(|e| anyhow::anyhow!(e))?;
        println!(
            "{} 인사: {} (${:.4})",
            if greet.ok { "✓" } else { "✗" },
            greet.text,
            greet.cost_usd
        );
        anyhow::ensure!(greet.ok, "인사가 실패했다");
    }
    anyhow::ensure!(report.ok, "점검 실패가 있다");
    Ok(())
}

// ---------- `luciad check` ----------

/// `luciad check`의 에이전트 줄: 확인 필요인 에이전트마다 한 줄(모델·sbx 없이 저장소만 본다).
pub fn attention_lines(store: &Store) -> Vec<(String, String)> {
    store
        .agents()
        .unwrap_or_default()
        .into_iter()
        .filter(|r| r.id != MAIN_AGENT && r.status == AgentStatus::Attention.id())
        .map(|r| {
            (
                format!("{}({})", r.name, r.id),
                if r.status_reason.is_empty() {
                    "확인 필요".to_owned()
                } else {
                    r.status_reason
                },
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::{AgentResponse, RunUsage};
    use crate::mcp::{ReportResult, ReportStatus};

    struct FakeRuns {
        outcome: AgentRunOutcome,
        seen: std::sync::Mutex<Vec<(AgentRequest, String)>>,
    }

    impl AgentRuns for FakeRuns {
        fn run_agent_boxed(
            &self,
            request: AgentRequest,
            agent: Arc<super::super::AgentRun>,
        ) -> crate::browser::BoxFut<'_, AgentRunOutcome> {
            self.seen.lock().unwrap().push((request, agent.id.clone()));
            let outcome = self.outcome.clone();
            Box::pin(async move { outcome })
        }
    }

    fn reported(summary: &str) -> AgentRunOutcome {
        AgentRunOutcome {
            response: AgentResponse {
                reports: vec![ReportResult {
                    status: ReportStatus::Done,
                    summary: summary.into(),
                    details: None,
                    attachments: Vec::new(),
                    blocked: None,
                }],
                usage: RunUsage {
                    model: Some("claude-sonnet".into()),
                    input_tokens: 10,
                    output_tokens: 20,
                    cost_usd: 0.01,
                    num_turns: 1,
                    ..RunUsage::default()
                },
                error: None,
                session_missing: false,
                compaction: None,
                tool_calls: Vec::new(),
            },
            fail: None,
            harness_version: Some("2.1.334 (Claude Code)".into()),
            session: Some("s-1".into()),
        }
    }

    #[tokio::test]
    async fn greet_runs_report_only_with_a_budget_and_records_the_ledger() {
        let s = super::super::registry::tests::setup();
        let now = Utc::now();
        s.reg
            .create(
                &super::super::registry::tests::input("helper", "shared"),
                now,
            )
            .await
            .unwrap();
        let runs = FakeRuns {
            outcome: reported("안녕하세요, 조수입니다."),
            seen: Default::default(),
        };
        let first = greet(&s.reg, &runs, "helper", "admin").await.unwrap();
        assert!(first.ok);
        assert_eq!(first.text, "안녕하세요, 조수입니다.");
        let (request, agent) = runs.seen.lock().unwrap().remove(0);
        assert_eq!(agent, "helper");
        assert_eq!(request.profile, RunProfile::ReportOnly);
        assert_eq!(request.budget_usd, Some(GREET_BUDGET_USD));
        assert!(matches!(request.session, SessionStart::New(_)));
        assert_eq!(request.model, "sonnet");
        {
            let store = s.reg.store.lock().unwrap();
            assert!(
                (store
                    .agent_spend_since("helper", now - chrono::Duration::hours(1))
                    .unwrap()
                    - 0.01)
                    .abs()
                    < 1e-9
            );
            assert_eq!(
                stored(&store, "helper").live.unwrap().text,
                "안녕하세요, 조수입니다."
            );
            let acts = store.recent_activity(20).unwrap();
            assert!(
                acts.iter()
                    .any(|a| a.kind == "agent_greet" && a.summary.contains("보고 받음"))
            );
        }

        // 보고가 없거나 인증이 실패하면 실패로 남고, 인증 실패는 확인 필요가 된다.
        let mut failed = AgentRunOutcome::error("로그인이 필요하다");
        failed.fail = Some(lucia_runner::FailKind::Auth);
        let runs = FakeRuns {
            outcome: failed,
            seen: Default::default(),
        };
        let second = greet(&s.reg, &runs, "helper", "cli").await.unwrap();
        assert!(!second.ok);
        let row = s
            .reg
            .store
            .lock()
            .unwrap()
            .agent("helper")
            .unwrap()
            .unwrap();
        assert_eq!(row.status, "attention");
        assert!(greet(&s.reg, &runs, MAIN_AGENT, "cli").await.is_err());
    }

    /// Antigravity CLI의 점검(가짜 sbx): 샌드박스 없음 → 로그인 안 됨 → 고른 모델이 계정에 없음 → 다 됨.
    #[tokio::test]
    async fn antigravity_check_sees_the_sandbox_the_login_and_the_model() {
        use super::super::registry::tests::{LS_WITH_AGY, agy_input, setup};
        let s = setup();
        let created = s.reg.create(&agy_input("scout"), Utc::now()).await.unwrap();
        let report = created.check.unwrap();
        assert!(!report.ok);
        let why = report.first_failure().unwrap();
        assert!(why.starts_with("샌드박스: lucia-agy이(가) 없다"), "{why}");
        assert!(why.contains("deploy/create-agy-sandbox.sh"), "{why}");
        assert!(
            why.contains("LUCIA_AGY_SANDBOX=lucia-agy LUCIA_MCP_PORT=47820"),
            "{why}"
        );
        let row = s.reg.store.lock().unwrap().agent("scout").unwrap().unwrap();
        assert_eq!(row.status, "attention");

        // 샌드박스는 있지만 로그인 전: 사용자가 할 명령을 알려 준다.
        s.fake.set_ls(LS_WITH_AGY);
        s.fake.set(
            "agy-models",
            "Error: Please sign in to view available models. Launch the CLI without arguments to sign in.\n",
        );
        let report = run_and_apply(&s.reg, "scout", Utc::now()).await.unwrap();
        assert!(!report.ok);
        let login = report.lines.iter().find(|l| l.name == "로그인").unwrap();
        assert!(!login.ok);
        assert!(
            login.detail.contains(
                "sbx exec -it -e SSH_CLIENT='127.0.0.1 0 0' -e AGY_CLI_DISABLE_AUTO_UPDATE=true lucia-agy /home/agent/.local/bin/agy"
            ),
            "{}",
            login.detail
        );
        assert!(
            report.lines.iter().all(|l| l.name != "모델"),
            "로그인 전에는 모델을 모른다"
        );
        let row = s.reg.store.lock().unwrap().agent("scout").unwrap().unwrap();
        assert!(
            row.status_reason.starts_with("로그인: "),
            "{}",
            row.status_reason
        );

        // 로그인했지만 고른 모델이 계정 목록에 없다.
        s.fake
            .set("agy-models", "gemini-4-neon-high\tGemini 4 Neon (High)\n");
        let report = run_and_apply(&s.reg, "scout", Utc::now()).await.unwrap();
        assert!(!report.ok);
        assert_eq!(
            report.first_failure().unwrap(),
            "모델: gemini-4-hydrogen-high이(가) 이 계정의 모델 목록에 없다(하네스 구역에서 다른 모델을 고른다)"
        );

        // 다 됨: 켜진다.
        s.fake.set(
            "agy-models",
            "gemini-4-neon-high\tGemini 4 Neon (High)\ngemini-4-hydrogen-high\tGemini 4 Hydrogen (High)\n",
        );
        let report = run_and_apply(&s.reg, "scout", Utc::now()).await.unwrap();
        assert!(report.ok, "{:?}", report.lines);
        let names: Vec<&str> = report.lines.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "등록부 값",
                "하네스",
                "샌드박스",
                "하네스 버전",
                "로그인",
                "모델",
                "데몬 MCP",
                "캐릭터 파일"
            ]
        );
        let detail = |name: &str| {
            report
                .lines
                .iter()
                .find(|l| l.name == name)
                .unwrap()
                .detail
                .clone()
        };
        assert_eq!(detail("하네스"), "Antigravity CLI (Google)");
        assert_eq!(detail("로그인"), "Google 계정으로 로그인됨(모델 2개)");
        assert_eq!(
            detail("모델"),
            "gemini-4-hydrogen-high (Gemini 4 Hydrogen (High))"
        );
        assert_eq!(report.version.as_deref(), Some("1.5.23"));
        let row = s.reg.store.lock().unwrap().agent("scout").unwrap().unwrap();
        assert_eq!(
            (row.status.as_str(), row.status_reason.as_str()),
            ("on", "")
        );

        // 등록부 값: Antigravity CLI가 자기 샌드박스로 적혀 있으면 문제로 본다.
        let mut own = row.clone();
        own.isolation = "own".into();
        assert!(
            row_problems(&own)
                .iter()
                .any(|p| p.contains("자기 샌드박스로 돌 수 없다")),
            "{:?}",
            row_problems(&own)
        );
        assert!(row_problems(&row).is_empty(), "{:?}", row_problems(&row));
    }

    #[test]
    fn attention_lines_name_each_agent_once() {
        let store = Store::open_in_memory().unwrap();
        assert!(attention_lines(&store).is_empty());
    }
}
