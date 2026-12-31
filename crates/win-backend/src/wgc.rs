//! Windows.Graphics.Capture (WGC) + Direct3D11 single-frame grabber.
//!
//! Security & privacy invariants:
//! - Callers MUST pair grabbed frames with `helldive_privacy::occlusion`
//!   `reconcile_before_after` and WIC-JPEG encoding before sending anywhere.
//! - Windows 11 `IsBorderRequired` defaults to `true` unless the user explicitly
//!   opts in (`allow_borderless == true`).
//! - Gracefully returns an error on older Windows / headless VMs where WGC is
//!   unavailable so `Win32CaptureBackend` can fall back cleanly to GDI.

use helldive_protocol::traits::BackendError;

/// Strips Direct3D11 staging-texture `row_pitch` padding into a tightly packed
/// `width * height * 4` BGRA buffer with strict bounds checking.
pub fn pack_staged_bgra(
    src: &[u8],
    width: u32,
    height: u32,
    row_pitch: usize,
) -> Result<Vec<u8>, BackendError> {
    if width == 0 || height == 0 {
        return Err(BackendError {
            code: "empty_frame".to_owned(),
            message: "WGC frame had zero dimensions".to_owned(),
        });
    }
    let row_bytes = (width as usize)
        .checked_mul(4)
        .ok_or_else(|| BackendError {
            code: "frame_overflow".to_owned(),
            message: "WGC row width overflowed usize".to_owned(),
        })?;
    if row_pitch < row_bytes {
        return Err(BackendError {
            code: "invalid_row_pitch".to_owned(),
            message: format!("row_pitch ({row_pitch}) smaller than row_bytes ({row_bytes})"),
        });
    }
    let needed = row_pitch
        .checked_mul(height as usize - 1)
        .and_then(|v| v.checked_add(row_bytes))
        .ok_or_else(|| BackendError {
            code: "frame_overflow".to_owned(),
            message: "WGC staging buffer size overflowed".to_owned(),
        })?;
    if src.len() < needed {
        return Err(BackendError {
            code: "truncated_staging_buffer".to_owned(),
            message: format!("expected at least {needed} bytes, got {}", src.len()),
        });
    }
    let total = row_bytes
        .checked_mul(height as usize)
        .ok_or_else(|| BackendError {
            code: "frame_overflow".to_owned(),
            message: "WGC output size overflowed".to_owned(),
        })?;
    let mut out = Vec::with_capacity(total);
    for y in 0..height as usize {
        let start = y * row_pitch;
        out.extend_from_slice(&src[start..start + row_bytes]);
    }
    Ok(out)
}

/// Returns `true` when `Windows.Graphics.Capture` is supported on this OS/GPU.
#[cfg(windows)]
#[must_use]
pub fn is_wgc_supported() -> bool {
    sys::is_supported()
}

/// Returns `false` on non-Windows hosts.
#[cfg(not(windows))]
#[must_use]
pub const fn is_wgc_supported() -> bool {
    false
}

/// Captures one BGRA frame of `hwnd` via `Windows.Graphics.Capture` + D3D11.
#[cfg(windows)]
pub fn capture_hwnd_wgc_bgra(
    hwnd: isize,
    allow_borderless: bool,
) -> Result<(Vec<u8>, u32, u32), BackendError> {
    sys::capture_hwnd_impl(hwnd, allow_borderless)
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod sys {
    use std::thread;
    use std::time::{Duration, Instant};

    use helldive_protocol::traits::BackendError;
    use windows::Graphics::Capture::{
        Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
    };
    use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
    use windows::Graphics::DirectX::DirectXPixelFormat;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
    use windows::Win32::Graphics::Direct3D11::{
        D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ,
        D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
        D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
    };
    use windows::Win32::Graphics::Dxgi::IDXGIDevice;
    use windows::Win32::System::WinRT::Direct3D11::{
        CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
    };
    use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
    use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
    use windows::core::Interface;

    use super::pack_staged_bgra;

    struct WinRtGuard {
        uninit: bool,
    }

    impl WinRtGuard {
        fn init() -> Self {
            // SAFETY: balanced by `Drop` only on success (`S_OK` / `S_FALSE`).
            let hr = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
            Self { uninit: hr.is_ok() }
        }
    }

    impl Drop for WinRtGuard {
        fn drop(&mut self) {
            if self.uninit {
                // SAFETY: matches successful `RoInitialize`.
                unsafe {
                    RoUninitialize();
                }
            }
        }
    }

    fn err(code: &str, e: impl std::fmt::Display) -> BackendError {
        BackendError {
            code: code.to_owned(),
            message: e.to_string(),
        }
    }

    pub(super) fn is_supported() -> bool {
        let _rt = WinRtGuard::init();
        GraphicsCaptureSession::IsSupported().unwrap_or(false)
    }

    pub(super) fn capture_hwnd_impl(
        raw_hwnd: isize,
        allow_borderless: bool,
    ) -> Result<(Vec<u8>, u32, u32), BackendError> {
        let _rt = WinRtGuard::init();
        if !GraphicsCaptureSession::IsSupported().unwrap_or(false) {
            return Err(BackendError {
                code: "wgc_unsupported".to_owned(),
                message: "Windows.Graphics.Capture is not supported in this environment".to_owned(),
            });
        }

        let mut d3d_device: Option<ID3D11Device> = None;
        let mut d3d_context: Option<ID3D11DeviceContext> = None;
        // SAFETY: creates a BGRA-capable hardware D3D11 device for WGC interop.
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                windows::Win32::Foundation::HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut d3d_device),
                None,
                Some(&mut d3d_context),
            )
        }
        .map_err(|e| err("d3d11_device_failed", e))?;
        let d3d_device = d3d_device.ok_or_else(|| BackendError {
            code: "d3d11_device_missing".to_owned(),
            message: "D3D11CreateDevice returned null device".to_owned(),
        })?;
        let d3d_context = d3d_context.ok_or_else(|| BackendError {
            code: "d3d11_context_missing".to_owned(),
            message: "D3D11CreateDevice returned null context".to_owned(),
        })?;

        let dxgi: IDXGIDevice = d3d_device.cast().map_err(|e| err("dxgi_cast_failed", e))?;
        let inspectable = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi) }
            .map_err(|e| err("winrt_d3d_failed", e))?;
        let winrt_device: IDirect3DDevice = inspectable
            .cast()
            .map_err(|e| err("winrt_d3d_cast_failed", e))?;

        let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()
            .map_err(|e| err("wgc_interop_failed", e))?;
        let hwnd = HWND(raw_hwnd as *mut _);
        let item: GraphicsCaptureItem =
            unsafe { interop.CreateForWindow(hwnd) }.map_err(|e| err("wgc_item_failed", e))?;
        let size = item.Size().map_err(|e| err("wgc_size_failed", e))?;
        if size.Width <= 0 || size.Height <= 0 {
            return Err(BackendError {
                code: "empty_frame".to_owned(),
                message: "WGC capture item reported zero size".to_owned(),
            });
        }

        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &winrt_device,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            1,
            size,
        )
        .map_err(|e| err("wgc_pool_failed", e))?;
        let session = pool
            .CreateCaptureSession(&item)
            .map_err(|e| err("wgc_session_failed", e))?;
        if allow_borderless {
            let _ = session.SetIsBorderRequired(false);
        }
        session
            .StartCapture()
            .map_err(|e| err("wgc_start_failed", e))?;

        let deadline = Instant::now() + Duration::from_millis(1_500);
        let frame = loop {
            if let Ok(f) = pool.TryGetNextFrame() {
                break f;
            }
            if Instant::now() >= deadline {
                let _ = session.Close();
                let _ = pool.Close();
                return Err(BackendError {
                    code: "wgc_timeout".to_owned(),
                    message: "timed out waiting for first WGC frame".to_owned(),
                });
            }
            thread::sleep(Duration::from_millis(10));
        };

        let result = (|| -> Result<(Vec<u8>, u32, u32), BackendError> {
            let surface = frame.Surface().map_err(|e| err("wgc_surface_failed", e))?;
            let access: IDirect3DDxgiInterfaceAccess = surface
                .cast()
                .map_err(|e| err("wgc_surface_cast_failed", e))?;
            let tex: ID3D11Texture2D =
                unsafe { access.GetInterface() }.map_err(|e| err("wgc_texture_failed", e))?;
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            unsafe { tex.GetDesc(&mut desc) };
            let staging_desc = D3D11_TEXTURE2D_DESC {
                Usage: D3D11_USAGE_STAGING,
                BindFlags: 0,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                MiscFlags: 0,
                MipLevels: 1,
                ArraySize: 1,
                ..desc
            };
            let mut staging: Option<ID3D11Texture2D> = None;
            unsafe { d3d_device.CreateTexture2D(&staging_desc, None, Some(&mut staging)) }
                .map_err(|e| err("d3d11_staging_failed", e))?;
            let staging = staging.ok_or_else(|| BackendError {
                code: "d3d11_staging_missing".to_owned(),
                message: "CreateTexture2D returned null staging texture".to_owned(),
            })?;
            unsafe { d3d_context.CopyResource(&staging, &tex) };
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            unsafe { d3d_context.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped)) }
                .map_err(|e| err("d3d11_map_failed", e))?;
            let copy_res = (|| {
                let total_src = (mapped.RowPitch as usize)
                    .checked_mul(desc.Height as usize)
                    .ok_or_else(|| BackendError {
                        code: "frame_overflow".to_owned(),
                        message: "mapped texture size overflowed".to_owned(),
                    })?;
                // SAFETY: D3D11 guarantees `pData` spans `RowPitch * Height` bytes while mapped.
                let slice =
                    unsafe { std::slice::from_raw_parts(mapped.pData.cast::<u8>(), total_src) };
                pack_staged_bgra(slice, desc.Width, desc.Height, mapped.RowPitch as usize)
            })();
            unsafe { d3d_context.Unmap(&staging, 0) };
            Ok((copy_res?, desc.Width, desc.Height))
        })();

        let _ = frame.Close();
        let _ = session.Close();
        let _ = pool.Close();
        result
    }
}

#[cfg(test)]
mod tests {
    use super::pack_staged_bgra;

    #[test]
    fn packs_staged_bgra_stripping_row_pitch_and_rejects_short_buffers() {
        // 2x2 BGRA with row_pitch = 12 (8 pixel bytes + 4 padding bytes).
        let src = vec![
            1, 2, 3, 4, 5, 6, 7, 8, 99, 99, 99, 99, // row 0
            9, 10, 11, 12, 13, 14, 15, 16, // row 1 (no trailing pad required)
        ];
        let packed = pack_staged_bgra(&src, 2, 2, 12).expect("packed");
        assert_eq!(
            packed,
            vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]
        );
        assert!(pack_staged_bgra(&src, 2, 2, 4).is_err());
        assert!(pack_staged_bgra(&src[..10], 2, 2, 12).is_err());
        assert!(pack_staged_bgra(&src, 0, 2, 12).is_err());
    }
}
