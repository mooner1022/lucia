<script module lang="ts">
  // 화면 안 건너뛰기(`#id`)가 타일을 가리키면 그 타일의 창을 연다. 타일마다 듣지 않고 문서에 한 번만 건다.
  const openers = new Map<string, () => void>();
  let wired = false;

  function idOf(hash: string): string {
    const raw = hash.replace(/^#/, '');
    try {
      return decodeURIComponent(raw);
    } catch {
      return raw;
    }
  }

  function wire() {
    if (wired || typeof window === 'undefined') return;
    wired = true;
    // 뒤로·앞으로 가기, 주소를 직접 고친 때.
    window.addEventListener('hashchange', () => openers.get(idOf(location.hash))?.());
    // 같은 조각을 다시 누르면 hashchange가 일어나지 않아 누르기도 듣는다(브라우저의 건너뛰기는 그대로 둔다).
    document.addEventListener('click', (event) => {
      const link = (event.target as Element | null)?.closest?.('a[href^="#"]');
      const href = link?.getAttribute('href');
      if (href) openers.get(idOf(href))?.();
    });
  }
</script>

<script lang="ts">
  import { onMount, type Snippet } from 'svelte';
  import type { Tone } from '../lib/types';
  import Icon from './Icon.svelte';

  // 판(Board)의 타일 하나: 요약(제목, 아래 한두 줄, 끝의 배지)만 보이고, 누르면 자세한 것(detail)이 창으로 열린다.
  // 제목은 `title`(글, 길면 줄인다) 또는 `heading`(마크업). children은 제목 아래 작은 글, `end`는 배지·수치.
  // 요약 안은 단추 하나라 링크·단추를 두지 않는다(그런 것은 detail에 둔다). detail이 없으면 누를 수 없는 타일이다.
  // `id`를 주면 화면 안 건너뛰기(`#id`)가 이 타일로 와서 창을 연다.
  let {
    id,
    title,
    heading,
    icon,
    tone = 'muted',
    wide = false,
    end,
    detail,
    children,
  }: {
    /** 화면 안 건너뛰기의 과녁. 화면 안에서 유일해야 한다. */
    id?: string;
    title?: string;
    heading?: Snippet;
    icon?: string;
    tone?: Tone;
    /** 창을 넓게(표가 든 자세히). */
    wide?: boolean;
    end?: Snippet;
    detail?: Snippet;
    children?: Snippet;
  } = $props();

  const uid = $props.id();
  let dialog: HTMLDialogElement | undefined = $state();

  function open() {
    if (!dialog || dialog.open) return;
    // 다른 타일의 창 안에서 건너뛰어 왔으면 그 창은 닫는다(창 위에 창을 쌓지 않는다).
    for (const other of document.querySelectorAll<HTMLDialogElement>('dialog[data-tile][open]')) {
      if (other !== dialog) other.close?.();
    }
    if (typeof dialog.showModal === 'function') dialog.showModal();
    else dialog.setAttribute('open', '');
  }

  function close() {
    if (!dialog) return;
    if (typeof dialog.close === 'function') dialog.close();
    else dialog.removeAttribute('open');
  }

  // 닫으면 주소의 조각을 지운다(같은 링크를 다시 눌러 열 수 있게, 새로 고쳐도 다시 열리지 않게).
  function closed() {
    if (id && idOf(location.hash) === id) history.replaceState(history.state, '', location.pathname + location.search);
  }

  function backdrop(event: MouseEvent) {
    if (event.target === dialog) close();
  }

  // 창 안의 폼을 보내면 창을 닫는다: 결과 안내(화면 위의 알림)와 바뀐 판이 창에 가려지지 않게.
  function sent(event: Event) {
    if (event.target instanceof HTMLFormElement) close();
  }

  $effect(() => {
    if (!id || !detail) return;
    const key = id;
    openers.set(key, open);
    return () => {
      if (openers.get(key) === open) openers.delete(key);
    };
  });

  onMount(() => {
    wire();
    if (id && detail && idOf(location.hash) === id) open();
  });
</script>

{#snippet face()}
  <span class="head">
    {#if icon}<span class="lead"><Icon name={icon} size="sm" /></span>{/if}
    {#if heading}<span class="title marked">{@render heading()}</span>{:else}<span class="title">{title}</span>{/if}
  </span>
  {#if children}<span class="meta">{@render children()}</span>{/if}
  {#if end}<span class="end">{@render end()}</span>{/if}
{/snippet}

<li {id} class="tile t-{tone}">
  {#if detail}
    <button type="button" class="face" aria-haspopup="dialog" onclick={open}>{@render face()}</button>
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
    <dialog bind:this={dialog} class:wide data-tile aria-labelledby="{uid}-title" onclick={backdrop} onsubmit={sent} onclose={closed}>
      <div class="box">
        <header>
          <h2 id="{uid}-title">{#if heading}{@render heading()}{:else}{title}{/if}</h2>
          <button type="button" class="x" aria-label="닫기" onclick={close}><Icon name="x" /></button>
        </header>
        <div class="body">{@render detail()}</div>
      </div>
    </dialog>
  {:else}
    <div class="face">{@render face()}</div>
  {/if}
</li>

<style>
  /* 타일: 흰 면에 옅은 실선. 결이 있으면 테두리에 그 결을 30% 섞는다(면은 그대로 희다: 글의 대비가 같다). */
  .tile {
    display: flex;
    scroll-margin-top: 6rem;
  }
  .face {
    display: flex;
    flex: 1 1 auto;
    flex-direction: column;
    gap: 0.2rem;
    width: 100%;
    padding: var(--s2) var(--s3);
    border: 1px solid var(--border);
    border-radius: var(--r-md);
    background: var(--surface);
    color: var(--text);
    text-align: start;
    transition:
      border-color 0.15s,
      background-color 0.15s;
  }
  button.face {
    cursor: pointer;
  }
  button.face:hover {
    border-color: var(--accent);
    background: var(--surface-2);
  }
  .t-ok > .face { border-color: color-mix(in srgb, var(--ok) 30%, var(--border)); }
  .t-info > .face { border-color: color-mix(in srgb, var(--info) 30%, var(--border)); }
  .t-warn > .face { border-color: color-mix(in srgb, var(--warn) 45%, var(--border)); }
  .t-bad > .face { border-color: color-mix(in srgb, var(--bad) 45%, var(--border)); }
  .head {
    display: flex;
    align-items: flex-start;
    gap: var(--s2);
  }
  .lead {
    display: inline-flex;
    flex: none;
    margin-top: 0.2em;
    color: var(--muted);
  }
  .t-ok .lead { color: var(--ok); }
  .t-info .lead { color: var(--info); }
  .t-warn .lead { color: var(--warn); }
  .t-bad .lead { color: var(--bad); }
  /* 제목은 두 줄까지(더 길면 줄인다. 다 읽으려면 눌러 연다). 마크업 제목은 줄이지 않고 흐르게 둔다. */
  .title {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow: hidden;
    font-weight: 600;
    line-height: 1.4;
  }
  .title.marked {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--s1) var(--s2);
    overflow: visible;
  }
  .meta {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow: hidden;
    color: var(--text-2);
    font-size: var(--fs-sm);
    line-height: 1.45;
  }
  .end {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--s1) var(--s2);
    margin-top: auto;
    padding-top: 0.15rem;
    color: var(--text-3);
    font-size: var(--fs-xs);
  }
  .meta:empty,
  .end:empty {
    display: none;
  }

  /* 줄 배치(Board rows): 테두리 없는 한 줄. 제목 · 아래 글 · 끝이 가로로 놓이고, 좁으면 세로로 돌아간다. */
  :global(.board-rows) > .tile > .face {
    flex-direction: row;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.1rem var(--s3);
    padding: var(--s2) var(--s2);
    border-color: transparent;
    border-radius: var(--r-sm);
    background: transparent;
  }
  :global(.board-rows) > .tile > button.face:hover {
    border-color: transparent;
    background: color-mix(in srgb, var(--accent) 7%, transparent);
  }
  :global(.board-rows) > .tile .head {
    flex: 0 1 auto;
    align-items: center;
    max-width: 100%;
  }
  :global(.board-rows) > .tile .lead {
    margin-top: 0;
  }
  :global(.board-rows) > .tile .title,
  :global(.board-rows) > .tile .meta {
    -webkit-line-clamp: 1;
    line-clamp: 1;
  }
  :global(.board-rows) > .tile .meta {
    flex: 1 1 12rem;
  }
  :global(.board-rows) > .tile .end {
    flex: none;
    max-width: 100%;
    margin-top: 0;
    margin-inline-start: auto;
    padding-top: 0;
  }

  /* 자세히 창: Confirm과 같은 둥근 창. 긴 내용은 창 안에서 넘긴다. */
  dialog {
    width: min(44rem, calc(100vw - 2rem));
    max-height: calc(100dvh - 2rem);
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--r-lg);
    background: var(--surface);
    color: var(--text);
    box-shadow: var(--shadow-2);
    overflow: auto;
  }
  dialog.wide {
    width: min(64rem, calc(100vw - 2rem));
  }
  dialog::backdrop {
    background: var(--scrim);
  }
  .box {
    display: flex;
    flex-direction: column;
    gap: var(--s3);
    padding: var(--s4) var(--s5) var(--s5);
  }
  header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--s3);
  }
  h2 {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--s1) var(--s2);
    padding-top: 0.2rem;
    font-size: var(--fs-lg);
    overflow-wrap: anywhere;
  }
  .x {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    width: 2rem;
    height: 2rem;
    border: 0;
    border-radius: var(--r-full);
    background: transparent;
    color: var(--text-2);
    cursor: pointer;
  }
  .x:hover {
    background: var(--surface-3);
  }
  .body {
    display: flex;
    flex-direction: column;
    gap: var(--s3);
  }
  @media (max-width: 40rem) {
    .box {
      padding: var(--s4);
    }
  }
  @media (pointer: coarse) {
    .x {
      width: 2.75rem;
      height: 2.75rem;
    }
  }
</style>
