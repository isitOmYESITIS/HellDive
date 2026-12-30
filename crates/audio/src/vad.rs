//! Energy-based voice activity detector with adaptive noise-floor escape,
//! stationary-hum recovery, and short loud cough/impulse rejection.

/// Tuning parameters for [`EnergyVad`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VadConfig {
    /// Absolute RMS floor below which audio is always treated as silence.
    pub min_rms: f32,
    /// Dynamic threshold multiplier over the adaptive noise floor.
    pub noise_multiplier: f32,
    /// Initial estimated background noise RMS.
    pub noise_floor_init: f32,
    /// Exponential smoothing factor for background noise updates.
    pub noise_alpha: f32,
    /// Upper clamp preventing runaway noise-floor adaptation.
    pub max_noise_floor: f32,
    /// Consecutive active frames required before emitting `SpeechStart`.
    pub min_speech_frames: u32,
    /// Silence frames tolerated during pauses so trailing words are not clipped.
    pub hangover_frames: u32,
    /// Maximum frame length for a sharp loud burst to be classified as a cough.
    pub cough_max_frames: u32,
    /// RMS threshold above which a very short burst is treated as a cough.
    pub cough_peak_rms: f32,
    /// Consecutive steady-energy frames before escaping a stuck fan/AC hum.
    pub steady_hum_escape_frames: u32,
}

impl Default for VadConfig {
    fn default() -> Self {
        Self {
            min_rms: 0.015,
            noise_multiplier: 3.0,
            noise_floor_init: 0.005,
            noise_alpha: 0.05,
            max_noise_floor: 0.08,
            min_speech_frames: 2,
            hangover_frames: 8,
            cough_max_frames: 1,
            cough_peak_rms: 0.35,
            steady_hum_escape_frames: 25,
        }
    }
}

/// Output transition produced by [`EnergyVad::process_frame`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VadEvent {
    Silence,
    SpeechStart,
    Speech,
    SpeechEnd { was_cough: bool },
}

/// Computes normalized root-mean-square energy (`0.0..=1.0`) for mono PCM16.
///
/// Returns `0.0` on an empty frame.
#[must_use]
pub fn compute_rms_pcm16(frame: &[i16]) -> f32 {
    if frame.is_empty() {
        return 0.0;
    }
    let sum_sq: f64 = frame
        .iter()
        .map(|&s| {
            let norm = f64::from(s) / 32_768.0;
            norm * norm
        })
        .sum();
    let rms = (sum_sq / (frame.len() as f64)).sqrt();
    rms.clamp(0.0, 1.0) as f32
}

/// Stateful streaming energy VAD safe against empty frames, fan/AC hum, and
/// isolated cough bursts.
#[derive(Debug, Clone)]
pub struct EnergyVad {
    cfg: VadConfig,
    noise_floor: f32,
    in_speech: bool,
    active_run: u32,
    speech_frames: u32,
    silence_run: u32,
    peak_rms: f32,
    steady_run: u32,
    last_active_rms: f32,
}

impl EnergyVad {
    #[must_use]
    pub fn new(cfg: VadConfig) -> Self {
        Self {
            cfg,
            noise_floor: cfg.noise_floor_init.clamp(0.0, cfg.max_noise_floor),
            in_speech: false,
            active_run: 0,
            speech_frames: 0,
            silence_run: 0,
            peak_rms: 0.0,
            steady_run: 0,
            last_active_rms: 0.0,
        }
    }

    #[must_use]
    pub fn noise_floor(&self) -> f32 {
        self.noise_floor
    }

    #[must_use]
    pub fn is_speaking(&self) -> bool {
        self.in_speech
    }

    pub fn reset(&mut self) {
        self.noise_floor = self
            .cfg
            .noise_floor_init
            .clamp(0.0, self.cfg.max_noise_floor);
        self.in_speech = false;
        self.active_run = 0;
        self.speech_frames = 0;
        self.silence_run = 0;
        self.peak_rms = 0.0;
        self.steady_run = 0;
        self.last_active_rms = 0.0;
    }

    /// Processes one PCM16 frame and returns the resulting [`VadEvent`].
    pub fn process_frame(&mut self, frame: &[i16]) -> VadEvent {
        let rms = compute_rms_pcm16(frame);
        self.process_rms(rms)
    }

    /// Processes a pre-computed RMS value (`0.0..=1.0`).
    pub fn process_rms(&mut self, rms: f32) -> VadEvent {
        let rms = if rms.is_finite() {
            rms.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let threshold = self
            .cfg
            .min_rms
            .max(self.noise_floor * self.cfg.noise_multiplier);
        let is_active = rms > threshold;

        if !self.in_speech {
            if is_active {
                self.active_run = self.active_run.saturating_add(1);
                self.peak_rms = self.peak_rms.max(rms);
                self.track_steady_energy(rms);

                if self.steady_run >= self.cfg.steady_hum_escape_frames {
                    self.escape_steady_hum(rms);
                    return VadEvent::Silence;
                }

                if self.active_run >= self.cfg.min_speech_frames {
                    self.in_speech = true;
                    self.speech_frames = self.active_run;
                    self.silence_run = 0;
                    return VadEvent::SpeechStart;
                }
                return VadEvent::Silence;
            }

            // Short loud spike that vanished before `min_speech_frames` -> cough/impulse.
            let was_cough = self.active_run > 0
                && self.active_run <= self.cfg.cough_max_frames
                && self.peak_rms >= self.cfg.cough_peak_rms;
            self.active_run = 0;
            self.peak_rms = 0.0;
            self.steady_run = 0;
            self.adapt_noise_floor(rms);
            if was_cough {
                return VadEvent::SpeechEnd { was_cough: true };
            }
            return VadEvent::Silence;
        }

        // Currently in speech.
        if is_active {
            self.speech_frames = self.speech_frames.saturating_add(1);
            self.silence_run = 0;
            self.peak_rms = self.peak_rms.max(rms);
            self.track_steady_energy(rms);

            // Escape stuck continuous fan/AC hum.
            if self.steady_run >= self.cfg.steady_hum_escape_frames {
                self.escape_steady_hum(rms);
                return VadEvent::SpeechEnd { was_cough: false };
            }
            return VadEvent::Speech;
        }

        self.silence_run = self.silence_run.saturating_add(1);
        if self.silence_run >= self.cfg.hangover_frames {
            let was_cough = self.speech_frames <= self.cfg.cough_max_frames
                && self.peak_rms >= self.cfg.cough_peak_rms;
            self.in_speech = false;
            self.active_run = 0;
            self.speech_frames = 0;
            self.silence_run = 0;
            self.peak_rms = 0.0;
            self.steady_run = 0;
            return VadEvent::SpeechEnd { was_cough };
        }
        VadEvent::Speech
    }

    fn track_steady_energy(&mut self, rms: f32) {
        if self.last_active_rms > 0.0 && (rms - self.last_active_rms).abs() <= 0.005 {
            self.steady_run = self.steady_run.saturating_add(1);
        } else {
            self.steady_run = 1;
        }
        self.last_active_rms = rms;
    }

    fn escape_steady_hum(&mut self, rms: f32) {
        self.noise_floor = rms
            .max(self.noise_floor)
            .clamp(0.0, self.cfg.max_noise_floor);
        self.in_speech = false;
        self.active_run = 0;
        self.speech_frames = 0;
        self.silence_run = 0;
        self.peak_rms = 0.0;
        self.steady_run = 0;
        self.last_active_rms = 0.0;
    }

    fn adapt_noise_floor(&mut self, rms: f32) {
        let alpha = self.cfg.noise_alpha.clamp(0.0, 1.0);
        let updated = self.noise_floor * (1.0 - alpha) + rms * alpha;
        self.noise_floor = updated.clamp(0.0, self.cfg.max_noise_floor);
    }
}

#[cfg(test)]
mod tests {
    use super::{EnergyVad, VadConfig, VadEvent, compute_rms_pcm16};

    #[test]
    fn handles_empty_frame_cough_rejection_and_trailing_pause() {
        assert_eq!(compute_rms_pcm16(&[]), 0.0);

        let mut vad = EnergyVad::new(VadConfig {
            hangover_frames: 3,
            min_speech_frames: 2,
            ..VadConfig::default()
        });
        assert_eq!(vad.process_frame(&[]), VadEvent::Silence);

        // Single huge spike (cough/desk bump) is rejected cleanly.
        assert_eq!(vad.process_rms(0.6), VadEvent::Silence);
        assert_eq!(
            vad.process_rms(0.001),
            VadEvent::SpeechEnd { was_cough: true }
        );
        assert!(!vad.is_speaking());

        // Real speech with a 1-frame pause keeps the utterance open until hangover.
        assert_eq!(vad.process_rms(0.12), VadEvent::Silence);
        assert_eq!(vad.process_rms(0.15), VadEvent::SpeechStart);
        assert_eq!(vad.process_rms(0.002), VadEvent::Speech);
        assert_eq!(vad.process_rms(0.11), VadEvent::Speech);
        assert_eq!(vad.process_rms(0.001), VadEvent::Speech);
        assert_eq!(vad.process_rms(0.001), VadEvent::Speech);
        assert_eq!(
            vad.process_rms(0.001),
            VadEvent::SpeechEnd { was_cough: false }
        );
    }

    #[test]
    fn escapes_steady_background_hum_and_clamps_noise_floor() {
        let cfg = VadConfig {
            steady_hum_escape_frames: 5,
            max_noise_floor: 0.05,
            ..VadConfig::default()
        };
        let mut vad = EnergyVad::new(cfg);

        // Constant 0.04 hum triggers speech briefly, escapes, and stays quiet afterward.
        let mut events = Vec::new();
        for _ in 0..10 {
            events.push(vad.process_rms(0.04));
        }
        assert!(events.contains(&VadEvent::SpeechStart));
        assert!(events.contains(&VadEvent::SpeechEnd { was_cough: false }));
        assert_eq!(events[5..], [VadEvent::Silence; 5]);
        assert!(!vad.is_speaking());
        assert!(vad.noise_floor() <= cfg.max_noise_floor);
    }
}
