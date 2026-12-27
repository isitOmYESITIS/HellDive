//! Fail-closed Guide mode allowlist.
//!
//! Guide mode may never execute input-controlling commands — even through
//! parser aliases (`write`, `hover`, `rightclick`, `hotkey`, etc.), `ink `
//! prefixes, mixed case, bullets, or fenced code blocks. Always parse into
//! [`Command`] first and check the canonical variant here via an exhaustive
//! `match` (no wildcard arm, so newly added commands are rejected until
//! explicitly reviewed).

use std::fmt;

use crate::parser::Command;

/// Canonical verbs permitted in Guide mode (matches [`check_guide_command`]).
pub const GUIDE_VERBS: &[&str] = &[
    "say",
    "done",
    "note",
    "task",
    "wait",
    "inspect",
    "point_at",
    "el_point",
    "box",
    "highlight",
    "circle",
    "ellipse",
    "line",
    "arrow",
    "stroke",
    "step",
    "label",
    "card",
    "text",
    "pen",
    "marker",
    "erase",
    "clear",
    "answer",
];

/// Error returned when a parsed command is forbidden in Guide mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuideError {
    DisallowedInGuide { verb: &'static str },
}

impl fmt::Display for GuideError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DisallowedInGuide { verb } => {
                write!(f, "command `{verb}` is not allowed in Guide mode")
            }
        }
    }
}

impl std::error::Error for GuideError {}

/// Returns `true` strictly for read-only/annotation commands allowed in Guide
/// mode.
#[must_use]
pub fn is_allowed_in_guide(cmd: &Command) -> bool {
    check_guide_command(cmd).is_ok()
}

/// Fail-closed exhaustive Guide-mode check over canonical [`Command`] variants.
pub fn check_guide_command(cmd: &Command) -> Result<(), GuideError> {
    match cmd {
        // Explicitly allowed in Guide mode.
        Command::Say { .. }
        | Command::Done { .. }
        | Command::Note { .. }
        | Command::Task { .. }
        | Command::Wait { .. }
        | Command::Inspect { .. }
        | Command::PointAt { .. }
        | Command::ElPoint { .. }
        | Command::Draw(_) => Ok(()),

        // Explicitly rejected input / navigation / pointer-lane commands.
        Command::Move { .. } => Err(GuideError::DisallowedInGuide { verb: "move" }),
        Command::Click { .. } => Err(GuideError::DisallowedInGuide { verb: "click" }),
        Command::Double { .. } => Err(GuideError::DisallowedInGuide { verb: "double" }),
        Command::Drag { .. } => Err(GuideError::DisallowedInGuide { verb: "drag" }),
        Command::Scroll { .. } => Err(GuideError::DisallowedInGuide { verb: "scroll" }),
        Command::HoldMouse { .. } => Err(GuideError::DisallowedInGuide { verb: "hold_mouse" }),
        Command::ReleaseMouse => Err(GuideError::DisallowedInGuide {
            verb: "release_mouse",
        }),
        Command::Copy { .. } => Err(GuideError::DisallowedInGuide { verb: "copy" }),
        Command::Type { .. } => Err(GuideError::DisallowedInGuide { verb: "type" }),
        Command::Press { .. } => Err(GuideError::DisallowedInGuide { verb: "press" }),
        Command::HoldKey { .. } => Err(GuideError::DisallowedInGuide { verb: "hold_key" }),
        Command::ReleaseKey { .. } => Err(GuideError::DisallowedInGuide {
            verb: "release_key",
        }),
        Command::ElPress { .. } => Err(GuideError::DisallowedInGuide { verb: "el_press" }),
        Command::ElClick { .. } => Err(GuideError::DisallowedInGuide { verb: "el_click" }),
        Command::ElType { .. } => Err(GuideError::DisallowedInGuide { verb: "el_type" }),
        Command::ElFocus { .. } => Err(GuideError::DisallowedInGuide { verb: "el_focus" }),
        Command::PointPrompt { .. } => Err(GuideError::DisallowedInGuide {
            verb: "point_prompt",
        }),
        Command::Open { .. } => Err(GuideError::DisallowedInGuide { verb: "open" }),
    }
}
