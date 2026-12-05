<script lang="ts">
  import type { Snippet } from 'svelte';

  import { siteName } from '../lib/app.svelte';
  import { objectLabel, stripTabs } from '../lib/nav';
  import { useScope } from '../lib/scope';
  import Icon from './Icon.svelte';
  import Tabs from './Tabs.svelte';

  // 화면 하나의 틀: 제목(h1), 한 줄 설명, 오른쪽 단추, 보조 탭, 그리고 구역들.
  // desc는 글, 마크업이 필요하면 `lead`를 쓴다. 하위 화면이면 `back`에 돌아갈 화면을 준다(제목 위의 링크).
  // 브라우저 탭의 제목은 title을 따른다. 같은 제목을 나눠 쓰는 화면(설정의 탭들)은 `docTitle`로 가른다.
  let {
    title,
    docTitle,
    desc,
    lead,
    back,
    actions,
    tabs,
    children,
  }: {
    title: string;
    docTitle?: string;
    desc?: string;
    lead?: Snippet;
    back?: { href: string; label: string };
    actions?: Snippet;
    tabs?: Snippet;
    children?: Snippet;
  } = $props();

  // 카테고리의 탭으로 그릴 때(결정 0083): 제목은 "카테고리 › 화면"이다(개요는 카테고리 이름 그대로). 앞의 카테고리 이름은 그
  // 카테고리의 첫 화면으로 가는 링크다. 카테고리 안의 화면은 넓은 화면에서는 사이드바가 보이고, 사이드바가 없는 좁은 화면에서는
  // 제목 아래의 화면 줄(Tabs의 줄 꼴)이 대신한다. 카테고리의 첫 화면에는 지금 상태 한 줄을 곁들인다. 화면 자신의 제목은 쓰지
  // 않는다(탭 이름이 말한다). 다른 화면에서 빌려 온 구역(embedded)이면 머리 없이 구역만 그린다.
  const scope = useScope();
  const frame = scope?.frame;
  const mode = scope?.mode;
  const object = frame?.tab.object ?? null;
  /** 화면 줄의 임자: 카테고리(대상의 탭이면 그 대상). */
  const owner = $derived(frame ? (object ? objectLabel(object, frame.data) : frame.category.label) : title);
  const heading = $derived(frame ? (frame.tab.overview ? frame.category.label : frame.tab.label) : title);
  const status = $derived(
    frame && frame.category.tabs[0]?.key === frame.tab.key
      ? frame.data.categories.find((c) => c.key === frame.category.key)?.status
      : undefined,
  );
  const tabItems = $derived(
    frame
      ? stripTabs(frame.category, frame.tab).map((t) => {
          const count = frame.data.notices.filter((n) => n.category === frame.category.key && n.tab === t.key).length;
          return { href: t.path, label: t.label, current: t.key === frame.tab.key, count: count > 0 ? count : undefined };
        })
      : [],
  );

  $effect(() => {
    if (mode === 'embedded') return;
    if (frame) {
      document.title = frame.tab.overview ? `${owner} · ${siteName()}` : `${frame.tab.label} · ${owner} · ${siteName()}`;
      return;
    }
    document.title = `${docTitle ?? title} · ${siteName()}`;
  });
</script>

{#if mode === 'embedded'}
  {@render children?.()}
{:else if frame}
<div class="page">
  <div class="head">
  <header>
    <div class="text">
      {#if !frame.tab.overview}
        <nav class="crumbs" aria-label="위치">
          <a href={frame.category.path}>{frame.category.label}</a><span class="sep" aria-hidden="true">›</span>
          {#if object}<span>{owner}</span><span class="sep" aria-hidden="true">›</span>{/if}
        </nav>
      {/if}
      <h1>{heading}</h1>
      {#if status}<p>{status}</p>{/if}
    </div>
    {#if actions}<div class="actions">{@render actions()}</div>{/if}
  </header>
  <div class="rule" aria-hidden="true"></div>
  </div>
  <div class="strip"><Tabs variant="line" label="{owner}의 화면" items={tabItems} /></div>
  {#if frame.tab.path === frame.data.path}
    {#if lead}<p class="lede">{@render lead()}</p>{:else if desc}<p class="lede">{desc}</p>{/if}
  {/if}
  {#if tabs}{@render tabs()}{/if}
  {@render scope?.before?.()}
  {@render children?.()}
  {@render scope?.after?.()}
</div>
{:else}

<div class="page">
  <div class="head">
  <header>
    <div class="text">
      {#if back}<a class="back" href={back.href}><Icon name="arrow-left" size="sm" /><span>{back.label}</span></a>{/if}
      <h1>{title}</h1>
      {#if lead}<p>{@render lead()}</p>{:else if desc}<p>{desc}</p>{/if}
    </div>
    {#if actions}<div class="actions">{@render actions()}</div>{/if}
  </header>
  <div class="rule" aria-hidden="true"></div>
  </div>
  {#if tabs}{@render tabs()}{/if}
  {@render children?.()}
</div>
{/if}

<style>
  .page {
    display: flex;
    flex-direction: column;
    gap: var(--s4);
  }
  .head {
    display: flex;
    flex-direction: column;
    gap: var(--s2);
  }
  /* 화면의 동작 단추는 제목 옆 오른쪽에 놓인다(뒤로 가기 줄이 아니라 제목 덩어리의 가운데에 맞춘다). */
  header {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--s3) var(--s5);
  }
  /* 제목과 한 줄 설명은 같은 줄에 놓인다(자리가 모자라면 설명이 아래로 내려간다). 뒤로 가기는 그 위의 한 줄이다. */
  .text {
    display: flex;
    flex: 1 1 18rem;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 0 var(--s3);
  }
  .text > .back {
    flex: 0 0 100%;
  }
  .text > p {
    flex: 1 1 16rem;
  }
  /* 제목 앞의 자리 표시("카테고리 ›"): 제목과 같은 줄, 같은 글꼴에 한 단 옅게. */
  .crumbs {
    display: inline-flex;
    align-items: baseline;
    gap: var(--s2);
    color: var(--text-2);
    font-family: var(--font-display);
    font-size: var(--fs-2xl);
    letter-spacing: 0;
  }
  .crumbs a {
    color: inherit;
    text-decoration: none;
  }
  .crumbs a:hover {
    color: var(--accent-text);
    text-decoration: underline;
    text-underline-offset: 0.15em;
  }
  .sep {
    color: var(--text-3);
  }
  /* 화면 줄: 사이드바가 없는 너비에서만 보인다(넓은 화면은 사이드바가 카테고리 안의 화면을 보인다). */
  .strip {
    display: flex;
    max-width: 100%;
    margin-block: calc(-1 * var(--s2));
  }
  @media (min-width: 64rem) {
    .strip {
      display: none;
    }
  }
  /* 탭 화면의 한 줄 설명(그 화면의 대표 탭에서만). */
  .lede {
    margin-top: calc(-1 * var(--s2));
    color: var(--text-2);
    font-size: var(--fs-sm);
  }
  .back {
    display: inline-flex;
    align-items: center;
    gap: 0.3rem;
    width: fit-content;
    max-width: 100%;
    min-height: 1.75rem;
    color: var(--text-2);
    font-size: var(--fs-sm);
    font-weight: 600;
    text-decoration: none;
  }
  .back:hover {
    color: var(--accent-text);
  }
  /* 화면 제목만 제목 글꼴(명조)로 쓴다. */
  h1 {
    font-family: var(--font-display);
    font-size: var(--fs-2xl);
    font-weight: 700;
    letter-spacing: 0;
  }
  p {
    color: var(--text-2);
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--s2);
  }
  /* 제목 아래의 맺음 줄: 꽃 한 송이에서 금선이 흘러 옅어진다. */
  .rule {
    display: flex;
    align-items: center;
    gap: var(--s2);
  }
  .rule::before {
    content: '';
    flex: none;
    width: 1rem;
    height: 1rem;
    background: var(--accent);
    -webkit-mask: url('./motif/blossom.svg') center / contain no-repeat;
    mask: url('./motif/blossom.svg') center / contain no-repeat;
  }
  .rule::after {
    content: '';
    flex: 1 1 auto;
    height: 1px;
    background: linear-gradient(90deg, var(--gold), transparent 80%);
  }
  @media (max-width: 40rem) {
    .page {
      gap: var(--s4);
    }
    h1 {
      font-size: var(--fs-xl);
    }
    /* 좁은 화면: 동작 단추를 제목·설명·맺음 줄 다음으로 내려 오른쪽에 붙인다(설명과 맺음 줄 사이에 끼지 않게).
       header의 칸을 풀어 .head가 직접 차례를 정한다. */
    header {
      display: contents;
    }
    /* 세로로 쌓일 때는 칸의 바닥 너비(18rem)가 높이로 읽히지 않게 푼다. */
    .text {
      flex: none;
      order: 1;
      flex-direction: column;
      gap: var(--s1);
    }
    .text > .back,
    .text > p {
      flex: none;
    }
    /* 세로로 쌓이면 자리 표시는 제목 위의 작은 한 줄이다. */
    .crumbs {
      align-items: center;
      font-family: var(--font);
      font-size: var(--fs-sm);
      font-weight: 600;
    }
    /* 누를 자리(24px)를 채운다. */
    .crumbs a {
      display: inline-flex;
      align-items: center;
      min-width: 1.75rem;
      min-height: 1.75rem;
    }
    .rule {
      order: 2;
    }
    .actions {
      order: 3;
      justify-content: flex-end;
    }
  }
  @media (forced-colors: active) {
    .rule::before {
      display: none;
    }
    .rule::after {
      background: CanvasText;
    }
  }
</style>
