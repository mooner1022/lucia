//! 사람 없는 실행에 싣는 `<bounds>` 블록(결정 0078 A3-나 3절): 이 실행에 실제로 적용되는 틀을 네 묶음으로
//! (알아서 / 하고 알림 / 카드 / 할 수 없음) 남은 예산과 함께 보인다. 다른 설정이 정하는 항목(사이트 위임의 동작,
//! 말 걸기, 애드온)은 다섯째 줄 "따로 정한 대로"에 둔다. 대화에는 싣지 않는다.
//!
//! 수준은 권한 모드(엄격)·외부 글 읽음·자율 멈춤·자율 예산을 본 [`super::decide`]의 답이고, 이 실행의 도구 범위에
//! 그 항목의 도구가 없으면 "할 수 없음"이다. 1.2 KB를 넘으면 영역 이름만 남긴다.

use std::fmt::Write as _;

use chrono::{DateTime, Utc};
use lucia_store::Store;

use super::{Decision, Facts, Item, Kind, Level};
use crate::tools::Policy;

/// 블록의 크기 한도(바이트).
pub const MAX_BYTES: usize = 1200;

/// 블록을 만들 실행.
#[derive(Debug, Clone, Copy)]
pub struct BlockFor<'a> {
    /// 실행 id(외부 글 읽음·스스로 시작함·카드 예산을 본다). 아직 없으면 `None`.
    pub run: Option<&'a str>,
    /// 이 실행의 도구 범위. `None`이면 도구 범위로 거르지 않는다.
    pub grants: Option<&'a Policy>,
    /// 실행 전체를 외부 글에 닿은 것으로 다룬다(숙고처럼 외부 글을 싣고 시작하는 실행).
    pub tainted: bool,
}

/// 묶음.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bucket {
    /// 묻지 않고 한다(장부에만).
    Quiet,
    /// 하고 나서 알린다.
    Notify,
    /// 카드로 청한다.
    Card,
    /// 하지 않는다.
    Never,
    /// 다른 설정이 정한 대로 한다(사이트 위임, 말 걸기 횟수, 애드온의 도구별 설정).
    Elsewhere,
}

impl Bucket {
    const ALL: [Bucket; 5] = [
        Bucket::Quiet,
        Bucket::Notify,
        Bucket::Card,
        Bucket::Never,
        Bucket::Elsewhere,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Quiet => "알아서 한다",
            Self::Notify => "하고 나서 알린다",
            Self::Card => "카드로 청한다",
            Self::Never => "할 수 없다",
            Self::Elsewhere => "따로 정한 대로 한다",
        }
    }
}

/// 이 실행의 도구 범위에 항목의 도구가 하나라도 열렸는가. 기억의 ‘나’ 갈래와 위임하지 않은 사이트 읽기는
/// 같은 도구가 안에서 고른다.
fn open_in(grants: &Policy, item: Item) -> bool {
    let carrier = match item {
        Item::MemorySelf => Item::MemoryTopic,
        Item::BrowseOther | Item::BrowseTask => Item::BrowseGranted,
        other => other,
    };
    crate::tools::TOOLS
        .iter()
        .any(|t| t.item == Some(carrier) && grants.allows_spec(t))
}

/// 항목 하나가 이 실행에서 어느 묶음인가.
pub fn bucket(item: Item, level: Option<Level>, facts: Facts, open: bool) -> Bucket {
    if !open {
        return Bucket::Never;
    }
    let spec = item.spec();
    // 다른 설정이 정하는 항목: 멈춤·예산·돈만 보고, 그 밖에는 그 설정이 정한 대로다.
    if let Kind::Elsewhere(_) = spec.kind {
        return match super::decide(item, None, facts) {
            Decision::Deny(_) => Bucket::Never,
            _ => Bucket::Elsewhere,
        };
    }
    match super::decide(item, level, facts) {
        Decision::Deny(_) | Decision::NotOurs => Bucket::Never,
        Decision::Card(_) => Bucket::Card,
        // 루틴은 만들어 두고 켜기는 검토 카드다. 감시는 외부 글을 읽은 실행이면 검토 카드다.
        Decision::Do(_) if item == Item::Routines => Bucket::Card,
        Decision::Do(_) if item == Item::Watches && facts.tainted => Bucket::Card,
        Decision::Do(Level::Notify) => Bucket::Notify,
        Decision::Do(_) => Bucket::Quiet,
    }
}

/// 영역과 그 동작들.
type Areas = Vec<(&'static str, Vec<&'static str>)>;

/// 묶음마다 (영역, 동작들) 목록(표 순서, 같은 영역은 묶는다).
fn grouped(rows: &[(Item, Bucket)], b: Bucket) -> Areas {
    let mut out: Areas = Vec::new();
    for (item, _) in rows.iter().filter(|(_, x)| *x == b) {
        let spec = item.spec();
        // 따로 정하는 항목은 무엇이 정하는지를 쓴다.
        let action = match spec.kind {
            Kind::Elsewhere(by) if b == Bucket::Elsewhere => by,
            _ => spec.action,
        };
        match out.iter_mut().find(|(area, _)| *area == spec.area) {
            Some((_, actions)) => actions.push(action),
            None => out.push((spec.area, vec![action])),
        }
    }
    out
}

/// 묶음 한 줄. `short`에 든 (묶음, 영역)은 동작을 빼고 영역 이름만 쓴다.
fn line(
    b: Bucket,
    groups: &[(&'static str, Vec<&'static str>)],
    short: &[(Bucket, &'static str)],
) -> String {
    if groups.is_empty() {
        return format!("- {}: 없음", b.label());
    }
    let parts: Vec<String> = groups
        .iter()
        .map(|(area, actions)| {
            if short.contains(&(b, *area)) {
                (*area).to_owned()
            } else {
                format!("{area}({})", actions.join(", "))
            }
        })
        .collect();
    format!("- {}: {}", b.label(), parts.join("; "))
}

/// 남은 예산 한 줄.
fn budget_line(store: &Store, tz: chrono_tz::Tz, run: Option<&str>, now: DateTime<Utc>) -> String {
    let mut s = String::from("남은 예산: ");
    let mine = run.is_some_and(|r| !r.is_empty() && super::self_started(store, r));
    if mine {
        match super::autonomy_cap(store) {
            Some(cap) => {
                let left = (cap - super::autonomy_spent(store, tz, now)).max(0.0);
                let _ = write!(s, "오늘 자율 예산 ${left:.2}, ");
            }
            None => s.push_str("오늘 자율 예산 한도 없음, "),
        }
    }
    let today =
        crate::asks::per_day(store).saturating_sub(crate::asks::today_count(store, tz, now));
    let _ = write!(s, "오늘 남은 카드 {today}장");
    // 실행 id가 아직 없으면 새 실행이다(쓴 카드 없음).
    let used = run
        .filter(|r| !r.is_empty())
        .map(|r| {
            store
                .asks_asked_in_scope(&crate::asks::scope_of(r))
                .unwrap_or(0)
        })
        .unwrap_or(0);
    let _ = write!(
        s,
        ", 이 실행에 남은 카드 {}장",
        crate::asks::per_run(store).saturating_sub(used)
    );
    s.push('.');
    s
}

/// 이 실행의 `<bounds>` 블록. 실행이 맡은 구역 안이면 그 구역의 덮어쓰기를 본다(결정 0078 A4).
pub fn block(store: &Store, tz: chrono_tz::Tz, at: BlockFor<'_>, now: DateTime<Utc>) -> String {
    let zone = super::zones::zone_of_run(store, at.run);
    block_in(store, tz, at, zone.as_ref(), now)
}

/// [`block`]과 같되 구역을 주어서(실행 id가 아직 없는 구역 점검). 구역이 없으면 [`block`]과 한 글자도 다르지 않다.
pub fn block_in(
    store: &Store,
    tz: chrono_tz::Tz,
    at: BlockFor<'_>,
    zone: Option<&super::zones::Zone>,
    now: DateTime<Utc>,
) -> String {
    let mut facts = super::facts(store, tz, at.run, false, now);
    facts.tainted |= at.tainted;
    let bounds = super::load(store);
    let strict = crate::security::strict(store);
    let usable = zone.is_some() && super::zones::usable(store, &bounds, strict);
    // 맡긴 작업의 실행(결정 0084)에서는 "위임하지 않은 사이트 읽기"가 맡긴 작업의 수준(`browse_task`)을 따른다. 그
    // 항목 자체는 줄로 보이지 않는다(실행 하나에는 둘 가운데 하나만 적용된다).
    let task_read = at
        .run
        .filter(|r| crate::tasks::delegated_of_run(store, r).is_some())
        .and_then(|_| bounds.level(Item::BrowseTask, strict));
    let rows: Vec<(Item, Bucket)> = Item::ALL
        .into_iter()
        .filter(|item| *item != Item::BrowseTask)
        .map(|item| {
            let open = at.grants.is_none_or(|g| open_in(g, item));
            let mut level = super::zones::level_in(&bounds, strict, usable, zone, item);
            if item == Item::BrowseOther {
                level = match task_read {
                    Some(Level::Block) => Some(Level::Block),
                    Some(l) if l >= Level::Notify => Some(l),
                    _ => level,
                };
            }
            (item, bucket(item, level, facts, open))
        })
        .collect();
    let mut head = String::from("이 실행에 적용되는 틀(관리 페이지 \"자율\").");
    if strict {
        head.push_str(" 권한 모드가 엄격이라 묻기 위로는 열지 않는다.");
    }
    if facts.tainted {
        head.push_str(" 이 실행은 외부 글을 읽어 남에게 닿는 일은 카드로만 한다.");
    }
    if facts.paused {
        head.push_str(" 자율 멈춤이 걸려 있다.");
    } else if !facts.budget_left {
        head.push_str(" 오늘의 자율 예산을 다 썼다.");
    }
    if let Some(line) = zone.and_then(|z| super::zones::block_line(store, &bounds, strict, z)) {
        head.push('\n');
        head.push_str(&line);
    }
    let budget = budget_line(store, tz, at.run, now);
    let groups: Vec<(Bucket, Areas)> = Bucket::ALL
        .into_iter()
        .map(|b| (b, grouped(&rows, b)))
        .collect();
    let render = |short: &[(Bucket, &'static str)]| {
        let mut out = format!("<bounds>\n{head}\n");
        for (b, g) in &groups {
            out.push_str(&line(*b, g, short));
            out.push('\n');
        }
        let _ = writeln!(out, "{budget}");
        out.push_str("</bounds>\n");
        out
    };
    // 넘으면 동작 글이 가장 긴 영역부터 하나씩 영역 이름만 남긴다.
    let mut longest: Vec<(usize, Bucket, &'static str)> = groups
        .iter()
        .flat_map(|(b, g)| {
            g.iter()
                .filter(|(_, actions)| !actions.is_empty())
                .map(move |(area, actions)| (actions.join(", ").len(), *b, *area))
        })
        .collect();
    longest.sort_by(|x, y| y.0.cmp(&x.0));
    let mut short: Vec<(Bucket, &'static str)> = Vec::new();
    let mut text = render(&short);
    for (_, b, area) in longest {
        if text.len() <= MAX_BYTES {
            return text;
        }
        short.push((b, area));
        text = render(&short);
    }
    if text.len() <= MAX_BYTES {
        return text;
    }
    // 영역 이름만으로도 넘으면(있을 수 없는 길이) 글자 경계에서 자르고 닫는다.
    let mut cut = MAX_BYTES - "\n</bounds>\n".len();
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    format!("{}\n</bounds>\n", &text[..cut])
}

#[cfg(test)]
#[path = "block_tests.rs"]
mod tests;
