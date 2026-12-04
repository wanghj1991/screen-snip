//! Screen Snip 入口：插件组装、状态注入、日志、热键与托盘初始化。

mod capture;
mod clipboard;
mod commands;
mod config;
mod display_watch;
mod dxgi;
mod overlays;
mod pins;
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
        .manage(overlays::SessionState(Mutex::new(
            overlays::OverlayState::default(),
        )))
        .manage(config::ConfigState(
            Mutex::new(config::AppConfig::default()),
        ))
        .manage(tray::TrayState(Mutex::new(None)))
        .manage(pins::PinStore::default())
        // 内存 PNG 协议：/<session-token>/<monitor-id> 供截屏会话，/pin/<id> 供贴图；只服务内存数据，不落盘
        .register_uri_scheme_protocol("snip", |ctx, request| {
            use tauri::http::{Response, StatusCode};
            let path = request.uri().path().trim_start_matches('/');
            let mut parts = path.split('/');
            let png = match parts.next() {
                Some("pin") => {
                    let id = parts.next().and_then(|s| s.parse::<u32>().ok());
                    match (id, parts.next()) {
                        (Some(id), None) => ctx.app_handle().state::<pins::PinStore>().png(id),
                        _ => None,
                    }
                }
                Some(token) => {
                    let id = parts.next().and_then(|s| s.parse::<u32>().ok());
                    match (id, parts.next()) {
                        (Some(id), None) => {
                            let state = ctx.app_handle().state::<overlays::SessionState>();
                            let guard = state.0.lock().unwrap();
                            guard
                                .session
                                .as_ref()
                                .filter(|s| s.token == token)
                                .and_then(|s| s.monitors.iter().find(|m| m.id == id))
                                .map(|m| m.png.clone())
                        }
                        _ => None,
                    }
                }
                None => None,
            };
            match png {
                Some(png) => Response::builder()
                    .status(StatusCode::OK)
                    .header("Content-Type", "image/png")
                    .header("Access-Control-Allow-Origin", "*")
                    .header("Cache-Control", "no-store")
                    .body(png.to_vec())
                    .unwrap(),
                None => Response::builder()
                    .status(StatusCode::NOT_FOUND)
                    .header("Access-Control-Allow-Origin", "*")
                    .body(Vec::new())
                    .unwrap(),
            }
        })
        .setup(|app| {
            let handle = app.handle().clone();
            init_logging(&handle);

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
            // 事件循环起来后再预热覆盖窗；尽早创建以缩小"冷启动热键"窗口
            let preload_handle = handle.clone();
            std::thread::spawn(move || {
                let main_handle = preload_handle.clone();
                let _ = preload_handle.run_on_main_thread(move || {
                    overlays::preload(&main_handle);
                });
            });
            // 休眠唤醒/插拔后 HMONITOR 变化：主动重建覆盖窗，避免闲置后首次唤起冷挂载数秒
            display_watch::spawn(handle.clone());
            tracing::info!("Screen Snip 启动完成");
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::Destroyed = event {
                let label = window.label();
                if label.starts_with("overlay-") {
                    overlays::on_overlay_destroyed(window.app_handle(), label);
                } else if let Some(rest) = label.strip_prefix("pin-") {
                    // 贴图窗口关闭（双击/Esc/Alt+F4）即释放内存图像
                    if let Ok(id) = rest.parse::<u32>() {
                        window.app_handle().state::<pins::PinStore>().remove(id);
                        tracing::info!("贴图 {id} 窗口已关闭，内存图像已释放");
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::pending_capture,
            commands::overlay_mounted,
            commands::copy_rgba,
            commands::save_image,
            commands::close_overlays,
            commands::overlay_ready,
            commands::get_config,
            commands::set_config,
            commands::pick_save_dir,
            commands::open_settings,
            commands::frontend_log,
            commands::pin_selection,
            commands::pin_info,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|_app, event| {
            // 托盘常驻：仅拦截"关闭全部窗口"导致的退出（code=None）；
            // 托盘退出走 app.exit(0)，对应 code=Some，必须放行，否则退出按钮无效。
            if let tauri::RunEvent::ExitRequested { code, api, .. } = event {
                match code {
                    None => {
                        tracing::info!("窗口已全部关闭，保持托盘常驻");
                        api.prevent_exit();
                    }
                    Some(code) => tracing::info!("程序化退出（code={code}）"),
                }
            }
        });
}
