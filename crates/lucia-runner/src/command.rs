//! 줄 단위로 출력하는 실행 파일 한 번 실행(하네스와 상관없다).
//!
//! 자식을 띄우고, 표준 입력을 쓰고 닫고, stdout을 줄마다 이벤트로 바꾼다. 첫 끝 이벤트 뒤에는 닫히기를
//! [`CommandLine::after_result`]만큼만 기다리고, 전체 실행은 [`CommandLine::timeout`] 안에 끝나야 한다.
//! 자식 프로세스의 환경 변수는 비우고 허용한 것만 넘긴다. 데몬의 비밀이 환경으로 새지 않게 하고, 데몬을 띄운
//! 셸(예: 다른 Claude Code 세션)의 설정이 섞이지 않게 하기 위해서다.
//!
//! 이벤트 꼴은 부르는 쪽이 정한다: Claude 실행은 stream-json 이벤트([`crate::stream_json::Event`]),
//! 하네스 계약은 공통 이벤트([`crate::harness::Common`]).

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

use crate::stream_json::ParseError;

/// 실행 전에 VM에 둘 파일. 설정 파일로만 MCP를 받는 하네스용이다(계획서 4.5). Claude Code는 쓰지 않는다.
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
    /// 실행 전에 VM에 둘 파일. 넣는 길은 아직 없다(단계 4): 비어 있지 않으면 실행을 거절한다.
    pub files: Vec<VmFile>,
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
    /// VM에 파일을 두는 길은 아직 없다(단계 4). 조용히 빼고 돌리지 않는다.
    #[error("VM에 둘 파일 {0}개를 넣을 길이 아직 없다")]
    FilesUnsupported(usize),
}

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
    mut on_event: impl FnMut(&E) + Send,
) -> Result<LinesOutput<E>, RunError> {
    if !line.files.is_empty() {
        return Err(RunError::FilesUnsupported(line.files.len()));
    }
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
                // 이 프로세스(샌드박스면 호스트의 sbx exec)만 끝난다. 샌드박스 안의 하네스는 부른 쪽이 끝낸다.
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
}
