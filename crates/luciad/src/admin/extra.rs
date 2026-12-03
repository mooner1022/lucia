//! 화면마다 다른 덧붙임(`extra`, 결정 0061). 스냅숏에 없는 것(기억 항목, 스킬, 캐릭터 파일, 넘겨받기 상태)을
//! 처리기가 여기 함수로 만든다. 화면 쪽은 `extra.view`로 그릴 것을 가른다. 시험 데이터도 같은 함수를 쓴다.

use std::time::Duration;

use serde_json::{Value, json};

use super::derive::{memory_entry_ui, memory_revision_ui, skill_revision_ui, skill_ui, with_ui};
use super::snapshot::ActivityFilter;

/// 활동: 고른 거르개.
pub fn activity(filter: ActivityFilter) -> Value {
    json!({ "filter": filter.key() })
}

/// 기억 목록. `query`는 찾는 말(없으면 빈 글).
pub fn memory_list(query: &str) -> Value {
    json!({ "view": "list", "query": query })
}

/// 기억 항목 하나와 변경 기록. 항목에 `ui.section_key`·`ui.section_label`, 개정마다 `ui.author_label`·`ui.origin`·`ui.deleted`.
pub fn memory_entry(
    entry: &lucia_store::MemoryEntry,
    history: &[lucia_store::MemoryRevision],
) -> Value {
    let history: Vec<Value> = history
        .iter()
        .map(|r| with_ui(r, memory_revision_ui(r)))
        .collect();
    json!({
        "view": "entry",
        "entry": with_ui(entry, memory_entry_ui(entry)),
        "history": history,
    })
}

pub fn memory_missing() -> Value {
    json!({ "view": "missing" })
}

/// 스킬 목록. 스킬마다 `ui`(상태 이름·결, 쓸 수 있나, 흔적 한 줄, 출처, 상태에 맞는 단추).
pub fn skills(list: &[lucia_store::Skill]) -> Value {
    let skills: Vec<Value> = list.iter().map(|s| with_ui(s, skill_ui(s))).collect();
    json!({ "view": "list", "skills": skills })
}

/// 스킬 하나와 개정. 스킬에 목록과 같은 `ui`, 개정마다 `ui.author_label`.
pub fn skill_detail(skill: &lucia_store::Skill, revisions: &[lucia_store::SkillRevision]) -> Value {
    let revisions: Vec<Value> = revisions
        .iter()
        .map(|r| with_ui(r, skill_revision_ui(r)))
        .collect();
    json!({
        "view": "detail",
        "skill": with_ui(skill, skill_ui(skill)),
        "revisions": revisions,
    })
}

/// 캐릭터: 파일(또는 읽지 못한 까닭), 변경 기록, 메시지 간격, 주 모델.
/// 저장 폼이 보낼 `fingerprint`(파일이 그새 바뀌었는지 보는 지문), 크기 상한 `max_bytes`, 지금 내용의 바이트 수
/// `content_bytes`(문자열의 `.len()`은 UTF-8 바이트라 브라우저의 글자 수와 다르다), 개정마다 `ui.bytes`를 싣는다.
pub fn character(
    loaded: &Result<(String, String), String>,
    history: &[lucia_store::CharacterRevision],
    pace: crate::segments::Pace,
    models: &crate::models::MainModel,
) -> Value {
    let (path, content, error) = match loaded {
        Ok((path, content)) => (Some(path), Some(content), None),
        Err(e) => (None, None, Some(e)),
    };
    let history: Vec<Value> = history
        .iter()
        .map(|r| with_ui(r, json!({ "bytes": r.content.len() })))
        .collect();
    json!({
        "view": "edit",
        "path": path,
        "content": content,
        "error": error,
        "fingerprint": content.map(|c| crate::character::fingerprint(c)),
        "content_bytes": content.map(|c| c.len()),
        "max_bytes": crate::character::MAX_BYTES,
        "history": history,
        "pace": pace.key(),
        "paces": crate::segments::Pace::ALL
            .iter()
            .map(|p| json!({ "key": p.key(), "label": p.label() }))
            .collect::<Vec<_>>(),
        "model": {
            "picked": models.picked().map(|c| c.key),
            "label": models.label(),
            "config_default": models.config_default(),
            "choices": crate::models::CHOICES,
            "change_note": crate::models::CHANGE_NOTE,
        },
    })
}

pub fn character_revision(revision: &lucia_store::CharacterRevision, is_current: bool) -> Value {
    json!({ "view": "revision", "revision": revision, "is_current": is_current })
}

pub fn character_revision_missing() -> Value {
    json!({ "view": "revision_missing" })
}

/// 브라우저: 저장된 로그인과 위임(스냅숏만 쓴다).
pub fn browser_sites() -> Value {
    json!({ "view": "sites" })
}

/// 화면 넘겨받기에 덧붙인 것(결정 0080 C4): 누르기 방식, 끌기 시작점, 저장된 값 넣기, 연장, 녹화.
#[derive(Debug, Clone, Default)]
pub struct HandoverMore {
    /// 고른 누르기 방식(`crate::browser::handover::MODES`의 키). 모르는 값이면 누르기.
    pub mode: String,
    /// 끌기의 시작점(지금 탭에서 끝점을 기다린다).
    pub drag: Option<(u32, u32)>,
    /// 지금 탭에서 넣을 수 있는 저장된 값.
    pub fill: Option<crate::browser::logins::handover::FillOptions>,
    /// [연장]을 더 누를 수 있는 횟수.
    pub extends_left: u32,
    /// 녹화 중이면 그 상태.
    pub record: Option<crate::browser::logins::handover::RecordState>,
    /// 녹화할 계정 선택지(ID, 이름).
    pub record_choices: Vec<(String, String)>,
}

/// 화면 넘겨받기. `refresh`가 있으면 화면이 그 초마다 다시 묻는다.
pub fn handover(
    available: bool,
    left: Option<Duration>,
    tabs: &[crate::browser::Tab],
    tab: Option<&str>,
    auto: bool,
    refresh: Option<u32>,
    more: &HandoverMore,
) -> Value {
    use crate::browser::handover::{EXTEND_MAX, HOLD_DEFAULT_MS, HOLD_MAX_MS, HOLD_MIN_MS, MODES};
    let active = left.is_some();
    let mode = MODES
        .iter()
        .find(|(k, _)| *k == more.mode)
        .map_or("click", |(k, _)| k);
    let modes: Vec<Value> = MODES
        .iter()
        .map(|(key, label)| json!({ "key": key, "label": label, "selected": *key == mode }))
        .collect();
    let mode_hint = match mode {
        "right_click" => "화면을 누르면 그 자리를 오른쪽 버튼으로 누릅니다.",
        "hold" => "화면을 누르면 그 자리를 1초 동안 누르고 있다가 뗍니다.",
        "drag" => "끌 곳의 시작점을 누른 뒤 끝점을 누르세요. 두 점 사이를 끌어 줍니다.",
        _ => "화면을 누르면 그 자리를 누릅니다.",
    };
    let drag = more.drag.filter(|_| active).map(|(x, y)| {
        json!({
            "x": x,
            "y": y,
            "hint": format!("끝점을 누르세요(시작점 {x}, {y}). 60초 안에 누르지 않으면 시작점을 잊습니다."),
        })
    });
    let fill = more.fill.as_ref().filter(|_| active).map(|f| {
        json!({
            "account": f.account,
            "account_name": f.account_name,
            "buttons": f.kinds.iter().map(|k| json!({
                "kind": k.as_str(),
                "label": format!("{} 넣기", k.label()),
            })).collect::<Vec<_>>(),
            "note": format!(
                "{}의 저장된 값을 Lucia가 지금 초점이 있는 칸에 직접 넣습니다(값은 이 화면에 오지 않습니다). 먼저 칸을 누르세요.",
                f.account_name
            ),
        })
    });
    let extends_left = more.extends_left.min(EXTEND_MAX);
    let extend = json!({
        "left": extends_left,
        "max": EXTEND_MAX,
        "can": active && extends_left > 0,
        "label": "15분 연장",
        "note": if extends_left > 0 {
            format!("지금부터 다시 15분으로 늘립니다(남은 연장 {extends_left}번).")
        } else {
            format!("연장은 {EXTEND_MAX}번까지입니다. 더 쓰려면 끝내고 다시 넘겨받으세요.")
        },
    });
    let record = {
        let r = more.record.as_ref().filter(|_| active);
        let mut notes: Vec<String> = Vec::new();
        if let Some(r) = r {
            notes.push(format!("적은 단계 {}개", r.steps));
            if r.skipped {
                notes.push(
                    "적지 못한 단계가 있습니다(새 창의 누르기나 요소를 알아보지 못한 누르기)."
                        .into(),
                );
            }
            if r.text_skipped {
                notes.push("직접 넣은 글은 적지 않았습니다.".into());
            }
        }
        json!({
            "on": r.is_some(),
            "account": r.map(|r| r.account.clone()),
            "account_name": r.map(|r| r.account_name.clone()),
            "steps": r.map_or(0, |r| r.steps),
            "notes": notes,
            "choices": more.record_choices.iter().map(|(id, name)| json!({ "id": id, "name": name })).collect::<Vec<_>>(),
            "label": "이번 순서를 레시피 초안으로 남기기",
            "help": "켜면 이 뒤의 누르기와 저장된 값 넣기를 로그인 레시피 초안으로 적습니다. 직접 넣은 글·키·스크롤·끌기는 적지 않습니다. 로그인된 것이 확인되면 저장할지 묻는 카드가 올라옵니다.",
        })
    };
    json!({
        "view": "handover",
        "available": available,
        "left_secs": left.map(|d| d.as_secs()),
        "tabs": tabs,
        "tab": tab,
        "auto": auto,
        "refresh": refresh,
        "mode": mode,
        "modes": modes,
        "mode_hint": mode_hint,
        "hold_ms": { "default": HOLD_DEFAULT_MS, "min": HOLD_MIN_MS, "max": HOLD_MAX_MS },
        "drag": drag,
        "fill": fill,
        "extend": extend,
        "record": record,
    })
}
