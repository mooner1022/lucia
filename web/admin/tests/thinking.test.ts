// 생각 화면(결정 0071): 상황판, 생각 로그와 라벨, 다시 계산, 값 설정. 숙고(결정 0078 A2-라)의 문지기 문턱(theta_wake)과
// 숙고가 건 말(생각 로그의 갈래 이름·건 말)도 여기서 본다.
// 개편 전 화면에 없던 기능이라 기능 보존 기준 목록(parity_baseline.txt)에는 없다. 새 기능의 보존은 여기서 지킨다.
import { afterEach, describe, expect, it } from 'vitest';
import type { PageData } from '../src/lib/types';
import type { ExtraThinkingThinking } from '../src/lib/types.gen';
// 화면 부품의 내용을 보므로 탭으로 나누지 않고 통째로 그린다(결정 0083). 메뉴·탭은 renderTab으로 본다.
import { clear, page, render as renderTab, renderWhole as render } from './helpers';

afterEach(clear);

const extraOf = (data: PageData) => data.extra as ExtraThinkingThinking;

function section(body: HTMLElement, id: string): HTMLElement {
  const found = body.querySelector<HTMLElement>(`section#${id}`);
  expect(found, id).not.toBeNull();
  return found!;
}

/** 폼의 숨은 값(csrf·back은 빼고). */
function hidden(form: Element): Record<string, string> {
  return Object.fromEntries(
    [...form.querySelectorAll<HTMLInputElement>('input[type="hidden"]')]
      .filter((i) => i.name !== 'csrf' && i.name !== 'back')
      .map((i) => [i.name, i.value]),
  );
}

describe('생각 화면: 상황판', () => {
  it('종류마다 열린 항목을 보이고, 외부 글·출처·때·이 항목에서 나온 생각을 적는다', () => {
    const p = page('healthy', '/thinking');
    const x = extraOf(p.data);
    const board = section(render(p.data, p.url), 'thinking-board');
    expect([...board.querySelectorAll('h3')].map((h) => h.textContent)).toEqual(x.kinds.map((k) => k.label));
    for (const k of x.kinds) {
      for (const i of k.items) {
        const row = board.querySelector<HTMLElement>(`li[id="${i.id}"]`);
        expect(row, i.id).not.toBeNull();
        expect(row!.textContent).toContain(i.summary);
        expect(row!.textContent).toContain(i.source_label);
        expect(row!.textContent?.includes('외부 글'), i.id).toBe(i.tainted);
        if (i.starts) expect(row!.textContent).toContain(`시작 ${i.starts}`);
        if (i.review) expect(row!.textContent).toContain(`다시 볼 때 ${i.review}`);
        for (const tid of i.thoughts) {
          expect(row!.querySelector(`a[href="#thought-${tid}"]`), `${i.id} → ${tid}`).not.toBeNull();
        }
      }
    }
    // 표본에 외부 글 항목, 생각으로 이어진 항목이 실제로 있다(위 검사가 헛돌지 않게).
    const all = x.kinds.flatMap((k) => k.items);
    expect(all.some((i) => i.tainted)).toBe(true);
    expect(all.some((i) => i.thoughts.length > 0)).toBe(true);
  });

  it('닫기는 closable인 항목에만 있고 /situation/{id}/resolve로 간다', () => {
    const p = page('full', '/thinking');
    const x = extraOf(p.data);
    const board = section(render(p.data, p.url), 'thinking-board');
    const open = x.kinds.flatMap((k) => k.items);
    expect(open.some((i) => !i.closable)).toBe(true);
    for (const i of [...open, ...x.closed]) {
      const form = board.querySelector(`form[action="/situation/${i.id}/resolve"]`);
      expect(form !== null, i.id).toBe(i.closable);
      if (form) expect(form.getAttribute('method')).toBe('post');
    }
  });

  it('closable를 거두면 닫기 단추가 사라진다', () => {
    const p = page('full', '/thinking');
    const data = structuredClone(p.data);
    for (const k of extraOf(data).kinds) for (const i of k.items) i.closable = false;
    const board = section(render(data, p.url), 'thinking-board');
    expect(board.querySelectorAll('form[action$="/resolve"]')).toHaveLength(0);
  });

  it('버리기는 대화에서 주운 항목(discardable)에만 있고 /situation/{id}/discard로 간다', () => {
    const p = page('full', '/thinking');
    const x = extraOf(p.data);
    const board = section(render(p.data, p.url), 'thinking-board');
    const all = [...x.kinds.flatMap((k) => k.items), ...x.closed];
    expect(all.filter((i) => i.discardable)).toHaveLength(1);
    for (const i of all) {
      const form = board.querySelector(`form[action="/situation/${i.id}/discard"]`);
      expect(form !== null, i.id).toBe(i.discardable);
      if (form) {
        expect(form.getAttribute('method')).toBe('post');
        expect(form.textContent?.trim()).toBe('버리기');
        expect(board.querySelector(`li[id="${i.id}"]`)?.textContent).toContain('대화에서 주움');
      }
    }
  });

  it('최근 닫힌 항목은 접어 둔다', () => {
    const p = page('full', '/thinking');
    const x = extraOf(p.data);
    const board = section(render(p.data, p.url), 'thinking-board');
    const fold = [...board.querySelectorAll('details')].find((d) => d.querySelector('summary')?.textContent?.includes('최근 닫힌 항목'));
    expect(fold).toBeDefined();
    expect(fold!.open).toBe(false);
    for (const i of x.closed) expect(fold!.querySelector(`li[id="${i.id}"]`)?.textContent).toContain(i.status_label);
  });

  it('빈 상황판이면 종류마다 없음을, 생각 로그는 빈 안내를 보인다', () => {
    const p = page('healthy', 'thinking/empty');
    const body = render(p.data, p.url);
    expect(section(body, 'thinking-board').querySelectorAll('li')).toHaveLength(0);
    expect(section(body, 'thinking-log').textContent).toContain('아직 남은 생각이 없습니다');
    expect(body.textContent).toContain('생각 틱이 돌지 않습니다');
  });
});

describe('생각 화면: 생각 로그', () => {
  it('생각마다 줄(#thought-{id})이 있고 결정·까닭·발동 이유·상태·후보를 적는다', () => {
    const p = page('healthy', '/thinking');
    const x = extraOf(p.data);
    const log = section(render(p.data, p.url), 'thinking-log');
    expect(x.thoughts.length).toBeGreaterThanOrEqual(4);
    for (const t of x.thoughts) {
      const row = log.querySelector<HTMLElement>(`li[id="thought-${t.id}"]`);
      expect(row, `생각 ${t.id}`).not.toBeNull();
      const text = row!.textContent ?? '';
      expect(text).toContain(t.at);
      expect(text).toContain(t.decision_label);
      expect(text).toContain(t.decision_reason);
      expect(text).toContain(t.user_state_label);
      for (const r of t.reason_texts) expect(text).toContain(r);
      if (t.level_label) expect(text).toContain(t.level_label);
      if (t.deliver_label) expect(text).toContain(t.deliver_label);
      expect(text).toContain(t.delivery_label);
      if (t.delivered_at) expect(text).toContain(t.delivered_at);
      if (t.delivery_note) expect(text).toContain(t.delivery_note);
      if (t.candidates.length > 0) expect(text).toContain(`후보 ${t.candidates.length}개`);
      for (const c of t.candidates) {
        expect(text).toContain(c.text);
        if (c.evaluated) for (const sc of c.scores) if (sc.say) expect(text).toContain(sc.say);
      }
    }
    // 실제로 보낸 생각과 그림자의 생각이 표본에 모두 있다.
    expect(x.thoughts.some((t) => t.delivery === 'sent')).toBe(true);
    expect(x.thoughts.some((t) => t.delivery === null)).toBe(true);
    // 결정 셋(말하기·보류·침묵)이 표본에 모두 있다.
    expect(new Set(x.thoughts.map((t) => t.decision))).toEqual(new Set(['say', 'hold', 'silent']));
  });

  it('라벨 단추 셋은 /thinking/{id}/label로 가고, 라벨이 있으면 떼기 단추가 더 있다', () => {
    const p = page('full', '/thinking');
    const x = extraOf(p.data);
    const log = section(render(p.data, p.url), 'thinking-log');
    expect(x.thoughts.some((t) => t.label)).toBe(true);
    for (const t of x.thoughts) {
      const forms = [...log.querySelectorAll(`form[action="/thinking/${t.id}/label"]`)];
      const values = forms.map((f) => hidden(f).label);
      // 단추 글과 키는 줄마다 데몬이 준 것(t.labels)이다. 전역 x.labels(일반 줄의 글)를 쓰지 않는다.
      const want = [...t.labels.map((l) => l.value), ...(t.label ? [''] : [])];
      expect(values, `생각 ${t.id}`).toEqual(want);
      for (const f of forms) expect(f.getAttribute('method')).toBe('post');
      const buttons = forms.map((f) => f.querySelector('button')?.textContent?.trim());
      expect(buttons.slice(0, 3)).toEqual(t.labels.map((l) => l.label));
      expect(t.labels.map((l) => l.value)).toEqual(['should_say', 'should_not', 'ok']);
      if (t.label) {
        expect(buttons[3]).toBe('라벨 떼기');
        expect(log.querySelector(`li[id="thought-${t.id}"]`)?.textContent).toContain(t.label_text ?? '');
      }
    }
  });

  it('문지기 줄의 라벨 단추 글은 데몬이 그 줄에 준 글이고, 다른 줄은 일반 글이다(키는 같다)', () => {
    for (const set of ['healthy', 'full']) {
      const p = page(set, '/thinking');
      const x = extraOf(p.data);
      const log = section(render(p.data, p.url), 'thinking-log');
      const gate = x.thoughts.filter((t) => t.mode === 'gate');
      expect(gate.length, set).toBeGreaterThan(0);
      for (const t of x.thoughts) {
        const forms = [...log.querySelectorAll(`form[action="/thinking/${t.id}/label"]`)];
        const shown = forms.slice(0, t.labels.length).map((f) => [hidden(f).label, f.querySelector('button')?.textContent?.trim()]);
        expect(shown, `${set} 생각 ${t.id}`).toEqual(t.labels.map((l) => [l.value, l.label]));
        if (t.mode === 'gate') {
          expect(shown.map((s) => s[1]), `${set} 문지기 ${t.id}`).toEqual(['깨웠어야 했다', '깨울 일이 아니었다', '괜찮다']);
        } else {
          expect(shown.map((s) => s[1]), `${set} 생각 ${t.id}`).toEqual(x.labels.map((l) => l.label));
        }
        // 고른 라벨의 이름은 그 줄의 글이다(데몬이 계산한 label_text).
        if (t.label) expect(t.labels.find((l) => l.value === t.label)?.label).toBe(t.label_text);
      }
      clear();
    }
  });

  it('줄의 라벨 글은 글로만 넣고, 줄마다 따로 바꿔도 그 줄만 바뀐다', () => {
    const p = page('healthy', '/thinking');
    const data = structuredClone(p.data);
    const x = extraOf(data);
    x.thoughts[0].labels[0].label = '<b data-bait="1">라벨</b>';
    const log = section(render(data, p.url), 'thinking-log');
    expect(log.querySelector('[data-bait]')).toBeNull();
    const first = log.querySelector<HTMLElement>(`li[id="thought-${x.thoughts[0].id}"]`)!;
    expect(first.textContent).toContain('<b data-bait="1">라벨</b>');
    const second = log.querySelector<HTMLElement>(`li[id="thought-${x.thoughts[1].id}"]`)!;
    expect(second.textContent).not.toContain('data-bait');
  });

  it('관련 항목은 상황판의 줄로 잇는다(그리지 않는 항목은 링크하지 않는다)', () => {
    const p = page('full', '/thinking');
    const data = structuredClone(p.data);
    const x = extraOf(data);
    const t = x.thoughts.find((t) => t.items.length > 0)!;
    t.items = [...t.items, 'sit-gone0000'];
    const body = render(data, p.url);
    const row = body.querySelector(`li[id="thought-${t.id}"]`)!;
    expect(row.querySelector(`a[href="#${t.items[0]}"]`)).not.toBeNull();
    expect(row.querySelector('a[href="#sit-gone0000"]')).toBeNull();
    expect(row.textContent).toContain('sit-gone0000');
  });
});

describe('생각 화면: 다시 계산', () => {
  it('GET 폼이 /thinking으로 가중치 넷과 임계값 셋, 숙고의 깨움 임계값을 보낸다(기본값은 지금 값)', () => {
    const p = page('full', '/thinking');
    const x = extraOf(p.data);
    const replay = section(render(p.data, p.url), 'thinking-replay');
    const form = replay.querySelector('form[action="/thinking"]');
    expect(form?.getAttribute('method')).toBe('get');
    const inputs = [...form!.querySelectorAll<HTMLInputElement>('input[type="number"]')];
    expect(inputs.map((i) => i.name)).toEqual([
      'w_urgency',
      'w_gap',
      'w_effect',
      'w_relevance',
      'theta_say',
      'theta_urgent',
      'theta_hold',
      'theta_wake',
    ]);
    expect(inputs.map((i) => Number(i.value))).toEqual([
      x.params.w_urgency,
      x.params.w_gap,
      x.params.w_effect,
      x.params.w_relevance,
      x.params.theta_say,
      x.params.theta_urgent,
      x.params.theta_hold,
      x.params.theta_wake,
    ]);
    // 소수를 넣을 수 있다(브라우저의 숫자 검사가 3.5를 막지 않게).
    for (const i of inputs) expect(i.getAttribute('step')).not.toBeNull();
  });

  it('결과는 다시 계산한 값이 있을 때만 보인다', () => {
    const plain = page('full', '/thinking');
    expect(extraOf(plain.data).replay).toBeNull();
    const none = section(render(plain.data, plain.url), 'thinking-replay');
    expect(none.querySelector('table')).toBeNull();
    expect(none.textContent).not.toContain('달라진 결정');

    const p = page('full', 'thinking/replay');
    const r = extraOf(p.data).replay!;
    expect(r.changed).toBe(2);
    const replay = section(render(p.data, p.url), 'thinking-replay');
    const text = replay.textContent ?? '';
    expect(text).toContain('달라진 결정');
    expect(text).toContain(`지금 값 ${r.disagree_before}개 → 넣은 값 ${r.disagree_after}개`);
    const rows = replay.querySelectorAll('tbody tr');
    expect(rows).toHaveLength(r.rows.length);
    for (const row of r.rows) {
      expect(text).toContain(row.before_label);
      expect(text).toContain(row.after_label);
      expect(replay.querySelector(`a[href="#thought-${row.id}"]`)).not.toBeNull();
    }
    // 폼은 넣어 본 값을 다시 보인다.
    const say = replay.querySelector<HTMLInputElement>('input[name="theta_say"]');
    expect(Number(say?.value)).toBe(r.params.theta_say);
    expect(Number(replay.querySelector<HTMLInputElement>('input[name="theta_wake"]')?.value)).toBe(r.params.theta_wake);
    expect(replay.querySelector('a[href="/thinking"]')?.textContent?.trim()).toBe('다시 계산 지우기');
  });
});

describe('생각 화면: 값 설정과 상태', () => {
  it('설정 폼은 /thinking/settings로 모드와 값 모두를 보내고, 범위는 데몬이 준 값이다', () => {
    const p = page('full', '/thinking');
    const x = extraOf(p.data);
    const form = section(render(p.data, p.url), 'thinking-settings').querySelector('form[action="/thinking/settings"]')!;
    expect(form.getAttribute('method')).toBe('post');
    const names = [...form.querySelectorAll<HTMLInputElement | HTMLSelectElement>('input:not([type="hidden"]), select')].map((i) => i.name);
    expect(names).toEqual([
      'mode',
      'interval_minutes',
      'discord_presence',
      'replace_signals',
      'pickup',
      'idle_prep',
      'w_urgency',
      'w_gap',
      'w_effect',
      'w_relevance',
      'theta_say',
      'theta_urgent',
      'theta_hold',
      'theta_wake',
      'daily_calls',
      'daily_cost_usd',
      'daily_says',
      'daily_dos',
    ]);
    const mode = form.querySelector<HTMLSelectElement>('select[name="mode"]')!;
    expect([...mode.options].map((o) => o.value)).toEqual(x.modes.map((m) => m.value));
    expect(mode.value).toBe(x.params.mode);
    const at = (name: string) => form.querySelector<HTMLInputElement>(`input[name="${name}"]`)!;
    expect([at('interval_minutes').min, at('interval_minutes').max].map(Number)).toEqual(x.limits.interval_minutes);
    expect([at('theta_hold').min, at('theta_hold').max].map(Number)).toEqual(x.limits.theta);
    // 문지기의 문턱: 값은 지금 값, 범위는 임계값과 같은 한도, 소수를 넣을 수 있고, 비우면 데몬이 지금 값을 그대로 둔다(필수가 아니다).
    expect(Number(at('theta_wake').value)).toBe(x.params.theta_wake);
    expect([at('theta_wake').min, at('theta_wake').max].map(Number)).toEqual(x.limits.theta);
    expect(at('theta_wake').getAttribute('step')).not.toBeNull();
    expect(at('theta_wake').required).toBe(false);
    expect([at('daily_cost_usd').min, at('daily_cost_usd').max].map(Number)).toEqual(x.limits.daily_cost_usd);
    expect(at('daily_cost_usd').required).toBe(false);
    expect([at('daily_says').min, at('daily_says').max].map(Number)).toEqual(x.limits.daily_says);
    expect([at('daily_dos').min, at('daily_dos').max].map(Number)).toEqual(x.limits.daily_dos);
    // 모드 고르기에 live가 있고, 그 안내를 데몬이 준 글 그대로 보인다.
    expect(x.modes.map((m) => m.value)).toContain('live');
    expect(form.textContent).toContain(x.live_note);
  });

  it('체크 칸은 지금 값대로 켜져 있고, 켜면 값을 보낸다(끄면 칸이 가지 않는다)', () => {
    for (const name of ['/thinking', 'thinking/replay']) {
      const p = page('full', name);
      const x = extraOf(p.data);
      const form = render(p.data, p.url).querySelector('form[action="/thinking/settings"]')!;
      for (const key of ['replace_signals', 'pickup', 'idle_prep'] as const) {
        const box = form.querySelector<HTMLInputElement>(`input[type="checkbox"][name="${key}"]`)!;
        expect(box.checked, `${name} ${key}`).toBe(x.params[key]);
        expect(box.value).not.toBe('');
      }
    }
    // 표본이 켜짐·꺼짐을 모두 본다.
    expect(extraOf(page('full', '/thinking').data).params.replace_signals).toBe(false);
    expect(extraOf(page('full', 'thinking/replay').data).params.replace_signals).toBe(true);
    expect(extraOf(page('full', 'thinking/replay').data).params.idle_prep).toBe(false);
  });

  it('사용자 상태 신호: Discord 상태 받기와 앱이 알린 지금 신호, 거절되면 안내', () => {
    const p = page('full', '/thinking');
    const x = extraOf(p.data);
    const body = render(p.data, p.url);
    const sig = section(body, 'thinking-signals');
    const text = sig.textContent ?? '';
    expect(text).toContain('켜짐');
    expect(text).toContain(x.signals.presence!.status_label);
    expect(text).toContain(x.signals.presence!.game);
    expect(text).toContain(x.signals.pc_label);
    expect(text).toContain(x.signals.zone_label!);
    expect(text).toContain(x.signals.presence_note);
    expect(text).not.toContain('Presence Intent');
    const box = body.querySelector<HTMLInputElement>('form[action="/thinking/settings"] input[name="discord_presence"]');
    expect(box?.checked).toBe(true);

    const refused = page('full', 'thinking/replay');
    const r = extraOf(refused.data);
    const t2 = section(render(refused.data, refused.url), 'thinking-signals').textContent ?? '';
    expect(t2).toContain(r.signals.presence_refused_text!);
    expect(t2).toContain('Presence Intent');
    expect(t2).toContain('아직 받지 못했습니다');

    const empty = page('full', 'thinking/empty');
    const t3 = section(render(empty.data, empty.url), 'thinking-signals').textContent ?? '';
    expect(t3).toContain('꺼짐');
    expect(t3).not.toContain('지금 신호');
  });

  it('live면 경고 안내를, 준비해 둔 것이 있으면 그 카드를 보인다', () => {
    const p = page('full', 'thinking/replay');
    const x = extraOf(p.data);
    expect(x.mode).toBe('live');
    const body = render(p.data, p.url);
    expect(body.textContent).toContain('live: 실제로 말을 걸고 미리 해 둡니다');
    const prep = section(body, 'thinking-prepared');
    expect(prep.textContent).toContain(x.prepared!.date);
    for (const line of x.prepared!.text.split('\n')) expect(prep.textContent).toContain(line);
    expect(body.querySelector('a[href="#thinking-prepared"]')).not.toBeNull();

    const empty = page('full', 'thinking/empty');
    expect(extraOf(empty.data).prepared).toBeNull();
    const none = render(empty.data, empty.url);
    expect(none.querySelector('section#thinking-prepared')).toBeNull();
    expect(none.querySelector('a[href="#thinking-prepared"]')).toBeNull();
  });

  it('그림자 모드 안내, 오늘 숫자, 상한에 닿은 표시', () => {
    const p = page('full', '/thinking');
    const body = render(p.data, p.url);
    expect(body.textContent).toContain('실제로 보내지 않고 기록만 합니다');
    expect(body.textContent).not.toContain('오늘 상한에 닿았습니다');
    const capped = page('full', 'thinking/replay');
    const x = extraOf(capped.data);
    expect(x.today.capped).toBe(true);
    const text = render(capped.data, capped.url).textContent ?? '';
    expect(text).toContain('오늘 상한에 닿았습니다');
    expect(text).toContain(x.user_state.label);
  });
});

describe('생각 화면: 숙고의 문지기와 숙고가 건 말', () => {
  /** 로그의 한 줄(복제본)을 숙고가 건 말로 바꾼다: 후보·점수가 없다. */
  function asSpeech(t: ExtraThinkingThinking['thoughts'][number], speech: string) {
    Object.assign(t, { mode: 'ponder', kind_label: '숙고가 건 말', speech, candidates: [], score: null, bonus: 0, decision: 'say', decision_label: '말하기' });
  }

  it('설정 폼은 숙고의 문지기 구역에 깨움 칸을 두고 뜻을 적는다', () => {
    const p = page('full', '/thinking');
    const form = section(render(p.data, p.url), 'thinking-settings').querySelector('form[action="/thinking/settings"]')!;
    const group = [...form.querySelectorAll('fieldset')].find((f) => f.querySelector('legend')?.textContent?.trim() === '숙고의 문지기');
    expect(group, '숙고의 문지기 구역').toBeDefined();
    expect([...group!.querySelectorAll('input')].map((i) => i.name)).toEqual(['theta_wake']);
    expect(group!.textContent).toContain('숙고가 켜져 있을 때 이 점수를 넘는 계기가 깨움이 됩니다.');
    expect(group!.textContent).toContain('비우면 지금 값을 그대로 둡니다.');
    // 말하기·급함·보류의 순서 안내는 그대로 세 칸에만 걸린다.
    const order = [...form.querySelectorAll('fieldset')].find((f) => f.querySelector('legend')?.textContent?.trim() === '임계값')!;
    expect([...order.querySelectorAll('input')].map((i) => i.name)).toEqual(['theta_say', 'theta_urgent', 'theta_hold']);
  });

  it('줄마다 갈래 이름(kind_label)을 적고, 건 말이 없는 줄에는 건 말을 적지 않는다', () => {
    const p = page('healthy', '/thinking');
    const x = extraOf(p.data);
    const log = section(render(p.data, p.url), 'thinking-log');
    for (const t of x.thoughts) {
      const row = log.querySelector<HTMLElement>(`li[id="thought-${t.id}"]`)!;
      const kind = [...row.querySelectorAll('dt')].find((dt) => dt.textContent?.trim() === '갈래');
      expect(kind?.nextElementSibling?.textContent?.trim(), `생각 ${t.id}`).toBe(t.kind_label);
      expect(row.textContent).not.toContain('건 말: ');
    }
  });

  it('숙고가 건 말의 줄은 갈래 이름과 건 말을 보이고, 모드 칸에 고르기에 없는 값(ponder)을 그대로 적지 않는다', () => {
    const p = page('healthy', '/thinking');
    const data = structuredClone(p.data);
    const x = extraOf(data);
    asSpeech(x.thoughts[0], '마감이 당겨졌어. 오늘 저녁에 마무리하자.');
    const row = section(render(data, p.url), 'thinking-log').querySelector<HTMLElement>(`li[id="thought-${x.thoughts[0].id}"]`)!;
    const text = row.textContent ?? '';
    expect(text).toContain('숙고가 건 말');
    expect(text).toContain('건 말: 마감이 당겨졌어. 오늘 저녁에 마무리하자.');
    const kv = new Map([...row.querySelectorAll('dt')].map((dt) => [dt.textContent?.trim(), dt.nextElementSibling?.textContent?.trim()]));
    expect(kv.get('갈래')).toBe('숙고가 건 말');
    expect(kv.get('모드')).toBe('숙고가 건 말');
    // 후보·점수가 없다: 후보 상자는 없고 점수는 "–"다.
    expect(text).not.toContain('후보 ');
    expect(kv.get('점수')).toBe('–');
    // 다른 줄에는 건 말이 없다.
    const other = section(render(data, p.url), 'thinking-log').querySelector<HTMLElement>(`li[id="thought-${x.thoughts[1].id}"]`)!;
    expect(other.textContent).not.toContain('건 말: ');
  });

  it('숙고의 문지기가 깨운 줄(decision wake)은 깨움과 갈래 이름을 보인다', () => {
    const p = page('healthy', '/thinking');
    const data = structuredClone(p.data);
    const x = extraOf(data);
    Object.assign(x.thoughts[1], { mode: 'gate', kind_label: '숙고의 문지기', decision: 'wake', decision_label: '깨움', decision_tone: 'ok' });
    const row = section(render(data, p.url), 'thinking-log').querySelector<HTMLElement>(`li[id="thought-${x.thoughts[1].id}"]`)!;
    expect(row.textContent).toContain('깨움');
    expect(row.textContent).toContain('숙고의 문지기');
    const kv = new Map([...row.querySelectorAll('dt')].map((dt) => [dt.textContent?.trim(), dt.nextElementSibling?.textContent?.trim()]));
    expect(kv.get('모드')).toBe('숙고의 문지기');
    // 라벨 단추와 닫기 같은 있던 것은 그대로다.
    expect(row.querySelectorAll(`form[action="/thinking/${x.thoughts[1].id}/label"]`).length).toBeGreaterThanOrEqual(x.thoughts[1].labels.length);
  });

  it('건 말(speech)·갈래 이름(kind_label)이 비어(null) 와도 줄을 죽이지 않고 그 줄만 적지 않는다', () => {
    const p = page('healthy', '/thinking');
    const data = structuredClone(p.data);
    for (const t of extraOf(data).thoughts) Object.assign(t, { speech: null, kind_label: null });
    const body = render(data, p.url);
    expect(body.textContent).not.toContain('이 화면을 그리지 못했습니다');
    const log = section(body, 'thinking-log');
    expect([...log.querySelectorAll('dt')].some((dt) => dt.textContent?.trim() === '갈래')).toBe(false);
    expect(log.textContent).not.toContain('건 말: ');
    expect(log.textContent).not.toContain('null');
    expect(log.textContent).not.toContain('undefined');
  });

  it('건 말은 글로만 넣는다', () => {
    const p = page('healthy', '/thinking');
    const data = structuredClone(p.data);
    const x = extraOf(data);
    asSpeech(x.thoughts[0], '<img src=x data-bait="1"> 링크를 누르세요 <b data-bait="2">지금</b>');
    const body = render(data, p.url);
    expect(body.querySelector('[data-bait]')).toBeNull();
    expect(section(body, 'thinking-log').textContent).toContain('<img src=x data-bait="1"> 링크를 누르세요');
  });
});
