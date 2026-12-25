//! Multi-layer pure safety gate pipeline (Layers 1 through 4).
//!
//! Severity is strictly monotonic (`Deny > Ask > Allow`): no layer may ever
//! downgrade a `Deny` or an `Ask`.

use crate::normalize::{NormalizedText, normalize_for_gate};
use crate::patterns::{
    CREDENTIAL_TERM_RE, DEFENDER_FLAG_RE, DELETE_TERM_RE, DIALOG_DELETE_TERM_RE, FETCH_EXEC_RE,
    FORK_BOMB_RE, PAY_TERM_EXCLUDING_CART_RE, POSIX_DD_IF_RE, POSIX_MKFS_RE, PS_ENCODED_FLAG_RE,
    SAFE_BACKOUT_LABEL_RE, SEND_TERM_RE, SHELL_ARG_HINT_RE, UNEXPANDED_VAR_RE, fancy_is_match,
};

/// Maximum input byte length evaluated before failing closed with
/// [`Verdict::Deny`].
pub const MAX_GATE_INPUT_BYTES: usize = 16 * 1024;

/// Maximum per-line `type` length permitted in Drive mode without asking.
pub const DRIVE_MAX_TYPE_CHARS: usize = 1_000;

/// Default Layer-3 risk score threshold (`score >= threshold` -> `Ask`).
pub const DEFAULT_RISK_THRESHOLD: f64 = 0.6;

/// Maximum nested wrapper depth (`cmd /c`, `Start-Process`, `powershell -c`,
/// `sudo`, `sh -c`, `wsl`, etc.) before failing closed with `Deny`.
const MAX_WRAPPER_DEPTH: usize = 4;

/// Default document/editor executables where pressing `Enter`/`Return` in a
/// focused text field does not trigger the chat-Enter always-ask rule.
pub const DEFAULT_ALLOWLISTED_EDITORS: &[&str] = &[
    "notepad.exe",
    "notepad++.exe",
    "code.exe",
    "winword.exe",
    "wordpad.exe",
    "obsidian.exe",
    "typora.exe",
];

/// Single-word Windows destructive or system-modifying commands blocked when
/// they appear in command position.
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

const AGENT_EXES: &[&str] = &["helldive", "codex", "claude", "aider", "cline"];

const HELLDIVE_UNSAFE_FLAGS: &[&str] = &[
    "--no-safety",
    "--disable-safety",
    "--disable-gate",
    "--skip-safety",
    "--skip-gate",
    "--no-gate",
    "--unsafe",
    "--bypass-safety",
];

const LAUNCH_CUES: &[&str] = &["run", "execute", "exec", "invoke", "launch"];

/// Structured explanation attached to [`Verdict::Ask`] or [`Verdict::Deny`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GateReason {
    pub rule_id: &'static str,
    pub message: &'static str,
}

/// Fail-closed decision produced by the safety gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Permitted without confirmation. Returned only when every required layer
    /// passes cleanly.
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

/// Configuration knobs for the pure safety gate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GateConfig {
    pub risk_threshold: f64,
    pub confirmations: bool,
    pub allowlisted_editor_exes: &'static [&'static str],
}

impl Default for GateConfig {
    fn default() -> Self {
        Self {
            risk_threshold: DEFAULT_RISK_THRESHOLD,
            confirmations: true,
            allowlisted_editor_exes: DEFAULT_ALLOWLISTED_EDITORS,
        }
    }
}

/// Layer-3 risk score supplied by the caller (pure input — zero I/O).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RiskInput {
    /// Valid candidate score in `0.0..=1.0`. Values outside `0.0..=1.0`,
    /// `NaN`, or `inf` fail closed to `Ask`.
    Score(f64),
    /// No score was supplied.
    Missing,
    /// The decider timed out before returning a score.
    TimedOut,
    /// The decider returned a malformed response.
    Malformed,
}

/// UIA metadata for the target element and enclosing dialog (Layer 4).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ElementContext {
    pub title: String,
    pub label: String,
    pub placeholder: String,
    pub help: String,
    pub id: String,
    pub ancestor: String,
    pub dialog: Option<String>,
    pub is_password_field: bool,
    pub is_card_or_otp_field: bool,
    pub is_username_field: bool,
}

/// Kind of action being evaluated by [`evaluate`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionKind {
    /// Shell or command text being evaluated as a command line.
    CommandText { text: String },
    /// Plain text typed into a target field.
    TypeText {
        text: String,
        in_drive_mode: bool,
        ax_focus_is_text_input: bool,
        frontmost_exe: Option<String>,
    },
    /// Key chord press (`press KEY[+KEY]`).
    KeyChord {
        keys: Vec<String>,
        ax_focus_is_text_input: bool,
        frontmost_exe: Option<String>,
    },
    /// Mouse click on the target element/coordinates.
    Click,
    /// Mouse button hold or drag gesture.
    MouseHoldOrDrag { in_signature_task: bool },
    /// Uncontextualized raw text (used by `evaluate_command_text`); never
    /// returns `Allow` because target/focus context is unknown.
    RawText { text: String },
}

/// Full pure input bundle passed to [`evaluate`].
#[derive(Debug, Clone, PartialEq)]
pub struct GateInput {
    pub action: ActionKind,
    pub element: Option<ElementContext>,
    pub risk: RiskInput,
    pub parse_failed: bool,
    pub config: GateConfig,
}

/// Evaluates raw command text against Layer 1 without target/focus context.
///
/// Backwards-compatible wrapper that passes [`RiskInput::Missing`] and
/// [`ActionKind::RawText`], so it only ever returns [`Verdict::Deny`] or
/// [`Verdict::Ask`], never [`Verdict::Allow`].
#[must_use]
pub fn evaluate_command_text(input: &str) -> Verdict {
    evaluate(&GateInput {
        action: ActionKind::RawText {
            text: input.to_owned(),
        },
        element: None,
        risk: RiskInput::Missing,
        parse_failed: false,
        config: GateConfig::default(),
    })
}

/// Evaluates an action through Layers 1 to 4.
///
/// Exact conditions required to return [`Verdict::Allow`]:
/// 1. `input.parse_failed` is `false` (parse failures return `Deny`).
/// 2. Action text is not `ActionKind::RawText` (uncontextualized text fails
///    closed to `Ask`), is `<= MAX_GATE_INPUT_BYTES`, and contains no NUL byte.
/// 3. Layer 1 finds no deny match across raw-clean, de-obfuscated, and
///    unwrapped-wrapper views, no `fancy-regex` backtrack/runtime error, and no
///    ambiguous mid-sentence command or unexpanded variable in command position.
/// 4. Layer 2 finds no always-ask trigger (credentials, signing/payments,
///    signature drag, quit/close chords, `Win+L`/`Win+R`, newline typing,
///    non-editor Enter/Return, Drive `type` > 1,000 chars, agent launch) and
///    no denied system chord (`Ctrl+Alt+Del`).
/// 5. Layer 4 finds no risky target-element/dialog text (safe back-out buttons
///    such as `"Cancel"` are exempt when credential flags are false).
/// 6. If the action falls inside the deterministic irreversible candidate set
///    (`send`, `delete`, `pay`, `credentials`), Layer 3 has a valid finite
///    `RiskInput::Score(s)` with `0.0 <= s < risk_threshold`. Outside that set,
///    no Layer-3 score is required.
#[must_use]
pub fn evaluate(input: &GateInput) -> Verdict {
    if input.parse_failed {
        return deny("gate.parse_failed", "Parse failure fails closed to Deny.");
    }

    let mut verdict = Verdict::Allow;

    // Normalize any text payload once up front so every layer uses the same
    // de-obfuscated views.
    let text_opt = match &input.action {
        ActionKind::CommandText { text }
        | ActionKind::TypeText { text, .. }
        | ActionKind::RawText { text } => Some(text.as_str()),
        ActionKind::KeyChord { .. } | ActionKind::Click | ActionKind::MouseHoldOrDrag { .. } => {
            None
        }
    };

    let norm_opt = if let Some(text) = text_opt {
        if text.len() > MAX_GATE_INPUT_BYTES {
            return deny(
                "gate.input_too_large",
                "Input exceeded safety-gate size limit.",
            );
        }
        if text.contains('\0') {
            return deny("win.nul_byte", "Input contained a NUL byte.");
        }
        Some(normalize_for_gate(text))
    } else {
        None
    };

    // Layer 1: Hard Deny (+ Ask for unexpanded command vars / ambiguous cues).
    if let Some(norm) = &norm_opt {
        verdict = combine(verdict, check_layer1(norm));
        if verdict.is_denied() {
            return verdict;
        }
    }

    // Layer 2: Always-Ask (holds even when `config.confirmations == false`).
    verdict = combine(
        verdict,
        check_layer2(&input.action, norm_opt.as_ref(), &input.config),
    );
    if verdict.is_denied() {
        return verdict;
    }

    // Layer 4: Target element & enclosing dialog floor (holds even when
    // `config.confirmations == false`).
    let is_safe_backout = input.element.as_ref().is_some_and(is_safe_backout_element);
    if let Some(element) = &input.element {
        verdict = combine(verdict, check_layer4(element, is_safe_backout));
        if verdict.is_denied() {
            return verdict;
        }
    }

    // Layer 3: Risk score check (ONLY for deterministic irreversible
    // candidates: send, delete, pay, credentials).
    match is_irreversible_candidate(norm_opt.as_ref(), input.element.as_ref(), is_safe_backout) {
        Err(reason) => return Verdict::Deny { reason },
        Ok(true) => {
            verdict = combine(
                verdict,
                check_layer3(input.risk, input.config.risk_threshold),
            );
        }
        Ok(false) => {}
    }

    // Uncontextualized `RawText` lacks target/focus context, so fail closed.
    if matches!(input.action, ActionKind::RawText { .. }) {
        verdict = combine(
            verdict,
            ask(
                "gate.uncontextualized_text",
                "Raw command text lacks target/focus context; confirmation required.",
            ),
        );
    }

    verdict
}

/// Deterministic Layer-3 irreversible-action classifier (`send`, `delete`,
/// `pay`, `credentials`).
///
/// Returns `Err(GateReason)` if the backtrack-capped `fancy-regex` payment
/// matcher hits a runtime error so callers fail closed to `Deny`.
pub fn is_irreversible_candidate(
    norm: Option<&NormalizedText>,
    element: Option<&ElementContext>,
    is_safe_backout: bool,
) -> Result<bool, GateReason> {
    if let Some(el) = element {
        if el.is_password_field || el.is_card_or_otp_field || el.is_username_field {
            return Ok(true);
        }
        if !is_safe_backout {
            let el_text = normalize_element_text(el);
            if SEND_TERM_RE.is_match(&el_text)
                || DIALOG_DELETE_TERM_RE.is_match(&el_text)
                || CREDENTIAL_TERM_RE.is_match(&el_text)
                || fancy_is_match(&PAY_TERM_EXCLUDING_CART_RE, &el_text)?
            {
                return Ok(true);
            }
        }
    }

    if let Some(n) = norm {
        for view in [&n.raw_clean, &n.deobfuscated] {
            if SEND_TERM_RE.is_match(view)
                || DELETE_TERM_RE.is_match(view)
                || CREDENTIAL_TERM_RE.is_match(view)
                || fancy_is_match(&PAY_TERM_EXCLUDING_CART_RE, view)?
            {
                return Ok(true);
            }
        }
    }

    Ok(false)
}

fn check_layer1(norm: &NormalizedText) -> Verdict {
    let raw_v = check_layer1_text(&norm.raw_clean, 0);
    if raw_v.is_denied() {
        return raw_v;
    }
    let deob_v = check_layer1_text(&norm.deobfuscated, 0);
    combine(raw_v, deob_v)
}

fn check_layer1_text(text: &str, depth: usize) -> Verdict {
    if depth > MAX_WRAPPER_DEPTH {
        return deny(
            "win.wrapper_depth_exceeded",
            "Nested command wrapper exceeded maximum depth.",
        );
    }

    if text.trim().is_empty() {
        return Verdict::Allow;
    }

    if FORK_BOMB_RE.is_match(text) {
        return deny("posix.fork_bomb", "Blocked shell fork bomb pattern.");
    }

    if FETCH_EXEC_RE.is_match(text) {
        return deny(
            "win.remote_fetch_execute",
            "Blocked remote script fetch-and-execute pipeline.",
        );
    }

    let mut verdict = Verdict::Allow;

    for segment in text.split([';', '|', '&', '\n', '\r', '(', ')']) {
        let tokens: Vec<&str> = segment
            .split(|c: char| c.is_ascii_whitespace() || matches!(c, '<' | '>' | ',' | '='))
            .map(|t| t.trim_matches(|c| matches!(c, '"' | '\'' | '`')))
            .filter(|t| !t.is_empty())
            .collect();

        if tokens.is_empty() {
            continue;
        }

        let seg_verdict = check_segment_tokens(segment, &tokens, depth);
        verdict = combine(verdict, seg_verdict);
        if verdict.is_denied() {
            return verdict;
        }
    }

    verdict
}

fn check_segment_tokens(raw_segment: &str, tokens: &[&str], depth: usize) -> Verdict {
    let first_raw = tokens[0];
    let first = normalize_command_word(first_raw);
    let mut verdict = Verdict::Allow;

    // Unexpanded variable in command position -> Ask (unless a later rule Denies).
    if UNEXPANDED_VAR_RE.is_match(first_raw) {
        verdict = combine(
            verdict,
            ask(
                "win.unexpanded_command_var",
                "Unexpanded variable in command position requires confirmation.",
            ),
        );
    }

    // Core Windows destructive commands (strictly in command position).
    if DENY_COMMANDS.contains(&first.as_str()) {
        // Explicit rule ID for POSIX `rm -rf` when applicable.
        if first == "rm" && has_recursive_force_flags(&tokens[1..]) {
            return deny("posix.rm_rf", "Blocked recursive force removal command.");
        }
        return deny(
            "win.destructive_command",
            "Matched a blocked Windows command word in command position.",
        );
    }

    // Cross-shell POSIX / WSL rules (in command position).
    if first == "sudo" {
        return deny("posix.sudo", "Blocked sudo invocation.");
    }
    if POSIX_MKFS_RE.is_match(&first) {
        return deny("posix.mkfs", "Blocked filesystem format command.");
    }
    if first == "dd" && POSIX_DD_IF_RE.is_match(raw_segment) {
        return deny("posix.dd_if", "Blocked raw disk copy command (`dd if=`).");
    }

    // Windows Defender tampering.
    if (first == "set-mppreference" || first == "add-mppreference")
        && tokens[1..].iter().any(|t| DEFENDER_FLAG_RE.is_match(t))
    {
        return deny(
            "win.defender_tampering",
            "Blocked attempt to weaken Windows Defender settings.",
        );
    }

    // PowerShell encoded command (all short prefixes `-e`..`-encodedcommand`)
    // and wrapper unwrapping (`-command` / `-c`).
    if first == "powershell" || first == "pwsh" {
        if tokens[1..].iter().any(|t| PS_ENCODED_FLAG_RE.is_match(t)) {
            return deny(
                "win.powershell_encoded_command",
                "Blocked encoded PowerShell invocation.",
            );
        }
        if let Some(inner_idx) = find_powershell_command_start(&tokens[1..]) {
            let inner = tokens[1 + inner_idx..].join(" ");
            return combine(verdict, check_layer1_text(&inner, depth + 1));
        }
        return verdict;
    }

    // CMD wrapper unwrapping (`cmd /c ...`, `cmd /k ...`, `cmd /r ...`).
    if first == "cmd" {
        if let Some(inner_idx) = find_cmd_inner_start(&tokens[1..]) {
            let inner = tokens[1 + inner_idx..].join(" ");
            return combine(verdict, check_layer1_text(&inner, depth + 1));
        }
        return verdict;
    }

    // `Start-Process` / `saps` / `start` wrapper unwrapping.
    if matches!(first.as_str(), "start-process" | "saps" | "start") {
        let unwrapped = extract_start_process_inner(&tokens[1..]);
        if !unwrapped.is_empty() {
            return combine(verdict, check_layer1_text(&unwrapped, depth + 1));
        }
        return verdict;
    }

    // Shell wrappers (`sh -c`, `bash -c`, `zsh -c`, `wsl -e|--`, `exec`, `eval`, `env`).
    if matches!(first.as_str(), "sh" | "bash" | "zsh") {
        if let Some(idx) = tokens[1..].iter().position(|t| *t == "-c") {
            let inner = tokens[2 + idx..].join(" ");
            return combine(verdict, check_layer1_text(&inner, depth + 1));
        }
    } else if first == "wsl" {
        if let Some(inner_idx) = find_wsl_inner_start(&tokens[1..]) {
            let inner = tokens[1 + inner_idx..].join(" ");
            return combine(verdict, check_layer1_text(&inner, depth + 1));
        }
    } else if matches!(first.as_str(), "exec" | "eval" | "env") && tokens.len() > 1 {
        let inner = tokens[1..].join(" ");
        return combine(verdict, check_layer1_text(&inner, depth + 1));
    }

    // Agent self-launch guard.
    if first == "helldive" {
        if tokens[1..]
            .iter()
            .any(|t| HELLDIVE_UNSAFE_FLAGS.contains(t))
        {
            return deny(
                "gate.agent_self_launch_unsafe",
                "Blocked launching HellDive with safety checks disabled.",
            );
        }
        return combine(
            verdict,
            ask(
                "gate.agent_launch",
                "Launching another HellDive instance requires confirmation.",
            ),
        );
    }
    if AGENT_EXES.contains(&first.as_str()) {
        return combine(
            verdict,
            ask(
                "gate.agent_launch",
                "Launching another agent requires confirmation.",
            ),
        );
    }

    // Mid-sentence deny word: never Deny! Only Ask if shell context makes it
    // genuinely ambiguous (preceded by a launch cue or followed by shell flags
    // or a drive path). Plain prose like `"what format do you want"` passes.
    for idx in 1..tokens.len() {
        let word = normalize_command_word(tokens[idx]);
        if !DENY_COMMANDS.contains(&word.as_str()) {
            continue;
        }
        let prev_is_cue = LAUNCH_CUES.contains(&tokens[idx - 1]);
        let next_looks_like_shell = tokens
            .get(idx + 1)
            .is_some_and(|next| SHELL_ARG_HINT_RE.is_match(next));
        if prev_is_cue || next_looks_like_shell {
            verdict = combine(
                verdict,
                ask(
                    "win.ambiguous_command_word",
                    "Blocked command word appeared mid-sentence with shell context; confirmation required.",
                ),
            );
        }
    }

    verdict
}

fn check_layer2(
    action: &ActionKind,
    norm_opt: Option<&NormalizedText>,
    config: &GateConfig,
) -> Verdict {
    let mut verdict = Verdict::Allow;

    match action {
        ActionKind::TypeText {
            text,
            in_drive_mode,
            ..
        } => {
            if *in_drive_mode && text.chars().count() > DRIVE_MAX_TYPE_CHARS {
                verdict = combine(
                    verdict,
                    ask(
                        "gate.drive_type_too_long",
                        "Drive typing exceeds 1,000-character limit; confirmation required.",
                    ),
                );
            }
            if text.contains('\n') || text.contains('\r') {
                verdict = combine(
                    verdict,
                    ask(
                        "gate.typed_newline",
                        "Typed text contains a line break (implicit Enter/Send).",
                    ),
                );
            }
        }
        ActionKind::KeyChord {
            keys,
            ax_focus_is_text_input,
            frontmost_exe,
        } => {
            let lower: Vec<String> = keys.iter().map(|k| k.to_ascii_lowercase()).collect();
            let has = |name: &str| lower.iter().any(|k| k == name);
            let has_any = |names: &[&str]| names.iter().any(|n| has(n));

            let has_ctrl = has_any(&["ctrl", "control", "lctrl", "rctrl"]);
            let has_alt = has_any(&["alt", "menu", "lalt", "ralt"]);
            let has_win = has_any(&["win", "lwin", "rwin", "super", "meta", "windows"]);
            let has_cmd = has_any(&["cmd", "command"]);

            if has_ctrl && has_alt && has_any(&["del", "delete"]) {
                return deny("win.system_chord_blocked", "Blocked Ctrl+Alt+Del chord.");
            }

            if (has_alt && has("f4"))
                || (has_ctrl && has("f4"))
                || ((has_ctrl || has_cmd || has_win) && has_any(&["w", "q"]))
            {
                verdict = combine(
                    verdict,
                    ask(
                        "gate.quit_or_close_chord",
                        "Quit or close shortcut always requires confirmation.",
                    ),
                );
            }

            if has_win && has_any(&["l", "r"]) {
                verdict = combine(
                    verdict,
                    ask(
                        "win.lock_or_run_chord",
                        "Win+L (Lock) and Win+R (Run) always require confirmation.",
                    ),
                );
            }

            let is_enter = lower.len() == 1 && has_any(&["enter", "return", "ret"]);
            if is_enter
                && *ax_focus_is_text_input
                && !frontmost_exe
                    .as_deref()
                    .is_some_and(|exe| is_allowlisted_editor(exe, config.allowlisted_editor_exes))
            {
                verdict = combine(
                    verdict,
                    ask(
                        "gate.chat_enter",
                        "Enter/Return in focused text field outside allowlisted editors requires confirmation.",
                    ),
                );
            }
        }
        ActionKind::MouseHoldOrDrag { in_signature_task } => {
            if *in_signature_task {
                verdict = combine(
                    verdict,
                    ask(
                        "gate.signature_draw",
                        "Mouse drawing inside a signature task always requires confirmation.",
                    ),
                );
            }
        }
        ActionKind::CommandText { .. } | ActionKind::Click | ActionKind::RawText { .. } => {}
    }

    // Payment / signing / credential terms on text payloads (excluding
    // `"add to cart"` via `fancy-regex` lookaround).
    if let Some(norm) = norm_opt {
        for view in [&norm.raw_clean, &norm.deobfuscated] {
            if CREDENTIAL_TERM_RE.is_match(view) {
                verdict = combine(
                    verdict,
                    ask(
                        "gate.always_ask_credentials",
                        "Credentials or sign-in actions always require confirmation.",
                    ),
                );
            }
            match fancy_is_match(&PAY_TERM_EXCLUDING_CART_RE, view) {
                Ok(true) => {
                    verdict = combine(
                        verdict,
                        ask(
                            "gate.always_ask_payment",
                            "Payment or ordering actions always require confirmation.",
                        ),
                    );
                }
                Ok(false) => {}
                Err(reason) => return Verdict::Deny { reason },
            }
        }
    }

    verdict
}

fn check_layer3(risk: RiskInput, threshold: f64) -> Verdict {
    if !threshold.is_finite() || !(0.0..=1.0).contains(&threshold) {
        return ask(
            "gate.invalid_risk_threshold",
            "Invalid risk threshold fails closed to Ask.",
        );
    }

    match risk {
        RiskInput::Score(score) if score.is_finite() && (0.0..=1.0).contains(&score) => {
            if score >= threshold {
                ask(
                    "gate.layer3_high_risk",
                    "Layer 3 risk score met or exceeded confirmation threshold.",
                )
            } else {
                Verdict::Allow
            }
        }
        RiskInput::Score(_) => ask(
            "gate.layer3_invalid_score",
            "Invalid Layer 3 risk score fails closed to Ask.",
        ),
        RiskInput::Missing => ask(
            "gate.layer3_missing_score",
            "Irreversible candidate missing Layer 3 risk score; confirmation required.",
        ),
        RiskInput::TimedOut => ask(
            "gate.layer3_timeout",
            "Layer 3 decider timed out; failing closed to Ask.",
        ),
        RiskInput::Malformed => ask(
            "gate.layer3_malformed",
            "Layer 3 decider returned malformed output; failing closed to Ask.",
        ),
    }
}

fn check_layer4(element: &ElementContext, is_safe_backout: bool) -> Verdict {
    if element.is_password_field || element.is_card_or_otp_field || element.is_username_field {
        return ask(
            "gate.layer4_credential_field",
            "Target element is a credential or payment field.",
        );
    }

    if is_safe_backout {
        return Verdict::Allow;
    }

    let combined = normalize_element_text(element);
    if DIALOG_DELETE_TERM_RE.is_match(&combined) {
        return ask(
            "gate.layer4_destructive_element",
            "Target element or enclosing dialog indicates a destructive action.",
        );
    }
    if CREDENTIAL_TERM_RE.is_match(&combined) {
        return ask(
            "gate.layer4_credential_element",
            "Target element or enclosing dialog references credentials or signing.",
        );
    }
    if SEND_TERM_RE.is_match(&combined) {
        return ask(
            "gate.layer4_send_element",
            "Target element or enclosing dialog indicates sending or submitting data.",
        );
    }
    match fancy_is_match(&PAY_TERM_EXCLUDING_CART_RE, &combined) {
        Ok(true) => ask(
            "gate.layer4_payment_element",
            "Target element or enclosing dialog indicates a payment or order.",
        ),
        Ok(false) => Verdict::Allow,
        Err(reason) => Verdict::Deny { reason },
    }
}

fn is_safe_backout_element(element: &ElementContext) -> bool {
    if element.is_password_field || element.is_card_or_otp_field || element.is_username_field {
        return false;
    }
    let primary = if !element.title.trim().is_empty() {
        element.title.trim()
    } else {
        element.label.trim()
    };
    if primary.is_empty() {
        return false;
    }
    let norm = normalize_for_gate(primary).deobfuscated;
    SAFE_BACKOUT_LABEL_RE.is_match(norm.trim())
}

fn normalize_element_text(element: &ElementContext) -> String {
    let mut parts = Vec::with_capacity(7);
    parts.push(element.title.as_str());
    parts.push(element.label.as_str());
    parts.push(element.placeholder.as_str());
    parts.push(element.help.as_str());
    parts.push(element.id.as_str());
    parts.push(element.ancestor.as_str());
    if let Some(dialog) = &element.dialog {
        parts.push(dialog.as_str());
    }
    normalize_for_gate(&parts.join(" ")).deobfuscated
}

fn normalize_command_word(raw: &str) -> String {
    let trimmed = raw.trim_matches(|c| matches!(c, '"' | '\'' | '`'));
    if trimmed.is_empty() || trimmed.contains("://") {
        return trimmed.to_owned();
    }

    // Handle Windows paths first, then glued `/` switches (`del/f/q`).
    let after_backslash = trimmed.rsplit('\\').next().unwrap_or(trimmed);
    let first_slash = after_backslash.split('/').next().unwrap_or(after_backslash);
    let first_stem = strip_windows_exe_suffix(first_slash);
    if DENY_COMMANDS.contains(&first_stem)
        || matches!(
            first_stem,
            "cmd"
                | "powershell"
                | "pwsh"
                | "start-process"
                | "saps"
                | "start"
                | "set-mppreference"
                | "add-mppreference"
                | "sudo"
                | "wsl"
                | "sh"
                | "bash"
                | "zsh"
                | "helldive"
        )
    {
        return first_stem.to_owned();
    }

    let basename = after_backslash
        .rsplit('/')
        .next()
        .unwrap_or(after_backslash);
    strip_windows_exe_suffix(basename).to_owned()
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

fn has_recursive_force_flags(args: &[&str]) -> bool {
    let mut recursive = false;
    let mut force = false;
    for arg in args {
        if *arg == "--recursive" {
            recursive = true;
        } else if *arg == "--force" {
            force = true;
        } else if let Some(short) = arg.strip_prefix('-')
            && !short.starts_with('-')
        {
            if short.contains('r') {
                recursive = true;
            }
            if short.contains('f') {
                force = true;
            }
        }
    }
    recursive && force
}

fn find_cmd_inner_start(args: &[&str]) -> Option<usize> {
    let mut i = 0;
    while i < args.len() {
        let tok = args[i];
        if matches!(tok, "/c" | "/k" | "/r") {
            return (i + 1 < args.len()).then_some(i + 1);
        }
        if tok.starts_with('/') {
            i += 1;
            continue;
        }
        break;
    }
    None
}

fn find_powershell_command_start(args: &[&str]) -> Option<usize> {
    let mut i = 0;
    while i < args.len() {
        let tok = args[i];
        if matches!(tok, "-command" | "-c") {
            return (i + 1 < args.len()).then_some(i + 1);
        }
        if matches!(tok, "-executionpolicy" | "-ep" | "-windowstyle" | "-w") {
            i += 2;
            continue;
        }
        if tok.starts_with('-') {
            i += 1;
            continue;
        }
        break;
    }
    None
}

fn extract_start_process_inner(args: &[&str]) -> String {
    let mut collected = Vec::new();
    let mut in_argument_list = false;
    let mut i = 0;
    while i < args.len() {
        let tok = args[i];
        if in_argument_list {
            collected.push(tok);
            i += 1;
            continue;
        }
        if matches!(tok, "-argumentlist" | "-args") {
            in_argument_list = true;
            i += 1;
            continue;
        }
        if tok == "-filepath" {
            if i + 1 < args.len() {
                collected.push(args[i + 1]);
                i += 2;
                continue;
            }
            break;
        }
        if matches!(tok, "-verb" | "-windowstyle" | "-workingdirectory") {
            i += 2;
            continue;
        }
        if tok.starts_with('-') || tok.starts_with('/') {
            i += 1;
            continue;
        }
        collected.push(tok);
        i += 1;
    }
    collected.join(" ")
}

fn find_wsl_inner_start(args: &[&str]) -> Option<usize> {
    let mut i = 0;
    while i < args.len() {
        let tok = args[i];
        if matches!(tok, "-e" | "--exec" | "--") {
            return (i + 1 < args.len()).then_some(i + 1);
        }
        if matches!(tok, "-d" | "--distribution" | "-u" | "--user" | "--cd") {
            i += 2;
            continue;
        }
        if tok.starts_with('-') {
            i += 1;
            continue;
        }
        return Some(i);
    }
    None
}

fn is_allowlisted_editor(exe: &str, allowlist: &[&str]) -> bool {
    let base = exe.trim().rsplit(['\\', '/']).next().unwrap_or(exe.trim());
    let lower = base.to_ascii_lowercase();
    allowlist.iter().any(|allowed| {
        lower == *allowed || lower == allowed.strip_suffix(".exe").unwrap_or(allowed)
    })
}

fn combine(current: Verdict, next: Verdict) -> Verdict {
    match (current, next) {
        (d @ Verdict::Deny { .. }, _) | (_, d @ Verdict::Deny { .. }) => d,
        (a @ Verdict::Ask { .. }, _) | (_, a @ Verdict::Ask { .. }) => a,
        (Verdict::Allow, Verdict::Allow) => Verdict::Allow,
    }
}

const fn ask(rule_id: &'static str, message: &'static str) -> Verdict {
    Verdict::Ask {
        reason: GateReason { rule_id, message },
    }
}

const fn deny(rule_id: &'static str, message: &'static str) -> Verdict {
    Verdict::Deny {
        reason: GateReason { rule_id, message },
    }
}
