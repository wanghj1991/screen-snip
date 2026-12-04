//! 剪贴板写图（arboard，Windows CF_DIB）与 PNG 保存。

use base64::Engine;
use std::borrow::Cow;

pub fn decode_png(b64: &str) -> Result<Vec<u8>, String> {
    base64::engine::general_purpose::STANDARD
        .decode(b64)
        .map_err(|e| format!("图像数据解码失败: {e}"))
}

/// 直接写入画布 RGBA 原始像素，省去前端 PNG 编码与后端 PNG 解码。
pub fn copy_rgba(bytes: &[u8], width: usize, height: usize) -> Result<(), String> {
    let expected = width
        .checked_mul(height)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| "图像尺寸溢出".to_string())?;
    if width == 0 || height == 0 || bytes.len() != expected {
        return Err(format!(
            "像素数据长度不符：{} 字节，期望 {expected}（{width}x{height} RGBA）",
            bytes.len()
        ));
    }
    let mut clipboard = arboard::Clipboard::new().map_err(|e| format!("打开剪贴板失败: {e}"))?;
    clipboard
        .set_image(arboard::ImageData {
            width,
            height,
            bytes: Cow::Borrowed(bytes),
        })
        .map_err(|e| format!("写入剪贴板失败: {e}"))
}

pub fn save_png(b64: &str, path: &str) -> Result<(), String> {
    let bytes = decode_png(b64)?;
    std::fs::write(path, bytes).map_err(|e| format!("保存文件失败: {e}"))
}
