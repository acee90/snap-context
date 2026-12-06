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
    MousePointer2,
    Check,
    Copy,
    Clock3,
    CalendarClock,
    Undo2,
    Grip,
    ChevronRight,
    Keyboard,
    Image as ImageIcon,
  } from '@lucide/svelte';
  import {
    invoke,
    listen,
    dateGroup,
    localTime,
    displayKeys,
    type Capture,
    type Preferences,
  } from './api';
  import Thumbnail from './Thumbnail.svelte';
  import Settings from './Settings.svelte';

  let shots = $state<Capture[]>([]),
    selection = $state<number[]>([]),
    query = $state('');
  let prefs = $state<Preferences>({
    keys: { capture: 'Control+Shift+7', history: 'Control+Shift+8' },
    warning: '',
    mac: false,
  });
  let settings = $state(false),
    scheduling = $state(false),
    starting = $state(false),
    loaded = $state(false);
  let message = $state(''),
    dateInput = $state(''),
    scheduleError = $state(''),
    saving = $state(false);
  let search = $state<HTMLInputElement>(),
    scheduleField = $state<HTMLInputElement>(),
    dialog = $state<HTMLDialogElement>();
  let revision = 0,
    messageTimer: ReturnType<typeof setTimeout>;
  let gesture: { x: number; y: number; id: number; dragged: boolean } | null = null;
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
  async function refresh() {
    const version = ++revision;
    const items = await invoke<Capture[]>('list_captures');
    if (version !== revision) return;
    shots = items;
    loaded = true;
    selection = selection.filter((id) => items.some((item) => item.id === id));
    if (!selection.length) scheduling = false;
  }
  async function loadPrefs() {
    prefs = await invoke<Preferences>('preferences');
  }
  onMount(() => {
    const subscriptions = [
      listen('library-changed', () => {
        void run(refresh);
      }),
      listen('show-history', () => {
        settings = false;
        scheduling = false;
        void run(refresh);
      }),
      listen<string>('notice', (e) => flash(e.payload, 0)),
    ];
    void run(async () => {
      await Promise.all(subscriptions);
      await Promise.all([loadPrefs(), refresh()]);
    });
    return () => {
      clearTimeout(messageTimer);
      for (const sub of subscriptions) void sub.then((off) => off());
    };
  });
  const filtered = $derived.by(() => {
    const needle = query.trim().toLocaleLowerCase();
    return shots.filter((s) => {
      const d = new Date(s.createdAt * 1000);
      const date = [
        d.getFullYear(),
        String(d.getMonth() + 1).padStart(2, '0'),
        String(d.getDate()).padStart(2, '0'),
      ].join('-');
      return [s.name, s.app, date, dateGroup(s.createdAt)].some((v) =>
        v.toLocaleLowerCase().includes(needle),
      );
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
  const hasScheduled = $derived(shots.some((s) => selection.includes(s.id) && s.deleteAt !== null));

  function toggle(id: number) {
    selection = selection.includes(id) ? selection.filter((v) => v !== id) : [...selection, id];
  }
  function selectGroup(items: Capture[]) {
    const ids = items.map((v) => v.id);
    if (ids.every((id) => selection.includes(id)))
      selection = selection.filter((id) => !ids.includes(id));
    else selection = [...new Set([...selection, ...ids])];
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
  function down(e: PointerEvent, id: number) {
    if (e.button !== 0) return;
    gesture = { x: e.clientX, y: e.clientY, id, dragged: false };
    skipClick = false;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }
  function move(e: PointerEvent) {
    if (!gesture || gesture.dragged || !(e.buttons & 1)) return;
    if (Math.hypot(e.clientX - gesture.x, e.clientY - gesture.y) < 5) return;
    const id = gesture.id;
    gesture.dragged = true;
    skipClick = true;
    if (!selection.includes(id)) selection = [id];
    const ids = shots.filter((s) => selection.includes(s.id)).map((s) => s.id);
    void run(() => invoke('drag_files', { ids }));
  }
  function openSchedule() {
    const d = new Date(Date.now() + 3600000);
    dateInput = new Date(d.getTime() - d.getTimezoneOffset() * 60000).toISOString().slice(0, 16);
    scheduling = true;
    scheduleError = '';
    void tick().then(() => {
      dialog?.showModal();
      scheduleField?.focus();
    });
  }
  async function schedule(at: number | null) {
    if (at !== null && (!Number.isFinite(at) || at <= Date.now() / 1000)) {
      scheduleError = '현재보다 뒤의 시각을 선택하세요.';
      return;
    }
    saving = true;
    try {
      await invoke('schedule_deletion', { ids: [...selection], at });
      scheduling = false;
      await refresh();
      flash(at === null ? '삭제 예약을 취소했어요.' : '선택한 캡처의 삭제를 예약했어요.');
    } catch (e) {
      if (scheduling) scheduleError = String(e);
      else flash(String(e), 0);
    } finally {
      saving = false;
    }
  }
  function onKey(e: KeyboardEvent) {
    if (settings) return;
    if (e.key === 'Escape') {
      if (scheduling) scheduling = false;
      else if (query) {
        query = '';
        search?.blur();
      } else if (selection.length) selection = [];
      else void run(() => invoke('hide_history'));
      return;
    }
    if (scheduling || e.target instanceof HTMLInputElement) return;
    if (e.key === '/' && !e.metaKey && !e.ctrlKey) {
      e.preventDefault();
      search?.focus();
    }
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'a') {
      e.preventDefault();
      selection = filtered.map((v) => v.id);
    }
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'c' && selection.length === 1) {
      e.preventDefault();
      copy(selection[0]);
    }
  }
</script>

<svelte:window
  onkeydown={onKey}
  ondragover={(e) => e.preventDefault()}
  ondrop={(e) => e.preventDefault()}
/>
<main class="shell">
  <header class="titlebar" data-tauri-drag-region>
    <span class="wordmark" data-tauri-drag-region
      ><span class="brand-icon"><Scan size={20} strokeWidth={2.3} /></span> SnapContext</span
    >
    <div class="window-actions">
      <button
        class:active={settings}
        class="icon"
        title="단축키 설정"
        aria-label="단축키 설정"
        onclick={() => {
          scheduling = false;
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
    <div class="history-head">
      <div class="heading-row">
        <div class="heading-title">
          <h1>최근 캡처</h1>
          <span class="count">{shots.length}장</span>
        </div>
        <button class="primary" disabled={starting} onclick={capture}
          ><Plus size={16} />{starting ? '여는 중' : '새 캡처'}</button
        >
      </div>
      <div class="search">
        <Search size={16} /><input
          bind:this={search}
          type="search"
          aria-label="캡처 검색"
          placeholder="파일명, 앱 또는 날짜로 검색"
          bind:value={query}
          oninput={() => {
            selection = [];
            scheduling = false;
          }}
        />
        {#if query}<button
            class="icon small"
            aria-label="검색 지우기"
            onclick={() => {
              query = '';
              search?.focus();
            }}><X size={14} /></button
          >{:else}<kbd>/</kbd>{/if}
      </div>
      {#if prefs.warning}<button class="warning" onclick={() => (settings = true)}
          >{prefs.warning}<ChevronRight size={14} /></button
        >{/if}
    </div>
    <div class="collection">
      {#if !loaded}<div class="empty">
          <Layers2 size={22} />
          <p>최근 캡처를 불러오는 중…</p>
        </div>
      {:else if !shots.length}
        <div class="empty">
          <div class="empty-mark">
            <span class="empty-back"></span><span class="empty-sheet"
              ><ImageIcon size={30} strokeWidth={1.45} /></span
            ><span class="empty-pointer"><MousePointer2 size={19} fill="currentColor" /></span>
          </div>
          <h2>아직 캡처가 없어요</h2>
          <p>새 캡처를 누르거나 단축키로 화면을 찍으세요.</p>
          <button class="shortcut-hint" onclick={capture} aria-label="단축키로 실행하는 새 캡처">
            {#each displayKeys(prefs.keys.capture, prefs.mac) as k}<kbd>{k}</kbd>{/each}
          </button>
        </div>
      {:else if !filtered.length}
        <div class="empty">
          <Search size={28} />
          <h2>검색 결과가 없어요</h2>
          <button class="link" onclick={() => (query = '')}>전체 캡처 보기</button>
        </div>
      {:else}
        {#each groups as [label, items] (label)}
          <section class="day">
            <div class="day-heading">
              <h2>{label}</h2>
              <span>{items.length}</span>
              <button class="link group-select" onclick={() => selectGroup(items)}
                >{items.every((i) => selection.includes(i.id)) ? '선택 해제' : '전체 선택'}</button
              >
            </div>
            <div class="grid">
              {#each items as item (item.id)}
                <article class:selected={selection.includes(item.id)} class="card">
                  <div class="image-wrap">
                    <button
                      class="thumb"
                      title="클릭해서 복사 · 끌어서 첨부"
                      aria-label={item.name + ' 복사 또는 드래그'}
                      onpointerdown={(e) => down(e, item.id)}
                      onpointermove={move}
                      onpointerup={() => (gesture = null)}
                      onpointercancel={() => (gesture = null)}
                      onclick={(e) => {
                        if (!skipClick || e.detail === 0) copy(item.id);
                        skipClick = false;
                      }}
                    >
                      <Thumbnail id={item.id} />
                    </button>
                    <button
                      class="check"
                      role="checkbox"
                      aria-checked={selection.includes(item.id)}
                      aria-label={item.name + ' 선택'}
                      onclick={() => toggle(item.id)}
                      >{#if selection.includes(item.id)}<Check
                          size={13}
                          strokeWidth={3}
                        />{/if}</button
                    >
                  </div>
                  <div class="caption">
                    <strong title={item.name}>{item.name}</strong><small
                      >{localTime(item.createdAt)}<span>·</span>{item.app ||
                        item.width + ' × ' + item.height}</small
                    >
                    {#if item.deleteAt}<small class="deadline"
                        ><Clock3 size={11} />{localTime(item.deleteAt, true)} 삭제 예약</small
                      >{/if}
                  </div>
                </article>
              {/each}
            </div>
          </section>
        {/each}
      {/if}
    </div>
    {#if selection.length}
      <div class="selection-bar">
        <button class="icon small" aria-label="모두 선택 해제" onclick={() => (selection = [])}
          ><X size={14} /></button
        >
        <strong>{selection.length}장 선택</strong>
        {#if selection.length === 1}<button
            class="mini-action"
            title="선택한 이미지 복사"
            onclick={() => copy(selection[0])}><Copy size={14} /> 복사</button
          >{/if}
        {#if hasScheduled}<button
            class="mini-action"
            onclick={() => schedule(null)}
            title="선택한 캡처의 삭제 예약 취소"><Undo2 size={14} /> 예약 취소</button
          >{/if}
        <button class="mini-action" onclick={openSchedule}
          ><CalendarClock size={14} /> 삭제 예약</button
        >
      </div>
    {/if}
  {/if}
  {#if message}<div class="notice" role="status">
      <span>{message}</span><button
        class="icon small"
        aria-label="알림 닫기"
        onclick={() => (message = '')}><X size={13} /></button
      >
    </div>{/if}
  <footer>
    <button class="folder" onclick={() => run(() => invoke('open_folder'))}
      ><FolderOpen size={15} /> 캡처 폴더</button
    >
    {#if shots.length && !settings}<span><Grip size={13} /> 썸네일을 끌어 첨부</span>
    {:else}<button class="folder" onclick={() => (settings = !settings)}
        ><Keyboard size={15} /> 단축키</button
      >{/if}
  </footer>
  {#if scheduling}
    <dialog
      class="dialog"
      bind:this={dialog}
      aria-label="삭제 예약"
      oncancel={() => (scheduling = false)}
    >
      <div class="dialog-head">
        <CalendarClock size={19} />
        <h2>{selection.length}장 삭제 예약</h2>
      </div>
      <label for="delete-at">휴지통으로 보낼 시각</label>
      <input
        bind:this={scheduleField}
        id="delete-at"
        type="datetime-local"
        bind:value={dateInput}
      />
      <p>Archive 보관 기한이 먼저 지나면 그때 정리돼요.</p>
      {#if scheduleError}<p class="form-error" role="alert">{scheduleError}</p>{/if}
      <div class="settings-end">
        <button class="quiet" onclick={() => (scheduling = false)}>취소</button>
        <button
          class="primary"
          disabled={saving}
          onclick={() => schedule(Math.floor(new Date(dateInput).getTime() / 1000))}
          >예약하기</button
        >
      </div>
    </dialog>
  {/if}
</main>
