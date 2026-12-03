//! 관리 화면 "꿈"(결정 0079): 밤의 정리의 설정(켜기, 청소, 기한, B2의 되새김·통합·밤 예산)과 꿈 일기, 돌아볼 것,
//! 통합의 연산(B2-나: 밤마다의 연산 목록과 되돌리기, 확인이 필요한 것).
//!
//! - 화면 데이터는 스냅숏에 넣지 않고 이 화면의 `extra`로만 싣는다.
//! - 화면은 이름을 계산하지 않는다: 단계·표·돌아볼 것·연산의 이름과 갈 곳, 단추의 주소는 여기서 싣는다.
//! - 연산을 지금 되돌릴 수 있는지와 밤을 통째로 되돌릴 수 있는지는 불러올 때 저장소로 본다([`load`]).

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Redirect, Response};
use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use lucia_store::{
    Dream, DreamOp, DreamSuggestion, Lesson, LessonRevision, Store, lesson_status,
    suggestion_status,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::snapshot::{Page, Tone};
use super::{AdminState, CsrfForm, authorize, flash, show};
use crate::consolidate::{self, status as op_status};
use crate::dream::{self, Settings};
use crate::worker::LastRun;

/// 보이는 밤의 수.
const NIGHTS_SHOWN: usize = 30;

/// 화면에 보일 것.
pub struct Data {
    pub tz: Tz,
    pub settings: Settings,
    pub dreams: Vec<Dream>,
    pub last_dream: Option<LastRun>,
    /// 첫 청소 전에 뜬 저장소 사본의 경로.
    pub first_backup: Option<String>,
    /// 보이는 밤들의 통합 연산(결정 0079 B2-나).
    pub ops: Vec<OpRow>,
    /// 확인이 필요한 것: 모든 밤의 보류·물어보기(최근 밤부터).
    pub waiting: Vec<DreamOp>,
    /// 지금 통째로 되돌릴 수 있는 밤(기준점이 있고, 지금 판을 그 밤의 실행이 쓴 항목이 있다).
    pub undoable_nights: BTreeSet<String>,
    /// 쓰는 교훈(결정 0079 B3, 만든 순서대로).
    pub lessons: Vec<Lesson>,
    /// 최근에 내린 교훈(최근 것부터).
    pub retired_lessons: Vec<Lesson>,
    /// 보이는 밤들의 교훈 판(밤의 줄과 바뀐 것).
    pub lesson_revs: Vec<LessonRevision>,
    /// 열린 제안(결정 0079 B3-나, 최근 것부터).
    pub suggestions: Vec<DreamSuggestion>,
    /// 최근 30일에 정해진 제안(최근 것부터).
    pub suggestions_decided: Vec<DreamSuggestion>,
}

/// 연산 하나와 지금 되돌릴 수 있는지(닿은 항목이 모두 그 연산이 만든 판 그대로인가).
pub struct OpRow {
    pub op: DreamOp,
    pub undoable: bool,
}

pub fn load(store: &Store, tz: Tz) -> Data {
    let dreams = store.dreams(NIGHTS_SHOWN).unwrap_or_default();
    let mut ops = Vec::new();
    let mut undoable_nights = BTreeSet::new();
    let mut lesson_revs = Vec::new();
    for d in &dreams {
        for op in store.dream_ops_of_night(&d.night).unwrap_or_default() {
            let undoable = consolidate::op_undoable(store, &op);
            ops.push(OpRow { op, undoable });
        }
        if consolidate::night_undoable(store, &d.night)
            || crate::lessons::night_undoable(store, &d.night)
        {
            undoable_nights.insert(d.night.clone());
        }
        lesson_revs.extend(
            store
                .lesson_revisions_of_night(&d.night)
                .unwrap_or_default(),
        );
    }
    Data {
        tz,
        settings: dream::load(store),
        dreams,
        last_dream: super::last_run(store, dream::ACTION),
        first_backup: store.setting(dream::FIRST_BACKUP_KEY).ok().flatten(),
        ops,
        waiting: store
            .dream_ops_with_status(&[op_status::HELD, op_status::ASK])
            .unwrap_or_default(),
        undoable_nights,
        lessons: store.active_lessons().unwrap_or_default(),
        retired_lessons: store
            .retired_lessons_since(
                Utc::now() - chrono::Duration::days(crate::lessons::RETIRED_SHOWN_DAYS),
            )
            .unwrap_or_default(),
        lesson_revs,
        suggestions: store.open_suggestions().unwrap_or_default(),
        suggestions_decided: store
            .suggestions_decided_since(
                Utc::now() - chrono::Duration::days(crate::suggestions::DECIDED_SHOWN_DAYS),
            )
            .unwrap_or_default(),
    }
}

/// 열린 제안 하나(결정 0079 B3-나): 종류 이름표, 제목, 글, [진행]이 하는 일, 단추.
fn suggestion_json(s: &DreamSuggestion, local: &dyn Fn(DateTime<Utc>) -> String, tz: Tz) -> Value {
    let applies = crate::suggestions::can_apply(&s.kind);
    let expires = s.created_at + chrono::Duration::days(crate::suggestions::OPEN_DAYS);
    json!({
        "id": s.id,
        "night": s.night,
        "kind": s.kind,
        "kind_label": crate::suggestions::kind_label(&s.kind),
        "tone": if applies { Tone::Warn } else { Tone::Info },
        "title": s.title,
        "detail": s.detail,
        "note": crate::suggestions::apply_note(&s.kind),
        "from_label": if s.run_id.is_some() { "꿈의 자기 평가" } else { "꿈의 점검" },
        "created": local(s.created_at),
        "expires": format!("{}까지", expires.with_timezone(&tz).format("%m-%d")),
        "apply_action": if applies { json!(format!("/dreams/suggestions/{}/apply", s.id)) } else { Value::Null },
        "apply_label": "진행",
        "skip_action": format!("/dreams/suggestions/{}/skip", s.id),
        "skip_label": if applies { "넘기기" } else { "확인" },
    })
}

/// 정해진 제안 하나: 결과와 결과 글.
fn decided_json(s: &DreamSuggestion, local: &dyn Fn(DateTime<Utc>) -> String) -> Value {
    let tone = match s.status.as_str() {
        suggestion_status::DONE if s.outcome_note.starts_with(crate::suggestions::CHANGED) => {
            Tone::Muted
        }
        suggestion_status::DONE => Tone::Ok,
        _ => Tone::Muted,
    };
    json!({
        "id": s.id,
        "night": s.night,
        "kind_label": crate::suggestions::kind_label(&s.kind),
        "title": s.title,
        "status": s.status,
        "status_label": crate::suggestions::status_label(&s.status, &s.kind),
        "tone": tone,
        "decided": s.decided_at.map(local).unwrap_or_default(),
        "by_label": crate::suggestions::by_label(s.decided_by.as_deref()),
        "outcome_note": s.outcome_note,
    })
}

/// 연산 상태의 결(배지).
fn op_tone(status: &str) -> Tone {
    match status {
        op_status::APPLIED => Tone::Ok,
        op_status::HELD => Tone::Warn,
        op_status::ASK => Tone::Info,
        _ => Tone::Muted,
    }
}

/// 연산이 닿은 항목: [이름, 기억 화면 주소].
fn op_items(op: &DreamOp) -> Vec<Value> {
    op.slugs
        .iter()
        .map(|s| json!({ "name": s, "href": format!("/memory/{s}") }))
        .collect()
}

/// 연산 하나(밤의 목록과 확인이 필요한 것이 함께 쓴다).
fn op_json(op: &DreamOp, local: &dyn Fn(DateTime<Utc>) -> String) -> Value {
    json!({
        "id": op.id,
        "night": op.night,
        "at": local(op.at),
        "kind": op.kind,
        "kind_label": consolidate::kind_label(&op.kind),
        "status": op.status,
        "status_label": consolidate::status_label(&op.status, &op.kind),
        "tone": op_tone(&op.status),
        "line": op.summary,
        "reason": op.reason,
        "items": op_items(op),
        "decided": op.decided_at.map(local),
    })
}

/// 교훈 상태의 결(배지).
fn lesson_tone(status: &str) -> Tone {
    match status {
        lesson_status::FIRM => Tone::Ok,
        lesson_status::APPLIED => Tone::Info,
        lesson_status::HYPOTHESIS => Tone::Warn,
        _ => Tone::Muted,
    }
}

/// 교훈을 꿈이 건드리지 못하는 까닭(없으면 빈 글).
fn lesson_locked_note(l: &Lesson) -> &'static str {
    if l.pinned {
        "고정한 교훈은 꿈이 고치거나 내리지 않습니다."
    } else if l.origin == "user" || l.user_edited {
        "사용자가 쓰거나 고친 교훈은 꿈이 고치거나 내리지 않습니다."
    } else {
        ""
    }
}

/// 쓰는 교훈 하나(관리 화면 "꿈"의 교훈 구역).
fn lesson_json(l: &Lesson, local: &dyn Fn(DateTime<Utc>) -> String) -> Value {
    let latest = l
        .evidence
        .last()
        .map(|e| format!("{} · {}", e.night, e.text))
        .unwrap_or_default();
    let shown = match l.last_shown_at {
        Some(t) if l.shown_count > 0 => format!("{}번 실림 · 마지막 {}", l.shown_count, local(t)),
        _ => "아직 실리지 않음".to_owned(),
    };
    json!({
        "id": l.id,
        "text": l.text,
        "status": l.status,
        "status_label": crate::lessons::status_label(&l.status),
        "tone": lesson_tone(&l.status),
        "origin": l.origin,
        "origin_label": crate::lessons::origin_label(&l.origin),
        "pinned": l.pinned,
        "pinned_label": if l.pinned { "고정" } else { "" },
        "scope_label": crate::lessons::scope_text(&l.scope),
        // 고치기 폼의 지금 값: 실행 종류(체크 칸 run_<값>)와 낱말(쉼표로 잇는다).
        "runs": l.scope.runs,
        "words_value": l.scope.words.join(", "),
        "evidence_count": l.evidence.len(),
        "evidence_latest": latest,
        "shown_count": l.shown_count,
        "shown_label": shown,
        "negative_count": l.negative_count,
        "created": local(l.created_at),
        "supported": local(l.supported_at),
        "locked_note": lesson_locked_note(l),
        "edit_action": format!("/dreams/lessons/{}/edit", l.id),
        "pin_action": format!("/dreams/lessons/{}/{}", l.id, if l.pinned { "unpin" } else { "pin" }),
        "pin_label": if l.pinned { "고정 풀기" } else { "고정" },
        "retire_action": format!("/dreams/lessons/{}/retire", l.id),
    })
}

/// 내린 교훈 하나([되살리기]).
fn retired_json(l: &Lesson, local: &dyn Fn(DateTime<Utc>) -> String) -> Value {
    json!({
        "id": l.id,
        "text": l.text,
        "status_label": crate::lessons::status_label(&l.status),
        "origin_label": crate::lessons::origin_label(&l.origin),
        "scope_label": crate::lessons::scope_text(&l.scope),
        "retired_on": l.retired_at.map(local).unwrap_or_default(),
        "retire_reason": l.retire_reason,
        "restore_action": format!("/dreams/lessons/{}/restore", l.id),
    })
}

/// 단계 결과의 결(배지).
fn stage_tone(state: dream::StageState) -> Tone {
    use dream::StageState as S;
    match state {
        S::Done => Tone::Ok,
        S::Skipped => Tone::Muted,
        S::Deferred => Tone::Warn,
        S::Failed => Tone::Bad,
    }
}

/// 미룬 밤의 표지 글.
fn pending_label() -> String {
    format!(
        "모델 단계를 미룸: 사용자가 깨어 있어 조용해지면 이어서 합니다(그날 {}:00까지).",
        dream::RESUME_UNTIL_HOUR
    )
}

/// 돌아볼 것이 있는 화면.
fn review_href(kind: &str, id: &str) -> String {
    match kind {
        "memory_unread" => format!("/memory/{id}"),
        "skill_stale" => format!("/skills/{id}"),
        "goal_idle" => Page::Work.path().to_owned(),
        "grant_idle" => Page::Browser.path().to_owned(),
        _ => Page::Automation.path().to_owned(),
    }
}

/// 걸린 시간: 실제로 일한 시간(`duration_ms`, 미룬 밤은 두 번의 합). B2 전의 밤은 끝난 때 − 시작한 때.
fn took(d: &Dream) -> String {
    match d.finished_at {
        None => "끝나지 않음".to_owned(),
        Some(_) if d.duration_ms > 0 => dream::took_text(d.duration_ms),
        Some(end) => dream::took_text((end - d.started_at).num_milliseconds()),
    }
}

pub fn extra(d: &Data) -> Value {
    let local = |t: DateTime<Utc>| t.with_timezone(&d.tz).format("%m-%d %H:%M").to_string();
    let nights: Vec<Value> = d
        .dreams
        .iter()
        .map(|n| {
            // 단계는 도는 순서대로(B1의 밤에는 청소·돌아볼 것만 있다).
            let stages: Vec<Value> = dream::STAGES
                .into_iter()
                .filter_map(|name| {
                    let s = n.stages.get(name)?;
                    let state = dream::StageState::of(s);
                    Some(json!({
                        "key": name,
                        "label": dream::stage_label(name),
                        "ok": state != dream::StageState::Failed,
                        "state": state.as_str(),
                        "state_label": state.label(),
                        "tone": stage_tone(state),
                        "text": s["text"].as_str().unwrap_or(""),
                    }))
                })
                .collect();
            let removed: Vec<Value> = n
                .removed
                .as_object()
                .into_iter()
                .flatten()
                .map(|(table, count)| {
                    json!({ "label": dream::removed_label(table), "count": count.as_u64().unwrap_or(0) })
                })
                .collect();
            let total: u64 = removed.iter().filter_map(|r| r["count"].as_u64()).sum();
            let night_revs: Vec<LessonRevision> = d
                .lesson_revs
                .iter()
                .filter(|r| r.night.as_deref() == Some(n.night.as_str()))
                .cloned()
                .collect();
            let lesson_changes: Vec<Value> = night_revs
                .iter()
                .filter(|r| r.author != lucia_store::lesson_author::USER)
                .map(|r| {
                    json!({
                        "id": r.lesson_id,
                        "action": r.action,
                        "action_label": crate::lessons::action_label(&r.action),
                        "text": r.text,
                        "status_label": crate::lessons::status_label(&r.status),
                        "tone": lesson_tone(&r.status),
                    })
                })
                .collect();
            // 통합의 연산(결정 0079 B2-나): 낸 순서대로. 적용한 것 가운데 지금 되돌릴 수 있는 것에 [되돌리기].
            let night_ops: Vec<&OpRow> = d.ops.iter().filter(|r| r.op.night == n.night).collect();
            let ops: Vec<Value> = night_ops
                .iter()
                .map(|r| {
                    let mut v = op_json(&r.op, &local);
                    v["undoable"] = json!(r.undoable);
                    v["undo_action"] = json!(format!("/dreams/ops/{}/undo", r.op.id));
                    v
                })
                .collect();
            let ops_summary: Vec<String> = [
                op_status::APPLIED,
                op_status::UNDONE,
                op_status::HELD,
                op_status::ASK,
                op_status::DISMISSED,
                op_status::DISCARDED,
            ]
            .into_iter()
            .filter_map(|s| {
                let count = night_ops.iter().filter(|r| r.op.status == s).count();
                (count > 0).then(|| format!("{} {count}", consolidate::status_label(s, "")))
            })
            .collect();
            let ok = n.finished_at.is_some() && stages.iter().all(|s| s["ok"] == true);
            let tone = match (ok, n.pending) {
                (false, _) => Tone::Bad,
                (true, true) => Tone::Warn,
                (true, false) => Tone::Ok,
            };
            json!({
                "night": n.night,
                "started": local(n.started_at),
                "took": took(n),
                "ok": ok,
                "tone": tone,
                "stages": stages,
                "removed": removed,
                "removed_total": total,
                "review_count": n.review.as_array().map_or(0, Vec::len),
                "note": n.note,
                // 그 밤의 실행들(되새김·통합)이 쓴 돈.
                "cost": format!("${:.2}", n.cost_usd),
                "cost_usd": n.cost_usd,
                "pending": n.pending,
                "pending_label": if n.pending { pending_label() } else { String::new() },
                "ops": ops,
                "ops_summary": ops_summary.join(" · "),
                // 밤 통째 되돌리기(기준점으로). 기준점이 없는 밤(B2 전)이나 그 밤의 실행이 쓴 판이 남지 않은 밤은 false.
                "can_undo": d.undoable_nights.contains(&n.night),
                "undo_action": format!("/dreams/{}/undo", n.night),
                // 자기 평가(결정 0079 B3): 되새김이 읽은 정정, 그 밤의 교훈 변화 한 줄과 바뀐 교훈.
                "corrections": n.corrections,
                "lessons_line": crate::lessons::night_line(&night_revs),
                "lesson_changes": lesson_changes,
            })
        })
        .collect();
    // 돌아볼 것은 가장 최근에 끝난 밤의 것만 보인다(밤마다 새로 모은다).
    let latest = d.dreams.iter().find(|n| n.finished_at.is_some());
    let review: Vec<Value> = latest
        .and_then(|n| n.review.as_array())
        .into_iter()
        .flatten()
        .map(|r| {
            let kind = r["kind"].as_str().unwrap_or("");
            let id = r["id"].as_str().unwrap_or("");
            json!({
                "kind": dream::review_label(kind),
                "id": id,
                "text": r["text"].as_str().unwrap_or(""),
                "href": review_href(kind, id),
            })
        })
        .collect();
    let kept: Vec<Value> = dream::KEPT
        .iter()
        .map(|k| {
            json!({
                "id": k.id,
                "name": format!("days_{}", k.id),
                "label": k.label,
                "note": k.note,
                "days": d.settings.days_of(k.id),
                "default": k.days,
            })
        })
        .collect();
    let waiting: Vec<Value> = d
        .waiting
        .iter()
        .map(|op| {
            let ask = op.status == op_status::ASK;
            let mut v = op_json(op, &local);
            v["question"] = if ask {
                op.payload["question"].clone()
            } else {
                Value::Null
            };
            // 보류한 것은 [적용]·[버리기], 물어보기는 [닫기]만.
            v["apply_action"] = if ask {
                Value::Null
            } else {
                json!(format!("/dreams/ops/{}/apply", op.id))
            };
            v["dismiss_action"] = json!(format!("/dreams/ops/{}/dismiss", op.id));
            v["dismiss_label"] = json!(if ask { "닫기" } else { "버리기" });
            v
        })
        .collect();
    let s = &d.settings;
    let lessons: Vec<Value> = d.lessons.iter().map(|l| lesson_json(l, &local)).collect();
    let lessons_retired: Vec<Value> = d
        .retired_lessons
        .iter()
        .map(|l| retired_json(l, &local))
        .collect();
    let lesson_runs: Vec<Value> = crate::lessons::RUN_KINDS
        .iter()
        .map(|(value, label)| json!({ "value": value, "label": label, "name": format!("run_{value}") }))
        .collect();
    let mut model_rules = vec![
        json!(["되새김", "하루 정리를 옮긴 것입니다. 꿈과 되새김이 켜져 있으면 20:30의 하루 정리는 꿈(04:30)에 맡깁니다.".to_owned()]),
        json!(["때", format!(
            "04:30에 사용자가 깨어 있으면(마지막 말에서 {}분 안) 되새김·통합을 미루고 조용해지면 이어서 합니다. 그날 {}:00까지 틈이 없으면 건너뜁니다.",
            dream::QUIET_MINUTES, dream::RESUME_UNTIL_HOUR
        )]),
        json!(["밤 예산", format!(
            "그 밤의 되새김·통합이 쓴 돈입니다. 남은 것이 ${:.2}보다 적으면 되새김을, ${:.2}보다 적으면 통합을 건너뜁니다. 자율 예산에는 세지 않습니다.",
            dream::REFLECT_MIN_LEFT_USD, dream::CONSOLIDATE_MIN_LEFT_USD
        )]),
        json!(["통합", format!(
            "자율 멈춤이거나 쓰는 기억이 {}개보다 적으면 건너뜁니다.",
            dream::CONSOLIDATE_MIN_MEMORIES
        )]),
    ];
    model_rules.push(json!(["자기 평가", format!(
        "통합 뒤에 지난 평가 이후의 신호(라벨·반응·거절·되돌림·정정·실패)를 모은 성적표를 보고 교훈을 냅니다. 볼 것이 없거나 자율 멈춤이거나 남은 밤 예산이 ${:.2}보다 적으면 건너뜁니다. 한 번에 ${:.2}와 남은 밤 예산 가운데 작은 것까지 씁니다.",
        dream::EVALUATE_MIN_LEFT_USD, dream::EVALUATE_RUN_USD
    )]));
    model_rules.push(json!(["내일 준비", TOMORROW_NOTE]));
    model_rules.push(json!(["꿈 끝의 압축", COMPACT_NOTE]));
    let mut out = json!({
        "view": "dreams",
        "enabled": s.enabled,
        "cleanup": s.cleanup,
        "broken": s.broken,
        // 모델 단계(B2). 폼은 숨은 칸 `model_stages`와 함께 보낸다(없으면 이 값들을 지킨다).
        "reflect": s.reflect,
        "consolidate": s.consolidate,
        "night_usd": s.night_usd,
        "max_ops": s.max_ops,
        "model": s.model,
        "model_label": if s.model.is_empty() { "주 모델(대화와 같음)".to_owned() } else { s.model.clone() },
        // 모델 단계의 규칙: [이름, 글] 짝.
        "model_rules": model_rules,
        // 자기 평가(결정 0079 B3). 폼은 숨은 칸 `evaluate_stage`와 함께 체크 칸 `evaluate`를 보낸다(숨은 칸이 없으면 지금 값을 지킨다).
        "evaluate": s.evaluate,
        // 교훈(결정 0079 B3).
        "lessons": lessons,
        "lessons_retired": lessons_retired,
        "lessons_count": format!("쓰는 교훈 {}개(상한 {}개)", d.lessons.len(), crate::lessons::MAX_ACTIVE),
        "lessons_note": format!(
            "교훈은 Lucia가 지난 일에서 스스로 얻은 일하는 요령입니다. 범위가 맞는 실행에 {}개, {}바이트까지 실립니다. 사용자의 말·기억·틀과 어긋나면 그쪽을 따릅니다. 고정한 교훈과 사용자가 쓰거나 고친 교훈은 꿈이 고치거나 내리지 않습니다.",
            crate::lessons::BLOCK_MAX, crate::lessons::BLOCK_BYTES
        ),
        "lesson_rules": [
            ["가설", format!("사람의 신호 없이 꿈이 낸 교훈입니다. {}일 동안 근거가 더 쌓이지 않으면 내립니다.", crate::lessons::HYPOTHESIS_DAYS)],
            ["적용", "사람의 신호(라벨·반응·거절·되돌림 등)가 근거이거나 사용자가 쓴 교훈입니다.".to_owned()],
            ["굳음", format!("적용된 지 {}일이 지났고 근거가 {}개 이상이고 부정 신호가 없는 교훈입니다.", crate::lessons::FIRM_DAYS, crate::lessons::FIRM_MIN_EVIDENCE)],
            ["내림", format!("부정 신호가 {}번 왔거나, 기한이 지났거나, 쓰는 교훈이 {}개를 넘었거나, 사용자가 내린 교훈입니다. 최근 {}일 것이 보이고 되살릴 수 있습니다.", crate::lessons::CONTRADICT_MAX, crate::lessons::MAX_ACTIVE, crate::lessons::RETIRED_SHOWN_DAYS)],
            ["될 수 없는 글", "주소·명령·코드, 묻지 않고·승인 없이 같은 범위를 넓히는 말, 말투·성격·호칭을 바꾸는 말은 꿈이 교훈으로 쓰지 못합니다.".to_owned()],
        ],
        // 교훈 폼: 더하기·고치기 모두 칸 text(글), words(쉼표로 이은 낱말), 실행 종류마다 체크 칸 run_<값>.
        "lesson_add_action": "/dreams/lessons/add",
        "lesson_runs": lesson_runs,
        "lesson_limits": {
            "text": crate::lessons::TEXT_MAX,
            "words": crate::lessons::WORDS_MAX,
            "word": crate::lessons::WORD_MAX,
            "active": crate::lessons::MAX_ACTIVE,
        },
        "schedule": super::snapshot::cron_text(dream::CRON).unwrap_or_else(|| dream::CRON.to_owned()),
        "kept": kept,
        "keep_revisions": d.settings.keep_revisions,
        "limits": {
            "days": [dream::DAYS_RANGE.0, dream::DAYS_RANGE.1],
            "keep_revisions": [dream::KEEP_RANGE.0, dream::KEEP_RANGE.1],
            "night_usd": [dream::NIGHT_USD_RANGE.0, dream::NIGHT_USD_RANGE.1],
            "max_ops": [dream::MAX_OPS_RANGE.0, dream::MAX_OPS_RANGE.1],
            "model": dream::MODEL_MAX,
        },
        "first_backup": d.first_backup,
        "last_dream": d.last_dream,
        "nights": nights,
        "review_night": latest.map(|n| n.night.clone()),
        "review": review,
        // 확인이 필요한 것(모든 밤의 보류·물어보기).
        "waiting": waiting,
        "waiting_note": "보류한 것은 [적용]하면 그 항목이 그 사이 바뀌지 않았는지 다시 보고 사용자가 한 일로 적용합니다. 물어볼 것은 아침 브리핑에서 묻고, 답한 뒤 [닫기]를 누릅니다.",
        "undo_note": "밤을 통째로 되돌리면 그 밤의 처음(기준점)으로 돌아갑니다. 그 뒤에 사용자나 다른 실행이 고친 항목은 건드리지 않습니다.",
        // 돌아볼 것의 기준(일): [이름, 기준] 짝.
        "review_rules": [
            [dream::review_label("memory_unread"), format!("{}일 동안 읽지 않음", dream::MEMORY_UNREAD_DAYS)],
            [dream::review_label("routine_paused"), format!("멈춘 지 {}일", dream::ROUTINE_PAUSED_DAYS)],
            [dream::review_label("goal_idle"), format!("{}일 동안 진행 기록 없음", dream::GOAL_IDLE_DAYS)],
            [dream::review_label("skill_stale"), "스킬 화면에서 오래됨이 된 것".to_owned()],
            [dream::review_label("grant_idle"), format!("{}일 동안 쓰지 않음", dream::GRANT_IDLE_DAYS)],
            [dream::review_label("watch_paused"), format!("멈춘 지 {}일", dream::WATCH_PAUSED_DAYS)],
        ],
    });
    // 한 json!에 다 넣으면 매크로 재귀 한도를 넘으므로 따로 만들어 붙인다.
    let more = json!({
        // 제안(결정 0079 B3-나): 열린 것은 "확인이 필요한 것"에 함께, 정해진 것(최근 30일)은 접어 둔 목록으로.
        "suggestions": d.suggestions.iter().map(|s| suggestion_json(s, &local, d.tz)).collect::<Vec<_>>(),
        "suggestions_decided": d.suggestions_decided.iter().map(|s| decided_json(s, &local)).collect::<Vec<_>>(),
        "suggestions_count": format!("열린 제안 {}개", d.suggestions.len()),
        "suggestions_note": format!(
            "꿈이 스스로 고칠 수 없는 것을 묻는 제안입니다. [진행]하면 데몬이 정해 둔 일 하나만 하고(대상이 그 사이 바뀌었으면 하지 않습니다) 자율 장부에 남깁니다. 넘긴 제안은 {}일 동안 다시 묻지 않고, {}일 안에 정하지 않으면 무시로 닫힙니다. 결과는 다음 밤의 자기 평가가 읽습니다.",
            crate::suggestions::REPEAT_DAYS, crate::suggestions::OPEN_DAYS
        ),
        // 내일 준비·꿈 끝의 압축(결정 0079 B4). 폼은 숨은 칸 `tomorrow_stage`·`compact_stage`와 함께 체크 칸
        // `tomorrow`·`compact`를 보낸다(숨은 칸이 없으면 지금 값을 지킨다).
        "tomorrow": s.tomorrow,
        "tomorrow_note": TOMORROW_NOTE,
        "compact": s.compact,
        "compact_note": COMPACT_NOTE,
        // 단계마다 하는 일(도는 순서): {key, label, text}.
        "stage_rules": dream::STAGES
            .iter()
            .map(|k| json!({ "key": k, "label": dream::stage_label(k), "text": stage_note(k) }))
            .collect::<Vec<_>>(),
        "suggestion_rules": crate::suggestions::kind::ALL
            .iter()
            .map(|k| json!([crate::suggestions::kind_label(k), crate::suggestions::apply_note(k)]))
            .collect::<Vec<_>>(),
        // 확인이 필요한 것의 수(보류·물어보기·열린 제안)와 아침 묶음 카드의 [하나씩 보기]가 가리키는 곳.
        "waiting_total": d.waiting.len() + d.suggestions.len(),
        "waiting_href": crate::morning::WAITING_HREF,
        "bundle_note": crate::morning::BUNDLE_NOTE,
    });
    if let (Some(o), Value::Object(m)) = (out.as_object_mut(), more) {
        o.extend(m);
    }
    out
}

fn tz(state: &AdminState) -> Tz {
    state.config.tz().unwrap_or(chrono_tz::Asia::Seoul)
}

/// 내일 준비 단계의 설명(결정 0079 B4).
pub const TOMORROW_NOTE: &str = "평가 뒤에 밤의 로그인 점검(모델 없음)과 유휴 시간 준비(오늘 일정·열린 주제를 미리 알아봄)를 합니다. 켜져 있으면 02~06시의 유휴 시간 준비와 로그인 점검은 꿈이 맡습니다. 준비의 비용은 밤 예산이 아니라 자율 예산에 세고, 그날 아침 브리핑이 이미 나갔으면 준비는 하지 않습니다. 사용자가 깨어 있으면 되새김·통합과 같이 미룹니다.";

/// 꿈 끝의 압축 설명(결정 0079 B4).
pub const COMPACT_NOTE: &str = "모델 단계가 끝난 뒤 사용자가 깨어 있지 않고, 지난 정리 뒤 대화가 있었고, 상주 대화의 맥락이 유휴 정리 하한 이상이면 상주 세션을 한 번 정리(compact)합니다. 세션 정리(session.compaction)가 꺼져 있거나 비용 상한에 걸렸으면 하지 않습니다. 결과는 마무리 단계 글에 남습니다.";

/// 단계마다 하는 일(관리 화면의 단계 설명).
fn stage_note(k: &str) -> &'static str {
    match k {
        dream::stage::PREPARE => "되돌리기 기준점(모든 기억 항목의 지금 판)을 적습니다.",
        dream::stage::CLEANUP => "기한 지난 기록을 지우고, 스킬을 돌보고 나이를 먹입니다.",
        dream::stage::REVIEW => {
            "돌아볼 것을 모으고, 꿈의 제안(코드 점검·깨우는 문턱 계산)을 만듭니다."
        }
        dream::stage::REFLECT => "그날 대화를 되새겨 기억에 반영합니다(모델).",
        dream::stage::CONSOLIDATE => "기억을 합치고 정리합니다(모델).",
        dream::stage::EVALUATE => "성적표를 보고 교훈과 제안을 냅니다(모델).",
        dream::stage::TOMORROW => "밤의 로그인 점검과 유휴 시간 준비를 합니다.",
        dream::stage::FINISH => {
            "비용·걸린 시간을 적고 생각 세션을 닫고, 조건이 맞으면 상주 세션을 압축합니다."
        }
        _ => "",
    }
}

/// `GET /dreams`.
pub async fn page(State(state): State<Arc<AdminState>>, headers: HeaderMap) -> Response {
    let data = load(&state.store(), tz(&state));
    show(&state, &headers, Page::Dreams, extra(&data)).await
}

#[derive(Deserialize)]
pub struct SettingsForm {
    csrf: String,
    // 체크 칸: 켜면 값이 오고, 끄면 칸이 오지 않는다.
    #[serde(default)]
    enabled: Option<String>,
    #[serde(default)]
    cleanup: Option<String>,
    days_activity: String,
    days_run_tools: String,
    days_signals: String,
    days_notices: String,
    days_closed: String,
    days_revisions: String,
    days_skill_uses: String,
    keep_revisions: String,
    // 모델 단계(결정 0079 B2). 새 폼은 숨은 칸 `model_stages`를 함께 보낸다: 그때만 체크 칸이 오지 않은 것을 끈 것으로
    // 본다. 숨은 칸이 없으면(옛 폼) 되새김·통합 스위치를 지금 값 그대로 둔다. 글 칸은 오지 않으면 지금 값을 지킨다.
    #[serde(default)]
    model_stages: Option<String>,
    #[serde(default)]
    reflect: Option<String>,
    #[serde(default)]
    consolidate: Option<String>,
    #[serde(default)]
    night_usd: Option<String>,
    #[serde(default)]
    max_ops: Option<String>,
    #[serde(default)]
    model: Option<String>,
    // 자기 평가(결정 0079 B3): 숨은 칸 `evaluate_stage`가 오면 체크 칸 `evaluate`가 오지 않은 것을 끈 것으로 본다.
    #[serde(default)]
    evaluate_stage: Option<String>,
    #[serde(default)]
    evaluate: Option<String>,
    // 내일 준비·꿈 끝의 압축(결정 0079 B4): 숨은 칸 `tomorrow_stage`·`compact_stage`가 오면 체크 칸 `tomorrow`·`compact`가
    // 오지 않은 것을 끈 것으로 본다(숨은 칸이 없으면 지금 값을 지킨다).
    #[serde(default)]
    tomorrow_stage: Option<String>,
    #[serde(default)]
    tomorrow: Option<String>,
    #[serde(default)]
    compact_stage: Option<String>,
    #[serde(default)]
    compact: Option<String>,
}

/// 폼의 값으로 설정을 만든다. 숫자가 아니거나 범위 밖이면 저장하지 않는다. 폼에 없는 칸은 `current`(지금 값)를 지킨다.
pub fn settings_from(f: &SettingsForm, current: &Settings) -> Result<Settings, String> {
    let mut next = Settings {
        enabled: f.enabled.is_some(),
        cleanup: f.cleanup.is_some(),
        broken: false,
        ..current.clone()
    };
    if f.model_stages.is_some() {
        next.reflect = f.reflect.is_some();
        next.consolidate = f.consolidate.is_some();
    }
    if f.evaluate_stage.is_some() {
        next.evaluate = f.evaluate.is_some();
    }
    if f.tomorrow_stage.is_some() {
        next.tomorrow = f.tomorrow.is_some();
    }
    if f.compact_stage.is_some() {
        next.compact = f.compact.is_some();
    }
    if let Some(text) = &f.night_usd {
        let usd: f64 = text
            .trim()
            .parse()
            .map_err(|_| "밤 예산(달러): 숫자가 아닙니다.".to_owned())?;
        if !dream::valid_night_usd(usd) {
            return Err(format!(
                "밤 예산(달러): {}~{} 사이여야 합니다.",
                dream::NIGHT_USD_RANGE.0,
                dream::NIGHT_USD_RANGE.1
            ));
        }
        next.night_usd = usd;
    }
    if let Some(text) = &f.max_ops {
        let ops: u32 = text
            .trim()
            .parse()
            .map_err(|_| "하룻밤 연산 상한: 숫자가 아닙니다.".to_owned())?;
        if !(dream::MAX_OPS_RANGE.0..=dream::MAX_OPS_RANGE.1).contains(&ops) {
            return Err(format!(
                "하룻밤 연산 상한: {}~{} 사이여야 합니다.",
                dream::MAX_OPS_RANGE.0,
                dream::MAX_OPS_RANGE.1
            ));
        }
        next.max_ops = ops;
    }
    if let Some(text) = &f.model {
        let model = text.trim();
        if !dream::valid_model(model) {
            return Err(format!(
                "통합의 모델: 영문·숫자와 - _ . : [ ]만, {}자까지입니다(비우면 주 모델).",
                dream::MODEL_MAX
            ));
        }
        next.model = model.to_owned();
    }
    for (kept, text) in dream::KEPT.iter().zip([
        &f.days_activity,
        &f.days_run_tools,
        &f.days_signals,
        &f.days_notices,
        &f.days_closed,
        &f.days_revisions,
        &f.days_skill_uses,
    ]) {
        let days: u32 = text
            .trim()
            .parse()
            .map_err(|_| format!("{}: 숫자가 아닙니다.", kept.label))?;
        if !dream::valid_days(days) {
            return Err(format!(
                "{}: 0(지우지 않음)이거나 {}~{}일이어야 합니다.",
                kept.label,
                dream::DAYS_RANGE.0,
                dream::DAYS_RANGE.1
            ));
        }
        next.days.insert(kept.id, days);
    }
    next.keep_revisions = f
        .keep_revisions
        .trim()
        .parse()
        .map_err(|_| "남길 판 수: 숫자가 아닙니다.".to_owned())?;
    Ok(next)
}

/// `POST /dreams/settings`.
pub async fn settings(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Form(f): Form<SettingsForm>,
) -> Response {
    let id = match authorize(&state, &headers, &f.csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    // 폼에 없는 칸은 지금 값을 지킨다. 저장소 잠금은 한 번에 하나만 쥔다.
    let current = dream::load(&state.store());
    let result =
        settings_from(&f, &current).and_then(|next| dream::save(&state.store(), &next, Utc::now()));
    let (tone, text) = match result {
        Ok(true) => (
            Tone::Ok,
            "꿈 설정을 저장했습니다. 다음 밤부터 적용됩니다.".to_owned(),
        ),
        Ok(false) => (Tone::Info, "바뀐 것이 없습니다.".to_owned()),
        Err(e) => (Tone::Bad, e),
    };
    flash(&state, &id, tone, text);
    Redirect::to(Page::Dreams.path()).into_response()
}

/// `POST /dreams/run`: 지금 한 번 꾼다(꺼져 있어도, 이 밤에 이미 꾸었어도).
pub async fn run(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Form(f): Form<CsrfForm>,
) -> Response {
    let id = match authorize(&state, &headers, &f.csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let job = crate::worker::Job::Routine(crate::scheduler::DueJob {
        schedule_id: "manual".into(),
        action: dream::ACTION.into(),
        payload: json!({ "manual": true }),
        due_at: Utc::now(),
    });
    let (tone, text) = match state.jobs.try_send(job) {
        Ok(()) => (
            Tone::Info,
            "꿈을 작업 큐에 넣었습니다. 진행 중인 대화가 있으면 그 뒤에 돌고, 결과는 이 화면의 마지막 결과와 꿈 일기에 보입니다."
                .to_owned(),
        ),
        Err(err) => (Tone::Bad, format!("작업 큐에 넣지 못했습니다: {err}")),
    };
    flash(&state, &id, tone, text);
    Redirect::to(Page::Dreams.path()).into_response()
}

/// 관리 화면에서 한 되돌리기의 이름(장부의 "되돌린 곳").
const BY: &str = "관리 화면 꿈";

fn back_with(
    state: &AdminState,
    id: &str,
    result: Result<String, String>,
    failed: &str,
) -> Response {
    let (tone, text) = match result {
        Ok(done) => (Tone::Ok, done),
        Err(why) => (Tone::Bad, format!("{failed}: {why}.")),
    };
    flash(state, id, tone, text);
    Redirect::to(Page::Dreams.path()).into_response()
}

/// `POST /dreams/ops/{id}/undo`: 적용한 연산 하나를 되돌린다. 데몬이 적용해 장부 줄이 있으면 장부의 되돌리기 길로
/// 간다(장부 줄도 되돌린 것으로 표시된다). 장부 줄이 없으면(사람이 적용한 보류) 연산만 되돌린다.
pub async fn op_undo(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(op): Path<i64>,
    Form(f): Form<CsrfForm>,
) -> Response {
    let id = match authorize(&state, &headers, &f.csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let action = state
        .store()
        .dream_op(op)
        .ok()
        .flatten()
        .and_then(|o| o.action);
    let result = match action {
        // 저장소 잠금은 되돌리기가 스스로 잡고 놓는다.
        Some(row) => {
            crate::undo::undo(
                &state.store,
                tz(&state),
                &crate::undo::Handles::default(),
                row,
                BY,
            )
            .await
        }
        None => {
            let store = state.store();
            let now = Utc::now();
            let result = consolidate::revert_op(&store, op, now);
            if let Ok(done) = &result {
                let _ = store.add_activity(
                    consolidate::ACTIVITY,
                    &crate::mask::global()
                        .mask(&format!("꿈 통합 연산 #{op} 되돌림({BY}): {done}")),
                    None,
                    now,
                );
            }
            result
        }
    };
    if result.is_ok() {
        tracing::info!(op, "관리: 꿈 통합 연산 되돌림");
    }
    back_with(&state, &id, result, "되돌리지 못했습니다")
}

/// `POST /dreams/ops/{id}/apply`: 보류한 연산을 사람이 적용한다(꼴과 판만 다시 본다).
pub async fn op_apply(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(op): Path<i64>,
    Form(f): Form<CsrfForm>,
) -> Response {
    let id = match authorize(&state, &headers, &f.csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let result = consolidate::apply_held(&state.store(), op, Utc::now());
    back_with(&state, &id, result, "적용하지 못했습니다")
}

/// `POST /dreams/ops/{id}/dismiss`: 보류한 연산을 버리거나 물어보기를 닫는다.
pub async fn op_dismiss(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(op): Path<i64>,
    Form(f): Form<CsrfForm>,
) -> Response {
    let id = match authorize(&state, &headers, &f.csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let result = consolidate::dismiss(&state.store(), op, Utc::now());
    back_with(&state, &id, result, "바꾸지 못했습니다")
}

/// `POST /dreams/{night}/undo`: 그 밤을 통째로 기준점으로 되돌린다(그 뒤에 남이 고친 항목은 건드리지 않는다).
pub async fn night_undo(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(night): Path<String>,
    Form(f): Form<CsrfForm>,
) -> Response {
    let id = match authorize(&state, &headers, &f.csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    // 기억(통합·되새김)과 교훈(평가, 결정 0079 B3)을 함께 되돌린다. 저장소 잠금은 한 번만 쥔다.
    let result = {
        let store = state.store();
        let now = Utc::now();
        let memory = consolidate::undo_night(&store, &night, now).map(|r| r.text());
        let lessons = crate::lessons::undo_night(&store, &night, now).text();
        match memory {
            Ok(m) if lessons.is_empty() => Ok(m),
            Ok(m) => Ok(format!("{m} {lessons}")),
            Err(_) if !lessons.is_empty() => Ok(lessons),
            Err(e) => Err(e),
        }
    };
    if result.is_ok() {
        tracing::info!(%night, "관리: 꿈의 밤을 통째로 되돌림");
    }
    back_with(&state, &id, result, "되돌리지 못했습니다")
}

/// `POST /dreams/suggestions/{id}/apply`: 열린 제안을 진행한다(결정 0079 B3-나). 데몬이 payload에 고정한 대상에 정해진
/// 일 하나를 하고(그 사이 바뀌었으면 하지 않고 닫는다) 자율 장부에 남긴다.
pub async fn suggestion_apply(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(sid): Path<i64>,
    Form(f): Form<CsrfForm>,
) -> Response {
    let id = match authorize(&state, &headers, &f.csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let tz = tz(&state);
    let result = {
        let mut store = state.store();
        crate::suggestions::apply(
            &mut store,
            tz,
            sid,
            crate::suggestions::by::ADMIN,
            Utc::now(),
        )
    };
    if result.is_ok() {
        tracing::info!(suggestion = sid, "관리: 꿈 제안 진행");
    }
    back_with(&state, &id, result, "진행하지 못했습니다")
}

/// `POST /dreams/suggestions/{id}/skip`: 열린 제안을 넘긴다(구조 제안은 [확인]).
pub async fn suggestion_skip(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(sid): Path<i64>,
    Form(f): Form<CsrfForm>,
) -> Response {
    let id = match authorize(&state, &headers, &f.csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let result = crate::suggestions::skip(
        &state.store(),
        sid,
        crate::suggestions::by::ADMIN,
        Utc::now(),
    );
    back_with(&state, &id, result, "바꾸지 못했습니다")
}

/// 교훈 폼(더하기·고치기): 글, 쉼표로 이은 낱말, 실행 종류마다 체크 칸.
#[derive(Deserialize)]
pub struct LessonForm {
    csrf: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    words: String,
    #[serde(default)]
    run_chat: Option<String>,
    #[serde(default)]
    run_briefing: Option<String>,
    #[serde(default)]
    run_ponder: Option<String>,
    #[serde(default)]
    run_task: Option<String>,
    #[serde(default)]
    run_followup: Option<String>,
    #[serde(default)]
    run_routine: Option<String>,
    #[serde(default)]
    run_think: Option<String>,
}

impl LessonForm {
    /// 체크한 실행 종류(`RUN_KINDS`의 순서).
    fn runs(&self) -> Vec<String> {
        [
            &self.run_chat,
            &self.run_briefing,
            &self.run_ponder,
            &self.run_task,
            &self.run_followup,
            &self.run_routine,
            &self.run_think,
        ]
        .into_iter()
        .zip(crate::lessons::RUN_KINDS)
        .filter(|(on, _)| on.is_some())
        .map(|(_, (k, _))| k.to_owned())
        .collect()
    }

    fn words(&self) -> Vec<String> {
        self.words
            .split([',', '，', '\n'])
            .map(str::trim)
            .filter(|w| !w.is_empty())
            .map(str::to_owned)
            .collect()
    }
}

/// `POST /dreams/lessons/add`: 사용자가 교훈을 쓴다(적용 + 사용자 것).
pub async fn lesson_add(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Form(f): Form<LessonForm>,
) -> Response {
    let id = match authorize(&state, &headers, &f.csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let result = crate::lessons::user_add(&state.store(), &f.text, f.runs(), f.words(), Utc::now());
    back_with(&state, &id, result, "교훈을 더하지 못했습니다")
}

/// `POST /dreams/lessons/{id}/edit`: 사용자가 교훈의 글·범위를 고친다(그 뒤로 꿈이 고치지 못한다).
pub async fn lesson_edit(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(lesson): Path<i64>,
    Form(f): Form<LessonForm>,
) -> Response {
    let id = match authorize(&state, &headers, &f.csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let result = crate::lessons::user_edit(
        &state.store(),
        lesson,
        &f.text,
        f.runs(),
        f.words(),
        Utc::now(),
    );
    back_with(&state, &id, result, "교훈을 고치지 못했습니다")
}

/// 교훈 하나에 한 사용자 동작(고정·고정 풀기·내리기·되살리기).
async fn lesson_act(
    state: Arc<AdminState>,
    headers: HeaderMap,
    lesson: i64,
    csrf: &str,
    act: crate::lessons::UserAct,
) -> Response {
    let id = match authorize(&state, &headers, csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let result = crate::lessons::user_act(&state.store(), lesson, act, Utc::now());
    back_with(&state, &id, result, "교훈을 바꾸지 못했습니다")
}

/// `POST /dreams/lessons/{id}/pin`.
pub async fn lesson_pin(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(lesson): Path<i64>,
    Form(f): Form<CsrfForm>,
) -> Response {
    lesson_act(
        state,
        headers,
        lesson,
        &f.csrf,
        crate::lessons::UserAct::Pin,
    )
    .await
}

/// `POST /dreams/lessons/{id}/unpin`.
pub async fn lesson_unpin(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(lesson): Path<i64>,
    Form(f): Form<CsrfForm>,
) -> Response {
    lesson_act(
        state,
        headers,
        lesson,
        &f.csrf,
        crate::lessons::UserAct::Unpin,
    )
    .await
}

/// `POST /dreams/lessons/{id}/retire`.
pub async fn lesson_retire(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(lesson): Path<i64>,
    Form(f): Form<CsrfForm>,
) -> Response {
    lesson_act(
        state,
        headers,
        lesson,
        &f.csrf,
        crate::lessons::UserAct::Retire,
    )
    .await
}

/// `POST /dreams/lessons/{id}/restore`.
pub async fn lesson_restore(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(lesson): Path<i64>,
    Form(f): Form<CsrfForm>,
) -> Response {
    lesson_act(
        state,
        headers,
        lesson,
        &f.csrf,
        crate::lessons::UserAct::Restore,
    )
    .await
}

/// 시험 데이터(화면 fixture). `marked`면 글 칸에 표지를 심고, `empty`면 아직 꿈을 꾼 적이 없다.
#[cfg(test)]
pub fn sample(now: DateTime<Utc>, tz: Tz, marked: bool, empty: bool) -> Data {
    use chrono::Duration;
    let text = |key: &str, plain: &str| {
        if marked {
            format!("qz-{key} {plain}")
        } else {
            plain.to_owned()
        }
    };
    if empty {
        return Data {
            tz,
            settings: Settings::default(),
            dreams: Vec::new(),
            last_dream: None,
            first_backup: None,
            ops: Vec::new(),
            waiting: Vec::new(),
            undoable_nights: BTreeSet::new(),
            lessons: Vec::new(),
            retired_lessons: Vec::new(),
            lesson_revs: Vec::new(),
            suggestions: Vec::new(),
            suggestions_decided: Vec::new(),
        };
    }
    let night = |days: i64| {
        (now - Duration::days(days))
            .with_timezone(&tz)
            .format("%Y-%m-%d")
            .to_string()
    };
    let mut settings = Settings::default();
    settings.days.insert("signals", 0);
    settings.days.insert("notices", 120);
    settings.night_usd = 2.0;
    settings.model = "sonnet".into();
    let stage = |state: &str, text: String| json!({ "ok": state != "failed", "state": state, "text": text });
    let dreams = vec![
        // 모델 단계를 미룬 밤(사용자가 깨어 있었다). 코드 단계는 끝났다.
        Dream {
            night: night(0),
            started_at: now - Duration::hours(5),
            finished_at: Some(now - Duration::hours(5) + Duration::seconds(3)),
            stages: json!({
                "prepare": stage("done", "기억 33개의 기준점".into()),
                "cleanup": stage("done", text("dream-cleanup", "41줄 정리")),
                "review": stage("done", "3건".into()),
                "reflect": stage("deferred", dream::DEFERRED_TEXT.into()),
                "consolidate": stage("deferred", dream::DEFERRED_TEXT.into()),
                "evaluate": stage("deferred", dream::DEFERRED_TEXT.into()),
                "tomorrow": stage("deferred", dream::DEFERRED_TEXT.into()),
                "finish": stage("done", "비용 $0.00 · 3초 · 모델 단계는 조용해지면 이어서 · 생각 세션을 닫음".into()),
            }),
            removed: json!({ "activity": 30, "memory_revisions": 4, "notices": 7 }),
            review: json!([
                { "kind": "memory_unread", "id": "old-trip", "text": text("dream-review", "지난 여행 준비") },
                { "kind": "goal_idle", "id": "goal-1", "text": "운동 습관 만들기" },
                { "kind": "skill_stale", "id": "weekly-report", "text": "주간 보고 정리" },
            ]),
            cost_usd: 0.0,
            note: text(
                "dream-note",
                "첫 청소 전의 저장소 사본: /data/backup/lucia.before-cleanup.sqlite",
            ),
            runs: Vec::new(),
            pending: true,
            duration_ms: 3_200,
            checkpoint: Some(json!({})),
            corrections: Vec::new(),
        },
        // 모든 단계를 돈 밤(결정 0079 B2).
        Dream {
            night: night(1),
            started_at: now - Duration::hours(29),
            finished_at: Some(now - Duration::hours(29) + Duration::seconds(50)),
            stages: json!({
                "prepare": stage("done", "기억 33개의 기준점".into()),
                "cleanup": stage("done", "12줄 정리 · 스킬 오래됨 1개·보관 0개".into()),
                "review": stage("done", "0건".into()),
                "reflect": stage("done", text("dream-reflect", "[[drinks]]에 디카페인 선호를 넣음")),
                "consolidate": stage("done", "후보: 중복 2쌍·안 씀 1개·큰 항목 1개 → 적용함 2 · 확인 기다림 1 · 물어볼 것 1 · 버림 1".into()),
                "evaluate": stage("done", text("dream-evaluate", "사건 6건(강 2) → 새 교훈 2(적용 1·가설 1) · 고침 1 · 내림 1")),
                "tomorrow": stage("done", text("dream-tomorrow", "로그인 점검: 살아 있음 3곳, 사람 필요 1곳 · 내일 준비: 10시 회의 자료가 메일로 와 있음 ($0.16)")),
                "finish": stage("done", "비용 $0.42 · 48초 · 생각 세션을 닫음 · 상주 세션 압축 152000 → 18000토큰".into()),
            }),
            removed: json!({ "activity": 12 }),
            review: json!([]),
            cost_usd: 0.42,
            note: String::new(),
            runs: vec![
                "wrapup-0f3a".into(),
                "consolidate-7c2e".into(),
                "evaluate-91ab".into(),
            ],
            pending: false,
            duration_ms: 48_500,
            checkpoint: Some(json!({ "drinks": { "rev": 7, "archived": false } })),
            corrections: vec![
                text(
                    "dream-correction",
                    "택배 접수 알림까지 말하지 말라고 바로잡음",
                ),
                "회의 시간을 오전으로 잘못 말해 오후로 바로잡음".into(),
            ],
        },
        // B1의 밤: 청소가 실패했다.
        Dream {
            night: night(2),
            started_at: now - Duration::hours(53),
            finished_at: Some(now - Duration::hours(53) + Duration::seconds(95)),
            stages: json!({
                "cleanup": { "ok": false, "text": "첫 청소 전의 저장소 사본을 뜨지 못해 지우지 않았다: 디스크가 가득 찼다" },
                "review": { "ok": true, "text": "0건" },
            }),
            removed: json!({}),
            review: json!([]),
            cost_usd: 0.0,
            note: String::new(),
            runs: Vec::new(),
            pending: false,
            duration_ms: 0,
            checkpoint: None,
            corrections: Vec::new(),
        },
        // 끝나지 않은 밤.
        Dream {
            night: night(3),
            started_at: now - Duration::hours(77),
            finished_at: None,
            stages: json!({}),
            removed: json!({}),
            review: json!([]),
            cost_usd: 0.0,
            note: String::new(),
            runs: Vec::new(),
            pending: false,
            duration_ms: 0,
            checkpoint: None,
            corrections: Vec::new(),
        },
    ];
    // 통합의 연산(결정 0079 B2-나): 모든 상태가 한 번씩 보이게.
    let op = |id: i64,
              days: i64,
              kind: &str,
              status: &str,
              slugs: &[&str],
              line: String,
              reason: String| DreamOp {
        id,
        night: night(days),
        at: now - Duration::hours(24 * days + 5),
        run_id: Some("consolidate-7c2e".into()),
        kind: kind.into(),
        slugs: slugs.iter().map(|s| (*s).to_owned()).collect(),
        summary: line,
        payload: json!({}),
        status: status.into(),
        reason,
        undo: None,
        action: None,
        decided_at: (status == "undone" || status == "dismissed").then(|| now - Duration::hours(3)),
    };
    let ask = |id: i64, days: i64, question: String| DreamOp {
        payload: json!({ "kind": "ask", "names": ["home"], "question": question, "evidence": ["conv:2026-11-30"] }),
        ..op(
            id,
            days,
            "ask",
            "ask",
            &["home"],
            format!("물어보기([[home]]): {question}"),
            String::new(),
        )
    };
    let ops = vec![
        OpRow {
            op: op(
                11,
                1,
                "merge",
                "applied",
                &["coffee", "coffee-taste"],
                text(
                    "dream-op-line",
                    "합치기: [[coffee]] ← [[coffee-taste]] — 둘 다 커피 취향",
                ),
                String::new(),
            ),
            undoable: true,
        },
        OpRow {
            op: op(
                12,
                1,
                "archive",
                "applied",
                &["old-trip"],
                "보관: [[old-trip]] — 끝난 여행 준비".into(),
                String::new(),
            ),
            undoable: false,
        },
        OpRow {
            op: op(
                13,
                1,
                "rewrite",
                "held",
                &["me-schedule"],
                "고쳐 쓰기: [[me-schedule]] — 출근 시간이 바뀜".into(),
                text("dream-op-reason", "사용자 확인: ‘나’ 갈래의 항목이다"),
            ),
            undoable: false,
        },
        OpRow {
            op: ask(
                14,
                1,
                text("dream-ask", "이사한 곳이 판교인가요, 분당인가요?"),
            ),
            undoable: false,
        },
        OpRow {
            op: op(
                15,
                1,
                "retitle",
                "discarded",
                &["drinks"],
                "제목·요약 고치기: [[drinks]] → 음료 취향 — 요약이 본문과 다름".into(),
                "[[drinks]]의 판이 다르다(지금 9). memory_read로 다시 읽고 낸다".into(),
            ),
            undoable: false,
        },
        OpRow {
            op: op(
                16,
                1,
                "split",
                "undone",
                &["work-notes", "work-tools"],
                "나누기: [[work-notes]] → [[work-tools]] — 도구 이야기를 떼어 냄".into(),
                String::new(),
            ),
            undoable: false,
        },
        OpRow {
            op: op(
                17,
                1,
                "archive",
                "dismissed",
                &["gym"],
                "보관: [[gym]] — 석 달째 읽지 않음".into(),
                "본문이 크게 줄어든다(900자 → 120자)".into(),
            ),
            undoable: false,
        },
    ];
    // 확인이 필요한 것: 이 밤의 보류·물어보기와, 보이는 밤보다 오래된 밤의 보류.
    let waiting = vec![
        ops[2].op.clone(),
        ops[3].op.clone(),
        op(
            9,
            40,
            "merge",
            "held",
            &["books", "reading"],
            "합치기: [[books]] ← [[reading]] — 같은 독서 기록".into(),
            "틀에서 묻기: 보관은 묻고 한다".into(),
        ),
    ];
    // 교훈(결정 0079 B3): 상태·만든 이·고정이 한 번씩 보이게.
    let lesson = |id: i64,
                  days: i64,
                  status: &str,
                  origin: &str,
                  body: String,
                  runs: &[&str],
                  words: &[&str]| Lesson {
        id,
        text: body,
        scope: lucia_store::LessonScope {
            runs: runs.iter().map(|s| (*s).to_owned()).collect(),
            words: words.iter().map(|s| (*s).to_owned()).collect(),
        },
        status: status.into(),
        origin: origin.into(),
        pinned: false,
        user_edited: false,
        created_at: now - Duration::days(days),
        updated_at: now - Duration::days(days),
        supported_at: now - Duration::days(days.min(2)),
        applied_at: (status != lesson_status::HYPOTHESIS).then(|| now - Duration::days(days)),
        retired_at: None,
        retire_reason: String::new(),
        negative_count: 0,
        shown_count: 0,
        last_shown_at: None,
        evidence: Vec::new(),
    };
    let evidence = |n: i64, kind: &str, weight: &str, line: String| lucia_store::LessonEvidence {
        key: format!("sample:{n}:{line}"),
        night: night(n),
        kind: kind.into(),
        weight: weight.into(),
        text: line,
    };
    let lessons = vec![
        Lesson {
            pinned: true,
            shown_count: 23,
            last_shown_at: Some(now - Duration::hours(2)),
            evidence: vec![
                evidence(
                    20,
                    "thought_label",
                    "strong",
                    "먼저 건 말에 [필요 없어요]".into(),
                ),
                evidence(
                    9,
                    "thought_label",
                    "strong",
                    "먼저 건 말에 [필요 없어요]".into(),
                ),
                evidence(
                    1,
                    "correction",
                    "medium",
                    text(
                        "lesson-evidence",
                        "택배 접수 알림까지 말하지 말라고 바로잡음",
                    ),
                ),
            ],
            ..lesson(
                1,
                30,
                lesson_status::FIRM,
                "dream",
                text(
                    "lesson-text",
                    "택배 메일은 도착 예정일이 바뀔 때만 말한다. 접수 알림은 조용히 상황판에만 둔다.",
                ),
                &["chat", "think", "briefing"],
                &["택배", "배송"],
            )
        },
        Lesson {
            evidence: vec![evidence(
                4,
                "user",
                "strong",
                "사용자가 관리 화면에서 씀".into(),
            )],
            shown_count: 5,
            last_shown_at: Some(now - Duration::days(1)),
            ..lesson(
                2,
                4,
                lesson_status::APPLIED,
                "user",
                "회의 일정은 시작 30분 전에 한 번만 알린다.".into(),
                &[],
                &[],
            )
        },
        Lesson {
            evidence: vec![evidence(
                1,
                "run_failed",
                "medium",
                "작업 실행이 보고 없이 끝남 2번".into(),
            )],
            ..lesson(
                3,
                1,
                lesson_status::HYPOTHESIS,
                "dream",
                "긴 작업은 시작할 때 무엇을 언제 보고할지 먼저 정해 둔다.".into(),
                &["task"],
                &[],
            )
        },
        Lesson {
            negative_count: 1,
            user_edited: true,
            evidence: vec![evidence(
                6,
                "card_denied",
                "strong",
                "숙고가 올린 카드를 거절".into(),
            )],
            shown_count: 2,
            last_shown_at: Some(now - Duration::days(3)),
            ..lesson(
                4,
                6,
                lesson_status::APPLIED,
                "dream",
                "밤 10시 뒤에는 급하지 않은 제안을 아침 브리핑으로 미룬다.".into(),
                &["ponder", "think"],
                &[],
            )
        },
    ];
    let retired_lessons = vec![
        Lesson {
            retired_at: Some(now - Duration::days(1)),
            retire_reason: format!(
                "근거가 {}일 동안 더 쌓이지 않음",
                crate::lessons::HYPOTHESIS_DAYS
            ),
            ..lesson(
                5,
                16,
                lesson_status::RETIRED,
                "dream",
                text("lesson-retired", "뉴스 요약은 세 줄 안으로 줄인다."),
                &["routine"],
                &["뉴스"],
            )
        },
        Lesson {
            retired_at: Some(now - Duration::days(8)),
            retire_reason: "사용자가 내림".into(),
            ..lesson(
                6,
                20,
                lesson_status::RETIRED,
                "dream",
                "날씨는 비 소식이 있을 때만 말한다.".into(),
                &[],
                &["날씨"],
            )
        },
    ];
    let rev = |id: i64, lesson_id: i64, action: &str, status: &str, body: &str| {
        lucia_store::LessonRevision {
            id,
            lesson_id,
            at: now - Duration::hours(28),
            author: lucia_store::lesson_author::DREAM.into(),
            run_id: Some("evaluate-91ab".into()),
            night: Some(night(1)),
            action: action.into(),
            text: body.into(),
            status: status.into(),
            scope: lucia_store::LessonScope::default(),
            before: None,
        }
    };
    let lesson_revs = vec![
        rev(
            31,
            7,
            "add",
            lesson_status::APPLIED,
            "일정 알림은 장소가 있을 때 길 찾기 시간을 함께 말한다.",
        ),
        rev(
            32,
            3,
            "add",
            lesson_status::HYPOTHESIS,
            "긴 작업은 시작할 때 무엇을 언제 보고할지 먼저 정해 둔다.",
        ),
        rev(
            33,
            1,
            "support",
            lesson_status::FIRM,
            "택배 메일은 도착 예정일이 바뀔 때만 말한다. 접수 알림은 조용히 상황판에만 둔다.",
        ),
        rev(
            34,
            8,
            "revise",
            lesson_status::APPLIED,
            "메일 요약은 보낸 이와 할 일만 적는다.",
        ),
        rev(
            35,
            5,
            "retire",
            lesson_status::RETIRED,
            "뉴스 요약은 세 줄 안으로 줄인다.",
        ),
    ];
    // 제안(결정 0079 B3-나): 종류마다 하나씩 열려 있고, 정해진 것은 결과마다 하나씩.
    let sugg = |id: i64,
                days: i64,
                kind: &str,
                status: &str,
                title: String,
                detail: String,
                by: Option<&str>,
                note: String| DreamSuggestion {
        id,
        night: night(days),
        kind: kind.into(),
        key: format!("sample:{id}"),
        title,
        detail,
        payload: json!({}),
        status: status.into(),
        run_id: matches!(kind, "skill_merge" | "structure").then(|| "evaluate-91ab".to_owned()),
        created_at: now - Duration::days(days) - Duration::hours(5),
        decided_at: by.map(|_| now - Duration::days(days.min(3)) + Duration::hours(4)),
        decided_by: by.map(str::to_owned),
        outcome_note: note,
    };
    let open = suggestion_status::OPEN;
    let suggestions = vec![
        sugg(41, 1, "mute_sender", open, text("dream-sugg-title", "쇼핑몰 광고의 알림을 조용히 할까요?"), text("dream-sugg-detail", "최근 30일 동안 쇼핑몰 광고에서 온 알림·먼저 건 말에 [필요 없어요]가 4번 있었고, 이 보낸 곳의 반응 규칙은 지금 없습니다."), None, String::new()),
        sugg(42, 1, "drop_rule", open, "news@example.com의 반응 규칙을 지울까요?".into(), "\"브리핑에만\" 규칙이 365일 동안 한 번도 맞지 않았습니다.".into(), None, String::new()),
        sugg(43, 1, "revoke_grant", open, "cafe.example.com 위임을 거둘까요?".into(), "90일 넘게 쓰지 않은 사이트 위임입니다(지금까지 3번 씀).".into(), None, String::new()),
        sugg(44, 1, "stalled_goal", open, "목표 \"운동 습관 만들기\"를 닫을까요?".into(), "14일 동안 진행 기록이 없는 목표입니다. 계속할 것이면 넘기고, 끝났거나 그만둘 것이면 진행합니다.".into(), None, String::new()),
        sugg(45, 2, "stop_routine", open, "멈춘 루틴 \"주간 장보기 목록\"를 지울까요?".into(), "30일 넘게 멈춰 있는 루틴입니다. 다시 쓸 것이면 넘기고 관리 페이지 \"루틴\"에서 켭니다.".into(), None, String::new()),
        sugg(46, 2, "stop_watch", open, "멈춘 감시 \"동아리 공지\"를 지울까요?".into(), "7일 넘게 멈춰 있는 감시입니다. 다시 쓸 것이면 넘기고 관리 페이지 \"감시\"에서 다시 켭니다.".into(), None, String::new()),
        sugg(47, 1, "skill_merge", open, "스킬 price-check와(과) shop-lowest를 합칠까요?".into(), "둘 다 쇼핑몰에서 최저가를 찾는 절차이고 쓰는 도구가 같다.".into(), None, String::new()),
        sugg(48, 1, "structure", open, text("dream-sugg-structure", "브리핑이 같은 일정을 두 번 말한다"), "일정과 상황판에 같은 일이 따로 들어와 브리핑이 두 번 말한다. 교훈으로는 막히지 않고 브리핑 재료를 묶는 코드가 필요하다.".into(), None, String::new()),
        // 결정 0079 B4: 틀 넓히기, 깨우는 문턱 조정, 맡은 구역 제안.
        sugg(49, 1, "widen_bounds", open, "캘린더 지우기: 다섯 번 연달아 승인했습니다. 앞으로 알아서 할까요?".into(), "최근 30일 동안 ‘캘린더 지우기’ 묻기 카드를 다섯 번 연달아 [이번만]으로 승인했고 그사이 거절이 없었습니다. 지금 틀에서 이 항목은 묻기입니다.".into(), None, String::new()),
        sugg(50, 1, "gate_threshold", open, "깨우는 문턱을 3.5에서 3.2로 바꿀까요?".into(), text("dream-sugg-gate", "라벨 34개 가운데 어긋남 9 → 5. 문턱 3.5 → 3.2. 라벨 단 문지기 판정을 새 값으로 다시 계산한 결과입니다."), None, String::new()),
        sugg(51, 1, "zone", open, "주간 장보기 목록 정리를 맡은 구역으로 둘까요?".into(), "지난 3주 동안 같은 장보기 목록 정리를 네 번 시키셨습니다. 관리 화면 자율 → 맡은 구역에서 만들 수 있습니다.".into(), None, String::new()),
    ];
    let suggestions_decided = vec![
        sugg(
            31,
            3,
            "stalled_goal",
            suggestion_status::DONE,
            "목표 \"영어 단어장\"를 닫을까요?".into(),
            String::new(),
            Some("card"),
            text("dream-sugg-outcome", "목표 \"영어 단어장\"를 닫았다"),
        ),
        sugg(
            32,
            4,
            "revoke_grant",
            suggestion_status::DONE,
            "shop.example.com 위임을 거둘까요?".into(),
            String::new(),
            Some("admin"),
            "이미 달라져 하지 않았다: 위임을 이미 거뒀다".into(),
        ),
        sugg(
            33,
            5,
            "stop_watch",
            suggestion_status::SKIPPED,
            "멈춘 감시 \"학과 공지\"를 지울까요?".into(),
            String::new(),
            Some("admin"),
            "그대로 둠".into(),
        ),
        sugg(
            34,
            20,
            "mute_sender",
            suggestion_status::EXPIRED,
            "뉴스레터의 알림을 조용히 할까요?".into(),
            String::new(),
            Some("daemon"),
            "기한 안에 정하지 않음".into(),
        ),
        sugg(
            35,
            6,
            "structure",
            suggestion_status::DONE,
            "생각 틱이 같은 말을 되풀이한다".into(),
            String::new(),
            Some("admin"),
            "확인함".into(),
        ),
    ];
    Data {
        tz,
        settings,
        dreams,
        ops,
        waiting,
        lessons,
        retired_lessons,
        lesson_revs,
        suggestions,
        suggestions_decided,
        undoable_nights: BTreeSet::from([night(1)]),
        last_dream: Some(LastRun {
            at: now - Duration::hours(5),
            ok: true,
            text: text("dream-last", "정리 41줄, 돌아볼 것 3건"),
        }),
        first_backup: Some(text(
            "dream-backup",
            "/data/backup/lucia.before-cleanup.sqlite",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extra_carries_settings_nights_and_the_latest_review() {
        let now: DateTime<Utc> = "2026-12-02T23:30:00Z".parse().unwrap();
        let d = sample(now, chrono_tz::Asia::Seoul, false, false);
        let x = extra(&d);
        assert_eq!(x["view"], "dreams");
        assert_eq!(x["enabled"], true);
        assert_eq!(x["schedule"], "매일 04:30");
        let kept = x["kept"].as_array().unwrap();
        assert_eq!(kept.len(), dream::KEPT.len());
        assert_eq!(kept[0]["name"], "days_activity");
        assert_eq!(kept[2]["days"], 0, "지우지 않음");
        assert_eq!(kept[2]["default"], 90);
        let nights = x["nights"].as_array().unwrap();
        assert_eq!(nights.len(), 4);
        assert_eq!(nights[0]["ok"], true);
        assert_eq!(nights[0]["removed_total"], 41);
        assert_eq!(nights[0]["took"], "3초");
        assert_eq!(nights[0]["review_count"], 3);
        // B2: 단계는 도는 순서대로 이름표와 결과(미룸·건너뜀)를 싣는다.
        let labels: Vec<&str> = nights[0]["stages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["label"].as_str().unwrap())
            .collect();
        assert_eq!(
            labels,
            [
                "준비",
                "청소",
                "돌아볼 것",
                "되새김",
                "통합",
                "평가",
                "내일 준비",
                "마무리"
            ]
        );
        assert_eq!(nights[0]["stages"][3]["state"], "deferred");
        assert_eq!(nights[0]["stages"][3]["state_label"], "미룸");
        assert_eq!(nights[0]["stages"][3]["ok"], true, "미룸은 실패가 아니다");
        assert_eq!(nights[0]["pending"], true);
        assert!(
            nights[0]["pending_label"]
                .as_str()
                .unwrap()
                .contains("18:00")
        );
        assert_eq!(nights[0]["tone"], json!(Tone::Warn));
        assert_eq!(nights[1]["ok"], true);
        assert_eq!(nights[1]["cost"], "$0.42");
        assert_eq!(nights[1]["took"], "48초", "일한 시간(duration_ms)으로 잰다");
        assert_eq!(nights[1]["pending"], false);
        assert_eq!(nights[1]["pending_label"], "");
        assert_eq!(nights[1]["stages"][4]["state_label"], "함");
        // 통합의 연산(B2-나): 그 밤에 낸 순서대로, 되돌릴 수 있는 것만 undoable.
        let ops = nights[1]["ops"].as_array().unwrap();
        assert_eq!(ops.len(), 7);
        assert_eq!(ops[0]["id"], 11);
        assert_eq!(ops[0]["kind_label"], "합치기");
        assert_eq!(ops[0]["status_label"], "적용함");
        assert_eq!(ops[0]["undoable"], true);
        assert_eq!(ops[0]["undo_action"], "/dreams/ops/11/undo");
        assert_eq!(ops[0]["items"][1]["href"], "/memory/coffee-taste");
        assert_eq!(ops[1]["undoable"], false);
        assert_eq!(ops[3]["status_label"], "물어볼 것");
        assert_eq!(ops[6]["status_label"], "사용자가 버림");
        assert!(ops[5]["decided"].is_string(), "되돌린 때");
        assert!(ops[0]["decided"].is_null());
        assert_eq!(
            nights[1]["ops_summary"],
            "적용함 2 · 되돌림 1 · 확인 기다림 1 · 물어볼 것 1 · 사용자가 버림 1 · 버림 1"
        );
        assert_eq!(nights[1]["can_undo"], true);
        assert_eq!(
            nights[1]["undo_action"],
            format!("/dreams/{}/undo", nights[1]["night"].as_str().unwrap())
        );
        assert_eq!(nights[0]["can_undo"], false);
        assert!(nights[0]["ops"].as_array().unwrap().is_empty());
        assert_eq!(nights[0]["ops_summary"], "");
        // 확인이 필요한 것: 보류는 [적용]·[버리기], 물어보기는 질문과 [닫기]만.
        let waiting = x["waiting"].as_array().unwrap();
        assert_eq!(waiting.len(), 3);
        assert_eq!(waiting[0]["status"], "held");
        assert_eq!(waiting[0]["apply_action"], "/dreams/ops/13/apply");
        assert_eq!(waiting[0]["dismiss_action"], "/dreams/ops/13/dismiss");
        assert_eq!(waiting[0]["dismiss_label"], "버리기");
        assert!(waiting[0]["question"].is_null());
        assert_eq!(
            waiting[1]["question"],
            "이사한 곳이 판교인가요, 분당인가요?"
        );
        assert!(waiting[1]["apply_action"].is_null());
        assert_eq!(waiting[1]["dismiss_label"], "닫기");
        assert_eq!(waiting[2]["id"], 9, "보이는 밤보다 오래된 보류도");
        assert!(x["waiting_note"].as_str().unwrap().contains("[적용]"));
        assert!(x["undo_note"].as_str().unwrap().contains("기준점"));
        assert_eq!(nights[2]["ok"], false, "단계 하나가 실패한 밤");
        assert_eq!(
            nights[2]["took"], "1분 35초",
            "B1의 밤은 끝난 때 − 시작한 때"
        );
        assert_eq!(nights[2]["stages"][0]["label"], "청소");
        assert_eq!(nights[2]["stages"][0]["state"], "failed");
        assert_eq!(nights[2]["cost"], "$0.00");
        assert_eq!(nights[3]["ok"], false, "끝나지 않은 밤");
        assert_eq!(nights[3]["took"], "끝나지 않음");
        // 설정의 새 칸.
        assert_eq!(x["reflect"], true);
        assert_eq!(x["consolidate"], true);
        assert_eq!(x["night_usd"], 2.0);
        assert_eq!(x["max_ops"], dream::MAX_OPS);
        assert_eq!(x["model"], "sonnet");
        assert_eq!(x["model_label"], "sonnet");
        assert_eq!(x["limits"]["night_usd"], json!([0.2, 10.0]));
        assert_eq!(x["limits"]["max_ops"], json!([1, 30]));
        // 결정 0079 B4: 내일 준비·꿈 끝의 압축이 더해져 일곱.
        assert_eq!(x["model_rules"].as_array().unwrap().len(), 7);
        // 자기 평가와 교훈(결정 0079 B3).
        assert_eq!(x["evaluate"], true);
        let lessons = x["lessons"].as_array().unwrap();
        assert_eq!(lessons.len(), 4);
        assert_eq!(lessons[0]["status_label"], "굳음");
        assert_eq!(lessons[0]["pinned"], true);
        assert_eq!(lessons[0]["pin_action"], "/dreams/lessons/1/unpin");
        assert_eq!(lessons[0]["pin_label"], "고정 풀기");
        assert_eq!(
            lessons[0]["scope_label"],
            "대화·생각(하기·말하기)·브리핑 · 낱말: 택배, 배송"
        );
        assert_eq!(lessons[0]["words_value"], "택배, 배송");
        assert_eq!(lessons[0]["evidence_count"], 3);
        assert!(lessons[0]["locked_note"].as_str().unwrap().contains("고정"));
        assert_eq!(lessons[1]["origin_label"], "사용자");
        assert_eq!(lessons[1]["scope_label"], "모든 실행");
        assert_eq!(lessons[1]["pin_action"], "/dreams/lessons/2/pin");
        assert_eq!(lessons[2]["status_label"], "가설");
        assert_eq!(lessons[2]["shown_label"], "아직 실리지 않음");
        assert_eq!(lessons[2]["locked_note"], "");
        assert_eq!(lessons[3]["edit_action"], "/dreams/lessons/4/edit");
        assert_eq!(lessons[3]["retire_action"], "/dreams/lessons/4/retire");
        let retired = x["lessons_retired"].as_array().unwrap();
        assert_eq!(retired.len(), 2);
        assert_eq!(retired[0]["restore_action"], "/dreams/lessons/5/restore");
        assert_eq!(x["lesson_add_action"], "/dreams/lessons/add");
        assert_eq!(x["lesson_runs"].as_array().unwrap().len(), 7);
        assert_eq!(x["lesson_runs"][0]["name"], "run_chat");
        assert_eq!(x["lesson_limits"]["text"], 200);
        assert_eq!(nights[1]["stages"][5]["label"], "평가");
        assert_eq!(
            nights[1]["lessons_line"],
            "새 교훈 2(적용 1·가설 1) · 고침 1 · 내림 1"
        );
        assert_eq!(nights[1]["lesson_changes"].as_array().unwrap().len(), 5);
        assert_eq!(nights[1]["corrections"].as_array().unwrap().len(), 2);
        assert_eq!(nights[0]["lessons_line"], "");
        let review = x["review"].as_array().unwrap();
        assert_eq!(review.len(), 3);
        assert_eq!(review[0]["kind"], "오래 읽지 않은 기억");
        assert_eq!(review[0]["href"], "/memory/old-trip");
        assert_eq!(review[1]["href"], "/work");
        assert_eq!(review[2]["href"], "/skills/weekly-report");
        // 꿈을 꾼 적이 없으면 비어 있다.
        let fresh = extra(&sample(now, chrono_tz::Asia::Seoul, false, true));
        assert!(fresh["nights"].as_array().unwrap().is_empty());
        assert!(fresh["review_night"].is_null());
        assert!(fresh["last_dream"].is_null());
    }

    fn form(days: &str, keep: &str) -> SettingsForm {
        SettingsForm {
            csrf: String::new(),
            enabled: Some("on".into()),
            cleanup: None,
            days_activity: days.into(),
            days_run_tools: "90".into(),
            days_signals: "0".into(),
            days_notices: "90".into(),
            days_closed: "180".into(),
            days_revisions: "180".into(),
            days_skill_uses: "180".into(),
            keep_revisions: keep.into(),
            model_stages: None,
            reflect: None,
            consolidate: None,
            night_usd: None,
            max_ops: None,
            model: None,
            evaluate_stage: None,
            evaluate: None,
            tomorrow_stage: None,
            tomorrow: None,
            compact_stage: None,
            compact: None,
        }
    }

    /// 결정 0079 B4: 내일 준비·꿈 끝의 압축 스위치는 저마다의 숨은 칸이 올 때만 본다(옛 폼은 지금 값을 지킨다).
    #[test]
    fn the_tomorrow_and_compact_switches_change_only_with_their_hidden_fields() {
        let current = Settings::default();
        assert!(current.tomorrow && current.compact);
        let kept = settings_from(&form("365", "20"), &current).unwrap();
        assert!(kept.tomorrow && kept.compact);
        let off = SettingsForm {
            tomorrow_stage: Some("1".into()),
            compact_stage: Some("1".into()),
            evaluate_stage: Some("1".into()),
            evaluate: Some("on".into()),
            ..form("365", "20")
        };
        let next = settings_from(&off, &current).unwrap();
        assert!(!next.tomorrow && !next.compact && next.evaluate);
        let on = SettingsForm {
            tomorrow: Some("on".into()),
            compact: Some("on".into()),
            ..off
        };
        let next = settings_from(&on, &next).unwrap();
        assert!(next.tomorrow && next.compact);
        let store = Store::open_in_memory().unwrap();
        assert!(
            dream::save(
                &store,
                &Settings {
                    tomorrow: false,
                    ..next
                },
                Utc::now()
            )
            .unwrap()
        );
        assert!(!dream::load(&store).tomorrow);
        // 화면 자료: 스위치·설명·단계 설명 여덟.
        let x = extra(&sample(Utc::now(), chrono_tz::Asia::Seoul, false, true));
        assert_eq!(x["tomorrow"], true);
        assert_eq!(x["compact"], true);
        assert!(x["tomorrow_note"].as_str().unwrap().contains("로그인 점검"));
        assert!(x["compact_note"].as_str().unwrap().contains("compact"));
        let stages = x["stage_rules"].as_array().unwrap();
        assert_eq!(stages.len(), 8);
        assert_eq!(stages[6]["key"], "tomorrow");
        assert_eq!(stages[6]["label"], "내일 준비");
        let rules = x["suggestion_rules"].as_array().unwrap();
        assert_eq!(rules.len(), crate::suggestions::kind::ALL.len());
        assert!(rules.iter().any(|r| r[0] == "깨우는 문턱 조정"));
        assert!(rules.iter().any(|r| r[0] == "틀 넓히기"));
        assert!(rules.iter().any(|r| r[0] == "맡은 구역 제안"));
    }

    #[test]
    fn the_form_is_checked_before_it_is_saved() {
        let current = Settings::default();
        let ok = settings_from(&form("365", "20"), &current).unwrap();
        assert!(ok.enabled && !ok.cleanup);
        assert_eq!(ok.days_of("activity"), 365);
        assert_eq!(ok.days_of("signals"), 0);
        assert!(
            settings_from(&form("7", "20"), &current).is_err(),
            "기한이 너무 짧다"
        );
        assert!(settings_from(&form("x", "20"), &current).is_err());
        assert!(settings_from(&form("365", "많이"), &current).is_err());
        // 남길 판 수의 범위는 저장할 때 본다.
        let store = Store::open_in_memory().unwrap();
        let low = settings_from(&form("365", "1"), &current).unwrap();
        assert!(dream::save(&store, &low, Utc::now()).is_err());
    }

    /// 결정 0079 B3-가: 자기 평가 스위치는 숨은 칸 `evaluate_stage`가 올 때만 본다. `model_stages`만 보내는 폼(B2의 화면)은
    /// 평가를 끄지 않는다.
    #[test]
    fn the_evaluate_switch_changes_only_with_its_own_hidden_field() {
        let current = Settings::default();
        assert!(current.evaluate);
        let b2 = SettingsForm {
            model_stages: Some("1".into()),
            reflect: Some("on".into()),
            consolidate: Some("on".into()),
            ..form("365", "20")
        };
        assert!(settings_from(&b2, &current).unwrap().evaluate);
        assert!(
            settings_from(&form("365", "20"), &current)
                .unwrap()
                .evaluate
        );
        let off = SettingsForm {
            evaluate_stage: Some("1".into()),
            ..b2
        };
        assert!(!settings_from(&off, &current).unwrap().evaluate);
        let on = SettingsForm {
            evaluate: Some("on".into()),
            ..off
        };
        let off_now = Settings {
            evaluate: false,
            ..Settings::default()
        };
        assert!(settings_from(&on, &off_now).unwrap().evaluate);
        assert!(
            !settings_from(&form("365", "20"), &off_now)
                .unwrap()
                .evaluate
        );
    }

    /// 결정 0079 B2: 지금 화면의 폼은 새 칸을 보내지 않는다. 그때는 되새김·통합·밤 예산·연산 상한·모델을 지금 값 그대로
    /// 둔다. 새 폼(숨은 칸 `model_stages`)이면 오지 않은 체크 칸을 끈 것으로 본다.
    #[test]
    fn the_old_form_keeps_the_new_fields_and_the_new_form_sets_them() {
        let current = Settings {
            reflect: false,
            consolidate: true,
            night_usd: 0.8,
            max_ops: 4,
            model: "haiku".into(),
            ..Settings::default()
        };
        let kept = settings_from(&form("365", "20"), &current).unwrap();
        assert!(!kept.reflect && kept.consolidate);
        assert_eq!(kept.night_usd, 0.8);
        assert_eq!(kept.max_ops, 4);
        assert_eq!(kept.model, "haiku");
        let new = SettingsForm {
            model_stages: Some("1".into()),
            reflect: Some("on".into()),
            consolidate: None,
            night_usd: Some(" 2.5 ".into()),
            max_ops: Some("12".into()),
            model: Some("".into()),
            ..form("365", "20")
        };
        let set = settings_from(&new, &current).unwrap();
        assert!(set.reflect && !set.consolidate);
        assert_eq!(set.night_usd, 2.5);
        assert_eq!(set.max_ops, 12);
        assert_eq!(set.model, "", "비우면 주 모델");
        for bad in [
            SettingsForm {
                night_usd: Some("0.1".into()),
                ..form("365", "20")
            },
            SettingsForm {
                night_usd: Some("많이".into()),
                ..form("365", "20")
            },
            SettingsForm {
                max_ops: Some("31".into()),
                ..form("365", "20")
            },
            SettingsForm {
                model: Some("모델 이름".into()),
                ..form("365", "20")
            },
        ] {
            assert!(settings_from(&bad, &current).is_err());
        }
        // 깨진 설정 위에 저장하면 깨짐을 푼다.
        let broken = Settings {
            cleanup: false,
            broken: true,
            ..Settings::default()
        };
        assert!(!settings_from(&form("365", "20"), &broken).unwrap().broken);
    }
}
