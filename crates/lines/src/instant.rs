use crate::keys::{MappedKey, parse_key_chord};
use crate::open::{OpenTarget, validate_open_target};
use crate::parser::{MAX_TYPE_CHARS, MouseButton};
use crate::typed_text::{TypedText, TypedTextSink};

/// Maximum numeric count accepted by the instant `scroll` command.
pub const MAX_INSTANT_SCROLL_COUNT: u32 = 100;

/// Verified Windows browser executable basenames (lowercase) allowed for
/// browser-only instant shortcuts (`find`, `back`, `forward`, `reload`,
/// `new tab`, `undo`).
pub const KNOWN_BROWSERS: &[&str] = &[
    "chrome.exe",
    "msedge.exe",
    "firefox.exe",
    "brave.exe",
    "vivaldi.exe",
    "opera.exe",
    "arc.exe",
    "zen.exe",
    "tor.exe",
    "mullvadbrowser.exe",
];

/// Scroll direction for the instant zero-model `scroll` command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollDirection {
    Up,
    Down,
}

/// Scroll magnitude for the instant zero-model `scroll` command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollAmount {
    /// Bare `scroll up` / `scroll down` with no explicit magnitude.
    Default,
    /// `scroll up/down a bit`.
    Bit,
    /// `scroll up/down half a page`.
    HalfPage,
    /// `scroll up/down <N>` (where `1 <= N <= MAX_INSTANT_SCROLL_COUNT`).
    Units(u32),
    /// `scroll up/down a page` or `scroll up/down <N> pages`.
    Pages(u32),
}

/// Parsed instant `scroll` command (`scroll up/down [N|a bit|half a page|a page|N pages]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstantScroll {
    pub direction: ScrollDirection,
    pub amount: ScrollAmount,
}

/// Instant zero-model command (~1 ms, no planner call).
///
/// Every instant command must still pass through `helldive-gate` and mode
/// checks before execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstantCommand {
    Scroll(InstantScroll),
    Again,
    More,
    NextTab,
    PreviousTab,
    ZoomIn,
    ZoomOut,
    Press { keys: Vec<MappedKey> },
    ClickAtCursor { button: MouseButton, count: u8 },
    Type { text: TypedText },
    Open { target: OpenTarget },
    BrowserFind,
    BrowserBack,
    BrowserForward,
    BrowserReload,
    BrowserNewTab,
    BrowserUndo,
}

impl InstantCommand {
    /// Returns the Windows key chord associated with built-in shortcut
    /// commands, if any.
    #[must_use]
    pub fn shortcut_keys(&self) -> Option<Vec<MappedKey>> {
        let chord = match self {
            Self::NextTab => "ctrl+tab",
            Self::PreviousTab => "ctrl+shift+tab",
            Self::ZoomIn => "ctrl+=",
            Self::ZoomOut => "ctrl+-",
            Self::BrowserFind => "ctrl+f",
            Self::BrowserBack => "alt+left",
            Self::BrowserForward => "alt+right",
            Self::BrowserReload => "ctrl+r",
            Self::BrowserNewTab => "ctrl+t",
            Self::BrowserUndo => "ctrl+z",
            _ => return None,
        };
        parse_key_chord(chord).ok()
    }
}

/// Returns `true` when `exe` matches a known browser executable basename.
#[must_use]
pub fn is_known_browser(exe: &str) -> bool {
    let base = exe.trim().rsplit(['\\', '/']).next().unwrap_or(exe.trim());
    let lower = base.to_ascii_lowercase();
    KNOWN_BROWSERS
        .iter()
        .any(|known| lower == *known || lower == known.strip_suffix(".exe").unwrap_or(known))
}

/// Parses an instant zero-model utterance, requiring a [`TypedTextSink`] so
/// instant `type ...` payloads are recorded and never leaked.
///
/// Browser-only shortcuts (EN + ES) are returned only when `frontmost_exe`
/// matches [`KNOWN_BROWSERS`].
pub fn parse_instant<S: TypedTextSink + ?Sized>(
    input: &str,
    frontmost_exe: Option<&str>,
    private_mode: bool,
    sink: &mut S,
) -> Option<InstantCommand> {
    let raw_trimmed = input.trim();
    if raw_trimmed.is_empty() {
        return None;
    }

    // Preserve trailing punctuation for unquoted `type ...` utterances (e.g., `type hello!`).
    let mut raw_parts = raw_trimmed.splitn(2, |c: char| c.is_ascii_whitespace());
    if let (Some(verb), Some(rest)) = (raw_parts.next(), raw_parts.next())
        && verb.eq_ignore_ascii_case("type")
    {
        let payload = strip_matching_outer_quotes(rest.trim());
        if payload.is_empty() {
            return None;
        }
        sink.record_typed_text(payload);
        if payload.chars().count() > MAX_TYPE_CHARS {
            return None;
        }
        return Some(InstantCommand::Type {
            text: TypedText::new(payload.to_owned()),
        });
    }

    let trimmed = raw_trimmed.trim_end_matches(['.', '!', '?']).trim();
    if trimmed.is_empty() {
        return None;
    }

    if let Some(scroll) = parse_instant_scroll(trimmed) {
        return Some(InstantCommand::Scroll(scroll));
    }

    let normalized = collapse_lowercase(trimmed);

    if let Some(cmd) = match normalized.as_str() {
        "again" => Some(InstantCommand::Again),
        "a little more" => Some(InstantCommand::More),
        "next tab" => Some(InstantCommand::NextTab),
        "previous tab" | "prev tab" => Some(InstantCommand::PreviousTab),
        "zoom in" => Some(InstantCommand::ZoomIn),
        "zoom out" => Some(InstantCommand::ZoomOut),
        "click" => Some(InstantCommand::ClickAtCursor {
            button: MouseButton::Left,
            count: 1,
        }),
        "double click" => Some(InstantCommand::ClickAtCursor {
            button: MouseButton::Left,
            count: 2,
        }),
        "right click" => Some(InstantCommand::ClickAtCursor {
            button: MouseButton::Right,
            count: 1,
        }),
        _ => None,
    } {
        return Some(cmd);
    }

    // Browser-only shortcuts (EN + ES).
    if frontmost_exe.is_some_and(is_known_browser)
        && let Some(cmd) = match normalized.as_str() {
            "find" | "buscar" => Some(InstantCommand::BrowserFind),
            "back" | "go back" | "atras" | "atrás" => Some(InstantCommand::BrowserBack),
            "forward" | "go forward" | "adelante" => Some(InstantCommand::BrowserForward),
            "reload" | "refresh" | "recargar" => Some(InstantCommand::BrowserReload),
            "new tab" | "nueva pestana" | "nueva pestaña" => Some(InstantCommand::BrowserNewTab),
            "undo" | "deshacer" => Some(InstantCommand::BrowserUndo),
            _ => None,
        }
    {
        return Some(cmd);
    }

    let mut parts = trimmed.splitn(2, |c: char| c.is_ascii_whitespace());
    let verb = parts.next()?;
    let rest = parts.next()?.trim();
    if rest.is_empty() {
        return None;
    }

    if verb.eq_ignore_ascii_case("press") {
        let keys = parse_key_chord(rest).ok()?;
        return Some(InstantCommand::Press { keys });
    }

    if verb.eq_ignore_ascii_case("open") {
        let target_raw = strip_matching_outer_quotes(rest);
        let target = validate_open_target(target_raw, private_mode).ok()?;
        return Some(InstantCommand::Open { target });
    }

    None
}

/// Parses an instant zero-model scroll utterance.
///
/// Returns `None` for anything outside the exact grammar, zero/negative
/// counts, or counts exceeding [`MAX_INSTANT_SCROLL_COUNT`].
#[must_use]
pub fn parse_instant_scroll(input: &str) -> Option<InstantScroll> {
    let trimmed = input.trim().trim_end_matches(['.', '!', '?']).trim();
    let mut parts = trimmed.split_ascii_whitespace();

    let verb = parts.next()?;
    if !verb.eq_ignore_ascii_case("scroll") {
        return None;
    }

    let dir_token = parts.next()?;
    let direction = if dir_token.eq_ignore_ascii_case("up") {
        ScrollDirection::Up
    } else if dir_token.eq_ignore_ascii_case("down") {
        ScrollDirection::Down
    } else {
        return None;
    };

    let amount = match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (None, None, None, None) => ScrollAmount::Default,
        (Some(a), Some(b), None, None)
            if a.eq_ignore_ascii_case("a") && b.eq_ignore_ascii_case("bit") =>
        {
            ScrollAmount::Bit
        }
        (Some(a), Some(b), None, None)
            if a.eq_ignore_ascii_case("a") && b.eq_ignore_ascii_case("page") =>
        {
            ScrollAmount::Pages(1)
        }
        (Some(a), Some(b), Some(c), None)
            if a.eq_ignore_ascii_case("half")
                && b.eq_ignore_ascii_case("a")
                && c.eq_ignore_ascii_case("page") =>
        {
            ScrollAmount::HalfPage
        }
        (Some(n_str), None, None, None) => {
            let n = parse_positive_scroll_count(n_str)?;
            ScrollAmount::Units(n)
        }
        (Some(n_str), Some(unit), None, None)
            if unit.eq_ignore_ascii_case("page") || unit.eq_ignore_ascii_case("pages") =>
        {
            let n = parse_positive_scroll_count(n_str)?;
            ScrollAmount::Pages(n)
        }
        _ => return None,
    };

    Some(InstantScroll { direction, amount })
}

fn parse_positive_scroll_count(token: &str) -> Option<u32> {
    if !token.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let value = token.parse::<u32>().ok()?;
    if value == 0 || value > MAX_INSTANT_SCROLL_COUNT {
        return None;
    }
    Some(value)
}

fn collapse_lowercase(input: &str) -> String {
    input
        .split_whitespace()
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

fn strip_matching_outer_quotes(input: &str) -> &str {
    if let Some(inner) = input.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        return inner;
    }
    if let Some(inner) = input.strip_prefix('“').and_then(|s| s.strip_suffix('”')) {
        return inner;
    }
    if let Some(inner) = input.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
        return inner;
    }
    input
}

#[cfg(test)]
mod tests {
    use super::{
        InstantCommand, InstantScroll, MAX_INSTANT_SCROLL_COUNT, ScrollAmount, ScrollDirection,
        is_known_browser, parse_instant, parse_instant_scroll,
    };
    use crate::open::OpenTarget;
    use crate::parser::MouseButton;
    use crate::typed_text::TypedTextSink;

    #[derive(Default)]
    struct RecordingSink {
        recorded: Vec<String>,
    }

    impl TypedTextSink for RecordingSink {
        fn record_typed_text(&mut self, text: &str) {
            self.recorded.push(text.to_owned());
        }
    }

    #[test]
    fn parses_supported_scroll_phrases() {
        let cases = [
            ("scroll down", ScrollDirection::Down, ScrollAmount::Default),
            ("Scroll UP.", ScrollDirection::Up, ScrollAmount::Default),
            (
                "scroll down a bit",
                ScrollDirection::Down,
                ScrollAmount::Bit,
            ),
            (
                "scroll up half a page",
                ScrollDirection::Up,
                ScrollAmount::HalfPage,
            ),
            (
                "scroll down a page",
                ScrollDirection::Down,
                ScrollAmount::Pages(1),
            ),
            (
                "scroll up 3 pages",
                ScrollDirection::Up,
                ScrollAmount::Pages(3),
            ),
            (
                "scroll down 1 page",
                ScrollDirection::Down,
                ScrollAmount::Pages(1),
            ),
            (
                "scroll down 5",
                ScrollDirection::Down,
                ScrollAmount::Units(5),
            ),
            (
                "scroll   up   100!",
                ScrollDirection::Up,
                ScrollAmount::Units(MAX_INSTANT_SCROLL_COUNT),
            ),
        ];

        for (input, direction, amount) in cases {
            assert_eq!(
                parse_instant_scroll(input),
                Some(InstantScroll { direction, amount }),
                "failed for input: {input}"
            );
        }
    }

    #[test]
    fn rejects_invalid_scroll_phrases() {
        let invalid = [
            "",
            "scroll",
            "scroll left",
            "scroll down 0",
            "scroll down -2",
            "scroll down +2",
            "scroll down 101",
            "scroll down 999999999999999",
            "scroll down 2 pixels",
            "scroll down a bit please",
            "please scroll down",
        ];

        for input in invalid {
            assert_eq!(
                parse_instant_scroll(input),
                None,
                "expected None for input: {input}"
            );
        }
    }

    #[test]
    fn parses_general_instant_commands_and_records_typed_text() {
        let mut sink = RecordingSink::default();

        assert_eq!(
            parse_instant("again", None, false, &mut sink),
            Some(InstantCommand::Again)
        );
        assert_eq!(
            parse_instant("a little more", None, false, &mut sink),
            Some(InstantCommand::More)
        );
        assert_eq!(
            parse_instant("next tab", None, false, &mut sink),
            Some(InstantCommand::NextTab)
        );
        assert_eq!(
            parse_instant("previous tab", None, false, &mut sink),
            Some(InstantCommand::PreviousTab)
        );
        assert_eq!(
            parse_instant("zoom in", None, false, &mut sink),
            Some(InstantCommand::ZoomIn)
        );
        assert_eq!(
            parse_instant("zoom out", None, false, &mut sink),
            Some(InstantCommand::ZoomOut)
        );
        assert_eq!(
            parse_instant("right click", None, false, &mut sink),
            Some(InstantCommand::ClickAtCursor {
                button: MouseButton::Right,
                count: 1,
            })
        );
        assert_eq!(
            parse_instant("open github.com", None, false, &mut sink),
            Some(InstantCommand::Open {
                target: OpenTarget::Url("https://github.com".to_owned()),
            })
        );
        assert_eq!(
            parse_instant("open mailto:a@b.com", None, true, &mut sink),
            None
        );

        let cmd = parse_instant("type \"instant-secret\"", None, false, &mut sink)
            .expect("instant type command");
        assert!(!format!("{cmd:?}").contains("instant-secret"));
        assert_eq!(sink.recorded, vec!["instant-secret"]);

        let punctuated =
            parse_instant("type hello world!", None, false, &mut sink).expect("typed punctuation");
        match punctuated {
            InstantCommand::Type { text } => assert_eq!(text.as_str(), "hello world!"),
            other => panic!("unexpected: {other:?}"),
        }

        let press =
            parse_instant("press cmd+c", None, false, &mut sink).expect("instant press command");
        match press {
            InstantCommand::Press { keys } => {
                assert_eq!(keys[0].canonical, "ctrl");
                assert_eq!(keys[1].canonical, "c");
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn gates_browser_shortcuts_on_known_browsers_en_and_es() {
        let mut sink = RecordingSink::default();

        assert!(is_known_browser(
            "C:\\Program Files\\Google\\Chrome\\chrome.exe"
        ));
        assert!(is_known_browser("msedge.exe"));
        assert!(is_known_browser("MullvadBrowser.exe"));
        assert!(!is_known_browser("notepad.exe"));

        // Non-browser must not match browser-only shortcuts.
        for phrase in [
            "find",
            "back",
            "forward",
            "reload",
            "new tab",
            "undo",
            "buscar",
            "nueva pestaña",
        ] {
            assert_eq!(
                parse_instant(phrase, Some("notepad.exe"), false, &mut sink),
                None,
                "should not match `{phrase}` in notepad"
            );
            assert_eq!(
                parse_instant(phrase, None, false, &mut sink),
                None,
                "should not match `{phrase}` with unknown exe"
            );
        }

        assert_eq!(
            parse_instant("find", Some("chrome.exe"), false, &mut sink),
            Some(InstantCommand::BrowserFind)
        );
        assert_eq!(
            parse_instant("buscar", Some("firefox.exe"), false, &mut sink),
            Some(InstantCommand::BrowserFind)
        );
        assert_eq!(
            parse_instant("atrás", Some("msedge.exe"), false, &mut sink),
            Some(InstantCommand::BrowserBack)
        );
        assert_eq!(
            parse_instant("adelante", Some("brave.exe"), false, &mut sink),
            Some(InstantCommand::BrowserForward)
        );
        assert_eq!(
            parse_instant("recargar", Some("vivaldi.exe"), false, &mut sink),
            Some(InstantCommand::BrowserReload)
        );
        assert_eq!(
            parse_instant("nueva pestaña", Some("zen.exe"), false, &mut sink),
            Some(InstantCommand::BrowserNewTab)
        );
        assert_eq!(
            parse_instant("deshacer", Some("arc.exe"), false, &mut sink),
            Some(InstantCommand::BrowserUndo)
        );
        assert_eq!(
            InstantCommand::BrowserNewTab
                .shortcut_keys()
                .expect("shortcut")[0]
                .canonical,
            "ctrl"
        );
    }
}
