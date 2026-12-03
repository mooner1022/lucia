//! 틀 넓히기 제안(결정 0079 B4): 같은 항목의 묻기 카드를 최근 [`WINDOW_DAYS`]일에 [`STREAK`]번 연달아 승인했고 그 항목이
//! 지금 틀에서 아직 "묻기"이며 넓힐 수 있으면 한 단계 넓히기를 제안한다. [진행]은 묻기 카드의 [앞으로 이런 건 알아서]와
//! 같은 일을 한다(그 항목 하나, 묻기 → 하고 알림, 그 성질의 가장 넓은 수준을 넘지 못한다).
//!
//! - 세는 것: 꼬리표 달린 묻기 카드(사람 없는 실행이 청한 것)에 사람이 답한 것을 정한 때 순서로 본다. 승인([이번만]·
//!   [앞으로 이런 건 알아서], 그 뒤 했든 못 했든)은 하나 세고, 거절은 연속을 끊는다. 만료·대기는 사람이 답하지 않은
//!   것이라 세지도 끊지도 않는다.
//! - 외부 글을 읽은 실행이 청한 카드(`tainted`)의 승인은 세지 않는다(넓혀도 그런 실행에는 [앞으로 이런 건 알아서]가
//!   없다). 그래서 그런 카드만 있었던 항목은 제안하지 않는다. 거절은 외부 글과 상관없이 끊는다.
//! - 사용자가 누른 틀 바꾸기라 자율 장부에 "조용히 한 일"로 적지 않는다(틀 변경 기록과 활동 기록에 남는다).

use std::collections::BTreeMap;

use chrono::{DateTime, Duration, Utc};
use lucia_store::Store;
use serde_json::{Value, json};

use super::{Draft, kind};
use crate::asks::{KIND_BOUNDS_ASK, item_label, widen_offer};
use crate::bounds::{Item, Level};

/// 승인을 세는 기간(일).
pub const WINDOW_DAYS: i64 = 30;
/// 이만큼 연달아 승인하면 제안한다.
pub const STREAK: usize = 5;
/// 틀 변경 기록에 남는 이름.
pub const WIDENED_BY: &str = "꿈 제안에서 사용자가 넓힘";

/// 항목마다 지금 이어지는 승인 수와 그 연속이 시작된 때(정한 때 순서의 답에서).
fn streaks(store: &Store, now: DateTime<Utc>) -> BTreeMap<String, (usize, Option<DateTime<Utc>>)> {
    let mut out: BTreeMap<String, (usize, Option<DateTime<Utc>>)> = BTreeMap::new();
    let rows = store
        .ask_decisions_since(KIND_BOUNDS_ASK, now - Duration::days(WINDOW_DAYS))
        .unwrap_or_default();
    for (item, tainted, status, at) in rows {
        let e = out.entry(item).or_default();
        if status == lucia_store::ApprovalStatus::Denied.as_str() {
            *e = (0, None);
        } else if !tainted {
            e.0 += 1;
            e.1.get_or_insert(at);
        }
    }
    out
}

/// 코드 점검의 후보.
pub fn drafts(store: &Store, now: DateTime<Utc>) -> Vec<Draft> {
    let found: Vec<(Item, usize, DateTime<Utc>)> = streaks(store, now)
        .into_iter()
        .filter(|(_, (n, _))| *n >= STREAK)
        .filter_map(|(id, (n, since))| Some((Item::parse(&id)?, n, since.unwrap_or(now))))
        .collect();
    if found.is_empty() {
        return Vec::new();
    }
    let bounds = crate::bounds::load(store);
    let strict = crate::security::strict(store);
    found
        .into_iter()
        .filter(|(item, _, _)| widen_offer(&bounds, strict, *item, false).is_some())
        .map(|(item, n, since)| {
            let label = item_label(item.id());
            let times = if n == STREAK {
                "다섯 번".to_owned()
            } else {
                format!("{n}번")
            };
            Draft {
                kind: kind::WIDEN_BOUNDS,
                key: format!("widen_bounds:{}", item.id()),
                title: format!("{label}: {times} 연달아 승인했습니다. 앞으로 알아서 할까요?"),
                detail: format!(
                    "최근 {WINDOW_DAYS}일 동안 ‘{label}’ 묻기 카드를 {times} 연달아 [이번만]으로 승인했고 그사이 거절이 없었습니다. 지금 틀에서 이 항목은 묻기입니다."
                ),
                payload: json!({ "item": item.id(), "level": Level::Ask.id() }),
                since,
            }
        })
        .collect()
}

/// [진행]: 카드의 [앞으로 이런 건 알아서]와 같은 일. 하지 못하면 `Err(까닭)`(그 사이 달라졌다).
pub fn apply(store: &Store, p: &Value, now: DateTime<Utc>) -> Result<String, String> {
    let id = p["item"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or("제안 자료에 항목이 없다")?;
    let item = Item::parse(id).ok_or_else(|| format!("모르는 항목이다: {id}"))?;
    if p["level"].as_str() != Some(Level::Ask.id()) {
        return Err("제안 자료의 수준이 묻기가 아니다".into());
    }
    let label = item_label(item.id());
    let mut bounds = crate::bounds::load(store);
    if bounds.chosen(item) != Some(Level::Ask) {
        return Err(format!("‘{label}’은(는) 이미 묻기가 아니다"));
    }
    let strict = crate::security::strict(store);
    if widen_offer(&bounds, strict, item, false).is_none() {
        return Err("지금 틀에서는 넓힐 수 없다(엄격 모드이거나 틀을 읽지 못했다)".into());
    }
    bounds.set(item, Level::Notify)?;
    crate::bounds::save(store, &bounds, WIDENED_BY, now)?;
    Ok(format!(
        "앞으로 ‘{label}’은(는) 묻지 않고 하고, 한 뒤에 알린다(관리 화면 \"자율\"에서 되돌릴 수 있다)"
    ))
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone as _;
    use lucia_store::{NewApproval, suggestion_status as st};

    use super::*;
    use crate::asks::{Ask, tag};

    fn t0() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 2, 19, 40, 0).unwrap()
    }

    const ITEM: Item = Item::MemorySelf;

    /// 답 하나: `Some(true)` 승인, `Some(false)` 거절, `None` 만료. `ago`시간 전에 청하고 곧 답했다.
    fn card(store: &Store, n: usize, item: Item, answer: Option<bool>, tainted: bool, ago: i64) {
        let id = format!("ask-{n}");
        let asked = t0() - Duration::hours(ago);
        store
            .create_approval(
                &NewApproval {
                    id: id.clone(),
                    kind: KIND_BOUNDS_ASK.into(),
                    payload: json!({}),
                    summary: format!("쓰기 {n}"),
                    run_id: Some(format!("run-{n}")),
                    expires_at: asked + Duration::minutes(30),
                },
                asked,
            )
            .unwrap();
        let run = format!("run-{n}");
        tag(
            store,
            &id,
            &Ask {
                item,
                key: "k",
                tool: "memory_write",
                run: &run,
                tainted,
            },
            false,
            asked,
        );
        match answer {
            Some(approve) => {
                store
                    .decide_approval(&id, approve, asked + Duration::minutes(5))
                    .unwrap();
                if approve {
                    store
                        .finish_approval(&id, true, "", asked + Duration::minutes(6))
                        .unwrap();
                }
            }
            None => {
                store.expire_approvals(asked + Duration::hours(1)).unwrap();
            }
        }
    }

    fn answers(store: &Store, list: &[Option<bool>], tainted: bool) {
        let len = list.len() as i64;
        for (i, a) in list.iter().enumerate() {
            card(store, i, ITEM, *a, tainted, 24 * (len - i as i64));
        }
    }

    #[test]
    fn five_approvals_in_a_row_make_a_suggestion() {
        let store = Store::open_in_memory().unwrap();
        let yes = Some(true);
        // 앞의 거절은 그 뒤의 연속을 막지 않는다. 만료는 세지도 끊지도 않는다.
        answers(&store, &[Some(false), yes, yes, None, yes, yes, yes], false);
        let list = drafts(&store, t0());
        assert_eq!(list.len(), 1, "{list:?}");
        let d = &list[0];
        assert_eq!(d.kind, kind::WIDEN_BOUNDS);
        assert_eq!(d.key, "widen_bounds:memory_self");
        assert_eq!(
            d.title,
            "기억 ‘나’ 갈래 쓰기: 다섯 번 연달아 승인했습니다. 앞으로 알아서 할까요?"
        );
        assert_eq!(d.payload, json!({ "item": "memory_self", "level": "ask" }));
        assert!(d.since < t0() - Duration::days(4), "연속이 시작된 때");
    }

    #[test]
    fn four_approvals_or_a_denial_in_between_make_none() {
        let yes = Some(true);
        let store = Store::open_in_memory().unwrap();
        answers(&store, &[yes, yes, yes, yes], false);
        assert!(drafts(&store, t0()).is_empty(), "네 번");
        let store = Store::open_in_memory().unwrap();
        answers(&store, &[yes, yes, yes, Some(false), yes, yes], false);
        assert!(drafts(&store, t0()).is_empty(), "사이에 거절");
        // 30일보다 오래된 승인은 세지 않는다.
        let store = Store::open_in_memory().unwrap();
        for i in 0..5 {
            card(&store, i, ITEM, yes, false, 24 * (31 + i as i64));
        }
        assert!(drafts(&store, t0()).is_empty(), "30일 밖");
    }

    #[test]
    fn items_no_longer_asked_or_only_tainted_make_none() {
        let yes = Some(true);
        let five = [yes, yes, yes, yes, yes];
        // 외부 글을 읽은 실행의 카드만 있었다.
        let store = Store::open_in_memory().unwrap();
        answers(&store, &five, true);
        assert!(drafts(&store, t0()).is_empty(), "tainted만");
        // 이미 묻기가 아니다.
        let store = Store::open_in_memory().unwrap();
        answers(&store, &five, false);
        let mut b = crate::bounds::load(&store);
        b.set(ITEM, Level::Notify).unwrap();
        crate::bounds::save(&store, &b, "시험", t0()).unwrap();
        assert!(drafts(&store, t0()).is_empty(), "이미 하고 알림");
        // 넓힐 수 없는 항목(캘린더 지우기는 묻기까지만 연다).
        let store = Store::open_in_memory().unwrap();
        for i in 0..5 {
            card(
                &store,
                i,
                Item::CalendarDelete,
                yes,
                false,
                24 * (5 - i as i64),
            );
        }
        assert!(drafts(&store, t0()).is_empty(), "넓힐 수 없음");
    }

    #[test]
    fn apply_widens_the_bounds_once_and_not_after_a_change() {
        let store = Store::open_in_memory().unwrap();
        let p = json!({ "item": "memory_self", "level": "ask" });
        let note = apply(&store, &p, t0()).unwrap();
        assert!(note.contains("묻지 않고 하고"), "{note}");
        assert_eq!(
            crate::bounds::load(&store).chosen(ITEM),
            Some(Level::Notify)
        );
        let again = apply(&store, &p, t0()).unwrap_err();
        assert!(again.contains("이미 묻기가 아니다"), "{again}");
        assert!(apply(&store, &json!({ "item": "nope", "level": "ask" }), t0()).is_err());
        assert!(
            apply(
                &store,
                &json!({ "item": "memory_self", "level": "notify" }),
                t0()
            )
            .is_err()
        );
    }

    /// 꿈의 코드 점검이 제안을 적고, [진행]이 틀을 넓힌다. 그 사이 사용자가 틀을 바꿨으면 하지 않고 닫는다.
    #[test]
    fn the_suggestion_is_made_nightly_and_applied_through_the_desk() {
        let yes = Some(true);
        let mut store = Store::open_in_memory().unwrap();
        answers(&store, &[yes, yes, yes, yes, yes], false);
        let made = super::super::nightly(&store, "2026-12-03", &[], t0());
        assert_eq!(made.made.len(), 1, "{made:?}");
        let id = made.made[0];
        let s = store.suggestion(id).unwrap().unwrap();
        assert_eq!(s.kind, kind::WIDEN_BOUNDS);
        assert!(super::super::can_apply(&s.kind));
        let out = super::super::apply(
            &mut store,
            chrono_tz::Asia::Seoul,
            id,
            super::super::by::ADMIN,
            t0(),
        )
        .unwrap();
        assert!(out.contains("묻지 않고 하고"), "{out}");
        assert_eq!(store.suggestion(id).unwrap().unwrap().status, st::DONE);
        assert_eq!(
            crate::bounds::load(&store).chosen(ITEM),
            Some(Level::Notify)
        );

        // 그 사이 달라졌다.
        let mut store = Store::open_in_memory().unwrap();
        answers(&store, &[yes, yes, yes, yes, yes], false);
        let id = super::super::nightly(&store, "2026-12-03", &[], t0()).made[0];
        let mut b = crate::bounds::load(&store);
        b.set(ITEM, Level::Block).unwrap();
        crate::bounds::save(&store, &b, "시험", t0()).unwrap();
        let out = super::super::apply(
            &mut store,
            chrono_tz::Asia::Seoul,
            id,
            super::super::by::ADMIN,
            t0(),
        )
        .unwrap();
        assert!(out.contains(super::super::CHANGED), "{out}");
        assert_eq!(crate::bounds::load(&store).chosen(ITEM), Some(Level::Block));
    }
}
