//! 로그인 레시피 확인 카드(결정 0080 C2): 비밀번호가 들어가는 곳과 바뀌는 것을 보이고, 승인은 한 번만,
//! 거절하면 받아 둔 값을 버리게 한다.

use super::*;

#[derive(Default)]
struct FakeRecipe {
    confirmed: Mutex<Vec<String>>,
    closed: Mutex<Vec<String>>,
}

impl SiteLoginExec for FakeRecipe {
    fn login_saved<'a>(
        &'a self,
        _site: &'a str,
    ) -> crate::browser::BoxFut<'a, Result<crate::browser::logins::SavedLogin, String>> {
        Box::pin(async { Err("쓰지 않는다".to_owned()) })
    }
    fn submit_code<'a>(
        &'a self,
        _site: &'a str,
        _code: &'a str,
    ) -> crate::browser::BoxFut<'a, Result<String, String>> {
        Box::pin(async { Err("쓰지 않는다".to_owned()) })
    }
    fn submit_input(
        self: Arc<Self>,
        _token: &str,
        _username: String,
        _password: String,
        _save: bool,
    ) -> Result<String, String> {
        Err("쓰지 않는다".to_owned())
    }
    fn cancel_input(&self, _token: &str) {}
    fn confirm_recipe<'a>(
        &'a self,
        payload: &'a serde_json::Value,
    ) -> crate::browser::BoxFut<'a, Result<String, String>> {
        self.confirmed
            .lock()
            .unwrap()
            .push(payload["hash"].as_str().unwrap_or_default().to_owned());
        Box::pin(async { Ok("로그인 레시피를 저장했습니다.".to_owned()) })
    }
    fn recipe_closed(&self, account: &str) {
        self.closed.lock().unwrap().push(account.to_owned());
    }
}

#[tokio::test]
async fn login_recipe_cards_show_where_the_password_goes_and_save_once() {
    let mut s = setup(None, Some(CONV));
    let exec = Arc::new(FakeRecipe::default());
    s.desk
        .set_kind(crate::approvals::recipe_kind::LoginRecipeKind {
            exec: Some(exec.clone()),
        });
    let request = |s: &Setup, replaces: bool| {
        let id = Uuid::new_v4().simple().to_string();
        s.desk
            .store
            .lock()
            .unwrap()
            .create_approval(
                &NewApproval {
                    id: id.clone(),
                    kind: crate::approvals::KIND_LOGIN_RECIPE.into(),
                    payload: serde_json::json!({
                        "account": "sso.school.ac.kr",
                        "site_name": "학교",
                        "origin": "https://sso.school.ac.kr",
                        "steps": [],
                        "hash": "h1",
                        "lines": ["① https://sso.school.ac.kr/login 을(를) 연다", "② 비밀번호를 넣는다(로그인 폼)"],
                        "password_host": "auth.idp-example.net",
                        "replaces": replaces,
                        "held": false,
                    }),
                    summary: "로그인 레시피 → 학교".into(),
                    run_id: None,
                    expires_at: Utc::now() + chrono::Duration::hours(1),
                },
                Utc::now(),
            )
            .unwrap();
        id
    };
    let id = request(&s, true);
    s.desk.post_card(&id).await;
    let card = s.handle.cards()[0].clone();
    assert_eq!(card.card.title, "로그인 레시피 확인");
    assert!(
        shown(&card.card.headline).contains("지금 것을 바꿉니다"),
        "{}",
        card.card.headline
    );
    let field = |name: &str| {
        card.card
            .fields
            .iter()
            .find(|f| f.name == name)
            .map(|f| shown(&f.value))
    };
    assert_eq!(
        field("비밀번호가 들어가는 곳").as_deref(),
        Some("auth.idp-example.net")
    );
    assert!(field("단계").unwrap().contains("비밀번호를 넣는다"));
    assert!(field("바뀌는 것").is_some());
    assert_eq!(card.card.buttons[0].label, "저장");

    s.press("42", &card.message_ref, &action(&id, true)).await;
    s.press("42", &card.message_ref, &action(&id, true)).await;
    assert_eq!(*exec.confirmed.lock().unwrap(), ["h1"], "한 번만");
    assert_eq!(
        s.handle.cards()[0].closed.clone().unwrap().tone,
        CardTone::Success
    );
    assert!(exec.closed.lock().unwrap().is_empty());

    // 새 레시피는 "바꾼다"를 적지 않는다. 거절하면 저장하지 않고 받아 둔 값을 버리게 한다.
    let other = request(&s, false);
    s.desk.post_card(&other).await;
    let card = s.handle.cards()[1].clone();
    assert!(!shown(&card.card.headline).contains("지금 것을 바꿉니다"));
    assert!(!card.card.fields.iter().any(|f| f.name == "바뀌는 것"));
    s.press("42", &card.message_ref, &action(&other, false))
        .await;
    assert_eq!(
        exec.confirmed.lock().unwrap().len(),
        1,
        "거절하면 저장하지 않는다"
    );
    assert_eq!(*exec.closed.lock().unwrap(), ["sso.school.ac.kr"]);
}
