//! 스킬 돌보기(결정 0079 B3-나): 실패 세기와 오래됨이 된 스킬을 읽으려다 막힌 기록. 판단은 데몬
//! (`luciad::skill_care`)이 한다.

use chrono::{DateTime, Utc};
use rusqlite::params;

use crate::{Result, Store, parse_ts, ts};

impl Store {
    /// 스킬을 읽은 작업이 실패로 끝났거나 사람이 완료 확인 카드에서 [아직]을 눌렀으면(카드가 실제로 올라간 거절만) 그
    /// 스킬의 실패를 센다. 같은 작업의 같은 스킬은 한 번만 센다(그 작업의 아직 세지 않은 사용을 모두 센 것으로 적는다).
    /// [아직] 뒤에 다시 읽은 사용은 다음 결과에 센다. 센 (스킬, 작업).
    pub fn count_skill_failures(
        &self,
        task_done_kind: &str,
        now: DateTime<Utc>,
    ) -> Result<Vec<(String, String)>> {
        let mut stmt = self.conn.prepare(
            "SELECT DISTINCT u.slug, u.task_id FROM skill_uses u JOIN tasks t ON t.id = u.task_id
             WHERE u.failed_at IS NULL AND u.counted = 0 AND t.status = 'failed'
             UNION
             SELECT DISTINCT u.slug, u.task_id FROM skill_uses u JOIN approvals a
               ON a.kind = ?1 AND json_extract(a.payload, '$.task') = u.task_id
             WHERE u.failed_at IS NULL AND u.counted = 0 AND a.status = 'denied'
               AND a.card_ref IS NOT NULL AND a.decided_at IS NOT NULL AND u.at <= a.decided_at",
        )?;
        let pairs: Vec<(String, String)> = stmt
            .query_map([task_done_kind], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (slug, task) in &pairs {
            self.conn.execute(
                "UPDATE skill_uses SET failed_at = ?3 WHERE slug = ?1 AND task_id = ?2 AND failed_at IS NULL AND counted = 0",
                params![slug, task, ts(now)],
            )?;
            self.conn.execute(
                "UPDATE skills SET failures = failures + 1 WHERE slug = ?1",
                [slug],
            )?;
        }
        Ok(pairs)
    }

    /// `since` 뒤에 센 실패(스킬마다 작업 수와 가장 최근에 센 때). 스킬 이름순.
    pub fn skill_failures_since(
        &self,
        since: DateTime<Utc>,
    ) -> Result<Vec<(String, i64, DateTime<Utc>)>> {
        let mut stmt = self.conn.prepare(
            "SELECT slug, count(DISTINCT task_id), max(failed_at) FROM skill_uses
             WHERE failed_at >= ?1 GROUP BY slug ORDER BY slug",
        )?;
        let rows = stmt.query_map([ts(since)], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        let mut out = Vec::new();
        for r in rows {
            let (slug, n, at) = r?;
            out.push((slug, n, parse_ts(&at)?));
        }
        Ok(out)
    }

    /// 오래됨인 스킬을 읽으려다 막혔다(`skill_read`·스크립트 다리). 오래됨이 아니면 적지 않는다.
    pub fn note_skill_blocked(&self, slug: &str, now: DateTime<Utc>) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE skills SET blocked_reads = blocked_reads + 1, last_blocked_at = ?2
             WHERE slug = ?1 AND status = 'stale'",
            params![slug, ts(now)],
        )? == 1)
    }

    /// 오래됨이 된 뒤 읽으려다 막힌 적이 있는 스킬: (이름, 막힌 수, 마지막으로 막힌 때).
    pub fn blocked_stale_skills(&self) -> Result<Vec<(String, i64, DateTime<Utc>)>> {
        let mut stmt = self.conn.prepare(
            "SELECT slug, blocked_reads, last_blocked_at FROM skills
             WHERE status = 'stale' AND blocked_reads > 0 AND last_blocked_at IS NOT NULL ORDER BY slug",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        let mut out = Vec::new();
        for r in rows {
            let (slug, n, at) = r?;
            out.push((slug, n, parse_ts(&at)?));
        }
        Ok(out)
    }

    /// 오래됨인 스킬을 `status`로 되살린다: 막힌 기록을 비우고, 마지막으로 쓴 때를 `used_at`(막힌 때)으로 둔다(나이
    /// 먹이기가 곧바로 다시 오래됨으로 돌리지 않게). 오래됨이 아니면 하지 않는다.
    pub fn revive_skill(
        &self,
        slug: &str,
        status: crate::SkillStatus,
        used_at: DateTime<Utc>,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE skills SET status = ?2, blocked_reads = 0, last_blocked_at = NULL,
                last_used_at = max(coalesce(last_used_at, ''), ?3), updated_at = ?4
             WHERE slug = ?1 AND status = 'stale'",
            params![slug, status.as_str(), ts(used_at), ts(now)],
        )? == 1)
    }
}
