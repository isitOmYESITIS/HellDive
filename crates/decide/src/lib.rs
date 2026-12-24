//! Fast decision backends for HellDive safety checks and routing.
//!
//! Phase 0 scaffolds the crate only. The `Decider` trait is owned by P1 in
//! `helldive-protocol`; the local heuristic decider and remote adapters will be
//! added once that trait signature is agreed.

#![forbid(unsafe_code)]
