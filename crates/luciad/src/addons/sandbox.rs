//! 애드온 런처(제안 `docs/proposals/addons.md` 4.6): 애드온 프로세스를 묶은 뒤 python3으로 바뀐다.
//!
//! 데몬은 애드온마다 `luciad addon-runner <설정 JSON>`을 띄운다. 런처는 아무 스레드도 만들기 전에 스스로를 묶고
//! (`main`이 tokio보다 먼저 갈라진다) 같은 프로세스에서 python3을 실행한다(`execve`). 묶음은 실행 뒤에도 남는다.
//!
//! 애드온은 데몬과 같은 사용자로 돈다. 이 사용자는 `docker`·`lxd` 그룹일 수 있어 유닉스 소켓 하나가 곧 root다.
//! 그래서 겹으로 막는다.
//! - **새 권한 없음**(`PR_SET_NO_NEW_PRIVS`): setuid 프로그램(sudo 등)으로 권한을 얻지 못한다. seccomp·Landlock의 조건이다.
//! - **Landlock 파일**: 읽기는 런타임(`read_paths`)·패키지·SDK, 읽고 쓰기는 데이터 디렉터리, 실행은 python3과 로더뿐이다.
//!   그 밖의 파일(데몬의 자격 증명·저장소, `/proc`의 다른 프로세스)은 열지 못한다.
//! - **Landlock 네트워크**: TCP 연결은 출구 프록시 포트 하나, 듣기(bind)는 없다.
//! - **Landlock 범위**: 묶음 밖의 프로세스에 신호를 보내거나 추상 유닉스 소켓에 붙지 못한다.
//! - **seccomp**: Landlock은 경로 유닉스 소켓(`/var/run/docker.sock`)과 UDP를 막지 못하므로 소켓은 IPv4·IPv6 TCP만
//!   만든다(`socketpair`는 둔다: asyncio가 쓴다). 새 프로세스(fork, 스레드가 아닌 clone), ptrace, io_uring(소켓 검사를
//!   돌아간다), 이름공간·마운트·bpf·커널 키 같은 것도 막는다. clone3은 ENOSYS로 답해 glibc가 clone으로 스레드를 만들게 한다.
//! - **자원 한도**: 코어 덤프 없음, 열린 파일, 주소 공간, 파일 크기. `RLIMIT_NPROC`는 쓰지 않는다(사용자 전체 수라
//!   스레드까지 막는다. 새 프로세스는 seccomp가 막는다).
//!
//! 무엇이 걸렸는지는 표준 오류의 첫 줄(`{"t":"hardening",…}`)로 알린다. 하나라도 걸리지 않으면 python3을 실행하지 않고
//! 끝난다(fail-closed). 시험·점검이 일부러 약하게 띄우는 길은 없다.

use std::ffi::OsString;
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// 하위 명령 이름. `main`이 tokio를 띄우기 전에 이것으로 갈라진다.
pub const SUBCOMMAND: &str = "addon-runner";

/// python3이 패키지를 돌리기 전에 경로를 잡는 짧은 코드. 인자: 패키지, SDK 디렉터리, 진입 파일(패키지 안 상대 경로).
pub(crate) const BOOTSTRAP: &str = "import sys, runpy\n\
pkg, sdk, entry = sys.argv[1], sys.argv[2], sys.argv[3]\n\
sys.argv = [entry]\n\
sys.path[:0] = [sdk, pkg + '/vendor', pkg + '/src', pkg]\n\
runpy.run_path(pkg + '/' + entry, run_name='__main__')\n";

/// 데몬 → 런처 설정(명령줄의 JSON 하나). 비밀은 여기에 없다(표준 입력의 `init`으로 간다).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunnerSpec {
    /// python3의 실제 경로(링크를 푼 것).
    pub python: PathBuf,
    /// 설치본 디렉터리(읽기만).
    pub package: PathBuf,
    /// 데몬이 주는 SDK(`lucia_addon.py`)가 든 디렉터리(읽기만).
    pub sdk: PathBuf,
    /// 패키지 안의 진입 파일(상대 경로).
    pub entry: String,
    /// 읽고 쓰는 데이터 디렉터리. `HOME`도 여기다.
    pub data: PathBuf,
    /// TCP로 붙을 수 있는 유일한 포트(데몬 출구 프록시, 루프백).
    pub proxy_port: u16,
    /// 읽기만 하는 런타임 경로(표준 라이브러리, 공유 라이브러리, 인증서, 시간대).
    pub read_paths: Vec<PathBuf>,
    /// 실행할 수 있는 파일(python3과 동적 로더).
    pub exec_paths: Vec<PathBuf>,
    /// 주소 공간 상한(바이트).
    pub address_space: u64,
    /// 열린 파일 상한.
    pub open_files: u64,
    /// 파일 하나의 크기 상한(바이트).
    pub file_size: u64,
}

impl RunnerSpec {
    /// 이 호스트의 python3으로 기본 런타임 경로를 채운다. 없는 경로는 뺀다.
    pub fn host_defaults(
        package: PathBuf,
        sdk: PathBuf,
        entry: String,
        data: PathBuf,
        proxy_port: u16,
    ) -> anyhow::Result<Self> {
        let python = which_python()?;
        let mut read_paths: Vec<PathBuf> = [
            "/usr",
            "/lib",
            "/lib64",
            "/etc/ssl",
            "/etc/ca-certificates",
            "/etc/ld.so.cache",
            "/etc/localtime",
            "/etc/timezone",
        ]
        .iter()
        .map(PathBuf::from)
        .filter(|p| p.exists())
        .collect();
        // 데이터 디렉터리가 /usr 아래일 리는 없지만, 읽기 목록에 겹쳐도 해가 없다.
        read_paths.dedup();
        let mut exec_paths = vec![python.clone()];
        for loader in ["/lib64/ld-linux-x86-64.so.2", "/lib/ld-linux-aarch64.so.1"] {
            if let Ok(real) = std::fs::canonicalize(loader) {
                exec_paths.push(PathBuf::from(loader));
                exec_paths.push(real);
            }
        }
        Ok(Self {
            python,
            package,
            sdk,
            entry,
            data,
            proxy_port,
            read_paths,
            exec_paths,
            address_space: 2 << 30,
            open_files: 256,
            file_size: 256 << 20,
        })
    }
}

/// `python3`의 실제 경로.
pub fn which_python() -> anyhow::Result<PathBuf> {
    for candidate in ["/usr/bin/python3", "/usr/local/bin/python3", "/bin/python3"] {
        if let Ok(real) = std::fs::canonicalize(candidate) {
            return Ok(real);
        }
    }
    anyhow::bail!("python3을 찾지 못했다(/usr/bin/python3)")
}

/// `luciad addon-runner <설정 JSON>`: 묶고, 알리고, python3으로 바뀐다. 돌아오면 실패다.
pub fn process_main() -> anyhow::Result<()> {
    let spec_text = std::env::args_os()
        .nth(2)
        .ok_or_else(|| anyhow::anyhow!("설정 인자가 없다"))?;
    let spec: RunnerSpec = serde_json::from_slice(spec_text.as_bytes())?;
    let report = harden(&spec);
    eprintln!("{}", json!({"t": "hardening", "report": report}));
    if !fully_hardened(&report) {
        anyhow::bail!("묶기가 다 걸리지 않아 애드온을 실행하지 않는다: {report}");
    }
    let err = std::process::Command::new(&spec.python)
        .arg0("python3")
        .args(["-I", "-u", "-X", "utf8", "-c", BOOTSTRAP])
        .arg(&spec.package)
        .arg(&spec.sdk)
        .arg(&spec.entry)
        .env_clear()
        .env("HOME", &spec.data)
        .env("LANG", "C.UTF-8")
        .env("LC_ALL", "C.UTF-8")
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .env("PYTHONIOENCODING", "utf-8")
        .current_dir(&spec.data)
        .exec();
    Err(anyhow::anyhow!("python3을 실행하지 못했다: {err}"))
}

/// 모든 장치가 걸렸는가.
pub fn fully_hardened(report: &Value) -> bool {
    report["no_new_privs"] == true
        && report["rlimits"] == true
        && report["landlock"] == "full"
        && report["seccomp"] == true
        && report["x32"] == false
}

/// 이 프로세스를 묶는다. 무엇이 걸렸는지 돌려준다. 어느 하나가 안 되어도 나머지는 건다.
pub fn harden(spec: &RunnerSpec) -> Value {
    // SAFETY: 고정 인자로 prctl(2)을 부른다.
    let no_new_privs = unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) } == 0;
    let limit = |resource: libc::__rlimit_resource_t, value: u64| -> bool {
        let r = libc::rlimit {
            rlim_cur: value,
            rlim_max: value,
        };
        // SAFETY: 살아 있는 rlimit 구조체의 주소로 setrlimit(2)을 부른다.
        unsafe { libc::setrlimit(resource, &r) == 0 }
    };
    let rlimits = [
        limit(libc::RLIMIT_CORE, 0),
        limit(libc::RLIMIT_NOFILE, spec.open_files),
        limit(libc::RLIMIT_AS, spec.address_space),
        limit(libc::RLIMIT_FSIZE, spec.file_size),
    ]
    .iter()
    .all(|ok| *ok);
    let landlock = landlock(spec);
    // x32 ABI가 켜진 커널에서는 시스템 호출 번호에 0x40000000을 더해 seccomp 규칙(번호로 거른다)을 돌아갈 수 있다.
    // 그런 커널이면 실행하지 않는다(이 호스트의 커널은 x32를 넣지 않았다).
    let x32 = x32_enabled();
    let seccomp = match seccomp() {
        Ok(()) => Value::Bool(true),
        Err(e) => Value::String(format!("error: {e}")),
    };
    json!({
        "no_new_privs": no_new_privs,
        "rlimits": rlimits,
        "landlock": landlock,
        "seccomp": seccomp,
        "x32": x32,
    })
}

/// 커널이 x32 시스템 호출을 받는가(getpid의 x32 번호가 ENOSYS가 아니면).
fn x32_enabled() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        // SAFETY: 인자 없는 getpid를 x32 번호로 부른다. 부작용이 없다.
        let r = unsafe { libc::syscall(0x4000_0000 | libc::SYS_getpid) };
        !(r == -1 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ENOSYS))
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        false
    }
}

/// Landlock 규칙을 건다. 다룰 접근은 이 크레이트가 아는 가장 높은 판(ABI 6)의 전부이고, 커널이 그만 못하면
/// `partial`이 된다(그러면 실행하지 않는다).
fn landlock(spec: &RunnerSpec) -> String {
    use landlock::{
        ABI, Access, AccessFs, AccessNet, NetPort, PathBeneath, PathFd, Ruleset, RulesetAttr,
        RulesetCreatedAttr, RulesetStatus, Scope,
    };
    let abi = ABI::V6;
    let read = AccessFs::ReadFile | AccessFs::ReadDir;
    // 데이터 디렉터리: 파일·디렉터리 만들기·지우기·쓰기·자르기. 소켓·파이프·장치·링크 만들기와 실행은 없다.
    let write = read
        | AccessFs::WriteFile
        | AccessFs::RemoveFile
        | AccessFs::RemoveDir
        | AccessFs::MakeReg
        | AccessFs::MakeDir
        | AccessFs::Truncate;
    // 파일에 디렉터리 전용 권한(ReadDir 등)을 주면 크레이트가 그 권한을 떼고 "partial"이 된다. 파일이면 파일 권한만.
    let file_only = AccessFs::from_file(abi);
    let rule = |path: &Path,
                access: landlock::BitFlags<AccessFs>|
     -> Result<PathBeneath<PathFd>, String> {
        let access = if path.is_dir() {
            access
        } else {
            access & file_only
        };
        PathFd::new(path)
            .map(|fd| PathBeneath::new(fd, access))
            .map_err(|e| format!("{}: {e}", path.display()))
    };
    let build = || -> Result<RulesetStatus, String> {
        let mut created = Ruleset::default()
            .handle_access(AccessFs::from_all(abi))
            .and_then(|r| r.handle_access(AccessNet::from_all(abi)))
            .and_then(|r| r.scope(Scope::from_all(abi)))
            .and_then(|r| r.create())
            .map_err(|e| e.to_string())?;
        for path in spec.read_paths.iter().chain([&spec.package, &spec.sdk]) {
            created = created
                .add_rule(rule(path, read)?)
                .map_err(|e| e.to_string())?;
        }
        for path in &spec.exec_paths {
            created = created
                .add_rule(rule(path, AccessFs::Execute | AccessFs::ReadFile)?)
                .map_err(|e| e.to_string())?;
        }
        created = created
            .add_rule(rule(&spec.data, write)?)
            .map_err(|e| e.to_string())?;
        // /dev/null(쓰기·읽기)과 /dev/urandom(읽기). 다른 장치는 없다.
        for (path, access) in [
            ("/dev/null", AccessFs::ReadFile | AccessFs::WriteFile),
            ("/dev/urandom", AccessFs::ReadFile.into()),
        ] {
            if Path::new(path).exists() {
                created = created
                    .add_rule(rule(Path::new(path), access)?)
                    .map_err(|e| e.to_string())?;
            }
        }
        created = created
            .add_rule(NetPort::new(spec.proxy_port, AccessNet::ConnectTcp))
            .map_err(|e| e.to_string())?;
        created
            .restrict_self()
            .map(|s| s.ruleset)
            .map_err(|e| e.to_string())
    };
    match build() {
        Ok(RulesetStatus::FullyEnforced) => "full".into(),
        Ok(RulesetStatus::PartiallyEnforced) => "partial".into(),
        Ok(RulesetStatus::NotEnforced) => "none".into(),
        Err(e) => format!("error: {e}"),
    }
}

/// seccomp 필터 둘을 건다(둘 다 지나야 한다). 하나는 막을 것에 EPERM, 하나는 clone3에 ENOSYS.
fn seccomp() -> anyhow::Result<()> {
    use seccompiler::{
        BpfProgram, SeccompAction, SeccompCmpArgLen as Len, SeccompCmpOp as Op,
        SeccompCondition as Cond, SeccompFilter, SeccompRule, TargetArch,
    };
    use std::collections::BTreeMap;

    let arch: TargetArch = std::env::consts::ARCH
        .try_into()
        .map_err(|e| anyhow::anyhow!("seccomp 대상 아키텍처: {e:?}"))?;
    let cond = |arg: u8, op: Op, value: u64| Cond::new(arg, Len::Qword, op, value);
    let one = |c: Result<Cond, seccompiler::BackendError>| -> anyhow::Result<SeccompRule> {
        Ok(SeccompRule::new(vec![c?])?)
    };

    let mut deny: BTreeMap<i64, Vec<SeccompRule>> = BTreeMap::new();
    // socket(domain, type, …): IPv4·IPv6의 TCP만. domain이 2도 10도 아니면, 또는 type의 아래 4비트가 1(STREAM)이 아니면.
    let mut socket_rules = vec![
        one(cond(0, Op::Lt, libc::AF_INET as u64))?,
        SeccompRule::new(vec![
            cond(0, Op::Gt, libc::AF_INET as u64)?,
            cond(0, Op::Lt, libc::AF_INET6 as u64)?,
        ])?,
        one(cond(0, Op::Gt, libc::AF_INET6 as u64))?,
    ];
    for kind in 0..16u64 {
        if kind != libc::SOCK_STREAM as u64 {
            socket_rules.push(one(cond(1, Op::MaskedEq(0xf), kind))?);
        }
    }
    deny.insert(libc::SYS_socket, socket_rules);
    // 스레드가 아닌 clone(새 프로세스).
    deny.insert(
        libc::SYS_clone,
        vec![one(cond(0, Op::MaskedEq(libc::CLONE_THREAD as u64), 0))?],
    );
    for nr in [
        libc::SYS_fork,
        libc::SYS_vfork,
        libc::SYS_ptrace,
        libc::SYS_process_vm_readv,
        libc::SYS_process_vm_writev,
        libc::SYS_io_uring_setup,
        libc::SYS_io_uring_enter,
        libc::SYS_io_uring_register,
        libc::SYS_unshare,
        libc::SYS_setns,
        libc::SYS_mount,
        libc::SYS_umount2,
        libc::SYS_pivot_root,
        libc::SYS_chroot,
        libc::SYS_bpf,
        libc::SYS_perf_event_open,
        libc::SYS_keyctl,
        libc::SYS_add_key,
        libc::SYS_request_key,
        libc::SYS_userfaultfd,
        libc::SYS_open_by_handle_at,
        libc::SYS_name_to_handle_at,
        libc::SYS_kexec_load,
        libc::SYS_init_module,
        libc::SYS_finit_module,
        libc::SYS_delete_module,
        libc::SYS_pidfd_getfd,
        libc::SYS_kcmp,
        libc::SYS_personality,
        libc::SYS_syslog,
        libc::SYS_acct,
        libc::SYS_swapon,
        libc::SYS_swapoff,
        libc::SYS_reboot,
        libc::SYS_mknod,
        libc::SYS_mknodat,
    ] {
        deny.insert(nr, vec![]);
    }
    let deny_filter = SeccompFilter::new(
        deny,
        SeccompAction::Allow,
        SeccompAction::Errno(libc::EPERM as u32),
        arch,
    )?;
    let clone3_filter = SeccompFilter::new(
        BTreeMap::from([(libc::SYS_clone3, vec![])]),
        SeccompAction::Allow,
        SeccompAction::Errno(libc::ENOSYS as u32),
        arch,
    )?;
    for filter in [clone3_filter, deny_filter] {
        let program: BpfProgram = filter.try_into()?;
        seccompiler::apply_filter(&program)?;
    }
    Ok(())
}

/// 명령줄 인자로 쓸 설정 JSON.
pub fn spec_arg(spec: &RunnerSpec) -> OsString {
    OsString::from(serde_json::to_string(spec).unwrap_or_default())
}

/// 표준 오류 첫 줄의 묶음 보고를 읽는다.
pub fn parse_hardening_line(line: &str) -> Option<Value> {
    let v: Value = serde_json::from_str(line).ok()?;
    (v["t"] == "hardening").then(|| v["report"].clone())
}
