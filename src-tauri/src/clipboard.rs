//! 剪贴板写图（arboard，Windows CF_DIB）与 PNG 保存。

use base64::Engine;
use std::borrow::Cow;

pub fn decode_png(b64: &str) -> Result<Vec<u8>, String> {
    base64::engine::general_purpose::STANDARD
        .decode(b64)
        .map_err(|e| format!("图像数据解码失败: {e}"))
}

pub fn copy_png(b64: &str) -> Result<(), String> {
    let bytes = decode_png(b64)?;
    let img = image::load_from_memory(&bytes)
        .map_err(|e| format!("图像解析失败: {e}"))?
        .to_rgba8();
    let (width, height) = img.dimensions();
    let mut clipboard =
        arboard::Clipboard::new().map_err(|e| format!("打开剪贴板失败: {e}"))?;
    clipboard
        .set_image(arboard::ImageData {
            width: width as usize,
            height: height as usize,
            bytes: Cow::Owned(img.into_raw()),
        })
        .map_err(|e| format!("写入剪贴板失败: {e}"))
}

pub fn save_png(b64: &str, path: &str) -> Result<(), String> {
    let bytes = decode_png(b64)?;
    std::fs::write(path, bytes).map_err(|e| format!("保存文件失败: {e}"))
}