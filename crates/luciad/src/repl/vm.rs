//! Code mode의 상주 VM 쪽(결정 0070): 내부 호출의 PreToolUse 훅과 셸 명령.
//!
//! - **훅**: 직접 호출 때 Claude Code가 돌리는 것과 같은 plugin의 훅을, 같은 VM에서, 같은 환경 변수와 같은 입력
//!   모양으로 돌린다. 훅 파일은 고치지 않는다(보호 영역). 프로그램 하나마다 중계([`RELAY`]) 하나를 띄워 요청마다
//!   `sbx exec`를 새로 하지 않는다.
//! - **판단은 fail-closed**(명세 7.3): 종료 코드 2·거부 결정은 거부, 훅이 시작하지 못하거나 다른 코드로 끝나거나
//!   잘못된 출력을 내면 "훅 실패", 시간을 넘기면 "훅 미완료"로 그 호출을 거부한다. 훅에 `"onFailure": "continue"`가
//!   있으면 그 훅의 실패·미완료만 넘어간다(거부는 그대로).
//! - **셸 명령**: `sbx exec`로 작업 공간에서 `bash -c`. Claude Code처럼 환경 파일(`CLAUDE_ENV_FILE`)을 먼저 읽어
//!   같은 통행증으로 나간다. 명령 글은 표준 입력으로 넘긴다(명령줄에 드러나지 않게). 프로그램 표지
//!   (`lucia-repl-<ID>`)를 명령줄에 두어, 멈추거나 시간을 넘기면 그것으로 찾아 끝낸다.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _};
use tokio::sync::{mpsc, oneshot};

use super::RunContext;
use crate::browser::BoxFut;

/// VM 안에서 도는 훅 중계(데몬의 코드).
pub const RELAY: &str = include_str!("relay.py");

/// 훅 판단.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HookVerdict {
    Allow,
    Deny(String),
    Failed(String),
    Incomplete(String),
}

/// 셸 명령 결과.
#[derive(Debug, Clone, Default)]
pub struct ShellOut {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
}

pub trait Vm: Send + Sync {
    /// PreToolUse 훅들을 돌려 판단한다.
    fn pre_tool_use<'a>(
        &'a self,
        ctx: &'a RunContext,
        program: &'a str,
        event: Value,
    ) -> BoxFut<'a, HookVerdict>;
    /// 셸 명령 하나.
    fn shell<'a>(
        &'a self,
        ctx: &'a RunContext,
        program: &'a str,
        command: &'a str,
        timeout: Duration,
        stdout_max: usize,
        stderr_max: usize,
    ) -> BoxFut<'a, Result<ShellOut, String>>;
    /// 프로그램이 끝났다: 중계를 닫고, 표지로 남은 프로세스를 끝낸다.
    fn finish<'a>(&'a self, ctx: &'a RunContext, program: &'a str) -> BoxFut<'a, ()>;
}

/// 중계 하나의 결과(훅 하나).
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct HookRun {
    #[serde(default)]
    pub timeout: u64,
    #[serde(default)]
    pub on_failure: String,
    pub exit: Option<i32>,
    #[serde(default)]
    pub stdout: String,
    #[serde(default)]
    pub stderr: String,
    #[serde(default)]
    pub timed_out: bool,
    pub error: Option<String>,
}

fn short(text: &str, max: usize) -> String {
    let t = text.trim();
    if t.chars().count() <= max {
        t.to_owned()
    } else {
        format!("{}…", t.chars().take(max).collect::<String>())
    }
}

/// 훅들의 결과를 Claude Code의 규칙에 fail-closed를 더해 판단한다.
pub fn judge(runs: &[HookRun]) -> HookVerdict {
    for run in runs {
        let lenient = run.on_failure.eq_ignore_ascii_case("continue");
        if let Some(err) = &run.error {
            if lenient {
                continue;
            }
            return HookVerdict::Failed(format!("훅을 시작하지 못했다({})", short(err, 200)));
        }
        if run.timed_out {
            if lenient {
                continue;
            }
            return HookVerdict::Incomplete(format!("훅이 {}초 안에 끝나지 않았다", run.timeout));
        }
        match run.exit {
            Some(0) => {}
            Some(2) => {
                let why = short(&run.stderr, 1500);
                return HookVerdict::Deny(if why.is_empty() {
                    "훅이 막았다".into()
                } else {
                    why
                });
            }
            Some(code) => {
                if lenient {
                    continue;
                }
                return HookVerdict::Failed(format!(
                    "훅이 종료 코드 {code}로 끝났다{}",
                    if run.stderr.trim().is_empty() {
                        String::new()
                    } else {
                        format!(": {}", short(&run.stderr, 300))
                    }
                ));
            }
            None => {
                if lenient {
                    continue;
                }
                return HookVerdict::Failed("훅의 종료 코드가 없다".into());
            }
        }
        // 종료 코드 0: 표준 출력이 JSON이면 결정을 읽는다. JSON처럼 시작했는데 깨졌으면 잘못된 출력이다.
        let out = run.stdout.trim();
        if !out.starts_with('{') {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(out) else {
            if lenient {
                continue;
            }
            return HookVerdict::Failed("훅이 잘못된 출력(깨진 JSON)을 냈다".into());
        };
        let specific = &v["hookSpecificOutput"];
        let reason = specific["permissionDecisionReason"]
            .as_str()
            .or_else(|| v["reason"].as_str())
            .or_else(|| v["stopReason"].as_str())
            .unwrap_or("")
            .to_owned();
        match specific["permissionDecision"].as_str() {
            Some("deny") => return HookVerdict::Deny(or(reason, "훅이 거부했다")),
            // 사람에게 묻는 창이 없는 실행이다: 묻기는 거부로 본다(직접 호출도 그렇게 끝난다).
            Some("ask") => return HookVerdict::Deny(or(reason, "훅이 사용자 확인을 요구했다")),
            _ => {}
        }
        if v["decision"].as_str() == Some("block") {
            return HookVerdict::Deny(or(reason, "훅이 막았다"));
        }
        if v["continue"].as_bool() == Some(false) {
            return HookVerdict::Deny(or(reason, "훅이 멈추게 했다"));
        }
    }
    HookVerdict::Allow
}

fn or(text: String, fallback: &str) -> String {
    if text.trim().is_empty() {
        fallback.to_owned()
    } else {
        short(&text, 1500)
    }
}

/// 프로그램 표지(VM 안의 명령줄에 남는다).
pub fn tag(program: &str) -> String {
    format!("lucia-repl-{program}")
}

/// 셸 명령을 감싸는 bash: 명령 글은 표준 입력으로 받고, Claude Code처럼 환경 파일을 먼저 읽는다.
const SHELL_SCRIPT: &str = "cmd=$(cat); \
if [ -n \"${CLAUDE_ENV_FILE:-}\" ] && [ -r \"$CLAUDE_ENV_FILE\" ]; then . \"$CLAUDE_ENV_FILE\"; fi; \
eval \"$cmd\" </dev/null";

struct Relay {
    to: mpsc::UnboundedSender<String>,
    waiting: Arc<Mutex<HashMap<u64, oneshot::Sender<Value>>>>,
    kill: tokio_util::sync::CancellationToken,
}

/// 실제 상주 VM(`sbx exec`).
pub struct SbxVm {
    pub sbx: PathBuf,
    relays: Mutex<HashMap<String, Arc<Relay>>>,
    next: AtomicU64,
}

impl SbxVm {
    pub fn new(sbx: PathBuf) -> Self {
        Self {
            sbx,
            relays: Mutex::default(),
            next: AtomicU64::new(1),
        }
    }

    fn exec_args(ctx: &RunContext, workdir: bool) -> Vec<String> {
        let mut args = vec!["exec".to_owned(), "-i".to_owned()];
        if workdir {
            args.extend(["-w".to_owned(), ctx.workdir.clone()]);
        }
        for (k, v) in &ctx.env {
            args.extend(["-e".to_owned(), format!("{k}={v}")]);
        }
        args.push(ctx.sandbox.clone());
        args
    }

    fn relay(&self, ctx: &RunContext, program: &str) -> Result<Arc<Relay>, String> {
        if let Some(r) = self.relays.lock().expect("relays lock").get(program) {
            return Ok(r.clone());
        }
        let plugin = ctx
            .plugin_dir
            .clone()
            .ok_or("이 실행에 plugin(훅)이 없다")?;
        let mut args = Self::exec_args(ctx, true);
        args.extend([
            "python3".to_owned(),
            "-I".to_owned(),
            "-u".to_owned(),
            "-c".to_owned(),
            RELAY.to_owned(),
            plugin,
            tag(program),
        ]);
        let mut child = tokio::process::Command::new(&self.sbx)
            .args(&args)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| format!("훅 중계를 띄우지 못했다: {e}"))?;
        let mut stdin = child.stdin.take().expect("piped");
        let stdout = child.stdout.take().expect("piped");
        let (to, mut rx) = mpsc::unbounded_channel::<String>();
        let waiting: Arc<Mutex<HashMap<u64, oneshot::Sender<Value>>>> = Arc::default();
        let kill = tokio_util::sync::CancellationToken::new();
        tokio::spawn(async move {
            while let Some(line) = rx.recv().await {
                if stdin.write_all(line.as_bytes()).await.is_err()
                    || stdin.write_all(b"\n").await.is_err()
                    || stdin.flush().await.is_err()
                {
                    break;
                }
            }
        });
        {
            let waiting = waiting.clone();
            tokio::spawn(async move {
                let mut lines = tokio::io::BufReader::new(stdout).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let Ok(v) = serde_json::from_str::<Value>(&line) else {
                        continue;
                    };
                    let Some(id) = v["id"].as_u64() else { continue };
                    if let Some(tx) = waiting.lock().expect("waiting lock").remove(&id) {
                        let _ = tx.send(v);
                    }
                }
                // 중계가 끝났다: 기다리던 요청은 모두 실패로(보낸 쪽이 닫혀 recv가 오류가 된다).
                waiting.lock().expect("waiting lock").clear();
            });
        }
        {
            let kill = kill.clone();
            tokio::spawn(async move {
                tokio::select! {
                    _ = kill.cancelled() => {
                        let _ = child.start_kill();
                        let _ = child.wait().await;
                    }
                    _ = child.wait() => {}
                }
            });
        }
        let relay = Arc::new(Relay { to, waiting, kill });
        self.relays
            .lock()
            .expect("relays lock")
            .insert(program.to_owned(), relay.clone());
        Ok(relay)
    }
}

/// 중계에 묻고 기다리는 시간의 바깥 상한(훅 자신의 시간 상한 + 여유). 훅 설정에 없으면 hooks.json의 최대가
/// 330초다(승인 카드를 기다리는 Bash 훅).
const HOOK_WAIT_MAX: Duration = Duration::from_secs(360);

impl Vm for SbxVm {
    fn pre_tool_use<'a>(
        &'a self,
        ctx: &'a RunContext,
        program: &'a str,
        event: Value,
    ) -> BoxFut<'a, HookVerdict> {
        Box::pin(async move {
            let relay = match self.relay(ctx, program) {
                Ok(r) => r,
                Err(why) => return HookVerdict::Failed(why),
            };
            let id = self.next.fetch_add(1, Ordering::SeqCst);
            let (tx, rx) = oneshot::channel();
            relay.waiting.lock().expect("waiting lock").insert(id, tx);
            if relay
                .to
                .send(json!({"id": id, "event": event}).to_string())
                .is_err()
            {
                return HookVerdict::Failed("훅 중계가 닫혔다".into());
            }
            let answer = match tokio::time::timeout(HOOK_WAIT_MAX, rx).await {
                Ok(Ok(v)) => v,
                Ok(Err(_)) => return HookVerdict::Failed("훅 중계가 끝나 버렸다".into()),
                Err(_) => {
                    relay.waiting.lock().expect("waiting lock").remove(&id);
                    return HookVerdict::Incomplete(format!(
                        "훅이 {}초 안에 답하지 않았다",
                        HOOK_WAIT_MAX.as_secs()
                    ));
                }
            };
            if let Some(err) = answer["error"].as_str() {
                return HookVerdict::Failed(short(err, 300));
            }
            let runs: Vec<HookRun> = match serde_json::from_value(answer["results"].clone()) {
                Ok(r) => r,
                Err(e) => {
                    return HookVerdict::Failed(format!("훅 중계의 답을 해석하지 못했다: {e}"));
                }
            };
            judge(&runs)
        })
    }

    fn shell<'a>(
        &'a self,
        ctx: &'a RunContext,
        program: &'a str,
        command: &'a str,
        timeout: Duration,
        stdout_max: usize,
        stderr_max: usize,
    ) -> BoxFut<'a, Result<ShellOut, String>> {
        Box::pin(async move {
            let mut args = Self::exec_args(ctx, true);
            args.extend([
                "timeout".to_owned(),
                "-s".to_owned(),
                "KILL".to_owned(),
                timeout.as_secs().max(1).to_string(),
                "bash".to_owned(),
                "-c".to_owned(),
                SHELL_SCRIPT.to_owned(),
                tag(program),
            ]);
            let mut child = tokio::process::Command::new(&self.sbx)
                .args(&args)
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .kill_on_drop(true)
                .spawn()
                .map_err(|e| format!("셸 명령을 띄우지 못했다: {e}"))?;
            let mut stdin = child.stdin.take().expect("piped");
            let stdout = child.stdout.take().expect("piped");
            let stderr = child.stderr.take().expect("piped");
            let text = command.to_owned();
            tokio::spawn(async move {
                let _ = stdin.write_all(text.as_bytes()).await;
                let _ = stdin.shutdown().await;
            });
            let read = |pipe: Box<dyn tokio::io::AsyncRead + Unpin + Send>, max: usize| async move {
                let mut pipe = pipe;
                let mut kept = Vec::new();
                let mut total = 0usize;
                let mut buf = vec![0u8; 16 * 1024];
                while let Ok(n) = pipe.read(&mut buf).await {
                    if n == 0 {
                        break;
                    }
                    total += n;
                    if kept.len() < max {
                        let take = n.min(max - kept.len());
                        kept.extend_from_slice(&buf[..take]);
                    }
                }
                let mut s = String::from_utf8_lossy(&kept).into_owned();
                if total > max {
                    s.push_str(&format!(
                        "\n[잘림: 전체 {total}바이트 가운데 앞 {max}바이트]"
                    ));
                }
                s
            };
            let outer = timeout + Duration::from_secs(15);
            let joined = tokio::time::timeout(outer, async {
                let (o, e, status) = tokio::join!(
                    read(Box::new(stdout), stdout_max),
                    read(Box::new(stderr), stderr_max),
                    child.wait()
                );
                (o, e, status)
            })
            .await;
            let (stdout, stderr, status) = match joined {
                Ok(r) => r,
                Err(_) => return Err(format!("명령이 {}초 안에 끝나지 않았다", timeout.as_secs())),
            };
            let status = status.map_err(|e| format!("명령을 기다리지 못했다: {e}"))?;
            let exit_code = status.code().unwrap_or(-1);
            let stderr = if exit_code == 137 && stderr.trim().is_empty() {
                format!("명령이 시간 한도({}초)에 닿아 끝났다", timeout.as_secs())
            } else {
                stderr
            };
            Ok(ShellOut {
                exit_code,
                stdout,
                stderr,
            })
        })
    }

    fn finish<'a>(&'a self, ctx: &'a RunContext, program: &'a str) -> BoxFut<'a, ()> {
        Box::pin(async move {
            if let Some(relay) = self.relays.lock().expect("relays lock").remove(program) {
                relay.kill.cancel();
            }
            // 호스트의 sbx exec를 끊어도 VM 안 프로세스는 남는다(결정 0025 실측). 표지로 찾아 끝낸다.
            let out = tokio::time::timeout(
                Duration::from_secs(20),
                tokio::process::Command::new(&self.sbx)
                    .args([
                        "exec",
                        &ctx.sandbox,
                        "pkill",
                        "-KILL",
                        "-f",
                        "--",
                        &tag(program),
                    ])
                    .kill_on_drop(true)
                    .output(),
            )
            .await;
            if !matches!(out, Ok(Ok(_))) {
                tracing::warn!(program, "Code mode 프로그램이 VM에 남긴 것을 치우지 못했다");
            }
        })
    }
}
