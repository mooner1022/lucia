<script lang="ts">
  import Tabs from './Tabs.svelte';

  // 한 화면 안의 구역으로 건너뛰는 링크(구역 Section의 id와 그 안의 건수).
  // 넓은 화면에서는 스크롤해도 위에 붙어 따라온다(긴 화면에서 어디서든 한 번에 건너뛴다).
  // 좁은 화면에는 위 막대가 이미 붙어 있어 그대로 흐르게 둔다.
  let { items }: { items: { id: string; label: string; count?: number }[] } = $props();
</script>

<div class="jump">
  <Tabs label="이 화면의 구역" items={items.map((i) => ({ href: `#${i.id}`, label: i.label, count: i.count }))} />
</div>

<style>
  .jump {
    display: flex;
    max-width: 100%;
  }
  @media (min-width: 64rem) {
    .jump {
      position: sticky;
      top: var(--s2);
      z-index: 20;
      width: fit-content;
      border-radius: var(--r-full);
      box-shadow: var(--shadow-1);
    }
  }
  @media print {
    .jump {
      position: static;
      box-shadow: none;
    }
  }
</style>
