//! 로그인 인증 코드(데몬 전용, 결정 0080 C2-나): 코드 뽑기, 발신자 견주기, 가짜 Gmail로 가장 새 메일 고르기.
//! 모델의 도구가 쓰는 `read_mail`·`search_mail`은 같은 메일을 여전히 가린다.

use std::sync::Arc;

use axum::extract::{Path, Query};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use chrono::TimeZone;

use super::*;

struct Tokens;

impl TokenProvider for Tokens {
    async fn access_token(&self) -> Result<String, SourceError> {
        Ok("t".into())
    }
    fn invalidate(&self) {}
}

#[test]
fn codes_near_a_word_or_a_lone_six_digit_number() {
    assert_eq!(
        extract_code("[사이트] 인증번호는 482913 입니다. 3분 안에 넣어 주세요.").as_deref(),
        Some("482913")
    );
    assert_eq!(
        extract_code("Your verification code: 0042").as_deref(),
        Some("0042"),
        "4자리, 앞의 0"
    );
    assert_eq!(
        extract_code("Use 73920154 as your one-time passcode").as_deref(),
        Some("73920154"),
        "낱말 뒤의 8자리"
    );
    assert_eq!(
        extract_code("안녕하세요.\n\n  551204\n\n위 번호를 넣으세요.").as_deref(),
        Some("551204"),
        "낱말이 없어도 홀로 선 6자리가 하나면"
    );
    assert_eq!(
        extract_code("확인 코드 123456 · 고객센터 1588-1234 · 2026-12-03 10:30").as_deref(),
        Some("123456"),
        "전화번호·날짜·시각은 홀로 서지 않는다"
    );
    assert_eq!(
        extract_code("인증 코드 111111 또는 222222").as_deref(),
        None,
        "여러 값이면 뽑지 않는다"
    );
    assert_eq!(
        extract_code("주문 382910, 송장 192837 안내").as_deref(),
        None,
        "낱말이 없고 6자리가 여럿"
    );
    assert_eq!(extract_code("금액 1,234,567원 결제").as_deref(), None);
    assert_eq!(
        extract_code("ID A123456 code").as_deref(),
        None,
        "영문자에 붙은 숫자"
    );
    assert_eq!(
        extract_code("인증코드 1234 를 넣으세요. 문의 2026년").as_deref(),
        None,
        "낱말 가까이 4자리가 두 값이고 6자리가 없다"
    );
    assert_eq!(
        extract_code("코드: 4821 / 승인번호 482193").as_deref(),
        Some("482193"),
        "가까이 여러 값이면 6자리가 한 값뿐일 때"
    );
    assert_eq!(extract_code("").as_deref(), None);
}

#[test]
fn senders_are_addresses_or_domains_and_match_the_address_part() {
    assert!(valid_sender("noreply@bank.example"));
    assert!(valid_sender(" @bank.example "));
    for bad in [
        "",
        "@",
        "bank.example",
        "a@b",
        "이름 <a@b.c>",
        "a@bаnk.example",
        "@b",
    ] {
        assert!(!valid_sender(bad), "{bad:?}");
    }
    assert!(sender_matches(
        "Bank <NoReply@Bank.example>",
        "noreply@bank.example"
    ));
    assert!(sender_matches(
        "noreply@bank.example",
        "noreply@bank.example"
    ));
    assert!(sender_matches(
        "\"은행\" <otp@bank.example>",
        "@bank.example"
    ));
    assert!(
        !sender_matches(
            "\"noreply@bank.example\" <x@evil.example>",
            "noreply@bank.example"
        ),
        "보이는 이름으로 속인 메일"
    );
    assert!(!sender_matches(
        "noreply@bank.example <x@evil.example>",
        "@bank.example"
    ));
    assert!(
        !sender_matches("otp@mail.bank.example", "@bank.example"),
        "하위 도메인은 아니다"
    );
    assert!(!sender_matches(
        "x@evil.example (noreply@bank.example)",
        "noreply@bank.example"
    ));
    assert!(!sender_matches("", "@bank.example"));
}

fn b64(s: &str) -> String {
    URL_SAFE_NO_PAD.encode(s.as_bytes())
}

/// 메일 넷: 옛 코드 메일(since 앞), 보이는 이름으로 속인 메일(가장 새것), 맞는 메일 둘(새것이 이긴다).
fn mail(id: &str) -> Option<(i64, &'static str, &'static str, &'static str)> {
    // (받은 때 ms, From, 제목, 본문)
    let base = Utc
        .with_ymd_and_hms(2026, 12, 3, 10, 0, 0)
        .unwrap()
        .timestamp_millis();
    match id {
        "old" => Some((
            base - 60_000,
            "Bank <otp@bank.example>",
            "인증번호",
            "인증번호 [111111]",
        )),
        "a" => Some((
            base + 10_000,
            "Bank <otp@bank.example>",
            "인증번호",
            "인증번호는 222222 입니다",
        )),
        "b" => Some((
            base + 20_000,
            "Bank <otp@bank.example>",
            "인증번호 안내",
            "인증번호는 333333 입니다",
        )),
        "spoof" => Some((
            base + 30_000,
            "\"otp@bank.example\" <x@evil.example>",
            "인증번호",
            "인증번호는 999999 입니다",
        )),
        _ => None,
    }
}

async fn list(Query(q): Query<Vec<(String, String)>>) -> Json<Value> {
    let q: std::collections::HashMap<_, _> = q.into_iter().collect();
    assert!(
        q["q"].starts_with("from:bank.example after:")
            || q["q"].starts_with("from:otp@bank.example after:"),
        "{}",
        q["q"]
    );
    Json(json!({"messages": [
        {"id": "spoof"}, {"id": "a"}, {"id": "old"}, {"id": "b"}, {"id": "gone"}
    ]}))
}

async fn message(Path(id): Path<String>, Query(q): Query<Vec<(String, String)>>) -> Response {
    let Some((at, from, subject, body)) = mail(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let format = q
        .iter()
        .find(|(k, _)| k == "format")
        .map(|(_, v)| v.as_str());
    let headers = json!([{"name": "From", "value": from}, {"name": "Subject", "value": subject}]);
    match format {
        Some("METADATA") => Json(json!({
            "id": id, "threadId": id, "internalDate": at.to_string(), "snippet": body,
            "payload": {"headers": headers}
        }))
        .into_response(),
        _ => Json(json!({
            "id": id, "threadId": id, "internalDate": at.to_string(),
            "payload": {"mimeType": "text/plain", "headers": headers, "body": {"data": b64(body)}}
        }))
        .into_response(),
    }
}

async fn serve() -> GoogleAssist<Tokens> {
    let app = Router::new()
        .route("/gmail/users/me/messages", get(list))
        .route("/gmail/users/me/messages/{id}", get(message));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let _ = rustls::crypto::ring::default_provider().install_default();
    GoogleAssist::new(
        reqwest::Client::new(),
        Arc::new(Tokens),
        &format!("http://{addr}/gmail"),
        &format!("http://{addr}/cal"),
    )
}

#[tokio::test]
async fn login_code_takes_the_newest_mail_from_the_sender_since_the_login() {
    let assist = serve().await;
    let since = Utc.with_ymd_and_hms(2026, 12, 3, 10, 0, 0).unwrap();
    assert_eq!(
        assist
            .login_code_from("@bank.example", since)
            .await
            .unwrap()
            .as_deref(),
        Some("333333"),
        "속인 메일과 옛 메일을 건너뛰고 가장 새 메일"
    );
    assert_eq!(
        assist
            .login_code_from("otp@bank.example", since + chrono::Duration::seconds(15))
            .await
            .unwrap()
            .as_deref(),
        Some("333333")
    );
    assert_eq!(
        assist
            .login_code_from("@bank.example", since + chrono::Duration::minutes(5))
            .await
            .unwrap(),
        None,
        "시작한 뒤에 온 메일이 없다"
    );
    assert_eq!(
        assist.login_code_from("이상한 글", since).await.unwrap(),
        None,
        "발신자 꼴이 아니면 묻지 않는다"
    );
}

/// 모델의 도구가 쓰는 읽기·찾기는 같은 인증 메일의 본문과 미리보기를 여전히 가린다.
#[tokio::test]
async fn model_tools_still_hide_the_code_mail() {
    let assist = serve().await;
    let m = assist.read_mail("b", 1000).await.unwrap().unwrap();
    assert!(m.sensitive && m.body.is_none(), "{m:?}");
    let found = assist
        .search_mail("from:otp@bank.example after:1", 5)
        .await
        .unwrap();
    assert!(!found.is_empty());
    assert!(
        found.iter().all(|s| s.sensitive && s.snippet.is_none()),
        "{found:?}"
    );
}
