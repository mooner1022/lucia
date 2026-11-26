//! 메신저 브리지(결정 0072, 사양 `docs/bridge-api.md`): 바깥의 메신저 하나(카카오톡 등)를 Lucia 채널로 잇는 연결.
//!
//! 데몬은 메신저를 모른다. 브리지가 메신저의 말을 `inbound`로 바꿔 보내고, 데몬이 `send`로 보낸 글을 메신저에 올린다.
//! 브리지는 사람이 아니라 중계다: 카드를 누르거나 명령을 쓸 수 없고(`forbidden`), 받을지 말지는 데몬이 정한다.
//!
//! - 브리지 연결은 앱 연결 표(`Gateway::conns`)에 넣지 않는다. 앱에 가는 번호 없는 프레임(`broadcast`)과 자리·책상
//!   상태에 섞이지 않게 [`Bridges`]에 따로 둔다.
//! - 데몬 → 브리지는 앱과 같은 상자(`app_outbox`)와 번호(`seq`)를 쓴다(종류 `send`). 연결돼 있지 않을 때 생긴 답은
//!   상자에 두지 않고 라우터가 소유자의 알림 대화로 돌린다(`RouterChannel`).
//! - 같은 `inbound.id`, 보낸 사람 기록, 한 시간 120개 한도는 브리지 클라이언트마다(연결이 바뀌어도) 센다.
//! - 브리지가 알린 능력(`hello.bridge`)은 다듬어 설정 [`hello_key`]에 JSON으로 남긴다(관리 페이지와 엔진이 읽는다).

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::ws::{Message, WebSocket};
use chrono::{DateTime, Utc};
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt as _, StreamExt as _};
use lucia_channel::address::{address, defang_links, plain_text};
use lucia_channel::{ChannelAdapter, ChannelError, check_files, split_message};
use lucia_core::{Capabilities, ConversationId, Inbound, Outbound, Quoted, Venue};
use lucia_store::Store;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::{
    Gateway, MAX_INBOUND_CHARS, MAX_MESSAGE_FILES, PROTOCOL_VERSION, attachments, error_frame,
    hello_key, scopes,
};

/// 브리지가 알리는 메시지 하나의 최대 글자 수: 기본값과 허용 범위.
const CHARS_DEFAULT: usize = 1000;
const CHARS_MIN: usize = 200;
const CHARS_MAX: usize = 8000;
/// 브리지 한 클라이언트가 한 시간에 보낼 수 있는 받은 말 수 [제안]. 넘으면 `rate_limited`(고장이 모델 호출로 번지지 않게).
pub const INBOUND_PER_HOUR: usize = 120;
/// 클라이언트마다 기억하는 최근 `inbound.id` 수(같은 ID는 한 번만 받는다).
const SEEN_IDS: usize = 512;
/// 클라이언트마다 기억하는, 받지 않은 보낸 사람 수(관리 페이지가 주인 ID를 고르게 보여 준다).
const IGNORED_KEEP: usize = 10;
/// 이보다 오래된 프레임은 다시 보내지 않는다: 몇 시간 지난 답이 단체방에 뜨지 않게 [제안].
const REPLAY_MAX_AGE_HOURS: i64 = 6;
/// 보내지 못했다는 알림(`failed`)을 소유자에게 알리는 간격 [제안]. 고장 난 브리지가 알림을 쏟지 않게.
const FAILED_NOTICE_HOURS: i64 = 1;
/// 사양의 길이 한도(문자 수).
const ID_MAX: usize = 100;
const ROOM_ID_MAX: usize = 200;
const SENDER_ID_MAX: usize = 200;
const NAME_MAX: usize = 100;
const REPLY_TEXT_MAX: usize = 4000;
const REASON_MAX: usize = 200;
const AGENT_MAX: usize = 80;

/// 브리지가 `hello.bridge`로 알린 능력을 다듬은 것. 없거나 범위를 벗어난 값은 기본값·가까운 값으로 맞춘다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeHello {
    /// 메시지 하나 최대 글자 수(200~8000).
    pub max_message_chars: usize,
    /// 마크다운을 그린다(아니면 `plain_text`로 걷어 보낸다).
    pub markdown: bool,
    /// 파일을 올리고 받을 수 있다.
    pub files: bool,
    /// "입력 중" 표시를 할 수 있다.
    pub typing: bool,
    /// 진행 안내(`note`)도 받는다.
    pub notes: bool,
    /// 메신저가 링크 미리보기를 만들고 브리지가 끌 수 없다(그러면 주소를 눌리지 않는 글로 바꿔 보낸다, 결정 0028).
    pub link_previews: bool,
    /// 보낸 사람 ID가 메신저가 준, 남이 고를 수 없는 ID다(`stable`). 아니면 보이는 이름(`name`).
    pub stable_identity: bool,
    /// 브리지 이름과 판(관리 페이지에 보인다).
    pub agent: Option<String>,
}

impl Default for BridgeHello {
    fn default() -> Self {
        Self {
            max_message_chars: CHARS_DEFAULT,
            markdown: false,
            files: false,
            typing: false,
            notes: false,
            link_previews: true,
            stable_identity: false,
            agent: None,
        }
    }
}

impl BridgeHello {
    /// `hello.bridge`(또는 저장해 둔 값)를 읽는다. 모르는 필드는 버리고, 틀린 꼴의 값은 기본값으로 둔다.
    pub fn normalize(raw: Option<&Value>) -> Self {
        let mut hello = Self::default();
        let Some(raw) = raw.filter(|v| v.is_object()) else {
            return hello;
        };
        if let Some(n) = raw["max_message_chars"]
            .as_i64()
            .or_else(|| raw["max_message_chars"].as_f64().map(|f| f as i64))
        {
            hello.max_message_chars = n.clamp(CHARS_MIN as i64, CHARS_MAX as i64) as usize;
        }
        hello.markdown = raw["markup"].as_str() == Some("markdown");
        let flag = |key: &str, default: bool| raw[key].as_bool().unwrap_or(default);
        hello.files = flag("files", false);
        hello.typing = flag("typing", false);
        hello.notes = flag("notes", false);
        hello.link_previews = flag("link_previews", true);
        hello.stable_identity = raw["identity"].as_str() == Some("stable");
        hello.agent = raw["agent"]
            .as_str()
            .map(|a| one_line(a, AGENT_MAX))
            .filter(|a| !a.is_empty());
        hello
    }

    /// 설정에 남기는 JSON(`seen_at`은 이 hello를 받은 때).
    pub fn to_json(&self, seen_at: DateTime<Utc>) -> Value {
        json!({
            "max_message_chars": self.max_message_chars,
            "markup": if self.markdown { "markdown" } else { "plain" },
            "files": self.files,
            "typing": self.typing,
            "notes": self.notes,
            "link_previews": self.link_previews,
            "identity": if self.stable_identity { "stable" } else { "name" },
            "agent": self.agent,
            "seen_at": seen_at.to_rfc3339(),
        })
    }
}

/// 이 브리지가 마지막으로 알린 능력(설정 [`hello_key`]). 아직 연결한 적이 없으면 `None`.
pub fn stored_hello(store: &Store, client_id: &str) -> Option<BridgeHello> {
    let json: Value =
        serde_json::from_str(&store.setting(&hello_key(client_id)).ok().flatten()?).ok()?;
    Some(BridgeHello::normalize(Some(&json)))
}

/// 이 플랫폼 이름을 쓰는, 취소하지 않은 브리지(대화 ID의 앞머리로 찾는다).
pub fn bridge_of_platform(store: &Store, platform: &str) -> Option<lucia_store::Client> {
    store.active_bridge(platform).ok().flatten()
}

/// 이 대화(`<플랫폼>:<방 ID>`)를 맡은, 취소하지 않은 브리지.
pub fn bridge_of(store: &Store, conversation: &str) -> Option<lucia_store::Client> {
    bridge_of_platform(store, conversation.split_once(':')?.0)
}

/// 이 브리지가 이 파일을 받을 수 있는가(결정 0072): 파일이 속한 대화(올린 파일, 그 대화로 보낸 파일)나 그 대화로 열어 준
/// 곳(`grant_file`)이 자기 플랫폼(`<플랫폼>:…`)의 것이어야 한다.
pub(super) fn can_download(
    store: &Store,
    client: &lucia_store::Client,
    rec: &lucia_store::FileRecord,
) -> bool {
    let Some(platform) = client.platform.as_deref() else {
        return false;
    };
    let prefix = format!("{platform}:");
    let mine = |conv: &str| conv.starts_with(&prefix);
    rec.conversation.as_deref().is_some_and(mine)
        || store
            .file_grants(&rec.id)
            .unwrap_or_default()
            .iter()
            .any(|g| mine(g))
}

/// 한 줄로 줄이고 `max`자까지 자른다(이름·까닭처럼 밖에서 온 짧은 글).
pub(super) fn one_line(text: &str, max: usize) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|c| !c.is_control())
        .take(max)
        .collect()
}

/// 받지 않은 보낸 사람 하나(메모리에만 둔다). 관리 페이지가 주인 ID를 고르게 보여 준다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IgnoredSender {
    pub sender_id: String,
    pub sender_name: Option<String>,
    pub room_id: String,
    pub room_name: Option<String>,
    /// `owner_unbound`, `not_owner`, `group_off`, `not_called`, `duplicate`, `empty`.
    pub reason: &'static str,
    pub at: DateTime<Utc>,
}

/// 연결된 브리지 하나.
struct Conn {
    id: u64,
    tx: mpsc::UnboundedSender<Value>,
    hello: BridgeHello,
}

/// 브리지 상태: 연결, 최근 받은 ID, 받지 않은 보낸 사람, 한 시간 한도. 모두 클라이언트 ID로 센다.
#[derive(Default)]
pub(super) struct Bridges {
    conns: Mutex<HashMap<String, Conn>>,
    seen: Mutex<HashMap<String, VecDeque<String>>>,
    ignored: Mutex<HashMap<String, VecDeque<IgnoredSender>>>,
    budgets: Mutex<HashMap<String, VecDeque<Instant>>>,
}

impl Bridges {
    /// 취소한 클라이언트의 연결을 끊는다(통로를 버리면 연결 루프가 끝난다).
    pub(super) fn remove(&self, client_id: &str) {
        self.conns.lock().expect("bridges lock").remove(client_id);
    }
}

impl Gateway {
    /// 이 브리지가 지금 연결돼 있는가.
    pub fn bridge_online(&self, client_id: &str) -> bool {
        self.bridges
            .conns
            .lock()
            .expect("bridges lock")
            .get(client_id)
            .is_some_and(|c| !c.tx.is_closed())
    }

    /// 이 브리지가 알린 능력: 연결돼 있으면 지금 연결의 것, 아니면 마지막으로 저장한 것, 없으면 기본값.
    pub fn bridge_hello(&self, client_id: &str) -> BridgeHello {
        let live = self
            .bridges
            .conns
            .lock()
            .expect("bridges lock")
            .get(client_id)
            .map(|c| c.hello.clone());
        live.or_else(|| stored_hello(&self.store.lock().expect("store lock"), client_id))
            .unwrap_or_default()
    }

    /// 최근에 받지 않은 보낸 사람(새것부터, 보낸 사람마다 하나). 관리 페이지의 주인 ID 고르기가 쓴다.
    pub fn bridge_ignored(&self, client_id: &str) -> Vec<IgnoredSender> {
        self.bridges
            .ignored
            .lock()
            .expect("bridges lock")
            .get(client_id)
            .map(|l| l.iter().rev().cloned().collect())
            .unwrap_or_default()
    }

    /// 연결을 등록한다. 같은 브리지의 예전 연결에는 `replaced` 오류를 보내고 닫는다. 이 잠금 안에서 마지막 번호를
    /// 읽는다: 그 번호까지는 다시 받기로, 그 뒤는 연결로 바로 가므로 한 프레임이 두 번 가지 않는다
    /// ([`Gateway::put_bridge`]가 같은 잠금 안에서 상자에 넣고 보낸다).
    fn attach_bridge(
        &self,
        client_id: &str,
        hello: BridgeHello,
    ) -> (u64, i64, mpsc::UnboundedReceiver<Value>) {
        let (tx, rx) = mpsc::unbounded_channel();
        let id = self
            .next_conn
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let mut conns = self.bridges.conns.lock().expect("bridges lock");
        let last = self
            .store
            .lock()
            .expect("store lock")
            .outbox_last(client_id)
            .unwrap_or(0);
        if let Some(old) = conns.insert(client_id.to_owned(), Conn { id, tx, hello }) {
            let _ = old.tx.send(error_frame(
                "replaced",
                "같은 브리지의 새 연결이 이 연결을 대신했다",
            ));
        }
        (id, last, rx)
    }

    /// 연결을 뺀다(그 사이 새 연결이 대신했으면 그대로 둔다).
    fn detach_bridge(&self, client_id: &str, conn_id: u64) {
        let mut conns = self.bridges.conns.lock().expect("bridges lock");
        if conns.get(client_id).is_some_and(|c| c.id == conn_id) {
            conns.remove(client_id);
        }
    }

    /// 번호를 매겨 상자에 넣고 연결돼 있으면 바로 보낸다. (번호, 바로 보냈나).
    fn put_bridge(&self, client_id: &str, mut frame: Value) -> (Option<i64>, bool) {
        let conns = self.bridges.conns.lock().expect("bridges lock");
        let stored = self.store.lock().expect("store lock").outbox_push(
            client_id,
            "send",
            &frame.to_string(),
            Utc::now(),
        );
        let seq = match stored {
            Ok(seq) => {
                frame["seq"] = json!(seq);
                Some(seq)
            }
            Err(err) => {
                tracing::warn!(%err, client = client_id, "브리지 프레임을 상자에 넣지 못했다");
                None
            }
        };
        let sent = conns
            .get(client_id)
            .filter(|c| !c.tx.is_closed())
            .is_some_and(|c| c.tx.send(frame).is_ok());
        (seq, sent)
    }

    /// 지금 연결로만 보낸다(번호 없음: `typing`).
    fn bridge_live(&self, client_id: &str, frame: Value) -> Result<(), ChannelError> {
        let conns = self.bridges.conns.lock().expect("bridges lock");
        let conn = conns.get(client_id).ok_or(ChannelError::Closed)?;
        conn.tx.send(frame).map_err(|_| ChannelError::Closed)
    }

    /// 받지 않은 보낸 사람을 기억한다(관리 페이지 시험이 목록을 채우는 데도 쓴다).
    pub(crate) fn remember_ignored(&self, client_id: &str, entry: IgnoredSender) {
        let mut all = self.bridges.ignored.lock().expect("bridges lock");
        let list = all.entry(client_id.to_owned()).or_default();
        // 보낸 사람마다 하나: 같은 사람이 또 받지 않으면 맨 뒤(가장 최근)로 옮긴다.
        list.retain(|e| e.sender_id != entry.sender_id);
        list.push_back(entry);
        while list.len() > IGNORED_KEEP {
            list.pop_front();
        }
    }

    pub(super) fn seen_before(&self, client_id: &str, id: &str) -> bool {
        self.bridges
            .seen
            .lock()
            .expect("bridges lock")
            .get(client_id)
            .is_some_and(|l| l.iter().any(|s| s == id))
    }

    pub(super) fn remember_seen(&self, client_id: &str, id: &str) {
        let mut all = self.bridges.seen.lock().expect("bridges lock");
        let list = all.entry(client_id.to_owned()).or_default();
        list.push_back(id.to_owned());
        while list.len() > SEEN_IDS {
            list.pop_front();
        }
    }

    /// 한 시간 한도에서 하나를 쓴다. 넘었으면 `false`.
    fn take_budget(&self, client_id: &str) -> bool {
        let mut all = self.bridges.budgets.lock().expect("bridges lock");
        let window = all.entry(client_id.to_owned()).or_default();
        while window
            .front()
            .is_some_and(|t| t.elapsed() > Duration::from_secs(3600))
        {
            window.pop_front();
        }
        if window.len() >= INBOUND_PER_HOUR {
            return false;
        }
        window.push_back(Instant::now());
        true
    }
}

/// 브리지 연결 하나를 끝까지 돌본다(`serve_socket`이 인증하고 역할을 가른 뒤 부른다).
pub(super) async fn serve(
    gw: &Arc<Gateway>,
    mut sink: SplitSink<WebSocket, Message>,
    mut stream: SplitStream<WebSocket>,
    client: lucia_store::Client,
    resume: Option<i64>,
    hello: Option<Value>,
) {
    let send = |v: Value| Message::Text(v.to_string().into());
    let Some(platform) = client.platform.clone() else {
        let _ = sink
            .send(send(error_frame(
                "unsupported_role",
                "플랫폼 이름이 없는 브리지다",
            )))
            .await;
        return;
    };
    let hello = BridgeHello::normalize(hello.as_ref());
    let now = Utc::now();
    let _ = gw.store.lock().expect("store lock").set_setting(
        &hello_key(&client.id),
        &hello.to_json(now).to_string(),
        now,
    );
    let (conn_id, last_seq, mut rx) = gw.attach_bridge(&client.id, hello.clone());
    gw.touch(&client.id);
    tracing::info!(client = %client.id, name = %client.name, %platform, "브리지 연결");
    let welcome = json!({
        "type": "welcome",
        "v": PROTOCOL_VERSION,
        "client": client.id,
        "name": client.name,
        "role": client.role,
        "platform": platform,
        "seq": last_seq,
        "owner_bound": client.owner_sender.is_some(),
        "capabilities": {
            "group_calls": client.scopes.iter().any(|s| s == scopes::GROUP_CALLS),
            "max_message_chars": hello.max_message_chars,
            "max_inbound_chars": MAX_INBOUND_CHARS,
            "max_files": MAX_MESSAGE_FILES,
            "max_upload_bytes": crate::files::MAX_DOWNLOAD,
            "inbound_per_hour": INBOUND_PER_HOUR,
        },
    });
    if sink.send(send(welcome)).await.is_err() {
        gw.detach_bridge(&client.id, conn_id);
        return;
    }
    // 다시 받기: 브리지가 처리한 번호 뒤의 프레임(`resume`을 주었을 때만, 마지막 번호보다 크면 마지막으로 본다).
    if let Some(resume) = resume
        && replay(gw, &mut sink, &client, resume.clamp(0, last_seq), last_seq)
            .await
            .is_err()
    {
        gw.detach_bridge(&client.id, conn_id);
        return;
    }

    let (ping_every, idle_limit) = gw.heartbeat;
    let mut ping = tokio::time::interval(ping_every);
    ping.tick().await;
    let mut last_heard = Instant::now();
    loop {
        tokio::select! {
            _ = ping.tick() => {
                if last_heard.elapsed() > idle_limit {
                    tracing::info!(client = %client.id, "브리지가 응답하지 않아 끊는다");
                    break;
                }
                if sink.send(Message::Ping(Default::default())).await.is_err() {
                    break;
                }
            }
            out = rx.recv() => {
                // 통로가 닫혔으면 새 연결이 이 연결을 대신했거나 취소됐다. 닫기 전에 넣은 프레임(`replaced`)은 먼저 나간다.
                let Some(frame) = out else { break };
                if sink.send(send(frame)).await.is_err() {
                    break;
                }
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
                let Some(current) = gw.client(&client.id) else {
                    let _ = sink.send(send(error_frame("unauthorized", "토큰이 취소됐다"))).await;
                    break;
                };
                gw.touch(&client.id);
                if let Some(reply) = handle_frame(gw, &current, &text).await
                    && sink.send(send(reply)).await.is_err()
                {
                    break;
                }
            }
        }
    }
    gw.detach_bridge(&client.id, conn_id);
    tracing::info!(client = %client.id, "브리지 연결 끊김");
}

/// 상자의 프레임을 `from` 뒤부터 다시 보낸다. 6시간 넘은 것은 보내지 않고 받은 것으로 치며 소유자에게 한 번 알린다.
/// 끝에 `resumed`를 보낸다. 쓰는 데 실패하면 `Err`.
async fn replay(
    gw: &Gateway,
    sink: &mut SplitSink<WebSocket, Message>,
    client: &lucia_store::Client,
    from: i64,
    last_seq: i64,
) -> Result<(), ()> {
    let send = |v: Value| Message::Text(v.to_string().into());
    let fetched = gw
        .store
        .lock()
        .expect("store lock")
        .outbox_after(&client.id, from, super::REPLAY_MAX)
        .unwrap_or_default();
    let capped = fetched.len() >= super::REPLAY_MAX;
    // 연결할 때 읽은 마지막 번호까지만: 그 뒤는 연결로 바로 가므로 겹치면 안 된다.
    let frames: Vec<_> = fetched.into_iter().filter(|f| f.seq <= last_seq).collect();
    let gap =
        frames.first().is_some_and(|f| f.seq > from + 1) || (frames.is_empty() && last_seq > from);
    let cutoff = Utc::now() - chrono::Duration::hours(REPLAY_MAX_AGE_HOURS);
    let (old, fresh): (Vec<_>, Vec<_>) = frames.iter().partition(|f| f.created_at < cutoff);
    if let Some(last_old) = old.last() {
        // 건너뛴 것은 받은 것으로 친다(다음 연결에서 다시 세지 않게).
        let acked = {
            let store = gw.store.lock().expect("store lock");
            let acked = store
                .active_client(&client.id)
                .ok()
                .flatten()
                .map_or(0, |c| c.acked_seq);
            let _ = store.ack_client(&client.id, last_old.seq);
            acked
        };
        // 알리는 것은 이번에 처음 건너뛰는 답(진행 안내는 뺀다)이다.
        let lost = old
            .iter()
            .filter(|f| f.seq > acked)
            .filter(|f| {
                serde_json::from_str::<Value>(&f.frame)
                    .map(|v| v["kind"].as_str() != Some("note"))
                    .unwrap_or(true)
            })
            .count();
        if lost > 0 {
            notice_skipped(gw, client, lost, last_old.seq);
        }
    }
    for f in &fresh {
        let mut v: Value = serde_json::from_str(&f.frame).unwrap_or(Value::Null);
        if !v.is_object() {
            continue;
        }
        v["seq"] = json!(f.seq);
        v["replay"] = json!(true);
        sink.send(send(v)).await.map_err(|_| ())?;
    }
    let resumed = json!({
        "type": "resumed",
        "from": from,
        "to": frames.last().map_or(from, |f| f.seq),
        "last": last_seq,
        "truncated": gap || capped,
        "skipped": old.len(),
    });
    sink.send(send(resumed)).await.map_err(|_| ())
}

/// 오래 끊겨 보내지 못한 답을 건너뛰었다고 소유자에게 알린다(모아 보는 소식). `last`가 같은 알림은 한 번만.
fn notice_skipped(gw: &Gateway, client: &lucia_store::Client, count: usize, last: i64) {
    let now = Utc::now();
    let text = format!(
        "{} 연결이 오래 끊겨 보내지 못한 답 {count}개를 건너뛰었습니다.",
        client.name
    );
    let store = gw.store.lock().expect("store lock");
    let key = format!("bridge-skipped:{}:{last}", client.id);
    let _ = store.add_notice(
        "bridge",
        Some(&key),
        &crate::mask::global().mask(&text),
        now,
        now,
    );
    let _ = store.add_activity("bridge", &crate::mask::global().mask(&text), None, now);
}

/// 브리지 → 데몬 프레임 하나. 바로 돌려줄 것이 있으면 돌려준다. 보내도 되는 프레임은 `inbound`, `ack`, `failed`,
/// `ping`뿐이고 그 밖은(앱의 `message`·`press`·`call` 등) `forbidden`이다.
async fn handle_frame(
    gw: &Arc<Gateway>,
    client: &lucia_store::Client,
    text: &str,
) -> Option<Value> {
    let Ok(v) = serde_json::from_str::<Value>(text) else {
        return Some(error_frame("bad_frame", "JSON이 아니다"));
    };
    let Some(kind) = v["type"].as_str() else {
        return Some(error_frame("bad_frame", "type이 없다"));
    };
    match kind {
        "ping" => Some(json!({"type": "pong"})),
        "hello" => Some(error_frame("bad_frame", "이미 인증했다")),
        "ack" => {
            let Some(seq) = v["seq"].as_i64().filter(|s| *s >= 0) else {
                return Some(error_frame(
                    "bad_frame",
                    "ack에는 seq(0 이상의 정수)가 필요하다",
                ));
            };
            ack(gw, &client.id, seq);
            None
        }
        "failed" => {
            let Some(seq) = v["seq"].as_i64().filter(|s| *s >= 1) else {
                return Some(error_frame(
                    "bad_frame",
                    "failed에는 seq(1 이상의 정수)가 필요하다",
                ));
            };
            ack(gw, &client.id, seq);
            notice_failed(gw, client, v["reason"].as_str().unwrap_or(""));
            None
        }
        "inbound" => Some(inbound(gw, client, v).await),
        _ => Some(error_frame(
            "forbidden",
            "브리지는 inbound, ack, failed, ping만 보낸다",
        )),
    }
}

/// 여기까지 받았다(누적). 매긴 번호보다 큰 값은 마지막 번호로 줄인다(앞으로 올 프레임까지 받은 것으로 치지 않게).
fn ack(gw: &Gateway, client_id: &str, seq: i64) {
    let store = gw.store.lock().expect("store lock");
    let last = store.outbox_last(client_id).unwrap_or(0);
    let _ = store.ack_client(client_id, seq.min(last));
}

/// 브리지가 답을 방에 올리지 못했다고 알렸다: 활동에 남기고, 소유자에게는 한 시간에 한 번 알린다.
fn notice_failed(gw: &Gateway, client: &lucia_store::Client, reason: &str) {
    let now = Utc::now();
    let reason = one_line(reason, REASON_MAX);
    let reason = if reason.is_empty() {
        "까닭을 알리지 않음".to_owned()
    } else {
        reason
    };
    let text = crate::mask::global().mask(&format!(
        "{}에서 답 하나를 방에 올리지 못했습니다(브리지가 알린 까닭: {reason}). 그 답은 다시 보내지 않습니다.",
        client.name
    ));
    let store = gw.store.lock().expect("store lock");
    let _ = store.add_notice(
        "bridge",
        Some(&format!("bridge-failed:{}", client.id)),
        &text,
        now - chrono::Duration::hours(FAILED_NOTICE_HOURS),
        now,
    );
    let _ = store.add_activity("bridge", &text, None, now);
}

#[derive(Deserialize)]
struct RoomIn {
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    group: Option<bool>,
}

#[derive(Deserialize)]
struct SenderIn {
    id: String,
    #[serde(default)]
    name: Option<String>,
}

#[derive(Deserialize)]
struct ReplyIn {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    sender: Option<ReplySenderIn>,
    #[serde(default)]
    from_self: Option<bool>,
    #[serde(default)]
    text: Option<String>,
}

#[derive(Deserialize)]
struct ReplySenderIn {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    name: Option<String>,
}

#[derive(Deserialize)]
struct InboundIn {
    id: String,
    room: RoomIn,
    sender: SenderIn,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    mentions_self: Option<bool>,
    #[serde(default)]
    reply_to: Option<ReplyIn>,
    #[serde(default)]
    files: Option<Vec<String>>,
}

/// `inbound`가 일으킨 오류 프레임: 브리지가 어느 말의 오류인지 알게 그 `id`를 싣는다.
fn inbound_error(code: &str, message: &str, id: Option<&str>) -> Value {
    let mut frame = error_frame(code, message);
    if let Some(id) = id {
        frame["id"] = json!(id);
    }
    frame
}

fn control_free(text: &str) -> bool {
    !text.chars().any(char::is_control)
}

/// 받은 말 하나(사양 5장). 받지 않으면 `ignored`와 까닭, 받으면 받은 편지함으로 보내고 `accepted`.
async fn inbound(gw: &Arc<Gateway>, client: &lucia_store::Client, raw: Value) -> Value {
    let echo = raw["id"]
        .as_str()
        .filter(|s| !s.is_empty() && s.chars().count() <= ID_MAX)
        .map(str::to_owned);
    let echo = echo.as_deref();
    let parsed: InboundIn = match serde_json::from_value(raw) {
        Ok(p) => p,
        Err(_) => {
            return inbound_error(
                "bad_frame",
                "inbound의 필드가 틀렸다(id, room.id, sender.id가 필요하다)",
                echo,
            );
        }
    };
    let bad = |message: &str| inbound_error("bad_frame", message, echo);
    if parsed.id.is_empty() || parsed.id.chars().count() > ID_MAX {
        return bad("id는 1~100자");
    }
    let room_len = parsed.room.id.chars().count();
    if !(1..=ROOM_ID_MAX).contains(&room_len) || !control_free(&parsed.room.id) {
        return bad("room.id는 제어 문자 없는 1~200자");
    }
    let sender_len = parsed.sender.id.chars().count();
    if !(1..=SENDER_ID_MAX).contains(&sender_len) || !control_free(&parsed.sender.id) {
        return bad("sender.id는 제어 문자 없는 1~200자");
    }
    let text = parsed.text.unwrap_or_default();
    if text.chars().count() > MAX_INBOUND_CHARS {
        return bad("text는 8000자까지");
    }
    let files = parsed.files.unwrap_or_default();
    if files.len() > MAX_MESSAGE_FILES {
        return inbound_error(
            "bad_file",
            &format!("파일은 {MAX_MESSAGE_FILES}개까지"),
            echo,
        );
    }
    let platform = client.platform.clone().unwrap_or_default();
    let id = parsed.id;
    let group = parsed.room.group.unwrap_or(false);
    let mentions_self = parsed.mentions_self.unwrap_or(false);
    // 이름은 보이는 글일 뿐이라 한 줄로 줄이고 100자에서 자른다(길다고 말을 버리지 않는다).
    let sender_name = parsed
        .sender
        .name
        .map(|n| one_line(&n, NAME_MAX))
        .filter(|n| !n.is_empty());
    let room_name = parsed
        .room
        .name
        .map(|n| one_line(&n, NAME_MAX))
        .filter(|n| !n.is_empty());
    let room_id = parsed.room.id;
    let sender_id = parsed.sender.id;
    let ignore = |reason: &'static str| {
        gw.remember_ignored(
            &client.id,
            IgnoredSender {
                sender_id: sender_id.clone(),
                sender_name: sender_name.clone(),
                room_id: room_id.clone(),
                room_name: room_name.clone(),
                reason,
                at: Utc::now(),
            },
        );
        json!({"type": "ignored", "id": id, "reason": reason})
    };

    // 소유자가 아니면 받지 않는다(정확히 같은 글자여야 한다. 허용 판단은 엔진의 `access_allows`가 다시 한다).
    let Some(owner) = client.owner_sender.as_deref() else {
        return ignore("owner_unbound");
    };
    if sender_id != owner {
        return ignore("not_owner");
    }
    let reply = parsed.reply_to;
    let text = text.trim();
    // 단체방에서 부르기만 하고 글이 없는 말(`mentions_self`)은 넘긴다("이름만 불렀다").
    if text.is_empty() && files.is_empty() && reply.is_none() && !(group && mentions_self) {
        return ignore("empty");
    }
    let replied_to_self = reply.as_ref().is_some_and(|r| r.from_self.unwrap_or(false));
    let prefix = crate::messenger::prefix(&gw.store.lock().expect("store lock"));
    // 머리말은 1:1 방에서도 뗀다(Discord와 같다). 부름 판정은 단체방에서만 쓴다.
    let (called, body) = address(text, prefix.as_deref(), mentions_self, replied_to_self);
    if group {
        if !client.scopes.iter().any(|s| s == scopes::GROUP_CALLS) {
            return ignore("group_off");
        }
        if !called {
            return ignore("not_called");
        }
    }
    if gw.seen_before(&client.id, &id) {
        return ignore("duplicate");
    }
    let conversation = ConversationId(format!("{platform}:{room_id}"));
    let attachments = match attachments(gw, &conversation, &files) {
        Ok(a) => a,
        Err(e) => return inbound_error("bad_file", &e, echo),
    };
    if !gw.take_budget(&client.id) {
        return inbound_error(
            "rate_limited",
            &format!("한 시간에 {INBOUND_PER_HOUR}개까지 받는다"),
            echo,
        );
    }
    let msg = Inbound {
        platform: platform.clone(),
        sender: sender_id.clone(),
        conversation,
        body: body.to_owned(),
        attachments,
        received_at: Utc::now(),
        reply_to: reply.map(|r| {
            let sender = r.sender;
            let author_id = sender
                .as_ref()
                .and_then(|s| s.id.clone())
                .unwrap_or_default();
            let author = sender
                .and_then(|s| s.name)
                .map(|n| one_line(&n, NAME_MAX))
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| one_line(&author_id, NAME_MAX));
            Quoted {
                id: one_line(&r.id.unwrap_or_default(), ID_MAX),
                author,
                author_id: author_id.chars().take(SENDER_ID_MAX).collect(),
                from_self: replied_to_self,
                body: r
                    .text
                    .unwrap_or_default()
                    .chars()
                    .take(REPLY_TEXT_MAX)
                    .collect(),
                attachments: Vec::new(),
                sent_at: None,
            }
        }),
        venue: group.then(|| Venue {
            space_id: String::new(),
            space_name: None,
            room_id: room_id.clone(),
            room_name: room_name.clone(),
            addressed: true,
        }),
        context: None,
    };
    gw.remember_seen(&client.id, &id);
    if gw.inbound.send(msg).await.is_err() {
        return inbound_error("closed", "데몬이 멈추는 중", echo);
    }
    json!({"type": "accepted", "id": id})
}

/// 브리지 하나로 가는 채널(라우터가 대화 ID의 앞머리로 고른다). 글을 브리지가 알린 능력에 맞춰 바꿔
/// 번호 붙는 `send` 프레임으로 보낸다. 카드·스레드·스티커는 없다.
pub struct BridgeChannel {
    gw: Arc<Gateway>,
    client_id: String,
    platform: String,
}

impl BridgeChannel {
    pub fn new(gw: Arc<Gateway>, client: &lucia_store::Client) -> Self {
        Self {
            gw,
            client_id: client.id.clone(),
            platform: client.platform.clone().unwrap_or_default(),
        }
    }

    /// 이 브리지가 알린 능력.
    pub fn hello(&self) -> BridgeHello {
        self.gw.bridge_hello(&self.client_id)
    }

    /// 대화 ID에서 방 ID를 꺼낸다.
    fn room(&self, conversation: &ConversationId) -> Result<String, ChannelError> {
        conversation
            .0
            .strip_prefix(&format!("{}:", self.platform))
            .filter(|r| !r.is_empty())
            .map(str::to_owned)
            .ok_or_else(|| ChannelError::Send("이 브리지의 대화가 아니다".into()))
    }

    /// 글을 메신저에 맞게 바꾼다: 마크다운이 없으면 걷고, 링크 미리보기를 끌 수 없으면 주소를 눌리지 않는 글로.
    fn shape(hello: &BridgeHello, body: &str) -> String {
        let text = if hello.markdown {
            body.to_owned()
        } else {
            plain_text(body)
        };
        if hello.link_previews {
            defang_links(&text)
        } else {
            text
        }
    }

    /// 프레임 하나를 상자에 넣고 보낸다. 상자에도 연결에도 닿지 못하면 `Closed`.
    fn put(&self, frame: Value) -> Result<(), ChannelError> {
        match self.gw.put_bridge(&self.client_id, frame) {
            (None, false) => Err(ChannelError::Closed),
            _ => Ok(()),
        }
    }

    /// 글을 나눠 `send` 프레임으로(파일은 마지막 조각에). 보낸 프레임 수.
    fn say(
        &self,
        room: &str,
        hello: &BridgeHello,
        kind: &str,
        body: &str,
        files: Option<Vec<Value>>,
    ) -> Result<usize, ChannelError> {
        let shaped = Self::shape(hello, body);
        let mut parts = split_message(&shaped, hello.max_message_chars);
        let last = parts.pop().unwrap_or_default();
        let count = parts.len() + 1;
        for p in &parts {
            self.put(json!({"type": "send", "room": room, "kind": kind, "text": p}))?;
        }
        let mut frame = json!({"type": "send", "room": room, "kind": kind, "text": last});
        if let Some(files) = files {
            frame["files"] = json!(files);
        }
        self.put(frame)?;
        Ok(count)
    }
}

impl ChannelAdapter for BridgeChannel {
    fn platform(&self) -> &str {
        &self.platform
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            max_message_chars: self.hello().max_message_chars,
            buttons: false,
            edit: false,
            threads: false,
            prompts: false,
            forms: false,
        }
    }

    async fn send(&self, message: Outbound) -> Result<usize, ChannelError> {
        let room = self.room(message.conversation())?;
        let hello = self.hello();
        match message {
            Outbound::Text { body, .. } => {
                if Self::shape(&hello, &body).trim().is_empty() {
                    return Err(ChannelError::Empty);
                }
                if !self.gw.bridge_online(&self.client_id) {
                    return Err(ChannelError::Closed);
                }
                self.say(&room, &hello, "text", &body, None)
            }
            Outbound::Note { body, .. } => {
                if Self::shape(&hello, &body).trim().is_empty() {
                    return Err(ChannelError::Empty);
                }
                // 진행 안내는 받겠다고 한 브리지에만 간다.
                if !hello.notes {
                    return Ok(0);
                }
                if !self.gw.bridge_online(&self.client_id) {
                    return Err(ChannelError::Closed);
                }
                self.say(&room, &hello, "note", &body, None)
            }
            Outbound::Files {
                body,
                files,
                conversation,
            } => {
                if files.is_empty() {
                    return Err(ChannelError::Empty);
                }
                check_files(&files)?;
                // 파일을 못 받는 브리지: 라우터가 파일만 알림 대화로 돌릴 수 있게 오류로 알린다.
                if !hello.files {
                    return Err(ChannelError::Unsupported("파일"));
                }
                if !self.gw.bridge_online(&self.client_id) {
                    return Err(ChannelError::Closed);
                }
                // 파일은 저장해 두고 ID로 알린다(브리지는 `GET /v1/files/<ID>`로 받는다). 보내기 전에 저장해 실패하면 글도 나가지 않는다.
                let listed = self.gw.save_out_files(&files, &conversation)?;
                self.say(&room, &hello, "text", &body, Some(listed))
            }
        }
    }

    async fn typing(&self, conversation: &ConversationId) -> Result<(), ChannelError> {
        let room = self.room(conversation)?;
        // 입력 중 표시는 상자에 넣지 않는다. 표시를 못 하는 브리지에는 아무것도 하지 않는다(오류도 아니다).
        if !self.hello().typing {
            return Ok(());
        }
        match self
            .gw
            .bridge_live(&self.client_id, json!({"type": "typing", "room": room}))
        {
            Ok(()) | Err(ChannelError::Closed) => Ok(()),
            Err(e) => Err(e),
        }
    }

    fn ready(&self) -> bool {
        self.gw.bridge_online(&self.client_id)
    }
}
