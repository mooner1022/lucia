//! 등록부 쓰기(결정 0077 단계 2): 만들기, 구역별 고치기, 켜기·끄기, 지우기, 캐릭터, 프로필 그림.
//!
//! 고치는 길은 관리 화면뿐이다(에이전트에게는 등록부를 고치는 도구가 없다, 계획서 4.2). `lucia` 줄은 여기서 고치지
//! 않는다: 이름·그림·캐릭터·모델은 지금의 화면("캐릭터", "초기 설정")이 고친다. 모든 고침은 활동 기록에 남는다.

use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Utc};
use lucia_runner::HarnessKind;
use lucia_store::{AgentError, AgentIntro, AgentRow, MAIN_AGENT, Store};

use super::sandbox::{self, AgentSandboxes};
use super::{AGENT_GRADES, AGENT_TOOLS, AgentStatus, DataBoundary, Isolation, Rank};
use crate::tools::Grade;

/// Lucia 줄을 고치려 할 때의 글.
pub const MAIN_REFUSED: &str = "Lucia는 이 화면에서 고치지 않습니다. 캐릭터는 ‘캐릭터’, 이름·그림은 ‘초기 설정’ 화면에서 고칩니다.";

/// 한도의 기본값과 범위 [제안]. 방 하나의 예산은 개발 위임과 같고(계획서 4.15), 실행 한 번의 시간은 작업 세션과 같다.
pub mod limits {
    pub const ROOM_BUDGET_DEFAULT: f64 = 3.0;
    pub const ROOM_BUDGET_MIN: f64 = 0.1;
    pub const ROOM_BUDGET_MAX: f64 = 20.0;
    pub const RUN_TIMEOUT_DEFAULT: i64 = 1800;
    pub const RUN_TIMEOUT_MIN: i64 = 60;
    pub const RUN_TIMEOUT_MAX: i64 = 3600;
    pub const DAILY_BUDGET_MIN: f64 = 0.1;
    pub const DAILY_BUDGET_MAX: f64 = 50.0;
}

/// 저장소 설정 키: 에이전트의 마지막 점검 결과(JSON, [`super::check::CheckRecord`]).
pub fn check_key(id: &str) -> String {
    format!("agents.check.{id}")
}

/// 이 하네스가 Lucia와 같은 제공자인가(지금 Lucia는 Claude Code, Anthropic).
pub fn same_provider(harness: HarnessKind) -> bool {
    harness.provider() == HarnessKind::ClaudeCode.provider()
}

/// 이 하네스가 자기 샌드박스(`isolation = own`)로 돌 수 있는가. Antigravity CLI는 아직 아니다: 로그인 토큰이 VM마다
/// 따로 있어 샌드박스를 만들 때마다 사용자가 로그인해야 한다(사용자 결정 2026-12-04).
pub fn own_isolation(harness: HarnessKind) -> bool {
    match harness {
        HarnessKind::ClaudeCode => true,
        HarnessKind::Antigravity => false,
    }
}

/// 자기 샌드박스를 고를 수 없는 하네스에 대한 글(사용자가 읽는다). `shared`는 그 하네스의 나눠 쓰는 샌드박스 이름.
pub fn own_refused(harness: HarnessKind, shared: &str) -> String {
    format!(
        "{}는 로그인 토큰이 VM마다 따로 있어 지금은 나눠 쓰기({shared})만 됩니다.",
        harness.label()
    )
}

/// 저장할 수 있는 자료 경계. 같은 제공자에는 묻기가 없다(묻기 카드는 다른 제공자가 들어오는 단계 4의 일이라, 쓰지
/// 못하는 설정을 고를 수 있게 두지 않는다).
pub fn boundaries_for(harness: HarnessKind) -> &'static [DataBoundary] {
    if same_provider(harness) {
        &[DataBoundary::Allow, DataBoundary::Block]
    } else {
        &DataBoundary::ALL
    }
}

/// 자료 경계의 기본값: 같은 제공자면 허용, 아니면 묻기(계획서 4.12).
pub fn default_boundary(harness: HarnessKind) -> DataBoundary {
    if same_provider(harness) {
        DataBoundary::Allow
    } else {
        DataBoundary::Ask
    }
}

// ---------- 입력 ----------

/// 프로필 구역(이름·서열).
#[derive(Debug, Clone, Default)]
pub struct ProfileInput {
    pub name: String,
    pub rank: String,
}

/// 하네스 구역(종류·모델·노력). 모델·노력은 빈 글이면 하네스 기본.
#[derive(Debug, Clone, Default)]
pub struct HarnessInput {
    pub harness: String,
    pub model: String,
    pub effort: String,
}

/// 권한 구역(켠 도구·최대 등급·자료 경계).
#[derive(Debug, Clone, Default)]
pub struct PermissionsInput {
    pub tools: Vec<String>,
    pub max_grade: String,
    pub data_boundary: String,
}

/// 한도 구역(폼의 글 그대로). 방 예산·실행 시간은 비우면 기본값, 하루 예산은 비우면 끈다.
#[derive(Debug, Clone, Default)]
pub struct LimitsInput {
    pub room_budget_usd: String,
    pub run_timeout_secs: String,
    pub daily_budget_usd: String,
}

/// 만들기 입력.
#[derive(Debug, Clone, Default)]
pub struct NewAgent {
    pub id: String,
    pub profile: ProfileInput,
    pub intro: AgentIntro,
    pub harness: HarnessInput,
    pub isolation: String,
    /// 자기 샌드박스의 메모리(MiB, 글). 비우면 기본.
    pub memory_mib: String,
    pub permissions: PermissionsInput,
    pub limits: LimitsInput,
    /// 첫 캐릭터. 비우면 중립 틀.
    pub character: String,
}

// ---------- 검증 ----------

/// 서열: 상위·하위만(주는 Lucia뿐이다).
pub fn validate_rank(rank: &str) -> Result<Rank, String> {
    match Rank::parse(rank.trim()) {
        Some(r @ (Rank::Superior | Rank::Subordinate)) => Ok(r),
        _ => Err("서열은 상위나 하위 가운데 고릅니다.".into()),
    }
}

/// 하네스·모델·노력. (하네스, 모델, 노력)을 돌려준다.
pub fn validate_harness(
    input: &HarnessInput,
) -> Result<(HarnessKind, Option<String>, Option<String>), String> {
    let harness = HarnessKind::parse(input.harness.trim()).ok_or_else(|| {
        let ids: Vec<&str> = HarnessKind::ALL.iter().map(|h| h.id()).collect();
        format!("모르는 하네스입니다. {} 중에서 고릅니다.", ids.join(", "))
    })?;
    let model = super::validate_model(harness, Some(&input.model))?;
    let effort = super::validate_effort(harness, Some(&input.effort))?;
    Ok((harness, model, effort))
}

/// 켠 도구(목록 순서로, 겹침 없이), 최대 등급, 자료 경계.
pub fn validate_permissions(
    harness: HarnessKind,
    input: &PermissionsInput,
) -> Result<(Vec<String>, Grade, DataBoundary), String> {
    for t in &input.tools {
        if !AGENT_TOOLS.iter().any(|a| a.id == t) {
            return Err(format!("모르는 도구입니다: {t}"));
        }
    }
    let tools: Vec<String> = AGENT_TOOLS
        .iter()
        .filter(|a| input.tools.iter().any(|t| t == a.id))
        .map(|a| a.id.to_owned())
        .collect();
    let grade = Grade::parse(input.max_grade.trim())
        .filter(|g| AGENT_GRADES.contains(g))
        .ok_or("최대 등급은 읽기나 로컬 쓰기 가운데 고릅니다.")?;
    let allowed = boundaries_for(harness);
    let boundary = DataBoundary::parse(input.data_boundary.trim())
        .filter(|b| allowed.contains(b))
        .ok_or_else(|| {
            let labels: Vec<&str> = allowed.iter().map(|b| b.label()).collect();
            format!("자료 경계는 {} 가운데 고릅니다.", labels.join("·"))
        })?;
    Ok((tools, grade, boundary))
}

fn parse_f64(label: &str, text: &str, min: f64, max: f64) -> Result<Option<f64>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let v: f64 = text
        .parse()
        .ok()
        .filter(|v: &f64| v.is_finite())
        .ok_or_else(|| format!("{label}은(는) 숫자로 적습니다."))?;
    if !(min..=max).contains(&v) {
        return Err(format!("{label}은(는) {min}~{max} 사이입니다."));
    }
    Ok(Some(v))
}

fn parse_i64(label: &str, text: &str, min: i64, max: i64) -> Result<Option<i64>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let v: i64 = text
        .parse()
        .map_err(|_| format!("{label}은(는) 정수로 적습니다."))?;
    if !(min..=max).contains(&v) {
        return Err(format!("{label}은(는) {min}~{max} 사이입니다."));
    }
    Ok(Some(v))
}

/// 한도: (방 예산, 실행 시간, 하루 예산).
pub fn validate_limits(input: &LimitsInput) -> Result<(f64, i64, Option<f64>), String> {
    use limits::*;
    let room = parse_f64(
        "일 하나의 예산",
        &input.room_budget_usd,
        ROOM_BUDGET_MIN,
        ROOM_BUDGET_MAX,
    )?
    .unwrap_or(ROOM_BUDGET_DEFAULT);
    let timeout = parse_i64(
        "실행 한 번의 시간(초)",
        &input.run_timeout_secs,
        RUN_TIMEOUT_MIN,
        RUN_TIMEOUT_MAX,
    )?
    .unwrap_or(RUN_TIMEOUT_DEFAULT);
    let daily = parse_f64(
        "하루 예산",
        &input.daily_budget_usd,
        DAILY_BUDGET_MIN,
        DAILY_BUDGET_MAX,
    )?;
    Ok((room, timeout, daily))
}

/// 저장소의 거절을 사람이 읽을 글로.
pub fn agent_error_text(e: &AgentError) -> String {
    match e {
        AgentError::Reserved => "lucia는 주 에이전트의 id라 쓸 수 없습니다.".into(),
        AgentError::Exists => "이미 쓴 id입니다(지운 에이전트의 id도 다시 쓰지 않습니다).".into(),
        AgentError::NameTaken => "다른 에이전트가 이미 쓰는 이름입니다.".into(),
        AgentError::TooMany => format!(
            "에이전트는 {}명까지 둘 수 있습니다. 하나를 지운 뒤 만듭니다.",
            lucia_store::MAX_AGENTS
        ),
        AgentError::NotFound => "그런 에이전트가 없습니다.".into(),
        AgentError::Main => MAIN_REFUSED.into(),
        AgentError::Db(e) => format!("저장소: {e}"),
    }
}

/// 만들기 입력 → 줄(상태 꺼짐). 캐릭터는 따로 다룬다.
pub fn validate_new(
    input: &NewAgent,
    lucia_name: &str,
    now: DateTime<Utc>,
) -> Result<AgentRow, String> {
    let id = input.id.trim().to_owned();
    super::validate_id(&id)?;
    let name = super::validate_name(&input.profile.name, lucia_name)?;
    let rank = validate_rank(&input.profile.rank)?;
    super::validate_intro(&input.intro)?;
    let (harness, model, effort) = validate_harness(&input.harness)?;
    let isolation = Isolation::parse(input.isolation.trim())
        .ok_or("격리는 나눠 쓰는 샌드박스나 자기 샌드박스 가운데 고릅니다.")?;
    if isolation == Isolation::Own && !own_isolation(harness) {
        return Err(format!(
            "{}는 로그인 토큰이 VM마다 따로 있어 지금은 나눠 쓰는 샌드박스만 됩니다.",
            harness.label()
        ));
    }
    let memory_mib = match isolation {
        Isolation::Own => Some(
            parse_i64(
                "메모리(MiB)",
                &input.memory_mib,
                sandbox::MEMORY_MIN_MIB,
                sandbox::MEMORY_MAX_MIB,
            )?
            .unwrap_or(sandbox::MEMORY_DEFAULT_MIB),
        ),
        Isolation::Shared => None,
    };
    let (tools, grade, boundary) = validate_permissions(harness, &input.permissions)?;
    let (room, timeout, daily) = validate_limits(&input.limits)?;
    Ok(AgentRow {
        id,
        name,
        rank: rank.id().into(),
        intro: trimmed_intro(&input.intro),
        harness: harness.id().into(),
        model,
        effort,
        auth: "subscription".into(),
        isolation: isolation.id().into(),
        memory_mib,
        tools,
        max_grade: grade.as_str().into(),
        data_boundary: boundary.id().into(),
        room_budget_usd: Some(room),
        run_timeout_secs: Some(timeout),
        daily_budget_usd: daily,
        avatar: None,
        status: AgentStatus::Off.id().into(),
        status_reason: String::new(),
        harness_version: None,
        sandbox: None,
        created_at: now,
        updated_at: now,
        deleted_at: None,
    })
}

fn trimmed_intro(intro: &AgentIntro) -> AgentIntro {
    AgentIntro {
        one_line: intro.one_line.trim().to_owned(),
        specialty: intro.specialty.trim().to_owned(),
        strengths: intro.strengths.trim().to_owned(),
        weaknesses: intro.weaknesses.trim().to_owned(),
        brief_hints: intro.brief_hints.trim().to_owned(),
    }
}

// ---------- 등록부 ----------

/// 만든 결과.
#[derive(Debug, Clone)]
pub struct Created {
    pub id: String,
    /// 샌드박스·캐릭터에서 나온 경고(만들기는 됐다).
    pub warnings: Vec<String>,
    /// 만든 뒤 돌린 점검(모델 없음). 점검을 돌리지 못했으면 그 까닭.
    pub check: Result<super::check::CheckReport, String>,
}

/// 등록부를 고치는 곳. 관리 화면과 점검 명령이 같은 것을 쓴다.
#[derive(Clone)]
pub struct Registry {
    pub store: Arc<Mutex<Store>>,
    pub env: super::AgentEnv,
    pub sandboxes: AgentSandboxes,
    /// VM에서 본 데몬 MCP 주소(점검이 토큰 없이 불러 401을 본다).
    pub mcp_url: String,
}

impl Registry {
    pub fn from_config(cfg: &crate::config::Config, store: Arc<Mutex<Store>>) -> Self {
        Self {
            store,
            env: super::AgentEnv::from_config(cfg),
            sandboxes: AgentSandboxes::from_config(cfg),
            mcp_url: format!("http://{}:{}/mcp", cfg.mcp.host_alias, cfg.mcp.bind.port()),
        }
    }

    fn store(&self) -> std::sync::MutexGuard<'_, Store> {
        self.store.lock().expect("store lock")
    }

    fn data_dir(&self) -> &Path {
        &self.env.data_dir
    }

    /// 지우지 않은 다른 에이전트 하나(`lucia`면 거절).
    pub fn live(&self, id: &str) -> Result<AgentRow, String> {
        if id == MAIN_AGENT {
            return Err(MAIN_REFUSED.into());
        }
        self.store()
            .agent(id)
            .map_err(|e| format!("저장소: {e}"))?
            .filter(|row| row.deleted_at.is_none())
            .ok_or_else(|| "그런 에이전트가 없습니다.".into())
    }

    fn activity(&self, kind: &str, summary: &str, now: DateTime<Utc>) {
        let _ = self.store().add_activity(kind, summary, None, now);
    }

    fn save_row(&self, row: &AgentRow, now: DateTime<Utc>) -> Result<(), String> {
        self.store()
            .update_agent(row, now)
            .map_err(|e| agent_error_text(&e))
    }

    /// 에이전트의 캐릭터 파일.
    pub fn character_file(&self, id: &str) -> crate::character::CharacterFile {
        crate::character::CharacterFile::for_agent(super::character_path(self.data_dir(), id), id)
    }

    /// 지금 더 만들 수 있는가. 못 하면 까닭.
    pub fn create_block(&self) -> Option<String> {
        let live = self
            .store()
            .agents()
            .map(|rows| rows.iter().filter(|r| r.id != MAIN_AGENT).count())
            .unwrap_or(0);
        (live >= lucia_store::MAX_AGENTS).then(|| agent_error_text(&AgentError::TooMany))
    }

    /// 만든다: 검증 → 줄(꺼짐) → 캐릭터 파일 → 개정 → (자기 샌드박스면) 샌드박스 → 점검(통과면 켠다).
    pub async fn create(&self, input: &NewAgent, now: DateTime<Utc>) -> Result<Created, String> {
        let lucia_name = crate::profile::display_name(&self.store());
        // 자기 샌드박스를 고를 수 없는 하네스면 그 하네스의 샌드박스 이름을 넣어 거절한다(검증도 같은 것을 본다).
        if let Some(h) = HarnessKind::parse(input.harness.harness.trim())
            && Isolation::parse(input.isolation.trim()) == Some(Isolation::Own)
            && !own_isolation(h)
        {
            return Err(own_refused(h, &self.env.shared_sandbox(h)));
        }
        let row = validate_new(input, &lucia_name, now)?;
        let (content, mut warnings) = if input.character.trim().is_empty() {
            (super::NEUTRAL_CHARACTER.to_owned(), Vec::new())
        } else {
            crate::character::normalize(&input.character)?
        };
        // 캐릭터 파일을 먼저 쓰고, 줄을 넣지 못하면 지운다(id는 다시 쓰지 않으므로 디렉터리는 새로 생긴다).
        let path = super::character_path(self.data_dir(), &row.id);
        let dir = path.parent().expect("캐릭터 디렉터리").to_owned();
        let fresh_dir = !dir.exists();
        write_private(&path, &content)?;
        if let Err(e) = self.store().insert_agent(&row) {
            if fresh_dir {
                let _ = std::fs::remove_dir_all(&dir);
            }
            return Err(agent_error_text(&e));
        }
        {
            let store = self.store();
            if let Err(e) = store.add_character_revision_for(&row.id, &content, "처음 만듦", now)
            {
                warnings.push(format!("캐릭터 개정을 남기지 못했습니다: {e}"));
            }
            let _ = store.add_activity(
                "agent_create",
                &format!(
                    "에이전트 ‘{}’({}) 만듦: {}·{}·{}(관리 페이지)",
                    row.name,
                    row.id,
                    Rank::parse(&row.rank).map_or("", Rank::label),
                    HarnessKind::parse(&row.harness).map_or("", HarnessKind::label),
                    Isolation::parse(&row.isolation).map_or("", Isolation::label),
                ),
                None,
                now,
            );
        }
        if row.isolation == Isolation::Own.id() {
            match self
                .sandboxes
                .create(
                    &row.id,
                    row.memory_mib.unwrap_or(sandbox::MEMORY_DEFAULT_MIB),
                )
                .await
            {
                Ok(name) => {
                    let _ = self
                        .store()
                        .set_agent_sandbox(&row.id, Some(&name), Utc::now());
                }
                Err(e) => {
                    let reason = format!("자기 샌드박스를 만들지 못했다: {e}");
                    let _ = self.store().set_agent_status(
                        &row.id,
                        AgentStatus::Attention.id(),
                        &reason,
                        Utc::now(),
                    );
                    warnings.push(reason);
                }
            }
        }
        // 만든 직후는 꺼져 있다. 점검이 켜도록 확인 필요로 두고 돌린다(통과면 켜짐, 실패면 그 까닭).
        let _ = self.store().set_agent_status(
            &row.id,
            AgentStatus::Attention.id(),
            "만든 뒤 첫 점검 전",
            Utc::now(),
        );
        let check = super::check::run_and_apply(self, &row.id, Utc::now()).await;
        Ok(Created {
            id: row.id,
            warnings,
            check,
        })
    }

    /// 프로필 구역: 이름·서열.
    pub fn update_profile(
        &self,
        id: &str,
        input: &ProfileInput,
        now: DateTime<Utc>,
    ) -> Result<String, String> {
        let mut row = self.live(id)?;
        let lucia_name = crate::profile::display_name(&self.store());
        let name = super::validate_name(&input.name, &lucia_name)?;
        let rank = validate_rank(&input.rank)?;
        let before = (row.name.clone(), row.rank.clone());
        row.name = name;
        row.rank = rank.id().into();
        self.save_row(&row, now)?;
        self.activity(
            "agent_edit",
            &format!(
                "에이전트 {}의 프로필: ‘{}’·{} → ‘{}’·{}(관리 페이지)",
                row.id,
                before.0,
                Rank::parse(&before.1).map_or("", Rank::label),
                row.name,
                rank.label()
            ),
            now,
        );
        Ok("프로필을 저장했습니다.".into())
    }

    /// 소개서 구역.
    pub fn update_intro(
        &self,
        id: &str,
        intro: &AgentIntro,
        now: DateTime<Utc>,
    ) -> Result<String, String> {
        let mut row = self.live(id)?;
        super::validate_intro(intro)?;
        row.intro = trimmed_intro(intro);
        self.save_row(&row, now)?;
        self.activity(
            "agent_edit",
            &format!("에이전트 {}의 소개서를 고쳤다(관리 페이지)", row.id),
            now,
        );
        Ok("소개서를 저장했습니다. Lucia가 다음 맡기기부터 읽습니다.".into())
    }

    /// 하네스 구역: 종류·모델·노력. 하네스의 제공자가 바뀌어 지금 자료 경계를 둘 수 없으면 기본값으로 돌린다.
    pub fn update_harness(
        &self,
        id: &str,
        input: &HarnessInput,
        now: DateTime<Utc>,
    ) -> Result<String, String> {
        let mut row = self.live(id)?;
        let (harness, model, effort) = validate_harness(input)?;
        // 격리는 만든 뒤 바꾸지 않으므로, 자기 샌드박스가 있는 에이전트는 그 격리를 받는 하네스로만 바꾼다.
        if row.isolation == Isolation::Own.id() && !own_isolation(harness) {
            return Err(format!(
                "{} 자기 샌드박스가 있는 에이전트는 바꿀 수 없습니다(격리는 만든 뒤 바꾸지 않습니다).",
                own_refused(harness, &self.env.shared_sandbox(harness))
            ));
        }
        let mut note = String::new();
        let boundary_ok = DataBoundary::parse(&row.data_boundary)
            .is_some_and(|b| boundaries_for(harness).contains(&b));
        if !boundary_ok {
            let b = default_boundary(harness);
            row.data_boundary = b.id().into();
            note = format!(" 자료 경계를 ‘{}’(으)로 돌렸습니다.", b.label());
        }
        let changed_kind = row.harness != harness.id();
        row.harness = harness.id().into();
        row.model = model;
        row.effort = effort;
        if changed_kind {
            row.harness_version = None;
        }
        self.save_row(&row, now)?;
        self.activity(
            "agent_edit",
            &format!(
                "에이전트 {}의 하네스: {} · 모델 {} · 노력 {}(관리 페이지)",
                row.id,
                harness.label(),
                row.model.as_deref().unwrap_or("기본"),
                row.effort.as_deref().unwrap_or("기본")
            ),
            now,
        );
        Ok(format!(
            "하네스를 저장했습니다. 다음 실행부터 적용됩니다.{note}"
        ))
    }

    /// 권한 구역: 켠 도구·최대 등급·자료 경계.
    pub fn update_permissions(
        &self,
        id: &str,
        input: &PermissionsInput,
        now: DateTime<Utc>,
    ) -> Result<String, String> {
        let mut row = self.live(id)?;
        let harness = HarnessKind::parse(&row.harness)
            .ok_or_else(|| format!("모르는 하네스입니다: {}", row.harness))?;
        let (tools, grade, boundary) = validate_permissions(harness, input)?;
        row.tools = tools;
        row.max_grade = grade.as_str().into();
        row.data_boundary = boundary.id().into();
        self.save_row(&row, now)?;
        let labels: Vec<&str> = AGENT_TOOLS
            .iter()
            .filter(|t| row.tools.iter().any(|x| x == t.id))
            .map(|t| t.label)
            .collect();
        self.activity(
            "agent_edit",
            &format!(
                "에이전트 {}의 권한: 도구 {} · 최대 등급 {} · 자료 경계 {}(관리 페이지)",
                row.id,
                if labels.is_empty() {
                    "보고·진행만".to_owned()
                } else {
                    labels.join(", ")
                },
                grade_label(grade),
                boundary.label()
            ),
            now,
        );
        Ok("권한을 저장했습니다. 다음 실행부터 적용됩니다.".into())
    }

    /// 한도 구역.
    pub fn update_limits(
        &self,
        id: &str,
        input: &LimitsInput,
        now: DateTime<Utc>,
    ) -> Result<String, String> {
        let mut row = self.live(id)?;
        let (room, timeout, daily) = validate_limits(input)?;
        row.room_budget_usd = Some(room);
        row.run_timeout_secs = Some(timeout);
        row.daily_budget_usd = daily;
        self.save_row(&row, now)?;
        self.activity(
            "agent_edit",
            &format!(
                "에이전트 {}의 한도: 일 하나 ${room} · 실행 {timeout}초 · 하루 {}(관리 페이지)",
                row.id,
                daily.map_or("끔".to_owned(), |d| format!("${d}"))
            ),
            now,
        );
        Ok("한도를 저장했습니다.".into())
    }

    /// 켠다: 점검(모델 없음)을 돌려 통과하면 켜짐, 아니면 확인 필요와 까닭.
    pub async fn enable(&self, id: &str, now: DateTime<Utc>) -> Result<String, String> {
        let row = self.live(id)?;
        // 점검이 결과를 켜짐으로 반영하도록 꺼짐을 먼저 푼다.
        let _ = self.store().set_agent_status(
            &row.id,
            AgentStatus::Attention.id(),
            "켜기 전 점검",
            now,
        );
        self.activity(
            "agent_enable",
            &format!("에이전트 {} 켜기(관리 페이지)", row.id),
            now,
        );
        match super::check::run_and_apply(self, &row.id, Utc::now()).await {
            Ok(report) if report.ok => Ok("점검을 통과해 켰습니다.".into()),
            Ok(report) => Err(format!(
                "점검을 통과하지 못해 확인 필요로 두었습니다: {}",
                report.first_failure().unwrap_or_default()
            )),
            Err(e) => {
                let _ = self.store().set_agent_status(
                    &row.id,
                    AgentStatus::Attention.id(),
                    &format!("점검을 돌리지 못했다: {e}"),
                    Utc::now(),
                );
                Err(format!("점검을 돌리지 못했습니다: {e}"))
            }
        }
    }

    /// 끈다.
    pub fn disable(&self, id: &str, now: DateTime<Utc>) -> Result<String, String> {
        let row = self.live(id)?;
        self.store()
            .set_agent_status(&row.id, AgentStatus::Off.id(), "", now)
            .map_err(|e| format!("저장소: {e}"))?;
        self.activity(
            "agent_disable",
            &format!("에이전트 {} 끔(관리 페이지)", row.id),
            now,
        );
        Ok("껐습니다. Lucia는 이 에이전트에게 맡기지 않습니다.".into())
    }

    /// 지우지 못하는 까닭(끝나지 않은 맡은 작업).
    pub fn delete_block(&self, id: &str) -> Option<String> {
        let open = self
            .store()
            .open_tasks()
            .map(|tasks| tasks.iter().filter(|t| t.agent == id).count())
            .unwrap_or(0);
        (open > 0).then(|| {
            format!(
                "이 에이전트가 맡은 끝나지 않은 작업이 {open}건 있습니다. 먼저 거둔 뒤 지웁니다."
            )
        })
    }

    /// 지운다(소프트). 확인 글은 id와 같아야 한다. 자기 샌드박스가 있으면 작업 공간을 압축해 두고 샌드박스를 지운다
    /// (`lucia-agent-<id>` 이름꼴만).
    pub async fn delete(
        &self,
        id: &str,
        confirm: &str,
        now: DateTime<Utc>,
    ) -> Result<String, String> {
        let row = self.live(id)?;
        if confirm.trim() != row.id {
            return Err(format!("확인 칸에 ‘{}’를 그대로 적어야 지웁니다.", row.id));
        }
        if let Some(why) = self.delete_block(&row.id) {
            return Err(why);
        }
        let mut notes = Vec::new();
        if let Some(name) = row.sandbox.as_deref().filter(|s| !s.is_empty()) {
            if sandbox::is_agent_sandbox(name, &row.id) {
                match self.sandboxes.archive_workspace(&row.id, now).await {
                    Ok(Some(path)) => notes.push(format!(
                        "작업 공간을 {}에 압축해 두었습니다.",
                        path.display()
                    )),
                    Ok(None) => {}
                    Err(e) => return Err(format!("지우지 않았습니다: {e}")),
                }
                if let Err(e) = self.sandboxes.remove(&row.id, name).await {
                    notes.push(format!("샌드박스 {name}을(를) 지우지 못했습니다: {e}"));
                } else {
                    notes.push(format!("샌드박스 {name}을(를) 지웠습니다."));
                }
            } else {
                notes.push(format!(
                    "샌드박스 {name}은(는) 데몬이 만든 이름꼴이 아니라 지우지 않았습니다."
                ));
            }
        }
        self.store()
            .delete_agent(&row.id, now)
            .map_err(|e| agent_error_text(&e))?;
        let _ = self.store().delete_setting(&check_key(&row.id));
        self.activity(
            "agent_delete",
            &format!(
                "에이전트 ‘{}’({}) 지움(관리 페이지). {}",
                row.name,
                row.id,
                notes.join(" ")
            ),
            now,
        );
        Ok(format!(
            "‘{}’을(를) 지웠습니다. 기록(작업·원장)은 남습니다. {}",
            row.name,
            notes.join(" ")
        )
        .trim_end()
        .to_owned())
    }

    /// 캐릭터 저장(Lucia의 캐릭터 처리와 같다: 줄바꿈, 16KB, 비밀 거절, 지문으로 동시 고침 막기, 개정).
    pub fn save_character(
        &self,
        id: &str,
        content: &str,
        base: &str,
        note: &str,
        now: DateTime<Utc>,
    ) -> Result<crate::character::Saved, String> {
        let row = self.live(id)?;
        self.character_file(&row.id)
            .save(&self.store, content, base, note, now)
    }

    /// 캐릭터를 예전 개정으로(새 개정으로 남는다). 다른 에이전트의 개정 번호면 없는 개정이다.
    pub fn restore_character(
        &self,
        id: &str,
        rev: i64,
        now: DateTime<Utc>,
    ) -> Result<crate::character::Saved, String> {
        let row = self.live(id)?;
        self.character_file(&row.id).restore(&self.store, rev, now)
    }

    /// 그림 디렉터리: `<data_dir>/agents/<id>/avatar`.
    pub fn avatar_dir(&self, id: &str) -> PathBuf {
        self.data_dir().join("agents").join(id).join("avatar")
    }

    /// 프로필 그림을 정한다(Lucia의 프로필 그림과 같은 규칙). Discord·앱에는 올리지 않는다.
    pub fn set_avatar(
        &self,
        id: &str,
        bytes: &[u8],
        now: DateTime<Utc>,
    ) -> Result<crate::profile::Avatar, String> {
        let row = self.live(id)?;
        let shape = crate::profile::check_for_owner(bytes)?;
        let dir = self.avatar_dir(&row.id);
        let avatar = crate::profile::write_avatar_file(&dir, bytes, shape, "owner", now)?;
        let raw = serde_json::to_string(&avatar).map_err(|e| e.to_string())?;
        self.store()
            .set_agent_avatar(&row.id, Some(&raw), now)
            .map_err(|e| format!("저장소: {e}"))?;
        prune_avatars(&dir, Some(&avatar.id));
        self.activity(
            "agent_edit",
            &format!(
                "에이전트 {}의 프로필 그림 바꿈: {}×{}, {}(관리 페이지)",
                row.id,
                avatar.width,
                avatar.height,
                crate::files::human_size(avatar.size)
            ),
            now,
        );
        Ok(avatar)
    }

    /// 프로필 그림을 없앤다. 있던 것을 없앴으면 `true`.
    pub fn clear_avatar(&self, id: &str, now: DateTime<Utc>) -> Result<bool, String> {
        let row = self.live(id)?;
        let had = row.avatar.is_some();
        self.store()
            .set_agent_avatar(&row.id, None, now)
            .map_err(|e| format!("저장소: {e}"))?;
        prune_avatars(&self.avatar_dir(&row.id), None);
        if had {
            self.activity(
                "agent_edit",
                &format!("에이전트 {}의 프로필 그림 없앰(관리 페이지)", row.id),
                now,
            );
        }
        Ok(had)
    }

    /// 지금 그림 파일(지운 에이전트도 기록에 보이도록 내준다). id가 지금 그림과 같아야 한다.
    pub fn avatar_file(&self, id: &str, avatar_id: &str) -> Option<(&'static str, Vec<u8>)> {
        let row = self.store().agent(id).ok()??;
        let current = stored_avatar(&row)?;
        if current.id != avatar_id {
            return None;
        }
        crate::profile::read_avatar_file(&self.avatar_dir(&row.id), avatar_id)
    }
}

/// 줄에 둔 그림(JSON)을 읽는다.
pub fn stored_avatar(row: &AgentRow) -> Option<crate::profile::Avatar> {
    serde_json::from_str(row.avatar.as_deref()?).ok()
}

/// 등급의 이름.
pub fn grade_label(grade: Grade) -> &'static str {
    match grade {
        Grade::Read => "읽기",
        Grade::LocalWrite => "로컬 쓰기",
        Grade::ExternalWrite => "외부 쓰기",
        Grade::Forbidden => "금지",
    }
}

/// 지금 그림 말고는 지운다(다른 에이전트의 그림은 앱이 캐시하지 않는다).
fn prune_avatars(dir: &Path, keep: Option<&str>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let name = e.file_name();
        let name = name.to_string_lossy();
        if crate::profile::valid_avatar_id(&name) && Some(name.as_ref()) != keep {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// 파일을 0600으로 쓴다(디렉터리는 0700). 이미 있으면 덮어쓴다.
fn write_private(path: &Path, content: &str) -> Result<(), String> {
    use std::io::Write as _;
    let dir = path.parent().ok_or("디렉터리가 없다")?;
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    f.write_all(content.as_bytes())
        .map_err(|e| format!("{}: {e}", path.display()))
}

// ---------- 실적 ----------

/// 실적(계획서 4.3): 맡긴 수, 완료로 확인된 비율, 평균 시간·비용, 최근 실패.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
pub struct AgentRecord {
    pub assigned: usize,
    pub open: usize,
    pub closed: usize,
    pub done: usize,
    /// 끝난 것 가운데 완료로 확인된 비율(끝난 것이 없으면 `None`).
    pub done_ratio: Option<f64>,
    pub avg_secs: Option<i64>,
    pub avg_cost_usd: Option<f64>,
    /// 최근 실패(때, 제목, 까닭).
    pub last_failure: Option<(DateTime<Utc>, String, String)>,
}

/// 끝난 작업을 이만큼까지 본다.
const RECORD_SCAN: usize = 1000;

/// `tasks.agent`와 원장에서 센다.
pub fn record(store: &Store, id: &str) -> AgentRecord {
    use lucia_core::TaskStatus;
    let open: Vec<_> = store
        .open_tasks()
        .unwrap_or_default()
        .into_iter()
        .filter(|t| t.agent == id)
        .collect();
    let closed: Vec<_> = store
        .closed_tasks(RECORD_SCAN)
        .unwrap_or_default()
        .into_iter()
        .filter(|t| t.agent == id)
        .collect();
    let done = closed
        .iter()
        .filter(|t| t.status == TaskStatus::Done)
        .count();
    let secs: Vec<i64> = closed
        .iter()
        .filter_map(|t| Some((t.closed_at? - t.created_at).num_seconds().max(0)))
        .collect();
    let costs: Vec<f64> = closed
        .iter()
        .map(|t| store.cost_with_prefix(&t.id).unwrap_or(0.0))
        .collect();
    let last_failure = closed
        .iter()
        .find(|t| t.status == TaskStatus::Failed)
        .map(|t| {
            let reason = t
                .result
                .clone()
                .filter(|r| !r.trim().is_empty())
                .or_else(|| store.last_task_note(&t.id).ok().flatten())
                .unwrap_or_default();
            (
                t.closed_at.unwrap_or(t.updated_at),
                t.title.clone(),
                reason.chars().take(300).collect(),
            )
        });
    AgentRecord {
        assigned: open.len() + closed.len(),
        open: open.len(),
        closed: closed.len(),
        done,
        done_ratio: (!closed.is_empty()).then(|| done as f64 / closed.len() as f64),
        avg_secs: (!secs.is_empty()).then(|| secs.iter().sum::<i64>() / secs.len() as i64),
        avg_cost_usd: (!costs.is_empty()).then(|| costs.iter().sum::<f64>() / costs.len() as f64),
        last_failure,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::agents::check;
    use crate::agents::sandbox::tests::FakeSbx;

    pub(crate) struct Setup {
        pub fake: FakeSbx,
        pub reg: Registry,
        pub data: PathBuf,
    }

    impl Drop for Setup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.data);
        }
    }

    pub(crate) fn setup() -> Setup {
        let fake = FakeSbx::new();
        let data =
            std::env::temp_dir().join(format!("lucia-registry-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&data).unwrap();
        let reg = Registry {
            store: Arc::new(Mutex::new(Store::open_in_memory().unwrap())),
            env: crate::agents::AgentEnv {
                data_dir: data.clone(),
                resident_sandbox: "lucia".into(),
                antigravity_sandbox: "lucia-agy".into(),
            },
            sandboxes: fake.sandboxes(&data),
            mcp_url: "http://host.docker.internal:47820/mcp".into(),
        };
        Setup { fake, reg, data }
    }

    pub(crate) fn input(id: &str, isolation: &str) -> NewAgent {
        NewAgent {
            id: id.into(),
            profile: ProfileInput {
                name: format!("{id} 이름"),
                rank: "subordinate".into(),
            },
            intro: AgentIntro {
                one_line: "작은 일을 맡는다.".into(),
                ..AgentIntro::default()
            },
            harness: HarnessInput {
                harness: "claude-code".into(),
                model: "sonnet".into(),
                effort: String::new(),
            },
            isolation: isolation.into(),
            memory_mib: String::new(),
            permissions: PermissionsInput {
                tools: vec!["memory".into()],
                max_grade: "read".into(),
                data_boundary: "allow".into(),
            },
            limits: LimitsInput::default(),
            character: String::new(),
        }
    }

    fn row(reg: &Registry, id: &str) -> AgentRow {
        reg.store.lock().unwrap().agent(id).unwrap().unwrap()
    }

    fn activities(reg: &Registry) -> Vec<String> {
        reg.store
            .lock()
            .unwrap()
            .recent_activity(100)
            .unwrap()
            .into_iter()
            .map(|a| format!("{}: {}", a.kind, a.summary))
            .collect()
    }

    /// Antigravity CLI(결정 0077 단계 4)의 만들기 입력: 나눠 쓰기, 모델 slug, 자료 경계 묻기.
    pub(crate) fn agy_input(id: &str) -> NewAgent {
        let mut n = input(id, "shared");
        n.harness = HarnessInput {
            harness: "antigravity".into(),
            model: "gemini-4-hydrogen-high".into(),
            effort: String::new(),
        };
        n.permissions.data_boundary = "ask".into();
        n
    }

    /// 도는 상주 샌드박스와 agy 샌드박스가 있는 목록.
    pub(crate) const LS_WITH_AGY: &str =
        r#"[{"name":"lucia","status":"running"},{"name":"lucia-agy","status":"running"}]"#;

    #[tokio::test]
    async fn antigravity_agents_take_model_slugs_refuse_efforts_and_their_own_sandbox() {
        let s = setup();
        let now = Utc::now();
        let mut n = agy_input("scout");
        n.harness.effort = "high".into();
        let err = s.reg.create(&n, now).await.unwrap_err();
        assert!(err.contains("노력 수준을 고를 수 없습니다"), "{err}");
        let mut n = agy_input("scout");
        n.harness.model = "sonnet".into();
        let err = s.reg.create(&n, now).await.unwrap_err();
        assert!(err.contains("모르는 Antigravity 모델"), "{err}");
        // 자기 샌드박스는 거절한다(VM을 만들지도 않는다). 사용자가 읽는 글에 나눠 쓰는 샌드박스 이름이 있다.
        let mut n = agy_input("scout");
        n.isolation = "own".into();
        let err = s.reg.create(&n, now).await.unwrap_err();
        assert_eq!(
            err,
            "Antigravity CLI는 로그인 토큰이 VM마다 따로 있어 지금은 나눠 쓰기(lucia-agy)만 됩니다."
        );
        assert!(
            validate_new(&n, "Lucia", now)
                .unwrap_err()
                .contains("나눠 쓰는 샌드박스만")
        );
        assert!(
            s.fake.calls().iter().all(|c| !c.starts_with("create")),
            "{:?}",
            s.fake.calls()
        );
        assert!(
            s.reg
                .store
                .lock()
                .unwrap()
                .agent("scout")
                .unwrap()
                .is_none()
        );

        // 나눠 쓰기는 만들고, 점검이 agy 샌드박스에서 버전·로그인·모델·MCP를 본다.
        s.fake.set_ls(LS_WITH_AGY);
        let created = s.reg.create(&agy_input("scout"), now).await.unwrap();
        let report = created.check.unwrap();
        assert!(report.ok, "{:?}", report.lines);
        let r = row(&s.reg, "scout");
        assert_eq!(
            (r.harness.as_str(), r.model.as_deref(), r.effort.as_deref()),
            ("antigravity", Some("gemini-4-hydrogen-high"), None)
        );
        assert_eq!(r.isolation, "shared");
        assert_eq!(r.data_boundary, "ask");
        assert_eq!(r.sandbox, None);
        assert_eq!(r.status, "on");
        assert_eq!(r.harness_version.as_deref(), Some("1.5.23"));
        let calls = s.fake.calls();
        for want in [
            "exec -e AGY_CLI_DISABLE_AUTO_UPDATE=true lucia-agy /home/agent/.local/bin/agy --version",
            "exec -e AGY_CLI_DISABLE_AUTO_UPDATE=true lucia-agy /home/agent/.local/bin/agy models",
        ] {
            assert!(calls.contains(&want.to_owned()), "{want}: {calls:?}");
        }
        assert!(
            calls.iter().any(|c| c.starts_with("exec lucia-agy curl ")),
            "{calls:?}"
        );
        assert!(
            calls.iter().all(|c| !c.contains("claude --version")),
            "{calls:?}"
        );

        // 하네스 바꾸기: 자기 샌드박스가 있는 에이전트는 Antigravity로 바꾸지 못한다. 나눠 쓰는 것은 된다.
        s.reg.create(&input("coder", "own"), now).await.unwrap();
        let err = s
            .reg
            .update_harness(
                "coder",
                &HarnessInput {
                    harness: "antigravity".into(),
                    model: String::new(),
                    effort: String::new(),
                },
                now,
            )
            .unwrap_err();
        assert!(
            err.contains("자기 샌드박스가 있는 에이전트는 바꿀 수 없습니다"),
            "{err}"
        );
        assert_eq!(row(&s.reg, "coder").harness, "claude-code");
        s.reg.create(&input("helper", "shared"), now).await.unwrap();
        let ok = s
            .reg
            .update_harness(
                "helper",
                &HarnessInput {
                    harness: "antigravity".into(),
                    model: "gemini-4-neon-low".into(),
                    effort: String::new(),
                },
                now,
            )
            .unwrap();
        assert!(ok.contains("하네스를 저장했습니다"), "{ok}");
        let r = row(&s.reg, "helper");
        assert_eq!(
            (r.harness.as_str(), r.harness_version),
            ("antigravity", None)
        );
        // 노력 수준을 둔 채로 Antigravity로 바꾸면 거절한다(노력은 slug에 든다).
        let err = s
            .reg
            .update_harness(
                "helper",
                &HarnessInput {
                    harness: "antigravity".into(),
                    model: String::new(),
                    effort: "high".into(),
                },
                now,
            )
            .unwrap_err();
        assert!(err.contains("노력 수준"), "{err}");
    }

    #[tokio::test]
    async fn create_shared_writes_the_character_and_turns_on_after_the_check() {
        use std::os::unix::fs::PermissionsExt as _;
        let s = setup();
        let created = s
            .reg
            .create(&input("helper", "shared"), Utc::now())
            .await
            .unwrap();
        assert_eq!(created.id, "helper");
        assert!(created.warnings.is_empty(), "{:?}", created.warnings);
        let report = created.check.unwrap();
        assert!(report.ok, "{:?}", report.lines);
        let r = row(&s.reg, "helper");
        assert_eq!(r.status, "on");
        assert_eq!(r.status_reason, "");
        assert_eq!(r.harness_version.as_deref(), Some("2.1.334"));
        assert_eq!(r.room_budget_usd, Some(limits::ROOM_BUDGET_DEFAULT));
        assert_eq!(r.run_timeout_secs, Some(limits::RUN_TIMEOUT_DEFAULT));
        assert_eq!(r.memory_mib, None);
        assert_eq!(r.sandbox, None);
        let path = crate::agents::character_path(&s.data, "helper");
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            crate::agents::NEUTRAL_CHARACTER
        );
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            std::fs::metadata(path.parent().unwrap())
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o700
        );
        let revs = s
            .reg
            .store
            .lock()
            .unwrap()
            .character_revisions_for("helper", 5)
            .unwrap();
        assert_eq!(revs.len(), 1);
        assert!(
            s.reg
                .store
                .lock()
                .unwrap()
                .character_revisions(5)
                .unwrap()
                .is_empty(),
            "Lucia의 개정과 섞이지 않는다"
        );
        // 나눠 쓰면 샌드박스를 만들지 않고 상주 샌드박스에서 확인한다.
        let calls = s.fake.calls();
        assert!(calls.iter().all(|c| !c.starts_with("create")), "{calls:?}");
        assert!(
            calls.contains(&"exec lucia claude --version".to_owned()),
            "{calls:?}"
        );
        let acts = activities(&s.reg);
        assert!(
            acts.iter()
                .any(|a| a.starts_with("agent_create: 에이전트 ‘helper 이름’(helper) 만듦")),
            "{acts:?}"
        );
        assert!(
            acts.iter()
                .any(|a| a == "agent_check: 에이전트 helper 점검: 통과"),
            "{acts:?}"
        );
        // 점검 기록이 남는다.
        let stored = check::stored(&s.reg.store.lock().unwrap(), "helper");
        assert!(stored.check.unwrap().ok);
    }

    #[tokio::test]
    async fn create_own_makes_the_sandbox_and_a_failed_sandbox_leaves_attention() {
        let s = setup();
        let mut new = input("coder", "own");
        new.memory_mib = "3072".into();
        new.character = "# 코더\r\n\n## 캐릭터보다 우선하는 것\n\n- 정확성\n".into();
        let created = s.reg.create(&new, Utc::now()).await.unwrap();
        assert!(created.check.as_ref().unwrap().ok, "{:?}", created.check);
        let r = row(&s.reg, "coder");
        assert_eq!(r.sandbox.as_deref(), Some("lucia-agent-coder"));
        assert_eq!(r.memory_mib, Some(3072));
        assert_eq!(r.status, "on");
        let calls = s.fake.calls();
        assert!(
            calls
                .iter()
                .any(|c| c.starts_with("create --name lucia-agent-coder --memory 3072m")),
            "{calls:?}"
        );
        assert!(
            calls.contains(&"exec lucia-agent-coder claude --version".to_owned()),
            "{calls:?}"
        );
        let text =
            std::fs::read_to_string(crate::agents::character_path(&s.data, "coder")).unwrap();
        assert!(!text.contains('\r'), "줄바꿈을 고른다");

        s.fake.fail("create");
        let created = s
            .reg
            .create(&input("broken", "own"), Utc::now())
            .await
            .unwrap();
        assert!(
            created
                .warnings
                .iter()
                .any(|w| w.contains("자기 샌드박스를 만들지 못했다")),
            "{:?}",
            created.warnings
        );
        let r = row(&s.reg, "broken");
        assert_eq!(r.status, "attention");
        assert!(
            r.status_reason.starts_with("샌드박스:"),
            "{}",
            r.status_reason
        );
        assert_eq!(r.sandbox, None);
    }

    #[tokio::test]
    async fn create_refuses_bad_input_and_the_limit() {
        let s = setup();
        let now = Utc::now();
        for (what, change) in [
            (
                "대문자 id",
                Box::new(|n: &mut NewAgent| n.id = "Bad".into()) as Box<dyn Fn(&mut NewAgent)>,
            ),
            (
                "예약 id new",
                Box::new(|n: &mut NewAgent| n.id = "new".into()),
            ),
            (
                "예약 id lucia",
                Box::new(|n: &mut NewAgent| n.id = "lucia".into()),
            ),
            (
                "주 서열",
                Box::new(|n: &mut NewAgent| n.profile.rank = "main".into()),
            ),
            (
                "Lucia 이름",
                Box::new(|n: &mut NewAgent| n.profile.name = "Lucia".into()),
            ),
            (
                "모르는 모델",
                Box::new(|n: &mut NewAgent| n.harness.model = "gpt".into()),
            ),
            (
                "모르는 하네스",
                Box::new(|n: &mut NewAgent| n.harness.harness = "codex".into()),
            ),
            (
                "묻기(같은 제공자)",
                Box::new(|n: &mut NewAgent| n.permissions.data_boundary = "ask".into()),
            ),
            (
                "외부 쓰기 등급",
                Box::new(|n: &mut NewAgent| n.permissions.max_grade = "external_write".into()),
            ),
            (
                "모르는 도구",
                Box::new(|n: &mut NewAgent| n.permissions.tools = vec!["shell".into()]),
            ),
            (
                "예산 범위",
                Box::new(|n: &mut NewAgent| n.limits.room_budget_usd = "99".into()),
            ),
            (
                "시간 범위",
                Box::new(|n: &mut NewAgent| n.limits.run_timeout_secs = "5".into()),
            ),
            (
                "하루 예산 글",
                Box::new(|n: &mut NewAgent| n.limits.daily_budget_usd = "많이".into()),
            ),
            (
                "메모리 범위",
                Box::new(|n: &mut NewAgent| {
                    n.isolation = "own".into();
                    n.memory_mib = "512".into();
                }),
            ),
            (
                "격리",
                Box::new(|n: &mut NewAgent| n.isolation = "vm".into()),
            ),
            (
                "비밀 캐릭터",
                Box::new(|n: &mut NewAgent| {
                    n.character = "토큰 sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789".into()
                }),
            ),
        ] {
            let mut n = input("ok-id", "shared");
            change(&mut n);
            assert!(s.reg.create(&n, now).await.is_err(), "{what}");
        }
        assert!(
            s.reg
                .store
                .lock()
                .unwrap()
                .agent("ok-id")
                .unwrap()
                .is_none()
        );
        assert!(
            !s.data.join("agents/ok-id").exists(),
            "거절하면 디렉터리를 남기지 않는다"
        );
        assert!(
            s.fake.calls().is_empty(),
            "검증에서 막히면 sbx를 부르지 않는다"
        );

        s.reg.create(&input("dup", "shared"), now).await.unwrap();
        let mut again = input("dup", "shared");
        again.profile.name = "다른 이름".into();
        assert!(
            s.reg
                .create(&again, now)
                .await
                .unwrap_err()
                .contains("이미 쓴 id")
        );
        let mut same_name = input("other", "shared");
        same_name.profile.name = "dup 이름".into();
        assert!(
            s.reg
                .create(&same_name, now)
                .await
                .unwrap_err()
                .contains("이미 쓰는 이름")
        );
        for i in 1..lucia_store::MAX_AGENTS {
            s.reg
                .create(&input(&format!("a{i}"), "shared"), now)
                .await
                .unwrap();
        }
        assert!(s.reg.create_block().is_some());
        let err = s
            .reg
            .create(&input("one-more", "shared"), now)
            .await
            .unwrap_err();
        assert!(err.contains("12명까지"), "{err}");
    }

    #[tokio::test]
    async fn sections_are_saved_and_lucia_is_protected() {
        let s = setup();
        let now = Utc::now();
        s.reg.create(&input("helper", "shared"), now).await.unwrap();
        s.reg
            .update_profile(
                "helper",
                &ProfileInput {
                    name: " 조수 ".into(),
                    rank: "superior".into(),
                },
                now,
            )
            .unwrap();
        s.reg
            .update_intro(
                "helper",
                &AgentIntro {
                    one_line: "새 한 줄".into(),
                    specialty: "검색".into(),
                    ..AgentIntro::default()
                },
                now,
            )
            .unwrap();
        s.reg
            .update_harness(
                "helper",
                &HarnessInput {
                    harness: "claude-code".into(),
                    model: String::new(),
                    effort: "max".into(),
                },
                now,
            )
            .unwrap();
        s.reg
            .update_permissions(
                "helper",
                &PermissionsInput {
                    tools: vec!["web_search".into(), "memory".into(), "memory".into()],
                    max_grade: "local_write".into(),
                    data_boundary: "block".into(),
                },
                now,
            )
            .unwrap();
        s.reg
            .update_limits(
                "helper",
                &LimitsInput {
                    room_budget_usd: "1.5".into(),
                    run_timeout_secs: String::new(),
                    daily_budget_usd: "4".into(),
                },
                now,
            )
            .unwrap();
        let r = row(&s.reg, "helper");
        assert_eq!((r.name.as_str(), r.rank.as_str()), ("조수", "superior"));
        assert_eq!(r.intro.one_line, "새 한 줄");
        assert_eq!((r.model, r.effort.as_deref()), (None, Some("max")));
        assert_eq!(r.tools, ["memory", "web_search"], "목록 순서로, 겹침 없이");
        assert_eq!(
            (r.max_grade.as_str(), r.data_boundary.as_str()),
            ("local_write", "block")
        );
        assert_eq!(
            (r.room_budget_usd, r.run_timeout_secs, r.daily_budget_usd),
            (Some(1.5), Some(1800), Some(4.0))
        );
        assert!(
            s.reg
                .update_profile(
                    "helper",
                    &ProfileInput {
                        name: "x".into(),
                        rank: "main".into()
                    },
                    now
                )
                .is_err()
        );
        let acts = activities(&s.reg);
        assert!(
            acts.iter()
                .filter(|a| a.starts_with("agent_edit: 에이전트 helper"))
                .count()
                >= 5,
            "{acts:?}"
        );

        for result in [
            s.reg.update_profile(
                MAIN_AGENT,
                &ProfileInput {
                    name: "x".into(),
                    rank: "superior".into(),
                },
                now,
            ),
            s.reg.update_intro(MAIN_AGENT, &AgentIntro::default(), now),
            s.reg.disable(MAIN_AGENT, now),
        ] {
            assert_eq!(result.unwrap_err(), MAIN_REFUSED);
        }
        assert!(s.reg.delete(MAIN_AGENT, MAIN_AGENT, now).await.is_err());
        assert!(s.reg.enable(MAIN_AGENT, now).await.is_err());
        assert!(
            s.reg
                .set_avatar(MAIN_AGENT, &crate::profile::tests::jpeg(512, 512), now)
                .is_err()
        );
        assert!(s.reg.save_character(MAIN_AGENT, "x", "", "", now).is_err());
        let lucia = row(&s.reg, MAIN_AGENT);
        assert_eq!(lucia.status, "on");
    }

    #[tokio::test]
    async fn character_saves_conflicts_refuses_secrets_and_restores() {
        let s = setup();
        let now = Utc::now();
        s.reg.create(&input("helper", "shared"), now).await.unwrap();
        let file = s.reg.character_file("helper");
        let base = crate::character::fingerprint(&file.read().unwrap());
        let saved = s
            .reg
            .save_character(
                "helper",
                "# 조수\n\n## 캐릭터보다 우선하는 것\n- 정확성\n",
                &base,
                "말투",
                now,
            )
            .unwrap();
        let rev = saved.revision.unwrap();
        // 낡은 화면(지문이 다르다)은 막는다.
        assert!(
            s.reg
                .save_character("helper", "# 다른 글", &base, "", now)
                .is_err()
        );
        let secret = s
            .reg
            .save_character(
                "helper",
                "키 sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789",
                &crate::character::fingerprint(&file.read().unwrap()),
                "",
                now,
            )
            .unwrap_err();
        assert!(!secret.contains("abcdefghijklmnop"), "{secret}");
        let first = s
            .reg
            .store
            .lock()
            .unwrap()
            .character_revisions_for("helper", 10)
            .unwrap()
            .last()
            .unwrap()
            .id;
        let restored = s.reg.restore_character("helper", first, now).unwrap();
        assert!(restored.revision.unwrap() > rev);
        assert_eq!(file.read().unwrap(), crate::agents::NEUTRAL_CHARACTER);
        // 다른 에이전트(나 Lucia)의 개정 번호는 없는 개정이다.
        let lucia_rev = s
            .reg
            .store
            .lock()
            .unwrap()
            .add_character_revision("# Lucia", "", now)
            .unwrap();
        assert!(s.reg.restore_character("helper", lucia_rev, now).is_err());
        let acts = activities(&s.reg);
        assert!(
            acts.iter()
                .any(|a| a.starts_with("character_edit: 에이전트 helper의 캐릭터를 고쳤다")),
            "{acts:?}"
        );
    }

    #[tokio::test]
    async fn avatars_follow_the_profile_rules_and_old_files_go() {
        let s = setup();
        let now = Utc::now();
        s.reg.create(&input("helper", "shared"), now).await.unwrap();
        assert!(
            s.reg
                .set_avatar("helper", &crate::profile::tests::jpeg(100, 100), now)
                .unwrap_err()
                .contains("128")
        );
        assert!(
            s.reg
                .set_avatar("helper", &crate::profile::tests::jpeg(512, 300), now)
                .is_err(),
            "정사각형"
        );
        let first = s
            .reg
            .set_avatar("helper", &crate::profile::tests::jpeg(512, 512), now)
            .unwrap();
        assert_eq!(first.by, "owner");
        assert!(s.reg.avatar_file("helper", &first.id).is_some());
        let second = s
            .reg
            .set_avatar("helper", &crate::profile::tests::jpeg(256, 256), now)
            .unwrap();
        assert!(
            s.reg.avatar_file("helper", &first.id).is_none(),
            "지금 그림만 내준다"
        );
        assert!(
            !s.reg.avatar_dir("helper").join(&first.id).exists(),
            "예전 파일은 지운다"
        );
        assert_eq!(
            registry_avatar_id(&s.reg, "helper"),
            Some(second.id.clone())
        );
        assert!(s.reg.avatar_file("other", &second.id).is_none());
        assert!(s.reg.clear_avatar("helper", now).unwrap());
        assert!(!s.reg.clear_avatar("helper", now).unwrap());
        assert!(s.reg.avatar_file("helper", &second.id).is_none());
        assert!(!s.reg.avatar_dir("helper").join(&second.id).exists());
    }

    fn registry_avatar_id(reg: &Registry, id: &str) -> Option<String> {
        stored_avatar(&row(reg, id)).map(|a| a.id)
    }

    #[tokio::test]
    async fn enable_runs_the_check_disable_keeps_off_through_checks() {
        let s = setup();
        let now = Utc::now();
        s.reg.create(&input("helper", "shared"), now).await.unwrap();
        s.reg.disable("helper", now).unwrap();
        assert_eq!(row(&s.reg, "helper").status, "off");
        // 꺼 둔 에이전트는 점검이 실패해도 꺼짐 그대로(까닭만 남는다), 통과해도 켜지지 않는다.
        s.fake.set("curl", "000");
        let report = check::run_and_apply(&s.reg, "helper", now).await.unwrap();
        assert!(!report.ok);
        let r = row(&s.reg, "helper");
        assert_eq!(r.status, "off");
        assert!(
            r.status_reason.starts_with("데몬 MCP:"),
            "{}",
            r.status_reason
        );
        // 켜기는 점검을 돌린다: 실패면 확인 필요.
        let err = s.reg.enable("helper", now).await.unwrap_err();
        assert!(err.contains("데몬 MCP"), "{err}");
        assert_eq!(row(&s.reg, "helper").status, "attention");
        s.fake.set("curl", "401");
        assert!(s.reg.enable("helper", now).await.is_ok());
        let r = row(&s.reg, "helper");
        assert_eq!((r.status.as_str(), r.status_reason.as_str()), ("on", ""));
        // 같은 버전이면 바뀌었다고 하지 않는다(실행의 시작 이벤트가 적은 "2.1.334"와 `claude --version`의 꼴이 다르다).
        s.reg
            .store
            .lock()
            .unwrap()
            .set_agent_harness_version("helper", Some("2.1.334"), now)
            .unwrap();
        let report = check::run_and_apply(&s.reg, "helper", now).await.unwrap();
        assert!(
            !report.lines.iter().any(|l| l.detail.contains("바뀌었다")),
            "{:?}",
            report.lines
        );
        // 버전이 바뀌면 점검 줄에 알린다.
        s.fake.set("version", "2.1.400 (Claude Code)");
        let report = check::run_and_apply(&s.reg, "helper", now).await.unwrap();
        assert!(
            report
                .lines
                .iter()
                .any(|l| l.detail.contains("2.1.334에서 바뀌었다")),
            "{:?}",
            report.lines
        );
        assert_eq!(
            row(&s.reg, "helper").harness_version.as_deref(),
            Some("2.1.400")
        );
    }

    #[tokio::test]
    async fn delete_refuses_open_tasks_archives_and_removes_only_the_agent_sandbox() {
        let s = setup();
        let now = Utc::now();
        s.reg.create(&input("coder", "own"), now).await.unwrap();
        s.reg.create(&input("helper", "shared"), now).await.unwrap();
        {
            let store = s.reg.store.lock().unwrap();
            store
                .create_task(
                    &lucia_store::NewTask {
                        id: "task-a1",
                        title: "고치기",
                        brief: "",
                        initiator: lucia_core::Initiator::Human,
                        source: "chat",
                        run_id: None,
                        cause: "",
                        tainted: false,
                    },
                    now,
                )
                .unwrap();
            store.set_task_agent("task-a1", "coder").unwrap();
        }
        assert!(
            s.reg
                .delete("coder", "wrong", now)
                .await
                .unwrap_err()
                .contains("확인 칸")
        );
        let err = s.reg.delete("coder", "coder", now).await.unwrap_err();
        assert!(err.contains("끝나지 않은 작업이 1건"), "{err}");
        assert!(s.reg.delete_block("helper").is_none());
        s.reg
            .store
            .lock()
            .unwrap()
            .move_task("task-a1", lucia_core::TaskStatus::Cancelled, "거둠", now)
            .unwrap();
        let ws = crate::agents::workspace_path(&s.data, "coder");
        std::fs::write(ws.join("note.txt"), "남길 것").unwrap();
        let before = s.fake.calls().len();
        let text = s.reg.delete("coder", " coder ", now).await.unwrap();
        assert!(text.contains("압축해 두었습니다"), "{text}");
        let calls = s.fake.calls()[before..].to_vec();
        assert_eq!(calls, ["rm --force lucia-agent-coder"]);
        assert!(!ws.exists());
        assert!(
            std::fs::read_dir(s.data.join("agents/coder"))
                .unwrap()
                .flatten()
                .any(|e| e.file_name().to_string_lossy().ends_with(".tar.gz"))
        );
        assert!(row(&s.reg, "coder").deleted_at.is_some());
        assert!(s.reg.live("coder").is_err());
        // 나눠 쓰는 에이전트는 sbx를 부르지 않는다.
        let before = s.fake.calls().len();
        s.reg.delete("helper", "helper", now).await.unwrap();
        assert_eq!(s.fake.calls().len(), before);
        // 줄의 샌드박스가 이름꼴이 아니면 지우지 않는다.
        s.reg.create(&input("odd", "own"), now).await.unwrap();
        s.reg
            .store
            .lock()
            .unwrap()
            .set_agent_sandbox("odd", Some("lucia"), now)
            .unwrap();
        let before = s.fake.calls().len();
        let text = s.reg.delete("odd", "odd", now).await.unwrap();
        assert!(text.contains("이름꼴이 아니라 지우지 않았습니다"), "{text}");
        assert!(
            s.fake.calls()[before..]
                .iter()
                .all(|c| !c.starts_with("rm"))
        );
    }

    #[tokio::test]
    async fn the_record_counts_tasks_of_the_agent() {
        let s = setup();
        let now = Utc::now();
        s.reg.create(&input("helper", "shared"), now).await.unwrap();
        assert_eq!(
            record(&s.reg.store.lock().unwrap(), "helper"),
            AgentRecord::default()
        );
        let store = s.reg.store.lock().unwrap();
        for (id, to) in [
            ("task-r1", lucia_core::TaskStatus::Done),
            ("task-r2", lucia_core::TaskStatus::Failed),
            ("task-r3", lucia_core::TaskStatus::Running),
        ] {
            store
                .create_task(
                    &lucia_store::NewTask {
                        id,
                        title: id,
                        brief: "",
                        initiator: lucia_core::Initiator::Human,
                        source: "chat",
                        run_id: None,
                        cause: "",
                        tainted: false,
                    },
                    now,
                )
                .unwrap();
            store.set_task_agent(id, "helper").unwrap();
            store
                .move_task(id, lucia_core::TaskStatus::Running, "시작", now)
                .unwrap();
            if to == lucia_core::TaskStatus::Done {
                store
                    .move_task(id, lucia_core::TaskStatus::Reported, "보고", now)
                    .unwrap();
            }
            store.move_task(id, to, "끝", now).unwrap();
        }
        let r = record(&store, "helper");
        assert_eq!((r.assigned, r.open, r.closed, r.done), (3, 1, 2, 1));
        assert_eq!(r.done_ratio, Some(0.5));
        assert_eq!(
            r.last_failure.as_ref().map(|f| f.1.as_str()),
            Some("task-r2")
        );
    }
}
