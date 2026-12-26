//! Pure, zero-I/O command grammar, lenient streaming line parser, coordinate
//! conversion, Windows key mapping, safe `open` validator, and instant
//! zero-model commands for HellDive.
//!
//! Every parser entry point requires a [`TypedTextSink`] so typed text is
//! recorded for downstream redaction and never appears in `Debug` output or
//! stored source text.

#![forbid(unsafe_code)]

mod coords;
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
