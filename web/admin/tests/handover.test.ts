// 화면 넘겨받기(결정 0017)와 그 뒤의 C4(결정 0080): 누르기 방식 고르기, 끌기 대기, 저장된 값 넣기, [연장], 순서 남기기.
// 개편 전 화면에 없던 기능이라 기능 보존 기준 목록(parity_baseline.txt)에는 없다. 새 기능의 보존은 여기서 지킨다.
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { PageData } from '../src/lib/types';
import type { ExtraBrowserHandover } from '../src/lib/types.gen';
import Screen from '../src/ui/Screen.svelte';
import { clear, page, render } from './helpers';

afterEach(() => {
  clear();
  vi.unstubAllGlobals();
  document.body.innerHTML = '';
});

const extraOf = (data: PageData) => data.extra as ExtraBrowserHandover;

/** 시험 데이터: handover/active는 누르기, handover/auto는 끌기(시작점을 누른 뒤)·자동 새로 고침·레시피 남기는 중. */
function draw(name: 'active' | 'auto' | 'idle', patch?: (x: ExtraBrowserHandover) => void): { body: HTMLElement; x: ExtraBrowserHandover } {
  const p = page('healthy', `handover/${name}`);
  const data = structuredClone(p.data);
  if (patch) patch(extraOf(data));
  return { body: render(data, p.url), x: extraOf(data) };
}

const formsTo = (el: ParentNode, action: string) =>
  [...el.querySelectorAll<HTMLFormElement>('form')].filter((f) => f.getAttribute('action') === action);
const hidden = (form: HTMLFormElement) =>
  Object.fromEntries([...form.querySelectorAll<HTMLInputElement>('input[type=hidden]')].map((i) => [i.name, i.value]));
/** 폼 하나가 보낼 숨은 값 가운데 `kind`가 같은 것들. */
const actForms = (body: HTMLElement, kind: string) =>
  formsTo(body, '/browser/handover/act').filter((f) => hidden(f).kind === kind);

describe('누르기 방식 고르기', () => {
  it('방식마다 링크가 있고 고른 것이 지금 칸으로 표시된다(자동 새로 고침이 켜져 있으면 auto=1이 붙는다)', () => {
    const { body, x } = draw('active');
    const nav = body.querySelector<HTMLElement>('nav[aria-label="누르기 방식"]');
    expect(nav).not.toBeNull();
    const links = [...nav!.querySelectorAll<HTMLAnchorElement>('a')];
    expect(links.map((a) => a.textContent?.trim())).toEqual(x.modes.map((m) => m.label));
    expect(links.map((a) => a.getAttribute('href'))).toEqual(
      x.modes.map((m) => `/browser/handover?tab=${x.tab}&mode=${m.key}`),
    );
    expect(links.filter((a) => a.getAttribute('aria-current') === 'page').map((a) => a.textContent?.trim())).toEqual(['누르기']);
    expect(body.textContent).toContain(x.mode_hint);

    const auto = draw('auto');
    const autoLinks = [...auto.body.querySelectorAll<HTMLAnchorElement>('nav[aria-label="누르기 방식"] a')];
    expect(autoLinks.map((a) => a.getAttribute('href'))).toEqual(
      auto.x.modes.map((m) => `/browser/handover?tab=${auto.x.tab}&mode=${m.key}&auto=1`),
    );
    expect(autoLinks.filter((a) => a.getAttribute('aria-current') === 'page').map((a) => a.textContent?.trim())).toEqual(['끌기']);
    expect(auto.body.textContent).toContain(auto.x.mode_hint);
  });

  it('그림을 누르면 고른 방식(kind)으로 간다. 누르기일 때는 mode를 보내지 않고, 다른 방식이면 모든 폼이 mode를 싣는다', () => {
    const { body } = draw('active');
    const press = formsTo(body, '/browser/handover/act').find((f) => f.querySelector('input[type=image][name=at]'))!;
    expect(hidden(press)).toEqual({ tab: 'qz-tab-one', kind: 'click' });
    for (const f of formsTo(body, '/browser/handover/act')) expect('mode' in hidden(f), hidden(f).kind).toBe(false);

    for (const [mode, kind] of [['hold', 'hold'], ['right_click', 'right_click'], ['drag', 'drag']] as const) {
      const d = draw('active', (x) => {
        x.mode = mode;
        x.modes = x.modes.map((m) => ({ ...m, selected: m.key === mode }));
      });
      const forms = formsTo(d.body, '/browser/handover/act');
      const image = forms.find((f) => f.querySelector('input[type=image][name=at]'))!;
      expect(hidden(image), mode).toEqual({ tab: 'qz-tab-one', kind, mode });
      // 글 넣기·키·스크롤·넣기도 같은 방식을 이어 가게 한다.
      expect(forms.length).toBeGreaterThan(8);
      for (const f of forms) expect(hidden(f).mode, `${mode}: ${hidden(f).kind}`).toBe(mode);
    }
  });

  it('키 단추는 데몬이 준 목록 그대로다(←, →, Home, End 포함)', () => {
    const { body } = draw('active');
    const keys = actForms(body, 'key').map((f) => [hidden(f).key, f.querySelector('button')?.textContent?.trim()]);
    expect(keys).toEqual([
      ['enter', 'Enter'],
      ['tab', 'Tab'],
      ['backspace', '⌫'],
      ['escape', 'Esc'],
      ['up', '↑'],
      ['down', '↓'],
      ['left', '←'],
      ['right', '→'],
      ['home', 'Home'],
      ['end', 'End'],
    ]);
    expect(actForms(body, 'scroll').map((f) => hidden(f).dy)).toEqual(['-600', '600']);
  });
});

describe('끌기: 끝점을 기다리는 중', () => {
  it('안내와 [그만두기]를 보이고, 시작점이 없으면 보이지 않는다', () => {
    const { body, x } = draw('auto');
    expect(x.drag).not.toBeNull();
    const callout = body.querySelector('[role="status"]');
    expect(callout?.textContent).toContain(x.drag!.hint);
    const cancel = actForms(body, 'drag_cancel');
    expect(cancel).toHaveLength(1);
    expect(hidden(cancel[0])).toEqual({ tab: 'qz-tab-one', kind: 'drag_cancel', mode: 'drag' });
    expect(cancel[0].querySelector('button')?.textContent?.trim()).toBe('그만두기');

    const idle = draw('active');
    expect(idle.x.drag).toBeNull();
    expect(actForms(idle.body, 'drag_cancel')).toHaveLength(0);
    expect(idle.body.textContent).not.toContain('끝점을 누르세요');
  });
});

describe('저장된 값 넣기', () => {
  it('데몬이 준 단추마다 폼이 있고, 값은 화면에 오지 않는다', () => {
    const { body, x } = draw('active');
    const forms = actForms(body, 'fill');
    expect(forms.map((f) => [hidden(f).fill, f.querySelector('button')?.textContent?.trim()])).toEqual(
      x.fill!.buttons.map((b) => [b.kind, b.label]),
    );
    expect(forms.map((f) => hidden(f).fill)).toEqual(['username', 'password', 'code']);
    for (const f of forms) expect(hidden(f).tab).toBe('qz-tab-one');
    expect(body.textContent).toContain(x.fill!.note);
    // 비밀번호나 값을 넣는 칸은 없다(글 넣기 칸 하나뿐).
    expect(body.querySelector('input[type=password]')).toBeNull();
    expect(body.querySelectorAll('input[type=text]')).toHaveLength(1);
  });

  it('단추 수가 줄면 그만큼만 보이고, fill이 null이면 구역이 없다', () => {
    const two = draw('auto');
    expect(actForms(two.body, 'fill').map((f) => hidden(f).fill)).toEqual(['username', 'password']);
    expect([...two.body.querySelectorAll('legend')].map((l) => l.textContent)).toContain('저장된 값 넣기');
    const none = draw('active', (x) => {
      x.fill = null;
    });
    expect(actForms(none.body, 'fill')).toHaveLength(0);
    expect([...none.body.querySelectorAll('legend')].map((l) => l.textContent)).not.toContain('저장된 값 넣기');
  });
});

describe('연장', () => {
  it('할 수 있으면 [연장]과 안내가 보이고, 못 하면 안내만 보인다', () => {
    const { body, x } = draw('active');
    const extend = formsTo(body, '/browser/handover/extend');
    expect(extend).toHaveLength(1);
    expect(extend[0].querySelector('button')?.textContent?.trim()).toBe(x.extend.label);
    expect(body.textContent).toContain(x.extend.note);

    const no = draw('auto');
    expect(no.x.extend.can).toBe(false);
    expect(formsTo(no.body, '/browser/handover/extend')).toHaveLength(0);
    expect(no.body.textContent).toContain(no.x.extend.note);
  });

  it('끝내기·자동 새로 고침·화면 새로 고침 같은 있던 단추는 그대로다', () => {
    const { body } = draw('active');
    expect(formsTo(body, '/browser/handover/end')).toHaveLength(1);
    const hrefs = [...body.querySelectorAll<HTMLAnchorElement>('a')].map((a) => a.getAttribute('href'));
    expect(hrefs).toContain('/browser/handover?tab=qz-tab-one&auto=1');
    expect(hrefs).toContain('/browser/handover?tab=qz-tab-one');
  });
});

describe('순서를 레시피 초안으로 남기기', () => {
  it('꺼져 있으면 계정 고르기와 [켜기]를 보인다(켜기 값은 on=1)', () => {
    const { body, x } = draw('active');
    expect(x.record.on).toBe(false);
    const forms = formsTo(body, '/browser/handover/record');
    expect(forms).toHaveLength(1);
    expect(hidden(forms[0])).toEqual({ tab: 'qz-tab-one', on: '1' });
    const select = forms[0].querySelector('select')!;
    expect(select.name).toBe('account');
    expect([...select.options].map((o) => [o.value, o.textContent])).toEqual(x.record.choices.map((c) => [c.id, c.name]));
    expect(forms[0].querySelector('button')?.textContent?.trim()).toBe('켜기');
    expect(body.querySelector('section#handover-record h2')?.textContent).toBe(x.record.label);
    expect(body.textContent).toContain(x.record.help);
    // 켜지 않았으면 예전 그대로 "누른 자리는 기록하지 않습니다"가 보인다.
    expect(body.textContent).toContain('넣은 글과 누른 자리는 기록하지 않습니다');
  });

  it('계정 선택지가 없으면 켜기 폼을 보이지 않는다', () => {
    const { body } = draw('active', (x) => {
      x.record.choices = [];
    });
    expect(formsTo(body, '/browser/handover/record')).toHaveLength(0);
  });

  it('켜져 있으면 계정·적은 내용을 보이고 [끄기]만 둔다(on을 보내지 않는다)', () => {
    const { body, x } = draw('auto');
    expect(x.record.on).toBe(true);
    const sec = body.querySelector<HTMLElement>('section#handover-record')!;
    expect(sec.textContent).toContain(x.record.account_name!);
    for (const note of x.record.notes) expect(sec.textContent).toContain(note);
    const forms = formsTo(body, '/browser/handover/record');
    expect(forms).toHaveLength(1);
    expect(hidden(forms[0])).toEqual({ tab: 'qz-tab-one', account: 'qz-hand-account' });
    expect(forms[0].querySelector('button')?.textContent?.trim()).toBe('끄기');
    expect(forms[0].querySelector('select')).toBeNull();
    // 남기는 중에는 "누른 자리는 기록하지 않습니다"라고 말하지 않는다.
    expect(body.textContent).not.toContain('넣은 글과 누른 자리는 기록하지 않습니다');
    expect(body.textContent).toContain('레시피 초안에만 적습니다');
  });
});

describe('넘겨받는 중이 아닐 때', () => {
  it('시작 단추만 있고 새 구역은 없다', () => {
    const { body } = draw('idle');
    expect(formsTo(body, '/browser/handover/start')).toHaveLength(1);
    for (const action of ['/browser/handover/act', '/browser/handover/extend', '/browser/handover/record']) {
      expect(formsTo(body, action), action).toHaveLength(0);
    }
    expect(body.querySelector('nav[aria-label="누르기 방식"]')).toBeNull();
    expect(body.querySelector('section#handover-record')).toBeNull();
  });
});

describe('Screen: 끌기 시작점 표지', () => {
  function stubNatural(width: number, height: number) {
    class FakeImage {
      src = '';
      naturalWidth = width;
      naturalHeight = height;
    }
    vi.stubGlobal('Image', FakeImage);
  }
  async function put(mark: { x: number; y: number } | null): Promise<HTMLElement> {
    const target = document.createElement('div');
    document.body.append(target);
    const component = mount(Screen, {
      target,
      props: { action: '/browser/handover/act', src: '/browser/handover/frame/t.jpg?v=1', alt: '원격 화면', fields: { tab: 't', kind: 'drag' }, mark },
    });
    void component;
    await new Promise((resolve) => setTimeout(resolve, 0));
    flushSync();
    return target;
  }

  it('표지를 원래 그림의 좌표에서 비율(%)로 놓는다. 장식이라 보조 기술에는 숨긴다', async () => {
    stubNatural(1280, 800);
    const root = await put({ x: 320, y: 200 });
    const pin = root.querySelector<HTMLElement>('.pin')!;
    expect(pin).not.toBeNull();
    expect(pin.getAttribute('aria-hidden')).toBe('true');
    expect(pin.style.left).toBe('25%');
    expect(pin.style.top).toBe('25%');
    // 표지는 누름을 가로채지 않는다(그림의 폼이 그대로 하나다).
    expect(root.querySelectorAll('input[type=image]')).toHaveLength(1);
  });

  it('그림 밖의 좌표는 가장자리로 붙이고, 표지가 없으면 그리지 않는다', async () => {
    stubNatural(1280, 800);
    const root = await put({ x: 5000, y: -10 });
    const pin = root.querySelector<HTMLElement>('.pin')!;
    expect(pin.style.left).toBe('100%');
    expect(pin.style.top).toBe('0%');
    unmountAll();
    const none = await put(null);
    expect(none.querySelector('.pin')).toBeNull();
  });

  function unmountAll() {
    document.body.innerHTML = '';
  }
});
