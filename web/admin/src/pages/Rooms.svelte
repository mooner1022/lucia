<script lang="ts">
  import { usd } from '../lib/format';
  import type { PageData, Tone } from '../lib/types';
  import type { ExtraRoomsList } from '../lib/types.gen';
  import { Badge, Button, Cluster, Disclosure, Empty, Item, Items, Page, Picture, Section, Tabs, Text, Time } from '../ui';

  // 대화방 목록(결정 0077 단계 3): 열린 방 먼저, 그다음 최근. 거르기(상태·에이전트)와 쪽 길은 모두 데몬이 준 주소다.
  // 이름·결·설명은 데몬의 값을 그대로 쓴다. 사용자가 끼어드는 한마디·참여는 아직 없다(단계 5).
  let { data }: { data: PageData<ExtraRoomsList> } = $props();
  const x = $derived(data.extra);
  // 데몬이 주는 결은 글(string)이라 여기서 Tone으로 좁힌다.
  const toneOf = (t: string): Tone => (['ok', 'warn', 'muted', 'info', 'bad'].includes(t) ? (t as Tone) : 'muted');
</script>

<Page title="대화">
  {#snippet lead()}
    Lucia와 다른 에이전트가 일을 두고 주고받은 말입니다. 에이전트는 사용자와 직접 말하지 않습니다. 지금은 들여다보기와 멈추기만 할 수 있습니다.
  {/snippet}
  {#snippet tabs()}
    <Tabs label="방 상태" items={x.filter.states.map((s) => ({ href: s.href, label: s.label, current: s.current }))} />
  {/snippet}

  <Section id="room-list" title="대화방" icon="send" hint={x.pager.range_label}>
    {#if x.filter.agents.length > 1}
      <Tabs label="에이전트" items={x.filter.agents.map((a) => ({ href: a.href, label: a.label, current: a.current }))} />
    {/if}
    {#if x.filter.agent_name}
      <Text size="sm" tone="muted" block>{x.filter.agent_name}의 방만 봅니다.</Text>
    {/if}
    {#if x.rooms.length === 0}
      {#if x.filter.any}
        <Empty>고른 조건에 맞는 방이 없습니다.</Empty>
        <Cluster><Button href={x.filter.clear_href} size="sm">모든 방 보기</Button></Cluster>
      {:else}
        <Empty>아직 대화방이 없습니다. Lucia가 다른 에이전트에게 일을 맡기거나 물으면 여기에 방이 생깁니다.</Empty>
      {/if}
    {:else}
      <Items>
        {#each x.rooms as r (r.id)}
          {#snippet heading()}{r.title}{' '}<Badge tone="info" plain>{r.kind_label}</Badge>{/snippet}
          {#snippet end()}<Badge tone={toneOf(r.status_tone)}>{r.status_label}</Badge>{/snippet}
          {#snippet body()}
            <Text size="sm" tone="muted" block>
              {r.agent.name}{#if r.agent.rank_label}{' · '}{r.agent.rank_label}{/if}{' · '}{r.root_label}{' · '}{usd(r.cost_usd)}{' / '}{usd(r.budget_usd)}{' · 오간 횟수 '}{r.turns}{' / '}{r.turns_max}
            </Text>
            {#if r.last}
              <Text size="sm" block>{r.last.sender_name}{' · '}{r.last.kind_label}{': '}{r.last.text}{' · '}<Time at={r.last.at} /></Text>
            {:else}
              <Text size="sm" tone="muted" block>아직 말이 없습니다{' · '}<Time at={r.updated_at} /></Text>
            {/if}
            {#if r.task}<Text size="sm" tone="muted" block>작업: {r.task.title}{' · '}{r.task.status_label}</Text>{/if}
            {#if r.status_note}<Text size="sm" tone={toneOf(r.status_tone)} block>{r.status_note}</Text>{/if}
          {/snippet}
          {#snippet media()}<Picture src={r.agent.avatar_url ?? ''} alt={`${r.agent.name} 그림`} size="sm" />{/snippet}
          {#if r.agent.avatar_url}
            <Item href={r.href} {heading} {end} {media}>{@render body()}</Item>
          {:else}
            <Item href={r.href} {heading} {end} icon={r.agent.icon} tone={toneOf(r.status_tone)}>{@render body()}</Item>
          {/if}
        {/each}
      </Items>
    {/if}
    {#snippet foot()}
      {#if x.pager.prev_href || x.pager.next_href}
        <Cluster justify="between">
          {#if x.pager.prev_href}<Button href={x.pager.prev_href} size="sm" icon="arrow-left">앞 쪽</Button>{:else}<span></span>{/if}
          <Text size="sm" tone="muted">{x.pager.page}{' / '}{x.pager.pages}{'쪽'}</Text>
          {#if x.pager.next_href}<Button href={x.pager.next_href} size="sm">다음 쪽</Button>{:else}<span></span>{/if}
        </Cluster>
      {/if}
    {/snippet}
  </Section>

  <Disclosure summary="대화방은 이렇게 돕니다">
    <p>방 하나는 Lucia와 다른 에이전트 하나가 일 하나를 두고 주고받는 자리입니다. 에이전트의 보고는 Lucia가 받아 판단하고, 사용자에게 전할지는 Lucia가 정합니다.</p>
    <p>
      열린 방은 한꺼번에 {x.limits.open_max}개까지이고, 방 하나에서 에이전트가 도는 차례는 {x.limits.turns_max}번까지입니다. 에이전트의 말로 Lucia를 깨우는 것은 하루
      {x.limits.daily_wakes_max}번까지이고, {x.limits.stale_days}일 동안 움직임이 없는 방은 닫힙니다.
    </p>
    <p>방을 멈추면 도는 차례가 바로 끝나고, 이어진 작업도 그만둡니다. 다시 시키려면 Lucia에게 말합니다.</p>
  </Disclosure>
</Page>
