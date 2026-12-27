//! 14-primitive drawing & annotation grammar and pure rate/count limits for
//! HellDive's Guide mode overlay.
//!
//! P4 owns rendering these types onto the click-through overlay and must
//! sanitize `Answer { markdown }` before displaying it in WebView2.
//! Note: `helldive-lines` has zero external dependencies, so `serde` derives
//! are not present here.

use std::collections::VecDeque;
use std::fmt;

use crate::parser::{
    MAX_LABEL_CHARS, ParseError, parse_finite_delta, parse_non_negative_coord, parse_positive_dim,
    parse_quoted_string, split_verb,
};

/// Minimum and maximum points allowed in a `stroke` command.
///
/// Note: `HELLDIVE_PLAN.md` lists `MAX_STROKE_POINTS=40` in Phase 2 limits and
/// `2–48 pts` under the draw primitive summary; the stricter cap of `40` is
/// enforced here.
pub const MIN_STROKE_POINTS: usize = 2;
pub const MAX_STROKE_POINTS: usize = 40;

/// Minimum and maximum relative `(dx, dy)` deltas allowed in `pen` / `marker`.
pub const MIN_PEN_DELTAS: usize = 1;
pub const MAX_PEN_DELTAS: usize = 64;

/// Allowed range for `step` badge numbers.
pub const MIN_STEP_NUMBER: u8 = 1;
pub const MAX_STEP_NUMBER: u8 = 99;

/// Character limits for annotation text payloads.
pub const MAX_TEXT_CHARS: usize = MAX_LABEL_CHARS;
pub const MAX_CARD_CHARS: usize = 600;
pub const MAX_ANSWER_CHARS: usize = 4_000;

/// Option identifier and icon name limits.
pub const MAX_DRAW_ID_CHARS: usize = 24;
pub const MAX_ICON_CHARS: usize = 40;

/// Stroke width limits (points).
pub const MIN_DRAW_WIDTH_PT: f64 = 1.0;
pub const MAX_DRAW_WIDTH_PT: f64 = 24.0;

/// Animation speed limits (points per second).
pub const MIN_DRAW_SPEED_PPS: f64 = 50.0;
pub const MAX_DRAW_SPEED_PPS: f64 = 4_000.0;

/// Minimum non-degenerate Euclidean length (in pixels) for `line` and `arrow`.
pub const MIN_LINE_LENGTH_PX: f64 = 1.0;

/// Brain-side drawing rate and turn caps.
pub const MAX_DRAWS_PER_TURN: usize = 12;
pub const MAX_DRAWS_PER_10S: usize = 24;
pub const DRAW_ROLLING_WINDOW_MS: u64 = 10_000;
pub const MAX_KEPT_DRAWS: usize = 8;
pub const MAX_ANSWER_CARDS_PER_TURN: usize = 2;
pub const MAX_STROKES_PER_TURN: usize = 6;

/// Overlay-side caps exported for P4's renderer.
pub const MAX_OVERLAY_DRAWS: usize = 24;
pub const MAX_OVERLAY_KEPT: usize = 8;

/// All draw verb names accepted (case-insensitively), optionally preceded by
/// `ink `.
pub const DRAW_VERBS: &[&str] = &[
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

/// Returns `true` when `verb_lower` names one of the draw verbs or aliases.
#[must_use]
pub fn is_draw_verb(verb_lower: &str) -> bool {
    DRAW_VERBS.contains(&verb_lower)
}

/// Absolute 2D point in the command's coordinate space (`Pixels` or `Norm1000`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawPoint {
    pub x: f64,
    pub y: f64,
}

/// Relative 2D step delta used by `pen` and `marker`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawDelta {
    pub dx: f64,
    pub dy: f64,
}

/// 15 named overlay colors (pending P4 palette confirmation).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NamedColor {
    Red,
    Orange,
    Amber,
    Yellow,
    Lime,
    Green,
    Teal,
    Cyan,
    Sky,
    Blue,
    Indigo,
    Purple,
    Pink,
    White,
    Black,
}

impl NamedColor {
    fn parse(raw: &str) -> Option<Self> {
        match raw.to_ascii_lowercase().as_str() {
            "red" => Some(Self::Red),
            "orange" => Some(Self::Orange),
            "amber" => Some(Self::Amber),
            "yellow" => Some(Self::Yellow),
            "lime" => Some(Self::Lime),
            "green" => Some(Self::Green),
            "teal" => Some(Self::Teal),
            "cyan" => Some(Self::Cyan),
            "sky" => Some(Self::Sky),
            "blue" => Some(Self::Blue),
            "indigo" => Some(Self::Indigo),
            "purple" => Some(Self::Purple),
            "pink" => Some(Self::Pink),
            "white" => Some(Self::White),
            "black" => Some(Self::Black),
            _ => None,
        }
    }
}

/// Parsed overlay color option (15 named colors or `#RRGGBB` / `#RRGGBBAA`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DrawColor {
    Named(NamedColor),
    Hex(String),
}

/// Animation speed preset or explicit speed in points/second (`50..=4000`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DrawSpeed {
    Slow,
    Normal,
    Fast,
    PointsPerSec(f64),
}

/// Target for the `erase` primitive.
#[derive(Debug, Clone, PartialEq)]
pub enum EraseTarget {
    Id(String),
    Rect { x: f64, y: f64, w: f64, h: f64 },
}

/// Optional styling and lifecycle attributes shared by draw commands.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DrawOptions {
    pub id: Option<String>,
    pub color: Option<DrawColor>,
    pub keep: bool,
    pub icon: Option<String>,
    pub width: Option<f64>,
    pub speed: Option<DrawSpeed>,
    pub straight: bool,
}

/// The 14 Guide-mode drawing and annotation primitives.
#[derive(Debug, Clone, PartialEq)]
pub enum DrawPrimitive {
    Box {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        highlight: bool,
    },
    Circle {
        cx: f64,
        cy: f64,
        r: f64,
    },
    Ellipse {
        cx: f64,
        cy: f64,
        rx: f64,
        ry: f64,
    },
    Line {
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
    },
    Arrow {
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
    },
    Stroke {
        points: Vec<DrawPoint>,
    },
    Step {
        number: u8,
        x: f64,
        y: f64,
        label: Option<String>,
    },
    Label {
        x: f64,
        y: f64,
        text: String,
    },
    Card {
        x: f64,
        y: f64,
        text: String,
    },
    Text {
        x: f64,
        y: f64,
        text: String,
    },
    Pen {
        x: f64,
        y: f64,
        deltas: Vec<DrawDelta>,
        marker: bool,
    },
    Erase {
        target: EraseTarget,
    },
    Clear,
    Answer {
        markdown: String,
    },
}

/// Parsed draw command paired with its options.
#[derive(Debug, Clone, PartialEq)]
pub struct DrawCommand {
    pub primitive: DrawPrimitive,
    pub options: DrawOptions,
}

/// Error returned by [`DrawLimiter::check_and_record`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawLimitError {
    TurnLimitExceeded { max: usize },
    RateLimitExceeded { max: usize, window_ms: u64 },
    KeptLimitExceeded { max: usize },
    StrokeLimitExceeded { max: usize },
    AnswerLimitExceeded { max: usize },
}

impl fmt::Display for DrawLimitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TurnLimitExceeded { max } => {
                write!(f, "draw command exceeded per-turn limit of {max}")
            }
            Self::RateLimitExceeded { max, window_ms } => {
                write!(f, "draw command exceeded limit of {max} per {window_ms} ms")
            }
            Self::KeptLimitExceeded { max } => {
                write!(f, "kept draw items exceeded limit of {max}")
            }
            Self::StrokeLimitExceeded { max } => {
                write!(f, "stroke/pen commands exceeded per-turn limit of {max}")
            }
            Self::AnswerLimitExceeded { max } => {
                write!(f, "answer cards exceeded per-turn limit of {max}")
            }
        }
    }
}

impl std::error::Error for DrawLimitError {}

/// Pure caller-clock rate and count limiter enforcing brain-side draw caps.
#[derive(Debug, Default, Clone)]
pub struct DrawLimiter {
    turn_draws: usize,
    turn_strokes: usize,
    turn_answers: usize,
    kept_count: usize,
    recent_timestamps_ms: VecDeque<u64>,
}

impl DrawLimiter {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Resets per-turn counters while keeping the rolling 10 s window and kept
    /// draw count intact.
    pub fn begin_turn(&mut self) {
        self.turn_draws = 0;
        self.turn_strokes = 0;
        self.turn_answers = 0;
    }

    /// Syncs the tracked kept-draw count with the overlay (e.g. on
    /// `draw.event cleared` or eviction).
    pub fn set_kept_count(&mut self, count: usize) {
        self.kept_count = count;
    }

    /// Checks all brain-side draw limits against caller-supplied `now_ms` and
    /// records the draw on success. `Clear` always succeeds and resets
    /// `kept_count` to `0`.
    pub fn check_and_record(
        &mut self,
        cmd: &DrawCommand,
        now_ms: u64,
    ) -> Result<(), DrawLimitError> {
        if matches!(cmd.primitive, DrawPrimitive::Clear) {
            self.kept_count = 0;
            return Ok(());
        }

        // Prune timestamps outside the rolling 10 s window; on clock regression
        // (`now_ms < front`), keep entries so the check fails closed.
        while let Some(&front) = self.recent_timestamps_ms.front() {
            if now_ms >= front && now_ms - front >= DRAW_ROLLING_WINDOW_MS {
                self.recent_timestamps_ms.pop_front();
            } else {
                break;
            }
        }

        if self.turn_draws >= MAX_DRAWS_PER_TURN {
            return Err(DrawLimitError::TurnLimitExceeded {
                max: MAX_DRAWS_PER_TURN,
            });
        }
        if self.recent_timestamps_ms.len() >= MAX_DRAWS_PER_10S {
            return Err(DrawLimitError::RateLimitExceeded {
                max: MAX_DRAWS_PER_10S,
                window_ms: DRAW_ROLLING_WINDOW_MS,
            });
        }
        if cmd.options.keep && self.kept_count >= MAX_KEPT_DRAWS {
            return Err(DrawLimitError::KeptLimitExceeded {
                max: MAX_KEPT_DRAWS,
            });
        }
        if matches!(
            cmd.primitive,
            DrawPrimitive::Stroke { .. } | DrawPrimitive::Pen { .. }
        ) && self.turn_strokes >= MAX_STROKES_PER_TURN
        {
            return Err(DrawLimitError::StrokeLimitExceeded {
                max: MAX_STROKES_PER_TURN,
            });
        }
        if matches!(cmd.primitive, DrawPrimitive::Answer { .. })
            && self.turn_answers >= MAX_ANSWER_CARDS_PER_TURN
        {
            return Err(DrawLimitError::AnswerLimitExceeded {
                max: MAX_ANSWER_CARDS_PER_TURN,
            });
        }

        self.turn_draws += 1;
        self.recent_timestamps_ms.push_back(now_ms);
        if cmd.options.keep {
            self.kept_count += 1;
        }
        if matches!(
            cmd.primitive,
            DrawPrimitive::Stroke { .. } | DrawPrimitive::Pen { .. }
        ) {
            self.turn_strokes += 1;
        }
        if matches!(cmd.primitive, DrawPrimitive::Answer { .. }) {
            self.turn_answers += 1;
        }
        Ok(())
    }
}

pub(crate) fn parse_draw_command(verb_lower: &str, rest: &str) -> Result<DrawCommand, ParseError> {
    let static_verb = canonical_draw_verb(verb_lower).ok_or(ParseError::InvalidDrawVerb)?;
    let (primitive, options) = match static_verb {
        "box" | "highlight" => {
            let mut it = TokenReader::new(rest);
            let x = parse_non_negative_coord(it.next_bare(), static_verb)?;
            let y = parse_non_negative_coord(it.next_bare(), static_verb)?;
            let w = parse_positive_dim(it.next_bare(), static_verb)?;
            let h = parse_positive_dim(it.next_bare(), static_verb)?;
            let options = parse_draw_options(it.remaining(), static_verb)?;
            (
                DrawPrimitive::Box {
                    x,
                    y,
                    w,
                    h,
                    highlight: static_verb == "highlight",
                },
                options,
            )
        }
        "circle" => {
            let mut it = TokenReader::new(rest);
            let cx = parse_non_negative_coord(it.next_bare(), "circle")?;
            let cy = parse_non_negative_coord(it.next_bare(), "circle")?;
            let r = parse_positive_dim(it.next_bare(), "circle")?;
            let options = parse_draw_options(it.remaining(), "circle")?;
            (DrawPrimitive::Circle { cx, cy, r }, options)
        }
        "ellipse" => {
            let mut it = TokenReader::new(rest);
            let cx = parse_non_negative_coord(it.next_bare(), "ellipse")?;
            let cy = parse_non_negative_coord(it.next_bare(), "ellipse")?;
            let rx = parse_positive_dim(it.next_bare(), "ellipse")?;
            let ry = parse_positive_dim(it.next_bare(), "ellipse")?;
            let options = parse_draw_options(it.remaining(), "ellipse")?;
            (DrawPrimitive::Ellipse { cx, cy, rx, ry }, options)
        }
        "line" | "arrow" => {
            let mut it = TokenReader::new(rest);
            let x1 = parse_non_negative_coord(it.next_bare(), static_verb)?;
            let y1 = parse_non_negative_coord(it.next_bare(), static_verb)?;
            let x2 = parse_non_negative_coord(it.next_bare(), static_verb)?;
            let y2 = parse_non_negative_coord(it.next_bare(), static_verb)?;
            let options = parse_draw_options(it.remaining(), static_verb)?;
            let prim = if static_verb == "arrow" {
                DrawPrimitive::Arrow { x1, y1, x2, y2 }
            } else {
                DrawPrimitive::Line { x1, y1, x2, y2 }
            };
            (prim, options)
        }
        "stroke" => parse_stroke(rest)?,
        "step" => parse_step(rest)?,
        "label" => parse_anchored_text(rest, "label", MAX_TEXT_CHARS, |x, y, text| {
            DrawPrimitive::Label { x, y, text }
        })?,
        "card" => parse_anchored_text(rest, "card", MAX_CARD_CHARS, |x, y, text| {
            DrawPrimitive::Card { x, y, text }
        })?,
        "text" => parse_anchored_text(rest, "text", MAX_TEXT_CHARS, |x, y, text| {
            DrawPrimitive::Text { x, y, text }
        })?,
        "pen" | "marker" => parse_pen(rest, static_verb, static_verb == "marker")?,
        "erase" => parse_erase(rest)?,
        "clear" => {
            let options = parse_draw_options(rest, "clear")?;
            (DrawPrimitive::Clear, options)
        }
        "answer" => parse_answer(rest)?,
        _ => return Err(ParseError::InvalidDrawVerb),
    };

    Ok(DrawCommand { primitive, options })
}

fn canonical_draw_verb(v: &str) -> Option<&'static str> {
    DRAW_VERBS.iter().copied().find(|known| *known == v)
}

fn parse_stroke(rest: &str) -> Result<(DrawPrimitive, DrawOptions), ParseError> {
    let mut it = TokenReader::new(rest);
    let mut nums = Vec::new();
    while let Some(tok) = it.peek_bare() {
        if starts_draw_option(tok) {
            break;
        }
        it.next_bare();
        let val = parse_non_negative_coord(Some(tok), "stroke")?;
        nums.push(val);
        if nums.len() > MAX_STROKE_POINTS * 2 {
            return Err(ParseError::InvalidDrawPointCount {
                verb: "stroke",
                min: MIN_STROKE_POINTS,
                max: MAX_STROKE_POINTS,
            });
        }
    }
    if nums.is_empty() {
        return Err(ParseError::MissingArgument { verb: "stroke" });
    }
    if !nums.len().is_multiple_of(2) {
        return Err(ParseError::MissingArgument { verb: "stroke" });
    }
    let point_count = nums.len() / 2;
    if !(MIN_STROKE_POINTS..=MAX_STROKE_POINTS).contains(&point_count) {
        return Err(ParseError::InvalidDrawPointCount {
            verb: "stroke",
            min: MIN_STROKE_POINTS,
            max: MAX_STROKE_POINTS,
        });
    }
    let points = nums
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| DrawPoint {
            x: pair[0],
            y: pair[1],
        })
        .collect();
    let options = parse_draw_options(it.remaining(), "stroke")?;
    Ok((DrawPrimitive::Stroke { points }, options))
}

fn parse_pen(
    rest: &str,
    verb: &'static str,
    marker: bool,
) -> Result<(DrawPrimitive, DrawOptions), ParseError> {
    let mut it = TokenReader::new(rest);
    let x = parse_non_negative_coord(it.next_bare(), verb)?;
    let y = parse_non_negative_coord(it.next_bare(), verb)?;
    let mut nums = Vec::new();
    while let Some(tok) = it.peek_bare() {
        if starts_draw_option(tok) {
            break;
        }
        it.next_bare();
        let val = parse_finite_delta(Some(tok), verb)?;
        nums.push(val);
        if nums.len() > MAX_PEN_DELTAS * 2 {
            return Err(ParseError::InvalidDrawPointCount {
                verb,
                min: MIN_PEN_DELTAS,
                max: MAX_PEN_DELTAS,
            });
        }
    }
    if nums.is_empty() || !nums.len().is_multiple_of(2) {
        return Err(ParseError::MissingArgument { verb });
    }
    let delta_count = nums.len() / 2;
    if !(MIN_PEN_DELTAS..=MAX_PEN_DELTAS).contains(&delta_count) {
        return Err(ParseError::InvalidDrawPointCount {
            verb,
            min: MIN_PEN_DELTAS,
            max: MAX_PEN_DELTAS,
        });
    }
    let deltas = nums
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| DrawDelta {
            dx: pair[0],
            dy: pair[1],
        })
        .collect();
    let options = parse_draw_options(it.remaining(), verb)?;
    Ok((
        DrawPrimitive::Pen {
            x,
            y,
            deltas,
            marker,
        },
        options,
    ))
}

fn parse_step(rest: &str) -> Result<(DrawPrimitive, DrawOptions), ParseError> {
    let mut it = TokenReader::new(rest);
    let raw_n = it
        .next_bare()
        .ok_or(ParseError::MissingArgument { verb: "step" })?;
    if !raw_n.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ParseError::InvalidStepNumber);
    }
    let number = raw_n
        .parse::<u8>()
        .map_err(|_| ParseError::InvalidStepNumber)?;
    if !(MIN_STEP_NUMBER..=MAX_STEP_NUMBER).contains(&number) {
        return Err(ParseError::InvalidStepNumber);
    }
    let x = parse_non_negative_coord(it.next_bare(), "step")?;
    let y = parse_non_negative_coord(it.next_bare(), "step")?;

    let (opt_label, options) = parse_optional_text_and_options(it.remaining(), "step")?;
    if let Some(ref lbl) = opt_label {
        if lbl.chars().any(char::is_control) {
            return Err(ParseError::ControlCharInDrawText { verb: "step" });
        }
        if lbl.chars().count() > MAX_TEXT_CHARS {
            return Err(ParseError::TextTooLong {
                verb: "step",
                max_chars: MAX_TEXT_CHARS,
            });
        }
    }
    Ok((
        DrawPrimitive::Step {
            number,
            x,
            y,
            label: opt_label,
        },
        options,
    ))
}

fn parse_anchored_text<F>(
    rest: &str,
    verb: &'static str,
    max_chars: usize,
    build: F,
) -> Result<(DrawPrimitive, DrawOptions), ParseError>
where
    F: FnOnce(f64, f64, String) -> DrawPrimitive,
{
    let mut it = TokenReader::new(rest);
    let x = parse_non_negative_coord(it.next_bare(), verb)?;
    let y = parse_non_negative_coord(it.next_bare(), verb)?;
    let (opt_text, options) = parse_optional_text_and_options(it.remaining(), verb)?;
    let text = opt_text.ok_or(ParseError::MissingArgument { verb })?;
    if text.is_empty() {
        return Err(ParseError::EmptyText { verb });
    }
    let allow_multiline = verb == "card";
    if has_disallowed_draw_control(&text, allow_multiline) {
        return Err(ParseError::ControlCharInDrawText { verb });
    }
    if text.chars().count() > max_chars {
        return Err(ParseError::TextTooLong { verb, max_chars });
    }
    Ok((build(x, y, text), options))
}

fn has_disallowed_draw_control(text: &str, allow_multiline: bool) -> bool {
    text.chars()
        .any(|c| c.is_control() && (!allow_multiline || !matches!(c, '\n' | '\r' | '\t')))
}

fn parse_erase(rest: &str) -> Result<(DrawPrimitive, DrawOptions), ParseError> {
    let mut it = TokenReader::new(rest);
    let first = it
        .peek_bare()
        .ok_or(ParseError::MissingArgument { verb: "erase" })?;
    if let Some(id_raw) = first.strip_prefix('@') {
        it.next_bare();
        let id = validate_draw_id(id_raw)?;
        if !it.remaining().is_empty() {
            return Err(ParseError::UnexpectedTrailingToken { verb: "erase" });
        }
        return Ok((
            DrawPrimitive::Erase {
                target: EraseTarget::Id(id),
            },
            DrawOptions::default(),
        ));
    }

    let x = parse_non_negative_coord(it.next_bare(), "erase")?;
    let y = parse_non_negative_coord(it.next_bare(), "erase")?;
    let w = parse_positive_dim(it.next_bare(), "erase")?;
    let h = parse_positive_dim(it.next_bare(), "erase")?;
    let options = parse_draw_options(it.remaining(), "erase")?;
    Ok((
        DrawPrimitive::Erase {
            target: EraseTarget::Rect { x, y, w, h },
        },
        options,
    ))
}

fn parse_answer(rest: &str) -> Result<(DrawPrimitive, DrawOptions), ParseError> {
    let (opt_md, options) = parse_optional_text_and_options(rest, "answer")?;
    let markdown = opt_md.ok_or(ParseError::MissingArgument { verb: "answer" })?;
    if markdown.is_empty() {
        return Err(ParseError::EmptyText { verb: "answer" });
    }
    if has_disallowed_draw_control(&markdown, true) {
        return Err(ParseError::ControlCharInDrawText { verb: "answer" });
    }
    if markdown.chars().count() > MAX_ANSWER_CHARS {
        return Err(ParseError::TextTooLong {
            verb: "answer",
            max_chars: MAX_ANSWER_CHARS,
        });
    }
    Ok((DrawPrimitive::Answer { markdown }, options))
}

fn parse_optional_text_and_options(
    rest: &str,
    verb: &'static str,
) -> Result<(Option<String>, DrawOptions), ParseError> {
    let mut options = DrawOptions::default();
    let mut text: Option<String> = None;
    let mut cur = rest.trim_start();

    while !cur.is_empty() {
        if cur
            .chars()
            .next()
            .is_some_and(|c| matches!(c, '"' | '“' | '\'' | '‘'))
        {
            if text.is_some() {
                return Err(ParseError::UnexpectedTrailingToken { verb });
            }
            let (decoded, tail) = parse_quoted_string(cur, verb).map_err(|(err, _)| err)?;
            text = Some(decoded);
            cur = tail.trim_start();
            continue;
        }
        cur = consume_one_option(cur, &mut options, verb)?;
    }

    Ok((text, options))
}

fn parse_draw_options(rest: &str, verb: &'static str) -> Result<DrawOptions, ParseError> {
    let mut options = DrawOptions::default();
    let mut cur = rest.trim_start();
    while !cur.is_empty() {
        cur = consume_one_option(cur, &mut options, verb)?;
    }
    Ok(options)
}

fn consume_one_option<'a>(
    cur: &'a str,
    options: &mut DrawOptions,
    verb: &'static str,
) -> Result<&'a str, ParseError> {
    let (tok, tail) = split_verb(cur).unwrap_or((cur, ""));
    let tail = tail.trim_start();

    if let Some(id_raw) = tok.strip_prefix('@') {
        if options.id.is_some() {
            return Err(ParseError::InvalidDrawOption { verb });
        }
        options.id = Some(validate_draw_id(id_raw)?);
        return Ok(tail);
    }

    let (key, inline_val) = match tok.split_once('=') {
        Some((k, v)) => (k.to_ascii_lowercase(), Some(v)),
        None => (tok.to_ascii_lowercase(), None),
    };

    match key.as_str() {
        "keep" if inline_val.is_none() => {
            options.keep = true;
            Ok(tail)
        }
        "straight" if inline_val.is_none() => {
            options.straight = true;
            Ok(tail)
        }
        "color" => {
            if options.color.is_some() {
                return Err(ParseError::InvalidDrawOption { verb });
            }
            let (val, next) = take_opt_val(inline_val, tail, verb)?;
            options.color = Some(parse_draw_color(val, verb)?);
            Ok(next)
        }
        "icon" => {
            if options.icon.is_some() {
                return Err(ParseError::InvalidDrawOption { verb });
            }
            let (val, next) = take_opt_val(inline_val, tail, verb)?;
            options.icon = Some(validate_icon_name(val, verb)?);
            Ok(next)
        }
        "width" => {
            if options.width.is_some() {
                return Err(ParseError::InvalidDrawOption { verb });
            }
            let (val, next) = take_opt_val(inline_val, tail, verb)?;
            let w = val
                .parse::<f64>()
                .map_err(|_| ParseError::InvalidDrawOption { verb })?;
            if !w.is_finite() || !(MIN_DRAW_WIDTH_PT..=MAX_DRAW_WIDTH_PT).contains(&w) {
                return Err(ParseError::InvalidDrawOption { verb });
            }
            options.width = Some(w);
            Ok(next)
        }
        "speed" => {
            if options.speed.is_some() {
                return Err(ParseError::InvalidDrawOption { verb });
            }
            let (val, next) = take_opt_val(inline_val, tail, verb)?;
            options.speed = Some(parse_draw_speed(val, verb)?);
            Ok(next)
        }
        _ => Err(ParseError::InvalidDrawOption { verb }),
    }
}

fn take_opt_val<'a>(
    inline_val: Option<&'a str>,
    tail: &'a str,
    verb: &'static str,
) -> Result<(&'a str, &'a str), ParseError> {
    if let Some(v) = inline_val {
        if v.is_empty() {
            return Err(ParseError::InvalidDrawOption { verb });
        }
        return Ok((v, tail));
    }
    if tail.is_empty() {
        return Err(ParseError::MissingArgument { verb });
    }
    let (v, next) = split_verb(tail).unwrap_or((tail, ""));
    Ok((v, next.trim_start()))
}

fn validate_draw_id(raw: &str) -> Result<String, ParseError> {
    if raw.is_empty()
        || raw.len() > MAX_DRAW_ID_CHARS
        || !raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(ParseError::InvalidDrawId);
    }
    Ok(raw.to_owned())
}

fn validate_icon_name(raw: &str, verb: &'static str) -> Result<String, ParseError> {
    let lower = raw.to_ascii_lowercase();
    if lower.is_empty()
        || lower.len() > MAX_ICON_CHARS
        || !lower
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err(ParseError::InvalidDrawOption { verb });
    }
    Ok(lower)
}

fn parse_draw_color(raw: &str, verb: &'static str) -> Result<DrawColor, ParseError> {
    if let Some(named) = NamedColor::parse(raw) {
        return Ok(DrawColor::Named(named));
    }
    if let Some(hex) = raw.strip_prefix('#')
        && (hex.len() == 6 || hex.len() == 8)
        && hex.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Ok(DrawColor::Hex(format!("#{}", hex.to_ascii_lowercase())));
    }
    Err(ParseError::InvalidDrawOption { verb })
}

fn parse_draw_speed(raw: &str, verb: &'static str) -> Result<DrawSpeed, ParseError> {
    match raw.to_ascii_lowercase().as_str() {
        "slow" => Ok(DrawSpeed::Slow),
        "normal" => Ok(DrawSpeed::Normal),
        "fast" => Ok(DrawSpeed::Fast),
        _ => {
            let pps = raw
                .parse::<f64>()
                .map_err(|_| ParseError::InvalidDrawOption { verb })?;
            if !pps.is_finite() || !(MIN_DRAW_SPEED_PPS..=MAX_DRAW_SPEED_PPS).contains(&pps) {
                return Err(ParseError::InvalidDrawOption { verb });
            }
            Ok(DrawSpeed::PointsPerSec(pps))
        }
    }
}

fn starts_draw_option(tok: &str) -> bool {
    if tok.starts_with('@') {
        return true;
    }
    let key = tok.split_once('=').map_or(tok, |(k, _)| k);
    matches!(
        key.to_ascii_lowercase().as_str(),
        "keep" | "straight" | "color" | "icon" | "width" | "speed"
    )
}

struct TokenReader<'a> {
    rest: &'a str,
}

impl<'a> TokenReader<'a> {
    fn new(rest: &'a str) -> Self {
        Self {
            rest: rest.trim_start(),
        }
    }

    fn peek_bare(&self) -> Option<&'a str> {
        if self.rest.is_empty() {
            return None;
        }
        let (tok, _) = split_verb(self.rest)?;
        Some(tok)
    }

    fn next_bare(&mut self) -> Option<&'a str> {
        if self.rest.is_empty() {
            return None;
        }
        let (tok, tail) = split_verb(self.rest)?;
        self.rest = tail.trim_start();
        Some(tok)
    }

    fn remaining(&self) -> &'a str {
        self.rest
    }
}

#[cfg(test)]
mod tests {
    use super::{
        DRAW_ROLLING_WINDOW_MS, DrawColor, DrawCommand, DrawDelta, DrawLimitError, DrawLimiter,
        DrawPoint, DrawPrimitive, DrawSpeed, EraseTarget, MAX_ANSWER_CARDS_PER_TURN,
        MAX_ANSWER_CHARS, MAX_CARD_CHARS, MAX_DRAWS_PER_10S, MAX_DRAWS_PER_TURN, MAX_KEPT_DRAWS,
        MAX_PEN_DELTAS, MAX_STROKE_POINTS, MAX_STROKES_PER_TURN, MAX_TEXT_CHARS, NamedColor,
    };
    use crate::coords::{CoordError, CoordinateSpace, FrameSize, convert_command_coords};
    use crate::guide::{check_guide_command, is_allowed_in_guide};
    use crate::parser::{Command, LineOutcome, LineParser, ParseError, parse_line};
    use crate::typed_text::TypedTextSink;

    #[derive(Default)]
    struct Sink;
    impl TypedTextSink for Sink {
        fn record_typed_text(&mut self, _text: &str) {}
    }

    fn parse_cmd(line: &str) -> Command {
        let mut sink = Sink;
        match parse_line(line, &mut sink).expect("valid line") {
            LineOutcome::Command(p) => p.command,
            other => panic!("expected command for `{line}`, got {other:?}"),
        }
    }

    fn parse_draw(line: &str) -> DrawCommand {
        match parse_cmd(line) {
            Command::Draw(d) => d,
            other => panic!("expected draw command for `{line}`, got {other:?}"),
        }
    }

    #[test]
    fn parses_all_14_primitives_ink_prefix_and_options() {
        let b = parse_draw("box 10 20 100 50 @main color white keep width 3 speed fast");
        assert!(matches!(
            b.primitive,
            DrawPrimitive::Box {
                x: 10.0,
                y: 20.0,
                w: 100.0,
                h: 50.0,
                highlight: false
            }
        ));
        assert_eq!(b.options.id.as_deref(), Some("main"));
        assert_eq!(b.options.color, Some(DrawColor::Named(NamedColor::White)));
        assert!(b.options.keep);
        assert_eq!(b.options.width, Some(3.0));
        assert_eq!(b.options.speed, Some(DrawSpeed::Fast));

        let hl = parse_draw("ink highlight 5 6 7 8 color #112233aa");
        assert!(matches!(
            hl.primitive,
            DrawPrimitive::Box {
                highlight: true,
                ..
            }
        ));
        assert_eq!(
            hl.options.color,
            Some(DrawColor::Hex("#112233aa".to_owned()))
        );

        assert!(matches!(
            parse_draw("circle 50 60 25 color black").primitive,
            DrawPrimitive::Circle {
                cx: 50.0,
                cy: 60.0,
                r: 25.0
            }
        ));
        assert!(matches!(
            parse_draw("ellipse 50 60 30 20").primitive,
            DrawPrimitive::Ellipse {
                cx: 50.0,
                cy: 60.0,
                rx: 30.0,
                ry: 20.0
            }
        ));
        assert!(matches!(
            parse_draw("line 1 2 30 40").primitive,
            DrawPrimitive::Line { .. }
        ));
        assert!(matches!(
            parse_draw("arrow 1 2 30 40 icon arrow-right").primitive,
            DrawPrimitive::Arrow { .. }
        ));
        let st = parse_draw("stroke 1 2 3 4 5 6 straight speed 500");
        assert!(st.options.straight);
        assert_eq!(st.options.speed, Some(DrawSpeed::PointsPerSec(500.0)));
        assert_eq!(
            st.primitive,
            DrawPrimitive::Stroke {
                points: vec![
                    DrawPoint { x: 1.0, y: 2.0 },
                    DrawPoint { x: 3.0, y: 4.0 },
                    DrawPoint { x: 5.0, y: 6.0 },
                ]
            }
        );

        let step = parse_draw("step 12 100 200 \"Click here\" icon check");
        assert_eq!(
            step.primitive,
            DrawPrimitive::Step {
                number: 12,
                x: 100.0,
                y: 200.0,
                label: Some("Click here".to_owned()),
            }
        );
        assert_eq!(step.options.icon.as_deref(), Some("check"));

        assert!(matches!(
            parse_draw("label 10 20 \"Hi\"").primitive,
            DrawPrimitive::Label { .. }
        ));
        assert!(matches!(
            parse_draw("card 10 20 \"Line1\\nLine2\"").primitive,
            DrawPrimitive::Card { text, .. } if text == "Line1\nLine2"
        ));
        assert!(matches!(
            parse_draw("text 10 20 \"Note\"").primitive,
            DrawPrimitive::Text { .. }
        ));
        assert_eq!(
            parse_draw("pen 10 20 5 -3 2 4").primitive,
            DrawPrimitive::Pen {
                x: 10.0,
                y: 20.0,
                deltas: vec![
                    DrawDelta { dx: 5.0, dy: -3.0 },
                    DrawDelta { dx: 2.0, dy: 4.0 },
                ],
                marker: false,
            }
        );
        assert!(matches!(
            parse_draw("marker 10 20 5 5").primitive,
            DrawPrimitive::Pen { marker: true, .. }
        ));
        assert_eq!(
            parse_draw("erase @main").primitive,
            DrawPrimitive::Erase {
                target: EraseTarget::Id("main".to_owned())
            }
        );
        assert!(matches!(
            parse_draw("erase 0 0 50 50").primitive,
            DrawPrimitive::Erase {
                target: EraseTarget::Rect { .. }
            }
        ));
        assert_eq!(parse_draw("clear").primitive, DrawPrimitive::Clear);
        assert!(matches!(
            parse_draw("answer \"### Done\\nOk\" @ans1 keep").primitive,
            DrawPrimitive::Answer { .. }
        ));

        // Verify all 15 named colors (no emerald/violet; white & black present).
        for c in [
            "red", "orange", "amber", "yellow", "lime", "green", "teal", "cyan", "sky", "blue",
            "indigo", "purple", "pink", "white", "black",
        ] {
            assert!(parse_line(&format!("box 1 2 3 4 color {c}"), &mut Sink).is_ok());
        }
        assert!(parse_line("box 1 2 3 4 color emerald", &mut Sink).is_err());
        assert!(parse_line("box 1 2 3 4 color violet", &mut Sink).is_err());
    }

    #[test]
    fn rejects_invalid_sizes_nan_inf_negative_and_limits() {
        let mut sink = Sink;
        for bad in [
            "box 1 2 0 10",
            "box 1 2 -5 10",
            "box 1 2 NaN 10",
            "box 1 2 inf 10",
            "box -1 2 10 10",
            "circle 10 10 0",
            "circle 10 10 -3",
            "circle 10 10 inf",
            "ellipse 10 10 NaN 5",
            "ellipse 10 10 5 -2",
            "erase 1 2 0 5",
            "box 1 2 3 4 width 0",
            "box 1 2 3 4 width 25",
            "box 1 2 3 4 width NaN",
            "box 1 2 3 4 width inf",
            "box 1 2 3 4 width -1",
            "box 1 2 3 4 speed 49",
            "box 1 2 3 4 speed 4001",
            "box 1 2 3 4 speed NaN",
            "box 1 2 3 4 speed -100",
            "step 0 10 20",
            "step 100 10 20",
            "stroke 1 2", // < 2 points
            "pen 10 20",  // < 1 delta
            "pen 10 20 NaN 1",
            "pen 10 20 1 inf",
            "ink click 10 20",
            "INK type \"hi\"",
        ] {
            assert!(
                parse_line(bad, &mut sink).is_err(),
                "expected parse error for `{bad}`"
            );
        }

        // MAX_STROKE_POINTS = 40 accepted, 41 rejected.
        let ok_pts: String = (0..MAX_STROKE_POINTS)
            .map(|i| format!("{i} {i}"))
            .collect::<Vec<_>>()
            .join(" ");
        assert!(parse_line(&format!("stroke {ok_pts}"), &mut sink).is_ok());
        let too_many_pts: String = (0..=MAX_STROKE_POINTS)
            .map(|i| format!("{i} {i}"))
            .collect::<Vec<_>>()
            .join(" ");
        assert!(matches!(
            parse_line(&format!("stroke {too_many_pts}"), &mut sink),
            Err(ParseError::InvalidDrawPointCount { max: 40, .. })
        ));

        // MAX_PEN_DELTAS = 64 accepted, 65 rejected.
        let too_many_deltas: String = (0..=MAX_PEN_DELTAS)
            .map(|_| "1 1")
            .collect::<Vec<_>>()
            .join(" ");
        assert!(parse_line(&format!("pen 0 0 {too_many_deltas}"), &mut sink).is_err());

        // Text caps: label/text <= 120, card <= 600, answer <= 4000.
        assert!(
            parse_line(
                &format!("text 0 0 \"{}\"", "a".repeat(MAX_TEXT_CHARS + 1)),
                &mut sink
            )
            .is_err()
        );
        assert!(
            parse_line(
                &format!("card 0 0 \"{}\"", "a".repeat(MAX_CARD_CHARS + 1)),
                &mut sink
            )
            .is_err()
        );
        assert!(
            parse_line(
                &format!("answer \"{}\"", "a".repeat(MAX_ANSWER_CHARS + 1)),
                &mut sink
            )
            .is_err()
        );

        // Reject trailing tokens / duplicate ids on `erase @id` and control chars in draw text.
        assert_eq!(
            parse_line("erase @a @b", &mut sink),
            Err(ParseError::UnexpectedTrailingToken { verb: "erase" })
        );
        assert_eq!(
            parse_line("erase @a keep", &mut sink),
            Err(ParseError::UnexpectedTrailingToken { verb: "erase" })
        );
        for bad_ctrl in [
            "label 1 2 \"line1\\nline2\"",
            "text 1 2 \"bad\x1b[31m\"",
            "step 1 2 3 \"bad\0nul\"",
            "card 1 2 \"bad\x07bell\"",
            "answer \"bad\x1b[31m\"",
        ] {
            assert!(
                matches!(
                    parse_line(bad_ctrl, &mut sink),
                    Err(ParseError::ControlCharInDrawText { .. })
                ),
                "expected ControlCharInDrawText for `{bad_ctrl}`"
            );
        }
    }

    #[test]
    fn converts_draw_coords_clips_rects_and_rejects_degenerate_lines() {
        let frame = FrameSize::new(1000.0, 2000.0).expect("frame");
        let b = parse_cmd("box 950 950 100 100");
        assert_eq!(
            convert_command_coords(&b, CoordinateSpace::Norm1000, None, frame),
            Ok(Command::Draw(DrawCommand {
                primitive: DrawPrimitive::Box {
                    x: 950.0,
                    y: 1900.0,
                    w: 50.0,
                    h: 100.0,
                    highlight: false,
                },
                options: Default::default(),
            }))
        );

        let tiny_line = parse_cmd("line 10 10 10.5 10.5");
        assert_eq!(
            convert_command_coords(&tiny_line, CoordinateSpace::Pixels, None, frame),
            Err(CoordError::DegenerateRect)
        );
        let tiny_arrow = parse_cmd("arrow 10 10 10 10");
        assert_eq!(
            convert_command_coords(&tiny_arrow, CoordinateSpace::Pixels, None, frame),
            Err(CoordError::DegenerateRect)
        );

        let pen = parse_cmd("pen 500 500 100 -50");
        assert_eq!(
            convert_command_coords(&pen, CoordinateSpace::Norm1000, None, frame),
            Ok(Command::Draw(DrawCommand {
                primitive: DrawPrimitive::Pen {
                    x: 500.0,
                    y: 1000.0,
                    deltas: vec![DrawDelta {
                        dx: 100.0,
                        dy: -100.0,
                    }],
                    marker: false,
                },
                options: Default::default(),
            }))
        );

        let bad_pen_delta = parse_cmd("pen 500 500 1001 0");
        assert_eq!(
            convert_command_coords(&bad_pen_delta, CoordinateSpace::Norm1000, None, frame),
            Err(CoordError::InvalidCoordinate)
        );
    }

    #[test]
    fn draw_limiter_enforces_turn_rate_kept_stroke_and_answer_caps() {
        let mut limiter = DrawLimiter::new();
        let box_cmd = parse_draw("box 1 2 3 4");
        let kept_cmd = parse_draw("box 1 2 3 4 keep");
        let stroke_cmd = parse_draw("stroke 1 2 3 4");
        let answer_cmd = parse_draw("answer \"hi\"");
        let clear_cmd = parse_draw("clear");

        // Answer cap: 2 per turn.
        assert!(limiter.check_and_record(&answer_cmd, 0).is_ok());
        assert!(limiter.check_and_record(&answer_cmd, 1).is_ok());
        assert_eq!(
            limiter.check_and_record(&answer_cmd, 2),
            Err(DrawLimitError::AnswerLimitExceeded {
                max: MAX_ANSWER_CARDS_PER_TURN
            })
        );

        // Stroke cap: 6 per turn.
        limiter.begin_turn();
        for i in 0..MAX_STROKES_PER_TURN {
            assert!(limiter.check_and_record(&stroke_cmd, i as u64).is_ok());
        }
        assert_eq!(
            limiter.check_and_record(&stroke_cmd, 100),
            Err(DrawLimitError::StrokeLimitExceeded {
                max: MAX_STROKES_PER_TURN
            })
        );

        // Turn cap: 12 per turn.
        limiter.begin_turn();
        for i in 0..MAX_DRAWS_PER_TURN {
            assert!(limiter.check_and_record(&box_cmd, 100 + i as u64).is_ok());
        }
        assert_eq!(
            limiter.check_and_record(&box_cmd, 200),
            Err(DrawLimitError::TurnLimitExceeded {
                max: MAX_DRAWS_PER_TURN
            })
        );

        // Rolling 10 s cap: 24 per 10_000 ms (we already recorded 2 + 6 + 12 = 20).
        limiter.begin_turn();
        for i in 0..4 {
            assert!(limiter.check_and_record(&box_cmd, 500 + i).is_ok());
        }
        assert_eq!(
            limiter.check_and_record(&box_cmd, 1_000),
            Err(DrawLimitError::RateLimitExceeded {
                max: MAX_DRAWS_PER_10S,
                window_ms: DRAW_ROLLING_WINDOW_MS
            })
        );
        // After window expires, allowed again.
        assert!(
            limiter
                .check_and_record(&box_cmd, DRAW_ROLLING_WINDOW_MS + 1_500)
                .is_ok()
        );

        // Kept cap: 8, reset by Clear.
        limiter.begin_turn();
        for i in 0..MAX_KEPT_DRAWS {
            assert!(
                limiter
                    .check_and_record(&kept_cmd, DRAW_ROLLING_WINDOW_MS + 2_000 + i as u64)
                    .is_ok()
            );
        }
        assert_eq!(
            limiter.check_and_record(&kept_cmd, DRAW_ROLLING_WINDOW_MS + 3_000),
            Err(DrawLimitError::KeptLimitExceeded {
                max: MAX_KEPT_DRAWS
            })
        );
        assert!(
            limiter
                .check_and_record(&clear_cmd, DRAW_ROLLING_WINDOW_MS + 3_001)
                .is_ok()
        );
        assert!(
            limiter
                .check_and_record(&kept_cmd, DRAW_ROLLING_WINDOW_MS + 3_002)
                .is_ok()
        );
    }

    #[test]
    fn guide_mode_allows_only_safe_verbs_and_blocks_aliases_prefixes_case_bullets_fences() {
        for allowed in [
            "say \"Hi\"",
            "done \"All set\"",
            "finish \"All set\"",
            "note \"tip\"",
            "task add \"Check\"",
            "wait 500",
            "sleep 500",
            "inspect 10 20 30 40",
            "point 10 20 \"Look\"",
            "point #3 \"Here\"",
            "box 10 20 30 40",
            "ink arrow 10 20 50 60",
            "clear",
            "answer \"hello\"",
        ] {
            let cmd = parse_cmd(allowed);
            assert!(
                is_allowed_in_guide(&cmd),
                "expected Guide Allow for `{allowed}`"
            );
        }

        // Every input-controlling command and alias (incl. PointPrompt) must be rejected.
        for blocked in [
            "move 10 20",
            "hover 10 20",
            "mouse_move 10 20",
            "mousemove 10 20",
            "click 10 20",
            "click #2",
            "rightclick 10 20",
            "right_click 10 20",
            "double 10 20",
            "doubleclick 10 20",
            "double_click 10 20",
            "drag 1 2 3 4",
            "scroll 10 20 0 -100",
            "hold mouse left",
            "release mouse",
            "hold ctrl",
            "release ctrl",
            "copy 10 20 30 40",
            "type \"hello\"",
            "type #1 \"hello\"",
            "write \"hello\"",
            "press ctrl+c",
            "press #1",
            "key enter",
            "hotkey ctrl+v",
            "keypress space",
            "focus #1",
            "open \"https://example.com\"",
            "point \"Click the Apply button\"",
            // Mixed case, bullets, numbered lists.
            "TYPE \"hello\"",
            "- Click 10 20",
            "* WRITE \"hi\"",
            "1. HotKey ctrl+v",
            "> PRESS enter",
        ] {
            let cmd = parse_cmd(blocked);
            assert!(
                check_guide_command(&cmd).is_err(),
                "Guide mode MUST reject `{blocked}` (parsed as {cmd:?})"
            );
        }

        // `ink ` prefix cannot smuggle input commands.
        for smuggled in [
            "ink click 10 20",
            "INK type \"hi\"",
            "- InK press ctrl+v",
            "ink point \"Click Apply\"",
        ] {
            let mut sink = Sink;
            assert!(
                parse_line(smuggled, &mut sink).is_err(),
                "expected ParseError for `{smuggled}`"
            );
        }

        // Fenced code blocks cannot smuggle input commands either.
        let mut parser = LineParser::new(Sink);
        let outcomes = parser.push("```text\n- Click 10 20\nTYPE \"hi\"\n```\n");
        let mut saw_click = false;
        let mut saw_type = false;
        for res in outcomes {
            if let Ok(LineOutcome::Command(p)) = res {
                assert!(!is_allowed_in_guide(&p.command));
                if matches!(p.command, Command::Click { .. }) {
                    saw_click = true;
                }
                if matches!(p.command, Command::Type { .. }) {
                    saw_type = true;
                }
            }
        }
        assert!(saw_click && saw_type);
    }
}
