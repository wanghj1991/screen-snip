import { describe, expect, it, vi } from "vitest";
import { drawAnnotation, mosaicBlockSize } from "./annotations";

describe("mosaicBlockSize", () => {
  it("随 DPI 缩放且不低于 8", () => {
    expect(mosaicBlockSize(1)).toBe(10);
    expect(mosaicBlockSize(1.5)).toBe(15);
    expect(mosaicBlockSize(0.5)).toBe(8);
  });
});

describe("马赛克采样", () => {
  // 20×20 源图：左半红、右半蓝
  const srcW = 20;
  const srcH = 20;
  const data = new Uint8ClampedArray(srcW * srcH * 4);
  for (let y = 0; y < srcH; y++) {
    for (let x = 0; x < srcW; x++) {
      const idx = (y * srcW + x) * 4;
      const red = x < 10;
      data[idx] = red ? 255 : 0;
      data[idx + 1] = 0;
      data[idx + 2] = red ? 0 : 255;
      data[idx + 3] = 255;
    }
  }
  const sourceCtx = {
    canvas: { width: srcW, height: srcH },
    getImageData: () => ({ data }),
  } as unknown as CanvasRenderingContext2D;

  function mockCtx() {
    return {
      save: vi.fn(),
      restore: vi.fn(),
      fillRect: vi.fn(),
      fillStyle: "",
    } as unknown as CanvasRenderingContext2D & { fillRect: ReturnType<typeof vi.fn> };
  }

  it("笔刷中心所在块取块左上角源色", () => {
    const ctx = mockCtx();
    drawAnnotation(
      ctx,
      { kind: "mosaic", points: [{ x: 5, y: 5 }], brushSize: 12 },
      1,
      sourceCtx,
    );
    expect(ctx.fillRect).toHaveBeenCalledTimes(1);
    expect(ctx.fillRect).toHaveBeenCalledWith(0, 0, 10, 10);
  });

  it("跨红蓝边界的轨迹两种块色都出现", () => {
    const ctx = mockCtx();
    drawAnnotation(
      ctx,
      {
        kind: "mosaic",
        points: [
          { x: 5, y: 5 },
          { x: 15, y: 5 },
        ],
        brushSize: 12,
      },
      1,
      sourceCtx,
    );
    expect(ctx.fillRect).toHaveBeenCalledTimes(2);
    expect(ctx.fillRect).toHaveBeenCalledWith(0, 0, 10, 10);
    expect(ctx.fillRect).toHaveBeenCalledWith(10, 0, 10, 10);
  });

  it("无源图时不绘制", () => {
    const ctx = mockCtx();
    drawAnnotation(ctx, { kind: "mosaic", points: [{ x: 5, y: 5 }], brushSize: 12 }, 1, null);
    expect(ctx.fillRect).not.toHaveBeenCalled();
  });
});