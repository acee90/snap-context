<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { Check, Image as ImageIcon, PenLine, Trash2 } from '@lucide/svelte';
  import { invoke, listen, type Capture, type Toast } from './api';

  let item = $state<Capture | null>(null);
  let copied = $state(false);
  // Each new result plays its entrance once, held at its first frame until the window is shown.
  let arrival = $state(0);
  let arriving = $state(false);
  let url = $state('');
  let busy = $state(false);
  let error = $state('');
  let errorTimer: ReturnType<typeof setTimeout> | undefined;
  let gesture: { pointer: number; x: number; y: number } | null = null;
  let didDrag = false;
  let hovering = false;
  const saved = $derived(item?.deleteAt === null);

  function fail(e: unknown) {
    clearTimeout(errorTimer);
    error = String(e);
    errorTimer = setTimeout(() => (error = ''), 4500);
  }
  async function act(action: (id: number) => Promise<unknown>) {
    if (busy || !item) return;
    busy = true;
    try {
      await action(item.id);
    } catch (e) {
      fail(e);
    } finally {
      busy = false;
    }
  }
  const save = () =>
    act(async (id) => {
      const kept = !saved;
      await invoke('set_capture_kept', { ids: [id], kept });
      if (item?.id === id) item.deleteAt = kept ? null : 0;
    });
  const edit = () => act((id) => invoke('open_preview', { ids: [id], edit: true }));
  // Moves the capture to the trash; the backend closes the window.
  const remove = () => act((id) => invoke('delete_captures', { ids: [id] }));

  function startGesture(e: PointerEvent) {
    didDrag = false;
    if (e.button !== 0 || !e.isPrimary) return;
    gesture = { pointer: e.pointerId, x: e.clientX, y: e.clientY };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }
  function moveGesture(e: PointerEvent) {
    if (!item || !gesture || gesture.pointer !== e.pointerId || !(e.buttons & 1)) return;
    if (Math.hypot(e.clientX - gesture.x, e.clientY - gesture.y) < 5) return;
    gesture = null;
    didDrag = true;
    void invoke('drag_files', { ids: [item.id] }).catch(fail);
  }
  function endGesture(e: PointerEvent) {
    if (gesture?.pointer === e.pointerId) gesture = null;
  }
  function openHistory(e: MouseEvent) {
    if (item && (!didDrag || e.detail === 0)) void invoke('open_history', { captureId: item.id });
    didDrag = false;
  }
  // The window can appear under the pointer without an enter event, so moves count too.
  function hover(value: boolean) {
    if (hovering === value) return;
    hovering = value;
    void invoke('set_toast_hover', { hovered: value });
  }

  onMount(() => {
    let newest = 0;
    let mounted = true;

    async function display({ revision, item: next, copied: note }: Toast) {
      if (!(next || note) || revision <= newest || !mounted) return;
      newest = revision;
      let loaded = '';
      if (next) {
        try {
          const bytes = await invoke<ArrayBuffer>('thumbnail', { id: next.id });
          loaded = URL.createObjectURL(new Blob([bytes], { type: 'image/png' }));
          const image = new Image();
          image.src = loaded;
          await image.decode();
        } catch {
          URL.revokeObjectURL(loaded);
          loaded = '';
        }
      }
      if (!mounted || newest !== revision) {
        URL.revokeObjectURL(loaded);
        return;
      }
      if (note || next?.id !== item?.id) {
        arrival += 1;
        arriving = true;
      }
      const old = url;
      url = loaded;
      item = next;
      copied = note;
      error = '';
      hovering = false;
      await tick();
      URL.revokeObjectURL(old);
      try {
        await invoke('present_toast', { revision });
      } finally {
        if (newest === revision) arriving = false;
      }
    }

    const listener = listen<Toast>('toast-changed', (e) => void display(e.payload));
    void listener.then(() => invoke<Toast>('current_toast')).then(display);
    return () => {
      mounted = false;
      clearTimeout(errorTimer);
      URL.revokeObjectURL(url);
      void listener.then((off) => off());
    };
  });
</script>

{#key arrival}
  {#if copied}
    <p class="toast-tray toast-copied" class:arriving role="status">
      <Check size={16} aria-hidden="true" />클립보드에 복사했어요
    </p>
  {:else if item}
    <div
      class="toast-tray"
      class:arriving
      role="group"
      aria-label="방금 찍은 캡처"
      onpointerenter={() => hover(true)}
      onpointermove={() => hover(true)}
      onpointerleave={() => hover(false)}
    >
      <p class="toast-done" role="status"><Check size={13} aria-hidden="true" />캡처하고 복사했어요</p>
      <button
        class="toast-image"
        aria-label={item.name + ' 최근 캡처에서 보기'}
        title="끌어서 첨부 · 클릭해 최근 캡처 열기"
        onpointerdown={startGesture}
        onpointermove={moveGesture}
        onpointerup={endGesture}
        onpointercancel={endGesture}
        onlostpointercapture={endGesture}
        onclick={openHistory}
      >
        {#if url}
          <img src={url} alt="" draggable="false" />
        {:else}
          <ImageIcon size={22} aria-hidden="true" />
        {/if}
      </button>
      <div class="toast-actions">
        <button
          class="toast-save"
          aria-pressed={saved}
          disabled={busy}
          title={saved
            ? '저장했어요. 다시 누르면 임시로 돌아가요'
            : '저장하면 자동으로 지워지지 않아요'}
          onclick={save}>{saved ? '저장됨' : '저장'}</button
        >
        <button
          class="toast-icon"
          title="편집"
          aria-label={item.name + ' 편집'}
          disabled={busy}
          onclick={edit}><PenLine size={14} /></button
        >
        <button
          class="toast-icon danger-action"
          title="휴지통으로 삭제"
          aria-label={item.name + ' 삭제'}
          disabled={busy}
          onclick={remove}><Trash2 size={14} /></button
        >
      </div>
      {#if error}<p class="toast-error" role="alert">{error}</p>{/if}
    </div>
  {/if}
{/key}
