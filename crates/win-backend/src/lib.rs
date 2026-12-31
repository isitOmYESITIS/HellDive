//! Windows systems backend for HellDive (window discovery, GDI capture with
//! privacy masking, `EnumChildWindows` UI snapshots with password exclusion,
//! `Background`/`Drive` input execution, low-level hooks, kill-switch &
//! takeover state machines, and offline backend fakes).

#![forbid(unsafe_op_in_unsafe_fn)]
#![deny(unsafe_code)]

pub mod capture;
pub mod dpi_awareness;
pub mod drive;
pub mod executor;
pub mod fakes;
pub mod hooks;
pub mod kill_switch;
pub mod uia;
pub mod uia_com;
pub mod wgc;
pub mod wic_jpeg;
pub mod winlist;

/// Tag stamped on synthetic `SendInput` events so low-level hooks never
/// mistake HellDive's own actions for user takeover.
pub const HELLDIVE_EVENT_TAG: usize = 0x4844_4956_455F_5441;

#[cfg(windows)]
pub use capture::finalize_captured_buffer_jpeg;
pub use capture::{
    Win32CaptureBackend, downscale_bgra, encode_bmp_rgb24, finalize_captured_buffer,
    mask_bgra_pixels, scale_mask_rects,
};
#[cfg(windows)]
pub use dpi_awareness::DisplayChangeWatcher;
pub use dpi_awareness::enable_per_monitor_dpi_v2;
#[cfg(windows)]
pub use drive::release_all_win32;
pub use drive::{
    DRIVE_CHAR_PACE_MS, DRIVE_MAX_TYPE_CHARS, HeldInput, HeldMouseButton, HeldState, KeyScan,
    TypeAbortReason, check_type_abort, decode_vk_key_scan, encode_utf16_units,
    validate_drive_type_text,
};
pub use executor::{
    DriveAbortGuards, ExecutorAction, MAX_WAIT_ACTION_MS, TargetIdentity, Win32InputBackend,
    normalize_virtual_desktop_coord, parse_executor_action, parse_key_chord,
};
pub use fakes::{FakeAxBackend, FakeCaptureBackend, FakeHookBackend, FakeInputBackend};
#[cfg(windows)]
pub use hooks::Win32HookBackend;
pub use hooks::{HookConfig, HookRouter, VK_ESCAPE_CODE, VK_SPACE_CODE, uipi_warning};
pub use kill_switch::{
    ESC_DOUBLE_TAP_WINDOW_MS, KillSwitchDetector, PointerTolerance, PttState, TakeoverDetector,
};
pub use uia::{
    MAX_AX_ELEMENTS, RawAxNode, Win32AxBackend, map_win32_class_role, sanitize_ax_snapshot,
};
pub use uia_com::Win32UiaComBackend;
#[cfg(windows)]
pub use uia_com::{
    UiaBackgroundAction, is_browser_password_focused, uia_perform_background_action,
    uia_perform_background_action_checked,
};
#[cfg(windows)]
pub use wgc::capture_hwnd_wgc_bgra;
pub use wgc::{is_wgc_supported, pack_staged_bgra};
#[cfg(windows)]
pub use wic_jpeg::encode_bgra_to_jpeg;
pub use wic_jpeg::{DEFAULT_JPEG_QUALITY, bgra_to_aligned_bgr24, is_jpeg_bytes};
pub use winlist::{
    VirtualDisplayBounds, WindowInfo, detect_pid_reuse, diagnose_private_no_match,
    filter_private_candidate,
};
#[cfg(windows)]
pub use winlist::{
    check_stale_target, enumerate_windows, is_foreground_window_elevated, query_virtual_screen,
    window_owner_at_point,
};
