import { useEffect, useRef } from "react";
import type { Pt, Rect } from "./geometry";
import { pixelColor } from "./canvas";

const VIEW = 120;
const ZOOM = 8;

interface Props {
  base: HTMLCanvasElement;
  cursor: Pt;
  scale: number;
  bounds: Rect;
}

/** 放大镜：像素级放大 + 十字线 + RGB/坐标，跟随鼠标并贴边翻转。 */
export default function Magnifier({ base, cursor, scale, bounds }: Props) {
  const canvasRef = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d")!;
    const sample = VIEW / ZOOM;
    ctx.imageSmoothingEnabled = false;
    ctx.clearRect(0, 0, VIEW, VIEW);
    ctx.drawImage(
      base,
      cursor.x - sample / 2,
      cursor.y - sample / 2,
      sample,
      sample,
      0,
      0,
      VIEW,
      VIEW,
    );
    ctx.strokeStyle = "#07c160";
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(VIEW / 2, 0);
    ctx.lineTo(VIEW / 2, VIEW);
    ctx.moveTo(0, VIEW / 2);
    ctx.lineTo(VIEW, VIEW / 2);
    ctx.stroke();
    ctx.strokeStyle = "rgba(255,255,255,0.8)";
    ctx.strokeRect(0.5, 0.5, VIEW - 1, VIEW - 1);
  }, [base, cursor]);

  const [r, g, b] = pixelColor(base, cursor);
  const hex = `#${[r, g, b].map((v) => v.toString(16).padStart(2, "0")).join("").toUpperCase()}`;

  const cssX = cursor.x / scale;
  const cssY = cursor.y / scale;
  const boxW = VIEW + 16;
  const boxH = VIEW + 52;
  const boundsRight = bounds.w / scale;
  const boundsBottom = bounds.h / scale;
  let left = cssX + 24;
  let top = cssY + 24;
  if (left + boxW > boundsRight - 4) left = cssX - 24 - boxW;
  if (top + boxH > boundsBottom - 4) top = cssY - 24 - boxH;

  return (
    <div className="magnifier" style={{ left, top }}>
      <canvas ref={canvasRef} width={VIEW} height={VIEW} />
      <div className="magnifier-info">
        <div>
          RGB({r},{g},{b}) {hex}
        </div>
        <div>
          ({Math.round(cursor.x)}, {Math.round(cursor.y)})
        </div>
      </div>
    </div>
  );
}