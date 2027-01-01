use std::fmt;

use crate::coords::MIN_COPY_PX;
use crate::draw::{DrawCommand, is_draw_verb, parse_draw_command};
use crate::keys::{KeyError, MappedKey, parse_key_chord, parse_single_key};
use crate::open::{OpenError, OpenTarget, validate_open_target};
use crate::typed_text::{RedactedSource, TypedText, TypedTextSink};

/// Hard cap on `wait` duration in milliseconds (per specification).
pub const MAX_WAIT_MS: u64 = 10_000;

/// Hard cap on `type` payload length in Unicode scalar values (per specification).
pub const MAX_TYPE_CHARS: usize = 2_000;

/// Stricter per-line `type` cap enforced by the Drive paced-typing executor.
pub const DRIVE_MAX_TYPE_CHARS: usize = 1_000;

/// Hard cap on pointer-lane `point "description"` prompt length.
pub const MAX_POINT_CHARS: usize = 200;

/// Hard cap on Guide `point` label length.
pub const MAX_LABEL_CHARS: usize = 120;

/// Hard cap on UIA element reference ID (`#N`).
pub const MAX_ELEMENT_ID: u32 = 100_000;

/// Hard cap on click repetition count (`xN`).
pub const MAX_CLICK_COUNT: u8 = 10;

/// Hard cap on simultaneous keys in a `press KEY+KEY` chord.
pub const MAX_CHORD_KEYS: usize = 8;

/// Hard cap on buffered bytes in [`LineParser`] for a single line without `\n`.
pub const MAX_LINE_BUFFER_BYTES: usize = 16 * 1024;

/// Mouse button for `click` and `hold mouse`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

/// Sub-action for `task add|activate|done`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskAction {
    Add(String),
    Activate(Option<String>),
    Done(Option<String>),
}

/// Parsed command paired with a redacted copy of the raw source line.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedLine {
    pub command: Command,
    pub source: RedactedSource,
}

/// Phase 1 non-draw command set.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    // Pointer commands.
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
    HoldMouse {
        button: MouseButton,
    },
    ReleaseMouse,
    Inspect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    },

    // Clipboard screenshot crop.
    Copy {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    },

    // Keyboard & timing.
    Type {
        text: TypedText,
    },
    Press {
        keys: Vec<MappedKey>,
    },
    HoldKey {
        key: MappedKey,
    },
    ReleaseKey {
        key: MappedKey,
    },
    Wait {
        ms: u64,
    },

    // UIA element references (#N).
    ElPress {
        id: u32,
    },
    ElClick {
        id: u32,
    },
    ElType {
        id: u32,
        text: TypedText,
    },
    ElFocus {
        id: u32,
    },
    ElPoint {
        id: u32,
        label: Option<String>,
    },

    // Guide show-only & pointer lane.
    PointAt {
        x: f64,
        y: f64,
        label: Option<String>,
    },
    PointPrompt {
        prompt: String,
    },

    // Meta / task / apps & links.
    Say {
        text: String,
    },
    Done {
        summary: String,
    },
    Task {
        action: TaskAction,
    },
    Note {
        text: String,
    },
    Open {
        target: OpenTarget,
    },

    // Guide-mode 14-primitive drawing & annotation commands.
    Draw(DrawCommand),
}

/// Outcome of parsing one line.
#[derive(Debug, Clone, PartialEq)]
pub enum LineOutcome {
    /// Blank or whitespace-only line.
    Empty,
    /// Markdown code-fence marker line (`` ``` `` or `` ```lang ``).
    /// Subsequent lines inside the fence are still parsed normally.
    FenceMarker,
    /// Non-command text that must never be executed.
    Prose,
    /// Valid parsed command paired with its redacted source text.
    Command(ParsedLine),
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
    InvalidDimension {
        verb: &'static str,
    },
    CopyTooSmall {
        min_px: u32,
    },
    InvalidClickButton,
    InvalidClickCount,
    InvalidElementId,
    InvalidKey(KeyError),
    InvalidWaitDuration,
    WaitTooLong {
        max_ms: u64,
    },
    InvalidTaskSubcommand,
    InvalidOpen(OpenError),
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
    InvalidDrawVerb,
    InvalidDrawId,
    InvalidDrawOption {
        verb: &'static str,
    },
    InvalidDrawPointCount {
        verb: &'static str,
        min: usize,
        max: usize,
    },
    InvalidStepNumber,
    ControlCharInDrawText {
        verb: &'static str,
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
            Self::InvalidDimension { verb } => write!(f, "invalid width/height for `{verb}`"),
            Self::CopyTooSmall { min_px } => {
                write!(f, "copy region must be at least {min_px}x{min_px} px")
            }
            Self::InvalidClickButton => write!(f, "invalid mouse button"),
            Self::InvalidClickCount => write!(f, "click count must be in 1..={MAX_CLICK_COUNT}"),
            Self::InvalidElementId => {
                write!(f, "element id must be #N with 1 <= N <= {MAX_ELEMENT_ID}")
            }
            Self::InvalidKey(err) => write!(f, "{err}"),
            Self::InvalidWaitDuration => write!(f, "invalid wait duration in ms"),
            Self::WaitTooLong { max_ms } => write!(f, "wait exceeds limit of {max_ms} ms"),
            Self::InvalidTaskSubcommand => {
                write!(f, "task subcommand must be `add`, `activate`, or `done`")
            }
            Self::InvalidOpen(err) => write!(f, "{err}"),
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
            Self::InvalidDrawVerb => write!(f, "invalid draw verb"),
            Self::InvalidDrawId => {
                write!(f, "draw @id must match [A-Za-z0-9_-]{{1,24}}")
            }
            Self::InvalidDrawOption { verb } => {
                write!(f, "invalid option for draw command `{verb}`")
            }
            Self::InvalidDrawPointCount { verb, min, max } => {
                write!(
                    f,
                    "draw command `{verb}` requires {min}..={max} points/deltas"
                )
            }
            Self::InvalidStepNumber => write!(f, "step number must be in 1..=99"),
            Self::ControlCharInDrawText { verb } => {
                write!(f, "draw command `{verb}` text contains control characters")
            }
        }
    }
}

impl std::error::Error for ParseError {}

/// Incremental lenient line parser that owns a required [`TypedTextSink`].
///
/// There is intentionally no constructor without a sink so every `type` /
/// `write` command is recorded before the caller inspects it. Code-fence
/// marker lines (` ``` `) are ignored individually; lines inside fences are
/// still parsed normally.
#[derive(Debug)]
pub struct LineParser<S: TypedTextSink> {
    sink: S,
    buffer: String,
    discarding_long_line: bool,
    private_mode: bool,
}

impl<S: TypedTextSink> LineParser<S> {
    /// Creates a new incremental line parser bound to `sink`.
    #[must_use]
    pub fn new(sink: S) -> Self {
        Self::with_private_mode(sink, false)
    }

    /// Creates a new incremental line parser with explicit Private-mode rules
    /// (for example blocking `mailto:` targets inside `open`).
    #[must_use]
    pub fn with_private_mode(sink: S, private_mode: bool) -> Self {
        Self {
            sink,
            buffer: String::new(),
            discarding_long_line: false,
            private_mode,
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
            outcomes.push(parse_line_with_options(
                line,
                &mut self.sink,
                self.private_mode,
            ));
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
        let result = parse_line_with_options(line, &mut self.sink, self.private_mode);
        self.buffer.clear();
        Some(result)
    }

    fn record_partial_type_from_buffer_and_segment(&mut self, segment: &str) {
        let cap = MAX_LINE_BUFFER_BYTES.saturating_add(64);
        let mut combined =
            String::with_capacity(self.buffer.len().saturating_add(segment.len()).min(cap));
        push_bounded_utf8(&mut combined, &self.buffer, cap);
        push_bounded_utf8(&mut combined, segment, cap);

        let cleaned = preprocess_line(&combined);
        let Some((verb, rest)) = split_verb_or_paren(&cleaned) else {
            return;
        };
        let lower = verb.to_ascii_lowercase();
        if lower != "type" && lower != "write" {
            return;
        }

        let mut after = rest.trim_start();
        if after.starts_with('#')
            && let Some((_id, tail)) = split_verb(after)
        {
            after = tail.trim_start().trim_start_matches(',').trim_start();
        }
        record_quoted_payload_if_present(after, &mut self.sink);
    }
}

fn push_bounded_utf8(dst: &mut String, src: &str, max_bytes: usize) {
    let remaining = max_bytes.saturating_sub(dst.len());
    if remaining == 0 {
        return;
    }
    if src.len() <= remaining {
        dst.push_str(src);
        return;
    }
    let mut end = remaining;
    while end > 0 && !src.is_char_boundary(end) {
        end -= 1;
    }
    dst.push_str(&src[..end]);
}

fn split_verb_or_paren(input: &str) -> Option<(&str, &str)> {
    let idx = input.find(|c: char| c.is_ascii_whitespace() || c == '(')?;
    let verb = &input[..idx];
    let rest = &input[idx + input[idx..].chars().next()?.len_utf8()..];
    Some((verb, rest))
}

fn record_quoted_payload_if_present<S: TypedTextSink + ?Sized>(rest: &str, sink: &mut S) {
    let payload = match parse_quoted_string(rest, "type") {
        Ok((decoded, _)) => decoded,
        Err((_, partial)) => partial,
    };
    if !payload.is_empty() {
        sink.record_typed_text(&payload);
    }
}

/// Parses a single line leniently, invoking `sink` for every `type` / `write`
/// payload encountered (including rejected quoted payloads so downstream
/// redactors can still scrub them).
pub fn parse_line<S: TypedTextSink + ?Sized>(
    line: &str,
    sink: &mut S,
) -> Result<LineOutcome, ParseError> {
    parse_line_with_options(line, sink, false)
}

/// Parses a single line leniently with explicit `private_mode` enforcement.
pub fn parse_line_with_options<S: TypedTextSink + ?Sized>(
    line: &str,
    sink: &mut S,
    private_mode: bool,
) -> Result<LineOutcome, ParseError> {
    let raw_trimmed = line.trim();
    if raw_trimmed.is_empty() {
        return Ok(LineOutcome::Empty);
    }

    if raw_trimmed.starts_with("```") {
        return Ok(LineOutcome::FenceMarker);
    }

    let cleaned = preprocess_line(raw_trimmed);
    if cleaned.is_empty() {
        return Ok(LineOutcome::Empty);
    }

    let (verb_raw, rest_raw) = split_verb(&cleaned).unwrap_or((cleaned.as_str(), ""));
    let verb_lower = verb_raw.to_ascii_lowercase();
    let rest_uncomma = replace_commas_outside_quotes(rest_raw);
    let rest = rest_uncomma.as_str();

    let parsed = match verb_lower.as_str() {
        "move" | "hover" | "mouse_move" | "mousemove" => {
            parse_move(rest).map(|cmd| (cmd, RedactedSource::raw(raw_trimmed)))
        }
        "click" => parse_click_or_el_click(rest, MouseButton::Left)
            .map(|cmd| (cmd, RedactedSource::raw(raw_trimmed))),
        "rightclick" | "right_click" => parse_click_or_el_click(rest, MouseButton::Right)
            .map(|cmd| (cmd, RedactedSource::raw(raw_trimmed))),
        "double" | "doubleclick" | "double_click" => {
            parse_double(rest).map(|cmd| (cmd, RedactedSource::raw(raw_trimmed)))
        }
        "drag" => parse_drag(rest).map(|cmd| (cmd, RedactedSource::raw(raw_trimmed))),
        "scroll" => parse_scroll(rest).map(|cmd| (cmd, RedactedSource::raw(raw_trimmed))),
        "hold" => parse_hold(rest).map(|cmd| (cmd, RedactedSource::raw(raw_trimmed))),
        "release" => parse_release(rest).map(|cmd| (cmd, RedactedSource::raw(raw_trimmed))),
        "inspect" => parse_inspect(rest).map(|cmd| (cmd, RedactedSource::raw(raw_trimmed))),
        "copy" => parse_copy(rest).map(|cmd| (cmd, RedactedSource::raw(raw_trimmed))),
        "type" | "write" => parse_type_or_el_type(rest, &verb_lower, sink),
        "press" | "key" | "hotkey" | "keypress" => {
            parse_press_or_el_press(rest).map(|cmd| (cmd, RedactedSource::raw(raw_trimmed)))
        }
        "focus" => parse_focus(rest).map(|cmd| (cmd, RedactedSource::raw(raw_trimmed))),
        "point" => parse_point(rest).map(|cmd| (cmd, RedactedSource::raw(raw_trimmed))),
        "wait" | "sleep" => parse_wait(rest).map(|cmd| (cmd, RedactedSource::raw(raw_trimmed))),
        "say" => parse_quoted_only(rest, "say", false)
            .map(|text| (Command::Say { text }, RedactedSource::raw(raw_trimmed))),
        "done" | "finish" => parse_quoted_only(rest, "done", false)
            .map(|summary| (Command::Done { summary }, RedactedSource::raw(raw_trimmed))),
        "task" => parse_task(rest).map(|cmd| (cmd, RedactedSource::raw(raw_trimmed))),
        "note" => parse_quoted_only(rest, "note", true)
            .map(|text| (Command::Note { text }, RedactedSource::raw(raw_trimmed))),
        "open" => parse_open(rest, private_mode).map(|cmd| (cmd, RedactedSource::raw(raw_trimmed))),
        "ink" => {
            let (sub_raw, sub_rest) = split_verb(rest.trim_start()).unwrap_or(("", ""));
            let sub_lower = sub_raw.to_ascii_lowercase();
            if !is_draw_verb(&sub_lower) {
                return Err(ParseError::InvalidDrawVerb);
            }
            parse_draw_command(&sub_lower, sub_rest)
                .map(|draw_cmd| (Command::Draw(draw_cmd), RedactedSource::raw(raw_trimmed)))
        }
        v if is_draw_verb(v) => parse_draw_command(v, rest)
            .map(|draw_cmd| (Command::Draw(draw_cmd), RedactedSource::raw(raw_trimmed))),
        _ => return Ok(LineOutcome::Prose),
    };

    parsed.map(|(command, source)| LineOutcome::Command(ParsedLine { command, source }))
}

fn preprocess_line(input: &str) -> String {
    let mut s = input.trim();
    s = strip_leading_list_marker(s);
    s = strip_surrounding_inline_backticks(s);

    if let Some(unwrapped) = unwrap_call_syntax(s) {
        return unwrapped;
    }

    s.to_owned()
}

fn strip_leading_list_marker(input: &str) -> &str {
    for prefix in ["- ", "* ", "• ", "> "] {
        if let Some(rest) = input.strip_prefix(prefix) {
            return rest.trim_start();
        }
    }

    // Numbered list markers like `1. ` or `12) `.
    let bytes = input.as_bytes();
    let mut idx = 0;
    while idx < bytes.len() && bytes[idx].is_ascii_digit() {
        idx += 1;
    }
    if idx > 0
        && idx + 1 < bytes.len()
        && matches!(bytes[idx], b'.' | b')')
        && bytes[idx + 1].is_ascii_whitespace()
    {
        return input[idx + 1..].trim_start();
    }

    input
}

fn strip_surrounding_inline_backticks(input: &str) -> &str {
    if input.len() >= 2
        && !input.starts_with("```")
        && let Some(inner) = input.strip_prefix('`').and_then(|s| s.strip_suffix('`'))
    {
        return inner.trim();
    }
    input
}

fn unwrap_call_syntax(input: &str) -> Option<String> {
    let open_idx = input.find('(')?;
    let verb = &input[..open_idx];
    if verb.is_empty() || !verb.bytes().all(|b| b.is_ascii_alphabetic() || b == b'_') {
        return None;
    }

    let trimmed = input.trim_end();
    if !trimmed.ends_with(')') {
        return None;
    }

    let args = &trimmed[open_idx + 1..trimmed.len() - 1];
    Some(format!("{verb} {args}"))
}

fn replace_commas_outside_quotes(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut close_quote: Option<char> = None;
    let mut escaped = false;

    for ch in input.chars() {
        if let Some(end) = close_quote {
            out.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == end || (end == '”' && ch == '"') || (end == '’' && ch == '\'') {
                close_quote = None;
            }
        } else if matches!(ch, '"' | '“' | '\'' | '‘') {
            close_quote = Some(matching_closing_quote(ch));
            out.push(ch);
        } else if ch == ',' {
            out.push(' ');
        } else {
            out.push(ch);
        }
    }

    out
}

fn matching_closing_quote(open: char) -> char {
    match open {
        '“' => '”',
        '‘' => '’',
        other => other,
    }
}

pub(crate) fn split_verb(input: &str) -> Option<(&str, &str)> {
    let mut parts = input.splitn(2, |c: char| c.is_ascii_whitespace());
    let verb = parts.next()?;
    let rest = parts.next().unwrap_or("");
    Some((verb, rest))
}

pub(crate) fn parse_non_negative_coord(
    token: Option<&str>,
    verb: &'static str,
) -> Result<f64, ParseError> {
    let raw = token.ok_or(ParseError::MissingArgument { verb })?;
    let val = raw
        .parse::<f64>()
        .map_err(|_| ParseError::InvalidCoordinate { verb })?;
    if !val.is_finite() || val < 0.0 {
        return Err(ParseError::InvalidCoordinate { verb });
    }
    Ok(val)
}

pub(crate) fn parse_positive_dim(
    token: Option<&str>,
    verb: &'static str,
) -> Result<f64, ParseError> {
    let raw = token.ok_or(ParseError::MissingArgument { verb })?;
    let val = raw
        .parse::<f64>()
        .map_err(|_| ParseError::InvalidDimension { verb })?;
    if !val.is_finite() || val <= 0.0 {
        return Err(ParseError::InvalidDimension { verb });
    }
    Ok(val)
}

pub(crate) fn parse_finite_delta(
    token: Option<&str>,
    verb: &'static str,
) -> Result<f64, ParseError> {
    let raw = token.ok_or(ParseError::MissingArgument { verb })?;
    let val = raw
        .parse::<f64>()
        .map_err(|_| ParseError::InvalidCoordinate { verb })?;
    if !val.is_finite() {
        return Err(ParseError::InvalidCoordinate { verb });
    }
    Ok(val)
}

fn parse_element_id(token: &str) -> Result<u32, ParseError> {
    let num_str = token
        .strip_prefix('#')
        .ok_or(ParseError::InvalidElementId)?;
    if num_str.is_empty() || !num_str.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ParseError::InvalidElementId);
    }
    let id = num_str
        .parse::<u32>()
        .map_err(|_| ParseError::InvalidElementId)?;
    if id == 0 || id > MAX_ELEMENT_ID {
        return Err(ParseError::InvalidElementId);
    }
    Ok(id)
}

fn parse_mouse_button(token: &str) -> Result<MouseButton, ParseError> {
    if token.eq_ignore_ascii_case("left") {
        Ok(MouseButton::Left)
    } else if token.eq_ignore_ascii_case("right") {
        Ok(MouseButton::Right)
    } else if token.eq_ignore_ascii_case("middle") {
        Ok(MouseButton::Middle)
    } else {
        Err(ParseError::InvalidClickButton)
    }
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

fn parse_click_or_el_click(rest: &str, default_button: MouseButton) -> Result<Command, ParseError> {
    let trimmed = rest.trim_start();
    if trimmed.starts_with('#') {
        let mut parts = trimmed.split_ascii_whitespace();
        let id = parse_element_id(
            parts
                .next()
                .ok_or(ParseError::MissingArgument { verb: "click" })?,
        )?;
        if parts.next().is_some() {
            return Err(ParseError::UnexpectedTrailingToken { verb: "click" });
        }
        return Ok(Command::ElClick { id });
    }

    let mut parts = trimmed.split_ascii_whitespace();
    let x = parse_non_negative_coord(parts.next(), "click")?;
    let y = parse_non_negative_coord(parts.next(), "click")?;
    let mut button = default_button;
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
            button = parse_mouse_button(token)?;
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

fn parse_hold(rest: &str) -> Result<Command, ParseError> {
    let mut parts = rest.split_ascii_whitespace();
    let first = parts
        .next()
        .ok_or(ParseError::MissingArgument { verb: "hold" })?;

    if first.eq_ignore_ascii_case("mouse") {
        let button = match parts.next() {
            Some(btn) => parse_mouse_button(btn)?,
            None => MouseButton::Left,
        };
        if parts.next().is_some() {
            return Err(ParseError::UnexpectedTrailingToken { verb: "hold" });
        }
        return Ok(Command::HoldMouse { button });
    }

    if parts.next().is_some() {
        return Err(ParseError::UnexpectedTrailingToken { verb: "hold" });
    }
    let key = parse_single_key(first).map_err(ParseError::InvalidKey)?;
    Ok(Command::HoldKey { key })
}

fn parse_release(rest: &str) -> Result<Command, ParseError> {
    let mut parts = rest.split_ascii_whitespace();
    let first = parts
        .next()
        .ok_or(ParseError::MissingArgument { verb: "release" })?;
    if parts.next().is_some() {
        return Err(ParseError::UnexpectedTrailingToken { verb: "release" });
    }

    if first.eq_ignore_ascii_case("mouse") {
        return Ok(Command::ReleaseMouse);
    }

    let key = parse_single_key(first).map_err(ParseError::InvalidKey)?;
    Ok(Command::ReleaseKey { key })
}

fn parse_inspect(rest: &str) -> Result<Command, ParseError> {
    let mut parts = rest.split_ascii_whitespace();
    let x = parse_non_negative_coord(parts.next(), "inspect")?;
    let y = parse_non_negative_coord(parts.next(), "inspect")?;
    let w = parse_positive_dim(parts.next(), "inspect")?;
    let h = parse_positive_dim(parts.next(), "inspect")?;
    if parts.next().is_some() {
        return Err(ParseError::UnexpectedTrailingToken { verb: "inspect" });
    }
    Ok(Command::Inspect { x, y, w, h })
}

fn parse_copy(rest: &str) -> Result<Command, ParseError> {
    let mut parts = rest.split_ascii_whitespace();
    let x = parse_non_negative_coord(parts.next(), "copy")?;
    let y = parse_non_negative_coord(parts.next(), "copy")?;
    let w = parse_positive_dim(parts.next(), "copy")?;
    let h = parse_positive_dim(parts.next(), "copy")?;
    if parts.next().is_some() {
        return Err(ParseError::UnexpectedTrailingToken { verb: "copy" });
    }
    if w < MIN_COPY_PX || h < MIN_COPY_PX {
        return Err(ParseError::CopyTooSmall {
            min_px: MIN_COPY_PX as u32,
        });
    }
    Ok(Command::Copy { x, y, w, h })
}

fn parse_type_or_el_type<S: TypedTextSink + ?Sized>(
    rest: &str,
    verb_lower: &str,
    sink: &mut S,
) -> Result<(Command, RedactedSource), ParseError> {
    let trimmed = rest.trim_start();
    let (element_id, payload_rest) = if trimmed.starts_with('#') {
        let (id_tok, tail) = split_verb(trimmed).unwrap_or((trimmed, ""));
        let id = match parse_element_id(id_tok) {
            Ok(id) => id,
            Err(err) => {
                record_quoted_payload_if_present(tail, sink);
                return Err(err);
            }
        };
        (Some(id), tail)
    } else {
        (None, trimmed)
    };

    let (decoded, trailing) = match parse_quoted_string(payload_rest, "type") {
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

    let char_count = decoded.chars().count();
    if char_count > MAX_TYPE_CHARS {
        return Err(ParseError::TextTooLong {
            verb: "type",
            max_chars: MAX_TYPE_CHARS,
        });
    }

    let source = RedactedSource::redacted_type(verb_lower, element_id, char_count);
    let text = TypedText::new(decoded);
    let cmd = match element_id {
        Some(id) => Command::ElType { id, text },
        None => Command::Type { text },
    };

    Ok((cmd, source))
}

fn parse_press_or_el_press(rest: &str) -> Result<Command, ParseError> {
    let mut parts = rest.split_ascii_whitespace();
    let token = parts
        .next()
        .ok_or(ParseError::MissingArgument { verb: "press" })?;
    if parts.next().is_some() {
        return Err(ParseError::UnexpectedTrailingToken { verb: "press" });
    }

    if token.starts_with('#') {
        let id = parse_element_id(token)?;
        return Ok(Command::ElPress { id });
    }

    let keys = parse_key_chord(token).map_err(ParseError::InvalidKey)?;
    Ok(Command::Press { keys })
}

fn parse_focus(rest: &str) -> Result<Command, ParseError> {
    let mut parts = rest.split_ascii_whitespace();
    let token = parts
        .next()
        .ok_or(ParseError::MissingArgument { verb: "focus" })?;
    if parts.next().is_some() {
        return Err(ParseError::UnexpectedTrailingToken { verb: "focus" });
    }
    let id = parse_element_id(token)?;
    Ok(Command::ElFocus { id })
}

fn parse_point(rest: &str) -> Result<Command, ParseError> {
    let trimmed = rest.trim_start();
    if trimmed.is_empty() {
        return Err(ParseError::MissingArgument { verb: "point" });
    }

    // Pointer-lane form: `point "Click the Apply button"`.
    if trimmed
        .chars()
        .next()
        .is_some_and(|ch| matches!(ch, '"' | '“' | '\'' | '‘'))
    {
        let prompt = parse_quoted_only(trimmed, "point", true)?;
        if prompt.chars().count() > MAX_POINT_CHARS {
            return Err(ParseError::TextTooLong {
                verb: "point",
                max_chars: MAX_POINT_CHARS,
            });
        }
        return Ok(Command::PointPrompt { prompt });
    }

    // Element-ref form: `point #N ["label"]`.
    if trimmed.starts_with('#') {
        let (id_tok, tail) = split_verb(trimmed).unwrap_or((trimmed, ""));
        let id = parse_element_id(id_tok)?;
        let label = parse_optional_label(tail)?;
        return Ok(Command::ElPoint { id, label });
    }

    // Coordinate form: `point X Y ["label"]`.
    let (x_tok, after_x) = split_verb(trimmed).unwrap_or((trimmed, ""));
    let x = parse_non_negative_coord(Some(x_tok), "point")?;
    let after_x_trimmed = after_x.trim_start();
    if after_x_trimmed.is_empty() {
        return Err(ParseError::MissingArgument { verb: "point" });
    }
    let (y_tok, after_y) = split_verb(after_x_trimmed).unwrap_or((after_x_trimmed, ""));
    let y = parse_non_negative_coord(Some(y_tok), "point")?;
    let label = parse_optional_label(after_y)?;
    Ok(Command::PointAt { x, y, label })
}

fn parse_optional_label(tail: &str) -> Result<Option<String>, ParseError> {
    let trimmed = tail.trim_start();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let label = parse_quoted_only(trimmed, "point", true)?;
    if label.chars().count() > MAX_LABEL_CHARS {
        return Err(ParseError::TextTooLong {
            verb: "point",
            max_chars: MAX_LABEL_CHARS,
        });
    }
    Ok(Some(label))
}

fn parse_task(rest: &str) -> Result<Command, ParseError> {
    let trimmed = rest.trim_start();
    let (sub_raw, tail) = split_verb(trimmed).unwrap_or((trimmed, ""));
    if sub_raw.is_empty() {
        return Err(ParseError::MissingArgument { verb: "task" });
    }
    let tail_trimmed = tail.trim();

    let action = match sub_raw.to_ascii_lowercase().as_str() {
        "add" => {
            let text = parse_quoted_or_rest(tail_trimmed, "task", true)?
                .ok_or(ParseError::MissingArgument { verb: "task" })?;
            TaskAction::Add(text)
        }
        "activate" => {
            let text = parse_quoted_or_rest(tail_trimmed, "task", false)?;
            TaskAction::Activate(text)
        }
        "done" => {
            let text = parse_quoted_or_rest(tail_trimmed, "task", false)?;
            TaskAction::Done(text)
        }
        _ => return Err(ParseError::InvalidTaskSubcommand),
    };

    Ok(Command::Task { action })
}

fn parse_quoted_or_rest(
    tail: &str,
    verb: &'static str,
    require_non_empty: bool,
) -> Result<Option<String>, ParseError> {
    if tail.is_empty() {
        return if require_non_empty {
            Err(ParseError::MissingArgument { verb })
        } else {
            Ok(None)
        };
    }

    if tail
        .chars()
        .next()
        .is_some_and(|ch| matches!(ch, '"' | '“' | '\'' | '‘'))
    {
        return parse_quoted_only(tail, verb, require_non_empty).map(Some);
    }

    Ok(Some(tail.to_owned()))
}

fn parse_open(rest: &str, private_mode: bool) -> Result<Command, ParseError> {
    let raw = parse_quoted_only(rest, "open", true)?;
    let target = validate_open_target(&raw, private_mode).map_err(ParseError::InvalidOpen)?;
    Ok(Command::Open { target })
}

fn parse_quoted_only(
    rest: &str,
    verb: &'static str,
    require_non_empty: bool,
) -> Result<String, ParseError> {
    let (decoded, trailing) = parse_quoted_string(rest, verb).map_err(|(err, _)| err)?;
    if !trailing.trim().is_empty() {
        return Err(ParseError::UnexpectedTrailingToken { verb });
    }
    if require_non_empty && decoded.is_empty() {
        return Err(ParseError::EmptyText { verb });
    }
    Ok(decoded)
}

pub(crate) fn parse_quoted_string<'a>(
    rest: &'a str,
    verb: &'static str,
) -> Result<(String, &'a str), (ParseError, String)> {
    let trimmed = rest.trim_start();
    let Some(open_char) = trimmed.chars().next() else {
        return Err((ParseError::MissingArgument { verb }, String::new()));
    };
    if !matches!(open_char, '"' | '“' | '\'' | '‘') {
        return Err((ParseError::MissingOpeningQuote { verb }, String::new()));
    }

    let close_char = matching_closing_quote(open_char);
    let content = &trimmed[open_char.len_utf8()..];
    let mut out = String::new();
    let mut chars = content.char_indices();
    let mut saw_invalid_escape = false;

    while let Some((idx, ch)) = chars.next() {
        if ch == close_char || (close_char == '”' && ch == '"') || (close_char == '’' && ch == '\'')
        {
            if saw_invalid_escape {
                return Err((ParseError::InvalidEscape { verb }, out));
            }
            let trailing = &content[idx + ch.len_utf8()..];
            return Ok((out, trailing));
        }

        if ch == '\\' {
            match chars.next() {
                Some((_, '"')) => out.push('"'),
                Some((_, '\'')) => out.push('\''),
                Some((_, '\\')) => out.push('\\'),
                Some((_, 'n')) => out.push('\n'),
                Some((_, 'r')) => out.push('\r'),
                Some((_, 't')) => out.push('\t'),
                Some((_, other)) => {
                    // Preserve the backslash and literal char, then continue to
                    // the closing quote so trailing tokens are never included.
                    saw_invalid_escape = true;
                    out.push('\\');
                    out.push(other);
                }
                None => {
                    return Err((
                        if saw_invalid_escape {
                            ParseError::InvalidEscape { verb }
                        } else {
                            ParseError::UnterminatedQuote { verb }
                        },
                        out,
                    ));
                }
            }
        } else {
            out.push(ch);
        }
    }

    Err((
        if saw_invalid_escape {
            ParseError::InvalidEscape { verb }
        } else {
            ParseError::UnterminatedQuote { verb }
        },
        out,
    ))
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
        Command, LineOutcome, LineParser, MAX_ELEMENT_ID, MAX_LABEL_CHARS, MAX_LINE_BUFFER_BYTES,
        MAX_POINT_CHARS, MAX_TYPE_CHARS, MAX_WAIT_MS, MouseButton, ParseError, TaskAction,
        parse_line,
    };
    use crate::keys::KeyError;
    use crate::open::{OpenError, OpenTarget};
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

    fn unwrap_cmd(outcome: Result<LineOutcome, ParseError>) -> Command {
        match outcome.expect("expected valid line") {
            LineOutcome::Command(parsed) => parsed.command,
            other => panic!("expected command, got {other:?}"),
        }
    }

    #[test]
    fn parses_all_non_draw_verbs_and_element_refs() {
        let mut sink = RecordingSink::default();

        assert_eq!(
            unwrap_cmd(parse_line("move 10 20", &mut sink)),
            Command::Move { x: 10.0, y: 20.0 }
        );
        assert_eq!(
            unwrap_cmd(parse_line("click 100 200 right x2", &mut sink)),
            Command::Click {
                x: 100.0,
                y: 200.0,
                button: MouseButton::Right,
                count: 2,
            }
        );
        assert_eq!(
            unwrap_cmd(parse_line("double 12.5 34.5", &mut sink)),
            Command::Double { x: 12.5, y: 34.5 }
        );
        assert_eq!(
            unwrap_cmd(parse_line("drag 1 2 3 4", &mut sink)),
            Command::Drag {
                x1: 1.0,
                y1: 2.0,
                x2: 3.0,
                y2: 4.0,
            }
        );
        assert_eq!(
            unwrap_cmd(parse_line("scroll 100 200 0 -120", &mut sink)),
            Command::Scroll {
                x: 100.0,
                y: 200.0,
                dx: 0.0,
                dy: -120.0,
            }
        );
        assert_eq!(
            unwrap_cmd(parse_line("hold mouse right", &mut sink)),
            Command::HoldMouse {
                button: MouseButton::Right,
            }
        );
        assert_eq!(
            unwrap_cmd(parse_line("release mouse", &mut sink)),
            Command::ReleaseMouse
        );
        match unwrap_cmd(parse_line("hold cmd", &mut sink)) {
            Command::HoldKey { key } => assert_eq!(key.canonical, "ctrl"),
            other => panic!("unexpected: {other:?}"),
        }
        match unwrap_cmd(parse_line("release shift", &mut sink)) {
            Command::ReleaseKey { key } => assert_eq!(key.canonical, "shift"),
            other => panic!("unexpected: {other:?}"),
        }
        assert_eq!(
            unwrap_cmd(parse_line("inspect 10 20 300 400", &mut sink)),
            Command::Inspect {
                x: 10.0,
                y: 20.0,
                w: 300.0,
                h: 400.0,
            }
        );
        assert_eq!(
            unwrap_cmd(parse_line("copy 10 20 8 8", &mut sink)),
            Command::Copy {
                x: 10.0,
                y: 20.0,
                w: 8.0,
                h: 8.0,
            }
        );
        assert_eq!(
            unwrap_cmd(parse_line("press #42", &mut sink)),
            Command::ElPress { id: 42 }
        );
        assert_eq!(
            unwrap_cmd(parse_line("click #7", &mut sink)),
            Command::ElClick { id: 7 }
        );
        assert_eq!(
            unwrap_cmd(parse_line("focus #9", &mut sink)),
            Command::ElFocus { id: 9 }
        );
        assert_eq!(
            unwrap_cmd(parse_line("point #12 \"Save button\"", &mut sink)),
            Command::ElPoint {
                id: 12,
                label: Some("Save button".to_owned()),
            }
        );
        assert_eq!(
            unwrap_cmd(parse_line("point 100 200 \"Look here\"", &mut sink)),
            Command::PointAt {
                x: 100.0,
                y: 200.0,
                label: Some("Look here".to_owned()),
            }
        );
        assert_eq!(
            unwrap_cmd(parse_line("point \"Click the Apply button\"", &mut sink)),
            Command::PointPrompt {
                prompt: "Click the Apply button".to_owned(),
            }
        );
        assert_eq!(
            unwrap_cmd(parse_line("task add \"Check email\"", &mut sink)),
            Command::Task {
                action: TaskAction::Add("Check email".to_owned()),
            }
        );
        assert_eq!(
            unwrap_cmd(parse_line("task done", &mut sink)),
            Command::Task {
                action: TaskAction::Done(None),
            }
        );
        assert_eq!(
            unwrap_cmd(parse_line("note \"App uses Ctrl+K\"", &mut sink)),
            Command::Note {
                text: "App uses Ctrl+K".to_owned(),
            }
        );
        assert_eq!(
            unwrap_cmd(parse_line("open \"github.com/trending\"", &mut sink)),
            Command::Open {
                target: OpenTarget::Url("https://github.com/trending".to_owned()),
            }
        );

        let typed_el =
            parse_line("type #5 \"el-secret\"", &mut sink).expect("valid element type command");
        let dbg = format!("{typed_el:?}");
        assert!(!dbg.contains("el-secret"), "leaked in Debug: {dbg}");
        assert_eq!(sink.recorded, vec!["el-secret"]);
    }

    #[test]
    fn tolerates_lenient_formatting_aliases_and_smart_quotes() {
        let mut sink = RecordingSink::default();

        assert_eq!(
            unwrap_cmd(parse_line("- click(10, 20)", &mut sink)),
            Command::Click {
                x: 10.0,
                y: 20.0,
                button: MouseButton::Left,
                count: 1,
            }
        );
        assert_eq!(
            unwrap_cmd(parse_line("1. `hover 30, 40`", &mut sink)),
            Command::Move { x: 30.0, y: 40.0 }
        );
        assert_eq!(
            unwrap_cmd(parse_line("2) rightclick 50, 60", &mut sink)),
            Command::Click {
                x: 50.0,
                y: 60.0,
                button: MouseButton::Right,
                count: 1,
            }
        );
        assert_eq!(
            unwrap_cmd(parse_line("• doubleclick 70 80", &mut sink)),
            Command::Double { x: 70.0, y: 80.0 }
        );
        assert_eq!(
            unwrap_cmd(parse_line("> sleep 500", &mut sink)),
            Command::Wait { ms: 500 }
        );
        assert_eq!(
            unwrap_cmd(parse_line("finish “all set”", &mut sink)),
            Command::Done {
                summary: "all set".to_owned(),
            }
        );
        match unwrap_cmd(parse_line("hotkey cmd+c", &mut sink)) {
            Command::Press { keys } => {
                assert_eq!(keys[0].canonical, "ctrl");
                assert_eq!(keys[1].canonical, "c");
            }
            other => panic!("unexpected: {other:?}"),
        }
        let written = parse_line("write “don’t leak”", &mut sink).expect("valid write alias");
        let dbg = format!("{written:?}");
        assert!(!dbg.contains("don’t leak"), "leaked in Debug: {dbg}");
        assert_eq!(sink.recorded, vec!["don’t leak"]);
    }

    #[test]
    fn parses_lines_inside_fenced_code_blocks() {
        let mut parser = LineParser::new(RecordingSink::default());
        let stream = "Plan:\n```text\nclick 10, 20\ntype \"inside-fence\"\n```\n";
        let outcomes = parser.push(stream);
        assert!(parser.finish().is_none());

        assert_eq!(outcomes.len(), 5);
        assert_eq!(outcomes[0], Ok(LineOutcome::Prose));
        assert_eq!(outcomes[1], Ok(LineOutcome::FenceMarker));
        assert!(matches!(
            outcomes[2],
            Ok(LineOutcome::Command(ref p))
                if p.command == Command::Click {
                    x: 10.0,
                    y: 20.0,
                    button: MouseButton::Left,
                    count: 1,
                }
        ));
        assert!(matches!(
            outcomes[3],
            Ok(LineOutcome::Command(ref p))
                if matches!(p.command, Command::Type { .. })
                    && !format!("{p:?}").contains("inside-fence")
        ));
        assert_eq!(outcomes[4], Ok(LineOutcome::FenceMarker));
        assert_eq!(parser.sink().recorded, vec!["inside-fence"]);
    }

    #[test]
    fn enforces_caps_and_rejects_bad_inputs_without_panicking() {
        let mut sink = RecordingSink::default();

        assert_eq!(
            parse_line("copy 0 0 7 20", &mut sink),
            Err(ParseError::CopyTooSmall { min_px: 8 })
        );
        assert_eq!(
            parse_line(&format!("press #{}", MAX_ELEMENT_ID + 1), &mut sink),
            Err(ParseError::InvalidElementId)
        );
        assert_eq!(
            parse_line("press #0", &mut sink),
            Err(ParseError::InvalidElementId)
        );
        assert_eq!(
            parse_line("press ctrl+unknownkey", &mut sink),
            Err(ParseError::InvalidKey(KeyError::UnknownKey))
        );
        assert_eq!(
            parse_line(&format!("wait {}", MAX_WAIT_MS + 1), &mut sink),
            Err(ParseError::WaitTooLong {
                max_ms: MAX_WAIT_MS,
            })
        );
        assert_eq!(
            parse_line(
                &format!("point \"{}\"", "a".repeat(MAX_POINT_CHARS + 1)),
                &mut sink
            ),
            Err(ParseError::TextTooLong {
                verb: "point",
                max_chars: MAX_POINT_CHARS,
            })
        );
        assert_eq!(
            parse_line(
                &format!("point 1 2 \"{}\"", "a".repeat(MAX_LABEL_CHARS + 1)),
                &mut sink
            ),
            Err(ParseError::TextTooLong {
                verb: "point",
                max_chars: MAX_LABEL_CHARS,
            })
        );
        assert_eq!(
            parse_line("open \"javascript:alert(1)\"", &mut sink),
            Err(ParseError::InvalidOpen(OpenError::DisallowedScheme))
        );

        let overlong = "a".repeat(MAX_TYPE_CHARS + 1);
        assert_eq!(
            parse_line(&format!("type \"{overlong}\""), &mut sink),
            Err(ParseError::TextTooLong {
                verb: "type",
                max_chars: MAX_TYPE_CHARS,
            })
        );
        assert_eq!(sink.recorded.len(), 1);
    }

    #[test]
    fn stream_parser_caps_oversized_lines_and_handles_cutoff_quotes() {
        let mut parser = LineParser::new(RecordingSink::default());
        let oversized = format!("- write \"{}", "x".repeat(MAX_LINE_BUFFER_BYTES));
        let first = parser.push(&oversized);
        assert_eq!(
            first,
            vec![Err(ParseError::LineTooLong {
                max_bytes: MAX_LINE_BUFFER_BYTES,
            })]
        );
        assert_eq!(parser.sink().recorded.len(), 1);
        assert!(parser.push("click 1 2\n").is_empty());

        let mut parser2 = LineParser::new(RecordingSink::default());
        assert!(parser2.push("type \"cut-off").is_empty());
        assert_eq!(
            parser2.finish(),
            Some(Err(ParseError::UnterminatedQuote { verb: "type" }))
        );
        assert_eq!(parser2.sink().recorded, vec!["cut-off"]);
    }

    #[test]
    fn command_and_source_debug_never_leak_typed_text() {
        let secret = "canary-pw-99817";
        let mut sink = RecordingSink::default();
        let outcome =
            parse_line(&format!("type \"{secret}\""), &mut sink).expect("valid type command");
        let debug_str = format!("{outcome:?}");
        assert!(!debug_str.contains(secret), "leaked: {debug_str}");
        assert!(debug_str.contains("[typed 15 chars]"));
        assert_eq!(sink.recorded, vec![secret]);
    }

    #[test]
    fn h16_records_typed_text_on_invalid_id_overflow_call_syntax_and_invalid_escape() {
        // 1) Invalid element IDs must still record the quoted payload.
        for line in [
            "type #0 \"canary-pw-zero\"",
            "type #abc \"canary-pw-alpha\"",
        ] {
            let mut sink = RecordingSink::default();
            assert!(parse_line(line, &mut sink).is_err());
            assert_eq!(
                sink.recorded.len(),
                1,
                "invalid id line `{line}` must still record typed text"
            );
            assert!(
                sink.recorded[0].starts_with("canary-pw-"),
                "unexpected recorded text: {:?}",
                sink.recorded
            );
        }

        // 2) Oversized `type("...` call syntax without closing `)` must record payload
        //    and strip escape sequences / stop before closing quote.
        let mut parser = LineParser::new(RecordingSink::default());
        let oversized_call = format!("type(\"canary-call-{}\"", "x".repeat(MAX_LINE_BUFFER_BYTES));
        let res = parser.push(&oversized_call);
        assert_eq!(
            res,
            vec![Err(ParseError::LineTooLong {
                max_bytes: MAX_LINE_BUFFER_BYTES,
            })]
        );
        assert_eq!(parser.sink().recorded.len(), 1);
        assert!(parser.sink().recorded[0].starts_with("canary-call-"));

        // 3) Invalid escape must preserve the backslash literal and stop at closing quote.
        let mut esc_sink = RecordingSink::default();
        assert_eq!(
            parse_line("type \"canary\\z123\" trailing", &mut esc_sink),
            Err(ParseError::InvalidEscape { verb: "type" })
        );
        assert_eq!(esc_sink.recorded, vec!["canary\\z123"]);

        // 4) Unterminated quote on overflow with valid escape still stops at closing quote
        //    and bounds buffer copy.
        let mut parser2 = LineParser::new(RecordingSink::default());
        let huge = format!(
            "write \"canary\\\"mid\" {}",
            "z".repeat(MAX_LINE_BUFFER_BYTES * 2)
        );
        let res2 = parser2.push(&huge);
        assert_eq!(
            res2,
            vec![Err(ParseError::LineTooLong {
                max_bytes: MAX_LINE_BUFFER_BYTES,
            })]
        );
        assert_eq!(parser2.sink().recorded, vec!["canary\"mid"]);
    }
}
