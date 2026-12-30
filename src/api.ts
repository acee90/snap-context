import { invoke } from '@tauri-apps/api/core';
export { invoke };
export { listen } from '@tauri-apps/api/event';

export interface Capture {
  id: number;
  name: string;
  app: string;
  createdAt: number;
  archivedAt: number | null;
  deleteAt: number | null;
  width: number;
  height: number;
  digest: string;
  ocrStatus: string;
  hasOcrText: boolean;
}
export interface Keys {
  capture: string;
  history: string;
}
export interface Preferences {
  keys: Keys;
  /** JSON of in-app shortcut overrides; see keymap.svelte.ts. */
  appKeys: string;
  warning: string;
  mac: boolean;
}
export interface TaggingStatus {
  connected: boolean;
  enabled: boolean;
  connecting: boolean;
  model: string;
  models: { id: string; label: string }[];
  /** Comma-separated app names. */
  excluded: string;
  paused: string | null;
  queued: number;
  tagged: number;
  untagged: number;
}
export type Mode = 'region' | 'window' | 'screen' | 'freeform';
export interface Point {
  x: number;
  y: number;
}
export interface Rect extends Point {
  w: number;
  h: number;
}
export interface Target {
  id: number;
  title: string;
  app: string;
  rect: Rect;
}
export interface Frame {
  token: number;
  mac: boolean;
  mode: Mode;
  windows: Target[];
  width: number;
  height: number;
}
/** The bottom-right window: the latest capture, or a note after copying without saving. */
export interface Toast {
  revision: number;
  item: Capture | null;
  /** Copied without saving, so there is no capture to show. */
  copied: boolean;
}

export function displayKeys(value: string, mac: boolean): string[] {
  const names: Record<string, string> = {
    Control: 'Ctrl',
    Command: mac ? '⌘' : 'Win',
    Shift: mac ? '⇧' : 'Shift',
    Alt: mac ? '⌥' : 'Alt',
    Mod: mac ? '⌘' : 'Ctrl',
    Slash: '/',
    Escape: 'Esc',
    ArrowLeft: '←',
    ArrowRight: '→',
  };
  return value.split('+').map((k) => names[k] || k.replace(/^(Key|Digit)/, ''));
}

export function dateGroup(seconds: number): string {
  const date = new Date(seconds * 1000);
  const today = new Date();
  const yesterday = new Date(today);
  yesterday.setDate(yesterday.getDate() - 1);
  if (today.toDateString() === date.toDateString()) return '오늘';
  if (yesterday.toDateString() === date.toDateString()) return '어제';
  return date.toLocaleDateString('ko-KR', { year: 'numeric', month: 'long', day: 'numeric' });
}

export function deletionLabel(deadline: number, now: number): string {
  const remaining = deadline - now;
  if (remaining <= 0) return '삭제 대기';
  if (remaining < 60) return '곧 삭제';
  if (remaining < 3600) return Math.ceil(remaining / 60) + '분 후 삭제';
  if (remaining < 86400) return Math.ceil(remaining / 3600) + '시간 후 삭제';
  return Math.ceil(remaining / 86400) + '일 후 삭제';
}

export function localTime(seconds: number, day = false): string {
  return new Date(seconds * 1000).toLocaleString('ko-KR', {
    ...(day ? ({ month: 'numeric', day: 'numeric' } as const) : {}),
    hour: '2-digit',
    minute: '2-digit',
    hour12: false,
  });
}
