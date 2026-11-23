import { invoke } from "@tauri-apps/api/core";

export interface MonitorCapture {
  id: number;
  x: number;
  y: number;
  width: number;
  height: number;
  scaleFactor: number;
  imagePath: string;
}

export interface WindowRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface AppConfig {
  hotkey: string;
  autostart: boolean;
  saveDir: string;
}

export const getCapture = (monitorId: number) =>
  invoke<MonitorCapture>("get_capture", { monitorId });

export const pendingCapture = (monitorId: number) =>
  invoke<MonitorCapture | null>("pending_capture", { monitorId });

export const getWindowRects = () => invoke<WindowRect[]>("get_window_rects");

export const copyImage = (pngBase64: string) =>
  invoke<void>("copy_image", { pngBase64 });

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