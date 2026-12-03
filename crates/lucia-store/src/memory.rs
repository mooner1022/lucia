//! 기억 항목(결정 0007): 나·주제·영역으로 나눈 항목. 평소 맥락에는 색인(이름·제목·요약)만 붙고,
//! 세부 내용은 MCP 도구로 그때그때 읽는다(Claude 서비스의 메모리와 같은 방식).
//!
//! - 모든 변경(쓰기·지우기)을 개정으로 남긴다. 지우기는 지우기 전 내용을 남긴다.
//! - 이미 있는 항목을 고칠 때는 읽은 개정 번호를 함께 받는다. 본문이 맥락에 없으므로, 읽지 않은 내용을
//!   통째로 덮어쓰지 못하게 한다.
//! - 데몬이 형식과 크기를 강제한다. 제목과 요약은 매 실행 맥락(색인)에 들어가므로 짧은 한 줄이다.
//! - 예전 한 덩어리 핵심 기억(`core_memory_revisions`)은 기록으로만 남긴다(마이그레이션 0006이 항목 하나로 옮김).

use chrono::{DateTime, Utc};
use rusqlite::{OptionalExtension, params};

use crate::{Result, Store, StoreError, parse_ts, ts};

/// 이름(slug) 최대 길이(문자).
pub const SLUG_MAX: usize = 40;
/// 제목 최대 길이(문자).
pub const TITLE_MAX: usize = 40;
/// 요약 최대 길이(문자). 색인에 그대로 들어간다.
pub const SUMMARY_MAX: usize = 120;
/// 세부 정보 최대 크기(바이트).
pub const BODY_MAX_BYTES: usize = 8 * 1024;
/// 항목 수 상한.
pub const MAX_ENTRIES: usize = 200;
/// 변경 이유 최대 길이(문자).
pub const REASON_MAX: usize = 300;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum MemoryAuthor {
    Agent,
    User,
    Daemon,
}

impl MemoryAuthor {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Agent => "agent",
            Self::User => "user",
            Self::Daemon => "daemon",
        }
    }

    fn parse(s: &str) -> Result<Self> {
        Ok(match s {
            "agent" => Self::Agent,
            "user" => Self::User,
            "daemon" => Self::Daemon,
            other => return Err(StoreError::Corrupt(format!("memory author {other:?}"))),
        })
    }
}

/// 기억의 큰 갈래.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
pub enum MemorySection {
    /// 나: 사용자가 누구인지와 Lucia에게 바라는 방식(프로필, 선호, 규칙).
    Me,
    /// 주제: 생활의 주제별 사실(기기, 건강, 취미, 장소, 사람 등).
    Topic,
    /// 영역: 진행 중인 일·프로젝트·활동 영역.
    Area,
}

impl MemorySection {
    pub const ALL: [MemorySection; 3] = [Self::Me, Self::Topic, Self::Area];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Me => "me",
            Self::Topic => "topic",
            Self::Area => "area",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Me => "나",
            Self::Topic => "주제",
            Self::Area => "영역",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|x| x.as_str() == s)
    }

    /// 모델이 낸 값: 영문 값(me·topic·area)이나 한국어 이름(나·주제·영역).
    pub fn parse_loose(s: &str) -> Option<Self> {
        let s = s.trim();
        Self::ALL
            .into_iter()
            .find(|x| x.as_str().eq_ignore_ascii_case(s) || x.label() == s)
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct MemoryEntry {
    pub slug: String,
    pub section: MemorySection,
    pub title: String,
    pub summary: String,
    pub body: String,
    /// 마지막 개정 ID. 고칠 때 이 값을 함께 낸다.
    pub revision: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// 보관함으로 옮긴 때(결정 0079). 보관한 항목은 색인에 싣지 않는다.
    pub archived_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum MemoryAction {
    Write,
    Delete,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct MemoryRevision {
    pub id: i64,
    pub slug: String,
    pub at: DateTime<Utc>,
    pub author: MemoryAuthor,
    pub run_id: Option<String>,
    pub reason: String,
    pub action: MemoryAction,
    pub section: MemorySection,
    pub title: String,
    pub summary: String,
    pub body: String,
}

/// 한 트랜잭션으로 하는 기억 변경의 한 단계(꿈의 통합 연산과 그 되돌리기, 결정 0079 B2). 여러 단계 가운데 하나라도
/// 실패하면 아무것도 바뀌지 않는다(합치기의 쓰기만 남고 보관이 빠지는 일이 없게).
#[derive(Debug, Clone, Copy)]
pub enum MemoryStep<'a> {
    /// 만들거나 고친다. `expected`는 [`Store::write_memory`]와 같다.
    Write {
        w: MemoryWrite<'a>,
        expected: Option<i64>,
    },
    /// 보관하거나(`archive`) 되살린다. 이미 그 상태면 아무것도 하지 않는다(`Unchanged`).
    Archive { slug: &'a str, archive: bool },
}

/// 항목의 지금 판을 누가 썼나(꿈의 밤 통째 되돌리기와 통합의 "사용자가 쓴 항목" 검사가 읽는다).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryWriter {
    pub slug: String,
    pub revision: i64,
    pub archived: bool,
    pub author: MemoryAuthor,
    pub run_id: Option<String>,
}

/// 쓸 항목(만들기 또는 고치기).
#[derive(Debug, Clone, Copy)]
pub struct MemoryWrite<'a> {
    pub slug: &'a str,
    pub section: MemorySection,
    pub title: &'a str,
    pub summary: &'a str,
    pub body: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteOutcome {
    Created {
        revision: i64,
    },
    Updated {
        revision: i64,
    },
    /// 내용이 같아 개정을 만들지 않았다.
    Unchanged {
        revision: i64,
    },
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum MemoryError {
    #[error(
        "이름이 잘못됐다: {0:?}(영문 소문자·숫자·하이픈, 첫 글자는 영문 소문자나 숫자, {SLUG_MAX}자까지)"
    )]
    InvalidSlug(String),
    #[error("{field}: {why}")]
    InvalidField { field: &'static str, why: String },
    #[error("세부 정보가 상한을 넘는다: {size}바이트 > {max}바이트(항목을 나눈다)")]
    TooLarge { size: usize, max: usize },
    #[error("변경 이유가 비어 있다")]
    EmptyReason,
    #[error("기억 항목이 {max}개를 넘는다(비슷한 항목을 합치거나 낡은 것을 지운다)")]
    TooMany { max: usize },
    #[error(
        "이미 있는 항목이다(지금 개정 {current}). memory_read로 지금 내용을 읽고, 고친 완성본을 그 개정 번호와 함께 쓴다"
    )]
    Stale { current: i64 },
    #[error("없는 항목이다: {0}(지워졌을 수 있다. 새로 만들려면 개정 번호 없이 쓴다)")]
    NotFound(String),
}

pub(crate) fn valid_slug(slug: &str) -> bool {
    let mut chars = slug.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_lowercase() || c.is_ascii_digit())
        && slug.chars().count() <= SLUG_MAX
        && slug
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// 한 줄짜리 짧은 글(제목, 요약).
fn line(field: &'static str, text: &str, max: usize) -> std::result::Result<(), MemoryError> {
    let why = |w: &str| MemoryError::InvalidField {
        field,
        why: w.to_owned(),
    };
    if text.trim().is_empty() {
        return Err(why("비어 있다"));
    }
    if text.chars().any(char::is_control) {
        return Err(why("줄바꿈이나 제어 문자를 넣을 수 없다(한 줄)"));
    }
    if text.chars().count() > max {
        return Err(why(&format!("{max}자까지")));
    }
    Ok(())
}

fn validate(w: &MemoryWrite<'_>) -> std::result::Result<(), MemoryError> {
    if !valid_slug(w.slug) {
        return Err(MemoryError::InvalidSlug(w.slug.to_owned()));
    }
    line("제목", w.title, TITLE_MAX)?;
    line("요약", w.summary, SUMMARY_MAX)?;
    if w.body.len() > BODY_MAX_BYTES {
        return Err(MemoryError::TooLarge {
            size: w.body.len(),
            max: BODY_MAX_BYTES,
        });
    }
    Ok(())
}

fn check_reason(reason: &str) -> std::result::Result<(), MemoryError> {
    if reason.trim().is_empty() {
        return Err(MemoryError::EmptyReason);
    }
    line("이유", reason, REASON_MAX)
}

const ENTRY_COLUMNS: &str =
    "slug, section, title, summary, body, revision, created_at, updated_at, archived_at";
const SECTION_ORDER: &str = "CASE section WHEN 'me' THEN 0 WHEN 'topic' THEN 1 ELSE 2 END";

type EntryRow = (
    String,
    String,
    String,
    String,
    String,
    i64,
    String,
    String,
    Option<String>,
);

fn entry_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<EntryRow> {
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
    ))
}

fn to_entry(row: EntryRow) -> Result<MemoryEntry> {
    let (slug, section, title, summary, body, revision, created_at, updated_at, archived_at) = row;
    Ok(MemoryEntry {
        section: MemorySection::parse(&section)
            .ok_or_else(|| StoreError::Corrupt(format!("memory section {section:?}")))?,
        slug,
        title,
        summary,
        body,
        revision,
        created_at: parse_ts(&created_at)?,
        updated_at: parse_ts(&updated_at)?,
        archived_at: crate::parse_opt_ts(archived_at)?,
    })
}

impl Store {
    /// 쓰는 항목 모두(보관한 것은 뺀다): 나 → 주제 → 영역, 그 안에서 제목 순. 색인에 싣는 목록이다.
    pub fn memories(&self) -> Result<Vec<MemoryEntry>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {ENTRY_COLUMNS} FROM memories WHERE archived_at IS NULL
             ORDER BY {SECTION_ORDER}, title, slug"
        ))?;
        let rows = stmt.query_map([], entry_row)?;
        rows.map(|r| to_entry(r?)).collect()
    }

    /// 보관함의 항목(최근에 보관한 것부터).
    pub fn archived_memories(&self) -> Result<Vec<MemoryEntry>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {ENTRY_COLUMNS} FROM memories WHERE archived_at IS NOT NULL
             ORDER BY archived_at DESC, slug"
        ))?;
        let rows = stmt.query_map([], entry_row)?;
        rows.map(|r| to_entry(r?)).collect()
    }

    /// 쓰는 항목의 수(보관한 것은 세지 않는다).
    fn live_memory_count(&self) -> Result<usize> {
        let n: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM memories WHERE archived_at IS NULL",
            [],
            |r| r.get(0),
        )?;
        Ok(n as usize)
    }

    /// 보관함으로 옮기거나(`archive`) 되살린다. 바뀌었으면 새 개정 번호, 없는 항목이거나 이미 그 상태면 `None`.
    /// 내용은 그대로 두고 변경 기록에 한 줄을 남긴다(판 번호가 바뀌어, 옛 판을 보고 쓰는 호출은 다시 읽게 된다).
    /// 되살릴 때 쓰는 항목이 한도에 닿았으면 실패한다.
    pub fn set_memory_archived(
        &self,
        slug: &str,
        archive: bool,
        author: MemoryAuthor,
        run_id: Option<&str>,
        reason: &str,
        at: DateTime<Utc>,
    ) -> Result<Option<i64>> {
        check_reason(reason)?;
        let tx = self.conn.unchecked_transaction()?;
        let out = self.set_memory_archived_in(slug, archive, author, run_id, reason, at)?;
        tx.commit()?;
        Ok(out)
    }

    /// [`Self::set_memory_archived`]의 몸통. 부르는 쪽이 트랜잭션을 쥐고 있다(여러 단계를 한 번에 하려고).
    fn set_memory_archived_in(
        &self,
        slug: &str,
        archive: bool,
        author: MemoryAuthor,
        run_id: Option<&str>,
        reason: &str,
        at: DateTime<Utc>,
    ) -> Result<Option<i64>> {
        let Some(e) = self.memory(slug)? else {
            return Ok(None);
        };
        if e.archived_at.is_some() == archive {
            return Ok(None);
        }
        if !archive && self.live_memory_count()? >= MAX_ENTRIES {
            return Err(MemoryError::TooMany { max: MAX_ENTRIES }.into());
        }
        self.conn.execute(
            "INSERT INTO memory_revisions (slug, at, author, run_id, reason, action, section, title, summary, body)
             VALUES (?1, ?2, ?3, ?4, ?5, 'write', ?6, ?7, ?8, ?9)",
            params![
                e.slug,
                ts(at),
                author.as_str(),
                run_id,
                reason.trim(),
                e.section.as_str(),
                e.title,
                e.summary,
                e.body
            ],
        )?;
        let revision = self.conn.last_insert_rowid();
        self.conn.execute(
            "UPDATE memories SET revision = ?2, archived_at = ?3 WHERE slug = ?1",
            params![slug, revision, archive.then(|| ts(at))],
        )?;
        Ok(Some(revision))
    }

    pub fn memory(&self, slug: &str) -> Result<Option<MemoryEntry>> {
        self.conn
            .query_row(
                &format!("SELECT {ENTRY_COLUMNS} FROM memories WHERE slug = ?1"),
                [slug],
                entry_row,
            )
            .optional()?
            .map(to_entry)
            .transpose()
    }

    /// 항목을 만들거나 고친다. 이미 있는 항목은 `expected`(읽은 개정 번호)가 지금 것과 같아야 한다.
    #[allow(clippy::too_many_arguments)]
    pub fn write_memory(
        &self,
        w: &MemoryWrite<'_>,
        expected: Option<i64>,
        author: MemoryAuthor,
        run_id: Option<&str>,
        reason: &str,
        at: DateTime<Utc>,
    ) -> Result<WriteOutcome> {
        validate(w)?;
        check_reason(reason)?;
        let tx = self.conn.unchecked_transaction()?;
        let out = self.write_memory_in(w, expected, author, run_id, reason, at)?;
        tx.commit()?;
        Ok(out)
    }

    /// [`Self::write_memory`]의 몸통(검사를 마친 뒤). 부르는 쪽이 트랜잭션을 쥐고 있다.
    fn write_memory_in(
        &self,
        w: &MemoryWrite<'_>,
        expected: Option<i64>,
        author: MemoryAuthor,
        run_id: Option<&str>,
        reason: &str,
        at: DateTime<Utc>,
    ) -> Result<WriteOutcome> {
        let title = w.title.trim();
        let summary = w.summary.trim();
        let body = w.body.trim_end();
        let existing = self.memory(w.slug)?;
        match (&existing, expected) {
            (Some(e), Some(rev)) if rev == e.revision => {}
            (Some(e), _) => {
                return Err(MemoryError::Stale {
                    current: e.revision,
                }
                .into());
            }
            (None, Some(_)) => return Err(MemoryError::NotFound(w.slug.to_owned()).into()),
            (None, None) => {
                if self.live_memory_count()? >= MAX_ENTRIES {
                    return Err(MemoryError::TooMany { max: MAX_ENTRIES }.into());
                }
            }
        }
        if let Some(e) = &existing
            && e.section == w.section
            && e.title == title
            && e.summary == summary
            && e.body == body
        {
            return Ok(WriteOutcome::Unchanged {
                revision: e.revision,
            });
        }
        // 보관한 항목을 고치면 다시 쓰는 항목이 된다(색인에 돌아온다). 한도는 새 항목과 같이 본다.
        if existing.as_ref().is_some_and(|e| e.archived_at.is_some())
            && self.live_memory_count()? >= MAX_ENTRIES
        {
            return Err(MemoryError::TooMany { max: MAX_ENTRIES }.into());
        }
        self.conn.execute(
            "INSERT INTO memory_revisions (slug, at, author, run_id, reason, action, section, title, summary, body)
             VALUES (?1, ?2, ?3, ?4, ?5, 'write', ?6, ?7, ?8, ?9)",
            params![
                w.slug,
                ts(at),
                author.as_str(),
                run_id,
                reason.trim(),
                w.section.as_str(),
                title,
                summary,
                body
            ],
        )?;
        let revision = self.conn.last_insert_rowid();
        if existing.is_some() {
            self.conn.execute(
                "UPDATE memories SET section = ?2, title = ?3, summary = ?4, body = ?5, revision = ?6, updated_at = ?7,
                    archived_at = NULL
                 WHERE slug = ?1",
                params![w.slug, w.section.as_str(), title, summary, body, revision, ts(at)],
            )?;
        } else {
            self.conn.execute(
                "INSERT INTO memories (slug, section, title, summary, body, revision, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
                params![w.slug, w.section.as_str(), title, summary, body, revision, ts(at)],
            )?;
        }
        Ok(if existing.is_some() {
            WriteOutcome::Updated { revision }
        } else {
            WriteOutcome::Created { revision }
        })
    }

    /// 항목을 지운다(지우기 전 내용을 개정으로 남긴다). 없으면 `false`.
    pub fn delete_memory(
        &self,
        slug: &str,
        author: MemoryAuthor,
        run_id: Option<&str>,
        reason: &str,
        at: DateTime<Utc>,
    ) -> Result<bool> {
        check_reason(reason)?;
        let tx = self.conn.unchecked_transaction()?;
        let Some(e) = self.memory(slug)? else {
            return Ok(false);
        };
        tx.execute(
            "INSERT INTO memory_revisions (slug, at, author, run_id, reason, action, section, title, summary, body)
             VALUES (?1, ?2, ?3, ?4, ?5, 'delete', ?6, ?7, ?8, ?9)",
            params![
                e.slug,
                ts(at),
                author.as_str(),
                run_id,
                reason.trim(),
                e.section.as_str(),
                e.title,
                e.summary,
                e.body
            ],
        )?;
        tx.execute("DELETE FROM memories WHERE slug = ?1", [slug])?;
        tx.commit()?;
        Ok(true)
    }

    /// 여러 단계를 한 트랜잭션으로 한다(결정 0079 B2). 단계마다의 결과(보관·되살리기는 바뀌었으면 `Updated`, 이미 그
    /// 상태면 `Unchanged`). 하나라도 실패하면 그 오류를 돌려주고 앞 단계도 남기지 않는다.
    pub fn memory_steps(
        &self,
        steps: &[MemoryStep<'_>],
        author: MemoryAuthor,
        run_id: Option<&str>,
        reason: &str,
        at: DateTime<Utc>,
    ) -> Result<Vec<WriteOutcome>> {
        check_reason(reason)?;
        for s in steps {
            if let MemoryStep::Write { w, .. } = s {
                validate(w)?;
            }
        }
        let tx = self.conn.unchecked_transaction()?;
        let mut out = Vec::with_capacity(steps.len());
        for s in steps {
            out.push(match s {
                MemoryStep::Write { w, expected } => {
                    self.write_memory_in(w, *expected, author, run_id, reason, at)?
                }
                MemoryStep::Archive { slug, archive } => {
                    match self.set_memory_archived_in(slug, *archive, author, run_id, reason, at)? {
                        Some(revision) => WriteOutcome::Updated { revision },
                        None => {
                            let e = self
                                .memory(slug)?
                                .ok_or_else(|| MemoryError::NotFound((*slug).to_owned()))?;
                            WriteOutcome::Unchanged {
                                revision: e.revision,
                            }
                        }
                    }
                }
            });
        }
        tx.commit()?;
        Ok(out)
    }

    /// 모든 항목(보관함 포함)의 지금 판과 그 판을 쓴 이(작성자, 실행 id).
    pub fn memory_writers(&self) -> Result<Vec<MemoryWriter>> {
        let mut stmt = self.conn.prepare(
            "SELECT m.slug, m.revision, m.archived_at IS NOT NULL, r.author, r.run_id
             FROM memories m LEFT JOIN memory_revisions r ON r.id = m.revision
             ORDER BY m.slug",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, bool>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, Option<String>>(4)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (slug, revision, archived, author, run_id) = row?;
            out.push(MemoryWriter {
                slug,
                revision,
                archived,
                // 개정 기록이 청소로 빠졌으면(지금 판은 남기므로 드물다) 데몬이 쓴 것으로 본다.
                author: author
                    .as_deref()
                    .map(MemoryAuthor::parse)
                    .transpose()?
                    .unwrap_or(MemoryAuthor::Daemon),
                run_id,
            });
        }
        Ok(out)
    }

    /// 이 실행들이 한 번이라도 고친 항목(지금 판을 쓴 이와 상관없이). 꿈의 밤 통째 되돌리기가 "건드리지 않은 것"을 센다.
    pub fn memory_slugs_written_by(&self, runs: &[String]) -> Result<Vec<String>> {
        if runs.is_empty() {
            return Ok(Vec::new());
        }
        let marks = vec!["?"; runs.len()].join(", ");
        let mut stmt = self.conn.prepare(&format!(
            "SELECT DISTINCT slug FROM memory_revisions WHERE run_id IN ({marks}) ORDER BY slug"
        ))?;
        let rows = stmt.query_map(rusqlite::params_from_iter(runs.iter()), |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// 한 항목의 변경 기록(최근 것부터).
    pub fn memory_history(&self, slug: &str, limit: usize) -> Result<Vec<MemoryRevision>> {
        self.revisions_where("slug = ?1", params![slug, limit as i64])
    }

    /// 개정 하나.
    pub fn memory_revision(&self, id: i64) -> Result<Option<MemoryRevision>> {
        Ok(self
            .revisions_where("id = ?1", params![id, 1i64])?
            .into_iter()
            .next())
    }

    fn revisions_where(
        &self,
        filter: &str,
        args: impl rusqlite::Params,
    ) -> Result<Vec<MemoryRevision>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT id, slug, at, author, run_id, reason, action, section, title, summary, body
             FROM memory_revisions WHERE {filter} ORDER BY id DESC LIMIT ?2"
        ))?;
        let rows = stmt.query_map(args, |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, String>(8)?,
                r.get::<_, String>(9)?,
                r.get::<_, String>(10)?,
            ))
        })?;
        rows.map(|row| {
            let (id, slug, at, author, run_id, reason, action, section, title, summary, body) =
                row?;
            Ok(MemoryRevision {
                id,
                slug,
                at: parse_ts(&at)?,
                author: MemoryAuthor::parse(&author)?,
                run_id,
                reason,
                action: match action.as_str() {
                    "write" => MemoryAction::Write,
                    "delete" => MemoryAction::Delete,
                    other => {
                        return Err(StoreError::Corrupt(format!("memory action {other:?}")));
                    }
                },
                section: MemorySection::parse(&section)
                    .ok_or_else(|| StoreError::Corrupt(format!("memory section {section:?}")))?,
                title,
                summary,
                body,
            })
        })
        .collect()
    }

    /// 이름·제목·요약·세부 정보에 낱말이 들어 있는 항목(최근에 고친 것부터). 보관한 항목도 나온다(`archived_at`).
    pub fn search_memories(&self, query: &str, limit: usize) -> Result<Vec<MemoryEntry>> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let escaped = query
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        let pattern = format!("%{escaped}%");
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {ENTRY_COLUMNS} FROM memories
             WHERE slug LIKE ?1 ESCAPE '\\' OR title LIKE ?1 ESCAPE '\\'
                OR summary LIKE ?1 ESCAPE '\\' OR body LIKE ?1 ESCAPE '\\'
             ORDER BY updated_at DESC LIMIT ?2"
        ))?;
        let rows = stmt.query_map(params![pattern, limit as i64], entry_row)?;
        rows.map(|r| to_entry(r?)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::at;

    #[test]
    fn archived_entries_leave_the_index_and_come_back_when_restored_or_rewritten() {
        let store = Store::open_in_memory().unwrap();
        let t = at(9, 0);
        let write = |slug: &'static str, body: &str, expected| {
            store.write_memory(
                &MemoryWrite {
                    slug,
                    section: MemorySection::Topic,
                    title: slug,
                    summary: "요약",
                    body,
                },
                expected,
                MemoryAuthor::Agent,
                None,
                "시험",
                t,
            )
        };
        let WriteOutcome::Created { revision: first } = write("trip", "- 끝난 여행", None).unwrap()
        else {
            panic!("새 항목")
        };
        write("desk", "- 책상", None).unwrap();
        let archive = |slug: &str, on: bool| {
            store.set_memory_archived(slug, on, MemoryAuthor::User, None, "끝난 일", t)
        };
        let archived = archive("trip", true).unwrap().expect("보관함으로");
        assert!(archived > first, "판 번호가 바뀐다");
        assert_eq!(archive("trip", true).unwrap(), None, "이미 보관한 항목");
        assert_eq!(archive("없는것", true).unwrap(), None);
        let live: Vec<String> = store
            .memories()
            .unwrap()
            .into_iter()
            .map(|e| e.slug)
            .collect();
        assert_eq!(live, ["desk"], "색인 목록에서 빠진다");
        assert_eq!(store.archived_memories().unwrap()[0].slug, "trip");
        // 읽기와 검색에는 그대로 나온다(보관 표시와 함께).
        assert!(store.memory("trip").unwrap().unwrap().archived_at.is_some());
        assert!(
            store.search_memories("여행", 5).unwrap()[0]
                .archived_at
                .is_some()
        );
        // 옛 판 번호로는 고칠 수 없다(보관으로 판이 바뀌었다).
        assert!(write("trip", "- 고침", Some(first)).is_err());
        // 되살리기.
        let restored = archive("trip", false).unwrap().expect("되살림");
        assert_eq!(store.memories().unwrap().len(), 2);
        assert!(store.memory("trip").unwrap().unwrap().archived_at.is_none());
        // 보관한 항목을 고치면 다시 쓰는 항목이 된다.
        archive("trip", true).unwrap().unwrap();
        let current = store.memory("trip").unwrap().unwrap().revision;
        assert!(current > restored);
        write("trip", "- 다시 가기로 했다", Some(current)).unwrap();
        let back = store.memory("trip").unwrap().unwrap();
        assert!(back.archived_at.is_none());
        assert_eq!(back.body, "- 다시 가기로 했다");
        // 변경 기록에 보관과 되살림이 남는다.
        let reasons: Vec<String> = store
            .memory_history("trip", 10)
            .unwrap()
            .into_iter()
            .map(|r| r.reason)
            .collect();
        assert_eq!(reasons.iter().filter(|r| *r == "끝난 일").count(), 3);
    }

    fn w<'a>(
        slug: &'a str,
        section: MemorySection,
        summary: &'a str,
        body: &'a str,
    ) -> MemoryWrite<'a> {
        MemoryWrite {
            slug,
            section,
            title: "기기",
            summary,
            body,
        }
    }

    #[test]
    fn create_read_update_needs_the_current_revision() {
        let store = Store::open_in_memory().unwrap();
        assert!(store.memories().unwrap().is_empty());
        let created = store
            .write_memory(
                &w(
                    "devices",
                    MemorySection::Topic,
                    "태블릿과 휴대폰",
                    "- 서피스 프로 8",
                ),
                None,
                MemoryAuthor::Agent,
                Some("run-1"),
                "대화에서 알게 됨",
                at(9, 0),
            )
            .unwrap();
        let WriteOutcome::Created { revision: r1 } = created else {
            panic!("{created:?}")
        };
        let e = store.memory("devices").unwrap().unwrap();
        assert_eq!(
            (e.revision, e.section, e.title.as_str()),
            (r1, MemorySection::Topic, "기기")
        );

        // 읽은 개정 없이, 또는 낡은 개정으로는 덮어쓰지 못한다.
        let body = "- 서피스 프로 8\n- 갤럭시 Z 폴드 7";
        let new = w("devices", MemorySection::Topic, "태블릿과 휴대폰", body);
        for expected in [None, Some(r1 + 100)] {
            let err = store
                .write_memory(&new, expected, MemoryAuthor::Agent, None, "추가", at(9, 5))
                .unwrap_err();
            assert!(
                matches!(err, StoreError::Memory(MemoryError::Stale { current }) if current == r1),
                "{err}"
            );
        }
        let updated = store
            .write_memory(
                &new,
                Some(r1),
                MemoryAuthor::Agent,
                None,
                "휴대폰 추가",
                at(10, 0),
            )
            .unwrap();
        let WriteOutcome::Updated { revision: r2 } = updated else {
            panic!("{updated:?}")
        };
        let e = store.memory("devices").unwrap().unwrap();
        assert_eq!((e.revision, e.body.as_str()), (r2, body));
        assert_eq!(e.created_at, at(9, 0));
        assert_eq!(e.updated_at, at(10, 0));

        // 같은 내용이면 개정을 만들지 않는다.
        assert_eq!(
            store
                .write_memory(
                    &new,
                    Some(r2),
                    MemoryAuthor::Agent,
                    None,
                    "그대로",
                    at(11, 0)
                )
                .unwrap(),
            WriteOutcome::Unchanged { revision: r2 }
        );
        assert_eq!(store.memory_history("devices", 10).unwrap().len(), 2);

        // 없는 항목을 개정 번호와 함께 쓰면(지워졌을 수 있다) 거부.
        let err = store
            .write_memory(
                &w("gone", MemorySection::Topic, "요약", ""),
                Some(1),
                MemoryAuthor::Agent,
                None,
                "x",
                at(11, 0),
            )
            .unwrap_err();
        assert!(matches!(err, StoreError::Memory(MemoryError::NotFound(_))));
    }

    #[test]
    fn delete_keeps_the_last_content_in_history() {
        let store = Store::open_in_memory().unwrap();
        store
            .write_memory(
                &w("health", MemorySection::Topic, "건강 메모", "- 비타민 D"),
                None,
                MemoryAuthor::User,
                None,
                "처음",
                at(9, 0),
            )
            .unwrap();
        assert!(
            store
                .delete_memory(
                    "health",
                    MemoryAuthor::Agent,
                    Some("run-9"),
                    "사용자가 지워 달라고 함",
                    at(9, 30)
                )
                .unwrap()
        );
        assert!(store.memory("health").unwrap().is_none());
        assert!(
            !store
                .delete_memory("health", MemoryAuthor::Agent, None, "다시", at(9, 31))
                .unwrap()
        );
        let history = store.memory_history("health", 10).unwrap();
        assert_eq!(history[0].action, MemoryAction::Delete);
        assert_eq!(history[0].body, "- 비타민 D", "지우기 전 내용을 남긴다");
        assert_eq!(history[0].run_id.as_deref(), Some("run-9"));
        assert_eq!(history[1].action, MemoryAction::Write);
    }

    #[test]
    fn steps_are_one_transaction_and_writers_are_read() {
        let store = Store::open_in_memory().unwrap();
        let t = at(9, 0);
        let w = |slug: &'static str, body: &'static str| MemoryWrite {
            slug,
            section: MemorySection::Topic,
            title: slug,
            summary: "요약",
            body,
        };
        let a = match store
            .write_memory(&w("a", "- 하나"), None, MemoryAuthor::User, None, "만듦", t)
            .unwrap()
        {
            WriteOutcome::Created { revision } => revision,
            other => panic!("{other:?}"),
        };
        store
            .write_memory(
                &w("b", "- 둘"),
                None,
                MemoryAuthor::Agent,
                Some("wrapup-1"),
                "만듦",
                t,
            )
            .unwrap();
        // 둘째 단계가 실패하면(판이 다르다) 첫 단계도 남지 않는다.
        let err = store
            .memory_steps(
                &[
                    MemoryStep::Write {
                        w: w("a", "- 고침"),
                        expected: Some(a),
                    },
                    MemoryStep::Write {
                        w: w("b", "- 고침"),
                        expected: Some(1),
                    },
                ],
                MemoryAuthor::Agent,
                Some("consolidate-1"),
                "꿈 통합(합치기): 시험",
                t,
            )
            .unwrap_err();
        assert!(
            matches!(err, StoreError::Memory(MemoryError::Stale { .. })),
            "{err:?}"
        );
        assert_eq!(store.memory("a").unwrap().unwrap().body, "- 하나");
        assert_eq!(store.memory_history("a", 10).unwrap().len(), 1);
        // 성공하면 모두 한 번에. 보관은 `Updated`, 이미 그 상태면 `Unchanged`.
        let out = store
            .memory_steps(
                &[
                    MemoryStep::Write {
                        w: w("a", "- 고침"),
                        expected: Some(a),
                    },
                    MemoryStep::Archive {
                        slug: "b",
                        archive: true,
                    },
                    MemoryStep::Archive {
                        slug: "b",
                        archive: true,
                    },
                    MemoryStep::Write {
                        w: w("c", "- 셋"),
                        expected: None,
                    },
                ],
                MemoryAuthor::Agent,
                Some("consolidate-1"),
                "꿈 통합(합치기): 시험",
                t,
            )
            .unwrap();
        assert!(matches!(out[0], WriteOutcome::Updated { .. }));
        assert!(matches!(out[1], WriteOutcome::Updated { .. }));
        assert!(matches!(out[2], WriteOutcome::Unchanged { .. }));
        assert!(matches!(out[3], WriteOutcome::Created { .. }));
        assert!(store.memory("b").unwrap().unwrap().archived_at.is_some());
        let writers = store.memory_writers().unwrap();
        let of = |slug: &str| writers.iter().find(|x| x.slug == slug).unwrap().clone();
        assert_eq!(of("a").run_id.as_deref(), Some("consolidate-1"));
        assert_eq!(of("a").author, MemoryAuthor::Agent);
        assert!(of("b").archived);
        assert_eq!(
            store
                .memory_slugs_written_by(&["wrapup-1".to_owned()])
                .unwrap(),
            ["b"]
        );
        assert!(store.memory_slugs_written_by(&[]).unwrap().is_empty());
        // 없는 항목의 보관은 실패한다.
        assert!(
            store
                .memory_steps(
                    &[MemoryStep::Archive {
                        slug: "없음",
                        archive: true,
                    }],
                    MemoryAuthor::Agent,
                    None,
                    "시험",
                    t,
                )
                .is_err()
        );
    }

    #[test]
    fn fields_are_validated() {
        let store = Store::open_in_memory().unwrap();
        let attempt = |slug: &str, title: &str, summary: &str, body: &str, reason: &str| {
            store.write_memory(
                &MemoryWrite {
                    slug,
                    section: MemorySection::Me,
                    title,
                    summary,
                    body,
                },
                None,
                MemoryAuthor::Agent,
                None,
                reason,
                at(9, 0),
            )
        };
        for slug in [
            "",
            "Profile",
            "-x",
            "pc build",
            "pc_build",
            "프로필",
            &"a".repeat(41),
        ] {
            assert!(
                matches!(
                    attempt(slug, "제목", "요약", "", "이유"),
                    Err(StoreError::Memory(MemoryError::InvalidSlug(_)))
                ),
                "{slug:?}"
            );
        }
        assert!(attempt("ok", "", "요약", "", "이유").is_err(), "빈 제목");
        assert!(
            attempt("ok", "제목\n둘째 줄", "요약", "", "이유").is_err(),
            "제목은 한 줄"
        );
        assert!(
            attempt("ok", "제목", &"가".repeat(121), "", "이유").is_err(),
            "요약 길이"
        );
        assert!(
            attempt("ok", "제목", "요약", &"가".repeat(3000), "이유").is_err(),
            "본문 크기"
        );
        assert!(matches!(
            attempt("ok", "제목", "요약", "", " "),
            Err(StoreError::Memory(MemoryError::EmptyReason))
        ));
        assert!(attempt("pc-build-2", "제목", "요약", "", "이유").is_ok());
        assert_eq!(store.memories().unwrap().len(), 1);
    }

    #[test]
    fn count_is_capped_and_order_is_by_section() {
        let store = Store::open_in_memory().unwrap();
        for i in 0..MAX_ENTRIES {
            let section = MemorySection::ALL[i % 3];
            store
                .write_memory(
                    &MemoryWrite {
                        slug: &format!("e{i}"),
                        section,
                        title: &format!("항목 {i:03}"),
                        summary: "요약",
                        body: "",
                    },
                    None,
                    MemoryAuthor::Agent,
                    None,
                    "채우기",
                    at(9, 0),
                )
                .unwrap();
        }
        let err = store
            .write_memory(
                &w("one-more", MemorySection::Area, "요약", ""),
                None,
                MemoryAuthor::Agent,
                None,
                "하나 더",
                at(9, 1),
            )
            .unwrap_err();
        assert!(matches!(
            err,
            StoreError::Memory(MemoryError::TooMany { .. })
        ));
        let all = store.memories().unwrap();
        let sections: Vec<_> = all.iter().map(|e| e.section).collect();
        let mut sorted = sections.clone();
        sorted.sort();
        assert_eq!(sections, sorted, "나 → 주제 → 영역");
    }

    #[test]
    fn search_matches_any_field_and_escapes_wildcards() {
        let store = Store::open_in_memory().unwrap();
        for (slug, summary, body) in [
            ("pc-build", "데스크톱 사양", "- RTX 5080\n- 100% 무소음"),
            ("devices", "휴대 기기", "- 폴드 7"),
        ] {
            store
                .write_memory(
                    &w(slug, MemorySection::Topic, summary, body),
                    None,
                    MemoryAuthor::Agent,
                    None,
                    "x",
                    at(9, 0),
                )
                .unwrap();
        }
        let slugs = |q: &str| -> Vec<String> {
            store
                .search_memories(q, 10)
                .unwrap()
                .into_iter()
                .map(|e| e.slug)
                .collect()
        };
        assert_eq!(slugs("RTX"), ["pc-build"]);
        assert_eq!(slugs("rtx"), ["pc-build"], "영문 대소문자 무시");
        assert_eq!(slugs("폴드"), ["devices"]);
        assert_eq!(slugs("100%"), ["pc-build"]);
        assert!(slugs("5_80").is_empty(), "밑줄은 와일드카드가 아니라 글자");
        assert!(slugs("  ").is_empty());
    }
}
