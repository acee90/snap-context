<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { ArrowLeft, Keyboard, Check, RotateCcw } from '@lucide/svelte';
  import { invoke, displayKeys, type Preferences, type Keys } from './api';
  import {
    actions,
    scopes,
    fixedKeys,
    currentBindings,
    defaultBinding,
    fromEvent,
    keyParts,
    mac,
    serialize,
  } from './keymap.svelte';
  import Tagging from './Tagging.svelte';
  let { initial, close, saved }: { initial: Preferences; close: () => void; saved: () => void } =
    $props();
  const globals = [
    { id: 'capture', label: '캡처 시작', note: '어느 앱에서든 화면 캡처를 시작해요.' },
    { id: 'history', label: '최근 캡처 열기', note: '어느 앱에서든 Captr 창을 열어요.' },
  ] as const;
  // Every change is saved at once. Only the listed actions keep custom keys.
  let keys = $state<Keys>(untrack(() => ({ ...initial.keys })));
  let app = $state<Record<string, string>>(
    untrack(() => {
      const current = currentBindings();
      return Object.fromEntries(actions.map((a) => [a.id, a.common ? current[a.id] : a.def]));
    }),
  );
  let recording = $state<string | null>(null);
  // Shown under the row it belongs to, so it is never out of view.
  let problem = $state({ id: '', text: '' });
  let done = $state('');
  let doneTimer: ReturnType<typeof setTimeout> | undefined;
  let saving = $state(false);
  onMount(() => () => clearTimeout(doneTimer));

  const tabs = [
    { id: 'shortcuts', label: '단축키' },
    { id: 'tagging', label: '자동 태깅' },
  ] as const;
  let tab = $state<(typeof tabs)[number]['id']>('shortcuts');
  function show(id: typeof tab) {
    tab = id;
    stop();
  }
  function moveTab(e: KeyboardEvent) {
    if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return;
    e.preventDefault();
    const step = e.key === 'ArrowRight' ? 1 : -1;
    const at = tabs.findIndex((t) => t.id === tab);
    show(tabs[(at + step + tabs.length) % tabs.length].id);
    document.getElementById('settings-tab-' + tab)?.focus();
  }

  const isGlobal = (id: string): id is keyof Keys => id === 'capture' || id === 'history';
  const listed = actions.filter((a) => a.common);
  const groups = scopes
    .map((scope) => ({ ...scope, items: listed.filter((a) => a.scope === scope.id) }))
    .filter((g) => g.items.length);
  const changed = $derived(listed.some((a) => app[a.id] !== a.def));

  function conflict(id: string, combo: string): string {
    const action = actions.find((a) => a.id === id);
    if (!action) return '';
    const other = actions.find((a) => a.scope === action.scope && a.id !== id && app[a.id] === combo);
    if (other) return `‘${other.label}’에서 이미 쓰는 키예요.`;
    const fixed = fixedKeys[action.scope].find(
      (f) => f.keys === combo && (!f.only || (f.only === 'mac') === mac),
    );
    if (fixed) return `‘${fixed.label}’에 고정된 키예요.`;
    return '';
  }

  function record(e: KeyboardEvent) {
    if (!recording) {
      if (e.key !== 'Escape') return;
      // Leaving a text field saves it.
      if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
      close();
      return;
    }
    // Keep the key from reaching the library behind this screen (Delete, Space, ...).
    e.preventDefault();
    e.stopPropagation();
    if (e.key === 'Escape') {
      stop();
      return;
    }
    if (['Control', 'Shift', 'Alt', 'Meta'].includes(e.key)) return;
    if (isGlobal(recording)) {
      const mods = [
        e.ctrlKey ? 'Control' : '',
        e.metaKey ? 'Command' : '',
        e.altKey ? 'Alt' : '',
        e.shiftKey ? 'Shift' : '',
      ].filter(Boolean);
      const key = e.code.replace(/^(Digit|Key)/, '');
      if (!mods.length || !/^(?:[A-Z0-9]|F(?:[1-9]|1[0-9]|2[0-4]))$/.test(key)) {
        fail(recording, '조합 키와 문자, 숫자 또는 기능 키를 함께 누르세요.');
        return;
      }
      void apply(recording, { ...keys, [recording]: [...mods, key].join('+') }, app);
    } else {
      const combo = fromEvent(e);
      if (!combo || e.altKey) {
        fail(recording, '문자, 숫자, 기능 키, Space, Enter, Delete, / 중 하나를 누르세요. Alt 조합은 쓸 수 없어요.');
        return;
      }
      const taken = conflict(recording, combo);
      if (taken) {
        fail(recording, taken);
        return;
      }
      void apply(recording, keys, { ...app, [recording]: combo });
    }
  }
  function fail(id: string, text: string) {
    problem = { id, text };
  }
  function stop() {
    recording = null;
    problem = { id: '', text: '' };
  }
  function reset(id: string) {
    const def = defaultBinding(id);
    const taken = conflict(id, def);
    if (taken) fail(id, taken);
    else void apply(id, keys, { ...app, [id]: def });
  }

  function resetAll() {
    void apply('all', keys, Object.fromEntries(actions.map((a) => [a.id, a.def])));
  }

  /** Saves right away; on failure the shown keys stay as they were. */
  async function apply(id: string, nextKeys: Keys, nextApp: Record<string, string>) {
    if (saving) return;
    stop();
    clearTimeout(doneTimer);
    done = '';
    saving = true;
    try {
      await invoke('set_shortcuts', {
        keys: $state.snapshot(nextKeys),
        appKeys: serialize($state.snapshot(nextApp)),
      });
      keys = nextKeys;
      app = nextApp;
      done = id;
      doneTimer = setTimeout(() => (done = ''), 2000);
      saved();
    } catch (e) {
      fail(id, String(e));
    } finally {
      saving = false;
    }
  }

  function start(id: string) {
    stop();
    done = '';
    recording = id;
  }
</script>

{#snippet savedMark(id: string)}
  {#if done === id}<span class="saved-mark"><Check size={13} aria-hidden="true" />저장됨</span>{/if}
{/snippet}
{#snippet note(id: string)}
  {#if problem.id === id}<p class="form-error" role="alert">{problem.text}</p>{/if}
{/snippet}

<svelte:window onkeydown={record} />
<section class="settings">
  <button class="back" onclick={close}><ArrowLeft size={15} /> 최근 캡처</button>
  <h1>설정</h1>
  <div class="settings-tabs" role="tablist" aria-label="설정 구분">
    {#each tabs as t (t.id)}
      <button
        id={'settings-tab-' + t.id}
        role="tab"
        aria-selected={tab === t.id}
        aria-controls={'settings-panel-' + t.id}
        tabindex={tab === t.id ? 0 : -1}
        onclick={() => show(t.id)}
        onkeydown={moveTab}>{t.label}</button
      >
    {/each}
  </div>

  <!-- Both stay mounted, so switching keeps a login in progress. -->
  <div
    id="settings-panel-tagging"
    role="tabpanel"
    aria-labelledby="settings-tab-tagging"
    hidden={tab !== 'tagging'}
  >
    <Tagging />
  </div>
  <div
    id="settings-panel-shortcuts"
    role="tabpanel"
    aria-labelledby="settings-tab-shortcuts"
    hidden={tab !== 'shortcuts'}
  >
  <p class="muted intro">
    항목을 누르고 사용할 키를 입력하면 바로 저장돼요. 취소하려면 Esc를 누르세요.
  </p>
  {#if initial.warning}<p class="form-error" role="status">{initial.warning}</p>{/if}

  <h2 class="settings-group">어디서든</h2>
  {#each globals as g (g.id)}
    <div class="setting-row">
      <label for={'shortcut-' + g.id}>{g.label}</label>
      <div class="key-cell">
        {@render savedMark(g.id)}
        <button
          id={'shortcut-' + g.id}
          class:recording={recording === g.id}
          class="key-field"
          onclick={() => start(g.id)}
        >
          {#if recording === g.id}<Keyboard size={15} /> 키 입력 대기 중
          {:else}{#each displayKeys(keys[g.id], initial.mac) as k}<kbd>{k}</kbd>{/each}{/if}
        </button>
      </div>
    </div>
    {@render note(g.id)}
  {/each}

  {#each groups as scope (scope.id)}
    <h2 class="settings-group">{scope.title}</h2>
    {#each scope.items as a (a.id)}
      <div class="setting-row">
        <label for={'shortcut-' + a.id}>{a.label}</label>
        <div class="key-cell">
          {@render savedMark(a.id)}
          {#if app[a.id] !== a.def}
            <button
              class="icon small"
              title={'기본값으로 되돌리기 (' + keyParts(defaultBinding(a.id)).join(' + ') + ')'}
              aria-label={a.label + ' 기본값으로 되돌리기'}
              onclick={() => reset(a.id)}><RotateCcw size={13} /></button
            >
          {/if}
          <button
            id={'shortcut-' + a.id}
            class:recording={recording === a.id}
            class="key-field"
            onclick={() => start(a.id)}
          >
            {#if recording === a.id}<Keyboard size={15} /> 키 입력 대기 중
            {:else}{#each keyParts(app[a.id] ?? a.def) as k}<kbd>{k}</kbd>{/each}{/if}
          </button>
        </div>
      </div>
      {@render note(a.id)}
    {/each}
  {/each}

  <div class="settings-end">
    {@render savedMark('all')}
    <button class="quiet reset-all" disabled={!changed || saving} onclick={resetAll}>
      <RotateCcw size={14} /> 앱 안 단축키 기본값으로
    </button>
  </div>
  {@render note('all')}
  <span class="selection-announcement" role="status">{done ? '저장했어요.' : ''}</span>
  </div>
</section>
