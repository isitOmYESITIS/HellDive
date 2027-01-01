//! Pure, zero-I/O command grammar, lenient streaming line parser, coordinate
//! conversion, Windows key mapping, safe `open` validator, and instant
//! zero-model commands for HellDive.
//!
//! Every parser entry point requires a [`TypedTextSink`] so typed text is
//! recorded for downstream redaction and never appears in `Debug` output or
//! stored source text.

#![forbid(unsafe_code)]

mod coords;
mod draw;
mod guide;
mod iana_tlds;
mod instant;
mod keys;
mod open;
mod parser;
mod typed_text;

pub use coords::{
    CoordError, CoordinateSpace, FrameSize, MIN_COPY_PX, clip_rect_to_frame,
    convert_command_coords, resolve_coordinate_space, to_pixel_point,
};
pub use draw::{
    DRAW_ROLLING_WINDOW_MS, DRAW_VERBS, DrawColor, DrawCommand, DrawDelta, DrawLimitError,
    DrawLimiter, DrawOptions, DrawPoint, DrawPrimitive, DrawSpeed, EraseTarget,
    MAX_ANSWER_CARDS_PER_TURN, MAX_ANSWER_CHARS, MAX_CARD_CHARS, MAX_DRAW_ID_CHARS,
    MAX_DRAW_SPEED_PPS, MAX_DRAW_WIDTH_PT, MAX_DRAWS_PER_10S, MAX_DRAWS_PER_TURN, MAX_ICON_CHARS,
    MAX_KEPT_DRAWS, MAX_OVERLAY_DRAWS, MAX_OVERLAY_KEPT, MAX_PEN_DELTAS, MAX_STEP_NUMBER,
    MAX_STROKE_POINTS, MAX_STROKES_PER_TURN, MAX_TEXT_CHARS, MIN_DRAW_SPEED_PPS, MIN_DRAW_WIDTH_PT,
    MIN_LINE_LENGTH_PX, MIN_PEN_DELTAS, MIN_STEP_NUMBER, MIN_STROKE_POINTS, NamedColor,
    is_draw_verb,
};
pub use guide::{
    GUIDE_VERBS, GuideError, check_guide_command, check_guide_instant, is_allowed_in_guide,
    is_instant_allowed_in_guide,
};
pub use instant::{
    InstantCommand, InstantScroll, KNOWN_BROWSERS, MAX_INSTANT_SCROLL_COUNT, ScrollAmount,
    ScrollDirection, is_known_browser, parse_instant, parse_instant_scroll,
};
pub use keys::{KeyError, MappedKey, parse_key_chord, parse_single_key};
pub use open::{
    EXCLUDED_FILE_EXT_TLDS, MAX_OPEN_CHARS, OpenError, OpenTarget, validate_open_target,
};
pub use parser::{
    Command, DRIVE_MAX_TYPE_CHARS, LineOutcome, LineParser, MAX_CHORD_KEYS, MAX_CLICK_COUNT,
    MAX_ELEMENT_ID, MAX_LABEL_CHARS, MAX_LINE_BUFFER_BYTES, MAX_POINT_CHARS, MAX_TYPE_CHARS,
    MAX_WAIT_MS, MouseButton, ParseError, ParsedLine, TaskAction, parse_line,
};
pub use typed_text::{RedactedSource, TypedText, TypedTextSink};

/// Returns `true` for invisible Unicode format, zero-width, soft-hyphen,
/// combining grapheme joiner, and bidi-control characters that can split or
/// spoof tokens without visible glyphs.
#[must_use]
pub fn is_invisible_format_char(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{034F}'
            | '\u{061C}'
            | '\u{180E}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}'
            | '\u{FEFF}'
    )
}
