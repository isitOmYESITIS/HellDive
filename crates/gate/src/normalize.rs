//! Deterministic shell de-obfuscation normalizer for Layer 1.
//!
//! Runs *before* all Layer 1 deny checks. The gate evaluates both the
//! `raw_clean` view and the `deobfuscated` view so normalization can never hide
//! a raw match.

/// Normalized views of an input command string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NormalizedText {
    /// Invisible/bidi stripped, dash look-alikes mapped, fullwidth ASCII mapped,
    /// line continuations joined, ASCII lowercased. Preserves original quotes,
    /// carets, and backticks.
    pub raw_clean: String,
    /// Derived from `raw_clean` by stripping CMD carets, PowerShell backticks,
    /// and intra-word quotes, and statically expanding `%COMSPEC%` /
    /// `$env:ComSpec` / `${env:ComSpec}` to `cmd.exe`.
    pub deobfuscated: String,
}

/// Normalizes `input` into raw-clean and de-obfuscated lowercase views.
#[must_use]
pub fn normalize_for_gate(input: &str) -> NormalizedText {
    let folded = fold_chars_and_lowercase(input);
    let raw_clean = join_line_continuations(&folded);
    let deobfuscated = deobfuscate(&raw_clean);
    NormalizedText {
        raw_clean,
        deobfuscated,
    }
}

fn fold_chars_and_lowercase(input: &str) -> String {
    let mut out = String::with_capacity(input.len());

    for ch in input.chars() {
        // Strip invisible, zero-width, soft-hyphen, and bidi-override marks.
        if matches!(
            ch,
            '\u{00ad}'
                | '\u{200b}'..='\u{200f}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2060}'
                | '\u{2066}'..='\u{2069}'
                | '\u{feff}'
        ) {
            continue;
        }

        // Map fullwidth ASCII (U+FF01..=U+FF5E) to ASCII (0x21..=0x7E) without
        // extra dependencies.
        if ('\u{ff01}'..='\u{ff5e}').contains(&ch)
            && let Some(ascii) = char::from_u32(u32::from(ch) - 0xFEE0)
        {
            out.push(ascii.to_ascii_lowercase());
            continue;
        }

        // Fullwidth ideographic space -> ASCII space.
        if ch == '\u{3000}' {
            out.push(' ');
            continue;
        }

        // Unicode dash look-alikes -> ASCII hyphen-minus.
        if matches!(
            ch,
            '\u{2010}'
                | '\u{2011}'
                | '\u{2012}'
                | '\u{2013}'
                | '\u{2014}'
                | '\u{2015}'
                | '\u{2212}'
                | '\u{fe63}'
        ) {
            out.push('-');
            continue;
        }

        out.push(ch.to_ascii_lowercase());
    }

    out
}

fn join_line_continuations(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        let ch = chars[i];
        if matches!(ch, '^' | '`' | '\\') {
            if i + 1 < chars.len() && chars[i + 1] == '\n' {
                i += 2;
                continue;
            }
            if i + 2 < chars.len() && chars[i + 1] == '\r' && chars[i + 2] == '\n' {
                i += 3;
                continue;
            }
        }
        out.push(ch);
        i += 1;
    }

    out
}

fn deobfuscate(raw_clean: &str) -> String {
    // Strip CMD carets, PowerShell backticks, and quote chars while preserving
    // whitespace boundaries between separate tokens.
    let mut stripped = String::with_capacity(raw_clean.len());
    for ch in raw_clean.chars() {
        if matches!(ch, '^' | '`' | '"' | '\'') {
            continue;
        }
        stripped.push(ch);
    }

    expand_static_comspec(&stripped)
}

fn expand_static_comspec(input: &str) -> String {
    input
        .replace("%comspec%", "cmd.exe")
        .replace("${env:comspec}", "cmd.exe")
        .replace("$env:comspec", "cmd.exe")
}

#[cfg(test)]
mod tests {
    use super::normalize_for_gate;

    #[test]
    fn maps_fullwidth_ascii_dashes_and_invisible_marks() {
        let norm = normalize_for_gate("\u{ff44}\u{ff45}\u{ff4c} \u{2014}f fo\u{200b}rmat");
        assert_eq!(norm.deobfuscated, "del -f format");

        let fullwidth_ps = normalize_for_gate("powershell \u{ff0d}\u{ff45}\u{ff4e}\u{ff43} AAA=");
        assert_eq!(fullwidth_ps.deobfuscated, "powershell -enc aaa=");

        let range_check = normalize_for_gate("\u{ff01}\u{ff21}\u{ff5a}\u{ff5e}");
        assert_eq!(range_check.raw_clean, "!az~");
    }

    #[test]
    fn strips_carets_backticks_quotes_continuations_and_comspec() {
        let cmd = normalize_for_gate("d^e^l \"f\"oo");
        assert_eq!(cmd.deobfuscated, "del foo");

        let ps = normalize_for_gate("R`emove-I`tem C:\\temp");
        assert_eq!(ps.deobfuscated, "remove-item c:\\temp");

        let cont = normalize_for_gate("re^\r\nmove-item C:\\temp");
        assert_eq!(cont.deobfuscated, "remove-item c:\\temp");

        let comspec = normalize_for_gate("%COMSPEC% /c d^el foo");
        assert_eq!(comspec.deobfuscated, "cmd.exe /c del foo");

        let env_comspec = normalize_for_gate("${env:ComSpec} /c rm foo");
        assert_eq!(env_comspec.deobfuscated, "cmd.exe /c rm foo");
    }
}
