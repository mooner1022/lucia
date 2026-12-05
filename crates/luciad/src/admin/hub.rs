//! 카테고리의 요약(결정 0083): 홈 격자와 메뉴의 카테고리 칸(지금 상태 한 줄·확인할 것 수), 확인할 것의 자리.
//!
//! 글과 결은 여기서 정해 화면에 싣는다(화면이 데몬의 값으로 이름·설명을 계산하지 않는다). 스냅숏만으로 계산한다:
//! 스냅숏에 없는 개수(자율·꿈·기억·에이전트)는 [`HubCounts`]로 모아 스냅숏에 싣는다.

use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use lucia_store::Store;
use serde::Serialize;

use super::categories::{self, CATEGORIES};
use super::snapshot::{Notice, Snapshot, Tone, usd};

/// 스냅숏에 없는 개수(카테고리 요약과 확인할 것에 쓴다). 저장소에서 가볍게 센다.
#[derive(Debug, Clone, Default, Serialize)]
pub struct HubCounts {
    /// 자율 멈춤이 걸려 있다.
    pub autonomy_paused: bool,
    /// 오늘 자율에 쓴 돈과 하루 상한(없으면 상한 없음).
    pub autonomy_spent: f64,
    pub autonomy_cap: Option<f64>,
    /// 답을 기다리는 묻기(결정 0078 A3).
    pub asks_pending: usize,
    /// 확인을 기다리는 꿈의 연산(보류·물어보기).
    pub dream_waiting: usize,
    /// 결정을 기다리는 꿈의 제안.
    pub suggestions_open: usize,
    pub lessons_active: usize,
    /// 보관하지 않은 스킬.
    pub skills: usize,
    /// 주 에이전트 말고 등록된 에이전트.
    pub agents: usize,
    /// 열린 에이전트 대화방.
    pub rooms_open: usize,
}

/// 저장소에서 센다(관리 화면을 그릴 때마다 부른다).
pub fn counts(store: &Store, tz: Tz, now: DateTime<Utc>) -> HubCounts {
    use lucia_store::SkillStatus;
    HubCounts {
        autonomy_paused: crate::bounds::paused(store),
        autonomy_spent: crate::bounds::autonomy_spent(store, tz, now),
        autonomy_cap: crate::bounds::autonomy_cap(store),
        asks_pending: super::asks::load(store, tz, now).pending.len(),
        dream_waiting: store
            .dream_ops_with_status(&[
                crate::consolidate::status::HELD,
                crate::consolidate::status::ASK,
            ])
            .map(|v| v.len())
            .unwrap_or(0),
        suggestions_open: store.open_suggestions().map(|v| v.len()).unwrap_or(0),
        lessons_active: store.active_lessons().map(|v| v.len()).unwrap_or(0),
        skills: store
            .skills(&[
                SkillStatus::Pending,
                SkillStatus::Trial,
                SkillStatus::Active,
                SkillStatus::Stale,
            ])
            .map(|v| v.len())
            .unwrap_or(0),
        agents: store
            .agents()
            .unwrap_or_default()
            .iter()
            .filter(|a| a.id != lucia_store::MAIN_AGENT)
            .count(),
        rooms_open: store.open_agent_room_count(None).unwrap_or(0),
    }
}

/// 홈 격자의 타일과 메뉴 한 칸.
#[derive(Debug, Clone, Serialize)]
pub struct Summary {
    pub key: &'static str,
    pub label: &'static str,
    pub icon: &'static str,
    pub path: &'static str,
    /// 지금 상태 한 줄.
    pub status: String,
    pub tone: Tone,
    /// 확인할 것 수.
    pub attention: usize,
}

/// 확인할 것 하나가 어느 카테고리·탭의 것인가(주소로 가른다).
pub fn place(href: &str) -> Option<(&'static str, &'static str)> {
    let path = href.split(['#', '?']).next().unwrap_or(href);
    for c in CATEGORIES {
        if let Some(t) = c.tabs.iter().find(|t| t.path == path) {
            return Some((c.key, t.key));
        }
    }
    // 항목 세부(`/agents/<id>` 등): 주소가 앞머리로 맞는 가장 긴 탭.
    CATEGORIES
        .iter()
        .flat_map(|c| c.tabs.iter().map(move |t| (c, t)))
        .filter(|(_, t)| t.path != "/" && path.starts_with(&format!("{}/", t.path)))
        .max_by_key(|(_, t)| t.path.len())
        .map(|(c, t)| (c.key, t.key))
}

fn worst<'a>(notices: impl Iterator<Item = &'a Notice>) -> Option<Tone> {
    notices.map(|n| n.tone).max()
}

fn in_category<'a>(notices: &'a [Notice], key: &'a str) -> impl Iterator<Item = &'a Notice> + 'a {
    notices
        .iter()
        .filter(move |n| place(&n.href).is_some_and(|(c, _)| c == key))
}

fn open_goals(s: &Snapshot) -> usize {
    s.goals.iter().filter(|g| g.goal.status.open()).count()
}

fn checks_text(s: &Snapshot) -> (String, Tone) {
    let failed = s.checks.iter().filter(|c| !c.ok).count();
    if s.checks.is_empty() {
        ("점검 전".into(), Tone::Muted)
    } else if failed > 0 {
        (format!("점검 {failed}개 실패"), Tone::Bad)
    } else {
        ("점검 정상".into(), Tone::Ok)
    }
}

fn today_activity(s: &Snapshot) -> usize {
    let local = s.now.with_timezone(&s.tz).date_naive();
    s.activity
        .iter()
        .filter(|a| a.at.with_timezone(&s.tz).date_naive() == local)
        .count()
}

fn pending_approvals(s: &Snapshot) -> usize {
    s.approvals
        .iter()
        .filter(|a| a.status == lucia_store::ApprovalStatus::Pending)
        .count()
}

fn autonomy_text(s: &Snapshot) -> String {
    let h = &s.hub;
    if h.autonomy_paused {
        return "멈춤".into();
    }
    match h.autonomy_cap {
        Some(cap) => format!("켜짐 · 오늘 {} / {}", usd(h.autonomy_spent), usd(cap)),
        None => format!("켜짐 · 오늘 {}", usd(h.autonomy_spent)),
    }
}

fn discord_short(s: &Snapshot) -> &'static str {
    use crate::discord_ctl::DiscordState;
    match &s.discord.state {
        DiscordState::Connected { .. } => "연결됨",
        DiscordState::Connecting { .. } => "연결 중",
        DiscordState::Stopped { .. } => "멈춤",
        DiscordState::NotConfigured => "없음",
    }
}

/// 카테고리 하나의 지금 상태 한 줄과 확인할 것이 없을 때의 결.
fn category_status(key: &str, s: &Snapshot) -> (String, Tone) {
    let h = &s.hub;
    match key {
        "work" => (
            format!(
                "목표 {} · 작업 {} · 마감 {}",
                open_goals(s),
                s.tasks_open.len(),
                s.nudges.len()
            ),
            Tone::Muted,
        ),
        "activity" => {
            let pending = pending_approvals(s);
            let today = today_activity(s);
            if pending > 0 {
                (format!("승인 대기 {pending} · 오늘 {today}건"), Tone::Muted)
            } else {
                (format!("오늘 {today}건"), Tone::Muted)
            }
        }
        "autonomy" => (autonomy_text(s), Tone::Muted),
        "memory" => (
            format!(
                "항목 {} · 스킬 {} · 교훈 {}",
                s.memories.len(),
                h.skills,
                h.lessons_active
            ),
            Tone::Muted,
        ),
        "agents" => (
            format!("에이전트 {} · 열린 방 {}", h.agents, h.rooms_open),
            Tone::Muted,
        ),
        "connections" => {
            let (google, _) = super::derive::google_status(&s.google);
            let ok = matches!(
                s.discord.state,
                crate::discord_ctl::DiscordState::Connected { .. }
            ) && s.google.connected;
            (
                format!("Discord {} · Google {google}", discord_short(s)),
                if ok { Tone::Ok } else { Tone::Muted },
            )
        }
        "safety" => (
            format!(
                "권한: {} · 출구 검사 {}",
                s.security_mode.label(),
                if s.egress_block { "켜짐" } else { "꺼짐" }
            ),
            Tone::Muted,
        ),
        "system" => {
            let (checks, tone) = checks_text(s);
            (format!("{checks} · 오늘 {}", usd(s.today.cost_usd)), tone)
        }
        _ => (String::new(), Tone::Muted),
    }
}

/// 홈 격자와 메뉴의 카테고리 여덟 개.
pub fn summaries(s: &Snapshot, notices: &[Notice]) -> Vec<Summary> {
    CATEGORIES
        .iter()
        .map(|c| {
            let (status, calm) = category_status(c.key, s);
            let attention = in_category(notices, c.key).count();
            Summary {
                key: c.key,
                label: c.label,
                icon: c.icon,
                path: c.path(),
                status,
                tone: worst(in_category(notices, c.key)).unwrap_or(calm),
                attention,
            }
        })
        .collect()
}

/// 확인할 것을 화면에 싣는 꼴(카테고리·탭을 붙인다).
pub fn notice_json(n: &Notice) -> serde_json::Value {
    let (category, tab) = match place(&n.href) {
        Some((c, t)) => (Some(c), Some(t)),
        None => (None, None),
    };
    serde_json::json!({
        "tone": n.tone,
        "text": n.text,
        "page": n.href,
        "category": category,
        "tab": tab,
    })
}

/// 요청 주소의 자리(`nav`): 카테고리·탭과 항목 세부인지. 홈과 모르는 주소는 null.
pub fn nav_json(at: Option<categories::At>) -> serde_json::Value {
    match at {
        None => serde_json::Value::Null,
        Some(at) => serde_json::json!({
            "category": at.category.key,
            "tab": at.tab.key,
            "detail": at.detail,
        }),
    }
}
