#!/usr/bin/env node
// Lucia 안드로이드 기기 참고 시뮬레이터(개발용 가짜 기기).
//
// 데몬에 기기 역할(device) + `android` 블록으로 붙어 `command`를 받고 `command_result`로 답한다.
// 진짜 화면은 없다. 메모리 안의 작은 화면(채팅 앱 하나)과 고정된 화면 요소 몇 개를 가지고,
// 받은 명령과 그 결과를 모두 찍는다. 사양: docs/android-device-api.md,
// 공통 규칙: docs/app-api.md 2~5장, 8.4, 16장.
//
// 화면(com.example.chat): 제목, 검색 칸, 메시지 목록, 비밀번호 칸(password: true, 글은 늘 ""),
//   메시지 입력 칸, "보내기" 버튼, "결제하기" 버튼.
//   - "보내기"를 누르면(또는 입력 칸에서 type submit·key enter) 입력한 글이 메시지 목록에 붙고 칸이 비워진다.
//     눈에 띄게 찍는다: 개발자가 "보내기가 실제로 실행됐다"를 한눈에 알 수 있게 하려는 것이다.
//   - "결제하기"를 누르면 결제 요청 횟수가 늘고 같은 식으로 크게 찍는다.
//
// 토큰은 환경 변수 LUCIA_TOKEN으로만 받는다(명령줄 인자는 셸 기록에 남는다).
// 의존성 없음: Node 22 이상의 내장 WebSocket·fetch·zlib만 쓴다(참고: ~/.local/opt/node/bin/node, v26).

import { parseArgs } from 'node:util';
import zlib from 'node:zlib';

const USAGE = `사용법: LUCIA_TOKEN=lucia_… node android-sim.mjs [옵션]

  --url <주소>   데몬 WebSocket 주소(기본 ws://127.0.0.1:8790/v1/ws, 환경 변수 LUCIA_URL)
  -h, --help     이 도움말

토큰은 환경 변수 LUCIA_TOKEN에만 둔다(--token 인자는 받지 않는다).
관리 페이지(연결 → 앱·기기 연결)에서 역할 "안드로이드 기기"로 발급한다.`;

// ---------------------------------------------------------------- 출력 도구

const useColor = process.stderr.isTTY && !process.env.NO_COLOR;
const paint = (code) => (s) => (useColor ? `\x1b[${code}m${s}\x1b[0m` : s);
const dim = paint('2');
const yellow = paint('33');
const red = paint('31');
const loudStyle = paint('1;30;43'); // 굵게, 노란 바탕

const stamp = () => new Date().toTimeString().slice(0, 8);
const log = (msg) => console.error(`${dim(stamp())} ${msg}`);
const warn = (msg) => console.error(`${dim(stamp())} ${yellow('주의')} ${msg}`);
const fail = (msg) => console.error(`${dim(stamp())} ${red('오류')} ${msg}`);
// 화면에서 일어난 중요한 일(보내기, 결제)은 눈에 띄게 찍는다.
const loud = (msg) => console.error(`\n${loudStyle(` ★★★ ${msg} ★★★ `)}\n`);

function die(msg) {
  console.error(msg);
  process.exit(1);
}

const cpLen = (s) => Array.from(s).length;
const cpCut = (s, n) => (cpLen(s) <= n ? s : Array.from(s).slice(0, n).join(''));

// ---------------------------------------------------------------- 인자와 환경

if (process.argv.slice(2).some((a) => a === '--token' || a.startsWith('--token='))) {
  die('--token 인자는 받지 않는다(셸 기록에 토큰이 남는다). 환경 변수 LUCIA_TOKEN으로 준다.');
}

let args;
try {
  args = parseArgs({
    options: {
      url: { type: 'string' },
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

const TOKEN = (process.env.LUCIA_TOKEN ?? '').trim();
if (!TOKEN) {
  die('LUCIA_TOKEN 환경 변수가 없다. 관리 페이지(연결 → 앱·기기 연결)에서 역할 "안드로이드 기기"로 토큰을 발급해 넣는다.\n' +
      '예: read -rs LUCIA_TOKEN; export LUCIA_TOKEN; node android-sim.mjs --url ws://<LAN 주소>:<포트>/v1/ws');
}

const WS_URL = args.url ?? process.env.LUCIA_URL ?? 'ws://127.0.0.1:8790/v1/ws';
if (!/^wss?:\/\//i.test(WS_URL)) die(`--url은 ws:// 나 wss:// 로 시작해야 한다: ${WS_URL}`);

// HTTP 기준 주소: ws→http, wss→https, 끝의 /v1/ws를 뗀다.
function httpBase(wsUrl) {
  const u = new URL(wsUrl);
  u.protocol = u.protocol === 'wss:' ? 'https:' : 'http:';
  let p = u.pathname.replace(/\/+$/, '');
  if (p.endsWith('/v1/ws')) p = p.slice(0, -'/v1/ws'.length);
  return u.origin + p;
}
const HTTP_BASE = httpBase(WS_URL);

// ---------------------------------------------------------------- 기기 정보(hello.android)

const SCREEN = { width: 1080, height: 2400, density: 2.625 };
// 사양 4장의 명령 열 개를 모두 알린다.
const ABILITIES = ['info', 'screen', 'ui', 'tap', 'long_press', 'swipe', 'type', 'key', 'launch', 'apps'];
const KEYS = ['back', 'home', 'recents', 'enter', 'notifications'];
const DEFAULT_TIMEOUT_MS = 20000;

function helloFrame() {
  return {
    type: 'hello',
    token: TOKEN,
    android: {
      model: 'Lucia Sim',
      sdk: 35,
      screen: SCREEN,
      abilities: ABILITIES,
      agent: 'android-sim 0.1',
    },
  };
}

// 데몬이 welcome.android로 알려 주는 한도(알려 주기 전의 기본값은 사양의 예시 값)
const limits = { maxResultBytes: 61440, maxScreenBytes: 4194304, maxNodes: 300 };

// ---------------------------------------------------------------- 가짜 화면

const CHAT = 'com.example.chat';
const APPS = [
  { package: CHAT, label: '예제 채팅' },
  { package: 'com.example.shop', label: '예제 쇼핑' },
  { package: 'com.android.settings', label: '설정' },
];
const LAUNCHER = 'com.android.launcher';
const ACTIVITIES = {
  [CHAT]: '.ChatActivity',
  'com.example.shop': '.ShopActivity',
  'com.android.settings': '.Settings',
  [LAUNCHER]: '.Launcher',
};

const state = {
  pkg: CHAT,
  back: [], // 뒤로 가기용 앞 화면 패키지 쌓기
  focus: null, // 초점이 있는 글 칸: 'input' | 'search' | 'password' | null
  input: '',
  search: '',
  password: '', // 안쪽에는 저장하지만 ui·로그에는 절대 싣지 않는다
  messages: [], // 보낸 메시지 목록
  payments: 0, // "결제하기"가 눌린 횟수
  battery: 82,
};

const KEY_BY_FIELD = { input: 'input', search: 'search', password: 'password' };

function node(o) {
  return {
    key: o.key ?? null, // 시뮬레이터 안에서만 쓰는 표지(ui 답에는 싣지 않는다)
    text: o.text ?? '',
    desc: o.desc ?? '',
    res: o.res ?? '',
    class: o.cls ?? 'android.widget.TextView',
    bounds: o.bounds,
    clickable: o.clickable ?? false,
    long_clickable: false,
    editable: o.editable ?? false,
    focused: o.focused ?? false,
    password: o.password ?? false,
    checked: null,
    scrollable: false,
    enabled: true,
  };
}

// 지금 화면의 요소들(위에서 아래 순서). 채팅 화면만 풍성하고 나머지 앱은 제목뿐이다.
function buildNodes() {
  const TV = 'android.widget.TextView';
  const ET = 'android.widget.EditText';
  const BT = 'android.widget.Button';
  if (state.pkg !== CHAT) {
    const label = APPS.find((a) => a.package === state.pkg)?.label ?? (state.pkg === LAUNCHER ? '홈 화면' : state.pkg);
    return [node({ text: label, res: `${state.pkg}:id/title`, cls: TV, bounds: [0, 100, 1080, 260] })];
  }
  const nodes = [
    node({ text: '예제 채팅', res: `${CHAT}:id/title`, cls: TV, bounds: [0, 100, 1080, 260] }),
    node({ key: 'search', desc: '검색', text: state.search, res: `${CHAT}:id/search`, cls: ET,
           bounds: [40, 280, 1040, 400], clickable: true, editable: true, focused: state.focus === 'search' }),
  ];
  // 목록에는 가장 최근 8개만 보인다(결과가 32 KB를 넘지 않게도 한다).
  const visible = state.messages.slice(-8);
  visible.forEach((m, i) => {
    const y = 430 + i * 110;
    nodes.push(node({ key: 'message', text: m, res: `${CHAT}:id/message`, cls: TV, bounds: [40, y, 1040, y + 100] }));
  });
  if (state.payments > 0) {
    nodes.push(node({ key: 'status', text: `결제 요청 ${state.payments}건`, res: `${CHAT}:id/status`, cls: TV,
                      bounds: [40, 1850, 1040, 1930] }));
  }
  nodes.push(
    // 비밀번호 칸의 글은 싣지 않는다(사양 4장): 안에 값이 있어도 text는 늘 "".
    node({ key: 'password', desc: '비밀번호', text: '', res: `${CHAT}:id/password`, cls: ET,
           bounds: [40, 1960, 1040, 2080], clickable: true, editable: true, password: true, focused: state.focus === 'password' }),
    node({ key: 'input', desc: '메시지 입력', text: state.input, res: `${CHAT}:id/input`, cls: ET,
           bounds: [40, 2150, 900, 2270], clickable: true, editable: true, focused: state.focus === 'input' }),
    node({ key: 'send', text: '보내기', res: `${CHAT}:id/send`, cls: BT, bounds: [930, 2150, 1060, 2270], clickable: true }),
    node({ key: 'pay', text: '결제하기', res: `${CHAT}:id/pay`, cls: BT, bounds: [40, 2290, 1040, 2390], clickable: true }),
  );
  return nodes;
}

// 좌표에 있는 누를 수 있는 요소 중 가장 위(나중에 그려진) 것
function hitTest(x, y) {
  const nodes = buildNodes();
  for (let i = nodes.length - 1; i >= 0; i--) {
    const [l, t, r, b] = nodes[i].bounds;
    if ((nodes[i].clickable || nodes[i].editable) && x >= l && x < r && y >= t && y < b) return nodes[i];
  }
  return null;
}

function doSend() {
  const text = state.input;
  if (!text) {
    log('보내기: 입력 칸이 비어 있어 보낼 것이 없다');
    return;
  }
  state.messages.push(text);
  if (state.messages.length > 100) state.messages.shift();
  state.input = '';
  loud(`보내기 실행됨: 메시지 #${state.messages.length} "${cpCut(text, 80)}"`);
}

function doPay() {
  state.payments += 1;
  loud(`결제하기 눌림: 결제 요청 ${state.payments}건째`);
}

// Enter(type의 submit, key enter)가 하는 일: 초점이 있는 칸에 따라 다르다.
function doEnter() {
  if (state.focus === 'input') doSend();
  else if (state.focus === 'search') log(`검색 실행: "${cpCut(state.search, 80)}"`);
  else if (state.focus === 'password') log(`로그인 시도: 비밀번호 ${cpLen(state.password)}자(값은 찍지 않는다)`);
  else log('Enter: 초점이 있는 칸이 없어 아무 일도 없다');
}

function doTap(x, y) {
  const hit = hitTest(x, y);
  if (!hit) {
    log(`누르기(${x}, ${y}): 누를 수 있는 요소가 없다`);
    return;
  }
  log(`누르기(${x}, ${y}): ${hit.res || hit.class} "${hit.text || hit.desc}"`);
  if (hit.editable) {
    state.focus = KEY_BY_FIELD[hit.key];
    log(`초점: ${state.focus}`);
  } else if (hit.key === 'send') {
    doSend();
  } else if (hit.key === 'pay') {
    doPay();
  }
}

function launch(pkg) {
  const known = pkg === LAUNCHER || APPS.some((a) => a.package === pkg);
  if (!known) throw new CmdError('not_found', `패키지가 없다: ${pkg}`);
  if (pkg !== state.pkg) {
    state.back.push(state.pkg);
    if (state.back.length > 20) state.back.shift();
  }
  state.pkg = pkg;
  state.focus = null;
}

function pressKey(key) {
  switch (key) {
    case 'back':
      if (state.back.length) {
        state.pkg = state.back.pop();
        state.focus = null;
      } else if (state.focus) {
        state.focus = null; // 첫 화면에서는 키보드(초점)만 닫는다
      }
      break;
    case 'home':
      state.back = [];
      state.pkg = LAUNCHER;
      state.focus = null;
      break;
    case 'enter':
      doEnter();
      break;
    default:
      break; // recents, notifications는 찍기만 한다
  }
}

// ---------------------------------------------------------------- 화면 그림(PNG)

const CRC_TABLE = (() => {
  const t = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    t[n] = c >>> 0;
  }
  return t;
})();

// PNG 청크용 CRC-32(IEEE). node:zlib의 crc32를 쓰지 않고 직접 구현한다.
function crc32(buf) {
  let c = 0xffffffff;
  for (const b of buf) c = CRC_TABLE[(c ^ b) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

function pngChunk(type, data) {
  const t = Buffer.from(type, 'ascii');
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(Buffer.concat([t, data])));
  return Buffer.concat([len, t, data, crc]);
}

// 8비트 RGB, 필터 0, 인터레이스 없음인 PNG
function encodePng(width, height, rgb) {
  const stride = width * 3;
  const raw = Buffer.alloc((stride + 1) * height); // 줄마다 필터 바이트(0) + 픽셀
  for (let y = 0; y < height; y++) rgb.copy(raw, y * (stride + 1) + 1, y * stride, (y + 1) * stride);
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8; // 비트 깊이
  ihdr[9] = 2; // 색 종류: 트루컬러
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    pngChunk('IHDR', ihdr),
    pngChunk('IDAT', zlib.deflateSync(raw)),
    pngChunk('IEND', Buffer.alloc(0)),
  ]);
}

const PNG_W = 108; // 화면의 1/10
const PNG_H = 240;
const BACKGROUNDS = {
  [CHAT]: [0xf2, 0xf2, 0xf7],
  'com.example.shop': [0xff, 0xf4, 0xe0],
  'com.android.settings': [0xe8, 0xf0, 0xf2],
  [LAUNCHER]: [0x1b, 0x2a, 0x3a],
};

// 지금 화면을 1/10로 줄여 요소마다 색 상자로 그린다(글자는 그리지 않는다).
function renderScreenPng() {
  const rgb = Buffer.alloc(PNG_W * PNG_H * 3);
  const bg = BACKGROUNDS[state.pkg] ?? [0xdd, 0xdd, 0xdd];
  for (let i = 0; i < rgb.length; i += 3) {
    rgb[i] = bg[0];
    rgb[i + 1] = bg[1];
    rgb[i + 2] = bg[2];
  }
  const fill = (x1, y1, x2, y2, [r, g, b]) => {
    const sx = PNG_W / SCREEN.width;
    const sy = PNG_H / SCREEN.height;
    const l = Math.max(0, Math.floor(x1 * sx));
    const t = Math.max(0, Math.floor(y1 * sy));
    const rr = Math.min(PNG_W, Math.max(l + 1, Math.ceil(x2 * sx)));
    const bb = Math.min(PNG_H, Math.max(t + 1, Math.ceil(y2 * sy)));
    for (let y = t; y < bb; y++) {
      for (let x = l; x < rr; x++) {
        const o = (y * PNG_W + x) * 3;
        rgb[o] = r;
        rgb[o + 1] = g;
        rgb[o + 2] = b;
      }
    }
  };
  const COLORS = {
    title: [0x3b, 0x6f, 0xd4], send: [0x2d, 0x7f, 0xf9], pay: [0xd6, 0x45, 0x45],
    message: [0xd6, 0xf0, 0xc8], status: [0xff, 0xe0, 0x82],
  };
  for (const n of buildNodes()) {
    const [l, t, r, b] = n.bounds;
    if (n.editable) {
      // 글 칸: 테두리(초점이 있으면 주황) 안에 흰 칸. 비밀번호 칸은 어두운 점 몇 개로 표시한다.
      fill(l, t, r, b, n.focused ? [0xff, 0x98, 0x00] : [0x88, 0x88, 0x88]);
      fill(l + 10, t + 10, r - 10, b - 10, [0xff, 0xff, 0xff]);
      if (n.password) fill(l + 40, t + 45, l + 300, t + 75, [0x44, 0x44, 0x44]);
    } else {
      fill(l, t, r, b, COLORS[n.key ?? 'title'] ?? [0xcc, 0xcc, 0xcc]);
    }
  }
  return encodePng(PNG_W, PNG_H, rgb);
}

// ---------------------------------------------------------------- 명령 처리

class CmdError extends Error {
  constructor(code, message) {
    super(message);
    this.code = code;
  }
}

const isNum = (v) => typeof v === 'number' && Number.isFinite(v);

function needNum(a, name) {
  if (!isNum(a[name])) throw new CmdError('bad_args', `${name}는 숫자여야 한다`);
  return a[name];
}

function optDuration(a) {
  if (a.duration_ms === undefined) return undefined;
  if (!isNum(a.duration_ms) || a.duration_ms <= 0) throw new CmdError('bad_args', 'duration_ms는 0보다 큰 숫자여야 한다');
  return a.duration_ms;
}

// 로그에 찍을 인자. 비밀번호 칸에 넣는 글은 가린다(그 글은 로그에도 남기지 않는다).
function printableArgs(op, a) {
  if (op === 'type' && state.focus === 'password' && typeof a.text === 'string') {
    return { ...a, text: `<가림 ${cpLen(a.text)}자>` };
  }
  return a;
}

async function uploadScreen(timeoutMs) {
  const png = renderScreenPng();
  if (png.length > limits.maxScreenBytes) throw new CmdError('failed', '화면 그림이 한도를 넘는다');
  let res;
  let body;
  try {
    // 본문은 그림 그대로다(multipart 아님). keep=short: 1시간만 둔다(app-api 8.4).
    res = await fetch(`${HTTP_BASE}/v1/files?name=screen.png&keep=short`, {
      method: 'POST',
      headers: { Authorization: `Bearer ${TOKEN}`, 'Content-Type': 'image/png' },
      body: png,
      signal: AbortSignal.timeout(timeoutMs),
    });
    body = await res.text();
  } catch (e) {
    throw new CmdError('failed', `화면 그림을 올리지 못했다: ${e.cause?.message ?? e.message}`);
  }
  let json = null;
  try { json = JSON.parse(body); } catch { /* JSON이 아니다 */ }
  if (res.status !== 201 || typeof json?.id !== 'string') {
    throw new CmdError('failed', `화면 그림을 올리지 못했다: HTTP ${res.status} ${body.slice(0, 200)}`);
  }
  log(`화면 그림 올림: ${json.id} (${png.length}바이트, ${json.mime ?? '?'})`);
  return json.id;
}

// 명령 하나를 하고 data를 돌려준다. 실패는 CmdError로 던진다.
async function execute(op, a, timeoutMs) {
  switch (op) {
    case 'info':
      return {
        package: state.pkg,
        activity: ACTIVITIES[state.pkg] ?? '.MainActivity',
        screen_on: true,
        locked: false,
        battery: state.battery,
      };

    case 'screen': {
      if (a.format !== undefined && !['jpeg', 'png'].includes(a.format)) {
        throw new CmdError('bad_args', 'format은 jpeg나 png여야 한다');
      }
      // format이 jpeg여도 PNG를 올린다(시뮬레이터에는 JPEG 인코더가 없다). 올리기는 둘 다 받는다.
      const file = await uploadScreen(Math.max(1000, Math.min(timeoutMs - 1000, 30000)));
      // width·height는 올린 그림의 픽셀(108x240으로 화면보다 작다), screen은 지금 화면의 좌표 크기다(사양 4장).
      // 데몬이 둘을 견줘 그림 좌표를 화면 좌표로 맞춘다.
      return { file, width: PNG_W, height: PNG_H, screen: { width: SCREEN.width, height: SCREEN.height } };
    }

    case 'ui': {
      let nodes = buildNodes();
      const truncated = nodes.length > limits.maxNodes;
      if (truncated) nodes = nodes.slice(0, limits.maxNodes);
      return {
        package: state.pkg,
        activity: ACTIVITIES[state.pkg] ?? '.MainActivity',
        nodes: nodes.map(({ key, ...n }, i) => ({
          id: `a${i + 1}`,
          ...n,
          text: cpCut(n.text, 200),
          desc: cpCut(n.desc, 200),
        })),
        truncated,
      };
    }

    case 'tap': {
      const x = needNum(a, 'x');
      const y = needNum(a, 'y');
      doTap(x, y);
      return {};
    }

    case 'long_press': {
      const x = needNum(a, 'x');
      const y = needNum(a, 'y');
      optDuration(a);
      log(`길게 누르기(${x}, ${y}): 시뮬레이터는 길게 누르기에 반응하지 않는다`);
      return {};
    }

    case 'swipe': {
      const [x1, y1, x2, y2] = ['x1', 'y1', 'x2', 'y2'].map((k) => needNum(a, k));
      optDuration(a);
      log(`스와이프 (${x1}, ${y1}) → (${x2}, ${y2}): 시뮬레이터는 스크롤하지 않는다`);
      return {};
    }

    case 'type': {
      if (typeof a.text !== 'string') throw new CmdError('bad_args', 'text는 문자열이어야 한다');
      if (a.submit !== undefined && typeof a.submit !== 'boolean') throw new CmdError('bad_args', 'submit은 불이어야 한다');
      if (a.append !== undefined && typeof a.append !== 'boolean') throw new CmdError('bad_args', 'append는 불이어야 한다');
      if (!state.focus) throw new CmdError('no_focus', '초점이 있는 글 칸이 없다');
      // 기본은 초점 칸의 글을 바꾼다(ACTION_SET_TEXT). append이면 뒤에 붙인다(사양 4장).
      state[state.focus] = a.append ? state[state.focus] + a.text : a.text;
      log(`글 넣기: ${state.focus} 칸에 ${cpLen(a.text)}자${a.append ? '(뒤에 붙임)' : '(바꿈)'}`);
      if (a.submit) doEnter();
      return {};
    }

    case 'key': {
      if (!KEYS.includes(a.key)) throw new CmdError('bad_args', `key는 ${KEYS.join('·')} 중 하나여야 한다`);
      log(`키: ${a.key}`);
      pressKey(a.key);
      return {};
    }

    case 'launch': {
      if (typeof a.package !== 'string' || !a.package) throw new CmdError('bad_args', 'package는 문자열이어야 한다');
      launch(a.package);
      log(`앱 열기: ${a.package}`);
      return {};
    }

    case 'apps':
      return { apps: APPS };

    default:
      throw new CmdError('unsupported', `모르는 명령이다: ${op}`);
  }
}

let busy = Promise.resolve(); // 명령은 하나씩(데몬이 순서를 지킨다. 그래도 겹치지 않게 줄을 세운다)

async function handleCommand(c, f) {
  if (typeof f.id !== 'string' || !f.id) {
    warn('id가 없는 command를 받아 무시한다');
    return;
  }
  const a = f.args && typeof f.args === 'object' && !Array.isArray(f.args) ? f.args : {};
  const timeoutMs = isNum(f.timeout_ms) && f.timeout_ms > 0 ? f.timeout_ms : DEFAULT_TIMEOUT_MS;
  log(`← 명령 ${f.id} op=${f.op} args=${JSON.stringify(printableArgs(f.op, a))} timeout=${timeoutMs}ms`);

  let result;
  try {
    const data = await execute(String(f.op), a, timeoutMs);
    result = { type: 'command_result', id: f.id, ok: true, data };
    // 답 프레임이 한도(기본 32 KB)를 넘으면 데몬이 실패로 본다.
    const size = Buffer.byteLength(JSON.stringify(result));
    if (size > limits.maxResultBytes) {
      throw new CmdError('failed', `답이 ${size}바이트로 한도(${limits.maxResultBytes})를 넘는다`);
    }
  } catch (e) {
    const code = e instanceof CmdError ? e.code : 'failed';
    const message = e instanceof CmdError ? e.message : `예기치 못한 오류: ${e?.message ?? e}`;
    result = { type: 'command_result', id: f.id, ok: false, error: { code, message } };
  }

  // 명령마다 정확히 한 번 답한다.
  if (!sendJson(c, result)) {
    warn(`연결이 끊겨 ${f.id}의 답을 보내지 못했다`);
    return;
  }
  if (result.ok) {
    const summary = f.op === 'ui' ? `요소 ${result.data.nodes.length}개` : JSON.stringify(result.data);
    log(`→ 결과 ${f.id} ok ${summary}`);
  } else {
    log(`→ 결과 ${f.id} ${red('실패')} ${result.error.code}: ${result.error.message}`);
  }
}

// ---------------------------------------------------------------- 연결

function sendJson(c, frame) {
  if (c.closed || c.ws.readyState !== WebSocket.OPEN) return false;
  c.ws.send(JSON.stringify(frame));
  return true;
}

function runConnection() {
  return new Promise((resolve) => {
    const ws = new WebSocket(WS_URL);
    const c = {
      ws,
      welcomed: false,
      closed: false,
      fatal: false,
      waitMs: null,
      pingTimer: null,
      pongTimer: null,
      helloTimer: null,
    };

    let done = false;
    const finish = () => {
      if (done) return;
      done = true;
      c.closed = true;
      clearInterval(c.pingTimer);
      clearTimeout(c.pongTimer);
      clearTimeout(c.helloTimer);
      resolve(c);
    };
    c.close = () => {
      try { ws.close(); } catch { /* 이미 닫혔다 */ }
      setTimeout(finish, 3000);
    };

    ws.addEventListener('open', () => {
      log(`연결됨: ${WS_URL}`);
      ws.send(JSON.stringify(helloFrame()));
      c.helloTimer = setTimeout(() => {
        warn('welcome이 15초 안에 오지 않아 끊는다');
        c.close();
      }, 15000);
    });
    ws.addEventListener('message', (ev) => onMessage(c, ev));
    ws.addEventListener('error', (ev) => {
      warn(`연결 오류${ev?.message ? `: ${ev.message}` : ''}`);
      setTimeout(finish, 2000);
    });
    ws.addEventListener('close', (ev) => {
      log(`연결 끊김(코드 ${ev.code}${ev.reason ? `, ${ev.reason}` : ''})`);
      finish();
    });
  });
}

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
    case 'command':
      busy = busy.then(() => handleCommand(c, f)).catch((e) => fail(`명령 처리 실패: ${e.message}`));
      break;
    case 'error':
      onError(c, f);
      break;
    case 'ping':
      sendJson(c, { type: 'pong' });
      break;
    case 'pong':
      clearTimeout(c.pongTimer);
      break;
    default:
      log(`모르는 프레임 무시: ${f?.type}`);
  }
}

function onWelcome(c, f) {
  clearTimeout(c.helloTimer);
  c.welcomed = true;
  log(`welcome v${f.v} 클라이언트=${f.client} 이름="${f.name}" 역할=${f.role}`);
  if (f.role !== 'device') warn(`역할이 device가 아니다(${f.role}). 안드로이드 기기 토큰이 아닌 것 같다`);
  const al = f.android;
  if (!al) {
    warn('welcome에 android 블록이 없다. 이 데몬이 안드로이드 기기를 모르는 것 같다');
  } else if (al.accepted === false) {
    // 연결은 유지된다(이벤트는 보낼 수 있다). 명령은 오지 않는다.
    warn(`데몬이 안드로이드 명령을 받지 않는다: ${al.reason ?? '이유 없음'}. 토큰에 android_control 범위를 켠다`);
  } else {
    if (isNum(al.max_result_bytes)) limits.maxResultBytes = al.max_result_bytes;
    if (isNum(al.max_screen_bytes)) limits.maxScreenBytes = al.max_screen_bytes;
    if (isNum(al.max_nodes)) limits.maxNodes = al.max_nodes;
    log(`안드로이드 명령 받음: 답 ${limits.maxResultBytes}바이트, 화면 그림 ${limits.maxScreenBytes}바이트, 요소 ${limits.maxNodes}개까지`);
  }
  // app-api 5.7: 30초마다 ping, pong이 10초 넘게 없으면 다시 연결한다.
  c.pingTimer = setInterval(() => {
    if (!sendJson(c, { type: 'ping' })) return;
    clearTimeout(c.pongTimer);
    c.pongTimer = setTimeout(() => {
      warn('pong이 10초 넘게 없어 다시 연결한다');
      c.close();
    }, 10000);
  }, 30000);
}

function onError(c, f) {
  fail(`${f.code}: ${f.message ?? ''}`);
  switch (f.code) {
    case 'unauthorized':
      fail('토큰이 틀렸거나 취소됐다. 관리 페이지에서 새로 발급해 LUCIA_TOKEN에 넣는다. 끝낸다');
      c.fatal = true;
      break;
    case 'unsupported_role':
      fail('데몬이 기기 역할을 받지 않는다(이벤트 입구가 없는 데몬일 수 있다). 끝낸다');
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
      break; // forbidden, bad_frame, closed 등은 보여 주기만 한다
  }
  if (c.fatal) process.exit(1);
}

async function main() {
  log(`안드로이드 시뮬레이터: ${SCREEN.width}x${SCREEN.height}, 앱 ${CHAT}, 명령 ${ABILITIES.length}개`);
  process.on('SIGINT', () => process.exit(0));

  // 다시 연결: 1초에서 시작해 두 배씩 30초까지, 흔들림을 섞는다. welcome을 받은 연결 뒤에는 1초로 되돌린다.
  let delay = 1000;
  for (;;) {
    const c = await runConnection();
    if (c.fatal) process.exit(1);
    const base = c.welcomed ? 1000 : delay;
    const wait = c.waitMs ?? Math.round(base * (0.8 + Math.random() * 0.4));
    delay = Math.min(base * 2, 30000);
    log(`${(wait / 1000).toFixed(1)}초 뒤 다시 연결한다`);
    await new Promise((r) => setTimeout(r, wait));
  }
}

main().catch((e) => {
  fail(e?.stack ?? String(e));
  process.exit(1);
});
