<script lang="ts">
  import { bytes, usd } from '../lib/format';
  import type { PageData, Tone } from '../lib/types';
  import type { ExtraAgentsDetail, ExtraAgentsMissing } from '../lib/types.gen';
  import {
    ActionForm,
    Badge,
    Button,
    Callout,
    Cluster,
    Columns,
    Confirm,
    Disclosure,
    Empty,
    Grid,
    Item,
    Items,
    Jump,
    KV,
    KVRow,
    Page,
    Picture,
    PostButton,
    Section,
    SelectField,
    Stat,
    Text,
    TextArea,
    TextField,
    Time,
    TONE_ICON,
  } from '../ui';
  import AgentIntroFields from './AgentIntroFields.svelte';
  import AgentLimitFields from './AgentLimitFields.svelte';
  import AgentPermissionFields from './AgentPermissionFields.svelte';

  // 에이전트 세부: 상태(켜기·끄기·지우기) → 프로필 · 소개서 · 실적 → 캐릭터 → 하네스 · 권한 · 한도 → 점검.
  // 쓰기 주소는 모두 데몬이 준 `urls`다. 이름·결·글은 데몬의 값을 그대로 쓰고, 화면이 새로 만들지 않는다.
  let { data }: { data: PageData<ExtraAgentsDetail | ExtraAgentsMissing> } = $props();
  const x = $derived.by(() => {
    const extra = data.extra;
    return 'agent' in extra ? extra : null;
  });
  // 데몬이 주는 결은 글(string)이라 여기서 Tone으로 좁힌다.
  const toneOf = (t: string): Tone => (['ok', 'warn', 'muted', 'info', 'bad'].includes(t) ? (t as Tone) : 'muted');

  // 걸린 시간: 60초 이상은 "2분 5초".
  const secs = (s: number): string => (s < 60 ? `${Math.round(s)}초` : `${Math.floor(s / 60)}분 ${Math.round(s % 60)}초`);
  const pick = (list: { value: string; label: string }[]) => list.map((c) => ({ value: c.value, label: c.label }));
  const aboutOf = (list: { label: string; about?: string }[]) =>
    list
      .filter((c) => (c.about ?? '') !== '')
      .map((c) => `${c.label}: ${c.about}`)
      .join(' ');

  // 하네스 구역에서 고른 하네스(처음은 지금 하네스). 모델·노력 목록이 이것을 따른다.
  let pickedHarness = $state<string | null>(null);
  const formHarness = $derived.by(() => {
    if (!x) return undefined;
    const value = pickedHarness ?? x.agent.harness;
    return x.options.harnesses.find((e) => e.value === value) ?? x.options.harnesses[0];
  });

  const jumps = [
    { id: 'agent-status', label: '상태' },
    { id: 'agent-profile', label: '프로필' },
    { id: 'agent-intro', label: '소개서' },
    { id: 'agent-record', label: '실적' },
    { id: 'agent-rooms', label: '대화' },
    { id: 'agent-character', label: '캐릭터' },
    { id: 'agent-harness', label: '하네스와 샌드박스' },
    { id: 'agent-permissions', label: '권한' },
    { id: 'agent-limits', label: '한도' },
    { id: 'agent-check', label: '점검' },
  ];
</script>

{#if x}
  {@const a = x.agent}
  {@const h = x.options.harnesses.find((e) => e.value === a.harness) ?? x.options.harnesses[0]}
  {@const checkTone = x.check.ok === null ? 'muted' : x.check.ok ? 'ok' : 'bad'}
  <Page title={a.name} back={{ href: '/agents', label: '에이전트' }}>
    {#snippet lead()}
      <code>{a.id}</code>{' · '}{a.rank_label}{#if a.intro.one_line !== ''}{' · '}{a.intro.one_line}{/if}
    {/snippet}
    {#snippet tabs()}<Jump items={jumps} />{/snippet}

    <Section id="agent-status" title="상태" icon="activity" tone={a.status === 'attention' ? 'warn' : undefined}>
      {#snippet end()}<Badge tone={toneOf(a.status_tone)}>{a.status_label}</Badge>{/snippet}
      {#snippet lead()}이 에이전트는 사용자와 직접 말하지 않습니다. Lucia가 일을 맡기고, 보고를 받아 전합니다.{/snippet}
      {#snippet foot()}
        <Cluster justify="between">
          <Text size="sm" tone="muted">{x.actions.delete_note}</Text>
          {#if x.actions.can_delete}
            <Confirm
              action={x.urls.delete}
              label="지우기"
              question={`에이전트 ${a.name}을(를) 지웁니다. ${x.actions.delete_note} 아래 칸에 아이디를 그대로 적어야 지워집니다.`}
              confirmLabel="지우기"
              danger
            >
              <TextField label={`확인: 아이디(${x.actions.delete_confirm})를 그대로 적습니다`} name="confirm" autocomplete="off" required placeholder={x.actions.delete_confirm} />
            </Confirm>
          {/if}
        </Cluster>
      {/snippet}

      {#if a.status_reason}
        <Callout tone={toneOf(a.status_tone)} title={a.status_label}>{a.status_reason}</Callout>
      {/if}
      {#if !x.actions.can_delete && x.actions.delete_block}
        <Callout tone="info" title="지울 수 없음">{x.actions.delete_block}</Callout>
      {/if}
      <KV>
        <KVRow label="하네스">{a.harness_label}{' ('}{a.provider_label}{')'}</KVRow>
        <KVRow label="모델">{a.model_label}{' · '}{a.effort_label}</KVRow>
        {#if a.harness_version}<KVRow label="하네스 버전">{a.harness_version}</KVRow>{/if}
        <KVRow label="오늘 쓴 비용">{usd(a.spend_today_usd)}</KVRow>
        <KVRow label="만든 때"><Time at={a.created_at} /></KVRow>
        <KVRow label="고친 때"><Time at={a.updated_at} /></KVRow>
      </KV>
      <Cluster>
        {#if x.actions.can_enable}
          <PostButton action={x.urls.enable} variant="primary" icon="play">켜기</PostButton>
        {/if}
        {#if x.actions.can_disable}
          <PostButton action={x.urls.disable}>끄기</PostButton>
        {/if}
      </Cluster>
      {#if x.actions.can_enable}
        <Text size="sm" tone="muted" block>켜기 전에 점검을 돌리고, 통과하면 켭니다. 모델은 부르지 않습니다.</Text>
      {/if}
    </Section>

    <Columns>
      <Section id="agent-profile" title="프로필" icon="users">
        <h3>그림</h3>
        {#if a.avatar_url}
          <Picture src={a.avatar_url} alt={`${a.name} 그림`} size="lg" />
          {#if a.avatar}
            <Text size="sm" tone="muted" block>
              {a.avatar.width}×{a.avatar.height}{' · '}{bytes(a.avatar.size)}{' · '}<Time at={a.avatar.set_at} />
            </Text>
          {/if}
        {:else}
          <Text size="sm" tone="muted" block>그림이 없어 기본 모습을 씁니다.</Text>
        {/if}
        <ActionForm action={x.urls.avatar} multipart>
          <TextField label="그림 올리기" name="file" type="file" accept="image/png,image/jpeg" required help={x.avatar_rules}>
            {#snippet action()}<Button type="submit">올리기</Button>{/snippet}
          </TextField>
        </ActionForm>
        {#if a.avatar_url}
          <Confirm
            action={x.urls.avatar_remove}
            label="그림 지우기"
            question="이 에이전트의 그림을 지우고 기본 모습으로 돌아갑니다."
            confirmLabel="지우기"
            danger
          />
        {/if}
        <h3>이름과 서열</h3>
        <ActionForm action={x.urls.profile}>
          <TextField label="이름" name="name" required maxlength={24} autocomplete="off" help={x.options.name_rule} value={a.name} />
          <SelectField label="서열" name="rank" options={pick(x.options.ranks)} value={a.rank} help={aboutOf(x.options.ranks)} />
          <Button type="submit">저장</Button>
        </ActionForm>
      </Section>

      <Section id="agent-intro" title="소개서" icon="list">
        {#snippet lead()}Lucia가 일을 맡길 사람을 고를 때 읽는 글입니다. 칸마다 600자까지 적습니다.{/snippet}
        <ActionForm action={x.urls.intro}>
          <AgentIntroFields
            one_line={a.intro.one_line}
            specialty={a.intro.specialty}
            strengths={a.intro.strengths}
            weaknesses={a.intro.weaknesses}
            brief_hints={a.intro.brief_hints}
          />
          <Button type="submit">저장</Button>
        </ActionForm>
      </Section>

      <Section id="agent-record" title="실적" icon="tasks">
        {#snippet lead()}맡긴 일의 기록에서 센 값입니다. Lucia는 일을 맡길 때 이 실적도 읽습니다.{/snippet}
        {#if x.record.empty}
          <Empty>아직 맡긴 일이 없습니다.</Empty>
        {:else}
          <Grid min="xs" stretch>
            <Stat label="맡긴 일" value={String(x.record.assigned)}>{x.record.open}건 진행 중</Stat>
            <Stat label="끝난 일" value={String(x.record.closed)}>{x.record.done}건 완료</Stat>
            <Stat label="완료 비율" value={x.record.done_ratio_label} />
            <Stat label="평균 시간" value={x.record.avg_secs !== null ? secs(x.record.avg_secs) : '—'} />
            <Stat label="평균 비용" value={x.record.avg_cost_usd !== null ? usd(x.record.avg_cost_usd) : '—'} />
          </Grid>
          {#if x.record.last_failure}
            <Callout tone="warn" title="최근 실패">
              <Time at={x.record.last_failure.at} />{' · '}{x.record.last_failure.title}{': '}{x.record.last_failure.reason}
            </Callout>
          {/if}
        {/if}
      </Section>
    </Columns>

    <Section id="agent-rooms" title="대화" icon="send" hint={`열린 방 ${x.rooms.open_count}개`}>
      {#snippet lead()}Lucia와 이 에이전트가 주고받은 최근 대화방입니다. 방에서는 들여다보기와 멈추기만 할 수 있습니다.{/snippet}
      {#if x.rooms.recent.length === 0}
        <Empty>아직 이 에이전트와의 대화방이 없습니다.</Empty>
      {:else}
        <Items>
          {#each x.rooms.recent as r (r.id)}
            <Item href={r.href} title={r.title} icon="send" tone={toneOf(r.status_tone)}>
              {r.kind_label}{' · '}{r.status_label}{' · '}{r.root_label}{#if r.last}{' · '}{r.last.kind_label}{': '}{r.last.text}{/if}{' · '}<Time at={r.updated_at} />
            </Item>
          {/each}
        </Items>
      {/if}
      <Cluster><Button href={x.rooms.all_href} size="sm">대화 모두 보기</Button></Cluster>
    </Section>

    <Section id="agent-character" title="캐릭터" icon="chat" hint={x.character.content_bytes !== null ? `${x.character.content_bytes} / ${x.character.max_bytes}바이트` : undefined}>
      {#if x.character.error !== null}
        <Callout tone="warn">캐릭터 파일을 읽지 못했습니다: {x.character.error}</Callout>
      {:else}
        <Callout tone="info">
          말투, 이름, 관계 같은 캐릭터만 씁니다. 판단, 정확성, 승인 규칙은 캐릭터로 바뀌지 않습니다. 고친 내용은 이 에이전트의 다음 새 세션부터 적용됩니다.
        </Callout>
        {#if x.character.safety_missing}
          <Callout tone="warn" title="우선하는 것 절이 없음">‘캐릭터보다 우선하는 것’ 절이 없습니다. 판단과 승인 규칙을 지키려면 이 절을 되살리세요.</Callout>
        {/if}
        <ActionForm action={x.urls.character}>
          <input type="hidden" name="base" value={x.character.fingerprint ?? ''} />
          <TextArea label="내용(마크다운)" name="content" rows={22} spellcheck={false} required mono value={x.character.content ?? ''} />
          <TextField label="바꾼 까닭(기록용, 비워도 됩니다)" name="note" maxlength={200} placeholder="예: 말투를 정했다">
            {#snippet action()}<Button type="submit">저장</Button>{/snippet}
          </TextField>
        </ActionForm>
        <Disclosure summary="캐릭터를 쓸 때 알아 둘 것">
          <ul>
            <li>말투, 이름, 관계 같은 캐릭터만 씁니다. 바뀌는 사실은 넣지 않습니다. 그런 것은 일을 맡길 때 Lucia가 알려 줍니다.</li>
            <li>전체가 매 실행 모델에 들어가므로 짧을수록 좋습니다. 메모나 주석도 그대로 들어갑니다.</li>
            <li>이 에이전트는 캐릭터를 고칠 수 없습니다(읽기 전용). 고치는 곳은 이 화면뿐입니다.</li>
            <li>다른 에이전트의 세션은 일 단위라, 고친 내용이 금방 적용됩니다.</li>
          </ul>
        </Disclosure>
      {/if}
      <h3>변경 기록</h3>
      {#if x.character.history.length === 0}
        <Empty>아직 이 화면에서 고친 적이 없습니다.</Empty>
      {:else}
        <Items>
          {#each x.character.history as r (r.id)}
            <Item href={r.href} title={`개정 ${r.id} · ${r.note}`}>
              <Time at={r.at} />{' · '}{r.ui.bytes}바이트
            </Item>
          {/each}
        </Items>
      {/if}
    </Section>

    <Columns>
      <Section id="agent-harness" title="하네스와 샌드박스" icon="server">
        <KV>
          <KVRow label="하네스">{a.harness_label}{' ('}{a.provider_label}{')'}</KVRow>
          <KVRow label="격리">{a.isolation_label}</KVRow>
          <KVRow label="샌드박스">{a.sandbox ?? '없음'}</KVRow>
          {#if a.memory_mib !== null}<KVRow label="메모리 상한">{a.memory_mib}{' MiB'}</KVRow>{/if}
          {#if a.harness_version}<KVRow label="하네스 버전">{a.harness_version}</KVRow>{/if}
        </KV>
        <Text size="sm" tone="muted" block>격리와 메모리는 만든 뒤에 바꾸지 않습니다.</Text>
        {#if h && !h.own_isolation}<Callout tone="info">{h.isolation_note}</Callout>{/if}
        {#if h && h.builtin_note !== ''}<Callout tone="warn">{h.builtin_note}</Callout>{/if}
        {#if h && h.cost_note !== ''}<Text size="sm" tone="muted" block>{h.cost_note}</Text>{/if}
        <ActionForm action={x.urls.harness}>
          <SelectField
            label="하네스"
            name="harness"
            options={pick(x.options.harnesses)}
            value={a.harness}
            help={x.options.harnesses.length > 1 ? '모델과 노력 수준은 고른 하네스의 목록입니다.' : undefined}
            onpick={(v) => (pickedHarness = v)}
          />
          {#if formHarness}
            <SelectField label="모델" name="model" options={pick(formHarness.models)} value={a.model} help={aboutOf(formHarness.models)} />
            <SelectField label="노력 수준" name="effort" options={pick(formHarness.efforts)} value={a.effort} />
            {#if a.isolation === 'own' && !formHarness.own_isolation}
              <Text size="sm" tone="muted" block>{formHarness.isolation_note}</Text>
            {/if}
          {/if}
          <Button type="submit">저장</Button>
        </ActionForm>
      </Section>

      <Section id="agent-permissions" title="권한과 자료 경계" icon="shield">
        <ActionForm action={x.urls.permissions}>
          <AgentPermissionFields
            options={x.options}
            harness={a.harness}
            tools={a.tools.filter((t) => t.on).map((t) => t.value)}
            max_grade={a.max_grade}
            data_boundary={a.data_boundary}
          />
          <Button type="submit">저장</Button>
        </ActionForm>
      </Section>

      <Section id="agent-limits" title="한도" icon="clock">
        <ActionForm action={x.urls.limits}>
          <AgentLimitFields
            limits={x.options.limits}
            room_budget_usd={a.room_budget_usd}
            run_timeout_secs={a.run_timeout_secs}
            daily_budget_usd={a.daily_budget_usd}
          />
          <Button type="submit">저장</Button>
        </ActionForm>
      </Section>
    </Columns>

    <Section id="agent-check" title="점검" icon="check-circle">
      {#snippet end()}
        {#if x.check.at !== null}<Time at={x.check.at} />{/if}
        <Badge tone={checkTone}>{x.check.ok === null ? '점검한 적 없음' : x.check.ok ? '통과' : '실패'}</Badge>
      {/snippet}
      {#snippet lead()}‘지금 점검’은 모델을 부르지 않고 샌드박스·하네스·연결을 봅니다.{/snippet}
      {#if x.check.lines.length === 0}
        <Empty>아직 점검한 적이 없습니다. ‘지금 점검’을 눌러 보세요.</Empty>
      {:else}
        <Items>
          {#each x.check.lines as line, i (i)}
            <Item icon={TONE_ICON[line.ok ? 'ok' : 'bad']} tone={line.ok ? 'ok' : 'bad'} title={line.name}>{line.detail}</Item>
          {/each}
        </Items>
      {/if}
      {#if x.check.live}
        <h3>마지막 인사 한 번</h3>
        <Text size="sm" tone="muted" block>
          <Time at={x.check.live.at} />{' · '}{x.check.live.ok ? '답했습니다' : '답하지 못했습니다'}
        </Text>
        <Text block>{x.check.live.text}</Text>
      {/if}
      <Cluster>
        {#if x.actions.can_check}
          <PostButton action={x.urls.check} icon="refresh">지금 점검</PostButton>
        {/if}
        {#if x.actions.can_greet}
          <Confirm action={x.urls.greet} label="인사 한 번" question={x.actions.greet_note} confirmLabel="인사하기" />
        {/if}
      </Cluster>
      <Text size="sm" tone="muted" block>{x.actions.greet_note}</Text>
      {#if !x.actions.can_greet && x.actions.greet_block}
        <Text size="sm" tone="muted" block>{x.actions.greet_block}</Text>
      {/if}
    </Section>
  </Page>
{:else}
  <Page title="에이전트" back={{ href: '/agents', label: '에이전트' }}>
    <Section id="agent-missing" title="찾을 수 없음">
      <Empty>없는 에이전트입니다. 지웠거나 아이디가 틀렸습니다.</Empty>
    </Section>
  </Page>
{/if}
