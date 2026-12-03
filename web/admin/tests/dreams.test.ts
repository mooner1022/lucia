// 꿈 화면(결정 0079): 밤의 정리의 일기·교훈(B3)·돌아볼 것·설정, 그리고 기억의 보관함.
// 개편 전 화면에 없던 기능이라 기능 보존 기준 목록(parity_baseline.txt)에는 없다. 새 기능의 보존은 여기서 지킨다.
import { afterEach, describe, expect, it } from 'vitest';
import type { PageData } from '../src/lib/types';
import type { ExtraDreamsDreams } from '../src/lib/types.gen';
import { clear, page, render } from './helpers';

afterEach(clear);

const extraOf = (data: PageData) => data.extra as ExtraDreamsDreams;

function section(body: HTMLElement, id: string): HTMLElement {
  const found = body.querySelector<HTMLElement>(`section#${id}`);
  expect(found, id).not.toBeNull();
  return found!;
}

const rowsOf = (el: HTMLElement) => [...el.querySelectorAll('tbody tr')];

describe('꿈 화면: 메뉴와 일기', () => {
  it('메뉴의 Lucia 묶음에 있고 지금 화면으로 표시된다', () => {
    const p = page('healthy', '/dreams');
    const body = render(p.data, p.url);
    const link = [...body.querySelectorAll<HTMLAnchorElement>('nav a[href="/dreams"]')].find((a) => a.textContent?.includes('꿈'));
    expect(link).toBeDefined();
    expect(link!.getAttribute('aria-current')).toBe('page');
    expect(body.querySelector('h1')?.textContent).toContain('꿈');
  });

  it('밤마다 시작·걸린 시간·결과·단계의 글·정리한 줄·돌아볼 것을 보인다', () => {
    const p = page('healthy', '/dreams');
    const x = extraOf(p.data);
    const diary = section(render(p.data, p.url), 'dream-diary');
    expect(diary.textContent).toContain(x.schedule);
    const rows = rowsOf(diary);
    expect(rows.length).toBe(x.nights.length);
    x.nights.forEach((n, i) => {
      const text = rows[i].textContent ?? '';
      for (const v of [n.night, n.started, n.took]) expect(text, n.night).toContain(v);
      expect(text, n.night).toContain(n.ok ? '끝남' : '문제 있음');
      for (const s of n.stages) {
        expect(text).toContain(s.label);
        expect(text).toContain(s.text);
      }
      for (const r of n.removed) expect(text).toContain(`${r.label} ${r.count}`);
      if (n.note) expect(text).toContain(n.note);
      const cells = [...rows[i].querySelectorAll('td, th')].map((td) => td.textContent?.trim());
      expect(cells).toContain(String(n.removed_total));
      expect(cells).toContain(String(n.review_count));
    });
    // 표본에 잘 끝난 밤, 단계가 실패한 밤, 끝나지 않은 밤이 모두 있다(위 검사가 헛돌지 않게).
    expect(x.nights.some((n) => n.ok)).toBe(true);
    expect(x.nights.some((n) => !n.ok && n.stages.length > 0)).toBe(true);
    expect(x.nights.some((n) => n.stages.length === 0)).toBe(true);
    expect(x.nights.some((n) => n.note !== '')).toBe(true);
  });

  it('마지막 결과와 "지금 꾸기" 단추가 있다', () => {
    const p = page('healthy', '/dreams');
    const x = extraOf(p.data);
    const diary = section(render(p.data, p.url), 'dream-diary');
    expect(x.last_dream).not.toBeNull();
    expect(diary.textContent).toContain(x.last_dream!.text);
    const form = diary.querySelector<HTMLFormElement>('form[action="/dreams/run"]');
    expect(form).not.toBeNull();
    expect(form!.method).toBe('post');
    expect(form!.textContent).toContain('지금 꾸기');
  });

  it('꿈이 꺼져 있으면 알린다', () => {
    const p = page('healthy', '/dreams');
    expect(section(render(p.data, p.url), 'dream-diary').textContent).not.toContain('꿈이 꺼져 있습니다');
    clear();
    const data = structuredClone(p.data) as PageData;
    extraOf(data).enabled = false;
    expect(section(render(data, p.url), 'dream-diary').textContent).toContain('꿈이 꺼져 있습니다');
  });

  it('막 설치한 상태에서는 꾼 꿈도 돌아볼 것도 없다고 알린다', () => {
    const p = page('fresh', '/dreams');
    const body = render(p.data, p.url);
    expect(section(body, 'dream-diary').textContent).toContain('아직 꾼 꿈이 없습니다.');
    expect(section(body, 'dream-diary').textContent).toContain('아직 실행 기록이 없습니다');
    expect(section(body, 'dream-review').textContent).toContain('돌아볼 것이 없습니다.');
    // 설정 폼은 그대로 있다.
    expect(section(body, 'dream-settings').querySelector('form[action="/dreams/settings"]')).not.toBeNull();
  });
});

describe('꿈 화면: 단계·비용·미룸', () => {
  it('단계마다 상태 이름표를 달고, 밤마다 비용을 보인다', () => {
    const p = page('healthy', '/dreams');
    const x = extraOf(p.data);
    const diary = section(render(p.data, p.url), 'dream-diary');
    const rows = rowsOf(diary);
    x.nights.forEach((n, i) => {
      const cells = [...rows[i].querySelectorAll('td, th')].map((td) => td.textContent?.trim());
      expect(cells, n.night).toContain(n.cost);
      // 단계 하나가 한 줄이고, 줄마다 상태 이름표(함·건너뜀·미룸·실패)와 단계 이름·글이 있다.
      const lines = [...rows[i].querySelectorAll('p')].filter((el) => n.stages.some((s) => el.textContent?.includes(`${s.label}: `)));
      expect(lines.length, n.night).toBe(n.stages.length);
      n.stages.forEach((s, k) => {
        expect(lines[k].querySelector('.badge')?.textContent?.trim(), `${n.night} ${s.key}`).toBe(s.state_label);
        expect(lines[k].textContent).toContain(`${s.label}: ${s.text}`);
      });
    });
    // 표본에 여덟 단계(평가·내일 준비 포함)가 다 있는 밤, 미룬 단계, 실패한 단계가 있다(위 검사가 헛돌지 않게).
    expect(x.nights.some((n) => n.stages.length === 8)).toBe(true);
    expect(x.nights.some((n) => n.stages.some((s) => s.key === 'evaluate' && s.label === '평가'))).toBe(true);
    expect(x.nights.some((n) => n.stages.some((s) => s.state === 'deferred'))).toBe(true);
    expect(x.nights.some((n) => n.stages.some((s) => s.state === 'failed'))).toBe(true);
  });

  it('내일 준비 단계는 평가와 마무리 사이에 한 줄로 보이고, 여덟 단계의 하는 일을 접어 둔 목록으로 적는다', () => {
    const p = page('healthy', '/dreams');
    const x = extraOf(p.data);
    const diary = section(render(p.data, p.url), 'dream-diary');
    const night = x.nights.find((n) => n.stages.some((s) => s.key === 'tomorrow'))!;
    expect(night).toBeDefined();
    const keys = night.stages.map((s) => s.key);
    expect(keys.indexOf('tomorrow')).toBe(keys.indexOf('evaluate') + 1);
    expect(keys.indexOf('finish')).toBe(keys.indexOf('tomorrow') + 1);
    const tomorrow = night.stages[keys.indexOf('tomorrow')];
    expect(tomorrow.label).toBe('내일 준비');
    const row = rowsOf(diary)[x.nights.indexOf(night)];
    expect(row.textContent).toContain(`${tomorrow.label}: ${tomorrow.text}`);
    // 단계 설명 목록: 접혀 있고, 데몬이 준 여덟 줄(이름과 글)이 순서대로 있다.
    expect(x.stage_rules.length).toBe(8);
    expect(x.stage_rules.map((r) => r.key)).toEqual(['prepare', 'cleanup', 'review', 'reflect', 'consolidate', 'evaluate', 'tomorrow', 'finish']);
    const box = [...diary.querySelectorAll('details')].find((d) => d.querySelector('summary')?.textContent?.includes('단계마다 하는 일'))!;
    expect(box).toBeDefined();
    expect(box.open).toBe(false);
    const items = [...box.querySelectorAll('li')];
    expect(items.length).toBe(8);
    x.stage_rules.forEach((r, i) => {
      expect(items[i].querySelector('strong')?.textContent).toBe(r.label);
      expect(items[i].textContent).toBe(`${r.label}: ${r.text}`);
    });
    // 밤이 하나도 없어도 설명은 있다.
    clear();
    const fresh = page('fresh', '/dreams');
    const freshBox = [...section(render(fresh.data, fresh.url), 'dream-diary').querySelectorAll('details')].find((d) => d.querySelector('summary')?.textContent?.includes('단계마다 하는 일'));
    expect(freshBox).toBeDefined();
    expect(freshBox!.querySelectorAll('li').length).toBe(8);
  });

  it('단계 설명의 바깥 글은 글로만 넣는다', () => {
    const p = page('healthy', '/dreams');
    const data = structuredClone(p.data) as PageData;
    const x = extraOf(data);
    x.stage_rules[6].text = '<b data-bait="1">내일</b>';
    x.tomorrow_note = '<i data-bait="2">도움말</i>';
    x.compact_note = '<u data-bait="3">압축</u>';
    const body = render(data, p.url);
    expect(body.querySelector('[data-bait]')).toBeNull();
    expect(section(body, 'dream-diary').textContent).toContain('<b data-bait="1">내일</b>');
    const settings = section(body, 'dream-settings').textContent ?? '';
    expect(settings).toContain('<i data-bait="2">도움말</i>');
    expect(settings).toContain('<u data-bait="3">압축</u>');
  });

  it('모델 단계를 미룬 밤에만 미룸 글을 보인다', () => {
    const p = page('healthy', '/dreams');
    const x = extraOf(p.data);
    const rows = rowsOf(section(render(p.data, p.url), 'dream-diary'));
    expect(x.nights.some((n) => n.pending)).toBe(true);
    expect(x.nights.some((n) => !n.pending)).toBe(true);
    x.nights.forEach((n, i) => {
      const text = rows[i].textContent ?? '';
      if (n.pending) {
        expect(n.pending_label).not.toBe('');
        expect(text, n.night).toContain(n.pending_label);
      } else {
        expect(n.pending_label).toBe('');
        expect(text, n.night).not.toContain('모델 단계를 미룸');
      }
    });
  });
});

describe('꿈 화면: 밤마다의 연산', () => {
  const opRow = (scope: HTMLElement, line: string) => {
    const li = [...scope.querySelectorAll<HTMLElement>('li')].find((el) => el.textContent?.includes(line));
    expect(li, line).toBeDefined();
    return li!;
  };

  it('연산이 있는 밤마다 접어 두고, 요약과 연산 줄을 상태·종류·까닭·닿는 항목·때와 함께 보인다', () => {
    const p = page('healthy', '/dreams');
    const x = extraOf(p.data);
    const ops = section(render(p.data, p.url), 'dream-ops');
    const withOps = x.nights.filter((n) => n.ops.length > 0);
    expect(withOps.length).toBeGreaterThan(0);
    const details = [...ops.querySelectorAll('details')];
    expect(details.length).toBe(x.nights.filter((n) => n.ops.length > 0 || n.can_undo).length);
    // 가장 최근 밤만 펼쳐 둔다.
    expect(details.map((d) => d.open)).toEqual(details.map((_, i) => i === 0));
    for (const n of withOps) {
      const box = details.find((d) => d.querySelector('summary')?.textContent?.includes(`${n.night} 밤`));
      expect(box, n.night).toBeDefined();
      expect(box!.querySelector('summary')!.textContent).toContain(n.ops_summary);
      expect(box!.querySelectorAll('li').length, n.night).toBe(n.ops.length);
      for (const o of n.ops) {
        const row = opRow(box!, o.line);
        const text = row.textContent ?? '';
        expect(text, String(o.id)).toContain(o.status_label);
        expect(text).toContain(o.kind_label);
        expect(text).toContain(o.at);
        if (o.reason) expect(text).toContain(o.reason);
        if (o.decided) expect(text).toContain(o.decided);
        else expect(text).not.toContain('정한 때');
        for (const i of o.items) {
          const link = row.querySelector<HTMLAnchorElement>(`a[href="${i.href}"]`);
          expect(link, `${o.id} ${i.name}`).not.toBeNull();
          expect(link!.textContent).toBe(i.name);
        }
      }
    }
    // 표본에 모든 상태가 있다(적용·보류·물어보기·버림·되돌림·사용자가 버림).
    const states = new Set(withOps.flatMap((n) => n.ops.map((o) => o.status)));
    for (const s of ['applied', 'held', 'ask', 'discarded', 'undone', 'dismissed']) expect(states.has(s), s).toBe(true);
    // 연산 줄의 `[[이름]]`은 글 그대로다(링크는 닿는 항목에서만 온다).
    expect(ops.textContent).toContain('[[coffee]]');
  });

  it('연산마다 [되돌리기] 폼은 지금 되돌릴 수 있는 것에만 있다', () => {
    const p = page('healthy', '/dreams');
    const x = extraOf(p.data);
    const ops = section(render(p.data, p.url), 'dream-ops');
    const all = x.nights.flatMap((n) => n.ops);
    expect(all.some((o) => o.undoable)).toBe(true);
    expect(all.some((o) => !o.undoable && o.undo_action !== '')).toBe(true);
    for (const o of all) {
      // 모든 연산에 주소가 채워져 있어도, 폼은 undoable일 때만 그린다.
      const form = ops.querySelector<HTMLFormElement>(`form[action="${o.undo_action}"]`);
      if (!o.undoable) {
        expect(form, `되돌릴 수 없는 연산 ${o.id}`).toBeNull();
        continue;
      }
      expect(form, String(o.id)).not.toBeNull();
      expect(form!.method).toBe('post');
      expect(form!.textContent).toContain('되돌리기');
      expect(form!.closest('li')?.textContent).toContain(o.line);
    }
    expect(ops.querySelectorAll('form[action^="/dreams/ops/"]').length).toBe(all.filter((o) => o.undoable).length);
  });

  it('[이 밤을 통째로 되돌리기]는 되돌릴 수 있는 밤에만 있고, 보내기 전에 설명과 함께 묻는다', () => {
    const p = page('healthy', '/dreams');
    const x = extraOf(p.data);
    const body = render(p.data, p.url);
    const ops = section(body, 'dream-ops');
    expect(x.nights.some((n) => n.can_undo)).toBe(true);
    expect(x.nights.some((n) => !n.can_undo && n.undo_action !== '')).toBe(true);
    for (const n of x.nights) {
      const forms = ops.querySelectorAll<HTMLFormElement>(`form[action="${n.undo_action}"]`);
      if (!n.can_undo) {
        expect(forms.length, `되돌릴 수 없는 밤 ${n.night}`).toBe(0);
        continue;
      }
      // 묻는 창 안에 폼이 있고, 창의 글이 되돌리기의 설명이다. 열기 단추는 폼 밖에 있어 그것만으로는 보내지 않는다.
      expect(forms.length, n.night).toBe(1);
      const dialog = forms[0].closest('dialog');
      expect(dialog, n.night).not.toBeNull();
      expect(dialog!.textContent).toContain(x.undo_note);
      expect(dialog!.querySelector('button[type="submit"]')?.textContent).toContain('되돌리기');
      const opener = [...dialog!.parentElement!.querySelectorAll('button')].find((b) => !dialog!.contains(b) && b.textContent?.includes('이 밤을 통째로 되돌리기'));
      expect(opener, n.night).toBeDefined();
      expect(opener!.closest('form')).toBeNull();
    }
    // 연산 구역 밖에는 되돌리기 폼이 없다.
    expect(body.querySelectorAll('form[action$="/undo"]').length).toBe(x.nights.filter((n) => n.can_undo).length + x.nights.flatMap((n) => n.ops).filter((o) => o.undoable).length);
  });

  it('연산이 하나도 없으면 없다고 알린다', () => {
    const p = page('fresh', '/dreams');
    const body = render(p.data, p.url);
    const ops = section(body, 'dream-ops');
    expect(ops.textContent).toContain('통합이 낸 연산이 아직 없습니다.');
    expect(ops.querySelector('details')).toBeNull();
    expect(body.querySelector('form[action$="/undo"]')).toBeNull();
  });
});

describe('꿈 화면: 확인이 필요한 것', () => {
  it('일기 앞에, 보류한 것과 물어볼 것을 한 줄·까닭·질문·닿는 항목과 함께 보인다', () => {
    const p = page('healthy', '/dreams');
    const x = extraOf(p.data);
    const body = render(p.data, p.url);
    const waiting = section(body, 'dream-waiting');
    expect(waiting.compareDocumentPosition(section(body, 'dream-diary')) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(waiting.textContent).toContain(x.waiting_note);
    // 건수는 보류·물어보기와 열린 제안을 합한 수다. 보류·물어보기 줄이 먼저(첫 목록)이고, 제안 줄은 그 뒤에 따로 있다.
    expect(waiting.textContent).toContain(`${x.waiting_total}건`);
    expect(x.waiting_total).toBe(x.waiting.length + x.suggestions.length);
    const rows = [...waiting.querySelector('ul')!.children];
    expect(rows.length).toBe(x.waiting.length);
    x.waiting.forEach((w, i) => {
      const text = rows[i].textContent ?? '';
      for (const v of [w.line, w.status_label, w.kind_label, w.night, w.at]) expect(text, String(w.id)).toContain(v);
      if (w.reason) expect(text).toContain(w.reason);
      else expect(text).not.toContain('까닭');
      if (w.question) expect(text).toContain(w.question);
      else expect(text).not.toContain('질문');
      for (const it of w.items) expect(rows[i].querySelector(`a[href="${it.href}"]`)?.textContent, `${w.id} ${it.name}`).toBe(it.name);
    });
    // 표본에 보류 둘(그 가운데 하나는 옛 밤의 것)과 물어보기 하나가 있다.
    expect(x.waiting.filter((w) => w.question !== null).length).toBe(1);
    expect(x.waiting.filter((w) => w.question === null).length).toBeGreaterThanOrEqual(2);
    expect(new Set(x.waiting.map((w) => w.night)).size).toBeGreaterThan(1);
  });

  it('보류는 [적용]·[버리기], 물어보기는 [닫기]만 있다', () => {
    const p = page('healthy', '/dreams');
    const x = extraOf(p.data);
    const waiting = section(render(p.data, p.url), 'dream-waiting');
    const rows = [...waiting.querySelector('ul')!.children];
    x.waiting.forEach((w, i) => {
      const forms = [...rows[i].querySelectorAll<HTMLFormElement>('form')];
      const dismiss = forms.find((f) => f.getAttribute('action') === w.dismiss_action);
      expect(dismiss, `${w.id} 닫기`).toBeDefined();
      expect(dismiss!.method).toBe('post');
      expect(dismiss!.textContent).toContain(w.dismiss_label);
      const apply = forms.find((f) => f.getAttribute('action') === `/dreams/ops/${w.id}/apply`);
      if (w.apply_action) {
        expect(apply, `${w.id} 적용`).toBeDefined();
        expect(apply!.getAttribute('action')).toBe(w.apply_action);
        expect(apply!.method).toBe('post');
        expect(apply!.textContent).toContain('적용');
        expect(w.dismiss_label).toBe('버리기');
        expect(forms.length).toBe(2);
      } else {
        // 물어보기에는 적용이 없다.
        expect(apply, `${w.id} 적용 없음`).toBeUndefined();
        expect(w.dismiss_label).toBe('닫기');
        expect(forms.length).toBe(1);
      }
    });
    expect(waiting.querySelectorAll('form[action^="/dreams/ops/"][action$="/apply"]').length).toBe(x.waiting.filter((w) => w.apply_action).length);
  });

  it('확인이 필요한 것이 없으면 구역을 그리지 않는다', () => {
    const fresh = page('fresh', '/dreams');
    expect(extraOf(fresh.data).waiting.length).toBe(0);
    expect(render(fresh.data, fresh.url).querySelector('section#dream-waiting')).toBeNull();
    clear();
    const p = page('healthy', '/dreams');
    const data = structuredClone(p.data) as PageData;
    extraOf(data).waiting = [];
    extraOf(data).suggestions = [];
    extraOf(data).waiting_total = 0;
    const body = render(data, p.url);
    expect(body.querySelector('section#dream-waiting')).toBeNull();
    expect(body.querySelector('form[action$="/apply"]')).toBeNull();
    expect(body.querySelector('form[action$="/dismiss"]')).toBeNull();
    expect(body.querySelector('form[action$="/skip"]')).toBeNull();
  });

  it('보류와 물어볼 것이 없어도 열린 제안이 있으면 구역을 보인다', () => {
    const p = page('healthy', '/dreams');
    const data = structuredClone(p.data) as PageData;
    const x = extraOf(data);
    x.waiting = [];
    x.waiting_total = x.suggestions.length;
    const waiting = section(render(data, p.url), 'dream-waiting');
    expect(waiting.textContent).toContain(`${x.suggestions.length}건`);
    expect(waiting.querySelectorAll('form[action^="/dreams/suggestions/"]').length).toBeGreaterThan(0);
    expect(waiting.querySelector('form[action^="/dreams/ops/"]')).toBeNull();
  });
});

describe('꿈 화면: 제안(B3-나)', () => {
  const suggestionsOf = (set = 'healthy') => {
    const p = page(set, '/dreams');
    const x = extraOf(p.data);
    const waiting = section(render(p.data, p.url), 'dream-waiting');
    return { p, x, waiting };
  };
  const rowFor = (waiting: HTMLElement, id: number) => {
    const form = waiting.querySelector(`form[action="/dreams/suggestions/${id}/skip"]`);
    expect(form, String(id)).not.toBeNull();
    return form!.closest('li')!;
  };

  it('열린 제안마다 종류·제목·근거·하는 일·출처·만든 때·기한을 데몬이 준 글 그대로 보인다', () => {
    const { x, waiting } = suggestionsOf();
    expect(x.suggestions.length).toBe(11);
    expect(waiting.querySelector('h3')?.textContent).toBe(x.suggestions_count);
    expect(waiting.textContent).toContain(x.suggestions_note);
    expect(waiting.textContent).toContain(x.bundle_note);
    for (const s of x.suggestions) {
      const row = rowFor(waiting, s.id);
      const text = row.textContent ?? '';
      for (const v of [s.kind_label, s.title, s.detail, s.note, s.from_label, s.night, s.created, s.expires]) expect(text, String(s.id)).toContain(v);
      expect(row.querySelector('.badge')?.textContent?.trim(), String(s.id)).toBe(s.kind_label);
    }
    // 표본에 코드가 만든 것과 모델이 낸 것, 종류가 모두 있다.
    expect(new Set(x.suggestions.map((s) => s.from_label)).size).toBe(2);
    expect(new Set(x.suggestions.map((s) => s.kind)).size).toBe(11);
  });

  it('새 종류 셋: 틀 넓히기·깨우는 문턱 조정은 [진행]과 [넘기기], 맡은 구역 제안은 글뿐이라 [확인]만 있다', () => {
    const { x, waiting } = suggestionsOf();
    const byKind = (kind: string) => x.suggestions.find((s) => s.kind === kind)!;
    for (const [kind, label] of [['widen_bounds', '틀 넓히기'], ['gate_threshold', '깨우는 문턱 조정'], ['zone', '맡은 구역 제안']]) {
      const s = byKind(kind);
      expect(s, kind).toBeDefined();
      expect(s.kind_label).toBe(label);
      // 이름표와 제목·근거는 데몬이 준 글이고, 이름표가 줄 맨 앞에 있다.
      const row = waiting.querySelector(`form[action="/dreams/suggestions/${s.id}/skip"]`)!.closest('li')!;
      expect(row.querySelector('.badge')?.textContent?.trim()).toBe(label);
      expect(row.textContent).toContain(s.title);
      expect(row.textContent).toContain(s.detail);
    }
    for (const kind of ['widen_bounds', 'gate_threshold']) {
      const s = byKind(kind);
      expect(s.apply_action).toBe(`/dreams/suggestions/${s.id}/apply`);
      expect(s.skip_label).toBe('넘기기');
      expect(waiting.querySelector(`form[action="${s.apply_action}"]`)?.textContent).toContain(s.apply_label);
    }
    const zone = byKind('zone');
    expect(zone.apply_action).toBeNull();
    expect(zone.skip_label).toBe('확인');
    expect(zone.tone).toBe('info');
    expect(waiting.querySelector(`form[action="/dreams/suggestions/${zone.id}/apply"]`)).toBeNull();
    expect(waiting.querySelector(`form[action="/dreams/suggestions/${zone.id}/skip"]`)?.textContent).toContain('확인');
    // 종류 목록에 셋의 하는 일 글이 있다.
    const rules = new Map(x.suggestion_rules.map((r) => [r[0], r[1]]));
    for (const label of ['틀 넓히기', '깨우는 문턱 조정', '맡은 구역 제안']) {
      expect(rules.has(label), label).toBe(true);
      const box = [...waiting.querySelectorAll('details')].find((d) => d.querySelector('summary')?.textContent?.includes('제안의 종류'))!;
      expect(box.textContent).toContain(rules.get(label)!);
    }
  });

  it('[진행]은 진행할 수 있는 제안에만, [넘기기|확인]은 모두에 있고, 모두 POST 폼이다', () => {
    const { x, waiting } = suggestionsOf();
    for (const s of x.suggestions) {
      const forms = [...rowFor(waiting, s.id).querySelectorAll<HTMLFormElement>('form')];
      const skip = forms.find((f) => f.getAttribute('action') === s.skip_action);
      expect(skip, `${s.id} 넘기기`).toBeDefined();
      expect(skip!.method).toBe('post');
      expect(skip!.textContent).toContain(s.skip_label);
      const apply = forms.find((f) => f.getAttribute('action') === `/dreams/suggestions/${s.id}/apply`);
      if (s.apply_action) {
        expect(apply, `${s.id} 진행`).toBeDefined();
        expect(apply!.getAttribute('action')).toBe(s.apply_action);
        expect(apply!.method).toBe('post');
        expect(apply!.textContent).toContain(s.apply_label);
        expect(s.skip_label).toBe('넘기기');
        expect(forms.length).toBe(2);
      } else {
        // 구조 제안: 읽고 [확인]만 누른다.
        expect(apply, `${s.id} 진행 없음`).toBeUndefined();
        expect(s.skip_label).toBe('확인');
        expect(forms.length).toBe(1);
      }
    }
    expect(waiting.querySelectorAll('form[action^="/dreams/suggestions/"][action$="/apply"]').length).toBe(x.suggestions.filter((s) => s.apply_action).length);
    expect(waiting.querySelectorAll('form[action^="/dreams/suggestions/"][action$="/skip"]').length).toBe(x.suggestions.length);
    expect(x.suggestions.some((s) => s.apply_action === null)).toBe(true);
  });

  it('종류마다 [진행]이 하는 일을 접어 둔 목록으로 적는다', () => {
    const { x, waiting } = suggestionsOf();
    expect(x.suggestion_rules.length).toBe(11);
    const box = [...waiting.querySelectorAll('details')].find((d) => d.querySelector('summary')?.textContent?.includes('제안의 종류'));
    expect(box).toBeDefined();
    expect(box!.open).toBe(false);
    for (const [label, rule] of x.suggestion_rules) {
      expect(box!.textContent).toContain(label);
      expect(box!.textContent).toContain(rule);
    }
  });

  it('열린 제안이 없으면 제안의 안내와 종류 목록을 그리지 않는다', () => {
    const p = page('healthy', '/dreams');
    const data = structuredClone(p.data) as PageData;
    const x = extraOf(data);
    x.suggestions = [];
    x.waiting_total = x.waiting.length;
    const waiting = section(render(data, p.url), 'dream-waiting');
    expect(waiting.textContent).not.toContain(x.suggestions_note);
    expect(waiting.textContent).not.toContain('제안의 종류');
    expect(waiting.querySelector('h3')).toBeNull();
    expect(waiting.querySelector('form[action^="/dreams/suggestions/"]')).toBeNull();
  });

  it('정해진 제안은 접어 둔 목록이고 결과 글·상태·정한 때·정한 이를 보이며, 폼이 없다', () => {
    const p = page('healthy', '/dreams');
    const x = extraOf(p.data);
    const done = section(render(p.data, p.url), 'dream-suggestions-decided');
    const box = done.querySelector('details')!;
    expect(box.open).toBe(false);
    expect(box.querySelector('summary')?.textContent).toContain(`정해진 제안 ${x.suggestions_decided.length}개`);
    const rows = [...box.querySelectorAll('li')];
    expect(rows.length).toBe(x.suggestions_decided.length);
    x.suggestions_decided.forEach((d, i) => {
      const text = rows[i].textContent ?? '';
      for (const v of [d.status_label, d.kind_label, d.title, d.night]) expect(text, String(d.id)).toContain(v);
      if (d.outcome_note) expect(text).toContain(d.outcome_note);
      if (d.decided) expect(text).toContain(d.decided);
      if (d.by_label) expect(text).toContain(d.by_label);
    });
    expect(done.querySelector('form')).toBeNull();
    // 표본에 진행함·넘김·무시와 결과 글이 모두 있다.
    expect(new Set(x.suggestions_decided.map((d) => d.status)).size).toBe(3);
    expect(x.suggestions_decided.some((d) => d.tone === 'ok')).toBe(true);
    expect(x.suggestions_decided.some((d) => d.tone === 'muted')).toBe(true);
    // 정해진 제안 구역은 열린 제안 구역과 따로라 열린 제안이 없어도 있다.
    clear();
    const none = structuredClone(p.data) as PageData;
    extraOf(none).suggestions_decided = [];
    const empty = section(render(none, p.url), 'dream-suggestions-decided');
    expect(empty.textContent).toContain('정해진 제안이 없습니다.');
  });

  it('막 설치한 상태에서는 제안이 하나도 없어 확인이 필요한 것 구역이 없다', () => {
    const p = page('fresh', '/dreams');
    const x = extraOf(p.data);
    expect(x.suggestions).toEqual([]);
    expect(x.suggestions_decided).toEqual([]);
    expect(x.waiting_total).toBe(0);
    const body = render(p.data, p.url);
    expect(body.querySelector('section#dream-waiting')).toBeNull();
    expect(section(body, 'dream-suggestions-decided').textContent).toContain('정해진 제안이 없습니다.');
  });

  it('비어 오는 칸(night, kind, title, detail, note, expires, status, decided)이 null이어도 그린다', () => {
    const p = page('healthy', '/dreams');
    const data = structuredClone(p.data) as PageData;
    const x = extraOf(data) as unknown as { suggestions: Record<string, unknown>[]; suggestions_decided: Record<string, unknown>[] };
    for (const s of x.suggestions) for (const k of ['night', 'kind', 'title', 'detail', 'note', 'expires', 'created']) s[k] = null;
    for (const d of x.suggestions_decided) for (const k of ['night', 'kind', 'title', 'status', 'decided', 'outcome_note', 'by_label']) d[k] = null;
    const body = render(data, p.url);
    expect(body.textContent).not.toContain('이 화면을 그리지 못했습니다');
    expect(section(body, 'dream-waiting').textContent).not.toContain('null');
    expect(section(body, 'dream-suggestions-decided').textContent).not.toContain('null');
    expect(section(body, 'dream-waiting').querySelectorAll('form[action$="/skip"]').length).toBe(11);
  });

  it('제안의 바깥 글(제목·근거·결과 글)은 글로만 넣는다', () => {
    const p = page('healthy', '/dreams');
    const data = structuredClone(p.data) as PageData;
    const x = extraOf(data);
    x.suggestions[0].title = '<b data-bait="1">제목</b>';
    x.suggestions[0].detail = '<img src=x data-bait="2">';
    x.suggestions[1].detail = '<i data-bait="3">근거</i>';
    x.suggestions_decided[0].title = '<u data-bait="4">옛 제목</u>';
    x.suggestions_decided[0].outcome_note = '<s data-bait="5">결과</s>';
    x.suggestions_note = '<em data-bait="6">설명</em>';
    x.suggestion_rules[0][1] = '<b data-bait="7">규칙</b>';
    const body = render(data, p.url);
    expect(body.querySelector('[data-bait]')).toBeNull();
    const waiting = section(body, 'dream-waiting').textContent ?? '';
    for (const bait of ['<b data-bait="1">제목</b>', '<img src=x data-bait="2">', '<i data-bait="3">근거</i>', '<em data-bait="6">설명</em>', '<b data-bait="7">규칙</b>']) {
      expect(waiting, bait).toContain(bait);
    }
    const done = section(body, 'dream-suggestions-decided').textContent ?? '';
    expect(done).toContain('<u data-bait="4">옛 제목</u>');
    expect(done).toContain('<s data-bait="5">결과</s>');
  });
});

describe('꿈 화면: 교훈', () => {
  const lessonsOf = (set = 'healthy') => {
    const p = page(set, '/dreams');
    return { p, x: extraOf(p.data), lessons: section(render(p.data, p.url), 'dream-lessons') };
  };
  const formIn = (scope: ParentNode, action: string) => {
    const form = scope.querySelector<HTMLFormElement>(`form[action="${action}"]`);
    expect(form, action).not.toBeNull();
    expect(form!.method).toBe('post');
    return form!;
  };
  const rowOf = (lessons: HTMLElement, action: string) => formIn(lessons, action).closest('li')!;

  it('구역은 일기 뒤·연산 앞에 있고, 개수와 설명 글을 데몬이 준 대로 보인다', () => {
    const p = page('healthy', '/dreams');
    const x = extraOf(p.data);
    const body = render(p.data, p.url);
    const lessons = section(body, 'dream-lessons');
    expect(section(body, 'dream-diary').compareDocumentPosition(lessons) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(lessons.compareDocumentPosition(section(body, 'dream-ops')) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(lessons.querySelector('h2')?.textContent).toContain('교훈');
    expect(lessons.textContent).toContain(x.lessons_count);
    expect(lessons.textContent).toContain(x.lessons_note);
  });

  it('쓰는 교훈마다 상태·만든 이·고정·글·범위·근거·실린 횟수·때·잠긴 까닭을 보인다', () => {
    const { x, lessons } = lessonsOf();
    expect(x.lessons.length).toBeGreaterThan(0);
    for (const l of x.lessons) {
      const row = rowOf(lessons, l.edit_action);
      const text = row.textContent ?? '';
      const badges = [...row.querySelectorAll('.badge')].map((b) => b.textContent?.trim());
      expect(badges, String(l.id)).toContain(l.status_label);
      expect(badges).toContain(l.origin_label);
      if (l.pinned_label) expect(badges).toContain(l.pinned_label);
      else expect(badges).not.toContain('고정');
      for (const v of [l.text, l.scope_label, l.shown_label, l.created, l.supported, `근거 ${l.evidence_count}개`]) expect(text, String(l.id)).toContain(v);
      if (l.evidence_latest) expect(text).toContain(l.evidence_latest);
      if (l.locked_note) expect(text).toContain(l.locked_note);
      if (l.negative_count > 0) expect(text).toContain(`부정 신호 ${l.negative_count}번`);
      else expect(text).not.toContain('부정 신호');
    }
    // 표본에 세 상태, 두 만든 이, 고정, 잠긴 까닭, 부정 신호, 아직 안 실린 것이 모두 있다(위 검사가 헛돌지 않게).
    expect(new Set(x.lessons.map((l) => l.status))).toEqual(new Set(['firm', 'applied', 'hypothesis']));
    expect(new Set(x.lessons.map((l) => l.origin))).toEqual(new Set(['dream', 'user']));
    expect(x.lessons.some((l) => l.pinned)).toBe(true);
    expect(x.lessons.some((l) => l.locked_note !== '')).toBe(true);
    expect(x.lessons.some((l) => l.negative_count > 0)).toBe(true);
    expect(x.lessons.some((l) => l.shown_count === 0)).toBe(true);
  });

  it('줄마다 [고정|고정 풀기]와 [내리기]는 POST 폼이고, 고정이면 풀기만 있다', () => {
    const { x, lessons } = lessonsOf();
    for (const l of x.lessons) {
      const row = rowOf(lessons, l.edit_action);
      const pin = formIn(row, l.pin_action);
      expect(pin.textContent).toContain(l.pin_label);
      expect(pin.getAttribute('action')).toBe(l.pinned ? `/dreams/lessons/${l.id}/unpin` : `/dreams/lessons/${l.id}/pin`);
      expect(row.querySelectorAll('form[action$="/pin"], form[action$="/unpin"]').length).toBe(1);
      expect(formIn(row, l.retire_action).textContent).toContain('내리기');
    }
    expect(x.lessons.some((l) => l.pinned) && x.lessons.some((l) => !l.pinned)).toBe(true);
    expect(lessons.querySelectorAll('form[action$="/retire"]').length).toBe(x.lessons.length);
  });

  it('[고치기]는 접어 둔 폼이고 글·낱말·실행 종류를 지금 값으로 채워 둔다', () => {
    const { x, lessons } = lessonsOf();
    for (const l of x.lessons) {
      const form = formIn(rowOf(lessons, l.edit_action), l.edit_action);
      expect(form.closest('details')?.open, String(l.id)).toBe(false);
      expect(form.closest('details')?.querySelector('summary')?.textContent).toContain('고치기');
      const text = form.querySelector<HTMLTextAreaElement>('textarea[name="text"]');
      expect(text, String(l.id)).not.toBeNull();
      expect(text!.value).toBe(l.text);
      expect(text!.required).toBe(true);
      expect(text!.maxLength).toBe(x.lesson_limits.text);
      const words = form.querySelector<HTMLInputElement>('input[name="words"]');
      expect(words?.type).toBe('text');
      expect(words?.value).toBe(l.words_value);
      expect(words?.required).toBe(false);
      expect(form.textContent).toContain(`${x.lesson_limits.words}개까지`);
      expect(form.textContent).toContain(`하나에 ${x.lesson_limits.word}자까지`);
      // 실행 종류: 이름은 데몬이 준 run_<값>, 켜면 on, 범위에 든 것만 켜져 있다. 빈 범위(모든 실행)면 하나도 켜지 않는다.
      expect(x.lesson_runs.length).toBe(7);
      for (const r of x.lesson_runs) {
        const box = form.querySelector<HTMLInputElement>(`input[name="${r.name}"]`);
        expect(box, `${l.id} ${r.name}`).not.toBeNull();
        expect(box!.type).toBe('checkbox');
        expect(box!.value).toBe('on');
        expect(box!.checked, `${l.id} ${r.name}`).toBe(l.runs.includes(r.value));
        expect(form.textContent).toContain(r.label);
      }
      expect(form.querySelectorAll('input[type="checkbox"]:checked').length).toBe(l.runs.length);
      expect(form.querySelector('button[type="submit"]')?.textContent).toContain('고치기');
    }
    expect(x.lessons.some((l) => l.runs.length === 0)).toBe(true);
    expect(x.lessons.some((l) => l.runs.length > 1 && l.words_value !== '')).toBe(true);
  });

  it('[교훈 더하기]는 빈 칸의 접어 둔 폼이다', () => {
    const { x, lessons } = lessonsOf();
    const form = formIn(lessons, x.lesson_add_action);
    expect(form.closest('li')).toBeNull();
    expect(form.closest('details')?.open).toBe(false);
    expect(form.closest('details')?.querySelector('summary')?.textContent).toContain('교훈 더하기');
    expect(form.querySelector<HTMLTextAreaElement>('textarea[name="text"]')?.value).toBe('');
    expect(form.querySelector<HTMLTextAreaElement>('textarea[name="text"]')?.maxLength).toBe(x.lesson_limits.text);
    expect(form.querySelector<HTMLInputElement>('input[name="words"]')?.value).toBe('');
    expect(form.querySelectorAll('input[type="checkbox"]').length).toBe(x.lesson_runs.length);
    expect(form.querySelectorAll('input[type="checkbox"]:checked').length).toBe(0);
    for (const r of x.lesson_runs) expect(form.querySelector<HTMLInputElement>(`input[name="${r.name}"]`)?.value, r.name).toBe('on');
    expect(form.querySelector('button[type="submit"]')?.textContent).toContain('교훈 더하기');
  });

  it('내린 교훈은 까닭·범위·내린 때와 [되살리기]를 보이고, 없으면 없다고 알린다', () => {
    const { p, x, lessons } = lessonsOf();
    expect(x.lessons_retired.length).toBeGreaterThan(0);
    expect(lessons.textContent).toContain(`내린 교훈 ${x.lessons_retired.length}개`);
    for (const l of x.lessons_retired) {
      const row = rowOf(lessons, l.restore_action);
      const text = row.textContent ?? '';
      for (const v of [l.text, l.status_label, l.origin_label, l.scope_label, l.retired_on, l.retire_reason]) expect(text, String(l.id)).toContain(v);
      expect(formIn(row, l.restore_action).textContent).toContain('되살리기');
    }
    // 내린 교훈에는 고치기·고정·내리기가 없다.
    expect(lessons.querySelectorAll('form[action$="/restore"]').length).toBe(x.lessons_retired.length);
    clear();
    const data = structuredClone(p.data) as PageData;
    extraOf(data).lessons_retired = [];
    const empty = section(render(data, p.url), 'dream-lessons');
    expect(empty.textContent).toContain('내린 교훈이 없습니다.');
    expect(empty.querySelector('form[action$="/restore"]')).toBeNull();
  });

  it('교훈의 상태와 규칙을 데몬이 준 글 그대로 적는다', () => {
    const { x, lessons } = lessonsOf();
    expect(x.lesson_rules.length).toBe(5);
    for (const [label, rule] of x.lesson_rules) {
      expect(lessons.textContent).toContain(label);
      expect(lessons.textContent).toContain(rule);
    }
  });

  it('교훈이 바뀐 밤마다 정정·바뀐 교훈·밤의 줄을 보이고, 되돌리기는 밤 연산의 폼 하나뿐이다', () => {
    const { x, lessons } = lessonsOf();
    const changed = x.nights.filter((n) => n.corrections.length > 0 || n.lesson_changes.length > 0);
    expect(changed.length).toBeGreaterThan(0);
    const heads = [...lessons.querySelectorAll('h3')];
    expect(heads.length).toBe(changed.length);
    for (const n of changed) {
      const head = heads.find((h) => h.textContent?.includes(`${n.night} 밤`));
      expect(head, n.night).toBeDefined();
      if (n.lessons_line) expect(head!.textContent).toContain(n.lessons_line);
      for (const c of n.corrections) expect(lessons.textContent).toContain(`정정: ${c}`);
      for (const c of n.lesson_changes) {
        const row = [...lessons.querySelectorAll('li')].find((li) => !li.querySelector('form') && li.textContent?.includes(c.text) && li.textContent?.includes(c.action_label));
        expect(row, `${n.night} ${c.id}`).toBeDefined();
        const badges = [...row!.querySelectorAll('.badge')].map((b) => b.textContent?.trim());
        expect(badges).toEqual([c.action_label, c.status_label]);
      }
    }
    // 표본에 정정이 있고, 새 교훈·고침·내림·근거 더함이 모두 바뀐 교훈에 있다.
    expect(changed.some((n) => n.corrections.length > 0)).toBe(true);
    const actions = new Set(changed.flatMap((n) => n.lesson_changes.map((c) => c.action)));
    for (const a of ['add', 'revise', 'retire', 'support']) expect(actions.has(a), a).toBe(true);
    // 되돌리기는 연산 구역에 하나뿐이다(기억과 교훈을 함께 되돌린다).
    expect(lessons.querySelector('form[action$="/undo"]')).toBeNull();
  });

  it('교훈이 바뀐 밤이 없으면 없다고 알린다', () => {
    const p = page('healthy', '/dreams');
    const data = structuredClone(p.data) as PageData;
    for (const n of extraOf(data).nights) {
      n.corrections = [];
      n.lesson_changes = [];
    }
    const lessons = section(render(data, p.url), 'dream-lessons');
    expect(lessons.querySelector('h3')).toBeNull();
    expect(lessons.textContent).toContain('교훈이 바뀌거나 정정이 나온 밤이 아직 없습니다.');
  });

  it('쓰는 교훈이 없어도 더하기 폼은 있다', () => {
    const { x, lessons } = lessonsOf('fresh');
    expect(x.lessons.length).toBe(0);
    expect(x.lessons_retired.length).toBe(0);
    expect(lessons.textContent).toContain('쓰는 교훈이 아직 없습니다.');
    expect(lessons.textContent).toContain('내린 교훈이 없습니다.');
    expect(lessons.textContent).toContain(x.lessons_count);
    formIn(lessons, x.lesson_add_action);
    expect(lessons.querySelector('form[action$="/pin"]')).toBeNull();
  });

  it('고친 데이터에 맞게 다시 그린다: 고정을 풀면 [고정], 모든 실행이면 칸이 모두 꺼진다', () => {
    const p = page('healthy', '/dreams');
    const data = structuredClone(p.data) as PageData;
    const l = extraOf(data).lessons[0];
    expect(l.pinned).toBe(true);
    l.pinned = false;
    l.pinned_label = '';
    l.pin_label = '고정';
    l.pin_action = `/dreams/lessons/${l.id}/pin`;
    l.runs = [];
    const row = rowOf(section(render(data, p.url), 'dream-lessons'), l.edit_action);
    expect(formIn(row, l.pin_action).textContent).toContain('고정');
    expect(row.querySelector('form[action$="/unpin"]')).toBeNull();
    expect(row.querySelectorAll('input[type="checkbox"]:checked').length).toBe(0);
  });
});

describe('꿈 화면: 돌아볼 것', () => {
  it('가장 최근 밤의 것을 종류·이름과 함께, 갈 곳으로 잇는다', () => {
    const p = page('healthy', '/dreams');
    const x = extraOf(p.data);
    const review = section(render(p.data, p.url), 'dream-review');
    expect(x.review.length).toBeGreaterThan(0);
    expect(review.textContent).toContain(`${x.review_night} 밤`);
    for (const r of x.review) {
      const link = [...review.querySelectorAll<HTMLAnchorElement>('a')].find((a) => a.textContent?.includes(r.text));
      expect(link, r.id).toBeDefined();
      expect(link!.getAttribute('href')).toBe(r.href);
      expect(link!.textContent).toContain(r.kind);
      expect(link!.textContent).toContain(r.id);
    }
  });

  it('무엇을 모으는지 기준을 적는다', () => {
    const p = page('healthy', '/dreams');
    const x = extraOf(p.data);
    const review = section(render(p.data, p.url), 'dream-review');
    expect(x.review_rules.length).toBeGreaterThan(0);
    for (const [label, rule] of x.review_rules) {
      expect(review.textContent).toContain(label);
      expect(review.textContent).toContain(rule);
    }
  });
});

describe('꿈 화면: 설정', () => {
  it('켜고 끄기, 기록마다의 기한, 남길 판 수를 한 폼으로 저장한다', () => {
    const p = page('healthy', '/dreams');
    const x = extraOf(p.data);
    const settings = section(render(p.data, p.url), 'dream-settings');
    const form = settings.querySelector<HTMLFormElement>('form[action="/dreams/settings"]');
    expect(form).not.toBeNull();
    const input = (name: string) => form!.querySelector<HTMLInputElement>(`input[name="${name}"]`);
    expect(input('enabled')?.type).toBe('checkbox');
    expect(input('enabled')?.checked).toBe(x.enabled);
    expect(input('cleanup')?.checked).toBe(x.cleanup);
    expect(x.kept.length).toBeGreaterThan(0);
    for (const k of x.kept) {
      const el = input(k.name);
      expect(el, k.name).not.toBeNull();
      expect(el!.type).toBe('number');
      expect(el!.value).toBe(String(k.days));
      // 0(지우지 않음)을 넣을 수 있어야 한다.
      expect(el!.min).toBe('0');
      expect(el!.max).toBe(String(x.limits.days[1]));
      expect(form!.textContent).toContain(k.label);
      expect(form!.textContent).toContain(`기본 ${k.default}일`);
      if (k.note) expect(form!.textContent).toContain(k.note);
    }
    expect(input('keep_revisions')?.value).toBe(String(x.keep_revisions));
    expect(input('keep_revisions')?.min).toBe(String(x.limits.keep_revisions[0]));
    expect(form!.querySelector('button[type="submit"]')?.textContent).toContain('저장');
    // 표본에 "지우지 않음"(0)으로 둔 기록이 있다.
    expect(x.kept.some((k) => k.days === 0)).toBe(true);
  });

  it('되새김·통합 스위치와 밤 예산·연산 상한·모델 칸을 한 폼에 두고, 숨은 칸 model_stages를 함께 보낸다', () => {
    const p = page('healthy', '/dreams');
    const x = extraOf(p.data);
    const form = section(render(p.data, p.url), 'dream-settings').querySelector<HTMLFormElement>('form[action="/dreams/settings"]')!;
    const input = (name: string) => form.querySelector<HTMLInputElement>(`input[name="${name}"]`);
    // 체크 칸은 꺼지면 오지 않으므로 이 숨은 칸이 있어야 꺼진 되새김·통합을 꺼짐으로 읽는다.
    expect(input('model_stages')?.type).toBe('hidden');
    expect(input('model_stages')?.value).toBe('1');
    expect(form.querySelectorAll('input[name="model_stages"]').length).toBe(1);
    for (const name of ['reflect', 'consolidate'] as const) {
      expect(input(name)?.type, name).toBe('checkbox');
      expect(input(name)?.checked, name).toBe(x[name]);
    }
    expect(input('night_usd')?.type).toBe('number');
    expect(input('night_usd')?.value).toBe(String(x.night_usd));
    expect(input('night_usd')?.min).toBe(String(x.limits.night_usd[0]));
    expect(input('night_usd')?.max).toBe(String(x.limits.night_usd[1]));
    // 0.2~10달러를 소수로 받는다(기본 걸음 1이면 2.5가 브라우저 검사에서 막힌다).
    expect(input('night_usd')?.step).toBe('0.01');
    expect(input('night_usd')?.required).toBe(true);
    expect(input('max_ops')?.type).toBe('number');
    expect(input('max_ops')?.value).toBe(String(x.max_ops));
    expect(input('max_ops')?.min).toBe(String(x.limits.max_ops[0]));
    expect(input('max_ops')?.max).toBe(String(x.limits.max_ops[1]));
    expect(input('max_ops')?.required).toBe(true);
    expect(input('model')?.type).toBe('text');
    expect(input('model')?.value).toBe(x.model);
    expect(input('model')?.maxLength).toBe(x.limits.model);
    expect(input('model')?.required).toBe(false);
    expect(input('model')?.placeholder).toBe('비우면 주 모델');
    expect(form.textContent).toContain(x.model_label);
    expect(form.textContent).toContain(`${x.limits.night_usd[0]}~${x.limits.night_usd[1]}달러`);
    expect(form.textContent).toContain(`${x.limits.max_ops[0]}~${x.limits.max_ops[1]}개`);
    // 되새김·때·밤 예산·통합의 규칙 글은 데몬이 준 것을 그대로 싣는다.
    expect(x.model_rules.length).toBeGreaterThan(0);
    for (const [label, rule] of x.model_rules) {
      expect(form.textContent).toContain(label);
      expect(form.textContent).toContain(rule);
    }
  });

  it('꺼 둔 되새김·통합과 비운 모델도 폼에 그대로 나타난다', () => {
    const p = page('healthy', '/dreams');
    const data = structuredClone(p.data) as PageData;
    const x = extraOf(data);
    x.reflect = false;
    x.consolidate = false;
    x.model = '';
    x.model_label = '주 모델(대화와 같음)';
    const form = section(render(data, p.url), 'dream-settings').querySelector<HTMLFormElement>('form[action="/dreams/settings"]')!;
    expect(form.querySelector<HTMLInputElement>('input[name="reflect"]')?.checked).toBe(false);
    expect(form.querySelector<HTMLInputElement>('input[name="consolidate"]')?.checked).toBe(false);
    expect(form.querySelector<HTMLInputElement>('input[name="model"]')?.value).toBe('');
    expect(form.querySelector<HTMLInputElement>('input[name="model_stages"]')?.value).toBe('1');
    expect(form.textContent).toContain('지금은 주 모델(대화와 같음)입니다');
  });

  it('자기 평가 스위치는 숨은 칸 evaluate_stage와 함께 가고, model_stages와는 따로다', () => {
    const p = page('healthy', '/dreams');
    const x = extraOf(p.data);
    expect(x.evaluate).toBe(true);
    const form = section(render(p.data, p.url), 'dream-settings').querySelector<HTMLFormElement>('form[action="/dreams/settings"]')!;
    const input = (name: string) => form.querySelector<HTMLInputElement>(`input[name="${name}"]`);
    // 체크 칸은 꺼지면 오지 않으므로 이 숨은 칸이 있어야 꺼진 자기 평가를 꺼짐으로 읽는다. model_stages(되새김·통합)와 섞지 않는다.
    expect(input('evaluate_stage')?.type).toBe('hidden');
    expect(input('evaluate_stage')?.value).toBe('1');
    expect(form.querySelectorAll('input[name="evaluate_stage"]').length).toBe(1);
    expect(form.querySelectorAll('input[name="model_stages"]').length).toBe(1);
    expect(input('model_stages')?.closest('fieldset')).not.toBe(input('evaluate_stage')?.closest('fieldset'));
    expect(input('evaluate')?.type).toBe('checkbox');
    expect(input('evaluate')?.value).toBe('on');
    expect(input('evaluate')?.checked).toBe(true);
    expect(form.closest('section')?.querySelectorAll('form[action="/dreams/settings"]').length).toBe(1);
    // 규칙 글 일곱 줄(자기 평가·내일 준비·꿈 끝의 압축 포함)은 데몬이 준 대로 싣는다.
    expect(x.model_rules.length).toBe(7);
    expect(x.model_rules.some(([label]) => label === '자기 평가')).toBe(true);
    expect(x.model_rules.some(([label]) => label === '내일 준비')).toBe(true);
    expect(x.model_rules.some(([label]) => label === '꿈 끝의 압축')).toBe(true);
    clear();
    const data = structuredClone(p.data) as PageData;
    extraOf(data).evaluate = false;
    const off = section(render(data, p.url), 'dream-settings').querySelector<HTMLFormElement>('form[action="/dreams/settings"]')!;
    expect(off.querySelector<HTMLInputElement>('input[name="evaluate"]')?.checked).toBe(false);
    expect(off.querySelector<HTMLInputElement>('input[name="evaluate_stage"]')?.value).toBe('1');
    // 다른 스위치는 그대로다.
    expect(off.querySelector<HTMLInputElement>('input[name="reflect"]')?.checked).toBe(x.reflect);
    expect(off.querySelector<HTMLInputElement>('input[name="consolidate"]')?.checked).toBe(x.consolidate);
  });

  it('내일 준비·꿈 끝의 압축 스위치는 각자의 숨은 칸(tomorrow_stage·compact_stage)과 함께 가고, 서로·model_stages·evaluate_stage와 따로다', () => {
    const p = page('healthy', '/dreams');
    const x = extraOf(p.data);
    expect(x.tomorrow).toBe(true);
    expect(x.compact).toBe(true);
    const settings = section(render(p.data, p.url), 'dream-settings');
    const form = settings.querySelector<HTMLFormElement>('form[action="/dreams/settings"]')!;
    const input = (name: string) => form.querySelector<HTMLInputElement>(`input[name="${name}"]`);
    for (const [stage, box, label, note] of [
      ['tomorrow_stage', 'tomorrow', '내일 준비(로그인 점검·유휴 시간 준비)', x.tomorrow_note],
      ['compact_stage', 'compact', '꿈 끝의 압축', x.compact_note],
    ]) {
      // 체크 칸은 꺼지면 오지 않으므로 이 숨은 칸이 있어야 꺼진 스위치를 꺼짐으로 읽는다.
      expect(input(stage)?.type, stage).toBe('hidden');
      expect(input(stage)?.value).toBe('1');
      expect(form.querySelectorAll(`input[name="${stage}"]`).length).toBe(1);
      expect(input(box)?.type).toBe('checkbox');
      expect(input(box)?.value).toBe('on');
      expect(input(box)?.checked).toBe(true);
      expect(form.querySelectorAll(`input[name="${box}"]`).length).toBe(1);
      // 이름은 화면의 글, 도움말은 데몬이 준 설명 글이다. 라벨이 이 칸에 걸려 있다.
      const field = input(box)!.closest('label') ?? input(box)!.parentElement!;
      expect(field.textContent).toContain(label);
      expect(note).not.toBe('');
      expect(settings.textContent).toContain(note);
    }
    // 숨은 칸 넷(model_stages·evaluate_stage·tomorrow_stage·compact_stage)은 모두 한 폼에 하나씩, 서로 다른 묶음에 있다.
    const fieldsets = ['model_stages', 'evaluate_stage', 'tomorrow_stage', 'compact_stage'].map((n) => input(n)?.closest('fieldset'));
    expect(new Set(fieldsets).size).toBe(4);
    expect(input('tomorrow')?.closest('fieldset')).toBe(input('tomorrow_stage')?.closest('fieldset'));
    expect(input('compact')?.closest('fieldset')).toBe(input('compact_stage')?.closest('fieldset'));
    expect(settings.querySelectorAll('form[action="/dreams/settings"]').length).toBe(1);
    // 꺼 보면 그 칸만 꺼지고 숨은 칸은 그대로 있다.
    clear();
    const data = structuredClone(p.data) as PageData;
    extraOf(data).tomorrow = false;
    extraOf(data).compact = false;
    const off = section(render(data, p.url), 'dream-settings').querySelector<HTMLFormElement>('form[action="/dreams/settings"]')!;
    for (const [stage, box] of [['tomorrow_stage', 'tomorrow'], ['compact_stage', 'compact']]) {
      expect(off.querySelector<HTMLInputElement>(`input[name="${box}"]`)?.checked, box).toBe(false);
      expect(off.querySelector<HTMLInputElement>(`input[name="${stage}"]`)?.value, stage).toBe('1');
    }
    // 다른 스위치는 그대로다.
    expect(off.querySelector<HTMLInputElement>('input[name="evaluate"]')?.checked).toBe(x.evaluate);
    expect(off.querySelector<HTMLInputElement>('input[name="reflect"]')?.checked).toBe(x.reflect);
    expect(off.querySelector<HTMLInputElement>('input[name="enabled"]')?.checked).toBe(x.enabled);
  });

  it('첫 청소 전의 저장소 사본과 깨진 설정을 알린다', () => {
    const p = page('healthy', '/dreams');
    const x = extraOf(p.data);
    const calm = section(render(p.data, p.url), 'dream-settings');
    expect(x.first_backup).not.toBeNull();
    expect(calm.textContent).toContain(x.first_backup!);
    expect(calm.textContent).not.toContain('꿈 설정을 읽지 못했습니다');
    clear();
    const data = structuredClone(p.data) as PageData;
    extraOf(data).broken = true;
    extraOf(data).first_backup = null;
    const broken = section(render(data, p.url), 'dream-settings');
    expect(broken.textContent).toContain('꿈 설정을 읽지 못했습니다');
    expect(broken.textContent).not.toContain('첫 청소 전의 저장소 사본:');
  });
});

describe('꿈 화면: 바깥 글', () => {
  it('일기와 돌아볼 것의 글은 글로만 넣는다', () => {
    const p = page('healthy', '/dreams');
    const data = structuredClone(p.data) as PageData;
    const x = extraOf(data);
    x.nights[0].note = '<img src=x data-bait="1"> 사본';
    x.nights[0].stages[0].text = '<b data-bait="2">정리</b>';
    x.review[0].text = '<i data-bait="3">지난 여행</i>';
    x.nights[0].pending_label = '<u data-bait="4">미룸</u>';
    x.nights[0].stages[3].state_label = '<s data-bait="5">미룸</s>';
    x.nights[1].ops[0].line = '<em data-bait="6">합치기</em>';
    x.nights[1].ops[0].reason = '<b data-bait="7">까닭</b>';
    x.nights[1].ops[0].items[0].name = '<i data-bait="8">coffee</i>';
    x.nights[1].ops[0].decided = '<u data-bait="9">11-16</u>';
    x.waiting[0].line = '<em data-bait="10">고쳐 쓰기</em>';
    x.waiting[0].reason = '<b data-bait="11">까닭</b>';
    x.waiting[1].question = '<img src=x data-bait="12">';
    x.waiting_note = '<i data-bait="13">설명</i>';
    x.undo_note = '<i data-bait="14">되돌리기</i>';
    x.model_label = '<b data-bait="15">모델</b>';
    x.model_rules[0][1] = '<i data-bait="16">규칙</i>';
    x.lessons[0].text = '<b data-bait="17">교훈</b>';
    x.lessons[0].scope_label = '<i data-bait="18">범위</i>';
    x.lessons[0].evidence_latest = '<u data-bait="19">근거</u>';
    x.lessons[0].locked_note = '<s data-bait="20">잠김</s>';
    x.lessons[0].shown_label = '<em data-bait="21">실림</em>';
    x.lessons[0].words_value = '<img src=x data-bait="22">';
    x.lessons_retired[0].text = '<b data-bait="23">내린 교훈</b>';
    x.lessons_retired[0].retire_reason = '<i data-bait="24">까닭</i>';
    x.lessons_note = '<i data-bait="25">구역 설명</i>';
    x.lesson_rules[0][1] = '<u data-bait="26">규칙</u>';
    x.nights[1].corrections[0] = '<img src=x data-bait="27">';
    x.nights[1].lesson_changes[0].text = '<b data-bait="28">바뀐 교훈</b>';
    x.nights[1].lessons_line = '<i data-bait="29">밤의 줄</i>';
    const body = render(data, p.url);
    expect(body.querySelector('[data-bait]')).toBeNull();
    expect(section(body, 'dream-waiting').textContent).toContain('<img src=x data-bait="12">');
    expect(section(body, 'dream-ops').textContent).toContain('<em data-bait="6">합치기</em>');
    expect(section(body, 'dream-ops').textContent).toContain('<i data-bait="14">되돌리기</i>');
    expect(section(body, 'dream-diary').textContent).toContain('<img src=x data-bait="1"> 사본');
    expect(section(body, 'dream-review').textContent).toContain('<i data-bait="3">지난 여행</i>');
    const lessons = section(body, 'dream-lessons');
    for (const bait of ['<b data-bait="17">교훈</b>', '<i data-bait="18">범위</i>', '<u data-bait="19">근거</u>', '<s data-bait="20">잠김</s>', '<em data-bait="21">실림</em>', '<b data-bait="23">내린 교훈</b>', '<i data-bait="24">까닭</i>', '<i data-bait="25">구역 설명</i>', '<u data-bait="26">규칙</u>', '<img src=x data-bait="27">', '<b data-bait="28">바뀐 교훈</b>', '<i data-bait="29">밤의 줄</i>']) {
      expect(lessons.textContent, bait).toContain(bait);
    }
    // 입력 칸의 처음 값도 글이다.
    expect(lessons.querySelector<HTMLInputElement>('input[name="words"]')?.value).toBe('<img src=x data-bait="22">');
    expect(lessons.querySelector<HTMLTextAreaElement>('textarea[name="text"]')?.value).toBe('<b data-bait="17">교훈</b>');
  });
});

describe('기억의 보관함', () => {
  it('기억 화면 맨 아래에 보관한 항목을 따로 보이고, 쓰는 항목 수에는 세지 않는다', () => {
    const p = page('healthy', '/memory');
    const s = p.data.snapshot;
    expect(s.archived_memories.length).toBeGreaterThan(0);
    const body = render(p.data, p.url);
    const archived = section(body, 'memory-archived');
    expect(archived.textContent).toContain(`${s.archived_memories.length}개`);
    for (const e of s.archived_memories) {
      const link = archived.querySelector<HTMLAnchorElement>(`a[href="/memory/${e.slug}"]`);
      expect(link, e.slug).not.toBeNull();
      expect(link!.textContent).toContain(e.title);
      expect(link!.textContent).toContain(e.summary);
    }
    expect(section(body, 'memory-search').textContent).toContain(`전체 ${s.memories.length}개`);
  });

  it('보관한 항목이 없으면 보관함을 보이지 않는다', () => {
    const p = page('fresh', '/memory');
    expect(p.data.snapshot.archived_memories.length).toBe(0);
    expect(render(p.data, p.url).querySelector('section#memory-archived')).toBeNull();
  });

  it('찾는 말은 보관함도 거른다', () => {
    const p = page('healthy', '/memory');
    const data = structuredClone(p.data) as PageData<{ view: string; query: string }>;
    const first = data.snapshot.archived_memories[0];
    data.extra.query = first.title;
    expect(render(data, p.url).querySelector(`section#memory-archived a[href="/memory/${first.slug}"]`)).not.toBeNull();
    clear();
    data.extra.query = '어디에도-없는-말';
    expect(render(data, p.url).querySelector('section#memory-archived')).toBeNull();
  });

  it('항목 화면에서 보관함으로 옮기거나 되살린다', () => {
    const p = page('healthy', 'memory/entry');
    const live = render(p.data, p.url);
    expect(live.querySelector('form[action$="/archive"]')?.textContent).toContain('보관함으로');
    expect(live.querySelector('form[action$="/unarchive"]')).toBeNull();
    expect(live.textContent).not.toContain('보관함에 있는 항목입니다');
    clear();
    const q = page('healthy', 'memory/archived');
    const data = q.data as PageData<{ view: string; entry: { slug: string; ui: { archived: boolean } } }>;
    expect(data.extra.entry.ui.archived).toBe(true);
    const archived = render(data, q.url);
    const form = archived.querySelector<HTMLFormElement>(`form[action="/memory/${data.extra.entry.slug}/unarchive"]`);
    expect(form).not.toBeNull();
    expect(form!.method).toBe('post');
    expect(form!.textContent).toContain('되살리기');
    expect(archived.querySelector('form[action$="/archive"]')).toBeNull();
    expect(archived.textContent).toContain('보관함에 있는 항목입니다');
    // 지우기는 그대로 있다.
    expect(archived.querySelector(`form[action="/memory/${data.extra.entry.slug}/delete"]`)).not.toBeNull();
  });
});
