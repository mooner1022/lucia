//! `login_recipe`(결정 0080 C2): 사람이 대화 중이 아니면 녹화하지 않는다(브라우저를 건드리지 않는다).

use super::*;

#[tokio::test]
async fn recordings_are_refused_without_a_person_in_the_conversation() {
    let s = setup(Duration::from_millis(50));
    let args = crate::mcp::LoginRecipe {
        action: "start".into(),
        site: Some("quasarzone".into()),
        ..crate::mcp::LoginRecipe::default()
    };
    // 부른 실행을 모를 때와 사람 없는 실행일 때 모두 거절한다.
    let out = s.tools.login_recipe(&args, None).await;
    assert!(
        matches!(&out, Reply::Note(t) if t.contains("사용자가 대화 중일 때만")),
        "{out:?}"
    );
    let out = crate::delegation::CALLER
        .scope(
            unattended(),
            s.tools.login_recipe(&args, Some("followup-grant-test")),
        )
        .await;
    assert!(
        matches!(&out, Reply::Note(t) if t.contains("사용자가 대화 중일 때만")),
        "{out:?}"
    );
    assert!(
        s.browser.calls.lock().unwrap().is_empty(),
        "{:?}",
        s.browser.calls.lock().unwrap()
    );
}
