<script lang="ts">
  import type { PageData } from '../lib/types';
  import Icon from './Icon.svelte';
  import PostButton from './PostButton.svelte';

  // 권한 모드 칩(결정 0040·0083): 윗막대에서 지금 모드를 보이고, 펼치면 모드를 바꾼다. 모드마다 달라지는 것은 안전 › 권한 모드에서 본다.
  let { data }: { data: PageData } = $props();
  const modes = $derived(data.consts.security.modes);
  const mode = $derived(data.snapshot.ui.security_mode);
  const now = $derived(modes.find((m) => m.key === mode));
  const safetyPath = $derived(data.consts.categories.find((c) => c.key === 'safety')?.path ?? '/');
  let dialog: HTMLDialogElement | undefined = $state();

  // 펼치면 작은 창(dialog)으로 띄운다: 본문 위에 떠서 자리를 밀지 않고, Esc와 바깥 누르기로 닫힌다.
  function open() {
    if (dialog && typeof dialog.showModal === 'function') dialog.showModal();
  }
  function close() {
    if (dialog?.open) dialog.close();
  }
  function backdrop(event: MouseEvent) {
    if (event.target === dialog || (event.target as Element).closest('a')) close();
  }
</script>

<button type="button" class="chip" aria-haspopup="dialog" aria-label="권한 모드: {now?.label ?? mode}. 바꾸기" onclick={open}>
  <Icon name={now?.icon ?? 'shield'} />
  <span class="label">권한: {now?.label ?? mode}</span>
  <Icon name="chevron-down" size="sm" />
</button>
<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
<dialog class="modes" bind:this={dialog} aria-label="권한 모드" onclick={backdrop} onsubmit={close}>
  <div class="panel">
    <div class="head">
      <h2>권한 모드</h2>
      <button type="button" class="close" aria-label="권한 모드 닫기" onclick={close}><Icon name="x" /></button>
    </div>
    <ul>
      {#each modes as m (m.key)}
        <li class:on={m.key === mode}>
          <span class="name"><Icon name={m.icon} />{m.label}{#if m.key === mode}<span class="now">지금</span>{/if}</span>
          <span class="summary">{m.summary}</span>
          {#if m.key !== mode}
            <span class="go"><PostButton action="/security/mode" fields={{ mode: m.key }}>{m.label}(으)로 바꾸기</PostButton></span>
          {/if}
        </li>
      {/each}
    </ul>
    <p class="note">이미 떠 있는 카드에는 소급하지 않습니다.</p>
    <a class="more" href={safetyPath}>모드마다 달라지는 것 보기</a>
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
  /* 윗막대에서 줄어들지 않는다(자리가 모자라면 이름 쪽이 줄을 바꾼다). */
  .chip {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: var(--s2);
    min-height: 2.25rem;
    padding: 0 var(--s3);
    border: 1px solid var(--border);
    border-radius: var(--r-full);
    background: var(--surface);
    color: var(--text);
    font: inherit;
    font-size: var(--fs-sm);
    font-weight: 600;
    white-space: nowrap;
    cursor: pointer;
  }
  .chip:hover {
    border-color: var(--accent);
  }
  .modes {
    width: min(24rem, calc(100vw - 2rem));
    max-width: none;
    margin: 4.5rem 1rem auto auto;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--r-md);
    background: var(--surface);
    color: var(--text);
    box-shadow: var(--shadow-2);
  }
  .modes::backdrop {
    background: var(--scrim);
  }
  .panel {
    display: flex;
    flex-direction: column;
    gap: var(--s2);
    padding: var(--s3) var(--s4) var(--s4);
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--s2);
  }
  h2 {
    font-size: var(--fs-lg);
    font-weight: 700;
  }
  .close {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 2.25rem;
    height: 2.25rem;
    border: 0;
    border-radius: var(--r-full);
    background: transparent;
    color: var(--text-2);
    cursor: pointer;
  }
  .close:hover {
    background: var(--surface-3);
  }
  ul {
    display: flex;
    flex-direction: column;
    gap: var(--s2);
  }
  li {
    display: flex;
    flex-direction: column;
    gap: var(--s1);
    padding: var(--s2);
    border-radius: var(--r-sm);
  }
  li.on {
    background: var(--info-soft);
  }
  .name {
    display: inline-flex;
    align-items: center;
    gap: var(--s2);
    font-weight: 650;
  }
  .now {
    padding: 0 0.4rem;
    border-radius: var(--r-full);
    background: var(--info);
    color: var(--on-accent);
    font-size: var(--fs-xs);
  }
  .summary,
  .note {
    color: var(--text-2);
    font-size: var(--fs-sm);
  }
  .go {
    display: flex;
    justify-content: flex-end;
  }
  .more {
    display: inline-flex;
    align-items: center;
    min-height: 2.75rem;
    font-size: var(--fs-sm);
  }
  @media (max-width: 40rem) {
    .label {
      display: none;
    }
    .modes {
      margin: 4rem auto auto;
    }
  }
</style>
