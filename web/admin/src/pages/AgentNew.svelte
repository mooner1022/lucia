<script lang="ts">
  import type { PageData } from '../lib/types';
  import type { ExtraAgentsNew } from '../lib/types.gen';
  import { ActionForm, Button, Callout, Cluster, Columns, Jump, KV, KVRow, Page, Section, SelectField, Text, TextArea, TextField } from '../ui';
  import AgentIntroFields from './AgentIntroFields.svelte';
  import AgentLimitFields from './AgentLimitFields.svelte';
  import AgentPermissionFields from './AgentPermissionFields.svelte';

  // 새 에이전트 만들기: 이름·서열 → 하네스·모델 → 소개서 → 캐릭터 → 권한·자료 경계·한도 순으로 한 폼에 적는다.
  // 저장하면 데몬이 (자기 샌드박스면) 샌드박스를 만들고 점검까지 마친 뒤 답한다. 입력은 실패하면 남지 않는다.
  let { data }: { data: PageData<ExtraAgentsNew> } = $props();
  const x = $derived(data.extra);
  const f = $derived(x.form);
  // 생성된 꼴은 도구 목록과 하루 예산(비면 null)을 unknown으로 준다. 데몬이 주는 값은 글 목록과 수·null이다.
  const tools = $derived(f.tools as string[]);
  const dailyBudget = $derived(f.daily_budget_usd as number | null);
  // 고른 하네스(처음은 폼의 값). 모델·노력 목록, 격리 선택지, 권한 안내가 이것을 따른다.
  let picked = $state<string | null>(null);
  const chosen = $derived(picked ?? f.harness);
  const harness = $derived(x.options.harnesses.find((h) => h.value === chosen) ?? x.options.harnesses[0]);
  // 자기 샌드박스를 받지 않는 하네스(Antigravity CLI)면 그 선택지를 막는다(데몬도 거절한다).
  const isolations = $derived(
    x.options.isolations.map((i) => ({ value: i.value, label: i.label, disabled: i.value === 'own' && harness?.own_isolation === false })),
  );
  const pick = (list: { value: string; label: string }[]) => list.map((c) => ({ value: c.value, label: c.label }));
  const aboutOf = (list: { label: string; about?: string }[]) =>
    list
      .filter((c) => (c.about ?? '') !== '')
      .map((c) => `${c.label}: ${c.about}`)
      .join(' ');

  const jumps = [
    { id: 'agent-basic', label: '이름과 서열' },
    { id: 'agent-harness', label: '하네스와 격리' },
    { id: 'agent-intro', label: '소개서' },
    { id: 'agent-character', label: '캐릭터' },
    { id: 'agent-permissions', label: '권한과 자료 경계' },
    { id: 'agent-limits', label: '한도' },
  ];
</script>

<Page title="새 에이전트" back={{ href: '/agents', label: '에이전트' }}>
  {#snippet lead()}
    에이전트는 사용자와 직접 말하지 않습니다. Lucia가 소개서를 읽고 일을 맡기고, 결과를 받아 전합니다. 새 에이전트는 보고와 작업 진행만 열려 있고, 나머지는 아래에서 켭니다.
  {/snippet}
  {#snippet tabs()}{#if x.can_create}<Jump items={jumps} />{/if}{/snippet}

  {#if !x.can_create}
    <Callout tone="warn" title="지금은 만들 수 없습니다">{x.create_block ?? ''}</Callout>
  {:else}
    <ActionForm action={x.action}>
      <Columns>
        <Section id="agent-basic" title="이름과 서열" icon="users">
          <TextField label="아이디" name="id" required minlength={2} maxlength={24} autocomplete="off" help={x.options.id_rule} value={f.id} />
          <TextField label="이름" name="name" required maxlength={24} autocomplete="off" help={x.options.name_rule} value={f.name} />
          <SelectField label="서열" name="rank" options={pick(x.options.ranks)} value={f.rank} help={aboutOf(x.options.ranks)} />
        </Section>

        <Section id="agent-harness" title="하네스와 격리" icon="server">
          <SelectField
            label="하네스"
            name="harness"
            options={pick(x.options.harnesses)}
            value={f.harness}
            help={x.options.harnesses.length > 1 ? '모델과 노력 수준은 고른 하네스의 목록입니다.' : undefined}
            onpick={(v) => (picked = v)}
          />
          {#if harness}
            <KV><KVRow label="제공자">{harness.provider_label}</KVRow></KV>
            <SelectField label="모델" name="model" options={pick(harness.models)} value={f.model} help={aboutOf(harness.models)} />
            <SelectField label="노력 수준" name="effort" options={pick(harness.efforts)} value={f.effort} />
            {#if harness.builtin_note !== ''}<Callout tone="warn">{harness.builtin_note}</Callout>{/if}
            {#if harness.cost_note !== ''}<Text size="sm" tone="muted" block>{harness.cost_note}</Text>{/if}
          {/if}
          <SelectField label="격리" name="isolation" options={isolations} value={f.isolation} help={aboutOf(x.options.isolations)} />
          {#if harness && !harness.own_isolation}<Callout tone="info">{harness.isolation_note}</Callout>{/if}
          <TextField
            label="메모리 상한(MiB)"
            help={`자기 샌드박스일 때 씁니다. ${x.options.memory_mib.min}~${x.options.memory_mib.max}. 만든 뒤에는 바꾸지 않습니다.`}
            type="number"
            name="memory_mib"
            min={x.options.memory_mib.min}
            max={x.options.memory_mib.max}
            value={f.memory_mib}
            required
            width="sm"
          />
        </Section>
      </Columns>

      <Section id="agent-intro" title="소개서" icon="list">
        {#snippet lead()}Lucia가 일을 맡길 사람을 고를 때 읽는 글입니다. 칸마다 600자까지 적습니다.{/snippet}
        <AgentIntroFields one_line={f.one_line} specialty={f.specialty} strengths={f.strengths} weaknesses={f.weaknesses} brief_hints={f.brief_hints} />
      </Section>

      <Section id="agent-character" title="캐릭터" icon="chat" hint={`${x.character_max_bytes}바이트까지`}>
        {#snippet lead()}말투·이름·관계만 적습니다. 비워 두면 중립 틀로 시작하고, 만든 뒤에도 고칠 수 있습니다.{/snippet}
        <Callout tone="info">‘{x.safety_heading}’ 절은 남겨 두세요. 판단, 정확성, 승인 규칙은 캐릭터로 바뀌지 않습니다.</Callout>
        <TextArea label="캐릭터(마크다운)" name="character" rows={18} spellcheck={false} mono value={f.character} />
      </Section>

      <Columns>
        <Section id="agent-permissions" title="권한과 자료 경계" icon="shield">
          <AgentPermissionFields options={x.options} harness={chosen} {tools} max_grade={f.max_grade} data_boundary={f.data_boundary} />
        </Section>
        <Section id="agent-limits" title="한도" icon="clock">
          <AgentLimitFields
            limits={x.options.limits}
            room_budget_usd={f.room_budget_usd}
            run_timeout_secs={f.run_timeout_secs}
            daily_budget_usd={dailyBudget}
          />
        </Section>
      </Columns>

      <Section id="agent-create" title="만들기" icon="plus">
        <Callout tone="info">{x.creating_note}</Callout>
        <Text size="sm" tone="muted" block>만들고 나면 세부 화면으로 가서 점검 결과를 확인합니다.</Text>
        <Cluster><Button type="submit" variant="primary" icon="plus">에이전트 만들기</Button></Cluster>
      </Section>
    </ActionForm>
  {/if}
</Page>
