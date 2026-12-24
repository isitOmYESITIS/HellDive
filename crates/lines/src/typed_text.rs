use std::fmt;

/// Wrapper for text passed to a `type` command.
///
/// Its `Debug` implementation intentionally redacts the contents so typed text
/// (including passwords or personal data) cannot leak into logs or panic
/// formatting. `Display` is intentionally not implemented.
#[derive(Clone, PartialEq, Eq)]
pub struct TypedText(String);

impl TypedText {
    /// Creates a new redacted typed-text wrapper.
    pub(crate) fn new(text: String) -> Self {
        Self(text)
    }

    /// Returns the raw typed text for execution or redaction registration.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Returns the number of Unicode scalar values in the typed text.
    #[must_use]
    pub fn char_count(&self) -> usize {
        self.0.chars().count()
    }

    /// Consumes the wrapper and returns the underlying string.
    #[must_use]
    pub fn into_inner(self) -> String {
        self.0
    }
}

impl fmt::Debug for TypedText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[typed {} chars]", self.char_count())
    }
}

/// Redacted copy of the model's source line kept beside a parsed command.
///
/// For `type` / `write` commands, the typed-text payload is replaced with
/// `[typed N chars]` before constructing this wrapper so inspecting or logging
/// `source` never exposes typed text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedactedSource(String);

impl RedactedSource {
    pub(crate) fn raw(line: &str) -> Self {
        Self(line.to_owned())
    }

    pub(crate) fn redacted_type(verb: &str, element_id: Option<u32>, char_count: usize) -> Self {
        match element_id {
            Some(id) => Self(format!("{verb} #{id} [typed {char_count} chars]")),
            None => Self(format!("{verb} [typed {char_count} chars]")),
        }
    }

    /// Returns the safe source string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Sink that receives every typed-text payload encountered by the parser.
///
/// Keeping this trait in `helldive-lines` avoids depending on
/// `helldive-privacy` (which will wrap OS credential storage) while still
/// requiring every parser caller to handle typed-text registration.
pub trait TypedTextSink {
    /// Called when the parser encounters a `type` command payload.
    fn record_typed_text(&mut self, text: &str);
}
