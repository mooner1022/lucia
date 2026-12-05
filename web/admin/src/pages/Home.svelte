<script lang="ts">
  import type { PageData, Tone } from '../lib/types';
  import { Badge, Callout, CategoryMap, Columns, Empty, Item, Items, Page, Section, Text, Time } from '../ui';

  // 홈(결정 0083): 먼저 카테고리 여덟 개의 격자(칸마다 그 안의 화면 이름과 확인할 것 수: 무엇이 어디에 있는지가 한 번에 보인다),
  // 그다음 "내가 할 것이 있나"(확인할 것: 데몬이 모든 화면에서 모은다), 곧 올 일·최근 활동. 홈에는 폼을 두지 않는다: 권한 모드는 윗막대의 칩, 지금 실행은
  // 시스템 › 정기 루틴, 사용량은 시스템 › 사용량, 승인 대기는 활동 › 승인에 있다.
  let { data }: { data: PageData } = $props();
  const s = $derived(data.snapshot);

  const toneIcon: Record<Tone, string> = { ok: 'check-circle', bad: 'x-circle', warn: 'alert', info: 'info', muted: 'info' };
  const pathOf = (key: string) => data.consts.categories.find((c) => c.key === key)?.path ?? '/';

  // 곧 올 일: 후속 조치, 챙기는 마감, 진행 중인 목표의 다음 점검을 시각순으로 섞는다.
  type Upcoming = { key: string; at: string; kind: string; title: string; icon: string };
  const upcoming = $derived.by(() => {
    const rows: Upcoming[] = [];
    for (const f of s.followups_open) rows.push({ key: `f-${f.id}`, at: f.due_at, kind: '후속 조치', title: f.task, icon: 'clock' });
    for (const n of s.nudges) rows.push({ key: `n-${n.id}`, at: n.due_at, kind: '챙기는 마감', title: n.title, icon: 'flag' });
    for (const v of s.goals) {
      if (v.ui.open && v.goal.next_review_at) {
        rows.push({ key: `g-${v.goal.id}`, at: v.goal.next_review_at, kind: '목표 점검', title: v.goal.title, icon: 'tasks' });
      }
    }
    return rows.sort((a, b) => Date.parse(a.at) - Date.parse(b.at));
  });
  const openGoals = $derived(s.goals.filter((g) => g.ui.open).length);
</script>

<Page title="홈" desc="지금 상태와 손볼 것을 한눈에 봅니다.">
  <CategoryMap {data} label="카테고리" compact />

  <Section
    id="attention"
    title="확인할 것"
    icon="bell"
    hint={data.notices.length > 0 ? `${data.notices.length}건` : undefined}
    tone={data.overall.tone}
  >
    {#snippet end()}<Badge tone={data.overall.tone}>{data.overall.label}</Badge>{/snippet}
    {#if data.notices.length === 0}
      <Callout tone="ok">손볼 것이 없습니다. 모두 정상입니다.</Callout>
    {:else}
      <Items>
        {#each data.notices as n}
          <Item icon={toneIcon[n.tone]} tone={n.tone} href={n.page} title={n.text} />
        {/each}
      </Items>
    {/if}
  </Section>

  <Columns>
    <Section id="upcoming" title="곧 올 일" icon="clock">
      {#snippet end()}<a href={pathOf('work')}>할 일에서 관리</a>{/snippet}
      <Text tone="muted" size="sm" block>
        목표 {openGoals}개 · 작업 {s.tasks_open.length}건 · 후속 조치 {s.followups_open.length}건 · 챙기는 마감 {s.nudges.length}건
      </Text>
      {#if upcoming.length === 0}
        <Empty>예정된 일이 없습니다.</Empty>
      {:else}
        <Items>
          {#each upcoming.slice(0, 6) as r (r.key)}
            <Item title={r.title} icon={r.icon}>{r.kind} · <Time at={r.at} /></Item>
          {/each}
        </Items>
      {/if}
    </Section>

    <Section id="recent" title="최근 활동" icon="activity">
      {#snippet end()}<a href={pathOf('activity')}>모두 보기</a>{/snippet}
      {#if s.activity.length === 0}
        <Empty>아직 기록된 활동이 없습니다.</Empty>
      {:else}
        <Items>
          {#each s.activity.slice(0, 6) as a (a.id)}
            <Item title={a.ui.label} icon={a.ui.icon} tone={a.ui.tone}>
              {a.ui.detail}
              {#snippet end()}<Time at={a.at} />{/snippet}
            </Item>
          {/each}
        </Items>
      {/if}
    </Section>
  </Columns>
</Page>
