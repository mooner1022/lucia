<script lang="ts">
  import type { PageData } from '../lib/types';
  import type { ExtraDreamsDreams } from '../lib/types.gen';
  import {
    ActionForm,
    Badge,
    Board,
    Button,
    Callout,
    Cell,
    CheckField,
    Cluster,
    Confirm,
    Disclosure,
    Empty,
    FieldSet,
    Grid,
    Item,
    Items,
    Jump,
    LastRun,
    Page,
    PostButton,
    Row,
    Section,
    Table,
    Text,
    TextArea,
    TextField,
    Tile,
  } from '../ui';

  // 꿈(결정 0079): 밤의 정리. 확인이 필요한 것(통합이 보류한 연산과 물어볼 것, B3-나의 열린 제안), 꿈 일기(밤마다 한 줄과 단계), 교훈(B3: 쓰는 교훈,
  // 직접 쓰기·고치기·고정·내리기·되살리기, 내린 교훈, 밤마다 바뀐 교훈과 정정), 밤마다의 연산(B2),
  // 정해진 제안(B3-나, 접어 둔 목록), 돌아볼 것(지우지 않고 모은 것), 설정(켜기, 청소, 기한, 되새김·통합·자기 평가, 내일 준비·꿈 끝의 압축(B4)).
  // 단계 여덟의 하는 일 글(stage_rules)은 일기 구역에 접어 둔 목록으로, 제안 종류 셋(틀 넓히기·깨우는 문턱 조정·맡은 구역 제안, B4)의 이름표와 글은 기존 제안 줄·종류 목록이 그대로 그린다.
  // 단계·연산·표·돌아볼 것의 이름과 갈 곳은 모두 서버가 준다. 연산의 되돌리기·적용 주소가 모든 연산에 채워져 있으므로
  // 단추는 주소가 아니라 서버가 정한 칸(undoable, can_undo, apply_action)으로 가린다.
  let { data }: { data: PageData<ExtraDreamsDreams> } = $props();
  const x = $derived(data.extra);
  const daysHelp = $derived(`0이면 지우지 않습니다. 그 밖에는 ${x.limits.days[0]}~${x.limits.days[1]}일입니다.`);
  const usdHelp = $derived(
    `${x.limits.night_usd[0]}~${x.limits.night_usd[1]}달러입니다. 그 밤의 되새김·통합이 쓸 돈의 상한이고, 자율 예산에는 세지 않습니다.`,
  );
  const opsHelp = $derived(`${x.limits.max_ops[0]}~${x.limits.max_ops[1]}개입니다. 통합이 한 밤에 낼 수 있는 연산의 상한입니다.`);
  const modelHelp = $derived(
    `비우면 주 모델을 씁니다. 지금은 ${x.model_label}입니다. 영문·숫자와 - _ . : [ ]만, ${x.limits.model}자까지 쓸 수 있습니다.`,
  );

  const textHelp = $derived(`${x.lesson_limits.text}자까지 쓸 수 있습니다. "어떤 때에 어떻게 한다"로 적습니다.`);
  const wordsHelp = $derived(
    `쉼표로 나눕니다. ${x.lesson_limits.words}개까지, 하나에 ${x.lesson_limits.word}자까지입니다. 비우면 어떤 요청에든 싣고, 쓰면 요청 글에 그 낱말이 있을 때만 싣습니다.`,
  );

  type Night = ExtraDreamsDreams['nights'][number];
  type Lesson = ExtraDreamsDreams['lessons'][number];
  type Retired = ExtraDreamsDreams['lessons_retired'][number];
  type Change = Night['lesson_changes'][number];
  type Op = Night['ops'][number];
  type Waiting = ExtraDreamsDreams['waiting'][number];
  type Suggestion = ExtraDreamsDreams['suggestions'][number];
  type Decided = ExtraDreamsDreams['suggestions_decided'][number];
  // 연산이 있거나 통째로 되돌릴 수 있는 밤만 연산 구역에 든다(가장 최근 밤이 먼저).
  const opNights = $derived(x.nights.filter((n) => n.ops.length > 0 || n.can_undo));
  const nightTitle = (n: Night) => (n.ops_summary ? `${n.night} 밤 · ${n.ops_summary}` : `${n.night} 밤`);
  // 정한 때는 사람이 적용·버림·닫음·되돌린 때다. 없으면 적지 않는다.
  const opMeta = (o: Op) => (o.decided ? `${o.at} · 정한 때: ${o.decided}` : o.at);
  const waitingMeta = (w: Waiting) => `${w.night} 밤 · ${w.at}`;
  // 제안의 줄 아래 글: 비어 오는 칸(night, created, expires, decided, by_label)은 빼고 · 로 잇는다.
  const joined = (...parts: (string | null | undefined)[]) => parts.filter((p) => !!p).join(' · ');
  const suggestionMeta = (s: Suggestion) =>
    joined(s.from_label, s.night ? `${s.night} 밤` : '', s.created ? `만든 때: ${s.created}` : '', s.expires);
  const decidedMeta = (d: Decided) =>
    joined(d.night ? `${d.night} 밤` : '', d.decided ? `정한 때: ${d.decided}` : '', d.by_label ? `정한 이: ${d.by_label}` : '');
  // 교훈이 바뀐 밤(정정이 있거나 교훈이 바뀐 밤. 가장 최근 밤이 먼저).
  const lessonNights = $derived(x.nights.filter((n) => n.corrections.length > 0 || n.lesson_changes.length > 0));
  const nightHead = (n: Night) => (n.lessons_line ? `${n.night} 밤 · ${n.lessons_line}` : `${n.night} 밤`);
  const evidenceMeta = (l: Lesson) =>
    l.evidence_latest ? `근거 ${l.evidence_count}개 · 가장 최근: ${l.evidence_latest}` : `근거 ${l.evidence_count}개`;
  const shownMeta = (l: Lesson) => (l.negative_count > 0 ? `${l.shown_label} · 부정 신호 ${l.negative_count}번` : l.shown_label);
  const retiredMeta = (l: Retired) => `${l.scope_label} · 내린 때: ${l.retired_on}`;
</script>

<!-- 연산 하나의 제목: 상태 이름표·종류 이름표·한 줄(`[[이름]]`이 든 글 그대로) -->
{#snippet opHead(o: Op | Waiting)}
  <Badge tone={o.tone}>{o.status_label}</Badge>
  <Badge plain>{o.kind_label}</Badge>
  <span>{o.line}</span>
{/snippet}

<!-- 연산 하나의 본문: 물어보기의 질문, 보류·버림의 까닭, 닿는 항목(그 화면으로), 때. 글은 바깥 글이 섞일 수 있어 글로만 넣는다. -->
{#snippet opBody(o: Op | Waiting, question: string | null, meta: string)}
  {#if question}<p>{'질문: '}{question}</p>{/if}
  {#if o.reason}<p>{'까닭: '}{o.reason}</p>{/if}
  {#if o.items.length > 0}
    <p>
      {'닿는 항목: '}{#each o.items as i, n}{#if n > 0}{' · '}{/if}<a href={i.href}>{i.name}</a>{/each}
    </p>
  {/if}
  <Text size="sm" tone="muted" block>{meta}</Text>
{/snippet}

<!-- 교훈의 입력 칸(더하기·고치기가 같다): 글, 낱말, 실행 종류. 고칠 때는 지금 값이 채워져 있다. 실행 종류를 하나도 안 고르면 모든 실행이다. -->
{#snippet lessonFields(l: Lesson | null)}
  <TextArea label="글" name="text" required rows={2} maxlength={x.lesson_limits.text} value={l?.text ?? ''} help={textHelp} />
  <TextField label="낱말" name="words" autocomplete="off" value={l?.words_value ?? ''} help={wordsHelp} />
  <FieldSet legend="실행 종류" help="하나도 고르지 않으면 모든 실행에 싣습니다.">
    <!-- 체크 칸의 가리킴 번짐이 양옆으로 0.5rem씩 나오므로, 나란한 칸은 1rem(gap 4) 이상 띄워야 겹치지 않는다. -->
    <Cluster gap={4}>
      {#each x.lesson_runs as r}
        <CheckField name={r.name} value="on" label={r.label} checked={l ? l.runs.includes(r.value) : false} />
      {/each}
    </Cluster>
  </FieldSet>
{/snippet}

<!-- 바뀐 교훈 한 줄: 바뀐 일 이름표·바뀐 뒤 상태 이름표·바뀐 뒤의 글 -->
{#snippet changeHead(c: Change)}
  <Badge tone={c.tone}>{c.action_label}</Badge>
  <Badge plain>{c.status_label}</Badge>
  <span>{c.text}</span>
{/snippet}

<Page title="꿈" desc="밤마다 Lucia가 하는 정리입니다. 기한이 지난 기록을 지우고, 돌아볼 것을 모으고, 하루를 되새겨 기억을 다듬고, 한 일을 일기로 남깁니다.">
  <Jump
    items={[
      ...(x.waiting_total > 0 ? [{ id: 'dream-waiting', label: '확인이 필요한 것', count: x.waiting_total }] : []),
      { id: 'dream-diary', label: '꿈 일기' },
      { id: 'dream-lessons', label: '교훈', count: x.lessons.length },
      { id: 'dream-ops', label: '밤마다의 연산' },
      { id: 'dream-suggestions-decided', label: '정해진 제안' },
      { id: 'dream-review', label: '돌아볼 것', count: x.review.length },
      { id: 'dream-settings', label: '설정' },
    ]}
  />
  <!-- 보류·물어보기가 없고 열린 제안만 있어도 보인다(waiting_total). 아침 묶음 카드의 "하나씩 보기"가 이 구역(#dream-waiting)을 가리킨다. -->
  {#if x.waiting_total > 0}
    <Section id="dream-waiting" title="확인이 필요한 것" icon="bell" tone="warn" hint={`${x.waiting_total}건`}>
      {#snippet lead()}{x.waiting_note}{/snippet}
      {#if x.waiting.length > 0}
        <Board min="lg">
          {#each x.waiting as w (w.id)}
            <Tile tone={w.tone}>
              {#snippet heading()}{@render opHead(w)}{/snippet}
              {w.question ?? w.reason ?? ''}
              {#snippet detail()}
                {@render opBody(w, w.question, waitingMeta(w))}
                <Cluster>
                  {#if w.apply_action}<PostButton action={w.apply_action} variant="primary" icon="check">적용</PostButton>{/if}
                  <PostButton action={w.dismiss_action}>{w.dismiss_label}</PostButton>
                </Cluster>
              {/snippet}
            </Tile>
          {/each}
        </Board>
      {/if}
      {#if x.suggestions.length > 0}
        <h3>{x.suggestions_count}</h3>
        <Board min="lg">
          {#each x.suggestions as s (s.id)}
            <Tile tone={s.tone}>
              {#snippet heading()}
                <Badge tone={s.tone}>{s.kind_label}</Badge>
                <span>{s.title}</span>
              {/snippet}
              {s.detail}
              {#snippet detail()}
                <Text size="sm" block>{s.detail}</Text>
                <Text size="sm" tone="muted" block>{s.note}</Text>
                <Text size="sm" tone="muted" block>{suggestionMeta(s)}</Text>
                <Cluster>
                  {#if s.apply_action}<PostButton action={s.apply_action} variant="primary" icon="check">{s.apply_label}</PostButton>{/if}
                  <PostButton action={s.skip_action}>{s.skip_label}</PostButton>
                </Cluster>
              {/snippet}
            </Tile>
          {/each}
        </Board>
        <Text size="sm" tone="muted" block>{x.suggestions_note}</Text>
      {/if}
      <Text size="sm" tone="muted" block>{x.bundle_note}</Text>
      {#if x.suggestions.length > 0}
        <Disclosure summary="제안의 종류와 [진행]이 하는 일">
          <ul>
            {#each x.suggestion_rules as r}<li><strong>{r[0]}</strong>{': '}{r[1]}</li>{/each}
          </ul>
        </Disclosure>
      {/if}
    </Section>
  {/if}

  <Section id="dream-diary" title="꿈 일기" icon="moon" hint={x.schedule}>
    {#snippet end()}<PostButton action="/dreams/run" icon="refresh">지금 꾸기</PostButton>{/snippet}
    {#snippet lead()}청소와 돌아볼 것은 모델을 쓰지 않고, 되새김과 기억 통합은 밤 예산 안에서 모델을 씁니다. "지금 꾸기"는 꺼져 있어도, 이 밤에 이미 꾸었어도 한 번 더 돕니다.{/snippet}
    {#if !x.enabled}
      <Callout tone="info">꿈이 꺼져 있습니다. 밤에는 돌지 않습니다.</Callout>
    {/if}
    <LastRun run={x.last_dream} />
    {#if x.nights.length === 0}
      <Empty icon="moon">아직 꾼 꿈이 없습니다.</Empty>
    {:else}
      <Table head={['밤', '시작', '걸린 시간', '비용', '결과', '정리한 줄', '돌아볼 것']} num={[0, 1, 2, 3, 5, 6]} caption="밤마다의 꿈">
        {#each x.nights as n}
          <Row>
            <Cell main num>{n.night}</Cell>
            <Cell num>{n.started}</Cell>
            <Cell num>{n.took}</Cell>
            <Cell num>{n.cost}</Cell>
            <Cell>
              <Badge tone={n.tone} plain>{n.ok ? '끝남' : '문제 있음'}</Badge>
              {#if n.pending}<Text size="sm" block tone="warn">{n.pending_label}</Text>{/if}
              {#each n.stages as s}
                <Text size="sm" block><Badge tone={s.tone} plain>{s.state_label}</Badge>{' '}{s.label}{': '}{s.text}</Text>
              {/each}
              {#if n.removed.length > 0}
                <Text size="sm" block tone="muted">{n.removed.map((r) => `${r.label} ${r.count}`).join(', ')}</Text>
              {/if}
              {#if n.note}<Text size="sm" block tone="muted">{n.note}</Text>{/if}
            </Cell>
            <Cell num>{n.removed_total}</Cell>
            <Cell num>{n.review_count}</Cell>
          </Row>
        {/each}
      </Table>
    {/if}
    <Disclosure summary="단계마다 하는 일">
      <ul>
        {#each x.stage_rules as r (r.key)}<li><strong>{r.label}</strong>{': '}{r.text}</li>{/each}
      </ul>
    </Disclosure>
  </Section>

  <Section id="dream-lessons" title="교훈" icon="spark" hint={x.lessons_count}>
    {#snippet lead()}{x.lessons_note}{/snippet}
    {#if x.lessons.length === 0}
      <Empty icon="spark">쓰는 교훈이 아직 없습니다.</Empty>
    {:else}
      <Board min="lg">
        {#each x.lessons as l (l.id)}
          <Tile tone={l.tone}>
            {#snippet heading()}
              <Badge tone={l.tone}>{l.status_label}</Badge>
              <Badge plain>{l.origin_label}</Badge>
              {#if l.pinned_label}<Badge plain>{l.pinned_label}</Badge>{/if}
              <span>{l.text}</span>
            {/snippet}
            {l.scope_label}
            {#snippet detail()}
              <Text size="sm" tone="muted" block>{l.scope_label}</Text>
              <Text size="sm" tone="muted" block>{evidenceMeta(l)}</Text>
              <Text size="sm" tone="muted" block>{shownMeta(l)}</Text>
              <Text size="sm" tone="muted" block>{`만든 때: ${l.created} · 근거가 더해진 때: ${l.supported}`}</Text>
              {#if l.locked_note}<Text size="sm" block>{l.locked_note}</Text>{/if}
              <Cluster>
                <PostButton action={l.pin_action}>{l.pin_label}</PostButton>
                <PostButton action={l.retire_action}>내리기</PostButton>
              </Cluster>
              <Disclosure summary="고치기" kind="more">
                <ActionForm action={l.edit_action}>
                  {@render lessonFields(l)}
                  <Button type="submit" variant="primary">고치기</Button>
                </ActionForm>
              </Disclosure>
            {/snippet}
          </Tile>
        {/each}
      </Board>
    {/if}
    <Disclosure summary="교훈 더하기" kind="more">
      <ActionForm action={x.lesson_add_action}>
        {@render lessonFields(null)}
        <Button type="submit" variant="primary">교훈 더하기</Button>
      </ActionForm>
    </Disclosure>
    <Disclosure summary={`내린 교훈 ${x.lessons_retired.length}개`}>
      {#if x.lessons_retired.length === 0}
        <Empty>내린 교훈이 없습니다.</Empty>
      {:else}
        <Items>
          {#each x.lessons_retired as l (l.id)}
            <Item>
              {#snippet heading()}
                <Badge plain>{l.status_label}</Badge>
                <Badge plain>{l.origin_label}</Badge>
                <span>{l.text}</span>
              {/snippet}
              <Text size="sm" tone="muted" block>{retiredMeta(l)}</Text>
              {#if l.retire_reason}<Text size="sm" tone="muted" block>{'까닭: '}{l.retire_reason}</Text>{/if}
              {#snippet end()}
                <PostButton action={l.restore_action}>되살리기</PostButton>
              {/snippet}
            </Item>
          {/each}
        </Items>
      {/if}
    </Disclosure>
    <Disclosure summary="밤마다 바뀐 교훈과 정정">
      {#if lessonNights.length === 0}
        <Empty>교훈이 바뀌거나 정정이 나온 밤이 아직 없습니다.</Empty>
      {:else}
        {#each lessonNights as n}
          <h3>{nightHead(n)}</h3>
          {#if n.corrections.length > 0}
            <ul>
              {#each n.corrections as c}<li>{'정정: '}{c}</li>{/each}
            </ul>
          {/if}
          {#if n.lesson_changes.length > 0}
            <Items>
              {#each n.lesson_changes as c}
                <Item>
                  {#snippet heading()}{@render changeHead(c)}{/snippet}
                </Item>
              {/each}
            </Items>
          {/if}
        {/each}
        <Text size="sm" tone="muted" block>이 밤의 교훈을 되돌리려면 아래 "밤마다의 연산"의 "이 밤을 통째로 되돌리기"를 씁니다. 기억과 교훈이 함께 돌아갑니다.</Text>
      {/if}
    </Disclosure>
    <Disclosure summary="교훈의 상태와 규칙">
      <ul>
        {#each x.lesson_rules as r}<li><strong>{r[0]}</strong>{': '}{r[1]}</li>{/each}
      </ul>
    </Disclosure>
  </Section>

  <Section id="dream-ops" title="밤마다의 연산" icon="memory">
    {#snippet lead()}기억 통합이 밤마다 낸 연산입니다. 적용한 것은 그 뒤에 아무도 고치지 않았을 때만 되돌릴 수 있습니다.{/snippet}
    {#if opNights.length === 0}
      <Empty icon="memory">통합이 낸 연산이 아직 없습니다.</Empty>
    {:else}
      {#each opNights as n, i}
        <Disclosure summary={nightTitle(n)} open={i === 0}>
          {#if n.ops.length > 0}
            <Board min="lg">
              {#each n.ops as o}
                <Tile tone={o.tone}>
                  {#snippet heading()}{@render opHead(o)}{/snippet}
                  {o.reason ?? ''}
                  {#snippet detail()}
                    {@render opBody(o, null, opMeta(o))}
                    {#if o.undoable}
                      <Cluster><PostButton action={o.undo_action}>되돌리기</PostButton></Cluster>
                    {/if}
                  {/snippet}
                </Tile>
              {/each}
            </Board>
          {/if}
          {#if n.can_undo}
            <Cluster>
              <Confirm action={n.undo_action} label="이 밤을 통째로 되돌리기" confirmLabel="되돌리기" question={x.undo_note} danger />
            </Cluster>
          {/if}
        </Disclosure>
      {/each}
    {/if}
  </Section>

  <Section id="dream-suggestions-decided" title="정해진 제안" icon="check">
    {#snippet lead()}최근 30일에 진행하거나 넘기거나 기한이 지난 제안입니다. 결과는 다음 밤의 자기 평가가 읽습니다.{/snippet}
    <Disclosure summary={`정해진 제안 ${x.suggestions_decided.length}개`}>
      {#if x.suggestions_decided.length === 0}
        <Empty>정해진 제안이 없습니다.</Empty>
      {:else}
        <Items>
          {#each x.suggestions_decided as d (d.id)}
            <Item>
              {#snippet heading()}
                <Badge tone={d.tone}>{d.status_label}</Badge>
                <Badge plain>{d.kind_label}</Badge>
                <span>{d.title}</span>
              {/snippet}
              {#if d.outcome_note}<Text size="sm" block>{'결과: '}{d.outcome_note}</Text>{/if}
              <Text size="sm" tone="muted" block>{decidedMeta(d)}</Text>
            </Item>
          {/each}
        </Items>
      {/if}
    </Disclosure>
  </Section>

  <Section id="dream-review" title="돌아볼 것" icon="search" hint={x.review_night ? `${x.review_night} 밤` : undefined}>
    {#snippet lead()}오래 그대로인 것을 밤마다 모읍니다. 지우지 않습니다. 정리할지는 가서 보고 정합니다.{/snippet}
    {#if x.review.length === 0}
      <Empty>돌아볼 것이 없습니다.</Empty>
    {:else}
      <Items>
        {#each x.review as r}
          <Item href={r.href} title={r.text}>{r.kind}{' · '}{r.id}</Item>
        {/each}
      </Items>
    {/if}
    <Disclosure summary="무엇을 모으나">
      <ul>
        {#each x.review_rules as r}<li><strong>{r[0]}</strong>{': '}{r[1]}</li>{/each}
      </ul>
    </Disclosure>
  </Section>

  <Section id="dream-settings" title="설정" icon="sliders">
    {#snippet lead()}저장하면 다음 밤부터 적용됩니다. 지운 기록은 되돌릴 수 없어, 첫 청소 전에 저장소 사본을 한 번 떠 둡니다.{/snippet}
    {#if x.broken}
      <Callout tone="warn" title="꿈 설정을 읽지 못했습니다">청소를 하지 않습니다. 아래 값을 확인하고 다시 저장해 주세요.</Callout>
    {/if}
    {#if x.first_backup}
      <Text size="sm" block>{'첫 청소 전의 저장소 사본: '}<code>{x.first_backup}</code></Text>
    {/if}
    <ActionForm action="/dreams/settings">
      <Grid min="lg" gap={4}>
      <FieldSet legend="켜고 끄기">
        <CheckField name="enabled" label="밤마다 꿈꾸기" help={`${x.schedule}에 돕니다.`} checked={x.enabled} />
        <CheckField
          name="cleanup"
          label="청소(기한이 지난 기록 지우기)"
          help="끄면 돌아볼 것만 모으고 지우지 않습니다."
          checked={x.cleanup}
        />
      </FieldSet>
      <FieldSet legend="되새김과 통합">
        <!-- 체크 칸은 꺼지면 오지 않는다. 이 숨은 칸이 있을 때만 오지 않은 되새김·통합을 끈 것으로 읽는다. -->
        <input type="hidden" name="model_stages" value="1" />
        <CheckField
          name="reflect"
          label="되새김(하루 정리를 옮긴 것)"
          help="끄면 되새김 단계를 건너뜁니다."
          checked={x.reflect}
        />
        <CheckField
          name="consolidate"
          label="기억 통합"
          help="끄면 통합 단계를 건너뛰고 연산을 내지 않습니다."
          checked={x.consolidate}
        />
        <Grid min="sm" gap={3}>
          <TextField
            label="밤 예산(달러)"
            type="number"
            name="night_usd"
            min={x.limits.night_usd[0]}
            max={x.limits.night_usd[1]}
            step="0.01"
            required
            value={x.night_usd}
            help={usdHelp}
          />
          <TextField
            label="하룻밤 연산 상한"
            type="number"
            name="max_ops"
            min={x.limits.max_ops[0]}
            max={x.limits.max_ops[1]}
            required
            value={x.max_ops}
            help={opsHelp}
          />
          <TextField
            label="통합에 쓸 모델"
            name="model"
            placeholder="비우면 주 모델"
            autocomplete="off"
            maxlength={x.limits.model}
            value={x.model}
            help={modelHelp}
          />
        </Grid>
        <Disclosure summary="모델 단계의 규칙">
          <ul>
            {#each x.model_rules as r}<li><strong>{r[0]}</strong>{': '}{r[1]}</li>{/each}
          </ul>
        </Disclosure>
      </FieldSet>
      <FieldSet legend="자기 평가">
        <!-- 체크 칸은 꺼지면 오지 않는다. 이 숨은 칸이 있을 때만 오지 않은 자기 평가를 끈 것으로 읽는다(model_stages와 따로). -->
        <input type="hidden" name="evaluate_stage" value="1" />
        <CheckField
          name="evaluate"
          value="on"
          label="자기 평가(교훈 얻기)"
          help="끄면 평가 단계를 건너뛰고 새 교훈을 내지 않습니다. 가설의 기한 내리기와 굳히기는 모델 없이 그대로 합니다. 평가도 위의 밤 예산 안에서, 통합에 쓸 모델로 돕니다."
          checked={x.evaluate}
        />
      </FieldSet>
      <FieldSet legend="내일 준비">
        <!-- 체크 칸은 꺼지면 오지 않는다. 이 숨은 칸이 있을 때만 오지 않은 내일 준비를 끈 것으로 읽는다(evaluate_stage와 같은 꼴). -->
        <input type="hidden" name="tomorrow_stage" value="1" />
        <CheckField name="tomorrow" value="on" label="내일 준비(로그인 점검·유휴 시간 준비)" help={x.tomorrow_note} checked={x.tomorrow} />
      </FieldSet>
      <FieldSet legend="꿈 끝의 압축">
        <!-- 같은 꼴: 숨은 칸 compact_stage가 있을 때만 오지 않은 compact를 끈 것으로 읽는다. -->
        <input type="hidden" name="compact_stage" value="1" />
        <CheckField name="compact" value="on" label="꿈 끝의 압축" help={x.compact_note} checked={x.compact} />
      </FieldSet>
      </Grid>
      <FieldSet legend="기록의 기한(일)" help={daysHelp}>
        <Grid min="sm" gap={3}>
          {#each x.kept as k (k.id)}
            <TextField
              label={k.label}
              type="number"
              name={k.name}
              min={0}
              max={x.limits.days[1]}
              required
              value={k.days}
              help={k.note ? `${k.note} · 기본 ${k.default}일` : `기본 ${k.default}일`}
            />
          {/each}
          <TextField
            label="항목마다 남길 최근 판 수"
            type="number"
            name="keep_revisions"
            min={x.limits.keep_revisions[0]}
            max={x.limits.keep_revisions[1]}
            required
            value={x.keep_revisions}
            help="기억·스킬의 옛 판 가운데 나이와 상관없이 남기는 수입니다."
          />
        </Grid>
      </FieldSet>
      <Button type="submit" variant="primary">저장</Button>
    </ActionForm>
  </Section>
</Page>
