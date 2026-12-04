//! Tauri command 汇总：前端与 Rust 能力层的唯一通道。

use crate::clipboard;
use crate::config::{self, AppConfig, ConfigState};
use crate::overlays::{self, CaptureStart};
use crate::tray;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_dialog::DialogExt;

/// 覆盖窗挂载时补偿查询：事件派发可能早于前端监听注册。
#[tauri::command]
pub fn pending_capture(app: AppHandle, monitor_id: u32) -> Option<CaptureStart> {
    overlays::capture_start_for(&app, monitor_id)
}

/// 覆盖窗前端完成事件监听注册后上报；冷启动派发前据此等待。
#[tauri::command]
pub fn overlay_mounted(app: AppHandle, monitor_id: u32) {
    overlays::overlay_mounted(&app, monitor_id);
}

/// 原始 RGBA 走二进制 IPC，尺寸放在请求头里，避免 JSON/base64 额外编码。
#[tauri::command]
pub fn copy_rgba(request: tauri::ipc::Request<'_>) -> Result<(), String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("复制图像需要二进制 RGBA 请求体".to_string());
    };
    let width = header_usize(request.headers(), "x-width")?;
    let height = header_usize(request.headers(), "x-height")?;
    clipboard::copy_rgba(bytes, width, height)
}

fn header_usize(headers: &tauri::http::HeaderMap, name: &str) -> Result<usize, String> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<usize>().ok())
        .ok_or_else(|| format!("缺少或非法的请求头 {name}"))
}

#[tauri::command]
pub fn save_image(png_base64: String, path: String) -> Result<(), String> {
    clipboard::save_png(&png_base64, &path)
}

#[tauri::command]
pub fn close_overlays(app: AppHandle) {
    overlays::close_overlays(&app);
}

#[tauri::command]
pub fn overlay_ready(app: AppHandle, monitor_id: u32) {
    overlays::overlay_ready(&app, monitor_id);
}

#[tauri::command]
pub fn get_config(app: AppHandle) -> AppConfig {
    let mut config = app.state::<ConfigState>().0.lock().unwrap().clone();
    config.save_dir = config::resolved_save_dir(&app, &config);
    config
}

#[tauri::command]
pub fn set_config(app: AppHandle, config: AppConfig) -> Result<(), String> {
    let state = app.state::<ConfigState>();
    let old = state.0.lock().unwrap().clone();

    if config.hotkey != old.hotkey {
        config::unregister_hotkey(&app, &old.hotkey);
        if let Err(e) = config::register_hotkey(&app, &config.hotkey) {
            let _ = config::register_hotkey(&app, &old.hotkey);
            let _ = app.emit("hotkey-failed", e.clone());
            return Err(e);
        }
    }

    if config.autostart != old.autostart {
        let result = if config.autostart {
            app.autolaunch().enable()
        } else {
            app.autolaunch().disable()
        };
        if let Err(e) = result {
            return Err(format!("开机自启设置失败: {e}"));
        }
    }

    let mut next = config;
    if next.save_dir.is_empty() {
        next.save_dir = config::resolved_save_dir(&app, &old);
    }
    config::save(&app, &next)?;
    *state.0.lock().unwrap() = next.clone();
    tray::sync_autostart_check(&app, next.autostart);
    Ok(())
}

#[tauri::command]
pub fn pick_save_dir(app: AppHandle) -> Option<String> {
    app.dialog()
        .file()
        .blocking_pick_folder()
        .map(|p| p.to_string())
}

#[tauri::command]
pub fn open_settings(app: AppHandle) {
    tray::open_settings(&app);
}

#[tauri::command]
pub fn frontend_log(msg: String) {
    tracing::info!(target: "frontend", "{msg}");
}

/// 工具栏"贴图"：裁剪当前会话选区为置顶悬浮窗，返回贴图 id。
/// 必须 async：同步命令在主线程执行，会与 run_on_main_thread 建窗互等死锁。
#[tauri::command(async)]
pub fn pin_selection(
    app: AppHandle,
    monitor_id: u32,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
) -> Result<u32, String> {
    crate::pins::pin_selection(&app, monitor_id, x, y, w, h)
}

/// 贴图窗口查询图像物理尺寸与来源屏缩放（缩放/复制用）。
#[tauri::command]
pub fn pin_info(app: AppHandle, id: u32) -> Option<crate::pins::PinInfo> {
    crate::pins::info(&app, id)
}
