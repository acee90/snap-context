<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { Scan, AppWindow, Monitor, Lasso, X, Copy } from '@lucide/svelte';
  import { invoke, listen, type Mode, type Frame, type Point, type Rect } from './api';
  import { keyLabel, matches } from './keymap.svelte';
  import { loose, snap, type Snapped } from './snap';
  let frame = $state<Frame | null>(null),
    preview = $state(''),
    mode = $state<Mode>('region');
  // `pressed` and `cursor` follow the pointer; `start` and `end` are the corners after snapping.
  let pressed = $state<Point | null>(null),
    start = $state<Snapped | null>(null),
    free = $state(false),
    cursor = $state<Point | null>(null),
    path = $state<Point[]>([]);
  // The chosen area, waiting for copy or capture. `box` places the buttons next to it.
  let picked = $state<{ selection: object; box: Rect } | null>(null);
  let barWidth = $state(0),
    barHeight = $state(0);
  let busy = $state(false),
    toolsVisible = $state(true),
    hint = $state('');
  let background = $state<HTMLImageElement>(),
    generation = 0,
    closedToken = 0;
  const buttons = {
    region: { label: '사각형', icon: Scan },
    window: { label: '창', icon: AppWindow },
    screen: { label: '전체 화면', icon: Monitor },
    freeform: { label: '자유형', icon: Lasso },
  };
  const order = $derived<Mode[]>(
    frame?.mac ? ['screen', 'window', 'region'] : ['region', 'window', 'screen', 'freeform'],
  );
  // Shown on the mode buttons; the keys themselves come from the shortcut settings.
  const keys = $derived<Record<Mode, string>>({
    region: keyLabel('overlay.region'),
    window: keyLabel('overlay.window'),
    screen: keyLabel('overlay.screen'),
    freeform: keyLabel('overlay.freeform'),
  });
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
  const edges = $derived(frame?.windows.map((w) => w.rect) ?? []);
  const end = $derived(mode === 'region' && start && cursor ? corner(cursor, start) : null);
  // Where a drag would start, shown before the button goes down.
  const aim = $derived(mode === 'region' && !start && !picked && !busy && cursor ? corner(cursor) : null);
  function corner(p: Point, from?: Point): Snapped {
    return free ? loose(p) : snap(p, edges, { w: innerWidth, h: innerHeight }, from);
  }
  const rect = $derived.by((): Rect | null => {
    if (picked) return mode === 'freeform' ? null : picked.box;
    if (mode === 'window') return hovered?.rect ?? null;
    if (start && end)
      return {
        x: Math.min(start.x, end.x),
        y: Math.min(start.y, end.y),
        w: Math.abs(end.x - start.x),
        h: Math.abs(end.y - start.y),
      };
    return null;
  });
  // Below the area at its right end, where the drag usually stops; above or inside at the edges.
  const bar = $derived.by(() => {
    if (!picked) return null;
    const { x, y, w, h } = picked.box;
    const [top, bottom] = [y * innerHeight, (y + h) * innerHeight];
    const left = (x + w) * innerWidth - barWidth;
    // The shutter sticks out of the bar, so leave room for it.
    const gap = 18;
    return {
      left: Math.max(8, Math.min(left, innerWidth - barWidth - 8)),
      top:
        bottom + barHeight + gap * 2 <= innerHeight
          ? bottom + gap
          : top - barHeight - gap * 2 >= 0
            ? top - barHeight - gap
            : Math.min(bottom, innerHeight) - barHeight - gap,
    };
  });
  let labelWidth = $state(0),
    labelHeight = $state(0);
  // Above the area so it hides nothing, else beside it; inside only when neither is free.
  const label = $derived.by(() => {
    if (!rect || !(start || (picked && mode === 'region'))) return null;
    const top = rect.y * innerHeight;
    const left = Math.max(4, Math.min(rect.x * innerWidth, innerWidth - labelWidth - 4));
    const above = top - labelHeight - 6;
    const underBar = bar && bar.top < top && bar.left < left + labelWidth + 8;
    if (above >= 4 && !underBar) return { left, top: above };
    const beside = rect.x * innerWidth - labelWidth - 6;
    if (beside >= 4) return { left: beside, top: Math.min(top, innerHeight - labelHeight - 4) };
    return { left: left + 6, top: top + 6 };
  });
  const announcement = $derived(
    picked
      ? `${mode === 'window' ? '창을' : '영역을'} 골랐어요. Enter로 캡처, ${frame?.mac ? 'Command C' : 'Ctrl C'}로 복사, Esc로 취소.`
      : hint,
  );
  const message = $derived(
    hint ||
      (mode === 'region'
        ? '드래그해서 영역 선택 · 창 테두리에 붙어요'
        : mode === 'window'
          ? hovered?.title || hovered?.app || '캡처할 창 클릭'
          : mode === 'screen'
            ? '클릭해서 전체 화면 캡처'
            : '드래그해서 자유형 영역 그리기'),
  );
  function reset() {
    picked = null;
    start = null;
    free = false;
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
  async function load(readyToken?: number) {
    if (readyToken !== undefined && readyToken <= closedToken) return;
    const request = ++generation;
    let token = readyToken;
    try {
      const info = await invoke<Frame | null>('capture_info');
      if (!info || info.token <= closedToken || request !== generation) return;
      token = info.token;
      const bytes = await invoke<ArrayBuffer>('capture_preview', { token: info.token });
      if (info.token <= closedToken || request !== generation) return;
      const previous = preview;
      reset();
      frame = info;
      mode = info.mode;
      preview = URL.createObjectURL(new Blob([bytes], { type: 'image/png' }));
      if (previous) URL.revokeObjectURL(previous);
      await tick();
      if (!background || request !== generation) return;
      await background.decode();
      if (request === generation) await invoke('reveal_capture', { token: info.token });
    } catch (e) {
      if (request === generation && token !== undefined && token > closedToken) {
        await invoke('capture_failed', { token, message: String(e) });
      }
    }
  }
  onMount(() => {
    const subs = [
      listen<number>('capture-ready', ({ payload }) => {
        void load(payload);
      }),
      listen<number>('capture-closed', ({ payload }) => {
        closedToken = Math.max(closedToken, payload);
        if (frame && frame.token <= closedToken) release();
      }),
      listen<[number, Mode]>('capture-mode', ({ payload: [token, value] }) => {
        if (frame?.token !== token) return;
        mode = value;
        picked = null;
        start = null;
        path = [];
        hint = '';
      }),
      listen<[number, string]>('capture-picked', ({ payload: [token, label] }) => {
        if (frame?.token !== token || label === getCurrentWindow().label) return;
        picked = null;
        path = [];
      }),
    ];
    void Promise.all(subs).then(() => load());
    return () => {
      release();
      for (const sub of subs) void sub.then((off) => off());
    };
  });
  function setMode(value: Mode) {
    if (frame && !busy) void invoke('set_capture_mode', { token: frame.token, mode: value });
  }
  const clamp = (v: number) => Math.max(0, Math.min(1, v));
  function point(e: PointerEvent): Point {
    return { x: clamp(e.clientX / innerWidth), y: clamp(e.clientY / innerHeight) };
  }
  function pick(selection: object, box: Rect) {
    if (!frame) return;
    picked = { selection, box };
    void invoke('pick_capture', { token: frame.token });
  }
  // Copying leaves nothing behind; capturing also saves a file and shows it bottom-right.
  async function finish(save: boolean) {
    const selection = mode === 'screen' ? { mode } : picked?.selection;
    if (!frame || busy || !selection) return;
    const { token } = frame;
    busy = true;
    try {
      await invoke('finish_capture', { token, selection, save });
    } catch (e) {
      await invoke('capture_failed', { token, message: String(e) });
    }
  }
  async function cancel() {
    if (frame && !busy) await invoke('cancel_capture', { token: frame.token });
  }
  function down(e: PointerEvent) {
    if (!frame || busy || e.button !== 0) return;
    cursor = point(e);
    hint = '';
    picked = null;
    path = [];
    if (mode === 'screen') {
      void finish(true);
      return;
    }
    if (mode === 'window') {
      const pos = cursor;
      const w = frame.windows.find(
        ({ rect: r }) => pos.x >= r.x && pos.x < r.x + r.w && pos.y >= r.y && pos.y < r.y + r.h,
      );
      if (w) pick({ mode, id: w.id }, { ...w.rect });
      else hint = '이 위치에 선택할 창이 없어요.';
      return;
    }
    free = e.altKey;
    pressed = cursor;
    start = mode === 'region' ? corner(cursor) : loose(cursor);
    path = mode === 'freeform' ? [cursor] : [];
    (e.currentTarget as Element).setPointerCapture(e.pointerId);
  }
  // Drops the area and stays open, so another one can be drawn right away.
  function abortDrag() {
    if ((!start && !picked) || busy) return;
    picked = null;
    start = null;
    pressed = null;
    path = [];
    hint = '취소했어요. 다시 드래그하세요.';
  }
  function move(e: PointerEvent) {
    cursor = point(e);
    // A second button pressed during a drag arrives as a move, not as another pointerdown.
    if (start && e.buttons & 2) {
      abortDrag();
      return;
    }
    free = e.altKey;
    if (mode === 'freeform' && start && path.length < 16383) {
      const samples = e.getCoalescedEvents?.() ?? [];
      for (const sample of samples.slice(0, 16382 - path.length)) path.push(point(sample));
      path.push(cursor);
    }
  }
  function up(e: PointerEvent) {
    if (!start || busy) return;
    cursor = point(e);
    free = e.altKey;
    if (mode === 'region') {
      // Snapping can move the corners apart, so a plain click must not count as a drag.
      const dragged =
        pressed &&
        Math.abs(cursor.x - pressed.x) * innerWidth >= 1 &&
        Math.abs(cursor.y - pressed.y) * innerHeight >= 1;
      if (dragged && rect && rect.w * innerWidth >= 1 && rect.h * innerHeight >= 1)
        pick({ mode, rect: { ...rect } }, { ...rect });
      else hint = '드래그해서 영역을 지정하세요.';
    } else if (mode === 'freeform' && path.length >= 3) {
      path.push(cursor);
      const [xs, ys] = [path.map((p) => p.x), path.map((p) => p.y)];
      const [x, y] = [Math.min(...xs), Math.min(...ys)];
      pick({ mode, points: [...path] }, { x, y, w: Math.max(...xs) - x, h: Math.max(...ys) - y });
    }
    start = null;
    if (!picked) path = [];
  }
  function key(e: KeyboardEvent) {
    if (!frame || busy || e.isComposing) return;
    if (e.key === 'Alt' && mode === 'region') {
      // Keep Windows from moving the focus to the window menu.
      e.preventDefault();
      free = true;
      return;
    }
    const plain = !e.metaKey && !e.ctrlKey && !e.altKey;
    if (e.key === 'Escape' && plain) {
      e.preventDefault();
      void cancel();
      return;
    }
    if (matches(e, 'overlay.hideTools')) {
      toolsVisible = !toolsVisible;
      return;
    }
    const ready = picked || mode === 'screen';
    // Enter on a focused button presses that button instead.
    if (e.key === 'Enter' && plain && ready && !(e.target as Element).closest?.('.pick-bar')) {
      e.preventDefault();
      void finish(true);
      return;
    }
    const command = frame.mac ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey;
    if (e.code === 'KeyC' && command && !e.altKey && !e.shiftKey) {
      e.preventDefault();
      if (ready) void finish(false);
      return;
    }
    if (frame.mac && e.code === 'Space' && plain && (mode === 'region' || mode === 'window')) {
      e.preventDefault();
      setMode(mode === 'region' ? 'window' : 'region');
      return;
    }
    const m = order.find((m) => matches(e, 'overlay.' + m));
    if (m) {
      e.preventDefault();
      setMode(m);
    }
  }
</script>

<svelte:window
  oncontextmenu={(e) => e.preventDefault()}
  onmousedown={(e) => {
    if (e.button === 2) abortDrag();
  }}
  onkeydown={key}
  onkeyup={(e) => {
    if (e.key !== 'Alt' || !free) return;
    e.preventDefault();
    free = false;
  }}
/>
{#snippet actions(mac: boolean)}
  <!-- Icons only, so the name and key show at once on hover instead of a slow native tooltip. -->
  <button class="pick-side" aria-label="취소" data-tip="취소  Esc" onclick={cancel}>
    <X size={20} aria-hidden="true" />
  </button>
  <button
    class="shutter"
    aria-label="캡처"
    data-tip="캡처  Enter"
    onclick={() => finish(true)}><span></span></button
  >
  <button
    class="pick-side"
    aria-label="클립보드에만 복사"
    data-tip={'복사만  ' + (mac ? '⌘C' : 'Ctrl+C')}
    onclick={() => finish(false)}
  >
    <Copy size={18} aria-hidden="true" />
  </button>
{/snippet}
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
      onpointerleave={() => {
        if (mode === 'region' && !start) cursor = null;
      }}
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
          <rect class="selection-shade" width="1000" height="1000" mask="url(#cut)" />
          {#if rect}
            {#each ['outline-edge', 'outline'] as line}<rect
                class={line}
                x={rect.x * 1000}
                y={rect.y * 1000}
                width={rect.w * 1000}
                height={rect.h * 1000}
                vector-effect="non-scaling-stroke"
              />{/each}
            {#each [start, end] as c}
              {#if c?.onX}<path
                  class="snapped"
                  d="M{c.x * 1000} {rect.y * 1000}v{rect.h * 1000}"
                  vector-effect="non-scaling-stroke"
                />{/if}
              {#if c?.onY}<path
                  class="snapped"
                  d="M{rect.x * 1000} {c.y * 1000}h{rect.w * 1000}"
                  vector-effect="non-scaling-stroke"
                />{/if}
            {/each}
          {:else if aim && (aim.onX || aim.onY)}
            {@const [x, y] = [aim.x * 1000, aim.y * 1000]}
            {@const [dx, dy] = [60000 / innerWidth, 60000 / innerHeight]}
            {#if aim.onX}<path
                class="snapped"
                d="M{x} {y - dy}v{dy * 2}"
                vector-effect="non-scaling-stroke"
              />{/if}
            {#if aim.onY}<path
                class="snapped"
                d="M{x - dx} {y}h{dx * 2}"
                vector-effect="non-scaling-stroke"
              />{/if}
            <path class="snap-point" d="M{x} {y}h0" vector-effect="non-scaling-stroke" />
          {:else if path.length > 1}
            {#each ['outline-edge', 'outline'] as line}<polyline
                class={line}
                points={path.map((p) => p.x * 1000 + ',' + p.y * 1000).join(' ')}
                vector-effect="non-scaling-stroke"
              />{/each}{/if}
        </svg>
      {/if}
      {#if rect && label}<span
          class="dimensions"
          bind:offsetWidth={labelWidth}
          bind:offsetHeight={labelHeight}
          style:left={label.left + 'px'}
          style:top={label.top + 'px'}
        >
          {Math.round(rect.w * frame.width)} × {Math.round(rect.h * frame.height)}
        </span>{/if}
      {#if start && cursor}<span
          class="drag-hint"
          style:left={Math.min(cursor.x * innerWidth + 16, innerWidth - 150) + 'px'}
          style:top={Math.min(cursor.y * innerHeight + 18, innerHeight - 32) + 'px'}
          >오른쪽 클릭으로 취소</span
        >{/if}
    </div>
    <p class="overlay-announcement" role="status">{announcement}</p>
    {#if bar && !busy}
      <div
        class="pick-bar"
        class:tips-above={bar.top + barHeight + 48 > innerHeight}
        role="group"
        aria-label="선택한 영역"
        bind:offsetWidth={barWidth}
        bind:offsetHeight={barHeight}
        style:left={bar.left + 'px'}
        style:top={bar.top + 'px'}
      >
        {@render actions(frame.mac)}
      </div>
    {/if}
    {#if toolsVisible && !start && !picked}
      <div class="capture-tools">
        <div class="modebar" role="group" aria-label="캡처 모드">
          {#each order as m}
            {@const Icon = buttons[m].icon}
            <button
              class:current={mode === m}
              aria-pressed={mode === m}
              aria-label={buttons[m].label}
              title={buttons[m].label + ' (' + keys[m] + ')'}
              onclick={() => setMode(m)}
            >
              <Icon size={16} /><span>{buttons[m].label}</span><kbd>{keys[m]}</kbd>
            </button>
          {/each}
          <i aria-hidden="true"></i><button
            class="bar-close"
            aria-label="캡처 취소"
            title="취소 (Esc)"
            onclick={cancel}><X size={16} /></button
          >
        </div>
        {#if mode === 'screen'}
          <div class="pick-bar" role="group" aria-label="전체 화면">
            {@render actions(frame.mac)}
          </div>
        {/if}
        <div class="capture-hint">
          <span class="capture-hint-message">{message}</span>
          <span class="capture-hint-shortcuts">{mode === 'region' ? (frame.mac ? '⌥' : 'Alt') + ' 자석 끄기 · ' : ''}{keyLabel('overlay.hideTools')} 도구 숨기기 · Esc 취소</span>
        </div>
      </div>
    {/if}
  </div>
{/if}
