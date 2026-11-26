#!/usr/bin/env node
// Lucia 메신저 브리지 참고 클라이언트(개발용 가짜 브리지).
//
// 표준 입력의 한 줄을 소유자(또는 --sender)가 메신저에서 한 말로 바꿔 `inbound`로 보내고,
// 데몬이 보낸 `send`를 표준 출력에 찍는다. 실제 메신저는 없다.
// 사양: docs/bridge-api.md(역할 bridge), 공통 규칙: docs/app-api.md 2~5장, 8.4.
//
// 입력 규칙(한 줄 = 말 하나):
//   @글          Lucia 계정을 멘션한 말(mentions_self: true, 맨 앞의 @는 뗀다)
//   >글          Lucia가 마지막으로 한 말에 답장(reply_to, from_self: true). @와 겹쳐 쓸 수 있다(@>글)
//   /file 경로 [글]  파일을 올리고(POST /v1/files) 그 ID를 실은 말을 보낸다. 글은 비워도 된다
//
// 토큰은 환경 변수 LUCIA_TOKEN으로만 받는다. 명령줄 인자로 받으면 셸 기록에 남기 때문이다.
// 의존성 없음: Node 22 이상의 내장 WebSocket·fetch만 쓴다(참고: ~/.local/opt/node/bin/node, v26).

import { parseArgs } from 'node:util';
import { createInterface } from 'node:readline';
import crypto from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const USAGE = `사용법: LUCIA_TOKEN=lucia_… node bridge.mjs [옵션]

  --url <주소>           데몬 WebSocket 주소(기본 ws://127.0.0.1:8790/v1/ws, 환경 변수 LUCIA_URL)
  --sender <ID>          보낸 사람 ID와 이름(기본 owner). 관리 페이지의 주인 ID와 같아야 받는다
  --room <ID>            방 ID(기본 dm). 대화 ID는 <플랫폼>:<방 ID>가 된다
  --group                그 방을 단체방으로 보낸다(room.group: true)
  --identity stable|name hello.bridge.identity(기본 name)
  --markup plain|markdown  hello.bridge.markup(기본 plain)
  --max-chars <N>        hello.bridge.max_message_chars(기본 1000, 데몬은 200~8000으로 맞춘다)
  --resume-file <경로>   마지막으로 받았다고 알린 seq를 적어 두는 파일(기본 ./.bridge-seq)
  --download-dir <경로>  주면 데몬이 보낸 파일을 GET /v1/files/{id}로 받아 이 디렉터리에 둔다
  -h, --help             이 도움말

토큰은 환경 변수 LUCIA_TOKEN에만 둔다(--token 인자는 받지 않는다).
시험용: LUCIA_BRIDGE_FAIL_ONCE=<이유>를 주면 첫 send를 ack 대신 failed(그 이유)로 답한다.`;

// ---------------------------------------------------------------- 출력 도구

const useColor = process.stderr.isTTY && !process.env.NO_COLOR;
const dim = (s) => (useColor ? `\x1b[2m${s}\x1b[0m` : s);
const yellow = (s) => (useColor ? `\x1b[33m${s}\x1b[0m` : s);
const red = (s) => (useColor ? `\x1b[31m${s}\x1b[0m` : s);
const stamp = () => new Date().toTimeString().slice(0, 8);

// 표준 오류: 연결 상태·프로토콜 진단. 표준 출력: 채팅 화면에 보일 Lucia의 글.
const info = (msg) => console.error(`${dim(stamp())} ${msg}`);
const warn = (msg) => console.error(`${dim(stamp())} ${yellow('주의')} ${msg}`);
const fail = (msg) => console.error(`${dim(stamp())} ${red('오류')} ${msg}`);

function die(msg) {
  console.error(msg);
  process.exit(1);
}

// "자"는 코드 포인트 수다(app-api 4장). .length(UTF-16)로 세지 않는다.
const cpLen = (s) => Array.from(s).length;
const cpCut = (s, n) => (cpLen(s) <= n ? s : Array.from(s).slice(0, n).join(''));

// ---------------------------------------------------------------- 인자와 환경

// 토큰은 인자로 받지 않는다. parseArgs의 일반 오류 대신 까닭을 알려 준다.
if (process.argv.slice(2).some((a) => a === '--token' || a.startsWith('--token='))) {
  die('--token 인자는 받지 않는다(셸 기록에 토큰이 남는다). 환경 변수 LUCIA_TOKEN으로 준다.');
}

let args;
try {
  args = parseArgs({
    options: {
      url: { type: 'string' },
      sender: { type: 'string', default: 'owner' },
      room: { type: 'string', default: 'dm' },
      group: { type: 'boolean', default: false },
      identity: { type: 'string', default: 'name' },
      markup: { type: 'string', default: 'plain' },
      'max-chars': { type: 'string', default: '1000' },
      'resume-file': { type: 'string', default: '.bridge-seq' },
      'download-dir': { type: 'string' },
      help: { type: 'boolean', short: 'h', default: false },
    },
    strict: true,
    allowPositionals: false,
  }).values;
} catch (e) {
  die(`인자 오류: ${e.message}\n\n${USAGE}`);
}

if (args.help) {
  console.log(USAGE);
  process.exit(0);
}

// 토큰 확인이 먼저다: 없으면 파일도 읽지 않고 연결도 하지 않는다.
const TOKEN = (process.env.LUCIA_TOKEN ?? '').trim();
if (!TOKEN) {
  die('LUCIA_TOKEN 환경 변수가 없다. 관리 페이지(연결 → 앱·기기 연결)에서 역할 "메신저 브리지"로 토큰을 발급해 넣는다.\n' +
      '예: read -rs LUCIA_TOKEN; export LUCIA_TOKEN; node bridge.mjs --url ws://<LAN 주소>:<포트>/v1/ws');
}

const WS_URL = args.url ?? process.env.LUCIA_URL ?? 'ws://127.0.0.1:8790/v1/ws';
if (!/^wss?:\/\//i.test(WS_URL)) die(`--url은 ws:// 나 wss:// 로 시작해야 한다: ${WS_URL}`);
if (!['stable', 'name'].includes(args.identity)) die('--identity는 stable 이나 name 이다.');
if (!['plain', 'markdown'].includes(args.markup)) die('--markup은 plain 이나 markdown 이다.');
const MAX_CHARS = Number.parseInt(args['max-chars'], 10);
if (!Number.isInteger(MAX_CHARS) || MAX_CHARS <= 0) die('--max-chars는 양의 정수여야 한다.');
if (MAX_CHARS < 200 || MAX_CHARS > 8000) warn('max_message_chars는 200~8000이다. 데몬이 가까운 값으로 맞춘다.');

const SENDER = args.sender;
const ROOM = { id: args.room, name: args.room, group: args.group };
const RESUME_FILE = path.resolve(args['resume-file']);
const DOWNLOAD_DIR = args['download-dir'] ? path.resolve(args['download-dir']) : null;

// HTTP 기준 주소: ws→http, wss→https, 끝의 /v1/ws를 뗀다(질의·해시는 버린다).
function httpBase(wsUrl) {
  const u = new URL(wsUrl);
  u.protocol = u.protocol === 'wss:' ? 'https:' : 'http:';
  let p = u.pathname.replace(/\/+$/, '');
  if (p.endsWith('/v1/ws')) p = p.slice(0, -'/v1/ws'.length);
  return u.origin + p;
}
const HTTP_BASE = httpBase(WS_URL);
const AUTH = { Authorization: `Bearer ${TOKEN}` };

// ---------------------------------------------------------------- 마지막 seq 저장

// 데몬이 매긴 번호 중 "처리하고 ack한" 마지막 값. 다시 연결할 때 hello.resume으로 준다.
function loadSeq() {
  try {
    const n = Number.parseInt(fs.readFileSync(RESUME_FILE, 'utf8').trim(), 10);
    return Number.isSafeInteger(n) && n >= 0 ? n : 0;
  } catch {
    return 0; // 처음이다
  }
}

function saveSeq(n) {
  try {
    const tmp = `${RESUME_FILE}.tmp`;
    fs.writeFileSync(tmp, `${n}\n`);
    fs.renameSync(tmp, RESUME_FILE);
  } catch (e) {
    warn(`seq를 저장하지 못했다(${RESUME_FILE}): ${e.message}`);
  }
}

let lastSeq = loadSeq();

// ---------------------------------------------------------------- 상태

let conn = null; // 지금 연결(runConnection이 만든 객체)
let lastLucia = null; // 마지막으로 받은 Lucia의 글 {id, text}: ">" 답장의 원문이 된다
const pending = new Map(); // inbound id → 미리보기(accepted·ignored 출력용)
let sendChain = Promise.resolve(); // send 프레임은 이 줄에서 하나씩 처리한다(ack는 누적이라 순서가 중요하다)
let lineChain = Promise.resolve(); // 표준 입력의 줄도 차례로 처리한다(/file 업로드가 순서를 바꾸지 않게)

const IGNORE_HINTS = {
  owner_unbound: '주인 ID가 비어 있다. 관리 페이지의 이 브리지 칸에서 주인 ID를 채운다',
  not_owner: '보낸 사람이 주인 ID와 다르다(--sender 값과 관리 페이지의 주인 ID를 맞춘다)',
  group_off: '단체방에서 부르기가 꺼져 있다(토큰의 "단체방에서 부르기"를 켠다)',
  not_called: '단체방에서 부르지 않은 말이다(@로 시작하거나, > 로 답장하거나, 관리 페이지의 머리말로 시작한다)',
  duplicate: '이미 받은 ID다',
  empty: '글도 파일도 답장도 없다',
};

// ---------------------------------------------------------------- 연결

function helloFrame() {
  return {
    type: 'hello',
    token: TOKEN,
    // 처음이면 0. 항상 정수로 보낸다(bridge-api는 "없으면 0", app-api 5.2는 "없으면 다시 받지 않음"이라 다르다).
    resume: lastSeq,
    bridge: {
      max_message_chars: MAX_CHARS,
      markup: args.markup,
      files: true,
      typing: true,
      notes: false,
      link_previews: true,
      identity: args.identity,
      agent: 'lucia-bridge-sim 0.1',
    },
  };
}

// 연결 하나를 끝까지 돌리고, 닫히면 연결 객체(결과 표시 포함)로 풀린다.
function runConnection() {
  return new Promise((resolve) => {
    const ws = new WebSocket(WS_URL);
    const c = {
      ws,
      welcomed: false, // welcome을 받았다(다시 연결 대기 시간을 되돌리는 기준)
      closed: false,
      fatal: false, // 다시 연결하지 않고 끝낼 오류를 받았다
      waitMs: null, // 정해 주면 그만큼만 기다렸다 다시 연결한다
      caps: {},
      pingTimer: null,
      pongTimer: null,
      helloTimer: null,
    };
    conn = c;

    let done = false;
    const finish = () => {
      if (done) return;
      done = true;
      c.closed = true;
      clearInterval(c.pingTimer);
      clearTimeout(c.pongTimer);
      clearTimeout(c.helloTimer);
      if (conn === c) conn = null;
      resolve(c);
    };
    // 상대가 죽어 닫기 응답이 오지 않아도 멈추지 않게, 닫기를 시작하고 잠시 뒤 연결을 버린다.
    c.close = () => {
      try { ws.close(); } catch { /* 이미 닫혔다 */ }
      setTimeout(finish, 3000);
    };

    ws.addEventListener('open', () => {
      info(`연결됨: ${WS_URL}`);
      ws.send(JSON.stringify(helloFrame()));
      // welcome이 오지 않으면 끊고 다시 시도한다(데몬은 hello를 10초 기다린다).
      c.helloTimer = setTimeout(() => {
        warn('welcome이 15초 안에 오지 않아 끊는다');
        c.close();
      }, 15000);
    });
    ws.addEventListener('message', (ev) => onMessage(c, ev));
    ws.addEventListener('error', (ev) => {
      // 브라우저식 WebSocket은 거절 이유(403 등 HTTP 상태)를 알려 주지 않는다.
      warn(`연결 오류${ev?.message ? `: ${ev.message}` : ''}`);
      setTimeout(finish, 2000); // close 이벤트가 따라오지 않는 경우를 대비한다
    });
    ws.addEventListener('close', (ev) => {
      info(`연결 끊김(코드 ${ev.code}${ev.reason ? `, ${ev.reason}` : ''})`);
      finish();
    });
  });
}

function sendJson(c, frame) {
  if (c.closed || c.ws.readyState !== WebSocket.OPEN) return false;
  c.ws.send(JSON.stringify(frame));
  return true;
}

function startKeepalive(c) {
  // app-api 5.7: 30초마다 ping을 보내고, pong이 10초 넘게 없으면 다시 연결한다.
  c.pingTimer = setInterval(() => {
    if (!sendJson(c, { type: 'ping' })) return;
    clearTimeout(c.pongTimer);
    c.pongTimer = setTimeout(() => {
      warn('pong이 10초 넘게 없어 다시 연결한다');
      c.close();
    }, 10000);
  }, 30000);
}

// ---------------------------------------------------------------- 데몬 → 브리지

function onMessage(c, ev) {
  if (typeof ev.data !== 'string') {
    warn('글이 아닌 프레임을 받아 무시한다');
    return;
  }
  let f;
  try {
    f = JSON.parse(ev.data);
  } catch {
    warn('JSON이 아닌 프레임을 받아 무시한다');
    return;
  }
  switch (f?.type) {
    case 'welcome':
      onWelcome(c, f);
      break;
    case 'resumed':
      // 앞선 send 처리가 끝난 뒤에 본다(lastSeq가 정해진 다음이어야 한다).
      sendChain = sendChain.then(() => onResumed(c, f)).catch((e) => fail(e.message));
      break;
    case 'send':
      sendChain = sendChain.then(() => handleSend(c, f)).catch((e) => fail(`send 처리 실패: ${e.message}`));
      break;
    case 'typing':
      console.error(dim(`(입력 중) [${f.room ?? '?'}]`));
      break;
    case 'accepted':
      info(`수락됨 ${f.id}${pending.has(f.id) ? ` "${pending.get(f.id)}"` : ''}`);
      pending.delete(f.id);
      break;
    case 'ignored': {
      const hint = IGNORE_HINTS[f.reason];
      warn(`무시됨 ${f.id}${pending.has(f.id) ? ` "${pending.get(f.id)}"` : ''}: ${f.reason}${hint ? ` - ${hint}` : ''}`);
      pending.delete(f.id);
      break;
    }
    case 'error':
      onError(c, f);
      break;
    case 'ping': // 사양에는 브리지 → 데몬 방향만 있지만, 오면 답한다
      sendJson(c, { type: 'pong' });
      break;
    case 'pong':
      clearTimeout(c.pongTimer);
      break;
    default:
      // 모르는 type은 무시한다(app-api 4장). 번호가 붙은 것은 건너뛴 구간으로 보지 않게 번호는 올리고 ack한다(5.4).
      info(`모르는 프레임 무시: ${f?.type}`);
      if (Number.isInteger(f?.seq)) sendChain = sendChain.then(() => ackOnly(c, f.seq)).catch((e) => fail(e.message));
  }
}

function ackOnly(c, seq) {
  if (c.closed || seq <= lastSeq) return;
  if (!sendJson(c, { type: 'ack', seq })) return;
  lastSeq = seq;
  saveSeq(lastSeq);
}

function onWelcome(c, f) {
  clearTimeout(c.helloTimer);
  c.welcomed = true;
  c.caps = f.capabilities ?? {};
  info(`welcome v${f.v} 클라이언트=${f.client} 이름="${f.name}" 역할=${f.role} 플랫폼=${f.platform} ` +
       `seq=${f.seq} 주인 지정=${f.owner_bound}`);
  info(`한도: 받는 글 ${c.caps.max_inbound_chars ?? '?'}자, 파일 ${c.caps.max_files ?? '?'}개, ` +
       `시간당 ${c.caps.inbound_per_hour ?? '?'}개, 단체방에서 부르기=${c.caps.group_calls ?? '?'}`);
  if (f.role !== 'bridge') warn(`역할이 bridge가 아니다(${f.role}). 브리지 토큰이 아닌 것 같다`);
  if (f.owner_bound === false) {
    warn('주인 ID가 정해지지 않아 보낸 말은 모두 무시된다. 관리 페이지의 이 브리지 칸에서 채운다');
  }
  if (Number.isInteger(f.seq) && f.seq < lastSeq) {
    // 토큰을 새로 발급했거나 데몬 저장소가 초기화된 경우. 그대로 두면 새 프레임을 중복으로 버린다.
    warn(`저장한 seq(${lastSeq})가 데몬의 마지막 번호(${f.seq})보다 크다. 번호를 ${f.seq}로 되돌린다`);
    lastSeq = f.seq;
    saveSeq(lastSeq);
  }
  startKeepalive(c);
}

async function onResumed(c, f) {
  info(`다시 받기 끝: ${f.from}→${f.to} (마지막 ${f.last}) 잘림=${f.truncated}`);
  if (!f.truncated) return;
  if (Number.isInteger(f.to) && Number.isInteger(f.last) && f.to < f.last && lastSeq > f.from) {
    // 한 번에 500개를 넘어 남았다. 지금까지를 resume으로 줘서 나머지를 받는다(app-api 5.4).
    info('다시 받을 것이 더 남아 있어 이어서 연결한다');
    c.waitMs = 0;
    c.close();
    return;
  }
  // 보관 기간이 지나 받을 수 없는 구간이 있다. 브리지는 기록을 다시 읽을 길이 없으니 마지막 번호로 맞춘다.
  warn('다시 받을 수 없는 구간이 있었다(데몬이 소유자의 알림 대화로 알렸다). 번호를 마지막으로 맞춘다');
  if (Number.isInteger(f.last) && f.last > lastSeq) {
    if (sendJson(c, { type: 'ack', seq: f.last })) {
      lastSeq = f.last;
      saveSeq(lastSeq);
    }
  }
}

function onError(c, f) {
  fail(`${f.code}: ${f.message ?? ''}`);
  switch (f.code) {
    case 'unauthorized':
      fail('토큰이 틀렸거나 취소됐다. 관리 페이지에서 새로 발급해 LUCIA_TOKEN에 넣는다. 끝낸다');
      c.fatal = true;
      break;
    case 'unsupported_role':
      fail('데몬이 이 역할을 받지 않는다(이벤트 입구가 없는 데몬일 수 있다). 끝낸다');
      c.fatal = true;
      break;
    case 'hello_required':
      fail('첫 프레임이 hello가 아니라고 한다. 이 클라이언트의 버그다. 끝낸다');
      c.fatal = true;
      break;
    case 'too_many_attempts':
      warn('이 주소가 인증 실패로 막혔다. 10분 뒤에 다시 연결한다');
      c.waitMs = 10 * 60 * 1000;
      break;
    default:
      break; // bad_frame, bad_file, rate_limited, closed 등은 보여 주기만 한다
  }
  if (c.fatal) {
    // 끊김을 기다리지 않고 끝낸다.
    process.exit(1);
  }
}

// 데몬이 보낸 글을 "메신저에 올린" 것으로 치고 화면에 찍는다.
// 순서: 처리 → ack(올리지 못했으면 failed) → 번호 저장. ack는 누적이라 앞 번호 처리가 끝난 뒤에만 보낸다.
let failNextReason = null; // 시험용: 환경 변수 LUCIA_BRIDGE_FAIL_ONCE가 있으면 첫 send를 failed로 답한다
if (process.env.LUCIA_BRIDGE_FAIL_ONCE) failNextReason = process.env.LUCIA_BRIDGE_FAIL_ONCE;

async function handleSend(c, f) {
  if (c.closed) return; // 끊긴 연결에서 온 프레임: 다시 받기로 다시 온다
  const seq = f.seq;
  if (!Number.isInteger(seq)) {
    warn('seq가 없는 send를 받아 무시한다');
    return;
  }
  if (seq <= lastSeq) {
    info(`seq ${seq}는 이미 처리했다. 버린다`);
    return;
  }

  const tag = f.replay ? '(다시 받음) ' : '';
  const text = typeof f.text === 'string' ? f.text : '';
  const kind = f.kind ?? 'text';
  if (kind === 'note') {
    console.log(`${tag}[${f.room}] (안내) ${text}`);
  } else {
    console.log(`${tag}[${f.room}] ${text || (f.files?.length ? '(파일만)' : '')}`);
  }
  if (kind === 'text' && text) {
    lastLucia = { id: `lucia-${seq}`, text: cpCut(text, 4000) };
  }

  let failedReason = failNextReason;
  failNextReason = null;
  for (const file of f.files ?? []) {
    console.log(`  첨부: ${file.name ?? '(이름 없음)'} (${file.mime ?? '?'}, ${file.size ?? '?'}바이트) ${file.id}`);
    if (DOWNLOAD_DIR && !failedReason) {
      try {
        const saved = await downloadFile(file);
        console.log(`  → 저장함: ${saved}`);
      } catch (e) {
        failedReason = `파일 받기 실패(${file.id}): ${e.message}`;
        fail(failedReason);
      }
    }
  }

  if (failedReason) {
    // 올리지 못했다고 알린다. 데몬이 소유자에게 알리고 이 번호도 받은 것으로 친다(bridge-api 4장).
    if (!sendJson(c, { type: 'failed', seq, reason: cpCut(failedReason, 200) })) return;
    info(`failed 보냄 seq=${seq}`);
  } else if (!sendJson(c, { type: 'ack', seq })) {
    return; // 끊겼다. 번호를 올리지 않으면 다시 연결할 때 다시 받는다
  }
  lastSeq = seq;
  saveSeq(lastSeq);
}

// 받은 파일 이름은 남이 정한 값이다: 경로 부분과 위험한 글자를 걷어 낸다.
function safeName(name) {
  const base = path.basename(String(name ?? 'file')).replace(/[\x00-\x1f/\\:*?"<>|]/g, '_').replace(/^\.+/, '');
  return cpCut(base || 'file', 100);
}

async function downloadFile(file) {
  const res = await fetch(`${HTTP_BASE}/v1/files/${encodeURIComponent(file.id)}`, {
    headers: AUTH,
    signal: AbortSignal.timeout(60000),
  });
  if (!res.ok) throw new Error(`HTTP ${res.status} ${(await res.text()).slice(0, 200)}`);
  fs.mkdirSync(DOWNLOAD_DIR, { recursive: true });
  const dest = path.join(DOWNLOAD_DIR, `${safeName(file.id)}_${safeName(file.name)}`);
  fs.writeFileSync(dest, Buffer.from(await res.arrayBuffer()));
  return dest;
}

// ---------------------------------------------------------------- 브리지 → 데몬

function newId() {
  // 시간 + 무작위: 다시 실행해도 겹치지 않는다(같은 ID는 데몬이 duplicate로 무시한다). 100자 이내.
  return `b-${Date.now().toString(36)}-${crypto.randomBytes(4).toString('hex')}`;
}

// 앞의 @(멘션)·>(답장) 표지를 읽어 떼고 말 프레임을 만들어 보낸다.
function sendInbound(raw, files) {
  const c = conn;
  if (!c || !c.welcomed || c.closed || c.ws.readyState !== WebSocket.OPEN) {
    warn(`연결되지 않아 버린다: ${cpCut(raw, 40)}`);
    return;
  }
  let mentions = false;
  let reply = false;
  let text = raw;
  while (text.startsWith('@') || text.startsWith('>')) {
    if (text[0] === '@') mentions = true;
    else reply = true;
    text = text.slice(1);
  }
  if (mentions || reply) text = text.trimStart();

  const maxIn = c.caps.max_inbound_chars ?? 8000;
  if (cpLen(text) > maxIn) {
    warn(`글이 ${maxIn}자를 넘어 보내지 않는다(${cpLen(text)}자)`);
    return;
  }
  if (reply && !lastLucia) {
    warn('답장할 Lucia의 말이 아직 없어 보내지 않는다');
    return;
  }

  const id = newId();
  const frame = {
    type: 'inbound',
    id,
    room: { id: ROOM.id, name: ROOM.name, group: ROOM.group },
    sender: { id: SENDER, name: SENDER },
    text,
    mentions_self: mentions,
    sent_at: new Date().toISOString(),
  };
  if (reply) {
    frame.reply_to = { id: lastLucia.id, sender: { id: 'lucia', name: 'Lucia' }, from_self: true, text: lastLucia.text };
  }
  if (files.length) frame.files = files;

  c.ws.send(JSON.stringify(frame));
  pending.set(id, cpCut(text, 40));
  if (pending.size > 200) pending.delete(pending.keys().next().value);
  info(`보냄 ${id}${mentions ? ' @멘션' : ''}${reply ? ' >답장' : ''}${files.length ? ` 파일 ${files.length}개` : ''}: ${cpCut(text, 60)}`);
}

// `/file 경로 [글]`: 경로는 따옴표로 묶을 수 있다. ~/는 홈 디렉터리로 푼다.
async function handleFile(rest) {
  const m = rest.trimStart().match(/^(?:"([^"]*)"|'([^']*)'|(\S+))\s*(.*)$/s);
  if (!m) {
    warn('사용법: /file <경로> [글]');
    return;
  }
  let p = m[1] ?? m[2] ?? m[3];
  const text = m[4] ?? '';
  if (p === '~' || p.startsWith('~/')) p = path.join(os.homedir(), p.slice(1));
  p = path.resolve(p);

  let data;
  try {
    data = await fs.promises.readFile(p);
  } catch (e) {
    warn(`파일을 읽지 못했다: ${e.message}`);
    return;
  }
  const url = `${HTTP_BASE}/v1/files?name=${encodeURIComponent(path.basename(p))}&room=${encodeURIComponent(ROOM.id)}`;
  let res;
  let body;
  try {
    // 본문이 파일 그대로다(multipart 아님, app-api 8.4). Content-Type은 데몬이 보지 않는다.
    res = await fetch(url, {
      method: 'POST',
      headers: { ...AUTH, 'Content-Type': 'application/octet-stream' },
      body: data,
      signal: AbortSignal.timeout(120000),
    });
    body = await res.text();
  } catch (e) {
    warn(`올리기 실패: ${e.message}`);
    return;
  }
  let json = null;
  try { json = JSON.parse(body); } catch { /* JSON이 아니다 */ }
  if (!res.ok || !json?.id) {
    warn(`올리기 실패: HTTP ${res.status} ${body.slice(0, 200)}`);
    return;
  }
  info(`올림: ${json.id} (${json.name}, ${json.size}바이트, ${json.mime})`);
  sendInbound(text, [json.id]);
}

function onLine(line) {
  const raw = line.replace(/\r$/, '');
  if (!raw.trim()) return;
  if (raw === '/file' || raw.startsWith('/file ')) return handleFile(raw.slice('/file'.length));
  return sendInbound(raw, []);
}

// ---------------------------------------------------------------- 실행

async function main() {
  info(`브리지 시뮬레이터: 방=${ROOM.id}${ROOM.group ? '(단체방)' : ''} 보낸 사람=${SENDER} identity=${args.identity} markup=${args.markup}`);
  info(`저장한 seq=${lastSeq} (${RESUME_FILE})${DOWNLOAD_DIR ? `, 받은 파일 → ${DOWNLOAD_DIR}` : ''}`);
  info('입력: 한 줄이 말 하나. @글=멘션, >글=Lucia의 마지막 말에 답장, /file 경로 [글]=파일 첨부. 끝내기: Ctrl-C');

  // 표준 입력은 다시 연결과 상관없이 한 번만 연다. 연결되지 않았을 때 친 줄은 버린다.
  const rl = createInterface({ input: process.stdin });
  rl.on('line', (line) => {
    lineChain = lineChain.then(() => onLine(line)).catch((e) => fail(e.message));
  });
  rl.on('close', () => info('표준 입력이 닫혔다. 데몬의 답은 계속 받는다. Ctrl-C로 끝낸다'));

  process.on('SIGINT', () => {
    try { conn?.ws.close(1000, 'bye'); } catch { /* 이미 닫혔다 */ }
    process.exit(0);
  });

  // 다시 연결: 1초에서 시작해 두 배씩 30초까지, 흔들림을 섞는다. welcome을 받은 연결 뒤에는 1초로 되돌린다.
  let delay = 1000;
  for (;;) {
    const c = await runConnection();
    if (c.fatal) process.exit(1);
    const base = c.welcomed ? 1000 : delay;
    const wait = c.waitMs ?? Math.round(base * (0.8 + Math.random() * 0.4));
    delay = Math.min(base * 2, 30000);
    if (wait > 0) info(`${(wait / 1000).toFixed(1)}초 뒤 다시 연결한다`);
    await new Promise((r) => setTimeout(r, wait));
  }
}

main().catch((e) => {
  fail(e?.stack ?? String(e));
  process.exit(1);
});
