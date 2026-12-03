//! 2단계 수단(결정 0080, C2-나): TOTP·메일로 코드 단계를 넘고, 넘지 못하면 사람이 있을 때만 카드로 묻는다.
//! 시간은 멈춘 tokio 시계와 그에 맞춰 흐르는 가짜 시각으로 센다(기다림이 실제로 걸리지 않는다).

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use chrono::TimeZone as _;

use super::*;
use crate::browser::logins::factors::{FAKE_NOW, MailCodes, totp_credential};

/// 시험용 TOTP 비밀(RFC 6238 부록 B의 것. 실제 비밀이 아니다).
const SECRET: &str = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";

/// 시험의 시각을 `at`부터 흐르게 한다(멈춘 tokio 시계를 따른다).
fn clock_at(at: DateTime<Utc>) {
    FAKE_NOW.with(|c| c.set(Some((at, tokio::time::Instant::now()))));
}

/// 30초 칸의 시작에서 `secs`초 지난 시각.
fn step_start_plus(secs: i64) -> DateTime<Utc> {
    let base = Utc.with_ymd_and_hms(2026, 12, 3, 10, 0, 0).unwrap(); // 칸의 시작(30으로 나뉜다)
    base + Duration::seconds(secs)
}

fn code_at(at: DateTime<Utc>, steps_later: i64) -> String {
    crate::totp::code_for_step(SECRET, crate::totp::step_of(at.timestamp()) + steps_later).unwrap()
}

#[derive(Default)]
struct FakeMail {
    off: AtomicBool,
    /// 차례로 돌려줄 답(없으면 `None`).
    answers: Mutex<std::collections::VecDeque<Option<String>>>,
    calls: AtomicUsize,
    /// 받은 (발신자, since).
    asked: Mutex<Vec<(String, DateTime<Utc>)>>,
    /// 물을 때 브라우저를 붙잡고 있었는가.
    held: Mutex<Vec<bool>>,
    logins: Mutex<Option<Arc<SiteLogins>>>,
}

impl MailCodes for FakeMail {
    fn ready(&self) -> bool {
        !self.off.load(Ordering::SeqCst)
    }
    fn code_from<'a>(
        &'a self,
        sender: &'a str,
        since: DateTime<Utc>,
    ) -> BoxFut<'a, Result<Option<String>, String>> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.asked.lock().unwrap().push((sender.to_owned(), since));
        if let Some(l) = self.logins.lock().unwrap().as_ref() {
            self.held.lock().unwrap().push(l.code_pending());
        }
        let next = self.answers.lock().unwrap().pop_front().flatten();
        Box::pin(async move { Ok(next) })
    }
}

/// 저장된 로그인이 있는 퀘이사존 계정과 수단.
async fn ready(order: &str, sender: &str, totp: bool) -> (Setup, Arc<FakeMail>) {
    let s = setup();
    let site = s.logins.site("quasarzone").unwrap();
    s.logins.save(&site, "me", "pw-보관-1").await.unwrap();
    s.logins.set_factors("quasarzone", order, sender).unwrap();
    if totp {
        s.logins
            .set_totp_secret("quasarzone", SECRET)
            .await
            .unwrap();
    }
    let mail = Arc::new(FakeMail::default());
    *mail.logins.lock().unwrap() = Some(s.logins.clone());
    s.logins.set_mail(mail.clone());
    (s, mail)
}

fn queue(s: &Setup, results: Vec<LoginResult>) {
    let mut q = s.browser.logins.lock().unwrap();
    for r in results {
        q.push_back(Ok(r));
    }
}

fn needs_code() -> LoginResult {
    LoginResult::NeedsCode {
        hint: "인증 번호".into(),
    }
}

/// 넣은 코드들(비밀번호 다음 것들).
fn codes(s: &Setup) -> Vec<String> {
    s.browser.passwords.lock().unwrap()[1..].to_vec()
}

fn activity(s: &Setup) -> String {
    s.store
        .lock()
        .unwrap()
        .recent_activity(100)
        .unwrap()
        .iter()
        .map(|a| a.summary.clone())
        .collect::<Vec<_>>()
        .join("\n")
}

/// 이 글이 저장소(승인·활동·에피소드·설정)와 알림 어디에도 없다.
fn nowhere(s: &Setup, secret: &str) {
    let store = s.store.lock().unwrap();
    for a in store.recent_approvals(100).unwrap() {
        assert!(
            !serde_json::to_string(&a).unwrap().contains(secret),
            "승인 요청"
        );
    }
    for a in store.recent_activity(100).unwrap() {
        assert!(!a.summary.contains(secret), "활동: {}", a.summary);
    }
    for e in store.search_episodes("로그인", 50).unwrap() {
        assert!(!e.body.contains(secret), "에피소드");
    }
    for (k, v) in store.settings_with_prefix("").unwrap() {
        assert!(!v.contains(secret) && !k.contains(secret), "설정 {k}");
    }
    let accounts = serde_json::to_string(&store.site_accounts().unwrap()).unwrap();
    assert!(!accounts.contains(secret), "계정 표");
    drop(store);
    for n in s.notes.0.lock().unwrap().iter() {
        assert!(!n.contains(secret), "알림: {n}");
    }
    let status = serde_json::to_string(&s.logins.status()).unwrap();
    assert!(!status.contains(secret), "상태");
}

#[tokio::test(start_paused = true)]
async fn totp_passes_the_code_step_without_a_card() {
    let (mut s, _) = ready("totp", "", true).await;
    let at = step_start_plus(3);
    clock_at(at);
    queue(&s, vec![needs_code(), LoginResult::LoggedIn]);
    let out = s.logins.login_saved("quasarzone").await.unwrap();
    assert!(
        matches!(&out, SavedLogin::LoggedIn(n) if n.contains("TOTP로 2단계를 넘었다")),
        "{out:?}"
    );
    assert_eq!(codes(&s), [code_at(at, 0)], "지금 칸의 코드를 넣는다");
    assert!(s.posts.try_recv().is_err(), "카드를 올리지 않는다");
    assert!(!s.logins.code_pending(), "끝나면 브라우저를 놓는다");
    let status = s.logins.status().remove(0);
    assert_eq!(status.state, SessionState::Ok);
    assert!(status.factors.totp && status.factors.factors == ["totp"]);
    assert!(activity(&s).contains("TOTP로 2단계를 넘었다"));
    nowhere(&s, SECRET);
    nowhere(&s, &code_at(at, 0));
    assert!(
        !s.secrets.0.lock().unwrap()["site-quasarzone"].contains(SECRET),
        "TOTP 비밀은 비밀번호의 자격 증명에 넣지 않는다"
    );
    assert_eq!(
        s.secrets.0.lock().unwrap()[&totp_credential("site-quasarzone")],
        SECRET
    );
}

#[tokio::test(start_paused = true)]
async fn totp_waits_for_the_next_step_when_under_five_seconds_remain() {
    let (s, _) = ready("totp", "", true).await;
    let at = step_start_plus(27);
    clock_at(at);
    queue(&s, vec![needs_code(), LoginResult::LoggedIn]);
    let begun = tokio::time::Instant::now();
    s.logins.login_saved("quasarzone").await.unwrap();
    assert_eq!(codes(&s), [code_at(at, 1)], "다음 칸의 코드");
    assert!(begun.elapsed() >= std::time::Duration::from_secs(3));
}

#[tokio::test(start_paused = true)]
async fn a_refused_totp_is_tried_once_more_on_the_next_step_then_the_card_asks() {
    let (mut s, _) = ready("totp", "", true).await;
    let at = step_start_plus(10);
    clock_at(at);
    queue(
        &s,
        vec![
            needs_code(),
            LoginResult::Rejected("인증 번호가 다릅니다".into()),
            LoginResult::Rejected("인증 번호가 다릅니다".into()),
        ],
    );
    let out = s.logins.login_saved("quasarzone").await.unwrap();
    let SavedLogin::NeedsCode(note) = out else {
        panic!("{out:?}")
    };
    assert!(
        note.contains("TOTP") && note.contains("카드의 [코드 입력]"),
        "{note}"
    );
    assert_eq!(
        codes(&s),
        [code_at(at, 0), code_at(at, 1)],
        "다음 칸을 기다려 한 번만 다시"
    );
    let card = s
        .store
        .lock()
        .unwrap()
        .approval(&s.posts.try_recv().unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(card.kind, KIND_LOGIN_CODE);
    assert!(s.logins.code_pending(), "카드의 코드를 기다린다");
    assert!(activity(&s).contains("TOTP가 거절돼 카드로 묻는다"));
    assert_absent_from_store(&s, SECRET, false);
    assert_absent_from_store(&s, &code_at(at, 1), false);
}

#[tokio::test(start_paused = true)]
async fn a_refused_totp_then_a_good_one_logs_in() {
    let (s, _) = ready("totp", "", true).await;
    clock_at(step_start_plus(1));
    queue(
        &s,
        vec![
            needs_code(),
            LoginResult::Rejected("다릅니다".into()),
            LoginResult::LoggedIn,
        ],
    );
    assert!(matches!(
        s.logins.login_saved("quasarzone").await.unwrap(),
        SavedLogin::LoggedIn(_)
    ));
}

#[tokio::test(start_paused = true)]
async fn mail_codes_are_waited_for_and_read_from_the_sender_since_the_login() {
    let (mut s, mail) = ready("mail", "@bank.example", false).await;
    let at = step_start_plus(0);
    clock_at(at);
    mail.answers
        .lock()
        .unwrap()
        .extend([None, None, Some("482913".to_owned())]);
    queue(&s, vec![needs_code(), LoginResult::LoggedIn]);
    let out = s.logins.login_saved("quasarzone").await.unwrap();
    assert!(
        matches!(&out, SavedLogin::LoggedIn(n) if n.contains("메일의 코드로 2단계를 넘었다")),
        "{out:?}"
    );
    assert_eq!(codes(&s), ["482913"]);
    assert_eq!(mail.calls.load(Ordering::SeqCst), 3, "10초마다 다시 본다");
    let asked = mail.asked.lock().unwrap().clone();
    assert!(
        asked
            .iter()
            .all(|(who, since)| who == "@bank.example" && *since == at - Duration::seconds(30))
    );
    assert!(
        mail.held.lock().unwrap().iter().all(|h| *h),
        "기다리는 동안 브라우저를 붙잡는다"
    );
    assert!(!s.logins.code_pending());
    assert!(s.posts.try_recv().is_err());
    assert!(activity(&s).contains("메일의 코드로 2단계를 넘었다"));
    nowhere(&s, "482913");
}

#[tokio::test(start_paused = true)]
async fn mail_gives_up_after_three_minutes_and_the_next_factor_runs() {
    let (s, mail) = ready("mail_totp", "otp@bank.example", true).await;
    let at = step_start_plus(2);
    clock_at(at);
    queue(&s, vec![needs_code(), LoginResult::LoggedIn]);
    let begun = tokio::time::Instant::now();
    let out = s.logins.login_saved("quasarzone").await.unwrap();
    assert!(
        matches!(&out, SavedLogin::LoggedIn(n) if n.contains("TOTP")),
        "{out:?}"
    );
    let waited = begun.elapsed();
    assert!(
        waited >= std::time::Duration::from_secs(170)
            && waited <= std::time::Duration::from_secs(200),
        "{waited:?}"
    );
    assert!(mail.calls.load(Ordering::SeqCst) >= 18);
    assert!(activity(&s).contains("코드 메일이 오지 않았다"));
}

#[tokio::test(start_paused = true)]
async fn without_gmail_the_mail_factor_is_skipped_and_the_card_asks() {
    let (mut s, mail) = ready("mail", "@bank.example", false).await;
    mail.off.store(true, Ordering::SeqCst);
    clock_at(step_start_plus(0));
    queue(&s, vec![needs_code()]);
    let out = s.logins.login_saved("quasarzone").await.unwrap();
    assert!(
        matches!(&out, SavedLogin::NeedsCode(n) if n.contains("Gmail이 연결돼 있지 않다")),
        "{out:?}"
    );
    assert_eq!(mail.calls.load(Ordering::SeqCst), 0);
    assert!(
        s.posts.try_recv().is_ok(),
        "사람이 승인한 재로그인은 카드로 묻는다"
    );
}

#[tokio::test(start_paused = true)]
async fn unattended_relogins_do_not_post_a_card_when_the_factors_fail() {
    let (mut s, _) = ready("totp", "", true).await;
    clock_at(step_start_plus(5));
    queue(
        &s,
        vec![
            needs_code(),
            LoginResult::Rejected("x".into()),
            LoginResult::Rejected("x".into()),
        ],
    );
    let err = s
        .logins
        .login_delegated("quasarzone", "로그인 위임(페이지 감시)")
        .await
        .unwrap_err();
    assert!(err.contains("사람 필요"), "{err}");
    assert!(
        s.posts.try_recv().is_err(),
        "사람이 없으면 카드를 올리지 않는다"
    );
    assert!(!s.logins.code_pending(), "브라우저를 붙잡지 않는다");
    let status = s.logins.status().remove(0);
    assert_eq!(status.state, SessionState::NeedsHuman);
    assert!(activity(&s).contains("사람이 없어 카드를 올리지 않음"));
    nowhere(&s, SECRET);
}

#[tokio::test(start_paused = true)]
async fn delegated_relogins_with_a_person_present_still_ask_by_card() {
    let (mut s, _) = ready("totp", "", true).await;
    clock_at(step_start_plus(5));
    queue(
        &s,
        vec![
            needs_code(),
            LoginResult::Rejected("x".into()),
            LoginResult::Rejected("x".into()),
        ],
    );
    let out = crate::delegation::CALLER
        .scope(
            crate::delegation::Caller {
                run: "chat-1".into(),
                human: true,
            },
            s.logins
                .login_delegated("quasarzone", "권한 모드 해제(대화 중)"),
        )
        .await
        .unwrap();
    assert!(matches!(out, SavedLogin::NeedsCode(_)), "{out:?}");
    assert!(s.posts.try_recv().is_ok());
}

#[tokio::test(start_paused = true)]
async fn accounts_without_factors_keep_todays_card_on_every_path() {
    let s = setup();
    let site = s.logins.site("quasarzone").unwrap();
    s.logins.save(&site, "me", "pw").await.unwrap();
    let mut s = s;
    queue(&s, vec![needs_code()]);
    let out = s
        .logins
        .login_delegated("quasarzone", "로그인 위임(페이지 감시)")
        .await
        .unwrap();
    assert!(matches!(out, SavedLogin::NeedsCode(_)), "{out:?}");
    assert!(s.posts.try_recv().is_ok(), "전과 같이 카드");
    assert_eq!(
        s.logins.status()[0].factors,
        factors::FactorStatus::default()
    );
}

#[tokio::test(start_paused = true)]
async fn a_typed_login_passes_by_totp_and_says_so() {
    let (mut s, _) = ready("totp", "", true).await;
    s.logins
        .forget_saved(&s.logins.site("quasarzone").unwrap())
        .await
        .unwrap();
    clock_at(step_start_plus(4));
    s.logins.request("quasarzone", "시험", None).await.unwrap();
    let token = token_from(&s.notes.0.lock().unwrap()[0]);
    queue(&s, vec![needs_code(), LoginResult::LoggedIn]);
    let out = s
        .logins
        .form_submit(&token, "me", "typed-pw-77", true)
        .await;
    let FormOutcome::Done { note, .. } = out else {
        panic!("{out:?}")
    };
    assert!(note.contains("TOTP로 2단계를 넘었다"), "{note}");
    assert!(s.posts.try_recv().is_err());
    assert!(s.logins.has_saved("quasarzone"));
    assert!(
        s.notes
            .0
            .lock()
            .unwrap()
            .last()
            .unwrap()
            .contains("TOTP로 2단계를 넘었다")
    );
    nowhere(&s, "typed-pw-77");
    nowhere(&s, SECRET);
}

#[tokio::test]
async fn factors_and_the_totp_secret_are_set_checked_and_forgotten() {
    let s = setup();
    let l = &s.logins;
    assert!(
        l.set_factors("quasarzone", "sms", "").is_err(),
        "모르는 순서"
    );
    assert!(
        l.set_factors("quasarzone", "mail", "").is_err(),
        "메일 수단에는 발신자가 있어야 한다"
    );
    assert!(l.set_factors("quasarzone", "card", "은행 <a@b.c>").is_err());
    assert!(l.set_factors("없는-계정", "card", "").is_err());
    l.set_factors("quasarzone", "totp_mail", "@bank.example")
        .unwrap();
    let f = l.status().remove(0).factors;
    assert_eq!(
        (f.factors, f.mail_sender.as_str(), f.totp),
        (
            vec!["totp".to_owned(), "mail".to_owned()],
            "@bank.example",
            false
        )
    );

    // TOTP 비밀: 거절 글에 받은 값이 없고, 들어 있는지만 보인다.
    let e = l
        .set_totp_secret(
            "quasarzone",
            &format!("otpauth://totp/x?secret={SECRET}&digits=8"),
        )
        .await
        .unwrap_err();
    assert!(!e.contains(SECRET), "{e}");
    assert!(l.set_totp_secret("quasarzone", "짧은").await.is_err());
    l.set_totp_secret(
        "quasarzone",
        &format!(
            "otpauth://totp/Bank:me?secret={}&issuer=Bank",
            SECRET.to_lowercase()
        ),
    )
    .await
    .unwrap();
    assert!(l.status().remove(0).factors.totp);
    assert_eq!(
        s.secrets.0.lock().unwrap()[&totp_credential("site-quasarzone")],
        SECRET
    );

    // 저장하지 않기로 한 로그인(비밀번호만 지움)은 TOTP 비밀을 지우지 않는다.
    let site = l.site("quasarzone").unwrap();
    l.save(&site, "me", "pw").await.unwrap();
    l.forget_saved(&site).await.unwrap();
    assert!(l.status().remove(0).factors.totp);

    // 지우기와 잊기.
    assert!(l.remove_totp_secret("quasarzone").await.unwrap());
    assert!(!l.remove_totp_secret("quasarzone").await.unwrap());
    l.set_totp_secret("quasarzone", SECRET).await.unwrap();
    l.forget("quasarzone").await.unwrap();
    let f = l.status().remove(0).factors;
    assert_eq!(
        f,
        factors::FactorStatus::default(),
        "잊으면 TOTP 비밀도 수단도 지운다"
    );
    assert!(s.secrets.0.lock().unwrap().is_empty());
    nowhere(&s, SECRET);
}

#[tokio::test]
async fn forgetting_a_generic_account_removes_its_totp_secret() {
    let s = setup();
    let id = "sso.example.ac.kr";
    crate::browser::logins::seed_saved(&s.store.lock().unwrap(), id, "site-sso-1", "me");
    s.logins.set_factors(id, "totp", "").unwrap();
    s.logins.set_totp_secret(id, SECRET).await.unwrap();
    assert!(s.secrets.0.lock().unwrap().contains_key("site-sso-1-totp"));
    s.logins.forget(id).await.unwrap();
    assert!(!s.secrets.0.lock().unwrap().contains_key("site-sso-1-totp"));
    assert!(
        s.store
            .lock()
            .unwrap()
            .site_account_factors(id)
            .unwrap()
            .is_none()
    );
}
