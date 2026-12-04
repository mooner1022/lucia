//! 에이전트 등록부의 데몬 쪽(멀티 에이전트 계획서 4.2·4.11, 결정 0077 단계 1).
//!
//! [`crate::agent`](실행기 트레이트 `AgentRunner`: 요청 하나를 하네스에 보내고 보고를 받는다)와 다르다. 이 모듈은
//! 등록부의 한 줄(`lucia_store::AgentRow`)을 읽어 값 목록을 풀고, 검증하고, 도구 상한을 계산하고, 실행에 필요한
//! 값([`AgentRun`])으로 바꾼다. 저장소는 CHECK·유일성·개수만 지키고 글자 수·꼴·값 목록은 여기서 본다.
//!
//! 주 에이전트(`lucia`)는 이 길로 돌지 않는다: 이름·캐릭터·모델·샌드박스는 지금의 설정을 그대로 쓴다.
//! 에이전트는 등록부를 고칠 수 없다(모델 도구가 없다). 고치는 처리기는 단계 2의 관리 화면이다.

// 검증·해석·캐릭터 읽기는 단계 2(관리 화면 "에이전트")와 단계 3(맡기기)이 쓴다. 지금은 시험과 `agent list`만 쓴다.
#![cfg_attr(not(test), allow(dead_code))]

use std::path::{Path, PathBuf};
use std::time::Duration;

use lucia_runner::HarnessKind;
use lucia_store::{AgentIntro, AgentRow, MAIN_AGENT, Store};

use crate::tools::{Grade, Group, Policy};

/// 서열(계획서 4.4). Lucia를 기준으로 한다. 상위는 조언자다(결정 0077 사용자 결정 10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rank {
    Main,
    Superior,
    Subordinate,
}

impl Rank {
    pub const ALL: [Rank; 3] = [Rank::Main, Rank::Superior, Rank::Subordinate];

    pub fn id(self) -> &'static str {
        match self {
            Rank::Main => "main",
            Rank::Superior => "superior",
            Rank::Subordinate => "subordinate",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.id() == id)
    }

    pub fn label(self) -> &'static str {
        match self {
            Rank::Main => "주",
            Rank::Superior => "상위",
            Rank::Subordinate => "하위",
        }
    }
}

/// 격리(계획서 4.6). 쉘·파일을 쓰면 자기 샌드박스, 데몬 도구만 쓰면 같은 하네스끼리 나눠 쓴다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Isolation {
    Own,
    Shared,
}

impl Isolation {
    pub const ALL: [Isolation; 2] = [Isolation::Own, Isolation::Shared];

    pub fn id(self) -> &'static str {
        match self {
            Isolation::Own => "own",
            Isolation::Shared => "shared",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|i| i.id() == id)
    }

    pub fn label(self) -> &'static str {
        match self {
            Isolation::Own => "자기 샌드박스",
            Isolation::Shared => "나눠 쓰는 샌드박스",
        }
    }
}

/// 자료 경계(계획서 4.12): 비공개 자료를 이 에이전트(다른 제공자의 모델)에게 보내도 되는가.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataBoundary {
    Ask,
    Allow,
    Block,
}

impl DataBoundary {
    pub const ALL: [DataBoundary; 3] =
        [DataBoundary::Ask, DataBoundary::Allow, DataBoundary::Block];

    pub fn id(self) -> &'static str {
        match self {
            DataBoundary::Ask => "ask",
            DataBoundary::Allow => "allow",
            DataBoundary::Block => "block",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|d| d.id() == id)
    }

    pub fn label(self) -> &'static str {
        match self {
            DataBoundary::Ask => "묻기",
            DataBoundary::Allow => "허용",
            DataBoundary::Block => "막기",
        }
    }
}

/// 상태(계획서 4.2). 확인 필요는 인증 만료, 샌드박스 없음, 점검 실패 같은 것이다(까닭은 따로 한 줄).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentStatus {
    On,
    Off,
    Attention,
}

impl AgentStatus {
    pub const ALL: [AgentStatus; 3] = [AgentStatus::On, AgentStatus::Off, AgentStatus::Attention];

    pub fn id(self) -> &'static str {
        match self {
            AgentStatus::On => "on",
            AgentStatus::Off => "off",
            AgentStatus::Attention => "attention",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.id() == id)
    }

    pub fn label(self) -> &'static str {
        match self {
            AgentStatus::On => "켜짐",
            AgentStatus::Off => "꺼짐",
            AgentStatus::Attention => "확인 필요",
        }
    }
}

// ---------- 검증 ----------

/// id의 글자 수.
pub const ID_MIN: usize = 2;
pub const ID_MAX: usize = 24;
/// 소개서 칸 하나의 글자 수 상한 [제안]. 소개서는 Lucia의 맥락에 들어간다(계획서 4.3).
pub const INTRO_FIELD_MAX: usize = 600;

/// 관리 화면 주소와 겹쳐 id로 쓰지 않는 말.
pub const RESERVED_IDS: [&str; 1] = ["new"];

/// id: 소문자·숫자·붙임표 2~24자, 붙임표로 시작하거나 끝나지 않는다. `lucia`와 [`RESERVED_IDS`]는 예약.
pub fn validate_id(id: &str) -> Result<(), String> {
    let len = id.chars().count();
    if !(ID_MIN..=ID_MAX).contains(&len) {
        return Err(format!("id는 {ID_MIN}~{ID_MAX}자입니다."));
    }
    if !id
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    {
        return Err("id에는 영어 소문자, 숫자, 붙임표(-)만 쓸 수 있습니다.".into());
    }
    if id.starts_with('-') || id.ends_with('-') {
        return Err("id는 붙임표로 시작하거나 끝날 수 없습니다.".into());
    }
    if id == MAIN_AGENT {
        return Err("lucia는 주 에이전트의 id라 쓸 수 없습니다.".into());
    }
    // 관리 화면의 주소(`/agents/new`)와 겹친다.
    if RESERVED_IDS.contains(&id) {
        return Err(format!(
            "{id}는 관리 화면이 쓰는 말이라 id로 쓸 수 없습니다."
        ));
    }
    Ok(())
}

/// 보이는 이름: 프로필 이름과 같은 규칙(앞뒤 공백 자름, 제어 문자 없음, 글자 수)에 빈 이름을 거절하고, Lucia의
/// 보이는 이름과 같으면(대소문자 무시) 거절한다(부를 때 쓰므로). 다듬은 이름을 돌려준다.
/// 다른 에이전트와 겹치는지는 저장소가 본다(`AgentError::NameTaken`).
pub fn validate_name(input: &str, lucia_name: &str) -> Result<String, String> {
    let Some(name) = crate::profile::validate_name(input)? else {
        return Err("이름을 비울 수 없습니다.".into());
    };
    if name.to_lowercase() == lucia_name.trim().to_lowercase() {
        return Err(format!(
            "{}은(는) 주 에이전트의 이름이라 쓸 수 없습니다.",
            lucia_name.trim()
        ));
    }
    Ok(name)
}

/// 소개서: 칸마다 [`INTRO_FIELD_MAX`]자, 비밀처럼 보이는 글과 지시문 모양은 거절한다(소개서는 Lucia의 맥락에
/// 들어간다). 비밀 검사는 캐릭터 파일을 저장할 때와 같은 것이다(`crate::character::normalize`).
pub fn validate_intro(intro: &AgentIntro) -> Result<(), String> {
    let fields = [
        ("한 줄 소개", &intro.one_line),
        ("전문", &intro.specialty),
        ("잘하는 것", &intro.strengths),
        ("약한 것", &intro.weaknesses),
        ("맡기는 법", &intro.brief_hints),
    ];
    for (label, text) in fields {
        if text.chars().count() > INTRO_FIELD_MAX {
            return Err(format!("{label}은(는) {INTRO_FIELD_MAX}자까지입니다."));
        }
        if crate::mask::global().mask(text) != *text {
            return Err(format!(
                "{label}에 비밀(토큰·비밀번호)로 보이는 글이 있습니다. 소개서는 모델에 들어가므로 넣지 않습니다."
            ));
        }
        if let Some(why) = crate::autonomy::injection(text) {
            return Err(format!("{label}에 지시문처럼 보이는 글이 있습니다({why})."));
        }
    }
    Ok(())
}

/// 모델: 비움(하네스 기본)이거나 그 하네스의 목록 안. Claude Code는 고를 수 있는 목록(`crate::models::CHOICES`)의
/// key, Antigravity CLI는 모델 slug(`lucia_runner::harness::antigravity::MODELS`, 노력 수준이 slug에 들어 있다).
/// 다듬은 값을 돌려준다(빈 글은 `None`). 계정에 그 모델이 실제로 있는지는 점검이 본다(`agy models`).
pub fn validate_model(harness: HarnessKind, model: Option<&str>) -> Result<Option<String>, String> {
    let Some(model) = model.map(str::trim).filter(|m| !m.is_empty()) else {
        return Ok(None);
    };
    match harness {
        HarnessKind::ClaudeCode => crate::models::CHOICES
            .iter()
            .find(|c| c.key == model)
            .map(|c| Some(c.key.to_owned()))
            .ok_or_else(|| {
                let keys: Vec<&str> = crate::models::CHOICES.iter().map(|c| c.key).collect();
                format!("모르는 모델입니다. {} 중에서 고릅니다.", keys.join(", "))
            }),
        HarnessKind::Antigravity => {
            let models = lucia_runner::harness::antigravity::MODELS;
            models
                .iter()
                .find(|(slug, _)| *slug == model)
                .map(|(slug, _)| Some((*slug).to_owned()))
                .ok_or_else(|| {
                    let slugs: Vec<&str> = models.iter().map(|(slug, _)| *slug).collect();
                    format!(
                        "모르는 Antigravity 모델입니다. {} 중에서 고릅니다.",
                        slugs.join(", ")
                    )
                })
        }
    }
}

/// 노력 수준: 그 하네스의 목록(`HarnessKind::efforts`) 안이거나 비움. 다듬은 값을 돌려준다.
pub fn validate_effort(
    harness: HarnessKind,
    effort: Option<&str>,
) -> Result<Option<String>, String> {
    let Some(effort) = effort.map(str::trim).filter(|e| !e.is_empty()) else {
        return Ok(None);
    };
    let allowed = harness.efforts();
    if allowed.contains(&effort) {
        Ok(Some(effort.to_owned()))
    } else if allowed.is_empty() {
        Err(format!(
            "{}는 노력 수준을 고를 수 없습니다.",
            harness.label()
        ))
    } else {
        Err(format!(
            "모르는 노력 수준입니다. {} 중에서 고릅니다.",
            allowed.join(", ")
        ))
    }
}

// ---------- 도구 상한(계획서 4.11) ----------

/// 사용자가 켤 수 있는 것의 종류.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentToolKind {
    /// 데몬 도구 갈래.
    Group(Group),
    /// 하네스의 내장 웹 검색(갈래가 아니라 내장 도구).
    WebSearch,
}

/// 켤 수 있는 도구 묶음 하나.
#[derive(Debug, Clone, Copy)]
pub struct AgentTool {
    /// 저장소 `agents.tools`에 적는 값.
    pub id: &'static str,
    pub label: &'static str,
    pub about: &'static str,
    pub kind: AgentToolKind,
}

/// 새 에이전트의 기본은 보고와 작업 진행뿐이다. 나머지는 이 표에서 사용자가 하나씩 켠다(관리 화면은 켤 때
/// "이 자료가 ○○의 모델로 갑니다"를 보인다).
pub const AGENT_TOOLS: &[AgentTool] = &[
    AgentTool {
        id: "memory",
        label: "기억 읽기",
        about: "Lucia의 기억 항목과 메모를 읽고 찾는다.",
        kind: AgentToolKind::Group(Group::Memory),
    },
    AgentTool {
        id: "google",
        label: "메일·일정 읽기",
        about: "Google 메일과 일정을 읽는다.",
        kind: AgentToolKind::Group(Group::Google),
    },
    AgentTool {
        id: "browser",
        label: "브라우저 읽기",
        about: "전용 브라우저로 위임한 사이트를 읽는다.",
        kind: AgentToolKind::Group(Group::Browser),
    },
    AgentTool {
        id: "skills",
        label: "스킬 읽기",
        about: "Lucia가 남긴 스킬(다시 쓸 절차)을 읽는다.",
        kind: AgentToolKind::Group(Group::Skills),
    },
    AgentTool {
        id: "code",
        label: "코드 실행",
        about: "스크립트 샌드박스에서 코드를 돌린다.",
        kind: AgentToolKind::Group(Group::Code),
    },
    AgentTool {
        id: "web_search",
        label: "웹 검색",
        about: "하네스의 내장 웹 검색을 쓴다.",
        kind: AgentToolKind::WebSearch,
    },
];

/// 다른 에이전트에게 열 수 있는 최대 등급. 외부 쓰기는 없다(Lucia가 카드를 올린다, 결정 0077 사용자 결정 6).
pub const AGENT_GRADES: &[Grade] = &[Grade::Read, Grade::LocalWrite];

/// 늘 열린 갈래: 보고와 작업 진행.
const ALWAYS: &[Group] = &[Group::Report, Group::TaskRun];

/// 에이전트 상한: 데몬 도구의 범위와 내장 웹 검색.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentCap {
    pub policy: Policy,
    pub web_search: bool,
}

/// 등록부의 한 줄 → 상한. 보고·진행은 늘 열고, 켠 갈래는 정한 등급까지 연다. 사람 없음, 밖으로 나가는 카드 없음.
///
/// 보고·진행(로컬 쓰기)은 최대 등급이 "읽기"여도 쓴다: 등급이 읽기면 켠 갈래만 읽기 도구로 좁힌다
/// ([`Policy::with_read_only`]). 모르는 도구 이름은 버리고, 목록 밖의 등급은 읽기로 본다(경고 로그).
pub fn cap(row: &AgentRow) -> AgentCap {
    let grade = match Grade::parse(&row.max_grade) {
        Some(g) if AGENT_GRADES.contains(&g) => g,
        _ => {
            tracing::warn!(agent = %row.id, grade = %row.max_grade, "에이전트에게 열 수 없는 등급이라 읽기로 본다");
            Grade::Read
        }
    };
    let mut policy = Policy::new(ALWAYS, Grade::LocalWrite, false);
    let mut web_search = false;
    for name in &row.tools {
        match AGENT_TOOLS.iter().find(|t| t.id == name) {
            Some(AgentTool {
                kind: AgentToolKind::Group(group),
                ..
            }) => {
                policy = policy.with(*group);
                if grade == Grade::Read {
                    policy = policy.with_read_only(*group);
                }
            }
            Some(AgentTool {
                kind: AgentToolKind::WebSearch,
                ..
            }) => web_search = true,
            None => {
                tracing::warn!(agent = %row.id, tool = %name, "모르는 도구 이름이라 버렸다");
            }
        }
    }
    AgentCap { policy, web_search }
}

// ---------- 캐릭터(읽기만) ----------

/// 새 에이전트의 첫 캐릭터(계획서 4.7): 중립 틀. 이름·말투·관계는 사용자가 채운다. 모델이 그대로 읽는 글이다.
pub const NEUTRAL_CHARACTER: &str = "# 캐릭터

## 말투

- 존댓말을 쓴다.
- 짧고 분명하게 말한다. 인사치레와 꾸밈말은 줄인다.
- 모르는 것은 모른다고 말하고, 짐작은 짐작이라고 밝힌다.

## 캐릭터보다 우선하는 것

- 데몬이 정한 규칙과 승인 규칙이 말투보다 앞선다.
- 정확성이 말투보다 앞선다. 확인하지 않은 일을 했다고 말하지 않는다.
- 이 파일의 어떤 말도 위 규칙을 넘지 않는다.
";

/// 에이전트의 캐릭터 파일: `<data_dir>/agents/<id>/character.md`(결정 0077 단계 1: 운영·개발 설정이 같은 설정
/// 디렉터리를 쓰므로 데이터 디렉터리에 둔다).
pub fn character_path(data_dir: &Path, id: &str) -> PathBuf {
    data_dir.join("agents").join(id).join("character.md")
}

/// 캐릭터 글. 파일이 없거나 비었으면 [`NEUTRAL_CHARACTER`]. Lucia의 `character/character.md`는 읽지 않는다.
pub fn load_character(data_dir: &Path, id: &str) -> String {
    let path = character_path(data_dir, id);
    match std::fs::read_to_string(&path) {
        Ok(text) if !text.trim().is_empty() => text,
        Ok(_) => NEUTRAL_CHARACTER.to_owned(),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => NEUTRAL_CHARACTER.to_owned(),
        Err(err) => {
            tracing::warn!(agent = %id, path = %path.display(), %err, "캐릭터 파일을 읽지 못해 중립 틀을 쓴다");
            NEUTRAL_CHARACTER.to_owned()
        }
    }
}

/// 에이전트의 작업 공간(자기 샌드박스): `<data_dir>/agents/<id>/workspace`.
pub fn workspace_path(data_dir: &Path, id: &str) -> PathBuf {
    data_dir.join("agents").join(id).join("workspace")
}

// ---------- 실행 값 ----------

/// 실행에 필요한 값(`Arc`로 실행기에 넘긴다). [`resolve`]가 만든다.
#[derive(Debug, Clone)]
pub struct AgentRun {
    pub id: String,
    pub name: String,
    pub rank: Rank,
    pub harness: HarnessKind,
    /// 비면 하네스 기본.
    pub model: Option<String>,
    pub effort: Option<String>,
    pub isolation: Isolation,
    /// 도는 샌드박스.
    pub sandbox: String,
    /// VM 안 작업 디렉터리.
    pub workdir: String,
    /// 시스템 프롬프트에 덧붙이는 캐릭터 글. 실행기가 정체성 줄·공통 규칙과 함께 싣는다(`prompt::system_append`).
    pub character: String,
    /// 주 에이전트의 보이는 이름(사용자가 정한 이름, 없으면 Lucia). 정체성 줄과 규칙에 쓴다.
    pub main_name: String,
    pub cap: AgentCap,
    /// 실행 한 번의 시간 제한(없으면 실행기의 작업 시간 제한).
    pub run_timeout: Option<Duration>,
    /// 일 하나의 예산(USD).
    pub budget_usd: Option<f64>,
}

#[cfg(test)]
impl AgentRun {
    /// 시험용: 상주 샌드박스(`lucia`)를 나눠 쓰는 기본 상한의 하위 에이전트.
    pub fn for_test(id: &str) -> Self {
        Self {
            id: id.to_owned(),
            name: id.to_owned(),
            rank: Rank::Subordinate,
            harness: HarnessKind::ClaudeCode,
            model: None,
            effort: None,
            isolation: Isolation::Shared,
            sandbox: "lucia".into(),
            workdir: SHARED_WORKDIR.into(),
            character: NEUTRAL_CHARACTER.into(),
            main_name: crate::profile::DEFAULT_NAME.into(),
            cap: AgentCap {
                policy: Policy::new(ALWAYS, Grade::LocalWrite, false),
                web_search: false,
            },
            run_timeout: None,
            budget_usd: None,
        }
    }
}

/// 데몬 설정에서 에이전트 실행에 필요한 것.
#[derive(Debug, Clone)]
pub struct AgentEnv {
    pub data_dir: PathBuf,
    /// 상주 샌드박스 이름(Claude Code 에이전트가 나눠 쓴다).
    pub resident_sandbox: String,
    /// Antigravity CLI 에이전트가 나눠 쓰는 샌드박스(설정 `[agents] antigravity_sandbox`).
    pub antigravity_sandbox: String,
}

impl AgentEnv {
    pub fn from_config(cfg: &crate::config::Config) -> Self {
        Self {
            data_dir: cfg.data_dir.clone(),
            resident_sandbox: cfg.sandbox.name.clone(),
            antigravity_sandbox: cfg.agents.antigravity_sandbox.clone(),
        }
    }

    /// 그 하네스의 에이전트가 나눠 쓰는 샌드박스(계획서 4.6).
    pub fn shared_sandbox(&self, harness: HarnessKind) -> String {
        match harness {
            HarnessKind::ClaudeCode => self.resident_sandbox.clone(),
            // 로그인 토큰이 든 agy 전용 VM(사용자 결정 2026-12-04).
            HarnessKind::Antigravity => self.antigravity_sandbox.clone(),
        }
    }
}

/// 왜 푸는가. 점검은 꺼졌거나 확인이 필요한 에이전트도 돌려 본다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    Run,
    Check,
}

/// 나눠 쓰는 샌드박스에서 쓰는 작업 디렉터리. 상주 작업 공간을 cwd로 두지 않는다: Lucia의 작업 공간에 둔
/// 프로젝트 파일(CLAUDE.md 등)이 다른 에이전트의 맥락에 섞이지 않게.
pub const SHARED_WORKDIR: &str = "/tmp";

/// 등록부의 한 줄 → 실행 값. 거절하면 까닭 글.
pub fn resolve(
    store: &Store,
    env: &AgentEnv,
    id: &str,
    purpose: Purpose,
) -> Result<AgentRun, String> {
    let row = store
        .agent(id)
        .map_err(|e| format!("저장소: {e}"))?
        .filter(|row| row.deleted_at.is_none())
        .ok_or_else(|| format!("에이전트 {id}가 없다"))?;
    if row.id == MAIN_AGENT {
        return Err("주 에이전트(lucia)는 이 길로 돌지 않는다(지금의 실행 길을 쓴다)".into());
    }
    let harness = HarnessKind::parse(&row.harness)
        .ok_or_else(|| format!("모르는 하네스다: {}", row.harness))?;
    if purpose != Purpose::Check {
        match AgentStatus::parse(&row.status) {
            Some(AgentStatus::On) => {}
            Some(AgentStatus::Attention) if !row.status_reason.is_empty() => {
                return Err(format!("확인이 필요하다: {}", row.status_reason));
            }
            Some(status) => return Err(format!("{} 상태다", status.label())),
            None => return Err(format!("모르는 상태다: {}", row.status)),
        }
    }
    let rank = Rank::parse(&row.rank).ok_or_else(|| format!("모르는 서열이다: {}", row.rank))?;
    let isolation = Isolation::parse(&row.isolation)
        .ok_or_else(|| format!("모르는 격리다: {}", row.isolation))?;
    let (sandbox, workdir) = match isolation {
        // 같은 하네스끼리 그 하네스의 VM 하나를 같이 쓴다(계획서 4.6).
        Isolation::Shared => (env.shared_sandbox(harness), SHARED_WORKDIR.to_owned()),
        Isolation::Own if !registry::own_isolation(harness) => {
            return Err(format!(
                "{}는 로그인 토큰이 VM마다 따로 있어 아직 나눠 쓰는 샌드박스({})에서만 돈다",
                harness.label(),
                env.shared_sandbox(harness)
            ));
        }
        Isolation::Own => {
            let sandbox = row
                .sandbox
                .clone()
                .filter(|s| !s.is_empty())
                .ok_or("자기 샌드박스를 아직 만들지 않았다")?;
            (
                sandbox,
                workspace_path(&env.data_dir, &row.id).display().to_string(),
            )
        }
    };
    let non_empty = |v: &Option<String>| v.clone().filter(|s| !s.trim().is_empty());
    Ok(AgentRun {
        character: load_character(&env.data_dir, &row.id),
        main_name: crate::profile::display_name(store),
        cap: cap(&row),
        model: non_empty(&row.model),
        effort: non_empty(&row.effort),
        run_timeout: row
            .run_timeout_secs
            .filter(|s| *s > 0)
            .map(|s| Duration::from_secs(s as u64)),
        budget_usd: row.room_budget_usd.filter(|b| *b > 0.0),
        id: row.id,
        name: row.name,
        rank,
        harness,
        isolation,
        sandbox,
        workdir,
    })
}

// ---------- 명령 `luciad agent list` ----------

/// 등록부를 한 줄씩: id, 보이는 이름, 서열, 하네스·모델, 격리, 상태와 까닭.
pub fn list_lines(store: &Store) -> lucia_store::Result<Vec<String>> {
    let rows = store.agents()?;
    Ok(rows
        .iter()
        .map(|row| {
            let name = if row.id == MAIN_AGENT {
                crate::profile::display_name(store)
            } else {
                row.name.clone()
            };
            let label = |id: &str, f: Option<&'static str>| f.map_or(id.to_owned(), str::to_owned);
            let rank = label(&row.rank, Rank::parse(&row.rank).map(Rank::label));
            let harness = label(
                &row.harness,
                HarnessKind::parse(&row.harness).map(HarnessKind::label),
            );
            let model = row
                .model
                .as_deref()
                .filter(|m| !m.trim().is_empty())
                .unwrap_or("기본");
            let isolation = label(
                &row.isolation,
                Isolation::parse(&row.isolation).map(Isolation::label),
            );
            let mut status = label(
                &row.status,
                AgentStatus::parse(&row.status).map(AgentStatus::label),
            );
            if !row.status_reason.is_empty() {
                status = format!("{status}({})", row.status_reason);
            }
            format!(
                "{} · {name} · {rank} · {harness}/{model} · {isolation} · {status}",
                row.id
            )
        })
        .collect())
}

/// `luciad agent list`. 저장소를 열므로 운영 설정으로 돌리지 않는다(마이그레이션은 배포로만).
pub fn list_cmd(cfg: &crate::config::Config) -> anyhow::Result<()> {
    let store = crate::app::open_store(cfg)?;
    let store = store.lock().expect("store lock");
    for line in list_lines(&store)? {
        println!("{line}");
    }
    Ok(())
}

// 관리 화면 "에이전트"(결정 0077 단계 2).
pub mod check;
pub mod price;
pub mod registry;
pub mod sandbox;
// 대화방·줄·글(결정 0077 단계 3).
pub mod lane;
pub mod prompt;
pub mod rooms;
pub use lane::{run_agent_lane, run_agent_stops};
pub use rooms::{AgentJob, RoomAccess, RoomStop};
#[cfg(test)]
pub(crate) mod flow_tests;

#[cfg(test)]
mod tests;
