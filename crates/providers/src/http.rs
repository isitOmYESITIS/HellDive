//! Shared HTTP client builder and base URL safety checks for provider adapters.
//!
//! - Redirects are disabled (`Policy::none()`) so API keys and screenshots only
//!   ever go to the configured host.
//! - Rejects `user:pass@host` credentials in URLs and cleartext `http://` to
//!   non-loopback hosts (unless `allow_cleartext_remote` is explicitly true).
//! - Bypasses system proxies for loopback hosts (`localhost`, `localhost.`,
//!   `127.*.*.*`, `::1`, `[::1]`, `::ffff:127.0.0.1`).

use std::net::IpAddr;
use std::time::Duration;

use helldive_protocol::traits::{ProviderError, ProviderErrorKind};
use reqwest::redirect::Policy;

/// Default total HTTP request timeout (matches local-server guidance in plan).
pub const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(300);

/// Default idle timeout when an open SSE stream stops sending bytes.
pub const DEFAULT_IDLE_TIMEOUT: Duration = Duration::from_secs(30);

/// Default single-retry backoff before the first emitted delta.
pub const DEFAULT_BLIP_DELAY: Duration = Duration::from_millis(200);

/// Validates a provider base URL and returns it without trailing slashes.
pub fn validate_base_url(raw: &str, allow_cleartext_remote: bool) -> Result<String, ProviderError> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(bad_url("base URL is empty or contains invalid characters"));
    }

    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return Err(bad_url("base URL must include http:// or https:// scheme"));
    };
    let scheme_lower = scheme.to_ascii_lowercase();
    if scheme_lower != "https" && scheme_lower != "http" {
        return Err(bad_url("base URL scheme must be https or http"));
    }

    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty() {
        return Err(bad_url("base URL is missing a host"));
    }
    if authority.contains('@') {
        return Err(bad_url("base URL must not embed user:pass@ credentials"));
    }

    let host = extract_host(authority).ok_or_else(|| bad_url("malformed authority in base URL"))?;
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

fn base_url_is_loopback(base_url: &str) -> bool {
    let Some((_scheme, rest)) = base_url.split_once("://") else {
        return false;
    };
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let Some(host) = extract_host(&rest[..authority_end]) else {
        return false;
    };
    is_loopback_host(host)
}

fn extract_host(authority: &str) -> Option<&str> {
    if authority.starts_with('[') {
        let close = authority.find(']')?;
        return Some(&authority[..=close]);
    }
    Some(authority.split(':').next().unwrap_or(authority))
}

fn bad_url(msg: &str) -> ProviderError {
    ProviderError {
        kind: ProviderErrorKind::BadResponse,
        message: msg.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::{is_loopback_host, validate_base_url};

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
        assert!(validate_base_url("ftp://api.openai.com", false).is_err());

        assert!(is_loopback_host("localhost."));
        assert!(is_loopback_host("[::1]"));
        assert!(is_loopback_host("::ffff:127.0.0.1"));
        assert!(!is_loopback_host("api.openai.com"));
    }
}
