//! `<bounds>` 블록 시험(결정 0078 A3-나 3절).

use super::*;
use crate::agent::RunProfile;

fn store() -> Store {
    Store::open_in_memory().unwrap()
}

fn row(text: &str, b: Bucket) -> &str {
    text.lines()
        .find(|l| l.starts_with(&format!("- {}:", b.label())))
        .unwrap_or_else(|| panic!("{} 줄이 없다: {text}", b.label()))
}

/// 묶음 줄에 영역이 있는가(동작 글이 붙었든 영역 이름만이든).
fn has(line: &str, area: &str) -> bool {
    line.contains(&format!(" {area}("))
        || line.contains(&format!(" {area};"))
        || line.ends_with(&format!(" {area}"))
}

const TZ: chrono_tz::Tz = chrono_tz::Asia::Seoul;

#[test]
fn the_four_groups_follow_the_bounds() {
    let s = store();
    let now = Utc::now();
    let text = block(
        &s,
        TZ,
        BlockFor {
            run: Some("briefing-1"),
            grants: None,
            tainted: false,
        },
        now,
    );
    assert!(
        text.starts_with("<bounds>\n") && text.ends_with("</bounds>\n"),
        "{text}"
    );
    // 균형: 기억 주제 갈래는 조용히, 목표 만들기는 하고 알림, 메일 보내기는 카드, 돈·계정 항목은 표에 없다.
    assert!(has(row(&text, Bucket::Quiet), "기억"), "{text}");
    assert!(has(row(&text, Bucket::Notify), "목표"), "{text}");
    assert!(has(row(&text, Bucket::Card), "메일"), "{text}");
    assert!(
        has(row(&text, Bucket::Card), "루틴"),
        "루틴은 켜기 전에 검토 카드: {text}"
    );
    assert!(
        text.contains("오늘 남은 카드 10장, 이 실행에 남은 카드 5장"),
        "{text}"
    );
    assert!(
        !text.contains("자율 예산 $"),
        "사용자가 시킨 실행에는 자율 예산이 걸리지 않는다: {text}"
    );

    // 사용자가 목표 만들기를 막으면 할 수 없는 쪽이다.
    let mut b = crate::bounds::load(&s);
    b.set(Item::GoalCreate, Level::Block).unwrap();
    crate::bounds::save(&s, &b, "시험", now).unwrap();
    let text = block(
        &s,
        TZ,
        BlockFor {
            run: Some("briefing-1"),
            grants: None,
            tainted: false,
        },
        now,
    );
    assert!(has(row(&text, Bucket::Never), "목표"), "{text}");
}

#[test]
fn strict_mode_and_outside_text_narrow_the_groups() {
    let s = store();
    let now = Utc::now();
    crate::security::set_mode(&s, crate::security::Mode::Strict, "시험", now).unwrap();
    let text = block(
        &s,
        TZ,
        BlockFor {
            run: Some("briefing-1"),
            grants: None,
            tainted: false,
        },
        now,
    );
    assert!(text.contains("엄격"), "{text}");
    // 엄격이면 묻기 위로 열지 않는다: 읽기도 카드다.
    assert_eq!(row(&text, Bucket::Quiet), "- 알아서 한다: 없음", "{text}");
    assert_eq!(
        row(&text, Bucket::Notify),
        "- 하고 나서 알린다: 없음",
        "{text}"
    );
    assert!(has(row(&text, Bucket::Card), "기억"), "{text}");

    let s = store();
    let plain = block(
        &s,
        TZ,
        BlockFor {
            run: Some("briefing-1"),
            grants: None,
            tainted: false,
        },
        now,
    );
    let tainted = block(
        &s,
        TZ,
        BlockFor {
            run: Some("briefing-1"),
            grants: None,
            tainted: true,
        },
        now,
    );
    assert!(!has(row(&plain, Bucket::Card), "감시"), "{plain}");
    assert!(
        has(row(&tainted, Bucket::Card), "감시"),
        "외부 글을 읽은 실행의 감시는 검토 카드: {tainted}"
    );
    assert!(tainted.contains("외부 글을 읽어"), "{tainted}");
}

#[test]
fn a_pause_closes_writes_of_self_started_runs_only() {
    let s = store();
    let now = Utc::now();
    crate::bounds::set_paused(&s, true, "시험", now).unwrap();
    let mine = block(
        &s,
        TZ,
        BlockFor {
            run: Some("ponder-1"),
            grants: None,
            tainted: false,
        },
        now,
    );
    assert!(mine.contains("자율 멈춤"), "{mine}");
    assert!(has(row(&mine, Bucket::Never), "기억"), "{mine}");
    // 읽기는 멈춤으로 서지 않는다.
    assert!(has(row(&mine, Bucket::Quiet), "코드 실행"), "{mine}");
    assert!(mine.contains("오늘 자율 예산 $"), "{mine}");
    // 브리핑(사용자가 정한 실행)은 멈춤으로 서지 않는다.
    let briefing = block(
        &s,
        TZ,
        BlockFor {
            run: Some("briefing-1"),
            grants: None,
            tainted: false,
        },
        now,
    );
    assert!(has(row(&briefing, Bucket::Quiet), "기억"), "{briefing}");
}

#[test]
fn tools_the_run_does_not_have_are_out_of_bounds() {
    let s = store();
    let now = Utc::now();
    let grants = RunProfile::Ponder.grants();
    let text = block(
        &s,
        TZ,
        BlockFor {
            run: Some("ponder-1"),
            grants: Some(&grants),
            tainted: true,
        },
        now,
    );
    let never = row(&text, Bucket::Never);
    // 숙고에는 브라우저·코드 실행이 없다.
    assert!(has(never, "브라우저") && has(never, "코드 실행"), "{text}");
    assert!(has(row(&text, Bucket::Quiet), "의제"), "{text}");
    // 말 걸기는 카드가 아니라 하루 횟수가 정한다.
    assert!(
        row(&text, Bucket::Elsewhere).contains("말 걸기(하루 횟수로 정한다)"),
        "{text}"
    );
    assert!(!has(row(&text, Bucket::Card), "말 걸기"), "{text}");
}

#[test]
fn the_block_fits_its_size_for_every_unattended_profile() {
    let s = store();
    let now = Utc::now();
    for profile in [
        RunProfile::Background,
        RunProfile::Followup,
        RunProfile::FollowupLimited,
        RunProfile::Task,
        RunProfile::TaskLimited,
        RunProfile::GoalReview,
        RunProfile::Ponder,
    ] {
        let grants = profile.grants();
        for tainted in [false, true] {
            let text = block(
                &s,
                TZ,
                BlockFor {
                    run: Some("task-x"),
                    grants: Some(&grants),
                    tainted,
                },
                now,
            );
            assert!(
                text.len() <= MAX_BYTES,
                "{profile:?}: {} 바이트\n{text}",
                text.len()
            );
            for b in Bucket::ALL {
                row(&text, b);
            }
        }
    }
    let wide = block(
        &s,
        TZ,
        BlockFor {
            run: None,
            grants: None,
            tainted: false,
        },
        now,
    );
    assert!(wide.len() <= MAX_BYTES, "{} 바이트\n{wide}", wide.len());
    assert!(
        wide.contains("이 실행에 남은 카드 5장"),
        "새 실행은 쓴 카드가 없다: {wide}"
    );
}

#[test]
fn a_block_under_the_limit_keeps_the_actions_and_shrinks_area_by_area() {
    let s = store();
    let now = Utc::now();
    // 도구가 적은 실행(목표 점검)은 동작까지 다 싣는다.
    let grants = RunProfile::GoalReview.grants();
    let text = block(
        &s,
        TZ,
        BlockFor {
            run: None,
            grants: Some(&grants),
            tainted: false,
        },
        now,
    );
    assert!(text.contains("의제(넣기·고치기·닫기)"), "{text}");
    // 모두 열린 범위는 넘쳐서 긴 영역부터 이름만 남긴다. 그래도 네 묶음과 예산은 남는다.
    let wide = block(
        &s,
        TZ,
        BlockFor {
            run: None,
            grants: None,
            tainted: false,
        },
        now,
    );
    assert!(wide.len() <= MAX_BYTES, "{wide}");
    assert!(wide.contains("남은 예산"), "{wide}");
}

/// 결정 0084: 맡긴 작업의 실행에서는 "위임하지 않은 사이트 읽기"가 맡긴 작업의 수준을 따라 알아서 하는 쪽에 보이고,
/// 그 밖의 사람 없는 실행에서는 예전대로 카드다. 맡긴 작업의 항목 자체는 줄로 보이지 않는다. 틀을 묻기로 내리면
/// 맡긴 작업에서도 카드다.
#[test]
fn delegated_task_runs_see_other_sites_as_theirs_to_read() {
    let s = store();
    let now = Utc::now();
    s.create_task(
        &lucia_store::NewTask {
            id: "task-bk1",
            title: "조사",
            brief: "조사한다",
            initiator: lucia_core::Initiator::Human,
            source: "chat",
            run_id: None,
            cause: "",
            tainted: false,
        },
        now,
    )
    .unwrap();
    let grants = RunProfile::Task.grants();
    let of = |run: &'static str| {
        block(
            &s,
            TZ,
            BlockFor {
                run: Some(run),
                grants: Some(&grants),
                tainted: false,
            },
            now,
        )
    };
    // 블록이 길면 영역 이름만 남으므로 영역으로 본다: 브라우저에서 카드인 것은 위임하지 않은 사이트 읽기뿐이다.
    let task = of("task-bk1-r1");
    assert!(has(row(&task, Bucket::Quiet), "브라우저"), "{task}");
    assert!(!has(row(&task, Bucket::Card), "브라우저"), "{task}");
    assert!(
        !task.contains("맡긴 작업에서"),
        "항목 자체는 줄이 아니다: {task}"
    );
    let other = of("followup-1");
    assert!(has(row(&other, Bucket::Card), "브라우저"), "{other}");
    assert!(!other.contains("맡긴 작업에서"), "{other}");
    let mut b = super::super::load(&s);
    b.set(Item::BrowseTask, Level::Ask).unwrap();
    super::super::save(&s, &b, "시험", now).unwrap();
    let task = of("task-bk1-r1");
    assert!(has(row(&task, Bucket::Card), "브라우저"), "{task}");
}
