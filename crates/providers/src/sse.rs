//! Minimal, bounded pure-Rust Server-Sent Events (SSE) parser.
//!
//! Handles `\r\n` and `\n` line endings, comment lines (`:`), multi-line
//! `data:` fields joined with `\n`, event names (`event:`), and caps event
//! size to prevent unbounded buffering.

use std::fmt;

/// Maximum buffered bytes allowed for a single SSE event or incomplete line.
pub const MAX_SSE_EVENT_BYTES: usize = 1024 * 1024;

/// One parsed SSE event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseEvent {
    pub event: Option<String>,
    pub data: String,
}

/// Errors produced when decoding an SSE byte stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SseError {
    InvalidUtf8,
    EventTooLarge { max_bytes: usize },
}

impl fmt::Display for SseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidUtf8 => write!(f, "SSE stream contained invalid UTF-8"),
            Self::EventTooLarge { max_bytes } => {
                write!(f, "SSE event exceeded limit of {max_bytes} bytes")
            }
        }
    }
}

impl std::error::Error for SseError {}

/// Incremental SSE parser fed raw byte chunks.
#[derive(Debug, Default)]
pub struct SseParser {
    line_buf: Vec<u8>,
    event_name: Option<String>,
    data_lines: Vec<String>,
    event_bytes: usize,
}

impl SseParser {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Feeds one byte chunk and emits any completed SSE events.
    pub fn push_chunk(&mut self, chunk: &[u8]) -> Vec<Result<SseEvent, SseError>> {
        let mut out = Vec::new();
        let mut remaining = chunk;

        while let Some(nl_pos) = remaining.iter().position(|b| *b == b'\n') {
            let segment = &remaining[..nl_pos];
            remaining = &remaining[nl_pos + 1..];

            if self.line_buf.len().saturating_add(segment.len()) > MAX_SSE_EVENT_BYTES {
                self.reset_all();
                out.push(Err(SseError::EventTooLarge {
                    max_bytes: MAX_SSE_EVENT_BYTES,
                }));
                continue;
            }

            self.line_buf.extend_from_slice(segment);
            if self.line_buf.last() == Some(&b'\r') {
                self.line_buf.pop();
            }

            let line_bytes = std::mem::take(&mut self.line_buf);
            if let Some(res) = self.process_line(&line_bytes) {
                out.push(res);
            }
        }

        if !remaining.is_empty() {
            if self.line_buf.len().saturating_add(remaining.len()) > MAX_SSE_EVENT_BYTES {
                self.reset_all();
                out.push(Err(SseError::EventTooLarge {
                    max_bytes: MAX_SSE_EVENT_BYTES,
                }));
            } else {
                self.line_buf.extend_from_slice(remaining);
            }
        }

        out
    }

    /// Flushes any trailing buffered line/event when the HTTP body reaches EOF.
    pub fn finish(&mut self) -> Vec<Result<SseEvent, SseError>> {
        let mut out = Vec::new();
        if !self.line_buf.is_empty() {
            if self.line_buf.last() == Some(&b'\r') {
                self.line_buf.pop();
            }
            let line_bytes = std::mem::take(&mut self.line_buf);
            if let Some(res) = self.process_line(&line_bytes) {
                out.push(res);
            }
        }
        if let Some(ev) = self.flush_event() {
            out.push(Ok(ev));
        }
        out
    }

    fn process_line(&mut self, line_bytes: &[u8]) -> Option<Result<SseEvent, SseError>> {
        if line_bytes.is_empty() {
            return self.flush_event().map(Ok);
        }

        let line = match std::str::from_utf8(line_bytes) {
            Ok(s) => s,
            Err(_) => {
                self.reset_event();
                return Some(Err(SseError::InvalidUtf8));
            }
        };

        if line.starts_with(':') {
            return None;
        }

        let (field, raw_value) = match line.split_once(':') {
            Some((f, v)) => (f, v.strip_prefix(' ').unwrap_or(v)),
            None => (line, ""),
        };

        let next_bytes = self.event_bytes.saturating_add(raw_value.len());
        if next_bytes > MAX_SSE_EVENT_BYTES {
            self.reset_event();
            return Some(Err(SseError::EventTooLarge {
                max_bytes: MAX_SSE_EVENT_BYTES,
            }));
        }

        match field {
            "event" => {
                self.event_bytes = next_bytes;
                self.event_name = Some(raw_value.to_owned());
            }
            "data" => {
                self.event_bytes = next_bytes;
                self.data_lines.push(raw_value.to_owned());
            }
            _ => {}
        }
        None
    }

    fn flush_event(&mut self) -> Option<SseEvent> {
        if self.data_lines.is_empty() && self.event_name.is_none() {
            return None;
        }
        let data = self.data_lines.join("\n");
        let event = self.event_name.take();
        self.data_lines.clear();
        self.event_bytes = 0;
        Some(SseEvent { event, data })
    }

    fn reset_event(&mut self) {
        self.event_name = None;
        self.data_lines.clear();
        self.event_bytes = 0;
    }

    fn reset_all(&mut self) {
        self.line_buf.clear();
        self.reset_event();
    }
}

#[cfg(test)]
mod tests {
    use super::{MAX_SSE_EVENT_BYTES, SseError, SseEvent, SseParser};

    #[test]
    fn parses_crlf_comments_multiline_data_and_split_chunks() {
        let mut parser = SseParser::new();
        let mut events = Vec::new();
        events.extend(parser.push_chunk(b": keepalive\r\nevent: response.output_text.delta\r\n"));
        events.extend(parser.push_chunk(b"data: line1\r\ndata: line2\r\n\r\n"));
        events.extend(parser.push_chunk(b"data: [DONE]\n\n"));
        events.extend(parser.finish());

        assert_eq!(
            events,
            vec![
                Ok(SseEvent {
                    event: Some("response.output_text.delta".to_owned()),
                    data: "line1\nline2".to_owned(),
                }),
                Ok(SseEvent {
                    event: None,
                    data: "[DONE]".to_owned(),
                }),
            ]
        );
    }

    #[test]
    fn rejects_invalid_utf8_and_oversized_events() {
        let mut parser = SseParser::new();
        let bad = parser.push_chunk(b"data: \xff\xfe\n\n");
        assert_eq!(bad[0], Err(SseError::InvalidUtf8));

        let mut huge = b"data: ".to_vec();
        huge.extend(std::iter::repeat_n(b'a', MAX_SSE_EVENT_BYTES + 1));
        huge.extend_from_slice(b"\n\n");
        let errs = parser.push_chunk(&huge);
        assert!(errs.iter().any(|r| matches!(
            r,
            Err(SseError::EventTooLarge {
                max_bytes: MAX_SSE_EVENT_BYTES
            })
        )));
    }
}
