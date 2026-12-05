// 화면의 짜임(결정 0083): 데몬의 탭 표(consts.categories)와 화면의 탭 보기(lib/nav.ts TAB_VIEW)가 맞는지,
// 화면의 모든 구역이 어느 탭에선가 보이는지, 찾기 목록(search.gen.ts)이 지금 소스와 같은지 본다.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { TAB_VIEW } from '../src/lib/nav';
import { find, index } from '../src/lib/search';
import { SECTIONS } from '../src/lib/search.gen';
import type { Consts } from '../src/lib/types.gen';
import type { PageData } from '../src/lib/types';
// @ts-expect-error 시험에서만 쓰는 만들기 도구(.mjs)
import { render as renderSearch } from '../tools/gen-search.mjs';

const root = join(__dirname, '..');
const consts = JSON.parse(readFileSync(join(root, 'fixtures/sets/healthy.json'), 'utf8')).consts as Consts;
const tabs = consts.categories.flatMap((c) => c.tabs.map((t) => ({ key: `${c.key}.${t.key}`, page: t.page })));

describe('탭 표', () => {
  it('데몬의 탭마다 보기가 있고, 보기마다 데몬의 탭이 있다', () => {
    expect(Object.keys(TAB_VIEW).sort()).toEqual(tabs.map((t) => t.key).sort());
  });

  it('보기가 고른 구역은 그 화면에 있다', () => {
    const bad: string[] = [];
    for (const t of tabs) {
      const view = TAB_VIEW[t.key];
      const check = (page: string, ids: string[] | undefined) => {
        for (const id of ids ?? []) {
          if (!SECTIONS.some((s) => s.page === page && s.id === id)) bad.push(`${t.key}: ${page}#${id}`);
        }
      };
      check(t.page, view.sections);
      for (const e of view.embed ?? []) check(e.page, e.sections);
    }
    expect(bad).toEqual([]);
  });

  it('화면의 구역은 모두 어느 탭에선가 보인다', () => {
    const missing = SECTIONS.filter((s) => {
      return !tabs.some((t) => {
        const view = TAB_VIEW[t.key];
        if (t.page === s.page && (view.sections === undefined || view.sections.includes(s.id))) return true;
        return (view.embed ?? []).some((e) => e.page === s.page && e.sections.includes(s.id));
      });
    }).map((s) => `${s.page}#${s.id}`);
    expect(missing).toEqual([]);
  });

  it('찾기 목록이 지금 소스와 같다(다르면 npm run search)', () => {
    expect(readFileSync(join(root, 'src/lib/search.gen.ts'), 'utf8')).toBe(renderSearch());
  });
});

describe('찾기', () => {
  const data = { ...JSON.parse(readFileSync(join(root, 'fixtures/sets/healthy.json'), 'utf8')), name: 'Lucia' } as PageData;
  const hits = index(data);
  const hint = readFileSync(join(root, 'src/ui/SearchDialog.svelte'), 'utf8');

  it('찾기 창이 예로 든 낱말은 모두 무언가를 찾는다', () => {
    const examples = /예: ([^<]+)<\/p>/.exec(hint)?.[1].split(',').map((w) => w.trim()) ?? [];
    expect(examples.length).toBeGreaterThan(0);
    for (const word of examples) expect(find(hits, word).length, word).toBeGreaterThan(0);
  });

  it('칸 이름으로도 그 구역을 찾는다(봇 토큰 → 연결 › 대화 채널의 Discord)', () => {
    expect(find(hits, '토큰').map((h) => h.href)).toContain('/connections#discord');
  });

  it('찾은 자리는 탭 주소다', () => {
    const paths = new Set(consts.categories.flatMap((c) => c.tabs.map((t) => t.path)));
    const bad = hits.filter((h) => !paths.has(h.href.split('#')[0])).map((h) => h.href);
    expect(bad).toEqual([]);
  });
});
