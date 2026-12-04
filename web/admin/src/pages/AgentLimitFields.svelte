<script lang="ts">
  import type { ExtraAgentsNew } from '../lib/types.gen';
  import { TextField } from '../ui';

  // 한도 칸 셋(만들기와 세부 화면이 함께 쓴다). 범위는 데몬이 준다. 하루 예산은 비우면 끈다.
  let {
    limits,
    room_budget_usd,
    run_timeout_secs,
    daily_budget_usd,
  }: {
    limits: ExtraAgentsNew['options']['limits'];
    room_budget_usd: number | null;
    run_timeout_secs: number | null;
    daily_budget_usd: number | null;
  } = $props();
</script>

<TextField
  label="일 하나의 예산(달러)"
  help={`맡긴 일 하나가 쓸 수 있는 비용입니다. ${limits.room_budget_usd.min}~${limits.room_budget_usd.max}.`}
  type="number"
  name="room_budget_usd"
  step="any"
  min={limits.room_budget_usd.min}
  max={limits.room_budget_usd.max}
  value={room_budget_usd ?? limits.room_budget_usd.default ?? ''}
  required
  width="sm"
/>
<TextField
  label="일 하나의 시간(초)"
  help={`맡긴 일 하나가 돌 수 있는 시간입니다. ${limits.run_timeout_secs.min}~${limits.run_timeout_secs.max}.`}
  type="number"
  name="run_timeout_secs"
  min={limits.run_timeout_secs.min}
  max={limits.run_timeout_secs.max}
  value={run_timeout_secs ?? limits.run_timeout_secs.default ?? ''}
  required
  width="sm"
/>
<TextField
  label="하루 예산(달러)"
  help={`이 에이전트가 하루에 쓸 수 있는 비용입니다. 비우면 하루 한도를 두지 않습니다. ${limits.daily_budget_usd.min}~${limits.daily_budget_usd.max}.`}
  type="number"
  name="daily_budget_usd"
  step="any"
  min={limits.daily_budget_usd.min}
  max={limits.daily_budget_usd.max}
  value={daily_budget_usd ?? ''}
  width="sm"
/>
