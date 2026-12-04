<script lang="ts">
  import type { ExtraAgentsNew } from '../lib/types.gen';
  import { Callout, CheckField, FieldSet, SelectField, Text } from '../ui';

  // 권한 칸(만들기와 세부 화면이 함께 쓴다): 여는 도구(갈래마다 켠다), 최대 등급, 자료 경계.
  // 자료 경계의 선택지는 그 하네스가 정한다(Lucia와 같은 제공자면 "묻기"가 없다).
  let {
    options,
    harness,
    tools,
    max_grade,
    data_boundary,
  }: { options: ExtraAgentsNew['options']; harness: string; tools: string[]; max_grade: string; data_boundary: string } = $props();

  const h = $derived(options.harnesses.find((x) => x.value === harness) ?? options.harnesses[0]);
  const boundaries = $derived((h?.data_boundaries ?? []).map((b) => ({ value: b.value, label: b.label })));
  const aboutOf = (list: { label: string; about?: string }[]) =>
    list
      .filter((c) => (c.about ?? '') !== '')
      .map((c) => `${c.label}: ${c.about}`)
      .join(' ');
</script>

{#if h?.tools_note}
  <Callout tone={h.same_provider ? 'info' : 'warn'}>{h.tools_note}</Callout>
{/if}
<!-- 내장 도구를 하네스가 다르게 다룬다(Antigravity CLI: 웹 검색을 끌 수 없어 '웹 검색' 켜기에 뜻이 없다). -->
{#if h && h.builtin_note !== ''}
  <Text size="sm" tone="muted" block>{h.builtin_note}</Text>
{/if}
<FieldSet legend="여는 도구" help={options.tools_always}>
  {#each options.tools as t (t.value)}
    <CheckField name={`tool_${t.value}`} value="on" checked={tools.includes(t.value)} label={t.label} help={t.about} />
  {/each}
</FieldSet>
<SelectField
  label="최대 등급"
  name="max_grade"
  options={options.grades.map((g) => ({ value: g.value, label: g.label }))}
  value={max_grade}
  help={aboutOf(options.grades)}
/>
<SelectField label="자료 경계" name="data_boundary" options={boundaries} value={data_boundary} help={aboutOf(h?.data_boundaries ?? [])} />
{#if (h?.data_boundaries ?? []).length === 0}
  <Text size="sm" tone="muted" block>이 하네스에는 고를 자료 경계가 없습니다.</Text>
{/if}
