<script lang="ts">
  import type { PageData } from '../lib/types';
  import type { ExtraLoginsLogins } from '../lib/types.gen';
  import {
    ActionForm,
    Badge,
    Board,
    Button,
    Callout,
    CheckField,
    Cluster,
    Columns,
    Confirm,
    Disclosure,
    Empty,
    KV,
    KVRow,
    Page,
    PostButton,
    Section,
    SelectField,
    Text,
    TextField,
    Tile,
  } from '../ui';

  // 로그인(결정 0080): 로그인 계정과 로그인 영역, 세션 상태. 계정은 Lucia가 로그인을 요청할 때 생긴다.
  // 상태의 이름·빛깔, 때, 영역의 글은 모두 서버가 준다. 비밀번호도 표지(쿠키 이름)도 화면에 오지 않는다.
  let { data }: { data: PageData<ExtraLoginsLogins> } = $props();
  const x = $derived(data.extra);
  const path = (id: string, what: string) => `/logins/${encodeURIComponent(id)}/${what}`;
  // 레시피(결정 0080 C2): 계정마다 로그인 레시피의 이름표·출처·단계의 글과 [다시 써 보기]·[레시피 지우기]. 글은 서버가 준다.
</script>

<Page title="로그인" desc="Lucia가 로그인하는 계정입니다.">
  {#snippet actions()}
    {#if x.enabled}<Button href="/browser/handover" icon="globe">화면 넘겨받기</Button>{/if}
  {/snippet}

  {#if !x.enabled}
    <Callout tone="muted">
      <strong>브라우저가 꺼져 있습니다.</strong>
      로그인 계정은 브라우저를 켠 뒤에 보입니다(<a href="/browser">브라우저</a>).
    </Callout>
  {:else}
    <Section id="login-accounts" title="계정" icon="lock" hint={`${x.accounts.length}곳`}>
      {#snippet lead()}계정은 Lucia가 로그인을 요청할 때 생깁니다.{/snippet}
      {#if x.accounts.length === 0}
        <Empty icon="lock">로그인한 사이트가 아직 없습니다.</Empty>
      {:else}
        <!-- 계정마다 타일 하나: 이름·상태만 보이고, 누르면 상태·영역·레시피·세션 지키기·고치기가 창으로 열린다. -->
        <Board min="lg">
          {#each x.accounts as a}
            {#snippet heading()}
              {a.name}
              {#if a.name !== a.origin}<Text size="sm" tone="muted">{a.origin}</Text>{/if}
            {/snippet}
            {#snippet end()}
              <Badge tone={a.tone}>{a.state_label}</Badge>
              {#if a.login_via.waiting}<Badge tone="info">{a.login_via.waiting_text}</Badge>{/if}
              <Badge tone={a.recipe.tone} plain>{a.recipe.badge}</Badge>
            {/snippet}
            {#snippet more()}
              <KV>
                <KVRow label="상태">
                  {a.state_label}{#if a.state_when}{' · '}{a.state_when}{/if}
                  {#if a.state_note}<Text size="sm" tone="muted" block>{a.state_note}</Text>{/if}
                  {#if a.login_via.waiting}<Text size="sm" tone="info" block>{a.login_via.waiting_text}</Text>{/if}
                  <Text size="sm" tone="muted" block>{a.marked_text}</Text>
                </KVRow>
                <KVRow label="로그인 수단">{a.login_via.via_text}</KVRow>
                <KVRow label="마지막 로그인">{a.last_login || '없음'}</KVRow>
                <KVRow label="로그인 영역">
                  {a.realm_rule}
                  {#each a.realm as host}
                    <Cluster>
                      <code>{host}</code>
                      <Confirm
                        action={path(a.id, 'realm/remove')}
                        fields={{ host }}
                        label="빼기"
                        question="이 호스트를 로그인 영역에서 뺍니다. 로그인이 그곳으로 넘어가면 멈춥니다."
                        confirmLabel="빼기"
                        danger
                      />
                    </Cluster>
                  {/each}
                </KVRow>
              </KV>
              <KV>
                <KVRow label="레시피">
                  <Cluster>
                    <Badge tone={a.recipe.tone}>{a.recipe.badge}</Badge>
                    {#if a.recipe.source_label}<Text size="sm" tone="muted">{a.recipe.source_label}</Text>{/if}
                  </Cluster>
                  <Text size="sm" tone="muted" block>{a.recipe.summary}</Text>
                  {#if a.recipe.approved_when}<Text size="sm" tone="muted" block>{'승인한 때 '}{a.recipe.approved_when}</Text>{/if}
                  {#if a.recipe.last_ok}<Text size="sm" tone="muted" block>{'마지막 성공 '}{a.recipe.last_ok}</Text>{/if}
                  {#if a.recipe.last_fail}
                    <Text size="sm" tone="muted" block>
                      {'마지막 실패 '}{a.recipe.last_fail}{#if a.recipe.fail_text}{' · '}{a.recipe.fail_text}{/if}
                    </Text>
                  {/if}
                  {#if a.recipe.fail_note}<Text size="sm" tone="muted" block>{a.recipe.fail_note}</Text>{/if}
                  {#if a.recipe.has}
                    <Cluster>
                      {#if a.recipe.can_retry}
                        <PostButton action={path(a.id, 'recipe/retry')} icon="refresh">다시 써 보기</PostButton>
                      {/if}
                      <Confirm
                        action={path(a.id, 'recipe/delete')}
                        label="레시피 지우기"
                        question={a.recipe.delete_question}
                        confirmLabel="지우기"
                        danger
                      />
                    </Cluster>
                  {/if}
                </KVRow>
                {#if a.recipe.lines.length > 0}
                  <KVRow label="레시피 단계">
                    {#each a.recipe.lines as line}<Text size="sm" block>{line}</Text>{/each}
                  </KVRow>
                {/if}
              </KV>
              <!-- 세션 지키기(결정 0080 C3): 쿠키 갈무리, 세션 쿠키 수명, 밤의 로그인 점검. -->
              <Disclosure summary="세션 지키기" kind="more">
                <KV>
                  <KVRow label="쿠키 갈무리">
                    {a.keep.stash_text}
                    {#if a.keep.restore_text}<Text size="sm" tone="muted" block>{a.keep.restore_text}</Text>{/if}
                  </KVRow>
                  <KVRow label="밤의 로그인 점검">
                    {#if a.keep.check.done}
                      <Badge tone={a.keep.check.tone} plain>{a.keep.check.label}</Badge>{' '}{a.keep.check.when}
                      {#if a.keep.check.note}<Text size="sm" tone="muted" block>{a.keep.check.note}</Text>{/if}
                    {:else}
                      아직 본 적이 없습니다
                    {/if}
                  </KVRow>
                </KV>
                <ActionForm action={path(a.id, 'keep')}>
                  <SelectField
                    label="세션 쿠키 수명"
                    name="days"
                    options={a.keep.choices}
                    value={a.keep.days}
                    width="sm"
                    help="창을 닫으면 사라지는 이 계정의 쿠키를 이만큼 남깁니다."
                  />
                  <Button type="submit">수명 저장</Button>
                </ActionForm>
                {#if a.keep.stashed}
                  <Cluster>
                    <Confirm
                      action={path(a.id, 'stash/forget')}
                      label="갈무리 지우기"
                      question="호스트에 갈무리해 둔 이 계정의 쿠키를 지웁니다. 로그인돼 있으면 다음 갈무리 때 다시 생깁니다."
                      confirmLabel="지우기"
                      danger
                    />
                  </Cluster>
                {/if}
              </Disclosure>
              <Disclosure summary="고치기">
                <ActionForm action={path(a.id, 'label')}>
                  <TextField
                    label="이름표"
                    name="label"
                    value={a.label}
                    maxlength={x.limits.label}
                    width="md"
                    help="비우면 사이트 이름으로 부릅니다."
                    placeholder="예: 학교"
                  />
                  <Button type="submit">이름표 저장</Button>
                </ActionForm>
                <ActionForm action={path(a.id, 'realm')}>
                  <TextField
                    label="로그인 영역에 넣을 호스트"
                    name="host"
                    required
                    width="md"
                    help={`로그인이 다른 도메인의 호스트에서 이뤄질 때만 넣습니다(${x.limits.realm}개까지). 넣으면 그 호스트의 로그인 칸에도 이 계정의 아이디와 비밀번호를 넣습니다.`}
                    placeholder="예: auth.example.net"
                  />
                  <Button type="submit">영역에 넣기</Button>
                </ActionForm>
                <Cluster>
                  {#if a.can_confirm}
                    <PostButton action={path(a.id, 'confirm')} icon="check">로그인됨으로 표시</PostButton>
                  {/if}
                  {#if a.can_forget}
                    <Confirm
                      action={path(a.id, 'forget')}
                      label="잊기"
                      question="저장된 비밀번호와 아이디를 지웁니다. 다음 로그인 때 다시 입력해야 합니다."
                      confirmLabel="잊기"
                      danger
                    />
                  {/if}
                </Cluster>
              </Disclosure>
            {/snippet}
            <Tile {heading} icon="shield" tone={a.tone} {end} detail={more} wide>
              {a.saved_text}{#if a.last_login}{' · 마지막 로그인 '}{a.last_login}{/if}
            </Tile>
          {/each}
        </Board>
      {/if}
    </Section>

    <Columns>
    <!-- 2단계 수단(C2-나): 계정마다 순서·메일 발신자·TOTP 비밀. 비밀 칸은 쓰기만 되고, 들어 있는지만 보인다. -->
    {#if x.accounts.length > 0}
      <Section id="login-factors" title="2단계 수단" icon="lock">
        {#snippet lead()}인증 코드 단계에서 고른 차례대로 해 보고, 넘지 못하면 카드로 묻습니다.{/snippet}
        {#each x.factor_notes as note}
          <Text size="sm" tone="muted" block>{note}</Text>
        {/each}
        <Board min="md">
          {#each x.accounts as a}
            {#snippet factorEnd()}
              <Badge tone={a.factors.tone} plain>{a.factors.order_label}</Badge>
            {/snippet}
            {#snippet factorForms()}
              <Text block>{a.factors.totp_text}</Text>
              <Text size="sm" tone="muted" block>{a.factors.mail_text}</Text>
              <ActionForm action={path(a.id, 'factors')}>
                <SelectField label="차례" name="order" options={x.factor_orders} value={a.factors.order} width="md" />
                <TextField
                  label="메일 발신자"
                  name="mail_sender"
                  value={a.factors.mail_sender}
                  maxlength={x.limits.mail_sender}
                  width="md"
                  help="코드 메일을 보내는 주소(name@example.com)나 도메인(@example.com). 메일 수단을 고르면 꼭 넣습니다."
                  placeholder="예: @example.com"
                />
                <Button type="submit">수단 저장</Button>
              </ActionForm>
              <ActionForm action={path(a.id, 'totp')}>
                <TextField
                  label="TOTP 비밀"
                  type="password"
                  name="secret"
                  autocomplete="off"
                  required
                  width="md"
                  help="사이트가 보여 준 base32 키나 otpauth:// 주소. SHA1·6자리·30초만 됩니다. 집 네트워크에서만 넣을 수 있습니다."
                >
                  {#snippet action()}<Button type="submit">넣기</Button>{/snippet}
                </TextField>
              </ActionForm>
              {#if a.factors.totp}
                <Confirm
                  action={path(a.id, 'totp/remove')}
                  label="TOTP 비밀 지우기"
                  question="이 계정의 TOTP 비밀을 지웁니다."
                  confirmLabel="지우기"
                  danger
                />
              {/if}
            {/snippet}
            <Tile title={a.name} icon="lock" tone={a.factors.tone} end={factorEnd} detail={factorForms}>
              {a.factors.totp_text}{' · '}{a.factors.mail_text}
            </Tile>
          {/each}
        </Board>
      </Section>
    {/if}

    <!-- 로그인 수단(결정 0080 C4-가): 아이디·비밀번호, 또는 등록된 다른 계정(카카오 등)의 세션. 선택지와 경고 글은 서버가 준다. -->
    {#if x.accounts.length > 0}
      <Section id="login-via" title="로그인 수단" icon="shield">
        {#snippet lead()}"카카오로 로그인"처럼 다른 계정으로 로그인하는 사이트는 그 계정의 세션으로 로그인하게 정합니다.{/snippet}
        <Callout tone="warn">{x.via_warning}</Callout>
        <Board min="md">
          {#each x.accounts as a}
            {#snippet viaEnd()}
              <Badge tone={a.login_via.via ? 'info' : 'muted'} plain>{a.login_via.via_text}</Badge>
              {#if a.login_via.waiting}<Badge tone="info">{a.login_via.waiting_text}</Badge>{/if}
            {/snippet}
            {#snippet viaForms()}
              <KV><KVRow label="로그인 수단">{a.login_via.via_text}</KVRow></KV>
              {#if a.login_via.via_warning}<Text size="sm" tone="warn" block>{a.login_via.via_warning}</Text>{/if}
              {#if a.login_via.via_locked_text}
                <Text size="sm" tone="muted" block>{a.login_via.via_locked_text}</Text>
              {:else if a.login_via.via_choices.length > 1}
                <ActionForm action={path(a.id, 'via')}>
                  <SelectField
                    label="로그인 수단"
                    name="via"
                    options={a.login_via.via_choices}
                    value={a.login_via.via ?? ''}
                    width="md"
                  />
                  <Button type="submit">수단 저장</Button>
                </ActionForm>
              {/if}
            {/snippet}
            <Tile title={a.name} icon="shield" tone={a.login_via.via ? 'info' : 'muted'} end={viaEnd} detail={viaForms} />
          {/each}
        </Board>
      </Section>
    {/if}

    <!-- 세션 지키기(결정 0080 C3): 켜고 끄기와 설명. -->
    <Section id="login-keeping" title="세션 지키기" icon="clock">
      <ActionForm action="/logins/keeping">
        <CheckField
          name="stash"
          label="쿠키 갈무리와 되살리기"
          help="계정의 로그인 영역 안의 쿠키만 갈무리합니다. 끄면 이미 갈무리한 것은 지워지지 않으니 각 계정의 [갈무리 지우기]로 지웁니다."
          checked={x.keeping.stash}
        />
        <CheckField name="night" label="밤의 로그인 점검" help={x.keeping.night_help} checked={x.keeping.night} />
        <Button type="submit">저장</Button>
      </ActionForm>
    </Section>

    <Section id="login-how" title="로그인 영역" icon="shield">
      <p>
        로그인 영역은 그 계정의 아이디와 비밀번호를 넣어도 되는 호스트의 묶음입니다. 다른 도메인의 호스트는 카드나 이 화면에서 확인해야
        영역에 듭니다.
      </p>
      <p>
        로그인이 영역 밖의 호스트로 넘어가면 Lucia는 비밀번호를 넣지 않고 멈추고, 확인 카드를 올립니다. 모르는 곳이면 거절하세요.
      </p>
      <p>
        사이트 위임의 "로그인"은 위임한 호스트를 영역에 둔 계정으로 사람 없이 다시 로그인해도 된다는 뜻입니다. 위임은
        <a href="/browser#grants">브라우저</a>에서 봅니다.
      </p>
      <p>
        다른 계정으로 로그인하는 사이트(<a href="#login-via">로그인 수단</a>)는 고른 계정의 세션이 열쇠입니다.
      </p>
    </Section>
    </Columns>
  {/if}
</Page>
