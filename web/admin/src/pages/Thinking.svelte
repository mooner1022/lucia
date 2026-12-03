<script lang="ts">
  import { num, usd } from '../lib/format';
  import type { PageData, Tone } from '../lib/types';
  import type { ExtraThinkingThinking } from '../lib/types.gen';
  import {
    ActionForm,
    Badge,
    Board,
    Button,
    Callout,
    Cell,
    CheckField,
    Cluster,
    Columns,
    Disclosure,
    Empty,
    FieldSet,
    Grid,
    Jump,
    KV,
    KVRow,
    Page,
    PostButton,
    Row,
    Section,
    SelectField,
    Stack,
    Stat,
    Table,
    Text,
    TextField,
    Tile,
    TONE_ICON,
  } from '../ui';

  // 생각(결정 0071): 생각 틱의 지금 상태, 상황판, 생각 로그와 라벨, 다시 계산, 값 설정.
  // 상황판은 실제 상황판처럼 종류마다 한 칸씩 타일을 늘어놓고(Board), 생각 로그는 한 줄에 하나씩 촘촘히 놓는다.
  // 둘 다 요약만 보이고, 누르면 자세한 것(출처·때·닫기, 점수·후보·라벨)이 창으로 열린다. 폼(다시 계산, 값 설정)은 뒤에 둔다.
  // 이름·결정·전달의 글은 데몬이 싣는다(`admin/thinking.rs`). 화면은 목록에서 찾기만 한다.
  let { data }: { data: PageData<ExtraThinkingThinking> } = $props();
  const x = $derived(data.extra);
  const p = $derived(x.params);

  type SitItem = ExtraThinkingThinking['kinds'][number]['items'][number];
  type Thought = ExtraThinkingThinking['thoughts'][number];

  // 기준 이름(가중치 입력의 라벨). 입력 이름은 데몬의 폼 칸(`w_urgency` …)으로 고정한다.
  const criterion = (key: string) => x.criteria.find((c) => c.key === key)?.label ?? key;
  const WEIGHTS = ['urgency', 'gap', 'effect', 'relevance'] as const;
  const weightOf = (q: { w_urgency: number; w_gap: number; w_effect: number; w_relevance: number }, key: (typeof WEIGHTS)[number]) =>
    ({ urgency: q.w_urgency, gap: q.w_gap, effect: q.w_effect, relevance: q.w_relevance })[key];

  // 다시 계산 폼의 값: 넣어 본 값이 있으면 그것, 없으면 지금 값.
  const tried = $derived(x.replay?.params ?? p);
  const limits = $derived(x.limits);

  // 화면 안 건너뛰기: 그리는 줄만 가리킨다(없는 곳을 가리키는 링크를 만들지 않는다).
  const shownItems = $derived(new Set([...x.kinds.flatMap((k) => k.items), ...x.closed].map((i) => i.id)));
  const shownThoughts = $derived(new Set(x.thoughts.map((t) => t.id)));

  const fixed = (v: number | null | undefined, digits = 2) => (typeof v === 'number' ? v.toFixed(digits) : '–');
  const toneOf = (t: Thought): Tone => (['ok', 'warn', 'muted', 'info', 'bad'].includes(t.decision_tone) ? (t.decision_tone as Tone) : 'muted');
  // 모드 이름: 고르기에 없는 갈래(문지기, 숙고가 건 말)는 데몬이 준 줄의 갈래 이름(`kind_label`)으로 적는다.
  const modeLabel = (mode: string, fallback?: string | null) => x.modes.find((m) => m.value === mode)?.label ?? (fallback || mode);
  // 숙고가 건 말의 글(그대로 보낸 글). 다른 줄은 비어(null) 온다. 외부 글에 닿은 실행이 쓴 글이라 글로만 넣는다.
  const speechOf = (t: Thought) => (typeof t.speech === 'string' ? t.speech : '');
  // 생각 로그의 상황판 변화(diff)는 줄마다 하나다.
  const lines = (text: string) => text.split('\n').filter((l) => l.trim() !== '');
</script>

<!-- 상황판 항목 하나: 타일에는 글·출처·때와 표시만, 자세히 창에 출처·때·잇기·이 항목을 계기로 한 생각·닫기 -->
{#snippet sitItem(i: SitItem)}
  <Tile id={i.id} title={i.summary} tone={i.tainted ? 'warn' : 'muted'}>
    {i.source_label}
    {#if i.starts}{' · 시작 '}{i.starts}{/if}
    {#if i.expires}{' · 만료 '}{i.expires}{/if}
    {#snippet end()}
      {#if i.tainted}<Badge tone="warn" plain>외부 글</Badge>{/if}
      {#if i.status !== 'open'}<Badge plain>{i.status_label}</Badge>{/if}
      {#if i.score !== null && i.score !== undefined}<span>{'점수 '}{fixed(i.score)}</span>{/if}
      {#if i.thoughts.length > 0}<span>{`생각 ${i.thoughts.length}`}</span>{/if}
    {/snippet}
    {#snippet detail()}
      <KV>
        <KVRow label="출처">{i.source_label}</KVRow>
        {#if i.starts}<KVRow label="시작">{i.starts}</KVRow>{/if}
        {#if i.review}<KVRow label="다시 볼 때">{'다시 볼 때 '}{i.review}</KVRow>{/if}
        {#if i.expires}<KVRow label="만료">{i.expires}</KVRow>{/if}
        {#if i.score !== null && i.score !== undefined}<KVRow label="점수">{fixed(i.score)}</KVRow>{/if}
        <KVRow label="업데이트">{i.updated}</KVRow>
      </KV>
      {#if i.links.length > 0}
        <Text size="sm" tone="muted" block>{'잇기: '}{i.links.join(', ')}</Text>
      {/if}
      {#if i.thoughts.length > 0}
        <Text size="sm" block>
          {'이 항목에서 나온 생각: '}
          {#each i.thoughts as tid, n}
            {#if n > 0}{', '}{/if}
            {#if shownThoughts.has(tid)}<a href={`#thought-${tid}`}>{`생각 ${tid}`}</a>{:else}{`생각 ${tid}`}{/if}
          {/each}
        </Text>
      {/if}
      {#if i.closable || i.discardable}
        <Cluster>
          {#if i.closable}<PostButton action={`/situation/${i.id}/resolve`} icon="check">닫기</PostButton>{/if}
          {#if i.discardable}
            <PostButton action={`/situation/${i.id}/discard`} icon="trash" variant="ghost-danger">버리기</PostButton>
          {/if}
        </Cluster>
        {#if i.discardable}
          <Text size="sm" tone="muted" block>대화에서 주운 항목입니다. 버리면 같은 글은 90일 동안 다시 줍지 않습니다.</Text>
        {/if}
      {/if}
    {/snippet}
  </Tile>
{/snippet}

<!-- 생각 하나의 후보들: 글, 계기, 기준별 점수와 이유, 순위, 제안 행동 -->
{#snippet candidates(t: Thought)}
  <Disclosure summary={`후보 ${t.candidates.length}개`}>
    {#each t.candidates as c, n}
      <Stack gap={2}>
        <Text weight="strong" block>
          {c.rank !== null && c.rank !== undefined ? `${c.rank}위` : `후보 ${n + 1}`}{' · '}{c.text}
        </Text>
        <KV>
          <KVRow label="계기">{c.stimulus.length > 0 ? c.stimulus.join(', ') : '없음'}</KVRow>
          {#if c.evaluated}
            <KVRow label="점수">{fixed(c.score)}</KVRow>
            <KVRow label="제안 행동">{c.action_label ?? '–'}</KVRow>
          {/if}
          {#if c.said_before}<KVRow label="전에 말함">같은 계기로 이미 말했습니다.</KVRow>{/if}
        </KV>
        {#if c.evaluated}
          <Table head={['기준', '점수', '말할 이유', '말하지 않을 이유']} num={[1]} caption={`후보 ${n + 1}의 기준별 점수`}>
            {#each c.scores as sc}
              <Row>
                <Cell main>{sc.label}</Cell>
                <Cell num>{sc.score ?? '–'}</Cell>
                <Cell>{sc.say || '–'}</Cell>
                <Cell>{sc.hold || '–'}</Cell>
              </Row>
            {/each}
          </Table>
        {:else}
          <Text size="sm" tone="muted" block>평가가 없어 결정에 쓰지 않았습니다.</Text>
        {/if}
      </Stack>
    {/each}
  </Disclosure>
{/snippet}

<!-- 라벨 단추 셋과 떼기. 지금 라벨은 채운 단추로 보인다. -->
{#snippet labelButtons(t: Thought)}
  <Cluster>
    <Text size="sm" tone="muted">이 결정은</Text>
    {#each t.labels as l}
      <PostButton
        action={`/thinking/${t.id}/label`}
        fields={{ label: l.value }}
        variant={t.label === l.value ? 'primary' : 'default'}
      >
        {l.label}
      </PostButton>
    {/each}
    {#if t.label}
      <PostButton action={`/thinking/${t.id}/label`} fields={{ label: '' }} variant="ghost">라벨 떼기</PostButton>
    {/if}
  </Cluster>
{/snippet}

<Page
  title="생각"
  desc="Lucia가 신호 사이에도 상황판을 보며 스스로 떠올린 생각과 그 결정입니다. 라벨을 달아 두면 값을 고를 때 씁니다."
>
  <Jump
    items={[
      ...(x.prepared ? [{ id: 'thinking-prepared', label: '준비해 둔 것' }] : []),
      { id: 'thinking-board', label: '상황판', count: x.open_count },
      { id: 'thinking-log', label: '생각 로그', count: x.thoughts.length },
      { id: 'thinking-replay', label: '다시 계산' },
      { id: 'thinking-settings', label: '값 설정' },
    ]}
  />

  {#if x.mode === 'shadow'}
    <Callout tone="info" title="그림자 모드">
      생각 틱이 모두 돌지만 말하기·하기는 실제로 보내지 않고 기록만 합니다. 보류는 상황판에 남깁니다.
    </Callout>
  {:else if x.mode === 'live'}
    <Callout tone="info" title="live: 실제로 말을 걸고 미리 해 둡니다">{x.live_note}</Callout>
  {:else if x.mode === 'off'}
    <Callout tone="muted" title="꺼짐">생각 틱이 돌지 않습니다. 아래 값 설정에서 켭니다.</Callout>
  {/if}
  {#if x.today.capped}
    <Callout tone="warn" title="오늘 상한에 닿았습니다">오늘은 시간 조건이 있는 틱만 모델을 부릅니다.</Callout>
  {/if}

  <Grid min="xs" gap={3} stretch>
    <Stat label="모드" value={x.mode_label} tone={x.mode === 'off' ? 'muted' : 'info'}>{`틱 간격 ${p.interval_minutes}분`}</Stat>
    <Stat label="사용자 상태" value={x.user_state.label}>{`지금 ${x.now}`}</Stat>
    <Stat label="오늘 틱" value={num(x.today.ticks)}>모델을 부르지 않은 틱도 셉니다</Stat>
    <Stat label="오늘 모델 호출" value={num(x.today.calls)} tone={x.today.capped ? 'warn' : undefined}>
      {`하루 ${num(p.daily_calls)}번까지`}
    </Stat>
    <Stat label="오늘 비용" value={usd(x.today.cost_usd)}>
      {p.daily_cost_usd !== null && p.daily_cost_usd !== undefined ? `하루 ${usd(p.daily_cost_usd)}까지` : '하루 비용 상한 없음'}
    </Stat>
  </Grid>

  <!-- 짧은 두 구역(신호원, 준비해 둔 것)은 넓으면 옆에 둔다. -->
  <Columns>
    <Section id="thinking-signals" title="사용자 상태 신호" icon="activity">
      {#snippet lead()}사용자 상태는 이 신호들과 대화·일정·방해 금지 시간대를 코드 규칙으로 합쳐 정합니다.{/snippet}
      {#if x.signals.presence_refused_text}
        <Callout tone="warn" title="Discord 상태를 받지 못합니다">{x.signals.presence_refused_text}</Callout>
      {/if}
      <KV>
        <KVRow label="Discord 상태 받기">{x.signals.discord_presence ? '켜짐' : '꺼짐'}</KVRow>
        {#if x.signals.discord_presence}
          <KVRow label="마지막으로 받은 상태">
            {#if x.signals.presence}
              {x.signals.presence.status_label}{#if x.signals.presence.game}{' · '}{x.signals.presence.game}{/if}{' · '}{x.signals.presence.at}
            {:else}
              아직 받지 못했습니다.
            {/if}
          </KVRow>
        {/if}
        {#if x.signals.gateway}
          <KVRow label="지금 신호(앱)">
            {x.signals.pc_label}{' · 구역 '}{x.signals.zone_label ?? '모름'}
          </KVRow>
        {/if}
      </KV>
      <Text size="sm" tone="muted" block>{x.signals.presence_note}</Text>
    </Section>

    {#if x.prepared}
      <Section id="thinking-prepared" title="준비해 둔 것" icon="sun" hint={x.prepared.date}>
        {#snippet lead()}유휴 시간 준비의 결과입니다. 다음 아침 브리핑에 넣고 지웁니다.{/snippet}
        {#each lines(x.prepared.text ?? '') as line}<Text block>{line}</Text>{/each}
      </Section>
    {/if}
  </Columns>

  <Section id="thinking-board" title="상황판" icon="list" hint={`열린 항목 ${x.open_count}개`}>
    {#snippet lead()}
      Lucia가 실행 사이에도 들고 있는 지금 상황입니다. 외부 글에서 온 항목은 데이터로만 다룹니다.
    {/snippet}
    <!-- 종류마다 한 칸(넓으면 옆으로 나란히, 좁으면 아래로). 칸 안에 그 종류의 타일이 놓인다. -->
    <Grid min="sm" gap={3}>
      {#each x.kinds as k}
        <Stack gap={2}>
          <h3>{k.label}</h3>
          {#if k.items.length === 0}
            <Text size="sm" tone="muted" block>없음</Text>
          {:else}
            <Board min="sm">
              {#each k.items as i (i.id)}{@render sitItem(i)}{/each}
            </Board>
          {/if}
        </Stack>
      {/each}
    </Grid>
    {#if x.closed.length > 0}
      <Disclosure summary={`최근 닫힌 항목 ${x.closed.length}개`}>
        <Board min="md">
          {#each x.closed as i (i.id)}{@render sitItem(i)}{/each}
        </Board>
      </Disclosure>
    {/if}
  </Section>

  <Section id="thinking-log" title="생각 로그" icon="bulb" hint={`최근 ${x.thoughts.length}개`}>
    {#snippet lead()}
      모델을 부른 틱마다 한 줄이 남습니다. 결정마다 라벨을 달면 다시 계산에서 어긋나는 수를 셉니다.
    {/snippet}
    {#if x.thoughts.length === 0}
      <Empty>아직 남은 생각이 없습니다. 생각 틱이 모델을 부르면 여기에 한 줄씩 남습니다.</Empty>
    {:else}
      <Board rows>
        {#each x.thoughts as t (t.id)}
          <Tile id={`thought-${t.id}`} icon={TONE_ICON[toneOf(t)]} tone={toneOf(t)} wide>
            {#snippet heading()}
              {t.at}{' · '}<Badge tone={toneOf(t)} plain>{t.decision_label}</Badge>
            {/snippet}
            {t.decision_reason}
            {#snippet end()}
              {#if t.label_text}<Badge tone="info" plain>{t.label_text}</Badge>{/if}
              {#if t.kind_label}<span>{t.kind_label}</span>{/if}
              <span>{'점수 '}{fixed(t.score)}</span>
            {/snippet}
            {#snippet detail()}
              <Text block>{t.decision_reason}</Text>
              {#if speechOf(t)}<Text block>{'건 말: '}{speechOf(t)}</Text>{/if}
              <KV>
                {#if t.kind_label}<KVRow label="갈래">{t.kind_label}</KVRow>{/if}
                <KVRow label="발동 이유">{t.reason_texts.length > 0 ? t.reason_texts.join(' · ') : '–'}</KVRow>
                <KVRow label="사용자 상태">{t.user_state_label}</KVRow>
                {#if t.level_label}
                  <KVRow label={t.mode === 'shadow' ? '보냈을 수준·때' : '전달 수준·때'}>
                    {t.level_label}{#if t.deliver_label}{' · '}{t.deliver_label}{/if}
                  </KVRow>
                {/if}
                <KVRow label="점수">
                  {fixed(t.score)}{#if t.bonus > 0}{` (경과 가산 +${fixed(t.bonus)} 포함)`}{/if}
                </KVRow>
                <KVRow label="전달">
                  {t.delivery_label}{#if t.delivered_at}{' · '}{t.delivered_at}{/if}
                  {#if t.delivery_note}<br />{t.delivery_note}{/if}
                </KVRow>
                <KVRow label="모델 호출">{`${num(t.calls)}번 · ${usd(t.cost_usd)}`}</KVRow>
                {#if t.items.length > 0}
                  <KVRow label="관련 항목">
                    {`${t.items.length}개: `}
                    {#each t.items as id, n}
                      {#if n > 0}{', '}{/if}
                      {#if shownItems.has(id)}<a href={`#${id}`}>{id}</a>{:else}<code>{id}</code>{/if}
                    {/each}
                  </KVRow>
                {/if}
                <KVRow label="모드">{modeLabel(t.mode, t.kind_label)}</KVRow>
              </KV>
              {#if lines(t.diff).length > 0}
                <Disclosure summary="상황판 변화">
                  <ul>
                    {#each lines(t.diff) as line}<li>{line}</li>{/each}
                  </ul>
                </Disclosure>
              {/if}
              {#if t.candidates.length > 0}{@render candidates(t)}{/if}
              {@render labelButtons(t)}
            {/snippet}
          </Tile>
        {/each}
      </Board>
    {/if}
  </Section>

  <Section id="thinking-replay" title="다시 계산" icon="refresh">
    {#snippet lead()}
      가중치와 임계값을 넣으면 저장된 점수로 지난 30일의 결정을 다시 내어 달라지는 것을 보입니다(모델을 부르지 않습니다).
      값은 저장되지 않습니다. 저장은 아래 값 설정에서 합니다.
    {/snippet}
    <ActionForm action="/thinking" method="get" track={false}>
      <Grid min="xs" gap={3}>
        {#each WEIGHTS as key}
          <TextField
            label={`가중치: ${criterion(key)}`}
            type="number"
            name={`w_${key}`}
            min={limits.weight[0]}
            max={limits.weight[1]}
            step="0.1"
            value={weightOf(tried, key)}
          />
        {/each}
        <TextField label="말하기 임계값" type="number" name="theta_say" min={limits.theta[0]} max={limits.theta[1]} step="0.05" value={tried.theta_say} />
        <TextField label="급함 임계값" type="number" name="theta_urgent" min={limits.theta[0]} max={limits.theta[1]} step="0.05" value={tried.theta_urgent} />
        <TextField label="보류 임계값" type="number" name="theta_hold" min={limits.theta[0]} max={limits.theta[1]} step="0.05" value={tried.theta_hold} />
        <TextField label="깨움 임계값(숙고의 문지기)" type="number" name="theta_wake" min={limits.theta[0]} max={limits.theta[1]} step="0.05" value={tried.theta_wake} />
      </Grid>
      <Button type="submit" icon="refresh">다시 계산</Button>
    </ActionForm>

    {#if x.replay}
      {@const r = x.replay}
      <h3>결과</h3>
      <KV>
        <KVRow label="다시 낸 결정">{`${num(r.total)}개`}</KVRow>
        <KVRow label="달라진 결정">{`${num(r.changed)}개`}</KVRow>
        <KVRow label="라벨이 달린 결정">{`${num(r.labeled)}개`}</KVRow>
        <KVRow label="라벨과 어긋나는 결정">{`지금 값 ${num(r.disagree_before)}개 → 넣은 값 ${num(r.disagree_after)}개`}</KVRow>
      </KV>
      {#if r.rows.length === 0}
        <Empty>넣은 값으로 달라지는 결정이 없습니다.</Empty>
      {:else}
        <Table head={['때', '생각', '지금 값', '넣은 값', '라벨']} caption="넣은 값으로 달라지는 결정">
          {#each r.rows as row}
            <Row>
              <Cell>{row.at}</Cell>
              <Cell main>
                {row.text || '–'}
                {#if shownThoughts.has(row.id)}{' · '}<a href={`#thought-${row.id}`}>{`생각 ${row.id}`}</a>{/if}
              </Cell>
              <Cell>{row.before_label}{` (${fixed(row.score_before)})`}</Cell>
              <Cell>{row.after_label}{` (${fixed(row.score_after)})`}</Cell>
              <Cell>{row.label_text ?? '–'}</Cell>
            </Row>
          {/each}
        </Table>
      {/if}
      <Cluster><Button href={data.path} size="sm" variant="ghost" icon="x">다시 계산 지우기</Button></Cluster>
    {/if}
  </Section>

  <Section id="thinking-settings" title="값 설정" icon="sliders">
    {#snippet lead()}저장하면 재시작 없이 다음 틱부터 적용됩니다.{/snippet}
    <ActionForm action="/thinking/settings">
      <Grid min="sm" gap={3}>
        <SelectField label="모드" name="mode" options={x.modes} value={p.mode} help={x.live_note} />
        <TextField
          label="틱 간격(분)"
          type="number"
          name="interval_minutes"
          min={limits.interval_minutes[0]}
          max={limits.interval_minutes[1]}
          required
          value={p.interval_minutes}
        />
      </Grid>
      <FieldSet legend="켜고 끄기">
        <CheckField
          name="discord_presence"
          label="소유자의 Discord 상태 받기"
          help="온라인·자리 비움·방해 금지와 하고 있는 게임을 사용자 상태에 씁니다. 바꾸면 Discord에 다시 붙습니다."
          checked={x.signals.discord_presence}
        />
        <CheckField
          name="replace_signals"
          label="이벤트는 입력(live에서만)"
          help="'지금'으로 나눈 메일과 데몬 점검 결과(멈춘 작업, 곧 만료될 카드, 일정 겹침)를 바로 알리지 않고 상황판에 올려 생각 틱이 판단합니다. 메일은 소식 묶음에도 한 줄 남습니다."
          checked={p.replace_signals}
        />
        <CheckField
          name="pickup"
          label="대화 속 떡밥 줍기"
          help="소유자가 말한 뒤 대화가 10분 조용해지면 작은 모델로 열린 주제·기다리는 일을 상황판에 올립니다(30분에 한 번까지)."
          checked={p.pickup}
        />
        <CheckField
          name="idle_prep"
          label="유휴 시간 준비"
          help="하루 한 번 밤에 상황판에 묶인 일을 미리 살피고, 결과는 다음 아침 브리핑에 넣습니다."
          checked={p.idle_prep}
        />
      </FieldSet>
      <FieldSet legend="가중치" help="기준마다 점수에 곱하는 값입니다. 모두 0이면 점수를 낼 수 없습니다.">
        <Grid min="xs" gap={3}>
          {#each WEIGHTS as key}
            <TextField
              label={criterion(key)}
              type="number"
              name={`w_${key}`}
              min={limits.weight[0]}
              max={limits.weight[1]}
              step="0.1"
              required
              value={weightOf(p, key)}
            />
          {/each}
        </Grid>
      </FieldSet>
      <FieldSet legend="임계값" help="보류 ≤ 말하기 ≤ 급함 순서여야 합니다.">
        <Grid min="xs" gap={3}>
          <TextField label="말하기" type="number" name="theta_say" min={limits.theta[0]} max={limits.theta[1]} step="0.05" required value={p.theta_say} />
          <TextField label="급함" type="number" name="theta_urgent" min={limits.theta[0]} max={limits.theta[1]} step="0.05" required value={p.theta_urgent} />
          <TextField label="보류" type="number" name="theta_hold" min={limits.theta[0]} max={limits.theta[1]} step="0.05" required value={p.theta_hold} />
        </Grid>
      </FieldSet>
      <FieldSet
        legend="숙고의 문지기"
        help="숙고가 켜져 있을 때 생각 틱이 Lucia를 깨울지 거르는 점수의 문턱입니다. 이 점수를 넘는 계기가 깨움이 됩니다. 비우면 지금 값을 그대로 둡니다."
      >
        <Grid min="xs" gap={3}>
          <TextField label="깨움" type="number" name="theta_wake" min={limits.theta[0]} max={limits.theta[1]} step="0.05" value={p.theta_wake} />
        </Grid>
      </FieldSet>
      <FieldSet legend="생각 틱 하루 상한" help="닿으면 그날은 시간 조건이 있는 틱만 모델을 부르고, 하루 한 번 알립니다.">
        <Grid min="sm" gap={3}>
          <TextField
            label="모델 호출(번)"
            type="number"
            name="daily_calls"
            min={limits.daily_calls[0]}
            max={limits.daily_calls[1]}
            required
            value={p.daily_calls}
          />
          <TextField
            label="비용(달러, 비우면 끔)"
            type="number"
            name="daily_cost_usd"
            min={limits.daily_cost_usd[0]}
            max={limits.daily_cost_usd[1]}
            step="0.01"
            value={p.daily_cost_usd ?? ''}
          />
        </Grid>
      </FieldSet>
      <FieldSet legend="live 하루 상한" help="live에서 하루에 먼저 말을 걸고 준비하는 횟수입니다. 말하기가 넘치면 다음 브리핑으로 돌립니다.">
        <Grid min="sm" gap={3}>
          <TextField
            label="말하기(번)"
            type="number"
            name="daily_says"
            min={limits.daily_says[0]}
            max={limits.daily_says[1]}
            required
            value={p.daily_says}
          />
          <TextField
            label="하기(번)"
            type="number"
            name="daily_dos"
            min={limits.daily_dos[0]}
            max={limits.daily_dos[1]}
            required
            value={p.daily_dos}
          />
        </Grid>
      </FieldSet>
      <Button type="submit" variant="primary">저장</Button>
    </ActionForm>
  </Section>
</Page>
