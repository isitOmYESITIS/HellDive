//! Typed Tauri IPC commands bridged to HellDive's brain state.
//! Security rule: API keys are WRITE-ONLY here — never returned to WebView2.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::win32_windows;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppStateSnapshot {
    pub mode: String,
    pub target_app: Option<String>,
    pub live_on: bool,
    pub status_label: String,
    pub status_tone: String,
    pub destination_label: String,
    pub has_key_for_provider: HashMap<String, bool>,
    pub settings: Value,
    pub drawings: Vec<Value>,
}

pub struct DesktopState(pub Mutex<AppStateSnapshot>);

impl Default for DesktopState {
    fn default() -> Self {
        let mut keys = HashMap::new();
        keys.insert("demo".to_string(), true);
        keys.insert("ollama".to_string(), true);
        keys.insert("chatgpt".to_string(), true);

        Self(Mutex::new(AppStateSnapshot {
            mode: "background".to_string(),
            target_app: None,
            live_on: false,
            status_label: "Ready".to_string(),
            status_tone: "ready".to_string(),
            destination_label: "Demo (offline)".to_string(),
            has_key_for_provider: keys,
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
        }))
    }
}

#[tauri::command]
pub fn get_snapshot(state: State<'_, DesktopState>) -> Result<Value, String> {
    let guard = state.0.lock().map_err(|_| "state lock poisoned")?;
    Ok(json!({
        "statusLabel": guard.status_label,
        "statusTone": guard.status_tone,
        "destinationLabel": guard.destination_label,
        "mode": guard.mode,
        "targetApp": guard.target_app,
        "liveOn": guard.live_on,
        "liveDisabledReason": Value::Null,
        "micActive": false,
        "micLevel": 0.0,
        "activeTask": Value::Null,
        "answer": Value::Null,
        "answerIsProblem": false,
        "windows": [],
        "history": [],
        "settings": guard.settings,
        "hasKeyForProvider": guard.has_key_for_provider,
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
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("task text cannot be empty".to_string());
    }
    {
        let mut guard = state.0.lock().map_err(|_| "state lock poisoned")?;
        guard.mode = mode;
        guard.status_label = "Working".to_string();
        guard.status_tone = "active".to_string();
    }
    let _ = app.emit("helldive://task-queued", json!({ "text": trimmed }));
    Ok(())
}

#[tauri::command]
pub fn stop_active_task(app: AppHandle, state: State<'_, DesktopState>) -> Result<(), String> {
    let mut guard = state.0.lock().map_err(|_| "state lock poisoned")?;
    guard.status_label = "Stopped".to_string();
    guard.status_tone = "paused".to_string();
    let _ = app.emit("helldive://stopped", json!({}));
    Ok(())
}

#[tauri::command]
pub fn set_mode(state: State<'_, DesktopState>, mode: String) -> Result<(), String> {
    if !matches!(mode.as_str(), "dry-run" | "background" | "drive" | "guide") {
        return Err("invalid mode".to_string());
    }
    let mut guard = state.0.lock().map_err(|_| "state lock poisoned")?;
    guard.mode = mode;
    Ok(())
}

#[tauri::command]
pub fn set_target_app(state: State<'_, DesktopState>, exe: Option<String>) -> Result<(), String> {
    let mut guard = state.0.lock().map_err(|_| "state lock poisoned")?;
    guard.target_app = exe;
    Ok(())
}

#[tauri::command]
pub fn set_live_mode(state: State<'_, DesktopState>, on: bool) -> Result<(), String> {
    let mut guard = state.0.lock().map_err(|_| "state lock poisoned")?;
    guard.live_on = on;
    Ok(())
}

#[tauri::command]
pub fn update_settings(
    app: AppHandle,
    state: State<'_, DesktopState>,
    patch: Value,
) -> Result<(), String> {
    let draw_visible_change = patch.get("drawVisible").and_then(Value::as_bool);
    {
        let mut guard = state.0.lock().map_err(|_| "state lock poisoned")?;
        if let (Some(dst), Some(src)) = (guard.settings.as_object_mut(), patch.as_object()) {
            for (k, v) in src {
                dst.insert(k.clone(), v.clone());
            }
        }
    }
    if let (Some(visible), Some(overlay)) = (draw_visible_change, app.get_webview_window("overlay"))
    {
        win32_windows::apply_capture_exclusion(&overlay, !visible);
    }
    Ok(())
}

/// Write-only API key setter (P3 will back this with Windows Credential Manager `CredWriteW`).
#[tauri::command]
pub fn save_api_key(
    state: State<'_, DesktopState>,
    provider: String,
    key: String,
) -> Result<(), String> {
    if provider.trim().is_empty() || key.trim().is_empty() {
        return Err("provider and key must be non-empty".to_string());
    }
    let mut guard = state.0.lock().map_err(|_| "state lock poisoned")?;
    guard.has_key_for_provider.insert(provider, true);
    Ok(())
}

#[tauri::command]
pub fn reply_confirm(app: AppHandle, confirm_id: String, approved: bool) -> Result<(), String> {
    let _ = app.emit(
        "helldive://confirm-reply",
        json!({ "confirmId": confirm_id, "approved": approved }),
    );
    Ok(())
}

#[tauri::command]
pub fn open_window(app: AppHandle, kind: String) -> Result<(), String> {
    let window = app
        .get_webview_window(&kind)
        .ok_or_else(|| format!("unknown window: {kind}"))?;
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
    let mut guard = state.0.lock().map_err(|_| "state lock poisoned")?;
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
pub fn copy_diagnostic_report() -> Result<String, String> {
    let report = json!({
        "app": format!("HellDive/{}", env!("CARGO_PKG_VERSION")),
        "platform": "windows-x86_64",
        "keys": "redacted",
        "typedText": "redacted",
        "telemetry": "none"
    });
    serde_json::to_string_pretty(&report).map_err(|e| e.to_string())
}
