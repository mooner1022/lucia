//! 도는 애드온 프로세스 하나: 표준 입출력의 JSON 줄로 주고받는다(제안 addons.md 4.4).
//!
//! - 데몬 → 애드온: `init`(첫 줄, 설정·비밀·프록시), `invoke`, `config`, `ping`, `shutdown`.
//! - 애드온 → 데몬: `hello`(내주는 도구), `result`, `status`, `pong`. 모르는 프레임은 버린다.
//! - 표준 오류는 로그다. 첫 줄은 런처의 묶음 보고(`{"t":"hardening",…}`)다.

use std::collections::{HashMap, VecDeque};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::sync::{Notify, Semaphore, mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use super::manifest::Manifest;

/// 애드온이 보낸 한 줄의 상한.
const LINE_MAX: usize = 2 * 1024 * 1024;
/// 로그로 남기는 줄 수와 한 줄 길이.
pub const LOG_LINES: usize = 500;
const LOG_LINE_MAX: usize = 2000;
/// 애드온 하나에 한꺼번에 맡기는 부탁 수.
pub const CONCURRENT: usize = 4;
/// 분당 부탁 수 상한 [제안].
pub const PER_MINUTE: usize = 60;

/// 부탁의 단계.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Read,
    Prepare,
    Commit,
}

impl Phase {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Prepare => "prepare",
            Self::Commit => "commit",
        }
    }
}

/// 준비 단계가 돌려준 실행 내용.
#[derive(Debug, Clone, PartialEq)]
pub struct Proposal {
    pub title: String,
    pub lines: Vec<String>,
    pub payload: Value,
    /// 애드온이 이 동작은 카드를 거쳐야 한다고 청한다(자율로 둔 도구여도, 한도 밖의 동작, 결정 0075). 올리기만 한다.
    pub confirm: bool,
}

/// 애드온의 답.
#[derive(Debug, Clone, PartialEq)]
pub struct Reply {
    pub ok: bool,
    pub text: Option<String>,
    pub data: Value,
    pub error: Option<(String, String)>,
    pub proposal: Option<Proposal>,
}

impl Reply {
    fn from_frame(v: &Value) -> Self {
        let ok = v["ok"].as_bool().unwrap_or(false);
        let error = (!ok).then(|| {
            (
                v["error"]["code"].as_str().unwrap_or("failed").to_owned(),
                v["error"]["message"]
                    .as_str()
                    .unwrap_or("애드온이 까닭 없이 실패했다")
                    .to_owned(),
            )
        });
        let proposal = v
            .get("proposal")
            .filter(|p| p.is_object())
            .map(|p| Proposal {
                title: p["title"].as_str().unwrap_or("").to_owned(),
                lines: p["lines"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|l| l.as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default(),
                payload: p.get("payload").cloned().unwrap_or(Value::Null),
                confirm: p["confirm"].as_bool().unwrap_or(false),
            });
        Self {
            ok,
            text: v["text"].as_str().map(str::to_owned),
            data: v.get("data").cloned().unwrap_or(Value::Null),
            error,
            proposal,
        }
    }

    pub fn failed(code: &str, message: impl Into<String>) -> Self {
        Self {
            ok: false,
            text: None,
            data: Value::Null,
            error: Some((code.to_owned(), message.into())),
            proposal: None,
        }
    }
}

/// 부탁이 끝나지 못한 까닭.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallError {
    /// 정한 시간 안에 답이 없었다.
    Timeout,
    /// 프로세스가 끝났다(답을 받기 전에).
    Exited,
    /// 분당 상한.
    RateLimited,
    /// 프로세스가 표준 입력을 받지 못한다.
    Closed,
}

impl CallError {
    pub fn describe(&self) -> &'static str {
        match self {
            Self::Timeout => "애드온이 정한 시간 안에 답하지 않았다",
            Self::Exited => "애드온 프로세스가 답하기 전에 끝났다",
            Self::RateLimited => "애드온 호출이 분당 상한에 닿았다. 잠시 뒤 다시 한다",
            Self::Closed => "애드온 프로세스가 닫혀 있다",
        }
    }
}

/// 애드온이 알린 인증 상태.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AuthStatus {
    /// `ok` | `failing`. 아직 알리지 않았으면 `None`.
    pub auth: Option<String>,
    pub detail: String,
    pub at: Option<DateTime<Utc>>,
}

/// 도는 프로세스 하나.
pub struct Proc {
    pub manifest: Arc<Manifest>,
    pub version: String,
    pub pid: Option<u32>,
    tx: mpsc::UnboundedSender<String>,
    pending: Mutex<HashMap<String, oneshot::Sender<Reply>>>,
    pongs: Mutex<HashMap<u64, oneshot::Sender<()>>>,
    hello: Mutex<Option<Vec<String>>>,
    hello_seen: Notify,
    pub status: Mutex<AuthStatus>,
    pub hardening: Mutex<Option<Value>>,
    slots: Semaphore,
    window: Mutex<VecDeque<Instant>>,
    pub last_ok: Mutex<Option<DateTime<Utc>>>,
    /// 프로세스가 끝나면 취소된다.
    pub exited: CancellationToken,
    /// 끝난 까닭(종료 코드 등).
    pub exit_note: Mutex<Option<String>>,
    /// 표준 입력 쓰기를 멈추고 프로세스를 끝낸다.
    kill: CancellationToken,
    seq: std::sync::atomic::AtomicU64,
}

/// 띄울 때 필요한 것.
pub struct Launch {
    pub manifest: Arc<Manifest>,
    pub version: String,
    /// 런처 명령(`/proc/self/exe addon-runner <설정>`).
    pub program: std::path::PathBuf,
    pub args: Vec<std::ffi::OsString>,
    /// 표준 입력 첫 줄(비밀이 들어 있다).
    pub init: Value,
    /// 로그를 모을 곳(다시 띄워도 이어진다).
    pub log: Arc<Mutex<VecDeque<String>>>,
}

impl Proc {
    /// 띄운다. 첫 줄(`init`)을 쓰고 읽기 작업을 건다.
    pub fn spawn(launch: Launch) -> anyhow::Result<Arc<Self>> {
        let mut cmd = tokio::process::Command::new(&launch.program);
        cmd.args(&launch.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env_clear()
            .kill_on_drop(true)
            .process_group(0);
        let mut child = cmd.spawn()?;
        let pid = child.id();
        let mut stdin = child.stdin.take().expect("piped stdin");
        let stdout = child.stdout.take().expect("piped stdout");
        let stderr = child.stderr.take().expect("piped stderr");
        let (tx, mut rx) = mpsc::unbounded_channel::<String>();
        let proc = Arc::new(Self {
            manifest: launch.manifest,
            version: launch.version,
            pid,
            tx,
            pending: Mutex::default(),
            pongs: Mutex::default(),
            hello: Mutex::default(),
            hello_seen: Notify::new(),
            status: Mutex::default(),
            hardening: Mutex::default(),
            slots: Semaphore::new(CONCURRENT),
            window: Mutex::default(),
            last_ok: Mutex::default(),
            exited: CancellationToken::new(),
            exit_note: Mutex::default(),
            kill: CancellationToken::new(),
            seq: std::sync::atomic::AtomicU64::new(1),
        });
        // 첫 줄: 비밀이 든 설정. 다른 줄보다 먼저 간다.
        let first = format!("{}\n", launch.init);
        // 쓰기 작업.
        {
            let kill = proc.kill.clone();
            tokio::spawn(async move {
                if stdin.write_all(first.as_bytes()).await.is_err() {
                    return;
                }
                loop {
                    tokio::select! {
                        _ = kill.cancelled() => break,
                        line = rx.recv() => {
                            let Some(line) = line else { break };
                            if stdin.write_all(line.as_bytes()).await.is_err()
                                || stdin.write_all(b"\n").await.is_err()
                                || stdin.flush().await.is_err()
                            {
                                break;
                            }
                        }
                    }
                }
            });
        }
        // 표준 오류: 첫 줄은 묶음 보고, 나머지는 로그(가려서).
        {
            let proc = proc.clone();
            let log = launch.log.clone();
            tokio::spawn(async move {
                let mut lines = BufReader::new(stderr).lines();
                let mut first = true;
                while let Ok(Some(line)) = lines.next_line().await {
                    if first {
                        first = false;
                        if let Some(report) = super::sandbox::parse_hardening_line(&line) {
                            *proc.hardening.lock().expect("hardening") = Some(report);
                            continue;
                        }
                    }
                    let line: String = crate::mask::global()
                        .mask(&line)
                        .chars()
                        .take(LOG_LINE_MAX)
                        .collect();
                    let mut log = log.lock().expect("addon log");
                    if log.len() >= LOG_LINES {
                        log.pop_front();
                    }
                    log.push_back(format!("{} {line}", Utc::now().format("%m-%d %H:%M:%S")));
                }
            });
        }
        // 표준 출력: 프레임.
        {
            let proc = proc.clone();
            tokio::spawn(async move {
                let mut reader = BufReader::new(stdout);
                loop {
                    match read_line(&mut reader).await {
                        Ok(Some(line)) => proc.handle_line(&line),
                        Ok(None) => break,
                        Err(why) => {
                            tracing::warn!(addon = %proc.manifest.id, why, "애드온의 출력이 규칙을 어겨 끝낸다");
                            *proc.exit_note.lock().expect("exit note") =
                                Some(format!("출력 규칙 위반: {why}"));
                            proc.kill.cancel();
                            break;
                        }
                    }
                }
            });
        }
        // 기다리기: 끝나면 기다리던 부탁을 모두 실패로 닫는다.
        {
            let proc = proc.clone();
            tokio::spawn(async move {
                let status = tokio::select! {
                    s = child.wait() => s.ok(),
                    _ = proc.kill.cancelled() => {
                        kill_group(pid);
                        let _ = child.kill().await;
                        child.wait().await.ok()
                    }
                };
                // 묶음(프로세스 그룹)에 남은 것이 있으면 끝낸다(새 프로세스는 seccomp가 막지만 한 번 더).
                kill_group(pid);
                {
                    let mut note = proc.exit_note.lock().expect("exit note");
                    if note.is_none() {
                        *note = Some(match status {
                            Some(s) => format!("끝남({s})"),
                            None => "끝남".into(),
                        });
                    }
                }
                let waiting: Vec<_> = proc.pending.lock().expect("pending").drain().collect();
                for (_, tx) in waiting {
                    let _ = tx.send(Reply::failed("exited", CallError::Exited.describe()));
                }
                proc.pongs.lock().expect("pongs").clear();
                proc.kill.cancel();
                proc.exited.cancel();
                proc.hello_seen.notify_waiters();
            });
        }
        Ok(proc)
    }

    fn handle_line(&self, line: &str) {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            tracing::debug!(addon = %self.manifest.id, "JSON이 아닌 줄을 버렸다");
            return;
        };
        match v["type"].as_str().unwrap_or("") {
            "hello" => {
                let declared: Vec<&str> = self
                    .manifest
                    .tools
                    .iter()
                    .map(|t| t.name.as_str())
                    .collect();
                let served: Vec<String> = v["tools"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|t| t.as_str())
                            .filter(|t| declared.contains(t))
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                let unknown: Vec<&str> = v["tools"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|t| t.as_str())
                            .filter(|t| !declared.contains(t))
                            .collect()
                    })
                    .unwrap_or_default();
                if !unknown.is_empty() {
                    tracing::warn!(addon = %self.manifest.id, ?unknown, "선언에 없는 도구는 받지 않는다");
                }
                *self.hello.lock().expect("hello") = Some(served);
                self.hello_seen.notify_waiters();
            }
            "result" => {
                let Some(id) = v["id"].as_str() else { return };
                let tx = self.pending.lock().expect("pending").remove(id);
                if let Some(tx) = tx {
                    let reply = Reply::from_frame(&v);
                    if reply.ok {
                        *self.last_ok.lock().expect("last ok") = Some(Utc::now());
                    }
                    let _ = tx.send(reply);
                }
            }
            "status" => {
                let auth = v["auth"]
                    .as_str()
                    .filter(|a| matches!(*a, "ok" | "failing"))
                    .map(str::to_owned);
                let detail: String = crate::mask::global()
                    .mask(v["detail"].as_str().unwrap_or(""))
                    .chars()
                    .take(300)
                    .collect();
                *self.status.lock().expect("status") = AuthStatus {
                    auth,
                    detail,
                    at: Some(Utc::now()),
                };
            }
            "pong" => {
                if let Some(id) = v["id"].as_u64()
                    && let Some(tx) = self.pongs.lock().expect("pongs").remove(&id)
                {
                    let _ = tx.send(());
                }
            }
            other => {
                tracing::debug!(addon = %self.manifest.id, kind = other, "모르는 프레임을 버렸다");
            }
        }
    }

    /// `hello`를 기다린다. 받은 도구 목록 또는 `None`(시간 초과·끝남).
    pub async fn wait_hello(&self, wait: Duration) -> Option<Vec<String>> {
        let deadline = tokio::time::Instant::now() + wait;
        loop {
            let notified = self.hello_seen.notified();
            if let Some(h) = self.hello.lock().expect("hello").clone() {
                return Some(h);
            }
            if self.exited.is_cancelled() {
                return None;
            }
            if tokio::time::timeout_at(deadline, notified).await.is_err() {
                return self.hello.lock().expect("hello").clone();
            }
        }
    }

    /// 애드온이 내주는 도구(아직 `hello` 전이면 빈 것).
    pub fn tools(&self) -> Vec<String> {
        self.hello
            .lock()
            .expect("hello")
            .clone()
            .unwrap_or_default()
    }

    pub fn serves(&self, tool: &str) -> bool {
        self.hello
            .lock()
            .expect("hello")
            .as_ref()
            .is_some_and(|h| h.iter().any(|t| t == tool))
    }

    pub fn alive(&self) -> bool {
        !self.exited.is_cancelled()
    }

    /// 프레임 하나를 보낸다(답을 기다리지 않는다).
    pub fn send(&self, frame: &Value) -> Result<(), CallError> {
        self.tx
            .send(frame.to_string())
            .map_err(|_| CallError::Closed)
    }

    /// 부탁 하나: `id`를 붙여 보내고 같은 `id`의 `result`를 기다린다.
    pub async fn request(&self, mut frame: Value, timeout: Duration) -> Result<Reply, CallError> {
        if !self.alive() {
            return Err(CallError::Exited);
        }
        {
            let mut w = self.window.lock().expect("window");
            let now = Instant::now();
            while w
                .front()
                .is_some_and(|t| now.duration_since(*t) > Duration::from_secs(60))
            {
                w.pop_front();
            }
            if w.len() >= PER_MINUTE {
                return Err(CallError::RateLimited);
            }
            w.push_back(now);
        }
        let _slot = tokio::time::timeout(timeout, self.slots.acquire())
            .await
            .map_err(|_| CallError::Timeout)?
            .map_err(|_| CallError::Closed)?;
        let id = format!("d-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
        frame["id"] = json!(id);
        frame["timeout"] = json!(timeout.as_secs());
        let (tx, rx) = oneshot::channel();
        self.pending.lock().expect("pending").insert(id.clone(), tx);
        if let Err(e) = self.send(&frame) {
            self.pending.lock().expect("pending").remove(&id);
            return Err(e);
        }
        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(reply)) => {
                if reply.error.as_ref().is_some_and(|(c, _)| c == "exited") {
                    Err(CallError::Exited)
                } else {
                    Ok(reply)
                }
            }
            Ok(Err(_)) => Err(CallError::Exited),
            Err(_) => {
                self.pending.lock().expect("pending").remove(&id);
                Err(CallError::Timeout)
            }
        }
    }

    /// 생존 확인: `ping`을 보내고 `pong`을 기다린다.
    pub async fn ping(&self, wait: Duration) -> bool {
        let id = self.seq.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.pongs.lock().expect("pongs").insert(id, tx);
        if self.send(&json!({"type": "ping", "id": id})).is_err() {
            return false;
        }
        let ok = matches!(tokio::time::timeout(wait, rx).await, Ok(Ok(())));
        self.pongs.lock().expect("pongs").remove(&id);
        ok
    }

    /// 끝낸다: `shutdown`을 보내고 `grace`만큼 기다린 뒤 프로세스 묶음을 끝낸다.
    pub async fn stop(&self, grace: Duration) {
        if !self.alive() {
            return;
        }
        let _ = self.send(&json!({"type": "shutdown"}));
        if tokio::time::timeout(grace, self.exited.cancelled())
            .await
            .is_err()
        {
            *self.exit_note.lock().expect("exit note") =
                Some("멈춤(끝내라는 말에 답하지 않아 끝냄)".into());
            self.kill.cancel();
            let _ = tokio::time::timeout(Duration::from_secs(5), self.exited.cancelled()).await;
        } else {
            self.exit_note
                .lock()
                .expect("exit note")
                .get_or_insert_with(|| "멈춤".into());
        }
    }

    /// 곧바로 끝낸다.
    pub fn kill(&self, why: &str) {
        self.exit_note
            .lock()
            .expect("exit note")
            .get_or_insert_with(|| why.to_owned());
        self.kill.cancel();
    }
}

/// 프로세스 묶음(그룹)을 끝낸다.
fn kill_group(pid: Option<u32>) {
    if let Some(pid) = pid.and_then(|p| i32::try_from(p).ok())
        && pid > 1
    {
        // SAFETY: 이 프로세스가 띄운 자식의 그룹(자식 pid와 같다)에 신호를 보낸다.
        unsafe {
            libc::kill(-pid, libc::SIGKILL);
        }
    }
}

/// 한 줄을 읽는다(상한을 넘으면 오류). 끝이면 `None`.
async fn read_line<R: tokio::io::AsyncRead + Unpin>(
    reader: &mut BufReader<R>,
) -> Result<Option<String>, String> {
    let mut buf = Vec::new();
    loop {
        let available = reader.fill_buf().await.map_err(|e| e.to_string())?;
        if available.is_empty() {
            return Ok((!buf.is_empty()).then(|| String::from_utf8_lossy(&buf).into_owned()));
        }
        if let Some(pos) = available.iter().position(|b| *b == b'\n') {
            buf.extend_from_slice(&available[..pos]);
            reader.consume(pos + 1);
            if buf.len() > LINE_MAX {
                return Err(format!("한 줄이 {LINE_MAX}바이트를 넘었다"));
            }
            return Ok(Some(String::from_utf8_lossy(&buf).into_owned()));
        }
        let n = available.len();
        buf.extend_from_slice(available);
        reader.consume(n);
        if buf.len() > LINE_MAX {
            // 남은 것을 버리고 끝낸다.
            let mut sink = [0u8; 8192];
            let _ = reader.read(&mut sink).await;
            return Err(format!("한 줄이 {LINE_MAX}바이트를 넘었다"));
        }
    }
}
