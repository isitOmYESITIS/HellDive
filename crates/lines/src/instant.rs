/// Maximum numeric count accepted by the instant `scroll` command.
pub const MAX_INSTANT_SCROLL_COUNT: u32 = 100;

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

#[cfg(test)]
mod tests {
    use super::{
        InstantScroll, MAX_INSTANT_SCROLL_COUNT, ScrollAmount, ScrollDirection,
        parse_instant_scroll,
    };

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
}
