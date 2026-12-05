<script lang="ts">
  import type { PageData } from '../lib/types';
  import type { ExtraCharacterEdit } from '../lib/types.gen';
  import {
    ActionForm,
    Button,
    Callout,
    Cluster,
    Columns,
    Confirm,
    Disclosure,
    Empty,
    Item,
    Items,
    Page,
    Section,
    SelectField,
    Text,
    TextArea,
    TextField,
    Time,
  } from '../ui';

  // 캐릭터: 파일 편집(이 글 전체가 매 실행 모델에 들어간다)과 그 변경 기록, 주 모델, 메시지 나눠 보내기.
  // 파일을 못 읽었으면 편집 칸 대신 까닭을 보이고, 나머지는 그대로 쓴다.
  let { data }: { data: PageData<ExtraCharacterEdit> } = $props();
  const x = $derived(data.extra);
  const model = $derived(x.model);

  const modelOptions = $derived([
    { value: 'default', label: `기본(설정 파일 값: ${model.config_default})` },
    ...model.choices.map((c) => ({ value: c.key, label: c.label })),
  ]);
  const paceOptions = $derived(x.paces.map((p) => ({ value: p.key, label: p.label })));
</script>

{#snippet compactFoot()}
  <Cluster>
    <Confirm
      action="/run/compact"
      label="지금 정리해 적용"
      question="상주 세션의 대화를 요약해 줄이고(모델 1회), 다음 대화부터 지금 캐릭터 파일로 시작합니다."
      confirmLabel="정리하기"
    />
  </Cluster>
{/snippet}

<Page title="캐릭터" desc="Lucia의 이름·말투·관계를 정합니다.">
  {#if x.error !== null}
    <Callout tone="warn">캐릭터 파일을 읽지 못했습니다: {x.error}</Callout>
  {:else}
    <Section
      id="character-file"
      title="캐릭터 파일"
      icon="chat"
      hint={`${x.content_bytes ?? 0} / ${x.max_bytes}바이트`}
      foot={compactFoot}
    >
      <Callout tone="info">
        이 글 전체가 매 실행 모델에 들어가니 말투, 이름, 관계만 짧게 씁니다. ‘캐릭터보다 우선하는 것’ 절은 남겨 두세요. 고친 내용은 다음
        세션 정리나 새 세션부터 적용됩니다.
      </Callout>
      <ActionForm action="/character">
        <input type="hidden" name="base" value={x.fingerprint ?? ''} />
        <TextArea label="내용(마크다운)" name="content" rows={26} spellcheck={false} required mono value={x.content ?? ''} />
        <TextField label="바꾼 까닭(기록용, 비워도 됩니다)" name="note" maxlength={200} placeholder="예: 이름과 말투를 정했다">
          {#snippet action()}<Button type="submit">저장</Button>{/snippet}
        </TextField>
      </ActionForm>
      {#if x.path !== null}
        <Text size="sm" tone="muted" block>파일: <code>{x.path}</code></Text>
      {/if}
    </Section>
  {/if}

  <Columns>
    <Section id="character-history" title="변경 기록" icon="clock">
      {#if x.history.length === 0}
        <Empty>아직 이 화면에서 고친 적이 없습니다.</Empty>
      {:else}
        <Items>
          {#each x.history as r (r.id)}
            <Item href={`/character/rev/${r.id}`} title={`개정 ${r.id} · ${r.note}`}>
              <Time at={r.at} />{' · '}{r.ui.bytes}바이트
            </Item>
          {/each}
        </Items>
      {/if}
    </Section>

    <Section id="main-model" title="주 모델" icon="memory" hint={model.label}>
      {#snippet lead()}대화, 맡긴 작업, 브리핑과 정기 보고에 쓰는 모델입니다. 유능한 모델일수록 구독 사용량과 자동 실행 한도를 빨리 씁니다.{/snippet}
      <ActionForm action="/character/model">
        <SelectField label="모델" help={model.change_note} name="model" options={modelOptions} value={model.picked ?? 'default'}>
          {#snippet action()}<Button type="submit">저장</Button>{/snippet}
        </SelectField>
      </ActionForm>
      <Disclosure summary="모델을 고를 때 알아 둘 것">
        <ul>
          {#each model.choices as c (c.key)}
            <li><strong>{c.label}</strong>{': '}{c.about}</li>
          {/each}
        </ul>
      </Disclosure>
    </Section>

    <Section id="pace" title="메시지 나눠 보내기" icon="chat">
      <ActionForm action="/character/pace">
        <SelectField
          label="메시지 사이 간격"
          help="다음 메시지가 길수록 조금 더 띄웁니다."
          name="pace"
          options={paceOptions}
          value={x.pace}
        >
          {#snippet action()}<Button type="submit">저장</Button>{/snippet}
        </SelectField>
      </ActionForm>
    </Section>
  </Columns>
</Page>
