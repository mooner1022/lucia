// 화면의 짜임(결정 0083): 카테고리 여덟 개와 그 안의 탭(화면). 카테고리·탭의 이름과 주소는 데몬이 준다(`consts.categories`,
// `crates/luciad/src/admin/categories.rs`). 여기서는 탭마다 **어느 화면의 어느 구역을 보이나**만 정한다.
//
// - 탭의 자료는 그 탭의 화면(`tab.page`)이 준다. `sections`는 그 화면에서 보일 구역(Section의 id)이고, 없으면 화면 전체다.
// - `embed`는 다른 화면의 구역을 함께 보인다(같은 스냅숏으로 그린다). `part`가 있으면 그 화면의 자료는 `extra.parts`에 실려 온다.
// - `stay`: 폼을 보낸 뒤 서버가 이 화면들의 주소로 돌아가라고 하면 지금 탭에 남는다(기본: 탭의 화면). 처리기는 화면 단위로
//   돌아갈 곳을 정하므로, 한 화면을 나눈 탭에서 보내도 같은 탭으로 돌아오게 한다.
import type { Consts } from './types.gen';
import type { PageData, PageKey } from './types';

export type CategoryDef = Consts['categories'][number];
export type TabDef = CategoryDef['tabs'][number];

export interface Embed {
  page: PageKey;
  /** 그 화면의 자료가 실린 곳(`extra.parts.<part>`). 없으면 덧붙임 없이 스냅숏만으로 그린다. */
  part?: 'thinking' | 'dreams';
  sections: string[];
  /** 탭의 화면 구역보다 앞에 그린다(기본은 뒤). */
  first?: boolean;
}

export interface TabView {
  sections?: string[];
  embed?: Embed[];
  stay?: PageKey[];
}

/** 탭의 보기(`카테고리.탭`). 데몬의 탭 표에 있는 탭은 모두 여기에 있어야 한다(tests/nav.test.ts). */
export const TAB_VIEW: Record<string, TabView> = {
  'work.goals': { sections: ['goals', 'tasks'] },
  'work.followups': { sections: ['followups', 'nudges'] },
  'work.routines': { sections: ['routines', 'watches'] },
  'work.settings': { sections: ['task-channel', 'dev'] },

  'activity.log': { sections: ['log'] },
  'activity.approvals': { sections: ['pending'] },
  'activity.alerts': { sections: ['alerts', 'signals'] },
  'activity.mail': { sections: ['sends'] },
  'activity.programs': { sections: ['programs'] },

  'autonomy.overview': { sections: ['pause', 'budget', 'counts', 'asks'] },
  'autonomy.thinking': {
    sections: ['thinking-signals', 'thinking-prepared', 'thinking-board', 'thinking-log', 'thinking-replay'],
  },
  'autonomy.agenda': { sections: ['agenda', 'self-tasks', 'ponder'] },
  'autonomy.zones': { sections: ['zones'] },
  'autonomy.dreams': {
    sections: ['dream-waiting', 'dream-diary', 'dream-ops', 'dream-suggestions-decided', 'dream-review'],
  },
  'autonomy.ledger': { sections: ['ledger'] },
  'autonomy.settings': {
    sections: ['budget-settings', 'asks-settings', 'ponder-settings'],
    embed: [
      { page: 'thinking', part: 'thinking', sections: ['thinking-settings'] },
      { page: 'dreams', part: 'dreams', sections: ['dream-settings'] },
    ],
    stay: ['autonomy', 'thinking', 'dreams'],
  },

  'memory.memory': {},
  'memory.skills': {},
  'memory.lessons': { sections: ['dream-lessons'] },
  'memory.files': { sections: ['kept-files'] },

  'agents.overview': {},
  'agents.rooms': {},
  'agents.character': { sections: ['character-file', 'character-history'] },
  'agents.model': { sections: ['main-model', 'pace'] },
  'agents.expressions': {},

  'connections.channels': { sections: ['discord', 'discord-servers', 'clients', 'app-push'] },
  'connections.google': {
    sections: ['signals-settings', 'rules'],
    embed: [
      { page: 'connections', sections: ['google'], first: true },
      { page: 'safety', sections: ['quiet-calendar'] },
    ],
    stay: ['notify', 'connections', 'safety'],
  },
  'connections.services': {
    embed: [{ page: 'connections', sections: ['images'] }],
    stay: ['addons', 'connections'],
  },
  'connections.browser': { sections: ['grants', 'browser-status', 'blocked'] },
  'connections.logins': {
    embed: [{ page: 'browser', sections: ['logins'] }],
    stay: ['logins', 'browser'],
  },

  'safety.mode': { sections: ['security'] },
  'safety.frame': { sections: ['bounds'] },
  'safety.limits': { sections: ['limits'] },
  'safety.egress': { sections: ['egress'] },
  'safety.access': { sections: ['access'] },

  'system.overview': { sections: ['checks'] },
  'system.session': { sections: ['session', 'backup'] },
  'system.usage': { sections: ['usage-table'] },
  'system.routines': { sections: ['run-now', 'schedules'] },
  'system.archive': { sections: ['wrapup'] },
  'system.labs': { sections: ['code-mode'] },
  'system.start': {},
};

/** 지금 화면의 카테고리와 탭(홈·모르는 주소면 null). */
export interface Here {
  category: CategoryDef;
  tab: TabDef;
  detail: boolean;
  view: TabView;
}

export function here(data: PageData): Here | null {
  const at = data.nav;
  if (!at) return null;
  const category = data.consts.categories.find((c) => c.key === at.category);
  const tab = category?.tabs.find((t) => t.key === at.tab);
  if (!category || !tab) return null;
  return { category, tab, detail: at.detail, view: TAB_VIEW[`${category.key}.${tab.key}`] ?? {} };
}

/** 메뉴(사이드바의 펼친 카테고리, 홈 격자, 전체 메뉴)에 나오는 카테고리 안의 화면: 카테고리의 탭, 이어서 대상(Lucia)의 탭. */
export interface TreeGroup {
  /** 대상의 이름(카테고리 자신의 탭이면 null). */
  label: string | null;
  tabs: TabDef[];
}

export function tree(category: CategoryDef, data: PageData): TreeGroup[] {
  const groups: TreeGroup[] = [];
  for (const t of category.tabs) {
    const label = t.object ? objectLabel(t.object, data) : null;
    const last = groups[groups.length - 1];
    if (last && last.label === label) last.tabs.push(t);
    else groups.push({ label, tabs: [t] });
  }
  return groups;
}

/** 좁은 화면의 화면 줄에 나오는 탭: 대상(에이전트 › Lucia)의 탭이면 그 대상의 탭들, 아니면 카테고리의 탭들. */
export function stripTabs(category: CategoryDef, tab: TabDef): TabDef[] {
  return category.tabs.filter((t) => t.object === tab.object);
}

/** 대상의 이름(지금은 Lucia 하나). */
export function objectLabel(object: string, data: PageData): string {
  return object === 'lucia' ? data.name : object;
}

/** 폼을 보낸 뒤 이 주소로 가라는 답이면 지금 탭에 남는가. */
export function staysOn(data: PageData, to: string): boolean {
  const h = here(data);
  if (!h || h.detail) return false;
  const path = to.split(/[?#]/)[0];
  const keys = h.view.stay ?? [data.page];
  return keys.some((k) => data.consts.pages.find((p) => p.key === k)?.path === path);
}
