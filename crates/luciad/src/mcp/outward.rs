//! 메일 보내기 카드: 사람 없는 실행이 카드 길로만 받은 것(결정 0078 A3-나 1절, [`crate::outward`])과 예전 승인 카드 길.

use lucia_precheck::google::assist::OutgoingMail;

use super::{AssistAccess, RunGrants};
use crate::bounds::Item;

/// `mail_send`의 카드: 갈래·등급으로는 없고 밖으로 나가는 카드 길로만 받은 사람 없는 실행(결정 0078 A3-나 1절,
/// [`RunGrants::outward_only`])은 [`mail_send_unattended`]로 멈춤·문지기를 지난다. 미룬 것은 아침에 올린다. 대화와
/// 원래 메일 보내기를 가진 실행(맡긴 후속 조치·작업)은 예전 승인 카드 길 그대로다(문지기 없음).
pub(super) fn request_mail_card(
    a: &AssistAccess,
    mail: &OutgoingMail,
    run: Option<&str>,
    grants: RunGrants,
) -> String {
    if grants.outward_only("mail_send") {
        return mail_send_unattended(a, mail, run);
    }
    let id = {
        let Ok(store) = a.store.lock() else {
            return "저장소를 쓸 수 없다.".into();
        };
        match crate::approvals::request_mail_send(
            &store,
            mail,
            run,
            a.approval_ttl,
            chrono::Utc::now(),
        ) {
            Ok(id) => {
                // 권한 모드(결정 0040): 해제이고 사람이 대화 중이면 카드 없이 데스크가 바로 보낸다.
                let auto = crate::security::auto_approve(
                    &store,
                    crate::approvals::KIND_MAIL_SEND,
                    grants.human,
                );
                if auto {
                    crate::security::mark_auto(&store, &id);
                }
                (id, auto)
            }
            Err(why) => return format!("요청하지 않았다: {why}"),
        }
    };
    let (id, auto) = id;
    if a.posts.send(id.clone()).is_err() {
        return "승인 데스크가 멈춰 있어 카드를 올리지 못했다. 사용자에게 알리라.".into();
    }
    crate::security::requested_note(
        auto,
        &format!(
            "승인 요청을 올렸다(요청 {id}). 아직 보내지 않았다. 사용자가 Discord 카드에서 [보내기]를 누르면 데몬이 보내고, 결과는 카드에 표시된다. 사용자에게 카드를 확인해 달라고 보고하라."
        ),
    )
}

/// 사람 없는 실행의 `mail_send`: 멈춤이면 하지 않고, 문지기(열쇠: 받는 사람 전부)를 지나 카드만 올린다.
/// 권한 모드 해제여도 카드 없이 보내지 않는다(사람이 대화 중이 아니다).
pub(super) fn mail_send_unattended(
    a: &AssistAccess,
    mail: &OutgoingMail,
    run: Option<&str>,
) -> String {
    let now = chrono::Utc::now();
    let id = {
        let Ok(store) = a.store.lock() else {
            return "저장소를 쓸 수 없다.".into();
        };
        let key = crate::outward::mail_key(&mail.to, &mail.cc);
        let kept = match crate::outward::admit(
            &store,
            a.tz,
            Item::MailSend,
            &key,
            "mail_send",
            run,
            now,
        ) {
            Ok(k) => k,
            Err(text) => return format!("요청하지 않았다. {text}"),
        };
        let expires = crate::outward::expires(&store, a.tz, kept.as_ref(), now);
        match crate::approvals::request_mail_send_with(
            &store,
            mail,
            run,
            expires,
            |p| crate::outward::mark(p, kept.as_ref(), run),
            now,
        ) {
            Ok(id) => {
                if let Some(k) = &kept {
                    k.tag(&store, &id, now);
                    if k.deferred {
                        return format!("아직 보내지 않았다. {}", crate::asks::DEFERRED_TEXT);
                    }
                }
                id
            }
            Err(why) => return format!("요청하지 않았다: {why}"),
        }
    };
    if a.posts.send(id.clone()).is_err() {
        return "승인 데스크가 멈춰 있어 카드를 올리지 못했다. 보고에 남긴다.".into();
    }
    format!(
        "승인 카드를 올렸다(요청 {id}). 아직 보내지 않았다. 사용자가 카드에서 [보내기]를 누르면 데몬이 보낸다. {}",
        crate::asks::POSTED_TEXT
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use lucia_store::Store;
    use std::sync::{Arc, Mutex};

    fn access() -> (AssistAccess, tokio::sync::mpsc::UnboundedReceiver<String>) {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let dir = std::env::temp_dir().join(format!(
            "lucia-outward-mail-{}",
            uuid::Uuid::new_v4().simple()
        ));
        let creds = Arc::new(crate::credentials::Credentials::new(
            dir,
            crate::mask::global().clone(),
        ));
        let http = reqwest::Client::new();
        let google = crate::google_auth::GoogleAuth::new(creds, http.clone());
        // 닿지 않는 주소: 카드를 만드는 동안 Google을 부르지 않는다.
        let assist = Arc::new(lucia_precheck::google::assist::GoogleAssist::new(
            http,
            google.clone(),
            "http://127.0.0.1:9/gmail",
            "http://127.0.0.1:9/calendar",
        ));
        let (posts, rx) = tokio::sync::mpsc::unbounded_channel();
        (
            AssistAccess {
                google,
                assist,
                store: Arc::new(Mutex::new(Store::open_in_memory().unwrap())),
                posts,
                approval_ttl: chrono::Duration::minutes(5),
                tz: chrono_tz::Asia::Seoul,
            },
            rx,
        )
    }

    fn mail(to: &str, body: &str) -> OutgoingMail {
        OutgoingMail {
            from: "me@example.com".into(),
            from_name: None,
            reply_to: None,
            to: vec![to.into(), "b@example.com".into()],
            cc: vec!["c@example.com".into()],
            subject: "회의 자료".into(),
            body: body.into(),
            in_reply_to: None,
            references: None,
            thread_id: None,
        }
    }

    /// 결정 0078 A3-나 1절: 사람 없는 실행의 메일 보내기는 카드로만. 카드에는 받는 사람 전부·제목·본문 앞 600자와
    /// 전체 길이·외부 글 표시가 있고 [앞으로]는 없다. 거절한 받는 사람에게는 다시 묻지 않고, 자율 멈춤이면 카드도 없다.
    #[tokio::test]
    async fn unattended_mail_goes_only_through_a_card() {
        let (a, mut rx) = access();
        crate::situation::mark_tainted("briefing-m1");
        let body = "가".repeat(900);
        let out = mail_send_unattended(&a, &mail("a@example.com", &body), Some("briefing-m1"));
        assert!(out.contains("아직 보내지 않았다"), "{out}");
        let id = rx.try_recv().unwrap();
        let approval = a.store.lock().unwrap().approval(&id).unwrap().unwrap();
        assert_eq!(approval.payload["unattended"]["tainted"], true);
        assert_eq!(approval.payload["defer_quiet"], true);
        assert!(approval.expires_at > chrono::Utc::now() + chrono::Duration::hours(11));
        let card = crate::outward::finish_card(
            &approval,
            crate::approvals::mail_card(
                &approval,
                lucia_core::ConversationId("dm".into()),
                a.tz,
                crate::approvals::CardState::Open,
            ),
        );
        let all = format!(
            "{}\n{}",
            card.fields
                .iter()
                .map(|f| format!("{}: {}", f.name, f.value))
                .collect::<Vec<_>>()
                .join("\n"),
            card.body
        );
        for want in [
            "a\\@example",
            "b\\@example",
            "c\\@example",
            "회의 자료",
            "900자",
        ] {
            assert!(all.contains(want), "{want}: {all}");
        }
        assert!(!card.body.contains(&"가".repeat(601)), "본문은 앞 600자만");
        assert!(
            card.body.contains("밖에서 온 글"),
            "외부 글 표시: {}",
            card.body
        );
        assert!(card.buttons.iter().all(|b| !b.action.ends_with(":always")));
        // 거절하면 같은 받는 사람(순서가 달라도)에게는 다시 묻지 않는다.
        {
            let store = a.store.lock().unwrap();
            crate::asks::note_refusal(&store, &approval, chrono::Utc::now());
        }
        let mut again = mail("b@example.com", "다시");
        again.to = vec!["B@example.com".into(), "a@example.com".into()];
        let out = mail_send_unattended(&a, &again, Some("briefing-m2"));
        assert!(out.contains("거절"), "{out}");
        assert!(rx.try_recv().is_err());
        // 자율 멈춤이면 스스로 시작한 실행은 카드도 없다.
        crate::bounds::set_paused(&a.store.lock().unwrap(), true, "시험", chrono::Utc::now())
            .unwrap();
        let out = mail_send_unattended(&a, &mail("z@example.com", "x"), Some("think-do-m3"));
        assert!(out.contains("자율 멈춤"), "{out}");
        assert!(rx.try_recv().is_err());
    }

    /// 메일 보내기를 원래 가진 실행(대화에서 건 후속 조치)은 예전 승인 카드 길 그대로다: 같은 받는 사람의 거절 기억이
    /// 있어도 카드를 올리고, 문지기 꼬리표·사람 없는 실행 표시가 없다. 카드 길로만 받은 브리핑은 문지기를 지난다.
    #[tokio::test]
    async fn runs_that_own_mail_send_keep_the_old_card_path() {
        use crate::agent::RunProfile;
        let (a, mut rx) = access();
        let followup = RunProfile::Followup.grants();
        let background = RunProfile::Background.grants();
        assert!(followup.allows("mail_send") && !followup.outward_only("mail_send"));
        assert!(background.allows("mail_send") && background.outward_only("mail_send"));
        assert!(!RunProfile::Task.grants().outward_only("mail_send"));
        assert!(!RunProfile::Chat.grants().outward_only("mail_send"));
        assert!(!background.for_script().outward_only("mail_send"));
        // 브리핑이 카드 길로 청하고 사용자가 거절한다.
        let out = request_mail_card(
            &a,
            &mail("a@example.com", "x"),
            Some("briefing-m4"),
            background,
        );
        assert!(out.contains("아직 보내지 않았다"), "{out}");
        let id = rx.try_recv().unwrap();
        let refused = a.store.lock().unwrap().approval(&id).unwrap().unwrap();
        assert!(a.store.lock().unwrap().ask_card(&id).unwrap().is_some());
        crate::asks::note_refusal(&a.store.lock().unwrap(), &refused, chrono::Utc::now());
        let out = request_mail_card(
            &a,
            &mail("a@example.com", "y"),
            Some("briefing-m5"),
            background,
        );
        assert!(out.contains("거절"), "{out}");
        assert!(rx.try_recv().is_err());
        // 후속 조치는 같은 받는 사람에게도 예전처럼 카드를 올린다.
        let out = request_mail_card(
            &a,
            &mail("a@example.com", "z"),
            Some("followup-m6"),
            followup,
        );
        assert!(out.contains("승인 요청을 올렸다"), "{out}");
        let id = rx.try_recv().unwrap();
        let approval = a.store.lock().unwrap().approval(&id).unwrap().unwrap();
        assert!(a.store.lock().unwrap().ask_card(&id).unwrap().is_none());
        assert!(
            approval.payload.get("unattended").is_none(),
            "{}",
            approval.payload
        );
        assert!(approval.expires_at < chrono::Utc::now() + chrono::Duration::minutes(6));
    }
}
