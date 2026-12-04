//! 动态层渲染器：遮罩 + 窗口高亮 + 选区 + 标注 + 尺寸标签。
//! 底图由独立 canvas 只画一次，这里每帧只清空并重画动态内容。

import { type Annotation, drawAnnotation } from "./annotations";
import { type Pt, type Rect, handlePoints, HANDLE_IDS } from "./geometry";

export const SELECT_COLOR = "#07c160";

export interface RenderState {
  base: HTMLCanvasElement;
  scale: number;
  bounds: Rect;
  phase: "loading" | "selecting" | "selected";
  selection: Rect | null;
  hoverWindow: Rect | null;
  annotations: Annotation[];
  preview: Annotation | null;
}

/**
 * 遮罩区域拆成选区外最多四个矩形。
 * 相比整屏 evenodd 路径填充，fillRect 走更直接的合成路径，每帧成本更低。
 */
export function maskQuads(bounds: Rect, sel: Rect | null): Rect[] {
  if (!sel) return [bounds];
  const left = Math.max(bounds.x, Math.min(sel.x, bounds.x + bounds.w));
  const top = Math.max(bounds.y, Math.min(sel.y, bounds.y + bounds.h));
  const right = Math.max(bounds.x, Math.min(sel.x + sel.w, bounds.x + bounds.w));
  const bottom = Math.max(bounds.y, Math.min(sel.y + sel.h, bounds.y + bounds.h));
  if (right <= left || bottom <= top) return [bounds];

  const boundsRight = bounds.x + bounds.w;
  const boundsBottom = bounds.y + bounds.h;
  const quads: Rect[] = [];
  if (top > bounds.y) {
    quads.push({ x: bounds.x, y: bounds.y, w: bounds.w, h: top - bounds.y });
  }
  if (bottom < boundsBottom) {
    quads.push({ x: bounds.x, y: bottom, w: bounds.w, h: boundsBottom - bottom });
  }
  if (left > bounds.x) {
    quads.push({ x: bounds.x, y: top, w: left - bounds.x, h: bottom - top });
  }
  if (right < boundsRight) {
    quads.push({ x: right, y: top, w: boundsRight - right, h: bottom - top });
  }
  return quads;
}

export function renderOverlay(ctx: CanvasRenderingContext2D, s: RenderState) {
  const { base, scale, bounds } = s;
  ctx.clearRect(bounds.x, bounds.y, bounds.w, bounds.h);

  ctx.fillStyle = "rgba(0,0,0,0.5)";
  for (const q of maskQuads(bounds, s.selection)) {
    ctx.fillRect(q.x, q.y, q.w, q.h);
  }

  if (s.phase === "selecting" && s.hoverWindow && !s.selection) {
    const r = s.hoverWindow;
    ctx.strokeStyle = SELECT_COLOR;
    ctx.lineWidth = 2 * scale;
    ctx.strokeRect(r.x, r.y, r.w, r.h);
  }

  const sourceCtx = base.getContext("2d");
  for (const a of s.annotations) drawAnnotation(ctx, a, scale, sourceCtx);
  if (s.preview) drawAnnotation(ctx, s.preview, scale, sourceCtx);

  if (s.selection) {
    drawSelection(ctx, s.selection, scale);
    drawSizeLabel(ctx, s.selection, scale, bounds);
  }
}

function drawSelection(ctx: CanvasRenderingContext2D, r: Rect, scale: number) {
  ctx.strokeStyle = SELECT_COLOR;
  ctx.lineWidth = 1.5 * scale;
  ctx.strokeRect(r.x, r.y, r.w, r.h);
  const pts = handlePoints(r);
  const size = 6 * scale;
  for (const id of HANDLE_IDS) {
    const p = pts[id];
    ctx.fillStyle = "#ffffff";
    ctx.fillRect(p.x - size / 2, p.y - size / 2, size, size);
    ctx.strokeStyle = SELECT_COLOR;
    ctx.lineWidth = 1 * scale;
    ctx.strokeRect(p.x - size / 2, p.y - size / 2, size, size);
  }
}

function drawSizeLabel(
  ctx: CanvasRenderingContext2D,
  r: Rect,
  scale: number,
  bounds: Rect,
) {
  const text = `${Math.round(r.w)} × ${Math.round(r.h)}`;
  const fontPx = 12 * scale;
  ctx.font = `${fontPx}px "Segoe UI", "Microsoft YaHei", sans-serif`;
  const metrics = ctx.measureText(text);
  const padX = 6 * scale;
  const boxW = metrics.width + padX * 2;
  const boxH = fontPx + 8 * scale;
  let x = r.x;
  let y = r.y - boxH - 4 * scale;
  if (y < 0) y = r.y + 4 * scale;
  x = Math.min(Math.max(x, 0), bounds.w - boxW);
  ctx.fillStyle = "rgba(0,0,0,0.65)";
  ctx.beginPath();
  ctx.roundRect(x, y, boxW, boxH, 3 * scale);
  ctx.fill();
  ctx.fillStyle = "#ffffff";
  ctx.textBaseline = "middle";
  ctx.fillText(text, x + padX, y + boxH / 2);
}

/** 放大镜采样：读取物理像素颜色。 */
export function pixelColor(base: HTMLCanvasElement, p: Pt): [number, number, number] {
  const ctx = base.getContext("2d")!;
  const x = Math.min(Math.max(Math.floor(p.x), 0), base.width - 1);
  const y = Math.min(Math.max(Math.floor(p.y), 0), base.height - 1);
  try {
    const d = ctx.getImageData(x, y, 1, 1).data;
    return [d[0], d[1], d[2]];
  } catch (e) {
    // 画布被跨域污染时读取会抛错，这里在读像素处兜底，避免渲染期异常连累整棵 UI
    console.warn("pixelColor 读取失败", e);
    return [0, 0, 0];
  }
}