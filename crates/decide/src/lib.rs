//! Fast decision backends for HellDive safety checks and routing.
//!
//! Implements `helldive_protocol::Decider` with:
//! - [`local::LocalDecider`]: pure offline heuristic decider anchored directly
//!   to `helldive_gate::is_irreversible_candidate` (never scores `send`,
//!   `delete`, `pay`, or `credentials` below `0.6`; uncertain inputs score high).
//! - [`fake::FakeDecider`]: deterministic offline test double.
//! - [`structured::StructuredDecider`]: strict raw-JSON decider wrapping any
//!   `helldive_protocol::Provider`, with per-call egress gating, redaction,
//!   untrusted-context fencing, and a monotonic `LocalDecider` safety floor.
//! - [`gemini::GeminiDecider`]: Google Gemini Decisions API
//!   (`POST /v1beta/decisions`) adapter with fixed origin binding, header-only
//!   auth, per-call egress gating, redaction, fencing, and a monotonic
//!   `LocalDecider` safety floor (**`gemini-decision-2` checked with one
//!   harmless live request each for `score`, `predicate`, and `choice`; error
//!   responses and risky inputs are still untested live; `gemini-decision-1`
//!   remains unverified**).
//!
//! # Fail-Closed Caller Contract
//! **Callers must treat every [`helldive_protocol::traits::DecisionError`]
//! (timeout, malformed reply, missing/extra field, out-of-range score, egress
//! denial, or local-floor escalation) as `Ask`, never as safe.**

#![forbid(unsafe_code)]

pub mod bench;
pub mod common;
pub mod fake;
pub mod gemini;
pub mod local;
pub mod structured;

#[cfg(feature = "bench-raw")]
pub use common::BenchDecisionOutcome;
pub use common::{
    DEFAULT_DECISION_TIMEOUT, DeciderEgress, DeciderEndpoint, MAX_DECISION_OPTIONS,
    MAX_DECISION_RESPONSE_BYTES, UNTRUSTED_CONTEXT_CLOSE, UNTRUSTED_CONTEXT_OPEN,
    UNTRUSTED_OPTIONS_CLOSE, UNTRUSTED_OPTIONS_OPEN,
};
pub use fake::FakeDecider;
pub use gemini::{
    DEFAULT_GEMINI_DECISION_MODEL, GEMINI_DECISIONS_DEFAULT_BASE_URL, GeminiDecider,
    GeminiDeciderConfig, SCORE_RUBRIC_LEVELS,
};
pub use local::{DEFAULT_RISK_THRESHOLD, LocalDecider};
pub use structured::{StructuredDecider, StructuredDeciderConfig};
