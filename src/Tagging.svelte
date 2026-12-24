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

<section class="tagging" aria-labelledby="tagging-title">
  <h2 class="settings-section" id="tagging-title">자동 태깅</h2>
  <p class="muted">
    AI가 화면 유형, 색감, 서비스 이름을 태그로 달아 ‘다크모드 가격표’처럼 찾을 수 있게 해요.
  </p>
  {#if status && !status.connected}
    <ul class="tagging-facts">
      <li>새로 찍거나 편집한 캡처 이미지가 2분 뒤 OpenRouter와 AI 업체로 전송돼요.</li>
      <li>이미지를 보관하지 않는 업체만 쓰도록 요청해요. 처리 방식은 각 업체의 정책을 따라요.</li>
      <li>요금은 내 OpenRouter 계정에 청구돼요. 크레딧을 미리 충전해야 할 수 있어요.</li>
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
      <label for="tagging-enabled">새 캡처 자동 태깅</label>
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
    {#if confirming === 'existing'}
      <div class="tagging-actions">
        <span>기존 캡처 {status.untagged}장을 외부로 보낼까요? 장수만큼 요금이 들어요.</span>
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
            <Tags size={14} /> 기존 캡처 {status.untagged}장 태깅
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
