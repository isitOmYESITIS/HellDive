//! Linear-time `regex` rules and backtrack-capped `fancy-regex` lookaround
//! rules for `helldive-gate`.
//!
//! Any runtime failure from `fancy-regex` (including `BacktrackLimitExceeded`)
//! fails closed to [`Verdict::Deny`].

use std::sync::LazyLock;

use fancy_regex::{Regex as FancyRegex, RegexBuilder as FancyRegexBuilder};
use regex::Regex;

use crate::GateReason;

/// Strict backtrack cap applied to every `fancy-regex` pattern.
pub const BACKTRACK_LIMIT: usize = 50_000;

pub(crate) static PS_ENCODED_FLAG_RE: LazyLock<Regex> = LazyLock::new(|| {
    // Matches `-ec`/`/ec` and `-e`/`/e` through `-encodedcommand` (all short
    // unambiguous forms), optionally followed by `:value`.
    Regex::new(
        r"^[-/](?:e|ec|en|enc|enco|encod|encode|encoded|encodedc|encodedco|encodedcom|encodedcomm|encodedcomma|encodedcomman|encodedcommand)(?::|$)",
    )
    .expect("valid static regex")
});

pub(crate) static DEFENDER_FLAG_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^[-/](?:disable(?:realtimemonitoring|ioavprotection|behaviormonitoring|scriptscanning)|exclusion(?:path|process|extension|ipaddress))(?::|$)",
    )
    .expect("valid static regex")
});

pub(crate) static FETCH_EXEC_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"\b(?:curl|wget|iwr|irm|invoke-webrequest|invoke-restmethod)(?:\.exe)?\b[^;\n\r]*?(?:\||&&|;)\s*(?:cmd|powershell|pwsh|sh|bash|zsh|python3?|node|perl|ruby|iex|invoke-expression)(?:\.exe)?\b|\b(?:curl|wget|iwr|irm|invoke-webrequest|invoke-restmethod)(?:\.exe)?\b[^\n\r]*scriptblock\]?\s*::\s*create\b",
    )
    .expect("valid static regex")
});

pub(crate) static POSIX_DD_IF_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\bif\s*=").expect("valid static regex"));

pub(crate) static POSIX_MKFS_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^mkfs(?:\.[a-z0-9_+-]+)?$").expect("valid static regex"));

pub(crate) static FORK_BOMB_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r":\s*\(\s*\)\s*\{\s*:\s*\|\s*:\s*&\s*\}\s*;\s*:").expect("valid static regex")
});

pub(crate) static UNEXPANDED_VAR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"%(?:[a-z_][a-z0-9_]*)%|!(?:[a-z_][a-z0-9_]*)!|\$(?:\{[a-z_][a-z0-9_:-]*\}|[a-z_][a-z0-9_:-]*)",
    )
    .expect("valid static regex")
});

pub(crate) static SHELL_ARG_HINT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:/[a-z][a-z0-9]*|-[a-z][a-z0-9-]*|[a-z]:\\|[a-z]:$)")
        .expect("valid static regex")
});

// Deterministic Layer 3 / Layer 2 / Layer 4 category matchers.
pub(crate) static SEND_TERM_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b(?:send|submit|post|publish|reply|forward|share|upload|email|tweet)\b")
        .expect("valid static regex")
});

pub(crate) static DELETE_TERM_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"\b(?:delete|erase|remove|destroy|wipe|purge|clear|reset|drop|truncate|uninstall|trash|discard|overwrite|replace|permanently|irreversible)\b|\bformat\s+(?:disk|drive|volume|partition|usb|sd\s*card|[a-z]:)|cannot be undone",
    )
    .expect("valid static regex")
});

pub(crate) static DIALOG_DELETE_TERM_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"\b(?:delete|erase|remove|destroy|wipe|purge|clear|reset|drop|truncate|uninstall|trash|discard|overwrite|replace|format|permanently|irreversible)\b|cannot be undone",
    )
    .expect("valid static regex")
});

pub(crate) static CREDENTIAL_TERM_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"\b(?:password|passwd|passcode|pin|username|user name|login|log in|sign in|signin|sign up|signup|sign|signature|otp|2fa|mfa|verification code|one-time|secret|api key|token|credential|card number|credit card|debit card|cvv|cvc|csc|expiry|expiration|ssn|social security|bank account|routing number|iban)\b",
    )
    .expect("valid static regex")
});

// Lookaround pattern using `fancy-regex` so `"add to cart"` does not trigger
// payment confirmation even when paired with payment phrasing nearby.
pub(crate) static PAY_TERM_EXCLUDING_CART_RE: LazyLock<FancyRegex> = LazyLock::new(|| {
    build_fancy(
        r"(?<!add to )\b(?:pay|payment|buy|purchase|checkout|place order|order|subscribe|charge|transfer|withdraw|deposit|donate|refund|tip|billing|invoice)\b(?!\s+to\s+cart)",
    )
});

pub(crate) static SAFE_BACKOUT_LABEL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:cancel|close|no|dismiss|never\s*mind|back)$").expect("valid static regex")
});

pub(crate) fn build_fancy(pattern: &str) -> FancyRegex {
    FancyRegexBuilder::new(pattern)
        .backtrack_limit(BACKTRACK_LIMIT)
        .build()
        .expect("valid static fancy-regex")
}

/// Evaluates a backtrack-capped `fancy-regex`, converting any runtime error
/// (such as `BacktrackLimitExceeded`) into a fail-closed [`GateReason`].
pub(crate) fn fancy_is_match(re: &FancyRegex, text: &str) -> Result<bool, GateReason> {
    re.is_match(text).map_err(|_| GateReason {
        rule_id: "gate.regex_backtrack_limit",
        message: "Safety regex exceeded backtrack limit; failing closed.",
    })
}
