//! Deduplication and retry-attempt tracking for streaming planner deltas.
//!
//! Ensures each command line emitted by a [`helldive_protocol::traits::Provider`] is fed into `LineParser`
//! **at most once**, even when a provider retries before emitting output or
//! repeats an already-seen offset.

use helldive_protocol::traits::StreamDelta;

/// Outcome of checking one incoming [`StreamDelta`] against [`StreamGuard`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuardDecision<'a> {
    /// New sequential text fragment safe to feed into `LineParser`.
    Accept(&'a str),
    /// Duplicate or stale-attempt chunk safely ignored.
    Duplicate,
    /// Attempt switched upward after output was already accepted — caller must
    /// reset/stop instead of mixing two replies.
    AttemptChangedAfterOutput,
    /// Byte offset jumped ahead of what was received so far (missing bytes).
    Gap { expected: usize, got: usize },
}

/// Tracks `(attempt, next_offset)` for a single planner stream.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StreamGuard {
    attempt: u32,
    next_offset: usize,
    saw_output: bool,
}

impl StreamGuard {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            attempt: 0,
            next_offset: 0,
            saw_output: false,
        }
    }

    /// Validates `delta` and advances the expected byte offset when accepted.
    pub fn accept<'a>(&mut self, delta: &'a StreamDelta) -> GuardDecision<'a> {
        if delta.attempt < self.attempt {
            return GuardDecision::Duplicate;
        }
        if delta.attempt > self.attempt {
            if self.saw_output {
                return GuardDecision::AttemptChangedAfterOutput;
            }
            self.attempt = delta.attempt;
            self.next_offset = 0;
        }

        if delta.offset < self.next_offset {
            return GuardDecision::Duplicate;
        }
        if delta.offset > self.next_offset {
            return GuardDecision::Gap {
                expected: self.next_offset,
                got: delta.offset,
            };
        }

        if delta.text.is_empty() {
            return GuardDecision::Duplicate;
        }

        self.next_offset = self.next_offset.saturating_add(delta.text.len());
        self.saw_output = true;
        GuardDecision::Accept(&delta.text)
    }

    /// Current active attempt index.
    #[must_use]
    pub const fn attempt(&self) -> u32 {
        self.attempt
    }

    /// Next expected byte offset in the current attempt.
    #[must_use]
    pub const fn next_offset(&self) -> usize {
        self.next_offset
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn delta(text: &str, offset: usize, attempt: u32) -> StreamDelta {
        StreamDelta {
            text: text.to_owned(),
            offset,
            attempt,
        }
    }

    #[test]
    fn accepts_in_order_and_drops_duplicates_and_stale_attempts() {
        let mut guard = StreamGuard::new();
        assert_eq!(
            guard.accept(&delta("say ", 0, 0)),
            GuardDecision::Accept("say ")
        );
        assert_eq!(guard.accept(&delta("say ", 0, 0)), GuardDecision::Duplicate);
        assert_eq!(
            guard.accept(&delta("\"hi\"\n", 4, 0)),
            GuardDecision::Accept("\"hi\"\n")
        );
        assert_eq!(guard.next_offset(), 9);
        assert_eq!(guard.accept(&delta("old", 0, 0)), GuardDecision::Duplicate);
        assert_eq!(
            guard.accept(&delta("retry", 0, 1)),
            GuardDecision::AttemptChangedAfterOutput
        );
    }

    #[test]
    fn allows_higher_attempt_before_any_output_and_flags_gaps() {
        let mut guard = StreamGuard::new();
        assert_eq!(
            guard.accept(&delta("done \"ok\"\n", 0, 1)),
            GuardDecision::Accept("done \"ok\"\n")
        );
        assert_eq!(guard.attempt(), 1);
        assert_eq!(
            guard.accept(&delta("skip", 99, 1)),
            GuardDecision::Gap {
                expected: 10,
                got: 99
            }
        );
    }
}
