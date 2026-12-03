//! 꿈(결정 0079): 밤의 청소와 일기. 무엇을 언제 지울지는 데몬이 정하고, 여기는 지우고 세고 적기만 한다.

use chrono::{DateTime, Utc};
use rusqlite::{OptionalExtension as _, params};

use crate::{Result, Store, parse_opt_ts, parse_ts, ts};

/// 꿈 일기 한 줄.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Dream {
    pub night: String,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
    /// 단계별 결과(JSON).
    pub stages: serde_json::Value,
    /// 청소가 지운 줄 수(JSON: 표 → 수).
    pub removed: serde_json::Value,
    /// 돌아볼 것(JSON 목록).
    pub review: serde_json::Value,
    pub cost_usd: f64,
    pub note: String,
    /// 그 밤의 실행 id들(되새김·통합, 결정 0079 B2). 밤의 비용과 밤 통째 되돌리기가 읽는다.
    pub runs: Vec<String>,
    /// 모델 단계가 미뤄져 기다리는 중이다(사용자가 깨어 있었다).
    pub pending: bool,
    /// 실제로 일한 시간(밀리초). B2 전의 밤은 0이다(그때는 끝난 때 − 시작한 때).
    pub duration_ms: i64,
    /// 되돌리기 기준점(JSON: {슬러그: {rev, archived}}). B2 전의 밤은 없다.
    pub checkpoint: Option<serde_json::Value>,
    /// 되새김이 대화에서 읽은 정정(결정 0079 B3, 한 줄씩). 평가 단계의 입력이다.
    pub corrections: Vec<String>,
}

/// 일기에 쓸 것(한 패스가 끝났거나 도는 중에 남기는 것).
#[derive(Debug, Clone)]
pub struct DreamSave<'a> {
    pub stages: &'a serde_json::Value,
    pub removed: &'a serde_json::Value,
    pub review: &'a [ReviewItem],
    pub cost_usd: f64,
    pub note: &'a str,
    pub duration_ms: i64,
    pub pending: bool,
    /// 끝난 때. 도는 중에 남기면 `None`(화면에는 "끝나지 않음").
    pub finished_at: Option<DateTime<Utc>>,
}

/// 기억 항목 하나의 사용 기록: 읽은 것(`memory_read`)과 생각 틱이 꺼내 쓴 것(결정 0079 B2).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MemoryUsage {
    pub last_read_at: Option<DateTime<Utc>>,
    pub read_count: i64,
    pub last_recalled_at: Option<DateTime<Utc>>,
    pub recall_count: i64,
}

/// 돌아볼 것 하나(지우지 않는다. 사람이나 자기 평가가 본다).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ReviewItem {
    /// 종류: `memory_unread`, `routine_paused`, `goal_idle`, `skill_stale`, `grant_idle`, `watch_paused`.
    pub kind: String,
    pub id: String,
    pub text: String,
}

/// 청소의 기한(그 전의 것을 지운다). `None`이면 그 표는 지우지 않는다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PruneBefore {
    pub old_activity: Option<DateTime<Utc>>,
    pub old_run_tools: Option<DateTime<Utc>>,
    pub old_signals: Option<DateTime<Utc>>,
    pub old_notices: Option<DateTime<Utc>>,
    /// 닫힌 승인·후속 조치·독촉.
    pub old_closed: Option<DateTime<Utc>>,
    /// 기억·스킬의 옛 판. 항목마다 최근 `keep_revisions`판은 나이와 상관없이 남긴다.
    pub old_revisions: Option<DateTime<Utc>>,
    pub keep_revisions: usize,
    pub old_skill_uses: Option<DateTime<Utc>>,
}

/// 돌아볼 것을 고르는 기준(그 전부터 그대로인 것).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReviewBefore {
    /// 읽기를 적기 시작한 지 이 기간이 안 됐으면 `None`(아직 "오래 안 읽었다"를 말할 수 없다).
    pub memory_unread: Option<DateTime<Utc>>,
    pub routine_paused: DateTime<Utc>,
    pub goal_idle: DateTime<Utc>,
    pub grant_idle: DateTime<Utc>,
    pub watch_paused: DateTime<Utc>,
}

/// 통합의 연산 하나(결정 0079 B2-나). 상태: `applied`(적용), `held`(보류: 사람이 적용하거나 버린다), `ask`(물어보기),
/// `discarded`(버림), `undone`(되돌림), `dismissed`(사람이 버림·닫음).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct DreamOp {
    pub id: i64,
    pub night: String,
    pub at: DateTime<Utc>,
    pub run_id: Option<String>,
    /// `merge`, `rewrite`, `split`, `archive`, `retitle`, `ask`.
    pub kind: String,
    /// 닿는 항목.
    pub slugs: Vec<String>,
    /// 한 줄(무엇을 왜).
    pub summary: String,
    /// 검증한 연산(보류한 것을 나중에 적용할 때 쓴다).
    pub payload: serde_json::Value,
    pub status: String,
    /// 보류·버림의 까닭.
    pub reason: String,
    /// 되돌릴 자료(항목별 단계). 적용한 연산만.
    pub undo: Option<serde_json::Value>,
    /// 자율 장부 줄(데몬이 적용한 것만).
    pub action: Option<i64>,
    /// 사람이 적용·버림·되돌림을 한 때.
    pub decided_at: Option<DateTime<Utc>>,
}

/// 새 연산.
#[derive(Debug, Clone)]
pub struct NewDreamOp<'a> {
    pub night: &'a str,
    pub run_id: Option<&'a str>,
    pub kind: &'a str,
    pub slugs: &'a [String],
    pub summary: &'a str,
    pub payload: &'a serde_json::Value,
    pub status: &'a str,
    pub reason: &'a str,
    pub undo: Option<&'a serde_json::Value>,
}

/// 통합이 고친 것으로 세는 연산(7일 규칙). 보관만 하는 연산과 물어보기는 고치지 않는다.
const FIXING_KINDS: &str = "('merge', 'rewrite', 'split', 'retitle')";

const OP_COLUMNS: &str = "id, night, at, run_id, kind, slugs, summary, payload, status, reason, undo, action, decided_at";

type OpRaw = (
    i64,
    String,
    String,
    Option<String>,
    String,
    String,
    String,
    String,
    String,
    String,
    Option<String>,
    Option<i64>,
    Option<String>,
);

fn op_raw(r: &rusqlite::Row<'_>) -> rusqlite::Result<OpRaw> {
    Ok((
        r.get(0)?,
        r.get(1)?,
        r.get(2)?,
        r.get(3)?,
        r.get(4)?,
        r.get(5)?,
        r.get(6)?,
        r.get(7)?,
        r.get(8)?,
        r.get(9)?,
        r.get(10)?,
        r.get(11)?,
        r.get(12)?,
    ))
}

fn to_op(r: OpRaw) -> Result<DreamOp> {
    let (
        id,
        night,
        at,
        run_id,
        kind,
        slugs,
        summary,
        payload,
        status,
        reason,
        undo,
        action,
        decided,
    ) = r;
    Ok(DreamOp {
        id,
        night,
        at: parse_ts(&at)?,
        run_id,
        kind,
        slugs: serde_json::from_str(&slugs).unwrap_or_default(),
        summary,
        payload: serde_json::from_str(&payload).unwrap_or_else(|_| serde_json::json!({})),
        status,
        reason,
        undo: undo.and_then(|u| serde_json::from_str(&u).ok()),
        action,
        decided_at: parse_opt_ts(decided)?,
    })
}

struct DreamRaw {
    night: String,
    started_at: String,
    finished_at: Option<String>,
    stages: String,
    removed: String,
    review: String,
    cost_usd: f64,
    note: String,
    runs: String,
    pending: bool,
    duration_ms: i64,
    checkpoint: Option<String>,
    corrections: String,
}

fn dream(r: &rusqlite::Row<'_>) -> rusqlite::Result<DreamRaw> {
    Ok(DreamRaw {
        night: r.get(0)?,
        started_at: r.get(1)?,
        finished_at: r.get(2)?,
        stages: r.get(3)?,
        removed: r.get(4)?,
        review: r.get(5)?,
        cost_usd: r.get(6)?,
        note: r.get(7)?,
        runs: r.get(8)?,
        pending: r.get(9)?,
        duration_ms: r.get(10)?,
        checkpoint: r.get(11)?,
        corrections: r.get(12)?,
    })
}

fn to_dream(r: DreamRaw) -> Result<Dream> {
    let json = |s: &str, empty: serde_json::Value| serde_json::from_str(s).unwrap_or(empty);
    Ok(Dream {
        night: r.night,
        started_at: parse_ts(&r.started_at)?,
        finished_at: parse_opt_ts(r.finished_at)?,
        stages: json(&r.stages, serde_json::json!({})),
        removed: json(&r.removed, serde_json::json!({})),
        review: json(&r.review, serde_json::json!([])),
        cost_usd: r.cost_usd,
        note: r.note,
        runs: serde_json::from_str(&r.runs).unwrap_or_default(),
        pending: r.pending,
        duration_ms: r.duration_ms,
        checkpoint: r.checkpoint.and_then(|s| serde_json::from_str(&s).ok()),
        corrections: serde_json::from_str(&r.corrections).unwrap_or_default(),
    })
}

const DREAM_COLUMNS: &str = "night, started_at, finished_at, stages, removed, review, cost_usd, note, \
     runs, pending, duration_ms, checkpoint, corrections";

impl Store {
    /// 저장소 파일의 경로. 파일이 아닌 저장소(메모리)면 `None`.
    pub fn path(&self) -> Option<std::path::PathBuf> {
        self.conn
            .path()
            .filter(|p| !p.is_empty())
            .map(std::path::PathBuf::from)
    }

    /// 그 밤의 꿈을 시작한다. 이미 그 밤의 줄이 있으면 `false`(하룻밤에 한 번).
    pub fn begin_dream(&self, night: &str, now: DateTime<Utc>) -> Result<bool> {
        Ok(self.conn.execute(
            "INSERT OR IGNORE INTO dreams (night, started_at) VALUES (?1, ?2)",
            params![night, ts(now)],
        )? > 0)
    }

    /// 그 밤의 일기를 채운다(끝난 때를 함께 적는다).
    #[allow(clippy::too_many_arguments)]
    pub fn finish_dream(
        &self,
        night: &str,
        stages: &serde_json::Value,
        removed: &serde_json::Value,
        review: &[ReviewItem],
        cost_usd: f64,
        note: &str,
        now: DateTime<Utc>,
    ) -> Result<()> {
        self.conn.execute(
            "UPDATE dreams SET finished_at = ?2, stages = ?3, removed = ?4, review = ?5,
                cost_usd = ?6, note = ?7 WHERE night = ?1",
            params![
                night,
                ts(now),
                stages.to_string(),
                removed.to_string(),
                serde_json::to_string(review).unwrap_or_else(|_| "[]".into()),
                cost_usd,
                note
            ],
        )?;
        Ok(())
    }

    /// 그 밤의 꿈을 다시 연다(관리 화면의 "지금 꾸기"가 이미 꾼 밤에): 일기(단계·지운 것·돌아볼 것·미룸·걸린 시간)를
    /// 비우고 시작한 때를 지금으로. **실행 목록과 기준점은 지킨다**(결정 0079 B2-나): 밤 통째 되돌리기는 그 밤의 처음
    /// 기준점으로 돌아가야 하고(다시 꾼 판을 기준점으로 삼으면 앞 패스가 고친 것을 되돌릴 수 없다), 밤 예산과 비용은 그
    /// 밤의 모든 실행으로 센다. 그 밤의 줄이 없으면 만든다.
    pub fn restart_dream(&self, night: &str, now: DateTime<Utc>) -> Result<()> {
        self.conn.execute(
            "INSERT INTO dreams (night, started_at) VALUES (?1, ?2)
             ON CONFLICT(night) DO UPDATE SET started_at = ?2, finished_at = NULL, stages = '{}',
                removed = '{}', review = '[]', cost_usd = 0, note = '', pending = 0, duration_ms = 0",
            params![night, ts(now)],
        )?;
        Ok(())
    }

    /// 되돌리기 기준점을 적는다(준비 단계).
    pub fn set_dream_checkpoint(&self, night: &str, checkpoint: &serde_json::Value) -> Result<()> {
        self.conn.execute(
            "UPDATE dreams SET checkpoint = ?2 WHERE night = ?1",
            params![night, checkpoint.to_string()],
        )?;
        Ok(())
    }

    /// 그 밤의 실행 목록에 실행 id 하나를 더한다(실행을 부르기 전에: 실패한 실행의 비용도 밤에 센다).
    pub fn add_dream_run(&self, night: &str, run_id: &str) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        let runs: Option<String> = tx
            .query_row("SELECT runs FROM dreams WHERE night = ?1", [night], |r| {
                r.get(0)
            })
            .optional()?;
        let Some(runs) = runs else {
            return Ok(());
        };
        let mut list: Vec<String> = serde_json::from_str(&runs).unwrap_or_default();
        if !list.iter().any(|r| r == run_id) {
            list.push(run_id.to_owned());
        }
        tx.execute(
            "UPDATE dreams SET runs = ?2 WHERE night = ?1",
            params![night, serde_json::to_string(&list)?],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// 일기를 쓴다(한 패스가 끝났거나 도는 중). 실행 목록·기준점·시작한 때는 건드리지 않는다.
    pub fn save_dream(&self, night: &str, d: &DreamSave<'_>) -> Result<()> {
        self.conn.execute(
            "UPDATE dreams SET finished_at = ?2, stages = ?3, removed = ?4, review = ?5, cost_usd = ?6,
                note = ?7, duration_ms = ?8, pending = ?9 WHERE night = ?1",
            params![
                night,
                d.finished_at.map(ts),
                d.stages.to_string(),
                d.removed.to_string(),
                serde_json::to_string(d.review).unwrap_or_else(|_| "[]".into()),
                d.cost_usd,
                d.note,
                d.duration_ms,
                d.pending,
            ],
        )?;
        Ok(())
    }

    /// 모델 단계가 미뤄져 기다리는 밤(오래된 것부터). 보통 비어 있다(5분마다 부르므로 가볍게).
    pub fn pending_dreams(&self) -> Result<Vec<Dream>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {DREAM_COLUMNS} FROM dreams WHERE pending = 1 ORDER BY night"
        ))?;
        let rows = stmt.query_map([], dream)?;
        rows.map(|r| to_dream(r?)).collect()
    }

    /// 모든 기억 항목(보관함 포함)의 (슬러그, 지금 판, 보관했나). 꿈의 되돌리기 기준점.
    pub fn memory_checkpoint(&self) -> Result<Vec<(String, i64, bool)>> {
        let mut stmt = self.conn.prepare(
            "SELECT slug, revision, archived_at IS NOT NULL FROM memories ORDER BY slug",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn dream(&self, night: &str) -> Result<Option<Dream>> {
        self.conn
            .query_row(
                &format!("SELECT {DREAM_COLUMNS} FROM dreams WHERE night = ?1"),
                [night],
                dream,
            )
            .optional()?
            .map(to_dream)
            .transpose()
    }

    /// 최근 밤부터.
    pub fn dreams(&self, limit: usize) -> Result<Vec<Dream>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {DREAM_COLUMNS} FROM dreams ORDER BY night DESC LIMIT ?1"
        ))?;
        let rows = stmt.query_map([limit as i64], dream)?;
        rows.map(|r| to_dream(r?)).collect()
    }

    /// 통합의 연산 하나를 적는다(결정 0079 B2-나).
    pub fn add_dream_op(&self, op: &NewDreamOp<'_>, now: DateTime<Utc>) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO dream_ops (night, at, run_id, kind, slugs, summary, payload, status, reason, undo)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                op.night,
                ts(now),
                op.run_id,
                op.kind,
                serde_json::to_string(op.slugs)?,
                op.summary,
                op.payload.to_string(),
                op.status,
                op.reason,
                op.undo.map(|u| u.to_string()),
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// 연산의 상태를 바꾼다(사람이 적용·버림·닫음·되돌림을 했으면 `decided`에 그때). `undo`를 주면 되돌릴 자료도
    /// 바꾼다(보류한 것을 사람이 적용할 때). 없는 연산이면 `false`.
    pub fn set_dream_op_status(
        &self,
        id: i64,
        status: &str,
        undo: Option<&serde_json::Value>,
        decided: Option<DateTime<Utc>>,
    ) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE dream_ops SET status = ?2, undo = coalesce(?3, undo),
                decided_at = coalesce(?4, decided_at) WHERE id = ?1",
            params![id, status, undo.map(|u| u.to_string()), decided.map(ts)],
        )? > 0)
    }

    /// 연산에 자율 장부 줄을 잇는다(장부 줄의 되돌릴 자료가 연산 번호를 가리키므로 연산을 먼저 적고 잇는다).
    pub fn set_dream_op_action(&self, id: i64, action: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE dream_ops SET action = ?2 WHERE id = ?1",
            params![id, action],
        )?;
        Ok(())
    }

    pub fn dream_op(&self, id: i64) -> Result<Option<DreamOp>> {
        self.conn
            .query_row(
                &format!("SELECT {OP_COLUMNS} FROM dream_ops WHERE id = ?1"),
                [id],
                op_raw,
            )
            .optional()?
            .map(to_op)
            .transpose()
    }

    /// 그 밤의 연산(낸 순서대로).
    pub fn dream_ops_of_night(&self, night: &str) -> Result<Vec<DreamOp>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {OP_COLUMNS} FROM dream_ops WHERE night = ?1 ORDER BY id"
        ))?;
        let rows = stmt.query_map([night], op_raw)?;
        rows.map(|r| to_op(r?)).collect()
    }

    /// 이 상태들의 연산(모든 밤, 최근 밤부터). 관리 화면의 "확인이 필요한 것"(보류·물어보기)이 읽는다.
    pub fn dream_ops_with_status(&self, statuses: &[&str]) -> Result<Vec<DreamOp>> {
        if statuses.is_empty() {
            return Ok(Vec::new());
        }
        let marks = vec!["?"; statuses.len()].join(", ");
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {OP_COLUMNS} FROM dream_ops WHERE status IN ({marks})
             ORDER BY night DESC, id LIMIT 200"
        ))?;
        let rows = stmt.query_map(rusqlite::params_from_iter(statuses.iter()), op_raw)?;
        rows.map(|r| to_op(r?)).collect()
    }

    /// 그 밤에 받은 연산 수(버린 것은 세지 않는다: 하룻밤 상한).
    pub fn dream_ops_taken(&self, night: &str) -> Result<u32> {
        let n: i64 = self.conn.query_row(
            "SELECT count(*) FROM dream_ops WHERE night = ?1 AND status != 'discarded'",
            [night],
            |r| r.get(0),
        )?;
        Ok(n as u32)
    }

    /// `since` 뒤로 통합이 고친(적용한 합치기·고쳐 쓰기·나누기·이름 바꾸기, 그 뒤에 되돌린 것도) 항목(7일 규칙).
    pub fn dream_fixed_slugs_since(
        &self,
        since: DateTime<Utc>,
    ) -> Result<std::collections::BTreeSet<String>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT slugs FROM dream_ops WHERE at >= ?1 AND status IN ('applied', 'undone')
               AND kind IN {FIXING_KINDS}"
        ))?;
        let rows = stmt.query_map([ts(since)], |r| r.get::<_, String>(0))?;
        let mut out = std::collections::BTreeSet::new();
        for row in rows {
            let slugs: Vec<String> = serde_json::from_str(&row?).unwrap_or_default();
            out.extend(slugs);
        }
        Ok(out)
    }

    /// `since_night`(그 밤 포함) 뒤의 밤들에서 적용한 연산 수(그 뒤에 되돌린 것 포함)와 되돌린 수(자동 끄기).
    /// `after`가 있으면 그 뒤에 적은 연산만 센다(자동으로 끈 뒤 다시 켜면 그 전의 것을 다시 세지 않게).
    pub fn dream_op_counts(
        &self,
        since_night: &str,
        after: Option<DateTime<Utc>>,
    ) -> Result<(u32, u32)> {
        let (applied, undone): (i64, i64) = self.conn.query_row(
            "SELECT count(*), coalesce(sum(status = 'undone'), 0) FROM dream_ops
             WHERE night >= ?1 AND status IN ('applied', 'undone') AND (?2 IS NULL OR at > ?2)",
            params![since_night, after.map(ts)],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        Ok((applied as u32, undone as u32))
    }

    /// 기억 항목을 읽었다고 적는다(사용 기록). 없는 항목은 아무 일도 없다.
    pub fn touch_memory_read(&self, slug: &str, now: DateTime<Utc>) -> Result<()> {
        self.conn.execute(
            "UPDATE memories SET last_read_at = ?2, read_count = read_count + 1 WHERE slug = ?1",
            params![slug, ts(now)],
        )?;
        Ok(())
    }

    /// 생각 틱이 기억 항목을 꺼내 썼다고 적는다(결정 0079 B2). 없는 항목은 아무 일도 없다.
    pub fn touch_memory_recall(&self, slug: &str, now: DateTime<Utc>) -> Result<()> {
        self.conn.execute(
            "UPDATE memories SET last_recalled_at = ?2, recall_count = recall_count + 1
             WHERE slug = ?1",
            params![slug, ts(now)],
        )?;
        Ok(())
    }

    /// 모든 항목(보관함 포함)의 사용 기록: 읽은 것과 꺼내 쓴 것. 통합이 색인과 "안 쓰는 항목"을 만들 때 읽는다.
    pub fn memory_usages(&self) -> Result<std::collections::BTreeMap<String, MemoryUsage>> {
        let mut stmt = self.conn.prepare(
            "SELECT slug, last_read_at, read_count, last_recalled_at, recall_count FROM memories",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, i64>(4)?,
            ))
        })?;
        let mut out = std::collections::BTreeMap::new();
        for row in rows {
            let (slug, read_at, reads, recalled_at, recalls) = row?;
            out.insert(
                slug,
                MemoryUsage {
                    last_read_at: parse_opt_ts(read_at)?,
                    read_count: reads,
                    last_recalled_at: parse_opt_ts(recalled_at)?,
                    recall_count: recalls,
                },
            );
        }
        Ok(out)
    }

    /// 항목의 사용 기록(마지막으로 읽은 때, 읽은 횟수).
    pub fn memory_usage(&self, slug: &str) -> Result<Option<(Option<DateTime<Utc>>, i64)>> {
        let row: Option<(Option<String>, i64)> = self
            .conn
            .query_row(
                "SELECT last_read_at, read_count FROM memories WHERE slug = ?1",
                [slug],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        row.map(|(at, n)| Ok((parse_opt_ts(at)?, n))).transpose()
    }

    /// 기한이 지난 기록을 지운다. 표마다 지운 줄 수를 돌려준다(지운 것이 없는 표도 0으로).
    /// 한 트랜잭션으로 한다: 도중에 실패하면 아무것도 지우지 않는다.
    pub fn prune_old_records(&self, before: &PruneBefore) -> Result<Vec<(&'static str, usize)>> {
        let tx = self.conn.unchecked_transaction()?;
        let mut out: Vec<(&'static str, usize)> = Vec::new();
        if let Some(t) = before.old_activity {
            out.push((
                "activity",
                tx.execute("DELETE FROM activity WHERE at < ?1", [ts(t)])?,
            ));
        }
        if let Some(t) = before.old_run_tools {
            // 도구 호출 기록에는 때가 없다: 그 실행의 원장 줄로 나이를 본다. 원장에 없는 실행의 것은 남긴다.
            out.push((
                "run_tools",
                tx.execute(
                    "DELETE FROM run_tools WHERE run_id IN
                        (SELECT run_id FROM ledger WHERE started_at < ?1)",
                    [ts(t)],
                )?,
            ));
        }
        if let Some(t) = before.old_signals {
            // 줄은 남기고 내용만 비운다: (소스, 키)가 남아 있어야 같은 신호가 다시 들어오지 않는다.
            out.push((
                "signals",
                tx.execute(
                    "UPDATE signals SET summary = '', payload = '{}'
                     WHERE received_at < ?1 AND decided_at IS NOT NULL
                       AND (summary != '' OR payload != '{}')",
                    [ts(t)],
                )?,
            ));
        }
        if let Some(t) = before.old_notices {
            // 보낸 것만. 아직 보내지 못한 알림은 남긴다.
            out.push((
                "notices",
                tx.execute(
                    "DELETE FROM notices WHERE sent_at IS NOT NULL AND sent_at < ?1",
                    [ts(t)],
                )?,
            ));
        }
        if let Some(t) = before.old_closed {
            out.push((
                "approvals",
                tx.execute(
                    "DELETE FROM approvals WHERE status != 'pending'
                        AND coalesce(finished_at, decided_at, requested_at) < ?1",
                    [ts(t)],
                )?,
            ));
            out.push((
                "followups",
                tx.execute(
                    "DELETE FROM followups WHERE status != 'open' AND closed_at IS NOT NULL
                        AND closed_at < ?1",
                    [ts(t)],
                )?,
            ));
            out.push((
                "nudges",
                tx.execute(
                    "DELETE FROM nudges WHERE status != 'open' AND updated_at < ?1",
                    [ts(t)],
                )?,
            ));
            // 닫힌 의제(결정 0078 A2-나): 끝·접음으로 닫은 때가 기한을 넘은 것만.
            out.push((
                "agenda_items",
                tx.execute(
                    "DELETE FROM agenda_items WHERE status IN ('done', 'dropped')
                        AND closed_at IS NOT NULL AND closed_at < ?1",
                    [ts(t)],
                )?,
            ));
            // 꿈 통합의 연산(결정 0079 B2): 사람을 기다리는 것(보류·물어보기)은 남긴다.
            out.push((
                "dream_ops",
                tx.execute(
                    "DELETE FROM dream_ops WHERE status NOT IN ('held', 'ask')
                        AND coalesce(decided_at, at) < ?1",
                    [ts(t)],
                )?,
            ));
        }
        if let Some(t) = before.old_revisions {
            let keep = before.keep_revisions.max(1) as i64;
            out.push((
                "memory_revisions",
                tx.execute(
                    "DELETE FROM memory_revisions WHERE at < ?1 AND id NOT IN (
                        SELECT id FROM (
                            SELECT id, row_number() OVER (PARTITION BY slug ORDER BY id DESC) AS n
                            FROM memory_revisions
                        ) WHERE n <= ?2
                    )",
                    params![ts(t), keep],
                )?,
            ));
            out.push((
                "skill_revisions",
                tx.execute(
                    "DELETE FROM skill_revisions WHERE at < ?1 AND id NOT IN (
                        SELECT id FROM (
                            SELECT id, row_number() OVER (PARTITION BY slug ORDER BY revision DESC) AS n
                            FROM skill_revisions
                        ) WHERE n <= ?2
                    )",
                    params![ts(t), keep],
                )?,
            ));
        }
        if let Some(t) = before.old_skill_uses {
            out.push((
                "skill_uses",
                tx.execute("DELETE FROM skill_uses WHERE at < ?1", [ts(t)])?,
            ));
        }
        tx.commit()?;
        Ok(out)
    }

    /// 돌아볼 것: 오래 읽히지 않은 기억, 오래 멈춘 루틴, 진행이 없는 목표, 오래된 스킬, 안 쓰는 사이트 위임,
    /// 오래 멈춘 감시. 지우지 않는다.
    pub fn review_candidates(&self, before: &ReviewBefore) -> Result<Vec<ReviewItem>> {
        let mut out = Vec::new();
        let mut collect = |kind: &str, sql: &str, at: Option<DateTime<Utc>>| -> Result<()> {
            let mut stmt = self.conn.prepare(sql)?;
            let row = |r: &rusqlite::Row<'_>| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?));
            let rows = match at {
                Some(at) => stmt.query_map([ts(at)], row)?,
                None => stmt.query_map([], row)?,
            };
            for row in rows {
                let (id, text) = row?;
                out.push(ReviewItem {
                    kind: kind.to_owned(),
                    id,
                    text,
                });
            }
            Ok(())
        };
        if let Some(cut) = before.memory_unread {
            collect(
                "memory_unread",
                "SELECT slug, title FROM memories
                 WHERE archived_at IS NULL AND updated_at < ?1
                   AND (last_read_at IS NULL OR last_read_at < ?1)
                 ORDER BY coalesce(last_read_at, updated_at) LIMIT 30",
                Some(cut),
            )?;
        }
        collect(
            "routine_paused",
            "SELECT id, name FROM routines WHERE status = 'paused' AND updated_at < ?1
             ORDER BY updated_at LIMIT 20",
            Some(before.routine_paused),
        )?;
        collect(
            "goal_idle",
            "SELECT g.id, g.title FROM goals g WHERE g.status IN ('active', 'waiting')
               AND g.updated_at < ?1
               AND NOT EXISTS (SELECT 1 FROM goal_log l WHERE l.goal = g.id AND l.at >= ?1)
             ORDER BY g.updated_at LIMIT 20",
            Some(before.goal_idle),
        )?;
        // 오래된 스킬은 스킬 나이 먹이기가 이미 가려 둔 것이라 기준일이 없다.
        collect(
            "skill_stale",
            "SELECT slug, title FROM skills WHERE status = 'stale' ORDER BY updated_at LIMIT 20",
            None,
        )?;
        collect(
            "grant_idle",
            "SELECT id, host FROM site_grants WHERE revoked_at IS NULL
               AND coalesce(last_used_at, created_at) < ?1
             ORDER BY coalesce(last_used_at, created_at) LIMIT 20",
            Some(before.grant_idle),
        )?;
        collect(
            "watch_paused",
            "SELECT id, what FROM watches WHERE status = 'paused' AND updated_at < ?1
             ORDER BY updated_at LIMIT 20",
            Some(before.watch_paused),
        )?;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    fn at(s: &str) -> DateTime<Utc> {
        s.parse().unwrap()
    }

    #[test]
    fn a_night_is_dreamt_once_and_keeps_its_diary() {
        let store = Store::open_in_memory().unwrap();
        let now = at("2026-12-02T19:30:00Z");
        assert!(store.begin_dream("2026-12-03", now).unwrap());
        assert!(
            !store.begin_dream("2026-12-03", now).unwrap(),
            "하룻밤에 한 번"
        );
        let open = store.dream("2026-12-03").unwrap().unwrap();
        assert!(open.finished_at.is_none());
        let review = vec![ReviewItem {
            kind: "memory_unread".into(),
            id: "old-trip".into(),
            text: "지난 여행".into(),
        }];
        store
            .finish_dream(
                "2026-12-03",
                &serde_json::json!({"cleanup": {"ok": true, "text": "3줄 지움"}}),
                &serde_json::json!({"activity": 3}),
                &review,
                0.0,
                "",
                now + Duration::seconds(2),
            )
            .unwrap();
        assert!(
            store
                .begin_dream("2026-12-04", now + Duration::days(1))
                .unwrap()
        );
        let all = store.dreams(10).unwrap();
        assert_eq!(
            all.iter().map(|d| d.night.as_str()).collect::<Vec<_>>(),
            ["2026-12-04", "2026-12-03"]
        );
        assert_eq!(all[1].removed["activity"], 3);
        assert_eq!(all[1].review[0]["id"], "old-trip");
        assert_eq!(all[1].stages["cleanup"]["ok"], true);
        assert!(all[1].finished_at.is_some());
        assert!(store.dream("2026-01-01").unwrap().is_none());
    }

    /// 결정 0079 B2: 미룸·실행 목록·걸린 시간·기준점이 일기에 남고, 직접 다시 꾸면 일기는 비우되 실행 목록과 기준점은
    /// 지킨다(B2-나: 밤 통째 되돌리기는 그 밤의 처음 기준점으로, 밤 예산은 그 밤 전체로).
    #[test]
    fn the_diary_keeps_runs_pending_duration_and_checkpoint() {
        let store = Store::open_in_memory().unwrap();
        let now = at("2026-12-02T19:30:00Z");
        assert!(store.begin_dream("2026-12-03", now).unwrap());
        let fresh = store.dream("2026-12-03").unwrap().unwrap();
        assert!(fresh.runs.is_empty() && !fresh.pending && fresh.duration_ms == 0);
        assert!(fresh.checkpoint.is_none());
        store
            .set_dream_checkpoint(
                "2026-12-03",
                &serde_json::json!({"trip": {"rev": 3, "archived": false}}),
            )
            .unwrap();
        store.add_dream_run("2026-12-03", "wrapup-a").unwrap();
        store.add_dream_run("2026-12-03", "wrapup-a").unwrap();
        store.add_dream_run("2026-12-03", "consolidate-b").unwrap();
        store.add_dream_run("없는밤", "wrapup-c").unwrap();
        let stages =
            serde_json::json!({"reflect": {"ok": true, "state": "deferred", "text": "미룸"}});
        store
            .save_dream(
                "2026-12-03",
                &DreamSave {
                    stages: &stages,
                    removed: &serde_json::json!({}),
                    review: &[],
                    cost_usd: 0.25,
                    note: "",
                    duration_ms: 1500,
                    pending: true,
                    finished_at: Some(now),
                },
            )
            .unwrap();
        let d = store.dream("2026-12-03").unwrap().unwrap();
        assert_eq!(d.runs, ["wrapup-a", "consolidate-b"], "같은 실행은 한 번");
        assert!(d.pending);
        assert_eq!(d.duration_ms, 1500);
        assert_eq!(d.cost_usd, 0.25);
        assert_eq!(d.checkpoint.unwrap()["trip"]["rev"], 3);
        assert_eq!(d.stages["reflect"]["state"], "deferred");
        assert_eq!(
            store
                .pending_dreams()
                .unwrap()
                .iter()
                .map(|d| d.night.as_str())
                .collect::<Vec<_>>(),
            ["2026-12-03"]
        );
        // 직접 다시 꾸면 그 밤의 일기를 비우고 시작한 때를 지금으로. 실행 목록과 기준점은 그대로.
        let later = now + Duration::hours(1);
        store.restart_dream("2026-12-03", later).unwrap();
        let again = store.dream("2026-12-03").unwrap().unwrap();
        assert_eq!(again.started_at, later);
        assert!(again.finished_at.is_none() && !again.pending && again.duration_ms == 0);
        assert_eq!(
            again.runs,
            ["wrapup-a", "consolidate-b"],
            "실행 목록은 지킨다"
        );
        assert_eq!(
            again.checkpoint.unwrap()["trip"]["rev"],
            3,
            "기준점은 그 밤의 처음 것"
        );
        assert!(again.stages == serde_json::json!({}));
        assert!(store.pending_dreams().unwrap().is_empty());
        // 없는 밤이면 만든다.
        store.restart_dream("2026-12-04", later).unwrap();
        assert!(store.dream("2026-12-04").unwrap().is_some());
    }

    /// 결정 0079 B2: 기준점은 보관함까지 모든 항목이고, 꺼내 쓴 것은 읽은 것과 따로 센다.
    #[test]
    fn checkpoint_covers_the_archive_and_recall_is_counted_apart_from_reads() {
        let store = Store::open_in_memory().unwrap();
        let now = at("2026-12-02T00:00:00Z");
        for slug in ["trip", "old"] {
            store
                .write_memory(
                    &crate::MemoryWrite {
                        slug,
                        section: crate::MemorySection::Topic,
                        title: slug,
                        summary: "요약",
                        body: "- 내용",
                    },
                    None,
                    crate::MemoryAuthor::Agent,
                    None,
                    "만듦",
                    now,
                )
                .unwrap();
        }
        store
            .set_memory_archived("old", true, crate::MemoryAuthor::Agent, None, "보관", now)
            .unwrap();
        let cp = store.memory_checkpoint().unwrap();
        let rev = |slug: &str| store.memory(slug).unwrap().unwrap().revision;
        assert_eq!(
            cp,
            [
                ("old".to_owned(), rev("old"), true),
                ("trip".to_owned(), rev("trip"), false)
            ]
        );
        store.touch_memory_recall("trip", now).unwrap();
        store
            .touch_memory_recall("trip", now + Duration::hours(1))
            .unwrap();
        store.touch_memory_recall("없는것", now).unwrap();
        let usage = store.memory_usages().unwrap();
        assert_eq!(
            usage["trip"],
            MemoryUsage {
                last_read_at: None,
                read_count: 0,
                last_recalled_at: Some(now + Duration::hours(1)),
                recall_count: 2,
            }
        );
        assert_eq!(usage["old"], MemoryUsage::default());
        assert_eq!(
            store.memory_usage("trip").unwrap(),
            Some((None, 0)),
            "읽기 기록은 그대로"
        );
    }

    /// 결정 0079 B2: 통합의 연산은 닫힌 기록의 기한으로 지우되, 사람을 기다리는 것(보류·물어보기)은 남긴다.
    #[test]
    fn old_dream_ops_are_pruned_except_those_waiting_for_a_person() {
        let store = Store::open_in_memory().unwrap();
        let now = at("2026-12-02T00:00:00Z");
        let old = ts(now - Duration::days(200));
        for status in ["applied", "held", "ask", "discarded", "undone", "dismissed"] {
            store
                .conn
                .execute(
                    "INSERT INTO dream_ops (night, at, kind, status) VALUES ('2026-05-01', ?1, 'merge', ?2)",
                    params![old, status],
                )
                .unwrap();
        }
        store
            .conn
            .execute(
                "INSERT INTO dream_ops (night, at, kind, status) VALUES ('2026-12-01', ?1, 'merge', 'applied')",
                params![ts(now)],
            )
            .unwrap();
        let removed = store
            .prune_old_records(&PruneBefore {
                old_closed: Some(now - Duration::days(180)),
                ..PruneBefore::default()
            })
            .unwrap();
        assert_eq!(
            removed.iter().find(|r| r.0 == "dream_ops").map(|r| r.1),
            Some(4)
        );
        let left: Vec<String> = {
            let mut stmt = store
                .conn
                .prepare("SELECT status FROM dream_ops ORDER BY status")
                .unwrap();
            stmt.query_map([], |r| r.get(0))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap()
        };
        assert_eq!(left, ["applied", "ask", "held"]);
    }

    #[test]
    fn pruning_removes_only_what_is_past_its_time() {
        let store = Store::open_in_memory().unwrap();
        let now = at("2026-12-02T00:00:00Z");
        let old = now - Duration::days(200);
        let recent = now - Duration::days(10);
        store.add_activity("x", "옛 활동", None, old).unwrap();
        store.add_activity("x", "새 활동", None, recent).unwrap();
        // 기억의 판: 한 항목을 25번 고친다(옛 것 22판, 새 것 3판).
        let mut revision = None;
        for i in 0..25 {
            let when = if i < 22 {
                old + Duration::minutes(i)
            } else {
                recent
            };
            let out = store
                .write_memory(
                    &crate::MemoryWrite {
                        slug: "trip",
                        section: crate::MemorySection::Topic,
                        title: "여행",
                        summary: "요약",
                        body: &format!("- 판 {i}"),
                    },
                    revision,
                    crate::MemoryAuthor::Agent,
                    None,
                    "고침",
                    when,
                )
                .unwrap();
            revision = Some(match out {
                crate::WriteOutcome::Created { revision }
                | crate::WriteOutcome::Updated { revision }
                | crate::WriteOutcome::Unchanged { revision } => revision,
            });
        }
        let before = PruneBefore {
            old_activity: Some(now - Duration::days(180)),
            old_revisions: Some(now - Duration::days(180)),
            keep_revisions: 20,
            ..PruneBefore::default()
        };
        let removed = store.prune_old_records(&before).unwrap();
        let of = |name: &str| removed.iter().find(|r| r.0 == name).map(|r| r.1);
        assert_eq!(of("activity"), Some(1));
        // 25판 가운데 최근 20판은 나이와 상관없이 남는다: 옛 것 22판 중 5판만 지운다.
        assert_eq!(of("memory_revisions"), Some(5));
        assert_eq!(of("skill_revisions"), Some(0));
        assert_eq!(of("signals"), None, "기한을 주지 않은 표는 건드리지 않는다");
        assert_eq!(store.recent_activity(10).unwrap().len(), 1);
        assert_eq!(store.memory_history("trip", 100).unwrap().len(), 20);
        assert!(
            store.memory("trip").unwrap().is_some(),
            "지금 항목은 그대로"
        );
        // 한 번 더 돌려도 더 지우지 않는다.
        let again = store.prune_old_records(&before).unwrap();
        assert!(again.iter().all(|r| r.1 == 0), "{again:?}");
    }

    #[test]
    fn reading_is_recorded_and_unread_entries_come_up_for_review() {
        let store = Store::open_in_memory().unwrap();
        let now = at("2026-12-02T00:00:00Z");
        let old = now - Duration::days(90);
        for (slug, when) in [("old-trip", old), ("old-read", old), ("fresh", now)] {
            store
                .write_memory(
                    &crate::MemoryWrite {
                        slug,
                        section: crate::MemorySection::Topic,
                        title: slug,
                        summary: "요약",
                        body: "- 내용",
                    },
                    None,
                    crate::MemoryAuthor::Agent,
                    None,
                    "만듦",
                    when,
                )
                .unwrap();
        }
        assert_eq!(store.memory_usage("old-read").unwrap(), Some((None, 0)));
        store
            .touch_memory_read("old-read", now - Duration::days(1))
            .unwrap();
        store.touch_memory_read("old-read", now).unwrap();
        store.touch_memory_read("없는것", now).unwrap();
        assert_eq!(
            store.memory_usage("old-read").unwrap(),
            Some((Some(now), 2))
        );
        assert_eq!(store.memory_usage("없는것").unwrap(), None);
        let cut = now - Duration::days(60);
        let review = store
            .review_candidates(&ReviewBefore {
                memory_unread: Some(cut),
                routine_paused: cut,
                goal_idle: cut,
                grant_idle: cut,
                watch_paused: cut,
            })
            .unwrap();
        // 오래됐고 읽은 적 없는 것만: 최근에 읽은 것과 새 항목은 빠진다.
        assert_eq!(
            review
                .iter()
                .map(|r| (r.kind.as_str(), r.id.as_str()))
                .collect::<Vec<_>>(),
            [("memory_unread", "old-trip")]
        );
    }

    /// 결정 0079 B2-나: 통합의 연산을 적고, 상태를 바꾸고, 밤별·상태별로 읽고, 하룻밤 상한·7일 규칙·자동 끄기가 센다.
    #[test]
    fn dream_ops_are_recorded_counted_and_listed() {
        let store = Store::open_in_memory().unwrap();
        let now = at("2026-12-02T19:40:00Z");
        let slugs = |s: &[&str]| s.iter().map(|x| (*x).to_owned()).collect::<Vec<_>>();
        let add = |night: &str, kind: &str, s: &[&str], status: &str, when: DateTime<Utc>| {
            store
                .add_dream_op(
                    &NewDreamOp {
                        night,
                        run_id: Some("consolidate-1"),
                        kind,
                        slugs: &slugs(s),
                        summary: "한 줄",
                        payload: &serde_json::json!({"kind": kind}),
                        status,
                        reason: if status == "discarded" { "꼴" } else { "" },
                        undo: (status == "applied").then_some(&serde_json::json!({"steps": []})),
                    },
                    when,
                )
                .unwrap()
        };
        let merged = add("2026-12-03", "merge", &["a", "b"], "applied", now);
        let archived = add("2026-12-03", "archive", &["c"], "applied", now);
        let held = add("2026-12-03", "rewrite", &["d"], "held", now);
        let asked = add("2026-12-03", "ask", &["e"], "ask", now);
        add("2026-12-03", "rewrite", &["f"], "discarded", now);
        let old = add(
            "2026-11-20",
            "retitle",
            &["g"],
            "applied",
            now - Duration::days(13),
        );
        assert_eq!(
            store.dream_ops_taken("2026-12-03").unwrap(),
            4,
            "버린 것은 세지 않는다"
        );
        let night = store.dream_ops_of_night("2026-12-03").unwrap();
        assert_eq!(night.len(), 5);
        assert_eq!(night[0].slugs, ["a", "b"]);
        assert_eq!(night[0].payload["kind"], "merge");
        assert!(night[0].undo.is_some() && night[2].undo.is_none());
        assert_eq!(night[4].reason, "꼴");
        let waiting: Vec<i64> = store
            .dream_ops_with_status(&["held", "ask"])
            .unwrap()
            .iter()
            .map(|o| o.id)
            .collect();
        assert_eq!(waiting, [held, asked]);
        // 7일 규칙: 고친 연산(보관만 한 것은 아니다)의 항목만, 기간 안의 것만.
        let fixed = store
            .dream_fixed_slugs_since(now - Duration::days(7))
            .unwrap();
        assert_eq!(fixed.into_iter().collect::<Vec<_>>(), ["a", "b"]);
        // 상태 바꾸기: 되돌림도 7일 규칙에 남고, 자동 끄기의 되돌린 수가 된다.
        store.set_dream_op_action(merged, 42).unwrap();
        assert!(
            store
                .set_dream_op_status(merged, "undone", None, Some(now))
                .unwrap()
        );
        let m = store.dream_op(merged).unwrap().unwrap();
        assert_eq!((m.status.as_str(), m.action), ("undone", Some(42)));
        assert_eq!(m.decided_at, Some(now));
        assert!(m.undo.is_some(), "되돌릴 자료는 그대로");
        assert!(
            store
                .dream_fixed_slugs_since(now - Duration::days(7))
                .unwrap()
                .contains("a")
        );
        assert_eq!(
            store.dream_op_counts("2026-11-26", None).unwrap(),
            (2, 1),
            "적용 2(되돌린 것 포함), 되돌림 1"
        );
        assert_eq!(store.dream_op_counts("2026-11-01", None).unwrap(), (3, 1));
        assert_eq!(
            store.dream_op_counts("2026-11-26", Some(now)).unwrap(),
            (0, 0),
            "그 뒤에 적은 것만"
        );
        // 보류한 것을 사람이 적용하면 되돌릴 자료가 생긴다.
        let undo = serde_json::json!({"steps": [{"slug": "d"}]});
        store
            .set_dream_op_status(held, "applied", Some(&undo), Some(now))
            .unwrap();
        assert_eq!(store.dream_op(held).unwrap().unwrap().undo, Some(undo));
        assert!(
            !store
                .set_dream_op_status(9999, "dismissed", None, None)
                .unwrap()
        );
        assert!(store.dream_op(9999).unwrap().is_none());
        let _ = (archived, old);
    }
}
