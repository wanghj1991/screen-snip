import { useCallback, useEffect, useRef, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import {
  getCapture,
  pendingCapture,
  getWindowRects,
  copyImage,
  saveImage,
  closeOverlays,
  overlayReady,
  getConfig,
  frontendLog,
} from "../ipc";
import { useOverlay } from "./store";
import { render } from "./canvas";
import {
  type HandleId,
  type Pt,
  type Rect,
  hitHandle,
  hitWindow,
  insideRect,
  clampRect,
  normalizeRect,
  resizeRect,
  moveRect,
  intersectRect,
  MIN_SIZE,
} from "./geometry";
import { composeExport } from "./annotations";
import Magnifier from "./Magnifier";
import Toolbar from "./Toolbar";
import TextInput from "./TextInput";

type DragState =
  | { mode: "new"; start: Pt; moved: boolean }
  | { mode: "resize"; handle: HandleId; orig: Rect }
  | { mode: "move"; start: Pt; orig: Rect }
  | { mode: "draw"; start: Pt };

const HANDLE_CURSORS: Record<HandleId, string> = {
  nw: "nwse-resize",
  se: "nwse-resize",
  ne: "nesw-resize",
  sw: "nesw-resize",
  n: "ns-resize",
  s: "ns-resize",
  e: "ew-resize",
  w: "ew-resize",
};

function timestampName(): string {
  const d = new Date();
  const p = (n: number) => String(n).padStart(2, "0");
  return `Screenshot_${d.getFullYear()}${p(d.getMonth() + 1)}${p(d.getDate())}_${p(d.getHours())}${p(d.getMinutes())}${p(d.getSeconds())}.png`;
}

export default function OverlayApp({ monitorId }: { monitorId: number }) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const containerRef = useRef<HTMLDivElement>(null);
  const baseRef = useRef<HTMLCanvasElement | null>(null);
  const dragRef = useRef<DragState | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);

  const phase = useOverlay((s) => s.phase);
  const capture = useOverlay((s) => s.capture);
  const selection = useOverlay((s) => s.selection);
  const hoverWindow = useOverlay((s) => s.hoverWindow);
  const annotations = useOverlay((s) => s.annotations);
  const preview = useOverlay((s) => s.preview);
  const cursor = useOverlay((s) => s.cursor);
  const tool = useOverlay((s) => s.tool);
  const toast = useOverlay((s) => s.toast);

  const bounds: Rect | null = capture
    ? { x: 0, y: 0, w: capture.width, h: capture.height }
    : null;

  const renderFrame = useCallback(() => {
    const canvas = canvasRef.current;
    const base = baseRef.current;
    const s = useOverlay.getState();
    if (!canvas || !base || !s.capture) return;
    render(canvas.getContext("2d")!, {
      base,
      scale: s.capture.scaleFactor,
      bounds: { x: 0, y: 0, w: s.capture.width, h: s.capture.height },
      phase: s.phase,
      selection: s.selection,
      hoverWindow: s.hoverWindow,
      annotations: s.annotations,
      preview: s.preview,
    });
  }, []);

  /** 清空本地渲染资源与交互状态，窗口保持常驻复用。 */
  const resetLocal = useCallback(() => {
    baseRef.current = null;
    dragRef.current = null;
    const c = canvasRef.current;
    if (c) {
      c.width = 0;
      c.height = 0;
    }
    setLoadError(null);
    useOverlay.getState().reset();
  }, []);

  const runningRef = useRef(false);

  const runSession = useCallback(async () => {
    if (runningRef.current) return;
    runningRef.current = true;
    resetLocal();
    try {
      void frontendLog(`overlay ${monitorId} init start`);
      const cap = await getCapture(monitorId);
      const rects = await getWindowRects();
      void frontendLog(`overlay ${monitorId} capture ok ${cap.width}x${cap.height}@${cap.scaleFactor}`);
      const local = rects.map((r) => ({
        ...r,
        x: r.x - cap.x,
        y: r.y - cap.y,
      }));
      const boundsRect: Rect = { x: 0, y: 0, w: cap.width, h: cap.height };
      // 只保留与本屏相交的窗口，并裁掉屏幕外部分；顺序即 Z 序（顶层在前）
      const monitorWindows = local
        .map((r) => intersectRect(r, boundsRect))
        .filter((r): r is Rect => r !== null);
      const img = new Image();
      // 必须走 CORS 请求，否则 asset 图会污染画布，getImageData/toDataURL 全部抛 SecurityError
      img.crossOrigin = "anonymous";
      img.src = convertFileSrc(cap.imagePath);
      await img.decode();
      void frontendLog(`overlay ${monitorId} image decoded`);
      const base = document.createElement("canvas");
      base.width = cap.width;
      base.height = cap.height;
      base.getContext("2d")!.drawImage(img, 0, 0);
      baseRef.current = base;
      const canvas = canvasRef.current!;
      canvas.width = cap.width;
      canvas.height = cap.height;
      canvas.style.width = `${cap.width / cap.scaleFactor}px`;
      canvas.style.height = `${cap.height / cap.scaleFactor}px`;
      useOverlay.getState().init(cap, monitorWindows);
      renderFrame();
      void frontendLog(`overlay ${monitorId} first frame rendered`);
      await overlayReady(monitorId);
    } catch (e) {
      void frontendLog(`overlay ${monitorId} init ERROR: ${e}`);
      setLoadError(String(e));
      void overlayReady(monitorId);
    } finally {
      runningRef.current = false;
    }
  }, [monitorId, renderFrame, resetLocal]);

  useEffect(() => {
    let disposed = false;
    let unlisten: UnlistenFn | undefined;
    void listen<number>("capture-start", (event) => {
      // listen 是全局监听，每屏只处理自己的事件
      if (event.payload !== monitorId) return;
      void frontendLog(`overlay ${monitorId} capture-start 事件到达`);
      void runSession();
    }).then((fn) => {
      if (disposed) fn();
      else unlisten = fn;
    });
    // 冷启动补位：事件可能早于监听注册，挂载后补查一次
    void pendingCapture(monitorId).then((cap) => {
      if (cap && !disposed) void runSession();
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [monitorId, runSession]);

  useEffect(() => {
    renderFrame();
  }, [renderFrame, phase, selection, hoverWindow, annotations, preview, capture]);

  useEffect(() => {
    if (!toast) return;
    const timer = setTimeout(() => useOverlay.getState().setToast(null), 3000);
    return () => clearTimeout(timer);
  }, [toast]);

  /** 结束本次会话：清空本地状态并隐藏常驻覆盖窗。 */
  const finishSession = useCallback(async () => {
    resetLocal();
    await closeOverlays();
  }, [resetLocal]);

  const exportBase64 = useCallback((): string | null => {
    const s = useOverlay.getState();
    const base = baseRef.current;
    if (!s.selection || !base || !s.capture) return null;
    const out = composeExport(base, s.selection, s.annotations, s.capture.scaleFactor);
    return out.toDataURL("image/png").split(",")[1];
  }, []);

  const confirm = useCallback(async () => {
    const s = useOverlay.getState();
    if (s.phase !== "selected") return;
    const b64 = exportBase64();
    if (!b64) return;
    try {
      await copyImage(b64);
      await finishSession();
    } catch (e) {
      s.setToast(`复制失败：${e}`);
    }
  }, [exportBase64, finishSession]);

  const save = useCallback(async () => {
    const s = useOverlay.getState();
    if (s.phase !== "selected") return;
    const b64 = exportBase64();
    if (!b64) return;
    try {
      const cfg = await getConfig();
      const dir = cfg.saveDir.replace(/[\\/]+$/, "");
      const path = await saveDialog({
        defaultPath: dir ? `${dir}\\${timestampName()}` : timestampName(),
        filters: [{ name: "PNG 图片", extensions: ["png"] }],
      });
      if (!path) return;
      await saveImage(b64, path);
      await finishSession();
    } catch (e) {
      s.setToast(`保存失败：${e}`);
    }
  }, [exportBase64, finishSession]);

  const actionsRef = useRef({ confirm });
  actionsRef.current.confirm = confirm;

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const s = useOverlay.getState();
      if (e.key === "Escape") {
        if (s.textDraft) s.cancelText();
        else void finishSession();
      } else if (e.key === "Enter" && !s.textDraft) {
        void actionsRef.current.confirm();
      } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "z" && !s.textDraft) {
        e.preventDefault();
        s.undo();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [finishSession]);

  const toPhysical = (e: React.PointerEvent | React.MouseEvent): Pt => {
    const canvas = canvasRef.current!;
    const rect = canvas.getBoundingClientRect();
    const cap = useOverlay.getState().capture!;
    const fx = cap.width / rect.width;
    const fy = cap.height / rect.height;
    return { x: (e.clientX - rect.left) * fx, y: (e.clientY - rect.top) * fy };
  };

  const startPreview = (p: Pt) => {
    const s = useOverlay.getState();
    if (!s.tool) return;
    if (s.tool === "pen") {
      s.setPreview({ kind: "pen", points: [p], color: s.color, width: s.lineWidth });
    } else if (s.tool === "mosaic") {
      s.setPreview({ kind: "mosaic", points: [p], brushSize: s.brushSize });
    } else if (s.tool !== "text") {
      s.setPreview({ kind: s.tool, from: p, to: p, color: s.color, width: s.lineWidth });
    }
  };

  const onPointerDown = (e: React.PointerEvent) => {
    if (e.button !== 0) return;
    const s = useOverlay.getState();
    if (!s.capture || !bounds) return;
    const p = toPhysical(e);
    containerRef.current?.setPointerCapture(e.pointerId);
    if (s.textDraft) {
      s.commitText();
      return;
    }
    if (s.phase === "selecting") {
      dragRef.current = { mode: "new", start: p, moved: false };
      return;
    }
    const sel = s.selection!;
    const handle = hitHandle(sel, p, 8 * s.capture.scaleFactor);
    if (handle) {
      dragRef.current = { mode: "resize", handle, orig: sel };
      return;
    }
    if (insideRect(sel, p)) {
      if (s.tool === "text") {
        s.openText(p);
        return;
      }
      if (s.tool) {
        dragRef.current = { mode: "draw", start: p };
        startPreview(p);
        return;
      }
      dragRef.current = { mode: "move", start: p, orig: sel };
      return;
    }
    s.resetSelection();
    dragRef.current = { mode: "new", start: p, moved: false };
  };

  const onPointerMove = (e: React.PointerEvent) => {
    const s = useOverlay.getState();
    if (!s.capture || !bounds) return;
    const p = toPhysical(e);
    s.setCursor(p);
    const d = dragRef.current;
    if (!d) {
      if (s.phase === "selecting") s.setHoverWindow(hitWindow(s.windows, p));
      return;
    }
    if (d.mode === "new") {
      if (!d.moved && Math.hypot(p.x - d.start.x, p.y - d.start.y) >= 4) d.moved = true;
      if (d.moved) {
        s.setHoverWindow(null);
        s.setSelection(clampRect(normalizeRect(d.start, p), bounds));
      }
    } else if (d.mode === "resize") {
      s.setSelection(resizeRect(d.orig, d.handle, p, bounds));
    } else if (d.mode === "move") {
      s.setSelection(moveRect(d.orig, p.x - d.start.x, p.y - d.start.y, bounds));
    } else if (d.mode === "draw") {
      const pv = useOverlay.getState().preview;
      if (!pv) return;
      if (pv.kind === "pen" || pv.kind === "mosaic") {
        s.setPreview({ ...pv, points: [...pv.points, p] });
      } else if (pv.kind !== "text") {
        s.setPreview({ ...pv, to: p });
      }
    }
  };

  const onPointerUp = (e: React.PointerEvent) => {
    const d = dragRef.current;
    dragRef.current = null;
    if (!d) return;
    const s = useOverlay.getState();
    if (!bounds) return;
    const p = toPhysical(e);
    if (d.mode === "new") {
      if (!d.moved) {
        const win = hitWindow(s.windows, d.start);
        if (win) s.selectWindow(clampRect(win, bounds));
      } else {
        const r = normalizeRect(d.start, p);
        if (r.w >= MIN_SIZE && r.h >= MIN_SIZE) {
          useOverlay.setState({
            selection: clampRect(r, bounds),
            phase: "selected",
            hoverWindow: null,
          });
        } else {
          s.setSelection(null);
        }
      }
    } else if (d.mode === "draw") {
      const pv = s.preview;
      if (!pv) return;
      const valid =
        pv.kind === "pen" || pv.kind === "mosaic"
          ? pv.points.length > 0
          : pv.kind !== "text" &&
            Math.hypot(pv.to.x - pv.from.x, pv.to.y - pv.from.y) >= 2;
      if (valid) s.commitPreview();
      else s.setPreview(null);
    }
  };

  const onDoubleClick = (e: React.MouseEvent) => {
    const s = useOverlay.getState();
    if (
      s.phase === "selected" &&
      s.selection &&
      !s.tool &&
      !s.textDraft &&
      insideRect(s.selection, toPhysical(e))
    ) {
      void confirm();
    }
  };

  const onContextMenu = (e: React.MouseEvent) => {
    e.preventDefault();
    const s = useOverlay.getState();
    if (s.textDraft) s.cancelText();
    else void finishSession();
  };

  let cursorStyle = "crosshair";
  if (phase === "selected" && selection && capture && !tool) {
    const h = hitHandle(selection, cursor, 8 * capture.scaleFactor);
    if (h) cursorStyle = HANDLE_CURSORS[h];
    else if (insideRect(selection, cursor)) cursorStyle = "move";
  }

  if (loadError) {
    return (
      <div className="load-error">
        <div>截图加载失败：{loadError}</div>
        <button onClick={() => void finishSession()}>关闭 (Esc)</button>
      </div>
    );
  }

  return (
    <div
      ref={containerRef}
      className="overlay"
      style={{ cursor: cursorStyle }}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={onPointerUp}
      onDoubleClick={onDoubleClick}
      onContextMenu={onContextMenu}
      onDragStart={(e) => e.preventDefault()}
    >
      <canvas ref={canvasRef} className="overlay-canvas" />
      {phase === "loading" && <div className="loading-tip">正在加载截图…</div>}
      {phase === "selecting" && capture && baseRef.current && bounds && (
        <Magnifier
          base={baseRef.current}
          cursor={cursor}
          scale={capture.scaleFactor}
          bounds={bounds}
        />
      )}
      {phase === "selected" && (
        <Toolbar onSave={() => void save()} onConfirm={() => void confirm()} onCancel={() => void finishSession()} />
      )}
      <TextInput />
      {toast && <div className="toast">{toast}</div>}
    </div>
  );
}