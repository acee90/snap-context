<script lang="ts">
  import { onDestroy } from 'svelte';
  import { invoke, type Capture } from './api';

  let { item, active, selection = $bindable(''), status = $bindable(''), failed = $bindable(false) }: {
    item: Capture;
    active: boolean;
    selection: string;
    status: string;
    failed: boolean;
  } = $props();

  type TextBox = {
    text: string;
    line: number;
    x: number;
    y: number;
    width: number;
    height: number;
  };

  let layer = $state<HTMLDivElement>();
  let boxes = $state.raw<(TextBox & { scale: number })[]>([]);
  let disposed = false;

  let started = false;
  $effect(() => {
    if (active && !started) {
      started = true;
      void loadLayout();
    }
  });

  onDestroy(() => {
    disposed = true;
    clearTimeout(feedback);
  });

  async function loadLayout() {
    status = '텍스트 인식 중…';
    try {
      const words = await invoke<TextBox[]>('preview_text', { id: item.id });
      if (disposed) return;
      const context = document.createElement('canvas').getContext('2d')!;
      context.font = '100px sans-serif';
      // Measure once. Container units keep the text aligned as the window resizes.
      boxes = words.filter(word => word.text && word.width > 0 && word.height > 0).map(word => {
        const width = context.measureText(word.text).width / 100;
        const aspect = (word.width * item.width) / (word.height * item.height);
        return { ...word, scale: aspect / (width || 1) };
      });
      if (!copying && !feedback) status = boxes.length ? '' : '인식된 텍스트가 없어요.';
    } catch (error) {
      if (disposed) return;
      failed = true;
      status = String(error);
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
    const text = active ? selectedText() : '';
    if (text && text !== selection && feedback) {
      clearTimeout(feedback);
      feedback = undefined;
      status = '';
    }
    selection = text;
  }

  function startSelection(event: PointerEvent) {
    if (active && event.button === 0 && !event.shiftKey && event.target instanceof Node && layer?.contains(event.target)) {
      document.getSelection()?.removeAllRanges();
    }
  }

  function onCopy(event: ClipboardEvent) {
    if (!active) return;
    const text = selectedText();
    if (!text || !event.clipboardData) return;
    event.preventDefault();
    event.clipboardData.setData('text/plain', text);
  }

  let feedback: ReturnType<typeof setTimeout> | undefined;
  let copying = false;
  export async function copy(all = false) {
    if (copying) return;
    copying = true;
    const text = !all && active ? selection : '';
    clearTimeout(feedback);
    feedback = undefined;
    failed = false;
    status = text ? '선택한 텍스트 복사 중…' : '원본 텍스트 복사 중…';
    try {
      if (text) {
        await invoke('copy_selected_text', { text });
      } else {
        await invoke('copy_capture_text', { id: item.id });
      }
      if (disposed) return;
      status = text ? '선택한 텍스트를 복사했어요.' : '원본 텍스트를 복사했어요.';
      feedback = setTimeout(() => { feedback = undefined; status = ''; }, 2200);
    } catch (error) {
      if (disposed) return;
      status = String(error);
      failed = true;
    } finally {
      copying = false;
    }
  }
</script>

<svelte:document onselectionchange={updateSelection} onpointerdown={startSelection} oncopy={onCopy} />
{#if active}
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
{/if}
