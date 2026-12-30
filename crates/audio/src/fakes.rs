//! Dyn-compatible audio I/O and STT traits plus deterministic offline fakes
//! and a fallback chain for local/cloud STT adapters.

use std::collections::VecDeque;
use std::fmt;
use std::sync::{Arc, Mutex};

use helldive_protocol::traits::BoxFuture;

/// Error returned by audio capture, playback, or STT backends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioError {
    pub code: String,
    pub message: String,
}

impl fmt::Display for AudioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for AudioError {}

/// Transcript returned by an [`SttBackend`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SttResult {
    pub text: String,
    pub language: Option<String>,
    pub backend_id: String,
}

/// Microphone input stream seam (implemented by `cpal` drivers or fakes).
pub trait AudioInput: Send + Sync {
    fn sample_rate_hz(&self) -> u32;

    fn read_frame(&self) -> BoxFuture<'_, Result<Option<Vec<i16>>, AudioError>>;
}

/// Speaker / voice playback seam.
pub trait AudioOutput: Send + Sync {
    fn sample_rate_hz(&self) -> u32;

    fn write_frame(&self, samples: Vec<i16>) -> BoxFuture<'_, Result<(), AudioError>>;

    fn flush(&self) -> BoxFuture<'_, Result<(), AudioError>>;
}

/// Speech-to-text adapter seam (Parakeet / Whisper / remote STT / fake).
pub trait SttBackend: Send + Sync {
    fn id(&self) -> &str;

    fn transcribe<'a>(
        &'a self,
        pcm16: &'a [i16],
        sample_rate_hz: u32,
        language_hint: Option<&'a str>,
    ) -> BoxFuture<'a, Result<SttResult, AudioError>>;
}

/// Offline microphone fake backed by a FIFO frame queue.
#[derive(Debug)]
pub struct FakeAudioInput {
    sample_rate_hz: u32,
    frames: Mutex<VecDeque<Vec<i16>>>,
}

impl FakeAudioInput {
    #[must_use]
    pub fn new(sample_rate_hz: u32, frames: Vec<Vec<i16>>) -> Self {
        Self {
            sample_rate_hz,
            frames: Mutex::new(VecDeque::from(frames)),
        }
    }

    pub fn push_frame(&self, frame: Vec<i16>) {
        if let Ok(mut g) = self.frames.lock() {
            g.push_back(frame);
        }
    }
}

impl AudioInput for FakeAudioInput {
    fn sample_rate_hz(&self) -> u32 {
        self.sample_rate_hz
    }

    fn read_frame(&self) -> BoxFuture<'_, Result<Option<Vec<i16>>, AudioError>> {
        let res = self
            .frames
            .lock()
            .map(|mut g| g.pop_front())
            .map_err(|_| AudioError {
                code: "lock_poisoned".to_owned(),
                message: "fake audio input lock poisoned".to_owned(),
            });
        Box::pin(async move { res })
    }
}

/// Offline speaker fake capturing written PCM16 samples.
#[derive(Debug)]
pub struct FakeAudioOutput {
    sample_rate_hz: u32,
    written: Mutex<Vec<i16>>,
    flushed_count: Mutex<u32>,
}

impl FakeAudioOutput {
    #[must_use]
    pub fn new(sample_rate_hz: u32) -> Self {
        Self {
            sample_rate_hz,
            written: Mutex::new(Vec::new()),
            flushed_count: Mutex::new(0),
        }
    }

    #[must_use]
    pub fn written(&self) -> Vec<i16> {
        self.written.lock().map(|g| g.clone()).unwrap_or_default()
    }

    #[must_use]
    pub fn flushed_count(&self) -> u32 {
        self.flushed_count.lock().map(|g| *g).unwrap_or(0)
    }
}

impl AudioOutput for FakeAudioOutput {
    fn sample_rate_hz(&self) -> u32 {
        self.sample_rate_hz
    }

    fn write_frame(&self, samples: Vec<i16>) -> BoxFuture<'_, Result<(), AudioError>> {
        let res = self
            .written
            .lock()
            .map(|mut g| g.extend(samples))
            .map_err(|_| AudioError {
                code: "lock_poisoned".to_owned(),
                message: "fake audio output lock poisoned".to_owned(),
            });
        Box::pin(async move { res })
    }

    fn flush(&self) -> BoxFuture<'_, Result<(), AudioError>> {
        let res = self
            .flushed_count
            .lock()
            .map(|mut g| *g = g.saturating_add(1))
            .map_err(|_| AudioError {
                code: "lock_poisoned".to_owned(),
                message: "fake audio output flush lock poisoned".to_owned(),
            });
        Box::pin(async move { res })
    }
}

/// Offline STT fake returning a scripted result or error.
#[derive(Debug)]
pub struct FakeSttBackend {
    id: String,
    response: Result<SttResult, AudioError>,
}

impl FakeSttBackend {
    #[must_use]
    pub fn ok(id: impl Into<String>, text: impl Into<String>, language: Option<&str>) -> Self {
        let id = id.into();
        let res = SttResult {
            text: text.into(),
            language: language.map(ToOwned::to_owned),
            backend_id: id.clone(),
        };
        Self {
            id,
            response: Ok(res),
        }
    }

    #[must_use]
    pub fn err(id: impl Into<String>, code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            response: Err(AudioError {
                code: code.into(),
                message: message.into(),
            }),
        }
    }
}

impl SttBackend for FakeSttBackend {
    fn id(&self) -> &str {
        &self.id
    }

    fn transcribe<'a>(
        &'a self,
        _pcm16: &'a [i16],
        _sample_rate_hz: u32,
        _language_hint: Option<&'a str>,
    ) -> BoxFuture<'a, Result<SttResult, AudioError>> {
        let res = self.response.clone();
        Box::pin(async move { res })
    }
}

/// Ordered STT fallback chain (e.g., local Parakeet -> local Whisper -> remote).
/// Skips failed or empty transcripts and returns the first non-empty result.
pub struct SttFallbackChain {
    backends: Vec<Arc<dyn SttBackend>>,
}

impl SttFallbackChain {
    #[must_use]
    pub fn new(backends: Vec<Arc<dyn SttBackend>>) -> Self {
        Self { backends }
    }
}

impl SttBackend for SttFallbackChain {
    fn id(&self) -> &str {
        "stt-fallback-chain"
    }

    fn transcribe<'a>(
        &'a self,
        pcm16: &'a [i16],
        sample_rate_hz: u32,
        language_hint: Option<&'a str>,
    ) -> BoxFuture<'a, Result<SttResult, AudioError>> {
        Box::pin(async move {
            let mut last_err = None;
            for backend in &self.backends {
                match backend
                    .transcribe(pcm16, sample_rate_hz, language_hint)
                    .await
                {
                    Ok(res) if !res.text.trim().is_empty() => return Ok(res),
                    Ok(_) => continue,
                    Err(err) => last_err = Some(err),
                }
            }
            Err(last_err.unwrap_or_else(|| AudioError {
                code: "no_stt_transcript".to_owned(),
                message: "no STT backend produced a transcript".to_owned(),
            }))
        })
    }
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::sync::Arc;
    use std::task::{Context, Poll, Waker};

    use super::{
        AudioInput, AudioOutput, FakeAudioInput, FakeAudioOutput, FakeSttBackend, SttBackend,
        SttFallbackChain,
    };

    fn block_on_ready<F: Future>(fut: F) -> F::Output {
        let mut cx = Context::from_waker(Waker::noop());
        let mut fut = std::pin::pin!(fut);
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(v) => v,
            Poll::Pending => panic!("expected immediately ready future"),
        }
    }

    #[test]
    fn fakes_and_stt_fallback_chain_work_behind_dyn() {
        let input: Arc<dyn AudioInput> = Arc::new(FakeAudioInput::new(16_000, vec![vec![1, 2, 3]]));
        assert_eq!(input.sample_rate_hz(), 16_000);
        assert_eq!(
            block_on_ready(input.read_frame()).expect("read"),
            Some(vec![1, 2, 3])
        );
        assert_eq!(block_on_ready(input.read_frame()).expect("eof"), None);

        let output = Arc::new(FakeAudioOutput::new(24_000));
        let out_dyn: Arc<dyn AudioOutput> = output.clone();
        block_on_ready(out_dyn.write_frame(vec![10, -10])).expect("write");
        block_on_ready(out_dyn.flush()).expect("flush");
        assert_eq!(output.written(), vec![10, -10]);
        assert_eq!(output.flushed_count(), 1);

        let chain: Arc<dyn SttBackend> = Arc::new(SttFallbackChain::new(vec![
            Arc::new(FakeSttBackend::err("parakeet", "missing", "not installed")),
            Arc::new(FakeSttBackend::ok("whisper-empty", "   ", Some("en"))),
            Arc::new(FakeSttBackend::ok(
                "whisper-ok",
                "open settings",
                Some("en"),
            )),
        ]));
        let res = block_on_ready(chain.transcribe(&[0, 1], 16_000, Some("en"))).expect("ok");
        assert_eq!(res.backend_id, "whisper-ok");
        assert_eq!(res.text, "open settings");
    }
}
