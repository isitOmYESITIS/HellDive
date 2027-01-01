//! Typed Tauri IPC commands bridged to HellDive's desktop state.
//!
//! Security rules:
//! - API keys are **write-only** at the IPC boundary: stored via
//!   `helldive_privacy::CredentialStore` (`Win32CredentialStore` in production)
//!   and never returned, logged, or included in error messages.
//! - Every settings patch is strictly allowlisted, type-checked, range-checked,
//!   and applied atomically.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(not(windows))]
use helldive_privacy::FakeCredentialStore;
#[cfg(windows)]
use helldive_privacy::Win32CredentialStore;
use helldive_privacy::{
    CredentialStore, PrivacyRedactor, SharedRedactor, check_private_target_exe,
    normalize_provider_id,
};
use helldive_protocol::traits::HookEvent;
#[cfg(windows)]
use helldive_win_backend::Win32HookBackend;
use helldive_win_backend::{HeldState, WindowInfo, filter_private_candidate};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_autostart::ManagerExt as _;

use crate::brain_log::{BrainLog, MAX_DIAGNOSTIC_TAIL_BYTES, default_brain_log_path};
use crate::readiness::{ReadinessReport, default_readiness_path, write_readiness_atomic};
use crate::runtime::{
    RuntimeContext, companion_json_fields, spawn_task_session, sync_consent_setting,
};
use crate::voice::VoicePipeline;
use crate::win32_windows;

const KEYED_PROVIDERS: &[&str] = &[
    "openrouter",
    "openai",
    "anthropic",
    "gemini",
    "deepseek",
    "vercel",
];
const KEYLESS_PROVIDERS: &[&str] = &["demo", "ollama", "lmstudio", "vllm", "chatgpt"];
const ALLOWED_WINDOWS: &[&str] = &["popover", "onboarding", "settings", "overlay", "confirm"];
const MAX_TASK_TEXT_CHARS: usize = 4_000;
const MAX_CONFIRM_ID_CHARS: usize = 64;
const MAX_EXCLUDED_APPS: usize = 64;
const MAX_SETTING_STR_CHARS: usize = 256;
const MAX_LISTED_WINDOWS: usize = 128;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppStateSnapshot {
    pub mode: String,
    pub target_app: Option<String>,
    pub live_on: bool,
    pub status_label: String,
    pub status_tone: String,
    pub destination_label: String,
    pub settings: Value,
    pub drawings: Vec<Value>,
}

impl Default for AppStateSnapshot {
    fn default() -> Self {
        Self {
            mode: "background".to_string(),
            target_app: None,
            live_on: false,
            status_label: "Ready".to_string(),
            status_tone: "ready".to_string(),
            destination_label: "Demo (offline)".to_string(),
            settings: default_settings(),
            drawings: Vec::new(),
        }
    }
}

fn default_settings() -> Value {
    let entries: [(&str, Value); 43] = [
        ("provider", json!("demo")),
        ("model", json!("demo")),
        ("decider", json!("local")),
        ("liveProvider", json!("gemini-live:gemini-live-1")),
        ("grounder", json!("")),
        ("ollamaUrl", json!("http://127.0.0.1:11434")),
        ("ollamaThink", json!(false)),
        ("lmstudioUrl", json!("http://127.0.0.1:1234")),
        ("vllmUrl", json!("http://127.0.0.1:8000")),
        ("dexterUrl", json!("")),
        ("sttMode", json!("off")),
        ("localSpeechModel", json!("parakeet:v3")),
        ("sttLanguage", json!("")),
        ("sttEarly", json!("auto")),
        ("speakReplies", json!(false)),
        ("ttsBackend", json!("windows-offline")),
        ("captureScope", json!("screen")),
        ("hidePasswordManagers", json!(true)),
        ("excludedApps", json!([])),
        ("appNotesEnabled", json!(true)),
        ("memoryEnabled", json!(true)),
        ("driveAllowed", json!(false)),
        ("confirmations", json!(true)),
        ("countdownS", json!(5)),
        ("speed", json!(0.5)),
        ("showBuddy", json!(true)),
        ("showFloatingDot", json!(true)),
        ("dotX", json!(0.96)),
        ("dotY", json!(0.78)),
        ("followCursor", json!(true)),
        ("drawingOn", json!(true)),
        ("cursorSpeed", json!("normal")),
        ("pointerTolerance", json!("normal")),
        ("pttShortcut", json!("Ctrl+Space")),
        ("wsServerEnabled", json!(false)),
        ("wsPort", json!(8765)),
        ("autoStartBrain", json!(true)),
        ("autostart", json!(false)),
        ("logSessions", json!(false)),
        ("autoUpdateCheck", json!(false)),
        ("drawVisible", json!(false)),
        ("consentAccepted", json!(false)),
        ("onboardingComplete", json!(false)),
    ];
    let mut map = serde_json::Map::with_capacity(entries.len());
    for (k, v) in entries {
        map.insert(k.to_string(), v);
    }
    Value::Object(map)
}

pub struct DesktopState {
    pub inner: Mutex<AppStateSnapshot>,
    pub credentials: Arc<dyn CredentialStore>,
    pub redactor: SharedRedactor,
    pub settings_path: Option<PathBuf>,
    pub readiness_path: Option<PathBuf>,
    pub brain_log: Option<BrainLog>,
    pub mic_active: AtomicBool,
    pub hook_active: AtomicBool,
    pub hook_stop: Arc<AtomicBool>,
    pub hook_error: Mutex<Option<String>>,
    pub held_inputs: Mutex<HeldState>,
    pub runtime: Arc<RuntimeContext>,
    pub voice: Arc<VoicePipeline>,
    #[cfg(windows)]
    pub hook_backend: Mutex<Option<Arc<Win32HookBackend>>>,
}

fn default_settings_path() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    if base.is_empty() {
        return None;
    }
    Some(PathBuf::from(base).join("HellDive").join("settings.json"))
}

const MAX_SETTINGS_FILE_BYTES: u64 = 256 * 1024;

fn load_persisted_settings(path: &Path, snap: &mut AppStateSnapshot) {
    let Ok(meta) = fs::metadata(path) else {
        return;
    };
    if !meta.is_file() || meta.len() > MAX_SETTINGS_FILE_BYTES {
        return;
    }
    let Ok(raw) = fs::read_to_string(path) else {
        return;
    };
    let Ok(value) = serde_json::from_str::<Value>(&raw) else {
        return;
    };
    let Some(map) = value.as_object() else {
        return;
    };
    // Apply each validated key individually so a single stale field cannot wipe valid prefs.
    for (k, v) in map {
        let mut single = serde_json::Map::new();
        single.insert(k.clone(), v.clone());
        let _ = apply_settings_patch(snap, &Value::Object(single));
    }
}

fn save_persisted_settings(path: &Path, settings: &Value) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| format!("create settings dir failed: {e}"))?;
    }
    let json = serde_json::to_string_pretty(settings)
        .map_err(|e| format!("serialize settings failed: {e}"))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json).map_err(|e| format!("write settings tmp failed: {e}"))?;
    if let Err(err) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("rename settings failed: {err}"));
    }
    Ok(())
}

impl Default for DesktopState {
    fn default() -> Self {
        #[cfg(windows)]
        let credentials: Arc<dyn CredentialStore> = Arc::new(Win32CredentialStore);
        #[cfg(not(windows))]
        let credentials: Arc<dyn CredentialStore> = Arc::new(FakeCredentialStore::new());
        let redactor = SharedRedactor::new(PrivacyRedactor::new());
        let runtime = Arc::new(RuntimeContext::production(redactor.clone()));
        let settings_path = default_settings_path();
        let mut snap = AppStateSnapshot::default();
        if let Some(ref path) = settings_path {
            load_persisted_settings(path, &mut snap);
        }
        let provider = snap
            .settings
            .get("provider")
            .and_then(Value::as_str)
            .unwrap_or("demo")
            .to_owned();
        if !is_state_provider_local(&snap.settings, &provider)
            && runtime
                .consent_readiness(&snap.settings, &provider, false)
                .0
                == "ok"
            && let Some(obj) = snap.settings.as_object_mut()
        {
            obj.insert("consentAccepted".to_string(), json!(true));
        }

        Self {
            inner: Mutex::new(snap),
            credentials,
            redactor,
            settings_path,
            readiness_path: default_readiness_path(),
            brain_log: default_brain_log_path().map(BrainLog::new),
            mic_active: AtomicBool::new(false),
            hook_active: AtomicBool::new(false),
            hook_stop: Arc::new(AtomicBool::new(false)),
            hook_error: Mutex::new(None),
            held_inputs: Mutex::new(HeldState::new()),
            runtime,
            voice: Arc::new(VoicePipeline::new()),
            #[cfg(windows)]
            hook_backend: Mutex::new(None),
        }
    }
}

impl DesktopState {
    #[cfg(test)]
    pub(crate) fn for_test(
        credentials: Arc<dyn CredentialStore>,
        readiness_path: Option<PathBuf>,
    ) -> Self {
        let redactor = SharedRedactor::new(PrivacyRedactor::new());
        let runtime = Arc::new(RuntimeContext::for_test(redactor.clone()));
        Self {
            inner: Mutex::new(AppStateSnapshot::default()),
            credentials,
            redactor,
            settings_path: None,
            readiness_path,
            brain_log: None,
            mic_active: AtomicBool::new(false),
            hook_active: AtomicBool::new(false),
            hook_stop: Arc::new(AtomicBool::new(false)),
            hook_error: Mutex::new(None),
            held_inputs: Mutex::new(HeldState::new()),
            runtime,
            voice: Arc::new(VoicePipeline::new()),
            #[cfg(windows)]
            hook_backend: Mutex::new(None),
        }
    }

    /// Saves non-secret UI settings atomically to `%LOCALAPPDATA%\HellDive\settings.json`.
    pub fn persist_settings(&self) {
        let Some(ref path) = self.settings_path else {
            return;
        };
        let snapshot = self.inner.lock().ok().map(|g| g.settings.clone());
        if let Some(settings) = snapshot
            && let Err(err) = save_persisted_settings(path, &settings)
        {
            self.log_event("WARN", "settings_save_failed", &err);
        }
    }

    /// Releases any tracked held keys or mouse buttons in reverse press order.
    pub fn release_held_inputs(&self) -> Vec<String> {
        let Ok(mut held) = self.held_inputs.lock() else {
            return Vec::new();
        };
        #[cfg(windows)]
        {
            helldive_win_backend::release_all_win32(&mut held)
        }
        #[cfg(not(windows))]
        {
            held.drain_reverse()
                .into_iter()
                .map(|i| i.label())
                .collect()
        }
    }

    /// Applies one global hook transition to desktop state and returns the
    /// sanitized IPC payload to emit on `helldive://hook-event`.
    pub fn handle_hook_event(&self, event: &HookEvent) -> (bool, Value) {
        if matches!(
            event,
            HookEvent::EmergencyStop
                | HookEvent::UserTakeover { .. }
                | HookEvent::HookFailed { .. }
        ) {
            self.runtime.session_stop.store(true, Ordering::Release);
            self.runtime.hook_bridge.push(event.clone());
            self.runtime.confirm_handler.cancel_all();
        }
        if matches!(
            event,
            HookEvent::EmergencyStop | HookEvent::HookFailed { .. }
        ) {
            self.voice.stop_all();
            let released = self.release_held_inputs();
            if !released.is_empty() {
                self.log_event(
                    "INFO",
                    "held_inputs_released",
                    &format!("count={}", released.len()),
                );
            }
        }

        let mut mic = self.mic_active.load(Ordering::Acquire);
        let mut hook_ok = self.hook_active.load(Ordering::Acquire);
        let (should_stop, payload, log_info) = if let Ok(mut guard) = self.inner.lock() {
            apply_hook_event(&mut guard, &mut mic, &mut hook_ok, event)
        } else {
            return (
                false,
                json!({ "kind": "hook-failed", "message": "state lock poisoned" }),
            );
        };
        self.mic_active.store(mic, Ordering::Release);
        self.hook_active.store(hook_ok, Ordering::Release);
        if let HookEvent::HookFailed { message } = event
            && let Ok(mut err) = self.hook_error.lock()
        {
            *err = Some(self.redactor.scrub_for_storage(message));
        }
        if let Some((level, tag, detail)) = log_info {
            self.log_event(level, tag, &detail);
        }
        (should_stop, payload)
    }

    /// Writes a scrubbed diagnostic line to rotating `brain.log` when enabled.
    pub fn log_event(&self, level: &str, event: &str, detail: &str) {
        if let Some(ref log) = self.brain_log {
            let _ = log.append_event(&self.redactor, level, event, detail);
        }
    }

    /// Queries boolean key presence without ever reading key bytes into IPC.
    fn key_presence_map(&self) -> BTreeMap<String, bool> {
        let mut out = BTreeMap::new();
        for p in KEYLESS_PROVIDERS {
            out.insert((*p).to_string(), true);
        }
        for p in KEYED_PROVIDERS {
            let present = self.credentials.has_key(p).unwrap_or(false);
            out.insert((*p).to_string(), present);
        }
        out
    }

    /// Builds a non-secret `ReadinessReport` and persists it atomically when configured.
    pub fn persist_readiness(&self) {
        let Some(ref path) = self.readiness_path else {
            return;
        };
        let Ok(guard) = self.inner.lock() else {
            return;
        };
        let report = ReadinessReport {
            app: format!("HellDive/{}", env!("CARGO_PKG_VERSION")),
            platform: "windows-x86_64",
            mode: guard.mode.clone(),
            provider: guard
                .settings
                .get("provider")
                .and_then(Value::as_str)
                .unwrap_or("demo")
                .to_string(),
            ptt_shortcut: guard
                .settings
                .get("pttShortcut")
                .and_then(Value::as_str)
                .unwrap_or("Ctrl+Space")
                .to_string(),
            consent_accepted: guard
                .settings
                .get("consentAccepted")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            onboarding_complete: guard
                .settings
                .get("onboardingComplete")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            key_present: self.key_presence_map(),
            updated_at_ms: ReadinessReport::now_ms(),
        };
        drop(guard);
        let _ = write_readiness_atomic(path, &report);
    }
}

fn is_valid_mode(mode: &str) -> bool {
    matches!(mode, "dry-run" | "background" | "drive" | "guide")
}

fn is_loopback_host(host: &str) -> bool {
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

fn split_authority_host_port(authority: &str, default_port: u16) -> Result<(&str, u16), String> {
    let parse_port = |raw: &str| -> Result<u16, String> {
        if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
            return Err("URL port must be numeric".to_string());
        }
        let port = raw
            .parse::<u16>()
            .map_err(|_| "URL port is out of range".to_string())?;
        if port == 0 {
            return Err("URL port must be nonzero".to_string());
        }
        Ok(port)
    };
    if authority.starts_with('[') {
        let close = authority
            .find(']')
            .ok_or_else(|| "malformed IPv6 host in URL".to_string())?;
        let host = &authority[..=close];
        let tail = &authority[close + 1..];
        if tail.is_empty() {
            return Ok((host, default_port));
        }
        let port_str = tail
            .strip_prefix(':')
            .ok_or_else(|| "malformed port in URL".to_string())?;
        return Ok((host, parse_port(port_str)?));
    }
    match authority.split_once(':') {
        Some((host, port_str)) => Ok((host, parse_port(port_str)?)),
        None => Ok((authority, default_port)),
    }
}

fn validate_endpoint_url(
    raw: &str,
    key: &str,
    allow_empty: bool,
    ws_mode: bool,
) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return if allow_empty {
            Ok(String::new())
        } else {
            Err(format!("setting `{key}` cannot be empty"))
        };
    }
    if trimmed
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '\\' | '?' | '#'))
    {
        return Err(format!("setting `{key}` contains invalid URL characters"));
    }
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return Err(format!("setting `{key}` must include a URL scheme"));
    };
    let scheme_lower = scheme.to_ascii_lowercase();
    let (default_port, is_cleartext) = if ws_mode {
        match scheme_lower.as_str() {
            "wss" => (443u16, false),
            "ws" => (80u16, true),
            _ => return Err(format!("setting `{key}` must use ws:// or wss://")),
        }
    } else {
        match scheme_lower.as_str() {
            "https" => (443u16, false),
            "http" => (80u16, true),
            _ => return Err(format!("setting `{key}` must use http:// or https://")),
        }
    };
    let authority_end = rest.find('/').unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty() || authority.contains('@') {
        return Err(format!("setting `{key}` has an invalid authority"));
    }
    let (host, _port) =
        split_authority_host_port(authority, default_port).map_err(|e| format!("`{key}`: {e}"))?;
    if host.is_empty() {
        return Err(format!("setting `{key}` is missing a host"));
    }
    if is_cleartext && !is_loopback_host(host) {
        return Err(format!(
            "setting `{key}` allows cleartext only on loopback hosts"
        ));
    }
    Ok(trimmed.trim_end_matches('/').to_string())
}

fn url_is_loopback(raw: &str) -> bool {
    let Some((scheme, rest)) = raw.trim().split_once("://") else {
        return false;
    };
    let default_port = if scheme.eq_ignore_ascii_case("https") {
        443u16
    } else if scheme.eq_ignore_ascii_case("http") {
        80u16
    } else {
        return false;
    };
    let authority_end = rest.find('/').unwrap_or(rest.len());
    let Ok((host, _port)) = split_authority_host_port(&rest[..authority_end], default_port) else {
        return false;
    };
    is_loopback_host(host)
}

fn is_state_provider_local(settings: &Value, provider: &str) -> bool {
    match provider {
        "demo" => true,
        "ollama" => settings
            .get("ollamaUrl")
            .and_then(Value::as_str)
            .is_some_and(url_is_loopback),
        "lmstudio" => settings
            .get("lmstudioUrl")
            .and_then(Value::as_str)
            .is_some_and(url_is_loopback),
        "vllm" => settings
            .get("vllmUrl")
            .and_then(Value::as_str)
            .is_some_and(url_is_loopback),
        _ => false,
    }
}

fn is_live_blocked_stt(stt_mode: &str) -> bool {
    matches!(stt_mode, "on-device" | "whisper-local")
}

fn destination_label_for(settings: &Value, provider: &str, target_app: Option<&str>) -> String {
    let local = is_state_provider_local(settings, provider);
    match target_app {
        Some(exe) => format!("Private ({exe}) -> {provider}"),
        None if provider == "demo" => "Demo (offline)".to_string(),
        None if provider == "ollama" && local => "Ollama (local)".to_string(),
        None if provider == "lmstudio" && local => "LM Studio (local)".to_string(),
        None if provider == "vllm" && local => "vLLM (local)".to_string(),
        None => format!("Screen -> {provider}"),
    }
}

fn validate_short_string(val: &Value, key: &str, max_chars: usize) -> Result<String, String> {
    let s = val
        .as_str()
        .ok_or_else(|| format!("setting `{key}` must be a string"))?;
    if s.chars().any(char::is_control) {
        return Err(format!("setting `{key}` contains control characters"));
    }
    if s.chars().count() > max_chars {
        return Err(format!("setting `{key}` exceeds {max_chars} chars"));
    }
    Ok(s.to_string())
}

fn validate_settings_patch(patch: &Value) -> Result<serde_json::Map<String, Value>, String> {
    let obj = patch
        .as_object()
        .ok_or_else(|| "settings patch must be a JSON object".to_string())?;
    let mut validated = serde_json::Map::with_capacity(obj.len());

    for (key, value) in obj {
        match key.as_str() {
            "ollamaThink"
            | "speakReplies"
            | "hidePasswordManagers"
            | "appNotesEnabled"
            | "memoryEnabled"
            | "driveAllowed"
            | "confirmations"
            | "showBuddy"
            | "showFloatingDot"
            | "followCursor"
            | "drawingOn"
            | "wsServerEnabled"
            | "autoStartBrain"
            | "autostart"
            | "logSessions"
            | "autoUpdateCheck"
            | "drawVisible"
            | "consentAccepted"
            | "onboardingComplete" => {
                if !value.is_boolean() {
                    return Err(format!("setting `{key}` must be a boolean"));
                }
                validated.insert(key.clone(), value.clone());
            }
            "provider" => {
                let s = validate_short_string(value, key, 64)?;
                if !KEYED_PROVIDERS.contains(&s.as_str())
                    && !KEYLESS_PROVIDERS.contains(&s.as_str())
                {
                    return Err(format!("unsupported provider `{s}`"));
                }
                validated.insert(key.clone(), Value::String(s));
            }
            "sttMode" => {
                let s = validate_short_string(value, key, 32)?;
                if !matches!(s.as_str(), "cloud" | "whisper-local" | "on-device" | "off") {
                    return Err("invalid sttMode".to_string());
                }
                validated.insert(key.clone(), Value::String(s));
            }
            "localSpeechModel" => {
                let s = validate_short_string(value, key, 32)?;
                if !matches!(
                    s.as_str(),
                    "parakeet:v3" | "canary:180m-flash" | "whisper:small" | "whisper:turbo"
                ) {
                    return Err("invalid localSpeechModel".to_string());
                }
                validated.insert(key.clone(), Value::String(s));
            }
            "sttEarly" => {
                let s = validate_short_string(value, key, 16)?;
                if !matches!(s.as_str(), "auto" | "on" | "off") {
                    return Err("invalid sttEarly".to_string());
                }
                validated.insert(key.clone(), Value::String(s));
            }
            "ttsBackend" => {
                let s = validate_short_string(value, key, 32)?;
                if !matches!(s.as_str(), "windows-offline" | "openai") {
                    return Err("invalid ttsBackend".to_string());
                }
                validated.insert(key.clone(), Value::String(s));
            }
            "captureScope" => {
                let s = validate_short_string(value, key, 16)?;
                if !matches!(s.as_str(), "screen" | "app") {
                    return Err("invalid captureScope".to_string());
                }
                validated.insert(key.clone(), Value::String(s));
            }
            "cursorSpeed" => {
                let s = validate_short_string(value, key, 16)?;
                if !matches!(s.as_str(), "slow" | "normal" | "fast") {
                    return Err("invalid cursorSpeed".to_string());
                }
                validated.insert(key.clone(), Value::String(s));
            }
            "pointerTolerance" => {
                let s = validate_short_string(value, key, 16)?;
                if !matches!(s.as_str(), "normal" | "assistive") {
                    return Err("invalid pointerTolerance".to_string());
                }
                validated.insert(key.clone(), Value::String(s));
            }
            "ollamaUrl" | "lmstudioUrl" | "vllmUrl" => {
                let s = validate_short_string(value, key, MAX_SETTING_STR_CHARS)?;
                let clean = validate_endpoint_url(&s, key, false, false)?;
                validated.insert(key.clone(), Value::String(clean));
            }
            "dexterUrl" => {
                let s = validate_short_string(value, key, MAX_SETTING_STR_CHARS)?;
                let clean = validate_endpoint_url(&s, key, true, true)?;
                validated.insert(key.clone(), Value::String(clean));
            }
            "model" | "decider" | "liveProvider" | "grounder" | "sttLanguage" | "pttShortcut" => {
                let s = validate_short_string(value, key, MAX_SETTING_STR_CHARS)?;
                validated.insert(key.clone(), Value::String(s));
            }
            "countdownS" => {
                let n = value
                    .as_u64()
                    .ok_or_else(|| "setting `countdownS` must be an integer".to_string())?;
                if !(1..=60).contains(&n) {
                    return Err("setting `countdownS` must be between 1 and 60".to_string());
                }
                validated.insert(key.clone(), json!(n));
            }
            "wsPort" => {
                let n = value
                    .as_u64()
                    .ok_or_else(|| "setting `wsPort` must be an integer".to_string())?;
                if !(1024..=65535).contains(&n) {
                    return Err("setting `wsPort` must be between 1024 and 65535".to_string());
                }
                validated.insert(key.clone(), json!(n));
            }
            "speed" => {
                let f = value
                    .as_f64()
                    .ok_or_else(|| "setting `speed` must be a number".to_string())?;
                if !f.is_finite() || !(0.0..=1.0).contains(&f) {
                    return Err("setting `speed` must be finite in [0.0, 1.0]".to_string());
                }
                validated.insert(key.clone(), json!(f));
            }
            "dotX" | "dotY" => {
                let f = value
                    .as_f64()
                    .ok_or_else(|| format!("setting `{key}` must be a number"))?;
                if !f.is_finite() || !(0.0..=1.0).contains(&f) {
                    return Err(format!("setting `{key}` must be finite in [0.0, 1.0]"));
                }
                validated.insert(key.clone(), json!(f));
            }
            "excludedApps" => {
                let arr = value
                    .as_array()
                    .ok_or_else(|| "setting `excludedApps` must be an array".to_string())?;
                if arr.len() > MAX_EXCLUDED_APPS {
                    return Err(format!(
                        "setting `excludedApps` exceeds {MAX_EXCLUDED_APPS} entries"
                    ));
                }
                let mut clean = Vec::with_capacity(arr.len());
                for item in arr {
                    let s = validate_short_string(item, "excludedApps[]", 128)?;
                    let trimmed = s.trim();
                    if trimmed.is_empty() {
                        return Err("setting `excludedApps` entries cannot be empty".to_string());
                    }
                    clean.push(Value::String(trimmed.to_string()));
                }
                validated.insert(key.clone(), Value::Array(clean));
            }
            other => {
                return Err(format!("unknown setting key `{other}`"));
            }
        }
    }
    Ok(validated)
}

fn apply_mode_update(guard: &mut AppStateSnapshot, mode: &str) -> Result<(), String> {
    if !is_valid_mode(mode) {
        return Err("invalid mode".to_string());
    }
    let drive_allowed = guard
        .settings
        .get("driveAllowed")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if mode == "drive" && !drive_allowed {
        return Err("Drive mode is disabled in Safety settings".to_string());
    }
    guard.mode = mode.to_string();
    Ok(())
}

fn apply_target_update(guard: &mut AppStateSnapshot, exe: Option<String>) -> Result<(), String> {
    let clean = match exe {
        None => None,
        Some(raw) => {
            if raw.chars().any(char::is_control) {
                return Err("target app contains control characters".to_string());
            }
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                None
            } else {
                check_private_target_exe(trimmed).map_err(|e| e.to_string())?;
                Some(trimmed.to_string())
            }
        }
    };
    let provider = guard
        .settings
        .get("provider")
        .and_then(Value::as_str)
        .unwrap_or("demo")
        .to_string();
    guard.destination_label = destination_label_for(&guard.settings, &provider, clean.as_deref());
    guard.target_app = clean;
    Ok(())
}

fn apply_live_update(guard: &mut AppStateSnapshot, on: bool) -> Result<(), String> {
    if on {
        let stt_mode = guard
            .settings
            .get("sttMode")
            .and_then(Value::as_str)
            .unwrap_or("off");
        if is_live_blocked_stt(stt_mode) {
            return Err("Live mode is disabled while voice stays on this PC".to_string());
        }
    }
    guard.live_on = on;
    guard.status_label = if on {
        "Live active".to_string()
    } else {
        "Ready".to_string()
    };
    guard.status_tone = if on {
        "active".to_string()
    } else {
        "ready".to_string()
    };
    Ok(())
}

#[cfg(test)]
fn validate_and_apply_task(
    guard: &mut AppStateSnapshot,
    text: &str,
    mode: &str,
) -> Result<String, String> {
    validate_and_apply_task_with_consent(guard, text, mode, false)
}

fn validate_and_apply_task_with_consent(
    guard: &mut AppStateSnapshot,
    text: &str,
    mode: &str,
    disk_consented: bool,
) -> Result<String, String> {
    if text.chars().any(char::is_control) {
        return Err("task text contains control characters".to_string());
    }
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("task text cannot be empty".to_string());
    }
    if trimmed.chars().count() > MAX_TASK_TEXT_CHARS {
        return Err(format!("task text exceeds {MAX_TASK_TEXT_CHARS} chars"));
    }
    apply_mode_update(guard, mode)?;
    let provider = guard
        .settings
        .get("provider")
        .and_then(Value::as_str)
        .unwrap_or("demo");
    let consent = guard
        .settings
        .get("consentAccepted")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        || disk_consented;
    if !is_state_provider_local(&guard.settings, provider) && !consent {
        return Err(
            "accept privacy disclosure before sending data to a cloud provider".to_string(),
        );
    }
    guard.status_label = "Working".to_string();
    guard.status_tone = "active".to_string();
    Ok(trimmed.to_string())
}

fn apply_settings_patch(
    guard: &mut AppStateSnapshot,
    patch: &Value,
) -> Result<(Option<bool>, Option<bool>), String> {
    let validated = validate_settings_patch(patch)?;
    let draw_visible_change = validated.get("drawVisible").and_then(Value::as_bool);
    let autostart_change = validated.get("autostart").and_then(Value::as_bool);

    let dst = guard
        .settings
        .as_object_mut()
        .ok_or_else(|| "internal settings object corrupted".to_string())?;
    for (k, v) in validated {
        dst.insert(k, v);
    }

    let provider = dst
        .get("provider")
        .and_then(Value::as_str)
        .unwrap_or("demo")
        .to_string();
    let stt_mode = dst
        .get("sttMode")
        .and_then(Value::as_str)
        .unwrap_or("off")
        .to_string();
    let drive_allowed = dst
        .get("driveAllowed")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    if is_live_blocked_stt(&stt_mode) {
        guard.live_on = false;
    }
    if !drive_allowed && guard.mode == "drive" {
        guard.mode = "background".to_string();
    }
    guard.destination_label =
        destination_label_for(&guard.settings, &provider, guard.target_app.as_deref());
    Ok((draw_visible_change, autostart_change))
}

fn save_key_with_store(state: &DesktopState, provider: &str, key: &str) -> Result<(), String> {
    let normalized = normalize_provider_id(provider).map_err(|e| e.to_string())?;
    if !KEYED_PROVIDERS.contains(&normalized.as_str()) {
        return Err(format!("provider `{normalized}` does not store an API key"));
    }
    state
        .credentials
        .save(&normalized, key, &state.redactor)
        .map_err(|e| state.redactor.scrub_for_storage(&e.to_string()))?;
    state.persist_settings();
    state.persist_readiness();
    Ok(())
}

fn delete_key_with_store(state: &DesktopState, provider: &str) -> Result<bool, String> {
    let normalized = normalize_provider_id(provider).map_err(|e| e.to_string())?;
    if !KEYED_PROVIDERS.contains(&normalized.as_str()) {
        return Err(format!("provider `{normalized}` does not store an API key"));
    }
    let removed = state
        .credentials
        .delete(&normalized)
        .map_err(|e| state.redactor.scrub_for_storage(&e.to_string()))?;
    state.persist_readiness();
    Ok(removed)
}

fn map_window_entries(raw: &[WindowInfo]) -> Vec<Value> {
    let mut filtered: Vec<&WindowInfo> = raw
        .iter()
        .filter(|w| {
            w.is_visible
                && !w.cloaked
                && w.width_px() > 0
                && w.height_px() > 0
                && !w.exe.trim().is_empty()
                && !w.title.trim().is_empty()
        })
        .collect();
    filtered.sort_by(|a, b| {
        a.exe
            .to_ascii_lowercase()
            .cmp(&b.exe.to_ascii_lowercase())
            .then_with(|| {
                a.title
                    .to_ascii_lowercase()
                    .cmp(&b.title.to_ascii_lowercase())
            })
    });
    filtered
        .into_iter()
        .take(MAX_LISTED_WINDOWS)
        .map(|w| {
            let blocked_reason = filter_private_candidate(w)
                .err()
                .map(|r| Value::String(r.to_string()));
            let mut obj = json!({
                "pid": w.pid,
                "exe": w.exe,
                "title": w.title,
                "elevated": w.elevated,
            });
            if let Some(reason) = blocked_reason {
                obj["blockedReason"] = reason;
            }
            obj
        })
        .collect()
}

fn live_window_entries() -> Vec<Value> {
    #[cfg(windows)]
    {
        helldive_win_backend::enumerate_windows()
            .map(|raw| map_window_entries(&raw))
            .unwrap_or_default()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

fn apply_hook_event(
    guard: &mut AppStateSnapshot,
    mic_active: &mut bool,
    hook_active: &mut bool,
    event: &HookEvent,
) -> (bool, Value, Option<(&'static str, &'static str, String)>) {
    match event {
        HookEvent::EmergencyStop => {
            *mic_active = false;
            guard.status_label = "Stopped".to_string();
            guard.status_tone = "paused".to_string();
            (
                true,
                json!({ "kind": "emergency-stop" }),
                Some(("WARN", "hook_emergency_stop", "Escx2 pressed".to_string())),
            )
        }
        HookEvent::PttPressed => {
            *mic_active = true;
            guard.status_label = "Listening".to_string();
            guard.status_tone = "active".to_string();
            (false, json!({ "kind": "ptt-pressed" }), None)
        }
        HookEvent::PttReleased => {
            *mic_active = false;
            if guard.status_label == "Listening" {
                guard.status_label = "Ready".to_string();
                guard.status_tone = "ready".to_string();
            }
            (false, json!({ "kind": "ptt-released" }), None)
        }
        HookEvent::UserTakeover { reason } => (
            false,
            json!({ "kind": "user-takeover", "reason": reason }),
            Some(("INFO", "hook_user_takeover", reason.clone())),
        ),
        HookEvent::HookFailed { message } => {
            *mic_active = false;
            *hook_active = false;
            guard.status_label = "Stopped".to_string();
            guard.status_tone = "error".to_string();
            (
                true,
                json!({ "kind": "hook-failed", "message": message }),
                Some(("ERROR", "hook_failed", message.clone())),
            )
        }
    }
}

fn build_readiness_checks(
    guard: &AppStateSnapshot,
    key_present: &BTreeMap<String, bool>,
    window_count: usize,
    hook_active: bool,
    hook_error: Option<&str>,
    fg_elevated: bool,
    consent_override: Option<(&'static str, String)>,
) -> Vec<Value> {
    let provider = guard
        .settings
        .get("provider")
        .and_then(Value::as_str)
        .unwrap_or("demo");
    let local = is_state_provider_local(&guard.settings, provider);
    let has_key = key_present.get(provider).copied().unwrap_or(false);
    let consent = guard
        .settings
        .get("consentAccepted")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let (provider_status, provider_detail) = if local {
        ("ok", format!("Using local/offline provider `{provider}`."))
    } else if has_key {
        (
            "ok",
            format!("API key present for `{provider}` in Credential Manager."),
        )
    } else {
        ("warn", format!("No API key saved for `{provider}` yet."))
    };

    let (consent_status, consent_detail) = if let Some(pair) = consent_override {
        pair
    } else if local {
        (
            "ok",
            "No remote egress configured for the active provider.".to_string(),
        )
    } else if consent {
        ("ok", "Privacy disclosure accepted.".to_string())
    } else {
        (
            "warn",
            "Review and accept disclosure before sending to a cloud provider.".to_string(),
        )
    };

    let (win_status, win_detail) = if window_count > 0 {
        (
            "ok",
            format!("Detected {window_count} visible window(s) for Private mode."),
        )
    } else {
        ("warn", "No visible target windows detected.".to_string())
    };

    let (hook_status, hook_detail) = if hook_active {
        (
            "ok",
            "Global Escx2 kill switch and PTT hook active.".to_string(),
        )
    } else {
        (
            "warn",
            hook_error
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("Global low-level hooks are inactive in this session.")
                .to_string(),
        )
    };

    let (uipi_status, uipi_detail) = match helldive_win_backend::uipi_warning(fg_elevated) {
        Some(msg) => ("warn", msg.to_string()),
        None => (
            "ok",
            "Active window matches current privilege level.".to_string(),
        ),
    };

    vec![
        json!({
            "id": "platform",
            "label": "Windows x64 + WebView2",
            "status": "ok",
            "detail": "Tauri v2 desktop shell active with WDA_EXCLUDEFROMCAPTURE.",
        }),
        json!({
            "id": "windows",
            "label": "Window discovery",
            "status": win_status,
            "detail": win_detail,
        }),
        json!({
            "id": "hooks",
            "label": "Kill switch & PTT hooks",
            "status": hook_status,
            "detail": hook_detail,
        }),
        json!({
            "id": "uipi",
            "label": "Elevated windows (UIPI)",
            "status": uipi_status,
            "detail": uipi_detail,
        }),
        json!({
            "id": "credman",
            "label": "Windows Credential Manager",
            "status": "ok",
            "detail": "Write-only key storage wired (never returned to WebView).",
        }),
        json!({
            "id": "provider_key",
            "label": "Model provider readiness",
            "status": provider_status,
            "detail": provider_detail,
        }),
        json!({
            "id": "consent",
            "label": "Privacy disclosure",
            "status": consent_status,
            "detail": consent_detail,
        }),
        json!({
            "id": "logging",
            "label": "Rotating diagnostic log",
            "status": "ok",
            "detail": "Redacted brain.log active (1 MiB x 3 files max).",
        }),
    ]
}

fn unix_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

impl DesktopState {
    /// Builds the complete UI snapshot payload shared by `get_snapshot` and
    /// `helldive://snapshot` broadcasts so both stay strictly identical.
    pub fn snapshot_json(&self) -> Result<Value, String> {
        // Clone lightweight state and release `self.inner` immediately before
        // running slow OS/disk/Credential Manager/SQLite lookups so UI IPC never stalls.
        let snap = {
            let guard = self.inner.lock().map_err(|_| "state lock poisoned")?;
            guard.clone()
        };
        let stt_mode = snap
            .settings
            .get("sttMode")
            .and_then(Value::as_str)
            .unwrap_or("off");
        let live_disabled_reason = if is_live_blocked_stt(stt_mode) {
            Value::String("Live mode is disabled while voice stays on this PC.".to_string())
        } else {
            Value::Null
        };
        let key_map = self.key_presence_map();
        let has_keys: HashMap<String, bool> =
            key_map.iter().map(|(k, v)| (k.clone(), *v)).collect();
        let windows = live_window_entries();
        let hook_active = self.hook_active.load(Ordering::Acquire);
        let hook_error = self.hook_error.lock().ok().and_then(|g| g.clone());
        #[cfg(windows)]
        let fg_elevated = helldive_win_backend::is_foreground_window_elevated();
        #[cfg(not(windows))]
        let fg_elevated = false;
        let provider = snap
            .settings
            .get("provider")
            .and_then(Value::as_str)
            .unwrap_or("demo");
        let ui_consent = snap
            .settings
            .get("consentAccepted")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let consent_status = self
            .runtime
            .consent_readiness(&snap.settings, provider, ui_consent);
        let readiness = build_readiness_checks(
            &snap,
            &key_map,
            windows.len(),
            hook_active,
            hook_error.as_deref(),
            fg_elevated,
            Some(consent_status),
        );
        let mic_active = self.mic_active.load(Ordering::Acquire);
        let mic_level = self.voice.mic_level();
        let active_task = self
            .runtime
            .active_task
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .unwrap_or(Value::Null);
        let (answer, answer_is_problem) = self
            .runtime
            .answer
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .map_or((Value::Null, false), |(msg, prob)| {
                (Value::String(msg), prob)
            });
        let confirm = self
            .runtime
            .confirm_handler
            .active_prompt()
            .unwrap_or(Value::Null);
        let companion_state = self
            .runtime
            .companion
            .lock()
            .map(|g| *g)
            .unwrap_or(helldive_protocol::traits::CompanionState::Idle);
        let (comp_state, comp_label) = companion_json_fields(companion_state);
        let history = self.runtime.history_json(unix_now_ms());
        Ok(json!({
            "statusLabel": snap.status_label,
            "statusTone": snap.status_tone,
            "destinationLabel": snap.destination_label,
            "mode": snap.mode,
            "targetApp": snap.target_app,
            "liveOn": snap.live_on,
            "liveDisabledReason": live_disabled_reason,
            "micActive": mic_active,
            "micLevel": mic_level,
            "activeTask": active_task,
            "answer": answer,
            "answerIsProblem": answer_is_problem,
            "windows": windows,
            "history": history,
            "settings": snap.settings,
            "hasKeyForProvider": has_keys,
            "speechModels": live_speech_models_json(),
            "appNotes": live_app_notes_json(),
            "readiness": readiness,
            "companion": { "state": comp_state, "x": 120, "y": 120, "label": comp_label, "micLevel": mic_level, "trail": [] },
            "drawings": snap.drawings,
            "confirm": confirm
        }))
    }
}

/// Emits an up-to-date `helldive://snapshot` event to all live webviews.
pub fn emit_snapshot(app: &AppHandle) {
    let state = app.state::<DesktopState>();
    if let Ok(payload) = state.snapshot_json() {
        let _ = app.emit("helldive://snapshot", payload);
    }
}

#[tauri::command]
pub fn list_windows() -> Vec<Value> {
    live_window_entries()
}

#[tauri::command]
pub fn get_snapshot(state: State<'_, DesktopState>) -> Result<Value, String> {
    state.snapshot_json()
}

#[tauri::command]
pub fn submit_task(
    app: AppHandle,
    state: State<'_, DesktopState>,
    text: String,
    mode: String,
) -> Result<(), String> {
    let (settings_snap, prev_label, prev_tone) = {
        let guard = state.inner.lock().map_err(|_| "state lock poisoned")?;
        (
            guard.settings.clone(),
            guard.status_label.clone(),
            guard.status_tone.clone(),
        )
    };
    let provider = settings_snap
        .get("provider")
        .and_then(Value::as_str)
        .unwrap_or("demo");
    let ui_consent = settings_snap
        .get("consentAccepted")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let disk_consented = state
        .runtime
        .consent_readiness(&settings_snap, provider, ui_consent)
        .0
        == "ok";
    let trimmed = {
        let mut guard = state.inner.lock().map_err(|_| "state lock poisoned")?;
        let t = validate_and_apply_task_with_consent(&mut guard, &text, &mode, disk_consented)?;
        if disk_consented
            && !is_state_provider_local(&guard.settings, provider)
            && let Some(obj) = guard.settings.as_object_mut()
        {
            obj.insert("consentAccepted".to_string(), json!(true));
        }
        t
    };
    if let Err(err) = spawn_task_session(app.clone(), trimmed.clone(), mode.clone()) {
        if let Ok(mut guard) = state.inner.lock() {
            guard.status_label = prev_label;
            guard.status_tone = prev_tone;
        }
        return Err(err);
    }
    state.persist_readiness();
    state.log_event(
        "INFO",
        "task_started",
        &format!("mode={mode} chars={}", trimmed.chars().count()),
    );
    let _ = app.emit(
        "helldive://task-queued",
        json!({ "text": trimmed, "mode": mode }),
    );
    Ok(())
}

#[tauri::command]
pub fn stop_active_task(app: AppHandle, state: State<'_, DesktopState>) -> Result<(), String> {
    state.runtime.cancel_active();
    let released = state.release_held_inputs();
    state.mic_active.store(false, Ordering::Release);
    {
        let mut guard = state.inner.lock().map_err(|_| "state lock poisoned")?;
        guard.status_label = "Stopped".to_string();
        guard.status_tone = "paused".to_string();
    }
    state.log_event(
        "INFO",
        "task_stopped",
        &format!("released={}", released.len()),
    );
    let _ = app.emit("helldive://stopped", json!({}));
    emit_snapshot(&app);
    Ok(())
}

#[tauri::command]
pub fn set_mode(state: State<'_, DesktopState>, mode: String) -> Result<(), String> {
    {
        let mut guard = state.inner.lock().map_err(|_| "state lock poisoned")?;
        apply_mode_update(&mut guard, &mode)?;
    }
    state.persist_readiness();
    state.log_event("INFO", "mode_changed", &format!("mode={mode}"));
    Ok(())
}

#[tauri::command]
pub fn set_target_app(state: State<'_, DesktopState>, exe: Option<String>) -> Result<(), String> {
    let label = exe.as_deref().unwrap_or("none").to_string();
    {
        let mut guard = state.inner.lock().map_err(|_| "state lock poisoned")?;
        apply_target_update(&mut guard, exe)?;
    }
    state.log_event("INFO", "target_app_changed", &format!("target={label}"));
    Ok(())
}

#[tauri::command]
pub fn set_live_mode(state: State<'_, DesktopState>, on: bool) -> Result<(), String> {
    {
        let mut guard = state.inner.lock().map_err(|_| "state lock poisoned")?;
        apply_live_update(&mut guard, on)?;
    }
    state.log_event("INFO", "live_changed", &format!("on={on}"));
    Ok(())
}

#[tauri::command]
pub fn update_settings(
    app: AppHandle,
    state: State<'_, DesktopState>,
    patch: Value,
) -> Result<(), String> {
    let (draw_visible_change, autostart_change) = {
        let mut guard = state.inner.lock().map_err(|_| "state lock poisoned")?;
        let consent_change = patch.get("consentAccepted").and_then(Value::as_bool);
        let prev_settings = guard.settings.clone();
        let res = apply_settings_patch(&mut guard, &patch)?;
        if let Some(accepted) = consent_change {
            let now_s = unix_now_ms() / 1_000;
            if let Err(err) = sync_consent_setting(
                state.runtime.consent_store.as_ref(),
                &guard.settings,
                accepted,
                now_s,
            ) {
                guard.settings = prev_settings;
                return Err(err);
            }
        }
        res
    };
    let mut keys: Vec<&str> = patch
        .as_object()
        .map(|m| m.keys().map(String::as_str).collect())
        .unwrap_or_default();
    keys.sort_unstable();
    state.log_event(
        "INFO",
        "settings_updated",
        &format!("keys={}", keys.join(",")),
    );
    if let (Some(visible), Some(overlay)) = (draw_visible_change, app.get_webview_window("overlay"))
    {
        win32_windows::apply_capture_exclusion(&overlay, !visible);
    }
    if let Some(enabled) = autostart_change {
        let autolaunch = app.autolaunch();
        let res = if enabled {
            autolaunch.enable()
        } else {
            autolaunch.disable()
        };
        if let Err(err) = res {
            return Err(state
                .redactor
                .scrub_for_storage(&format!("failed to update startup setting: {err}")));
        }
    }
    state.persist_settings();
    state.persist_readiness();
    Ok(())
}

/// Write-only API key setter backed by Windows Credential Manager (`CredWriteW`).
#[tauri::command]
pub fn save_api_key(
    state: State<'_, DesktopState>,
    provider: String,
    key: String,
) -> Result<(), String> {
    save_key_with_store(state.inner(), &provider, &key)?;
    state.log_event(
        "INFO",
        "api_key_saved",
        &format!("provider={}", provider.trim().to_ascii_lowercase()),
    );
    Ok(())
}

/// Deletes a stored API key from Windows Credential Manager (`CredDeleteW`).
#[tauri::command]
pub fn delete_api_key(state: State<'_, DesktopState>, provider: String) -> Result<bool, String> {
    let removed = delete_key_with_store(state.inner(), &provider)?;
    state.log_event(
        "INFO",
        "api_key_deleted",
        &format!(
            "provider={} removed={removed}",
            provider.trim().to_ascii_lowercase()
        ),
    );
    Ok(removed)
}

#[tauri::command]
pub fn reply_confirm(
    app: AppHandle,
    state: State<'_, DesktopState>,
    confirm_id: String,
    approved: bool,
) -> Result<(), String> {
    let trimmed = confirm_id.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > MAX_CONFIRM_ID_CHARS
        || trimmed.chars().any(char::is_control)
    {
        return Err("invalid confirm_id".to_string());
    }
    let _ = state.runtime.confirm_handler.reply(trimmed, approved);
    let _ = app.emit(
        "helldive://confirm-reply",
        json!({ "confirmId": trimmed, "approved": approved }),
    );
    Ok(())
}

#[tauri::command]
pub fn open_window(app: AppHandle, kind: String) -> Result<(), String> {
    if !ALLOWED_WINDOWS.contains(&kind.as_str()) {
        return Err(format!("unknown window: {kind}"));
    }
    let window = app
        .get_webview_window(&kind)
        .ok_or_else(|| format!("window not found: {kind}"))?;
    let _ = window.show();
    if kind != "overlay" && kind != "confirm" {
        let _ = window.set_focus();
    }
    Ok(())
}

#[tauri::command]
pub fn hide_window(app: AppHandle, kind: String) -> Result<(), String> {
    if !ALLOWED_WINDOWS.contains(&kind.as_str()) {
        return Err(format!("unknown window: {kind}"));
    }
    if let Some(window) = app.get_webview_window(&kind) {
        let _ = window.hide();
    }
    Ok(())
}

#[tauri::command]
pub fn set_overlay_interactive(app: AppHandle, interactive: bool) -> Result<(), String> {
    if let Some(overlay) = app.get_webview_window("overlay") {
        win32_windows::configure_overlay_styles(&overlay, !interactive);
    }
    Ok(())
}

/// Re-queries Windows virtual display bounds and resizes the overlay across
/// all connected monitors (for display plug/unplug or scale changes).
#[tauri::command]
pub fn refresh_overlay_layout(app: AppHandle) -> Result<(), String> {
    if let Some(overlay) = app.get_webview_window("overlay") {
        win32_windows::size_overlay_to_virtual_screen(&overlay);
    }
    Ok(())
}

/// Logical window bounds plus the dot's exact relative top-left inside that
/// window so expanding/collapsing never shifts the dot on screen.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PopoverBounds {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub dot_rel_x: f64,
    pub dot_rel_y: f64,
}

/// Computes logical window bounds for the popover in collapsed (`76×76` dot)
/// or expanded (`464×636` dot + popover) state at free normalized coordinates
/// `(dot_x, dot_y)`, clamped inside the monitor.
pub(crate) fn compute_popover_bounds(
    collapsed: bool,
    dot_x: f64,
    dot_y: f64,
    mon_origin_x: f64,
    mon_origin_y: f64,
    mon_width: f64,
    mon_height: f64,
) -> Result<PopoverBounds, String> {
    compute_popover_bounds_inner(
        collapsed,
        dot_x,
        dot_y,
        mon_origin_x,
        mon_origin_y,
        mon_width,
        mon_height,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
fn compute_popover_bounds_inner(
    collapsed: bool,
    dot_x: f64,
    dot_y: f64,
    mon_origin_x: f64,
    mon_origin_y: f64,
    mon_width: f64,
    mon_height: f64,
    open_left_override: Option<bool>,
) -> Result<PopoverBounds, String> {
    if !dot_x.is_finite() || !(0.0..=1.0).contains(&dot_x) {
        return Err("dotX must be finite in [0.0, 1.0]".to_string());
    }
    if !dot_y.is_finite() || !(0.0..=1.0).contains(&dot_y) {
        return Err("dotY must be finite in [0.0, 1.0]".to_string());
    }
    if !mon_width.is_finite() || !mon_height.is_finite() || mon_width <= 0.0 || mon_height <= 0.0 {
        return Err("invalid monitor dimensions".to_string());
    }

    let margin = 12.0;
    let dot_box = 76.0;
    let dot_size = 52.0;
    let avail_x = (mon_width - dot_box - margin * 2.0).max(0.0);
    let avail_y = (mon_height - dot_box - margin * 2.0).max(0.0);
    let dot_left = mon_origin_x + margin + dot_x * avail_x;
    let dot_top = mon_origin_y + margin + dot_y * avail_y;
    let dot_cy = dot_top + dot_box / 2.0;
    let dot_inset = (dot_box - dot_size) / 2.0;

    if collapsed {
        return Ok(PopoverBounds {
            x: dot_left,
            y: dot_top,
            w: dot_box,
            h: dot_box,
            dot_rel_x: dot_inset,
            dot_rel_y: dot_inset,
        });
    }

    let win_w = 464.0_f64.min(mon_width);
    let win_h = 636.0_f64.min(mon_height);
    let open_left = open_left_override.unwrap_or(dot_x >= 0.5);
    let raw_x = if open_left {
        dot_left + dot_box - win_w
    } else {
        dot_left
    };
    let raw_y = dot_cy - win_h / 2.0;

    let max_x = mon_origin_x + (mon_width - win_w).max(0.0);
    let max_y = mon_origin_y + (mon_height - win_h).max(0.0);
    let x = raw_x.clamp(mon_origin_x, max_x);
    let y = raw_y.clamp(mon_origin_y, max_y);
    Ok(PopoverBounds {
        x,
        y,
        w: win_w,
        h: win_h,
        dot_rel_x: (dot_left + dot_inset - x).clamp(0.0, (win_w - dot_size).max(0.0)),
        dot_rel_y: (dot_top + dot_inset - y).clamp(0.0, (win_h - dot_size).max(0.0)),
    })
}

/// Computes `(next_dot_x, next_dot_y, bounds)` after shifting the dot by a
/// logical-pixel drag delta `(delta_x, delta_y)` from `(start_dot_x, start_dot_y)`,
/// clamped inside the monitor. When expanded, keeps `open_left` locked to the
/// starting side so dragging across the midpoint never flickers mid-gesture.
#[allow(clippy::too_many_arguments)]
pub(crate) fn compute_dragged_dot(
    collapsed: bool,
    start_dot_x: f64,
    start_dot_y: f64,
    delta_x: f64,
    delta_y: f64,
    mon_origin_x: f64,
    mon_origin_y: f64,
    mon_width: f64,
    mon_height: f64,
) -> Result<(f64, f64, PopoverBounds), String> {
    if !start_dot_x.is_finite() || !(0.0..=1.0).contains(&start_dot_x) {
        return Err("dotX must be finite in [0.0, 1.0]".to_string());
    }
    if !start_dot_y.is_finite() || !(0.0..=1.0).contains(&start_dot_y) {
        return Err("dotY must be finite in [0.0, 1.0]".to_string());
    }
    if !delta_x.is_finite() || !delta_y.is_finite() {
        return Err("drag delta must be finite".to_string());
    }
    if !mon_width.is_finite() || !mon_height.is_finite() || mon_width <= 0.0 || mon_height <= 0.0 {
        return Err("invalid monitor dimensions".to_string());
    }

    let margin = 12.0;
    let dot_box = 76.0;
    let avail_x = (mon_width - dot_box - margin * 2.0).max(0.0);
    let avail_y = (mon_height - dot_box - margin * 2.0).max(0.0);

    let next_dot_x = if avail_x > 0.0 {
        (start_dot_x + delta_x / avail_x).clamp(0.0, 1.0)
    } else {
        start_dot_x
    };
    let next_dot_y = if avail_y > 0.0 {
        (start_dot_y + delta_y / avail_y).clamp(0.0, 1.0)
    } else {
        start_dot_y
    };

    let open_left_override = if collapsed {
        None
    } else {
        Some(start_dot_x >= 0.5)
    };
    let bounds = compute_popover_bounds_inner(
        collapsed,
        next_dot_x,
        next_dot_y,
        mon_origin_x,
        mon_origin_y,
        mon_width,
        mon_height,
        open_left_override,
    )?;
    Ok((next_dot_x, next_dot_y, bounds))
}

/// Resizes and repositions the popover HWND once (never per animation frame)
/// between the compact clickable dot (`76×76`) and the expanded Genie stage.
#[tauri::command]
pub fn set_popover_bounds(
    app: AppHandle,
    collapsed: bool,
    dot_x: f64,
    dot_y: f64,
) -> Result<Value, String> {
    let popover = app
        .get_webview_window("popover")
        .ok_or_else(|| "popover window not found".to_string())?;
    let monitor = popover
        .current_monitor()
        .map_err(|e| e.to_string())?
        .or_else(|| app.primary_monitor().ok().flatten())
        .ok_or_else(|| "no active monitor found".to_string())?;

    let scale = monitor.scale_factor();
    let origin = monitor.position();
    let size = monitor.size();
    let bounds = compute_popover_bounds(
        collapsed,
        dot_x,
        dot_y,
        origin.x as f64 / scale,
        origin.y as f64 / scale,
        size.width as f64 / scale,
        size.height as f64 / scale,
    )?;

    popover
        .set_size(tauri::LogicalSize::new(bounds.w, bounds.h))
        .map_err(|e| e.to_string())?;
    popover
        .set_position(tauri::LogicalPosition::new(bounds.x, bounds.y))
        .map_err(|e| e.to_string())?;
    if !collapsed {
        let _ = popover.set_focus();
    }
    Ok(json!({
        "dotRelX": bounds.dot_rel_x,
        "dotRelY": bounds.dot_rel_y,
    }))
}

/// Translates the floating dot window freely during pointer drag without edge
/// snapping, keeping it clamped inside the active monitor.
#[tauri::command]
pub fn drag_popover_dot(
    app: AppHandle,
    collapsed: bool,
    start_dot_x: f64,
    start_dot_y: f64,
    delta_x: f64,
    delta_y: f64,
) -> Result<Value, String> {
    let popover = app
        .get_webview_window("popover")
        .ok_or_else(|| "popover window not found".to_string())?;
    let monitor = popover
        .current_monitor()
        .map_err(|e| e.to_string())?
        .or_else(|| app.primary_monitor().ok().flatten())
        .ok_or_else(|| "no active monitor found".to_string())?;

    let scale = monitor.scale_factor();
    let origin = monitor.position();
    let size = monitor.size();
    let (next_dot_x, next_dot_y, bounds) = compute_dragged_dot(
        collapsed,
        start_dot_x,
        start_dot_y,
        delta_x,
        delta_y,
        origin.x as f64 / scale,
        origin.y as f64 / scale,
        size.width as f64 / scale,
        size.height as f64 / scale,
    )?;

    popover
        .set_position(tauri::LogicalPosition::new(bounds.x, bounds.y))
        .map_err(|e| e.to_string())?;
    Ok(json!({
        "dotX": next_dot_x,
        "dotY": next_dot_y,
        "dotRelX": bounds.dot_rel_x,
        "dotRelY": bounds.dot_rel_y,
    }))
}

#[tauri::command]
pub fn clear_drawings(app: AppHandle, state: State<'_, DesktopState>) -> Result<(), String> {
    let mut guard = state.inner.lock().map_err(|_| "state lock poisoned")?;
    guard.drawings.clear();
    let _ = app.emit("helldive://draw-cleared", json!({}));
    Ok(())
}

fn default_app_notes_path() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    if base.is_empty() {
        return None;
    }
    Some(PathBuf::from(base).join("HellDive").join("app-notes.json"))
}

fn live_speech_models_json() -> Vec<Value> {
    let entries =
        helldive_audio::default_models_dir().map(|d| helldive_audio::list_local_speech_models(&d));
    helldive_audio::SPEECH_MODEL_CATALOG
        .iter()
        .enumerate()
        .map(|(idx, spec)| {
            let installed = entries
                .as_ref()
                .and_then(|list| list.get(idx))
                .is_some_and(|e| e.installed);
            let mut obj = json!({
                "id": spec.id,
                "name": spec.name,
                "sizeLabel": spec.size_label,
                "languages": spec.languages,
                "status": if installed { "installed" } else { "missing" },
            });
            if spec.recommended {
                obj["recommended"] = json!(true);
            }
            obj
        })
        .collect()
}

fn live_app_notes_json() -> Vec<Value> {
    let Some(path) = default_app_notes_path() else {
        return Vec::new();
    };
    let Ok(notes) = helldive_storage::notes::AppNotes::load(&path) else {
        return Vec::new();
    };
    let Ok(val) = serde_json::to_value(notes) else {
        return Vec::new();
    };
    val.get("apps")
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .map(|(app, list)| json!({ "app": app, "notes": list }))
                .collect()
        })
        .unwrap_or_default()
}

#[tauri::command]
pub async fn install_speech_model(app: AppHandle, id: String) -> Result<(), String> {
    let dir = helldive_audio::default_models_dir()
        .ok_or_else(|| "LOCALAPPDATA is unavailable for local model storage".to_string())?;
    let _ = helldive_audio::download_and_verify_speech_model(&dir, &id).await?;
    emit_snapshot(&app);
    Ok(())
}

#[tauri::command]
pub fn remove_speech_model(id: String) -> Result<(), String> {
    let dir = helldive_audio::default_models_dir()
        .ok_or_else(|| "LOCALAPPDATA is unavailable for local model storage".to_string())?;
    let _ = helldive_audio::remove_local_speech_model(&dir, &id)?;
    Ok(())
}

#[tauri::command]
pub fn add_app_note(app_name: String, note: String) -> Result<(), String> {
    let path = default_app_notes_path()
        .ok_or_else(|| "LOCALAPPDATA is unavailable for app-notes.json".to_string())?;
    let mut notes =
        helldive_storage::notes::AppNotes::load(&path).map_err(|e| format!("load failed: {e}"))?;
    notes
        .add(&app_name, note)
        .map_err(|e| format!("cannot add note: {e:?}"))?;
    notes.save(&path).map_err(|e| format!("save failed: {e}"))
}

#[tauri::command]
pub fn remove_app_note(app_name: String, index: usize) -> Result<bool, String> {
    let path = default_app_notes_path()
        .ok_or_else(|| "LOCALAPPDATA is unavailable for app-notes.json".to_string())?;
    let mut notes =
        helldive_storage::notes::AppNotes::load(&path).map_err(|e| format!("load failed: {e}"))?;
    let removed = notes.remove(&app_name, index);
    if removed {
        notes.save(&path).map_err(|e| format!("save failed: {e}"))?;
    }
    Ok(removed)
}

/// Checks the configured HTTPS release feed for a signed update without
/// downloading or installing anything automatically.
#[tauri::command]
pub async fn check_for_updates(app: AppHandle) -> Result<Value, String> {
    use tauri_plugin_updater::UpdaterExt as _;

    let updater = app
        .updater()
        .map_err(|e| format!("updater unavailable: {e}"))?;
    match updater.check().await {
        Ok(Some(update)) => Ok(json!({
            "available": true,
            "currentVersion": update.current_version,
            "version": update.version,
            "notes": update.body.unwrap_or_default(),
            "date": update.date.map(|d| d.to_string()).unwrap_or_default(),
        })),
        Ok(None) => Ok(json!({
            "available": false,
            "currentVersion": env!("CARGO_PKG_VERSION"),
        })),
        Err(err) => Err(format!("update check failed: {err}")),
    }
}

/// Downloads, verifies (Ed25519 signature), and installs a signed update when
/// explicitly invoked by the user.
#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<bool, String> {
    use tauri_plugin_updater::UpdaterExt as _;

    let updater = app
        .updater()
        .map_err(|e| format!("updater unavailable: {e}"))?;
    let Some(update) = updater
        .check()
        .await
        .map_err(|e| format!("update check failed: {e}"))?
    else {
        return Ok(false);
    };
    update
        .download_and_install(|_, _| {}, || {})
        .await
        .map_err(|e| format!("update install failed: {e}"))?;
    Ok(true)
}

#[tauri::command]
pub fn copy_diagnostic_report(state: State<'_, DesktopState>) -> Result<String, String> {
    let (mode, provider) = {
        let guard = state.inner.lock().map_err(|_| "state lock poisoned")?;
        (
            guard.mode.clone(),
            guard
                .settings
                .get("provider")
                .and_then(Value::as_str)
                .unwrap_or("demo")
                .to_string(),
        )
    };
    let recent_logs = state
        .brain_log
        .as_ref()
        .map(|l| l.read_tail_scrubbed(&state.redactor, MAX_DIAGNOSTIC_TAIL_BYTES))
        .unwrap_or_default();
    let report = json!({
        "app": format!("HellDive/{}", env!("CARGO_PKG_VERSION")),
        "platform": "windows-x86_64",
        "mode": mode,
        "provider": provider,
        "keyPresent": state.key_presence_map(),
        "keys": "redacted",
        "typedText": "redacted",
        "telemetry": "none",
        "recentLogs": recent_logs
    });
    let raw = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?;
    Ok(state.redactor.scrub_for_storage(&raw))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::Arc;
    use std::time::{SystemTime, UNIX_EPOCH};

    use helldive_privacy::FakeCredentialStore;
    use serde_json::json;

    use super::{
        AppStateSnapshot, DesktopState, apply_live_update, apply_mode_update, apply_settings_patch,
        apply_target_update, delete_key_with_store, save_key_with_store, validate_and_apply_task,
    };

    #[test]
    fn api_key_save_delete_use_store_and_update_readiness_without_leaking() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("helldive-desktop-cmd-{nanos}"));
        let readiness = dir.join("readiness.json");
        let fake_store = Arc::new(FakeCredentialStore::new());
        let state = DesktopState::for_test(fake_store, Some(readiness.clone()));
        let secret = "sk-desktop-canary-value-9988";

        assert!(!state.key_presence_map()["openai"]);
        save_key_with_store(&state, " OpenAI ", secret).expect("save");
        assert!(state.key_presence_map()["openai"]);

        let disk = fs::read_to_string(&readiness).expect("readiness");
        assert!(!disk.contains(secret));
        assert!(disk.contains("\"openai\": true"));

        // Keyless provider rejected.
        assert!(save_key_with_store(&state, "demo", secret).is_err());

        // Control-char key rejected without leaking.
        let err = save_key_with_store(&state, "anthropic", "bad-secret\nkey").expect_err("reject");
        assert!(!err.contains("bad-secret"));
        assert!(!state.key_presence_map()["anthropic"]);

        assert!(delete_key_with_store(&state, "openai").expect("delete"));
        assert!(!state.key_presence_map()["openai"]);
        assert!(!delete_key_with_store(&state, "openai").expect("second delete"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_patch_validates_strictly_and_enforces_safety_invariants() {
        let mut snap = AppStateSnapshot::default();

        // Unknown key or invalid range rejected atomically (no partial apply).
        assert!(
            apply_settings_patch(&mut snap, &json!({ "provider": "openai", "bogus": 1 })).is_err()
        );
        assert_eq!(snap.settings["provider"], "demo");
        assert!(apply_settings_patch(&mut snap, &json!({ "wsPort": 80 })).is_err());
        assert!(apply_settings_patch(&mut snap, &json!({ "speed": 1.5 })).is_err());
        assert!(apply_settings_patch(&mut snap, &json!({ "countdownS": 0 })).is_err());
        assert!(apply_settings_patch(&mut snap, &json!({ "sttMode": "magic" })).is_err());

        // Drive refused until explicitly allowed.
        assert!(apply_mode_update(&mut snap, "drive").is_err());
        apply_settings_patch(&mut snap, &json!({ "driveAllowed": true })).expect("allow drive");
        apply_mode_update(&mut snap, "drive").expect("set drive");
        assert_eq!(snap.mode, "drive");

        // Disabling Drive drops active mode back to background.
        apply_settings_patch(&mut snap, &json!({ "driveAllowed": false })).expect("disable drive");
        assert_eq!(snap.mode, "background");

        // On-device STT disables Live mode cleanly.
        apply_live_update(&mut snap, true).expect("enable live");
        apply_settings_patch(&mut snap, &json!({ "sttMode": "on-device" })).expect("on-device");
        assert!(!snap.live_on);
        assert!(apply_live_update(&mut snap, true).is_err());

        // Cloud task submission blocked until consentAccepted is true.
        apply_settings_patch(&mut snap, &json!({ "provider": "openrouter" })).expect("openrouter");
        assert!(validate_and_apply_task(&mut snap, "hello", "background").is_err());
        apply_settings_patch(&mut snap, &json!({ "consentAccepted": true })).expect("consent");
        assert_eq!(
            validate_and_apply_task(&mut snap, "  hello  ", "background").expect("submit"),
            "hello"
        );

        // Private mode refuses WindowsTerminal and ApplicationFrameHost.
        assert!(apply_target_update(&mut snap, Some("WindowsTerminal.exe".into())).is_err());
        assert!(apply_target_update(&mut snap, Some("ApplicationFrameHost.exe".into())).is_err());
        apply_target_update(&mut snap, Some("Notepad.exe".into())).expect("notepad ok");
        assert_eq!(snap.target_app.as_deref(), Some("Notepad.exe"));

        // Floating dot free coordinates validate strictly.
        assert!(apply_settings_patch(&mut snap, &json!({ "dotX": -0.1 })).is_err());
        assert!(apply_settings_patch(&mut snap, &json!({ "dotY": 1.2 })).is_err());
        apply_settings_patch(
            &mut snap,
            &json!({ "showFloatingDot": true, "dotX": 0.35, "dotY": 0.42 }),
        )
        .expect("dot settings valid");
    }

    #[test]
    fn validates_new_providers_endpoint_urls_and_remote_consent() {
        let mut snap = AppStateSnapshot::default();

        // Default local base URLs must omit `/v1` because adapters append `/api/*` or `/v1/chat/completions`.
        assert_eq!(snap.settings["ollamaUrl"], "http://127.0.0.1:11434");
        assert_eq!(snap.settings["lmstudioUrl"], "http://127.0.0.1:1234");
        assert_eq!(snap.settings["vllmUrl"], "http://127.0.0.1:8000");

        // Vercel requires cloud consent; LM Studio / vLLM on loopback stay local.
        apply_settings_patch(&mut snap, &json!({ "provider": "vercel" })).expect("vercel ok");
        assert!(validate_and_apply_task(&mut snap, "hi", "background").is_err());

        apply_settings_patch(&mut snap, &json!({ "provider": "lmstudio" })).expect("lmstudio ok");
        assert_eq!(snap.destination_label, "LM Studio (local)");
        assert_eq!(
            validate_and_apply_task(&mut snap, "hi", "background").expect("local ok"),
            "hi"
        );

        // Moving vLLM to a remote HTTPS URL flips it out of local mode and requires consent.
        apply_settings_patch(
            &mut snap,
            &json!({ "provider": "vllm", "vllmUrl": "https://vllm.example.test/v1" }),
        )
        .expect("remote https vllm ok");
        assert_eq!(snap.destination_label, "Screen -> vllm");
        assert!(validate_and_apply_task(&mut snap, "hi", "background").is_err());

        // Reject cleartext remote, malformed IPv6 suffix, bad port, query, fragment, and ws scheme mismatch.
        for bad_patch in [
            json!({ "ollamaUrl": "http://example.com/v1" }),
            json!({ "lmstudioUrl": "http://[::1]evil.test/v1" }),
            json!({ "vllmUrl": "http://127.0.0.1:99999/v1" }),
            json!({ "ollamaUrl": "https://api.example.com?foo=bar" }),
            json!({ "dexterUrl": "http://127.0.0.1:9000" }),
            json!({ "dexterUrl": "ws://remote.example.test/ws" }),
        ] {
            assert!(
                apply_settings_patch(&mut snap, &bad_patch).is_err(),
                "expected rejection for {bad_patch}"
            );
        }
        // Empty dexterUrl and loopback wss/ws URLs remain valid.
        apply_settings_patch(&mut snap, &json!({ "dexterUrl": "" })).expect("empty dexter");
        apply_settings_patch(&mut snap, &json!({ "dexterUrl": "ws://127.0.0.1:9000/ws" }))
            .expect("loopback ws dexter");
    }

    #[test]
    fn popover_bounds_clamp_collapsed_and_expanded_inside_monitor() {
        use super::compute_popover_bounds;

        let c =
            compute_popover_bounds(true, 0.5, 0.4, 0.0, 0.0, 1920.0, 1080.0).expect("collapsed");
        assert_eq!((c.w, c.h), (76.0, 76.0));
        assert!(c.x > 800.0 && c.x < 1000.0);
        assert!(c.y >= 0.0 && c.y + c.h <= 1080.0);
        assert_eq!((c.dot_rel_x, c.dot_rel_y), (12.0, 12.0));

        let e =
            compute_popover_bounds(false, 1.0, 1.0, 0.0, 0.0, 1920.0, 1080.0).expect("expanded");
        assert_eq!((e.w, e.h), (464.0, 636.0));
        assert!(
            e.dot_rel_x >= 372.0 + 12.0 + 8.0,
            "right-edge popover must clear dot"
        );
        let e_left =
            compute_popover_bounds(false, 0.0, 0.5, 0.0, 0.0, 1920.0, 1080.0).expect("left");
        assert!(
            e_left.dot_rel_x + 52.0 + 12.0 + 372.0 <= e_left.w,
            "left-edge popover must fit inside window"
        );
        assert!(e.x >= 0.0 && e.x + e.w <= 1920.0);
        assert!(e.y >= 0.0 && e.y + e.h <= 1080.0);
        // Dot screen position matches identically between collapsed & expanded.
        let c2 = compute_popover_bounds(true, 1.0, 1.0, 0.0, 0.0, 1920.0, 1080.0).expect("c2");
        assert!((c2.x + c2.dot_rel_x - (e.x + e.dot_rel_x)).abs() < 1e-6);
        assert!((c2.y + c2.dot_rel_y - (e.y + e.dot_rel_y)).abs() < 1e-6);

        assert!(compute_popover_bounds(true, 1.5, 0.5, 0.0, 0.0, 1920.0, 1080.0).is_err());
        assert!(compute_popover_bounds(true, 0.2, f64::NAN, 0.0, 0.0, 1920.0, 1080.0).is_err());
    }

    #[test]
    fn dragged_dot_translates_freely_clamps_and_keeps_expanded_side() {
        use super::compute_dragged_dot;

        // Collapsed free drag on a 1920x1080 monitor (avail_x = 1820, avail_y = 980).
        let (nx, ny, b) =
            compute_dragged_dot(true, 0.5, 0.5, -182.0, 98.0, 0.0, 0.0, 1920.0, 1080.0)
                .expect("collapsed drag");
        assert!((nx - 0.4).abs() < 1e-6);
        assert!((ny - 0.6).abs() < 1e-6);
        assert_eq!((b.w, b.h), (76.0, 76.0));
        assert_eq!((b.dot_rel_x, b.dot_rel_y), (12.0, 12.0));

        // Clamps strictly to [0.0, 1.0] on negative-origin secondary monitor.
        let (cx, cy, cb) = compute_dragged_dot(
            true, 0.1, 0.9, -9999.0, 9999.0, -1920.0, 0.0, 1920.0, 1080.0,
        )
        .expect("clamped secondary");
        assert_eq!((cx, cy), (0.0, 1.0));
        assert_eq!(cb.x, -1920.0 + 12.0);
        assert_eq!(cb.y, 1080.0 - 76.0 - 12.0);

        // Expanded drag across x=0.5 midpoint keeps panel anchored to start side (open_left=true).
        let (ex, _ey, eb) =
            compute_dragged_dot(false, 0.8, 0.5, -910.0, 0.0, 0.0, 0.0, 1920.0, 1080.0)
                .expect("expanded drag across center");
        assert!((ex - 0.3).abs() < 1e-6);
        assert!(eb.dot_rel_x > 300.0, "dot stays on right edge mid-drag");

        // Rejects non-finite deltas and degenerate starting coordinates.
        assert!(
            compute_dragged_dot(true, 0.5, 0.5, f64::NAN, 0.0, 0.0, 0.0, 1920.0, 1080.0).is_err()
        );
        assert!(compute_dragged_dot(true, 1.2, 0.5, 0.0, 0.0, 0.0, 0.0, 1920.0, 1080.0).is_err());

        // Tiny monitor where avail_x == 0 does not divide by zero.
        let (tx, ty, _tb) =
            compute_dragged_dot(true, 0.5, 0.5, 25.0, -10.0, 0.0, 0.0, 90.0, 90.0).expect("tiny");
        assert_eq!((tx, ty), (0.5, 0.5));
    }

    #[test]
    fn maps_windows_and_builds_honest_readiness_checks() {
        use std::collections::BTreeMap;

        use helldive_win_backend::WindowInfo;

        use super::{build_readiness_checks, map_window_entries};

        let sample = |exe: &str, title: &str, cloaked: bool| WindowInfo {
            hwnd: 1,
            pid: 42,
            start_time_100ns: Some(1234),
            exe: exe.to_string(),
            title: title.to_string(),
            bounds: [0, 0, 800, 600],
            dpi: 96,
            elevated: exe == "Taskmgr.exe",
            cloaked,
            is_visible: true,
        };
        let mapped = map_window_entries(&[
            sample("WindowsTerminal.exe", "PowerShell", false),
            sample("Notepad.exe", "notes.txt", false),
            sample("Hidden.exe", "cloaked", true),
            sample("Taskmgr.exe", "Task Manager", false),
        ]);
        assert_eq!(mapped.len(), 3);
        assert_eq!(mapped[0]["exe"], "Notepad.exe");
        assert!(mapped[0].get("blockedReason").is_none());
        assert_eq!(mapped[1]["exe"], "Taskmgr.exe");
        assert_eq!(mapped[1]["elevated"], true);
        assert_eq!(mapped[2]["exe"], "WindowsTerminal.exe");
        assert!(mapped[2].get("blockedReason").is_some());

        let mut snap = AppStateSnapshot::default();
        let mut keys = BTreeMap::new();
        keys.insert("demo".to_string(), true);
        keys.insert("openai".to_string(), false);
        let local_checks = build_readiness_checks(&snap, &keys, 3, true, None, false, None);
        assert_eq!(local_checks.len(), 8);
        assert!(local_checks.iter().all(|c| c["status"] == "ok"));

        apply_settings_patch(&mut snap, &json!({ "provider": "openai" })).expect("openai");
        let cloud_checks =
            build_readiness_checks(&snap, &keys, 0, false, Some("hook unavailable"), true, None);
        let warn_ids: Vec<&str> = cloud_checks
            .iter()
            .filter(|c| c["status"] == "warn")
            .filter_map(|c| c["id"].as_str())
            .collect();
        assert_eq!(
            warn_ids,
            vec!["windows", "hooks", "uipi", "provider_key", "consent"]
        );
    }

    #[test]
    fn hook_events_update_status_mic_and_hook_health() {
        use helldive_protocol::traits::HookEvent;

        use super::apply_hook_event;

        let mut snap = AppStateSnapshot::default();
        let mut mic = false;
        let mut hook_ok = true;

        let (stop, ptt_on, _) =
            apply_hook_event(&mut snap, &mut mic, &mut hook_ok, &HookEvent::PttPressed);
        assert!(!stop);
        assert!(mic);
        assert_eq!(ptt_on["kind"], "ptt-pressed");
        assert_eq!(snap.status_label, "Listening");

        let (stop, ptt_off, _) =
            apply_hook_event(&mut snap, &mut mic, &mut hook_ok, &HookEvent::PttReleased);
        assert!(!stop);
        assert!(!mic);
        assert_eq!(ptt_off["kind"], "ptt-released");
        assert_eq!(snap.status_label, "Ready");

        let (stop, em, _) =
            apply_hook_event(&mut snap, &mut mic, &mut hook_ok, &HookEvent::EmergencyStop);
        assert!(stop);
        assert!(!mic);
        assert_eq!(em["kind"], "emergency-stop");
        assert_eq!(snap.status_label, "Stopped");
        assert_eq!(snap.status_tone, "paused");

        let (stop, takeover, _) = apply_hook_event(
            &mut snap,
            &mut mic,
            &mut hook_ok,
            &HookEvent::UserTakeover {
                reason: "pointer moved".to_string(),
            },
        );
        assert!(!stop);
        assert_eq!(takeover["kind"], "user-takeover");

        let (stop, failed, _) = apply_hook_event(
            &mut snap,
            &mut mic,
            &mut hook_ok,
            &HookEvent::HookFailed {
                message: "GetMessageW failed".to_string(),
            },
        );
        assert!(stop);
        assert!(!hook_ok);
        assert_eq!(failed["kind"], "hook-failed");
        assert_eq!(snap.status_tone, "error");
    }

    #[test]
    fn persists_and_reloads_non_secret_settings_atomically() {
        use super::{load_persisted_settings, save_persisted_settings, unix_now_ms};
        let tmp =
            std::env::temp_dir().join(format!("helldive-settings-test-{}.json", unix_now_ms()));
        let mut orig = AppStateSnapshot::default();
        apply_settings_patch(
            &mut orig,
            &json!({
                "provider": "gemini",
                "model": "gemini-test",
                "onboardingComplete": true,
                "consentAccepted": true,
            }),
        )
        .expect("patch valid");
        save_persisted_settings(&tmp, &orig.settings).expect("save ok");

        let mut reloaded = AppStateSnapshot::default();
        load_persisted_settings(&tmp, &mut reloaded);
        let _ = fs::remove_file(&tmp);

        assert_eq!(reloaded.settings["provider"], "gemini");
        assert_eq!(reloaded.settings["model"], "gemini-test");
        assert_eq!(reloaded.settings["onboardingComplete"], true);
        assert_eq!(reloaded.settings["consentAccepted"], true);
        assert_eq!(reloaded.destination_label, "Screen -> gemini");
    }
}
