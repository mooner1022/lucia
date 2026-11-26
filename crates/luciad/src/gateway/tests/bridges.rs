//! 메신저 브리지(결정 0072)의 시험: 실제 WebSocket으로 붙어 발급·hello·받기·보내기·다시 받기·라우터·HTTP 파일·공통 계약을
//! 본다.

use super::desk::{get, http, json_of};
use super::*;

use axum::body::Body;
use lucia_channel::memory::MemoryChannel;

const OWNER: &str = "민수";

/// 브리지 클라이언트(`kakao`)를 발급하고 토큰을 돌려준다.
fn issue_bridge(st: &Arc<Mutex<Store>>, id: &str, owner: Option<&str>, scopes: &[&str]) -> String {
    issue_platform(st, id, "kakao", owner, scopes)
}

fn issue_platform(
    st: &Arc<Mutex<Store>>,
    id: &str,
    platform: &str,
    owner: Option<&str>,
    scopes: &[&str],
) -> String {
    let token = new_token();
    let store = st.lock().unwrap();
    store
        .create_bridge_client(id, "카카오톡", platform, &token_hash(&token), Utc::now())
        .unwrap();
    store.set_client_owner_sender(id, owner).unwrap();
    let scopes: Vec<String> = scopes.iter().map(|s| (*s).to_owned()).collect();
    store.set_client_scopes(id, &scopes).unwrap();
    token
}

/// 브리지로 연결해 hello(`bridge` 능력 포함)를 마친 소켓과 welcome.
async fn join(addr: SocketAddr, token: &str, bridge: Value) -> (Ws, Value) {
    let mut ws = connect(addr).await;
    let welcome = hello(
        &mut ws,
        json!({"type": "hello", "token": token, "bridge": bridge}),
    )
    .await;
    (ws, welcome)
}

/// 능력을 다 켠 hello(글자 수는 작게 해 나눔을 쉽게 본다).
fn rich() -> Value {
    json!({"max_message_chars": 200, "markup": "plain", "files": true, "typing": true,
           "notes": true, "link_previews": true, "identity": "stable", "agent": "시험 브리지 0.1"})
}

fn inbound(id: &str, room: &str, group: bool, sender: &str, text: &str) -> Value {
    json!({"type": "inbound", "id": id,
           "room": {"id": room, "name": "방 이름", "group": group},
           "sender": {"id": sender, "name": sender},
           "text": text})
}

/// 받은 말 하나를 보내고 답을 듣는다.
async fn tell(ws: &mut Ws, frame: Value) -> Value {
    say(ws, frame).await;
    hear(ws).await
}

/// 연결 하나로 끝나는 틀: 저장소·게이트웨이·서버·받은 편지함.
struct Rig {
    st: Arc<Mutex<Store>>,
    gw: Arc<Gateway>,
    irx: mpsc::Receiver<Inbound>,
    addr: SocketAddr,
    token: String,
}

async fn rig(owner: Option<&str>, scopes: &[&str]) -> Rig {
    let st = store();
    let token = issue_bridge(&st, "cl-b", owner, scopes);
    let (gw, irx, _prx) = gateway(st.clone());
    let addr = serve(&gw).await;
    Rig {
        st,
        gw,
        irx,
        addr,
        token,
    }
}

fn bridge_client(st: &Arc<Mutex<Store>>) -> lucia_store::Client {
    st.lock().unwrap().active_client("cl-b").unwrap().unwrap()
}

fn notices(st: &Arc<Mutex<Store>>) -> Vec<String> {
    st.lock()
        .unwrap()
        .pending_notices()
        .unwrap()
        .into_iter()
        .map(|n| n.body)
        .collect()
}

/// 잠깐 기다려도 이 소켓에 프레임이 오지 않는다.
async fn silent(ws: &mut Ws) {
    let r = tokio::time::timeout(Duration::from_millis(300), ws.next()).await;
    assert!(r.is_err(), "아무것도 오지 않아야 한다: {r:?}");
}

// ---------- 발급과 hello ----------

#[test]
fn bridge_hello_is_normalized_with_defaults_and_clamps() {
    let d = BridgeHello::normalize(None);
    assert_eq!(
        (d.max_message_chars, d.markdown, d.files, d.typing, d.notes),
        (1000, false, false, false, false)
    );
    assert!(d.link_previews && !d.stable_identity && d.agent.is_none());
    // 범위를 벗어난 값은 가까운 값으로, 틀린 꼴은 기본값으로, 모르는 필드는 버린다.
    let low = BridgeHello::normalize(Some(&json!({"max_message_chars": 5, "extra": 1})));
    assert_eq!(low.max_message_chars, 200);
    let high = BridgeHello::normalize(Some(&json!({"max_message_chars": 99999})));
    assert_eq!(high.max_message_chars, 8000);
    let float = BridgeHello::normalize(Some(&json!({"max_message_chars": 500.0})));
    assert_eq!(float.max_message_chars, 500);
    let odd = BridgeHello::normalize(Some(&json!({
        "max_message_chars": "많이", "markup": "html", "files": "yes", "typing": 1, "notes": null,
        "link_previews": "no", "identity": "who", "agent": 5
    })));
    assert_eq!(odd, BridgeHello::default());
    let all = BridgeHello::normalize(Some(&json!({
        "markup": "markdown", "files": true, "typing": true, "notes": true, "link_previews": false,
        "identity": "stable", "agent": "  a\n  b\tc  "
    })));
    assert!(all.markdown && all.files && all.typing && all.notes && !all.link_previews);
    assert!(all.stable_identity);
    assert_eq!(all.agent.as_deref(), Some("a b c"), "한 줄로");
    let long = BridgeHello::normalize(Some(&json!({"agent": "가".repeat(200)})));
    assert_eq!(long.agent.unwrap().chars().count(), 80);
    // 저장한 JSON을 다시 읽어도 같다.
    let again = BridgeHello::normalize(Some(&all.to_json(Utc::now())));
    assert_eq!(again, all);
    // 객체가 아니면 기본값.
    assert_eq!(
        BridgeHello::normalize(Some(&json!("x"))),
        BridgeHello::default()
    );
}

#[tokio::test]
async fn welcome_reports_the_bridge_and_the_hello_is_stored_for_the_admin_page() {
    let r = rig(Some(OWNER), &[scopes::GROUP_CALLS]).await;
    let (_ws, w) = join(r.addr, &r.token, rich()).await;
    assert_eq!(w["v"], 2);
    assert_eq!(w["role"], "bridge");
    assert_eq!(w["platform"], "kakao");
    assert_eq!(w["client"], "cl-b");
    assert_eq!(w["name"], "카카오톡");
    assert_eq!(w["seq"], 0);
    assert_eq!(w["owner_bound"], true);
    let c = &w["capabilities"];
    assert_eq!(c["group_calls"], true);
    assert_eq!(c["max_message_chars"], 200, "다듬은 값을 알려 준다");
    assert_eq!(c["max_inbound_chars"], 8000);
    assert_eq!(c["max_files"], 10);
    assert_eq!(c["inbound_per_hour"], 120);
    assert_eq!(c["max_upload_bytes"], crate::files::MAX_DOWNLOAD);
    assert!(
        w.get("methods").is_none() && w.get("conversation").is_none(),
        "앱의 필드는 없다: {w}"
    );
    // 마지막으로 알린 능력은 설정 `client.<id>.hello`에 JSON으로 남는다.
    let stored: Value = serde_json::from_str(
        &r.st
            .lock()
            .unwrap()
            .setting(&hello_key("cl-b"))
            .unwrap()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(stored["max_message_chars"], 200);
    assert_eq!(stored["markup"], "plain");
    assert_eq!(stored["identity"], "stable");
    assert_eq!(stored["agent"], "시험 브리지 0.1");
    assert_eq!(stored["typing"], true);
    assert!(stored["seen_at"].as_str().is_some());
    assert!(stored_hello(&r.st.lock().unwrap(), "cl-b").unwrap().files);
    assert!(r.gw.bridge_online("cl-b"));
    assert!(
        r.gw.online("cl-b"),
        "관리 화면의 연결 표시는 브리지도 켜짐으로 본다"
    );
    assert!(
        !r.gw.conns.lock().unwrap().contains_key("cl-b"),
        "앱 연결 표에는 없다"
    );
    // 다시 붙으며 `bridge` 없이 hello: 기본값으로 바뀐다. 주인이 없으면 알린다.
    r.st.lock()
        .unwrap()
        .set_client_owner_sender("cl-b", None)
        .unwrap();
    let mut ws = connect(r.addr).await;
    let w = hello(&mut ws, json!({"type": "hello", "token": r.token})).await;
    assert_eq!(w["owner_bound"], false);
    assert_eq!(w["capabilities"]["max_message_chars"], 1000);
    let now_stored = r.gw.bridge_hello("cl-b");
    assert_eq!(now_stored, BridgeHello::default());
}

#[tokio::test]
async fn hello_without_group_scope_says_so_and_wrong_roles_are_unchanged() {
    let r = rig(Some(OWNER), &[]).await;
    let (_ws, w) = join(r.addr, &r.token, json!({})).await;
    assert_eq!(w["capabilities"]["group_calls"], false);
    // 앱 토큰으로 `bridge` 필드를 보내도 앱이다.
    let app = issue(&r.st, "cl-app", "app");
    let (_ws, w) = join(r.addr, &app, rich()).await;
    assert_eq!(w["role"], "app");
    assert!(w.get("platform").is_none());
    assert!(!r.gw.bridge_online("cl-app"));
}

// ---------- 받기 ----------

#[tokio::test]
async fn ignored_reasons_are_reported_and_nothing_reaches_the_inbox() {
    let mut r = rig(Some(OWNER), &[]).await;
    let (mut ws, _) = join(r.addr, &r.token, rich()).await;

    // 주인이 아니다.
    let a = tell(&mut ws, inbound("k-1", "r-me", false, "철수", "안녕")).await;
    assert_eq!(
        a,
        json!({"type": "ignored", "id": "k-1", "reason": "not_owner"})
    );
    // 글도 파일도 답장도 없다.
    let a = tell(&mut ws, inbound("k-2", "r-me", false, OWNER, "  ")).await;
    assert_eq!(
        (a["type"].as_str(), a["reason"].as_str()),
        (Some("ignored"), Some("empty"))
    );
    // 단체방에서 부르기가 꺼져 있다(범위가 없다).
    let a = tell(&mut ws, inbound("k-3", "g-1", true, OWNER, "@루시아 안녕")).await;
    assert_eq!(a["reason"], "group_off");
    // 범위를 켜면 곧바로 반영된다. 부르지 않은 말은 받지 않는다.
    r.st.lock()
        .unwrap()
        .set_client_scopes("cl-b", &[scopes::GROUP_CALLS.to_owned()])
        .unwrap();
    let a = tell(&mut ws, inbound("k-4", "g-1", true, OWNER, "그냥 수다")).await;
    assert_eq!(a["reason"], "not_called");
    // 머리말을 정하면 그것으로 부른다. 대소문자는 가리지 않는다.
    r.st.lock()
        .unwrap()
        .set_setting(lucia_store::keys::MESSENGER_PREFIX, "!루시아", Utc::now())
        .unwrap();
    let a = tell(&mut ws, inbound("k-5", "g-1", true, OWNER, "루시아 안녕")).await;
    assert_eq!(a["reason"], "not_called", "머리말 모양이 아니다");
    let a = tell(&mut ws, inbound("k-6", "g-1", true, OWNER, "!루시아 일정")).await;
    assert_eq!(a, json!({"type": "accepted", "id": "k-6"}));
    // 같은 ID는 한 번만.
    let a = tell(&mut ws, inbound("k-6", "g-1", true, OWNER, "!루시아 일정")).await;
    assert_eq!(a["reason"], "duplicate");
    // 받은 것은 하나뿐이다.
    let msg = r.irx.try_recv().unwrap();
    assert_eq!(msg.body, "일정");
    assert!(r.irx.try_recv().is_err());

    // 주인이 정해지지 않은 브리지는 받지 않는다(모든 보낸 사람에게).
    r.st.lock()
        .unwrap()
        .set_client_owner_sender("cl-b", None)
        .unwrap();
    let a = tell(&mut ws, inbound("k-7", "r-me", false, OWNER, "안녕")).await;
    assert_eq!(a["reason"], "owner_unbound");
    assert!(r.irx.try_recv().is_err());
}

#[tokio::test]
async fn the_last_ten_ignored_senders_are_kept_for_the_admin_page() {
    let r = rig(Some(OWNER), &[]).await;
    let (mut ws, _) = join(r.addr, &r.token, json!({})).await;
    assert!(r.gw.bridge_ignored("cl-b").is_empty());
    for i in 0..12 {
        let mut f = inbound(&format!("k-{i}"), "r-x", false, &format!("낯선{i}"), "안녕");
        f["room"]["name"] = json!("우리 방");
        f["sender"]["name"] = json!(format!("이름{i}"));
        tell(&mut ws, f).await;
    }
    // 같은 사람이 다시 말하면 하나로 합쳐 맨 앞으로.
    tell(&mut ws, inbound("k-x", "r-y", false, "낯선5", "또")).await;
    let list = r.gw.bridge_ignored("cl-b");
    assert_eq!(list.len(), 10);
    assert_eq!(list[0].sender_id, "낯선5", "가장 최근이 먼저");
    assert_eq!(
        (list[0].room_id.as_str(), list[0].reason),
        ("r-y", "not_owner")
    );
    assert_eq!(list[1].sender_id, "낯선11");
    assert_eq!(list[1].sender_name.as_deref(), Some("이름11"));
    assert_eq!(list[1].room_name.as_deref(), Some("우리 방"));
    assert!(
        list.iter()
            .all(|e| e.sender_id != "낯선0" && e.sender_id != "낯선1")
    );
    assert_eq!(list.iter().filter(|e| e.sender_id == "낯선5").count(), 1);
    // 다른 브리지의 기록과 섞이지 않는다.
    assert!(r.gw.bridge_ignored("cl-other").is_empty());
}

#[tokio::test]
async fn an_accepted_dm_becomes_the_exact_inbound() {
    let mut r = rig(Some(OWNER), &[]).await;
    let (mut ws, _) = join(r.addr, &r.token, rich()).await;
    let a = tell(
        &mut ws,
        json!({"type": "inbound", "id": "k-1", "room": {"id": "r-me", "name": "민수"},
               "sender": {"id": OWNER, "name": "민수 별명"}, "text": "  내일 일정 알려 줘  ",
               "sent_at": "2026-11-26T09:12:00+09:00"}),
    )
    .await;
    assert_eq!(a, json!({"type": "accepted", "id": "k-1"}));
    let msg = r.irx.try_recv().unwrap();
    assert_eq!(
        msg,
        Inbound {
            platform: "kakao".into(),
            sender: OWNER.into(),
            conversation: ConversationId("kakao:r-me".into()),
            body: "내일 일정 알려 줘".into(),
            attachments: vec![],
            received_at: msg.received_at,
            reply_to: None,
            venue: None,
            context: None,
        }
    );
    assert!(
        (Utc::now() - msg.received_at).num_seconds().abs() < 5,
        "받은 시각은 데몬이 받은 때(메신저가 준 시각은 참고용)"
    );
    // 머리말은 1:1 방에서도 뗀다(Discord와 같다).
    r.st.lock()
        .unwrap()
        .set_setting(lucia_store::keys::MESSENGER_PREFIX, "!루시아", Utc::now())
        .unwrap();
    tell(
        &mut ws,
        inbound("k-2", "r-me", false, OWNER, "!루시아 안녕"),
    )
    .await;
    assert_eq!(r.irx.try_recv().unwrap().body, "안녕");
    tell(&mut ws, inbound("k-3", "r-me", false, OWNER, "그냥 안녕")).await;
    assert_eq!(r.irx.try_recv().unwrap().body, "그냥 안녕");
    assert!(r.irx.try_recv().is_err());
}

#[tokio::test]
async fn an_accepted_group_call_carries_venue_quote_and_files() {
    let mut r = rig(Some(OWNER), &[scopes::GROUP_CALLS]).await;
    let (mut ws, _) = join(r.addr, &r.token, rich()).await;
    let files = r.gw.files.get().unwrap().clone();
    let mine = files
        .save("in", "메모.txt", b"hi", Some("kakao:g-1"), Utc::now())
        .unwrap();
    let other_room = files
        .save("in", "남.txt", b"hi", Some("kakao:g-2"), Utc::now())
        .unwrap();
    let app_file = files
        .save("in", "앱.txt", b"hi", Some("app:cl-x"), Utc::now())
        .unwrap();
    let frame = |id: &str, files: Vec<String>| {
        json!({"type": "inbound", "id": id,
               "room": {"id": "g-1", "name": "우리 방", "group": true},
               "sender": {"id": OWNER, "name": "민수"},
               "text": "이거 봐 줘", "mentions_self": true,
               "reply_to": {"id": "k-0", "sender": {"id": "lucia", "name": "Lucia"},
                            "from_self": true, "text": "내일은 …"},
               "files": files})
    };
    // 다른 방·다른 대화의 파일이나 올리지 않은 ID는 받지 않는다. 오류에는 그 말의 ID가 실린다.
    for bad in [&other_room.id, &app_file.id, &"f_00112233aabb".to_owned()] {
        let a = tell(&mut ws, frame("k-bad", vec![bad.clone()])).await;
        assert_eq!(
            (a["type"].as_str(), a["code"].as_str(), a["id"].as_str()),
            (Some("error"), Some("bad_file"), Some("k-bad")),
            "{bad}: {a}"
        );
    }
    assert!(r.irx.try_recv().is_err());
    let a = tell(&mut ws, frame("k-1", vec![mine.id.clone()])).await;
    assert_eq!(a, json!({"type": "accepted", "id": "k-1"}));
    let msg = r.irx.try_recv().unwrap();
    assert_eq!(
        msg,
        Inbound {
            platform: "kakao".into(),
            sender: OWNER.into(),
            conversation: ConversationId("kakao:g-1".into()),
            body: "이거 봐 줘".into(),
            attachments: vec![lucia_core::InboundAttachment {
                url: format!("lucia-file:{}", mine.id),
                filename: "메모.txt".into(),
                content_type: Some(mine.mime.clone()),
                size: 2,
            }],
            received_at: msg.received_at,
            reply_to: Some(lucia_core::Quoted {
                id: "k-0".into(),
                author: "Lucia".into(),
                author_id: "lucia".into(),
                from_self: true,
                body: "내일은 …".into(),
                attachments: vec![],
                sent_at: None,
            }),
            venue: Some(lucia_core::Venue {
                space_id: String::new(),
                space_name: None,
                room_id: "g-1".into(),
                room_name: Some("우리 방".into()),
                addressed: true,
            }),
            context: None,
        }
    );
    // Lucia 메시지에 한 답장만으로도 부른 것이다(멘션도 머리말도 없이). 이름만 부르면 빈 글로 넘긴다.
    let mut by_reply = frame("k-2", vec![]);
    by_reply["mentions_self"] = json!(false);
    assert_eq!(tell(&mut ws, by_reply).await["type"], "accepted");
    assert!(r.irx.try_recv().unwrap().venue.unwrap().addressed);
    let name_only = json!({"type": "inbound", "id": "k-3",
        "room": {"id": "g-1", "group": true}, "sender": {"id": OWNER}, "text": "",
        "mentions_self": true});
    assert_eq!(tell(&mut ws, name_only).await["type"], "accepted");
    let msg = r.irx.try_recv().unwrap();
    assert_eq!(msg.body, "");
    assert_eq!(msg.venue.unwrap().room_name, None);
    // 1:1 방에서는 멘션만 있고 글이 없으면 빈 말이다.
    let dm_mention = json!({"type": "inbound", "id": "k-4",
        "room": {"id": "r-me"}, "sender": {"id": OWNER}, "text": "", "mentions_self": true});
    assert_eq!(tell(&mut ws, dm_mention).await["reason"], "empty");
    // 파일만 와도 받는다(글은 빈 글).
    let only_file = json!({"type": "inbound", "id": "k-5",
        "room": {"id": "g-1", "group": true}, "sender": {"id": OWNER}, "mentions_self": true,
        "files": [mine.id]});
    assert_eq!(tell(&mut ws, only_file).await["type"], "accepted");
    let msg = r.irx.try_recv().unwrap();
    assert_eq!((msg.body.as_str(), msg.attachments.len()), ("", 1));
}

#[tokio::test]
async fn inbound_fields_are_validated_and_errors_carry_the_id() {
    let mut r = rig(Some(OWNER), &[]).await;
    let (mut ws, _) = join(r.addr, &r.token, json!({})).await;
    let code = |v: &Value| (v["code"].as_str().unwrap_or("").to_owned(), v["id"].clone());
    // 필수 필드가 없다.
    let a = tell(
        &mut ws,
        json!({"type": "inbound", "id": "k-1", "sender": {"id": OWNER}}),
    )
    .await;
    assert_eq!(code(&a), ("bad_frame".into(), json!("k-1")));
    let a = tell(
        &mut ws,
        json!({"type": "inbound", "room": {"id": "r"}, "sender": {"id": OWNER}}),
    )
    .await;
    assert_eq!(
        code(&a),
        ("bad_frame".into(), Value::Null),
        "ID를 읽을 수 없으면 싣지 않는다"
    );
    // 길이·문자.
    let long_id = "a".repeat(101);
    let a = tell(&mut ws, inbound(&long_id, "r", false, OWNER, "안녕")).await;
    assert_eq!(code(&a), ("bad_frame".into(), Value::Null));
    let a = tell(
        &mut ws,
        inbound("k-2", &"방".repeat(201), false, OWNER, "안녕"),
    )
    .await;
    assert_eq!(code(&a), ("bad_frame".into(), json!("k-2")));
    let a = tell(&mut ws, inbound("k-3", "r\nx", false, OWNER, "안녕")).await;
    assert_eq!(code(&a), ("bad_frame".into(), json!("k-3")));
    let a = tell(
        &mut ws,
        inbound("k-4", "r", false, &"가".repeat(201), "안녕"),
    )
    .await;
    assert_eq!(code(&a), ("bad_frame".into(), json!("k-4")));
    let a = tell(
        &mut ws,
        inbound("k-5", "r", false, OWNER, &"가".repeat(8001)),
    )
    .await;
    assert_eq!(code(&a), ("bad_frame".into(), json!("k-5")));
    let many: Vec<String> = (0..11).map(|i| format!("f_{i:012x}")).collect();
    let mut f = inbound("k-6", "r", false, OWNER, "안녕");
    f["files"] = json!(many);
    assert_eq!(
        code(&tell(&mut ws, f).await),
        ("bad_file".into(), json!("k-6"))
    );
    // 글 속 문자 종류가 틀렸다.
    let mut f = inbound("k-7", "r", false, OWNER, "안녕");
    f["text"] = json!(5);
    assert_eq!(
        code(&tell(&mut ws, f).await),
        ("bad_frame".into(), json!("k-7"))
    );
    assert!(r.irx.try_recv().is_err());
    // 한도 안의 경계값은 받는다: 8000자 글, 이름은 한 줄로 줄여 100자에서 자른다. 답장 원문은 4000자에서 자른다.
    let mut f = inbound("k-8", &"방".repeat(200), false, OWNER, &"가".repeat(8000));
    f["sender"]["name"] = json!("긴 이름\n".repeat(50));
    f["reply_to"] = json!({"text": "원".repeat(5000), "sender": {"id": "남", "name": "철\n수"}});
    assert_eq!(tell(&mut ws, f).await["type"], "accepted");
    let msg = r.irx.try_recv().unwrap();
    assert_eq!(msg.body.chars().count(), 8000);
    let q = msg.reply_to.unwrap();
    assert_eq!(q.body.chars().count(), 4000, "답장 원문은 잘라 받는다");
    assert_eq!(
        (q.id.as_str(), q.author.as_str(), q.author_id.as_str()),
        ("", "철 수", "남")
    );
    assert!(!q.from_self);
    // 답장 원문에 아무것도 없어도 받는다.
    let mut f = inbound("k-9", "r", false, OWNER, "");
    f["reply_to"] = json!({});
    assert_eq!(tell(&mut ws, f).await["type"], "accepted");
    let q = r.irx.try_recv().unwrap().reply_to.unwrap();
    assert_eq!(
        (q.id.as_str(), q.author.as_str(), q.body.as_str()),
        ("", "", "")
    );
}

#[tokio::test]
async fn the_hourly_limit_counts_accepted_messages_per_client_across_connections() {
    let r = rig(Some(OWNER), &[]).await;
    let Rig {
        st: _st,
        gw,
        mut irx,
        addr,
        token,
    } = r;
    // 받은 편지함이 막히지 않게 비운다.
    let drained = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = drained.clone();
    tokio::spawn(async move {
        while irx.recv().await.is_some() {
            counter.fetch_add(1, Ordering::SeqCst);
        }
    });
    let (mut ws, _) = join(addr, &token, json!({})).await;
    // 받지 않은 말과 같은 ID의 되풀이는 한도를 쓰지 않는다.
    for i in 0..130 {
        let a = tell(
            &mut ws,
            inbound(&format!("s-{i}"), "r", false, "낯선", "안녕"),
        )
        .await;
        assert_eq!(a["reason"], "not_owner");
    }
    for i in 0..bridge::INBOUND_PER_HOUR {
        let a = tell(
            &mut ws,
            inbound(&format!("k-{i}"), "r", false, OWNER, "안녕"),
        )
        .await;
        assert_eq!(a["type"], "accepted", "{i}: {a}");
        let again = tell(
            &mut ws,
            inbound(&format!("k-{i}"), "r", false, OWNER, "안녕"),
        )
        .await;
        assert_eq!(again["reason"], "duplicate");
    }
    let a = tell(&mut ws, inbound("k-over", "r", false, OWNER, "안녕")).await;
    assert_eq!(
        (a["type"].as_str(), a["code"].as_str(), a["id"].as_str()),
        (Some("error"), Some("rate_limited"), Some("k-over"))
    );
    // 연결이 바뀌어도 이 클라이언트의 한도다.
    drop(ws);
    let (mut ws, _) = join(addr, &token, json!({})).await;
    let a = tell(&mut ws, inbound("k-over2", "r", false, OWNER, "안녕")).await;
    assert_eq!(a["code"], "rate_limited");
    // 한도에 걸린 말은 기록하지 않으므로 같은 ID로 나중에 다시 보낼 수 있다(여기서는 아직 한도 안).
    assert!(!gw.seen_before("cl-b", "k-over"));
    for _ in 0..100 {
        if drained.load(Ordering::SeqCst) == bridge::INBOUND_PER_HOUR {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(drained.load(Ordering::SeqCst), 120);
    assert_eq!(bridge::INBOUND_PER_HOUR, 120);
}

#[test]
fn recent_ids_are_remembered_up_to_512_per_client() {
    let st = store();
    let (gw, _irx, _prx) = gateway(st);
    for i in 0..600 {
        gw.remember_seen("cl-b", &format!("id-{i}"));
    }
    assert!(!gw.seen_before("cl-b", "id-0"), "오래된 것부터 잊는다");
    assert!(!gw.seen_before("cl-b", "id-87"));
    assert!(gw.seen_before("cl-b", "id-88"));
    assert!(gw.seen_before("cl-b", "id-599"));
    assert!(!gw.seen_before("cl-other", "id-599"), "클라이언트마다 따로");
}

// ---------- 보내기 ----------

/// 상자에 쌓인 `send` 프레임.
fn boxed(st: &Arc<Mutex<Store>>) -> Vec<Value> {
    st.lock()
        .unwrap()
        .outbox_after("cl-b", 0, 100)
        .unwrap()
        .into_iter()
        .map(|f| {
            let mut v: Value = serde_json::from_str(&f.frame).unwrap();
            v["seq"] = json!(f.seq);
            v
        })
        .collect()
}

#[tokio::test]
async fn sends_are_shaped_numbered_acked_and_typing_is_unnumbered() {
    let r = rig(Some(OWNER), &[]).await;
    let (mut ws, _) = join(r.addr, &r.token, rich()).await;
    let channel = BridgeChannel::new(r.gw.clone(), &bridge_client(&r.st));
    let conv = ConversationId("kakao:r-me".into());
    // 마크다운은 걷고, 링크는 눌리지 않는 글로, 길면 나눈다.
    let body = format!(
        "**굵게** 와 `코드` 그리고 https://a.example.com/x?d=1 링크.\n{}",
        "가나다라마바사 아자차카타파하 ".repeat(30)
    );
    let n = channel
        .send(Outbound::Text {
            conversation: conv.clone(),
            body,
        })
        .await
        .unwrap();
    assert!(n >= 3, "{n}");
    let mut text = String::new();
    for i in 1..=n {
        let f = hear(&mut ws).await;
        assert_eq!(
            (f["type"].as_str(), f["room"].as_str(), f["kind"].as_str()),
            (Some("send"), Some("r-me"), Some("text"))
        );
        assert_eq!(f["seq"].as_i64(), Some(i as i64));
        assert!(f.get("files").is_none(), "파일 없는 글에는 files가 없다");
        let t = f["text"].as_str().unwrap();
        assert!(t.chars().count() <= 200, "{}", t.chars().count());
        text.push_str(t);
    }
    assert!(
        text.starts_with("굵게 와 코드 그리고 a․example․com/x?d=1 링크."),
        "{text}"
    );
    assert!(!text.contains("**") && !text.contains("https://"));
    // 받았다고 알리면 기록된다. 번호보다 큰 값은 마지막 번호로 줄인다.
    say(&mut ws, json!({"type": "ack", "seq": n})).await;
    say(&mut ws, json!({"type": "ack", "seq": 9999})).await;
    say(&mut ws, json!({"type": "ping"})).await;
    assert_eq!(hear(&mut ws).await["type"], "pong");
    assert_eq!(bridge_client(&r.st).acked_seq, n as i64);

    // 진행 안내는 받겠다고 한 브리지에만. 입력 중은 번호 없이 연결로만.
    channel
        .send(Outbound::Note {
            conversation: conv.clone(),
            body: "웹 검색: 날씨".into(),
        })
        .await
        .unwrap();
    let f = hear(&mut ws).await;
    assert_eq!(
        (f["kind"].as_str(), f["text"].as_str()),
        (Some("note"), Some("웹 검색: 날씨"))
    );
    let before = boxed(&r.st).len();
    channel.typing(&conv).await.unwrap();
    assert_eq!(
        hear(&mut ws).await,
        json!({"type": "typing", "room": "r-me"})
    );
    assert_eq!(boxed(&r.st).len(), before, "입력 중은 상자에 넣지 않는다");
    // 빈 글, 다른 대화.
    let empty = channel
        .send(Outbound::Text {
            conversation: conv.clone(),
            body: " **  ** ".into(),
        })
        .await;
    assert!(matches!(empty, Err(ChannelError::Empty)), "{empty:?}");
    let other = channel
        .send(Outbound::Text {
            conversation: ConversationId("line:r".into()),
            body: "x".into(),
        })
        .await;
    assert!(matches!(other, Err(ChannelError::Send(_))));
    assert_eq!(channel.capabilities().max_message_chars, 200);
    let caps = channel.capabilities();
    assert!(!(caps.buttons || caps.edit || caps.threads || caps.prompts || caps.forms));
    assert_eq!(channel.platform(), "kakao");
}

#[tokio::test]
async fn bridges_without_notes_typing_or_files_get_neither_and_markdown_bridges_keep_markup() {
    let r = rig(Some(OWNER), &[]).await;
    let (mut ws, _) = join(r.addr, &r.token, json!({})).await;
    let channel = BridgeChannel::new(r.gw.clone(), &bridge_client(&r.st));
    let conv = ConversationId("kakao:r-me".into());
    // 진행 안내는 버린다(오류가 아니다). 입력 중도 아무 일이 없다.
    assert_eq!(
        channel
            .send(Outbound::Note {
                conversation: conv.clone(),
                body: "웹 검색".into(),
            })
            .await
            .unwrap(),
        0
    );
    channel.typing(&conv).await.unwrap();
    // 파일을 못 받는다: 오류로 알려 라우터가 돌릴 수 있게 한다. 빈 목록은 `Empty`, 너무 많으면 `File`.
    let one = |name: &str| lucia_core::OutFile {
        name: name.into(),
        bytes: b"x".to_vec(),
        id: None,
    };
    let files = |files: Vec<lucia_core::OutFile>| Outbound::Files {
        conversation: conv.clone(),
        body: "첨부".into(),
        files,
    };
    assert!(matches!(
        channel.send(files(vec![one("a.txt")])).await,
        Err(ChannelError::Unsupported(_))
    ));
    assert!(matches!(
        channel.send(files(vec![])).await,
        Err(ChannelError::Empty)
    ));
    let many = (0..11).map(|i| one(&format!("{i}.txt"))).collect();
    assert!(matches!(
        channel.send(files(many)).await,
        Err(ChannelError::File(_))
    ));
    silent(&mut ws).await;
    assert!(boxed(&r.st).is_empty());

    // 마크다운을 그리는 브리지는 표기를 그대로 받고, 링크 미리보기를 끌 수 있으면 주소도 그대로다.
    let (mut ws, _) = join(
        r.addr,
        &r.token,
        json!({"markup": "markdown", "link_previews": false, "files": true}),
    )
    .await;
    channel
        .send(Outbound::Text {
            conversation: conv.clone(),
            body: "**굵게** https://a.example.com/x".into(),
        })
        .await
        .unwrap();
    assert_eq!(
        hear(&mut ws).await["text"],
        "**굵게** https://a.example.com/x"
    );
    // 파일은 저장해 ID로 알리고, 파일만 보내면 글은 빈 글이다. 그 브리지의 방으로만 내려받을 수 있다.
    channel
        .send(Outbound::Files {
            conversation: conv.clone(),
            body: String::new(),
            files: vec![one("정리.md")],
        })
        .await
        .unwrap();
    let f = hear(&mut ws).await;
    assert_eq!(
        (f["kind"].as_str(), f["text"].as_str()),
        (Some("text"), Some(""))
    );
    let listed = &f["files"][0];
    assert_eq!(
        (listed["name"].as_str(), listed["size"].as_i64()),
        (Some("정리.md"), Some(1))
    );
    assert!(listed["mime"].as_str().is_some() && listed["id"].as_str().unwrap().starts_with("f_"));
    let (s, body) = http(
        &r.gw,
        get(
            &format!("/v1/files/{}", listed["id"].as_str().unwrap()),
            &r.token,
        ),
    )
    .await;
    assert_eq!((s, body.as_slice()), (200, b"x".as_slice()));
}

#[tokio::test]
async fn a_bridge_that_is_offline_cannot_be_sent_to_directly() {
    let r = rig(Some(OWNER), &[]).await;
    let channel = BridgeChannel::new(r.gw.clone(), &bridge_client(&r.st));
    assert!(!channel.ready());
    let r1 = channel
        .send(Outbound::Text {
            conversation: ConversationId("kakao:r-me".into()),
            body: "안녕".into(),
        })
        .await;
    assert!(matches!(r1, Err(ChannelError::Closed)));
    assert!(boxed(&r.st).is_empty(), "연결이 없으면 상자에 두지 않는다");
    channel
        .typing(&ConversationId("kakao:r-me".into()))
        .await
        .unwrap();
}

// ---------- 다시 받기, 건너뛰기, 보내지 못함 ----------

/// 상자에 프레임을 직접 쌓는다(`age_hours` 전에 쌓은 것으로).
fn push_frame(st: &Arc<Mutex<Store>>, kind: &str, text: &str, age_hours: i64) -> i64 {
    st.lock()
        .unwrap()
        .outbox_push(
            "cl-b",
            "send",
            &json!({"type": "send", "room": "r-me", "kind": kind, "text": text}).to_string(),
            Utc::now() - chrono::Duration::hours(age_hours) - chrono::Duration::minutes(1),
        )
        .unwrap()
}

#[tokio::test]
async fn resume_replays_frames_skips_old_ones_and_tells_the_owner_once() {
    let r = rig(Some(OWNER), &[]).await;
    // 7시간 지난 답과 진행 안내, 30분 지난 답, 방금 답.
    assert_eq!(push_frame(&r.st, "text", "오래된 답", 7), 1);
    assert_eq!(push_frame(&r.st, "note", "오래된 안내", 7), 2);
    assert_eq!(push_frame(&r.st, "text", "30분 전 답", 0), 3);
    assert_eq!(push_frame(&r.st, "text", "방금 답", 0), 4);

    // `resume`을 빼면 다시 받지 않는다(`resumed`도 없다).
    let mut ws = connect(r.addr).await;
    let w = hello(&mut ws, json!({"type": "hello", "token": r.token})).await;
    assert_eq!(w["seq"], 4);
    say(&mut ws, json!({"type": "ping"})).await;
    assert_eq!(hear(&mut ws).await["type"], "pong");
    assert!(notices(&r.st).is_empty());
    drop(ws);

    // `resume: 0`: 6시간 안의 것만 다시 받고, 넘은 것은 건너뛴다.
    let (mut ws, w) = join_resume(r.addr, &r.token, 0).await;
    assert_eq!(w["seq"], 4);
    let mut got = Vec::new();
    for _ in 0..2 {
        let f = hear(&mut ws).await;
        got.push((
            f["seq"].as_i64().unwrap(),
            f["text"].as_str().unwrap().to_owned(),
            f["replay"] == true,
        ));
    }
    assert_eq!(
        got,
        vec![(3, "30분 전 답".into(), true), (4, "방금 답".into(), true)]
    );
    let done = hear(&mut ws).await;
    assert_eq!(
        done,
        json!({"type": "resumed", "from": 0, "to": 4, "last": 4, "truncated": false, "skipped": 2})
    );
    // 건너뛴 것은 받은 것으로 치고, 소유자에게 한 번 알린다(진행 안내는 세지 않는다).
    assert_eq!(bridge_client(&r.st).acked_seq, 2);
    let n = notices(&r.st);
    assert_eq!(n.len(), 1, "{n:?}");
    assert!(
        n[0].contains("카카오톡 연결이 오래 끊겨 보내지 못한 답 1개를 건너뛰었습니다"),
        "{}",
        n[0]
    );
    assert!(
        r.st.lock()
            .unwrap()
            .recent_activity(5)
            .unwrap()
            .iter()
            .any(|a| a.kind == "bridge" && a.summary.contains("건너뛰었습니다"))
    );
    drop(ws);

    // 같은 `resume`으로 다시 붙어도 알림이 또 쌓이지 않는다.
    let (mut ws, _) = join_resume(r.addr, &r.token, 0).await;
    for _ in 0..2 {
        hear(&mut ws).await;
    }
    let done = hear(&mut ws).await;
    assert_eq!(
        (done["skipped"].as_i64(), done["to"].as_i64()),
        (Some(2), Some(4))
    );
    assert_eq!(notices(&r.st).len(), 1);
    drop(ws);

    // 마지막 번호보다 큰 `resume`은 마지막으로 본다(다시 받을 것이 없다). 처리한 번호 뒤만 받는다.
    let (mut ws, _) = join_resume(r.addr, &r.token, 99).await;
    assert_eq!(
        hear(&mut ws).await,
        json!({"type": "resumed", "from": 4, "to": 4, "last": 4, "truncated": false, "skipped": 0})
    );
    drop(ws);
    let (mut ws, _) = join_resume(r.addr, &r.token, 3).await;
    let f = hear(&mut ws).await;
    assert_eq!(
        (f["seq"].as_i64(), f["replay"].as_bool()),
        (Some(4), Some(true))
    );
    assert_eq!(hear(&mut ws).await["type"], "resumed");
    // 상자가 지워진 구간이 있으면 truncated.
    drop(ws);
    r.st.lock()
        .unwrap()
        .prune_outbox(
            Utc::now() + chrono::Duration::days(1),
            Utc::now() + chrono::Duration::days(1),
        )
        .unwrap();
    let (mut ws, _) = join_resume(r.addr, &r.token, 1).await;
    let done = hear(&mut ws).await;
    assert_eq!(
        (done["type"].as_str(), done["truncated"].as_bool()),
        (Some("resumed"), Some(true))
    );
}

async fn join_resume(addr: SocketAddr, token: &str, resume: i64) -> (Ws, Value) {
    let mut ws = connect(addr).await;
    let w = hello(
        &mut ws,
        json!({"type": "hello", "token": token, "resume": resume}),
    )
    .await;
    (ws, w)
}

#[tokio::test]
async fn a_frame_stored_while_connected_is_not_replayed_twice() {
    let r = rig(Some(OWNER), &[]).await;
    let (mut ws, _) = join(r.addr, &r.token, rich()).await;
    let channel = BridgeChannel::new(r.gw.clone(), &bridge_client(&r.st));
    let conv = ConversationId("kakao:r-me".into());
    channel
        .send(Outbound::Text {
            conversation: conv.clone(),
            body: "첫 글".into(),
        })
        .await
        .unwrap();
    assert_eq!(hear(&mut ws).await["seq"], 1);
    drop(ws);
    // 끊긴 사이에 밀린 것은 상자에 있다. 다시 붙으면 번호 순서로 한 번씩.
    push_frame(&r.st, "text", "밀린 글", 0);
    let (mut ws, w) = join_resume(r.addr, &r.token, 1).await;
    assert_eq!(w["seq"], 2);
    let f = hear(&mut ws).await;
    assert_eq!(
        (f["seq"].as_i64(), f["text"].as_str()),
        (Some(2), Some("밀린 글"))
    );
    assert_eq!(hear(&mut ws).await["type"], "resumed");
    // 그 뒤의 글은 바로 온다.
    channel
        .send(Outbound::Text {
            conversation: conv,
            body: "그 뒤".into(),
        })
        .await
        .unwrap();
    let f = hear(&mut ws).await;
    assert_eq!((f["seq"].as_i64(), f["replay"].is_null()), (Some(3), true));
}

#[tokio::test]
async fn failed_counts_as_ack_and_tells_the_owner_at_most_once_an_hour() {
    let r = rig(Some(OWNER), &[]).await;
    push_frame(&r.st, "text", "하나", 0);
    push_frame(&r.st, "text", "둘", 0);
    push_frame(&r.st, "text", "셋", 0);
    let (mut ws, _) = join(r.addr, &r.token, json!({})).await;
    say(
        &mut ws,
        json!({"type": "failed", "seq": 2, "reason": "방을 찾지 못함\n  비밀 sk-ant-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}),
    )
    .await;
    say(&mut ws, json!({"type": "ping"})).await;
    assert_eq!(hear(&mut ws).await["type"], "pong");
    assert_eq!(
        bridge_client(&r.st).acked_seq,
        2,
        "별도의 ack 없이 받은 것으로 친다"
    );
    let n = notices(&r.st);
    assert_eq!(n.len(), 1);
    assert!(
        n[0].starts_with("카카오톡에서 답 하나를 방에 올리지 못했습니다"),
        "{}",
        n[0]
    );
    assert!(n[0].contains("방을 찾지 못함"), "{}", n[0]);
    assert!(
        !n[0].contains('\n') && !n[0].contains("sk-ant-aaaa"),
        "{}",
        n[0]
    );
    // 한 시간 안에 또 와도 알림은 쌓지 않고, 번호는 받은 것으로 친다.
    say(&mut ws, json!({"type": "failed", "seq": 3})).await;
    say(&mut ws, json!({"type": "ping"})).await;
    hear(&mut ws).await;
    assert_eq!(bridge_client(&r.st).acked_seq, 3);
    assert_eq!(notices(&r.st).len(), 1);
    let kinds: Vec<String> =
        r.st.lock()
            .unwrap()
            .recent_activity(10)
            .unwrap()
            .into_iter()
            .filter(|a| a.kind == "bridge")
            .map(|a| a.summary)
            .collect();
    assert_eq!(kinds.len(), 2, "활동에는 모두 남긴다: {kinds:?}");
    // seq가 없거나 틀리면 bad_frame.
    for bad in [
        json!({"type": "failed"}),
        json!({"type": "failed", "seq": "x"}),
        json!({"type": "ack"}),
        json!({"type": "ack", "seq": -1}),
    ] {
        assert_eq!(tell(&mut ws, bad).await["code"], "bad_frame");
    }
}

// ---------- 거절과 연결 ----------

#[tokio::test]
async fn bridges_cannot_press_message_call_or_anything_else() {
    let mut r = rig(Some(OWNER), &[scopes::GROUP_CALLS, scopes::SECURITY_MODE]).await;
    let (mut ws, _) = join(r.addr, &r.token, rich()).await;
    for frame in [
        json!({"type": "message", "text": "안녕"}),
        json!({"type": "press", "ref": "app:cl-x:1", "action": "approve:1"}),
        json!({"type": "press"}),
        json!({"type": "call", "id": "c1", "method": "commands"}),
        json!({"type": "call"}),
        json!({"type": "event", "text": "x"}),
        json!({"type": "presence", "state": "foreground"}),
        json!({"type": "desk", "showing": true}),
        json!({"type": "seen", "seq": 1}),
        json!({"type": "result", "id": "d-1"}),
        json!({"type": "activity", "pc": "active"}),
        json!({"type": "mystery"}),
    ] {
        let kind = frame["type"].as_str().unwrap().to_owned();
        let a = tell(&mut ws, frame).await;
        assert_eq!(
            (a["type"].as_str(), a["code"].as_str()),
            (Some("error"), Some("forbidden")),
            "{kind}: {a}"
        );
    }
    let a = tell(&mut ws, json!({"type": "hello", "token": r.token})).await;
    assert_eq!(a["code"], "bad_frame");
    say(&mut ws, json!({"no_type": 1})).await;
    assert_eq!(hear(&mut ws).await["code"], "bad_frame");
    ws.send(WsMessage::Text("not json".into())).await.unwrap();
    assert_eq!(hear(&mut ws).await["code"], "bad_frame");
    say(&mut ws, json!({"type": "ping"})).await;
    assert_eq!(hear(&mut ws).await["type"], "pong");
    assert!(
        r.irx.try_recv().is_err(),
        "받은 편지함에는 아무것도 가지 않는다"
    );
}

#[tokio::test]
async fn a_new_bridge_connection_replaces_the_old_one_with_an_error() {
    let r = rig(Some(OWNER), &[]).await;
    let (mut a, _) = join(r.addr, &r.token, rich()).await;
    let (mut b, _) = join(r.addr, &r.token, rich()).await;
    let e = hear(&mut a).await;
    assert_eq!(
        (e["type"].as_str(), e["code"].as_str()),
        (Some("error"), Some("replaced"))
    );
    let closed = tokio::time::timeout(Duration::from_secs(5), a.next())
        .await
        .unwrap();
    assert!(matches!(
        closed,
        None | Some(Ok(WsMessage::Close(_))) | Some(Err(_))
    ));
    // 새 연결은 그대로 쓴다. 예전 연결이 끊겨도 새 연결을 지우지 않는다.
    let channel = BridgeChannel::new(r.gw.clone(), &bridge_client(&r.st));
    channel
        .send(Outbound::Text {
            conversation: ConversationId("kakao:r".into()),
            body: "새 연결로".into(),
        })
        .await
        .unwrap();
    assert_eq!(hear(&mut b).await["text"], "새 연결로");
    assert!(r.gw.bridge_online("cl-b"));
}

#[tokio::test]
async fn revoking_a_bridge_drops_its_connection() {
    let r = rig(Some(OWNER), &[]).await;
    let (mut ws, _) = join(r.addr, &r.token, rich()).await;
    assert!(r.gw.bridge_online("cl-b"));
    r.st.lock()
        .unwrap()
        .revoke_client("cl-b", Utc::now())
        .unwrap();
    r.gw.disconnect("cl-b");
    assert!(!r.gw.bridge_online("cl-b"));
    let closed = tokio::time::timeout(Duration::from_secs(5), ws.next())
        .await
        .unwrap();
    assert!(matches!(
        closed,
        None | Some(Ok(WsMessage::Close(_))) | Some(Err(_))
    ));
    // 취소한 토큰은 다시 붙지 못한다.
    let mut ws = connect(r.addr).await;
    say(&mut ws, json!({"type": "hello", "token": r.token})).await;
    assert_eq!(hear(&mut ws).await["code"], "unauthorized");
}

#[tokio::test]
async fn bridges_stay_out_of_the_app_tables() {
    let r = rig(Some(OWNER), &[]).await;
    let (mut bridge_ws, _) = join(r.addr, &r.token, rich()).await;
    // 앱이 아니다: 앱 목록·알림 받을 곳·자리에 섞이지 않는다.
    assert!(active_apps(&r.st.lock().unwrap()).is_empty());
    assert!(!r.gw.reachable(ALL_APPS));
    assert!(r.gw.best_presence().is_none());
    assert!(r.gw.desks().is_empty());
    r.st.lock()
        .unwrap()
        .set_setting(keys::NOTIFY_CLIENT, ALL_APPS, Utc::now())
        .unwrap();
    assert!(
        notify_client(&r.st.lock().unwrap()).is_none(),
        "앱이 없으면 알림 받을 곳은 앱이 아니다"
    );
    // 앱 전체에 가는 번호 없는 프레임은 브리지에 가지 않는다.
    let app = issue(&r.st, "cl-app", "app");
    let (mut app_ws, _) = {
        let mut ws = connect(r.addr).await;
        let w = hello(&mut ws, json!({"type": "hello", "token": app})).await;
        (ws, w)
    };
    r.gw.broadcast(json!({"type": "profile", "name": "루시아"}));
    assert_eq!(hear(&mut app_ws).await["type"], "profile");
    silent(&mut bridge_ws).await;
    // 앱 대화로 가는 글도 브리지에 가지 않는다.
    r.gw.send(Outbound::Text {
        conversation: conversation("cl-app"),
        body: "앱으로".into(),
    })
    .await
    .unwrap();
    assert_eq!(hear(&mut app_ws).await["body"], "앱으로");
    silent(&mut bridge_ws).await;
    assert!(boxed(&r.st).is_empty());
}

// ---------- 라우터 ----------

struct RouterRig {
    r: Rig,
    router: RouterChannel<MemoryChannel>,
    handle: lucia_channel::memory::MemoryHandle,
    ws: Option<Ws>,
}

/// 브리지(`kakao`)가 연결된 라우터. 알림 대화는 `memory:dm`(Discord DM 자리).
async fn router_rig(hello_json: Value) -> RouterRig {
    let r = rig(Some(OWNER), &[]).await;
    r.st.lock()
        .unwrap()
        .set_setting(
            lucia_store::keys::NOTIFY_CONVERSATION,
            "memory:dm",
            Utc::now(),
        )
        .unwrap();
    let (itx, _irx) = mpsc::channel(4);
    let (ptx, _prx) = mpsc::channel(4);
    let (primary, handle) = MemoryChannel::with_buttons(2000, itx, ptx);
    let router = RouterChannel::new(Arc::new(primary), r.gw.clone(), r.st.clone(), None);
    let (ws, _) = join(r.addr, &r.token, hello_json).await;
    RouterRig {
        r,
        router,
        handle,
        ws: Some(ws),
    }
}

impl RouterRig {
    /// 브리지를 끊고 데몬이 끊김을 알 때까지 기다린다.
    async fn drop_bridge(&mut self) {
        self.ws = None;
        for _ in 0..100 {
            if !self.r.gw.bridge_online("cl-b") {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("끊김을 알지 못했다");
    }

    fn ws(&mut self) -> &mut Ws {
        self.ws.as_mut().unwrap()
    }
}

fn room() -> ConversationId {
    ConversationId("kakao:r-me".into())
}

#[tokio::test]
async fn the_router_sends_bridge_conversations_to_the_bridge() {
    let mut t = router_rig(rich()).await;
    let n = t
        .router
        .send(Outbound::Text {
            conversation: room(),
            body: "안녕 **친구**".into(),
        })
        .await
        .unwrap();
    assert_eq!(n, 1);
    let f = hear(t.ws()).await;
    assert_eq!(
        (f["room"].as_str(), f["text"].as_str()),
        (Some("r-me"), Some("안녕 친구"))
    );
    assert!(t.handle.take_sent().is_empty(), "Discord로는 가지 않는다");
    // 진행 안내와 입력 중도 브리지로.
    t.router
        .send(Outbound::Note {
            conversation: room(),
            body: "웹 검색".into(),
        })
        .await
        .unwrap();
    assert_eq!(hear(t.ws()).await["kind"], "note");
    t.router.typing(&room()).await.unwrap();
    assert_eq!(hear(t.ws()).await["type"], "typing");
    // 스레드와 스티커는 없다.
    assert!(matches!(
        t.router.open_thread(&room(), "x").await,
        Err(ChannelError::Unsupported(_))
    ));
    assert!(matches!(
        t.router.send_sticker(&room(), "s1").await,
        Err(ChannelError::Unsupported(_))
    ));
    // 다른 대화는 전처럼 기본 채널로. `discord:…` 같은 이름은 브리지로 가지 않는다.
    t.router
        .send(Outbound::Text {
            conversation: ConversationId("memory:dm".into()),
            body: "브리핑".into(),
        })
        .await
        .unwrap();
    assert_eq!(t.handle.take_sent().len(), 1);
    // 모르는 플랫폼도 기본 채널로(브리지가 아니다).
    t.router
        .send(Outbound::Text {
            conversation: ConversationId("line:x".into()),
            body: "x".into(),
        })
        .await
        .unwrap();
    assert_eq!(t.handle.take_sent().len(), 1);
    silent(t.ws()).await;
}

#[tokio::test]
async fn a_disconnected_bridge_sends_to_the_notify_target_with_a_line() {
    let mut t = router_rig(rich()).await;
    t.drop_bridge().await;
    let line = "(카카오톡 연결이 끊겨 여기로 보냅니다)";
    // Discord DM으로: 첫 줄에 알린다.
    t.router
        .send(Outbound::Text {
            conversation: room(),
            body: "늦은 답".into(),
        })
        .await
        .unwrap();
    let sent = t.handle.take_sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, ConversationId("memory:dm".into()));
    assert_eq!(sent[0].1, format!("{line}\n늦은 답"));
    // 파일도 같다(글이 비어 있으면 한 줄만). 진행 안내와 입력 중은 버린다.
    t.router
        .send(Outbound::Files {
            conversation: room(),
            body: String::new(),
            files: vec![lucia_core::OutFile {
                name: "정리.md".into(),
                bytes: b"x".to_vec(),
                id: None,
            }],
        })
        .await
        .unwrap();
    let files = t.handle.take_files();
    assert_eq!(files.len(), 1);
    assert_eq!(
        (files[0].conversation.0.as_str(), files[0].body.as_str()),
        ("memory:dm", line)
    );
    assert_eq!(
        t.router
            .send(Outbound::Note {
                conversation: room(),
                body: "웹 검색".into(),
            })
            .await
            .unwrap(),
        0
    );
    t.router.typing(&room()).await.unwrap();
    assert!(t.handle.take_notes().is_empty() && t.handle.take_sent().is_empty());
    assert_eq!(t.handle.typing_count(), 0);
    assert!(
        boxed(&t.r.st).is_empty(),
        "끊긴 브리지의 상자에는 두지 않는다"
    );

    // 알림 받을 곳이 앱이고 닿으면 앱으로(앱 모두).
    let app = issue(&t.r.st, "cl-app", "app");
    t.r.st
        .lock()
        .unwrap()
        .set_setting(keys::NOTIFY_CLIENT, ALL_APPS, Utc::now())
        .unwrap();
    let mut app_ws = connect(t.r.addr).await;
    hello(&mut app_ws, json!({"type": "hello", "token": app})).await;
    t.router
        .send(Outbound::Text {
            conversation: room(),
            body: "앱으로 간다".into(),
        })
        .await
        .unwrap();
    let f = hear(&mut app_ws).await;
    assert_eq!(f["type"], "text");
    assert_eq!(f["body"], format!("{line}\n앱으로 간다"));
    assert!(t.handle.take_sent().is_empty());
    // 앱이 닿지 않으면 다시 Discord DM으로.
    drop(app_ws);
    for _ in 0..100 {
        if !t.r.gw.online("cl-app") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    t.router
        .send(Outbound::Text {
            conversation: room(),
            body: "앱이 없다".into(),
        })
        .await
        .unwrap();
    assert_eq!(
        t.handle.take_sent()[0].0,
        ConversationId("memory:dm".into())
    );
}

#[tokio::test]
async fn a_disconnected_bridge_without_any_notify_target_reports_closed() {
    let r = rig(Some(OWNER), &[]).await;
    let (itx, _irx) = mpsc::channel(4);
    let (primary, _handle) = MemoryChannel::new(2000, itx);
    let router = RouterChannel::new(Arc::new(primary), r.gw.clone(), r.st.clone(), None);
    let sent = router
        .send(Outbound::Text {
            conversation: room(),
            body: "x".into(),
        })
        .await;
    assert!(matches!(sent, Err(ChannelError::Closed)));
    let card = router.send_card(card(room())).await;
    assert!(matches!(card, Err(ChannelError::Closed)));
}

#[tokio::test]
async fn cards_for_a_bridge_room_go_to_the_notify_target_and_leave_one_line_in_the_room() {
    let mut t = router_rig(rich()).await;
    // Discord DM으로: 카드는 알림 대화로 가고, 방에는 한 줄.
    let r = t.router.send_card(card(room())).await.unwrap();
    let cards = t.handle.cards();
    assert_eq!(cards.len(), 1);
    assert_eq!(cards[0].conversation, ConversationId("memory:dm".into()));
    assert_eq!(cards[0].message_ref, r);
    assert_eq!(
        cards[0].card.conversation,
        ConversationId("memory:dm".into())
    );
    let f = hear(t.ws()).await;
    assert_eq!(
        (f["type"].as_str(), f["room"].as_str(), f["text"].as_str()),
        (
            Some("send"),
            Some("r-me"),
            Some("확인할 카드를 Discord DM으로 보냈습니다: 메일 보내기")
        )
    );
    // 닫을 때도 Discord DM에서(원래 카드의 대화는 브리지 방이다).
    t.router.close_card(&r, &card(room())).await.unwrap();
    assert!(t.handle.cards()[0].closed.is_some());
    silent(t.ws()).await;

    // 알림 받을 곳이 앱이면 앱으로.
    let app = issue(&t.r.st, "cl-app", "app");
    t.r.st
        .lock()
        .unwrap()
        .set_setting(keys::NOTIFY_CLIENT, ALL_APPS, Utc::now())
        .unwrap();
    let mut app_ws = connect(t.r.addr).await;
    hello(&mut app_ws, json!({"type": "hello", "token": app})).await;
    let r = t.router.send_card(card(room())).await.unwrap();
    assert!(r.starts_with("app:*:"), "{r}");
    let f = hear(&mut app_ws).await;
    assert_eq!(
        (f["type"].as_str(), f["ref"].as_str()),
        (Some("card"), Some(r.as_str()))
    );
    assert_eq!(f["card"]["buttons"][0]["action"], "approve:1");
    let f = hear(t.ws()).await;
    assert_eq!(f["text"], "확인할 카드를 앱으로 보냈습니다: 메일 보내기");
    t.router.close_card(&r, &card(room())).await.unwrap();
    assert_eq!(hear(&mut app_ws).await["type"], "card_closed");
    assert_eq!(t.handle.cards().len(), 1, "Discord에는 더 가지 않는다");

    // 브리지가 끊겨 있어도 카드는 알림 대화로 가고(방 줄은 없다), 오류가 아니다.
    t.drop_bridge().await;
    drop(app_ws);
    for _ in 0..100 {
        if !t.r.gw.online("cl-app") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let kept = boxed(&t.r.st).len();
    let r = t.router.send_card(card(room())).await.unwrap();
    assert!(!r.starts_with("app:"), "{r}");
    assert_eq!(t.handle.cards().len(), 2);
    assert_eq!(
        boxed(&t.r.st).len(),
        kept,
        "끊긴 브리지 방에는 줄도 남기지 않는다"
    );
}

#[tokio::test]
async fn files_a_bridge_cannot_take_go_to_the_notify_target_with_a_line_in_the_room() {
    // 파일을 못 받는 브리지(기본).
    let mut t = router_rig(json!({})).await;
    let n = t
        .router
        .send(Outbound::Files {
            conversation: room(),
            body: "정리했어요".into(),
            files: vec![
                lucia_core::OutFile {
                    name: "a.md".into(),
                    bytes: b"a".to_vec(),
                    id: None,
                },
                lucia_core::OutFile {
                    name: "b.md".into(),
                    bytes: b"b".to_vec(),
                    id: None,
                },
            ],
        })
        .await
        .unwrap();
    assert_eq!(n, 1);
    let f = hear(t.ws()).await;
    assert_eq!(
        f["text"],
        "정리했어요\n(파일 2개는 Discord DM으로 보냈습니다)"
    );
    assert!(f.get("files").is_none());
    let files = t.handle.take_files();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].conversation, ConversationId("memory:dm".into()));
    assert_eq!(files[0].names, vec!["a.md", "b.md"]);
    // 글이 없으면 안내 한 줄만.
    t.router
        .send(Outbound::Files {
            conversation: room(),
            body: String::new(),
            files: vec![lucia_core::OutFile {
                name: "a.md".into(),
                bytes: b"a".to_vec(),
                id: None,
            }],
        })
        .await
        .unwrap();
    assert_eq!(
        hear(t.ws()).await["text"],
        "(파일 1개는 Discord DM으로 보냈습니다)"
    );
    // 알림 대화가 없으면 보내지 못했다고 방에 적는다.
    t.r.st
        .lock()
        .unwrap()
        .delete_setting(lucia_store::keys::NOTIFY_CONVERSATION)
        .unwrap();
    t.router
        .send(Outbound::Files {
            conversation: room(),
            body: "글".into(),
            files: vec![lucia_core::OutFile {
                name: "a.md".into(),
                bytes: b"a".to_vec(),
                id: None,
            }],
        })
        .await
        .unwrap();
    assert_eq!(
        hear(t.ws()).await["text"],
        "글\n(파일 1개는 이 메신저로 보낼 수 없어 보내지 못했습니다)"
    );
}

// ---------- HTTP ----------

fn post(path: &str, token: &str, body: &[u8]) -> axum::http::Request<Body> {
    axum::http::Request::post(path)
        .header("authorization", format!("Bearer {token}"))
        .body(Body::from(body.to_vec()))
        .unwrap()
}

#[tokio::test]
async fn bridge_files_are_scoped_to_the_platform_and_everything_else_is_forbidden() {
    let st = store();
    let kakao = issue_bridge(&st, "cl-b", Some(OWNER), &[]);
    let line = issue_platform(&st, "cl-line", "line", Some(OWNER), &[]);
    let app = issue(&st, "cl-app", "app");
    let device = issue(&st, "cl-dev", "device");
    let (gw, mut irx, _prx) = gateway(st.clone());
    let addr = serve(&gw).await;

    // 올리기는 방이 있어야 한다.
    for q in [
        "",
        "&room=",
        "&room=a%0Ab",
        &format!("&room={}", "방".repeat(201)),
    ] {
        let (s, body) = http(
            &gw,
            post(&format!("/v1/files?name=a.txt{q}"), &kakao, b"hi"),
        )
        .await;
        assert_eq!(s, 400, "{q}");
        assert_eq!(json_of(&body)["error"]["code"], "bad_params");
    }
    let (s, body) = http(
        &gw,
        post("/v1/files?name=a.txt&room=r-me", &kakao, "안녕".as_bytes()),
    )
    .await;
    assert_eq!(s, 201, "{}", String::from_utf8_lossy(&body));
    let up = json_of(&body);
    let id = up["id"].as_str().unwrap().to_owned();
    assert_eq!(up["name"], "a.txt");
    assert_eq!(
        gw.files
            .get()
            .unwrap()
            .get(&id)
            .unwrap()
            .conversation
            .as_deref(),
        Some("kakao:r-me"),
        "대화는 <플랫폼>:<방 ID>"
    );
    // 받기: 자기 플랫폼의 파일. 다른 브리지·앱·기기는 못 받는다(404/403).
    let path = format!("/v1/files/{id}");
    let (s, body) = http(&gw, get(&path, &kakao)).await;
    assert_eq!((s, body.as_slice()), (200, "안녕".as_bytes()));
    assert_eq!(http(&gw, get(&path, &line)).await.0, 404, "다른 브리지");
    assert_eq!(
        http(&gw, get(&path, &app)).await.0,
        404,
        "앱은 앱 대화의 파일만"
    );
    assert_eq!(http(&gw, get(&path, &device)).await.0, 403);
    // 앱 대화·Discord DM·다른 플랫폼의 파일은 이 브리지에 404.
    let files = gw.files.get().unwrap().clone();
    for conv in ["app:cl-app", "discord:900", "line:r-me", "kakaoo:r"] {
        let f = files
            .save("in", "x.txt", b"x", Some(conv), Utc::now())
            .unwrap();
        assert_eq!(
            http(&gw, get(&format!("/v1/files/{}", f.id), &kakao))
                .await
                .0,
            404,
            "{conv}"
        );
    }
    let none = files.save("out", "y.txt", b"y", None, Utc::now()).unwrap();
    assert_eq!(
        http(&gw, get(&format!("/v1/files/{}", none.id), &kakao))
            .await
            .0,
        404
    );
    // 그 대화로 열어 준 파일(보관소의 파일을 그 방에 보낸 경우)은 받는다.
    st.lock()
        .unwrap()
        .grant_file(&none.id, "kakao:r-me", Utc::now())
        .unwrap();
    assert_eq!(
        http(&gw, get(&format!("/v1/files/{}", none.id), &kakao))
            .await
            .0,
        200
    );

    // 그 밖의 HTTP API는 403. 기기는 파일도 403. 앱은 그대로다(`room`은 쓰지 않는다).
    for path in ["/v1/me", "/v1/history", "/v1/expressions", "/v1/profile"] {
        assert_eq!(http(&gw, get(path, &kakao)).await.0, 403, "{path}");
        assert_eq!(http(&gw, get(path, &device)).await.0, 403, "{path}");
    }
    let put = axum::http::Request::put("/v1/push")
        .header("authorization", format!("Bearer {kakao}"))
        .header("content-type", "application/json")
        .body(Body::from(r#"{"token":"t","platform":"android"}"#))
        .unwrap();
    assert_eq!(http(&gw, put).await.0, 403);
    assert_eq!(
        http(&gw, post("/v1/files?name=a.txt&room=r", &device, b"x"))
            .await
            .0,
        403
    );
    assert_eq!(http(&gw, post("/v1/voice", &kakao, b"x")).await.0, 403);
    assert_eq!(http(&gw, get("/v1/me", &app)).await.0, 200);
    let (s, body) = http(&gw, post("/v1/files?name=m.txt&room=r-me", &app, b"x")).await;
    assert_eq!(s, 201);
    let app_file = json_of(&body)["id"].as_str().unwrap().to_owned();
    assert_eq!(
        files.get(&app_file).unwrap().conversation.as_deref(),
        Some("app:cl-app")
    );
    assert_eq!(
        http(&gw, get(&format!("/v1/files/{app_file}"), &kakao))
            .await
            .0,
        404
    );

    // 올린 파일을 말에 붙이면 받는다. 같은 파일을 다른 방의 말에 붙이면 받지 않는다.
    let (mut ws, _) = join(addr, &kakao, json!({})).await;
    let with = |room: &str, file: &str| {
        let mut f = inbound("k-f", room, false, OWNER, "봐 줘");
        f["files"] = json!([file]);
        f
    };
    let a = tell(&mut ws, with("r-other", &id)).await;
    assert_eq!(a["code"], "bad_file");
    let a = tell(&mut ws, with("r-me", &id)).await;
    assert_eq!(a["type"], "accepted");
    let msg = irx.try_recv().unwrap();
    assert_eq!(msg.attachments[0].url, format!("lucia-file:{id}"));
}

// ---------- 소유자 확인과 공통 계약 ----------

#[test]
fn access_allows_bridge_senders_only_by_the_bound_owner_id() {
    use crate::engine::{Access, access_allows};
    let st = store();
    issue_bridge(&st, "cl-b", None, &[]);
    let allows = |platform: &str, sender: &str| {
        access_allows(&Access::Owner, &st.lock().unwrap(), platform, sender).unwrap()
    };
    // 주인이 비어 있으면 아무도 받지 않는다.
    assert!(!allows("kakao", OWNER) && !allows("kakao", ""));
    st.lock()
        .unwrap()
        .set_client_owner_sender("cl-b", Some(OWNER))
        .unwrap();
    assert!(allows("kakao", OWNER));
    assert!(!allows("kakao", "철수"));
    assert!(!allows("kakao", "민수 "), "정확히 같은 글자");
    assert!(!allows("kakao", "cl-b"), "클라이언트 ID로는 통하지 않는다");
    // 브리지는 앱의 소유자도 Discord의 소유자도 될 수 없다.
    assert!(!allows("app", "cl-b"));
    assert!(!allows("app", OWNER));
    assert!(!allows("discord", OWNER));
    st.lock()
        .unwrap()
        .set_setting(lucia_store::keys::OWNER_DISCORD_USER_ID, OWNER, Utc::now())
        .unwrap();
    assert!(allows("discord", OWNER), "Discord 소유자는 그대로");
    assert!(!allows("line", OWNER), "모르는 플랫폼");
    // 취소하면 받지 않는다.
    st.lock()
        .unwrap()
        .revoke_client("cl-b", Utc::now())
        .unwrap();
    assert!(!allows("kakao", OWNER));
    // 고정 허용 목록은 그대로 쓴다.
    let list = lucia_core::Allowlist::new().allow("kakao", OWNER, lucia_core::UserId("me".into()));
    assert!(access_allows(&Access::Fixed(list), &st.lock().unwrap(), "kakao", OWNER).unwrap());
}

/// 브리지로서 실제 WebSocket을 말하는 하네스: 받은 말은 소켓으로 보내고, 보낸 글은 소켓에서 읽는다.
struct BridgeHarness {
    channel: BridgeChannel,
    st: Arc<Mutex<Store>>,
    sink: futures_util::stream::SplitSink<Ws, WsMessage>,
    frames: mpsc::UnboundedReceiver<Value>,
    irx: mpsc::Receiver<Inbound>,
    sent: Vec<(ConversationId, String)>,
    max_seq: i64,
    next_id: u32,
}

impl BridgeHarness {
    fn collect(&mut self, v: Value) {
        if v["type"] == "send" {
            self.max_seq = self.max_seq.max(v["seq"].as_i64().unwrap_or(0));
            self.sent.push((
                ConversationId(format!("kakao:{}", v["room"].as_str().unwrap())),
                v["text"].as_str().unwrap().to_owned(),
            ));
        }
    }
}

impl ContractHarness for BridgeHarness {
    type Adapter = BridgeChannel;

    fn adapter(&self) -> &BridgeChannel {
        &self.channel
    }

    async fn deliver_inbound(&mut self, sender: &str, conversation: &str, body: &str) -> Inbound {
        self.next_id += 1;
        let frame = inbound(
            &format!("c-{}", self.next_id),
            conversation,
            false,
            sender,
            body,
        );
        self.sink
            .send(WsMessage::Text(frame.to_string().into()))
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(5), self.irx.recv())
            .await
            .expect("받은 편지함 시간 초과")
            .expect("받은 편지함이 닫혔다")
    }

    /// 상자의 마지막 번호까지 소켓에서 받은 뒤 꺼낸다(프레임은 소켓을 거쳐 비동기로 온다).
    fn take_sent(&mut self) -> Vec<(ConversationId, String)> {
        let last = self.st.lock().unwrap().outbox_last("cl-b").unwrap();
        tokio::task::block_in_place(|| {
            tokio::runtime::Handle::current().block_on(async {
                while self.max_seq < last {
                    match tokio::time::timeout(Duration::from_secs(3), self.frames.recv()).await {
                        Ok(Some(v)) => self.collect(v),
                        _ => panic!(
                            "소켓에서 마지막 번호({last})까지 받지 못했다: {}",
                            self.max_seq
                        ),
                    }
                }
                while let Ok(v) = self.frames.try_recv() {
                    self.collect(v);
                }
            })
        });
        std::mem::take(&mut self.sent)
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_bridge_channel_passes_the_channel_contract_over_a_real_websocket() {
    let st = store();
    let token = issue_bridge(&st, "cl-b", Some("42"), &[]);
    let (gw, irx, _prx) = gateway(st.clone());
    let addr = serve(&gw).await;
    let (ws, _) = join(
        addr,
        &token,
        json!({"max_message_chars": 1000, "markup": "plain", "files": true, "typing": true, "notes": true}),
    )
    .await;
    let (sink, mut stream) = ws.split();
    let (tx, frames) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        while let Some(Ok(m)) = stream.next().await {
            if let WsMessage::Text(t) = m
                && let Ok(v) = serde_json::from_str::<Value>(t.as_str())
            {
                let _ = tx.send(v);
            }
        }
    });
    let mut h = BridgeHarness {
        channel: BridgeChannel::new(gw.clone(), &bridge_client(&st)),
        st,
        sink,
        frames,
        irx,
        sent: Vec::new(),
        max_seq: 0,
        next_id: 0,
    };
    contract::run_all_with(&mut h, |name| ConversationId(format!("kakao:{name}"))).await;
}
