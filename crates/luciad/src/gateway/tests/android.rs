//! 안드로이드 기기(결정 0073)의 시험: 실제 WebSocket으로 붙어 범위·welcome·hello 저장·명령 왕복·시간 초과·끊김·
//! 큰 답·새 연결·취소와, 화면 그림 올리기(HTTP)를 본다.

use super::desk::{get, http, json_of};
use super::*;

use axum::body::Body;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nscreen";

fn all_ops() -> Value {
    json!([
        "info",
        "screen",
        "ui",
        "tap",
        "long_press",
        "swipe",
        "type",
        "key",
        "launch",
        "apps"
    ])
}

fn sample_hello() -> Value {
    json!({"model": "Pixel 8", "sdk": 35,
           "screen": {"width": 1080, "height": 2400, "density": 2.625},
           "abilities": all_ops(), "agent": "lucia-android-agent 0.1"})
}

/// 기기 클라이언트(`cl-a`)를 발급하고 토큰을 돌려준다.
fn issue_device(st: &Arc<Mutex<Store>>, scopes: &[&str]) -> String {
    let token = issue(st, "cl-a", "device");
    let scopes: Vec<String> = scopes.iter().map(|s| (*s).to_owned()).collect();
    st.lock()
        .unwrap()
        .set_client_scopes("cl-a", &scopes)
        .unwrap();
    token
}

struct Rig {
    st: Arc<Mutex<Store>>,
    gw: Arc<Gateway>,
    events: mpsc::UnboundedReceiver<crate::events::Poke>,
    irx: mpsc::Receiver<Inbound>,
    addr: SocketAddr,
    token: String,
}

async fn rig(scopes: &[&str]) -> Rig {
    let st = store();
    let token = issue_device(&st, scopes);
    let (gw, irx, _prx) = gateway(st.clone());
    let (tx, events) = mpsc::unbounded_channel();
    gw.set_events(tx);
    let addr = serve(&gw).await;
    Rig {
        st,
        gw,
        events,
        irx,
        addr,
        token,
    }
}

/// `android`를 실어 붙은 소켓과 welcome.
async fn join(r: &Rig, android: Value) -> (Ws, Value) {
    let mut ws = connect(r.addr).await;
    let welcome = hello(
        &mut ws,
        json!({"type": "hello", "token": r.token, "android": android}),
    )
    .await;
    (ws, welcome)
}

/// 명령 하나를 보내는 일을 따로 띄운다.
fn command(
    gw: &Arc<Gateway>,
    op: &str,
    args: Value,
    timeout: Duration,
) -> tokio::task::JoinHandle<Result<Value, AndroidError>> {
    let (gw, op) = (gw.clone(), op.to_owned());
    tokio::spawn(async move { gw.android_command("cl-a", &op, args, timeout).await })
}

fn result_ok(id: &str, data: Value) -> Value {
    json!({"type": "command_result", "id": id, "ok": true, "data": data})
}

async fn done(
    h: tokio::task::JoinHandle<Result<Value, AndroidError>>,
) -> Result<Value, AndroidError> {
    tokio::time::timeout(Duration::from_secs(5), h)
        .await
        .expect("명령이 끝나지 않았다")
        .unwrap()
}

/// 잠깐 기다려도 이 소켓에 프레임이 오지 않는다.
async fn silent(ws: &mut Ws) {
    let r = tokio::time::timeout(Duration::from_millis(300), ws.next()).await;
    assert!(r.is_err(), "아무것도 오지 않아야 한다: {r:?}");
}

fn upload(token: &str, name: &str, body: Vec<u8>) -> axum::http::Request<Body> {
    axum::http::Request::post(format!("/v1/files?name={name}&keep=short"))
        .header("authorization", format!("Bearer {token}"))
        .body(Body::from(body))
        .unwrap()
}

// ---------- hello ----------

#[test]
fn android_hello_is_normalized() {
    let d = AndroidHello::normalize(None);
    assert_eq!(d, AndroidHello::default());
    assert!(d.abilities.is_empty() && d.screen.is_none());
    let h = AndroidHello::normalize(Some(&sample_hello()));
    assert_eq!(h.model.as_deref(), Some("Pixel 8"));
    assert_eq!(h.sdk, Some(35));
    let screen = h.screen.clone().unwrap();
    assert_eq!((screen.width, screen.height), (1080, 2400));
    assert_eq!(screen.density, Some(2.625));
    assert_eq!(h.abilities.len(), 10);
    assert!(h.can("tap") && !h.can("shell"));
    // 모르는 명령은 버리고, 중복은 합치고, 표의 순서로 둔다. 길이·범위를 다시 잡는다.
    let odd = AndroidHello::normalize(Some(&json!({
        "model": format!("  {}\n  끝", "가".repeat(200)), "agent": "a\tb", "sdk": 99999,
        "screen": {"width": 0, "height": 2400}, "abilities": ["TYPE", "tap", "tap", "shell", 5, "info"],
        "extra": 1
    })));
    assert_eq!(odd.model.as_ref().unwrap().chars().count(), 80);
    assert!(!odd.model.as_ref().unwrap().contains('\n'));
    assert_eq!(odd.agent.as_deref(), Some("a b"));
    assert_eq!(odd.sdk, None, "범위 밖");
    assert_eq!(odd.screen, None, "한쪽이 틀리면 화면 크기는 없다");
    assert_eq!(odd.abilities, ["info", "tap", "type"]);
    // 틀린 꼴은 없는 것으로 둔다(실수로 소수점이 붙은 정수는 받는다).
    let bad = AndroidHello::normalize(Some(&json!({
        "model": 5, "sdk": "35", "screen": {"width": 1080.0, "height": -1}, "abilities": "tap"
    })));
    assert_eq!(bad, AndroidHello::default());
    let float = AndroidHello::normalize(Some(&json!({"sdk": 35.0})));
    assert_eq!(float.sdk, Some(35));
    assert_eq!(
        AndroidHello::normalize(Some(&json!("x"))),
        AndroidHello::default()
    );
    // 저장한 JSON을 다시 읽어도 같다.
    let again = AndroidHello::normalize(Some(&h.to_json(Utc::now())));
    assert_eq!(again, h);
}

#[tokio::test]
async fn welcome_accepts_android_with_the_scope_and_stores_the_hello() {
    let r = rig(&[scopes::ANDROID_CONTROL]).await;
    let (_ws, w) = join(&r, sample_hello()).await;
    assert_eq!(w["type"], "welcome");
    assert_eq!(w["v"], 2);
    assert_eq!(w["role"], "device");
    assert_eq!(w["client"], "cl-a");
    let c = &w["capabilities"];
    assert_eq!(c["events"], true);
    assert_eq!(c["activity"], true);
    assert_eq!(c["short_files"], true);
    assert_eq!(
        w["android"],
        json!({"accepted": true, "max_result_bytes": 61440, "max_screen_bytes": 4194304, "max_nodes": 300})
    );
    // 마지막으로 알린 것은 설정 `client.<id>.hello`에 `kind: android`로 남는다.
    let stored: Value = serde_json::from_str(
        &r.st
            .lock()
            .unwrap()
            .setting(&hello_key("cl-a"))
            .unwrap()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(stored["kind"], "android");
    assert_eq!(stored["model"], "Pixel 8");
    assert_eq!(stored["sdk"], 35);
    assert_eq!(stored["screen"]["width"], 1080);
    assert_eq!(stored["agent"], "lucia-android-agent 0.1");
    assert_eq!(stored["abilities"].as_array().unwrap().len(), 10);
    assert!(stored["seen_at"].as_str().is_some());
    let (hello, seen) = stored_android(&r.st.lock().unwrap(), "cl-a").unwrap();
    assert_eq!(hello.model.as_deref(), Some("Pixel 8"));
    assert!(seen.is_some());
    // 연결된 기기 목록과 온라인 표시. 앱 연결 표에는 없다.
    let list = r.gw.android_devices();
    assert_eq!(list.len(), 1);
    assert_eq!(
        (list[0].client_id.as_str(), list[0].name.as_str()),
        ("cl-a", "시험 앱")
    );
    assert_eq!(list[0].hello.model.as_deref(), Some("Pixel 8"));
    assert!(r.gw.android_online("cl-a") && r.gw.online("cl-a"));
    assert!(!r.gw.conns.lock().unwrap().contains_key("cl-a"));
}

#[tokio::test]
async fn without_the_scope_android_is_refused_but_events_still_work() {
    let mut r = rig(&[]).await;
    let (mut ws, w) = join(&r, sample_hello()).await;
    assert_eq!(
        w["android"],
        json!({"accepted": false, "reason": "android_control 범위가 없다"})
    );
    assert!(w["capabilities"].get("short_files").is_none());
    assert_eq!(w["capabilities"]["events"], true);
    assert!(
        r.st.lock()
            .unwrap()
            .setting(&hello_key("cl-a"))
            .unwrap()
            .is_none(),
        "받지 않은 hello는 남기지 않는다"
    );
    assert!(r.gw.android_devices().is_empty() && !r.gw.android_online("cl-a"));
    assert_eq!(
        r.gw.android_command("cl-a", "tap", json!({}), Duration::from_secs(1))
            .await,
        Err(AndroidError::Offline)
    );
    say(
        &mut ws,
        json!({"type": "event", "key": "k", "text": "도착"}),
    )
    .await;
    assert_eq!(hear(&mut ws).await["type"], "accepted");
    assert!(matches!(
        r.events.recv().await.unwrap(),
        crate::events::Poke::Event(_)
    ));
    // 범위가 있어도 `android`를 싣지 않으면 예전 기기와 같다: welcome에 `android`가 없다.
    r.st.lock()
        .unwrap()
        .set_client_scopes("cl-a", &[scopes::ANDROID_CONTROL.to_owned()])
        .unwrap();
    let mut plain = connect(r.addr).await;
    let w = hello(&mut plain, json!({"type": "hello", "token": r.token})).await;
    assert!(w.get("android").is_none(), "{w}");
    assert!(!r.gw.android_online("cl-a"));
    say(&mut plain, json!({"type": "event", "text": "다시"})).await;
    assert_eq!(hear(&mut plain).await["type"], "accepted");
}

#[tokio::test]
async fn an_android_device_keeps_sending_events_and_activity() {
    let mut r = rig(&[scopes::ANDROID_CONTROL]).await;
    let (mut ws, _) = join(&r, sample_hello()).await;
    say(
        &mut ws,
        json!({"type": "event", "key": "k1", "text": " 충전기 연결 "}),
    )
    .await;
    assert_eq!(hear(&mut ws).await["type"], "accepted");
    match r.events.recv().await.unwrap() {
        crate::events::Poke::Event(ev) => assert_eq!(ev.text, "충전기 연결"),
        other => panic!("이벤트가 아니다: {other:?}"),
    }
    say(&mut ws, json!({"type": "activity", "zone": "home"})).await;
    assert_eq!(hear(&mut ws).await["type"], "activity_ok");
    say(&mut ws, json!({"type": "ping"})).await;
    assert_eq!(hear(&mut ws).await["type"], "pong");
    // 사람이 아니다: 말·누르기·부르기는 받지 않는다.
    for frame in [
        json!({"type": "message", "text": "메일 보내"}),
        json!({"type": "press", "ref": "app:cl-a:1", "action": "approval:x:approve"}),
        json!({"type": "call", "id": "1", "method": "history", "params": {}}),
        json!({"type": "result", "id": "1", "ok": true}),
    ] {
        say(&mut ws, frame.clone()).await;
        assert_eq!(hear(&mut ws).await["code"], "forbidden", "{frame}");
    }
    assert!(
        r.irx.try_recv().is_err(),
        "기기의 글은 사람의 말로 들어가지 않는다"
    );
}

// ---------- 명령 ----------

#[tokio::test]
async fn a_command_round_trips_and_the_device_answer_is_returned() {
    let r = rig(&[scopes::ANDROID_CONTROL]).await;
    let (mut ws, _) = join(&r, sample_hello()).await;
    let h = command(
        &r.gw,
        "tap",
        json!({"x": 540, "y": 2210}),
        Duration::from_secs(5),
    );
    let frame = hear(&mut ws).await;
    assert_eq!(frame["type"], "command");
    assert_eq!(frame["op"], "tap");
    assert_eq!(frame["args"], json!({"x": 540, "y": 2210}));
    let left = frame["timeout_ms"].as_u64().unwrap();
    assert!((4500..=5000).contains(&left), "남은 시간을 알린다: {left}");
    let id = frame["id"].as_str().unwrap();
    assert!(
        id.starts_with("c-") && id.len() == 10 && id[2..].chars().all(|c| c.is_ascii_hexdigit()),
        "{id}"
    );
    say(&mut ws, result_ok(id, json!({"hit": true}))).await;
    assert_eq!(done(h).await, Ok(json!({"hit": true})));
    // 실패 답은 기기의 오류 코드와 함께.
    let h = command(&r.gw, "info", json!({}), Duration::from_secs(5));
    let frame = hear(&mut ws).await;
    say(
        &mut ws,
        json!({"type": "command_result", "id": frame["id"], "ok": false,
               "error": {"code": "Locked", "message": "화면이\n잠겨 있다"}}),
    )
    .await;
    let err = done(h).await.unwrap_err();
    assert_eq!(
        err,
        AndroidError::Device {
            code: "locked".into(),
            message: "화면이 잠겨 있다".into()
        }
    );
    assert_eq!(err.code(), "locked");
    // 코드가 비었거나 이상하면 `failed`.
    let h = command(&r.gw, "info", json!({}), Duration::from_secs(5));
    let frame = hear(&mut ws).await;
    say(
        &mut ws,
        json!({"type": "command_result", "id": frame["id"], "ok": false}),
    )
    .await;
    assert_eq!(done(h).await.unwrap_err().code(), "failed");
    // 알린 능력에 없는 명령은 보내지 않는다.
    drop(ws);
    let r2 = rig(&[scopes::ANDROID_CONTROL]).await;
    let (mut ws, _) = join(&r2, json!({"abilities": ["info"]})).await;
    assert_eq!(
        r2.gw
            .android_command("cl-a", "tap", json!({}), Duration::from_secs(1))
            .await,
        Err(AndroidError::Unsupported("tap".into()))
    );
    silent(&mut ws).await;
}

#[tokio::test]
async fn commands_go_one_at_a_time_per_device() {
    let r = rig(&[scopes::ANDROID_CONTROL]).await;
    let (mut ws, _) = join(&r, sample_hello()).await;
    let first = command(&r.gw, "ui", json!({}), Duration::from_secs(5));
    let first_frame = hear(&mut ws).await;
    let second = command(&r.gw, "info", json!({}), Duration::from_secs(5));
    // 앞 명령이 끝나기 전에는 다음 명령이 가지 않는다.
    silent(&mut ws).await;
    say(
        &mut ws,
        result_ok(first_frame["id"].as_str().unwrap(), json!({"n": 1})),
    )
    .await;
    assert_eq!(done(first).await, Ok(json!({"n": 1})));
    let second_frame = hear(&mut ws).await;
    assert_eq!(second_frame["op"], "info");
    say(
        &mut ws,
        result_ok(second_frame["id"].as_str().unwrap(), json!({"n": 2})),
    )
    .await;
    assert_eq!(done(second).await, Ok(json!({"n": 2})));
    // 차례를 못 얻으면 Busy.
    let slow = command(&r.gw, "ui", json!({}), Duration::from_secs(5));
    let slow_frame = hear(&mut ws).await;
    assert_eq!(
        r.gw.android_command("cl-a", "info", json!({}), Duration::from_millis(100))
            .await,
        Err(AndroidError::Busy)
    );
    say(
        &mut ws,
        result_ok(slow_frame["id"].as_str().unwrap(), json!({})),
    )
    .await;
    done(slow).await.unwrap();
}

#[tokio::test]
async fn waiting_for_the_turn_and_for_the_answer_share_one_timeout() {
    let r = rig(&[scopes::ANDROID_CONTROL]).await;
    let (mut ws, _) = join(&r, sample_hello()).await;
    let first = command(&r.gw, "ui", json!({}), Duration::from_secs(5));
    let first_frame = hear(&mut ws).await;
    // 둘째는 차례를 기다리느라 시간을 쓴다. 기기가 아는 기다림은 그만큼 줄고, 전체는 처음 정한 시간을 넘지 않는다.
    let started = Instant::now();
    let second = command(&r.gw, "info", json!({}), Duration::from_millis(900));
    tokio::time::sleep(Duration::from_millis(400)).await;
    say(
        &mut ws,
        result_ok(first_frame["id"].as_str().unwrap(), json!({})),
    )
    .await;
    done(first).await.unwrap();
    let frame = hear(&mut ws).await;
    let left = frame["timeout_ms"].as_u64().unwrap();
    assert!(
        (1..=520).contains(&left),
        "차례를 기다린 만큼 줄었다: {left}"
    );
    assert_eq!(done(second).await, Err(AndroidError::Timeout));
    assert!(
        started.elapsed() < Duration::from_millis(1400),
        "차례와 답이 timeout 하나를 나눠 쓴다: {:?}",
        started.elapsed()
    );
}

#[tokio::test]
async fn a_command_times_out_and_the_late_answer_is_dropped() {
    let r = rig(&[scopes::ANDROID_CONTROL]).await;
    let (mut ws, _) = join(&r, sample_hello()).await;
    let h = command(&r.gw, "ui", json!({}), Duration::from_millis(200));
    let late = hear(&mut ws).await;
    assert_eq!(done(h).await, Err(AndroidError::Timeout));
    // 늦은 답: 아무 일도 없고 오류도 돌려주지 않는다. 다음 명령은 그대로 된다.
    say(
        &mut ws,
        result_ok(late["id"].as_str().unwrap(), json!({"late": true})),
    )
    .await;
    silent(&mut ws).await;
    let h = command(&r.gw, "info", json!({}), Duration::from_secs(5));
    let frame = hear(&mut ws).await;
    assert_ne!(frame["id"], late["id"]);
    // 모르는 번호의 답도 버린다(이 명령은 영향을 받지 않는다).
    say(&mut ws, result_ok("c-00000000", json!({}))).await;
    say(
        &mut ws,
        result_ok(frame["id"].as_str().unwrap(), json!({"ok": 1})),
    )
    .await;
    assert_eq!(done(h).await, Ok(json!({"ok": 1})));
}

#[tokio::test]
async fn a_disconnect_fails_the_pending_command() {
    let r = rig(&[scopes::ANDROID_CONTROL]).await;
    let (mut ws, _) = join(&r, sample_hello()).await;
    let h = command(&r.gw, "ui", json!({}), Duration::from_secs(30));
    hear(&mut ws).await;
    ws.close(None).await.unwrap();
    assert_eq!(done(h).await, Err(AndroidError::Offline));
    // 끊긴 뒤에는 표에서도 빠진다.
    for _ in 0..50 {
        if !r.gw.android_online("cl-a") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(!r.gw.android_online("cl-a") && r.gw.android_devices().is_empty());
    assert_eq!(
        r.gw.android_command("cl-a", "ui", json!({}), Duration::from_secs(1))
            .await,
        Err(AndroidError::Offline)
    );
}

#[tokio::test]
async fn an_oversized_answer_fails_the_command() {
    let r = rig(&[scopes::ANDROID_CONTROL]).await;
    let (mut ws, _) = join(&r, sample_hello()).await;
    // 60 KiB를 넘고 프레임 한도(64 KiB)는 넘지 않는 답: 소켓이 닫히지 않고 명령만 실패한다.
    let h = command(&r.gw, "ui", json!({}), Duration::from_secs(5));
    let frame = hear(&mut ws).await;
    let big = result_ok(
        frame["id"].as_str().unwrap(),
        json!({"nodes": "가".repeat(20_700)}),
    );
    let size = big.to_string().len();
    assert!(size > 60 * 1024 && size < 64 * 1024, "{size}");
    say(&mut ws, big).await;
    assert_eq!(done(h).await, Err(AndroidError::TooLarge));
    assert_eq!(hear(&mut ws).await["code"], "too_large");
    // 한도 안의 답(61,440바이트 이하)은 받는다.
    let h = command(&r.gw, "ui", json!({}), Duration::from_secs(5));
    let frame = hear(&mut ws).await;
    let fits = result_ok(
        frame["id"].as_str().unwrap(),
        json!({"nodes": "a".repeat(60_000)}),
    );
    assert!(fits.to_string().len() <= 60 * 1024);
    say(&mut ws, fits).await;
    assert!(done(h).await.is_ok());
}

#[tokio::test]
async fn a_new_connection_replaces_the_old_one() {
    let r = rig(&[scopes::ANDROID_CONTROL]).await;
    let (mut old, _) = join(&r, sample_hello()).await;
    let pending = command(&r.gw, "ui", json!({}), Duration::from_secs(30));
    hear(&mut old).await;
    let (mut new, _) = join(&r, sample_hello()).await;
    // 옛 연결에는 `replaced`가 가고 닫힌다. 그 연결에 기다리던 명령은 실패한다.
    assert_eq!(hear(&mut old).await["code"], "replaced");
    assert_eq!(done(pending).await, Err(AndroidError::Offline));
    let closed = tokio::time::timeout(Duration::from_secs(5), old.next())
        .await
        .unwrap();
    assert!(matches!(
        closed,
        None | Some(Ok(WsMessage::Close(_))) | Some(Err(_))
    ));
    // 새 연결이 기기다(옛 연결이 늦게 끊겨도 표를 지우지 않는다).
    assert!(r.gw.android_online("cl-a"));
    let h = command(&r.gw, "info", json!({}), Duration::from_secs(5));
    let frame = hear(&mut new).await;
    say(
        &mut new,
        result_ok(frame["id"].as_str().unwrap(), json!({})),
    )
    .await;
    assert!(done(h).await.is_ok());
    assert_eq!(r.gw.android_devices().len(), 1);
}

#[tokio::test]
async fn revoking_a_device_drops_its_connection() {
    let r = rig(&[scopes::ANDROID_CONTROL]).await;
    let (mut ws, _) = join(&r, sample_hello()).await;
    let h = command(&r.gw, "ui", json!({}), Duration::from_secs(30));
    hear(&mut ws).await;
    r.st.lock()
        .unwrap()
        .revoke_client("cl-a", Utc::now())
        .unwrap();
    r.gw.disconnect("cl-a");
    assert_eq!(done(h).await, Err(AndroidError::Offline));
    assert!(!r.gw.android_online("cl-a"));
    let closed = tokio::time::timeout(Duration::from_secs(5), ws.next())
        .await
        .unwrap();
    assert!(matches!(
        closed,
        None | Some(Ok(WsMessage::Close(_))) | Some(Err(_))
    ));
    // 취소한 토큰은 다시 붙지 못한다.
    let mut again = connect(r.addr).await;
    say(
        &mut again,
        json!({"type": "hello", "token": r.token, "android": sample_hello()}),
    )
    .await;
    assert_eq!(hear(&mut again).await["code"], "unauthorized");
}

#[tokio::test]
async fn only_android_devices_answer_commands() {
    // 앱의 연결에서 온 `command_result`는 받지 않는다.
    let st = store();
    let token = issue(&st, "cl-1", "app");
    let (gw, _irx, _prx) = gateway(st);
    let addr = serve(&gw).await;
    let mut ws = connect(addr).await;
    hello(&mut ws, json!({"type": "hello", "token": token})).await;
    say(&mut ws, result_ok("c-00000000", json!({}))).await;
    assert_eq!(hear(&mut ws).await["code"], "forbidden");
    // 범위가 없는 기기도 마찬가지다.
    let r = rig(&[]).await;
    let (mut ws, _) = join(&r, sample_hello()).await;
    say(&mut ws, result_ok("c-00000000", json!({}))).await;
    assert_eq!(hear(&mut ws).await["code"], "forbidden");
}

// ---------- 화면 그림 올리기(HTTP) ----------

#[tokio::test]
async fn a_device_uploads_screenshots_only_with_the_scope_and_only_images() {
    let st = store();
    let token = issue_device(&st, &[scopes::ANDROID_CONTROL]);
    let (gw, _irx, _prx) = gateway(st.clone());
    // PNG·JPEG·WebP는 받는다. 대화는 `android:<클라이언트>`고 늘 짧게 둔다(`keep=short`을 빼도).
    for (name, bytes, mime) in [
        ("screen.png", PNG.to_vec(), "image/png"),
        ("screen.jpg", b"\xFF\xD8\xFFscreen".to_vec(), "image/jpeg"),
        (
            "screen.webp",
            b"RIFF\x04\0\0\0WEBPscreen".to_vec(),
            "image/webp",
        ),
    ] {
        let (status, body) = http(&gw, upload(&token, name, bytes)).await;
        assert_eq!(status, 201, "{name}: {}", String::from_utf8_lossy(&body));
        let out = json_of(&body);
        assert_eq!(out["mime"], mime);
        assert_eq!(out["kind"], "image");
        assert!(out["expires_at"].is_string(), "짧게 둔다");
        let rec = gw
            .files
            .get()
            .unwrap()
            .get(out["id"].as_str().unwrap())
            .unwrap();
        assert_eq!(rec.conversation.as_deref(), Some("android:cl-a"));
    }
    let no_keep = axum::http::Request::post("/v1/files?name=screen.png")
        .header("authorization", format!("Bearer {token}"))
        .body(Body::from(PNG.to_vec()))
        .unwrap();
    let (status, body) = http(&gw, no_keep).await;
    assert_eq!(status, 201);
    assert!(json_of(&body)["expires_at"].is_string(), "기기는 늘 짧게");
    // 그림이 아닌 것은 이름이 그림이어도 받지 않는다(내용으로 가린다). GIF와 PDF·글도.
    for bytes in [
        b"just text".to_vec(),
        b"GIF89a....".to_vec(),
        b"%PDF-1.7 ...".to_vec(),
        b"PK\x03\x04zip".to_vec(),
    ] {
        let (status, body) = http(&gw, upload(&token, "screen.png", bytes)).await;
        assert_eq!(status, 400, "{}", String::from_utf8_lossy(&body));
        assert_eq!(json_of(&body)["error"]["code"], "bad_file");
    }
    // 4 MiB까지: 정확히 4 MiB는 받고 1바이트라도 넘으면 413.
    let mut at_limit = PNG.to_vec();
    at_limit.resize(4 * 1024 * 1024, 0);
    assert_eq!(
        http(&gw, upload(&token, "screen.png", at_limit.clone()))
            .await
            .0,
        201
    );
    at_limit.push(0);
    assert_eq!(
        http(&gw, upload(&token, "screen.png", at_limit)).await.0,
        413
    );
    // 빈 파일, 잘못된 keep.
    assert_eq!(
        http(&gw, upload(&token, "screen.png", Vec::new())).await.0,
        400
    );
    let bad_keep = axum::http::Request::post("/v1/files?name=screen.png&keep=forever")
        .header("authorization", format!("Bearer {token}"))
        .body(Body::from(PNG.to_vec()))
        .unwrap();
    assert_eq!(http(&gw, bad_keep).await.0, 400);
}

#[tokio::test]
async fn a_device_gets_nothing_else_over_http_and_needs_the_scope_to_upload() {
    let st = store();
    let token = issue_device(&st, &[scopes::ANDROID_CONTROL]);
    let (gw, _irx, _prx) = gateway(st.clone());
    let (status, body) = http(&gw, upload(&token, "screen.png", PNG.to_vec())).await;
    assert_eq!(status, 201);
    let id = json_of(&body)["id"].as_str().unwrap().to_owned();
    // 올리기 말고는 범위가 있어도 403이다(읽기·받기·푸시·내 정보).
    for path in [
        "/v1/me",
        "/v1/history",
        &format!("/v1/files/{id}"),
        "/v1/expressions",
        "/v1/profile",
    ] {
        assert_eq!(http(&gw, get(path, &token)).await.0, 403, "{path}");
    }
    let push = axum::http::Request::put("/v1/push")
        .header("authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(Body::from(r#"{"token":"t","platform":"fcm"}"#))
        .unwrap();
    assert_eq!(http(&gw, push).await.0, 403);
    // 범위가 없는 기기는 올리지도 못한다.
    st.lock().unwrap().set_client_scopes("cl-a", &[]).unwrap();
    let (status, _) = http(&gw, upload(&token, "screen.png", PNG.to_vec())).await;
    assert_eq!(status, 403);
    // 토큰이 없거나 틀리면 401.
    assert_eq!(
        http(&gw, upload("lucia_wrong", "screen.png", PNG.to_vec()))
            .await
            .0,
        401
    );
}

#[tokio::test]
async fn a_device_screenshot_is_not_downloadable_by_the_app_and_uploads_are_capped() {
    let st = store();
    let token = issue_device(&st, &[scopes::ANDROID_CONTROL]);
    let app = issue(&st, "cl-app", "app");
    let (gw, _irx, _prx) = gateway(st.clone());
    let (_, body) = http(&gw, upload(&token, "screen.png", PNG.to_vec())).await;
    let id = json_of(&body)["id"].as_str().unwrap().to_owned();
    // 그 화면 사본은 `android:` 대화의 것이라 앱이 받아 가지 못한다(데몬이 Lucia에게만 보인다).
    assert_eq!(
        http(&gw, get(&format!("/v1/files/{id}"), &app)).await.0,
        404
    );
    // 한 시간 한도를 넘으면 429.
    for _ in 1..SCREENS_PER_HOUR_FOR_TEST {
        assert!(gw.androids.take_upload("cl-a"));
    }
    let (status, body) = http(&gw, upload(&token, "screen.png", PNG.to_vec())).await;
    assert_eq!(status, 429, "{}", String::from_utf8_lossy(&body));
}

const SCREENS_PER_HOUR_FOR_TEST: usize = super::super::android::SCREENS_PER_HOUR;

// ---------- 참고 시뮬레이터(개발용 점검) ----------

/// 사람이 대화 중인 호출자로 도구를 부른다.
async fn human<F: std::future::Future>(f: F) -> F::Output {
    crate::android_tools::testing::as_caller(true, f).await
}

/// 참고 시뮬레이터(`tools/reference-clients/android-sim.mjs`)가 이 데몬과 끝까지 맞물리는지 본다: 붙기, 화면 요소와 줄인 그림
/// 좌표, 글 바꾸기·이어 붙이기, 승인 뒤 보내기, `no_focus`. node가 있어야 해서 평소에는 돌리지 않는다:
/// `cargo test -p luciad --bin luciad reference_simulator -- --ignored`(node 경로는 `LUCIA_NODE_BIN`, 기본 `~/.local/opt/node/bin/node`).
#[tokio::test(flavor = "multi_thread")]
#[ignore = "node가 필요한 개발용 점검"]
async fn the_reference_simulator_works_end_to_end_with_the_daemon() {
    use crate::android_tools::{
        AndroidKey, AndroidLook, AndroidTap, AndroidTools, AndroidType, SlotDevices,
    };
    use crate::approvals::AndroidActionExec as _;
    let r = rig(&[scopes::ANDROID_CONTROL]).await;
    let node = std::env::var("LUCIA_NODE_BIN").unwrap_or_else(|_| {
        format!(
            "{}/.local/opt/node/bin/node",
            std::env::var("HOME").unwrap_or_default()
        )
    });
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tools/reference-clients/android-sim.mjs"
    );
    let mut sim = tokio::process::Command::new(node)
        .arg(script)
        .arg("--url")
        .arg(format!("ws://{}/v1/ws", r.addr))
        .env("LUCIA_TOKEN", &r.token)
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .expect("node로 시뮬레이터를 띄운다");
    for _ in 0..100 {
        if r.gw.android_online("cl-a") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(r.gw.android_online("cl-a"), "시뮬레이터가 붙지 않았다");
    let devices = r.gw.android_devices();
    assert_eq!(devices[0].hello.model.as_deref(), Some("Lucia Sim"));
    assert_eq!(devices[0].hello.abilities.len(), 10);

    let slot: crate::mcp::AppSlot = Arc::default();
    let _ = slot.set(r.gw.clone());
    let (posts_tx, mut posts) = mpsc::unbounded_channel();
    let tools = Arc::new(AndroidTools::new(
        Arc::new(SlotDevices(slot)),
        r.gw.files.get().unwrap().clone(),
        r.st.clone(),
        Some(posts_tx),
        crate::browser::tools::ToolsConfig {
            approval_wait: Duration::from_secs(10),
            ..crate::browser::tools::ToolsConfig::default()
        },
    ));
    // 보기: 줄인 그림(108x240)이라 좌표는 그림 기준(1/10)이다.
    let look = human(tools.look(None, true, None)).await;
    let body = look.screen.clone().unwrap().1;
    assert!(look.image.is_some(), "{}", look.note);
    assert!(look.note.contains("0.10배로 줄었다"), "{}", look.note);
    assert!(
        body.contains("\"보내기\" #send 93,215–106,227 누름"),
        "{body}"
    );
    let n_of = |res: &str| -> String {
        let line = body
            .lines()
            .find(|l| l.contains(res))
            .unwrap_or_else(|| panic!("{res}: {body}"));
        line.split_whitespace().next().unwrap().to_owned()
    };
    // 입력 칸에 글을 넣고(칸을 먼저 누른다) 한 번 더 바꾼 뒤 이어 붙인다.
    let input = n_of("#input");
    let out = human(tools.type_text(
        AndroidType {
            text: "처음".into(),
            node: Some(input.clone()),
            ..AndroidType::default()
        },
        None,
    ))
    .await;
    assert!(out.note.starts_with("했다"), "{}", out.note);
    human(tools.type_text(
        AndroidType {
            text: "안녕".into(),
            ..AndroidType::default()
        },
        None,
    ))
    .await;
    human(tools.type_text(
        AndroidType {
            text: "하세요".into(),
            append: true,
            ..AndroidType::default()
        },
        None,
    ))
    .await;
    let after = human(tools.look(None, false, None)).await.screen.unwrap().1;
    assert!(after.contains("n") && after.contains("#input"), "{after}");
    // 보내기는 승인 카드: 승인 전에는 메시지가 없다.
    let send = n_of("#send");
    let (t2, send2) = (tools.clone(), send.clone());
    let call = tokio::spawn(crate::android_tools::testing::as_caller(true, async move {
        t2.tap(
            AndroidTap {
                node: Some(send2),
                ..AndroidTap::default()
            },
            None,
        )
        .await
    }));
    let id = posts.recv().await.unwrap();
    let before = human(tools.look(None, false, None)).await.screen.unwrap().1;
    assert!(
        !before.contains("#message"),
        "승인 전에는 아무 일도 없다: {before}"
    );
    let payload = r.st.lock().unwrap().approval(&id).unwrap().unwrap().payload;
    assert_eq!(payload["package"], "com.example.chat");
    tools
        .run_approved(&id, &payload)
        .await
        .expect("승인 뒤 실행");
    assert!(call.await.unwrap().note.contains("승인해 실행했다"));
    let sent = human(tools.look(None, false, None)).await.screen.unwrap().1;
    assert!(
        sent.contains("\"안녕하세요\"") && sent.contains("#message"),
        "글은 바꾸고(안녕) 이어 붙였다(하세요): {sent}"
    );
    // 홈으로 나가면 초점이 없다: 해제 모드(사람 있음)에서 글 넣기는 `no_focus`로 답이 온다.
    human(tools.key(
        AndroidKey {
            key: "home".into(),
            ..AndroidKey::default()
        },
        None,
    ))
    .await;
    crate::android_tools::testing::set_mode(&r.st, crate::security::Mode::Open);
    let out = human(tools.type_text(
        AndroidType {
            text: "x".into(),
            ..AndroidType::default()
        },
        None,
    ))
    .await;
    assert!(out.note.contains("no_focus"), "{}", out.note);
    let _ = AndroidLook::default();
    let _ = sim.kill().await;
}
