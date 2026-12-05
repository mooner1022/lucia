<script lang="ts">
  import type { Component } from 'svelte';
  import type { Here } from '../lib/nav';
  import type { PageData, PageKey } from '../lib/types';
  import { Scope } from '../ui';

  // 카테고리의 탭 하나(결정 0083): 탭의 화면(main)을 그 탭의 구역만 보이게 그리고, 다른 화면에서 빌려 온 구역(embedded)을
  // 그 뒤에 잇는다. 어느 화면을 그릴지는 index.ts가 정해 넘긴다.
  let {
    data,
    here,
    main,
    parts,
  }: {
    data: PageData;
    here: Here;
    main: Component<{ data: PageData<any> }>;
    parts: {
      page: PageKey;
      component: Component<{ data: PageData<any> }>;
      data: PageData;
      sections: string[];
      first: boolean;
    }[];
  } = $props();

  // svelte-ignore state_referenced_locally
  const sections = here.view.sections ? new Set(here.view.sections) : null;
  const Main = $derived(main);
</script>

{#snippet borrowed(first: boolean)}
  {#each parts.filter((p) => p.first === first) as part (part.page)}
    {@const Part = part.component}
    <Scope scope={{ mode: 'embedded', sections: new Set(part.sections) }}>
      <Part data={part.data} />
    </Scope>
  {/each}
{/snippet}

{#snippet before()}{@render borrowed(true)}{/snippet}
{#snippet after()}{@render borrowed(false)}{/snippet}

<Scope
  scope={{
    mode: 'main',
    sections,
    frame: { data, category: here.category, tab: here.tab },
    before: parts.some((p) => p.first) ? before : undefined,
    after: parts.some((p) => !p.first) ? after : undefined,
  }}
>
  <Main {data} />
</Scope>
