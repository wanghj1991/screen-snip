/** 贴图缩放几何：全部使用物理像素，光标锚定缩放。 */

export interface Pt {
  x: number;
  y: number;
}

export interface Size {
  w: number;
  h: number;
}

export interface ZoomResult {
  scale: number;
  pos: Pt;
  size: Size;
}

export const MIN_SCALE = 0.1;
export const MAX_SCALE = 10;

export function clampScale(s: number): number {
  return Math.min(MAX_SCALE, Math.max(MIN_SCALE, s));
}

/**
 * 以光标为锚缩放：光标下的图像点保持屏幕位置不变。
 * pos=窗口物理位置，base=图像原始物理尺寸，cursor=光标在窗内的物理偏移。
 */
export function zoomAt(
  pos: Pt,
  base: Size,
  cursor: Pt,
  currentScale: number,
  ratio: number
): ZoomResult {
  const scale = clampScale(currentScale * ratio);
  const k = scale / currentScale;
  return {
    scale,
    pos: { x: pos.x + cursor.x * (1 - k), y: pos.y + cursor.y * (1 - k) },
    size: { w: base.w * scale, h: base.h * scale },
  };
}