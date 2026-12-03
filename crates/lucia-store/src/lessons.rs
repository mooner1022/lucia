//! 교훈(결정 0079 B3): Lucia가 지난 일에서 스스로 얻은 일하는 요령. 꿈의 평가 실행이 쓰고, 사용자가 관리 화면에서
//! 고친다. 무엇을 언제 바꿀지(상태 규칙, 될 수 없는 글, 하룻밤 상한)는 데몬(`luciad::lessons`)이 정하고, 여기는 줄과
//! 판을 적기만 한다.
//!
//! - 줄을 바꿀 때마다 판(`lesson_revisions`)을 하나 남긴다. 판에는 바뀐 뒤의 글·상태·범위와 바뀌기 전의 줄 전체(`before`,
//!   JSON)가 있어 밤 되돌리기가 그리로 돌아간다.
//! - 실린 횟수(`shown_count`·`last_shown_at`)는 판을 남기지 않는다(되돌리기와 상관없다).

use chrono::{DateTime, Utc};
use rusqlite::{OptionalExtension as _, params};
use serde::{Deserialize, Serialize};

use crate::{Result, Store, parse_opt_ts, parse_ts, ts};

/// 교훈의 상태.
pub mod lesson_status {
    /// 가설: 모델 혼자의 판단(사람의 신호가 없다). 기한이 있다.
    pub const HYPOTHESIS: &str = "hypothesis";
    /// 적용: 사람의 신호가 근거이거나 사용자가 쓴 것.
    pub const APPLIED: &str = "applied";
    /// 굳음: 적용된 지 오래됐고 근거가 쌓였고 부정 신호가 없다.
    pub const FIRM: &str = "firm";
    /// 내림(실리지 않는다. 사용자가 되살릴 수 있다).
    pub const RETIRED: &str = "retired";
}

/// 판을 쓴 이.
pub mod lesson_author {
    /// 꿈의 평가 실행(모델).
    pub const DREAM: &str = "dream";
    /// 관리 화면의 사용자.
    pub const USER: &str = "user";
    /// 데몬의 코드(기한 내리기, 굳히기, 상한, 되돌리기).
    pub const DAEMON: &str = "daemon";
}

/// 교훈의 범위. 둘 다 비면 모든 실행에 늘 실린다.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LessonScope {
    /// 실행 종류 이름(`chat`, `briefing`, `ponder`, `task`, `followup`, `routine`, `think`). 비면 모두.
    #[serde(default)]
    pub runs: Vec<String>,
    /// 주제 낱말. 있으면 그 실행의 요청 글이나 깨움 글에 하나라도 있을 때만 싣는다.
    #[serde(default)]
    pub words: Vec<String>,
}

/// 근거 하나(평가가 고른 그 밤의 사건이나 정정, 사용자가 쓴 교훈의 표지).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LessonEvidence {
    /// 사건의 열쇠(같은 사건을 두 번 세지 않게. 사용자가 쓴 교훈은 비어 있다).
    #[serde(default)]
    pub key: String,
    pub night: String,
    /// 사건의 종류(`thought_label`, `correction`, `user` …).
    pub kind: String,
    /// `strong` | `medium` | `weak`.
    pub weight: String,
    /// 한 줄(가린 글).
    pub text: String,
}

/// 교훈 한 줄.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Lesson {
    pub id: i64,
    pub text: String,
    pub scope: LessonScope,
    pub status: String,
    /// `dream` | `user`.
    pub origin: String,
    pub pinned: bool,
    /// 사용자가 고쳤다: 그 뒤로 꿈이 고치거나 내리지 못한다.
    pub user_edited: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// 근거가 마지막으로 더해진 때.
    pub supported_at: DateTime<Utc>,
    /// 적용이 된 때(가설에서 올라왔거나 처음부터 적용). 굳히기가 읽는다.
    pub applied_at: Option<DateTime<Utc>>,
    pub retired_at: Option<DateTime<Utc>>,
    pub retire_reason: String,
    pub negative_count: i64,
    pub shown_count: i64,
    pub last_shown_at: Option<DateTime<Utc>>,
    pub evidence: Vec<LessonEvidence>,
}

/// 새 교훈.
#[derive(Debug, Clone)]
pub struct NewLesson<'a> {
    pub text: &'a str,
    pub scope: &'a LessonScope,
    pub status: &'a str,
    pub origin: &'a str,
    pub evidence: &'a [LessonEvidence],
}

/// 누가 어느 밤에 왜 바꿨나(판에 남는다).
#[derive(Debug, Clone, Copy)]
pub struct LessonChange<'a> {
    pub author: &'a str,
    pub run_id: Option<&'a str>,
    pub night: Option<&'a str>,
    /// `add` | `revise` | `retire` | `restore` | `support` | `contradict` | `pin` | `unpin` | `firm` | `apply`.
    pub action: &'a str,
}

/// 교훈의 판 하나.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LessonRevision {
    pub id: i64,
    pub lesson_id: i64,
    pub at: DateTime<Utc>,
    pub author: String,
    pub run_id: Option<String>,
    pub night: Option<String>,
    pub action: String,
    pub text: String,
    pub status: String,
    pub scope: LessonScope,
    /// 바뀌기 전의 줄(더하기는 없다).
    pub before: Option<Lesson>,
}

const COLUMNS: &str = "id, text, scope, status, origin, pinned, user_edited, created_at, updated_at, supported_at, \
     applied_at, retired_at, retire_reason, negative_count, shown_count, last_shown_at, evidence";

struct Raw {
    id: i64,
    text: String,
    scope: String,
    status: String,
    origin: String,
    pinned: bool,
    user_edited: bool,
    created_at: String,
    updated_at: String,
    supported_at: String,
    applied_at: Option<String>,
    retired_at: Option<String>,
    retire_reason: String,
    negative_count: i64,
    shown_count: i64,
    last_shown_at: Option<String>,
    evidence: String,
}

fn raw(r: &rusqlite::Row<'_>) -> rusqlite::Result<Raw> {
    Ok(Raw {
        id: r.get(0)?,
        text: r.get(1)?,
        scope: r.get(2)?,
        status: r.get(3)?,
        origin: r.get(4)?,
        pinned: r.get(5)?,
        user_edited: r.get(6)?,
        created_at: r.get(7)?,
        updated_at: r.get(8)?,
        supported_at: r.get(9)?,
        applied_at: r.get(10)?,
        retired_at: r.get(11)?,
        retire_reason: r.get(12)?,
        negative_count: r.get(13)?,
        shown_count: r.get(14)?,
        last_shown_at: r.get(15)?,
        evidence: r.get(16)?,
    })
}

fn to_lesson(r: Raw) -> Result<Lesson> {
    Ok(Lesson {
        id: r.id,
        text: r.text,
        scope: serde_json::from_str(&r.scope).unwrap_or_default(),
        status: r.status,
        origin: r.origin,
        pinned: r.pinned,
        user_edited: r.user_edited,
        created_at: parse_ts(&r.created_at)?,
        updated_at: parse_ts(&r.updated_at)?,
        supported_at: parse_ts(&r.supported_at)?,
        applied_at: parse_opt_ts(r.applied_at)?,
        retired_at: parse_opt_ts(r.retired_at)?,
        retire_reason: r.retire_reason,
        negative_count: r.negative_count,
        shown_count: r.shown_count,
        last_shown_at: parse_opt_ts(r.last_shown_at)?,
        evidence: serde_json::from_str(&r.evidence).unwrap_or_default(),
    })
}

const REV_COLUMNS: &str =
    "id, lesson_id, at, author, run_id, night, action, text, status, scope, before";

type RevRaw = (
    i64,
    i64,
    String,
    String,
    Option<String>,
    Option<String>,
    String,
    String,
    String,
    String,
    Option<String>,
);

fn rev_raw(r: &rusqlite::Row<'_>) -> rusqlite::Result<RevRaw> {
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
    ))
}

fn to_rev(r: RevRaw) -> Result<LessonRevision> {
    let (id, lesson_id, at, author, run_id, night, action, text, status, scope, before) = r;
    Ok(LessonRevision {
        id,
        lesson_id,
        at: parse_ts(&at)?,
        author,
        run_id,
        night,
        action,
        text,
        status,
        scope: serde_json::from_str(&scope).unwrap_or_default(),
        before: before.and_then(|b| serde_json::from_str(&b).ok()),
    })
}

/// 성적표의 재료 한 줄(결정 0079 B3). 사건으로 다루는 것(무게·글)은 데몬이 정한다. 칸의 뜻은 종류마다 다르다:
///
/// | kind | title | detail | tag | run |
/// |---|---|---|---|---|
/// | `thought_label` | 생각의 말(없으면 판단 까닭) | | 라벨 | |
/// | `ponder_label` | 숙고 턴의 요약 | | 라벨 | |
/// | `notice_rule` | 규칙의 이름 | 키 | 규칙 | |
/// | `approval` | 카드 요약 | 상태 | 카드 종류 | 요청한 실행 |
/// | `autonomy_undone` | 한 일 요약 | 계기 | 되돌린 곳 | 실행 |
/// | `dream_op` | 연산 요약 | 연산 종류 | 상태 | |
/// | `memory_user` | 항목 슬러그 | 까닭 | | |
/// | `blocked` | 막힘 요약 | | | 실행 |
/// | `run_failed` | 목적 | 실패 내용 | 결과 | 실행 |
/// | `routine_failed` | 루틴 | 결과 글 | | |
/// | `speech` | 먼저 건 말 | | `replied` \| `no_reply` \| `open` | |
#[derive(Debug, Clone, PartialEq)]
pub struct SignalRow {
    pub kind: &'static str,
    pub at: DateTime<Utc>,
    /// 같은 사건을 가리는 열쇠.
    pub key: String,
    pub title: String,
    pub detail: String,
    pub tag: String,
    pub run: String,
}

/// 먼저 건 말에 답을 기다리는 시간(분). 이 안에 사용자 말이 있으면 답이 있었던 것으로 본다.
pub const REPLY_MINUTES: i64 = 30;

fn signal(
    kind: &'static str,
    at: &str,
    key: String,
    title: String,
    detail: String,
    tag: String,
    run: String,
) -> Result<SignalRow> {
    Ok(SignalRow {
        kind,
        at: parse_ts(at)?,
        key,
        title,
        detail,
        tag,
        run,
    })
}

/// 신호 한 줄을 읽는 함수: (때, 칸 여섯).
type RowFn<'f> = dyn Fn(&rusqlite::Row<'_>) -> rusqlite::Result<(String, [String; 6])> + 'f;

impl Store {
    /// 성적표의 재료(결정 0079 B3): `since` 뒤 `until`까지의 사람·시스템 신호. 사건으로 고르고 무게를 다는 것은 데몬이다.
    pub fn signal_rows(
        &self,
        since: DateTime<Utc>,
        until: DateTime<Utc>,
    ) -> Result<Vec<SignalRow>> {
        let (a, b) = (ts(since), ts(until));
        let mut out = Vec::new();
        let q = |sql: &str, f: &RowFn<'_>| -> Result<Vec<(String, [String; 6])>> {
            let mut stmt = self.conn.prepare(sql)?;
            let rows = stmt.query_map(params![a, b], |r| f(r))?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        };
        let s = |r: &rusqlite::Row<'_>, i: usize| -> rusqlite::Result<String> {
            Ok(r.get::<_, Option<String>>(i)?.unwrap_or_default())
        };
        // 생각의 라벨(관리 화면의 라벨과 먼저 건 말의 반응 카드).
        for (at, [id, label, text, ..]) in q(
            "SELECT labeled_at, id, label, coalesce(speech, decision_reason) FROM thoughts
             WHERE label IS NOT NULL AND labeled_at > ?1 AND labeled_at <= ?2",
            &|r| {
                Ok((
                    r.get(0)?,
                    [
                        r.get::<_, i64>(1)?.to_string(),
                        s(r, 2)?,
                        s(r, 3)?,
                        String::new(),
                        String::new(),
                        String::new(),
                    ],
                ))
            },
        )? {
            out.push(signal(
                "thought_label",
                &at,
                format!("thought:{id}:{label}"),
                text,
                String::new(),
                label,
                String::new(),
            )?);
        }
        // 숙고 턴의 평가.
        for (at, [id, label, text, ..]) in q(
            "SELECT labeled_at, id, label, summary FROM ponder_turns
             WHERE label IS NOT NULL AND labeled_at > ?1 AND labeled_at <= ?2",
            &|r| {
                Ok((
                    r.get(0)?,
                    [
                        r.get::<_, i64>(1)?.to_string(),
                        s(r, 2)?,
                        s(r, 3)?,
                        String::new(),
                        String::new(),
                        String::new(),
                    ],
                ))
            },
        )? {
            out.push(signal(
                "ponder_label",
                &at,
                format!("ponder:{id}:{label}"),
                text,
                String::new(),
                label,
                String::new(),
            )?);
        }
        // 알림 반응으로 바뀐 규칙.
        for (at, [key, rule, label, ..]) in q(
            "SELECT created_at, key, rule, label FROM notice_rules WHERE created_at > ?1 AND created_at <= ?2",
            &|r| {
                Ok((
                    r.get(0)?,
                    [
                        s(r, 1)?,
                        s(r, 2)?,
                        s(r, 3)?,
                        String::new(),
                        String::new(),
                        String::new(),
                    ],
                ))
            },
        )? {
            out.push(signal(
                "notice_rule",
                &at,
                format!("notice:{key}:{at}"),
                label,
                key,
                rule,
                String::new(),
            )?);
        }
        // 닫힌 카드: 거절·만료, 주간 제안의 결과.
        for (at, [id, kind, status, summary, run, _]) in q(
            "SELECT coalesce(decided_at, expires_at), id, kind, status, summary, run_id FROM approvals
             WHERE (status IN ('denied', 'expired') OR (kind = 'suggestion' AND status != 'pending'))
               AND coalesce(decided_at, expires_at) > ?1 AND coalesce(decided_at, expires_at) <= ?2",
            &|r| Ok((r.get(0)?, [s(r, 1)?, s(r, 2)?, s(r, 3)?, s(r, 4)?, s(r, 5)?, String::new()])),
        )? {
            out.push(signal("approval", &at, format!("approval:{id}"), summary, status, kind, run)?);
        }
        // 자율 장부의 되돌림.
        for (at, [id, summary, cause, run, by, _]) in q(
            "SELECT undone_at, id, summary, cause, run_id, undone_by FROM autonomy_actions
             WHERE undone_at > ?1 AND undone_at <= ?2",
            &|r| {
                Ok((
                    r.get(0)?,
                    [
                        r.get::<_, i64>(1)?.to_string(),
                        s(r, 2)?,
                        s(r, 3)?,
                        s(r, 4)?,
                        s(r, 5)?,
                        String::new(),
                    ],
                ))
            },
        )? {
            out.push(signal(
                "autonomy_undone",
                &at,
                format!("autonomy:{id}"),
                summary,
                cause,
                by,
                run,
            )?);
        }
        // 꿈 통합 연산의 되돌림·사용자가 버림.
        for (at, [id, status, summary, kind, ..]) in q(
            "SELECT decided_at, id, status, summary, kind FROM dream_ops
             WHERE status IN ('undone', 'dismissed') AND decided_at > ?1 AND decided_at <= ?2",
            &|r| {
                Ok((
                    r.get(0)?,
                    [
                        r.get::<_, i64>(1)?.to_string(),
                        s(r, 2)?,
                        s(r, 3)?,
                        s(r, 4)?,
                        String::new(),
                        String::new(),
                    ],
                ))
            },
        )? {
            out.push(signal(
                "dream_op",
                &at,
                format!("dream_op:{id}"),
                summary,
                kind,
                status,
                String::new(),
            )?);
        }
        // 사용자가 쓴 기억의 판(꿈·장부의 되돌리기가 쓴 판은 데몬이 까닭으로 가린다).
        for (at, [id, slug, reason, ..]) in q(
            "SELECT at, id, slug, reason FROM memory_revisions WHERE author = 'user' AND at > ?1 AND at <= ?2",
            &|r| {
                Ok((
                    r.get(0)?,
                    [
                        r.get::<_, i64>(1)?.to_string(),
                        s(r, 2)?,
                        s(r, 3)?,
                        String::new(),
                        String::new(),
                        String::new(),
                    ],
                ))
            },
        )? {
            out.push(signal(
                "memory_user",
                &at,
                format!("memrev:{id}"),
                slug,
                reason,
                String::new(),
                String::new(),
            )?);
        }
        // 막힘 보고.
        for (at, [id, summary, run, ..]) in q(
            "SELECT at, id, summary, run_id FROM activity WHERE kind = 'blocked' AND at > ?1 AND at <= ?2",
            &|r| {
                Ok((
                    r.get(0)?,
                    [
                        r.get::<_, i64>(1)?.to_string(),
                        s(r, 2)?,
                        s(r, 3)?,
                        String::new(),
                        String::new(),
                        String::new(),
                    ],
                ))
            },
        )? {
            out.push(signal(
                "blocked",
                &at,
                format!("activity:{id}"),
                summary,
                String::new(),
                String::new(),
                run,
            )?);
        }
        // 실패하거나 보고 없이 끝난 실행.
        for (at, [run, purpose, outcome, detail, ..]) in q(
            "SELECT finished_at, run_id, purpose, outcome, detail FROM ledger
             WHERE outcome IN ('error', 'no_report') AND finished_at > ?1 AND finished_at <= ?2",
            &|r| {
                Ok((
                    r.get(0)?,
                    [
                        s(r, 1)?,
                        s(r, 2)?,
                        s(r, 3)?,
                        s(r, 4)?,
                        String::new(),
                        String::new(),
                    ],
                ))
            },
        )? {
            out.push(signal(
                "run_failed",
                &at,
                format!("ledger:{run}"),
                purpose,
                detail,
                outcome,
                run,
            )?);
        }
        // 루틴 실패.
        for (at, [id, routine, text, ..]) in q(
            "SELECT at, id, routine, text FROM routine_runs WHERE ok = 0 AND at > ?1 AND at <= ?2",
            &|r| {
                Ok((
                    r.get(0)?,
                    [
                        r.get::<_, i64>(1)?.to_string(),
                        s(r, 2)?,
                        s(r, 3)?,
                        String::new(),
                        String::new(),
                        String::new(),
                    ],
                ))
            },
        )? {
            out.push(signal(
                "routine_failed",
                &at,
                format!("routine_run:{id}"),
                routine,
                text,
                String::new(),
                String::new(),
            )?);
        }
        // 먼저 건 말과 그 뒤 30분 안의 사용자 말.
        let sent = q(
            "SELECT delivered_at, id, coalesce(speech, decision_reason) FROM thoughts
             WHERE delivery = 'sent' AND delivered_at > ?1 AND delivered_at <= ?2",
            &|r| {
                Ok((
                    r.get(0)?,
                    [
                        r.get::<_, i64>(1)?.to_string(),
                        s(r, 2)?,
                        String::new(),
                        String::new(),
                        String::new(),
                        String::new(),
                    ],
                ))
            },
        )?;
        for (at, [id, text, ..]) in sent {
            let t = parse_ts(&at)?;
            let end = t + chrono::Duration::minutes(REPLY_MINUTES);
            let tag = if end > until {
                "open"
            } else {
                let replied: bool = self.conn.query_row(
                    "SELECT EXISTS(SELECT 1 FROM episodes WHERE origin = 'user' AND at > ?1 AND at <= ?2)",
                    params![at, ts(end)],
                    |r| r.get(0),
                )?;
                if replied { "replied" } else { "no_reply" }
            };
            out.push(signal(
                "speech",
                &at,
                format!("speech:{id}"),
                text,
                String::new(),
                tag.into(),
                String::new(),
            )?);
        }
        out.sort_by(|x, y| x.at.cmp(&y.at).then_with(|| x.key.cmp(&y.key)));
        Ok(out)
    }

    /// 원장의 목적별·날짜별(UTC) 비용: (날짜 YYYY-MM-DD, 목적, 합). 성적표의 "비용이 크게 는 날".
    pub fn spend_by_purpose_day(&self, since: DateTime<Utc>) -> Result<Vec<(String, String, f64)>> {
        let mut stmt = self.conn.prepare(
            "SELECT substr(started_at, 1, 10), purpose, sum(cost_usd) FROM ledger
             WHERE started_at >= ?1 GROUP BY 1, 2 ORDER BY 1, 2",
        )?;
        let rows = stmt.query_map([ts(since)], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// 교훈을 더한다(판 `add`를 함께 남긴다). 적용으로 들어오면 적용된 때도 지금이다.
    pub fn add_lesson(
        &self,
        l: &NewLesson<'_>,
        ch: &LessonChange<'_>,
        now: DateTime<Utc>,
    ) -> Result<i64> {
        let tx = self.conn.unchecked_transaction()?;
        let scope = serde_json::to_string(l.scope)?;
        let applied = (l.status == lesson_status::APPLIED || l.status == lesson_status::FIRM)
            .then(|| ts(now));
        tx.execute(
            "INSERT INTO lessons (text, scope, status, origin, created_at, updated_at, supported_at,
                applied_at, evidence) VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?5, ?6, ?7)",
            params![
                l.text,
                scope,
                l.status,
                l.origin,
                ts(now),
                applied,
                serde_json::to_string(l.evidence)?
            ],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO lesson_revisions (lesson_id, at, author, run_id, night, action, text, status, scope)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![id, ts(now), ch.author, ch.run_id, ch.night, ch.action, l.text, l.status, scope],
        )?;
        tx.commit()?;
        Ok(id)
    }

    /// 교훈 한 줄을 통째로 고쳐 쓴다(실린 횟수는 그대로). 바뀌기 전의 줄을 판에 남긴다. 없는 교훈이면 `false`.
    pub fn save_lesson(
        &self,
        l: &Lesson,
        ch: &LessonChange<'_>,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let tx = self.conn.unchecked_transaction()?;
        let before = tx
            .query_row(
                &format!("SELECT {COLUMNS} FROM lessons WHERE id = ?1"),
                [l.id],
                raw,
            )
            .optional()?
            .map(to_lesson)
            .transpose()?;
        let Some(before) = before else {
            return Ok(false);
        };
        let scope = serde_json::to_string(&l.scope)?;
        tx.execute(
            "UPDATE lessons SET text = ?2, scope = ?3, status = ?4, pinned = ?5, user_edited = ?6,
                updated_at = ?7, supported_at = ?8, applied_at = ?9, retired_at = ?10, retire_reason = ?11,
                negative_count = ?12, evidence = ?13 WHERE id = ?1",
            params![
                l.id,
                l.text,
                scope,
                l.status,
                l.pinned,
                l.user_edited,
                ts(now),
                ts(l.supported_at),
                l.applied_at.map(ts),
                l.retired_at.map(ts),
                l.retire_reason,
                l.negative_count,
                serde_json::to_string(&l.evidence)?,
            ],
        )?;
        tx.execute(
            "INSERT INTO lesson_revisions (lesson_id, at, author, run_id, night, action, text, status, scope, before)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                l.id,
                ts(now),
                ch.author,
                ch.run_id,
                ch.night,
                ch.action,
                l.text,
                l.status,
                scope,
                serde_json::to_string(&before)?
            ],
        )?;
        tx.commit()?;
        Ok(true)
    }

    pub fn lesson(&self, id: i64) -> Result<Option<Lesson>> {
        self.conn
            .query_row(
                &format!("SELECT {COLUMNS} FROM lessons WHERE id = ?1"),
                [id],
                raw,
            )
            .optional()?
            .map(to_lesson)
            .transpose()
    }

    /// 쓰는 교훈(내린 것 빼고, 만든 순서대로).
    pub fn active_lessons(&self) -> Result<Vec<Lesson>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM lessons WHERE status != 'retired' ORDER BY id"
        ))?;
        let rows = stmt.query_map([], raw)?;
        rows.map(|r| to_lesson(r?)).collect()
    }

    /// `since` 뒤에 내린 교훈(최근에 내린 것부터).
    pub fn retired_lessons_since(&self, since: DateTime<Utc>) -> Result<Vec<Lesson>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM lessons WHERE status = 'retired' AND retired_at >= ?1
             ORDER BY retired_at DESC, id DESC"
        ))?;
        let rows = stmt.query_map([ts(since)], raw)?;
        rows.map(|r| to_lesson(r?)).collect()
    }

    /// 교훈 하나의 판(오래된 것부터).
    pub fn lesson_revisions(&self, lesson_id: i64) -> Result<Vec<LessonRevision>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {REV_COLUMNS} FROM lesson_revisions WHERE lesson_id = ?1 ORDER BY id"
        ))?;
        let rows = stmt.query_map([lesson_id], rev_raw)?;
        rows.map(|r| to_rev(r?)).collect()
    }

    /// 그 밤에 남은 판(오래된 것부터).
    pub fn lesson_revisions_of_night(&self, night: &str) -> Result<Vec<LessonRevision>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {REV_COLUMNS} FROM lesson_revisions WHERE night = ?1 ORDER BY id"
        ))?;
        let rows = stmt.query_map([night], rev_raw)?;
        rows.map(|r| to_rev(r?)).collect()
    }

    /// 실린 교훈을 적는다: 교훈마다 `day_start` 뒤에 이미 적었으면 건너뛴다(하루 한 번). 적은 수.
    pub fn touch_lessons_shown(
        &self,
        ids: &[i64],
        day_start: DateTime<Utc>,
        now: DateTime<Utc>,
    ) -> Result<usize> {
        let mut n = 0;
        for id in ids {
            n += self.conn.execute(
                "UPDATE lessons SET shown_count = shown_count + 1, last_shown_at = ?2
                 WHERE id = ?1 AND (last_shown_at IS NULL OR last_shown_at < ?3)",
                params![id, ts(now), ts(day_start)],
            )?;
        }
        Ok(n)
    }

    /// 꿈 일기에 그 밤의 정정을 더한다(이미 있는 줄은 건너뛰고 `max`줄까지). 그 밤의 줄이 없으면 아무것도 하지 않는다.
    pub fn add_dream_corrections(&self, night: &str, lines: &[String], max: usize) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        let current: Option<String> = tx
            .query_row(
                "SELECT corrections FROM dreams WHERE night = ?1",
                [night],
                |r| r.get(0),
            )
            .optional()?;
        let Some(current) = current else {
            return Ok(());
        };
        let mut list: Vec<String> = serde_json::from_str(&current).unwrap_or_default();
        for line in lines {
            if list.len() >= max {
                break;
            }
            if !list.contains(line) {
                list.push(line.clone());
            }
        }
        tx.execute(
            "UPDATE dreams SET corrections = ?2 WHERE night = ?1",
            params![night, serde_json::to_string(&list)?],
        )?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> DateTime<Utc> {
        s.parse().unwrap()
    }

    #[test]
    fn lessons_keep_a_revision_with_the_row_before_each_change() {
        let store = Store::open_in_memory().unwrap();
        let now = at("2026-12-03T04:30:00Z");
        let scope = LessonScope {
            runs: vec!["chat".into()],
            words: vec!["택배".into()],
        };
        let ev = [LessonEvidence {
            key: "thought:1:should_not".into(),
            night: "2026-12-03".into(),
            kind: "thought_label".into(),
            weight: "strong".into(),
            text: "필요 없어요".into(),
        }];
        let id = store
            .add_lesson(
                &NewLesson {
                    text: "택배 메일은 예정일이 바뀔 때만 말한다.",
                    scope: &scope,
                    status: lesson_status::APPLIED,
                    origin: "dream",
                    evidence: &ev,
                },
                &LessonChange {
                    author: lesson_author::DREAM,
                    run_id: Some("evaluate-1"),
                    night: Some("2026-12-03"),
                    action: "add",
                },
                now,
            )
            .unwrap();
        let mut l = store.lesson(id).unwrap().unwrap();
        assert_eq!(l.scope, scope);
        assert_eq!(l.applied_at, Some(now));
        assert_eq!(l.evidence, ev);
        l.text = "고친 글".into();
        l.status = lesson_status::RETIRED.into();
        l.retired_at = Some(now);
        assert!(
            store
                .save_lesson(
                    &l,
                    &LessonChange {
                        author: lesson_author::USER,
                        run_id: None,
                        night: None,
                        action: "retire",
                    },
                    now,
                )
                .unwrap()
        );
        assert!(store.active_lessons().unwrap().is_empty());
        assert_eq!(store.retired_lessons_since(now).unwrap().len(), 1);
        let revs = store.lesson_revisions(id).unwrap();
        assert_eq!(revs.len(), 2);
        assert!(revs[0].before.is_none());
        assert_eq!(
            revs[1].before.as_ref().unwrap().text,
            "택배 메일은 예정일이 바뀔 때만 말한다."
        );
        assert_eq!(
            store.lesson_revisions_of_night("2026-12-03").unwrap().len(),
            1
        );
        // 하루 한 번만 센다.
        let day = at("2026-12-02T15:00:00Z");
        assert_eq!(store.touch_lessons_shown(&[id], day, now).unwrap(), 1);
        assert_eq!(store.touch_lessons_shown(&[id], day, now).unwrap(), 0);
        assert_eq!(store.lesson(id).unwrap().unwrap().shown_count, 1);
        // 정정은 그 밤의 줄에 겹치지 않게 더한다.
        store.begin_dream("2026-12-03", now).unwrap();
        store
            .add_dream_corrections("2026-12-03", &["a".into(), "b".into()], 5)
            .unwrap();
        store
            .add_dream_corrections("2026-12-03", &["b".into(), "c".into()], 3)
            .unwrap();
        assert_eq!(
            store.dream("2026-12-03").unwrap().unwrap().corrections,
            ["a", "b", "c"]
        );
    }
}
