//! 로그인 계정과 로그인 영역(결정 0080).
//!
//! - **계정**: 어느 사이트의 누구인가. 저장한 아이디, 자격 증명 이름, 로그인 영역, 세션 상태를 가진다.
//!   비밀번호는 여기 없다(호스트의 자격 증명 파일).
//! - **로그인 영역**: 그 계정의 로그인에 관여하는 호스트의 묶음. 로그인 호스트와 **같은 등록 도메인**의
//!   호스트는 적지 않아도 영역이고, 다른 등록 도메인의 호스트는 사용자가 확인한 것만 든다(`realm` 칸).
//! - 등록 도메인은 공용 접미사 목록으로 가린다(`psl` 크레이트가 목록을 바이너리에 넣는다).
//!
//! 여기는 저장과 판단만 한다. 누가 영역을 넓힐 수 있는지는 데몬이 정한다(사람의 카드나 관리 화면).

use chrono::{DateTime, Utc};
use rusqlite::{OptionalExtension as _, params};

use crate::{Result, Store, StoreError, parse_opt_ts, parse_ts, ts};

/// 계정 하나가 확인해 둘 수 있는 영역 호스트 수 [제안].
pub const MAX_REALM_HOSTS: usize = 20;
/// 이름표 길이.
pub const LABEL_MAX: usize = 40;

/// 세션 상태.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionState {
    /// 아직 모른다(로그인한 적이 없거나 확인하지 못했다).
    Unknown,
    /// 로그인됨.
    Ok,
    /// 풀렸다(다시 로그인해야 한다).
    Expired,
    /// 사람이 풀어야 하는 단계에서 멈췄다.
    NeedsHuman,
}

impl SessionState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Ok => "ok",
            Self::Expired => "expired",
            Self::NeedsHuman => "needs_human",
        }
    }

    fn parse(s: &str) -> Self {
        match s {
            "ok" => Self::Ok,
            "expired" => Self::Expired,
            "needs_human" => Self::NeedsHuman,
            _ => Self::Unknown,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SiteAccount {
    pub id: String,
    pub site: String,
    pub label: String,
    pub login_url: Option<String>,
    pub username: Option<String>,
    pub credential: String,
    /// 사용자가 확인한 영역 호스트.
    pub realm: Vec<String>,
    pub marker_cookie: Option<String>,
    pub state: SessionState,
    pub state_note: String,
    pub state_at: Option<DateTime<Utc>>,
    pub last_login_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// 이 계정이 로그인할 때 쓰는 그 회사 계정의 ID(결정 0080 C4, "카카오로 로그인"). 없으면 지금대로.
    pub via: Option<String>,
}

#[derive(Debug, Clone)]
pub struct NewSiteAccount<'a> {
    pub id: &'a str,
    pub site: &'a str,
    pub login_url: Option<&'a str>,
    pub credential: &'a str,
}

/// 호스트의 등록 도메인(공용 접미사 바로 아래 이름, 예: `lms.example.ac.kr` → `example.ac.kr`).
/// 호스트가 공용 접미사 그 자체이거나(`ac.kr`, `github.io`) IP 주소·점 없는 이름이면 없다.
pub fn registrable_domain(host: &str) -> Option<String> {
    let h = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if h.is_empty()
        || !h.contains('.')
        || h.parse::<std::net::IpAddr>().is_ok()
        || h.starts_with('.')
        || h.contains("..")
    {
        return None;
    }
    psl::domain_str(&h).map(str::to_owned)
}

/// 두 호스트가 같은 등록 도메인인가.
pub fn same_site(a: &str, b: &str) -> bool {
    match (registrable_domain(a), registrable_domain(b)) {
        (Some(x), Some(y)) => x == y,
        _ => false,
    }
}

fn clean_host(host: &str) -> std::result::Result<String, String> {
    crate::site_grants::valid_host(host)
}

const COLUMNS: &str = "id, site, label, login_url, username, credential, realm, marker_cookie, state, state_note, state_at, last_login_at, created_at, updated_at, via";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<SiteAccount> {
    let bad = |i: usize, e: StoreError| {
        rusqlite::Error::FromSqlConversionFailure(
            i,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::other(e.to_string())),
        )
    };
    let realm: String = r.get(6)?;
    let state: String = r.get(8)?;
    Ok(SiteAccount {
        id: r.get(0)?,
        site: r.get(1)?,
        label: r.get(2)?,
        login_url: r.get(3)?,
        username: r.get(4)?,
        credential: r.get(5)?,
        realm: serde_json::from_str(&realm).unwrap_or_default(),
        marker_cookie: r.get(7)?,
        state: SessionState::parse(&state),
        state_note: r.get(9)?,
        state_at: parse_opt_ts(r.get(10)?).map_err(|e| bad(10, e))?,
        last_login_at: parse_opt_ts(r.get(11)?).map_err(|e| bad(11, e))?,
        created_at: parse_ts(&r.get::<_, String>(12)?).map_err(|e| bad(12, e))?,
        updated_at: parse_ts(&r.get::<_, String>(13)?).map_err(|e| bad(13, e))?,
        via: r.get(14)?,
    })
}

impl Store {
    pub fn site_accounts(&self) -> Result<Vec<SiteAccount>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM site_accounts ORDER BY site, id"
        ))?;
        let rows = stmt.query_map([], row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn site_account(&self, id: &str) -> Result<Option<SiteAccount>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {COLUMNS} FROM site_accounts WHERE id = ?1"),
                [id],
                row,
            )
            .optional()?)
    }

    /// 계정을 둔다. 이미 있으면 로그인 페이지 주소만 바꾼다(준 때만). 새로 만들었으면 `true`.
    pub fn ensure_site_account(&self, a: &NewSiteAccount<'_>, now: DateTime<Utc>) -> Result<bool> {
        let made = self.conn.execute(
            "INSERT OR IGNORE INTO site_accounts (id, site, login_url, credential, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
            params![a.id, a.site, a.login_url, a.credential, ts(now)],
        )? > 0;
        if !made && let Some(url) = a.login_url {
            self.conn.execute(
                "UPDATE site_accounts SET login_url = ?2, updated_at = ?3 WHERE id = ?1 AND login_url IS NOT ?2",
                params![a.id, url, ts(now)],
            )?;
        }
        Ok(made)
    }

    /// 저장한 아이디를 적거나(로그인을 저장했다) 지운다(잊었다).
    pub fn set_site_account_username(
        &self,
        id: &str,
        username: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE site_accounts SET username = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, username, ts(now)],
        )? > 0)
    }

    pub fn set_site_account_label(
        &self,
        id: &str,
        label: &str,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let label = label.trim();
        if label.chars().count() > LABEL_MAX || label.contains(['\n', '\r']) {
            return Err(StoreError::Invalid(format!(
                "이름표는 한 줄, {LABEL_MAX}자까지다"
            )));
        }
        Ok(self.conn.execute(
            "UPDATE site_accounts SET label = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, label, ts(now)],
        )? > 0)
    }

    /// 영역에 호스트를 더한다(사용자가 확인한 것). 이미 있으면 `false`.
    pub fn add_site_account_host(&self, id: &str, host: &str, now: DateTime<Utc>) -> Result<bool> {
        let host = clean_host(host).map_err(StoreError::Invalid)?;
        let Some(account) = self.site_account(id)? else {
            return Err(StoreError::Invalid(format!("모르는 계정: {id}")));
        };
        if account.realm.contains(&host) {
            return Ok(false);
        }
        if account.realm.len() >= MAX_REALM_HOSTS {
            return Err(StoreError::Invalid(format!(
                "영역의 호스트는 {MAX_REALM_HOSTS}개까지다"
            )));
        }
        let mut realm = account.realm;
        realm.push(host);
        realm.sort();
        self.write_realm(id, &realm, now)?;
        Ok(true)
    }

    /// 영역에서 호스트를 뺀다. 없었으면 `false`.
    pub fn remove_site_account_host(
        &self,
        id: &str,
        host: &str,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
        let Some(account) = self.site_account(id)? else {
            return Ok(false);
        };
        let realm: Vec<String> = account
            .realm
            .iter()
            .filter(|h| **h != host)
            .cloned()
            .collect();
        if realm.len() == account.realm.len() {
            return Ok(false);
        }
        self.write_realm(id, &realm, now)?;
        Ok(true)
    }

    fn write_realm(&self, id: &str, realm: &[String], now: DateTime<Utc>) -> Result<()> {
        self.conn.execute(
            "UPDATE site_accounts SET realm = ?2, updated_at = ?3 WHERE id = ?1",
            params![
                id,
                serde_json::to_string(realm).unwrap_or_else(|_| "[]".into()),
                ts(now)
            ],
        )?;
        Ok(())
    }

    /// 세션 상태를 적는다. `logged_in`이면 마지막 로그인 때도 적는다.
    pub fn set_site_account_state(
        &self,
        id: &str,
        state: SessionState,
        note: &str,
        logged_in: bool,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE site_accounts SET state = ?2, state_note = ?3, state_at = ?4, last_login_at = CASE WHEN ?5 THEN ?4 ELSE last_login_at END, updated_at = ?4 WHERE id = ?1",
            params![id, state.as_str(), note, ts(now), logged_in],
        )? > 0)
    }

    /// "로그인됨" 표지(쿠키 이름)를 적거나 지운다.
    pub fn set_site_account_marker(
        &self,
        id: &str,
        cookie: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        Ok(self.conn.execute(
            "UPDATE site_accounts SET marker_cookie = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, cookie, ts(now)],
        )? > 0)
    }

    pub fn delete_site_account(&self, id: &str) -> Result<bool> {
        Ok(self
            .conn
            .execute("DELETE FROM site_accounts WHERE id = ?1", [id])?
            > 0)
    }
}

/// 2단계 수단(결정 0080, C2-나): 코드 단계에서 차례로 해 볼 수단과 메일 수단의 발신자. 카드(사람이 넣는 코드)는
/// 목록에 없고 늘 맨 끝에 있는 것으로 친다. TOTP 비밀은 여기 없다(따로 둔 자격 증명).
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize)]
pub struct AccountFactors {
    /// `totp`·`mail`, 해 볼 차례대로.
    pub factors: Vec<String>,
    /// 메일 수단의 발신자(주소나 `@도메인`). 비어 있을 수 있다.
    pub mail_sender: String,
}

/// 수단의 이름.
pub const FACTOR_NAMES: [&str; 2] = ["totp", "mail"];
/// 발신자 글의 길이.
pub const MAIL_SENDER_MAX: usize = 200;

impl Store {
    /// 계정의 2단계 수단. 계정이 없으면 `None`.
    pub fn site_account_factors(&self, id: &str) -> Result<Option<AccountFactors>> {
        let row: Option<(String, String)> = self
            .conn
            .query_row(
                "SELECT factors, mail_sender FROM site_accounts WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        Ok(row.map(|(factors, mail_sender)| AccountFactors {
            // 모르는 이름은 버린다(다음 판이 수단을 더했다가 되돌린 때).
            factors: serde_json::from_str::<Vec<String>>(&factors)
                .unwrap_or_default()
                .into_iter()
                .filter(|f| FACTOR_NAMES.contains(&f.as_str()))
                .collect(),
            mail_sender,
        }))
    }

    /// 계정의 2단계 수단을 적는다. 수단은 `totp`·`mail`만, 겹치지 않게. 계정이 없으면 `false`.
    pub fn set_site_account_factors(
        &self,
        id: &str,
        factors: &[&str],
        mail_sender: &str,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let mut seen: Vec<&str> = Vec::new();
        for f in factors {
            if !FACTOR_NAMES.contains(f) || seen.contains(f) {
                return Err(StoreError::Invalid(format!(
                    "모르는 수단이거나 겹친다: {f}"
                )));
            }
            seen.push(f);
        }
        let sender = mail_sender.trim();
        if sender.chars().count() > MAIL_SENDER_MAX || sender.contains(['\n', '\r']) {
            return Err(StoreError::Invalid(format!(
                "발신자는 한 줄, {MAIL_SENDER_MAX}자까지다"
            )));
        }
        Ok(self.conn.execute(
            "UPDATE site_accounts SET factors = ?2, mail_sender = ?3, updated_at = ?4 WHERE id = ?1",
            params![
                id,
                serde_json::to_string(&seen).unwrap_or_else(|_| "[]".into()),
                sender,
                ts(now)
            ],
        )? > 0)
    }
}

impl Store {
    /// 로그인 수단을 정한다(결정 0080 C4): `via`가 있으면 그 회사 계정으로 로그인한다. `None`이면 지금대로.
    /// 자기 자신, 없는 계정, `via`가 또 `via`인 계정(사슬), 다른 계정이 이미 `via`로 쓰는 계정에 `via`를 다는
    /// 것(사슬)은 거절한다. 계정이 없으면 `false`.
    pub fn set_site_account_via(
        &self,
        id: &str,
        via: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        if self.site_account(id)?.is_none() {
            return Ok(false);
        }
        if let Some(via) = via {
            if via == id {
                return Err(StoreError::Invalid(
                    "자기 자신으로는 로그인할 수 없다".into(),
                ));
            }
            let Some(target) = self.site_account(via)? else {
                return Err(StoreError::Invalid(format!("모르는 계정: {via}")));
            };
            if target.via.is_some() {
                return Err(StoreError::Invalid(
                    "그 계정도 다른 계정으로 로그인한다(사슬은 두지 않는다)".into(),
                ));
            }
            let used: i64 = self.conn.query_row(
                "SELECT COUNT(*) FROM site_accounts WHERE via = ?1",
                [id],
                |r| r.get(0),
            )?;
            if used > 0 {
                return Err(StoreError::Invalid(
                    "이 계정으로 로그인하는 다른 계정이 있다(사슬은 두지 않는다)".into(),
                ));
            }
        }
        Ok(self.conn.execute(
            "UPDATE site_accounts SET via = ?2, updated_at = ?3 WHERE id = ?1",
            params![id, via, ts(now)],
        )? > 0)
    }

    /// 그 회사 계정을 잊었다(결정 0080 C4): 그것을 `via`로 둔 계정의 `via`를 비우고 상태를 "사람 필요"로 적는다.
    /// 바뀐 계정의 ID.
    pub fn release_site_account_via(
        &self,
        via: &str,
        note: &str,
        now: DateTime<Utc>,
    ) -> Result<Vec<String>> {
        let ids: Vec<String> = {
            let mut stmt = self
                .conn
                .prepare("SELECT id FROM site_accounts WHERE via = ?1 ORDER BY id")?;
            let rows = stmt.query_map([via], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        for id in &ids {
            self.conn.execute(
                "UPDATE site_accounts SET via = NULL, state = 'needs_human', state_note = ?2, state_at = ?3, updated_at = ?3 WHERE id = ?1",
                params![id, note, ts(now)],
            )?;
        }
        Ok(ids)
    }
}

#[cfg(test)]
mod via_tests {
    use super::*;
    use crate::test_util::at;

    fn account(s: &Store, id: &str) {
        s.ensure_site_account(
            &NewSiteAccount {
                id,
                site: id,
                login_url: None,
                credential: id,
            },
            at(9, 0),
        )
        .unwrap();
    }

    #[test]
    fn via_refuses_itself_unknown_accounts_and_chains() {
        let s = Store::open_in_memory().unwrap();
        for id in ["shop.example.com", "accounts.kakao.com", "blog.example.net"] {
            account(&s, id);
        }
        let now = at(9, 1);
        assert!(
            s.set_site_account_via("shop.example.com", Some("shop.example.com"), now)
                .is_err()
        );
        assert!(
            s.set_site_account_via("shop.example.com", Some("없음"), now)
                .is_err()
        );
        assert!(
            !s.set_site_account_via("없음", Some("accounts.kakao.com"), now)
                .unwrap()
        );
        assert!(
            s.set_site_account_via("shop.example.com", Some("accounts.kakao.com"), now)
                .unwrap()
        );
        assert_eq!(
            s.site_account("shop.example.com")
                .unwrap()
                .unwrap()
                .via
                .as_deref(),
            Some("accounts.kakao.com")
        );
        // 사슬: via가 또 via인 계정, 이미 via로 쓰이는 계정에 via 달기.
        assert!(
            s.set_site_account_via("blog.example.net", Some("shop.example.com"), now)
                .is_err()
        );
        assert!(
            s.set_site_account_via("accounts.kakao.com", Some("blog.example.net"), now)
                .is_err()
        );
        // 지우기는 늘 된다.
        assert!(
            s.set_site_account_via("shop.example.com", None, now)
                .unwrap()
        );
        assert_eq!(
            s.site_account("shop.example.com").unwrap().unwrap().via,
            None
        );
    }

    #[test]
    fn releasing_a_via_account_clears_it_and_needs_a_human() {
        let s = Store::open_in_memory().unwrap();
        for id in ["shop.example.com", "accounts.kakao.com"] {
            account(&s, id);
        }
        s.set_site_account_via("shop.example.com", Some("accounts.kakao.com"), at(9, 1))
            .unwrap();
        let gone = s
            .release_site_account_via("accounts.kakao.com", "그 회사 계정을 잊음", at(9, 2))
            .unwrap();
        assert_eq!(gone, vec!["shop.example.com".to_owned()]);
        let a = s.site_account("shop.example.com").unwrap().unwrap();
        assert_eq!(a.via, None);
        assert_eq!(a.state, SessionState::NeedsHuman);
        assert_eq!(a.state_note, "그 회사 계정을 잊음");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::at;

    #[test]
    fn registrable_domains_follow_the_public_suffix_list() {
        for (host, want) in [
            ("lms.example.ac.kr", Some("example.ac.kr")),
            ("SSO.Example.ac.kr.", Some("example.ac.kr")),
            ("www.example.com", Some("example.com")),
            ("example.co.uk", Some("example.co.uk")),
            ("a.b.example.co.uk", Some("example.co.uk")),
            ("me.github.io", Some("me.github.io")),
            ("github.io", None),
            ("ac.kr", None),
            ("com", None),
            ("localhost", None),
            ("192.168.0.2", None),
            ("", None),
        ] {
            assert_eq!(registrable_domain(host).as_deref(), want, "{host}");
        }
        assert!(same_site("lms.example.ac.kr", "sso.example.ac.kr"));
        assert!(!same_site("a.github.io", "b.github.io"));
        assert!(!same_site("example.ac.kr", "other.ac.kr"));
        assert!(!same_site("ac.kr", "ac.kr"));
    }

    #[test]
    fn accounts_keep_username_realm_state_and_marker() {
        let s = Store::open_in_memory().unwrap();
        let now = at(9, 0);
        let new = NewSiteAccount {
            id: "sso.example.ac.kr",
            site: "sso.example.ac.kr",
            login_url: Some("https://sso.example.ac.kr/login"),
            credential: "site-sso-example-ac-kr-00000000",
        };
        assert!(s.ensure_site_account(&new, now).unwrap());
        // 다시 두면 주소만 바뀐다(아이디·영역은 그대로).
        s.set_site_account_username(new.id, Some("me"), now)
            .unwrap();
        let moved = NewSiteAccount {
            login_url: Some("https://sso.example.ac.kr/auth"),
            ..new.clone()
        };
        assert!(!s.ensure_site_account(&moved, at(9, 1)).unwrap());
        let a = s.site_account(new.id).unwrap().unwrap();
        assert_eq!(
            a.login_url.as_deref(),
            Some("https://sso.example.ac.kr/auth")
        );
        assert_eq!(a.username.as_deref(), Some("me"));
        assert_eq!(a.state, SessionState::Unknown);

        // 영역: 호스트 이름만, 공용 접미사는 받지 않는다. 같은 것을 두 번 넣지 않는다.
        assert!(
            s.add_site_account_host(new.id, "LMS.Other.com.", now)
                .unwrap()
        );
        assert!(
            !s.add_site_account_host(new.id, "lms.other.com", now)
                .unwrap()
        );
        assert!(s.add_site_account_host(new.id, "co.kr", now).is_err());
        assert!(
            s.add_site_account_host("없음", "x.example.com", now)
                .is_err()
        );
        assert_eq!(
            s.site_account(new.id).unwrap().unwrap().realm,
            vec!["lms.other.com".to_owned()]
        );
        assert!(
            s.remove_site_account_host(new.id, "lms.other.com", now)
                .unwrap()
        );
        assert!(
            !s.remove_site_account_host(new.id, "lms.other.com", now)
                .unwrap()
        );

        // 상태와 표지.
        s.set_site_account_state(new.id, SessionState::NeedsHuman, "캡차", false, at(9, 2))
            .unwrap();
        let a = s.site_account(new.id).unwrap().unwrap();
        assert_eq!((a.state, a.last_login_at), (SessionState::NeedsHuman, None));
        s.set_site_account_state(new.id, SessionState::Ok, "", true, at(9, 3))
            .unwrap();
        s.set_site_account_marker(new.id, Some("SESSION"), at(9, 3))
            .unwrap();
        let a = s.site_account(new.id).unwrap().unwrap();
        assert_eq!(a.state, SessionState::Ok);
        assert_eq!(a.last_login_at, Some(at(9, 3)));
        assert_eq!(a.marker_cookie.as_deref(), Some("SESSION"));

        // 이름표.
        assert!(s.set_site_account_label(new.id, " 학교 ", now).unwrap());
        assert_eq!(s.site_account(new.id).unwrap().unwrap().label, "학교");
        assert!(
            s.set_site_account_label(new.id, &"가".repeat(41), now)
                .is_err()
        );

        assert!(s.delete_site_account(new.id).unwrap());
        assert!(s.site_accounts().unwrap().is_empty());
    }
}

#[cfg(test)]
mod factor_tests {
    use super::*;
    use crate::test_util::at;

    #[test]
    fn factors_keep_order_and_reject_unknown_names() {
        let s = Store::open_in_memory().unwrap();
        let new = NewSiteAccount {
            id: "sso.example.ac.kr",
            site: "sso.example.ac.kr",
            login_url: None,
            credential: "site-sso",
        };
        s.ensure_site_account(&new, at(9, 0)).unwrap();
        assert_eq!(
            s.site_account_factors(new.id).unwrap(),
            Some(AccountFactors::default()),
            "처음에는 카드만"
        );
        assert!(s.site_account_factors("없음").unwrap().is_none());
        assert!(
            s.set_site_account_factors(
                new.id,
                &["mail", "totp"],
                " @mail.example.ac.kr ",
                at(9, 1)
            )
            .unwrap()
        );
        let f = s.site_account_factors(new.id).unwrap().unwrap();
        assert_eq!(f.factors, ["mail", "totp"], "차례를 지킨다");
        assert_eq!(f.mail_sender, "@mail.example.ac.kr");
        assert!(
            s.set_site_account_factors(new.id, &["sms"], "", at(9, 2))
                .is_err()
        );
        assert!(
            s.set_site_account_factors(new.id, &["totp", "totp"], "", at(9, 2))
                .is_err()
        );
        assert!(
            s.set_site_account_factors(new.id, &[], "a\nb", at(9, 2))
                .is_err()
        );
        assert!(
            !s.set_site_account_factors("없음", &[], "", at(9, 2))
                .unwrap()
        );
        // 다른 칸은 그대로다(계정 읽기는 열이 늘어도 된다).
        assert_eq!(
            s.site_account(new.id).unwrap().unwrap().credential,
            "site-sso"
        );
    }
}
