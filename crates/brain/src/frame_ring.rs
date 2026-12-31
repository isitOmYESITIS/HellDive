//! Bounded frame ring and change-gating fingerprint for the planner loop.
//!
//! Computes a lightweight fixed-bucket byte fingerprint so frames can be
//! compared without decoding JPEGs or BMPs, enforces `frames_held` fail-closed,
//! and supports post-action burst sampling plus periodic heartbeats.

use std::collections::VecDeque;

use helldive_protocol::traits::CapturedFrame;

/// Default maximum number of frames retained in [`FrameRing`].
pub const DEFAULT_RING_SIZE: usize = 8;

/// Default minimum fingerprint diff before a frame counts as changed.
pub const DEFAULT_CHANGE_THRESHOLD: f64 = 1.5;

/// Default periodic heartbeat interval (ms) forcing a fresh frame through.
pub const DEFAULT_HEARTBEAT_MS: u64 = 2_000;

/// Duration (ms) after an action during which frame capture bursts faster.
pub const POST_ACTION_BURST_MS: u64 = 2_000;

const FINGERPRINT_BUCKETS: usize = 96;

/// One frame retained in [`FrameRing`] alongside its capture time and fingerprint.
#[derive(Debug, Clone, PartialEq)]
pub struct FrameEntry {
    pub frame: CapturedFrame,
    pub captured_ms: u64,
    pub fingerprint: [u8; FINGERPRINT_BUCKETS],
}

/// Decision produced by [`FrameRing::push`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PushOutcome {
    /// First frame or frame differed enough from the previous frame.
    Changed(f64),
    /// Frame change was small, but heartbeat timer expired.
    Heartbeat,
    /// Frame arrived inside the post-action fast-burst window.
    PostActionBurst(f64),
    /// Frame looks unchanged and can be suppressed from repeated checks.
    Unchanged(f64),
    /// Fail-closed: capture reported `frames_held = true` (unreadable password focus).
    FramesHeld,
}

impl PushOutcome {
    /// Returns `true` when the planner may forward this frame to a model.
    #[must_use]
    pub const fn should_send(self) -> bool {
        !matches!(self, Self::Unchanged(_) | Self::FramesHeld)
    }
}

/// Thread-local bounded buffer of recent captured frames with change gating.
#[derive(Debug, Clone)]
pub struct FrameRing {
    capacity: usize,
    change_threshold: f64,
    heartbeat_ms: u64,
    last_sent_ms: Option<u64>,
    burst_until_ms: Option<u64>,
    entries: VecDeque<FrameEntry>,
}

impl Default for FrameRing {
    fn default() -> Self {
        Self::new(
            DEFAULT_RING_SIZE,
            DEFAULT_CHANGE_THRESHOLD,
            DEFAULT_HEARTBEAT_MS,
        )
    }
}

impl FrameRing {
    /// Constructs a ring retaining at least 1 frame.
    #[must_use]
    pub fn new(capacity: usize, change_threshold: f64, heartbeat_ms: u64) -> Self {
        Self {
            capacity: capacity.max(1),
            change_threshold: if change_threshold.is_finite() && change_threshold >= 0.0 {
                change_threshold
            } else {
                DEFAULT_CHANGE_THRESHOLD
            },
            heartbeat_ms,
            last_sent_ms: None,
            burst_until_ms: None,
            entries: VecDeque::with_capacity(capacity.max(1)),
        }
    }

    /// Arms the post-action fast-burst window starting at `now_ms`.
    pub fn trigger_post_action_burst(&mut self, now_ms: u64) {
        self.burst_until_ms = Some(now_ms.saturating_add(POST_ACTION_BURST_MS));
    }

    /// Pushes a frame into the ring and reports whether it should be forwarded.
    ///
    /// Frames flagged `frames_held` are **never** stored as sendable or
    /// returned by [`Self::latest`].
    pub fn push(&mut self, frame: CapturedFrame, captured_ms: u64) -> PushOutcome {
        if frame.frames_held {
            return PushOutcome::FramesHeld;
        }

        let fp = fingerprint(&frame.frame.payload);
        let outcome = match self.entries.back() {
            None => PushOutcome::Changed(255.0),
            Some(prev) => {
                let diff = mean_abs_diff(&prev.fingerprint, &fp);
                let in_burst = self
                    .burst_until_ms
                    .is_some_and(|until| captured_ms <= until);
                let heartbeat_due = self
                    .last_sent_ms
                    .is_none_or(|t| captured_ms.saturating_sub(t) >= self.heartbeat_ms);

                if diff >= self.change_threshold {
                    PushOutcome::Changed(diff)
                } else if in_burst {
                    PushOutcome::PostActionBurst(diff)
                } else if heartbeat_due {
                    PushOutcome::Heartbeat
                } else {
                    PushOutcome::Unchanged(diff)
                }
            }
        };

        if outcome.should_send() {
            self.last_sent_ms = Some(captured_ms);
        }

        if self.entries.len() >= self.capacity {
            self.entries.pop_front();
        }
        self.entries.push_back(FrameEntry {
            frame,
            captured_ms,
            fingerprint: fp,
        });

        outcome
    }

    /// Returns the newest non-held frame, if any.
    #[must_use]
    pub fn latest(&self) -> Option<&FrameEntry> {
        self.entries.back()
    }

    /// Number of retained frames currently inside the ring.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` when the ring contains no frames.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Computes a deterministic fixed-size byte fingerprint across `payload`.
#[must_use]
pub fn fingerprint(payload: &[u8]) -> [u8; FINGERPRINT_BUCKETS] {
    let mut out = [0u8; FINGERPRINT_BUCKETS];
    if payload.is_empty() {
        return out;
    }
    let len = payload.len();
    for (i, slot) in out.iter_mut().enumerate() {
        let start = i * len / FINGERPRINT_BUCKETS;
        let end = ((i + 1) * len / FINGERPRINT_BUCKETS)
            .max(start + 1)
            .min(len);
        let slice = &payload[start..end];
        let sum: u64 = slice.iter().map(|&b| u64::from(b)).sum();
        *slot = (sum / slice.len() as u64) as u8;
    }
    out
}

/// Mean absolute difference across two frame fingerprints (`0.0..=255.0`).
#[must_use]
pub fn mean_abs_diff(a: &[u8; FINGERPRINT_BUCKETS], b: &[u8; FINGERPRINT_BUCKETS]) -> f64 {
    let total: u64 = a
        .iter()
        .zip(b.iter())
        .map(|(&x, &y)| u64::from(x.abs_diff(y)))
        .sum();
    total as f64 / FINGERPRINT_BUCKETS as f64
}

#[cfg(test)]
mod tests {
    use super::*;
    use helldive_protocol::media::{MediaFrame, MediaHeader, MediaKind};

    fn synthetic(payload: Vec<u8>, seq: u32, held: bool) -> CapturedFrame {
        CapturedFrame {
            frame: MediaFrame::new(
                MediaHeader::new(MediaKind::ScreenFrame, f64::from(seq), seq).unwrap(),
                payload,
            ),
            width: 1280,
            height: 720,
            scale: 1.0,
            frames_held: held,
        }
    }

    #[test]
    fn suppresses_unchanged_triggers_heartbeat_burst_and_evicts() {
        let mut ring = FrameRing::new(2, 1.5, 2_000);
        let a = vec![10u8; 256];
        let b = vec![120u8; 256];

        assert!(matches!(
            ring.push(synthetic(a.clone(), 1, false), 1_000),
            PushOutcome::Changed(_)
        ));
        assert!(matches!(
            ring.push(synthetic(a.clone(), 2, false), 1_200),
            PushOutcome::Unchanged(_)
        ));
        ring.trigger_post_action_burst(1_300);
        assert!(matches!(
            ring.push(synthetic(a.clone(), 3, false), 1_500),
            PushOutcome::PostActionBurst(_)
        ));
        // Evicted oldest frame so len stays capped at 2.
        assert_eq!(ring.len(), 2);

        // Wait past burst window (3_300) and heartbeat (1_500 + 2_000 = 3_500).
        assert_eq!(
            ring.push(synthetic(a.clone(), 4, false), 3_600),
            PushOutcome::Heartbeat
        );
        assert!(matches!(
            ring.push(synthetic(b, 5, false), 3_700),
            PushOutcome::Changed(_)
        ));
    }

    #[test]
    fn frames_held_never_enters_ring() {
        let mut ring = FrameRing::default();
        assert_eq!(
            ring.push(synthetic(vec![5u8; 64], 1, true), 100),
            PushOutcome::FramesHeld
        );
        assert!(ring.is_empty());
        assert!(ring.latest().is_none());
    }
}
