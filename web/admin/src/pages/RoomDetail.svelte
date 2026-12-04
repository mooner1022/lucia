<script lang="ts">
  import { load } from '../lib/app.svelte';
  import { usd } from '../lib/format';
  import type { PageData, Tone } from '../lib/types';
  import type { ExtraRoomsDetail, ExtraRoomsMissing } from '../lib/types.gen';
  import { Badge, Button, Callout, Cluster, Confirm, Disclosure, Empty, Item, Items, KV, KVRow, Page, Picture, Section, Text, Time } from '../ui';

  // 대화방 하나(결정 0077 단계 3): 방 정보와 말(오래된 것부터). 열린 방이면 멈추기(묻는 창)가 있다.
  // 말한 이의 이름·그림, 종류 이름과 결은 데몬이 준 값이다. 본문은 글로만 넣는다.
  let { data }: { data: PageData<ExtraRoomsDetail | ExtraRoomsMissing> } = $props();
  const x = $derived.by(() => {
    const extra = data.extra;
    return 'room' in extra ? extra : null;
  });
  // 데몬이 주는 결은 글(string)이라 여기서 Tone으로 좁힌다.
  const toneOf = (t: string): Tone => (['ok', 'warn', 'muted', 'info', 'bad'].includes(t) ? (t as Tone) : 'muted');
  // 본문의 줄바꿈은 문단으로 나눈다(빈 줄은 뺀다).
  const paragraphs = (body: string) => body.split('\n').filter((line) => line.trim() !== '');
  const externalNote = $derived(x?.messages.find((m) => m.external)?.external_note ?? null);

  // 열린 방을 보는 동안은 몇 초마다 조용히 다시 물어 새 말을 받는다(데몬이 정한 간격, 앞의 말을 볼 때는 없다).
  $effect(() => {
    const seconds = x?.refresh_secs ?? null;
    if (seconds === null || !(seconds > 0)) return;
    const timer = setInterval(() => void load({ quiet: true, keepFlash: true }), seconds * 1000);
    return () => clearInterval(timer);
  });
</script>

{#if x}
  {@const r = x.room}
  <Page title={r.title} back={{ href: '/rooms', label: '대화' }}>
    {#snippet lead()}
      <code>{r.id}</code>{' · '}{r.kind_label}{' · '}{r.root_label}
    {/snippet}

    <Section id="room-state" title="방" icon="send" tone={r.status === 'failed' ? 'bad' : undefined}>
      {#snippet end()}<Badge tone={toneOf(r.status_tone)}>{r.status_label}</Badge>{/snippet}
      {#snippet lead()}지금은 들여다보기와 멈추기만 할 수 있습니다. 에이전트는 사용자와 직접 말하지 않고, 사용자에게 가는 말은 Lucia가 전합니다.{/snippet}
      {#snippet foot()}
        {#if x.actions.can_stop}
          <Cluster justify="between">
            <Text size="sm" tone="muted">도는 차례를 바로 끝내고 방을 닫습니다.</Text>
            <Confirm action={x.actions.stop_url} label="멈추기" question={x.actions.stop_question} confirmLabel="멈추기" danger />
          </Cluster>
        {:else if x.actions.stop_block}
          <Text size="sm" tone="muted">{x.actions.stop_block}</Text>
        {/if}
      {/snippet}

      {#if r.status_note}
        <Callout tone={toneOf(r.status_tone)} title={r.status_label}>{r.status_note}</Callout>
      {/if}
      <KV>
        <KVRow label="에이전트">
          {#if r.agent.href}<a href={r.agent.href}>{r.agent.name}</a>{:else}{r.agent.name}{/if}{#if r.agent.rank_label}{' · '}{r.agent.rank_label}{/if}
        </KVRow>
        <KVRow label="쓴 비용">{usd(r.cost_usd)}{' / 예산 '}{usd(r.budget_usd)}</KVRow>
        <KVRow label="오간 횟수">{r.turns}{' / '}{r.turns_max}{'번'}</KVRow>
        {#if r.task}
          <KVRow label="이어진 작업"><a href={r.task.href}>{r.task.title}</a>{' · '}{r.task.status_label}</KVRow>
        {/if}
        <KVRow label="연 때"><Time at={r.created_at} /></KVRow>
        <KVRow label="바뀐 때"><Time at={r.updated_at} /></KVRow>
        {#if r.closed_at}<KVRow label="닫은 때"><Time at={r.closed_at} /></KVRow>{/if}
      </KV>
      {#if r.tainted}
        <Text size="sm" tone="warn" block>이 방은 외부 글에 닿은 실행이 말한 적이 있습니다.</Text>
      {/if}
      <Cluster><Button href={x.agent_rooms_href} size="sm">이 에이전트의 다른 방</Button></Cluster>
    </Section>

    <Section id="room-messages" title="말" icon="chat" hint={`${x.messages.length}개`}>
      {#snippet lead()}
        Lucia와 에이전트 사이의 말입니다. 진행 알림은 접어 둡니다.{#if externalNote}{' '}{externalNote}{/if}
      {/snippet}
      {#if x.earlier_href}
        <Cluster><Button href={x.earlier_href} size="sm">앞의 말 더 보기</Button></Cluster>
      {/if}
      {#if x.messages.length === 0}
        <Empty>아직 말이 없습니다.</Empty>
      {:else}
        <Items>
          {#each x.messages as m (m.id)}
            {#snippet heading()}
              {m.sender.name}{#if m.sender.rank_label}{' '}<Badge tone="muted" plain>{m.sender.rank_label}</Badge>{/if}{' '}<Badge tone={toneOf(m.kind_tone)} plain>{m.kind_label}</Badge>
            {/snippet}
            {#snippet end()}
              {#if m.external}<Badge tone="warn" plain>외부 글</Badge>{/if}
              <Time at={m.at} />
            {/snippet}
            {#snippet extra()}
              {#if m.fold}
                <Disclosure summary={m.one_line}>
                  {#each paragraphs(m.body) as line, i (i)}<Text block>{line}</Text>{/each}
                </Disclosure>
              {:else}
                {#each paragraphs(m.body) as line, i (i)}<Text block>{line}</Text>{/each}
              {/if}
              {#if m.files.length > 0}
                <Cluster>
                  {#each m.files as f (f.id)}
                    <Button href={f.href} size="sm" icon="download">{f.name}</Button>
                  {/each}
                </Cluster>
              {/if}
            {/snippet}
            {#snippet media()}<Picture src={m.sender.avatar_url ?? ''} alt={`${m.sender.name} 그림`} size="sm" />{/snippet}
            {#if m.sender.avatar_url}
              <Item {heading} {end} {extra} {media}>{#if m.recipient_name}{'받는 이: '}{m.recipient_name}{/if}</Item>
            {:else}
              <Item {heading} {end} {extra} icon={m.sender.icon} tone={toneOf(m.kind_tone)}>{#if m.recipient_name}{'받는 이: '}{m.recipient_name}{/if}</Item>
            {/if}
          {/each}
        </Items>
      {/if}
      {#if x.latest_href}
        <Cluster><Button href={x.latest_href} size="sm">최근 말로</Button></Cluster>
      {/if}
    </Section>
  </Page>
{:else}
  <Page title="대화" back={{ href: '/rooms', label: '대화' }}>
    <Section id="room-missing" title="찾을 수 없음">
      <Empty>없는 대화방입니다. 주소의 방 아이디를 확인해 주세요.</Empty>
    </Section>
  </Page>
{/if}
