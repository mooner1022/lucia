// 대화 화면(결정 0077 단계 3, 계획서 4.13·4.14): 대화방 목록, 방 하나의 말, 멈추기, 없는 방, 다른 화면에서 잇기.
// 개편 전 화면에 없던 기능이라 기능 보존 기준 목록(parity_baseline.txt)에는 없다. 새 기능의 보존은 여기서 지킨다.
// 시험 데이터는 데몬이 만든 web/admin/fixtures다(묶음 full의 "rooms" 화면들, 데몬 쪽 admin/rooms.rs의 samples).
import { afterEach, describe, expect, it } from 'vitest';
import type { PageData } from '../src/lib/types';
import type { ExtraAgentsDetail, ExtraRoomsDetail, ExtraRoomsList } from '../src/lib/types.gen';
import { clear, page, pages, render } from './helpers';

afterEach(clear);

const squash = (s: string | null | undefined) => (s ?? '').replace(/\s+/g, ' ').trim();
const draw = (name: string, set = 'full') => {
  const p = page(set, name);
  return { p, body: render(p.data, p.url) };
};
const drawWith = (name: string, extra: object) => {
  const p = page('full', name);
  return render({ ...p.data, extra } as PageData, p.url);
};
const main = (body: HTMLElement) => squash(body.querySelector('main#main')?.textContent);
const extraOf = <T,>(name: string, set = 'full') => page(set, name).data.extra as T;
const formsTo = (root: ParentNode, action: string) => [...root.querySelectorAll(`form[action="${action}"]`)];

const LIST = extraOf<ExtraRoomsList>('/rooms');
const RUN = 'r1a2b3c4d';
const ASK = 'r2b3c4d5e';
const ADVICE = 'r3c4d5e6f';
const FAILED = 'r4d5e6f7a';
const DONE = 'r5e6f7a8b';
const detail = (id: string) => extraOf<ExtraRoomsDetail>(`rooms/${id}`);

describe('대화 화면: 메뉴와 틀', () => {
  it('메뉴의 "에이전트" 바로 뒤에 "대화"가 있고 /rooms로 간다', () => {
    const { body } = draw('/rooms');
    const links = [...body.querySelectorAll<HTMLAnchorElement>('nav[aria-label="주 메뉴"] a')].map((a) => [a.getAttribute('href'), squash(a.textContent)]);
    const at = links.findIndex(([href]) => href === '/agents');
    expect(at).toBeGreaterThanOrEqual(0);
    expect(links[at + 1][0]).toBe('/rooms');
    expect(links[at + 1][1]).toContain('대화');
    expect(body.querySelector('nav[aria-label="주 메뉴"] a[href="/rooms"]')?.getAttribute('aria-current')).toBe('page');
    expect(body.querySelector('h1')?.textContent).toBe('대화');
  });

  it('하위 화면(세부·앞의 말·없는 방·거른 목록)에서도 메뉴의 "대화"가 켜져 있다', () => {
    for (const name of [`rooms/${RUN}`, 'rooms/earlier', 'rooms/missing', 'rooms?open', 'rooms?agent', 'rooms?page']) {
      const { body } = draw(name);
      expect(body.querySelector('nav[aria-label="주 메뉴"] a[href="/rooms"]')?.getAttribute('aria-current'), name).toBe('page');
    }
  });

  it('목록과 세부는 지금은 들여다보기와 멈추기만 한다고 알리고, 끼어드는 폼(한마디·참여)은 없다', () => {
    for (const name of ['/rooms', `rooms/${RUN}`]) {
      const { body } = draw(name);
      expect(main(body), name).toContain('지금은 들여다보기와 멈추기만 할 수 있습니다');
      expect(body.querySelectorAll('main textarea, main input[type="text"]'), name).toHaveLength(0);
    }
  });
});

describe('대화 화면: 목록', () => {
  it('방마다 줄 하나: 세부로 가는 링크, 제목, 종류, 에이전트·서열, 뿌리, 비용/예산, 오간 횟수, 상태, 마지막 말', () => {
    const { body } = draw('/rooms');
    const rows = [...body.querySelectorAll<HTMLElement>('section#room-list li')];
    expect(rows).toHaveLength(LIST.rooms.length);
    expect(LIST.rooms.length).toBe(5);
    LIST.rooms.forEach((r, i) => {
      const row = rows[i];
      expect(row.querySelector('a')?.getAttribute('href'), r.id).toBe(r.href);
      const text = squash(row.textContent);
      for (const piece of [r.title, r.kind_label, r.agent.name, r.root_label, r.status_label, `${r.turns} / ${r.turns_max}`]) {
        expect(text, `${r.id}: ${piece}`).toContain(piece);
      }
      if (r.agent.rank_label) expect(text).toContain(r.agent.rank_label);
      expect(text).toContain(`$${r.cost_usd.toFixed(2)} / $${r.budget_usd.toFixed(2)}`);
      if (r.last) {
        expect(text).toContain(r.last.text);
        expect(text).toContain(r.last.sender_name);
      }
      if (r.task) expect(text).toContain(r.task.title);
      if (r.status_note) expect(text).toContain(r.status_note);
    });
  });

  it('열린 방이 먼저 온다', () => {
    const open = LIST.rooms.map((r) => r.open);
    expect(open.indexOf(false)).toBeGreaterThan(0);
    expect(open.slice(open.indexOf(false))).not.toContain(true);
  });

  it('그림이 있는 에이전트는 그림을, 없으면 기본 아이콘을 쓴다', () => {
    const { body } = draw('/rooms');
    const rows = [...body.querySelectorAll<HTMLElement>('section#room-list li')];
    LIST.rooms.forEach((r, i) => {
      if (r.agent.avatar_url) expect(rows[i].querySelector('img')?.getAttribute('src'), r.id).toBe(r.agent.avatar_url);
      else expect(rows[i].querySelector('img'), r.id).toBeNull();
    });
    expect(LIST.rooms.some((r) => r.agent.avatar_url)).toBe(true);
    expect(LIST.rooms.some((r) => !r.agent.avatar_url)).toBe(true);
  });

  it('거르기: 상태 탭과 에이전트 탭은 데몬이 준 주소이고, 지금 고른 것이 표시된다', () => {
    const { body } = draw('rooms?agent');
    const x = extraOf<ExtraRoomsList>('rooms?agent');
    const state = body.querySelector('nav[aria-label="방 상태"]')!;
    expect([...state.querySelectorAll('a')].map((a) => a.getAttribute('href'))).toEqual(x.filter.states.map((s) => s.href));
    expect(state.querySelector('[aria-current="page"]')?.textContent).toContain('모두');
    const agents = body.querySelector('nav[aria-label="에이전트"]')!;
    expect([...agents.querySelectorAll('a')].map((a) => a.getAttribute('href'))).toEqual(x.filter.agents.map((a) => a.href));
    expect(agents.querySelector('[aria-current="page"]')?.getAttribute('href')).toBe('/rooms?agent=coder');
    expect(x.rooms.every((r) => r.agent.id === 'coder')).toBe(true);
    expect(main(body)).toContain(`${x.filter.agent_name}의 방만 봅니다.`);
    const open = extraOf<ExtraRoomsList>('rooms?open');
    expect(open.rooms.every((r) => r.open)).toBe(true);
    expect(draw('rooms?open').body.querySelector('nav[aria-label="방 상태"] [aria-current="page"]')?.textContent).toContain('열린 방');
  });

  it('쪽 나누기: 앞·다음 쪽 링크와 몇째 쪽인지', () => {
    const x = extraOf<ExtraRoomsList>('rooms?page');
    const { body } = draw('rooms?page');
    const foot = squash(body.querySelector('section#room-list')?.textContent);
    const linksTo = (href: string | null) => [...body.querySelectorAll(`section#room-list a[href="${href}"]`)].map((a) => squash(a.textContent));
    expect(linksTo(x.pager.prev_href)).toContain('앞 쪽');
    expect(linksTo(x.pager.next_href)).toContain('다음 쪽');
    expect(foot).toContain(`${x.pager.page} / ${x.pager.pages}쪽`);
    expect(foot).toContain(x.pager.range_label);
    // 한 쪽뿐이면 쪽 길이 없다.
    expect(draw('/rooms').body.querySelector('section#room-list a[href^="/rooms?page"]')).toBeNull();
  });

  it('방이 없으면 빈 상태 한 줄이고, 거른 결과가 비면 모든 방으로 가는 길이 있다', () => {
    const { body } = draw('/rooms', 'fresh');
    expect(main(body)).toContain('아직 대화방이 없습니다.');
    expect(body.querySelectorAll('section#room-list li')).toHaveLength(0);
    const empty = drawWith('rooms?open', { ...extraOf<ExtraRoomsList>('rooms?open'), rooms: [] });
    expect(main(empty)).toContain('고른 조건에 맞는 방이 없습니다.');
    expect(empty.querySelector('section#room-list a[href="/rooms"]')?.textContent).toContain('모든 방 보기');
  });

  it('쓰기 폼이 없고, 한도를 데몬의 값으로 알린다', () => {
    const { body } = draw('/rooms');
    expect(body.querySelectorAll('main form')).toHaveLength(0);
    const text = main(body);
    expect(text).toContain(`${LIST.limits.open_max}개까지`);
    expect(text).toContain(`${LIST.limits.turns_max}번까지`);
    expect(text).toContain(`${LIST.limits.stale_days}일 동안`);
  });
});

describe('대화 화면: 세부(도는 방)', () => {
  const x = detail(RUN);

  it('머리: 제목, 방 아이디·종류·뿌리, 목록으로 돌아가는 링크', () => {
    const { body } = draw(`rooms/${RUN}`);
    expect(body.querySelector('h1')?.textContent).toBe(x.room.title);
    const lead = squash(body.querySelector('main#main header p')?.textContent);
    for (const piece of [RUN, x.room.kind_label, x.room.root_label]) expect(lead).toContain(piece);
    expect(body.querySelector('main a.back')?.getAttribute('href')).toBe('/rooms');
  });

  it('방 정보: 상태, 에이전트 링크, 비용/예산, 오간 횟수, 이어진 작업 링크, 다른 방 보기', () => {
    const { body } = draw(`rooms/${RUN}`);
    const sec = body.querySelector<HTMLElement>('section#room-state')!;
    const text = squash(sec.textContent);
    for (const piece of [x.room.status_label, x.room.agent.name, `${x.room.turns} / ${x.room.turns_max}번`]) expect(text, piece).toContain(piece);
    expect(sec.querySelector(`a[href="${x.room.agent.href}"]`)?.textContent).toBe(x.room.agent.name);
    expect(x.room.task).not.toBeNull();
    expect(sec.querySelector(`a[href="${x.room.task!.href}"]`)?.textContent).toBe(x.room.task!.title);
    expect(sec.querySelector(`a[href="${x.agent_rooms_href}"]`)?.textContent).toContain('이 에이전트의 다른 방');
  });

  it('말은 오래된 것부터: 말한 이·받는 이·종류·본문·때', () => {
    const { body } = draw(`rooms/${RUN}`);
    const rows = [...body.querySelectorAll<HTMLElement>('section#room-messages li')];
    expect(rows).toHaveLength(x.messages.length);
    x.messages.forEach((m, i) => {
      const text = squash(rows[i].textContent);
      expect(text, String(m.id)).toContain(m.sender.name);
      expect(text, String(m.id)).toContain(m.kind_label);
      if (m.recipient_name) expect(text).toContain(`받는 이: ${m.recipient_name}`);
      expect(rows[i].querySelector('time'), String(m.id)).not.toBeNull();
      for (const line of m.body.split('\n').filter((l) => l.trim() !== '')) expect(text, String(m.id)).toContain(squash(line));
    });
    const ids = x.messages.map((m) => m.id);
    expect([...ids].sort((a, b) => a - b)).toEqual(ids);
  });

  it('진행은 접어 두고(요약이 보이고 펼치면 전체 글), 다른 말은 펼쳐 둔다', () => {
    const { body } = draw(`rooms/${RUN}`);
    const rows = [...body.querySelectorAll<HTMLElement>('section#room-messages li')];
    x.messages.forEach((m, i) => {
      const details = rows[i].querySelector('details');
      if (m.fold) {
        expect(details, String(m.id)).not.toBeNull();
        expect(details!.querySelector('summary')?.textContent).toContain(m.one_line);
        expect(details!.open).toBe(false);
      } else {
        expect(details, String(m.id)).toBeNull();
      }
    });
    expect(x.messages.some((m) => m.fold)).toBe(true);
  });

  it('외부 글에 닿은 실행이 쓴 말에는 표지가 있고, 그 뜻을 데몬의 글로 알린다', () => {
    const { body } = draw(`rooms/${RUN}`);
    const rows = [...body.querySelectorAll<HTMLElement>('section#room-messages li')];
    x.messages.forEach((m, i) => expect(squash(rows[i].textContent).includes('외부 글'), String(m.id)).toBe(m.external));
    const note = x.messages.find((m) => m.external)?.external_note;
    expect(note).toBeTruthy();
    expect(squash(body.querySelector('section#room-messages')?.textContent)).toContain(note!);
  });

  it('그림이 있는 말한 이는 그림을, 없으면 기본 아이콘을 쓴다', () => {
    const { body } = draw(`rooms/${RUN}`);
    const rows = [...body.querySelectorAll<HTMLElement>('section#room-messages li')];
    x.messages.forEach((m, i) => {
      if (m.sender.avatar_url) expect(rows[i].querySelector('img')?.getAttribute('src')).toBe(m.sender.avatar_url);
      else expect(rows[i].querySelector('img')).toBeNull();
    });
  });

  it('멈추기: 묻는 창 안의 폼이 데몬이 준 주소로 가고, 묻는 글은 데몬의 글이다', () => {
    const { body } = draw(`rooms/${RUN}`);
    expect(x.actions.can_stop).toBe(true);
    const forms = formsTo(body, x.actions.stop_url);
    expect(forms).toHaveLength(1);
    expect(forms[0].getAttribute('method')).toBe('post');
    const dialog = forms[0].closest('dialog');
    expect(dialog).not.toBeNull();
    expect(squash(dialog!.textContent)).toContain(x.actions.stop_question);
    expect(forms[0].querySelector('button[type="submit"]')?.textContent).toContain('멈추기');
  });

  it('앞의 말이 더 있으면 "앞의 말 더 보기"가 데몬이 준 주소로 간다', () => {
    const { body } = draw(`rooms/${RUN}`);
    expect(x.earlier_href).not.toBeNull();
    expect(body.querySelector(`a[href="${x.earlier_href}"]`)?.textContent).toContain('앞의 말 더 보기');
    expect(x.latest_href).toBeNull();
  });

  it('앞의 말을 보는 화면에는 최근 말로 돌아가는 길이 있고, 다시 묻지 않는다', () => {
    const e = extraOf<ExtraRoomsDetail>('rooms/earlier');
    const { body } = draw('rooms/earlier');
    expect(e.refresh_secs).toBeNull();
    expect(body.querySelector(`a[href="${e.latest_href}"]`)?.textContent).toContain('최근 말로');
  });
});

describe('대화 화면: 세부(그 밖의 상태)', () => {
  it('끝난 방·실패한 방·조언 방에는 멈추기가 없다', () => {
    for (const id of [ADVICE, FAILED, DONE]) {
      const x = detail(id);
      expect(x.room.open, id).toBe(false);
      expect(x.actions.can_stop, id).toBe(false);
      expect(formsTo(draw(`rooms/${id}`).body, x.actions.stop_url), id).toHaveLength(0);
    }
  });

  it('Lucia의 답을 기다리는 방: 질문이 마지막 말이고 멈추기가 있다', () => {
    const x = detail(ASK);
    expect(x.room.status).toBe('waiting_lucia');
    expect(x.messages.at(-1)?.kind).toBe('question');
    const { body } = draw(`rooms/${ASK}`);
    expect(squash(body.querySelector('section#room-state')?.textContent)).toContain(x.room.status_label);
    expect(formsTo(body, x.actions.stop_url)).toHaveLength(1);
  });

  it('실패한 방은 까닭을 보이고 외부 글에 닿았음을 알린다', () => {
    const x = detail(FAILED);
    const { body } = draw(`rooms/${FAILED}`);
    const text = squash(body.querySelector('section#room-state')?.textContent);
    expect(text).toContain(x.room.status_note!);
    expect(x.room.tainted).toBe(true);
    expect(text).toContain('외부 글에 닿은 실행이 말한 적이 있습니다');
  });

  it('보고에 붙은 파일은 이름과 내려받기 링크로 보인다', () => {
    const x = detail(DONE);
    const report = x.messages.find((m) => m.files.length > 0)!;
    expect(report).toBeTruthy();
    const { body } = draw(`rooms/${DONE}`);
    for (const f of report.files) expect(body.querySelector(`a[href="${f.href}"]`)?.textContent).toContain(f.name);
  });

  it('조언 방: 상위 에이전트의 서열과 조언 종류가 보인다', () => {
    const x = detail(ADVICE);
    const advice = x.messages.find((m) => m.kind === 'advice')!;
    const { body } = draw(`rooms/${ADVICE}`);
    const text = main(body);
    expect(text).toContain(advice.kind_label);
    expect(text).toContain(advice.sender.rank_label!);
  });

  it('엔진이 붙어 있지 않으면 멈추기 대신 까닭을 보인다', () => {
    const x = extraOf<ExtraRoomsDetail>('rooms/stop-blocked');
    const { body } = draw('rooms/stop-blocked');
    expect(formsTo(body, x.actions.stop_url)).toHaveLength(0);
    expect(main(body)).toContain(x.actions.stop_block!);
  });

  it('없는 방은 빈 상태와 목록 링크만 있다', () => {
    const { body } = draw('rooms/missing');
    expect(main(body)).toContain('없는 대화방입니다.');
    expect(body.querySelectorAll('main form')).toHaveLength(0);
    expect(body.querySelector('main a[href="/rooms"]')).not.toBeNull();
  });
});

describe('대화 화면: 다른 화면에서 잇기', () => {
  it('에이전트 세부에 그 에이전트의 최근 방과 "대화 모두 보기" 길이 있다', () => {
    const a = extraOf<ExtraAgentsDetail>('agents/coder');
    const { body } = draw('agents/coder');
    const sec = body.querySelector<HTMLElement>('section#agent-rooms')!;
    expect(sec).not.toBeNull();
    expect(a.rooms.recent.length).toBeGreaterThan(0);
    for (const r of a.rooms.recent) expect(sec.querySelector(`a[href="${r.href}"]`)?.textContent, r.id).toContain(r.title);
    expect(sec.querySelector(`a[href="${a.rooms.all_href}"]`)?.textContent).toContain('대화 모두 보기');
    expect(squash(sec.textContent)).toContain(`열린 방 ${a.rooms.open_count}개`);
    expect(body.querySelector('a[href="#agent-rooms"]')).not.toBeNull();
  });

  it('방이 없는 에이전트는 빈 상태이고 모두 보기 길은 남는다', () => {
    const a = extraOf<ExtraAgentsDetail>('agents/advisor');
    const empty = drawWith('agents/advisor', { ...a, rooms: { ...a.rooms, recent: [], open_count: 0 } });
    expect(squash(empty.querySelector('section#agent-rooms')?.textContent)).toContain('아직 이 에이전트와의 대화방이 없습니다.');
    expect(empty.querySelector(`section#agent-rooms a[href="${a.rooms.all_href}"]`)).not.toBeNull();
  });

  it('할 일 화면의 맡은 작업에 맡은 이와 대화방 길이 있다(다른 에이전트가 맡은 작업만)', () => {
    const { p, body } = draw('/work');
    const tasks = p.data.snapshot.tasks_open;
    const assigned = tasks.filter((t) => t.ui.room_href);
    expect(assigned.length).toBeGreaterThan(0);
    const sec = body.querySelector<HTMLElement>('section#tasks')!;
    for (const t of assigned) {
      expect(sec.querySelector(`a[href="${t.ui.room_href}"]`)?.textContent).toContain('대화방 보기');
      expect(squash(sec.textContent)).toContain(`맡은 이: ${t.ui.agent_name}`);
    }
    const closed = p.data.snapshot.tasks_closed.filter((t) => t.ui.room_href);
    for (const t of closed) expect(sec.querySelector(`a[href="${t.ui.room_href}"]`)).not.toBeNull();
  });
});

/** 시험 데이터의 모든 대화 화면(묶음 full과 처음 쓰는 fresh). */
const roomPages = () => ['full', 'fresh'].flatMap((set) => pages(set).filter((p) => p.data.page === 'rooms'));

describe('대화 화면: 바깥 글은 글로만 넣고, 빈 값에 견딘다', () => {
  const BAIT = '<i data-bait="1">x</i><img src="x" data-bait="1"><script data-bait="1"></script>';
  const poison = (value: unknown, key = ''): unknown => {
    if (typeof value === 'string') return ['view', 'kind', 'status', 'root', 'tone', 'status_tone', 'kind_tone', 'icon', 'state', 'key'].includes(key) || /^\d{4}-/.test(value) || value.startsWith('/') ? value : `${value}${BAIT}`;
    if (Array.isArray(value)) return value.map((v) => poison(v, key));
    if (value && typeof value === 'object') return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, k === 'consts' || k === 'snapshot' || k === 'csrf' ? v : poison(v, k)]));
    return value;
  };

  it('방 제목·말 본문·이름·까닭에 태그를 심어도 요소로 생기지 않는다', () => {
    for (const p of roomPages()) {
      const body = render(poison(p.data) as PageData, p.url);
      expect(body.querySelectorAll('[data-bait]').length, p.name).toBe(0);
      clear();
    }
  });

  /** 비어 올 수 있다고 계약에 적힌 칸. */
  const NULLABLE = new Set([
    'avatar_url', 'rank_label', 'href', 'status_note', 'closed_at', 'last', 'task', 'recipient_name', 'external_note', 'earlier_href', 'latest_href',
    'refresh_secs', 'stop_block', 'agent', 'agent_name', 'prev_href', 'next_href', 'back',
  ]);
  const nulled = (value: unknown, key = ''): unknown => {
    if (Array.isArray(value)) return value.map((v) => nulled(v, key));
    if (value && typeof value === 'object') {
      return Object.fromEntries(
        Object.entries(value).map(([k, v]) => [
          k,
          k === 'consts' || k === 'snapshot' ? v : NULLABLE.has(k) && !(k === 'agent' && key !== 'filter') && !(k === 'href' && ['rooms', 'states', 'agents', 'files'].includes(key)) ? null : nulled(v, k),
        ]),
      );
    }
    return value;
  };
  const emptied = (value: unknown): unknown => {
    if (Array.isArray(value)) return [];
    if (value && typeof value === 'object') {
      return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, k === 'consts' || k === 'snapshot' ? v : emptied(v)]));
    }
    return value;
  };
  const crashed = (data: PageData, url: string) => render(data, url).textContent?.includes('이 화면을 그리지 못했습니다') ?? false;

  for (const p of roomPages()) {
    it(`${p.set}:${p.name}: 비어 올 수 있는 칸이 null이어도 그린다`, () => {
      expect(crashed(nulled(p.data) as PageData, p.url)).toBe(false);
    });
    it(`${p.set}:${p.name}: 목록이 모두 비어도 그린다`, () => {
      expect(crashed(emptied(p.data) as PageData, p.url)).toBe(false);
    });
  }
});
