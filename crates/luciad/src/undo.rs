//! 자율 장부 줄 되돌리기(결정 0078 A2). "하고 알림" 카드의 [되돌리기]와 관리 화면 "자율"의 장부가 같은 길을 쓴다.
//!
//! 장부 줄의 `undo` 자료(쓰는 자리가 적는다)대로 직전 상태로 돌린다. 그 뒤에 사람이나 다른 실행이 다시 고친 것은
//! 덮어쓰지 않는다(그때는 되돌리지 않고 까닭을 돌려준다). 되돌리는 동작 자체는 사람이 시킨 일이라 장부에 적지 않고,
//! 활동 기록(`autonomy_undo`)에만 남긴다.

use std::sync::{Arc, Mutex};

use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use lucia_store::{MemoryAction, MemoryAuthor, Store};
use serde_json::{Value, json};

/// 저장소 밖의 손잡이(캘린더, 앱에 알리는 책상 메모, 작업 멈추기). 없으면 그 줄은 되돌리지 못한다(작업은 상태만
/// 바꾼다).
#[derive(Clone, Default)]
pub struct Handles {
    pub calendar: Option<Arc<dyn crate::calendar::CalendarExec>>,
    pub notes: Option<Arc<crate::notes::Notes>>,
    /// 스스로 만든 작업을 되돌릴 때 도는 실행을 멈추라고 엔진에 알린다(결정 0078 A2-다).
    pub tasks: Option<crate::tasks::TaskStops>,
}

/// 그 뒤에 다시 고쳐진 것.
const LATER: &str = "그 뒤에 다시 고쳐져 자동으로 되돌리지 않았다";

fn lock(store: &Arc<Mutex<Store>>) -> Result<std::sync::MutexGuard<'_, Store>, String> {
    store.lock().map_err(|_| "저장소를 쓸 수 없다".to_owned())
}

fn text<'a>(data: &'a Value, key: &str) -> Result<&'a str, String> {
    data[key]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("되돌릴 자료에 {key}이(가) 없다"))
}

fn time(v: &Value) -> Option<DateTime<Utc>> {
    serde_json::from_value(v.clone()).ok()
}

/// 장부 줄 하나를 되돌린다(`by`: 어디서, 예 "카드", "관리 화면"). 성공하면 한 일을 글로.
pub async fn undo(
    store: &Arc<Mutex<Store>>,
    tz: Tz,
    handles: &Handles,
    id: i64,
    by: &str,
) -> Result<String, String> {
    let row = lock(store)?
        .autonomy_action(id)
        .map_err(|e| e.to_string())?
        .ok_or("그런 장부 줄이 없다")?;
    if row.undone_at.is_some() {
        return Err("이미 되돌린 줄이다".into());
    }
    let data: Value = row
        .undo
        .as_deref()
        .and_then(|u| serde_json::from_str(u).ok())
        .ok_or("되돌릴 자료가 없는 줄이다")?;
    let reason = format!("자율 장부 되돌림(#{id})");
    let now = Utc::now();
    let op = data["op"].as_str().unwrap_or("");
    // 저장소 잠금을 쥔 채 기다리지 않는다(캘린더는 바깥 호출, 책상 메모는 스스로 잠근다).
    let done = match data["kind"].as_str().unwrap_or("") {
        "calendar" => calendar(handles, op, &data).await?,
        "note" => note(store, handles, op, &data)?,
        "task" => {
            let s = lock(store)?;
            task(&s, handles, op, &data, &reason, now)?
        }
        kind => {
            let mut s = lock(store)?;
            local(&mut s, tz, kind, op, &data, &reason, now)?
        }
    };
    let s = lock(store)?;
    let _ = s.mark_autonomy_undone(id, by, now);
    let _ = s.add_activity(
        "autonomy_undo",
        &crate::mask::global().mask(&format!(
            "장부 #{id} 되돌림({by}): {} → {done}",
            row.summary
        )),
        None,
        now,
    );
    // 사람의 되돌림이면 그 항목을 세고, 정한 수에 닿았으면 한 단계 좁혀 한 번 알린다(결정 0078 A4).
    if let Some(n) = crate::bounds::narrow::after_undo(&s, &row, by, now) {
        crate::bounds::narrow::alert(&s, &n, now);
        return Ok(format!("{done} {}", n.short));
    }
    Ok(done)
}

/// 스스로 만든 작업(결정 0078 A2-다): 끝나지 않았으면 취소하고 도는 실행을 멈추라고 알린다. 이미 끝난 작업은
/// 되돌리지 않는다(한 일은 남는다).
fn task(
    store: &Store,
    handles: &Handles,
    op: &str,
    data: &Value,
    reason: &str,
    now: DateTime<Utc>,
) -> Result<String, String> {
    if op != "start" {
        return Err(format!("모르는 작업 되돌리기({op})"));
    }
    let id = text(data, "id")?;
    let current = store
        .task(id)
        .map_err(|e| e.to_string())?
        .ok_or("그 작업이 없다")?;
    if current.status.is_final() {
        return Err("이미 끝난 작업이다".into());
    }
    if crate::tasks::cancel(store, handles.tasks.as_ref(), id, reason, now)? {
        Ok(format!("작업 {id}을 취소했다"))
    } else {
        Err("이미 끝난 작업이다".into())
    }
}

/// 저장소 안에서 끝나는 것.
fn local(
    store: &mut Store,
    tz: Tz,
    kind: &str,
    op: &str,
    data: &Value,
    reason: &str,
    now: DateTime<Utc>,
) -> Result<String, String> {
    let err = |e: lucia_store::StoreError| e.to_string();
    match (kind, op) {
        ("memory", _) => {
            let slug = text(data, "slug")?;
            let revision = data["revision"].as_i64().ok_or("개정 번호가 없다")?;
            let current = store
                .memory(slug)
                .map_err(err)?
                .ok_or("그 기억 항목이 없다(지워졌다)")?;
            if current.revision != revision {
                return Err(format!("{LATER}. 기억 화면에서 개정을 골라 되돌린다"));
            }
            if data["created"].as_bool() == Some(true) {
                // 새로 만든 것은 지우지 않고 보관함으로 옮긴다.
                return match store
                    .set_memory_archived(slug, true, MemoryAuthor::User, None, reason, now)
                    .map_err(err)?
                {
                    Some(_) => Ok(format!("기억 [[{slug}]]을 보관함으로 옮겼다")),
                    None => Err("이미 보관함에 있다".into()),
                };
            }
            // 보관함에 있던 항목을 고친 쓰기면 보관 상태도 돌려야 한다(쓰기가 다시 쓰는 항목으로 만들었다).
            let was_archived = data["was_archived"].as_bool() == Some(true);
            let prev = store
                .memory_history(slug, 100)
                .map_err(err)?
                .into_iter()
                .find(|r| r.id < revision && r.action == MemoryAction::Write)
                .ok_or("앞 개정이 없다")?;
            store
                .write_memory(
                    &lucia_store::MemoryWrite {
                        slug,
                        section: prev.section,
                        title: &prev.title,
                        summary: &prev.summary,
                        body: &prev.body,
                    },
                    Some(current.revision),
                    MemoryAuthor::User,
                    None,
                    reason,
                    now,
                )
                .map_err(err)?;
            if was_archived {
                store
                    .set_memory_archived(slug, true, MemoryAuthor::User, None, reason, now)
                    .map_err(err)?;
            }
            Ok(format!(
                "기억 [[{slug}]]을 개정 {}의 내용으로 되돌렸다{}",
                prev.id,
                if was_archived {
                    "(보관함에 다시 넣었다)"
                } else {
                    ""
                }
            ))
        }
        ("memory_archive", _) => {
            let slug = text(data, "slug")?;
            let archived = data["archived"].as_bool().ok_or("보관 여부가 없다")?;
            let current = store
                .memory(slug)
                .map_err(err)?
                .ok_or("그 기억 항목이 없다(지워졌다)")?;
            if data["revision"].as_i64() != Some(current.revision) {
                return Err(format!("{LATER}. 기억 화면에서 보관함을 고른다"));
            }
            match store
                .set_memory_archived(slug, !archived, MemoryAuthor::User, None, reason, now)
                .map_err(err)?
            {
                Some(_) if archived => Ok(format!("기억 [[{slug}]]을 보관함에서 되살렸다")),
                Some(_) => Ok(format!("기억 [[{slug}]]을 다시 보관함으로 옮겼다")),
                None => Err("이미 그 상태다".into()),
            }
        }
        ("file", "create") => {
            let id = text(data, "id")?;
            store.file(id).map_err(err)?.ok_or("그 파일이 없다")?;
            if store
                .kept_files()
                .map_err(err)?
                .iter()
                .any(|k| k.file.id == id)
            {
                return Err("그 뒤에 보관함에 넣어 자동으로 지우지 않았다".into());
            }
            // 바로 지운 것으로 보이게 하고(파일 읽기가 없는 것으로 본다), 정리가 실제로 지운다.
            store.set_file_expiry(id, now).map_err(err)?;
            Ok(format!("파일 {id}을 지웠다"))
        }
        ("file", "keep") => {
            let id = text(data, "id")?;
            match data["before"].as_object() {
                Some(b) => {
                    let title = b.get("title").and_then(Value::as_str).unwrap_or("");
                    let note = b.get("note").and_then(Value::as_str).unwrap_or("");
                    if !store.keep_file(id, title, note, now).map_err(err)? {
                        return Err("그 파일이 없다(이미 지워졌다)".into());
                    }
                    Ok(format!("보관함의 파일 {id}을 앞 이름·설명으로 되돌렸다"))
                }
                None => {
                    if !store.unkeep_file(id).map_err(err)? {
                        return Err("이미 보관함에 없다".into());
                    }
                    Ok(format!("파일 {id}을 보관함에서 뺐다"))
                }
            }
        }
        ("file", "unkeep") => {
            let id = text(data, "id")?;
            let b = &data["before"];
            let kept = store
                .keep_file(
                    id,
                    b["title"].as_str().unwrap_or(""),
                    b["note"].as_str().unwrap_or(""),
                    now,
                )
                .map_err(err)?;
            if kept {
                Ok(format!("파일 {id}을 다시 보관함에 넣었다"))
            } else {
                Err("그 파일이 없다(이미 지워졌다)".into())
            }
        }
        ("situation", "add") => {
            let id = text(data, "id")?;
            crate::situation::resolve(store, id, now)
                .map(|item| format!("상황판에서 닫았다: {}", item.summary))
        }
        ("situation", "update") => {
            let id = text(data, "id")?;
            let current = store
                .situation_item(id)
                .map_err(err)?
                .filter(|i| i.status == "open")
                .ok_or("열린 상황판 항목이 아니다")?;
            if time(&data["updated_at"]) != Some(current.updated_at) {
                return Err(LATER.into());
            }
            let b = &data["before"];
            let links: Vec<String> = b["links"]
                .as_array()
                .map(|l| {
                    l.iter()
                        .filter_map(|x| x.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            store
                .edit_situation(
                    id,
                    &lucia_store::SituationEdit {
                        summary: b["summary"].as_str(),
                        expires_at: Some(time(&b["expires_at"])),
                        links: Some(&links),
                        ..Default::default()
                    },
                    now,
                )
                .map_err(err)?;
            Ok(format!("상황판 항목 {id}을 앞 내용으로 되돌렸다"))
        }
        ("agenda", "add") => {
            let id = text(data, "id")?;
            let current = store
                .agenda_item(id)
                .map_err(err)?
                .ok_or("그 의제가 없다(이미 지워졌다)")?;
            if !current.is_open() {
                return Err("이미 닫힌 의제다".into());
            }
            if time(&data["updated_at"]) != Some(current.updated_at) {
                return Err(LATER.into());
            }
            store
                .agenda_update(
                    id,
                    &lucia_store::AgendaPatch {
                        status: Some("dropped"),
                        ..Default::default()
                    },
                    now,
                )
                .map_err(err)?;
            Ok(format!("의제 {id}을 접었다: {}", current.title))
        }
        ("agenda", "update") => {
            let id = text(data, "id")?;
            let current = store
                .agenda_item(id)
                .map_err(err)?
                .ok_or("그 의제가 없다(이미 지워졌다)")?;
            if time(&data["updated_at"]) != Some(current.updated_at) {
                return Err(LATER.into());
            }
            let b = &data["before"];
            let status = b["status"]
                .as_str()
                .filter(|s| lucia_store::AGENDA_STATUSES.contains(s))
                .ok_or("되돌릴 자료에 상태가 없다")?;
            let links: Vec<String> = b["links"]
                .as_array()
                .map(|l| {
                    l.iter()
                        .filter_map(|x| x.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            let wake = if b["wake"].is_array() {
                b["wake"].clone()
            } else {
                json!([])
            };
            // 외부 글 출처 표시는 그대로 둔다(되돌려도 깨끗해지지 않는다).
            store
                .agenda_update(
                    id,
                    &lucia_store::AgendaPatch {
                        title: b["title"].as_str(),
                        why: b["why"].as_str(),
                        next_step: b["next_step"].as_str(),
                        status: Some(status),
                        review_at: Some(time(&b["review_at"])),
                        // 깨울 조건이 그대로면 넘기지 않는다: 넘기면 이미 깨운 조건이 다시 걸린다(결정 0078 A2-라).
                        wake: (wake != current.wake).then_some(&wake),
                        links: Some(&links),
                        note: b["note"].as_str(),
                        tainted: None,
                    },
                    now,
                )
                .map_err(err)?;
            Ok(format!("의제 {id}을 앞 내용으로 되돌렸다"))
        }
        ("followup", "create") => {
            let id = text(data, "id")?;
            if store
                .close_followup(id, lucia_store::FollowupStatus::Cancelled, reason, now)
                .map_err(err)?
            {
                Ok(format!("후속 조치 {id}을 취소했다"))
            } else {
                Err("이미 닫힌 후속 조치다".into())
            }
        }
        ("nudge", "create") => {
            let id = text(data, "id")?;
            if store.close_nudge(id, "dropped", now).map_err(err)? {
                Ok(format!("마감 챙기기 {id}을 내려놓았다"))
            } else {
                Err("이미 닫힌 마감이다".into())
            }
        }
        ("goal", "create") => {
            let id = text(data, "id")?;
            crate::goals::close(store, id, lucia_store::GoalStatus::Abandoned, reason, now)
                .map(|t| format!("목표 {id}을 닫았다: {t}"))
        }
        ("goal", "update") => {
            let id = text(data, "id")?;
            let g = store
                .goal(id)
                .map_err(err)?
                .filter(|g| g.status.open())
                .ok_or("열린 목표가 아니다")?;
            if time(&data["updated_at"]) != Some(g.updated_at) {
                return Err(LATER.into());
            }
            let b = &data["before"];
            // 앞 점검 시각이 이미 지났으면(그 점검은 벌써 돌았다) 돌려놓지 않고 지금 걸린 때를 둔다:
            // 지난 시각으로 돌리면 목표와 스케줄이 서로 다른 때를 가리키고, 다시 걸면 한 점검이 또 돈다.
            let next = time(&b["next_review_at"]).filter(|t| *t > now);
            store
                .update_goal(
                    id,
                    b["title"].as_str(),
                    b["success"].as_str(),
                    Some(time(&b["deadline"])),
                    b["interests"].as_str(),
                    b["review_every_hours"].as_i64(),
                    next,
                    now,
                )
                .map_err(err)?;
            if let Some(s) = b["status"]
                .as_str()
                .and_then(lucia_store::GoalStatus::parse)
                && s.open()
                && s != g.status
            {
                store.set_goal_status(id, s, now).map_err(err)?;
            }
            if let Some(at) = next {
                let _ = crate::goals::arm(store, id, at);
            }
            Ok(format!("목표 {id}을 앞 상태로 되돌렸다"))
        }
        ("routine", "create") => {
            let id = text(data, "id")?;
            let _ = crate::routines::disarm(store, id);
            if store.delete_routine(id).map_err(err)? {
                Ok(format!("루틴 {id}을 지웠다"))
            } else {
                Err("그 루틴이 없다(이미 지워졌다)".into())
            }
        }
        ("routine", "update") => {
            let id = text(data, "id")?;
            let mut r = store
                .routine(id)
                .map_err(err)?
                .ok_or("그 루틴이 없다(지워졌다)")?;
            if time(&data["updated_at"]) != Some(r.updated_at) {
                return Err(LATER.into());
            }
            let b = &data["before"];
            restore_routine(&mut r, b)?;
            store.update_routine(&r, now).map_err(err)?;
            let status = routine_status(b)?;
            store.set_routine_status(id, status, now).map_err(err)?;
            r.status = status;
            r.next_at = None;
            rearm(store, &r, now, tz);
            Ok(format!("루틴 {id}을 앞 상태로 되돌렸다"))
        }
        ("routine", "delete") => {
            let id = text(data, "id")?;
            if store.routine(id).map_err(err)?.is_some() {
                return Err("같은 ID의 루틴이 이미 있다".into());
            }
            let b = &data["before"];
            let trigger = lucia_store::Trigger::parse(
                b["trigger_kind"].as_str().unwrap_or(""),
                b["trigger_spec"].as_str().unwrap_or(""),
            )
            .ok_or("루틴의 언제를 읽지 못했다")?;
            let tools: Vec<String> = serde_json::from_value(b["tools"].clone()).unwrap_or_default();
            let status = routine_status(b)?;
            let created = store
                .create_routine(
                    id,
                    &lucia_store::NewRoutine {
                        name: b["name"].as_str().unwrap_or(""),
                        trigger: &trigger,
                        task: b["task"].as_str().unwrap_or(""),
                        script: b["script"].as_str(),
                        tools: &tools,
                        input: &b["input"],
                        status,
                        conversation: b["conversation"].as_str(),
                        until: time(&b["until"]),
                    },
                    now,
                )
                .map_err(err)?;
            created?;
            if let Some(r) = store.routine(id).map_err(err)? {
                rearm(store, &r, now, tz);
            }
            Ok(format!(
                "루틴 {id}을 다시 만들었다(스크립트가 남긴 상태는 새로 시작한다)"
            ))
        }
        ("skill", _) => {
            let slug = text(data, "slug")?;
            if data["created"].as_bool() != Some(true) {
                return Err(
                    "고친 스킬을 앞 개정으로 되돌리는 길은 없다(관리 화면 \"스킬\"에서 본다)"
                        .into(),
                );
            }
            let skill = store.skill(slug).map_err(err)?.ok_or("그 스킬이 없다")?;
            if data["revision"].as_i64() != Some(skill.revision) {
                return Err(LATER.into());
            }
            store
                .set_skill_status(slug, lucia_store::SkillStatus::Archived, now)
                .map_err(err)?;
            Ok(format!("스킬 {slug}을 보관했다(꺼짐)"))
        }
        ("watch", "create") => {
            let id = text(data, "id")?;
            store.watch(id).map_err(err)?.ok_or("그 감시가 없다")?;
            store
                .set_watch_status(id, lucia_store::WatchStatus::Removed, now)
                .map_err(err)?;
            Ok(format!("감시 {id}을 지웠다"))
        }
        // 꿈의 기억 통합 연산 하나(결정 0079 B2-나): 그 연산이 닿은 항목을 모두 한 트랜잭션으로 되돌린다.
        ("dream_op", _) => {
            let id = data["op"].as_i64().ok_or("연산 번호가 없다")?;
            crate::consolidate::revert_op(store, id, now)
        }
        // 꿈의 제안(결정 0079 B3-나): 보낸 곳 규칙을 걸었다/지웠다.
        ("notice_rule", "set") => {
            let key = text(data, "key")?;
            let rule = text(data, "rule")?;
            if store.notice_rule(key).map_err(err)?.as_deref() != Some(rule) {
                return Err(LATER.into());
            }
            store.delete_notice_rule(key).map_err(err)?;
            Ok(format!("보낸 곳 규칙({key})을 지웠다"))
        }
        ("notice_rule", "delete") => {
            let key = text(data, "key")?;
            let rule = text(data, "rule")?;
            if store.notice_rule(key).map_err(err)?.is_some() {
                return Err("그 보낸 곳에 규칙이 이미 다시 있다".into());
            }
            let label = data["label"].as_str().unwrap_or("");
            store.set_notice_rule(key, rule, label, now).map_err(err)?;
            Ok(format!("보낸 곳 규칙({key})을 다시 걸었다"))
        }
        // 꿈의 제안으로 내려놓은 목표를 다시 연다(하위 목표는 그대로).
        ("goal", "reopen") => {
            let id = text(data, "id")?;
            let status = text(data, "status")?;
            let at = time(&data["updated_at"]).ok_or("내려놓은 때가 없다")?;
            if !store
                .reopen_abandoned_goal(id, status, at, now)
                .map_err(err)?
            {
                return Err(LATER.into());
            }
            // 진행 없던 목표라 앞 점검 시각은 대개 지났다: 그러면 한 주기 뒤로 점검을 다시 건다.
            if let Some(g) = store.goal(id).map_err(err)? {
                let next = g
                    .next_review_at
                    .filter(|t| *t > now)
                    .unwrap_or_else(|| now + chrono::Duration::hours(g.review_every_hours.max(1)));
                let _ = crate::goals::arm(store, id, next);
            }
            Ok(format!("목표 {id}을 다시 열었다(하위 목표는 닫힌 그대로)"))
        }
        // 꿈의 제안으로 멈춘 감시를 지웠다: 멈춤으로 되돌린다.
        ("watch", "remove") => {
            let id = text(data, "id")?;
            let w = store.watch(id).map_err(err)?.ok_or("그 감시가 없다")?;
            if w.status != lucia_store::WatchStatus::Removed {
                return Err(LATER.into());
            }
            store
                .set_watch_status(id, lucia_store::WatchStatus::Paused, now)
                .map_err(err)?;
            Ok(format!("감시 {id}을 멈춤으로 되돌렸다"))
        }
        // 스킬 돌보기가 되살린 오래된 스킬을 다시 오래됨으로.
        ("skill_status", _) => {
            let slug = text(data, "slug")?;
            let skill = store.skill(slug).map_err(err)?.ok_or("그 스킬이 없다")?;
            if data["revision"].as_i64() != Some(skill.revision)
                || skill.status != lucia_store::SkillStatus::Active
            {
                return Err(LATER.into());
            }
            store
                .set_skill_status(slug, lucia_store::SkillStatus::Stale, now)
                .map_err(err)?;
            Ok(format!("스킬 {slug}을 다시 오래됨으로 두었다"))
        }
        _ => Err("이 줄은 되돌리는 법이 정해져 있지 않다".into()),
    }
}

/// 루틴의 고칠 수 있는 칸(되돌릴 자료, [`routine_before`]).
fn restore_routine(r: &mut lucia_store::Routine, b: &Value) -> Result<(), String> {
    r.name = b["name"].as_str().unwrap_or(&r.name).to_owned();
    r.trigger = lucia_store::Trigger::parse(
        b["trigger_kind"].as_str().unwrap_or(""),
        b["trigger_spec"].as_str().unwrap_or(""),
    )
    .ok_or("루틴의 언제를 읽지 못했다")?;
    r.task = b["task"].as_str().unwrap_or(&r.task).to_owned();
    r.script = b["script"].as_str().map(str::to_owned);
    r.tools = serde_json::from_value(b["tools"].clone()).unwrap_or_default();
    r.input = b["input"].clone();
    r.until = time(&b["until"]);
    Ok(())
}

fn routine_status(b: &Value) -> Result<lucia_store::RoutineStatus, String> {
    use lucia_store::RoutineStatus as S;
    Ok(match b["status"].as_str().unwrap_or("") {
        "review" => S::Review,
        "active" => S::Active,
        "paused" => S::Paused,
        "done" => S::Done,
        _ => return Err("루틴 상태를 읽지 못했다".into()),
    })
}

fn rearm(store: &Store, r: &lucia_store::Routine, now: DateTime<Utc>, tz: Tz) {
    if r.status == lucia_store::RoutineStatus::Active {
        let _ = crate::routines::arm(store, r, now, tz);
    } else {
        let _ = crate::routines::disarm(store, &r.id);
    }
}

/// 루틴을 되돌릴 자료(고칠 수 있는 칸과 상태). 고치기·지우기 전에 적는다.
pub fn routine_before(r: &lucia_store::Routine) -> Value {
    json!({
        "name": r.name,
        "trigger_kind": r.trigger.kind(),
        "trigger_spec": r.trigger.spec(),
        "task": r.task,
        "script": r.script,
        "tools": r.tools,
        "input": r.input,
        "until": r.until,
        "status": r.status.as_str(),
        "conversation": r.conversation,
    })
}

/// 책상 메모: 앱에 알리는 서비스로 한다.
fn note(
    store: &Arc<Mutex<Store>>,
    handles: &Handles,
    op: &str,
    data: &Value,
) -> Result<String, String> {
    let notes = handles
        .notes
        .as_ref()
        .ok_or("여기서는 책상 메모를 고칠 수 없다(데몬의 메모 서비스가 없다)")?;
    let id = text(data, "id")?;
    let current = lock(store)?
        .note(id)
        .map_err(|e| e.to_string())?
        .filter(|n| !n.removed)
        .ok_or("그 메모가 없다(이미 뗐다)")?;
    if data["rev"].as_i64() != Some(current.rev) {
        return Err(LATER.into());
    }
    match op {
        "add" => {
            notes.remove(id).map_err(|e| e.to_string())?;
            Ok(format!("메모 {id}을 뗐다"))
        }
        "update" => {
            let b = &data["before"];
            let before = b["text"].as_str().ok_or("앞 글이 없다")?;
            match notes
                .put(
                    id,
                    before,
                    b["color"].as_str().unwrap_or(""),
                    Some(&current.updated_at),
                    crate::notes::By::User,
                )
                .map_err(|e| e.to_string())?
            {
                crate::notes::Put::Saved { .. } => Ok(format!("메모 {id}을 앞 글로 되돌렸다")),
                crate::notes::Put::Conflict(_) => Err(LATER.into()),
            }
        }
        _ => Err("이 줄은 되돌리는 법이 정해져 있지 않다".into()),
    }
}

/// 캘린더: 만든 일정은 지우고, 고친 일정은 앞 칸으로 고친다.
async fn calendar(handles: &Handles, op: &str, data: &Value) -> Result<String, String> {
    let exec = handles
        .calendar
        .as_ref()
        .ok_or("여기서는 캘린더를 고칠 수 없다(Google 연결이 없다)")?;
    let event = text(data, "event")?;
    match op {
        "create" => {
            exec.apply("delete", Some(event), &json!({})).await?;
            Ok("만든 일정을 지웠다".into())
        }
        "update" => {
            let b = &data["before"];
            if !b.is_object() {
                return Err("앞 일정이 없다".into());
            }
            let mut body = json!({});
            for key in ["summary", "description", "location", "start", "end"] {
                body[key] = b.get(key).cloned().unwrap_or(Value::Null);
            }
            exec.apply("update", Some(event), &body).await?;
            Ok("일정을 앞 내용으로 되돌렸다".into())
        }
        _ => Err("이 줄은 되돌리는 법이 정해져 있지 않다".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bounds::{Did, Item, Level};
    use chrono::{Duration, TimeZone};
    use lucia_store::{MemoryAuthor, MemorySection, MemoryWrite, WriteOutcome};
    use std::path::PathBuf;

    /// 사람 없는 실행(브리핑)의 실행 ID. 장부에 적히는 쪽은 모두 이 실행이 한 것으로 본다.
    const RUN: &str = "briefing-undo-1";

    fn tz() -> Tz {
        chrono_tz::Asia::Seoul
    }

    fn open() -> Arc<Mutex<Store>> {
        Arc::new(Mutex::new(Store::open_in_memory().unwrap()))
    }

    /// 저장소에 직접 쓰는 쪽의 고정 시각. 되돌리기는 자기 시각(지금)을 쓰므로, 지금과 견주는 값은 지금에서 잡는다.
    fn t0() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 1, 0, 0, 0).unwrap()
    }

    /// 데몬의 MCP 처리기가 도구 호출 동안 싣는 것과 같은 실행 정보(사람 없는 실행).
    fn actor() -> crate::bounds::Actor {
        crate::bounds::Actor {
            run: Some(RUN.to_owned()),
            human: false,
            tz: tz(),
        }
    }

    /// 처리기가 쓰는 `bounds::record`로 장부 줄을 적는다(사람 없는 실행, 수준은 "조용히").
    fn ledger(store: &Arc<Mutex<Store>>, tool: &str, item: Item, undo: Option<Value>) -> i64 {
        let s = store.lock().unwrap();
        crate::bounds::record(
            &s,
            tz(),
            false,
            Some(RUN),
            Did {
                tool,
                item,
                summary: &format!("시험: {tool}"),
                undo,
                level: Some(Level::Quiet),
                builtin: false,
            },
            Utc::now(),
        )
        .expect("장부에 적었다")
    }

    /// 도구가 스스로(`bounds::note`로) 적은 가장 마지막 장부 줄.
    fn last_row(store: &Arc<Mutex<Store>>) -> lucia_store::AutonomyAction {
        store.lock().unwrap().autonomy_actions(1).unwrap().remove(0)
    }

    fn row(store: &Arc<Mutex<Store>>, id: i64) -> lucia_store::AutonomyAction {
        store.lock().unwrap().autonomy_action(id).unwrap().unwrap()
    }

    /// 되돌리고, 줄이 되돌림으로 표시되고 활동 기록이 남았는지 본 뒤, 한 일을 돌려준다.
    async fn undo_ok(store: &Arc<Mutex<Store>>, handles: &Handles, id: i64) -> String {
        let done = undo(store, tz(), handles, id, "시험")
            .await
            .unwrap_or_else(|why| panic!("되돌리지 못했다: {why}"));
        let r = row(store, id);
        assert!(r.undone_at.is_some(), "되돌림으로 표시된다");
        assert_eq!(r.undone_by.as_deref(), Some("시험"));
        assert!(
            store
                .lock()
                .unwrap()
                .recent_activity(100)
                .unwrap()
                .iter()
                .any(|a| a.kind == "autonomy_undo" && a.summary.contains(&format!("장부 #{id} ")))
        );
        done
    }

    /// 이미 되돌린 줄은 다시 되돌리지 않는다.
    async fn assert_second_refused(store: &Arc<Mutex<Store>>, handles: &Handles, id: i64) {
        let again = undo(store, tz(), handles, id, "시험").await.unwrap_err();
        assert!(again.contains("이미 되돌린"), "{again}");
    }

    /// 되돌리지 못하고(까닭에 needle), 줄은 되돌리지 않은 채 남는다. 까닭을 돌려준다.
    async fn undo_refused(
        store: &Arc<Mutex<Store>>,
        handles: &Handles,
        id: i64,
        needle: &str,
    ) -> String {
        let why = undo(store, tz(), handles, id, "시험").await.unwrap_err();
        assert!(why.contains(needle), "{why}");
        let r = row(store, id);
        assert!(
            r.undone_at.is_none() && r.undone_by.is_none(),
            "못 되돌린 줄은 열려 있다"
        );
        why
    }

    // ---- 스스로 만든 작업(결정 0078 A2-다) ----

    /// 사람 없는 실행(브리핑)이 실제 task_start 처리기로 조용한 작업을 만든다. 처리기가 적은 장부 줄과 작업 ID를
    /// 돌려준다.
    fn started_task(store: &Arc<Mutex<Store>>, access: &crate::tasks::TaskAccess) -> (String, i64) {
        let out = crate::mcp::task_start_as(
            store.clone(),
            access.clone(),
            RUN,
            crate::agent::RunProfile::Background,
            "가격 알아 두기",
        );
        assert!(out.contains("조용한 작업을 만들었다"), "{out}");
        let row = last_row(store);
        assert_eq!(row.tool, "task_start");
        let undo: Value = serde_json::from_str(row.undo.as_deref().expect("되돌릴 자료")).unwrap();
        let id = undo["id"].as_str().unwrap().to_owned();
        assert_eq!(
            store.lock().unwrap().task(&id).unwrap().unwrap().initiator,
            lucia_core::Initiator::Autonomous
        );
        (id, row.id)
    }

    /// 스스로 만든 작업을 되돌리면 취소로 닫고 도는 실행을 멈추라고 엔진에 알린다. 두 번은 되돌리지 않고, 이미 끝난
    /// 작업은 되돌리지 않는다.
    #[tokio::test]
    async fn task_start_is_undone_by_cancelling_and_stopping_the_run() {
        let store = open();
        let (jobs, _job_rx) = tokio::sync::mpsc::unbounded_channel();
        let (notes, _note_rx) = tokio::sync::mpsc::unbounded_channel();
        let (stops, mut stopped) = tokio::sync::mpsc::unbounded_channel();
        let access = crate::tasks::TaskAccess {
            store: store.clone(),
            jobs,
            notes,
            dev: None,
            posts: None,
            stops: Some(stops.clone()),
        };
        let handles = Handles {
            tasks: Some(stops),
            ..Handles::default()
        };
        let (id, row) = started_task(&store, &access);
        store
            .lock()
            .unwrap()
            .move_task(&id, lucia_core::TaskStatus::Running, "시작", Utc::now())
            .unwrap();
        let done = undo_ok(&store, &handles, row).await;
        assert_eq!(done, format!("작업 {id}을 취소했다"));
        assert_eq!(
            store.lock().unwrap().task(&id).unwrap().unwrap().status,
            lucia_core::TaskStatus::Cancelled
        );
        assert_eq!(stopped.try_recv().unwrap().id, id);
        assert_second_refused(&store, &handles, row).await;

        let (finished, row) = started_task(&store, &access);
        store
            .lock()
            .unwrap()
            .move_task(
                &finished,
                lucia_core::TaskStatus::Failed,
                "시험",
                Utc::now(),
            )
            .unwrap();
        undo_refused(&store, &handles, row, "이미 끝난 작업이다").await;
        assert!(stopped.try_recv().is_err());
    }

    // ---- 기억 ----

    /// 기억 항목을 쓴다(처리기와 같은 저장소 함수). 개정 번호를 돌려준다.
    fn put(
        store: &Arc<Mutex<Store>>,
        slug: &str,
        body: &str,
        expected: Option<i64>,
        at: DateTime<Utc>,
    ) -> i64 {
        let out = store
            .lock()
            .unwrap()
            .write_memory(
                &MemoryWrite {
                    slug,
                    section: MemorySection::Topic,
                    title: "여행",
                    summary: "요약",
                    body,
                },
                expected,
                MemoryAuthor::Agent,
                Some(RUN),
                "시험",
                at,
            )
            .unwrap();
        match out {
            WriteOutcome::Created { revision } | WriteOutcome::Updated { revision } => revision,
            WriteOutcome::Unchanged { .. } => panic!("바뀐 것이 없다"),
        }
    }

    fn entry(store: &Arc<Mutex<Store>>, slug: &str) -> lucia_store::MemoryEntry {
        store
            .lock()
            .unwrap()
            .memory(slug)
            .unwrap()
            .expect("기억 항목")
    }

    /// memory_write 처리기가 적는 되돌릴 자료(mcp.rs의 장부 닫힘).
    fn memory_row(
        store: &Arc<Mutex<Store>>,
        slug: &str,
        revision: i64,
        created: bool,
        was_archived: bool,
    ) -> i64 {
        ledger(
            store,
            "memory_write",
            Item::MemoryTopic,
            Some(json!({
                "kind": "memory",
                "slug": slug,
                "revision": revision,
                "created": created,
                "was_archived": was_archived,
            })),
        )
    }

    /// 고친 기억은 앞 개정의 내용으로 돌아가고(되돌림도 새 개정으로 남는다), 두 번은 되돌리지 않는다.
    #[tokio::test]
    async fn memory_update_goes_back_to_the_previous_revision() {
        let store = open();
        let first = put(&store, "trip", "첫 내용", None, t0());
        let second = put(
            &store,
            "trip",
            "고친 내용",
            Some(first),
            t0() + Duration::hours(1),
        );
        let id = memory_row(&store, "trip", second, false, false);
        let handles = Handles::default();

        let done = undo_ok(&store, &handles, id).await;
        assert!(
            done.contains("[[trip]]") && done.contains(&format!("개정 {first}")),
            "{done}"
        );
        let e = entry(&store, "trip");
        assert_eq!(e.body, "첫 내용");
        assert!(e.archived_at.is_none());
        assert!(e.revision > second, "되돌림도 새 개정으로 남는다");
        let history = store.lock().unwrap().memory_history("trip", 10).unwrap();
        assert_eq!(history.len(), 3, "만듦, 고침, 되돌림");
        assert_eq!(history[0].author, MemoryAuthor::User);
        assert!(history[0].reason.contains(&format!("#{id}")));

        assert_second_refused(&store, &handles, id).await;
        assert_eq!(
            entry(&store, "trip").revision,
            e.revision,
            "두 번째는 건드리지 않는다"
        );
    }

    /// 새로 만든 기억은 지우지 않고 보관함으로 옮긴다(내용은 그대로).
    #[tokio::test]
    async fn memory_created_entry_is_archived_not_deleted() {
        let store = open();
        let rev = put(&store, "parcel", "택배는 경비실에", None, t0());
        let id = memory_row(&store, "parcel", rev, true, false);
        let handles = Handles::default();

        let done = undo_ok(&store, &handles, id).await;
        assert!(done.contains("보관함"), "{done}");
        let e = entry(&store, "parcel");
        assert!(e.archived_at.is_some(), "지워지지 않고 보관된다");
        assert_eq!(e.body, "택배는 경비실에");
        {
            let s = store.lock().unwrap();
            assert!(s.memories().unwrap().iter().all(|m| m.slug != "parcel"));
            assert_eq!(s.archived_memories().unwrap().len(), 1);
        }
        assert_second_refused(&store, &handles, id).await;
    }

    /// 장부에 적은 쓰기 뒤에 다시 고쳐진 기억은 덮어쓰지 않는다(고친 줄도 만든 줄도, 지워진 것도). 줄은 열려 있다.
    #[tokio::test]
    async fn memory_edited_after_the_ledgered_write_is_refused() {
        let store = open();
        let handles = Handles::default();

        let first = put(&store, "trip", "v1", None, t0());
        let second = put(&store, "trip", "v2", Some(first), t0() + Duration::hours(1));
        let id = memory_row(&store, "trip", second, false, false);
        let third = put(
            &store,
            "trip",
            "v3 다시 고침",
            Some(second),
            t0() + Duration::hours(2),
        );
        let why = undo_refused(&store, &handles, id, "그 뒤에 다시 고쳐져").await;
        assert!(why.contains("기억 화면"), "{why}");
        let e = entry(&store, "trip");
        assert_eq!((e.body.as_str(), e.revision), ("v3 다시 고침", third));

        let created = put(&store, "pet", "고양이", None, t0());
        let id = memory_row(&store, "pet", created, true, false);
        put(
            &store,
            "pet",
            "고양이 둘",
            Some(created),
            t0() + Duration::hours(1),
        );
        undo_refused(&store, &handles, id, "그 뒤에 다시 고쳐져").await;
        let e = entry(&store, "pet");
        assert_eq!(e.body, "고양이 둘");
        assert!(e.archived_at.is_none(), "보관하지 않았다");

        let gone = put(&store, "gone", "곧 지워짐", None, t0());
        let id = memory_row(&store, "gone", gone, true, false);
        store
            .lock()
            .unwrap()
            .delete_memory(
                "gone",
                MemoryAuthor::User,
                None,
                "정리",
                t0() + Duration::hours(1),
            )
            .unwrap();
        undo_refused(&store, &handles, id, "지워졌다").await;
    }

    /// memory_archive 처리기가 적는 되돌릴 자료로 보관·되살림을 한 번 하고 줄 번호를 돌려준다.
    fn archive_row(
        store: &Arc<Mutex<Store>>,
        slug: &str,
        archived: bool,
        at: DateTime<Utc>,
    ) -> i64 {
        let revision = store
            .lock()
            .unwrap()
            .set_memory_archived(slug, archived, MemoryAuthor::Agent, Some(RUN), "정리", at)
            .unwrap()
            .expect("바뀌었다");
        ledger(
            store,
            "memory_archive",
            Item::MemoryArchive,
            Some(json!({
                "kind": "memory_archive",
                "slug": slug,
                "archived": archived,
                "revision": revision,
            })),
        )
    }

    /// 보관한 기억은 되살리고, 되살린 기억은 다시 보관한다. 그 사이 고쳐졌으면 하지 않는다.
    #[tokio::test]
    async fn memory_archive_rows_flip_the_archive_state_back() {
        let store = open();
        let handles = Handles::default();
        put(&store, "gym", "헬스장은 7시", None, t0());

        // 보관 -> 되돌리면 되살아난다.
        let id = archive_row(&store, "gym", true, t0() + Duration::hours(1));
        assert!(entry(&store, "gym").archived_at.is_some());
        let done = undo_ok(&store, &handles, id).await;
        assert!(done.contains("되살렸다"), "{done}");
        assert!(entry(&store, "gym").archived_at.is_none());
        assert_eq!(store.lock().unwrap().memories().unwrap().len(), 1);
        assert_second_refused(&store, &handles, id).await;

        // 되살림 -> 되돌리면 다시 보관된다.
        store
            .lock()
            .unwrap()
            .set_memory_archived(
                "gym",
                true,
                MemoryAuthor::User,
                None,
                "보관",
                t0() + Duration::hours(2),
            )
            .unwrap();
        let id = archive_row(&store, "gym", false, t0() + Duration::hours(3));
        assert!(entry(&store, "gym").archived_at.is_none());
        let done = undo_ok(&store, &handles, id).await;
        assert!(done.contains("다시 보관함"), "{done}");
        assert!(entry(&store, "gym").archived_at.is_some());
        assert_eq!(entry(&store, "gym").body, "헬스장은 7시", "내용은 그대로");

        // 보관한 뒤 누가 고쳐 다시 쓰는 항목이 됐으면 되돌리지 않는다.
        let restored = store
            .lock()
            .unwrap()
            .set_memory_archived(
                "gym",
                false,
                MemoryAuthor::User,
                None,
                "다시",
                t0() + Duration::hours(4),
            )
            .unwrap()
            .unwrap();
        let id = archive_row(&store, "gym", true, t0() + Duration::hours(5));
        let current = entry(&store, "gym").revision;
        assert!(current > restored);
        put(
            &store,
            "gym",
            "헬스장은 8시",
            Some(current),
            t0() + Duration::hours(6),
        );
        let why = undo_refused(&store, &handles, id, "그 뒤에 다시 고쳐져").await;
        assert!(why.contains("보관함"), "{why}");
        assert!(entry(&store, "gym").archived_at.is_none());

        // 없는 항목.
        let id = archive_row(&store, "gym", true, t0() + Duration::hours(7));
        store
            .lock()
            .unwrap()
            .delete_memory(
                "gym",
                MemoryAuthor::User,
                None,
                "정리",
                t0() + Duration::hours(8),
            )
            .unwrap();
        undo_refused(&store, &handles, id, "지워졌다").await;
    }

    /// 보관함에 있던 기억을 고쳐 쓰면 다시 쓰는 항목이 된다(저장소 규칙). 그 쓰기를 되돌리면 내용만이 아니라 보관
    /// 상태도 돌아와야 한다.
    #[tokio::test]
    async fn memory_update_of_an_archived_entry_goes_back_to_the_archive() {
        let store = open();
        let handles = Handles::default();
        let first = put(&store, "old", "오래된 내용", None, t0());
        store
            .lock()
            .unwrap()
            .set_memory_archived(
                "old",
                true,
                MemoryAuthor::User,
                None,
                "보관",
                t0() + Duration::hours(1),
            )
            .unwrap();
        let archived = entry(&store, "old");
        assert!(archived.archived_at.is_some());
        // 처리기는 쓰기 전에 보관 여부를 읽어 되돌릴 자료에 싣는다.
        let was_archived = archived.archived_at.is_some();
        let second = put(
            &store,
            "old",
            "새 내용",
            Some(archived.revision),
            t0() + Duration::hours(2),
        );
        assert!(
            entry(&store, "old").archived_at.is_none(),
            "고치면 다시 쓰는 항목"
        );
        let id = memory_row(&store, "old", second, false, was_archived);

        undo_ok(&store, &handles, id).await;
        assert_second_refused(&store, &handles, id).await;
        let e = entry(&store, "old");
        assert_eq!(e.body, "오래된 내용");
        assert!(
            e.archived_at.is_some(),
            "보관 상태도 돌아온다(개정 {first} 이후)"
        );
    }

    // ---- 책상 메모 ----

    fn notes_handles(store: &Arc<Mutex<Store>>) -> (Handles, Arc<crate::notes::Notes>) {
        let notes = crate::notes::Notes::new(store.clone());
        (
            Handles {
                notes: Some(notes.clone()),
                ..Handles::default()
            },
            notes,
        )
    }

    fn note_of(store: &Arc<Mutex<Store>>, id: &str) -> lucia_store::Note {
        store.lock().unwrap().note(id).unwrap().expect("메모")
    }

    /// note_add 처리기가 적는 되돌릴 자료.
    fn note_add_row(store: &Arc<Mutex<Store>>, n: &lucia_store::Note) -> i64 {
        ledger(
            store,
            "note_add",
            Item::Notes,
            Some(json!({"kind": "note", "op": "add", "id": n.id, "rev": n.rev})),
        )
    }

    /// 붙인 메모는 떼고(묘비로 남는다), 두 번은 하지 않는다. 메모 서비스가 없으면 못 되돌린다.
    #[tokio::test]
    async fn note_add_is_removed_and_needs_the_notes_service() {
        let store = open();
        let (handles, notes) = notes_handles(&store);
        let n = notes.add("우유 사기", Some("pink")).unwrap();
        let id = note_add_row(&store, &n);

        undo_refused(&store, &Handles::default(), id, "메모 서비스가 없다").await;
        assert!(!note_of(&store, &n.id).removed, "서비스가 없으면 그대로");

        let done = undo_ok(&store, &handles, id).await;
        assert!(done.contains(&n.id), "{done}");
        assert!(note_of(&store, &n.id).removed);
        assert!(notes.live().unwrap().is_empty());
        assert_second_refused(&store, &handles, id).await;

        // 사용자가 먼저 뗀 메모는 되돌릴 것이 없다.
        let n2 = notes.add("빨래", None).unwrap();
        let id2 = note_add_row(&store, &n2);
        notes.remove(&n2.id).unwrap();
        undo_refused(&store, &handles, id2, "이미 뗐다").await;
    }

    /// 사용자가 앱에서 다시 고친 메모는 덮어쓰지 않는다(붙인 줄도 고친 줄도).
    #[tokio::test]
    async fn note_changed_afterwards_is_not_touched() {
        let store = open();
        let (handles, notes) = notes_handles(&store);
        let n = notes.add("우유 사기", None).unwrap();
        let id = note_add_row(&store, &n);
        // 사용자가 앱에서 글을 고친다.
        let put = notes
            .put(
                &n.id,
                "우유와 달걀 사기",
                "yellow",
                Some(&n.updated_at),
                crate::notes::By::User,
            )
            .unwrap();
        assert!(matches!(put, crate::notes::Put::Saved { .. }));
        undo_refused(&store, &handles, id, "그 뒤에 다시 고쳐져").await;
        let now = note_of(&store, &n.id);
        assert!(!now.removed);
        assert_eq!(now.text, "우유와 달걀 사기");

        // 고친 줄: Lucia가 고친 뒤 사용자가 또 고쳤다.
        let before = note_of(&store, &n.id);
        let edited = notes
            .update(
                &n.id,
                &crate::notes::Edit {
                    append: Some("두부도".into()),
                    ..crate::notes::Edit::default()
                },
            )
            .unwrap();
        let id = ledger(
            &store,
            "note_update",
            Item::Notes,
            Some(json!({
                "kind": "note",
                "op": "update",
                "id": edited.id,
                "rev": edited.rev,
                "before": {"text": before.text, "color": before.color},
            })),
        );
        notes
            .put(
                &n.id,
                "사용자가 다시 씀",
                "blue",
                Some(&edited.updated_at),
                crate::notes::By::User,
            )
            .unwrap();
        undo_refused(&store, &handles, id, "그 뒤에 다시 고쳐져").await;
        assert_eq!(note_of(&store, &n.id).text, "사용자가 다시 씀");
    }

    /// 고친 메모는 앞 글과 색으로 돌아간다. 두 번은 하지 않는다.
    #[tokio::test]
    async fn note_update_restores_the_previous_text_and_color() {
        let store = open();
        let (handles, notes) = notes_handles(&store);
        let n = notes.add("처음 글", Some("pink")).unwrap();
        // note_update 처리기: 고치기 전의 글과 색을 읽어 두고 고친 뒤의 판을 적는다.
        let before = note_of(&store, &n.id);
        let edited = notes
            .update(
                &n.id,
                &crate::notes::Edit {
                    text: Some("바꾼 글".into()),
                    color: Some("blue".into()),
                    ..crate::notes::Edit::default()
                },
            )
            .unwrap();
        assert_eq!(
            (edited.text.as_str(), edited.color.as_str()),
            ("바꾼 글", "blue")
        );
        let id = ledger(
            &store,
            "note_update",
            Item::Notes,
            Some(json!({
                "kind": "note",
                "op": "update",
                "id": edited.id,
                "rev": edited.rev,
                "before": {"text": before.text, "color": before.color},
            })),
        );

        let done = undo_ok(&store, &handles, id).await;
        assert!(done.contains("앞 글"), "{done}");
        let now = note_of(&store, &n.id);
        assert_eq!((now.text.as_str(), now.color.as_str()), ("처음 글", "pink"));
        assert!(!now.removed);
        assert_second_refused(&store, &handles, id).await;
        assert_eq!(note_of(&store, &n.id).text, "처음 글");
    }

    // ---- 되돌릴 수 없는 줄 ----

    /// 모르는 종류, 아는 종류의 모르는 동작, 되돌릴 자료가 없거나 읽을 수 없는 줄, 필요한 칸이 빠진 자료, 없는 줄 번호:
    /// 모두 거절하고 줄은 되돌리지 않은 채 남는다.
    #[tokio::test]
    async fn rows_that_cannot_be_undone_are_refused_and_stay_open() {
        let store = open();
        let handles = Handles::default();
        let cases: [(Option<Value>, &str); 6] = [
            (
                Some(json!({"kind": "teleport", "op": "create", "id": "x-1"})),
                "정해져 있지 않다",
            ),
            (
                Some(json!({"kind": "goal", "op": "delete", "id": "goal-1"})),
                "정해져 있지 않다",
            ),
            (
                Some(json!({"kind": "file", "op": "rename", "id": "f_1"})),
                "정해져 있지 않다",
            ),
            (Some(json!({"op": "create"})), "정해져 있지 않다"),
            (Some(json!({"kind": "memory", "revision": 3})), "slug"),
            (None, "되돌릴 자료가 없는"),
        ];
        for (undo_json, needle) in cases {
            let id = ledger(&store, "시험", Item::Upkeep, undo_json.clone());
            undo_refused(&store, &handles, id, needle).await;
            assert!(
                !store
                    .lock()
                    .unwrap()
                    .recent_activity(100)
                    .unwrap()
                    .iter()
                    .any(|a| a.kind == "autonomy_undo"),
                "못 되돌린 줄은 활동 기록을 남기지 않는다: {undo_json:?}"
            );
        }

        // 읽을 수 없는 자료(JSON이 아니다).
        let id = store
            .lock()
            .unwrap()
            .add_autonomy_action(
                &lucia_store::NewAutonomyAction {
                    run: Some(RUN),
                    task: None,
                    tool: "시험",
                    item: Item::Upkeep.spec().id,
                    nature: Item::Upkeep.spec().nature.id(),
                    level: "quiet",
                    summary: "깨진 자료",
                    cause: "",
                    undo: Some("{깨진 json"),
                    goal: None,
                },
                t0(),
            )
            .unwrap();
        undo_refused(&store, &handles, id, "되돌릴 자료가 없는").await;

        // 없는 줄 번호.
        let why = undo(&store, tz(), &handles, 999_999, "시험")
            .await
            .unwrap_err();
        assert!(why.contains("그런 장부 줄이 없다"), "{why}");
    }

    // ---- 파일 ----

    fn file_store(store: &Arc<Mutex<Store>>) -> (crate::files::FileStore, PathBuf) {
        // reqwest 클라이언트를 만들려면 암호 제공자가 있어야 한다(files.rs 시험과 같다).
        let _ = rustls::crypto::ring::default_provider().install_default();
        let dir = std::env::temp_dir().join(format!(
            "lucia-undo-files-{}",
            uuid::Uuid::new_v4().simple()
        ));
        (
            crate::files::FileStore::new(dir.clone(), reqwest::Client::new(), store.clone()),
            dir,
        )
    }

    /// file_keep 처리기가 적는 되돌릴 자료.
    fn keep_row(store: &Arc<Mutex<Store>>, op: &str, id: &str, before: Option<Value>) -> i64 {
        ledger(
            store,
            "file_keep",
            Item::Files,
            Some(json!({"kind": "file", "op": op, "id": id, "before": before})),
        )
    }

    /// 만든 파일은 지운 것으로 보이게 하고(정리가 실제로 지운다), 그 뒤에 보관함에 넣었거나 이미 없으면 하지 않는다.
    #[tokio::test]
    async fn file_create_is_expired_unless_kept() {
        let store = open();
        let (files, dir) = file_store(&store);
        let handles = Handles::default();
        let create = |name: &str| files.create(name, "안녕", Some(RUN), Utc::now()).unwrap();
        let create_row = |f: &lucia_store::FileRecord| {
            ledger(
                &store,
                "file_create",
                Item::Files,
                Some(json!({"kind": "file", "op": "create", "id": f.id})),
            )
        };

        let f = create("notes.txt");
        let id = create_row(&f);
        assert!(files.get(&f.id).is_some());
        let done = undo_ok(&store, &handles, id).await;
        assert!(done.contains(&f.id), "{done}");
        assert!(files.get(&f.id).is_none(), "지운 것으로 본다");
        assert!(files.recent(10).iter().all(|r| r.id != f.id));
        assert!(files.path(&f).exists(), "실제로 지우는 것은 정리다");
        assert_eq!(files.prune_short(Utc::now() + Duration::seconds(5)), 1);
        assert!(!files.path(&f).exists());
        assert!(store.lock().unwrap().file(&f.id).unwrap().is_none());
        assert_second_refused(&store, &handles, id).await;

        // 그 뒤에 보관함에 넣은 파일은 지우지 않는다.
        let kept = create("keep.txt");
        let id = create_row(&kept);
        files.keep(&kept.id, "보관", "", Utc::now()).unwrap();
        undo_refused(&store, &handles, id, "보관함에 넣어").await;
        assert!(files.expiry(&kept.id).is_none());
        assert!(files.get(&kept.id).is_some());

        // 이미 없는 파일.
        let gone = create("gone.txt");
        let id = create_row(&gone);
        store.lock().unwrap().delete_file(&gone.id).unwrap();
        undo_refused(&store, &handles, id, "그 파일이 없다").await;
        let _ = std::fs::remove_dir_all(dir);
    }

    /// 처음 보관한 것은 보관함에서 빼고, 이미 보관돼 있던 것은 앞 이름·설명으로 돌리고, 뺀 것은 다시 넣는다.
    #[tokio::test]
    async fn file_keep_and_unkeep_restore_the_previous_keep_state() {
        let store = open();
        let (files, dir) = file_store(&store);
        let handles = Handles::default();
        let f = files
            .create("report.txt", "분기 보고", Some(RUN), Utc::now())
            .unwrap();
        // file_keep 처리기: 보관함에 있던 이름과 설명을 읽어 둔다(없었으면 null).
        let before_of = |id: &str| {
            files
                .kept()
                .into_iter()
                .find(|k| k.file.id == id)
                .map(|k| json!({"title": k.title, "note": k.note}))
        };
        let kept_title = || {
            files
                .kept()
                .first()
                .map(|k| (k.title.clone(), k.note.clone()))
        };

        // 처음 보관 -> 되돌리면 보관함에서 빠진다(파일은 남는다).
        let before = before_of(&f.id);
        assert!(before.is_none());
        files.keep(&f.id, "분기 보고", "12월", Utc::now()).unwrap();
        let id = keep_row(&store, "keep", &f.id, before);
        let done = undo_ok(&store, &handles, id).await;
        assert!(done.contains("보관함에서 뺐다"), "{done}");
        assert!(files.kept().is_empty());
        assert!(files.get(&f.id).is_some(), "파일은 남는다");
        assert_second_refused(&store, &handles, id).await;

        // 이미 보관한 것의 이름·설명을 고침 -> 되돌리면 앞 것으로.
        files
            .keep(&f.id, "처음 제목", "처음 설명", Utc::now())
            .unwrap();
        let before = before_of(&f.id);
        assert!(before.is_some());
        files.keep(&f.id, "새 제목", "새 설명", Utc::now()).unwrap();
        let id = keep_row(&store, "keep", &f.id, before);
        let done = undo_ok(&store, &handles, id).await;
        assert!(done.contains("앞 이름"), "{done}");
        assert_eq!(kept_title(), Some(("처음 제목".into(), "처음 설명".into())));

        // 보관함에서 뺌 -> 되돌리면 이름·설명과 함께 다시 들어간다.
        let before = before_of(&f.id);
        assert!(files.unkeep(&f.id));
        let id = keep_row(&store, "unkeep", &f.id, before);
        assert!(files.kept().is_empty());
        let done = undo_ok(&store, &handles, id).await;
        assert!(done.contains("다시 보관함"), "{done}");
        assert_eq!(kept_title(), Some(("처음 제목".into(), "처음 설명".into())));
        assert_second_refused(&store, &handles, id).await;

        // 되돌릴 상태가 이미 달라졌거나 파일이 없으면 성공이라 하지 않는다: 보관 줄의 파일이 지워졌다 / 이미 보관함에 없다.
        let g = files
            .create("other.txt", "내용", Some(RUN), Utc::now())
            .unwrap();
        let id_first_keep = {
            files.keep(&g.id, "g", "", Utc::now()).unwrap();
            keep_row(&store, "keep", &g.id, None)
        };
        assert!(files.unkeep(&g.id), "사용자가 먼저 보관함에서 뺐다");
        undo_refused(&store, &handles, id_first_keep, "이미 보관함에 없다").await;
        files.keep(&g.id, "g", "", Utc::now()).unwrap();
        let id_rekeep = keep_row(
            &store,
            "keep",
            &g.id,
            Some(json!({"title": "앞", "note": ""})),
        );
        store.lock().unwrap().delete_file(&g.id).unwrap();
        undo_refused(&store, &handles, id_rekeep, "지워졌다").await;
        let id_unkeep = keep_row(
            &store,
            "unkeep",
            &g.id,
            Some(json!({"title": "앞", "note": ""})),
        );
        undo_refused(&store, &handles, id_unkeep, "지워졌다").await;
        let _ = std::fs::remove_dir_all(dir);
    }

    // ---- 상황판 ----

    /// situation_update 처리기: 고치기 전 항목을 읽어 두고, 고친 항목의 고친 때와 함께 적는다. 사람 없는 실행이라
    /// 고칠 때 외부 글 출처로 본다(tainted).
    fn situation_update_row(
        store: &Arc<Mutex<Store>>,
        id: &str,
        summary: Option<&str>,
        hours: Option<f64>,
        links: Option<Vec<String>>,
        at: DateTime<Utc>,
    ) -> i64 {
        let (before, after) = {
            let s = store.lock().unwrap();
            let before = s.situation_item(id).unwrap().expect("항목");
            let args = crate::situation::UpdateArgs {
                id,
                summary,
                hours,
                links,
            };
            let after = crate::situation::update(&s, &args, true, at, tz()).unwrap();
            (before, after)
        };
        ledger(
            store,
            "situation_update",
            Item::Upkeep,
            Some(json!({
                "kind": "situation",
                "op": "update",
                "id": after.id,
                "before": before,
                "updated_at": after.updated_at,
            })),
        )
    }

    /// 고친 상황판 항목은 앞 글·시한·연결로 돌아간다(외부 글 출처 표시는 남는다).
    #[tokio::test]
    async fn situation_update_restores_summary_expiry_and_links() {
        let store = open();
        let handles = Handles::default();
        let item = {
            let s = store.lock().unwrap();
            crate::situation::add(
                &s,
                &crate::situation::AddArgs {
                    kind: "concern",
                    summary: "걱정",
                    hours: None,
                    links: vec!["goal:goal-1".into()],
                },
                Some(RUN),
                false,
                false,
                t0(),
                tz(),
            )
            .unwrap()
        };
        assert!(item.expires_at.is_some() && !item.tainted);
        let sit = || {
            store
                .lock()
                .unwrap()
                .situation_item(&item.id)
                .unwrap()
                .expect("항목")
        };

        let id = situation_update_row(
            &store,
            &item.id,
            Some("걱정이 풀림"),
            Some(5.0),
            Some(Vec::new()),
            t0() + Duration::hours(1),
        );
        let changed = sit();
        assert_eq!(changed.summary, "걱정이 풀림");
        assert_ne!(changed.expires_at, item.expires_at);
        assert!(changed.links.is_empty());
        assert!(
            changed.tainted,
            "사람 없는 실행이 고치면 외부 글 출처가 된다"
        );

        let done = undo_ok(&store, &handles, id).await;
        assert!(done.contains(&item.id), "{done}");
        let back = sit();
        assert_eq!(back.summary, "걱정");
        assert_eq!(back.expires_at, item.expires_at);
        assert_eq!(back.links, vec!["goal:goal-1".to_owned()]);
        assert!(
            back.tainted,
            "되돌려도 외부 글 출처 표시는 남는다(깨끗해지지 않는 쪽이 안전하다)"
        );
        assert_second_refused(&store, &handles, id).await;
    }

    /// 그 뒤에 다시 고쳐졌으면 하지 않고(마지막 줄부터 차례로 되돌린다), 닫힌 항목도 하지 않는다.
    #[tokio::test]
    async fn situation_update_is_refused_after_a_later_edit_or_close() {
        let store = open();
        let handles = Handles::default();
        let item = {
            let s = store.lock().unwrap();
            crate::situation::add(
                &s,
                &crate::situation::AddArgs {
                    kind: "waiting",
                    summary: "택배가 오는 중",
                    hours: None,
                    links: Vec::new(),
                },
                Some(RUN),
                false,
                false,
                t0(),
                tz(),
            )
            .unwrap()
        };
        let summary = || {
            store
                .lock()
                .unwrap()
                .situation_item(&item.id)
                .unwrap()
                .expect("항목")
                .summary
        };
        let first = situation_update_row(
            &store,
            &item.id,
            Some("택배가 도착함"),
            None,
            None,
            t0() + Duration::hours(1),
        );
        let second = situation_update_row(
            &store,
            &item.id,
            Some("택배 수령 확인 필요"),
            None,
            None,
            t0() + Duration::hours(2),
        );
        undo_refused(&store, &handles, first, "그 뒤에 다시 고쳐져").await;
        assert_eq!(summary(), "택배 수령 확인 필요");
        undo_ok(&store, &handles, second).await;
        assert_eq!(summary(), "택배가 도착함");

        let last = situation_update_row(
            &store,
            &item.id,
            Some("다시"),
            None,
            None,
            t0() + Duration::hours(3),
        );
        store
            .lock()
            .unwrap()
            .close_situation(&item.id, "resolved", t0() + Duration::hours(4))
            .unwrap();
        undo_refused(&store, &handles, last, "열린 상황판 항목이 아니다").await;
    }

    // ---- 의제 ----

    /// agenda_add 처리기와 같은 함수로 사람 없는 실행이 넣는다. 장부는 그 함수가 적는다. (항목 ID, 장부 줄)
    fn agenda_add_row(store: &Arc<Mutex<Store>>, title: &str, at: DateTime<Utc>) -> (String, i64) {
        let out = crate::agenda::add(
            &store.lock().unwrap(),
            tz(),
            Some(RUN),
            false,
            &crate::agenda::AgendaAdd {
                title: title.into(),
                next_step: Some("첫 걸음".into()),
                ..Default::default()
            },
            at,
        );
        assert!(out.starts_with("의제에 넣었다"), "{out}");
        let r = last_row(store);
        assert_eq!((r.tool.as_str(), r.item.as_str()), ("agenda_add", "agenda"));
        let data: Value = serde_json::from_str(r.undo.as_deref().expect("되돌릴 자료")).unwrap();
        assert_eq!(
            (data["kind"].as_str(), data["op"].as_str()),
            (Some("agenda"), Some("add"))
        );
        (data["id"].as_str().unwrap().to_owned(), r.id)
    }

    /// agenda_update 처리기와 같은 함수로 사람 없는 실행이 고친다. 장부 줄을 돌려준다.
    fn agenda_update_row(
        store: &Arc<Mutex<Store>>,
        args: crate::agenda::AgendaUpdate,
        at: DateTime<Utc>,
    ) -> i64 {
        let out = crate::agenda::update(&store.lock().unwrap(), tz(), Some(RUN), false, &args, at);
        assert!(
            out.starts_with("고쳤다") || out.starts_with("닫았다"),
            "{out}"
        );
        let r = last_row(store);
        assert_eq!(r.tool, "agenda_update");
        r.id
    }

    fn agenda(store: &Arc<Mutex<Store>>, id: &str) -> lucia_store::AgendaItem {
        store
            .lock()
            .unwrap()
            .agenda_item(id)
            .unwrap()
            .expect("의제")
    }

    /// 넣은 의제는 접어서(dropped) 되돌리고, 두 번은 하지 않는다.
    #[tokio::test]
    async fn agenda_add_is_undone_by_dropping_the_item() {
        let store = open();
        let handles = Handles::default();
        let (id, row_id) = agenda_add_row(&store, "보고서 초안 챙기기", t0());
        let item = agenda(&store, &id);
        assert!(
            item.is_open() && item.tainted,
            "사람 없는 실행이 넣은 것은 외부 글 출처"
        );
        // 순서 바꾸기는 고친 때를 건드리지 않아 되돌리기를 막지 않는다.
        agenda_add_row(&store, "다른 일", t0());
        assert!(store.lock().unwrap().agenda_move(&id, false).unwrap());

        let done = undo_ok(&store, &handles, row_id).await;
        assert!(done.contains(&id), "{done}");
        let back = agenda(&store, &id);
        assert_eq!(back.status, "dropped");
        assert!(back.closed_at.is_some() && !back.is_open());
        assert_second_refused(&store, &handles, row_id).await;
    }

    /// 넣은 뒤에 다시 고쳐졌거나 이미 닫혔으면 접지 않는다(줄은 열린 채 남는다).
    #[tokio::test]
    async fn agenda_add_is_refused_after_a_later_edit_or_close() {
        let store = open();
        let handles = Handles::default();
        let (edited, edited_row) = agenda_add_row(&store, "고쳐질 일", t0());
        agenda_update_row(
            &store,
            crate::agenda::AgendaUpdate {
                id: edited.clone(),
                next_step: Some("둘째 걸음".into()),
                ..Default::default()
            },
            t0() + Duration::hours(1),
        );
        undo_refused(&store, &handles, edited_row, "그 뒤에 다시 고쳐져").await;
        let still = agenda(&store, &edited);
        assert!(still.is_open());
        assert_eq!(still.next_step, "둘째 걸음");

        let (closed, closed_row) = agenda_add_row(&store, "사용자가 닫을 일", t0());
        crate::agenda::close_by_user(
            &store.lock().unwrap(),
            &closed,
            "done",
            t0() + Duration::hours(1),
        )
        .unwrap();
        undo_refused(&store, &handles, closed_row, "이미 닫힌 의제").await;
        assert_eq!(agenda(&store, &closed).status, "done");
    }

    /// 고친 의제는 모든 칸이 앞 값으로 돌아가고(닫은 것은 다시 열린다), 외부 글 출처 표시는 남는다.
    #[tokio::test]
    async fn agenda_update_restores_every_field_and_keeps_the_taint() {
        let store = open();
        let handles = Handles::default();
        // 사람이 대화 중에 넣은 것(외부 글 출처 아님, 장부 없음).
        let out = crate::agenda::add(
            &store.lock().unwrap(),
            tz(),
            Some("chat-1"),
            true,
            &crate::agenda::AgendaAdd {
                title: "이사 준비".into(),
                why: Some("다음 달 이사".into()),
                next_step: Some("견적 받기".into()),
                review_at: Some("2026-12-10 09:00".into()),
                wake: Some(vec![crate::agenda::WakeArg {
                    kind: "present".into(),
                    ..Default::default()
                }]),
                links: Some(vec!["goal:goal-1".into()]),
                note: Some("업체 세 곳".into()),
            },
            t0(),
        );
        assert!(out.starts_with("의제에 넣었다"), "{out}");
        let original = store.lock().unwrap().agenda_open().unwrap().remove(0);
        assert!(!original.tainted);

        let id = agenda_update_row(
            &store,
            crate::agenda::AgendaUpdate {
                id: original.id.clone(),
                title: Some("이사 준비(견적 끝)".into()),
                why: Some("이사 날짜가 정해짐".into()),
                next_step: Some("계약".into()),
                status: Some("doing".into()),
                review_at: Some(String::new()),
                wake: Some(vec![crate::agenda::WakeArg {
                    kind: "deadline".into(),
                    at: Some("2026-12-20 18:00".into()),
                    before_hours: Some(24),
                    ..Default::default()
                }]),
                links: Some(Vec::new()),
                note: Some("한 곳으로 정함".into()),
            },
            t0() + Duration::hours(1),
        );
        let changed = agenda(&store, &original.id);
        assert_eq!(changed.status, "doing");
        assert_eq!(changed.review_at, None);
        assert!(
            changed.tainted,
            "사람 없는 실행이 고치면 외부 글 출처가 된다"
        );

        let done = undo_ok(&store, &handles, id).await;
        assert!(done.contains(&original.id), "{done}");
        let back = agenda(&store, &original.id);
        assert_eq!(
            (
                &back.title,
                &back.why,
                &back.next_step,
                &back.status,
                back.review_at,
                &back.wake,
                &back.links,
                &back.note
            ),
            (
                &original.title,
                &original.why,
                &original.next_step,
                &original.status,
                original.review_at,
                &original.wake,
                &original.links,
                &original.note
            )
        );
        assert!(back.tainted, "되돌려도 외부 글 출처 표시는 남는다");
        assert_second_refused(&store, &handles, id).await;

        // 닫은 고치기를 되돌리면 다시 열린다.
        let close = agenda_update_row(
            &store,
            crate::agenda::AgendaUpdate {
                id: original.id.clone(),
                status: Some("done".into()),
                ..Default::default()
            },
            t0() + Duration::hours(2),
        );
        assert!(agenda(&store, &original.id).closed_at.is_some());
        undo_ok(&store, &handles, close).await;
        let reopened = agenda(&store, &original.id);
        assert_eq!(reopened.status, "planned");
        assert!(reopened.is_open() && reopened.closed_at.is_none());
    }

    /// 그 뒤에 다시 고쳐졌으면 덮어쓰지 않는다(마지막 줄부터 차례로 되돌린다).
    #[tokio::test]
    async fn agenda_update_is_refused_after_a_later_edit() {
        let store = open();
        let handles = Handles::default();
        let (id, _) = agenda_add_row(&store, "답장 기다리기", t0());
        let step = |s: &str| crate::agenda::AgendaUpdate {
            id: id.clone(),
            next_step: Some(s.into()),
            ..Default::default()
        };
        let first = agenda_update_row(&store, step("답장 확인"), t0() + Duration::hours(1));
        let second = agenda_update_row(&store, step("다시 묻기"), t0() + Duration::hours(2));
        undo_refused(&store, &handles, first, "그 뒤에 다시 고쳐져").await;
        assert_eq!(agenda(&store, &id).next_step, "다시 묻기");
        undo_ok(&store, &handles, second).await;
        assert_eq!(agenda(&store, &id).next_step, "답장 확인");
        // 사용자가 지운 항목은 되돌릴 것이 없다.
        let third = agenda_update_row(&store, step("마지막"), t0() + Duration::hours(3));
        crate::agenda::close_by_user(
            &store.lock().unwrap(),
            &id,
            "dropped",
            t0() + Duration::hours(4),
        )
        .unwrap();
        undo_refused(&store, &handles, third, "그 뒤에 다시 고쳐져").await;
        crate::agenda::delete_by_user(&store.lock().unwrap(), &id, t0() + Duration::hours(5))
            .unwrap();
        undo_refused(&store, &handles, third, "지워졌다").await;
    }

    // ---- 후속 조치, 마감 챙기기 ----

    /// 처리기와 같은 함수로 만든다: 장부는 그 함수가 ACTOR(사람 없는 실행)가 있을 때 스스로 적는다.
    fn make_followup(store: &Arc<Mutex<Store>>, task: &str, now: DateTime<Utc>) -> String {
        crate::bounds::ACTOR.sync_scope(actor(), || {
            let s = store.lock().unwrap();
            crate::autonomy::create_followup(
                &s,
                &crate::autonomy::FollowupRequest {
                    when: String::new(),
                    task: task.into(),
                    detail: String::new(),
                    conversation: None,
                    run_id: Some(RUN.into()),
                    origin: "background".into(),
                },
                now + Duration::days(1),
                tz(),
                now,
            )
            .unwrap()
        })
    }

    /// 만든 후속 조치는 취소되고 발사 스케줄도 꺼진다. 이미 닫힌 것은 하지 않는다.
    #[tokio::test]
    async fn followup_create_is_cancelled_and_its_schedule_disarmed() {
        let store = open();
        let handles = Handles::default();
        let now = Utc::now();
        let f = make_followup(&store, "원서 접수 확인", now);
        let r = last_row(&store);
        assert_eq!(r.tool, "followup_create");
        let on = store.lock().unwrap().schedule(&f).unwrap().unwrap();
        assert!(on.enabled && on.next_due_at.is_some());

        let done = undo_ok(&store, &handles, r.id).await;
        assert!(done.contains(&f), "{done}");
        let got = store.lock().unwrap().followup(&f).unwrap().unwrap();
        assert_eq!(got.status, lucia_store::FollowupStatus::Cancelled);
        let off = store.lock().unwrap().schedule(&f).unwrap().unwrap();
        assert!(
            !off.enabled && off.next_due_at.is_none(),
            "발사 스케줄이 꺼진다"
        );
        assert_second_refused(&store, &handles, r.id).await;

        // 그 사이 끝난 후속 조치.
        let g = make_followup(&store, "메일 확인", now);
        let r = last_row(&store);
        store
            .lock()
            .unwrap()
            .close_followup(&g, lucia_store::FollowupStatus::Done, "함", now)
            .unwrap();
        undo_refused(&store, &handles, r.id, "이미 닫힌 후속 조치").await;
        assert_eq!(
            store.lock().unwrap().followup(&g).unwrap().unwrap().status,
            lucia_store::FollowupStatus::Done
        );
    }

    fn make_nudge(store: &Arc<Mutex<Store>>, title: &str, due: &str) -> String {
        let out = crate::bounds::ACTOR.sync_scope(actor(), || {
            let s = store.lock().unwrap();
            crate::attention::create(
                &s,
                &crate::attention::NudgeCreate {
                    title: title.into(),
                    due: due.into(),
                    note: None,
                },
                Some(RUN),
                None,
                t0(),
                tz(),
            )
        });
        assert!(out.contains("마감을 챙긴다"), "{out}");
        store
            .lock()
            .unwrap()
            .open_nudges()
            .unwrap()
            .into_iter()
            .find(|n| n.title == title)
            .expect("마감")
            .id
    }

    /// 만든 마감 챙기기는 내려놓는다(dropped). 이미 닫힌 것은 하지 않는다.
    #[tokio::test]
    async fn nudge_create_is_dropped() {
        let store = open();
        let handles = Handles::default();
        let id = make_nudge(&store, "장학금 신청서 제출", "2026-12-10 18:00");
        let r = last_row(&store);
        assert_eq!(r.tool, "nudge_create");

        let done = undo_ok(&store, &handles, r.id).await;
        assert!(done.contains(&id), "{done}");
        let n = store.lock().unwrap().nudge(&id).unwrap().unwrap();
        assert_eq!(n.status, "dropped");
        assert!(store.lock().unwrap().open_nudges().unwrap().is_empty());
        assert_second_refused(&store, &handles, r.id).await;

        let other = make_nudge(&store, "세금 납부", "2026-12-12 18:00");
        let r = last_row(&store);
        store
            .lock()
            .unwrap()
            .close_nudge(&other, "done", t0())
            .unwrap();
        undo_refused(&store, &handles, r.id, "이미 닫힌 마감").await;
        assert_eq!(
            store.lock().unwrap().nudge(&other).unwrap().unwrap().status,
            "done"
        );
    }

    // ---- 목표 ----

    fn local(at: DateTime<Utc>) -> String {
        at.with_timezone(&tz()).format("%Y-%m-%d %H:%M").to_string()
    }

    /// 사람 없는 목표 점검이 목표를 고친다(처리기와 같은 `goals::update`: 장부는 그 함수가 적는다).
    fn goal_update(
        store: &Arc<Mutex<Store>>,
        args: crate::goals::GoalUpdate,
        now: DateTime<Utc>,
    ) -> i64 {
        let caller = crate::goals::Caller {
            run: "goal-run-1".into(),
            human: false,
            goal: Some(args.id.clone()),
            review: true,
        };
        let text = {
            let s = store.lock().unwrap();
            crate::goals::update(&s, &caller, &args, now, tz()).0
        };
        assert!(!text.contains("않았다"), "{text}");
        last_row(store).id
    }

    fn make_goal(store: &Arc<Mutex<Store>>, title: &str, now: DateTime<Utc>) -> String {
        let s = store.lock().unwrap();
        let out = crate::goals::create(
            &s,
            &crate::goals::GoalCreate {
                title: title.into(),
                purpose: "기한 안에 끝낸다".into(),
                success: "끝났다는 확인".into(),
                deadline: Some(local(now + Duration::days(20))),
                interests: Some(vec!["입학처".into()]),
                review_every_hours: Some(12),
                kind: None,
            },
            Some("dm"),
            now,
            tz(),
        );
        assert!(out.starts_with("목표 goal-"), "{out}");
        s.goals(false)
            .unwrap()
            .into_iter()
            .find(|g| g.title == title)
            .unwrap()
            .id
    }

    /// 고친 목표는 앞 칸·상태·다음 점검(스케줄)으로 돌아가고, 진행 기록만 남긴 줄에는 되돌릴 자료가 없고, 닫힌 목표는
    /// 하지 않는다.
    #[tokio::test]
    async fn goal_update_restores_fields_status_and_review_schedule() {
        let store = open();
        let handles = Handles::default();
        let now = Utc::now();
        let goal = |id: &str| store.lock().unwrap().goal(id).unwrap().expect("목표");
        let id = make_goal(&store, "12월 원서 접수", now);
        let before = goal(&id);
        assert!(before.deadline.is_some() && before.review_every_hours == 12);

        let row_id = goal_update(
            &store,
            crate::goals::GoalUpdate {
                id: id.clone(),
                deadline: Some(String::new()),
                interests: Some(vec!["장학금".into()]),
                review_every_hours: Some(48),
                next_review: Some(local(now + Duration::days(3))),
                status: Some("waiting".into()),
                ..crate::goals::GoalUpdate::default()
            },
            now + Duration::minutes(1),
        );
        assert_eq!(row(&store, row_id).tool, "goal_update");
        let changed = goal(&id);
        assert!(changed.deadline.is_none() && changed.review_every_hours == 48);
        assert_eq!(changed.status, lucia_store::GoalStatus::Waiting);
        assert_ne!(changed.next_review_at, before.next_review_at);
        assert_ne!(changed.interests, before.interests);
        let moved = store
            .lock()
            .unwrap()
            .schedule(&crate::goals::schedule_id(&id))
            .unwrap()
            .unwrap();
        assert_eq!(moved.next_due_at, changed.next_review_at);

        let done = undo_ok(&store, &handles, row_id).await;
        assert!(done.contains("앞 상태"), "{done}");
        let back = goal(&id);
        assert_eq!(back.deadline, before.deadline);
        assert_eq!(back.interests, before.interests);
        assert_eq!(back.review_every_hours, before.review_every_hours);
        assert_eq!(back.status, before.status);
        assert_eq!(back.next_review_at, before.next_review_at);
        let armed = store
            .lock()
            .unwrap()
            .schedule(&crate::goals::schedule_id(&id))
            .unwrap()
            .unwrap();
        assert!(armed.enabled, "점검 스케줄이 앞 시각으로 다시 걸린다");
        assert_eq!(armed.next_due_at, before.next_review_at);
        assert_second_refused(&store, &handles, row_id).await;

        // 진행 기록만 남긴 고침은 되돌릴 자료가 없다.
        let note_only = goal_update(
            &store,
            crate::goals::GoalUpdate {
                id: id.clone(),
                note: Some("원서 양식을 받아 옴".into()),
                ..crate::goals::GoalUpdate::default()
            },
            now + Duration::minutes(4),
        );
        assert!(row(&store, note_only).undo.is_none());
        undo_refused(&store, &handles, note_only, "되돌릴 자료가 없는").await;

        // 닫힌 목표.
        let last = goal_update(
            &store,
            crate::goals::GoalUpdate {
                id: id.clone(),
                review_every_hours: Some(96),
                ..crate::goals::GoalUpdate::default()
            },
            now + Duration::minutes(5),
        );
        store
            .lock()
            .unwrap()
            .set_goal_status(
                &id,
                lucia_store::GoalStatus::Done,
                now + Duration::minutes(6),
            )
            .unwrap();
        undo_refused(&store, &handles, last, "열린 목표가 아니다").await;
    }

    /// 앞 점검 시각이 이미 지났을 때(그 점검은 벌써 돌았다) 다음 점검을 옮긴 고침을 되돌리면, 다음 점검은 옮긴 때에
    /// 그대로 둔다: 지난 시각으로 돌리면 목표와 스케줄이 갈라지고, 지난 시각에 다시 걸면 한 점검이 또 돈다.
    #[tokio::test]
    async fn goal_update_with_an_overdue_review_time_keeps_the_moved_review() {
        let store = open();
        let handles = Handles::default();
        let now = Utc::now();
        let id = make_goal(&store, "지난 점검", now - Duration::days(2));
        let before = store.lock().unwrap().goal(&id).unwrap().unwrap();
        assert!(
            before.next_review_at.unwrap() < now,
            "점검 시각이 이미 지났다"
        );
        let row_id = goal_update(
            &store,
            crate::goals::GoalUpdate {
                id: id.clone(),
                next_review: Some(local(now + Duration::days(3))),
                ..crate::goals::GoalUpdate::default()
            },
            now,
        );
        undo_ok(&store, &handles, row_id).await;
        let back = store.lock().unwrap().goal(&id).unwrap().unwrap();
        let armed = store
            .lock()
            .unwrap()
            .schedule(&crate::goals::schedule_id(&id))
            .unwrap()
            .unwrap();
        assert!(
            back.next_review_at.unwrap() > now,
            "지난 시각으로 돌리지 않는다"
        );
        assert_eq!(
            armed.next_due_at, back.next_review_at,
            "목표의 다음 점검 시각과 스케줄이 같은 시각을 가리켜야 한다"
        );
    }

    /// 그 뒤에 다시 고쳐진 목표는 되돌리지 않는다(마지막 줄부터 차례로 되돌린다).
    #[tokio::test]
    async fn goal_update_is_refused_after_a_later_edit() {
        let store = open();
        let handles = Handles::default();
        let now = Utc::now();
        let id = make_goal(&store, "운동 습관", now);
        let hours = || {
            store
                .lock()
                .unwrap()
                .goal(&id)
                .unwrap()
                .expect("목표")
                .review_every_hours
        };
        let update = |hours: i64, minutes: i64| {
            goal_update(
                &store,
                crate::goals::GoalUpdate {
                    id: id.clone(),
                    review_every_hours: Some(hours),
                    ..crate::goals::GoalUpdate::default()
                },
                now + Duration::minutes(minutes),
            )
        };
        let first = update(48, 1);
        let second = update(72, 2);
        undo_refused(&store, &handles, first, "그 뒤에 다시 고쳐져").await;
        assert_eq!(hours(), 72);
        undo_ok(&store, &handles, second).await;
        assert_eq!(hours(), 48);
    }

    // ---- 루틴 ----

    fn scripts(store: &Arc<Mutex<Store>>) -> crate::script::tools::ScriptAccess {
        crate::script::tools::ScriptAccess {
            runner: None,
            store: store.clone(),
            posts: None,
            tz: tz(),
            chat_timeout: std::time::Duration::from_secs(20),
            routine_timeout: std::time::Duration::from_secs(20),
            packages: None,
        }
    }

    /// 목표 점검이 자기 목표의 루틴을 만드는 길(정해진 일: `RoutineMode::Builtin`)이라 장부에 적힌다. 스크립트 없는 루틴은 실행기
    /// 없이 만들어진다. 루틴 ID를 돌려준다.
    async fn make_routine(store: &Arc<Mutex<Store>>, spec: Value) -> String {
        let args: crate::script::tools::RoutineCreate = serde_json::from_value(spec).unwrap();
        let out = crate::bounds::ACTOR
            .scope(
                actor(),
                scripts(store).routine_create_as(
                    RUN,
                    args,
                    crate::script::tools::RoutineMode::Builtin,
                ),
            )
            .await;
        assert!(out.contains("만들고 켰다"), "{out}");
        store
            .lock()
            .unwrap()
            .routines()
            .unwrap()
            .pop()
            .expect("루틴")
            .id
    }

    async fn routine_update(store: &Arc<Mutex<Store>>, spec: Value) {
        let args: crate::script::tools::RoutineUpdate = serde_json::from_value(spec).unwrap();
        let out = crate::bounds::ACTOR
            .scope(actor(), scripts(store).routine_update_as(RUN, args, true))
            .await;
        assert!(out.starts_with("고쳤다"), "{out}");
    }

    fn routine_of(store: &Arc<Mutex<Store>>, id: &str) -> lucia_store::Routine {
        store.lock().unwrap().routine(id).unwrap().expect("루틴")
    }

    fn armed(store: &Arc<Mutex<Store>>, id: &str) -> bool {
        store
            .lock()
            .unwrap()
            .schedule(id)
            .unwrap()
            .is_some_and(|s| s.enabled && s.next_due_at.is_some())
    }

    /// 만든 루틴은 스케줄을 끄고 지운다.
    #[tokio::test]
    async fn routine_create_is_removed_and_disarmed() {
        let store = open();
        let handles = Handles::default();
        let id = make_routine(
            &store,
            json!({"name": "과제 메일 확인", "task": "새 과제 메일을 요약해 알린다", "cron": "0 9 * * *"}),
        )
        .await;
        let r = last_row(&store);
        assert_eq!(
            (r.tool.as_str(), r.level.as_str()),
            ("routine_create", "builtin")
        );
        assert!(armed(&store, &id));

        let done = undo_ok(&store, &handles, r.id).await;
        assert!(done.contains(&id), "{done}");
        assert!(store.lock().unwrap().routine(&id).unwrap().is_none());
        assert!(!armed(&store, &id), "스케줄도 꺼진다");
        assert_second_refused(&store, &handles, r.id).await;

        // 이미 지워진 루틴.
        let id = make_routine(
            &store,
            json!({"name": "다른 루틴", "task": "확인한다", "cron": "0 10 * * *"}),
        )
        .await;
        let r = last_row(&store);
        store.lock().unwrap().delete_routine(&id).unwrap();
        undo_refused(&store, &handles, r.id, "이미 지워졌다").await;
    }

    /// 고친 루틴은 앞 칸(이름·언제·할 일·입력·기한)과 상태·스케줄로 돌아간다. 그 뒤에 다시 고쳐졌으면 하지 않는다.
    #[tokio::test]
    async fn routine_update_restores_the_fields_status_and_schedule() {
        let store = open();
        let handles = Handles::default();
        let until = local(Utc::now() + Duration::days(60));
        let id = make_routine(
            &store,
            json!({
                "name": "과제 메일 확인",
                "task": "새 과제 메일을 요약해 알린다",
                "cron": "0 9 * * *",
                "input": {"label": "과제"},
                "until": until,
            }),
        )
        .await;
        let before = routine_of(&store, &id);
        assert!(before.until.is_some());

        routine_update(
            &store,
            json!({
                "id": id,
                "name": "이름을 바꿈",
                "task": "다른 할 일",
                "every_minutes": 120,
                "between": "09:00-21:00",
                "until": "",
                "input": {"label": "바뀜"},
                "state": "pause",
            }),
        )
        .await;
        let r = last_row(&store);
        assert_eq!(r.tool, "routine_update");
        let changed = routine_of(&store, &id);
        assert_eq!(changed.status, lucia_store::RoutineStatus::Paused);
        assert_eq!(changed.name, "이름을 바꿈");
        assert!(changed.until.is_none());
        assert!(!armed(&store, &id));

        let done = undo_ok(&store, &handles, r.id).await;
        assert!(done.contains("앞 상태"), "{done}");
        let back = routine_of(&store, &id);
        assert_eq!(back.name, before.name);
        assert_eq!(back.trigger, before.trigger);
        assert_eq!(back.task, before.task);
        assert_eq!(back.input, before.input);
        assert_eq!(back.until, before.until);
        assert_eq!(back.script, before.script);
        assert_eq!(back.tools, before.tools);
        assert_eq!(back.status, lucia_store::RoutineStatus::Active);
        assert!(armed(&store, &id), "켜진 루틴의 스케줄이 다시 걸린다");
        assert_second_refused(&store, &handles, r.id).await;

        // 언제를 바꾼 것(간격+시간대, 새 변화)도 되돌아온다.
        for (when, label) in [
            (
                json!({"every_minutes": 90, "between": "08:00-22:00"}),
                "간격",
            ),
            (json!({"on_change": "gmail"}), "새 변화"),
        ] {
            let mut spec = json!({"id": id, "name": label});
            for (k, v) in when.as_object().unwrap() {
                spec[k] = v.clone();
            }
            routine_update(&store, spec).await;
            let r = last_row(&store);
            assert_ne!(routine_of(&store, &id).trigger, before.trigger, "{label}");
            undo_ok(&store, &handles, r.id).await;
            let back = routine_of(&store, &id);
            assert_eq!(
                (&back.trigger, &back.name),
                (&before.trigger, &before.name),
                "{label}"
            );
        }

        // 그 뒤에 다시 고쳐졌다(다른 곳에서 한 시간 뒤에 상태를 바꿨다).
        routine_update(&store, json!({"id": id, "task": "또 바꿈"})).await;
        let r = last_row(&store);
        store
            .lock()
            .unwrap()
            .set_routine_status(
                &id,
                lucia_store::RoutineStatus::Paused,
                Utc::now() + Duration::hours(1),
            )
            .unwrap();
        undo_refused(&store, &handles, r.id, "그 뒤에 다시 고쳐져").await;
        assert_eq!(routine_of(&store, &id).task, "또 바꿈");
    }

    /// 지운 루틴은 같은 ID로 다시 만들어 켠다(스크립트가 남긴 상태는 새로 시작한다). 같은 ID가 이미 있으면 하지 않는다.
    #[tokio::test]
    async fn routine_delete_is_recreated_with_the_same_id() {
        let store = open();
        let handles = Handles::default();
        let until = local(Utc::now() + Duration::days(60));
        let id = make_routine(
            &store,
            json!({
                "name": "저녁 확인",
                "task": "저녁에 새 소식을 알린다",
                "every_minutes": 180,
                "between": "18:00-23:00",
                "input": {"q": "소식"},
                "until": until,
            }),
        )
        .await;
        let before = routine_of(&store, &id);
        let delete = |id: &str| {
            let args = crate::script::tools::RoutineDelete {
                id: id.to_owned(),
                reason: "그만".into(),
            };
            let out = crate::bounds::ACTOR.sync_scope(actor(), || {
                scripts(&store).routine_delete_as(RUN, args, true)
            });
            assert!(out.contains("지웠다"), "{out}");
            last_row(&store)
        };
        let r = delete(&id);
        assert_eq!(r.tool, "routine_delete");
        assert!(store.lock().unwrap().routine(&id).unwrap().is_none());
        assert!(!armed(&store, &id));

        let done = undo_ok(&store, &handles, r.id).await;
        assert!(done.contains("다시 만들었다"), "{done}");
        let back = routine_of(&store, &id);
        assert_eq!(back.name, before.name);
        assert_eq!(back.trigger, before.trigger);
        assert_eq!(back.task, before.task);
        assert_eq!(back.input, before.input);
        assert_eq!(back.until, before.until);
        assert_eq!(back.status, lucia_store::RoutineStatus::Active);
        assert!(armed(&store, &id), "다시 만든 루틴이 켜진다");
        assert_second_refused(&store, &handles, r.id).await;

        // 같은 ID의 루틴이 이미 있다.
        let r = delete(&id);
        store
            .lock()
            .unwrap()
            .create_routine(
                &id,
                &lucia_store::NewRoutine {
                    name: "같은 ID",
                    trigger: &lucia_store::Trigger::Cron("0 9 * * *".into()),
                    task: "무언가",
                    script: None,
                    tools: &[],
                    input: &json!({}),
                    status: lucia_store::RoutineStatus::Paused,
                    conversation: None,
                    until: None,
                },
                Utc::now(),
            )
            .unwrap()
            .unwrap();
        undo_refused(&store, &handles, r.id, "같은 ID의 루틴이 이미 있다").await;
        assert_eq!(routine_of(&store, &id).name, "같은 ID");
    }

    // ---- 스킬 ----

    /// skill_save 처리기가 새 스킬을 남기는 대로(저장소 함수와 발자국). 새 개정 번호를 돌려준다.
    fn save_skill(store: &Arc<Mutex<Store>>, slug: &str, revision: Option<i64>, body: &str) -> i64 {
        let footprint = json!({"tools": [], "hosts": []});
        let mut s = store.lock().unwrap();
        let saved = s
            .save_skill(
                &lucia_store::SkillWrite {
                    slug,
                    title: "과제 메일 요약",
                    description: "새 과제 메일을 요약하는 절차",
                    body,
                    script: None,
                },
                revision,
                &lucia_store::SkillOrigin {
                    status: lucia_store::SkillStatus::Trial,
                    source: "retro",
                    task_id: None,
                    footprint: &footprint,
                },
                "agent",
                "회고",
                t0(),
            )
            .unwrap()
            .unwrap();
        if revision.is_none() {
            s.set_skill_footprint(slug, &footprint, t0()).unwrap();
        }
        saved
    }

    /// 새로 만든 스킬은 보관(꺼짐)하고, 그 뒤에 고쳐졌으면 하지 않는다. 고친 스킬은 되돌릴 자료가 없다.
    #[tokio::test]
    async fn skill_created_is_archived_and_edits_have_no_undo() {
        let store = open();
        let handles = Handles::default();
        let skill = |slug: &str| store.lock().unwrap().skill(slug).unwrap().expect("스킬");
        let skill_row = |slug: &str, saved: i64, existing: bool| {
            ledger(
                &store,
                "skill_save",
                Item::SkillSave,
                (!existing).then(
                    || json!({"kind": "skill", "slug": slug, "revision": saved, "created": true}),
                ),
            )
        };

        let saved = save_skill(&store, "mail-summary", None, "1. 메일을 읽는다");
        let id = skill_row("mail-summary", saved, false);
        assert_eq!(
            skill("mail-summary").status,
            lucia_store::SkillStatus::Trial
        );
        let done = undo_ok(&store, &handles, id).await;
        assert!(done.contains("mail-summary"), "{done}");
        assert_eq!(
            skill("mail-summary").status,
            lucia_store::SkillStatus::Archived
        );
        assert_second_refused(&store, &handles, id).await;

        // 만든 뒤 다시 고쳐졌다.
        let saved = save_skill(&store, "unread", None, "1. 안 읽은 메일을 센다");
        let id = skill_row("unread", saved, false);
        let edited = save_skill(
            &store,
            "unread",
            Some(saved),
            "1. 안 읽은 메일을 세고 알린다",
        );
        undo_refused(&store, &handles, id, "그 뒤에 다시 고쳐져").await;
        assert_eq!(skill("unread").revision, edited);
        assert_ne!(skill("unread").status, lucia_store::SkillStatus::Archived);

        // 고친 스킬의 줄에는 되돌릴 자료를 두지 않는다(처리기).
        let id = skill_row("unread", edited, true);
        assert!(row(&store, id).undo.is_none());
        undo_refused(&store, &handles, id, "되돌릴 자료가 없는").await;
    }

    // ---- 캘린더 ----

    /// 부른 것을 적어 두는 가짜 캘린더. fail이면 Google이 거절한 것처럼 돌려준다.
    #[derive(Default)]
    struct FakeCalendar {
        calls: Mutex<Vec<(String, Option<String>, Value)>>,
        fail: bool,
    }

    impl crate::calendar::CalendarExec for FakeCalendar {
        fn apply<'a>(
            &'a self,
            op: &'a str,
            event: Option<&'a str>,
            body: &'a Value,
        ) -> crate::browser::BoxFut<'a, Result<Option<Value>, String>> {
            Box::pin(async move {
                self.calls.lock().unwrap().push((
                    op.to_owned(),
                    event.map(str::to_owned),
                    body.clone(),
                ));
                if self.fail {
                    Err("Google이 거절했다".to_owned())
                } else {
                    Ok(None)
                }
            })
        }
    }

    /// calendar.rs의 done()이 적는 되돌릴 자료: 만든 일정은 before가 null, 고친 일정은 고치기 전 Google 일정.
    fn calendar_row(
        store: &Arc<Mutex<Store>>,
        op: &str,
        event: &str,
        before: Option<&Value>,
    ) -> i64 {
        ledger(
            store,
            if op == "create" {
                "calendar_create"
            } else {
                "calendar_update"
            },
            Item::CalendarOwn,
            Some(json!({"kind": "calendar", "op": op, "event": event, "before": before})),
        )
    }

    fn google_event() -> Value {
        json!({
            "id": "ev1",
            "status": "confirmed",
            "summary": "치과",
            "location": "역삼 치과",
            "start": {"dateTime": "2026-12-05T19:00:00+09:00", "timeZone": "Asia/Seoul"},
            "end": {"dateTime": "2026-12-05T20:00:00+09:00", "timeZone": "Asia/Seoul"},
        })
    }

    /// 캘린더 연결(Google)이 없으면 만든 일정도 고친 일정도 되돌리지 못하고, 줄은 열려 있다.
    #[tokio::test]
    async fn calendar_rows_need_the_calendar_handle() {
        let store = open();
        let handles = Handles::default();
        let create = calendar_row(&store, "create", "ev1", None);
        let update = calendar_row(&store, "update", "ev1", Some(&google_event()));
        for id in [create, update] {
            let why = undo_refused(&store, &handles, id, "Google 연결이 없다").await;
            assert!(why.contains("캘린더"), "{why}");
        }
    }

    /// 만든 일정은 지우고, 고친 일정은 앞 칸으로 고친다(빠진 칸은 비운다). 거절당하면 줄은 열려 있다.
    #[tokio::test]
    async fn calendar_create_and_update_go_through_the_calendar_handle() {
        let store = open();
        let fake = Arc::new(FakeCalendar::default());
        let handles = Handles {
            calendar: Some(fake.clone()),
            ..Handles::default()
        };
        let calls = || fake.calls.lock().unwrap().clone();

        let id = calendar_row(&store, "create", "ev-new", None);
        let done = undo_ok(&store, &handles, id).await;
        assert!(done.contains("지웠다"), "{done}");
        assert_eq!(
            calls(),
            vec![("delete".to_owned(), Some("ev-new".to_owned()), json!({}))]
        );
        assert_second_refused(&store, &handles, id).await;
        assert_eq!(calls().len(), 1, "두 번째는 부르지 않는다");

        let before = google_event();
        let id = calendar_row(&store, "update", "ev1", Some(&before));
        undo_ok(&store, &handles, id).await;
        assert_second_refused(&store, &handles, id).await;
        assert_eq!(calls().len(), 2, "두 번째는 부르지 않는다");
        let (op, event, body) = calls().pop().unwrap();
        assert_eq!((op.as_str(), event.as_deref()), ("update", Some("ev1")));
        assert_eq!(body["summary"], "치과");
        assert_eq!(body["location"], "역삼 치과");
        assert_eq!(body["start"], before["start"]);
        assert_eq!(body["end"], before["end"]);
        assert!(body["description"].is_null(), "앞에 없던 칸은 비운다");
        assert!(body.get("status").is_none(), "고칠 수 있는 칸만 보낸다");

        // 고치기 전 일정이 없는 줄은 하지 않는다.
        let id = calendar_row(&store, "update", "ev1", None);
        undo_refused(&store, &handles, id, "앞 일정이 없다").await;
        assert_eq!(calls().len(), 2);

        // Google이 거절하면 성공이라 하지 않는다.
        let failing = Handles {
            calendar: Some(Arc::new(FakeCalendar {
                fail: true,
                ..FakeCalendar::default()
            })),
            ..Handles::default()
        };
        let id = calendar_row(&store, "create", "ev-x", None);
        undo_refused(&store, &failing, id, "Google이 거절했다").await;
    }
}
