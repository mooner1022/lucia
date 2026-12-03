//! 관리 화면 "로그인"의 세션 지키기 구역(결정 0080 C3): 쿠키 갈무리, 세션 쿠키 수명, 밤의 로그인 점검.
//!
//! - 화면 데이터는 [`attach`]가 로그인 화면의 자료(`logins::extra`)에 덧붙인다: 계정마다 `keep`, 화면 전체에 `keeping`.
//! - 여기서 하는 것: 계정의 세션 쿠키 수명 고르기, 갈무리 지우기, 갈무리와 밤 점검을 켜고 끄기.
//! - 쿠키의 값도 이름도 싣지 않는다(개수와 때만).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Redirect, Response};
use chrono::Utc;
use chrono_tz::Tz;
use lucia_store::{SessionCheck, SiteSession, Store};
use serde::Deserialize;
use serde_json::{Value, json};

use super::snapshot::{Page, Tone};
use super::{AdminState, authorize, flash};
use crate::browser::{session_check, stash};

/// 켜고 끄기의 지금 값.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Keeping {
    pub stash: bool,
    pub night: bool,
}

impl Keeping {
    pub fn load(store: &Store) -> Self {
        Self {
            stash: stash::enabled(store),
            night: session_check::enabled(store),
        }
    }
}

fn check_label(check: SessionCheck) -> &'static str {
    match check {
        SessionCheck::None => "",
        SessionCheck::Alive => "살아 있음",
        SessionCheck::Relogin => "다시 로그인함",
        SessionCheck::Expired => "풀림",
        SessionCheck::NeedsHuman => "사람 필요",
        SessionCheck::Rejected => "저장된 로그인 거절",
        SessionCheck::Failed => "보지 못함",
        SessionCheck::Skipped => "건너뜀",
    }
}

fn check_tone(check: SessionCheck) -> &'static str {
    match check {
        SessionCheck::Alive | SessionCheck::Relogin => "ok",
        SessionCheck::Expired => "warn",
        SessionCheck::NeedsHuman | SessionCheck::Rejected => "bad",
        SessionCheck::None | SessionCheck::Failed | SessionCheck::Skipped => "muted",
    }
}

fn days_label(days: u32) -> String {
    if days == stash::KEEP_DEFAULT_DAYS {
        format!("{days}일(기본)")
    } else {
        format!("{days}일")
    }
}

/// 수명 고르기의 선택지. 고를 수 있는 값이 아닌 것이 저장돼 있으면 그것도 넣는다.
fn choices(current: u32) -> Vec<Value> {
    let mut days: Vec<u32> = stash::KEEP_CHOICES.to_vec();
    if !days.contains(&current) {
        days.push(current);
        days.sort_unstable();
    }
    days.into_iter()
        .map(|d| json!({ "value": d.to_string(), "label": days_label(d) }))
        .collect()
}

fn keep_of(session: Option<&SiteSession>, tz: Tz) -> Value {
    let when = |t: chrono::DateTime<Utc>| t.with_timezone(&tz).format("%m-%d %H:%M").to_string();
    let days = session
        .and_then(|s| s.keep_days)
        .unwrap_or(stash::KEEP_DEFAULT_DAYS);
    let stashed = session.and_then(|s| s.stashed_at.map(|at| (at, s.stash_count)));
    let restored = session.and_then(|s| s.restored_at.map(|at| (at, s.restore_count)));
    let check = session.map_or(SessionCheck::None, |s| s.check);
    json!({
        "days": days.to_string(),
        "choices": choices(days),
        "stashed": stashed.is_some(),
        "stash_text": match stashed {
            Some((at, count)) => format!("쿠키 {count}개 · {}", when(at)),
            None => "갈무리한 쿠키가 아직 없습니다".to_owned(),
        },
        "restore_text": match restored {
            Some((at, count)) => format!("{}에 쿠키 {count}개를 되살렸습니다", when(at)),
            None => String::new(),
        },
        "check": {
            "done": check != SessionCheck::None,
            "label": check_label(check),
            "tone": check_tone(check),
            "when": session.and_then(|s| s.checked_at).map(when).unwrap_or_default(),
            "note": session.map(|s| s.check_note.clone()).unwrap_or_default(),
        },
    })
}

/// 로그인 화면의 자료에 세션 지키기를 덧붙인다.
pub fn attach(x: &mut Value, sessions: &[SiteSession], keeping: Keeping, tz: Tz) {
    if let Some(accounts) = x["accounts"].as_array_mut() {
        for a in accounts {
            let id = a["id"].as_str().unwrap_or_default().to_owned();
            a["keep"] = keep_of(sessions.iter().find(|s| s.account == id), tz);
        }
    }
    x["keeping"] = json!({
        "stash": keeping.stash,
        "night": keeping.night,
        "night_help": format!(
            "밤 {}시에서 {}시 사이에 하루 한 번, 사이트 위임이 덮는 계정의 로그인 페이지를 열어 봅니다. 풀렸으면 위임이 로그인을 허용한 계정만 저장된 로그인으로 다시 로그인합니다. 밤에는 카드나 알림을 보내지 않고, 사람이 풀 것은 계정 상태에 남깁니다. 꿈이 켜져 있으면 꿈의 '내일 준비' 단계에서 봅니다(시간은 꿈을 따릅니다).",
            session_check::NIGHT_FROM_HOUR,
            session_check::NIGHT_UNTIL_HOUR
        ),
        "default_days": stash::KEEP_DEFAULT_DAYS,
    });
}

/// 로그인 화면의 자료에 저장소의 세션 지키기를 덧붙여 돌려준다(화면 처리기가 쓴다).
pub fn with_keeping(state: &AdminState, mut x: Value) -> Value {
    let store = state.store();
    let sessions = store.site_sessions().unwrap_or_default();
    let tz = state.config.tz().unwrap_or(chrono_tz::Asia::Seoul);
    attach(&mut x, &sessions, Keeping::load(&store), tz);
    x
}

/// 시험 데이터: 첫 계정은 갈무리가 있고 밤 점검에서 살아 있었다. 둘째는 수명을 고쳤고 사람이 필요하다.
/// 그 뒤의 계정은 기록이 없다.
#[cfg(test)]
pub fn samples(x: &Value, now: chrono::DateTime<Utc>) -> Vec<SiteSession> {
    let ids: Vec<String> = x["accounts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| a["id"].as_str().map(str::to_owned))
        .collect();
    let mut out = Vec::new();
    if let Some(id) = ids.first() {
        out.push(SiteSession {
            account: id.clone(),
            keep_days: None,
            stashed_at: Some(now - chrono::Duration::hours(3)),
            stash_count: 12,
            restored_at: Some(now - chrono::Duration::days(2)),
            restore_count: 5,
            checked_at: Some(now - chrono::Duration::hours(6)),
            check: SessionCheck::Alive,
            check_note: String::new(),
        });
    }
    if let Some(id) = ids.get(1) {
        out.push(SiteSession {
            account: id.clone(),
            keep_days: Some(30),
            stashed_at: None,
            stash_count: 0,
            restored_at: None,
            restore_count: 0,
            checked_at: Some(now - chrono::Duration::hours(6)),
            check: SessionCheck::NeedsHuman,
            check_note: "추가 보안 확인".into(),
        });
    }
    out
}

fn back() -> Response {
    Redirect::to(Page::Logins.path()).into_response()
}

#[derive(Deserialize)]
pub struct KeepForm {
    csrf: String,
    days: String,
}

/// `POST /logins/{id}/keep`: 이 계정 영역의 세션 쿠키를 남기는 날 수.
pub async fn keep(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(account): Path<String>,
    Form(f): Form<KeepForm>,
) -> Response {
    let id = match authorize(&state, &headers, &f.csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let result = (|| {
        let days: u32 = f
            .days
            .trim()
            .parse()
            .map_err(|_| "날 수를 숫자로 적어 주세요".to_owned())?;
        let store = state.store();
        if store
            .site_account(&account)
            .map_err(|e| e.to_string())?
            .is_none()
        {
            return Err(format!("모르는 계정: {account}"));
        }
        // 기본값을 고르면 "고르지 않음"으로 둔다(기본값이 바뀌면 따라간다).
        let chosen = (days != stash::KEEP_DEFAULT_DAYS).then_some(days);
        store
            .set_site_session_keep(&account, chosen, Utc::now())
            .map_err(|e| e.to_string())?;
        Ok(days)
    })();
    let (tone, text) = match result {
        Ok(days) => (
            Tone::Ok,
            format!(
                "세션 쿠키 수명을 {days}일로 정했습니다. 브라우저를 다음에 닫을 때부터 적용됩니다."
            ),
        ),
        Err(e) => (Tone::Bad, format!("저장하지 못했습니다: {e}")),
    };
    flash(&state, &id, tone, text);
    back()
}

/// `POST /logins/{id}/stash/forget`: 갈무리한 쿠키를 지운다(브라우저의 쿠키는 그대로다).
pub async fn stash_forget(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(account): Path<String>,
    Form(f): Form<super::CsrfForm>,
) -> Response {
    let id = match authorize(&state, &headers, &f.csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let credential = state
        .store()
        .site_account(&account)
        .ok()
        .flatten()
        .map(|a| a.credential);
    let result = match (state.logins.get().and_then(|l| l.stash()), credential) {
        (None, _) => Err("브라우저가 꺼져 있다".to_owned()),
        (_, None) => Err(format!("모르는 계정: {account}")),
        (Some(stash), Some(credential)) => stash
            .drop_stash(&account, &credential, false)
            .await
            .map_err(|e| format!("{e:#}")),
    };
    let (tone, text) = match result {
        Ok(true) => {
            tracing::info!(account = %account, "관리: 갈무리한 쿠키를 지움");
            (Tone::Ok, "갈무리한 쿠키를 지웠습니다.".to_owned())
        }
        Ok(false) => (Tone::Info, "갈무리한 쿠키가 없습니다.".to_owned()),
        Err(e) => (Tone::Bad, format!("지우지 못했습니다: {e}")),
    };
    flash(&state, &id, tone, text);
    back()
}

#[derive(Deserialize)]
pub struct KeepingForm {
    csrf: String,
    #[serde(default)]
    stash: Option<String>,
    #[serde(default)]
    night: Option<String>,
}

/// `POST /logins/keeping`: 쿠키 갈무리와 밤의 로그인 점검을 켜고 끈다(체크 칸이 오면 켠다).
pub async fn keeping(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Form(f): Form<KeepingForm>,
) -> Response {
    let id = match authorize(&state, &headers, &f.csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let want = Keeping {
        stash: f.stash.is_some(),
        night: f.night.is_some(),
    };
    let result = (|| {
        let store = state.store();
        let now = Utc::now();
        let had = Keeping::load(&store);
        let word = |on: bool| if on { "on" } else { "off" };
        store.set_setting(stash::STASH_KEY, word(want.stash), now)?;
        store.set_setting(session_check::NIGHT_KEY, word(want.night), now)?;
        Ok::<_, lucia_store::StoreError>(had != want)
    })();
    let (tone, text) = match result {
        Ok(true) => {
            tracing::info!(
                stash = want.stash,
                night = want.night,
                "관리: 세션 지키기 설정을 바꿈"
            );
            (Tone::Ok, "세션 지키기 설정을 저장했습니다.".to_owned())
        }
        Ok(false) => (Tone::Info, "바뀐 것이 없습니다.".to_owned()),
        Err(e) => (Tone::Bad, format!("저장하지 못했습니다: {e}")),
    };
    flash(&state, &id, tone, text);
    back()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attach_adds_counts_times_and_choices_but_no_cookie_data() {
        let snap = crate::admin::fixtures::samples::healthy();
        let sites = snap.browser.unwrap().sites;
        let tz = chrono_tz::Asia::Seoul;
        let mut x = super::super::logins::extra(Some(&sites), tz);
        let sessions = samples(&x, Utc::now());
        attach(
            &mut x,
            &sessions,
            Keeping {
                stash: true,
                night: false,
            },
            tz,
        );
        let a = x["accounts"].as_array().unwrap();
        // 첫 계정: 갈무리가 있고 살아 있었다. 수명은 기본값.
        let k = &a[0]["keep"];
        assert_eq!(k["days"], "7");
        assert_eq!(k["stashed"], true);
        assert!(
            k["stash_text"]
                .as_str()
                .unwrap()
                .starts_with("쿠키 12개 · ")
        );
        assert!(
            k["restore_text"]
                .as_str()
                .unwrap()
                .ends_with("쿠키 5개를 되살렸습니다")
        );
        assert_eq!(k["check"]["label"], "살아 있음");
        assert_eq!(k["check"]["tone"], "ok");
        assert_eq!(k["check"]["done"], true);
        let labels: Vec<&str> = k["choices"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["label"].as_str().unwrap())
            .collect();
        assert_eq!(labels, ["1일", "7일(기본)", "30일", "90일"]);
        // 둘째 계정: 수명을 고쳤고, 갈무리가 없고, 사람이 필요하다.
        let k = &a[1]["keep"];
        assert_eq!(k["days"], "30");
        assert_eq!(k["stashed"], false);
        assert_eq!(k["stash_text"], "갈무리한 쿠키가 아직 없습니다");
        assert_eq!(k["restore_text"], "");
        assert_eq!(k["check"]["label"], "사람 필요");
        assert_eq!(k["check"]["tone"], "bad");
        assert_eq!(k["check"]["note"], "추가 보안 확인");
        assert_eq!(x["keeping"]["stash"], true);
        assert_eq!(x["keeping"]["night"], false);
        assert!(
            x["keeping"]["night_help"]
                .as_str()
                .unwrap()
                .contains("2시에서 6시")
        );
        // 기록이 없는 계정도 같은 꼴을 받는다.
        let mut bare = super::super::logins::extra(Some(&sites), tz);
        attach(
            &mut bare,
            &[],
            Keeping {
                stash: true,
                night: true,
            },
            tz,
        );
        let k = &bare["accounts"][0]["keep"];
        assert_eq!(k["check"]["done"], false);
        assert_eq!(k["check"]["label"], "");
        assert_eq!(k["check"]["tone"], "muted");
        // 고를 수 없는 값이 저장돼 있어도 선택지에 보인다.
        let odd = SiteSession {
            keep_days: Some(14),
            ..sessions[0].clone()
        };
        let k = keep_of(Some(&odd), tz);
        assert_eq!(k["days"], "14");
        assert_eq!(k["choices"].as_array().unwrap().len(), 5);
    }
}
