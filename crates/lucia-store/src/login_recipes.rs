//! 로그인 레시피(결정 0080 C2): 계정마다 사용자가 확인한 로그인 길. 단계의 꼴과 검증은 데몬이 안다
//! (`luciad::browser::recipe`). 여기는 JSON 글과 해시, 상태와 재생 기록만 둔다. 비밀은 없다.

use chrono::{DateTime, Utc};
use rusqlite::{OptionalExtension as _, params};

use crate::{Result, Store, StoreError, parse_opt_ts, parse_ts, ts};

/// 재생이 이만큼 이어 실패하면 "확인 필요"로 두고 재생하지 않는다 [제안].
pub const RECIPE_FAIL_LIMIT: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RecipeState {
    /// 사용자가 확인했고 쓴다.
    Approved,
    /// 재생이 이어 실패했다(사이트가 바뀌었다). 사람이 다시 써 보게 하거나 지울 때까지 재생하지 않는다.
    NeedsCheck,
}

impl RecipeState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Approved => "approved",
            Self::NeedsCheck => "needs_check",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RecipeSource {
    /// Lucia가 짜고 사용자가 카드로 확인했다.
    Lucia,
    /// 내장 사이트의 것(데몬이 넣는다. 확인한 것으로 친다).
    Builtin,
}

impl RecipeSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lucia => "lucia",
            Self::Builtin => "builtin",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LoginRecipe {
    pub account_id: String,
    /// 단계의 JSON.
    pub steps: String,
    pub hash: String,
    pub state: RecipeState,
    pub source: RecipeSource,
    pub approved_at: DateTime<Utc>,
    pub fail_count: u32,
    pub last_ok_at: Option<DateTime<Utc>>,
    pub last_fail_at: Option<DateTime<Utc>>,
    pub last_fail_note: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

const COLUMNS: &str = "account_id, steps, hash, state, source, approved_at, fail_count, last_ok_at, last_fail_at, last_fail_note, created_at, updated_at";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<LoginRecipe> {
    let bad = |i: usize, e: StoreError| {
        rusqlite::Error::FromSqlConversionFailure(
            i,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::other(e.to_string())),
        )
    };
    let state: String = r.get(3)?;
    let source: String = r.get(4)?;
    Ok(LoginRecipe {
        account_id: r.get(0)?,
        steps: r.get(1)?,
        hash: r.get(2)?,
        state: if state == "needs_check" {
            RecipeState::NeedsCheck
        } else {
            RecipeState::Approved
        },
        source: if source == "builtin" {
            RecipeSource::Builtin
        } else {
            RecipeSource::Lucia
        },
        approved_at: parse_ts(&r.get::<_, String>(5)?).map_err(|e| bad(5, e))?,
        fail_count: r.get(6)?,
        last_ok_at: parse_opt_ts(r.get(7)?).map_err(|e| bad(7, e))?,
        last_fail_at: parse_opt_ts(r.get(8)?).map_err(|e| bad(8, e))?,
        last_fail_note: r.get(9)?,
        created_at: parse_ts(&r.get::<_, String>(10)?).map_err(|e| bad(10, e))?,
        updated_at: parse_ts(&r.get::<_, String>(11)?).map_err(|e| bad(11, e))?,
    })
}

impl Store {
    pub fn login_recipe(&self, account: &str) -> Result<Option<LoginRecipe>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {COLUMNS} FROM login_recipes WHERE account_id = ?1"),
                [account],
                row,
            )
            .optional()?)
    }

    pub fn login_recipes(&self) -> Result<Vec<LoginRecipe>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM login_recipes ORDER BY account_id"
        ))?;
        let rows = stmt.query_map([], row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// 확인한 레시피를 둔다(있던 것은 바꾼다: 상태·실패 기록을 새로 시작한다). 계정이 있어야 한다.
    pub fn put_login_recipe(
        &self,
        account: &str,
        steps: &str,
        hash: &str,
        source: RecipeSource,
        now: DateTime<Utc>,
    ) -> Result<()> {
        if self.site_account(account)?.is_none() {
            return Err(StoreError::Invalid(format!("모르는 계정: {account}")));
        }
        self.conn.execute(
            "INSERT INTO login_recipes (account_id, steps, hash, state, source, approved_at, fail_count, last_ok_at, last_fail_at, last_fail_note, created_at, updated_at)
             VALUES (?1, ?2, ?3, 'approved', ?4, ?5, 0, NULL, NULL, '', ?5, ?5)
             ON CONFLICT(account_id) DO UPDATE SET steps = ?2, hash = ?3, state = 'approved', source = ?4, approved_at = ?5,
               fail_count = 0, last_fail_at = NULL, last_fail_note = '', updated_at = ?5",
            params![account, steps, hash, source.as_str(), ts(now)],
        )?;
        Ok(())
    }

    /// 재생이 로그인했다: 실패 수를 0으로.
    pub fn login_recipe_ok(&self, account: &str, now: DateTime<Utc>) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE login_recipes SET fail_count = 0, last_ok_at = ?2, updated_at = ?2 WHERE account_id = ?1",
            params![account, ts(now)],
        )? > 0)
    }

    /// 재생의 길이 깨졌다: 실패 수를 올리고 [`RECIPE_FAIL_LIMIT`]번 이어지면 "확인 필요"로. 바뀐 레시피(없으면 `None`).
    pub fn login_recipe_failed(
        &self,
        account: &str,
        note: &str,
        now: DateTime<Utc>,
    ) -> Result<Option<LoginRecipe>> {
        let note: String = note.chars().take(300).collect();
        self.conn.execute(
            "UPDATE login_recipes SET fail_count = fail_count + 1, last_fail_at = ?2, last_fail_note = ?3,
               state = CASE WHEN fail_count + 1 >= ?4 THEN 'needs_check' ELSE state END, updated_at = ?2
             WHERE account_id = ?1",
            params![account, ts(now), note, RECIPE_FAIL_LIMIT],
        )?;
        self.login_recipe(account)
    }

    /// "다시 써 보기": 확인 필요를 풀고 실패 수를 0으로.
    pub fn login_recipe_retry(&self, account: &str, now: DateTime<Utc>) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE login_recipes SET state = 'approved', fail_count = 0, updated_at = ?2 WHERE account_id = ?1",
            params![account, ts(now)],
        )? > 0)
    }

    pub fn delete_login_recipe(&self, account: &str) -> Result<bool> {
        Ok(self
            .conn
            .execute("DELETE FROM login_recipes WHERE account_id = ?1", [account])?
            > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NewSiteAccount;
    use crate::test_util::at;

    fn store() -> Store {
        let s = Store::open_in_memory().unwrap();
        s.ensure_site_account(
            &NewSiteAccount {
                id: "sso.example.com",
                site: "sso.example.com",
                login_url: Some("https://sso.example.com/login"),
                credential: "site-sso",
            },
            at(9, 0),
        )
        .unwrap();
        s
    }

    #[test]
    fn recipes_are_kept_per_account_and_go_with_it() {
        let s = store();
        assert!(s.login_recipe("sso.example.com").unwrap().is_none());
        assert!(
            s.put_login_recipe("nobody", "[]", "h", RecipeSource::Lucia, at(9, 1))
                .is_err(),
            "계정이 있어야 한다"
        );
        s.put_login_recipe(
            "sso.example.com",
            "[1]",
            "h1",
            RecipeSource::Lucia,
            at(9, 1),
        )
        .unwrap();
        let r = s.login_recipe("sso.example.com").unwrap().unwrap();
        assert_eq!((r.steps.as_str(), r.hash.as_str()), ("[1]", "h1"));
        assert_eq!(
            (r.state, r.source, r.fail_count),
            (RecipeState::Approved, RecipeSource::Lucia, 0)
        );
        assert_eq!(r.approved_at, at(9, 1));
        // 한 번 실패, 성공하면 0, 두 번 이어 실패하면 확인 필요.
        let r = s
            .login_recipe_failed("sso.example.com", "누를 단추가 없다", at(9, 2))
            .unwrap()
            .unwrap();
        assert_eq!((r.fail_count, r.state), (1, RecipeState::Approved));
        assert!(s.login_recipe_ok("sso.example.com", at(9, 3)).unwrap());
        let r = s.login_recipe("sso.example.com").unwrap().unwrap();
        assert_eq!((r.fail_count, r.last_ok_at), (0, Some(at(9, 3))));
        s.login_recipe_failed("sso.example.com", "a", at(9, 4))
            .unwrap();
        let r = s
            .login_recipe_failed("sso.example.com", "b", at(9, 5))
            .unwrap()
            .unwrap();
        assert_eq!((r.fail_count, r.state), (2, RecipeState::NeedsCheck));
        assert_eq!(r.last_fail_note, "b");
        assert!(s.login_recipe_retry("sso.example.com", at(9, 6)).unwrap());
        let r = s.login_recipe("sso.example.com").unwrap().unwrap();
        assert_eq!((r.fail_count, r.state), (0, RecipeState::Approved));
        // 바꾸면 새로 시작한다.
        s.login_recipe_failed("sso.example.com", "a", at(9, 7))
            .unwrap();
        s.put_login_recipe(
            "sso.example.com",
            "[2]",
            "h2",
            RecipeSource::Lucia,
            at(9, 8),
        )
        .unwrap();
        let r = s.login_recipe("sso.example.com").unwrap().unwrap();
        assert_eq!(
            (r.hash.as_str(), r.fail_count, r.last_fail_note.as_str()),
            ("h2", 0, "")
        );
        assert_eq!(s.login_recipes().unwrap().len(), 1);
        // 계정을 지우면 함께 지운다.
        s.delete_site_account("sso.example.com").unwrap();
        assert!(s.login_recipe("sso.example.com").unwrap().is_none());
        assert!(!s.delete_login_recipe("sso.example.com").unwrap());
    }
}
