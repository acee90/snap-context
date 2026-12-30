<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { GripVertical, Image as ImageIcon, PenLine, Trash2 } from '@lucide/svelte';
  import { invoke, listen, type Capture, type Toasts } from './api';

  // Matches TOAST_VISIBLE in main.rs, which sizes the window.
  const VISIBLE = 4;

  let items = $state<Capture[]>([]);
  let urls = $state<Record<string, string>>({});
  let busy = $state<number | null>(null);
  let error = $state('');
  let errorTimer: ReturnType<typeof setTimeout> | undefined;
  let gesture: { pointer: number; x: number; y: number; ids: number[] } | null = null;
  let didDrag = false;
  let hovering = false;
  const shown = $derived(items.slice(-VISIBLE));

  const key = (item: Capture) => item.id + ':' + item.digest;

  function fail(e: unknown) {
    clearTimeout(errorTimer);
    error = String(e);
    errorTimer = setTimeout(() => (error = ''), 4500);
  }
  async function act(id: number, action: () => Promise<unknown>) {
    if (busy !== null) return;
    busy = id;
    try {
      await action();
    } catch (e) {
      fail(e);
    } finally {
      busy = null;
    }
  }
  const save = (item: Capture) =>
    act(item.id, async () => {
      const kept = item.deleteAt !== null;
      await invoke('set_capture_kept', { ids: [item.id], kept });
      const current = items.find(({ id }) => id === item.id);
      if (current) current.deleteAt = kept ? null : 0;
    });
  const edit = (item: Capture) =>
    act(item.id, () => invoke('open_preview', { ids: [item.id], edit: true }));
  // Moves the capture to the trash; the backend sends the remaining ones.
  const remove = (item: Capture) =>
    act(item.id, () => invoke('delete_captures', { ids: [item.id] }));

  function startGesture(e: PointerEvent, ids: number[]) {
    didDrag = false;
    if (e.button !== 0 || !e.isPrimary) return;
    gesture = { pointer: e.pointerId, x: e.clientX, y: e.clientY, ids };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }
  function moveGesture(e: PointerEvent) {
    if (!gesture || gesture.pointer !== e.pointerId || !(e.buttons & 1)) return;
    const { ids, x, y } = gesture;
    if (Math.hypot(e.clientX - x, e.clientY - y) < 5) return;
    gesture = null;
    didDrag = true;
    void invoke('drag_files', { ids }).catch(fail);
  }
  function endGesture(e: PointerEvent) {
    if (gesture?.pointer === e.pointerId) gesture = null;
  }
  function openHistory(e: MouseEvent, id: number) {
    if (!didDrag || e.detail === 0) void invoke('open_history', { captureId: id });
    didDrag = false;
  }
  // The window can resize under the pointer without an enter event, so moves count too.
  function hover(value: boolean) {
    if (hovering === value) return;
    hovering = value;
    void invoke('set_toast_hover', { hovered: value });
  }

  onMount(() => {
    let newest = 0;
    let mounted = true;

    async function display({ revision, items: next }: Toasts) {
      if (revision <= newest || !mounted) return;
      newest = revision;
      const loaded: Record<string, string> = {};
      await Promise.all(
        next.slice(-VISIBLE).map(async (item) => {
          const known = urls[key(item)];
          if (known) {
            loaded[key(item)] = known;
            return;
          }
          let url = '';
          try {
            const bytes = await invoke<ArrayBuffer>('thumbnail', { id: item.id });
            url = URL.createObjectURL(new Blob([bytes], { type: 'image/png' }));
            const image = new Image();
            image.src = url;
            await image.decode();
            loaded[key(item)] = url;
          } catch {
            URL.revokeObjectURL(url);
          }
        }),
      );
      const old = Object.values(urls);
      if (!mounted || newest !== revision) {
        for (const url of Object.values(loaded)) if (!old.includes(url)) URL.revokeObjectURL(url);
        return;
      }
      const kept = Object.values(loaded);
      urls = loaded;
      items = next;
      error = '';
      hovering = false;
      await tick();
      for (const url of old) if (!kept.includes(url)) URL.revokeObjectURL(url);
      if (next.length) await invoke('present_toasts', { revision });
    }

    const listener = listen<Toasts>('toasts-changed', (e) => void display(e.payload));
    void listener.then(() => invoke<Toasts>('current_toasts')).then(display);
    return () => {
      mounted = false;
      clearTimeout(errorTimer);
      for (const url of Object.values(urls)) URL.revokeObjectURL(url);
      void listener.then((off) => off());
    };
  });
</script>

{#if items.length}
  <div
    class="toast-tray"
    role="group"
    aria-label={'방금 찍은 캡처 ' + items.length + '장'}
    onpointerenter={() => hover(true)}
    onpointermove={() => hover(true)}
    onpointerleave={() => hover(false)}
  >
    {#each shown as item (item.id)}
      {@const saved = item.deleteAt === null}
      <div class="toast-tile">
        <button
          class="toast-image"
          aria-label={item.name + ' 최근 캡처에서 보기'}
          title="끌어서 첨부 · 클릭해 최근 캡처 열기"
          onpointerdown={(e) => startGesture(e, [item.id])}
          onpointermove={moveGesture}
          onpointerup={endGesture}
          onpointercancel={endGesture}
          onlostpointercapture={endGesture}
          onclick={(e) => openHistory(e, item.id)}
        >
          {#if urls[key(item)]}
            <img src={urls[key(item)]} alt="" draggable="false" />
          {:else}
            <ImageIcon size={22} aria-hidden="true" />
          {/if}
        </button>
        <div class="toast-actions">
          <button
            class="toast-save"
            aria-pressed={saved}
            disabled={busy === item.id}
            title={saved
              ? '저장했어요. 다시 누르면 임시로 돌아가요'
              : '저장하면 자동으로 지워지지 않아요'}
            onclick={() => save(item)}>{saved ? '저장됨' : '저장'}</button
          >
          <button
            class="toast-icon"
            title="편집"
            aria-label={item.name + ' 편집'}
            disabled={busy === item.id}
            onclick={() => edit(item)}><PenLine size={14} /></button
          >
          <button
            class="toast-icon danger-action"
            title="휴지통으로 삭제"
            aria-label={item.name + ' 삭제'}
            disabled={busy === item.id}
            onclick={() => remove(item)}><Trash2 size={14} /></button
          >
        </div>
      </div>
    {/each}
    {#if items.length > 1}
      <button
        class="toast-all"
        title="끌어서 모두 첨부"
        onpointerdown={(e) => startGesture(e, items.map(({ id }) => id))}
        onpointermove={moveGesture}
        onpointerup={endGesture}
        onpointercancel={endGesture}
        onlostpointercapture={endGesture}
      >
        <GripVertical size={18} aria-hidden="true" />
        <span>{items.length}장 모두<br />끌어 넣기</span>
      </button>
    {/if}
    {#if error}<p class="toast-error" role="alert">{error}</p>{/if}
  </div>
{/if}
