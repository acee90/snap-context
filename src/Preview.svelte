<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { devicePixelRatio } from 'svelte/reactivity/window';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { Copy, Maximize2, Minus, PenLine, Plus, ScanText, X } from '@lucide/svelte';
  import { invoke, listen, type Capture } from './api';

  type TextBox = {
    text: string;
    line: number;
    x: number;
    y: number;
    width: number;
    height: number;
  };

  const zoomSteps = [10, 25, 50, 75, 90, 100, 110, 125, 150, 175, 200, 250, 300, 400];
  const zoomKey = 'snapcontext.preview.zoom';
  const fit = 0;
  let zoom = $state(100);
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
    if (next === zoom || !viewport || !page) return;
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
    if (!preview || !page) return;
    const current = zoom || Math.round(page.getBoundingClientRect().width * density * 100 / preview.item.width);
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

  let layer = $state<HTMLDivElement>();
  let selection = $state('');
  let boxes = $state.raw<(TextBox & { scale: number })[]>([]);
  let hint = $state('');
  let layoutError = $state(false);
  let feedback: ReturnType<typeof setTimeout>;
  const copyKey = navigator.platform.includes('Mac') ? '⌘C' : 'Ctrl+C';

  let preview = $state<{
    item: Capture;
    url: string;
    error: boolean;
    status: string;
    statusError: boolean;
  }>();
  let copyingTextId = $state<number | null>(null);
  let revision = 0;

  async function show(item: Capture | null) {
    const request = ++revision;
    clearTimeout(feedback);
    document.getSelection()?.removeAllRanges();
    selection = '';
    boxes = [];
    hint = '텍스트 인식 중…';
    layoutError = false;
    if (preview?.url) URL.revokeObjectURL(preview.url);
    preview = undefined;
    if (!item) return;
    preview = { item, url: '', error: false, status: '', statusError: false };
    try {
      const bytes = await invoke<ArrayBuffer>('preview_capture', { id: item.id });
      if (request === revision && preview) {
        preview.url = URL.createObjectURL(new Blob([bytes], { type: 'image/png' }));
        void loadLayout(item, request);
      }
    } catch {
      if (request === revision && preview) preview.error = true;
    }
  }

  async function loadLayout(item: Capture, request: number) {
    try {
      const words = await invoke<TextBox[]>('preview_text', { id: item.id });
      if (request !== revision) return;
      const context = document.createElement('canvas').getContext('2d')!;
      context.font = '100px sans-serif';
      // Measure once. Container units keep the text aligned as the window resizes.
      boxes = words.filter(word => word.text && word.width > 0 && word.height > 0).map(word => {
        const width = context.measureText(word.text).width / 100;
        const aspect = (word.width * item.width) / (word.height * item.height);
        return { ...word, scale: aspect / (width || 1) };
      });
      hint = boxes.length ? '이미지에서 복사할 글자를 드래그하세요' : '인식된 텍스트가 없어요.';
    } catch (error) {
      if (request !== revision) return;
      layoutError = true;
      hint = String(error);
    }
  }

  function selectedText() {
    const current = document.getSelection();
    if (!current?.rangeCount || current.isCollapsed || !layer) return '';
    const range = current.getRangeAt(0);
    if (!layer.contains(range.commonAncestorContainer)) return '';
    if (range.startContainer === range.endContainer && range.startContainer.nodeType === Node.TEXT_NODE)
      return range.toString();
    // Absolutely positioned words are separate blocks in the browser's plain text.
    // Use the OCR line numbers instead, including for a backwards drag.
    let result = '';
    let line: string | undefined;
    for (const node of range.cloneContents().querySelectorAll<HTMLElement>('[data-line]')) {
      if (!node.textContent) continue;
      if (result) result += node.dataset.line === line ? ' ' : '\n';
      result += node.textContent;
      line = node.dataset.line;
    }
    return result;
  }

  function updateSelection() {
    selection = selectedText();
    if (preview && copyingTextId === null) preview.status = '';
  }

  function startSelection(event: PointerEvent) {
    if (event.button === 0 && !event.shiftKey && event.target instanceof Node && layer?.contains(event.target)) {
      document.getSelection()?.removeAllRanges();
    }
  }

  function onCopy(event: ClipboardEvent) {
    const text = selectedText();
    if (!text || !event.clipboardData) return;
    event.preventDefault();
    event.clipboardData.setData('text/plain', text);
  }

  async function copySelection() {
    if (!preview || !selection) return;
    const current = preview;
    try {
      await invoke('copy_selected_text', { text: selection });
      current.status = '선택한 텍스트를 복사했어요.';
      current.statusError = false;
      clearTimeout(feedback);
      feedback = setTimeout(() => current.status = '', 2200);
    } catch (error) {
      current.status = String(error);
      current.statusError = true;
    }
  }

  function closePreview() {
    void show(null);
    void invoke('close_preview');
  }

  async function openEditor() {
    if (!preview) return;
    const current = preview;
    try {
      await invoke('open_editor', { captureId: current.item.id });
    } catch (error) {
      current.status = String(error);
      current.statusError = true;
    }
  }

  async function copyText(id: number) {
    if (!preview || copyingTextId !== null) return;
    const current = preview;
    clearTimeout(feedback);
    copyingTextId = id;
    current.status = '텍스트 추출 중…';
    current.statusError = false;
    try {
      const count = await invoke<number>('copy_capture_text', { id });
      current.status = '텍스트를 클립보드에 복사했어요. (' + count + '자)';
    } catch (error) {
      current.status = String(error);
      current.statusError = true;
    } finally {
      copyingTextId = null;
    }
  }

  function onKey(e: KeyboardEvent) {
    if ((e.ctrlKey || e.metaKey) && !e.altKey && ['+', '=', '-', '0'].includes(e.key)) {
      e.preventDefault();
      if (e.key === '0') void changeZoom(100);
      else stepZoom(e.key === '-' ? -1 : 1);
      return;
    }
    if (e.target instanceof HTMLSelectElement && e.key === ' ') return;
    if ((e.ctrlKey || e.metaKey) && !e.altKey && (e.code === 'KeyC' || e.key.toLowerCase() === 'c') && selection) {
      e.preventDefault();
      if (!e.repeat) void copySelection();
      return;
    }
    if (e.key === 'Escape' || e.key === ' ') {
      e.preventDefault();
      if (!e.repeat) closePreview();
    } else if (preview && !e.repeat && !e.ctrlKey && !e.metaKey && !e.altKey && !e.shiftKey) {
      if (e.code === 'KeyE' || e.key.toLowerCase() === 'e') void openEditor();
      if (e.code === 'KeyT' || e.key.toLowerCase() === 't') void copyText(preview.item.id);
    }
  }

  onMount(() => {
    zoom = initialZoom();
    window.addEventListener('wheel', wheelZoom, { passive: false });
    const sub = listen<Capture | null>('preview-changed', ({ payload }) => void show(payload));
    void sub.then(() => invoke<Capture | null>('current_preview')).then(item => {
      if (!revision) void show(item);
    });
    return () => {
      window.removeEventListener('wheel', wheelZoom);
      void show(null);
      void sub.then(off => off());
    };
  });
</script>

<svelte:document onselectionchange={updateSelection} onpointerdown={startSelection} oncopy={onCopy} />
<svelte:window onkeydown={onKey} />
<main class="shell history-shell" aria-label="캡처 미리보기">
  {#if preview}
    <header class="capture-preview-header" data-tauri-drag-region>
      <strong data-tauri-drag-region title={preview.item.name}>{preview.item.name}</strong>
      <div class="preview-header-actions">
        <button
          class="preview-action-btn"
          disabled={copyingTextId !== null}
          title="이미지의 전체 텍스트 복사 (T)"
          aria-label="전체 텍스트 복사"
          onclick={() => preview && void copyText(preview.item.id)}
        >
          <ScanText size={14} /><span>{copyingTextId === preview.item.id ? '추출 중…' : '전체 복사'}</span><kbd>T</kbd>
        </button>
        <button
          class="preview-edit-btn"
          title="빠른 주석 편집 (E)"
          aria-label="주석 편집"
          onclick={() => preview && openEditor()}
        >
          <PenLine size={14} /><span>주석 편집</span><kbd>E</kbd>
        </button>
        <button class="icon" aria-label="창 최대화 또는 복원" title="최대화 또는 복원"
          onclick={() => getCurrentWindow().toggleMaximize()}>
          <Maximize2 size={15} />
        </button>
        <button class="icon" aria-label="미리보기 닫기" title="닫기 (Esc)" onclick={closePreview}>
          <X size={16} />
        </button>
      </div>
    </header>
    <div class="capture-preview-image" bind:this={viewport}>
      {#if preview.error}
        <p role="status">캡처를 열 수 없어요.</p>
      {:else if preview.url}
        {@const aspect = preview.item.width / preview.item.height}
        <div
          class="preview-page"
          bind:this={page}
          style:width={zoom === fit
            ? `min(100cqw, ${aspect * 100}cqh)`
            : `${preview.item.width * zoom / (100 * density)}px`}
          style:aspect-ratio={aspect}
        >
          <img src={preview.url} alt={preview.item.name} draggable="false" onerror={() => {
            if (preview) preview.error = true;
          }} />
          <div class="preview-text" bind:this={layer}>
            {#each boxes as box}
              <span
                data-line={box.line}
                style:left={box.x * 100 + '%'}
                style:top={box.y * 100 + '%'}
                style:font-size={box.height * 100 + 'cqh'}
                style:transform={`scaleX(${box.scale})`}
              >{box.text}</span>
            {/each}
          </div>
        </div>
      {:else}
        <p role="status">캡처를 불러오는 중…</p>
      {/if}
    </div>
    {@const message = preview.status || (selection || hint)}
    <div class="capture-preview-footer">
      <div class="preview-zoom" role="group" aria-label="미리보기 배율">
        <button aria-label="축소" title="축소" disabled={zoom === zoomSteps[0]}
          onclick={() => stepZoom(-1)}><Minus size={15} /></button>
        <select aria-label="배율" value={zoom} onchange={(e) => changeZoom(Number(e.currentTarget.value))}>
          <option value={fit}>맞춤</option>
          {#each zoomSteps as step}
            <option value={step}>{step}%</option>
          {/each}
        </select>
        <button aria-label="확대" title="확대" disabled={zoom === zoomSteps[zoomSteps.length - 1]}
          onclick={() => stepZoom(1)}><Plus size={15} /></button>
      </div>
      <small>{preview.item.width} × {preview.item.height}</small>
      <span class="preview-status" role="status" title={message}
        class:error={preview.status ? preview.statusError : layoutError}>
        {preview.error ? '' : message}
      </span>
      {#if selection}
        <button class="preview-action-btn selection-copy" aria-keyshortcuts="Control+C Meta+C"
          onmousedown={(event) => event.preventDefault()} onclick={copySelection}>
          <Copy size={14} /> 선택 복사 <kbd>{copyKey}</kbd>
        </button>
      {/if}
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
  {/if}
</main>
