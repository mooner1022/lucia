//! 보내기 전 앞뒤 맞추기의 기록(결정 0085).

use chrono::{DateTime, Utc};
use rusqlite::params;

use crate::{Result, Store, parse_ts, ts};

/// 새 기록.
#[derive(Debug, Clone, Default)]
pub struct NewCoherenceCheck<'a> {
    pub point: &'a str,
    pub run_id: Option<&'a str>,
    pub purpose: &'a str,
    pub draft: &'a str,
    /// JSON 배열.
    pub candidates: &'a str,
    pub verdict: &'a str,
    /// JSON 배열.
    pub conflicts: &'a str,
    /// JSON 배열.
    pub repeats: &'a str,
    pub note: &'a str,
    pub cost_usd: f64,
    pub outcome: &'a str,
}

/// 기록 한 줄.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct CoherenceCheck {
    pub id: i64,
    pub at: DateTime<Utc>,
    pub point: String,
    pub run_id: Option<String>,
    pub purpose: String,
    pub draft: String,
    pub candidates: String,
    pub verdict: String,
    pub conflicts: String,
    pub repeats: String,
    pub note: String,
    pub cost_usd: f64,
    pub outcome: String,
}

const COLUMNS: &str = "id, at, point, run_id, purpose, draft, candidates, verdict, conflicts, repeats, note, cost_usd, outcome";

impl Store {
    pub fn add_coherence_check(
        &self,
        c: &NewCoherenceCheck<'_>,
        now: DateTime<Utc>,
    ) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO coherence_checks (at, point, run_id, purpose, draft, candidates, verdict, conflicts, repeats, note, cost_usd, outcome)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                ts(now),
                c.point,
                c.run_id,
                c.purpose,
                c.draft,
                c.candidates,
                c.verdict,
                c.conflicts,
                c.repeats,
                c.note,
                c.cost_usd,
                c.outcome
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn set_coherence_outcome(&self, id: i64, outcome: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE coherence_checks SET outcome = ?2 WHERE id = ?1",
            params![id, outcome],
        )?;
        Ok(())
    }

    /// `since` 뒤로 판정기를 부른 검사 수(건너뛴 것은 세지 않는다). 하루 상한에 쓴다.
    pub fn coherence_judged_since(&self, since: DateTime<Utc>) -> Result<i64> {
        Ok(self.conn.query_row(
            "SELECT COUNT(*) FROM coherence_checks WHERE at >= ?1 AND verdict IN ('ok', 'conflict', 'failed')",
            [ts(since)],
            |r| r.get(0),
        )?)
    }

    /// `since` 이후 결과가 `outcome`인 기록 수(보내지 않은 숙고의 말이 깨우는 수 상한).
    pub fn coherence_outcomes_since(&self, since: DateTime<Utc>, outcome: &str) -> Result<i64> {
        Ok(self.conn.query_row(
            "SELECT COUNT(*) FROM coherence_checks WHERE at >= ?1 AND outcome = ?2",
            params![ts(since), outcome],
            |r| r.get(0),
        )?)
    }

    /// 최근 기록(최근 것부터).
    pub fn recent_coherence_checks(&self, limit: usize) -> Result<Vec<CoherenceCheck>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM coherence_checks ORDER BY id DESC LIMIT ?1"
        ))?;
        let rows = stmt.query_map([limit as i64], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, String>(8)?,
                r.get::<_, String>(9)?,
                r.get::<_, String>(10)?,
                r.get::<_, f64>(11)?,
                r.get::<_, String>(12)?,
            ))
        })?;
        rows.map(|r| {
            let (
                id,
                at,
                point,
                run_id,
                purpose,
                draft,
                candidates,
                verdict,
                conflicts,
                repeats,
                note,
                cost_usd,
                outcome,
            ) = r?;
            Ok(CoherenceCheck {
                id,
                at: parse_ts(&at)?,
                point,
                run_id,
                purpose,
                draft,
                candidates,
                verdict,
                conflicts,
                repeats,
                note,
                cost_usd,
                outcome,
            })
        })
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_are_logged_counted_and_updated() {
        let store = Store::open_in_memory().unwrap();
        let now = Utc::now();
        let id = store
            .add_coherence_check(
                &NewCoherenceCheck {
                    point: "report",
                    purpose: "followup",
                    draft: "말",
                    candidates: "[1]",
                    verdict: "conflict",
                    conflicts: "[]",
                    repeats: "[]",
                    outcome: "sent",
                    ..NewCoherenceCheck::default()
                },
                now,
            )
            .unwrap();
        store
            .add_coherence_check(
                &NewCoherenceCheck {
                    point: "speech",
                    draft: "말",
                    candidates: "[]",
                    verdict: "skipped",
                    conflicts: "[]",
                    repeats: "[]",
                    ..NewCoherenceCheck::default()
                },
                now,
            )
            .unwrap();
        assert_eq!(
            store
                .coherence_judged_since(now - chrono::Duration::hours(1))
                .unwrap(),
            1
        );
        store.set_coherence_outcome(id, "fixed").unwrap();
        let hour_ago = now - chrono::Duration::hours(1);
        assert_eq!(
            store.coherence_outcomes_since(hour_ago, "fixed").unwrap(),
            1
        );
        assert_eq!(
            store
                .coherence_outcomes_since(hour_ago, "withheld")
                .unwrap(),
            0
        );
        let list = store.recent_coherence_checks(5).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[1].outcome, "fixed");
        assert_eq!(list[1].run_id, None);
    }
}
