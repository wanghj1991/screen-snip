//! 覆盖窗口生命周期：创建（先隐藏）、就绪后显示聚焦、会话关闭清理。

use crate::capture::{self, Session};
use std::sync::Mutex;
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder};

pub struct SessionState(pub Mutex<Option<Session>>);

pub fn overlay_label(monitor_id: u32) -> String {
    format!("overlay-{monitor_id}")
}

/// 热键/托盘/单实例入口：截屏 → 存会话 → 每屏建隐藏覆盖窗口。
/// Windows 上 WebView2 窗口必须在主线程创建，回调线程一律投递到主线程。
pub fn start_capture(app: &AppHandle) {
    let handle = app.clone();
    if let Err(e) = app.run_on_main_thread(move || start_capture_inner(&handle)) {
        tracing::error!("投递主线程失败: {e}");
    }
}

fn start_capture_inner(app: &AppHandle) {
    let state = app.state::<SessionState>();
    {
        let guard = state.0.lock().unwrap();
        if guard.is_some() {
            tracing::info!("已有截屏会话，忽略重复触发");
            return;
        }
    }

    let session = match capture::capture_all() {
        Ok(s) => s,
        Err(e) => {
            tracing::error!("截屏失败: {e}");
            notify_error(app, &format!("截屏失败：{e}"));
            return;
        }
    };
    tracing::info!(
        "截屏完成：{} 个显示器，{} 个窗口矩形",
        session.monitors.len(),
        session.windows.len()
    );

    // 先存会话再建窗：首窗 webview 可能在创建循环结束前就发起 get_capture
    *state.0.lock().unwrap() = Some(session.clone());

    let mut created = Vec::new();
    for m in &session.monitors {
        let label = overlay_label(m.id);
        let url = format!("index.html?monitor={}", m.id);
        let result = WebviewWindowBuilder::new(app, &label, WebviewUrl::App(url.into()))
            .decorations(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .resizable(false)
            .maximizable(false)
            .minimizable(false)
            .shadow(false)
            .visible(false)
            .build();
        match result {
            Ok(win) => {
                let _ = win.set_position(PhysicalPosition::new(m.x, m.y));
                let _ = win.set_size(PhysicalSize::new(m.width, m.height));
                created.push(label);
            }
            Err(e) => {
                tracing::error!("创建覆盖窗口 {label} 失败: {e}");
            }
        }
    }

    if created.is_empty() {
        let session = state.0.lock().unwrap().take();
        if let Some(session) = session {
            capture::cleanup_session(&session);
        }
        notify_error(app, "截屏失败：无法创建覆盖窗口");
        return;
    }
}

/// 前端首帧就绪：显示该窗口；全部就绪后聚焦鼠标所在屏。
pub fn overlay_ready(app: &AppHandle, monitor_id: u32) {
    let label = overlay_label(monitor_id);
    if let Some(win) = app.get_webview_window(&label) {
        let _ = win.show();
    }
    let state = app.state::<SessionState>();
    let guard = state.0.lock().unwrap();
    let Some(session) = guard.as_ref() else {
        return;
    };
    let all_ready = session.monitors.iter().all(|m| {
        app.get_webview_window(&overlay_label(m.id))
            .map(|w| w.is_visible().unwrap_or(false))
            .unwrap_or(false)
    });
    if !all_ready {
        return;
    }
    let target = app
        .cursor_position()
        .ok()
        .and_then(|pos| {
            session
                .monitors
                .iter()
                .find(|m| {
                    pos.x >= m.x as f64
                        && pos.x < (m.x as f64 + m.width as f64)
                        && pos.y >= m.y as f64
                        && pos.y < (m.y as f64 + m.height as f64)
                })
                .map(|m| overlay_label(m.id))
        })
        .unwrap_or_else(|| overlay_label(session.monitors[0].id));
    if let Some(win) = app.get_webview_window(&target) {
        let _ = win.set_focus();
    }
}

/// 关闭全部覆盖窗口并清理会话临时文件。
pub fn close_overlays(app: &AppHandle) {
    for win in app.webview_windows() {
        if win.0.starts_with("overlay-") {
            let _ = win.1.close();
        }
    }
    let state = app.state::<SessionState>();
    let session = state.0.lock().unwrap().take();
    if let Some(session) = session {
        capture::cleanup_session(&session);
    }
}

pub fn notify_error(app: &AppHandle, msg: &str) {
    use tauri_plugin_dialog::DialogExt;
    app.dialog()
        .message(msg)
        .title("Screen Snip")
        .kind(tauri_plugin_dialog::MessageDialogKind::Error)
        .show(|_| {});
}