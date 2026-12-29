//! Fail-closed Guide mode allowlist.
//!
//! Guide mode may never execute input-controlling commands — even through
//! parser aliases (`write`, `hover`, `rightclick`, `hotkey`, etc.), `ink `
//! prefixes, mixed case, bullets, or fenced code blocks. Always parse into
//! [`Command`] first and check the canonical variant here via an exhaustive
//! `match` (no wildcard arm, so newly added commands are rejected until
//! explicitly reviewed).

use std::fmt;

use crate::instant::InstantCommand;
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

/// Returns `true` strictly for read-only/annotation instant commands allowed
/// in Guide mode (currently none).
#[must_use]
pub fn is_instant_allowed_in_guide(cmd: &InstantCommand) -> bool {
    check_guide_instant(cmd).is_ok()
}

/// Fail-closed exhaustive Guide-mode check over canonical [`InstantCommand`]
/// variants (no wildcard arm so future variants fail to compile until reviewed).
///
/// Every current [`InstantCommand`] variant sends input, repeats a prior
/// action (`again` / `more`), triggers a browser shortcut, or opens an
/// app/link, so every variant is rejected in Guide mode.
pub fn check_guide_instant(cmd: &InstantCommand) -> Result<(), GuideError> {
    match cmd {
        InstantCommand::Scroll(_) => Err(GuideError::DisallowedInGuide { verb: "scroll" }),
        InstantCommand::Again => Err(GuideError::DisallowedInGuide { verb: "again" }),
        InstantCommand::More => Err(GuideError::DisallowedInGuide { verb: "more" }),
        InstantCommand::NextTab => Err(GuideError::DisallowedInGuide { verb: "next_tab" }),
        InstantCommand::PreviousTab => Err(GuideError::DisallowedInGuide {
            verb: "previous_tab",
        }),
        InstantCommand::ZoomIn => Err(GuideError::DisallowedInGuide { verb: "zoom_in" }),
        InstantCommand::ZoomOut => Err(GuideError::DisallowedInGuide { verb: "zoom_out" }),
        InstantCommand::Press { .. } => Err(GuideError::DisallowedInGuide { verb: "press" }),
        InstantCommand::ClickAtCursor { .. } => Err(GuideError::DisallowedInGuide {
            verb: "click_at_cursor",
        }),
        InstantCommand::Type { .. } => Err(GuideError::DisallowedInGuide { verb: "type" }),
        InstantCommand::Open { .. } => Err(GuideError::DisallowedInGuide { verb: "open" }),
        InstantCommand::BrowserFind => Err(GuideError::DisallowedInGuide {
            verb: "browser_find",
        }),
        InstantCommand::BrowserBack => Err(GuideError::DisallowedInGuide {
            verb: "browser_back",
        }),
        InstantCommand::BrowserForward => Err(GuideError::DisallowedInGuide {
            verb: "browser_forward",
        }),
        InstantCommand::BrowserReload => Err(GuideError::DisallowedInGuide {
            verb: "browser_reload",
        }),
        InstantCommand::BrowserNewTab => Err(GuideError::DisallowedInGuide {
            verb: "browser_new_tab",
        }),
        InstantCommand::BrowserUndo => Err(GuideError::DisallowedInGuide {
            verb: "browser_undo",
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::{GuideError, check_guide_instant, is_instant_allowed_in_guide};
    use crate::instant::{
        InstantCommand, InstantScroll, ScrollAmount, ScrollDirection, parse_instant,
    };
    use crate::keys::parse_key_chord;
    use crate::open::OpenTarget;
    use crate::parser::MouseButton;
    use crate::typed_text::{TypedText, TypedTextSink};

    #[derive(Default)]
    struct Sink {
        recorded: Vec<String>,
    }

    impl TypedTextSink for Sink {
        fn record_typed_text(&mut self, text: &str) {
            self.recorded.push(text.to_owned());
        }
    }

    #[test]
    fn rejects_every_instant_command_variant_exhaustively() {
        let all_variants = [
            (
                InstantCommand::Scroll(InstantScroll {
                    direction: ScrollDirection::Down,
                    amount: ScrollAmount::Default,
                }),
                "scroll",
            ),
            (InstantCommand::Again, "again"),
            (InstantCommand::More, "more"),
            (InstantCommand::NextTab, "next_tab"),
            (InstantCommand::PreviousTab, "previous_tab"),
            (InstantCommand::ZoomIn, "zoom_in"),
            (InstantCommand::ZoomOut, "zoom_out"),
            (
                InstantCommand::Press {
                    keys: parse_key_chord("ctrl+c").expect("chord"),
                },
                "press",
            ),
            (
                InstantCommand::ClickAtCursor {
                    button: MouseButton::Left,
                    count: 1,
                },
                "click_at_cursor",
            ),
            (
                InstantCommand::Type {
                    text: TypedText::new("secret".to_owned()),
                },
                "type",
            ),
            (
                InstantCommand::Open {
                    target: OpenTarget::AppOrFolder("Notepad".to_owned()),
                },
                "open",
            ),
            (InstantCommand::BrowserFind, "browser_find"),
            (InstantCommand::BrowserBack, "browser_back"),
            (InstantCommand::BrowserForward, "browser_forward"),
            (InstantCommand::BrowserReload, "browser_reload"),
            (InstantCommand::BrowserNewTab, "browser_new_tab"),
            (InstantCommand::BrowserUndo, "browser_undo"),
        ];

        for (cmd, expected_verb) in all_variants {
            assert!(!is_instant_allowed_in_guide(&cmd));
            assert_eq!(
                check_guide_instant(&cmd),
                Err(GuideError::DisallowedInGuide {
                    verb: expected_verb
                }),
                "unexpected Guide result for `{expected_verb}`"
            );
        }
    }

    #[test]
    fn rejects_parsed_instant_phrases_in_english_and_spanish() {
        let mut sink = Sink::default();

        // English click, type, press, open, scroll, repeat, tab, zoom, and browser shortcuts.
        let en_cases = [
            "click",
            "double click",
            "right click",
            "type hello world",
            "type \"secret-value\"",
            "press enter",
            "press ctrl+c",
            "open github.com",
            "open Notepad",
            "scroll down",
            "scroll up a bit",
            "scroll down half a page",
            "scroll up 2 pages",
            "scroll down 5",
            "again",
            "a little more",
            "next tab",
            "previous tab",
            "zoom in",
            "zoom out",
            "find",
            "back",
            "go back",
            "forward",
            "go forward",
            "reload",
            "refresh",
            "new tab",
            "undo",
        ];
        for phrase in en_cases {
            let cmd = parse_instant(phrase, Some("chrome.exe"), false, &mut sink)
                .unwrap_or_else(|| panic!("expected instant parse for `{phrase}`"));
            assert!(
                check_guide_instant(&cmd).is_err(),
                "Guide mode MUST reject English instant phrase `{phrase}` ({cmd:?})"
            );
        }
        assert!(sink.recorded.iter().any(|s| s == "secret-value"));

        // Spanish browser shortcuts are parsed on known browsers and must be rejected in Guide mode.
        let es_browser_cases = [
            ("buscar", "browser_find"),
            ("atras", "browser_back"),
            ("atrás", "browser_back"),
            ("adelante", "browser_forward"),
            ("recargar", "browser_reload"),
            ("nueva pestana", "browser_new_tab"),
            ("nueva pestaña", "browser_new_tab"),
            ("deshacer", "browser_undo"),
        ];
        for (phrase, expected_verb) in es_browser_cases {
            let cmd = parse_instant(phrase, Some("msedge.exe"), false, &mut sink)
                .unwrap_or_else(|| panic!("expected Spanish browser parse for `{phrase}`"));
            assert_eq!(
                check_guide_instant(&cmd),
                Err(GuideError::DisallowedInGuide {
                    verb: expected_verb
                }),
                "Guide mode MUST reject Spanish browser shortcut `{phrase}`"
            );
        }

        // Spanish click / type / press / open / scroll phrases are not currently
        // recognized by `parse_instant` (fail closed as None — never allowed in Guide).
        let es_unsupported_cases = [
            "haz clic",
            "clic",
            "doble clic",
            "escribe hola",
            "pulsa enter",
            "abrir notas",
            "desplazar abajo",
            "bajar",
        ];
        for phrase in es_unsupported_cases {
            assert_eq!(
                parse_instant(phrase, Some("chrome.exe"), false, &mut sink),
                None,
                "did not expect `{phrase}` to parse as an instant command"
            );
        }
    }
}
