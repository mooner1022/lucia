//! 관리 화면 "로그인"의 "레시피" 구역(결정 0080 C2): 계정마다 로그인 레시피의 상태·출처·단계의 글과
//! 지우기·다시 써 보기. 글은 모두 여기서 싣는다(화면은 계산하지 않는다). 레시피에는 비밀이 없다.

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use chrono_tz::Tz;
use lucia_store::{RecipeSource, RecipeState};
use serde_json::{Value, json};

use super::super::snapshot::Tone;
use super::super::{AdminState, CsrfForm, authorize, flash};
use super::{OFF, back, when};
use crate::browser::logins::recipes::RecipeInfo;

/// 계정 하나의 레시피 자료. 레시피가 없어도 같은 꼴로 준다(이름표 "없음").
pub fn view(recipe: Option<&RecipeInfo>, tz: Tz) -> Value {
    let Some(r) = recipe else {
        return json!({
            "has": false,
            "badge": "없음",
            "tone": "muted",
            "source_label": "",
            "summary": "레시피가 없어 로그인 폼을 찾아 아이디와 비밀번호를 넣습니다(일반 규칙).",
            "lines": [],
            "approved_when": "",
            "last_ok": "",
            "last_fail": "",
            "fail_text": "",
            "fail_note": "",
            "can_retry": false,
            "delete_question": "",
        });
    };
    let builtin = r.source == RecipeSource::Builtin;
    let (badge, tone) = match r.state {
        RecipeState::Approved => ("쓰는 중", "ok"),
        RecipeState::NeedsCheck => ("확인 필요", "bad"),
    };
    let summary = match (r.state, builtin) {
        (RecipeState::Approved, _) => "저장된 로그인을 이 단계대로 합니다.",
        (RecipeState::NeedsCheck, false) => {
            "두 번 이어 실패해 쓰지 않습니다. 사이트가 바뀌었을 수 있습니다. 다시 써 보거나 지우고 Lucia에게 새로 남기게 하세요."
        }
        (RecipeState::NeedsCheck, true) => {
            "두 번 이어 실패해 쓰지 않고, 정해 둔 로그인 방법으로 합니다. 다시 써 보거나 지우세요."
        }
    };
    let delete_question = if builtin {
        "이 레시피를 지웁니다. 내장 레시피는 다음 로그인 때 다시 생깁니다."
    } else {
        "이 레시피를 지웁니다. 다음 로그인부터 로그인 폼을 찾아 넣는 일반 규칙으로 돌아갑니다."
    };
    json!({
        "has": true,
        "badge": badge,
        "tone": tone,
        "source_label": if builtin { "내장" } else { "Lucia가 짬" },
        "summary": summary,
        "lines": r.lines,
        "approved_when": when(Some(r.approved_at), tz),
        "last_ok": when(r.last_ok_at, tz),
        "last_fail": when(r.last_fail_at, tz),
        "fail_text": if r.fail_count > 0 {
            format!("이어 실패 {}번", r.fail_count)
        } else {
            String::new()
        },
        "fail_note": r.last_fail_note,
        "can_retry": r.state == RecipeState::NeedsCheck,
        "delete_question": delete_question,
    })
}

/// `POST /logins/{id}/recipe/delete`: 레시피를 지운다(일반 규칙으로 돌아간다).
pub async fn recipe_delete(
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
        Some(l) => {
            let builtin = l
                .recipe_info(&account)
                .is_some_and(|r| r.source == RecipeSource::Builtin);
            l.delete_recipe(&account).map(|gone| (gone, builtin))
        }
        None => Err(OFF.to_owned()),
    };
    let (tone, text) = match result {
        Ok((true, false)) => (
            Tone::Ok,
            "레시피를 지웠습니다. 다음 로그인부터 일반 규칙으로 합니다.".to_owned(),
        ),
        Ok((true, true)) => (
            Tone::Ok,
            "레시피를 지웠습니다. 내장 레시피는 다음 로그인 때 다시 생깁니다.".to_owned(),
        ),
        Ok((false, _)) => (Tone::Info, "지울 레시피가 없습니다.".to_owned()),
        Err(e) => (Tone::Bad, format!("지우지 못했습니다: {e}")),
    };
    flash(&state, &id, tone, text);
    back()
}

/// `POST /logins/{id}/recipe/retry`: 확인 필요를 풀고 실패 수를 0으로 한다.
pub async fn recipe_retry(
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
        Some(l) => l.retry_recipe(&account),
        None => Err(OFF.to_owned()),
    };
    let (tone, text) = match result {
        Ok(true) => (
            Tone::Ok,
            "레시피를 다시 써 봅니다. 실패 수를 0으로 했습니다.".to_owned(),
        ),
        Ok(false) => (Tone::Info, "이 계정에는 레시피가 없습니다.".to_owned()),
        Err(e) => (Tone::Bad, format!("바꾸지 못했습니다: {e}")),
    };
    flash(&state, &id, tone, text);
    back()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_recipe_section_names_state_source_and_steps() {
        let snap = crate::admin::fixtures::samples::healthy();
        let sites = snap.browser.unwrap().sites;
        let x = super::super::extra(Some(&sites), chrono_tz::Asia::Seoul);
        let a = x["accounts"].as_array().unwrap();
        let builtin = &a[0]["recipe"];
        assert_eq!(
            (builtin["badge"].as_str(), builtin["source_label"].as_str()),
            (Some("쓰는 중"), Some("내장"))
        );
        assert_eq!(builtin["can_retry"], false);
        assert!(!builtin["lines"].as_array().unwrap().is_empty());
        assert!(
            builtin["delete_question"]
                .as_str()
                .unwrap()
                .contains("다시 생깁니다")
        );
        let lucia = &a[1]["recipe"];
        assert_eq!(
            (lucia["badge"].as_str(), lucia["tone"].as_str()),
            (Some("확인 필요"), Some("bad"))
        );
        assert_eq!(lucia["source_label"], "Lucia가 짬");
        assert_eq!(lucia["can_retry"], true);
        assert_eq!(lucia["fail_text"], "이어 실패 2번");
        assert!(!lucia["fail_note"].as_str().unwrap().is_empty());
        assert!(lucia["last_fail"].as_str().unwrap().contains(':'));
        let none = view(None, chrono_tz::Asia::Seoul);
        assert_eq!(
            (none["has"].as_bool(), none["badge"].as_str()),
            (Some(false), Some("없음"))
        );
    }
}
