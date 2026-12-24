//! Privacy controls, redaction, password-manager occlusion math, Private mode
//! checks, and Windows Credential Manager integration for HellDive.
//!
//! Phase 0 provides module boundaries only. No OS calls or Win32 FFI exist yet.

#![forbid(unsafe_op_in_unsafe_fn)]

/// Secret scrubber and typed-text redactor (Phase 1).
pub mod redact {}

/// Password-manager detection and visible-region occlusion math (Phase 1).
pub mod occlusion {}

/// Private mode process-identity and PID-reuse checks (Phase 1).
pub mod private_mode {}

/// Write-only Windows Credential Manager wrapper (Phase 2).
pub mod credman {}
