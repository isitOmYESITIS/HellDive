//! Local ONNX Runtime STT backend (`ort` with `load-dynamic`, feature `onnx`).
//!
//! Safety guarantees:
//! - Uses `load-dynamic` so building HellDive never downloads binaries or
//!   requires CMake/LLVM at compile time.
//! - Validates model and vocabulary files are regular local files before load.
//! - Never fabricates transcripts when `onnxruntime.dll` or model weights are
//!   missing.

use std::fs;
use std::path::Path;
use std::sync::Mutex;

use helldive_protocol::traits::BoxFuture;
use ort::session::Session;
use ort::value::TensorRef;

use crate::cleanup::normalize_stt_language;
use crate::fakes::{AudioError, SttBackend, SttResult};
use crate::resample::resample_pcm16;

/// Target sample rate expected by Parakeet / Canary / Whisper ONNX encoders.
const ONNX_TARGET_RATE_HZ: u32 = 16_000;

/// Loads a line-delimited token vocabulary (`id` per line index).
pub fn load_tokens_file(path: &Path) -> Result<Vec<String>, AudioError> {
    let meta = fs::symlink_metadata(path).map_err(|e| AudioError {
        code: "tokens_missing".to_owned(),
        message: format!("failed to stat tokens file: {e}"),
    })?;
    if !meta.file_type().is_file() {
        return Err(AudioError {
            code: "tokens_not_regular_file".to_owned(),
            message: "tokens path must be a regular file".to_owned(),
        });
    }
    let raw = fs::read_to_string(path).map_err(|e| AudioError {
        code: "tokens_read_failed".to_owned(),
        message: format!("failed to read tokens file: {e}"),
    })?;
    Ok(raw
        .lines()
        .map(|line| {
            // Supports both raw token-per-line and `token id` tables.
            line.split_whitespace().next().unwrap_or("").to_owned()
        })
        .collect())
}

/// Decodes frame-major CTC logits (`[num_frames, vocab_size]`) greedily,
/// collapsing consecutive duplicate token IDs and skipping `blank_id`.
#[must_use]
pub fn decode_ctc_greedy(
    logits: &[f32],
    num_frames: usize,
    vocab_size: usize,
    vocab: &[String],
    blank_id: usize,
) -> String {
    if num_frames == 0 || vocab_size == 0 || logits.len() < num_frames * vocab_size {
        return String::new();
    }
    let mut prev: Option<usize> = None;
    let mut out = String::new();
    for t in 0..num_frames {
        let row = &logits[t * vocab_size..(t + 1) * vocab_size];
        let mut best_id = 0usize;
        let mut best_val = f32::NEG_INFINITY;
        for (idx, &v) in row.iter().enumerate() {
            if v.is_finite() && v > best_val {
                best_val = v;
                best_id = idx;
            }
        }
        if best_id != blank_id
            && prev != Some(best_id)
            && let Some(tok) = vocab.get(best_id)
        {
            out.push_str(&tok.replace('▁', " "));
        }
        prev = Some(best_id);
    }
    out.trim().to_owned()
}

/// Runtime-loaded ONNX Runtime CTC STT backend implementing [`SttBackend`].
pub struct OrtSttBackend {
    id: String,
    session: Mutex<Session>,
    vocab: Vec<String>,
    blank_id: usize,
    input_name: String,
}

impl OrtSttBackend {
    /// Loads a local `.onnx` model file and its vocabulary table using the
    /// user's installed `onnxruntime.dll`.
    pub fn load(
        id: impl Into<String>,
        model_path: &Path,
        tokens_path: &Path,
        blank_id: usize,
        input_name: impl Into<String>,
    ) -> Result<Self, AudioError> {
        let meta = fs::symlink_metadata(model_path).map_err(|e| AudioError {
            code: "onnx_model_missing".to_owned(),
            message: format!("failed to stat ONNX model: {e}"),
        })?;
        if !meta.file_type().is_file() || meta.len() == 0 {
            return Err(AudioError {
                code: "onnx_model_invalid".to_owned(),
                message: "ONNX model path must be a non-empty regular file".to_owned(),
            });
        }
        let vocab = load_tokens_file(tokens_path)?;
        let env = ort::environment::init()
            .with_name("helldive")
            .with_telemetry(false)
            .build()
            .map_err(|e| AudioError {
                code: "onnx_env_failed".to_owned(),
                message: e.to_string(),
            })?;
        let session = Session::builder(&env)
            .map_err(|e| AudioError {
                code: "onnx_builder_failed".to_owned(),
                message: e.to_string(),
            })?
            .commit_from_file(model_path)
            .map_err(|e| AudioError {
                code: "onnx_load_failed".to_owned(),
                message: e.to_string(),
            })?;
        Ok(Self {
            id: id.into(),
            session: Mutex::new(session),
            vocab,
            blank_id,
            input_name: input_name.into(),
        })
    }
}

impl SttBackend for OrtSttBackend {
    fn id(&self) -> &str {
        &self.id
    }

    fn transcribe<'a>(
        &'a self,
        pcm16: &'a [i16],
        sample_rate_hz: u32,
        language_hint: Option<&'a str>,
    ) -> BoxFuture<'a, Result<SttResult, AudioError>> {
        let res =
            (|| -> Result<SttResult, AudioError> {
                let pcm_16k = resample_pcm16(pcm16, sample_rate_hz, ONNX_TARGET_RATE_HZ);
                let audio_f32: Vec<f32> = pcm_16k
                    .into_iter()
                    .map(|s| f32::from(s) / 32_768.0)
                    .collect();
                let shape = [1usize, audio_f32.len()];
                let input_tensor = TensorRef::from_array_view((shape, audio_f32.as_slice()))
                    .map_err(|e| AudioError {
                        code: "onnx_input_failed".to_owned(),
                        message: e.to_string(),
                    })?;
                let mut session = self.session.lock().map_err(|_| AudioError {
                    code: "lock_poisoned".to_owned(),
                    message: "ONNX session lock poisoned".to_owned(),
                })?;
                let outputs = session
                    .run(ort::inputs![self.input_name.as_str() => input_tensor])
                    .map_err(|e| AudioError {
                        code: "onnx_infer_failed".to_owned(),
                        message: e.to_string(),
                    })?;
                let (_name, value) = outputs.iter().next().ok_or_else(|| AudioError {
                    code: "onnx_empty_output".to_owned(),
                    message: "ONNX model returned zero output tensors".to_owned(),
                })?;
                let (dims, logits) = value.try_extract_tensor::<f32>().map_err(|e| AudioError {
                    code: "onnx_output_type".to_owned(),
                    message: e.to_string(),
                })?;
                let (num_frames, vocab_size) = match dims.as_ref() {
                    [_, t, v] if *t >= 0 && *v >= 0 => (*t as usize, *v as usize),
                    [t, v] if *t >= 0 && *v >= 0 => (*t as usize, *v as usize),
                    other => {
                        return Err(AudioError {
                            code: "onnx_output_shape".to_owned(),
                            message: format!("unexpected CTC output shape: {other:?}"),
                        });
                    }
                };
                let text =
                    decode_ctc_greedy(logits, num_frames, vocab_size, &self.vocab, self.blank_id);
                Ok(SttResult {
                    text,
                    language: language_hint.and_then(normalize_stt_language),
                    backend_id: self.id.clone(),
                })
            })();
        Box::pin(async move { res })
    }
}

#[cfg(test)]
mod tests {
    use super::decode_ctc_greedy;

    #[test]
    fn greedy_ctc_collapses_duplicates_and_skips_blanks() {
        let vocab = vec!["<blk>".to_owned(), "▁hi".to_owned(), "!".to_owned()];
        // Frames: [1, 1, 0, 1, 2] -> "hi hi!"
        let logits = vec![
            0.0, 5.0, 0.0, // 1
            0.0, 6.0, 0.0, // 1 (collapsed)
            9.0, 0.0, 0.0, // 0 (blank)
            0.0, 4.0, 0.0, // 1
            0.0, 0.0, 8.0, // 2
        ];
        assert_eq!(decode_ctc_greedy(&logits, 5, 3, &vocab, 0), "hi hi!");
    }
}
