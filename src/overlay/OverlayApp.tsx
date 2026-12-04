import { useCallback, useEffect, useRef, useState } from "react";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import {
  type CaptureStart,
  pendingCapture,
  overlayMounted,
  copyRgba,
  saveImage,
  closeOverlays,
  overlayReady,
  getConfig,
  frontendLog,
  pinSelection,
} from "../ipc";
import { useOverlay } from "./store";
import { renderOverlay } from "./canvas";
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
  const baseCanvasRef = useRef<HTMLCanvasElement>(null);
  const containerRef = useRef<HTMLDivElement>(null);
  const rafRef = useRef<number | null>(null);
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

  const drawFrame = useCallback(() => {
    const canvas = canvasRef.current;
    const base = baseCanvasRef.current;
    const s = useOverlay.getState();
    if (!canvas || !base || !s.capture) return;
    renderOverlay(canvas.getContext("2d")!, {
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

  /** pointermove 等高频状态变更合并到下一帧，最多重绘一次。 */
  const renderFrame = useCallback(() => {
    if (rafRef.current !== null) return;
    rafRef.current = requestAnimationFrame(() => {
      rafRef.current = null;
      drawFrame();
    });
  }, [drawFrame]);

  /** 清空本地渲染资源与交互状态，窗口保持常驻复用。 */
  const resetLocal = useCallback(() => {
    if (rafRef.current !== null) {
      cancelAnimationFrame(rafRef.current);
      rafRef.current = null;
    }
    dragRef.current = null;
    for (const c of [canvasRef.current, baseCanvasRef.current]) {
      if (c) {
        c.width = 0;
        c.height = 0;
      }
    }
    setLoadError(null);
    useOverlay.getState().reset();
  }, []);

  const runningRef = useRef(false);

  const runSession = useCallback(async (start: CaptureStart) => {
    if (runningRef.current) return;
    runningRef.current = true;
    resetLocal();
    try {
      void frontendLog(`overlay ${monitorId} init start`);
      const cap = start.capture;
      const rects = start.windows;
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
      // PNG 直取：WebView2 投递大 body 仅 ~70-150MB/s，压缩载荷比原始 RGBA 快数倍；
      // fetch 走 CORS，画布不被污染，复制时 getImageData 可用
      const resp = await fetch(cap.imageUrl);
      if (!resp.ok) throw new Error(`截图加载失败: HTTP ${resp.status}`);
      const bitmap = await createImageBitmap(await resp.blob());
      if (bitmap.width !== cap.width || bitmap.height !== cap.height) {
        throw new Error(`图像尺寸不符: ${bitmap.width}x${bitmap.height}`);
      }
      void frontendLog(`overlay ${monitorId} image fetched`);
      const base = baseCanvasRef.current!;
      const canvas = canvasRef.current!;
      for (const c of [base, canvas]) {
        c.width = cap.width;
        c.height = cap.height;
        c.style.width = `${cap.width / cap.scaleFactor}px`;
        c.style.height = `${cap.height / cap.scaleFactor}px`;
      }
      // 底图只画一次，后续动态层重绘不再触碰这张 canvas
      base.getContext("2d")!.drawImage(bitmap, 0, 0);
      bitmap.close();
      useOverlay.getState().init(cap, monitorWindows);
      // 首帧同步绘制，避免 rAF 延迟让 overlayReady 先显示空白遮罩
      drawFrame();
      void frontendLog(`overlay ${monitorId} first frame rendered`);
      await overlayReady(monitorId);
    } catch (e) {
      void frontendLog(`overlay ${monitorId} init ERROR: ${e}`);
      setLoadError(String(e));
      void overlayReady(monitorId);
    } finally {
      runningRef.current = false;
    }
  }, [monitorId, drawFrame, resetLocal]);

  useEffect(() => {
    let disposed = false;
    let unlisten: UnlistenFn | undefined;
    void listen<CaptureStart>("capture-start", (event) => {
      // listen 是全局监听，每屏只处理自己的事件
      if (event.payload.capture.id !== monitorId) return;
      void frontendLog(`overlay ${monitorId} capture-start 事件到达`);
      void runSession(event.payload);
    }).then((fn) => {
      if (disposed) {
        fn();
        return;
      }
      unlisten = fn;
      // 预热 2d 上下文与 GPU 上传路径：首帧 drawImage 的冷启动开销移出热键路径
      for (const c of [baseCanvasRef.current, canvasRef.current]) {
        if (!c) continue;
        c.width = Math.round(window.innerWidth * window.devicePixelRatio);
        c.height = Math.round(window.innerHeight * window.devicePixelRatio);
        c.getContext("2d")?.fillRect(0, 0, 1, 1);
      }
      // 监听就绪后再上报挂载：Rust 据此等待，避免冷启动派发早于监听注册
      void overlayMounted(monitorId).catch((e) =>
        void frontendLog(`overlay ${monitorId} mounted 上报失败: ${e}`),
      );
    });
    // 冷启动补位：事件可能早于监听注册，挂载后补查一次
    void pendingCapture(monitorId).then((start) => {
      if (start && !disposed) void runSession(start);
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

  const exportCanvas = useCallback((): HTMLCanvasElement | null => {
    const s = useOverlay.getState();
    const base = baseCanvasRef.current;
    if (!s.selection || !base || !s.capture) return null;
    return composeExport(base, s.selection, s.annotations, s.capture.scaleFactor);
  }, []);

  const exportBase64 = useCallback((): string | null => {
    const out = exportCanvas();
    return out ? out.toDataURL("image/png").split(",")[1] : null;
  }, [exportCanvas]);

  const confirm = useCallback(async () => {
    const s = useOverlay.getState();
    if (s.phase !== "selected") return;
    const out = exportCanvas();
    if (!out) return;
    const started = performance.now();
    try {
      const { data } = out.getContext("2d")!.getImageData(0, 0, out.width, out.height);
      await copyRgba(
        new Uint8Array(data.buffer, data.byteOffset, data.byteLength),
        out.width,
        out.height,
      );
      void frontendLog(
        `overlay ${monitorId} copy ok ${out.width}x${out.height} ${Math.round(performance.now() - started)}ms`,
      );
      await finishSession();
    } catch (e) {
      s.setToast(`复制失败：${e}`);
    }
  }, [exportCanvas, finishSession, monitorId]);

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

  /** 贴图：钉住原始选区（不含标注），成功后结束截屏会话。 */
  const pin = useCallback(async () => {
    const s = useOverlay.getState();
    if (s.phase !== "selected" || !s.selection) return;
    const r = s.selection;
    void frontendLog(`overlay ${monitorId} pin click sel=${Math.round(r.x)},${Math.round(r.y)},${Math.round(r.w)},${Math.round(r.h)}`);
    try {
      const id = await pinSelection(
        monitorId,
        Math.round(r.x),
        Math.round(r.y),
        Math.round(r.w),
        Math.round(r.h),
      );
      void frontendLog(`overlay ${monitorId} pin ok id=${id}`);
      await finishSession();
    } catch (e) {
      void frontendLog(`overlay ${monitorId} pin ERROR: ${e}`);
      s.setToast(`贴图失败：${e}`);
    }
  }, [monitorId, finishSession]);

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
      <canvas ref={baseCanvasRef} className="overlay-canvas overlay-base" />
      <canvas ref={canvasRef} className="overlay-canvas overlay-dynamic" />
      {phase === "loading" && <div className="loading-tip">正在加载截图…</div>}
      {phase === "selecting" && capture && baseCanvasRef.current && bounds && (
        <Magnifier
          base={baseCanvasRef.current}
          cursor={cursor}
          scale={capture.scaleFactor}
          bounds={bounds}
        />
      )}
      {phase === "selected" && (
        <Toolbar onSave={() => void save()} onConfirm={() => void confirm()} onCancel={() => void finishSession()} onPin={() => void pin()} />
      )}
      <TextInput />
      {toast && <div className="toast">{toast}</div>}
    </div>
  );
}