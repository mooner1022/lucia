//! 주간 보고의 `## 자율` 절(결정 0078 A4 5절): 지난 7일의 장부·자동 좁히기·구역·묻기 카드·자율 비용을 코드가 모은다.

use std::fmt::Write as _;

use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use lucia_store::Store;

use super::Item;

/// 절의 크기 한도(글자).
pub const MAX_CHARS: usize = 800;

/// `## 자율` 절(줄바꿈으로 끝난다). 800자를 넘으면 줄 단위로 자른다.
pub fn section(store: &Store, since: DateTime<Utc>, now: DateTime<Utc>, tz: Tz) -> String {
    let e = crate::context::escape;
    let mut lines: Vec<String> = Vec::new();
    // 항목별 건수를 영역으로 묶는다(건수가 있는 것만).
    let mut areas: Vec<(&'static str, Vec<String>)> = Vec::new();
    for c in store.autonomy_counts_since(since).unwrap_or_default() {
        let Some(item) = Item::parse(&c.item) else {
            continue;
        };
        let spec = item.spec();
        let text = if c.undone > 0 {
            format!("{} {}건(되돌림 {})", spec.action, c.done, c.undone)
        } else {
            format!("{} {}건", spec.action, c.done)
        };
        match areas.iter_mut().find(|(a, _)| *a == spec.area) {
            Some((_, v)) => v.push(text),
            None => areas.push((spec.area, vec![text])),
        }
    }
    if areas.is_empty() {
        lines.push("- 묻지 않고 한 쓰기 없음".to_owned());
    }
    for (area, items) in &areas {
        lines.push(format!("- {area}: {}", items.join(", ")));
    }
    // 자동으로 좁힌 것.
    for (item, m) in super::narrow::marks(store) {
        if m.at < since {
            continue;
        }
        let spec = item.spec();
        let level =
            |id: &str| super::Level::parse(id).map_or(id.to_owned(), |l| l.label().to_owned());
        let place = m
            .zone_title
            .as_deref()
            .map(|t| format!("구역 {} ", e(t)))
            .unwrap_or_default();
        lines.push(format!(
            "- 자동으로 좁힘: {place}{} {} {}→{} ({}, 되돌림 {}번)",
            spec.area,
            spec.action,
            level(&m.from),
            level(&m.to),
            m.at.with_timezone(&tz).format("%m-%d"),
            m.undos
        ));
    }
    // 구역별 건수.
    for c in store
        .autonomy_counts_by_goal_since(since)
        .unwrap_or_default()
    {
        let Some(zone) = super::zones::zone_of_goal(store, &c.goal) else {
            continue;
        };
        lines.push(format!(
            "- 구역 {}: {}건(되돌림 {})",
            e(&zone.title),
            c.done,
            c.undone
        ));
    }
    // 묻기 카드.
    let asks = store.ask_counts_since(since).unwrap_or_default();
    if asks != lucia_store::AskCounts::default() {
        lines.push(format!(
            "- 묻기 카드: 올림 {} · 승인 {} · 거절 {} · 미룸 {}",
            asks.asked, asks.approved, asks.denied, asks.deferred
        ));
    }
    let cost = store
        .cost_for_purposes(
            since,
            now + chrono::Duration::seconds(1),
            super::SELF_PURPOSES,
        )
        .unwrap_or(0.0);
    lines.push(format!("- 자율 비용(스스로 시작한 실행) ${cost:.2}"));
    let mut out = String::from("## 자율(지난 7일)\n");
    let mut used = 0;
    for line in lines {
        let n = line.chars().count() + 1;
        if used + n > MAX_CHARS {
            out.push_str("- …\n");
            break;
        }
        used += n;
        let _ = writeln!(out, "{line}");
    }
    out
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use chrono::Duration;
    use lucia_store::NewAutonomyAction;

    use super::*;
    use crate::bounds::narrow::{Mark, NARROWED_KEY};

    fn line(s: &Store, item: Item, goal: Option<&str>, at: DateTime<Utc>) -> i64 {
        s.add_autonomy_action(
            &NewAutonomyAction {
                run: Some("briefing-1"),
                task: None,
                tool: "note_add",
                item: item.id(),
                nature: "mine",
                level: "quiet",
                summary: "책상 메모",
                cause: "아침 브리핑",
                undo: None,
                goal,
            },
            at,
        )
        .unwrap()
    }

    #[test]
    fn the_autonomy_section_counts_areas_marks_zones_and_cost() {
        let s = Store::open_in_memory().unwrap();
        let tz = chrono_tz::Asia::Seoul;
        let now = Utc::now();
        let since = now - Duration::days(7);
        // 빈 주: 쓰기 없음과 비용 0만.
        assert_eq!(
            section(&s, since, now, tz),
            "## 자율(지난 7일)\n- 묻지 않고 한 쓰기 없음\n- 자율 비용(스스로 시작한 실행) $0.00\n"
        );
        crate::bounds::zones::tests::zone(&s, "goal-z", "집 관리", "{}");
        let a = line(&s, Item::Notes, Some("goal-z"), now - Duration::hours(2));
        line(&s, Item::Notes, None, now - Duration::hours(3));
        // 기간 밖은 세지 않는다.
        line(&s, Item::Notes, None, now - Duration::days(9));
        s.mark_autonomy_undone(a, "카드", now).unwrap();
        let mut marks = BTreeMap::new();
        marks.insert(
            Item::Upkeep.id(),
            Mark {
                at: now - Duration::hours(1),
                from: "quiet".into(),
                to: "notify".into(),
                zone: None,
                zone_title: None,
                undos: 2,
                cleared_at: None,
            },
        );
        s.set_setting(NARROWED_KEY, &serde_json::to_string(&marks).unwrap(), now)
            .unwrap();
        let out = section(&s, since, now, tz);
        let notes = Item::Notes.spec();
        let upkeep = Item::Upkeep.spec();
        assert!(
            out.contains(&format!("- {}: {} 2건(되돌림 1)", notes.area, notes.action)),
            "{out}"
        );
        assert!(
            out.contains(&format!(
                "- 자동으로 좁힘: {} {} 조용히→하고 알림",
                upkeep.area, upkeep.action
            )),
            "{out}"
        );
        assert!(out.contains("- 구역 집 관리: 1건(되돌림 1)"), "{out}");
        assert!(
            !out.contains("묻기 카드"),
            "카드가 없으면 그 줄이 없다: {out}"
        );
        assert!(out.chars().count() <= MAX_CHARS + 40);
    }
}
