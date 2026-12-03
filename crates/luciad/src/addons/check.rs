//! `luciad addon …`(제안 addons.md 4.13): 설치본 넣기·목록·점검. 데몬에 붙지 않는다.
//!
//! - `install`: 디렉터리나 zip을 설치본으로 넣는다(검토 대기). 켜기와 등급 확인은 관리 페이지에서 한다.
//! - `list`: 설치된 애드온과 판, 켜짐.
//! - `check`: 패키지를 실제 런처로 묶어 띄우고 시작 인사(`hello`)가 선언과 맞는지, 생존 확인에 답하는지, 끝내라는 말에
//!   끝나는지 본다. 모델과 네트워크를 쓰지 않는다(애드온은 프록시 없이 떠 바깥에 나가지 못한다).

use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use super::{SDK_FILE, SDK_SOURCE, install, manifest, process, sandbox};

pub fn install_cmd(cfg: &crate::config::Config, path: &Path) -> anyhow::Result<()> {
    let store = crate::app::open_store(cfg)?;
    let root = super::root_of(&cfg.data_dir);
    let got = install::install(&root, &store, path).map_err(|e| anyhow::anyhow!(e))?;
    let m = &got.manifest;
    println!("설치본을 넣었다: {} {} ({})", m.id, m.version, m.name);
    println!("  위치: {}", got.dir.display());
    println!("  해시: {}", got.hash);
    println!(
        "  바깥 호스트: {}",
        if m.hosts.is_empty() {
            "없음".to_owned()
        } else {
            m.hosts.join(", ")
        }
    );
    for t in &m.tools {
        println!(
            "  도구 {} [{}{}] {}",
            t.name,
            t.effect.label(),
            if t.private { ", 비공개 자료" } else { "" },
            t.description
        );
    }
    println!("관리 페이지 \"애드온\"에서 검토해 설치를 확인하고, 설정·비밀을 넣은 뒤 켠다.");
    Ok(())
}

/// 호스트에서 설치를 확인한다(관리 화면의 [설치 확인]과 같다). 데몬이 돌고 있으면 관리 화면에서 한다: 이 명령은
/// 저장소만 바꾸고 도는 데몬에 알리지 않는다(다음 시작 때 반영된다).
pub fn confirm_cmd(
    cfg: &crate::config::Config,
    id: &str,
    version: &str,
    accept: bool,
) -> anyhow::Result<()> {
    let store = crate::app::open_store(cfg)?;
    let s = store.lock().expect("store lock");
    let v = s
        .addon_versions(id)?
        .into_iter()
        .find(|v| v.version == version && v.status == "review")
        .ok_or_else(|| anyhow::anyhow!("검토를 기다리는 {id} {version}이(가) 없다"))?;
    let m = manifest::Manifest::from_json(&v.manifest).map_err(|e| anyhow::anyhow!(e))?;
    let now = chrono::Utc::now();
    if !s.addon_confirm(id, version, now)? {
        anyhow::bail!("검토를 기다리는 {id} {version}이(가) 없다");
    }
    if accept {
        // 관리 화면과 같다: 확인 전(지금 선언으로 확정한 등급이 없는) 도구만 선언한 효과로 채운다. 이미 정한 등급과
        // "사람 없이도"는 그대로 둔다.
        let grades = s.addon_tool_grades(id)?;
        for t in &m.tools {
            let decided = grades
                .iter()
                .any(|g| g.name == t.name && g.decl_hash == t.decl_hash());
            if !decided {
                s.addon_set_tool_grade(
                    id,
                    &t.name,
                    &t.decl_hash(),
                    t.effect.as_str(),
                    false,
                    false,
                    now,
                )?;
            }
        }
    }
    let _ = s.add_activity(
        "addon_confirmed",
        &format!("애드온 {id} {version} 설치 확인(CLI)"),
        None,
        now,
    );
    println!(
        "{id} {version} 설치를 확인했다{}",
        if accept {
            ". 도구는 선언한 효과대로 확정했다"
        } else {
            ". 도구 등급은 관리 화면에서 확정한다"
        }
    );
    Ok(())
}

/// 호스트에서 켜고 끈다(관리 화면과 같다, 도는 데몬에는 다음 시작 때 반영).
pub fn enable_cmd(cfg: &crate::config::Config, id: &str, on: bool) -> anyhow::Result<()> {
    let store = crate::app::open_store(cfg)?;
    let s = store.lock().expect("store lock");
    if on && s.addon_version_in(id, "active")?.is_none() {
        anyhow::bail!("{id}은(는) 검토를 마친 판이 없어 켤 수 없다");
    }
    if !s.addon_set_enabled(id, on, chrono::Utc::now())? {
        anyhow::bail!("{id}이(가) 설치되어 있지 않다");
    }
    println!("{id}: {}", if on { "켰다" } else { "껐다" });
    Ok(())
}

pub fn list_cmd(cfg: &crate::config::Config) -> anyhow::Result<()> {
    let store = crate::app::open_store(cfg)?;
    let s = store.lock().expect("store lock");
    let addons = s.addons()?;
    if addons.is_empty() {
        println!("설치된 애드온이 없다.");
        return Ok(());
    }
    for a in addons {
        println!("{} ({})", a.id, if a.enabled { "켜짐" } else { "꺼짐" });
        for v in s.addon_versions(&a.id)? {
            println!(
                "  {} {} · {}",
                v.version,
                v.status,
                v.installed_at.format("%Y-%m-%d %H:%M")
            );
        }
    }
    Ok(())
}

/// 점검에서 더 해 볼 것.
#[derive(Debug, Default, Clone)]
pub struct CheckOpts {
    /// 설정 값(JSON 객체).
    pub settings: Option<String>,
    /// 출구 프록시를 띄워 선언한 호스트로 나가게 한다(실제 네트워크).
    pub net: bool,
    /// 읽기 도구 하나를 불러 결과를 찍는다.
    pub call: Option<String>,
    pub args: Option<String>,
}

/// 패키지 점검. 통과하면 Ok.
pub async fn check_cmd(path: &Path, opts: &CheckOpts) -> anyhow::Result<()> {
    let settings = opts.settings.as_deref();
    let m = manifest::load(path).map_err(|e| anyhow::anyhow!(e))?;
    println!(
        "선언: {} {} · 도구 {}개 · 호스트 {}",
        m.id,
        m.version,
        m.tools.len(),
        m.hosts.join(", ")
    );
    let tmp = std::env::temp_dir().join(format!(
        "lucia-addon-check-{}",
        uuid::Uuid::new_v4().simple()
    ));
    let sdk = tmp.join("sdk");
    let data = tmp.join("data");
    std::fs::create_dir_all(&sdk)?;
    std::fs::create_dir_all(&data)?;
    std::fs::write(sdk.join(SDK_FILE), SDK_SOURCE)?;
    let result = run_check(path, &m, &sdk, &data, settings, opts).await;
    install::remove_tree(&tmp);
    result
}

async fn run_check(
    path: &Path,
    m: &manifest::Manifest,
    sdk: &Path,
    data: &Path,
    settings: Option<&str>,
    opts: &CheckOpts,
) -> anyhow::Result<()> {
    let package = std::fs::canonicalize(path)?;
    // 출구 프록시(--net): 데몬과 같은 검사로 띄우고, 선언한 호스트만 여는 애드온 통행증을 준다. 없으면 연결할 곳이
    // 없는 포트(1)를 준다: 런처는 그 포트 하나만 TCP로 열 수 있으니 애드온은 바깥에 나가지 못한다.
    let mut _pass = None;
    let (port, proxy) = if opts.net {
        let egress = Arc::new(crate::browser::egress::Egress::default());
        let net = crate::script::net::ScriptNet::new(crate::browser::proxy::Proxy::system(egress));
        let addr = net
            .clone()
            .serve(
                "127.0.0.1:0".parse()?,
                tokio_util::sync::CancellationToken::new(),
            )
            .await?;
        let pass = net.issue_allow(m.hosts.clone());
        let proxy = json!({
            "url": format!("http://127.0.0.1:{}", addr.port()),
            "username": "lucia",
            "password": pass.token(),
        });
        _pass = Some(pass);
        println!(
            "출구 프록시: 127.0.0.1:{} (열린 호스트: {})",
            addr.port(),
            m.hosts.join(", ")
        );
        (addr.port(), proxy)
    } else {
        (1, Value::Null)
    };
    let spec = sandbox::RunnerSpec::host_defaults(
        package,
        sdk.to_path_buf(),
        m.entry.clone(),
        data.to_path_buf(),
        port,
    )?;
    let given: Value = match settings {
        Some(s) => serde_json::from_str(s)?,
        None => json!({}),
    };
    let init = json!({
        "type": "init",
        "api": manifest::API,
        "addon": {"id": m.id, "name": m.name, "version": m.version},
        "settings": m.settings_with_defaults(&given),
        "secrets": {},
        "data_dir": data.to_string_lossy(),
        "proxy": proxy,
        "timezone": "Asia/Seoul",
        "tools": m.tools.iter().map(|t| t.name.clone()).collect::<Vec<_>>(),
    });
    let log = Arc::new(Mutex::new(VecDeque::new()));
    let proc = process::Proc::spawn(process::Launch {
        manifest: Arc::new(m.clone()),
        version: m.version.clone(),
        program: std::env::current_exe()?,
        args: vec![sandbox::SUBCOMMAND.into(), sandbox::spec_arg(&spec)],
        init,
        log: log.clone(),
    })?;
    let hello = proc.wait_hello(Duration::from_secs(15)).await;
    let hardening = proc.hardening.lock().expect("hardening").clone();
    println!(
        "격리: {}",
        hardening
            .as_ref()
            .map(Value::to_string)
            .unwrap_or_else(|| "보고 없음".into())
    );
    let mut failed = Vec::new();
    match hardening {
        Some(h) if sandbox::fully_hardened(&h) => {}
        _ => failed.push("격리를 다 걸지 못했다".to_owned()),
    }
    match &hello {
        None => failed.push("시작 인사(hello)가 15초 안에 오지 않았다".into()),
        Some(tools) => {
            let missing: Vec<&str> = m
                .tools
                .iter()
                .map(|t| t.name.as_str())
                .filter(|t| !tools.iter().any(|h| h == t))
                .collect();
            println!("시작 인사: 도구 {}개", tools.len());
            if !missing.is_empty() {
                failed.push(format!(
                    "선언했지만 처리 함수가 없는 도구: {}",
                    missing.join(", ")
                ));
            }
            if proc.ping(Duration::from_secs(5)).await {
                println!("생존 확인: 답함");
            } else {
                failed.push("생존 확인(ping)에 답하지 않았다".into());
            }
            if let Some(tool) = &opts.call {
                let args: Value = match &opts.args {
                    Some(a) => serde_json::from_str(a)?,
                    None => json!({}),
                };
                let timeout = m.tool(tool).map(|t| t.timeout()).unwrap_or(40);
                let frame = json!({"type": "invoke", "tool": tool, "phase": "read", "params": args,
                                   "context": {"initiator": "human"}});
                match proc.request(frame, Duration::from_secs(timeout)).await {
                    Ok(r) => {
                        println!(
                            "{tool}: ok={} text={}",
                            r.ok,
                            r.text.as_deref().unwrap_or("-")
                        );
                        if !r.data.is_null() {
                            println!("  data: {}", super::clip(&r.data.to_string(), 2000));
                        }
                        if let Some((code, msg)) = &r.error {
                            println!("  error: {code}: {msg}");
                            failed.push(format!("{tool} 실패"));
                        }
                    }
                    Err(e) => failed.push(format!("{tool}: {}", e.describe())),
                }
            }
        }
    }
    proc.stop(Duration::from_secs(5)).await;
    let note = proc
        .exit_note
        .lock()
        .expect("exit note")
        .clone()
        .unwrap_or_default();
    println!("끝냄: {note}");
    let lines: Vec<String> = log.lock().expect("log").iter().cloned().collect();
    if !lines.is_empty() {
        println!("로그(표준 오류) 마지막 줄:");
        for l in lines.iter().rev().take(15).rev() {
            println!("  {l}");
        }
    }
    if failed.is_empty() {
        println!("점검 통과");
        Ok(())
    } else {
        for f in &failed {
            println!("실패: {f}");
        }
        anyhow::bail!("애드온 점검 실패 {}건", failed.len())
    }
}
