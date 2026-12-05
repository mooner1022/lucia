// 에이전트 화면(멀티 에이전트 계획안 4.14): 목록, 만들기, 세부(프로필·소개서·실적·캐릭터·하네스·권한·한도·점검·지우기), 캐릭터 개정.
// 개편 전 화면에 없던 기능이라 기능 보존 기준 목록(parity_baseline.txt)에는 없다. 새 기능의 보존은 여기서 지킨다.
// 시험 데이터는 데몬이 만든 web/admin/fixtures다(묶음 full의 "agents" 화면들). 칸이 바뀌어야 하는 시험만 그 데이터를 복사해 고친다.
import { afterEach, describe, expect, it } from 'vitest';
import type { PageData } from '../src/lib/types';
import type { ExtraAgentsDetail, ExtraAgentsList, ExtraAgentsNew } from '../src/lib/types.gen';
import { clear, page, pages, render } from './helpers';

afterEach(clear);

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

const formsTo = (root: ParentNode, action: string) => [...root.querySelectorAll(`form[action="${action}"]`)];
const formTo = (root: ParentNode, action: string) => {
  const found = formsTo(root, action);
  expect(found, action).toHaveLength(1);
  return found[0];
};
/** 시험 데이터의 화면 하나(이름은 fixtures/pages/<묶음>.json의 name). */
const draw = (name: string, set = 'full') => {
  const p = page(set, name);
  return { p, body: render(p.data, p.url) };
};
/** 시험 데이터의 화면 하나에서 `extra`만 바꿔 그린다. */
const drawWith = (name: string, extra: object) => {
  const p = page('full', name);
  return render({ ...p.data, extra } as PageData, p.url);
};
const main = (body: HTMLElement) => squash(body.querySelector('main#main')?.textContent);
const extraOf = <T>(name: string, set = 'full') => page(set, name).data.extra as T;

const LIST = extraOf<ExtraAgentsList>('/agents');
const NEW = extraOf<ExtraAgentsNew>('agents/new');
/** 켜진 에이전트(그림·실적·점검 기록이 있고, 맡은 작업이 있어 지울 수 없다). */
const CODER = extraOf<ExtraAgentsDetail>('agents/coder');
/** 꺼진 에이전트(그림·실적·점검 기록이 없고, 캐릭터 파일을 못 읽고, 지울 수 있고, 인사를 못 한다). */
const ADVISOR = extraOf<ExtraAgentsDetail>('agents/advisor');
/** 확인이 필요한 에이전트(점검에 실패했다). */
const SEARCHER = extraOf<ExtraAgentsDetail>('agents/searcher');

describe('에이전트 화면: 메뉴와 틀', () => {
  it('주 메뉴의 "에이전트" 카테고리이고 개요 탭이 /agents다(결정 0083)', () => {
    const { body } = draw('/agents');
    const links = [...body.querySelectorAll<HTMLAnchorElement>('nav[aria-label="주 메뉴"] a')].map((a) => [a.getAttribute('href'), squash(a.textContent)]);
    expect(links.find(([href]) => href === '/agents')?.[1]).toContain('에이전트');
    expect(body.querySelector('nav[aria-label="주 메뉴"] a[href="/agents"]')?.getAttribute('aria-current')).toBe('true');
    expect(body.querySelector('h1')?.textContent).toBe('에이전트');
    // Lucia의 탭(캐릭터·모델·이모지)은 대상의 탭이라 좁은 화면의 화면 줄에는 없고(Lucia 줄의 링크로 간다), 사이드바에는 이름 아래에 있다.
    const side = [...body.querySelectorAll('nav[aria-label="주 메뉴"] ul[aria-label="에이전트의 화면"] a')].map((a) => a.getAttribute('href'));
    expect(side).toEqual(['/agents', '/rooms', '/character', '/character/model', '/expressions']);
    const strip = [...body.querySelectorAll('nav[aria-label="에이전트의 화면"] a')].map((a) => a.getAttribute('href'));
    expect(strip).toEqual(['/agents', '/rooms']);
  });

  it('세부·만들기·개정 화면에서도 메뉴의 "에이전트"가 켜져 있다', () => {
    for (const name of ['agents/new', 'agents/coder', 'agents/rev-old', 'agents/missing', 'agents/rev-missing']) {
      const { body } = draw(name);
      expect(body.querySelector('nav[aria-label="주 메뉴"] a[href="/agents"]')?.getAttribute('aria-current'), name).toBe('true');
    }
  });

  it('목록에 에이전트는 사용자와 직접 말하지 않는다는 글이 있다', () => {
    expect(main(draw('/agents').body)).toContain('사용자와 직접 말하지 않');
  });
});

describe('에이전트 화면: 목록', () => {
  it('맨 앞에 주 에이전트(Lucia) 카드가 있고 고치는 폼 없이 길만 있다', () => {
    const { body } = draw('/agents');
    const section = body.querySelector<HTMLElement>('section#agent-main')!;
    expect(section.querySelector('h2')?.textContent).toBe('주 에이전트');
    expect(section.textContent).toContain(LIST.lucia.name);
    expect(section.textContent).toContain(LIST.lucia.rank_label);
    expect(section.textContent).toContain(LIST.lucia.one_line);
    expect(section.textContent).toContain(LIST.lucia.model_label);
    for (const l of LIST.lucia.links) expect(section.querySelector(`a[href="${l.href}"]`)?.textContent, l.label).toContain(l.label);
    expect(section.querySelectorAll('form')).toHaveLength(0);
    expect(section.querySelector('img')?.getAttribute('src')).toBe(LIST.lucia.avatar_url);
  });

  it('에이전트마다 줄 하나: 링크, 이름, 서열, 소개, 하네스·모델, 상태, 오늘 비용', () => {
    const { body } = draw('/agents');
    const rows = [...body.querySelectorAll<HTMLElement>('section#agent-list li')];
    expect(rows).toHaveLength(LIST.agents.length);
    LIST.agents.forEach((a, i) => {
      const row = rows[i];
      expect(row.querySelector('a')?.getAttribute('href'), a.id).toBe(a.href);
      const text = squash(row.textContent);
      for (const piece of [a.name, a.rank_label, a.one_line, a.harness_label, a.model_label, a.isolation_label, a.status_label]) {
        expect(text, `${a.id}: ${piece}`).toContain(piece);
      }
      if (a.effort_label) expect(text).toContain(a.effort_label);
      if (a.sandbox) expect(row.querySelector('code')?.textContent).toBe(a.sandbox);
      if (a.status_reason) expect(text).toContain(a.status_reason);
      expect(text).toContain(`오늘 $${a.spend_today_usd.toFixed(2)}`);
    });
    expect(squash(body.querySelector('section#agent-list')?.textContent)).toContain(`${LIST.count} / ${LIST.max}`);
  });

  it('그림이 있으면 그림을, 없으면 기본 아이콘을 쓴다', () => {
    const { body } = draw('/agents');
    const rows = [...body.querySelectorAll<HTMLElement>('section#agent-list li')];
    expect(LIST.agents[0].avatar_url).not.toBeNull();
    expect(LIST.agents[1].avatar_url).toBeNull();
    expect(rows[0].querySelector('img')?.getAttribute('src')).toBe(LIST.agents[0].avatar_url);
    expect(rows[0].querySelector('img')?.getAttribute('alt')).toBe(`${LIST.agents[0].name} 그림`);
    expect(rows[1].querySelector('img')).toBeNull();
    expect(rows[1].querySelector('svg')).not.toBeNull();
  });

  it('만들기 단추는 만들 수 있을 때만 있고, 못 만들면 까닭을 보인다', () => {
    const open = draw('/agents').body;
    expect(open.querySelector('main a[href="/agents/new"]')?.textContent).toContain('새 에이전트 만들기');
    const full = extraOf<ExtraAgentsList>('agents?full');
    expect(full.can_create).toBe(false);
    const shut = draw('agents?full').body;
    expect(shut.querySelector('main a[href="/agents/new"]')).toBeNull();
    expect(main(shut)).toContain(full.create_block!);
  });

  it('에이전트가 없으면 빈 상태 한 줄이다', () => {
    const { body } = draw('/agents', 'fresh');
    expect(body.querySelector('section#agent-list')?.textContent).toContain('아직 만든 에이전트가 없습니다.');
    expect(body.querySelectorAll('section#agent-list li')).toHaveLength(0);
  });

  it('쓰기 폼이 없다(만들기·고치기는 하위 화면에서)', () => {
    expect(draw('/agents').body.querySelectorAll('main form')).toHaveLength(0);
  });

  it('자료가 제공자의 모델로 간다는 것을 알린다', () => {
    expect(main(draw('/agents').body)).toContain('그 에이전트 제공자의 모델로 갑니다');
  });
});

describe('에이전트 화면: 만들기', () => {
  it('폼 하나가 /agents/new로 가고, 칸 이름은 계약대로다', () => {
    const { body } = draw('agents/new');
    const form = formTo(body, '/agents/new');
    expect(form.getAttribute('method')).toBe('post');
    expect(form.getAttribute('enctype')).toBeNull();
    expect(Object.keys(sent(form)).sort()).toEqual(
      [
        'id', 'name', 'rank', 'one_line', 'specialty', 'strengths', 'weaknesses', 'brief_hints', 'harness', 'model', 'effort',
        'isolation', 'memory_mib', 'max_grade', 'data_boundary', 'room_budget_usd', 'run_timeout_secs', 'daily_budget_usd', 'character',
      ].sort(),
    );
    // 도구 칸은 이름이 tool_<값>이고, 처음에는 모두 꺼져 있어 아무것도 가지 않는다.
    expect(NEW.options.tools.length).toBeGreaterThan(0);
    for (const t of NEW.options.tools) {
      const box = form.querySelector<HTMLInputElement>(`input[type="checkbox"][name="tool_${t.value}"]`);
      expect(box, t.value).not.toBeNull();
      expect(box!.value).toBe('on');
      expect(box!.checked).toBe(false);
    }
  });

  it('처음 값은 데몬이 준 값이다', () => {
    const form = formTo(draw('agents/new').body, '/agents/new');
    const values = sent(form);
    expect(values.rank).toBe('subordinate');
    expect(values.harness).toBe('claude-code');
    expect(values.isolation).toBe('shared');
    expect(values.memory_mib).toBe('2048');
    expect(values.max_grade).toBe('read');
    expect(values.data_boundary).toBe('allow');
    expect(values.room_budget_usd).toBe('3');
    expect(values.run_timeout_secs).toBe('1800');
    expect(values.daily_budget_usd).toBe('');
    expect(values.character).toBe(NEW.form.character);
  });

  it('입력 속성(필수·길이·범위)이 데몬이 준 규칙을 따른다', () => {
    const form = formTo(draw('agents/new').body, '/agents/new');
    const q = (name: string) => form.querySelector<HTMLInputElement>(`[name="${name}"]`)!;
    expect(q('id').required).toBe(true);
    expect(q('id').getAttribute('minlength')).toBe('2');
    expect(q('id').getAttribute('maxlength')).toBe('24');
    expect(q('name').required).toBe(true);
    expect(q('name').getAttribute('maxlength')).toBe('24');
    expect(q('memory_mib').getAttribute('min')).toBe('1024');
    expect(q('memory_mib').getAttribute('max')).toBe('4096');
    expect(q('room_budget_usd').getAttribute('min')).toBe('0.1');
    expect(q('room_budget_usd').getAttribute('max')).toBe('20');
    expect(q('run_timeout_secs').getAttribute('min')).toBe('60');
    expect(q('run_timeout_secs').getAttribute('max')).toBe('3600');
    expect(q('daily_budget_usd').required).toBe(false);
    expect(q('daily_budget_usd').getAttribute('max')).toBe('50');
    for (const name of ['one_line', 'specialty', 'strengths', 'weaknesses', 'brief_hints']) expect(q(name).getAttribute('maxlength'), name).toBe('600');
  });

  it('선택지는 데몬이 준 목록이다(같은 제공자라 자료 경계에 "묻기"가 없다)', () => {
    const form = formTo(draw('agents/new').body, '/agents/new');
    const opts = (name: string) => [...form.querySelectorAll<HTMLOptionElement>(`select[name="${name}"] option`)].map((o) => o.value);
    expect(opts('rank')).toEqual(['subordinate', 'superior']);
    expect(opts('harness')).toEqual(['claude-code', 'antigravity']);
    expect(opts('model')).toEqual(['', 'fable', 'opus', 'sonnet', 'haiku']);
    expect(opts('effort')).toEqual(['', 'low', 'medium', 'high', 'xhigh', 'max']);
    expect(opts('isolation')).toEqual(['shared', 'own']);
    expect(opts('max_grade')).toEqual(['read', 'local_write']);
    expect(opts('data_boundary')).toEqual(['allow', 'block']);
  });

  it('데몬이 준 안내(아이디·이름 규칙, 자료가 가는 곳, 만드는 동안의 안내, 우선하는 것 절)를 보인다', () => {
    const text = main(draw('agents/new').body);
    for (const note of [NEW.options.id_rule, NEW.options.name_rule, NEW.options.harnesses[0].tools_note, NEW.options.tools_always, NEW.creating_note, NEW.safety_heading]) {
      expect(text).toContain(note);
    }
    expect(text).toContain('1~2분 걸릴 수 있습니다');
  });

  it('보내는 단추는 하나이고, 구역 건너뛰기 링크가 구역마다 있다', () => {
    const { body } = draw('agents/new');
    const submits = body.querySelectorAll('form[action="/agents/new"] button[type="submit"]');
    expect(submits).toHaveLength(1);
    expect(submits[0].textContent).toContain('에이전트 만들기');
    for (const id of ['agent-basic', 'agent-harness', 'agent-intro', 'agent-character', 'agent-permissions', 'agent-limits']) {
      expect(body.querySelector(`a[href="#${id}"]`), id).not.toBeNull();
      expect(body.querySelector(`section#${id}`), id).not.toBeNull();
    }
  });

  it('만들 수 없으면(상한) 폼 대신 까닭을 보인다', () => {
    const blocked = extraOf<ExtraAgentsNew>('agents/new-full');
    expect(blocked.can_create).toBe(false);
    const { body } = draw('agents/new-full');
    expect(body.querySelector('form[action="/agents/new"]')).toBeNull();
    expect(main(body)).toContain(blocked.create_block!);
  });

  it('켠 도구와 고른 값을 처음 값으로 채운다', () => {
    const extra = { ...NEW, form: { ...NEW.form, tools: ['memory', 'web_search'], rank: 'superior', max_grade: 'local_write', data_boundary: 'block', daily_budget_usd: 7 } };
    const form = formTo(drawWith('agents/new', extra), '/agents/new');
    expect(sent(form)).toMatchObject({ tool_memory: 'on', tool_web_search: 'on', rank: 'superior', max_grade: 'local_write', data_boundary: 'block', daily_budget_usd: '7' });
    expect(sent(form)).not.toHaveProperty('tool_code');
  });
});

describe('에이전트 화면: 세부(켜진 에이전트)', () => {
  const urls = CODER.urls;
  const a = CODER.agent;

  it('머리: 이름, 아이디·서열·한 줄 소개, 목록으로 돌아가는 링크', () => {
    const { body } = draw('agents/coder');
    expect(body.querySelector('h1')?.textContent).toBe(a.name);
    const lead = squash(body.querySelector('main#main header p')?.textContent);
    expect(lead).toContain(a.id);
    expect(lead).toContain(a.rank_label);
    expect(lead).toContain(a.intro.one_line);
    expect(body.querySelector('main a[href="/agents"]')).not.toBeNull();
  });

  it('상태: 켜짐 배지, 하네스·모델·버전·비용·시각, 끄기만 있고 켜기는 없다', () => {
    const { body } = draw('agents/coder');
    const sec = body.querySelector<HTMLElement>('section#agent-status')!;
    expect(sec.textContent).toContain('켜짐');
    for (const piece of ['Claude Code', 'Anthropic', 'Sonnet', 'high', '2.1.334', '$0.84']) expect(sec.textContent, piece).toContain(piece);
    expect(sec.querySelectorAll('time').length).toBeGreaterThanOrEqual(2);
    expect(formsTo(body, urls.disable)).toHaveLength(1);
    expect(formsTo(body, urls.enable)).toHaveLength(0);
  });

  it('쓰기 폼이 모두 데몬이 준 주소로 간다(지우기는 맡은 작업이 있어 없다)', () => {
    const { body } = draw('agents/coder');
    for (const key of ['profile', 'intro', 'harness', 'permissions', 'limits', 'character', 'avatar', 'avatar_remove', 'disable', 'check', 'greet'] as const) {
      expect(formsTo(body, urls[key]), key).toHaveLength(1);
    }
    expect(formsTo(body, urls.delete)).toHaveLength(0);
    expect(formTo(body, urls.avatar).getAttribute('enctype')).toBe('multipart/form-data');
  });

  it('프로필: 이름·서열 폼, 그림 올리기(파일 칸), 그림 정보와 지우기', () => {
    const { body } = draw('agents/coder');
    expect(sent(formTo(body, urls.profile))).toEqual({ name: a.name, rank: 'subordinate' });
    const name = formTo(body, urls.profile).querySelector('[name="name"]')!;
    expect(name.getAttribute('maxlength')).toBe('24');
    expect(name.hasAttribute('required')).toBe(true);
    const file = formTo(body, urls.avatar).querySelector<HTMLInputElement>('input[type="file"]')!;
    expect(file.name).toBe('file');
    expect(file.getAttribute('accept')).toBe('image/png,image/jpeg');
    expect(squash(body.querySelector('section#agent-profile')?.textContent)).toContain(CODER.avatar_rules);
    const profile = body.querySelector<HTMLElement>('section#agent-profile')!;
    expect(profile.querySelector('img')?.getAttribute('src')).toBe(a.avatar_url);
    expect(squash(profile.textContent)).toContain('512×512');
    expect(formsTo(body, urls.avatar_remove)).toHaveLength(1);
  });

  it('소개서: 다섯 칸이 지금 값으로 채워져 있다', () => {
    const { body } = draw('agents/coder');
    expect(sent(formTo(body, urls.intro))).toEqual({
      one_line: a.intro.one_line,
      specialty: a.intro.specialty,
      strengths: a.intro.strengths,
      weaknesses: a.intro.weaknesses,
      brief_hints: a.intro.brief_hints,
    });
  });

  it('실적: 맡긴 수, 완료 비율, 평균 시간(분·초)과 비용, 최근 실패', () => {
    const text = squash(draw('agents/coder').body.querySelector('section#agent-record')?.textContent);
    for (const piece of ['14', '2건 진행 중', '12', '9건 완료', '75%', '21분 0초', '$0.41', '최근 실패', 'qz-agent-fail-title', 'qz-agent-fail-reason']) expect(text, piece).toContain(piece);
  });

  it('캐릭터: 지문(base)을 함께 보내고 내용·까닭 칸이 있다. 변경 기록은 개정 화면으로 잇는다', () => {
    const { body } = draw('agents/coder');
    const form = formTo(body, urls.character);
    expect(sent(form)).toEqual({ base: '694a99814cd3b7b6bd914e6c', content: CODER.character.content, note: '' });
    expect(form.querySelector('[name="base"]')?.getAttribute('type')).toBe('hidden');
    expect(form.querySelector('[name="content"]')?.hasAttribute('required')).toBe(true);
    expect(form.querySelector('[name="note"]')?.getAttribute('maxlength')).toBe('200');
    const links = [...body.querySelectorAll<HTMLAnchorElement>('section#agent-character a[href*="/character/"]')].map((l) => l.getAttribute('href'));
    expect(links).toEqual(['/agents/coder/character/7', '/agents/coder/character/5']);
    expect(squash(body.querySelector('section#agent-character')?.textContent)).toContain('467 / 16384바이트');
  });

  it('하네스: 하네스·모델·노력 폼과 샌드박스·격리·메모리 정보(격리와 메모리는 보기만)', () => {
    const { body } = draw('agents/coder');
    expect(sent(formTo(body, urls.harness))).toEqual({ harness: 'claude-code', model: 'sonnet', effort: 'high' });
    const sec = squash(body.querySelector('section#agent-harness')?.textContent);
    for (const piece of ['lucia-agent-coder', '자기 샌드박스', '2048 MiB', '2.1.334', '만든 뒤에 바꾸지 않습니다']) expect(sec, piece).toContain(piece);
    for (const name of ['isolation', 'memory_mib']) expect(body.querySelector(`[name="${name}"]`), name).toBeNull();
  });

  it('권한: 켠 도구만 가고, 최대 등급·자료 경계가 지금 값이며, 자료가 가는 곳을 알린다', () => {
    const { body } = draw('agents/coder');
    expect(sent(formTo(body, urls.permissions))).toEqual({ tool_memory: 'on', tool_code: 'on', max_grade: 'local_write', data_boundary: 'allow' });
    expect(squash(body.querySelector('section#agent-permissions')?.textContent)).toContain('켠 도구가 읽은 자료는 Anthropic의 모델로 갑니다.');
  });

  it('한도: 세 칸이 지금 값이고 하루 예산은 비울 수 있다', () => {
    const { body } = draw('agents/coder');
    const form = formTo(body, urls.limits);
    expect(sent(form)).toEqual({ room_budget_usd: '3', run_timeout_secs: '1800', daily_budget_usd: '5' });
    expect(form.querySelector('[name="daily_budget_usd"]')?.hasAttribute('required')).toBe(false);
    expect(sent(formTo(draw('agents/advisor').body, ADVISOR.urls.limits)).daily_budget_usd).toBe('');
  });

  it('점검: 줄마다 결과, 마지막 인사 한 번의 보고, 모델을 쓰지 않는 점검과 구독 사용량이 드는 인사의 구분', () => {
    const { body } = draw('agents/coder');
    const sec = body.querySelector<HTMLElement>('section#agent-check')!;
    const text = squash(sec.textContent);
    for (const piece of ['등록부 값', '검증을 통과했다', '데몬 MCP', '통과', '마지막 인사 한 번', '답했습니다', 'qz-agent-greet-text']) {
      expect(text, piece).toContain(piece);
    }
    expect(text).toContain(CODER.actions.greet_note);
    expect(text).toContain('구독 사용량이 듭니다');
    expect(formsTo(body, urls.check)).toHaveLength(1);
    // 인사는 묻는 창 안의 폼이고, 묻는 글에 구독 사용량이 들어 있다.
    const greet = formTo(body, urls.greet);
    expect(greet.closest('dialog')?.textContent).toContain('구독 사용량이 듭니다');
  });

  it('맡은 작업이 있어 지울 수 없으면 지우기 폼 대신 까닭을 보인다', () => {
    const { body } = draw('agents/coder');
    expect(CODER.actions.can_delete).toBe(false);
    expect(formsTo(body, urls.delete)).toHaveLength(0);
    expect(main(body)).toContain(CODER.actions.delete_block!);
  });

  it('구역 건너뛰기 링크가 구역마다 있다', () => {
    const { body } = draw('agents/coder');
    for (const id of ['agent-status', 'agent-profile', 'agent-intro', 'agent-record', 'agent-character', 'agent-harness', 'agent-permissions', 'agent-limits', 'agent-check']) {
      expect(body.querySelector(`a[href="#${id}"]`), id).not.toBeNull();
      expect(body.querySelector(`section#${id}`), id).not.toBeNull();
    }
  });
});

describe('에이전트 화면: 세부(꺼진 에이전트)', () => {
  const urls = ADVISOR.urls;

  it('꺼짐을 보이고 켜기만 있다(끄기 없음)', () => {
    const { body } = draw('agents/advisor');
    const sec = squash(body.querySelector('section#agent-status')?.textContent);
    expect(sec).toContain('꺼짐');
    expect(formsTo(body, urls.enable)).toHaveLength(1);
    expect(formsTo(body, urls.disable)).toHaveLength(0);
  });

  it('지우기: 묻는 창 안에서 아이디를 그대로 적어야 보낸다(확인 칸)', () => {
    const { body } = draw('agents/advisor');
    const form = formTo(body, urls.delete);
    expect(form.closest('dialog')).not.toBeNull();
    const confirm = form.querySelector<HTMLInputElement>('input[name="confirm"]')!;
    expect(confirm.required).toBe(true);
    expect(confirm.getAttribute('placeholder')).toBe('advisor');
    expect(confirm.getAttribute('autocomplete')).toBe('off');
    expect(squash(form.closest('dialog')?.textContent)).toContain(ADVISOR.actions.delete_note);
    expect(squash(body.querySelector('section#agent-status')?.textContent)).toContain(ADVISOR.actions.delete_note);
  });

  it('인사를 못 하면 까닭을 보이고 폼은 없다. 점검은 된다', () => {
    const { body } = draw('agents/advisor');
    expect(formsTo(body, urls.greet)).toHaveLength(0);
    expect(main(body)).toContain(ADVISOR.actions.greet_block!);
    expect(formsTo(body, urls.check)).toHaveLength(1);
  });

  it('그림·실적·점검 기록이 없으면 빈 상태를 보이고, 그림 지우기는 없다', () => {
    const { body } = draw('agents/advisor');
    expect(body.querySelector('section#agent-profile img')).toBeNull();
    expect(squash(body.querySelector('section#agent-profile')?.textContent)).toContain('그림이 없어 기본 모습을 씁니다.');
    expect(formsTo(body, urls.avatar_remove)).toHaveLength(0);
    expect(squash(body.querySelector('section#agent-record')?.textContent)).toContain('아직 맡긴 일이 없습니다.');
    expect(squash(body.querySelector('section#agent-check')?.textContent)).toContain('아직 점검한 적이 없습니다.');
    expect(squash(body.querySelector('section#agent-check')?.textContent)).toContain('점검한 적 없음');
  });

  it('캐릭터 파일을 못 읽으면 까닭을 보이고 편집 폼은 두지 않는다. 변경 기록은 그대로 보인다', () => {
    const { body } = draw('agents/advisor');
    expect(formsTo(body, urls.character)).toHaveLength(0);
    expect(main(body)).toContain('캐릭터 파일을 읽지 못했습니다: qz-agent-char-error');
    expect(body.querySelectorAll('section#agent-character a[href*="/character/"]')).toHaveLength(ADVISOR.character.history.length);
  });

  it('켠 도구가 없으면 체크 상자가 모두 꺼져 있고, 자료 경계는 지금 값이다', () => {
    const { body } = draw('agents/advisor');
    const values = sent(formTo(body, urls.permissions));
    expect(Object.keys(values).filter((k) => k.startsWith('tool_'))).toEqual([]);
    expect(values.data_boundary).toBe('block');
    expect(values.max_grade).toBe('read');
  });

  it('소개서의 빈 칸은 빈 채로 보낸다', () => {
    const { body } = draw('agents/advisor');
    expect(sent(formTo(body, urls.intro))).toEqual({
      one_line: ADVISOR.agent.intro.one_line,
      specialty: '',
      strengths: '',
      weaknesses: '',
      brief_hints: '',
    });
  });
});

describe('에이전트 화면: 세부(확인이 필요한 에이전트)', () => {
  const urls = SEARCHER.urls;

  it('까닭을 보이고 데몬이 허락한 켜기·끄기가 있다', () => {
    const { body } = draw('agents/searcher');
    const sec = squash(body.querySelector('section#agent-status')?.textContent);
    expect(sec).toContain('확인 필요');
    expect(sec).toContain('qz-agent-attention-reason');
    expect(formsTo(body, urls.enable)).toHaveLength(SEARCHER.actions.can_enable ? 1 : 0);
    expect(formsTo(body, urls.disable)).toHaveLength(SEARCHER.actions.can_disable ? 1 : 0);
  });

  it('점검 줄의 실패와 마지막 인사의 실패를 보인다', () => {
    const text = squash(draw('agents/searcher').body.querySelector('section#agent-check')?.textContent);
    expect(text).toContain('실패');
    expect(text).toContain('qz-agent-attention-reason');
    expect(text).toContain('답하지 못했습니다');
    expect(text).toContain('보고(report_result) 없이 끝났다');
  });

  it('우선하는 것 절이 없으면 경고한다', () => {
    const extra = { ...CODER, character: { ...CODER.character, safety_missing: true } };
    expect(main(drawWith('agents/coder', extra))).toContain('‘캐릭터보다 우선하는 것’ 절이 없습니다.');
    expect(main(draw('agents/coder').body)).not.toContain('절이 없습니다');
  });
});

/** Antigravity CLI 에이전트(결정 0077 단계 4: 나눠 쓰기, 로그인 전이라 확인 필요). */
const SCOUT = extraOf<ExtraAgentsDetail>('agents/scout');
const AGY = NEW.options.harnesses.find((h) => h.value === 'antigravity')!;

describe('에이전트 화면: Antigravity CLI', () => {
  it('하네스 선택지는 모델 slug와 "기본"뿐인 노력, 자기 샌드박스를 받지 않는다는 안내를 준다', () => {
    expect(AGY.label).toBe('Antigravity CLI');
    expect(AGY.provider_label).toBe('Google');
    expect(AGY.same_provider).toBe(false);
    expect(AGY.models[0]).toEqual({ value: '', label: '기본', about: 'Antigravity CLI가 정한 기본 모델을 씁니다. 어느 모델인지 실행 기록에 나오지 않아 비용은 중간 단가로 어림합니다.' });
    expect(AGY.models.map((m) => m.value)).toContain('gemini-4-hydrogen-high');
    expect(AGY.efforts.map((e) => e.value)).toEqual(['']);
    expect(AGY.own_isolation).toBe(false);
    expect(AGY.isolation_note).toContain('나눠 쓰는 샌드박스만');
    expect(AGY.builtin_note).toContain('search_web');
    expect(AGY.cost_note).toContain('어림');
    expect(AGY.data_boundaries.map((b) => b.value)).toEqual(['ask', 'allow', 'block']);
    const cc = NEW.options.harnesses.find((h) => h.value === 'claude-code')!;
    expect([cc.own_isolation, cc.isolation_note, cc.builtin_note, cc.cost_note]).toEqual([true, '', '', '']);
  });

  it('만들기: 처음 하네스(Claude Code)에서는 자기 샌드박스를 고를 수 있다', () => {
    const form = formTo(draw('agents/new').body, '/agents/new');
    const own = form.querySelector<HTMLOptionElement>('select[name="isolation"] option[value="own"]')!;
    expect(own.disabled).toBe(false);
    expect(main(draw('agents/new').body)).not.toContain(AGY.isolation_note);
  });

  it('만들기: 처음 하네스가 Antigravity면 모델 목록이 slug이고 자기 샌드박스를 막고 안내를 보인다', () => {
    const body = drawWith('agents/new', { ...NEW, form: { ...NEW.form, harness: 'antigravity', data_boundary: 'ask' } });
    const form = formTo(body, '/agents/new');
    const opts = (name: string) => [...form.querySelectorAll<HTMLOptionElement>(`select[name="${name}"] option`)];
    expect(opts('model').map((o) => o.value)).toEqual(AGY.models.map((m) => m.value));
    expect(opts('effort').map((o) => o.value)).toEqual(['']);
    expect(opts('isolation').find((o) => o.value === 'own')!.disabled).toBe(true);
    expect(opts('data_boundary').map((o) => o.value)).toEqual(['ask', 'allow', 'block']);
    const text = main(body);
    for (const note of [AGY.isolation_note, AGY.builtin_note, AGY.cost_note, AGY.tools_note]) expect(text).toContain(note);
  });

  it('세부: 하네스·모델 이름, 내장 도구·비용·격리 안내, 점검의 로그인 명령을 보인다', () => {
    const body = draw('agents/scout').body;
    const text = main(body);
    expect(SCOUT.agent.harness_label).toBe('Antigravity CLI');
    expect(SCOUT.agent.model_label).toBe('Gemini 4 Hydrogen (High)');
    expect(SCOUT.agent.isolation).toBe('shared');
    for (const note of [AGY.isolation_note, AGY.builtin_note, AGY.cost_note]) expect(text).toContain(note);
    const login = SCOUT.check.lines.find((l) => l.name === '로그인')!;
    expect(login.ok).toBe(false);
    expect(login.detail).toContain("sbx exec -it -e SSH_CLIENT='127.0.0.1 0 0'");
    expect(text).toContain(login.detail);
    // 하네스 구역의 모델·노력 목록은 지금 하네스(Antigravity)의 것이다.
    const form = formTo(body, SCOUT.urls.harness);
    expect(sent(form)).toEqual({ harness: 'antigravity', model: 'gemini-4-hydrogen-high', effort: '' });
  });
});

describe('에이전트 화면: 없는 에이전트와 캐릭터 개정', () => {
  it('없는 에이전트는 빈 상태와 목록 링크만 있다', () => {
    const { body } = draw('agents/missing');
    expect(main(body)).toContain('없는 에이전트입니다.');
    expect(body.querySelectorAll('main form')).toHaveLength(0);
    expect(body.querySelector('main a[href="/agents"]')).not.toBeNull();
  });

  it('개정: 내용을 보이고 되돌리기는 묻는 창 안의 폼이다', () => {
    const rev = extraOf<{ revision: { id: number; content: string }; restore_url: string; agent: { name: string; href: string } }>('agents/rev-old');
    const { body } = draw('agents/rev-old');
    expect(body.querySelector('h1')?.textContent).toBe(`개정 ${rev.revision.id}`);
    expect(body.querySelector(`main a[href="${rev.agent.href}"]`)?.textContent).toContain(rev.agent.name);
    expect(body.textContent).toContain(rev.revision.content);
    const form = formTo(body, rev.restore_url);
    expect(form.closest('dialog')).not.toBeNull();
    expect(squash(form.closest('dialog')?.textContent)).toContain('다음 새 세션부터 적용됩니다');
  });

  it('지금 내용과 같은 개정이면 되돌리기 대신 표지를 보인다', () => {
    const rev = extraOf<{ restore_url: string }>('agents/rev-current');
    const { body } = draw('agents/rev-current');
    expect(body.textContent).toContain('지금 내용');
    expect(formsTo(body, rev.restore_url)).toHaveLength(0);
  });

  it('없는 개정은 빈 상태 한 줄과 에이전트 링크', () => {
    const rev = extraOf<{ agent: { href: string } }>('agents/rev-missing');
    const { body } = draw('agents/rev-missing');
    expect(main(body)).toContain('없는 개정입니다.');
    expect(body.querySelectorAll('main form')).toHaveLength(0);
    expect(body.querySelector(`main a[href="${rev.agent.href}"]`)).not.toBeNull();
  });
});

/** 시험 데이터의 모든 에이전트 화면(묶음 full과 처음 쓰는 fresh). */
const agentPages = () => ['full', 'fresh'].flatMap((set) => pages(set).filter((p) => p.data.page === 'agents'));

describe('에이전트 화면: 바깥 글은 글로만 넣고, 빈 값에 견딘다', () => {
  const BAIT = '<i data-bait="1">x</i><img src="x" data-bait="1"><script data-bait="1"></script>';
  const poison = (value: unknown, key = ''): unknown => {
    if (typeof value === 'string') return ['view', 'rank', 'status', 'harness', 'isolation', 'tone', 'status_tone', 'max_grade', 'data_boundary', 'model', 'effort', 'value'].includes(key) || /^\d{4}-/.test(value) || value.startsWith('/') ? value : `${value}${BAIT}`;
    if (Array.isArray(value)) return value.map((v) => poison(v, key));
    if (value && typeof value === 'object') return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, k === 'consts' || k === 'snapshot' || k === 'csrf' ? v : poison(v, k)]));
    return value;
  };

  it('이름·소개·까닭·점검 글·인사 보고에 태그를 심어도 요소로 생기지 않는다', () => {
    for (const p of agentPages()) {
      const data = poison(p.data) as PageData;
      const body = render(data, p.url);
      expect(body.querySelectorAll('[data-bait]').length, p.name).toBe(0);
      clear();
    }
  });

  /** 비어 올 수 있다고 계약에 적힌 칸. */
  const NULLABLE = new Set([
    'avatar_url', 'avatar', 'effort_label', 'status_reason', 'sandbox', 'memory_mib', 'harness_version', 'room_budget_usd', 'run_timeout_secs',
    'daily_budget_usd', 'fingerprint', 'content', 'error', 'content_bytes', 'last_failure', 'avg_secs', 'avg_cost_usd', 'done_ratio', 'at',
    'ok', 'live', 'delete_block', 'greet_block', 'create_block', 'default',
    // options.memory_mib와 options.limits.*는 범위 객체라 비지 않는다(같은 이름의 agent.* 칸만 비어 올 수 있다).
  ]);
  const nulled = (value: unknown, key = ''): unknown => {
    if (Array.isArray(value)) return value.map((v) => nulled(v, key));
    if (value && typeof value === 'object') {
      return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, k === 'consts' || k === 'snapshot' ? v : NULLABLE.has(k) && key !== 'limits' && key !== 'options' ? null : nulled(v, k)]));
    }
    return value;
  };
  const emptied = (value: unknown, key = ''): unknown => {
    if (Array.isArray(value)) return [];
    if (value && typeof value === 'object') {
      return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, k === 'consts' || k === 'snapshot' ? v : emptied(v, k)]));
    }
    return value;
  };
  const crashed = (data: PageData, url: string) => render(data, url).textContent?.includes('이 화면을 그리지 못했습니다') ?? false;

  for (const p of agentPages()) {
    it(`${p.set}:${p.name}: 비어 올 수 있는 칸이 null이어도 그린다`, () => {
      expect(crashed(nulled(p.data) as PageData, p.url)).toBe(false);
    });
    it(`${p.set}:${p.name}: 목록이 모두 비어도 그린다`, () => {
      expect(crashed(emptied(p.data) as PageData, p.url)).toBe(false);
    });
  }
});
