//! 截屏与窗口枚举（xcap）。热键触发后在后台线程截屏，画面冻结后由常驻覆盖窗渲染。
//! 截图 PNG 写入 %TEMP%\screen-snip\session-<ts>\，会话结束清理。

use serde::Serialize;
use std::fs;
use std::path::PathBuf;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// 显示器几何信息（不含截图），用于预热/校准覆盖窗。
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorInfo {
    pub id: u32,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale_factor: f32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorCapture {
    pub id: u32,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale_factor: f32,
    pub image_path: String,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct WindowRect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

#[derive(Debug, Clone)]
pub struct Session {
    pub dir: PathBuf,
    pub monitors: Vec<MonitorCapture>,
    pub windows: Vec<WindowRect>,
}

pub fn temp_root() -> PathBuf {
    std::env::temp_dir().join("screen-snip")
}

/// 启动时清理历史残留临时目录。
pub fn cleanup_stale() {
    let _ = fs::remove_dir_all(temp_root());
}

pub fn cleanup_session(session: &Session) {
    let _ = fs::remove_dir_all(&session.dir);
}

pub fn list_monitors() -> Result<Vec<MonitorInfo>, String> {
    let monitors = xcap::Monitor::all().map_err(|e| format!("枚举显示器失败: {e}"))?;
    if monitors.is_empty() {
        return Err("未检测到显示器".to_string());
    }
    let mut infos = Vec::with_capacity(monitors.len());
    for monitor in &monitors {
        infos.push(monitor_info(monitor)?);
    }
    Ok(infos)
}

fn monitor_info(monitor: &xcap::Monitor) -> Result<MonitorInfo, String> {
    Ok(MonitorInfo {
        id: monitor.id().map_err(|e| format!("读取显示器 id 失败: {e}"))?,
        x: monitor.x().map_err(|e| e.to_string())?,
        y: monitor.y().map_err(|e| e.to_string())?,
        width: monitor.width().map_err(|e| e.to_string())?,
        height: monitor.height().map_err(|e| e.to_string())?,
        scale_factor: monitor.scale_factor().map_err(|e| e.to_string())?,
    })
}

/// 捕获所有显示器画面并枚举窗口矩形（此刻覆盖窗口尚未创建，天然排除自身）。
/// 各显示器在独立线程并行截屏 + 编码，避免大屏 PNG 编码串行拖慢热键响应。
pub fn capture_all() -> Result<Session, String> {
    let monitors = xcap::Monitor::all().map_err(|e| format!("枚举显示器失败: {e}"))?;
    if monitors.is_empty() {
        return Err("未检测到显示器".to_string());
    }
    let mut infos = Vec::with_capacity(monitors.len());
    for monitor in &monitors {
        infos.push(monitor_info(monitor)?);
    }
    drop(monitors);

    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let dir = temp_root().join(format!("session-{ts}"));
    fs::create_dir_all(&dir).map_err(|e| format!("创建临时目录失败: {e}"))?;

    let results: Vec<Result<MonitorCapture, String>> = std::thread::scope(|scope| {
        let handles: Vec<_> = infos
            .iter()
            .map(|info| {
                let dir = &dir;
                scope.spawn(move || capture_one(*info, dir))
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap_or_else(|_| Err("截屏线程异常退出".to_string())))
            .collect()
    });
    let mut captures = Vec::with_capacity(results.len());
    for r in results {
        captures.push(r?);
    }

    let started = Instant::now();
    let windows = enumerate_windows(&captures);
    tracing::info!("窗口枚举 {}ms", started.elapsed().as_millis());
    Ok(Session {
        dir,
        monitors: captures,
        windows,
    })
}

fn capture_one(info: MonitorInfo, dir: &std::path::Path) -> Result<MonitorCapture, String> {
    let monitors = xcap::Monitor::all().map_err(|e| format!("枚举显示器失败: {e}"))?;
    let monitor = monitors
        .iter()
        .find(|m| m.id().ok() == Some(info.id))
        .ok_or_else(|| format!("显示器 {} 已不可用", info.id))?;
    let started = Instant::now();
    let image = monitor
        .capture_image()
        .map_err(|e| format!("显示器 {} 截屏失败: {e}", info.id))?;
    let capture_ms = started.elapsed().as_millis();
    let path = dir.join(format!("monitor-{}.png", info.id));
    let save_started = Instant::now();
    image
        .save(&path)
        .map_err(|e| format!("保存截图失败: {e}"))?;
    tracing::info!(
        "显示器 {} 截屏 {}ms 编码保存 {}ms",
        info.id,
        capture_ms,
        save_started.elapsed().as_millis()
    );
    Ok(MonitorCapture {
        id: info.id,
        x: info.x,
        y: info.y,
        width: info.width,
        height: info.height,
        scale_factor: info.scale_factor,
        image_path: path.to_string_lossy().to_string(),
    })
}

/// 枚举可见窗口矩形，按 Z 序从顶层到最底层排列（前端取首个命中即最顶层窗口）。
/// 坐标取 DWM 扩展外框（可见边框），xcap 的 `Window::x/y` 是客户区，会把标题栏排除在外导致高亮错位。
/// 包含无标题工具窗（应用内弹窗/下拉面板多为 WS_EX_TOOLWINDOW 且无标题），
/// 但排除输入透明的遮罩/阴影以及整屏叠层（如 NVIDIA Overlay），它们不可交互。
fn enumerate_windows(monitors: &[MonitorCapture]) -> Vec<WindowRect> {
    use windows::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows::Win32::Graphics::Dwm::{
        DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GWL_EXSTYLE, GetClassNameW, GetWindowLongPtrW, GetWindowRect,
        GetWindowThreadProcessId, IsIconic, IsWindowVisible, WS_EX_LAYERED, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    };
    use windows::core::BOOL;

    struct Acc<'a> {
        own_pid: u32,
        monitors: &'a [MonitorCapture],
        rects: Vec<WindowRect>,
    }

    extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let acc = unsafe { &mut *(lparam.0 as *mut Acc) };
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
                return BOOL(1);
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            // 排除自身窗口（覆盖窗/设置窗）
            if pid == acc.own_pid {
                return BOOL(1);
            }
            let mut name = [0u16; 64];
            let len = GetClassNameW(hwnd, &mut name);
            let class = if len > 0 {
                String::from_utf16_lossy(&name[..len as usize])
            } else {
                String::new()
            };
            // Progman/WorkerW 是整屏桌面宿主；DuiShadow/water_mask 是聊天软件的投影与透明遮罩
            if matches!(
                class.as_str(),
                "Progman" | "WorkerW" | "DuiShadowWnd" | "water_mask_wnd"
            ) {
                return BOOL(1);
            }
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            if ex & WS_EX_TRANSPARENT.0 != 0 {
                return BOOL(1);
            }
            let mut cloaked = 0u32;
            if DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED,
                &mut cloaked as *mut u32 as *mut _,
                std::mem::size_of::<u32>() as u32,
            )
            .is_ok()
                && cloaked != 0
            {
                return BOOL(1);
            }
            let mut rect = RECT::default();
            let got = DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                &mut rect as *mut RECT as *mut _,
                std::mem::size_of::<RECT>() as u32,
            )
            .is_ok()
                || GetWindowRect(hwnd, &mut rect).is_ok();
            if !got {
                return BOOL(1);
            }
            let w = rect.right - rect.left;
            let h = rect.bottom - rect.top;
            // 过小的窗口是系统辅助窗（缩略图句柄、输入法边框等）
            if w < 8 || h < 8 {
                return BOOL(1);
            }
            // 整屏且不激活的分层工具窗是叠加层（NVIDIA Overlay 等），不作为吸附目标
            let overlay = ex & WS_EX_LAYERED.0 != 0
                && ex & WS_EX_NOACTIVATE.0 != 0
                && ex & WS_EX_TOOLWINDOW.0 != 0
                && acc.monitors.iter().any(|m| {
                    w >= m.width as i32 * 9 / 10 && h >= m.height as i32 * 9 / 10
                });
            if overlay {
                return BOOL(1);
            }
            acc.rects.push(WindowRect {
                x: rect.left,
                y: rect.top,
                w: w as u32,
                h: h as u32,
            });
            BOOL(1)
        }
    }

    let mut acc = Acc {
        own_pid: std::process::id(),
        monitors,
        rects: Vec::new(),
    };
    // EnumWindows 按 Z 序回调，结果天然保持顶层在前
    if let Err(e) = unsafe { EnumWindows(Some(collect), LPARAM(&mut acc as *mut Acc as isize)) } {
        tracing::warn!("窗口枚举失败: {e}");
        return Vec::new();
    }
    acc.rects
}
