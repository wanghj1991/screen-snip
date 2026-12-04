//! 贴图钉图：把截屏选区裁剪为独立置顶悬浮窗（Snipaste 式）。
//! 图像仅存内存，窗口关闭即释放、退出全清；供图复用 snip 协议 `/pin/<id>`。

use crate::capture;
use crate::overlays::SessionState;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder};

pub struct PinImage {
    pub png: Arc<[u8]>,
    pub width: u32,
    pub height: u32,
    pub scale_factor: f32,
}

#[derive(Default)]
pub struct PinStore(pub Mutex<HashMap<u32, PinImage>>);

impl PinStore {
    pub fn insert(&self, id: u32, image: PinImage) {
        self.0.lock().unwrap().insert(id, image);
    }

    pub fn png(&self, id: u32) -> Option<Arc<[u8]>> {
        self.0.lock().unwrap().get(&id).map(|p| p.png.clone())
    }

    pub fn remove(&self, id: u32) {
        self.0.lock().unwrap().remove(&id);
    }
}

static NEXT_ID: AtomicU32 = AtomicU32::new(1);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PinInfo {
    pub width: u32,
    pub height: u32,
    pub scale_factor: f32,
}

pub fn info(app: &AppHandle, id: u32) -> Option<PinInfo> {
    let store = app.state::<PinStore>();
    let guard = store.0.lock().unwrap();
    guard.get(&id).map(|p| PinInfo {
        width: p.width,
        height: p.height,
        scale_factor: p.scale_factor,
    })
}

/// 从整屏 RGBA 裁剪子区域（物理像素）；越界返回错误。
pub fn crop_rgba(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
) -> Result<Vec<u8>, String> {
    if w == 0 || h == 0 {
        return Err("贴图选区为空".to_string());
    }
    if x + w > src_w || y + h > src_h {
        return Err("贴图选区超出屏幕范围".to_string());
    }
    let mut out = vec![0u8; (w * h * 4) as usize];
    for row in 0..h {
        let s = (((y + row) * src_w + x) * 4) as usize;
        let d = (row * w * 4) as usize;
        out[d..d + (w * 4) as usize].copy_from_slice(&src[s..s + (w * 4) as usize]);
    }
    Ok(out)
}

/// 工具栏"贴图"：裁剪当前会话选区 → 存内存 → 主线程建置顶窗，返回贴图 id。
pub fn pin_selection(
    app: &AppHandle,
    monitor_id: u32,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
) -> Result<u32, String> {
    tracing::info!("pin_selection 进入 monitor={monitor_id} rect={x},{y},{w},{h}");
    let (full_png, mon) = {
        let state = app.state::<SessionState>();
        let guard = state.0.lock().unwrap();
        let session = guard.session.as_ref().ok_or("截屏会话不存在")?;
        let m = session
            .monitors
            .iter()
            .find(|m| m.id == monitor_id)
            .ok_or("显示器不在当前会话中")?;
        (m.png.clone(), m.clone())
    };
    let full = image::load_from_memory(&full_png)
        .map_err(|e| format!("贴图解码失败: {e}"))?
        .to_rgba8();
    let cropped = crop_rgba(full.as_raw(), mon.width, mon.height, x, y, w, h)?;
    let png = capture::encode_png_fast(&cropped, w, h)?;

    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let scale = mon.scale_factor;
    app.state::<PinStore>().insert(
        id,
        PinImage {
            png: Arc::from(png),
            width: w,
            height: h,
            scale_factor: scale,
        },
    );

    // 建窗必须在主线程（约束 #1）；通道等待结果以便向前端传播错误
    let (tx, rx) = std::sync::mpsc::channel();
    let handle = app.clone();
    let label = format!("pin-{id}");
    let (px, py) = (mon.x + x as i32, mon.y + y as i32);
    app.run_on_main_thread(move || {
        let result = build_pin_window(&handle, &label, id, w, h, scale, px, py);
        if result.is_err() {
            handle.state::<PinStore>().remove(id);
        }
        let _ = tx.send(result);
    })
    .map_err(|e| format!("投递建窗任务失败: {e}"))?;
    match rx.recv_timeout(Duration::from_secs(5)) {
        Ok(Ok(())) => {
            tracing::info!("贴图 {id} 已创建（{w}x{h} @({px},{py}）");
            Ok(id)
        }
        Ok(Err(e)) => Err(e),
        Err(_) => {
            app.state::<PinStore>().remove(id);
            Err("创建贴图窗口超时".to_string())
        }
    }
}

fn build_pin_window(
    app: &AppHandle,
    label: &str,
    id: u32,
    w: u32,
    h: u32,
    scale: f32,
    px: i32,
    py: i32,
) -> Result<(), String> {
    let url = format!("index.html?pin={id}");
    WebviewWindowBuilder::new(app, label, WebviewUrl::App(url.into()))
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .shadow(true)
    // 与覆盖窗共用同一套 browser args，避免异参环境建窗失败（0x8007139F）
    .additional_browser_args(crate::overlays::WEBVIEW_BROWSER_ARGS)
        // 前端 img 加载完成后再 show，避免白框闪烁
        .visible(false)
        .inner_size(w as f64 / scale as f64, h as f64 / scale as f64)
        .build()
        .map_err(|e| format!("创建贴图窗口失败: {e}"))?;
    if let Some(win) = app.get_webview_window(label) {
        let _ = win.set_position(PhysicalPosition::new(px, py));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crop_extracts_sub_rect() {
        // 3x2 图像，每像素用 R 通道编码序号
        let src: Vec<u8> = (0..6)
            .flat_map(|i| [i as u8, 0, 0, 255])
            .collect();
        let out = crop_rgba(&src, 3, 2, 1, 0, 2, 2).unwrap();
        let rs: Vec<u8> = out.chunks_exact(4).map(|p| p[0]).collect();
        assert_eq!(rs, vec![1, 2, 4, 5]);
    }

    #[test]
    fn crop_rejects_out_of_bounds_and_empty() {
        let src = vec![0u8; 4 * 4 * 4];
        assert!(crop_rgba(&src, 4, 4, 3, 0, 2, 1).is_err());
        assert!(crop_rgba(&src, 4, 4, 0, 3, 1, 2).is_err());
        assert!(crop_rgba(&src, 4, 4, 0, 0, 0, 1).is_err());
    }

    #[test]
    fn store_insert_get_remove() {
        let store = PinStore::default();
        store.insert(
            7,
            PinImage {
                png: Arc::from(vec![1u8, 2, 3].into_boxed_slice()),
                width: 1,
                height: 1,
                scale_factor: 1.0,
            },
        );
        assert_eq!(store.png(7).unwrap().as_ref(), &[1, 2, 3]);
        assert!(store.png(8).is_none());
        store.remove(7);
        assert!(store.png(7).is_none());
    }
}