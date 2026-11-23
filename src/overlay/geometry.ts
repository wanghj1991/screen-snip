//! 选区几何纯函数：全部使用画布本地物理像素坐标。

export interface Pt {
  x: number;
  y: number;
}

export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export type HandleId = "nw" | "n" | "ne" | "e" | "se" | "s" | "sw" | "w";

export const HANDLE_IDS: HandleId[] = ["nw", "n", "ne", "e", "se", "s", "sw", "w"];

export const MIN_SIZE = 2;

export function handlePoints(r: Rect): Record<HandleId, Pt> {
  const mx = r.x + r.w / 2;
  const my = r.y + r.h / 2;
  const right = r.x + r.w;
  const bottom = r.y + r.h;
  return {
    nw: { x: r.x, y: r.y },
    n: { x: mx, y: r.y },
    ne: { x: right, y: r.y },
    e: { x: right, y: my },
    se: { x: right, y: bottom },
    s: { x: mx, y: bottom },
    sw: { x: r.x, y: bottom },
    w: { x: r.x, y: my },
  };
}

export function insideRect(r: Rect, p: Pt): boolean {
  return p.x >= r.x && p.x <= r.x + r.w && p.y >= r.y && p.y <= r.y + r.h;
}

export function hitHandle(r: Rect, p: Pt, hot: number): HandleId | null {
  const pts = handlePoints(r);
  for (const id of HANDLE_IDS) {
    const h = pts[id];
    if (Math.abs(p.x - h.x) <= hot && Math.abs(p.y - h.y) <= hot) return id;
  }
  return null;
}

export function clampPt(p: Pt, bounds: Rect): Pt {
  return {
    x: Math.min(Math.max(p.x, bounds.x), bounds.x + bounds.w),
    y: Math.min(Math.max(p.y, bounds.y), bounds.y + bounds.h),
  };
}

export function normalizeRect(a: Pt, b: Pt): Rect {
  return {
    x: Math.min(a.x, b.x),
    y: Math.min(a.y, b.y),
    w: Math.abs(a.x - b.x),
    h: Math.abs(a.y - b.y),
  };
}

export function clampRect(r: Rect, bounds: Rect): Rect {
  const x = Math.min(Math.max(r.x, bounds.x), bounds.x + bounds.w - MIN_SIZE);
  const y = Math.min(Math.max(r.y, bounds.y), bounds.y + bounds.h - MIN_SIZE);
  return {
    x,
    y,
    w: Math.min(r.w, bounds.x + bounds.w - x),
    h: Math.min(r.h, bounds.y + bounds.h - y),
  };
}

export function resizeRect(r: Rect, handle: HandleId, p: Pt, bounds: Rect): Rect {
  const pt = clampPt(p, bounds);
  let l = r.x;
  let t = r.y;
  let rr = r.x + r.w;
  let b = r.y + r.h;
  if (handle.includes("w")) l = pt.x;
  if (handle.includes("e")) rr = pt.x;
  if (handle.includes("n")) t = pt.y;
  if (handle.includes("s")) b = pt.y;
  const out: Rect = {
    x: Math.min(l, rr),
    y: Math.min(t, b),
    w: Math.max(Math.abs(rr - l), MIN_SIZE),
    h: Math.max(Math.abs(b - t), MIN_SIZE),
  };
  return clampRect(out, bounds);
}

export function moveRect(r: Rect, dx: number, dy: number, bounds: Rect): Rect {
  return clampRect({ ...r, x: r.x + dx, y: r.y + dy }, bounds);
}

/** 窗口智能识别：windows 按 Z 序顶层在前，取首个包含该点的窗口。 */
export function hitWindow(windows: Rect[], p: Pt): Rect | null {
  for (const w of windows) {
    if (insideRect(w, p)) return w;
  }
  return null;
}

/** 与视口求交；交集过小视为不可用。 */
export function intersectRect(r: Rect, bounds: Rect): Rect | null {
  const x = Math.max(r.x, bounds.x);
  const y = Math.max(r.y, bounds.y);
  const right = Math.min(r.x + r.w, bounds.x + bounds.w);
  const bottom = Math.min(r.y + r.h, bounds.y + bounds.h);
  if (right - x <= MIN_SIZE || bottom - y <= MIN_SIZE) return null;
  return { x, y, w: right - x, h: bottom - y };
}

export interface ToolbarLayout {
  left: number;
  top: number;
  flipped: boolean;
}

/** 工具栏定位（CSS 逻辑像素）：选区右下下方，贴底翻转上方，水平 clamp。 */
export function toolbarPosition(
  sel: Rect,
  toolbarW: number,
  toolbarH: number,
  bounds: Rect,
  scale: number,
  gap = 8,
): ToolbarLayout {
  const right = (sel.x + sel.w) / scale;
  const bottom = (sel.y + sel.h) / scale;
  const topEdge = sel.y / scale;
  const boundsRight = (bounds.x + bounds.w) / scale;
  const boundsBottom = (bounds.y + bounds.h) / scale;
  let left = right - toolbarW;
  let top = bottom + gap;
  let flipped = false;
  if (top + toolbarH > boundsBottom - 4) {
    top = topEdge - gap - toolbarH;
    flipped = true;
  }
  left = Math.min(Math.max(left, bounds.x / scale + 4), boundsRight - toolbarW - 4);
  top = Math.min(Math.max(top, bounds.y / scale + 4), boundsBottom - toolbarH - 4);
  return { left, top, flipped };
}

export function distanceToSegment(p: Pt, a: Pt, b: Pt): number {
  const dx = b.x - a.x;
  const dy = b.y - a.y;
  const lenSq = dx * dx + dy * dy;
  let t = lenSq === 0 ? 0 : ((p.x - a.x) * dx + (p.y - a.y) * dy) / lenSq;
  t = Math.min(Math.max(t, 0), 1);
  const px = a.x + t * dx;
  const py = a.y + t * dy;
  return Math.hypot(p.x - px, p.y - py);
}

export function distanceToPath(p: Pt, points: Pt[]): number {
  if (points.length === 0) return Infinity;
  if (points.length === 1) return Math.hypot(p.x - points[0].x, p.y - points[0].y);
  let best = Infinity;
  for (let i = 0; i < points.length - 1; i++) {
    best = Math.min(best, distanceToSegment(p, points[i], points[i + 1]));
  }
  return best;
}