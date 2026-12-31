//! Silent/muted microphone watchdog for live PTT and voice sessions.

use crate::vad::compute_rms_pcm16;

/// Health classification reported by [`SilentMicWatchdog`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MicHealth {
    Healthy,
    LikelyMutedOrDisconnected,
}

/// Flags microphones emitting prolonged digital silence above `warn_after_ms`.
#[derive(Debug, Clone)]
pub struct SilentMicWatchdog {
    silence_rms_ceiling: f32,
    warn_after_ms: u64,
    silent_ms: u64,
}

impl Default for SilentMicWatchdog {
    fn default() -> Self {
        Self::new(0.0005, 3_000)
    }
}

impl SilentMicWatchdog {
    #[must_use]
    pub const fn new(silence_rms_ceiling: f32, warn_after_ms: u64) -> Self {
        Self {
            silence_rms_ceiling,
            warn_after_ms,
            silent_ms: 0,
        }
    }

    pub fn reset(&mut self) {
        self.silent_ms = 0;
    }

    /// Feeds one PCM16 frame and returns current health.
    pub fn observe(&mut self, pcm16: &[i16], frame_ms: u64) -> MicHealth {
        if pcm16.is_empty() || compute_rms_pcm16(pcm16) <= self.silence_rms_ceiling {
            self.silent_ms = self.silent_ms.saturating_add(frame_ms);
            if self.silent_ms >= self.warn_after_ms {
                MicHealth::LikelyMutedOrDisconnected
            } else {
                MicHealth::Healthy
            }
        } else {
            self.silent_ms = 0;
            MicHealth::Healthy
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{MicHealth, SilentMicWatchdog};

    #[test]
    fn flags_prolonged_silence_and_resets_on_speech() {
        let mut wd = SilentMicWatchdog::new(0.001, 200);
        assert_eq!(wd.observe(&[0; 160], 100), MicHealth::Healthy);
        assert_eq!(
            wd.observe(&[0; 160], 100),
            MicHealth::LikelyMutedOrDisconnected
        );
        assert_eq!(wd.observe(&[1200; 160], 50), MicHealth::Healthy);
        assert_eq!(wd.observe(&[0; 160], 100), MicHealth::Healthy);
    }
}
