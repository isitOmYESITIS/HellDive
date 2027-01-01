//! Live desktop session runtime bridging `HellDive.exe` to `helldive-brain`,
//! `helldive-decide`, `helldive-providers`, `helldive-privacy::consent`,
//! `helldive-storage::SqliteTaskStore`, and `helldive-win-backend`.
//!
//! Security & privacy invariants:
//! - `#![forbid(unsafe_code)]` — zero raw Win32/pointer code lives here.
//! - API keys are read from `CredentialStore` **only after** `check_consent`
//!   allows the target (and after `lookup_ollama_locality` for loopback Ollama),
//!   never cached in snapshots, and registered with `SharedRedactor`.
//! - `ConfirmHandler` always fails closed (`false`) on timeout, channel drop,
//!   Stop, Esc×2, takeover, or hook failure, and uses `WS_EX_NOACTIVATE`.
//! - Screen frames encoded as BMP24 are never mislabeled and sent as
//!   `image/jpeg` to vision providers.

#![forbid(unsafe_code)]

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use helldive_brain::{
    AsyncPlannerDeps, CaptureMediaSource, ConfirmHandler, ConfirmRequest, FollowUpHistory,
    MediaSource, PlannerConfig, SpeculativeEvent, SpeculativeSink, StopReason, run_session_async,
};
use helldive_decide::LocalDecider;
use helldive_privacy::consent::{
    ConsentDecision, ConsentDenyReason, ConsentStore, FileConsentStore, MemoryConsentStore,
    OllamaLocality, check_consent, default_consent_path, is_ollama_cloud_model_name,
    list_consent_records, record_consent, revoke_consent,
};
use helldive_privacy::occlusion::OcclusionConfig;
use helldive_privacy::{
    CredentialStore, EgressDecision, EgressDenyReason, EgressEndpoint, EgressPolicy, EgressRequest,
    EgressRole, PlannerLocality, RequestSource, SharedRedactor, check_egress,
};
use helldive_protocol::session::{Capture, Mode};
use helldive_protocol::traits::{
    BackendError, BoxFuture, CaptureBackend, CaptureRequest, CapturedFrame, CompanionState,
    HookBackend, HookEvent, OverlaySink, Provider,
};
use helldive_providers::{
    ANTHROPIC_DEFAULT_BASE_URL, AnthropicConfig, AnthropicProvider, DEEPSEEK_DEFAULT_BASE_URL,
    DeepSeekConfig, DeepSeekProvider, FakeProvider, GEMINI_DEFAULT_BASE_URL, GeminiConfig,
    GeminiProvider, KeyOrigin, LMSTUDIO_DEFAULT_BASE_URL, LmStudioConfig, LmStudioProvider,
    OLLAMA_DEFAULT_BASE_URL, OPENAI_DEFAULT_BASE_URL, OPENROUTER_DEFAULT_BASE_URL, OllamaConfig,
    OllamaProvider, OpenAiConfig, OpenAiProvider, OpenRouterConfig, OpenRouterProvider,
    VERCEL_DEFAULT_BASE_URL, VLLM_DEFAULT_BASE_URL, VercelConfig, VercelProvider, VllmConfig,
    VllmProvider, is_loopback_host, lookup_ollama_locality,
};
use helldive_storage::memory::SessionMemory;
use helldive_storage::notes::AppNotes;
use helldive_storage::sqlite::SqliteTaskStore;
use helldive_storage::task::{StorageError, TaskOrigin, TaskRecord, TaskStatus, TaskStore};
use helldive_storage::telemetry::RunLogger;
use helldive_win_backend::{
    DriveAbortGuards, FakeAxBackend, FakeCaptureBackend, FakeInputBackend, TargetIdentity,
    Win32AxBackend, Win32CaptureBackend, Win32InputBackend, Win32UiaComBackend,
};
use serde_json::{Value, json};
use tauri::{AppHandle, Manager};

use crate::commands::{AppStateSnapshot, DesktopState, emit_snapshot};
use crate::win32_windows;

/// Maximum number of recent SQLite history rows serialized into UI snapshots.
pub const MAX_HISTORY_ITEMS: usize = 50;

/// Maximum queued hook events retained inside [`SharedHookBridge`].
const MAX_HOOK_QUEUE_LEN: usize = 64;

/// Maximum completed step entries kept on the live `activeTask` card.
const MAX_ACTIVE_STEPS: usize = 24;

/// Maximum time allowed for Ollama `/api/tags` locality verification.
const OLLAMA_LOCALITY_TIMEOUT: Duration = Duration::from_secs(3);

/// Non-secret metadata enriching recent runs stored in `tasks.sqlite`.
#[derive(Debug, Clone)]
pub struct RunMeta {
    pub mode: String,
    pub duration_ms: u64,
    pub steps_count: usize,
    pub summary: String,
    pub failed: bool,
}

/// Callback invoked whenever runtime state changes and WebViews should refresh.
type SnapshotEmitter = Arc<dyn Fn(&AppHandle) + Send + Sync>;

/// Shared runtime state held inside [`DesktopState`].
pub struct RuntimeContext {
    pub consent_store: Arc<dyn ConsentStore>,
    pub task_store: Arc<Mutex<SqliteTaskStore>>,
    pub memory: Arc<Mutex<SessionMemory>>,
    pub history: Arc<Mutex<FollowUpHistory>>,
    pub run_meta: Arc<Mutex<HashMap<u64, RunMeta>>>,
    pub confirm_handler: Arc<TauriConfirmHandler>,
    pub hook_bridge: Arc<SharedHookBridge>,
    pub session_running: Arc<AtomicBool>,
    pub session_stop: Arc<AtomicBool>,
    pub active_task: Arc<Mutex<Option<Value>>>,
    pub answer: Arc<Mutex<Option<(String, bool)>>>,
    pub companion: Arc<Mutex<CompanionState>>,
    pub app_handle: Mutex<Option<AppHandle>>,
}

impl RuntimeContext {
    /// Opens `%LOCALAPPDATA%\HellDive\tasks.sqlite` and `consent.json`, falling
    /// back safely to in-memory storage if `LOCALAPPDATA` is unavailable.
    #[must_use]
    pub fn production(redactor: SharedRedactor) -> Self {
        let consent_store: Arc<dyn ConsentStore> = match default_consent_path() {
            Some(path) => Arc::new(FileConsentStore::new(path)),
            None => Arc::new(MemoryConsentStore::new()),
        };

        let db_path = std::env::var_os("LOCALAPPDATA")
            .filter(|v| !v.is_empty())
            .map(|base| {
                std::path::PathBuf::from(base)
                    .join("HellDive")
                    .join("tasks.sqlite")
            });
        let store = db_path
            .and_then(|p| SqliteTaskStore::open(p, redactor.clone()).ok())
            .or_else(|| SqliteTaskStore::open_in_memory(redactor).ok())
            .expect("SQLite in-memory initialization must succeed");

        Self::from_stores(consent_store, store)
    }

    /// Creates an isolated in-memory runtime for offline unit tests.
    #[cfg(test)]
    #[must_use]
    pub fn for_test(redactor: SharedRedactor) -> Self {
        let consent_store: Arc<dyn ConsentStore> = Arc::new(MemoryConsentStore::new());
        let store =
            SqliteTaskStore::open_in_memory(redactor).expect("in-memory sqlite must succeed");
        Self::from_stores(consent_store, store)
    }

    fn from_stores(consent_store: Arc<dyn ConsentStore>, store: SqliteTaskStore) -> Self {
        let session_stop = Arc::new(AtomicBool::new(false));
        Self {
            consent_store,
            task_store: Arc::new(Mutex::new(store)),
            memory: Arc::new(Mutex::new(SessionMemory::default())),
            history: Arc::new(Mutex::new(FollowUpHistory::task_default())),
            run_meta: Arc::new(Mutex::new(HashMap::new())),
            confirm_handler: Arc::new(TauriConfirmHandler::new()),
            hook_bridge: Arc::new(SharedHookBridge::new(Arc::clone(&session_stop))),
            session_running: Arc::new(AtomicBool::new(false)),
            session_stop,
            active_task: Arc::new(Mutex::new(None)),
            answer: Arc::new(Mutex::new(None)),
            companion: Arc::new(Mutex::new(CompanionState::Idle)),
            app_handle: Mutex::new(None),
        }
    }

    /// Attaches the live Tauri [`AppHandle`] so confirm pills and snapshots emit.
    pub fn attach_app(&self, app: AppHandle) {
        if let Ok(mut slot) = self.app_handle.lock() {
            *slot = Some(app.clone());
        }
        let emitter: SnapshotEmitter = Arc::new(emit_snapshot);
        self.confirm_handler.set_app_and_emitter(app, emitter);
    }

    /// Requests cancellation of any running session and pending confirmation pill.
    pub fn cancel_active(&self) {
        self.session_stop.store(true, Ordering::Release);
        self.hook_bridge.push(HookEvent::EmergencyStop);
        self.confirm_handler.cancel_all();
    }

    /// Reads recent SQLite history rows mapped to the desktop `HistoryItem` shape.
    #[must_use]
    pub fn history_json(&self, now_ms: u64) -> Vec<Value> {
        let records = self
            .task_store
            .lock()
            .ok()
            .and_then(|s| s.list_recent(MAX_HISTORY_ITEMS).ok())
            .unwrap_or_default();
        let meta = self.run_meta.lock().map(|m| m.clone()).unwrap_or_default();
        map_history_records(&records, &meta, now_ms)
    }

    /// Computes honest disk-backed consent readiness copy for `Settings`.
    #[must_use]
    pub fn consent_readiness(
        &self,
        settings: &Value,
        provider: &str,
        ui_consent_flag: bool,
    ) -> (&'static str, String) {
        if provider == "demo" {
            return (
                "ok",
                "Demo mode runs offline with no network egress.".to_owned(),
            );
        }
        if provider == "chatgpt" {
            return (
                "warn",
                "ChatGPT Codex CLI bridge is not wired in this build.".to_owned(),
            );
        }
        let model = settings
            .get("model")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let base_url = match provider_base_url(settings, provider) {
            Ok(Some(url)) => url,
            Ok(None) => {
                return (
                    "ok",
                    "No remote egress configured for the active provider.".to_owned(),
                );
            }
            Err(err) => return ("warn", err),
        };
        let is_loopback = url_host_is_loopback(&base_url);
        if is_loopback && !is_ollama_cloud_model_name(model) {
            return if provider == "ollama" {
                (
                    "ok",
                    "Loopback Ollama selected; `/api/tags` locality is verified before each send."
                        .to_owned(),
                )
            } else {
                (
                    "ok",
                    "No remote egress configured for this loopback provider.".to_owned(),
                )
            };
        }
        let Ok(recipients) = consent_recipients(provider, model) else {
            return ("warn", "Invalid provider or model identifier.".to_owned());
        };
        let rec_refs: Vec<&str> = recipients.iter().map(String::as_str).collect();
        let decision = check_consent(
            self.consent_store.as_ref(),
            provider,
            &base_url,
            model,
            &OllamaLocality::Unknown,
            &rec_refs,
        );
        match decision {
            ConsentDecision::NotNeededLocal => (
                "ok",
                "No remote egress configured for the active provider.".to_owned(),
            ),
            ConsentDecision::Consented { .. } => {
                let count = list_consent_records(self.consent_store.as_ref())
                    .map(|r| r.len())
                    .unwrap_or(1);
                (
                    "ok",
                    format!("Consent recorded in consent.json ({count} provider(s))."),
                )
            }
            ConsentDecision::NotConsented { reason } => {
                if ui_consent_flag {
                    (
                        "warn",
                        format!("consent.json requires fresh confirmation: {reason}."),
                    )
                } else {
                    (
                        "warn",
                        format!(
                            "Accept privacy disclosure before sending to `{provider}` ({reason})."
                        ),
                    )
                }
            }
        }
    }
}

/// Thread-safe adapter allowing `helldive-brain` to write into the shared SQLite store.
pub struct SharedTaskStore(pub Arc<Mutex<SqliteTaskStore>>);

impl TaskStore for SharedTaskStore {
    fn insert(&mut self, record: TaskRecord) -> Result<u64, StorageError> {
        self.0
            .lock()
            .map_err(|_| StorageError::new("task store lock poisoned"))?
            .insert(record)
    }

    fn set_status(
        &mut self,
        id: u64,
        status: TaskStatus,
        updated_ms: u64,
    ) -> Result<(), StorageError> {
        self.0
            .lock()
            .map_err(|_| StorageError::new("task store lock poisoned"))?
            .set_status(id, status, updated_ms)
    }

    fn get(&self, id: u64) -> Result<Option<TaskRecord>, StorageError> {
        self.0
            .lock()
            .map_err(|_| StorageError::new("task store lock poisoned"))?
            .get(id)
    }

    fn list_recent(&self, limit: usize) -> Result<Vec<TaskRecord>, StorageError> {
        self.0
            .lock()
            .map_err(|_| StorageError::new("task store lock poisoned"))?
            .list_recent(limit)
    }
}

/// Single-producer/single-consumer hook bridge fed by the app's global hook poller.
pub struct SharedHookBridge {
    queue: Mutex<VecDeque<HookEvent>>,
    stop_flag: Arc<AtomicBool>,
    stop_emitted: AtomicBool,
}

impl SharedHookBridge {
    #[must_use]
    pub fn new(stop_flag: Arc<AtomicBool>) -> Self {
        Self {
            queue: Mutex::new(VecDeque::new()),
            stop_flag,
            stop_emitted: AtomicBool::new(false),
        }
    }

    /// Clears stale events prior to launching a new task session.
    pub fn reset(&self) {
        self.stop_flag.store(false, Ordering::Release);
        self.stop_emitted.store(false, Ordering::Release);
        if let Ok(mut q) = self.queue.lock() {
            q.clear();
        }
    }

    /// Enqueues a hook event without ever dropping `EmergencyStop` or `HookFailed`.
    pub fn push(&self, event: HookEvent) {
        if let Ok(mut q) = self.queue.lock() {
            if q.len() >= MAX_HOOK_QUEUE_LEN {
                if let Some(pos) = q.iter().position(|e| {
                    !matches!(e, HookEvent::EmergencyStop | HookEvent::HookFailed { .. })
                }) {
                    let _ = q.remove(pos);
                } else {
                    return;
                }
            }
            q.push_back(event);
        }
    }
}

impl HookBackend for SharedHookBridge {
    fn poll_event(&self) -> BoxFuture<'_, Result<Option<HookEvent>, BackendError>> {
        let next = self.queue.lock().ok().and_then(|mut q| q.pop_front());
        let event = next.or_else(|| {
            if self.stop_flag.load(Ordering::Acquire)
                && !self.stop_emitted.swap(true, Ordering::AcqRel)
            {
                Some(HookEvent::EmergencyStop)
            } else {
                None
            }
        });
        Box::pin(async move { Ok(event) })
    }

    fn stop(&self) -> BoxFuture<'_, Result<(), BackendError>> {
        Box::pin(async { Ok(()) })
    }
}

/// Real confirmation handler wired to the non-activating `ConfirmPill` window.
pub struct TauriConfirmHandler {
    pending: Mutex<HashMap<String, tokio::sync::oneshot::Sender<bool>>>,
    active_prompt: Mutex<Option<Value>>,
    app: Mutex<Option<AppHandle>>,
    emitter: Mutex<Option<SnapshotEmitter>>,
}

impl Default for TauriConfirmHandler {
    fn default() -> Self {
        Self::new()
    }
}

impl TauriConfirmHandler {
    #[must_use]
    pub fn new() -> Self {
        Self {
            pending: Mutex::new(HashMap::new()),
            active_prompt: Mutex::new(None),
            app: Mutex::new(None),
            emitter: Mutex::new(None),
        }
    }

    fn set_app_and_emitter(&self, app: AppHandle, emitter: SnapshotEmitter) {
        if let Ok(mut slot) = self.app.lock() {
            *slot = Some(app);
        }
        if let Ok(mut slot) = self.emitter.lock() {
            *slot = Some(emitter);
        }
    }

    /// Returns the currently displayed confirmation pill JSON, if any.
    #[must_use]
    pub fn active_prompt(&self) -> Option<Value> {
        self.active_prompt.lock().ok().and_then(|g| g.clone())
    }

    /// Resolves a pending confirmation prompt by ID. Returns `false` if unknown.
    pub fn reply(&self, confirm_id: &str, approved: bool) -> bool {
        let sender = self
            .pending
            .lock()
            .ok()
            .and_then(|mut map| map.remove(confirm_id));
        if let Some(tx) = sender {
            let _ = tx.send(approved);
            return true;
        }
        false
    }

    /// Denies and clears every pending confirmation immediately.
    pub fn cancel_all(&self) {
        let drained: Vec<_> = self
            .pending
            .lock()
            .map(|mut map| map.drain().map(|(_, tx)| tx).collect())
            .unwrap_or_default();
        for tx in drained {
            let _ = tx.send(false);
        }
        if let Ok(mut slot) = self.active_prompt.lock() {
            *slot = None;
        }
        self.hide_and_emit();
    }

    fn show_and_emit(&self) {
        let app = self.app.lock().ok().and_then(|g| g.clone());
        let emitter = self.emitter.lock().ok().and_then(|g| g.clone());
        if let Some(ref handle) = app {
            let handle_ui = handle.clone();
            let _ = handle.run_on_main_thread(move || {
                if let Some(win) = handle_ui.get_webview_window("confirm") {
                    win32_windows::configure_no_activate(&win);
                    let _ = win.show();
                }
            });
            if let Some(emit) = emitter {
                emit(handle);
            }
        }
    }

    fn emit_only(&self) {
        let app = self.app.lock().ok().and_then(|g| g.clone());
        let emitter = self.emitter.lock().ok().and_then(|g| g.clone());
        if let (Some(handle), Some(emit)) = (app, emitter) {
            emit(&handle);
        }
    }

    fn hide_and_emit(&self) {
        let app = self.app.lock().ok().and_then(|g| g.clone());
        let emitter = self.emitter.lock().ok().and_then(|g| g.clone());
        if let Some(ref handle) = app {
            let handle_ui = handle.clone();
            let _ = handle.run_on_main_thread(move || {
                if let Some(win) = handle_ui.get_webview_window("confirm") {
                    let _ = win.hide();
                }
            });
            if let Some(emit) = emitter {
                emit(handle);
            }
        }
    }
}

impl ConfirmHandler for TauriConfirmHandler {
    fn confirm<'a>(&'a self, req: &'a ConfirmRequest) -> BoxFuture<'a, bool> {
        let confirm_id = format!("c_{}", req.cmd_id);
        let total_s = req.countdown_s.max(1);
        let prompt = json!({
            "confirmId": confirm_id,
            "summary": req.source,
            "detail": req.message,
            "countdownS": total_s,
            "totalS": total_s,
            "alwaysAsk": true,
            "riskTag": risk_tag_for(&req.rule_id),
        });
        Box::pin(async move {
            let (tx, mut rx) = tokio::sync::oneshot::channel::<bool>();
            if let Ok(mut map) = self.pending.lock() {
                map.insert(confirm_id.clone(), tx);
            } else {
                return false;
            }
            if let Ok(mut slot) = self.active_prompt.lock() {
                *slot = Some(prompt);
            }
            self.show_and_emit();

            let mut remaining = total_s;
            let approved = loop {
                match tokio::time::timeout(Duration::from_secs(1), &mut rx).await {
                    Ok(res) => break res.unwrap_or(false),
                    Err(_) => {
                        remaining = remaining.saturating_sub(1);
                        if remaining == 0 {
                            break false;
                        }
                        if let Ok(mut slot) = self.active_prompt.lock()
                            && let Some(ref mut obj) = *slot
                        {
                            obj["countdownS"] = json!(remaining);
                        }
                        self.emit_only();
                    }
                }
            };

            if let Ok(mut map) = self.pending.lock() {
                map.remove(&confirm_id);
            }
            if let Ok(mut slot) = self.active_prompt.lock() {
                *slot = None;
            }
            self.hide_and_emit();
            approved
        })
    }
}

/// Overlay sink forwarding `CompanionState` updates into `DesktopState`.
struct TauriOverlaySink {
    app: AppHandle,
    companion: Arc<Mutex<CompanionState>>,
}

impl OverlaySink for TauriOverlaySink {
    fn set_state(&self, state: CompanionState) -> BoxFuture<'_, ()> {
        if let Ok(mut slot) = self.companion.lock() {
            *slot = state;
        }
        emit_snapshot(&self.app);
        Box::pin(async {})
    }

    fn emit(&self, _event: helldive_protocol::session::BrainEvent) -> BoxFuture<'_, ()> {
        emit_snapshot(&self.app);
        Box::pin(async {})
    }
}

/// Speculative sink updating active task steps safely (already redacted targets).
struct TauriSpeculativeSink {
    app: AppHandle,
    active_task: Arc<Mutex<Option<Value>>>,
}

impl SpeculativeSink for TauriSpeculativeSink {
    fn emit<'a>(&'a self, event: SpeculativeEvent) -> BoxFuture<'a, ()> {
        if let Ok(mut slot) = self.active_task.lock()
            && let Some(ref mut task) = *slot
            && let Some(steps) = task.get_mut("steps").and_then(Value::as_array_mut)
        {
            match event {
                SpeculativeEvent::Started { cmd_id, target } => {
                    for s in steps.iter_mut() {
                        if s["status"] == "active" {
                            s["status"] = json!("done");
                        }
                    }
                    if steps.len() >= MAX_ACTIVE_STEPS {
                        steps.remove(0);
                    }
                    steps.push(json!({
                        "id": format!("s_{cmd_id}"),
                        "label": target,
                        "status": "active",
                    }));
                }
                SpeculativeEvent::Withdrawn { cmd_id, reason } => {
                    let sid = format!("s_{cmd_id}");
                    if let Some(existing) = steps.iter_mut().find(|s| s["id"] == sid) {
                        existing["status"] = json!("error");
                        existing["elapsedLabel"] = json!(reason);
                    }
                }
            }
        }
        emit_snapshot(&self.app);
        Box::pin(async {})
    }
}

/// Wraps a `CaptureBackend` so BMP24 frames are never mislabeled as `image/jpeg`.
struct ValidatedMediaSource<'a> {
    inner: &'a dyn CaptureBackend,
    require_jpeg: bool,
}

impl MediaSource for ValidatedMediaSource<'_> {
    fn next_frame<'a>(
        &'a self,
        req: &'a CaptureRequest,
    ) -> BoxFuture<'a, Result<CapturedFrame, BackendError>> {
        let req = req.clone();
        let require_jpeg = self.require_jpeg;
        Box::pin(async move {
            let mut captured = self.inner.capture(&req).await?;
            #[cfg(windows)]
            if !captured.frames_held && helldive_win_backend::is_browser_password_focused() {
                captured.frames_held = true;
                return Ok(captured);
            }
            if captured.frames_held || !require_jpeg {
                return Ok(captured);
            }
            if !is_jpeg_bytes(&captured.frame.payload) {
                return Err(BackendError {
                    code: "jpeg_encoder_required".to_owned(),
                    message: "Captured frame is BMP24, which cannot be sent as image/jpeg. Live cloud vision requires approving WIC-JPEG (`windows` crate) or a JPEG encoder crate; Demo mode runs end-to-end offline.".to_owned(),
                });
            }
            Ok(captured)
        })
    }
}

/// Wraps COM `IUIAutomation` (`IUIAutomationCacheRequest`) with automatic
/// fallback to `EnumChildWindows` when COM UIA is unavailable.
struct HybridAxBackend {
    com: Win32UiaComBackend,
    gdi: Win32AxBackend,
}

impl helldive_protocol::traits::AxBackend for HybridAxBackend {
    fn snapshot<'a>(
        &'a self,
        target_app: Option<&'a str>,
    ) -> BoxFuture<'a, Result<helldive_protocol::traits::AxSnapshot, BackendError>> {
        let target = target_app.map(ToOwned::to_owned);
        Box::pin(async move {
            match self.com.snapshot(target.as_deref()).await {
                Ok(snap) => Ok(snap),
                Err(err) if err.code == "secure_window_blocked" => Err(err),
                Err(_) => self.gdi.snapshot(target.as_deref()).await,
            }
        })
    }
}

/// Ensures `session_running` and UI state always reset even on panic or early return.
struct SessionGuard {
    app: AppHandle,
    running: Arc<AtomicBool>,
    active_task: Arc<Mutex<Option<Value>>>,
    confirm_handler: Arc<TauriConfirmHandler>,
    was_drive: bool,
}

impl Drop for SessionGuard {
    fn drop(&mut self) {
        self.confirm_handler.cancel_all();
        if self.was_drive {
            #[cfg(windows)]
            if let Some(state) = self.app.try_state::<DesktopState>()
                && let Ok(slot) = state.hook_backend.lock()
                && let Some(ref hb) = *slot
            {
                hb.set_takeover_enabled(false);
            }
        }
        if let Ok(mut slot) = self.active_task.lock() {
            *slot = None;
        }
        self.running.store(false, Ordering::Release);
        emit_snapshot(&self.app);
    }
}

/// Returns `true` when `bytes` begins with a JPEG SOI marker (`FF D8 FF`).
#[must_use]
pub fn is_jpeg_bytes(bytes: &[u8]) -> bool {
    bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF
}

/// Parses a UI mode string into `helldive_protocol::session::Mode`.
pub fn parse_mode(mode: &str) -> Result<Mode, String> {
    match mode {
        "dry-run" => Ok(Mode::DryRun),
        "background" => Ok(Mode::Background),
        "drive" => Ok(Mode::Drive),
        "guide" => Ok(Mode::Guide),
        other => Err(format!("invalid mode `{other}`")),
    }
}

/// Maps a gate rule ID to one of the desktop `ConfirmPrompt.riskTag` literals.
#[must_use]
pub fn risk_tag_for(rule_id: &str) -> &'static str {
    let lower = rule_id.to_ascii_lowercase();
    if lower.contains("pay") || lower.contains("purchase") || lower.contains("billing") {
        "payment"
    } else if lower.contains("cred") || lower.contains("password") || lower.contains("secret") {
        "credentials"
    } else if lower.contains("sign") {
        "signature"
    } else if lower.contains("del") || lower.contains("destroy") || lower.contains("remove") {
        "delete"
    } else if lower.contains("close") || lower.contains("quit") || lower.contains("exit") {
        "close"
    } else if lower.contains("send") || lower.contains("submit") || lower.contains("enter") {
        "send"
    } else {
        "system"
    }
}

/// Resolves the active provider's configured origin URL (`Ok(None)` for `demo`).
pub fn provider_base_url(settings: &Value, provider: &str) -> Result<Option<String>, String> {
    let get_url = |key: &str, default: &str| {
        settings
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(default)
            .to_owned()
    };
    match provider {
        "demo" => Ok(None),
        "openai" => Ok(Some(OPENAI_DEFAULT_BASE_URL.to_owned())),
        "anthropic" => Ok(Some(ANTHROPIC_DEFAULT_BASE_URL.to_owned())),
        "gemini" => Ok(Some(GEMINI_DEFAULT_BASE_URL.to_owned())),
        "openrouter" => Ok(Some(OPENROUTER_DEFAULT_BASE_URL.to_owned())),
        "deepseek" => Ok(Some(DEEPSEEK_DEFAULT_BASE_URL.to_owned())),
        "vercel" => Ok(Some(VERCEL_DEFAULT_BASE_URL.to_owned())),
        "ollama" => Ok(Some(get_url("ollamaUrl", OLLAMA_DEFAULT_BASE_URL))),
        "lmstudio" => Ok(Some(get_url("lmstudioUrl", LMSTUDIO_DEFAULT_BASE_URL))),
        "vllm" => Ok(Some(get_url("vllmUrl", VLLM_DEFAULT_BASE_URL))),
        "chatgpt" => Err("ChatGPT Codex CLI bridge is not wired in this build.".to_owned()),
        other => Err(format!("unsupported provider `{other}`")),
    }
}

/// Computes declared recipients for `consent.json` (router + static vendor prefix).
pub fn consent_recipients(provider: &str, model: &str) -> Result<Vec<String>, String> {
    let p = provider.trim().to_ascii_lowercase();
    if p.is_empty() || p.len() > 64 || p.chars().any(char::is_control) {
        return Err("invalid provider identifier for consent".to_owned());
    }
    let mut out = vec![p.clone()];
    if matches!(p.as_str(), "openrouter" | "vercel")
        && let Some((vendor, _)) = model.split_once('/')
    {
        let v = vendor.trim().to_ascii_lowercase();
        if !v.is_empty() && v.len() <= 64 && !v.chars().any(char::is_control) && v != p {
            out.push(v);
        }
    }
    Ok(out)
}

/// Synchronizes UI `consentAccepted` updates to disk-backed `consent.json`.
pub fn sync_consent_setting(
    store: &dyn ConsentStore,
    settings: &Value,
    accepted: bool,
    now_s: u64,
) -> Result<(), String> {
    let provider = settings
        .get("provider")
        .and_then(Value::as_str)
        .unwrap_or("demo");
    if provider == "demo" || provider == "chatgpt" {
        return Ok(());
    }
    if !accepted {
        revoke_consent(store, provider).map_err(|e| e.to_string())?;
        return Ok(());
    }
    let Some(base_url) = provider_base_url(settings, provider)? else {
        return Ok(());
    };
    let model = settings
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if url_host_is_loopback(&base_url) {
        if is_ollama_cloud_model_name(model) {
            return Err(
                "Cloud Ollama models require explicit remote_host consent; loopback consent cannot cover them."
                    .to_owned(),
            );
        }
        return Ok(());
    }
    let recipients = consent_recipients(provider, model)?;
    let refs: Vec<&str> = recipients.iter().map(String::as_str).collect();
    record_consent(store, provider, &base_url, &refs, now_s.max(1)).map_err(|e| e.to_string())?;
    Ok(())
}

/// Formats a millisecond UNIX timestamp into `(time_label, timestamp_label)` in UTC
/// using Howard Hinnant's civil-from-days conversion (zero external date crates).
#[must_use]
pub fn format_utc_date_time(ms: u64) -> (String, String) {
    let secs = ms / 1_000;
    let days = (secs / 86_400) as i64;
    let sod = secs % 86_400;
    let hh = sod / 3_600;
    let mm = (sod % 3_600) / 60;

    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };

    let time = format!("{hh:02}:{mm:02} UTC");
    let full = format!("{year:04}-{m:02}-{d:02} {time}");
    (time, full)
}

/// Maps `helldive_storage::TaskRecord` rows into the desktop `HistoryItem` schema.
#[must_use]
pub fn map_history_records(
    records: &[TaskRecord],
    meta: &HashMap<u64, RunMeta>,
    now_ms: u64,
) -> Vec<Value> {
    let now_day = now_ms / 86_400_000;
    records
        .iter()
        .map(|r| {
            let rec_day = r.created_ms / 86_400_000;
            let day_group = match now_day.saturating_sub(rec_day) {
                0 => "Today",
                1 => "Yesterday",
                _ => "Earlier",
            };
            let (time_label, timestamp_label) = format_utc_date_time(r.created_ms);
            let m = meta.get(&r.id);
            let status = if m.is_some_and(|x| x.failed) {
                "failed"
            } else {
                match r.status {
                    TaskStatus::Done => "done",
                    TaskStatus::Stopped | TaskStatus::Active | TaskStatus::Queued => "stopped",
                }
            };
            let duration_ms = m
                .map(|x| x.duration_ms)
                .unwrap_or_else(|| r.updated_ms.saturating_sub(r.created_ms));
            let duration_label = if duration_ms < 1_000 {
                format!("{duration_ms} ms")
            } else {
                format!("{:.1} s", duration_ms as f64 / 1_000.0)
            };
            let summary = m
                .map(|x| x.summary.clone())
                .unwrap_or_else(|| match r.status {
                    TaskStatus::Done => "Completed.".to_owned(),
                    TaskStatus::Stopped => "Stopped before completion.".to_owned(),
                    TaskStatus::Active | TaskStatus::Queued => "Interrupted session.".to_owned(),
                });
            let origin = match r.origin {
                TaskOrigin::User => "user",
                TaskOrigin::Model => "model",
            };
            json!({
                "id": format!("t_{}", r.id),
                "title": r.summary,
                "mode": m.map(|x| x.mode.as_str()).unwrap_or("background"),
                "status": status,
                "dayGroup": day_group,
                "timeLabel": time_label,
                "origin": origin,
                "durationLabel": duration_label,
                "stepsCount": m.map(|x| x.steps_count).unwrap_or(0),
                "timestampLabel": timestamp_label,
                "summary": summary,
                "notes": r.notes,
                "titleIsRedacted": r.summary.contains("[REDACTED"),
                "canSaveRoutine": false,
                "actions": [],
            })
        })
        .collect()
}

/// Converts a [`StopReason`] into `(statusLabel, statusTone, message, isProblem)`.
#[must_use]
pub fn stop_reason_summary(
    reason: &StopReason,
    redactor: &SharedRedactor,
) -> (&'static str, &'static str, String, bool) {
    match reason {
        StopReason::Done { summary } => {
            ("Done", "ready", redactor.scrub_for_storage(summary), false)
        }
        StopReason::EmergencyStop => (
            "Stopped",
            "paused",
            "Stopped by Esc×2 or Stop.".to_owned(),
            false,
        ),
        StopReason::UserTakeover { reason } => (
            "Paused",
            "paused",
            format!(
                "Paused for user takeover ({}).",
                redactor.scrub_for_storage(reason)
            ),
            false,
        ),
        StopReason::DriveConsentRequired => (
            "Blocked",
            "error",
            "Drive mode is disabled in Safety settings.".to_owned(),
            true,
        ),
        StopReason::AdoptNeverApp { exe } => (
            "Blocked",
            "error",
            format!(
                "Refused protected app `{}` in Private mode.",
                redactor.scrub_for_storage(exe)
            ),
            true,
        ),
        StopReason::FramesHeld => (
            "Paused",
            "paused",
            "Capture paused because a sensitive window could not be masked safely.".to_owned(),
            true,
        ),
        StopReason::EmptyReply => (
            "Stopped",
            "paused",
            "Model returned no actionable commands.".to_owned(),
            true,
        ),
        StopReason::MaxTurns { limit } => (
            "Stopped",
            "paused",
            format!("Stopped after reaching the {limit}-turn safety limit."),
            false,
        ),
        StopReason::Timeout { max_seconds } => (
            "Stopped",
            "paused",
            format!("Session timed out after {max_seconds} s."),
            true,
        ),
        StopReason::CaptureFailed { message } => {
            ("Error", "error", redactor.scrub_for_storage(message), true)
        }
        StopReason::ProviderFailed { message } => {
            ("Error", "error", redactor.scrub_for_storage(message), true)
        }
        StopReason::HookFailed { message } => (
            "Error",
            "error",
            format!(
                "Global hook failed: {}",
                redactor.scrub_for_storage(message)
            ),
            true,
        ),
        StopReason::StreamAborted { reason } => (
            "Error",
            "error",
            format!(
                "Stream aborted safely: {}",
                redactor.scrub_for_storage(reason)
            ),
            true,
        ),
        other => (
            "Stopped",
            "paused",
            redactor.scrub_for_storage(&format!("{other:?}")),
            true,
        ),
    }
}

/// Maps `CompanionState` to the desktop snapshot literal and label.
#[must_use]
pub const fn companion_json_fields(state: CompanionState) -> (&'static str, &'static str) {
    match state {
        CompanionState::Idle => ("idle", "Idle"),
        CompanionState::Listening => ("listening", "Listening"),
        CompanionState::Thinking => ("thinking", "Thinking"),
        CompanionState::Working => ("working", "Working"),
        CompanionState::Paused => ("paused", "Paused"),
        CompanionState::Error => ("error", "Error"),
        CompanionState::Done => ("done", "Done"),
    }
}

fn url_host_is_loopback(url: &str) -> bool {
    let Some((_, rest)) = url.trim().split_once("://") else {
        return false;
    };
    let authority = rest.split('/').next().unwrap_or("");
    let host = if authority.starts_with('[') {
        authority
            .find(']')
            .map(|end| &authority[..=end])
            .unwrap_or(authority)
    } else {
        authority.split(':').next().unwrap_or(authority)
    };
    is_loopback_host(host)
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

fn build_live_provider(
    provider: &str,
    model: &str,
    base_url: &str,
    settings: &Value,
    credentials: &dyn CredentialStore,
    redactor: &SharedRedactor,
) -> Result<(Box<dyn Provider>, bool), String> {
    let require_key = |id: &str| -> Result<String, String> {
        let key = credentials
            .read(id, redactor)
            .map_err(|e| redactor.scrub_for_storage(&e.to_string()))?
            .ok_or_else(|| format!("No API key saved for `{id}` in Windows Credential Manager."))?;
        Ok(key.expose_secret().to_owned())
    };
    let origin_for = |url: &str| -> Result<KeyOrigin, String> {
        KeyOrigin::parse(url).map_err(|e| redactor.scrub_for_storage(&e.to_string()))
    };

    match provider {
        "openai" => {
            let mut cfg = OpenAiConfig::new(model, require_key("openai")?);
            cfg.base_url = base_url.to_owned();
            let p = OpenAiProvider::new(cfg, redactor.clone())
                .map_err(|e| redactor.scrub_for_storage(&e.to_string()))?;
            Ok((Box::new(p), true))
        }
        "anthropic" => {
            let mut cfg = AnthropicConfig::new(model, require_key("anthropic")?);
            cfg.base_url = base_url.to_owned();
            let p = AnthropicProvider::new(cfg, redactor.clone())
                .map_err(|e| redactor.scrub_for_storage(&e.to_string()))?;
            Ok((Box::new(p), true))
        }
        "gemini" => {
            let mut cfg = GeminiConfig::new(model, require_key("gemini")?);
            cfg.base_url = base_url.to_owned();
            let p = GeminiProvider::new(cfg, redactor.clone())
                .map_err(|e| redactor.scrub_for_storage(&e.to_string()))?;
            Ok((Box::new(p), true))
        }
        "openrouter" => {
            let mut cfg = OpenRouterConfig::new(model, require_key("openrouter")?);
            cfg.base_url = base_url.to_owned();
            let p = OpenRouterProvider::new(cfg, redactor.clone())
                .map_err(|e| redactor.scrub_for_storage(&e.to_string()))?;
            Ok((Box::new(p), true))
        }
        "deepseek" => {
            let mut cfg = DeepSeekConfig::new(model, require_key("deepseek")?);
            cfg.base_url = base_url.to_owned();
            let p = DeepSeekProvider::new(cfg, redactor.clone())
                .map_err(|e| redactor.scrub_for_storage(&e.to_string()))?;
            Ok((Box::new(p), false))
        }
        "vercel" => {
            let mut cfg = VercelConfig::new(model, require_key("vercel")?);
            cfg.base_url = base_url.to_owned();
            let p = VercelProvider::new(cfg, redactor.clone())
                .map_err(|e| redactor.scrub_for_storage(&e.to_string()))?;
            Ok((Box::new(p), false))
        }
        "ollama" => {
            let mut cfg = OllamaConfig::new(model);
            cfg.base_url = base_url.to_owned();
            cfg.think = settings.get("ollamaThink").and_then(Value::as_bool);
            let p = OllamaProvider::new(cfg, redactor.clone())
                .map_err(|e| redactor.scrub_for_storage(&e.to_string()))?;
            Ok((Box::new(p), true))
        }
        "lmstudio" => {
            let mut cfg = LmStudioConfig::new(model);
            cfg.base_url = base_url.to_owned();
            if let Some(key) = credentials.read("lmstudio", redactor).ok().flatten() {
                cfg.key_bound_origin = Some(origin_for(base_url)?);
                cfg.api_key = Some(key.expose_secret().to_owned());
            }
            let p = LmStudioProvider::new(cfg, redactor.clone())
                .map_err(|e| redactor.scrub_for_storage(&e.to_string()))?;
            Ok((Box::new(p), false))
        }
        "vllm" => {
            let mut cfg = VllmConfig::new(model);
            cfg.base_url = base_url.to_owned();
            if let Some(key) = credentials.read("vllm", redactor).ok().flatten() {
                cfg.key_bound_origin = Some(origin_for(base_url)?);
                cfg.api_key = Some(key.expose_secret().to_owned());
            }
            let p = VllmProvider::new(cfg, redactor.clone())
                .map_err(|e| redactor.scrub_for_storage(&e.to_string()))?;
            Ok((Box::new(p), false))
        }
        other => Err(format!(
            "provider `{other}` is not supported for live sessions"
        )),
    }
}

#[cfg(windows)]
fn resolve_target_identity(target_app: Option<&str>) -> Option<TargetIdentity> {
    let needle = target_app?.trim().to_ascii_lowercase();
    if needle.is_empty() {
        return None;
    }
    let windows = helldive_win_backend::enumerate_windows().ok()?;
    windows.into_iter().find_map(|w| {
        if helldive_win_backend::filter_private_candidate(&w).is_err() {
            return None;
        }
        let identity = helldive_privacy::ProcessIdentity {
            pid: w.pid,
            creation_time_100ns: w.start_time_100ns?,
            exe_name: w.exe.clone(),
        };
        if helldive_privacy::verify_bound_process(&identity, Some(&identity)).is_err() {
            return None;
        }
        let matches = w.exe.to_ascii_lowercase() == needle
            || w.exe.to_ascii_lowercase().contains(&needle)
            || w.title.to_ascii_lowercase().contains(&needle);
        matches.then_some(TargetIdentity {
            hwnd: w.hwnd,
            pid: w.pid,
            start_time_100ns: w.start_time_100ns,
        })
    })
}

/// Validates session prerequisites and spawns a dedicated OS thread driving
/// `helldive_brain::run_session_async` against live or demo backends.
pub fn spawn_task_session(
    app: AppHandle,
    task_text: String,
    mode_str: String,
) -> Result<(), String> {
    let state = app.state::<DesktopState>();
    let mode = parse_mode(&mode_str)?;
    let (settings, target_app, hook_active) = {
        let guard = state.inner.lock().map_err(|_| "state lock poisoned")?;
        (
            guard.settings.clone(),
            guard.target_app.clone(),
            state.hook_active.load(Ordering::Acquire),
        )
    };
    let provider_id = settings
        .get("provider")
        .and_then(Value::as_str)
        .unwrap_or("demo")
        .to_owned();
    let model = settings
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or("demo")
        .to_owned();
    if mode == Mode::Drive && provider_id != "demo" && !hook_active {
        return Err("Drive mode requires active global Esc×2 hooks.".to_owned());
    }
    // Fail fast on unsupported providers before claiming the running slot.
    let base_url_opt = provider_base_url(&settings, &provider_id)?;

    let rt = Arc::clone(&state.runtime);
    if rt
        .session_running
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Err("A task is already running. Press Stop or Esc×2 first.".to_owned());
    }

    rt.hook_bridge.reset();
    if let Ok(mut ans) = rt.answer.lock() {
        *ans = None;
    }
    if let Ok(mut comp) = rt.companion.lock() {
        *comp = CompanionState::Thinking;
    }
    if let Ok(mut act) = rt.active_task.lock() {
        *act = Some(json!({
            "id": format!("run_{}", now_ms()),
            "title": task_text,
            "elapsedLabel": "0:00",
            "origin": "user",
            "steps": [
                { "id": "s_init", "label": format!("Received request ({mode_str})"), "status": "done", "elapsedLabel": "0.0 s" },
                { "id": "s_plan", "label": "Starting session", "status": "active" },
            ],
        }));
    }

    let drive_allowed = settings
        .get("driveAllowed")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let confirmations = settings
        .get("confirmations")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let hide_pw = settings
        .get("hidePasswordManagers")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let app_notes_enabled = settings
        .get("appNotesEnabled")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let memory_enabled = settings
        .get("memoryEnabled")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let log_sessions = settings
        .get("logSessions")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let stt_language = settings
        .get("sttLanguage")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let excluded_apps: Vec<String> = settings
        .get("excludedApps")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();

    let mut config = PlannerConfig {
        mode,
        capture: if target_app.is_some() {
            Capture::App
        } else {
            Capture::Screen
        },
        target_app: target_app.clone(),
        app_notes_enabled,
        drive_allowed,
        stt_language,
        ..PlannerConfig::default()
    };
    config.gate.confirmations = confirmations;
    if provider_id == "demo" {
        config.max_turns = 2;
    }

    let credentials = Arc::clone(&state.credentials);
    let redactor = state.redactor.clone();
    let is_drive = mode == Mode::Drive && provider_id != "demo";
    let spawn_app = app.clone();

    #[cfg(windows)]
    let hook_alive_flag = state
        .hook_backend
        .lock()
        .ok()
        .and_then(|slot| slot.as_ref().map(|hb| hb.alive_flag()));
    #[cfg(windows)]
    if is_drive
        && let Ok(slot) = state.hook_backend.lock()
        && let Some(ref hb) = *slot
    {
        hb.set_takeover_enabled(true);
    }

    emit_snapshot(&app);

    let rt_thread = Arc::clone(&rt);
    let spawn_res = std::thread::Builder::new()
        .name("helldive-session".to_owned())
        .spawn(move || {
            let rt = rt_thread;
            let _guard = SessionGuard {
                app: spawn_app.clone(),
                running: Arc::clone(&rt.session_running),
                active_task: Arc::clone(&rt.active_task),
                confirm_handler: Arc::clone(&rt.confirm_handler),
                was_drive: is_drive,
            };
            let started = Instant::now();

            let Ok(tokio_rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                finish_with_error(&spawn_app, &rt, "Failed to start async runtime.");
                return;
            };

            let decider = LocalDecider::new();
            let overlay = TauriOverlaySink {
                app: spawn_app.clone(),
                companion: Arc::clone(&rt.companion),
            };
            let spec = TauriSpeculativeSink {
                app: spawn_app.clone(),
                active_task: Arc::clone(&rt.active_task),
            };
            let mut store_adapter = SharedTaskStore(Arc::clone(&rt.task_store));

            let report = tokio_rt.block_on(async {
                if provider_id == "demo" {
                    let provider = FakeProvider::demo();
                    let capture = FakeCaptureBackend::default();
                    let media = CaptureMediaSource(&capture);
                    let ax = FakeAxBackend::default();
                    let input = FakeInputBackend::default();
                    let mut deps = AsyncPlannerDeps {
                        provider: &provider,
                        decider: &decider,
                        media: &media,
                        ax: &ax,
                        input: &input,
                        hooks: rt.hook_bridge.as_ref(),
                        confirm: rt.confirm_handler.as_ref(),
                        overlay: Some(&overlay),
                        speculative: Some(&spec),
                        store: Some(&mut store_adapter),
                        redactor: Some(&redactor),
                        app_notes: None,
                        memory: None,
                        history: None,
                        logger: None,
                    };
                    return Ok(run_session_async(&config, &task_text, TaskOrigin::User, false, &mut deps).await);
                }

                let base_url = base_url_opt.ok_or_else(|| "Missing provider base URL.".to_owned())?;
                let locality = if provider_id == "ollama" {
                    lookup_ollama_locality(
                        &base_url,
                        &model,
                        None,
                        None,
                        false,
                        OLLAMA_LOCALITY_TIMEOUT,
                        &redactor,
                    )
                    .await
                } else {
                    OllamaLocality::Local
                };
                let recipients = consent_recipients(&provider_id, &model)?;
                let rec_refs: Vec<&str> = recipients.iter().map(String::as_str).collect();
                let keep_local = settings
                    .get("keepLocal")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                let only_named_hosted = settings
                    .get("onlyNamedHosted")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let egress_policy = EgressPolicy {
                    source: RequestSource::Interactive,
                    allowed_providers: Vec::new(),
                    allowed_deciders: Vec::new(),
                    keep_local,
                    planner_locality: PlannerLocality::Unknown,
                    only_named_hosted,
                    named_hosted_planners: Vec::new(),
                    named_hosted_deciders: Vec::new(),
                    named_hosted_speech: Vec::new(),
                };
                match check_egress(
                    rt.consent_store.as_ref(),
                    &egress_policy,
                    &EgressRequest {
                        role: EgressRole::Planner,
                        provider: &provider_id,
                        model: &model,
                        endpoint: EgressEndpoint::Network {
                            base_url: &base_url,
                            locality: &locality,
                        },
                        recipients: &rec_refs,
                    },
                ) {
                    EgressDecision::Allowed { .. } => {}
                    EgressDecision::Blocked { reason } => {
                        let extra = match (&locality, &reason) {
                            (OllamaLocality::Remote(host), _) => {
                                format!(" Ollama model forwards to remote host {host}.")
                            }
                            (
                                OllamaLocality::Unknown,
                                EgressDenyReason::UnknownLocality
                                | EgressDenyReason::ConsentDenied(
                                    ConsentDenyReason::OllamaLocalityUnknown,
                                ),
                            ) => format!(
                                " Could not verify Ollama model '{model}' via /api/tags at {base_url} (make sure Ollama is running and '{model}' is pulled, e.g. `ollama pull {model}` — failing closed)."
                            ),
                            _ => String::new(),
                        };
                        return Err(format!("Egress policy blocked request: {reason}.{extra}"));
                    }
                }

                let (provider, require_jpeg) = build_live_provider(
                    &provider_id,
                    &model,
                    &base_url,
                    &settings,
                    credentials.as_ref(),
                    &redactor,
                )?;
                let occlusion = OcclusionConfig {
                    show_password_managers: !hide_pw,
                    exclude_apps: excluded_apps,
                };
                let capture = Win32CaptureBackend::with_wgc(occlusion, false);
                let media = ValidatedMediaSource {
                    inner: &capture,
                    require_jpeg,
                };
                let ax = HybridAxBackend {
                    com: Win32UiaComBackend::new(),
                    gdi: Win32AxBackend,
                };
                let input = Win32InputBackend::new();
                #[cfg(windows)]
                {
                    let target_id = resolve_target_identity(target_app.as_deref());
                    let req_fg = if is_drive {
                        target_id.map(|t| t.hwnd)
                    } else {
                        None
                    };
                    input.set_target(target_id);
                    input.set_abort_guards(DriveAbortGuards {
                        hooks_alive: hook_alive_flag,
                        user_interrupted: Some(Arc::clone(&rt.session_stop)),
                        require_foreground_hwnd: req_fg,
                    });
                }

                let app_notes = if app_notes_enabled {
                    std::env::var_os("LOCALAPPDATA")
                        .filter(|v| !v.is_empty())
                        .map(|base| {
                            std::path::PathBuf::from(base)
                                .join("HellDive")
                                .join("app-notes.json")
                        })
                        .and_then(|path| AppNotes::load(&path).ok())
                } else {
                    None
                };
                let mut session_memory = if memory_enabled {
                    rt.memory.lock().ok().map(|m| m.clone())
                } else {
                    None
                };
                let mut follow_up_history = if memory_enabled {
                    rt.history.lock().ok().map(|h| h.clone())
                } else {
                    None
                };
                let run_logger = if log_sessions {
                    std::env::var_os("LOCALAPPDATA")
                        .filter(|v| !v.is_empty())
                        .map(|base| {
                            let path = std::path::PathBuf::from(base)
                                .join("HellDive")
                                .join("runs")
                                .join(format!("session-{}.jsonl", now_ms()));
                            RunLogger::new(path, true)
                        })
                } else {
                    None
                };

                let mut deps = AsyncPlannerDeps {
                    provider: provider.as_ref(),
                    decider: &decider,
                    media: &media,
                    ax: &ax,
                    input: &input,
                    hooks: rt.hook_bridge.as_ref(),
                    confirm: rt.confirm_handler.as_ref(),
                    overlay: Some(&overlay),
                    speculative: Some(&spec),
                    store: Some(&mut store_adapter),
                    redactor: Some(&redactor),
                    app_notes: app_notes.as_ref(),
                    memory: session_memory.as_mut(),
                    history: follow_up_history.as_mut(),
                    logger: run_logger.as_ref(),
                };
                let rep =
                    run_session_async(&config, &task_text, TaskOrigin::User, false, &mut deps).await;
                if let Some(updated_mem) = session_memory
                    && let Ok(mut slot) = rt.memory.lock()
                {
                    *slot = updated_mem;
                }
                if let Some(updated_hist) = follow_up_history
                    && let Ok(mut slot) = rt.history.lock()
                {
                    *slot = updated_hist;
                }
                Ok(rep)
            });

            match report {
                Ok(rep) => {
                    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
                    let steps_count: usize = rep.turns.iter().map(|t| t.steps.len()).sum();
                    let (label, tone, msg, is_problem) =
                        stop_reason_summary(&rep.stop_reason, &redactor);
                    if let Some(id) = rep.task_id
                        && let Ok(mut meta) = rt.run_meta.lock()
                    {
                        meta.insert(
                            id,
                            RunMeta {
                                mode: mode_str,
                                duration_ms,
                                steps_count,
                                summary: msg.clone(),
                                failed: is_problem,
                            },
                        );
                    }
                    let st = spawn_app.state::<DesktopState>();
                    if let Ok(mut g) = st.inner.lock() {
                        g.status_label = label.to_owned();
                        g.status_tone = tone.to_owned();
                    }
                    if let Ok(mut ans) = rt.answer.lock() {
                        *ans = Some((msg.clone(), is_problem));
                    }
                    let tts_settings = st.inner.lock().ok().map(|g| g.settings.clone());
                    if let Some(ref s) = tts_settings {
                        st.voice.speak_reply_if_enabled(s, &msg);
                    }
                    st.log_event(
                        if is_problem { "WARN" } else { "INFO" },
                        "session_finished",
                        &format!(
                            "provider={provider_id} status={label} turns={} steps={steps_count} released={}",
                            rep.turns.len(),
                            rep.released_inputs.len()
                        ),
                    );
                }
                Err(err) => {
                    finish_with_error(&spawn_app, &rt, &err);
                }
            }
        });

    if let Err(err) = spawn_res {
        if is_drive {
            #[cfg(windows)]
            if let Ok(slot) = state.hook_backend.lock()
                && let Some(ref hb) = *slot
            {
                hb.set_takeover_enabled(false);
            }
        }
        if let Ok(mut act) = rt.active_task.lock() {
            *act = None;
        }
        if let Ok(mut comp) = rt.companion.lock() {
            *comp = CompanionState::Idle;
        }
        rt.session_running.store(false, Ordering::Release);
        emit_snapshot(&app);
        return Err(format!("failed to spawn session thread: {err}"));
    }
    Ok(())
}

fn finish_with_error(app: &AppHandle, rt: &RuntimeContext, message: &str) {
    let st = app.state::<DesktopState>();
    let safe = st.redactor.scrub_for_storage(message);
    if let Ok(mut g) = st.inner.lock() {
        g.status_label = "Error".to_owned();
        g.status_tone = "error".to_owned();
    }
    if let Ok(mut ans) = rt.answer.lock() {
        *ans = Some((safe.clone(), true));
    }
    if let Ok(mut comp) = rt.companion.lock() {
        *comp = CompanionState::Error;
    }
    st.log_event("WARN", "session_failed", &safe);
}

/// Applies non-secret snapshot fields from `RuntimeContext` into `AppStateSnapshot`
/// helper (used only by tests that inspect `DesktopState`).
#[allow(dead_code)]
pub(crate) fn _keep_snapshot_type(_: &AppStateSnapshot) {}

#[cfg(test)]
mod tests {
    use super::*;
    use helldive_privacy::{PrivacyRedactor, consent::record_consent};
    use helldive_win_backend::FakeHookBackend;

    #[test]
    fn consent_recipients_and_disk_sync_enforce_gateway_and_cloud_rules() {
        let store = MemoryConsentStore::new();
        assert_eq!(
            consent_recipients("openai", "gpt-6-luna").unwrap(),
            vec!["openai"]
        );
        assert_eq!(
            consent_recipients("openrouter", "anthropic/claude-haiku-5.5").unwrap(),
            vec!["openrouter", "anthropic"]
        );

        let settings = json!({
            "provider": "openrouter",
            "model": "anthropic/claude-haiku-5.5",
            "ollamaUrl": "http://127.0.0.1:11434",
        });
        sync_consent_setting(&store, &settings, true, 1_798_620_000).unwrap();
        let records = list_consent_records(&store).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].recipients, vec!["anthropic", "openrouter"]);

        // Switching to a different upstream vendor under OpenRouter must deny!
        let d = check_consent(
            &store,
            "openrouter",
            OPENROUTER_DEFAULT_BASE_URL,
            "openai/gpt-6-luna",
            &OllamaLocality::Unknown,
            &["openrouter", "openai"],
        );
        assert!(matches!(
            d,
            ConsentDecision::NotConsented {
                reason: ConsentDenyReason::NewRecipient
            }
        ));

        // Revoking removes the record cleanly.
        sync_consent_setting(&store, &settings, false, 1_798_620_010).unwrap();
        assert!(list_consent_records(&store).unwrap().is_empty());

        // Loopback Ollama `:cloud` model refuses loopback consent.
        let cloud_ollama = json!({
            "provider": "ollama",
            "model": "qwen3-vl:cloud",
            "ollamaUrl": "http://127.0.0.1:11434",
        });
        assert!(sync_consent_setting(&store, &cloud_ollama, true, 1_798_620_020).is_err());

        // Direct provider check succeeds after explicit record.
        record_consent(
            &store,
            "openai",
            OPENAI_DEFAULT_BASE_URL,
            &["openai"],
            1_798_620_030,
        )
        .unwrap();
        assert!(
            check_consent(
                &store,
                "openai",
                OPENAI_DEFAULT_BASE_URL,
                "gpt-6-luna",
                &OllamaLocality::Unknown,
                &["openai"]
            )
            .is_allowed()
        );
    }

    #[test]
    fn maps_sqlite_history_records_and_formats_utc_dates() {
        let (t, full) = format_utc_date_time(1_798_620_000_000);
        assert!(t.ends_with(" UTC"));
        assert!(full.starts_with("2026-12-30 "));

        let records = vec![
            TaskRecord {
                id: 7,
                origin: TaskOrigin::User,
                status: TaskStatus::Done,
                summary: "Run safe demo".to_owned(),
                target_app: None,
                notes: vec![],
                created_ms: 1_798_620_000_000,
                updated_ms: 1_798_620_001_500,
            },
            TaskRecord {
                id: 6,
                origin: TaskOrigin::Model,
                status: TaskStatus::Stopped,
                summary: "[REDACTED_SECRET] attempt".to_owned(),
                target_app: Some("notepad.exe".to_owned()),
                notes: vec![],
                created_ms: 1_798_500_000_000,
                updated_ms: 1_798_500_000_400,
            },
        ];
        let mut meta = HashMap::new();
        meta.insert(
            7,
            RunMeta {
                mode: "dry-run".to_owned(),
                duration_ms: 1_500,
                steps_count: 3,
                summary: "Demo complete".to_owned(),
                failed: false,
            },
        );
        let mapped = map_history_records(&records, &meta, 1_798_620_010_000);
        assert_eq!(mapped.len(), 2);
        assert_eq!(mapped[0]["id"], "t_7");
        assert_eq!(mapped[0]["mode"], "dry-run");
        assert_eq!(mapped[0]["status"], "done");
        assert_eq!(mapped[0]["dayGroup"], "Today");
        assert_eq!(mapped[0]["stepsCount"], 3);
        assert_eq!(mapped[0]["durationLabel"], "1.5 s");
        assert_eq!(mapped[1]["status"], "stopped");
        assert_eq!(mapped[1]["origin"], "model");
        assert_eq!(mapped[1]["titleIsRedacted"], true);
    }

    #[test]
    fn confirm_handler_approves_denies_and_cancels_all() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let handler = Arc::new(TauriConfirmHandler::new());
            let req = ConfirmRequest {
                cmd_id: 42,
                source: "press enter".to_owned(),
                rule_id: "send_action".to_owned(),
                message: "Sends a message.".to_owned(),
                countdown_s: 5,
            };

            let h1 = Arc::clone(&handler);
            let r1 = req.clone();
            let j1 = tokio::spawn(async move { h1.confirm(&r1).await });
            tokio::task::yield_now().await;
            assert_eq!(handler.active_prompt().unwrap()["riskTag"], "send");
            assert!(handler.reply("c_42", true));
            assert!(j1.await.unwrap());
            assert!(handler.active_prompt().is_none());

            let h2 = Arc::clone(&handler);
            let r2 = req.clone();
            let j2 = tokio::spawn(async move { h2.confirm(&r2).await });
            tokio::task::yield_now().await;
            handler.cancel_all();
            assert!(!j2.await.unwrap());
            assert!(handler.active_prompt().is_none());
            assert!(!handler.reply("c_42", true));
        });
    }

    #[test]
    fn demo_session_runs_async_and_persists_to_sqlite_and_validates_jpeg() {
        assert!(is_jpeg_bytes(&[0xFF, 0xD8, 0xFF, 0xE0]));
        assert!(!is_jpeg_bytes(b"BM\x00\x00"));
        assert_eq!(risk_tag_for("payment_confirm"), "payment");
        assert_eq!(risk_tag_for("delete_file"), "delete");
        assert_eq!(risk_tag_for("credentials_touch"), "credentials");

        let redactor = SharedRedactor::new(PrivacyRedactor::new());
        let rt_ctx = RuntimeContext::for_test(redactor.clone());
        let mut store = SharedTaskStore(Arc::clone(&rt_ctx.task_store));

        let tokio_rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let report = tokio_rt.block_on(async {
            let provider = FakeProvider::demo();
            let decider = LocalDecider::new();
            let capture = FakeCaptureBackend::default();
            let media = CaptureMediaSource(&capture);
            let ax = FakeAxBackend::default();
            let input = FakeInputBackend::default();
            let hooks = FakeHookBackend::default();
            let mut deps = AsyncPlannerDeps {
                provider: &provider,
                decider: &decider,
                media: &media,
                ax: &ax,
                input: &input,
                hooks: &hooks,
                confirm: rt_ctx.confirm_handler.as_ref(),
                overlay: None,
                speculative: None,
                store: Some(&mut store),
                redactor: Some(&redactor),
                app_notes: None,
                memory: None,
                history: None,
                logger: None,
            };
            let cfg = PlannerConfig {
                mode: Mode::DryRun,
                max_turns: 2,
                ..PlannerConfig::default()
            };
            run_session_async(&cfg, "run demo check", TaskOrigin::User, false, &mut deps).await
        });

        assert!(matches!(report.stop_reason, StopReason::Done { .. }));
        let hist = rt_ctx.history_json(now_ms());
        assert_eq!(hist.len(), 1);
        assert_eq!(hist[0]["title"], "run demo check");
        assert_eq!(hist[0]["status"], "done");
    }

    #[test]
    fn runtime_memory_history_and_app_notes_wire_into_session() {
        let redactor = SharedRedactor::new(PrivacyRedactor::new());
        let rt_ctx = RuntimeContext::for_test(redactor.clone());
        let mut store = SharedTaskStore(Arc::clone(&rt_ctx.task_store));
        let mut notes = AppNotes::default();
        notes
            .add("notepad.exe", "Prefer Ctrl+S to save.")
            .expect("valid note");
        let mut mem = rt_ctx.memory.lock().unwrap().clone();
        let mut hist = rt_ctx.history.lock().unwrap().clone();

        let tokio_rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let report = tokio_rt.block_on(async {
            let provider = FakeProvider::demo();
            let decider = LocalDecider::new();
            let capture = FakeCaptureBackend::default();
            let media = CaptureMediaSource(&capture);
            let ax = FakeAxBackend::default();
            let input = FakeInputBackend::default();
            let hooks = FakeHookBackend::default();
            let mut deps = AsyncPlannerDeps {
                provider: &provider,
                decider: &decider,
                media: &media,
                ax: &ax,
                input: &input,
                hooks: &hooks,
                confirm: rt_ctx.confirm_handler.as_ref(),
                overlay: None,
                speculative: None,
                store: Some(&mut store),
                redactor: Some(&redactor),
                app_notes: Some(&notes),
                memory: Some(&mut mem),
                history: Some(&mut hist),
                logger: None,
            };
            let cfg = PlannerConfig {
                mode: Mode::DryRun,
                frontmost_exe: Some("notepad.exe".to_owned()),
                max_turns: 2,
                ..PlannerConfig::default()
            };
            run_session_async(&cfg, "save my draft", TaskOrigin::User, false, &mut deps).await
        });

        assert!(matches!(report.stop_reason, StopReason::Done { .. }));
        assert!(mem.as_str().contains("save my draft"));
        assert_eq!(hist.active(now_ms()).len(), 1);
    }
}
