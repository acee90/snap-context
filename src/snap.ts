import type { Point, Rect } from './api';

/**
 * How close the pointer must be to an edge to stick to it, in CSS pixels. The first corner reaches
 * further, because the picker shows where it will land before the button goes down.
 */
const FIRST_REACH = 10;
const REACH = 6;

export interface Snapped extends Point {
  /** Whether this axis sits on a window or screen edge. */
  onX: boolean;
  onY: boolean;
}

export const loose = (p: Point): Snapped => ({ x: p.x, y: p.y, onX: false, onY: false });

/**
 * Moves a point to the nearest visible window edge or screen edge on each axis.
 * `windows` is ordered front to back and, like the points, uses fractions of the screen.
 * An edge that `from` already sits on is ignored, so a selection cannot collapse onto it.
 */
export function snap(p: Point, windows: Rect[], view: { w: number; h: number }, from?: Point): Snapped {
  const reach = from ? REACH : FIRST_REACH;
  const x = nearest(p.x, p.y, reach / view.w, reach / view.h, from?.x, windows, across);
  const y = nearest(p.y, p.x, reach / view.h, reach / view.w, from?.y, windows, down);
  return { x: x ?? p.x, y: y ?? p.y, onX: x !== null, onY: y !== null };
}

/** A window along the axis being snapped (near, far), then along the other one (low, high). */
type Span = [near: number, far: number, low: number, high: number];
const across = (r: Rect): Span => [r.x, r.x + r.w, r.y, r.y + r.h];
const down = (r: Rect): Span => [r.y, r.y + r.h, r.x, r.x + r.w];

function nearest(
  at: number,
  other: number,
  reach: number,
  slack: number,
  taken: number | undefined,
  windows: Rect[],
  span: (r: Rect) => Span,
): number | null {
  let best: number | null = null;
  const offer = (edge: number) => {
    const gap = Math.abs(edge - at);
    if (edge !== taken && gap <= reach && (best === null || gap < Math.abs(best - at))) best = edge;
  };
  offer(0);
  offer(1);
  windows.forEach((r, i) => {
    const [near, far, low, high] = span(r);
    if (other < low - slack || other > high + slack) return;
    const beside = Math.max(low, Math.min(high, other));
    for (const edge of [near, far]) {
      if (Math.abs(edge - at) > reach) continue;
      const hidden = windows.slice(0, i).some((front) => {
        const [n, f, l, h] = span(front);
        return edge > n && edge < f && beside >= l && beside <= h;
      });
      if (!hidden) offer(edge);
    }
  });
  return best;
}
