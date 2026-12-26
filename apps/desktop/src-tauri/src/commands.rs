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
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[cfg(not(windows))]
use helldive_privacy::FakeCredentialStore;
#[cfg(windows)]
use helldive_privacy::Win32CredentialStore;
use helldive_privacy::{
    CredentialStore, PrivacyRedactor, SharedRedactor, check_private_target_exe,
    normalize_provider_id,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_autostart::ManagerExt as _;

use crate::readiness::{ReadinessReport, default_readiness_path, write_readiness_atomic};
use crate::win32_windows;

const KEYED_PROVIDERS: &[&str] = &["openrouter", "openai", "anthropic", "gemini", "deepseek"];
const KEYLESS_PROVIDERS: &[&str] = &["demo", "ollama", "chatgpt"];
const ALLOWED_WINDOWS: &[&str] = &["popover", "onboarding", "settings", "overlay", "confirm"];
const MAX_TASK_TEXT_CHARS: usize = 4_000;
const MAX_CONFIRM_ID_CHARS: usize = 64;
const MAX_EXCLUDED_APPS: usize = 64;
const MAX_SETTING_STR_CHARS: usize = 256;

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
            settings: json!({
                "provider": "demo",
                "model": "demo",
                "decider": "local",
                "liveProvider": "gemini-live:gemini-live-1",
                "grounder": "",
                "ollamaUrl": "http://127.0.0.1:11434/v1",
                "ollamaThink": false,
                "dexterUrl": "",
                "sttMode": "off",
                "localSpeechModel": "parakeet:v3",
                "sttLanguage": "",
                "sttEarly": "auto",
                "speakReplies": false,
                "ttsBackend": "windows-offline",
                "captureScope": "screen",
                "hidePasswordManagers": true,
                "excludedApps": [],
                "appNotesEnabled": true,
                "memoryEnabled": true,
                "driveAllowed": false,
                "confirmations": true,
                "countdownS": 5,
                "speed": 0.5,
                "showBuddy": true,
                "followCursor": true,
                "drawingOn": true,
                "cursorSpeed": "normal",
                "pointerTolerance": "normal",
                "pttShortcut": "Ctrl+Space",
                "wsServerEnabled": false,
                "wsPort": 8765,
                "autoStartBrain": true,
                "autostart": false,
                "logSessions": false,
                "autoUpdateCheck": false,
                "drawVisible": false,
                "consentAccepted": false,
                "onboardingComplete": false
            }),
            drawings: Vec::new(),
        }
    }
}

pub struct DesktopState {
    pub inner: Mutex<AppStateSnapshot>,
    pub credentials: Arc<dyn CredentialStore>,
    pub redactor: SharedRedactor,
    pub readiness_path: Option<PathBuf>,
}

impl Default for DesktopState {
    fn default() -> Self {
        #[cfg(windows)]
        let credentials: Arc<dyn CredentialStore> = Arc::new(Win32CredentialStore);
        #[cfg(not(windows))]
        let credentials: Arc<dyn CredentialStore> = Arc::new(FakeCredentialStore::new());

        Self {
            inner: Mutex::new(AppStateSnapshot::default()),
            credentials,
            redactor: SharedRedactor::new(PrivacyRedactor::new()),
            readiness_path: default_readiness_path(),
        }
    }
}

impl DesktopState {
    #[cfg(test)]
    pub(crate) fn for_test(
        credentials: Arc<dyn CredentialStore>,
        readiness_path: Option<PathBuf>,
    ) -> Self {
        Self {
            inner: Mutex::new(AppStateSnapshot::default()),
            credentials,
            redactor: SharedRedactor::new(PrivacyRedactor::new()),
            readiness_path,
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

    fn key_presence_hash_map(&self) -> HashMap<String, bool> {
        self.key_presence_map().into_iter().collect()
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

fn is_local_provider(provider: &str) -> bool {
    matches!(provider, "demo" | "ollama")
}

fn is_live_blocked_stt(stt_mode: &str) -> bool {
    matches!(stt_mode, "on-device" | "whisper-local")
}

fn destination_label_for(provider: &str, target_app: Option<&str>) -> String {
    match target_app {
        Some(exe) => format!("Private ({exe}) -> {provider}"),
        None if provider == "demo" => "Demo (offline)".to_string(),
        None if provider == "ollama" => "Ollama (local)".to_string(),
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
            "model" | "decider" | "liveProvider" | "grounder" | "ollamaUrl" | "dexterUrl"
            | "sttLanguage" | "pttShortcut" => {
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
    guard.destination_label = destination_label_for(&provider, clean.as_deref());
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

fn validate_and_apply_task(
    guard: &mut AppStateSnapshot,
    text: &str,
    mode: &str,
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
        .unwrap_or(false);
    if !is_local_provider(provider) && !consent {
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
    guard.destination_label = destination_label_for(&provider, guard.target_app.as_deref());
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

#[tauri::command]
pub fn get_snapshot(state: State<'_, DesktopState>) -> Result<Value, String> {
    let guard = state.inner.lock().map_err(|_| "state lock poisoned")?;
    let stt_mode = guard
        .settings
        .get("sttMode")
        .and_then(Value::as_str)
        .unwrap_or("off");
    let live_disabled_reason = if is_live_blocked_stt(stt_mode) {
        Value::String("Live mode is disabled while voice stays on this PC.".to_string())
    } else {
        Value::Null
    };
    let has_keys = state.key_presence_hash_map();
    Ok(json!({
        "statusLabel": guard.status_label,
        "statusTone": guard.status_tone,
        "destinationLabel": guard.destination_label,
        "mode": guard.mode,
        "targetApp": guard.target_app,
        "liveOn": guard.live_on,
        "liveDisabledReason": live_disabled_reason,
        "micActive": false,
        "micLevel": 0.0,
        "activeTask": Value::Null,
        "answer": Value::Null,
        "answerIsProblem": false,
        "windows": [],
        "history": [],
        "settings": guard.settings,
        "hasKeyForProvider": has_keys,
        "speechModels": [
            { "id": "parakeet:v3", "name": "Parakeet v3", "sizeLabel": "670 MB", "languages": "25 European languages", "status": "missing", "recommended": true },
            { "id": "canary:180m-flash", "name": "Canary 180M Flash", "sizeLabel": "580 MB", "languages": "English, French, German, Spanish", "status": "missing" },
            { "id": "whisper:small", "name": "Whisper Small", "sizeLabel": "250 MB", "languages": "99 languages", "status": "missing" },
            { "id": "whisper:turbo", "name": "Whisper Turbo", "sizeLabel": "1.1 GB", "languages": "99 languages", "status": "missing" }
        ],
        "appNotes": [],
        "readiness": [],
        "companion": { "state": "idle", "x": 120, "y": 120, "label": "Idle", "micLevel": 0.0, "trail": [] },
        "drawings": guard.drawings,
        "confirm": Value::Null
    }))
}

#[tauri::command]
pub fn submit_task(
    app: AppHandle,
    state: State<'_, DesktopState>,
    text: String,
    mode: String,
) -> Result<(), String> {
    let trimmed = {
        let mut guard = state.inner.lock().map_err(|_| "state lock poisoned")?;
        validate_and_apply_task(&mut guard, &text, &mode)?
    };
    state.persist_readiness();
    let _ = app.emit(
        "helldive://task-queued",
        json!({ "text": trimmed, "mode": mode }),
    );
    Ok(())
}

#[tauri::command]
pub fn stop_active_task(app: AppHandle, state: State<'_, DesktopState>) -> Result<(), String> {
    let mut guard = state.inner.lock().map_err(|_| "state lock poisoned")?;
    guard.status_label = "Stopped".to_string();
    guard.status_tone = "paused".to_string();
    let _ = app.emit("helldive://stopped", json!({}));
    Ok(())
}

#[tauri::command]
pub fn set_mode(state: State<'_, DesktopState>, mode: String) -> Result<(), String> {
    {
        let mut guard = state.inner.lock().map_err(|_| "state lock poisoned")?;
        apply_mode_update(&mut guard, &mode)?;
    }
    state.persist_readiness();
    Ok(())
}

#[tauri::command]
pub fn set_target_app(state: State<'_, DesktopState>, exe: Option<String>) -> Result<(), String> {
    let mut guard = state.inner.lock().map_err(|_| "state lock poisoned")?;
    apply_target_update(&mut guard, exe)
}

#[tauri::command]
pub fn set_live_mode(state: State<'_, DesktopState>, on: bool) -> Result<(), String> {
    let mut guard = state.inner.lock().map_err(|_| "state lock poisoned")?;
    apply_live_update(&mut guard, on)
}

#[tauri::command]
pub fn update_settings(
    app: AppHandle,
    state: State<'_, DesktopState>,
    patch: Value,
) -> Result<(), String> {
    let (draw_visible_change, autostart_change) = {
        let mut guard = state.inner.lock().map_err(|_| "state lock poisoned")?;
        apply_settings_patch(&mut guard, &patch)?
    };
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
    save_key_with_store(state.inner(), &provider, &key)
}

/// Deletes a stored API key from Windows Credential Manager (`CredDeleteW`).
#[tauri::command]
pub fn delete_api_key(state: State<'_, DesktopState>, provider: String) -> Result<bool, String> {
    delete_key_with_store(state.inner(), &provider)
}

#[tauri::command]
pub fn reply_confirm(app: AppHandle, confirm_id: String, approved: bool) -> Result<(), String> {
    let trimmed = confirm_id.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > MAX_CONFIRM_ID_CHARS
        || trimmed.chars().any(char::is_control)
    {
        return Err("invalid confirm_id".to_string());
    }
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
pub fn set_overlay_interactive(app: AppHandle, interactive: bool) -> Result<(), String> {
    if let Some(overlay) = app.get_webview_window("overlay") {
        win32_windows::configure_overlay_styles(&overlay, !interactive);
    }
    Ok(())
}

#[tauri::command]
pub fn clear_drawings(app: AppHandle, state: State<'_, DesktopState>) -> Result<(), String> {
    let mut guard = state.inner.lock().map_err(|_| "state lock poisoned")?;
    guard.drawings.clear();
    let _ = app.emit("helldive://draw-cleared", json!({}));
    Ok(())
}

#[tauri::command]
pub fn install_speech_model(_id: String) -> Result<(), String> {
    Err("on-device speech download will be wired by P2 (crates/audio)".to_string())
}

#[tauri::command]
pub fn remove_speech_model(_id: String) -> Result<(), String> {
    Err("on-device speech removal will be wired by P2 (crates/audio)".to_string())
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
    let report = json!({
        "app": format!("HellDive/{}", env!("CARGO_PKG_VERSION")),
        "platform": "windows-x86_64",
        "mode": mode,
        "provider": provider,
        "keyPresent": state.key_presence_map(),
        "keys": "redacted",
        "typedText": "redacted",
        "telemetry": "none"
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
    }
}
