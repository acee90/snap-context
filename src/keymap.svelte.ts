// Keyboard shortcuts that only work inside Captr's own windows. The two OS-wide shortcuts
// (capture, open history) are separate: they go through `set_shortcuts` and the OS.
import { invoke, listen, displayKeys, type Preferences } from './api';

export type Scope = 'overlay' | 'editor' | 'history';

export const mac = navigator.platform.includes('Mac');

export interface Action {
  id: string;
  scope: Scope;
  label: string;
  /** Default key. Platform-specific defaults are resolved here once. */
  def: string;
  /** Hidden from lists and handlers on platforms where the action does not exist. */
  skip?: boolean;
  /** Listed in the settings. The rest keep their default key and are reserved in conflict checks. */
  common?: boolean;
}

export const scopes: { id: Scope; title: string; note: string }[] = [
  { id: 'overlay', title: '캡처 화면', note: '영역을 고르는 동안 쓰는 키예요.' },
  { id: 'editor', title: '미리보기·편집', note: '캡처를 열었을 때 쓰는 키예요.' },
  { id: 'history', title: '최근 캡처', note: '캡처 목록에서 쓰는 키예요.' },
];

const actionList: Action[] = [
  { id: 'overlay.region', scope: 'overlay', label: '사각형 영역', def: mac ? '3' : '1' },
  { id: 'overlay.window', scope: 'overlay', label: '창', def: '2' },
  { id: 'overlay.screen', scope: 'overlay', label: '전체 화면', def: mac ? '1' : '3' },
  { id: 'overlay.freeform', scope: 'overlay', label: '자유형', def: '4', skip: mac },
  { id: 'overlay.hideTools', scope: 'overlay', label: '도구 막대 숨기기', def: 'H' },

  { id: 'editor.edit', scope: 'editor', label: '주석 편집 켜기·끄기', def: 'E', common: true },
  { id: 'editor.copyText', scope: 'editor', label: '텍스트 복사', def: 'T', common: true },
  { id: 'editor.rect', scope: 'editor', label: '사각형 도구', def: 'R', common: true },
  { id: 'editor.arrow', scope: 'editor', label: '화살표 도구', def: 'A', common: true },
  { id: 'editor.mosaic', scope: 'editor', label: '모자이크 도구', def: 'M', common: true },
  { id: 'editor.number', scope: 'editor', label: '번호 도구', def: 'N', common: true },
  { id: 'editor.red', scope: 'editor', label: '빨강', def: '1' },
  { id: 'editor.blue', scope: 'editor', label: '파랑', def: '2' },
  { id: 'editor.orange', scope: 'editor', label: '주황', def: '3' },
  { id: 'editor.undo', scope: 'editor', label: '실행 취소', def: 'Mod+Z' },
  { id: 'editor.redo', scope: 'editor', label: '다시 실행', def: 'Mod+Shift+Z' },
  { id: 'editor.save', scope: 'editor', label: '저장 및 복사', def: 'Enter' },
  { id: 'editor.saveCopy', scope: 'editor', label: '사본으로 저장', def: 'Shift+Enter' },
  { id: 'editor.close', scope: 'editor', label: '미리보기 닫기', def: 'Space' },

  { id: 'history.preview', scope: 'history', label: '미리보기', def: 'Space', common: true },
  { id: 'history.edit', scope: 'history', label: '주석 편집', def: 'E', common: true },
  { id: 'history.copyText', scope: 'history', label: '텍스트 복사', def: 'T', common: true },
  { id: 'history.rename', scope: 'history', label: '이름 변경', def: 'F2' },
  { id: 'history.delete', scope: 'history', label: '삭제', def: 'Delete' },
  { id: 'history.search', scope: 'history', label: '검색', def: 'Slash' },
];

export const actions: Action[] = actionList.filter((a) => !a.skip);
const byId = new Map(actions.map((a) => [a.id, a]));

/** Keys that cannot be reassigned. Shown read-only, and reserved when checking conflicts. */
export const fixedKeys: Record<Scope, { keys: string; label: string; only?: 'mac' | 'other' }[]> = {
  overlay: [
    { keys: 'Escape', label: '캡처 취소' },
    { keys: 'Enter', label: '전체 화면 모드에서 캡처 확정' },
    { keys: 'Space', label: '사각형 ↔ 창 전환', only: 'mac' },
  ],
  editor: [
    { keys: 'Escape', label: '닫기 · 그리는 중이면 취소' },
    { keys: 'ArrowLeft', label: '이전 캡처 (여러 장일 때)' },
    { keys: 'ArrowRight', label: '다음 캡처 (여러 장일 때)' },
    { keys: 'Mod+C', label: '선택한 텍스트 또는 이미지 복사' },
    { keys: 'Mod+S', label: '저장 및 복사' },
    { keys: 'Mod+Shift+S', label: '사본으로 저장' },
    { keys: 'Mod+Y', label: '다시 실행' },
    { keys: 'Mod+0', label: '배율 100%' },
  ],
  history: [
    { keys: 'Escape', label: '선택 해제 · 닫기' },
    { keys: 'Mod+F', label: '검색' },
    { keys: 'Mod+A', label: '전체 선택' },
    { keys: 'Mod+C', label: '이미지 복사' },
  ],
};

let overrides = $state<Record<string, string>>({});
let ready = false;

/** Current key for an action, e.g. `Mod+Z`, `R` or `Space`. */
export function binding(id: string): string {
  return overrides[id] ?? byId.get(id)?.def ?? '';
}

export function defaultBinding(id: string): string {
  return byId.get(id)?.def ?? '';
}

function parse(json: string): Record<string, string> {
  try {
    const value: unknown = JSON.parse(json || '{}');
    if (!value || typeof value !== 'object') return {};
    const result: Record<string, string> = {};
    for (const [id, key] of Object.entries(value)) {
      if (byId.has(id) && typeof key === 'string' && key) result[id] = key;
    }
    return result;
  } catch {
    return {};
  }
}

/** The map to store: only the keys that differ from their defaults. */
export function serialize(map: Record<string, string>): string {
  const changed: Record<string, string> = {};
  for (const action of actions) {
    const key = map[action.id];
    if (key && key !== action.def) changed[action.id] = key;
  }
  return JSON.stringify(changed);
}

export function currentBindings(): Record<string, string> {
  return Object.fromEntries(actions.map((a) => [a.id, binding(a.id)]));
}

/** Loads saved overrides and follows later changes from the settings screen. */
export function startKeymap() {
  if (ready) return;
  ready = true;
  void listen<string>('app-shortcuts-changed', (e) => {
    overrides = parse(e.payload);
  });
  void invoke<Preferences>('preferences')
    .then((prefs) => {
      overrides = parse(prefs.appKeys);
    })
    .catch(() => {
      /* The defaults stay in effect. */
    });
}

const named: Record<string, string> = {
  Space: 'Space',
  Enter: 'Enter',
  NumpadEnter: 'Enter',
  Delete: 'Delete',
  Slash: 'Slash',
};

/** Normalizes a key event to the stored form, or null for keys that cannot be bound. */
export function fromEvent(e: KeyboardEvent): string | null {
  const code = e.code;
  let main: string | undefined;
  if (/^Key[A-Z]$/.test(code)) main = code.slice(3);
  else if (/^Digit[0-9]$/.test(code)) main = code.slice(5);
  else if (/^Numpad[0-9]$/.test(code)) main = code.slice(6);
  else if (/^F(?:[1-9]|1[0-9]|2[0-4])$/.test(code)) main = code;
  else main = named[code];
  if (!main) return null;
  const mods = [e.ctrlKey || e.metaKey ? 'Mod' : '', e.altKey ? 'Alt' : '', e.shiftKey ? 'Shift' : ''];
  return [...mods.filter(Boolean), main].join('+');
}

/** True when the event is exactly the key assigned to the action. */
export function matches(e: KeyboardEvent, id: string): boolean {
  const key = binding(id);
  return key !== '' && fromEvent(e) === key;
}

/** Display parts such as ['Ctrl', 'Shift', 'Z'] for a stored key. */
export function keyParts(value: string): string[] {
  return displayKeys(value, mac);
}

/** One-line text for tooltips, e.g. "Ctrl+Z". */
export function keyLabel(id: string): string {
  return keyParts(binding(id)).join(mac ? '' : '+');
}

/** Value for `aria-keyshortcuts` covering the given actions. */
export function ariaKeys(...ids: string[]): string {
  return ids
    .map((id) => binding(id).replace('Mod', mac ? 'Meta' : 'Control').replace('Slash', '/'))
    .filter(Boolean)
    .join(' ');
}
