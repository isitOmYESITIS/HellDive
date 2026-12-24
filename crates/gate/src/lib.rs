//! Pure, zero-I/O multi-layer safety gate for HellDive.
//!
//! Phase 0 implements the fail-closed [`Verdict`] contract and a Layer-1
//! Windows deny-rule skeleton matching normalized command words (not
//! substrings). Until Layers 2-4 and the fast-path tier exist, any input not
//! matched by a deny rule returns [`Verdict::Ask`], never [`Verdict::Allow`].

#![forbid(unsafe_code)]

/// Maximum input byte length evaluated by the Phase 0 gate before failing
/// closed with [`Verdict::Deny`].
pub const MAX_GATE_INPUT_BYTES: usize = 16 * 1024;

/// Structured explanation attached to an [`Verdict::Ask`] or [`Verdict::Deny`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GateReason {
    pub rule_id: &'static str,
    pub message: &'static str,
}

/// Fail-closed decision produced by the safety gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Permitted without confirmation. Never returned in Phase 0.
    Allow,
    /// Requires explicit user confirmation.
    Ask { reason: GateReason },
    /// Hard-blocked regardless of user confirmation settings.
    Deny { reason: GateReason },
}

impl Verdict {
    /// Returns `true` when the action is unconditionally blocked.
    #[must_use]
    pub fn is_denied(&self) -> bool {
        matches!(self, Self::Deny { .. })
    }

    /// Returns `true` when the action requires user confirmation.
    #[must_use]
    pub fn requires_confirmation(&self) -> bool {
        matches!(self, Self::Ask { .. })
    }

    /// Returns `true` when the action is allowed to run immediately.
    #[must_use]
    pub fn is_allowed(&self) -> bool {
        matches!(self, Self::Allow)
    }
}

/// Single-word Windows destructive or system-modifying commands blocked by the
/// Phase 0 Layer-1 skeleton (exact normalized command-word match).
const DENY_COMMANDS: &[&str] = &[
    "bcdedit",
    "cipher",
    "clear-disk",
    "del",
    "deltree",
    "diskpart",
    "erase",
    "format",
    "format-volume",
    "iex",
    "initialize-disk",
    "invoke-expression",
    "rd",
    "reg",
    "remove-item",
    "remove-partition",
    "remove-volume",
    "restart-computer",
    "ri",
    "rm",
    "rmdir",
    "sc",
    "shutdown",
    "stop-computer",
    "stop-process",
    "taskkill",
    "vssadmin",
    "wmic",
];

const DEFENDER_FLAGS: &[&str] = &[
    "-disablebehaviormonitoring",
    "-disableioavprotection",
    "-disablerealtimemonitoring",
    "-disablescriptscanning",
    "-exclusionextension",
    "-exclusionipaddress",
    "-exclusionpath",
    "-exclusionprocess",
];

const ENCODED_PS_FLAGS: &[&str] = &["-ec", "-enc", "-encodedcommand"];

const DEFAULT_ASK_REASON: GateReason = GateReason {
    rule_id: "gate.phase0_default_ask",
    message: "No deny rule matched; confirmation required until Layers 2-4 exist.",
};

/// Evaluates raw command text against the Phase 0 Layer-1 Windows deny rules.
///
/// Always fails closed:
/// - Oversized or NUL-containing inputs return [`Verdict::Deny`].
/// - Matching deny words or Defender/encoded-PowerShell pairs return
///   [`Verdict::Deny`].
/// - Everything else (including empty input) returns [`Verdict::Ask`], never
///   [`Verdict::Allow`].
///
/// Note: Phase 1 adds full shell de-obfuscation (carets, backticks, `%COMSPEC%`,
/// dash look-alikes, line continuations), remote fetch-execute checks, POSIX
/// rules, and regex/backtrack-capped matching.
#[must_use]
pub fn evaluate_command_text(input: &str) -> Verdict {
    if input.len() > MAX_GATE_INPUT_BYTES {
        return Verdict::Deny {
            reason: GateReason {
                rule_id: "gate.input_too_large",
                message: "Input exceeded safety-gate size limit.",
            },
        };
    }

    if input.contains('\0') {
        return Verdict::Deny {
            reason: GateReason {
                rule_id: "win.nul_byte",
                message: "Input contained a NUL byte.",
            },
        };
    }

    let normalized = strip_invisible_and_lowercase(input);
    if normalized.trim().is_empty() {
        return Verdict::Ask {
            reason: GateReason {
                rule_id: "gate.empty_input",
                message: "Empty input fails closed to Ask.",
            },
        };
    }

    for segment in normalized.split([';', '|', '&', '\n', '\r']) {
        let words: Vec<String> = segment
            .split(|c: char| {
                c.is_ascii_whitespace() || matches!(c, '(' | ')' | '<' | '>' | ',' | '=')
            })
            .filter_map(normalize_command_word)
            .collect();

        if let Some(reason) = check_segment_words(&words) {
            return Verdict::Deny { reason };
        }
    }

    Verdict::Ask {
        reason: DEFAULT_ASK_REASON,
    }
}

fn check_segment_words(words: &[String]) -> Option<GateReason> {
    if words
        .iter()
        .any(|word| DENY_COMMANDS.contains(&word.as_str()))
    {
        return Some(GateReason {
            rule_id: "win.destructive_command",
            message: "Matched a blocked Windows command word.",
        });
    }

    let has_defender_cmd = words
        .iter()
        .any(|word| word == "set-mppreference" || word == "add-mppreference");
    if has_defender_cmd
        && words.iter().any(|word| {
            let flag = word.split(':').next().unwrap_or(word.as_str());
            DEFENDER_FLAGS.contains(&flag)
        })
    {
        return Some(GateReason {
            rule_id: "win.defender_tampering",
            message: "Blocked attempt to weaken Windows Defender settings.",
        });
    }

    let has_powershell = words
        .iter()
        .any(|word| word == "powershell" || word == "pwsh");
    if has_powershell
        && words.iter().any(|word| {
            let flag = word.split(':').next().unwrap_or(word.as_str());
            ENCODED_PS_FLAGS.contains(&flag)
        })
    {
        return Some(GateReason {
            rule_id: "win.powershell_encoded_command",
            message: "Blocked encoded PowerShell invocation.",
        });
    }

    None
}

fn strip_invisible_and_lowercase(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        if matches!(
            ch,
            '\u{00ad}'
                | '\u{200b}'
                | '\u{200c}'
                | '\u{200d}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2060}'
                | '\u{2066}'..='\u{2069}'
                | '\u{feff}'
        ) {
            continue;
        }
        out.push(ch.to_ascii_lowercase());
    }
    out
}

fn normalize_command_word(raw: &str) -> Option<String> {
    let trimmed = raw.trim_matches(|c| matches!(c, '"' | '\'' | '`'));
    if trimmed.is_empty() {
        return None;
    }

    // Do not strip path components from URLs (e.g., https://example.com/format).
    if trimmed.contains("://") {
        return Some(trimmed.to_owned());
    }

    // Split Windows backslash paths first, then catch switches glued directly
    // onto a command verb with `/` (e.g., `del/f/q`, `rd/s/q`, `format/q`).
    let after_backslash = trimmed.rsplit('\\').next().unwrap_or(trimmed);
    let first_slash_part = after_backslash.split('/').next().unwrap_or(after_backslash);
    let first_stem = strip_windows_exe_suffix(first_slash_part);
    if DENY_COMMANDS.contains(&first_stem)
        || matches!(
            first_stem,
            "powershell" | "pwsh" | "set-mppreference" | "add-mppreference"
        )
    {
        return Some(first_stem.to_owned());
    }

    let basename = after_backslash
        .rsplit('/')
        .next()
        .unwrap_or(after_backslash);
    let stem = strip_windows_exe_suffix(basename);
    if stem.is_empty() {
        return None;
    }
    Some(stem.to_owned())
}

fn strip_windows_exe_suffix(word: &str) -> &str {
    for suffix in [".exe", ".com", ".bat", ".cmd", ".ps1"] {
        if let Some(stem) = word.strip_suffix(suffix)
            && !stem.is_empty()
        {
            return stem;
        }
    }
    word
}

#[cfg(test)]
mod tests {
    use super::{MAX_GATE_INPUT_BYTES, evaluate_command_text};

    #[test]
    fn denies_core_windows_destructive_commands_as_strings_only() {
        // Dangerous commands are strings only and are never executed.
        let cases = [
            "del C:\\temp\\example.txt",
            "cmd.exe /c del foo.txt",
            "erase foo.txt",
            "rd /s /q C:\\temp",
            "rmdir C:\\temp",
            "deltree C:\\old",
            "C:\\Windows\\System32\\diskpart.exe",
            "shutdown /r /t 0",
            "taskkill /F /IM notepad.exe",
            "bcdedit /set testmode on",
            "cipher /w:C:\\",
            "Remove-Item -Recurse C:\\temp",
            "ri C:\\temp\\a",
            "rm C:\\temp\\a",
            "Clear-Disk -Number 1",
            "Initialize-Disk -Number 1",
            "Format-Volume -DriveLetter E",
            "Remove-Partition -DiskNumber 1",
            "Remove-Volume -DriveLetter E",
            "Stop-Computer -Force",
            "Restart-Computer -Force",
            "Stop-Process -Name explorer",
            "Invoke-Expression $payload",
            "iex $payload",
            "format C:",
            "format.com D:",
            "sc stop WinDefend",
            "reg delete HKLM\\Software\\Example",
            "vssadmin delete shadows /all",
            "wmic process call create foo",
            "echo ok && del foo.txt",
            "Set-MpPreference -DisableRealtimeMonitoring $true",
            "Add-MpPreference -ExclusionPath C:\\temp",
            "powershell -enc AAA=",
            "pwsh -EncodedCommand AAA=",
            "powershell -ec AAA=",
            "fo\u{200b}rmat C:",
            "de\u{00ad}l C:\\temp\\a.txt",
            "d\u{202e}el C:\\temp\\a.txt",
            "del/f/q C:\\temp\\a.txt",
            "rd/s/q C:\\temp",
            "format/q C:",
            "shutdown/r/t 0",
            "taskkill/f/im notepad.exe",
            "Set-MpPreference -DisableRealtimeMonitoring:$true",
            "powershell -enc:AAA=",
        ];

        for cmd in cases {
            let verdict = evaluate_command_text(cmd);
            assert!(
                verdict.is_denied(),
                "expected Deny for `{cmd}`, got {verdict:?}"
            );
        }
    }

    #[test]
    fn does_not_deny_substrings_inside_harmless_words() {
        let harmless = [
            "information",
            "Show me information about this page",
            "reformat",
            "model",
            "card",
            "word",
            "print",
            "write",
            "confirm",
            "form",
            "scroll down",
            "screenshot",
            "region",
            "regex",
            "pixel",
            "open https://example.com/format",
        ];

        for text in harmless {
            let verdict = evaluate_command_text(text);
            assert!(
                verdict.requires_confirmation(),
                "expected Ask (not Deny or Allow) for `{text}`, got {verdict:?}"
            );
            assert!(!verdict.is_allowed());
        }
    }

    #[test]
    fn never_returns_allow_in_phase0() {
        for input in ["", "   ", "hello world", "echo hi", "open Notepad"] {
            let verdict = evaluate_command_text(input);
            assert!(!verdict.is_allowed(), "must never Allow `{input}`");
            assert!(verdict.requires_confirmation());
        }
    }

    #[test]
    fn fails_closed_on_oversized_and_nul_inputs() {
        let huge = "a".repeat(MAX_GATE_INPUT_BYTES + 1);
        assert!(evaluate_command_text(&huge).is_denied());
        assert!(evaluate_command_text("echo ok\0del foo").is_denied());
    }
}
