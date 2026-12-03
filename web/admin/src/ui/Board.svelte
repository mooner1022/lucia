<script lang="ts">
  import type { Snippet } from 'svelte';

  // 판(상황판 꼴): 타일(Tile)을 격자로 늘어놓는다. 타일은 요약만 보이고, 누르면 자세한 것이 창으로 열린다.
  // 칸 수는 정하지 않는다. 타일의 가장 좁은 너비(min)만 정하면 자리에 맞는 만큼 들어간다(타일이 적어도 늘어나지 않는다).
  // `rows`면 격자 대신 한 줄에 하나씩 촘촘한 줄로 놓는다(때의 차례로 읽는 기록: 생각 로그, 장부).
  // 안에는 Tile만 둔다.
  let {
    min = 'md',
    rows = false,
    children,
  }: { min?: 'sm' | 'md' | 'lg'; rows?: boolean; children?: Snippet } = $props();
</script>

<ul class="board m-{min}" class:board-rows={rows}>{@render children?.()}</ul>

<style>
  .board {
    container: board / inline-size;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(100%, var(--min)), 1fr));
    gap: var(--s2);
    padding: 0;
    list-style: none;
  }
  .board > :global(li + li) {
    margin-top: 0;
  }
  .m-sm { --min: 12rem; }
  .m-md { --min: 16rem; }
  .m-lg { --min: 22rem; }
  .board-rows {
    grid-template-columns: minmax(0, 1fr);
    gap: 0;
  }
  .board-rows > :global(li + li) {
    border-top: 1px solid var(--border);
  }
</style>
