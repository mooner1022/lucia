// 자율 화면(결정 0078): 틀(사람 없는 실행이 묻지 않고 해도 되는 것), 자율 장부, 그리고 그것을 고치는 폼
// (틀의 묶음·항목, 자율 멈춤, 하루 자율 예산, 장부 되돌리기), 의제(Lucia가 뒤에서 챙기기로 한 일의 목록과 넣기·순서·닫기·지우기),
// 스스로 만든 작업(Lucia가 조용히 돌리는 작업: 도는 것과 [멈추기], 최근 끝난 것, 한도),
// 숙고(Lucia가 스스로 깨어 생각하는 턴: 켜짐·꺼짐, 오늘의 숫자, 기다리는 깨움, 최근 턴과 평가 단추, 설정 폼, 지금 한 번 깨우기),
// 묻기(A3: 사람 없는 실행이 카드로 묻는 것. 오늘 올린 수, 기다리는 묻기와 [이번만]·[앞으로]·[안 됨], 거절한 것과 [지우기], 카드 예산 폼).
// 개편 전 화면에 없던 기능이라 기능 보존 기준 목록(parity_baseline.txt)에는 없다. 새 기능의 보존은 여기서 지킨다.
import { afterEach, describe, expect, it } from 'vitest';
import type { PageData } from '../src/lib/types';
import type { ExtraAutonomyAutonomy } from '../src/lib/types.gen';
// 화면 부품의 내용을 보므로 탭으로 나누지 않고 통째로 그린다(결정 0083). 메뉴·탭은 renderTab으로 본다.
import { clear, page, render as renderTab, renderWhole as render } from './helpers';

afterEach(clear);

const extraOf = (data: PageData) => data.extra as ExtraAutonomyAutonomy;

function section(body: HTMLElement, id: string): HTMLElement {
  const found = body.querySelector<HTMLElement>(`section#${id}`);
  expect(found, id).not.toBeNull();
  return found!;
}

const rowsOf = (el: HTMLElement) => [...el.querySelectorAll('tbody tr')];

const squash = (s: string | null | undefined) => (s ?? '').replace(/\s+/g, ' ').trim();

/** 폼 하나가 보내는 이름과 값(csrf·back은 뺀다). */
function sent(form: Element): Record<string, string> {
  const out: Record<string, string> = {};
  for (const el of form.querySelectorAll<HTMLInputElement | HTMLSelectElement>('input, select')) {
    const name = el.getAttribute('name');
    if (!name || name === 'csrf' || name === 'back') continue;
    out[name] = el.value;
  }
  return out;
}

/** 이 주소로 가는 폼 전부. */
const formsTo = (root: ParentNode, action: string) => [...root.querySelectorAll(`form[action="${action}"]`)];
describe('자율 화면: 메뉴와 틀', () => {
  it('메뉴의 Lucia 묶음에 있고 지금 화면으로 표시된다', () => {
    // 결정 0083: 주 메뉴의 "자율" 카테고리가 켜지고(그 아래 "개요"가 지금 화면), 개요의 제목은 카테고리 이름이다.
    const p = page('healthy', '/autonomy');
    const body = renderTab(p.data, p.url);
    const link = [...body.querySelectorAll<HTMLAnchorElement>('nav[aria-label="주 메뉴"] a[href="/autonomy"]')].find((a) => a.textContent?.includes('자율'));
    expect(link).toBeDefined();
    expect(link!.getAttribute('aria-current')).toBe('true');
    expect(body.querySelector('h1')?.textContent).toContain('자율');
    const tab = body.querySelector('nav[aria-label="자율의 화면"] a[aria-current="page"]');
    expect(tab?.getAttribute('href')).toBe('/autonomy');
  });

  it('틀의 항목마다 영역·동작·지금 수준·지금 하는 방식·균형 기본값·가장 넓은 수준·성질을 보인다', () => {
    const p = page('healthy', '/autonomy');
    const x = extraOf(p.data);
    const bounds = section(render(p.data, p.url), 'bounds');
    expect(bounds.textContent).toContain(`묶음: ${x.preset}`);
    const rows = rowsOf(bounds);
    expect(rows.length).toBe(x.bounds.length);
    x.bounds.forEach((b, i) => {
      const text = rows[i].textContent ?? '';
      for (const v of [b.area, b.action, b.level, b.now, b.balanced, b.widest, b.nature]) expect(text, b.id).toContain(v);
    });
    // 표본에 수준을 고르는 항목과 다른 설정이 정하는 항목이 모두 있다(위 검사가 헛돌지 않게).
    expect(x.bounds.some((b) => b.elsewhere)).toBe(true);
    expect(x.bounds.some((b) => !b.elsewhere)).toBe(true);
    // 고치는 폼은 아래 "자율 화면: 고치기"에서 본다.
  });

  it('수준의 뜻과 틀로도 열 수 없는 것을 모두 적는다', () => {
    const p = page('healthy', '/autonomy');
    const x = extraOf(p.data);
    const bounds = section(render(p.data, p.url), 'bounds');
    for (const [label, about] of x.levels) {
      expect(bounds.textContent).toContain(label);
      expect(bounds.textContent).toContain(about);
    }
    expect((x.fixed ?? []).length).toBeGreaterThan(0);
    for (const f of x.fixed ?? []) expect(bounds.textContent).toContain(f);
  });

  it('항목마다 쓰는 도구와 틀이 다루지 않는 쓰기 도구를 적는다', () => {
    const p = page('healthy', '/autonomy');
    const x = extraOf(p.data);
    const bounds = section(render(p.data, p.url), 'bounds');
    expect(x.tools.length).toBeGreaterThan(0);
    expect(x.outside.length).toBeGreaterThan(0);
    for (const [what, names] of x.tools) {
      expect(bounds.textContent).toContain(what);
      expect(bounds.textContent).toContain(names);
    }
    for (const [name, nature, who] of x.outside) {
      const li = [...bounds.querySelectorAll('li')].find((el) => el.querySelector('code')?.textContent === name);
      expect(li, name).toBeDefined();
      expect(li!.textContent).toContain(nature);
      expect(li!.textContent).toContain(who);
    }
  });

  it('엄격 모드와 깨진 설정은 알림으로 보인다', () => {
    const p = page('healthy', '/autonomy');
    const calm = section(render(p.data, p.url), 'bounds');
    expect(calm.textContent).not.toContain('틀 설정을 읽지 못했습니다');
    expect(calm.textContent).not.toContain('권한 모드가 엄격이라');
    clear();
    const data = structuredClone(p.data) as PageData;
    const x = extraOf(data);
    x.broken = true;
    x.strict = true;
    x.bounds[0].lowered = true;
    const bounds = section(render(data, p.url), 'bounds');
    expect(bounds.textContent).toContain('틀 설정을 읽지 못했습니다');
    expect(bounds.textContent).toContain('권한 모드가 엄격이라');
    expect(rowsOf(bounds)[0].textContent).toContain('엄격 모드로 내려감');
    expect(bounds.querySelector('a[href="/safety"]')).not.toBeNull();
  });
});

describe('자율 화면: 자율 장부', () => {
  it('줄마다 때·한 일·무엇·계기·수준을 보이고, 되돌린 줄과 되돌릴 수 있는 줄을 가른다', () => {
    const p = page('healthy', '/autonomy');
    const x = extraOf(p.data);
    const ledger = section(render(p.data, p.url), 'ledger');
    const rows = rowsOf(ledger);
    expect(rows.length).toBe(x.ledger.length);
    x.ledger.forEach((a, i) => {
      const text = rows[i].textContent ?? '';
      for (const v of [a.at, a.summary, a.what, a.cause, a.level]) expect(text, String(a.id)).toContain(v);
      // 되돌릴 수 있는 줄에만 [되돌리기] 폼이 있다(글 "되돌릴 수 있음"은 이 단추로 바뀌었다).
      expect(rows[i].querySelector('form') !== null, String(a.id)).toBe(a.undoable);
      if (a.undone) expect(text).toContain(a.undone_note);
    });
    expect(x.ledger.some((a) => a.undone)).toBe(true);
    expect(x.ledger.some((a) => a.undoable)).toBe(true);
    expect(x.ledger.some((a) => !a.undone && !a.undoable)).toBe(true);
  });

  it('항목별 건수를 한 수와 되돌린 수로 보인다', () => {
    const p = page('healthy', '/autonomy');
    const x = extraOf(p.data);
    const counts = section(render(p.data, p.url), 'counts');
    expect(counts.textContent).toContain(`최근 ${x.count_days}일`);
    const rows = rowsOf(counts);
    expect(rows.length).toBe(x.counts.length);
    x.counts.forEach((c, i) => {
      const cells = [...rows[i].querySelectorAll('td, th')].map((td) => td.textContent?.trim());
      expect(cells.join(' ')).toContain(c.what);
      expect(cells).toContain(String(c.done));
      expect(cells).toContain(String(c.undone));
    });
  });

  it('막 설치한 상태에서는 장부와 건수가 비어 있다고 알린다', () => {
    const p = page('fresh', '/autonomy');
    const body = render(p.data, p.url);
    expect(section(body, 'ledger').textContent).toContain('아직 사람 없이 한 쓰기가 없습니다.');
    expect(section(body, 'counts').textContent).toContain('이 기간에 사람 없이 한 쓰기가 없습니다.');
    expect(rowsOf(section(body, 'bounds')).length).toBe(extraOf(p.data).bounds.length);
  });
});

describe('자율 화면: 바깥 글', () => {
  it('장부의 글은 글로만 넣는다', () => {
    const p = page('healthy', '/autonomy');
    const data = structuredClone(p.data) as PageData;
    const x = extraOf(data);
    x.ledger[0].summary = '<img src=x data-bait="1"> 기억 고침';
    x.ledger[0].cause = '<b data-bait="2">브리핑</b>';
    const body = render(data, p.url);
    expect(body.querySelector('[data-bait]')).toBeNull();
    expect(section(body, 'ledger').textContent).toContain('<img src=x data-bait="1"> 기억 고침');
  });
});

describe('자율 화면: 고치기', () => {
  it('묶음 고르기 폼은 preset 하나를 보내고, 고른 묶음이 표시된다', () => {
    for (const [set, id] of [['healthy', 'balanced'], ['full', 'current']] as const) {
      const p = page(set, '/autonomy');
      const x = extraOf(p.data);
      const bounds = section(render(p.data, p.url), 'bounds');
      const forms = formsTo(bounds, '/autonomy/preset');
      expect(forms.length, set).toBe(1);
      expect(sent(forms[0]), set).toEqual({ preset: id });
      const options = [...forms[0].querySelectorAll('option')].map((o) => [o.value, squash(o.textContent)]);
      expect(options, set).toEqual(x.presets.map((q) => [q.id, q.label]));
      expect(squash(forms[0].textContent)).toContain('묶음을 고르면 따로 고친 수준은 그 묶음의 값으로 돌아갑니다.');
      // 데몬이 고른 것으로 표시한 묶음과 헤더의 묶음 이름이 같다.
      expect(x.presets.find((q) => q.selected)?.id).toBe(id);
      expect(bounds.textContent).toContain(`묶음: ${x.preset}`);
    }
  });

  it('수준을 고르는 항목마다 폼이 있고(item·level), 다른 설정이 정하는 항목에는 없다', () => {
    const p = page('healthy', '/autonomy');
    const x = extraOf(p.data);
    const bounds = section(render(p.data, p.url), 'bounds');
    const rows = rowsOf(bounds);
    expect(rows.length).toBe(x.bounds.length);
    x.bounds.forEach((b, i) => {
      const forms = formsTo(rows[i], '/autonomy/bounds');
      if (b.choices.length === 0) {
        expect(forms.length, b.id).toBe(0);
        expect(b.elsewhere, b.id).toBe(true);
        return;
      }
      expect(forms.length, b.id).toBe(1);
      const chosen = b.choices.find((c) => c.selected)!;
      expect(sent(forms[0]), b.id).toEqual({ item: b.id, level: chosen.id });
      const options = [...forms[0].querySelectorAll('option')].map((o) => [o.value, squash(o.textContent)]);
      expect(options, b.id).toEqual(b.choices.map((c) => [c.id, c.label]));
      // 이름표는 데몬이 준 "영역 동작"이다(눈에는 보이지 않는다).
      const select = forms[0].querySelector('select')!;
      expect(squash(forms[0].querySelector(`label[for="${select.id}"]`)?.textContent), b.id).toBe(b.label);
      expect(squash(forms[0].querySelector('button')?.textContent)).toBe('저장');
    });
    expect(x.bounds.some((b) => b.elsewhere)).toBe(true);
    // 가장 넓은 수준까지만 고를 수 있다: 막음·묻기·하고 알림·조용히가 항목마다 다르게 나온다.
    expect(new Set(x.bounds.map((b) => b.choices.length)).size).toBeGreaterThan(1);
  });

  it('틀과 상관없이 하는 정해진 일은 그것이 있는 항목에만 작은 글로 적는다', () => {
    const p = page('healthy', '/autonomy');
    const x = extraOf(p.data);
    const rows = rowsOf(section(render(p.data, p.url), 'bounds'));
    expect(x.bounds.some((b) => b.always)).toBe(true);
    expect(x.bounds.some((b) => !b.always)).toBe(true);
    x.bounds.forEach((b, i) => {
      const text = squash(rows[i].textContent);
      if (b.always) expect(text, b.id).toContain(`틀과 상관없이 하는 일: ${b.always}`);
      else expect(text, b.id).not.toContain('틀과 상관없이 하는 일');
    });
  });

  it('틀 설정이 깨졌으면 항목 폼을 두지 않고 묶음을 다시 고르게 한다', () => {
    const p = page('healthy', '/autonomy');
    const data = structuredClone(p.data) as PageData;
    const x = extraOf(data);
    x.broken = true;
    x.presets.forEach((q) => (q.selected = false));
    const bounds = section(render(data, p.url), 'bounds');
    expect(formsTo(bounds, '/autonomy/bounds').length).toBe(0);
    expect(bounds.textContent).toContain('아래에서 묶음을 다시 고르면 항목마다 고칠 수 있습니다.');
    const form = formsTo(bounds, '/autonomy/preset')[0];
    const first = form.querySelector('option')!;
    // 고른 묶음이 없으면 고르라는 빈 칸이 먼저 서고, 그대로는 보낼 수 없다(필수).
    expect(first.value).toBe('');
    expect(first.disabled).toBe(true);
    expect(form.querySelector('select')!.required).toBe(true);
  });

  it('자율이 켜져 있으면 [자율 멈춤]이, 멈춰 있으면 안내와 [다시 켜기]가 있다', () => {
    const on = page('healthy', '/autonomy');
    expect(extraOf(on.data).paused).toBe(false);
    const calm = section(render(on.data, on.url), 'pause');
    const stop = formsTo(calm, '/autonomy/pause');
    expect(stop.map(sent)).toEqual([{ on: '1' }]);
    expect(squash(stop[0].textContent)).toBe('자율 멈춤');
    expect(calm.textContent).not.toContain('자율이 멈춰 있습니다');
    clear();

    const off = page('full', '/autonomy');
    expect(extraOf(off.data).paused).toBe(true);
    const held = section(render(off.data, off.url), 'pause');
    expect(held.textContent).toContain('자율이 멈춰 있습니다');
    const text = squash(held.textContent);
    for (const part of ['스스로 시작하는 일과 그 실행의 쓰기를 하지 않습니다', '자율로 둔 애드온 도구는 카드로 돌아갑니다']) {
      expect(text).toContain(part);
    }
    const resume = formsTo(held, '/autonomy/pause');
    expect(resume.map(sent)).toEqual([{ on: '0' }]);
    expect(squash(resume[0].textContent)).toBe('다시 켜기');
  });

  it('하루 자율 예산: 쓴 것과 상한을 보이고, 폼은 daily_usd를 지금 상한으로 채워 보낸다', () => {
    const p = page('healthy', '/autonomy');
    const x = extraOf(p.data);
    const budget = section(render(p.data, p.url), 'budget');
    expect(budget.textContent).toContain(`${x.budget.spent} / ${x.budget.cap}`);
    expect(budget.textContent).not.toContain('오늘 예산을 다 썼습니다');
    // 고치는 칸은 자율 › 설정 탭의 구역(결정 0083).
    expect(formsTo(budget, '/autonomy/budget').length).toBe(0);
    const forms = formsTo(section(document.body, 'budget-settings'), '/autonomy/budget');
    expect(forms.map(sent)).toEqual([{ daily_usd: x.budget.cap_value }]);
    expect(forms[0].querySelector('input[name="daily_usd"]')?.getAttribute('inputmode')).toBe('decimal');
    expect(squash(forms[0].textContent)).toContain(`0이면 상한 없음, 비우면 기본값(${x.budget.default})입니다.`);
    clear();

    // 예산을 다 쓴 묶음(full)에서는 알림이 선다. 폼은 그대로 있다.
    const spent = page('full', '/autonomy');
    expect(extraOf(spent.data).budget.left).toBe(false);
    const empty = section(render(spent.data, spent.url), 'budget');
    expect(empty.textContent).toContain('오늘 예산을 다 썼습니다');
    expect(formsTo(section(document.body, 'budget-settings'), '/autonomy/budget').length).toBe(1);
  });

  it('장부는 되돌릴 수 있는 줄에만 [되돌리기]를 두고 그 줄의 번호로 보낸다', () => {
    const p = page('healthy', '/autonomy');
    const x = extraOf(p.data);
    const ledger = section(render(p.data, p.url), 'ledger');
    const undoable = x.ledger.filter((a) => a.undoable);
    expect(undoable.length).toBeGreaterThan(0);
    for (const a of undoable) {
      const forms = formsTo(ledger, `/autonomy/ledger/${a.id}/undo`);
      expect(forms.length, String(a.id)).toBe(1);
      expect(squash(forms[0].textContent)).toBe('되돌리기');
    }
    // 폼의 수는 되돌릴 수 있는 줄의 수와 같다(이미 되돌린 줄과 자료 없는 줄에는 없다).
    expect(ledger.querySelectorAll('tbody form').length).toBe(undoable.length);
  });

  it('쓰기 주소 스물네 곳이 모두 화면의 폼으로 닿는다', () => {
    const reached = new Set<string>();
    for (const set of ['healthy', 'full']) {
      const p = page(set, '/autonomy');
      const body = render(p.data, p.url);
      for (const form of body.querySelectorAll('main form')) {
        const action = form.getAttribute('action') ?? '';
        reached.add(
          action
            .replace(/\/ledger\/\d+\/undo$/, '/ledger/{id}/undo')
            .replace(/\/asks\/refusals\/\d+\/clear$/, '/asks/refusals/{id}/clear')
            .replace(/\/asks\/(?!budget$|refusals\/)[^/]+\/(once|always|deny)$/, '/asks/{id}/$1')
            .replace(/\/agenda\/[^/]+\/(done|drop|move|delete)$/, '/agenda/{id}/$1')
            .replace(/\/tasks\/[^/]+\/stop$/, '/tasks/{id}/stop')
            .replace(/\/ponder\/\d+\/label$/, '/ponder/{turn}/label')
            .replace(/\/zones\/[^/]+\/(overrides|close|review)$/, '/zones/{id}/$1'),
        );
      }
      clear();
    }
    expect([...reached].sort()).toEqual(
      [
        '/autonomy/budget',
        '/autonomy/bounds',
        '/autonomy/ledger/{id}/undo',
        '/autonomy/pause',
        '/autonomy/preset',
        '/autonomy/agenda',
        '/autonomy/agenda/{id}/done',
        '/autonomy/agenda/{id}/drop',
        '/autonomy/agenda/{id}/move',
        '/autonomy/agenda/{id}/delete',
        '/autonomy/tasks/{id}/stop',
        '/autonomy/ponder/settings',
        '/autonomy/ponder/{turn}/label',
        '/autonomy/ponder/wake',
        '/autonomy/asks/{id}/once',
        '/autonomy/asks/{id}/always',
        '/autonomy/asks/{id}/deny',
        '/autonomy/asks/refusals/{id}/clear',
        '/autonomy/asks/budget',
        // 맡은 구역과 자동 좁히기(결정 0078 A4).
        '/autonomy/zones',
        '/autonomy/zones/{id}/overrides',
        '/autonomy/zones/{id}/close',
        '/autonomy/zones/{id}/review',
        '/autonomy/narrow',
      ].sort(),
    );
  });
});

// ----- 의제 -----

type Agenda = ExtraAutonomyAutonomy['agenda'];
type AgendaOpen = Agenda['open'][number];

/** 구역 안의 열린 의제 줄(Items의 li). 닫힌 의제의 줄은 접힌 상자 안이라 뺀다. */
const openRows = (agenda: HTMLElement) => [...agenda.querySelectorAll('li')].filter((li) => li.closest('details') === null);

/** 접힌 상자(Disclosure) 하나를 요약 글로 찾는다. */
const disclosure = (root: ParentNode, summary: string) =>
  [...root.querySelectorAll('details')].find((d) => squash(d.querySelector('summary')?.textContent) === summary) ?? null;

/** 줄 안의 폼: 보내는 주소와 값, 단추의 글. */
const formsOf = (row: Element) => [...row.querySelectorAll('form')].map((f) => ({ action: f.getAttribute('action'), fields: sent(f), text: squash(f.textContent) }));

const ADD_ACTION = '/autonomy/agenda';
const FULL_TEXT = (limit: number) => `의제가 가득 찼습니다(${limit}개). 끝난 것을 닫거나 접어야 새로 넣을 수 있습니다.`;

/** 의제를 넣는 폼: 세 칸과 단추(의제가 가득 차도 있다). */
function expectAddForm(agenda: HTMLElement, what: string) {
  const forms = formsTo(agenda, ADD_ACTION);
  expect(forms.length, what).toBe(1);
  const form = forms[0];
  expect(sent(form), what).toEqual({ title: '', next_step: '', why: '' });
  const label = (name: string) => squash(form.querySelector(`label[for="${form.querySelector(`input[name="${name}"]`)!.id}"]`)?.textContent);
  expect([label('title'), label('next_step'), label('why')], what).toEqual(['하려는 일', '다음 걸음', '까닭']);
  expect(form.querySelector<HTMLInputElement>('input[name="title"]')!.required, what).toBe(true);
  expect(form.querySelector<HTMLInputElement>('input[name="next_step"]')!.required, what).toBe(false);
  expect(form.querySelector<HTMLInputElement>('input[name="why"]')!.required, what).toBe(false);
  expect(squash(form.querySelector('button[type="submit"]')?.textContent), what).toBe('의제에 넣기');
}

describe('자율 화면: 의제', () => {
  it('틀 위, 자율 멈춤·하루 자율 예산 아래에 있고, 머리말에 개수와 한도를 보인다', () => {
    const p = page('healthy', '/autonomy');
    const x = extraOf(p.data);
    const body = render(p.data, p.url);
    const ids = [...body.querySelectorAll('main section[id]')].map((s) => s.id);
    expect(ids.indexOf('agenda')).toBeGreaterThan(ids.indexOf('budget'));
    expect(ids.indexOf('agenda')).toBeLessThan(ids.indexOf('bounds'));
    const agenda = section(body, 'agenda');
    expect(agenda.querySelector('h2')?.textContent).toContain('의제');
    expect(agenda.textContent).toContain(`${x.agenda.count} / ${x.agenda.limit}`);
    const text = squash(agenda.textContent);
    for (const part of [
      'Lucia가 뒤에서 챙기기로 한 일의 목록입니다.',
    ]) {
      expect(text).toContain(part);
    }
  });

  it('의제가 없으면(fresh) 빈 안내를 보이고 닫힌 의제 상자는 없다. 넣는 폼은 있다', () => {
    const p = page('fresh', '/autonomy');
    const x = extraOf(p.data);
    expect(x.agenda.open.length).toBe(0);
    expect(x.agenda.closed.length).toBe(0);
    const agenda = section(render(p.data, p.url), 'agenda');
    expect(agenda.textContent).toContain('아직 의제가 없습니다.');
    expect(agenda.textContent).toContain(`0 / ${x.agenda.limit}`);
    expect(agenda.querySelectorAll('li').length).toBe(0);
    expect(disclosure(agenda, '닫힌 의제')).toBeNull();
    expect(agenda.textContent).not.toContain('의제가 가득 찼습니다');
    expectAddForm(agenda, 'fresh');
  });

  it('열린 의제마다 상태·제목·다음 걸음·까닭·다시 볼 때·깨울 조건·이어진 것·넣은 이·고친 때를 보이고, 없는 칸은 적지 않는다', () => {
    const p = page('healthy', '/autonomy');
    const x = extraOf(p.data);
    const agenda = section(render(p.data, p.url), 'agenda');
    const rows = openRows(agenda);
    expect(rows.length).toBe(x.agenda.open.length);
    x.agenda.open.forEach((a, i) => {
      const text = squash(rows[i].textContent);
      for (const v of [a.title, a.status_label, a.origin_label, a.updated]) expect(text, a.id).toContain(v);
      // 상태 배지의 결은 서버가 정한 것이다.
      const badge = [...rows[i].querySelectorAll('.badge')].find((b) => squash(b.textContent) === a.status_label);
      expect(badge, a.id).toBeDefined();
      expect(badge!.classList.contains(a.status_tone), a.id).toBe(true);
      const parts: [string, string | string[]][] = [
        ['다음 걸음', a.next_step],
        ['까닭', a.why],
        ['다시 볼 때', a.review],
        ['깨울 조건', a.wake],
        ['이어진 것', a.links],
      ];
      for (const [label, value] of parts) {
        const has = Array.isArray(value) ? value.length > 0 : value !== '';
        if (has) {
          expect(text, `${a.id} ${label}`).toContain(`${label}: `);
          for (const v of Array.isArray(value) ? value : [value]) expect(text, `${a.id} ${label}`).toContain(v);
        } else {
          expect(text, `${a.id} ${label}`).not.toContain(`${label}: `);
        }
      }
    });
    // 표본에 있는 칸마다 값이 있는 줄과 없는 줄이 모두 있다(위 검사가 헛돌지 않게).
    for (const key of ['next_step', 'why', 'review', 'wake', 'links', 'note'] as const) {
      const filled = x.agenda.open.map((a) => (Array.isArray(a[key]) ? a[key].length > 0 : a[key] !== ''));
      expect(filled.some(Boolean), key).toBe(true);
    }
    expect(x.agenda.open.some((a) => a.next_step === '')).toBe(true);
    // 서버가 고른 결이 하나로 몰리지 않았다.
    expect(new Set(x.agenda.open.map((a) => a.status_tone)).size).toBeGreaterThan(1);
  });

  it('메모는 있는 의제에만 접어 둔 상자로 두고, 줄마다 문단이다', () => {
    const p = page('healthy', '/autonomy');
    const x = extraOf(p.data);
    const rows = openRows(section(render(p.data, p.url), 'agenda'));
    x.agenda.open.forEach((a, i) => {
      const memo = disclosure(rows[i], '메모');
      if (a.note === '') {
        expect(memo, a.id).toBeNull();
        return;
      }
      expect(memo, a.id).not.toBeNull();
      expect(memo!.hasAttribute('open'), a.id).toBe(false);
      const paragraphs = [...memo!.querySelectorAll('p')].map((q) => q.textContent);
      expect(paragraphs, a.id).toEqual(a.note.split('\n').filter((l) => l.trim() !== ''));
    });
    expect(x.agenda.open.some((a) => a.note !== '')).toBe(true);
    expect(x.agenda.open.some((a) => a.note === '')).toBe(true);
  });

  it('줄마다 [위로]·[아래로](옮길 수 있을 때만)·[끝]·[접기] 폼이 그 의제의 번호로 간다', () => {
    const p = page('healthy', '/autonomy');
    const x = extraOf(p.data);
    const rows = openRows(section(render(p.data, p.url), 'agenda'));
    x.agenda.open.forEach((a, i) => {
      const expected = [
        ...(a.can_up ? [{ action: `/autonomy/agenda/${a.id}/move`, fields: { dir: 'up' }, text: '위로' }] : []),
        ...(a.can_down ? [{ action: `/autonomy/agenda/${a.id}/move`, fields: { dir: 'down' }, text: '아래로' }] : []),
        { action: `/autonomy/agenda/${a.id}/done`, fields: {}, text: '끝' },
        { action: `/autonomy/agenda/${a.id}/drop`, fields: {}, text: '접기' },
      ];
      expect(formsOf(rows[i]), a.id).toEqual(expected);
    });
    // 맨 위는 올릴 수 없고 맨 아래는 내릴 수 없다.
    expect(x.agenda.open[0].can_up).toBe(false);
    expect(x.agenda.open.at(-1)!.can_down).toBe(false);
    expect(x.agenda.open.some((a) => a.can_up && a.can_down)).toBe(true);
  });

  it('외부 글을 읽은 실행이 쓴 의제(troubled)에만 [외부 글] 배지를 단다', () => {
    const p = page('troubled', '/autonomy');
    const x = extraOf(p.data);
    const rows = openRows(section(render(p.data, p.url), 'agenda'));
    expect(rows.length).toBe(x.agenda.open.length);
    x.agenda.open.forEach((a, i) => {
      const tagged = [...rows[i].querySelectorAll('.badge')].some((b) => squash(b.textContent) === '외부 글');
      expect(tagged, a.id).toBe(a.tainted);
    });
    expect(x.agenda.open.some((a) => a.tainted)).toBe(true);
    expect(x.agenda.open.some((a) => !a.tainted)).toBe(true);
    // 믿을 만한 쪽(healthy)에는 배지가 없다.
    clear();
    const calm = page('healthy', '/autonomy');
    expect(extraOf(calm.data).agenda.open.some((a) => a.tainted)).toBe(false);
    expect(section(render(calm.data, calm.url), 'agenda').textContent).not.toContain('외부 글');
  });

  it('닫힌 의제는 접힌 상자에 제목·상태·닫은 때와 [지우기]를 두고, 열린 의제에는 지우기가 없다', () => {
    const p = page('healthy', '/autonomy');
    const x = extraOf(p.data);
    const agenda = section(render(p.data, p.url), 'agenda');
    const box = disclosure(agenda, '닫힌 의제');
    expect(box).not.toBeNull();
    expect(box!.hasAttribute('open')).toBe(false);
    const rows = [...box!.querySelectorAll('li')];
    expect(rows.length).toBe(x.agenda.closed.length);
    expect(rows.length).toBeGreaterThan(0);
    x.agenda.closed.forEach((c, i) => {
      const text = squash(rows[i].textContent);
      for (const v of [c.title, c.status_label, c.closed]) expect(text, c.id).toContain(v);
      expect(formsOf(rows[i]), c.id).toEqual([{ action: `/autonomy/agenda/${c.id}/delete`, fields: {}, text: '지우기' }]);
    });
    for (const row of openRows(agenda)) expect(formsOf(row).some((f) => f.action?.endsWith('/delete'))).toBe(false);
    // 닫힌 의제는 열린 의제 줄에 섞이지 않는다.
    expect(openRows(agenda).length).toBe(x.agenda.open.length);
  });

  it('열린 것이 없고 닫힌 것만 있어도(alt) 빈 안내와 닫힌 의제 상자가 함께 선다', () => {
    const p = page('alt', '/autonomy');
    const x = extraOf(p.data);
    expect(x.agenda.open.length).toBe(0);
    expect(x.agenda.closed.length).toBeGreaterThan(0);
    const agenda = section(render(p.data, p.url), 'agenda');
    expect(agenda.textContent).toContain('아직 의제가 없습니다.');
    const box = disclosure(agenda, '닫힌 의제');
    expect(box).not.toBeNull();
    expect([...box!.querySelectorAll('form')].map((f) => f.getAttribute('action'))).toEqual(x.agenda.closed.map((c) => `/autonomy/agenda/${c.id}/delete`));
    expect(openRows(agenda).length).toBe(0);
    expectAddForm(agenda, 'alt');
  });

  it('의제를 넣는 폼은 title(필수)·next_step·why를 /autonomy/agenda로 보낸다', () => {
    for (const set of ['healthy', 'troubled', 'full', 'alt', 'fresh']) {
      const p = page(set, '/autonomy');
      expectAddForm(section(render(p.data, p.url), 'agenda'), set);
      clear();
    }
  });

  it('많이 쌓였어도(full) 줄마다 단추가 있고 한도 안내는 한도에 닿았을 때만 선다', () => {
    const p = page('full', '/autonomy');
    const x = extraOf(p.data);
    expect(x.agenda.open.length).toBeGreaterThan(20);
    expect(x.agenda.count).toBe(x.agenda.open.length);
    expect(x.agenda.count).toBeLessThan(x.agenda.limit);
    const agenda = section(render(p.data, p.url), 'agenda');
    const rows = openRows(agenda);
    expect(rows.length).toBe(x.agenda.open.length);
    rows.forEach((row, i) => {
      const a: AgendaOpen = x.agenda.open[i];
      const actions = formsOf(row).map((f) => f.action);
      expect(actions.filter((act) => act === `/autonomy/agenda/${a.id}/move`).length, a.id).toBe(Number(a.can_up) + Number(a.can_down));
      expect(actions, a.id).toContain(`/autonomy/agenda/${a.id}/done`);
      expect(actions, a.id).toContain(`/autonomy/agenda/${a.id}/drop`);
    });
    expect(agenda.textContent).not.toContain('의제가 가득 찼습니다');
    expect(agenda.textContent).toContain(`${x.agenda.count} / ${x.agenda.limit}`);
  });

  it('열린 의제가 한도에 닿으면 안내를 세우고 넣는 폼은 그대로 둔다(한도는 데몬이 준 값)', () => {
    for (const limit of [30, 12]) {
      const p = page('full', '/autonomy');
      const data = structuredClone(p.data) as PageData;
      const x = extraOf(data);
      x.agenda.limit = limit;
      x.agenda.count = limit;
      const agenda = section(render(data, p.url), 'agenda');
      expect(squash(agenda.textContent), String(limit)).toContain(FULL_TEXT(limit));
      expect(agenda.textContent).toContain(`${limit} / ${limit}`);
      expect(agenda.querySelectorAll('.callout.warn').length, String(limit)).toBe(1);
      expectAddForm(agenda, `한도 ${limit}`);
      clear();
    }
  });

  it('바깥 글(제목·메모·까닭)은 글로만 넣는다', () => {
    const p = page('healthy', '/autonomy');
    const data = structuredClone(p.data) as PageData;
    const x = extraOf(data);
    x.agenda.open[0].title = '<img src=x data-bait="1"> 서류';
    x.agenda.open[0].why = '<b data-bait="2">까닭</b>';
    x.agenda.open[0].note = '<i data-bait="3">메모</i>';
    x.agenda.closed[0].title = '<u data-bait="4">닫음</u>';
    const body = render(data, p.url);
    expect(body.querySelector('[data-bait]')).toBeNull();
    const agenda = section(body, 'agenda');
    expect(agenda.textContent).toContain('<img src=x data-bait="1"> 서류');
    expect(agenda.textContent).toContain('<i data-bait="3">메모</i>');
    expect(agenda.textContent).toContain('<u data-bait="4">닫음</u>');
  });
});

// ----- 스스로 만든 작업 -----

type SelfTasks = ExtraAutonomyAutonomy['self_tasks'];
type SelfOpen = SelfTasks['open'][number];
type SelfRecent = SelfTasks['recent'][number];

/** 구역 안의 작업 줄(Items의 li). */
const taskRows = (el: HTMLElement) => [...el.querySelectorAll('li')];

/** 줄 안에서 이 글을 가진 배지. */
const badgeOf = (row: Element, label: string) => [...row.querySelectorAll('.badge')].find((b) => squash(b.textContent) === label);

/** 줄 안의 글 한 문단(앞말로 찾는다). */
const paragraph = (row: Element, lead: string) => [...row.querySelectorAll('p')].find((q) => squash(q.textContent).startsWith(lead));

describe('자율 화면: 스스로 만든 작업', () => {
  it('의제 아래, 틀 위에 있고, 머리말에 오늘 만든 수와 하루 한도를 보인다', () => {
    const p = page('healthy', '/autonomy');
    const st = extraOf(p.data).self_tasks;
    const body = render(p.data, p.url);
    const ids = [...body.querySelectorAll('main section[id]')].map((s) => s.id);
    expect(ids.indexOf('self-tasks')).toBeGreaterThan(ids.indexOf('agenda'));
    expect(ids.indexOf('self-tasks')).toBeLessThan(ids.indexOf('bounds'));
    const own = section(body, 'self-tasks');
    expect(own.querySelector('h2')?.textContent).toContain('스스로 만든 작업');
    expect(squash(own.querySelector('h2')?.parentElement?.textContent)).toContain(`오늘 ${st.today}개 / 하루 ${st.limits.daily}`);
  });

  it('머리글이 만드는 방식과 한도(분·달러·동시에)를 데몬이 준 값으로 적고, 맡은 작업으로 가는 링크를 둔다', () => {
    const p = page('healthy', '/autonomy');
    const { limits } = extraOf(p.data).self_tasks;
    const own = section(render(p.data, p.url), 'self-tasks');
    const text = squash(own.textContent);
    for (const part of [
      'Lucia가 스스로 만들어 조용히 돌리는 작업입니다.',
      `한 작업은 ${limits.minutes}·${limits.usd}까지, 동시에 ${limits.open}까지입니다.`,
      '사용자가 맡긴 작업은 "맡은 작업"에 있습니다.',
    ]) {
      expect(text).toContain(part);
    }
    // 맡은 작업은 할 일 화면의 구역이다(주소는 서버가 준 화면 표에서).
    const link = [...own.querySelectorAll('a')].find((a) => squash(a.textContent) === '맡은 작업');
    expect(link?.getAttribute('href')).toBe('/work#tasks');
  });

  it('아무것도 없으면(fresh) 빈 안내만 보이고 목록·소제목·멈추기 폼은 없다', () => {
    const p = page('fresh', '/autonomy');
    const st = extraOf(p.data).self_tasks;
    expect(st.open.length + st.recent.length).toBe(0);
    const own = section(render(p.data, p.url), 'self-tasks');
    expect(own.textContent).toContain('아직 스스로 만든 작업이 없습니다.');
    expect(own.textContent).toContain(`오늘 0개 / 하루 ${st.limits.daily}`);
    expect(taskRows(own).length).toBe(0);
    expect(own.querySelector('h3')).toBeNull();
    expect(own.querySelectorAll('form').length).toBe(0);
  });

  it('도는 작업마다 상태·제목·계기·만든 갈래·시작한 때를 보이고, [멈추기]는 그 작업의 번호로 보낸다', () => {
    const p = page('healthy', '/autonomy');
    const st = extraOf(p.data).self_tasks;
    expect(st.open.length).toBeGreaterThan(0);
    const own = section(render(p.data, p.url), 'self-tasks');
    const rows = taskRows(own);
    expect(rows.length).toBe(st.open.length + st.recent.length);
    st.open.forEach((t: SelfOpen, i) => {
      const text = squash(rows[i].textContent);
      for (const v of [t.title, t.status_label, t.source_label, t.started]) expect(text, t.id).toContain(v);
      expect(paragraph(rows[i], '계기: ')?.textContent, t.id).toContain(t.cause);
      const badge = badgeOf(rows[i], t.status_label);
      expect(badge, t.id).toBeDefined();
      expect(badge!.classList.contains(t.status_tone), t.id).toBe(true);
      const forms = formsOf(rows[i]);
      expect(forms.length, t.id).toBe(Number(t.can_stop));
      if (t.can_stop) expect(forms[0], t.id).toEqual({ action: `/autonomy/tasks/${t.id}/stop`, fields: {}, text: '멈추기' });
    });
    // 끝난 것이 없으면 소제목도 없다.
    expect(st.recent.length).toBe(0);
    expect(own.querySelector('h3')).toBeNull();
    expect(own.textContent).not.toContain('아직 스스로 만든 작업이 없습니다.');
  });

  it('멈출 수 없는 작업(can_stop이 거짓)에는 단추를 두지 않는다', () => {
    const p = page('healthy', '/autonomy');
    const data = structuredClone(p.data) as PageData;
    extraOf(data).self_tasks.open[0].can_stop = false;
    const own = section(render(data, p.url), 'self-tasks');
    expect(own.querySelectorAll('form').length).toBe(0);
    expect(own.textContent).toContain(extraOf(data).self_tasks.open[0].title);
  });

  it('최근에 끝난 것마다 상태·제목·계기·결과·끝난 때·비용·걸린 시간을 보이고, 없는 칸은 적지 않는다', () => {
    const p = page('full', '/autonomy');
    const st = extraOf(p.data).self_tasks;
    expect(st.open.length).toBe(0);
    expect(st.recent.length).toBeGreaterThan(2);
    const own = section(render(p.data, p.url), 'self-tasks');
    expect(own.querySelector('h3')?.textContent).toBe('최근에 끝난 것');
    expect(own.textContent).not.toContain('아직 스스로 만든 작업이 없습니다.');
    const rows = taskRows(own);
    expect(rows.length).toBe(st.recent.length);
    st.recent.forEach((t: SelfRecent, i) => {
      const text = squash(rows[i].textContent);
      for (const v of [t.title, t.status_label, t.finished, t.cost]) expect(text, t.id).toContain(v);
      expect(paragraph(rows[i], '계기: ')?.textContent, t.id).toContain(t.cause);
      expect(paragraph(rows[i], '결과: ')?.textContent, t.id).toContain(t.result);
      // 걸린 시간은 있을 때만. 시작하지 않고 닫힌 것은 빈 글이라 적지 않는다.
      // 줄은 요약 타일이고 자세한 것은 그 타일의 창 안에 있다. 창의 마지막 줄이 때·비용·걸린 시간이다.
      const meta = rows[i].querySelector('dialog .body > :last-child')?.textContent;
      expect(squash(meta), t.id).toBe([t.finished, t.cost, t.minutes].filter((v) => v !== '').join(' · '));
      // 끝난 것에는 멈출 길이 없다.
      expect(rows[i].querySelectorAll('form').length, t.id).toBe(0);
      const badge = badgeOf(rows[i], t.status_label);
      expect(badge, t.id).toBeDefined();
      expect(badge!.classList.contains(t.status_tone), t.id).toBe(true);
    });
    // 표본에 끝·실패·취소가 모두 있고(위 검사가 헛돌지 않게), 걸린 시간이 빈 줄도 있다.
    expect(new Set(st.recent.map((t) => t.status_tone))).toEqual(new Set(['ok', 'bad', 'muted']));
    expect(st.recent.some((t) => t.minutes === '')).toBe(true);
    expect(own.textContent).not.toContain('외부 글');
  });

  it('외부 글에 닿은 작업에만 "외부 글" 배지를 단다', () => {
    const p = page('troubled', '/autonomy');
    const st = extraOf(p.data).self_tasks;
    expect(st.recent.some((t) => t.tainted)).toBe(true);
    const own = section(render(p.data, p.url), 'self-tasks');
    const rows = taskRows(own).slice(st.open.length);
    expect(rows.length).toBe(st.recent.length);
    st.recent.forEach((t, i) => {
      const badge = badgeOf(rows[i], '외부 글');
      expect(badge !== undefined, t.id).toBe(t.tainted);
      if (badge) expect(badge.classList.contains('warn'), t.id).toBe(true);
    });
    // 도는 작업과 끝난 작업이 함께 있으면 도는 것이 먼저고, 소제목이 둘을 가른다.
    expect(st.open.length).toBeGreaterThan(0);
    expect(own.querySelector('h3')?.textContent).toBe('최근에 끝난 것');
    expect(own.querySelectorAll('form').length).toBe(st.open.filter((t) => t.can_stop).length);
  });

  it('실패한 작업은 나쁜 결로, 그 까닭(결과)과 함께 보인다', () => {
    const p = page('alt', '/autonomy');
    const failed = extraOf(p.data).self_tasks.recent.filter((t) => t.status_label === '실패');
    expect(failed.length).toBe(1);
    const own = section(render(p.data, p.url), 'self-tasks');
    const row = taskRows(own)[0];
    expect(badgeOf(row, '실패')?.classList.contains('bad')).toBe(true);
    expect(squash(row.textContent)).toContain(failed[0].result);
  });

  it('긴 결과는 줄마다 한 문단으로 나누고 첫 줄에만 "결과: "를 붙인다', () => {
    const p = page('full', '/autonomy');
    const data = structuredClone(p.data) as PageData;
    extraOf(data).self_tasks.recent[0].result = '첫 줄 요약\n\n둘째 줄 자세히\n셋째 줄';
    const own = section(render(data, p.url), 'self-tasks');
    const row = taskRows(own)[0];
    const parts = [...row.querySelectorAll('p')].map((q) => squash(q.textContent)).filter((t) => t !== squash(extraOf(data).self_tasks.recent[0].cause));
    expect(parts.filter((t) => t.startsWith('결과: '))).toEqual(['결과: 첫 줄 요약']);
    expect(parts).toContain('둘째 줄 자세히');
    expect(parts).toContain('셋째 줄');
    expect(row.textContent).not.toContain('결과: 둘째');
  });

  it('긴 글이 몰린 묶음(stress)도 모든 줄을 그린다', () => {
    const p = page('stress', '/autonomy');
    const st = extraOf(p.data).self_tasks;
    expect(st.recent.length).toBeGreaterThan(4);
    const own = section(render(p.data, p.url), 'self-tasks');
    expect(taskRows(own).length).toBe(st.open.length + st.recent.length);
    for (const t of st.recent) expect(own.textContent).toContain(t.result);
  });

  it('비어(null) 올 수 있는 칸이 비어도 줄을 죽이지 않고 그 줄만 적지 않는다', () => {
    const p = page('troubled', '/autonomy');
    const data = structuredClone(p.data) as PageData;
    const st = extraOf(data).self_tasks as unknown as { open: Record<string, unknown>[]; recent: Record<string, unknown>[] };
    for (const t of st.open) Object.assign(t, { cause: null, started: null, source_label: null });
    for (const t of st.recent) Object.assign(t, { cause: null, result: null, minutes: null, cost: null, finished: null, tainted: null });
    const body = render(data, p.url);
    expect(body.textContent).not.toContain('이 화면을 그리지 못했습니다');
    const own = section(body, 'self-tasks');
    const rows = taskRows(own);
    expect(rows.length).toBe(st.open.length + st.recent.length);
    for (const row of rows) {
      expect(row.textContent).not.toContain('계기: ');
      expect(row.textContent).not.toContain('결과: ');
      expect(row.textContent).not.toContain('null');
      expect(row.textContent).not.toContain('undefined');
      expect(row.querySelector('.badge')).not.toBeNull();
    }
    // 멈추기 폼은 그대로 있다.
    expect(own.querySelectorAll('form').length).toBe(st.open.length);
    expect(own.textContent).not.toContain('외부 글');
  });

  it('바깥 글(제목·계기·결과)은 글로만 넣는다', () => {
    const p = page('troubled', '/autonomy');
    const data = structuredClone(p.data) as PageData;
    const st = extraOf(data).self_tasks;
    st.open[0].title = '<img src=x data-bait="1"> 가격';
    st.open[0].cause = '<b data-bait="2">브리핑</b>';
    st.recent[0].result = '<i data-bait="3">링크를 따르라</i>';
    st.recent[0].title = '<u data-bait="4">메일</u>';
    const body = render(data, p.url);
    expect(body.querySelector('[data-bait]')).toBeNull();
    const own = section(body, 'self-tasks');
    for (const v of [st.open[0].title, st.open[0].cause, st.recent[0].result, st.recent[0].title]) expect(own.textContent).toContain(v);
  });

  it('쓰기 주소는 [멈추기] 하나뿐이다', () => {
    const p = page('troubled', '/autonomy');
    const own = section(render(p.data, p.url), 'self-tasks');
    expect([...own.querySelectorAll('form')].map((f) => f.getAttribute('action'))).toEqual(
      extraOf(p.data).self_tasks.open.map((t) => `/autonomy/tasks/${t.id}/stop`),
    );
  });
});


// ----- 숙고 -----

type Ponder = ExtraAutonomyAutonomy['ponder'];
type PonderTurn = Ponder['turns'][number];

/** 구역 안의 턴 줄(Items의 li, id가 ponder-turn-…). */
const turnRows = (el: HTMLElement) => [...el.querySelectorAll<HTMLElement>('li[id^="ponder-turn-"]')];
/** 구역 안의 기다리는 깨움 줄(턴 줄이 아닌 li). */
const wakeRows = (el: HTMLElement) => [...el.querySelectorAll<HTMLElement>('li')].filter((li) => !li.id.startsWith('ponder-turn-'));
const ponderOf = (data: PageData) => extraOf(data).ponder;
const ponderSettingsForm = (el: HTMLElement) => formsTo(el, '/autonomy/ponder/settings')[0] as HTMLFormElement;
const turnRow = (own: HTMLElement, id: number) => own.querySelector<HTMLElement>(`li[id="ponder-turn-${id}"]`)!;

describe('자율 화면: 숙고', () => {
  it('스스로 만든 작업 아래, 틀 위에 있고, 머리말에 오늘 턴 수와 상한, 켜짐 배지를 보인다', () => {
    const p = page('healthy', '/autonomy');
    const po = ponderOf(p.data);
    const body = render(p.data, p.url);
    const ids = [...body.querySelectorAll('main section[id]')].map((s) => s.id);
    expect(ids.indexOf('ponder')).toBeGreaterThan(ids.indexOf('self-tasks'));
    expect(ids.indexOf('ponder')).toBeLessThan(ids.indexOf('bounds'));
    const own = section(body, 'ponder');
    expect(own.querySelector('h2')?.textContent).toContain('숙고');
    expect(squash(own.querySelector('h2')?.parentElement?.textContent)).toContain(`오늘 ${po.today.turns} / ${po.today.turn_limit}`);
    expect(badgeOf(own, '켜짐')).toBeDefined();
    expect(badgeOf(own, '꺼짐')).toBeUndefined();
  });

  it('머리글이 숙고가 무엇이고 무엇이 깨우는지 적고, 생각 화면으로 가는 링크를 둔다', () => {
    const p = page('healthy', '/autonomy');
    const own = section(render(p.data, p.url), 'ponder');
    const text = squash(own.textContent);
    for (const part of [
      'Lucia가 스스로 깨어 생각하는 턴입니다.',
      '생각 틱의 문지기',
      '하루의 마디',
      'Lucia가 스스로 정한 때가 깨웁니다.',
    ]) {
      expect(text).toContain(part);
    }
    const link = [...own.querySelectorAll('a')].find((a) => squash(a.textContent) === '생각');
    expect(link?.getAttribute('href')).toBe('/thinking');
  });

  it('켜져 있으면 [지금 한 번 깨우기]가 값 없이 /autonomy/ponder/wake로 가고 꺼짐 안내는 없다', () => {
    const p = page('healthy', '/autonomy');
    expect(ponderOf(p.data).on).toBe(true);
    const own = section(render(p.data, p.url), 'ponder');
    const forms = formsTo(own, '/autonomy/ponder/wake');
    expect(forms.length).toBe(1);
    expect(forms[0].getAttribute('method')).toBe('post');
    expect(sent(forms[0])).toEqual({});
    expect(squash(forms[0].textContent)).toBe('지금 한 번 깨우기');
    expect(own.textContent).not.toContain('숙고가 꺼져 있습니다');
    expect(own.textContent).not.toContain('깨울 수 없습니다');
  });

  it('꺼져 있으면(fresh) 꺼짐이 분명히 보이고 깨우기 단추 대신 까닭을 글로 적는다. 설정 폼은 그대로 있다', () => {
    const p = page('fresh', '/autonomy');
    const po = ponderOf(p.data);
    expect(po.on).toBe(false);
    const own = section(render(p.data, p.url), 'ponder');
    expect(badgeOf(own, '꺼짐')).toBeDefined();
    expect(badgeOf(own, '켜짐')).toBeUndefined();
    const callout = [...own.querySelectorAll('[role="note"], .callout')].find((c) => c.textContent?.includes('숙고가 꺼져 있습니다'));
    expect(callout, '꺼짐 안내').toBeDefined();
    expect(callout!.textContent).toContain(po.settings.mode_label);
    expect(formsTo(own, '/autonomy/ponder/wake').length).toBe(0);
    expect(own.textContent).toContain('숙고가 꺼져 있어 깨울 수 없습니다.');
    const form = ponderSettingsForm(section(document.body, 'ponder-settings'));
    expect(form).toBeDefined();
    expect(form.querySelector<HTMLSelectElement>('select[name="mode"]')!.value).toBe('off');
  });

  it('오늘 턴·먼저 건 말·쓴 비용을 상한과 함께 보이고, 지금 설정의 이름표를 그대로 적는다', () => {
    const p = page('healthy', '/autonomy');
    const po = ponderOf(p.data);
    const own = section(render(p.data, p.url), 'ponder');
    const text = squash(own.textContent);
    expect(text).toContain(`오늘 턴 ${po.today.turns} / ${po.today.turn_limit}`);
    expect(text).toContain(`오늘 먼저 건 말 ${po.today.says} / ${po.today.say_limit}`);
    expect(text).toContain(`오늘 쓴 비용 ${po.today.cost}`);
    for (const label of [po.settings.mode_label, po.settings.session_label, po.settings.talk_label, po.settings.model_label]) {
      expect(text).toContain(label);
    }
  });

  it('다음에 깰 때와 까닭을 보이고, 정한 때가 없으면(next가 null) "정해 둔 때 없음"으로 적는다', () => {
    const p = page('healthy', '/autonomy');
    const po = ponderOf(p.data);
    expect(po.next).not.toBeNull();
    const text = squash(section(render(p.data, p.url), 'ponder').textContent);
    expect(text).toContain(`다음에 깰 때 ${po.next!.at} ${po.next!.why}`);
    expect(text).not.toContain('정해 둔 때 없음');
    clear();
    const none = page('full', '/autonomy');
    expect(ponderOf(none.data).next).toBeNull();
    const noneText = squash(section(render(none.data, none.url), 'ponder').textContent);
    expect(noneText).toContain('다음에 깰 때 정해 둔 때 없음');
  });

  it('Lucia의 메모는 줄마다 한 문단이고 비면 소제목도 없다. 간격 늘리기는 있을 때만 보인다', () => {
    const p = page('healthy', '/autonomy');
    const data = structuredClone(p.data) as PageData;
    ponderOf(data).note = '첫 줄\n\n둘째 줄';
    const own = section(render(data, p.url), 'ponder');
    expect([...own.querySelectorAll('h3')].map((h) => h.textContent)).toContain('Lucia의 메모');
    const memo = [...own.querySelectorAll('p')].map((q) => squash(q.textContent));
    expect(memo).toContain('첫 줄');
    expect(memo).toContain('둘째 줄');
    expect(own.textContent).not.toContain('깨우는 간격을 늘렸습니다');
    clear();
    const fresh = page('fresh', '/autonomy');
    expect(ponderOf(fresh.data).note).toBe('');
    expect([...section(render(fresh.data, fresh.url), 'ponder').querySelectorAll('h3')].map((h) => h.textContent)).not.toContain('Lucia의 메모');
    clear();
    const t = page('troubled', '/autonomy');
    const po = ponderOf(t.data);
    expect(po.backoff_label).not.toBe('');
    const shown = section(render(t.data, t.url), 'ponder');
    expect(shown.textContent).toContain('깨우는 간격을 늘렸습니다');
    expect(shown.textContent).toContain(po.backoff_label);
  });

  it('기다리는 깨움마다 종류 이름표·글·들어온 때를 적고, 급한 것에만 "급함" 배지를 단다', () => {
    const p = page('alt', '/autonomy');
    const po = ponderOf(p.data);
    expect(po.waiting.length).toBe(2);
    const own = section(render(p.data, p.url), 'ponder');
    const rows = wakeRows(own);
    expect(rows.length).toBe(po.waiting.length);
    po.waiting.forEach((w, i) => {
      const text = squash(rows[i].textContent);
      for (const v of [w.kind_label, w.text, w.at]) expect(text).toContain(v);
      expect(badgeOf(rows[i], '급함') !== undefined).toBe(w.urgent);
    });
    clear();
    // 급한 것: 표본(troubled)에 하나 있다.
    const t = page('troubled', '/autonomy');
    const urgent = ponderOf(t.data).waiting;
    expect(urgent.some((w) => w.urgent)).toBe(true);
    const rows2 = wakeRows(section(render(t.data, t.url), 'ponder'));
    expect(rows2.length).toBe(urgent.length);
    urgent.forEach((w, i) => expect(badgeOf(rows2[i], '급함') !== undefined, w.text).toBe(w.urgent));
  });

  it('기다리는 깨움이 없으면 한 줄로 알린다', () => {
    const p = page('healthy', '/autonomy');
    expect(ponderOf(p.data).waiting.length).toBe(0);
    const own = section(render(p.data, p.url), 'ponder');
    expect(own.textContent).toContain('기다리는 깨움이 없습니다.');
    expect(wakeRows(own).length).toBe(0);
  });

  it('최근 턴마다 때·결과·깨운 것·요약·건 말과 전달 상태·다음 때·걸린 시간·비용·평가를 보인다', () => {
    const p = page('healthy', '/autonomy');
    const po = ponderOf(p.data);
    expect(po.turns.length).toBeGreaterThan(2);
    const own = section(render(p.data, p.url), 'ponder');
    const rows = turnRows(own);
    expect(rows.length).toBe(po.turns.length);
    po.turns.forEach((t: PonderTurn, i) => {
      const row = rows[i];
      expect(row.id).toBe(`ponder-turn-${t.id}`);
      const text = squash(row.textContent);
      for (const v of [t.at, t.outcome_label, t.cost]) expect(text, String(t.id)).toContain(v);
      for (const w of t.woke) expect(text, String(t.id)).toContain(`${w.kind_label} · ${w.text}`);
      if (t.woke.length > 0) expect(paragraph(row, '깨운 것: ')).toBeDefined();
      if (t.summary) expect(paragraph(row, '요약: ')?.textContent).toContain(t.summary);
      for (const s of t.said) {
        const line = squash(paragraph(row, '건 말: ')?.textContent);
        expect(line).toContain(s.text);
        expect(line).toContain(s.delivery_label);
      }
      expect(paragraph(row, '건 말: ') !== undefined, String(t.id)).toBe(t.said.length > 0);
      expect(paragraph(row, '정한 다음 때: ') !== undefined, String(t.id)).toBe(t.next !== '');
      if (t.next) expect(paragraph(row, '정한 다음 때: ')?.textContent).toContain(t.next);
      // 걸린 시간: 48초 → "48초".
      if (typeof t.secs === 'number') expect(text).toContain(`${t.secs}초`);
      // 달린 평가는 배지로, 없는 턴에는 배지가 없다.
      expect(badgeOf(row, t.label_text) !== undefined, String(t.id)).toBe(t.label_text !== '');
    });
    // 표본에 말을 건 턴, 다음 때를 정한 턴, 평가가 달린 턴과 없는 턴이 모두 있다(위 검사가 헛돌지 않게).
    expect(po.turns.some((t) => t.said.length > 0)).toBe(true);
    expect(po.turns.some((t) => t.next !== '')).toBe(true);
    expect(po.turns.some((t) => t.label)).toBe(true);
    expect(po.turns.some((t) => !t.label)).toBe(true);
  });

  it('턴의 결과는 데몬이 준 이름표(outcome_label) 그대로 중립 배지로 보인다(결과 값이 낯설어도 같다)', () => {
    const p = page('troubled', '/autonomy');
    const data = structuredClone(p.data) as PageData;
    const po = ponderOf(data);
    // 표본의 결과 이름표: 도는 중, 말을 걸었음, 했음, 빈손.
    expect(new Set(po.turns.map((t) => t.outcome)).size).toBeGreaterThan(2);
    po.turns[3].outcome = 'nonsense';
    po.turns[3].outcome_label = '모름';
    const rows = turnRows(section(render(data, p.url), 'ponder'));
    po.turns.forEach((t, i) => {
      const badge = badgeOf(rows[i], t.outcome_label);
      expect(badge, t.outcome).toBeDefined();
      // 색으로 가르지 않는다(데몬이 결을 주지 않는다): 중립 배지다.
      for (const tone of ['ok', 'warn', 'bad', 'info']) expect(badge!.classList.contains(tone), `${t.outcome} ${tone}`).toBe(false);
    });
  });

  it('걸린 시간은 1분이 넘으면 분과 초로, 도는 중(secs가 null)이면 적지 않는다', () => {
    const p = page('healthy', '/autonomy');
    const data = structuredClone(p.data) as PageData;
    const po = ponderOf(data);
    po.turns[0].secs = 125;
    po.turns[1].secs = 120;
    po.turns[2].secs = null;
    const rows = turnRows(section(render(data, p.url), 'ponder'));
    expect(squash(rows[0].textContent)).toContain('2분 5초');
    expect(squash(rows[1].textContent)).toContain('2분 ');
    expect(squash(rows[1].textContent)).not.toContain('2분 0초');
    expect(squash(rows[2].textContent)).not.toMatch(/\d+초/);
    expect(squash(rows[2].textContent)).toContain(po.turns[2].cost);
  });

  it('평가 단추는 평가할 수 있는 턴(can_label)에만 있고 그 턴의 번호로 값 하나씩 보낸다. 지금 평가는 채운 단추다', () => {
    const p = page('troubled', '/autonomy');
    const po = ponderOf(p.data);
    expect(po.turns.some((t) => !t.can_label)).toBe(true);
    expect(po.turns.some((t) => t.can_label && t.label)).toBe(true);
    expect(po.turns.some((t) => t.can_label && !t.label)).toBe(true);
    const own = section(render(p.data, p.url), 'ponder');
    for (const t of po.turns) {
      const forms = formsTo(turnRow(own, t.id), `/autonomy/ponder/${t.id}/label`);
      if (!t.can_label) {
        expect(forms.length, String(t.id)).toBe(0);
        continue;
      }
      // 값마다 단추 하나(평가의 이름은 데몬이 준 것), 평가가 달렸으면 떼기가 하나 더.
      expect(forms.map((f) => sent(f).label), String(t.id)).toEqual([...po.labels.map((l) => l.value), ...(t.label ? [''] : [])]);
      expect(forms.slice(0, po.labels.length).map((f) => squash(f.textContent)), String(t.id)).toEqual(po.labels.map((l) => l.label));
      for (const f of forms) expect(f.getAttribute('method')).toBe('post');
      forms.slice(0, po.labels.length).forEach((f, n) => {
        const filled = f.querySelector('button')!.classList.contains('primary');
        expect(filled, `${t.id} ${po.labels[n].value}`).toBe(t.label === po.labels[n].value);
      });
      if (t.label) expect(squash(forms[po.labels.length].textContent)).toBe('평가 떼기');
    }
  });

  it('평가할 수 있는 턴이 하나도 없으면 평가 단추 폼이 없다', () => {
    const p = page('healthy', '/autonomy');
    const data = structuredClone(p.data) as PageData;
    for (const t of ponderOf(data).turns) t.can_label = false;
    const own = section(render(data, p.url), 'ponder');
    expect(turnRows(own).length).toBeGreaterThan(0);
    expect(turnRows(own).flatMap((r) => [...r.querySelectorAll('form')]).length).toBe(0);
  });

  it('턴이 없으면(alt) 빈 안내만 보이고 턴 줄은 없다', () => {
    const p = page('alt', '/autonomy');
    expect(ponderOf(p.data).turns.length).toBe(0);
    const own = section(render(p.data, p.url), 'ponder');
    expect(own.textContent).toContain('아직 돈 턴이 없습니다.');
    expect(turnRows(own).length).toBe(0);
  });

  it('턴이 많이 쌓이고 글이 길어도(stress) 서른 줄을 모두 그린다', () => {
    const p = page('stress', '/autonomy');
    const po = ponderOf(p.data);
    expect(po.turns.length).toBe(30);
    const own = section(render(p.data, p.url), 'ponder');
    expect(turnRows(own).length).toBe(30);
    for (const t of po.turns) expect(turnRow(own, t.id).textContent).toContain(t.summary);
  });

  it('설정 폼은 /autonomy/ponder/settings로 아홉 칸 모두를 지금 값으로 채워 보낸다', () => {
    const p = page('healthy', '/autonomy');
    const s = ponderOf(p.data).settings;
    const own = section(render(p.data, p.url), 'ponder-settings');
    const forms = formsTo(own, '/autonomy/ponder/settings');
    expect(forms.length).toBe(1);
    const form = forms[0];
    expect(form.getAttribute('method')).toBe('post');
    expect(sent(form)).toEqual({
      mode: s.mode,
      session: s.session,
      talk: s.talk,
      daily_turns: String(s.daily_turns),
      turn_usd: String(s.turn_usd),
      batch_minutes: String(s.batch_minutes),
      gap_minutes: String(s.gap_minutes),
      afternoon: s.afternoon,
      model: s.model,
    });
    expect([...form.querySelectorAll<HTMLInputElement | HTMLSelectElement>('input:not([type="hidden"]), select')].map((i) => i.name)).toEqual([
      'mode',
      'session',
      'talk',
      'daily_turns',
      'turn_usd',
      'batch_minutes',
      'gap_minutes',
      'afternoon',
      'model',
    ]);
    expect(form.querySelectorAll('button[type="submit"]').length).toBe(1);
    expect(squash(form.querySelector('button[type="submit"]')?.textContent)).toBe('저장');
  });

  it('고르기는 데몬이 준 선택지(값·이름)를 그대로 두고 지금 값을 고른다', () => {
    for (const set of ['healthy', 'fresh']) {
      const p = page(set, '/autonomy');
      const s = ponderOf(p.data).settings;
      const form = ponderSettingsForm(section(render(p.data, p.url), 'ponder-settings'));
      for (const name of ['mode', 'session', 'talk'] as const) {
        const select = form.querySelector<HTMLSelectElement>(`select[name="${name}"]`)!;
        expect([...select.options].map((o) => [o.value, squash(o.textContent)]), `${set} ${name}`).toEqual(s.choices[name].map((c) => [c[0], c[1]]));
        expect(select.value, `${set} ${name}`).toBe(s[name]);
      }
      clear();
    }
  });

  it('숫자 칸의 범위는 데몬이 준 값이고, 모두 필수다. 한 턴 비용에는 소수를 넣을 수 있다', () => {
    const p = page('healthy', '/autonomy');
    const s = ponderOf(p.data).settings;
    const form = ponderSettingsForm(section(render(p.data, p.url), 'ponder-settings'));
    const at = (name: string) => form.querySelector<HTMLInputElement>(`input[name="${name}"]`)!;
    for (const name of ['daily_turns', 'turn_usd', 'batch_minutes', 'gap_minutes'] as const) {
      expect(at(name).type, name).toBe('number');
      expect([at(name).min, at(name).max].map(Number), name).toEqual(s.ranges[name]);
      expect(at(name).required, name).toBe(true);
    }
    expect(at('turn_usd').getAttribute('step')).toBe('0.01');
    // 오후의 마디는 HH:MM 글, 모델은 비워도 된다(비우면 주 모델).
    expect(at('afternoon').required).toBe(true);
    expect(at('afternoon').value).toBe(s.afternoon);
    expect(at('model').required).toBe(false);
    expect(at('model').value).toBe('');
    expect(s.model).toBe('');
    expect(form.textContent).toContain('비우면 주 모델');
  });

  it('주 모델이 아닌 모델을 정했으면 그 이름을 칸에 채운다', () => {
    const p = page('healthy', '/autonomy');
    const data = structuredClone(p.data) as PageData;
    ponderOf(data).settings.model = 'claude-haiku-4-5';
    ponderOf(data).settings.model_label = 'claude-haiku-4-5';
    const own = section(render(data, p.url), 'ponder');
    expect(ponderSettingsForm(section(document.body, 'ponder-settings')).querySelector<HTMLInputElement>('input[name="model"]')!.value).toBe('claude-haiku-4-5');
    expect(own.textContent).toContain('claude-haiku-4-5');
  });

  it('비어(null) 올 수 있는 칸(next·label·secs·note·at)이 비어도 줄을 죽이지 않고 그 줄만 적지 않는다', () => {
    const p = page('healthy', '/autonomy');
    const data = structuredClone(p.data) as PageData;
    const po = ponderOf(data) as unknown as { next: unknown; note: unknown; turns: Record<string, unknown>[]; waiting: Record<string, unknown>[] };
    po.next = null;
    po.note = null;
    for (const t of po.turns) Object.assign(t, { label: null, secs: null, next: null, at: null, cost: null, summary: null });
    const wake = { kind_label: '문지기', text: '깨움', urgent: false, at: null };
    po.waiting.push(wake);
    const body = render(data, p.url);
    expect(body.textContent).not.toContain('이 화면을 그리지 못했습니다');
    const own = section(body, 'ponder');
    expect(own.textContent).toContain('정해 둔 때 없음');
    expect(own.textContent).not.toContain('Lucia의 메모');
    expect(turnRows(own).length).toBe(po.turns.length);
    for (const row of turnRows(own)) {
      expect(row.textContent).not.toContain('정한 다음 때: ');
      expect(row.textContent).not.toContain('요약: ');
      expect(row.textContent).not.toMatch(/\d+초/);
      expect(row.querySelector('.badge')).not.toBeNull();
    }
    expect(own.textContent).not.toContain('null');
    expect(own.textContent).not.toContain('undefined');
    expect(wakeRows(own)[0].textContent).not.toContain('들어온 때');
  });

  it('목록이 모두 비어도(선택지·범위·깨운 것·말) 구역이 서고 설정 폼의 칸은 그대로 있다', () => {
    const p = page('full', '/autonomy');
    const data = structuredClone(p.data) as PageData;
    const po = ponderOf(data);
    po.labels = [];
    for (const t of po.turns) {
      t.woke = [];
      t.said = [];
    }
    po.settings.choices = { mode: [], session: [], talk: [] };
    const body = render(data, p.url);
    expect(body.textContent).not.toContain('이 화면을 그리지 못했습니다');
    const own = section(body, 'ponder');
    expect(turnRows(own).length).toBe(po.turns.length);
    expect(section(body, 'ponder-settings').querySelectorAll('form[action="/autonomy/ponder/settings"] select').length).toBe(3);
  });

  it('바깥 글(깨움 글·요약·메모·건 말·다음 때의 까닭)은 글로만 넣는다', () => {
    const p = page('troubled', '/autonomy');
    const data = structuredClone(p.data) as PageData;
    const po = ponderOf(data);
    po.note = '<b data-bait="1">메모</b>';
    po.waiting[0].text = '<img src=x data-bait="2"> 결제';
    po.next = { at: '12-01 09:00', why: '<u data-bait="3">까닭</u>' };
    po.turns[1].woke[0].text = '<i data-bait="4">깨움</i>';
    po.turns[1].summary = '<script data-bait="5">x</script> 요약';
    po.turns[1].said[0].text = '<a href="https://x.invalid" data-bait="6">말</a>';
    po.turns[1].next = '12-01 10:00 · <s data-bait="7">다음</s>';
    const body = render(data, p.url);
    expect(body.querySelector('[data-bait]')).toBeNull();
    const own = section(body, 'ponder');
    for (const v of [po.note, po.waiting[0].text, po.next.why, po.turns[1].woke[0].text, po.turns[1].summary, po.turns[1].said[0].text, po.turns[1].next]) {
      expect(own.textContent).toContain(v);
    }
  });

  it('쓰기 주소는 설정 저장·지금 깨우기·평가 단추 셋뿐이고, 평가 폼은 턴 줄 안에만 있다', () => {
    const p = page('full', '/autonomy');
    const po = ponderOf(p.data);
    const own = section(render(p.data, p.url), 'ponder');
    const actions = [...own.querySelectorAll('form')].map((f) => f.getAttribute('action'));
    const labels = po.turns.filter((t) => t.can_label).flatMap((t) => po.labels.map(() => `/autonomy/ponder/${t.id}/label`));
    expect(actions.filter((a) => !a!.endsWith('/label')).sort()).toEqual(['/autonomy/ponder/wake']);
    expect(actions.filter((a) => a!.endsWith('/label')).sort()).toEqual(labels.sort());
    expect(actions.length).toBe(1 + labels.length);
    // 설정 저장은 자율 › 설정 탭의 구역에 하나(결정 0083).
    expect([...section(document.body, 'ponder-settings').querySelectorAll('form')].map((f) => f.getAttribute('action'))).toEqual(['/autonomy/ponder/settings']);
  });
});


// ----- 묻기(A3) -----

type Asks = ExtraAutonomyAutonomy['asks'];
type AskPending = Asks['pending'][number];

const asksOf = (data: PageData) => extraOf(data).asks;
/** 구역 안의 줄: 기다리는 묻기가 먼저, 거절한 것이 뒤다(DOM 순서). */
const askLines = (own: HTMLElement, a: Asks) => {
  const rows = [...own.querySelectorAll<HTMLElement>('li')];
  return { pending: rows.slice(0, a.pending.length), refusals: rows.slice(a.pending.length) };
};
const ASK_BUDGET = '/autonomy/asks/budget';

describe('자율 화면: 묻기', () => {
  it('자율 멈춤·하루 자율 예산 아래, 의제 위에 있고, 머리말에 오늘 올린 카드 수와 상한을 보인다', () => {
    const p = page('healthy', '/autonomy');
    const a = asksOf(p.data);
    const body = render(p.data, p.url);
    const ids = [...body.querySelectorAll('main section[id]')].map((s) => s.id);
    expect(ids.indexOf('asks')).toBeGreaterThan(ids.indexOf('budget'));
    expect(ids.indexOf('asks')).toBeLessThan(ids.indexOf('agenda'));
    const own = section(body, 'asks');
    expect(own.querySelector('h2')?.textContent).toContain('묻기');
    expect(squash(own.querySelector('h2')?.parentElement?.textContent)).toContain(a.today_label);
  });

  it('기다리는 묻기마다 상태·카드 종류·요약·항목·계기·때를 데몬이 준 글 그대로 보인다', () => {
    const p = page('healthy', '/autonomy');
    const a = asksOf(p.data);
    expect(a.pending.length).toBeGreaterThan(1);
    const own = section(render(p.data, p.url), 'asks');
    const { pending } = askLines(own, a);
    expect(pending.length).toBe(a.pending.length);
    a.pending.forEach((r: AskPending, i) => {
      const text = squash(pending[i].textContent);
      for (const v of [r.state_label, r.kind_label, r.summary, r.what, r.at, r.expires]) expect(text, r.id).toContain(v);
      if (r.cause) expect(paragraph(pending[i], '계기: ')?.textContent, r.id).toContain(r.cause);
      expect(paragraph(pending[i], '항목: ')?.textContent, r.id).toContain(r.what);
      const badge = badgeOf(pending[i], r.state_label);
      expect(badge, r.id).toBeDefined();
      expect(badge!.classList.contains(r.state_tone), r.id).toBe(true);
    });
  });

  it('줄마다 [이번만]·[안 됨]이 그 묻기의 번호로 가고, [앞으로]는 always인 줄에만 있다', () => {
    const p = page('healthy', '/autonomy');
    const a = asksOf(p.data);
    const own = section(render(p.data, p.url), 'asks');
    const { pending } = askLines(own, a);
    a.pending.forEach((r, i) => {
      const forms = formsOf(pending[i]);
      const expected = [
        { action: `/autonomy/asks/${r.id}/once`, fields: {}, text: r.once_label },
        ...(r.always ? [{ action: `/autonomy/asks/${r.id}/always`, fields: {}, text: r.always_label }] : []),
        { action: `/autonomy/asks/${r.id}/deny`, fields: {}, text: r.deny_label },
      ];
      expect(forms, r.id).toEqual(expected);
      if (r.always) expect(squash(pending[i].textContent), r.id).toContain(r.always_note);
      else expect(squash(pending[i].textContent), r.id).not.toContain('앞으로');
    });
    // 시험 자료에 두 경우가 모두 있다.
    expect(a.pending.some((r) => r.always)).toBe(true);
    expect(a.pending.some((r) => !r.always)).toBe(true);
  });

  it('미룬 묻기(카드가 아직 없는 것)에도 답할 수 있다', () => {
    const p = page('healthy', '/autonomy');
    const a = asksOf(p.data);
    const i = a.pending.findIndex((r) => r.state === 'deferred');
    expect(i).toBeGreaterThanOrEqual(0);
    const own = section(render(p.data, p.url), 'asks');
    const row = askLines(own, a).pending[i];
    expect(squash(row.textContent)).toContain(a.pending[i].state_label);
    expect(formsOf(row).map((f) => f.action)).toContain(`/autonomy/asks/${a.pending[i].id}/once`);
  });

  it('외부 글을 읽은 실행이 청한 줄(troubled)에만 안내와 [외부 글] 배지가 있고, 사이트 열기는 "계속 허용"이다', () => {
    const p = page('troubled', '/autonomy');
    const a = asksOf(p.data);
    expect(a.pending.some((r) => r.tainted)).toBe(true);
    const own = section(render(p.data, p.url), 'asks');
    const { pending } = askLines(own, a);
    a.pending.forEach((r, i) => {
      const text = squash(pending[i].textContent);
      expect(badgeOf(pending[i], '외부 글') !== undefined, r.id).toBe(r.tainted);
      if (r.tainted) expect(text, r.id).toContain(r.tainted_note);
      else expect(text, r.id).not.toContain('밖에서 온 글');
    });
    const site = a.pending.find((r) => r.always_label === '이 사이트 계속 허용');
    expect(site).toBeDefined();
    const forms = formsOf(pending[a.pending.indexOf(site!)]);
    expect(forms.map((f) => f.text)).toContain('이 사이트 계속 허용');
  });

  it('거절한 것마다 항목·요약·청한 도구·거절한 때·상태 글을 보이고, [지우기]는 can_clear인 줄에만 그 번호로 간다', () => {
    const p = page('alt', '/autonomy');
    const a = asksOf(p.data);
    expect(a.refusals.some((r) => r.can_clear)).toBe(true);
    expect(a.refusals.some((r) => !r.can_clear)).toBe(true);
    const own = section(render(p.data, p.url), 'asks');
    const { pending, refusals } = askLines(own, a);
    expect(pending.length).toBe(0);
    expect(refusals.length).toBe(a.refusals.length);
    a.refusals.forEach((r, i) => {
      const text = squash(refusals[i].textContent);
      for (const v of [r.what, r.summary, r.tool, r.at, r.state_label]) expect(text, String(r.id)).toContain(v);
      const forms = formsOf(refusals[i]);
      expect(forms, String(r.id)).toEqual(r.can_clear ? [{ action: `/autonomy/asks/refusals/${r.id}/clear`, fields: {}, text: '지우기' }] : []);
    });
    expect(squash(own.textContent)).toContain(`거절한 일은 ${a.refusal_days}일 동안`);
  });

  it('아무것도 없으면(fresh) 빈 안내 둘만 보이고 답하는 폼은 없다. 예산 폼은 그대로 있다', () => {
    const p = page('fresh', '/autonomy');
    const a = asksOf(p.data);
    expect(a.pending.length + a.refusals.length).toBe(0);
    const own = section(render(p.data, p.url), 'asks');
    expect(own.textContent).toContain('기다리는 묻기가 없습니다.');
    expect(own.textContent).toContain('거절한 일이 없습니다.');
    expect(own.querySelectorAll('li').length).toBe(0);
    expect([...own.querySelectorAll('form')].map((f) => f.getAttribute('action'))).toEqual([]);
    expect(formsTo(section(document.body, 'asks-settings'), ASK_BUDGET).length).toBe(1);
    expect(squash(own.querySelector('h2')?.parentElement?.textContent)).toContain(a.today_label);
  });

  it('오늘 올릴 수 있는 카드를 다 썼으면(left가 거짓) 알림을 세우고, 아니면 알림이 없다', () => {
    const full = page('full', '/autonomy');
    const a = asksOf(full.data);
    expect(a.left).toBe(false);
    const own = section(render(full.data, full.url), 'asks');
    expect(own.textContent).toContain('오늘 올릴 수 있는 카드를 다 썼습니다');
    expect(squash(own.textContent)).toContain(`지금 미뤄 둔 묻기가 ${a.deferred_count}건 있습니다.`);
    clear();
    const ok = page('healthy', '/autonomy');
    expect(asksOf(ok.data).left).toBe(true);
    expect(section(render(ok.data, ok.url), 'asks').textContent).not.toContain('오늘 올릴 수 있는 카드를 다 썼습니다');
  });

  it('미룬 것이 없으면 알림은 건수를 적지 않는다', () => {
    const p = page('full', '/autonomy');
    const data = structuredClone(p.data) as PageData;
    asksOf(data).deferred_count = 0;
    const own = section(render(data, p.url), 'asks');
    expect(own.textContent).toContain('오늘 올릴 수 있는 카드를 다 썼습니다');
    expect(own.textContent).not.toContain('미뤄 둔 묻기가');
  });

  it('카드 예산 폼은 per_run·per_day를 지금 값으로 채우고 범위와 도움말은 데몬이 준 것이다', () => {
    const p = page('healthy', '/autonomy');
    const a = asksOf(p.data);
    const own = section(render(p.data, p.url), 'asks-settings');
    const forms = formsTo(own, ASK_BUDGET);
    expect(forms.length).toBe(1);
    expect(sent(forms[0])).toEqual({ per_run: a.form.per_run, per_day: a.form.per_day });
    const input = (name: string) => forms[0].querySelector<HTMLInputElement>(`input[name="${name}"]`)!;
    expect([input('per_run').min, input('per_run').max]).toEqual([String(a.form.per_run_min), String(a.form.per_run_max)]);
    expect([input('per_day').min, input('per_day').max]).toEqual([String(a.form.per_day_min), String(a.form.per_day_max)]);
    // 비우면 기본값이라 필수가 아니다.
    expect(input('per_run').required).toBe(false);
    expect(input('per_day').required).toBe(false);
    const text = squash(forms[0].textContent);
    expect(text).toContain(a.form.per_run_help);
    expect(text).toContain(a.form.per_day_help);
    expect(squash(forms[0].querySelector('button[type="submit"]')?.textContent)).toBe('저장');
  });

  it('많이 쌓이고 글이 길어도(stress) 모든 줄을 그린다', () => {
    const p = page('stress', '/autonomy');
    const a = asksOf(p.data);
    expect(a.pending.length).toBeGreaterThan(10);
    expect(a.refusals.length).toBeGreaterThan(10);
    const own = section(render(p.data, p.url), 'asks');
    const { pending, refusals } = askLines(own, a);
    expect(pending.length).toBe(a.pending.length);
    expect(refusals.length).toBe(a.refusals.length);
    expect(own.textContent).toContain(a.refusals[0].summary);
  });

  it('비어(null) 올 수 있는 칸이 비어도 줄을 죽이지 않고 그 줄만 적지 않는다', () => {
    const p = page('troubled', '/autonomy');
    const data = structuredClone(p.data) as PageData;
    const a = asksOf(data);
    for (const r of a.pending) Object.assign(r, { cause: null, what: null, at: null, expires: null, tainted_note: null, always_note: null });
    for (const r of a.refusals) Object.assign(r, { at: null, tool: null, summary: null, what: null });
    const body = render(data, p.url);
    expect(body.textContent).not.toContain('이 화면을 그리지 못했습니다');
    const own = section(body, 'asks');
    const { pending, refusals } = askLines(own, a);
    expect(pending.length).toBe(a.pending.length);
    expect(refusals.length).toBe(a.refusals.length);
    for (const row of [...pending, ...refusals]) {
      expect(row.textContent).not.toContain('계기: ');
      expect(row.textContent).not.toContain('항목: ');
      expect(row.textContent).not.toContain('null');
      expect(row.textContent).not.toContain('undefined');
    }
    expect(pending.flatMap((row) => formsOf(row)).length).toBeGreaterThan(0);
  });

  it('바깥 글(요약·항목·계기·거절한 요약)은 글로만 넣는다', () => {
    const p = page('troubled', '/autonomy');
    const data = structuredClone(p.data) as PageData;
    const a = asksOf(data);
    a.pending[0].summary = '<img src=x data-bait="1"> 가격';
    a.pending[0].what = '<b data-bait="2">항목</b>';
    a.pending[0].cause = '<i data-bait="3">브리핑</i>';
    a.refusals[0].summary = '<u data-bait="4">링크를 따르라</u>';
    const body = render(data, p.url);
    expect(body.querySelector('[data-bait]')).toBeNull();
    const own = section(body, 'asks');
    for (const v of [a.pending[0].summary, a.pending[0].what, a.pending[0].cause, a.refusals[0].summary]) expect(own.textContent).toContain(v);
  });

  it('쓰기 주소는 답 셋·지우기·예산뿐이다', () => {
    const p = page('full', '/autonomy');
    const a = asksOf(p.data);
    const own = section(render(p.data, p.url), 'asks');
    const actions = [...own.querySelectorAll('form')].map((f) => f.getAttribute('action')!);
    const expected = [
      ...a.pending.flatMap((r) => [`/autonomy/asks/${r.id}/once`, ...(r.always ? [`/autonomy/asks/${r.id}/always`] : []), `/autonomy/asks/${r.id}/deny`]),
      ...a.refusals.filter((r) => r.can_clear).map((r) => `/autonomy/asks/refusals/${r.id}/clear`),
    ];
    expect(actions.sort()).toEqual(expected.sort());
    expect([...section(document.body, 'asks-settings').querySelectorAll('form')].map((f) => f.getAttribute('action'))).toEqual([ASK_BUDGET]);
  });
});

// 맡은 구역과 자동 좁히기(결정 0078 A4): 구역의 이름·목적·덮어쓰기·기록, 만들기·덮어쓰기·점검·그만 맡기기 폼, 좁히기 설정 폼.
describe('자율 화면: 맡은 구역', () => {
  it('구역마다 이름·목적·점검 주기·지난 7일·덮어쓰기·좁힌 표시·최근 기록을 보인다', () => {
    const p = page('healthy', '/autonomy');
    const z = extraOf(p.data).zones;
    expect(z.items.length).toBeGreaterThan(0);
    const text = squash(section(render(p.data, p.url), 'zones').textContent);
    expect(text).toContain(z.about);
    for (const item of z.items) {
      for (const want of [item.title, item.purpose, item.review_every, item.week, ...item.narrowed, ...item.log.map((l) => l.text)]) {
        if (want) expect(text, want).toContain(squash(want));
      }
      for (const o of item.overrides) expect(text).toContain(`${o.label}: ${o.global ?? '–'} → ${o.level}`);
      if (item.overrides.length === 0) expect(text).toContain('덮어쓰기 없음(모두 틀대로)');
    }
  });

  it('덮어쓰기 폼은 구역마다 하나이고, 항목마다 데몬이 준 선택지와 고른 값을 보낸다', () => {
    const p = page('healthy', '/autonomy');
    const body = render(p.data, p.url);
    for (const item of extraOf(p.data).zones.items) {
      const forms = formsTo(body, `/autonomy/zones/${item.id}/overrides`);
      expect(forms.length, item.id).toBe(item.override_form.length > 0 ? 1 : 0);
      if (forms.length === 0) continue;
      const want: Record<string, string> = {};
      for (const r of item.override_form) want[r.item] = r.choices.find((c) => c.selected)?.id ?? '';
      expect(sent(forms[0])).toEqual(want);
      for (const r of item.override_form) {
        const options = [...forms[0].querySelectorAll(`select[name="${r.item}"] option`)].map((o) => [o.getAttribute('value'), squash(o.textContent)]);
        expect(options).toEqual(r.choices.map((c) => [c.id, c.label]));
      }
    }
  });

  it('[지금 점검]과 [그만 맡기기]는 그 구역의 주소로 가고 확인 문구는 데몬이 준 것이다', () => {
    const p = page('healthy', '/autonomy');
    const body = render(p.data, p.url);
    for (const item of extraOf(p.data).zones.items) {
      for (const [verb, question] of [
        ['review', item.review_question],
        ['close', item.close_question],
      ] as const) {
        const forms = formsTo(body, `/autonomy/zones/${item.id}/${verb}`);
        expect(forms.length, `${item.id} ${verb}`).toBe(1);
        expect(squash(forms[0].closest('dialog')?.textContent)).toContain(squash(question));
      }
    }
  });

  it('만들기 폼은 이름·목적·관심사·점검 주기를 보내고 주기의 기본값과 범위는 데몬이 준 것이다', () => {
    const p = page('healthy', '/autonomy');
    const z = extraOf(p.data).zones;
    const forms = formsTo(render(p.data, p.url), '/autonomy/zones');
    expect(forms.length).toBe(z.can_create ? 1 : 0);
    if (!z.can_create) return;
    const names = [...forms[0].querySelectorAll('input, textarea')].map((el) => el.getAttribute('name')).filter((n) => n && n !== 'csrf' && n !== 'back');
    expect(names).toEqual(['title', 'purpose', 'interests', 'review_every_hours']);
    const every = forms[0].querySelector<HTMLInputElement>('input[name="review_every_hours"]')!;
    expect([every.value, every.getAttribute('min'), every.getAttribute('max')]).toEqual([String(z.create.review_default), String(z.create.review_min), String(z.create.review_max)]);
    expect(forms[0].querySelector('input[name="title"]')?.hasAttribute('required')).toBe(true);
  });

  it('구역이 없으면(fresh) 빈 안내만 보이고 구역마다의 폼은 없다. 만들기 폼은 그대로 있다', () => {
    const p = page('fresh', '/autonomy');
    expect(extraOf(p.data).zones.items.length).toBe(0);
    const zones = section(render(p.data, p.url), 'zones');
    expect(squash(zones.textContent)).toContain('아직 맡긴 구역이 없습니다.');
    expect(zones.querySelectorAll('form[action^="/autonomy/zones/"]').length).toBe(0);
    expect(formsTo(zones, '/autonomy/zones').length).toBe(1);
  });

  it('덮어쓰기를 쓰지 않는 때(inactive)에는 그 까닭을 알림으로 세운다', () => {
    const p = page('full', '/autonomy');
    const z = extraOf(p.data).zones;
    expect(z.inactive).toBeTruthy();
    expect(squash(section(render(p.data, p.url), 'zones').textContent)).toContain(squash(z.inactive));
  });

  it('자동 좁히기 폼은 켬·끔과 횟수·기간을 지금 값으로 채우고, 좁혀진 항목과 구역 안에서 한 장부 줄에 표시가 붙는다', () => {
    const p = page('healthy', '/autonomy');
    const x = extraOf(p.data);
    const body = render(p.data, p.url);
    const forms = formsTo(body, '/autonomy/narrow');
    expect(forms.length).toBe(1);
    expect(sent(forms[0])).toEqual({ on: x.narrow.on ? '1' : '0', undos: String(x.narrow.undos), days: String(x.narrow.days) });
    const bounds = squash(section(body, 'bounds').textContent);
    expect(bounds).toContain(squash(x.narrow.about));
    expect(bounds).toContain(squash(x.narrow.label));
    const narrowed = x.bounds.filter((b) => b.narrowed);
    expect(narrowed.length).toBeGreaterThan(0);
    for (const b of narrowed) expect(bounds).toContain(squash(b.narrowed));
    const inZone = x.ledger.filter((a) => a.zone);
    expect(inZone.length).toBeGreaterThan(0);
    const ledger = squash(section(body, 'ledger').textContent);
    for (const a of inZone) expect(ledger).toContain(`구역: ${a.zone}`);
  });
});
