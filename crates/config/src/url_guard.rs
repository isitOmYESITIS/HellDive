//! Base URL validation, loopback detection, and proxy-bypass rules.
//!
//! Matches the security policy in `crates/providers/src/http.rs` without
//! pulling `reqwest` or `tokio` into `helldive-config`:
//! - Rejects empty URLs, whitespace, control characters, and backslashes.
//! - Allows only `http://` and `https://`.
//! - Rejects embedded `user:pass@host` credentials.
//! - Rejects cleartext `http://` to non-loopback hosts unless
//!   `allow_cleartext_remote` is explicitly enabled
//!   (`HELLDIVE_ALLOW_CLEARTEXT_BASE_URL=1`).
//! - Recognizes `localhost`, `localhost.`, `127.x.x.x`, `::1`, `[::1]`, and
//!   `::ffff:127.0.0.1` as loopback (proxy bypass required).

use std::net::IpAddr;

/// Environment variable that opts into non-loopback cleartext `http://` URLs.
pub const ALLOW_CLEARTEXT_ENV: &str = "HELLDIVE_ALLOW_CLEARTEXT_BASE_URL";

/// Validates a configured base URL and returns it with trailing slashes trimmed.
pub fn validate_base_url(raw: &str, allow_cleartext_remote: bool) -> Result<String, String> {
    validate_url_with_schemes(raw, "https", "http", allow_cleartext_remote)
}

/// Validates a WebSocket URL (`wss://`, or `ws://` on loopback unless
/// `allow_cleartext_remote` is explicitly enabled).
pub fn validate_ws_url(raw: &str, allow_cleartext_remote: bool) -> Result<String, String> {
    validate_url_with_schemes(raw, "wss", "ws", allow_cleartext_remote)
}

fn validate_url_with_schemes(
    raw: &str,
    secure_scheme: &str,
    cleartext_scheme: &str,
    allow_cleartext_remote: bool,
) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty()
        || trimmed
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    {
        return Err("URL is empty or contains invalid characters".to_owned());
    }

    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return Err(format!(
            "URL must include {cleartext_scheme}:// or {secure_scheme}:// scheme"
        ));
    };
    let scheme_lower = scheme.to_ascii_lowercase();
    if scheme_lower != secure_scheme && scheme_lower != cleartext_scheme {
        return Err(format!(
            "URL scheme must be {secure_scheme} or {cleartext_scheme}"
        ));
    }

    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty() {
        return Err("URL is missing a host".to_owned());
    }
    if authority.contains('@') {
        return Err("URL must not embed user:pass@ credentials".to_owned());
    }

    let host = extract_host(authority).ok_or_else(|| "malformed authority in URL".to_owned())?;
    if host.is_empty() {
        return Err("URL is missing a host".to_owned());
    }

    if scheme_lower == cleartext_scheme && !is_loopback_host(host) && !allow_cleartext_remote {
        return Err(format!(
            "cleartext {cleartext_scheme}:// is allowed only for loopback hosts (set HELLDIVE_ALLOW_CLEARTEXT_BASE_URL=1 to override)"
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

/// Returns `true` when HTTP clients should bypass system proxies for `url`.
#[must_use]
pub fn should_bypass_proxy(url: &str) -> bool {
    let Some((_, rest)) = url.trim().split_once("://") else {
        return false;
    };
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.contains('@') {
        return false;
    }
    extract_host(authority).is_some_and(is_loopback_host)
}

fn extract_host(authority: &str) -> Option<&str> {
    if let Some(rest) = authority.strip_prefix('[') {
        let close = rest.find(']')?;
        let after = &rest[close + 1..];
        if !after.is_empty() && !after.starts_with(':') {
            return None;
        }
        if let Some(port) = after.strip_prefix(':')
            && !is_valid_port(port)
        {
            return None;
        }
        return Some(&authority[..close + 2]);
    }

    // Reject unbracketed multi-colon authorities (malformed IPv6 with port).
    if authority.matches(':').count() > 1 {
        return None;
    }

    if let Some((host, port)) = authority.split_once(':') {
        if !is_valid_port(port) {
            return None;
        }
        return Some(host);
    }

    Some(authority)
}

fn is_valid_port(port: &str) -> bool {
    !port.is_empty()
        && port.bytes().all(|b| b.is_ascii_digit())
        && port.parse::<u16>().is_ok_and(|p| p > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_all_loopback_forms() {
        for host in [
            "localhost",
            "localhost.",
            "LOCALHOST.",
            "127.0.0.1",
            "127.42.1.9",
            "::1",
            "[::1]",
            "::ffff:127.0.0.1",
            "[::ffff:127.0.0.1]",
        ] {
            assert!(is_loopback_host(host), "expected loopback for {host}");
        }
        assert!(!is_loopback_host("example.com"));
        assert!(!is_loopback_host("192.168.1.1"));
    }

    #[test]
    fn validates_urls_and_proxy_bypass() {
        assert_eq!(
            validate_base_url("http://127.0.0.1:11434/", false).unwrap(),
            "http://127.0.0.1:11434"
        );
        assert_eq!(
            validate_base_url("http://[::1]:8080/v1", false).unwrap(),
            "http://[::1]:8080/v1"
        );
        assert_eq!(
            validate_base_url("http://localhost.:1234", false).unwrap(),
            "http://localhost.:1234"
        );
        assert!(should_bypass_proxy("http://127.0.0.1:11434"));
        assert!(should_bypass_proxy("http://[::1]:8080/v1"));
        assert!(!should_bypass_proxy("https://api.openai.com/v1"));

        assert!(validate_base_url("https://api.openai.com/v1", false).is_ok());
        assert!(validate_base_url("http://example.com/v1", false).is_err());
        assert!(validate_base_url("http://example.com/v1", true).is_ok());
        assert!(validate_base_url("https://user:pass@api.openai.com/v1", false).is_err());
        assert!(validate_base_url("https://api.openai.com\\evil", false).is_err());
        assert!(validate_base_url("ftp://example.com", false).is_err());
        assert!(validate_base_url("http://127.0.0.1:notaport", false).is_err());
        assert!(validate_base_url("http://127.0.0.1:0", false).is_err());
        assert!(validate_base_url("http://127.0.0.1:70000", false).is_err());
        assert!(validate_base_url("http://[::1]:65536", false).is_err());

        assert_eq!(
            validate_ws_url("ws://127.0.0.1:9000/", false).unwrap(),
            "ws://127.0.0.1:9000"
        );
        assert!(validate_ws_url("wss://dexter.example.com/ws", false).is_ok());
        assert!(validate_ws_url("ws://dexter.example.com/ws", false).is_err());
        assert!(validate_ws_url("https://dexter.example.com/ws", false).is_err());
        assert!(validate_ws_url("wss://user:pass@dexter.example.com/ws", false).is_err());
    }
}
