//! Screen Snip 入口：插件组装、状态注入、日志、热键与托盘初始化。

mod capture;
mod clipboard;
mod commands;
mod config;
mod overlays;
mod tray;

use std::sync::{Mutex, OnceLock};
use tauri::Manager;
use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::EnvFilter;

static LOG_GUARD: OnceLock<WorkerGuard> = OnceLock::new();

fn init_logging(app: &tauri::AppHandle) {
    let Ok(dir) = app.path().app_config_dir() else {
        return;
    };
    let log_dir = dir.join("logs");
    let _ = std::fs::create_dir_all(&log_dir);
    let appender = tracing_appender::rolling::daily(log_dir, "screen-snip.log");
    let (writer, guard) = tracing_appender::non_blocking(appender);
    let _ = LOG_GUARD.set(guard);
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(writer)
        .with_ansi(false)
        .init();
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            overlays::start_capture(app);
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state == tauri_plugin_global_shortcut::ShortcutState::Pressed {
                        overlays::start_capture(app);
                    }
                })
                .build(),
        )
        .manage(overlays::SessionState(Mutex::new(None)))
        .manage(config::ConfigState(Mutex::new(config::AppConfig::default())))
        .manage(tray::TrayState(Mutex::new(None)))
        .setup(|app| {
            let handle = app.handle().clone();
            init_logging(&handle);
            capture::cleanup_stale();

            let cfg = config::load(&handle);
            *app.state::<config::ConfigState>().0.lock().unwrap() = cfg.clone();
            tray::build(&handle)?;

            if let Err(e) = config::register_hotkey(&handle, &cfg.hotkey) {
                tracing::warn!("启动热键注册失败: {e}");
                overlays::notify_error(
                    &handle,
                    &format!("热键 {} 注册失败：{e}\n请在设置中更换热键。", cfg.hotkey),
                );
                tray::open_settings(&handle);
            }
            tracing::info!("Screen Snip 启动完成");
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::Destroyed = event {
                if window.label().starts_with("overlay-") {
                    let app = window.app_handle();
                    let label = window.label().to_string();
                    let remaining = app
                        .webview_windows()
                        .keys()
                        .any(|k| k.starts_with("overlay-") && *k != label);
                    if !remaining {
                        let state = app.state::<overlays::SessionState>();
                        if let Some(session) = state.0.lock().unwrap().take() {
                            capture::cleanup_session(&session);
                        }
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_capture,
            commands::get_window_rects,
            commands::copy_image,
            commands::save_image,
            commands::close_overlays,
            commands::overlay_ready,
            commands::get_config,
            commands::set_config,
            commands::pick_save_dir,
            commands::open_settings,
            commands::frontend_log,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|_app, event| {
            // 托盘常驻：覆盖窗口全部关闭后不退出进程
            if let tauri::RunEvent::ExitRequested { api, .. } = event {
                api.prevent_exit();
            }
        });
}