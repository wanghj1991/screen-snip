//! 托盘图标与菜单：截图 / 设置 / 开机自启 / 退出。

use crate::config::{self, ConfigState};
use crate::overlays;
use std::sync::Mutex;
use tauri::menu::{CheckMenuItem, Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_autostart::ManagerExt;

pub struct TrayState(pub Mutex<Option<CheckMenuItem<tauri::Wry>>>);

pub fn build(app: &AppHandle) -> tauri::Result<()> {
    let config = app.state::<ConfigState>().0.lock().unwrap().clone();
    let capture = MenuItem::with_id(app, "capture", "截图", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", "设置", true, None::<&str>)?;
    let autostart = CheckMenuItem::with_id(
        app,
        "autostart",
        "开机自启",
        true,
        config.autostart,
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&capture, &settings, &autostart, &quit])?;

    let icon = app.default_window_icon().expect("缺少应用图标").clone();
    TrayIconBuilder::new()
        .icon(icon)
        .tooltip("Screen Snip 截屏")
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(move |app, event| match event.id.as_ref() {
            "capture" => overlays::start_capture(app),
            "settings" => open_settings(app),
            "autostart" => toggle_autostart(app),
            "quit" => {
                overlays::close_overlays(app);
                app.exit(0);
            }
            _ => {}
        })
        .build(app)?;

    *app.state::<TrayState>().0.lock().unwrap() = Some(autostart);
    Ok(())
}

pub fn sync_autostart_check(app: &AppHandle, checked: bool) {
    if let Some(item) = app.state::<TrayState>().0.lock().unwrap().as_ref() {
        let _ = item.set_checked(checked);
    }
}

fn toggle_autostart(app: &AppHandle) {
    let state = app.state::<ConfigState>();
    let mut config = state.0.lock().unwrap().clone();
    config.autostart = !config.autostart;
    let result = if config.autostart {
        app.autolaunch().enable()
    } else {
        app.autolaunch().disable()
    };
    if let Err(e) = result {
        tracing::error!("开机自启切换失败: {e}");
        overlays::notify_error(app, &format!("开机自启设置失败：{e}"));
        return;
    }
    *state.0.lock().unwrap() = config.clone();
    let _ = config::save(app, &config);
    sync_autostart_check(app, config.autostart);
}

pub fn open_settings(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("settings") {
        let _ = win.set_focus();
        return;
    }
    let result = WebviewWindowBuilder::new(
        app,
        "settings",
        WebviewUrl::App("index.html?view=settings".into()),
    )
    .title("Screen Snip 设置")
    .inner_size(480.0, 460.0)
    .resizable(false)
    .maximizable(false)
    .additional_browser_args(crate::overlays::WEBVIEW_BROWSER_ARGS)
    .center()
    .build();
    if let Err(e) = result {
        tracing::error!("打开设置窗口失败: {e}");
    }
}
