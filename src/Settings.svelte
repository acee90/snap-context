<script lang="ts">
  import { ArrowLeft, Keyboard, Check } from '@lucide/svelte';
  import { invoke, displayKeys, type Preferences, type Keys } from './api';
  let { initial, close, saved }: { initial: Preferences; close: () => void; saved: () => void } =
    $props();
  let keys = $state<Keys>({ capture: '', history: '' });
  let recording = $state<keyof Keys | null>(null);
  let message = $state('');
  let saving = $state(false);
  $effect(() => {
    keys = { ...initial.keys };
  });
  function record(e: KeyboardEvent) {
    if (!recording) {
      if (e.key === 'Escape') close();
      return;
    }
    e.preventDefault();
    e.stopPropagation();
    if (e.key === 'Escape') {
      recording = null;
      message = '';
      return;
    }
    if (['Control', 'Shift', 'Alt', 'Meta'].includes(e.key)) return;
    const mods = [
      e.ctrlKey ? 'Control' : '',
      e.metaKey ? 'Command' : '',
      e.altKey ? 'Alt' : '',
      e.shiftKey ? 'Shift' : '',
    ].filter(Boolean);
    const key = e.code.replace(/^(Digit|Key)/, '');
    if (!mods.length || !/^(?:[A-Z0-9]|F(?:[1-9]|1[0-9]|2[0-4]))$/.test(key)) {
      message = '조합 키와 문자, 숫자 또는 기능 키를 함께 누르세요.';
      return;
    }
    keys[recording] = [...mods, key].join('+');
    recording = null;
    message = '';
  }
  async function save() {
    saving = true;
    try {
      await invoke('set_shortcuts', { keys: $state.snapshot(keys) });
      saved();
    } catch (e) {
      message = String(e);
    } finally {
      saving = false;
    }
  }
</script>

<svelte:window onkeydown={record} />
<section class="settings">
  <button class="back" onclick={close}><ArrowLeft size={15} /> 최근 캡처</button>
  <h1>단축키 설정</h1>
  <p class="muted intro">항목을 누르고 사용할 키 조합을 입력하세요.</p>
  {#each ['capture', 'history'] as field}
    {@const key = field as keyof Keys}
    <div class="setting-row">
      <label for={'shortcut-' + field}>{field === 'capture' ? '캡처 시작' : '최근 캡처 열기'}</label
      >
      <button
        id={'shortcut-' + field}
        class:recording={recording === key}
        class="key-field"
        onclick={() => {
          recording = key;
          message = '';
        }}
      >
        {#if recording === key}<Keyboard size={15} /> 키 입력 대기 중
        {:else}{#each displayKeys(keys[key], initial.mac) as k}<kbd>{k}</kbd>{/each}{/if}
      </button>
    </div>
  {/each}
  {#if message || initial.warning}<p class="form-error" role="status">
      {message || initial.warning}
    </p>{/if}
  <div class="settings-end">
    <button class="quiet" onclick={close}>취소</button>
    <button class="primary" disabled={recording !== null || saving} onclick={save}
      ><Check size={15} /> 저장</button
    >
  </div>
</section>
