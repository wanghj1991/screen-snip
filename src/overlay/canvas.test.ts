import { describe, expect, it } from "vitest";
import { maskQuads } from "./canvas";

const bounds = { x: 0, y: 0, w: 100, h: 50 };

describe("maskQuads", () => {
  it("未选区时遮罩覆盖整个画布", () => {
    expect(maskQuads(bounds, null)).toEqual([bounds]);
  });

  it("选区等于画布时没有遮罩区域", () => {
    expect(maskQuads(bounds, bounds)).toEqual([]);
  });

  it("居中选区拆成上、下、左、右四块", () => {
    expect(maskQuads(bounds, { x: 20, y: 10, w: 30, h: 20 })).toEqual([
      { x: 0, y: 0, w: 100, h: 10 },
      { x: 0, y: 30, w: 100, h: 20 },
      { x: 0, y: 10, w: 20, h: 20 },
      { x: 50, y: 10, w: 50, h: 20 },
    ]);
  });

  it("选区越界时只保留可见部分", () => {
    expect(maskQuads(bounds, { x: -10, y: 10, w: 30, h: 10 })).toEqual([
      { x: 0, y: 0, w: 100, h: 10 },
      { x: 0, y: 20, w: 100, h: 30 },
      { x: 20, y: 10, w: 80, h: 10 },
    ]);
  });

  it("选区完全在画布外时整屏遮罩", () => {
    expect(maskQuads(bounds, { x: 200, y: 200, w: 10, h: 10 })).toEqual([bounds]);
  });

  it("遮罩面积等于画布面积减去可见选区面积", () => {
    const sel = { x: 12.5, y: 7.25, w: 30.5, h: 20.75 };
    const masked = maskQuads(bounds, sel).reduce((sum, q) => sum + q.w * q.h, 0);
    expect(masked).toBeCloseTo(bounds.w * bounds.h - sel.w * sel.h, 6);
  });
});
