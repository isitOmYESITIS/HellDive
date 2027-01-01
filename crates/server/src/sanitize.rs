//! `answer.insert` sanitizer and loopback-only port fallback binder.

use std::io;
use std::net::Ipv4Addr;

use tokio::net::TcpListener;

/// Default loopback WebSocket session port (`ws://127.0.0.1:8765/v1/session`).
pub const DEFAULT_WS_PORT: u16 = 8765;

/// Default loopback MCP HTTP port (`http://127.0.0.1:8766`).
pub const DEFAULT_MCP_PORT: u16 = 8766;

/// Maximum port offset tried on collision (`+10` ports).
pub const DEFAULT_PORT_FALLBACK: u16 = 10;

/// Maximum length of `answer.insert` payloads (in Unicode scalar values).
pub const MAX_ANSWER_INSERT_CHARS: usize = 2_000;

/// Strips Unicode control (`Cc`) and invisible format (`Cf`) characters,
/// collapses runs of whitespace to single spaces, trims, and caps character count.
#[must_use]
pub fn sanitize_answer_insert(raw: &str, max_chars: usize) -> String {
    let mut cleaned = String::with_capacity(raw.len());
    let mut prev_space = false;

    for ch in raw.chars() {
        if is_control_or_format(ch) {
            // Treat ASCII line breaks/tabs as word separators rather than gluing words.
            if matches!(ch, '\n' | '\r' | '\t') && !prev_space && !cleaned.is_empty() {
                cleaned.push(' ');
                prev_space = true;
            }
            continue;
        }
        if ch.is_whitespace() {
            if !prev_space && !cleaned.is_empty() {
                cleaned.push(' ');
                prev_space = true;
            }
        } else {
            cleaned.push(ch);
            prev_space = false;
        }
    }

    let trimmed = cleaned.trim();
    trimmed.chars().take(max_chars).collect()
}

fn is_control_or_format(ch: char) -> bool {
    ch.is_control()
        || matches!(
            ch,
            '\u{00ad}'
                | '\u{061c}'
                | '\u{180e}'
                | '\u{200b}'..='\u{200f}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}'
                | '\u{feff}'
        )
}

/// Binds strictly to `127.0.0.1`, retrying `start_port..=start_port + max_offsets`
/// when a port is already in use.
pub async fn bind_loopback_with_fallback(
    start_port: u16,
    max_offsets: u16,
) -> io::Result<TcpListener> {
    let mut last_err = None;
    for offset in 0..=max_offsets {
        let Some(port) = start_port.checked_add(offset) else {
            break;
        };
        match TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await {
            Ok(listener) => return Ok(listener),
            Err(err) if err.kind() == io::ErrorKind::AddrInUse => {
                last_err = Some(err);
            }
            Err(err) => return Err(err),
        }
    }
    Err(last_err.unwrap_or_else(|| {
        io::Error::new(
            io::ErrorKind::AddrInUse,
            format!("no free loopback port found starting at {start_port}"),
        )
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_strips_cc_cf_and_collapses_whitespace() {
        let dirty = "  hello\u{200b}\u{202e}\n\tworld   \x07!  ";
        assert_eq!(
            sanitize_answer_insert(dirty, MAX_ANSWER_INSERT_CHARS),
            "hello world !"
        );
        assert_eq!(sanitize_answer_insert("abcdef", 3), "abc");
    }

    #[tokio::test]
    async fn loopback_binder_falls_back_on_collision() {
        let first = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = first.local_addr().unwrap().port();
        let second = bind_loopback_with_fallback(port, 5).await.unwrap();
        let port2 = second.local_addr().unwrap().port();
        assert!(port2 > port && port2 <= port + 5);
        assert!(second.local_addr().unwrap().ip().is_loopback());
    }
}
