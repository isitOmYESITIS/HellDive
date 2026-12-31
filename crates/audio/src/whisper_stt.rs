//! Local `whisper.cpp` STT backend (`whisper-rs`, feature `whisper`).
//!
//! Build prerequisite: compiling `--features whisper` requires **LLVM
//! (`libclang.dll`)** and **CMake** installed on the build host. Core workspace
//! builds keep this feature off by default.

use std::fs;
use std::path::Path;

use helldive_protocol::traits::BoxFuture;
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

use crate::cleanup::normalize_stt_language;
use crate::fakes::{AudioError, SttBackend, SttResult};
use crate::resample::resample_pcm16;

/// Target sample rate required by `whisper.cpp`.
const WHISPER_SAMPLE_RATE_HZ: u32 = 16_000;

/// Local Whisper model runner implementing [`SttBackend`].
pub struct WhisperSttBackend {
    id: String,
    ctx: WhisperContext,
}

impl WhisperSttBackend {
    /// Loads a local GGML/GGUF Whisper model file after verifying it is a
    /// non-empty regular file.
    pub fn load(id: impl Into<String>, model_path: &Path) -> Result<Self, AudioError> {
        let meta = fs::symlink_metadata(model_path).map_err(|e| AudioError {
            code: "whisper_model_missing".to_owned(),
            message: format!("failed to stat Whisper model: {e}"),
        })?;
        if !meta.file_type().is_file() || meta.len() == 0 {
            return Err(AudioError {
                code: "whisper_model_invalid".to_owned(),
                message: "Whisper model path must be a non-empty regular file".to_owned(),
            });
        }
        let path_str = model_path.to_str().ok_or_else(|| AudioError {
            code: "whisper_path_utf8".to_owned(),
            message: "Whisper model path must be valid UTF-8".to_owned(),
        })?;
        let ctx = WhisperContext::new_with_params(path_str, WhisperContextParameters::default())
            .map_err(|e| AudioError {
                code: "whisper_load_failed".to_owned(),
                message: e.to_string(),
            })?;
        Ok(Self { id: id.into(), ctx })
    }
}

impl SttBackend for WhisperSttBackend {
    fn id(&self) -> &str {
        &self.id
    }

    fn transcribe<'a>(
        &'a self,
        pcm16: &'a [i16],
        sample_rate_hz: u32,
        language_hint: Option<&'a str>,
    ) -> BoxFuture<'a, Result<SttResult, AudioError>> {
        let res = (|| -> Result<SttResult, AudioError> {
            let pcm_16k = resample_pcm16(pcm16, sample_rate_hz, WHISPER_SAMPLE_RATE_HZ);
            let samples: Vec<f32> = pcm_16k
                .into_iter()
                .map(|s| f32::from(s) / 32_768.0)
                .collect();
            let mut state = self.ctx.create_state().map_err(|e| AudioError {
                code: "whisper_state_failed".to_owned(),
                message: e.to_string(),
            })?;
            let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
            let norm_lang = language_hint.and_then(normalize_stt_language);
            if let Some(ref lang) = norm_lang {
                params.set_language(Some(lang.as_str()));
            }
            params.set_print_progress(false);
            params.set_print_realtime(false);
            params.set_print_special(false);
            params.set_print_timestamps(false);
            state.full(params, &samples).map_err(|e| AudioError {
                code: "whisper_infer_failed".to_owned(),
                message: e.to_string(),
            })?;
            let n = state.full_n_segments();
            let mut text = String::new();
            for i in 0..n {
                if let Some(seg) = state.get_segment(i)
                    && let Ok(chunk) = seg.to_str_lossy()
                {
                    text.push_str(&chunk);
                }
            }
            Ok(SttResult {
                text: text.trim().to_owned(),
                language: norm_lang,
                backend_id: self.id.clone(),
            })
        })();
        Box::pin(async move { res })
    }
}
