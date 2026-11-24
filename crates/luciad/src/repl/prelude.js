// Code mode 프렐류드(결정 0070). 워커가 모델이 쓴 프로그램보다 먼저 돌린다.
//
// 프로그램이 바깥에 닿는 길은 여기서 만든 프리미티브뿐이다. 모두 비동기이고, 호출은 데몬에 한 줄로 묻고 한 줄로
// 답을 받는다(브리지). 권한 확인·훅·승인은 데몬이 직접 호출과 같은 경로로 한다. 이 파일은 그 모양만 만든다.
// - $`명령 ${값}`: 상주 VM의 셸 명령 한 번. 끼워 넣는 값은 인자 하나씩 작은따옴표로 감싼다. 안전하게 넣을 수 없는
//   값(NUL이 든 글, 객체, 함수, undefined 등)이면 아무것도 실행하지 않고 InterpolationError를 던진다.
// - file(경로).text(), edit(경로, 옛 글, 새 글), write(경로, 내용): 작업 공간의 파일.
// - tools.<이름>(인자): 이 실행에서 쓸 수 있는 Lucia 도구.
// - 마지막 식의 값이 모델에게 가는 유일한 값이다. 그 안에 아직 끝나지 않은 비동기 값·명령 핸들이 있으면 끝까지
//   기다려 풀고, 구조를 지키는 글(JSON)로 바꾼다.
"use strict";
(function (sendCall, sendLog, config) {
  const pending = new Map();
  const inflight = new Set();
  let nextId = 1;

  function named(Base, name) {
    const C = class extends Base {
      constructor(message, extra) {
        super(message);
        if (extra && typeof extra === "object") Object.assign(this, extra);
      }
    };
    Object.defineProperty(C, "name", { value: name });
    Object.defineProperty(C.prototype, "name", { value: name, writable: true, configurable: true });
    return C;
  }
  // 거부·실패는 프로그램 안에서 잡을 수 있는 예외로 던진다(명세 8.2).
  const ToolError = named(Error, "ToolError");
  const PermissionDenied = named(Error, "PermissionDenied");
  const HookFailed = named(Error, "HookFailed");
  const HookIncomplete = named(Error, "HookIncomplete");
  const CommandError = named(Error, "CommandError");
  const InterpolationError = named(TypeError, "InterpolationError");
  const ERRORS = { ToolError, PermissionDenied, HookFailed, HookIncomplete, CommandError, InterpolationError };

  function host(kind, body) {
    const id = nextId++;
    let entry;
    const promise = new Promise((resolve, reject) => {
      entry = { resolve, reject };
    });
    pending.set(id, entry);
    // 기다리지 않은 호출도 끝까지 간다: 프로그램이 끝나기 전에 모두 기다린다(drain).
    const tracked = promise.then(
      () => {},
      () => {},
    );
    inflight.add(tracked);
    tracked.then(() => inflight.delete(tracked));
    sendCall(JSON.stringify(Object.assign({ t: "call", id, kind }, body)));
    return promise;
  }

  function settle(id, ok, json) {
    const entry = pending.get(id);
    if (!entry) return;
    pending.delete(id);
    const value = JSON.parse(json);
    if (ok) {
      entry.resolve(value);
      return;
    }
    const Cls = (value && ERRORS[value.name]) || ToolError;
    entry.reject(new Cls(String((value && value.message) || "실패했다"), value && value.extra));
  }

  function describe(v) {
    if (v === null) return "null";
    if (Array.isArray(v)) return "배열";
    return typeof v;
  }

  // 끼워 넣는 값 하나를 셸 인자로. 문자열은 작은따옴표로 감싸 한 인자가 된다. 배열은 원소마다 한 인자.
  function quote(v) {
    if (typeof v === "string") {
      if (v.includes("\0")) {
        throw new InterpolationError("NUL 문자가 든 값은 명령에 넣을 수 없다. 아무것도 실행하지 않았다");
      }
      return "'" + v.replace(/'/g, "'\\''") + "'";
    }
    if (typeof v === "number") {
      if (!Number.isFinite(v)) {
        throw new InterpolationError(`유한하지 않은 수(${v})는 명령에 넣을 수 없다. 아무것도 실행하지 않았다`);
      }
      return String(v);
    }
    if (typeof v === "bigint") return v.toString();
    if (Array.isArray(v)) return v.map(quote).join(" ");
    throw new InterpolationError(
      `명령에 넣을 수 없는 값(${describe(v)})이다: 글·수와 그 배열만 넣는다. 아무것도 실행하지 않았다`,
    );
  }

  // 명령 결과 레코드: {exitCode, stdout, stderr}. Bun 셸처럼 .text()·.json()·.lines()도 있다(직렬화에는 나오지 않는다).
  function record(r) {
    const out = { exitCode: r.exitCode, stdout: r.stdout, stderr: r.stderr };
    Object.defineProperties(out, {
      text: { value: () => out.stdout },
      json: { value: () => JSON.parse(out.stdout) },
      lines: { value: () => out.stdout.split("\n").filter((l) => l.length > 0) },
    });
    return out;
  }

  // 명령 핸들. 만들면 바로(다음 마이크로태스크에) 시작한다. 그 전에 붙인 .nothrow()가 적용된다.
  function CommandHandle(command) {
    let nothrow = false;
    let started = null;
    const start = () => {
      if (!started) started = host("shell", { command });
      return started;
    };
    const outcome = () =>
      start().then((r) => {
        if (r.exitCode !== 0 && !nothrow) {
          const head = String(r.stderr || "").slice(-2000);
          throw new CommandError(`명령이 종료 코드 ${r.exitCode}로 끝났다${head ? ": " + head : ""}`, {
            exitCode: r.exitCode,
            stdout: r.stdout,
            stderr: r.stderr,
          });
        }
        return record(r);
      });
    const handle = {
      command,
      nothrow() {
        nothrow = true;
        return handle;
      },
      then(onOk, onErr) {
        return outcome().then(onOk, onErr);
      },
      catch(onErr) {
        return outcome().catch(onErr);
      },
      finally(f) {
        return outcome().finally(f);
      },
      text() {
        return outcome().then((r) => r.stdout);
      },
      json() {
        return outcome().then((r) => JSON.parse(r.stdout));
      },
      lines() {
        return outcome().then((r) => r.stdout.split("\n").filter((l) => l.length > 0));
      },
    };
    Promise.resolve().then(start);
    return handle;
  }

  function $(strings, ...values) {
    if (!strings || !Array.isArray(strings.raw)) {
      throw new TypeError("$는 태그드 템플릿으로 쓴다. 예: $`ls ${dir}`");
    }
    let command = strings.raw[0];
    for (let i = 0; i < values.length; i++) command += quote(values[i]) + strings.raw[i + 1];
    return CommandHandle(command);
  }

  function needText(what, v) {
    if (typeof v !== "string") throw new TypeError(`${what}는 글이어야 한다(받은 것: ${describe(v)})`);
  }

  function file(path) {
    needText("file(경로)의 경로", path);
    const read = () => host("read", { path }).then((r) => r.text);
    return Object.freeze({
      path,
      text: read,
      json: () => read().then((t) => JSON.parse(t)),
      lines: () => read().then((t) => t.split("\n")),
    });
  }

  function edit(path, oldText, newText, options) {
    needText("edit의 경로", path);
    needText("edit의 옛 글", oldText);
    needText("edit의 새 글", newText);
    return host("edit", { path, old: oldText, new: newText, all: !!(options && options.all) });
  }

  function write(path, content) {
    needText("write의 경로", path);
    needText("write의 내용", content);
    return host("write", { path, content });
  }

  const tools = {};
  for (const name of config.tools) {
    tools[name] = (args) => {
      if (args === undefined) args = {};
      if (args === null || typeof args !== "object" || Array.isArray(args)) {
        throw new TypeError(`tools.${name}(인자)의 인자는 객체여야 한다`);
      }
      return host("tool", { name, args });
    };
  }
  Object.freeze(tools);

  function sleep(ms) {
    if (typeof ms !== "number" || !(ms >= 0)) throw new TypeError("sleep(밀리초)");
    return host("sleep", { ms: Math.floor(ms) });
  }

  function text(args) {
    return args
      .map((a) => {
        if (typeof a === "string") return a;
        try {
          return JSON.stringify(a);
        } catch (_) {
          return String(a);
        }
      })
      .join(" ");
  }
  // 중간 출력은 모델에게 가지 않는다(명세 6.3). 데몬도 남기지 않는다(본문·호출·최종 값만 기록한다).
  const log = (...args) => sendLog(text(args).slice(0, 2000));
  const console = Object.freeze({ log, info: log, warn: log, error: log, debug: log });

  const g = globalThis;
  const expose = { tools, sleep, console, ToolError, PermissionDenied, HookFailed, HookIncomplete, CommandError, InterpolationError };
  if (config.shell) expose.$ = $;
  if (config.files) Object.assign(expose, { file, edit, write });
  for (const [k, v] of Object.entries(expose)) {
    Object.defineProperty(g, k, { value: v, writable: false, enumerable: false, configurable: false });
  }

  function thenable(v) {
    return v !== null && (typeof v === "object" || typeof v === "function") && typeof v.then === "function";
  }

  function plain(v) {
    const proto = Object.getPrototypeOf(v);
    return proto === Object.prototype || proto === null;
  }

  // 최종 값 안의 비동기 값·명령 핸들을 끝까지 푼다(명세 6.3).
  // `seen`은 원래 객체 → 푼 사본. 같은 객체를 다시 만나면 같은 사본을 써서 순환이 그대로 남는다(직렬화가 표시한다).
  async function resolveDeep(v, depth, seen) {
    for (let i = 0; i < 16 && thenable(v); i++) v = await v;
    if (depth > 32 || v === null || typeof v !== "object") return v;
    if (seen.has(v)) return seen.get(v);
    if (Array.isArray(v)) {
      const out = [];
      seen.set(v, out);
      for (const x of v) out.push(await resolveDeep(x, depth + 1, seen));
      return out;
    }
    if (plain(v)) {
      const out = {};
      seen.set(v, out);
      for (const k of Object.keys(v)) out[k] = await resolveDeep(v[k], depth + 1, seen);
      return out;
    }
    return v;
  }

  // 구조를 지키는 글로. 글 하나면 그대로, 아니면 JSON. 순환은 표시만 한다.
  function serialize(v) {
    if (v === undefined) return { kind: "undefined", text: "" };
    if (typeof v === "string") return { kind: "text", text: v };
    const ancestors = [];
    const json = JSON.stringify(v, function (key, value) {
      if (typeof value === "bigint") return value.toString();
      if (typeof value === "function") return "[함수]";
      if (typeof value === "symbol") return value.toString();
      if (value instanceof Error) return { name: value.name, message: value.message };
      if (value instanceof Map) return Object.fromEntries(value);
      if (value instanceof Set) return Array.from(value);
      if (ArrayBuffer.isView(value)) return `[바이트 ${value.byteLength}]`;
      if (typeof value !== "object" || value === null) return value;
      while (ancestors.length > 0 && ancestors[ancestors.length - 1] !== this) ancestors.pop();
      if (ancestors.includes(value)) return "[순환]";
      ancestors.push(value);
      return value;
    });
    return { kind: "json", text: json === undefined ? "" : json };
  }

  async function drain() {
    while (inflight.size > 0) await Promise.all(Array.from(inflight));
  }

  return {
    settle,
    // 워커가 프로그램(최상위 await가 되는 비동기 평가의 약속)을 넘긴다. 끝나면 직렬화한 값을 준다.
    run(evaluated) {
      return evaluated.then(async (r) => {
        const value = await resolveDeep(r.value, 0, new Map());
        await drain();
        return JSON.stringify(serialize(value));
      });
    },
  };
});
