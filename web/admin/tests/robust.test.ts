// 빈 값에 견디기(결정 0061). 시험 데이터는 칸이 대부분 채워져 있다. 실제 데이터에서는 비어 있을 수 있는 칸
// (데몬의 `Option`)이 null로 오고 목록이 빈다. 그때 화면이 통째로 죽지 않는지 본다: 오류 경계가 던진 것을 삼키므로
// "이 화면을 그리지 못했습니다" 카드가 보이는지로 판단한다.
//
// 평소에는 한꺼번에 비운다(화면마다 두 번). `SWEEP=1`이면 칸 이름 하나씩 비워 가며 본다(느리다. 화면을 크게 고친 뒤에).
import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, describe, expect, it } from 'vitest';
import type { PageData } from '../src/lib/types';
import { ROOT, clear, pages, render } from './helpers';

function rustFiles(dir: string): string[] {
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) =>
    e.isDirectory() ? rustFiles(join(dir, e.name)) : e.name.endsWith('.rs') ? [join(dir, e.name)] : [],
  );
}

/** 데몬의 어느 타입에서든 `Option`으로 적힌 칸 이름(넉넉하게 잡는다). */
const optional = new Set<string>();
for (const crate of ['lucia-store', 'lucia-channel', 'luciad']) {
  for (const file of rustFiles(join(ROOT, '../../crates', crate, 'src'))) {
    for (const m of readFileSync(file, 'utf8').matchAll(/^\s*(?:pub(?:\([a-z: ]+\))? )?([a-z_][a-z0-9_]*): Option</gm)) {
      optional.add(m[1]);
    }
  }
}

/**
 * 이름은 같지만 **이 자리에서는** 비지 않는 칸. 데몬의 타입에서 그 자리가 `Option`이 아닌 것을 확인하고 적는다.
 * (다른 타입의 같은 이름 칸이 Option이라 이름만으로는 걸린다.)
 */
const NEVER_NULL: Record<string, string> = {
  // 스냅숏의 묶음(늘 있는 구조체)과 화면 덧붙임의 칸.
  addons: 'Snapshot.addons: AddonsView(Option인 것은 mcp.rs의 도구 묶음 addons: Option<Arc<Addons>>다)',
  app: 'Snapshot.app: AppView',
  backup: 'Snapshot.backup: BackupView',
  discord: 'Snapshot.discord: DiscordView',
  images: 'Snapshot.images: ImagesView',
  profile: 'Snapshot.profile: ProfileView(Option인 것은 도구의 profile: Option<ProfileAccess>다, 결정 0064)',
  'discord.state': 'DiscordView.state: DiscordState(연결 상태는 늘 있다. Option인 것은 SourceView.state다)',
  'images.daily_cap': 'ImagesView.daily_cap: f64(Option인 것은 Snapshot.daily_cap이다)',
  // 애드온 화면(admin/addons.rs): 도구·설정·비밀의 이름은 선언(addon.toml)에서 온 String이고 목록의 열쇠로 쓴다.
  'tools.name': 'ToolView.name·DeclView.name: String(선언에서 온 도구 이름)',
  'settings.name': 'SettingView.name: String(선언에서 온 설정 칸 이름)',
  'secrets.name': 'SecretView.name: String(선언에서 온 비밀 칸 이름)',
  goal: 'GoalView.goal: Goal',
  routine: 'RoutineView.routine: Routine',
  file: 'KeptFile.file: FileRecord, Expression.file: ExpressionFile',
  model: 'extra.model(캐릭터 화면의 주 모델 묶음, extra::character가 늘 만든다)',
  query: 'extra.query(기억 찾기의 말, 없으면 빈 글)',
  'extra.params': 'extra.params(생각 화면의 지금 값, admin/thinking.rs의 extra가 늘 싣는다. Option인 것은 mcp.rs의 도구 인자 params다)',
  'modes.value': 'extra.modes[].value(생각 화면의 모드 고르기 값, admin/thinking.rs의 고정 표)',
  'ponder.settings': 'extra.ponder.settings(자율 화면 숙고의 지금 값, admin/ponder.rs의 extra가 json!로 늘 싣는다. Option인 것은 다른 타입의 settings다)',
  revision: 'extra.revision(캐릭터 개정), Skill.revision: i64',
  'extra.record': 'extra.record(넘겨받기 화면의 레시피 남기기 상태, admin/extra.rs의 handover가 켜져 있지 않아도 늘 객체로 싣는다. Option인 것은 입력 HandoverMore.record다, 결정 0080 C4)',
  // 에이전트 화면(admin/agents.rs, 계약은 docs/derived.md 18장): 자리마다 늘 있는 묶음과 고르기의 값. 같은 이름이 다른 타입에서는 Option이라 걸린다.
  'extra.form': 'extra.form(에이전트 만들기의 처음 값, 늘 객체)',
  'extra.agent': 'extra.agent(에이전트 세부·캐릭터 개정이 가리키는 에이전트, 늘 객체. 없는 것은 view가 missing)',
  'extra.check': 'extra.check(에이전트 마지막 점검, 한 번도 안 했어도 객체이고 at·ok가 null이다)',
  'extra.actions': 'extra.actions(에이전트 세부의 할 수 있는 동작, 늘 객체)',
  'agents.href': 'extra.agents[].href(에이전트 카드의 주소, 늘 있다)',
  'links.href': 'extra.lucia.links[].href(주 에이전트 카드의 길, 늘 있다)',
  'history.href': 'extra.character.history[].href(캐릭터 개정의 주소, 늘 있다)',
  'ranks.value': 'options.ranks[].value(고르기의 값)',
  'harnesses.value': 'options.harnesses[].value(고르기의 값)',
  'models.value': 'options.harnesses[].models[].value(고르기의 값, 기본은 빈 글)',
  'efforts.value': 'options.harnesses[].efforts[].value(고르기의 값, 기본은 빈 글)',
  'data_boundaries.value': 'options.harnesses[].data_boundaries[].value(고르기의 값)',
  'isolations.value': 'options.isolations[].value(고르기의 값)',
  'tools.value': 'options.tools[].value·agent.tools[].value(도구 갈래의 값)',
  'grades.value': 'options.grades[].value(고르기의 값)',
  'options.memory_mib': 'options.memory_mib(만들기·세부의 메모리 범위 {default,min,max}, 늘 객체. 같은 이름의 agent.memory_mib는 숫자|null이다)',
  'limits.room_budget_usd': 'options.limits.room_budget_usd(범위 {default,min,max}, 늘 객체. agent.room_budget_usd는 숫자|null이다)',
  'limits.run_timeout_secs': 'options.limits.run_timeout_secs(범위, 늘 객체)',
  'limits.daily_budget_usd': 'options.limits.daily_budget_usd(범위, 늘 객체. agent.daily_budget_usd는 숫자|null이다)',
  // 대화 화면(admin/rooms.rs, 계약은 docs/derived.md 22장): 방·말이 늘 싣는 묶음과 값. 같은 이름이 다른 타입에서는 Option이라 걸린다.
  'extra.room': 'extra.room(대화방 세부의 방, 늘 객체. 없는 방은 view가 missing)',
  'room.agent': 'room.agent(방의 에이전트, 늘 객체. Option인 것은 거르기의 filter.agent다)',
  'rooms.agent': 'rooms[].agent(방 목록 줄의 에이전트, 늘 객체)',
  'recent.agent': 'rooms.recent[].agent(에이전트 세부의 최근 방, 늘 객체)',
  'messages.sender': 'messages[].sender(말한 이, 늘 객체. 모르는 이름도 이름을 그대로 싣는다)',
  'messages.at': 'messages[].at(말의 시각, AgentMessage.created_at)',
  'last.at': 'last.at(마지막 말의 시각, last가 있으면 늘 있다)',
  'room.budget_usd': 'AgentRoom.budget_usd: f64(Option인 것은 에이전트의 room_budget_usd다)',
  'rooms.budget_usd': 'AgentRoom.budget_usd: f64',
  'recent.budget_usd': 'AgentRoom.budget_usd: f64',
  'states.href': 'filter.states[].href(상태 거르기의 주소, 늘 있다)',
  // 저장소 줄의 글 칸: 모두 String이다.
  body: 'MemoryEntry·MemoryRevision·SkillRevision.body: String',
  summary: 'Activity·Approval·Signal·MemoryEntry·MemoryRevision.summary: String',
  // 줄을 가르는 값: 목록의 열쇠로 쓴다.
  id: '저장소 줄의 id는 늘 있다',
  key: '이름표 목록의 key는 늘 있다',
};

/** 건드리지 않는 곳: 화면이 값으로 갈라 쓰는 틀의 칸. */
const KEEP = new Set(['kind', 'page', 'path', 'title', 'csrf', 'consts', 'notices', 'overall', 'pending', 'ui', 'view', 'tz', 'now']);

/** `change`에는 칸 이름, 값, 그 칸을 가진 묶음의 이름(부모)이 간다. */
function mutate(
  value: unknown,
  change: (key: string, v: unknown, parent: string) => unknown | undefined,
  key = '',
  parent = '',
): unknown {
  if (Array.isArray(value)) {
    const swapped = change(key, value, parent);
    if (swapped !== undefined) return swapped;
    return value.map((v) => mutate(v, change, key, parent));
  }
  if (value && typeof value === 'object') {
    const out: Record<string, unknown> = {};
    for (const [k, v] of Object.entries(value)) {
      if (KEEP.has(k)) {
        out[k] = v;
        continue;
      }
      const swapped = Array.isArray(v) ? undefined : change(k, v, key);
      out[k] = swapped !== undefined ? swapped : mutate(v, change, k, key);
    }
    return out;
  }
  return value;
}

const NULL = Symbol('null');
const never = (key: string, parent: string) => key in NEVER_NULL || `${parent}.${key}` in NEVER_NULL;
const toNull = (names: Set<string>) => (key: string, v: unknown, parent: string) =>
  names.has(key) && !never(key, parent) && v !== null && !Array.isArray(v) ? NULL : undefined;
const unwrap = (v: unknown): unknown =>
  v === NULL ? null : Array.isArray(v) ? v.map(unwrap) : v && typeof v === 'object' ? Object.fromEntries(Object.entries(v).map(([k, x]) => [k, unwrap(x)])) : v;

function broken(data: PageData, url: string): string | null {
  const body = render(data, url);
  return body.textContent?.includes('이 화면을 그리지 못했습니다') ? (body.querySelector('[role="alert"]')?.textContent ?? '').slice(0, 200) : null;
}

afterEach(clear);

describe('빈 값이 와도 화면이 죽지 않는다', () => {
  for (const p of pages('full')) {
    it(`${p.name}: 비어 있을 수 있는 칸이 모두 null`, () => {
      const data = unwrap(mutate(p.data, toNull(optional))) as PageData;
      expect(broken(data, p.url)).toBeNull();
    });
    it(`${p.name}: 목록이 모두 빔`, () => {
      const data = mutate(p.data, (_key, v) => (Array.isArray(v) ? [] : undefined)) as PageData;
      expect(broken(data, p.url)).toBeNull();
    });
  }
});

describe.runIf(process.env.SWEEP === '1')('칸 이름 하나씩 비워 보기', () => {
  for (const p of pages('full')) {
    it(p.name, () => {
      const present = new Set<string>();
      mutate(p.data, (key) => {
        if (optional.has(key)) present.add(key);
        return undefined;
      });
      const failed: string[] = [];
      for (const name of present) {
        const data = unwrap(mutate(p.data, toNull(new Set([name])))) as PageData;
        const why = broken(data, p.url);
        if (why) failed.push(`${name}: ${why}`);
        clear();
      }
      expect(failed).toEqual([]);
    });
  }
});
