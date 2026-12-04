import { invoke } from "@tauri-apps/api/core";

export interface MonitorCapture {
  id: number;
  x: number;
  y: number;
  width: number;
  height: number;
  scaleFactor: number;
  imageUrl: string;
}

export interface WindowRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** capture-start 事件与 pending_capture 共用负载：图片地址 + 窗口矩形一次下发。 */
export interface CaptureStart {
  capture: MonitorCapture;
  windows: WindowRect[];
}

export interface AppConfig {
  hotkey: string;
  autostart: boolean;
  saveDir: string;
}

export const pendingCapture = (monitorId: number) =>
  invoke<CaptureStart | null>("pending_capture", { monitorId });

/** 监听注册完成后上报挂载；Rust 侧在派发前等待全部覆盖窗挂载。 */
export const overlayMounted = (monitorId: number) =>
  invoke<void>("overlay_mounted", { monitorId });

/** 原始 RGBA 二进制直传，尺寸经请求头传递，避免 base64/JSON 开销。 */
export const copyRgba = (pixels: Uint8Array, width: number, height: number) =>
  invoke<void>("copy_rgba", pixels, {
    headers: { "x-width": String(width), "x-height": String(height) },
  });

export const saveImage = (pngBase64: string, path: string) =>
  invoke<void>("save_image", { pngBase64, path });

export const closeOverlays = () => invoke<void>("close_overlays");

export const overlayReady = (monitorId: number) =>
  invoke<void>("overlay_ready", { monitorId });

export const getConfig = () => invoke<AppConfig>("get_config");

export const setConfig = (config: AppConfig) =>
  invoke<void>("set_config", { config });

export const pickSaveDir = () => invoke<string | null>("pick_save_dir");

export const frontendLog = (msg: string) =>
  invoke<void>("frontend_log", { msg }).catch(() => {});

/** 贴图：裁剪当前会话选区（物理像素）为置顶悬浮窗，返回贴图 id。 */
export const pinSelection = (
  monitorId: number,
  x: number,
  y: number,
  w: number,
  h: number,
) => invoke<number>("pin_selection", { monitorId, x, y, w, h });

export interface PinInfo {
  width: number;
  height: number;
  scaleFactor: number;
}

export const pinInfo = (id: number) =>
  invoke<PinInfo | null>("pin_info", { id });