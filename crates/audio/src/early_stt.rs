//! Early STT pre-transcription coordinator.
//!
//! Pre-transcribes speech during a pause before PTT release or VAD close so
//! final transcript latency drops sharply. Under [`EarlySttMode::Auto`], only
//! local backends run early so partial audio is never streamed to the cloud
//! before the user finishes speaking.

use crate::fakes::{AudioError, SttBackend, SttResult};

/// Early pre-transcription policy matching `stt_early` (`auto | on | off`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EarlySttMode {
    #[default]
    Auto,
    On,
    Off,
}

impl EarlySttMode {
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "on" => Self::On,
            "off" => Self::Off,
            _ => Self::Auto,
        }
    }
}

/// Returns `true` when early pre-transcription is permitted for a backend.
#[must_use]
pub const fn should_run_early_stt(mode: EarlySttMode, backend_is_local: bool) -> bool {
    match mode {
        EarlySttMode::Off => false,
        EarlySttMode::On => true,
        EarlySttMode::Auto => backend_is_local,
    }
}

/// Tracks one utterance's buffered PCM16 snapshot and optional early transcript.
#[derive(Debug, Default)]
pub struct EarlySttSession {
    mode: EarlySttMode,
    cached_sample_count: usize,
    cached_result: Option<SttResult>,
}

impl EarlySttSession {
    #[must_use]
    pub const fn new(mode: EarlySttMode) -> Self {
        Self {
            mode,
            cached_sample_count: 0,
            cached_result: None,
        }
    }

    pub fn reset(&mut self) {
        self.cached_sample_count = 0;
        self.cached_result = None;
    }

    #[must_use]
    pub fn cached(&self) -> Option<&SttResult> {
        self.cached_result.as_ref()
    }

    /// Runs a pause-window pre-transcription if allowed and new audio arrived.
    /// Returns `Ok(true)` if a fresh early transcript was cached.
    pub async fn maybe_pretranscribe(
        &mut self,
        backend: &dyn SttBackend,
        backend_is_local: bool,
        pcm16: &[i16],
        sample_rate_hz: u32,
        language_hint: Option<&str>,
    ) -> Result<bool, AudioError> {
        if !should_run_early_stt(self.mode, backend_is_local)
            || pcm16.is_empty()
            || pcm16.len() == self.cached_sample_count
        {
            return Ok(false);
        }
        let res = backend
            .transcribe(pcm16, sample_rate_hz, language_hint)
            .await?;
        self.cached_sample_count = pcm16.len();
        self.cached_result = Some(res);
        Ok(true)
    }

    /// Finalizes the utterance, reusing the cached early transcript if no new
    /// samples arrived after the pause; otherwise performs a final pass.
    pub async fn finalize(
        &mut self,
        backend: &dyn SttBackend,
        pcm16: &[i16],
        sample_rate_hz: u32,
        language_hint: Option<&str>,
    ) -> Result<SttResult, AudioError> {
        if let Some(cached) = self.cached_result.take()
            && self.cached_sample_count == pcm16.len()
        {
            self.cached_sample_count = 0;
            return Ok(cached);
        }
        self.cached_sample_count = 0;
        backend
            .transcribe(pcm16, sample_rate_hz, language_hint)
            .await
    }
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::task::{Context, Poll, Waker};

    use helldive_protocol::traits::BoxFuture;

    use super::{EarlySttMode, EarlySttSession, should_run_early_stt};
    use crate::fakes::{AudioError, SttBackend, SttResult};

    struct CountingStt(AtomicUsize);

    impl SttBackend for CountingStt {
        fn id(&self) -> &str {
            "counting"
        }

        fn transcribe<'a>(
            &'a self,
            pcm16: &'a [i16],
            _rate: u32,
            _lang: Option<&'a str>,
        ) -> BoxFuture<'a, Result<SttResult, AudioError>> {
            let n = self.0.fetch_add(1, Ordering::SeqCst) + 1;
            let len = pcm16.len();
            Box::pin(async move {
                Ok(SttResult {
                    text: format!("pass-{n}-len-{len}"),
                    language: Some("en".to_owned()),
                    backend_id: "counting".to_owned(),
                })
            })
        }
    }

    fn ready<F: Future>(fut: F) -> F::Output {
        let mut cx = Context::from_waker(Waker::noop());
        let mut fut = std::pin::pin!(fut);
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(v) => v,
            Poll::Pending => panic!("expected ready"),
        }
    }

    #[test]
    fn auto_runs_local_only_and_reuses_exact_snapshot() {
        assert!(should_run_early_stt(EarlySttMode::Auto, true));
        assert!(!should_run_early_stt(EarlySttMode::Auto, false));
        assert!(should_run_early_stt(EarlySttMode::On, false));
        assert!(!should_run_early_stt(EarlySttMode::Off, true));

        let stt = CountingStt(AtomicUsize::new(0));
        let mut session = EarlySttSession::new(EarlySttMode::Auto);

        // Cloud skipped in Auto mode.
        assert!(
            !ready(session.maybe_pretranscribe(&stt, false, &[1, 2, 3], 16_000, None)).unwrap()
        );
        assert_eq!(stt.0.load(Ordering::SeqCst), 0);

        // Local runs and finalize reuses when buffer unchanged.
        assert!(ready(session.maybe_pretranscribe(&stt, true, &[1, 2, 3], 16_000, None)).unwrap());
        let reused = ready(session.finalize(&stt, &[1, 2, 3], 16_000, None)).unwrap();
        assert_eq!(reused.text, "pass-1-len-3");
        assert_eq!(stt.0.load(Ordering::SeqCst), 1);

        // New speech after pause triggers a fresh final pass.
        assert!(ready(session.maybe_pretranscribe(&stt, true, &[1, 2, 3], 16_000, None)).unwrap());
        let fresh = ready(session.finalize(&stt, &[1, 2, 3, 4], 16_000, None)).unwrap();
        assert_eq!(fresh.text, "pass-3-len-4");
    }
}
