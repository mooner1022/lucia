//! 사이트 프로필(결정 0006·0008).
//!
//! - **내장 프로필**: 로그인 칸의 위치(선택자)를 사이트를 보고 정해 둔 사이트(퀘이사존, 2026-11-16 확인).
//!   로그인 페이지로 튕기는 것을 알아보고 로그인을 바로 요청한다.
//! - **일반 프로필**: 그 밖의 https 사이트. 로그인 페이지에서 보이는 비밀번호 칸 하나와 그 앞의 아이디 칸을
//!   데몬 스크립트가 찾는다. 로그인 토큰·저장된 로그인은 정확한 출처(`https://호스트`)에 묶는다.
//! - 어디로 갈 수 있는지는 프로필이 아니라 차단 목록([`super::egress`])이 정한다.

use sha2::{Digest as _, Sha256};
use url::Url;

/// 로그인 폼.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LoginForm {
    /// 로그인 페이지 주소.
    pub url: String,
    /// 이 경로로 시작하는 페이지는 로그인 페이지다(로그인이 필요해서 튕겨 온 것).
    pub path: String,
    pub username: String,
    pub password: String,
    /// 로그인 유지 체크(있으면 켠다. 세션 쿠키만으로는 몇 시간 뒤 풀린다).
    pub remember: Option<String>,
    /// 로그인 버튼. 없으면 비밀번호 칸에서 Enter.
    pub submit: Option<String>,
    /// 칸을 로그인 때마다 찾는다(일반 프로필). 찾은 칸에 [`AUTO_ATTR`] 표시를 단다.
    pub auto: bool,
    /// 계정의 "로그인됨" 표지(결정 0080): 로그인하면 생기는 쿠키의 이름. 로그인 주소에 로그인 칸이 없을 때
    /// 이미 로그인돼 있는지 가리는 데 쓴다.
    pub marker_cookie: Option<String>,
}

/// 일반 프로필에서 찾은 칸에 다는 속성.
pub const AUTO_ATTR: &str = "data-lucia-login";

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SiteProfile {
    /// 짧은 ID(자격 증명 이름, 도구 인자). 일반 프로필은 호스트.
    pub id: String,
    /// 사람에게 보이는 이름.
    pub name: String,
    /// `https://example.com`(스킴과 호스트만).
    pub origin: String,
    /// 이 프로필의 호스트: `example.com` 또는 `*.example.com`(하위 도메인만). 계정의 프로필이면 사용자가
    /// 확인한 영역 호스트도 든다(결정 0080).
    pub hosts: Vec<String>,
    /// 로그인 호스트의 등록 도메인(일반 프로필). 이 도메인의 호스트는 적혀 있지 않아도 로그인 영역이다
    /// (로그인 과정에서 만나면 받아들인다, 결정 0080).
    pub realm_domain: Option<String>,
    pub login: LoginForm,
}

impl SiteProfile {
    /// 일반 프로필: 로그인 페이지 주소의 호스트 하나에만 묶는다.
    pub fn generic(login_url: &Url) -> Result<Self, String> {
        if login_url.scheme() != "https" {
            return Err("로그인은 https 페이지에서만 한다".into());
        }
        let host = login_url
            .host_str()
            .ok_or("호스트가 없다")?
            .to_ascii_lowercase();
        if login_url.port().is_some() {
            return Err("다른 포트의 로그인 페이지는 쓰지 않는다".into());
        }
        let attr = |v: &str| format!("[{AUTO_ATTR}=\"{v}\"]");
        let mut url = login_url.clone();
        url.set_fragment(None);
        Ok(Self {
            id: host.clone(),
            name: host.clone(),
            origin: format!("https://{host}"),
            realm_domain: lucia_store::registrable_domain(&host),
            hosts: vec![host],
            login: LoginForm {
                url: url.to_string(),
                path: url.path().to_owned(),
                username: attr("user"),
                password: attr("pw"),
                remember: Some(attr("remember")),
                submit: Some(attr("submit")),
                auto: true,
                marker_cookie: None,
            },
        })
    }

    /// 계정의 것을 입힌다(결정 0080): 사용자가 확인한 영역 호스트와 "로그인됨" 표지.
    pub fn with_account(mut self, realm: &[String], marker_cookie: Option<&str>) -> Self {
        for h in realm {
            if !self.hosts.iter().any(|p| host_matches(p, h)) {
                self.hosts.push(h.clone());
            }
        }
        self.login.marker_cookie = marker_cookie.map(str::to_owned);
        self
    }

    /// 로그인 페이지의 호스트(소문자).
    pub fn login_host(&self) -> String {
        Url::parse(&self.login.url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_ascii_lowercase))
            .unwrap_or_default()
    }

    /// 이 호스트가 로그인 영역인가: 적힌 호스트이거나, 로그인 호스트와 같은 등록 도메인이다.
    pub fn in_realm(&self, host: &str) -> bool {
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        self.hosts.iter().any(|p| host_matches(p, &host))
            || self
                .realm_domain
                .as_deref()
                .is_some_and(|d| lucia_store::registrable_domain(&host).as_deref() == Some(d))
    }

    pub fn is_builtin(&self) -> bool {
        !self.login.auto
    }

    /// 이 사이트의 주소인가: 스킴이 `origin`과 같고, 호스트가 로그인 영역이고, 사용자 정보·다른 포트가 없다.
    pub fn allows(&self, url: &Url) -> bool {
        let Ok(origin) = Url::parse(&self.origin) else {
            return false;
        };
        url.scheme() == origin.scheme()
            && url.username().is_empty()
            && url.password().is_none()
            && url.port() == origin.port()
            && url.host_str().is_some_and(|h| self.in_realm(h))
    }

    /// 로그인 페이지인가: 로그인 경로이거나 그 아래다(`/login`은 `/login/x`도. `/login-help`는 아니다).
    /// 로그인 경로가 사이트 뿌리(`/`)면 뿌리만이다. 전에는 "이 경로로 시작하면"이라 뿌리가 로그인 주소인
    /// 사이트는 모든 페이지가 로그인 페이지로 읽혔다(결정 0080). 일반 프로필은 로그인 호스트에서만 본다
    /// (영역의 다른 호스트에 같은 경로가 있어도 로그인 페이지가 아니다).
    pub fn is_login_path(&self, url: &Url) -> bool {
        if self.login.auto
            && url.host_str().map(str::to_ascii_lowercase).as_deref()
                != Some(self.login_host().as_str())
        {
            return false;
        }
        let want = self.login.path.trim_end_matches('/');
        let got = url.path().trim_end_matches('/');
        if want.is_empty() {
            return got.is_empty();
        }
        got == want || got.starts_with(&format!("{want}/"))
    }

    /// 저장된 비밀번호의 자격 증명 이름(영문·숫자·`-`만 쓸 수 있다). 일반 프로필은 호스트를 읽을 수 있게
    /// 바꾸고 해시 조각을 붙여 겹치지 않게 한다.
    pub fn credential_name(&self) -> String {
        if self.is_builtin() {
            return format!("site-{}", self.id);
        }
        let readable: String = self
            .id
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .take(60)
            .collect();
        let hash = Sha256::digest(self.id.as_bytes());
        format!(
            "site-{readable}-{:02x}{:02x}{:02x}{:02x}",
            hash[0], hash[1], hash[2], hash[3]
        )
    }

    /// 사람에게 보일 이름과 출처(예: `퀘이사존 (https://quasarzone.com)`).
    pub fn display(&self) -> String {
        if self.name == self.id && !self.is_builtin() {
            self.origin.clone()
        } else {
            format!("{} ({})", self.name, self.origin)
        }
    }
}

/// 호스트 패턴: 정확히 같거나, `*.x`면 x의 하위 도메인(x 자체는 아님). 대소문자 무시.
pub fn host_matches(pattern: &str, host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    let pattern = pattern.to_ascii_lowercase();
    match pattern.strip_prefix("*.") {
        Some(base) => host.ends_with(&format!(".{base}")),
        None => host == pattern,
    }
}

/// 내장 사이트(사용자가 고른 첫 사이트: 퀘이사존).
pub fn builtin() -> Vec<SiteProfile> {
    vec![SiteProfile {
        id: "quasarzone".into(),
        name: "퀘이사존".into(),
        origin: "https://quasarzone.com".into(),
        hosts: vec!["quasarzone.com".into(), "*.quasarzone.com".into()],
        realm_domain: None,
        login: LoginForm {
            url: "https://quasarzone.com/login".into(),
            path: "/login".into(),
            username: "#login_id".into(),
            password: "#password".into(),
            remember: Some("#login-check".into()),
            submit: Some("#btn-login".into()),
            auto: false,
            marker_cookie: None,
        },
    }]
}

/// 설정의 사이트 ID들 → 내장 프로필. 모르는 ID는 오류.
pub fn select(ids: &[String]) -> Result<Vec<SiteProfile>, String> {
    let all = builtin();
    ids.iter()
        .map(|id| {
            all.iter()
                .find(|s| &s.id == id)
                .cloned()
                .ok_or_else(|| format!("모르는 사이트 {id:?}(내장: {})", known(&all)))
        })
        .collect()
}

/// 내장 사이트의 레시피(결정 0080 C2): 프로필의 고정 선택자를 단계로 옮긴 것. 확인한 것으로 친다(`source = builtin`).
/// 로그인됨 확인은 일반 규칙(보이는 비밀번호 칸이 없고 로그인 경로가 아니다)이다. 내장이 아니면 없다.
pub fn builtin_recipe(site: &SiteProfile) -> Option<Vec<super::recipe::Step>> {
    use super::recipe::{Step, Target};
    if !site.is_builtin() {
        return None;
    }
    let field = |css: &str, kind: &str, label: &str| Target {
        css: css.to_owned(),
        tag: "INPUT".to_owned(),
        kind: kind.to_owned(),
        label: label.to_owned(),
    };
    let mut steps = vec![
        Step::Open {
            url: site.login.url.clone(),
        },
        Step::Username {
            target: Some(field(&site.login.username, "text", "")),
        },
        Step::Password {
            target: Some(field(&site.login.password, "password", "")),
        },
    ];
    if let Some(remember) = &site.login.remember {
        steps.push(Step::Choose {
            target: field(remember, "checkbox", ""),
            option: None,
        });
    }
    if let Some(submit) = &site.login.submit {
        steps.push(Step::Click {
            optional: false,
            target: Target {
                css: submit.clone(),
                tag: "BUTTON".to_owned(),
                kind: "button".to_owned(),
                label: "로그인".to_owned(),
            },
        });
    }
    steps.push(Step::LoggedIn {
        cookie: None,
        target: None,
        url_has: None,
    });
    Some(steps)
}

fn known(sites: &[SiteProfile]) -> String {
    sites
        .iter()
        .map(|s| s.id.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_patterns() {
        assert!(host_matches("quasarzone.com", "quasarzone.com"));
        assert!(host_matches("quasarzone.com", "QuasarZone.com"));
        assert!(!host_matches("quasarzone.com", "img2.quasarzone.com"));
        assert!(host_matches("*.quasarzone.com", "img2.quasarzone.com"));
        assert!(!host_matches("*.quasarzone.com", "quasarzone.com"));
        assert!(
            !host_matches("*.quasarzone.com", "evilquasarzone.com"),
            "점 경계"
        );
        assert!(!host_matches(
            "quasarzone.com",
            "quasarzone.com.evil.example"
        ));
    }

    #[test]
    fn builtin_profile_paths_and_credential_name() {
        let s = &builtin()[0];
        assert!(s.is_builtin());
        assert!(s.allows(&Url::parse("https://img2.quasarzone.com/a.png").unwrap()));
        assert!(!s.allows(&Url::parse("http://quasarzone.com/").unwrap()));
        assert!(!s.allows(&Url::parse("https://quasarzone.com:8443/").unwrap()));
        assert!(s.is_login_path(&Url::parse("https://quasarzone.com/login?nextUrl=%2F").unwrap()));
        assert!(!s.is_login_path(&Url::parse("https://quasarzone.com/bbs/x").unwrap()));
        assert_eq!(s.credential_name(), "site-quasarzone");
        assert!(select(&["quasarzone".into()]).is_ok());
        assert!(select(&["naver".into()]).is_err());
    }

    #[test]
    fn generic_profiles_bind_to_one_https_origin() {
        let s =
            SiteProfile::generic(&Url::parse("https://www.Example.com/member/login#x").unwrap())
                .unwrap();
        assert_eq!(s.id, "www.example.com");
        assert_eq!(s.origin, "https://www.example.com");
        assert_eq!(s.login.url, "https://www.example.com/member/login");
        assert_eq!(s.login.path, "/member/login");
        assert!(s.login.auto && !s.is_builtin());
        assert!(s.allows(&Url::parse("https://www.example.com/a").unwrap()));
        // 로그인 영역(결정 0080): 로그인 호스트와 같은 등록 도메인의 호스트는 영역이다. 다른 등록 도메인은 아니다.
        assert!(s.allows(&Url::parse("https://example.com/").unwrap()));
        assert!(s.allows(&Url::parse("https://sso.example.com/auth").unwrap()));
        assert!(!s.allows(&Url::parse("https://www.example.org/").unwrap()));
        assert!(!s.allows(&Url::parse("https://www.example.com.evil.net/").unwrap()));
        assert!(!s.allows(&Url::parse("https://example.com:8443/").unwrap()));
        assert!(!s.allows(&Url::parse("http://www.example.com/").unwrap()));
        let name = s.credential_name();
        assert!(name.starts_with("site-www-example-com-"), "{name}");
        assert!(
            name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'),
            "자격 증명 이름 규칙"
        );
        let other =
            SiteProfile::generic(&Url::parse("https://www-example.com/login").unwrap()).unwrap();
        assert_ne!(
            other.credential_name(),
            name,
            "바꾼 글자가 같아도 겹치지 않는다"
        );
        assert!(SiteProfile::generic(&Url::parse("http://example.com/login").unwrap()).is_err());
        assert!(
            SiteProfile::generic(&Url::parse("https://example.com:8443/login").unwrap()).is_err()
        );
        assert_eq!(s.display(), "https://www.example.com");
        assert_eq!(builtin()[0].display(), "퀘이사존 (https://quasarzone.com)");
    }

    /// 로그인 영역(결정 0080): 사용자가 확인한 호스트만 더 든다. 공용 접미사를 나눠 쓰는 이웃은 영역이 아니다.
    #[test]
    fn realms_take_confirmed_hosts_and_stop_at_public_suffixes() {
        let s =
            SiteProfile::generic(&Url::parse("https://sso.school.ac.kr/login").unwrap()).unwrap();
        assert_eq!(s.realm_domain.as_deref(), Some("school.ac.kr"));
        assert!(s.in_realm("lms.school.ac.kr") && s.in_realm("SSO.school.ac.kr."));
        assert!(!s.in_realm("other.ac.kr"), "같은 공용 접미사의 다른 학교");
        assert!(!s.in_realm("lms.school-cdn.com"));
        let s = s.with_account(&["lms.school-cdn.com".into()], Some("SESSION"));
        assert!(s.in_realm("lms.school-cdn.com"));
        assert!(
            !s.in_realm("x.lms.school-cdn.com"),
            "확인한 호스트 그대로만"
        );
        assert_eq!(s.hosts[0], "sso.school.ac.kr", "로그인 호스트가 맨 앞");
        assert_eq!(s.login.marker_cookie.as_deref(), Some("SESSION"));

        let pages =
            SiteProfile::generic(&Url::parse("https://me.github.io/login").unwrap()).unwrap();
        assert!(pages.in_realm("me.github.io"));
        assert!(
            !pages.in_realm("you.github.io"),
            "남의 페이지는 영역이 아니다"
        );
        // 내장 사이트는 정해 둔 호스트뿐이다.
        assert!(!builtin()[0].in_realm("quasarzone.co.kr"));
    }

    /// 로그인 경로(결정 0080): 뿌리가 로그인 주소인 사이트에서 모든 페이지가 로그인 페이지로 읽히던 결함.
    #[test]
    fn login_paths_match_whole_segments_on_the_login_host() {
        let u = |s: &str| Url::parse(s).unwrap();
        let root = SiteProfile::generic(&u("https://www.example.com/")).unwrap();
        assert!(root.is_login_path(&u("https://www.example.com/")));
        assert!(root.is_login_path(&u("https://www.example.com/?next=%2Fmy")));
        assert!(!root.is_login_path(&u("https://www.example.com/my/page")));

        let s = SiteProfile::generic(&u("https://sso.example.com/member/login")).unwrap();
        assert!(s.is_login_path(&u("https://sso.example.com/member/login")));
        assert!(s.is_login_path(&u("https://sso.example.com/member/login/")));
        assert!(s.is_login_path(&u("https://sso.example.com/member/login/step2")));
        assert!(!s.is_login_path(&u("https://sso.example.com/member/login-help")));
        assert!(
            !s.is_login_path(&u("https://www.example.com/member/login")),
            "영역의 다른 호스트에 같은 경로가 있어도 로그인 페이지가 아니다"
        );
        // 내장 사이트는 호스트를 가리지 않는다(하위 도메인의 로그인 경로도 로그인 페이지다).
        assert!(builtin()[0].is_login_path(&u("https://www.quasarzone.com/login")));
        assert!(!builtin()[0].is_login_path(&u("https://quasarzone.com/login-check")));
    }
}
