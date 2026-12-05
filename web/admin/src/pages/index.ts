// 서버의 답(`page`와 `extra.view`)에서 그릴 화면을 고른다.
import type { Component } from 'svelte';
import { here } from '../lib/nav';
import type { PageData, PageKey } from '../lib/types';
import Activity from './Activity.svelte';
import Addons from './Addons.svelte';
import AgentDetail from './AgentDetail.svelte';
import AgentNew from './AgentNew.svelte';
import AgentRevision from './AgentRevision.svelte';
import Agents from './Agents.svelte';
import Automation from './Automation.svelte';
import Autonomy from './Autonomy.svelte';
import Browser from './Browser.svelte';
import Character from './Character.svelte';
import CharacterRevision from './CharacterRevision.svelte';
import Connections from './Connections.svelte';
import Dreams from './Dreams.svelte';
import Expressions from './Expressions.svelte';
import Handover from './Handover.svelte';
import Home from './Home.svelte';
import Logins from './Logins.svelte';
import Memory from './Memory.svelte';
import MemoryEntry from './MemoryEntry.svelte';
import RoomDetail from './RoomDetail.svelte';
import Rooms from './Rooms.svelte';
import SettingsNotify from './SettingsNotify.svelte';
import SettingsSafety from './SettingsSafety.svelte';
import SettingsWork from './SettingsWork.svelte';
import SkillDetail from './SkillDetail.svelte';
import Skills from './Skills.svelte';
import Start from './Start.svelte';
import TabView from './TabView.svelte';
import System from './System.svelte';
import Thinking from './Thinking.svelte';
import Work from './Work.svelte';

type PageComponent = Component<{ data: PageData<any> }>;

/** 그릴 화면과 그 화면에 넘길 값. 카테고리의 탭이면(결정 0083) 탭의 보기(TabView)가 화면을 감싼다. */
export interface Drawn {
  component: Component<any>;
  props: Record<string, unknown>;
}

export function draw(data: PageData): Drawn {
  const main = pageFor(data);
  const at = here(data);
  if (!at || at.detail) return { component: main, props: { data } };
  const parts = (at.view.embed ?? []).map((e) => {
    const extra = e.part ? ((data.extra as { parts?: Record<string, unknown> } | null)?.parts?.[e.part] ?? null) : null;
    const partData = { ...data, page: e.page, extra } as PageData;
    return { page: e.page, component: pageFor(partData), data: partData, sections: e.sections, first: e.first ?? false };
  });
  return { component: TabView, props: { data, here: at, main, parts } };
}

export function pageFor(data: PageData): PageComponent {
  return componentFor(data.page, (data.extra as { view?: string } | null)?.view);
}

function componentFor(page: PageKey, view: string | undefined): PageComponent {
  switch (page) {
    case 'overview':
      return Home;
    case 'work':
      return Work;
    case 'automation':
      return Automation;
    case 'activity':
      return Activity;
    case 'memory':
      return view === 'entry' || view === 'missing' ? MemoryEntry : Memory;
    case 'skills':
      return view === 'detail' ? SkillDetail : Skills;
    case 'character':
      return view === 'revision' || view === 'revision_missing' ? CharacterRevision : Character;
    case 'agents':
      if (view === 'new') return AgentNew;
      if (view === 'detail' || view === 'missing') return AgentDetail;
      if (view === 'revision' || view === 'revision_missing') return AgentRevision;
      return Agents;
    case 'rooms':
      return view === 'detail' || view === 'missing' ? RoomDetail : Rooms;
    case 'expressions':
      return Expressions;
    case 'thinking':
      return Thinking;
    case 'autonomy':
      return Autonomy;
    case 'dreams':
      return Dreams;
    case 'connections':
      return Connections;
    case 'addons':
      return Addons;
    case 'browser':
      return view === 'handover' ? Handover : Browser;
    case 'logins':
      return Logins;
    case 'safety':
      return SettingsSafety;
    case 'notify':
      return SettingsNotify;
    case 'tasks':
      return SettingsWork;
    case 'system':
      return System;
    case 'start':
      return Start;
  }
}

/** 본문을 가득 쓰는 화면(원격 화면이 넓다). */
export function isWide(data: PageData): boolean {
  return data.page === 'browser' && (data.extra as { view?: string } | null)?.view === 'handover';
}
