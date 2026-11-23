import { describe, expect, it } from "vitest";
import {
  type Rect,
  clampRect,
  distanceToPath,
  distanceToSegment,
  handlePoints,
  hitHandle,
  hitWindow,
  insideRect,
  intersectRect,
  moveRect,
  normalizeRect,
  resizeRect,
  toolbarPosition,
} from "./geometry";

const bounds: Rect = { x: 0, y: 0, w: 1000, h: 800 };
const sel: Rect = { x: 100, y: 100, w: 200, h: 150 };

describe("normalizeRect", () => {
  it("任意方向拖拽归一化为正矩形", () => {
    expect(normalizeRect({ x: 300, y: 250 }, { x: 100, y: 100 })).toEqual(sel);
  });
});

describe("hitHandle", () => {
  it("命中角点与边中点", () => {
    expect(hitHandle(sel, { x: 100, y: 100 }, 8)).toBe("nw");
    expect(hitHandle(sel, { x: 300, y: 250 }, 8)).toBe("se");
    expect(hitHandle(sel, { x: 200, y: 100 }, 8)).toBe("n");
    expect(hitHandle(sel, { x: 300, y: 175 }, 8)).toBe("e");
  });
  it("热区外不命中", () => {
    expect(hitHandle(sel, { x: 120, y: 120 }, 8)).toBeNull();
  });
  it("handlePoints 覆盖 8 个方位", () => {
    const pts = handlePoints(sel);
    expect(pts.sw).toEqual({ x: 100, y: 250 });
    expect(pts.ne).toEqual({ x: 300, y: 100 });
  });
});

describe("resizeRect", () => {
  it("se 手柄放大", () => {
    expect(resizeRect(sel, "se", { x: 400, y: 350 }, bounds)).toEqual({
      x: 100,
      y: 100,
      w: 300,
      h: 250,
    });
  });
  it("nw 手柄反向拖拽翻转后仍为正矩形", () => {
    const r = resizeRect(sel, "nw", { x: 400, y: 350 }, bounds);
    expect(r.w).toBeGreaterThan(0);
    expect(r.h).toBeGreaterThan(0);
    expect(r.x).toBe(300);
    expect(r.y).toBe(250);
  });
  it("拖出边界被 clamp", () => {
    const r = resizeRect(sel, "se", { x: 5000, y: 5000 }, bounds);
    expect(r.x + r.w).toBe(1000);
    expect(r.y + r.h).toBe(800);
  });
  it("压缩到极限保持最小尺寸 2", () => {
    const r = resizeRect(sel, "se", { x: 100, y: 100 }, bounds);
    expect(r.w).toBe(2);
    expect(r.h).toBe(2);
  });
  it("n 手柄只改上边", () => {
    const r = resizeRect(sel, "n", { x: 999, y: 50 }, bounds);
    expect(r).toEqual({ x: 100, y: 50, w: 200, h: 200 });
  });
});

describe("moveRect / clampRect", () => {
  it("整体移动", () => {
    expect(moveRect(sel, 10, -20, bounds)).toEqual({ x: 110, y: 80, w: 200, h: 150 });
  });
  it("移动越界被 clamp 且尺寸不变", () => {
    const r = moveRect(sel, -500, -500, bounds);
    expect(r).toEqual({ x: 0, y: 0, w: 200, h: 150 });
  });
  it("clampRect 右下角越界收缩", () => {
    const r = clampRect({ x: 900, y: 700, w: 300, h: 300 }, bounds);
    expect(r.x + r.w).toBe(1000);
    expect(r.y + r.h).toBe(800);
  });
});

describe("hitWindow", () => {
  // 顺序即 Z 序：第一个是顶层窗口
  const windows: Rect[] = [
    { x: 0, y: 0, w: 1000, h: 800 },
    { x: 100, y: 100, w: 400, h: 300 },
    { x: 150, y: 150, w: 100, h: 80 },
  ];
  it("命中顶层窗口而非最小窗口", () => {
    expect(hitWindow(windows, { x: 180, y: 180 })).toEqual(windows[0]);
    expect(hitWindow(windows.slice(1), { x: 180, y: 180 })).toEqual(windows[1]);
    expect(hitWindow(windows.slice(2), { x: 180, y: 180 })).toEqual(windows[2]);
  });
  it("落在窗口外返回 null", () => {
    expect(hitWindow(windows, { x: 1200, y: 900 })).toBeNull();
    expect(hitWindow([], { x: 1, y: 1 })).toBeNull();
  });
  it("边界点算包含", () => {
    expect(insideRect(windows[2], { x: 150, y: 150 })).toBe(true);
    expect(insideRect(windows[2], { x: 250, y: 230 })).toBe(true);
  });
});

describe("intersectRect", () => {
  it("裁剪屏幕外部分", () => {
    expect(intersectRect({ x: -50, y: 20, w: 100, h: 80 }, bounds)).toEqual({
      x: 0,
      y: 20,
      w: 50,
      h: 80,
    });
    expect(intersectRect({ x: 950, y: 760, w: 200, h: 100 }, bounds)).toEqual({
      x: 950,
      y: 760,
      w: 50,
      h: 40,
    });
  });
  it("完全不相交返回 null", () => {
    expect(intersectRect({ x: 1100, y: 0, w: 100, h: 100 }, bounds)).toBeNull();
    expect(intersectRect({ x: 0, y: 990, w: 100, h: 100 }, bounds)).toBeNull();
  });
});

describe("toolbarPosition", () => {
  it("默认在选区右下下方", () => {
    const pos = toolbarPosition(sel, 400, 40, bounds, 1);
    expect(pos.top).toBe(258);
    expect(pos.left).toBe(4);
    expect(pos.flipped).toBe(false);
  });
  it("贴底翻转至选区上方", () => {
    const bottomSel: Rect = { x: 100, y: 700, w: 200, h: 90 };
    const pos = toolbarPosition(bottomSel, 400, 40, bounds, 1);
    expect(pos.flipped).toBe(true);
    expect(pos.top).toBe(700 - 8 - 40);
  });
  it("水平方向 clamp 进屏幕", () => {
    const rightSel: Rect = { x: 810, y: 100, w: 190, h: 100 };
    const pos = toolbarPosition(rightSel, 400, 40, bounds, 1);
    expect(pos.left).toBe(1000 - 400 - 4);
  });
  it("高 DPI 下按逻辑像素定位", () => {
    const pos = toolbarPosition(sel, 400, 40, bounds, 2);
    expect(pos.top).toBe(125 + 8);
  });
});

describe("distanceToSegment / distanceToPath", () => {
  it("点在线段投影内取垂距", () => {
    expect(distanceToSegment({ x: 5, y: 5 }, { x: 0, y: 0 }, { x: 10, y: 0 })).toBe(5);
  });
  it("投影落在线段外取端点距", () => {
    expect(distanceToSegment({ x: -3, y: 4 }, { x: 0, y: 0 }, { x: 10, y: 0 })).toBe(5);
  });
  it("退化线段按点距", () => {
    expect(distanceToSegment({ x: 3, y: 4 }, { x: 0, y: 0 }, { x: 0, y: 0 })).toBe(5);
  });
  it("折线路径取各段最小距", () => {
    const path = [
      { x: 0, y: 0 },
      { x: 10, y: 0 },
      { x: 10, y: 10 },
    ];
    expect(distanceToPath({ x: 12, y: 5 }, path)).toBe(2);
    expect(distanceToPath({ x: 0, y: 0 }, [])).toBe(Infinity);
  });
});