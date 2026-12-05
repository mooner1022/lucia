// 찾기(결정 0083) 1판: 이동만 한다. 카테고리·탭·구역(제목)을 찾고, 고르면 그 자리로 간다. 쓰기는 하지 않는다.
import { TAB_VIEW, objectLabel, type CategoryDef, type TabDef } from './nav';
import { SECTIONS } from './search.gen';
import type { PageData } from './types';

export interface Hit {
  href: string;
  title: string;
  /** 자리: "연결 › 대화 채널" */
  place: string;
  icon: string;
  /** 모은 낱말(소문자, 같은 뜻 낱말 포함). */
  words: string;
}

/** 같은 뜻 낱말. 왼쪽 낱말이 이름에 있으면 오른쪽 낱말로도 찾는다. */
const SYNONYMS: [string, string[]][] = [
  ['토큰', ['token', '키', 'key']],
  ['2단계', ['2fa', 'totp', 'otp', '인증 코드', '이중 인증']],
  ['예산', ['비용', '돈', 'budget', 'cost', '한도']],
  ['한도', ['예산', '상한', 'limit']],
  ['모델', ['model', 'claude', 'sonnet', 'opus', 'haiku']],
  ['권한', ['보안', 'security', '모드']],
  ['출구', ['egress', '네트워크', '프록시', 'proxy']],
  ['외부 접속', ['공개', 'public', '2단계', 'vpn', '도메인']],
  ['알림', ['notification', '푸시', 'push']],
  ['백업', ['backup', '보관']],
  ['루틴', ['schedule', '일정', 'cron', '정기']],
  ['기억', ['memory', '메모리']],
  ['스킬', ['skill', '기술']],
  ['애드온', ['addon', '확장', '플러그인', '토스']],
  ['브라우저', ['browser', '크롬', '사이트']],
  ['로그인', ['login', '계정', '비밀번호', '세션']],
  ['Discord', ['디스코드', '봇', 'bot']],
  ['Google', ['구글', '메일', 'gmail', '캘린더', 'calendar']],
  ['캐릭터', ['character', '말투', '성격', '이름']],
  ['꿈', ['dream', '밤', '정리']],
  ['생각', ['thinking', '상황판']],
  ['숙고', ['ponder', '깨우기']],
  ['승인', ['카드', 'approval', '보내기']],
  ['이미지', ['image', '그림', 'openai']],
  ['앱', ['app', '기기', '클라이언트', 'fcm']],
  ['점검', ['check', '상태']],
  ['사용량', ['usage', '비용', '요금']],
];

function expand(text: string): string {
  let words = text.toLowerCase();
  for (const [key, also] of SYNONYMS) {
    if (text.toLowerCase().includes(key.toLowerCase())) words += ' ' + also.join(' ').toLowerCase();
  }
  return words;
}

function tabPlace(category: CategoryDef, tab: TabDef, data: PageData): string {
  const head = tab.object ? `${category.label} › ${objectLabel(tab.object, data)}` : category.label;
  return tab.overview ? head : `${head} › ${tab.label}`;
}

/** 찾을 것 모두(카테고리, 탭, 구역). */
export function index(data: PageData): Hit[] {
  const hits: Hit[] = [];
  for (const c of data.consts.categories) {
    hits.push({ href: c.path, title: c.label, place: '카테고리', icon: c.icon, words: expand(c.label) });
    for (const t of c.tabs) {
      const place = tabPlace(c, t, data);
      if (!t.overview) hits.push({ href: t.path, title: t.label, place, icon: t.icon, words: expand(`${t.label} ${c.label}`) });
      const view = TAB_VIEW[`${c.key}.${t.key}`] ?? {};
      const groups = [
        { page: t.page, ids: view.sections },
        ...(view.embed ?? []).map((e) => ({ page: e.page as string, ids: e.sections as string[] | undefined })),
      ];
      for (const g of groups) {
        for (const s of SECTIONS.filter((s) => s.page === g.page && (g.ids === undefined || g.ids.includes(s.id)))) {
          hits.push({
            href: `${t.path}#${s.id}`,
            title: s.title,
            place,
            icon: t.icon,
            words: expand(`${s.title} ${s.words} ${t.label} ${c.label}`),
          });
        }
      }
    }
  }
  return hits;
}

/** 낱말마다 모두 들어 있는 것. 이름이 낱말로 시작하는 것을 앞에. */
export function find(hits: Hit[], query: string, max = 12): Hit[] {
  const terms = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (terms.length === 0) return [];
  const seen = new Set<string>();
  const scored: { hit: Hit; score: number }[] = [];
  for (const hit of hits) {
    if (!terms.every((t) => hit.words.includes(t))) continue;
    if (seen.has(hit.href)) continue;
    seen.add(hit.href);
    const title = hit.title.toLowerCase();
    const score = (title.startsWith(terms[0]) ? 0 : title.includes(terms[0]) ? 1 : 2) + (hit.place === '카테고리' ? -0.5 : 0);
    scored.push({ hit, score });
  }
  return scored.sort((a, b) => a.score - b.score).slice(0, max).map((s) => s.hit);
}
