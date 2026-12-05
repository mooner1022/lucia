<script lang="ts">
  import { navigate } from '../lib/app.svelte';
  import { find, index } from '../lib/search';
  import type { PageData } from '../lib/types';
  import Icon from './Icon.svelte';

  // 찾기 창(결정 0083): 윗막대의 찾기 칸·아래 막대의 찾기·Ctrl+K·`/`로 연다. 이동만 한다.
  let { data }: { data: PageData } = $props();
  let dialog: HTMLDialogElement | undefined = $state();
  let input: HTMLInputElement | undefined = $state();
  let query = $state('');
  let active = $state(0);
  const hits = $derived(index(data));
  const results = $derived(find(hits, query));

  export function open() {
    query = '';
    active = 0;
    if (dialog && typeof dialog.showModal === 'function') dialog.showModal();
    queueMicrotask(() => input?.focus());
  }
  function close() {
    if (dialog?.open) dialog.close();
  }
  function go(href: string) {
    close();
    void navigate(href);
  }
  function key(event: KeyboardEvent) {
    // 찾기 칸(type=search)에서 Esc는 브라우저가 글을 지우는 데 먼저 써 버려 창이 닫히지 않는다: 바로 닫는다.
    if (event.key === 'Escape') {
      event.preventDefault();
      close();
    } else if (event.key === 'ArrowDown') {
      event.preventDefault();
      active = Math.min(active + 1, Math.max(results.length - 1, 0));
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      active = Math.max(active - 1, 0);
    } else if (event.key === 'Enter') {
      const hit = results[active];
      if (hit) {
        event.preventDefault();
        go(hit.href);
      }
    }
  }
  // 어디서나: Ctrl+K(맥은 Cmd+K), 글 칸 밖에서 `/`.
  function global(event: KeyboardEvent) {
    const typing = (event.target as Element | null)?.closest?.('input, textarea, select, [contenteditable="true"]');
    if ((event.key === 'k' || event.key === 'K') && (event.ctrlKey || event.metaKey)) {
      event.preventDefault();
      open();
    } else if (event.key === '/' && !typing && !event.ctrlKey && !event.metaKey && !event.altKey) {
      event.preventDefault();
      open();
    }
  }
  function backdrop(event: MouseEvent) {
    if (event.target === dialog) close();
  }
  $effect(() => {
    void query;
    active = 0;
  });
</script>

<svelte:window onkeydown={global} />

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
<dialog class="search" bind:this={dialog} aria-label="찾기" onclick={backdrop}>
  <div class="box">
    <div class="bar">
      <Icon name="search" />
      <input
        bind:this={input}
        bind:value={query}
        type="search"
        placeholder="화면·설정 찾기"
        aria-label="찾을 낱말"
        aria-controls="search-results"
        aria-activedescendant={results[active] ? `search-hit-${active}` : undefined}
        autocomplete="off"
        spellcheck="false"
        onkeydown={key}
      />
      <button type="button" class="close" aria-label="찾기 닫기" onclick={close}><Icon name="x" /></button>
    </div>
    {#if query.trim() === ''}
      <p class="hint">카테고리, 탭, 구역 이름으로 찾습니다. 예: 토큰, 예산, 2단계, 백업</p>
    {:else if results.length === 0}
      <p class="hint" role="status">맞는 것이 없습니다.</p>
    {/if}
    <ul id="search-results" role="listbox" aria-label="찾은 것">
      {#each results as hit, i (hit.href)}
        <li id="search-hit-{i}" role="option" aria-selected={i === active}>
          <a href={hit.href} onclick={close} tabindex="-1">
            <Icon name={hit.icon} />
            <span class="text">
              <span class="title">{hit.title}</span>
              <span class="place">{hit.place}</span>
            </span>
          </a>
        </li>
      {/each}
    </ul>
  </div>
</dialog>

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
  .search {
    width: min(36rem, calc(100vw - 2rem));
    max-width: none;
    margin: 10vh auto auto;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--r-md);
    background: var(--surface);
    color: var(--text);
    box-shadow: var(--shadow-2, var(--shadow-1));
  }
  .search::backdrop {
    background: var(--scrim);
  }
  .box {
    display: flex;
    flex-direction: column;
    gap: var(--s2);
    padding: var(--s3);
  }
  /* 이름을 .field로 두지 않는다: 폼 칸의 공통 꼴(field.css의 .field, 세로로 쌓기)과 겹친다. */
  .bar {
    display: flex;
    flex-direction: row;
    align-items: center;
    gap: var(--s2);
    padding: 0 var(--s2) 0 var(--s3);
    border: 1px solid var(--border-strong, var(--border));
    border-radius: var(--r-full);
    background: var(--surface-2);
  }
  .bar:focus-within {
    border-color: var(--accent);
  }
  input {
    flex: 1 1 auto;
    min-width: 0;
    min-height: 2.5rem;
    padding: 0;
    border: 0;
    background: transparent;
    color: inherit;
    font: inherit;
    appearance: none;
  }
  /* 브라우저가 찾기 칸에 붙이는 지우기 단추는 숨긴다(창의 닫기 단추와 Esc가 있다). */
  input::-webkit-search-cancel-button {
    appearance: none;
  }
  .close {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 2rem;
    height: 2rem;
    border: 0;
    border-radius: var(--r-full);
    background: transparent;
    color: var(--text-2);
    cursor: pointer;
  }
  .close:hover {
    background: var(--surface-3);
  }
  .hint {
    padding: var(--s1) var(--s2);
    color: var(--text-2);
    font-size: var(--fs-sm);
  }
  ul {
    display: flex;
    flex-direction: column;
    max-height: 60vh;
    overflow-y: auto;
  }
  a {
    display: flex;
    align-items: center;
    gap: var(--s3);
    padding: var(--s2) var(--s3);
    border-radius: var(--r-sm);
    color: inherit;
    text-decoration: none;
  }
  [aria-selected='true'] > a,
  a:hover {
    background: color-mix(in srgb, var(--accent) 10%, transparent);
  }
  a > :global(svg) {
    flex: none;
    color: var(--accent-text);
  }
  .text {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .title {
    font-weight: 600;
  }
  .place {
    color: var(--text-2);
    font-size: var(--fs-sm);
  }
  @media (forced-colors: active) {
    [aria-selected='true'] > a {
      outline: 2px solid Highlight;
    }
  }
</style>
