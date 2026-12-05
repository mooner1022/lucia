<script lang="ts">
  import { tree } from '../lib/nav';
  import type { PageData } from '../lib/types';
  import Icon from './Icon.svelte';

  // 카테고리 지도(결정 0083): 카테고리마다 이름과 그 안의 화면 이름을 모두 적는다(무엇이 어디에 있는지 한 번에 보인다).
  // 홈의 격자와 좁은 화면의 "전체" 메뉴가 쓴다. 이름은 그 카테고리의 첫 화면으로, 화면 이름은 그 화면으로 간다.
  // 개요는 따로 적지 않는다(이름이 개요로 간다). 확인할 것이 있으면 이름 옆에 수를 적는다(글과 결은 데몬이 정한다).
  // compact: 휴대폰 너비에서는 화면 이름을 접고 이름만 두 칸으로 놓는다(홈. 화면 이름은 "전체" 메뉴에 있다).
  let { data, label, compact = false }: { data: PageData; label: string; compact?: boolean } = $props();
  const at = $derived(data.nav);
</script>

<nav aria-label={label}>
  <ul class="map" class:compact>
    {#each data.categories as c (c.key)}
      {@const def = data.consts.categories.find((d) => d.key === c.key)}
      <li class="block">
        <a class="head" href={c.path} aria-current={at?.category === c.key ? 'true' : undefined}>
          <span class="icon"><Icon name={c.icon} /></span>
          <span class="name">{c.label}</span>
          {#if c.attention > 0}
            <span class="count t-{c.tone}">{c.attention}<span class="sr-only">건 확인할 것</span></span>
          {/if}
        </a>
        {#if def}
          <ul class="pages">
            {#each tree(def, data) as group (group.label)}
              {#each group.tabs.filter((t) => !t.overview) as t (t.key)}
                <li>
                  <a href={t.path} aria-current={at?.category === c.key && at.tab === t.key ? 'page' : undefined}>{t.label}</a>
                </li>
              {/each}
            {/each}
          </ul>
        {/if}
      </li>
    {/each}
  </ul>
</nav>

<style>
  /* 목록 기본 꼴(점·들여쓰기·줄 사이 여백)을 지운다. */
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  ul > li {
    margin: 0;
  }
  .map {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(100%, 14rem), 1fr));
    gap: var(--s3);
  }
  .block {
    display: flex;
    flex-direction: column;
    gap: var(--s2);
    padding: var(--s3) var(--s4);
    border: 1px solid var(--border);
    border-radius: var(--r-md);
    background: var(--surface);
  }
  .head {
    display: flex;
    align-items: center;
    gap: var(--s3);
    color: var(--text);
    text-decoration: none;
  }
  .icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    width: 2rem;
    height: 2rem;
    border-radius: var(--r-full);
    background: color-mix(in srgb, var(--accent) 12%, transparent);
    color: var(--accent-text);
  }
  .name {
    flex: 1 1 auto;
    min-width: 0;
    font-family: var(--font-display);
    font-size: var(--fs-lg);
    font-weight: 700;
    line-height: 1.3;
  }
  .head:hover .name,
  .head[aria-current] .name {
    color: var(--accent-text);
  }
  .count {
    flex: none;
    min-width: 1.5rem;
    padding: 0 0.45rem;
    border-radius: var(--r-full);
    background: var(--info-soft);
    color: var(--info);
    font-size: var(--fs-xs);
    font-weight: 700;
    text-align: center;
  }
  .count.t-warn { background: var(--warn-soft); color: var(--warn); }
  .count.t-bad { background: var(--bad-soft); color: var(--bad); }
  .pages {
    display: flex;
    flex-wrap: wrap;
    gap: 0 var(--s3);
    font-size: var(--fs-sm);
  }
  .pages a {
    display: inline-flex;
    align-items: center;
    min-height: 1.75rem;
    color: var(--text-2);
    text-decoration: none;
  }
  .pages a:hover {
    color: var(--accent-text);
    text-decoration: underline;
    text-underline-offset: 0.2em;
  }
  .pages a[aria-current='page'] {
    color: var(--accent-text);
    font-weight: 700;
  }
  @media (pointer: coarse) {
    .pages {
      gap: 0 var(--s4);
    }
    .pages a {
      min-height: 2.5rem;
    }
  }
  /* 휴대폰의 홈: 이름만 두 칸으로(여덟 칸이 화면 하나를 넘기지 않게). */
  @media (max-width: 40rem) {
    .map.compact {
      grid-template-columns: repeat(2, minmax(0, 1fr));
      gap: var(--s2);
    }
    .compact .block {
      padding: var(--s3);
    }
    .compact .head {
      gap: var(--s2);
      min-height: 2.25rem;
    }
    .compact .icon {
      width: 1.75rem;
      height: 1.75rem;
    }
    .compact .name {
      font-size: var(--fs-body);
    }
    .compact .pages {
      display: none;
    }
  }
  @media (forced-colors: active) {
    .head[aria-current],
    .pages a[aria-current='page'] {
      text-decoration: underline;
    }
  }
</style>
