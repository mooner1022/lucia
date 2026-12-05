// 서버가 주는 답의 꼴. `Snapshot`과 화면별 덧붙임(`extra`)은 시험 데이터에서 만든 types.gen.ts에 있다.
import type { Consts, Snapshot } from './types.gen';

export type Tone = 'ok' | 'muted' | 'info' | 'warn' | 'bad';

export interface Flash {
  tone: Tone;
  text: string;
}

/** "확인할 것" 한 줄(결정 0083: 데몬이 모은다). `page`는 가 볼 자리(탭 주소, 구역이면 `#id`), `category`·`tab`은 그 자리다. */
export interface Notice {
  tone: Tone;
  text: string;
  page: string;
  category: string | null;
  tab: string | null;
}

/** 카테고리 하나의 요약(홈 격자의 타일, 메뉴 한 칸). 글과 결은 데몬이 정한다. */
export interface CategorySummary {
  key: string;
  label: string;
  icon: string;
  path: string;
  status: string;
  tone: Tone;
  attention: number;
}

/** 요청 주소의 자리. `detail`이면 탭 아래의 항목 세부(`/memory/<항목>` 등)다. */
export interface NavAt {
  category: string;
  tab: string;
  detail: boolean;
}

export type PageKey =
  | 'overview'
  | 'work'
  | 'automation'
  | 'activity'
  | 'memory'
  | 'skills'
  | 'character'
  | 'expressions'
  | 'thinking'
  | 'autonomy'
  | 'dreams'
  | 'connections'
  | 'addons'
  | 'agents'
  | 'rooms'
  | 'browser'
  | 'logins'
  | 'safety'
  | 'notify'
  | 'tasks'
  | 'system'
  | 'start';

/** 로그인한 화면 하나. */
export interface PageData<Extra = unknown> {
  kind: 'page';
  page: PageKey;
  /** 이 화면의 대표 경로(처리 뒤 돌아올 곳). 하위 화면이면 부모 화면의 경로다. */
  path: string;
  title: string;
  /** 관리 화면과 앱에 보이는 이름(결정 0064). 머리글, 맺음, 탭 제목이 쓴다. */
  name: string;
  csrf: string;
  flash: Flash | null;
  snapshot: Snapshot;
  /** 화면마다 다른 덧붙임(기억 항목, 스킬, 캐릭터 파일, 넘겨받기 상태 …). */
  extra: Extra;
  notices: Notice[];
  /** 이 주소의 카테고리·탭(홈은 null). */
  nav: NavAt | null;
  /** 카테고리 여덟 개의 요약(메뉴, 홈 격자). */
  categories: CategorySummary[];
  overall: { tone: Tone; label: string };
  /** 승인 대기 건수(메뉴의 배지). */
  pending: number;
  /** 데몬의 상수와 이름표. */
  consts: Consts;
}

/** 로그인 없이 여는 화면(데몬의 `admin::spa::Standalone`). */
export type Screen =
  | { type: 'login'; error: string | null; external: boolean }
  | { type: 'no_password' }
  | { type: 'setup'; token: string; error: string | null; min_chars: number }
  | { type: 'setup_invalid' }
  | { type: 'google_returned'; ok: boolean; text: string }
  | { type: 'site_login_form'; site: string; origin: string; token: string; minutes: number; attempts: number; error: string | null }
  | { type: 'site_login_busy'; site: string }
  | { type: 'site_login_done'; site: string; note: string }
  | { type: 'site_login_pending'; site: string; note: string; code_link: string | null }
  | { type: 'site_login_failed'; site: string; reason: string }
  | { type: 'site_login_invalid' }
  | { type: 'site_code_form'; site: string; origin: string; token: string; error: string | null }
  | { type: 'not_found' };

export interface StandaloneData {
  kind: 'standalone';
  /** 관리 화면과 앱에 보이는 이름(결정 0064). */
  name: string;
  screen: Screen;
}

export type ServerReply = PageData | StandaloneData | { redirect: string; flash?: Flash | null };
