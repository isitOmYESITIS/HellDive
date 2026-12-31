//! Windows screen/window capture backed by Win32 GDI (`BitBlt` / `PrintWindow`),
//! fail-closed password-manager masking via `helldive_privacy::occlusion`,
//! conservative downscaling, and 24-bit BMP encoding.
//!
//! Note: Uses pure Win32 GDI via the already-pinned `windows-sys` crate (zero
//! extra COM dependencies). Hardware-accelerated WGC/D3D11 + WIC-JPEG can plug
//! into the exact same [`CaptureBackend`] trait later if approved.

use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use helldive_privacy::occlusion::{MaskResult, OcclusionConfig, Rect};
use helldive_protocol::media::{MAX_MEDIA_PAYLOAD_LEN, MediaFrame, MediaHeader, MediaKind};
use helldive_protocol::traits::{
    BackendError, BoxFuture, CaptureBackend, CaptureRequest, CapturedFrame,
};

/// Paints solid opaque black (`B=0, G=0, R=0, A=255`) over every pixel inside
/// each rectangle, clipping safely to `[0, width) x [0, height)`.
pub fn mask_bgra_pixels(buf: &mut [u8], width: u32, height: u32, rects: &[Rect]) {
    let w = i64::from(width);
    let h = i64::from(height);
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4));
    if expected != Some(buf.len()) || w == 0 || h == 0 {
        return;
    }

    for r in rects {
        if !r.is_valid() {
            continue;
        }
        let left = i64::from(r.left).clamp(0, w) as usize;
        let right = i64::from(r.right).clamp(0, w) as usize;
        let top = i64::from(r.top).clamp(0, h) as usize;
        let bottom = i64::from(r.bottom).clamp(0, h) as usize;
        if left >= right || top >= bottom {
            continue;
        }
        let stride = (width as usize) * 4;
        for y in top..bottom {
            let row = y * stride;
            for x in left..right {
                let idx = row + x * 4;
                buf[idx] = 0;
                buf[idx + 1] = 0;
                buf[idx + 2] = 0;
                buf[idx + 3] = 255;
            }
        }
    }
}

/// Projects mask rectangles from source coordinates into downscaled coordinates,
/// rounding outward (`floor` left/top, `ceil` right/bottom) so a thin sensitive
/// strip can never disappear between nearest-neighbor samples.
#[must_use]
pub fn scale_mask_rects(
    rects: &[Rect],
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
) -> Vec<Rect> {
    if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
        return Vec::new();
    }
    let sx = f64::from(dst_w) / f64::from(src_w);
    let sy = f64::from(dst_h) / f64::from(src_h);
    rects
        .iter()
        .filter(|r| r.is_valid())
        .map(|r| Rect {
            left: (f64::from(r.left) * sx).floor() as i32,
            top: (f64::from(r.top) * sy).floor() as i32,
            right: (f64::from(r.right) * sx).ceil() as i32,
            bottom: (f64::from(r.bottom) * sy).ceil() as i32,
        })
        .collect()
}

/// Downscales a tightly packed BGRA buffer to at most `max_width` using
/// nearest-neighbor sampling (never blurs black privacy masks into grey).
///
/// Returns `(pixels, out_width, out_height, scale)` where `scale = out_width / src_width`.
#[must_use]
pub fn downscale_bgra(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    max_width: u32,
) -> (Vec<u8>, u32, u32, f64) {
    let expected = (src_w as usize)
        .checked_mul(src_h as usize)
        .and_then(|px| px.checked_mul(4));
    if src_w == 0 || src_h == 0 || expected != Some(src.len()) {
        return (Vec::new(), 0, 0, 1.0);
    }
    if max_width == 0 || src_w <= max_width {
        return (src.to_vec(), src_w, src_h, 1.0);
    }

    let dst_w = max_width;
    let dst_h = ((u64::from(src_h) * u64::from(dst_w)) / u64::from(src_w)).max(1) as u32;
    let mut dst = vec![0u8; (dst_w as usize) * (dst_h as usize) * 4];
    let src_stride = (src_w as usize) * 4;
    let dst_stride = (dst_w as usize) * 4;

    for y in 0..dst_h {
        let sy = ((u64::from(y) * u64::from(src_h)) / u64::from(dst_h)) as usize;
        let src_row = sy * src_stride;
        let dst_row = (y as usize) * dst_stride;
        for x in 0..dst_w {
            let sx = ((u64::from(x) * u64::from(src_w)) / u64::from(dst_w)) as usize;
            let si = src_row + sx * 4;
            let di = dst_row + (x as usize) * 4;
            dst[di..di + 4].copy_from_slice(&src[si..si + 4]);
        }
    }

    let scale = f64::from(dst_w) / f64::from(src_w);
    (dst, dst_w, dst_h, scale)
}

/// Encodes a top-down BGRA pixel buffer as an uncompressed 24-bit Windows BMP,
/// verifying the result fits inside [`MAX_MEDIA_PAYLOAD_LEN`].
pub fn encode_bmp_rgb24(bgra: &[u8], width: u32, height: u32) -> Result<Vec<u8>, BackendError> {
    if width == 0 || height == 0 {
        return Err(BackendError {
            code: "invalid_dimensions".to_owned(),
            message: "capture dimensions must be positive".to_owned(),
        });
    }
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| BackendError {
            code: "dimension_overflow".to_owned(),
            message: "capture buffer size overflow".to_owned(),
        })?;
    if bgra.len() != expected {
        return Err(BackendError {
            code: "buffer_size_mismatch".to_owned(),
            message: format!("expected {expected} BGRA bytes, got {}", bgra.len()),
        });
    }

    let row_bytes = (width as usize)
        .checked_mul(3)
        .ok_or_else(|| BackendError {
            code: "dimension_overflow".to_owned(),
            message: "BMP row byte width overflow".to_owned(),
        })?;
    let row_stride = (row_bytes + 3) & !3;
    let pixel_bytes = row_stride
        .checked_mul(height as usize)
        .ok_or_else(|| BackendError {
            code: "dimension_overflow".to_owned(),
            message: "BMP pixel buffer overflow".to_owned(),
        })?;
    let total_size = 54usize
        .checked_add(pixel_bytes)
        .ok_or_else(|| BackendError {
            code: "dimension_overflow".to_owned(),
            message: "BMP file size overflow".to_owned(),
        })?;
    if total_size > MAX_MEDIA_PAYLOAD_LEN || total_size > u32::MAX as usize {
        return Err(BackendError {
            code: "frame_too_large".to_owned(),
            message: format!(
                "encoded BMP ({total_size} bytes) exceeds max payload ({MAX_MEDIA_PAYLOAD_LEN} bytes)"
            ),
        });
    }

    let mut out = vec![0u8; total_size];
    // BITMAPFILEHEADER (14 bytes)
    out[0..2].copy_from_slice(b"BM");
    out[2..6].copy_from_slice(&(total_size as u32).to_le_bytes());
    out[10..14].copy_from_slice(&54u32.to_le_bytes());
    // BITMAPINFOHEADER (40 bytes)
    out[14..18].copy_from_slice(&40u32.to_le_bytes());
    out[18..22].copy_from_slice(&(width as i32).to_le_bytes());
    out[22..26].copy_from_slice(&(height as i32).to_le_bytes());
    out[26..28].copy_from_slice(&1u16.to_le_bytes()); // planes
    out[28..30].copy_from_slice(&24u16.to_le_bytes()); // 24-bit BGR
    out[34..38].copy_from_slice(&(pixel_bytes as u32).to_le_bytes());

    let src_stride = (width as usize) * 4;
    for y in 0..height as usize {
        // BMP rows are stored bottom-up when biHeight is positive.
        let src_row = (height as usize - 1 - y) * src_stride;
        let dst_row = 54 + y * row_stride;
        for x in 0..width as usize {
            let si = src_row + x * 4;
            let di = dst_row + x * 3;
            out[di] = bgra[si];
            out[di + 1] = bgra[si + 1];
            out[di + 2] = bgra[si + 2];
        }
    }

    Ok(out)
}

/// Applies masking, conservative downscaling, mask re-projection, and BMP
/// encoding to a grabbed BGRA buffer.
pub fn finalize_captured_buffer(
    mut bgra: Vec<u8>,
    width: u32,
    height: u32,
    mask_result: MaskResult,
    max_width: u32,
    seq: u32,
) -> Result<CapturedFrame, BackendError> {
    let rects = match mask_result {
        MaskResult::Mask(r) => r,
        MaskResult::DropFrame => {
            return Err(BackendError {
                code: "frame_dropped_privacy".to_owned(),
                message: "frame dropped because sensitive window bounds could not be verified"
                    .to_owned(),
            });
        }
    };

    mask_bgra_pixels(&mut bgra, width, height, &rects);
    let (mut scaled, out_w, out_h, scale) = downscale_bgra(&bgra, width, height, max_width);
    if out_w == 0 || out_h == 0 {
        return Err(BackendError {
            code: "empty_frame".to_owned(),
            message: "captured frame had zero size".to_owned(),
        });
    }
    if out_w != width || out_h != height {
        let scaled_rects = scale_mask_rects(&rects, width, height, out_w, out_h);
        mask_bgra_pixels(&mut scaled, out_w, out_h, &scaled_rects);
    }

    let bmp = encode_bmp_rgb24(&scaled, out_w, out_h)?;
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);
    let header = MediaHeader::new(MediaKind::ScreenFrame, ts, seq).map_err(|e| BackendError {
        code: "media_header_error".to_owned(),
        message: e.to_string(),
    })?;

    Ok(CapturedFrame {
        frame: MediaFrame::new(header, bmp),
        width: out_w,
        height: out_h,
        scale,
        frames_held: false,
    })
}

/// Applies masking, conservative downscaling, mask re-projection, and native
/// Windows WIC-JPEG encoding (`image/jpeg`) to a grabbed BGRA buffer.
#[cfg(windows)]
pub fn finalize_captured_buffer_jpeg(
    mut bgra: Vec<u8>,
    width: u32,
    height: u32,
    mask_result: MaskResult,
    max_width: u32,
    seq: u32,
    quality: u8,
) -> Result<CapturedFrame, BackendError> {
    let rects = match mask_result {
        MaskResult::Mask(r) => r,
        MaskResult::DropFrame => {
            return Err(BackendError {
                code: "frame_dropped_privacy".to_owned(),
                message: "frame dropped because sensitive window bounds could not be verified"
                    .to_owned(),
            });
        }
    };

    mask_bgra_pixels(&mut bgra, width, height, &rects);
    let (mut scaled, out_w, out_h, scale) = downscale_bgra(&bgra, width, height, max_width);
    if out_w == 0 || out_h == 0 {
        return Err(BackendError {
            code: "empty_frame".to_owned(),
            message: "captured frame had zero size".to_owned(),
        });
    }
    if out_w != width || out_h != height {
        let scaled_rects = scale_mask_rects(&rects, width, height, out_w, out_h);
        mask_bgra_pixels(&mut scaled, out_w, out_h, &scaled_rects);
    }

    let jpeg = crate::wic_jpeg::encode_bgra_to_jpeg(&scaled, out_w, out_h, quality)?;
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);
    let header = MediaHeader::new(MediaKind::ScreenFrame, ts, seq).map_err(|e| BackendError {
        code: "media_header_error".to_owned(),
        message: e.to_string(),
    })?;

    Ok(CapturedFrame {
        frame: MediaFrame::new(header, jpeg),
        width: out_w,
        height: out_h,
        scale,
        frames_held: false,
    })
}

/// Real Windows capture backend enforcing `helldive_privacy::occlusion`
/// before-and-after window reconciliation. Encodes frames as WIC-JPEG by
/// default and optionally prefers `Windows.Graphics.Capture` for Private apps.
#[derive(Debug, Default)]
pub struct Win32CaptureBackend {
    occlusion: OcclusionConfig,
    use_wgc: bool,
    allow_borderless: bool,
    seq: AtomicU32,
}

impl Win32CaptureBackend {
    #[must_use]
    pub fn new(occlusion: OcclusionConfig) -> Self {
        Self {
            occlusion,
            use_wgc: false,
            allow_borderless: false,
            seq: AtomicU32::new(1),
        }
    }

    /// Enables `Windows.Graphics.Capture` + D3D11 for Private window capture
    /// with automatic fallback to GDI `PrintWindow` when unavailable.
    #[must_use]
    pub fn with_wgc(occlusion: OcclusionConfig, allow_borderless: bool) -> Self {
        Self {
            occlusion,
            use_wgc: true,
            allow_borderless,
            seq: AtomicU32::new(1),
        }
    }

    fn next_seq(&self) -> u32 {
        self.seq.fetch_add(1, Ordering::Relaxed)
    }
}

#[cfg(windows)]
impl CaptureBackend for Win32CaptureBackend {
    fn capture<'a>(
        &'a self,
        req: &'a CaptureRequest,
    ) -> BoxFuture<'a, Result<CapturedFrame, BackendError>> {
        let seq = self.next_seq();
        let occlusion = self.occlusion.clone();
        let use_wgc = self.use_wgc;
        let allow_borderless = self.allow_borderless;
        let req = req.clone();
        Box::pin(async move { sys::capture_impl(&req, &occlusion, seq, use_wgc, allow_borderless) })
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod sys {
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::ptr;

    use helldive_privacy::occlusion::{
        OcclusionConfig, Rect, WindowSnapshot, reconcile_before_after,
    };
    use helldive_protocol::session::Capture;
    use helldive_protocol::traits::{BackendError, CaptureRequest, CapturedFrame};
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, RECT};
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
    };
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleDC, CreateDIBSection,
        DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, GetDC, HBITMAP, HDC, HGDIOBJ, ReleaseDC,
        SRCCOPY, SelectObject,
    };
    use windows_sys::Win32::Storage::Xps::PrintWindow;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GWL_EXSTYLE, GetSystemMetrics, GetWindowDisplayAffinity, GetWindowLongW,
        GetWindowRect, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
        IsWindowVisible, PW_RENDERFULLCONTENT, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
        SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, WDA_EXCLUDEFROMCAPTURE, WS_EX_LAYERED,
        WS_EX_TRANSPARENT,
    };

    use super::finalize_captured_buffer_jpeg;
    use crate::wic_jpeg::DEFAULT_JPEG_QUALITY;
    use crate::winlist::{diagnose_private_no_match, enumerate_windows, filter_private_candidate};

    struct OwnedHandle(HANDLE);
    impl Drop for OwnedHandle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: exclusive owner of the process handle.
                unsafe {
                    let _ = CloseHandle(self.0);
                }
            }
        }
    }

    struct OwnedScreenDc(HDC);
    impl Drop for OwnedScreenDc {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: acquired via `GetDC(null)`.
                unsafe {
                    let _ = ReleaseDC(ptr::null_mut(), self.0);
                }
            }
        }
    }

    struct OwnedMemDc(HDC);
    impl Drop for OwnedMemDc {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: acquired via `CreateCompatibleDC`.
                unsafe {
                    let _ = DeleteDC(self.0);
                }
            }
        }
    }

    struct OwnedBitmap(HBITMAP);
    impl Drop for OwnedBitmap {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: acquired via `CreateDIBSection`.
                unsafe {
                    let _ = DeleteObject(self.0 as HGDIOBJ);
                }
            }
        }
    }

    fn read_exe_name(pid: u32) -> Option<String> {
        if pid == 0 {
            return None;
        }
        // SAFETY: read-only process metadata query.
        let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if raw.is_null() {
            return None;
        }
        let handle = OwnedHandle(raw);
        let mut buf = vec![0u16; 1024];
        let mut len = buf.len() as u32;
        // SAFETY: `len` matches `buf` capacity in UTF-16 code units.
        let ok = unsafe { QueryFullProcessImageNameW(handle.0, 0, buf.as_mut_ptr(), &mut len) };
        if ok == 0 || len == 0 {
            return None;
        }
        let full = String::from_utf16_lossy(&buf[..len as usize]);
        Some(full.rsplit(['\\', '/']).next().unwrap_or(&full).to_owned())
    }

    fn read_title(hwnd: HWND) -> Option<String> {
        // SAFETY: queries title length for a valid HWND.
        let len = unsafe { GetWindowTextLengthW(hwnd) };
        if len <= 0 {
            return Some(String::new());
        }
        let mut buf = vec![0u16; (len as usize).saturating_add(1)];
        // SAFETY: buffer length matches `buf.len() as i32`.
        let copied = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        if copied <= 0 {
            return None;
        }
        Some(String::from_utf16_lossy(&buf[..copied as usize]))
    }

    unsafe extern "system" fn snapshot_cb(hwnd: HWND, lparam: LPARAM) -> i32 {
        // SAFETY: `lparam` points to the live `Vec<WindowSnapshot>`.
        let list = unsafe { &mut *(lparam as *mut Vec<WindowSnapshot>) };
        // SAFETY: standard Win32 window state queries.
        let is_visible = unsafe { IsWindowVisible(hwnd) } != 0;
        if !is_visible {
            return 1;
        }
        let is_minimized = unsafe { IsIconic(hwnd) } != 0;

        let mut cloaked_val = 0u32;
        let is_cloaked = unsafe {
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED as u32,
                (&mut cloaked_val as *mut u32).cast::<c_void>(),
                size_of::<u32>() as u32,
            )
        } == 0
            && cloaked_val != 0;

        let mut rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let got_ext = unsafe {
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS as u32,
                (&mut rc as *mut RECT).cast::<c_void>(),
                size_of::<RECT>() as u32,
            )
        } == 0;
        let got_rect = if got_ext {
            true
        } else {
            unsafe { GetWindowRect(hwnd, &mut rc) != 0 }
        };
        let bounds = got_rect.then_some(Rect {
            left: rc.left,
            top: rc.top,
            right: rc.right,
            bottom: rc.bottom,
        });

        let ex_style = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32;
        let is_layered = (ex_style & WS_EX_LAYERED) != 0;
        let is_click_through_overlay = is_layered && (ex_style & WS_EX_TRANSPARENT) != 0;

        let mut affinity = 0u32;
        let is_excluded_from_capture = unsafe { GetWindowDisplayAffinity(hwnd, &mut affinity) }
            != 0
            && affinity == WDA_EXCLUDEFROMCAPTURE;

        let mut pid = 0u32;
        unsafe {
            let _ = GetWindowThreadProcessId(hwnd, &mut pid);
        }

        list.push(WindowSnapshot {
            hwnd: hwnd as u64,
            exe_name: read_exe_name(pid),
            title: read_title(hwnd),
            bounds,
            is_visible,
            is_minimized,
            is_cloaked,
            is_click_through_overlay,
            is_excluded_from_capture,
            is_opaque_confirmed: !is_layered,
        });
        1
    }

    fn snapshot_windows_z_order() -> Result<Vec<WindowSnapshot>, BackendError> {
        let mut list: Vec<WindowSnapshot> = Vec::new();
        // SAFETY: `list` outlives synchronous `EnumWindows`.
        let ok = unsafe {
            EnumWindows(
                Some(snapshot_cb),
                (&mut list as *mut Vec<WindowSnapshot>) as LPARAM,
            )
        };
        if ok == 0 {
            return Err(BackendError {
                code: "enum_windows_failed".to_owned(),
                message: "Win32 EnumWindows failed during capture privacy check".to_owned(),
            });
        }
        Ok(list)
    }

    fn create_top_down_dib(
        mem_dc: HDC,
        width: u32,
        height: u32,
    ) -> Result<(OwnedBitmap, *mut u8), BackendError> {
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                // Negative height requests top-down BGRA rows.
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [windows_sys::Win32::Graphics::Gdi::RGBQUAD {
                rgbBlue: 0,
                rgbGreen: 0,
                rgbRed: 0,
                rgbReserved: 0,
            }],
        };
        let mut bits: *mut c_void = ptr::null_mut();
        // SAFETY: `bmi` and `bits` are valid stack locals for a positive `width x height` DIB.
        let bmp = unsafe {
            CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0)
        };
        if bmp.is_null() || bits.is_null() {
            return Err(BackendError {
                code: "capture_dib_failed".to_owned(),
                message: "CreateDIBSection failed (session locked or out of GDI memory)".to_owned(),
            });
        }
        Ok((OwnedBitmap(bmp), bits.cast::<u8>()))
    }

    fn copy_dib_bytes(bits: *mut u8, width: u32, height: u32) -> Vec<u8> {
        let len = (width as usize) * (height as usize) * 4;
        // SAFETY: `GdiFlush()` completed and the DIB section owns `len` contiguous bytes.
        let slice = unsafe { std::slice::from_raw_parts(bits, len) };
        slice.to_vec()
    }

    fn shift_rects_to_origin(rects: &[Rect], origin_x: i32, origin_y: i32) -> Vec<Rect> {
        rects
            .iter()
            .map(|r| Rect {
                left: r.left.saturating_sub(origin_x),
                top: r.top.saturating_sub(origin_y),
                right: r.right.saturating_sub(origin_x),
                bottom: r.bottom.saturating_sub(origin_y),
            })
            .collect()
    }

    pub(super) fn capture_impl(
        req: &CaptureRequest,
        occlusion: &OcclusionConfig,
        seq: u32,
        use_wgc: bool,
        allow_borderless: bool,
    ) -> Result<CapturedFrame, BackendError> {
        match req.capture {
            Capture::Screen => capture_screen(req.max_width, occlusion, seq),
            Capture::App => capture_app(
                req.target_app.as_deref(),
                req.max_width,
                occlusion,
                seq,
                use_wgc,
                allow_borderless,
            ),
        }
    }

    fn capture_screen(
        max_width: u32,
        occlusion: &OcclusionConfig,
        seq: u32,
    ) -> Result<CapturedFrame, BackendError> {
        // SAFETY: queries virtual desktop bounds via Win32 system metrics.
        let left = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) };
        let top = unsafe { GetSystemMetrics(SM_YVIRTUALSCREEN) };
        let w = unsafe { GetSystemMetrics(SM_CXVIRTUALSCREEN) };
        let h = unsafe { GetSystemMetrics(SM_CYVIRTUALSCREEN) };
        if w <= 0 || h <= 0 {
            return Err(BackendError {
                code: "capture_unavailable".to_owned(),
                message: "virtual screen has zero dimensions (Session 0 or disconnected desktop)"
                    .to_owned(),
            });
        }
        let width = w as u32;
        let height = h as u32;
        let frame_rect = Rect {
            left,
            top,
            right: left.saturating_add(w),
            bottom: top.saturating_add(h),
        };

        let before = snapshot_windows_z_order()?;
        // SAFETY: acquires desktop screen DC and compatible memory DC.
        let screen_dc = OwnedScreenDc(unsafe { GetDC(ptr::null_mut()) });
        if screen_dc.0.is_null() {
            return Err(BackendError {
                code: "capture_unavailable".to_owned(),
                message: "GetDC(NULL) failed (desktop unavailable or locked)".to_owned(),
            });
        }
        let mem_dc = OwnedMemDc(unsafe { CreateCompatibleDC(screen_dc.0) });
        if mem_dc.0.is_null() {
            return Err(BackendError {
                code: "capture_dc_failed".to_owned(),
                message: "CreateCompatibleDC failed".to_owned(),
            });
        }
        let (bmp, bits) = create_top_down_dib(mem_dc.0, width, height)?;
        // SAFETY: selects DIB into memory DC, restores previous object before drop.
        let prev = unsafe { SelectObject(mem_dc.0, bmp.0 as HGDIOBJ) };
        let blt_ok = unsafe { BitBlt(mem_dc.0, 0, 0, w, h, screen_dc.0, left, top, SRCCOPY) };
        unsafe {
            let _ = GdiFlush();
        }
        let bytes = (blt_ok != 0).then(|| copy_dib_bytes(bits, width, height));
        unsafe {
            let _ = SelectObject(mem_dc.0, prev);
        }
        let bgra = bytes.ok_or_else(|| BackendError {
            code: "capture_blt_failed".to_owned(),
            message: "BitBlt failed (desktop locked or access denied)".to_owned(),
        })?;
        let after = snapshot_windows_z_order()?;

        let reconciled = match reconcile_before_after(&before, &after, frame_rect, occlusion) {
            helldive_privacy::occlusion::MaskResult::Mask(r) => {
                helldive_privacy::occlusion::MaskResult::Mask(shift_rects_to_origin(&r, left, top))
            }
            helldive_privacy::occlusion::MaskResult::DropFrame => {
                helldive_privacy::occlusion::MaskResult::DropFrame
            }
        };
        finalize_captured_buffer_jpeg(
            bgra,
            width,
            height,
            reconciled,
            max_width,
            seq,
            DEFAULT_JPEG_QUALITY,
        )
    }

    fn capture_app(
        target_app: Option<&str>,
        max_width: u32,
        occlusion: &OcclusionConfig,
        seq: u32,
        use_wgc: bool,
        allow_borderless: bool,
    ) -> Result<CapturedFrame, BackendError> {
        let needle = target_app
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| BackendError {
                code: "missing_target_app".to_owned(),
                message: "Private app capture requires a target app name".to_owned(),
            })?
            .to_ascii_lowercase();

        let windows = enumerate_windows()?;
        let Some(target) = windows
            .iter()
            .find(|w| {
                w.exe.to_ascii_lowercase() == needle
                    || w.exe.to_ascii_lowercase().contains(&needle)
                    || w.title.to_ascii_lowercase().contains(&needle)
            })
            .cloned()
        else {
            return Err(BackendError {
                code: "target_not_found".to_owned(),
                message: diagnose_private_no_match(&windows, &needle),
            });
        };

        if let Err(reason) = filter_private_candidate(&target) {
            return Err(BackendError {
                code: "target_ineligible".to_owned(),
                message: reason.to_owned(),
            });
        }
        let hwnd = target.hwnd as HWND;
        // SAFETY: checks iconic (minimized) state on the live HWND.
        if unsafe { IsIconic(hwnd) } != 0 {
            return Err(BackendError {
                code: "target_minimized".to_owned(),
                message: "target window is minimized".to_owned(),
            });
        }
        let w = target.width_px();
        let h = target.height_px();
        let frame_rect = Rect {
            left: target.bounds[0],
            top: target.bounds[1],
            right: target.bounds[2],
            bottom: target.bounds[3],
        };
        if w <= 0 || h <= 0 {
            return Err(BackendError {
                code: "target_zero_size".to_owned(),
                message: "target window has zero size".to_owned(),
            });
        }
        let width = w as u32;
        let height = h as u32;

        let before = snapshot_windows_z_order()?;
        let wgc_frame = if use_wgc {
            crate::wgc::capture_hwnd_wgc_bgra(target.hwnd, allow_borderless)
                .ok()
                .filter(|(_, ww, wh)| ww.abs_diff(width) <= 8 && wh.abs_diff(height) <= 8)
        } else {
            None
        };
        let (bgra, width, height) = if let Some(pair) = wgc_frame {
            pair
        } else {
            let screen_dc = OwnedScreenDc(unsafe { GetDC(ptr::null_mut()) });
            if screen_dc.0.is_null() {
                return Err(BackendError {
                    code: "capture_unavailable".to_owned(),
                    message: "GetDC(NULL) failed".to_owned(),
                });
            }
            let mem_dc = OwnedMemDc(unsafe { CreateCompatibleDC(screen_dc.0) });
            if mem_dc.0.is_null() {
                return Err(BackendError {
                    code: "capture_dc_failed".to_owned(),
                    message: "CreateCompatibleDC failed".to_owned(),
                });
            }
            let (bmp, bits) = create_top_down_dib(mem_dc.0, width, height)?;
            let prev = unsafe { SelectObject(mem_dc.0, bmp.0 as HGDIOBJ) };
            // Use PrintWindow only (never fall back to desktop BitBlt which could leak overlapping windows).
            let printed = unsafe { PrintWindow(hwnd, mem_dc.0, PW_RENDERFULLCONTENT) };
            unsafe {
                let _ = GdiFlush();
            }
            let bytes = (printed != 0).then(|| copy_dib_bytes(bits, width, height));
            unsafe {
                let _ = SelectObject(mem_dc.0, prev);
            }
            let bgra = bytes.ok_or_else(|| BackendError {
                code: "print_window_failed".to_owned(),
                message: "PrintWindow failed to render the target window".to_owned(),
            })?;
            (bgra, width, height)
        };
        let after = snapshot_windows_z_order()?;

        let reconciled = match reconcile_before_after(&before, &after, frame_rect, occlusion) {
            helldive_privacy::occlusion::MaskResult::Mask(r) => {
                helldive_privacy::occlusion::MaskResult::Mask(shift_rects_to_origin(
                    &r,
                    frame_rect.left,
                    frame_rect.top,
                ))
            }
            helldive_privacy::occlusion::MaskResult::DropFrame => {
                helldive_privacy::occlusion::MaskResult::DropFrame
            }
        };
        finalize_captured_buffer_jpeg(
            bgra,
            width,
            height,
            reconciled,
            max_width,
            seq,
            DEFAULT_JPEG_QUALITY,
        )
    }
}

#[cfg(test)]
mod tests {
    use helldive_privacy::occlusion::{MaskResult, Rect};

    use super::{
        downscale_bgra, encode_bmp_rgb24, finalize_captured_buffer, mask_bgra_pixels,
        scale_mask_rects,
    };

    #[test]
    fn masks_pixels_downscales_conservatively_and_encodes_valid_bmp() {
        // 4x2 BGRA image initialized to bright green (B=0, G=255, R=0, A=255).
        let mut bgra = vec![0u8; 4 * 2 * 4];
        for px in bgra.as_chunks_mut::<4>().0 {
            px[1] = 255;
            px[3] = 255;
        }
        let mask = Rect {
            left: 1,
            top: 0,
            right: 3,
            bottom: 1,
        };
        mask_bgra_pixels(&mut bgra, 4, 2, &[mask]);
        // Pixel (1,0) is black, pixel (0,0) stays green.
        assert_eq!(&bgra[4..8], &[0, 0, 0, 255]);
        assert_eq!(&bgra[0..4], &[0, 255, 0, 255]);

        // Downscale 4x2 -> 2x1 and verify outward mask projection.
        let (scaled, w, h, scale) = downscale_bgra(&bgra, 4, 2, 2);
        assert_eq!((w, h), (2, 1));
        assert!((scale - 0.5).abs() < 1e-6);
        assert_eq!(scaled.len(), 8);
        let projected = scale_mask_rects(&[mask], 4, 2, 2, 1);
        assert_eq!(
            projected,
            vec![Rect {
                left: 0,
                top: 0,
                right: 2,
                bottom: 1,
            }]
        );

        let bmp = encode_bmp_rgb24(&bgra, 4, 2).expect("bmp");
        assert_eq!(&bmp[0..2], b"BM");
        assert_eq!(u32::from_le_bytes(bmp[10..14].try_into().unwrap()), 54);
        assert_eq!(i32::from_le_bytes(bmp[18..22].try_into().unwrap()), 4);
        assert_eq!(i32::from_le_bytes(bmp[22..26].try_into().unwrap()), 2);
        assert_eq!(u16::from_le_bytes(bmp[28..30].try_into().unwrap()), 24);
    }

    #[test]
    fn finalize_drops_frame_on_uncertain_privacy_and_masks_before_encode() {
        let bgra = vec![200u8; 4 * 4 * 4];
        let dropped = finalize_captured_buffer(bgra.clone(), 4, 4, MaskResult::DropFrame, 1280, 1);
        assert!(dropped.is_err());

        let masked = finalize_captured_buffer(
            bgra,
            4,
            4,
            MaskResult::Mask(vec![Rect {
                left: 0,
                top: 0,
                right: 4,
                bottom: 4,
            }]),
            2,
            9,
        )
        .expect("masked frame");
        assert_eq!((masked.width, masked.height), (2, 2));
        assert_eq!(masked.frame.header.seq, 9);
        // Every pixel byte after the 54-byte header is black (0).
        assert!(masked.frame.payload[54..].iter().all(|&b| b == 0));
    }
}
