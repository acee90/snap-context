<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { History, Pencil, ScanText } from '@lucide/svelte';
  import { invoke, listen, type Toast } from './api';

  let shot = $state<Toast | null>(null);
  let preview = $state('');
  let dragError = $state('');
  let toastStatus = $state('');
  let toastStatusError = $state(false);
  let copyingText = $state(false);
  let statusTimer: ReturnType<typeof setTimeout> | undefined;
  let gesture: { pointer: number; x: number; y: number; id: number } | null = null;
  let didDrag = false;

  function setToastStatus(text: string, error = false, duration = 3200) {
    clearTimeout(statusTimer);
    toastStatus = text;
    toastStatusError = error;
    if (duration > 0) {
      statusTimer = setTimeout(() => {
        toastStatus = '';
        toastStatusError = false;
      }, duration);
    }
  }

  async function copyText(e: MouseEvent) {
    e.stopPropagation();
    if (!shot || copyingText) return;
    const id = shot.id;
    copyingText = true;
    setToastStatus('텍스트 추출 중…', false, 0);
    try {
      const count = await invoke<number>('copy_capture_text', { id });
      if (shot?.id === id) {
        setToastStatus(`텍스트 복사됨 (${count}자)`);
      }
    } catch (error) {
      if (shot?.id === id) {
        setToastStatus(String(error), true, 4500);
      }
    } finally {
      copyingText = false;
    }
  }

  function startGesture(e: PointerEvent) {
    if (!shot || e.button !== 0 || !e.isPrimary) return;
    didDrag = false;
    dragError = '';
    gesture = { pointer: e.pointerId, x: e.clientX, y: e.clientY, id: shot.id };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }
  function moveGesture(e: PointerEvent) {
    if (!gesture || gesture.pointer !== e.pointerId || !(e.buttons & 1)) return;
    const { id, x, y } = gesture;
    if (shot?.id !== id || Math.hypot(e.clientX - x, e.clientY - y) < 5) return;
    gesture = null;
    didDrag = true;
    void invoke('drag_files', { ids: [id] }).catch((error) => {
      if (shot?.id === id) dragError = String(error);
    });
  }
  function endGesture(e: PointerEvent) {
    if (gesture?.pointer === e.pointerId) gesture = null;
  }
  function openHistory(e: MouseEvent) {
    if (shot && (!didDrag || e.detail === 0)) {
      void invoke('open_history', { captureId: shot.id });
    }
    didDrag = false;
  }
  function onEnter() {
    if (shot) void invoke('set_toast_hover', { id: shot.id, hovered: true });
  }
  function onLeave() {
    if (shot) void invoke('set_toast_hover', { id: shot.id, hovered: false });
  }

  onMount(() => {
    let newest = 0;
    let mounted = true;
    let currentUrl = '';

    async function display(info: Toast | null) {
      if (!info || info.id <= newest || !mounted) return;
      newest = info.id;
      let url = '';
      try {
        const bytes = await invoke<ArrayBuffer>('thumbnail', { id: info.id });
        url = URL.createObjectURL(new Blob([bytes], { type: 'image/png' }));
        const image = new Image();
        image.src = url;
        await image.decode();
      } catch {
        URL.revokeObjectURL(url);
        url = '';
      }
      if (!mounted || newest !== info.id) {
        URL.revokeObjectURL(url);
        return;
      }
      URL.revokeObjectURL(currentUrl);
      currentUrl = url;
      preview = url;
      shot = info;
      dragError = '';
      clearTimeout(statusTimer);
      toastStatus = '';
      toastStatusError = false;
      copyingText = false;
      await tick();
      await invoke('present_toast', { id: info.id });
    }

    const listener = listen<Toast>('saved', e => void display(e.payload));
    void listener.then(() => invoke<Toast | null>('last_toast')).then(display);
    return () => {
      mounted = false;
      clearTimeout(statusTimer);
      URL.revokeObjectURL(currentUrl);
      void listener.then(off => off());
    };
  });
</script>

{#if shot}
  <div
    class="saved-toast-shell"
    role="group"
    aria-label="저장된 캡처 알림"
    onpointerenter={onEnter}
    onpointerleave={onLeave}
  >
    <button
      class="saved-toast"
      aria-label={shot.name + ' 저장됨. 최근 캡처 열기'}
      title={dragError || toastStatus || '클릭해 최근 캡처 열기 · 끌어 첨부'}
      onpointerdown={startGesture}
      onpointermove={moveGesture}
      onpointerup={endGesture}
      onpointercancel={endGesture}
      onlostpointercapture={endGesture}
      onclick={openHistory}
    >
      {#if preview}
        <img src={preview} alt="" draggable="false" />
      {:else}
        <span class="toast-fallback">캡처 저장됨</span>
      {/if}
      {#if dragError}
        <span class="toast-caption toast-error" role="status">파일을 끌어 놓을 수 없어요.</span>
      {:else if toastStatus}
        <span
          class="toast-caption toast-status"
          class:toast-error={toastStatusError}
          role="status"
        >{toastStatus}</span>
      {:else if preview}
        <span class="toast-caption">{shot.name}</span>
      {/if}
    </button>
    <div class="toast-actions">
      <button
        class="toast-action-btn"
        title="최근 캡처 열기"
        aria-label="최근 캡처 열기"
        onpointerdown={(e) => e.stopPropagation()}
        onclick={() => { if (shot) void invoke('open_history', { captureId: shot.id }); }}
      >
        <History size={13} />
      </button>
      <button
        class="toast-action-btn"
        title="텍스트 복사"
        aria-label={shot.name + ' 텍스트 복사'}
        disabled={copyingText}
        onpointerdown={(e) => e.stopPropagation()}
        onclick={copyText}
      >
        <ScanText size={12} /> <span>텍스트</span>
      </button>
      <button
        class="toast-action-btn"
        title="빠른 주석 편집"
        aria-label={shot.name + ' 주석 편집'}
        onpointerdown={(e) => e.stopPropagation()}
        onclick={(e) => {
          e.stopPropagation();
          if (shot) void invoke('open_preview', { ids: [shot.id], edit: true });
        }}
      >
        <Pencil size={12} /> <span>편집</span>
      </button>
    </div>
  </div>
{/if}
