//! 截屏与窗口枚举（xcap）。热键触发时先截屏后开窗，保证画面冻结。
//! 截图 PNG 写入 %TEMP%\screen-snip\session-<ts>\，会话结束清理。

use serde::Serialize;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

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

/// 捕获所有显示器画面并枚举窗口矩形（此刻覆盖窗口尚未创建，天然排除自身）。
pub fn capture_all() -> Result<Session, String> {
    let monitors = xcap::Monitor::all().map_err(|e| format!("枚举显示器失败: {e}"))?;
    if monitors.is_empty() {
        return Err("未检测到显示器".to_string());
    }

    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let dir = temp_root().join(format!("session-{ts}"));
    fs::create_dir_all(&dir).map_err(|e| format!("创建临时目录失败: {e}"))?;

    let mut captures = Vec::new();
    for monitor in &monitors {
        let id = monitor.id().map_err(|e| format!("读取显示器 id 失败: {e}"))?;
        let image = monitor
            .capture_image()
            .map_err(|e| format!("显示器 {id} 截屏失败: {e}"))?;
        let path = dir.join(format!("monitor-{id}.png"));
        image
            .save(&path)
            .map_err(|e| format!("保存截图失败: {e}"))?;
        captures.push(MonitorCapture {
            id,
            x: monitor.x().map_err(|e| e.to_string())?,
            y: monitor.y().map_err(|e| e.to_string())?,
            width: monitor.width().map_err(|e| e.to_string())?,
            height: monitor.height().map_err(|e| e.to_string())?,
            scale_factor: monitor.scale_factor().map_err(|e| e.to_string())?,
            image_path: path.to_string_lossy().to_string(),
        });
    }

    let windows = enumerate_windows();
    Ok(Session {
        dir,
        monitors: captures,
        windows,
    })
}

/// 枚举可见窗口矩形（物理像素），过滤最小化与零尺寸窗口。
fn enumerate_windows() -> Vec<WindowRect> {
    let Ok(all) = xcap::Window::all() else {
        tracing::warn!("窗口枚举失败，窗口智能识别不可用");
        return Vec::new();
    };
    let mut rects = Vec::new();
    for win in all {
        let minimized = win.is_minimized().unwrap_or(true);
        if minimized {
            continue;
        }
        let (Ok(x), Ok(y), Ok(w), Ok(h)) = (win.x(), win.y(), win.width(), win.height()) else {
            continue;
        };
        if w == 0 || h == 0 {
            continue;
        }
        rects.push(WindowRect { x, y, w, h });
    }
    rects
}