import { useCallback, useEffect, useRef, useState } from "react";
import {
  getCurrentWindow,
  LogicalSize,
  PhysicalPosition,
} from "@tauri-apps/api/window";
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import {
  copyRgba,
  saveImage,
  getConfig,
  pinInfo,
  frontendLog,
} from "../ipc";
import { zoomAt } from "./pinGeometry";

function timestampName(): string {
  const d = new Date();
  const p = (n: number) => String(n).padStart(2, "0");
  return `Screenshot_${d.getFullYear()}${p(d.getMonth() + 1)}${p(d.getDate())}_${p(d.getHours())}${p(d.getMinutes())}${p(d.getSeconds())}.png`;
}

/** 贴图悬浮窗：拖动移动、滚轮光标锚定缩放、双击/Esc 关闭、右键复制/保存/关闭。 */
export default function PinApp({ id }: { id: number }) {
  const imgRef = useRef<HTMLImageElement>(null);
  const infoRef = useRef<{ w: number; h: number } | null>(null);
  const scaleRef = useRef(1);
  const zoomingRef = useRef(false);
  const dragPendingRef = useRef<{ x: number; y: number } | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
  const [failed, setFailed] = useState(false);
  const url = `http://snip.localhost/pin/${id}`;

  useEffect(() => {
    void pinInfo(id).then((info) => {
      if (info) infoRef.current = { w: info.width, h: info.height };
    });
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") void getCurrentWindow().close();
    };
    const onWheel = (e: WheelEvent) => {
      e.preventDefault();
      const base = infoRef.current;
      if (!base || zoomingRef.current) return;
      zoomingRef.current = true;
      void (async () => {
        try {
          const win = getCurrentWindow();
          const dpr = window.devicePixelRatio;
          const pos = await win.outerPosition();
          const ratio = e.deltaY < 0 ? 1.1 : 1 / 1.1;
          const r = zoomAt(
            pos,
            base,
            { x: e.clientX * dpr, y: e.clientY * dpr },
            scaleRef.current,
            ratio
          );
          scaleRef.current = r.scale;
          await win.setSize(new LogicalSize(r.size.w / dpr, r.size.h / dpr));
          await win.setPosition(
            new PhysicalPosition(Math.round(r.pos.x), Math.round(r.pos.y))
          );
          void frontendLog(`pin ${id} zoom scale=${r.scale.toFixed(2)}`);
        } finally {
          zoomingRef.current = false;
        }
      })();
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("wheel", onWheel, { passive: false });
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("wheel", onWheel);
    };
  }, [id]);

  const copy = useCallback(async () => {
    const img = imgRef.current;
    const base = infoRef.current;
    if (!img || !base) return;
    const canvas = document.createElement("canvas");
    canvas.width = base.w;
    canvas.height = base.h;
    const ctx = canvas.getContext("2d")!;
    ctx.drawImage(img, 0, 0, base.w, base.h);
    const { data } = ctx.getImageData(0, 0, base.w, base.h);
    await copyRgba(
      new Uint8Array(data.buffer, data.byteOffset, data.byteLength),
      base.w,
      base.h
    );
    void frontendLog(`pin ${id} copy ok ${base.w}x${base.h}`);
  }, [id]);

  const save = useCallback(async () => {
    const blob = await (await fetch(url)).blob();
    const b64 = await new Promise<string>((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () =>
        resolve(String(reader.result).split(",")[1] ?? "");
      reader.onerror = () => reject(reader.error);
      reader.readAsDataURL(blob);
    });
    const cfg = await getConfig();
    const dir = cfg.saveDir.replace(/[\\/]+$/, "");
    const path = await saveDialog({
      defaultPath: dir ? `${dir}\\${timestampName()}` : timestampName(),
      filters: [{ name: "PNG 图片", extensions: ["png"] }],
    });
    if (!path) return;
    await saveImage(b64, path);
    void frontendLog(`pin ${id} saved ${path}`);
  }, [id, url]);

  const close = useCallback(() => void getCurrentWindow().close(), []);

  return (
    <div
      className="pin-root"
      onPointerDown={(e) => {
        if (menu) {
          setMenu(null);
          return;
        }
        // 不能按下即 startDragging：OS 拖动循环会吞掉双击事件；移动超阈值才接管
        if (e.button === 0) dragPendingRef.current = { x: e.clientX, y: e.clientY };
      }}
      onPointerMove={(e) => {
        const p = dragPendingRef.current;
        if (p && Math.hypot(e.clientX - p.x, e.clientY - p.y) > 3) {
          dragPendingRef.current = null;
          void getCurrentWindow().startDragging();
        }
      }}
      onPointerUp={() => {
        dragPendingRef.current = null;
      }}
      onDoubleClick={close}
      onContextMenu={(e) => {
        e.preventDefault();
        setMenu({
          x: Math.min(e.clientX, window.innerWidth - 110),
          y: Math.min(e.clientY, window.innerHeight - 120),
        });
      }}
    >
      {failed ? (
        <div className="pin-failed">贴图已失效</div>
      ) : (
        <img
          ref={imgRef}
          src={url}
          crossOrigin="anonymous"
          draggable={false}
          alt=""
          onLoad={() => void getCurrentWindow().show()}
          onError={() => setFailed(true)}
        />
      )}
      {menu && (
        <div
          className="pin-menu"
          style={{ left: menu.x, top: menu.y }}
          onPointerDown={(e) => e.stopPropagation()}
          onDoubleClick={(e) => e.stopPropagation()}
        >
          <button onClick={() => { setMenu(null); void copy(); }}>复制</button>
          <button onClick={() => { setMenu(null); void save(); }}>保存</button>
          <button onClick={close}>关闭</button>
        </div>
      )}
    </div>
  );
}