//! Live PTT voice capture, VAD/watchdog, live `micLevel` updates,
//! early STT pre-transcription, consent-gated `SttFallbackChain`, and opt-in
//! offline Windows SAPI 5 spoken replies.
//!
//! Security & privacy invariants:
//! - `#![forbid(unsafe_code)]` — zero raw Win32/pointer code lives here.
//! - The microphone is opened **only** while PTT is held and closed immediately
//!   on release, stop, or hook failure.
//! - Cloud STT keys are read from `CredentialStore` **only after** verifying
//!   both `consentAccepted` and `helldive_privacy::consent::check_consent`.
//! - Offline TTS (`SapiTtsBackend`) is off by default and purged immediately on
//!   PTT press, `Esc×2`, or hook failure.

#![forbid(unsafe_code)]

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use helldive_audio::{
    AudioInput, CpalAudioInput, DEEPSEEK_ASR_URL, DeepSeekAsrBackend, EarlySttMode,
    EarlySttSession, EnergyVad, GEMINI_AUDIO_BASE_URL, GeminiSttBackend, MicHealth,
    OPENAI_AUDIO_BASE_URL, OpenAiCompatSttBackend, SapiTtsBackend, SilentMicWatchdog, SttBackend,
    SttFallbackChain, SttResult, TtsBackend, VadConfig, VadEvent, WhisperLocalSttBackend,
    clean_transcript, compute_rms_pcm16, is_filler_only, is_stop_command, normalize_stt_language,
    should_run_early_stt,
};
use helldive_privacy::consent::{ConsentStore, OllamaLocality, check_consent};
use helldive_privacy::{CredentialStore, SharedRedactor};
use serde_json::Value;
use tauri::{AppHandle, Manager};

use crate::commands::{DesktopState, emit_snapshot};
use crate::runtime::spawn_task_session;

/// Default loopback endpoint for `whisper-local` (literal IP only).
const DEFAULT_WHISPER_LOCAL_URL: &str = "http://127.0.0.1:8178";

/// Hard cap on buffered PTT audio samples (~30 s at 48 kHz mono).
const MAX_PTT_SAMPLES: usize = 48_000 * 30;

/// Minimum interval between `micLevel` snapshot broadcasts.
const MIC_LEVEL_EMIT_INTERVAL: Duration = Duration::from_millis(60);

struct ActiveCapture {
    stop_flag: Arc<AtomicBool>,
    samples: Arc<Mutex<Vec<i16>>>,
    sample_rate_hz: u32,
    early_cached: Arc<Mutex<Option<(usize, SttResult)>>>,
}

/// Coordinates live PTT microphone capture, STT transcription, and opt-in TTS.
pub struct VoicePipeline {
    mic_level_bits: AtomicU32,
    active: Mutex<Option<ActiveCapture>>,
    tts: Mutex<Option<Arc<dyn TtsBackend>>>,
}

impl Default for VoicePipeline {
    fn default() -> Self {
        Self::new()
    }
}

impl VoicePipeline {
    #[must_use]
    pub fn new() -> Self {
        Self {
            mic_level_bits: AtomicU32::new(0.0f32.to_bits()),
            active: Mutex::new(None),
            tts: Mutex::new(None),
        }
    }

    /// Returns the latest normalized microphone RMS level (`0.0..=1.0`).
    #[must_use]
    pub fn mic_level(&self) -> f32 {
        f32::from_bits(self.mic_level_bits.load(Ordering::Acquire)).clamp(0.0, 1.0)
    }

    fn set_mic_level(&self, level: f32) {
        let clamped = if level.is_finite() {
            level.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.mic_level_bits
            .store(clamped.to_bits(), Ordering::Release);
    }

    /// Stops any active microphone capture and purges any queued TTS output.
    pub fn stop_all(&self) {
        if let Ok(mut slot) = self.active.lock()
            && let Some(cap) = slot.take()
        {
            cap.stop_flag.store(true, Ordering::Release);
        }
        self.set_mic_level(0.0);
        self.stop_tts();
    }

    /// Immediately stops active SAPI 5 speech synthesis.
    pub fn stop_tts(&self) {
        let tts = self.tts.lock().ok().and_then(|g| g.clone());
        if let Some(backend) = tts {
            let fut = backend.stop();
            // SAPI stop sends synchronously over an mpsc channel; poll once directly.
            let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
            let mut pinned = std::pin::pin!(fut);
            let _ = pinned.as_mut().poll(&mut cx);
        }
    }

    /// Speaks a short completion summary when `speakReplies == true` and
    /// `ttsBackend == "windows-offline"`. Fails gracefully if no voice exists.
    pub fn speak_reply_if_enabled(&self, settings: &Value, text: &str) {
        let enabled = settings
            .get("speakReplies")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let backend_id = settings
            .get("ttsBackend")
            .and_then(Value::as_str)
            .unwrap_or("windows-offline");
        if !enabled || backend_id != "windows-offline" {
            return;
        }
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return;
        }
        let tts = {
            let Ok(mut slot) = self.tts.lock() else {
                return;
            };
            if slot.is_none() {
                match SapiTtsBackend::new() {
                    Ok(b) => *slot = Some(Arc::new(b)),
                    Err(_) => return,
                }
            }
            slot.clone()
        };
        if let Some(backend) = tts {
            let fut = backend.speak(trimmed);
            let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
            let mut pinned = std::pin::pin!(fut);
            let _ = pinned.as_mut().poll(&mut cx);
        }
    }

    /// Starts live WASAPI microphone capture on `HookEvent::PttPressed`.
    pub fn on_ptt_press(&self, app: &AppHandle) {
        self.stop_tts();
        let state = app.state::<DesktopState>();
        let settings = match state.inner.lock() {
            Ok(g) => g.settings.clone(),
            Err(_) => return,
        };
        let stt_mode = settings
            .get("sttMode")
            .and_then(Value::as_str)
            .unwrap_or("off")
            .to_owned();
        if stt_mode == "off" {
            state.log_event(
                "INFO",
                "ptt_ignored_stt_off",
                "Voice input is off in Settings",
            );
            return;
        }

        // Prevent duplicate capture threads if OS autorepeats PTT down.
        if self.active.lock().is_ok_and(|g| g.is_some()) {
            return;
        }

        let input = match CpalAudioInput::open_default() {
            Ok(i) => i,
            Err(err) => {
                state.log_event("WARN", "mic_open_failed", &err.to_string());
                return;
            }
        };
        let sample_rate_hz = input.sample_rate_hz();
        let stop_flag = Arc::new(AtomicBool::new(false));
        let samples = Arc::new(Mutex::new(Vec::<i16>::new()));
        let early_cached = Arc::new(Mutex::new(None));
        if let Ok(mut slot) = self.active.lock() {
            *slot = Some(ActiveCapture {
                stop_flag: Arc::clone(&stop_flag),
                samples: Arc::clone(&samples),
                sample_rate_hz,
                early_cached: Arc::clone(&early_cached),
            });
        }

        let stop_worker = Arc::clone(&stop_flag);
        let samples_worker = Arc::clone(&samples);
        let early_cached_worker = Arc::clone(&early_cached);
        let app_worker = app.clone();
        let early_mode = EarlySttMode::parse(
            settings
                .get("sttEarly")
                .and_then(Value::as_str)
                .unwrap_or("auto"),
        );
        let lang_hint = settings
            .get("sttLanguage")
            .and_then(Value::as_str)
            .and_then(normalize_stt_language);
        let early_stt_settings = settings.clone();
        let _ = thread::Builder::new()
            .name("helldive-ptt-capture".to_owned())
            .spawn(move || {
                let mut vad = EnergyVad::new(VadConfig::default());
                let mut watchdog = SilentMicWatchdog::default();
                let mut warned_silent = false;
                let mut last_emit = Instant::now();
                let mut early = EarlySttSession::new(early_mode);

                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_io()
                    .enable_time()
                    .build();
                let Ok(rt) = rt else {
                    return;
                };

                rt.block_on(async move {
                    while !stop_worker.load(Ordering::Acquire) {
                        match input.read_frame().await {
                            Ok(Some(frame)) if !frame.is_empty() => {
                                let rms = compute_rms_pcm16(&frame);
                                let frame_ms = ((frame.len() as u64) * 1000)
                                    / u64::from(sample_rate_hz.max(1));
                                let health = watchdog.observe(&frame, frame_ms.max(1));
                                let vad_ev = vad.process_frame(&frame);
                                if let Ok(mut buf) = samples_worker.lock() {
                                    let room = MAX_PTT_SAMPLES.saturating_sub(buf.len());
                                    if room > 0 {
                                        let take = room.min(frame.len());
                                        buf.extend_from_slice(&frame[..take]);
                                    }
                                }
                                if matches!(vad_ev, VadEvent::SpeechEnd { was_cough: false })
                                    && should_run_early_stt(
                                        early_mode,
                                        early_stt_settings.get("sttMode").and_then(Value::as_str)
                                            == Some("whisper-local"),
                                    )
                                {
                                    let snapshot = samples_worker
                                        .lock()
                                        .map(|g| g.clone())
                                        .unwrap_or_default();
                                    let st = app_worker.state::<DesktopState>();
                                    let (chain_opt, is_local) = build_stt_chain(
                                        &early_stt_settings,
                                        st.runtime.consent_store.as_ref(),
                                        st.credentials.as_ref(),
                                        &st.redactor,
                                    );
                                    if let Some(chain) = chain_opt
                                        && early
                                            .maybe_pretranscribe(
                                                &chain,
                                                is_local,
                                                &snapshot,
                                                sample_rate_hz,
                                                lang_hint.as_deref(),
                                            )
                                            .await
                                            .unwrap_or(false)
                                        && let Some(cached) = early.cached().cloned()
                                        && let Ok(mut slot) = early_cached_worker.lock()
                                    {
                                        *slot = Some((snapshot.len(), cached));
                                    }
                                }
                                let st = app_worker.state::<DesktopState>();
                                st.voice.set_mic_level((rms * 4.5).clamp(0.0, 1.0));
                                if !warned_silent && health == MicHealth::LikelyMutedOrDisconnected
                                {
                                    warned_silent = true;
                                    st.log_event(
                                        "WARN",
                                        "mic_silent",
                                        "Microphone is emitting silence (muted or unplugged?)",
                                    );
                                }
                                if last_emit.elapsed() >= MIC_LEVEL_EMIT_INTERVAL {
                                    last_emit = Instant::now();
                                    emit_snapshot(&app_worker);
                                }
                            }
                            Ok(_) => tokio::time::sleep(Duration::from_millis(12)).await,
                            Err(err) => {
                                let st = app_worker.state::<DesktopState>();
                                st.log_event("WARN", "mic_read_failed", &err.to_string());
                                break;
                            }
                        }
                    }
                    let st = app_worker.state::<DesktopState>();
                    st.voice.set_mic_level(0.0);
                });
            });
    }

    /// Stops capture on `HookEvent::PttReleased`, transcribes through the
    /// configured consent-gated `SttFallbackChain`, and dispatches the task.
    pub fn on_ptt_release(&self, app: &AppHandle) {
        let cap = match self.active.lock() {
            Ok(mut slot) => slot.take(),
            Err(_) => return,
        };
        let Some(cap) = cap else {
            return;
        };
        cap.stop_flag.store(true, Ordering::Release);
        self.set_mic_level(0.0);

        let pcm16 = cap.samples.lock().map(|g| g.clone()).unwrap_or_default();
        if pcm16.is_empty() {
            emit_snapshot(app);
            return;
        }

        let app_tx = app.clone();
        let sample_rate_hz = cap.sample_rate_hz;
        let cached_early = cap.early_cached.lock().ok().and_then(|mut g| g.take());
        let _ = thread::Builder::new()
            .name("helldive-stt-dispatch".to_owned())
            .spawn(move || {
                let (settings, mode, consent_store, credentials, redactor) = {
                    let st = app_tx.state::<DesktopState>();
                    let Ok(guard) = st.inner.lock() else {
                        return;
                    };
                    (
                        guard.settings.clone(),
                        guard.mode.clone(),
                        Arc::clone(&st.runtime.consent_store),
                        Arc::clone(&st.credentials),
                        st.redactor.clone(),
                    )
                };
                if let Some((cached_len, cached_res)) = cached_early
                    && cached_len == pcm16.len()
                {
                    dispatch_transcript(&app_tx, &cached_res.text, mode);
                    return;
                }
                let (chain, _is_local) = build_stt_chain(
                    &settings,
                    consent_store.as_ref(),
                    credentials.as_ref(),
                    &redactor,
                );
                let Some(chain) = chain else {
                    let st = app_tx.state::<DesktopState>();
                    st.log_event(
                        "WARN",
                        "stt_unavailable",
                        "No consented/configured STT backend available for voice input",
                    );
                    emit_snapshot(&app_tx);
                    return;
                };
                let lang = settings
                    .get("sttLanguage")
                    .and_then(Value::as_str)
                    .and_then(normalize_stt_language);

                let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_io()
                    .enable_time()
                    .build()
                else {
                    return;
                };
                let result = rt.block_on(async move {
                    chain
                        .transcribe(&pcm16, sample_rate_hz, lang.as_deref())
                        .await
                });
                match result {
                    Ok(res) => dispatch_transcript(&app_tx, &res.text, mode),
                    Err(err) => {
                        let st = app_tx.state::<DesktopState>();
                        let safe = st.redactor.scrub_for_storage(&err.to_string());
                        st.log_event("WARN", "stt_failed", &safe);
                        emit_snapshot(&app_tx);
                    }
                }
            });
    }
}

fn dispatch_transcript(app_tx: &AppHandle, raw_text: &str, mode: String) {
    let (cleaned, _code) = clean_transcript(raw_text);
    if cleaned.is_empty() || is_filler_only(&cleaned) {
        emit_snapshot(app_tx);
        return;
    }
    let st = app_tx.state::<DesktopState>();
    if is_stop_command(&cleaned) {
        st.log_event("INFO", "voice_stop_command", "Stopped active task");
        st.runtime.cancel_active();
        emit_snapshot(app_tx);
        return;
    }
    if let Err(err) = spawn_task_session(app_tx.clone(), cleaned, mode) {
        st.log_event("WARN", "voice_submit_failed", &err);
    }
    emit_snapshot(app_tx);
}

/// Builds an ordered, consent-gated [`SttFallbackChain`] from live settings.
/// Never reads cloud API keys unless both `consentAccepted` and `check_consent`
/// allow the target endpoint.
fn build_stt_chain(
    settings: &Value,
    consent_store: &dyn ConsentStore,
    credentials: &dyn CredentialStore,
    redactor: &SharedRedactor,
) -> (Option<SttFallbackChain>, bool) {
    let stt_mode = settings
        .get("sttMode")
        .and_then(Value::as_str)
        .unwrap_or("off");
    match stt_mode {
        "whisper-local" => match WhisperLocalSttBackend::new(DEFAULT_WHISPER_LOCAL_URL) {
            Ok(b) => (Some(SttFallbackChain::new(vec![Arc::new(b)])), true),
            Err(_) => (None, true),
        },
        "cloud" => {
            let ui_consent = settings
                .get("consentAccepted")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if !ui_consent {
                return (None, false);
            }
            let mut backends: Vec<Arc<dyn SttBackend>> = Vec::new();
            let candidates = [
                ("openai", OPENAI_AUDIO_BASE_URL, "gpt-4o-mini-transcribe"),
                ("deepseek", DEEPSEEK_ASR_URL, "asr"),
                ("gemini", GEMINI_AUDIO_BASE_URL, "gemini-2.5-flash"),
            ];
            for (provider, url, model) in candidates {
                let allowed = check_consent(
                    consent_store,
                    provider,
                    url,
                    model,
                    &OllamaLocality::Local,
                    &[provider],
                )
                .is_allowed();
                if !allowed {
                    continue;
                }
                let Ok(Some(secret)) = credentials.read(provider, redactor) else {
                    continue;
                };
                let key = secret.expose_secret();
                match provider {
                    "openai" => {
                        if let Ok(b) = OpenAiCompatSttBackend::openai("gpt-4o-mini-transcribe", key)
                        {
                            backends.push(Arc::new(b));
                        }
                    }
                    "deepseek" => {
                        if let Ok(b) = DeepSeekAsrBackend::new(key) {
                            backends.push(Arc::new(b));
                        }
                    }
                    "gemini" => {
                        if let Ok(b) = GeminiSttBackend::new("gemini-2.5-flash", key) {
                            backends.push(Arc::new(b));
                        }
                    }
                    _ => {}
                }
            }
            if backends.is_empty() {
                (None, false)
            } else {
                (Some(SttFallbackChain::new(backends)), false)
            }
        }
        // "on-device" requires optional `onnx` or `whisper` runtime features.
        _ => (None, true),
    }
}
