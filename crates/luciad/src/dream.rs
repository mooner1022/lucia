//! 꿈(결정 0079): 밤의 정리. 여기는 모델 없는 부분이다: 설정, 코드 단계(준비·청소·돌아볼 것·마무리), 일기.
//! 모델 단계(되새김·통합)와 그 때(미루기·밤 예산)는 엔진 쪽 `crate::engine::dream`이 이 함수들 사이에 끼워 돈다.
//!
//! 한 밤의 단계([`STAGES`]): 준비(되돌리기 기준점) → 청소 → 돌아볼 것 → 되새김(모델) → 통합(모델) → 평가(모델) →
//! 내일 준비(로그인 점검·유휴 시간 준비, 결정 0079 B4) → 마무리(일기, 비용·걸린 시간, 생각 세션 닫기, 꿈 끝의 압축).
//! 한 단계가 실패해도 다음 단계를 한다.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Instant;

use chrono::{DateTime, Duration, NaiveDate, TimeZone as _, Utc};
use chrono_tz::Tz;
use lucia_store::{
    Dream, DreamSave, Origin, PruneBefore, ReviewBefore, ReviewItem, SessionRole, Store,
};
use serde_json::{Value, json};

/// 설정 키(JSON).
pub const KEY: &str = "dream.settings";
/// 내장 루틴.
pub const ROUTINE_ID: &str = "dream";
pub const ACTION: &str = "dream";
/// 세션 기록 백업(04:00) 뒤에 돈다.
pub const CRON: &str = "30 4 * * *";
/// 기억 읽기를 적기 시작한 때. 이 뒤로 기준 기간이 지나야 "오래 읽지 않은 기억"을 말한다.
pub const USAGE_SINCE_KEY: &str = "dream.usage_since";
/// 생각 틱이 기억을 꺼내 쓴 것을 적기 시작한 때(결정 0079 B2). 통합의 "안 쓰는 항목"이 읽는다.
pub const RECALL_SINCE_KEY: &str = "dream.recall_since";
/// 첫 청소 전에 뜬 저장소 사본의 경로.
pub const FIRST_BACKUP_KEY: &str = "dream.first_backup";

/// 기한을 두는 기록 하나.
pub struct Kept {
    pub id: &'static str,
    pub label: &'static str,
    /// 기본 기한(일).
    pub days: u32,
    pub note: &'static str,
}

/// 기한을 두는 기록들(화면의 순서).
pub const KEPT: [Kept; 7] = [
    Kept {
        id: "activity",
        label: "활동 기록",
        days: 180,
        note: "관리 화면 \"활동\"의 줄",
    },
    Kept {
        id: "run_tools",
        label: "도구 호출 기록",
        days: 90,
        note: "실행마다 부른 도구의 순서",
    },
    Kept {
        id: "signals",
        label: "신호의 내용",
        days: 90,
        note: "줄은 남기고 내용만 비운다(같은 신호가 다시 들어오지 않게)",
    },
    Kept {
        id: "notices",
        label: "보낸 알림",
        days: 90,
        note: "아직 보내지 못한 것은 남긴다",
    },
    Kept {
        id: "closed",
        label: "닫힌 승인·후속 조치·마감 챙기기·의제",
        days: 180,
        note: "열려 있는 것은 남긴다",
    },
    Kept {
        id: "revisions",
        label: "기억·스킬의 옛 판",
        days: 180,
        note: "항목마다 최근 판은 나이와 상관없이 남긴다",
    },
    Kept {
        id: "skill_uses",
        label: "스킬 사용 기록",
        days: 180,
        note: "",
    },
];

/// 기한의 범위(일). 0은 "지우지 않는다"로 따로 받는다.
pub const DAYS_RANGE: (u32, u32) = (30, 3650);
/// 항목마다 남기는 최근 판 수.
pub const KEEP_REVISIONS: u32 = 20;
pub const KEEP_RANGE: (u32, u32) = (5, 200);

/// 하룻밤 예산(달러)의 기본값과 범위(결정 0079 B2). 꿈의 비용은 자율 예산에 세지 않고 이것만 본다.
pub const NIGHT_USD: f64 = 1.5;
pub const NIGHT_USD_RANGE: (f64, f64) = (0.2, 10.0);
/// 하룻밤에 받는 통합 연산 수의 기본값과 범위.
pub const MAX_OPS: u32 = 10;
pub const MAX_OPS_RANGE: (u32, u32) = (1, 30);
/// 통합 모델 이름의 길이 상한(숙고의 모델 칸과 같다).
pub const MODEL_MAX: usize = 80;
/// 남은 밤 예산이 이보다 적으면 그 모델 단계를 건너뛴다. 실행 도중에 끊는 작은 상한은 걸지 않으므로(한 일이 버려진다)
/// 운영에서 잰 한 번의 값(되새김 0.28~0.71달러)을 보고 시작 전에만 본다.
pub const REFLECT_MIN_LEFT_USD: f64 = 0.3;
pub const CONSOLIDATE_MIN_LEFT_USD: f64 = 0.4;
/// 평가(결정 0079 B3)를 시작할 수 있는 남은 밤 예산의 바닥. 실행의 상한은 min([`EVALUATE_RUN_USD`], 남은 밤 예산)이다.
pub const EVALUATE_MIN_LEFT_USD: f64 = 0.3;
pub const EVALUATE_RUN_USD: f64 = 0.8;
/// 지난 평가가 본 신호의 끝(설정 키, RFC 3339). 없으면 24시간 전부터 본다.
pub const EVALUATED_UNTIL_KEY: &str = "dream.evaluated_until";
/// 쓰는 기억이 이보다 적으면 통합할 것이 없다.
pub const CONSOLIDATE_MIN_MEMORIES: usize = 5;
/// 04:30에 마지막 사용자 말에서 이만큼이 안 지났으면 깨어 있는 것으로 보고 모델 단계를 미룬다(모델 단계는 작업 큐
/// 안에서 돌아 그동안 대화가 기다린다).
pub const QUIET_MINUTES: i64 = 45;
/// 미룬 모델 단계를 기다리는 끝: 그 밤 날짜의 이 시각(데몬 시간대). 지나면 건너뛰고 되새김은 다음 밤에 모아서 한다.
pub const RESUME_UNTIL_HOUR: u32 = 18;

/// 단계의 키(일기의 `stages`)와 도는 순서.
pub mod stage {
    pub const PREPARE: &str = "prepare";
    pub const CLEANUP: &str = "cleanup";
    pub const REVIEW: &str = "review";
    pub const REFLECT: &str = "reflect";
    pub const CONSOLIDATE: &str = "consolidate";
    /// 자기 평가(결정 0079 B3): 통합 뒤, 마무리 앞.
    pub const EVALUATE: &str = "evaluate";
    /// 내일 준비(결정 0079 B4): 밤의 로그인 점검(모델 없음)과 유휴 시간 준비(모델). 평가 뒤, 마무리 앞.
    pub const TOMORROW: &str = "tomorrow";
    pub const FINISH: &str = "finish";
}
pub const STAGES: [&str; 8] = [
    stage::PREPARE,
    stage::CLEANUP,
    stage::REVIEW,
    stage::REFLECT,
    stage::CONSOLIDATE,
    stage::EVALUATE,
    stage::TOMORROW,
    stage::FINISH,
];

/// 단계의 이름(관리 화면, 개발 CLI).
pub fn stage_label(name: &str) -> &'static str {
    match name {
        stage::PREPARE => "준비",
        stage::CLEANUP => "청소",
        stage::REVIEW => "돌아볼 것",
        stage::REFLECT => "되새김",
        stage::CONSOLIDATE => "통합",
        stage::EVALUATE => "평가",
        stage::TOMORROW => "내일 준비",
        stage::FINISH => "마무리",
        _ => "그 밖",
    }
}

/// 미뤄지는 단계(모델 단계와 내일 준비). 미루기·포기·결과 글이 이 순서로 본다.
pub const MODEL_STAGES: [&str; 4] = [
    stage::REFLECT,
    stage::CONSOLIDATE,
    stage::EVALUATE,
    stage::TOMORROW,
];

/// 미룬 단계의 글.
pub const DEFERRED_TEXT: &str = "사용자가 깨어 있어 미룸";
/// 미룬 단계를 그날 18시까지 잇지 못했을 때의 글.
pub const NO_GAP_TEXT: &str = "틈이 없어 건너뜀";

/// 돌아볼 것의 기준(일).
pub const MEMORY_UNREAD_DAYS: i64 = 60;
pub const ROUTINE_PAUSED_DAYS: i64 = 30;
pub const GOAL_IDLE_DAYS: i64 = 14;
pub const GRANT_IDLE_DAYS: i64 = 90;
pub const WATCH_PAUSED_DAYS: i64 = 7;

/// 꿈의 설정. 저장 꼴은 version 1 그대로이고, B2에서 더한 칸은 없으면 기본값이다(옛 바이너리가 읽어도 깨지지 않게).
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// 밤마다 꿈을 꾼다.
    pub enabled: bool,
    /// 청소 단계(기한 지난 기록 지우기).
    pub cleanup: bool,
    /// 기록마다의 기한(일). 0이면 지우지 않는다.
    pub days: BTreeMap<&'static str, u32>,
    pub keep_revisions: u32,
    /// 되새김(하루 정리를 옮긴 것). 켜져 있으면 20:30의 하루 정리는 꿈에 맡기고 비킨다.
    pub reflect: bool,
    /// 통합(B2-나).
    pub consolidate: bool,
    /// 하룻밤 예산(달러).
    pub night_usd: f64,
    /// 하룻밤에 받는 통합 연산 수.
    pub max_ops: u32,
    /// 통합의 모델. 비면 주 모델(평가도 같은 모델을 쓴다).
    pub model: String,
    /// 자기 평가(결정 0079 B3).
    pub evaluate: bool,
    /// 내일 준비 단계(결정 0079 B4): 켜져 있으면 유휴 틱의 유휴 시간 준비와 밤의 로그인 점검은 꿈에 맡기고 비킨다.
    pub tomorrow: bool,
    /// 꿈 끝의 압축(결정 0079 B4): 모델 단계가 끝난 뒤 상주 대화 세션을 한 번 정리한다.
    pub compact: bool,
    /// 저장된 설정을 읽지 못했다: 청소를 하지 않는다(무엇을 지워도 되는지 모른다).
    pub broken: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            enabled: true,
            cleanup: true,
            days: KEPT.iter().map(|k| (k.id, k.days)).collect(),
            keep_revisions: KEEP_REVISIONS,
            reflect: true,
            consolidate: true,
            night_usd: NIGHT_USD,
            max_ops: MAX_OPS,
            model: String::new(),
            evaluate: true,
            tomorrow: true,
            compact: true,
            broken: false,
        }
    }
}

/// 받을 수 있는 밤 예산인가.
pub fn valid_night_usd(v: f64) -> bool {
    v.is_finite() && (NIGHT_USD_RANGE.0..=NIGHT_USD_RANGE.1).contains(&v)
}

/// 받을 수 있는 모델 이름인가(비면 주 모델). 숙고의 모델 칸과 같은 규칙.
pub fn valid_model(m: &str) -> bool {
    m.chars().count() <= MODEL_MAX
        && m.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':' | '[' | ']'))
}

impl Settings {
    pub fn parse(text: &str) -> Settings {
        let broken = Settings {
            cleanup: false,
            broken: true,
            ..Settings::default()
        };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else {
            return broken;
        };
        if v["version"] != 1 {
            return broken;
        }
        let mut out = Settings {
            enabled: v["enabled"].as_bool().unwrap_or(true),
            cleanup: v["cleanup"].as_bool().unwrap_or(true),
            reflect: v["reflect"].as_bool().unwrap_or(true),
            consolidate: v["consolidate"].as_bool().unwrap_or(true),
            evaluate: v["evaluate"].as_bool().unwrap_or(true),
            // B4에서 더한 칸: 옛 JSON에 없으면 켜짐(깨진 것으로 보지 않는다).
            tomorrow: v["tomorrow"].as_bool().unwrap_or(true),
            compact: v["compact"].as_bool().unwrap_or(true),
            ..Settings::default()
        };
        match v.get("night_usd") {
            None => {}
            Some(n) => match n.as_f64() {
                Some(n) if valid_night_usd(n) => out.night_usd = n,
                _ => return broken,
            },
        }
        match v.get("max_ops") {
            None => {}
            Some(n) => match n.as_u64().map(|n| n as u32) {
                Some(n) if (MAX_OPS_RANGE.0..=MAX_OPS_RANGE.1).contains(&n) => out.max_ops = n,
                _ => return broken,
            },
        }
        match v.get("model") {
            None => {}
            Some(m) => match m.as_str() {
                Some(m) if valid_model(m.trim()) => out.model = m.trim().to_owned(),
                _ => return broken,
            },
        }
        for k in &KEPT {
            match v["days"].get(k.id) {
                None => {}
                Some(d) => match d.as_u64().map(|d| d as u32) {
                    Some(d) if valid_days(d) => {
                        out.days.insert(k.id, d);
                    }
                    _ => return broken,
                },
            }
        }
        match v.get("keep_revisions") {
            None => {}
            Some(n) => match n.as_u64().map(|n| n as u32) {
                Some(n) if (KEEP_RANGE.0..=KEEP_RANGE.1).contains(&n) => out.keep_revisions = n,
                _ => return broken,
            },
        }
        out
    }

    pub fn to_json(&self) -> String {
        json!({
            "version": 1,
            "enabled": self.enabled,
            "cleanup": self.cleanup,
            "days": self.days,
            "keep_revisions": self.keep_revisions,
            "reflect": self.reflect,
            "consolidate": self.consolidate,
            "night_usd": self.night_usd,
            "max_ops": self.max_ops,
            "model": self.model,
            "evaluate": self.evaluate,
            "tomorrow": self.tomorrow,
            "compact": self.compact,
        })
        .to_string()
    }

    pub fn days_of(&self, id: &str) -> u32 {
        self.days.get(id).copied().unwrap_or(0)
    }

    fn before(&self, id: &str, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        match self.days_of(id) {
            0 => None,
            d => Some(now - Duration::days(i64::from(d))),
        }
    }

    fn prune_before(&self, now: DateTime<Utc>) -> PruneBefore {
        PruneBefore {
            old_activity: self.before("activity", now),
            old_run_tools: self.before("run_tools", now),
            old_signals: self.before("signals", now),
            old_notices: self.before("notices", now),
            old_closed: self.before("closed", now),
            old_revisions: self.before("revisions", now),
            keep_revisions: self.keep_revisions as usize,
            old_skill_uses: self.before("skill_uses", now),
        }
    }
}

/// 기한으로 받을 수 있는 값인가(0은 지우지 않음).
pub fn valid_days(d: u32) -> bool {
    d == 0 || (DAYS_RANGE.0..=DAYS_RANGE.1).contains(&d)
}

pub fn load(store: &Store) -> Settings {
    match store.setting(KEY) {
        Ok(Some(text)) => Settings::parse(&text),
        Ok(None) => Settings::default(),
        Err(_) => Settings {
            cleanup: false,
            broken: true,
            ..Settings::default()
        },
    }
}

/// 설정을 저장한다(관리 화면). 바뀐 것이 있으면 활동 기록에 남긴다.
pub fn save(store: &Store, next: &Settings, now: DateTime<Utc>) -> Result<bool, String> {
    if let Some((id, d)) = next.days.iter().find(|(_, d)| !valid_days(**d)) {
        return Err(format!(
            "{id}: 기한은 0(지우지 않음)이거나 {}~{}일이어야 합니다(받은 값 {d}).",
            DAYS_RANGE.0, DAYS_RANGE.1
        ));
    }
    if !(KEEP_RANGE.0..=KEEP_RANGE.1).contains(&next.keep_revisions) {
        return Err(format!(
            "남길 판 수는 {}~{} 사이여야 합니다.",
            KEEP_RANGE.0, KEEP_RANGE.1
        ));
    }
    if !valid_night_usd(next.night_usd) {
        return Err(format!(
            "밤 예산(달러)은 {}~{} 사이여야 합니다.",
            NIGHT_USD_RANGE.0, NIGHT_USD_RANGE.1
        ));
    }
    if !(MAX_OPS_RANGE.0..=MAX_OPS_RANGE.1).contains(&next.max_ops) {
        return Err(format!(
            "하룻밤 연산 상한은 {}~{} 사이여야 합니다.",
            MAX_OPS_RANGE.0, MAX_OPS_RANGE.1
        ));
    }
    if !valid_model(&next.model) {
        return Err(format!(
            "통합의 모델 이름은 영문·숫자와 - _ . : [ ]만, {MODEL_MAX}자까지입니다(비우면 주 모델)."
        ));
    }
    let current = load(store);
    if !current.broken && current == *next {
        return Ok(false);
    }
    store
        .set_setting(KEY, &next.to_json(), now)
        .map_err(|e| e.to_string())?;
    let _ = store.add_activity(
        "dream",
        &format!(
            "꿈 설정을 바꿈: 꿈 {}, 청소 {}, 되새김 {}, 통합 {}, 평가 {}, 내일 준비 {}, 꿈 끝의 압축 {}, 밤 예산 ${:.2}",
            on_off(next.enabled),
            on_off(next.cleanup),
            on_off(next.reflect),
            on_off(next.consolidate),
            on_off(next.evaluate),
            on_off(next.tomorrow),
            on_off(next.compact),
            next.night_usd
        ),
        None,
        now,
    );
    Ok(true)
}

fn on_off(on: bool) -> &'static str {
    if on { "켬" } else { "끔" }
}

/// 꿈이 하루 정리(되새김)를 맡는가: 꿈과 되새김이 켜져 있으면 20:30의 하루 정리는 비킨다(결정 0079 B2).
pub fn owns_wrapup(store: &Store) -> bool {
    let s = load(store);
    s.enabled && s.reflect
}

/// 꿈이 내일 준비를 맡는가(결정 0079 B4): 꿈과 내일 준비가 켜져 있으면 유휴 틱의 유휴 시간 준비와 밤의 로그인 점검은
/// 아무것도 하지 않는다. 그 밤의 꿈이 끝내 돌지 못한 날(18시에 포기)은 그냥 건너뛴다.
pub fn owns_tomorrow(store: &Store) -> bool {
    let s = load(store);
    s.enabled && s.tomorrow
}

/// 단계 하나가 끝난 모습(일기의 `state`). B1의 일기에는 이 칸이 없어 `ok`로 가린다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StageState {
    Done,
    /// 하지 않았다(꺼져 있음, 예산, 새 대화 없음, 볼 것이 없음 …). 실패가 아니다.
    Skipped,
    /// 사용자가 깨어 있어 미뤘다(조용해지면 잇는다).
    Deferred,
    Failed,
}

impl StageState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::Skipped => "skipped",
            Self::Deferred => "deferred",
            Self::Failed => "failed",
        }
    }

    /// 일기의 단계 하나에서 읽는다.
    pub fn of(stage: &Value) -> Self {
        match stage["state"].as_str() {
            Some("done") => Self::Done,
            Some("skipped") => Self::Skipped,
            Some("deferred") => Self::Deferred,
            Some("failed") => Self::Failed,
            _ if stage["ok"].as_bool().unwrap_or(false) => Self::Done,
            _ => Self::Failed,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Done => "함",
            Self::Skipped => "건너뜀",
            Self::Deferred => "미룸",
            Self::Failed => "실패",
        }
    }
}

/// 단계 하나의 결과(일기에 `{ok, state, text}`로 남는다).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stage {
    pub state: StageState,
    pub text: String,
}

impl Stage {
    pub fn done(text: impl Into<String>) -> Self {
        Self {
            state: StageState::Done,
            text: text.into(),
        }
    }

    pub fn skipped(text: impl Into<String>) -> Self {
        Self {
            state: StageState::Skipped,
            text: text.into(),
        }
    }

    pub fn deferred() -> Self {
        Self {
            state: StageState::Deferred,
            text: DEFERRED_TEXT.to_owned(),
        }
    }

    pub fn failed(text: impl Into<String>) -> Self {
        Self {
            state: StageState::Failed,
            text: text.into(),
        }
    }

    pub fn ok(&self) -> bool {
        self.state != StageState::Failed
    }

    fn to_json(&self) -> Value {
        json!({ "ok": self.ok(), "state": self.state.as_str(), "text": self.text })
    }
}

/// 한 번의 꿈이 끝난 모습.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    pub night: String,
    /// 꾸지 않았다(까닭).
    pub skipped: Option<String>,
    pub ok: bool,
    /// 마지막 실행 결과에 적을 한 줄.
    pub text: String,
    /// 이 패스의 청소가 지운 줄 수(표 → 수).
    pub removed: Vec<(String, usize)>,
    pub review: usize,
    /// 모델 단계가 미뤄져 기다린다.
    pub pending: bool,
    /// 그 밤의 실행들(`dreams.runs`)이 쓴 돈.
    pub cost_usd: f64,
}

fn skipped(night: String, why: &str) -> Outcome {
    Outcome {
        night,
        skipped: Some(why.to_owned()),
        ok: true,
        text: format!("건너뜀: {why}"),
        removed: Vec::new(),
        review: 0,
        pending: false,
        cost_usd: 0.0,
    }
}

fn failed(night: String, text: String) -> Outcome {
    Outcome {
        night,
        skipped: None,
        ok: false,
        text,
        removed: Vec::new(),
        review: 0,
        pending: false,
        cost_usd: 0.0,
    }
}

/// 스킬 돌보기(결정 0079 B3-나): 실패 세기와 읽으려다 막힌 오래된 스킬 되살리기. 모델과 상관없이 밤마다, 스킬 나이
/// 먹이기 **앞에** 한다(되살린 스킬이 곧바로 다시 오래됨·보관이 되지 않게). 한 일은 청소 단계 글에 덧붙인다.
pub fn care_skills(store: &Store, n: &mut Night, now: DateTime<Utc>) {
    let text = crate::skill_care::nightly(store, n.tz, now).text();
    if !text.is_empty() {
        n.append(stage::CLEANUP, &text, false);
    }
}

/// 꿈의 제안(결정 0079 B3-나)의 코드 부분: 기한 지난 제안 닫기와 코드 제안 만들기. 돌아볼 것을 모은 뒤, 모델과 상관없이
/// 밤마다(모델 단계를 미루거나 건너뛰는 밤에도) 한다. 한 일은 돌아볼 것 단계 글에 덧붙인다.
pub fn suggest(store: &Store, n: &mut Night, now: DateTime<Utc>) {
    let done = crate::suggestions::nightly(store, &n.night, &n.review, now);
    let text = done.text();
    if !text.is_empty() {
        n.append(stage::REVIEW, &text, false);
    }
}

/// 도는 꿈 한 패스: 04:30이나 "지금 꾸기"의 패스, 또는 미룬 모델 단계를 잇는 패스([`resume`]).
/// [`open`]으로 열고 단계를 채운 뒤 [`close`]로 일기를 쓴다.
pub struct Night {
    pub night: String,
    /// 관리 화면·개발 CLI의 "지금 꾸기"(때·미루기를 보지 않는다).
    pub manual: bool,
    /// 미룬 모델 단계를 잇는 패스다.
    pub resumed: bool,
    pub settings: Settings,
    pub tz: Tz,
    /// 모델 단계가 미뤄져 기다린다.
    pub pending: bool,
    stages: serde_json::Map<String, Value>,
    removed: Vec<(String, usize)>,
    review: Vec<ReviewItem>,
    note: String,
    /// 앞 패스까지 일한 시간(이어서 할 때).
    prior_ms: i64,
    /// 이 패스를 시작한 때(걸린 시간은 시계가 아니라 실제로 흐른 시간으로 잰다).
    started: Instant,
    /// 사람에게 알릴 것(통합을 자동으로 껐다, 명세 10절). 엔진이 꿈을 연 뒤 경보로 보낸다.
    pub alert: Option<String>,
    /// 마무리 글에 덧붙일 것(꿈 끝의 압축, 결정 0079 B4).
    finish_notes: Vec<String>,
}

impl Night {
    /// 오늘 밤 돌아볼 것(평가 단계의 재료).
    pub fn review_items(&self) -> &[ReviewItem] {
        &self.review
    }

    pub fn set(&mut self, name: &str, s: Stage) {
        self.stages.insert(name.to_owned(), s.to_json());
    }

    pub fn stage(&self, name: &str) -> Option<&Value> {
        self.stages.get(name)
    }

    /// 그 단계가 있고 실패하지 않았다.
    pub fn stage_ok(&self, name: &str) -> bool {
        self.stages
            .get(name)
            .is_some_and(|s| StageState::of(s) != StageState::Failed)
    }

    /// 단계 글에 한 조각을 덧붙인다(청소의 나머지). `failed`면 그 단계를 실패로 바꾼다.
    pub fn append(&mut self, name: &str, extra: &str, failed: bool) {
        let Some(s) = self.stages.get_mut(name) else {
            let stage = if failed {
                Stage::failed(extra)
            } else {
                Stage::done(extra)
            };
            self.set(name, stage);
            return;
        };
        let text = s["text"].as_str().unwrap_or("");
        let text = if text.is_empty() {
            extra.to_owned()
        } else {
            format!("{text} · {extra}")
        };
        s["text"] = json!(text);
        if failed {
            s["ok"] = json!(false);
            s["state"] = json!(StageState::Failed.as_str());
        }
    }

    /// 청소가 지운 줄을 더한다(대화 원본 등 엔진 쪽이 지운 것).
    pub fn add_removed(&mut self, table: &str, n: usize) {
        if n > 0 {
            self.removed.push((table.to_owned(), n));
        }
    }

    /// 모델 단계를 할 것이 있나(되새김이나 통합이 켜져 있다).
    pub fn wants_model(&self) -> bool {
        self.settings.reflect
            || self.settings.consolidate
            || self.settings.evaluate
            || self.settings.tomorrow
    }

    /// 마무리 단계 글에 덧붙일 한 조각(꿈 끝의 압축 결과, 결정 0079 B4). [`close`]가 싣는다.
    pub fn note_finish(&mut self, text: impl Into<String>) {
        self.finish_notes.push(text.into());
    }

    /// 모델 단계를 미룬다(사용자가 깨어 있다).
    pub fn defer(&mut self) {
        self.set(stage::REFLECT, Stage::deferred());
        self.set(stage::CONSOLIDATE, Stage::deferred());
        self.set(stage::EVALUATE, Stage::deferred());
        self.set(stage::TOMORROW, Stage::deferred());
        self.pending = true;
    }

    /// 미룬 단계를 하지 않고 닫는다(그날 18시가 지났거나 꿈이 꺼졌다).
    pub fn give_up(&mut self, why: &str) {
        for name in MODEL_STAGES {
            if self
                .stages
                .get(name)
                .is_none_or(|s| StageState::of(s) == StageState::Deferred)
            {
                self.set(name, Stage::skipped(why));
            }
        }
        self.pending = false;
    }

    fn ok(&self) -> bool {
        self.stages
            .values()
            .all(|s| StageState::of(s) != StageState::Failed)
    }

    fn removed_json(&self) -> Value {
        let mut map = serde_json::Map::new();
        for (table, n) in self.removed.iter().filter(|r| r.1 > 0) {
            let before = map.get(table).and_then(Value::as_u64).unwrap_or(0);
            map.insert(table.clone(), json!(before + *n as u64));
        }
        Value::Object(map)
    }

    fn elapsed_ms(&self) -> i64 {
        self.prior_ms + i64::try_from(self.started.elapsed().as_millis()).unwrap_or(i64::MAX)
    }

    fn save(
        &self,
        store: &Store,
        cost: f64,
        finished: Option<DateTime<Utc>>,
    ) -> lucia_store::Result<()> {
        store.save_dream(
            &self.night,
            &DreamSave {
                stages: &Value::Object(self.stages.clone()),
                removed: &self.removed_json(),
                review: &self.review,
                cost_usd: cost,
                note: &self.note,
                duration_ms: self.elapsed_ms(),
                pending: self.pending,
                finished_at: finished,
            },
        )
    }
}

/// 꿈을 연다: 설정을 읽고, 그 밤의 일기 줄을 만들고(직접 시키면 비우고 다시), 준비(되돌리기 기준점)와 청소(기한 지난
/// 기록)를 한다. 꾸지 않을 때는 `Err(그 결과)`. 하룻밤에 한 번이고, `manual`(관리 화면의 "지금")이면 꺼져 있어도,
/// 이미 꾼 밤이어도 다시 한다(그 밤의 일기·실행 목록·기준점을 새로 쓴다).
pub fn open(store: &Store, tz: Tz, now: DateTime<Utc>, manual: bool) -> Result<Night, Outcome> {
    let night = night_of(now, tz);
    let settings = load(store);
    if !settings.enabled && !manual {
        return Err(skipped(night, "꿈이 꺼져 있다"));
    }
    match store.begin_dream(&night, now) {
        Ok(true) => {}
        Ok(false) if manual => {
            if let Err(err) = store.restart_dream(&night, now) {
                return Err(failed(night, format!("꿈 일기를 열지 못했다: {err}")));
            }
        }
        Ok(false) => return Err(skipped(night, "이 밤의 꿈은 이미 꾸었다")),
        Err(err) => return Err(failed(night, format!("꿈 일기를 열지 못했다: {err}"))),
    }
    let mut n = Night {
        night,
        manual,
        resumed: false,
        settings,
        tz,
        pending: false,
        stages: serde_json::Map::new(),
        removed: Vec::new(),
        review: Vec::new(),
        note: String::new(),
        prior_ms: 0,
        started: Instant::now(),
        alert: None,
        finish_notes: Vec::new(),
    };
    // 1. 준비: 되돌리기 기준점. 다시 꾸는 밤(restart_dream)은 그 밤의 실행 목록과 처음 기준점을 그대로 둔다: 밤 통째
    // 되돌리기가 그 밤의 처음으로 돌아가야 한다.
    let prepared = prepare(store, &n.night);
    n.set(stage::PREPARE, prepared);
    // 통합의 자동 끄기(명세 10절): 지난 7밤에 되돌린 비율이 높으면 오늘 밤의 통합부터 끈다.
    n.alert = crate::consolidate::auto_off(store, &mut n.settings, &n.night, now);
    // 2. 청소(기한 지난 기록). 스킬 나이 먹이기와 대화 원본 지우기는 엔진 쪽이 이 단계에 덧붙인다.
    cleanup(store, &mut n, now);
    // 교훈의 상태 규칙(결정 0079 B3-가): 평가 스위치·모델과 상관없이 코드가 한다(가설 기한, 굳히기, 상한).
    let (expired, firmed, capped) = crate::lessons::housekeep(store, &n.night, now);
    let parts: Vec<String> = [
        (expired, "가설 기한으로 내림"),
        (firmed, "굳힘"),
        (capped, "상한으로 내림"),
    ]
    .into_iter()
    .filter(|(c, _)| *c > 0)
    .map(|(c, what)| format!("교훈 {what} {c}개"))
    .collect();
    if !parts.is_empty() {
        n.append(stage::CLEANUP, &parts.join("·"), false);
    }
    Ok(n)
}

/// 준비: 모든 기억 항목(보관함 포함)의 지금 판과 보관 여부를 기준점으로 적는다. 밤 통째 되돌리기가 이리로 돌아간다.
fn prepare(store: &Store, night: &str) -> Stage {
    // 다시 꾸는 밤은 처음 기준점을 그대로 쓴다(앞 패스가 고친 것까지 되돌릴 수 있게).
    if let Ok(Some(d)) = store.dream(night)
        && let Some(cp) = d.checkpoint.as_ref().and_then(Value::as_object)
    {
        return Stage::done(format!(
            "기억 {}개의 기준점(이 밤의 처음 것 그대로)",
            cp.len()
        ));
    }
    let list = match store.memory_checkpoint() {
        Ok(list) => list,
        Err(err) => return Stage::failed(format!("기준점을 만들지 못했다: {err}")),
    };
    let map: serde_json::Map<String, Value> = list
        .iter()
        .map(|(slug, rev, archived)| (slug.clone(), json!({ "rev": rev, "archived": archived })))
        .collect();
    match store.set_dream_checkpoint(night, &Value::Object(map)) {
        Ok(()) => Stage::done(format!("기억 {}개의 기준점", list.len())),
        Err(err) => Stage::failed(format!("기준점을 적지 못했다: {err}")),
    }
}

/// 청소: 기한 지난 기록을 지운다(첫 청소 전에는 저장소 사본을 뜬다).
fn cleanup(store: &Store, n: &mut Night, now: DateTime<Utc>) {
    if n.settings.broken {
        n.set(
            stage::CLEANUP,
            Stage::failed("꿈 설정을 읽지 못해 지우지 않았다. 관리 화면 \"꿈\"에서 다시 저장한다."),
        );
        return;
    }
    if !n.settings.cleanup {
        n.set(stage::CLEANUP, Stage::skipped("꺼져 있어 건너뜀"));
        return;
    }
    let backup = match first_backup(store, now) {
        Ok(backup) => backup,
        Err(why) => {
            n.set(
                stage::CLEANUP,
                Stage::failed(format!(
                    "첫 청소 전의 저장소 사본을 뜨지 못해 지우지 않았다: {why}"
                )),
            );
            return;
        }
    };
    match store.prune_old_records(&n.settings.prune_before(now)) {
        Ok(list) => {
            let total: usize = list.iter().map(|r| r.1).sum();
            n.set(stage::CLEANUP, Stage::done(format!("{total}줄 정리")));
            n.removed
                .extend(list.into_iter().map(|(t, c)| (t.to_owned(), c)));
            if let Some(path) = backup
                && total > 0
                && n.note.is_empty()
            {
                n.note = format!("첫 청소 전의 저장소 사본: {path}");
            }
        }
        Err(err) => n.set(
            stage::CLEANUP,
            Stage::failed(format!("지우지 못했다: {err}")),
        ),
    }
}

/// 돌아볼 것을 모은다(지우지 않는다). 스킬 나이 먹이기 뒤에 불러야 새로 오래됨이 된 스킬이 들어온다.
pub fn review(store: &Store, n: &mut Night, now: DateTime<Utc>) {
    match store.review_candidates(&review_before(store, now)) {
        Ok(list) => {
            n.set(stage::REVIEW, Stage::done(format!("{}건", list.len())));
            n.review = list;
        }
        Err(err) => n.set(
            stage::REVIEW,
            Stage::failed(format!("모으지 못했다: {err}")),
        ),
    }
}

/// 도는 중인 일기를 남긴다(모델 단계 앞에서: 데몬이 도중에 죽어도 코드 단계의 결과는 남게).
pub fn save_progress(store: &Store, n: &Night) {
    let cost = night_spent(store, &n.night);
    if let Err(err) = n.save(store, cost, None) {
        tracing::warn!(%err, night = %n.night, "꿈 일기를 중간에 남기지 못했다");
    }
}

/// 미룬 모델 단계를 잇는 패스를 저장된 일기로 만든다.
pub fn resume(store: &Store, d: Dream, tz: Tz) -> Night {
    let removed = d
        .removed
        .as_object()
        .into_iter()
        .flatten()
        .map(|(t, c)| (t.clone(), c.as_u64().unwrap_or(0) as usize))
        .collect();
    Night {
        night: d.night,
        manual: false,
        resumed: true,
        settings: load(store),
        tz,
        pending: d.pending,
        stages: d.stages.as_object().cloned().unwrap_or_default(),
        removed,
        review: serde_json::from_value(d.review).unwrap_or_default(),
        note: d.note,
        prior_ms: d.duration_ms,
        started: Instant::now(),
        alert: None,
        finish_notes: Vec::new(),
    }
}

/// 꿈을 맺는다: 마무리(비용·걸린 시간, 생각 세션 닫기), 일기, 활동 기록. 생각 세션은 첫 패스(04:30·지금 꾸기)에서만
/// 닫는다: 미룬 단계를 잇는 낮에는 숙고가 새로 연 그날의 세션일 수 있다. `pondering`: 숙고 턴이 도는 중(엔진의 표지).
pub fn close(store: &Store, mut n: Night, now: DateTime<Utc>, pondering: bool) -> Outcome {
    let cost = night_spent(store, &n.night);
    let ms = n.elapsed_ms();
    let session = if n.resumed {
        n.stage(stage::FINISH)
            .and_then(|s| s["session"].as_str())
            .unwrap_or("")
            .to_owned()
    } else {
        close_thinking(store, now, pondering)
    };
    let mut text = format!("비용 ${cost:.2} · {}", took_text(ms));
    if n.pending {
        text.push_str(" · 모델 단계는 조용해지면 이어서");
    }
    if n.resumed {
        text.push_str(&format!(
            " · {}에 이어서 마침",
            now.with_timezone(&n.tz).format("%H:%M")
        ));
    }
    if !session.is_empty() {
        text.push_str(&format!(" · {session}"));
    }
    for extra in &n.finish_notes {
        text.push_str(&format!(" · {extra}"));
    }
    let mut finish = Stage::done(text).to_json();
    finish["session"] = json!(session);
    n.stages.insert(stage::FINISH.to_owned(), finish);
    if let Err(err) = n.save(store, cost, Some(now)) {
        return Outcome {
            cost_usd: cost,
            ..failed(n.night, format!("꿈 일기를 쓰지 못했다: {err}"))
        };
    }
    let text = outcome_text(&n, cost);
    let _ = store.add_activity(
        "dream",
        &crate::mask::global().mask(&format!(
            "꿈({}{}): {text}",
            n.night,
            if n.resumed {
                ", 이어서"
            } else if n.manual {
                ", 지금 꾸기"
            } else {
                ""
            }
        )),
        None,
        now,
    );
    Outcome {
        ok: n.ok(),
        text,
        removed: n.removed.clone(),
        review: n.review.len(),
        pending: n.pending,
        cost_usd: cost,
        skipped: None,
        night: n.night,
    }
}

/// 열린 생각 세션(숙고)을 닫는다: 아침의 숙고가 새 세션으로 시작하게. 도는 숙고 턴이 있으면 두고, 그 까닭을 돌려준다.
fn close_thinking(store: &Store, now: DateTime<Utc>, pondering: bool) -> String {
    let running = pondering
        || store
            .recent_ponder_turns(1)
            .ok()
            .and_then(|t| t.into_iter().next())
            .is_some_and(|t| t.outcome == "running");
    if running {
        return "도는 숙고가 있어 생각 세션을 두었음".to_owned();
    }
    match store.active_session(SessionRole::Thinking) {
        Ok(Some(s)) => match store.close_session(&s.id, now) {
            Ok(()) => "생각 세션을 닫음".to_owned(),
            Err(err) => format!("생각 세션을 닫지 못했다: {err}"),
        },
        Ok(None) => "열린 생각 세션 없음".to_owned(),
        Err(err) => format!("생각 세션을 읽지 못했다: {err}"),
    }
}

/// 마지막 실행 결과에 적을 한 줄.
fn outcome_text(n: &Night, cost: f64) -> String {
    let total: usize = n.removed.iter().map(|r| r.1).sum();
    let mut text = format!("정리 {total}줄, 돌아볼 것 {}건", n.review.len());
    for name in MODEL_STAGES {
        if let Some(s) = n.stages.get(name) {
            let t: String = s["text"].as_str().unwrap_or("").chars().take(80).collect();
            text.push_str(&format!(" · {}: {t}", stage_label(name)));
        }
    }
    if cost > 0.0 {
        text.push_str(&format!(" · ${cost:.2}"));
    }
    text
}

/// 걸린 시간의 글("3초", "1분 35초").
pub fn took_text(ms: i64) -> String {
    let secs = (ms / 1000).max(0);
    if secs < 60 {
        format!("{secs}초")
    } else {
        format!("{}분 {}초", secs / 60, secs % 60)
    }
}

/// 그 밤의 실행들(`dreams.runs`)이 쓴 돈(원장의 합). 밤 예산과 일기의 비용.
pub fn night_spent(store: &Store, night: &str) -> f64 {
    let runs = store
        .dream(night)
        .ok()
        .flatten()
        .map(|d| d.runs)
        .unwrap_or_default();
    runs.iter()
        .map(|r| store.cost_with_prefix(r).unwrap_or(0.0))
        .sum()
}

/// 사용자가 깨어 있나: 마지막 사용자 말에서 [`QUIET_MINUTES`]분이 안 지났다.
pub fn awake(store: &Store, now: DateTime<Utc>) -> bool {
    store
        .episodes_since(
            now - Duration::minutes(QUIET_MINUTES),
            Some(Origin::User),
            1,
        )
        .is_ok_and(|e| !e.is_empty())
}

/// 미룬 모델 단계를 기다리는 끝: 그 밤 날짜의 [`RESUME_UNTIL_HOUR`]시(데몬 시간대). 날짜를 읽지 못하면 `None`(곧 닫는다).
pub fn resume_deadline(night: &str, tz: Tz) -> Option<DateTime<Utc>> {
    let date = NaiveDate::parse_from_str(night, "%Y-%m-%d").ok()?;
    let local = date.and_hms_opt(RESUME_UNTIL_HOUR, 0, 0)?;
    tz.from_local_datetime(&local)
        .earliest()
        .map(|t| t.with_timezone(&Utc))
}

/// 생각 틱이 꺼내 쓴 기억을 적는다(결정 0079 B2). 처음 부르면 적기 시작한 때([`RECALL_SINCE_KEY`])를 남긴다:
/// 그 뒤로 기준 기간이 지나야 "안 쓰는 항목"을 말할 수 있다.
pub fn record_recall(store: &Store, slugs: &[&str], now: DateTime<Utc>) {
    if matches!(store.setting(RECALL_SINCE_KEY), Ok(None)) {
        let _ = store.set_setting(RECALL_SINCE_KEY, &now.to_rfc3339(), now);
    }
    for slug in slugs {
        let _ = store.touch_memory_recall(slug, now);
    }
}

/// 그 밤의 이름(데몬 시간대의 날짜).
pub fn night_of(now: DateTime<Utc>, tz: Tz) -> String {
    now.with_timezone(&tz).format("%Y-%m-%d").to_string()
}

/// 첫 청소 전에 저장소 사본을 한 번 뜬다(기록 지우기는 되돌릴 수 없다). 이미 떴으면 그 경로.
/// 파일이 아닌 저장소(시험)면 뜰 것이 없다(`Ok(None)`).
fn first_backup(store: &Store, now: DateTime<Utc>) -> Result<Option<String>, String> {
    if let Ok(Some(path)) = store.setting(FIRST_BACKUP_KEY) {
        return Ok(Some(path));
    }
    let Some(db) = store.path() else {
        return Ok(None);
    };
    let dir = db
        .parent()
        .map(|d| d.join("backup"))
        .unwrap_or_else(|| PathBuf::from("backup"));
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let dest = dir.join(format!(
        "lucia.before-cleanup.{}.sqlite",
        now.format("%Y%m%d-%H%M%S")
    ));
    lucia_store::maintenance::backup_file(&db, &dest).map_err(|e| e.to_string())?;
    let path = dest.display().to_string();
    store
        .set_setting(FIRST_BACKUP_KEY, &path, now)
        .map_err(|e| e.to_string())?;
    Ok(Some(path))
}

/// 돌아볼 것의 기준일. 기억은 읽기를 적기 시작한 지 기준 기간이 지나야 본다.
fn review_before(store: &Store, now: DateTime<Utc>) -> ReviewBefore {
    let since = store
        .setting(USAGE_SINCE_KEY)
        .ok()
        .flatten()
        .and_then(|s| s.parse::<DateTime<Utc>>().ok());
    let since = match since {
        Some(t) => t,
        None => {
            let _ = store.set_setting(USAGE_SINCE_KEY, &now.to_rfc3339(), now);
            now
        }
    };
    let unread = now - Duration::days(MEMORY_UNREAD_DAYS);
    ReviewBefore {
        memory_unread: (since <= unread).then_some(unread),
        routine_paused: now - Duration::days(ROUTINE_PAUSED_DAYS),
        goal_idle: now - Duration::days(GOAL_IDLE_DAYS),
        grant_idle: now - Duration::days(GRANT_IDLE_DAYS),
        watch_paused: now - Duration::days(WATCH_PAUSED_DAYS),
    }
}

/// 돌아볼 것의 종류 이름.
pub fn review_label(kind: &str) -> &'static str {
    match kind {
        "memory_unread" => "오래 읽지 않은 기억",
        "routine_paused" => "오래 멈춘 루틴",
        "goal_idle" => "진행이 없는 목표",
        "skill_stale" => "오래된 스킬",
        "grant_idle" => "오래 쓰지 않은 사이트 위임",
        "watch_paused" => "멈춘 감시",
        _ => "그 밖",
    }
}

/// 지운 줄의 표 이름.
pub fn removed_label(table: &str) -> &'static str {
    match table {
        "activity" => "활동 기록",
        "run_tools" => "도구 호출 기록",
        "signals" => "신호의 내용",
        "notices" => "보낸 알림",
        "approvals" => "닫힌 승인",
        "followups" => "닫힌 후속 조치",
        "nudges" => "닫힌 마감 챙기기",
        "agenda_items" => "닫힌 의제",
        "memory_revisions" => "기억의 옛 판",
        "skill_revisions" => "스킬의 옛 판",
        "skill_uses" => "스킬 사용 기록",
        "dream_ops" => "꿈 통합의 지난 연산",
        "episodes" => "대화 원본",
        _ => "그 밖",
    }
}

/// 코드 단계만으로 꿈을 한 번 꾼다(시험용: 모델 단계는 엔진 쪽 `Engine::dream`이 끼워 돈다).
#[cfg(test)]
pub fn run(store: &Store, tz: Tz, now: DateTime<Utc>, manual: bool) -> Outcome {
    match open(store, tz, now, manual) {
        Err(out) => out,
        Ok(mut n) => {
            care_skills(store, &mut n, now);
            review(store, &mut n, now);
            suggest(store, &mut n, now);
            close(store, n, now, false)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> DateTime<Utc> {
        s.parse().unwrap()
    }

    const TZ: Tz = chrono_tz::Asia::Seoul;

    #[test]
    fn settings_roundtrip_and_broken_settings_do_not_clean() {
        let d = Settings::default();
        assert!(d.enabled && d.cleanup && !d.broken);
        assert_eq!(d.days_of("activity"), 180);
        assert_eq!(Settings::parse(&d.to_json()), d);
        let custom = Settings::parse(
            r#"{"version":1,"enabled":false,"cleanup":true,"days":{"activity":0,"signals":365},"keep_revisions":50}"#,
        );
        assert!(!custom.enabled && !custom.broken);
        assert_eq!(custom.days_of("activity"), 0, "0은 지우지 않음");
        assert_eq!(custom.days_of("signals"), 365);
        assert_eq!(custom.days_of("notices"), 90, "적지 않은 것은 기본값");
        assert_eq!(custom.keep_revisions, 50);
        assert!(
            custom
                .prune_before(at("2026-12-02T00:00:00Z"))
                .old_activity
                .is_none()
        );
        // 읽지 못한 설정: 청소를 끈다.
        for bad in [
            "{",
            r#"{"version":2}"#,
            r#"{"version":1,"days":{"activity":3}}"#,
            r#"{"version":1,"keep_revisions":1}"#,
            r#"{"version":1,"night_usd":0.1}"#,
            r#"{"version":1,"night_usd":11}"#,
            r#"{"version":1,"night_usd":"많이"}"#,
            r#"{"version":1,"max_ops":0}"#,
            r#"{"version":1,"max_ops":31}"#,
            r#"{"version":1,"model":"a b"}"#,
            r#"{"version":1,"model":3}"#,
        ] {
            let s = Settings::parse(bad);
            assert!(s.broken && !s.cleanup, "{bad}");
        }
    }

    /// 결정 0079 B2: B1 때 저장한 설정(새 칸 없음)은 그대로 읽히고 새 칸은 기본값이다. 새 칸도 저장·읽기가 맞는다.
    #[test]
    fn old_settings_read_as_is_and_new_fields_roundtrip() {
        let b1 = r#"{"version":1,"enabled":true,"cleanup":false,"days":{"activity":365},"keep_revisions":30}"#;
        let s = Settings::parse(b1);
        assert!(!s.broken && s.enabled && !s.cleanup);
        assert_eq!(s.days_of("activity"), 365);
        assert_eq!(s.keep_revisions, 30);
        assert!(s.reflect && s.consolidate);
        assert_eq!(s.night_usd, NIGHT_USD);
        assert_eq!(s.max_ops, MAX_OPS);
        assert_eq!(s.model, "");
        // 결정 0079 B4: 내일 준비·꿈 끝의 압축 칸이 없는 옛 JSON(B3까지)도 깨진 것이 아니고 둘은 켜짐이다.
        let b3 = r#"{"version":1,"enabled":true,"cleanup":true,"days":{},"keep_revisions":20,"reflect":true,"consolidate":true,"night_usd":1.5,"max_ops":10,"model":"","evaluate":false}"#;
        let s3 = Settings::parse(b3);
        assert!(!s3.broken && s3.cleanup && !s3.evaluate);
        assert!(s3.tomorrow && s3.compact);
        assert!(!Settings::parse(r#"{"version":1,"tomorrow":false}"#).tomorrow);
        assert!(!Settings::parse(r#"{"version":1,"compact":false}"#).compact);
        let off = Settings {
            tomorrow: false,
            compact: false,
            ..Settings::default()
        };
        assert_eq!(Settings::parse(&off.to_json()), off);
        let custom = Settings {
            reflect: false,
            consolidate: true,
            night_usd: 0.8,
            max_ops: 3,
            model: "sonnet".into(),
            ..Settings::default()
        };
        assert_eq!(Settings::parse(&custom.to_json()), custom);
        // 저장도 범위를 본다.
        let store = Store::open_in_memory().unwrap();
        let now = at("2026-12-02T00:00:00Z");
        for bad in [
            Settings {
                night_usd: 20.0,
                ..Settings::default()
            },
            Settings {
                max_ops: 0,
                ..Settings::default()
            },
            Settings {
                model: "모델".into(),
                ..Settings::default()
            },
        ] {
            assert!(save(&store, &bad, now).is_err(), "{bad:?}");
        }
        assert_eq!(save(&store, &custom, now), Ok(true));
        assert_eq!(load(&store), custom);
        // 되새김을 끄면 20:30의 하루 정리가 다시 돈다.
        assert!(!owns_wrapup(&store));
        save(&store, &Settings::default(), now).unwrap();
        assert!(owns_wrapup(&store));
    }

    /// 결정 0079 B2: 깨어 있음(마지막 사용자 말 45분), 미룬 단계의 끝(그 밤 18시), 꺼내 씀 기록.
    #[test]
    fn awake_deadline_and_recall_helpers() {
        let store = Store::open_in_memory().unwrap();
        let now = at("2026-12-02T19:30:00Z"); // 서울 12월 3일 04:30
        assert!(!awake(&store, now));
        store
            .add_episode(&lucia_store::NewEpisode::user(
                "dm",
                "아직 안 잤어",
                now - Duration::minutes(QUIET_MINUTES - 1),
            ))
            .unwrap();
        assert!(awake(&store, now));
        assert!(!awake(&store, now + Duration::minutes(2)));
        assert_eq!(
            resume_deadline("2026-12-03", TZ),
            Some(at("2026-12-03T09:00:00Z"))
        );
        assert_eq!(resume_deadline("어제", TZ), None);
        // 꺼내 씀: 처음 적은 때를 남기고, 그 뒤로는 바꾸지 않는다.
        store
            .write_memory(
                &lucia_store::MemoryWrite {
                    slug: "trip",
                    section: lucia_store::MemorySection::Topic,
                    title: "여행",
                    summary: "요약",
                    body: "- 내용",
                },
                None,
                lucia_store::MemoryAuthor::Agent,
                None,
                "만듦",
                now,
            )
            .unwrap();
        record_recall(&store, &[], now);
        let since = store.setting(RECALL_SINCE_KEY).unwrap();
        assert_eq!(since, Some(now.to_rfc3339()));
        record_recall(&store, &["trip"], now + Duration::hours(1));
        assert_eq!(store.setting(RECALL_SINCE_KEY).unwrap(), since);
        assert_eq!(store.memory_usages().unwrap()["trip"].recall_count, 1);
    }

    #[test]
    fn a_dream_cleans_once_a_night_and_writes_the_diary() {
        let store = Store::open_in_memory().unwrap();
        let now = at("2026-12-02T19:30:00Z"); // 서울 12월 3일 04:30
        store
            .add_activity("x", "옛 활동", None, now - Duration::days(200))
            .unwrap();
        store
            .add_activity("x", "새 활동", None, now - Duration::days(1))
            .unwrap();
        let out = run(&store, TZ, now, false);
        assert_eq!(out.night, "2026-12-03");
        assert!(out.ok && out.skipped.is_none(), "{out:?}");
        assert_eq!(
            out.removed.iter().find(|r| r.0 == "activity").map(|r| r.1),
            Some(1)
        );
        let diary = store.dream("2026-12-03").unwrap().unwrap();
        assert!(diary.finished_at.is_some());
        assert_eq!(diary.removed["activity"], 1);
        assert_eq!(diary.stages["cleanup"]["ok"], true);
        assert_eq!(diary.stages["review"]["ok"], true);
        // B2: 준비(기준점)와 마무리가 일기에 남는다. 모델 단계는 엔진 쪽이 끼운다.
        assert_eq!(diary.stages["prepare"]["state"], "done");
        assert_eq!(diary.stages["finish"]["ok"], true);
        assert_eq!(diary.checkpoint, Some(serde_json::json!({})));
        assert!(!diary.pending);
        // 같은 밤에는 다시 꾸지 않는다. 직접 시키면 다시 한다.
        let again = run(&store, TZ, now + Duration::minutes(5), false);
        assert!(again.skipped.is_some());
        let manual = run(&store, TZ, now + Duration::minutes(6), true);
        assert!(manual.skipped.is_none());
        assert!(manual.removed.iter().all(|r| r.1 == 0));
        // 활동 기록에 꿈이 남는다(새 활동 + 꿈 두 번).
        let kinds: Vec<String> = store
            .recent_activity(10)
            .unwrap()
            .into_iter()
            .map(|a| a.kind)
            .collect();
        assert_eq!(kinds.iter().filter(|k| *k == "dream").count(), 2);
    }

    #[test]
    fn switches_and_broken_settings_are_respected() {
        let store = Store::open_in_memory().unwrap();
        let now = at("2026-12-02T19:30:00Z");
        let old = now - Duration::days(400);
        store.add_activity("x", "옛 활동", None, old).unwrap();
        // 꿈 끔: 밤에는 꾸지 않는다.
        let off = Settings {
            enabled: false,
            ..Settings::default()
        };
        assert_eq!(save(&store, &off, now), Ok(true));
        assert_eq!(
            save(&store, &off, now),
            Ok(false),
            "같은 값은 다시 쓰지 않는다"
        );
        assert!(run(&store, TZ, now, false).skipped.is_some());
        assert!(store.dream("2026-12-03").unwrap().is_none());
        // 청소 끔: 일기는 쓰되 지우지 않는다.
        let no_clean = Settings {
            cleanup: false,
            ..Settings::default()
        };
        save(&store, &no_clean, now).unwrap();
        let out = run(&store, TZ, now, false);
        assert!(out.ok && out.removed.is_empty());
        // 깨진 설정: 지우지 않고 실패로 적는다.
        store.set_setting(KEY, "{", now).unwrap();
        let broken = run(&store, TZ, now + Duration::days(1), false);
        assert!(!broken.ok);
        assert_eq!(
            store
                .recent_activity(50)
                .unwrap()
                .iter()
                .filter(|a| a.summary == "옛 활동")
                .count(),
            1,
            "지우지 않았다"
        );
        // 잘못된 값은 저장하지 않는다.
        let mut bad = Settings::default();
        bad.days.insert("activity", 3);
        assert!(save(&store, &bad, now).is_err());
    }

    #[test]
    fn unread_memories_are_not_reviewed_until_reading_has_been_tracked_long_enough() {
        let store = Store::open_in_memory().unwrap();
        let now = at("2026-12-02T19:30:00Z");
        store
            .write_memory(
                &lucia_store::MemoryWrite {
                    slug: "old-trip",
                    section: lucia_store::MemorySection::Topic,
                    title: "지난 여행",
                    summary: "요약",
                    body: "- 내용",
                },
                None,
                lucia_store::MemoryAuthor::Agent,
                None,
                "만듦",
                now - Duration::days(300),
            )
            .unwrap();
        // 첫 밤: 읽기를 적기 시작한 날이라 "오래 읽지 않았다"를 말하지 않는다.
        let first = run(&store, TZ, now, false);
        assert_eq!(first.review, 0);
        // 기준 기간이 지난 뒤에는 나온다.
        let later = now + Duration::days(MEMORY_UNREAD_DAYS + 1);
        let out = run(&store, TZ, later, false);
        assert_eq!(out.review, 1);
        let diary = store.dream(&night_of(later, TZ)).unwrap().unwrap();
        assert_eq!(diary.review[0]["kind"], "memory_unread");
        assert_eq!(review_label("memory_unread"), "오래 읽지 않은 기억");
        // 그 사이에 읽었으면 나오지 않는다.
        store.touch_memory_read("old-trip", later).unwrap();
        let after = run(&store, TZ, later + Duration::days(1), false);
        assert_eq!(after.review, 0);
    }

    /// 꿈의 코드 부분(결정 0079 B3-나): 돌아볼 것이 제안이 되고 그 일이 돌아볼 것 단계 글에 붙는다.
    #[test]
    fn a_night_turns_review_items_into_suggestions() {
        let store = Store::open_in_memory().unwrap();
        let now = at("2026-12-02T19:30:00Z");
        let made = now - Duration::days(GOAL_IDLE_DAYS + 5);
        store
            .create_goal(
                "g1",
                &lucia_store::NewGoal {
                    title: "운동 습관",
                    purpose: "",
                    success: "",
                    deadline: None,
                    interests: "",
                    review_every_hours: 24,
                    next_review_at: made + Duration::hours(24),
                    conversation: None,
                    kind: lucia_store::GoalKind::Goal,
                },
                made,
            )
            .unwrap()
            .unwrap();
        let out = run(&store, TZ, now, false);
        assert_eq!(out.review, 1);
        let open = store.open_suggestions().unwrap();
        assert_eq!(open.len(), 1);
        assert_eq!(open[0].kind, crate::suggestions::kind::STALLED_GOAL);
        let diary = store.dream(&night_of(now, TZ)).unwrap().unwrap();
        let text = diary.stages[stage::REVIEW]["text"].as_str().unwrap_or("");
        assert!(text.contains("새 제안 1개"), "{text}");
    }
}
