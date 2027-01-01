//! Per-provider, per-host hosted-service consent tracking (`consent.json`).
//!
//! Stores only which provider, origin (`scheme`, `host`, effective `port`),
//! declared recipients, and Unix timestamp the user accepted:
//! ```json
//! {
//!   "version": 1,
//!   "records": [
//!     {
//!       "provider": "openai",
//!       "scheme": "https",
//!       "host": "api.openai.com",
//!       "port": 443,
//!       "recipients": ["openai"],
//!       "accepted_at_unix_s": 1798620000
//!     }
//!   ]
//! }
//! ```
//!
//! # Fail-Closed Guarantees
//! - Missing file, unreadable or non-regular file (directory/symlink),
//!   oversized file, invalid JSON, unknown JSON fields (`#[serde(deny_unknown_fields)]`),
//!   duplicate provider entries, or `version != 1` all yield
//!   [`ConsentDecision::NotConsented`].
//! - URLs with embedded credentials (`user:pass@host`), `?query`, `#fragment`,
//!   backslashes, control characters, whitespace, invalid ports, or malformed
//!   bracketed IPv6 suffixes (e.g. `[::1]evil.example`) are rejected. Paths are
//!   stripped so only `(scheme, host, port)` is stored.
//! - Non-loopback cleartext `http://` is rejected unconditionally in v1 (no
//!   opt-in).
//! - [`record_consent`] replaces any earlier record for the same `provider`, so
//!   changing hosts (or switching back to a previous host) requires fresh
//!   consent.
//! - Any recipient not listed in the stored record returns
//!   [`ConsentDenyReason::NewRecipient`]. [`record_consent`], [`check_consent`],
//!   and [`require_consent`] require at least one recipient for hosted checks
//!   (empty slices fail closed with [`ConsentError::InvalidRecipients`] on
//!   record and [`ConsentDenyReason::EmptyRecipients`] on check/require). For a
//!   direct provider such as `openai`, pass `&["openai"]`; for a gateway such
//!   as `openrouter` or `vercel`, pass the router plus every known upstream
//!   vendor (for example `&["openrouter", "anthropic"]`).
//! - On loopback for **any** provider, a `:cloud` or `-cloud` model name (after
//!   stripping a trailing `:latest`) never returns
//!   [`ConsentDecision::NotNeededLocal`]. On loopback Ollama, [`OllamaLocality`]
//!   is a three-state enum (`Local`, `Remote(host)`, `Unknown`) — never
//!   `Option` — so an unchecked or failed `/api/tags` lookup (`Unknown`) fails
//!   closed. `Remote(host)` requires consent for that **remote host** (local
//!   loopback consent never covers it), and a `:cloud` / `-cloud` model name
//!   without a consented `Remote(host)` also fails closed.
//!
//! # Known Limits
//! - **Local proxy limit:** A process or proxy listening on a loopback address
//!   (`127.0.0.1`, `localhost`, `::1`) can forward prompts and screenshots to
//!   an external server, and `consent.json` cannot detect it.
//! - **Dynamic router upstream limit:** For routing gateways such as OpenRouter
//!   or Vercel AI Gateway, the upstream vendor chosen at response time cannot
//!   be verified before the request is sent. `recipients` can only gate
//!   recipients known ahead of time (for example the router itself and any
//!   static `vendor/` prefix from the model ID).
//! - **Ollama alias limit:** Because `ollama cp` and `Modelfile` aliases can
//!   strip `:cloud` / `-cloud` suffixes, loopback Ollama must always be paired
//!   with the `/api/tags` lookup helper in `helldive-providers`
//!   (`lookup_ollama_locality`). Passing `OllamaLocality::Local` without
//!   actually running that lookup would bypass alias detection.

use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::io::{self, Read as _, Write as _};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::credman::normalize_provider_id;

/// Current supported `consent.json` schema version.
pub const CONSENT_SCHEMA_VERSION: u32 = 1;

/// Maximum accepted `consent.json` file size in bytes (256 KiB).
pub const MAX_CONSENT_FILE_BYTES: usize = 256 * 1024;

/// Maximum number of provider records allowed in `consent.json`.
pub const MAX_CONSENT_RECORDS: usize = 256;

/// Maximum number of recipient entries allowed on a single consent record.
pub const MAX_CONSENT_RECIPIENTS: usize = 64;

/// Maximum length of a single normalized recipient label.
pub const MAX_RECIPIENT_CHARS: usize = 64;

static TEMP_FILE_SEQ: AtomicU64 = AtomicU64::new(1);

/// Execution locality for an Ollama model, determined before sending any prompt
/// or screenshot. Intentionally uses a three-state enum instead of `Option` so
/// "verified local" and "not checked / failed" can never be confused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OllamaLocality {
    /// `/api/tags` lookup succeeded and confirmed the matched model has no
    /// `remote_host` (or `remote_model`).
    Local,
    /// `/api/tags` lookup reported that the matched model proxies to this
    /// upstream remote host (for example `https://ollama.com`).
    Remote(String),
    /// Lookup was not run, failed, timed out, redirected, returned malformed
    /// JSON, conflicted, or could not find the model. Always fails closed.
    Unknown,
}

/// Normalized `(provider, scheme, host, port)` target stored in `consent.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsentTarget {
    provider: String,
    scheme: String,
    host: String,
    port: u16,
}

impl ConsentTarget {
    /// Parses and validates `provider` and `base_url`, stripping any URL path
    /// and normalizing case and default ports (`443` for `https`, `80` for
    /// `http`). Rejects non-loopback `http://` unconditionally in v1.
    pub fn parse(provider: &str, base_url: &str) -> Result<Self, ConsentError> {
        let provider_norm =
            normalize_provider_id(provider).map_err(|_| ConsentError::InvalidProvider)?;
        let (scheme, host, port) = parse_origin(base_url)?;
        if scheme == "http" && !is_loopback_host(&host) {
            return Err(ConsentError::CleartextRemoteNotAllowed);
        }
        Ok(Self {
            provider: provider_norm,
            scheme,
            host,
            port,
        })
    }

    #[must_use]
    pub fn provider(&self) -> &str {
        &self.provider
    }

    #[must_use]
    pub fn scheme(&self) -> &str {
        &self.scheme
    }

    #[must_use]
    pub fn host(&self) -> &str {
        &self.host
    }

    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    #[must_use]
    pub fn is_loopback(&self) -> bool {
        is_loopback_host(&self.host)
    }
}

/// A single persisted consent grant in `consent.json`. Contains no API keys,
/// prompt text, URL paths, or query strings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConsentRecord {
    pub provider: String,
    pub scheme: String,
    pub host: String,
    pub port: u16,
    pub recipients: Vec<String>,
    pub accepted_at_unix_s: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConsentFile {
    version: u32,
    records: Vec<ConsentRecord>,
}

/// Specific reason a consent check failed closed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsentDenyReason {
    MissingFile,
    UnreadableFile,
    FileTooLarge,
    InvalidJson,
    UnsupportedVersion,
    TooManyRecords,
    InvalidTarget,
    CleartextRemoteNotAllowed,
    MissingModel,
    OllamaLocalityUnknown,
    CloudModelRequiresRemoteHost,
    NoMatchingRecord,
    HostChanged,
    SchemeOrPortChanged,
    EmptyRecipients,
    NewRecipient,
}

impl fmt::Display for ConsentDenyReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let msg = match self {
            Self::MissingFile => "consent.json does not exist",
            Self::UnreadableFile => "consent.json could not be read or is not a regular file",
            Self::FileTooLarge => "consent.json exceeds maximum allowed size",
            Self::InvalidJson => "consent.json is invalid or failed schema validation",
            Self::UnsupportedVersion => "consent.json uses an unsupported schema version",
            Self::TooManyRecords => "consent.json contains too many records",
            Self::InvalidTarget => "provider, URL origin, or recipient is invalid",
            Self::CleartextRemoteNotAllowed => {
                "non-loopback cleartext http:// is not allowed in consent v1"
            }
            Self::MissingModel => "model name is required to verify loopback Ollama locality",
            Self::OllamaLocalityUnknown => "Ollama model locality could not be verified",
            Self::CloudModelRequiresRemoteHost => {
                "cloud model name requires a remote_host consent record"
            }
            Self::NoMatchingRecord => "no consent record exists for this provider",
            Self::HostChanged => "provider host changed since consent was recorded",
            Self::SchemeOrPortChanged => "provider scheme or port changed since consent",
            Self::EmptyRecipients => {
                "at least one recipient is required (for a direct provider such as \"openai\", pass &[\"openai\"])"
            }
            Self::NewRecipient => "request includes a recipient not present in recorded consent",
        };
        f.write_str(msg)
    }
}

/// Outcome of checking consent before sending data to a provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsentDecision {
    /// Target stays on loopback (and for Ollama, `/api/tags` verified `Local`
    /// with a non-cloud model name). Subject to the documented local-proxy
    /// limit.
    NotNeededLocal,
    /// A valid `consent.json` record matches provider, scheme, host, port, and
    /// all requested recipients.
    Consented { accepted_at_unix_s: u64 },
    /// Fail-closed denial; nothing may be sent to a hosted service.
    NotConsented { reason: ConsentDenyReason },
}

impl ConsentDecision {
    #[must_use]
    pub fn is_allowed(&self) -> bool {
        matches!(self, Self::NotNeededLocal | Self::Consented { .. })
    }
}

/// Errors returned by consent store, parsing, and write operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsentError {
    InvalidProvider,
    InvalidUrl,
    CleartextRemoteNotAllowed,
    InvalidRecipients,
    InvalidTimestamp,
    FileTooLarge,
    TooManyRecords,
    NotRegularFile,
    InvalidUtf8,
    InvalidSchema,
    UnsupportedVersion { version: u32 },
    Io { message: &'static str },
}

impl fmt::Display for ConsentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidProvider => f.write_str("invalid provider identifier"),
            Self::InvalidUrl => f.write_str("invalid base URL or origin"),
            Self::CleartextRemoteNotAllowed => {
                f.write_str("non-loopback cleartext http:// is not allowed in consent v1")
            }
            Self::InvalidRecipients => f.write_str("invalid or empty recipient list"),
            Self::InvalidTimestamp => f.write_str("accepted_at_unix_s must be greater than zero"),
            Self::FileTooLarge => f.write_str("consent.json exceeds maximum allowed size"),
            Self::TooManyRecords => f.write_str("consent.json exceeds maximum record count"),
            Self::NotRegularFile => f.write_str("consent.json path is not a regular file"),
            Self::InvalidUtf8 => f.write_str("consent.json is not valid UTF-8"),
            Self::InvalidSchema => f.write_str("consent.json failed schema validation"),
            Self::UnsupportedVersion { version } => {
                write!(f, "unsupported consent.json schema version {version}")
            }
            Self::Io { message } => f.write_str(message),
        }
    }
}

impl std::error::Error for ConsentError {}

/// Storage seam allowing offline unit tests to run without touching the
/// filesystem.
pub trait ConsentStore: Send + Sync {
    /// Returns `Ok(None)` when `consent.json` does not exist yet.
    fn load_raw(&self) -> Result<Option<String>, ConsentError>;

    /// Persists the serialized `consent.json` document atomically.
    fn save_raw(&self, json: &str) -> Result<(), ConsentError>;
}

/// Real filesystem-backed store for `%LOCALAPPDATA%\HellDive\consent.json`.
#[derive(Debug, Clone)]
pub struct FileConsentStore {
    path: PathBuf,
}

impl FileConsentStore {
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl ConsentStore for FileConsentStore {
    fn load_raw(&self) -> Result<Option<String>, ConsentError> {
        let meta = match fs::symlink_metadata(&self.path) {
            Ok(m) => m,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(_) => {
                return Err(ConsentError::Io {
                    message: "failed to stat consent.json",
                });
            }
        };
        if !meta.file_type().is_file() {
            return Err(ConsentError::NotRegularFile);
        }
        if meta.len() > MAX_CONSENT_FILE_BYTES as u64 {
            return Err(ConsentError::FileTooLarge);
        }

        let file = fs::File::open(&self.path).map_err(|_| ConsentError::Io {
            message: "failed to open consent.json",
        })?;
        let mut buf = Vec::new();
        let cap = (MAX_CONSENT_FILE_BYTES as u64).saturating_add(1);
        file.take(cap)
            .read_to_end(&mut buf)
            .map_err(|_| ConsentError::Io {
                message: "failed to read consent.json",
            })?;
        if buf.len() > MAX_CONSENT_FILE_BYTES {
            return Err(ConsentError::FileTooLarge);
        }

        let text = String::from_utf8(buf).map_err(|_| ConsentError::InvalidUtf8)?;
        Ok(Some(strip_single_bom(&text).to_owned()))
    }

    fn save_raw(&self, json: &str) -> Result<(), ConsentError> {
        if json.len() > MAX_CONSENT_FILE_BYTES {
            return Err(ConsentError::FileTooLarge);
        }
        if let Some(parent) = self.path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|_| ConsentError::Io {
                message: "failed to create consent.json parent directory",
            })?;
        }
        let file_name = self
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "consent.json".to_owned());
        let seq = TEMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
        let temp_path = self
            .path
            .with_file_name(format!(".{file_name}.tmp-{}-{seq}", std::process::id()));

        let write_res = (|| -> io::Result<()> {
            let mut file = fs::File::create(&temp_path)?;
            file.write_all(json.as_bytes())?;
            file.sync_all()?;
            Ok(())
        })();
        if write_res.is_err() {
            let _ = fs::remove_file(&temp_path);
            return Err(ConsentError::Io {
                message: "failed to write temporary consent.json",
            });
        }
        if fs::rename(&temp_path, &self.path).is_err() {
            let _ = fs::remove_file(&temp_path);
            return Err(ConsentError::Io {
                message: "failed to replace consent.json atomically",
            });
        }
        Ok(())
    }
}

/// In-memory consent store for offline unit tests and fakes.
#[derive(Debug, Default)]
pub struct MemoryConsentStore {
    raw: Mutex<Option<String>>,
}

impl MemoryConsentStore {
    #[must_use]
    pub fn new() -> Self {
        Self {
            raw: Mutex::new(None),
        }
    }

    #[must_use]
    pub fn with_raw(raw: impl Into<String>) -> Self {
        Self {
            raw: Mutex::new(Some(raw.into())),
        }
    }

    #[must_use]
    pub fn raw(&self) -> Option<String> {
        self.raw.lock().ok().and_then(|g| g.clone())
    }
}

impl ConsentStore for MemoryConsentStore {
    fn load_raw(&self) -> Result<Option<String>, ConsentError> {
        self.raw
            .lock()
            .map(|g| g.clone())
            .map_err(|_| ConsentError::Io {
                message: "memory consent store lock poisoned",
            })
    }

    fn save_raw(&self, json: &str) -> Result<(), ConsentError> {
        if json.len() > MAX_CONSENT_FILE_BYTES {
            return Err(ConsentError::FileTooLarge);
        }
        let mut guard = self.raw.lock().map_err(|_| ConsentError::Io {
            message: "memory consent store lock poisoned",
        })?;
        *guard = Some(json.to_owned());
        Ok(())
    }
}

/// Resolves `%LOCALAPPDATA%\HellDive\consent.json` on Windows.
#[must_use]
pub fn default_consent_path() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let base = std::env::var_os("LOCALAPPDATA")?;
        if base.is_empty() {
            return None;
        }
        Some(PathBuf::from(base).join("HellDive").join("consent.json"))
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Returns `true` when `model` carries Ollama's documented `:cloud` or `-cloud`
/// suffix (case-insensitive after trimming and stripping control or invisible
/// format characters, and stripping a trailing `:latest` tag first so names
/// like `foo-cloud:latest` or `foo:cloud\u{200b}` are caught). Note: aliases
/// created with `ollama cp` or `Modelfile` omit these suffixes, so callers must
/// also pass [`OllamaLocality`] from `helldive-providers`'s `/api/tags` lookup.
#[must_use]
pub fn is_ollama_cloud_model_name(model: &str) -> bool {
    let norm: String = model
        .chars()
        .filter(|c| !c.is_control() && !helldive_lines::is_invisible_format_char(*c))
        .collect::<String>()
        .trim()
        .to_ascii_lowercase();
    let base = norm.strip_suffix(":latest").unwrap_or(&norm);
    base.ends_with(":cloud") || base.ends_with("-cloud")
}

/// Returns `true` when `host` identifies the local loopback interface
/// (`localhost`, `localhost.`, `127.*.*.*`, `::1`, `[::1]`,
/// `::ffff:127.0.0.1`).
#[must_use]
pub fn is_loopback_host(host: &str) -> bool {
    let trimmed = host.trim().trim_end_matches('.').to_ascii_lowercase();
    let unbracketed = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(&trimmed);

    if unbracketed == "localhost" {
        return true;
    }

    if let Ok(ip) = unbracketed.parse::<IpAddr>() {
        return match ip {
            IpAddr::V4(v4) => v4.is_loopback(),
            IpAddr::V6(v6) => {
                v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback())
            }
        };
    }

    false
}

/// Checks whether sending a request to `(provider, base_url, model)` with the
/// given `locality` and pre-known `recipients` is allowed. Never panics and
/// always fails closed.
///
/// Hosted checks require at least one recipient in `recipients` (an empty slice
/// returns [`ConsentDenyReason::EmptyRecipients`]). For a direct provider such
/// as `openai`, pass `&["openai"]`. On loopback, any model whose name matches
/// [`is_ollama_cloud_model_name`] is never [`ConsentDecision::NotNeededLocal`],
/// regardless of `provider`.
#[must_use]
pub fn check_consent(
    store: &dyn ConsentStore,
    provider: &str,
    base_url: &str,
    model: &str,
    locality: &OllamaLocality,
    recipients: &[&str],
) -> ConsentDecision {
    let target = match ConsentTarget::parse(provider, base_url) {
        Ok(t) => t,
        Err(ConsentError::CleartextRemoteNotAllowed) => {
            return ConsentDecision::NotConsented {
                reason: ConsentDenyReason::CleartextRemoteNotAllowed,
            };
        }
        Err(_) => {
            return ConsentDecision::NotConsented {
                reason: ConsentDenyReason::InvalidTarget,
            };
        }
    };

    if target.provider == "ollama" {
        return check_ollama_consent(store, &target, model, locality, recipients);
    }

    if target.is_loopback() {
        if let OllamaLocality::Remote(remote_host) = locality {
            let remote_target = match ConsentTarget::parse(&target.provider, remote_host) {
                Ok(t) => t,
                Err(ConsentError::CleartextRemoteNotAllowed) => {
                    return ConsentDecision::NotConsented {
                        reason: ConsentDenyReason::CleartextRemoteNotAllowed,
                    };
                }
                Err(_) => {
                    return ConsentDecision::NotConsented {
                        reason: ConsentDenyReason::InvalidTarget,
                    };
                }
            };
            return check_hosted_target(store, &remote_target, recipients);
        }
        if is_ollama_cloud_model_name(model) {
            return ConsentDecision::NotConsented {
                reason: ConsentDenyReason::CloudModelRequiresRemoteHost,
            };
        }
        return ConsentDecision::NotNeededLocal;
    }

    check_hosted_target(store, &target, recipients)
}

/// Convenience wrapper for P1 that converts a denied [`ConsentDecision`] into
/// `Err(ConsentDenyReason)`.
///
/// Hosted checks require at least one recipient in `recipients` (an empty slice
/// returns `Err(ConsentDenyReason::EmptyRecipients)`). For a direct provider
/// such as `openai`, pass `&["openai"]`.
pub fn require_consent(
    store: &dyn ConsentStore,
    provider: &str,
    base_url: &str,
    model: &str,
    locality: &OllamaLocality,
    recipients: &[&str],
) -> Result<ConsentDecision, ConsentDenyReason> {
    match check_consent(store, provider, base_url, model, locality, recipients) {
        ConsentDecision::NotConsented { reason } => Err(reason),
        allowed => Ok(allowed),
    }
}

/// Records user consent for `(provider, base_url)` and its declared
/// `recipients`, **replacing any earlier record for that `provider`**.
///
/// Requires at least one recipient in `recipients` (an empty slice returns
/// `Err(ConsentError::InvalidRecipients)`). For a direct provider such as
/// `openai`, pass `&["openai"]`; for a gateway such as `openrouter` or
/// `vercel`, pass the gateway plus known upstream vendors.
///
/// For Ollama cloud models, pass the cloud `remote_host` (e.g.
/// `https://ollama.com`) as `base_url` — never `http://127.0.0.1:11434`.
pub fn record_consent(
    store: &dyn ConsentStore,
    provider: &str,
    base_url: &str,
    recipients: &[&str],
    accepted_at_unix_s: u64,
) -> Result<ConsentRecord, ConsentError> {
    if accepted_at_unix_s == 0 {
        return Err(ConsentError::InvalidTimestamp);
    }
    let target = ConsentTarget::parse(provider, base_url)?;
    let norm_recipients = normalize_recipients(recipients)?;

    let mut file = match store.load_raw()? {
        None => ConsentFile {
            version: CONSENT_SCHEMA_VERSION,
            records: Vec::new(),
        },
        Some(raw) => parse_and_validate_file(&raw)?,
    };

    // Replace any earlier record for this provider so switching hosts (or
    // switching back to an older host) always requires fresh consent.
    file.records.retain(|r| r.provider != target.provider);
    if file.records.len() >= MAX_CONSENT_RECORDS {
        return Err(ConsentError::TooManyRecords);
    }

    let record = ConsentRecord {
        provider: target.provider,
        scheme: target.scheme,
        host: target.host,
        port: target.port,
        recipients: norm_recipients,
        accepted_at_unix_s,
    };
    file.records.push(record.clone());
    file.records.sort_by(|a, b| a.provider.cmp(&b.provider));

    let encoded = serde_json::to_string_pretty(&file).map_err(|_| ConsentError::InvalidSchema)?;
    store.save_raw(&encoded)?;
    Ok(record)
}

/// Removes any consent record for `provider`. Returns `Ok(true)` if a record
/// existed and was deleted, `Ok(false)` if none existed.
pub fn revoke_consent(store: &dyn ConsentStore, provider: &str) -> Result<bool, ConsentError> {
    let provider_norm =
        normalize_provider_id(provider).map_err(|_| ConsentError::InvalidProvider)?;
    let Some(raw) = store.load_raw()? else {
        return Ok(false);
    };
    let mut file = parse_and_validate_file(&raw)?;
    let before = file.records.len();
    file.records.retain(|r| r.provider != provider_norm);
    if file.records.len() == before {
        return Ok(false);
    }
    let encoded = serde_json::to_string_pretty(&file).map_err(|_| ConsentError::InvalidSchema)?;
    store.save_raw(&encoded)?;
    Ok(true)
}

/// Lists all validated consent records from `consent.json`. Returns an empty
/// vector when the file does not exist yet.
pub fn list_consent_records(store: &dyn ConsentStore) -> Result<Vec<ConsentRecord>, ConsentError> {
    let Some(raw) = store.load_raw()? else {
        return Ok(Vec::new());
    };
    Ok(parse_and_validate_file(&raw)?.records)
}

fn check_ollama_consent(
    store: &dyn ConsentStore,
    target: &ConsentTarget,
    model: &str,
    locality: &OllamaLocality,
    recipients: &[&str],
) -> ConsentDecision {
    if target.is_loopback() {
        if model.trim().is_empty() {
            return ConsentDecision::NotConsented {
                reason: ConsentDenyReason::MissingModel,
            };
        }
        return match locality {
            OllamaLocality::Unknown => ConsentDecision::NotConsented {
                reason: ConsentDenyReason::OllamaLocalityUnknown,
            },
            OllamaLocality::Remote(remote_host) => {
                // Cloud/aliased models must match a consent record for the
                // remote host, never loopback.
                let remote_target = match ConsentTarget::parse("ollama", remote_host) {
                    Ok(t) => t,
                    Err(ConsentError::CleartextRemoteNotAllowed) => {
                        return ConsentDecision::NotConsented {
                            reason: ConsentDenyReason::CleartextRemoteNotAllowed,
                        };
                    }
                    Err(_) => {
                        return ConsentDecision::NotConsented {
                            reason: ConsentDenyReason::InvalidTarget,
                        };
                    }
                };
                check_hosted_target(store, &remote_target, recipients)
            }
            OllamaLocality::Local => {
                if is_ollama_cloud_model_name(model) {
                    ConsentDecision::NotConsented {
                        reason: ConsentDenyReason::CloudModelRequiresRemoteHost,
                    }
                } else {
                    ConsentDecision::NotNeededLocal
                }
            }
        };
    }

    // Non-loopback Ollama server always requires consent for `target`.
    let base_decision = check_hosted_target(store, target, recipients);
    if !base_decision.is_allowed() {
        return base_decision;
    }

    // If a remote Ollama server reports forwarding to a distinct `remote_host`,
    // require consent for that upstream host too.
    if let OllamaLocality::Remote(remote_host) = locality {
        let remote_target = match ConsentTarget::parse("ollama", remote_host) {
            Ok(t) => t,
            Err(ConsentError::CleartextRemoteNotAllowed) => {
                return ConsentDecision::NotConsented {
                    reason: ConsentDenyReason::CleartextRemoteNotAllowed,
                };
            }
            Err(_) => {
                return ConsentDecision::NotConsented {
                    reason: ConsentDenyReason::InvalidTarget,
                };
            }
        };
        if remote_target != *target {
            return check_hosted_target(store, &remote_target, recipients);
        }
    }

    base_decision
}

fn check_hosted_target(
    store: &dyn ConsentStore,
    target: &ConsentTarget,
    recipients: &[&str],
) -> ConsentDecision {
    if recipients.is_empty() {
        return ConsentDecision::NotConsented {
            reason: ConsentDenyReason::EmptyRecipients,
        };
    }
    let requested_recipients = match normalize_recipients(recipients) {
        Ok(list) => list,
        Err(_) => {
            return ConsentDecision::NotConsented {
                reason: ConsentDenyReason::InvalidTarget,
            };
        }
    };

    let raw = match store.load_raw() {
        Ok(Some(s)) => s,
        Ok(None) => {
            return ConsentDecision::NotConsented {
                reason: ConsentDenyReason::MissingFile,
            };
        }
        Err(ConsentError::FileTooLarge) => {
            return ConsentDecision::NotConsented {
                reason: ConsentDenyReason::FileTooLarge,
            };
        }
        Err(_) => {
            return ConsentDecision::NotConsented {
                reason: ConsentDenyReason::UnreadableFile,
            };
        }
    };

    let file = match parse_and_validate_file(&raw) {
        Ok(f) => f,
        Err(ConsentError::UnsupportedVersion { .. }) => {
            return ConsentDecision::NotConsented {
                reason: ConsentDenyReason::UnsupportedVersion,
            };
        }
        Err(ConsentError::TooManyRecords) => {
            return ConsentDecision::NotConsented {
                reason: ConsentDenyReason::TooManyRecords,
            };
        }
        Err(ConsentError::FileTooLarge) => {
            return ConsentDecision::NotConsented {
                reason: ConsentDenyReason::FileTooLarge,
            };
        }
        Err(_) => {
            return ConsentDecision::NotConsented {
                reason: ConsentDenyReason::InvalidJson,
            };
        }
    };

    let Some(record) = file.records.iter().find(|r| r.provider == target.provider) else {
        return ConsentDecision::NotConsented {
            reason: ConsentDenyReason::NoMatchingRecord,
        };
    };

    if record.host != target.host {
        return ConsentDecision::NotConsented {
            reason: ConsentDenyReason::HostChanged,
        };
    }
    if record.scheme != target.scheme || record.port != target.port {
        return ConsentDecision::NotConsented {
            reason: ConsentDenyReason::SchemeOrPortChanged,
        };
    }
    if requested_recipients
        .iter()
        .any(|req| !record.recipients.contains(req))
    {
        return ConsentDecision::NotConsented {
            reason: ConsentDenyReason::NewRecipient,
        };
    }

    ConsentDecision::Consented {
        accepted_at_unix_s: record.accepted_at_unix_s,
    }
}

fn parse_and_validate_file(raw: &str) -> Result<ConsentFile, ConsentError> {
    if raw.len() > MAX_CONSENT_FILE_BYTES {
        return Err(ConsentError::FileTooLarge);
    }
    let stripped = strip_single_bom(raw);
    let file: ConsentFile =
        serde_json::from_str(stripped).map_err(|_| ConsentError::InvalidSchema)?;

    if file.version != CONSENT_SCHEMA_VERSION {
        return Err(ConsentError::UnsupportedVersion {
            version: file.version,
        });
    }
    if file.records.len() > MAX_CONSENT_RECORDS {
        return Err(ConsentError::TooManyRecords);
    }

    let mut seen_providers = BTreeSet::new();
    for rec in &file.records {
        let provider_norm =
            normalize_provider_id(&rec.provider).map_err(|_| ConsentError::InvalidSchema)?;
        if provider_norm != rec.provider {
            return Err(ConsentError::InvalidSchema);
        }
        if !seen_providers.insert(provider_norm) {
            // Duplicate provider entries in a hand-edited file are ambiguous.
            return Err(ConsentError::InvalidSchema);
        }
        if rec.scheme != "https" && rec.scheme != "http" {
            return Err(ConsentError::InvalidSchema);
        }
        if rec.port == 0 || rec.host.is_empty() {
            return Err(ConsentError::InvalidSchema);
        }
        // Re-validate host and port through the same origin parser used for requests.
        let authority = if rec.host.contains(':') && !rec.host.starts_with('[') {
            format!("[{}]:{}", rec.host, rec.port)
        } else {
            format!("{}:{}", rec.host, rec.port)
        };
        let reconstructed = format!("{}://{authority}", rec.scheme);
        let (scheme, host, port) =
            parse_origin(&reconstructed).map_err(|_| ConsentError::InvalidSchema)?;
        if scheme != rec.scheme || host != rec.host || port != rec.port {
            return Err(ConsentError::InvalidSchema);
        }
        if rec.scheme == "http" && !is_loopback_host(&rec.host) {
            return Err(ConsentError::InvalidSchema);
        }
        if rec.accepted_at_unix_s == 0 {
            return Err(ConsentError::InvalidSchema);
        }
        let refs: Vec<&str> = rec.recipients.iter().map(String::as_str).collect();
        let norm_recipients =
            normalize_recipients(&refs).map_err(|_| ConsentError::InvalidSchema)?;
        if norm_recipients != rec.recipients {
            return Err(ConsentError::InvalidSchema);
        }
    }

    Ok(file)
}

fn normalize_recipients(recipients: &[&str]) -> Result<Vec<String>, ConsentError> {
    if recipients.is_empty() {
        return Err(ConsentError::InvalidRecipients);
    }
    let mut set = BTreeSet::new();
    for raw in recipients {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.len() > MAX_RECIPIENT_CHARS {
            return Err(ConsentError::InvalidRecipients);
        }
        let mut out = String::with_capacity(trimmed.len());
        let mut prev_space = false;
        for ch in trimmed.chars() {
            if ch == ' ' {
                if prev_space {
                    return Err(ConsentError::InvalidRecipients);
                }
                prev_space = true;
                out.push(' ');
            } else if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
                prev_space = false;
                out.push(ch.to_ascii_lowercase());
            } else {
                return Err(ConsentError::InvalidRecipients);
            }
        }
        set.insert(out);
    }
    if set.len() > MAX_CONSENT_RECIPIENTS {
        return Err(ConsentError::InvalidRecipients);
    }
    Ok(set.into_iter().collect())
}

fn strip_single_bom(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

/// Parses `scheme://host[:port][/...]` into `(scheme, lowercase_host, port)`,
/// inheriting the hardened URL checks from `crates/providers/src/http.rs`
/// (`95152fa`). Paths are stripped; queries, fragments, backslashes, and
/// embedded credentials are rejected.
fn parse_origin(raw: &str) -> Result<(String, String, u16), ConsentError> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty()
        || trimmed
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '\\' | '?' | '#'))
    {
        return Err(ConsentError::InvalidUrl);
    }
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return Err(ConsentError::InvalidUrl);
    };
    let scheme_lower = scheme.to_ascii_lowercase();
    let default_port = match scheme_lower.as_str() {
        "https" => 443u16,
        "http" => 80u16,
        _ => return Err(ConsentError::InvalidUrl),
    };

    let authority_end = rest.find('/').unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty() || authority.contains('@') {
        return Err(ConsentError::InvalidUrl);
    }

    let (host_raw, port) = split_host_port(authority, default_port)?;
    let host = host_raw.trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() {
        return Err(ConsentError::InvalidUrl);
    }

    Ok((scheme_lower, host, port))
}

fn split_host_port(authority: &str, default_port: u16) -> Result<(&str, u16), ConsentError> {
    if authority.starts_with('[') {
        let close = authority.find(']').ok_or(ConsentError::InvalidUrl)?;
        let host = &authority[..=close];
        let after = &authority[close + 1..];
        let port = if after.is_empty() {
            default_port
        } else if let Some(port_str) = after.strip_prefix(':') {
            parse_valid_port(port_str)?
        } else {
            return Err(ConsentError::InvalidUrl);
        };
        return Ok((host, port));
    }

    if authority.matches(':').count() > 1 {
        return Err(ConsentError::InvalidUrl);
    }

    match authority.split_once(':') {
        Some((host, port_str)) => Ok((host, parse_valid_port(port_str)?)),
        None => Ok((authority, default_port)),
    }
}

fn parse_valid_port(port_str: &str) -> Result<u16, ConsentError> {
    if port_str.is_empty() || !port_str.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ConsentError::InvalidUrl);
    }
    let port = port_str
        .parse::<u16>()
        .map_err(|_| ConsentError::InvalidUrl)?;
    if port == 0 {
        return Err(ConsentError::InvalidUrl);
    }
    Ok(port)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique_temp_path(label: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        std::env::temp_dir().join(format!(
            "helldive-consent-{label}-{}-{nanos}.json",
            std::process::id()
        ))
    }

    #[test]
    fn records_matches_replaces_host_and_checks_recipients() {
        let store = MemoryConsentStore::new();
        assert_eq!(
            check_consent(
                &store,
                "openai",
                "https://api.openai.com/v1",
                "gpt-test",
                &OllamaLocality::Unknown,
                &["openai"],
            ),
            ConsentDecision::NotConsented {
                reason: ConsentDenyReason::MissingFile
            }
        );

        let rec = record_consent(
            &store,
            "OpenAI",
            "https://api.openai.com/v1/responses",
            &["OpenAI"],
            1_798_620_000,
        )
        .expect("record ok");
        assert_eq!(rec.provider, "openai");
        assert_eq!(rec.scheme, "https");
        assert_eq!(rec.host, "api.openai.com");
        assert_eq!(rec.port, 443);
        assert_eq!(rec.recipients, vec!["openai"]);

        // Stored JSON never keeps paths.
        let raw = store.raw().expect("raw");
        assert!(!raw.contains("/v1/responses"));

        assert_eq!(
            require_consent(
                &store,
                "openai",
                "https://api.openai.com:443",
                "gpt-test",
                &OllamaLocality::Unknown,
                &["openai"],
            ),
            Ok(ConsentDecision::Consented {
                accepted_at_unix_s: 1_798_620_000
            })
        );

        // Changed host, lookalike host, port, and scheme all fail closed.
        for (url, expected) in [
            ("https://proxy.example.com", ConsentDenyReason::HostChanged),
            (
                "https://api.openai.com.evil.test",
                ConsentDenyReason::HostChanged,
            ),
            (
                "https://api.openai.com:8443",
                ConsentDenyReason::SchemeOrPortChanged,
            ),
            (
                "http://api.openai.com",
                ConsentDenyReason::CleartextRemoteNotAllowed,
            ),
        ] {
            assert_eq!(
                check_consent(
                    &store,
                    "openai",
                    url,
                    "gpt-test",
                    &OllamaLocality::Unknown,
                    &["openai"],
                ),
                ConsentDecision::NotConsented { reason: expected },
                "unexpected result for {url}"
            );
        }

        // New recipient triggers NotConsented.
        assert_eq!(
            check_consent(
                &store,
                "openai",
                "https://api.openai.com",
                "gpt-test",
                &OllamaLocality::Unknown,
                &["openai", "azure"],
            ),
            ConsentDecision::NotConsented {
                reason: ConsentDenyReason::NewRecipient
            }
        );

        // Recording a new host for the same provider replaces the earlier record.
        record_consent(
            &store,
            "openai",
            "https://eu.api.openai.com",
            &["openai", "Amazon Bedrock"],
            1_798_620_100,
        )
        .expect("replace ok");
        assert_eq!(list_consent_records(&store).expect("list").len(), 1);
        assert_eq!(
            check_consent(
                &store,
                "openai",
                "https://api.openai.com",
                "gpt-test",
                &OllamaLocality::Unknown,
                &["openai"],
            ),
            ConsentDecision::NotConsented {
                reason: ConsentDenyReason::HostChanged
            }
        );
        assert!(
            check_consent(
                &store,
                "openai",
                "https://eu.api.openai.com",
                "gpt-test",
                &OllamaLocality::Unknown,
                &["amazon bedrock", "openai"],
            )
            .is_allowed()
        );

        assert!(revoke_consent(&store, "openai").expect("revoke ok"));
        assert!(!revoke_consent(&store, "openai").expect("second revoke false"));
        assert_eq!(
            check_consent(
                &store,
                "openai",
                "https://eu.api.openai.com",
                "gpt-test",
                &OllamaLocality::Unknown,
                &["openai"],
            ),
            ConsentDecision::NotConsented {
                reason: ConsentDenyReason::NoMatchingRecord
            }
        );
    }

    #[test]
    fn enforces_loopback_ollama_three_state_locality_and_cloud_host_binding() {
        let store = MemoryConsentStore::new();

        // Non-Ollama loopback requires no consent.
        for url in [
            "http://127.0.0.1:1234",
            "http://localhost.:8000",
            "http://[::1]:8000",
            "http://[::ffff:127.0.0.1]:1234",
        ] {
            assert_eq!(
                check_consent(
                    &store,
                    "lmstudio",
                    url,
                    "local-m",
                    &OllamaLocality::Unknown,
                    &["lmstudio"],
                ),
                ConsentDecision::NotNeededLocal,
                "expected loopback allowed for {url}"
            );
        }

        // Loopback Ollama with Local + normal name -> NotNeededLocal.
        assert_eq!(
            check_consent(
                &store,
                "ollama",
                "http://127.0.0.1:11434",
                "llama3.2:latest",
                &OllamaLocality::Local,
                &["ollama"],
            ),
            ConsentDecision::NotNeededLocal
        );

        // Loopback Ollama with Unknown locality -> NotConsented (even for normal name).
        assert_eq!(
            check_consent(
                &store,
                "ollama",
                "http://127.0.0.1:11434",
                "llama3.2:latest",
                &OllamaLocality::Unknown,
                &["ollama"],
            ),
            ConsentDecision::NotConsented {
                reason: ConsentDenyReason::OllamaLocalityUnknown
            }
        );

        // Loopback Ollama with :cloud or -cloud suffix (including trailing :latest) and Local metadata -> NotConsented.
        for cloud_name in [
            "gemma4:cloud",
            "qwen3-coder:480b-cloud",
            "my-model:CLOUD",
            "foo-cloud:latest",
            "foo-cloud:LATEST",
            "foo:cloud:latest",
        ] {
            assert_eq!(
                check_consent(
                    &store,
                    "ollama",
                    "http://127.0.0.1:11434",
                    cloud_name,
                    &OllamaLocality::Local,
                    &["ollama"],
                ),
                ConsentDecision::NotConsented {
                    reason: ConsentDenyReason::CloudModelRequiresRemoteHost
                },
                "cloud name {cloud_name} must not pass as local"
            );

            // Non-Ollama providers on loopback must also never return NotNeededLocal
            // for :cloud or -cloud model names.
            for provider in ["lmstudio", "vllm", "openai-compatible"] {
                for locality in [&OllamaLocality::Local, &OllamaLocality::Unknown] {
                    assert_eq!(
                        check_consent(
                            &store,
                            provider,
                            "http://127.0.0.1:1234",
                            cloud_name,
                            locality,
                            &[provider],
                        ),
                        ConsentDecision::NotConsented {
                            reason: ConsentDenyReason::CloudModelRequiresRemoteHost
                        },
                        "{provider} with {cloud_name} must not pass as local"
                    );
                }
            }
        }

        // Harmless :latest names remain local.
        assert!(!is_ollama_cloud_model_name("llama3.2:latest"));
        assert!(!is_ollama_cloud_model_name("soundcloud:latest"));

        // Non-Ollama provider on loopback with Remote(host) checks consent for remote host.
        assert_eq!(
            check_consent(
                &store,
                "lmstudio",
                "http://127.0.0.1:1234",
                "aliased-local",
                &OllamaLocality::Remote("https://example.com".to_owned()),
                &["lmstudio"],
            ),
            ConsentDecision::NotConsented {
                reason: ConsentDenyReason::MissingFile
            }
        );

        // Missing model name fails closed on loopback Ollama.
        assert_eq!(
            check_consent(
                &store,
                "ollama",
                "http://127.0.0.1:11434",
                "   ",
                &OllamaLocality::Local,
                &["ollama"],
            ),
            ConsentDecision::NotConsented {
                reason: ConsentDenyReason::MissingModel
            }
        );

        // Local consent for 127.0.0.1:11434 must NEVER cover a Remote(host) cloud model.
        record_consent(
            &store,
            "ollama",
            "http://127.0.0.1:11434",
            &["ollama"],
            1_798_620_000,
        )
        .expect("local record");
        assert_eq!(
            check_consent(
                &store,
                "ollama",
                "http://127.0.0.1:11434",
                "my-alias",
                &OllamaLocality::Remote("https://ollama.com".to_owned()),
                &["ollama"],
            ),
            ConsentDecision::NotConsented {
                reason: ConsentDenyReason::HostChanged
            }
        );

        // Consent for the actual remote host satisfies the aliased cloud model.
        record_consent(
            &store,
            "ollama",
            "https://ollama.com",
            &["ollama"],
            1_798_620_050,
        )
        .expect("cloud record");
        assert_eq!(
            check_consent(
                &store,
                "ollama",
                "http://127.0.0.1:11434",
                "my-alias",
                &OllamaLocality::Remote("https://ollama.com".to_owned()),
                &["ollama"],
            ),
            ConsentDecision::Consented {
                accepted_at_unix_s: 1_798_620_050
            }
        );
    }

    #[test]
    fn rejects_bad_schema_unknown_version_extra_fields_cleartext_and_bad_urls() {
        // Unknown version.
        let bad_ver = MemoryConsentStore::with_raw(
            r#"{"version":2,"records":[{"provider":"openai","scheme":"https","host":"api.openai.com","port":443,"recipients":["openai"],"accepted_at_unix_s":1}]}"#,
        );
        assert_eq!(
            check_consent(
                &bad_ver,
                "openai",
                "https://api.openai.com",
                "m",
                &OllamaLocality::Unknown,
                &["openai"],
            ),
            ConsentDecision::NotConsented {
                reason: ConsentDenyReason::UnsupportedVersion
            }
        );

        // Extra fields like api_key or prompt fail closed.
        for bad_json in [
            r#"{"version":1,"api_key":"sk-nope","records":[]}"#,
            r#"{"version":1,"records":[{"provider":"openai","scheme":"https","host":"api.openai.com","port":443,"recipients":["openai"],"accepted_at_unix_s":1,"prompt":"secret"}]}"#,
            r#"{"version":1,"records":[{"provider":"openai","scheme":"https","host":"api.openai.com","port":443,"recipients":["openai"],"accepted_at_unix_s":1},{"provider":"openai","scheme":"https","host":"api.openai.com","port":443,"recipients":["openai"],"accepted_at_unix_s":2}]}"#,
            r#"not json"#,
            r#"{"version":1,"records":[{"provider":"openai","scheme":"http","host":"api.openai.com","port":80,"recipients":["openai"],"accepted_at_unix_s":1}]}"#,
        ] {
            let s = MemoryConsentStore::with_raw(bad_json);
            assert_eq!(
                check_consent(
                    &s,
                    "openai",
                    "https://api.openai.com",
                    "m",
                    &OllamaLocality::Unknown,
                    &["openai"],
                ),
                ConsentDecision::NotConsented {
                    reason: ConsentDenyReason::InvalidJson
                },
                "expected InvalidJson for {bad_json}"
            );
        }

        // BOM-prefixed valid JSON is accepted.
        let bom = MemoryConsentStore::with_raw(
            "\u{feff}{\"version\":1,\"records\":[{\"provider\":\"openai\",\"scheme\":\"https\",\"host\":\"api.openai.com\",\"port\":443,\"recipients\":[\"openai\"],\"accepted_at_unix_s\":42}]}",
        );
        assert_eq!(
            check_consent(
                &bom,
                "openai",
                "https://api.openai.com",
                "m",
                &OllamaLocality::Unknown,
                &["openai"],
            ),
            ConsentDecision::Consented {
                accepted_at_unix_s: 42
            }
        );

        // Non-loopback http://, bad URLs, query strings, timestamps, and empty recipients rejected.
        let store = MemoryConsentStore::new();
        for bad_url in [
            "http://api.openai.com",
            "http://example.com:8000",
            "https://api.openai.com?key=sk-nope",
            "https://api.openai.com#frag",
            "https://user:pass@api.openai.com",
            "https://api.openai.com\\evil",
            "http://[::1]evil.example",
            "http://127.0.0.1:0",
            "http://127.0.0.1:99999",
            "http://127.0.0.1:abc",
            "ftp://api.openai.com",
        ] {
            assert!(
                record_consent(&store, "openai", bad_url, &["openai"], 100).is_err(),
                "expected error for {bad_url}"
            );
        }
        assert_eq!(
            record_consent(&store, "openai", "https://api.openai.com", &[], 100),
            Err(ConsentError::InvalidRecipients)
        );
        // Empty recipients on check/require returns its own EmptyRecipients deny reason.
        assert_eq!(
            check_consent(
                &store,
                "openai",
                "https://api.openai.com",
                "gpt-test",
                &OllamaLocality::Unknown,
                &[],
            ),
            ConsentDecision::NotConsented {
                reason: ConsentDenyReason::EmptyRecipients
            }
        );
        assert_eq!(
            require_consent(
                &store,
                "openai",
                "https://api.openai.com",
                "gpt-test",
                &OllamaLocality::Unknown,
                &[],
            ),
            Err(ConsentDenyReason::EmptyRecipients)
        );
        assert_eq!(
            check_consent(
                &store,
                "openai",
                "https://api.openai.com",
                "gpt-test",
                &OllamaLocality::Unknown,
                &["sk=bad"],
            ),
            ConsentDecision::NotConsented {
                reason: ConsentDenyReason::InvalidTarget
            }
        );
        assert_eq!(
            record_consent(&store, "openai", "https://api.openai.com", &["sk=bad"], 100),
            Err(ConsentError::InvalidRecipients)
        );
        assert_eq!(
            record_consent(&store, "openai", "https://api.openai.com", &["openai"], 0),
            Err(ConsentError::InvalidTimestamp)
        );
    }

    #[test]
    fn file_store_handles_atomic_writes_bom_unreadable_dir_and_size_cap() {
        let path = unique_temp_path("roundtrip");
        let store = FileConsentStore::new(&path);

        record_consent(
            &store,
            "anthropic",
            "https://api.anthropic.com",
            &["anthropic"],
            1_798_620_000,
        )
        .expect("write");
        record_consent(
            &store,
            "openrouter",
            "https://openrouter.ai",
            &["openrouter", "anthropic"],
            1_798_620_001,
        )
        .expect("overwrite");
        assert_eq!(list_consent_records(&store).expect("list").len(), 2);

        // Oversized file fails closed.
        let big = " ".repeat(MAX_CONSENT_FILE_BYTES + 1);
        fs::write(&path, big).expect("write big");
        assert_eq!(
            check_consent(
                &store,
                "anthropic",
                "https://api.anthropic.com",
                "m",
                &OllamaLocality::Unknown,
                &["anthropic"],
            ),
            ConsentDecision::NotConsented {
                reason: ConsentDenyReason::FileTooLarge
            }
        );
        let _ = fs::remove_file(&path);

        // Directory instead of file fails closed as UnreadableFile.
        let dir_path = unique_temp_path("dir");
        fs::create_dir_all(&dir_path).expect("mkdir");
        let dir_store = FileConsentStore::new(&dir_path);
        assert_eq!(
            check_consent(
                &dir_store,
                "anthropic",
                "https://api.anthropic.com",
                "m",
                &OllamaLocality::Unknown,
                &["anthropic"],
            ),
            ConsentDecision::NotConsented {
                reason: ConsentDenyReason::UnreadableFile
            }
        );
        let _ = fs::remove_dir_all(&dir_path);
    }

    #[test]
    fn h3_cloud_model_name_strips_shared_invisible_format_chars() {
        for ch in [
            '\u{00AD}', '\u{034F}', '\u{061C}', '\u{180E}', '\u{200B}', '\u{2060}', '\u{2062}',
            '\u{206A}', '\u{FEFF}',
        ] {
            let model = format!("gemma4:cloud{ch}");
            assert!(
                is_ollama_cloud_model_name(&model),
                "cloud suffix with invisible char U+{:04X} must still be detected",
                ch as u32
            );
        }
    }
}
