// 애드온 화면(제안 addons.md 4.14): 목록과 상태, 켜기·끄기·다시 시작·이전 판·지우기, 검토(첫 설치·업데이트), 도구 등급, 설정, 비밀, 로그.
// 개편 전 화면에 없던 기능이라 기능 보존 기준 목록(parity_baseline.txt)에는 없다. 새 기능의 보존은 여기서 지킨다.
import { afterEach, describe, expect, it } from 'vitest';
import type { PageData } from '../src/lib/types';
import type { Snapshot } from '../src/lib/types.gen';
import { clear, page, render } from './helpers';

afterEach(clear);

type Addon = Snapshot['addons']['items'][number];

const addonsOf = (data: PageData): Addon[] => data.snapshot.addons.items;
const find = (data: PageData, id: string): Addon => {
  const found = addonsOf(data).find((a) => a.id === id);
  expect(found, id).toBeDefined();
  return found!;
};

function section(body: HTMLElement, id: string): HTMLElement {
  const found = body.querySelector<HTMLElement>(`section#addon-${id}`);
  expect(found, `addon-${id}`).not.toBeNull();
  return found!;
}

const squash = (s: string | null | undefined) => (s ?? '').replace(/\s+/g, ' ').trim();

/** 폼 하나가 보내는 이름과 값(csrf·back은 빼고, 체크 상자는 켜진 것만). */
function sent(form: Element): Record<string, string> {
  const out: Record<string, string> = {};
  for (const el of form.querySelectorAll<HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement>('input, select, textarea')) {
    const name = el.getAttribute('name');
    if (!name || name === 'csrf' || name === 'back') continue;
    if (el instanceof HTMLInputElement && (el.type === 'checkbox' || el.type === 'radio') && !el.checked) continue;
    out[name] = el.value;
  }
  return out;
}

/** 이 주소로 가는 폼 전부(묻는 창 안의 폼도 포함). */
const formsTo = (root: ParentNode, action: string) => [...root.querySelectorAll(`form[action="${action}"]`)];

describe('애드온 화면: 메뉴와 틀', () => {
  it('연결 카테고리의 "서비스" 탭이고 /addons로 간다(결정 0083)', () => {
    const p = page('full', '/addons');
    const body = render(p.data, p.url);
    expect(body.querySelector('nav[aria-label="주 메뉴"] a[aria-current="true"]')?.getAttribute('href')).toBe('/connections');
    expect(body.querySelector('nav[aria-label="주 메뉴"] a[aria-current="page"]')?.getAttribute('href')).toBe('/addons');
    const tab = body.querySelector('nav[aria-label="연결의 화면"] a[aria-current="page"]');
    expect(tab?.getAttribute('href')).toBe('/addons');
    expect(squash(tab?.textContent)).toMatch(/^서비스/);
    expect(body.querySelector('h1')?.textContent).toBe('서비스');
    expect(squash(body.querySelector('nav[aria-label="위치"]')?.textContent)).toContain('연결');
    // 이미지 생성(연결 화면의 구역)도 이 탭에 함께 있다.
    expect(body.querySelector('section#images')).not.toBeNull();
  });

  it('설치 안내 명령을 보이고, 설치는 호스트에서 한다고 알린다', () => {
    const p = page('full', '/addons');
    const body = render(p.data, p.url);
    const lead = [...body.querySelectorAll('main#main p')].find((el) => el.textContent?.includes('설치는 호스트에서'));
    expect(lead).toBeDefined();
    expect(lead!.querySelector('code')?.textContent).toBe(p.data.snapshot.addons.install_hint);
    expect(body.querySelector('form[action="/addons/install"]')).toBeNull();
    expect(body.querySelector('input[type="file"]')).toBeNull();
  });

  it('설치한 애드온이 없으면 빈 상태 한 줄만 있다', () => {
    const p = page('fresh', '/addons');
    expect(addonsOf(p.data)).toHaveLength(0);
    const body = render(p.data, p.url);
    expect(body.querySelector('section#installed')?.textContent).toContain('설치한 애드온이 없습니다.');
    expect(body.querySelectorAll('form[action^="/addons/"]')).toHaveLength(0);
    expect(body.querySelector('section[id^="addon-"]')).toBeNull();
  });

  it('애드온이 둘 이상이면 건너뛰기 링크가 구역마다 있다', () => {
    const p = page('full', '/addons');
    const body = render(p.data, p.url);
    for (const a of addonsOf(p.data)) {
      expect(body.querySelector(`a[href="#addon-${a.id}"]`), a.id).not.toBeNull();
    }
    const one = page('healthy', '/addons');
    expect(addonsOf(one.data)).toHaveLength(1);
    expect(render(one.data, one.url).querySelector('a[href^="#addon-"]')).toBeNull();
  });

  it('설정 파일이 애드온을 껐으면 안내를 보이고, 켜기와 설치 확인은 감춘다(받지 않기는 둔다)', () => {
    const p = page('troubled', '/addons');
    expect(p.data.snapshot.addons.disabled_by_config).toBe(true);
    const body = render(p.data, p.url);
    const text = squash(body.textContent);
    expect(text).toContain('설정 파일이 애드온을 껐습니다');
    expect(text).toContain('[addons] enabled = false');
    expect(text).toContain('켤 수 없습니다');
    for (const a of addonsOf(p.data)) {
      expect(formsTo(body, `/addons/${a.id}/enable`), `${a.id} enable`).toHaveLength(0);
      expect(formsTo(body, `/addons/${a.id}/confirm`), `${a.id} confirm`).toHaveLength(0);
    }
    // 첫 설치를 기다리는 papers: 받지 않기는 할 수 있다.
    expect(find(p.data, 'papers').review).not.toBeNull();
    expect(formsTo(body, '/addons/papers/reject')).toHaveLength(1);
    // 껐다는 표시가 없으면 이 안내가 없다.
    const ok = page('full', '/addons');
    expect(ok.data.snapshot.addons.disabled_by_config).toBe(false);
    expect(render(ok.data, ok.url).textContent).not.toContain('[addons] enabled = false');
  });
});

describe('애드온 화면: 머리(상태)', () => {
  it('이름(쓰는 판, 없으면 검토 중인 판)·아이디·판·켜짐/꺼짐·상태를 적는다', () => {
    const p = page('alt', '/addons');
    const body = render(p.data, p.url);
    for (const a of addonsOf(p.data)) {
      const el = section(body, a.id);
      const name = (a.active ?? a.review)!.name;
      expect(el.querySelector('h2')?.textContent).toBe(name);
      expect(el.textContent).toContain(a.id);
      expect(el.textContent).toContain(a.enabled ? '켜짐' : '꺼짐');
      expect(el.textContent).toContain(a.state_label);
      if (a.active) expect(el.textContent).toContain(`${a.id} · ${a.active.version}`);
    }
    // alt의 papers는 첫 설치(쓰는 판이 없다): 이름은 검토 중인 판의 것, 쓰는 판 칸은 "아직 설치 확인 전".
    const papers = find(p.data, 'papers');
    expect(papers.active).toBeNull();
    expect(section(body, 'papers').textContent).toContain('아직 설치 확인 전');
  });

  it('도는 판·pid·시작·인증(실패 까닭)·마지막 성공·마지막 종료·격리를 보인다', () => {
    const p = page('full', '/addons');
    const body = render(p.data, p.url);
    const a = find(p.data, 'toss');
    const text = squash(section(body, 'toss').textContent);
    expect(text).toContain(`pid ${a.pid}`);
    expect(a.auth).toBe('failing');
    expect(text).toContain('실패');
    expect(text).toContain(a.auth_detail);
    expect(text).toContain(a.last_exit!);
    expect(text).toContain(a.hardening!);
    expect(text).toContain('모두 걸림');
    for (const label of ['쓰는 판', '도는 판', '프로세스', '인증', '마지막 성공', '마지막 종료', '격리']) {
      expect(text, label).toContain(label);
    }
  });

  it('격리가 다 걸리지 않았으면 "빠진 것 있음"으로 알린다', () => {
    const p = page('full', '/addons');
    const weather = find(p.data, 'weather');
    expect(weather.hardening_ok).toBe(true);
    const alt = page('alt', '/addons');
    const bad = find(alt.data, 'weather');
    expect(bad.hardening_ok).toBe(false);
    const text = squash(section(render(alt.data, alt.url), 'weather').textContent);
    expect(text).toContain('빠진 것 있음');
    expect(text).toContain(bad.hardening!);
  });

  it('멈춘 까닭·다시 띄울 때(state_detail)를 안내로 보인다. 없으면 안내가 없다', () => {
    const p = page('full', '/addons');
    const weather = find(p.data, 'weather');
    expect(weather.state).toBe('backoff');
    expect(squash(section(render(p.data, p.url), 'weather').textContent)).toContain(weather.state_detail!);
    const toss = find(p.data, 'toss');
    expect(toss.state_detail).toBeNull();
    expect(section(render(p.data, p.url), 'toss').querySelector('[role="alert"], [role="status"]')).toBeNull();
    const alt = page('alt', '/addons');
    const failed = find(alt.data, 'weather');
    expect(failed.state).toBe('failed');
    expect(squash(section(render(alt.data, alt.url), 'weather').textContent)).toContain(failed.state_detail!);
  });

  it('쓰는 판과 도는 판이 다르면 다시 띄우는 중이라고 적는다', () => {
    const p = page('full', '/addons');
    const same = squash(section(render(p.data, p.url), 'toss').textContent);
    expect(same).not.toContain('다시 띄우는 중');
    const data = structuredClone(p.data);
    find(data, 'toss').running_version = '1.3.2';
    expect(squash(section(render(data, p.url), 'toss').textContent)).toContain('쓰는 판과 달라 다시 띄우는 중');
  });

  it('비어 있는 칸(pid·인증·격리·마지막 성공·마지막 종료)은 그 줄을 그리지 않는다', () => {
    const p = page('alt', '/addons');
    const toss = find(p.data, 'toss');
    expect(toss.pid).toBeNull();
    expect(toss.auth).toBeNull();
    expect(toss.hardening).toBeNull();
    const text = squash(section(render(p.data, p.url), 'toss').textContent);
    expect(text).not.toContain('프로세스');
    expect(text).not.toContain('인증');
    expect(text).not.toContain('격리');
  });
});

describe('애드온 화면: 켜기·끄기·다시 시작·이전 판·지우기', () => {
  it('켜진 것은 끄기와 다시 시작, 꺼졌고 쓰는 판이 있으면 켜기, 쓰는 판이 없으면 둘 다 없다', () => {
    const full = page('full', '/addons');
    const body = render(full.data, full.url);
    for (const a of addonsOf(full.data)) {
      expect(a.enabled).toBe(true);
      expect(formsTo(section(body, a.id), `/addons/${a.id}/disable`), `${a.id} disable`).toHaveLength(1);
      expect(formsTo(section(body, a.id), `/addons/${a.id}/restart`), `${a.id} restart`).toHaveLength(1);
      expect(formsTo(section(body, a.id), `/addons/${a.id}/enable`), `${a.id} enable`).toHaveLength(0);
    }
    const alt = page('alt', '/addons');
    const altBody = render(alt.data, alt.url);
    const toss = find(alt.data, 'toss');
    expect(toss.enabled).toBe(false);
    expect(toss.active).not.toBeNull();
    const el = section(altBody, 'toss');
    expect(formsTo(el, '/addons/toss/enable')).toHaveLength(1);
    expect(formsTo(el, '/addons/toss/disable')).toHaveLength(0);
    expect(formsTo(el, '/addons/toss/restart')).toHaveLength(0);
    // 첫 설치(쓰는 판 없음): 켤 수 없다.
    expect(find(alt.data, 'papers').active).toBeNull();
    expect(formsTo(altBody, '/addons/papers/enable')).toHaveLength(0);
  });

  it('단추는 POST로 가고 숨은 값이 없다', () => {
    const p = page('full', '/addons');
    const body = render(p.data, p.url);
    for (const verb of ['disable', 'restart']) {
      const [form] = formsTo(section(body, 'toss'), `/addons/toss/${verb}`);
      expect(form.getAttribute('method')).toBe('post');
      expect(sent(form)).toEqual({});
    }
  });

  it('이전 판이 있을 때만 이전 판으로 단추가 있고, 어느 판인지 적는다', () => {
    const p = page('full', '/addons');
    const body = render(p.data, p.url);
    const toss = find(p.data, 'toss');
    expect(toss.previous).toBe('1.3.2');
    const el = section(body, 'toss');
    expect(formsTo(el, '/addons/toss/rollback')).toHaveLength(1);
    expect(el.textContent).toContain('이전 판으로(1.3.2)');
    expect(find(p.data, 'papers').previous).toBeNull();
    expect(formsTo(section(body, 'papers'), '/addons/papers/rollback')).toHaveLength(0);
  });

  it('지우기는 묻는 창 안에 아이디 확인 칸(confirm)과 데이터·비밀 체크 상자(wipe)가 있다', () => {
    const p = page('full', '/addons');
    const body = render(p.data, p.url);
    for (const a of addonsOf(p.data)) {
      const forms = formsTo(section(body, a.id), `/addons/${a.id}/remove`);
      expect(forms, a.id).toHaveLength(1);
      const text = forms[0].querySelector<HTMLInputElement>('input[type="text"][name="confirm"]');
      expect(text, `${a.id} confirm 칸`).not.toBeNull();
      expect(text!.required).toBe(true);
      const wipe = forms[0].querySelector<HTMLInputElement>('input[type="checkbox"][name="wipe"]');
      expect(wipe, `${a.id} wipe 상자`).not.toBeNull();
      expect(wipe!.value).toBe('on');
      expect(wipe!.checked).toBe(false);
      expect(forms[0].closest('dialog'), a.id).not.toBeNull();
      expect(forms[0].textContent).toContain('데이터와 비밀도 지운다');
      expect(forms[0].closest('dialog')!.textContent).toContain(a.id);
    }
  });
});

describe('애드온 화면: 검토', () => {
  it('업데이트 검토: 판·설치한 때·해시·위치·호스트·파이썬·설정 칸·비밀 칸과 달라진 점을 보인다', () => {
    const p = page('full', '/addons');
    const body = render(p.data, p.url);
    const a = find(p.data, 'papers');
    const r = a.review!;
    expect(a.active).not.toBeNull();
    const el = section(body, 'papers');
    const text = squash(el.textContent);
    expect(text).toContain(`검토를 기다리는 판 ${r.version}`);
    expect(text).toContain('업데이트입니다');
    expect(text).toContain(r.hash);
    expect(text).toContain(r.dir);
    for (const host of r.hosts) expect(text).toContain(host);
    expect(text).toContain(r.python!);
    for (const label of [...r.settings, ...r.secrets]) expect(text).toContain(label);
    expect(r.changes.length).toBeGreaterThan(0);
    const items = [...el.querySelectorAll('li')].map((li) => squash(li.textContent));
    for (const change of r.changes) expect(items, change).toContain(change);
  });

  it('첫 설치 검토에는 달라진 점 목록이 없다', () => {
    const p = page('alt', '/addons');
    const a = find(p.data, 'papers');
    expect(a.active).toBeNull();
    expect(a.review!.changes).toEqual([]);
    const el = section(render(p.data, p.url), 'papers');
    expect(squash(el.textContent)).toContain('처음 설치한 판입니다');
    expect(squash(el.textContent)).not.toContain('쓰는 판에서 달라진 점');
    expect(squash(el.textContent)).toContain('아직 설치 확인 전');
  });

  it('바깥 호스트가 없으면 "바깥에 나가지 않음"이라고 적는다', () => {
    const p = page('full', '/addons');
    const data = structuredClone(p.data);
    find(data, 'papers').review!.hosts = [];
    expect(squash(section(render(data, p.url), 'papers').textContent)).toContain('바깥에 나가지 않음');
    expect(squash(section(render(p.data, p.url), 'papers').textContent)).not.toContain('바깥에 나가지 않음');
  });

  it('선언한 도구 표: 이름·효과·설명, 비공개 표시, 인자(JSON)는 접어 둔 상자', () => {
    const p = page('full', '/addons');
    const body = render(p.data, p.url);
    const r = find(p.data, 'papers').review!;
    const rows = [...section(body, 'papers').querySelectorAll('tbody tr')];
    expect(rows.length).toBe(r.tools.length);
    for (const d of r.tools) {
      const row = rows.find((tr) => tr.textContent?.includes(d.name));
      expect(row, d.name).toBeDefined();
      const text = squash(row!.textContent);
      expect(text).toContain(d.effect_label);
      expect(text).toContain(d.description);
      expect(text.includes('비공개'), d.name).toBe(d.private);
      const code = row!.querySelector('details pre code');
      expect(code?.textContent, `${d.name} 인자`).toBe(d.params);
      expect(row!.querySelector('details')?.hasAttribute('open')).toBe(false);
    }
    expect(r.tools.some((d) => d.private)).toBe(true);
  });

  it('쓰기·돈 도구는 기본적으로 승인 카드를 거치고, 한도를 선언한 도구만 자율로 둘 수 있다고 알린다', () => {
    const p = page('full', '/addons');
    const text = squash(section(render(p.data, p.url), 'papers').textContent);
    expect(text).toContain('쓰기·돈 도구는 기본적으로 쓸 때마다 승인 카드를 거칩니다.');
    expect(text).toContain('한도를 선언한 도구만 자율로 둘 수 있습니다');
  });

  it('설치 확인 둘(accept 1, 0)과 받지 않기가 판을 숨은 값으로 보낸다', () => {
    const p = page('full', '/addons');
    const body = render(p.data, p.url);
    const r = find(p.data, 'papers').review!;
    const confirms = formsTo(section(body, 'papers'), '/addons/papers/confirm').map((f) => ({ f, body: sent(f) }));
    expect(confirms).toHaveLength(2);
    expect(confirms.map((c) => c.body).sort((a, b) => a.accept.localeCompare(b.accept))).toEqual([
      { version: r.version, accept: '0' },
      { version: r.version, accept: '1' },
    ]);
    const labels = Object.fromEntries(confirms.map((c) => [c.body.accept, squash(c.f.textContent)]));
    expect(labels['1']).toContain('설치 확인: 선언대로 등급 확정');
    expect(labels['0']).toContain('설치 확인: 등급은 하나씩');
    for (const c of confirms) expect(c.f.getAttribute('method')).toBe('post');
    const [reject] = formsTo(section(body, 'papers'), '/addons/papers/reject');
    expect(sent(reject)).toEqual({ version: r.version });
    expect(reject.closest('dialog')).not.toBeNull();
  });

  it('검토를 기다리는 판이 없으면 검토 구역과 설치 확인 단추가 없다', () => {
    const p = page('full', '/addons');
    const body = render(p.data, p.url);
    const toss = section(body, 'toss');
    expect(find(p.data, 'toss').review).toBeNull();
    expect(toss.textContent).not.toContain('검토를 기다리는 판');
    expect(formsTo(toss, '/addons/toss/confirm')).toHaveLength(0);
    expect(formsTo(toss, '/addons/toss/reject')).toHaveLength(0);
  });
});

describe('애드온 화면: 도구와 등급', () => {
  it('도구마다 이름·설명·효과·확정 등급·비공개·바뀜·내주는지를 보인다', () => {
    const p = page('full', '/addons');
    const body = render(p.data, p.url);
    const a = find(p.data, 'toss');
    const el = section(body, 'toss');
    const rows = [...el.querySelectorAll('li')].filter((li) => li.querySelector('input[name="tool"]'));
    expect(rows).toHaveLength(a.tools.length);
    for (const t of a.tools) {
      const row = rows.find((li) => li.querySelector<HTMLInputElement>('input[name="tool"]')?.value === t.name)!;
      expect(row, t.name).toBeDefined();
      const text = squash(row.textContent);
      expect(text).toContain(t.description);
      expect(text).toContain(`선언한 효과: ${t.effect_label}`);
      expect(text).toContain(t.grade_label);
      expect(text.includes('비공개'), `${t.name} 비공개`).toBe(t.private);
      expect(text.includes('선언이 바뀌어 다시 확인'), `${t.name} 바뀜`).toBe(t.changed);
      expect(text.includes(t.served ? '돌고 있음' : '내주지 않음'), `${t.name} 내주는지`).toBe(true);
      expect(text.includes(t.served ? '내주지 않음' : '돌고 있음'), `${t.name} 내주는지(반대)`).toBe(false);
    }
    // 표본에 확인 전인 도구, 선언이 바뀐 도구, 비공개가 아닌 도구, 내주지 않는 도구가 있다(위 검사가 헛돌지 않게).
    expect(a.tools.some((t) => t.grade === 'pending' && !t.changed)).toBe(true);
    expect(a.tools.some((t) => t.changed)).toBe(true);
    expect(a.tools.some((t) => !t.private)).toBe(true);
    expect(a.tools.some((t) => !t.served)).toBe(true);
    expect(new Set(a.tools.map((t) => t.effect))).toEqual(new Set(['read', 'write', 'money']));
  });

  it('도구마다 /addons/{id}/tool 폼: 숨은 tool, 둘 수 있는 등급만 고르기, 지금 등급을 미리 고르고, 사람 없이도는 켜진 만큼 체크', () => {
    const p = page('full', '/addons');
    const body = render(p.data, p.url);
    const a = find(p.data, 'toss');
    const forms = formsTo(section(body, 'toss'), '/addons/toss/tool');
    expect(forms).toHaveLength(a.tools.length);
    for (const t of a.tools) {
      const form = forms.find((f) => f.querySelector<HTMLInputElement>('input[name="tool"]')?.value === t.name)!;
      expect(form, t.name).toBeDefined();
      expect(form.getAttribute('method')).toBe('post');
      expect(form.querySelector('input[name="tool"]')?.getAttribute('type')).toBe('hidden');
      const select = form.querySelector<HTMLSelectElement>('select[name="grade"]')!;
      const options = [...select.options].filter((o) => !o.disabled).map((o) => [o.value, squash(o.textContent)]);
      expect(options, `${t.name} 등급 고르기`).toEqual(t.grades);
      if (t.grade === 'pending') {
        // 확인 전: 미리 고른 등급이 없다. 고르기 전에는 보낼 수 없다.
        expect(select.value).toBe('');
        expect(select.required).toBe(true);
        expect(select.options[0].disabled).toBe(true);
      } else {
        expect(select.value, `${t.name} 지금 등급`).toBe(t.grade);
        expect(select.required).toBe(false);
      }
      // "사람 없이도"는 읽기 도구(선언이나 지금 등급이 읽기)와 자율로 둘 수 있는 도구에만 있다.
      const box = form.querySelector<HTMLInputElement>('input[type="checkbox"][name="unattended"]');
      const shown = t.effect === 'read' || t.grade === 'read' || t.can_autonomous;
      expect(box !== null, `${t.name} 사람 없이도 상자`).toBe(shown);
      if (box) {
        expect(box.value).toBe('on');
        expect(box.checked, `${t.name} 사람 없이도`).toBe(t.unattended);
        expect(squash(form.textContent)).toContain('사람 없이도(브리핑·루틴에서도 부르기)');
      }
      expect(squash(form.textContent)).toContain('등급 저장');
    }
    expect(a.tools.some((t) => t.unattended)).toBe(true);
    expect(a.tools.some((t) => !t.unattended)).toBe(true);
  });

  it('자율: 한도를 선언한 도구에만 상자(autonomous, value on)와 안내가 있고, 켠 도구는 "자율" 배지를 단다', () => {
    const p = page('full', '/addons');
    const body = render(p.data, p.url);
    const a = find(p.data, 'toss');
    const el = section(body, 'toss');
    const forms = formsTo(el, '/addons/toss/tool');
    for (const t of a.tools) {
      const form = forms.find((f) => f.querySelector<HTMLInputElement>('input[name="tool"]')?.value === t.name)!;
      const box = form.querySelector<HTMLInputElement>('input[type="checkbox"][name="autonomous"]');
      expect(box !== null, `${t.name} 자율 상자`).toBe(t.can_autonomous);
      if (box) {
        expect(box.value).toBe('on');
        expect(box.checked, `${t.name} 자율`).toBe(t.autonomous);
        const text = squash(form.textContent);
        expect(text).toContain('자율: 카드 없이 실행(애드온이 지키는 한도 안에서)');
        expect(text).toContain('한도를 벗어나는 동작은 카드로 옵니다.');
      }
      const row = form.closest('li')!;
      const badges = [...row.querySelectorAll('span')].filter((s) => squash(s.textContent) === '자율');
      expect(badges.length > 0, `${t.name} 자율 배지`).toBe(t.autonomous);
    }
    // 표본: 자율 돈 도구, 자율 쓰기 도구(사람 없이도 켬), 자율로 둘 수 있지만 끈 도구, 둘 수 없는 쓰기 도구가 모두 있다.
    expect(a.tools.some((t) => t.autonomous && t.effect === 'money')).toBe(true);
    expect(a.tools.some((t) => t.autonomous && t.effect === 'write' && t.unattended)).toBe(true);
    expect(a.tools.some((t) => t.can_autonomous && !t.autonomous)).toBe(true);
    expect(a.tools.some((t) => !t.can_autonomous && t.effect === 'write')).toBe(true);
    // 읽기 도구는 자율 상자가 없다.
    for (const t of a.tools.filter((t) => t.effect === 'read')) expect(t.can_autonomous).toBe(false);
  });

  it('엄격 모드라 카드로 도는 자율 도구에는 경고 한 줄이 있고, 그렇지 않은 도구에는 없다', () => {
    const p = page('full', '/addons');
    const a = find(p.data, 'toss');
    const el = section(render(p.data, p.url), 'toss');
    const paused = a.tools.filter((t) => t.autonomous && t.autonomy_paused);
    expect(paused.length).toBeGreaterThan(0);
    expect(a.tools.some((t) => t.autonomous && !t.autonomy_paused)).toBe(true);
    for (const t of a.tools) {
      const form = formsTo(el, '/addons/toss/tool').find((f) => f.querySelector<HTMLInputElement>('input[name="tool"]')?.value === t.name)!;
      const text = squash(form.closest('li')!.textContent);
      expect(text.includes('엄격 모드라 지금은 카드로 돕니다.'), `${t.name} 경고`).toBe(t.autonomous && t.autonomy_paused);
    }
    // 엄격 모드(alt)에서는 자율인 도구가 모두 카드로 돈다.
    const alt = page('alt', '/addons');
    const strict = find(alt.data, 'toss').tools.filter((t) => t.autonomous);
    expect(strict.length).toBeGreaterThan(1);
    expect(strict.every((t) => t.autonomy_paused)).toBe(true);
    const text = squash(section(render(alt.data, alt.url), 'toss').textContent);
    expect(text.split('엄격 모드라 지금은 카드로 돕니다.').length - 1).toBe(strict.length);
  });

  it('자율 멈춤이라 카드로 도는 자율 도구에는 경고 한 줄이 따로 있고, 자율 배지는 경고색이 된다', () => {
    const HELD = '자율 멈춤이라 지금은 카드로 돕니다.';
    const STRICT = '엄격 모드라 지금은 카드로 돕니다.';
    // 멈추지 않은 묶음(healthy)에서는 어느 도구에도 없다.
    const calm = page('healthy', '/addons');
    expect(find(calm.data, 'toss').tools.some((t) => t.autonomy_held)).toBe(false);
    expect(squash(section(render(calm.data, calm.url), 'toss').textContent)).not.toContain(HELD);
    clear();

    // 멈춘 묶음(full): 자율이면서 멈춤에 걸린 도구에만. 엄격 모드 경고와는 따로 센다.
    const p = page('full', '/addons');
    const a = find(p.data, 'toss');
    const el = section(render(p.data, p.url), 'toss');
    expect(a.tools.some((t) => t.autonomous && t.autonomy_held)).toBe(true);
    expect(a.tools.some((t) => t.autonomous && !t.autonomy_held)).toBe(true);
    expect(a.tools.some((t) => t.autonomous && t.autonomy_held && !t.autonomy_paused)).toBe(true);
    for (const t of a.tools) {
      const form = formsTo(el, '/addons/toss/tool').find((f) => f.querySelector<HTMLInputElement>('input[name="tool"]')?.value === t.name)!;
      const row = form.closest('li')!;
      const text = squash(row.textContent);
      expect(text.includes(HELD), `${t.name} 경고`).toBe(t.autonomous && t.autonomy_held);
      expect(text.includes(STRICT), `${t.name} 엄격 경고`).toBe(t.autonomous && t.autonomy_paused);
      const badge = [...row.querySelectorAll('.badge')].find((b) => squash(b.textContent) === '자율');
      expect(badge !== undefined, `${t.name} 자율 배지`).toBe(t.autonomous);
      if (badge) expect(badge.classList.contains('warn'), `${t.name} 배지 색`).toBe(t.autonomy_paused || t.autonomy_held);
    }
    clear();

    // 엄격 모드이면서 멈춘 묶음(alt): 자율인 도구마다 두 까닭이 겹친다.
    const alt = page('alt', '/addons');
    const autonomous = find(alt.data, 'toss').tools.filter((t) => t.autonomous);
    expect(autonomous.length).toBeGreaterThan(1);
    expect(autonomous.every((t) => t.autonomy_held && t.autonomy_paused)).toBe(true);
    const text = squash(section(render(alt.data, alt.url), 'toss').textContent);
    expect(text.split(HELD).length - 1).toBe(autonomous.length);
    expect(text.split(STRICT).length - 1).toBe(autonomous.length);
  });

  it('엄격 모드와 자율 멈춤은 도구마다 카드로 돈다고 알린다', () => {
    const p = page('full', '/addons');
    const text = squash(render(p.data, p.url).textContent);
    expect(text).toContain('엄격 모드라 지금은 카드로 돕니다.');
    expect(text).toContain('자율 멈춤이라 지금은 카드로 돕니다.');
  });

  it('자율을 켠 채 보내면 tool·grade·autonomous·unattended가 간다', () => {
    const p = page('full', '/addons');
    const el = section(render(p.data, p.url), 'toss');
    const form = formsTo(el, '/addons/toss/tool').find((f) => f.querySelector<HTMLInputElement>('input[name="tool"]')?.value === 'toss.watchlist')!;
    expect(sent(form)).toEqual({ tool: 'toss.watchlist', grade: 'write', autonomous: 'on', unattended: 'on' });
    const off = formsTo(el, '/addons/toss/tool').find((f) => f.querySelector<HTMLInputElement>('input[name="tool"]')?.value === 'toss.order_cancel')!;
    // 확인 전인 도구는 등급이 빈 채고, 끈 상자(autonomous·unattended)는 본문에 들어가지 않는다.
    expect(sent(off)).toEqual({ tool: 'toss.order_cancel', grade: '' });
  });

  it('돈으로 선언한 도구는 돈과 끔만 고를 수 있다(데몬이 준 등급 목록 그대로)', () => {
    const p = page('full', '/addons');
    const body = render(p.data, p.url);
    const money = find(p.data, 'toss').tools.find((t) => t.effect === 'money')!;
    expect(money.grades.map((g) => g[0])).toEqual(['money', 'off']);
    const form = formsTo(section(body, 'toss'), '/addons/toss/tool').find(
      (f) => f.querySelector<HTMLInputElement>('input[name="tool"]')?.value === money.name,
    )!;
    expect([...form.querySelectorAll<HTMLOptionElement>('option')].filter((o) => !o.disabled).map((o) => o.value)).toEqual(['money', 'off']);
  });

  it('쓰는 판이 없으면(첫 설치) 도구·설정·비밀 구역이 없다', () => {
    const p = page('alt', '/addons');
    const el = section(render(p.data, p.url), 'papers');
    expect(el.querySelector('form[action$="/tool"]')).toBeNull();
    expect(el.querySelector('form[action$="/settings"]')).toBeNull();
    expect(el.querySelector('form[action$="/secret"]')).toBeNull();
  });
});

describe('애드온 화면: 돈 동작 하루 상한', () => {
  it('쓰는 판이 있는 애드온마다 /addons/{id}/limit 폼이 있고, 지금 값을 채우고 1~500으로 제한한다', () => {
    const p = page('full', '/addons');
    const body = render(p.data, p.url);
    for (const a of addonsOf(p.data).filter((a) => a.active !== null)) {
      const forms = formsTo(section(body, a.id), `/addons/${a.id}/limit`);
      expect(forms, a.id).toHaveLength(1);
      expect(forms[0].getAttribute('method')).toBe('post');
      const input = forms[0].querySelector<HTMLInputElement>('input[name="money_daily_max"]')!;
      expect(input.getAttribute('type')).toBe('number');
      expect(input.getAttribute('min')).toBe('1');
      expect(input.getAttribute('max')).toBe('500');
      expect(input.required).toBe(true);
      expect(input.value).toBe(String(a.money_daily_max));
      expect(sent(forms[0])).toEqual({ money_daily_max: String(a.money_daily_max) });
      expect(squash(forms[0].textContent)).toContain('돈 동작 하루 상한(카드·자율 합)');
    }
    // 기본값이 아닌 값이 있는 애드온이 표본에 있다.
    expect(new Set(addonsOf(p.data).map((a) => a.money_daily_max)).size).toBeGreaterThan(1);
  });

  it('쓰는 판이 없으면(첫 설치) 상한 폼이 없다', () => {
    const p = page('alt', '/addons');
    expect(find(p.data, 'papers').active).toBeNull();
    expect(formsTo(section(render(p.data, p.url), 'papers'), '/addons/papers/limit')).toHaveLength(0);
  });
});

describe('애드온 화면: 설정', () => {
  const settingsOf = (id: string) => find(page('full', '/addons').data, id).settings;

  it('설정 칸마다 s_<이름> 입력이 하나씩 있고, 폼은 /addons/{id}/settings 하나다', () => {
    const p = page('full', '/addons');
    const body = render(p.data, p.url);
    const forms = formsTo(section(body, 'toss'), '/addons/toss/settings');
    expect(forms).toHaveLength(1);
    expect(forms[0].getAttribute('method')).toBe('post');
    const names = [...forms[0].querySelectorAll('input, select, textarea')].map((el) => el.getAttribute('name')).filter((n) => n && n !== 'csrf' && n !== 'back');
    expect(names).toEqual(settingsOf('toss').map((s) => `s_${s.name}`));
    expect(squash(forms[0].textContent)).toContain('설정 저장');
  });

  it('종류마다 알맞은 입력: text·textarea·number(범위)·decimal·toggle·select', () => {
    const p = page('full', '/addons');
    const body = render(p.data, p.url);
    const form = formsTo(section(body, 'toss'), '/addons/toss/settings')[0];
    const kinds = new Set(settingsOf('toss').map((s) => s.kind));
    expect(kinds).toEqual(new Set(['text', 'textarea', 'number', 'decimal', 'toggle', 'select']));
    for (const s of settingsOf('toss')) {
      const el = form.querySelector<HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement>(`[name="s_${s.name}"]`)!;
      expect(el, s.name).not.toBeNull();
      switch (s.kind) {
        case 'text':
          expect(el.tagName).toBe('INPUT');
          expect(el.getAttribute('type')).toBe('text');
          expect(el.value).toBe(s.value);
          break;
        case 'textarea':
          expect(el.tagName).toBe('TEXTAREA');
          expect(el.value).toBe(s.value);
          break;
        case 'number':
          expect(el.getAttribute('type')).toBe('number');
          expect(el.getAttribute('min')).toBe(s.min === null ? null : String(s.min));
          expect(el.getAttribute('max')).toBe(s.max === null ? null : String(s.max));
          expect(el.value).toBe(s.value);
          break;
        case 'decimal':
          // 소수는 글로 받는다(브라우저의 number 입력은 소수점 쉼표를 다르게 다룬다).
          expect(el.getAttribute('type')).toBe('text');
          expect(el.getAttribute('inputmode')).toBe('decimal');
          expect(el.value).toBe(s.value);
          expect(squash(el.closest('div')?.parentElement?.textContent)).toContain('소수로 적습니다');
          break;
        case 'toggle':
          expect(el.getAttribute('type')).toBe('checkbox');
          expect(el.getAttribute('value')).toBe('on');
          expect((el as HTMLInputElement).checked).toBe(s.value === 'on');
          break;
        case 'select':
          expect(el.tagName).toBe('SELECT');
          expect([...(el as HTMLSelectElement).options].map((o) => [o.value, squash(o.textContent)])).toEqual(s.options);
          expect(el.value).toBe(s.value);
          break;
      }
    }
  });

  it('이름(필수 표시)·설명·기본값을 적는다', () => {
    const p = page('full', '/addons');
    const body = render(p.data, p.url);
    const form = formsTo(section(body, 'toss'), '/addons/toss/settings')[0];
    const text = squash(form.textContent);
    for (const s of settingsOf('toss')) {
      expect(text, s.name).toContain(s.required ? `${s.label} (필수)` : s.label);
      if (s.about) expect(text, `${s.name} 설명`).toContain(s.about);
      const input = form.querySelector<HTMLInputElement>(`[name="s_${s.name}"]`)!;
      expect(input.required, `${s.name} required`).toBe(s.required && s.kind !== 'toggle' && s.kind !== 'select');
    }
    // 기본값: 글·수는 그대로, 고르기는 이름으로, 토글은 켬/끔.
    expect(text).toContain('기본값: 1000000.');
    expect(text).toContain('기본값: 켬.');
    const market = settingsOf('toss').find((s) => s.kind === 'select')!;
    expect(text).toContain(`기본값: ${market.options.find((o) => o[0] === market.default)![1]}.`);
  });

  it('설정 칸이 없으면 폼 대신 한 줄', () => {
    const p = page('full', '/addons');
    const data = structuredClone(p.data);
    find(data, 'toss').settings = [];
    const el = section(render(data, p.url), 'toss');
    expect(formsTo(el, '/addons/toss/settings')).toHaveLength(0);
    expect(squash(el.textContent)).toContain('이 애드온에는 설정 칸이 없습니다.');
  });
});

describe('애드온 화면: 비밀', () => {
  it('비밀마다 새 값 폼(숨은 name, 암호 입력 value)과 들어 있음/비어 있음, 필수 표시', () => {
    const p = page('full', '/addons');
    const body = render(p.data, p.url);
    const a = find(p.data, 'toss');
    const el = section(body, 'toss');
    expect(a.secrets.some((s) => s.present)).toBe(true);
    expect(a.secrets.some((s) => !s.present)).toBe(true);
    expect(a.secrets.some((s) => s.required)).toBe(true);
    expect(a.secrets.some((s) => !s.required)).toBe(true);
    const forms = formsTo(el, '/addons/toss/secret');
    for (const s of a.secrets) {
      const save = forms.find((f) => f.querySelector('input[type="password"]') && f.querySelector<HTMLInputElement>('input[name="name"]')?.value === s.name)!;
      expect(save, `${s.name} 저장 폼`).toBeDefined();
      expect(save.getAttribute('method')).toBe('post');
      expect(save.querySelector('input[name="name"]')?.getAttribute('type')).toBe('hidden');
      const password = save.querySelector<HTMLInputElement>('input[type="password"][name="value"]')!;
      expect(password.value).toBe('');
      expect(password.getAttribute('autocomplete')).toBe('off');
      expect(squash(save.textContent)).toContain('저장');
      const row = save.closest('li')!;
      const text = squash(row.textContent);
      expect(text).toContain(s.label);
      expect(text).toContain(s.about);
      expect(text.includes(s.present ? '들어 있음' : '비어 있음'), `${s.name} 상태`).toBe(true);
      expect(text.includes(s.present ? '비어 있음' : '들어 있음'), `${s.name} 상태(반대)`).toBe(false);
      expect(text.includes('필수'), `${s.name} 필수`).toBe(s.required);
    }
    expect(squash(el.textContent)).toContain('저장한 값은 다시 보이지 않습니다.');
  });

  it('지우기는 들어 있는 비밀에만 있고 name과 clear=1을 보낸다', () => {
    const p = page('full', '/addons');
    const body = render(p.data, p.url);
    const a = find(p.data, 'toss');
    const clears = formsTo(section(body, 'toss'), '/addons/toss/secret').filter((f) => f.querySelector('input[name="clear"]'));
    expect(clears.map((f) => sent(f))).toEqual(a.secrets.filter((s) => s.present).map((s) => ({ name: s.name, clear: '1' })));
    for (const f of clears) {
      expect(f.closest('dialog')).not.toBeNull();
      expect(f.querySelector('input[type="password"]')).toBeNull();
    }
  });

  it('비밀 값은 어디에도 그리지 않는다(들어 있는 비밀의 입력도 빈 채)', () => {
    const p = page('full', '/addons');
    const body = render(p.data, p.url);
    for (const input of body.querySelectorAll<HTMLInputElement>('input[type="password"]')) expect(input.value).toBe('');
    expect(JSON.stringify(p.data.snapshot.addons)).not.toMatch(/"(value|secret_value)"\s*:\s*"[^"]*password/i);
  });

  it('비밀 칸이 없으면 한 줄만 있다', () => {
    const p = page('full', '/addons');
    const data = structuredClone(p.data);
    find(data, 'toss').secrets = [];
    const el = section(render(data, p.url), 'toss');
    expect(formsTo(el, '/addons/toss/secret')).toHaveLength(0);
    expect(squash(el.textContent)).toContain('이 애드온은 비밀 값을 쓰지 않습니다.');
  });
});

describe('애드온 화면: 로그', () => {
  it('로그 줄을 접어 두고 순서대로 보인다(최근 것이 아래)', () => {
    const p = page('full', '/addons');
    const body = render(p.data, p.url);
    const a = find(p.data, 'toss');
    expect(a.log.length).toBeGreaterThan(1);
    const details = [...section(body, 'toss').querySelectorAll('details')].find((d) => d.querySelector('summary')?.textContent?.includes('로그'))!;
    expect(details).toBeDefined();
    expect(details.hasAttribute('open')).toBe(false);
    expect(squash(details.querySelector('summary')?.textContent)).toContain(`로그 ${a.log.length}줄(최근 것이 아래)`);
    expect(details.querySelector('pre code')?.textContent).toBe(a.log.join('\n'));
  });

  it('로그가 없으면 접는 상자 대신 한 줄', () => {
    const p = page('full', '/addons');
    const data = structuredClone(p.data);
    find(data, 'toss').log = [];
    const el = section(render(data, p.url), 'toss');
    expect(squash(el.textContent)).toContain('표준 오류 로그가 없습니다.');
    expect([...el.querySelectorAll('details')].some((d) => d.querySelector('summary')?.textContent?.includes('로그'))).toBe(false);
  });
});

describe('애드온 화면: 바깥 글', () => {
  it('이름·설명·로그의 태그는 글로만 들어간다', () => {
    const p = page('full', '/addons');
    const data = structuredClone(p.data);
    const bait = '<i data-bait="1">x</i><img src="x" data-bait="1">';
    const a = find(data, 'toss');
    a.active!.name += bait;
    a.active!.about += bait;
    a.log.push(bait);
    a.auth_detail += bait;
    a.tools[0].description += bait;
    a.settings[0].about += bait;
    const body = render(data, p.url);
    expect(body.querySelectorAll('[data-bait]').length).toBe(0);
    expect(body.textContent).toContain('<i data-bait="1">x</i>');
  });
});
