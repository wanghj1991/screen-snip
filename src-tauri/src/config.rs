//! 配置读写与全局热键注册管理。
//! 配置文件：%APPDATA%\screen-snip\config.json

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::str::FromStr;
use std::sync::Mutex;
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    pub hotkey: String,
    pub autostart: bool,
    pub save_dir: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            hotkey: "Alt+A".to_string(),
            autostart: false,
            save_dir: String::new(),
        }
    }
}

pub struct ConfigState(pub Mutex<AppConfig>);

pub fn config_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_config_dir()
        .map_err(|e| format!("无法获取配置目录: {e}"))?;
    fs::create_dir_all(&dir).map_err(|e| format!("无法创建配置目录: {e}"))?;
    Ok(dir.join("config.json"))
}

pub fn load(app: &AppHandle) -> AppConfig {
    let Ok(path) = config_path(app) else {
        return AppConfig::default();
    };
    match fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
        Err(_) => AppConfig::default(),
    }
}

pub fn save(app: &AppHandle, config: &AppConfig) -> Result<(), String> {
    let path = config_path(app)?;
    let text = serde_json::to_string_pretty(config).map_err(|e| e.to_string())?;
    fs::write(&path, text).map_err(|e| format!("写入配置失败: {e}"))
}

/// 解析默认保存目录（系统图片目录），save_dir 为空时使用。
pub fn resolved_save_dir(app: &AppHandle, config: &AppConfig) -> String {
    if !config.save_dir.is_empty() {
        return config.save_dir.clone();
    }
    app.path()
        .picture_dir()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default()
}

/// 注册热键；被其他进程占用或格式非法时返回 Err。
pub fn register_hotkey(app: &AppHandle, hotkey: &str) -> Result<(), String> {
    let shortcut =
        Shortcut::from_str(hotkey).map_err(|_| format!("热键格式非法: {hotkey}"))?;
    let gs = app.global_shortcut();
    gs.register(shortcut)
        .map_err(|e| format!("热键注册失败（可能被其他程序占用）: {e}"))?;
    if !gs.is_registered(shortcut) {
        return Err("热键被其他程序占用（如微信），请更换".to_string());
    }
    Ok(())
}

pub fn unregister_hotkey(app: &AppHandle, hotkey: &str) {
    if let Ok(shortcut) = Shortcut::from_str(hotkey) {
        let _ = app.global_shortcut().unregister(shortcut);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_values() {
        let c = AppConfig::default();
        assert_eq!(c.hotkey, "Alt+A");
        assert!(!c.autostart);
        assert!(c.save_dir.is_empty());
    }

    #[test]
    fn config_serde_roundtrip_camel_case() {
        let c = AppConfig {
            hotkey: "Ctrl+Shift+S".into(),
            autostart: true,
            save_dir: "D:\\pics".into(),
        };
        let json = serde_json::to_string(&c).unwrap();
        assert!(json.contains("\"saveDir\""));
        assert!(json.contains("\"hotkey\""));
        let back: AppConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(back.hotkey, c.hotkey);
        assert_eq!(back.autostart, c.autostart);
        assert_eq!(back.save_dir, c.save_dir);
    }

    #[test]
    fn config_missing_fields_fall_back() {
        let back: AppConfig = serde_json::from_str("{}").unwrap_or_default();
        assert_eq!(back.hotkey, "Alt+A");
    }

    #[test]
    fn hotkey_parse_valid_and_invalid() {
        assert!(Shortcut::from_str("Alt+A").is_ok());
        assert!(Shortcut::from_str("Ctrl+Shift+F1").is_ok());
        assert!(Shortcut::from_str("Ctrl+ArrowUp").is_ok());
        assert!(Shortcut::from_str("Alt+;").is_ok());
        assert!(Shortcut::from_str("F5").is_ok());
        assert!(Shortcut::from_str("NotAKey+Whatever").is_err());
    }
}