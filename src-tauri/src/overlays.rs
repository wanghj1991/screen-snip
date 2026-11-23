//! 覆盖窗口生命周期：启动预建常驻隐藏窗口 → 热键后台截屏 → 全部前端就绪后统一显示。
//! 常驻窗口把 WebView2 初始化移出热键路径；统一显示保证多屏同时出现、无逐屏闪烁。

use crate::capture::{self, MonitorCapture, MonitorInfo, Session};
use std::collections::HashSet;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder,
};

pub struct SessionState(pub Mutex<OverlayState>);

#[derive(Default)]
pub struct OverlayState {
    pub session: Option<Session>,
    ready: HashSet<u32>,
    capturing: bool,
    shown: bool,
}

impl OverlayState {
    fn busy(&self) -> bool {
        self.session.is_some() || self.capturing
    }
}

pub fn overlay_label(monitor_id: u32) -> String {
    format!("overlay-{monitor_id}")
}

/// 启动后预建隐藏覆盖窗：把 WebView2 初始化成本移出热键路径。
pub fn preload(app: &AppHandle) {
    match capture::list_monitors() {
        Ok(monitors) => {
            let geometry = geometry_of(&monitors);
            match ensure_windows(app, &geometry) {
                Ok(()) => tracing::info!("覆盖窗口预热完成：{} 个显示器", monitors.len()),
                Err(e) => tracing::warn!("覆盖窗口预热失败: {e}"),
            }
        }
        Err(e) => tracing::warn!("覆盖窗口预热失败: {e}"),
    }
}

/// 热键/托盘/单实例入口：后台截屏 → 主线程建窗/派发 → 前端渲染 → 全部就绪后统一显示。
pub fn start_capture(app: &AppHandle) {
    tracing::info!("收到截屏触发");
    {
        let state = app.state::<SessionState>();
        let mut guard = state.0.lock().unwrap();
        if guard.busy() {
            tracing::info!("已有截屏会话，忽略重复触发");
            return;
        }
        guard.capturing = true;
    }
    let handle = app.clone();
    std::thread::spawn(move || {
        let started = Instant::now();
        let result = capture::capture_all();
        tracing::info!("后台截屏总耗时 {}ms", started.elapsed().as_millis());
        let outer = handle.clone();
        let _ = handle.run_on_main_thread(move || {
            outer.state::<SessionState>().0.lock().unwrap().capturing = false;
            match result {
                Ok(session) => deliver(&outer, session),
                Err(e) => {
                    tracing::error!("截屏失败: {e}");
                    notify_error(&outer, &format!("截屏失败：{e}"));
                }
            }
        });
    });
}

/// 主线程：校准窗口几何 → 登记会话 → 通知各覆盖窗开始渲染。
fn deliver(app: &AppHandle, session: Session) {
    if let Err(e) = ensure_windows(app, &geometry_of_captures(&session.monitors)) {
        tracing::error!("覆盖窗口准备失败: {e}");
        notify_error(app, &format!("截屏失败：{e}"));
        capture::cleanup_session(&session);
        return;
    }
    let monitor_ids: Vec<u32> = session.monitors.iter().map(|m| m.id).collect();
    {
        let state = app.state::<SessionState>();
        let mut guard = state.0.lock().unwrap();
        guard.ready.clear();
        guard.shown = false;
        guard.session = Some(session.clone());
    }
    tracing::info!(
        "截屏完成：{} 个显示器，{} 个窗口矩形",
        session.monitors.len(),
        session.windows.len()
    );
    for id in &monitor_ids {
        if app
            .emit_to(overlay_label(*id), "capture-start", *id)
            .is_err()
        {
            tracing::warn!("派发截屏事件到显示器 {id} 失败");
        }
    }
    arm_ready_timeout(app, monitor_ids);
}

/// 前端异常时兜底：超时后强制显示已存在的窗口，避免会话卡死。
fn arm_ready_timeout(app: &AppHandle, monitor_ids: Vec<u32>) {
    let handle = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(3));
        let outer = handle.clone();
        let _ = handle.run_on_main_thread(move || {
            let state = outer.state::<SessionState>();
            let current: Vec<u32> = {
                let guard = state.0.lock().unwrap();
                match guard.session.as_ref() {
                    Some(session) => session.monitors.iter().map(|m| m.id).collect(),
                    None => return,
                }
            };
            if current != monitor_ids {
                return;
            }
            let pending: Vec<u32> = {
                let mut guard = state.0.lock().unwrap();
                if guard.shown {
                    return;
                }
                let pending: Vec<u32> = current
                    .iter()
                    .copied()
                    .filter(|id| !guard.ready.contains(id))
                    .collect();
                if pending.is_empty() {
                    return;
                }
                guard.ready.clear();
                pending
            };
            tracing::warn!("覆盖窗口就绪超时（{pending:?}），强制显示");
            let monitors = {
                let mut guard = state.0.lock().unwrap();
                guard.shown = true;
                guard
                    .session
                    .as_ref()
                    .map(|s| s.monitors.clone())
                    .unwrap_or_default()
            };
            show_all(&outer, &monitors);
        });
    });
}

/// 前端首帧就绪：全部就绪后统一显示（保证多屏同时出现）并聚焦鼠标所在屏。
pub fn overlay_ready(app: &AppHandle, monitor_id: u32) {
    let started = Instant::now();
    let state = app.state::<SessionState>();
    let ids: Vec<u32> = {
        let guard = state.0.lock().unwrap();
        match guard.session.as_ref() {
            Some(session) => session.monitors.iter().map(|m| m.id).collect(),
            None => return,
        }
    };
    let all_ready = {
        let mut guard = state.0.lock().unwrap();
        guard.ready.insert(monitor_id);
        let all = ids.iter().all(|id| guard.ready.contains(id));
        if all {
            guard.ready.clear();
            guard.shown = true;
        }
        all
    };
    if !all_ready {
        return;
    }
    let monitors = {
        let guard = state.0.lock().unwrap();
        guard
            .session
            .as_ref()
            .map(|s| s.monitors.clone())
            .unwrap_or_default()
    };
    tracing::info!("全部覆盖窗就绪 {}ms，统一显示", started.elapsed().as_millis());
    show_all(app, &monitors);
}

fn show_all(app: &AppHandle, monitors: &[MonitorCapture]) {
    for m in monitors {
        if let Some(win) = app.get_webview_window(&overlay_label(m.id)) {
            let _ = win.show();
        }
    }
    if let Some(win) = app.get_webview_window(&overlay_label(cursor_monitor(app, monitors))) {
        let _ = win.set_focus();
    }
}

fn cursor_monitor(app: &AppHandle, monitors: &[MonitorCapture]) -> u32 {
    app.cursor_position()
        .ok()
        .and_then(|pos| {
            monitors
                .iter()
                .find(|m| {
                    pos.x >= m.x as f64
                        && pos.x < (m.x as f64 + m.width as f64)
                        && pos.y >= m.y as f64
                        && pos.y < (m.y as f64 + m.height as f64)
                })
                .map(|m| m.id)
        })
        .unwrap_or(monitors[0].id)
}

fn geometry_of(monitors: &[MonitorInfo]) -> Vec<(u32, i32, i32, u32, u32)> {
    monitors
        .iter()
        .map(|m| (m.id, m.x, m.y, m.width, m.height))
        .collect()
}

fn geometry_of_captures(monitors: &[MonitorCapture]) -> Vec<(u32, i32, i32, u32, u32)> {
    monitors
        .iter()
        .map(|m| (m.id, m.x, m.y, m.width, m.height))
        .collect()
}

/// 保证每个显示器都有一个隐藏覆盖窗，并同步其位置与尺寸。
fn ensure_windows(app: &AppHandle, monitors: &[(u32, i32, i32, u32, u32)]) -> Result<(), String> {
    let wanted: HashSet<u32> = monitors.iter().map(|m| m.0).collect();
    for (label, win) in app.webview_windows() {
        if let Some(rest) = label.strip_prefix("overlay-") {
            if let Ok(id) = rest.parse::<u32>() {
                if !wanted.contains(&id) {
                    tracing::info!("显示器 {id} 已移除，销毁对应覆盖窗");
                    let _ = win.close();
                }
            }
        }
    }
    for &(id, x, y, w, h) in monitors {
        let label = overlay_label(id);
        if app.get_webview_window(&label).is_none() {
            let url = format!("index.html?monitor={id}");
            WebviewWindowBuilder::new(app, &label, WebviewUrl::App(url.into()))
                .decorations(false)
                .always_on_top(true)
                .skip_taskbar(true)
                .resizable(false)
                .maximizable(false)
                .minimizable(false)
                .shadow(false)
                .visible(false)
                .build()
                .map_err(|e| format!("创建覆盖窗口 {label} 失败: {e}"))?;
        }
        if let Some(win) = app.get_webview_window(&label) {
            let _ = win.set_position(PhysicalPosition::new(x, y));
            let _ = win.set_size(PhysicalSize::new(w, h));
        }
    }
    Ok(())
}

/// 隐藏全部覆盖窗（窗口常驻复用）并清理会话临时文件。
pub fn close_overlays(app: &AppHandle) {
    let session = {
        let state = app.state::<SessionState>();
        let mut guard = state.0.lock().unwrap();
        guard.ready.clear();
        guard.shown = false;
        guard.session.take()
    };
    for (label, win) in app.webview_windows() {
        if label.starts_with("overlay-") {
            let _ = win.hide();
        }
    }
    if let Some(session) = session {
        capture::cleanup_session(&session);
    }
}

/// 覆盖窗被意外销毁（如显示器变更）时：若无剩余覆盖窗则清理会话。
pub fn on_overlay_destroyed(app: &AppHandle) {
    if app
        .webview_windows()
        .keys()
        .any(|k| k.starts_with("overlay-"))
    {
        return;
    }
    let state = app.state::<SessionState>();
    let mut guard = state.0.lock().unwrap();
    guard.ready.clear();
    guard.shown = false;
    if let Some(session) = guard.session.take() {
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
