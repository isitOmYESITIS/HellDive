//! Pure-Rust audio pipeline utilities for HellDive (resampling, energy VAD,
//! transcript cleanup, language normalization, and offline audio/STT fakes).
//!
//! Hardware capture/playback drivers (`cpal`) and local inference runtimes
//! (`ort` / Whisper) plug into the dyn-compatible traits in [`fakes`].

#![forbid(unsafe_op_in_unsafe_fn)]
#![deny(unsafe_code)]

pub mod cleanup;
#[cfg(feature = "cloud-stt")]
pub mod cloud_stt;
pub mod early_stt;
pub mod fakes;
pub mod models;
#[cfg(feature = "onnx")]
pub mod onnx_stt;
pub mod resample;
pub mod tts;
pub mod vad;
#[cfg(feature = "wasapi")]
pub mod wasapi;
pub mod watchdog;
pub mod whisper_local;
#[cfg(feature = "whisper")]
pub mod whisper_stt;
#[cfg(all(windows, feature = "win-tts"))]
pub mod windows_tts;

pub use cleanup::{
    VoiceFileExitCode, clean_transcript, is_filler_only, is_stop_command, normalize_stt_language,
    strip_non_speech_tags,
};
#[cfg(feature = "cloud-stt")]
pub use cloud_stt::{
    DEEPSEEK_ASR_URL, DeepSeekAsrBackend, GEMINI_AUDIO_BASE_URL, GROQ_AUDIO_BASE_URL,
    GeminiSttBackend, OPENAI_AUDIO_BASE_URL, OpenAiCompatSttBackend, WhisperLocalSttBackend,
};
pub use early_stt::{EarlySttMode, EarlySttSession, should_run_early_stt};
pub use fakes::{
    AudioError, AudioInput, AudioOutput, FakeAudioInput, FakeAudioOutput, FakeSttBackend,
    SttBackend, SttFallbackChain, SttResult,
};
#[cfg(feature = "cloud-stt")]
pub use models::download_and_verify_speech_model;
pub use models::{
    SPEECH_MODEL_CATALOG, SpeechModelEntry, SpeechModelFileSpec, SpeechModelSpec,
    default_models_dir, find_speech_model, list_local_speech_models, remove_local_speech_model,
    sha256_hex, verify_file_sha256,
};
#[cfg(feature = "onnx")]
pub use onnx_stt::{OrtSttBackend, decode_ctc_greedy, load_tokens_file};
pub use resample::{le_bytes_to_pcm16, pcm16_to_le_bytes, resample_pcm16};
pub use tts::{FakeTtsBackend, TtsBackend, UnavailableTtsBackend};
pub use vad::{EnergyVad, VadConfig, VadEvent, compute_rms_pcm16};
#[cfg(feature = "wasapi")]
pub use wasapi::{CpalAudioInput, CpalAudioOutput};
pub use watchdog::{MicHealth, SilentMicWatchdog};
pub use whisper_local::{encode_wav_pcm16, validate_whisper_local_url};
#[cfg(feature = "whisper")]
pub use whisper_stt::WhisperSttBackend;
#[cfg(all(windows, feature = "win-tts"))]
pub use windows_tts::SapiTtsBackend;
