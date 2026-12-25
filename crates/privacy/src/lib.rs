//! Privacy controls, redaction, password-manager occlusion math, Private mode
//! checks, and isolated Win32 process inspection for HellDive.
//!
//! Redaction and occlusion are pure and zero-I/O. Win32 `unsafe` code is
//! strictly isolated in `win_process`.
//!
//! # Known Misses
//! - `Authorization: Basic ...` credentials.
//! - CLI flag secrets such as `--api-key VALUE`.
//! - JSON escaped twice (double-escaped secret or typed-text values).
//! - Encoded or transformed copies of secrets/typed text (Base64, hex,
//!   double-URL-encoded, reversed, ROT13).
//! - Secrets split character-by-character or logged as partial substrings
//!   shorter than the registered value.
//! - Browser-extension password managers and in-page DOM password fields
//!   (handled by P2's UIA web-focus probe `frames_held` and Phase 16's browser
//!   extension).
//! - Unlisted custom password managers (unless added to `exclude_apps`) and
//!   renamed executables.
//! - Non-English titles for Windows `"Credential Manager"`.
//! - Secrets rendered as pixels inside unrelated apps (no OCR).
//! - Unregistered secrets outside `Bearer`, known key prefixes, and
//!   `key=value` syntax.
//! - Incorrect Z-order or opacity metadata supplied by the capture layer.
//! - Phase 2–3 items not yet implemented: Credential Manager (`credman`),
//!   egress allowlists, `keep_local`, `--only-named-hosted`, `consent.json`.

#![forbid(unsafe_op_in_unsafe_fn)]
#![deny(unsafe_code)]

pub mod credman;
pub mod occlusion;
pub mod private_mode;
pub mod redact;

#[cfg(windows)]
#[allow(unsafe_code)]
pub mod win_process;

pub use occlusion::{
    CREDENTIAL_MANAGER_TITLE, DEFAULT_PASSWORD_MANAGERS, MAX_MASK_RECTS, MaskResult,
    OcclusionConfig, Rect, WindowSnapshot, compute_mask_rects, is_sensitive_window,
    reconcile_before_after,
};
pub use private_mode::{
    PrivateBindError, ProcessIdentity, ProcessInspector, check_private_target_exe,
    verify_bound_process, verify_live_process,
};
pub use redact::{
    KNOWN_SECRET_ENV_NAMES, MAX_TYPED_ENTRIES, PrivacyRedactor, REDACTOR_UNAVAILABLE_PLACEHOLDER,
    SECRET_PLACEHOLDER, SecretScrubber, SharedRedactor, TYPED_OVERFLOW_PLACEHOLDER, TypedTextKind,
    TypedTextRedactor,
};
