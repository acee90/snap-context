<script lang="ts">
  import { onMount, tick } from 'svelte';
  import {
    TextCursor,
    ScanText,
    Copy,
    Maximize2,
    Minus,
    Plus,
    ChevronLeft,
    ChevronRight,
    Square,
    ArrowUpRight,
    Grid2x2,
    Hash,
    Undo2,
    Redo2,
    RotateCcw,
    CopyPlus,
    Check,
    X,
  } from '@lucide/svelte';
  import { devicePixelRatio } from 'svelte/reactivity/window';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { invoke, type Capture } from './api';
  import { keyLabel, matches } from './keymap.svelte';
  import TextLayer from './TextLayer.svelte';

  let { items, edit }: { items: Capture[]; edit: boolean } = $props();

  // Tool ids double as shortcut ids: `editor.rect`, `editor.arrow`, ...
  const tools = [
    { id: 'rect', label: '사각형', icon: Square },
    { id: 'arrow', label: '화살표', icon: ArrowUpRight },
    { id: 'mosaic', label: '모자이크', icon: Grid2x2 },
    { id: 'number', label: '번호', icon: Hash },
  ] as const;
  type Tool = typeof tools[number]['id'];
  type ShapeAnnotation = {
    type: 'rect' | 'arrow' | 'mosaic';
    x1: number;
    y1: number;
    x2: number;
    y2: number;
    color: string;
  };
  type NumberAnnotation = {
    type: 'number';
    x: number;
    y: number;
    color: string;
  };
  type Annotation = ShapeAnnotation | NumberAnnotation;

  const swatches = [
    { id: 'red', value: '#dc2626', label: '빨강' },
    { id: 'blue', value: '#254f82', label: '파랑' },
    { id: 'orange', value: '#d97706', label: '주황' },
  ] as const;

  let capture = $state<Capture | null>(null);
  let ready = $state(false);
  let loading = $state(false);
  let saving = $state(false);
  let copying = false;
  let error = $state('');
  let tool = $state<Tool>('rect');
  let color = $state<string>('#dc2626');
  let annotations = $state<Annotation[]>([]);
  let undone = $state<Annotation[]>([]);
  let draft = $state<ShapeAnnotation | null>(null);
  let canvas = $state<HTMLCanvasElement>();

  let loadSeq = 0;
  let activePointer: number | null = null;
  let baseImage: HTMLImageElement | null = null;
  let baseImageData: ImageData | null = null;

  const hasMosaic = $derived(annotations.some(item => item.type === 'mosaic'));
  const nextStepNumber = $derived(
    annotations.filter((item) => item.type === 'number').length + 1,
  );

  let textMode = $state(true);
  let textLayer = $state<TextLayer>();
  let selection = $state('');
  let status = $state('');
  let failed = $state(false);
  let discard = $state<HTMLDialogElement>();
  let afterDiscard = $state<(() => void) | undefined>();
  let finished = false;
  const mod = navigator.platform.includes('Mac') ? '⌘' : 'Ctrl+';

  export function setEditing(editing: boolean) {
    if (saving || draft) return;
    textMode = !editing;
    selection = '';
    document.getSelection()?.removeAllRanges();
  }

  function chooseTool(value: Tool) {
    setEditing(true);
    tool = value;
  }

  const zoomSteps = [10, 25, 50, 75, 90, 100, 110, 125, 150, 175, 200, 250, 300, 400];
  const zoomKey = 'snapcontext.preview.zoom';
  const fit = 0;
  let zoom = $state(initialZoom());
  let viewport = $state<HTMLDivElement>();
  let page = $state<HTMLDivElement>();
  const density = $derived(devicePixelRatio.current || 1);

  function initialZoom() {
    try {
      const saved = localStorage.getItem(zoomKey);
      if (saved === 'fit') return fit;
      if (zoomSteps.includes(Number(saved))) return Number(saved);
    } catch { /* The preview also works without persistent storage. */ }
    return 100;
  }

  async function changeZoom(next: number, pointer?: WheelEvent) {
    if (next === zoom || !viewport || !page || draft) return;
    const view = viewport.getBoundingClientRect();
    const before = page.getBoundingClientRect();
    const x = pointer?.clientX ?? view.left + viewport.clientWidth / 2;
    const y = pointer?.clientY ?? view.top + viewport.clientHeight / 2;
    const anchorX = Math.max(0, Math.min(1, (x - before.left) / before.width));
    const anchorY = Math.max(0, Math.min(1, (y - before.top) / before.height));
    zoom = next;
    try {
      localStorage.setItem(zoomKey, zoom === fit ? 'fit' : String(zoom));
    } catch { /* Keep the session setting. */ }
    await tick();
    if (!viewport || !page) return;
    const after = page.getBoundingClientRect();
    viewport.scrollBy(after.left + after.width * anchorX - x, after.top + after.height * anchorY - y);
  }

  function stepZoom(direction: number, pointer?: WheelEvent) {
    if (!capture || !page) return;
    const current = zoom || Math.round(page.getBoundingClientRect().width * density * 100 / capture.width);
    const value = direction > 0
      ? zoomSteps.find(step => step > current)
      : [...zoomSteps].reverse().find(step => step < current);
    if (value !== undefined) void changeZoom(value, pointer);
  }

  function wheelZoom(event: WheelEvent) {
    if (!(event.ctrlKey || event.metaKey) || !event.deltaY) return;
    event.preventDefault();
    stepZoom(-event.deltaY, event);
  }

  type Page = {
    item: Capture;
    marks: Annotation[];
    redo: Annotation[];
    copy?: Capture;
  };
  let pages = $state<Page[]>([]);
  let index = $state(0);
  const batch = $derived(pages.length > 1);

  function remember() {
    const page = pages[index];
    if (page.marks !== annotations) page.copy = undefined;
    page.marks = annotations;
    page.redo = undone;
  }

  function navigate(next: number) {
    if (saving || draft || next === index || next < 0 || next >= pages.length) return;
    remember();
    void loadCapture(next);
  }

  async function loadCapture(next: number) {
    index = next;
    const { item, marks, redo } = pages[next];
    const seq = ++loadSeq;
    capture = item;
    selection = status = '';
    failed = false;
    viewport?.scrollTo(0, 0);
    ready = false;
    loading = true;
    error = '';
    annotations = marks;
    undone = redo;
    draft = null;
    activePointer = null;
    baseImageData = null;
    baseImage = null;
    try {
      const bytes = await invoke<ArrayBuffer>('preview_capture', { id: item.id });
      if (seq !== loadSeq) return;
      const url = URL.createObjectURL(new Blob([bytes], { type: 'image/png' }));
      try {
        const img = new Image();
        img.src = url;
        await img.decode();
        if (seq !== loadSeq) return;
        const w = img.naturalWidth;
        const h = img.naturalHeight;
        baseImage = img;
        ready = true;
        loading = false;
        await tick();
        if (seq !== loadSeq || !canvas) return;
        canvas.width = w;
        canvas.height = h;
        draw();
      } finally {
        URL.revokeObjectURL(url);
      }
    } catch (e) {
      if (seq === loadSeq) {
        error = String(e);
        loading = false;
      }
    }
  }

  function drawMosaicRegion(
    ctx: CanvasRenderingContext2D,
    item: ShapeAnnotation,
    block: number,
    isDraft: boolean,
  ) {
    if (!baseImage) return;
    // Only mosaics need an extra full-resolution copy of the raw pixels.
    if (!baseImageData) {
      const source = document.createElement('canvas');
      source.width = baseImage.naturalWidth;
      source.height = baseImage.naturalHeight;
      const ctx = source.getContext('2d')!;
      ctx.drawImage(baseImage, 0, 0);
      baseImageData = ctx.getImageData(0, 0, source.width, source.height);
    }
    const { width: imgW, height: imgH, data } = baseImageData;
    const rx = Math.max(0, Math.floor(Math.min(item.x1, item.x2)));
    const ry = Math.max(0, Math.floor(Math.min(item.y1, item.y2)));
    const right = Math.min(imgW, Math.ceil(Math.max(item.x1, item.x2)));
    const bottom = Math.min(imgH, Math.ceil(Math.max(item.y1, item.y2)));
    const rw = right - rx;
    const rh = bottom - ry;
    if (rw < 2 || rh < 2) return;

    const sampleStep = Math.max(1, Math.floor(block / 4));
    for (let by = 0; by < rh; by += block) {
      const bh = Math.min(block, rh - by);
      for (let bx = 0; bx < rw; bx += block) {
        const bw = Math.min(block, rw - bx);
        let r = 0,
          g = 0,
          b = 0,
          a = 0,
          count = 0;
        for (let py = by; py < by + bh; py += sampleStep) {
          const rowOff = (ry + py) * imgW;
          for (let px = bx; px < bx + bw; px += sampleStep) {
            const idx = (rowOff + rx + px) * 4;
            r += data[idx];
            g += data[idx + 1];
            b += data[idx + 2];
            a += data[idx + 3];
            count++;
          }
        }
        ctx.fillStyle = `rgba(${Math.round(r / count)}, ${Math.round(g / count)}, ${Math.round(b / count)}, ${(a / count / 255).toFixed(3)})`;
        ctx.fillRect(rx + bx, ry + by, bw, bh);
      }
    }

    if (isDraft) {
      ctx.save();
      ctx.setLineDash([
        Math.max(4, Math.round(block * 0.5)),
        Math.max(3, Math.round(block * 0.35)),
      ]);
      ctx.strokeStyle = '#254f82';
      ctx.lineWidth = Math.max(1.5, block * 0.15);
      ctx.strokeRect(rx, ry, rw, rh);
      ctx.restore();
    }
  }

  function drawVectorAnnotation(
    ctx: CanvasRenderingContext2D,
    item: Annotation,
    scale: number,
    numValue: number,
  ) {
    const strokeWidth = 3.5 * scale;
    if (item.type === 'rect') {
      const x = Math.min(item.x1, item.x2);
      const y = Math.min(item.y1, item.y2);
      const w = Math.abs(item.x2 - item.x1);
      const h = Math.abs(item.y2 - item.y1);
      if (w < 2 || h < 2) return;
      ctx.save();
      ctx.strokeStyle = item.color;
      ctx.lineWidth = strokeWidth;
      ctx.lineJoin = 'round';
      ctx.strokeRect(x, y, w, h);
      ctx.restore();
      return;
    }

    if (item.type === 'arrow') {
      const dx = item.x2 - item.x1;
      const dy = item.y2 - item.y1;
      const len = Math.hypot(dx, dy);
      if (len < 4) return;
      const angle = Math.atan2(dy, dx);
      const head = Math.min(24 * scale, Math.max(12 * scale, len * 0.28));
      ctx.save();
      ctx.strokeStyle = item.color;
      ctx.fillStyle = item.color;
      ctx.lineWidth = strokeWidth;
      ctx.lineCap = 'round';
      ctx.beginPath();
      ctx.moveTo(item.x1, item.y1);
      ctx.lineTo(
        item.x2 - Math.cos(angle) * (head * 0.55),
        item.y2 - Math.sin(angle) * (head * 0.55),
      );
      ctx.stroke();

      ctx.beginPath();
      ctx.moveTo(item.x2, item.y2);
      ctx.lineTo(
        item.x2 - head * Math.cos(angle - Math.PI / 6),
        item.y2 - head * Math.sin(angle - Math.PI / 6),
      );
      ctx.lineTo(
        item.x2 - head * Math.cos(angle + Math.PI / 6),
        item.y2 - head * Math.sin(angle + Math.PI / 6),
      );
      ctx.closePath();
      ctx.fill();
      ctx.restore();
      return;
    }

    if (item.type === 'number') {
      const radius = Math.round(14 * scale);
      ctx.save();
      ctx.fillStyle = item.color;
      ctx.beginPath();
      ctx.arc(item.x, item.y, radius, 0, Math.PI * 2);
      ctx.fill();
      ctx.strokeStyle = '#ffffff';
      ctx.lineWidth = Math.max(2, 2.2 * scale);
      ctx.stroke();

      ctx.fillStyle = '#ffffff';
      ctx.font = `700 ${Math.round(radius * 1.08)}px Inter, "Apple SD Gothic Neo", "Malgun Gothic", sans-serif`;
      ctx.textAlign = 'center';
      ctx.textBaseline = 'middle';
      ctx.fillText(String(numValue), item.x, item.y + 0.5 * scale);
      ctx.restore();
    }
  }

  let drawFrame = 0;
  function draw() {
    cancelAnimationFrame(drawFrame);
    drawFrame = 0;
    if (!canvas || !baseImage) return;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    const w = canvas.width;
    const h = canvas.height;
    const scale = Math.max(0.85, Math.min(3.0, Math.max(w, h) / 1050));
    const mosaicBlock = Math.max(8, Math.round(11 * scale));

    ctx.clearRect(0, 0, w, h);
    ctx.drawImage(baseImage, 0, 0);

    for (const item of annotations) {
      if (item.type === 'mosaic') drawMosaicRegion(ctx, item, mosaicBlock, false);
    }
    if (draft?.type === 'mosaic') {
      drawMosaicRegion(ctx, draft, mosaicBlock, true);
    }

    let step = 0;
    for (const item of annotations) {
      if (item.type === 'mosaic') continue;
      if (item.type === 'number') step++;
      drawVectorAnnotation(ctx, item, scale, step);
    }
    if (draft && draft.type !== 'mosaic') {
      drawVectorAnnotation(ctx, draft, scale, step);
    }
  }

  function canvasPoint(e: PointerEvent) {
    const rect = canvas!.getBoundingClientRect();
    const x = Math.max(
      0,
      Math.min(canvas!.width, ((e.clientX - rect.left) / Math.max(1, rect.width)) * canvas!.width),
    );
    const y = Math.max(
      0,
      Math.min(canvas!.height, ((e.clientY - rect.top) / Math.max(1, rect.height)) * canvas!.height),
    );
    return { x, y };
  }

  function onPointerDown(e: PointerEvent) {
    if (textMode || !canvas || !capture || !ready || loading || saving || e.button !== 0 || !e.isPrimary) return;
    const pt = canvasPoint(e);
    if (tool === 'number') {
      annotations = [...annotations, { type: 'number', x: pt.x, y: pt.y, color }];
      undone = [];
      draw();
      return;
    }
    activePointer = e.pointerId;
    canvas.setPointerCapture(e.pointerId);
    draft = { type: tool, x1: pt.x, y1: pt.y, x2: pt.x, y2: pt.y, color };
    draw();
  }

  function onPointerMove(e: PointerEvent) {
    if (!draft || activePointer !== e.pointerId || !(e.buttons & 1) || !canvas) return;
    const pt = canvasPoint(e);
    draft.x2 = pt.x;
    draft.y2 = pt.y;
    if (!drawFrame) drawFrame = requestAnimationFrame(draw);
  }

  function onPointerUp(e: PointerEvent) {
    if (!draft || activePointer !== e.pointerId || !canvas) return;
    if (canvas.hasPointerCapture(e.pointerId)) {
      canvas.releasePointerCapture(e.pointerId);
    }
    const pt = canvasPoint(e);
    draft.x2 = pt.x;
    draft.y2 = pt.y;
    const rect = canvas.getBoundingClientRect();
    const minDist = 4 * (canvas.width / Math.max(1, rect.width));
    if (Math.hypot(draft.x2 - draft.x1, draft.y2 - draft.y1) >= minDist) {
      annotations = [...annotations, draft];
      undone = [];
    }
    draft = null;
    activePointer = null;
    draw();
  }

  function onPointerCancel(e: PointerEvent) {
    if (activePointer === e.pointerId) {
      draft = null;
      activePointer = null;
      draw();
    }
  }

  function undo() {
    if (!annotations.length || saving) return;
    const last = annotations[annotations.length - 1];
    annotations = annotations.slice(0, -1);
    undone = [...undone, last];
    draw();
  }

  function redo() {
    if (!undone.length || saving) return;
    const next = undone[undone.length - 1];
    undone = undone.slice(0, -1);
    annotations = [...annotations, next];
    draw();
  }

  function resetAll() {
    if (!annotations.length || saving) return;
    annotations = [];
    undone = [];
    draft = null;
    draw();
  }

  export function hasChanges() {
    return !finished && pages.some((page, i) => (i === index ? annotations : page.marks).length > 0);
  }

  async function finish(copyIds?: number[]) {
    finished = true;
    try {
      if (copyIds) await invoke('open_history', { copyIds });
      else await invoke('close_preview');
    } catch (e) {
      finished = false;
      error = String(e);
    }
  }

  export function requestClose(replace?: () => void) {
    if (saving || discard?.open) return;
    if (draft) {
      draft = null;
      activePointer = null;
      draw();
    } else if (hasChanges()) {
      afterDiscard = replace;
      discard?.showModal();
    } else if (replace) replace();
    else void finish();
  }

  async function encodeImage() {
    if (!canvas || !ready) throw new Error(error || '캡처를 읽을 수 없습니다.');
    draw();
    const blob = await new Promise<Blob>((resolve, reject) =>
      canvas!.toBlob(b => b ? resolve(b) : reject(new Error('PNG 인코딩에 실패했습니다.')), 'image/png'),
    );
    return new Uint8Array(await blob.arrayBuffer());
  }

  async function saveBatch() {
    if (saving || loading || draft) return;
    remember();
    saving = true;
    try {
      // Save oldest first so history displays the new copies in the same order.
      for (let i = pages.length - 1; i >= 0; i--) {
        const page = pages[i];
        // Untouched captures are copied as they are; only edited ones get a new file.
        if (page.copy || page.marks.length === 0) continue;
        if (index !== i || !ready) await loadCapture(i);
        const bytes = await encodeImage();
        page.copy = await invoke<Capture>('save_annotated_capture', bytes, {
          headers: { 'x-capture-id': String(page.item.id), 'x-save-mode': 'batch-copy' },
        });
      }
      const ids = pages.map(p => p.copy?.id ?? p.item.id);
      await invoke('copy_captures', { ids });
      // New copies are shown selected in the library; with no edits there is nothing new to show.
      if (pages.some(p => p.copy)) await finish(ids);
      else await finish();
    } catch (e) {
      const edited = pages.filter(p => p.marks.length > 0);
      error = edited.filter(p => p.copy).length + '/' + edited.length + '장 저장됨 · ' + String(e);
    } finally {
      saving = false;
    }
  }

  // Ctrl+C without selected text: copy what the canvas shows, annotations included,
  // without saving or closing.
  async function copyImage() {
    if (!capture || !ready || saving || copying || draft || !canvas) return;
    const edited = annotations.length > 0;
    copying = true;
    // The clipboard still holds the original until this finishes.
    error = '복사 중…';
    try {
      if (edited) {
        draw();
        const { width, height } = canvas;
        // Raw pixels: encoding a large capture as PNG only to decode it again takes about a second.
        const pixels = canvas.getContext('2d')!.getImageData(0, 0, width, height).data;
        await invoke('copy_image', new Uint8Array(pixels.buffer), {
          headers: { 'x-width': String(width), 'x-height': String(height) },
        });
      } else await invoke('copy_capture', { id: capture.id });
      error = edited ? '편집한 이미지를 클립보드에 복사했어요.' : '이미지를 클립보드에 복사했어요.';
    } catch (e) {
      error = String(e);
    } finally {
      copying = false;
    }
  }

  async function save(asCopy: boolean) {
    if (batch) return saveBatch();
    if (!capture || !ready || saving || draft || !canvas) return;
    saving = true;
    error = '';
    try {
      if (!asCopy && annotations.length === 0) {
        await invoke('copy_capture', { id: capture.id });
        await finish();
        return;
      }
      const bytes = await encodeImage();
      await invoke<Capture>('save_annotated_capture', bytes, {
        headers: {
          'x-capture-id': String(capture.id),
          'x-save-mode': asCopy ? 'copy' : 'overwrite',
        },
      });
      await finish();
    } catch (e) {
      error = String(e);
    } finally {
      saving = false;
    }
  }

  function onKey(e: KeyboardEvent) {
    if (saving || discard?.open || e.isComposing || e.altKey) return;
    const shortcut = e.ctrlKey || e.metaKey;
    const key = e.code.startsWith('Key') ? e.code.slice(3).toLowerCase() : e.key.toLowerCase();
    // The fixed keys below are the usual editing shortcuts. They are reserved in the settings.
    if (shortcut) {
      if (key === 'c') {
        if (e.repeat) {
          // Ignore key repeat.
        } else if (selection) void textLayer?.copy();
        else void copyImage();
      } else if (key === 'y') redo();
      else if (key === 's') void save(e.shiftKey);
      else if (key === '0') void changeZoom(100);
      else if (['+', '=', '-'].includes(key)) stepZoom(key === '-' ? -1 : 1);
      else if (!runAction(e)) return;
      e.preventDefault();
      return;
    }
    // Native behavior of a focused control wins; these checks use the literal key on purpose,
    // so rebinding an action cannot override them.
    if (e.target instanceof HTMLSelectElement && [' ', 'ArrowLeft', 'ArrowRight', 'Enter'].includes(e.key)) return;
    if (e.key === 'Escape') {
      e.preventDefault();
      if (!e.repeat) requestClose();
    } else if (batch && (e.key === 'ArrowLeft' || e.key === 'ArrowRight')) {
      e.preventDefault();
      navigate(index + (e.key === 'ArrowLeft' ? -1 : 1));
    } else if (e.key === 'Enter' && e.target instanceof HTMLButtonElement && e.target.matches(':focus-visible') && !e.shiftKey) {
      return;
    } else if (runAction(e)) e.preventDefault();
  }

  // Actions whose keys can be changed in the settings. Returns true when the event was used.
  function runAction(e: KeyboardEvent): boolean {
    if (matches(e, 'editor.undo')) undo();
    else if (matches(e, 'editor.redo')) redo();
    else if (matches(e, 'editor.close')) {
      if (!e.repeat) requestClose();
    } else if (matches(e, 'editor.saveCopy')) {
      if (!e.repeat) void save(true);
    } else if (matches(e, 'editor.save')) {
      if (!e.repeat) void save(false);
    } else if (e.repeat || draft) return false;
    else if (matches(e, 'editor.edit')) setEditing(textMode);
    else if (matches(e, 'editor.copyText')) void textLayer?.copy(true);
    else {
      const next = tools.find(t => matches(e, 'editor.' + t.id));
      const swatch = swatches.find(s => matches(e, 'editor.' + s.id));
      if (next) chooseTool(next.id);
      else if (swatch) color = swatch.value;
      else return false;
    }
    return true;
  }

  onMount(() => {
    setEditing(edit);
    pages = items.map(item => ({ item, marks: [], redo: [] }));
    void loadCapture(0);
    window.addEventListener('wheel', wheelZoom, { passive: false });
    return () => {
      loadSeq++;
      cancelAnimationFrame(drawFrame);
      window.removeEventListener('wheel', wheelZoom);
    };
  });
</script>

<svelte:window onkeydown={onKey} />
<main class="shell history-shell" aria-label="캡처 미리보기 및 편집">
  <header class="editor-toolbar" data-tauri-drag-region>
    <div class="editor-tool-group" role="group" aria-label="선택 및 주석 도구">
      <button class="editor-tool-btn" class:active={textMode} aria-pressed={textMode}
        title={'텍스트 선택 (' + keyLabel('editor.edit') + ')'} aria-label="텍스트 선택" onclick={() => setEditing(false)}>
        <TextCursor size={16} /><span>텍스트</span>
      </button>
      {#each tools as t}
        {@const active = !textMode && tool === t.id}
        <button class="editor-tool-btn" class:active aria-pressed={active}
          aria-label={t.label} title={t.label + ' (' + keyLabel('editor.' + t.id) + ')'} onclick={() => chooseTool(t.id)}>
          <t.icon size={16} /><span>{t.label}{t.id === 'number' ? ' ' + nextStepNumber : ''}</span>
        </button>
      {/each}
    </div>
    <div class="editor-divider" aria-hidden="true"></div>

    <div class="editor-color-group" role="group" aria-label="주석 색상">
      {#each swatches as swatch (swatch.value)}
        <button
          class="editor-swatch"
          class:active={color === swatch.value}
          style:background={swatch.value}
          aria-label={`${swatch.label} (${keyLabel('editor.' + swatch.id)})`}
          aria-pressed={color === swatch.value}
          title={`${swatch.label} (${keyLabel('editor.' + swatch.id)})`}
          onclick={() => (color = swatch.value)}
        ></button>
      {/each}
    </div>

    <div class="editor-divider" aria-hidden="true"></div>

    <div class="editor-tool-group">
      <button
        class="icon"
        title={`실행 취소 (${keyLabel('editor.undo')})`}
        aria-label="실행 취소"
        disabled={!annotations.length || saving}
        onclick={undo}><Undo2 size={15} /></button
      >
      <button
        class="icon"
        title={`다시 실행 (${keyLabel('editor.redo')})`}
        aria-label="다시 실행"
        disabled={!undone.length || saving}
        onclick={redo}><Redo2 size={15} /></button
      >
      <button
        class="icon"
        title="주석 초기화"
        aria-label="주석 초기화"
        disabled={!annotations.length || saving}
        onclick={resetAll}><RotateCcw size={15} /></button
      >
    </div>

    <span class="editor-filename" data-tauri-drag-region title={capture?.name}>{capture?.name}</span>
    <div class="window-actions">
      <button class="icon" aria-label="창 최대화 또는 복원" title="최대화 또는 복원"
        onclick={() => getCurrentWindow().toggleMaximize()}><Maximize2 size={15} /></button>
      <button class="icon" aria-label="미리보기 닫기" title={`닫기 (Esc, ${keyLabel('editor.close')})`} disabled={saving}
        onclick={() => requestClose()}><X size={16} /></button>
    </div>
  </header>

  <div class="capture-preview-image" bind:this={viewport}>
    {#if loading}
      <p role="status">캡처를 불러오는 중…</p>
    {:else if error && !ready}
      <p role="alert">{error}</p>
    {:else if capture && ready}
      {@const aspect = capture.width / capture.height}
      <div class="preview-page" bind:this={page}
        style:width={zoom === fit
          ? `min(100cqw, ${aspect * 100}cqh)`
          : `${capture.width * zoom / (100 * density)}px`}
        style:aspect-ratio={aspect}>
        <canvas bind:this={canvas} class="editor-canvas" aria-label={capture.name}
          class:stamp-cursor={tool === 'number'}
          onpointerdown={onPointerDown} onpointermove={onPointerMove}
          onpointerup={onPointerUp} onpointercancel={onPointerCancel}></canvas>
        {#if !saving}
          {#key capture.id}
            <TextLayer bind:this={textLayer} item={capture} active={textMode}
              bind:selection bind:status bind:failed />
          {/key}
        {/if}
      </div>
    {/if}
  </div>

  {#if error && ready}
    <div class="notice" role="status">
      <span>{error}</span>
      <button class="icon small" aria-label="알림 닫기" onclick={() => (error = '')}>
        <X size={13} />
      </button>
    </div>
  {/if}

  <div class="capture-preview-footer">
    <div class="preview-zoom" role="group" aria-label="미리보기 배율">
      <button aria-label="축소" title="축소" disabled={zoom === zoomSteps[0]}
        onclick={() => stepZoom(-1)}><Minus size={15} /></button>
      <select aria-label="배율" value={zoom} onchange={(e) => {
        void changeZoom(Number(e.currentTarget.value));
        e.currentTarget.blur();
      }}>
        <option value={fit}>맞춤</option>
        {#each zoomSteps as step}
          <option value={step}>{step}%</option>
        {/each}
      </select>
      <button aria-label="확대" title="확대" disabled={zoom === zoomSteps[zoomSteps.length - 1]}
        onclick={() => stepZoom(1)}><Plus size={15} /></button>
    </div>
    {#if capture}<small>{capture.width} × {capture.height}</small>{/if}
    {#if batch}
      <!-- Several captures: the status slot becomes a pager. -->
      <div class="batch-pager" role="group" aria-label="선택한 캡처">
        <button class="icon small" disabled={saving || !index} aria-label="이전 캡처" title="이전 캡처 (←)"
          onclick={() => navigate(index - 1)}><ChevronLeft size={15} /></button>
        <span aria-live="polite">{index + 1} / {pages.length}</span>
        <button class="icon small" disabled={saving || index === pages.length - 1} aria-label="다음 캡처"
          title="다음 캡처 (→)" onclick={() => navigate(index + 1)}><ChevronRight size={15} /></button>
      </div>
    {:else}
      <span class="preview-status" role="status" title={status || selection}
        class:error={failed}>{status || selection}</span>
    {/if}
    <div class="editor-actions">
      <button class="quiet editor-copy-btn" class:selection-copy={selection}
        disabled={!textLayer || saving}
        title={selection ? `선택한 텍스트 복사 (${mod}C)` : hasMosaic
          ? `모자이크로 가린 부분을 포함한 원본 텍스트 복사 (${keyLabel('editor.copyText')})`
          : `원본의 전체 텍스트 복사 (${keyLabel('editor.copyText')})`}
        onmousedown={(e) => e.preventDefault()} onclick={() => void textLayer?.copy()}>
        <ScanText size={15} />{selection ? '선택 복사' : hasMosaic ? '원본 글자 복사' : '텍스트 복사'}
      </button>
      {#if batch}
        <button class="primary" disabled={saving || loading || !!draft} onclick={saveBatch}
          title={`편집한 캡처는 사본으로 저장하고, ${pages.length}장을 파일로 복사해요. 붙여넣으면 모두 첨부돼요 (${keyLabel('editor.save')})`}>
          <CopyPlus size={14} />
          {saving
            ? pages.filter(p => p.copy).length + '/' + pages.filter(p => p.marks.length).length + '장 저장 중'
            : pages.length + '장 복사'}
        </button>
      {:else}
        <button class="quiet editor-copy-btn" disabled={!ready || saving || !!draft}
          title={`사본으로 저장 및 복사 (${keyLabel('editor.saveCopy')})`} aria-label="사본 저장" onclick={() => void save(true)}>
          <CopyPlus size={15} /><span>사본 저장</span>
        </button>
        <button class="primary" disabled={!ready || saving || !!draft}
          title={(annotations.length ? '덮어쓰기 저장 및 복사 (' : '이미지 복사 (') + keyLabel('editor.save') + ')'}
          onclick={() => void save(false)}>
          {#if annotations.length}<Check size={15} />{:else}<Copy size={15} />{/if}
          {saving ? '처리 중…' : annotations.length ? '저장 및 복사' : '이미지 복사'}
        </button>
      {/if}
    </div>
    <button class="preview-resize" aria-label="창 크기 조절" title="드래그하여 창 크기 조절"
      onpointerdown={(event) => {
        if (event.button === 0) void getCurrentWindow().startResizeDragging('SouthEast');
      }}
      onclick={(event) => { if (event.detail === 0) void getCurrentWindow().toggleMaximize(); }}>
      <svg width="14" height="14" aria-hidden="true" viewBox="0 0 14 14">
        <path d="M2 12 12 2M7 12 12 7" stroke="currentColor" stroke-width="1.5" />
      </svg>
    </button>
  </div>

  <dialog class="discard-dialog" bind:this={discard} aria-labelledby="discard-title">
    <h2 id="discard-title">{afterDiscard ? '주석을 버리고 다른 캡처를 열까요?' : '주석을 저장하지 않고 닫을까요?'}</h2>
    <div class="editor-actions">
      <button class="quiet" onclick={() => discard?.close()}>계속 편집</button>
      <button class="primary" onclick={() => {
        discard?.close();
        if (afterDiscard) afterDiscard();
        else void finish();
      }}>{afterDiscard ? '버리고 열기' : '저장하지 않고 닫기'}</button>
    </div>
  </dialog>
</main>
