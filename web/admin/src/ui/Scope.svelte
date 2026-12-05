<script lang="ts">
  import type { Snippet } from 'svelte';
  import { provideScope, type Scope } from '../lib/scope';

  // 아래 부품에 탭의 보기를 알린다(lib/scope.ts). 마크업을 더하지 않는다.
  let { scope, children }: { scope: Scope; children?: Snippet } = $props();
  // svelte-ignore state_referenced_locally
  provideScope(scope);
</script>

{@render children?.()}
