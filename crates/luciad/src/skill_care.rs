//! 스킬 돌보기(결정 0079 B3-나): 실패 세기, 오래됨이 된 스킬 되살리기, 평가 실행에 싣는 스킬 색인. 꿈의 코드 부분이
//! 밤마다 한다(모델과 상관없이). 비슷한 스킬의 합치기는 평가 실행이 제안으로만 낸다([`crate::suggestions`]).
//!
//! - 실패: 스킬을 읽은 작업이 실패로 끝났거나 사람이 완료 확인 카드에서 [아직]을 눌렀다(카드를 올리지 못해 닫힌 것과
//!   만료는 세지 않는다). 같은 작업의 같은 스킬은 한 번. 성적표에 "스킬 ○○: 최근 실패 n" 사건(중)으로 실린다.
//! - 되살리기: 오래됨이 된 뒤 이름으로 읽으려다 막힌 기록(`skill_read`, 스크립트 다리의 `skill_run`)이 있는 스킬을
//!   활성으로 되살린다(자율 장부에 되돌릴 자료와 함께: 되돌리면 다시 오래됨). 스킬 찾기 도구는 아직 없어 "찾기에 걸림"은
//!   읽으려다 막힌 것뿐이다.

use chrono::{DateTime, Duration, Utc};
use chrono_tz::Tz;
use lucia_store::{SkillStatus, Store};
use serde_json::json;

/// 성적표의 "최근 실패"를 세는 날 수.
pub const RECENT_FAILURE_DAYS: i64 = 30;
/// 평가 실행에 싣는 스킬 수.
pub const INDEX_MAX: usize = 50;

/// 꿈의 코드 부분이 스킬에 한 일.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Care {
    /// 이번에 센 실패 (스킬, 작업).
    pub failures: Vec<(String, String)>,
    /// 되살린 스킬.
    pub revived: Vec<String>,
}

impl Care {
    /// 일기에 덧붙일 글(없으면 빈 글).
    pub fn text(&self) -> String {
        let mut parts = Vec::new();
        if !self.failures.is_empty() {
            parts.push(format!("스킬 실패 {}건 셈", self.failures.len()));
        }
        if !self.revived.is_empty() {
            parts.push(format!(
                "읽으려다 막힌 오래된 스킬 {}개 되살림({})",
                self.revived.len(),
                self.revived.join(", ")
            ));
        }
        parts.join("·")
    }
}

/// 꿈마다: 실패를 세고, 막힌 기록이 있는 오래된 스킬을 되살린다. 스킬 나이 먹이기 **앞에** 부른다(되살린 스킬이 막힌
/// 때를 마지막 쓴 때로 받아 곧바로 다시 오래됨·보관이 되지 않게).
pub fn nightly(store: &Store, tz: Tz, now: DateTime<Utc>) -> Care {
    let failures = store
        .count_skill_failures(crate::approvals::KIND_TASK_DONE, now)
        .unwrap_or_else(|err| {
            tracing::warn!(%err, "스킬 실패를 세지 못했다");
            Vec::new()
        });
    if !failures.is_empty() {
        let _ = store.add_activity(
            "skill_failure",
            &crate::mask::global().mask(&format!(
                "스킬 실패: {}",
                failures
                    .iter()
                    .map(|(s, t)| format!("{s}({t})"))
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
            None,
            now,
        );
    }
    let mut revived = Vec::new();
    for (slug, n, at) in store.blocked_stale_skills().unwrap_or_default() {
        let Ok(Some(skill)) = store.skill(&slug) else {
            continue;
        };
        if !store
            .revive_skill(&slug, SkillStatus::Active, at, now)
            .unwrap_or(false)
        {
            continue;
        }
        let summary = format!("오래된 스킬 {slug}을 되살림(오래됨이 된 뒤 읽으려다 {n}번 막힘)");
        crate::bounds::record_quietly(
            store,
            tz,
            None,
            crate::bounds::Did {
                tool: "dream_skill_revive",
                item: crate::bounds::Item::SkillSave,
                summary: &summary,
                undo: Some(json!({
                    "kind": "skill_status",
                    "op": "revive",
                    "slug": slug,
                    "status": SkillStatus::Stale.as_str(),
                    "revision": skill.revision,
                })),
                level: None,
                builtin: true,
            },
            now,
        );
        let _ = store.add_activity("skill_revive", &summary, None, now);
        revived.push(slug);
    }
    Care { failures, revived }
}

/// 성적표의 사건: 지난 평가 뒤에 센 실패를 스킬마다 하나로(열쇠, 때, 글). 글의 수는 최근 30일의 실패 작업 수.
pub fn scorecard_events(
    store: &Store,
    since: DateTime<Utc>,
    until: DateTime<Utc>,
) -> Vec<(String, DateTime<Utc>, String)> {
    let fresh = store.skill_failures_since(since).unwrap_or_default();
    if fresh.is_empty() {
        return Vec::new();
    }
    let recent = store
        .skill_failures_since(until - Duration::days(RECENT_FAILURE_DAYS))
        .unwrap_or_default();
    fresh
        .into_iter()
        .filter(|(_, _, at)| *at <= until)
        .map(|(slug, n, at)| {
            let total = recent
                .iter()
                .find(|(s, _, _)| *s == slug)
                .map_or(n, |r| r.1);
            (
                format!("skill_fail:{slug}:{}", at.timestamp()),
                at,
                format!("스킬 {slug}: 최근 실패 {total}(읽은 작업이 [아직]이나 실패로 끝남)"),
            )
        })
        .collect()
}

/// 평가 실행의 프롬프트에 싣는 스킬 색인(`<skills_index>`): 보관하지 않은 스킬 [`INDEX_MAX`]개까지(이름, 설명 한 줄,
/// 상태, 쓴 수·성공·실패). 스킬이 둘보다 적으면 빈 글(합칠 것이 없다).
pub fn index_block(store: &Store) -> String {
    let list: Vec<lucia_store::Skill> = store
        .skills(&[])
        .unwrap_or_default()
        .into_iter()
        .filter(|s| s.status != SkillStatus::Archived)
        .take(INDEX_MAX)
        .collect();
    if list.len() < 2 {
        return String::new();
    }
    let mut out = String::from("<skills_index>\n");
    for s in &list {
        out.push_str(&format!(
            "- {} [{}] {} — 쓴 수 {} · 성공 {} · 실패 {}\n",
            s.slug,
            s.status.label(),
            crate::context::escape(&s.description),
            s.uses,
            s.successes,
            s.failures
        ));
    }
    out.push_str("</skills_index>\n");
    out
}

/// 관리 화면 "스킬"의 흔적 줄 앞에 실패 수를 붙인다(실패가 있을 때만).
pub fn footprint_line(s: &lucia_store::Skill) -> String {
    let line = crate::skills::footprint_line(&s.footprint);
    if s.failures > 0 {
        format!("실패 {} · {line}", s.failures)
    } else {
        line
    }
}

/// 오래됨인 스킬을 읽으려다 막혔다(`skill_read`·스크립트 다리). 되살리기의 재료.
pub fn note_blocked(store: &Store, slug: &str) {
    if let Err(err) = store.note_skill_blocked(slug, Utc::now()) {
        tracing::warn!(%err, slug, "막힌 스킬 읽기를 적지 못했다");
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use chrono::TimeZone;

    use super::*;

    fn tz() -> Tz {
        chrono_tz::Asia::Seoul
    }

    fn t0() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 2, 19, 40, 0).unwrap()
    }

    fn skill(store: &mut Store, slug: &str, status: SkillStatus) {
        let footprint = json!({"tools": ["mail_search"], "hosts": []});
        store
            .save_skill(
                &lucia_store::SkillWrite {
                    slug,
                    title: slug,
                    description: "메일 요약 절차",
                    body: "1. 한다",
                    script: None,
                },
                None,
                &lucia_store::SkillOrigin {
                    status,
                    source: "retro",
                    task_id: None,
                    footprint: &footprint,
                },
                "agent",
                "시험",
                t0() - Duration::days(40),
            )
            .unwrap()
            .unwrap();
        store.set_skill_footprint(slug, &footprint, t0()).unwrap();
    }

    /// 완료 확인 카드 하나(사람이 [아직]을 눌렀거나, 올리지 못해 닫힘).
    fn task_done(store: &Store, task: &str, posted: bool, at: DateTime<Utc>) {
        let id = format!("done-{task}");
        store
            .create_approval(
                &lucia_store::NewApproval {
                    id: id.clone(),
                    kind: crate::approvals::KIND_TASK_DONE.into(),
                    payload: json!({ "task": task }),
                    summary: "완료 확인".into(),
                    run_id: None,
                    expires_at: at + Duration::days(1),
                },
                at,
            )
            .unwrap();
        if posted {
            store.set_approval_card(&id, "c", "m-1").unwrap();
        }
        store.decide_approval(&id, false, at).unwrap();
    }

    #[test]
    fn a_not_yet_on_a_task_counts_one_failure_per_skill_and_task() {
        let mut store = Store::open_in_memory().unwrap();
        skill(&mut store, "mail-sum", SkillStatus::Active);
        let used = t0() - Duration::days(2);
        store
            .record_skill_use("mail-sum", "task-t1-1", Some("t1"), used)
            .unwrap();
        store
            .record_skill_use("mail-sum", "task-t1-2", Some("t1"), used)
            .unwrap();
        store
            .record_skill_use("mail-sum", "task-t2-1", Some("t2"), used)
            .unwrap();
        task_done(&store, "t1", true, t0() - Duration::days(1));
        // 카드를 올리지 못해 닫힌 것은 세지 않는다.
        task_done(&store, "t2", false, t0() - Duration::days(1));
        let care = nightly(&store, tz(), t0());
        assert_eq!(care.failures, [("mail-sum".to_owned(), "t1".to_owned())]);
        assert_eq!(care.text(), "스킬 실패 1건 셈");
        let s = store.skill("mail-sum").unwrap().unwrap();
        assert_eq!(s.failures, 1);
        assert!(
            footprint_line(&s).starts_with("실패 1 · "),
            "{}",
            footprint_line(&s)
        );
        // 다시 세지 않는다.
        assert!(
            nightly(&store, tz(), t0() + Duration::days(1))
                .failures
                .is_empty()
        );
        let events = scorecard_events(&store, t0() - Duration::hours(1), t0() + Duration::hours(1));
        assert_eq!(events.len(), 1);
        assert!(events[0].2.contains("최근 실패 1"), "{events:?}");
    }

    #[test]
    fn the_index_lists_skills_when_there_are_two_or_more() {
        let mut store = Store::open_in_memory().unwrap();
        skill(&mut store, "mail-sum", SkillStatus::Active);
        assert_eq!(index_block(&store), "");
        skill(&mut store, "mail-digest", SkillStatus::Trial);
        let block = index_block(&store);
        assert!(block.starts_with("<skills_index>"), "{block}");
        assert!(
            block.contains("mail-digest") && block.contains("실패 0"),
            "{block}"
        );
    }

    #[tokio::test]
    async fn a_stale_skill_read_after_it_went_stale_is_revived_and_the_ledger_undoes_it() {
        let mut store = Store::open_in_memory().unwrap();
        skill(&mut store, "mail-sum", SkillStatus::Active);
        store
            .set_skill_status("mail-sum", SkillStatus::Stale, t0() - Duration::days(1))
            .unwrap();
        // 활성인 스킬은 막힌 것으로 적지 않는다.
        skill(&mut store, "other", SkillStatus::Active);
        note_blocked(&store, "other");
        note_blocked(&store, "mail-sum");
        let care = nightly(&store, tz(), Utc::now());
        assert_eq!(care.revived, ["mail-sum"]);
        let s = store.skill("mail-sum").unwrap().unwrap();
        assert_eq!(s.status, SkillStatus::Active);
        assert!(
            nightly(&store, tz(), Utc::now()).revived.is_empty(),
            "막힌 기록을 지웠다"
        );
        let row = store.autonomy_actions(1).unwrap().remove(0);
        assert!(row.summary.contains("mail-sum"), "{}", row.summary);
        let shared = Arc::new(Mutex::new(store));
        let out = crate::undo::undo(
            &shared,
            tz(),
            &crate::undo::Handles::default(),
            row.id,
            "시험",
        )
        .await;
        assert!(out.is_ok(), "{out:?}");
        let store = shared.lock().unwrap();
        assert_eq!(
            store.skill("mail-sum").unwrap().unwrap().status,
            SkillStatus::Stale
        );
    }
}
