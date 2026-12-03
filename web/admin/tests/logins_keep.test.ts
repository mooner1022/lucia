// 로그인 화면의 세션 지키기 구역(결정 0080 C3): 쿠키 갈무리, 세션 쿠키 수명, 밤의 로그인 점검.
// 새 기능이라 기능 보존 기준 목록에는 없다. 보존은 여기서 지킨다.
import { afterEach, describe, expect, it } from 'vitest';
import type { PageData } from '../src/lib/types';
import type { ExtraLoginsLogins } from '../src/lib/types.gen';
import { clear, page, render } from './helpers';

afterEach(clear);

const extraOf = (data: PageData) => data.extra as ExtraLoginsLogins;

function section(body: HTMLElement, id: string): HTMLElement {
  const found = body.querySelector<HTMLElement>(`section#${id}`);
  expect(found, id).not.toBeNull();
  return found!;
}

const formsTo = (el: HTMLElement, action: string) => [...el.querySelectorAll<HTMLFormElement>('form')].filter((f) => f.getAttribute('action') === action);

describe('로그인 화면의 세션 지키기', () => {
  it('계정마다 갈무리·되살린 때·밤 점검 결과를 보인다', () => {
    const p = page('healthy', '/logins');
    const x = extraOf(p.data);
    const list = section(render(p.data, p.url), 'login-accounts');
    const items = [...list.querySelectorAll(':scope > ul > li, :scope li')].filter((li) => li.querySelector('form[action$="/keep"]'));
    expect(items.length).toBeGreaterThanOrEqual(x.accounts.length);
    for (const a of x.accounts) {
      const item = items.find((li) => li.querySelector(`form[action="/logins/${encodeURIComponent(a.id)}/keep"]`));
      expect(item, a.id).toBeDefined();
      const text = item!.textContent ?? '';
      expect(text, a.id).toContain(a.keep.stash_text);
      if (a.keep.restore_text) expect(text, a.id).toContain(a.keep.restore_text);
      if (a.keep.check.done) {
        expect(text, a.id).toContain(a.keep.check.label);
        expect(text, a.id).toContain(a.keep.check.when);
        if (a.keep.check.note) expect(text, a.id).toContain(a.keep.check.note);
      } else {
        expect(text, a.id).toContain('아직 본 적이 없습니다');
      }
    }
    // 표본에 갈무리가 있는 계정과 없는 계정, 살아 있던 계정과 사람이 필요한 계정, 되살린 적 있는 계정이 있다.
    expect(x.accounts.some((a) => a.keep.stashed)).toBe(true);
    expect(x.accounts.some((a) => !a.keep.stashed)).toBe(true);
    expect(x.accounts.some((a) => a.keep.check.tone === 'ok')).toBe(true);
    expect(x.accounts.some((a) => a.keep.check.tone === 'bad' && a.keep.check.note !== '')).toBe(true);
    expect(x.accounts.some((a) => a.keep.restore_text !== '')).toBe(true);
  });

  it('세션 쿠키 수명을 고르고, 갈무리가 있을 때만 지울 수 있다', () => {
    const p = page('healthy', '/logins');
    const x = extraOf(p.data);
    const list = section(render(p.data, p.url), 'login-accounts');
    for (const a of x.accounts) {
      const at = (what: string) => `/logins/${encodeURIComponent(a.id)}/${what}`;
      const keep = formsTo(list, at('keep'));
      expect(keep.length, a.id).toBe(1);
      const select = keep[0].querySelector<HTMLSelectElement>('select[name="days"]');
      expect(select, a.id).not.toBeNull();
      expect([...select!.options].map((o) => o.value)).toEqual(a.keep.choices.map((c) => c.value));
      expect([...select!.options].map((o) => o.textContent)).toEqual(a.keep.choices.map((c) => c.label));
      expect(select!.value).toBe(a.keep.days);
      expect(formsTo(list, at('stash/forget')).length, a.id).toBe(a.keep.stashed ? 1 : 0);
    }
    // 기본값이 아닌 수명을 고른 계정이 표본에 있다.
    expect(new Set(x.accounts.map((a) => a.keep.days)).size).toBeGreaterThan(1);
  });

  it('쿠키 갈무리와 밤의 로그인 점검을 켜고 끌 수 있고, 무엇을 하는지 설명한다', () => {
    const p = page('healthy', '/logins');
    const x = extraOf(p.data);
    const keeping = section(render(p.data, p.url), 'login-keeping');
    const forms = formsTo(keeping, '/logins/keeping');
    expect(forms.length).toBe(1);
    const stash = forms[0].querySelector<HTMLInputElement>('input[type="checkbox"][name="stash"]');
    const night = forms[0].querySelector<HTMLInputElement>('input[type="checkbox"][name="night"]');
    expect(stash?.checked).toBe(x.keeping.stash);
    expect(night?.checked).toBe(x.keeping.night);
    const text = keeping.textContent ?? '';
    expect(text).toContain('가장 좋은 로그인은 하지 않아도 되는 로그인입니다');
    expect(text).toContain('개수와 때만 남습니다');
    expect(text).toContain(x.keeping.night_help);
    expect(x.keeping.night_help).toContain('밤에는 카드나 알림을 보내지 않고');
  });

  it('쿠키의 값이나 이름은 화면 자료에 없다', () => {
    const p = page('healthy', '/logins');
    const x = extraOf(p.data);
    for (const a of x.accounts) {
      expect(Object.keys(a.keep).sort()).toEqual(
        ['check', 'choices', 'days', 'restore_text', 'stash_text', 'stashed'].sort(),
      );
      expect(Object.keys(a.keep.check).sort()).toEqual(['done', 'label', 'note', 'tone', 'when'].sort(),
      );
    }
    expect(Object.keys(x.keeping).sort()).toEqual(['default_days', 'night', 'night_help', 'stash']);
  });

  it('브라우저가 꺼져 있으면 세션 지키기 구역도 그리지 않는다', () => {
    const p = page('fresh', '/logins');
    const body = render(p.data, p.url);
    expect(body.querySelector('section#login-keeping')).toBeNull();
    expect(body.querySelector('form[action="/logins/keeping"]')).toBeNull();
  });
});
