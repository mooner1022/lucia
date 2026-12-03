<script lang="ts">
  import type { PageData, Tone } from '../lib/types';
  import type { Snapshot } from '../lib/types.gen';
  import {
    ActionForm,
    Badge,
    Board,
    Button,
    Callout,
    Cell,
    CheckField,
    Cluster,
    CodeBlock,
    Confirm,
    Disclosure,
    Empty,
    Grid,
    Jump,
    KV,
    KVRow,
    Page,
    PostButton,
    Row,
    Section,
    SelectField,
    Table,
    Text,
    TextArea,
    TextField,
    Tile,
    Time,
    TONE_ICON,
  } from '../ui';

  // 애드온(제안 addons.md): 데몬이 격리해 띄우는 바깥 서비스 기능. 설치는 호스트의 명령으로만 하고, 이 화면은 검토·설정·켜기를 맡는다.
  // 애드온 하나가 구역 하나다: 상태와 단추 → 검토 대기 판 → 도구(등급) → 설정 → 비밀 → 로그. 쓰기 처리기는 `/addons/{id}/{동사}` 하나다.
  let { data }: { data: PageData } = $props();
  const addons = $derived(data.snapshot.addons);

  type Addon = Snapshot['addons']['items'][number];
  type Review = NonNullable<Addon['review']>;
  type Tool = Addon['tools'][number];
  type Setting = Addon['settings'][number];

  // 이름은 쓰는 판, 없으면 검토 중인 판의 것이다.
  const nameOf = (a: Addon): string => a.active?.name ?? a.review?.name ?? a.id;
  const aboutOf = (a: Addon): string => a.active?.about ?? a.review?.about ?? '';
  const post = (a: Addon, verb: string): string => `/addons/${a.id}/${verb}`;

  const STATE_TONE: Record<string, Tone> = { running: 'ok', starting: 'info', backoff: 'warn', failed: 'bad', stopped: 'muted' };
  const stateTone = (a: Addon): Tone => STATE_TONE[a.state] ?? 'muted';
  // 구역의 결: 실패는 빨강, 기다리는 중이거나 인증이 실패 중이거나 검토를 기다리는 판이 있으면 노랑.
  const sectionTone = (a: Addon): Tone | undefined =>
    a.state === 'failed' ? 'bad' : a.state === 'backoff' || a.auth === 'failing' || a.review !== null ? 'warn' : undefined;

  // 확인 전이거나 선언이 바뀐 도구는 눈에 띄게, 끈 도구는 흐리게.
  const needsReview = (t: Tool): boolean => t.grade === 'pending' || t.changed;
  const toolTone = (t: Tool): Tone => (needsReview(t) ? 'warn' : t.grade === 'off' ? 'muted' : 'ok');
  // 확인 전인 도구는 고르기 전에 보내지 못하게 빈 칸을 앞에 둔다.
  const gradeOptions = (t: Tool) => {
    const list = t.grades.map((g) => ({ value: g[0], label: g[1] }));
    return t.grade === 'pending' ? [{ value: '', label: '등급 고르기', disabled: true }, ...list] : list;
  };

  const optionsOf = (s: Setting) => s.options.map((o) => ({ value: o[0], label: o[1] }));
  // 설정 칸의 도움말: 설명, 기본값(고르기는 이름으로), 소수 안내.
  const defaultText = (s: Setting): string => {
    if (s.kind === 'toggle') return s.default === 'on' ? '켬' : '끔';
    if (s.kind === 'select') return s.options.find((o) => o[0] === s.default)?.[1] ?? s.default;
    return s.default;
  };
  const helpOf = (s: Setting): string => {
    const parts: string[] = [];
    if (s.about !== '') parts.push(s.about);
    if (s.kind === 'toggle' || s.default !== '') parts.push(`기본값: ${defaultText(s)}.`);
    if (s.kind === 'decimal') parts.push('소수로 적습니다(예: 0.5).');
    return parts.join(' ');
  };
  const labelOf = (s: Setting): string => (s.required ? `${s.label} (필수)` : s.label);

  const jumps = $derived(addons.items.map((a) => ({ id: `addon-${a.id}`, label: nameOf(a) })));
</script>

<!-- 설정 칸 하나: 종류마다 알맞은 입력. 이름은 `s_<이름>`(처리기가 접두어로 가려 받는다). -->
{#snippet settingField(s: Setting)}
  {#if s.kind === 'toggle'}
    <CheckField name={`s_${s.name}`} value="on" checked={s.value === 'on'} label={labelOf(s)} help={helpOf(s)} />
  {:else if s.kind === 'textarea'}
    <TextArea name={`s_${s.name}`} label={labelOf(s)} help={helpOf(s)} rows={3} value={s.value} required={s.required} />
  {:else if s.kind === 'select'}
    <SelectField name={`s_${s.name}`} label={labelOf(s)} help={helpOf(s)} options={optionsOf(s)} value={s.value} />
  {:else if s.kind === 'number'}
    <TextField
      name={`s_${s.name}`}
      label={labelOf(s)}
      help={helpOf(s)}
      type="number"
      step="any"
      min={s.min ?? undefined}
      max={s.max ?? undefined}
      value={s.value}
      required={s.required}
    />
  {:else if s.kind === 'decimal'}
    <TextField name={`s_${s.name}`} label={labelOf(s)} help={helpOf(s)} inputmode="decimal" value={s.value} required={s.required} />
  {:else}
    <TextField name={`s_${s.name}`} label={labelOf(s)} help={helpOf(s)} value={s.value} required={s.required} />
  {/if}
{/snippet}

<!-- 검토를 기다리는 판(첫 설치나 업데이트). 받으면 쓰는 판이 되고, 받지 않으면 지운다. -->
{#snippet reviewPanel(a: Addon, r: Review)}
  <h3>{`검토를 기다리는 판 ${r.version}`}</h3>
  <Callout tone="warn">
    {#if a.active === null}
      처음 설치한 판입니다. 설치 확인을 하기 전에는 켤 수 없고, 도구도 부를 수 없습니다.
    {:else}
      업데이트입니다. 쓰는 판({a.active.version})은 설치 확인을 할 때까지 그대로 쓰입니다.
    {/if}
    아래 내용을 확인한 뒤 받거나 받지 않습니다.
  </Callout>
  <KV>
    <KVRow label="판">{r.version}</KVRow>
    <KVRow label="설치한 때"><Time at={r.installed_at} /></KVRow>
    <KVRow label="해시"><code>{r.hash}</code></KVRow>
    <KVRow label="설치본 위치"><code>{r.dir}</code></KVRow>
    <KVRow label="바깥 호스트">
      {#if r.hosts.length === 0}
        바깥에 나가지 않음
      {:else}
        {#each r.hosts as host, i}{#if i > 0}{', '}{/if}<code>{host}</code>{/each}
      {/if}
    </KVRow>
    {#if r.python}<KVRow label="파이썬">{r.python}</KVRow>{/if}
    <KVRow label="설정 칸">{r.settings.length === 0 ? '없음' : r.settings.join(', ')}</KVRow>
    <KVRow label="비밀 칸">{r.secrets.length === 0 ? '없음' : r.secrets.join(', ')}</KVRow>
  </KV>
  {#if r.changes.length > 0}
    <h4>쓰는 판에서 달라진 점</h4>
    <ul>
      {#each r.changes as change}
        <li>{change}</li>
      {/each}
    </ul>
  {/if}
  <h4>선언한 도구</h4>
  {#if r.tools.length === 0}
    <Text size="sm" tone="muted" block>선언한 도구가 없습니다.</Text>
  {:else}
    <Table head={['도구', '효과', '설명', '인자']}>
      {#each r.tools as d (d.name)}
        <Row>
          <Cell main>
            <code>{d.name}</code>
            {#if d.private}{' '}<Badge tone="info" plain>비공개</Badge>{/if}
          </Cell>
          <Cell>{d.effect_label}</Cell>
          <Cell>{d.description}</Cell>
          <Cell>
            <Disclosure summary="JSON 보기">
              <CodeBlock text={d.params} label={`${d.name} 인자`} />
            </Disclosure>
          </Cell>
        </Row>
      {/each}
    </Table>
  {/if}
  <Text size="sm" tone="muted" block>
    쓰기·돈 도구는 기본적으로 쓸 때마다 승인 카드를 거칩니다. 애드온이 스스로 한도를 지킨다고 선언한 도구만, 확인한 뒤 자율(카드 없이 한도 안에서 실행)로 둘 수 있습니다. 비공개 도구는 여러 사람이 보는 대화에서 부르지 않습니다.
  </Text>
  {#if addons.disabled_by_config}
    <Text size="sm" tone="muted" block>설정 파일이 애드온을 꺼 두어 지금은 설치 확인을 할 수 없습니다. 받지 않기는 할 수 있습니다.</Text>
  {:else}
    <Text size="sm" tone="muted" block>
      선언대로 확정하면 확인 전인 도구가 선언한 효과(읽기·쓰기·돈) 그대로 등급이 됩니다. 하나씩을 고르면 확인 전인 도구는 아래 도구 목록에서 등급을 정할 때까지 부를 수 없습니다.
    </Text>
  {/if}
  <Cluster>
    {#if !addons.disabled_by_config}
      <PostButton action={post(a, 'confirm')} variant="primary" icon="check" fields={{ version: r.version, accept: '1' }}>설치 확인: 선언대로 등급 확정</PostButton>
      <PostButton action={post(a, 'confirm')} icon="check" fields={{ version: r.version, accept: '0' }}>설치 확인: 등급은 하나씩</PostButton>
    {/if}
    <Confirm
      action={post(a, 'reject')}
      label="받지 않기"
      question={`${r.version} 판을 받지 않습니다. 호스트에서 다시 설치하면 다시 검토할 수 있습니다.`}
      confirmLabel="받지 않기"
      danger
      fields={{ version: r.version }}
    />
  </Cluster>
{/snippet}

<!-- 쓰는 판의 도구: 선언한 효과, 확정한 등급, 지금 내주는지, 등급 바꾸는 폼. -->
{#snippet toolList(a: Addon)}
  <h3>도구</h3>
  {#if a.tools.length === 0}
    <Empty>쓰는 판에 선언한 도구가 없습니다.</Empty>
  {:else}
    <!-- 도구마다 타일 하나: 이름·등급·도는지만 보이고, 누르면 설명과 등급 폼이 창으로 열린다. -->
    <Board min="md">
      {#each a.tools as t (t.name)}
        <Tile icon={TONE_ICON[toolTone(t)]} tone={toolTone(t)}>
          {#snippet heading()}
            <code>{t.name}</code>
            {#if t.private}{' '}<Badge tone="info" plain>비공개</Badge>{/if}
            {#if t.changed}{' '}<Badge tone="warn">선언이 바뀌어 다시 확인</Badge>{/if}
          {/snippet}
          {t.description}
          {#snippet end()}
            {#if t.autonomous}<Badge tone={t.autonomy_paused || t.autonomy_held ? 'warn' : 'info'}>자율</Badge>{/if}
            <Badge tone={toolTone(t)}>{t.grade_label}</Badge>
            {#if t.served}<Badge tone="ok" plain>돌고 있음</Badge>{:else}<Badge tone="muted" plain>내주지 않음</Badge>{/if}
          {/snippet}
          {#snippet detail()}
            <p>{t.description}</p>
            <p>{`선언한 효과: ${t.effect_label}`}</p>
            {#if t.autonomous && t.autonomy_paused}
              <Text size="sm" tone="warn" block>엄격 모드라 지금은 카드로 돕니다.</Text>
            {/if}
            {#if t.autonomous && t.autonomy_held}
              <Text size="sm" tone="warn" block>자율 멈춤이라 지금은 카드로 돕니다.</Text>
            {/if}
            <ActionForm action={post(a, 'tool')}>
              <input type="hidden" name="tool" value={t.name} />
              <SelectField
                label="등급"
                name="grade"
                options={gradeOptions(t)}
                value={t.grade === 'pending' ? '' : t.grade}
                required={t.grade === 'pending'}
                width="md"
              >
                {#snippet action()}<Button type="submit">등급 저장</Button>{/snippet}
              </SelectField>
              {#if t.can_autonomous}
                <CheckField
                  name="autonomous"
                  value="on"
                  checked={t.autonomous}
                  label="자율: 카드 없이 실행(애드온이 지키는 한도 안에서)"
                  help="한도를 벗어나는 동작은 그대로 카드로 오고, 자율로 실행한 결과는 기록 카드로 알립니다."
                />
              {/if}
              {#if t.effect === 'read' || t.grade === 'read' || t.can_autonomous}
                <CheckField name="unattended" value="on" checked={t.unattended} label="사람 없이도(브리핑·루틴에서도 부르기)" />
              {/if}
            </ActionForm>
          {/snippet}
        </Tile>
      {/each}
    </Board>
  {/if}
{/snippet}

<!-- 돈 동작의 하루 상한: 승인 카드로 한 것과 자율로 실행한 것을 함께 센다. -->
{#snippet limitForm(a: Addon)}
  <h3>돈 동작 상한</h3>
  <ActionForm action={post(a, 'limit')}>
    <TextField
      label="돈 동작 하루 상한(카드·자율 합)"
      help="승인 카드로 한 것과 자율로 실행한 것을 함께 센 하루 상한입니다. 1~500번."
      type="number"
      name="money_daily_max"
      min={1}
      max={500}
      value={a.money_daily_max}
      required
      width="sm"
    >
      {#snippet action()}<Button type="submit">상한 저장</Button>{/snippet}
    </TextField>
  </ActionForm>
{/snippet}

<!-- 비밀: 값은 다시 보이지 않는다. 넣기와 지우기는 따로 보낸다. -->
{#snippet secretList(a: Addon)}
  <h3>비밀</h3>
  {#if a.secrets.length === 0}
    <Text size="sm" tone="muted" block>이 애드온은 비밀 값을 쓰지 않습니다.</Text>
  {:else}
    <Text size="sm" tone="muted" block>저장한 값은 다시 보이지 않습니다. 바꾸려면 새 값을 넣고 저장합니다.</Text>
    <!-- 비밀마다 타일 하나: 들어 있는지만 보이고, 누르면 새 값 넣기·지우기가 창으로 열린다. -->
    <Board min="md">
      {#each a.secrets as sec (sec.name)}
        {@const tone = sec.present ? 'ok' : sec.required ? 'warn' : 'muted'}
        <Tile title={sec.label} icon="lock" {tone}>
          {sec.about}
          {#snippet end()}
            <Badge {tone}>{sec.present ? '들어 있음' : '비어 있음'}</Badge>
            {#if sec.required}<Badge tone="info" plain>필수</Badge>{/if}
          {/snippet}
          {#snippet detail()}
            <p>{sec.about}</p>
            <ActionForm action={post(a, 'secret')}>
              <input type="hidden" name="name" value={sec.name} />
              <TextField label={`${sec.label} 새 값`} type="password" name="value" autocomplete="off" required>
                {#snippet action()}<Button type="submit">저장</Button>{/snippet}
              </TextField>
            </ActionForm>
            {#if sec.present}
              <Confirm
                action={post(a, 'secret')}
                label="지우기"
                question={`비밀 ${sec.label}을(를) 지웁니다. 도는 중이면 애드온을 다시 띄웁니다.`}
                confirmLabel="지우기"
                danger
                fields={{ name: sec.name, clear: '1' }}
              />
            {/if}
          {/snippet}
        </Tile>
      {/each}
    </Board>
  {/if}
{/snippet}

<!-- 애드온 하나 -->
{#snippet addonSection(a: Addon)}
  <Section id={`addon-${a.id}`} title={nameOf(a)} icon="archive" hint={a.active ? `${a.id} · ${a.active.version}` : a.id} tone={sectionTone(a)}>
    {#snippet end()}
      <Badge tone={a.enabled ? 'ok' : 'muted'}>{a.enabled ? '켜짐' : '꺼짐'}</Badge>
      <Badge tone={stateTone(a)}>{a.state_label}</Badge>
    {/snippet}
    {#snippet lead()}{#if aboutOf(a) !== ''}{aboutOf(a)}{/if}{/snippet}
    {#snippet foot()}
      <Cluster justify="end">
        <Confirm
          action={post(a, 'remove')}
          label="지우기"
          question={`애드온 ${a.id}을(를) 지웁니다. 설치한 판이 모두 지워지고 되돌릴 수 없습니다. 아래 칸에 아이디를 그대로 적어야 지워집니다.`}
          confirmLabel="지우기"
          danger
        >
          <TextField label="확인: 아이디를 그대로 적습니다" name="confirm" autocomplete="off" required placeholder={a.id} />
          <CheckField name="wipe" value="on" label="데이터와 비밀도 지운다" help="끄면 설치한 판만 지우고 데이터 디렉터리와 비밀은 남깁니다." />
        </Confirm>
      </Cluster>
    {/snippet}

    {#if a.state_detail}
      <Callout tone={stateTone(a)} title={a.state_label}>{a.state_detail}</Callout>
    {/if}
    <KV>
      <KVRow label="쓰는 판">{a.active ? a.active.version : '아직 설치 확인 전'}</KVRow>
      {#if a.running_version !== null}
        <KVRow label="도는 판">
          {a.running_version}
          {#if a.active && a.active.version !== a.running_version}{' '}<Badge tone="info" plain>쓰는 판과 달라 다시 띄우는 중</Badge>{/if}
        </KVRow>
      {/if}
      {#if a.pid !== null || a.started_at !== null}
        <KVRow label="프로세스">
          {#if a.pid !== null}{`pid ${a.pid}`}{/if}
          {#if a.pid !== null && a.started_at !== null}{' · 시작 '}{/if}
          {#if a.started_at !== null}<Time at={a.started_at} />{/if}
        </KVRow>
      {/if}
      {#if a.auth !== null}
        <KVRow label="인증">
          <Badge tone={a.auth === 'ok' ? 'ok' : 'bad'}>{a.auth === 'ok' ? '정상' : a.auth === 'failing' ? '실패' : a.auth}</Badge>
          {#if a.auth_detail !== ''}{' '}{a.auth_detail}{/if}
          {#if a.auth_at !== null}{' · '}<Time at={a.auth_at} />{/if}
        </KVRow>
      {/if}
      {#if a.last_ok !== null}<KVRow label="마지막 성공"><Time at={a.last_ok} /></KVRow>{/if}
      {#if a.last_exit !== null}<KVRow label="마지막 종료">{a.last_exit}</KVRow>{/if}
      {#if a.hardening !== null}
        <KVRow label="격리">
          <Badge tone={a.hardening_ok ? 'ok' : 'bad'}>{a.hardening_ok ? '모두 걸림' : '빠진 것 있음'}</Badge>
          {' '}{a.hardening}
        </KVRow>
      {/if}
    </KV>
    <Cluster>
      {#if a.enabled}
        <PostButton action={post(a, 'disable')}>끄기</PostButton>
        <PostButton action={post(a, 'restart')} icon="refresh">다시 시작</PostButton>
      {:else if a.active !== null && !addons.disabled_by_config}
        <PostButton action={post(a, 'enable')} variant="primary" icon="play">켜기</PostButton>
      {/if}
      {#if a.previous !== null}
        <Confirm
          action={post(a, 'rollback')}
          label={`이전 판으로(${a.previous})`}
          question={`쓰는 판을 ${a.previous}로 되돌리고 다시 띄웁니다.`}
          confirmLabel="되돌리기"
        />
      {/if}
    </Cluster>

    {#if a.review !== null}
      {@render reviewPanel(a, a.review)}
    {/if}

    {#if a.active === null}
      <Text size="sm" tone="muted" block>설치 확인을 마치면 도구, 설정, 비밀을 여기서 다룹니다.</Text>
    {:else}
      {@render toolList(a)}
      {@render limitForm(a)}
      <h3>설정</h3>
      {#if a.settings.length === 0}
        <Text size="sm" tone="muted" block>이 애드온에는 설정 칸이 없습니다.</Text>
      {:else}
        <ActionForm action={post(a, 'settings')}>
          <Grid min="md" gap={3}>
            {#each a.settings as s (s.name)}
              {@render settingField(s)}
            {/each}
          </Grid>
          <Button type="submit">설정 저장</Button>
        </ActionForm>
      {/if}
      {@render secretList(a)}
    {/if}

    <h3>로그</h3>
    {#if a.log.length === 0}
      <Text size="sm" tone="muted" block>표준 오류 로그가 없습니다.</Text>
    {:else}
      <Disclosure summary={`로그 ${a.log.length}줄(최근 것이 아래)`}>
        <CodeBlock text={a.log.join('\n')} label={`${nameOf(a)} 로그`} tall />
      </Disclosure>
    {/if}
  </Section>
{/snippet}

<Page title="애드온">
  {#snippet lead()}
    애드온은 데몬이 격리해 띄우는 바깥 서비스 기능입니다.
    {#if addons.install_hint !== ''}설치는 호스트에서 <code>{addons.install_hint}</code> 명령으로 하고, 이 화면에서는 검토·설정·켜기를 합니다.{:else}설치는 호스트의 명령으로 하고, 이 화면에서는 검토·설정·켜기를 합니다.{/if}
  {/snippet}
  {#snippet tabs()}
    {#if addons.items.length > 1}<Jump items={jumps} />{/if}
  {/snippet}

  {#if addons.disabled_by_config}
    <Callout tone="warn" title="설정 파일이 애드온을 껐습니다">
      설정 파일에 <code>[addons] enabled = false</code>가 있어 애드온을 켤 수 없습니다. 켜려면 설정 파일에서 바꿔야 하고, 이 화면에서는 바꿀 수 없습니다.
    </Callout>
  {/if}

  {#if addons.items.length === 0}
    <Section id="installed" title="설치한 애드온" icon="archive" hint="0개">
      <Empty>설치한 애드온이 없습니다. 호스트에서 설치하면 이곳에 검토를 기다리는 애드온으로 나타납니다.</Empty>
    </Section>
  {:else}
    {#each addons.items as a (a.id)}
      {@render addonSection(a)}
    {/each}
  {/if}

  <Disclosure summary="도구 등급과 승인 카드는 어떻게 쓰이나">
    <p>
      도구마다 애드온이 선언한 효과(읽기·쓰기·돈)와 사용자가 확정한 등급이 따로 있고, 데몬은 확정한 등급만 믿습니다. 확인 전과 끔 등급의 도구는 부를 수 없습니다.
    </p>
    <p>읽기 등급은 카드 없이 부릅니다. 쓰기와 돈 등급은 기본적으로 부를 때마다 승인 카드를 거칩니다.</p>
    <p>
      자율은 애드온이 스스로 한도를 지킨다고 선언한 쓰기·돈 도구에만 둘 수 있습니다. 자율 도구는 카드 없이, 애드온이 지키는 한도 안에서 실행하고 결과를 기록 카드로 알립니다.
      한도를 벗어나는 동작은 그대로 카드로 옵니다. 엄격 모드에서는 자율을 켜 두어도 카드로 돕니다. 돈 동작에는 카드와 자율을 합친 하루 상한이 따로 있습니다.
      자율 멈춤(관리 페이지 "자율")을 걸어도 카드로 돕니다.
    </p>
    <p>
      사람 없이 도는 브리핑·루틴에서는 "사람 없이도"를 켠 도구만 부릅니다. 읽기 도구와 자율로 둔 쓰기·돈 도구에 켤 수 있습니다.
    </p>
    <p>선언이 바뀐 업데이트의 도구는 다시 확인 전으로 돌아가므로 등급을 다시 정해야 합니다.</p>
  </Disclosure>
</Page>
