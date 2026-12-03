<script lang="ts">
  import type { PageData, Tone } from '../lib/types';
  import type { ExtraAutonomyAutonomy } from '../lib/types.gen';
  import {
    ActionForm,
    Badge,
    Board,
    Button,
    Callout,
    Cell,
    Cluster,
    Columns,
    Confirm,
    Disclosure,
    Empty,
    FieldSet,
    Grid,
    Item,
    Items,
    Jump,
    KV,
    KVRow,
    Page,
    PostButton,
    Row,
    Section,
    SelectField,
    Stat,
    Table,
    Text,
    TextArea,
    TextField,
    Tile,
  } from '../ui';

  // 자율(결정 0078): 사람 없는 실행이 묻지 않고 해도 되는 것(틀)과, 그렇게 한 쓰기의 기록(자율 장부).
  // 틀(묶음, 항목마다의 수준), 자율 멈춤, 하루 자율 예산, 장부 줄 되돌리기를 여기서 고친다.
  // 의제(뒤에서 챙기기로 한 일)와 스스로 만든 작업(Lucia가 조용히 돌리는 작업: 도는 것 멈추기, 최근 끝난 것)도 여기서 본다.
  // 숙고(Lucia가 스스로 깨어 생각하는 턴: 오늘의 숫자, 기다리는 깨움, 최근 턴과 평가, 설정, 지금 한 번 깨우기)도 여기서 본다.
  // 묻기(A3: 사람 없는 실행이 카드로 묻는 것: 오늘 올린 수, 기다리는 묻기와 답하기, 거절한 것, 카드 예산)도 여기서 본다.
  // 이름과 수준의 글은 모두 서버가 준다(`admin/bounds.rs`, 숙고는 `admin/ponder.rs`).
  // 길어지는 목록(의제, 맡은 구역, 최근에 끝난 작업, 숙고의 턴)은 요약 타일로 늘어놓고 누르면 자세한 것과 단추가 창으로 열린다.
  // 바로 답해야 하는 것(기다리는 묻기)과 짧은 줄(거절한 것, 도는 작업, 기다리는 깨움)은 줄 목록 그대로 둔다.
  let { data }: { data: PageData<ExtraAutonomyAutonomy> } = $props();
  const x = $derived(data.extra);
  const fixed = $derived(x.fixed ?? []);

  // 화면 주소는 서버가 정한다(consts.pages). 모르는 키면 홈으로 둔다.
  const pathOf = (key: string) => data.consts.pages.find((p) => p.key === key)?.path ?? '/';

  // 고르기의 값: 서버가 표시한 것(selected). 틀이 깨졌으면 어느 묶음도 아니라 고르라는 빈 칸을 앞에 둔다.
  const presetOptions = $derived([
    ...(x.presets.some((p) => p.selected) ? [] : [{ value: '', label: '묶음을 고르세요', disabled: true }]),
    ...x.presets.map((p) => ({ value: p.id, label: p.label })),
  ]);
  const presetValue = $derived(x.presets.find((p) => p.selected)?.id ?? '');
  // 묻기(A3): 사람 없는 실행이 카드로 묻는 것. 이름·상태·단추 글과 보일지 말지(always, can_clear, left)는 모두 서버가 준다(`admin/asks.rs`).
  // 비어(null) 올 수 있는 글 칸은 그 줄만 적지 않는다.
  const asks = $derived(x.asks);
  // 예산 폼의 값. 데몬은 늘 싣지만 비어(null) 와도 화면이 죽지 않게 폼만 접는다.
  const budget = $derived(asks.form);
  type AskRow = ExtraAutonomyAutonomy['asks']['pending'][number];
  type RefusalRow = ExtraAutonomyAutonomy['asks']['refusals'][number];
  // 의제: 열린 것은 순서대로, 닫힌 것은 최근 것부터. 이름과 상태의 글·결은 서버가 준다(`admin/bounds.rs`).
  const agenda = $derived(x.agenda);
  type AgendaItem = ExtraAutonomyAutonomy['agenda']['open'][number];
  const toneOf = (t: string): Tone => (['ok', 'warn', 'muted', 'info', 'bad'].includes(t) ? (t as Tone) : 'muted');
  // 맡은 구역(A4): 끝이 없는 목표. 구역 안의 실행에서만 틀보다 넓게 쓰는 덮어쓰기를 구역마다 둔다. 이름·수준·선택지·확인
  // 문구와 시각 글은 모두 서버가 준다(`admin/zones.rs`). 덮어쓰기 폼의 값은 서버가 표시한 것(selected), 없으면 틀대로(빈 값).
  const zones = $derived(x.zones);
  const narrow = $derived(x.narrow);
  type Zone = ExtraAutonomyAutonomy['zones']['items'][number];
  type ZoneRow = Zone['override_form'][number];
  const zoneOptions = (r: ZoneRow) => r.choices.map((c) => ({ value: c.id, label: c.label }));
  const zoneValue = (r: ZoneRow) => r.choices.find((c) => c.selected)?.id ?? '';
  const narrowOptions = [
    { value: '1', label: '켬' },
    { value: '0', label: '끔' },
  ];
  // 스스로 만든 작업: 글 칸은 비어(null) 올 수 있다. 비면 그 줄을 적지 않는다.
  const selfTasks = $derived(x.self_tasks);
  type SelfOpen = ExtraAutonomyAutonomy['self_tasks']['open'][number];
  type SelfRecent = ExtraAutonomyAutonomy['self_tasks']['recent'][number];
  const joined = (...parts: (string | null | undefined)[]) => parts.filter((p) => p).join(' · ');
  // 메모는 줄마다 한 문단이다.
  const lines = (text: string) => text.split('\n').filter((l) => l.trim() !== '');
  // 숙고: 글 칸(깨움 글, 요약, 메모, 말)은 바깥 글이 섞일 수 있어 글로만 넣는다. 비어(null) 올 수 있는 칸은 그 줄만 적지 않는다.
  const ponder = $derived(x.ponder);
  const ps = $derived(ponder.settings);
  type PonderWake = ExtraAutonomyAutonomy['ponder']['waiting'][number];
  type PonderTurn = ExtraAutonomyAutonomy['ponder']['turns'][number];
  // 걸린 초를 "48초", "2분 5초"로. 도는 중이면(null) 적지 않는다.
  const took = (secs: number | null | undefined) =>
    typeof secs === 'number' ? (secs < 60 ? `${secs}초` : `${Math.floor(secs / 60)}분${secs % 60 > 0 ? ` ${secs % 60}초` : ''}`) : '';
  const pairOptions = (pairs: string[][]) => pairs.map((p) => ({ value: p[0], label: p[1] }));
  const choiceOptions = (b: ExtraAutonomyAutonomy['bounds'][number]) => b.choices.map((c) => ({ value: c.id, label: c.label }));
  const choiceValue = (b: ExtraAutonomyAutonomy['bounds'][number]) => b.choices.find((c) => c.selected)?.id ?? '';
</script>

<!-- 열린 의제 하나: 상태·제목, 다음 걸음·까닭·때·깨울 조건·이어진 것, 메모(접어 둠), 순서·닫기 단추 -->
{#snippet agendaItem(i: AgendaItem)}
  <Tile tone={i.tainted ? 'warn' : 'muted'}>
    {#snippet heading()}
      <Badge tone={toneOf(i.status_tone)}>{i.status_label}</Badge>
      <span>{i.title}</span>
    {/snippet}
    {i.next_step ?? i.why ?? ''}
    {#snippet end()}
      {#if i.tainted}<Badge tone="warn" plain>외부 글</Badge>{/if}
      {#if i.review}<span>{'다시 볼 때 '}{i.review}</span>{/if}
    {/snippet}
    {#snippet detail()}
      {#if i.next_step}<p>{'다음 걸음: '}{i.next_step}</p>{/if}
      {#if i.why}<p>{'까닭: '}{i.why}</p>{/if}
      {#if i.review}<p>{'다시 볼 때: '}{i.review}</p>{/if}
      {#if i.wake.length > 0}<p>{'깨울 조건: '}{i.wake.join(' · ')}</p>{/if}
      {#if i.links.length > 0}<p>{'이어진 것: '}{i.links.join(' · ')}</p>{/if}
      {#if i.note}
        <Disclosure summary="메모">
          {#each lines(i.note) as line}<p>{line}</p>{/each}
        </Disclosure>
      {/if}
      <Cluster>
        {#if i.can_up}<PostButton action={`/autonomy/agenda/${i.id}/move`} fields={{ dir: 'up' }}>위로</PostButton>{/if}
        {#if i.can_down}<PostButton action={`/autonomy/agenda/${i.id}/move`} fields={{ dir: 'down' }}>아래로</PostButton>{/if}
        <PostButton action={`/autonomy/agenda/${i.id}/done`} icon="check">끝</PostButton>
        <PostButton action={`/autonomy/agenda/${i.id}/drop`}>접기</PostButton>
        <Text size="sm" tone="muted">{i.origin_label}{' · 업데이트 '}{i.updated}</Text>
      </Cluster>
    {/snippet}
  </Tile>
{/snippet}

<!-- 맡은 구역 하나: 상태·이름, 목적·관심사, 점검 주기와 다음 점검, 지난 7일, 덮어쓰기, 자동으로 좁힌 표시, 최근 기록,
     덮어쓰기 고치기 폼, [지금 점검]·[그만 맡기기] -->
{#snippet zoneItem(z: Zone)}
  {@const meta = joined(z.review_every, z.next_review ? `다음 점검 ${z.next_review}` : '')}
  <Tile tone="info">
    {#snippet heading()}
      <Badge tone="info">{z.status_label}</Badge>
      <span>{z.title}</span>
    {/snippet}
    {z.purpose ?? ''}
    {#snippet end()}
      {#if z.next_review}<span>{'다음 점검 '}{z.next_review}</span>{/if}
      {#if z.overrides.length > 0}<Badge tone="warn" plain>{`덮어쓰기 ${z.overrides.length}`}</Badge>{/if}
    {/snippet}
    {#snippet detail()}
    {#if z.purpose}<p>{'목적: '}{z.purpose}</p>{/if}
    {#if z.interests.length > 0}<p>{'관심사: '}{z.interests.join(' · ')}</p>{/if}
    {#if meta}<Text size="sm" tone="muted" block>{meta}</Text>{/if}
    {#if z.week}<Text size="sm" tone="muted" block>{z.week}</Text>{/if}
    {#if z.overrides.length === 0}
      <Text size="sm" tone="muted" block>덮어쓰기 없음(모두 틀대로)</Text>
    {:else}
      {#each z.overrides as o}
        <p>{o.label}{': '}{o.global ?? '–'}{' → '}<Badge tone="warn" plain>{o.level}</Badge></p>
      {/each}
    {/if}
    {#each z.narrowed as n}<Text size="sm" block>{n}</Text>{/each}
    {#if z.log.length > 0}
      <Disclosure summary="최근 기록">
        {#each z.log as l}<p>{l.at}{' · '}{l.text}</p>{/each}
      </Disclosure>
    {/if}
    {#if z.override_form.length > 0}
      <Disclosure summary="덮어쓰기 고치기">
        <ActionForm action={`/autonomy/zones/${z.id}/overrides`}>
          <Grid min="sm" gap={3}>
            {#each z.override_form as r}
              <SelectField label={r.label} name={r.item} options={zoneOptions(r)} value={zoneValue(r)} />
            {/each}
          </Grid>
          <Button type="submit" variant="primary">덮어쓰기 저장</Button>
        </ActionForm>
      </Disclosure>
    {/if}
      <Cluster gap={2}>
        <Confirm action={`/autonomy/zones/${z.id}/review`} label="지금 점검" question={z.review_question} confirmLabel="점검" />
        <Confirm action={`/autonomy/zones/${z.id}/close`} label="그만 맡기기" question={z.close_question} confirmLabel="그만 맡기기" danger />
      </Cluster>
    {/snippet}
  </Tile>
{/snippet}

<!-- 도는 작업 하나: 상태·제목, 계기, 만든 갈래와 시작한 때, [멈추기] -->
{#snippet selfOpen(t: SelfOpen)}
  <Item>
    {#snippet heading()}
      <Badge tone={toneOf(t.status_tone)}>{t.status_label}</Badge>
      <span>{t.title}</span>
    {/snippet}
    {#if t.cause}<p>{'계기: '}{t.cause}</p>{/if}
    {@const meta = joined(t.source_label, t.started)}
    {#if meta}<Text size="sm" tone="muted" block>{meta}</Text>{/if}
    {#snippet end()}
      {#if t.can_stop}<PostButton action={`/autonomy/tasks/${t.id}/stop`}>멈추기</PostButton>{/if}
    {/snippet}
  </Item>
{/snippet}

<!-- 최근 끝난 작업 하나: 상태·제목, 계기, 결과(길 수 있다: 줄마다 한 문단), 끝난 때·비용·걸린 시간 -->
{#snippet selfRecent(t: SelfRecent)}
  {@const meta = joined(t.finished, t.cost, t.minutes)}
  <Tile tone={t.tainted ? 'warn' : 'muted'}>
    {#snippet heading()}
      <Badge tone={toneOf(t.status_tone)}>{t.status_label}</Badge>
      <span>{t.title}</span>
    {/snippet}
    {lines(t.result ?? '')[0] ?? t.cause ?? ''}
    {#snippet end()}
      {#if t.tainted}<Badge tone="warn" plain>외부 글</Badge>{/if}
      {#if meta}<span>{meta}</span>{/if}
    {/snippet}
    {#snippet detail()}
      {#if t.cause}<p>{'계기: '}{t.cause}</p>{/if}
      {#each lines(t.result ?? '') as line, n}<p>{n === 0 ? '결과: ' : ''}{line}</p>{/each}
      {#if meta}<Text size="sm" tone="muted" block>{meta}</Text>{/if}
    {/snippet}
  </Tile>
{/snippet}

<!-- 기다리는 깨움 하나: 종류 이름표·글, 들어온 때, 급함 표시 -->
{#snippet ponderWake(w: PonderWake)}
  <Item>
    {#snippet heading()}
      <Badge plain>{w.kind_label ?? ''}</Badge>
      <span>{w.text ?? ''}</span>
    {/snippet}
    {#if w.at}<Text size="sm" tone="muted" block>{'들어온 때: '}{w.at}</Text>{/if}
    {#snippet end()}
      {#if w.urgent}<Badge tone="warn">급함</Badge>{/if}
    {/snippet}
  </Item>
{/snippet}

<!-- 숙고 턴 하나: 결과·시작한 때, 깨운 것들, 요약(Lucia의 생각 기록), 건 말과 전달 상태, 정한 다음 때, 걸린 시간·비용, 평가와 평가 단추 -->
{#snippet ponderTurn(t: PonderTurn)}
  {@const meta = joined(took(t.secs), t.cost)}
  <Tile id={`ponder-turn-${t.id}`} wide>
    {#snippet heading()}
      <Badge plain>{t.outcome_label ?? ''}</Badge>
      <span>{t.at ?? ''}</span>
    {/snippet}
    {t.summary ?? ''}
    {#snippet end()}
      {#if t.label_text}<Badge tone="info" plain>{t.label_text}</Badge>{/if}
      {#if t.said.length > 0}<span>{`건 말 ${t.said.length}`}</span>{/if}
      {#if meta}<span>{meta}</span>{/if}
    {/snippet}
    {#snippet detail()}
      {#each t.woke as w, n}<p>{n === 0 ? '깨운 것: ' : ''}{joined(w.kind_label, w.text)}</p>{/each}
      {#if t.summary}<p>{'요약: '}{t.summary}</p>{/if}
      {#each t.said as s}<p>{'건 말: '}{s.text ?? ''}{s.delivery_label ? ` (${s.delivery_label})` : ''}</p>{/each}
      {#if t.next}<p>{'정한 다음 때: '}{t.next}</p>{/if}
      {#if meta}<Text size="sm" tone="muted" block>{meta}</Text>{/if}
      {#if t.can_label}
        <Cluster>
          <Text size="sm" tone="muted">이 판단은</Text>
          {#each ponder.labels as l}
            <PostButton action={`/autonomy/ponder/${t.id}/label`} fields={{ label: l.value }} variant={t.label === l.value ? 'primary' : 'default'}>
              {l.label}
            </PostButton>
          {/each}
          {#if t.label}
            <PostButton action={`/autonomy/ponder/${t.id}/label`} fields={{ label: '' }} variant="ghost">평가 떼기</PostButton>
          {/if}
        </Cluster>
      {/if}
    {/snippet}
  </Tile>
{/snippet}

<!-- 기다리는 묻기 하나: 상태·카드 종류·요약, 항목·계기·때, 외부 글 안내, [이번만]·[앞으로]·[안 됨] -->
{#snippet askRow(a: AskRow)}
  {@const meta = joined(a.at ? `청한 때 ${a.at}` : '', a.expires ? `${a.expires}까지 답이 없으면 닫힘` : '')}
  <Tile tone={a.tainted ? 'warn' : toneOf(a.state_tone)}>
    {#snippet heading()}
      <Badge tone={toneOf(a.state_tone)}>{a.state_label ?? ''}</Badge>
      <Badge plain>{a.kind_label ?? ''}</Badge>
      <span>{a.summary ?? ''}</span>
    {/snippet}
    {a.what ?? a.cause ?? ''}
    {#snippet end()}
      {#if a.tainted}<Badge tone="warn" plain>외부 글</Badge>{/if}
      {#if a.expires}<span>{a.expires}{'까지'}</span>{/if}
    {/snippet}
    {#snippet detail()}
      {#if a.what}<p>{'항목: '}{a.what}</p>{/if}
      {#if a.cause}<p>{'계기: '}{a.cause}</p>{/if}
      {#if meta}<Text size="sm" tone="muted" block>{meta}</Text>{/if}
      {#if a.tainted && a.tainted_note}<Text size="sm" block>{a.tainted_note}</Text>{/if}
      <Cluster>
        <PostButton action={`/autonomy/asks/${a.id}/once`} variant="primary">{a.once_label ?? ''}</PostButton>
        {#if a.always}
          <PostButton action={`/autonomy/asks/${a.id}/always`}>{a.always_label ?? ''}</PostButton>
        {/if}
        <PostButton action={`/autonomy/asks/${a.id}/deny`} variant="ghost-danger">{a.deny_label ?? ''}</PostButton>
      </Cluster>
      {#if a.always && a.always_note}<Text size="sm" tone="muted" block>{a.always_note}</Text>{/if}
    {/snippet}
  </Tile>
{/snippet}

<!-- 거절한 것 하나: 항목·요약, 청한 도구·거절한 때, 다시 묻지 않는 끝(상태 글), [지우기] -->
{#snippet refusalRow(r: RefusalRow)}
  {@const meta = joined(r.tool, r.at ? `거절한 때 ${r.at}` : '')}
  <Tile>
    {#snippet heading()}
      <Badge tone={r.active ? 'info' : 'muted'} plain>{r.state_label ?? ''}</Badge>
      <span>{r.what ?? ''}</span>
    {/snippet}
    {r.summary ?? ''}
    {#snippet end()}
      {#if r.at}<span>{'거절한 때 '}{r.at}</span>{/if}
    {/snippet}
    {#snippet detail()}
      {#if r.summary}<p>{r.summary}</p>{/if}
      {#if meta}<Text size="sm" tone="muted" block>{meta}</Text>{/if}
      {#if r.can_clear}
        <Cluster>
          <PostButton action={`/autonomy/asks/refusals/${r.id}/clear`} icon="trash" variant="ghost-danger">지우기</PostButton>
        </Cluster>
      {/if}
    {/snippet}
  </Tile>
{/snippet}

<Page title="자율" desc="Lucia가 사람 없이 돌 때 묻지 않고 해도 되는 일의 틀과, 그렇게 한 일의 기록을 봅니다.">
  <Jump
    items={[
      { id: 'asks', label: '묻기', count: asks.pending.length },
      { id: 'agenda', label: '의제', count: agenda.open.length },
      { id: 'zones', label: '맡은 구역', count: zones.items.length },
      { id: 'self-tasks', label: '스스로 만든 작업', count: selfTasks.open.length },
      { id: 'ponder', label: '숙고' },
      { id: 'bounds', label: '틀' },
      { id: 'ledger', label: '자율 장부', count: x.ledger.length },
    ]}
  />
  <Columns>
    <Section id="pause" title="자율 멈춤" icon="lock">
      {#snippet end()}<Badge tone={x.paused ? 'warn' : 'ok'}>{x.paused ? '멈춤' : '켜짐'}</Badge>{/snippet}
      {#if x.paused}
        <Callout tone="warn" title="자율이 멈춰 있습니다">
          스스로 시작하는 일과 그 실행의 쓰기를 하지 않습니다. 자율로 둔 애드온 도구는 카드로 돌아갑니다.
          채팅, 브리핑, 후속 조치, 맡긴 작업, 말 걸기는 그대로 돕니다.
        </Callout>
        <PostButton action="/autonomy/pause" fields={{ on: '0' }} variant="primary" size="md">다시 켜기</PostButton>
      {:else}
        <Text block>
          Lucia가 스스로 시작하는 일과 그 실행의 쓰기를 한꺼번에 세웁니다. 채팅, 브리핑, 후속 조치, 맡긴 작업, 말 걸기는 그대로 돕니다.
          언제든 다시 켤 수 있습니다.
        </Text>
        <PostButton action="/autonomy/pause" fields={{ on: '1' }} size="md">자율 멈춤</PostButton>
      {/if}
    </Section>

    <Section id="budget" title="하루 자율 예산" icon="sliders" hint={`${x.budget.spent} / ${x.budget.cap}`}>
      {#snippet lead()}Lucia가 스스로 시작한 일에 오늘 쓴 비용을 셉니다. 사용자가 시킨 일은 세지 않습니다. 자정에 다시 셉니다.{/snippet}
      {#if !x.budget.left}
        <Callout tone="warn" title="오늘 예산을 다 썼습니다">
          스스로 시작하는 일은 오늘 더 하지 않습니다. 사용자가 시킨 일은 그대로 돕니다.
        </Callout>
      {/if}
      <ActionForm action="/autonomy/budget">
        <TextField
          label="하루 상한(달러)"
          name="daily_usd"
          inputmode="decimal"
          value={x.budget.cap_value}
          width="sm"
          help={`0이면 상한 없음, 비우면 기본값(${x.budget.default})입니다.`}
        />
        <Button type="submit" variant="primary">저장</Button>
      </ActionForm>
    </Section>

  <Section id="counts" title="항목별 건수" icon="activity" hint={`최근 ${x.count_days}일`}>
      {#if x.counts.length === 0}
        <Empty>이 기간에 사람 없이 한 쓰기가 없습니다.</Empty>
      {:else}
        <Table head={['무엇', '한 수', '되돌린 수']} num={[1, 2]} caption="항목마다 한 수와 되돌린 수">
          {#each x.counts as c (c.id)}
            <Row>
              <Cell main>{c.what}</Cell>
              <Cell num>{c.done}</Cell>
              <Cell num>{c.undone}</Cell>
            </Row>
          {/each}
        </Table>
      {/if}
    </Section>
  </Columns>

  <Section id="asks" title="묻기" icon="bell" hint={asks.today_label}>
    {#snippet lead()}틀에서 "묻기"로 둔 일을 사람 없는 실행이 하려 할 때 올리는 확인 카드입니다. 카드는 하루와 실행마다 올릴 수 있는 수가 정해져 있어, 넘으면 미뤘다가 다음 날 오래된 것부터 올립니다. 여기서도 카드와 같이 답할 수 있습니다.{/snippet}
    {#if !asks.left}
      <Callout tone="warn" title="오늘 올릴 수 있는 카드를 다 썼습니다">
        {asks.deferred_count > 0 ? `새로 묻는 일은 미뤄 두었다가 다음 날 오래된 것부터 올립니다. 지금 미뤄 둔 묻기가 ${asks.deferred_count}건 있습니다.` : '새로 묻는 일은 미뤄 두었다가 다음 날 오래된 것부터 올립니다.'}
        미룬 일도 아래에서 바로 답할 수 있습니다.
      </Callout>
    {/if}
    <h3>기다리는 묻기</h3>
    {#if asks.pending.length === 0}
      <Empty icon="bell">기다리는 묻기가 없습니다.</Empty>
    {:else}
      <Board min="lg">
        {#each asks.pending as a (a.id)}
          {@render askRow(a)}
        {/each}
      </Board>
    {/if}
    <h3>거절한 것</h3>
    <Text block>{`거절한 일은 ${asks.refusal_days}일 동안 같은 일을 카드 없이 거절합니다. 지우면 다시 물어도 됩니다.`}</Text>
    {#if asks.refusals.length === 0}
      <Empty icon="shield">거절한 일이 없습니다.</Empty>
    {:else}
      <Board min="lg">
        {#each asks.refusals as r (r.id)}
          {@render refusalRow(r)}
        {/each}
      </Board>
    {/if}
    <h3>카드 예산</h3>
    {#if budget}
      <ActionForm action="/autonomy/asks/budget">
        <Grid min="sm" gap={3}>
          <TextField
            label="실행 하나에 올릴 카드 수"
            type="number"
            name="per_run"
            min={budget.per_run_min}
            max={budget.per_run_max}
            value={budget.per_run}
            help={budget.per_run_help}
          />
          <TextField
            label="하루에 올릴 카드 수"
            type="number"
            name="per_day"
            min={budget.per_day_min}
            max={budget.per_day_max}
            value={budget.per_day}
            help={budget.per_day_help}
          />
        </Grid>
        <Button type="submit" variant="primary">저장</Button>
      </ActionForm>
    {/if}
  </Section>

  <Section id="agenda" title="의제" icon="list" hint={`${agenda.count} / ${agenda.limit}`}>
    {#snippet lead()}Lucia가 뒤에서 챙기기로 한 일, 나중에 이어서 할 일의 목록입니다. Lucia가 대화나 사람 없는 실행에서 스스로 넣고 닫습니다. 여기서 직접 넣거나 순서를 바꾸고 닫을 수 있습니다.{/snippet}
    {#if agenda.count >= agenda.limit}
      <Callout tone="warn">{`의제가 가득 찼습니다(${agenda.limit}개). 끝난 것을 닫거나 접어야 새로 넣을 수 있습니다.`}</Callout>
    {/if}
    {#if agenda.open.length === 0}
      <Empty icon="list">아직 의제가 없습니다. Lucia가 뒤에서 챙기기로 한 일이 여기에 쌓입니다.</Empty>
    {:else}
      <Board min="lg">
        {#each agenda.open as i (i.id)}
          {@render agendaItem(i)}
        {/each}
      </Board>
    {/if}
    {#if agenda.closed.length > 0}
      <Disclosure summary="닫힌 의제">
        <Items>
          {#each agenda.closed as c (c.id)}
            <Item title={c.title}>
              {c.status_label}{' · '}{c.closed}
              {#snippet end()}
                <PostButton action={`/autonomy/agenda/${c.id}/delete`} icon="trash" variant="ghost-danger">지우기</PostButton>
              {/snippet}
            </Item>
          {/each}
        </Items>
      </Disclosure>
    {/if}
    <h3>의제 넣기</h3>
    <ActionForm action="/autonomy/agenda">
      <Grid min="md" gap={3}>
        <TextField label="하려는 일" name="title" required />
        <TextField label="다음 걸음" name="next_step" />
        <TextField label="까닭" name="why" />
      </Grid>
      <Button type="submit" variant="primary">의제에 넣기</Button>
    </ActionForm>
  </Section>

  <Section id="zones" title="맡은 구역" icon="flag" hint={`목표·구역 ${zones.open_goals} / ${zones.limit}`}>
    {#snippet lead()}{zones.about}{/snippet}
    {#if zones.inactive}
      <Callout tone="info">{zones.inactive}</Callout>
    {/if}
    {#if zones.items.length === 0}
      <Empty icon="flag">아직 맡긴 구역이 없습니다.</Empty>
    {:else}
      <Board min="lg">
        {#each zones.items as z (z.id)}
          {@render zoneItem(z)}
        {/each}
      </Board>
    {/if}
    <h3>구역 맡기기</h3>
    {#if zones.can_create}
      <ActionForm action="/autonomy/zones">
        <Grid min="md" gap={3}>
          <TextField label="이름" name="title" required />
          <TextField label="목적" name="purpose" />
        </Grid>
        <TextArea label="관심사" name="interests" rows={3} help="줄마다 하나씩 적습니다." />
        <TextField
          label="점검 주기(시간)"
          type="number"
          name="review_every_hours"
          min={zones.create.review_min}
          max={zones.create.review_max}
          value={zones.create.review_default}
          width="sm"
          help={`비우면 기본값(${zones.create.review_default}시간)입니다.`}
        />
        <Button type="submit" variant="primary">구역 맡기기</Button>
      </ActionForm>
    {:else}
      <Callout tone="warn">{`목표와 구역이 가득 찼습니다(${zones.limit}개). 끝난 목표를 닫거나 구역을 그만 맡겨야 새로 맡길 수 있습니다.`}</Callout>
    {/if}
  </Section>

  <Section id="self-tasks" title="스스로 만든 작업" icon="tasks" hint={`오늘 ${selfTasks.today}개 / 하루 ${selfTasks.limits.daily}`}>
    {#snippet lead()}Lucia가 스스로 만들어 뒤에서 조용히 돌리는 작업입니다. 스레드·진행 알림·완료 카드 없이 돌고, 결과는 Lucia의 다음 대화와 브리핑의 맥락으로 돌아옵니다. 한 작업은 {selfTasks.limits.minutes}·{selfTasks.limits.usd}까지, 동시에 {selfTasks.limits.open}까지입니다. 사용자가 맡긴 작업은 "<a href={`${pathOf('work')}#tasks`}>맡은 작업</a>"에 있습니다.{/snippet}
    {#if selfTasks.open.length === 0 && selfTasks.recent.length === 0}
      <Empty icon="tasks">아직 스스로 만든 작업이 없습니다.</Empty>
    {/if}
    {#if selfTasks.open.length > 0}
      <Items>
        {#each selfTasks.open as t (t.id)}
          {@render selfOpen(t)}
        {/each}
      </Items>
    {/if}
    {#if selfTasks.recent.length > 0}
      <h3>최근에 끝난 것</h3>
      <Board rows>
        {#each selfTasks.recent as t (t.id)}
          {@render selfRecent(t)}
        {/each}
      </Board>
    {/if}
  </Section>

  <Section id="ponder" title="숙고" icon="bulb" hint={`오늘 ${ponder.today.turns} / ${ponder.today.turn_limit}`}>
    {#snippet end()}<Badge tone={ponder.on ? 'ok' : 'muted'}>{ponder.on ? '켜짐' : '꺼짐'}</Badge>{/snippet}
    {#snippet lead()}Lucia가 스스로 깨어 생각하는 턴입니다. 의제를 고치고, 작은 일을 하고, 조용한 작업을 시작하고, 먼저 말을 걸고, 다음에 깰 때를 정합니다. 생각 틱의 문지기(<a href={pathOf('thinking')}>생각</a> 화면)와 하루의 마디, Lucia가 스스로 정한 때가 깨웁니다.{/snippet}
    {#if !ponder.on}
      <Callout tone="info" title="숙고가 꺼져 있습니다">{ps.mode_label}{'. 아래 설정에서 모드를 켜면 깨울 일이 생길 때 깨어납니다.'}</Callout>
    {/if}
    <Grid min="xs" gap={3} stretch>
      <Stat label="오늘 턴" value={`${ponder.today.turns} / ${ponder.today.turn_limit}`} />
      <Stat label="오늘 먼저 건 말" value={`${ponder.today.says} / ${ponder.today.say_limit}`} />
      <Stat label="오늘 쓴 비용" value={ponder.today.cost ?? ''} />
      {#if ponder.next}
        <Stat label="다음에 깰 때" value={ponder.next.at ?? ''}>{ponder.next.why ?? ''}</Stat>
      {:else}
        <Stat label="다음에 깰 때" value="정해 둔 때 없음" />
      {/if}
    </Grid>
    <KV>
      <KVRow label="모드">{ps.mode_label}</KVRow>
      <KVRow label="세션">{ps.session_label}</KVRow>
      <KVRow label="말 걸기">{ps.talk_label}</KVRow>
      <KVRow label="모델">{ps.model_label}</KVRow>
    </KV>
    {#if ponder.backoff_label}
      <Callout tone="info" title="깨우는 간격을 늘렸습니다">{ponder.backoff_label}</Callout>
    {/if}
    {#if lines(ponder.note ?? '').length > 0}
      <h3>Lucia의 메모</h3>
      {#each lines(ponder.note ?? '') as line}<Text block>{line}</Text>{/each}
    {/if}
    <Cluster>
      {#if ponder.on}
        <PostButton action="/autonomy/ponder/wake" icon="bell">지금 한 번 깨우기</PostButton>
        <Text size="sm" tone="muted">직접 깨움 하나를 넣습니다. 1분 안에 한 턴을 돕니다.</Text>
      {:else}
        <Text size="sm" tone="muted">숙고가 꺼져 있어 깨울 수 없습니다. 아래 설정에서 모드를 켠 뒤에 누릅니다.</Text>
      {/if}
    </Cluster>

    <h3>기다리는 깨움</h3>
    {#if ponder.waiting.length === 0}
      <Empty icon="bell">기다리는 깨움이 없습니다.</Empty>
    {:else}
      <Items>
        {#each ponder.waiting as w}
          {@render ponderWake(w)}
        {/each}
      </Items>
    {/if}

    <h3>최근 턴</h3>
    {#if ponder.turns.length === 0}
      <Empty icon="bulb">아직 돈 턴이 없습니다.</Empty>
    {:else}
      <Board rows>
        {#each ponder.turns as t (t.id)}
          {@render ponderTurn(t)}
        {/each}
      </Board>
    {/if}

    <h3>숙고 설정</h3>
    <ActionForm action="/autonomy/ponder/settings">
      <Grid min="sm" gap={3}>
        <SelectField label="모드" name="mode" options={pairOptions(ps.choices.mode)} value={ps.mode} help="꺼져 있으면 깨움을 쌓지도, 턴을 돌지도 않습니다." />
        <SelectField label="세션" name="session" options={pairOptions(ps.choices.session)} value={ps.session} />
        <SelectField label="말 걸기 성향" name="talk" options={pairOptions(ps.choices.talk)} value={ps.talk} help="하루에 먼저 거는 말의 횟수를 정합니다." />
      </Grid>
      <FieldSet legend="한도와 간격">
        <Grid min="xs" gap={3}>
          <TextField
            label="하루 턴 상한"
            type="number"
            name="daily_turns"
            min={ps.ranges.daily_turns[0]}
            max={ps.ranges.daily_turns[1]}
            required
            value={ps.daily_turns}
            help="하루에 도는 턴의 상한입니다."
          />
          <TextField
            label="한 턴 비용(달러)"
            type="number"
            name="turn_usd"
            min={ps.ranges.turn_usd[0]}
            max={ps.ranges.turn_usd[1]}
            step="0.01"
            required
            value={ps.turn_usd}
            help="한 턴이 쓸 수 있는 비용의 상한입니다."
          />
          <TextField
            label="모으는 시간(분)"
            type="number"
            name="batch_minutes"
            min={ps.ranges.batch_minutes[0]}
            max={ps.ranges.batch_minutes[1]}
            required
            value={ps.batch_minutes}
            help="급하지 않은 계기를 이만큼 모았다가 한 번에 깨웁니다."
          />
          <TextField
            label="말 사이(분)"
            type="number"
            name="gap_minutes"
            min={ps.ranges.gap_minutes[0]}
            max={ps.ranges.gap_minutes[1]}
            required
            value={ps.gap_minutes}
            help="먼저 건 말과 말 사이의 간격입니다."
          />
        </Grid>
      </FieldSet>
      <Grid min="sm" gap={3}>
        <TextField
          label="오후의 마디"
          name="afternoon"
          placeholder="예: 14:00"
          inputmode="numeric"
          required
          value={ps.afternoon}
          help="하루의 오후 마디가 도는 때입니다(HH:MM). 17시 뒤에는 건너뜁니다."
        />
        <TextField
          label="숙고에 쓸 모델"
          name="model"
          placeholder="비우면 주 모델"
          value={ps.model}
          help="비우면 주 모델(대화와 같음)을 씁니다. 영문·숫자와 - _ . : [ ]만 쓸 수 있습니다."
        />
      </Grid>
      <Button type="submit" variant="primary">저장</Button>
    </ActionForm>
  </Section>

  <Section id="bounds" title="틀" icon="shield" hint={`묶음: ${x.preset}`}>
    {#snippet lead()}사람이 대화 중일 때는 틀이 아니라 지금 규칙(등급, 권한 모드, 승인 카드)을 따릅니다. 묶음을 고르면 한꺼번에, 항목마다 고르면 그 항목만 바뀝니다.{/snippet}
    {#if x.broken}
      <Callout tone="warn" title="틀 설정을 읽지 못했습니다">모든 항목을 묻기로 다룹니다. 아래에서 묶음을 다시 고르면 항목마다 고칠 수 있습니다.</Callout>
    {/if}
    {#if x.strict}
      <Callout tone="info">
        권한 모드가 엄격이라 모든 항목이 묻기 이하로 내려가 있습니다. 모드는 <a href={pathOf('safety')}>설정</a>에서 바꿉니다.
      </Callout>
    {/if}
    <h3>묶음 고르기</h3>
    <ActionForm action="/autonomy/preset">
      <SelectField
        label="묶음"
        name="preset"
        options={presetOptions}
        value={presetValue}
        required
        width="md"
        help="묶음을 고르면 따로 고친 수준은 그 묶음의 값으로 돌아갑니다."
      >
        {#snippet action()}<Button type="submit">묶음 바꾸기</Button>{/snippet}
      </SelectField>
    </ActionForm>
    <h3>항목마다 고르기</h3>
    <Table head={['영역', '동작', '지금 수준', '지금 하는 방식', '균형 기본값', '가장 넓게', '성질']} caption="틀의 항목과 수준">
      {#each x.bounds as b (b.id)}
        <Row>
          <Cell>{b.area}</Cell>
          <Cell main>
            {b.action}
            {#if b.always}<Text size="sm" tone="muted" block>{'틀과 상관없이 하는 일: '}{b.always}</Text>{/if}
            {#if b.narrowed}<Text size="sm" tone="muted" block>{b.narrowed}</Text>{/if}
          </Cell>
          <Cell>
            {#if b.elsewhere}
              <Text tone="muted">{b.level}</Text>
            {:else}
              <Badge tone={b.tone} plain>{b.level}</Badge>{#if b.lowered}{' 엄격 모드로 내려감'}{/if}
            {/if}
            {#if b.choices.length > 0 && !x.broken}
              <ActionForm action="/autonomy/bounds" inline track={false}>
                <input type="hidden" name="item" value={b.id} />
                <SelectField label={b.label} hideLabel name="level" options={choiceOptions(b)} value={choiceValue(b)} width="sm" />
                <Button type="submit" size="sm">저장</Button>
              </ActionForm>
            {/if}
          </Cell>
          <Cell>{b.now}</Cell>
          <Cell>{b.balanced}</Cell>
          <Cell>{b.widest}</Cell>
          <Cell>{b.nature}</Cell>
        </Row>
      {/each}
    </Table>
    <h3>자동 좁히기</h3>
    <Text block>{narrow.about}</Text>
    <Text size="sm" tone="muted" block>{'지금: '}{narrow.label}</Text>
    <ActionForm action="/autonomy/narrow">
      <Grid min="sm" gap={3}>
        <SelectField label="자동 좁히기" name="on" options={narrowOptions} value={narrow.on ? '1' : '0'} />
        <TextField label="되돌린 횟수" type="number" name="undos" min={narrow.undos_min} max={narrow.undos_max} value={narrow.undos} />
        <TextField label="기간(일)" type="number" name="days" min={narrow.days_min} max={narrow.days_max} value={narrow.days} />
      </Grid>
      <Button type="submit" variant="primary">저장</Button>
    </ActionForm>
    <Disclosure summary="수준의 뜻">
      <ul>
        {#each x.levels as l}<li><strong>{l[0]}</strong>{': '}{l[1]}</li>{/each}
      </ul>
    </Disclosure>
    <Disclosure summary="틀로도 열 수 없는 것">
      <ul>
        {#each fixed as f}<li>{f}</li>{/each}
      </ul>
    </Disclosure>
    <Disclosure summary="항목마다 쓰는 도구" kind="more">
      <ul>
        {#each x.tools as t}<li><strong>{t[0]}</strong>{': '}<code>{t[1]}</code></li>{/each}
      </ul>
      <p>틀이 다루지 않는 쓰기 도구입니다.</p>
      <ul>
        {#each x.outside as t}<li><code>{t[0]}</code>{' · '}{t[1]}{' · '}{t[2]}</li>{/each}
      </ul>
    </Disclosure>
  </Section>

  <Section id="ledger" title="자율 장부" icon="list" hint={`최근 ${x.ledger.length}건`}>
    {#snippet lead()}사람 없는 실행(브리핑, 후속 조치, 루틴, 맡긴 작업)이 묻지 않고 한 쓰기입니다. 카드로 물은 일은 활동의 발송 기록에 남습니다.{/snippet}
    {#if x.ledger.length === 0}
      <Empty icon="list">아직 사람 없이 한 쓰기가 없습니다.</Empty>
    {:else}
      <Table head={['때', '한 일', '무엇', '계기', '수준', '되돌리기']} caption="사람 없는 실행이 묻지 않고 한 쓰기">
        {#each x.ledger as a (a.id)}
          <Row>
            <Cell>{a.at}</Cell>
            <Cell main>
              {a.summary}
              {#if a.zone}<Text size="sm" tone="muted" block>{'구역: '}{a.zone}</Text>{/if}
            </Cell>
            <Cell>{a.what}</Cell>
            <Cell>{a.cause || '–'}</Cell>
            <Cell>{a.level}</Cell>
            <Cell>
              {#if a.undone}
                <Badge tone="muted" plain>{a.undone_note}</Badge>
              {:else if a.undoable}
                <PostButton action={`/autonomy/ledger/${a.id}/undo`}>되돌리기</PostButton>
              {:else}
                –
              {/if}
            </Cell>
          </Row>
        {/each}
      </Table>
    {/if}
  </Section>

</Page>
