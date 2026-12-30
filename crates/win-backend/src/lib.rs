//! Windows systems backend for HellDive (window discovery, kill-switch &
//! takeover state machines, and offline backend fakes).
//!
//! Real WGC/D3D11 capture, UI Automation, `Background`/`Drive` input, and
//! low-level hooks plug into the exact `helldive-protocol` trait seams
//! implemented by [`fakes`] here.

#![forbid(unsafe_op_in_unsafe_fn)]
#![deny(unsafe_code)]

pub mod drive;
pub mod fakes;
pub mod hooks;
pub mod kill_switch;
pub mod winlist;

/// Tag stamped on synthetic `SendInput` events so low-level hooks never
/// mistake HellDive's own actions for user takeover.
pub const HELLDIVE_EVENT_TAG: usize = 0x4844_4956_455F_5441;

#[cfg(windows)]
pub use drive::release_all_win32;
pub use drive::{
    DRIVE_CHAR_PACE_MS, DRIVE_MAX_TYPE_CHARS, HeldInput, HeldMouseButton, HeldState,
    encode_utf16_units, validate_drive_type_text,
};
pub use fakes::{FakeAxBackend, FakeCaptureBackend, FakeHookBackend, FakeInputBackend};
#[cfg(windows)]
pub use hooks::Win32HookBackend;
pub use hooks::{HookConfig, HookRouter, VK_ESCAPE_CODE, VK_SPACE_CODE};
pub use kill_switch::{
    ESC_DOUBLE_TAP_WINDOW_MS, KillSwitchDetector, PointerTolerance, PttState, TakeoverDetector,
};
#[cfg(windows)]
pub use winlist::enumerate_windows;
pub use winlist::{WindowInfo, detect_pid_reuse, filter_private_candidate};
