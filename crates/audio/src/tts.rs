//! Dyn-compatible text-to-speech seam (opt-in only; off by default).

use std::sync::Mutex;

use helldive_protocol::traits::BoxFuture;

use crate::fakes::AudioError;

/// Optional spoken-reply backend (`Windows.Media.SpeechSynthesis`, `SAPI 5`,
/// or cloud voice). Zero shell invocation is permitted.
pub trait TtsBackend: Send + Sync {
    fn id(&self) -> &str;

    fn speak<'a>(&'a self, text: &'a str) -> BoxFuture<'a, Result<(), AudioError>>;

    fn stop(&self) -> BoxFuture<'_, ()>;
}

/// Offline fake recording spoken lines for tests.
#[derive(Debug, Default)]
pub struct FakeTtsBackend {
    spoken: Mutex<Vec<String>>,
    stopped_count: Mutex<u32>,
}

impl FakeTtsBackend {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn spoken(&self) -> Vec<String> {
        self.spoken.lock().map(|g| g.clone()).unwrap_or_default()
    }

    #[must_use]
    pub fn stopped_count(&self) -> u32 {
        self.stopped_count.lock().map(|g| *g).unwrap_or(0)
    }
}

impl TtsBackend for FakeTtsBackend {
    fn id(&self) -> &str {
        "fake-tts"
    }

    fn speak<'a>(&'a self, text: &'a str) -> BoxFuture<'a, Result<(), AudioError>> {
        let res = self
            .spoken
            .lock()
            .map(|mut g| g.push(text.to_owned()))
            .map_err(|_| AudioError {
                code: "lock_poisoned".to_owned(),
                message: "fake tts lock poisoned".to_owned(),
            });
        Box::pin(async move { res })
    }

    fn stop(&self) -> BoxFuture<'_, ()> {
        if let Ok(mut g) = self.stopped_count.lock() {
            *g = g.saturating_add(1);
        }
        Box::pin(async {})
    }
}

/// Fail-closed placeholder returned when offline TTS is not configured.
#[derive(Debug, Default, Clone, Copy)]
pub struct UnavailableTtsBackend;

impl TtsBackend for UnavailableTtsBackend {
    fn id(&self) -> &str {
        "windows-offline-unconfigured"
    }

    fn speak<'a>(&'a self, _text: &'a str) -> BoxFuture<'a, Result<(), AudioError>> {
        Box::pin(async {
            Err(AudioError {
                code: "tts_not_configured".to_owned(),
                message: "offline Windows TTS voice is not configured yet".to_owned(),
            })
        })
    }

    fn stop(&self) -> BoxFuture<'_, ()> {
        Box::pin(async {})
    }
}

#[cfg(test)]
mod tests {
    use super::{FakeTtsBackend, TtsBackend};
    use std::task::{Context, Poll, Waker};

    #[test]
    fn fake_tts_records_and_stops() {
        let tts = FakeTtsBackend::new();
        let mut cx = Context::from_waker(Waker::noop());
        let mut f1 = std::pin::pin!(tts.speak("hello"));
        assert!(matches!(f1.as_mut().poll(&mut cx), Poll::Ready(Ok(()))));
        let mut f2 = std::pin::pin!(tts.stop());
        assert!(matches!(f2.as_mut().poll(&mut cx), Poll::Ready(())));
        assert_eq!(tts.spoken(), vec!["hello"]);
        assert_eq!(tts.stopped_count(), 1);
    }
}
