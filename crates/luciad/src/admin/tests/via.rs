//! 관리 화면 "로그인"의 로그인 수단(결정 0080 C4): 처리기와 자료.

use super::*;

#[tokio::test]
async fn logins_page_sets_and_clears_the_login_method() {
    use crate::browser::fake::{FakeBrowser, FakeNotifier, FakeSecrets};
    use crate::browser::logins::{LoginsConfig, SiteLogins};
    let f = fixture().await;
    f.log_in();
    let logins = Arc::new(SiteLogins::new(
        Arc::new(FakeBrowser::default()),
        Arc::new(FakeSecrets::default()),
        f.state.store.clone(),
        Arc::new(FakeNotifier::default()),
        None,
        crate::browser::sites::builtin(),
        LoginsConfig {
            form_base: format!("http://{HOST}"),
            input_ttl: chrono::Duration::minutes(10),
            approval_ttl: chrono::Duration::minutes(30),
        },
    ));
    f.state.set_logins(logins.clone());
    // 계정 둘: 내장 사이트(quasarzone)와 직접 넣은 계정.
    let url = url::Url::parse("https://accounts.kakao.com/login").unwrap();
    let kakao = logins.profile_for(&url).unwrap();
    logins.remember_login_url(&kakao);
    let accounts = async || page_json(&f, "/logins").await["extra"]["accounts"].clone();
    let of = |a: &Value, id: &str| {
        a.as_array()
            .unwrap()
            .iter()
            .find(|x| x["id"] == id)
            .unwrap()["login_via"]
            .clone()
    };
    let a = accounts().await;
    let q = of(&a, "quasarzone");
    assert_eq!(q["via"], Value::Null);
    assert_eq!(q["via_text"], "아이디·비밀번호로 로그인");
    assert!(
        q["via_choices"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["value"] == kakao.id.as_str())
    );
    let send = async |path: &str, via: &str| {
        let r = f
            .send(post(path, true, &format!("csrf={CSRF}&via={via}")))
            .await;
        assert_eq!(location(&r), "/logins", "{path}");
    };
    send("/logins/quasarzone/via", &kakao.id).await;
    let a = accounts().await;
    let q = of(&a, "quasarzone");
    assert_eq!(q["via"], kakao.id.as_str());
    assert_eq!(q["via_warning"], crate::browser::logins::via::VIA_WARNING);
    // 다른 계정이 로그인 수단으로 쓰는 계정은 다른 계정으로 로그인할 수 없다.
    let k = of(&a, &kakao.id);
    assert_eq!(k["via_choices"].as_array().unwrap().len(), 1);
    send(&format!("/logins/{}/via", kakao.id), "quasarzone").await;
    assert_eq!(logins.via_of(&kakao.id), None);
    // 자기 자신은 거절하고, 빈 값이면 아이디·비밀번호로 돌린다.
    send("/logins/quasarzone/via", "quasarzone").await;
    assert_eq!(
        logins.via_of("quasarzone").as_deref(),
        Some(kakao.id.as_str())
    );
    send("/logins/quasarzone/via", "").await;
    assert_eq!(logins.via_of("quasarzone"), None);
    // csrf 없이는 바꾸지 않는다.
    f.send(post(
        "/logins/quasarzone/via",
        true,
        &format!("csrf=bad&via={}", kakao.id),
    ))
    .await;
    assert_eq!(logins.via_of("quasarzone"), None);
    assert!(
        f.state
            .store()
            .recent_activity(20)
            .unwrap()
            .iter()
            .any(|a| a.kind == "login_via")
    );
}
