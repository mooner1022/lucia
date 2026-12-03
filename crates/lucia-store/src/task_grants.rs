//! 한 번에 묻기(결정 0078 A3 2절): 작업에만 허용한 것(`task_grants`). 판단은 데몬(`luciad::bounds_request`)이 하고,
//! 여기는 저장만 한다.

use chrono::{DateTime, Utc};
use rusqlite::{OptionalExtension as _, params};

use crate::{Result, Store, parse_ts, ts};

/// 작업에만 허용한 것의 종류: 위임하지 않은 사이트 읽기.
pub const TASK_GRANT_SITE: &str = "site";
/// 작업에만 허용한 것의 종류: 틀의 항목(묻기 → 하고 알림).
pub const TASK_GRANT_ITEM: &str = "item";

/// 작업에만 허용한 것 하나.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct TaskGrant {
    pub id: i64,
    pub task_id: String,
    /// [`TASK_GRANT_SITE`] | [`TASK_GRANT_ITEM`]
    pub kind: String,
    /// 호스트 또는 항목 id.
    pub key: String,
    pub granted_at: DateTime<Utc>,
    pub approval_id: Option<String>,
}

impl Store {
    /// 작업에만 허용한 것을 적는다. 이미 있으면 그대로 두고 `false`.
    pub fn add_task_grant(
        &self,
        task_id: &str,
        kind: &str,
        key: &str,
        approval_id: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        if kind != TASK_GRANT_SITE && kind != TASK_GRANT_ITEM {
            return Err(crate::StoreError::Invalid(format!(
                "작업에만 허용한 것의 종류가 아니다: {kind}"
            )));
        }
        let n = self.conn.execute(
            "INSERT OR IGNORE INTO task_grants (task_id, kind, key, granted_at, approval_id)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![task_id, kind, key, ts(now), approval_id],
        )?;
        Ok(n > 0)
    }

    /// 이 작업에 허용한 것(허용한 순서로).
    pub fn task_grants(&self, task_id: &str) -> Result<Vec<TaskGrant>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, task_id, kind, key, granted_at, approval_id FROM task_grants
             WHERE task_id = ?1 ORDER BY id",
        )?;
        let rows = stmt
            .query_map([task_id], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, Option<String>>(5)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter()
            .map(|(id, task_id, kind, key, at, approval_id)| {
                Ok(TaskGrant {
                    id,
                    task_id,
                    kind,
                    key,
                    granted_at: parse_ts(&at)?,
                    approval_id,
                })
            })
            .collect()
    }

    /// 이 작업에 `(kind, key)`를 허용했는가(정확히 같은 열쇠).
    pub fn task_granted(&self, task_id: &str, kind: &str, key: &str) -> Result<bool> {
        Ok(self
            .conn
            .query_row(
                "SELECT 1 FROM task_grants WHERE task_id = ?1 AND kind = ?2 AND key = ?3",
                params![task_id, kind, key],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    /// 이 작업이 묻기 꼬리표(`ask_cards`)에 이 도구로 카드를 청한 적이 있는가(답·만료와 상관없이). 한 번에 묻기를
    /// 작업 하나에 한 번만 받으려고 본다.
    pub fn asked_with_tool_in_scope(&self, scope: &str, tool: &str) -> Result<bool> {
        Ok(self
            .conn
            .query_row(
                "SELECT 1 FROM ask_cards WHERE scope = ?1 AND tool = ?2 LIMIT 1",
                params![scope, tool],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NewAskCard;
    use crate::test_util::at;

    #[test]
    fn grants_are_per_task_and_kind_and_key() {
        let s = Store::open_in_memory().unwrap();
        assert!(
            s.add_task_grant(
                "task-a",
                TASK_GRANT_SITE,
                "example.com",
                Some("ap1"),
                at(9, 0)
            )
            .unwrap()
        );
        assert!(
            !s.add_task_grant(
                "task-a",
                TASK_GRANT_SITE,
                "example.com",
                Some("ap1"),
                at(9, 1)
            )
            .unwrap(),
            "같은 것은 한 번만"
        );
        s.add_task_grant("task-a", TASK_GRANT_ITEM, "notes", Some("ap1"), at(9, 0))
            .unwrap();
        assert!(
            s.task_granted("task-a", TASK_GRANT_SITE, "example.com")
                .unwrap()
        );
        assert!(s.task_granted("task-a", TASK_GRANT_ITEM, "notes").unwrap());
        assert!(!s.task_granted("task-b", TASK_GRANT_ITEM, "notes").unwrap());
        assert!(
            !s.task_granted("task-a", TASK_GRANT_ITEM, "example.com")
                .unwrap()
        );
        let all = s.task_grants("task-a").unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].key, "example.com");
        assert_eq!(all[0].granted_at, at(9, 0));
        assert_eq!(all[1].approval_id.as_deref(), Some("ap1"));
        assert!(s.task_grants("task-b").unwrap().is_empty());
        assert!(
            s.add_task_grant("task-a", "other", "x", None, at(9, 0))
                .is_err(),
            "종류는 site·item만"
        );
    }

    #[test]
    fn asked_with_tool_looks_at_the_ask_tags() {
        let s = Store::open_in_memory().unwrap();
        assert!(
            !s.asked_with_tool_in_scope("task-a", "bounds_request")
                .unwrap()
        );
        s.add_ask_card(
            &NewAskCard {
                approval_id: "ap1",
                item: "notes",
                key: "bounds_request:task-a",
                tool: "bounds_request",
                scope: "task-a",
                run_id: Some("task-a-r1"),
                tainted: false,
                deferred: true,
            },
            at(9, 0),
        )
        .unwrap();
        assert!(
            s.asked_with_tool_in_scope("task-a", "bounds_request")
                .unwrap()
        );
        assert!(
            !s.asked_with_tool_in_scope("task-b", "bounds_request")
                .unwrap()
        );
        assert!(!s.asked_with_tool_in_scope("task-a", "site_egress").unwrap());
    }
}
