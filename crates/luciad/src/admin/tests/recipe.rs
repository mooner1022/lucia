//! 관리 화면 "로그인"의 레시피 구역(결정 0080 C2): 자료와 지우기·다시 써 보기 처리기.

use super::*;

#[tokio::test]
async fn logins_page_shows_recipes_and_retries_or_deletes_them() {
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
    let recipe = async || page_json(&f, "/logins").await["extra"]["accounts"][0]["recipe"].clone();
    // 내장 사이트는 시작할 때 내장 레시피가 생긴다.
    let r = recipe().await;
    assert_eq!(
        (r["badge"].as_str(), r["source_label"].as_str()),
        (Some("쓰는 중"), Some("내장"))
    );
    assert_eq!(r["can_retry"], false);
    // 두 번 이어 실패하면 확인 필요.
    for _ in 0..2 {
        f.state
            .store()
            .login_recipe_failed("quasarzone", "2번째 단계: 칸이 없다", chrono::Utc::now())
            .unwrap();
    }
    let r = recipe().await;
    assert_eq!(
        (r["badge"].as_str(), r["tone"].as_str()),
        (Some("확인 필요"), Some("bad"))
    );
    assert_eq!(r["can_retry"], true);
    assert_eq!(r["fail_note"], "2번째 단계: 칸이 없다");
    let send = async |path: &str| {
        let r = f.send(post(path, true, &format!("csrf={CSRF}"))).await;
        assert_eq!(location(&r), "/logins", "{path}");
    };
    send("/logins/quasarzone/recipe/retry").await;
    let r = recipe().await;
    assert_eq!(
        (r["badge"].as_str(), r["fail_text"].as_str()),
        (Some("쓰는 중"), Some(""))
    );
    send("/logins/quasarzone/recipe/delete").await;
    let r = recipe().await;
    assert_eq!(
        (r["has"].as_bool(), r["badge"].as_str()),
        (Some(false), Some("없음"))
    );
    // 없는 레시피를 지우거나 모르는 계정이어도 화면으로 돌아간다.
    send("/logins/quasarzone/recipe/delete").await;
    send("/logins/no..such/recipe/retry").await;
    let acts: Vec<String> = f
        .state
        .store()
        .recent_activity(20)
        .unwrap()
        .into_iter()
        .map(|a| a.kind)
        .collect();
    assert!(
        acts.iter().filter(|k| *k == "login_recipe").count() >= 2,
        "{acts:?}"
    );
}
