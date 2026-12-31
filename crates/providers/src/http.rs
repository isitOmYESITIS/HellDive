//! Shared HTTP client builder, URL guard, error scrubbing/truncation, and
//! bounded SSE streaming runner reused across provider adapters.
//!
//! - Redirects are disabled (`Policy::none()`) so API keys and screenshots only
//!   ever go to the configured host.
//! - Rejects `user:pass@host` credentials in URLs and cleartext `http://` to
//!   non-loopback hosts (unless `allow_cleartext_remote` is explicitly true).
//! - Bypasses system proxies for loopback hosts (`localhost`, `localhost.`,
//!   `127.*.*.*`, `::1`, `[::1]`, `::ffff:127.0.0.1`).

use std::net::IpAddr;
use std::time::{Duration, Instant};

use futures_util::StreamExt as _;
use helldive_privacy::{SECRET_PLACEHOLDER, SharedRedactor};
use helldive_protocol::traits::{ProviderError, ProviderErrorKind, ProviderTiming};
use reqwest::redirect::Policy;

use crate::sse::SseParser;

/// Default total HTTP request timeout (matches local-server guidance in plan).
pub const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(300);

/// Default idle timeout when an open stream stops sending bytes.
pub const DEFAULT_IDLE_TIMEOUT: Duration = Duration::from_secs(30);

/// Default single-retry backoff before the first emitted delta.
pub const DEFAULT_BLIP_DELAY: Duration = Duration::from_millis(200);

/// Maximum bytes read from a non-2xx HTTP error response body (bounds memory).
pub const MAX_ERROR_BODY_READ_BYTES: usize = 64 * 1024;

/// Maximum characters kept in a scrubbed HTTP error message after redaction.
pub const MAX_ERROR_MESSAGE_CHARS: usize = 2048;

/// Control action returned by an adapter's per-event handler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamAction {
    Continue,
    EndStream,
    BreakEarly,
}

/// Normalized HTTP(S) origin (`scheme`, lowercase `host`, effective `port`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyOrigin {
    pub scheme: String,
    pub host: String,
    pub port: u16,
}

impl KeyOrigin {
    /// Parses `scheme://host[:port]` from a base URL, normalizing scheme/host
    /// case and applying default ports (`443` for `https`, `80` for `http`).
    pub fn parse(raw: &str) -> Result<Self, ProviderError> {
        let trimmed = raw.trim().trim_end_matches('/');
        if trimmed.is_empty()
            || trimmed
                .chars()
                .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '\\' | '?' | '#'))
        {
            return Err(bad_url(
                "origin URL is empty or contains invalid characters",
            ));
        }
        let Some((scheme, rest)) = trimmed.split_once("://") else {
            return Err(bad_url(
                "origin URL must include http:// or https:// scheme",
            ));
        };
        let scheme_lower = scheme.to_ascii_lowercase();
        let default_port = match scheme_lower.as_str() {
            "https" => 443u16,
            "http" => 80u16,
            _ => return Err(bad_url("origin URL scheme must be https or http")),
        };

        let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let authority = &rest[..authority_end];
        if authority.is_empty() || authority.contains('@') {
            return Err(bad_url("origin URL has invalid authority"));
        }

        let (host_raw, port) = split_host_port(authority, default_port)?;
        let host = host_raw.trim_end_matches('.').to_ascii_lowercase();
        if host.is_empty() {
            return Err(bad_url("origin URL is missing a host"));
        }

        Ok(Self {
            scheme: scheme_lower,
            host,
            port,
        })
    }
}

/// Ensures an API key is bound to an explicit origin (`scheme`, `host`, and
/// effective `port`) matching `base_url`. Rejects unbound keys and any origin
/// mismatch before sending a request.
pub fn validate_key_origin(
    base_url: &str,
    has_key: bool,
    bound_origin: Option<&KeyOrigin>,
) -> Result<(), ProviderError> {
    if !has_key {
        return Ok(());
    }
    let Some(expected) = bound_origin else {
        return Err(ProviderError {
            kind: ProviderErrorKind::Auth,
            message: "API key must be bound to an origin (scheme, host, and port)".to_owned(),
        });
    };
    let actual = KeyOrigin::parse(base_url)?;
    if actual != *expected {
        return Err(ProviderError {
            kind: ProviderErrorKind::Auth,
            message: format!(
                "refusing to send API key bound to {}://{}:{} to {}://{}:{}",
                expected.scheme,
                expected.host,
                expected.port,
                actual.scheme,
                actual.host,
                actual.port,
            ),
        });
    }
    Ok(())
}

/// Validates a provider base URL and returns it without trailing slashes.
pub fn validate_base_url(raw: &str, allow_cleartext_remote: bool) -> Result<String, ProviderError> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty()
        || trimmed
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '\\' | '?' | '#'))
    {
        return Err(bad_url("base URL is empty or contains invalid characters"));
    }

    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return Err(bad_url("base URL must include http:// or https:// scheme"));
    };
    let scheme_lower = scheme.to_ascii_lowercase();
    let default_port = match scheme_lower.as_str() {
        "https" => 443u16,
        "http" => 80u16,
        _ => return Err(bad_url("base URL scheme must be https or http")),
    };

    let authority_end = rest.find('/').unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty() {
        return Err(bad_url("base URL is missing a host"));
    }
    if authority.contains('@') {
        return Err(bad_url("base URL must not embed user:pass@ credentials"));
    }

    let (host, _port) = split_host_port(authority, default_port)?;
    if host.is_empty() {
        return Err(bad_url("base URL is missing a host"));
    }

    if scheme_lower == "http" && !is_loopback_host(host) && !allow_cleartext_remote {
        return Err(bad_url(
            "cleartext http:// is allowed only for loopback hosts",
        ));
    }

    Ok(trimmed.to_owned())
}

/// Returns `true` when `host` identifies the local loopback interface.
#[must_use]
pub fn is_loopback_host(host: &str) -> bool {
    let trimmed = host.trim().trim_end_matches('.').to_ascii_lowercase();
    let unbracketed = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(&trimmed);

    if unbracketed == "localhost" {
        return true;
    }

    if let Ok(ip) = unbracketed.parse::<IpAddr>() {
        return match ip {
            IpAddr::V4(v4) => v4.is_loopback(),
            IpAddr::V6(v6) => {
                v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback())
            }
        };
    }

    false
}

/// Builds a pooled `reqwest::Client` using `rustls` with redirects disabled.
///
/// Loopback base URLs bypass system proxies unconditionally.
pub fn build_http_client(
    base_url: &str,
    request_timeout: Duration,
) -> Result<reqwest::Client, ProviderError> {
    let mut builder = reqwest::Client::builder()
        .redirect(Policy::none())
        .timeout(request_timeout)
        .pool_max_idle_per_host(4);

    if base_url_is_loopback(base_url) {
        builder = builder.no_proxy();
    }

    builder.build().map_err(|e| ProviderError {
        kind: ProviderErrorKind::Other,
        message: format!("failed to build HTTP client: {e}"),
    })
}

/// Maps HTTP status code to `(ProviderErrorKind, retryable)`.
#[must_use]
pub fn classify_http_status(code: u16) -> (ProviderErrorKind, bool) {
    match code {
        401 | 403 => (ProviderErrorKind::Auth, false),
        429 => (ProviderErrorKind::RateLimit, true),
        300..=399 => (ProviderErrorKind::BadResponse, false),
        500..=599 => (ProviderErrorKind::Network, true),
        _ => (ProviderErrorKind::BadResponse, false),
    }
}

/// Sends a prepared request and validates a 2xx response. Non-2xx bodies are
/// streamed up to [`MAX_ERROR_BODY_READ_BYTES`], redacted first, then
/// truncated to [`MAX_ERROR_MESSAGE_CHARS`].
pub async fn send_checked_request(
    req_builder: reqwest::RequestBuilder,
    provider_label: &str,
    idle_timeout: Duration,
    redactor: &SharedRedactor,
) -> Result<reqwest::Response, (ProviderError, bool)> {
    let response = req_builder.send().await.map_err(|e| {
        let kind = if e.is_timeout() {
            ProviderErrorKind::Timeout
        } else {
            ProviderErrorKind::Network
        };
        (
            scrub_error(
                redactor,
                kind,
                &format!("{provider_label} request failed: {e}"),
            ),
            matches!(kind, ProviderErrorKind::Network),
        )
    })?;

    let status = response.status();
    if !status.is_success() {
        let err_body = read_and_redact_error_body(response, idle_timeout, redactor).await;
        let (kind, retryable) = classify_http_status(status.as_u16());
        let detail = if err_body.is_empty() {
            format!("HTTP {}", status.as_u16())
        } else {
            format!("HTTP {}: {err_body}", status.as_u16())
        };
        return Err((
            ProviderError {
                kind,
                message: detail,
            },
            retryable,
        ));
    }

    Ok(response)
}

/// Streams SSE events from `response` under `idle_timeout`, dropping the
/// underlying body stream immediately on timeout, error, `EndStream`, or
/// `BreakEarly`. Returns `Ok(broke_early)` when the byte stream finishes.
pub async fn drive_sse_stream<F>(
    response: reqwest::Response,
    provider_label: &str,
    idle_timeout: Duration,
    redactor: &SharedRedactor,
    offset: &mut usize,
    mut on_event: F,
) -> Result<bool, (ProviderError, bool)>
where
    F: FnMut(Option<&str>, &str, &mut usize) -> Result<StreamAction, ProviderError>,
{
    let mut bytes_stream = response.bytes_stream();
    let mut parser = SseParser::new();
    let mut broke_early = false;
    let mut ended_by_event = false;
    let mut stream_err: Option<(ProviderError, bool)> = None;

    'stream: loop {
        let next_item = tokio::time::timeout(idle_timeout, bytes_stream.next()).await;
        let chunk = match next_item {
            Err(_) => {
                stream_err = Some((
                    scrub_error(
                        redactor,
                        ProviderErrorKind::Timeout,
                        &format!("{provider_label} stream idle timeout exceeded"),
                    ),
                    false,
                ));
                break 'stream;
            }
            Ok(None) => break 'stream,
            Ok(Some(Err(e))) => {
                stream_err = Some((
                    scrub_error(
                        redactor,
                        ProviderErrorKind::Network,
                        &format!("{provider_label} stream read failed: {e}"),
                    ),
                    *offset == 0,
                ));
                break 'stream;
            }
            Ok(Some(Ok(bytes))) => bytes,
        };

        for ev_res in parser.push_chunk(&chunk) {
            let ev = match ev_res {
                Ok(ev) => ev,
                Err(e) => {
                    stream_err = Some((
                        scrub_error(redactor, ProviderErrorKind::BadResponse, &e.to_string()),
                        false,
                    ));
                    break 'stream;
                }
            };

            match on_event(ev.event.as_deref(), &ev.data, offset) {
                Ok(StreamAction::Continue) => {}
                Ok(StreamAction::EndStream) => {
                    ended_by_event = true;
                    break 'stream;
                }
                Ok(StreamAction::BreakEarly) => {
                    broke_early = true;
                    break 'stream;
                }
                Err(err) => {
                    stream_err = Some((err, false));
                    break 'stream;
                }
            }
        }
    }

    drop(bytes_stream);

    if let Some((err, retryable)) = stream_err {
        return Err((err, retryable && *offset == 0));
    }

    if broke_early {
        return Ok(true);
    }

    if !ended_by_event {
        for ev_res in parser.finish() {
            let ev = ev_res.map_err(|e| {
                (
                    scrub_error(redactor, ProviderErrorKind::BadResponse, &e.to_string()),
                    false,
                )
            })?;
            match on_event(ev.event.as_deref(), &ev.data, offset) {
                Ok(StreamAction::Continue) => {}
                Ok(StreamAction::EndStream) => break,
                Ok(StreamAction::BreakEarly) => {
                    broke_early = true;
                    break;
                }
                Err(err) => return Err((err, false)),
            }
        }
    }

    Ok(broke_early)
}

/// Streams a non-2xx body up to [`MAX_ERROR_BODY_READ_BYTES`], redacts first,
/// then truncates on a UTF-8 char boundary to [`MAX_ERROR_MESSAGE_CHARS`].
pub async fn read_and_redact_error_body(
    response: reqwest::Response,
    timeout: Duration,
    redactor: &SharedRedactor,
) -> String {
    let mut stream = response.bytes_stream();
    let mut buf = Vec::new();

    while buf.len() < MAX_ERROR_BODY_READ_BYTES {
        match tokio::time::timeout(timeout, stream.next()).await {
            Ok(Some(Ok(chunk))) => {
                let remaining = MAX_ERROR_BODY_READ_BYTES - buf.len();
                let take = chunk.len().min(remaining);
                buf.extend_from_slice(&chunk[..take]);
                if take < chunk.len() {
                    break;
                }
            }
            _ => break,
        }
    }
    drop(stream);

    let raw = String::from_utf8_lossy(&buf);
    let scrubbed = redactor.scrub_for_storage(raw.trim());
    truncate_chars(&scrubbed, MAX_ERROR_MESSAGE_CHARS)
}

/// Truncates `input` to `max_chars` without splitting UTF-8 characters or a
/// [`SECRET_PLACEHOLDER`] marker.
#[must_use]
pub fn truncate_chars(input: &str, max_chars: usize) -> String {
    let mut chars = input.char_indices();
    let Some((byte_idx, _)) = chars.nth(max_chars) else {
        return input.to_owned();
    };
    let mut end = byte_idx;
    if let Some(pos) = input[..end].rfind('[')
        && pos + SECRET_PLACEHOLDER.len() > end
        && input[pos..].starts_with(SECRET_PLACEHOLDER)
    {
        end = pos;
    }
    format!("{}...", &input[..end])
}

/// Scrubs `raw` through `redactor` and wraps it in [`ProviderError`].
#[must_use]
pub fn scrub_error(redactor: &SharedRedactor, kind: ProviderErrorKind, raw: &str) -> ProviderError {
    ProviderError {
        kind,
        message: redactor.scrub_for_storage(raw),
    }
}

/// Builds final [`ProviderTiming`] after verifying non-empty output.
pub fn finish_timing(
    provider_label: &str,
    offset: usize,
    ttft_ms: Option<f64>,
    started: Instant,
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    redactor: &SharedRedactor,
) -> Result<ProviderTiming, ProviderError> {
    if offset == 0 {
        return Err(scrub_error(
            redactor,
            ProviderErrorKind::EmptyReply,
            &format!("{provider_label} stream returned empty reply"),
        ));
    }
    Ok(ProviderTiming {
        ttft_ms,
        total_ms: started.elapsed().as_secs_f64() * 1000.0,
        input_tokens,
        output_tokens,
    })
}

fn base_url_is_loopback(base_url: &str) -> bool {
    let Some((scheme, rest)) = base_url.split_once("://") else {
        return false;
    };
    let default_port = if scheme.eq_ignore_ascii_case("https") {
        443u16
    } else if scheme.eq_ignore_ascii_case("http") {
        80u16
    } else {
        return false;
    };
    let authority_end = rest.find('/').unwrap_or(rest.len());
    let Ok((host, _port)) = split_host_port(&rest[..authority_end], default_port) else {
        return false;
    };
    is_loopback_host(host)
}

fn split_host_port(authority: &str, default_port: u16) -> Result<(&str, u16), ProviderError> {
    if authority.starts_with('[') {
        let close = authority
            .find(']')
            .ok_or_else(|| bad_url("malformed IPv6 host in origin URL"))?;
        let host = &authority[..=close];
        let tail = &authority[close + 1..];
        if tail.is_empty() {
            return Ok((host, default_port));
        }
        let port_str = tail
            .strip_prefix(':')
            .ok_or_else(|| bad_url("malformed port in origin URL"))?;
        return Ok((host, parse_valid_port(port_str)?));
    }

    match authority.split_once(':') {
        Some((host, port_str)) => Ok((host, parse_valid_port(port_str)?)),
        None => Ok((authority, default_port)),
    }
}

fn parse_valid_port(raw: &str) -> Result<u16, ProviderError> {
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return Err(bad_url("origin URL port must be numeric"));
    }
    let port = raw
        .parse::<u16>()
        .map_err(|_| bad_url("origin URL port is out of range"))?;
    if port == 0 {
        return Err(bad_url("origin URL port must be nonzero"));
    }
    Ok(port)
}

fn bad_url(msg: &str) -> ProviderError {
    ProviderError {
        kind: ProviderErrorKind::BadResponse,
        message: msg.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::{KeyOrigin, is_loopback_host, validate_base_url, validate_key_origin};

    #[test]
    fn validates_urls_and_loopback_variants() {
        assert_eq!(
            validate_base_url("https://api.openai.com/", false),
            Ok("https://api.openai.com".to_owned())
        );
        assert!(validate_base_url("http://127.0.0.1:11434", false).is_ok());
        assert!(validate_base_url("http://localhost.:8080", false).is_ok());
        assert!(validate_base_url("http://[::1]:8080", false).is_ok());
        assert!(validate_base_url("http://[::ffff:127.0.0.1]:8080", false).is_ok());

        assert!(validate_base_url("http://example.com", false).is_err());
        assert!(validate_base_url("http://example.com", true).is_ok());
        assert!(validate_base_url("https://user:pass@api.openai.com", false).is_err());
        assert!(validate_base_url("http://127.0.0.1\\@evil.example", false).is_err());
        assert!(validate_base_url("http://localhost\\evil.example", false).is_err());
        assert!(validate_base_url("http://[::1]evil.example", false).is_err());
        assert!(validate_base_url("http://127.0.0.1:0", false).is_err());
        assert!(validate_base_url("http://127.0.0.1:99999", false).is_err());
        assert!(validate_base_url("http://127.0.0.1:abc", false).is_err());
        assert!(validate_base_url("https://api.openai.com?foo=bar", false).is_err());
        assert!(validate_base_url("https://api.openai.com#frag", false).is_err());
        assert!(validate_base_url("ftp://api.openai.com", false).is_err());

        assert!(KeyOrigin::parse("https://api.deepseek.com?foo=bar").is_err());
        assert!(KeyOrigin::parse("https://api.deepseek.com#frag").is_err());

        assert!(is_loopback_host("localhost."));
        assert!(is_loopback_host("[::1]"));
        assert!(is_loopback_host("::ffff:127.0.0.1"));
        assert!(!is_loopback_host("api.openai.com"));
    }

    #[test]
    fn validates_key_origin_scheme_host_and_port() {
        let bound = KeyOrigin::parse("https://api.deepseek.com").expect("origin");
        assert_eq!(bound.port, 443);

        // No key needs no origin.
        assert!(validate_key_origin("http://127.0.0.1:1234", false, None).is_ok());
        // Key without bound origin is rejected.
        assert!(validate_key_origin("https://api.deepseek.com", true, None).is_err());
        // Exact match (including explicit default port & case folding).
        assert!(validate_key_origin("https://api.deepseek.com", true, Some(&bound)).is_ok());
        assert!(validate_key_origin("https://API.DEEPSEEK.COM:443", true, Some(&bound)).is_ok());
        // Scheme, port, and lookalike host mismatches are all rejected.
        assert!(validate_key_origin("http://api.deepseek.com", true, Some(&bound)).is_err());
        assert!(validate_key_origin("https://api.deepseek.com:8443", true, Some(&bound)).is_err());
        assert!(
            validate_key_origin("https://api.deepseek.com.evil.test", true, Some(&bound)).is_err()
        );
        assert!(validate_key_origin("https://evil.test", true, Some(&bound)).is_err());
    }

    #[tokio::test]
    async fn check_egress_then_http_client_refuses_redirects() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::time::Duration;

        use helldive_privacy::{
            EgressEndpoint, EgressPolicy, EgressRequest, EgressRole, MemoryConsentStore,
            OllamaLocality, PlannerLocality, PrivacyRedactor, RequestSource, SharedRedactor,
            check_egress,
        };
        use helldive_protocol::traits::ProviderErrorKind;
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        use tokio::net::TcpListener;

        use super::{build_http_client, send_checked_request};

        let target_hits = Arc::new(AtomicUsize::new(0));
        let th = Arc::clone(&target_hits);
        let evil = TcpListener::bind("127.0.0.1:0").await.expect("bind evil");
        let evil_addr = evil.local_addr().expect("evil addr");
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = evil.accept().await {
                th.fetch_add(1, Ordering::SeqCst);
                let mut buf = [0u8; 1024];
                let _ = sock.read(&mut buf).await;
                let _ = sock
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                    .await;
            }
        });

        let redir = TcpListener::bind("127.0.0.1:0").await.expect("bind redir");
        let redir_addr = redir.local_addr().expect("redir addr");
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = redir.accept().await {
                let mut buf = [0u8; 1024];
                let _ = sock.read(&mut buf).await;
                let resp = format!(
                    "HTTP/1.1 302 Found\r\nLocation: http://{evil_addr}/secret\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });

        let base_url = format!("http://{redir_addr}");
        let store = MemoryConsentStore::new();
        let policy = EgressPolicy {
            source: RequestSource::Mcp,
            allowed_providers: Vec::new(),
            allowed_deciders: Vec::new(),
            keep_local: true,
            planner_locality: PlannerLocality::Local,
            only_named_hosted: true,
            named_hosted_planners: Vec::new(),
            named_hosted_deciders: Vec::new(),
            named_hosted_speech: Vec::new(),
        };
        let decision = check_egress(
            &store,
            &policy,
            &EgressRequest {
                role: EgressRole::Planner,
                provider: "lmstudio",
                model: "local-m",
                endpoint: EgressEndpoint::Network {
                    base_url: &base_url,
                    locality: &OllamaLocality::Local,
                },
                recipients: &["lmstudio"],
            },
        );
        assert!(decision.is_allowed());

        let client = build_http_client(&base_url, Duration::from_secs(5)).expect("client");
        let redactor = SharedRedactor::new(PrivacyRedactor::new());
        let err = send_checked_request(
            client.get(format!("{base_url}/v1/chat/completions")),
            "LM Studio",
            Duration::from_secs(5),
            &redactor,
        )
        .await
        .expect_err("302 must fail without redirect");
        assert_eq!(err.0.kind, ProviderErrorKind::BadResponse);
        assert!(!err.1);
        assert_eq!(target_hits.load(Ordering::SeqCst), 0);
    }
}
