//! 관리 화면 "로그인"(결정 0080): 로그인 계정, 로그인 영역, 세션 상태.
//!
//! - 계정은 Lucia가 로그인을 요청했을 때 생긴다(여기서 만들지 않는다. 비밀번호는 여기서 받지 않는다: 입력 링크나
//!   카드로만 받는다). 여기서 받는 비밀은 2단계 수단의 TOTP 비밀 하나뿐이고, 집 안(LAN)의 세션에서만 받는다(C2-나).
//! - 여기서 하는 것: 이름표, 영역에 호스트 넣기·빼기(다른 등록 도메인의 호스트는 사용자가 확인해야 든다),
//!   "로그인됨으로 표시"(넘겨받기 뒤에 표지로 가리지 못한 때의 답), 잊기.
//! - 화면은 이름을 계산하지 않는다: 상태의 이름·빛깔, 때, 영역의 글은 여기서 싣는다.
//! - 비밀번호도 표지(쿠키 이름)도 TOTP 비밀도 싣지 않는다(TOTP는 들어 있는지만).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Redirect, Response};
use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use lucia_store::SessionState;
use serde::Deserialize;
use serde_json::{Value, json};

use super::snapshot::{Page, Tone};
use super::{AdminState, CsrfForm, authorize, flash, show};
use crate::browser::logins::SiteStatus;

mod recipe;
pub use recipe::{recipe_delete, recipe_retry};
/// 로그인 수단과 승인 대기(결정 0080 C4).
mod via;
pub use via::via_set;

fn state_label(state: SessionState) -> &'static str {
    match state {
        SessionState::Unknown => "모름",
        SessionState::Ok => "로그인됨",
        SessionState::Expired => "풀림",
        SessionState::NeedsHuman => "사람 필요",
    }
}

fn state_tone(state: SessionState) -> &'static str {
    match state {
        SessionState::Unknown => "muted",
        SessionState::Ok => "ok",
        SessionState::Expired => "warn",
        SessionState::NeedsHuman => "bad",
    }
}

fn when(t: Option<DateTime<Utc>>, tz: Tz) -> String {
    t.map(|t| t.with_timezone(&tz).format("%m-%d %H:%M").to_string())
        .unwrap_or_default()
}

/// 화면 데이터. `sites`가 없으면 브라우저가 꺼져 있다.
pub fn extra(sites: Option<&[SiteStatus]>, tz: Tz) -> Value {
    let accounts: Vec<Value> = sites
        .unwrap_or_default()
        .iter()
        .map(|s| {
            let realm_rule = match (&s.realm_domain, s.builtin) {
                (Some(domain), _) => format!("{domain}의 호스트(로그인하다 만나면 받아들입니다)"),
                (None, true) => format!("{}과 그 하위 도메인(정해 둔 사이트)", s.login_host),
                (None, false) => s.login_host.clone(),
            };
            json!({
                "id": s.id,
                "name": s.name,
                "label": s.label,
                "origin": s.origin,
                "builtin": s.builtin,
                "login_host": s.login_host,
                "saved": s.saved,
                "saved_text": match (&s.username, s.saved) {
                    (Some(u), true) => format!("저장된 로그인: {u}"),
                    (Some(u), false) => format!("아이디만 남음: {u}(비밀번호 없음)"),
                    (None, true) => "비밀번호만 남음(아이디 없음)".to_owned(),
                    (None, false) => "저장된 로그인 없음".to_owned(),
                },
                "can_forget": s.saved || s.username.is_some() || !s.builtin,
                "state": s.state,
                "state_label": state_label(s.state),
                "tone": state_tone(s.state),
                "state_note": s.state_note,
                "state_when": when(s.state_at, tz),
                "last_login": when(s.last_login_at, tz),
                "marked": s.marked,
                "marked_text": if s.marked {
                    "로그인하면 생기는 쿠키로 확인합니다"
                } else {
                    "확인할 표지가 아직 없습니다(로그인 칸이 사라지는 것으로 봅니다)"
                },
                "can_confirm": s.state != SessionState::Ok,
                "realm_rule": realm_rule,
                "realm": s.realm,
                "factors": factors_of(s),
                "recipe": recipe::view(s.recipe.as_ref(), tz),
                "login_via": via::view(s, sites.unwrap_or_default()),
            })
        })
        .collect();
    json!({
        "view": "logins",
        "enabled": sites.is_some(),
        "accounts": accounts,
        "limits": {
            "label": lucia_store::ACCOUNT_LABEL_MAX,
            "realm": lucia_store::MAX_REALM_HOSTS,
            "mail_sender": lucia_store::MAIL_SENDER_MAX,
        },
        "factor_orders": factor_orders(),
        "factor_notes": [factors::TOTP_NOTE, factors::MAIL_NOTE],
        "via_warning": crate::browser::logins::via::VIA_WARNING,
    })
}

// ---------- 2단계 수단(결정 0080, C2-나) ----------

use crate::browser::logins::factors;

/// 순서 고르기의 값과 이름(카드는 늘 끝).
fn factor_orders() -> Value {
    factors::ORDERS
        .iter()
        .map(|(value, _, label)| json!({ "value": value, "label": label }))
        .collect()
}

/// 계정 하나의 2단계 수단: 고른 순서, 메일 발신자, TOTP 비밀이 들어 있는지(값은 없다).
fn factors_of(s: &SiteStatus) -> Value {
    let order = factors::order_key(&s.factors.factors);
    let label = factors::ORDERS
        .iter()
        .find(|(k, _, _)| *k == order)
        .map_or("카드만", |(_, _, l)| l);
    let uses = |f: &str| s.factors.factors.iter().any(|x| x == f);
    // 배지의 결: 고른 자동 수단이 쓸 수 있으면 ok, 골랐지만 TOTP 비밀이 없으면 warn, 카드만이면 muted.
    let tone = if s.factors.factors.is_empty() {
        "muted"
    } else if uses("totp") && !s.factors.totp && !uses("mail") {
        "warn"
    } else {
        "ok"
    };
    json!({
        "order": order,
        "order_label": label,
        "tone": tone,
        "mail_sender": s.factors.mail_sender,
        "totp": s.factors.totp,
        "totp_text": match (s.factors.totp, uses("totp")) {
            (true, _) => "TOTP 비밀이 들어 있습니다(값은 보이지 않습니다).",
            (false, true) => "TOTP를 골랐지만 비밀이 없습니다. 비밀을 넣기 전에는 건너뜁니다.",
            (false, false) => "TOTP 비밀이 없습니다.",
        },
        "mail_text": if uses("mail") {
            format!("로그인할 때 {}의 메일에서 코드를 찾습니다(3분까지).", s.factors.mail_sender)
        } else {
            "메일에서 코드를 찾지 않습니다.".to_owned()
        },
    })
}

#[derive(Deserialize)]
pub struct FactorsForm {
    csrf: String,
    #[serde(default)]
    order: String,
    #[serde(default)]
    mail_sender: String,
}

/// `POST /logins/{id}/factors`: 수단의 순서와 메일 발신자.
pub async fn factors_set(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(account): Path<String>,
    Form(f): Form<FactorsForm>,
) -> Response {
    let id = match authorize(&state, &headers, &f.csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let result = match state.logins.get() {
        Some(l) => l.set_factors(&account, &f.order, &f.mail_sender),
        None => Err(OFF.to_owned()),
    };
    let (tone, text) = match result {
        Ok(()) => (Tone::Ok, "2단계 수단을 저장했습니다.".to_owned()),
        Err(e) => (Tone::Bad, format!("저장하지 못했습니다: {e}")),
    };
    flash(&state, &id, tone, text);
    back()
}

#[derive(Deserialize)]
pub struct TotpSecretForm {
    csrf: String,
    #[serde(default)]
    secret: String,
}

/// TOTP 비밀은 집 안에서 로그인한 세션만 넣는다(관리 페이지 2단계 설정과 같이, 결정 0043): 밖에서 가로챈 세션으로
/// 계정의 2단계를 넣거나 바꾸지 못하게.
pub(super) fn home_only(
    state: &AdminState,
    id: &str,
    origin: crate::public::Origin,
) -> Result<(), String> {
    let external = state
        .sessions
        .lock()
        .expect("sessions lock")
        .get(id)
        .is_some_and(|s| s.external);
    if origin.external() || external {
        return Err("TOTP 비밀은 집 네트워크에서만 넣을 수 있습니다.".into());
    }
    Ok(())
}

/// `POST /logins/{id}/totp`: TOTP 비밀을 넣는다(쓰기만. 화면에 다시 보이지 않는다).
pub async fn totp_set(
    State(state): State<Arc<AdminState>>,
    axum::Extension(origin): axum::Extension<crate::public::Origin>,
    headers: HeaderMap,
    Path(account): Path<String>,
    Form(f): Form<TotpSecretForm>,
) -> Response {
    let id = match authorize(&state, &headers, &f.csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let result = match home_only(&state, &id, origin) {
        Err(e) => Err(e),
        Ok(()) => match state.logins.get() {
            Some(l) => l.set_totp_secret(&account, &f.secret).await,
            None => Err(OFF.to_owned()),
        },
    };
    // 실패 글에도 받은 값을 넣지 않는다(까닭은 값을 담지 않는다).
    let (tone, text) = match result {
        Ok(()) => {
            tracing::info!(account = %account, "관리: 로그인 계정의 TOTP 비밀을 넣음");
            (
                Tone::Ok,
                "TOTP 비밀을 넣었습니다. 코드 단계에서 데몬이 코드를 만들어 넣습니다.".to_owned(),
            )
        }
        Err(e) => (
            Tone::Bad,
            format!("넣지 못했습니다: {}", crate::mask::global().mask(&e)),
        ),
    };
    flash(&state, &id, tone, text);
    back()
}

/// `POST /logins/{id}/totp/remove`: TOTP 비밀을 지운다.
pub async fn totp_remove(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(account): Path<String>,
    Form(f): Form<CsrfForm>,
) -> Response {
    let id = match authorize(&state, &headers, &f.csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let result = match state.logins.get() {
        Some(l) => l.remove_totp_secret(&account).await,
        None => Err(OFF.to_owned()),
    };
    let (tone, text) = match result {
        Ok(true) => (Tone::Ok, "TOTP 비밀을 지웠습니다.".to_owned()),
        Ok(false) => (Tone::Info, "들어 있는 TOTP 비밀이 없습니다.".to_owned()),
        Err(e) => (Tone::Bad, format!("지우지 못했습니다: {e}")),
    };
    flash(&state, &id, tone, text);
    back()
}

fn tz(state: &AdminState) -> Tz {
    state.config.tz().unwrap_or(chrono_tz::Asia::Seoul)
}

/// `GET /logins`.
pub async fn page(State(state): State<Arc<AdminState>>, headers: HeaderMap) -> Response {
    // 계정 목록은 저장소를 잠그므로, 저장소를 쥐지 않은 채 읽는다.
    let sites = state.logins.get().map(|l| l.status());
    show(
        &state,
        &headers,
        Page::Logins,
        super::logins_keep::with_keeping(&state, extra(sites.as_deref(), tz(&state))),
    )
    .await
}

fn back() -> Response {
    Redirect::to(Page::Logins.path()).into_response()
}

const OFF: &str = "브라우저가 꺼져 있다";

#[derive(Deserialize)]
pub struct LabelForm {
    csrf: String,
    #[serde(default)]
    label: String,
}

/// `POST /logins/{id}/label`.
pub async fn label(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(account): Path<String>,
    Form(f): Form<LabelForm>,
) -> Response {
    let id = match authorize(&state, &headers, &f.csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let result = match state.logins.get() {
        Some(l) => l.set_label(&account, &f.label),
        None => Err(OFF.to_owned()),
    };
    let (tone, text) = match result {
        Ok(()) => (Tone::Ok, "이름표를 저장했습니다.".to_owned()),
        Err(e) => (Tone::Bad, format!("저장하지 못했습니다: {e}")),
    };
    flash(&state, &id, tone, text);
    back()
}

#[derive(Deserialize)]
pub struct HostForm {
    csrf: String,
    host: String,
}

/// `POST /logins/{id}/realm`: 영역에 호스트를 넣는다(사용자의 확인이다).
pub async fn realm_add(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(account): Path<String>,
    Form(f): Form<HostForm>,
) -> Response {
    let id = match authorize(&state, &headers, &f.csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let result = match state.logins.get() {
        Some(l) => l.add_realm_host(&account, &f.host, "관리 화면"),
        None => Err(OFF.to_owned()),
    };
    let (tone, text) = match result {
        Ok(true) => {
            tracing::info!(account = %account, "관리: 로그인 영역에 호스트를 넣음");
            (
                Tone::Ok,
                "로그인 영역에 넣었습니다. 이 계정의 아이디·비밀번호를 그 호스트의 로그인 칸에도 넣습니다."
                    .to_owned(),
            )
        }
        Ok(false) => (
            Tone::Info,
            "이미 이 계정의 로그인 영역입니다(같은 도메인의 호스트는 넣지 않아도 됩니다)."
                .to_owned(),
        ),
        Err(e) => (Tone::Bad, format!("넣지 못했습니다: {e}")),
    };
    flash(&state, &id, tone, text);
    back()
}

/// `POST /logins/{id}/realm/remove`.
pub async fn realm_remove(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(account): Path<String>,
    Form(f): Form<HostForm>,
) -> Response {
    let id = match authorize(&state, &headers, &f.csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let result = match state.logins.get() {
        Some(l) => l.remove_realm_host(&account, &f.host),
        None => Err(OFF.to_owned()),
    };
    let (tone, text) = match result {
        Ok(true) => (Tone::Ok, "로그인 영역에서 뺐습니다.".to_owned()),
        Ok(false) => (Tone::Info, "영역에 없는 호스트입니다.".to_owned()),
        Err(e) => (Tone::Bad, format!("빼지 못했습니다: {e}")),
    };
    flash(&state, &id, tone, text);
    back()
}

/// `POST /logins/{id}/confirm`: 사용자가 로그인돼 있다고 확인한다.
pub async fn confirm(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(account): Path<String>,
    Form(f): Form<CsrfForm>,
) -> Response {
    let id = match authorize(&state, &headers, &f.csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let result = match state.logins.get() {
        Some(l) => l.confirm_logged_in(&account),
        None => Err(OFF.to_owned()),
    };
    let (tone, text) = match result {
        Ok(()) => (Tone::Ok, "로그인됨으로 표시했습니다.".to_owned()),
        Err(e) => (Tone::Bad, format!("표시하지 못했습니다: {e}")),
    };
    flash(&state, &id, tone, text);
    back()
}

/// `POST /logins/{id}/forget`: 저장된 로그인을 지운다(일반 사이트는 계정째).
pub async fn forget(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(account): Path<String>,
    Form(f): Form<CsrfForm>,
) -> Response {
    let id = match authorize(&state, &headers, &f.csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let result = match state.logins.get() {
        Some(l) => l.forget(&account).await.map_err(|e| format!("{e:#}")),
        None => Err(OFF.to_owned()),
    };
    let (tone, text) = match result {
        Ok(()) => {
            tracing::info!(account = %account, "관리: 로그인 계정을 잊음");
            (Tone::Ok, "저장된 로그인을 지웠습니다.".to_owned())
        }
        Err(e) => (Tone::Bad, format!("지우지 못했습니다: {e}")),
    };
    flash(&state, &id, tone, text);
    back()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extra_names_states_and_realms_without_secrets() {
        let snap = crate::admin::fixtures::samples::healthy();
        let sites = snap.browser.unwrap().sites;
        let x = extra(Some(&sites), chrono_tz::Asia::Seoul);
        assert_eq!(x["view"], "logins");
        assert_eq!(x["enabled"], true);
        let a = x["accounts"].as_array().unwrap();
        assert_eq!(a.len(), 4);
        assert_eq!(a[0]["state_label"], "로그인됨");
        assert_eq!(a[0]["tone"], "ok");
        assert_eq!(a[0]["can_confirm"], false);
        assert_eq!(a[0]["saved_text"], "저장된 로그인: me");
        assert_eq!(
            a[0]["realm_rule"],
            "quasarzone.com과 그 하위 도메인(정해 둔 사이트)"
        );
        assert!(a[0]["last_login"].as_str().unwrap().contains(':'));
        assert_eq!(a[1]["label"], "학교");
        assert_eq!(a[1]["state_label"], "사람 필요");
        assert_eq!(a[1]["state_note"], "추가 보안 확인");
        assert_eq!(a[1]["can_confirm"], true);
        assert_eq!(a[1]["last_login"], "");
        assert_eq!(a[1]["realm"][0], "lms.example.org");
        assert!(
            a[1]["realm_rule"]
                .as_str()
                .unwrap()
                .starts_with("example.com의 호스트")
        );
        assert_eq!(a[1]["saved_text"], "아이디만 남음: me2(비밀번호 없음)");
        // 브라우저가 꺼져 있으면 계정을 보일 수 없다.
        let off = extra(None, chrono_tz::Asia::Seoul);
        assert_eq!(off["enabled"], false);
        assert!(off["accounts"].as_array().unwrap().is_empty());
    }
}

#[cfg(test)]
mod factor_tests {
    use super::*;

    #[test]
    fn extra_shows_factors_without_secrets() {
        let snap = crate::admin::fixtures::samples::healthy();
        let sites = snap.browser.unwrap().sites;
        let x = extra(Some(&sites), chrono_tz::Asia::Seoul);
        let orders = x["factor_orders"].as_array().unwrap();
        assert_eq!(orders.len(), 5);
        assert_eq!(orders[0], json!({"value": "card", "label": "카드만"}));
        assert_eq!(x["factor_notes"].as_array().unwrap().len(), 2);
        let a = x["accounts"].as_array().unwrap();
        assert_eq!(a[0]["factors"]["order"], "card");
        assert_eq!(a[0]["factors"]["totp"], false);
        assert_eq!(a[1]["factors"]["order"], "totp_mail");
        assert_eq!(a[1]["factors"]["order_label"], "TOTP → 메일 → 카드");
        assert_eq!(a[1]["factors"]["totp"], true);
        assert!(
            a[1]["factors"]["mail_text"]
                .as_str()
                .unwrap()
                .contains("@mail.example.com")
        );
    }
}
