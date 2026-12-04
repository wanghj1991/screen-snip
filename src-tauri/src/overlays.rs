//! 覆盖窗口生命周期：启动预建常驻隐藏窗口 → 热键后台截屏 → 全部前端就绪后统一显示。
//! 常驻窗口把 WebView2 初始化移出热键路径；统一显示保证多屏同时出现、无逐屏闪烁。

use crate::capture::{self, MonitorCapture, MonitorInfo, Session, WindowRect};
use serde::Serialize;
use std::collections::HashSet;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder,
};

pub struct SessionState(pub Mutex<OverlayState>);

/// 全部窗口共用的 WebView2 browser args：同一用户数据目录下各环境 args 必须一致，
/// 否则后建窗的环境初始化报 0x8007139F（ERROR_INVALID_STATE）。
pub const WEBVIEW_BROWSER_ARGS: &str = "--disable-background-timer-throttling \
     --disable-renderer-backgrounding \
     --disable-backgrounding-occluded-windows \
     --disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,CalculateNativeWinOcclusion";

/// 下发给单个覆盖窗的截屏描述；图片经 `snip://` 协议按会话 token 读取。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureView {
    pub id: u32,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale_factor: f32,
    pub image_url: String,
}

/// `capture-start` 事件负载：一次到位，免去前端两次 invoke 往返。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureStart {
    pub capture: CaptureView,
    pub windows: Vec<WindowRect>,
}

fn view(session: &Session, m: &MonitorCapture) -> CaptureView {
    CaptureView {
        id: m.id,
        x: m.x,
        y: m.y,
        width: m.width,
        height: m.height,
        scale_factor: m.scale_factor,
        image_url: format!("http://snip.localhost/{}/{}", session.token, m.id),
    }
}

fn start_payload(session: &Session, monitor_id: u32) -> Option<CaptureStart> {
    let m = session.monitors.iter().find(|m| m.id == monitor_id)?;
    Some(CaptureStart {
        capture: view(session, m),
        windows: session.windows.clone(),
    })
}

/// 冷启动补位/命令查询：返回与会话事件完全一致的负载。
pub fn capture_start_for(app: &AppHandle, monitor_id: u32) -> Option<CaptureStart> {
    let state = app.state::<SessionState>();
    let guard = state.0.lock().unwrap();
    guard
        .session
        .as_ref()
        .and_then(|s| start_payload(s, monitor_id))
}

#[derive(Default)]
pub struct OverlayState {
    pub session: Option<Session>,
    ready: HashSet<u32>,
    /// 已完成前端挂载（监听已注册）的覆盖窗；未挂载时派发事件会丢失。
    mounted: HashSet<u32>,
    capturing: bool,
    shown: bool,
}

impl OverlayState {
    fn busy(&self) -> bool {
        self.session.is_some() || self.capturing
    }

    /// 截屏进行中或画面已显示：拓扑变更此时不应重建覆盖窗。
    pub fn is_active(&self) -> bool {
        self.busy() || self.shown
    }
}

pub fn overlay_label(monitor_id: u32) -> String {
    format!("overlay-{monitor_id}")
}

/// 启动后预建隐藏覆盖窗：把 WebView2 初始化成本移出热键路径。
pub fn preload(app: &AppHandle) {
    match refresh(app) {
        Ok(n) => tracing::info!("覆盖窗口预热完成：{n} 个显示器"),
        Err(e) => tracing::warn!("覆盖窗口预热失败: {e}"),
    }
}

/// 重新枚举显示器并同步覆盖窗与 DXGI 预热；启动与显示器拓扑变更时调用。
/// 休眠唤醒/插拔后 HMONITOR 会变化，必须在热键前重建覆盖窗，否则冷挂载耗时数秒。
pub fn refresh(app: &AppHandle) -> Result<usize, String> {
    let monitors = capture::list_monitors()?;
    ensure_windows(app, &geometry_of(&monitors))?;
    let coords: Vec<(i32, i32, u32, u32)> = monitors
        .iter()
        .map(|m| (m.x, m.y, m.width, m.height))
        .collect();
    crate::dxgi::retain_outputs(&coords);
    // DXGI duplication 首帧为空占位帧，提前泵帧入缓存让空帧期在热键前度过
    std::thread::spawn(move || crate::dxgi::warmup(&coords));
    Ok(monitors.len())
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
        // 冷启动竞态：覆盖窗可能刚创建、前端尚未注册监听，此时派发事件会丢失。
        // 先把画面冻结在按下瞬间，再等各屏挂载完成才派发（不影响用户看到的内容）。
        if let Ok(session) = &result {
            wait_mounted(&handle, session);
        }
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

/// 前端在 useEffect 中完成事件监听注册后上报，确认该屏可安全接收事件。
pub fn overlay_mounted(app: &AppHandle, monitor_id: u32) {
    let state = app.state::<SessionState>();
    let mut guard = state.0.lock().unwrap();
    if guard.mounted.insert(monitor_id) {
        tracing::info!("覆盖窗 {monitor_id} 已挂载");
    }
}

/// 等待本次会话涉及的每个覆盖窗都完成挂载（或超时）。
/// 运行在截屏后台线程，不阻塞主线程与画面冻结。
fn wait_mounted(app: &AppHandle, session: &Session) {
    let ids: Vec<u32> = session.monitors.iter().map(|m| m.id).collect();
    let started = Instant::now();
    loop {
        let all = {
            let state = app.state::<SessionState>();
            let guard = state.0.lock().unwrap();
            ids.iter().all(|id| guard.mounted.contains(id))
        };
        if all {
            tracing::info!("覆盖窗挂载就绪 {}ms", started.elapsed().as_millis());
            return;
        }
        if started.elapsed() >= Duration::from_secs(4) {
            let missing: Vec<u32> = {
                let state = app.state::<SessionState>();
                let guard = state.0.lock().unwrap();
                ids.iter()
                    .copied()
                    .filter(|id| !guard.mounted.contains(id))
                    .collect()
            };
            tracing::warn!("等待覆盖窗挂载超时（{missing:?}），将照常派发并依赖补位");
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// 主线程：校准窗口几何 → 登记会话 → 通知各覆盖窗开始渲染。
fn deliver(app: &AppHandle, session: Session) {
    if let Err(e) = ensure_windows(app, &geometry_of_captures(&session.monitors)) {
        tracing::error!("覆盖窗口准备失败: {e}");
        notify_error(app, &format!("截屏失败：{e}"));
        return;
    }
    let payloads: Vec<CaptureStart> = session
        .monitors
        .iter()
        .map(|m| CaptureStart {
            capture: view(&session, m),
            windows: session.windows.clone(),
        })
        .collect();
    let monitor_ids: Vec<u32> = session.monitors.iter().map(|m| m.id).collect();
    {
        let state = app.state::<SessionState>();
        let mut guard = state.0.lock().unwrap();
        guard.ready.clear();
        guard.shown = false;
        guard.session = Some(session);
    }
    tracing::info!(
        "截屏完成：{} 个显示器，{} 个窗口矩形",
        monitor_ids.len(),
        payloads.first().map(|p| p.windows.len()).unwrap_or(0)
    );
    for payload in payloads {
        let id = payload.capture.id;
        if app
            .emit_to(overlay_label(id), "capture-start", payload)
            .is_err()
        {
            tracing::warn!("派发截屏事件到显示器 {id} 失败");
        }
    }
    arm_ready_timeout(app, monitor_ids);
}

/// 前端异常时兜底：超时说明该屏前端不可用（强制显示会留下无法退出、无交互的会话），
/// 直接取消本次会话并重建覆盖窗，保证下一次触发可用。
fn arm_ready_timeout(app: &AppHandle, monitor_ids: Vec<u32>) {
    let handle = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(3));
        let outer = handle.clone();
        let _ = handle.run_on_main_thread(move || {
            let state = outer.state::<SessionState>();
            let pending: Vec<u32> = {
                let guard = state.0.lock().unwrap();
                if guard.shown {
                    return;
                }
                match guard.session.as_ref() {
                    Some(session) => {
                        let current: Vec<u32> = session.monitors.iter().map(|m| m.id).collect();
                        if current != monitor_ids {
                            return;
                        }
                    }
                    None => return,
                }
                let pending: Vec<u32> = monitor_ids
                    .iter()
                    .copied()
                    .filter(|id| !guard.ready.contains(id))
                    .collect();
                if pending.is_empty() {
                    return;
                }
                pending
            };
            tracing::warn!("覆盖窗口就绪超时（{pending:?}），取消本次截图并重建覆盖窗");
            close_overlays(&outer);
            rebuild_overlays(&outer);
            notify_error(&outer, "覆盖窗口未能按时就绪，本次截图已取消，请重试。");
        });
    });
}

/// 销毁全部覆盖窗并在稍后重新预热，用于前端不可用后的自愈。
fn rebuild_overlays(app: &AppHandle) {
    for (label, win) in app.webview_windows() {
        if label.starts_with("overlay-") {
            let _ = win.close();
        }
    }
    let handle = app.clone();
    std::thread::spawn(move || {
        // 等 Destroyed 事件清理完毕再重建，避免同标签窗口竞争
        std::thread::sleep(Duration::from_millis(200));
        let outer = handle.clone();
        let _ = handle.run_on_main_thread(move || preload(&outer));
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
    tracing::info!(
        "全部覆盖窗就绪 {}ms，统一显示",
        started.elapsed().as_millis()
    );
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
                    app.state::<SessionState>()
                        .0
                        .lock()
                        .unwrap()
                        .mounted
                        .remove(&id);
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
                // 常驻隐藏窗口会被 Chromium 判定为后台/被遮挡而降频，导致挂载与渲染延迟；
                // 使用自定义参数时必须重新带上 wry 默认禁用的特性。
                .additional_browser_args(WEBVIEW_BROWSER_ARGS)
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

/// 隐藏全部覆盖窗（窗口常驻复用）；会话连同内存 PNG 一并释放。
pub fn close_overlays(app: &AppHandle) {
    {
        let state = app.state::<SessionState>();
        let mut guard = state.0.lock().unwrap();
        guard.ready.clear();
        guard.shown = false;
        guard.session = None;
    }
    for (label, win) in app.webview_windows() {
        if label.starts_with("overlay-") {
            let _ = win.hide();
        }
    }
}

/// 覆盖窗被意外销毁（如显示器变更）时：清掉其挂载标记；若无剩余覆盖窗则释放会话。
pub fn on_overlay_destroyed(app: &AppHandle, label: &str) {
    if let Some(rest) = label.strip_prefix("overlay-") {
        if let Ok(id) = rest.parse::<u32>() {
            app.state::<SessionState>()
                .0
                .lock()
                .unwrap()
                .mounted
                .remove(&id);
        }
    }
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
    guard.session = None;
}

pub fn notify_error(app: &AppHandle, msg: &str) {
    use tauri_plugin_dialog::DialogExt;
    app.dialog()
        .message(msg)
        .title("Screen Snip")
        .kind(tauri_plugin_dialog::MessageDialogKind::Error)
        .show(|_| {});
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn session() -> Session {
        Session {
            token: "abc123".into(),
            monitors: vec![MonitorCapture {
                id: 7,
                x: -1920,
                y: 0,
                width: 1920,
                height: 1080,
                scale_factor: 1.0,
                png: Arc::from(vec![1u8, 2, 3].into_boxed_slice()),
            }],
            windows: vec![WindowRect {
                x: 0,
                y: 0,
                w: 800,
                h: 600,
            }],
        }
    }

    #[test]
    fn payload_carries_token_url_and_windows() {
        let s = session();
        let p = start_payload(&s, 7).expect("monitor in session");
        assert_eq!(p.capture.image_url, "http://snip.localhost/abc123/7");
        assert_eq!(p.capture.x, -1920);
        assert_eq!(p.windows.len(), 1);
        assert!(start_payload(&s, 99).is_none());
    }
}
