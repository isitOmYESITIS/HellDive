use std::fmt;

use crate::iana_tlds::IANA_TLDS;

/// Hard cap on `open` target length in Unicode scalar values (per specification).
pub const MAX_OPEN_CHARS: usize = 200;

/// Sorted lowercase file extensions that also exist as IANA TLDs.
///
/// Bare targets ending in these extensions (e.g. `"notes.md"`, `"backup.zip"`)
/// stay [`OpenTarget::AppOrFolder`] instead of being promoted to `https://`.
/// Explicit `http://` / `https://` URLs using these TLDs are still allowed.
/// Popular domain TLDs (`com`, `net`, `org`, `io`, `ai`, `app`, `in`, etc.)
/// are intentionally never excluded.
pub const EXCLUDED_FILE_EXT_TLDS: &[&str] = &[
    "cab", "java", "map", "md", "mobi", "mov", "pid", "py", "rs", "sh", "tf", "zip",
];

/// Validated target for an `open` command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenTarget {
    /// Validated `http://` or `https://` URL (including promoted bare domains).
    Url(String),
    /// Validated `mailto:` link containing only `subject` and/or `body` params.
    Mailto(String),
    /// Plain app or folder name (not promoted to a URL).
    AppOrFolder(String),
}

/// Non-leaking error returned when an `open` target is rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenError {
    Empty,
    TooLong { max_chars: usize },
    ControlChar,
    DisallowedScheme,
    InvalidUrl,
    InvalidMailto,
    InvalidMailtoParam,
    MailtoBlockedInPrivateMode,
}

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => write!(f, "open target is empty"),
            Self::TooLong { max_chars } => {
                write!(f, "open target exceeds limit of {max_chars} chars")
            }
            Self::ControlChar => write!(f, "open target contains control characters"),
            Self::DisallowedScheme => write!(f, "disallowed URL or URI scheme in open target"),
            Self::InvalidUrl => write!(f, "invalid http/https URL"),
            Self::InvalidMailto => write!(f, "invalid mailto URI"),
            Self::InvalidMailtoParam => {
                write!(f, "mailto URI may only include subject and body parameters")
            }
            Self::MailtoBlockedInPrivateMode => {
                write!(f, "mailto links are blocked in Private mode")
            }
        }
    }
}

impl std::error::Error for OpenError {}

/// Validates and classifies an `open` target string.
///
/// - Allows only `http`, `https`, and `mailto` (`subject` and `body` query
///   parameters only). Rejects `file:`, `javascript:`, `ms-*`, `shell:`,
///   `cmd:`, Windows drive paths, and any other scheme.
/// - Strips a single spoken trailing period (`"Amazon.com."` -> `amazon.com`,
///   `"Notes."` -> `Notes`).
/// - Promotes bare domains to `https://` **only** when their last label is in
///   the embedded IANA TLD list ([`crate::iana_tlds::IANA_TLDS`]) and not in
///   [`EXCLUDED_FILE_EXT_TLDS`]. Unknown TLDs are never promoted to a URL.
/// - Refuses `mailto:` when `private_mode` is `true`.
pub fn validate_open_target(raw: &str, private_mode: bool) -> Result<OpenTarget, OpenError> {
    if raw.chars().any(char::is_control) {
        return Err(OpenError::ControlChar);
    }

    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(OpenError::Empty);
    }
    if trimmed.chars().count() > MAX_OPEN_CHARS {
        return Err(OpenError::TooLong {
            max_chars: MAX_OPEN_CHARS,
        });
    }

    let candidate = strip_single_trailing_period(trimmed);
    if candidate.is_empty() {
        return Err(OpenError::Empty);
    }

    if let Some((scheme, rest)) = split_scheme(candidate) {
        return match scheme.as_str() {
            "http" | "https" => validate_http_url(&scheme, rest),
            "mailto" => {
                if private_mode {
                    return Err(OpenError::MailtoBlockedInPrivateMode);
                }
                validate_mailto(rest)
            }
            _ => Err(OpenError::DisallowedScheme),
        };
    }

    if let Some(url) = try_promote_bare_domain(candidate) {
        return Ok(OpenTarget::Url(url));
    }

    Ok(OpenTarget::AppOrFolder(candidate.to_owned()))
}

fn strip_single_trailing_period(input: &str) -> &str {
    input.strip_suffix('.').unwrap_or(input).trim_end()
}

fn split_scheme(input: &str) -> Option<(String, &str)> {
    let colon_idx = input.find(':')?;
    let prefix = &input[..colon_idx];
    let first_delim = input.find(['/', '?', '#', '\\']);

    if let Some(delim_idx) = first_delim
        && delim_idx < colon_idx
    {
        return None;
    }

    if prefix.is_empty() {
        return None;
    }

    let mut bytes = prefix.bytes();
    let first = bytes.next()?;
    if !first.is_ascii_alphabetic() {
        return None;
    }
    if !bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.')) {
        return None;
    }

    Some((prefix.to_ascii_lowercase(), &input[colon_idx + 1..]))
}

fn validate_http_url(scheme: &str, rest: &str) -> Result<OpenTarget, OpenError> {
    let after_slashes = rest.strip_prefix("//").ok_or(OpenError::InvalidUrl)?;
    let authority_end = after_slashes
        .find(['/', '?', '#'])
        .unwrap_or(after_slashes.len());
    let authority = &after_slashes[..authority_end];
    let tail = &after_slashes[authority_end..];

    if authority.is_empty()
        || authority.contains('@')
        || authority.contains('\\')
        || authority.chars().any(char::is_whitespace)
    {
        return Err(OpenError::InvalidUrl);
    }

    let host = extract_host(authority).ok_or(OpenError::InvalidUrl)?;
    if !is_valid_host(host) {
        return Err(OpenError::InvalidUrl);
    }

    let port_suffix = &authority[host.len()..];
    if !port_suffix.is_empty() {
        let port = port_suffix.strip_prefix(':').ok_or(OpenError::InvalidUrl)?;
        if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
            return Err(OpenError::InvalidUrl);
        }
        if port.parse::<u16>().is_err() {
            return Err(OpenError::InvalidUrl);
        }
    }

    Ok(OpenTarget::Url(format!(
        "{scheme}://{}{port_suffix}{tail}",
        host.to_ascii_lowercase()
    )))
}

fn validate_mailto(rest: &str) -> Result<OpenTarget, OpenError> {
    let lower = rest.to_ascii_lowercase();
    if lower.contains("%0d") || lower.contains("%0a") {
        return Err(OpenError::ControlChar);
    }

    let (recipient, query) = match rest.split_once('?') {
        Some((addr, q)) => (addr, Some(q)),
        None => (rest, None),
    };

    let (local, domain) = recipient.split_once('@').ok_or(OpenError::InvalidMailto)?;
    if local.is_empty()
        || domain.is_empty()
        || recipient.chars().any(char::is_whitespace)
        || domain.contains('@')
        || recipient.contains(['#', ';'])
    {
        return Err(OpenError::InvalidMailto);
    }

    if let Some(q) = query
        && !q.is_empty()
    {
        for pair in q.split('&') {
            if pair.is_empty() {
                return Err(OpenError::InvalidMailtoParam);
            }
            let (key, _val) = pair.split_once('=').ok_or(OpenError::InvalidMailtoParam)?;
            if !key.eq_ignore_ascii_case("subject") && !key.eq_ignore_ascii_case("body") {
                return Err(OpenError::InvalidMailtoParam);
            }
        }
    }

    Ok(OpenTarget::Mailto(format!("mailto:{rest}")))
}

fn try_promote_bare_domain(candidate: &str) -> Option<String> {
    let host_end = candidate.find(['/', '?', '#']).unwrap_or(candidate.len());
    let host = &candidate[..host_end];
    let tail = &candidate[host_end..];

    if host.is_empty() || host.contains('@') || host.chars().any(char::is_whitespace) {
        return None;
    }

    let (_first, tld) = host.rsplit_once('.')?;
    if !is_valid_domain_labels(host) {
        return None;
    }

    let tld_lower = tld.to_ascii_lowercase();
    if EXCLUDED_FILE_EXT_TLDS
        .binary_search(&tld_lower.as_str())
        .is_ok()
    {
        return None;
    }
    if IANA_TLDS.binary_search(&tld_lower.as_str()).is_err() {
        return None;
    }

    Some(format!("https://{}{tail}", host.to_ascii_lowercase()))
}

fn extract_host(authority: &str) -> Option<&str> {
    if authority.starts_with('[') {
        let close = authority.find(']')?;
        return Some(&authority[..=close]);
    }
    Some(authority.split(':').next().unwrap_or(authority))
}

fn is_valid_host(host: &str) -> bool {
    if host.starts_with('[') && host.ends_with(']') {
        let inner = &host[1..host.len() - 1];
        return !inner.is_empty()
            && inner
                .bytes()
                .all(|b| b.is_ascii_hexdigit() || b == b':' || b == b'.');
    }
    is_valid_domain_labels(host)
}

fn is_valid_domain_labels(host: &str) -> bool {
    let labels: Vec<&str> = host.split('.').collect();
    if labels.is_empty() {
        return false;
    }
    labels.iter().all(|label| {
        !label.is_empty()
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    })
}

#[cfg(test)]
mod tests {
    use super::{MAX_OPEN_CHARS, OpenError, OpenTarget, validate_open_target};

    #[test]
    fn allows_http_https_and_mailto_with_safe_params() {
        assert_eq!(
            validate_open_target("https://GitHub.com/trending", false),
            Ok(OpenTarget::Url("https://github.com/trending".to_owned()))
        );
        assert_eq!(
            validate_open_target("http://127.0.0.1:8080/health", false),
            Ok(OpenTarget::Url("http://127.0.0.1:8080/health".to_owned()))
        );
        assert_eq!(
            validate_open_target("mailto:team@example.com?subject=Hi&body=Hello", false),
            Ok(OpenTarget::Mailto(
                "mailto:team@example.com?subject=Hi&body=Hello".to_owned()
            ))
        );
    }

    #[test]
    fn rejects_disallowed_schemes_credentials_and_bad_mailto() {
        let disallowed = [
            "file:///C:/Windows/System32/cmd.exe",
            "javascript:alert(1)",
            "data:text/html,hi",
            "ms-settings:privacy",
            "ms-windows-store://home",
            "shell:RecycleBinFolder",
            "cmd:calc",
            "C:\\Windows\\notepad.exe",
        ];
        for target in disallowed {
            assert_eq!(
                validate_open_target(target, false),
                Err(OpenError::DisallowedScheme),
                "expected DisallowedScheme for `{target}`"
            );
        }

        assert_eq!(
            validate_open_target("https://user:pass@example.com", false),
            Err(OpenError::InvalidUrl)
        );
        assert_eq!(
            validate_open_target("https://example.com\\evil.com", false),
            Err(OpenError::InvalidUrl)
        );
        assert_eq!(
            validate_open_target("mailto:a@b.com;bcc=evil@c.com", false),
            Err(OpenError::InvalidMailto)
        );
        assert_eq!(
            validate_open_target("mailto:a@b.com?cc=c@d.com", false),
            Err(OpenError::InvalidMailtoParam)
        );
        assert_eq!(
            validate_open_target("mailto:a@b.com?attach=secret.txt", false),
            Err(OpenError::InvalidMailtoParam)
        );
        assert_eq!(
            validate_open_target("mailto:a@b.com?subject=Hi%0d%0aBcc:x@y.com", false),
            Err(OpenError::ControlChar)
        );
        assert_eq!(
            validate_open_target("mailto:a@b.com", true),
            Err(OpenError::MailtoBlockedInPrivateMode)
        );
    }

    #[test]
    fn handles_spoken_trailing_period_and_unknown_tlds() {
        assert_eq!(
            validate_open_target("Amazon.com.", false),
            Ok(OpenTarget::Url("https://amazon.com".to_owned()))
        );
        assert_eq!(
            validate_open_target("github.com/trending", false),
            Ok(OpenTarget::Url("https://github.com/trending".to_owned()))
        );
        assert_eq!(
            validate_open_target("Notes.", false),
            Ok(OpenTarget::AppOrFolder("Notes".to_owned()))
        );
        assert_eq!(
            validate_open_target("Downloads", false),
            Ok(OpenTarget::AppOrFolder("Downloads".to_owned()))
        );
        // Unknown TLD must never be promoted to a URL.
        assert_eq!(
            validate_open_target("example.notarealtld", false),
            Ok(OpenTarget::AppOrFolder("example.notarealtld".to_owned()))
        );
        assert_eq!(
            validate_open_target("notes.local/path", false),
            Ok(OpenTarget::AppOrFolder("notes.local/path".to_owned()))
        );
    }

    #[test]
    fn enforces_length_and_control_char_limits() {
        let too_long = "a".repeat(MAX_OPEN_CHARS + 1);
        assert_eq!(
            validate_open_target(&too_long, false),
            Err(OpenError::TooLong {
                max_chars: MAX_OPEN_CHARS,
            })
        );
        assert_eq!(
            validate_open_target("Notepad\nrm", false),
            Err(OpenError::ControlChar)
        );
    }

    #[test]
    fn iana_tld_table_and_exclusions_are_sorted_and_ascii() {
        assert!(super::IANA_TLDS.len() > 1000);
        for pair in super::IANA_TLDS.windows(2) {
            assert!(pair[0] < pair[1], "IANA_TLDS not strictly sorted: {pair:?}");
        }
        assert!(
            super::IANA_TLDS
                .iter()
                .all(|t| !t.is_empty() && t.is_ascii() && *t == t.to_ascii_lowercase())
        );

        for pair in super::EXCLUDED_FILE_EXT_TLDS.windows(2) {
            assert!(
                pair[0] < pair[1],
                "EXCLUDED_FILE_EXT_TLDS not strictly sorted: {pair:?}"
            );
        }
        for ext in super::EXCLUDED_FILE_EXT_TLDS {
            assert!(
                super::IANA_TLDS.binary_search(ext).is_ok(),
                "excluded extension `{ext}` is not in IANA_TLDS"
            );
        }
        for protected in ["com", "net", "org", "io", "ai", "app", "in"] {
            assert!(
                super::EXCLUDED_FILE_EXT_TLDS
                    .binary_search(&protected)
                    .is_err(),
                "popular TLD `{protected}` must never be excluded"
            );
            assert!(super::IANA_TLDS.binary_search(&protected).is_ok());
        }
    }

    #[test]
    fn keeps_excluded_file_extensions_as_files_but_allows_explicit_urls_and_full_tlds() {
        let files = [
            "notes.md",
            "notes.md.",
            "backup.zip",
            "script.py",
            "run.sh",
            "main.rs",
            "clip.mov",
            "update.cab",
            "Main.java",
            "bundle.js.map",
            "book.mobi",
            "server.pid",
            "main.tf",
        ];
        for file in files {
            let expected = file.strip_suffix('.').unwrap_or(file);
            assert_eq!(
                validate_open_target(file, false),
                Ok(OpenTarget::AppOrFolder(expected.to_owned())),
                "file `{file}` must not be promoted to a URL"
            );
        }

        // Explicit schemes remain allowed even on excluded TLDs.
        assert_eq!(
            validate_open_target("https://example.sh/docs", false),
            Ok(OpenTarget::Url("https://example.sh/docs".to_owned()))
        );
        assert_eq!(
            validate_open_target("https://example.zip", false),
            Ok(OpenTarget::Url("https://example.zip".to_owned()))
        );
        assert_eq!(
            validate_open_target("https://example.rs/book", false),
            Ok(OpenTarget::Url("https://example.rs/book".to_owned()))
        );

        // Full IANA TLDs outside the old compact list now promote properly.
        for domain in [
            "example.museum",
            "example.aero",
            "example.tech",
            "example.in",
            "claude.ai",
            "pages.dev",
        ] {
            assert_eq!(
                validate_open_target(domain, false),
                Ok(OpenTarget::Url(format!("https://{domain}"))),
                "expected `{domain}` to promote"
            );
        }
    }
}
