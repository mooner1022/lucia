// 관리 화면 조작 흐름 검사: 실제 브라우저가 실제 서버(시험 데이터 서버의 진짜 라우터)에 대해 화면을 "써 본다"(결정 0061).
//
// check.mjs가 화면의 배치를 보는 것과 달리, 여기서는 사람이 하는 조작(로그인, 메뉴 이동, 폼 보내기, 묻는 창, 모바일 메뉴,
// 원격 화면 누르기, 자동 새로고침, 로그아웃 …)이 서버와 제대로 오가는지 본다. 서버는 데몬의 시험 서버다: 로그인·세션·CSRF·
// 쓰기 처리기·보안 머리는 진짜이고, GET의 화면 데이터만 시험 데이터다(저장소는 비어 있다). 그래서 쓰기 동작의 "성공"이
// 화면 데이터를 바꾸지는 않는다. 여기서 보는 것은 요청이 알맞은 처리기에 알맞은 필드로 닿고 그 답의 안내가 화면에 보이는가이다.
//
// 먼저 화면을 빌드하고 시험 데이터 서버를 띄워 둔다. 한 번에 하려면 web/admin/e2e/run.sh --flows 를 쓴다.
//
//   node e2e/flows.mjs [--base http://127.0.0.1:47890] [--only <단계 이름 일부>] [--viewports desktop,phone]
//
// 데스크톱(1280x900)에서 전부, 휴대폰(360x780, 터치)에서 [m] 표시가 붙은 흐름을 다시 본다.
// 단계마다 "통과/실패" 한 줄을 찍고, 실패해도 다음 단계로 간다. 하나라도 실패하면 종료 코드 1, 서버에 닿지 못하면 2.
// 실패 때의 스크린샷은 <out>/flows/ 에 남는다. 환경 변수: LUCIA_E2E_PASSWORD(기본 fixture-password-123), LUCIA_E2E_LIBS, LUCIA_E2E_FONTS.
//
// 주의(이 검사가 일부러 피하는 것): CSP를 우회하는 도구(bypassCSP, addScriptTag, addStyleTag)는 쓰지 않는다. 기대하는 콘솔 오류
// (일부러 부른 401 같은 것)는 단계가 "기대"로 미리 적어 두고, 그 밖의 콘솔 오류·페이지 오류·CSP 위반·다른 출처 요청은 실패로 센다.

import { mkdirSync, readFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { crc32, deflateSync } from 'node:zlib';
import { launchBrowser } from './launch.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const PASSWORD = process.env.LUCIA_E2E_PASSWORD ?? 'fixture-password-123';

// ---------- 인자 ----------
function usage(message) {
  if (message) console.error(`인자 오류: ${message}\n`);
  console.error('사용법: node e2e/flows.mjs [--base URL] [--only 단계이름일부] [--viewports desktop,phone] [--out 디렉터리]');
  process.exit(2);
}

const VIEWPORTS = {
  desktop: { key: 'desktop', label: '데스크톱', viewport: { width: 1280, height: 900 }, mobile: false },
  phone: { key: 'phone', label: '휴대폰', viewport: { width: 360, height: 780 }, mobile: true },
};

function parseArgs(argv) {
  const opts = { base: 'http://127.0.0.1:47890', only: '', viewports: ['desktop', 'phone'], out: join(here, 'out') };
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === '--help' || arg === '-h') usage();
    const value = argv[++i];
    if (value === undefined) usage(`${arg}에 값이 없습니다`);
    switch (arg) {
      case '--base': opts.base = value.replace(/\/$/, ''); break;
      case '--only': opts.only = value; break;
      case '--viewports': opts.viewports = value.split(',').filter(Boolean); break;
      case '--out': opts.out = resolve(value); break;
      default: usage(`알 수 없는 인자 ${arg}`);
    }
  }
  for (const v of opts.viewports) if (!VIEWPORTS[v]) usage(`뷰포트 ${v}는 desktop, phone 중 하나`);
  return opts;
}

// ---------- 바탕 도구 ----------
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

function fail(message) {
  throw new Error(message);
}
function ok(condition, message) {
  if (!condition) fail(message);
}
function eq(actual, expected, what) {
  if (actual !== expected) fail(`${what}: 기대 ${JSON.stringify(expected)}, 실제 ${JSON.stringify(actual)}`);
}
function near(actual, expected, tolerance, what) {
  if (!(Math.abs(actual - expected) <= tolerance)) fail(`${what}: 기대 ${expected}±${tolerance}, 실제 ${actual}`);
}

/** 조건이 참이 될 때까지 기다린다(시간이 지나도 안 되면 what과 함께 실패). */
async function until(check, what, timeout = 5000) {
  const started = Date.now();
  for (;;) {
    let value;
    try {
      value = await check();
    } catch {
      value = false;
    }
    if (value) return value;
    if (Date.now() - started > timeout) fail(`${what}(${timeout}ms 안에 되지 않음)`);
    await sleep(40);
  }
}

/** 글자가 든 작은 PNG(회색 한 색). 서버가 그림으로 받아들일 모양만 갖춘다. */
function makePng(width, height) {
  const chunk = (type, data) => {
    const length = Buffer.alloc(4);
    length.writeUInt32BE(data.length);
    const body = Buffer.concat([Buffer.from(type, 'latin1'), data]);
    const crc = Buffer.alloc(4);
    crc.writeUInt32BE(crc32(body) >>> 0);
    return Buffer.concat([length, body, crc]);
  };
  const head = Buffer.alloc(13);
  head.writeUInt32BE(width, 0);
  head.writeUInt32BE(height, 4);
  head[8] = 8; // 8비트
  head[9] = 0; // 회색
  const raw = Buffer.alloc((width + 1) * height, 0x90);
  for (let y = 0; y < height; y++) raw[y * (width + 1)] = 0; // 줄마다 거르개 바이트 0
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk('IHDR', head),
    chunk('IDAT', deflateSync(raw)),
    chunk('IEND', Buffer.alloc(0)),
  ]);
}

// ---------- 진단(콘솔·CSP·다른 출처) ----------
// 일부러 4xx를 부르는 단계는 `expect`로 "이 상태 번호가 올 것"을 미리 적는다. 브라우저는 그런 요청마다
// "Failed to load resource … status of 401" 콘솔 오류를 찍으므로, 그 글도 같은 기대로 걸러진다.
function makeDiag(base) {
  const origin = new URL(base).origin;
  const events = [];
  const allowances = [];
  let stepName = '(단계 밖)';

  const matches = (allowance, event) => {
    if (event.kind === 'http' && allowance.statuses?.includes(event.status)) return true;
    if (event.kind === 'console.error') {
      const failed = /Failed to load resource: the server responded with a status of (\d+)/.exec(event.text);
      if (failed && allowance.statuses?.includes(Number(failed[1]))) return true;
      if (allowance.console && allowance.console.test(event.text)) return true;
    }
    return false;
  };
  const record = (kind, text, extra = {}) => {
    const event = { kind, text: String(text).replace(/\s+/g, ' ').slice(0, 300), step: stepName, ...extra };
    const allowance = allowances.find((a) => matches(a, event));
    if (allowance) {
      allowance.seen++;
      return;
    }
    events.push(event);
  };

  return {
    events,
    setStep(name) {
      stepName = name;
    },
    /** 기대를 건다. 돌려받은 것의 `release()`로 거두고, `seen`은 걸러 낸 횟수다. */
    expect(spec) {
      const allowance = { ...spec, seen: 0 };
      allowances.push(allowance);
      allowance.release = () => {
        const at = allowances.indexOf(allowance);
        if (at >= 0) allowances.splice(at, 1);
      };
      return allowance;
    },
    record,
    attach(page, context) {
      page.on('console', (message) => {
        if (message.type() === 'error') record('console.error', message.text());
      });
      page.on('pageerror', (error) => record('pageerror', error?.stack?.split('\n').slice(0, 2).join(' ') ?? error));
      page.on('response', (response) => {
        const url = response.url();
        if (url.startsWith(origin) && response.status() >= 400) record('http', `${response.status()} ${url.slice(origin.length)}`, { status: response.status() });
      });
      page.on('requestfailed', (request) => {
        const why = request.failure()?.errorText ?? '';
        if (request.url().startsWith(origin) && !/ERR_ABORTED/.test(why)) record('requestfailed', `${request.url().slice(origin.length)} ${why}`);
      });
      page.on('request', (request) => {
        const url = request.url();
        if (/^(data|blob|about):/.test(url)) return;
        if (new URL(url).origin !== origin) record('cross-origin', url);
      });
      return context.exposeBinding('__lfCsp', (_source, text) => record('csp', text));
    },
  };
}

// ---------- 맥락(뷰포트 하나) ----------
async function newContext(browser, vp, opts) {
  const context = await browser.newContext({
    viewport: vp.viewport,
    deviceScaleFactor: 1,
    locale: 'ko-KR',
    colorScheme: 'light',
    hasTouch: vp.mobile,
    isMobile: vp.mobile,
  });
  context.setDefaultTimeout(6000);
  const page = await context.newPage();
  const diag = makeDiag(opts.base);
  const ctx = {
    vp,
    opts,
    base: opts.base,
    context,
    page,
    diag,
    /** 지금까지의 요청(시간순). 단계는 `mark = ctx.reqs.length`를 잡아 두고 그 뒤의 것만 본다. */
    reqs: [],
    /** 페이지 안 fetch가 보낸 FormData(파일 부분은 이름·종류·크기만). */
    forms: [],
    /** 기다리는 묻는 창(alert·confirm) 처리: { action: 'accept'|'dismiss', seen: null|{type, message} } */
    dialogs: [],
    unexpectedDialogs: [],
    notes: [],
  };

  await context.addInitScript(() => {
    document.addEventListener('securitypolicyviolation', (e) => {
      window.__lfCsp?.(`${e.violatedDirective}: ${e.blockedURI || 'inline'} (${e.sourceFile || ''}:${e.lineNumber || 0})`);
    });
    // 폼 본문을 읽어 둔다(파일이 든 multipart는 Playwright가 본문을 못 주는 때가 있다). 앱의 동작은 바꾸지 않는다.
    const original = window.fetch;
    window.fetch = function (input, init) {
      try {
        const body = init?.body;
        if (body instanceof FormData) {
          const entries = [];
          for (const [key, value] of body.entries()) {
            entries.push([key, typeof value === 'string' ? value : { file: value.name, type: value.type, size: value.size }]);
          }
          window.__lfForm?.(JSON.stringify({ url: String(input), entries }));
        }
      } catch {
        // 기록하지 못해도 보내기는 그대로 간다.
      }
      return original.apply(this, arguments);
    };
  });
  await diag.attach(page, context);
  await context.exposeBinding('__lfForm', (_source, text) => ctx.forms.push(JSON.parse(text)));

  page.on('request', (request) => {
    const url = new URL(request.url());
    const headers = request.headers();
    ctx.reqs.push({
      method: request.method(),
      path: url.pathname,
      search: url.search,
      type: request.resourceType(),
      accept: headers.accept ?? '',
      contentType: headers['content-type'] ?? '',
      request,
    });
  });

  // 묻는 창: 단계가 미리 걸어 둔 것만 받는다. 페이지를 떠날 때의 beforeunload는 그냥 보낸다.
  page.on('dialog', async (dialog) => {
    if (dialog.type() === 'beforeunload') {
      await dialog.accept().catch(() => {});
      return;
    }
    const wanted = ctx.dialogs.shift();
    if (!wanted) {
      ctx.unexpectedDialogs.push(`${dialog.type()}: ${dialog.message()}`);
      await dialog.dismiss().catch(() => {});
      return;
    }
    wanted.seen = { type: dialog.type(), message: dialog.message() };
    await (wanted.action === 'accept' ? dialog.accept() : dialog.dismiss()).catch(() => {});
  });
  return ctx;
}

/** 다음 묻는 창을 이렇게 처리하겠다고 걸어 둔다. 돌려받은 것의 `seen`이 채워지면 창이 떴던 것이다. */
function expectDialog(ctx, action) {
  const wanted = { action, seen: null };
  ctx.dialogs.push(wanted);
  return wanted;
}

/** API로 로그인한다(--only로 로그인 단계를 건너뛸 때). */
async function apiLogin(ctx) {
  const response = await ctx.context.request.post(`${ctx.base}/login`, {
    form: { password: PASSWORD },
    headers: { Accept: 'application/json' },
    maxRedirects: 0,
  });
  ok(response.ok(), `API 로그인 실패(HTTP ${response.status()})`);
}

// ---------- 화면 도구 ----------
/** 앱이 그릴 것을 다 그릴 때까지(제목이 생기고 진행 막대가 사라질 때). */
/**
 * 다루려는 것을 화면에 보이게 한다. 타일(Board·Tile)의 닫힌 "자세히" 창 안에 든 것이면 사람이 하듯 그 타일을 눌러 창을 연다.
 * 다른 타일의 창이 열려 있으면 먼저 닫는다(열린 창은 바깥을 누르지 못하게 막는다).
 */
async function show(locator) {
  const target = locator.first();
  const closed = await target
    .evaluate((el) => {
      for (const d of document.querySelectorAll('dialog[data-tile][open]')) if (!d.contains(el)) d.close();
      const own = el.closest('dialog[data-tile]');
      return !!own && !own.open;
    })
    .catch(() => false);
  if (closed) {
    const face = target.locator('xpath=ancestor::dialog[@data-tile][1]/preceding-sibling::button[1]');
    await face.scrollIntoViewIfNeeded();
    await face.click();
  }
  await target.scrollIntoViewIfNeeded();
}

async function settled(ctx) {
  await ctx.page.locator('main#main h1').first().waitFor();
  await ctx.page.locator('[role=progressbar]').waitFor({ state: 'detached' }).catch(() => {});
  await sleep(60);
}

/** 주소를 문서째 연다(그 단계의 깨끗한 시작). */
async function open(ctx, path) {
  await ctx.page.goto(ctx.base + path, { waitUntil: 'load' });
  await settled(ctx);
}

const pathOf = (ctx) => {
  const url = new URL(ctx.page.url());
  return url.pathname + url.search;
};
const h1Of = async (ctx) => (await ctx.page.locator('main#main h1').first().innerText()).trim();

/** 문서 이동이 없었음을 요청 기록과 창 표지로 함께 확인한다. */
async function expectNoDocumentLoad(ctx, mark, marker, what) {
  const documents = ctx.reqs.slice(mark).filter((r) => r.type === 'document').map((r) => r.path + r.search);
  eq(documents.length, 0, `${what}: 문서를 다시 받은 요청 ${JSON.stringify(documents)}`);
  eq(await ctx.page.evaluate(() => window.__flowMarker), marker, `${what}: 창 표지가 사라졌다(문서가 새로 열림)`);
}

async function setMarker(ctx) {
  const marker = `m${Math.random().toString(36).slice(2)}`;
  await ctx.page.evaluate((value) => {
    window.__flowMarker = value;
  }, marker);
  return marker;
}

/** 이 세션의 CSRF 토큰(화면이 보내는 값과 같아야 한다). */
async function csrfOf(ctx) {
  const response = await ctx.context.request.get(`${ctx.base}/system`, { headers: { Accept: 'application/json' } });
  ok(response.ok(), `CSRF를 읽을 화면 데이터를 못 받았다(HTTP ${response.status()})`);
  return (await response.json()).csrf;
}

/** mark 뒤에 이 경로로 간 POST. */
const postsTo = (ctx, mark, path) => ctx.reqs.slice(mark).filter((r) => r.method === 'POST' && r.path === path);

/** POST가 나가길 기다리고, 잠시 더 두어 "정확히 하나"인지 본다. */
async function exactlyOnePost(ctx, mark, path, what = path) {
  await until(() => postsTo(ctx, mark, path).length > 0, `${what}로 간 POST가 없다`);
  await sleep(900);
  const posts = postsTo(ctx, mark, path);
  eq(posts.length, 1, `${what}로 간 POST 수`);
  return posts[0];
}

const bodyOf = (post) => new URLSearchParams(post.request.postData() ?? '');

/** 처리 결과 안내(flash)를 기다려 읽는다. */
async function flashOf(ctx) {
  const box = ctx.page.locator('main#main .flash');
  await box.waitFor({ state: 'visible' });
  return box.evaluate((el) => ({
    role: el.getAttribute('role'),
    classes: [...el.classList],
    text: (el.querySelector('p')?.textContent ?? '').trim(),
  }));
}

/** 안내가 기대한 결·역할·글인가. tone: ok|info|warn|bad. text: 글 일부(문자열) 또는 정규식. */
async function expectFlash(ctx, { tone, text }) {
  const flash = await flashOf(ctx);
  ok(flash.classes.includes(tone), `안내의 결: 기대 ${tone}, 실제 ${flash.classes.join(' ')}(글: ${flash.text})`);
  eq(flash.role, tone === 'bad' ? 'alert' : 'status', `안내의 role(결 ${tone})`);
  const matched = text instanceof RegExp ? text.test(flash.text) : flash.text.includes(text);
  ok(matched, `안내의 글: 기대 ${text}, 실제 "${flash.text}"`);
  return flash;
}

/** 화면 폭에 맞는 메뉴로 이동한다(결정 0083). 넓은 화면은 주 메뉴(홈 + 카테고리, 지금 카테고리는 그 안의 화면까지), 휴대폰은 아래 막대의 홈이나 "전체" 메뉴. */
const QUICK = ['홈'];
const drawer = (ctx) => ctx.page.locator('dialog[aria-label="전체 메뉴"]');
const MAP = 'nav[aria-label="전체 메뉴(카테고리와 화면)"]';
async function openDrawer(ctx) {
  await ctx.page.locator('nav[aria-label="빠른 메뉴"]').getByRole('button', { name: '전체' }).click();
  await until(() => drawer(ctx).evaluate((d) => d.open), '"전체"를 눌러도 메뉴 창이 열리지 않는다');
}
async function clickNav(ctx, label) {
  const name = new RegExp(`^${label}`);
  if (!ctx.vp.mobile) {
    await ctx.page.locator('nav[aria-label="주 메뉴"]').getByRole('link', { name }).click();
  } else if (QUICK.includes(label)) {
    await ctx.page.locator('nav[aria-label="빠른 메뉴"]').getByRole('link', { name }).click();
  } else {
    await openDrawer(ctx);
    await drawer(ctx).locator(MAP).getByRole('link', { name }).first().click();
  }
}

/** 메뉴(사이드바·아래 막대)에서 지금 자리라고 표시된 칸의 주소: 주 메뉴는 홈(aria-current="page")이나 지금 카테고리(aria-current="true"). */
async function currentLinks(ctx) {
  return ctx.page.evaluate(() => {
    const out = {};
    for (const nav of document.querySelectorAll('nav[aria-label]')) {
      const label = nav.getAttribute('aria-label');
      if (label === '주 메뉴') {
        out[label] = [...nav.querySelectorAll('a[aria-current]')]
          .filter((a) => a.getAttribute('aria-current') === 'true' || a.getAttribute('href') === '/')
          .map((a) => a.getAttribute('href'));
      } else if (label === '빠른 메뉴') {
        out[label] = [...nav.querySelectorAll('[aria-current="page"]')].map((a) => a.getAttribute('href'));
      }
    }
    return out;
  });
}

/** 카테고리 안의 화면 목록: 넓은 화면은 사이드바의 펼친 카테고리, 좁은 화면은 제목 아래의 화면 줄(보이는 쪽을 쓴다). */
const TABS = '[aria-label$="의 화면"]:visible';
/** 그 목록에서 지금 화면이라고 표시된 것의 글(숫자 배지는 뺀다). */
const tabCurrent = (ctx) => ctx.page.locator(`${TABS} [aria-current="page"] span`).first().innerText().then((t) => t.trim());
/** 그 목록의 화면을 누른다. */
const clickTab = (ctx, name) => ctx.page.locator(TABS).getByRole('link', { name: new RegExp(`^${name}`) }).click();

/** 지금 화면이 href(주 메뉴 칸: 홈이나 카테고리의 주소)로 표시되어 있다: 메뉴마다 그 링크만, 많아야 하나. */
async function expectCurrent(ctx, href) {
  const current = await currentLinks(ctx);
  // 주 메뉴는 휴대폰에서도 DOM에 있다(사이드바가 숨을 뿐).
  eq(JSON.stringify(current['주 메뉴']), JSON.stringify([href]), '주 메뉴의 aria-current');
  if (ctx.vp.mobile) {
    const quick = current['빠른 메뉴'];
    eq(JSON.stringify(quick), JSON.stringify(href === '/' ? [href] : []), '빠른 메뉴의 aria-current');
  }
}

// ---------- 단계 ----------
const results = [];

async function step(ctx, name, options, run) {
  const label = `[${ctx.vp.label}] ${name}`;
  if (ctx.opts.only && !name.includes(ctx.opts.only)) return;
  if (options.m === false && ctx.vp.mobile) return;
  if (options.phoneOnly && !ctx.vp.mobile) return;
  ctx.diag.setStep(name);
  ctx.unexpectedDialogs.length = 0;
  ctx.dialogs.length = 0;
  ctx.notes.length = 0;
  const allowance = options.expect ? ctx.diag.expect(options.expect) : null;
  let problem = null;
  try {
    await run(allowance);
    if (ctx.unexpectedDialogs.length > 0) fail(`예상하지 못한 묻는 창: ${ctx.unexpectedDialogs.join(' | ')}`);
  } catch (error) {
    problem = String(error?.message ?? error).split('\n').slice(0, 3).join(' / ');
    try {
      const dir = join(ctx.opts.out, 'flows');
      mkdirSync(dir, { recursive: true });
      await ctx.page.screenshot({ path: join(dir, `${ctx.vp.key}-${name.replace(/[^0-9A-Za-z가-힣]+/g, '-')}.png`) });
    } catch {
      // 스크린샷을 못 찍어도 결과는 그대로다.
    }
  } finally {
    await sleep(120); // 브라우저의 콘솔 글은 응답보다 조금 늦게 온다
    allowance?.release();
  }
  results.push({ label, ok: problem === null, problem });
  console.log(`${problem === null ? '통과' : '실패'}  ${label}${problem === null ? '' : ` — ${problem}`}`);
  for (const note of ctx.notes) console.log(`        참고: ${note}`);
}

// ---------- 본 흐름 ----------
const opts = parseArgs(process.argv.slice(2));
const fixtures = JSON.parse(readFileSync(join(here, '../fixtures/index.json'), 'utf8'));
const memoryEntryUrl = fixtures.pages.find((p) => p.set === 'full' && p.name === 'memory/entry')?.url;
ok(memoryEntryUrl, 'fixtures/index.json에 memory/entry가 없습니다');
// 탭 제목은 "<화면 이름> · <보이는 이름>"이다(결정 0064). 시험 서버의 기본 묶음(full)의 이름.
const siteName = JSON.parse(readFileSync(join(here, '../fixtures/sets/full.json'), 'utf8')).name;
ok(siteName, 'fixtures/sets/full.json에 name이 없습니다');

try {
  await fetch(`${opts.base}/login?fixture=login`, { signal: AbortSignal.timeout(4000), redirect: 'manual' });
} catch {
  console.error(
    `서버에 닿지 못했습니다: ${opts.base}\n` +
      '먼저 web/admin/e2e/run.sh --flows 로 한 번에 돌리거나, 시험 데이터 서버를 띄웁니다:\n' +
      '  LUCIA_UI_FIXTURE_ADDR=127.0.0.1:47890 cargo test -p luciad serve_ui_fixtures -- --ignored --nocapture',
  );
  process.exit(2);
}

let launched;
try {
  launched = await launchBrowser();
} catch (error) {
  console.error(error.message);
  process.exit(2);
}
const { browser, notes: browserNotes } = launched;
for (const note of browserNotes) console.error(`안내: ${note}`);
process.on('SIGINT', () => browser.close().finally(() => process.exit(130)));

const startedAt = Date.now();

async function runViewport(vp) {
  const ctx = await newContext(browser, vp, opts);
  const { page } = ctx;
  const loggedIn = { value: false };
  try {
    // ===== 1. 화면에서 로그인 [m] =====
    await step(ctx, '1 로그인(화면에서)', { expect: { statuses: [401] } }, async () => {
      await page.goto(`${ctx.base}/`);
      await page.waitForURL(`${ctx.base}/login`);
      const password = page.getByLabel('관리 비밀번호');
      await password.waitFor();
      eq(await page.locator('nav').count(), 0, '로그인 화면에 메뉴가 있다');
      // 틀린 비밀번호: 오류 안내가 뜨고 로그인 화면에 머문다.
      await password.fill('wrong-password-for-flow-test');
      await page.getByRole('button', { name: '로그인' }).click();
      const alert = page.getByRole('alert').filter({ hasText: '비밀번호가 틀렸습니다' });
      await alert.waitFor();
      eq(new URL(page.url()).pathname, '/login', '틀린 비밀번호 뒤 주소');
      ok(await page.getByLabel('관리 비밀번호').isVisible(), '틀린 비밀번호 뒤 로그인 폼이 사라졌다');
      // 맞는 비밀번호: 홈과 틀(메뉴)이 나온다(시험 서버는 초기 설정 안내를 끈 채 시작해 첫 화면이 홈이다. 8d가 켜고 끈다).
      await page.getByLabel('관리 비밀번호').fill(PASSWORD);
      await page.getByRole('button', { name: '로그인' }).click();
      await page.waitForURL(`${ctx.base}/`);
      await settled(ctx);
      eq(await h1Of(ctx), '홈', '로그인 뒤 제목');
      const shell = ctx.vp.mobile ? 'nav[aria-label="빠른 메뉴"]' : 'nav[aria-label="주 메뉴"]';
      ok(await page.locator(shell).isVisible(), '로그인 뒤 메뉴(틀)가 보이지 않는다');
      // 세션 쿠키 속성.
      const cookie = (await ctx.context.cookies()).find((c) => c.name === 'lucia_admin');
      ok(cookie, '세션 쿠키 lucia_admin이 없다');
      ok(cookie.httpOnly, '세션 쿠키가 HttpOnly가 아니다');
      eq(cookie.sameSite, 'Strict', '세션 쿠키 SameSite');
      ok(!(await page.evaluate(() => document.cookie)).includes('lucia_admin'), '스크립트가 세션 쿠키를 읽을 수 있다');
      loggedIn.value = true;
    });
    if (!loggedIn.value) {
      // 앞 단계가 실패했거나 건너뛰었다: 나머지를 이어 볼 수 있게 API로 로그인해 둔다.
      await apiLogin(ctx);
      await open(ctx, '/');
    }

    // ===== 2. 문서를 다시 받지 않는 이동 [m] =====
    await step(ctx, '2 이동(문서 다시 받기 없이)', {}, async () => {
      await open(ctx, '/');
      const marker = await setMarker(ctx);
      const mark = ctx.reqs.length;
      const seen = [await h1Of(ctx)];
      const visit = async (label, path, href) => {
        await clickNav(ctx, label);
        await until(async () => pathOf(ctx) === path && (await h1Of(ctx)) !== seen.at(-1), `${label}으로 가도 주소·제목이 바뀌지 않는다(주소 ${pathOf(ctx)})`);
        seen.push(await h1Of(ctx));
        await expectCurrent(ctx, href);
        // 화면을 옮기면 초점이 본문(#main)으로 가고 문서 제목도 새 화면을 따른다.
        const focused = () => page.evaluate(() => document.activeElement?.id || document.activeElement?.tagName.toLowerCase());
        await until(async () => (await focused()) === 'main', `${label}으로 간 뒤 초점이 본문(#main)으로 오지 않는다(초점: ${await focused()})`);
        // 문서 제목은 화면 제목(h1)으로 시작한다: 개요는 "카테고리 · 이름", 다른 화면은 "화면 · 카테고리 · 이름".
        ok((await page.title()).startsWith(seen.at(-1)) && (await page.title()).endsWith(` · ${siteName}`), `${label}으로 간 뒤 문서 제목: ${await page.title()}`);
        if (ctx.vp.mobile) ok(!(await drawer(ctx).evaluate((d) => d.open)), `${label}을 고른 뒤 메뉴 창이 닫히지 않았다`);
      };
      await visit('할 일', '/work', '/work');
      await visit('연결', '/connections', '/connections');
      const connTitle = seen.at(-1);
      // 카테고리 안의 화면: 주 메뉴의 "연결" 칸은 그대로 켜져 있다(결정 0083). 카테고리는 첫 화면(대화 채널)으로 간다.
      eq(await tabCurrent(ctx), '대화 채널', '연결의 화면 목록의 처음 표시');
      await clickTab(ctx, 'Google·알림');
      await until(async () => pathOf(ctx) === '/connections/google' && (await tabCurrent(ctx)) === 'Google·알림', '탭 "Google·알림"으로 가지지 않는다');
      await expectCurrent(ctx, '/connections');
      // 뒤로·앞으로.
      await page.goBack();
      await until(async () => pathOf(ctx) === '/connections' && (await tabCurrent(ctx)) === '대화 채널', '뒤로 가기가 /connections를 그리지 않는다');
      eq(await h1Of(ctx), connTitle, '뒤로 간 /connections의 제목');
      await page.goBack();
      // 뒤로 가기는 주소가 먼저 바뀌고 화면은 서버의 답을 받은 뒤에 바뀐다.
      await until(async () => pathOf(ctx) === '/work' && (await h1Of(ctx)) === seen[1], `뒤로 가기(두 번째)가 /work를 그리지 않는다(주소 ${pathOf(ctx)}, 제목 ${await h1Of(ctx)})`);
      await page.goForward();
      await until(async () => pathOf(ctx) === '/connections', '앞으로 가기가 /connections로 가지 않는다');
      await page.goForward();
      await until(async () => pathOf(ctx) === '/connections/google' && (await tabCurrent(ctx)) === 'Google·알림', '앞으로 가기(두 번째)가 /connections/google을 그리지 않는다');
      await expectNoDocumentLoad(ctx, mark, marker, '메뉴 이동·뒤로·앞으로');
      // 주소를 바로 여는 것(깊은 링크). 옛 주소(/settings/notify)는 새 탭으로 넘어간다.
      await open(ctx, '/settings/notify');
      await until(() => pathOf(ctx) === '/connections/google', `옛 주소 /settings/notify가 /connections/google로 넘어가지 않는다(${pathOf(ctx)})`);
      eq(await tabCurrent(ctx), 'Google·알림', '/settings/notify를 바로 열었을 때 탭');
      eq(await h1Of(ctx), 'Google·알림', '/settings/notify를 바로 열었을 때 제목');
      const api = await ctx.context.request.get(ctx.base + memoryEntryUrl, { headers: { Accept: 'application/json' } });
      const title = (await api.json()).extra.entry.title;
      await open(ctx, memoryEntryUrl);
      eq(await h1Of(ctx), title, `${memoryEntryUrl}를 바로 열었을 때 제목`);
      eq(pathOf(ctx), memoryEntryUrl, '깊은 링크 뒤 주소');
    });

    // 휴대폰: 펼침 메뉴의 열고 닫기(초점, 닫기 단추, Esc).
    await step(ctx, '2b 휴대폰 펼침 메뉴(열기·초점·닫기)', { phoneOnly: true }, async () => {
      await open(ctx, '/work');
      const state = () =>
        drawer(ctx).evaluate((d) => ({ open: d.open, modal: d.matches(':modal'), focusIn: d.contains(document.activeElement), focus: document.activeElement?.tagName }));
      await openDrawer(ctx);
      let s = await state();
      ok(s.modal, '메뉴 창이 :modal이 아니다');
      ok(s.focusIn, `메뉴 창을 열었는데 초점이 창 밖에 있다(${s.focus})`);
      // 창 뒤의 것은 초점을 받지 못한다.
      const behind = await page.evaluate(() => {
        const link = [...document.querySelectorAll('main a[href], header a[href]')].find((a) => a.getClientRects().length > 0 && !a.closest('dialog'));
        if (!link) return null;
        link.focus();
        return document.activeElement === link;
      });
      ok(behind === false, `메뉴 창 뒤의 링크가 초점을 받았다(${behind})`);
      await page.keyboard.press('Escape');
      await until(async () => !(await state()).open, 'Esc로 메뉴 창이 닫히지 않는다');
      ok(
        await page.evaluate(() => document.activeElement?.tagName === 'BUTTON' && document.activeElement.textContent.includes('전체')),
        'Esc로 닫은 뒤 초점이 "전체" 단추로 돌아오지 않았다',
      );
      // 창 밖(어두운 막)을 누르면 닫힌다.
      await openDrawer(ctx);
      await page.touchscreen.tap(8, 400);
      await until(async () => !(await state()).open, '메뉴 창 밖을 눌러도 닫히지 않는다');
      eq(pathOf(ctx), '/work', '창 밖을 눌렀을 뿐인데 주소가 바뀌었다');
      await openDrawer(ctx);
      await drawer(ctx).getByRole('button', { name: '닫기' }).click();
      await until(async () => !(await state()).open, '"닫기" 단추로 메뉴 창이 닫히지 않는다');
      eq(pathOf(ctx), '/work', '메뉴를 닫았을 뿐인데 주소가 바뀌었다');
      // 아래 막대의 "찾기"는 찾기 창을 열고, 고르면 그 자리로 간다(결정 0083, 이동만).
      const search = page.locator('dialog[aria-label="찾기"]');
      await page.locator('nav[aria-label="빠른 메뉴"]').getByRole('button', { name: '찾기' }).click();
      await until(() => search.evaluate((d) => d.open), '"찾기"를 눌러도 찾기 창이 열리지 않는다');
      await page.keyboard.type('토큰');
      await search.getByRole('option').first().waitFor();
      await page.keyboard.press('Enter');
      await until(() => search.evaluate((d) => !d.open), '찾은 것을 골라도 찾기 창이 닫히지 않는다');
      await until(() => pathOf(ctx) !== '/work', '찾은 것을 골라도 화면이 바뀌지 않는다');
      // 글을 친 뒤의 Esc 한 번으로 닫힌다(찾기 칸의 Esc를 브라우저가 글 지우기에 쓰지 않게).
      await page.locator('nav[aria-label="빠른 메뉴"]').getByRole('button', { name: '찾기' }).click();
      await until(() => search.evaluate((d) => d.open), '"찾기"를 다시 눌러도 찾기 창이 열리지 않는다');
      await page.keyboard.type('예산');
      await page.keyboard.press('Escape');
      await until(() => search.evaluate((d) => !d.open), '글을 친 뒤 Esc 한 번으로 찾기 창이 닫히지 않는다');
    });

    // ===== 2c·2d. 같은 화면 안 건너뛰기 링크(#구역) =====
    // 화면 안의 구역 링크(Jump)는 브라우저가 스크롤만 한다. 화면을 다시 받거나, 펼침·입력을 날리거나, 떠나겠느냐고 묻지 않아야 한다.
    await step(ctx, '2c 화면 안 건너뛰기 링크는 화면을 다시 받지 않는다', { m: false }, async () => {
      await open(ctx, '/expressions');
      const marker = await setMarker(ctx);
      const fold = page.locator('details', { hasText: '고치기' }).first();
      await fold.locator('summary').click();
      ok(await fold.evaluate((d) => d.open), '펼치기 시험 준비: 펼침이 열리지 않았다');
      const mark = ctx.reqs.length;
      await page.getByRole('link', { name: /^스티커/ }).first().click();
      await until(() => new URL(page.url()).hash === '#stickers', '건너뛰기 링크를 눌러도 주소에 #stickers가 붙지 않는다');
      await sleep(900);
      // 문제를 모아서 한 번에 알린다(다시 받기와 펼침 닫힘은 같은 뿌리의 증상이다).
      const problems = [];
      const refetch = ctx.reqs.slice(mark).filter((r) => r.path === '/expressions');
      if (refetch.length > 0) problems.push(`화면 데이터를 다시 받았다 ${JSON.stringify(refetch.map((r) => `${r.method} ${r.path}`))}`);
      if (!(await fold.evaluate((d) => d.open))) problems.push('펼쳐 둔 것이 닫혔다(화면이 다시 그려졌다)');
      if (problems.length > 0) fail(`구역 링크(#stickers)를 눌렀더니 ${problems.join(', ')}`);
      await expectNoDocumentLoad(ctx, mark, marker, '구역 링크');
    });
    await step(ctx, '2d 화면 안 건너뛰기 링크가 "떠날까요?"를 묻지 않는다', { m: false }, async () => {
      await open(ctx, '/expressions');
      const input = page.locator('form[action="/expressions/add"] input[name=name]');
      await input.fill('typed-text');
      const dismissed = expectDialog(ctx, 'dismiss');
      await page.getByRole('link', { name: /^스티커/ }).first().click();
      await sleep(900);
      ok(!dismissed.seen, `같은 화면 안의 구역 링크가 떠날 때 묻는 창을 띄웠다: "${dismissed.seen?.message}"`);
      eq(new URL(page.url()).hash, '#stickers', '구역 링크를 누른 뒤 주소의 해시');
      eq(await input.inputValue(), 'typed-text', '구역 링크를 눌렀더니 친 값이 사라졌다');
    });

    // ===== 3. 일반 폼 =====
    await step(ctx, '3 일반 폼(자동 실행 한도, /autonomy/limits)', { m: false }, async () => {
      await open(ctx, '/safety/limits');
      const csrf = await csrfOf(ctx);
      const marker = await setMarker(ctx);
      const form = page.locator('form[action="/autonomy/limits"]');
      await form.locator('input[name=daily]').fill('3.5');
      const mark = ctx.reqs.length;
      await form.getByRole('button', { name: '저장' }).click();
      const post = await exactlyOnePost(ctx, mark, '/autonomy/limits');
      const body = bodyOf(post);
      eq(body.get('daily'), '3.5', '보낸 daily');
      eq(body.get('csrf'), csrf, '보낸 csrf');
      eq(body.get('back'), '/safety/limits', '보낸 back(지금 탭)');
      ok(body.has('weekly') && body.has('quiet') && body.has('routine_wakes'), `폼의 다른 칸이 같이 가지 않았다: ${[...body.keys()]}`);
      eq(post.contentType.split(';')[0], 'application/x-www-form-urlencoded', '일반 폼의 Content-Type');
      await expectFlash(ctx, { tone: 'ok', text: '저장했습니다. 다음 자동 실행부터 적용됩니다.' });
      ok(await form.isVisible(), '보낸 뒤 폼이 사라졌다');
      await expectNoDocumentLoad(ctx, mark, marker, '폼 보내기');
      // 안내는 "닫기"로 지워지고, 다른 화면으로 가면 사라진다.
      await page.getByRole('button', { name: '안내 닫기' }).click();
      eq(await page.locator('main#main .flash').count(), 0, '"안내 닫기"를 눌러도 안내가 남았다');
      await form.locator('input[name=daily]').fill('4');
      await form.getByRole('button', { name: '저장' }).click();
      await page.locator('main#main .flash').waitFor();
      await page.locator('nav[aria-label="주 메뉴"]').getByRole('link', { name: /^할 일/ }).click();
      await until(() => pathOf(ctx) === '/work', '할 일로 가지 않는다');
      await settled(ctx);
      eq(await page.locator('main#main .flash').count(), 0, '다른 화면으로 갔는데 앞 화면의 안내가 남았다');
    });
    await step(ctx, '3b 키보드로 폼을 보낸 뒤 초점이 문서 맨 위로 날아가지 않는다', { m: false }, async () => {
      await open(ctx, '/safety/limits');
      const daily = page.locator('form[action="/autonomy/limits"] input[name=daily]');
      await daily.fill('3');
      const mark = ctx.reqs.length;
      await daily.press('Enter');
      await exactlyOnePost(ctx, mark, '/autonomy/limits');
      await page.locator('main#main .flash').waitFor();
      await sleep(300);
      const focus = await page.evaluate(() => {
        const a = document.activeElement;
        return a === document.body || !a ? 'body' : `${a.tagName.toLowerCase()}${a.id ? `#${a.id}` : ''}`;
      });
      ok(focus !== 'body', `키보드로 보낸 뒤 초점이 body로 떨어졌다(보내던 칸과 단추가 화면째 다시 그려져 사라진다). 메뉴 링크를 처음부터 다시 거쳐야 한다`);
    });

    // ===== 4. 서버가 거절하는 값 =====
    await step(ctx, '4 서버의 검증 오류(role=alert)', { m: false }, async () => {
      await open(ctx, '/safety/limits');
      const form = page.locator('form[action="/autonomy/limits"]');
      await form.locator('input[name=daily]').fill('abc');
      const mark = ctx.reqs.length;
      await form.getByRole('button', { name: '저장' }).click();
      await exactlyOnePost(ctx, mark, '/autonomy/limits');
      await expectFlash(ctx, { tone: 'bad', text: '저장하지 않았습니다: 하루 상한은 0보다 큰 달러 금액이어야 합니다' });
      ok(await form.isVisible(), '오류 뒤 폼이 사라졌다');
      const kept = await form.locator('input[name=daily]').inputValue();
      if (kept !== 'abc') ctx.notes.push(`서버가 거절한 뒤 폼이 서버 값("${kept}")으로 다시 그려져 사용자가 친 값("abc")이 사라진다`);
    });

    // ===== 5. 체크 상자 폼 =====
    for (const spec of [
      { page: '/connections/google', action: '/quiet/calendar', field: 'on', label: '일정 중 조용히(/quiet/calendar)', off: '일정 기반 방해 금지를 껐습니다.', on: '일정 있는 동안도 조용히 합니다' },
      { page: '/connections', action: '/app/push-preview', field: 'preview', label: '푸시 미리보기(/app/push-preview)', off: '푸시에 고정 문구만 싣습니다.', on: '푸시에 글 앞부분을 싣습니다' },
    ]) {
      await step(ctx, `5 체크 상자 폼, ${spec.label}`, { m: false }, async () => {
        await open(ctx, spec.page);
        const form = page.locator(`form[action="${spec.action}"]`);
        const box = form.locator(`input[type=checkbox][name=${spec.field}]`);
        await show(box);
        // 끈 채로 보낸다: 필드가 없어야 한다.
        await box.setChecked(false);
        let mark = ctx.reqs.length;
        await form.getByRole('button', { name: '저장' }).click();
        let post = await exactlyOnePost(ctx, mark, spec.action);
        let body = bodyOf(post);
        ok(!body.has(spec.field), `끈 체크 상자의 ${spec.field}가 본문에 들어 있다`);
        ok(body.has('csrf'), 'csrf가 빠졌다');
        await expectFlash(ctx, { tone: 'ok', text: spec.off });
        // 켠 채로 보낸다: 상자의 value가 실려야 한다.
        await open(ctx, spec.page);
        const again = page.locator(`form[action="${spec.action}"]`);
        const box2 = again.locator(`input[type=checkbox][name=${spec.field}]`);
        await show(box2);
        await box2.setChecked(false);
        await box2.setChecked(true);
        const value = await box2.evaluate((el) => el.value);
        mark = ctx.reqs.length;
        await again.getByRole('button', { name: '저장' }).click();
        post = await exactlyOnePost(ctx, mark, spec.action);
        body = bodyOf(post);
        eq(body.get(spec.field), value, `켠 체크 상자의 ${spec.field}`);
        await expectFlash(ctx, { tone: 'ok', text: spec.on });
      });
    }

    // ===== 6. 단추 하나짜리 폼 =====
    await step(ctx, '6 단추 하나짜리 폼(사전 체크, /run/precheck)', { m: false }, async () => {
      await open(ctx, '/system/routines');
      const csrf = await csrfOf(ctx);
      const form = page.locator('form[action="/run/precheck"]');
      const mark = ctx.reqs.length;
      await form.getByRole('button').click();
      const post = await exactlyOnePost(ctx, mark, '/run/precheck');
      const body = bodyOf(post);
      eq(body.get('csrf'), csrf, '보낸 csrf');
      eq(body.get('back'), '/system/routines', '보낸 back(지금 탭)');
      await expectFlash(ctx, { tone: 'info', text: '사전 체크을(를) 작업 큐에 넣었습니다' });
    });
    await step(ctx, '6b 빠르게 두 번 눌러도 한 번만 보낸다', { m: false }, async () => {
      await open(ctx, '/system/routines');
      const form = page.locator('form[action="/run/precheck"]');
      const mark = ctx.reqs.length;
      await form.getByRole('button').dblclick();
      await sleep(1200);
      eq(postsTo(ctx, mark, '/run/precheck').length, 1, '두 번 누른 POST 수');
    });

    // ===== 7. 묻는 창 [m] =====
    await step(ctx, '7 묻는 창(지우기, /routines/…/remove)', {}, async () => {
      await open(ctx, '/automation');
      const csrf = await csrfOf(ctx);
      const confirmForm = page.locator('form[action^="/routines/"][action$="/remove"]').first();
      const action = await confirmForm.getAttribute('action');
      const dialog = confirmForm.locator('xpath=ancestor::dialog[1]');
      const opener = dialog.locator('xpath=preceding-sibling::button[1]');
      const state = () =>
        dialog.evaluate((d) => ({ open: d.open, modal: d.matches(':modal'), focusIn: d.contains(document.activeElement), focus: document.activeElement?.tagName }));
      const mark = ctx.reqs.length;
      const openIt = async () => {
        await show(opener);
        await opener.click();
        await until(async () => (await state()).open, '첫 단추를 눌러도 묻는 창이 열리지 않는다');
      };
      eq(postsTo(ctx, mark, action).length, 0, '첫 단추만으로 POST가 갔다');
      await openIt();
      const s = await state();
      ok(s.modal, '묻는 창이 :modal이 아니다');
      ok(s.focusIn, `묻는 창을 열었는데 초점이 창 밖에 있다(${s.focus})`);
      // 뒤에 놓인 링크 중 가운데가 뷰포트 안에 있고 묻는 창 상자 밖인 것을 골라(건너뛰기 링크처럼 화면 밖에 숨은 것은 뺀다),
      // 그 자리를 누르면 링크가 아니라 창(의 어두운 막)이 받는지, 링크에 초점을 줘도 못 받는지 본다.
      const behind = await page.evaluate(() => {
        const dialogEl = document.querySelector('dialog[open]');
        const box = dialogEl.getBoundingClientRect();
        const pick = [...document.querySelectorAll('a[href]')].find((a) => {
          if (a.closest('dialog')) return false;
          const r = a.getBoundingClientRect();
          if (r.width === 0 || r.height === 0) return false;
          const cx = r.left + r.width / 2;
          const cy = r.top + r.height / 2;
          const inViewport = cx >= 0 && cx < innerWidth && cy >= 0 && cy < innerHeight;
          const inDialog = cx >= box.left && cx <= box.right && cy >= box.top && cy <= box.bottom;
          return inViewport && !inDialog;
        });
        if (!pick) return null;
        const r = pick.getBoundingClientRect();
        const hit = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
        pick.focus();
        return { focused: document.activeElement === pick, hitsLink: hit === pick || pick.contains(hit), hit: hit === dialogEl ? 'dialog' : hit?.tagName.toLowerCase(), link: pick.getAttribute('href') };
      });
      ok(behind !== null, '뒤에 놓인 시험용 링크(뷰포트 안, 창 밖)를 찾지 못했다(검사 자체의 문제)');
      ok(!behind.focused, `묻는 창 뒤의 링크(${behind.link})가 초점을 받았다(뒤 화면이 inert가 아니다)`);
      ok(!behind.hitsLink, `묻는 창 뒤의 링크(${behind.link})가 포인터를 받는다`);
      eq(behind.hit, 'dialog', '뒤 화면을 누르면 받는 것(창의 어두운 막)');
      // Esc: 닫히고 요청이 없고 초점이 처음 단추로 돌아온다.
      await page.keyboard.press('Escape');
      await until(async () => !(await state()).open, 'Esc로 묻는 창이 닫히지 않는다');
      ok(await opener.evaluate((b) => document.activeElement === b), 'Esc로 닫은 뒤 초점이 처음 단추로 돌아오지 않았다');
      await sleep(500);
      eq(postsTo(ctx, mark, action).length, 0, 'Esc로 닫았는데 POST가 갔다');
      // 닫기 단추.
      await openIt();
      await dialog.getByRole('button', { name: '닫기' }).click();
      await until(async () => !(await state()).open, '"닫기" 단추로 묻는 창이 닫히지 않는다');
      await sleep(500);
      eq(postsTo(ctx, mark, action).length, 0, '"닫기"를 눌렀는데 POST가 갔다');
      // 확인.
      await openIt();
      await dialog.getByRole('button', { name: '지우기' }).click();
      const post = await exactlyOnePost(ctx, mark, action, `${action}(확인)`);
      const body = bodyOf(post);
      eq(body.get('csrf'), csrf, '보낸 csrf');
      eq(body.get('back'), '/automation', '보낸 back');
      // 시험 서버의 저장소는 비어 있어 이 루틴이 없다: 처리기는 오류 안내로 답한다(왕복은 맞다).
      await expectFlash(ctx, { tone: 'bad', text: '없는 루틴입니다.' });
      ok(!(await page.locator('dialog[open]').count()), '확인한 뒤에도 열린 창이 남았다');
    });

    // ===== 8. 파일 올리기 =====
    await step(ctx, '8 파일 올리기(multipart, /expressions/add)', { m: false }, async () => {
      await open(ctx, '/expressions');
      const csrf = await csrfOf(ctx);
      const form = page.locator('form[action="/expressions/add"]');
      const png = makePng(32, 32);
      await form.locator('input[type=file][name=file]').setInputFiles({ name: 'flow-test.png', mimeType: 'image/png', buffer: png });
      await form.locator('input[name=name]').fill('flow_smile');
      await form.locator('input[name=label]').fill('흐름 시험');
      const mark = ctx.reqs.length;
      const formsBefore = ctx.forms.length;
      await form.getByRole('button', { name: '올리기' }).click();
      const post = await exactlyOnePost(ctx, mark, '/expressions/add');
      ok(/^multipart\/form-data; boundary=/.test(post.contentType), `Content-Type이 multipart가 아니다: ${post.contentType}`);
      // 실제로 나간 본문(받을 수 있으면)과 앱이 만든 FormData 모두에서 파일 부분을 본다.
      const wire = post.request.postDataBuffer();
      if (wire) {
        const text = wire.toString('latin1');
        ok(/name="file"; filename="flow-test\.png"/.test(text), '실제 본문에 file 부분(파일 이름)이 없다');
        ok(wire.includes(png.subarray(0, 8)), '실제 본문에 PNG 바이트가 없다');
        ok(/name="csrf"\r\n\r\n/.test(text) && text.includes(csrf), '실제 본문에 csrf 부분이 없다');
      } else {
        ctx.notes.push('Playwright가 multipart 본문을 주지 않아 FormData 기록으로만 확인했다');
      }
      const sent = ctx.forms.slice(formsBefore).find((f) => f.url.endsWith('/expressions/add'));
      ok(sent, '앱이 보낸 FormData 기록이 없다');
      const entries = Object.fromEntries(sent.entries);
      eq(entries.csrf, csrf, 'FormData의 csrf');
      eq(entries.back, '/expressions', 'FormData의 back');
      eq(entries.name, 'flow_smile', 'FormData의 name');
      eq(entries.kind, 'emoji', 'FormData의 kind');
      eq(JSON.stringify(entries.file), JSON.stringify({ file: 'flow-test.png', type: 'image/png', size: png.length }), 'FormData의 file 부분');
      // 시험 서버에는 접속 API(gateway)가 없어 처리기가 "이모지·스티커를 다루지 않는다"고 거절한다(받는 쪽까지 닿았다는 뜻).
      await expectFlash(ctx, { tone: 'bad', text: '이 데몬은 이모지·스티커를 다루지 않습니다.' });
    });


    // ===== 8b~8d. 초기 설정(결정 0064) =====
    // 화면 데이터는 묶음 머리(`x-fixture-set`)로 고르고, 쓰기는 실제 처리기가 받는다(저장소는 비어 있다).
    const withSet = async (set, run) => {
      await ctx.context.setExtraHTTPHeaders({ 'x-fixture-set': set });
      try {
        await run();
      } finally {
        await ctx.context.setExtraHTTPHeaders({});
      }
    };
    await step(ctx, '8b 초기 설정: 처리기가 연결 화면으로 돌려보내도 이 화면에 남는다(stay)', { m: false }, async () => {
      await withSet('fresh', async () => {
        await open(ctx, '/start');
        eq(await h1Of(ctx), '초기 설정', '제목(시스템 › 초기 설정)');
        const marker = await setMarker(ctx);
        // 이름: 저장소만 쓰는 처리기. 성공해도 이 화면에 있다.
        const nameForm = page.locator('form[action="/profile/name"]');
        await nameForm.locator('input[name=name]').fill('달빛');
        let mark = ctx.reqs.length;
        await nameForm.getByRole('button', { name: '저장' }).click();
        const post = await exactlyOnePost(ctx, mark, '/profile/name');
        eq(bodyOf(post).get('name'), '달빛', '보낸 name');
        eq(bodyOf(post).get('back'), '/start', '보낸 back');
        await expectFlash(ctx, { tone: 'ok', text: '이름을 “달빛”(으)로 정했습니다' });
        eq(pathOf(ctx), '/start', '이름을 저장한 뒤 주소');
        await expectNoDocumentLoad(ctx, mark, marker, '이름 저장');
        // 연결 화면의 처리기(/images/key): 늘 /connections로 돌려보내지만 이 화면에 남고, 거절돼도 친 값이 남는다.
        const keyForm = page.locator('form[action="/images/key"]');
        await keyForm.locator('input[name=key]').fill('short');
        mark = ctx.reqs.length;
        await keyForm.getByRole('button', { name: '저장' }).click();
        await exactlyOnePost(ctx, mark, '/images/key');
        await expectFlash(ctx, { tone: 'bad', text: '키를 저장하지 않았습니다' });
        eq(pathOf(ctx), '/start', '키를 거절당한 뒤 주소');
        eq(await keyForm.locator('input[name=key]').inputValue(), 'short', '거절당한 뒤 친 값이 지워졌다');
        const fetched = ctx.reqs.slice(mark).map((r) => r.path);
        ok(!fetched.includes('/connections'), `연결 화면을 받았다: ${fetched}`);
        await expectNoDocumentLoad(ctx, mark, marker, '키 저장');
      });
    });
    await step(ctx, '8c 초기 설정: 프로필 그림 올리기(multipart)와 지우기(묻는 창)', { m: false }, async () => {
      await withSet('fresh', async () => {
        await open(ctx, '/start');
        const csrf = await csrfOf(ctx);
        const form = page.locator('form[action="/profile/avatar"]');
        const png = makePng(256, 256);
        await form.locator('input[type=file][name=file]').setInputFiles({ name: 'avatar.png', mimeType: 'image/png', buffer: png });
        const mark = ctx.reqs.length;
        const formsBefore = ctx.forms.length;
        await form.getByRole('button', { name: '올리기' }).click();
        const post = await exactlyOnePost(ctx, mark, '/profile/avatar');
        ok(/^multipart\/form-data; boundary=/.test(post.contentType), `Content-Type이 multipart가 아니다: ${post.contentType}`);
        const sent = ctx.forms.slice(formsBefore).find((f) => f.url.endsWith('/profile/avatar'));
        ok(sent, '앱이 보낸 FormData 기록이 없다');
        const entries = Object.fromEntries(sent.entries);
        eq(entries.csrf, csrf, 'FormData의 csrf');
        eq(entries.back, '/start', 'FormData의 back');
        eq(JSON.stringify(entries.file), JSON.stringify({ file: 'avatar.png', type: 'image/png', size: png.length }), 'FormData의 file 부분');
        // 시험 서버는 프로필(앱·Discord 없이)을 붙여 둔다: 실제로 정해지고, Discord는 연결되어 있지 않다고 알린다.
        const flash = await expectFlash(ctx, { tone: 'ok', text: '프로필 그림을 바꿨습니다(256×256' });
        ok(flash.text.includes('Discord는 연결되어 있지 않아'), `Discord 쪽 안내가 없다: ${flash.text}`);
        eq(pathOf(ctx), '/start', '올린 뒤 주소');
        // 규칙을 어기면(정사각형이 아님) 어긴 것을 알리고 이 화면에 남는다.
        await form.locator('input[type=file][name=file]').setInputFiles({ name: 'wide.png', mimeType: 'image/png', buffer: makePng(300, 200) });
        const again = ctx.reqs.length;
        await form.getByRole('button', { name: '올리기' }).click();
        await exactlyOnePost(ctx, again, '/profile/avatar');
        await expectFlash(ctx, { tone: 'bad', text: '정사각형이 아니다(300×200)' });
        eq(pathOf(ctx), '/start', '거절당한 뒤 주소');
      });
      // 그림이 있는 묶음에서 지운다(저장소에는 방금 올린 그림이 있다).
      await withSet('full', async () => {
        await open(ctx, '/start');
        const csrf = await csrfOf(ctx);
        const confirmForm = page.locator('form[action="/profile/avatar/remove"]');
        const dialog = confirmForm.locator('xpath=ancestor::dialog[1]');
        const mark = ctx.reqs.length;
        await page.getByRole('button', { name: '그림 지우기' }).first().click();
        await until(() => dialog.evaluate((d) => d.open), '"그림 지우기"를 눌러도 묻는 창이 열리지 않는다');
        eq(postsTo(ctx, mark, '/profile/avatar/remove').length, 0, '첫 단추만으로 POST가 갔다');
        await dialog.getByRole('button', { name: '지우기' }).click();
        const post = await exactlyOnePost(ctx, mark, '/profile/avatar/remove');
        eq(bodyOf(post).get('csrf'), csrf, '보낸 csrf');
        eq(bodyOf(post).get('back'), '/start', '보낸 back');
        await expectFlash(ctx, { tone: 'ok', text: '프로필 그림을 지웠습니다' });
        eq(pathOf(ctx), '/start', '지운 뒤 주소');
      });
    });
    await step(ctx, '8d 초기 설정: 로그인 뒤 첫 화면(안내를 켜면 초기 설정, 끄면 홈)', { m: false }, async () => {
      const landing = async () => {
        const r = await ctx.context.request.post(`${ctx.base}/login`, {
          form: { password: PASSWORD },
          headers: { Accept: 'application/json' },
          maxRedirects: 0,
        });
        ok(r.ok(), `API 로그인 실패(HTTP ${r.status()})`);
        return (await r.json()).redirect;
      };
      eq(await landing(), '/', '안내를 끈 채 시작한 시험 서버의 첫 화면');
      // 끝나지 않았는데 안내를 끈 묶음에서 "다시 켜기": 실제로 저장소가 바뀐다.
      await withSet('troubled', async () => {
        await open(ctx, '/start');
        const mark = ctx.reqs.length;
        await page.getByRole('button', { name: '홈 안내 다시 켜기' }).click();
        await exactlyOnePost(ctx, mark, '/start/reopen');
        await expectFlash(ctx, { tone: 'ok', text: '다시 보입니다' });
        eq(pathOf(ctx), '/start', '다시 켠 뒤 주소(이 화면에 머문다)');
      });
      eq(await landing(), '/start', '안내를 켜면 새 설치의 첫 화면');
      // 안내를 끄는 단추: 홈으로 간다.
      await withSet('fresh', async () => {
        await open(ctx, '/start');
        const mark = ctx.reqs.length;
        await page.getByRole('button', { name: '나중에 하기' }).click();
        await exactlyOnePost(ctx, mark, '/start/dismiss');
        await until(() => pathOf(ctx) === '/', '안내를 끈 뒤 홈으로 가지 않는다');
        await expectFlash(ctx, { tone: 'ok', text: '안내를 껐습니다' });
      });
      eq(await landing(), '/', '안내를 끄면 홈');
    });

    // ===== 8e. 연결: 메신저 브리지 발급과 주인 ID(결정 0072) =====
    // 발급 폼은 앱 폼과 같은 주소(/clients/new)로 종류(role)와 브리지의 칸을 보낸다. 시험 서버의 저장소는 비어 있어,
    // 목록의 클라이언트(시험 데이터)에 닿는 주인 ID 폼은 "없는 클라이언트"라고 거절당한다(요청이 알맞게 닿았다는 뜻).
    await step(ctx, '8e 연결: 브리지 발급 폼과 주인 ID 폼', { m: false }, async () => {
      await withSet('full', async () => {
        await open(ctx, '/connections');
        await page.locator('summary', { hasText: '메신저 브리지·기기 토큰 발급' }).click();
        const issue = page.locator('form[action="/clients/new"]').nth(1);
        await issue.locator('input[name=name]').fill('카카오톡');
        await issue.locator('input[type=radio][name=role][value=bridge]').check();
        await issue.locator('input[name=platform]').fill('kakao');
        await issue.locator('input[name=owner]').fill('u-1234');
        await issue.locator('input[type=checkbox][name=group_calls]').check();
        let mark = ctx.reqs.length;
        await issue.getByRole('button', { name: '발급' }).click();
        const post = await exactlyOnePost(ctx, mark, '/clients/new');
        const body = bodyOf(post);
        eq(body.get('role'), 'bridge', '보낸 role');
        eq(body.get('platform'), 'kakao', '보낸 platform');
        eq(body.get('owner'), 'u-1234', '보낸 owner');
        eq(body.get('group_calls'), '1', '보낸 group_calls');
        ok(body.has('csrf'), 'csrf가 빠졌다');
        await expectFlash(ctx, { tone: 'ok', text: /lucia_\S{64} 만드는 법은 docs\/bridge-api\.md에 있습니다/ });
        // 같은 플랫폼 이름을 또 쓰면 거절한다.
        await page.locator('summary', { hasText: '메신저 브리지·기기 토큰 발급' }).click();
        const again = page.locator('form[action="/clients/new"]').nth(1);
        await again.locator('input[name=name]').fill('카카오톡 둘째');
        await again.locator('input[name=platform]').fill('kakao');
        mark = ctx.reqs.length;
        await again.getByRole('button', { name: '발급' }).click();
        await exactlyOnePost(ctx, mark, '/clients/new');
        await expectFlash(ctx, { tone: 'bad', text: '다른 브리지가 쓰고 있는 플랫폼 이름입니다.' });
        // 목록의 브리지(시험 데이터)의 주인 ID 폼과 "주인으로 정하기".
        const owner = page.locator('form[action="/clients/qz-client-d/owner"]:has(input:not([type=hidden])[name=owner])');
        await owner.locator('input[name=owner]').fill('u-9');
        mark = ctx.reqs.length;
        await owner.getByRole('button', { name: '저장' }).click();
        const saved = await exactlyOnePost(ctx, mark, '/clients/qz-client-d/owner');
        eq(bodyOf(saved).get('owner'), 'u-9', '보낸 주인 ID');
        await expectFlash(ctx, { tone: 'bad', text: '없거나 취소한 클라이언트입니다.' });
        const pick = page.locator('form[action="/clients/qz-client-d/owner"]:has(input[type=hidden][name=owner])');
        eq(await pick.count(), 1, '"주인으로 정하기" 폼 수(주인과 같은 사람에게는 없다)');
        mark = ctx.reqs.length;
        await pick.getByRole('button', { name: '주인으로 정하기' }).click();
        const picked = await exactlyOnePost(ctx, mark, '/clients/qz-client-d/owner');
        eq(bodyOf(picked).get('owner'), 'qz-ignored-a', '고른 보낸 사람의 ID');
      });
    });

    // ===== 8f~8h. 애드온(제안 addons.md 4.14) =====
    // 시험 서버에는 애드온 묶음이 붙어 있지 않다: 처리기는 로그인·CSRF를 확인한 뒤 "이 데몬은 애드온을 다루지 않습니다"로 거절한다.
    // 그래서 요청이 알맞은 주소에 알맞은 필드로 닿고 그 답이 화면에 보이는지를 본다.
    const ADDONS_OFF = '이 데몬은 애드온을 다루지 않습니다.';
    await step(ctx, '8f 애드온: 도구 등급 폼(select·체크 상자, /addons/toss/tool)', { m: false }, async () => {
      await withSet('full', async () => {
        await open(ctx, '/addons');
        eq(await h1Of(ctx), '서비스', '제목(연결 › 서비스)');
        const csrf = await csrfOf(ctx);
        // toss.orders는 확인 전인 도구다: 등급을 고르기 전에는 보내지지 않는다.
        const form = page.locator('form[action="/addons/toss/tool"]:has(input[name=tool][value="toss.orders"])');
        const grade = form.locator('select[name=grade]');
        await show(grade);
        eq(await grade.inputValue(), '', '확인 전인 도구의 미리 고른 등급');
        let mark = ctx.reqs.length;
        await form.getByRole('button', { name: '등급 저장' }).click();
        await sleep(700);
        eq(postsTo(ctx, mark, '/addons/toss/tool').length, 0, '등급을 고르지 않았는데 POST가 갔다');
        await grade.selectOption('read');
        await form.locator('input[type=checkbox][name=unattended]').check();
        mark = ctx.reqs.length;
        await form.getByRole('button', { name: '등급 저장' }).click();
        const post = await exactlyOnePost(ctx, mark, '/addons/toss/tool');
        const body = bodyOf(post);
        eq(body.get('tool'), 'toss.orders', '보낸 tool');
        eq(body.get('grade'), 'read', '보낸 grade');
        eq(body.get('unattended'), 'on', '보낸 unattended');
        eq(body.get('csrf'), csrf, '보낸 csrf');
        eq(body.get('back'), '/addons', '보낸 back');
        await expectFlash(ctx, { tone: 'bad', text: ADDONS_OFF });
        // 읽기 도구에는 자율 상자가 없다(애드온이 한도를 선언한 쓰기·돈 도구에만 있다).
        eq(await form.locator('input[type=checkbox][name=autonomous]').count(), 0, '읽기 도구의 자율 상자 수');
        // 이미 등급이 있는 도구: 지금 등급이 미리 골라져 있고, 끈 체크 상자는 본문에 들어가지 않는다.
        await open(ctx, '/addons');
        const known = page.locator('form[action="/addons/toss/tool"]:has(input[name=tool][value="toss.accounts"])');
        await show(known);
        eq(await known.locator('select[name=grade]').inputValue(), 'read', '확정한 도구의 미리 고른 등급');
        mark = ctx.reqs.length;
        await known.getByRole('button', { name: '등급 저장' }).click();
        const again = bodyOf(await exactlyOnePost(ctx, mark, '/addons/toss/tool'));
        eq(again.get('grade'), 'read', '다시 보낸 grade');
        ok(!again.has('unattended'), '끈 체크 상자의 unattended가 본문에 들어 있다');
        ok(!again.has('autonomous'), '자율 상자가 없는 도구의 autonomous가 본문에 들어 있다');
        // 자율로 둘 수 있는 돈 도구(toss.order_cancel, 확인 전): 자율 상자를 켜 보낸다.
        await open(ctx, '/addons');
        const money = page.locator('form[action="/addons/toss/tool"]:has(input[name=tool][value="toss.order_cancel"])');
        await show(money);
        const auto = money.locator('input[type=checkbox][name=autonomous]');
        eq(await auto.count(), 1, '자율로 둘 수 있는 도구의 자율 상자 수');
        ok(!(await auto.isChecked()), '꺼 둔 도구의 자율 상자가 켜져 있다');
        await money.locator('select[name=grade]').selectOption('money');
        await auto.check();
        await money.locator('input[type=checkbox][name=unattended]').check();
        mark = ctx.reqs.length;
        await money.getByRole('button', { name: '등급 저장' }).click();
        const autonomous = bodyOf(await exactlyOnePost(ctx, mark, '/addons/toss/tool'));
        eq(autonomous.get('tool'), 'toss.order_cancel', '보낸 tool');
        eq(autonomous.get('grade'), 'money', '보낸 grade');
        eq(autonomous.get('autonomous'), 'on', '보낸 autonomous');
        eq(autonomous.get('unattended'), 'on', '보낸 unattended');
        await expectFlash(ctx, { tone: 'bad', text: ADDONS_OFF });
        // 이미 자율인 도구(toss.order_place): 상자가 켜져 있고, 끄고 보내면 본문에 autonomous가 없다.
        await open(ctx, '/addons');
        const on = page.locator('form[action="/addons/toss/tool"]:has(input[name=tool][value="toss.order_place"])');
        await show(on);
        ok(await on.locator('input[type=checkbox][name=autonomous]').isChecked(), '자율인 도구의 자율 상자가 꺼져 있다');
        await on.locator('input[type=checkbox][name=autonomous]').uncheck();
        mark = ctx.reqs.length;
        await on.getByRole('button', { name: '등급 저장' }).click();
        const off = bodyOf(await exactlyOnePost(ctx, mark, '/addons/toss/tool'));
        eq(off.get('grade'), 'money', '다시 보낸 grade');
        ok(!off.has('autonomous'), '끈 자율 상자의 autonomous가 본문에 들어 있다');
      });
    });
    await step(ctx, '8f2 애드온: 돈 동작 하루 상한 폼(/addons/toss/limit)', { m: false }, async () => {
      await withSet('full', async () => {
        await open(ctx, '/addons');
        const csrf = await csrfOf(ctx);
        const form = page.locator('form[action="/addons/toss/limit"]');
        const input = form.locator('input[name=money_daily_max]');
        await show(input);
        eq(await input.inputValue(), '5', '지금 상한');
        eq(await input.getAttribute('min'), '1', 'min');
        eq(await input.getAttribute('max'), '500', 'max');
        // 범위 밖은 브라우저가 막는다.
        let mark = ctx.reqs.length;
        await input.fill('501');
        await form.getByRole('button', { name: '상한 저장' }).click();
        await sleep(700);
        eq(postsTo(ctx, mark, '/addons/toss/limit').length, 0, '범위 밖인데 POST가 갔다');
        await input.fill('42');
        mark = ctx.reqs.length;
        await form.getByRole('button', { name: '상한 저장' }).click();
        const body = bodyOf(await exactlyOnePost(ctx, mark, '/addons/toss/limit'));
        eq(body.get('money_daily_max'), '42', '보낸 money_daily_max');
        eq(body.get('csrf'), csrf, '보낸 csrf');
        eq(body.get('back'), '/addons', '보낸 back');
        await expectFlash(ctx, { tone: 'bad', text: ADDONS_OFF });
      });
    });
    await step(ctx, '8g 애드온: 지우기 묻는 창(확인 칸·체크 상자, /addons/toss/remove)', {}, async () => {
      await withSet('full', async () => {
        await open(ctx, '/addons');
        const csrf = await csrfOf(ctx);
        const form = page.locator('form[action="/addons/toss/remove"]');
        const dialog = form.locator('xpath=ancestor::dialog[1]');
        const opener = dialog.locator('xpath=preceding-sibling::button[1]');
        const isOpen = () => dialog.evaluate((d) => d.open);
        await show(opener);
        await opener.click();
        await until(isOpen, '지우기를 눌러도 묻는 창이 열리지 않는다');
        let mark = ctx.reqs.length;
        // 확인 칸이 비면 보내지지 않는다.
        await dialog.getByRole('button', { name: '지우기' }).click();
        await sleep(700);
        eq(postsTo(ctx, mark, '/addons/toss/remove').length, 0, '확인 칸이 빈 채로 POST가 갔다');
        await form.locator('input[name=confirm]').fill('toss');
        await form.locator('input[type=checkbox][name=wipe]').check();
        mark = ctx.reqs.length;
        await dialog.getByRole('button', { name: '지우기' }).click();
        const body = bodyOf(await exactlyOnePost(ctx, mark, '/addons/toss/remove'));
        eq(body.get('confirm'), 'toss', '보낸 confirm');
        eq(body.get('wipe'), 'on', '보낸 wipe');
        eq(body.get('csrf'), csrf, '보낸 csrf');
        eq(body.get('back'), '/addons', '보낸 back');
        await expectFlash(ctx, { tone: 'bad', text: ADDONS_OFF });
        ok(!(await page.locator('dialog[open]').count()), '확인한 뒤에도 열린 창이 남았다');
      });
    });
    await step(ctx, '8h 애드온: 비밀 넣기(암호 칸)·지우기와 설치 확인(숨은 값)', { m: false }, async () => {
      await withSet('full', async () => {
        await open(ctx, '/addons');
        const save = page.locator('form[action="/addons/toss/secret"]:has(input[name=name][value=app_key]):has(input[type=password])');
        await show(save);
        await save.locator('input[type=password][name=value]').fill('sk-flow-test');
        let mark = ctx.reqs.length;
        await save.getByRole('button', { name: '저장' }).click();
        let body = bodyOf(await exactlyOnePost(ctx, mark, '/addons/toss/secret'));
        eq(body.get('name'), 'app_key', '보낸 name');
        eq(body.get('value'), 'sk-flow-test', '보낸 value');
        ok(!body.has('clear'), '저장하는데 clear가 들어 있다');
        await expectFlash(ctx, { tone: 'bad', text: ADDONS_OFF });
        // 지우기(묻는 창): name과 clear=1.
        await open(ctx, '/addons');
        const clear = page.locator('form[action="/addons/toss/secret"]:has(input[name=clear])').first();
        const dialog = clear.locator('xpath=ancestor::dialog[1]');
        await show(dialog.locator('xpath=preceding-sibling::button[1]'));
        await dialog.locator('xpath=preceding-sibling::button[1]').click();
        mark = ctx.reqs.length;
        await dialog.getByRole('button', { name: '지우기' }).click();
        body = bodyOf(await exactlyOnePost(ctx, mark, '/addons/toss/secret'));
        eq(body.get('clear'), '1', '보낸 clear');
        eq(body.get('name'), 'app_key', '지우는 비밀의 name');
        ok(!body.has('value'), '지우는데 value가 들어 있다');
        await expectFlash(ctx, { tone: 'bad', text: ADDONS_OFF });
        // 설치 확인(업데이트 검토): 판과 accept가 숨은 값으로 간다.
        await open(ctx, '/addons');
        const accept = page.locator('form[action="/addons/papers/confirm"]:has(input[name=accept][value="1"])');
        await show(accept);
        mark = ctx.reqs.length;
        await accept.getByRole('button').click();
        body = bodyOf(await exactlyOnePost(ctx, mark, '/addons/papers/confirm'));
        eq(body.get('accept'), '1', '보낸 accept');
        ok(body.get('version'), '보낸 version이 비었다');
        await expectFlash(ctx, { tone: 'bad', text: ADDONS_OFF });
      });
    });

    // ===== 8i~8k. 자율(결정 0078)과 의제 =====
    // 이 단계들은 시험 데이터 대신 실제 처리기가 임시 저장소로 답하는 묶음(`live`)을 쓴다: 쓴 것이 화면에 다시 보여야 하기 때문이다.
    // 저장소는 단계와 화면 크기가 함께 쓰므로, 단계마다 원래대로 돌려 둔다(중간에 실패해도 finally가 돌려 놓는다).
    const LIVE = { Accept: 'application/json', 'x-fixture-set': 'live' };
    const liveGet = async (path) => (await ctx.context.request.get(`${ctx.base}${path}`, { headers: LIVE })).json();
    const livePost = async (path, form) => ctx.context.request.post(`${ctx.base}${path}`, { form: { csrf: await csrfOf(ctx), ...form }, headers: LIVE, maxRedirects: 0 });
    const hasBadge = (scope, text) => scope.locator('.badge').filter({ hasText: new RegExp(`^\\s*${text}\\s*$`) });

    await step(ctx, '8h2 로그인: 2단계 수단 저장(고르기·발신자)·TOTP 비밀(암호 칸)·지우기', { m: false }, async () => {
      // 시험 데이터 서버에는 브라우저가 없어 처리기가 "브라우저가 꺼져 있다"로 답한다. 폼이 보내는 값만 본다.
      const LOGINS_OFF = '브라우저가 꺼져 있다';
      await withSet('full', async () => {
        await open(ctx, '/logins');
        const csrf = await csrfOf(ctx);
        const order = page.locator('section#login-factors form[action="/logins/www.example.com/factors"]');
        await show(order);
        await order.locator('select[name=order]').selectOption('mail');
        await order.locator('input[name=mail_sender]').fill('@bank.example');
        let mark = ctx.reqs.length;
        await order.getByRole('button', { name: '수단 저장' }).click();
        let body = bodyOf(await exactlyOnePost(ctx, mark, '/logins/www.example.com/factors'));
        eq(body.get('order'), 'mail', '보낸 order');
        eq(body.get('mail_sender'), '@bank.example', '보낸 mail_sender');
        eq(body.get('csrf'), csrf, '보낸 csrf');
        await expectFlash(ctx, { tone: 'bad', text: LOGINS_OFF });
        // TOTP 비밀: 암호 칸, 쓰기만.
        await open(ctx, '/logins');
        const totp = page.locator('section#login-factors form[action="/logins/quasarzone/totp"]');
        const secret = totp.locator('input[type=password][name=secret]');
        await show(totp);
        eq(await secret.inputValue(), '', 'TOTP 칸이 비어 있지 않다');
        await secret.fill('GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ');
        mark = ctx.reqs.length;
        await totp.getByRole('button', { name: '넣기' }).click();
        body = bodyOf(await exactlyOnePost(ctx, mark, '/logins/quasarzone/totp'));
        eq(body.get('secret'), 'GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ', '보낸 secret');
        await expectFlash(ctx, { tone: 'bad', text: LOGINS_OFF });
        // 지우기(묻는 창): 들어 있는 계정에만.
        await open(ctx, '/logins');
        ok(!(await page.locator('form[action="/logins/quasarzone/totp/remove"]').count()), 'TOTP가 없는 계정에 지우기가 있다');
        const remove = page.locator('form[action="/logins/www.example.com/totp/remove"]');
        const dialog = remove.locator('xpath=ancestor::dialog[1]');
        await show(dialog.locator('xpath=preceding-sibling::button[1]'));
        await dialog.locator('xpath=preceding-sibling::button[1]').click();
        mark = ctx.reqs.length;
        await dialog.getByRole('button', { name: '지우기' }).click();
        await exactlyOnePost(ctx, mark, '/logins/www.example.com/totp/remove');
        await expectFlash(ctx, { tone: 'bad', text: LOGINS_OFF });
      });
    });
    await step(ctx, '8i 자율: 자율 멈춤 → 멈춤 안내 → 다시 켜기(/autonomy/pause)', {}, async () => {
      await withSet('live', async () => {
        try {
          await open(ctx, '/autonomy');
          eq(await h1Of(ctx), '자율', '제목');
          const csrf = await csrfOf(ctx);
          const pause = page.locator('section#pause');
          eq(await pause.getByText('자율이 멈춰 있습니다').count(), 0, '처음부터 멈춰 있는 데몬이다');
          eq(await hasBadge(pause, '켜짐').count(), 1, '켜짐 배지 수');
          let mark = ctx.reqs.length;
          await pause.getByRole('button', { name: '자율 멈춤' }).click();
          const stop = await exactlyOnePost(ctx, mark, '/autonomy/pause');
          eq(bodyOf(stop).get('on'), '1', '보낸 on');
          eq(bodyOf(stop).get('csrf'), csrf, '보낸 csrf');
          eq(bodyOf(stop).get('back'), '/autonomy', '보낸 back');
          await expectFlash(ctx, { tone: 'ok', text: '자율을 멈췄습니다.' });
          // 멈춤 안내와 [다시 켜기]가 서고 [자율 멈춤]은 사라진다. 문서를 새로 열어도 그대로다(저장소에 적혔다).
          await open(ctx, '/autonomy');
          await pause.getByText('자율이 멈춰 있습니다').waitFor();
          eq(await hasBadge(pause, '멈춤').count(), 1, '멈춤 배지 수');
          eq(await pause.getByRole('button', { name: '자율 멈춤' }).count(), 0, '멈춘 뒤에도 [자율 멈춤]이 있다');
          mark = ctx.reqs.length;
          await pause.getByRole('button', { name: '다시 켜기' }).click();
          const resume = await exactlyOnePost(ctx, mark, '/autonomy/pause');
          eq(bodyOf(resume).get('on'), '0', '보낸 on');
          await expectFlash(ctx, { tone: 'ok', text: '자율을 다시 켰습니다.' });
          await open(ctx, '/autonomy');
          await pause.getByRole('button', { name: '자율 멈춤' }).waitFor();
          eq(await pause.getByText('자율이 멈춰 있습니다').count(), 0, '다시 켠 뒤에도 멈춤 안내가 있다');
          eq(await hasBadge(pause, '켜짐').count(), 1, '다시 켠 뒤의 켜짐 배지 수');
        } finally {
          await livePost('/autonomy/pause', { on: '0' }).catch(() => {});
        }
      });
    });

    await step(ctx, '8j 자율: 틀 한 항목의 수준 고르기 → 새로 열어 보기 → 되돌리기(/autonomy/bounds)', {}, async () => {
      await withSet('live', async () => {
        let pick = null;
        try {
          await open(ctx, '/safety/frame');
          const csrf = await csrfOf(ctx);
          const bounds = page.locator('section#bounds');
          // 고를 수 있는 수준이 둘 이상인 첫 항목.
          const forms = bounds.locator('form[action="/autonomy/bounds"]');
          const count = await forms.count();
          for (let i = 0; i < count && !pick; i++) {
            const form = forms.nth(i);
            const options = await form.locator('select[name=level] option').evaluateAll((list) => list.map((o) => ({ value: o.value, label: (o.textContent ?? '').trim() })));
            if (options.length < 2) continue;
            pick = { item: await form.locator('input[name=item]').inputValue(), current: await form.locator('select[name=level]').inputValue(), options };
          }
          ok(pick, '수준을 고를 수 있는 항목이 없다');
          const target = pick.options.find((o) => o.value !== pick.current);
          const original = pick.options.find((o) => o.value === pick.current);
          ok(target && original, `고르는 수준의 목록이 이상하다: ${JSON.stringify(pick)}`);
          const formOf = () => bounds.locator(`form[action="/autonomy/bounds"]:has(input[name=item][value="${pick.item}"])`);
          const rowOf = () => bounds.locator('tbody tr').filter({ has: page.locator(`form[action="/autonomy/bounds"] input[name=item][value="${pick.item}"]`) });
          await show(formOf());
          ok((await rowOf().innerText()).includes(original.label), `고치기 전 줄에 지금 수준 "${original.label}"이 없다`);
          let mark = ctx.reqs.length;
          await formOf().locator('select[name=level]').selectOption(target.value);
          await formOf().getByRole('button', { name: '저장' }).click();
          let post = bodyOf(await exactlyOnePost(ctx, mark, '/autonomy/bounds'));
          eq(post.get('item'), pick.item, '보낸 item');
          eq(post.get('level'), target.value, '보낸 level');
          eq(post.get('csrf'), csrf, '보낸 csrf');
          eq(post.get('back'), '/safety/frame', '보낸 back(지금 탭)');
          await expectFlash(ctx, { tone: 'ok', text: '바꿨습니다.' });
          // 문서를 새로 열어도 새 수준이다(저장소에 적혔다): 고르기 값과 줄의 "지금 수준"이 함께 바뀐다.
          await open(ctx, '/safety/frame');
          await show(formOf());
          eq(await formOf().locator('select[name=level]').inputValue(), target.value, '새로 연 뒤 고르기의 값');
          ok((await rowOf().innerText()).includes(target.label), `새로 연 뒤 줄에 새 수준 "${target.label}"이 없다`);
          // 원래 수준으로 돌려 놓는다.
          mark = ctx.reqs.length;
          await formOf().locator('select[name=level]').selectOption(original.value);
          await formOf().getByRole('button', { name: '저장' }).click();
          post = bodyOf(await exactlyOnePost(ctx, mark, '/autonomy/bounds'));
          eq(post.get('level'), original.value, '되돌리며 보낸 level');
          await expectFlash(ctx, { tone: 'ok', text: '바꿨습니다.' });
          await open(ctx, '/safety/frame');
          await show(formOf());
          eq(await formOf().locator('select[name=level]').inputValue(), original.value, '되돌린 뒤 고르기의 값');
          ok((await rowOf().innerText()).includes(original.label), `되돌린 뒤 줄에 원래 수준 "${original.label}"이 없다`);
        } finally {
          if (pick) await livePost('/autonomy/bounds', { item: pick.item, level: pick.current }).catch(() => {});
        }
      });
    });

    await step(ctx, '8k 의제: 넣기 → 순서 바꾸기 → 끝·접기 → 닫힌 의제 → 지우기(/autonomy/agenda…)', {}, async () => {
      await withSet('live', async () => {
        const A = '플로우 의제 가';
        const B = '플로우 의제 나';
        try {
          await open(ctx, '/autonomy/agenda');
          const csrf = await csrfOf(ctx);
          const agenda = page.locator('section#agenda');
          // 열린 의제의 줄(닫힌 의제 상자 안의 줄은 뺀다)과 그 제목들.
          const titles = () => agenda.evaluate((el) => [...el.querySelectorAll('li')].filter((li) => !li.closest('details')).map((li) => (li.querySelector('.title > span:last-child')?.textContent ?? '').trim()));
          const rowOf = (title) => agenda.locator('li:not(details li)').filter({ hasText: title });
          const closedBox = () => agenda.locator('details').filter({ has: page.locator('summary', { hasText: '닫힌 의제' }) });
          // 열린 의제는 타일이다: 자세한 글과 단추는 타일을 눌러 연 창 안에 있다.
          const openRow = (title) => show(rowOf(title).locator('dialog[data-tile] > .box > .body'));
          await show(agenda);
          ok((await agenda.innerText()).includes('아직 의제가 없습니다.'), '빈 안내가 없다(저장소에 남은 의제가 있다)');
          ok((await agenda.innerText()).includes('0 / 30'), '머리말에 0 / 30이 없다');
          eq(await closedBox().count(), 0, '닫힌 의제 상자가 처음부터 있다');
          // 이름 없이는 보내지 못한다(필수 칸).
          let mark = ctx.reqs.length;
          await agenda.getByRole('button', { name: '의제에 넣기' }).click();
          await sleep(700);
          eq(postsTo(ctx, mark, '/autonomy/agenda').length, 0, '하려는 일이 비었는데 POST가 갔다');
          // 넣기: 셋을 채워 보낸다.
          await agenda.getByLabel('하려는 일').fill(A);
          await agenda.getByLabel('다음 걸음').fill('첫걸음을 정한다');
          await agenda.getByLabel('까닭').fill('흐름 시험이다');
          mark = ctx.reqs.length;
          await agenda.getByRole('button', { name: '의제에 넣기' }).click();
          let post = bodyOf(await exactlyOnePost(ctx, mark, '/autonomy/agenda'));
          eq(post.get('title'), A, '보낸 title');
          eq(post.get('next_step'), '첫걸음을 정한다', '보낸 next_step');
          eq(post.get('why'), '흐름 시험이다', '보낸 why');
          eq(post.get('csrf'), csrf, '보낸 csrf');
          eq(post.get('back'), '/autonomy/agenda', '보낸 back(지금 탭)');
          await expectFlash(ctx, { tone: 'ok', text: `의제에 넣었습니다: ${A}.` });
          // 줄이 서고(사용자가 넣음, 다음 걸음·까닭), 머리말이 1 / 30이 되고, 넣은 칸은 비워진다.
          await rowOf(A).waitFor();
          await openRow(A);
          const text = await rowOf(A).innerText();
          for (const part of ['다음 걸음: 첫걸음을 정한다', '까닭: 흐름 시험이다', '사용자']) ok(text.includes(part), `넣은 줄에 "${part}"이 없다: ${text}`);
          ok((await agenda.innerText()).includes('1 / 30'), '넣은 뒤 머리말이 1 / 30이 아니다');
          eq(await agenda.getByLabel('하려는 일').inputValue(), '', '넣은 뒤 하려는 일 칸이 비워지지 않았다');
          // 하나뿐이면 올리거나 내릴 수 없다. 둘째를 넣으면 첫째는 [아래로]만, 둘째는 [위로]만 갖는다.
          eq(await rowOf(A).getByRole('button', { name: '위로' }).count() + (await rowOf(A).getByRole('button', { name: '아래로' }).count()), 0, '하나뿐인 의제에 순서 단추가 있다');
          await show(agenda.getByLabel('하려는 일'));
          await agenda.getByLabel('하려는 일').fill(B);
          mark = ctx.reqs.length;
          await agenda.getByRole('button', { name: '의제에 넣기' }).click();
          await exactlyOnePost(ctx, mark, '/autonomy/agenda');
          await expectFlash(ctx, { tone: 'ok', text: `의제에 넣었습니다: ${B}.` });
          await rowOf(B).waitFor();
          eq(JSON.stringify(await titles()), JSON.stringify([A, B]), '넣은 차례');
          await openRow(A);
          eq(await rowOf(A).getByRole('button', { name: '위로' }).count(), 0, '맨 위 의제에 [위로]가 있다');
          eq(await rowOf(A).getByRole('button', { name: '아래로' }).count(), 1, '맨 위 의제의 [아래로] 수');
          await openRow(B);
          eq(await rowOf(B).getByRole('button', { name: '위로' }).count(), 1, '맨 아래 의제의 [위로] 수');
          eq(await rowOf(B).getByRole('button', { name: '아래로' }).count(), 0, '맨 아래 의제에 [아래로]가 있다');
          // 새로 열어도 둘 다 있다. 둘째를 위로 올린다.
          await open(ctx, '/autonomy/agenda');
          eq(JSON.stringify(await titles()), JSON.stringify([A, B]), '새로 연 뒤의 차례');
          const moveAction = await rowOf(B).locator('form[action$="/move"]').first().getAttribute('action');
          await openRow(B);
          mark = ctx.reqs.length;
          await rowOf(B).getByRole('button', { name: '위로' }).click();
          post = bodyOf(await exactlyOnePost(ctx, mark, moveAction));
          eq(post.get('dir'), 'up', '보낸 dir');
          await expectFlash(ctx, { tone: 'ok', text: '의제 순서를 바꿨습니다.' });
          await until(async () => JSON.stringify(await titles()) === JSON.stringify([B, A]), '올린 뒤 차례가 [나, 가]가 되지 않는다');
          await open(ctx, '/autonomy/agenda');
          eq(JSON.stringify(await titles()), JSON.stringify([B, A]), '새로 연 뒤 올린 차례');
          // [끝]: 가를 끝으로 닫는다 → 열린 줄에서 사라지고 닫힌 의제 상자에 "끝"으로 선다.
          const doneAction = await rowOf(A).locator('form[action$="/done"]').getAttribute('action');
          await openRow(A);
          mark = ctx.reqs.length;
          await rowOf(A).getByRole('button', { name: '끝', exact: true }).click();
          await exactlyOnePost(ctx, mark, doneAction);
          await expectFlash(ctx, { tone: 'ok', text: `의제를 끝으로 닫았습니다: ${A}.` });
          await closedBox().waitFor();
          eq(await rowOf(A).count(), 0, '끝낸 의제가 열린 목록에 남아 있다');
          ok((await agenda.innerText()).includes('1 / 30'), '끝낸 뒤 머리말이 1 / 30이 아니다');
          await closedBox().locator('summary').click();
          const closedA = closedBox().locator('li').filter({ hasText: A });
          await closedA.waitFor({ state: 'visible' });
          ok((await closedA.innerText()).includes('끝'), '닫힌 의제에 "끝"이 없다');
          // [접기]: 나를 접는다 → 닫힌 의제 상자에 "접음"으로 선다. 열린 의제는 없어져 빈 안내가 돌아온다.
          const dropAction = await rowOf(B).locator('form[action$="/drop"]').getAttribute('action');
          await openRow(B);
          mark = ctx.reqs.length;
          await rowOf(B).getByRole('button', { name: '접기' }).click();
          await exactlyOnePost(ctx, mark, dropAction);
          await expectFlash(ctx, { tone: 'ok', text: `의제를 접었습니다: ${B}.` });
          await closedBox().locator('li').filter({ hasText: B }).waitFor({ state: 'attached' });
          if (!(await closedBox().evaluate((el) => el.open))) await closedBox().locator('summary').click();
          ok((await closedBox().locator('li').filter({ hasText: B }).innerText()).includes('접음'), '닫힌 의제에 "접음"이 없다');
          ok((await agenda.innerText()).includes('아직 의제가 없습니다.'), '열린 의제가 없는데 빈 안내가 없다');
          // 새로 열어도 닫힌 의제는 최근에 닫은 것부터 있다.
          await open(ctx, '/autonomy/agenda');
          await closedBox().locator('summary').click();
          eq(await closedBox().locator('li').count(), 2, '새로 연 뒤 닫힌 의제 수');
          // [지우기]: 둘을 지우면 상자가 사라진다.
          for (const title of [A, B]) {
            // 화면이 새로 그려지면 접힌 상자는 접힌 채로 돌아온다: 지울 때마다 연다.
            if (!(await closedBox().evaluate((el) => el.open))) await closedBox().locator('summary').click();
            const row = closedBox().locator('li').filter({ hasText: title });
            const action = await row.locator('form').getAttribute('action');
            ok(/^\/autonomy\/agenda\/[^/]+\/delete$/.test(action), `지우기 폼의 주소가 이상하다: ${action}`);
            mark = ctx.reqs.length;
            await row.getByRole('button', { name: '지우기' }).click();
            await exactlyOnePost(ctx, mark, action);
            await expectFlash(ctx, { tone: 'ok', text: `닫힌 의제를 지웠습니다: ${title}.` });
            await until(async () => (await row.count()) === 0, `지운 "${title}"가 닫힌 의제에 남아 있다`);
          }
          await until(async () => (await closedBox().count()) === 0, '다 지웠는데 닫힌 의제 상자가 남아 있다');
          await open(ctx, '/autonomy/agenda');
          ok((await agenda.innerText()).includes('0 / 30'), '다 지운 뒤 머리말이 0 / 30이 아니다');
          eq(await closedBox().count(), 0, '새로 연 뒤 닫힌 의제 상자가 있다');
        } finally {
          // 남은 것을 모두 닫아 지운다(다음 화면 크기의 단계가 빈 저장소에서 시작하게).
          try {
            const left = (await liveGet('/autonomy')).extra.agenda;
            for (const a of left.open) await livePost(`/autonomy/agenda/${a.id}/done`, {});
            const closed = (await liveGet('/autonomy')).extra.agenda.closed;
            for (const a of closed) await livePost(`/autonomy/agenda/${a.id}/delete`, {});
          } catch {
            // 정리를 못 해도 단계의 결과는 그대로다.
          }
        }
      });
    });

    await step(ctx, '8l 숙고: 설정 저장 → 새로 열어 보기 → 되돌리기(/autonomy/ponder/settings)', {}, async () => {
      await withSet('live', async () => {
        const KEYS = ['mode', 'session', 'talk', 'daily_turns', 'turn_usd', 'batch_minutes', 'gap_minutes', 'afternoon', 'model'];
        const settingsOf = async () => (await liveGet('/autonomy')).extra.ponder.settings;
        let original = null;
        try {
          const before = await settingsOf();
          original = Object.fromEntries(KEYS.map((k) => [k, String(before[k])]));
          // 숙고의 상태는 자율 › 숙고·의제 탭, 설정 칸은 자율 › 설정 탭에 있다(결정 0083).
          await open(ctx, '/autonomy/agenda');
          const csrf = await csrfOf(ctx);
          const ponder = page.locator('section#ponder');
          const form = page.locator('section#ponder-settings form[action="/autonomy/ponder/settings"]');
          await show(ponder);
          // 켜짐·꺼짐 배지와 [지금 한 번 깨우기]는 데몬의 지금 상태와 같다. 이 단계는 모드를 건드리지 않는다(실제 턴을 깨우지 않는다).
          const on = (await liveGet('/autonomy')).extra.ponder.on;
          eq(await hasBadge(ponder, on ? '켜짐' : '꺼짐').count(), 1, '켜짐·꺼짐 배지 수');
          eq(await ponder.locator('form[action="/autonomy/ponder/wake"]').count(), on ? 1 : 0, '지금 한 번 깨우기 폼 수');
          eq(await ponder.locator('form[action="/autonomy/ponder/settings"]').count(), 0, '숙고·의제 탭에는 설정 폼이 없다');
          await open(ctx, '/autonomy/settings');
          // 처음 값이 폼에 채워져 있다.
          for (const k of KEYS) eq(await form.locator(`[name=${k}]`).inputValue(), original[k], `처음 ${k} 칸`);
          // 하루 턴 상한과 말 걸기 성향만 바꾼다.
          const turns = String(Number(original.daily_turns) === 41 ? 42 : 41);
          const talk = await form.locator('select[name=talk] option').evaluateAll((list, current) => list.map((o) => o.value).find((v) => v !== current), original.talk);
          ok(talk, '다른 말 걸기 성향이 없다');
          await show(form);
          await form.locator('input[name=daily_turns]').fill(turns);
          await form.locator('select[name=talk]').selectOption(talk);
          let mark = ctx.reqs.length;
          await form.getByRole('button', { name: '저장' }).click();
          let post = bodyOf(await exactlyOnePost(ctx, mark, '/autonomy/ponder/settings'));
          eq(post.get('daily_turns'), turns, '보낸 daily_turns');
          eq(post.get('talk'), talk, '보낸 talk');
          for (const k of KEYS.filter((k) => k !== 'daily_turns' && k !== 'talk')) eq(post.get(k), original[k], `고치지 않은 칸 ${k}이 함께 가야 한다`);
          eq(post.get('csrf'), csrf, '보낸 csrf');
          eq(post.get('back'), '/autonomy/settings', '보낸 back(지금 탭)');
          await expectFlash(ctx, { tone: 'ok', text: '숙고 값을 저장했습니다. 다음 확인부터 씁니다.' });
          eq(pathOf(ctx), '/autonomy/settings', '저장한 뒤에도 설정 탭에 있다');
          // 저장소에 적혔다: 데몬이 새 값을 내고, 문서를 새로 열어도 폼과 머리말과 "말 걸기" 이름표가 새 값이다.
          const saved = await settingsOf();
          eq(String(saved.daily_turns), turns, '저장소의 daily_turns');
          eq(saved.talk, talk, '저장소의 talk');
          await open(ctx, '/autonomy/settings');
          await show(form);
          eq(await form.locator('input[name=daily_turns]').inputValue(), turns, '새로 연 뒤 daily_turns 칸');
          eq(await form.locator('select[name=talk]').inputValue(), talk, '새로 연 뒤 talk 칸');
          await open(ctx, '/autonomy/agenda');
          ok((await ponder.innerText()).includes(`/ ${turns}`), '새로 연 뒤 머리말에 새 하루 상한이 없다');
          ok((await ponder.innerText()).includes(saved.talk_label), '새로 연 뒤 "말 걸기" 이름표가 새 값이 아니다');
          await open(ctx, '/autonomy/settings');
          await show(form);
          // 원래 값으로 돌려 놓는다.
          await form.locator('input[name=daily_turns]').fill(original.daily_turns);
          await form.locator('select[name=talk]').selectOption(original.talk);
          mark = ctx.reqs.length;
          await form.getByRole('button', { name: '저장' }).click();
          post = bodyOf(await exactlyOnePost(ctx, mark, '/autonomy/ponder/settings'));
          eq(post.get('daily_turns'), original.daily_turns, '되돌리며 보낸 daily_turns');
          eq(post.get('talk'), original.talk, '되돌리며 보낸 talk');
          await expectFlash(ctx, { tone: 'ok', text: '숙고 값을 저장했습니다. 다음 확인부터 씁니다.' });
          await open(ctx, '/autonomy/settings');
          await show(form);
          eq(await form.locator('input[name=daily_turns]').inputValue(), original.daily_turns, '되돌린 뒤 daily_turns 칸');
          eq(await form.locator('select[name=talk]').inputValue(), original.talk, '되돌린 뒤 talk 칸');
        } finally {
          // 중간에 실패해도 원래 값으로 돌려 놓는다. 거절된 저장도 리다이렉트로 답하므로 저장소를 다시 읽어 확인한다.
          if (original) {
            await livePost('/autonomy/ponder/settings', original).catch(() => {});
            const now = await settingsOf().catch(() => null);
            const off = KEYS.filter((k) => !now || String(now[k]) !== original[k]);
            if (off.length > 0) fail(`숙고 값을 원래대로 돌리지 못했다: ${off.join(', ')}`);
          }
        }
      });
    });

    await step(ctx, '8m 꿈: 설정 저장 → 새로 열어 보기 → 되돌리기(/dreams/settings)', {}, async () => {
      await withSet('live', async () => {
        // 체크 칸은 꺼지면 오지 않는다: 폼은 숨은 칸 model_stages=1과 함께 보내고, 데몬은 그때만 오지 않은 되새김·통합을 끈 것으로 읽는다.
        const settingsOf = async () => (await liveGet('/dreams')).extra;
        const summaryOf = (x) => JSON.stringify([x.enabled, x.cleanup, x.reflect, x.consolidate, x.evaluate, String(x.night_usd), String(x.max_ops), x.model, String(x.keep_revisions), ...x.kept.map((k) => String(k.days))]);
        const formOf = (x) => ({
          ...(x.enabled ? { enabled: '1' } : {}),
          ...(x.cleanup ? { cleanup: '1' } : {}),
          ...(x.reflect ? { reflect: '1' } : {}),
          ...(x.consolidate ? { consolidate: '1' } : {}),
          model_stages: '1',
          // 자기 평가는 숨은 칸 evaluate_stage와 함께 간다(model_stages와 따로). 켜면 값 on.
          evaluate_stage: '1',
          ...(x.evaluate ? { evaluate: 'on' } : {}),
          night_usd: String(x.night_usd),
          max_ops: String(x.max_ops),
          model: x.model,
          keep_revisions: String(x.keep_revisions),
          ...Object.fromEntries(x.kept.map((k) => [k.name, String(k.days)])),
        });
        let original = null;
        try {
          const before = await settingsOf();
          original = formOf(before);
          // 꿈 설정은 자율 › 설정 탭에 있다(결정 0083).
          await open(ctx, '/autonomy/settings');
          const csrf = await csrfOf(ctx);
          const form = page.locator('section#dream-settings form[action="/dreams/settings"]');
          await show(form);
          // 처음 값이 폼에 채워져 있다. 숨은 칸은 하나다.
          eq(JSON.stringify(await form.locator('input[name=model_stages]').evaluateAll((l) => l.map((i) => i.type + ':' + i.value))), JSON.stringify(['hidden:1']), '숨은 칸 model_stages');
          eq(JSON.stringify(await form.locator('input[name=evaluate_stage]').evaluateAll((l) => l.map((i) => i.type + ':' + i.value))), JSON.stringify(['hidden:1']), '숨은 칸 evaluate_stage');
          eq(await form.locator('input[name=evaluate]').isChecked(), before.evaluate, '처음 evaluate 칸');
          eq(await form.locator('input[name=reflect]').isChecked(), before.reflect, '처음 reflect 칸');
          eq(await form.locator('input[name=consolidate]').isChecked(), before.consolidate, '처음 consolidate 칸');
          eq(await form.locator('input[name=night_usd]').inputValue(), String(before.night_usd), '처음 night_usd 칸');
          eq(await form.locator('input[name=max_ops]').inputValue(), String(before.max_ops), '처음 max_ops 칸');
          eq(await form.locator('input[name=model]').inputValue(), before.model, '처음 model 칸');
          // 되새김 스위치, 밤 예산(소수), 연산 상한을 바꾼다.
          const ops = String(before.max_ops === 7 ? 8 : 7);
          const usd = String(before.night_usd === 1.5 ? 1.25 : 1.5);
          await form.locator('input[name=reflect]').setChecked(!before.reflect);
          await form.locator('input[name=evaluate]').setChecked(!before.evaluate);
          await form.locator('input[name=night_usd]').fill(usd);
          await form.locator('input[name=max_ops]').fill(ops);
          let mark = ctx.reqs.length;
          await form.getByRole('button', { name: '저장' }).click();
          let post = bodyOf(await exactlyOnePost(ctx, mark, '/dreams/settings'));
          eq(post.get('model_stages'), '1', '보낸 model_stages');
          eq(post.get('evaluate_stage'), '1', '보낸 evaluate_stage');
          eq(post.get('evaluate'), before.evaluate ? null : 'on', '보낸 evaluate(꺼진 칸은 오지 않는다)');
          eq(post.get('reflect'), before.reflect ? null : '1', '보낸 reflect(꺼진 칸은 오지 않는다)');
          eq(post.get('night_usd'), usd, '보낸 night_usd');
          eq(post.get('max_ops'), ops, '보낸 max_ops');
          for (const k of Object.keys(original).filter((k) => !['reflect', 'evaluate', 'night_usd', 'max_ops'].includes(k))) eq(post.get(k), original[k], `고치지 않은 칸 ${k}이 함께 가야 한다`);
          for (const k of ['enabled', 'cleanup', 'consolidate']) eq(post.has(k), k in original, `보낸 ${k} 칸의 유무`);
          eq(post.get('csrf'), csrf, '보낸 csrf');
          eq(post.get('back'), '/autonomy/settings', '보낸 back(지금 탭)');
          await expectFlash(ctx, { tone: 'ok', text: '꿈 설정을 저장했습니다. 다음 밤부터 적용됩니다.' });
          // 저장소에 적혔다: 고친 것만 바뀌고(숨은 칸이 있어도 되새김 말고는 그대로), 문서를 새로 열어도 폼이 새 값이다.
          const saved = await settingsOf();
          eq(saved.reflect, !before.reflect, '저장소의 reflect');
          eq(saved.consolidate, before.consolidate, '저장소의 consolidate(건드리지 않은 스위치)');
          eq(saved.evaluate, !before.evaluate, '저장소의 evaluate');
          eq(String(saved.night_usd), usd, '저장소의 night_usd');
          eq(String(saved.max_ops), ops, '저장소의 max_ops');
          await open(ctx, '/autonomy/settings');
          await show(form);
          eq(await form.locator('input[name=reflect]').isChecked(), !before.reflect, '새로 연 뒤 reflect 칸');
          eq(await form.locator('input[name=evaluate]').isChecked(), !before.evaluate, '새로 연 뒤 evaluate 칸');
          eq(await form.locator('input[name=consolidate]').isChecked(), before.consolidate, '새로 연 뒤 consolidate 칸');
          eq(await form.locator('input[name=night_usd]').inputValue(), usd, '새로 연 뒤 night_usd 칸');
          eq(await form.locator('input[name=max_ops]').inputValue(), ops, '새로 연 뒤 max_ops 칸');
          // 원래 값으로 돌려 놓는다.
          await form.locator('input[name=reflect]').setChecked(before.reflect);
          await form.locator('input[name=evaluate]').setChecked(before.evaluate);
          await form.locator('input[name=night_usd]').fill(String(before.night_usd));
          await form.locator('input[name=max_ops]').fill(String(before.max_ops));
          mark = ctx.reqs.length;
          await form.getByRole('button', { name: '저장' }).click();
          post = bodyOf(await exactlyOnePost(ctx, mark, '/dreams/settings'));
          eq(post.get('reflect'), before.reflect ? '1' : null, '되돌리며 보낸 reflect');
          eq(post.get('evaluate'), before.evaluate ? 'on' : null, '되돌리며 보낸 evaluate');
          eq(post.get('night_usd'), String(before.night_usd), '되돌리며 보낸 night_usd');
          eq(post.get('max_ops'), String(before.max_ops), '되돌리며 보낸 max_ops');
          await expectFlash(ctx, { tone: 'ok', text: '꿈 설정을 저장했습니다. 다음 밤부터 적용됩니다.' });
          eq(summaryOf(await settingsOf()), summaryOf(before), '되돌린 뒤의 저장소');
          await open(ctx, '/autonomy/settings');
          await show(form);
          eq(await form.locator('input[name=reflect]').isChecked(), before.reflect, '되돌린 뒤 reflect 칸');
          eq(await form.locator('input[name=evaluate]').isChecked(), before.evaluate, '되돌린 뒤 evaluate 칸');
          eq(await form.locator('input[name=night_usd]').inputValue(), String(before.night_usd), '되돌린 뒤 night_usd 칸');
          eq(await form.locator('input[name=max_ops]').inputValue(), String(before.max_ops), '되돌린 뒤 max_ops 칸');
        } finally {
          // 중간에 실패해도 원래 값으로 돌려 놓는다. 거절된 저장도 리다이렉트로 답하므로 저장소를 다시 읽어 확인한다.
          if (original) {
            await livePost('/dreams/settings', original).catch(() => {});
            const now = await settingsOf().catch(() => null);
            const same = now && JSON.stringify(formOf(now)) === JSON.stringify(original);
            if (!same) fail('꿈 설정을 원래대로 돌리지 못했다');
          }
        }
      });
    });

    await step(ctx, '8n 꿈의 연산: [되돌리기]·[적용]·[버리기|닫기]·[이 밤을 통째로 되돌리기]가 맞는 주소로 간다(/dreams/ops/…, /dreams/{night}/undo)', {}, async () => {
      // 시험 서버의 저장소는 비어 있어 이 연산과 밤이 없다: 처리기는 오류 안내로 답한다(왕복은 맞다). 쓰기는 일어나지 않는다.
      const response = await ctx.context.request.get(`${ctx.base}/dreams`, { headers: { Accept: 'application/json' } });
      ok(response.ok(), `꿈 화면 데이터를 못 받았다(HTTP ${response.status()})`);
      const x = (await response.json()).extra;
      const undoOp = x.nights.flatMap((n) => n.ops).find((o) => o.undoable);
      const held = x.waiting.find((w) => w.apply_action);
      const ask = x.waiting.find((w) => !w.apply_action);
      const night = x.nights.find((n) => n.can_undo);
      ok(undoOp && held && ask && night, '시험 데이터에 되돌릴 연산, 보류, 물어보기, 되돌릴 밤이 모두 있어야 한다');
      await open(ctx, '/dreams');
      const csrf = await csrfOf(ctx);
      const press = async (scope, action, name, text) => {
        const form = page.locator(scope).locator(`form[action="${action}"]`);
        await show(form);
        const mark = ctx.reqs.length;
        await form.getByRole('button', { name, exact: true }).click();
        const body = bodyOf(await exactlyOnePost(ctx, mark, action));
        eq(body.get('csrf'), csrf, `${action}로 보낸 csrf`);
        eq(body.get('back'), '/dreams', `${action}로 보낸 back`);
        await expectFlash(ctx, { tone: 'bad', text });
      };
      // 보류에는 [적용]·[버리기], 물어보기에는 [닫기]만 있다.
      const waiting = page.locator('section#dream-waiting');
      eq(await waiting.locator(`form[action="/dreams/ops/${ask.id}/apply"]`).count(), 0, '물어보기의 [적용] 폼 수');
      await show(waiting.locator(`form[action="${ask.dismiss_action}"]`));
      eq(await waiting.locator(`form[action="${ask.dismiss_action}"]`).getByRole('button', { name: ask.dismiss_label, exact: true }).count(), 1, '물어보기의 [닫기]');
      await press('section#dream-waiting', held.apply_action, '적용', '적용하지 못했습니다');
      await press('section#dream-waiting', held.dismiss_action, held.dismiss_label, '바꾸지 못했습니다');
      await press('section#dream-waiting', ask.dismiss_action, ask.dismiss_label, '바꾸지 못했습니다');
      // 연산 줄의 [되돌리기]. 접힌 밤은 먼저 펼친다.
      const nightBox = (n) => page.locator('section#dream-ops details').filter({ hasText: `${n.night} 밤` }).first();
      const unfold = async (n) => {
        const box = nightBox(n);
        if (!(await box.evaluate((d) => d.open))) await box.locator('summary').click();
        await show(box);
      };
      await unfold(x.nights.find((n) => n.ops.some((o) => o.undoable)));
      await press('section#dream-ops', undoOp.undo_action, '되돌리기', '되돌리지 못했습니다');
      // 밤 통째로: 첫 단추는 묻는 창을 열 뿐이고, 닫으면 보내지 않으며, 창 안의 확인이 보낸다.
      await unfold(night);
      const dialog = page.locator(`dialog:has(form[action="${night.undo_action}"])`);
      const openIt = async () => {
        const opener = nightBox(night).getByRole('button', { name: '이 밤을 통째로 되돌리기', exact: true });
        await show(opener);
        await opener.click();
        await until(async () => dialog.evaluate((d) => d.open), '[이 밤을 통째로 되돌리기]를 눌러도 묻는 창이 열리지 않는다');
      };
      const mark = ctx.reqs.length;
      await openIt();
      ok((await dialog.innerText()).includes(x.undo_note), '묻는 창에 되돌리기 설명이 없다');
      await dialog.getByRole('button', { name: '닫기', exact: true }).click();
      await until(async () => !(await dialog.evaluate((d) => d.open)), '"닫기"로 묻는 창이 닫히지 않는다');
      await sleep(500);
      eq(postsTo(ctx, mark, night.undo_action).length, 0, '묻는 창만 열고 닫았는데 POST가 갔다');
      await openIt();
      await dialog.getByRole('button', { name: '되돌리기', exact: true }).click();
      const body = bodyOf(await exactlyOnePost(ctx, mark, night.undo_action, `${night.undo_action}(확인)`));
      eq(body.get('csrf'), csrf, '밤 되돌리기로 보낸 csrf');
      eq(body.get('back'), '/dreams', '밤 되돌리기로 보낸 back');
      await expectFlash(ctx, { tone: 'bad', text: '되돌리지 못했습니다' });
      ok(!(await page.locator('dialog[open]').count()), '확인한 뒤에도 열린 창이 남았다');
    });

    await step(ctx, '8o 꿈의 교훈: [고치기]·[고정|고정 풀기]·[내리기]·[되살리기]·[교훈 더하기]가 맞는 주소로 간다(/dreams/lessons/…)', {}, async () => {
      // 시험 서버의 저장소는 비어 있어 이 교훈이 없다: 처리기는 오류 안내로 답한다(왕복은 맞다). 쓰기는 일어나지 않는다.
      // [교훈 더하기]는 빈 글(공백 하나)로 보내 거절당한다.
      const response = await ctx.context.request.get(`${ctx.base}/dreams`, { headers: { Accept: 'application/json' } });
      ok(response.ok(), `꿈 화면 데이터를 못 받았다(HTTP ${response.status()})`);
      const x = (await response.json()).extra;
      const pinned = x.lessons.find((l) => l.pinned);
      const plain = x.lessons.find((l) => !l.pinned && l.runs.length > 0);
      const retired = x.lessons_retired[0];
      ok(pinned && plain && retired, '시험 데이터에 고정한 교훈, 고정하지 않은 교훈, 내린 교훈이 모두 있어야 한다');
      await open(ctx, '/lessons');
      const csrf = await csrfOf(ctx);
      const lessons = page.locator('section#dream-lessons');
      const rowOf = (action) => lessons.locator('li').filter({ has: page.locator(`form[action="${action}"]`) }).first();
      const unfold = async (scope, summary) => {
        const box = scope.locator('details').filter({ has: page.locator('summary', { hasText: summary }) }).first();
        // 접힌 상자가 타일의 창 안이면 그 창을 열고, 밖이면 열려 있던 다른 창을 닫는다.
        await show(box.locator('summary').first());
        if (!(await box.evaluate((d) => d.open))) await box.locator('summary').first().click();
        await show(box);
      };
      const sent = async (action, name, scope, text) => {
        const form = scope.locator(`form[action="${action}"]`);
        await show(form);
        const mark = ctx.reqs.length;
        await form.getByRole('button', { name, exact: true }).click();
        const body = bodyOf(await exactlyOnePost(ctx, mark, action));
        eq(body.get('csrf'), csrf, `${action}로 보낸 csrf`);
        eq(body.get('back'), '/lessons', `${action}로 보낸 back(지금 탭)`);
        await expectFlash(ctx, { tone: 'bad', text });
        return body;
      };
      // 줄의 단추: 고정이면 [고정 풀기], 아니면 [고정]. 둘 다 [내리기]가 있다.
      eq(await rowOf(pinned.edit_action).locator('form[action$="/pin"]').count(), 0, '고정한 교훈의 [고정] 폼 수');
      eq(await rowOf(plain.edit_action).locator('form[action$="/unpin"]').count(), 0, '고정하지 않은 교훈의 [고정 풀기] 폼 수');
      await sent(pinned.pin_action, pinned.pin_label, rowOf(pinned.edit_action), '교훈을 바꾸지 못했습니다');
      await sent(plain.pin_action, plain.pin_label, rowOf(plain.edit_action), '교훈을 바꾸지 못했습니다');
      await sent(plain.retire_action, '내리기', rowOf(plain.edit_action), '교훈을 바꾸지 못했습니다');
      // [고치기]: 접힌 폼을 펴면 지금 값이 채워져 있고, 그대로 보내면 글·낱말·켜 둔 실행 종류만 간다.
      await unfold(rowOf(plain.edit_action), '고치기');
      const edit = lessons.locator(`form[action="${plain.edit_action}"]`);
      eq(await edit.locator('textarea[name=text]').inputValue(), plain.text, '고치기 폼의 처음 글');
      eq(await edit.locator('input[name=words]').inputValue(), plain.words_value, '고치기 폼의 처음 낱말');
      for (const r of x.lesson_runs) eq(await edit.locator(`input[name=${r.name}]`).isChecked(), plain.runs.includes(r.value), `고치기 폼의 ${r.name} 칸`);
      const editBody = await sent(plain.edit_action, '고치기', lessons, '교훈을 고치지 못했습니다');
      eq(editBody.get('text'), plain.text, '고치며 보낸 text');
      eq(editBody.get('words'), plain.words_value, '고치며 보낸 words');
      for (const r of x.lesson_runs) eq(editBody.get(r.name), plain.runs.includes(r.value) ? 'on' : null, `고치며 보낸 ${r.name}(꺼진 칸은 오지 않는다)`);
      // 내린 교훈의 [되살리기].
      await unfold(lessons, '내린 교훈');
      await sent(retired.restore_action, '되살리기', lessons, '교훈을 바꾸지 못했습니다');
      // [교훈 더하기]: 빈 칸의 폼. 공백만 보내 거절당하게 하고, 낱말과 켠 실행 종류가 맞는 칸 이름으로 가는지 본다.
      await unfold(lessons, '교훈 더하기');
      const add = lessons.locator(`form[action="${x.lesson_add_action}"]`);
      eq(await add.locator('textarea[name=text]').inputValue(), '', '더하기 폼의 처음 글');
      eq(await add.locator('input[type=checkbox]:checked').count(), 0, '더하기 폼에서 켜진 실행 종류 수');
      await add.locator('textarea[name=text]').fill(' ');
      await add.locator('input[name=words]').fill('택배, 배송');
      await add.locator('input[name=run_chat]').setChecked(true);
      await add.locator('input[name=run_think]').setChecked(true);
      const addBody = await sent(x.lesson_add_action, '교훈 더하기', lessons, '교훈을 더하지 못했습니다');
      eq(addBody.get('words'), '택배, 배송', '더하며 보낸 words');
      eq(JSON.stringify(x.lesson_runs.filter((r) => addBody.get(r.name) === 'on').map((r) => r.value)), JSON.stringify(['chat', 'think']), '더하며 보낸 실행 종류');
      eq(x.lesson_runs.filter((r) => addBody.has(r.name) && addBody.get(r.name) !== 'on').length, 0, '꺼진 실행 종류는 오지 않는다');
    });

    // ===== 8q. 로그인 레시피(결정 0080 C2) =====
    await step(ctx, '8q 로그인 레시피: [다시 써 보기]·[레시피 지우기](묻는 창)가 맞는 주소로 간다(/logins/{id}/recipe/…)', { m: false }, async () => {
      await withSet('healthy', async () => {
        await open(ctx, '/logins');
        const csrf = await csrfOf(ctx);
        const id = 'www.example.com';
        const retry = page.locator(`form[action="/logins/${id}/recipe/retry"]`);
        await show(retry);
        let mark = ctx.reqs.length;
        await retry.getByRole('button', { name: '다시 써 보기' }).click();
        const body = bodyOf(await exactlyOnePost(ctx, mark, `/logins/${id}/recipe/retry`));
        eq(body.get('csrf'), csrf, '다시 써 보기로 보낸 csrf');
        await expectFlash(ctx, { tone: 'bad', text: '브라우저가 꺼져 있다' });
        // 지우기: 묻는 창에서 확인해야 보낸다.
        await open(ctx, '/logins');
        const form = page.locator(`form[action="/logins/${id}/recipe/delete"]`);
        const dialog = form.locator('xpath=ancestor::dialog[1]');
        const opener = dialog.locator('xpath=preceding-sibling::button[1]');
        await show(opener);
        await opener.click();
        await until(() => dialog.evaluate((d) => d.open), '레시피 지우기를 눌러도 묻는 창이 열리지 않는다');
        mark = ctx.reqs.length;
        await dialog.getByRole('button', { name: '지우기' }).click();
        const sent = bodyOf(await exactlyOnePost(ctx, mark, `/logins/${id}/recipe/delete`));
        eq(sent.get('csrf'), csrf, '레시피 지우기로 보낸 csrf');
        await expectFlash(ctx, { tone: 'bad', text: '브라우저가 꺼져 있다' });
        ok(!(await page.locator('dialog[open]').count()), '확인한 뒤에도 열린 창이 남았다');
      });
    });

    // ===== 8u. 로그인 수단·승인 대기(결정 0080 C4-가) =====
    await step(ctx, '8u 로그인 수단: 승인 기다리는 계정의 남은 시간 글, 수단 고르기가 맞는 주소로 간다(/logins/{id}/via), 수단으로 쓰이는 계정은 고르기가 없다', {}, async () => {
      // 시험 데이터 서버에는 브라우저가 없어 처리기가 "브라우저가 꺼져 있다"로 답한다. 폼이 보내는 값만 본다.
      await withSet('healthy', async () => {
        const response = await ctx.context.request.get(`${ctx.base}/logins`, { headers: { Accept: 'application/json' } });
        ok(response.ok(), `로그인 화면 데이터를 못 받았다(HTTP ${response.status()})`);
        const x = (await response.json()).extra;
        const waiting = x.accounts.find((a) => a.login_via.waiting);
        const locked = x.accounts.find((a) => a.login_via.via_locked_text);
        const viaOf = x.accounts.find((a) => a.login_via.via);
        const free = x.accounts.find((a) => !a.login_via.via && !a.login_via.via_locked_text && a.login_via.via_choices.length > 1);
        ok(waiting && locked && viaOf && free, '시험 데이터에 승인을 기다리는 계정, 수단으로 쓰이는 계정, 다른 계정으로 로그인하는 계정, 고를 수 있는 계정이 모두 있어야 한다');
        await open(ctx, '/logins');
        const csrf = await csrfOf(ctx);
        const via = page.locator('section#login-via');
        await show(via);
        ok(await via.getByText(x.via_warning).first().isVisible(), '다른 계정으로 로그인할 때의 경고 글이 보이지 않는다');
        // 승인을 기다리는 계정: 남은 시간 글이 계정 줄과 로그인 수단 구역에 보인다.
        ok((await page.getByText(waiting.login_via.waiting_text).count()) >= 2, `승인 기다리는 글(${waiting.login_via.waiting_text})이 계정 줄과 로그인 수단 구역에 모두 보여야 한다`);
        // 수단으로 쓰이는 계정: 까닭이 보이고 고르기는 없다.
        eq(await page.locator(`form[action="/logins/${locked.id}/via"]`).count(), 0, '수단으로 쓰이는 계정의 고르기 폼 수');
        await show(via.getByText(locked.login_via.via_locked_text));
        ok(await via.getByText(locked.login_via.via_locked_text).isVisible(), '수단으로 쓰이는 계정의 까닭이 보이지 않는다');
        // 고르기: 다른 계정으로 로그인하게 정한다.
        const pick = via.locator(`form[action="/logins/${free.id}/via"]`);
        await show(pick);
        await pick.locator('select[name=via]').selectOption(viaOf.login_via.via);
        let mark = ctx.reqs.length;
        await pick.getByRole('button', { name: '수단 저장' }).click();
        let body = bodyOf(await exactlyOnePost(ctx, mark, `/logins/${free.id}/via`));
        eq(body.get('via'), viaOf.login_via.via, '보낸 via');
        eq(body.get('csrf'), csrf, '보낸 csrf');
        await expectFlash(ctx, { tone: 'bad', text: '브라우저가 꺼져 있다' });
        // 되돌리기: 아이디·비밀번호는 빈 값으로 간다.
        await open(ctx, '/logins');
        const back = page.locator(`section#login-via form[action="/logins/${viaOf.id}/via"]`);
        await show(back);
        eq(await back.locator('select[name=via]').inputValue(), viaOf.login_via.via, '지금 수단이 골라져 있어야 한다');
        await back.locator('select[name=via]').selectOption('');
        mark = ctx.reqs.length;
        await back.getByRole('button', { name: '수단 저장' }).click();
        body = bodyOf(await exactlyOnePost(ctx, mark, `/logins/${viaOf.id}/via`));
        eq(body.get('via'), '', '아이디·비밀번호로 돌릴 때 보낸 via');
        await expectFlash(ctx, { tone: 'bad', text: '브라우저가 꺼져 있다' });
      });
    });

    await step(ctx, '8r 꿈의 제안: [진행]·[넘기기]·[확인]이 맞는 주소로 간다(/dreams/suggestions/…)', {}, async () => {
      // 시험 서버의 저장소는 비어 있어 이 제안이 없다: 처리기는 오류 안내로 답한다(왕복은 맞다). 쓰기는 일어나지 않는다.
      // 구조 제안은 [진행]이 없고 [확인]만 있다(같은 skip 주소).
      const response = await ctx.context.request.get(`${ctx.base}/dreams`, { headers: { Accept: 'application/json' } });
      ok(response.ok(), `꿈 화면 데이터를 못 받았다(HTTP ${response.status()})`);
      const x = (await response.json()).extra;
      const plain = x.suggestions.find((s) => s.apply_action);
      const structure = x.suggestions.find((s) => !s.apply_action);
      ok(plain && structure, '시험 데이터에 진행할 수 있는 제안과 구조 제안이 모두 있어야 한다');
      ok(x.waiting_total >= x.suggestions.length, `확인이 필요한 것의 수(${x.waiting_total})가 열린 제안 수(${x.suggestions.length})보다 적다`);
      await open(ctx, '/dreams');
      const csrf = await csrfOf(ctx);
      const waiting = page.locator('section#dream-waiting');
      eq(await waiting.locator('form[action^="/dreams/suggestions/"][action$="/apply"]').count(), x.suggestions.filter((s) => s.apply_action).length, '[진행] 폼 수');
      eq(await waiting.locator(`form[action="/dreams/suggestions/${structure.id}/apply"]`).count(), 0, '구조 제안의 [진행] 폼 수');
      const sent = async (action, name, text) => {
        const form = waiting.locator(`form[action="${action}"]`);
        await show(form);
        const mark = ctx.reqs.length;
        await form.getByRole('button', { name, exact: true }).click();
        const body = bodyOf(await exactlyOnePost(ctx, mark, action));
        eq(body.get('csrf'), csrf, `${action}로 보낸 csrf`);
        eq(body.get('back'), '/dreams', `${action}로 보낸 back`);
        await expectFlash(ctx, { tone: 'bad', text });
      };
      await sent(plain.skip_action, plain.skip_label, '바꾸지 못했습니다');
      await sent(plain.apply_action, plain.apply_label, '진행하지 못했습니다');
      await sent(structure.skip_action, structure.skip_label, '바꾸지 못했습니다');
    });

    // ===== 8w. 에이전트(멀티 에이전트 계획안 4.14) =====
    // 에이전트 화면의 쓰기는 시험 서버에서 진짜로 돌리지 않는다(만들기는 샌드박스를 만들고, 인사는 모델을 부르고, 지우기는 지운다).
    // 브라우저에서 /agents 아래 POST의 답을 꾸며 주고(처리했다는 안내 + 같은 화면으로 돌아가라는 답), 요청이 알맞은 주소에 알맞은 칸으로
    // 닿는지와 그 답의 안내가 화면에 보이는지를 본다. 화면의 자료(에이전트 이름·아이디)는 서버가 준 것을 읽어 쓰므로 시험 데이터의
    // 구체적인 값에 기대지 않는다. 서버가 에이전트 화면을 싣지 않으면 단계는 "건너뜀"이라고 알리고 지나간다.
    const AGENTS_OK = '시험: 처리했습니다.';
    const agentsServed = async () => {
      const response = await ctx.context.request.get(ctx.base + '/agents', { headers: { Accept: 'application/json', 'x-fixture-set': 'full' } });
      const served = response.ok() && (await response.json()).page === 'agents';
      if (!served) ctx.notes.push('이 서버는 에이전트 화면을 싣지 않아 건너뜀(데몬의 시험 데이터에 에이전트가 들어오면 돈다)');
      return served;
    };
    const stubAgentPosts = async () => {
      const handler = async (route) => {
        if (route.request().method() !== 'POST') return route.continue();
        const here = new URL(page.url());
        return route.fulfill({
          status: 200,
          contentType: 'application/json',
          body: JSON.stringify({ redirect: here.pathname + here.search, flash: { tone: 'ok', text: AGENTS_OK } }),
        });
      };
      const matcher = (url) => url.pathname === '/agents' || url.pathname.startsWith('/agents/');
      await page.route(matcher, handler);
      return () => page.unroute(matcher, handler).catch(() => {});
    };
    /** 목록의 첫 에이전트 주소(없으면 null). */
    const firstAgent = async () => {
      await open(ctx, '/agents');
      const link = page.locator('section#agent-list a[href^="/agents/"]').first();
      return (await link.count()) > 0 ? link.getAttribute('href') : null;
    };

    await step(ctx, '8w 에이전트: 메뉴에서 목록·세부로 이동(문서 다시 받기 없이)', {}, async () => {
      await withSet('full', async () => {
        if (!(await agentsServed())) return;
        await open(ctx, '/');
        const marker = await setMarker(ctx);
        const mark = ctx.reqs.length;
        await clickNav(ctx, '에이전트');
        await until(async () => pathOf(ctx) === '/agents' && (await h1Of(ctx)) === '에이전트', '메뉴의 "에이전트"를 눌러도 /agents가 그려지지 않는다');
        await expectCurrent(ctx, '/agents');
        const link = page.locator('section#agent-list a[href^="/agents/"]').first();
        if ((await link.count()) === 0) {
          ctx.notes.push('시험 데이터에 에이전트가 없어 세부 이동은 건너뜀');
        } else {
          const href = await link.getAttribute('href');
          await link.click();
          await until(() => pathOf(ctx) === href, '카드를 눌러도 세부 화면으로 가지 않는다(주소 ' + pathOf(ctx) + ')');
          await settled(ctx);
          await expectCurrent(ctx, '/agents');
          await page.locator('main#main a.back').click();
          await until(() => pathOf(ctx) === '/agents', '"에이전트" 돌아가기 링크가 목록으로 가지 않는다');
          await page.goBack();
          await until(() => pathOf(ctx) === href, '뒤로 가기가 세부 화면을 그리지 않는다');
        }
        await expectNoDocumentLoad(ctx, mark, marker, '에이전트 메뉴·카드·돌아가기·뒤로 가기');
      });
    });

    await step(ctx, '8w2 에이전트: 만들기 폼(/agents/new): 필수 칸·도구 체크 상자·칸 이름', { m: false }, async () => {
      await withSet('full', async () => {
        if (!(await agentsServed())) return;
        await open(ctx, '/agents');
        const create = page.locator('main#main a[href="/agents/new"]');
        if ((await create.count()) === 0) {
          ctx.notes.push('만들 수 없는 상태(상한)라 만들기 폼은 건너뜀');
          return;
        }
        const unstub = await stubAgentPosts();
        try {
          await create.first().click();
          await until(async () => pathOf(ctx) === '/agents/new' && (await h1Of(ctx)) === '새 에이전트', '"새 에이전트 만들기"가 만들기 화면을 그리지 않는다');
          const csrf = await csrfOf(ctx);
          const form = page.locator('form[action="/agents/new"]');
          // 필수 칸(아이디·이름)이 비면 보내지지 않는다.
          let mark = ctx.reqs.length;
          await form.getByRole('button', { name: '에이전트 만들기' }).click();
          await sleep(700);
          eq(postsTo(ctx, mark, '/agents/new').length, 0, '아이디·이름이 빈 채로 POST가 갔다');
          await form.locator('input[name=id]').fill('e2e-bot');
          await form.locator('input[name=name]').fill('시험 봇');
          await form.locator('select[name=rank]').selectOption('superior');
          await form.locator('input[name=one_line]').fill('시험용 에이전트');
          await form.locator('textarea[name=specialty]').fill('흐름 시험');
          await form.locator('input[type=checkbox][name=tool_memory]').check();
          await form.locator('input[type=checkbox][name=tool_web_search]').check();
          await form.locator('input[name=room_budget_usd]').fill('1.5');
          await form.locator('input[name=run_timeout_secs]').fill('900');
          await form.locator('input[name=daily_budget_usd]').fill('4');
          mark = ctx.reqs.length;
          await form.getByRole('button', { name: '에이전트 만들기' }).click();
          const body = bodyOf(await exactlyOnePost(ctx, mark, '/agents/new'));
          eq(body.get('id'), 'e2e-bot', '보낸 id');
          eq(body.get('name'), '시험 봇', '보낸 name');
          eq(body.get('rank'), 'superior', '보낸 rank');
          eq(body.get('one_line'), '시험용 에이전트', '보낸 one_line');
          eq(body.get('specialty'), '흐름 시험', '보낸 specialty');
          eq(body.get('tool_memory'), 'on', '보낸 tool_memory');
          eq(body.get('tool_web_search'), 'on', '보낸 tool_web_search');
          ok(!body.has('tool_code'), '끈 도구 칸의 tool_code가 본문에 들어 있다');
          eq(body.get('room_budget_usd'), '1.5', '보낸 room_budget_usd');
          eq(body.get('run_timeout_secs'), '900', '보낸 run_timeout_secs');
          eq(body.get('daily_budget_usd'), '4', '보낸 daily_budget_usd');
          for (const name of ['harness', 'model', 'effort', 'isolation', 'memory_mib', 'max_grade', 'data_boundary', 'character', 'weaknesses', 'brief_hints', 'strengths']) {
            ok(body.has(name), '보낸 본문에 ' + name + '이 없다');
          }
          eq(body.get('csrf'), csrf, '보낸 csrf');
          ok((body.get('back') ?? '').startsWith('/agents'), '보낸 back: ' + body.get('back')); // 처리기가 스스로 알맞은 화면으로 돌려보내므로 현재 화면의 길(/agents)이면 된다
          await expectFlash(ctx, { tone: 'ok', text: AGENTS_OK });
          // 하루 예산을 비우면 빈 값으로 간다(끔). 보낸 뒤 화면이 다시 그려져 입력이 처음 값으로 돌아갔으므로 필수 칸을 다시 채운다.
          await form.locator('input[name=id]').fill('e2e-bot');
          await form.locator('input[name=name]').fill('시험 봇');
          await form.locator('input[name=daily_budget_usd]').fill('');
          mark = ctx.reqs.length;
          await form.getByRole('button', { name: '에이전트 만들기' }).click();
          const off = bodyOf(await exactlyOnePost(ctx, mark, '/agents/new'));
          eq(off.get('daily_budget_usd'), '', '비운 daily_budget_usd');
        } finally {
          await unstub();
        }
      });
    });

    await step(ctx, '8w3 에이전트: 세부의 폼 왕복(프로필·소개서·하네스·권한·한도·캐릭터)', { m: false }, async () => {
      await withSet('full', async () => {
        if (!(await agentsServed())) return;
        const base = await firstAgent();
        if (!base) {
          ctx.notes.push('시험 데이터에 에이전트가 없어 건너뜀');
          return;
        }
        const unstub = await stubAgentPosts();
        try {
          await open(ctx, base);
          const csrf = await csrfOf(ctx);
          const detail = await (await ctx.context.request.get(ctx.base + base, { headers: { Accept: 'application/json', 'x-fixture-set': 'full' } })).json();
          const form = (verb) => page.locator('form[action="' + base + '/' + verb + '"]');
          const send = async (verb, button = '저장') => {
            const mark = ctx.reqs.length;
            await form(verb).getByRole('button', { name: button, exact: true }).click();
            const body = bodyOf(await exactlyOnePost(ctx, mark, base + '/' + verb));
            eq(body.get('csrf'), csrf, verb + '의 보낸 csrf');
            ok((body.get('back') ?? '').startsWith('/agents'), verb + '의 보낸 back: ' + body.get('back'));
            await expectFlash(ctx, { tone: 'ok', text: AGENTS_OK });
            return body;
          };
          // 프로필: 이름·서열.
          await form('profile').locator('input[name=name]').fill('고친 이름');
          let body = await send('profile');
          eq(body.get('name'), '고친 이름', '보낸 name');
          ok(body.has('rank'), '프로필 본문에 rank가 없다');
          // 소개서: 다섯 칸이 모두 가고 고친 칸은 새 값이다.
          await form('intro').locator('textarea[name=strengths]').fill('잘하는 것을 고쳤다');
          body = await send('intro');
          eq(body.get('strengths'), '잘하는 것을 고쳤다', '보낸 strengths');
          for (const name of ['one_line', 'specialty', 'weaknesses', 'brief_hints']) ok(body.has(name), '소개서 본문에 ' + name + '이 없다');
          // 하네스: 모델·노력.
          const model = form('harness').locator('select[name=model]');
          const options = await model.locator('option').evaluateAll((els) => els.map((o) => o.value));
          await model.selectOption(options.at(-1));
          body = await send('harness');
          eq(body.get('model'), options.at(-1), '보낸 model');
          ok(body.has('harness') && body.has('effort'), '하네스 본문에 harness·effort가 없다');
          // 권한: 도구 체크 상자를 뒤집으면 켠 것만 간다.
          const memory = form('permissions').locator('input[type=checkbox][name=tool_memory]');
          const was = await memory.isChecked();
          await (was ? memory.uncheck() : memory.check());
          body = await send('permissions');
          eq(body.has('tool_memory'), !was, '뒤집은 tool_memory가 본문에 들어간 것');
          ok(body.has('max_grade') && body.has('data_boundary'), '권한 본문에 max_grade·data_boundary가 없다');
          // 한도: 범위 밖이면 보내지지 않고, 하루 예산은 비우면 빈 값이다.
          const limits = form('limits');
          await limits.locator('input[name=room_budget_usd]').fill('999');
          let mark = ctx.reqs.length;
          await limits.getByRole('button', { name: '저장', exact: true }).click();
          await sleep(700);
          eq(postsTo(ctx, mark, base + '/limits').length, 0, '범위 밖의 예산인데 POST가 갔다');
          await limits.locator('input[name=room_budget_usd]').fill('2.5');
          await limits.locator('input[name=daily_budget_usd]').fill('');
          body = await send('limits');
          eq(body.get('room_budget_usd'), '2.5', '보낸 room_budget_usd');
          eq(body.get('daily_budget_usd'), '', '비운 daily_budget_usd');
          ok(body.has('run_timeout_secs'), '한도 본문에 run_timeout_secs가 없다');
          // 캐릭터: 화면을 연 때의 지문(base)이 함께 간다.
          if (detail.extra.character.error === null) {
            await form('character').locator('textarea[name=content]').fill('# 캐릭터\n\n시험으로 고친 글.');
            await form('character').locator('input[name=note]').fill('흐름 시험');
            body = await send('character');
            eq(body.get('base'), detail.extra.character.fingerprint ?? '', '보낸 base(지문)');
            eq(body.get('content'), '# 캐릭터\n\n시험으로 고친 글.', '보낸 content');
            eq(body.get('note'), '흐름 시험', '보낸 note');
          } else {
            ctx.notes.push('캐릭터 파일을 읽지 못한 에이전트라 캐릭터 폼은 건너뜀');
          }
        } finally {
          await unstub();
        }
      });
    });

    await step(ctx, '8w4 에이전트: 그림 올리기·켜기·끄기·점검·인사·지우기 묻는 창·캐릭터 개정 되돌리기', { m: false }, async () => {
      await withSet('full', async () => {
        if (!(await agentsServed())) return;
        const base = await firstAgent();
        if (!base) {
          ctx.notes.push('시험 데이터에 에이전트가 없어 건너뜀');
          return;
        }
        const unstub = await stubAgentPosts();
        try {
          await open(ctx, base);
          const csrf = await csrfOf(ctx);
          const form = (verb) => page.locator('form[action="' + base + '/' + verb + '"]');
          const dialogOf = (verb) => form(verb).locator('xpath=ancestor::dialog[1]');
          // 그림: multipart로 file과 csrf가 간다.
          let mark = ctx.reqs.length;
          await form('avatar').locator('input[type=file][name=file]').setInputFiles({ name: 'agent.png', mimeType: 'image/png', buffer: makePng(256, 256) });
          await form('avatar').getByRole('button', { name: '올리기', exact: true }).click();
          await exactlyOnePost(ctx, mark, base + '/avatar');
          const sentForm = ctx.forms.at(-1);
          ok(sentForm.url.endsWith(base + '/avatar'), '그림 폼의 주소: ' + sentForm.url);
          const entry = (name) => sentForm.entries.find(([key]) => key === name)?.[1];
          eq(entry('csrf'), csrf, '그림 폼의 csrf');
          eq(entry('file')?.type, 'image/png', '그림 폼의 파일 종류');
          eq(entry('file')?.file, 'agent.png', '그림 폼의 파일 이름');
          await expectFlash(ctx, { tone: 'ok', text: AGENTS_OK });
          // 켜기·끄기·지금 점검: 단추 하나짜리 폼. 있는 것만 본다.
          for (const [verb, label] of [['enable', '켜기'], ['disable', '끄기'], ['check', '지금 점검']]) {
            if ((await form(verb).count()) === 0) continue;
            mark = ctx.reqs.length;
            await form(verb).getByRole('button', { name: label, exact: true }).click();
            const body = bodyOf(await exactlyOnePost(ctx, mark, base + '/' + verb));
            eq(body.get('csrf'), csrf, verb + '의 보낸 csrf');
            await expectFlash(ctx, { tone: 'ok', text: AGENTS_OK });
          }
          // 인사 한 번: 묻는 창이 구독 사용량을 알리고, 확인해야 보낸다.
          if ((await form('greet').count()) > 0) {
            const dialog = dialogOf('greet');
            const opener = dialog.locator('xpath=preceding-sibling::button[1]');
            await show(opener);
            await opener.click();
            await until(() => dialog.evaluate((d) => d.open), '"인사 한 번"을 눌러도 묻는 창이 열리지 않는다');
            ok((await dialog.innerText()).includes('구독 사용량'), '인사 묻는 창에 구독 사용량 안내가 없다');
            mark = ctx.reqs.length;
            await dialog.getByRole('button', { name: '인사하기' }).click();
            const body = bodyOf(await exactlyOnePost(ctx, mark, base + '/greet'));
            eq(body.get('csrf'), csrf, '인사의 보낸 csrf');
            ok(!(await page.locator('dialog[open]').count()), '인사를 보낸 뒤에도 열린 창이 남았다');
          } else {
            ctx.notes.push('인사를 할 수 없는 상태라 인사 묻는 창은 건너뜀');
          }
          // 지우기: 확인 칸에 아이디를 적어야 보낸다.
          if ((await form('delete').count()) > 0) {
            const id = base.split('/').at(-1);
            const dialog = dialogOf('delete');
            const opener = dialog.locator('xpath=preceding-sibling::button[1]');
            await show(opener);
            await opener.click();
            await until(() => dialog.evaluate((d) => d.open), '"지우기"를 눌러도 묻는 창이 열리지 않는다');
            mark = ctx.reqs.length;
            await dialog.getByRole('button', { name: '지우기', exact: true }).click();
            await sleep(700);
            eq(postsTo(ctx, mark, base + '/delete').length, 0, '확인 칸이 빈 채로 POST가 갔다');
            await form('delete').locator('input[name=confirm]').fill(id);
            mark = ctx.reqs.length;
            await dialog.getByRole('button', { name: '지우기', exact: true }).click();
            const body = bodyOf(await exactlyOnePost(ctx, mark, base + '/delete'));
            eq(body.get('confirm'), id, '보낸 confirm');
            eq(body.get('csrf'), csrf, '지우기의 보낸 csrf');
            await expectFlash(ctx, { tone: 'ok', text: AGENTS_OK });
          } else {
            ctx.notes.push('지울 수 없는 상태(맡은 작업이 있음)라 지우기 묻는 창은 건너뜀');
          }
          // 캐릭터 개정: 변경 기록의 첫 줄에서 개정 화면으로, 되돌리기 묻는 창.
          await open(ctx, base);
          const revs = await page.locator('section#agent-character a[href*="/character/"]').evaluateAll((els) => els.map((a) => a.getAttribute('href')));
          if (revs.length === 0) {
            ctx.notes.push('캐릭터 변경 기록이 없어 개정 화면은 건너뜀');
          } else {
            // 지금 내용과 같은 개정에는 되돌리기가 없다. 되돌릴 수 있는 개정이 나올 때까지 훑는다.
            let restored = false;
            for (const href of revs) {
              await open(ctx, href);
              ok((await h1Of(ctx)).startsWith('개정'), href + '의 제목이 개정이 아니다: ' + (await h1Of(ctx)));
              const opener = page.locator('main#main header').getByRole('button', { name: '이 내용으로 되돌리기' });
              if ((await opener.count()) === 0) {
                ok((await page.locator('main#main header').first().innerText()).includes('지금 내용'), href + '에 되돌리기도 "지금 내용" 표지도 없다');
                continue;
              }
              await opener.click();
              const dialog = page.locator('dialog[open]');
              await dialog.waitFor();
              mark = ctx.reqs.length;
              await dialog.getByRole('button', { name: '되돌리기', exact: true }).click();
              const body = bodyOf(await exactlyOnePost(ctx, mark, href + '/restore'));
              eq(body.get('csrf'), csrf, '되돌리기의 보낸 csrf');
              await expectFlash(ctx, { tone: 'ok', text: AGENTS_OK });
              restored = true;
              break;
            }
            if (!restored) ctx.notes.push('되돌릴 수 있는 개정이 없어 되돌리기 묻는 창은 건너뜀');
          }
          // 에이전트 단계들이 콘솔 오류·CSP 위반·다른 출처 요청을 남기지 않았다(전체 진단은 15b가 보지만 --only로 돌릴 때를 위해 여기서도 본다).
          const noisy = ctx.diag.events.filter((e) => e.step.startsWith('8w'));
          ok(noisy.length === 0, '에이전트 단계의 예상 밖 진단 ' + noisy.length + '건: ' + noisy.slice(0, 4).map((e) => e.kind + ': ' + e.text).join(' | '));
        } finally {
          await unstub();
        }
      });
    });

    // ===== 8x. 대화(멀티 에이전트 계획안 4.13, 결정 0077 단계 3) =====
    // 멈추기는 진짜 엔진에 닿지 않게 /rooms 아래 POST의 답을 꾸민다(에이전트 단계와 같은 방법). 방 주소·묻는 글은 서버가 준 것을 읽는다.
    const ROOMS_OK = '시험: 방을 멈췄습니다.';
    await step(ctx, '8x 대화: 메뉴 → 목록 → 세부, 멈추기 묻는 창(꾸민 답), 끝난 방에는 멈추기가 없다', { m: false }, async () => {
      await withSet('full', async () => {
        const listed = await (await ctx.context.request.get(ctx.base + '/rooms', { headers: { Accept: 'application/json', 'x-fixture-set': 'full' } })).json();
        if (listed.page !== 'rooms' || listed.extra.rooms.length === 0) {
          ctx.notes.push('이 서버는 대화 화면이나 방을 싣지 않아 건너뜀');
          return;
        }
        await open(ctx, '/');
        const marker = await setMarker(ctx);
        let mark = ctx.reqs.length;
        await clickNav(ctx, '에이전트');
        await until(async () => pathOf(ctx) === '/agents', '메뉴의 "에이전트"를 눌러도 /agents가 그려지지 않는다');
        await clickTab(ctx, '대화방');
        await until(async () => pathOf(ctx) === '/rooms' && (await tabCurrent(ctx)) === '대화방', '탭 "대화방"을 눌러도 /rooms가 그려지지 않는다');
        await expectCurrent(ctx, '/agents');
        const open1 = listed.extra.rooms.find((r) => r.open);
        const closed = listed.extra.rooms.find((r) => !r.open);
        await page.locator('section#room-list a[href="' + open1.href + '"]').click();
        await until(() => pathOf(ctx) === open1.href, '방 줄을 눌러도 세부로 가지 않는다(주소 ' + pathOf(ctx) + ')');
        await settled(ctx);
        await expectCurrent(ctx, '/agents'); // 대화방 세부도 주 메뉴는 카테고리(에이전트)다(결정 0083)
        await expectNoDocumentLoad(ctx, mark, marker, '대화 메뉴·방 줄');
        const detail = await (await ctx.context.request.get(ctx.base + open1.href, { headers: { Accept: 'application/json', 'x-fixture-set': 'full' } })).json();
        const stopUrl = detail.extra.actions.stop_url;
        const handler = async (route) => {
          if (route.request().method() !== 'POST') return route.continue();
          const here = new URL(page.url());
          return route.fulfill({
            status: 200,
            contentType: 'application/json',
            body: JSON.stringify({ redirect: here.pathname + here.search, flash: { tone: 'ok', text: ROOMS_OK } }),
          });
        };
        const matcher = (url) => url.pathname.startsWith('/rooms/');
        await page.route(matcher, handler);
        try {
          const csrf = await csrfOf(ctx);
          const form = page.locator('form[action="' + stopUrl + '"]');
          eq(await form.count(), 1, '열린 방의 멈추기 폼 수');
          const dialog = form.locator('xpath=ancestor::dialog[1]');
          const opener = dialog.locator('xpath=preceding-sibling::button[1]');
          await show(opener);
          await opener.click();
          await until(() => dialog.evaluate((d) => d.open), '"멈추기"를 눌러도 묻는 창이 열리지 않는다');
          ok((await dialog.innerText()).includes(detail.extra.actions.stop_question), '묻는 창에 데몬의 묻는 글이 없다');
          mark = ctx.reqs.length;
          await dialog.getByRole('button', { name: '멈추기', exact: true }).click();
          const body = bodyOf(await exactlyOnePost(ctx, mark, stopUrl));
          eq(body.get('csrf'), csrf, '멈추기의 보낸 csrf');
          ok(!(await page.locator('dialog[open]').count()), '멈추기를 보낸 뒤에도 열린 창이 남았다');
          await expectFlash(ctx, { tone: 'ok', text: ROOMS_OK });
          if (closed) {
            await open(ctx, closed.href);
            eq(await page.locator('main#main form[action$="/stop"]').count(), 0, '끝난 방에 멈추기 폼이 있다');
          }
          const noisy = ctx.diag.events.filter((e) => e.step.startsWith('8x'));
          ok(noisy.length === 0, '대화 단계의 예상 밖 진단 ' + noisy.length + '건: ' + noisy.slice(0, 4).map((e) => e.kind + ': ' + e.text).join(' | '));
        } finally {
          await page.unroute(matcher, handler).catch(() => {});
        }
      });
    });

    // ===== 9. GET 찾기 폼 =====
    await step(ctx, '8p 묻기: 카드 예산 저장 → 새로 열어 보기 → 되돌리기(/autonomy/asks/budget), 기다리는 묻기의 단추는 데몬 자료와 같다', {}, async () => {
      await withSet('live', async () => {
        const asksOf = async () => (await liveGet('/autonomy')).extra.asks;
        let original = null;
        try {
          const before = await asksOf();
          original = { per_run: String(before.form.per_run), per_day: String(before.form.per_day) };
          await open(ctx, '/autonomy');
          const csrf = await csrfOf(ctx);
          const own = page.locator('section#asks');
          // 기다리는 묻기는 자율 › 개요의 묻기 구역, 카드 예산 폼은 자율 › 설정의 묻기 카드 예산 구역에 있다(결정 0083).
          const setting = page.locator('section#asks-settings');
          const form = setting.locator('form[action="/autonomy/asks/budget"]');
          await show(own);
          // 머리말은 데몬의 오늘 글이고, 기다리는 묻기마다 [이번만]·[안 됨](와 always인 줄의 셋째 단추)이 있다.
          ok((await own.innerText()).includes(before.today_label), '머리말에 오늘 올린 카드 수 글이 없다');
          eq(await own.locator('form[action$="/once"]').count(), before.pending.length, '[이번만] 폼 수');
          eq(await own.locator('form[action$="/deny"]').count(), before.pending.length, '[안 됨] 폼 수');
          eq(await own.locator('form[action$="/always"]').count(), before.pending.filter((r) => r.always).length, '셋째 단추 폼 수');
          eq(await own.locator('form[action*="/asks/refusals/"]').count(), before.refusals.filter((r) => r.can_clear).length, '[지우기] 폼 수');
          // 처음 값이 폼에 채워져 있다.
          eq(await own.locator('form[action="/autonomy/asks/budget"]').count(), 0, '개요의 묻기 구역에는 예산 폼이 없다');
          await open(ctx, '/autonomy/settings');
          eq(await form.locator('input[name=per_run]').inputValue(), original.per_run, '처음 per_run 칸');
          eq(await form.locator('input[name=per_day]').inputValue(), original.per_day, '처음 per_day 칸');
          // 두 칸을 모두 다른 값으로 바꾼다(범위 안: 실행 1~20, 하루 1~50).
          const run = String(Number(original.per_run) === 7 ? 8 : 7);
          const day = String(Number(original.per_day) === 12 ? 13 : 12);
          await show(form);
          await form.locator('input[name=per_run]').fill(run);
          await form.locator('input[name=per_day]').fill(day);
          let mark = ctx.reqs.length;
          await form.getByRole('button', { name: '저장' }).click();
          let post = bodyOf(await exactlyOnePost(ctx, mark, '/autonomy/asks/budget'));
          eq(post.get('per_run'), run, '보낸 per_run');
          eq(post.get('per_day'), day, '보낸 per_day');
          eq(post.get('csrf'), csrf, '보낸 csrf');
          eq(post.get('back'), '/autonomy/settings', '보낸 back(지금 탭)');
          await expectFlash(ctx, { tone: 'ok', text: `카드 예산을 실행 하나에 ${run}장, 하루 ${day}장으로 정했습니다.` });
          // 저장소에 적혔다: 데몬이 새 값을 내고, 문서를 새로 열어도 폼이 새 값이다.
          const saved = await asksOf();
          eq(String(saved.form.per_run), run, '저장소의 per_run');
          eq(String(saved.form.per_day), day, '저장소의 per_day');
          await open(ctx, '/autonomy/settings');
          await show(form);
          eq(await form.locator('input[name=per_run]').inputValue(), run, '새로 연 뒤 per_run 칸');
          eq(await form.locator('input[name=per_day]').inputValue(), day, '새로 연 뒤 per_day 칸');
          ok((await setting.innerText()).includes(saved.today_label), '새로 연 뒤 머리말의 오늘 글이 데몬 글과 다르다');
          // 원래 값으로 돌려 놓는다.
          await form.locator('input[name=per_run]').fill(original.per_run);
          await form.locator('input[name=per_day]').fill(original.per_day);
          mark = ctx.reqs.length;
          await form.getByRole('button', { name: '저장' }).click();
          post = bodyOf(await exactlyOnePost(ctx, mark, '/autonomy/asks/budget'));
          eq(post.get('per_run'), original.per_run, '되돌리며 보낸 per_run');
          eq(post.get('per_day'), original.per_day, '되돌리며 보낸 per_day');
          await open(ctx, '/autonomy/settings');
          await show(form);
          eq(await form.locator('input[name=per_run]').inputValue(), original.per_run, '되돌린 뒤 per_run 칸');
          eq(await form.locator('input[name=per_day]').inputValue(), original.per_day, '되돌린 뒤 per_day 칸');
        } finally {
          // 중간에 실패해도 원래 값으로 돌려 놓는다. 거절된 저장도 리다이렉트로 답하므로 저장소를 다시 읽어 확인한다.
          if (original) {
            await livePost('/autonomy/asks/budget', original).catch(() => {});
            const now = await asksOf().catch(() => null);
            if (!now || String(now.form.per_run) !== original.per_run || String(now.form.per_day) !== original.per_day) fail('카드 예산을 원래대로 돌리지 못했다');
          }
        }
      });
    });

    // ===== 8s. 맡은 구역과 자동 좁히기(결정 0078 A4): 덮어쓰기·점검·그만 맡기기·만들기·좁히기 폼이 맞는 값을 보낸다 =====
    await step(ctx, '8s 맡은 구역: 덮어쓰기 저장·[지금 점검]·[그만 맡기기](묻는 창)·구역 맡기기·자동 좁히기가 맞는 주소와 값으로 간다(/autonomy/zones…, /autonomy/narrow)', {}, async () => {
      // 시험 데이터 서버의 저장소에는 화면 자료의 구역이 없을 수 있어 처리기의 답(안내 글)은 보지 않는다. 폼이 보내는 값만 본다.
      await withSet('healthy', async () => {
        const response = await ctx.context.request.get(`${ctx.base}/autonomy`, { headers: { Accept: 'application/json' } });
        ok(response.ok(), `자율 화면 데이터를 못 받았다(HTTP ${response.status()})`);
        const x = (await response.json()).extra;
        const zone = x.zones.items.find((z) => z.override_form.length > 0);
        ok(zone, '시험 데이터에 덮어쓰기를 고칠 수 있는 구역이 있어야 한다');
        await open(ctx, '/autonomy/zones');
        const csrf = await csrfOf(ctx);
        const own = page.locator('section#zones');
        await show(own);
        ok((await own.innerText()).includes(zone.title), '구역 이름이 보이지 않는다');
        // 덮어쓰기: 첫 항목을 다른 선택지로 바꿔 보낸다. 나머지 항목은 지금 값 그대로 함께 간다.
        const row = zone.override_form[0];
        const next = row.choices.find((c) => !c.selected);
        ok(next, '덮어쓰기 항목에 고를 다른 선택지가 있어야 한다');
        await show(own.locator('summary', { hasText: '덮어쓰기 고치기' }));
        await own.locator('summary', { hasText: '덮어쓰기 고치기' }).first().click();
        const form = own.locator(`form[action="/autonomy/zones/${zone.id}/overrides"]`);
        await show(form);
        await form.locator(`select[name="${row.item}"]`).selectOption(next.id);
        let mark = ctx.reqs.length;
        await form.getByRole('button', { name: '덮어쓰기 저장' }).click();
        let body = bodyOf(await exactlyOnePost(ctx, mark, `/autonomy/zones/${zone.id}/overrides`));
        eq(body.get(row.item), next.id, '보낸 덮어쓰기 값');
        for (const other of zone.override_form.slice(1)) eq(body.get(other.item), other.choices.find((c) => c.selected)?.id ?? '', `함께 보낸 ${other.item}`);
        eq(body.get('csrf'), csrf, '보낸 csrf');
        // [지금 점검]·[그만 맡기기]: 묻는 창의 문구는 데몬 글이고, 창 안의 단추가 보낸다.
        for (const [verb, label, confirm, question] of [
          ['review', '지금 점검', '점검', zone.review_question],
          ['close', '그만 맡기기', '그만 맡기기', zone.close_question],
        ]) {
          await open(ctx, '/autonomy/zones');
          const send = page.locator(`form[action="/autonomy/zones/${zone.id}/${verb}"]`);
          eq(await send.count(), 1, `[${label}] 폼 수`);
          const dialog = send.locator('xpath=ancestor::dialog[1]');
          await show(dialog.locator('xpath=preceding-sibling::button[1]'));
          await page.locator('section#zones').getByRole('button', { name: label, exact: true }).first().click();
          await dialog.waitFor({ state: 'visible' });
          ok((await dialog.innerText()).includes(question), `[${label}] 묻는 창의 문구가 데몬 글과 다르다`);
          mark = ctx.reqs.length;
          await dialog.getByRole('button', { name: confirm, exact: true }).click();
          body = bodyOf(await exactlyOnePost(ctx, mark, `/autonomy/zones/${zone.id}/${verb}`));
          eq(body.get('csrf'), csrf, `[${label}]가 보낸 csrf`);
        }
        // 구역 맡기기: 이름·목적·관심사·점검 주기.
        await open(ctx, '/autonomy/zones');
        const create = page.locator('form[action="/autonomy/zones"]');
        await show(create);
        eq(await create.locator('input[name=review_every_hours]').inputValue(), String(x.zones.create.review_default), '점검 주기 칸의 기본값');
        await create.locator('input[name=title]').fill('qz 시험 구역');
        await create.locator('input[name=purpose]').fill('qz 목적');
        await create.locator('textarea[name=interests]').fill('qz 하나\nqz 둘');
        mark = ctx.reqs.length;
        await create.getByRole('button', { name: '구역 맡기기' }).click();
        body = bodyOf(await exactlyOnePost(ctx, mark, '/autonomy/zones'));
        eq([body.get('title'), body.get('purpose'), body.get('interests').replace(/\r/g, ''), body.get('review_every_hours'), body.get('csrf')].join('|'), `qz 시험 구역|qz 목적|qz 하나\nqz 둘|${x.zones.create.review_default}|${csrf}`, '구역 맡기기가 보낸 값');
        // 자동 좁히기: 지금 값이 채워져 있고 그대로 보낸다.
        await open(ctx, '/safety/frame');
        const narrow = page.locator('form[action="/autonomy/narrow"]');
        await show(narrow);
        mark = ctx.reqs.length;
        await narrow.getByRole('button', { name: '저장' }).click();
        body = bodyOf(await exactlyOnePost(ctx, mark, '/autonomy/narrow'));
        eq([body.get('on'), body.get('undos'), body.get('days'), body.get('csrf')].join('|'), `${x.narrow.on ? '1' : '0'}|${x.narrow.undos}|${x.narrow.days}|${csrf}`, '자동 좁히기가 보낸 값');
      });
    });

    await step(ctx, '8t 꿈의 내일 준비·꿈 끝의 압축 스위치 저장(/dreams/settings) → 새로 열어 보기 → 되돌리기, 생각의 문지기 줄은 그 줄의 라벨 글을 쓴다(/thinking/{id}/label)', {}, async () => {
      // (가) 꿈 설정: 숨은 칸 tomorrow_stage·compact_stage와 함께 체크 칸 tomorrow·compact(켜면 on)가 간다. 숨은 칸이 있을 때만 오지 않은 칸을 끈 것으로 읽는다.
      await withSet('live', async () => {
        const settingsOf = async () => (await liveGet('/dreams')).extra;
        const formOf = (x) => ({
          ...(x.enabled ? { enabled: '1' } : {}),
          ...(x.cleanup ? { cleanup: '1' } : {}),
          ...(x.reflect ? { reflect: '1' } : {}),
          ...(x.consolidate ? { consolidate: '1' } : {}),
          model_stages: '1',
          evaluate_stage: '1',
          ...(x.evaluate ? { evaluate: 'on' } : {}),
          tomorrow_stage: '1',
          ...(x.tomorrow ? { tomorrow: 'on' } : {}),
          compact_stage: '1',
          ...(x.compact ? { compact: 'on' } : {}),
          night_usd: String(x.night_usd),
          max_ops: String(x.max_ops),
          model: x.model,
          keep_revisions: String(x.keep_revisions),
          ...Object.fromEntries(x.kept.map((k) => [k.name, String(k.days)])),
        });
        let original = null;
        try {
          const before = await settingsOf();
          original = formOf(before);
          ok(typeof before.tomorrow === 'boolean' && typeof before.compact === 'boolean', '꿈 자료에 tomorrow·compact 칸이 없다');
          // 꿈 설정은 자율 › 설정 탭에 있다(결정 0083).
          await open(ctx, '/autonomy/settings');
          const csrf = await csrfOf(ctx);
          const form = page.locator('section#dream-settings form[action="/dreams/settings"]');
          await show(form);
          // 처음 값이 폼에 채워져 있고, 숨은 칸은 각각 하나다.
          for (const name of ['tomorrow_stage', 'compact_stage']) {
            eq(JSON.stringify(await form.locator(`input[name=${name}]`).evaluateAll((l) => l.map((i) => i.type + ':' + i.value))), JSON.stringify(['hidden:1']), `숨은 칸 ${name}`);
          }
          eq(await form.locator('input[name=tomorrow]').isChecked(), before.tomorrow, '처음 tomorrow 칸');
          eq(await form.locator('input[name=compact]').isChecked(), before.compact, '처음 compact 칸');
          // 두 스위치를 모두 뒤집어 저장한다.
          await form.locator('input[name=tomorrow]').setChecked(!before.tomorrow);
          await form.locator('input[name=compact]').setChecked(!before.compact);
          let mark = ctx.reqs.length;
          await form.getByRole('button', { name: '저장' }).click();
          let post = bodyOf(await exactlyOnePost(ctx, mark, '/dreams/settings'));
          eq(post.get('tomorrow_stage'), '1', '보낸 tomorrow_stage');
          eq(post.get('compact_stage'), '1', '보낸 compact_stage');
          eq(post.get('tomorrow'), before.tomorrow ? null : 'on', '보낸 tomorrow(꺼진 칸은 오지 않는다)');
          eq(post.get('compact'), before.compact ? null : 'on', '보낸 compact(꺼진 칸은 오지 않는다)');
          eq(post.get('csrf'), csrf, '보낸 csrf');
          eq(post.get('back'), '/autonomy/settings', '보낸 back(지금 탭)');
          await expectFlash(ctx, { tone: 'ok', text: '꿈 설정을 저장했습니다. 다음 밤부터 적용됩니다.' });
          // 저장소에 적혔다: 둘만 바뀌고 다른 스위치는 그대로, 문서를 새로 열어도 폼이 새 값이다.
          const saved = await settingsOf();
          eq(saved.tomorrow, !before.tomorrow, '저장소의 tomorrow');
          eq(saved.compact, !before.compact, '저장소의 compact');
          eq(saved.evaluate, before.evaluate, '저장소의 evaluate(건드리지 않은 스위치)');
          eq(saved.reflect, before.reflect, '저장소의 reflect(건드리지 않은 스위치)');
          await open(ctx, '/autonomy/settings');
          await show(form);
          eq(await form.locator('input[name=tomorrow]').isChecked(), !before.tomorrow, '새로 연 뒤 tomorrow 칸');
          eq(await form.locator('input[name=compact]').isChecked(), !before.compact, '새로 연 뒤 compact 칸');
          // 원래 값으로 돌려 놓는다.
          await form.locator('input[name=tomorrow]').setChecked(before.tomorrow);
          await form.locator('input[name=compact]').setChecked(before.compact);
          mark = ctx.reqs.length;
          await form.getByRole('button', { name: '저장' }).click();
          post = bodyOf(await exactlyOnePost(ctx, mark, '/dreams/settings'));
          eq(post.get('tomorrow'), before.tomorrow ? 'on' : null, '되돌리며 보낸 tomorrow');
          eq(post.get('compact'), before.compact ? 'on' : null, '되돌리며 보낸 compact');
          await expectFlash(ctx, { tone: 'ok', text: '꿈 설정을 저장했습니다. 다음 밤부터 적용됩니다.' });
          eq(JSON.stringify(formOf(await settingsOf())), JSON.stringify(original), '되돌린 뒤의 저장소');
          await open(ctx, '/autonomy/settings');
          await show(form);
          eq(await form.locator('input[name=tomorrow]').isChecked(), before.tomorrow, '되돌린 뒤 tomorrow 칸');
          eq(await form.locator('input[name=compact]').isChecked(), before.compact, '되돌린 뒤 compact 칸');
        } finally {
          // 중간에 실패해도 원래 값으로 돌려 놓는다. 거절된 저장도 리다이렉트로 답하므로 저장소를 다시 읽어 확인한다.
          if (original) {
            await livePost('/dreams/settings', original).catch(() => {});
            const now = await settingsOf().catch(() => null);
            if (!now || JSON.stringify(formOf(now)) !== JSON.stringify(original)) fail('꿈 설정을 원래대로 돌리지 못했다');
          }
        }
      });
      // (나) 생각: 줄마다 데몬이 준 라벨 글(문지기 줄은 "깨웠어야 했다 / 깨울 일이 아니었다 / 괜찮다")이 단추 글이고, 키는 같다.
      // 시험 서버의 저장소는 비어 있어 이 생각이 없다: 처리기는 오류 안내로 답한다(왕복은 맞다). 쓰기는 일어나지 않는다.
      await withSet('full', async () => {
        const response = await ctx.context.request.get(`${ctx.base}/thinking`, { headers: { Accept: 'application/json', 'x-fixture-set': 'full' } });
        ok(response.ok(), `생각 화면 데이터를 못 받았다(HTTP ${response.status()})`);
        const x = (await response.json()).extra;
        const gate = x.thoughts.find((t) => t.mode === 'gate');
        const other = x.thoughts.find((t) => t.mode !== 'gate');
        ok(gate && other, '시험 데이터에 문지기 줄과 다른 줄이 모두 있어야 한다');
        await open(ctx, '/thinking');
        const csrf = await csrfOf(ctx);
        const row = (t) => page.locator(`section#thinking-log li[id="thought-${t.id}"]`);
        const labelsOf = async (t) => row(t).locator(`form[action="/thinking/${t.id}/label"] button`).allTextContents();
        eq(JSON.stringify((await labelsOf(gate)).slice(0, 3).map((s) => s.trim())), JSON.stringify(gate.labels.map((l) => l.label)), '문지기 줄의 라벨 단추 글');
        eq(JSON.stringify(gate.labels.map((l) => l.label)), JSON.stringify(['깨웠어야 했다', '깨울 일이 아니었다', '괜찮다']), '데몬이 문지기 줄에 준 글');
        eq(JSON.stringify((await labelsOf(other)).slice(0, 3).map((s) => s.trim())), JSON.stringify(x.labels.map((l) => l.label)), '다른 줄의 라벨 단추 글');
        // 첫 단추: 글이 달라도 키는 should_say로 간다.
        const form = row(gate).locator(`form[action="/thinking/${gate.id}/label"]`).first();
        await show(form);
        const mark = ctx.reqs.length;
        await form.getByRole('button', { name: gate.labels[0].label, exact: true }).click();
        const body = bodyOf(await exactlyOnePost(ctx, mark, `/thinking/${gate.id}/label`));
        eq(body.get('label'), 'should_say', '보낸 label(키)');
        eq(body.get('csrf'), csrf, '보낸 csrf');
        await expectFlash(ctx, { tone: 'bad', text: '없는 생각입니다.' });
      });
    });

    // ===== 8v. 넘겨받기(결정 0080 C4): 누르기 방식 고르기·끌기 대기·저장된 값 넣기·연장·순서 남기기 =====
    // 시험 서버는 같은 화면 자료(handover/active: 누르기, handover/auto: 끌기를 시작한 뒤)를 줄 뿐이라 보내는 값과 자리만 본다.
    await step(ctx, '8v 넘겨받기: 방식 고르기·끌기 표지와 [그만두기]·값 넣기·[연장]·레시피 남기기가 맞는 값을 보낸다(/browser/handover/…)', {}, async () => {
      const jsonOf = async (path) => {
        const response = await ctx.context.request.get(`${ctx.base}${path}`, { headers: { Accept: 'application/json' } });
        ok(response.ok(), `${path} 화면 데이터를 못 받았다(HTTP ${response.status()})`);
        return (await response.json()).extra;
      };
      const activeUrl = '/browser/handover?tab=qz-tab-one';
      const autoUrl = '/browser/handover?tab=qz-tab-one&auto=1';
      const active = await jsonOf(activeUrl);
      const auto = await jsonOf(autoUrl);
      ok(active.drag === null && active.fill?.buttons?.length >= 3 && active.record.choices.length >= 2, '시험 데이터(active)에 값 넣기 단추 셋과 레시피 계정 선택지가 있어야 한다');
      ok(auto.drag && auto.mode === 'drag' && auto.record.on && !auto.extend.can, '시험 데이터(auto)는 끌기를 시작한 뒤, 레시피를 남기는 중, 연장할 수 없는 상태여야 한다');
      const csrf = await csrfOf(ctx);
      const act = '/browser/handover/act';
      // 눌러서 한 번 보내고 값을 돌려준다. 보낸 뒤에는 시험 서버가 어느 주소로 돌려보내도 다시 연다.
      const send = async (locator, path, what) => {
        await show(locator);
        const mark = ctx.reqs.length;
        await locator.click();
        return bodyOf(await exactlyOnePost(ctx, mark, path, what));
      };

      // --- 누르기를 고른 화면 ---
      await open(ctx, activeUrl);
      const modes = page.locator('nav[aria-label="누르기 방식"] a');
      eq(await modes.count(), active.modes.length, '누르기 방식 링크 수');
      for (const [i, m] of active.modes.entries()) {
        eq(await modes.nth(i).innerText(), m.label, `누르기 방식 ${i + 1}번 이름`);
        eq(await modes.nth(i).getAttribute('href'), `/browser/handover?tab=qz-tab-one&mode=${m.key}`, `${m.label} 링크 주소`);
        eq(await modes.nth(i).getAttribute('aria-current'), m.selected ? 'page' : null, `${m.label}의 aria-current`);
      }
      ok((await page.locator('main#main').innerText()).includes(active.mode_hint), '고른 방식의 안내 글이 보이지 않는다');
      // 방식 링크는 문서를 다시 받지 않고 주소만 옮긴다.
      let marker = await setMarker(ctx);
      let mark = ctx.reqs.length;
      await modes.nth(3).click();
      await until(() => pathOf(ctx).includes('mode=drag'), '끌기 링크를 눌러도 주소가 바뀌지 않는다');
      await settled(ctx);
      await expectNoDocumentLoad(ctx, mark, marker, '방식 링크');

      await open(ctx, activeUrl);
      for (const [key, label] of [['left', '←'], ['right', '→'], ['home', 'Home'], ['end', 'End']]) {
        const body = await send(page.getByRole('button', { name: label, exact: true }), act, `${label} 키`);
        eq([body.get('kind'), body.get('key'), body.get('tab'), body.get('csrf')].join('|'), `key|${key}|qz-tab-one|${csrf}`, `${label} 키로 보낸 값`);
        await open(ctx, activeUrl);
      }
      for (const b of active.fill.buttons) {
        const body = await send(page.getByRole('button', { name: b.label, exact: true }), act, b.label);
        eq([body.get('kind'), body.get('fill'), body.get('tab'), body.get('csrf')].join('|'), `fill|${b.kind}|qz-tab-one|${csrf}`, `${b.label}로 보낸 값`);
        ok(![...body.keys()].some((k) => ['at.x', 'at.y', 'text', 'password', 'username', 'code'].includes(k)), `${b.label}가 좌표나 값을 보냈다: ${[...body.keys()]}`);
        await open(ctx, activeUrl);
      }
      ok((await page.locator('main#main').innerText()).includes(active.fill.note), '값 넣기 안내 글이 보이지 않는다');
      {
        const body = await send(page.getByRole('button', { name: active.extend.label, exact: true }), '/browser/handover/extend', '[연장]');
        eq(body.get('csrf'), csrf, '[연장]으로 보낸 csrf');
        await open(ctx, activeUrl);
      }
      {
        const form = page.locator('form[action="/browser/handover/record"]');
        eq(await form.count(), 1, '레시피 켜기 폼 수');
        const second = active.record.choices[1].id;
        await form.locator('select[name=account]').selectOption(second);
        const body = await send(form.getByRole('button', { name: '켜기', exact: true }), '/browser/handover/record', '레시피 [켜기]');
        eq([body.get('account'), body.get('on'), body.get('tab'), body.get('csrf')].join('|'), `${second}|1|qz-tab-one|${csrf}`, '레시피 켜기로 보낸 값');
      }

      // --- 끌기를 시작한 뒤(시작점을 이미 눌렀다) ---
      await open(ctx, autoUrl);
      eq(await page.locator('nav[aria-label="누르기 방식"] a[aria-current="page"]').innerText(), '끌기', '고른 방식');
      for (const m of auto.modes) eq(await page.locator(`nav[aria-label="누르기 방식"] a:has-text("${m.label}")`).first().getAttribute('href'), `/browser/handover?tab=qz-tab-one&mode=${m.key}&auto=1`, `${m.label} 링크는 자동 새로 고침을 이어 간다`);
      ok((await page.locator('[role=status]').filter({ hasText: auto.drag.hint }).count()) >= 1, '끝점을 누르라는 안내가 보이지 않는다');
      eq(await page.getByRole('button', { name: active.extend.label, exact: true }).count(), 0, '연장할 수 없는데 [연장]이 있다');
      ok((await page.locator('main#main').innerText()).includes(auto.extend.note), '연장 안내 글이 보이지 않는다');
      eq(await page.getByRole('button', { name: '아이디 넣기', exact: true }).count(), 1, '아이디 넣기 단추 수');
      eq(await page.getByRole('button', { name: '인증 코드 넣기', exact: true }).count(), 0, '데몬이 주지 않은 인증 코드 넣기가 보인다');
      // 시작점 표지는 그림 위의 그 자리(원래 좌표 → 보이는 크기)에 놓인다.
      const image = page.locator('form[action="/browser/handover/act"] input[type=image][name=at]');
      const pin = page.locator('.pin');
      await pin.waitFor({ state: 'attached' });
      eq(await pin.getAttribute('aria-hidden'), 'true', '시작점 표지의 aria-hidden');
      await show(image);
      const spot = await page.evaluate(() => {
        const r = document.querySelector('input[type=image][name=at]').getBoundingClientRect();
        const p = document.querySelector('.pin').getBoundingClientRect();
        return { left: r.left, top: r.top, width: r.width, height: r.height, px: p.left + p.width / 2, py: p.top + p.height / 2 };
      });
      near(spot.px - spot.left, (spot.width * auto.drag.x) / 1365, 3, '시작점 표지의 가로 자리(그림 폭 비례)');
      near(spot.py - spot.top, (spot.height * auto.drag.y) / 800, 3, '시작점 표지의 세로 자리(그림 높이 비례)');
      {
        const body = await send(page.getByRole('button', { name: '그만두기', exact: true }), act, '[그만두기]');
        eq([body.get('kind'), body.get('tab'), body.get('mode'), body.get('csrf')].join('|'), `drag_cancel|qz-tab-one|drag|${csrf}`, '[그만두기]로 보낸 값');
        await open(ctx, autoUrl);
      }
      {
        // 끝점 누르기: kind=drag와 좌표, 돌아올 화면이 같은 방식을 잇도록 mode.
        await show(image);
        const box = await image.boundingBox();
        const x = Math.round(box.x + box.width * 0.6);
        const y = Math.round(box.y + box.height * 0.5);
        mark = ctx.reqs.length;
        if (ctx.vp.mobile) await page.touchscreen.tap(x, y);
        else await page.mouse.click(x, y);
        const body = bodyOf(await exactlyOnePost(ctx, mark, act, '끝점 누르기'));
        eq([body.get('kind'), body.get('mode'), body.get('tab')].join('|'), 'drag|drag|qz-tab-one', '끌기 누르기로 보낸 kind|mode|tab');
        near(Number(body.get('at.x')), 1365 * 0.6, 3 + Math.ceil(1365 / box.width), '끝점 at.x');
        near(Number(body.get('at.y')), 800 * 0.5, 3 + Math.ceil(1365 / box.width), '끝점 at.y');
        await open(ctx, autoUrl);
      }
      {
        // 레시피를 남기는 중: 계정과 적은 내용이 보이고 [끄기]는 on 없이 계정만 보낸다.
        const text = await page.locator('section#handover-record').innerText();
        for (const note of [auto.record.account_name, ...auto.record.notes]) ok(text.includes(note), `레시피 구역에 "${note}"가 없다`);
        eq(await page.locator('form[action="/browser/handover/record"] select').count(), 0, '켜져 있는데 계정 고르기가 있다');
        const body = await send(page.getByRole('button', { name: '끄기', exact: true }), '/browser/handover/record', '레시피 [끄기]');
        eq([body.get('account'), body.has('on'), body.get('tab'), body.get('csrf')].join('|'), `${auto.record.account}|false|qz-tab-one|${csrf}`, '레시피 끄기로 보낸 값');
      }
    });

    await step(ctx, '9 찾기 폼(GET, /memory?q=)', { m: false }, async () => {
      await open(ctx, '/memory');
      const marker = await setMarker(ctx);
      const search = page.locator('form[role=search]');
      const mark = ctx.reqs.length;
      await search.locator('input[name=q]').fill('qz');
      await search.locator('input[name=q]').press('Enter');
      await until(() => pathOf(ctx) === '/memory?q=qz', `찾기 뒤 주소가 /memory?q=qz가 아니다(${pathOf(ctx)})`);
      await page.getByText('개 찾음').waitFor();
      ok(await page.getByRole('link', { name: '검색 지우기' }).isVisible(), '"검색 지우기" 링크가 없다');
      eq(await page.locator('form[role=search] input[name=q]').inputValue(), 'qz', '찾는 말 칸');
      const posts = ctx.reqs.slice(mark).filter((r) => r.method !== 'GET');
      eq(posts.length, 0, `찾기가 GET 밖의 요청을 보냈다 ${JSON.stringify(posts.map((p) => `${p.method} ${p.path}`))}`);
      await expectNoDocumentLoad(ctx, mark, marker, '찾기');
    });

    // ===== 10. 저장하지 않은 변경 지킴 =====
    await step(ctx, '10 저장하지 않은 변경(메뉴 이동)', { m: false }, async () => {
      await open(ctx, '/safety/limits');
      const input = page.locator('form[action="/autonomy/limits"] input[name=daily]');
      await input.fill('9');
      const mark = ctx.reqs.length;
      const stay = expectDialog(ctx, 'dismiss');
      await page.locator('nav[aria-label="주 메뉴"]').getByRole('link', { name: /^할 일/ }).click();
      await until(() => stay.seen, '변경이 있는데 떠날 때 묻는 창(confirm)이 뜨지 않는다');
      eq(stay.seen.type, 'confirm', '묻는 창의 종류');
      ok(stay.seen.message.includes('저장하지 않은 변경'), `묻는 창의 글: ${stay.seen.message}`);
      await sleep(400);
      eq(pathOf(ctx), '/safety/limits', '취소했는데 주소가 바뀌었다');
      eq(await input.inputValue(), '9', '취소했는데 친 값이 사라졌다');
      eq(ctx.reqs.slice(mark).filter((r) => r.path === '/work').length, 0, '취소했는데 /work를 물었다');
      const leave = expectDialog(ctx, 'accept');
      await page.locator('nav[aria-label="주 메뉴"]').getByRole('link', { name: /^할 일/ }).click();
      await until(() => pathOf(ctx) === '/work', '확인했는데 /work로 가지 않는다');
      ok(leave.seen, '두 번째에는 묻는 창이 뜨지 않았다');
      await settled(ctx);
      eq(await h1Of(ctx), '목표·작업', '확인한 뒤 제목');
    });
    await step(ctx, '10b 저장하지 않은 변경(뒤로 가기)', { m: false }, async () => {
      await open(ctx, '/');
      await page.locator('nav[aria-label="주 메뉴"]').getByRole('link', { name: /^안전/ }).click();
      await until(() => pathOf(ctx) === '/safety', '안전으로 가지 않는다');
      await settled(ctx);
      await clickTab(ctx, '한도');
      await until(() => pathOf(ctx) === '/safety/limits', '탭 "한도"로 가지 않는다');
      await settled(ctx);
      const input = page.locator('form[action="/autonomy/limits"] input[name=daily]');
      await input.fill('8');
      const stay = expectDialog(ctx, 'dismiss');
      await page.goBack();
      await until(() => stay.seen, '변경이 있는데 뒤로 갈 때 묻는 창이 뜨지 않는다');
      await sleep(400);
      eq(pathOf(ctx), '/safety/limits', '취소했는데 주소가 /safety/limits가 아니다');
      eq(await input.inputValue(), '8', '취소했는데 친 값이 사라졌다');
      const leave = expectDialog(ctx, 'accept');
      await page.goBack();
      // 뒤로 가기는 주소가 먼저 바뀌고 popstate에서 묻는다: 창이 뜬 것부터 확인한다.
      await until(() => leave.seen, '두 번째 뒤로 가기에는 묻는 창이 뜨지 않았다');
      await until(async () => pathOf(ctx) === '/safety' && (await tabCurrent(ctx)) === '권한 모드', `확인했는데 이전 탭으로 가지 않는다(${pathOf(ctx)})`);
    });

    // ===== 11. 원격 화면 누르기 [m] =====
    await step(ctx, '11 원격 화면 누르기(좌표)', {}, async () => {
      await open(ctx, '/browser/handover?tab=qz-tab-one');
      const csrf = await csrfOf(ctx);
      const image = page.locator('form[action="/browser/handover/act"] input[type=image][name=at]');
      await image.waitFor();
      // 그림이 다 그려져 폭에 맞게 줄었을 때까지(높이 = 폭 x 800/1365).
      const rectOf = () => image.evaluate((el) => {
        const r = el.getBoundingClientRect();
        return { left: r.left, top: r.top, width: r.width, height: r.height };
      });
      await until(async () => {
        const r = await rectOf();
        return r.width > 0 && Math.abs(r.height - (r.width * 800) / 1365) < 2;
      }, '원격 화면 그림이 가로세로 비율대로 그려지지 않는다');
      // 그림의 원래 크기(시험 서버가 주는 1365x800).
      const natural = await page.evaluate((src) => new Promise((done) => {
        const probe = new Image();
        probe.onload = () => done({ w: probe.naturalWidth, h: probe.naturalHeight });
        probe.onerror = () => done(null);
        probe.src = src;
      }), await image.evaluate((el) => el.src));
      eq(JSON.stringify(natural), JSON.stringify({ w: 1365, h: 800 }), '시험 서버가 주는 그림의 원래 크기');
      const clickAt = async (fx, fy, name) => {
        await show(image);
        await until(async () => (await rectOf()).width > 0, '그림 자리를 잴 수 없다');
        const r = await rectOf();
        // 정수 좌표를 눌러, 반올림이 기대값을 흔들지 않게 한다.
        const x = Math.round(r.left + r.width * fx);
        const y = Math.round(r.top + r.height * fy);
        const hit = await page.evaluate(([px, py]) => {
          const el = document.elementFromPoint(px, py);
          return el ? `${el.tagName.toLowerCase()}${el.getAttribute('type') ? `[type=${el.getAttribute('type')}]` : ''}` : null;
        }, [x, y]);
        eq(hit, 'input[type=image]', `${name}: 누를 자리에 있는 요소(다른 것이 가리고 있다)`);
        const scale = natural.w / r.width;
        const expectX = ((x - r.left) * natural.w) / r.width;
        const expectY = ((y - r.top) * natural.h) / r.height;
        const mark = ctx.reqs.length;
        if (ctx.vp.mobile) await page.touchscreen.tap(x, y);
        else await page.mouse.click(x, y);
        const post = await exactlyOnePost(ctx, mark, '/browser/handover/act', `${name}: /browser/handover/act`);
        const body = bodyOf(post);
        eq(body.get('tab'), 'qz-tab-one', `${name}: tab`);
        eq(body.get('kind'), 'click', `${name}: kind`);
        eq(body.get('csrf'), csrf, `${name}: csrf`);
        const sentX = Number(body.get('at.x'));
        const sentY = Number(body.get('at.y'));
        ok(Number.isFinite(sentX) && Number.isFinite(sentY), `${name}: at.x/at.y가 숫자가 아니다(${body.get('at.x')}, ${body.get('at.y')})`);
        near(sentX, expectX, 2, `${name}: at.x(원래 그림 좌표, 화면 ${x - r.left}px, 배율 ${scale.toFixed(2)})`);
        near(sentY, expectY, 2, `${name}: at.y(원래 그림 좌표, 화면 ${y - r.top}px)`);
        // 눈으로 가늠하는 값(전체의 fx·fy)과도 맞는지: 정수 반올림이 배율만큼 흔들 수 있어 그만큼 더 허용한다.
        near(sentX, natural.w * fx, 2 + Math.ceil(scale / 2), `${name}: at.x가 그림 가로의 ${fx * 100}% 근처`);
        near(sentY, natural.h * fy, 2 + Math.ceil(scale / 2), `${name}: at.y가 그림 세로의 ${fy * 100}% 근처`);
        return { sentX, sentY, scale, width: r.width };
      };
      const first = await clickAt(0.25, 0.5, '25%·50%');
      ctx.notes.push(`그림 ${first.width.toFixed(0)}px로 표시(배율 ${first.scale.toFixed(2)}), 보낸 좌표 ${first.sentX},${first.sentY}`);
      // 눌러서 화면이 다시 그려진 뒤(처리기는 안내 없이 되돌아온다) 다른 자리도 본다.
      await settled(ctx);
      await until(async () => {
        const r = await rectOf();
        return r.width > 0 && Math.abs(r.height - (r.width * 800) / 1365) < 2;
      }, '두 번째 누르기 전에 그림이 다시 그려지지 않는다');
      await clickAt(0.8, 0.2, '80%·20%');
    });

    await step(ctx, '11b 키보드로 원격 화면을 눌러도 (0,0)을 누르지 않는다', { m: false }, async () => {
      await open(ctx, '/browser/handover?tab=qz-tab-one');
      const image = page.locator('form[action="/browser/handover/act"] input[type=image][name=at]');
      await image.waitFor();
      await sleep(500);
      await image.focus();
      const mark = ctx.reqs.length;
      await page.keyboard.press('Enter');
      await sleep(1200);
      const posts = postsTo(ctx, mark, '/browser/handover/act').map(bodyOf);
      const corner = posts.filter((b) => b.get('kind') === 'click' && b.get('at.x') === '0' && b.get('at.y') === '0');
      eq(corner.length, 0, '키보드로 원격 화면 단추를 활성화했더니 원격 화면의 왼쪽 위 모서리(0,0)를 눌렀다');
    });

    // ===== 12. 자동 새로고침 =====
    await step(ctx, '12 자동 새로고침(3초마다)', { m: false }, async () => {
      // 시험 서버의 화면 데이터는 늘 같은 시각(snapshot.now)을 준다. 진짜 서버는 물을 때마다 새 시각이므로(그림 주소의 v= 값이
      // 거기서 온다), 그 점만 답에서 바꿔 준다. 그렇지 않으면 그림 주소가 안 바뀌어 새 그림을 받을 일이 없다.
      let bump = 0;
      const handler = async (route) => {
        const request = route.request();
        if (!(request.headers().accept ?? '').includes('application/json')) return route.continue();
        const response = await route.fetch();
        const body = await response.json();
        bump++;
        body.snapshot.now = new Date(Date.parse(body.snapshot.now) + bump * 1000).toISOString();
        return route.fulfill({ response, json: body });
      };
      const matcher = (url) => url.pathname === '/browser/handover';
      await page.route(matcher, handler);
      try {
        await open(ctx, '/browser/handover?tab=qz-tab-one&auto=1');
        await page.locator('form[action="/browser/handover/act"] input[type=image]').waitFor();
        await sleep(300);
        const mark = ctx.reqs.length;
        const jsonGets = () => ctx.reqs.slice(mark).filter((r) => r.method === 'GET' && r.path === '/browser/handover' && r.accept.includes('application/json'));
        const frames = () => ctx.reqs.slice(mark).filter((r) => r.path.startsWith('/browser/handover/frame/'));
        const src0 = await page.locator('form[action="/browser/handover/act"] input[type=image]').getAttribute('src');
        await sleep(7000);
        ok(jsonGets().length >= 2, `7초 동안 화면 데이터를 다시 물은 횟수가 ${jsonGets().length}번이다(3초마다면 2번 이상)`);
        const src1 = await page.locator('form[action="/browser/handover/act"] input[type=image]').getAttribute('src');
        ok(src0 !== src1, `그림 주소가 바뀌지 않았다(${src0})`);
        ok(frames().length >= 1, '새 그림을 다시 받지 않았다');
        // 떠나면 멈춘다.
        await page.locator('nav[aria-label="주 메뉴"]').getByRole('link', { name: /^홈/ }).click();
        await until(() => pathOf(ctx) === '/', '홈으로 가지 않는다');
        await settled(ctx);
        await sleep(600);
        const leftAt = ctx.reqs.length;
        await sleep(4000);
        const later = ctx.reqs.slice(leftAt).filter((r) => r.path === '/browser/handover' || r.path.startsWith('/browser/handover/frame/'));
        eq(later.length, 0, `떠난 뒤에도 원격 화면을 계속 물었다 ${JSON.stringify(later.map((r) => r.path + r.search))}`);
      } finally {
        await page.unroute(matcher, handler);
      }
    });

    // ===== 12b. 두 단 배치: 접힌 것을 펼쳐도 구역이 옆 단으로 옮겨 가지 않는다 =====
    // 높이 맞추기를 브라우저에만 맡기면 내용이 늘 때마다 단을 다시 나눠, 쓰던 구역이 옆으로 튄다(Columns가 못 박는다).
    await step(ctx, '12b 접힌 것을 펼쳐도 구역이 옆 단으로 옮겨 가지 않는다', { m: false }, async () => {
      for (const url of ['/connections', '/connections/google', '/work/settings', '/work', '/browser', '/character', '/expressions', '/system/session']) {
        await open(ctx, url);
        const moved = await page.evaluate(async () => {
          const frame = () => new Promise((done) => requestAnimationFrame(() => done()));
          const lefts = () =>
            Object.fromEntries(
              [...document.querySelectorAll('.columns > section')].map((s) => [s.id, Math.round(s.getBoundingClientRect().left)]),
            );
          const before = lefts();
          const out = [];
          for (const details of document.querySelectorAll('.columns details')) {
            details.open = true;
            await frame();
            const now = lefts();
            const changed = Object.keys(before).filter((id) => before[id] !== now[id]);
            if (changed.length > 0) out.push(`"${(details.querySelector('summary')?.textContent ?? '').trim()}"을 펼치자 ${changed.join(', ')} 구역이 옮겨 갔다`);
            details.open = false;
            await frame();
          }
          return out;
        });
        ok(moved.length === 0, `${url}: ${moved.join(' / ')}`);
      }
    });

    // ===== 13. 화면 판(테마) 바꾸기 =====
    await step(ctx, '13 화면 판 바꾸기(테마)', { m: false }, async () => {
      await open(ctx, '/');
      const button = () => page.getByRole('button', { name: /^화면:/ });
      const read = () =>
        page.evaluate(() => ({
          theme: document.documentElement.dataset.theme ?? null,
          background: getComputedStyle(document.body).backgroundColor,
          stored: (() => {
            try {
              return localStorage.getItem('lucia-admin-theme');
            } catch {
              return 'x';
            }
          })(),
        }));
      const label = async () => (await button().innerText()).trim();
      eq(await label(), '화면: 기기 설정', '처음 단추 글');
      const system = await read();
      eq(system.theme, null, '처음 data-theme');
      await button().click();
      await until(async () => (await read()).theme === 'light', '첫 클릭 뒤 data-theme이 light가 아니다');
      eq(await label(), '화면: 밝게', '둘째 단추 글');
      const light = await read();
      await button().click();
      await until(async () => (await read()).theme === 'dark', '둘째 클릭 뒤 data-theme이 dark가 아니다');
      eq(await label(), '화면: 어둡게', '셋째 단추 글');
      const dark = await read();
      ok(dark.background !== light.background, `어두운 판과 밝은 판의 배경색이 같다(${dark.background})`);
      eq(light.background, system.background, '기기 설정(밝은 기기)과 밝은 판의 배경색');
      eq(dark.stored, 'dark', '고른 판이 저장되지 않았다');
      // 새로 고쳐도 유지.
      await page.reload();
      await settled(ctx);
      const after = await read();
      eq(after.theme, 'dark', '새로 고친 뒤 data-theme');
      eq(after.background, dark.background, '새로 고친 뒤 배경색');
      eq(await label(), '화면: 어둡게', '새로 고친 뒤 단추 글');
      await button().click();
      await until(async () => (await read()).theme === null, '셋째 클릭 뒤 data-theme이 지워지지 않는다');
      eq(await label(), '화면: 기기 설정', '한 바퀴 돈 단추 글');
      eq((await read()).stored, null, '기기 설정으로 돌아갔는데 저장값이 남았다');
    });

    // ===== 15a. 응답 머리 =====
    await step(ctx, '15a 보안 머리(틀과 JSON 화면)', { m: false }, async () => {
      const check = (what, response) => {
        const h = response.headers();
        const csp = h['content-security-policy'] ?? '';
        ok(csp.includes("script-src 'self'"), `${what}: Content-Security-Policy에 script-src 'self'가 없다(${csp.slice(0, 80)})`);
        eq(h['x-frame-options'], 'DENY', `${what}: X-Frame-Options`);
        eq(h['x-content-type-options'], 'nosniff', `${what}: X-Content-Type-Options`);
      };
      const shell = await ctx.context.request.get(`${ctx.base}/`, { headers: { Accept: 'text/html' } });
      ok((shell.headers()['content-type'] ?? '').includes('text/html'), '틀의 Content-Type이 html이 아니다');
      check('틀(/)', shell);
      const html = await shell.text();
      ok(!/<script(?![^>]*\bsrc=)[^>]*>/.test(html), '틀에 인라인 스크립트가 있다');
      const json = await ctx.context.request.get(`${ctx.base}/automation`, { headers: { Accept: 'application/json' } });
      ok((json.headers()['content-type'] ?? '').includes('application/json'), 'JSON 화면의 Content-Type');
      check('JSON 화면(/automation)', json);
    });

    // ===== 16. 오류 경계 =====
    await step(ctx, '16 오류 경계(화면 하나가 깨져도 틀은 남는다)', { m: false, expect: { console: /./ } }, async (allowance) => {
      // /system의 화면 데이터에서 점검 목록(snapshot.checks)을 비운다: 화면(개요 탭의 점검 구역)이 그 값을 읽다 던진다. 틀이 쓰는 값(overall·notices·categories·page)은 그대로다.
      const handler = async (route) => {
        const request = route.request();
        if (!(request.headers().accept ?? '').includes('application/json')) return route.continue();
        const response = await route.fetch();
        const body = await response.json();
        body.snapshot.checks = null;
        return route.fulfill({ response, json: body });
      };
      const matcher = (url) => url.pathname === '/system';
      await page.route(matcher, handler);
      try {
        await open(ctx, '/');
        const marker = await setMarker(ctx);
        const mark = ctx.reqs.length;
        await page.locator('nav[aria-label="주 메뉴"]').getByRole('link', { name: /^시스템/ }).click();
        await page.getByText('이 화면을 그리지 못했습니다.').waitFor();
        ok(await page.getByRole('alert').filter({ hasText: '이 화면을 그리지 못했습니다.' }).isVisible(), '오류 안내가 role=alert가 아니다');
        ok(await page.locator('nav[aria-label="주 메뉴"]').isVisible(), '화면이 깨졌는데 메뉴가 사라졌다');
        ok(await page.getByRole('button', { name: '로그아웃' }).isVisible(), '화면이 깨졌는데 로그아웃 단추가 사라졌다');
        ok(allowance.seen >= 1, '오류 경계가 콘솔에 오류를 남기지 않았다(기대한 console.error가 없다)');
        // 다른 화면으로 갈 수 있다.
        await page.locator('nav[aria-label="주 메뉴"]').getByRole('link', { name: /^할 일/ }).click();
        await until(async () => pathOf(ctx) === '/work' && (await h1Of(ctx)) === '목표·작업', '깨진 화면에서 다른 화면(할 일)으로 가지지 않는다');
        eq(await page.getByText('이 화면을 그리지 못했습니다.').count(), 0, '다른 화면으로 갔는데 오류 안내가 남았다');
        await expectNoDocumentLoad(ctx, mark, marker, '오류 경계 시험의 이동');
        // 다시 깨진 화면으로 가서, 서버가 고쳐진 뒤 "다시 불러오기"로 복구된다.
        await page.locator('nav[aria-label="주 메뉴"]').getByRole('link', { name: /^시스템/ }).click();
        await page.getByText('이 화면을 그리지 못했습니다.').waitFor();
        await page.unroute(matcher, handler);
        await page.getByRole('button', { name: '다시 불러오기' }).click();
        await until(async () => pathOf(ctx) === '/system' && (await page.getByText('이 화면을 그리지 못했습니다.').count()) === 0 && (await h1Of(ctx)) === '시스템', '"다시 불러오기"가 화면을 되살리지 못한다');
      } finally {
        await page.unroute(matcher, handler).catch(() => {});
      }
    });

    // ===== 14. 로그아웃 =====
    await step(ctx, '14 로그아웃', { m: false }, async () => {
      await open(ctx, '/');
      const marker = await setMarker(ctx);
      const mark = ctx.reqs.length;
      await page.getByRole('button', { name: '로그아웃' }).click();
      const post = await exactlyOnePost(ctx, mark, '/logout');
      ok(bodyOf(post).has('csrf'), '로그아웃 POST에 csrf가 없다');
      await page.waitForURL(`${ctx.base}/login`);
      await page.getByLabel('관리 비밀번호').waitFor();
      await expectNoDocumentLoad(ctx, mark, marker, '로그아웃');
      ok(!(await ctx.context.cookies()).some((c) => c.name === 'lucia_admin'), '로그아웃했는데 세션 쿠키가 남았다');
      const gone = await ctx.context.request.get(`${ctx.base}/`, { headers: { Accept: 'application/json' } });
      eq(gone.status(), 401, '로그아웃 뒤 JSON GET /의 상태');
      eq((await gone.json()).redirect, '/login', '로그아웃 뒤 JSON 답의 redirect');
      const csrfless = await ctx.context.request.post(`${ctx.base}/run/precheck`, { form: { csrf: 'x' }, headers: { Accept: 'application/json' }, maxRedirects: 0 });
      ok(csrfless.status() === 401 || csrfless.status() === 200, `로그아웃 뒤 쓰기 요청이 예상 밖 상태 ${csrfless.status()}`);
      eq((await csrfless.json()).redirect, '/login', '로그아웃 뒤 쓰기 요청의 redirect');
    });

    // ===== 15b. 전체 진단 =====
    await step(ctx, '15b 콘솔·CSP·다른 출처(맥락 전체)', {}, async () => {
      const bad = ctx.diag.events;
      ok(bad.length === 0, `예상 밖 진단 ${bad.length}건: ${bad.slice(0, 6).map((e) => `[${e.step}] ${e.kind}: ${e.text}`).join(' | ')}`);
    });
  } finally {
    await ctx.context.close();
  }
}

try {
  for (const key of opts.viewports) await runViewport(VIEWPORTS[key]);
} finally {
  await browser.close();
}

const failed = results.filter((r) => !r.ok);
console.log(`\n흐름 ${results.length}건 중 실패 ${failed.length}건, ${((Date.now() - startedAt) / 1000).toFixed(1)}초`);
for (const r of failed) console.log(`  실패: ${r.label} — ${r.problem}`);
process.exit(failed.length > 0 ? 1 : 0);
