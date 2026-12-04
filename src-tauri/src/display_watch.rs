//! 显示器拓扑变更监听：休眠唤醒/插拔后 HMONITOR 变化，覆盖窗与 DXGI duplication 随之失效。
//! 隐藏顶层窗口接收 WM_DISPLAYCHANGE 广播，防抖后主动重建覆盖窗并重预热 DXGI，
//! 把数秒级的 WebView2 冷挂载移出热键路径（否则闲置后首次唤起极慢、第二次才快）。

use std::sync::OnceLock;
use tauri::{AppHandle, Manager};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, KillTimer, RegisterClassW,
    SetTimer, TranslateMessage, MSG, WINDOW_EX_STYLE, WM_DISPLAYCHANGE, WM_TIMER, WNDCLASSW,
    WS_OVERLAPPED,
};
use windows::core::w;

static APP: OnceLock<AppHandle> = OnceLock::new();
const CLASS_NAME: windows::core::PCWSTR = w!("ScreenSnipDisplayWatch");
/// 唤醒/插拔会连发多次 WM_DISPLAYCHANGE，等拓扑稳定后只重建一次。
const DEBOUNCE_MS: u32 = 400;
const TIMER_ID: usize = 1;

pub fn spawn(app: AppHandle) {
    let _ = APP.set(app);
    std::thread::spawn(|| unsafe {
        let instance = match GetModuleHandleW(None) {
            Ok(h) => h,
            Err(e) => {
                tracing::warn!("拓扑监听启动失败（GetModuleHandle）: {e}");
                return;
            }
        };
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: CLASS_NAME,
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            tracing::warn!("拓扑监听启动失败（RegisterClass）");
            return;
        }
        // 不显示、无任务栏按钮的顶层窗口：消息-only 窗口收不到广播，必须普通顶层窗
        let hwnd = match CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            CLASS_NAME,
            w!(""),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            None,
        ) {
            Ok(h) => h,
            Err(e) => {
                tracing::warn!("拓扑监听启动失败（CreateWindow）: {e}");
                return;
            }
        };
        tracing::info!("显示器拓扑监听已启动");
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = hwnd;
    });
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_DISPLAYCHANGE => {
                // 重复 SetTimer 会重置计时，天然防抖
                let _ = SetTimer(Some(hwnd), TIMER_ID, DEBOUNCE_MS, None);
                LRESULT(0)
            }
            WM_TIMER => {
                let _ = KillTimer(Some(hwnd), TIMER_ID);
                if let Some(app) = APP.get() {
                    let app = app.clone();
                    let _ = app.clone().run_on_main_thread(move || {
                        if app
                            .state::<crate::overlays::SessionState>()
                            .0
                            .lock()
                            .unwrap()
                            .is_active()
                        {
                            tracing::info!("显示器拓扑变更，截屏会话进行中，跳过重建");
                            return;
                        }
                        match crate::overlays::refresh(&app) {
                            Ok(n) => tracing::info!(
                                "显示器拓扑变更，覆盖窗与 DXGI 已重新预热：{n} 个显示器"
                            ),
                            Err(e) => tracing::warn!("显示器拓扑变更后预热失败: {e}"),
                        }
                    });
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}