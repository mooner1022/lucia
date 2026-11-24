//! `luciad repl-check`(결정 0070): Code mode를 실제 실행기 프로세스와 실제 상주 VM으로 점검한다. 모델을 부르지
//! 않고 데몬 MCP 서버에도 붙지 않는다(데몬 도구는 정해 둔 답을 주는 가짜). 셸 명령은 설정의 상주 샌드박스에서
//! 돈다: 개발 설정(`lucia-dev`)으로 돌린다.
//!
//! 1. 실행기: 자가 점검과 커널 샌드박스(Landlock)가 걸렸는지.
//! 2. 훅: 데몬 도구·셸·파일 호출이 plugin의 PreToolUse 훅을 직접 호출과 같은 입력으로 거친다. 바깥에 되돌릴 수
//!    없이 쓰는 명령(git push)은 승인 창구가 없는 이 점검에서 거부된다(fail-closed).
//! 3. 셸: 작업 공간에서 돌고, 끼워 넣은 값이 인자 하나로 들어간다. 파일 읽기·쓰기·편집.
//! 4. 시간 한도: 오래 도는 명령이 프로그램 한도에 끝나고 VM 안에 남지 않는다.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

use super::{Limits, ProcessLauncher, Repl, RunContext, ToolCaller, ToolOpener, ToolOutput};
use crate::browser::BoxFut;
use crate::config::Config;

struct Echo;

impl ToolCaller for Echo {
    fn call<'a>(
        &'a self,
        name: &'a str,
        args: Map<String, Value>,
    ) -> BoxFut<'a, Result<ToolOutput, String>> {
        Box::pin(async move {
            Ok(ToolOutput {
                text: match name {
                    "mail_search" => {
                        json!([{"id": "m1", "subject": "점검", "args": args}]).to_string()
                    }
                    _ => format!("{name} 결과"),
                },
                ..Default::default()
            })
        })
    }

    fn close(&self) -> BoxFut<'_, ()> {
        Box::pin(async {})
    }
}

impl ToolOpener for Echo {
    fn open(
        &self,
        _run: String,
        _grants: crate::tools::Policy,
    ) -> BoxFut<'static, Result<Arc<dyn ToolCaller>, String>> {
        Box::pin(async { Ok(Arc::new(Echo) as Arc<dyn ToolCaller>) })
    }
}

struct Report {
    failed: usize,
}

impl Report {
    fn check(&mut self, ok: bool, what: &str, detail: &str) {
        if ok {
            println!("  ✓ {what}");
        } else {
            self.failed += 1;
            println!("  ✗ {what}\n    {}", detail.replace('\n', "\n    "));
        }
    }
}

const RUN: &str = "repl-check";

pub async fn run(cfg: &Config) -> anyhow::Result<()> {
    let workdir = cfg.sandbox.workdir.display().to_string();
    let plugin =
        cfg.sandbox.plugin_dir.clone().ok_or_else(|| {
            anyhow::anyhow!("설정에 [sandbox] plugin_dir이 없다(훅을 돌릴 수 없다)")
        })?;
    println!(
        "Code mode 점검: 샌드박스 {}, 작업 공간 {workdir}",
        cfg.sandbox.name
    );
    let store = Arc::new(Mutex::new(lucia_store::Store::open_in_memory()?));
    let vm = Arc::new(super::vm::SbxVm::new(cfg.sandbox.sbx.clone()));
    let limits = Limits {
        foreground: Duration::from_secs(25),
        tool_wait: Duration::from_secs(40),
        ..Limits::default()
    };
    let repl = Arc::new(Repl::new(
        limits,
        Arc::new(ProcessLauncher),
        Arc::new(Echo),
        Some(vm.clone()),
        store,
        cfg.tz().unwrap_or(chrono_tz::Asia::Seoul),
        Some(true),
    ));
    let mut r = Report { failed: 0 };
    // claude 대화 실행과 같은 환경(승인 창구와 통행증만 없다).
    repl.register_run(
        RUN,
        RunContext {
            sandbox: cfg.sandbox.name.clone(),
            workdir: workdir.clone(),
            plugin_dir: Some(plugin.clone()),
            env: vec![
                (
                    "LUCIA_BUILTIN_TOOLS".into(),
                    "WebSearch,Bash,Read,Edit,Write,Glob,Grep".into(),
                ),
                (
                    "CLAUDE_ENV_FILE".into(),
                    format!("{}/env/bash-env.sh", plugin.trim_end_matches('/')),
                ),
            ],
            events: None,
            session: "repl-check".into(),
            native: true,
        },
    );

    println!("1. 실행기");
    let selftest = repl.self_test().await;
    r.check(
        selftest.is_ok(),
        "자가 점검(QuickJS 프로세스, 최상위 await, 마지막 식의 값)",
        &format!("{selftest:?}"),
    );
    let probe = repl_once(&repl, "1 + 1").await;
    r.check(probe.contains("값(JSON):\n2"), "값 돌려받기", &probe);
    let hardening = {
        let io = super::Launcher::launch(&ProcessLauncher).map_err(anyhow::Error::msg)?;
        let mut from = io.from_worker;
        let line = tokio::time::timeout(Duration::from_secs(10), from.recv())
            .await
            .ok()
            .flatten()
            .unwrap_or_default();
        io.kill.cancel();
        serde_json::from_str::<Value>(&line).unwrap_or_default()["hardening"].clone()
    };
    r.check(
        hardening["landlock"] == "full"
            && hardening["no_new_privs"] == true
            && hardening["rlimits"] == true,
        &format!("실행기 프로세스를 묶음: {hardening}"),
        "Landlock이 다 걸리지 않았다(커널이 지원하지 않으면 자원 한도와 엔진 격리에만 기댄다)",
    );

    println!("2. 훅과 셸");
    let started = Instant::now();
    let out = repl_once(
        &repl,
        r#"
        const t0 = Date.now();
        const mail = await tools.mail_search({query: "점검"});
        const hookMs = Date.now() - t0;
        const t1 = Date.now();
        await Promise.all([1, 2, 3, 4].map(i => tools.mail_search({query: "더 " + i})));
        const warmMs = Date.now() - t1;
        const where = (await $`pwd`.text()).trim();
        const quoted = await $`printf '%s|' ${"a'b; echo 새는 명령"} ${["두 단어", 3]}`.text();
        let push = null;
        try { await $`git push origin main`; push = "통과"; } catch (e) { push = e.name + ": " + e.message; }
        let fetch = null;
        try { await $`curl -X POST https://example.com/x`; fetch = "통과"; } catch (e) { fetch = e.name; }
        ({mail: mail[0].subject, hookMs, warmMs, where, quoted, push, fetch})
        "#,
    )
    .await;
    let value: Value = out
        .split("값(JSON):\n")
        .nth(1)
        .and_then(|v| v.lines().next())
        .and_then(|v| serde_json::from_str(v).ok())
        .unwrap_or_default();
    r.check(
        value["mail"] == "점검",
        "데몬 도구가 훅(mcp__lucia__*)을 지나 불린다",
        &out,
    );
    println!(
        "    (첫 호출 {}ms: 훅 중계가 미리 떠 있지 않으면 띄우는 시간 포함. 그 뒤 동시 4번 {}ms)",
        value["hookMs"], value["warmMs"]
    );
    r.check(
        value["where"] == workdir.as_str(),
        "셸 명령이 작업 공간에서 돈다",
        &out,
    );
    r.check(
        value["quoted"] == "a'b; echo 새는 명령|두 단어|3|",
        "끼워 넣은 값이 인자 하나씩 들어간다(따옴표·세미콜론이 명령이 되지 않는다)",
        &out,
    );
    r.check(
        value["push"]
            .as_str()
            .is_some_and(|p| p.starts_with("PermissionDenied") && p.contains("git push")),
        "git push는 훅이 막는다(승인 창구가 없으면 거부)",
        &out,
    );
    r.check(
        value["fetch"] == "PermissionDenied",
        "바깥으로 쓰는 curl도 훅이 막는다",
        &out,
    );

    println!("3. 파일");
    let name = format!(
        "repl-check-{}.txt",
        &uuid::Uuid::new_v4().simple().to_string()[..8]
    );
    let out = repl_once(
        &repl,
        &format!(
            r#"
            await write("{name}", "첫 줄\nmax = 3\n");
            const e = await edit("{name}", "max = 3", "max = 5");
            const text = await file("{name}").text();
            const seen = (await $`cat {name}`.text());
            await $`rm -f {name}`;
            ({{replaced: e.replaced, text, same: text === seen}})
            "#
        ),
    )
    .await;
    r.check(
        out.contains(r#""replaced":1"#)
            && out.contains(r#""same":true"#)
            && out.contains("max = 5"),
        "쓰기·편집·읽기가 VM의 셸과 같은 파일을 본다",
        &out,
    );

    println!("4. 시간 한도");
    let out = repl_once(&repl, "await $`sleep 300`; 1").await;
    r.check(
        out.contains("시간 한도에 닿아 멈췄다"),
        "오래 도는 명령이 프로그램 한도(25초)에 멈춘다",
        &out,
    );
    let id = out
        .split_whitespace()
        .find(|w| w.starts_with("prog-"))
        .unwrap_or("")
        .to_owned();
    let left = tokio::process::Command::new(&cfg.sandbox.sbx)
        .args([
            "exec",
            &cfg.sandbox.name,
            "pgrep",
            "-f",
            &super::vm::tag(&id),
        ])
        .output()
        .await?;
    r.check(
        left.status.code() == Some(1),
        "VM 안에 그 프로그램의 프로세스가 남지 않는다",
        &String::from_utf8_lossy(&left.stdout),
    );
    repl.end_run(RUN);
    println!("걸린 시간 {}초", started.elapsed().as_secs());
    if r.failed > 0 {
        anyhow::bail!("{}개 실패", r.failed);
    }
    println!("모두 통과");
    Ok(())
}

async fn repl_once(repl: &Arc<Repl>, code: &str) -> String {
    let grants = crate::agent::RunProfile::Chat
        .grants()
        .with(crate::tools::Group::Repl);
    let mut out = repl.run_tool(RUN, grants, code).await;
    while out.contains("아직 돈다") {
        let id = out
            .split_whitespace()
            .nth(1)
            .unwrap_or("")
            .trim_end_matches("이(가)")
            .to_owned();
        out = repl.wait_tool(RUN, &id, false).await;
    }
    out
}
