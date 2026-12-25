//! Pure, zero-I/O secret scrubber and typed-text redactor.
//!
//! - Parser-registered values via [`helldive_lines::TypedTextSink`] are
//!   recorded as [`TypedTextKind::Text`]; callers may monotonically upgrade
//!   their kind to [`TypedTextKind::Password`], [`TypedTextKind::Card`],
//!   [`TypedTextKind::Otp`], or [`TypedTextKind::Secret`] (a later `Text`
//!   registration never downgrades a more sensitive kind).
//! - Values of 1 to 3 Unicode scalar values are redacted **only as whole
//!   tokens**, for every [`TypedTextKind`] (including `Unknown`), never as
//!   substrings inside longer words (e.g., `"a"` never damages `"data"` and
//!   `"the"` never damages `"there"`).
//! - Typed text is cleared **per task, only after the last storage write** via
//!   [`PrivacyRedactor::clear_typed_text_after_flush`] (or
//!   [`TypedTextRedactor::clear_after_storage_flush`]). Remembered API keys in
//!   [`SecretScrubber`] are retained across tasks.
//! - If the typed-text entry cap is exceeded, no older entry is silently
//!   dropped; scrubbing withholds the text with [`TYPED_OVERFLOW_PLACEHOLDER`]
//!   until cleared after the task's last storage write.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, Mutex};

use helldive_lines::TypedTextSink;
use regex::Regex;
use std::sync::LazyLock;

/// Placeholder replacing detected or remembered secrets.
pub const SECRET_PLACEHOLDER: &str = "[REDACTED_SECRET]";

/// Returned when a [`SharedRedactor`] lock is poisoned (fail-closed).
pub const REDACTOR_UNAVAILABLE_PLACEHOLDER: &str = "[REDACTED: redactor unavailable]";

/// Returned whenever the typed-text buffer cap is hit (fail-closed; never
/// silently drops an entry and emits raw text).
pub const TYPED_OVERFLOW_PLACEHOLDER: &str =
    "[REDACTED: typed-text buffer limit reached; text withheld]";

/// Default cap on distinct remembered typed-text entries per task.
pub const MAX_TYPED_ENTRIES: usize = 512;

/// Environment variable names used by HellDive for API keys and tokens.
///
/// Metadata only: this module never reads environment variables directly.
pub const KNOWN_SECRET_ENV_NAMES: &[&str] = &[
    "OPENAI_API_KEY",
    "ANTHROPIC_API_KEY",
    "GEMINI_API_KEY",
    "GOOGLE_API_KEY",
    "OPENROUTER_API_KEY",
    "DEEPSEEK_API_KEY",
    "AI_GATEWAY_API_KEY",
    "OPENAI_COMPATIBLE_API_KEY",
    "OLLAMA_API_KEY",
    "TYPESAFE_API_KEY",
    "DASHSCOPE_API_KEY",
    "DEEPGRAM_API_KEY",
    "HELLDIVE_DEXTER_KEY",
    "HELLDIVE_MCP_TOKEN",
    "HELLDIVE_OWNER_TOKEN",
];

static BEARER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(bearer\s+)([A-Za-z0-9._~+/=-]{8,})").expect("valid static regex")
});

static KNOWN_PREFIX_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"\b(?:sk-ant-[A-Za-z0-9_-]{16,}|sk-or-(?:v1-)?[A-Za-z0-9_-]{16,}|sk-[A-Za-z0-9_-]{20,}|AIza[A-Za-z0-9_-]{20,}|ghp_[A-Za-z0-9]{20,}|gho_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,}|xox[bpars]-[A-Za-z0-9-]{10,}|AKIA[0-9A-Z]{16})\b",
    )
    .expect("valid static regex")
});

static KV_SECRET_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)(?:^|[^A-Za-z0-9_-])["']?(?:[A-Za-z0-9_-]+[_-])?(?:api[_-]?key|access[_-]?token|auth[_-]?token|client[_-]?secret|token|secret|password|passwd)["']?\s*[:=]\s*(?:"((?:\\.|[^"\\])+)"|'((?:\\.|[^'\\])+)'|([^\s"',;&}]{4,}))"#,
    )
    .expect("valid static regex")
});

static ENV_NAME_KV_RE: LazyLock<Regex> = LazyLock::new(|| {
    let names = KNOWN_SECRET_ENV_NAMES
        .iter()
        .map(|name| regex::escape(name))
        .collect::<Vec<_>>()
        .join("|");
    let pattern = format!(
        r#"(?i)(?:^|[^A-Za-z0-9_-])["']?(?:{names})["']?\s*[:=]\s*(?:"((?:\\.|[^"\\])+)"|'((?:\\.|[^'\\])+)'|([^\s"',;&}}]+))"#,
    );
    Regex::new(&pattern).expect("valid static env-name regex")
});

/// Sensitivity label emitted in `[typed N chars: kind]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TypedTextKind {
    /// Default kind assigned to parser-registered text via [`TypedTextSink`].
    Text,
    /// Unclassified typed value.
    Unknown,
    /// Generic secret value.
    Secret,
    /// One-time / 2FA code.
    Otp,
    /// Payment card number / CVV / billing field.
    Card,
    /// Password / passphrase field.
    Password,
}

impl TypedTextKind {
    /// Short lowercase label formatted into `[typed N chars: kind]`.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Unknown => "unknown",
            Self::Secret => "secret",
            Self::Otp => "otp",
            Self::Card => "card",
            Self::Password => "password",
        }
    }
}

/// Pure secret scrubber for remembered API keys, Bearer tokens, common key
/// prefixes, and `key=value` secret assignments.
///
/// Its `Debug` implementation prints only the number of remembered secrets.
#[derive(Clone, Default)]
pub struct SecretScrubber {
    secrets: Vec<String>,
}

impl fmt::Debug for SecretScrubber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SecretScrubber")
            .field("count", &self.secrets.len())
            .finish()
    }
}

impl SecretScrubber {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a secret value to scrub (ignores empty strings; deduplicates).
    pub fn remember_secret(&mut self, value: &str) {
        if value.is_empty() {
            return;
        }
        if !self.secrets.iter().any(|s| s == value) {
            self.secrets.push(value.to_owned());
        }
        let json_escaped = escape_json_inner(value);
        if json_escaped != value && !self.secrets.iter().any(|s| s == &json_escaped) {
            self.secrets.push(json_escaped);
        }
    }

    /// Returns the number of stored secret strings (including escaped forms).
    #[must_use]
    pub fn len(&self) -> usize {
        self.secrets.len()
    }

    /// Returns `true` if no secrets are currently remembered.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.secrets.is_empty()
    }

    /// Scrubs all remembered secrets and known secret patterns from `input`.
    #[must_use]
    pub fn scrub(&self, input: &str) -> String {
        let mut spans = Vec::new();
        self.collect_spans(input, &mut spans);
        apply_spans(input, spans)
    }

    fn collect_spans(&self, input: &str, spans: &mut Vec<Span>) {
        // Remembered secrets first (longest-first).
        let mut ordered: Vec<&str> = self.secrets.iter().map(String::as_str).collect();
        ordered.sort_by_key(|s| std::cmp::Reverse(s.chars().count()));

        for secret in ordered {
            let whole_token_only = secret.chars().count() <= 3;
            collect_matches(input, secret, whole_token_only, SpanPriority::Secret, spans);
        }

        // Pattern-based secret scrubbing (linear regexes).
        for caps in BEARER_RE.captures_iter(input) {
            if let Some(tok) = caps.get(2) {
                spans.push(Span {
                    start: tok.start(),
                    end: tok.end(),
                    priority: SpanPriority::Secret,
                });
            }
        }

        for m in KNOWN_PREFIX_RE.find_iter(input) {
            spans.push(Span {
                start: m.start(),
                end: m.end(),
                priority: SpanPriority::Secret,
            });
        }

        for re in [&*KV_SECRET_RE, &*ENV_NAME_KV_RE] {
            for caps in re.captures_iter(input) {
                if let Some(val) = caps.get(1).or_else(|| caps.get(2)).or_else(|| caps.get(3)) {
                    spans.push(Span {
                        start: val.start(),
                        end: val.end(),
                        priority: SpanPriority::Secret,
                    });
                }
            }
        }
    }
}

/// Pure typed-text redactor plugging directly into [`TypedTextSink`].
///
/// Its `Debug` implementation never exposes stored values.
#[derive(Clone)]
pub struct TypedTextRedactor {
    entries: BTreeMap<String, TypedTextKind>,
    max_entries: usize,
    overflowed: bool,
}

impl fmt::Debug for TypedTextRedactor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TypedTextRedactor")
            .field("count", &self.entries.len())
            .field("max_entries", &self.max_entries)
            .field("overflowed", &self.overflowed)
            .finish()
    }
}

impl Default for TypedTextRedactor {
    fn default() -> Self {
        Self::new()
    }
}

impl TypedTextRedactor {
    /// Creates a redactor with [`MAX_TYPED_ENTRIES`] capacity.
    #[must_use]
    pub fn new() -> Self {
        Self::with_max_entries(MAX_TYPED_ENTRIES)
    }

    /// Creates a redactor with a custom entry cap (`0` immediately fails
    /// closed to overflow on the first non-empty entry).
    #[must_use]
    pub fn with_max_entries(max_entries: usize) -> Self {
        Self {
            entries: BTreeMap::new(),
            max_entries,
            overflowed: false,
        }
    }

    /// Records `text` with `kind`, monotonically upgrading existing entries.
    ///
    /// If inserting a distinct new value would exceed `max_entries`, sets
    /// `overflowed = true` and **never drops an existing entry**.
    pub fn record_with_kind(&mut self, text: &str, kind: TypedTextKind) {
        if text.is_empty() {
            return;
        }
        if let Some(existing) = self.entries.get_mut(text) {
            if kind > *existing {
                *existing = kind;
            }
            return;
        }
        if self.entries.len() >= self.max_entries {
            self.overflowed = true;
            return;
        }
        self.entries.insert(text.to_owned(), kind);
    }

    /// Monotonically upgrades an entry's kind (e.g., from parser-default
    /// [`TypedTextKind::Text`] to [`TypedTextKind::Password`],
    /// [`TypedTextKind::Card`], or [`TypedTextKind::Otp`]).
    pub fn upgrade_kind(&mut self, text: &str, kind: TypedTextKind) {
        self.record_with_kind(text, kind);
    }

    /// Clears remembered typed text and resets the overflow flag.
    ///
    /// Contract: call **per task, only after the last storage write completes**.
    pub fn clear_after_storage_flush(&mut self) {
        self.entries.clear();
        self.overflowed = false;
    }

    /// Returns `true` when the entry cap was exceeded since the last flush.
    #[must_use]
    pub fn is_overflowed(&self) -> bool {
        self.overflowed
    }

    /// Returns the number of distinct typed-text entries currently tracked.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` when no typed-text entries are tracked.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Scrubs registered typed text from `input`.
    ///
    /// Returns [`TYPED_OVERFLOW_PLACEHOLDER`] when the entry cap was hit.
    #[must_use]
    pub fn scrub(&self, input: &str) -> String {
        if self.overflowed {
            return TYPED_OVERFLOW_PLACEHOLDER.to_owned();
        }
        let mut spans = Vec::new();
        self.collect_spans(input, &mut spans);
        apply_spans(input, spans)
    }

    fn collect_spans(&self, input: &str, spans: &mut Vec<Span>) {
        let mut ordered: Vec<(&str, TypedTextKind)> =
            self.entries.iter().map(|(k, v)| (k.as_str(), *v)).collect();
        // Longest-first, then highest sensitivity first.
        ordered.sort_by_key(|(val, kind)| {
            (
                std::cmp::Reverse(val.chars().count()),
                std::cmp::Reverse(*kind),
            )
        });

        for (value, kind) in ordered {
            let whole_token_only = value.chars().count() <= 3;
            let priority = SpanPriority::Typed(kind);
            collect_matches(input, value, whole_token_only, priority, spans);

            let json_escaped = escape_json_inner(value);
            if json_escaped != value {
                collect_matches(input, &json_escaped, whole_token_only, priority, spans);
            }
        }
    }
}

impl TypedTextSink for TypedTextRedactor {
    fn record_typed_text(&mut self, text: &str) {
        self.record_with_kind(text, TypedTextKind::Text);
    }
}

/// Combined secret + typed-text redactor for logs, DB writes, and UI errors.
#[derive(Clone, Default)]
pub struct PrivacyRedactor {
    secrets: SecretScrubber,
    typed: TypedTextRedactor,
}

impl fmt::Debug for PrivacyRedactor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PrivacyRedactor")
            .field("secrets", &self.secrets)
            .field("typed", &self.typed)
            .finish()
    }
}

impl PrivacyRedactor {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn with_max_typed_entries(max_entries: usize) -> Self {
        Self {
            secrets: SecretScrubber::new(),
            typed: TypedTextRedactor::with_max_entries(max_entries),
        }
    }

    pub fn remember_secret(&mut self, value: &str) {
        self.secrets.remember_secret(value);
    }

    pub fn record_typed_with_kind(&mut self, text: &str, kind: TypedTextKind) {
        self.typed.record_with_kind(text, kind);
    }

    pub fn upgrade_typed_kind(&mut self, text: &str, kind: TypedTextKind) {
        self.typed.upgrade_kind(text, kind);
    }

    /// Clears per-task typed text after the task's last storage write.
    /// Remembered API keys/secrets are kept.
    pub fn clear_typed_text_after_flush(&mut self) {
        self.typed.clear_after_storage_flush();
    }

    #[must_use]
    pub fn is_typed_overflowed(&self) -> bool {
        self.typed.is_overflowed()
    }

    /// Scrubs secrets and typed text in one non-overlapping pass so
    /// placeholders are never corrupted by shorter values.
    #[must_use]
    pub fn scrub_all(&self, input: &str) -> String {
        if self.typed.is_overflowed() {
            return TYPED_OVERFLOW_PLACEHOLDER.to_owned();
        }
        let mut spans = Vec::new();
        self.secrets.collect_spans(input, &mut spans);
        self.typed.collect_spans(input, &mut spans);
        apply_spans(input, spans)
    }

    /// Convenience alias for `helldive-storage` to call before every write.
    #[must_use]
    pub fn scrub_for_storage(&self, input: &str) -> String {
        self.scrub_all(input)
    }
}

impl TypedTextSink for PrivacyRedactor {
    fn record_typed_text(&mut self, text: &str) {
        self.typed.record_typed_text(text);
    }
}

/// Thread-safe handle sharing one [`PrivacyRedactor`] between
/// `helldive-lines`'s `LineParser` and P1's `helldive-storage`.
///
/// Fails closed: if the mutex is poisoned, [`Self::scrub_for_storage`] returns
/// [`REDACTOR_UNAVAILABLE_PLACEHOLDER`] instead of raw input.
#[derive(Clone, Default)]
pub struct SharedRedactor(Arc<Mutex<PrivacyRedactor>>);

impl fmt::Debug for SharedRedactor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0.lock() {
            Ok(guard) => fmt::Debug::fmt(&*guard, f),
            Err(_) => f.write_str("SharedRedactor { poisoned: true }"),
        }
    }
}

impl SharedRedactor {
    #[must_use]
    pub fn new(redactor: PrivacyRedactor) -> Self {
        Self(Arc::new(Mutex::new(redactor)))
    }

    pub fn remember_secret(&self, value: &str) {
        if let Ok(mut guard) = self.0.lock() {
            guard.remember_secret(value);
        }
    }

    pub fn record_typed_with_kind(&self, text: &str, kind: TypedTextKind) {
        if let Ok(mut guard) = self.0.lock() {
            guard.record_typed_with_kind(text, kind);
        }
    }

    pub fn upgrade_typed_kind(&self, text: &str, kind: TypedTextKind) {
        if let Ok(mut guard) = self.0.lock() {
            guard.upgrade_typed_kind(text, kind);
        }
    }

    pub fn clear_typed_text_after_flush(&self) {
        if let Ok(mut guard) = self.0.lock() {
            guard.clear_typed_text_after_flush();
        }
    }

    #[must_use]
    pub fn scrub_for_storage(&self, input: &str) -> String {
        match self.0.lock() {
            Ok(guard) => guard.scrub_for_storage(input),
            Err(_) => REDACTOR_UNAVAILABLE_PLACEHOLDER.to_owned(),
        }
    }
}

impl TypedTextSink for SharedRedactor {
    fn record_typed_text(&mut self, text: &str) {
        if let Ok(mut guard) = self.0.lock() {
            guard.record_typed_text(text);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum SpanPriority {
    Typed(TypedTextKind),
    Secret,
}

struct Span {
    start: usize,
    end: usize,
    priority: SpanPriority,
}

fn collect_matches(
    input: &str,
    needle: &str,
    whole_token_only: bool,
    priority: SpanPriority,
    spans: &mut Vec<Span>,
) {
    if needle.is_empty() {
        return;
    }

    let mut search_from = 0;
    while let Some(rel_idx) = input[search_from..].find(needle) {
        let start = search_from + rel_idx;
        let end = start + needle.len();
        let next_step = start + input[start..].chars().next().map_or(1, char::len_utf8);

        if !whole_token_only || is_whole_token_boundary(input, start, end) {
            spans.push(Span {
                start,
                end,
                priority,
            });
        }
        // Always step by one character so overlapping self-matches (e.g.,
        // `"aaa"` inside `"aaaa"`) are all captured and merged.
        search_from = next_step;
    }
}

fn is_whole_token_boundary(input: &str, start: usize, end: usize) -> bool {
    let before_ok = input[..start]
        .chars()
        .next_back()
        .is_none_or(|c| !c.is_alphanumeric());
    let after_ok = input[end..]
        .chars()
        .next()
        .is_none_or(|c| !c.is_alphanumeric());
    before_ok && after_ok
}

fn apply_spans(input: &str, mut spans: Vec<Span>) -> String {
    if spans.is_empty() {
        return input.to_owned();
    }
    spans.sort_by_key(|s| (s.start, std::cmp::Reverse(s.end)));

    // Merge overlapping or nested spans so no portion of any candidate survives.
    let mut merged: Vec<Span> = Vec::with_capacity(spans.len());
    for span in spans {
        if let Some(last) = merged.last_mut()
            && span.start < last.end
        {
            last.end = last.end.max(span.end);
            last.priority = last.priority.max(span.priority);
        } else {
            merged.push(span);
        }
    }

    let mut out = String::with_capacity(input.len());
    let mut cursor = 0;
    for span in merged {
        if span.start < cursor || span.end > input.len() {
            continue;
        }
        out.push_str(&input[cursor..span.start]);
        match span.priority {
            SpanPriority::Secret => out.push_str(SECRET_PLACEHOLDER),
            SpanPriority::Typed(kind) => {
                let char_count = input[span.start..span.end].chars().count();
                out.push_str(&format!("[typed {char_count} chars: {}]", kind.label()));
            }
        }
        cursor = span.end;
    }
    out.push_str(&input[cursor..]);
    out
}

fn escape_json_inner(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use helldive_lines::LineParser;

    use super::{
        PrivacyRedactor, REDACTOR_UNAVAILABLE_PLACEHOLDER, SECRET_PLACEHOLDER, SecretScrubber,
        SharedRedactor, TYPED_OVERFLOW_PLACEHOLDER, TypedTextKind, TypedTextRedactor,
    };

    #[test]
    fn scrubs_fake_secrets_and_preserves_harmless_text() {
        let fake_key = "fake-vendor-key-987654321\"tail";
        let mut scrubber = SecretScrubber::new();
        scrubber.remember_secret(fake_key);

        assert!(!format!("{scrubber:?}").contains("fake-vendor-key"));

        assert_eq!(
            scrubber.scrub(&format!("err: {fake_key}")),
            format!("err: {SECRET_PLACEHOLDER}")
        );
        // JSON-escaped form is also caught.
        let json_msg = r#"{"err":"fake-vendor-key-987654321\"tail"}"#;
        assert_eq!(
            scrubber.scrub(json_msg),
            format!(r#"{{"err":"{SECRET_PLACEHOLDER}"}}"#)
        );

        assert_eq!(
            scrubber.scrub("Authorization: Bearer fakeTokenValue123456"),
            format!("Authorization: Bearer {SECRET_PLACEHOLDER}")
        );
        assert_eq!(
            scrubber.scrub("key=sk-ant-fake0123456789abcdef"),
            format!("key={SECRET_PLACEHOLDER}")
        );
        assert_eq!(
            scrubber.scrub("api_key=myFakeApiKeyValue123"),
            format!("api_key={SECRET_PLACEHOLDER}")
        );
        // Prefixed, hyphenated, and quoted JSON keys.
        assert_eq!(
            scrubber.scrub("OPENAI_API_KEY=fakeOpenAi12345"),
            format!("OPENAI_API_KEY={SECRET_PLACEHOLDER}")
        );
        assert_eq!(
            scrubber.scrub(r#"ANTHROPIC_API_KEY="fakeAnth12345""#),
            format!(r#"ANTHROPIC_API_KEY="{SECRET_PLACEHOLDER}""#)
        );
        assert_eq!(
            scrubber.scrub("x-api-key: fakeHeaderKey999"),
            format!("x-api-key: {SECRET_PLACEHOLDER}")
        );
        assert_eq!(
            scrubber.scrub(r#"{"api_key": "fakeJsonKey123", "password":"fakeJsonPw456"}"#),
            format!(r#"{{"api_key": "{SECRET_PLACEHOLDER}", "password":"{SECRET_PLACEHOLDER}"}}"#)
        );
        assert_eq!(
            scrubber.scrub(r#"{"x-api-key":"fakeHyphenJson789"}"#),
            format!(r#"{{"x-api-key":"{SECRET_PLACEHOLDER}"}}"#)
        );

        // Quoted secret values containing spaces (and escaped quotes) redact
        // completely up to their closing quote.
        assert_eq!(
            scrubber.scrub(r#"api_key="my secret with spaces""#),
            format!(r#"api_key="{SECRET_PLACEHOLDER}""#)
        );
        assert_eq!(
            scrubber.scrub("password='single quoted pass phrase'"),
            format!("password='{SECRET_PLACEHOLDER}'")
        );
        assert_eq!(
            scrubber.scrub(r#"{"password": "one \"two\" three"}"#),
            format!(r#"{{"password": "{SECRET_PLACEHOLDER}"}}"#)
        );

        // Every name in KNOWN_SECRET_ENV_NAMES is scrubbed in both `=` and `: `.
        for env_name in super::KNOWN_SECRET_ENV_NAMES {
            let fake = format!("fakeValFor_{env_name}_99");
            assert_eq!(
                scrubber.scrub(&format!("{env_name}={fake}")),
                format!("{env_name}={SECRET_PLACEHOLDER}"),
                "failed `=` for {env_name}"
            );
            assert_eq!(
                scrubber.scrub(&format!("{env_name}: {fake}")),
                format!("{env_name}: {SECRET_PLACEHOLDER}"),
                "failed `: ` for {env_name}"
            );
            assert_eq!(
                scrubber.scrub(&format!(r#"{env_name}="with spaces {fake}""#)),
                format!(r#"{env_name}="{SECRET_PLACEHOLDER}""#),
                "failed quoted spaces for {env_name}"
            );
        }

        // Harmless text must NOT be redacted.
        for harmless in [
            "skating in the park",
            "ask-me anything",
            "API key documentation",
            "password settings menu",
            "order 12345 confirmed",
            "token count: 4096",
            "max_tokens=1000",
        ] {
            assert_eq!(scrubber.scrub(harmless), harmless);
        }
    }

    #[test]
    fn short_values_redact_only_as_whole_tokens_for_every_kind() {
        let mut redactor = TypedTextRedactor::new();
        redactor.record_with_kind("a", TypedTextKind::Text);
        redactor.record_with_kind("the", TypedTextKind::Text);
        redactor.record_with_kind("99", TypedTextKind::Unknown);
        redactor.record_with_kind("427", TypedTextKind::Card);

        assert_eq!(redactor.scrub("data"), "data");
        assert_eq!(redactor.scrub("there"), "there");
        assert_eq!(redactor.scrub("item 9900"), "item 9900");
        assert_eq!(redactor.scrub("port 4270"), "port 4270");

        assert_eq!(
            redactor.scrub("a cat and the dog"),
            "[typed 1 chars: text] cat and [typed 3 chars: text] dog"
        );
        assert_eq!(
            redactor.scrub("code=99 cvv:427"),
            "code=[typed 2 chars: unknown] cvv:[typed 3 chars: card]"
        );
    }

    #[test]
    fn plugs_into_lines_parser_and_upgrades_kind_monotonically() {
        let shared = SharedRedactor::new(PrivacyRedactor::new());
        let mut parser = LineParser::new(shared.clone());
        let _ = parser.push("type \"canary-pass-77\"\n");
        assert!(parser.finish().is_none());

        // Parser-registered text starts as TypedTextKind::Text.
        assert_eq!(
            shared.scrub_for_storage("typed canary-pass-77"),
            "typed [typed 14 chars: text]"
        );

        // Caller upgrades to Password; later Text registration must NOT downgrade.
        shared.upgrade_typed_kind("canary-pass-77", TypedTextKind::Password);
        let _ = parser.push("type \"canary-pass-77\"\n");
        assert_eq!(
            shared.scrub_for_storage("typed canary-pass-77"),
            "typed [typed 14 chars: password]"
        );
        assert!(!format!("{shared:?}").contains("canary-pass-77"));
    }

    #[test]
    fn cap_overflow_withholds_text_and_clear_resets_only_typed_text() {
        let mut redactor = PrivacyRedactor::with_max_typed_entries(2);
        redactor.remember_secret("fake-api-secret-xyz123");
        redactor.record_typed_with_kind("alpha-one", TypedTextKind::Text);
        redactor.record_typed_with_kind("beta-two", TypedTextKind::Text);

        // Upgrading an existing entry must not trigger overflow.
        redactor.upgrade_typed_kind("alpha-one", TypedTextKind::Otp);
        assert!(!redactor.is_typed_overflowed());

        // Inserting a 3rd distinct entry hits the cap and withholds log text.
        redactor.record_typed_with_kind("gamma-three", TypedTextKind::Password);
        assert!(redactor.is_typed_overflowed());
        assert_eq!(
            redactor.scrub_for_storage("alpha-one beta-two gamma-three"),
            TYPED_OVERFLOW_PLACEHOLDER
        );

        // Clearing after the last storage write resets entries and overflow,
        // while keeping remembered API keys.
        redactor.clear_typed_text_after_flush();
        assert!(!redactor.is_typed_overflowed());
        assert_eq!(
            redactor.scrub_for_storage("alpha-one beta-two fake-api-secret-xyz123"),
            format!("alpha-one beta-two {SECRET_PLACEHOLDER}")
        );
    }

    #[test]
    fn poisoned_shared_redactor_fails_closed() {
        let shared = SharedRedactor::new(PrivacyRedactor::new());
        let shared_for_thread = shared.clone();
        let handle = std::thread::spawn(move || {
            let _guard = shared_for_thread.0.lock().expect("lock acquired");
            panic!("intentional poison test");
        });
        assert!(handle.join().is_err());

        assert_eq!(
            shared.scrub_for_storage("sensitive text"),
            REDACTOR_UNAVAILABLE_PLACEHOLDER
        );
    }

    #[test]
    fn merges_overlapping_nested_and_self_overlapping_spans() {
        let mut redactor = PrivacyRedactor::new();
        redactor.record_typed_with_kind("abcdef", TypedTextKind::Text);
        redactor.record_typed_with_kind("defghi", TypedTextKind::Password);

        // Overlapping typed values merge into one contiguous span with the
        // higher sensitivity label and full merged length.
        assert_eq!(
            redactor.scrub_for_storage("xx abcdefghi yy"),
            "xx [typed 9 chars: password] yy"
        );

        // Self-overlapping substring: all 4 chars must be redacted, not just 3.
        let mut self_overlap = TypedTextRedactor::new();
        self_overlap.record_with_kind("aaaa", TypedTextKind::Secret);
        assert_eq!(
            self_overlap.scrub("x aaaaa y"),
            "x [typed 5 chars: secret] y"
        );
    }

    #[test]
    fn typed_password_containing_sk_ant_key_leaves_no_fragment() {
        let mut redactor = PrivacyRedactor::new();
        let nested_pw = "pre-sk-ant-fake0123456789abcdef-post";
        redactor.record_typed_with_kind(nested_pw, TypedTextKind::Password);

        let out = redactor.scrub_for_storage(&format!("typed: {nested_pw} done"));
        assert_eq!(out, format!("typed: {SECRET_PLACEHOLDER} done"));
        assert!(!out.contains("pre-"));
        assert!(!out.contains("-post"));
        assert!(!out.contains("sk-ant-"));
        assert!(!out.contains("fake0123456789abcdef"));
    }

    #[test]
    fn typed_text_matches_json_escaped_form() {
        let mut redactor = TypedTextRedactor::new();
        let raw = "my\"sec\\val\n1";
        redactor.record_with_kind(raw, TypedTextKind::Password);

        let json_log = r#"{"typed":"my\"sec\\val\n1"}"#;
        let out = redactor.scrub(json_log);
        assert!(!out.contains("sec"));
        assert!(!out.contains("val"));
        assert_eq!(out, r#"{"typed":"[typed 15 chars: password]"}"#);

        let mut ctrl = TypedTextRedactor::new();
        ctrl.record_with_kind("a\x08b\x0cc", TypedTextKind::Secret);
        assert_eq!(
            ctrl.scrub(r#"{"v":"a\bb\fc"}"#),
            r#"{"v":"[typed 7 chars: secret]"}"#
        );
    }
}
