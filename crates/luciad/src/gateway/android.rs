//! 안드로이드 기기(결정 0073, 사양 `docs/android-device-api.md`): 격리된 안드로이드 기기 쪽 프로그램이 기기 역할로 붙고,
//! 데몬이 `command`를 보내 화면을 보고 누른다.
//!
//! - 기기 역할(`device`)의 연결은 모두 여기서 돌본다. 이벤트(`event`)·활동(`activity`)·`ping`은 `android` 없이도 된다.
//!   토큰에 범위 `android_control`이 있고 `hello.android`를 실었을 때만 명령을 받는다.
//! - 기기 연결은 앱 연결 표(`Gateway::conns`)에 넣지 않는다(앱에 가는 번호 없는 프레임과 자리·책상 상태에 섞이지 않게).
//!   [`Androids`]에 클라이언트마다 하나만 둔다. 새 연결이 오면 옛 연결에 `replaced` 오류를 보내고 닫는다.
//! - 명령은 기기마다 한 번에 하나씩 보낸다([`Gateway::android_command`]). 답은 `command_result`로 오고, 늦은 답과 모르는
//!   번호의 답은 버린다. 연결이 끊기면 기다리던 명령은 실패로 끝난다.
//! - 기기가 알린 능력(`hello.android`)은 다듬어 설정 [`hello_key`]에 JSON(`kind: "android"`)으로 남긴다.
//!   기기는 믿지 않는 쪽이라 길이와 값의 범위를 모두 데몬이 다시 잡는다.
//! - 기기는 사람이 아니다: 말(`message`)·누르기(`press`)·부르기(`call`)는 `forbidden`이다.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::ws::{Message, WebSocket};
use chrono::{DateTime, Utc};
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt as _, StreamExt as _};
use lucia_store::Store;
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use super::{
    ClientFrame, EventBudget, Gateway, PROTOCOL_VERSION, error_frame, hello_key, scopes, take_event,
};

/// 기기가 할 수 있는 명령의 이름(사양 4장). 모르는 이름은 `hello`에서 버린다.
pub const OPS: &[&str] = &[
    "info",
    "screen",
    "ui",
    "tap",
    "long_press",
    "swipe",
    "type",
    "key",
    "launch",
    "apps",
];
/// `command_result` 프레임 하나의 최대 바이트(원문 기준). 넘으면 실패로 본다. 요소 300개(요소마다 약 200~300바이트)가
/// 들어가고, 받는 프레임 한도(64 KiB) 안에 남도록 60 KiB로 둔다.
pub const MAX_RESULT_BYTES: usize = 60 * 1024;
/// 화면 그림 하나의 최대 바이트(`POST /v1/files`).
pub const MAX_SCREEN_BYTES: usize = 4 * 1024 * 1024;
/// 한 화면의 요소 수 상한(사양 4장).
pub const MAX_NODES: usize = 300;
/// 명령 하나가 답을 기다리는 기본 시간.
pub const COMMAND_TIMEOUT: Duration = Duration::from_secs(20);
/// 기기 하나가 한 시간에 올릴 수 있는 화면 그림 수 [제안]. 새어 나간 토큰이 디스크를 채우지 못하게 하되, 동작마다 앞뒤로
/// 화면을 보는 긴 작업이 닿지 않게 넉넉히 잡았다.
pub const SCREENS_PER_HOUR: usize = 600;
/// 이름·에이전트 글의 최대 글자 수.
const TEXT_MAX: usize = 80;
/// 화면 크기로 받는 값의 범위(픽셀).
const SCREEN_DIM_MAX: u64 = 20_000;

/// 기기가 알린 화면 크기(좌표는 모두 이 픽셀 기준이다).
#[derive(Debug, Clone, PartialEq)]
pub struct AndroidScreen {
    pub width: u32,
    pub height: u32,
    pub density: Option<f64>,
}

/// 기기가 `hello.android`로 알린 것을 다듬은 것.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AndroidHello {
    pub model: Option<String>,
    pub agent: Option<String>,
    pub sdk: Option<u32>,
    pub screen: Option<AndroidScreen>,
    /// 할 수 있는 명령([`OPS`]의 이름, 표의 순서, 중복 없이).
    pub abilities: Vec<String>,
}

impl AndroidHello {
    /// `hello.android`(또는 저장해 둔 값)를 읽는다. 모르는 필드는 버리고, 틀린 꼴·범위 밖의 값은 없는 것으로 둔다.
    pub fn normalize(raw: Option<&Value>) -> Self {
        let mut hello = Self::default();
        let Some(raw) = raw.filter(|v| v.is_object()) else {
            return hello;
        };
        let text = |key: &str| {
            raw[key]
                .as_str()
                .map(|t| super::bridge::one_line(t, TEXT_MAX))
                .filter(|t| !t.is_empty())
        };
        hello.model = text("model");
        hello.agent = text("agent");
        hello.sdk = number(&raw["sdk"])
            .filter(|n| (1..=1000).contains(n))
            .map(|n| n as u32);
        let screen = &raw["screen"];
        if let (Some(width), Some(height)) = (
            number(&screen["width"]).filter(|n| (1..=SCREEN_DIM_MAX).contains(n)),
            number(&screen["height"]).filter(|n| (1..=SCREEN_DIM_MAX).contains(n)),
        ) {
            hello.screen = Some(AndroidScreen {
                width: width as u32,
                height: height as u32,
                density: screen["density"]
                    .as_f64()
                    .filter(|d| d.is_finite() && (0.1..=20.0).contains(d)),
            });
        }
        if let Some(list) = raw["abilities"].as_array() {
            let named: Vec<String> = list
                .iter()
                .filter_map(Value::as_str)
                .map(|a| a.trim().to_ascii_lowercase())
                .collect();
            hello.abilities = OPS
                .iter()
                .filter(|op| named.iter().any(|n| n == *op))
                .map(|op| (*op).to_owned())
                .collect();
        }
        hello
    }

    /// 설정에 남기는 JSON(`seen_at`은 이 hello를 받은 때). 관리 페이지가 `kind`로 브리지의 것과 가른다.
    pub fn to_json(&self, seen_at: DateTime<Utc>) -> Value {
        json!({
            "kind": "android",
            "model": self.model,
            "agent": self.agent,
            "sdk": self.sdk,
            "screen": self.screen.as_ref().map(|s| json!({
                "width": s.width, "height": s.height, "density": s.density,
            })),
            "abilities": self.abilities,
            "seen_at": seen_at.to_rfc3339(),
        })
    }

    pub fn can(&self, op: &str) -> bool {
        self.abilities.iter().any(|a| a == op)
    }
}

/// 정수로 읽는다(`1080.0`처럼 소수점이 붙은 정수도 받는다).
fn number(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| {
        v.as_f64()
            .filter(|f| f.is_finite() && *f >= 0.0 && f.fract() == 0.0)
            .map(|f| f as u64)
    })
}

/// 이 기기가 마지막으로 알린 것(설정 [`hello_key`]). 아직 연결한 적이 없거나 안드로이드의 것이 아니면 `None`.
/// 관리 페이지가 꺼져 있는 기기도 모델·화면을 보이려고 읽는다.
pub fn stored_android(
    store: &Store,
    client_id: &str,
) -> Option<(AndroidHello, Option<DateTime<Utc>>)> {
    let json: Value =
        serde_json::from_str(&store.setting(&hello_key(client_id)).ok().flatten()?).ok()?;
    (json["kind"].as_str() == Some("android")).then(|| {
        let seen = json["seen_at"]
            .as_str()
            .and_then(|t| DateTime::parse_from_rfc3339(t).ok())
            .map(|t| t.with_timezone(&Utc));
        (AndroidHello::normalize(Some(&json)), seen)
    })
}

/// 지금 연결된 안드로이드 기기 하나(관리 페이지와 Lucia의 도구가 본다).
#[derive(Debug, Clone, PartialEq)]
pub struct AndroidDevice {
    pub client_id: String,
    /// 관리 페이지에서 붙인 이름.
    pub name: String,
    pub hello: AndroidHello,
    /// 이 연결을 맺은 때.
    #[allow(dead_code)] // 관리 페이지(다음 단계)가 읽는 자리.
    pub since: DateTime<Utc>,
}

/// 명령이 실패한 까닭.
#[derive(Debug, Clone, PartialEq)]
pub enum AndroidError {
    /// 기기가 연결돼 있지 않다(기다리던 중 끊긴 것도 같다).
    Offline,
    /// 기기가 알린 능력에 없는 명령이다.
    Unsupported(String),
    /// 앞 명령이 끝나지 않아 차례가 오지 않았다.
    Busy,
    /// 시간 안에 답이 없었다(늦은 답은 버린다).
    Timeout,
    /// 답이 32 KiB를 넘었다.
    TooLarge,
    /// 기기가 실패로 답했다(`code`는 사양 4장의 오류 코드).
    Device { code: String, message: String },
}

impl AndroidError {
    #[allow(dead_code)] // 관리 페이지(다음 단계)와 시험이 읽는 자리.
    pub fn code(&self) -> &str {
        match self {
            Self::Offline => "offline",
            Self::Unsupported(_) => "unsupported",
            Self::Busy => "busy",
            Self::Timeout => "timeout",
            Self::TooLarge => "too_large",
            Self::Device { code, .. } => code,
        }
    }
}

impl std::fmt::Display for AndroidError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Offline => f.write_str("기기가 연결돼 있지 않다"),
            Self::Unsupported(op) => write!(f, "이 기기는 {op} 명령을 하지 못한다"),
            Self::Busy => f.write_str("기기가 앞 명령을 아직 하고 있다"),
            Self::Timeout => f.write_str("기기가 제때 답하지 않았다"),
            Self::TooLarge => f.write_str("기기의 답이 너무 크다(32 KiB까지)"),
            Self::Device { code, message } if message.is_empty() => write!(f, "기기 오류({code})"),
            Self::Device { code, message } => write!(f, "기기 오류({code}): {message}"),
        }
    }
}

/// 기기의 답 하나를 기다리는 자리.
type Pending = oneshot::Sender<Result<Value, AndroidError>>;

/// 연결 하나가 나눠 쓰는 것: 명령을 보내는 통로, 답을 기다리는 명령, 한 번에 하나만 보내는 차례.
struct Shared {
    /// 이 연결의 번호(그 사이 새 연결이 대신했는지 가린다).
    id: u64,
    client_id: String,
    name: String,
    hello: AndroidHello,
    since: DateTime<Utc>,
    tx: mpsc::UnboundedSender<Value>,
    /// 한 번에 명령 하나(앞 명령의 답이나 시간 초과를 기다린 뒤 다음을 보낸다).
    turn: tokio::sync::Mutex<()>,
    pending: Mutex<HashMap<String, Pending>>,
    closed: AtomicBool,
    /// 연결을 끝내라는 신호(새 연결이 대신했거나 취소됐다). 연결 루프가 듣는다.
    stop: CancellationToken,
}

impl Shared {
    fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst) || self.tx.is_closed()
    }

    /// 이 연결을 닫는다: 기다리던 명령은 끊겼다고 답한다.
    fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        let waiting: Vec<Pending> = self
            .pending
            .lock()
            .expect("android pending lock")
            .drain()
            .map(|(_, p)| p)
            .collect();
        for p in waiting {
            let _ = p.send(Err(AndroidError::Offline));
        }
        self.stop.cancel();
    }

    /// 기다리던 명령의 답을 넘긴다. 기다리는 명령이 아니면(늦은 답, 모르는 번호) `false`.
    fn resolve(&self, id: &str, result: Result<Value, AndroidError>) -> bool {
        let waiting = self
            .pending
            .lock()
            .expect("android pending lock")
            .remove(id);
        match waiting {
            Some(p) => {
                let _ = p.send(result);
                true
            }
            None => false,
        }
    }
}

/// 연결된 기기들과 화면 그림 올리기 한도. 모두 클라이언트 ID로 센다.
#[derive(Default)]
pub(super) struct Androids {
    conns: Mutex<HashMap<String, Arc<Shared>>>,
    uploads: Mutex<HashMap<String, VecDeque<Instant>>>,
}

impl Androids {
    /// 취소한 클라이언트의 연결을 끊는다.
    pub(super) fn remove(&self, client_id: &str) {
        let old = self.conns.lock().expect("androids lock").remove(client_id);
        if let Some(old) = old {
            old.close();
        }
    }

    fn live(&self, client_id: &str) -> Option<Arc<Shared>> {
        self.conns
            .lock()
            .expect("androids lock")
            .get(client_id)
            .filter(|s| !s.is_closed())
            .cloned()
    }

    /// 화면 그림 올리기 한 번을 센다. 한 시간 한도를 넘었으면 `false`.
    pub(super) fn take_upload(&self, client_id: &str) -> bool {
        let mut all = self.uploads.lock().expect("androids lock");
        let window = all.entry(client_id.to_owned()).or_default();
        while window
            .front()
            .is_some_and(|t| t.elapsed() > Duration::from_secs(3600))
        {
            window.pop_front();
        }
        if window.len() >= SCREENS_PER_HOUR {
            return false;
        }
        window.push_back(Instant::now());
        true
    }
}

impl Gateway {
    /// 지금 연결된 안드로이드 기기(이름순).
    pub fn android_devices(&self) -> Vec<AndroidDevice> {
        let mut list: Vec<AndroidDevice> = self
            .androids
            .conns
            .lock()
            .expect("androids lock")
            .values()
            .filter(|s| !s.is_closed())
            .map(|s| AndroidDevice {
                client_id: s.client_id.clone(),
                name: s.name.clone(),
                hello: s.hello.clone(),
                since: s.since,
            })
            .collect();
        list.sort_by(|a, b| (&a.name, &a.client_id).cmp(&(&b.name, &b.client_id)));
        list
    }

    /// 이 기기가 지금 명령을 받을 수 있게 연결돼 있는가.
    pub fn android_online(&self, client_id: &str) -> bool {
        self.androids.live(client_id).is_some()
    }

    /// 기기에 명령 하나를 보내고 답을 기다린다(기기마다 한 번에 하나). 기기가 알린 능력에 없는 명령은 보내지 않는다.
    /// 답이 `timeout` 안에 오지 않으면 실패로 끝내고 늦게 온 답은 버린다. 연결이 끊기면 바로 실패한다.
    pub async fn android_command(
        &self,
        client_id: &str,
        op: &str,
        args: Value,
        timeout: Duration,
    ) -> Result<Value, AndroidError> {
        let shared = self.androids.live(client_id).ok_or(AndroidError::Offline)?;
        if !shared.hello.can(op) {
            return Err(AndroidError::Unsupported(op.to_owned()));
        }
        // 차례를 기다리는 시간과 답을 기다리는 시간은 `timeout` 하나를 나눠 쓴다(몰릴 때 두 배가 되지 않게).
        let deadline = tokio::time::Instant::now() + timeout;
        let _turn = tokio::time::timeout_at(deadline, shared.turn.lock())
            .await
            .map_err(|_| AndroidError::Busy)?;
        if shared.is_closed() {
            return Err(AndroidError::Offline);
        }
        let id = format!("c-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
        let (done, answer) = oneshot::channel();
        shared
            .pending
            .lock()
            .expect("android pending lock")
            .insert(id.clone(), done);
        // 위에서 넣은 뒤에 닫혔다면 `close`가 이 명령을 놓쳤을 수 있다.
        if shared.is_closed() {
            shared
                .pending
                .lock()
                .expect("android pending lock")
                .remove(&id);
            return Err(AndroidError::Offline);
        }
        // 기기가 아는 기다림은 남은 시간이다(차례를 기다린 만큼 줄었다).
        let left = deadline.saturating_duration_since(tokio::time::Instant::now());
        let frame = json!({
            "type": "command", "id": id, "op": op, "args": args,
            "timeout_ms": left.as_millis() as u64,
        });
        if shared.tx.send(frame).is_err() {
            shared
                .pending
                .lock()
                .expect("android pending lock")
                .remove(&id);
            return Err(AndroidError::Offline);
        }
        match tokio::time::timeout_at(deadline, answer).await {
            Ok(Ok(result)) => result,
            // 보내는 쪽이 버려졌다: 연결이 끊기거나 새 연결이 대신했다.
            Ok(Err(_)) => Err(AndroidError::Offline),
            Err(_) => {
                shared
                    .pending
                    .lock()
                    .expect("android pending lock")
                    .remove(&id);
                Err(AndroidError::Timeout)
            }
        }
    }

    /// 연결을 등록한다. 같은 기기의 예전 연결에는 `replaced` 오류를 보내고 닫는다.
    fn attach_android(
        &self,
        client: &lucia_store::Client,
        hello: AndroidHello,
    ) -> (Arc<Shared>, mpsc::UnboundedReceiver<Value>) {
        let (tx, rx) = mpsc::unbounded_channel();
        let shared = Arc::new(Shared {
            id: self.next_conn.fetch_add(1, Ordering::SeqCst),
            client_id: client.id.clone(),
            name: client.name.clone(),
            hello,
            since: Utc::now(),
            tx,
            turn: tokio::sync::Mutex::new(()),
            pending: Mutex::default(),
            closed: AtomicBool::new(false),
            stop: CancellationToken::new(),
        });
        let old = self
            .androids
            .conns
            .lock()
            .expect("androids lock")
            .insert(client.id.clone(), shared.clone());
        if let Some(old) = old {
            let _ = old.tx.send(error_frame(
                "replaced",
                "같은 기기의 새 연결이 이 연결을 대신했다",
            ));
            old.close();
        }
        (shared, rx)
    }

    /// 연결을 뺀다(그 사이 새 연결이 대신했으면 표는 그대로 두고 이 연결의 명령만 정리한다).
    fn detach_android(&self, shared: &Shared) {
        let mut conns = self.androids.conns.lock().expect("androids lock");
        if conns
            .get(&shared.client_id)
            .is_some_and(|s| s.id == shared.id)
        {
            conns.remove(&shared.client_id);
        }
        drop(conns);
        shared.close();
    }
}

/// 기기가 보낸 `command_result` 하나를 처리한다. 돌려줄 오류가 있으면 돌려준다.
fn command_result(
    shared: &Shared,
    raw_len: usize,
    id: &str,
    ok: bool,
    data: Value,
    error: Option<super::CallErrorFrame>,
) -> Option<Value> {
    if raw_len > MAX_RESULT_BYTES {
        shared.resolve(id, Err(AndroidError::TooLarge));
        return Some(error_frame(
            "too_large",
            "command_result는 32 KiB(32,768바이트)까지다",
        ));
    }
    let result = if ok {
        Ok(data)
    } else {
        let e = error.unwrap_or(super::CallErrorFrame {
            code: String::new(),
            message: String::new(),
        });
        Err(AndroidError::Device {
            code: device_code(&e.code),
            message: super::bridge::one_line(&e.message, 200),
        })
    };
    // 늦은 답과 모르는 번호의 답은 버린다.
    if !shared.resolve(id, result) {
        tracing::debug!(client = %shared.client_id, id, "기다리지 않는 command_result를 버린다");
    }
    None
}

/// 기기가 준 오류 코드를 다듬는다(소문자·숫자·`_`, 40자). 비면 `failed`.
fn device_code(code: &str) -> String {
    let clean: String = code
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '_')
        .take(40)
        .collect();
    if clean.is_empty() {
        "failed".to_owned()
    } else {
        clean
    }
}

/// 기기 연결 하나를 끝까지 돌본다(`serve_socket`이 인증하고 역할을 가른 뒤 부른다). `android`는 `hello.android` 그대로다.
pub(super) async fn serve(
    gw: &Arc<Gateway>,
    mut sink: SplitSink<WebSocket, Message>,
    mut stream: SplitStream<WebSocket>,
    client: &lucia_store::Client,
    android: Option<Value>,
) {
    let send = |v: Value| Message::Text(v.to_string().into());
    gw.touch(&client.id);
    tracing::info!(client = %client.id, name = %client.name, "기기 연결");
    let mut capabilities = json!({
        "events": true,
        "max_event_chars": crate::events::EVENT_TEXT_MAX,
        "activity": true,
    });
    let mut welcome = json!({
        "type": "welcome",
        "v": PROTOCOL_VERSION,
        "client": client.id,
        "name": client.name,
        "role": client.role,
    });
    // 범위가 있어야 명령을 받는다. 범위가 없으면 이유를 알리고 이벤트만 받는다.
    let mut link: Option<(Arc<Shared>, mpsc::UnboundedReceiver<Value>)> = None;
    if let Some(raw) = &android {
        if client.scopes.iter().any(|s| s == scopes::ANDROID_CONTROL) {
            let hello = AndroidHello::normalize(Some(raw));
            let now = Utc::now();
            let _ = gw.store.lock().expect("store lock").set_setting(
                &hello_key(&client.id),
                &hello.to_json(now).to_string(),
                now,
            );
            // 환영하기 전에 등록한다: 환영을 받은 기기에는 곧바로 명령을 보낼 수 있다.
            link = Some(gw.attach_android(client, hello));
            capabilities["short_files"] = json!(true);
            welcome["android"] = json!({
                "accepted": true,
                "max_result_bytes": MAX_RESULT_BYTES,
                "max_screen_bytes": MAX_SCREEN_BYTES,
                "max_nodes": MAX_NODES,
            });
        } else {
            welcome["android"] = json!({
                "accepted": false,
                "reason": "android_control 범위가 없다",
            });
        }
    }
    welcome["capabilities"] = capabilities;
    if sink.send(send(welcome)).await.is_err() {
        if let Some((shared, _)) = &link {
            gw.detach_android(shared);
        }
        return;
    }
    let (shared, mut commands) = match link {
        Some((shared, rx)) => (Some(shared), Some(rx)),
        None => (None, None),
    };
    let stop = shared.as_ref().map(|s| s.stop.clone());

    let (ping_every, idle_limit) = gw.heartbeat;
    let mut ping = tokio::time::interval(ping_every);
    ping.tick().await;
    let mut last_heard = Instant::now();
    let mut budget = EventBudget(VecDeque::new());
    loop {
        tokio::select! {
            _ = ping.tick() => {
                if last_heard.elapsed() > idle_limit
                    || sink.send(Message::Ping(Default::default())).await.is_err()
                {
                    break;
                }
            }
            out = async {
                match commands.as_mut() {
                    Some(rx) => rx.recv().await,
                    None => std::future::pending().await,
                }
            } => {
                let Some(frame) = out else { break };
                if sink.send(send(frame)).await.is_err() {
                    break;
                }
            }
            _ = async {
                match &stop {
                    Some(stop) => stop.cancelled().await,
                    None => std::future::pending().await,
                }
            } => {
                // 새 연결이 대신했거나 취소됐다. 닫기 전에 넣은 프레임(`replaced`)은 먼저 내보낸다.
                if let Some(rx) = commands.as_mut() {
                    while let Ok(frame) = rx.try_recv() {
                        let _ = sink.send(send(frame)).await;
                    }
                }
                break;
            }
            incoming = stream.next() => {
                last_heard = Instant::now();
                let text = match incoming {
                    Some(Ok(Message::Text(text))) => text,
                    Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                    Some(Ok(Message::Binary(_))) => {
                        let _ = sink.send(send(error_frame("bad_frame", "글 프레임(JSON)만 받는다"))).await;
                        continue;
                    }
                    _ => break,
                };
                if !gw.still_active(&client.id) {
                    let _ = sink.send(send(error_frame("unauthorized", "토큰이 취소됐다"))).await;
                    break;
                }
                gw.touch(&client.id);
                let reply = match serde_json::from_str::<ClientFrame>(&text) {
                    Ok(ClientFrame::Ping) => Some(json!({"type": "pong"})),
                    Ok(ClientFrame::Event { key, text }) => {
                        Some(take_event(gw, &mut budget, &client.name, key.as_deref(), &text))
                    }
                    Ok(ClientFrame::Activity { pc, idle_seconds, zone }) => {
                        Some(match gw.take_activity(&client.id, pc.as_deref(), idle_seconds, zone.as_deref()) {
                            Ok(()) => json!({"type": "activity_ok"}),
                            Err(why) => error_frame("bad_frame", why),
                        })
                    }
                    Ok(ClientFrame::CommandResult { id, ok, data, error }) => match &shared {
                        Some(shared) => command_result(shared, text.len(), &id, ok, data, error),
                        None => Some(error_frame("forbidden", "명령을 받지 않는 연결이다(android 범위)")),
                    },
                    Ok(_) => Some(error_frame("forbidden", "기기는 이벤트만 보낸다")),
                    Err(_) => Some(error_frame("bad_frame", "모르는 프레임")),
                };
                if let Some(reply) = reply
                    && sink.send(send(reply)).await.is_err()
                {
                    break;
                }
            }
        }
    }
    if let Some(shared) = &shared {
        gw.detach_android(shared);
    }
    tracing::info!(client = %client.id, "기기 연결 끊김");
}
