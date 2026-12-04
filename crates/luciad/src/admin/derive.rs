//! 화면이 스스로 계산하지 않도록 데몬이 붙여 주는 값(결정 0061). 예전에는 서버에서 HTML을 그리는 화면 코드가 데몬의
//! 함수를 불러 이름·결·설명을 만들었다. 화면이 브라우저로 옮겨 갔으므로, 그 값은 JSON에 실어 보낸다.
//!
//! - **항목마다 `ui`**: 직렬화한 스냅숏의 항목(과 `extra`의 항목)에 `ui` 칸을 붙인다. 이름표, 결(tone), 불리언 같은 것.
//! - **스냅숏 전체의 `ui`**: 여러 칸을 합쳐야 나오는 값(`snapshot.ui`).
//! - **상수 표(`consts`)**: 데이터와 상관없는 이름표·한도·목록. 표의 `key`는 항목의 `ui`가 싣는 같은 이름의 `*_key`와
//!   맞춘다(열거형을 그대로 직렬화하면 `"Strict"`처럼 대문자로 시작해 표의 `as_str()` 값과 다르다).
//!
//! 무엇이 어디에 실리는지는 `web/admin/docs/derived.md`에 있다. 예전 화면 코드에만 있던 표(활동 아이콘,
//! 위임 출처 이름 …)는 이 파일로 옮겼고, 그 코드는 지웠다.

use lucia_store::{ApprovalStatus, FollowupStatus, MemoryAction, MemoryAuthor, WatchStatus};
use serde::Serialize;
use serde_json::{Value, json};

use super::snapshot::{self, ActivityFilter, GoogleView, Page, Snapshot, Tone};
use crate::gateway::Role;

fn set_ui(item: &mut Value, ui: Value) {
    if let Some(map) = item.as_object_mut() {
        map.insert("ui".into(), ui);
    }
}

/// `path`(JSON 포인터)의 배열 항목마다 `ui`를 붙인다. `typed`는 같은 순서의 원래 값이다.
fn each<T>(snap: &mut Value, path: &str, typed: &[T], ui: impl Fn(&T) -> Value) {
    if let Some(list) = snap.pointer_mut(path).and_then(Value::as_array_mut) {
        for (item, t) in list.iter_mut().zip(typed) {
            set_ui(item, ui(t));
        }
    }
}

/// `[[A, B], …]` 짝 배열의 첫 요소(A)에 `ui`를 붙인다.
fn each_first<A, B>(snap: &mut Value, path: &str, typed: &[(A, B)], ui: impl Fn(&A) -> Value) {
    if let Some(list) = snap.pointer_mut(path).and_then(Value::as_array_mut) {
        for (pair, (a, _)) in list.iter_mut().zip(typed) {
            if let Some(first) = pair.get_mut(0) {
                set_ui(first, ui(a));
            }
        }
    }
}

/// 값을 JSON으로 만들고 `ui`를 붙여 돌려준다(`extra`의 항목들이 쓴다).
pub(super) fn with_ui<T: Serialize>(item: &T, ui: Value) -> Value {
    let mut value = serde_json::to_value(item).unwrap_or(Value::Null);
    set_ui(&mut value, ui);
    value
}

/// 직렬화한 스냅숏의 항목마다 `ui`를 붙이고, 스냅숏 전체의 `ui`도 단다.
pub fn decorate(snap: &mut Value, s: &Snapshot) {
    decorate_status(snap, s);
    decorate_work(snap, s);
    decorate_automation(snap, s);
    decorate_code_mode(snap, s);
    decorate_lucia(snap, s);
    decorate_connections(snap, s);
    decorate_browser(snap, s);
    decorate_settings(snap, s);
    super::setup::decorate(snap, s);
    if let Some(map) = snap.as_object_mut() {
        map.insert("ui".into(), whole(s));
    }
}

/// 상태와 기록: 활동, 정기 루틴, 승인, 상주 세션, 백업, Discord, Google.
fn decorate_status(snap: &mut Value, s: &Snapshot) {
    each(snap, "/activity", &s.activity, |a| {
        let groups: Vec<&str> = ActivityFilter::ALL
            .iter()
            .filter(|f| f.matches(&a.kind))
            .map(|f| f.key())
            .collect();
        json!({
            "label": snapshot::activity_label(&a.kind),
            "tone": snapshot::activity_tone(&a.kind),
            "groups": groups,
            "icon": activity_icon(&a.kind),
            "detail": activity_detail(&a.kind, &a.summary),
        })
    });
    each(snap, "/schedules", &s.schedules, |sch| {
        json!({
            "label": snapshot::routine_label(&sch.id),
            "cron_text": snapshot::cron_text(&sch.spec),
        })
    });
    each(snap, "/approvals", &s.approvals, |a| {
        let (label, tone) = snapshot::approval_status(a.status);
        json!({
            "status": label,
            "tone": tone,
            "pending": a.status == ApprovalStatus::Pending,
        })
    });
    if let (Some(session), Some(row)) = (snap.get_mut("session"), &s.session) {
        // 상주 세션 ID는 앞 8자만 보인다(글자 단위로 자른다).
        let short_id: String = row.id.chars().take(8).collect();
        set_ui(session, json!({ "short_id": short_id }));
    }
    if let Some(backup) = snap.get_mut("backup") {
        set_ui(
            backup,
            json!({ "cron_text": snapshot::cron_text(&s.backup.cron) }),
        );
    }
    if let Some(discord) = snap.get_mut("discord") {
        set_ui(discord, discord_ui(s));
    }
    if let Some(google) = snap.get_mut("google") {
        set_ui(google, google_ui(&s.google));
    }
}

fn discord_ui(s: &Snapshot) -> Value {
    use crate::discord_ctl::DiscordState;
    let (label, tone) = snapshot::discord_status(&s.discord.state);
    let (state, reason) = match &s.discord.state {
        DiscordState::NotConfigured => ("not_configured", None),
        DiscordState::Connecting { .. } => ("connecting", None),
        DiscordState::Connected { .. } => ("connected", None),
        DiscordState::Stopped { reason } => ("stopped", Some(reason.as_str())),
    };
    json!({
        "status": label,
        "tone": tone,
        "bot": snapshot::discord_bot(&s.discord.state),
        "state": state,
        "stopped_reason": reason,
    })
}

fn google_ui(g: &GoogleView) -> Value {
    let (status, tone) = google_status(g);
    let scopes: Vec<Value> = g
        .scope_list()
        .into_iter()
        .map(|(label, granted)| json!({ "label": label, "granted": granted }))
        .collect();
    json!({
        "status": status,
        "tone": tone,
        "scopes": scopes,
        "has_gmail_send": g.has_scope(crate::google_auth::SCOPE_GMAIL_SEND),
        "has_calendar_write": g.has_scope(crate::google_auth::SCOPE_CALENDAR_WRITE),
    })
}

/// Google 연결 상태: (글, 톤). 홈의 타일과 연결 화면이 같은 말을 쓴다(개편 전 연결 화면의 `google_status`를 옮겼다).
pub(super) fn google_status(g: &GoogleView) -> (&'static str, Tone) {
    let source_error = g
        .sources
        .iter()
        .any(|src| src.state.as_ref().is_some_and(|st| st.last_error.is_some()));
    if g.connected && source_error {
        ("확인 오류", Tone::Bad)
    } else if g.connected && !g.has_scope(crate::google_auth::SCOPE_GMAIL_SEND) {
        ("읽기만", Tone::Warn)
    } else if g.connected {
        ("연결됨", Tone::Ok)
    } else if g.has_client {
        ("동의 전", Tone::Warn)
    } else {
        ("연결 안 됨", Tone::Muted)
    }
}

/// 활동 종류의 아이콘 이름(개편 전 화면 부품의 `activity_icon`을 옮겼다). 모르는 종류는 `activity`.
fn activity_icon(kind: &str) -> &'static str {
    match kind {
        "mail_search" => "search",
        "mail_read" | "mail_aliases" => "mail",
        "calendar_read" => "calendar",
        "mail_sent" | "approval_requested" => "send",
        "send_failed" | "approval_failed" => "x-circle",
        "approval_denied" | "approval_expired" => "shield",
        "memory_write" | "memory_delete" | "memory_tell" | "memory_restore" => "memory",
        "character_edit" => "chat",
        "followup_create" | "followup_cancel" | "followup_done" | "promise_check" => "clock",
        "write_held" | "write_applied" | "write_failed" => "shield",
        "ask_card" | "ask_approved" | "ask_failed" | "ask_stale" | "ask_refusal_cleared" => {
            "shield"
        }
        "web_search" => "search",
        "browser_open" | "browser_act" => "link",
        "browser_approval" | "browser_refused" | "browser_failed" => "shield",
        "android_look" | "android_act" | "android_open_mode" => "link",
        "android_approval" | "android_refused" | "android_failed" => "shield",
        "action_requested" | "action_approved" | "action_denied" => "shield",
        "shell_net" => "link",
        "login_requested" | "login_ok" | "login_failed" | "login_input" => "shield",
        "login_recipe" => "shield",
        "login_approval" | "login_via" => "shield",
        "agent_create" | "agent_edit" | "agent_enable" | "agent_disable" | "agent_delete"
        | "agent_check" | "agent_greet" => "users",
        "file_create" | "file_sent" | "file_download" => "upload",
        "expression_add" | "expression_remove" | "expression_edit" => "smile",
        "image_generate" | "image_admin" => "spark",
        _ => "activity",
    }
}

/// 활동 요약이 종류 이름으로 시작하면 그 부분을 뺀다(제목과 겹치지 않게. 개편 전 화면 부품의 `activity_detail`을 옮겼다).
fn activity_detail<'a>(kind: &str, summary: &'a str) -> &'a str {
    let label = snapshot::activity_label(kind);
    match summary.strip_prefix(label) {
        Some(rest) if !rest.trim().is_empty() => rest.trim_start_matches([':', ' ']),
        _ => summary,
    }
}

/// 할 일: 목표, 챙기는 마감, 작업, 후속 조치.
fn decorate_work(snap: &mut Value, s: &Snapshot) {
    each(snap, "/goals", &s.goals, |v| {
        json!({
            "open": v.goal.status.open(),
            "status_label": v.goal.status.label(),
            // 맡은 구역(결정 0078 A4): 종류 이름표, 구역이면 끝 조건·완료가 없다.
            "kind_label": v.goal.kind.label(),
            "zone": v.goal.kind == lucia_store::GoalKind::Zone,
        })
    });
    each(
        snap,
        "/nudges",
        &s.nudges,
        |n| json!({ "stage_label": nudge_stage_label(n.stage) }),
    );
    for (path, list) in [
        ("/tasks_open", &s.tasks_open),
        ("/tasks_closed", &s.tasks_closed),
    ] {
        each(snap, path, list, |t| {
            let tone = if t.status == lucia_core::TaskStatus::Done {
                Tone::Ok
            } else {
                Tone::Warn
            };
            // 다른 에이전트가 맡은 작업(결정 0077 단계 3): 맡은 이의 이름과 대화방 길.
            let room = s.task_rooms.iter().find(|r| r.task == t.id);
            json!({
                "status_label": t.status.label(),
                "tone": tone,
                "agent_name": room.map(|r| r.agent_name.clone()),
                "room_href": room.map(|r| format!("/rooms/{}", r.room)),
            })
        });
    }
    for (path, list) in [
        ("/followups_open", &s.followups_open),
        ("/followups_closed", &s.followups_closed),
    ] {
        each(snap, path, list, |f| {
            let tone = match f.status {
                FollowupStatus::Failed => Tone::Bad,
                FollowupStatus::Done => Tone::Ok,
                _ => Tone::Muted,
            };
            json!({
                "status_label": f.status.label(),
                "tone": tone,
                "uses_browser": crate::autonomy::followup_uses_browser(&f.origin),
                "origin_label": followup_origin_label(&f.origin),
            })
        });
    }
}

/// 챙기는 마감이 어디까지 알렸나(개편 전 할 일 화면에서 옮겼다).
fn nudge_stage_label(stage: i64) -> &'static str {
    match stage {
        0 => "아직 알리지 않음",
        1 => "소식 보냄",
        2 => "알림 보냄",
        _ => "확인 카드 보냄",
    }
}

/// 후속 조치를 누가 어떻게 등록했나(결정 0011·0013: 채팅에서 시작한 것과 사용자가 허용한 것만 브라우저를 쓴다).
fn followup_origin_label(origin: &str) -> &'static str {
    if origin == crate::autonomy::ORIGIN_USER {
        "브라우저 허용함"
    } else if crate::autonomy::followup_uses_browser(origin) {
        "대화에서 등록(브라우저 사용)"
    } else {
        "브리핑에서 등록(위임 사이트 읽기만)"
    }
}

/// 자동화: 반복 루틴과 페이지 감시.
fn decorate_automation(snap: &mut Value, s: &Snapshot) {
    use lucia_store::RoutineStatus as R;
    each(snap, "/routines", &s.routines, |v| {
        let r = &v.routine;
        let tone = match r.status {
            R::Active => Tone::Ok,
            R::Review => Tone::Warn,
            _ => Tone::Muted,
        };
        let resume_label = match r.status {
            R::Paused => Some("다시 켜기"),
            R::Review => Some("켜기(승인)"),
            _ => None,
        };
        json!({
            "status_label": r.status.label(),
            "tone": tone,
            "trigger_label": crate::routines::trigger_label(&r.trigger),
            "can_run": r.status == R::Active,
            "can_pause": r.status == R::Active,
            "resume_label": resume_label,
        })
    });
    each_first(snap, "/watches", &s.watches, |w| {
        let tone = match w.status {
            WatchStatus::Active => Tone::Ok,
            WatchStatus::Pending => Tone::Info,
            _ => Tone::Warn,
        };
        json!({
            "status_label": w.status_label(),
            "tone": tone,
            "is_items": w.is_items(),
            "uses_browser": w.fetcher == lucia_store::watch_fetcher::BROWSER,
            "notify_label": notify_label(&w.notify),
            "via_label": crate::watch::Via::parse(&w.fetcher).label(),
            "interval_min": crate::watch::interval_min(w.is_items()),
            "can_pause": w.status == WatchStatus::Active,
            "can_resume": w.status == WatchStatus::Paused,
            "editable": w.status != WatchStatus::Pending,
        })
    });
}

/// 새 글 알림 방식의 이름(개편 전 자동화 화면에서 옮겼다).
fn notify_label(notify: &str) -> &'static str {
    use lucia_store::watch_notify as n;
    match notify {
        n::NOW => "바로 알림",
        n::CLASSIFY => "작은 모델이 골라 알림",
        _ => "묶음 소식만",
    }
}

/// Code mode(결정 0070): 켜짐 판단과 단추, 대화 세션 줄, 최근 프로그램.
fn decorate_code_mode(snap: &mut Value, s: &Snapshot) {
    if let Some(cm) = snap.get_mut("code_mode") {
        set_ui(cm, code_mode_ui(&s.code_mode, s.session.is_some()));
    }
    each(
        snap,
        "/code_mode/programs",
        &s.code_mode.programs,
        program_ui,
    );
}

/// Code mode의 상태 한 줄과 단추. `has_session`은 지금 상주 세션이 있는가.
fn code_mode_ui(cm: &snapshot::CodeModeView, has_session: bool) -> Value {
    let a = &cm.activation;
    // 설정 파일이 껐으면 그것이 먼저다(관리 화면이 켤 수 없다). 그다음 켜짐, 켜 달라고 했는데 못 쓰는 상태, 꺼짐.
    let (state, label, tone) = if a.blocked {
        // 어디선가 켜 달라고 했는데 설정 파일이 막은 것은 살펴볼 일이고, 아무도 켜지 않은 것은 그냥 꺼짐이다.
        let tone = if a.requested { Tone::Warn } else { Tone::Muted };
        ("blocked", "설정 파일이 꺼 둠", tone)
    } else if a.on {
        ("on", "켜짐", Tone::Ok)
    } else if a.requested {
        ("unavailable", "사용 불가", Tone::Warn)
    } else {
        ("off", "꺼짐", Tone::Muted)
    };
    // 켜 달라고 했는데 쓸 수 없거나 꺼진 까닭. 설정 파일이 막은 경우는 `blocked_text`가 말한다.
    let reason = if a.blocked { None } else { a.reason.clone() };
    // 실행기 점검 실패가 까닭에 이미 들어 있으면 따로 말하지 않는다(켜지 않았어도 미리 알려 준다).
    let runtime_text = cm
        .runtime_error
        .as_ref()
        .filter(|e| !reason.as_deref().is_some_and(|r| r.contains(e.as_str())))
        .map(|e| format!("프로그램 실행기 점검이 실패했습니다: {e}"));
    let session_text = if !has_session {
        "지금 대화 세션: 없음(다음 말에서 새로 시작합니다)"
    } else if cm.session_is_code && a.on {
        "지금 대화 세션: Code mode 세션"
    } else if cm.session_is_code {
        "지금 대화 세션: Code mode 세션(Code mode가 꺼져 있어 다음 말에서 닫고 새 세션으로 시작합니다)"
    } else if a.on {
        "지금 대화 세션: 일반 세션(다음 새 대화 세션부터 Code mode로 시작합니다)"
    } else {
        "지금 대화 세션: 일반 세션"
    };
    let background_text = if cm.background == 0 {
        "뒤에서 도는 프로그램: 없음".to_owned()
    } else {
        format!("뒤에서 도는 프로그램: {}개", cm.background)
    };
    let flag = |v: Option<bool>, none: &str| match v {
        Some(true) => "켬".to_owned(),
        Some(false) => "끔".to_owned(),
        None => none.to_owned(),
    };
    json!({
        "state": state,
        "status_label": label,
        "tone": tone,
        "reason": reason,
        "runtime_text": runtime_text,
        "blocked_text": a.blocked.then_some(
            "설정 파일([code_mode] enabled = false)이 꺼 두어 관리 화면에서 켤 수 없습니다. 켜려면 설정 파일을 고치고 데몬을 다시 시작해야 합니다."
        ),
        // 켜기: 막히지 않았고 아직 켜지지 않았을 때. 관리 화면이 이미 켰는데 확인이 없는 경우도 다시 받는다.
        // 끄기: 어디선가 켜 달라고 했고 관리 화면이 끈 것이 아닐 때(끈 것이 이미 이긴다).
        "can_enable": !a.blocked && !a.on && (cm.choice != Some(true) || !a.confirmed),
        "can_disable": a.requested && cm.choice != Some(false),
        "needs_confirm": !a.confirmed,
        "choice_text": format!("관리 화면의 선택: {}", flag(cm.choice, "고른 적 없음")),
        "config_text": format!("설정 파일: {}", flag(cm.config, "정하지 않음")),
        "session_text": session_text,
        "background_text": background_text,
    })
}

/// 프로그램 하나에서 화면에 싣는 호출 수의 상한.
const CALLS_SHOWN: usize = 100;

/// Code mode 프로그램 하나: 상태 이름·결, 걸린 시간, 호출 집계, 호출 목록, 격리 상태(시각은 화면이 `Time`으로 적는다).
fn program_ui(p: &lucia_store::ReplProgram) -> Value {
    let (status_label, tone) = program_status(&p.status);
    let running = p.status == "running";
    let mut calls = parse_calls(&p.calls);
    calls.sort_by_key(|c| c.seq);
    let tally_text = if running {
        "끝난 뒤에 호출 기록이 보입니다".to_owned()
    } else {
        tally(&calls)
    };
    // 최종 값이 상한에서 잘렸는가(`value_chars`는 자르기 전의 글자 수다. 몇 자인지는 화면이 `num`으로 적는다).
    let value_cut = match (p.value_chars, p.value.as_deref()) {
        (Some(total), Some(shown)) => total > shown.chars().count() as i64,
        _ => false,
    };
    let hardening = hardening_ui(p.hardening.as_deref());
    json!({
        "status_label": status_label,
        "tone": tone,
        "running": running,
        "duration_text": program_duration(p),
        "tally_text": tally_text,
        // 호출이 아주 많은 프로그램(한도 500번)도 화면이 무거워지지 않게 앞쪽만 싣는다. 집계는 전부 센 것이다.
        "calls": calls.iter().take(CALLS_SHOWN).map(call_ui).collect::<Vec<_>>(),
        "calls_omitted": calls.len().saturating_sub(CALLS_SHOWN),
        "value_cut": value_cut,
        "hardening": hardening,
    })
}

/// 프로그램 상태의 이름(Discord 알림의 말과 같다)과 결.
fn program_status(status: &str) -> (&'static str, Tone) {
    match status {
        "running" => ("실행 중", Tone::Info),
        "done" => ("끝", Tone::Ok),
        "error" => ("예외로 끝남", Tone::Bad),
        "timeout" => ("시간 초과로 멈춤", Tone::Warn),
        "aborted" => ("멈춤", Tone::Muted),
        _ => ("알 수 없음", Tone::Muted),
    }
}

/// 걸린 시간. 아직 도는 것은 "실행 중", 데몬이 다시 떠 닫은 것은 시작과 닫은 시각의 차이로 센다.
fn program_duration(p: &lucia_store::ReplProgram) -> String {
    let ms = p
        .duration_ms
        .or_else(|| p.finished_at.map(|f| (f - p.started_at).num_milliseconds()));
    match ms {
        Some(ms) if ms < 1000 => format!("{}밀리초", ms.max(0)),
        Some(ms) if ms < 60_000 => format!("{:.1}초", ms as f64 / 1000.0),
        Some(ms) => format!("{}분 {}초", ms / 60_000, ms % 60_000 / 1000),
        None if p.status == "running" => "실행 중".to_owned(),
        None => "알 수 없음".to_owned(),
    }
}

/// 저장된 호출 기록(JSON 배열 글). 비었거나 읽을 수 없으면 빈 목록이다.
fn parse_calls(text: &str) -> Vec<crate::repl::CallRecord> {
    serde_json::from_str(text).unwrap_or_default()
}

/// 도구 이름의 사용자용 이름. 데몬이 부르는 도구 이름(`mail_search`)은 그대로 둔다.
fn call_tool_label(tool: &str) -> &str {
    match tool {
        "Bash" => "셸 명령",
        "Read" => "파일 읽기",
        "Write" => "파일 쓰기",
        "Edit" => "편집",
        "sleep" => "기다리기",
        other => other,
    }
}

/// 호출 집계 한 줄: "mail_search 2번, 셸 명령 3번(거부 1)". `repl::tally`(Discord 알림의 같은 말)를 옮겼다.
fn tally(calls: &[crate::repl::CallRecord]) -> String {
    use crate::repl::Decision;
    if calls.is_empty() {
        return "내부 호출 없음".into();
    }
    let mut order: Vec<&str> = Vec::new();
    // 이름 → (부른 수, 허용되지 않은 수)
    let mut counts: std::collections::HashMap<&str, (usize, usize)> = Default::default();
    for c in calls {
        let label = call_tool_label(&c.tool);
        let e = counts.entry(label).or_insert_with(|| {
            order.push(label);
            (0, 0)
        });
        e.0 += 1;
        if c.decision != Decision::Allowed {
            e.1 += 1;
        }
    }
    order
        .iter()
        .map(|l| match counts[l] {
            (n, 0) => format!("{l} {n}번"),
            (n, denied) => format!("{l} {n}번(거부 {denied})"),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// 호출 하나: 이름, 권한 판단의 이름·결, 결과 글.
fn call_ui(c: &crate::repl::CallRecord) -> Value {
    use crate::repl::Decision;
    let (decision, label, tone, why) = match &c.decision {
        Decision::Allowed => (
            "allowed",
            "허용",
            if c.ok { Tone::Ok } else { Tone::Warn },
            None,
        ),
        Decision::Denied(w) => ("denied", "거부", Tone::Bad, Some(w.as_str())),
        Decision::HookFailed(w) => ("hook_failed", "훅 실패", Tone::Bad, Some(w.as_str())),
        Decision::HookIncomplete(w) => {
            ("hook_incomplete", "훅 미완료", Tone::Warn, Some(w.as_str()))
        }
    };
    // 허용한 호출의 `result`는 성공이면 결과 글자 수("123자"), 실패면 까닭이다. 허용하지 않은 호출은 판단의 까닭을 보인다.
    let result_text = match why {
        Some(w) if !w.trim().is_empty() => w.to_owned(),
        Some(_) => c.result.clone(),
        None if c.ok => c.result.clone(),
        None => format!("실패: {}", c.result),
    };
    json!({
        "seq": c.seq,
        "tool": c.tool,
        "tool_label": call_tool_label(&c.tool),
        "arg": c.arg,
        "decision": decision,
        "decision_label": label,
        "tone": tone,
        "ok": c.ok,
        "result_text": result_text,
        "ms": c.ms,
    })
}

/// 실행기가 스스로를 묶은 결과의 `{ label, tone }`. 기록이 없으면 `null`.
fn hardening_ui(raw: Option<&str>) -> Value {
    let Some(h) = raw.and_then(|r| serde_json::from_str::<Value>(r).ok()) else {
        return Value::Null;
    };
    let landlock = h["landlock"].as_str().unwrap_or("");
    let (kernel, kernel_ok) = match landlock {
        "full" => ("파일·네트워크 접근을 커널에서 모두 막음".to_owned(), true),
        "thread" => ("파일·네트워크 접근을 스레드에서 막음".to_owned(), true),
        "partial" => ("커널 샌드박스가 일부만 걸림".to_owned(), false),
        "none" => ("커널 샌드박스가 걸리지 않음".to_owned(), false),
        "" => ("커널 샌드박스 상태를 알 수 없음".to_owned(), false),
        other => (format!("커널 샌드박스 오류({other})"), false),
    };
    let privs = h["no_new_privs"].as_bool() == Some(true);
    let rlimits = h["rlimits"].as_bool() == Some(true);
    let label = format!(
        "격리: {kernel} · 권한 상승 {} · 자원 한도 {}",
        if privs { "막음" } else { "막지 못함" },
        if rlimits {
            "걸림"
        } else {
            "걸리지 않음"
        },
    );
    let tone = if kernel_ok && privs && rlimits {
        Tone::Ok
    } else {
        Tone::Warn
    };
    json!({ "label": label, "tone": tone })
}

/// Lucia 자신: 기억 항목(스킬과 캐릭터는 `extra`).
fn decorate_lucia(snap: &mut Value, s: &Snapshot) {
    each(snap, "/memories", &s.memories, memory_entry_ui);
    each(
        snap,
        "/archived_memories",
        &s.archived_memories,
        memory_entry_ui,
    );
}

/// 기억 항목의 갈래(`section_key`는 `consts.memory.sections[].key`와 같다).
pub(super) fn memory_entry_ui(e: &lucia_store::MemoryEntry) -> Value {
    json!({
        "section_key": e.section.as_str(),
        "section_label": e.section.label(),
        "archived": e.archived_at.is_some(),
    })
}

/// 기억 개정 하나: 쓴 이, 바꾼 실행의 출처, 지운 개정인가.
pub(super) fn memory_revision_ui(r: &lucia_store::MemoryRevision) -> Value {
    let author = match r.author {
        MemoryAuthor::Agent => "Lucia",
        MemoryAuthor::User => "사용자",
        MemoryAuthor::Daemon => "데몬",
    };
    json!({
        "author_label": author,
        "origin": run_origin(r.run_id.as_deref()),
        "deleted": r.action == MemoryAction::Delete,
    })
}

/// 바꾼 실행의 출처(결정 0028): 실행 ID 앞부분으로. 사람이 없을 때 바뀐 것을 가려 보게 한다(개편 전 기억 화면에서 옮겼다).
fn run_origin(run_id: Option<&str>) -> &'static str {
    let Some(run) = run_id else {
        return "관리 페이지·데몬";
    };
    match run.split('-').next().unwrap_or("") {
        "chat" => "대화 중",
        "remember" => "관리 페이지 \u{201c}기억해 줘\u{201d}",
        "briefing" => "아침 브리핑(사람 없음)",
        "followup" => "후속 조치(사람 없음)",
        "routine" => "반복 루틴(사람 없음)",
        "task" => "맡긴 작업(사람 없음)",
        "wrapup" => "하루 정리(사람 없음)",
        "dream" => "꿈(사람 없음)",
        "consolidate" => "꿈의 기억 통합(사람 없음)",
        "evaluate" => "꿈의 자기 평가(사람 없음)",
        "retro" => "회고(사람 없음)",
        _ => "기타 실행",
    }
}

/// 스킬 하나: 상태 이름·결, 쓸 수 있나, 흔적 한 줄, 출처, 상태에 맞는 단추.
pub(super) fn skill_ui(s: &lucia_store::Skill) -> Value {
    use lucia_store::SkillStatus as S;
    let tone = match s.status {
        S::Active => Tone::Ok,
        S::Trial | S::Pending => Tone::Warn,
        _ => Tone::Muted,
    };
    let source = if s.source == "chat" {
        "사용자 요청"
    } else {
        "회고"
    };
    json!({
        "status_label": s.status.label(),
        "tone": tone,
        "usable": s.status.usable(),
        "footprint": crate::skill_care::footprint_line(s),
        "source_label": source,
        "can_approve": s.status == S::Pending,
        "can_restore": matches!(s.status, S::Stale | S::Archived),
    })
}

/// 스킬 개정 하나: 쓴 이.
pub(super) fn skill_revision_ui(r: &lucia_store::SkillRevision) -> Value {
    let author = if r.author == "user" {
        "사용자"
    } else {
        "Lucia"
    };
    json!({ "author_label": author })
}

/// 연결: 접속 API 클라이언트와 이미지 생성 요청.
fn decorate_connections(snap: &mut Value, s: &Snapshot) {
    let notify = s.app.notify_client.as_deref();
    each_first(snap, "/clients", &s.clients, |c| client_ui(c, s, notify));
    each(snap, "/images/recent", &s.images.recent, |g| {
        let (tone, label) = match g.status.as_str() {
            "done" => (Tone::Ok, "만듦"),
            "running" => (Tone::Info, "만드는 중"),
            _ => (Tone::Bad, "실패"),
        };
        json!({ "label": label, "tone": tone })
    });
}

/// 접속 API 클라이언트 하나의 `ui`(결정 0021·0072·0073). 모든 클라이언트가 같은 칸을 가진다: 그 역할에 없는 값은
/// `null`, `[]`, `false`다(화면 타입이 칸마다 `null`을 다루게 한다).
fn client_ui(c: &lucia_store::Client, s: &Snapshot, notify: Option<&str>) -> Value {
    use crate::gateway::scopes;
    let role = Role::parse(&c.role);
    let has = |name: &str| c.scopes.iter().any(|x| x == name);
    let scope_labels: Vec<String> = c.scopes.iter().map(|sc| scope_label(sc)).collect();
    let is_app = role == Some(Role::App);
    let is_bridge = role == Some(Role::Bridge);
    let is_device = role == Some(Role::Device);
    let android = s.androids.iter().find(|a| is_device && a.client_id == c.id);
    let has_android_control = has(scopes::ANDROID_CONTROL);
    // 안드로이드 기기: 조작 범위가 있거나, 안드로이드로 알린 적이 있다(범위를 뺀 뒤에도 정보와 켜는 상자는 남는다).
    let is_android = is_device && (has_android_control || android.is_some());
    let role_label = match role {
        Some(Role::Device) if is_android => "안드로이드 기기",
        Some(r) => r.label(),
        None => "?",
    };
    let bridge = s.bridges.iter().find(|b| is_bridge && b.client_id == c.id);
    let owner = c.owner_sender.as_deref().filter(|_| is_bridge);
    let hello = bridge.and_then(|b| b.hello.as_ref());
    json!({
        "role_label": role_label,
        "is_app": is_app,
        "is_bridge": is_bridge,
        "is_device": is_device,
        "is_android": is_android,
        // 알림 받는 곳 배지(결정 0066·0067): 알림을 앱으로 받으면 취소하지 않은 앱 모두.
        "is_notify_target": is_app && c.revoked_at.is_none() && notify.is_some(),
        "has_security_mode": has(scopes::SECURITY_MODE),
        "has_app_tools": has(scopes::APP_TOOLS),
        "has_browser_handover": has(scopes::BROWSER_HANDOVER),
        "has_owner_files": has(scopes::OWNER_FILES),
        "has_group_calls": has(scopes::GROUP_CALLS),
        "has_android_control": has_android_control,
        "scope_labels": scope_labels,
        // 푸시 등록 토큰 자체는 내보내지 않는다. 있는지만 알린다("시험 푸시" 단추).
        "has_push_token": c.push_token.is_some(),
        // 메신저 브리지(결정 0072).
        "platform": c.platform.as_deref().filter(|_| is_bridge),
        "owner_id": owner,
        "owner_missing_text": (is_bridge && owner.is_none()).then_some(OWNER_MISSING_TEXT),
        "hello_text": is_bridge.then(|| hello.map_or_else(|| NEVER_CONNECTED_TEXT.to_owned(), bridge_hello_text)),
        "identity_warning": hello.filter(|h| !h.stable_identity).map(|_| IDENTITY_WARNING),
        "ignored": bridge.map_or_else(Vec::new, |b| {
            b.ignored.iter().map(|g| ignored_ui(g, owner)).collect()
        }),
        // 안드로이드 기기(결정 0073).
        "android_text": is_android.then(|| android.map_or_else(|| NEVER_CONNECTED_TEXT.to_owned(), |a| android_text(&a.hello))),
        "android_abilities_text": android.and_then(|a| android_abilities_text(&a.hello)),
        "android_seen_at": android.and_then(|a| a.seen_at).map(|t| t.to_rfc3339()),
        "android_control_text": is_android.then_some(if has_android_control {
            "Lucia가 이 기기의 화면을 읽고 누를 수 있습니다. 결제·보내기처럼 바깥에 남는 동작은 승인 카드를 거칩니다."
        } else {
            "조작은 꺼져 있습니다. 이 기기는 이벤트만 보냅니다."
        }),
    })
}

const OWNER_MISSING_TEXT: &str = "주인 ID가 비어 있어 아무 말도 받지 않습니다";
const NEVER_CONNECTED_TEXT: &str = "아직 연결한 적이 없어 알려 준 정보가 없습니다.";
/// 보낸 사람을 이름으로만 아는 브리지(결정 0072)의 경고.
const IDENTITY_WARNING: &str = "이 메신저는 보낸 사람을 이름으로만 알려 줍니다. 남이 같은 이름을 쓰면 소유자로 보일 수 있어, Lucia 계정은 소유자만 친구로 두세요.";

/// 브리지가 알린 능력 한 줄.
fn bridge_hello_text(h: &crate::gateway::BridgeHello) -> String {
    let mut parts = Vec::new();
    if let Some(agent) = &h.agent {
        parts.push(format!("브리지 {agent}"));
    }
    parts.push(format!("한 번에 {}자까지", h.max_message_chars));
    parts.push(
        (if h.markdown {
            "마크다운"
        } else {
            "일반 글"
        })
        .to_owned(),
    );
    parts.push(
        (if h.stable_identity {
            "보낸 사람 ID: 메신저가 준 값"
        } else {
            "보낸 사람 ID: 보이는 이름뿐"
        })
        .to_owned(),
    );
    let features: Vec<&str> = [
        (h.files, "파일"),
        (h.typing, "입력 중 표시"),
        (h.notes, "진행 안내"),
    ]
    .into_iter()
    .filter(|(on, _)| *on)
    .map(|(_, name)| name)
    .collect();
    if !features.is_empty() {
        parts.push(format!("지원: {}", features.join(", ")));
    }
    if h.link_previews {
        parts.push("링크는 눌리지 않는 글로 바꿔 보냄".to_owned());
    }
    parts.join(" · ")
}

/// 받지 않은 보낸 사람 한 줄. `owner`가 지금의 주인 ID다(이미 주인이면 "주인으로 정하기"를 보이지 않는다).
fn ignored_ui(g: &crate::gateway::IgnoredSender, owner: Option<&str>) -> Value {
    let reason = match g.reason {
        "owner_unbound" => "주인 ID 없음",
        "not_owner" => "주인이 아님",
        "group_off" => "단체방 꺼짐",
        "not_called" => "부르지 않음",
        "duplicate" => "이미 받음",
        "empty" => "빈 말",
        other => other,
    };
    json!({
        "sender_id": g.sender_id,
        "sender_label": g.sender_name.as_deref().unwrap_or("(이름 없음)"),
        "room_label": g.room_name.as_deref().unwrap_or(&g.room_id),
        "reason_label": reason,
        "at": g.at.to_rfc3339(),
        "is_owner": owner == Some(g.sender_id.as_str()),
    })
}

/// 안드로이드 기기가 알린 것 한 줄: 모델, 안드로이드 판, 화면, 에이전트.
fn android_text(h: &crate::gateway::AndroidHello) -> String {
    let mut parts = vec![h.model.clone().unwrap_or_else(|| "모델 모름".to_owned())];
    if let Some(sdk) = h.sdk {
        parts.push(format!("안드로이드 SDK {sdk}"));
    }
    if let Some(screen) = &h.screen {
        parts.push(format!("화면 {}×{}", screen.width, screen.height));
    }
    if let Some(agent) = &h.agent {
        parts.push(format!("에이전트 {agent}"));
    }
    parts.join(" · ")
}

/// 기기가 할 수 있다고 알린 명령. 하나도 없으면 `None`.
fn android_abilities_text(h: &crate::gateway::AndroidHello) -> Option<String> {
    (!h.abilities.is_empty()).then(|| {
        format!(
            "할 수 있는 명령 {}개: {}",
            h.abilities.len(),
            h.abilities.join(", ")
        )
    })
}

/// 접속 API 권한 범위의 이름. 모르는 범위는 이름 그대로.
fn scope_label(name: &str) -> String {
    [Role::App, Role::Bridge, Role::Device]
        .into_iter()
        .flat_map(|r| crate::gateway::scopes::for_role(r).iter())
        .find(|(n, _)| *n == name)
        .map_or(name.to_owned(), |(_, l)| (*l).to_owned())
}

/// 브라우저: 사이트 위임. 브라우저 상태 자체에는 붙일 것이 없다.
fn decorate_browser(snap: &mut Value, s: &Snapshot) {
    each(snap, "/site_grants", &s.site_grants, |g| {
        json!({
            "active": g.active(s.now),
            "scope_text": crate::delegation::scope_text(g.login, g.actions),
            "origin_label": grant_origin_label(&g.origin),
        })
    });
}

/// 사이트 위임이 어디서 생겼나(개편 전 브라우저 화면에서 옮겼다).
fn grant_origin_label(origin: &str) -> &'static str {
    match origin {
        "chat" => "대화에서 위임",
        "egress" => "카드에서 계속 허용",
        "admin" => "관리 페이지에서 위임",
        "once" => "이번만",
        "watch" => "로그인 감시 승인",
        _ => "위임",
    }
}

/// 설정과 보관: 알림 규칙, 신호, 보관한 파일, 이모지·스티커.
fn decorate_settings(snap: &mut Value, s: &Snapshot) {
    each(
        snap,
        "/notice_rules",
        &s.notice_rules,
        |r| json!({ "rule_label": crate::attention::rule::label(&r.rule) }),
    );
    each(
        snap,
        "/signals/recent",
        &s.signals.recent,
        |x| json!({ "verdict_label": verdict_label(x.verdict.as_deref()) }),
    );
    each(snap, "/kept_files", &s.kept_files, |k| {
        json!({
            "size_text": crate::files::human_size(k.file.size),
            "kind_label": crate::files::Kind::parse(&k.file.kind).label(),
            "direction_label": crate::files::direction_label(&k.file.direction),
        })
    });
    if let Some(catalog) = &s.expressions {
        for (path, list) in [
            ("/expressions/emoji", &catalog.emoji),
            ("/expressions/stickers", &catalog.stickers),
        ] {
            each(snap, path, list, |e| {
                let origin = if e.origin == "agent" {
                    "Lucia가 등록"
                } else {
                    "관리 페이지에서 등록"
                };
                json!({
                    "size_text": crate::files::human_size(e.file.size),
                    "origin_label": origin,
                })
            });
        }
    }
}

/// 신호를 어떻게 나눴나(개편 전 활동 화면에서 옮겼다). 아직 안 나눴으면 "분류 대기".
fn verdict_label(verdict: Option<&str>) -> &'static str {
    use lucia_store::signal_verdict as v;
    match verdict {
        Some(v::NOW) => "지금 알림",
        Some(v::DIGEST) => "소식",
        Some(v::DROP) => "버림",
        Some(v::BRIEFING) => "브리핑에서 다룸",
        _ => "분류 대기",
    }
}

/// 스냅숏 전체에서 나오는 값(`snapshot.ui`).
fn whole(s: &Snapshot) -> Value {
    let kept_total: u64 = s.kept_files.iter().map(|k| k.file.size).sum();
    // 문자열의 `.len()`은 UTF-8 바이트 수다(브라우저의 글자 수와 다르다).
    let memory_bytes: usize = s
        .memories
        .iter()
        .map(|e| e.title.len() + e.summary.len() + e.body.len())
        .sum();
    let browser_watches = s
        .watches
        .iter()
        .filter(|(w, _)| {
            w.status == WatchStatus::Active && w.fetcher == lucia_store::watch_fetcher::BROWSER
        })
        .count();
    json!({
        "security_mode": s.security_mode.as_str(),
        "kept_files_total_text": crate::files::human_size(kept_total),
        "memory_bytes": memory_bytes,
        "browser_watches": browser_watches,
    })
}

/// 화면이 쓰는 상수와 이름표(데이터와 상관없다).
pub fn consts() -> Value {
    json!({
        "activity_filters": ActivityFilter::ALL
            .iter()
            .map(|f| json!({ "key": f.key(), "label": f.label() }))
            .collect::<Vec<_>>(),
        "pages": pages_table(),
        "settings_tabs": Page::SETTINGS,
        "security": security_table(),
        "code_mode": code_mode_table(),
        "watch": watch_table(),
        "routines": {
            "daily_wakes_max": crate::routines::DAILY_WAKES_MAX,
            "daily_wakes_range": [
                crate::routines::DAILY_WAKES_RANGE.start(),
                crate::routines::DAILY_WAKES_RANGE.end(),
            ],
        },
        "gateway": gateway_table(),
        "memory": {
            "sections": lucia_store::MemorySection::ALL
                .iter()
                .map(|m| json!({ "key": m.as_str(), "label": m.label() }))
                .collect::<Vec<_>>(),
        },
        "expressions": expressions_table(),
        "signals": {
            "poll_minutes_range": [
                crate::events::POLL_MINUTES_RANGE.start(),
                crate::events::POLL_MINUTES_RANGE.end(),
            ],
            "daily_range": [
                crate::signals::DAILY_RANGE.start(),
                crate::signals::DAILY_RANGE.end(),
            ],
        },
        // 위쪽 한도 3650은 처리기에 적힌 값이다(상수가 아니다).
        "wrapup": {
            "keep_days_range": [crate::engine::wrapup::KEEP_DAYS_MIN, 3650],
        },
        "images": { "default_daily_usd": crate::imagegen::DEFAULT_DAILY_USD },
        "dev": { "default_cost_cap_usd": crate::dev::DEFAULT_COST_CAP_USD },
        "browser": browser_table(),
        "profile": {
            "default_name": crate::profile::DEFAULT_NAME,
            "name_max_chars": crate::profile::NAME_MAX_CHARS,
            "avatar_rules": crate::profile::rules_text(),
        },
    })
}

/// 화면 목록: 경로와 이름들(`Page`의 메서드). `key`는 응답의 `page`와 같다.
fn pages_table() -> Vec<Value> {
    Page::ALL
        .iter()
        .map(|p| {
            json!({
                "key": p,
                "path": p.path(),
                "label": p.label(),
                "nav_label": p.nav_label(),
                "tab_label": p.tab_label(),
            })
        })
        .collect()
}

/// 권한 모드(결정 0040): 모드마다 이름, 아이콘, 한 줄 설명, 달라지는 것, 해제에서도 그대로 두는 것.
/// 권한 모드의 아이콘 이름(화면의 아이콘 목록 `web/admin/src/ui/icons.ts`의 이름). Discord에서 쓰는 이모지(`Mode::icon`)와 따로다:
/// 이모지는 기기마다 모양이 다르고 글꼴이 없으면 빈 네모로 나온다(결정 0062).
fn mode_icon(mode: crate::security::Mode) -> &'static str {
    use crate::security::Mode;
    match mode {
        Mode::Strict => "lock",
        Mode::Standard => "shield",
        Mode::Open => "unlock",
    }
}

fn security_table() -> Value {
    use crate::security::{Mode, OPEN_ITEMS, OPEN_KEEPS, STRICT_ITEMS};
    let modes: Vec<Value> = Mode::ALL
        .iter()
        .map(|m| {
            let (items, keeps): (&[&str], &[&str]) = match m {
                Mode::Strict => (STRICT_ITEMS, &[]),
                Mode::Standard => (&[], &[]),
                Mode::Open => (OPEN_ITEMS, OPEN_KEEPS),
            };
            json!({
                "key": m.as_str(),
                "label": m.label(),
                "icon": mode_icon(*m),
                "summary": m.summary(),
                "items": items,
                "keeps": keeps,
            })
        })
        .collect();
    json!({ "modes": modes })
}

/// Code mode(결정 0070)를 처음 켤 때 확인받는 글. 켜기 전에 알아 둘 것을 한 줄씩 적는다(켜기 전 안내와 확인 창이 같이 쓴다).
fn code_mode_table() -> Value {
    json!({
        "confirm_question": "처음 켤 때는 아래를 읽고 확인해 주세요. 한 번 확인하면 다시 묻지 않습니다.",
        "points": [
            "기본은 꺼짐입니다. 켜야만 새 대화 세션이 Code mode로 시작합니다.",
            "Code mode로 시작한 대화 세션은 Code mode가 켜져 있는 동안만 이어집니다. 끄면 그 세션을 닫고 다음 말부터 새 세션으로 시작합니다.",
            "지금 켜면 지금의 일반 대화 세션을 닫고, 다음 말부터 Code mode 세션으로 시작합니다.",
            "프로그램은 실행하기 전에 검토하지 않습니다. Lucia에는 자동 승인 분류기가 없습니다. 대신 프로그램 안의 모든 호출이 직접 부를 때와 같은 권한 검사, 훅, 승인 카드를 거칩니다.",
            "뒤에서 도는 실행은 권한 모드가 해제일 때만 허용합니다.",
            "프로그램은 파일도 네트워크도 직접 쓸 수 없는, 격리된 QuickJS 프로세스에서 돕니다.",
        ],
    })
}

/// 페이지 감시(결정 0019·0036)의 한도와 선택지.
fn watch_table() -> Value {
    use crate::watch::{self, Via};
    json!({
        "interval_max": watch::INTERVAL_MAX,
        "interval_min": {
            "items": watch::interval_min(true),
            "region": watch::interval_min(false),
        },
        "now_daily_range": [watch::NOW_DAILY_RANGE.start(), watch::NOW_DAILY_RANGE.end()],
        "host_gap_minutes": watch::HOST_GAP_MINUTES,
        "notify": lucia_store::watch_notify::ALL
            .iter()
            .map(|n| json!({ "key": n, "label": notify_label(n) }))
            .collect::<Vec<_>>(),
        "fetchers": lucia_store::watch_fetcher::ALL
            .iter()
            .map(|f| json!({ "key": f, "label": Via::parse(f).label() }))
            .collect::<Vec<_>>(),
        "browser_fetcher": lucia_store::watch_fetcher::BROWSER,
    })
}

/// 접속 API(결정 0021·0043)의 역할과 권한 범위.
fn gateway_table() -> Value {
    let roles: Vec<Value> = [Role::App, Role::Device, Role::Bridge]
        .iter()
        .map(|r| json!({ "key": r.as_str(), "label": r.label() }))
        .collect();
    let scope_table = |role: Role| {
        crate::gateway::scopes::for_role(role)
            .iter()
            .map(|(key, label)| json!({ "key": key, "label": label }))
            .collect::<Vec<_>>()
    };
    json!({
        "roles": roles,
        "app_role": Role::App.as_str(),
        // 앱 말고 발급 폼에서 고르는 종류(결정 0072·0073). `key`가 `/clients/new`의 `role` 값이다.
        "issue_roles": [
            {
                "key": "bridge",
                "label": Role::Bridge.label(),
                "help": "카카오톡 같은 메신저를 Lucia와 잇는 프로그램입니다. 만드는 법은 docs/bridge-api.md에 있습니다.",
            },
            {
                "key": "android",
                "label": "안드로이드 기기",
                "help": "Lucia가 화면을 읽고 누르는 격리된 안드로이드 기기입니다. 조작 범위가 함께 켜집니다. 만드는 법은 docs/android-device-api.md에 있습니다.",
            },
            {
                "key": "device",
                "label": "기기(이벤트만)",
                "help": "센서처럼 이벤트만 보내는 기기입니다. 명령은 받지 않습니다.",
            },
        ],
        "scopes": scope_table(Role::App),
        "bridge_scopes": scope_table(Role::Bridge),
        "device_scopes": scope_table(Role::Device),
        "scope_group_calls": crate::gateway::scopes::GROUP_CALLS,
        "scope_android_control": crate::gateway::scopes::ANDROID_CONTROL,
        "scope_security_mode": crate::gateway::scopes::SECURITY_MODE,
        "scope_app_tools": crate::gateway::scopes::APP_TOOLS,
        "scope_browser_handover": crate::gateway::scopes::BROWSER_HANDOVER,
        "scope_owner_files": crate::gateway::scopes::OWNER_FILES,
        // 알림 받을 곳 고르기의 "앱 모두" 값(결정 0066).
        "all_apps": crate::gateway::ALL_APPS,
    })
}

/// 이모지·스티커(결정 0045)의 종류와 한도.
fn expressions_table() -> Value {
    use crate::expressions::{
        EMOJI_MAX_BYTES, KEEP_DAYS, Kind, MAX_CATEGORIES, MAX_EMOJI, MAX_STICKERS,
        STICKER_MAX_BYTES,
    };
    json!({
        "kinds": [
            { "key": Kind::Emoji.as_str(), "label": Kind::Emoji.label(), "max_count": MAX_EMOJI, "max_bytes": EMOJI_MAX_BYTES },
            { "key": Kind::Sticker.as_str(), "label": Kind::Sticker.label(), "max_count": MAX_STICKERS, "max_bytes": STICKER_MAX_BYTES },
        ],
        "max_categories": MAX_CATEGORIES,
        "keep_days": KEEP_DAYS,
    })
}

/// 브라우저: 화면 넘겨받기의 길이와 키 단추(결정 0017).
fn browser_table() -> Value {
    // 키 이름은 브라우저 드라이버가 받는 값, 글은 단추에 적는 말이다(개편 전 브라우저 화면에서 옮겼다).
    // 결정 0080 C4: 목록은 넘겨받기 한도와 같은 곳(`browser::handover::KEYS`)에서 온다(←, →, Home, End를 더했다).
    let keys: Vec<Value> = crate::browser::handover::KEYS
        .iter()
        .map(|(key, label)| json!({ "key": key, "label": label }))
        .collect();
    json!({
        "handover_max_secs": crate::browser::tools::HANDOVER_MAX.as_secs(),
        "handover_keys": keys,
    })
}

#[cfg(test)]
mod code_mode_tests {
    use super::*;
    use crate::repl::policy::Activation;
    use chrono::{Duration, Utc};

    fn program(calls: &str) -> lucia_store::ReplProgram {
        let now = Utc::now();
        lucia_store::ReplProgram {
            id: "prog-1".into(),
            run_id: "chat-1".into(),
            started_at: now,
            finished_at: Some(now + Duration::seconds(2)),
            status: "done".into(),
            background: false,
            code: "1".into(),
            calls: calls.into(),
            value: Some("abc".into()),
            value_chars: Some(3),
            error: None,
            duration_ms: Some(2_000),
            hardening: None,
        }
    }

    #[test]
    fn calls_are_read_with_their_decision_and_tallied_like_the_discord_note() {
        let calls = r#"[
            {"seq":2,"tool":"Bash","arg":"ls","decision":"denied","why":"범위 밖","ok":false,"result":"범위 밖","ms":3},
            {"seq":1,"tool":"mail_search","arg":"q","decision":"allowed","ok":true,"result":"10자","ms":5},
            {"seq":3,"tool":"Bash","arg":"pwd","decision":"hook_incomplete","why":"","ok":false,"result":"훅이 끝나지 않았다","ms":9},
            {"seq":4,"tool":"Read","arg":"/a","decision":"allowed","ok":false,"result":"없는 파일","ms":1}
        ]"#;
        let ui = program_ui(&program(calls));
        let list = ui["calls"].as_array().unwrap();
        // 부른 순서로 놓는다.
        assert_eq!(
            list.iter()
                .map(|c| c["seq"].as_u64().unwrap())
                .collect::<Vec<_>>(),
            [1, 2, 3, 4]
        );
        assert_eq!(list[0]["decision_label"], "허용");
        assert_eq!(list[1]["decision_label"], "거부");
        assert_eq!(list[1]["result_text"], "범위 밖");
        assert_eq!(list[2]["decision_label"], "훅 미완료");
        assert_eq!(
            list[2]["result_text"], "훅이 끝나지 않았다",
            "까닭이 비면 결과 글을 쓴다"
        );
        assert_eq!(list[3]["result_text"], "실패: 없는 파일");
        assert_eq!(list[1]["tone"], "bad");
        assert_eq!(
            ui["tally_text"],
            "mail_search 1번, 셸 명령 2번(거부 2), 파일 읽기 1번"
        );
        assert_eq!(ui["calls_omitted"], 0);
    }

    #[test]
    fn unreadable_or_empty_calls_are_an_empty_list_and_many_calls_are_cut() {
        for raw in ["", "[]", "not json", "{}"] {
            let ui = program_ui(&program(raw));
            assert_eq!(ui["calls"].as_array().unwrap().len(), 0, "{raw:?}");
            assert_eq!(ui["tally_text"], "내부 호출 없음");
        }
        let many: Vec<_> = (1..=CALLS_SHOWN as u64 + 20)
            .map(|seq| {
                serde_json::json!({"seq":seq,"tool":"mail_read","arg":"","decision":"allowed","ok":true,"result":"1자","ms":1})
            })
            .collect();
        let ui = program_ui(&program(&serde_json::Value::Array(many).to_string()));
        assert_eq!(ui["calls"].as_array().unwrap().len(), CALLS_SHOWN);
        assert_eq!(ui["calls_omitted"], 20);
        // 집계는 자르기 전의 전부를 센다.
        assert_eq!(
            ui["tally_text"],
            format!("mail_read {}번", CALLS_SHOWN + 20)
        );
    }

    #[test]
    fn status_duration_and_hardening_are_named() {
        let mut p = program("[]");
        assert_eq!(program_duration(&p), "2.0초");
        p.duration_ms = Some(35);
        assert_eq!(program_duration(&p), "35밀리초");
        p.duration_ms = Some(125_000);
        assert_eq!(program_duration(&p), "2분 5초");
        // 데몬이 다시 떠 닫은 프로그램은 걸린 시간 기록이 없어 시작과 닫은 시각의 차이로 센다.
        p.duration_ms = None;
        assert_eq!(program_duration(&p), "2.0초");
        p.finished_at = None;
        p.status = "running".into();
        assert_eq!(program_duration(&p), "실행 중");
        assert_eq!(program_status("timeout"), ("시간 초과로 멈춤", Tone::Warn));
        assert_eq!(program_status("???").1, Tone::Muted);

        assert!(hardening_ui(None).is_null());
        assert!(hardening_ui(Some("not json")).is_null());
        let full = hardening_ui(Some(
            r#"{"landlock":"full","no_new_privs":true,"rlimits":true}"#,
        ));
        assert_eq!(full["tone"], "ok");
        let weak = hardening_ui(Some(
            r#"{"landlock":"error: ENOSYS","no_new_privs":true,"rlimits":false}"#,
        ));
        assert_eq!(weak["tone"], "warn");
        assert!(
            weak["label"]
                .as_str()
                .unwrap()
                .contains("자원 한도 걸리지 않음")
        );
    }

    fn view(a: Activation, choice: Option<bool>) -> snapshot::CodeModeView {
        snapshot::CodeModeView {
            activation: a,
            choice,
            ..Default::default()
        }
    }

    fn act(on: bool, requested: bool, blocked: bool, confirmed: bool) -> Activation {
        Activation {
            on,
            requested,
            reason: None,
            blocked,
            confirmed,
        }
    }

    /// 단추: 켜기와 끄기가 어떤 상태에서 나오는지(설정 파일·환경 변수가 켠 것도 끌 수 있고, 확인이 없으면 켜기가 확인을 받는다).
    #[test]
    fn buttons_follow_who_asked_and_whether_it_was_confirmed() {
        let ui = |a, c| code_mode_ui(&view(a, c), true);
        // (켜짐, 요청, 막힘, 확인) → (켜기, 끄기, 확인 필요, 상태)
        let cases = [
            (
                act(false, false, false, false),
                None,
                true,
                false,
                true,
                "off",
            ),
            (
                act(false, false, false, true),
                Some(false),
                true,
                false,
                false,
                "off",
            ),
            (
                act(true, true, false, true),
                Some(true),
                false,
                true,
                false,
                "on",
            ),
            // 설정 파일이 켰는데 확인이 없다: 관리 화면에서 켜기(확인)를 눌러야 쓴다.
            (
                act(false, true, false, false),
                None,
                true,
                true,
                true,
                "unavailable",
            ),
            // 설정 파일이 켜서 켜져 있다: 관리 화면의 선택은 없어도 끌 수 있다.
            (act(true, true, false, true), None, false, true, false, "on"),
            // 관리 화면이 켰지만 실행기를 못 쓴다.
            (
                act(false, true, false, true),
                Some(true),
                false,
                true,
                false,
                "unavailable",
            ),
            // 설정 파일이 껐다: 켤 수 없다.
            (
                act(false, false, true, false),
                None,
                false,
                false,
                true,
                "blocked",
            ),
            (
                act(false, true, true, true),
                Some(true),
                false,
                true,
                false,
                "blocked",
            ),
        ];
        for (a, choice, can_enable, can_disable, needs_confirm, state) in cases {
            let u = ui(a.clone(), choice);
            let tag = format!("{a:?} {choice:?}");
            assert_eq!(u["can_enable"], can_enable, "켜기 {tag}");
            assert_eq!(u["can_disable"], can_disable, "끄기 {tag}");
            assert_eq!(u["needs_confirm"], needs_confirm, "확인 {tag}");
            assert_eq!(u["state"], state, "상태 {tag}");
        }
    }

    #[test]
    fn the_session_line_says_what_happens_to_the_current_session() {
        let line = |a, session_is_code, has_session| {
            let mut v = view(a, None);
            v.session_is_code = session_is_code;
            code_mode_ui(&v, has_session)["session_text"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        assert_eq!(
            line(act(true, true, false, true), true, true),
            "지금 대화 세션: Code mode 세션"
        );
        assert!(line(act(false, false, false, true), true, true).contains("다음 말에서 닫고"));
        assert!(line(act(true, true, false, true), false, true).contains("일반 세션"));
        assert_eq!(
            line(act(false, false, false, false), false, true),
            "지금 대화 세션: 일반 세션"
        );
        assert!(line(act(false, false, false, false), false, false).contains("없음"));
    }
}
