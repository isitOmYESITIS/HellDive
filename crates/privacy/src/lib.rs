//! Privacy controls, redaction, password-manager occlusion math, Private mode
//! checks, and isolated Win32 process inspection for HellDive.
//!
//! Redaction and occlusion are pure and zero-I/O. Win32 `unsafe` code is
//! strictly isolated in `win_process` and `win_credman`.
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
//! - **Windows Credential Manager user-scope limit:** any program running as
//!   the same Windows user can read generic credentials stored by `credman`.
//! - **Consent & egress limits (`consent`, `egress`):** a local proxy on
//!   loopback can forward data elsewhere undetected; dynamic router upstreams
//!   chosen at response time cannot be checked before sending; loopback Ollama
//!   relies on running `helldive-providers`'s `/api/tags` lookup rather than
//!   passing `OllamaLocality::Local` unchecked; callers running
//!   `--only-named-hosted` must also avoid silently reading unrequested env
//!   keys when constructing provider adapters.

#![forbid(unsafe_op_in_unsafe_fn)]
#![deny(unsafe_code)]

pub mod consent;
pub mod credman;
pub mod egress;
pub mod occlusion;
pub mod private_mode;
pub mod redact;

#[cfg(windows)]
#[allow(unsafe_code)]
pub mod win_credman;

#[cfg(windows)]
#[allow(unsafe_code)]
pub mod win_process;

pub use consent::{
    CONSENT_SCHEMA_VERSION, ConsentDecision, ConsentDenyReason, ConsentError, ConsentRecord,
    ConsentStore, ConsentTarget, FileConsentStore, MAX_CONSENT_FILE_BYTES, MAX_CONSENT_RECIPIENTS,
    MAX_CONSENT_RECORDS, MAX_RECIPIENT_CHARS, MemoryConsentStore, OllamaLocality, check_consent,
    default_consent_path, is_loopback_host, is_ollama_cloud_model_name, list_consent_records,
    record_consent, require_consent, revoke_consent,
};
pub use credman::{
    ApiKey, CRED_MAX_KEY_BYTES, CRED_SOURCE_LABEL, CRED_TARGET_PREFIX, CRED_USERNAME, CredError,
    CredentialStore, FakeCredentialStore, KeyStatus, MAX_PROVIDER_ID_CHARS, NO_KEY_SOURCE_LABEL,
    delete_key, format_target_name, has_key, key_status, normalize_provider_id, read_key, save_key,
};
pub use egress::{
    EgressDecision, EgressDenyReason, EgressEndpoint, EgressPolicy, EgressRequest, EgressRole,
    PlannerLocality, RequestSource, check_egress, require_egress,
};
#[cfg(windows)]
pub use win_credman::Win32CredentialStore;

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
