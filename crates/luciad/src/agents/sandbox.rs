//! 에이전트의 자기 샌드박스(`isolation = own`, 계획서 4.6, 결정 0077 단계 2).
//!
//! - 이름은 `lucia-agent-<id>`이고, 데몬은 이 이름꼴의 샌드박스만 만들고 지운다.
//! - 만들기: `sbx create --name … --memory …m --skills off --static-mcp none --no-progress --deny-network …
//!   claude <data_dir>/agents/<id>/workspace`(플래그는 `sbx create --help`로 다시 확인했다, 2026-12-04). 막는 주소는
//!   개발 작업의 임시 샌드박스와 같다(`crate::dev::DENY`). 그 뒤 데몬 MCP 포트만 이 샌드박스에 연다. 브라우저 프록시
//!   포트·출구 프록시 포트는 열지 않는다(사람이 대화 중인 실행이 아니다). 다 만들면 멈춰 둔다(쓸 때 `exec`가 깨운다).
//! - 실패하면 만든 것을 지운다. 이미 있으면 다시 만들지 않는다.
//! - 지우기 전에 작업 공간을 `<data_dir>/agents/<id>/workspace-<때>.tar.gz`로 압축해 둔다.
//!
//! sbx는 비동기 프로세스로 부른다(관리 화면 처리기 안에서 돈다). 시험은 가짜 sbx(sh)로 인자와 순서를 본다.

use std::os::unix::fs::DirBuilderExt as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::{DateTime, Utc};

/// 데몬이 만들고 지우는 에이전트 샌드박스의 이름 앞머리.
pub const PREFIX: &str = "lucia-agent-";
/// 자기 샌드박스의 메모리 상한(MiB) [제안]: 기본, 최소, 최대. 계획서 4.6은 2 GiB로 시작한다.
pub const MEMORY_DEFAULT_MIB: i64 = 2048;
pub const MEMORY_MIN_MIB: i64 = 1024;
pub const MEMORY_MAX_MIB: i64 = 4096;
/// sbx 명령 하나의 시간 한도. 만들기는 킷 이미지를 받을 수 있어 길게 둔다.
const CREATE_TIMEOUT: Duration = Duration::from_secs(600);
const COMMAND_TIMEOUT: Duration = Duration::from_secs(120);

/// 에이전트의 자기 샌드박스 이름.
pub fn sandbox_name(id: &str) -> String {
    format!("{PREFIX}{id}")
}

/// 이 에이전트의 자기 샌드박스 이름꼴인가(데몬이 지워도 되는 이름). 다른 이름이면 지우지 않는다.
pub fn is_agent_sandbox(name: &str, id: &str) -> bool {
    name.starts_with(PREFIX) && name == sandbox_name(id)
}

/// `sbx ls --json`에서 읽은 샌드박스 하나.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub name: String,
    /// 도는 중인가. 상태 칸 이름이 문서에 없어 `status`·`state`를 모두 본다(값이 `running`으로 시작하면 돈다).
    pub running: bool,
}

/// `sbx ls --json` 결과를 읽는다. 읽지 못하면 빈 목록.
pub fn parse_ls_json(json: &str) -> Vec<Listed> {
    let Ok(serde_json::Value::Array(list)) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|s| {
            let name = s["name"].as_str()?.to_owned();
            let status = s["status"]
                .as_str()
                .or_else(|| s["state"].as_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            Some(Listed {
                name,
                running: status.starts_with("running") || status == "up",
            })
        })
        .collect()
}

/// 도는 에이전트 샌드박스(`lucia-agent-…`)의 이름. 다시 뜰 때 남은 실행을 끝내는 데 쓴다(멈춘 것은 깨우지 않는다).
pub fn running_agent_sandboxes(json: &str) -> Vec<String> {
    parse_ls_json(json)
        .into_iter()
        .filter(|s| s.running && s.name.starts_with(PREFIX))
        .map(|s| s.name)
        .collect()
}

/// sbx 하나를 부른 결과: (성공, 표준 출력, 표준 오류).
async fn call(
    sbx: &Path,
    args: &[&str],
    limit: Duration,
) -> Result<(bool, String, String), String> {
    let run = tokio::process::Command::new(sbx)
        .args(args)
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true)
        .output();
    match tokio::time::timeout(limit, run).await {
        Err(_) => Err(format!(
            "sbx {}가 {}초 안에 끝나지 않았다",
            args.first().unwrap_or(&""),
            limit.as_secs()
        )),
        Ok(Err(e)) => Err(format!("sbx 실행: {e}")),
        Ok(Ok(out)) => Ok((
            out.status.success(),
            String::from_utf8_lossy(&out.stdout).trim().to_owned(),
            String::from_utf8_lossy(&out.stderr).trim().to_owned(),
        )),
    }
}

/// 실패 글을 짧게(가린 뒤 400자).
fn short(text: &str) -> String {
    crate::mask::global()
        .mask(text.trim())
        .chars()
        .take(400)
        .collect()
}

/// 에이전트 샌드박스를 다룬다.
#[derive(Debug, Clone)]
pub struct AgentSandboxes {
    pub sbx: PathBuf,
    pub data_dir: PathBuf,
    /// 데몬 MCP 포트(VM에서 `localhost:<포트>`로 연다).
    pub mcp_port: u16,
}

impl AgentSandboxes {
    pub fn from_config(cfg: &crate::config::Config) -> Self {
        Self {
            sbx: cfg.sandbox.sbx.clone(),
            data_dir: cfg.data_dir.clone(),
            mcp_port: cfg.mcp.bind.port(),
        }
    }

    async fn run(&self, args: &[&str], limit: Duration) -> Result<String, String> {
        let (ok, out, err) = call(&self.sbx, args, limit).await?;
        if ok {
            Ok(out)
        } else {
            Err(short(if err.is_empty() { &out } else { &err }))
        }
    }

    /// 샌드박스 목록(`sbx ls --json`).
    pub async fn list(&self) -> Result<Vec<Listed>, String> {
        let out = self.run(&["ls", "--json"], COMMAND_TIMEOUT).await?;
        Ok(parse_ls_json(&out))
    }

    /// 그 이름의 샌드박스가 있으면 그 목록 줄.
    pub async fn find(&self, name: &str) -> Result<Option<Listed>, String> {
        Ok(self.list().await?.into_iter().find(|s| s.name == name))
    }

    /// 자기 샌드박스를 만든다. 이름을 돌려준다. 이미 있으면 다시 만들지 않는다. 실패하면 만든 것을 지운다.
    pub async fn create(&self, id: &str, memory_mib: i64) -> Result<String, String> {
        let name = sandbox_name(id);
        if self.find(&name).await?.is_some() {
            tracing::info!(sandbox = %name, "에이전트 샌드박스가 이미 있어 다시 만들지 않는다");
            return Ok(name);
        }
        let workspace = super::workspace_path(&self.data_dir, id);
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&workspace)
            .map_err(|e| format!("작업 공간 {}: {e}", workspace.display()))?;
        let memory = format!("{}m", memory_mib.clamp(MEMORY_MIN_MIB, MEMORY_MAX_MIB));
        let workspace_text = workspace.display().to_string();
        let mut args = vec![
            "create",
            "--name",
            &name,
            "--memory",
            &memory,
            "--skills",
            "off",
            "--static-mcp",
            "none",
            "--no-progress",
        ];
        for host in crate::dev::DENY {
            args.extend(["--deny-network", host]);
        }
        args.extend(["claude", &workspace_text]);
        if let Err(e) = self.run(&args, CREATE_TIMEOUT).await {
            // 반쯤 만들어졌을 수 있다(이 이름꼴만 지운다).
            self.remove_quietly(id, &name).await;
            return Err(format!("샌드박스를 만들지 못했다: {e}"));
        }
        let port = format!("localhost:{}", self.mcp_port);
        let finish = async {
            // 네트워크 규칙은 반드시 이 샌드박스에만 건다(빼면 모든 샌드박스에 적용된다).
            self.run(
                &["policy", "allow", "network", &port, "--sandbox", &name],
                COMMAND_TIMEOUT,
            )
            .await?;
            self.run(&["stop", &name], COMMAND_TIMEOUT).await?;
            Ok::<(), String>(())
        };
        if let Err(e) = finish.await {
            self.remove_quietly(id, &name).await;
            return Err(format!("샌드박스 준비 실패: {e}"));
        }
        tracing::info!(sandbox = %name, %memory, "에이전트 샌드박스를 만들었다");
        Ok(name)
    }

    async fn remove_quietly(&self, id: &str, name: &str) {
        if let Err(e) = self.remove(id, name).await {
            tracing::warn!(sandbox = %name, err = %e, "만들다 만 샌드박스를 지우지 못했다");
        }
    }

    /// 자기 샌드박스를 지운다. 이 에이전트의 이름꼴(`lucia-agent-<id>`)이 아니면 지우지 않는다.
    pub async fn remove(&self, id: &str, name: &str) -> Result<(), String> {
        if !is_agent_sandbox(name, id) {
            return Err(format!(
                "{name}은(는) 이 에이전트의 샌드박스 이름꼴({})이 아니라 지우지 않았다",
                sandbox_name(id)
            ));
        }
        self.run(&["rm", "--force", name], COMMAND_TIMEOUT)
            .await
            .map(|_| ())
    }

    /// 작업 공간을 `<data_dir>/agents/<id>/workspace-<때>.tar.gz`로 압축하고 원본을 지운다. 작업 공간이 없으면 `None`.
    pub async fn archive_workspace(
        &self,
        id: &str,
        now: DateTime<Utc>,
    ) -> Result<Option<PathBuf>, String> {
        let workspace = super::workspace_path(&self.data_dir, id);
        if !workspace.is_dir() {
            return Ok(None);
        }
        let parent = workspace.parent().expect("작업 공간의 부모").to_owned();
        let out = parent.join(format!("workspace-{}.tar.gz", now.format("%Y%m%d-%H%M%S")));
        let status = tokio::process::Command::new("tar")
            .arg("-czf")
            .arg(&out)
            .arg("-C")
            .arg(&parent)
            .arg("workspace")
            .stdin(std::process::Stdio::null())
            .output()
            .await
            .map_err(|e| format!("tar 실행: {e}"))?;
        if !status.status.success() {
            let _ = std::fs::remove_file(&out);
            return Err(format!(
                "작업 공간을 압축하지 못했다: {}",
                short(&String::from_utf8_lossy(&status.stderr))
            ));
        }
        use std::os::unix::fs::PermissionsExt as _;
        let _ = std::fs::set_permissions(&out, std::fs::Permissions::from_mode(0o600));
        std::fs::remove_dir_all(&workspace)
            .map_err(|e| format!("압축은 했지만 작업 공간을 지우지 못했다: {e}"))?;
        Ok(Some(out))
    }

    /// VM 안 하네스 버전(`sbx exec <샌드박스> claude --version`). 멈춘 샌드박스는 `exec`가 깨운다.
    pub async fn harness_version(&self, sandbox: &str) -> Result<String, String> {
        let out = self
            .run(&["exec", sandbox, "claude", "--version"], COMMAND_TIMEOUT)
            .await?;
        // `2.1.325 (Claude Code)` → `2.1.325`: 실행의 시작 이벤트가 주는 버전과 같은 꼴로 적어야 "바뀌었다"를 바로 가린다.
        let version = out
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().next())
            .unwrap_or("")
            .to_owned();
        if version.is_empty() {
            return Err("버전 글이 비어 있다".into());
        }
        Ok(version)
    }

    /// VM에서 데몬 MCP에 닿는가: 토큰 없이 부르면 401이어야 한다(PoC P4의 확인과 같다). HTTP 상태 글을 돌려준다.
    pub async fn mcp_status(&self, sandbox: &str, url: &str) -> Result<String, String> {
        let body = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;
        let (_, out, err) = call(
            &self.sbx,
            &[
                "exec",
                sandbox,
                "curl",
                "-s",
                "-o",
                "/dev/null",
                "-w",
                "%{http_code}",
                "--max-time",
                "10",
                "-X",
                "POST",
                "-H",
                "Content-Type: application/json",
                "-H",
                "Accept: application/json, text/event-stream",
                "--data",
                body,
                url,
            ],
            COMMAND_TIMEOUT,
        )
        .await?;
        let code = out.trim().to_owned();
        if code.is_empty() {
            return Err(short(&err));
        }
        Ok(code)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// 가짜 sbx: 받은 인자를 줄마다 기록하고, `ls --json`에는 `LS` 파일 내용을, 정해 둔 하위 명령에는 실패를 돌려준다.
    pub(crate) struct FakeSbx {
        pub dir: PathBuf,
        pub sbx: PathBuf,
    }

    impl FakeSbx {
        pub(crate) fn new() -> Self {
            use std::os::unix::fs::PermissionsExt as _;
            let dir = std::env::temp_dir()
                .join(format!("lucia-fake-sbx-{}", uuid::Uuid::new_v4().simple()));
            std::fs::create_dir_all(&dir).unwrap();
            let sbx = dir.join("sbx");
            let d = dir.display();
            // ls: `ls` 파일이 있으면 그것, 없으면 도는 상주 샌드박스(lucia)와 이 가짜가 만든 것(멈춤).
            let script = [
                "#!/bin/sh".to_owned(),
                format!("echo \"$*\" >> {d}/calls"),
                format!("if [ -f {d}/fail-$1 ]; then echo \"$1 실패\" >&2; exit 1; fi"),
                "case \"$1\" in".to_owned(),
                format!("  create) echo \"$3\" >> {d}/made ;;"),
                format!("  rm) grep -vx \"$3\" {d}/made > {d}/made.tmp 2>/dev/null; mv {d}/made.tmp {d}/made 2>/dev/null ;;"),
                format!("  ls) if [ -f {d}/ls ]; then cat {d}/ls; else printf '[{{\"name\":\"lucia\",\"status\":\"running\"}}'; \
                   [ -f {d}/made ] && while read n; do printf ',{{\"name\":\"%s\",\"status\":\"stopped\"}}' \"$n\"; done < {d}/made; \
                   printf ']\\n'; fi ;;"),
                "  exec) shift 2; case \"$1\" in".to_owned(),
                format!("    claude) cat {d}/version 2>/dev/null || echo '2.1.334 (Claude Code)' ;;"),
                format!("    curl) cat {d}/curl 2>/dev/null || echo 401 ;;"),
                "  esac ;;".to_owned(),
                "esac".to_owned(),
                "exit 0".to_owned(),
            ]
            .join("\n");
            std::fs::write(&sbx, script + "\n").unwrap();
            std::fs::set_permissions(&sbx, std::fs::Permissions::from_mode(0o755)).unwrap();
            Self { dir, sbx }
        }

        pub(crate) fn calls(&self) -> Vec<String> {
            std::fs::read_to_string(self.dir.join("calls"))
                .unwrap_or_default()
                .lines()
                .map(str::to_owned)
                .collect()
        }

        pub(crate) fn set_ls(&self, json: &str) {
            std::fs::write(self.dir.join("ls"), json).unwrap();
        }

        pub(crate) fn fail(&self, sub: &str) {
            std::fs::write(self.dir.join(format!("fail-{sub}")), "").unwrap();
        }

        pub(crate) fn set(&self, file: &str, text: &str) {
            std::fs::write(self.dir.join(file), text).unwrap();
        }

        pub(crate) fn sandboxes(&self, data_dir: &Path) -> AgentSandboxes {
            AgentSandboxes {
                sbx: self.sbx.clone(),
                data_dir: data_dir.to_owned(),
                mcp_port: 47820,
            }
        }
    }

    impl Drop for FakeSbx {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn temp_data() -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "lucia-agent-data-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn names_and_the_listing() {
        assert_eq!(sandbox_name("coder"), "lucia-agent-coder");
        assert!(is_agent_sandbox("lucia-agent-coder", "coder"));
        assert!(!is_agent_sandbox("lucia-agent-other", "coder"));
        assert!(!is_agent_sandbox("lucia", "coder"));
        assert!(!is_agent_sandbox("lucia-browser", "browser"));
        let json = r#"[
          {"name": "lucia", "status": "running"},
          {"name": "lucia-agent-a", "status": "running"},
          {"name": "lucia-agent-b", "status": "stopped"},
          {"name": "lucia-agent-c", "state": "Running"},
          {"name": "lucia-task-x", "status": "running"}
        ]"#;
        assert_eq!(
            running_agent_sandboxes(json),
            ["lucia-agent-a", "lucia-agent-c"]
        );
        assert!(parse_ls_json("not json").is_empty());
        assert_eq!(parse_ls_json(json).len(), 5);
    }

    #[tokio::test]
    async fn create_runs_the_checked_flags_in_order_and_stops_it() {
        let fake = FakeSbx::new();
        let data = temp_data();
        let boxes = fake.sandboxes(&data);
        let name = boxes.create("coder", 2048).await.unwrap();
        assert_eq!(name, "lucia-agent-coder");
        let ws = data.join("agents/coder/workspace");
        assert!(ws.is_dir());
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(
            std::fs::metadata(&ws).unwrap().permissions().mode() & 0o777,
            0o700
        );
        let calls = fake.calls();
        assert_eq!(calls[0], "ls --json");
        assert_eq!(
            calls[1],
            format!(
                "create --name lucia-agent-coder --memory 2048m --skills off --static-mcp none --no-progress \
                 --deny-network mcp-proxy.anthropic.com --deny-network bridge.claudeusercontent.com \
                 --deny-network claude.com --deny-network downloads.claude.ai claude {}",
                ws.display()
            )
        );
        assert_eq!(
            calls[2],
            "policy allow network localhost:47820 --sandbox lucia-agent-coder"
        );
        assert_eq!(calls[3], "stop lucia-agent-coder");
        assert_eq!(
            calls.len(),
            4,
            "브라우저·출구 프록시 포트는 열지 않는다: {calls:?}"
        );
        let _ = std::fs::remove_dir_all(data);
    }

    #[tokio::test]
    async fn create_does_not_recreate_and_cleans_up_on_failure() {
        let fake = FakeSbx::new();
        let data = temp_data();
        let boxes = fake.sandboxes(&data);
        fake.set_ls(r#"[{"name":"lucia-agent-coder","status":"stopped"}]"#);
        assert_eq!(
            boxes.create("coder", 2048).await.unwrap(),
            "lucia-agent-coder"
        );
        assert_eq!(
            fake.calls(),
            ["ls --json"],
            "이미 있으면 다시 만들지 않는다"
        );

        let fake = FakeSbx::new();
        let boxes = fake.sandboxes(&data);
        fake.fail("policy");
        let err = boxes.create("coder", 9999).await.unwrap_err();
        assert!(err.contains("준비 실패"), "{err}");
        let calls = fake.calls();
        assert!(
            calls[1].contains("--memory 4096m"),
            "메모리는 상한으로 묶는다: {}",
            calls[1]
        );
        assert_eq!(calls.last().unwrap(), "rm --force lucia-agent-coder");

        let fake = FakeSbx::new();
        let boxes = fake.sandboxes(&data);
        fake.fail("create");
        assert!(
            boxes
                .create("coder", 2048)
                .await
                .unwrap_err()
                .contains("만들지 못했다")
        );
        assert_eq!(fake.calls().last().unwrap(), "rm --force lucia-agent-coder");
        let _ = std::fs::remove_dir_all(data);
    }

    #[tokio::test]
    async fn remove_only_touches_the_agent_name_and_archive_keeps_the_workspace() {
        let fake = FakeSbx::new();
        let data = temp_data();
        let boxes = fake.sandboxes(&data);
        assert!(boxes.remove("coder", "lucia").await.is_err());
        assert!(boxes.remove("coder", "lucia-agent-other").await.is_err());
        assert!(fake.calls().is_empty(), "다른 이름은 sbx를 부르지도 않는다");
        boxes.remove("coder", "lucia-agent-coder").await.unwrap();
        assert_eq!(fake.calls(), ["rm --force lucia-agent-coder"]);

        assert_eq!(
            boxes.archive_workspace("coder", Utc::now()).await.unwrap(),
            None
        );
        let ws = data.join("agents/coder/workspace");
        std::fs::create_dir_all(&ws).unwrap();
        std::fs::write(ws.join("note.txt"), "남길 것").unwrap();
        let out = boxes
            .archive_workspace(
                "coder",
                chrono::TimeZone::with_ymd_and_hms(&Utc, 2026, 12, 4, 9, 30, 0).unwrap(),
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            out,
            data.join("agents/coder/workspace-20261204-093000.tar.gz")
        );
        assert!(out.is_file() && !ws.exists());
        let listed = std::process::Command::new("tar")
            .arg("-tzf")
            .arg(&out)
            .output()
            .unwrap();
        assert!(String::from_utf8_lossy(&listed.stdout).contains("workspace/note.txt"));
        let _ = std::fs::remove_dir_all(data);
    }

    #[tokio::test]
    async fn version_and_mcp_status_go_through_exec() {
        let fake = FakeSbx::new();
        let data = temp_data();
        let boxes = fake.sandboxes(&data);
        assert_eq!(
            boxes.harness_version("lucia").await.unwrap(),
            "2.1.334",
            "실행의 시작 이벤트와 같은 꼴(버전 번호만)"
        );
        assert_eq!(
            boxes
                .mcp_status("lucia", "http://host.docker.internal:47820/mcp")
                .await
                .unwrap(),
            "401"
        );
        let calls = fake.calls();
        assert_eq!(calls[0], "exec lucia claude --version");
        assert!(calls[1].starts_with("exec lucia curl -s -o /dev/null -w %{http_code}"));
        assert!(!calls[1].contains("Authorization"), "토큰 없이 부른다");
        assert!(calls[1].ends_with("http://host.docker.internal:47820/mcp"));
        let _ = std::fs::remove_dir_all(data);
    }
}
