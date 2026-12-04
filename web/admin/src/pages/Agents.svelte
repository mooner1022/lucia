<script lang="ts">
  import { usd } from '../lib/format';
  import type { PageData, Tone } from '../lib/types';
  import type { ExtraAgentsList } from '../lib/types.gen';
  import { Badge, Button, Callout, Cluster, Disclosure, Empty, Item, Items, Page, Picture, Section, Text } from '../ui';

  // 에이전트 목록: 맨 앞은 주 에이전트(Lucia, 고치기 없이 길만), 그 뒤는 사용자가 만든 에이전트(만든 순서).
  // 이름·서열·상태·모델 이름은 모두 데몬이 준 글이다.
  let { data }: { data: PageData<ExtraAgentsList> } = $props();
  const x = $derived(data.extra);
  // 데몬이 주는 결은 글(string)이라 여기서 Tone으로 좁힌다.
  const toneOf = (t: string): Tone => (['ok', 'warn', 'muted', 'info', 'bad'].includes(t) ? (t as Tone) : 'muted');
</script>

{#snippet cardHeading(name: string, rank: string)}
  {name}{' '}<Badge tone="info" plain>{rank}</Badge>
{/snippet}

<Page title="에이전트">
  {#snippet lead()}
    Lucia가 일을 맡기는 다른 에이전트입니다. 사용자와 직접 말하지 않고, 일의 결과는 Lucia가 받아 전합니다.
  {/snippet}
  {#snippet actions()}
    {#if x.can_create}<Button href={x.create_href} variant="primary" icon="plus">새 에이전트 만들기</Button>{/if}
  {/snippet}

  {#if !x.can_create && x.create_block}
    <Callout tone="warn">{x.create_block}</Callout>
  {/if}

  <Section id="agent-main" title="주 에이전트" icon="chat">
    <Items>
      <Item heading={lucia} icon={x.lucia.avatar_url ? undefined : 'chat'} media={x.lucia.avatar_url ? luciaMedia : undefined}>
        {x.lucia.one_line}
        <Text size="sm" tone="muted" block>{x.lucia.model_label}</Text>
        {#snippet extra()}
          <Cluster>
            {#each x.lucia.links as link, i (i)}
              <Button href={link.href} size="sm">{link.label}</Button>
            {/each}
          </Cluster>
        {/snippet}
      </Item>
    </Items>
  </Section>

  <Section id="agent-list" title="에이전트" icon="users" hint={`${x.count} / ${x.max}`}>
    {#if x.agents.length === 0}
      <Empty>아직 만든 에이전트가 없습니다. 만들면 Lucia가 소개서를 읽고 알맞은 일을 맡깁니다.</Empty>
    {:else}
      <Items>
        {#each x.agents as a (a.id)}
          {#snippet heading()}{@render cardHeading(a.name, a.rank_label)}{/snippet}
          {#snippet end()}<Badge tone={toneOf(a.status_tone)}>{a.status_label}</Badge>{/snippet}
          {#snippet body()}
            {#if a.one_line !== ''}{a.one_line}{/if}
            <Text size="sm" tone="muted" block>
              {a.harness_label}{' · '}{a.model_label}{#if a.effort_label}{' · '}{a.effort_label}{/if}{' · '}{a.isolation_label}{#if a.sandbox}{' · '}<code>{a.sandbox}</code>{/if}{' · 오늘 '}{usd(a.spend_today_usd)}
            </Text>
            {#if a.status_reason}<Text size="sm" tone="warn" block>{a.status_reason}</Text>{/if}
          {/snippet}
          {#snippet media()}<Picture src={a.avatar_url ?? ''} alt={`${a.name} 그림`} size="sm" />{/snippet}
          {#if a.avatar_url}
            <Item href={a.href} {heading} {end} {media}>{@render body()}</Item>
          {:else}
            <Item href={a.href} {heading} {end} icon="users" tone={toneOf(a.status_tone)}>{@render body()}</Item>
          {/if}
        {/each}
      </Items>
    {/if}
  </Section>

  <Disclosure summary="에이전트는 이렇게 일합니다">
    <p>에이전트는 사용자와 직접 말하지 않습니다. 일은 Lucia가 맡기고, 에이전트의 보고는 Lucia가 읽고 판단해 사용자에게 전합니다. 에이전트의 말은 사용자의 말이 아닙니다.</p>
    <p>
      에이전트에게 연 도구가 읽은 자료는 그 에이전트 제공자의 모델로 갑니다. 새 에이전트는 보고와 작업 진행만 열려 있고, 나머지는 만들 때나 세부 화면에서 하나씩 켭니다.
    </p>
    <p>에이전트의 캐릭터·소개서·권한·한도는 사용자만 고칩니다. 에이전트나 Lucia는 고칠 수 없습니다.</p>
    <p>세부 화면의 ‘인사 한 번’은 모델을 한 번 불러 확인하므로 구독 사용량이 듭니다. ‘지금 점검’은 모델을 부르지 않습니다.</p>
  </Disclosure>
</Page>

{#snippet lucia()}
  {x.lucia.name}{' '}<Badge tone="info" plain>{x.lucia.rank_label}</Badge>
{/snippet}
{#snippet luciaMedia()}
  <Picture src={x.lucia.avatar_url ?? ''} alt={`${x.lucia.name} 그림`} size="sm" />
{/snippet}
