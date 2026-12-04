import { useLayoutEffect, useRef, useState } from "react";
import { useOverlay } from "./store";
import { toolbarPosition } from "./geometry";
import {
  type Tool,
  COLORS,
  LINE_WIDTHS,
  BRUSH_SIZES,
  FONT_SIZES,
} from "./annotations";

interface Props {
  onSave: () => void;
  onConfirm: () => void;
  onCancel: () => void;
  onPin: () => void;
}

const STROKE = {
  fill: "none",
  stroke: "currentColor",
  strokeWidth: 2,
  strokeLinecap: "round" as const,
  strokeLinejoin: "round" as const,
};

function Icon({ tool }: { tool: Tool | "undo" | "save" | "pin" | "cancel" | "confirm" }) {
  switch (tool) {
    case "rect":
      return <svg viewBox="0 0 24 24" width="18" height="18"><rect x="4" y="6" width="16" height="12" {...STROKE} /></svg>;
    case "ellipse":
      return <svg viewBox="0 0 24 24" width="18" height="18"><ellipse cx="12" cy="12" rx="8" ry="6" {...STROKE} /></svg>;
    case "arrow":
      return <svg viewBox="0 0 24 24" width="18" height="18"><path d="M5 19 L17 7 M17 7 h-6 M17 7 v6" {...STROKE} /></svg>;
    case "pen":
      return <svg viewBox="0 0 24 24" width="18" height="18"><path d="M4 20 l1.5-4.5 L16 5 l3 3 L8.5 18.5 Z M14 7 l3 3" {...STROKE} /></svg>;
    case "mosaic":
      return (
        <svg viewBox="0 0 24 24" width="18" height="18">
          <rect x="4" y="4" width="7" height="7" fill="currentColor" opacity="0.9" />
          <rect x="13" y="4" width="7" height="7" fill="currentColor" opacity="0.4" />
          <rect x="4" y="13" width="7" height="7" fill="currentColor" opacity="0.4" />
          <rect x="13" y="13" width="7" height="7" fill="currentColor" opacity="0.9" />
        </svg>
      );
    case "text":
      return <svg viewBox="0 0 24 24" width="18" height="18"><path d="M5 6 h14 M12 6 v13 M9 19 h6" {...STROKE} /></svg>;
    case "undo":
      return <svg viewBox="0 0 24 24" width="18" height="18"><path d="M8 5 L3 10 L8 15 M3 10 h11 a6 6 0 0 1 0 12 h-4" {...STROKE} /></svg>;
    case "save":
      return <svg viewBox="0 0 24 24" width="18" height="18"><path d="M12 4 v10 M8 10 l4 4 4-4 M5 19 h14" {...STROKE} /></svg>;
    case "pin":
      return <svg viewBox="0 0 24 24" width="18" height="18"><path d="M9 4 h6 l-1 6 3 3 v2 H7 v-2 l3-3 Z M12 15 v5" {...STROKE} /></svg>;
    case "cancel":
      return <svg viewBox="0 0 24 24" width="18" height="18"><path d="M6 6 l12 12 M18 6 L6 18" {...STROKE} /></svg>;
    case "confirm":
      return <svg viewBox="0 0 24 24" width="18" height="18"><path d="M4 12.5 l5 5 L20 6.5" {...STROKE} /></svg>;
  }
}

const DRAW_TOOLS: { tool: Tool; label: string }[] = [
  { tool: "rect", label: "矩形" },
  { tool: "ellipse", label: "椭圆" },
  { tool: "arrow", label: "箭头" },
  { tool: "pen", label: "画笔" },
  { tool: "mosaic", label: "马赛克" },
  { tool: "text", label: "文字" },
];

const FONT_LABELS = ["小", "中", "大"];

export default function Toolbar({ onSave, onConfirm, onCancel, onPin }: Props) {
  const selection = useOverlay((s) => s.selection);
  const capture = useOverlay((s) => s.capture);
  const tool = useOverlay((s) => s.tool);
  const color = useOverlay((s) => s.color);
  const lineWidth = useOverlay((s) => s.lineWidth);
  const brushSize = useOverlay((s) => s.brushSize);
  const fontSize = useOverlay((s) => s.fontSize);
  const canUndo = useOverlay((s) => s.annotations.length > 0);
  const { setTool, setColor, setLineWidth, setBrushSize, setFontSize, undo } =
    useOverlay.getState();

  const rowRef = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ w: 420, h: 40 });

  useLayoutEffect(() => {
    const el = rowRef.current;
    if (el) setSize({ w: el.offsetWidth, h: el.offsetHeight });
  }, [tool, selection]);

  if (!selection || !capture) return null;
  const bounds = { x: 0, y: 0, w: capture.width, h: capture.height };
  const pos = toolbarPosition(selection, size.w, size.h, bounds, capture.scaleFactor);
  const showStyleRow = tool !== null;

  return (
    <div
      className="toolbar"
      style={{ left: pos.left, top: pos.top }}
      onPointerDown={(e) => e.stopPropagation()}
      onDoubleClick={(e) => e.stopPropagation()}
      onContextMenu={(e) => {
        e.preventDefault();
        e.stopPropagation();
      }}
    >
      {showStyleRow && (
        <div className="toolbar-style">
          {tool === "mosaic" ? (
            BRUSH_SIZES.map((s) => (
              <button
                key={s}
                className={`style-btn ${brushSize === s ? "active" : ""}`}
                title={`笔刷 ${s}`}
                onClick={() => setBrushSize(s)}
              >
                <span className="brush-dot" style={{ width: s / 3, height: s / 3 }} />
              </button>
            ))
          ) : tool === "text" ? (
            FONT_SIZES.map((s, i) => (
              <button
                key={s}
                className={`style-btn font-btn ${fontSize === s ? "active" : ""}`}
                onClick={() => setFontSize(s)}
              >
                {FONT_LABELS[i]}
              </button>
            ))
          ) : (
            <>
              {COLORS.map((c) => (
                <button
                  key={c}
                  className={`swatch ${color === c ? "active" : ""}`}
                  style={{ background: c }}
                  onClick={() => setColor(c)}
                />
              ))}
              <span className="style-sep" />
              {LINE_WIDTHS.map((w) => (
                <button
                  key={w}
                  className={`style-btn ${lineWidth === w ? "active" : ""}`}
                  onClick={() => setLineWidth(w)}
                >
                  <span className="width-dot" style={{ width: w + 2, height: w + 2 }} />
                </button>
              ))}
            </>
          )}
        </div>
      )}
      <div className="toolbar-row" ref={rowRef}>
        {DRAW_TOOLS.map(({ tool: t, label }) => (
          <button
            key={t}
            className={`tool-btn ${tool === t ? "active" : ""}`}
            title={label}
            onClick={() => setTool(tool === t ? null : t)}
          >
            <Icon tool={t} />
          </button>
        ))}
        <span className="tool-sep" />
        <button
          className="tool-btn"
          title="撤销 (Ctrl+Z)"
          disabled={!canUndo}
          onClick={undo}
        >
          <Icon tool="undo" />
        </button>
        <span className="tool-sep" />
        <button className="tool-btn" title="贴图（钉在屏幕上）" onClick={onPin}>
          <Icon tool="pin" />
        </button>
        <button className="tool-btn" title="保存" onClick={onSave}>
          <Icon tool="save" />
        </button>
        <button className="tool-btn danger" title="取消 (Esc)" onClick={onCancel}>
          <Icon tool="cancel" />
        </button>
        <button className="tool-btn confirm" title="完成 (Enter)" onClick={onConfirm}>
          <Icon tool="confirm" />
        </button>
      </div>
    </div>
  );
}