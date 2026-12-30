//! Pure-Rust audio pipeline utilities for HellDive (resampling, energy VAD,
//! transcript cleanup, language normalization, and offline audio/STT fakes).
//!
//! Hardware capture/playback drivers (`cpal`) and local inference runtimes
//! (`ort` / Whisper) plug into the dyn-compatible traits in [`fakes`].

#![forbid(unsafe_op_in_unsafe_fn)]
#![deny(unsafe_code)]

pub mod cleanup;
pub mod fakes;
pub mod resample;
pub mod vad;

pub use cleanup::{
    VoiceFileExitCode, clean_transcript, is_filler_only, is_stop_command, normalize_stt_language,
    strip_non_speech_tags,
};
pub use fakes::{
    AudioError, AudioInput, AudioOutput, FakeAudioInput, FakeAudioOutput, FakeSttBackend,
    SttBackend, SttFallbackChain, SttResult,
};
pub use resample::{le_bytes_to_pcm16, pcm16_to_le_bytes, resample_pcm16};
pub use vad::{EnergyVad, VadConfig, VadEvent, compute_rms_pcm16};
