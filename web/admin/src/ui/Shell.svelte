<script lang="ts">
  import type { Snippet } from 'svelte';
  import { app } from '../lib/app.svelte';
  import { tree } from '../lib/nav';
  import { THEME_ICON, THEME_LABEL, cycleTheme, theme } from '../lib/theme.svelte';
  import type { PageData } from '../lib/types';
  import ActionForm from './ActionForm.svelte';
  import Button from './Button.svelte';
  import CategoryMap from './CategoryMap.svelte';
  import Icon from './Icon.svelte';
  import ModeChip from './ModeChip.svelte';
  import Petals from './Petals.svelte';
  import SearchDialog from './SearchDialog.svelte';
  import { TONE_ICON as toneIcon } from './tone';

  // 로그인한 화면의 틀(결정 0083): 건너뛰기 링크, 사이드바(넓은 화면: 전체 상태, 홈 + 카테고리 여덟 개, 지금 카테고리는
  // 펼쳐서 그 안의 화면), 윗막대(찾기·권한 모드), 좁은 화면의 아래 막대(홈 · 확인할 것 · 찾기 · 전체)와 전체 메뉴(카테고리 지도),
  // 처리 결과 안내, 본문. 메뉴는 한 곳에만 둔다: 넓은 화면은 사이드바, 좁은 화면은 전체 메뉴와 제목 아래의 화면 줄(Page).
  // `wide`는 본문을 가득 쓰는 화면(화면 넘겨받기).
  // 모습(결정 0062): 사이드바는 치마(위는 흰 옷감, 아래는 푸른 번짐과 흰 꽃), 지금 화면은 쪽빛 띠,
  // 본문 위쪽은 하늘 번짐과 흩날리는 꽃잎(Petals), 좁은 화면의 위 막대는 쪽빛 띠다. 장식은 글·조작 뒤에 그려지고 누를 수 없다.
  let { data, wide = false, children }: { data: PageData; wide?: boolean; children?: Snippet } = $props();

  const home = $derived(data.page === 'overview');
  const current = $derived(data.nav?.category ?? null);
  const attention = $derived(data.notices.length);
  const defs = $derived(data.consts.categories);
  /** 탭마다 확인할 것 수(펼친 카테고리의 화면 옆에 적는다). */
  const tabCount = (category: string, tab: string) => data.notices.filter((n) => n.category === category && n.tab === tab).length;
  let menu: HTMLDialogElement | undefined = $state();
  let search: SearchDialog | undefined = $state();

  function openMenu() {
    if (menu && typeof menu.showModal === 'function') menu.showModal();
  }
  function closeMenu() {
    if (menu?.open) menu.close();
  }
  function menuClick(event: MouseEvent) {
    const target = event.target as Element;
    if (target === menu || target.closest('a')) closeMenu();
  }
  function openSearch() {
    closeMenu();
    search?.open();
  }
</script>

{#snippet brand()}
  <a class="brand" href="/">
    <span class="mark"><Icon name="blossom" /></span>
    <span class="name">{data.name} <span class="sub">관리</span></span>
  </a>
{/snippet}

{#snippet state()}
  <a class="state {data.overall.tone}" href={attention > 0 ? '/#attention' : '/'} title="홈에서 자세히 봅니다">
    <Icon name={toneIcon[data.overall.tone]} />
    <span>전체 상태: {data.overall.label}{attention > 0 ? ` · ${attention}건` : ''}</span>
  </a>
{/snippet}

{#snippet links()}
  <div class="nav">
    <div class="group">
      <a class="link" href="/" aria-current={home ? 'page' : undefined}>
        <Icon name="home" />
        <span>홈</span>
      </a>
    </div>
    <ul class="group">
      {#each data.categories as c (c.key)}
        {@const def = defs.find((d) => d.key === c.key)}
        {@const open = c.key === current}
        <li>
          <a class="link" href={c.path} aria-current={open ? 'true' : undefined}>
            <Icon name={c.icon} />
            <span>{c.label}</span>
            {#if c.attention > 0}
              <span class="count t-{c.tone}" title="확인할 것">{c.attention}<span class="sr-only">건 확인할 것</span></span>
            {/if}
          </a>
          {#if open && def}
            <ul class="pages" aria-label="{c.label}의 화면">
              {#each tree(def, data) as group (group.label)}
                {#if group.label}<li class="pages-cap">{group.label}</li>{/if}
                {#each group.tabs as t (t.key)}
                  {@const n = tabCount(c.key, t.key)}
                  <li>
                    <a class="page" href={t.path} aria-current={data.nav?.tab === t.key ? 'page' : undefined}>
                      <span>{t.label}</span>
                      {#if n > 0}<span class="count plain">{n}<span class="sr-only">건 확인할 것</span></span>{/if}
                    </a>
                  </li>
                {/each}
              {/each}
            </ul>
          {/if}
        </li>
      {/each}
    </ul>
  </div>
{/snippet}

{#snippet foot()}
  <div class="foot">
    <Button variant="ghost" size="sm" icon={THEME_ICON[theme.value]} onclick={cycleTheme}>화면: {THEME_LABEL[theme.value]}</Button>
    <ActionForm action="/logout" inline track={false}>
      <Button type="submit" variant="ghost" size="sm" icon="logout">로그아웃</Button>
    </ActionForm>
  </div>
{/snippet}

<a class="skip" href="#main">본문으로 건너뛰기</a>
{#if app.loading}<div class="progress" role="progressbar" aria-label="불러오는 중"></div>{/if}
<div class="shell">
  <aside class="side">
    <div class="side-scroll">
      {@render brand()}
      {@render state()}
      <nav aria-label="주 메뉴">{@render links()}</nav>
      {@render foot()}
    </div>
  </aside>
  <div class="column">
    <Petals />
    <header class="top">
      <span class="top-brand">{@render brand()}</span>
      <button type="button" class="find" aria-haspopup="dialog" onclick={openSearch}>
        <Icon name="search" />
        <span class="find-text">화면·설정 찾기</span>
        <kbd>Ctrl K</kbd>
      </button>
      <span class="spacer"></span>
      <ModeChip {data} />
    </header>
    <main id="main" tabindex="-1" class:wide>
      {#if app.flash}
        <div class="flash {app.flash.tone}" role={app.flash.tone === 'bad' ? 'alert' : 'status'}>
          <Icon name={toneIcon[app.flash.tone]} />
          <p>{app.flash.text}</p>
          <button type="button" class="close" aria-label="안내 닫기" onclick={() => (app.flash = null)}><Icon name="x" /></button>
        </div>
      {/if}
      {@render children?.()}
      <div class="footer">
        <span class="bud" aria-hidden="true"></span>
        <p class="motto">구름처럼, 조용히 흐르고 달빛처럼, 은은히 비추며…</p>
        <p>{data.name} · 관리 페이지</p>
      </div>
    </main>
  </div>
</div>
<nav class="bottom" aria-label="빠른 메뉴">
  <a href="/" aria-current={home ? 'page' : undefined}><Icon name="home" size="lg" /><span>홈</span></a>
  <a href="/#attention">
    <Icon name="bell" size="lg" />
    <span>확인할 것</span>
    {#if attention > 0}<span class="pip" aria-hidden="true"></span><span class="sr-only">({attention}건)</span>{/if}
  </a>
  <button type="button" aria-haspopup="dialog" onclick={openSearch}><Icon name="search" size="lg" /><span>찾기</span></button>
  <button type="button" aria-haspopup="dialog" onclick={openMenu}><Icon name="menu" size="lg" /><span>전체</span></button>
</nav>
<!-- 전체 메뉴: 카테고리마다 그 안의 화면까지 모두 보인다(좁은 화면의 아래 막대 "전체". 넓은 화면은 사이드바와 홈의 격자가 대신한다). -->
<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
<dialog class="drawer" bind:this={menu} aria-label="전체 메뉴" onclick={menuClick}>
  <div class="drawer-box">
    <div class="drawer-head">
      {@render brand()}
      <span class="drawer-close"><Button variant="ghost" size="sm" icon="x" onclick={closeMenu}>닫기</Button></span>
    </div>
    {@render state()}
    <CategoryMap {data} label="전체 메뉴(카테고리와 화면)" />
    {@render foot()}
  </div>
</dialog>
<SearchDialog bind:this={search} {data} />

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
  .skip {
    position: absolute;
    inset-inline-start: var(--s3);
    top: -4rem;
    z-index: 100;
    padding: var(--s2) var(--s4);
    border-radius: var(--r-full);
    background: var(--accent);
    color: var(--on-accent);
    font-weight: 600;
  }
  .skip:focus {
    top: var(--s3);
  }
  .progress {
    position: fixed;
    inset: 0 0 auto 0;
    z-index: 90;
    height: 3px;
    background: linear-gradient(90deg, transparent, var(--accent), var(--band-line), transparent);
    background-size: 40% 100%;
    background-repeat: no-repeat;
    animation: slide 1s linear infinite;
  }
  @keyframes slide {
    from { background-position: -40% 0; }
    to { background-position: 140% 0; }
  }
  .shell {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    min-height: 100dvh;
  }
  .side {
    display: none;
  }
  /* 본문 쪽: 위에서부터 하늘빛이 번지고 오른쪽 위에 빛이 걸린다. 그 위로 꽃잎이 흩날린다(Petals). */
  .column {
    position: relative;
    display: flex;
    flex-direction: column;
    overflow: clip;
    background:
      radial-gradient(34rem 18rem at 92% -4rem, var(--glow), transparent 72%),
      linear-gradient(180deg, var(--sky), var(--bg) 22rem);
    background-repeat: no-repeat;
  }
  /* 좁은 화면의 위 막대: 쪽빛 띠와 금선. */
  .top {
    position: sticky;
    top: 0;
    z-index: 30;
    display: flex;
    align-items: center;
    gap: var(--s3);
    padding: var(--s2) var(--s4);
    padding-top: max(var(--s2), env(safe-area-inset-top));
    border-bottom: 1px solid var(--band-line);
    background: linear-gradient(120deg, var(--band), var(--band-2));
    box-shadow: var(--shadow-band);
  }
  /* 띠 위에 놓인 것의 초점 고리는 금선 색이다(--focus는 쪽빛 위에서 보이지 않는다). */
  .top .brand,
  .top :global(.btn) {
    outline-color: var(--band-line);
  }
  .top .brand {
    color: var(--on-band);
  }
  .top .sub {
    color: var(--on-band-2);
  }
  .top .mark {
    box-shadow: inset 0 0 0 1px var(--band-line);
  }
  .spacer {
    flex: 1 1 auto;
  }
  .top-brand {
    display: contents;
  }
  /* 찾기 칸: 누르면 찾기 창이 열린다. 좁은 화면의 띠 위에서는 둥근 단추 하나로 준다. */
  .find {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: var(--s2);
    min-height: 2.25rem;
    padding: 0 var(--s3);
    border: 1px solid var(--border);
    border-radius: var(--r-full);
    background: var(--surface);
    color: var(--text-2);
    font: inherit;
    font-size: var(--fs-sm);
    cursor: pointer;
  }
  .find:hover {
    border-color: var(--accent);
    color: var(--text);
  }
  .find-text,
  kbd {
    display: none;
  }
  kbd {
    padding: 0 0.35rem;
    border: 1px solid var(--border);
    border-radius: var(--r-sm);
    color: var(--text-3);
    font-family: var(--mono);
    font-size: var(--fs-xs);
  }
  main {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: var(--s4);
    width: 100%;
    max-width: var(--content-w);
    margin-inline: auto;
    padding: var(--s5) var(--s4) calc(var(--bottomnav-h) + var(--s6) + env(safe-area-inset-bottom));
    outline: none;
  }
  main.wide {
    max-width: none;
  }
  .brand {
    display: inline-flex;
    align-items: center;
    gap: var(--s3);
    min-width: 0;
    color: var(--text);
    text-decoration: none;
  }
  /* 이름은 사용자가 정한다(결정 0064, 24자까지). 좁은 자리에서는 줄을 바꾸고, 끊을 곳 없는 긴 이름은 어디서든 끊는다. */
  .name {
    min-width: 0;
    overflow-wrap: anywhere;
    font-family: var(--font-display);
    font-size: var(--fs-xl);
    font-weight: 700;
    line-height: 1.2;
    letter-spacing: 0.01em;
  }
  /* 이름 표식: 쪽빛 바탕의 흰 꽃. 어두운 판에서도 같은 색이다(시험이 이 규칙의 그라데이션과 글 색의 대비를 본다). */
  .mark {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    width: 2.25rem;
    height: 2.25rem;
    border-radius: var(--r-full);
    background: linear-gradient(135deg, #2f3f96, #4a60c0);
    color: #fff;
    box-shadow: var(--shadow-band);
  }
  .mark > :global(svg) {
    width: 1.3rem;
    height: 1.3rem;
  }
  .sub {
    margin-inline-start: 0.15em;
    color: var(--text-3);
    font-family: var(--font);
    font-size: var(--fs-sm);
    font-weight: 600;
    letter-spacing: 0;
  }
  .state {
    display: flex;
    align-items: center;
    gap: var(--s2);
    padding: var(--s2) var(--s3);
    border-radius: var(--r-md);
    background: var(--ok-soft);
    color: var(--ok);
    font-size: var(--fs-sm);
    font-weight: 600;
    text-decoration: none;
  }
  .state.warn { background: var(--warn-soft); color: var(--warn); }
  .state.bad { background: var(--bad-soft); color: var(--bad); }
  .nav {
    display: flex;
    flex-direction: column;
    gap: var(--s3);
  }
  .group {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .group-title {
    padding: 0 var(--s4) var(--s1);
    color: var(--text-2);
    font-size: var(--fs-xs);
    font-weight: 600;
    letter-spacing: 0.04em;
  }
  .link {
    position: relative;
    display: flex;
    align-items: center;
    gap: var(--s3);
    min-height: 2.125rem;
    padding: 0.2rem var(--s4);
    border-radius: var(--r-full);
    color: var(--text-2);
    font-weight: 550;
    text-decoration: none;
    transition: background-color 0.15s;
  }
  .link:hover {
    background: color-mix(in srgb, var(--accent) 10%, transparent);
    color: var(--text);
  }
  /* 지금 자리(홈이나 지금 카테고리): 쪽빛 띠. 안쪽에 금선을 한 줄 두른다. 카테고리 안의 화면은 그 아래에 펼친다. */
  .link[aria-current] {
    background: linear-gradient(120deg, var(--band), var(--band-2));
    color: var(--on-band);
    font-weight: 650;
    box-shadow: var(--shadow-band);
  }
  .link[aria-current]::after {
    content: '';
    position: absolute;
    inset: 3px;
    border: 1px solid var(--band-line);
    border-radius: inherit;
    opacity: 0.55;
    pointer-events: none;
  }
  .link[aria-current] > :global(svg) {
    color: var(--band-line);
  }
  .link > span:first-of-type {
    flex: 1 1 auto;
  }
  .count {
    padding: 0 0.45rem;
    border-radius: var(--r-full);
    background: var(--info-soft);
    color: var(--info);
    font-size: var(--fs-xs);
    font-weight: 700;
  }
  .count.t-warn { background: var(--warn-soft); color: var(--warn); }
  .count.t-bad { background: var(--bad-soft); color: var(--bad); }
  /* 펼친 카테고리 안의 화면: 띠 없이 글만 쓴다(띠는 카테고리 하나에만). 왼쪽의 가는 선이 카테고리에 딸린 것임을 알리고,
     지금 화면은 쪽빛 글과 그 선 위의 짧은 쪽빛 토막으로 표시한다. */
  .pages {
    display: flex;
    flex-direction: column;
    gap: 1px;
    margin: var(--s1) 0 var(--s2) calc(var(--s4) + 0.5rem);
    padding-inline-start: var(--s2);
    border-inline-start: 1px solid var(--border);
  }
  .page {
    position: relative;
    display: flex;
    align-items: center;
    gap: var(--s2);
    min-height: 1.875rem;
    padding: 0.15rem var(--s3);
    border-radius: var(--r-sm);
    color: var(--text-2);
    font-size: var(--fs-sm);
    font-weight: 500;
    text-decoration: none;
    transition: background-color 0.15s;
  }
  .page:hover {
    background: color-mix(in srgb, var(--accent) 10%, transparent);
    color: var(--text);
  }
  .page[aria-current='page'] {
    background: color-mix(in srgb, var(--accent) 10%, transparent);
    color: var(--accent-text);
    font-weight: 700;
  }
  .page[aria-current='page']::before {
    content: '';
    position: absolute;
    inset-block: 0.3rem;
    inset-inline-start: calc(var(--s2) * -1 - 1.5px);
    width: 2px;
    border-radius: 1px;
    background: var(--accent);
  }
  .page > span:first-child {
    flex: 1 1 auto;
    min-width: 0;
  }
  /* 대상(Lucia)의 화면 묶음 앞에 붙는 이름. */
  .pages-cap {
    padding: var(--s2) var(--s3) 0.1rem;
    color: var(--text-2);
    font-size: var(--fs-xs);
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .count.plain {
    background: var(--surface-3);
    color: var(--text-2);
  }
  .foot {
    display: flex;
    flex-wrap: wrap;
    gap: var(--s1);
    margin-top: auto;
    padding-top: var(--s3);
  }
  .flash {
    display: flex;
    align-items: flex-start;
    gap: var(--s3);
    padding: var(--s3) var(--s4);
    border: 1px solid var(--info);
    border-radius: var(--r-md);
    background: var(--info-soft);
    color: var(--text);
    box-shadow: var(--shadow-1);
  }
  .flash > :global(svg) {
    margin-top: 0.25em;
    color: var(--info);
  }
  .flash p {
    flex: 1 1 auto;
  }
  .flash.ok { border-color: var(--ok); background: var(--ok-soft); }
  .flash.ok > :global(svg) { color: var(--ok); }
  .flash.warn { border-color: var(--warn); background: var(--warn-soft); }
  .flash.warn > :global(svg) { color: var(--warn); }
  .flash.bad { border-color: var(--bad); background: var(--bad-soft); }
  .flash.bad > :global(svg) { color: var(--bad); }
  .close {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    width: 1.75rem;
    height: 1.75rem;
    border: 0;
    border-radius: var(--r-full);
    background: transparent;
    color: var(--text-2);
    cursor: pointer;
  }
  .close:hover {
    background: var(--surface-3);
  }
  /* 맺음: 꽃 한 송이와 양옆의 금선, 캐릭터 시트의 글귀. */
  .footer {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--s1);
    padding-top: var(--s4);
    /* 꽃잎이 뒤로 지나갈 수 있어 흐린 글(--text-3)보다 한 단 진하게 쓴다. */
    color: var(--text-2);
    font-size: var(--fs-xs);
    text-align: center;
  }
  .bud {
    position: relative;
    width: 1.1rem;
    height: 1.1rem;
    background: var(--accent);
    opacity: 0.55;
    -webkit-mask: url('./motif/blossom.svg') center / contain no-repeat;
    mask: url('./motif/blossom.svg') center / contain no-repeat;
  }
  .motto {
    font-family: var(--font-display);
    font-size: var(--fs-sm);
    letter-spacing: 0.02em;
  }
  .bottom {
    position: fixed;
    inset: auto 0 0 0;
    z-index: 30;
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    padding-bottom: env(safe-area-inset-bottom);
    border-top: 1px solid var(--border);
    background: var(--surface);
    box-shadow: var(--shadow-1);
  }
  .bottom a,
  .bottom button {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 0.1rem;
    min-height: var(--bottomnav-h);
    padding: var(--s1);
    border: 0;
    background: transparent;
    color: var(--text-3);
    font-size: var(--fs-xs);
    font-weight: 600;
    line-height: 1.3;
    text-decoration: none;
    cursor: pointer;
  }
  .bottom a[aria-current='page'] {
    color: var(--accent-text);
  }
  /* 지금 화면: 위쪽에 쪽빛 띠 한 토막. */
  .bottom a[aria-current='page']::before {
    content: '';
    position: absolute;
    top: 0;
    width: 2.75rem;
    height: 3px;
    border-radius: 0 0 var(--r-full) var(--r-full);
    background: linear-gradient(90deg, var(--band), var(--band-2));
  }
  .pip {
    position: absolute;
    top: 0.55rem;
    inset-inline-start: calc(50% + 0.55rem);
    width: 0.5rem;
    height: 0.5rem;
    border-radius: 50%;
    background: var(--warn);
  }
  .side,
  .drawer {
    background: linear-gradient(180deg, var(--surface) 0%, var(--surface) 36%, var(--wash) 66%, var(--hem) 100%);
  }
  .drawer {
    width: min(44rem, calc(100vw - 1.5rem));
    max-width: none;
    height: 100dvh;
    max-height: none;
    margin: 0 0 0 auto;
    padding: 0;
    border: 0;
    border-inline-start: 1px solid var(--border);
    color: var(--text);
    overflow-y: auto;
  }
  .drawer::backdrop {
    background: var(--scrim);
  }
  .drawer-box {
    position: relative;
    isolation: isolate;
    display: flex;
    flex-direction: column;
    gap: var(--s4);
    min-height: 100%;
    padding: var(--s4);
    padding-bottom: max(var(--s4), env(safe-area-inset-bottom));
  }
  /* 치맛단의 흰 꽃(사이드바와 펼침 메뉴의 아래쪽). */
  .side::after,
  .drawer-box::after {
    content: '';
    position: absolute;
    inset: auto 0 0 0;
    z-index: -1;
    height: 12rem;
    background: var(--petal);
    opacity: var(--petal-alpha);
    -webkit-mask: url('./motif/hem.svg') center bottom / cover no-repeat;
    mask: url('./motif/hem.svg') center bottom / cover no-repeat;
    pointer-events: none;
  }
  .drawer-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--s3);
  }

  /* 이름이 길어도 "닫기"가 한 글자씩 꺾이지 않게: 이름 쪽이 줄고 단추는 제 너비를 지킨다. */
  .drawer-head > :global(:first-child) {
    flex: 1 1 auto;
    min-width: 0;
  }

  .drawer-close {
    flex: none;
    white-space: nowrap;
  }
  @media (min-width: 64rem) {
    .shell {
      grid-template-columns: var(--side-w) minmax(0, 1fr);
    }
    .side {
      position: sticky;
      top: 0;
      isolation: isolate;
      display: flex;
      height: 100dvh;
      border-inline-end: 1px solid var(--border);
      overflow: hidden;
    }
    .side-scroll {
      display: flex;
      flex-direction: column;
      gap: var(--s4);
      width: 100%;
      padding: var(--s4) var(--s3) var(--s3);
      overflow-y: auto;
    }
    .side .brand {
      padding: 0 var(--s3);
    }
    .bottom {
      display: none;
    }
    /* 넓은 화면의 윗막대: 띠가 아니라 본문 위의 한 줄(찾기 칸, 권한 모드, 확인할 것). 붙지 않고 흐른다(구역 건너뛰기 줄이 위에 붙는다). */
    .top {
      position: relative;
      padding: var(--s3) var(--s5) 0;
      border-bottom: 0;
      background: transparent;
      box-shadow: none;
    }
    .top-brand {
      display: none;
    }
    .find {
      flex: 0 1 22rem;
    }
    .find-text {
      display: inline;
      flex: 1 1 auto;
      text-align: start;
    }
    kbd {
      display: inline;
    }
    main {
      padding: var(--s4) var(--s5) var(--s6);
    }
  }
  /* 강제 색 모드에서는 배경색이 사라진다. 지금 화면의 표시가 남게 테두리를 두르고, 장식은 그리지 않는다. */
  @media (forced-colors: active) {
    .link[aria-current],
    .page[aria-current='page'],
    .bottom a[aria-current='page'] {
      outline: 2px solid Highlight;
      outline-offset: -2px;
    }
    .side::after,
    .drawer-box::after,
    .bud {
      display: none;
    }
  }
  @media (pointer: coarse) {
    .close {
      width: 2.75rem;
      height: 2.75rem;
    }
  }
  @media print {
    .side,
    .top,
    .bottom,
    .skip {
      display: none;
    }
    .column {
      background: none;
    }
  }
</style>
