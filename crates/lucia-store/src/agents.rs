//! 에이전트 등록부(멀티 에이전트 계획서 4.2, 결정 0077). `lucia` 줄은 주 에이전트이고 마이그레이션이 넣는다.
//!
//! 저장소는 CHECK·유일성·개수·예약만 지킨다. 글자 수·id 꼴·값 목록 같은 검증은 데몬이 한다.

use chrono::{DateTime, Utc};
use rusqlite::{OptionalExtension as _, params};

use crate::{Result, Store, StoreError, parse_opt_ts, parse_ts, ts};

/// 주 에이전트의 id. 지우거나 서열을 바꿀 수 없다.
pub const MAIN_AGENT: &str = "lucia";

/// 지우지 않은 에이전트의 상한(`lucia` 빼고). [제안]
pub const MAX_AGENTS: usize = 12;

/// 소개서(계획서 4.5). 빠진 칸은 빈 글로 읽는다.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct AgentIntro {
    pub one_line: String,
    pub specialty: String,
    pub strengths: String,
    pub weaknesses: String,
    pub brief_hints: String,
}

/// 등록부의 한 줄. 값 목록(서열·인증·격리·상태 등)은 칸 설명대로이고 저장소는 CHECK로만 막는다.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct AgentRow {
    pub id: String,
    /// 보이는 이름(`lucia` 줄은 빈 글: 프로필 설정을 쓴다).
    pub name: String,
    /// main | superior | subordinate
    pub rank: String,
    pub intro: AgentIntro,
    pub harness: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    /// subscription | key
    pub auth: String,
    /// own | shared
    pub isolation: String,
    pub memory_mib: Option<i64>,
    /// 연 도구 갈래 이름. 보고·진행은 늘 열린다.
    pub tools: Vec<String>,
    pub max_grade: String,
    /// ask | allow | block
    pub data_boundary: String,
    pub room_budget_usd: Option<f64>,
    pub run_timeout_secs: Option<i64>,
    pub daily_budget_usd: Option<f64>,
    /// 프로필 그림(JSON 글). `lucia` 줄은 비운다.
    pub avatar: Option<String>,
    /// on | off | attention
    pub status: String,
    pub status_reason: String,
    pub harness_version: Option<String>,
    /// 자기 샌드박스 이름(만들었으면).
    pub sandbox: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub deleted_at: Option<DateTime<Utc>>,
}

#[derive(Debug, thiserror::Error)]
pub enum AgentError {
    /// `lucia`를 새로 만들려 했다.
    #[error("lucia는 예약된 id다")]
    Reserved,
    /// 같은 id가 있다(지운 것 포함: id는 다시 쓰지 않는다).
    #[error("이미 쓴 id다")]
    Exists,
    /// 지우지 않은 다른 에이전트가 같은 이름을 쓴다.
    #[error("이미 쓰는 이름이다")]
    NameTaken,
    #[error("에이전트가 {MAX_AGENTS}명이라 더 만들 수 없다")]
    TooMany,
    /// 없거나 지운 에이전트.
    #[error("그런 에이전트가 없다")]
    NotFound,
    /// 주 에이전트를 지우거나 서열을 바꾸려 했다(주 서열을 다른 에이전트에게 주는 것도 같다).
    #[error("주 에이전트(lucia)는 지우거나 서열을 바꿀 수 없다")]
    Main,
    #[error("SQLite: {0}")]
    Db(#[from] rusqlite::Error),
}

const COLUMNS: &str = "id, name, rank, intro, harness, model, effort, auth, isolation, memory_mib, tools, max_grade, data_boundary, room_budget_usd, run_timeout_secs, daily_budget_usd, avatar, status, status_reason, harness_version, sandbox, created_at, updated_at, deleted_at";

fn from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Result<AgentRow>> {
    let intro: String = r.get(3)?;
    let tools: String = r.get(10)?;
    let created: String = r.get(21)?;
    let updated: String = r.get(22)?;
    let deleted: Option<String> = r.get(23)?;
    let id: String = r.get(0)?;
    let name: String = r.get(1)?;
    let rank: String = r.get(2)?;
    let harness: String = r.get(4)?;
    let model: Option<String> = r.get(5)?;
    let effort: Option<String> = r.get(6)?;
    let auth: String = r.get(7)?;
    let isolation: String = r.get(8)?;
    let memory_mib: Option<i64> = r.get(9)?;
    let max_grade: String = r.get(11)?;
    let data_boundary: String = r.get(12)?;
    let room_budget_usd: Option<f64> = r.get(13)?;
    let run_timeout_secs: Option<i64> = r.get(14)?;
    let daily_budget_usd: Option<f64> = r.get(15)?;
    let avatar: Option<String> = r.get(16)?;
    let status: String = r.get(17)?;
    let status_reason: String = r.get(18)?;
    let harness_version: Option<String> = r.get(19)?;
    let sandbox: Option<String> = r.get(20)?;
    Ok((|| {
        Ok(AgentRow {
            intro: serde_json::from_str(&intro)
                .map_err(|e| StoreError::Corrupt(format!("에이전트 {id} 소개서: {e}")))?,
            tools: serde_json::from_str(&tools)
                .map_err(|e| StoreError::Corrupt(format!("에이전트 {id} 도구: {e}")))?,
            created_at: parse_ts(&created)?,
            updated_at: parse_ts(&updated)?,
            deleted_at: parse_opt_ts(deleted)?,
            id,
            name,
            rank,
            harness,
            model,
            effort,
            auth,
            isolation,
            memory_mib,
            max_grade,
            data_boundary,
            room_budget_usd,
            run_timeout_secs,
            daily_budget_usd,
            avatar,
            status,
            status_reason,
            harness_version,
            sandbox,
        })
    })())
}

/// 값 JSON. 직렬화는 문자열 칸뿐이라 실패하지 않는다.
fn json<T: serde::Serialize>(value: &T) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "null".into())
}

impl Store {
    /// 지우지 않은 에이전트. lucia가 먼저, 그다음 만든 순서(같으면 id 순).
    pub fn agents(&self) -> Result<Vec<AgentRow>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM agents WHERE deleted_at IS NULL
             ORDER BY (id <> ?1), created_at, id"
        ))?;
        let rows = stmt.query_map([MAIN_AGENT], from_row)?;
        rows.map(|r| r?).collect()
    }

    /// 에이전트 하나. 지운 것도 돌려준다(기록에 이름을 보이려고): `deleted_at`을 본다.
    pub fn agent(&self, id: &str) -> Result<Option<AgentRow>> {
        self.conn
            .query_row(
                &format!("SELECT {COLUMNS} FROM agents WHERE id = ?1"),
                [id],
                from_row,
            )
            .optional()?
            .transpose()
    }

    /// 새 에이전트를 넣는다. `deleted_at`은 무시하고 비운다.
    /// 예약(lucia)·id 중복(지운 것 포함)·이름 겹침·개수 상한을 한 트랜잭션에서 본다.
    pub fn insert_agent(&self, a: &AgentRow) -> std::result::Result<(), AgentError> {
        if a.id == MAIN_AGENT {
            return Err(AgentError::Reserved);
        }
        if a.rank == "main" {
            return Err(AgentError::Main);
        }
        let tx = self.conn.unchecked_transaction()?;
        let exists: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM agents WHERE id = ?1)",
            [&a.id],
            |r| r.get(0),
        )?;
        if exists {
            return Err(AgentError::Exists);
        }
        if name_taken(&tx, &a.id, &a.name)? {
            return Err(AgentError::NameTaken);
        }
        let live: i64 = tx.query_row(
            "SELECT COUNT(*) FROM agents WHERE deleted_at IS NULL AND id <> ?1",
            [MAIN_AGENT],
            |r| r.get(0),
        )?;
        if live as usize >= MAX_AGENTS {
            return Err(AgentError::TooMany);
        }
        tx.execute(
            &format!(
                "INSERT INTO agents ({COLUMNS})
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18,
                         ?19, ?20, ?21, ?22, ?23, NULL)"
            ),
            params![
                a.id,
                a.name,
                a.rank,
                json(&a.intro),
                a.harness,
                a.model,
                a.effort,
                a.auth,
                a.isolation,
                a.memory_mib,
                json(&a.tools),
                a.max_grade,
                a.data_boundary,
                a.room_budget_usd,
                a.run_timeout_secs,
                a.daily_budget_usd,
                a.avatar,
                a.status,
                a.status_reason,
                a.harness_version,
                a.sandbox,
                ts(a.created_at),
                ts(a.updated_at),
            ],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// 고칠 수 있는 칸을 모두 쓴다(`id`·`created_at`·`deleted_at`은 그대로). `updated_at`은 `now`.
    /// lucia의 서열은 main 그대로여야 하고, 다른 에이전트를 main으로 올릴 수 없다(`Main`).
    /// 없거나 지운 에이전트면 `NotFound`, 다른 에이전트가 쓰는 이름이면 `NameTaken`.
    pub fn update_agent(
        &self,
        a: &AgentRow,
        now: DateTime<Utc>,
    ) -> std::result::Result<(), AgentError> {
        if (a.id == MAIN_AGENT) != (a.rank == "main") {
            return Err(AgentError::Main);
        }
        let tx = self.conn.unchecked_transaction()?;
        let live: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM agents WHERE id = ?1 AND deleted_at IS NULL)",
            [&a.id],
            |r| r.get(0),
        )?;
        if !live {
            return Err(AgentError::NotFound);
        }
        if name_taken(&tx, &a.id, &a.name)? {
            return Err(AgentError::NameTaken);
        }
        tx.execute(
            "UPDATE agents SET name = ?2, rank = ?3, intro = ?4, harness = ?5, model = ?6, effort = ?7,
                    auth = ?8, isolation = ?9, memory_mib = ?10, tools = ?11, max_grade = ?12,
                    data_boundary = ?13, room_budget_usd = ?14, run_timeout_secs = ?15,
                    daily_budget_usd = ?16, avatar = ?17, status = ?18, status_reason = ?19,
                    harness_version = ?20, sandbox = ?21, updated_at = ?22
             WHERE id = ?1",
            params![
                a.id,
                a.name,
                a.rank,
                json(&a.intro),
                a.harness,
                a.model,
                a.effort,
                a.auth,
                a.isolation,
                a.memory_mib,
                json(&a.tools),
                a.max_grade,
                a.data_boundary,
                a.room_budget_usd,
                a.run_timeout_secs,
                a.daily_budget_usd,
                a.avatar,
                a.status,
                a.status_reason,
                a.harness_version,
                a.sandbox,
                ts(now),
            ],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// 상태(on | off | attention)와 까닭을 적는다. 지웠거나 없으면 `false`.
    pub fn set_agent_status(
        &self,
        id: &str,
        status: &str,
        reason: &str,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE agents SET status = ?2, status_reason = ?3, updated_at = ?4
             WHERE id = ?1 AND deleted_at IS NULL",
            params![id, status, reason, ts(now)],
        )? > 0)
    }

    /// 프로필 그림(JSON 글)을 바꾼다. `None`이면 비운다.
    pub fn set_agent_avatar(
        &self,
        id: &str,
        avatar: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        self.set_agent_column(id, "avatar", avatar, now)
    }

    /// 하네스 버전(점검이 읽은 값)을 적는다.
    pub fn set_agent_harness_version(
        &self,
        id: &str,
        version: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        self.set_agent_column(id, "harness_version", version, now)
    }

    /// 자기 샌드박스 이름을 적는다(만들었으면). `None`이면 비운다.
    pub fn set_agent_sandbox(
        &self,
        id: &str,
        sandbox: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        self.set_agent_column(id, "sandbox", sandbox, now)
    }

    fn set_agent_column(
        &self,
        id: &str,
        column: &str,
        value: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        // column은 위 호출부의 상수만 온다.
        Ok(self.conn.execute(
            &format!(
                "UPDATE agents SET {column} = ?2, updated_at = ?3 WHERE id = ?1 AND deleted_at IS NULL"
            ),
            params![id, value, ts(now)],
        )? > 0)
    }

    /// 소프트 지우기: `deleted_at`을 적고 상태를 끈다. 방·원장 기록은 남는다.
    /// lucia면 `Main`, 없거나 이미 지웠으면 `NotFound`.
    pub fn delete_agent(
        &self,
        id: &str,
        now: DateTime<Utc>,
    ) -> std::result::Result<(), AgentError> {
        if id == MAIN_AGENT {
            return Err(AgentError::Main);
        }
        let n = self.conn.execute(
            "UPDATE agents SET deleted_at = ?2, updated_at = ?2, status = 'off'
             WHERE id = ?1 AND deleted_at IS NULL",
            params![id, ts(now)],
        )?;
        if n == 0 {
            return Err(AgentError::NotFound);
        }
        Ok(())
    }

    /// 원장 줄(실행)의 에이전트를 적는다. 없는 실행이면 `false`.
    pub fn set_ledger_agent(&self, run_id: &str, agent: &str) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE ledger SET agent = ?2 WHERE run_id = ?1",
            params![run_id, agent],
        )? > 0)
    }

    /// 세션의 에이전트를 적는다. 없는 세션이면 `false`.
    pub fn set_session_agent(&self, session_id: &str, agent: &str) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE sessions SET agent = ?2 WHERE id = ?1",
            params![session_id, agent],
        )? > 0)
    }

    /// `since` 이후 시작한 이 에이전트의 실행 비용 합(USD). 하루 예산을 셀 때 쓴다.
    pub fn agent_spend_since(&self, agent: &str, since: DateTime<Utc>) -> Result<f64> {
        Ok(self.conn.query_row(
            "SELECT COALESCE(SUM(cost_usd), 0) FROM ledger WHERE agent = ?1 AND started_at >= ?2",
            params![agent, ts(since)],
            |r| r.get(0),
        )?)
    }
}

/// 지우지 않은 다른 에이전트가 이 이름을 쓰는가(빈 이름은 겹침이 아니다).
fn name_taken(tx: &rusqlite::Connection, id: &str, name: &str) -> rusqlite::Result<bool> {
    if name.is_empty() {
        return Ok(false);
    }
    tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM agents WHERE name = ?1 AND id <> ?2 AND deleted_at IS NULL)",
        params![name, id],
        |r| r.get(0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::at;

    fn agent(id: &str, name: &str, hour: u32) -> AgentRow {
        AgentRow {
            id: id.into(),
            name: name.into(),
            rank: "subordinate".into(),
            intro: AgentIntro {
                one_line: "조사를 맡는다".into(),
                specialty: "자료 조사".into(),
                ..AgentIntro::default()
            },
            harness: "claude-code".into(),
            model: Some("sonnet".into()),
            effort: None,
            auth: "subscription".into(),
            isolation: "shared".into(),
            memory_mib: Some(2048),
            tools: vec!["memory_read".into(), "browser_read".into()],
            max_grade: "read".into(),
            data_boundary: "ask".into(),
            room_budget_usd: Some(1.5),
            run_timeout_secs: Some(600),
            daily_budget_usd: Some(5.0),
            avatar: None,
            status: "off".into(),
            status_reason: String::new(),
            harness_version: None,
            sandbox: None,
            created_at: at(hour, 0),
            updated_at: at(hour, 0),
            deleted_at: None,
        }
    }

    #[test]
    fn migration_seeds_only_the_main_agent() {
        let store = Store::open_in_memory().unwrap();
        let list = store.agents().unwrap();
        assert_eq!(list.len(), 1);
        let main = &list[0];
        assert_eq!((main.id.as_str(), main.rank.as_str()), (MAIN_AGENT, "main"));
        assert_eq!(main.name, "");
        assert_eq!(main.status, "on");
        assert!(main.tools.is_empty() && main.deleted_at.is_none());
        assert_eq!(main.intro, AgentIntro::default());
        assert_eq!(store.agent("lucia").unwrap().unwrap(), *main);
        assert!(store.agent("nobody").unwrap().is_none());
    }

    #[test]
    fn insert_roundtrips_and_orders_main_first() {
        let store = Store::open_in_memory().unwrap();
        store.insert_agent(&agent("zed", "제드", 10)).unwrap();
        store.insert_agent(&agent("abe", "에이브", 9)).unwrap();
        store.insert_agent(&agent("bob", "밥", 9)).unwrap();
        let ids: Vec<_> = store.agents().unwrap().into_iter().map(|a| a.id).collect();
        assert_eq!(ids, ["lucia", "abe", "bob", "zed"]);
        assert_eq!(
            store.agent("zed").unwrap().unwrap(),
            agent("zed", "제드", 10)
        );
    }

    #[test]
    fn insert_refuses_reserved_duplicate_name_and_main_rank() {
        let store = Store::open_in_memory().unwrap();
        assert!(matches!(
            store.insert_agent(&agent("lucia", "루시아", 9)),
            Err(AgentError::Reserved)
        ));
        let mut boss = agent("boss", "대장", 9);
        boss.rank = "main".into();
        assert!(matches!(store.insert_agent(&boss), Err(AgentError::Main)));

        store.insert_agent(&agent("abe", "에이브", 9)).unwrap();
        assert!(matches!(
            store.insert_agent(&agent("abe", "다른 이름", 9)),
            Err(AgentError::Exists)
        ));
        assert!(matches!(
            store.insert_agent(&agent("bob", "에이브", 9)),
            Err(AgentError::NameTaken)
        ));

        // 지운 id는 다시 쓰지 못하지만, 지운 에이전트의 이름은 다시 쓴다.
        store.delete_agent("abe", at(11, 0)).unwrap();
        assert!(matches!(
            store.insert_agent(&agent("abe", "새 이름", 12)),
            Err(AgentError::Exists)
        ));
        store.insert_agent(&agent("bob", "에이브", 12)).unwrap();
    }

    #[test]
    fn insert_stops_at_the_limit_and_deleting_frees_a_slot() {
        let store = Store::open_in_memory().unwrap();
        for i in 0..MAX_AGENTS {
            store
                .insert_agent(&agent(&format!("ag-{i:02}"), &format!("이름{i}"), 9))
                .unwrap();
        }
        assert!(matches!(
            store.insert_agent(&agent("extra", "하나 더", 9)),
            Err(AgentError::TooMany)
        ));
        assert_eq!(store.agents().unwrap().len(), MAX_AGENTS + 1);
        store.delete_agent("ag-03", at(10, 0)).unwrap();
        store.insert_agent(&agent("extra", "하나 더", 11)).unwrap();
    }

    #[test]
    fn update_changes_fields_but_not_identity() {
        let store = Store::open_in_memory().unwrap();
        store.insert_agent(&agent("abe", "에이브", 9)).unwrap();
        store.insert_agent(&agent("bob", "밥", 9)).unwrap();
        let mut a = agent("abe", "에이브 2", 20);
        a.rank = "superior".into();
        a.tools = vec!["code_run".into()];
        a.model = None;
        a.daily_budget_usd = None;
        a.intro.weaknesses = "느리다".into();
        store.update_agent(&a, at(13, 30)).unwrap();
        let got = store.agent("abe").unwrap().unwrap();
        assert_eq!(
            (got.name.as_str(), got.rank.as_str()),
            ("에이브 2", "superior")
        );
        assert_eq!(got.tools, ["code_run"]);
        assert_eq!((got.model, got.daily_budget_usd), (None, None));
        assert_eq!(got.intro.weaknesses, "느리다");
        assert_eq!(got.created_at, at(9, 0), "만든 시각은 그대로");
        assert_eq!(got.updated_at, at(13, 30));

        // 자기 이름은 그대로 두어도 되지만 남의 이름은 안 된다.
        store
            .update_agent(&agent("abe", "에이브 2", 9), at(14, 0))
            .unwrap();
        assert!(matches!(
            store.update_agent(&agent("abe", "밥", 9), at(14, 0)),
            Err(AgentError::NameTaken)
        ));
        assert!(matches!(
            store.update_agent(&agent("ghost", "유령", 9), at(14, 0)),
            Err(AgentError::NotFound)
        ));
        store.delete_agent("bob", at(15, 0)).unwrap();
        assert!(matches!(
            store.update_agent(&agent("bob", "밥", 9), at(16, 0)),
            Err(AgentError::NotFound)
        ));
    }

    #[test]
    fn main_agent_cannot_be_deleted_or_demoted() {
        let store = Store::open_in_memory().unwrap();
        assert!(matches!(
            store.delete_agent("lucia", at(9, 0)),
            Err(AgentError::Main)
        ));
        let mut main = store.agent("lucia").unwrap().unwrap();
        main.rank = "superior".into();
        assert!(matches!(
            store.update_agent(&main, at(9, 0)),
            Err(AgentError::Main)
        ));
        // 다른 에이전트를 main으로 올릴 수도 없다.
        store.insert_agent(&agent("abe", "에이브", 9)).unwrap();
        let mut abe = agent("abe", "에이브", 9);
        abe.rank = "main".into();
        assert!(matches!(
            store.update_agent(&abe, at(9, 0)),
            Err(AgentError::Main)
        ));
        // 주 에이전트의 다른 칸은 고칠 수 있다.
        let mut main = store.agent("lucia").unwrap().unwrap();
        main.intro.one_line = "비서".into();
        store.update_agent(&main, at(9, 5)).unwrap();
        assert_eq!(
            store.agent("lucia").unwrap().unwrap().intro.one_line,
            "비서"
        );
    }

    #[test]
    fn soft_delete_hides_from_the_list_but_not_from_lookup() {
        let store = Store::open_in_memory().unwrap();
        let mut a = agent("abe", "에이브", 9);
        a.status = "on".into();
        store.insert_agent(&a).unwrap();
        store.delete_agent("abe", at(12, 0)).unwrap();
        let ids: Vec<_> = store.agents().unwrap().into_iter().map(|a| a.id).collect();
        assert_eq!(ids, ["lucia"]);
        let gone = store.agent("abe").unwrap().unwrap();
        assert_eq!(gone.deleted_at, Some(at(12, 0)));
        assert_eq!(gone.status, "off");
        assert_eq!(gone.name, "에이브");
        assert!(matches!(
            store.delete_agent("abe", at(13, 0)),
            Err(AgentError::NotFound)
        ));
        assert!(matches!(
            store.delete_agent("ghost", at(13, 0)),
            Err(AgentError::NotFound)
        ));
        // 지운 에이전트의 상태·그림은 더 고치지 않는다.
        assert!(!store.set_agent_status("abe", "on", "", at(14, 0)).unwrap());
        assert!(
            !store
                .set_agent_sandbox("abe", Some("x"), at(14, 0))
                .unwrap()
        );
    }

    #[test]
    fn single_column_setters() {
        let store = Store::open_in_memory().unwrap();
        store.insert_agent(&agent("abe", "에이브", 9)).unwrap();
        assert!(
            store
                .set_agent_status("abe", "attention", "로그인이 풀렸다", at(10, 0))
                .unwrap()
        );
        assert!(
            store
                .set_agent_avatar("abe", Some("{\"kind\":\"emoji\"}"), at(10, 1))
                .unwrap()
        );
        assert!(
            store
                .set_agent_harness_version("abe", Some("2.1.0"), at(10, 2))
                .unwrap()
        );
        assert!(
            store
                .set_agent_sandbox("abe", Some("lucia-agent-abe"), at(10, 3))
                .unwrap()
        );
        let a = store.agent("abe").unwrap().unwrap();
        assert_eq!(
            (a.status.as_str(), a.status_reason.as_str()),
            ("attention", "로그인이 풀렸다")
        );
        assert_eq!(a.avatar.as_deref(), Some("{\"kind\":\"emoji\"}"));
        assert_eq!(a.harness_version.as_deref(), Some("2.1.0"));
        assert_eq!(a.sandbox.as_deref(), Some("lucia-agent-abe"));
        assert_eq!(a.updated_at, at(10, 3));
        assert!(store.set_agent_avatar("abe", None, at(11, 0)).unwrap());
        assert!(store.set_agent_sandbox("abe", None, at(11, 0)).unwrap());
        let a = store.agent("abe").unwrap().unwrap();
        assert_eq!((a.avatar, a.sandbox), (None, None));
        assert!(
            !store
                .set_agent_status("ghost", "on", "", at(11, 0))
                .unwrap()
        );
        // 값 목록은 CHECK가 막는다.
        assert!(
            store
                .set_agent_status("abe", "dancing", "", at(11, 0))
                .is_err()
        );
    }

    #[test]
    fn character_revisions_are_split_per_agent() {
        let store = Store::open_in_memory().unwrap();
        store.insert_agent(&agent("abe", "에이브", 9)).unwrap();
        let main = store
            .add_character_revision("# 루시아\n", "처음", at(9, 0))
            .unwrap();
        let abe = store
            .add_character_revision_for("abe", "# 에이브\n", "처음", at(9, 5))
            .unwrap();
        let main2 = store
            .add_character_revision("# 루시아 2\n", "고침", at(9, 10))
            .unwrap();

        let lucia: Vec<_> = store
            .character_revisions(10)
            .unwrap()
            .into_iter()
            .map(|r| r.id)
            .collect();
        assert_eq!(lucia, [main2, main], "기존 함수는 lucia 것만 본다");
        let others = store.character_revisions_for("abe", 10).unwrap();
        assert_eq!(others.iter().map(|r| r.id).collect::<Vec<_>>(), [abe]);
        assert_eq!(others[0].content, "# 에이브\n");
        assert_eq!(store.character_revisions_for("lucia", 10).unwrap().len(), 2);

        assert!(store.character_revision(abe).unwrap().is_none());
        assert!(store.character_revision_for("abe", main).unwrap().is_none());
        assert_eq!(
            store
                .character_revision_for("abe", abe)
                .unwrap()
                .unwrap()
                .note,
            "처음"
        );
        assert_eq!(
            store.character_revision(main).unwrap().unwrap().content,
            "# 루시아\n"
        );
    }

    #[test]
    fn task_session_and_ledger_agents() {
        let mut store = Store::open_in_memory().unwrap();
        store.insert_agent(&agent("abe", "에이브", 9)).unwrap();

        store
            .create_task(
                &crate::NewTask {
                    id: "task-1",
                    title: "조사",
                    brief: "알아본다",
                    initiator: lucia_core::Initiator::Human,
                    source: "chat",
                    run_id: None,
                    cause: "",
                    tainted: false,
                },
                at(9, 0),
            )
            .unwrap();
        assert_eq!(store.task("task-1").unwrap().unwrap().agent, MAIN_AGENT);
        assert!(store.set_task_agent("task-1", "abe").unwrap());
        assert_eq!(store.task("task-1").unwrap().unwrap().agent, "abe");
        assert!(!store.set_task_agent("task-9", "abe").unwrap());

        store
            .start_session("sess-1", crate::SessionRole::Task, None, at(9, 0))
            .unwrap();
        assert!(store.set_session_agent("sess-1", "abe").unwrap());
        assert!(!store.set_session_agent("sess-9", "abe").unwrap());
        let agent_of = |table: &str, key: &str, id: &str| -> String {
            store
                .conn
                .query_row(
                    &format!("SELECT agent FROM {table} WHERE {key} = ?1"),
                    [id],
                    |r| r.get(0),
                )
                .unwrap()
        };
        assert_eq!(agent_of("sessions", "id", "sess-1"), "abe");

        for (run, hour, cost) in [("r-1", 8, 0.25), ("r-2", 10, 0.5), ("r-3", 11, 1.0)] {
            let mut rec = crate::RunRecord::without_model(
                run,
                "chat",
                "chat",
                at(hour, 0),
                at(hour, 1),
                "ok",
            );
            rec.cost_usd = cost;
            store.record_run(&rec).unwrap();
        }
        assert_eq!(agent_of("ledger", "run_id", "r-1"), MAIN_AGENT);
        assert!(store.set_ledger_agent("r-1", "abe").unwrap());
        assert!(store.set_ledger_agent("r-2", "abe").unwrap());
        assert!(!store.set_ledger_agent("r-9", "abe").unwrap());
        let spend = |agent: &str, h: u32| store.agent_spend_since(agent, at(h, 0)).unwrap();
        assert!((spend("abe", 0) - 0.75).abs() < 1e-9);
        assert!(
            (spend("abe", 9) - 0.5).abs() < 1e-9,
            "since 이전 실행은 세지 않는다"
        );
        assert!((spend("lucia", 0) - 1.0).abs() < 1e-9);
        assert_eq!(spend("nobody", 0), 0.0);
    }
}
