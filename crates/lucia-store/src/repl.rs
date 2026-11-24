//! Code mode 프로그램 기록(결정 0070).

use chrono::{DateTime, Duration, Utc};
use rusqlite::{OptionalExtension as _, params};

use crate::{Result, Store, parse_ts, ts};

/// 남겨 두는 날 수.
const KEEP_DAYS: i64 = 30;

/// 끝난 프로그램의 기록.
#[derive(Debug, Clone)]
pub struct ReplFinish<'a> {
    pub status: &'a str,
    pub calls: &'a str,
    pub value: Option<&'a str>,
    pub value_chars: Option<i64>,
    pub error: Option<&'a str>,
    pub duration_ms: i64,
}

/// 프로그램 하나(관리 화면).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ReplProgram {
    pub id: String,
    pub run_id: String,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
    pub status: String,
    pub background: bool,
    pub code: String,
    /// JSON 배열 글. 관리 화면은 데몬이 풀어 준 목록을 쓰므로 응답에 싣지 않는다(크다).
    #[serde(skip_serializing)]
    pub calls: String,
    pub value: Option<String>,
    pub value_chars: Option<i64>,
    pub error: Option<String>,
    pub duration_ms: Option<i64>,
    pub hardening: Option<String>,
}

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<ReplProgram> {
    let started: String = r.get(2)?;
    let finished: Option<String> = r.get(3)?;
    Ok(ReplProgram {
        id: r.get(0)?,
        run_id: r.get(1)?,
        started_at: parse_ts(&started).unwrap_or_default(),
        finished_at: finished.and_then(|f| parse_ts(&f).ok()),
        status: r.get(4)?,
        background: r.get::<_, i64>(5)? != 0,
        code: r.get(6)?,
        calls: r.get(7)?,
        value: r.get(8)?,
        value_chars: r.get(9)?,
        error: r.get(10)?,
        duration_ms: r.get(11)?,
        hardening: r.get(12)?,
    })
}

const COLUMNS: &str = "id, run_id, started_at, finished_at, status, background, code, calls, value, value_chars, error, duration_ms, hardening";

impl Store {
    /// 프로그램을 시작했다. 오래된 기록은 이때 지운다.
    pub fn start_repl_program(
        &self,
        id: &str,
        run_id: &str,
        code: &str,
        now: DateTime<Utc>,
    ) -> Result<()> {
        self.conn.execute(
            "DELETE FROM repl_programs WHERE started_at < ?1",
            [ts(now - Duration::days(KEEP_DAYS))],
        )?;
        self.conn.execute(
            "INSERT INTO repl_programs (id, run_id, started_at, status, code) VALUES (?1, ?2, ?3, 'running', ?4)",
            params![id, run_id, ts(now), code],
        )?;
        Ok(())
    }

    pub fn set_repl_hardening(&self, id: &str, hardening: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE repl_programs SET hardening = ?2 WHERE id = ?1",
            params![id, hardening],
        )?;
        Ok(())
    }

    pub fn set_repl_background(&self, id: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE repl_programs SET background = 1 WHERE id = ?1",
            [id],
        )?;
        Ok(())
    }

    pub fn finish_repl_program(
        &self,
        id: &str,
        f: &ReplFinish<'_>,
        now: DateTime<Utc>,
    ) -> Result<()> {
        self.conn.execute(
            "UPDATE repl_programs SET finished_at = ?2, status = ?3, calls = ?4, value = ?5, value_chars = ?6,
             error = ?7, duration_ms = ?8 WHERE id = ?1",
            params![id, ts(now), f.status, f.calls, f.value, f.value_chars, f.error, f.duration_ms],
        )?;
        Ok(())
    }

    /// 데몬이 다시 뜰 때: 돌던 채로 남은 기록을 멈춤으로 닫는다(실행기는 데몬과 함께 끝났다).
    pub fn close_running_repl_programs(&self, now: DateTime<Utc>) -> Result<usize> {
        Ok(self.conn.execute(
            "UPDATE repl_programs SET status = 'aborted', finished_at = ?1, error = '데몬이 다시 떠 멈췄다'
             WHERE status = 'running'",
            [ts(now)],
        )?)
    }

    pub fn repl_program(&self, id: &str) -> Result<Option<ReplProgram>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {COLUMNS} FROM repl_programs WHERE id = ?1"),
                [id],
                row,
            )
            .optional()?)
    }

    /// 최근 프로그램(새것부터).
    pub fn recent_repl_programs(&self, limit: usize) -> Result<Vec<ReplProgram>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM repl_programs ORDER BY started_at DESC, id LIMIT ?1"
        ))?;
        let rows = stmt.query_map([limit as i64], row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// 실행 하나(와 그 꼬리 실행)의 프로그램(오래된 것부터).
    pub fn repl_programs_of_run(&self, run_id: &str) -> Result<Vec<ReplProgram>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM repl_programs WHERE run_id = ?1 ORDER BY started_at, id"
        ))?;
        let rows = stmt.query_map([run_id], row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}
