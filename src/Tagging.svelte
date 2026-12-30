<script lang="ts">
  import { onMount } from 'svelte';
  import { Flag, Tags, X } from '@lucide/svelte';
  import { invoke, listen, type TaggingStatus } from './api';

  let status = $state<TaggingStatus | null>(null);
  let agreed = $state(false);
  let excluded = $state('');
  let confirming = $state<'existing' | 'disconnect' | null>(null);
  let message = $state('');
  let busy = $state(false);

  // What a user would type, and the kind of capture it finds.
  const examples = [
    ['다크모드 가격표', '어두운 배경의 요금제 비교 화면'],
    ['결제 에러 화면', '‘한도 초과’라고만 적힌 결제 실패 안내'],
    ['피그마 시안', 'Figma에서 열어 둔 디자인'],
  ];

  async function refresh() {
    const next = await invoke<TaggingStatus>('tagging_status');
    // Keep what is being typed when the queue moves on.
    if (!status || excluded === status.excluded) excluded = next.excluded;
    status = next;
  }
  async function run(action: () => Promise<unknown>) {
    busy = true;
    message = '';
    try {
      await action();
    } catch (e) {
      message = String(e);
    } finally {
      busy = false;
      confirming = null;
      await refresh().catch((e) => (message ||= String(e)));
    }
  }
  function configure(change: Partial<Pick<TaggingStatus, 'enabled' | 'model' | 'excluded'>>) {
    if (!status) return;
    const { enabled, model } = status;
    void run(() => invoke('tagging_configure', { enabled, model, excluded, ...change }));
  }
  async function connect() {
    message = '';
    const done = invoke('tagging_connect');
    if (status) status.connecting = true;
    try {
      await done;
    } catch (e) {
      message = String(e);
    }
    await refresh().catch((e) => (message ||= String(e)));
  }
  onMount(() => {
    refresh().catch((e) => (message = String(e)));
    const off = listen('tagging-changed', () => void refresh().catch(() => {}));
    return () => void off.then((stop) => stop());
  });
</script>

<section class="tagging" aria-label="자동 태깅">
  {#if status && !status.connected}
    <h2 class="tagging-title">화면에 글자로 없는 특징으로도 찾아요</h2>
    <p>
      지금은 파일 이름, 앱 이름, 이미지 속 글자로 찾아요. 연결하면 AI가 캡처마다 화면 유형, 색감, 서비스 이름,
      비슷한 말을 태그로 달아서 이런 검색도 돼요.
    </p>
    <dl class="tagging-examples">
      {#each examples as [query, found] (query)}
        <div><dt>{query}</dt><dd>{found}</dd></div>
      {/each}
    </dl>
    <h3>준비할 것과 비용</h3>
    <ul class="tagging-facts">
      <li>OpenRouter 계정이 필요해요. 브라우저에서 한 번 로그인하면 되고, 키를 복사할 필요는 없어요.</li>
      <li>기본 모델은 캡처 1,000장에 약 200원이에요. 화면에 따라 다르고, 크레딧 충전 수수료는 따로예요.</li>
      <li>비슷한 캡처는 한 번만 보내서 비용을 아껴요.</li>
      <li>연결하지 않아도 캡처, 편집, 이미지 속 글자 검색은 그대로 쓸 수 있어요.</li>
    </ul>
    <h3>외부로 보내는 것</h3>
    <ul class="tagging-facts">
      <li><strong>저장</strong>을 누른 캡처만 모아 두었다가, 8장이 쌓이거나 하루가 지나면 OpenRouter와 AI 업체로
        보내요. 저장한 뒤 10분 동안은 보내지 않아요.</li>
      <li>저장하지 않은 임시 캡처와 아카이브는 보내지 않아요.</li>
      <li>이미지를 보관하지 않는 업체만 쓰도록 요청해요. 처리 방식은 각 업체의 정책을 따라요.</li>
    </ul>
    {#if status.connecting}
      <div class="tagging-actions">
        <span role="status">브라우저에서 로그인하고 허용해 주세요.</span>
        <button class="quiet" onclick={() => invoke('tagging_cancel_connect')}>
          <X size={14} /> 취소
        </button>
      </div>
    {:else}
      <label class="tagging-check">
        <input type="checkbox" bind:checked={agreed} />
        캡처 이미지를 외부로 보내는 데 동의해요.
      </label>
      <div class="tagging-actions">
        <button class="primary" disabled={!agreed} onclick={connect}>
          <Tags size={15} /> OpenRouter 연결
        </button>
      </div>
    {/if}
  {:else if status}
    <div class="setting-row">
      <label for="tagging-enabled">저장한 캡처 자동 태깅</label>
      <input
        id="tagging-enabled"
        type="checkbox"
        checked={status.enabled}
        disabled={busy}
        onchange={(e) => configure({ enabled: e.currentTarget.checked })}
      />
    </div>
    <div class="setting-row">
      <label for="tagging-model">AI 모델</label>
      <select
        id="tagging-model"
        value={status.model}
        disabled={busy}
        onchange={(e) => configure({ model: e.currentTarget.value })}
      >
        {#each status.models as { id, label } (id)}<option value={id}>{label}</option>{/each}
      </select>
    </div>
    <div class="setting-row tagging-excluded">
      <label for="tagging-excluded">보내지 않을 앱 <small class="muted">쉼표로 구분</small></label>
      <input
        id="tagging-excluded"
        type="text"
        maxlength={1000}
        bind:value={excluded}
        onchange={() => configure({ excluded })}
      />
    </div>
    {#if status.paused}
      <div class="tagging-actions">
        <p class="form-error" role="status">{status.paused}</p>
        <button class="quiet" disabled={busy} onclick={() => run(() => invoke('tagging_resume'))}>
          다시 시도
        </button>
      </div>
    {/if}
    <p class="muted" role="status">
      태그 {status.tagged}장{status.queued ? ` · 대기 ${status.queued}장` : ''}
    </p>
    {#if status.enabled && status.queued && !status.paused}
      <div class="tagging-actions">
        <span class="muted">8장이 쌓이거나 하루가 지나면 한꺼번에 보내요. 비슷한 캡처는 한 번만 보내요.</span>
        <button class="quiet" disabled={busy} onclick={() => run(() => invoke('tagging_send_now'))}>
          지금 태깅
        </button>
      </div>
    {/if}
    {#if confirming === 'existing'}
      <div class="tagging-actions">
        <span>저장해 둔 캡처 {status.untagged}장을 외부로 보낼까요? 비슷한 캡처는 빼고 보내고, 보낸 장수만큼 요금이 들어요.</span>
        <button class="quiet" onclick={() => (confirming = null)}>취소</button>
        <button
          class="primary"
          disabled={busy}
          onclick={() => run(() => invoke('tagging_queue_existing'))}>{status.untagged}장 보내기</button
        >
      </div>
    {:else if confirming === 'disconnect'}
      <div class="tagging-actions">
        <span>연결을 해제할까요? 태그는 남고, 발급된 키는 OpenRouter에서 삭제할 수 있어요.</span>
        <button class="quiet" onclick={() => (confirming = null)}>취소</button>
        <button
          class="primary"
          disabled={busy}
          onclick={() => run(() => invoke('tagging_disconnect'))}>연결 해제</button
        >
      </div>
    {:else}
      <div class="tagging-actions">
        {#if status.enabled && status.untagged}
          <button class="quiet" onclick={() => (confirming = 'existing')}>
            <Tags size={14} /> 저장해 둔 캡처 {status.untagged}장 태깅
          </button>
        {/if}
        <button class="quiet" onclick={() => (confirming = 'disconnect')}>연결 해제</button>
      </div>
    {/if}
  {/if}
  {#if status && (status.connected || status.tagged)}
    <button
      class="link"
      title="브라우저에서 공개 문의 게시판을 열어요"
      onclick={() => run(() => invoke('tagging_report'))}
    >
      <Flag size={12} /> 태그 문제 신고
    </button>
  {/if}
  {#if message}<p class="form-error" role="alert">{message}</p>{/if}
</section>
