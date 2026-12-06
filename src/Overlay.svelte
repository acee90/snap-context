<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { Scan, AppWindow, Monitor, Lasso, X } from '@lucide/svelte';
  import { invoke, listen, type Mode, type Frame, type Point, type Rect } from './api';
  let frame = $state<Frame | null>(null),
    preview = $state(''),
    mode = $state<Mode>('region');
  let start = $state<Point | null>(null),
    cursor = $state<Point | null>(null),
    path = $state<Point[]>([]);
  let busy = $state(false),
    toolsVisible = $state(true),
    hint = $state('');
  let background = $state<HTMLImageElement>(),
    generation = 0;
  const buttons = {
    region: { label: '사각형', icon: Scan },
    window: { label: '창', icon: AppWindow },
    screen: { label: '전체 화면', icon: Monitor },
    freeform: { label: '자유형', icon: Lasso },
  };
  const order = $derived<Mode[]>(
    frame?.mac ? ['screen', 'window', 'region'] : ['region', 'window', 'screen', 'freeform'],
  );
  const keys = $derived<Record<Mode, string>>(
    frame?.mac
      ? { screen: '3', region: '4', window: 'Space', freeform: '' }
      : { region: '1', window: '2', screen: '3', freeform: '4' },
  );
  const hovered = $derived(
    frame?.windows.find(
      (w) =>
        cursor &&
        cursor.x >= w.rect.x &&
        cursor.x < w.rect.x + w.rect.w &&
        cursor.y >= w.rect.y &&
        cursor.y < w.rect.y + w.rect.h,
    ),
  );
  const rect = $derived.by((): Rect | null => {
    if (mode === 'window') return hovered?.rect ?? null;
    if (mode === 'region' && start && cursor)
      return {
        x: Math.min(start.x, cursor.x),
        y: Math.min(start.y, cursor.y),
        w: Math.abs(cursor.x - start.x),
        h: Math.abs(cursor.y - start.y),
      };
    return null;
  });
  const message = $derived(
    hint ||
      (mode === 'region'
        ? '드래그해서 영역 선택'
        : mode === 'window'
          ? hovered?.title || hovered?.app || '캡처할 창 클릭'
          : mode === 'screen'
            ? '클릭 또는 Enter로 전체 화면 캡처'
            : '드래그해서 자유형 영역 그리기'),
  );
  function reset() {
    start = null;
    path = [];
    cursor = null;
    busy = false;
    hint = '';
    toolsVisible = true;
  }
  function release() {
    generation++;
    if (preview) URL.revokeObjectURL(preview);
    preview = '';
    frame = null;
    reset();
  }
  async function load() {
    const request = ++generation;
    let nextUrl = '';
    try {
      const info = await invoke<Frame | null>('capture_info');
      if (!info || request !== generation) return;
      const bytes = await invoke<ArrayBuffer>('capture_preview', { token: info.token });
      if (request !== generation) return;
      nextUrl = URL.createObjectURL(new Blob([bytes], { type: 'image/jpeg' }));
      const previous = preview;
      reset();
      frame = info;
      mode = info.mode;
      preview = nextUrl;
      if (previous) URL.revokeObjectURL(previous);
      await tick();
      if (!background || request !== generation) return;
      await background.decode();
      if (request === generation) await invoke('reveal_capture', { token: info.token });
    } catch (e) {
      if (request === generation) {
        await invoke('capture_failed', { message: String(e) });
      }
    }
  }
  onMount(() => {
    const subs = [
      listen('capture-ready', () => {
        void load();
      }),
      listen('capture-closed', release),
    ];
    void Promise.all(subs).then(load);
    return () => {
      release();
      for (const sub of subs) void sub.then((off) => off());
    };
  });
  function setMode(value: Mode) {
    if (busy) return;
    mode = value;
    start = null;
    path = [];
    hint = '';
  }
  const clamp = (v: number) => Math.max(0, Math.min(1, v));
  function point(e: PointerEvent): Point {
    return { x: clamp(e.clientX / innerWidth), y: clamp(e.clientY / innerHeight) };
  }
  async function finish(selection: object) {
    if (!frame || busy) return;
    busy = true;
    try {
      await invoke('finish_capture', { token: frame.token, selection });
    } catch (e) {
      await invoke('capture_failed', { message: String(e) });
    }
  }
  async function cancel() {
    if (!busy) await invoke('cancel_capture');
  }
  function down(e: PointerEvent) {
    if (!frame || busy || e.button !== 0) return;
    cursor = point(e);
    hint = '';
    if (mode === 'screen') {
      void finish({ mode });
      return;
    }
    if (mode === 'window') {
      const pos = cursor;
      const w = frame.windows.find(
        ({ rect: r }) => pos.x >= r.x && pos.x < r.x + r.w && pos.y >= r.y && pos.y < r.y + r.h,
      );
      if (w) void finish({ mode, id: w.id });
      else hint = '이 위치에 선택할 창이 없어요.';
      return;
    }
    start = cursor;
    path = mode === 'freeform' ? [cursor] : [];
    (e.currentTarget as Element).setPointerCapture(e.pointerId);
  }
  function move(e: PointerEvent) {
    cursor = point(e);
    if (mode === 'freeform' && start && path.length < 16383) {
      const samples = e.getCoalescedEvents?.() ?? [];
      for (const sample of samples.slice(0, 16382 - path.length)) path.push(point(sample));
      path.push(cursor);
    }
  }
  function up(e: PointerEvent) {
    if (!start || busy) return;
    const end = point(e);
    if (mode === 'region') {
      const r = {
        x: Math.min(start.x, end.x),
        y: Math.min(start.y, end.y),
        w: Math.abs(end.x - start.x),
        h: Math.abs(end.y - start.y),
      };
      if (r.w * innerWidth >= 1 && r.h * innerHeight >= 1) void finish({ mode, rect: r });
      else hint = '드래그해서 영역을 지정하세요.';
    } else if (mode === 'freeform' && path.length >= 3) {
      void finish({ mode, points: [...path, end] });
    }
    start = null;
    path = [];
  }
  function key(e: KeyboardEvent) {
    if (!frame || busy || e.metaKey || e.ctrlKey || e.altKey) return;
    if (e.key === 'Escape') {
      e.preventDefault();
      void cancel();
      return;
    }
    if (e.key.toLowerCase() === 'h') {
      toolsVisible = !toolsVisible;
      return;
    }
    if (e.key === 'Enter' && mode === 'screen') {
      e.preventDefault();
      void finish({ mode });
      return;
    }
    if (frame.mac && e.code === 'Space' && (mode === 'region' || mode === 'window')) {
      e.preventDefault();
      setMode(mode === 'region' ? 'window' : 'region');
      return;
    }
    const m = order.find((m) => keys[m] === e.key);
    if (m) {
      e.preventDefault();
      setMode(m);
    }
  }
</script>

<svelte:window onkeydown={key} />
{#if frame}
  <div class="overlay" class:mac={frame.mac}>
    <img class="frozen" src={preview} bind:this={background} alt="" draggable="false" />
    <div
      class="surface"
      role="presentation"
      class:aim={mode === 'region' || mode === 'freeform'}
      onpointerdown={down}
      onpointermove={move}
      onpointerup={up}
      onpointercancel={() => {
        start = null;
        path = [];
      }}
    >
      {#if mode !== 'screen'}
        <svg
          class="selection-mask"
          viewBox="0 0 1000 1000"
          preserveAspectRatio="none"
          aria-hidden="true"
        >
          <defs
            ><mask id="cut"
              ><rect width="1000" height="1000" fill="white" />
              {#if rect}<rect
                  x={rect.x * 1000}
                  y={rect.y * 1000}
                  width={rect.w * 1000}
                  height={rect.h * 1000}
                  fill="black"
                />
              {:else if path.length > 1}<polygon
                  points={path.map((p) => p.x * 1000 + ',' + p.y * 1000).join(' ')}
                  fill="black"
                  fill-rule="evenodd"
                />{/if}
            </mask></defs
          >
          <rect width="1000" height="1000" mask="url(#cut)" fill="rgba(12,21,20,.36)" />
          {#if rect}<rect
              x={rect.x * 1000}
              y={rect.y * 1000}
              width={rect.w * 1000}
              height={rect.h * 1000}
              fill="none"
              stroke="white"
              stroke-width="1.5"
              vector-effect="non-scaling-stroke"
            />
          {:else if path.length > 1}<polyline
              points={path.map((p) => p.x * 1000 + ',' + p.y * 1000).join(' ')}
              fill="none"
              stroke="white"
              stroke-width="1.5"
              vector-effect="non-scaling-stroke"
            />{/if}
        </svg>
      {/if}
      {#if rect && start}<span
          class="dimensions"
          style:left={Math.min(rect.x + 0.005, 0.83) * 100 + '%'}
          style:top={Math.min(rect.y + 0.006, 0.94) * 100 + '%'}
        >
          {Math.round(rect.w * frame.width)} × {Math.round(rect.h * frame.height)}
        </span>{/if}
    </div>
    {#if toolsVisible && !start}
      <div class="capture-tools">
        <div class="modebar" aria-label="캡처 모드">
          {#each order as m}
            {@const Icon = buttons[m].icon}
            <button
              class:current={mode === m}
              aria-pressed={mode === m}
              title={buttons[m].label + ' (' + keys[m] + ')'}
              onclick={() => setMode(m)}
            >
              <Icon size={17} /><span>{buttons[m].label}</span><kbd>{keys[m]}</kbd>
            </button>
          {/each}
          <i></i><button
            class="bar-close"
            aria-label="캡처 취소"
            title="취소 (Esc)"
            onclick={cancel}><X size={17} /></button
          >
        </div>
        <div class="capture-hint">{message}<span>H 도구 숨기기 · Esc 취소</span></div>
      </div>
    {/if}
  </div>
{/if}
