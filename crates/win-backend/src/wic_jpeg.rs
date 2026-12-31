//! Native Windows Imaging Component (WIC) JPEG encoder.
//!
//! Converts tightly packed 32-bit BGRA capture buffers into standard JPEG
//! bytes (`FF D8 FF ... FF D9`) bounded by `MAX_MEDIA_PAYLOAD_LEN` (`16 MiB`)
//! using Windows' built-in `IWICImagingFactory` — zero third-party codec crates.

use helldive_protocol::traits::BackendError;

/// Default JPEG quality used for screen frames (`1..=100`).
pub const DEFAULT_JPEG_QUALITY: u8 = 82;

/// Returns `true` when `bytes` starts with a JPEG Start-Of-Image marker.
#[must_use]
pub fn is_jpeg_bytes(bytes: &[u8]) -> bool {
    bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF
}

/// Converts tightly packed 32-bit BGRA pixels into a 4-byte-aligned 24-bit BGR
/// scanline buffer suitable for WIC `WritePixels`.
pub fn bgra_to_aligned_bgr24(
    bgra: &[u8],
    width: u32,
    height: u32,
) -> Result<(Vec<u8>, u32), BackendError> {
    if width == 0 || height == 0 {
        return Err(BackendError {
            code: "empty_frame".to_owned(),
            message: "cannot JPEG-encode zero-sized frame".to_owned(),
        });
    }
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| BackendError {
            code: "frame_overflow".to_owned(),
            message: "frame dimensions overflow usize".to_owned(),
        })?;
    if bgra.len() != expected {
        return Err(BackendError {
            code: "invalid_bgra_len".to_owned(),
            message: format!("expected {expected} BGRA bytes, got {}", bgra.len()),
        });
    }

    let raw_stride = (width as usize)
        .checked_mul(3)
        .ok_or_else(|| BackendError {
            code: "frame_overflow".to_owned(),
            message: "frame row stride overflow".to_owned(),
        })?;
    let aligned_stride = (raw_stride + 3) & !3;
    let total = aligned_stride
        .checked_mul(height as usize)
        .ok_or_else(|| BackendError {
            code: "frame_overflow".to_owned(),
            message: "BGR buffer size overflow".to_owned(),
        })?;
    let mut bgr = vec![0u8; total];
    let src_stride = (width as usize) * 4;
    for y in 0..height as usize {
        let srow = y * src_stride;
        let drow = y * aligned_stride;
        for x in 0..width as usize {
            let si = srow + x * 4;
            let di = drow + x * 3;
            bgr[di] = bgra[si];
            bgr[di + 1] = bgra[si + 1];
            bgr[di + 2] = bgra[si + 2];
        }
    }
    let stride_u32 = u32::try_from(aligned_stride).map_err(|_| BackendError {
        code: "frame_overflow".to_owned(),
        message: "BGR row stride exceeds u32".to_owned(),
    })?;
    Ok((bgr, stride_u32))
}

/// Encodes a tightly packed BGRA buffer as JPEG using Windows Imaging Component.
#[cfg(windows)]
pub fn encode_bgra_to_jpeg(
    bgra: &[u8],
    width: u32,
    height: u32,
    quality: u8,
) -> Result<Vec<u8>, BackendError> {
    sys::encode_impl(bgra, width, height, quality)
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod sys {
    use helldive_protocol::media::MAX_MEDIA_PAYLOAD_LEN;
    use helldive_protocol::traits::BackendError;
    use windows::Win32::Foundation::{HGLOBAL, RPC_E_CHANGED_MODE, S_FALSE, S_OK};
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_ContainerFormatJpeg, GUID_WICPixelFormat24bppBGR,
        IWICImagingFactory, WICBitmapEncoderNoCache,
    };
    use windows::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal;
    use windows::Win32::System::Com::StructuredStorage::PROPBAG2;
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize, STATFLAG_NONAME, STATSTG, STREAM_SEEK_SET,
    };
    use windows::Win32::System::Variant::VARIANT;
    use windows::core::PWSTR;

    use super::{bgra_to_aligned_bgr24, is_jpeg_bytes};

    struct ComGuard {
        should_uninit: bool,
    }

    impl ComGuard {
        fn init_mta() -> Result<Self, BackendError> {
            // SAFETY: balanced by `Drop` only when `S_OK` or `S_FALSE` is returned.
            let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            if hr == S_OK || hr == S_FALSE {
                Ok(Self {
                    should_uninit: true,
                })
            } else if hr == RPC_E_CHANGED_MODE {
                Ok(Self {
                    should_uninit: false,
                })
            } else {
                Err(BackendError {
                    code: "com_init_failed".to_owned(),
                    message: format!("CoInitializeEx failed: {hr:?}"),
                })
            }
        }
    }

    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.should_uninit {
                // SAFETY: matches successful `CoInitializeEx` on this thread.
                unsafe {
                    CoUninitialize();
                }
            }
        }
    }

    fn wic_err(code: &str, err: impl std::fmt::Display) -> BackendError {
        BackendError {
            code: code.to_owned(),
            message: err.to_string(),
        }
    }

    pub(super) fn encode_impl(
        bgra: &[u8],
        width: u32,
        height: u32,
        quality: u8,
    ) -> Result<Vec<u8>, BackendError> {
        let (bgr, stride) = bgra_to_aligned_bgr24(bgra, width, height)?;
        let _com = ComGuard::init_mta()?;

        // SAFETY: COM is initialized on this thread; `CLSID_WICImagingFactory` is a standard OS component.
        let factory: IWICImagingFactory =
            unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
                .map_err(|e| wic_err("wic_factory_failed", e))?;

        let stream = unsafe { CreateStreamOnHGlobal(HGLOBAL::default(), true) }
            .map_err(|e| wic_err("wic_stream_failed", e))?;
        let encoder = unsafe { factory.CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null()) }
            .map_err(|e| wic_err("wic_encoder_failed", e))?;
        unsafe { encoder.Initialize(&stream, WICBitmapEncoderNoCache) }
            .map_err(|e| wic_err("wic_encoder_init_failed", e))?;

        let mut frame = None;
        let mut props = None;
        unsafe { encoder.CreateNewFrame(&mut frame, &mut props) }
            .map_err(|e| wic_err("wic_frame_create_failed", e))?;
        let frame = frame.ok_or_else(|| BackendError {
            code: "wic_frame_missing".to_owned(),
            message: "WIC CreateNewFrame returned null".to_owned(),
        })?;
        let props = props.ok_or_else(|| BackendError {
            code: "wic_props_missing".to_owned(),
            message: "WIC encoder property bag missing".to_owned(),
        })?;

        let mut name_utf16: Vec<u16> = "ImageQuality\0".encode_utf16().collect();
        let pb = PROPBAG2 {
            pstrName: PWSTR(name_utf16.as_mut_ptr()),
            ..Default::default()
        };
        let q_val = VARIANT::from((quality.clamp(1, 100) as f32) / 100.0);
        unsafe { props.Write(1, &pb, &q_val) }.map_err(|e| wic_err("wic_quality_failed", e))?;

        unsafe { frame.Initialize(&props) }.map_err(|e| wic_err("wic_frame_init_failed", e))?;
        unsafe { frame.SetSize(width, height) }.map_err(|e| wic_err("wic_size_failed", e))?;
        let mut fmt = GUID_WICPixelFormat24bppBGR;
        unsafe { frame.SetPixelFormat(&mut fmt) }.map_err(|e| wic_err("wic_format_failed", e))?;
        if fmt != GUID_WICPixelFormat24bppBGR {
            return Err(BackendError {
                code: "wic_format_unsupported".to_owned(),
                message: "WIC JPEG encoder refused 24bpp BGR pixel format".to_owned(),
            });
        }
        unsafe { frame.WritePixels(height, stride, &bgr) }
            .map_err(|e| wic_err("wic_write_failed", e))?;
        unsafe { frame.Commit() }.map_err(|e| wic_err("wic_frame_commit_failed", e))?;
        unsafe { encoder.Commit() }.map_err(|e| wic_err("wic_encoder_commit_failed", e))?;

        let mut stat = STATSTG::default();
        unsafe { stream.Stat(&mut stat, STATFLAG_NONAME) }
            .map_err(|e| wic_err("wic_stat_failed", e))?;
        let len = usize::try_from(stat.cbSize).map_err(|_| BackendError {
            code: "frame_too_large".to_owned(),
            message: "encoded JPEG exceeds addressable memory".to_owned(),
        })?;
        if len == 0 || len > MAX_MEDIA_PAYLOAD_LEN {
            return Err(BackendError {
                code: "frame_too_large".to_owned(),
                message: format!("encoded JPEG length {len} outside 1..={MAX_MEDIA_PAYLOAD_LEN}"),
            });
        }

        unsafe { stream.Seek(0, STREAM_SEEK_SET, None) }
            .map_err(|e| wic_err("wic_seek_failed", e))?;
        let mut out = vec![0u8; len];
        let mut read = 0u32;
        let hr = unsafe { stream.Read(out.as_mut_ptr().cast(), len as u32, Some(&mut read)) };
        if hr.is_err() {
            return Err(wic_err("wic_read_failed", hr.message()));
        }
        out.truncate(read as usize);
        if !is_jpeg_bytes(&out) {
            return Err(BackendError {
                code: "wic_invalid_jpeg".to_owned(),
                message: "WIC output did not start with JPEG SOI marker".to_owned(),
            });
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_bgra_to_aligned_bgr24_and_rejects_bad_lengths() {
        // 3 px wide -> raw stride 9 -> aligned stride 12.
        let bgra = vec![10, 20, 30, 255, 40, 50, 60, 255, 70, 80, 90, 255];
        let (bgr, stride) = bgra_to_aligned_bgr24(&bgra, 3, 1).expect("aligned");
        assert_eq!(stride, 12);
        assert_eq!(bgr.len(), 12);
        assert_eq!(&bgr[..9], &[10, 20, 30, 40, 50, 60, 70, 80, 90]);
        assert!(bgra_to_aligned_bgr24(&bgra, 0, 1).is_err());
        assert!(bgra_to_aligned_bgr24(&bgra[..4], 3, 1).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn wic_encodes_valid_jpeg_smaller_than_bmp() {
        let w = 64u32;
        let h = 48u32;
        let mut bgra = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                bgra[i] = if x < w / 2 { 34 } else { 20 };
                bgra[i + 1] = if y < h / 2 { 197 } else { 80 };
                bgra[i + 2] = 94;
                bgra[i + 3] = 255;
            }
        }
        let jpeg = encode_bgra_to_jpeg(&bgra, w, h, DEFAULT_JPEG_QUALITY).expect("jpeg");
        assert!(is_jpeg_bytes(&jpeg), "missing JPEG SOI marker");
        assert_eq!(&jpeg[jpeg.len() - 2..], &[0xFF, 0xD9], "missing JPEG EOI");
        let bmp = crate::capture::encode_bmp_rgb24(&bgra, w, h).expect("bmp");
        assert!(jpeg.len() < bmp.len(), "expected JPEG smaller than BMP");
    }
}
