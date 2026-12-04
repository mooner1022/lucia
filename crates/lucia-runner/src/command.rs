//! 줄 단위로 출력하는 실행 파일 한 번 실행(하네스와 상관없다).
//!
//! 자식을 띄우고, 표준 입력을 쓰고 닫고, stdout을 줄마다 이벤트로 바꾼다. 첫 끝 이벤트 뒤에는 닫히기를
//! [`CommandLine::after_result`]만큼만 기다리고, 전체 실행은 [`CommandLine::timeout`] 안에 끝나야 한다.
//! 자식 프로세스의 환경 변수는 비우고 허용한 것만 넘긴다. 데몬의 비밀이 환경으로 새지 않게 하고, 데몬을 띄운
//! 셸(예: 다른 Claude Code 세션)의 설정이 섞이지 않게 하기 위해서다.
//!
//! 이벤트 꼴은 부르는 쪽이 정한다: Claude 실행은 stream-json 이벤트([`crate::stream_json::Event`]),
//! 하네스 계약은 공통 이벤트([`crate::harness::Common`]).
//!
//! VM에 둘 파일([`CommandLine::files`])이 있으면 실행 전에 `sbx exec`로 하나씩 넣고(0600), 지울 디렉터리
//! ([`CommandLine::cleanup`])가 있으면 실행이 어떻게 끝나든(시간 초과, 파일 넣기 실패, 부른 쪽이 실행을 버림)
//! 한 번 정리한다. 정리는 그 디렉터리를 cwd로 둔 VM 안 프로세스를 끝내고 디렉터리를 지운다(실행별 토큰이 든
//! 설정 파일이 남지 않게).

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

use crate::stream_json::ParseError;

/// 실행 전에 VM에 둘 파일. 설정 파일로만 MCP·지침을 받는 하네스용이다(계획서 4.5, Antigravity). Claude Code는 쓰지 않는다.
#[derive(Clone, PartialEq, Eq)]
pub struct VmFile {
    /// VM 안 경로.
    pub path: String,
    pub content: String,
}

impl std::fmt::Debug for VmFile {
    // 내용에 실행별 토큰이 들어갈 수 있어 길이만 보인다.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VmFile")
            .field("path", &self.path)
            .field("content_len", &self.content.len())
            .finish()
    }
}

/// 파일을 넣고 정리를 돌릴 샌드박스(`sbx exec <샌드박스> ...`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VmTarget {
    /// sbx 실행 파일.
    pub sbx: PathBuf,
    pub sandbox: String,
}

/// 실행 명령 하나(프로그램, 인자, 환경, 표준 입력, VM에 둘 파일, 시간 한도).
#[derive(Debug, Clone)]
pub struct CommandLine {
    pub program: PathBuf,
    pub args: Vec<String>,
    /// 호스트 프로세스의 작업 디렉터리.
    pub cwd: PathBuf,
    /// 데몬 환경에서 그대로 넘길 변수 이름.
    pub env_passthrough: Vec<String>,
    /// 값을 지정해 넘길 변수. 비밀은 넣지 않는다.
    pub env: Vec<(String, String)>,
    /// 표준 입력에 쓰고 닫을 글.
    pub stdin: String,
    /// 실행 전에 VM에 둘 파일. [`CommandLine::vm`]이 있어야 넣는다(없으면 실행을 거절한다).
    pub files: Vec<VmFile>,
    /// 파일을 넣고 정리를 돌릴 샌드박스. 호스트 실행이면 `None`.
    pub vm: Option<VmTarget>,
    /// 실행이 어떻게 끝나든(성공·실패·시간 초과·파일 넣기 실패) 끝난 뒤 VM에서 지울 디렉터리
    /// ([`crate::harness::antigravity::cleanup_script`]가 받는 꼴). 비어 있으면 아무것도 하지 않는다.
    pub cleanup: Vec<String>,
    pub timeout: Duration,
    /// 첫 끝 이벤트를 받은 뒤 프로세스가 끝나기를 기다리는 시간. 넘으면 기다리기를 그만두고 이 프로세스를 끝낸다
    /// ([`LinesOutput::held_open`]).
    pub after_result: Duration,
}

/// 실행 결과.
#[derive(Debug)]
pub struct LinesOutput<E> {
    /// 모아 둔 이벤트(`keep`이 거른 것은 빠진다).
    pub events: Vec<E>,
    /// 읽지 못한 줄(오류와 줄 앞부분).
    pub parse_errors: Vec<String>,
    pub exit_code: Option<i32>,
    pub stderr: String,
    /// 끝 이벤트를 낸 뒤 [`CommandLine::after_result`] 안에 끝나지 않아 기다리기를 그만두고 끝냈다.
    pub held_open: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum RunError {
    #[error("실행 실패: {0}")]
    Spawn(std::io::Error),
    #[error("입출력 오류: {0}")]
    Io(std::io::Error),
    #[error("{0:?} 안에 끝나지 않았다")]
    Timeout(Duration),
    /// VM에 둘 파일이 있는데 넣을 샌드박스([`CommandLine::vm`])가 없다. 조용히 빼고 돌리지 않는다.
    #[error("VM에 둘 파일 {0}개를 넣을 샌드박스가 없다")]
    FilesUnsupported(usize),
    /// VM에 파일을 넣지 못했다(실행하지 않았다). 글에 파일 내용은 넣지 않는다.
    #[error("VM에 파일을 넣지 못했다: {0}")]
    Files(String),
}

/// 파일 하나를 넣는 데 기다리는 시간.
const FILE_TIMEOUT: Duration = Duration::from_secs(30);
/// 정리 한 번에 기다리는 시간(정리 스크립트는 TERM 뒤 2초를 기다린다).
const CLEANUP_TIMEOUT: Duration = Duration::from_secs(30);

/// VM 안에서 파일 하나를 쓰는 sh 글. 경로는 `$1`, 내용은 표준 입력. 토큰이 들 수 있어 0600으로 만든다.
const PUT_FILE_SCRIPT: &str = r#"umask 077 && mkdir -p -- "$(dirname -- "$1")" && cat > "$1""#;

/// 명령을 돌리고 끝날 때까지 기다린다.
///
/// - `parse`: 한 줄 → 이벤트(`Ok(None)`이면 건너뛴다).
/// - `is_end`: 끝 이벤트인가. 처음 본 끝 이벤트부터 [`CommandLine::after_result`] 마감이 걸린다.
/// - `keep`: 결과에 모아 둘 이벤트인가(아니면 `on_event`에만 넘긴다).
/// - `on_event`: 이벤트가 올 때마다 바로 불린다.
/// - `record`: 있으면 stdout 원본 줄을 그 파일에 쓴다.
pub async fn run_lines<E>(
    line: &CommandLine,
    record: Option<&Path>,
    parse: impl Fn(&str) -> Result<Option<E>, ParseError>,
    is_end: impl Fn(&E) -> bool,
    keep: impl Fn(&E) -> bool,
    on_event: impl FnMut(&E) + Send,
) -> Result<LinesOutput<E>, RunError> {
    if !line.files.is_empty() && line.vm.is_none() {
        return Err(RunError::FilesUnsupported(line.files.len()));
    }
    // 어떻게 끝나든(시간 초과, 파일 넣기 실패, 부른 쪽이 이 future를 버림) 정리를 돌린다. 버려졌을 때는 Drop이
    // 정리를 뒤로 넘긴다.
    let mut guard = CleanupGuard::new(line);
    let result = async {
        if let Some(vm) = &line.vm {
            put_files(vm, &line.env_passthrough, &line.files).await?;
        }
        run_child(line, record, parse, is_end, keep, on_event).await
    }
    .await;
    if let Some((vm, passthrough, dirs)) = guard.disarm() {
        cleanup(&vm, &passthrough, &dirs).await;
    }
    result
}

/// 파일을 하나씩 VM에 쓴다(`sbx exec -i <샌드박스> sh -c <PUT_FILE_SCRIPT> sh <경로>`, 내용은 표준 입력).
async fn put_files(
    vm: &VmTarget,
    passthrough: &[String],
    files: &[VmFile],
) -> Result<(), RunError> {
    for file in files {
        let mut cmd = Command::new(&vm.sbx);
        cmd.args(["exec", "-i", &vm.sandbox, "sh", "-c", PUT_FILE_SCRIPT, "sh"])
            .arg(&file.path);
        let put = async {
            let mut child = helper(&mut cmd, passthrough, true)
                .spawn()
                .map_err(|e| format!("{}: {e}", file.path))?;
            let mut stdin = child.stdin.take().expect("stdin piped");
            stdin
                .write_all(file.content.as_bytes())
                .await
                .map_err(|e| format!("{}: {e}", file.path))?;
            drop(stdin);
            let out = child
                .wait_with_output()
                .await
                .map_err(|e| format!("{}: {e}", file.path))?;
            if out.status.success() {
                Ok(())
            } else {
                Err(format!(
                    "{}: {} {}",
                    file.path,
                    out.status,
                    truncate(String::from_utf8_lossy(&out.stderr).trim(), 200)
                ))
            }
        };
        match tokio::time::timeout(FILE_TIMEOUT, put).await {
            Ok(Ok(())) => {}
            Ok(Err(err)) => return Err(RunError::Files(err)),
            Err(_) => {
                return Err(RunError::Files(format!(
                    "{}: {FILE_TIMEOUT:?} 안에 끝나지 않았다",
                    file.path
                )));
            }
        }
    }
    Ok(())
}

/// VM에서 정리 스크립트를 한 번 돌린다. 실패는 경고만 남기고 실행 결과를 바꾸지 않는다.
async fn cleanup(vm: &VmTarget, passthrough: &[String], dirs: &[String]) {
    let script = crate::harness::antigravity::cleanup_script(dirs);
    let mut cmd = Command::new(&vm.sbx);
    cmd.args(["exec", &vm.sandbox, "sh", "-c", &script]);
    let run = helper(&mut cmd, passthrough, false).output();
    match tokio::time::timeout(CLEANUP_TIMEOUT, run).await {
        Ok(Ok(out)) if out.status.success() => {}
        Ok(Ok(out)) => tracing::warn!(
            sandbox = %vm.sandbox,
            status = %out.status,
            stderr = %truncate(String::from_utf8_lossy(&out.stderr).trim(), 200),
            "실행 디렉터리 정리가 실패했다"
        ),
        Ok(Err(err)) => {
            tracing::warn!(sandbox = %vm.sandbox, %err, "실행 디렉터리 정리를 띄우지 못했다");
        }
        Err(_) => {
            tracing::warn!(sandbox = %vm.sandbox, "실행 디렉터리 정리가 시간 안에 끝나지 않았다")
        }
    }
}

/// 파일 넣기·정리용 sbx 명령의 공통 설정(환경 비우기, 허용한 변수만, 버려지면 끝내기).
fn helper<'a>(cmd: &'a mut Command, passthrough: &[String], stdin: bool) -> &'a mut Command {
    cmd.env_clear()
        .stdin(if stdin { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    for key in passthrough {
        if let Ok(value) = std::env::var(key) {
            cmd.env(key, value);
        }
    }
    cmd
}

/// 정리를 빠뜨리지 않게 잡아 두는 것. 정상 경로에서는 [`CleanupGuard::disarm`]으로 꺼내 기다리고, 그 전에
/// 버려지면(부른 쪽이 실행을 버림) 지금 런타임에 정리를 넘긴다.
struct CleanupGuard {
    job: Option<(VmTarget, Vec<String>, Vec<String>)>,
}

impl CleanupGuard {
    fn new(line: &CommandLine) -> Self {
        let job = match &line.vm {
            Some(vm) if !line.cleanup.is_empty() => Some((
                vm.clone(),
                line.env_passthrough.clone(),
                line.cleanup.clone(),
            )),
            _ => None,
        };
        Self { job }
    }

    fn disarm(&mut self) -> Option<(VmTarget, Vec<String>, Vec<String>)> {
        self.job.take()
    }
}

impl Drop for CleanupGuard {
    fn drop(&mut self) {
        if let Some((vm, passthrough, dirs)) = self.job.take()
            && let Ok(handle) = tokio::runtime::Handle::try_current()
        {
            handle.spawn(async move { cleanup(&vm, &passthrough, &dirs).await });
        }
    }
}

/// 자식을 띄워 줄을 읽는다(파일 넣기·정리는 [`run_lines`]가 앞뒤로 한다).
async fn run_child<E>(
    line: &CommandLine,
    record: Option<&Path>,
    parse: impl Fn(&str) -> Result<Option<E>, ParseError>,
    is_end: impl Fn(&E) -> bool,
    keep: impl Fn(&E) -> bool,
    mut on_event: impl FnMut(&E) + Send,
) -> Result<LinesOutput<E>, RunError> {
    let mut cmd = Command::new(&line.program);
    cmd.args(&line.args)
        .current_dir(&line.cwd)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    for key in &line.env_passthrough {
        if let Ok(value) = std::env::var(key) {
            cmd.env(key, value);
        }
    }
    cmd.envs(line.env.iter().map(|(k, v)| (k, v)));

    let mut child = cmd.spawn().map_err(RunError::Spawn)?;

    let mut stdin = child.stdin.take().expect("stdin piped");
    stdin
        .write_all(line.stdin.as_bytes())
        .await
        .map_err(RunError::Io)?;
    drop(stdin);

    let stdout = child.stdout.take().expect("stdout piped");
    let mut stderr = child.stderr.take().expect("stderr piped");
    let stderr_task = tokio::spawn(async move {
        let mut buf = String::new();
        let _ = stderr.read_to_string(&mut buf).await;
        buf
    });

    let mut recorder = match record {
        Some(path) => Some(tokio::fs::File::create(path).await.map_err(RunError::Io)?),
        None => None,
    };

    let after_result = line.after_result;
    let read_all = async {
        let mut events = Vec::new();
        let mut parse_errors = Vec::new();
        let mut lines = BufReader::new(stdout).lines();
        // 첫 끝 이벤트를 받으면 끝날 때까지 기다리는 시간에 마감을 둔다. 끝 이벤트 뒤에도 닫히지 않으면(뒤로 넘긴
        // 일을 기다리는 등) 더 기다리지 않는다.
        let mut deadline: Option<tokio::time::Instant> = None;
        let mut held_open = false;
        loop {
            let next = match deadline {
                Some(at) => match tokio::time::timeout_at(at, lines.next_line()).await {
                    Ok(next) => next,
                    Err(_) => {
                        held_open = true;
                        break;
                    }
                },
                None => lines.next_line().await,
            };
            let Some(text) = next.map_err(RunError::Io)? else {
                break;
            };
            if let Some(file) = recorder.as_mut() {
                file.write_all(text.as_bytes())
                    .await
                    .map_err(RunError::Io)?;
                file.write_all(b"\n").await.map_err(RunError::Io)?;
            }
            match parse(&text) {
                Ok(Some(event)) => {
                    on_event(&event);
                    if deadline.is_none() && is_end(&event) {
                        deadline = Some(tokio::time::Instant::now() + after_result);
                    }
                    if keep(&event) {
                        events.push(event);
                    }
                }
                Ok(None) => {}
                Err(err) => parse_errors.push(format!("{err}: {}", truncate(&text, 200))),
            }
        }
        if let Some(file) = recorder.as_mut() {
            file.flush().await.map_err(RunError::Io)?;
        }
        let waited = match deadline {
            _ if held_open => None,
            Some(at) => tokio::time::timeout_at(at, child.wait()).await.ok(),
            None => Some(child.wait().await),
        };
        let status = match waited {
            Some(status) => status.map_err(RunError::Io)?,
            None => {
                held_open = true;
                // 이 프로세스(샌드박스면 호스트의 sbx exec)만 끝난다. 샌드박스 안의 하네스는 부른 쪽이 끝내거나
                // 정리([`CommandLine::cleanup`])가 cwd로 찾아 끝낸다.
                let _ = child.start_kill();
                child.wait().await.map_err(RunError::Io)?
            }
        };
        Ok::<_, RunError>((events, parse_errors, status, held_open))
    };

    let (events, parse_errors, status, held_open) = tokio::time::timeout(line.timeout, read_all)
        .await
        .map_err(|_| RunError::Timeout(line.timeout))??;
    let stderr = stderr_task.await.unwrap_or_default();

    Ok(LinesOutput {
        events,
        parse_errors,
        exit_code: status.code(),
        stderr,
        held_open,
    })
}

fn truncate(s: &str, max: usize) -> &str {
    match s.char_indices().nth(max) {
        Some((idx, _)) => &s[..idx],
        None => s,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `sh -c <script>`로 도는 가짜 실행 파일. 줄은 글 그대로, "END"가 끝 이벤트, "SKIP"은 모으지 않는다.
    fn sh(script: &str) -> CommandLine {
        CommandLine {
            program: PathBuf::from("/bin/sh"),
            args: vec!["-c".into(), script.into()],
            cwd: std::env::temp_dir(),
            env_passthrough: vec!["PATH".into()],
            env: vec![("LUCIA_TEST_VALUE".into(), "v".into())],
            stdin: "입력\n".into(),
            files: Vec::new(),
            vm: None,
            cleanup: Vec::new(),
            timeout: Duration::from_secs(10),
            after_result: Duration::from_secs(5),
        }
    }

    async fn run(
        line: &CommandLine,
        record: Option<&Path>,
    ) -> Result<(LinesOutput<String>, Vec<String>), RunError> {
        let mut seen = Vec::new();
        let out = run_lines(
            line,
            record,
            |l| {
                if l.starts_with('!') {
                    return Err(ParseError::MissingType);
                }
                Ok((!l.trim().is_empty()).then(|| l.to_owned()))
            },
            |e| e == "END",
            |e| e != "SKIP",
            |e| seen.push(e.clone()),
        )
        .await?;
        Ok((out, seen))
    }

    #[tokio::test]
    async fn lines_stdin_env_stderr_and_exit_code() {
        let dir = std::env::temp_dir().join(format!("lucia-runner-cmd-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let record = dir.join("record.jsonl");
        let line = sh(
            "read got; echo \"$got\"; echo \"$LUCIA_TEST_VALUE\"; echo SKIP; echo; echo '!bad'; echo END; echo 오류 >&2; exit 3",
        );
        let (out, seen) = run(&line, Some(&record)).await.unwrap();
        assert_eq!(out.events, ["입력", "v", "END"]);
        assert_eq!(
            seen,
            ["입력", "v", "SKIP", "END"],
            "모으지 않는 것도 on_event에는 간다"
        );
        assert_eq!(out.parse_errors.len(), 1);
        assert!(out.parse_errors[0].ends_with("!bad"));
        assert_eq!(out.exit_code, Some(3));
        assert_eq!(out.stderr.trim(), "오류");
        assert!(!out.held_open);
        let recorded = std::fs::read_to_string(&record).unwrap();
        assert_eq!(recorded, "입력\nv\nSKIP\n\n!bad\nEND\n", "원본 줄 그대로");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn the_environment_is_cleared() {
        // 데몬 환경의 변수는 허용한 것(PATH)만 넘어간다.
        let line = sh("cat >/dev/null; echo \"[$HOME]\"; echo END");
        let (out, _) = run(&line, None).await.unwrap();
        assert_eq!(out.events[0], "[]");
    }

    #[tokio::test]
    async fn held_open_after_the_end_event_is_cut() {
        let mut line = sh("cat >/dev/null; echo END; exec sleep 10");
        line.after_result = Duration::from_millis(200);
        let started = std::time::Instant::now();
        let (out, _) = run(&line, None).await.unwrap();
        assert!(out.held_open);
        assert_eq!(out.events, ["END"]);
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[tokio::test]
    async fn closing_soon_after_the_end_event_is_not_held_open() {
        let mut line = sh("cat >/dev/null; echo END; sleep 0.1; echo 뒤");
        line.after_result = Duration::from_secs(5);
        let (out, _) = run(&line, None).await.unwrap();
        assert!(!out.held_open);
        assert_eq!(out.events, ["END", "뒤"]);
        assert_eq!(out.exit_code, Some(0));
    }

    #[tokio::test]
    async fn overall_timeout() {
        let mut line = sh("cat >/dev/null; echo 시작; exec sleep 10");
        line.timeout = Duration::from_millis(200);
        let err = run(&line, None).await.unwrap_err();
        assert!(matches!(err, RunError::Timeout(t) if t == Duration::from_millis(200)));
    }

    #[tokio::test]
    async fn vm_files_are_refused_not_ignored() {
        let mut line = sh("echo END");
        line.files.push(VmFile {
            path: "/home/agent/.config/x.json".into(),
            content: "{}".into(),
        });
        let err = run(&line, None).await.unwrap_err();
        assert!(matches!(err, RunError::FilesUnsupported(1)));
        assert!(
            !format!("{:?}", line.files[0]).contains("{}"),
            "내용은 Debug에 보이지 않는다"
        );
    }

    /// 받은 인자와 표준 입력을 기록하는 가짜 sbx. `exec -i <샌드박스> MAIN`은 줄을 내고, `SLOW`는 멈춰 있고,
    /// 경로에 FAIL이 든 파일 넣기는 실패한다.
    fn fake_sbx(dir: &Path) -> PathBuf {
        let log = dir.join("log");
        let script = format!(
            r#"#!/bin/sh
log='{log}'
if [ "$1" = exec ] && [ "$2" = -i ] && [ "$4" = sh ]; then
  body=$(cat)
  printf 'PUT %s %s\n' "$8" "$body" >> "$log"
  case "$8" in *FAIL*) echo 실패 >&2; exit 1;; esac
  exit 0
fi
if [ "$1" = exec ] && [ "$3" = sh ]; then
  printf 'CLEANUP %s\n' "$5" | head -n 1 >> "$log"
  exit 0
fi
case "$4" in
  MAIN) body=$(cat); printf 'MAIN %s\n' "$body" >> "$log"; echo 시작; echo END ;;
  SLOW) cat >/dev/null; printf 'SLOW\n' >> "$log"; exec sleep 10 ;;
esac
"#,
            log = log.display()
        );
        let path = dir.join("sbx");
        // 다른 프로세스가 쓰게 한다: 이 프로세스가 쓰기 fd를 쥔 채로 다른 시험이 자식을 띄우면 그 자식이 fd를
        // 물려받아, 이 파일을 실행할 때 "Text file busy"(ETXTBSY)가 난다.
        let status = std::process::Command::new("/bin/sh")
            .args(["-c", r#"printf '%s' "$1" > "$2" && chmod 755 "$2""#, "sh"])
            .arg(&script)
            .arg(&path)
            .status()
            .unwrap();
        assert!(status.success());
        path
    }

    fn vm_line(dir: &Path, mode: &str) -> CommandLine {
        let sbx = fake_sbx(dir);
        let mut line = sh("");
        line.program = sbx.clone();
        line.args = vec!["exec".into(), "-i".into(), "box".into(), mode.into()];
        line.stdin = "요청".into();
        line.files = vec![
            VmFile {
                path: "/tmp/lucia-run-x/.agents/AGENTS.md".into(),
                content: "지침".into(),
            },
            VmFile {
                path: "/tmp/lucia-run-x/.agents/mcp_config.json".into(),
                content: "비밀-토큰".into(),
            },
        ];
        line.vm = Some(VmTarget {
            sbx,
            sandbox: "box".into(),
        });
        line.cleanup = vec!["/tmp/lucia-run-x".into()];
        line
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lucia-runner-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn log_of(dir: &Path) -> Vec<String> {
        std::fs::read_to_string(dir.join("log"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    #[tokio::test]
    async fn files_go_in_before_the_run_and_cleanup_after() {
        let dir = temp("vm-ok");
        let line = vm_line(&dir, "MAIN");
        let (out, _) = run(&line, None).await.unwrap();
        assert_eq!(out.events, ["시작", "END"]);
        assert_eq!(
            log_of(&dir),
            [
                "PUT /tmp/lucia-run-x/.agents/AGENTS.md 지침",
                "PUT /tmp/lucia-run-x/.agents/mcp_config.json 비밀-토큰",
                "MAIN 요청",
                "CLEANUP set -- /tmp/lucia-run-x",
            ]
        );
        assert!(
            !format!("{line:?}").contains("비밀-토큰"),
            "파일 내용은 Debug에 없다"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn a_failed_file_stops_the_run_but_still_cleans_up() {
        let dir = temp("vm-fail");
        let mut line = vm_line(&dir, "MAIN");
        line.files[1].path = "/tmp/lucia-run-x/FAIL.json".into();
        let err = run(&line, None).await.unwrap_err();
        let RunError::Files(msg) = &err else {
            panic!("{err:?}");
        };
        assert!(msg.contains("FAIL.json") && msg.contains("실패"), "{msg}");
        assert!(!msg.contains("비밀-토큰"), "오류 글에 내용이 없다");
        assert_eq!(
            log_of(&dir),
            [
                "PUT /tmp/lucia-run-x/.agents/AGENTS.md 지침",
                "PUT /tmp/lucia-run-x/FAIL.json 비밀-토큰",
                "CLEANUP set -- /tmp/lucia-run-x",
            ],
            "실행하지 않고 정리만"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn cleanup_runs_after_a_timeout() {
        let dir = temp("vm-timeout");
        let mut line = vm_line(&dir, "SLOW");
        line.timeout = Duration::from_millis(500);
        let started = std::time::Instant::now();
        let err = run(&line, None).await.unwrap_err();
        assert!(matches!(err, RunError::Timeout(_)), "{err:?}");
        assert!(started.elapsed() < Duration::from_secs(5));
        let log = log_of(&dir);
        assert_eq!(log.len(), 4, "{log:?}");
        assert_eq!(log[2], "SLOW");
        assert_eq!(log[3], "CLEANUP set -- /tmp/lucia-run-x");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn a_dropped_run_still_cleans_up() {
        let dir = temp("vm-drop");
        let line = vm_line(&dir, "SLOW");
        tokio::select! {
            _ = run(&line, None) => panic!("SLOW는 끝나지 않는다"),
            () = tokio::time::sleep(Duration::from_millis(500)) => {}
        }
        // Drop이 넘긴 정리가 돌기를 기다린다.
        for _ in 0..50 {
            if log_of(&dir).iter().any(|l| l.starts_with("CLEANUP")) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert_eq!(
            log_of(&dir).last().map(String::as_str),
            Some("CLEANUP set -- /tmp/lucia-run-x")
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn no_vm_and_no_files_means_no_cleanup() {
        // 정리할 디렉터리가 있어도 VM이 없으면(호스트 실행) 아무것도 하지 않는다.
        let mut line = sh("cat >/dev/null; echo END");
        line.cleanup = vec!["/tmp/lucia-run-x".into()];
        let (out, _) = run(&line, None).await.unwrap();
        assert_eq!(out.events, ["END"]);
    }
}
