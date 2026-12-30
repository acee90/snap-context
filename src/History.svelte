<script lang="ts">
  import { onMount, tick } from 'svelte';
  import {
    Scan,
    Settings2,
    X,
    Plus,
    Search,
    FolderOpen,
    Layers2,
    Grid3x3,
    ChevronDown,
    Check,
    Copy,
    ScanText,
    Archive,
    Save,
    Undo2,
    Pencil,
    PenLine,
    Trash2,
    ChevronRight,
    ExternalLink,
    Keyboard,
    Image as ImageIcon,
  } from '@lucide/svelte';
  import {
    invoke,
    listen,
    dateGroup,
    localTime,
    deletionLabel,
    displayKeys,
    type Capture,
    type Preferences,
  } from './api';
  import { ariaKeys, keyLabel, matches } from './keymap.svelte';
  import Thumbnail from './Thumbnail.svelte';
  import Settings from './Settings.svelte';

  const sizes = [
    { value: 'small', label: '작게 · 이름만' },
    { value: 'medium', label: '보통 · 시간과 저장 상태' },
    { value: 'large', label: '크게 · 앱과 해상도까지' },
  ] as const;
  type GridSize = (typeof sizes)[number]['value'];
  type Marquee = {
    pointer: number;
    startX: number;
    startY: number;
    x: number;
    y: number;
    original: number[];
    additive: boolean;
  };
  // Unsaved captures stay in the recent list for a day, then move to the archive.
  type View = 'recent' | 'saved' | 'archive';
  const DAY = 86_400;
  const gridSizeKey = 'snapcontext.history.grid-size';

  let now = $state(Math.floor(Date.now() / 1000));
  function updateClock() {
    now = Math.floor(Date.now() / 1000);
  }

  let shots = $state<Capture[]>([]),
    selection = $state<number[]>([]),
    query = $state(''),
    view = $state<View>('recent');
  const selected = $derived(new Set(selection));
  let gridSize = $state<GridSize>('medium');
  let collection = $state<HTMLDivElement>();
  let context = $state<{ x: number; y: number; trigger: HTMLElement }>();
  let contextMenu = $state<HTMLDivElement>();
  let selectionBox = $state<{ x: number; y: number; width: number; height: number }>();
  let marquee: Marquee | null = null;
  let scrollFrame = 0;
  let selectionAnchor: number | null = null;
  let prefs = $state<Preferences>({
    keys: { capture: 'Control+Shift+7', history: 'Control+Shift+8' },
    appKeys: '',
    warning: '',
    mac: false,
  });
  let settings = $state(false),
    starting = $state(false),
    loaded = $state(false);
  let message = $state(''),
    saving = $state(false);
  let search = $state<HTMLInputElement>();
  let ocrMatches = $state<Record<string, string>>({});
  let copyingTextId = $state<number | null>(null);
  let ocrSearchSeq = 0;
  let ocrSearchTimer: ReturnType<typeof setTimeout> | undefined;
  let renaming = $state<{
    id: number;
    value: string;
    originalStem: string;
    saving: boolean;
  } | null>(null);
  let renameInput = $state<HTMLInputElement>();
  let revealIds: number[] = [];
  // Select the newest capture on the next refresh. The first load counts as opening the library.
  let revealLatest = true;
  let revision = 0,
    messageTimer: ReturnType<typeof setTimeout>;
  let gesture: { pointer: number; x: number; y: number; id: number; dragged: boolean } | null =
    null;
  let skipClick = false;

  function flash(text: string, time = 5500) {
    clearTimeout(messageTimer);
    message = text;
    if (time > 0)
      messageTimer = setTimeout(() => {
        message = '';
      }, time);
  }
  async function run(action: () => Promise<unknown>, success = '') {
    try {
      await action();
      if (success) flash(success);
    } catch (e) {
      flash(String(e), 0);
    }
  }
  function scheduleOcrSearch(rawQuery: string, immediate = false) {
    clearTimeout(ocrSearchTimer);
    const trimmed = rawQuery.trim();
    if (!trimmed) {
      ocrSearchSeq++;
      ocrMatches = {};
      return;
    }
    const seq = ++ocrSearchSeq;
    const exec = async () => {
      try {
        const matches = await invoke<Record<string, string>>('search_capture_texts', {
          query: trimmed,
        });
        if (seq === ocrSearchSeq && query.trim() === trimmed) {
          ocrMatches = matches;
        }
      } catch {
        if (seq === ocrSearchSeq) {
          ocrMatches = {};
        }
      }
    };
    if (immediate) {
      void exec();
    } else {
      ocrSearchTimer = setTimeout(() => {
        void exec();
      }, 120);
    }
  }
  $effect(() => {
    scheduleOcrSearch(query);
  });
  async function refresh() {
    const version = ++revision;
    const items = await invoke<Capture[]>('list_captures');
    if (version !== revision) return;
    shots = items;
    loaded = true;
    updateClock();
    const available = new Set(items.map(item => item.id));
    // An item that leaves the current view must not stay selected out of sight.
    const visible = new Set(items.filter(item => inScope(item, view)).map(item => item.id));
    selection = selection.filter(id => visible.has(id));
    if (!selection.length) closeContextMenu();
    if (renaming && !available.has(renaming.id)) renaming = null;
    if (query.trim()) {
      scheduleOcrSearch(query, true);
    }
    const ids = revealIds.filter(id => available.has(id));
    if (!ids.length && revealLatest) {
      query = '';
      view = 'recent';
      const latest = items.find(item => inView(item, 'recent'));
      if (latest) ids.push(latest.id);
    }
    revealIds = [];
    revealLatest = false;
    if (ids.length) {
      const id = ids[0];
      const target = items.find(item => item.id === id)!;
      query = '';
      view = views.find(({ value }) => inView(target, value))!.value;
      selection = ids;
      selectionAnchor = id;
      await tick();
      const card = collection?.querySelector(`[data-capture-id="${id}"]`);
      card?.scrollIntoView({ block: 'nearest' });
      card?.querySelector<HTMLButtonElement>('.thumb')?.focus({ preventScroll: true });
    }
  }
  async function loadPrefs() {
    prefs = await invoke<Preferences>('preferences');
  }
  onMount(() => {
    try {
      const storedSize = localStorage.getItem(gridSizeKey);
      gridSize = sizes.find(({ value }) => value === storedSize)?.value ?? 'medium';
    } catch {
      // The default still works when storage is unavailable.
    }
    const clock = setInterval(updateClock, 60_000);
    const subscriptions = [
      listen('library-changed', () => {
        void run(refresh);
      }),
      listen<[number | null, boolean]>('show-history', ({ payload: [id, latest] }) => {
        settings = false;
        renaming = null;
        closeContextMenu();
        revealIds = id === null ? [] : [id];
        revealLatest ||= latest;
        void run(refresh);
      }),
      listen<number[]>('select-copies', ({ payload }) => {
        revealIds = payload;
        flash('저장한 사본을 끌어서 함께 첨부하세요.');
        void run(refresh);
      }),
      listen<string>('notice', (e) => flash(e.payload, 0)),
    ];
    void run(async () => {
      await Promise.all(subscriptions);
      await Promise.all([loadPrefs(), refresh()]);
    });
    return () => {
      clearInterval(clock);
      clearTimeout(messageTimer);
      clearTimeout(ocrSearchTimer);
      cancelAnimationFrame(scrollFrame);
      for (const sub of subscriptions) void sub.then((off) => off());
    };
  });
  const views = [
    { value: 'recent', label: '최근', about: '저장하지 않은 캡처는 하루 뒤 아카이브로 옮겨져요.' },
    { value: 'saved', label: '저장됨', about: '저장한 캡처는 자동으로 지워지지 않아요.' },
    {
      value: 'archive',
      label: '아카이브',
      about: '30일 뒤 자동으로 지워져요. 새 AI 태그는 만들지 않아요.',
    },
  ] as const;
  function inView(item: Capture, value: View) {
    if (value === 'saved') return item.deleteAt === null;
    if (value === 'archive') return item.deleteAt !== null && item.archivedAt !== null;
    return item.deleteAt === null ? now - item.createdAt < DAY : item.archivedAt === null;
  }
  // Searching the recent list also finds older saved captures, but never archived ones.
  function inScope(item: Capture, value: View) {
    return inView(item, value) || (value === 'recent' && !!query.trim() && inView(item, 'saved'));
  }
  const filtered = $derived.by(() => {
    const needle = query.trim().toLocaleLowerCase();
    const scope = shots.filter((s) => inScope(s, view));
    if (!needle) return scope;
    return scope.filter((s) => {
      const d = new Date(s.createdAt * 1000);
      const date = [
        d.getFullYear(),
        String(d.getMonth() + 1).padStart(2, '0'),
        String(d.getDate()).padStart(2, '0'),
      ].join('-');
      if (
        [s.name, s.app, date, dateGroup(s.createdAt)].some((v) =>
          v.toLocaleLowerCase().includes(needle),
        )
      ) {
        return true;
      }
      return ocrMatches[String(s.id)] !== undefined;
    });
  });
  const groups = $derived.by(() => {
    const map = new Map<string, Capture[]>();
    for (const item of filtered) {
      const label = dateGroup(item.createdAt);
      if (!map.has(label)) map.set(label, []);
      map.get(label)!.push(item);
    }
    return Array.from(map.entries());
  });
  const counts = $derived(
    Object.fromEntries(
      views.map(({ value }) => [value, shots.filter((s) => inView(s, value)).length]),
    ) as Record<View, number>,
  );
  const current = $derived(views.find(({ value }) => value === view)!);
  const allKept = $derived(
    selection.length > 0 && shots.every((s) => !selected.has(s.id) || s.deleteAt === null),
  );
  const keepLabel = $derived(allKept ? '저장 취소' : '저장');
  const keepHint = $derived(
    allKept
      ? '임시 캡처로 되돌려요. 찍은 지 하루가 지났으면 아카이브로 옮겨져요'
      : '저장하면 자동으로 지워지지 않아요',
  );
  const KeepIcon = $derived(allKept ? Undo2 : Save);

  function setGridSize(size: GridSize) {
    gridSize = size;
    try {
      localStorage.setItem(gridSizeKey, size);
    } catch {
      // Keep the chosen size for this session.
    }
  }
  function show(value: View) {
    if (view === value) return;
    view = value;
    clearSelection();
    collection?.scrollTo({ top: 0 });
  }
  function clearSelection() {
    selection = [];
    selectionAnchor = null;
  }
  // Like a file manager: a click selects one item, Ctrl/⌘ adds or removes one, Shift takes a range.
  // The check button always adds.
  function select(id: number, event: MouseEvent, add = event.ctrlKey || event.metaKey) {
    if (event.shiftKey && selectionAnchor !== null) {
      const first = filtered.findIndex((item) => item.id === selectionAnchor);
      const last = filtered.findIndex((item) => item.id === id);
      if (first !== -1 && last !== -1) {
        const range = filtered.slice(Math.min(first, last), Math.max(first, last) + 1);
        const ids = range.map((item) => item.id);
        selection = add ? [...new Set([...selection, ...ids])] : ids;
        return;
      }
    }
    selectionAnchor = id;
    if (!add) selection = [id];
    else selection = selected.has(id) ? selection.filter((v) => v !== id) : [...selection, id];
  }
  function selectGroup(items: Capture[]) {
    selectionAnchor = null;
    const ids = items.map((v) => v.id);
    if (ids.every((id) => selected.has(id))) {
      const group = new Set(ids);
      selection = selection.filter((id) => !group.has(id));
    } else selection = [...new Set([...selection, ...ids])];
  }
  async function capture() {
    if (starting) return;
    starting = true;
    try {
      await invoke('start_capture');
    } catch (e) {
      flash(String(e), 0);
    } finally {
      starting = false;
    }
  }
  function copy(id: number) {
    void run(() => invoke('copy_capture', { id }), '클립보드에 복사했어요.');
  }
  // Several images cannot share one clipboard bitmap, so they are copied as files.
  function copySelection() {
    if (selection.length === 1) return copy(selection[0]);
    const ids = shots.filter((s) => selected.has(s.id)).map((s) => s.id);
    void run(
      () => invoke('copy_captures', { ids }),
      `${ids.length}장을 파일로 복사했어요. 붙여넣으면 모두 첨부돼요.`,
    );
  }
  async function copyText(id: number) {
    if (copyingTextId !== null) return;
    copyingTextId = id;
    try {
      const count = await invoke<number>('copy_capture_text', { id });
      const text = `텍스트를 클립보드에 복사했어요. (${count}자)`;
      flash(text);
    } catch (e) {
      const errText = String(e);
      flash(errText, 0);
    } finally {
      copyingTextId = null;
    }
  }
  function startFileGesture(e: PointerEvent, id: number) {
    if (e.button !== 0 || !e.isPrimary) return;
    skipClick = false;
    if (e.ctrlKey || e.metaKey || e.shiftKey) return;
    gesture = { pointer: e.pointerId, x: e.clientX, y: e.clientY, id, dragged: false };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }
  function moveFileGesture(e: PointerEvent) {
    if (!gesture || gesture.pointer !== e.pointerId || gesture.dragged || !(e.buttons & 1)) return;
    if (Math.hypot(e.clientX - gesture.x, e.clientY - gesture.y) < 5) return;
    const id = gesture.id;
    gesture.dragged = true;
    skipClick = true;
    if (!selected.has(id)) {
      selection = [id];
      selectionAnchor = id;
    }
    const ids = shots.filter((s) => selected.has(s.id)).map((s) => s.id);
    void run(() => invoke('drag_files', { ids }));
  }
  function endFileGesture(e: PointerEvent) {
    if (gesture?.pointer === e.pointerId) gesture = null;
  }

  function startMarquee(e: PointerEvent) {
    if (
      !collection ||
      !filtered.length ||
      e.button !== 0 ||
      !e.isPrimary ||
      e.pointerType === 'touch' ||
      !(e.target instanceof Element) ||
      e.target.closest('.image-wrap, button, input')
    ) return;

    const bounds = collection.getBoundingClientRect();
    if (e.clientX >= bounds.left + collection.clientWidth) return;
    marquee = {
      pointer: e.pointerId,
      startX: e.clientX,
      startY: e.clientY + collection.scrollTop,
      x: e.clientX,
      y: e.clientY,
      original: [...selection],
      additive: e.ctrlKey || e.metaKey,
    };
    collection.setPointerCapture(e.pointerId);
  }
  function updateMarquee() {
    if (!marquee || !collection) return;
    const bounds = collection.getBoundingClientRect();
    const endX = Math.max(bounds.left, Math.min(marquee.x, bounds.right));
    const left = Math.min(marquee.startX, endX);
    const right = Math.max(marquee.startX, endX);
    const startY = marquee.startY - collection.scrollTop;
    const endY = Math.max(bounds.top, Math.min(marquee.y, bounds.bottom));
    const top = Math.min(startY, endY);
    const bottom = Math.max(startY, endY);
    selectionBox = {
      x: left - bounds.left,
      y: top - bounds.top,
      width: right - left,
      height: bottom - top,
    };

    const ids = new Set(marquee.additive ? marquee.original : []);
    for (const card of collection.querySelectorAll<HTMLElement>('[data-capture-id]')) {
      const rect = card.getBoundingClientRect();
      if (rect.left < right && rect.right > left && rect.top < bottom && rect.bottom > top) {
        ids.add(Number(card.dataset.captureId));
      }
    }
    const next = [...ids];
    if (next.length !== selection.length || next.some((id, i) => id !== selection[i])) {
      selection = next;
    }
  }
  function scrollMarquee() {
    scrollFrame = 0;
    if (!collection || !marquee || !selectionBox) return;
    const bounds = collection.getBoundingClientRect();
    const edge = 28;
    const distance =
      Math.max(0, bounds.top + edge - marquee.y) -
      Math.max(0, marquee.y - bounds.bottom + edge);
    if (!distance) return;
    const previous = collection.scrollTop;
    const speed = Math.min(20, Math.ceil(Math.abs(distance) / 3));
    collection.scrollTop -= Math.sign(distance) * speed;
    if (collection.scrollTop === previous) return;
    updateMarquee();
    scrollFrame = requestAnimationFrame(scrollMarquee);
  }
  function moveMarquee(e: PointerEvent) {
    if (marquee?.pointer !== e.pointerId || !collection || !(e.buttons & 1)) return;
    marquee.x = e.clientX;
    marquee.y = e.clientY;
    const startY = marquee.startY - collection.scrollTop;
    if (!selectionBox && Math.hypot(e.clientX - marquee.startX, e.clientY - startY) < 5) return;
    updateMarquee();
    if (!scrollFrame) scrollFrame = requestAnimationFrame(scrollMarquee);
  }
  function finishMarquee(commit: boolean) {
    if (!marquee) return;
    const { pointer, original, additive } = marquee;
    marquee = null;
    if (!commit) {
      const available = new Set(filtered.map(({ id }) => id));
      selection = original.filter((id) => available.has(id));
    } else if (selectionBox || !additive) {
      if (!selectionBox) clearSelection();
      selectionAnchor = null;
    }
    selectionBox = undefined;
    cancelAnimationFrame(scrollFrame);
    scrollFrame = 0;
    if (collection?.hasPointerCapture(pointer)) collection.releasePointerCapture(pointer);
  }
  function endMarquee(e: PointerEvent) {
    if (marquee?.pointer === e.pointerId) finishMarquee(e.type === 'pointerup');
  }
  async function toggleKeep() {
    if (saving || !selection.length) return;
    const ids = [...selection];
    const kept = !allKept;
    saving = true;
    try {
      await run(async () => {
        await invoke('set_capture_kept', { ids, kept });
        await refresh();
      }, kept ? `${ids.length}장을 저장했어요. 자동으로 지워지지 않아요.` : '저장을 취소했어요. 임시 캡처는 하루 뒤 아카이브로 옮겨져요.');
    } finally {
      saving = false;
    }
  }
  async function deleteSelected() {
    if (saving || !selection.length) return;
    const ids = [...selection];
    saving = true;
    try {
      await run(async () => {
        await invoke('delete_captures', { ids });
        await refresh();
      }, `${ids.length}장을 휴지통으로 보냈어요.`);
    } finally {
      saving = false;
    }
  }
  function closeContextMenu(restoreFocus = false) {
    const trigger = context?.trigger;
    context = undefined;
    if (restoreFocus) trigger?.focus();
  }
  async function openContextMenu(card: HTMLElement, x: number, y: number) {
    const trigger = card.querySelector<HTMLElement>('.thumb');
    if (!trigger || saving) return;
    const id = Number(card.dataset.captureId);
    if (!selected.has(id)) {
      selection = [id];
      selectionAnchor = id;
    }
    context = { x, y, trigger };
    await tick();
    if (!context || !contextMenu) return;
    context.x = Math.max(4, Math.min(context.x, innerWidth - contextMenu.offsetWidth - 4));
    context.y = Math.max(4, Math.min(context.y, innerHeight - contextMenu.offsetHeight - 4));
    contextMenu.querySelector('button')?.focus();
  }
  function onContextMenu(e: MouseEvent) {
    if (!(e.target instanceof Element)) return;
    if (e.target.closest('.rename-form')) return;
    const card = e.target.closest<HTMLElement>('[data-capture-id]');
    if (!card) return;
    e.preventDefault();
    void openContextMenu(card, e.clientX, e.clientY);
  }
  function stripPngExt(name: string): string {
    return name.replace(/\.png$/i, '');
  }
  function focusCardThumb(id: number) {
    collection
      ?.querySelector<HTMLButtonElement>(`[data-capture-id="${id}"] .thumb`)
      ?.focus({ preventScroll: true });
  }
  async function startRename(item: Capture) {
    if (saving || renaming?.saving) return;
    closeContextMenu(false);
    selection = [item.id];
    selectionAnchor = item.id;
    const stem = stripPngExt(item.name);
    renaming = { id: item.id, value: stem, originalStem: stem, saving: false };
    await tick();
    renameInput?.scrollIntoView({ block: 'nearest' });
    renameInput?.focus();
    renameInput?.select();
  }
  function cancelRename(restoreFocus = false) {
    const id = renaming?.id;
    renaming = null;
    if (restoreFocus && id !== undefined) {
      void tick().then(() => focusCardThumb(id));
    }
  }
  async function commitRename(restoreFocus = false, fromBlur = false) {
    if (!renaming || renaming.saving) return;
    const { id, value, originalStem } = renaming;
    const trimmed = stripPngExt(value.trim()).trim();
    if (!trimmed) {
      if (fromBlur) {
        renaming = null;
        return;
      }
      flash('새 이름을 입력하세요.');
      renameInput?.focus();
      return;
    }
    if (trimmed === originalStem) {
      cancelRename(restoreFocus);
      return;
    }
    renaming.saving = true;
    try {
      const renamed = await invoke<string>('rename_capture', { id, name: trimmed });
      renaming = null;
      await refresh();
      flash(`이름을 '${renamed}'(으)로 변경했어요.`);
      if (restoreFocus) {
        await tick();
        focusCardThumb(id);
      }
    } catch (e) {
      flash(String(e), 0);
      if (renaming?.id === id) {
        if (fromBlur) {
          renaming = null;
        } else {
          renaming.saving = false;
          await tick();
          renameInput?.focus();
          renameInput?.select();
        }
      }
    }
  }
  function onRenameKey(e: KeyboardEvent) {
    if (e.isComposing || e.keyCode === 229) return;
    if (e.key === 'Enter') {
      e.preventDefault();
      e.stopPropagation();
      void commitRename(true, false);
    } else if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      cancelRename(true);
    }
  }
  function editSelection() {
    const captureIds = shots.filter(s => selected.has(s.id)).map(s => s.id);
    closeContextMenu();
    void run(() => invoke('open_preview', { ids: captureIds, edit: true }));
  }
  function openEditor(item: Capture) {
    closeContextMenu(false);
    void run(() => invoke('open_preview', { ids: [item.id], edit: true }));
  }
  function openExternally(item: Capture) {
    closeContextMenu(false);
    void run(() => invoke('open_capture', { id: item.id }));
  }
  function captureAt(target: Element) {
    const id = Number(target.closest<HTMLElement>('[data-capture-id]')?.dataset.captureId);
    return shots.find((item) => item.id === id);
  }
  function onKey(e: KeyboardEvent) {
    if (settings) return;
    if (renaming) {
      if (e.key === 'Escape' && !e.isComposing && e.keyCode !== 229) {
        e.preventDefault();
        cancelRename(true);
      }
      return;
    }
    if (context) {
      if (e.key === 'Tab' || e.key === 'Escape') {
        closeContextMenu(true);
        if (e.key === 'Escape') e.preventDefault();
      } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
        e.preventDefault();
        const items = Array.from(contextMenu?.querySelectorAll<HTMLButtonElement>('button') ?? []);
        if (items.length) {
          const current = items.indexOf(e.target as HTMLButtonElement);
          const delta = e.key === 'ArrowDown' ? 1 : -1;
          const next = current === -1 ? 0 : (current + delta + items.length) % items.length;
          items[next]?.focus();
        }
      }
      return;
    }
    if (e.key === 'Escape') {
      if (marquee) finishMarquee(false);
      else if (query) {
        query = '';
        clearSelection();
        search?.blur();
      } else if (selection.length > 1) clearSelection();
      else void run(() => invoke('hide_history'));
      return;
    }
    if (
      e.isComposing ||
      (e.target instanceof HTMLElement &&
        (e.target.isContentEditable || e.target.matches('input, textarea, select')))
    ) return;
    if (
      matches(e, 'history.rename') &&
      !e.repeat &&
      !marquee && !gesture?.dragged
    ) {
      const item =
        selection.length === 1
          ? shots.find((s) => s.id === selection[0])
          : selection.length === 0 && e.target instanceof Element
            ? captureAt(e.target)
            : undefined;
      if (item) {
        e.preventDefault();
        void startRename(item);
      }
      return;
    }
    if (
      matches(e, 'history.edit') &&
      !e.repeat &&
      !marquee && !gesture?.dragged
    ) {
      if (selection.length > 1) {
        e.preventDefault();
        editSelection();
        return;
      }
      const item = selection.length
        ? shots.find((s) => s.id === selection[0])
        : (e.target instanceof Element ? captureAt(e.target) : undefined) ?? filtered[0];
      if (item) {
        e.preventDefault();
        openEditor(item);
      }
      return;
    }
    if (
      matches(e, 'history.copyText') &&
      !e.repeat &&
      !marquee && !gesture?.dragged
    ) {
      const item =
        selection.length === 1
          ? shots.find((s) => s.id === selection[0])
          : selection.length === 0 && e.target instanceof Element
            ? captureAt(e.target)
            : undefined;
      if (item) {
        e.preventDefault();
        void copyText(item.id);
      }
      return;
    }
    if (matches(e, 'history.preview')) {
      if (!(e.target instanceof Element)) return;
      if (e.target.matches('[role="checkbox"]:focus-visible')) return;
      const hovered = collection?.querySelector("[data-capture-id]:hover");
      const item = captureAt(e.target) ?? (hovered && captureAt(hovered)) ??
        (!e.target.closest('button, a')
          ? selection.length ? filtered.find((shot) => selected.has(shot.id)) : filtered[0]
          : undefined);
      if (item) {
        e.preventDefault();
        const ids = selection.length > 1 && selected.has(item.id)
          ? shots.filter((s) => selected.has(s.id)).map((s) => s.id)
          : [item.id];
        if (!e.repeat) void run(() => invoke('open_preview', { ids, edit: false }));
      }
      return;
    }
    if (e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10')) {
      const card = e.target instanceof Element && e.target.closest<HTMLElement>('[data-capture-id]');
      if (card) {
        e.preventDefault();
        const { left, bottom } = card.getBoundingClientRect();
        void openContextMenu(card, left, bottom);
      }
      return;
    }
    if (
      (matches(e, 'history.delete') ||
        (prefs.mac && e.key === 'Backspace' && !e.metaKey && !e.ctrlKey && !e.altKey && !e.shiftKey)) &&
      !e.repeat &&
      !marquee && !gesture?.dragged && selection.length
    ) {
      e.preventDefault();
      void deleteSelected();
      return;
    }
    if (matches(e, 'history.search') ||
        ((e.metaKey || e.ctrlKey) && e.code === 'KeyF')) {
      e.preventDefault();
      search?.focus();
    }
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'a') {
      e.preventDefault();
      selection = filtered.map((v) => v.id);
      selectionAnchor = null;
    }
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'c' && selection.length) {
      e.preventDefault();
      copySelection();
    }
  }
</script>

<svelte:window
  onkeydown={onKey}
  onfocus={() => {
    updateClock();
    if (loaded) void run(refresh);
  }}
  onpointerdown={(e) => {
    if (context && e.target instanceof Node && !contextMenu?.contains(e.target)) closeContextMenu();
  }}
  onblur={() => {
    finishMarquee(false);
    closeContextMenu();
  }}
  ondragover={(e) => e.preventDefault()}
  ondrop={(e) => e.preventDefault()}
/>
<main class="shell history-shell">
  <header class="titlebar library-bar" data-tauri-drag-region>
    <span class="wordmark" data-tauri-drag-region title="Captr">
      <span class="brand-icon"><Scan size={19} strokeWidth={2.3} /></span>
      {#if settings}Captr{/if}
    </span>
    {#if !settings}
      <div class="search">
        <Search size={16} aria-hidden="true" />
        <input
          bind:this={search}
          type="search"
          aria-label="캡처 검색"
          placeholder="캡처 검색"
          title="파일명, 앱, 날짜, 본문 텍스트, 태그 검색 · 초성이나 문장으로도 가능 (/)"
          bind:value={query}
          oninput={() => {
            clearSelection();
          }}
        />
        {#if query}
          <button
            class="icon small"
            aria-label="검색 지우기"
            onclick={() => {
              query = '';
              clearSelection();
              search?.focus();
            }}><X size={14} /></button
          >
        {:else}
          <kbd aria-hidden="true">{keyLabel('history.search')}</kbd>
        {/if}
      </div>
      <label class="size-control" title={'썸네일 크기 · ' + sizes.find(s => s.value === gridSize)?.label}>
        <Grid3x3 size={16} /><ChevronDown size={12} />
        <select aria-label="썸네일 크기" value={gridSize}
          onchange={(e) => {
            setGridSize(e.currentTarget.value as GridSize);
            e.currentTarget.blur();
          }}>
          {#each sizes as { value, label }}
            <option value={value}>{label}</option>
          {/each}
        </select>
      </label>
      <button class="primary" disabled={starting} onclick={capture}>
        <Plus size={15} />{starting ? '여는 중' : '새 캡처'}
      </button>
    {/if}
    <div class="window-actions">
      <button
        class:active={settings}
        class="icon"
        title="설정"
        aria-label="설정"
        onclick={() => {
          settings = !settings;
        }}><Settings2 size={16} /></button
      >
      <button
        class="icon"
        title="트레이 접기"
        aria-label="트레이 접기"
        onclick={() => run(() => invoke('hide_history'))}><X size={17} /></button
      >
    </div>
  </header>
  {#if settings}
    <Settings
      initial={prefs}
      close={() => (settings = false)}
      saved={() => {
        settings = false;
        void run(loadPrefs, '단축키를 저장했어요.');
      }}
    />
  {:else}
    {#if prefs.warning}
      <button class="warning" onclick={() => (settings = true)}>
        {prefs.warning}<ChevronRight size={14} />
      </button>
    {/if}
    <div class="library-filter">
      <div class="filter-tabs" role="group" aria-label="캡처 필터">
        {#each views as { value, label } (value)}
          <button aria-pressed={view === value} onclick={() => show(value)}>
            {label}{#if counts[value]}<span>{counts[value]}</span>{/if}
          </button>
        {/each}
      </div>
      <p>{current.about}</p>
    </div>
    <div class="collection-wrap">
      <div
        class="collection"
        class:selecting={!!selectionBox}
        role="group"
        aria-label="날짜별 캡처"
        data-size={gridSize}
        bind:this={collection}
        oncontextmenu={onContextMenu}
        ondblclick={(e) => {
          if (!(e.target instanceof Element) || e.target.closest('.check, .rename-form')) return;
          if (e.ctrlKey || e.metaKey || e.shiftKey) return;
          const item = captureAt(e.target);
          if (item) openEditor(item);
        }}
        onpointerdown={startMarquee}
        onpointermove={moveMarquee}
        onpointerup={endMarquee}
        onpointercancel={endMarquee}
        onlostpointercapture={endMarquee}
      >
        {#if !loaded}
          <div class="empty">
            <Layers2 size={22} />
            <p>최근 캡처를 불러오는 중…</p>
          </div>
        {:else if !shots.length}
          <div class="empty">
            <div class="empty-mark" aria-hidden="true">
              <ImageIcon size={25} strokeWidth={1.5} />
            </div>
            <h2>아직 캡처가 없어요</h2>
            <p>새 캡처를 누르거나 단축키로 화면을 찍으세요.</p>
            <dl class="key-guide" aria-label="주요 단축키">
              <dt>{#each displayKeys(prefs.keys.capture, prefs.mac) as k}<kbd>{k}</kbd>{/each}</dt>
              <dd>화면 캡처</dd>
              <dt>{#each displayKeys(prefs.keys.history, prefs.mac) as k}<kbd>{k}</kbd>{/each}</dt>
              <dd>Captr 열기</dd>
              <dt><kbd>{keyLabel('editor.edit')}</kbd></dt>
              <dd>미리보기에서 주석 편집</dd>
              <dt><kbd>{keyLabel('editor.copyText')}</kbd></dt>
              <dd>미리보기에서 텍스트 복사</dd>
            </dl>
          </div>
        {:else if !query.trim() && !counts[view]}
          <div class="empty">
            <div class="empty-mark" aria-hidden="true">
              {#if view === 'saved'}<Save size={25} strokeWidth={1.5} />
              {:else if view === 'archive'}<Archive size={25} strokeWidth={1.5} />
              {:else}<ImageIcon size={25} strokeWidth={1.5} />{/if}
            </div>
            {#if view === 'saved'}
              <h2>저장한 캡처가 없어요</h2>
              <p>계속 두고 싶은 캡처를 선택한 뒤 <strong>저장</strong>을 누르세요.</p>
            {:else if view === 'archive'}
              <h2>아카이브가 비어 있어요</h2>
              <p>저장하지 않은 캡처가 하루 뒤 이곳으로 옮겨져요.</p>
            {:else}
              <h2>오늘 찍은 캡처가 없어요</h2>
              <p>하루가 지난 캡처는 <strong>저장됨</strong>이나 <strong>아카이브</strong>에 있어요.</p>
            {/if}
          </div>
        {:else if !filtered.length}
          <div class="empty">
            <Search size={28} />
            <h2>검색 결과가 없어요</h2>
            {#if view !== 'archive' && counts.archive}
              <button class="link" onclick={() => show('archive')}>아카이브에서 검색</button>
            {:else}
              <button class="link" onclick={() => (query = '')}>검색 지우기</button>
            {/if}
          </div>
        {:else}
          {#each groups as [label, items] (label)}
            <section class="day">
              <div class="day-heading">
                <h2>{label}</h2>
                <span>{items.length}장</span>
                <button class="link group-select" onclick={() => selectGroup(items)}>
                  {items.every((i) => selected.has(i.id)) ? '선택 해제' : '전체 선택'}
                </button>
              </div>
              <div class="grid">
                {#each items as item (item.id)}
                  {@const capturedAt = localTime(item.createdAt)}
                  {@const resolution = item.width + ' × ' + item.height}
                  {@const retention = item.deleteAt === null
                    ? '저장됨 · 자동으로 지워지지 않음'
                    : item.archivedAt === null
                      ? '임시 · ' + localTime(item.createdAt + DAY, true) + ' 아카이브로 이동'
                      : '자동 삭제 · ' + localTime(item.deleteAt, true)}
                  <article
                    class="card"
                    class:selected={selected.has(item.id)}
                    data-capture-id={item.id}
                  >
                    <div class="image-wrap">
                      <button
                        class="thumb"
                        title="클릭해 선택 · Ctrl(⌘)+클릭으로 여러 장 선택 · 두 번 클릭하거나 E로 주석 편집 · Space로 미리보기 · T로 텍스트 복사 · F2로 이름 변경 · 끌어 첨부"
                        aria-label={item.name + ' 선택'}
                        aria-pressed={selected.has(item.id)}
                        aria-keyshortcuts={ariaKeys('history.preview', 'history.edit', 'history.copyText', 'history.rename')}
                        onpointerdown={(e) => startFileGesture(e, item.id)}
                        onpointermove={moveFileGesture}
                        onpointerup={endFileGesture}
                        onpointercancel={endFileGesture}
                        onlostpointercapture={endFileGesture}
                        onclick={(e) => {
                          if ((!skipClick || e.detail === 0) && e.detail < 2) {
                            select(item.id, e);
                          }
                          skipClick = false;
                        }}
                      >
                        <Thumbnail id={item.id} version={item.digest} />
                      </button>
                      <button
                        class="check"
                        role="checkbox"
                        aria-checked={selected.has(item.id)}
                        aria-label={item.name + ' 선택'}
                        onclick={(e) => select(item.id, e, true)}
                        >{#if selected.has(item.id)}<Check
                            size={13}
                            strokeWidth={3}
                          />{/if}</button
                      >
                    </div>
                    <div class="caption">
                      {#if renaming?.id === item.id}
                        <div class="rename-form">
                          <input
                            bind:this={renameInput}
                            class="rename-input"
                            type="text"
                            aria-label="캡처 이름 변경"
                            maxlength={64}
                            disabled={renaming.saving}
                            bind:value={renaming.value}
                            onkeydown={onRenameKey}
                            onblur={() => void commitRename(false, true)}
                          />
                        </div>
                      {:else}
                        <button
                          class="caption-select"
                          title={[item.name, item.app, capturedAt, resolution, retention]
                            .filter(Boolean).join(' · ')}
                          aria-pressed={selected.has(item.id)}
                          onclick={(e) => select(item.id, e)}
                        >{item.name}</button>
                      {/if}
                      {#if gridSize === 'large'}
                        <small class="capture-details">
                          <span title={item.app}>{item.app || '앱 미상'}</span>
                          <span>{resolution}</span>
                        </small>
                      {/if}
                      {#if gridSize !== 'small'}
                        <small class="capture-meta">
                          <time datetime={new Date(item.createdAt * 1000).toISOString()}
                            title={item.app || resolution}>
                            {capturedAt}
                          </time>
                          {#if item.deleteAt === null}
                            <span class="deadline kept" title={retention}>
                              <Check size={11} aria-hidden="true" /> 저장됨
                            </span>
                          {:else if item.archivedAt === null}
                            <span class="deadline" title={retention}>임시</span>
                          {:else}
                            <time class="deadline" datetime={new Date(item.deleteAt * 1000).toISOString()}
                              title={retention}>
                              {deletionLabel(item.deleteAt, now)}
                            </time>
                          {/if}
                        </small>
                      {/if}
                      {#if query.trim() && ocrMatches[String(item.id)]}
                        <small class="ocr-snippet" title={ocrMatches[String(item.id)]}>
                          <ScanText size={11} aria-hidden="true" />
                          <span>{ocrMatches[String(item.id)]}</span>
                        </small>
                      {/if}
                    </div>
                  </article>
                {/each}
              </div>
            </section>
          {/each}
        {/if}
      </div>
      {#if selectionBox}
        <div
          class="selection-box"
          aria-hidden="true"
          style:left={selectionBox.x + 'px'}
          style:top={selectionBox.y + 'px'}
          style:width={selectionBox.width + 'px'}
          style:height={selectionBox.height + 'px'}
        ></div>
      {/if}
    </div>
  {/if}
  {#if message}<div class="notice" role="status">
      <span>{message}</span><button
        class="icon small"
        aria-label="알림 닫기"
        onclick={() => (message = '')}><X size={13} /></button
      >
    </div>{/if}
  {#if !settings}
    <footer class:selection-bar={selection.length > 0}>
      {#if selection.length}
        <button class="icon" title="모두 선택 해제" aria-label="모두 선택 해제" onclick={clearSelection}>
          <X size={14} />
        </button>
        <div class="selection-summary">
          <strong>{selection.length}장 선택</strong>
        </div>
        <button
          class="mini-action"
          title={selection.length > 1 ? '선택한 이미지를 파일로 복사 (붙여넣으면 모두 첨부)' : '이미지 복사'}
          onclick={copySelection}
        >
          <Copy size={14} /> 복사
        </button>
        {#if selection.length === 1}
          <button
            class="mini-action"
            disabled={copyingTextId !== null}
            title={`이미지에서 텍스트 추출해 복사 (${keyLabel('history.copyText')})`}
            onclick={() => void copyText(selection[0])}
          >
            <ScanText size={14} /> 텍스트
          </button>
        {:else}
          <button class="mini-action" title={`선택한 캡처 주석 편집 (${keyLabel('history.edit')})`} onclick={editSelection}>
            <PenLine size={14} /> 주석 편집
          </button>
        {/if}
        <button class="mini-action keep-action" disabled={saving} title={keepHint} onclick={toggleKeep}>
          <KeepIcon size={14} /> {keepLabel}
        </button>
        <button
          class="mini-action danger-action"
          disabled={saving}
          title="선택한 캡처를 휴지통으로 보내기 (Delete)"
          aria-keyshortcuts={ariaKeys('history.delete') + (prefs.mac ? ' Backspace' : '')}
          onclick={deleteSelected}
        ><Trash2 size={14} /> 삭제</button>
      {:else}
        <button class="folder open-folder" onclick={() => run(() => invoke('open_folder'))}>
          <FolderOpen size={15} /> 캡처 폴더
        </button>
        {#if filtered.length}
          <span class="history-total">{query.trim() ? '검색 결과' : current.label} {filtered.length}장</span>
        {:else}
          <button class="folder" onclick={() => (settings = !settings)}>
            <Keyboard size={15} /> 단축키
          </button>
        {/if}
      {/if}
    </footer>
  {/if}
  <span class="selection-announcement" aria-live="polite">
    {!settings && !selectionBox && selection.length ? selection.length + '장 선택' : ''}
  </span>
  {#if context}
    <div
      class="capture-context-menu"
      role="menu"
      aria-label={'선택한 캡처 ' + selection.length + '장 작업'}
      bind:this={contextMenu}
      style:left={context.x + 'px'}
      style:top={context.y + 'px'}
    >
      {#if selection.length === 1}
        <button role="menuitem" tabindex="-1" disabled={copyingTextId !== null} onclick={() => {
          const id = selection[0];
          closeContextMenu(true);
          if (id !== undefined) void copyText(id);
        }}><ScanText size={14} /><span>텍스트 복사</span><kbd class="menu-kbd">{keyLabel('history.copyText')}</kbd></button>
        <button role="menuitem" tabindex="-1" onclick={() => {
          const target = shots.find((s) => s.id === selection[0]);
          if (target) openEditor(target);
        }}><PenLine size={14} /><span>주석 편집</span><kbd class="menu-kbd">{keyLabel('history.edit')}</kbd></button>
        <button role="menuitem" tabindex="-1" onclick={() => {
          const target = shots.find((s) => s.id === selection[0]);
          if (target) openExternally(target);
        }}><ExternalLink size={14} /><span>기본 앱으로 열기</span></button>
        <button role="menuitem" tabindex="-1" onclick={() => {
          const target = shots.find((s) => s.id === selection[0]);
          closeContextMenu(false);
          if (target) void startRename(target);
        }}><Pencil size={14} /><span>이름 변경</span><kbd class="menu-kbd">{keyLabel('history.rename')}</kbd></button>
      {:else}
        <button role="menuitem" tabindex="-1" onclick={editSelection}>
          <PenLine size={14} />{selection.length}장 주석 편집<kbd class="menu-kbd">{keyLabel('history.edit')}</kbd>
        </button>
      {/if}
      <button role="menuitem" tabindex="-1" title={keepHint} onclick={() => {
        closeContextMenu(true);
        void toggleKeep();
      }}><KeepIcon size={14} /> {keepLabel}</button>
      <button role="menuitem" tabindex="-1" class="danger-action" onclick={() => {
        closeContextMenu(true);
        void deleteSelected();
      }}><Trash2 size={14} /> {selection.length > 1 ? `${selection.length}장 삭제` : '삭제'}</button>
    </div>
  {/if}
</main>
