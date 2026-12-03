use std::collections::HashMap;

use chrono::TimeZone;
use serde_json::{Value, json};

use super::*;

fn tz() -> Tz {
    chrono_tz::Asia::Seoul
}

/// 2026-12-03 KST의 시각.
fn kst(h: u32, m: u32) -> DateTime<Utc> {
    tz().with_ymd_and_hms(2026, 12, 3, h, m, 0)
        .unwrap()
        .with_timezone(&Utc)
}

#[derive(Default)]
struct Fake {
    tasks: HashMap<String, TaskStatus>,
    approvals: HashMap<String, ApprovalStatus>,
    mails: Vec<(DateTime<Utc>, Mail)>,
    items: HashMap<String, Vec<(DateTime<Utc>, &'static str)>>,
    present: bool,
    broken: bool,
}

impl Look for Fake {
    fn task(&self, id: &str) -> Result<Option<TaskStatus>, String> {
        if self.broken {
            return Err("읽지 못함".into());
        }
        Ok(self.tasks.get(id).copied())
    }
    fn approval(&self, id: &str) -> Result<Option<ApprovalStatus>, String> {
        if self.broken {
            return Err("읽지 못함".into());
        }
        Ok(self.approvals.get(id).copied())
    }
    fn mails_since(&self, since: DateTime<Utc>) -> Vec<Mail> {
        self.mails
            .iter()
            .rev()
            .filter(|(at, _)| *at > since)
            .map(|(_, m)| m.clone())
            .collect()
    }
    fn item_changes(&self, id: &str, since: DateTime<Utc>) -> Result<Option<Vec<String>>, String> {
        if self.broken {
            return Err("읽지 못함".into());
        }
        Ok(self.items.get(id).map(|list| {
            list.iter()
                .filter(|(at, _)| *at > since)
                .map(|(_, c)| (*c).to_owned())
                .collect()
        }))
    }
    fn present(&self) -> bool {
        self.present
    }
}

fn mail(from: &str, subject: &str, summary: &str) -> Mail {
    Mail {
        from: from.into(),
        subject: subject.into(),
        summary: summary.into(),
    }
}

fn hit(wake: &Wake, look: &Fake, now: DateTime<Utc>) -> Option<String> {
    matched(wake, kst(9, 0), now, look, tz())
}

#[test]
fn time_conditions_match_when_reached() {
    let look = Fake::default();
    let at = Wake::At(kst(10, 0));
    assert_eq!(hit(&at, &look, kst(9, 59)), None);
    assert_eq!(
        hit(&at, &look, kst(10, 0)).as_deref(),
        Some("정한 때(12-03 10:00)가 됐다")
    );
    let deadline = Wake::Deadline {
        at: kst(18, 0),
        before_hours: 3,
    };
    assert_eq!(hit(&deadline, &look, kst(14, 59)), None);
    assert_eq!(
        hit(&deadline, &look, kst(15, 0)).as_deref(),
        Some("마감(12-03 18:00) 3시간 전이 됐다")
    );
}

#[test]
fn task_and_card_conditions_match_when_they_close() {
    let mut look = Fake::default();
    let task = Wake::Task("task-1".into());
    look.tasks.insert("task-1".into(), TaskStatus::Running);
    assert_eq!(hit(&task, &look, kst(10, 0)), None);
    look.tasks.insert("task-1".into(), TaskStatus::Reported);
    assert_eq!(
        hit(&task, &look, kst(10, 0)),
        None,
        "확인 기다림은 끝이 아니다"
    );
    for (status, label) in [
        (TaskStatus::Done, "완료"),
        (TaskStatus::Failed, "실패"),
        (TaskStatus::Cancelled, "취소"),
        (TaskStatus::Expired, "만료"),
    ] {
        look.tasks.insert("task-1".into(), status);
        assert_eq!(
            hit(&task, &look, kst(10, 0)),
            Some(format!("작업 task-1이(가) 끝났다({label})"))
        );
    }
    let card = Wake::Approval("c1".into());
    look.approvals.insert("c1".into(), ApprovalStatus::Pending);
    assert_eq!(hit(&card, &look, kst(10, 0)), None);
    for (status, label) in [
        (ApprovalStatus::Approved, "승인"),
        (ApprovalStatus::Sent, "승인(실행함)"),
        (ApprovalStatus::Failed, "승인(실행 실패)"),
        (ApprovalStatus::Denied, "거절"),
        (ApprovalStatus::Expired, "만료(답 없음)"),
    ] {
        look.approvals.insert("c1".into(), status);
        assert_eq!(
            hit(&card, &look, kst(10, 0)),
            Some(format!("카드 c1에 답이 왔다({label})"))
        );
    }
}

#[test]
fn mail_condition_matches_sender_and_keyword_after_it_was_set() {
    let mut look = Fake::default();
    let from = Wake::Mail {
        from: "kim@".into(),
        keyword: String::new(),
    };
    let keyword = Wake::Mail {
        from: String::new(),
        keyword: "Assignment".into(),
    };
    let both = Wake::Mail {
        from: "Kim".into(),
        keyword: "성적".into(),
    };
    // 건 때(9:00) 앞의 메일은 보지 않는다.
    look.mails.push((
        kst(8, 59),
        mail("Kim <kim@example.ac.kr>", "assignment 3", "과제"),
    ));
    for w in [&from, &keyword] {
        assert_eq!(hit(w, &look, kst(10, 0)), None);
    }
    look.mails
        .push((kst(9, 30), mail("Lee <lee@example.com>", "회의", "회의록")));
    assert_eq!(hit(&from, &look, kst(10, 0)), None, "다른 보낸 사람");
    assert_eq!(hit(&keyword, &look, kst(10, 0)), None, "낱말 없음");
    look.mails.push((
        kst(9, 40),
        mail("KIM <Kim@Example.ac.kr>", "ASSIGNMENT 4 공지", "과제 공지"),
    ));
    // 대소문자를 가리지 않는다.
    assert_eq!(
        hit(&from, &look, kst(10, 0)).as_deref(),
        Some("KIM <Kim@Example.ac.kr>의 메일 ‘ASSIGNMENT 4 공지’이(가) 왔다")
    );
    assert!(hit(&keyword, &look, kst(10, 0)).is_some());
    // 둘 다 주면 둘 다 맞아야 한다. 낱말은 요약에서도 찾는다.
    assert_eq!(hit(&both, &look, kst(10, 0)), None);
    look.mails.push((kst(9, 50), mail("Lee", "성적 공지", "")));
    assert_eq!(hit(&both, &look, kst(10, 0)), None, "보낸 사람이 다르다");
    look.mails
        .push((kst(9, 55), mail("Kim", "알림", "성적이 올라왔다")));
    assert!(hit(&both, &look, kst(10, 0)).is_some());
    // 둘 다 비었으면 맞지 않는다.
    let empty = Wake::Mail {
        from: " ".into(),
        keyword: String::new(),
    };
    assert_eq!(hit(&empty, &look, kst(10, 0)), None);
}

#[test]
fn item_and_presence_conditions() {
    let mut look = Fake::default();
    let item = Wake::Item("sit-1".into());
    look.items
        .insert("sit-1".into(), vec![(kst(8, 0), "update")]);
    assert_eq!(hit(&item, &look, kst(10, 0)), None, "건 때 앞의 바뀜");
    look.items
        .get_mut("sit-1")
        .unwrap()
        .push((kst(9, 10), "update"));
    assert_eq!(
        hit(&item, &look, kst(10, 0)).as_deref(),
        Some("상황판 sit-1이(가) 바뀌었다")
    );
    look.items
        .get_mut("sit-1")
        .unwrap()
        .push((kst(9, 20), "resolve"));
    assert_eq!(
        hit(&item, &look, kst(10, 0)).as_deref(),
        Some("상황판 sit-1이(가) 끝났다")
    );
    let present = Wake::Present;
    assert_eq!(hit(&present, &look, kst(10, 0)), None);
    look.present = true;
    assert_eq!(
        hit(&present, &look, kst(10, 0)).as_deref(),
        Some("사용자가 자리에 왔다")
    );
}

#[test]
fn missing_referents_count_as_matched_and_read_errors_skip() {
    let look = Fake::default();
    for (w, line) in [
        (
            Wake::Task("task-x".into()),
            "작업 task-x: 가리키던 것이 없어졌다",
        ),
        (
            Wake::Approval("c-x".into()),
            "카드 c-x: 가리키던 것이 없어졌다",
        ),
        (
            Wake::Item("sit-x".into()),
            "상황판 sit-x: 가리키던 것이 없어졌다",
        ),
    ] {
        assert_eq!(hit(&w, &look, kst(10, 0)).as_deref(), Some(line));
    }
    let broken = Fake {
        broken: true,
        ..Fake::default()
    };
    for w in [
        Wake::Task("task-x".into()),
        Wake::Approval("c-x".into()),
        Wake::Item("sit-x".into()),
    ] {
        assert_eq!(hit(&w, &broken, kst(10, 0)), None, "{w:?}");
    }
}

fn item(wake: Value) -> AgendaItem {
    AgendaItem {
        id: "ag-1".into(),
        title: "논문 마감 챙기기".into(),
        why: String::new(),
        next_step: String::new(),
        status: "planned".into(),
        review_at: None,
        wake,
        links: Vec::new(),
        note: String::new(),
        position: 1,
        origin: "lucia".into(),
        tainted: true,
        run_id: None,
        created_at: kst(8, 0),
        updated_at: kst(9, 0),
        closed_at: None,
        wake_set_at: Some(kst(9, 0)),
        wake_fired_at: None,
        review_fired_at: None,
    }
}

#[test]
fn immediate_conditions_wake_now_and_the_rest_gather() {
    let mut look = Fake::default();
    let wake = json!([
        {"type": "mail", "from": "kim", "keyword": ""},
        {"type": "at", "at": kst(11, 0).to_rfc3339()},
    ]);
    let i = item(wake);
    assert!(check(&i, kst(10, 0), &look, tz()).is_empty());
    look.mails.push((kst(9, 30), mail("Kim", "회의", "")));
    assert_eq!(
        check(&i, kst(10, 0), &look, tz()),
        vec![Hit {
            kind: GATHER_KIND,
            key: "agenda:ag-1".into(),
            text: "ag-1 논문 마감 챙기기 — Kim의 메일 ‘회의’이(가) 왔다".into(),
            review: false,
        }]
    );
    // 시각도 맞으면 바로 깨우는 종류로, 맞은 것을 함께 적는다.
    let both = check(&i, kst(11, 0), &look, tz());
    assert_eq!(both.len(), 1);
    assert_eq!(both[0].kind, NOW_KIND);
    assert!(
        both[0].text.ends_with("왔다; 정한 때(12-03 11:00)가 됐다"),
        "{}",
        both[0].text
    );
    // 한 번 깨운 조건은 다시 걸 때까지 다시 깨우지 않는다.
    let fired = AgendaItem {
        wake_fired_at: Some(kst(10, 0)),
        ..i.clone()
    };
    assert!(check(&fired, kst(11, 0), &look, tz()).is_empty());
    // 닫힌 항목은 보지 않는다.
    let done = AgendaItem {
        status: "done".into(),
        ..i.clone()
    };
    assert!(check(&done, kst(11, 0), &look, tz()).is_empty());
    // 건 때가 없으면(옛 자료) 고친 때부터 본다.
    let old = AgendaItem {
        wake_set_at: None,
        updated_at: kst(9, 45),
        ..i
    };
    assert!(check(&old, kst(10, 0), &look, tz()).is_empty());
}

#[test]
fn review_time_wakes_once_per_review_at() {
    let look = Fake::default();
    let i = AgendaItem {
        review_at: Some(kst(12, 0)),
        ..item(json!([]))
    };
    assert!(check(&i, kst(11, 59), &look, tz()).is_empty());
    let hits = check(&i, kst(12, 0), &look, tz());
    assert_eq!(
        hits,
        vec![Hit {
            kind: GATHER_KIND,
            key: format!("agenda:ag-1:review:{}", kst(12, 0).to_rfc3339()),
            text: "ag-1 논문 마감 챙기기 — 다시 볼 때(12-03 12:00)가 됐다".into(),
            review: true,
        }]
    );
    let fired = AgendaItem {
        review_fired_at: Some(kst(12, 1)),
        ..i.clone()
    };
    assert!(check(&fired, kst(13, 0), &look, tz()).is_empty());
    // review_at을 뒤로 옮기면(옛 깨운 때가 그 앞이면) 그때 다시 깨운다.
    let moved = AgendaItem {
        review_at: Some(kst(15, 0)),
        ..fired
    };
    assert!(check(&moved, kst(14, 0), &look, tz()).is_empty());
    assert_eq!(check(&moved, kst(15, 0), &look, tz()).len(), 1);
}

/// 저장소로 볼 때: 건 뒤에 메일이 많이 쌓여도(최근 것부터 본다) 새로 온 맞는 메일을 놓치지 않는다.
#[test]
fn the_store_look_finds_a_new_match_behind_many_other_mails() {
    let store = Store::open_in_memory().unwrap();
    let put = |key: &str, from: &str, subject: &str, at: DateTime<Utc>| {
        store
            .add_signal(
                &lucia_store::NewSignal {
                    source: lucia_precheck::google::GMAIL_SOURCE.into(),
                    key: key.into(),
                    summary: subject.into(),
                    payload: json!({"from": from, "subject": subject}),
                    interest: None,
                    verdict: None,
                },
                at,
            )
            .unwrap();
    };
    for i in 0..(MAIL_SCAN + 20) {
        put(
            &format!("m{i}"),
            "광고 <ad@example.com>",
            "할인 안내",
            kst(9, 1) + Duration::seconds(i as i64),
        );
    }
    put(
        "hit",
        "김교수 <prof@example.ac.kr>",
        "면담 일정",
        kst(10, 0),
    );
    let look = StoreLook {
        store: &store,
        present: false,
    };
    let wake = Wake::Mail {
        from: "prof@".into(),
        keyword: String::new(),
    };
    assert_eq!(
        matched(&wake, kst(9, 0), kst(10, 1), &look, tz()).as_deref(),
        Some("김교수 <prof@example.ac.kr>의 메일 ‘면담 일정’이(가) 왔다")
    );
    // 다른 출처의 신호는 보지 않는다.
    let other = Wake::Mail {
        from: "광고".into(),
        keyword: String::new(),
    };
    assert!(matched(&other, kst(10, 0), kst(10, 1), &look, tz()).is_none());
}
