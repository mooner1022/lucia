//! SQLite 저장소.
//!
//! 공유 상태는 이 파일 하나에 모은다(명세 §운영). 동기 API(rusqlite)이고, 데몬은 블로킹 작업으로
//! 감싸서 부른다. 시각은 모두 UTC로 저장한다.
//!
//! 마이그레이션은 `migrations/NNNN_*.sql`을 순서대로 적용하고 `PRAGMA user_version`으로 버전을 센다.

mod addons;
mod admin;
// 멀티 에이전트 등록부(결정 0077 단계 1).
mod agenda;
// 대화방과 말(결정 0077 단계 3).
mod agent_rooms;
mod agents;
mod approvals;
mod asks;
mod attention;
mod autonomy;
mod calendar;
mod character;
mod clients;
mod coherence;
mod dreams;
mod episodes;
mod expressions;
mod files;
mod followups;
mod goals;
mod images;
mod inbox;
mod ledger;
mod lessons;
mod login_recipes;
pub mod maintenance;
mod memory;
mod notes;
mod notices;
mod ponder;
mod repl;
mod routines;
mod schedules;
mod sessions;
mod signals;
mod site_accounts;
mod site_grants;
mod site_sessions;
mod situation;
mod skill_care;
mod skills;
mod sources;
mod suggestions;
mod tasks;
mod watches;
// 한 번에 묻기(결정 0078 A3 2절).
mod task_grants;

use std::path::Path;

use chrono::{DateTime, SecondsFormat, Utc};
use rusqlite::Connection;

pub use addons::{AddonRow, AddonToolGrade, AddonVersion};
pub use admin::{Alert, keys};
pub use agenda::{
    AGENDA_STATUSES, AgendaItem, AgendaPatch, MAX_OPEN_AGENDA, NewAgendaItem, agenda_open_status,
};
pub use agent_rooms::{
    AGENT_MESSAGE_MAX_BYTES, AgentMessage, AgentRoom, NewAgentMessage, NewAgentRoom, ROOM_FINAL,
    ROOM_OPEN, TRUNCATED as AGENT_MESSAGE_TRUNCATED, clip_agent_message, clip_agent_message_to,
};
pub use agents::{AgentError, AgentIntro, AgentRow, MAIN_AGENT, MAX_AGENTS};
pub use approvals::{Activity, Approval, ApprovalStatus, Decided, NewApproval};
pub use asks::{ASK_SUMMARY_MAX, AskCard, AskRefusal, NewAskCard, NewAskRefusal};
pub use character::CharacterRevision;
pub use clients::{
    Client, OWNER_SENDER_MAX, OutboxFrame, RESERVED_PLATFORMS, check_bridge_platform,
    check_owner_sender,
};
pub use coherence::{CoherenceCheck, NewCoherenceCheck};
pub use dreams::{
    Dream, DreamOp, DreamSave, MemoryUsage, NewDreamOp, PruneBefore, ReviewBefore, ReviewItem,
};
pub use episodes::{Episode, EpisodeFile, EpisodeKind, EpisodeShape, NewEpisode, Origin};
pub use expressions::{
    Expression, ExpressionCategory, ExpressionFile, name_key as expression_name_key,
};
pub use files::{FileRecord, KeptFile};
pub use followups::{Followup, FollowupStatus, NewFollowup};
pub use images::GeneratedImage;
pub use inbox::InboxItem;
pub use ledger::{RunRecord, RunTool, SpendSummary};
pub use lessons::{
    Lesson, LessonChange, LessonEvidence, LessonRevision, LessonScope, NewLesson, REPLY_MINUTES,
    SignalRow, lesson_author, lesson_status,
};
pub use login_recipes::{LoginRecipe, RECIPE_FAIL_LIMIT, RecipeSource, RecipeState};
pub use memory::{
    MemoryAction, MemoryAuthor, MemoryEntry, MemoryError, MemoryRevision, MemorySection,
    MemoryStep, MemoryWrite, MemoryWriter, WriteOutcome,
};
/// 기억 항목 크기 상한(결정 0007).
pub mod memory_limits {
    pub use crate::memory::{
        BODY_MAX_BYTES, MAX_ENTRIES, REASON_MAX, SLUG_MAX, SUMMARY_MAX, TITLE_MAX,
    };
}
pub use notes::{MAX_NOTES, Note, NotePut};
pub use notices::Notice;
pub use ponder::{
    KEEP_PONDER_DAYS, NewPonderWake, PONDER_WAKE_MAX_TRIES, PonderReleased, PonderTurn,
    PonderTurnEnd, PonderWake,
};
pub use repl::{ReplFinish, ReplProgram};
pub use routines::{MAX_ROUTINES, NewRoutine, Routine, RoutineRun, RoutineStatus, Trigger};
pub use schedules::{Schedule, ScheduleKind, ScheduleOutcome};
pub use sessions::{SessionRole, SessionRow};
pub use site_accounts::{AccountFactors, FACTOR_NAMES, MAIL_SENDER_MAX};
pub use site_accounts::{
    LABEL_MAX as ACCOUNT_LABEL_MAX, MAX_REALM_HOSTS, NewSiteAccount, SessionState, SiteAccount,
    registrable_domain, same_site,
};
pub use site_grants::{
    IDLE_DAYS as SITE_GRANT_IDLE_DAYS, MAX_SITE_GRANTS, NewSiteGrant, SiteGrant,
    covers as host_covers, valid_host,
};
pub use site_sessions::{KEEP_DAYS_MAX as SESSION_KEEP_DAYS_MAX, SessionCheck, SiteSession};
pub use skills::{Skill, SkillError, SkillOrigin, SkillRevision, SkillStatus, SkillWrite};
pub use suggestions::{DreamSuggestion, NewSuggestion, suggestion_status};
pub mod skill_limits {
    pub use crate::skills::{
        BODY_MAX_BYTES, DESCRIPTION_MAX, MAX_SKILLS, SCRIPT_MAX_BYTES, TITLE_MAX,
    };
}
pub use attention::{MAX_OPEN_NUDGES, NoticeRule, Nudge};
pub use autonomy::{AutonomyAction, AutonomyCount, NewAutonomyAction};
pub use calendar::CalendarEdit;
pub use goals::{Goal, GoalChild, GoalLog, GoalStatus, MAX_OPEN_GOALS, NewGoal};
// 맡은 구역(결정 0078 A4).
pub use autonomy::{AskCounts, GoalAutonomyCount};
pub use goals::GoalKind;
pub use signals::{NewSignal, Signal, verdict as signal_verdict};
pub use situation::{
    NewSituationItem, NewThought, SituationChange, SituationEdit, SituationItem, Thought,
};
pub use sources::{NewSourceChange, SourceChange, SourceState};
pub use task_grants::{TASK_GRANT_ITEM, TASK_GRANT_SITE, TaskGrant};
pub use tasks::{NewTask, Task, TaskEvent};
pub use watches::{
    MAX_WATCHES, NewWatch, Watch, WatchEdit, WatchStatus, fetcher as watch_fetcher,
    mode as watch_mode, notify as watch_notify, paused as watch_paused,
};

/// 순서대로 적용할 마이그레이션.
const MIGRATIONS: &[&str] = &[
    include_str!("../migrations/0001_init.sql"),
    include_str!("../migrations/0002_admin.sql"),
    include_str!("../migrations/0003_assist.sql"),
    include_str!("../migrations/0004_compaction.sql"),
    include_str!("../migrations/0005_files.sql"),
    include_str!("../migrations/0006_memories.sql"),
    include_str!("../migrations/0007_character.sql"),
    include_str!("../migrations/0008_followups.sql"),
    include_str!("../migrations/0009_tasks.sql"),
    include_str!("../migrations/0010_notices.sql"),
    include_str!("../migrations/0011_run_tools.sql"),
    include_str!("../migrations/0012_skills.sql"),
    include_str!("../migrations/0013_watches.sql"),
    include_str!("../migrations/0014_dev_tasks.sql"),
    include_str!("../migrations/0015_clients.sql"),
    include_str!("../migrations/0016_scripts_routines.sql"),
    include_str!("../migrations/0017_site_grants.sql"),
    include_str!("../migrations/0018_signals.sql"),
    include_str!("../migrations/0019_goals.sql"),
    include_str!("../migrations/0020_calendar_edits.sql"),
    include_str!("../migrations/0021_attention.sql"),
    include_str!("../migrations/0022_board_watch.sql"),
    include_str!("../migrations/0023_security_mode.sql"),
    include_str!("../migrations/0024_app_link.sql"),
    include_str!("../migrations/0025_expressions.sql"),
    include_str!("../migrations/0026_generated_images.sql"),
    include_str!("../migrations/0027_image_inputs.sql"),
    include_str!("../migrations/0028_inbox.sql"),
    include_str!("../migrations/0029_kept_files.sql"),
    include_str!("../migrations/0030_desk_api.sql"),
    include_str!("../migrations/0031_repl_programs.sql"),
    include_str!("../migrations/0032_situation.sql"),
    include_str!("../migrations/0033_thought_delivery.sql"),
    include_str!("../migrations/0034_bridges.sql"),
    include_str!("../migrations/0035_addons.sql"),
    include_str!("../migrations/0036_addon_autonomy.sql"),
    include_str!("../migrations/0037_autonomy_ledger.sql"),
    include_str!("../migrations/0038_dreams.sql"),
    include_str!("../migrations/0039_site_accounts.sql"),
    include_str!("../migrations/0040_agenda.sql"),
    include_str!("../migrations/0041_task_autonomy.sql"),
    include_str!("../migrations/0042_ponder.sql"),
    include_str!("../migrations/0043_dream_stages.sql"),
    include_str!("../migrations/0044_login_recipes.sql"),
    include_str!("../migrations/0045_asks.sql"),
    include_str!("../migrations/0046_lessons.sql"),
    include_str!("../migrations/0047_site_factors.sql"),
    include_str!("../migrations/0048_site_sessions.sql"),
    include_str!("../migrations/0049_dream_suggestions.sql"),
    include_str!("../migrations/0050_zones.sql"),
    include_str!("../migrations/0051_thought_lift.sql"),
    include_str!("../migrations/0052_site_via.sql"),
    include_str!("../migrations/0053_task_grants.sql"),
    include_str!("../migrations/0054_agents.sql"),
    include_str!("../migrations/0055_agent_rooms.sql"),
    include_str!("../migrations/0056_coherence_checks.sql"),
];

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("SQLite: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("저장된 값이 잘못됐다: {0}")]
    Corrupt(String),
    #[error(transparent)]
    Memory(#[from] MemoryError),
    /// 받을 수 없는 값(사람이 읽을 까닭).
    #[error("{0}")]
    Invalid(String),
    /// 저장소 파일을 열거나 복사하다 실패했다(사람이 읽을 까닭, `maintenance`).
    #[error("{0}")]
    File(String),
    /// 한도에 닿아 더 넣지 않았다(사람이 읽을 까닭, 예: 열린 의제 [`MAX_OPEN_AGENDA`]개).
    #[error("{0}")]
    Full(String),
}

pub type Result<T> = std::result::Result<T, StoreError>;

pub struct Store {
    conn: Connection,
}

impl Store {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let conn = Connection::open(path)?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 5000;",
        )?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        Self::init(conn)
    }

    fn init(mut conn: Connection) -> Result<Self> {
        migrate(&mut conn)?;
        Ok(Self { conn })
    }

    /// 적용된 스키마 버전.
    pub fn schema_version(&self) -> Result<u32> {
        Ok(self
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))?)
    }
}

fn migrate(conn: &mut Connection) -> Result<()> {
    let current: u32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    for (index, sql) in MIGRATIONS.iter().enumerate() {
        let version = index as u32 + 1;
        if version <= current {
            continue;
        }
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", version)?;
        tx.commit()?;
    }
    Ok(())
}

pub(crate) fn ts(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Millis, true)
}

pub(crate) fn parse_ts(s: &str) -> Result<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s)
        .map(|d| d.with_timezone(&Utc))
        .map_err(|e| StoreError::Corrupt(format!("시각 {s:?}: {e}")))
}

pub(crate) fn parse_opt_ts(s: Option<String>) -> Result<Option<DateTime<Utc>>> {
    s.as_deref().map(parse_ts).transpose()
}

#[cfg(test)]
pub(crate) mod test_util {
    use chrono::{DateTime, TimeZone, Utc};

    pub fn at(h: u32, m: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 11, 16, h, m, 0).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrations_apply_once() {
        let store = Store::open_in_memory().unwrap();
        assert_eq!(store.schema_version().unwrap(), MIGRATIONS.len() as u32);
    }

    #[test]
    fn reopen_keeps_data_and_version() {
        let dir = std::env::temp_dir().join(format!("lucia-store-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.sqlite");
        let _ = std::fs::remove_file(&path);
        {
            let store = Store::open(&path).unwrap();
            store
                .add_episode(&NewEpisode::user("대화-1", "안녕", test_util::at(9, 0)))
                .unwrap();
        }
        let store = Store::open(&path).unwrap();
        assert_eq!(store.schema_version().unwrap(), MIGRATIONS.len() as u32);
        assert_eq!(store.search_episodes("안녕", 10).unwrap().len(), 1);
        std::fs::remove_dir_all(&dir).ok();
    }
}

#[cfg(test)]
mod migration_tests {
    use super::*;

    /// 0004 이전 원장은 세션 누적 비용을 적었다. 마이그레이션이 세션별 차이로 고친다.
    #[test]
    fn migration_0004_turns_cumulative_cost_into_per_run_cost() {
        let conn = Connection::open_in_memory().unwrap();
        for sql in &MIGRATIONS[..3] {
            conn.execute_batch(sql).unwrap();
        }
        conn.pragma_update(None, "user_version", 3).unwrap();
        conn.execute_batch(
            "INSERT INTO sessions (id, role, status, created_at) VALUES
                ('a', 'resident', 'active', '2026-11-16T00:00:00.000Z'),
                ('b', 'resident', 'rotated', '2026-11-15T00:00:00.000Z');
             INSERT INTO ledger (run_id, origin, purpose, started_at, finished_at, called_model, session_id, cost_usd, outcome) VALUES
                ('r1', 'chat', 'chat', 't', 't', 1, 'b', 0.010, 'ok'),
                ('r2', 'chat', 'chat', 't', 't', 1, 'a', 0.006, 'ok'),
                ('r3', 'routine', 'morning_briefing', 't', 't', 0, NULL, 0, 'no_change'),
                ('r4', 'chat', 'chat', 't', 't', 1, 'a', 0.0135, 'ok'),
                ('r5', 'chat', 'chat', 't', 't', 1, 'b', 0.030, 'ok'),
                ('r6', 'chat', 'chat', 't', 't', 1, 'a', 0.0217, 'ok');",
        )
        .unwrap();
        let store = Store::init(conn).unwrap();
        let costs: Vec<f64> = store
            .conn
            .prepare("SELECT cost_usd FROM ledger ORDER BY id")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(|c| c.unwrap())
            .collect();
        let want = [0.010, 0.006, 0.0, 0.0075, 0.020, 0.0082];
        for (got, want) in costs.iter().zip(want) {
            assert!((got - want).abs() < 1e-9, "{costs:?}");
        }
        let a = store
            .active_session(SessionRole::Resident)
            .unwrap()
            .unwrap();
        assert!(
            (a.cost_total_usd - 0.0217).abs() < 1e-9,
            "누적값은 마지막 값과 같다"
        );
        assert_eq!(a.runs_since_compact, 3);
    }

    /// 0006: 예전 한 덩어리 핵심 기억(마지막 개정)을 항목 하나로 그대로 옮기고, 원래 기록은 남긴다.
    #[test]
    fn migration_0006_moves_core_memory_into_one_entry() {
        let conn = Connection::open_in_memory().unwrap();
        for sql in &MIGRATIONS[..5] {
            conn.execute_batch(sql).unwrap();
        }
        conn.pragma_update(None, "user_version", 5).unwrap();
        conn.execute_batch(
            "INSERT INTO core_memory_revisions (at, author, run_id, reason, body) VALUES
                ('2026-11-16T09:00:00.000Z', 'agent', NULL, '처음', '# 옛것'),
                ('2026-11-16T10:00:00.000Z', 'agent', 'r1', '고침', '# 사용자\n- 말투: 존댓말');",
        )
        .unwrap();
        let store = Store::init(conn).unwrap();
        let all = store.memories().unwrap();
        assert_eq!(all.len(), 1);
        let e = &all[0];
        assert_eq!(e.slug, "core-notes");
        assert_eq!(e.section, MemorySection::Me);
        assert_eq!(e.body, "# 사용자\n- 말투: 존댓말", "마지막 개정을 그대로");
        assert_eq!(
            e.revision,
            store.memory_history("core-notes", 5).unwrap()[0].id
        );
        let kept: i64 = store
            .conn
            .query_row("SELECT COUNT(*) FROM core_memory_revisions", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(kept, 2, "원래 기록은 남긴다");

        // 핵심 기억이 없던 저장소는 빈 채로.
        let conn = Connection::open_in_memory().unwrap();
        for sql in &MIGRATIONS[..5] {
            conn.execute_batch(sql).unwrap();
        }
        conn.pragma_update(None, "user_version", 5).unwrap();
        assert!(Store::init(conn).unwrap().memories().unwrap().is_empty());
    }
    /// 0054: 기존 줄은 모두 `lucia`의 것이 되고, 등록부에는 주 에이전트 한 줄이 생긴다.
    #[test]
    fn migration_0054_assigns_old_rows_to_lucia_and_seeds_the_registry() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        for sql in &MIGRATIONS[..53] {
            conn.execute_batch(sql).unwrap();
        }
        conn.pragma_update(None, "user_version", 53).unwrap();
        conn.execute_batch(
            "INSERT INTO sessions (id, role, status, created_at) VALUES ('s-1', 'resident', 'active', '2026-11-16T00:00:00.000Z');
             INSERT INTO ledger (run_id, origin, purpose, started_at, finished_at, called_model, outcome, cost_usd)
                VALUES ('r-1', 'chat', 'chat', '2026-11-16T00:00:00.000Z', '2026-11-16T00:00:05.000Z', 1, 'ok', 0.5);
             INSERT INTO episodes (at, kind, origin, body) VALUES ('2026-11-16T00:00:00.000Z', 'user_message', 'user', '안녕');
             INSERT INTO character_revisions (at, note, content) VALUES ('2026-11-16T00:00:00.000Z', '처음', '# 비서');
             INSERT INTO tasks (id, created_at, updated_at, title, brief, status, initiator, source)
                VALUES ('t-1', '2026-11-16T00:00:00.000Z', '2026-11-16T00:00:00.000Z', '일', '해라', 'running', 'human', 'chat');",
        )
        .unwrap();
        let store = Store::init(conn).unwrap();
        assert_eq!(store.schema_version().unwrap(), MIGRATIONS.len() as u32);

        for table in [
            "sessions",
            "ledger",
            "episodes",
            "character_revisions",
            "tasks",
        ] {
            let others: i64 = store
                .conn
                .query_row(
                    &format!("SELECT COUNT(*) FROM {table} WHERE agent <> 'lucia'"),
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            let all: i64 = store
                .conn
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
                .unwrap();
            assert_eq!((all, others), (1, 0), "{table}");
        }
        assert_eq!(store.task("t-1").unwrap().unwrap().agent, MAIN_AGENT);
        assert_eq!(store.character_revisions(5).unwrap().len(), 1);
        assert!(
            (store
                .agent_spend_since("lucia", parse_ts("2026-11-15T00:00:00.000Z").unwrap())
                .unwrap()
                - 0.5)
                .abs()
                < 1e-9
        );

        let agents = store.agents().unwrap();
        assert_eq!(agents.len(), 1);
        assert_eq!(agents[0].id, MAIN_AGENT);
        // 시드의 시각을 저장소가 읽을 수 있다(agents()가 이미 parse_ts로 읽었다).
        let raw: String = store
            .conn
            .query_row(
                "SELECT created_at FROM agents WHERE id = 'lucia'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(parse_ts(&raw).is_ok());
    }

    /// 0034: `clients`를 다시 만들어도 클라이언트와 보낸 프레임 상자가 그대로이고, 외래 키가 계속 지켜진다.
    /// 운영과 같이 외래 키를 켠 채로 적용한다(마이그레이션은 그 트랜잭션 안에서 끌 수 없다).
    #[test]
    fn migration_0034_keeps_clients_and_the_outbox_and_allows_bridges() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        for sql in &MIGRATIONS[..33] {
            conn.execute_batch(sql).unwrap();
        }
        conn.pragma_update(None, "user_version", 33).unwrap();
        conn.execute_batch(
            "INSERT INTO clients (id, name, role, token_hash, created_at, last_seen_at, revoked_at,
                                  scopes, push_token, push_platform, push_at, acked_seq, out_seq) VALUES
                ('cl-a', '휴대폰', 'app', 'h-a', '2026-11-16T00:00:00.000Z', '2026-11-20T00:00:00.000Z', NULL,
                 '[\"security_mode\"]', 'fcm-tok', 'android', '2026-11-17T00:00:00.000Z', 2, 3),
                ('cl-d', '센서', 'device', 'h-d', '2026-11-16T01:00:00.000Z', NULL, '2026-11-18T00:00:00.000Z',
                 '[]', NULL, NULL, NULL, 0, 0);
             INSERT INTO app_outbox (client_id, seq, kind, frame, created_at) VALUES
                ('cl-a', 1, 'text', '{\"seq\":1}', '2026-11-20T00:00:01.000Z'),
                ('cl-a', 2, 'card', '{\"seq\":2}', '2026-11-20T00:00:02.000Z'),
                ('cl-a', 3, 'text', '{\"seq\":3}', '2026-11-20T00:00:03.000Z');",
        )
        .unwrap();
        let store = Store::init(conn).unwrap();
        assert_eq!(store.schema_version().unwrap(), MIGRATIONS.len() as u32);

        // 열 값이 그대로다.
        let a = store.active_client("cl-a").unwrap().unwrap();
        assert_eq!(a.name, "휴대폰");
        assert_eq!(a.scopes, vec!["security_mode".to_owned()]);
        assert_eq!(a.push_token.as_deref(), Some("fcm-tok"));
        assert_eq!(a.push_platform.as_deref(), Some("android"));
        assert_eq!((a.acked_seq, store.outbox_last("cl-a").unwrap()), (2, 3));
        assert_eq!((a.platform, a.owner_sender), (None, None));
        assert!(a.last_seen_at.is_some());
        assert_eq!(store.clients().unwrap().len(), 2);
        assert!(store.client_by_token_hash("h-a").unwrap().is_some());
        let frames = store.outbox_after("cl-a", 0, 10).unwrap();
        assert_eq!(
            frames
                .iter()
                .map(|f| (f.seq, f.kind.as_str()))
                .collect::<Vec<_>>(),
            vec![(1, "text"), (2, "card"), (3, "text")]
        );

        // 외래 키: 없는 클라이언트의 상자 줄은 들어가지 않고, 있는 클라이언트의 것은 들어간다. 검사가 깨끗하다.
        assert!(
            store
                .conn
                .execute(
                    "INSERT INTO app_outbox (client_id, seq, kind, frame, created_at) VALUES ('nope', 1, 'text', '{}', 't')",
                    [],
                )
                .is_err()
        );
        assert_eq!(
            store
                .outbox_push("cl-a", "text", "{}", test_util::at(9, 0))
                .unwrap(),
            4
        );
        let broken: i64 = store
            .conn
            .query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(broken, 0);

        // 이제 브리지 역할을 받는다. 예전 두 역할 말고는 여전히 받지 않는다.
        store
            .create_bridge_client("cl-b", "카카오톡", "kakao", "h-b", test_util::at(9, 1))
            .unwrap();
        assert_eq!(
            store
                .outbox_push("cl-b", "send", "{}", test_util::at(9, 2))
                .unwrap(),
            1
        );
        assert!(
            store
                .create_client("cl-x", "이상한", "robot", "h-x", test_util::at(9, 3))
                .is_err()
        );
        // 취소하면 그 클라이언트의 상자만 지워진다(외래 키가 막지 않는다).
        store.revoke_client("cl-b", test_util::at(9, 4)).unwrap();
        assert!(store.outbox_after("cl-b", 0, 10).unwrap().is_empty());
        assert_eq!(store.outbox_after("cl-a", 0, 10).unwrap().len(), 4);
        // 임시 표는 남지 않는다.
        let leftover: i64 = store
            .conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_temp_master WHERE name = 'app_outbox_keep'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(leftover, 0);
    }

    /// 운영 저장소의 백업 사본에 새 마이그레이션을 적용해 본다(수동 점검용). 환경 변수 `LUCIA_STORE_COPY`에 사본의
    /// 경로를 준다. 운영 저장소는 열지 않는다. 사본을 읽기 전용으로 먼저 세고, 열어서(마이그레이션) 다시 센다.
    #[test]
    #[ignore = "운영 백업 사본이 필요하다: LUCIA_STORE_COPY=<사본 경로>"]
    fn migration_applies_to_a_copy_of_the_production_backup() {
        let path = std::env::var("LUCIA_STORE_COPY").expect("LUCIA_STORE_COPY");
        let count = |conn: &Connection, table: &str| -> i64 {
            conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
                .unwrap()
        };
        let (version, clients, outbox) = {
            let raw =
                Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                    .unwrap();
            let v: u32 = raw
                .query_row("PRAGMA user_version", [], |r| r.get(0))
                .unwrap();
            (v, count(&raw, "clients"), count(&raw, "app_outbox"))
        };
        eprintln!("before: user_version={version} clients={clients} app_outbox={outbox}");
        let store = Store::open(&path).unwrap();
        let after = (
            store.schema_version().unwrap(),
            count(&store.conn, "clients"),
            count(&store.conn, "app_outbox"),
        );
        let broken: i64 = store
            .conn
            .query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| {
                r.get(0)
            })
            .unwrap();
        eprintln!(
            "after: user_version={} clients={} app_outbox={} foreign_key_check_rows={broken}",
            after.0, after.1, after.2
        );
        assert_eq!(after, (MIGRATIONS.len() as u32, clients, outbox));
        assert_eq!(broken, 0);
        assert_eq!(store.clients().unwrap().len() as i64, clients);
    }
}
