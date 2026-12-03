//! 주간 보고의 꿈 절(결정 0079 B4): 지난 7일 꿈의 숫자를 코드가 세어 `weekly_stats`의 `## 꿈` 절로 싣는다
//! ([`MAX_CHARS`]자 안쪽, 모델이 셈하지 않게). **`<dreams_week>`(`morning::week_block`)에 없는 숫자만** 싣는다: 미룬 밤과
//! 건너뛴·실패한 단계의 수, 기억 통합의 보류, 지금 적용 중인 교훈(가설), 새로 낸 제안과 열린 제안. 밤 수와 비용, 통합의
//! 적용·되돌림 비율, 교훈의 변화, 제안의 결과는 그 블록에 있다(같은 숫자를 두 번 싣지 않는다).
//!
//! - 그 주의 꿈 기록도 정해진 제안도 없으면: 꿈이 켜져 있으면 "지난 7일 꿈 기록 없음" 한 줄(돌아야 할 꿈이 돌지 않았다),
//!   꺼져 있으면 절을 싣지 않는다.
//! - 단계 글·제안 글은 싣지 않는다(바깥 글이 섞일 수 있다). 밤마다의 줄과 구조 제안의 글은 `morning::week_block`
//!   (`<dreams_week>`)이 싣는다.

use std::fmt::Write as _;

use chrono::{DateTime, Duration, Utc};
use chrono_tz::Tz;
use lucia_store::{Store, lesson_status};

use crate::consolidate::status as op;
use crate::dream::StageState;

/// 절의 길이 상한(문자).
pub const MAX_CHARS: usize = 800;

/// `weekly_stats`에 붙일 `## 꿈` 절(싣지 않을 때는 빈 글).
pub fn section(store: &Store, now: DateTime<Utc>, tz: Tz) -> String {
    let since = now - Duration::days(7);
    let since_night = since.with_timezone(&tz).format("%Y-%m-%d").to_string();
    let nights: Vec<lucia_store::Dream> = store
        .dreams(14)
        .unwrap_or_default()
        .into_iter()
        .filter(|d| d.night >= since_night)
        .collect();
    let decided = store.suggestions_decided_since(since).unwrap_or_default();
    if nights.is_empty() && decided.is_empty() {
        return if crate::dream::load(store).enabled {
            "## 꿈\n- 지난 7일 꿈 기록 없음(꿈은 켜져 있다)\n".to_owned()
        } else {
            String::new()
        };
    }
    let mut out = String::from("## 꿈\n");

    // 밤: 기록이 있는 밤, 모델 단계를 미룬 밤(아직 기다리거나 미룬 채 남은 단계), 건너뛴·실패한 단계 수.
    let (mut deferred, mut skipped, mut failed) = (0usize, 0usize, 0usize);
    for d in &nights {
        let states: Vec<StageState> = d
            .stages
            .as_object()
            .into_iter()
            .flatten()
            .map(|(_, s)| StageState::of(s))
            .collect();
        if d.pending || states.contains(&StageState::Deferred) {
            deferred += 1;
        }
        skipped += states.iter().filter(|s| **s == StageState::Skipped).count();
        failed += states.iter().filter(|s| **s == StageState::Failed).count();
    }
    // 밤 수와 비용은 `<dreams_week>`가 싣는다. 여기는 단계가 어떻게 끝났는지만.
    let _ = writeln!(
        out,
        "- 단계: 미룬 밤 {deferred} · 건너뛴 단계 {skipped}{}",
        if failed > 0 {
            format!(" · 실패한 단계 {failed}")
        } else {
            String::new()
        }
    );

    // 기억 통합: 사람의 확인을 기다리는 연산(적용·되돌림과 그 비율은 `<dreams_week>`에 있다).
    let held = nights
        .iter()
        .flat_map(|d| store.dream_ops_of_night(&d.night).unwrap_or_default())
        .filter(|o| o.status == op::HELD)
        .count();
    if held > 0 {
        let _ = writeln!(out, "- 기억 통합: 보류 {held}");
    }

    // 교훈: 지금 적용 중인 것(가설은 따로). 그 주의 변화(새로·내림)는 `<dreams_week>`에 있다.
    let active = store.active_lessons().unwrap_or_default();
    let applying = active
        .iter()
        .filter(|l| l.status == lesson_status::APPLIED || l.status == lesson_status::FIRM)
        .count();
    let hypotheses = active
        .iter()
        .filter(|l| l.status == lesson_status::HYPOTHESIS)
        .count();
    let _ = writeln!(out, "- 교훈: 지금 적용 중 {applying}(가설 {hypotheses})");

    // 제안: 이번 주에 만든 것과 지금 열린 것(정해진 것의 결과는 `<dreams_week>`에 있다).
    let made = store
        .suggestions_created_since(since)
        .map(|l| l.len())
        .unwrap_or(0);
    let open = store.open_suggestions().map(|l| l.len()).unwrap_or(0);
    let _ = writeln!(out, "- 제안: 새로 {made} · 열린 것 {open}");
    clip(out)
}

/// 상한을 넘으면 줄 단위로 자른다(줄 수가 정해져 있어 넘칠 일은 거의 없다).
fn clip(text: String) -> String {
    if text.chars().count() <= MAX_CHARS {
        return text;
    }
    let mut out = String::new();
    for line in text.lines() {
        if out.chars().count() + line.chars().count() + 1 > MAX_CHARS {
            break;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone as _;
    use lucia_store::{
        DreamSave, LessonChange, LessonScope, NewDreamOp, NewLesson, suggestion_status,
    };
    use serde_json::json;

    use super::*;

    fn tz() -> Tz {
        chrono_tz::Asia::Seoul
    }

    /// 2026-12-06 19:00(KST, 일요일).
    fn t0() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 6, 10, 0, 0).unwrap()
    }

    fn night(store: &Store, night: &str, stages: serde_json::Value, cost: f64, pending: bool) {
        let at = t0() - Duration::days(2);
        store.begin_dream(night, at).unwrap();
        store
            .save_dream(
                night,
                &DreamSave {
                    stages: &stages,
                    removed: &json!({}),
                    review: &[],
                    cost_usd: cost,
                    note: "",
                    duration_ms: 0,
                    pending,
                    finished_at: Some(at),
                },
            )
            .unwrap();
    }

    fn dream_op(store: &Store, night: &str, status: &str) {
        store
            .add_dream_op(
                &NewDreamOp {
                    night,
                    run_id: None,
                    kind: "merge",
                    slugs: &["home".to_owned()],
                    summary: "합치기",
                    payload: &json!({}),
                    status,
                    reason: "",
                    undo: None,
                },
                t0() - Duration::days(2),
            )
            .unwrap();
    }

    fn lesson(store: &Store, status: &str, at: DateTime<Utc>) -> i64 {
        store
            .add_lesson(
                &NewLesson {
                    text: "택배 메일은 도착일이 바뀔 때만 말한다",
                    scope: &LessonScope::default(),
                    status,
                    origin: "dream",
                    evidence: &[],
                },
                &LessonChange {
                    author: "dream",
                    run_id: None,
                    night: None,
                    action: "add",
                },
                at,
            )
            .unwrap()
    }

    #[test]
    fn no_dreams_give_one_line_when_enabled_and_nothing_when_off() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(
            section(&store, t0(), tz()),
            "## 꿈\n- 지난 7일 꿈 기록 없음(꿈은 켜져 있다)\n"
        );
        let s = crate::dream::Settings {
            enabled: false,
            ..Default::default()
        };
        store
            .set_setting(crate::dream::KEY, &s.to_json(), t0())
            .unwrap();
        assert_eq!(section(&store, t0(), tz()), "");
        // 8일 전의 밤은 세지 않는다.
        night(&store, "2026-11-27", json!({}), 0.5, false);
        assert_eq!(section(&store, t0(), tz()), "");
    }

    #[test]
    fn the_section_carries_only_what_the_dreams_week_block_lacks() {
        let store = Store::open_in_memory().unwrap();
        night(
            &store,
            "2026-12-04",
            json!({
                "cleanup": {"ok": true, "state": "done", "text": "청소"},
                "reflect": {"ok": true, "state": "done", "text": "되새김"},
                "consolidate": {"ok": false, "state": "skipped", "text": "예산"},
                "evaluate": {"ok": false, "state": "failed", "text": "실패"},
            }),
            0.42,
            false,
        );
        night(
            &store,
            "2026-12-05",
            json!({
                "reflect": {"ok": false, "state": "deferred", "text": "깨어 있음"},
                "consolidate": {"ok": false, "state": "skipped", "text": "꺼짐"},
            }),
            0.08,
            true,
        );
        dream_op(&store, "2026-12-04", op::APPLIED);
        dream_op(&store, "2026-12-04", op::APPLIED);
        dream_op(&store, "2026-12-04", op::UNDONE);
        dream_op(&store, "2026-12-04", op::HELD);
        dream_op(&store, "2026-12-04", op::DISCARDED);
        lesson(&store, lesson_status::APPLIED, t0() - Duration::days(2));
        lesson(&store, lesson_status::HYPOTHESIS, t0() - Duration::days(2));
        lesson(&store, lesson_status::FIRM, t0() - Duration::days(40));
        let old = lesson(&store, lesson_status::APPLIED, t0() - Duration::days(40));
        let mut l = store.lesson(old).unwrap().unwrap();
        l.status = lesson_status::RETIRED.into();
        l.retired_at = Some(t0() - Duration::days(1));
        store
            .save_lesson(
                &l,
                &LessonChange {
                    author: "dream",
                    run_id: None,
                    night: Some("2026-12-05"),
                    action: "retire",
                },
                t0() - Duration::days(1),
            )
            .unwrap();
        // 제안: 하나는 넘기고 하나는 열어 둔다.
        let payload = json!({});
        for key in ["a", "b"] {
            store
                .add_suggestion(
                    &lucia_store::NewSuggestion {
                        night: "2026-12-05",
                        kind: crate::suggestions::kind::STRUCTURE,
                        key,
                        title: "t",
                        detail: "d",
                        payload: &payload,
                        run_id: None,
                    },
                    t0() - Duration::days(1),
                )
                .unwrap();
        }
        let first = store.open_suggestions().unwrap().last().unwrap().id;
        store
            .decide_suggestion(first, suggestion_status::SKIPPED, "admin", "", t0())
            .unwrap();

        let s = section(&store, t0() + Duration::minutes(1), tz());
        assert!(s.starts_with("## 꿈\n"), "{s}");
        assert_eq!(
            s,
            "## 꿈\n- 단계: 미룬 밤 1 · 건너뛴 단계 2 · 실패한 단계 1\n- 기억 통합: 보류 1\n- 교훈: 지금 적용 중 2(가설 1)\n- 제안: 새로 2 · 열린 것 1\n"
        );
        // <dreams_week>가 싣는 숫자(밤 수와 비용, 통합의 적용·되돌림 비율, 제안의 결과)는 그 블록에만 있다.
        let block = crate::morning::week_block(&store, t0() + Duration::minutes(1), tz());
        for kept in [
            "밤: 2번(비용 합계 $0.50",
            "되돌림 1개",
            "제안의 결과: 진행 0 · 넘김 1",
        ] {
            assert!(block.contains(kept), "{kept}: {block}");
        }
        assert!(s.chars().count() <= MAX_CHARS);
        // 주간 보고의 숫자 블록에 실린다.
        let w = crate::reports::weekly_stats(&store, t0() + Duration::minutes(1), tz());
        assert!(w.contains(&s), "{w}");
    }

    #[test]
    fn long_sections_are_clipped_by_line() {
        let text = format!("## 꿈\n- {}\n- 끝\n", "가".repeat(MAX_CHARS));
        assert_eq!(clip(text), "## 꿈\n");
    }
}
