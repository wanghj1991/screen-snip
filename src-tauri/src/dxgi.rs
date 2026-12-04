//! DXGI Desktop Duplication 采集：热键时直接取 GPU 桌面帧，替代 GDI BitBlt 的慢速回读。
//! duplication 常驻复用：新建 duplication 的首帧在静止桌面上是空占位帧（present=0），
//! 必须等真实 present 才有画面；常驻后每次截屏非阻塞取帧，桌面未变化时复用上一帧 CPU 缓存。
//! 任何失败（锁屏、模式切换、HDR 格式、旋转屏、冷启动无帧）由调用方回退 xcap GDI 路径。

use windows::Win32::Foundation::{E_FAIL, HMODULE};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ,
    D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO,
    IDXGIAdapter1, IDXGIFactory1, IDXGIOutput, IDXGIOutput1, IDXGIOutputDuplication, IDXGIResource,
};
use windows::core::{Error, Interface};

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// D3D11 设备创建约 130~170ms，是热键路径最大开销；按适配器 LUID 缓存复用。
struct DeviceEntry {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    /// 立即上下文非线程安全：同适配器多屏并行采集时串行化 GPU 操作。
    busy: Mutex<()>,
}

fn device_cache() -> &'static Mutex<HashMap<(i32, u32), Arc<DeviceEntry>>> {
    static CACHE: OnceLock<Mutex<HashMap<(i32, u32), Arc<DeviceEntry>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// (适配器 LUID, 桌面矩形) → 常驻 duplication 与最后一帧 CPU 缓存。
type DupKey = (i32, u32, i32, i32, u32, u32);

struct DupEntry {
    key: DupKey,
    device_key: (i32, u32),
    device: Arc<DeviceEntry>,
    duplication: IDXGIOutputDuplication,
    /// 最近一次真实 present 的桌面帧（PNG）；桌面未变化时直接复用，免重复编码。
    frame: Mutex<Option<Arc<[u8]>>>,
}

fn dup_cache() -> &'static Mutex<HashMap<DupKey, Arc<DupEntry>>> {
    static CACHE: OnceLock<Mutex<HashMap<DupKey, Arc<DupEntry>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 将映射得到的 BGRA 纹理（行尾可能有对齐填充）转为紧凑 RGBA。
pub fn bgra_to_rgba(src: &[u8], row_pitch: usize, width: usize, height: usize) -> Vec<u8> {
    let mut out = vec![0u8; width * height * 4];
    for y in 0..height {
        let row = &src[y * row_pitch..y * row_pitch + width * 4];
        let dst = &mut out[y * width * 4..(y + 1) * width * 4];
        for (px, d) in row.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
            d[0] = px[2];
            d[1] = px[1];
            d[2] = px[0];
            d[3] = px[3];
        }
    }
    out
}

/// 采集与指定桌面矩形完全重合的显示器，返回 PNG 编码后的整屏图像。
pub fn capture_png(x: i32, y: i32, width: u32, height: u32) -> Result<Arc<[u8]>, String> {
    unsafe { capture_impl(x, y, width, height) }.map_err(|e| format!("DXGI 采集失败: {e}"))
}

unsafe fn capture_impl(
    x: i32,
    y: i32,
    width: u32,
    height: u32,
) -> windows::core::Result<Arc<[u8]>> {
    unsafe {
        let entry = ensure_output(x, y, width, height)?;
        let _gpu = entry.device.busy.lock().unwrap();
        let mut frame = entry.frame.lock().unwrap();
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource: Option<IDXGIResource> = None;
        // 非阻塞：有 present 就取新帧，桌面静止（WAIT_TIMEOUT）时复用缓存
        match entry.duplication.AcquireNextFrame(0, &mut info, &mut resource) {
            Ok(()) => {
                let copied = if info.LastPresentTime != 0 {
                    let r = copy_frame(
                        &entry.device.device,
                        &entry.device.context,
                        resource.as_ref().unwrap(),
                        width,
                        height,
                    )
                    .and_then(|rgba| {
                        crate::capture::encode_png_fast(&rgba, width, height)
                            .map_err(|e| Error::new(E_FAIL, e.as_str()))
                    });
                    let _ = entry.duplication.ReleaseFrame();
                    match r {
                        Ok(png) => {
                            let png: Arc<[u8]> = Arc::from(png);
                            *frame = Some(png.clone());
                            Some(png)
                        }
                        Err(e) => {
                            dup_cache().lock().unwrap().remove(&entry.key);
                            device_cache().lock().unwrap().remove(&entry.device_key);
                            return Err(e);
                        }
                    }
                } else {
                    // 仅指针更新的帧：桌面图像未变化
                    let _ = entry.duplication.ReleaseFrame();
                    frame.clone()
                };
                copied.ok_or_else(|| Error::new(E_FAIL, "DXGI 尚无桌面帧（静止桌面冷启动）"))
            }
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => frame
                .clone()
                .ok_or_else(|| Error::new(E_FAIL, "DXGI 尚无桌面帧（静止桌面冷启动）")),
            Err(e) => {
                // ACCESS_LOST（模式切换/锁屏等）：逐出 duplication，下次重建，本次 GDI 兜底
                dup_cache().lock().unwrap().remove(&entry.key);
                Err(e)
            }
        }
    }
}

/// 启动/拓扑变更预热：建好设备与 duplication，并泵帧直到首个真实 present 入缓存，
/// 让"首帧空占位期"在用户按热键前度过；否则闲置唤醒后首次截屏仍会回退 GDI。
pub fn warmup(coords: &[(i32, i32, u32, u32)]) {
    for &(x, y, w, h) in coords {
        let started = std::time::Instant::now();
        match unsafe { prime_output(x, y, w, h) } {
            Ok(()) => tracing::info!(
                "DXGI 预热 {w}x{h} 帧缓存就绪 {}ms",
                started.elapsed().as_millis()
            ),
            Err(e) => tracing::warn!("DXGI 预热失败（{x},{y} {w}x{h}）: {e}"),
        }
    }
}

/// 非阻塞取帧循环：真实 present 拷贝入缓存即返回；仅指针帧/超时继续等；
/// ACCESS_LOST（模式切换/休眠唤醒）逐出后重建一次再试；静止桌面无 present 则超时退出，
/// 由截屏路径 GDI 兜底。锁顺序与 capture_impl 一致（busy → frame），每轮释放避免阻塞截屏。
unsafe fn prime_output(x: i32, y: i32, width: u32, height: u32) -> windows::core::Result<()> {
    unsafe {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        let mut recreated = false;
        loop {
            let entry = ensure_output(x, y, width, height)?;
            let outcome = {
                let _gpu = entry.device.busy.lock().unwrap();
                let mut frame = entry.frame.lock().unwrap();
                if frame.is_some() {
                    return Ok(());
                }
                let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
                let mut resource: Option<IDXGIResource> = None;
                match entry.duplication.AcquireNextFrame(100, &mut info, &mut resource) {
                    Ok(()) => {
                        if info.LastPresentTime != 0 {
                            let r = copy_frame(
                                &entry.device.device,
                                &entry.device.context,
                                resource.as_ref().unwrap(),
                                width,
                                height,
                            )
                            .and_then(|rgba| {
                                crate::capture::encode_png_fast(&rgba, width, height)
                                    .map_err(|e| Error::new(E_FAIL, e.as_str()))
                            });
                            let _ = entry.duplication.ReleaseFrame();
                            r.map(|png| {
                                *frame = Some(Arc::from(png));
                            })
                        } else {
                            let _ = entry.duplication.ReleaseFrame();
                            Ok(())
                        }
                    }
                    Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => Ok(()),
                    Err(e) => Err(e),
                }
            };
            if let Err(e) = outcome {
                dup_cache().lock().unwrap().remove(&entry.key);
                if recreated || e.code() != DXGI_ERROR_ACCESS_LOST {
                    return Err(e);
                }
                recreated = true;
                continue;
            }
            if std::time::Instant::now() >= deadline {
                return Err(Error::new(E_FAIL, "等待真实桌面帧超时（静止桌面）"));
            }
        }
    }
}

/// 显示器集合变化后清理已移除屏幕的常驻 duplication。
pub fn retain_outputs(coords: &[(i32, i32, u32, u32)]) {
    dup_cache().lock().unwrap().retain(|k, _| {
        coords
            .iter()
            .any(|&(x, y, w, h)| k.2 == x && k.3 == y && k.4 == w && k.5 == h)
    });
}

/// 找到与桌面矩形重合的输出，复用/创建设备与常驻 duplication。
unsafe fn ensure_output(
    x: i32,
    y: i32,
    width: u32,
    height: u32,
) -> windows::core::Result<Arc<DupEntry>> {
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        // 混合显卡下输出挂在哪个适配器上，就必须在哪个适配器上建设备，否则 DuplicateOutput 失败
        let mut found: Option<(IDXGIAdapter1, IDXGIOutput)> = None;
        let mut ai = 0;
        while found.is_none() {
            let Ok(adapter) = factory.EnumAdapters1(ai) else {
                break;
            };
            ai += 1;
            let mut oi = 0;
            while let Ok(output) = adapter.EnumOutputs(oi) {
                oi += 1;
                let desc = output.GetDesc()?;
                let r = desc.DesktopCoordinates;
                if desc.AttachedToDesktop.as_bool()
                    && r.left == x
                    && r.top == y
                    && r.right - r.left == width as i32
                    && r.bottom - r.top == height as i32
                {
                    found = Some((adapter.clone(), output));
                    break;
                }
            }
        }
        let (adapter, output) =
            found.ok_or_else(|| Error::new(E_FAIL, "未找到与显示器匹配的 DXGI 输出"))?;
        let luid = adapter.GetDesc1()?.AdapterLuid;
        let device_key = (luid.HighPart, luid.LowPart);

        let device = {
            let mut cache = device_cache().lock().unwrap();
            match cache.get(&device_key) {
                Some(e) => e.clone(),
                None => {
                    let mut device: Option<ID3D11Device> = None;
                    let mut context: Option<ID3D11DeviceContext> = None;
                    D3D11CreateDevice(
                        &adapter,
                        D3D_DRIVER_TYPE_UNKNOWN,
                        HMODULE::default(),
                        D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                        None,
                        D3D11_SDK_VERSION,
                        Some(&mut device),
                        None,
                        Some(&mut context),
                    )?;
                    let e = Arc::new(DeviceEntry {
                        device: device.unwrap(),
                        context: context.unwrap(),
                        busy: Mutex::new(()),
                    });
                    cache.insert(device_key, e.clone());
                    e
                }
            }
        };

        let key: DupKey = (luid.HighPart, luid.LowPart, x, y, width, height);
        let mut cache = dup_cache().lock().unwrap();
        if let Some(e) = cache.get(&key) {
            return Ok(e.clone());
        }
        let output1: IDXGIOutput1 = output.cast()?;
        let duplication = output1.DuplicateOutput(&device.device)?;
        let e = Arc::new(DupEntry {
            key,
            device_key,
            device,
            duplication,
            frame: Mutex::new(None),
        });
        cache.insert(key, e.clone());
        Ok(e)
    }
}

/// 把桌面帧拷到 CPU 可读的 staging 纹理并转 RGBA；尺寸/格式不符时返回错误交由 GDI 兜底。
unsafe fn copy_frame(
    device: &ID3D11Device,
    context: &ID3D11DeviceContext,
    resource: &IDXGIResource,
    width: u32,
    height: u32,
) -> windows::core::Result<Vec<u8>> {
    unsafe {
        let t0 = std::time::Instant::now();
        let texture: ID3D11Texture2D = resource.cast()?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        texture.GetDesc(&mut desc);
        // 旋转屏纹理宽高与桌面坐标不一致、HDR 桌面非 BGRA8：都回退 GDI，避免产出错误画面
        if desc.Width != width || desc.Height != height {
            return Err(Error::new(E_FAIL, "桌面帧尺寸与显示器不一致（可能旋转）"));
        }
        if desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM {
            return Err(Error::new(E_FAIL, "桌面帧非 BGRA8 格式（可能 HDR）"));
        }

        let staging_desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: desc.Format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        let mut staging: Option<ID3D11Texture2D> = None;
        device.CreateTexture2D(&staging_desc, None, Some(&mut staging))?;
        let staging = staging.unwrap();
        let t_staging = t0.elapsed().as_millis();
        context.CopyResource(&staging, &texture);
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        context.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
        let t_map = t0.elapsed().as_millis();
        let src = std::slice::from_raw_parts(
            mapped.pData as *const u8,
            mapped.RowPitch as usize * height as usize,
        );
        let out = bgra_to_rgba(
            src,
            mapped.RowPitch as usize,
            width as usize,
            height as usize,
        );
        context.Unmap(&staging, 0);
        tracing::info!(
            "DXGI 帧内 staging{t_staging} 映射{t_map} 转换{}ms",
            t0.elapsed().as_millis()
        );
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::bgra_to_rgba;

    #[test]
    fn swaps_channels_and_skips_row_padding() {
        // 2x2 BGRA，行距 12 字节（每行 8 字节像素 + 4 字节填充）
        let src = vec![
            1, 2, 3, 255, 11, 12, 13, 254, 0xAA, 0xAA, 0xAA, 0xAA, // row 0 + padding
            21, 22, 23, 253, 31, 32, 33, 252, 0xBB, 0xBB, 0xBB, 0xBB, // row 1 + padding
        ];
        let out = bgra_to_rgba(&src, 12, 2, 2);
        assert_eq!(
            out,
            vec![
                3, 2, 1, 255, 13, 12, 11, 254, //
                23, 22, 21, 253, 33, 32, 31, 252,
            ]
        );
    }

    #[test]
    fn tight_rows_round_trip() {
        let src = vec![10, 20, 30, 40];
        assert_eq!(bgra_to_rgba(&src, 4, 1, 1), vec![30, 20, 10, 40]);
    }
}
