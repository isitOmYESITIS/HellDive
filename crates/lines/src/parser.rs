use std::fmt;

use crate::typed_text::{TypedText, TypedTextSink};

/// Hard cap on `wait` duration in milliseconds (per specification).
pub const MAX_WAIT_MS: u64 = 10_000;

/// Hard cap on `type` payload length in Unicode scalar values (per specification).
pub const MAX_TYPE_CHARS: usize = 2_000;

/// Hard cap on click repetition count (`xN`).
pub const MAX_CLICK_COUNT: u8 = 10;

/// Hard cap on simultaneous keys in a `press KEY+KEY` chord.
pub const MAX_CHORD_KEYS: usize = 8;

/// Hard cap on buffered bytes in [`LineParser`] for a single line without `\n`.
pub const MAX_LINE_BUFFER_BYTES: usize = 16 * 1024;

/// Mouse button for `click`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

/// Phase 0 core command set (first 10 verbs).
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Move {
        x: f64,
        y: f64,
    },
    Click {
        x: f64,
        y: f64,
        button: MouseButton,
        count: u8,
    },
    Double {
        x: f64,
        y: f64,
    },
    Drag {
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
    },
    Scroll {
        x: f64,
        y: f64,
        dx: f64,
        dy: f64,
    },
    Type {
        text: TypedText,
    },
    Press {
        keys: Vec<String>,
    },
    Wait {
        ms: u64,
    },
    Say {
        text: String,
    },
    Done {
        summary: String,
    },
}

/// Outcome of parsing one line.
#[derive(Debug, Clone, PartialEq)]
pub enum LineOutcome {
    /// Blank or whitespace-only line.
    Empty,
    /// Non-command text that must never be executed.
    Prose,
    /// Valid parsed command.
    Command(Command),
}

/// Non-leaking parse error for command lines.
///
/// No variant stores raw line contents or typed text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseError {
    MissingArgument {
        verb: &'static str,
    },
    UnexpectedTrailingToken {
        verb: &'static str,
    },
    InvalidCoordinate {
        verb: &'static str,
    },
    InvalidClickButton,
    InvalidClickCount,
    InvalidKeyChord,
    InvalidWaitDuration,
    WaitTooLong {
        max_ms: u64,
    },
    MissingOpeningQuote {
        verb: &'static str,
    },
    UnterminatedQuote {
        verb: &'static str,
    },
    InvalidEscape {
        verb: &'static str,
    },
    EmptyText {
        verb: &'static str,
    },
    TextTooLong {
        verb: &'static str,
        max_chars: usize,
    },
    LineTooLong {
        max_bytes: usize,
    },
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingArgument { verb } => write!(f, "missing argument for `{verb}`"),
            Self::UnexpectedTrailingToken { verb } => {
                write!(f, "unexpected trailing token for `{verb}`")
            }
            Self::InvalidCoordinate { verb } => write!(f, "invalid coordinate for `{verb}`"),
            Self::InvalidClickButton => write!(f, "invalid mouse button for `click`"),
            Self::InvalidClickCount => {
                write!(f, "click count must be in 1..={MAX_CLICK_COUNT}")
            }
            Self::InvalidKeyChord => write!(f, "invalid key chord for `press`"),
            Self::InvalidWaitDuration => write!(f, "invalid wait duration in ms"),
            Self::WaitTooLong { max_ms } => write!(f, "wait exceeds limit of {max_ms} ms"),
            Self::MissingOpeningQuote { verb } => {
                write!(f, "expected opening quote for `{verb}`")
            }
            Self::UnterminatedQuote { verb } => write!(f, "unterminated quote for `{verb}`"),
            Self::InvalidEscape { verb } => write!(f, "invalid escape sequence for `{verb}`"),
            Self::EmptyText { verb } => write!(f, "empty text argument for `{verb}`"),
            Self::TextTooLong { verb, max_chars } => {
                write!(f, "text for `{verb}` exceeds limit of {max_chars} chars")
            }
            Self::LineTooLong { max_bytes } => {
                write!(f, "command line exceeds buffer limit of {max_bytes} bytes")
            }
        }
    }
}

impl std::error::Error for ParseError {}

/// Incremental line parser that owns a required [`TypedTextSink`].
///
/// There is intentionally no constructor without a sink so every `type` command
/// is recorded before the caller inspects it.
#[derive(Debug)]
pub struct LineParser<S: TypedTextSink> {
    sink: S,
    buffer: String,
    discarding_long_line: bool,
}

impl<S: TypedTextSink> LineParser<S> {
    /// Creates a new incremental line parser bound to `sink`.
    #[must_use]
    pub fn new(sink: S) -> Self {
        Self {
            sink,
            buffer: String::new(),
            discarding_long_line: false,
        }
    }

    /// Returns a shared reference to the owned [`TypedTextSink`].
    #[must_use]
    pub fn sink(&self) -> &S {
        &self.sink
    }

    /// Returns a mutable reference to the owned [`TypedTextSink`].
    pub fn sink_mut(&mut self) -> &mut S {
        &mut self.sink
    }

    /// Consumes the parser and returns the owned [`TypedTextSink`].
    #[must_use]
    pub fn into_sink(self) -> S {
        self.sink
    }

    /// Feeds a streamed text chunk and yields every completed line outcome.
    pub fn push(&mut self, chunk: &str) -> Vec<Result<LineOutcome, ParseError>> {
        let mut outcomes = Vec::new();
        let mut remaining = chunk;

        while let Some(newline_idx) = remaining.find('\n') {
            let segment = &remaining[..newline_idx];
            remaining = &remaining[newline_idx + 1..];

            if self.discarding_long_line {
                self.discarding_long_line = false;
                continue;
            }

            if self.buffer.len().saturating_add(segment.len()) > MAX_LINE_BUFFER_BYTES {
                self.record_partial_type_from_buffer_and_segment(segment);
                self.buffer.clear();
                outcomes.push(Err(ParseError::LineTooLong {
                    max_bytes: MAX_LINE_BUFFER_BYTES,
                }));
                continue;
            }

            self.buffer.push_str(segment);
            let line = self.buffer.trim_end_matches('\r');
            outcomes.push(parse_line(line, &mut self.sink));
            self.buffer.clear();
        }

        if !remaining.is_empty() && !self.discarding_long_line {
            if self.buffer.len().saturating_add(remaining.len()) > MAX_LINE_BUFFER_BYTES {
                self.record_partial_type_from_buffer_and_segment(remaining);
                self.buffer.clear();
                self.discarding_long_line = true;
                outcomes.push(Err(ParseError::LineTooLong {
                    max_bytes: MAX_LINE_BUFFER_BYTES,
                }));
            } else {
                self.buffer.push_str(remaining);
            }
        }

        outcomes
    }

    /// Flushes any trailing line without a newline at end-of-stream.
    pub fn finish(&mut self) -> Option<Result<LineOutcome, ParseError>> {
        if self.discarding_long_line {
            self.discarding_long_line = false;
            self.buffer.clear();
            return None;
        }

        if self.buffer.is_empty() {
            return None;
        }

        let line = self.buffer.trim_end_matches('\r');
        let result = parse_line(line, &mut self.sink);
        self.buffer.clear();
        Some(result)
    }

    fn record_partial_type_from_buffer_and_segment(&mut self, segment: &str) {
        let mut combined = String::with_capacity(
            self.buffer
                .len()
                .saturating_add(segment.len())
                .min(MAX_LINE_BUFFER_BYTES.saturating_add(64)),
        );
        combined.push_str(&self.buffer);
        combined.push_str(segment);
        let trimmed = combined.trim_start();
        if let Some((verb, rest)) = split_verb(trimmed)
            && verb.eq_ignore_ascii_case("type")
        {
            let rest = rest.trim_start();
            if let Some(after_quote) = rest.strip_prefix('"')
                && !after_quote.is_empty()
            {
                self.sink.record_typed_text(after_quote);
            }
        }
    }
}

/// Parses a single command line, invoking `sink` for every `type` command
/// payload encountered (including rejected quoted payloads so downstream
/// redactors can still scrub them).
pub fn parse_line<S: TypedTextSink + ?Sized>(
    line: &str,
    sink: &mut S,
) -> Result<LineOutcome, ParseError> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Ok(LineOutcome::Empty);
    }

    let (verb_raw, rest) = split_verb(trimmed).unwrap_or((trimmed, ""));
    let verb_lower = verb_raw.to_ascii_lowercase();

    match verb_lower.as_str() {
        "move" => parse_move(rest).map(LineOutcome::Command),
        "click" => parse_click(rest).map(LineOutcome::Command),
        "double" => parse_double(rest).map(LineOutcome::Command),
        "drag" => parse_drag(rest).map(LineOutcome::Command),
        "scroll" => parse_scroll(rest).map(LineOutcome::Command),
        "type" => parse_type(rest, sink).map(LineOutcome::Command),
        "press" => parse_press(rest).map(LineOutcome::Command),
        "wait" => parse_wait(rest).map(LineOutcome::Command),
        "say" => {
            parse_quoted_only(rest, "say").map(|text| LineOutcome::Command(Command::Say { text }))
        }
        "done" => parse_quoted_only(rest, "done")
            .map(|summary| LineOutcome::Command(Command::Done { summary })),
        _ => Ok(LineOutcome::Prose),
    }
}

fn split_verb(input: &str) -> Option<(&str, &str)> {
    let mut parts = input.splitn(2, |c: char| c.is_ascii_whitespace());
    let verb = parts.next()?;
    let rest = parts.next().unwrap_or("");
    Some((verb, rest))
}

fn parse_non_negative_coord(token: Option<&str>, verb: &'static str) -> Result<f64, ParseError> {
    let raw = token.ok_or(ParseError::MissingArgument { verb })?;
    let val = raw
        .parse::<f64>()
        .map_err(|_| ParseError::InvalidCoordinate { verb })?;
    if !val.is_finite() || val < 0.0 {
        return Err(ParseError::InvalidCoordinate { verb });
    }
    Ok(val)
}

fn parse_finite_delta(token: Option<&str>, verb: &'static str) -> Result<f64, ParseError> {
    let raw = token.ok_or(ParseError::MissingArgument { verb })?;
    let val = raw
        .parse::<f64>()
        .map_err(|_| ParseError::InvalidCoordinate { verb })?;
    if !val.is_finite() {
        return Err(ParseError::InvalidCoordinate { verb });
    }
    Ok(val)
}

fn parse_move(rest: &str) -> Result<Command, ParseError> {
    let mut parts = rest.split_ascii_whitespace();
    let x = parse_non_negative_coord(parts.next(), "move")?;
    let y = parse_non_negative_coord(parts.next(), "move")?;
    if parts.next().is_some() {
        return Err(ParseError::UnexpectedTrailingToken { verb: "move" });
    }
    Ok(Command::Move { x, y })
}

fn parse_double(rest: &str) -> Result<Command, ParseError> {
    let mut parts = rest.split_ascii_whitespace();
    let x = parse_non_negative_coord(parts.next(), "double")?;
    let y = parse_non_negative_coord(parts.next(), "double")?;
    if parts.next().is_some() {
        return Err(ParseError::UnexpectedTrailingToken { verb: "double" });
    }
    Ok(Command::Double { x, y })
}

fn parse_drag(rest: &str) -> Result<Command, ParseError> {
    let mut parts = rest.split_ascii_whitespace();
    let x1 = parse_non_negative_coord(parts.next(), "drag")?;
    let y1 = parse_non_negative_coord(parts.next(), "drag")?;
    let x2 = parse_non_negative_coord(parts.next(), "drag")?;
    let y2 = parse_non_negative_coord(parts.next(), "drag")?;
    if parts.next().is_some() {
        return Err(ParseError::UnexpectedTrailingToken { verb: "drag" });
    }
    Ok(Command::Drag { x1, y1, x2, y2 })
}

fn parse_scroll(rest: &str) -> Result<Command, ParseError> {
    let mut parts = rest.split_ascii_whitespace();
    let x = parse_non_negative_coord(parts.next(), "scroll")?;
    let y = parse_non_negative_coord(parts.next(), "scroll")?;
    let dx = parse_finite_delta(parts.next(), "scroll")?;
    let dy = parse_finite_delta(parts.next(), "scroll")?;
    if parts.next().is_some() {
        return Err(ParseError::UnexpectedTrailingToken { verb: "scroll" });
    }
    Ok(Command::Scroll { x, y, dx, dy })
}

fn parse_click(rest: &str) -> Result<Command, ParseError> {
    let mut parts = rest.split_ascii_whitespace();
    let x = parse_non_negative_coord(parts.next(), "click")?;
    let y = parse_non_negative_coord(parts.next(), "click")?;
    let mut button = MouseButton::Left;
    let mut count: u8 = 1;
    let mut seen_button = false;
    let mut seen_count = false;

    for token in parts {
        if let Some(count_str) = token.strip_prefix(['x', 'X']) {
            if seen_count {
                return Err(ParseError::UnexpectedTrailingToken { verb: "click" });
            }
            if count_str.is_empty() || !count_str.bytes().all(|b| b.is_ascii_digit()) {
                return Err(ParseError::InvalidClickCount);
            }
            let parsed = count_str
                .parse::<u8>()
                .map_err(|_| ParseError::InvalidClickCount)?;
            if parsed == 0 || parsed > MAX_CLICK_COUNT {
                return Err(ParseError::InvalidClickCount);
            }
            count = parsed;
            seen_count = true;
        } else if !seen_button && !seen_count {
            button = if token.eq_ignore_ascii_case("left") {
                MouseButton::Left
            } else if token.eq_ignore_ascii_case("right") {
                MouseButton::Right
            } else if token.eq_ignore_ascii_case("middle") {
                MouseButton::Middle
            } else {
                return Err(ParseError::InvalidClickButton);
            };
            seen_button = true;
        } else {
            return Err(ParseError::UnexpectedTrailingToken { verb: "click" });
        }
    }

    Ok(Command::Click {
        x,
        y,
        button,
        count,
    })
}

fn parse_type<S: TypedTextSink + ?Sized>(rest: &str, sink: &mut S) -> Result<Command, ParseError> {
    let (decoded, trailing) = match parse_quoted_string(rest, "type") {
        Ok(parsed) => parsed,
        Err((err, partial)) => {
            if !partial.is_empty() {
                sink.record_typed_text(&partial);
            }
            return Err(err);
        }
    };

    if decoded.is_empty() {
        return Err(ParseError::EmptyText { verb: "type" });
    }

    // Always record typed text with the sink before returning any error so
    // downstream redactors scrub it even if the command is rejected.
    sink.record_typed_text(&decoded);

    if !trailing.trim().is_empty() {
        return Err(ParseError::UnexpectedTrailingToken { verb: "type" });
    }

    if decoded.chars().count() > MAX_TYPE_CHARS {
        return Err(ParseError::TextTooLong {
            verb: "type",
            max_chars: MAX_TYPE_CHARS,
        });
    }

    Ok(Command::Type {
        text: TypedText::new(decoded),
    })
}

fn parse_quoted_only(rest: &str, verb: &'static str) -> Result<String, ParseError> {
    let (decoded, trailing) = parse_quoted_string(rest, verb).map_err(|(err, _)| err)?;
    if !trailing.trim().is_empty() {
        return Err(ParseError::UnexpectedTrailingToken { verb });
    }
    Ok(decoded)
}

fn parse_quoted_string<'a>(
    rest: &'a str,
    verb: &'static str,
) -> Result<(String, &'a str), (ParseError, String)> {
    let trimmed = rest.trim_start();
    if trimmed.is_empty() {
        return Err((ParseError::MissingArgument { verb }, String::new()));
    }
    let Some(content) = trimmed.strip_prefix('"') else {
        return Err((ParseError::MissingOpeningQuote { verb }, String::new()));
    };

    let mut out = String::new();
    let mut chars = content.char_indices();

    while let Some((idx, ch)) = chars.next() {
        match ch {
            '"' => {
                let trailing = &content[idx + ch.len_utf8()..];
                return Ok((out, trailing));
            }
            '\\' => match chars.next() {
                Some((_, '"')) => out.push('"'),
                Some((_, '\\')) => out.push('\\'),
                Some((_, 'n')) => out.push('\n'),
                Some((_, 'r')) => out.push('\r'),
                Some((_, 't')) => out.push('\t'),
                Some((_, other)) => {
                    out.push(other);
                    if let Some((next_idx, _)) = chars.next() {
                        out.push_str(&content[next_idx..]);
                    }
                    return Err((ParseError::InvalidEscape { verb }, out));
                }
                None => return Err((ParseError::UnterminatedQuote { verb }, out)),
            },
            other => out.push(other),
        }
    }

    Err((ParseError::UnterminatedQuote { verb }, out))
}

fn parse_press(rest: &str) -> Result<Command, ParseError> {
    let mut parts = rest.split_ascii_whitespace();
    let chord = parts
        .next()
        .ok_or(ParseError::MissingArgument { verb: "press" })?;
    if parts.next().is_some() {
        return Err(ParseError::UnexpectedTrailingToken { verb: "press" });
    }

    let keys: Vec<String> = chord.split('+').map(str::to_owned).collect();
    if keys.is_empty() || keys.len() > MAX_CHORD_KEYS || keys.iter().any(|key| key.is_empty()) {
        return Err(ParseError::InvalidKeyChord);
    }

    Ok(Command::Press { keys })
}

fn parse_wait(rest: &str) -> Result<Command, ParseError> {
    let mut parts = rest.split_ascii_whitespace();
    let raw = parts
        .next()
        .ok_or(ParseError::MissingArgument { verb: "wait" })?;
    if parts.next().is_some() {
        return Err(ParseError::UnexpectedTrailingToken { verb: "wait" });
    }
    if !raw.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ParseError::InvalidWaitDuration);
    }
    let ms = raw
        .parse::<u64>()
        .map_err(|_| ParseError::InvalidWaitDuration)?;
    if ms > MAX_WAIT_MS {
        return Err(ParseError::WaitTooLong {
            max_ms: MAX_WAIT_MS,
        });
    }
    Ok(Command::Wait { ms })
}

#[cfg(test)]
mod tests {
    use super::{
        Command, LineOutcome, LineParser, MAX_LINE_BUFFER_BYTES, MAX_TYPE_CHARS, MAX_WAIT_MS,
        MouseButton, ParseError, parse_line,
    };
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
    fn parses_all_ten_phase0_verbs() {
        let mut sink = RecordingSink::default();

        assert_eq!(
            parse_line("move 10 20", &mut sink),
            Ok(LineOutcome::Command(Command::Move { x: 10.0, y: 20.0 }))
        );
        assert_eq!(
            parse_line("click 100 200 right x2", &mut sink),
            Ok(LineOutcome::Command(Command::Click {
                x: 100.0,
                y: 200.0,
                button: MouseButton::Right,
                count: 2,
            }))
        );
        assert_eq!(
            parse_line("click 50 60", &mut sink),
            Ok(LineOutcome::Command(Command::Click {
                x: 50.0,
                y: 60.0,
                button: MouseButton::Left,
                count: 1,
            }))
        );
        assert_eq!(
            parse_line("double 12.5 34.5", &mut sink),
            Ok(LineOutcome::Command(Command::Double { x: 12.5, y: 34.5 }))
        );
        assert_eq!(
            parse_line("drag 1 2 3 4", &mut sink),
            Ok(LineOutcome::Command(Command::Drag {
                x1: 1.0,
                y1: 2.0,
                x2: 3.0,
                y2: 4.0,
            }))
        );
        assert_eq!(
            parse_line("scroll 100 200 0 -120", &mut sink),
            Ok(LineOutcome::Command(Command::Scroll {
                x: 100.0,
                y: 200.0,
                dx: 0.0,
                dy: -120.0,
            }))
        );
        let typed = parse_line("type \"hello\\nworld\"", &mut sink).expect("valid type line");
        match typed {
            LineOutcome::Command(Command::Type { text }) => {
                assert_eq!(text.as_str(), "hello\nworld");
                assert_eq!(text.char_count(), 11);
            }
            other => panic!("unexpected outcome: {other:?}"),
        }
        assert_eq!(
            parse_line("press ctrl+shift+t", &mut sink),
            Ok(LineOutcome::Command(Command::Press {
                keys: vec!["ctrl".to_owned(), "shift".to_owned(), "t".to_owned()],
            }))
        );
        assert_eq!(
            parse_line("wait 250", &mut sink),
            Ok(LineOutcome::Command(Command::Wait { ms: 250 }))
        );
        assert_eq!(
            parse_line("say \"Working on it\"", &mut sink),
            Ok(LineOutcome::Command(Command::Say {
                text: "Working on it".to_owned(),
            }))
        );
        assert_eq!(
            parse_line("done \"Finished\"", &mut sink),
            Ok(LineOutcome::Command(Command::Done {
                summary: "Finished".to_owned(),
            }))
        );
        assert_eq!(sink.recorded, vec!["hello\nworld"]);
    }

    #[test]
    fn typed_text_sink_called_for_every_type_command_in_stream() {
        let mut parser = LineParser::new(RecordingSink::default());
        let mut outcomes = parser.push("say \"hi\"\r\ntype \"first");
        assert_eq!(outcomes.len(), 1);
        outcomes.extend(parser.push(" secret\"\ntype \"second\"\n"));
        assert_eq!(outcomes.len(), 3);
        assert!(parser.finish().is_none());

        assert_eq!(parser.sink().recorded, vec!["first secret", "second"]);
    }

    #[test]
    fn command_debug_never_shows_typed_text() {
        let secret = "canary-pw-99817";
        let mut sink = RecordingSink::default();
        let outcome =
            parse_line(&format!("type \"{secret}\""), &mut sink).expect("valid type command");

        let debug_str = format!("{outcome:?}");
        assert!(
            !debug_str.contains(secret),
            "Debug leaked typed text: {debug_str}"
        );
        assert!(debug_str.contains("[typed 15 chars]"));
        assert_eq!(sink.recorded, vec![secret]);
    }

    #[test]
    fn rejected_type_commands_record_payload_and_do_not_leak_in_errors() {
        let secret = "unterminated-secret-42";
        let mut sink = RecordingSink::default();

        let err = parse_line(&format!("type \"{secret}"), &mut sink).expect_err("must fail");
        assert_eq!(err, ParseError::UnterminatedQuote { verb: "type" });
        assert!(!format!("{err:?}").contains(secret));
        assert!(!format!("{err}").contains(secret));
        assert_eq!(sink.recorded, vec![secret]);

        let overlong = "a".repeat(MAX_TYPE_CHARS + 1);
        let err = parse_line(&format!("type \"{overlong}\""), &mut sink).expect_err("must fail");
        assert_eq!(
            err,
            ParseError::TextTooLong {
                verb: "type",
                max_chars: MAX_TYPE_CHARS,
            }
        );
        assert_eq!(sink.recorded.len(), 2);
        assert_eq!(sink.recorded[1].len(), MAX_TYPE_CHARS + 1);

        let err =
            parse_line(&format!("type \"{secret}\" extra"), &mut sink).expect_err("must fail");
        assert_eq!(err, ParseError::UnexpectedTrailingToken { verb: "type" });
        assert_eq!(sink.recorded.len(), 3);
    }

    #[test]
    fn separates_prose_and_empty_lines_from_commands() {
        let mut sink = RecordingSink::default();
        assert_eq!(parse_line("   ", &mut sink), Ok(LineOutcome::Empty));
        assert_eq!(
            parse_line("I will click the button next.", &mut sink),
            Ok(LineOutcome::Prose)
        );
        assert!(sink.recorded.is_empty());
    }

    #[test]
    fn rejects_invalid_arguments_and_limits_without_panicking() {
        let mut sink = RecordingSink::default();
        assert_eq!(
            parse_line("click -1 20", &mut sink),
            Err(ParseError::InvalidCoordinate { verb: "click" })
        );
        assert_eq!(
            parse_line("move NaN 0", &mut sink),
            Err(ParseError::InvalidCoordinate { verb: "move" })
        );
        assert_eq!(
            parse_line("click 10 20 x0", &mut sink),
            Err(ParseError::InvalidClickCount)
        );
        assert_eq!(
            parse_line("click 10 20 side", &mut sink),
            Err(ParseError::InvalidClickButton)
        );
        assert_eq!(
            parse_line("press ctrl+", &mut sink),
            Err(ParseError::InvalidKeyChord)
        );
        assert_eq!(
            parse_line(&format!("wait {}", MAX_WAIT_MS + 1), &mut sink),
            Err(ParseError::WaitTooLong {
                max_ms: MAX_WAIT_MS,
            })
        );
        assert_eq!(
            parse_line("type \"\"", &mut sink),
            Err(ParseError::EmptyText { verb: "type" })
        );
        assert!(sink.recorded.is_empty());
    }

    #[test]
    fn stream_parser_caps_oversized_lines_and_handles_eof() {
        let mut parser = LineParser::new(RecordingSink::default());
        let oversized = format!("type \"{}", "x".repeat(MAX_LINE_BUFFER_BYTES));
        let first = parser.push(&oversized);
        assert_eq!(
            first,
            vec![Err(ParseError::LineTooLong {
                max_bytes: MAX_LINE_BUFFER_BYTES,
            })]
        );
        assert_eq!(parser.sink().recorded.len(), 1);

        // Remainder of discarded line must not run as a new command.
        let tail = parser.push("click 1 2\n");
        assert!(tail.is_empty());

        // Cut-off quote at EOF fails closed with UnterminatedQuote.
        let mut parser2 = LineParser::new(RecordingSink::default());
        assert!(parser2.push("type \"cut-off").is_empty());
        assert_eq!(
            parser2.finish(),
            Some(Err(ParseError::UnterminatedQuote { verb: "type" }))
        );
        assert_eq!(parser2.sink().recorded, vec!["cut-off"]);
    }
}
