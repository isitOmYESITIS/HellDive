//! Pure, zero-I/O command grammar, streaming line parser, and instant scroll
//! parser for HellDive.
//!
//! Phase 0 implements the initial 10 core verbs (`move`, `click`, `double`,
//! `drag`, `scroll`, `type`, `press`, `wait`, `say`, `done`) and the instant
//! zero-model `scroll` command. Every parser entry point requires a
//! [`TypedTextSink`] so typed text is recorded for downstream redaction and
//! never appears in `Debug` output.

#![forbid(unsafe_code)]

mod instant;
mod parser;
mod typed_text;

pub use instant::{
    InstantScroll, MAX_INSTANT_SCROLL_COUNT, ScrollAmount, ScrollDirection, parse_instant_scroll,
};
pub use parser::{
    Command, LineOutcome, LineParser, MAX_CHORD_KEYS, MAX_CLICK_COUNT, MAX_LINE_BUFFER_BYTES,
    MAX_TYPE_CHARS, MAX_WAIT_MS, MouseButton, ParseError, parse_line,
};
pub use typed_text::{TypedText, TypedTextSink};
