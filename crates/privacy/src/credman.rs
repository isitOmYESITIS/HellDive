//! Write-only Windows Credential Manager wrapper for provider API keys.
//!
//! # Security Model & Known Limit
//! - Keys are **write-only** for the UI/WebView2 layer: callers serving UI IPC
//!   should only expose [`has_key`] and [`key_status`] (which returns
//!   [`KeyStatus`] containing a boolean and a masked source label, never key
//!   bytes, prefixes, suffixes, or lengths).
//! - Every key passed to [`save_key`] (or [`CredentialStore::save`]) and every
//!   key returned by [`read_key`] (or [`CredentialStore::read`]) is registered
//!   with [`SharedRedactor`] before validation/write or return, so failed saves
//!   and downstream errors never leak it.
//! - [`ApiKey`] redacts its `Debug` output, omits `Display` and `Serialize`,
//!   and wipes its heap buffer on `Drop`.
//! - **Platform limit:** Windows Credential Manager isolates credentials per
//!   user account and encrypts them at rest via DPAPI, **but any program
//!   running as the same Windows user can read these credentials.**
//! - Win32 `unsafe` calls are isolated in `crate::win_credman`.

use std::collections::HashMap;
use std::fmt;
use std::sync::Mutex;

use crate::redact::SharedRedactor;

/// Target-name prefix used for all HellDive API keys in Credential Manager.
pub const CRED_TARGET_PREFIX: &str = "HellDive/api-key/";

/// Maximum UTF-8 byte length allowed for a stored key (matches Windows
/// `CRED_MAX_CREDENTIAL_BLOB_SIZE`).
pub const CRED_MAX_KEY_BYTES: usize = 2560;

/// Maximum length of a normalized provider identifier.
pub const MAX_PROVIDER_ID_CHARS: usize = 64;

/// Masked source label returned when a key is present in Credential Manager.
pub const CRED_SOURCE_LABEL: &str = "Windows Credential Manager";

/// Masked source label returned when no key is stored.
pub const NO_KEY_SOURCE_LABEL: &str = "not configured";

/// Non-secret user-name label written on generic Credential Manager entries.
pub const CRED_USERNAME: &str = "helldive";

/// Opaque secret wrapper returned by [`read_key`] for backend provider setup.
///
/// Intentionally does **not** implement `Display` or `Serialize`, prints
/// `ApiKey([REDACTED])` in `Debug`, and wipes its backing bytes on `Drop`.
pub struct ApiKey(String);

impl ApiKey {
    /// Wraps a validated non-empty secret value.
    #[must_use]
    pub(crate) fn new(secret: String) -> Self {
        Self(secret)
    }

    /// Exposes the raw key strictly for constructing a backend HTTP adapter.
    /// Never pass this value to logs, UI IPC responses, or error messages.
    #[must_use]
    pub fn expose_secret(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ApiKey([REDACTED])")
    }
}

impl Drop for ApiKey {
    fn drop(&mut self) {
        let mut bytes = std::mem::take(&mut self.0).into_bytes();
        wipe_secret_bytes(&mut bytes);
    }
}

/// UI-safe key presence metadata. Never carries secret text or length.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyStatus {
    pub provider: String,
    pub has_key: bool,
    pub source_label: &'static str,
}

/// Errors returned by Credential Manager operations.
///
/// Variants never include secret material.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CredError {
    InvalidProvider,
    EmptyKey,
    InvalidKeyChars,
    KeyTooLong {
        max_bytes: usize,
    },
    InvalidUtf8,
    UnsupportedPlatform,
    BackendError {
        code: Option<u32>,
        context: &'static str,
    },
}

impl fmt::Display for CredError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidProvider => write!(f, "invalid provider identifier for credential store"),
            Self::EmptyKey => write!(f, "API key must not be empty"),
            Self::InvalidKeyChars => {
                write!(
                    f,
                    "API key must not contain NUL, newlines, or control characters"
                )
            }
            Self::KeyTooLong { max_bytes } => {
                write!(f, "API key exceeds maximum size of {max_bytes} bytes")
            }
            Self::InvalidUtf8 => write!(f, "stored credential is not valid UTF-8"),
            Self::UnsupportedPlatform => {
                write!(f, "Windows Credential Manager is only available on Windows")
            }
            Self::BackendError {
                code: Some(code),
                context,
            } => write!(f, "{context} (error {code})"),
            Self::BackendError {
                code: None,
                context,
            } => write!(f, "{context}"),
        }
    }
}

impl std::error::Error for CredError {}

/// Storage seam allowing offline unit tests to avoid touching Windows
/// Credential Manager.
pub trait CredentialStore: Send + Sync {
    /// Registers `key` with `redactor`, validates inputs, and saves `key` for
    /// `provider`.
    fn save(&self, provider: &str, key: &str, redactor: &SharedRedactor) -> Result<(), CredError>;

    /// Reads the stored key for `provider`, registering it with `redactor`
    /// before returning `Ok(Some(_))`. Returns `Ok(None)` when absent.
    fn read(&self, provider: &str, redactor: &SharedRedactor) -> Result<Option<ApiKey>, CredError>;

    /// Deletes the stored key for `provider`. Returns `Ok(true)` if an entry
    /// existed and was removed, `Ok(false)` if it did not exist.
    fn delete(&self, provider: &str) -> Result<bool, CredError>;

    /// Checks whether a key is stored for `provider` without returning bytes.
    fn has_key(&self, provider: &str) -> Result<bool, CredError>;
}

/// Validates and normalizes a provider identifier to lowercase ASCII
/// `[a-z0-9_-]{1,64}`.
pub fn normalize_provider_id(provider: &str) -> Result<String, CredError> {
    let trimmed = provider.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_PROVIDER_ID_CHARS {
        return Err(CredError::InvalidProvider);
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(CredError::InvalidProvider);
    }
    Ok(trimmed.to_ascii_lowercase())
}

/// Builds the full Windows Credential Manager target name for `provider`.
pub fn format_target_name(provider: &str) -> Result<String, CredError> {
    let normalized = normalize_provider_id(provider)?;
    Ok(format!("{CRED_TARGET_PREFIX}{normalized}"))
}

/// Validates a key before storage or after read.
///
/// Rejects NUL, newlines, and any other control character **before** trimming
/// so trailing `\n` or embedded `\0` fail closed instead of being stripped.
pub(crate) fn validate_key(key: &str) -> Result<&str, CredError> {
    if key.chars().any(char::is_control) {
        return Err(CredError::InvalidKeyChars);
    }
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return Err(CredError::EmptyKey);
    }
    if trimmed.len() > CRED_MAX_KEY_BYTES {
        return Err(CredError::KeyTooLong {
            max_bytes: CRED_MAX_KEY_BYTES,
        });
    }
    Ok(trimmed)
}

/// Registers a non-empty trimmed key with `redactor` immediately.
pub(crate) fn register_key(key: &str, redactor: &SharedRedactor) {
    let trimmed = key.trim();
    if !trimmed.is_empty() {
        redactor.remember_secret(trimmed);
    }
}

/// Registers, validates, and trims a secret buffer read from storage, wiping
/// the original allocation if validation fails or whitespace is trimmed.
pub(crate) fn finalize_read_key(
    mut raw: String,
    redactor: &SharedRedactor,
) -> Result<ApiKey, CredError> {
    register_key(&raw, redactor);
    let trimmed_owned = match validate_key(&raw) {
        Ok(trimmed) if trimmed.len() == raw.len() => return Ok(ApiKey::new(raw)),
        Ok(trimmed) => trimmed.to_owned(),
        Err(err) => {
            let mut old_bytes = std::mem::take(&mut raw).into_bytes();
            wipe_secret_bytes(&mut old_bytes);
            return Err(err);
        }
    };
    let mut old_bytes = std::mem::take(&mut raw).into_bytes();
    wipe_secret_bytes(&mut old_bytes);
    Ok(ApiKey::new(trimmed_owned))
}

/// Wipes sensitive bytes in place before dropping the buffer.
pub(crate) fn wipe_secret_bytes(bytes: &mut [u8]) {
    #[cfg(windows)]
    {
        crate::win_credman::wipe_bytes(bytes);
    }
    #[cfg(not(windows))]
    {
        bytes.fill(0);
        std::hint::black_box(bytes);
    }
}

/// Saves an API key into Windows Credential Manager for `provider`.
///
/// Registers `key` with `redactor` **before** validation or Win32 I/O so a
/// failed save can never leak it in an error message.
pub fn save_key(provider: &str, key: &str, redactor: &SharedRedactor) -> Result<(), CredError> {
    #[cfg(windows)]
    {
        crate::win_credman::Win32CredentialStore.save(provider, key, redactor)
    }
    #[cfg(not(windows))]
    {
        register_key(key, redactor);
        let _ = normalize_provider_id(provider)?;
        let _ = validate_key(key)?;
        Err(CredError::UnsupportedPlatform)
    }
}

/// Reads an API key from Windows Credential Manager and registers it with
/// `redactor` before returning. Backend-only: never return from UI IPC.
pub fn read_key(provider: &str, redactor: &SharedRedactor) -> Result<Option<ApiKey>, CredError> {
    #[cfg(windows)]
    {
        crate::win_credman::Win32CredentialStore.read(provider, redactor)
    }
    #[cfg(not(windows))]
    {
        let _ = redactor;
        let _ = normalize_provider_id(provider)?;
        Err(CredError::UnsupportedPlatform)
    }
}

/// Deletes the stored API key for `provider` from Windows Credential Manager.
/// Returns `Ok(true)` if removed, `Ok(false)` if not found.
pub fn delete_key(provider: &str) -> Result<bool, CredError> {
    #[cfg(windows)]
    {
        crate::win_credman::Win32CredentialStore.delete(provider)
    }
    #[cfg(not(windows))]
    {
        let _ = normalize_provider_id(provider)?;
        Err(CredError::UnsupportedPlatform)
    }
}

/// Checks whether a key is stored for `provider` in Windows Credential Manager
/// without returning any key material.
pub fn has_key(provider: &str) -> Result<bool, CredError> {
    #[cfg(windows)]
    {
        crate::win_credman::Win32CredentialStore.has_key(provider)
    }
    #[cfg(not(windows))]
    {
        let _ = normalize_provider_id(provider)?;
        Err(CredError::UnsupportedPlatform)
    }
}

/// Returns UI-safe key presence metadata and a masked source label.
pub fn key_status(provider: &str) -> Result<KeyStatus, CredError> {
    let normalized = normalize_provider_id(provider)?;
    let present = has_key(&normalized)?;
    Ok(KeyStatus {
        provider: normalized,
        has_key: present,
        source_label: if present {
            CRED_SOURCE_LABEL
        } else {
            NO_KEY_SOURCE_LABEL
        },
    })
}

/// In-memory fake [`CredentialStore`] for offline unit and integration tests.
#[derive(Default)]
pub struct FakeCredentialStore {
    entries: Mutex<HashMap<String, Vec<u8>>>,
}

impl fmt::Debug for FakeCredentialStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let count = self.entries.lock().map(|g| g.len()).unwrap_or(0);
        f.debug_struct("FakeCredentialStore")
            .field("entry_count", &count)
            .finish()
    }
}

impl FakeCredentialStore {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl Drop for FakeCredentialStore {
    fn drop(&mut self) {
        if let Ok(entries) = self.entries.get_mut() {
            for value in entries.values_mut() {
                wipe_secret_bytes(value);
            }
        }
    }
}

impl CredentialStore for FakeCredentialStore {
    fn save(&self, provider: &str, key: &str, redactor: &SharedRedactor) -> Result<(), CredError> {
        register_key(key, redactor);
        let target = format_target_name(provider)?;
        let validated = validate_key(key)?;
        let mut guard = self.entries.lock().map_err(|_| CredError::BackendError {
            code: None,
            context: "fake credential store lock poisoned",
        })?;
        if let Some(mut old) = guard.insert(target, validated.as_bytes().to_vec()) {
            wipe_secret_bytes(&mut old);
        }
        Ok(())
    }

    fn read(&self, provider: &str, redactor: &SharedRedactor) -> Result<Option<ApiKey>, CredError> {
        let target = format_target_name(provider)?;
        let guard = self.entries.lock().map_err(|_| CredError::BackendError {
            code: None,
            context: "fake credential store lock poisoned",
        })?;
        let Some(bytes) = guard.get(&target) else {
            return Ok(None);
        };
        let raw = match String::from_utf8(bytes.clone()) {
            Ok(s) => s,
            Err(err) => {
                let mut bad_bytes = err.into_bytes();
                wipe_secret_bytes(&mut bad_bytes);
                return Err(CredError::InvalidUtf8);
            }
        };
        Ok(Some(finalize_read_key(raw, redactor)?))
    }

    fn delete(&self, provider: &str) -> Result<bool, CredError> {
        let target = format_target_name(provider)?;
        let mut guard = self.entries.lock().map_err(|_| CredError::BackendError {
            code: None,
            context: "fake credential store lock poisoned",
        })?;
        if let Some(mut removed) = guard.remove(&target) {
            wipe_secret_bytes(&mut removed);
            return Ok(true);
        }
        Ok(false)
    }

    fn has_key(&self, provider: &str) -> Result<bool, CredError> {
        let target = format_target_name(provider)?;
        let guard = self.entries.lock().map_err(|_| CredError::BackendError {
            code: None,
            context: "fake credential store lock poisoned",
        })?;
        Ok(guard.contains_key(&target))
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CRED_MAX_KEY_BYTES, CRED_SOURCE_LABEL, CredError, CredentialStore, FakeCredentialStore,
        KeyStatus, NO_KEY_SOURCE_LABEL, format_target_name,
    };
    use crate::redact::{PrivacyRedactor, SharedRedactor};

    #[test]
    fn fake_store_round_trip_registers_and_never_leaks_debug() {
        let store = FakeCredentialStore::new();
        let save_redactor = SharedRedactor::new(PrivacyRedactor::new());
        let read_redactor = SharedRedactor::new(PrivacyRedactor::new());
        let fake_key = "fake-credman-test-key-00112233";

        assert_eq!(store.has_key("OpenAI"), Ok(false));
        assert!(
            store
                .read("openai", &read_redactor)
                .expect("read")
                .is_none()
        );
        assert_eq!(store.delete("openai"), Ok(false));

        store
            .save(" OpenAI ", fake_key, &save_redactor)
            .expect("save");
        assert!(
            !save_redactor
                .scrub_for_storage(&format!("err {fake_key}"))
                .contains(fake_key)
        );
        assert_eq!(store.has_key("openai"), Ok(true));
        assert!(!format!("{store:?}").contains(fake_key));

        let loaded = store
            .read("OPENAI", &read_redactor)
            .expect("read")
            .expect("key present");
        assert_eq!(loaded.expose_secret(), fake_key);
        assert_eq!(format!("{loaded:?}"), "ApiKey([REDACTED])");
        assert!(
            !read_redactor
                .scrub_for_storage(&format!("hdr Bearer {fake_key}"))
                .contains(fake_key)
        );

        let updated = "fake-credman-updated-key-998877";
        store
            .save("openai", updated, &save_redactor)
            .expect("overwrite");
        let loaded2 = store
            .read("openai", &read_redactor)
            .expect("read")
            .expect("updated present");
        assert_eq!(loaded2.expose_secret(), updated);

        assert_eq!(store.delete("openai"), Ok(true));
        assert_eq!(store.delete("openai"), Ok(false));
        assert_eq!(store.has_key("openai"), Ok(false));
        assert!(
            store
                .read("openai", &read_redactor)
                .expect("read")
                .is_none()
        );
    }

    #[test]
    fn validates_providers_control_chars_length_and_registers_failed_save() {
        let store = FakeCredentialStore::new();
        let redactor = SharedRedactor::new(PrivacyRedactor::new());

        for bad_provider in ["", "  ", "../openai", "a/b", "open ai", "open:ai", "a\\b"] {
            assert_eq!(
                store.save(bad_provider, "fake-key-abc", &redactor),
                Err(CredError::InvalidProvider),
                "expected InvalidProvider for {bad_provider:?}"
            );
        }
        assert_eq!(
            format_target_name("OpenRouter_1-test"),
            Ok("HellDive/api-key/openrouter_1-test".to_owned())
        );

        // Empty and whitespace keys rejected.
        assert_eq!(
            store.save("openai", "", &redactor),
            Err(CredError::EmptyKey)
        );
        assert_eq!(
            store.save("openai", "   \t ", &redactor),
            Err(CredError::InvalidKeyChars)
        );

        // NUL, LF, CR, and other control chars rejected before trimming and
        // still scrubbed in the session redactor on failed save.
        for bad_key in [
            "fake-nul-key\0tail",
            "fake-lf-key\n",
            "fake-crlf-key\r\n",
            "fake-esc-key\x1b[31m",
            "fake-bel-key\x07",
        ] {
            let err = store
                .save("openai", bad_key, &redactor)
                .expect_err("control char must fail");
            assert_eq!(err, CredError::InvalidKeyChars);
            assert!(!err.to_string().contains("fake-"));
        }
        assert!(
            !redactor
                .scrub_for_storage("echo fake-lf-key")
                .contains("fake-lf-key")
        );

        // Overlong key rejected without leaking key text.
        let too_long = "k".repeat(CRED_MAX_KEY_BYTES + 1);
        let err = store
            .save("openai", &too_long, &redactor)
            .expect_err("overlong key must fail");
        assert_eq!(
            err,
            CredError::KeyTooLong {
                max_bytes: CRED_MAX_KEY_BYTES,
            }
        );
        assert!(!err.to_string().contains("kkkk"));
        assert!(!store.has_key("openai").expect("has_key"));
    }

    #[test]
    fn key_status_metadata_contains_no_secret_fields() {
        let present = KeyStatus {
            provider: "openai".to_owned(),
            has_key: true,
            source_label: CRED_SOURCE_LABEL,
        };
        let absent = KeyStatus {
            provider: "openai".to_owned(),
            has_key: false,
            source_label: NO_KEY_SOURCE_LABEL,
        };
        assert_eq!(present.source_label, "Windows Credential Manager");
        assert_eq!(absent.source_label, "not configured");
    }

    #[test]
    fn read_trims_stored_whitespace_and_rejects_bad_utf8() {
        let store = FakeCredentialStore::new();
        let redactor = SharedRedactor::new(PrivacyRedactor::new());
        let target = format_target_name("openai").expect("target");
        {
            let mut guard = store.entries.lock().expect("lock");
            guard.insert(target.clone(), b"  fake-padded-key-77  ".to_vec());
        }
        let loaded = store
            .read("openai", &redactor)
            .expect("read")
            .expect("present");
        assert_eq!(loaded.expose_secret(), "fake-padded-key-77");
        assert!(
            !redactor
                .scrub_for_storage("err fake-padded-key-77")
                .contains("fake-padded-key-77")
        );

        {
            let mut guard = store.entries.lock().expect("lock");
            guard.insert(target, vec![0xff, 0xfe]);
        }
        assert_eq!(
            store
                .read("openai", &redactor)
                .expect_err("bad utf8 must fail"),
            CredError::InvalidUtf8
        );
    }

    /// Opt-in live Windows Credential Manager test.
    ///
    /// Uses a clearly fake entry and always deletes it via a `Drop` guard.
    /// Run explicitly with:
    ///   cargo test -p helldive-privacy -- --ignored live_win32_credman_round_trip
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn live_win32_credman_round_trip() {
        use super::{delete_key, has_key, key_status, read_key, save_key};

        const TEST_PROVIDER: &str = "helldive-test-fake-0000";
        const TEST_VALUE: &str = "helldive-fake-test-value-not-a-real-key-0000";

        struct DeleteGuard(&'static str);
        impl Drop for DeleteGuard {
            fn drop(&mut self) {
                let _ = delete_key(self.0);
            }
        }

        let _guard = DeleteGuard(TEST_PROVIDER);
        let redactor = SharedRedactor::new(PrivacyRedactor::new());

        let _ = delete_key(TEST_PROVIDER);
        assert_eq!(has_key(TEST_PROVIDER), Ok(false));

        save_key(TEST_PROVIDER, TEST_VALUE, &redactor).expect("save fake key");
        assert_eq!(has_key(TEST_PROVIDER), Ok(true));

        let status = key_status(TEST_PROVIDER).expect("key status");
        assert!(status.has_key);
        assert_eq!(status.source_label, CRED_SOURCE_LABEL);

        let loaded = read_key(TEST_PROVIDER, &redactor)
            .expect("read fake key")
            .expect("fake key present");
        assert_eq!(loaded.expose_secret(), TEST_VALUE);
        assert_eq!(format!("{loaded:?}"), "ApiKey([REDACTED])");
        assert!(
            !redactor
                .scrub_for_storage(&format!("leak {TEST_VALUE}"))
                .contains(TEST_VALUE)
        );

        assert_eq!(delete_key(TEST_PROVIDER), Ok(true));
        assert_eq!(has_key(TEST_PROVIDER), Ok(false));
        assert!(read_key(TEST_PROVIDER, &redactor).expect("read").is_none());
    }
}
