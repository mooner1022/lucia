// 탭의 보기(결정 0083): 한 화면을 여러 탭이 나눠 보일 때, 어느 구역을 그릴지와 화면 틀(Page)을 어떻게 그릴지를
// 아래 부품에 알린다(Svelte 문맥). 문맥이 없으면 화면 전체를 예전처럼 그린다(홈, 항목 세부, 시험).
import { getContext, setContext, type Snippet } from 'svelte';
import type { CategoryDef, TabDef } from './nav';
import type { PageData } from './types';

export interface Frame {
  data: PageData;
  category: CategoryDef;
  tab: TabDef;
}

export interface Scope {
  /** main: 탭의 화면(Page가 "카테고리 › 화면" 제목과 좁은 화면의 화면 줄을 그린다). embedded: 다른 화면에서 빌려 온 구역(Page는 구역만 그린다). */
  mode: 'main' | 'embedded';
  /** 보일 구역(Section id). null이면 모두. */
  sections: Set<string> | null;
  frame?: Frame;
  /** 탭의 화면 구역 앞·뒤에 그릴 빌려 온 구역. */
  before?: Snippet;
  after?: Snippet;
}

const KEY = Symbol('lucia.scope');

export function provideScope(scope: Scope) {
  setContext(KEY, scope);
}

/** 부품을 만들 때(스크립트 맨 위에서) 부른다. */
export function useScope(): Scope | undefined {
  return getContext<Scope | undefined>(KEY);
}

/** 이 구역을 그리나. */
export function shows(scope: Scope | undefined, id: string): boolean {
  return !scope?.sections || scope.sections.has(id);
}

const SECTION = Symbol('lucia.in-section');

/** Section 안이라고 알린다(Section이 부른다). */
export function markSection() {
  setContext(SECTION, true);
}

/** 빌려 온 화면(embedded)의 구역 밖 안내(화면 머리의 Callout 등)는 그리지 않는다. 그 화면의 자기 탭에서 보인다. */
export function outsideBorrowed(scope: Scope | undefined): boolean {
  return scope?.mode === 'embedded' && !getContext<boolean | undefined>(SECTION);
}
