// Code mode 화면(결정 0070): 설정의 켜기·끄기와 자동화의 프로그램 기록.
// 개편 전 화면에 없던 기능이라 기능 보존 기준 목록(parity_baseline.txt)에는 없다. 새 기능의 보존은 여기서 지킨다.
import { afterEach, describe, expect, it } from 'vitest';
// 화면 부품의 내용을 보므로 탭으로 나누지 않고 통째로 그린다(결정 0083). 메뉴·탭은 renderTab으로 본다.
import { clear, page, render as renderTab, renderWhole as render } from './helpers';

afterEach(clear);

/** `/code-mode` 폼마다 숨은 값(csrf·back은 빼고). */
function codeModeForms(body: HTMLElement): Record<string, string>[] {
  return [...body.querySelectorAll('form[action="/code-mode"]')].map((form) =>
    Object.fromEntries(
      [...form.querySelectorAll<HTMLInputElement>('input[type="hidden"]')]
        .filter((i) => i.name !== 'csrf' && i.name !== 'back')
        .map((i) => [i.name, i.value]),
    ),
  );
}

function section(body: HTMLElement, id: string): HTMLElement {
  const found = body.querySelector<HTMLElement>(`section#${id}`);
  expect(found, id).not.toBeNull();
  return found!;
}

describe('설정: Code mode 구역', () => {
  it('꺼져 있고 확인 전이면 확인 창이 켜기를 보낸다(확인 값 포함)', () => {
    const p = page('healthy', '/settings');
    const cm = section(render(p.data, p.url), 'code-mode');
    expect(cm.querySelector('h2')?.textContent).toBe('Code mode(실험)');
    expect(cm.textContent).toContain('꺼짐');
    expect(codeModeForms(cm)).toEqual([{ enabled: 'on', confirm: '1' }]);
    // 확인 창이 안내 여섯 줄을 보인다(결정 0082로 같은 줄을 되풀이하던 "알아 둘 것" 펼침은 뺐다).
    const items = [...cm.querySelectorAll('dialog li')].map((li) => li.textContent);
    for (const point of p.data.consts.code_mode.points) {
      expect(items.filter((text) => text === point)).toHaveLength(1);
    }
    expect(cm.querySelector('dialog')?.textContent).toContain(p.data.consts.code_mode.confirm_question);
    expect(cm.querySelector('button[disabled]')).toBeNull();
  });

  it('켜져 있으면 끄기만 보내고, 대화 세션과 뒤에서 도는 프로그램을 적는다', () => {
    const p = page('full', '/settings');
    const cm = section(render(p.data, p.url), 'code-mode');
    expect(cm.textContent).toContain('켜짐');
    expect(codeModeForms(cm)).toEqual([{ enabled: 'off' }]);
    expect(cm.textContent).toContain('지금 대화 세션: Code mode 세션');
    expect(cm.textContent).toContain('뒤에서 도는 프로그램: 1개');
    expect(cm.querySelector('dialog')).toBeNull();
  });

  it('쓸 수 없으면 까닭을 보이고 끄기만 있다', () => {
    const p = page('troubled', '/settings');
    const cm = section(render(p.data, p.url), 'code-mode');
    expect(cm.textContent).toContain('사용 불가');
    expect(cm.textContent).toContain('지금은 쓸 수 없습니다.');
    expect(cm.textContent).toContain(p.data.snapshot.code_mode.ui.reason ?? '없음');
    expect(codeModeForms(cm)).toEqual([{ enabled: 'off' }]);
  });

  it('설정 파일이 껐으면 켜기 단추는 눌리지 않고 까닭을 적는다', () => {
    const p = page('alt', '/settings');
    const cm = section(render(p.data, p.url), 'code-mode');
    expect(cm.textContent).toContain('설정 파일이 꺼 둠');
    expect(cm.textContent).toContain('enabled = false');
    const disabled = cm.querySelectorAll('button[disabled]');
    expect(disabled).toHaveLength(1);
    expect(disabled[0].textContent).toContain('Code mode 켜기');
    expect(codeModeForms(cm).some((f) => f.enabled === 'on')).toBe(false);
  });

  it('꺼져 있어도 실행기 점검이 실패했으면 알린다', () => {
    const p = page('fresh', '/settings');
    const cm = section(render(p.data, p.url), 'code-mode');
    expect(cm.textContent).toContain('프로그램 실행기 점검이 실패했습니다');
  });
});

describe('자동화: Code mode 프로그램 구역', () => {
  it('프로그램마다 한 줄이고, 접으면 코드·호출·값이 있다', () => {
    const p = page('full', '/automation');
    const body = render(p.data, p.url);
    const programs = p.data.snapshot.code_mode.programs;
    const list = section(body, 'programs');
    expect(list.querySelector('h2')?.textContent).toBe('Code mode 프로그램');
    expect(list.querySelectorAll('details')).toHaveLength(programs.length);
    // 상태 배지: 끝·예외로 끝남·시간 초과로 멈춤·멈춤·실행 중이 모두 나온다.
    for (const label of ['실행 중', '끝', '예외로 끝남', '시간 초과로 멈춤', '멈춤']) {
      expect(list.textContent, label).toContain(label);
    }
    expect(list.textContent).toContain('백그라운드');
    expect(list.textContent).toContain('mail_search 1번, calendar_read 1번, mail_read 3번, 셸 명령 1번, 파일 쓰기 1번(거부 1)');
    // 코드는 글로만 들어간다(상자 하나에 프로그램 하나).
    const done = programs.find((x) => x.ui.calls.length === 7)!;
    expect(list.querySelector(`[aria-label="프로그램 ${done.id} 코드"]`)?.textContent).toBe(done.code);
  });

  it('호출마다 한 줄이고 권한 판단 이름이 있으며, 거부된 호출은 까닭을 보인다', () => {
    const p = page('full', '/automation');
    const list = section(render(p.data, p.url), 'programs');
    const done = p.data.snapshot.code_mode.programs.find((x) => x.ui.calls.length === 7)!;
    const fold = list.querySelector(`[aria-label="프로그램 ${done.id} 코드"]`)!.closest('details')!;
    // 호출 줄: 프로그램 하나의 접힌 곳 안에서 호출 목록의 줄만(코드 상자는 줄이 아니다).
    const calls = [...fold.querySelectorAll('li')];
    expect(calls).toHaveLength(7);
    const heads = calls.map((li) => li.querySelector('.title')?.textContent?.replace(/\s+/g, ' ').trim());
    expect(heads[0]).toBe('1. mail_search 허용');
    expect(heads[5]).toBe('6. 셸 명령 허용');
    expect(heads[6]).toBe('7. 파일 쓰기 거부');
    expect(calls[6].textContent).toContain('실행 범위 밖이다: /workspace/notes에는 쓸 수 없다');
    expect(calls[5].textContent).toContain('실패: ');
    // 훅이 끝나지 않은 호출과 훅이 잘못 답한 호출도 이름이 있다.
    expect(list.textContent).toContain('훅 미완료');
    expect(list.textContent).toContain('훅 실패');
  });

  it('값이 잘렸으면 전체 글자 수를 알리고, 일부만 걸린 격리는 눈에 띈다', () => {
    const p = page('full', '/automation');
    const list = section(render(p.data, p.url), 'programs');
    expect(list.textContent).toMatch(/전체 [\d,]+자 중 앞부분만 남아 있습니다\./);
    expect(list.textContent).toContain('커널 샌드박스가 일부만 걸림');
  });

  it('프로그램이 없으면 한 줄로 알린다', () => {
    const p = page('healthy', '/automation');
    const list = section(render(p.data, p.url), 'programs');
    expect(list.textContent).toContain('돌린 프로그램이 없습니다.');
    expect(list.querySelector('details')).toBeNull();
  });
});
