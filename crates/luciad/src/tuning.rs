//! 문지기 문턱의 계산과 제안(결정 0079 B4). 모델을 부르지 않는다.
//!
//! - 라벨이 달린 문지기 줄(최근 [`DAYS`]일)이 [`MIN_LABELS`]개 이상일 때만 한다. 줄마다 그 판정 때 실제로 쓴 문턱
//!   (후보 문턱 + `lift`)으로 다시 계산한다([`crate::thinking::replay`]).
//! - 격자: 문턱 [`THETA_FROM`]~[`THETA_TO`]를 [`THETA_STEP`] 걸음, 가중치 넷은 각각 [`WEIGHT_GRID`] [제안]. 어긋남
//!   ([`crate::thinking::disagrees`])이 가장 적은 조합을 고르고, 동률이면 지금 값에 가장 가까운 것.
//! - 지금보다 어긋남이 [`MIN_GAIN`]건 이상, 그리고 지금의 [`MIN_GAIN_RATIO`] 이상 줄 때만 제안 카드(`gate_threshold`,
//!   주 1회)를 만든다. 자동으로 적용하지 않는다(사용자가 고른 것: 제안 카드).

use chrono::{DateTime, Datelike as _, Duration, NaiveDate, Utc};
use lucia_store::{Store, Thought};
use serde_json::{Value, json};

use crate::thinking::{self as th, Params, keys};

/// 계산에 필요한 라벨 수.
pub const MIN_LABELS: usize = 20;
/// 라벨을 읽는 날 수(생각 로그의 보관 기간).
pub const DAYS: i64 = 90;
/// 문턱 격자 [제안].
pub const THETA_FROM: f64 = 2.5;
pub const THETA_TO: f64 = 4.0;
pub const THETA_STEP: f64 = 0.1;
/// 가중치 격자(넷 각각) [제안].
pub const WEIGHT_GRID: [f64; 3] = [0.5, 1.0, 1.5];
/// 제안하려면 줄어야 하는 어긋남 수.
pub const MIN_GAIN: usize = 2;
/// 제안하려면 줄어야 하는 어긋남의 비율(지금 어긋남 대비).
pub const MIN_GAIN_RATIO: f64 = 0.1;
/// 마지막으로 계산한 주(ISO 주, 설정 키). 한 주에 한 번만 계산한다.
pub const WEEK_KEY: &str = "dream.gate_tuned_week";

/// 문지기의 값(문턱과 가중치 넷).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Values {
    pub theta_wake: f64,
    pub weights: [f64; 4],
}

impl Values {
    pub fn of(p: &Params) -> Self {
        Self {
            theta_wake: p.theta_wake,
            weights: p.weights,
        }
    }

    fn apply(&self, p: &Params) -> Params {
        Params {
            theta_wake: self.theta_wake,
            weights: self.weights,
            ..p.clone()
        }
    }

    /// 두 값의 거리(문턱과 가중치의 차의 합).
    fn distance(&self, o: &Values) -> f64 {
        (self.theta_wake - o.theta_wake).abs()
            + self
                .weights
                .iter()
                .zip(o.weights.iter())
                .map(|(a, b)| (a - b).abs())
                .sum::<f64>()
    }

    fn same(&self, o: &Values) -> bool {
        self.distance(o) < 1e-9
    }

    fn to_json(self) -> Value {
        json!({ "theta_wake": round(self.theta_wake), "weights": self.weights.map(round) })
    }

    fn from_json(v: &Value) -> Option<Self> {
        let theta_wake = v["theta_wake"].as_f64()?;
        let w = v["weights"].as_array()?;
        if w.len() != 4 {
            return None;
        }
        let mut weights = [0.0; 4];
        for (i, x) in w.iter().enumerate() {
            weights[i] = x.as_f64()?;
        }
        Some(Self {
            theta_wake,
            weights,
        })
    }

    /// 사람이 읽는 가중치("긴급성 1.0·정보 격차 1.5·…").
    fn weights_text(&self) -> String {
        th::CRITERIA
            .iter()
            .zip(self.weights.iter())
            .map(|((_, l), w)| format!("{l} {w:.1}"))
            .collect::<Vec<_>>()
            .join("·")
    }
}

fn round(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// 계산 결과.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// 라벨이 모자라다(라벨 수).
    TooFew(usize),
    /// 지금 값이 가장 낫거나 나아지는 것이 작다.
    Keep {
        labels: usize,
        misses: usize,
        best: usize,
    },
    /// 제안할 값.
    Propose(Proposal),
}

/// 제안할 값과 근거.
#[derive(Debug, Clone, PartialEq)]
pub struct Proposal {
    pub labels: usize,
    pub current: Values,
    pub misses_before: usize,
    pub next: Values,
    pub misses_after: usize,
}

impl Proposal {
    pub fn title(&self) -> String {
        format!(
            "깨우는 문턱을 {:.1}에서 {:.1}로 바꿀까요?",
            self.current.theta_wake, self.next.theta_wake
        )
    }

    pub fn detail(&self) -> String {
        let mut out = format!(
            "라벨 {}개 가운데 어긋남 {} → {}. 문턱 {:.1} → {:.1}.",
            self.labels,
            self.misses_before,
            self.misses_after,
            self.current.theta_wake,
            self.next.theta_wake
        );
        if !self.current.same(&Values {
            theta_wake: self.current.theta_wake,
            weights: self.next.weights,
        }) {
            out.push_str(&format!(
                " 가중치 {} → {}.",
                self.current.weights_text(),
                self.next.weights_text()
            ));
        }
        out.push_str(" 라벨 단 문지기 판정을 새 값으로 다시 계산한 결과입니다.");
        out
    }

    pub fn payload(&self) -> Value {
        json!({
            "next": self.next.to_json(),
            "current": self.current.to_json(),
            "labels": self.labels,
            "misses_before": self.misses_before,
            "misses_after": self.misses_after,
        })
    }
}

/// 라벨이 달린 문지기 줄(최근 [`DAYS`]일, 오래된 것부터).
pub fn labeled_gate_rows(store: &Store, now: DateTime<Utc>) -> Vec<Thought> {
    store
        .thoughts_since(now - Duration::days(DAYS))
        .unwrap_or_default()
        .into_iter()
        .filter(|t| t.mode == th::GATE_MODE && t.label.is_some())
        .collect()
}

/// 이 값으로 다시 계산했을 때 라벨과 어긋나는 줄 수.
pub fn misses(p: &Params, rows: &[Thought]) -> usize {
    rows.iter()
        .filter_map(|t| th::replay(p, t))
        .filter(|r| th::disagrees(r.label.as_deref(), &r.after, &r.before))
        .count()
}

/// 격자의 모든 조합(문턱 × 가중치).
pub fn grid() -> Vec<Values> {
    let steps = ((THETA_TO - THETA_FROM) / THETA_STEP).round() as usize;
    let mut out = Vec::new();
    for s in 0..=steps {
        let theta_wake = round(THETA_FROM + THETA_STEP * s as f64);
        for a in WEIGHT_GRID {
            for b in WEIGHT_GRID {
                for c in WEIGHT_GRID {
                    for d in WEIGHT_GRID {
                        out.push(Values {
                            theta_wake,
                            weights: [a, b, c, d],
                        });
                    }
                }
            }
        }
    }
    out
}

/// 지금 값(`p`)과 라벨 달린 문지기 줄로 계산한다.
pub fn compute(p: &Params, rows: &[Thought]) -> Outcome {
    let labels = rows.len();
    if labels < MIN_LABELS {
        return Outcome::TooFew(labels);
    }
    let current = Values::of(p);
    let now_misses = misses(p, rows);
    let mut best: Option<(usize, f64, Values)> = None;
    for v in grid() {
        let m = misses(&v.apply(p), rows);
        let d = v.distance(&current);
        let better = match &best {
            None => true,
            Some((bm, bd, _)) => m < *bm || (m == *bm && d < *bd - 1e-9),
        };
        if better {
            best = Some((m, d, v));
        }
    }
    let Some((best_misses, _, next)) = best else {
        return Outcome::Keep {
            labels,
            misses: now_misses,
            best: now_misses,
        };
    };
    let gain = now_misses.saturating_sub(best_misses);
    if gain < MIN_GAIN || (gain as f64) < MIN_GAIN_RATIO * now_misses as f64 || next.same(&current)
    {
        return Outcome::Keep {
            labels,
            misses: now_misses,
            best: best_misses.min(now_misses),
        };
    }
    Outcome::Propose(Proposal {
        labels,
        current,
        misses_before: now_misses,
        next,
        misses_after: best_misses,
    })
}

/// 그 밤(`YYYY-MM-DD`)의 ISO 주(`2026-W49`). 날짜를 읽지 못하면 `None`.
pub fn iso_week(night: &str) -> Option<String> {
    let d = NaiveDate::parse_from_str(night, "%Y-%m-%d").ok()?;
    let w = d.iso_week();
    Some(format!("{}-W{:02}", w.year(), w.week()))
}

/// 제안의 열쇠(주 1회).
pub fn key(week: &str) -> String {
    format!("{}:{week}", crate::suggestions::kind::GATE_THRESHOLD)
}

/// 꿈의 코드 점검이 하는 것: 이번 주에 아직 계산하지 않았으면 계산한다. (제안할 것, 일기에 덧붙일 글).
/// 라벨이 모자라면 아무것도 하지 않는다(주 도장도 찍지 않아 라벨이 차면 그 주 안에 다시 본다).
pub fn nightly(
    store: &Store,
    night: &str,
    now: DateTime<Utc>,
) -> (Option<crate::suggestions::Draft>, Option<String>) {
    let Some(week) = iso_week(night) else {
        return (None, None);
    };
    if store.setting(WEEK_KEY).ok().flatten().as_deref() == Some(week.as_str()) {
        return (None, None);
    }
    // 열린 문턱 제안이 있으면 새로 계산하지 않는다(한 번에 하나).
    let open = store
        .open_suggestions()
        .unwrap_or_default()
        .iter()
        .any(|s| s.kind == crate::suggestions::kind::GATE_THRESHOLD);
    if open {
        return (None, None);
    }
    let rows = labeled_gate_rows(store, now);
    let outcome = compute(&Params::load(store), &rows);
    if matches!(outcome, Outcome::TooFew(_)) {
        return (None, None);
    }
    let _ = store.set_setting(WEEK_KEY, &week, now);
    match outcome {
        Outcome::TooFew(_) => (None, None),
        Outcome::Keep { labels, misses, .. } => (
            None,
            Some(format!(
                "깨우는 문턱: 지금 값이 가장 낫다(라벨 {labels}개, 어긋남 {misses})"
            )),
        ),
        Outcome::Propose(p) => {
            let since = rows.first().map_or(now, |t| t.at);
            (
                Some(crate::suggestions::Draft {
                    kind: crate::suggestions::kind::GATE_THRESHOLD,
                    key: key(&week),
                    title: p.title(),
                    detail: p.detail(),
                    payload: p.payload(),
                    since,
                }),
                None,
            )
        }
    }
}

/// [진행]: payload의 값을 생각 설정에 쓴다. 그 사이 지금 값이 달라졌으면 `Err(까닭)`(하지 않는다).
/// 사용자가 누른 것이라 활동 기록에 남긴다(관리 화면의 설정 저장과 같은 꼴).
pub fn apply(
    store: &Store,
    id: i64,
    payload: &Value,
    now: DateTime<Utc>,
) -> Result<String, String> {
    let (Some(current), Some(next)) = (
        Values::from_json(&payload["current"]),
        Values::from_json(&payload["next"]),
    ) else {
        return Err("제안 자료에 값이 없다".into());
    };
    let p = Params::load(store);
    if (p.theta_wake - current.theta_wake).abs() > 0.005
        || p.weights
            .iter()
            .zip(current.weights.iter())
            .any(|(a, b)| (a - b).abs() > 0.005)
    {
        return Err("깨우는 문턱이나 가중치가 그 사이 바뀌었다".into());
    }
    let pairs = [
        (keys::THETA_WAKE, next.theta_wake),
        (keys::W_URGENCY, next.weights[0]),
        (keys::W_GAP, next.weights[1]),
        (keys::W_EFFECT, next.weights[2]),
        (keys::W_RELEVANCE, next.weights[3]),
    ];
    for (k, v) in pairs {
        store
            .set_setting(k, &v.to_string(), now)
            .map_err(|e| e.to_string())?;
    }
    let note = format!(
        "깨우는 문턱을 {:.1}에서 {:.1}로 바꿨다(가중치 {})",
        current.theta_wake,
        next.theta_wake,
        next.weights_text()
    );
    let _ = store.add_activity(
        "thinking",
        &format!("생각 틱 값을 바꿨다(꿈 제안 #{id}, {note})"),
        None,
        now,
    );
    Ok(note)
}

#[cfg(test)]
mod tests;
