//! Transcript cleanup, non-speech tag stripping, multilingual stop/filler
//! classification, ISO 639-1 normalization, and `--voice-file` exit codes.

/// Process exit codes for `--voice-file` smoke/batch runs.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceFileExitCode {
    /// Non-empty speech transcript produced.
    Ok = 0,
    /// Audio contained only silence, tags, or filler sounds.
    Silence = 1,
    /// File/decoder/STT backend error.
    Error = 3,
}

impl VoiceFileExitCode {
    #[must_use]
    pub const fn as_i32(self) -> i32 {
        self as i32
    }
}

/// Pure filler/hesitation utterances (EN, ES, FR, AR, HI) that should not
/// wake the planner on their own. Action commands like `"stop"` or `"cancel"`
/// are intentionally excluded — see [`is_stop_command`].
const FILLER_WORDS: &[&str] = &[
    "um",
    "uh",
    "ah",
    "er",
    "erm",
    "hmm",
    "hm",
    "mm",
    "mhm",
    "eh",
    "euh",
    "heu",
    "امم",
    "همم",
    "हम्म",
    "उह",
    "अं",
];

/// Multilingual emergency/voice stop phrases (EN, ES, FR, AR, HI).
const STOP_WORDS: &[&str] = &[
    "stop",
    "halt",
    "cancel",
    "abort",
    "para",
    "alto",
    "detener",
    "cancelar",
    "arrête",
    "arrete",
    "annuler",
    "توقف",
    "قف",
    "إلغاء",
    "الغاء",
    "रुको",
    "रुक",
    "बंद",
    "रद्द",
];

/// Removes inline Whisper/STT non-speech tags such as `[music]`, `(cough)`,
/// `*laughter*`, and `<blank>`, then normalizes whitespace.
#[must_use]
pub fn strip_non_speech_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        let ch = chars[i];
        let closing = match ch {
            '[' => Some(']'),
            '(' => Some(')'),
            '<' => Some('>'),
            '*' => Some('*'),
            _ => None,
        };
        if let Some(end_ch) = closing
            && let Some(rel) = chars[i + 1..].iter().position(|&c| c == end_ch)
            && rel > 0
            && rel <= 48
        {
            out.push(' ');
            i += rel + 2;
            continue;
        }
        out.push(ch);
        i += 1;
    }

    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn normalized_tokens(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(|tok| {
            tok.trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase()
        })
        .filter(|t| !t.is_empty())
        .collect()
}

/// Returns `true` when `text` is empty or consists solely of hesitation sounds.
#[must_use]
pub fn is_filler_only(text: &str) -> bool {
    let tokens = normalized_tokens(text);
    tokens.is_empty() || tokens.iter().all(|t| FILLER_WORDS.contains(&t.as_str()))
}

/// Returns `true` when `text` is a recognized short voice stop command in
/// English, Spanish, French, Arabic, or Hindi.
#[must_use]
pub fn is_stop_command(text: &str) -> bool {
    let tokens = normalized_tokens(text);
    !tokens.is_empty() && tokens.iter().all(|t| STOP_WORDS.contains(&t.as_str()))
}

/// Cleans an STT transcript and classifies it as [`VoiceFileExitCode::Ok`] or
/// [`VoiceFileExitCode::Silence`].
#[must_use]
pub fn clean_transcript(raw: &str) -> (String, VoiceFileExitCode) {
    let stripped = strip_non_speech_tags(raw);
    if is_filler_only(&stripped) {
        (String::new(), VoiceFileExitCode::Silence)
    } else {
        (stripped, VoiceFileExitCode::Ok)
    }
}

/// Normalizes BCP-47 / locale tags (`"pt-BR"`, `"en_US"`, `"FR"`) into a
/// lowercase ISO 639-1 two-letter language code.
#[must_use]
pub fn normalize_stt_language(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto") {
        return None;
    }
    let primary = trimmed.split(['-', '_']).next()?;
    if primary.len() == 2 && primary.bytes().all(|b| b.is_ascii_alphabetic()) {
        Some(primary.to_ascii_lowercase())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{
        VoiceFileExitCode, clean_transcript, is_filler_only, is_stop_command,
        normalize_stt_language, strip_non_speech_tags,
    };

    #[test]
    fn strips_tags_filters_fillers_and_preserves_stop_commands() {
        assert_eq!(
            strip_non_speech_tags("  [music] open (cough) Notepad *sigh* <blank> "),
            "open Notepad"
        );
        // Unmatched bracket is preserved cleanly instead of swallowing speech.
        assert_eq!(strip_non_speech_tags("check [this out"), "check [this out");

        assert!(is_filler_only("um, uh... hmm"));
        assert!(is_filler_only("euh..."));
        assert!(is_filler_only("हम्म"));
        assert!(!is_filler_only("stop"));

        for stop in ["stop", "Stop!", "para", "arrête", "توقف", "रुको"] {
            assert!(is_stop_command(stop), "missed stop word: {stop}");
            let (txt, code) = clean_transcript(stop);
            assert!(!txt.is_empty());
            assert_eq!(code, VoiceFileExitCode::Ok);
        }

        assert_eq!(
            clean_transcript("[silence] (music) um"),
            (String::new(), VoiceFileExitCode::Silence)
        );
        assert_eq!(VoiceFileExitCode::Ok.as_i32(), 0);
        assert_eq!(VoiceFileExitCode::Silence.as_i32(), 1);
        assert_eq!(VoiceFileExitCode::Error.as_i32(), 3);
    }

    #[test]
    fn normalizes_locale_tags_to_iso_639_1() {
        assert_eq!(normalize_stt_language("pt-BR"), Some("pt".to_owned()));
        assert_eq!(normalize_stt_language("en_US"), Some("en".to_owned()));
        assert_eq!(normalize_stt_language(" FR "), Some("fr".to_owned()));
        assert_eq!(normalize_stt_language("auto"), None);
        assert_eq!(normalize_stt_language(""), None);
        assert_eq!(normalize_stt_language("english"), None);
        assert_eq!(normalize_stt_language("12-US"), None);
    }
}
