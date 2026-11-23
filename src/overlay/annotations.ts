//! 标注对象模型与绘制器。坐标为画布物理像素；线宽/字号以逻辑像素存储，绘制时乘 scale。

import { type Pt, type Rect, distanceToPath } from "./geometry";

export type Tool = "rect" | "ellipse" | "arrow" | "pen" | "mosaic" | "text";

export type Annotation =
  | { kind: "rect" | "ellipse"; from: Pt; to: Pt; color: string; width: number }
  | { kind: "arrow"; from: Pt; to: Pt; color: string; width: number }
  | { kind: "pen"; points: Pt[]; color: string; width: number }
  | { kind: "mosaic"; points: Pt[]; brushSize: number }
  | { kind: "text"; pos: Pt; text: string; color: string; fontSize: number };

export const COLORS = [
  "#f5222d",
  "#fa8c16",
  "#fadb14",
  "#52c41a",
  "#1890ff",
  "#722ed1",
  "#000000",
  "#ffffff",
];

export const LINE_WIDTHS = [2, 4, 6];
export const BRUSH_SIZES = [16, 28, 44];
export const FONT_SIZES = [14, 18, 24];

export function mosaicBlockSize(scale: number): number {
  return Math.max(8, Math.round(10 * scale));
}

function drawArrow(
  ctx: CanvasRenderingContext2D,
  from: Pt,
  to: Pt,
  color: string,
  width: number,
  scale: number,
) {
  const lw = width * scale;
  const headLen = Math.max(12, width * 5) * scale;
  const angle = Math.atan2(to.y - from.y, to.x - from.x);
  const baseX = to.x - headLen * 0.7 * Math.cos(angle);
  const baseY = to.y - headLen * 0.7 * Math.sin(angle);
  ctx.strokeStyle = color;
  ctx.fillStyle = color;
  ctx.lineWidth = lw;
  ctx.lineCap = "round";
  ctx.beginPath();
  ctx.moveTo(from.x, from.y);
  ctx.lineTo(baseX, baseY);
  ctx.stroke();
  const spread = Math.PI / 7;
  ctx.beginPath();
  ctx.moveTo(to.x, to.y);
  ctx.lineTo(
    to.x - headLen * Math.cos(angle - spread),
    to.y - headLen * Math.sin(angle - spread),
  );
  ctx.lineTo(
    to.x - headLen * Math.cos(angle + spread),
    to.y - headLen * Math.sin(angle + spread),
  );
  ctx.closePath();
  ctx.fill();
}

function drawMosaic(
  ctx: CanvasRenderingContext2D,
  points: Pt[],
  brushSize: number,
  scale: number,
  sourceCtx: CanvasRenderingContext2D,
) {
  if (points.length === 0) return;
  const block = mosaicBlockSize(scale);
  const radius = brushSize / 2;
  const srcW = sourceCtx.canvas.width;
  const srcH = sourceCtx.canvas.height;
  let minX = Infinity;
  let minY = Infinity;
  let maxX = -Infinity;
  let maxY = -Infinity;
  for (const p of points) {
    minX = Math.min(minX, p.x);
    minY = Math.min(minY, p.y);
    maxX = Math.max(maxX, p.x);
    maxY = Math.max(maxY, p.y);
  }
  minX = Math.max(0, Math.floor((minX - radius) / block) * block);
  minY = Math.max(0, Math.floor((minY - radius) / block) * block);
  maxX = Math.min(srcW, Math.ceil((maxX + radius) / block) * block);
  maxY = Math.min(srcH, Math.ceil((maxY + radius) / block) * block);
  if (maxX <= minX || maxY <= minY) return;
  const data = sourceCtx.getImageData(minX, minY, maxX - minX, maxY - minY).data;
  const regionW = maxX - minX;
  for (let by = minY; by < maxY; by += block) {
    for (let bx = minX; bx < maxX; bx += block) {
      const center: Pt = { x: bx + block / 2, y: by + block / 2 };
      if (distanceToPath(center, points) > radius) continue;
      const sx = Math.min(bx, srcW - 1) - minX;
      const sy = Math.min(by, srcH - 1) - minY;
      const idx = (sy * regionW + sx) * 4;
      ctx.fillStyle = `rgb(${data[idx]},${data[idx + 1]},${data[idx + 2]})`;
      ctx.fillRect(bx, by, Math.min(block, srcW - bx), Math.min(block, srcH - by));
    }
  }
}

export function drawAnnotation(
  ctx: CanvasRenderingContext2D,
  a: Annotation,
  scale: number,
  sourceCtx: CanvasRenderingContext2D | null,
) {
  ctx.save();
  switch (a.kind) {
    case "rect": {
      ctx.strokeStyle = a.color;
      ctx.lineWidth = a.width * scale;
      ctx.strokeRect(
        Math.min(a.from.x, a.to.x),
        Math.min(a.from.y, a.to.y),
        Math.abs(a.to.x - a.from.x),
        Math.abs(a.to.y - a.from.y),
      );
      break;
    }
    case "ellipse": {
      ctx.strokeStyle = a.color;
      ctx.lineWidth = a.width * scale;
      const cx = (a.from.x + a.to.x) / 2;
      const cy = (a.from.y + a.to.y) / 2;
      ctx.beginPath();
      ctx.ellipse(
        cx,
        cy,
        Math.abs(a.to.x - a.from.x) / 2,
        Math.abs(a.to.y - a.from.y) / 2,
        0,
        0,
        Math.PI * 2,
      );
      ctx.stroke();
      break;
    }
    case "arrow":
      drawArrow(ctx, a.from, a.to, a.color, a.width, scale);
      break;
    case "pen": {
      if (a.points.length === 0) break;
      ctx.strokeStyle = a.color;
      ctx.lineWidth = a.width * scale;
      ctx.lineCap = "round";
      ctx.lineJoin = "round";
      ctx.beginPath();
      ctx.moveTo(a.points[0].x, a.points[0].y);
      for (const p of a.points.slice(1)) ctx.lineTo(p.x, p.y);
      if (a.points.length === 1) ctx.lineTo(a.points[0].x + 0.1, a.points[0].y);
      ctx.stroke();
      break;
    }
    case "mosaic":
      if (sourceCtx) drawMosaic(ctx, a.points, a.brushSize, scale, sourceCtx);
      break;
    case "text": {
      ctx.fillStyle = a.color;
      ctx.font = `${a.fontSize}px "Microsoft YaHei", "Segoe UI", sans-serif`;
      ctx.textBaseline = "top";
      const lineHeight = a.fontSize * 1.3;
      a.text.split("\n").forEach((line, i) => {
        ctx.fillText(line, a.pos.x, a.pos.y + i * lineHeight);
      });
      break;
    }
  }
  ctx.restore();
}

/** 导出合成：裁剪选区源图 → 平移坐标并 clip → 依序绘制标注 → 返回选区尺寸画布。 */
export function composeExport(
  source: HTMLCanvasElement,
  sel: Rect,
  annotations: Annotation[],
  scale: number,
): HTMLCanvasElement {
  const out = document.createElement("canvas");
  out.width = Math.max(1, Math.round(sel.w));
  out.height = Math.max(1, Math.round(sel.h));
  const ctx = out.getContext("2d")!;
  ctx.drawImage(source, sel.x, sel.y, sel.w, sel.h, 0, 0, out.width, out.height);
  const sourceCtx = source.getContext("2d")!;
  ctx.save();
  ctx.beginPath();
  ctx.rect(0, 0, out.width, out.height);
  ctx.clip();
  ctx.translate(-sel.x, -sel.y);
  for (const a of annotations) drawAnnotation(ctx, a, scale, sourceCtx);
  ctx.restore();
  return out;
}