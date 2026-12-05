// 로그인 화면(결정 0080): 로그인 계정, 로그인 영역, 세션 상태.
// 개편 전 화면에 없던 기능이라 기능 보존 기준 목록(parity_baseline.txt)에는 없다. 새 기능의 보존은 여기서 지킨다.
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

describe('로그인 화면', () => {
  it('메뉴의 연결 묶음에 있고 지금 화면으로 표시된다', () => {
    // 결정 0083: 연결 카테고리의 "로그인" 탭.
    const p = page('healthy', '/logins');
    const body = render(p.data, p.url);
    expect(body.querySelector('nav[aria-label="주 메뉴"] a[aria-current="true"]')?.getAttribute('href')).toBe('/connections');
    const link = body.querySelector('nav[aria-label="연결의 화면"] a[aria-current="page"]');
    expect(link?.getAttribute('href')).toBe('/logins');
    expect(link?.textContent).toContain('로그인');
    expect(body.querySelector('h1')?.textContent).toBe('로그인');
  });

  it('계정마다 이름·상태·저장·마지막 로그인·영역을 보인다', () => {
    const p = page('healthy', '/logins');
    const x = extraOf(p.data);
    const list = section(render(p.data, p.url), 'login-accounts');
    const items = [...list.querySelectorAll('li')].filter((li) => li.querySelector('dl'));
    expect(items.length).toBe(x.accounts.length);
    x.accounts.forEach((a, i) => {
      const text = items[i].textContent ?? '';
      for (const v of [a.name, a.state_label, a.saved_text, a.realm_rule, a.marked_text]) expect(text, a.id).toContain(v);
      if (a.state_note) expect(text, a.id).toContain(a.state_note);
      if (a.last_login) expect(text, a.id).toContain(a.last_login);
      else expect(text, a.id).toContain('없음');
      for (const host of a.realm) expect(text, a.id).toContain(host);
    });
    // 표본에 로그인된 계정과 사람이 필요한 계정, 확인한 영역 호스트와 이름표가 모두 있다(위 검사가 헛돌지 않게).
    expect(x.accounts.some((a) => a.state === 'ok')).toBe(true);
    expect(x.accounts.some((a) => a.state === 'needs_human' && a.state_note !== '')).toBe(true);
    expect(x.accounts.some((a) => a.realm.length > 0)).toBe(true);
    expect(x.accounts.some((a) => a.label !== '')).toBe(true);
  });

  it('이름표, 영역에 넣기·빼기, 로그인됨으로 표시, 잊기를 보낼 수 있다', () => {
    const p = page('healthy', '/logins');
    const x = extraOf(p.data);
    const list = section(render(p.data, p.url), 'login-accounts');
    for (const a of x.accounts) {
      const at = (what: string) => `/logins/${encodeURIComponent(a.id)}/${what}`;
      const label = formsTo(list, at('label'));
      expect(label.length, a.id).toBe(1);
      const input = label[0].querySelector<HTMLInputElement>('input[name="label"]');
      expect(input?.value).toBe(a.label);
      expect(input?.maxLength).toBe(x.limits.label);
      const add = formsTo(list, at('realm'));
      expect(add.length, a.id).toBe(1);
      expect(add[0].querySelector<HTMLInputElement>('input[name="host"]')?.required).toBe(true);
      const remove = formsTo(list, at('realm/remove'));
      expect(remove.map((f) => f.querySelector<HTMLInputElement>('input[name="host"]')?.value).sort()).toEqual([...a.realm].sort());
      expect(formsTo(list, at('confirm')).length, a.id).toBe(a.can_confirm ? 1 : 0);
      expect(formsTo(list, at('forget')).length, a.id).toBe(a.can_forget ? 1 : 0);
    }
    expect(x.accounts.some((a) => a.can_confirm)).toBe(true);
    expect(x.accounts.some((a) => !a.can_confirm)).toBe(true);
    // 비밀번호를 넣는 칸은 이 화면에 없다(입력 링크나 카드로만 받는다).
    expect(list.querySelector('input[type="password"]')).toBeNull();
  });

  it('로그인 영역이 무엇인지와 사이트 위임과의 관계를 설명한다', () => {
    const p = page('healthy', '/logins');
    const how = section(render(p.data, p.url), 'login-how');
    expect(how.textContent).toContain('비밀번호를 넣지 않고 멈추고');
    expect(how.textContent).toContain('사람 없이 다시 로그인');
    expect(how.querySelector('a[href="/browser#grants"]')).not.toBeNull();
  });

  it('브라우저가 꺼져 있으면 그렇다고 알리고 계정 구역을 그리지 않는다', () => {
    const p = page('fresh', '/logins');
    expect(extraOf(p.data).enabled).toBe(false);
    const body = render(p.data, p.url);
    expect(body.textContent).toContain('브라우저가 꺼져 있습니다');
    expect(body.querySelector('section#login-accounts')).toBeNull();
    expect(body.querySelector('form[action^="/logins/"]')).toBeNull();
  });

  it('브라우저의 저장된 로그인은 이 탭에 함께 있고 브라우저 탭에는 없다(결정 0083)', () => {
    const b = page('healthy', '/browser');
    expect(render(b.data, b.url).querySelector('section#logins')).toBeNull();
    clear();
    const p = page('healthy', '/logins');
    const body = render(p.data, p.url);
    expect(section(body, 'logins').querySelector('a[href="/logins"]')).not.toBeNull();
    expect(body.querySelector('section#login-accounts')).not.toBeNull();
  });
});

// 2단계 수단(결정 0080, C2-나): 계정마다 순서·메일 발신자·TOTP 비밀. TOTP 비밀은 쓰기만 되고 들어 있는지만 보인다.
describe('로그인 화면의 2단계 수단', () => {
  it('계정마다 고른 순서·발신자·TOTP 상태와 알림 글을 보인다', () => {
    const p = page('healthy', '/logins');
    const x = extraOf(p.data);
    const body = render(p.data, p.url);
    const sec = section(body, 'login-factors');
    const text = sec.textContent ?? '';
    for (const note of x.factor_notes) expect(text).toContain(note);
    expect(x.factor_notes.length).toBe(2);
    const items = [...sec.querySelectorAll('li')].filter((li) => li.querySelector('form'));
    expect(items.length).toBe(x.accounts.length);
    x.accounts.forEach((a, i) => {
      const t = items[i].textContent ?? '';
      for (const v of [a.name, a.factors.order_label, a.factors.totp_text, a.factors.mail_text]) expect(t, a.id).toContain(v);
    });
    // 표본에 TOTP가 든 계정과 카드만인 계정이 모두 있다(위 검사가 헛돌지 않게).
    expect(x.accounts.some((a) => a.factors.totp)).toBe(true);
    expect(x.accounts.some((a) => a.factors.order === 'card' && !a.factors.totp)).toBe(true);
  });

  it('순서·발신자를 보내고, TOTP 비밀은 암호 칸으로 쓰기만 하며, 들어 있으면 지울 수 있다', () => {
    const p = page('healthy', '/logins');
    const x = extraOf(p.data);
    const sec = section(render(p.data, p.url), 'login-factors');
    for (const a of x.accounts) {
      const at = (what: string) => `/logins/${encodeURIComponent(a.id)}/${what}`;
      const order = formsTo(sec, at('factors'));
      expect(order.length, a.id).toBe(1);
      const select = order[0].querySelector<HTMLSelectElement>('select[name="order"]');
      expect([...select!.options].map((o) => o.value)).toEqual(x.factor_orders.map((o) => o.value));
      expect(select!.value).toBe(a.factors.order);
      const sender = order[0].querySelector<HTMLInputElement>('input[name="mail_sender"]');
      expect(sender?.value).toBe(a.factors.mail_sender);
      expect(sender?.maxLength).toBe(x.limits.mail_sender);
      const totp = formsTo(sec, at('totp'));
      expect(totp.length, a.id).toBe(1);
      const secret = totp[0].querySelector<HTMLInputElement>('input[name="secret"]');
      expect(secret?.type).toBe('password');
      expect(secret?.value).toBe('');
      expect(secret?.required).toBe(true);
      expect(secret?.getAttribute('autocomplete')).toBe('off');
      expect(formsTo(sec, at('totp/remove')).length, a.id).toBe(a.factors.totp ? 1 : 0);
    }
    // 계정 구역에는 여전히 비밀 칸이 없다.
    expect(section(render(p.data, p.url), 'login-accounts').querySelector('input[type="password"]')).toBeNull();
  });

  it('브라우저가 꺼져 있으면 2단계 수단 구역도 그리지 않는다', () => {
    const p = page('fresh', '/logins');
    expect(render(p.data, p.url).querySelector('section#login-factors')).toBeNull();
  });
});

// 레시피 구역(결정 0080 C2): 이름표·출처·단계의 글·실패 글과 [다시 써 보기]·[레시피 지우기]. 글은 서버가 준다.
describe('로그인 화면의 레시피', () => {
  it('계정마다 레시피의 이름표·출처·단계·때·실패 글을 보인다', () => {
    const p = page('healthy', '/logins');
    const x = extraOf(p.data);
    const list = section(render(p.data, p.url), 'login-accounts');
    const items = [...list.querySelectorAll('li')].filter((li) => li.querySelector('dl'));
    x.accounts.forEach((a, i) => {
      const text = items[i].textContent ?? '';
      const r = a.recipe;
      for (const v of [r.badge, r.summary, r.source_label, r.approved_when, r.last_ok, r.last_fail, r.fail_text, r.fail_note, ...r.lines]) {
        if (v) expect(text, a.id).toContain(v);
      }
    });
    // 표본에 쓰는 중인 내장 레시피와 확인이 필요한 Lucia의 레시피가 있다(위 검사가 헛돌지 않게).
    expect(x.accounts.some((a) => a.recipe.has && !a.recipe.can_retry && a.recipe.lines.length > 0)).toBe(true);
    expect(x.accounts.some((a) => a.recipe.can_retry && a.recipe.fail_note !== '')).toBe(true);
  });

  it('[다시 써 보기]는 확인이 필요할 때만, [레시피 지우기]는 레시피가 있을 때만 보낼 수 있다', () => {
    const p = page('healthy', '/logins');
    const x = extraOf(p.data);
    const list = section(render(p.data, p.url), 'login-accounts');
    for (const a of x.accounts) {
      const at = (what: string) => `/logins/${encodeURIComponent(a.id)}/${what}`;
      expect(formsTo(list, at('recipe/retry')).length, a.id).toBe(a.recipe.can_retry ? 1 : 0);
      expect(formsTo(list, at('recipe/delete')).length, a.id).toBe(a.recipe.has ? 1 : 0);
      if (a.recipe.has) expect(list.textContent).toContain(a.recipe.delete_question);
    }
  });
});

// 로그인 수단과 승인 대기(결정 0080 C4-가): 다른 계정으로 로그인하는 길과 다른 기기의 승인을 기다리는 중. 글은 서버가 준다.
describe('로그인 화면의 로그인 수단과 승인 대기', () => {
  it('계정마다 로그인 수단의 글을 보이고, 승인을 기다리는 계정은 남은 시간 글을 보인다', () => {
    const p = page('healthy', '/logins');
    const x = extraOf(p.data);
    const body = render(p.data, p.url);
    const list = section(body, 'login-accounts');
    const items = [...list.querySelectorAll('li')].filter((li) => li.querySelector('dl'));
    x.accounts.forEach((a, i) => {
      const text = items[i].textContent ?? '';
      expect(text, a.id).toContain(a.login_via.via_text);
      if (a.login_via.waiting) {
        expect(a.login_via.waiting_text, a.id).not.toBe('');
        expect(text, a.id).toContain(a.login_via.waiting_text);
      } else {
        expect(text, a.id).not.toContain('승인 기다리는 중');
      }
    });
    const via = section(body, 'login-via');
    for (const a of x.accounts) expect(via.textContent, a.id).toContain(a.login_via.via_text);
    // 표본에 승인을 기다리는 계정과 다른 계정으로 로그인하는 계정이 있다(위 검사가 헛돌지 않게).
    expect(x.accounts.some((a) => a.login_via.waiting && a.login_via.waiting_text.includes('남은'))).toBe(true);
    expect(x.accounts.some((a) => a.login_via.via !== null)).toBe(true);
    expect(x.accounts.some((a) => a.login_via.via === null)).toBe(true);
  });

  it('수단 고르기는 서버가 준 선택지만 보내고, 지금 값이 골라져 있다', () => {
    const p = page('healthy', '/logins');
    const x = extraOf(p.data);
    const via = section(render(p.data, p.url), 'login-via');
    for (const a of x.accounts) {
      const forms = formsTo(via, `/logins/${encodeURIComponent(a.id)}/via`);
      const editable = a.login_via.via_locked_text === '' && a.login_via.via_choices.length > 1;
      expect(forms.length, a.id).toBe(editable ? 1 : 0);
      if (!editable) continue;
      const select = forms[0].querySelector<HTMLSelectElement>('select[name="via"]');
      expect(select, a.id).not.toBeNull();
      expect([...select!.options].map((o) => o.value)).toEqual(a.login_via.via_choices.map((c) => c.value));
      expect([...select!.options].map((o) => o.textContent)).toEqual(a.login_via.via_choices.map((c) => c.label));
      // 첫 선택지는 아이디·비밀번호(빈 값)이고, 지금 수단이 없으면 그것이 골라져 있다.
      expect(select!.options[0].value).toBe('');
      expect(select!.value).toBe(a.login_via.via ?? '');
      expect(forms[0].querySelector('button[type="submit"]'), a.id).not.toBeNull();
    }
    // 수단 때문에 비밀을 받는 칸은 생기지 않는다.
    expect(via.querySelector('input[type="password"]')).toBeNull();
    // 표본에 고칠 수 있는 계정과 다른 계정이 수단으로 쓰고 있어 고칠 수 없는 계정이 모두 있다.
    expect(x.accounts.some((a) => a.login_via.via_locked_text === '' && a.login_via.via_choices.length > 1)).toBe(true);
    expect(x.accounts.some((a) => a.login_via.via_locked_text !== '')).toBe(true);
  });

  it('수단으로 쓰이는 계정은 까닭을 보이고 고르기를 주지 않는다', () => {
    const p = page('healthy', '/logins');
    const x = extraOf(p.data);
    const via = section(render(p.data, p.url), 'login-via');
    const lines = [...via.querySelectorAll('li')];
    expect(lines.length).toBe(x.accounts.length);
    x.accounts.forEach((a, i) => {
      const text = lines[i].textContent ?? '';
      if (a.login_via.via_locked_text) expect(text, a.id).toContain(a.login_via.via_locked_text);
      else expect(text, a.id).not.toContain('로그인할 수 없습니다');
      expect(lines[i].querySelectorAll('form').length, a.id).toBe(a.login_via.via_locked_text ? 0 : 1);
    });
  });

  it('경고 글은 구역에 한 번, 다른 계정으로 로그인하는 계정의 줄에 한 번씩 보인다', () => {
    const p = page('healthy', '/logins');
    const x = extraOf(p.data);
    const body = render(p.data, p.url);
    const via = section(body, 'login-via');
    expect(x.via_warning).not.toBe('');
    const withVia = x.accounts.filter((a) => a.login_via.via !== null);
    for (const a of x.accounts) expect(a.login_via.via_warning !== '', a.id).toBe(a.login_via.via !== null);
    const count = (via.textContent ?? '').split(x.via_warning).length - 1;
    expect(count).toBe(1 + withVia.length);
    // 로그인 영역 설명이 로그인 수단 구역으로 이어 준다.
    expect(section(body, 'login-how').querySelector('a[href="#login-via"]')).not.toBeNull();
  });

  it('브라우저가 꺼져 있으면 로그인 수단 구역도 그리지 않는다', () => {
    const p = page('fresh', '/logins');
    expect(render(p.data, p.url).querySelector('section#login-via')).toBeNull();
  });
});
