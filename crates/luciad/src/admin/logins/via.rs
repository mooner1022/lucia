//! 관리 화면 "로그인"의 로그인 수단(결정 0080 C4): 계정마다 "아이디·비밀번호 | <등록된 계정> 계정으로". 선택지·경고
//! 글·승인 대기 상태는 여기서 싣는다(화면은 계산하지 않는다).

use super::*;
use crate::browser::logins::via::VIA_WARNING;

/// 승인 대기 상태의 글.
fn waiting_text(left: i64) -> String {
    let (m, s) = (left / 60, left % 60);
    if m > 0 {
        format!("승인 기다리는 중(남은 {m}분 {s}초)")
    } else {
        format!("승인 기다리는 중(남은 {s}초)")
    }
}

/// 계정 하나의 로그인 수단과 승인 대기 상태. `all`은 화면에 있는 모든 계정(선택지를 만든다).
pub(super) fn view(s: &SiteStatus, all: &[SiteStatus]) -> Value {
    let name_of = |id: &str| {
        all.iter()
            .find(|a| a.id == id)
            .map_or_else(|| id.to_owned(), |a| a.name.clone())
    };
    // 다른 계정이 이 계정으로 로그인하면 이 계정은 다른 계정으로 로그인할 수 없다(사슬은 두지 않는다).
    let used_by: Vec<String> = all
        .iter()
        .filter(|a| a.via.as_deref() == Some(s.id.as_str()))
        .map(|a| a.name.clone())
        .collect();
    let mut choices = vec![json!({ "value": "", "label": "아이디·비밀번호" })];
    if used_by.is_empty() {
        choices.extend(
            all.iter()
                .filter(|a| a.id != s.id && a.via.is_none())
                .map(|a| json!({ "value": a.id, "label": format!("{} 계정으로", a.name) })),
        );
    }
    json!({
        "via": s.via,
        "via_text": match &s.via {
            Some(v) => format!("{} 계정으로 로그인", name_of(v)),
            None => "아이디·비밀번호로 로그인".to_owned(),
        },
        "via_choices": choices,
        "via_locked_text": if used_by.is_empty() {
            String::new()
        } else {
            format!(
                "{}이(가) 이 계정으로 로그인해서, 이 계정은 다른 계정으로 로그인할 수 없습니다.",
                used_by.join(", ")
            )
        },
        "via_warning": if s.via.is_some() { VIA_WARNING } else { "" },
        "waiting": s.approval_left.is_some(),
        "waiting_text": s.approval_left.map(waiting_text).unwrap_or_default(),
    })
}

#[derive(Deserialize)]
pub struct ViaForm {
    csrf: String,
    /// 그 회사 계정의 ID. 빈 글이면 아이디·비밀번호.
    #[serde(default)]
    via: String,
}

/// `POST /logins/{id}/via`: 로그인 수단을 정한다.
pub async fn via_set(
    State(state): State<Arc<AdminState>>,
    headers: HeaderMap,
    Path(account): Path<String>,
    Form(f): Form<ViaForm>,
) -> Response {
    let id = match authorize(&state, &headers, &f.csrf) {
        Ok(id) => id,
        Err(r) => return r.into_response(),
    };
    let via = Some(f.via.trim()).filter(|v| !v.is_empty());
    let result = match state.logins.get() {
        Some(l) => l.set_via(&account, via),
        None => Err(OFF.to_owned()),
    };
    let (tone, text) = match (result, via) {
        (Ok(()), Some(_)) => {
            tracing::info!(account = %account, "관리: 로그인 수단을 다른 계정으로 정함");
            (
                Tone::Ok,
                format!(
                    "로그인 수단을 정했습니다. 로그인 길(레시피)은 Lucia가 대화 중에 남깁니다. {VIA_WARNING}."
                ),
            )
        }
        (Ok(()), None) => (
            Tone::Ok,
            "로그인 수단을 아이디·비밀번호로 돌렸습니다.".to_owned(),
        ),
        (Err(e), _) => (Tone::Bad, format!("정하지 못했습니다: {e}")),
    };
    flash(&state, &id, tone, text);
    back()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn via_choices_warning_and_waiting_come_from_the_daemon() {
        let snap = crate::admin::fixtures::samples::healthy();
        let sites = snap.browser.unwrap().sites;
        let x = extra(Some(&sites), chrono_tz::Asia::Seoul);
        assert_eq!(x["via_warning"], VIA_WARNING);
        let a: Vec<&Value> = x["accounts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| &a["login_via"])
            .collect();
        let ids: Vec<&str> = x["accounts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a["id"].as_str().unwrap())
            .collect();
        let shop = a.iter().find(|a| a["via"].is_string()).unwrap();
        assert_eq!(shop["via_text"], "카카오 계정으로 로그인");
        assert_eq!(shop["via_warning"], VIA_WARNING);
        // 자기 자신과 다른 계정으로 로그인하는 계정은 고를 수 없다.
        let values: Vec<&str> = shop["via_choices"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["value"].as_str().unwrap())
            .collect();
        assert_eq!(values[0], "");
        assert!(!values.contains(&"shop.example.net"));
        assert!(values.contains(&"accounts.kakao.com"));
        // 다른 계정이 로그인 수단으로 쓰는 계정은 아이디·비밀번호만.
        let kakao = a[ids.iter().position(|i| *i == "accounts.kakao.com").unwrap()];
        assert_eq!(kakao["via_choices"].as_array().unwrap().len(), 1);
        assert!(!kakao["via_locked_text"].as_str().unwrap().is_empty());
        // 승인 기다리는 중인 계정.
        let waiting = a.iter().find(|a| a["waiting"] == true).unwrap();
        assert_eq!(waiting["waiting_text"], "승인 기다리는 중(남은 2분 40초)");
    }
}
