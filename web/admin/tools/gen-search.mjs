// 찾기 목록(결정 0083): 화면 소스(src/pages)의 구역(Section)에서 id와 제목을 뽑아 src/lib/search.gen.ts에 쓴다.
// 화면을 고치면 다시 돌린다: npm run search (tests/nav.test.ts가 지금 소스와 같은지 본다).
// 글자 그대로의 id·제목만 뽑는다(`memory-${key}`처럼 값으로 만드는 구역은 그 탭으로 찾는다).
// 구역 안의 칸 이름(label)·작은 제목(h3·h4)·항목 이름(title)도 찾을 낱말로 함께 둔다(찾은 것에 보이는 이름은 구역 제목이다).
import { readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');

/** 화면 파일 → 화면 키(데몬의 Page). 탭으로 열리는 화면만 둔다(홈·항목 세부는 찾기에 넣지 않는다). */
export const FILE_PAGE = {
  'Work.svelte': 'work',
  'Automation.svelte': 'automation',
  'Activity.svelte': 'activity',
  'Memory.svelte': 'memory',
  'Skills.svelte': 'skills',
  'Character.svelte': 'character',
  'Expressions.svelte': 'expressions',
  'Thinking.svelte': 'thinking',
  'Autonomy.svelte': 'autonomy',
  'Dreams.svelte': 'dreams',
  'Connections.svelte': 'connections',
  'Addons.svelte': 'addons',
  'Agents.svelte': 'agents',
  'Rooms.svelte': 'rooms',
  'Browser.svelte': 'browser',
  'Logins.svelte': 'logins',
  'SettingsSafety.svelte': 'safety',
  'SettingsNotify.svelte': 'notify',
  'SettingsWork.svelte': 'tasks',
  'System.svelte': 'system',
  'Start.svelte': 'start',
};

/** 구역 본문(여는 태그 뒤부터 닫는 태그까지)에서 글자 그대로의 칸 이름·작은 제목·항목 이름. */
function words(src, from, title) {
  const close = src.indexOf('</Section>', from);
  const body = src.slice(from, close < 0 ? undefined : close);
  const found = new Set();
  for (const re of [/\b(?:label|title)="([^"{}]+)"/g, /<h[34]>([^<{}]+)<\/h[34]>/g]) {
    let m;
    while ((m = re.exec(body))) {
      const text = m[1].trim();
      if (text && text !== title && text.length <= 40) found.add(text);
    }
  }
  return [...found].join(' · ');
}

export function sections() {
  const dir = join(root, 'src/pages');
  const out = [];
  for (const file of readdirSync(dir).sort()) {
    const page = FILE_PAGE[file];
    if (!page) continue;
    const src = readFileSync(join(dir, file), 'utf8');
    const re = /<Section\b/g;
    let m;
    while ((m = re.exec(src))) {
      // 여는 태그의 끝: 줄 끝의 `>`나 `/>`(속성 안 식의 `>`는 보통 줄 가운데에 있다).
      const rest = src.slice(m.index, m.index + 800);
      const end = rest.search(/(>\s*\n|\/>)/);
      const tag = end >= 0 ? rest.slice(0, end) : rest;
      const id = /\bid="([^"{}]+)"/.exec(tag)?.[1];
      const title = /\btitle="([^"{}]+)"/.exec(tag)?.[1];
      if (id && title) out.push({ page, id, title, words: words(src, m.index + tag.length, title) });
    }
  }
  return out;
}

export function render() {
  const q = (t) => `'${t.replace(/\\/g, '\\\\').replace(/'/g, "\\'")}'`;
  const rows = sections().map((s) => `  { page: '${s.page}', id: '${s.id}', title: ${q(s.title)}, words: ${q(s.words)} },`);
  return [
    '// tools/gen-search.mjs가 만든다. 손으로 고치지 않는다(npm run search).',
    "import type { PageKey } from './types';",
    '',
    'export const SECTIONS: { page: PageKey; id: string; title: string; words: string }[] = [',
    ...rows,
    '];',
    '',
  ].join('\n');
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const text = render();
  writeFileSync(join(root, 'src/lib/search.gen.ts'), text);
  console.log(`search.gen.ts: 구역 ${sections().length}개`);
}
