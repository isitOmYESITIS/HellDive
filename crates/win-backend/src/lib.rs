//! Windows systems backend for HellDive (window discovery, GDI capture with
//! privacy masking, `EnumChildWindows` UI snapshots with password exclusion,
//! `Background`/`Drive` input execution, low-level hooks, kill-switch &
//! takeover state machines, and offline backend fakes).

#![forbid(unsafe_op_in_unsafe_fn)]
#![deny(unsafe_code)]

pub mod capture;
pub mod drive;
pub mod executor;
pub mod fakes;
pub mod hooks;
pub mod kill_switch;
pub mod uia;
pub mod winlist;

/// Tag stamped on synthetic `SendInput` events so low-level hooks never
/// mistake HellDive's own actions for user takeover.
pub const HELLDIVE_EVENT_TAG: usize = 0x4844_4956_455F_5441;

pub use capture::{
    Win32CaptureBackend, downscale_bgra, encode_bmp_rgb24, finalize_captured_buffer,
    mask_bgra_pixels, scale_mask_rects,
};
#[cfg(windows)]
pub use drive::release_all_win32;
pub use drive::{
    DRIVE_CHAR_PACE_MS, DRIVE_MAX_TYPE_CHARS, HeldInput, HeldMouseButton, HeldState,
    encode_utf16_units, validate_drive_type_text,
};
pub use executor::{
    ExecutorAction, MAX_WAIT_ACTION_MS, TargetIdentity, Win32InputBackend, parse_executor_action,
    parse_key_chord,
};
pub use fakes::{FakeAxBackend, FakeCaptureBackend, FakeHookBackend, FakeInputBackend};
#[cfg(windows)]
pub use hooks::Win32HookBackend;
pub use hooks::{HookConfig, HookRouter, VK_ESCAPE_CODE, VK_SPACE_CODE};
pub use kill_switch::{
    ESC_DOUBLE_TAP_WINDOW_MS, KillSwitchDetector, PointerTolerance, PttState, TakeoverDetector,
};
pub use uia::{
    MAX_AX_ELEMENTS, RawAxNode, Win32AxBackend, map_win32_class_role, sanitize_ax_snapshot,
};
#[cfg(windows)]
pub use winlist::enumerate_windows;
pub use winlist::{WindowInfo, detect_pid_reuse, filter_private_candidate};
