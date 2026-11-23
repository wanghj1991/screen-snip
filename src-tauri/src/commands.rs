//! Tauri command 汇总：前端与 Rust 能力层的唯一通道。

use crate::capture::{MonitorCapture, WindowRect};
use crate::clipboard;
use crate::config::{self, AppConfig, ConfigState};
use crate::overlays::{self, SessionState};
use crate::tray;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_dialog::DialogExt;

#[tauri::command]
pub fn get_capture(app: AppHandle, monitor_id: u32) -> Result<MonitorCapture, String> {
    let state = app.state::<SessionState>();
    let guard = state.0.lock().unwrap();
    let session = guard.session.as_ref().ok_or("截屏会话不存在")?;
    session
        .monitors
        .iter()
        .find(|m| m.id == monitor_id)
        .cloned()
        .ok_or_else(|| format!("显示器 {monitor_id} 不在会话中"))
}

/// 覆盖窗挂载时补偿查询：事件派发可能早于前端监听注册。
#[tauri::command]
pub fn pending_capture(app: AppHandle, monitor_id: u32) -> Option<MonitorCapture> {
    let state = app.state::<SessionState>();
    let guard = state.0.lock().unwrap();
    guard
        .session
        .as_ref()?
        .monitors
        .iter()
        .find(|m| m.id == monitor_id)
        .cloned()
}

#[tauri::command]
pub fn get_window_rects(app: AppHandle) -> Result<Vec<WindowRect>, String> {
    let state = app.state::<SessionState>();
    let guard = state.0.lock().unwrap();
    let session = guard.session.as_ref().ok_or("截屏会话不存在")?;
    Ok(session.windows.clone())
}

#[tauri::command]
pub fn copy_image(png_base64: String) -> Result<(), String> {
    clipboard::copy_png(&png_base64)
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