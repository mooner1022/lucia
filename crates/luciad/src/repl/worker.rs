//! Code mode 워커(결정 0070): 모델이 쓴 JavaScript 프로그램 하나를 QuickJS로 돌린다.
//!
//! 데몬은 프로그램마다 `luciad repl-worker`를 자식 프로세스로 띄우고 표준 입출력의 줄로 주고받는다.
//! - 첫 줄: 데몬 → 워커 [`Init`](코드, 한도, 쓸 수 있는 프리미티브).
//! - 워커 → 데몬: `{"t":"call",…}`(프리미티브 호출), `{"t":"log",…}`(중간 출력), `{"t":"done",…}`(끝).
//! - 데몬 → 워커: [`Reply`](호출 하나의 결과).
//!
//! 엔진은 파일·프로세스·네트워크에 닿는 기능이 없다(QuickJS의 std·os 모듈을 넣지 않았다). 그래도 엔진의 결함으로
//! 빠져나갈 수 있으니, 프로세스는 시작하자마자 스스로를 묶는다([`harden`]): 새 권한 없음, 자원 한도(프로세스·파일
//! 만들기 금지, 메모리·CPU 상한), Landlock(파일 열기·네트워크·다른 프로세스에 신호 금지). 데몬은 시간을 넘기면
//! 이 프로세스를 죽인다(엔진이 멈춰도 끝낼 수 있게).

use std::cell::{Cell, RefCell};
use std::io::{BufRead, Write};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

use rquickjs::context::EvalOptions;
use rquickjs::promise::PromiseState;
use rquickjs::{
    CatchResultExt, CaughtError, Context, Ctx, Function, Object, Persistent, Promise, Runtime,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// 하위 명령 이름. `main`이 tokio를 띄우기 전에 이것으로 갈라진다.
pub const SUBCOMMAND: &str = "repl-worker";

const PRELUDE: &str = include_str!("prelude.js");
/// 오류 위치에서 프렐류드의 줄을 가려내는 이름. 프로그램은 `program.js`다.
const PRELUDE_NAME: &str = "lucia-prelude.js";

/// 첫 줄(설정) 크기 상한. 코드 상한(데몬이 먼저 본다)보다 넉넉하다.
const INIT_MAX_BYTES: u64 = 1024 * 1024;
/// 데몬의 답 한 줄 크기 상한. 데몬이 결과를 이보다 작게 자른다.
const REPLY_MAX_BYTES: u64 = 24 * 1024 * 1024;

/// 데몬 → 워커 첫 줄.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Init {
    pub code: String,
    pub memory_bytes: usize,
    pub stack_bytes: usize,
    /// 데몬을 기다리지 않고 계산만 이어 할 수 있는 시간(밀리초). 넘으면 멈춘다(끝나지 않는 반복).
    pub slice_ms: u64,
    /// 프로그램 전체 상한(밀리초). 데몬이 프로세스를 따로 끝내지만, 계산 중이면 워커도 스스로 멈춘다.
    pub hard_ms: u64,
    /// `tools.<이름>`으로 부를 수 있는 도구.
    pub tools: Vec<String>,
    /// `$`(셸 명령)가 있는가.
    pub shell: bool,
    /// `file`·`edit`·`write`가 있는가.
    pub files: bool,
}

/// 데몬 → 워커: 호출 하나의 결과. `ok`가 거짓이면 `value`는 `{name, message}`(프로그램에서 예외가 된다).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Reply {
    pub id: u64,
    pub ok: bool,
    pub value: Value,
}

/// 잡히지 않은 예외.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JsError {
    pub name: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub stack: String,
}

impl JsError {
    fn new(name: &str, message: impl Into<String>) -> Self {
        Self {
            name: name.to_owned(),
            message: message.into(),
            stack: String::new(),
        }
    }
}

/// 끝난 프로그램의 값: `kind`는 `text`(글 하나), `json`, `undefined`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Completion {
    pub kind: String,
    pub text: String,
}

/// 계산 시간 재기: 데몬을 기다리다 돌아올 때마다 조각을 새로 잰다.
struct Clock {
    start: Instant,
    slice_start_ms: AtomicU64,
    slice_ms: u64,
    hard_ms: u64,
    fired: AtomicBool,
}

impl Clock {
    fn elapsed_ms(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }

    fn resume(&self) {
        self.slice_start_ms
            .store(self.elapsed_ms(), Ordering::Relaxed);
    }

    fn should_stop(&self) -> bool {
        let now = self.elapsed_ms();
        let stop = now.saturating_sub(self.slice_start_ms.load(Ordering::Relaxed)) > self.slice_ms
            || now > self.hard_ms;
        if stop {
            self.fired.store(true, Ordering::Relaxed);
        }
        stop
    }

    fn timeout(&self) -> JsError {
        if self.elapsed_ms() > self.hard_ms {
            JsError::new(
                "TimeoutError",
                format!("프로그램 시간 한도({}초)를 넘었다", self.hard_ms / 1000),
            )
        } else {
            JsError::new(
                "TimeoutError",
                format!(
                    "도구를 부르지 않는 계산이 {}초 넘게 이어져 멈췄다(끝나지 않는 반복일 수 있다)",
                    self.slice_ms / 1000
                ),
            )
        }
    }
}

/// 프로그램 하나를 돌린다. 끝을 알리는 줄(`done`)까지 `out`에 쓴다.
pub fn run(init: Init, input: &mut dyn BufRead, out: &mut dyn Write) {
    let line = match execute(&init, input, out) {
        Ok(c) => json!({"t": "done", "ok": true, "kind": c.kind, "text": c.text}),
        Err(e) => json!({"t": "done", "ok": false, "error": e}),
    };
    let _ = writeln!(out, "{line}");
    let _ = out.flush();
}

fn caught(err: CaughtError<'_>, memory_full: bool) -> JsError {
    match err {
        CaughtError::Exception(ex) => {
            let name = ex
                .get::<_, Option<String>>("name")
                .ok()
                .flatten()
                .unwrap_or_else(|| "Error".to_owned());
            // 프렐류드 안의 줄은 모델에게 쓸모가 없다: 프로그램의 줄만 남긴다.
            let stack: String = ex
                .stack()
                .unwrap_or_default()
                .lines()
                .filter(|l| !l.contains(PRELUDE_NAME))
                .take(6)
                .collect::<Vec<_>>()
                .join("\n");
            JsError {
                name,
                message: ex.message().unwrap_or_default(),
                stack,
            }
        }
        CaughtError::Value(v) => {
            if (v.is_null() || v.is_undefined()) && memory_full {
                return JsError::new("MemoryError", "메모리 한도를 넘었다");
            }
            let text = v
                .ctx()
                .json_stringify(v.clone())
                .ok()
                .flatten()
                .and_then(|s| s.to_string().ok())
                .unwrap_or_else(|| format!("{v:?}"));
            JsError::new("Thrown", text.chars().take(2000).collect::<String>())
        }
        CaughtError::Error(e) => JsError::new("InternalError", e.to_string()),
    }
}

fn memory_full(rt: &Runtime, limit: usize) -> bool {
    let usage = rt.memory_usage();
    usage.malloc_size as usize >= limit.saturating_sub(limit / 16)
}

fn flush(outbox: &RefCell<Vec<String>>, out: &mut dyn Write) -> Result<(), JsError> {
    let lines: Vec<String> = outbox.borrow_mut().drain(..).collect();
    for line in lines {
        writeln!(out, "{line}")
            .map_err(|e| JsError::new("Aborted", format!("데몬에 쓰지 못했다: {e}")))?;
    }
    out.flush()
        .map_err(|e| JsError::new("Aborted", format!("데몬에 쓰지 못했다: {e}")))
}

/// 첫 줄을 넘는 줄을 읽는다(상한까지).
fn read_line(input: &mut dyn BufRead, max: u64) -> std::io::Result<Option<String>> {
    let mut buf = Vec::new();
    let n = std::io::Read::take(&mut *input, max + 1).read_until(b'\n', &mut buf)?;
    if n == 0 {
        return Ok(None);
    }
    if buf.len() as u64 > max {
        return Err(std::io::Error::other("줄이 너무 길다"));
    }
    Ok(Some(String::from_utf8_lossy(&buf).into_owned()))
}

fn execute(
    init: &Init,
    input: &mut dyn BufRead,
    out: &mut dyn Write,
) -> Result<Completion, JsError> {
    let internal = |e: rquickjs::Error| JsError::new("InternalError", e.to_string());
    let rt = Runtime::new().map_err(internal)?;
    rt.set_memory_limit(init.memory_bytes);
    rt.set_max_stack_size(init.stack_bytes);
    let clock = Arc::new(Clock {
        start: Instant::now(),
        slice_start_ms: AtomicU64::new(0),
        slice_ms: init.slice_ms,
        hard_ms: init.hard_ms,
        fired: AtomicBool::new(false),
    });
    {
        let clock = clock.clone();
        rt.set_interrupt_handler(Some(Box::new(move || clock.should_stop())));
    }
    let ctx = Context::full(&rt).map_err(internal)?;
    let outbox: Rc<RefCell<Vec<String>>> = Rc::default();
    let outstanding = Rc::new(Cell::new(0usize));

    let setup = ctx.with(|ctx: Ctx<'_>| -> Result<(Persistent<Function<'static>>, Persistent<Promise<'static>>), JsError> {
        let calls = outbox.clone();
        let count = outstanding.clone();
        let send_call = Function::new(ctx.clone(), move |line: String| {
            count.set(count.get() + 1);
            calls.borrow_mut().push(line);
        })
        .map_err(internal)?;
        let logs = outbox.clone();
        let send_log = Function::new(ctx.clone(), move |text: String| {
            logs.borrow_mut()
                .push(json!({"t": "log", "text": text}).to_string());
        })
        .map_err(internal)?;
        let config = Object::new(ctx.clone()).map_err(internal)?;
        config.set("tools", init.tools.clone()).map_err(internal)?;
        config.set("shell", init.shell).map_err(internal)?;
        config.set("files", init.files).map_err(internal)?;
        let mut prelude_opts = EvalOptions::default();
        prelude_opts.global = true;
        prelude_opts.strict = true;
        prelude_opts.filename = Some(PRELUDE_NAME.to_owned());
        let factory: Function = ctx
            .eval_with_options(PRELUDE, prelude_opts)
            .catch(&ctx)
            .map_err(|e| caught(e, false))?;
        let api: Object = factory
            .call((send_call, send_log, config))
            .catch(&ctx)
            .map_err(|e| caught(e, false))?;
        let settle: Function = api.get("settle").map_err(internal)?;
        let run: Function = api.get("run").map_err(internal)?;
        let mut opts = EvalOptions::default();
        opts.global = true;
        opts.strict = false;
        // 최상위 await: 마지막 식의 값을 `{value}`로 주는 약속이 된다.
        opts.promise = true;
        opts.backtrace_barrier = true;
        opts.filename = Some("program.js".to_owned());
        let evaluated: Promise = ctx
            .eval_with_options(init.code.as_str(), opts)
            .catch(&ctx)
            .map_err(|e| caught(e, false))?;
        let main: Promise = run
            .call((evaluated,))
            .catch(&ctx)
            .map_err(|e| caught(e, false))?;
        Ok((Persistent::save(&ctx, settle), Persistent::save(&ctx, main)))
    });
    let (settle, main) = setup.map_err(|e| {
        if clock.fired.load(Ordering::Relaxed) {
            clock.timeout()
        } else {
            e
        }
    })?;

    loop {
        clock.resume();
        loop {
            match rt.execute_pending_job() {
                Ok(true) => {}
                Ok(false) => break,
                Err(_) => {
                    if clock.fired.load(Ordering::Relaxed) {
                        return Err(clock.timeout());
                    }
                    if memory_full(&rt, init.memory_bytes) {
                        return Err(JsError::new("MemoryError", "메모리 한도를 넘었다"));
                    }
                    return Err(JsError::new(
                        "InternalError",
                        "비동기 작업을 돌리다 잡히지 않는 오류가 났다",
                    ));
                }
            }
        }
        flush(&outbox, out)?;
        let full = memory_full(&rt, init.memory_bytes);
        let state = ctx.with(|ctx| -> Result<Option<Completion>, JsError> {
            let p = main.clone().restore(&ctx).map_err(internal)?;
            match p.state() {
                PromiseState::Pending => Ok(None),
                PromiseState::Resolved => {
                    let text: String = match p.result::<String>() {
                        Some(Ok(t)) => t,
                        Some(Err(e)) => return Err(internal(e)),
                        None => return Ok(None),
                    };
                    serde_json::from_str::<Completion>(&text)
                        .map(Some)
                        .map_err(|e| JsError::new("InternalError", e.to_string()))
                }
                PromiseState::Rejected => match p.result::<rquickjs::Value>() {
                    Some(r) => match r.catch(&ctx) {
                        Ok(v) => Err(JsError::new("Thrown", format!("{v:?}"))),
                        Err(e) => Err(caught(e, full)),
                    },
                    None => Ok(None),
                },
            }
        });
        if let Some(done) = state? {
            return Ok(done);
        }
        if outstanding.get() == 0 {
            return Err(JsError::new(
                "DeadlockError",
                "프로그램이 끝나지 않는 약속을 기다린다(걸어 둔 호출이 없다)",
            ));
        }
        let line = match read_line(input, REPLY_MAX_BYTES) {
            Ok(Some(line)) => line,
            Ok(None) => return Err(JsError::new("Aborted", "데몬이 연결을 끊었다")),
            Err(e) => {
                return Err(JsError::new(
                    "Aborted",
                    format!("데몬의 답을 읽지 못했다: {e}"),
                ));
            }
        };
        let reply: Reply = serde_json::from_str(&line).map_err(|e| {
            JsError::new("InternalError", format!("데몬의 답을 해석하지 못했다: {e}"))
        })?;
        outstanding.set(outstanding.get().saturating_sub(1));
        clock.resume();
        let settled = ctx.with(|ctx| -> Result<(), JsError> {
            let f = settle.clone().restore(&ctx).map_err(internal)?;
            f.call::<_, ()>((reply.id, reply.ok, reply.value.to_string()))
                .catch(&ctx)
                .map_err(|e| caught(e, false))
        });
        if let Err(e) = settled {
            return Err(if clock.fired.load(Ordering::Relaxed) {
                clock.timeout()
            } else {
                e
            });
        }
    }
}

/// 이 프로세스를 묶는다. 무엇이 걸렸는지 돌려준다(데몬이 기록한다). 어느 하나가 안 되어도 나머지는 건다.
pub fn harden() -> Value {
    // SAFETY: 고정 인자로 prctl(2)을 부른다. 이 프로세스와 자식이 새 권한(setuid 등)을 얻지 못하게 한다.
    let no_new_privs = unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) } == 0;
    let limit = |resource: libc::__rlimit_resource_t, value: u64| -> bool {
        let r = libc::rlimit {
            rlim_cur: value,
            rlim_max: value,
        };
        // SAFETY: 살아 있는 rlimit 구조체의 주소로 setrlimit(2)을 부른다.
        unsafe { libc::setrlimit(resource, &r) == 0 }
    };
    // 표준 출력이 파이프(데몬)일 때만 파일 크기 0을 건다. 파일로 돌려 둔 표준 출력(손으로 시험할 때)에 걸면 첫 줄에서
    // 죽는다.
    let stdout_is_pipe = {
        // SAFETY: 0으로 채운 stat 구조체에 fstat(2)을 부른다. fd 1은 이 프로세스의 것이다.
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        unsafe { libc::fstat(1, &mut st) == 0 && (st.st_mode & libc::S_IFMT) == libc::S_IFIFO }
    };
    let rlimits = [
        // 코어 덤프에 프로그램의 자료가 남지 않게.
        limit(libc::RLIMIT_CORE, 0),
        // 파일을 키우지 못한다(표준 출력인 파이프는 상관없다).
        !stdout_is_pipe || limit(libc::RLIMIT_FSIZE, 0),
        // 새 프로세스·스레드를 만들지 못한다.
        limit(libc::RLIMIT_NPROC, 0),
        limit(libc::RLIMIT_NOFILE, 16),
        // 엔진의 메모리 한도와 따로 두는 바깥 울타리.
        limit(libc::RLIMIT_AS, 1 << 30),
        // 순수 계산 시간 상한(기다리는 시간은 세지 않는다).
        limit(libc::RLIMIT_CPU, 900),
    ]
    .iter()
    .all(|ok| *ok);
    json!({
        "no_new_privs": no_new_privs,
        "rlimits": rlimits,
        "landlock": landlock_all(),
    })
}

/// 파일 접근, TCP 연결·열기, 추상 유닉스 소켓·신호를 모두 막는다. 허용 규칙은 하나도 두지 않는다.
fn landlock_all() -> String {
    use landlock::{ABI, Access, AccessFs, AccessNet, Ruleset, RulesetAttr, RulesetStatus, Scope};
    let abi = ABI::V6;
    let status = Ruleset::default()
        .handle_access(AccessFs::from_all(abi))
        .and_then(|r| r.handle_access(AccessNet::from_all(abi)))
        .and_then(|r| r.scope(Scope::from_all(abi)))
        .and_then(|r| r.create())
        .and_then(|r| r.restrict_self());
    match status {
        Ok(s) => match s.ruleset {
            RulesetStatus::FullyEnforced => "full".into(),
            RulesetStatus::PartiallyEnforced => "partial".into(),
            RulesetStatus::NotEnforced => "none".into(),
        },
        Err(e) => format!("error: {e}"),
    }
}

/// `luciad repl-worker`: 스스로를 묶고, 준비됐다고 알리고, 첫 줄을 받아 프로그램을 돌린다.
pub fn process_main() -> anyhow::Result<()> {
    let hardening = harden();
    let stdin = std::io::stdin();
    let mut input = stdin.lock();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    writeln!(out, "{}", json!({"t": "ready", "hardening": hardening}))?;
    out.flush()?;
    let Some(line) = read_line(&mut input, INIT_MAX_BYTES)? else {
        return Ok(());
    };
    let init: Init = serde_json::from_str(&line)?;
    run(init, &mut input, &mut out);
    Ok(())
}
