//! Fast decision backends for HellDive safety checks and routing.
//!
//! Implements `helldive_protocol::Decider` with:
//! - [`local::LocalDecider`]: pure offline heuristic decider anchored directly
//!   to `helldive_gate::is_irreversible_candidate` (never scores `send`,
//!   `delete`, `pay`, or `credentials` below `0.6`; uncertain inputs score high).
//! - [`fake::FakeDecider`]: deterministic offline test double.

#![forbid(unsafe_code)]

pub mod fake;
pub mod local;

pub use fake::FakeDecider;
pub use local::{DEFAULT_RISK_THRESHOLD, LocalDecider};
