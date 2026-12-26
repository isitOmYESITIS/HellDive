//! Monotonic 6+1 latency clocks per executed command (in milliseconds).
//!
//! Tracks: `obs` (observe/capture), `net` (network), `inf` (inference),
//! `line` (parse/gate), `disp` (dispatch), `app` (app settle), and `fb` (feedback).

use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

/// Millisecond breakdown reported for one command (`clock.report`).
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClockReport {
    pub obs: Option<f64>,
    pub net: Option<f64>,
    pub inf: Option<f64>,
    pub line: Option<f64>,
    pub disp: Option<f64>,
    pub app: Option<f64>,
    pub fb: Option<f64>,
}

/// Converts a [`Duration`] into milliseconds as `f64`.
#[must_use]
pub fn duration_ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

/// Collects the 6+1 monotonic timestamps for a single command step.
#[derive(Debug, Clone)]
pub struct CommandClock {
    start: Instant,
    obs: Option<f64>,
    net: Option<f64>,
    inf: Option<f64>,
    line: Option<f64>,
    disp: Option<f64>,
    app: Option<f64>,
    fb: Option<f64>,
}

impl CommandClock {
    /// Starts a new command clock anchored to `Instant::now()`.
    #[must_use]
    pub fn start() -> Self {
        Self::start_at(Instant::now())
    }

    /// Starts a clock at an explicit monotonic instant (useful in tests).
    #[must_use]
    pub fn start_at(start: Instant) -> Self {
        Self {
            start,
            obs: None,
            net: None,
            inf: None,
            line: None,
            disp: None,
            app: None,
            fb: None,
        }
    }

    pub fn mark_obs(&mut self, dur: Duration) {
        self.obs = Some(duration_ms(dur));
    }

    pub fn mark_net(&mut self, dur: Duration) {
        self.net = Some(duration_ms(dur));
    }

    pub fn mark_inf(&mut self, dur: Duration) {
        self.inf = Some(duration_ms(dur));
    }

    pub fn mark_line(&mut self, dur: Duration) {
        self.line = Some(duration_ms(dur));
    }

    pub fn mark_disp(&mut self, dur: Duration) {
        self.disp = Some(duration_ms(dur));
    }

    pub fn mark_app(&mut self, dur: Duration) {
        self.app = Some(duration_ms(dur));
    }

    pub fn mark_fb(&mut self, dur: Duration) {
        self.fb = Some(duration_ms(dur));
    }

    /// Elapsed milliseconds since this clock started.
    #[must_use]
    pub fn elapsed_ms(&self) -> f64 {
        duration_ms(self.start.elapsed())
    }

    /// Snapshots the recorded timings into a serializable [`ClockReport`].
    #[must_use]
    pub fn report(&self) -> ClockReport {
        ClockReport {
            obs: self.obs,
            net: self.net,
            inf: self.inf,
            line: self.line,
            disp: self.disp,
            app: self.app,
            fb: self.fb,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_records_all_seven_fields_and_round_trips() {
        let mut clock = CommandClock::start();
        clock.mark_obs(Duration::from_millis(12));
        clock.mark_net(Duration::from_millis(34));
        clock.mark_inf(Duration::from_millis(56));
        clock.mark_line(Duration::from_micros(500));
        clock.mark_disp(Duration::from_millis(2));
        clock.mark_app(Duration::from_millis(18));
        clock.mark_fb(Duration::from_millis(9));

        let report = clock.report();
        assert_eq!(report.obs, Some(12.0));
        assert_eq!(report.line, Some(0.5));
        assert_eq!(report.fb, Some(9.0));

        let json = serde_json::to_string(&report).unwrap();
        let decoded: ClockReport = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, report);
    }
}
