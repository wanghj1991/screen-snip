import { describe, expect, it } from "vitest";
import { clampScale, zoomAt, MIN_SCALE, MAX_SCALE } from "./pinGeometry";

describe("clampScale", () => {
  it("钳制到上下限", () => {
    expect(clampScale(0.01)).toBe(MIN_SCALE);
    expect(clampScale(100)).toBe(MAX_SCALE);
    expect(clampScale(1.5)).toBe(1.5);
  });
});

describe("zoomAt", () => {
  const base = { w: 400, h: 200 };

  it("单位比率不改变位置与尺寸", () => {
    const r = zoomAt({ x: 100, y: 50 }, base, { x: 30, y: 20 }, 1, 1);
    expect(r.scale).toBe(1);
    expect(r.pos).toEqual({ x: 100, y: 50 });
    expect(r.size).toEqual({ w: 400, h: 200 });
  });

  it("光标锚定：光标下的屏幕点缩放前后不变", () => {
    const pos = { x: 100, y: 50 };
    const cursor = { x: 80, y: 40 };
    const r = zoomAt(pos, base, cursor, 1, 2);
    expect(r.scale).toBe(2);
    expect(r.size).toEqual({ w: 800, h: 400 });
    // 缩放前光标屏幕点 = pos + cursor；缩放后 = newPos + cursor * k
    expect(r.pos.x + cursor.x * 2).toBe(pos.x + cursor.x);
    expect(r.pos.y + cursor.y * 2).toBe(pos.y + cursor.y);
  });

  it("缩小时窗口向光标收拢", () => {
    const r = zoomAt({ x: 0, y: 0 }, base, { x: 200, y: 100 }, 1, 0.5);
    expect(r.scale).toBe(0.5);
    expect(r.pos).toEqual({ x: 100, y: 50 });
    expect(r.size).toEqual({ w: 200, h: 100 });
  });

  it("连续缩放基于当前 scale 复合", () => {
    const first = zoomAt({ x: 0, y: 0 }, base, { x: 0, y: 0 }, 1, 1.1);
    const second = zoomAt(first.pos, base, { x: 0, y: 0 }, first.scale, 1.1);
    expect(second.scale).toBeCloseTo(1.21);
    expect(second.size.w).toBeCloseTo(484);
  });

  it("触达上限后位置不再移动", () => {
    const r = zoomAt({ x: 10, y: 10 }, base, { x: 50, y: 50 }, MAX_SCALE, 2);
    expect(r.scale).toBe(MAX_SCALE);
    expect(r.pos).toEqual({ x: 10, y: 10 });
  });

  it("触达下限后尺寸保持最小", () => {
    const r = zoomAt({ x: 10, y: 10 }, base, { x: 50, y: 50 }, MIN_SCALE, 0.5);
    expect(r.scale).toBe(MIN_SCALE);
    expect(r.size).toEqual({ w: 40, h: 20 });
  });
});