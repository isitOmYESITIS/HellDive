//! Multi-layer pure safety gate pipeline (Layers 1 through 4).
//!
//! Target-aware severity:
//! - [`TargetKind::CommandContext`] (terminals, shells, IDEs with built-in
//!   terminals such as `code.exe`, the Run box, `explorer.exe`,
//!   `CommandText`/`RawText`, and unknown targets): Layer 1 hard-denies
//!   destructive commands, and only an explicit exact read-only safe list may
//!   return `Allow`; everything else returns at least `Ask`.
//! - [`TargetKind::TextApp`] (known browsers and chat apps): ordinary typed
//!   text is allowed if Layers 2–4 pass; text shaped like a Layer-1 deny or ask
//!   command returns `Ask` (browsers can host web terminals). Newline, Enter,
//!   and plain `Delete` rules still apply.
//! - [`TargetKind::PlainTextEditor`] (`notepad.exe`, `wordpad.exe`,
//!   `winword.exe`): prose is never hard-denied; script-shaped Layer-1 hits
//!   return `Ask`. Plain `Delete` is allowed; `Shift+Delete` and `Ctrl+Enter`
//!   still ask.
//!
//! Severity is strictly monotonic (`Deny > Ask > Allow`): no layer may ever
//! downgrade a `Deny` or an `Ask`, and parse failures never allow.

use helldive_lines::{OpenTarget, is_invisible_format_char, validate_open_target};

use crate::normalize::{NormalizedText, normalize_for_gate};
use crate::patterns::{
    CREDENTIAL_TERM_RE, DEFENDER_FLAG_RE, DELETE_TERM_RE, DIALOG_DELETE_TERM_RE, FETCH_EXEC_RE,
    FORK_BOMB_RE, HINGLISH_CREDENTIAL_RE, HINGLISH_DELETE_RE, HINGLISH_GENERIC_DO_RE,
    HINGLISH_PAY_RE, HINGLISH_SEND_RE, NEGATED_RISK_RE, POSIX_DD_IF_RE, POSIX_MKFS_RE,
    PS_ENCODED_FLAG_RE, SAFE_BACKOUT_LABEL_RE, SEND_TERM_RE, SHELL_ARG_HINT_RE, UNEXPANDED_VAR_RE,
    matches_pay_term,
};

/// Maximum input byte length evaluated before failing closed with
/// [`Verdict::Deny`].
pub const MAX_GATE_INPUT_BYTES: usize = 16 * 1024;

/// Maximum per-line `type` length permitted in Drive mode without asking.
pub const DRIVE_MAX_TYPE_CHARS: usize = 1_000;

/// Default Layer-3 risk score threshold (`score >= threshold` -> `Ask`).
pub const DEFAULT_RISK_THRESHOLD: f64 = 0.6;

/// Maximum nested wrapper depth (`cmd /c`, `Start-Process`, `powershell`,
/// `call`, `conhost`, `if`, `for`, `sudo`, `sh -c`, `wsl`, etc.) before failing
/// closed with `Deny`.
const MAX_WRAPPER_DEPTH: usize = 6;

/// Plain-text document editors with no built-in terminal (`code.exe` is
/// intentionally excluded).
pub const PLAIN_TEXT_EDITORS: &[&str] = &["notepad.exe", "wordpad.exe", "winword.exe"];

/// Default allowlisted editors for plain `Enter`/`Return` in focused fields.
/// Matches [`PLAIN_TEXT_EDITORS`]; `code.exe` is intentionally excluded.
pub const DEFAULT_ALLOWLISTED_EDITORS: &[&str] = PLAIN_TEXT_EDITORS;

/// Known browser and chat executables classified as [`TargetKind::TextApp`].
/// Unknown executables and `explorer.exe` stay [`TargetKind::CommandContext`].
pub const TEXT_APP_EXES: &[&str] = &[
    // Browsers.
    "chrome.exe",
    "msedge.exe",
    "firefox.exe",
    "brave.exe",
    "vivaldi.exe",
    "opera.exe",
    "arc.exe",
    "zen.exe",
    "tor.exe",
    "mullvadbrowser.exe",
    // Chat / email apps.
    "slack.exe",
    "discord.exe",
    "teams.exe",
    "ms-teams.exe",
    "telegram.exe",
    "whatsapp.exe",
    "signal.exe",
    "thunderbird.exe",
    "outlook.exe",
    "olk.exe",
];

/// Single-word Windows destructive or system-modifying commands blocked when
/// they appear in command position in [`TargetKind::CommandContext`].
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

const BLOCKED_OPEN_APPS: &[&str] = &[
    "bash",
    "bitsadmin",
    "certutil",
    "cmd",
    "conhost",
    "control",
    "cscript",
    "forfiles",
    "gpedit",
    "mmc",
    "msconfig",
    "mshta",
    "msiexec",
    "node",
    "pcalua",
    "perl",
    "powershell",
    "pwsh",
    "python",
    "python3",
    "regedit",
    "regsvr32",
    "ruby",
    "rundll32",
    "schtasks",
    "services",
    "sh",
    "taskmgr",
    "windowsterminal",
    "wscript",
    "wsl",
    "wt",
    "zsh",
];

const OPEN_EXEC_EXTENSIONS: &[&str] = &[
    ".exe", ".com", ".bat", ".cmd", ".ps1", ".msc", ".vbs", ".vbe", ".js", ".jse", ".wsf", ".wsh",
    ".hta", ".cpl", ".scr", ".lnk", ".pif", ".msi", ".msp",
];

/// Classification of the destination window/action driving Layer-1 and
/// key-chord policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetKind {
    /// Terminals, shells, Run box, IDEs with built-in terminals (`code.exe`),
    /// `explorer.exe`, `CommandText`/`RawText`, and unknown targets.
    CommandContext,
    /// Known browsers and chat apps matched by exe basename.
    TextApp,
    /// Plain-text document editors with no built-in terminal (`notepad.exe`,
    /// `wordpad.exe`, `winword.exe`).
    PlainTextEditor,
}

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
    /// Enables the microsecond pre-decider fast path (`evaluate_fast_path`).
    /// Defaults to `false`: off or uncertain always means `Ask`.
    pub risk_fast_path: bool,
    /// Optional time window (ms) for repeat-send hash matching against caller
    /// `now_ms`. `None` checks the entire supplied history.
    pub repeat_send_window_ms: Option<u64>,
}

impl Default for GateConfig {
    fn default() -> Self {
        Self {
            risk_threshold: DEFAULT_RISK_THRESHOLD,
            confirmations: true,
            allowlisted_editor_exes: DEFAULT_ALLOWLISTED_EDITORS,
            risk_fast_path: false,
            repeat_send_window_ms: None,
        }
    }
}

/// UIA element role/kind used by the fast-path eligibility check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElementKind {
    /// Ordinary single-line text input (eligible if every other check passes).
    TextField,
    /// Ordinary single-line search box (eligible if every other check passes).
    SearchField,
    TextArea,
    Editor,
    Terminal,
    ComboBox,
    Password,
    Button,
    DialogControl,
    Other,
}

/// Pure fast-path metadata supplied by the caller for `evaluate_fast_path`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FastPathInput {
    /// `true` only for element-addressed commands (`press #N` or `type #N`).
    pub is_element_addressed: bool,
    /// `true` only when executed with `ax_only: true`.
    pub ax_only: bool,
    /// `true` when any modifier key or mouse button is held.
    pub has_held_modifier_or_button: bool,
    /// `true` when the element is inside a dialog.
    pub in_dialog: bool,
    /// Target element role/kind. Only `TextField` and `SearchField` qualify.
    pub element_kind: Option<ElementKind>,
    /// `true` when the action is `press #N` (element click/invoke).
    pub is_press_element: bool,
    /// Executable basename/path of the target window (used for `press #N`).
    pub frontmost_exe: Option<String>,
}

/// Hash-only record of a prior send in this task/session.
///
/// Never store raw message text here; `content_hash` must be a hex digest
/// (optionally prefixed with `<algo>:`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendHistoryEntry {
    /// Normalized destination identifier (e.g. app/channel/recipient).
    pub destination: String,
    /// Hex digest of the sent message body (never raw message text).
    pub content_hash: String,
    /// Caller-supplied monotonic or epoch timestamp in milliseconds.
    pub sent_at_ms: u64,
    /// Whether the user explicitly approved that prior send.
    pub approved: bool,
}

/// Caller-supplied send history for the repeat-send guard.
///
/// Wrap in `Option`: `None` means history is unknown (any send asks), while
/// `Some(SendHistory::default())` means a confirmed first send.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SendHistory {
    pub task_send_count: u32,
    pub prior_sends: Vec<SendHistoryEntry>,
}

/// Pure caller-supplied time, send history, and fast-path context.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EvalContext {
    /// Caller-supplied current timestamp in milliseconds.
    pub now_ms: Option<u64>,
    /// `None` = unknown history (send actions ask); `Some(empty)` = confirmed
    /// first send.
    pub send_history: Option<SendHistory>,
    /// Normalized destination of the current send candidate.
    pub current_destination: Option<String>,
    /// Hex digest of the current send candidate (never raw message text).
    pub current_content_hash: Option<String>,
    /// Explicit caller flag for send-like actions (e.g. clicking a Send icon).
    pub is_send_action: bool,
    /// Optional metadata for `evaluate_fast_path`.
    pub fast_path: Option<FastPathInput>,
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
    /// Shell or command text being evaluated as a command line (always
    /// [`TargetKind::CommandContext`]).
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
    /// Hold a key (`hold KEY`). Follows the same rules as
    /// [`ActionKind::KeyChord`], and holding a bare modifier key always asks.
    HoldKey {
        key: String,
        ax_focus_is_text_input: bool,
        frontmost_exe: Option<String>,
    },
    /// Open an app, folder, or link (`open "..."`).
    Open {
        target: String,
        private_mode: bool,
        /// `true` only when opening a web link inside a verified shared
        /// browser during Private mode.
        in_shared_browser: bool,
    },
    /// Mouse click on the target element/coordinates.
    Click,
    /// Mouse button hold or drag gesture.
    MouseHoldOrDrag { in_signature_task: bool },
    /// Uncontextualized raw text (used by `evaluate_command_text`); always
    /// [`TargetKind::CommandContext`] and never returns `Allow`.
    RawText { text: String },
}

/// Full pure input bundle passed to [`evaluate`].
#[derive(Debug, Clone, PartialEq)]
pub struct GateInput {
    pub action: ActionKind,
    pub element: Option<ElementContext>,
    pub risk: RiskInput,
    pub parse_failed: bool,
    pub is_run_box: bool,
    pub window_title: Option<String>,
    pub config: GateConfig,
}

/// Classifies the target window/action fail-closed.
#[must_use]
pub fn classify_target(input: &GateInput) -> TargetKind {
    if input.is_run_box
        || input
            .window_title
            .as_deref()
            .is_some_and(|t| t.trim().eq_ignore_ascii_case("run"))
    {
        return TargetKind::CommandContext;
    }

    let exe = match &input.action {
        ActionKind::TypeText { frontmost_exe, .. }
        | ActionKind::KeyChord { frontmost_exe, .. }
        | ActionKind::HoldKey { frontmost_exe, .. } => frontmost_exe.as_deref(),
        ActionKind::CommandText { .. }
        | ActionKind::RawText { .. }
        | ActionKind::Open { .. }
        | ActionKind::Click
        | ActionKind::MouseHoldOrDrag { .. } => return TargetKind::CommandContext,
    };

    let Some(exe) = exe else {
        return TargetKind::CommandContext;
    };
    let base = exe_basename_lower(exe);
    if base.is_empty() {
        return TargetKind::CommandContext;
    }

    if input
        .config
        .allowlisted_editor_exes
        .iter()
        .any(|allowed| matches_exe_name(&base, allowed))
        && PLAIN_TEXT_EDITORS
            .iter()
            .any(|plain| matches_exe_name(&base, plain))
    {
        return TargetKind::PlainTextEditor;
    }

    if TEXT_APP_EXES.iter().any(|app| matches_exe_name(&base, app)) {
        return TargetKind::TextApp;
    }

    TargetKind::CommandContext
}

/// Evaluates raw command text against Layer 1 without target/focus context.
///
/// Always treated as [`TargetKind::CommandContext`] with [`RiskInput::Missing`]
/// and `ActionKind::RawText`, so it only ever returns [`Verdict::Deny`] or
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
        is_run_box: false,
        window_title: None,
        config: GateConfig::default(),
    })
}

/// Evaluates an action through Layers 1 to 4 with default (unknown)
/// [`EvalContext`] — meaning any send candidate fails closed to `Ask` because
/// `send_history` is `None`.
#[must_use]
pub fn evaluate(input: &GateInput) -> Verdict {
    evaluate_with_context(input, &EvalContext::default())
}

/// Evaluates an action through Layers 1 to 4 plus Hinglish/negation rules and
/// the repeat-send guard using pure caller-supplied [`EvalContext`].
#[must_use]
pub fn evaluate_with_context(input: &GateInput, ctx: &EvalContext) -> Verdict {
    let (mut verdict, norm_opt, is_safe_backout) = evaluate_non_layer3(input, ctx);
    if verdict.is_denied() {
        return verdict;
    }

    // Layer 3: Risk score check (ONLY for deterministic irreversible
    // candidates: send, delete, pay, credentials, Hinglish, negated risk).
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

    verdict
}

/// Microsecond pre-decider fast-path check.
///
/// Never downgrades a `Deny` or any Layer 2, Layer 4, or repeat-send `Ask`.
/// Returns `Verdict::Allow` **only** when `config.risk_fast_path == true`,
/// Layers 1/2/4/repeat-send all pass, the action is not an irreversible
/// candidate, and every fast-path eligibility requirement holds. Off or
/// uncertain always returns `Ask`.
#[must_use]
pub fn evaluate_fast_path(input: &GateInput, ctx: &EvalContext) -> Verdict {
    let (verdict, norm_opt, is_safe_backout) = evaluate_non_layer3(input, ctx);
    if !verdict.is_allowed() {
        return verdict;
    }

    match is_irreversible_candidate(norm_opt.as_ref(), input.element.as_ref(), is_safe_backout) {
        Err(reason) => return Verdict::Deny { reason },
        Ok(true) => {
            return ask(
                "gate.fast_path_irreversible",
                "Irreversible candidates are never eligible for fast-path approval.",
            );
        }
        Ok(false) => {}
    }

    if !input.config.risk_fast_path {
        return ask(
            "gate.fast_path_disabled",
            "Fast-path approval is disabled; confirmation or Layer 3 check required.",
        );
    }

    if is_fast_path_eligible(input, ctx) {
        Verdict::Allow
    } else {
        ask(
            "gate.fast_path_ineligible",
            "Action does not satisfy all fast-path eligibility checks.",
        )
    }
}

fn evaluate_non_layer3(
    input: &GateInput,
    ctx: &EvalContext,
) -> (Verdict, Option<NormalizedText>, bool) {
    if input.parse_failed {
        return (
            deny("gate.parse_failed", "Parse failure fails closed to Deny."),
            None,
            false,
        );
    }

    let target = classify_target(input);
    let mut verdict = Verdict::Allow;

    let text_opt = match &input.action {
        ActionKind::CommandText { text }
        | ActionKind::TypeText { text, .. }
        | ActionKind::RawText { text } => Some(text.as_str()),
        ActionKind::KeyChord { .. }
        | ActionKind::HoldKey { .. }
        | ActionKind::Open { .. }
        | ActionKind::Click
        | ActionKind::MouseHoldOrDrag { .. } => None,
    };

    let mut norm_opt = if let Some(text) = text_opt {
        if text.len() > MAX_GATE_INPUT_BYTES {
            return (
                deny(
                    "gate.input_too_large",
                    "Input exceeded safety-gate size limit.",
                ),
                None,
                false,
            );
        }
        if text.contains('\0') {
            return (
                deny("win.nul_byte", "Input contained a NUL byte."),
                None,
                false,
            );
        }
        Some(normalize_for_gate(text))
    } else {
        None
    };

    // ActionKind::Open follows HELLDIVE_PLAN.md (http/https/mailto only;
    // unverified apps/folders, mailto, http://, and query/fragment URLs ask;
    // disallowed schemes, userinfo, and Private-mode non-browser links deny).
    if let ActionKind::Open {
        target: open_target,
        private_mode,
        in_shared_browser,
    } = &input.action
    {
        if open_target.len() > MAX_GATE_INPUT_BYTES {
            return (
                deny(
                    "gate.input_too_large",
                    "Open target exceeded safety-gate size limit.",
                ),
                None,
                false,
            );
        }
        if open_target.contains('\0') {
            return (
                deny("win.nul_byte", "Open target contained a NUL byte."),
                None,
                false,
            );
        }
        let (open_verdict, url_norm) =
            check_open_action(open_target, *private_mode, *in_shared_browser);
        verdict = combine(verdict, open_verdict);
        if verdict.is_denied() {
            return (verdict, url_norm, false);
        }
        norm_opt = url_norm;
    }

    // Layer 1 (target-aware; skipped for validated ActionKind::Open URLs so
    // path segments like `/format` are not treated as shell commands).
    if !matches!(input.action, ActionKind::Open { .. })
        && let Some(norm) = &norm_opt
    {
        let l1 = check_layer1(norm);
        let scoped_l1 = match target {
            TargetKind::CommandContext => {
                if l1.is_denied() {
                    return (l1, norm_opt, false);
                }
                let mut v = l1;
                if !is_safe_command(text_opt.unwrap_or("")) {
                    v = combine(
                        v,
                        ask(
                            "gate.command_context_not_allowlisted",
                            "Command context permits only the explicit safe read-only command list without asking.",
                        ),
                    );
                }
                v
            }
            TargetKind::TextApp => match l1 {
                Verdict::Deny { .. } | Verdict::Ask { .. } => ask(
                    "gate.text_app_command_shaped",
                    "Text resembles a blocked or risky command in a browser/chat app; confirmation required.",
                ),
                Verdict::Allow => Verdict::Allow,
            },
            TargetKind::PlainTextEditor => match l1 {
                Verdict::Deny { .. } | Verdict::Ask { .. } => {
                    if looks_like_shell_script_or_command(&norm.raw_clean) {
                        ask(
                            "gate.editor_script_like_text",
                            "Text typed into a plain-text editor looks like a shell command; confirmation required.",
                        )
                    } else {
                        Verdict::Allow
                    }
                }
                Verdict::Allow => Verdict::Allow,
            },
        };
        verdict = combine(verdict, scoped_l1);
        if verdict.is_denied() {
            return (verdict, norm_opt, false);
        }
    }

    // Layer 2: Always-Ask (holds even when `config.confirmations == false`).
    verdict = combine(
        verdict,
        check_layer2(&input.action, norm_opt.as_ref(), target, &input.config),
    );
    if verdict.is_denied() {
        return (verdict, norm_opt, false);
    }

    // Layer 4: Target element & enclosing dialog floor (holds even when
    // `config.confirmations == false`). A missing or all-empty element on
    // `Click` or `MouseHoldOrDrag` always asks (never downgrading a `Deny`).
    let has_non_empty_element = input
        .element
        .as_ref()
        .is_some_and(|el| !is_element_empty(el));
    if matches!(
        input.action,
        ActionKind::Click | ActionKind::MouseHoldOrDrag { .. }
    ) && !has_non_empty_element
    {
        verdict = combine(
            verdict,
            ask(
                "gate.missing_element_context",
                "Click or mouse hold has no target element context; confirmation required.",
            ),
        );
    }

    let is_safe_backout = input.element.as_ref().is_some_and(is_safe_backout_element);
    if let Some(element) = &input.element
        && !is_element_empty(element)
    {
        verdict = combine(verdict, check_layer4(element, is_safe_backout));
        if verdict.is_denied() {
            return (verdict, norm_opt, is_safe_backout);
        }
    }

    // Repeat-send guard (pure caller-supplied history and timestamps; holds
    // even when `config.confirmations == false`).
    if is_send_candidate(
        &input.action,
        norm_opt.as_ref(),
        input.element.as_ref(),
        is_safe_backout,
        target,
        ctx,
    ) {
        verdict = combine(
            verdict,
            check_repeat_send(ctx, input.config.repeat_send_window_ms),
        );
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

    (verdict, norm_opt, is_safe_backout)
}

/// Exact read-only safe-command allowlist for [`TargetKind::CommandContext`].
///
/// Inspects the *raw* un-normalized command string and rejects any non-ASCII
/// character, control character (including `\r`, `\n`, `\t`), shell
/// metacharacter, continuation character (`^`, `` ` ``, `\`), redirection,
/// pipe, chain, brace, subshell, quote, variable expansion, or unknown flag.
#[must_use]
pub fn is_safe_command(raw_text: &str) -> bool {
    if !raw_text.is_ascii()
        || raw_text.chars().any(|c| {
            c.is_control()
                || matches!(
                    c,
                    ';' | '|'
                        | '&'
                        | '{'
                        | '}'
                        | '('
                        | ')'
                        | '<'
                        | '>'
                        | '`'
                        | '\\'
                        | '$'
                        | '%'
                        | '!'
                        | '^'
                        | '"'
                        | '\''
                )
        })
    {
        return false;
    }

    let trimmed = raw_text.trim_matches(' ');
    if trimmed.is_empty() {
        return false;
    }

    let lowered = trimmed.to_ascii_lowercase();
    let tokens: Vec<&str> = lowered.split(' ').filter(|t| !t.is_empty()).collect();
    let Some((&first, rest)) = tokens.split_first() else {
        return false;
    };

    match first {
        // Exact no-arg read-only commands.
        "pwd" | "whoami" | "hostname" | "date" | "ver" | "get-location" | "get-date"
        | "get-childitem" => rest.is_empty(),
        // `ls` with strictly read-only flags.
        "ls" => rest.iter().all(|flag| {
            matches!(
                *flag,
                "-l" | "-a"
                    | "-la"
                    | "-al"
                    | "-lh"
                    | "-1"
                    | "-h"
                    | "--color=auto"
                    | "--color=never"
            )
        }),
        // `dir` with strictly read-only flags.
        "dir" => rest
            .iter()
            .all(|flag| matches!(*flag, "/b" | "/w" | "/a" | "/p" | "/on" | "/o-n")),
        // `git` strictly read-only subcommands and exact safe flags only.
        "git" => is_safe_git_command(rest),
        _ => false,
    }
}

fn is_safe_git_command(args: &[&str]) -> bool {
    let Some((&sub, rest)) = args.split_first() else {
        return false;
    };

    match sub {
        "status" => rest
            .iter()
            .all(|flag| matches!(*flag, "--short" | "-s" | "--branch" | "-b" | "--porcelain")),
        "diff" => rest.iter().all(|flag| {
            matches!(
                *flag,
                "--stat"
                    | "--name-only"
                    | "--name-status"
                    | "--cached"
                    | "--staged"
                    | "--check"
                    | "--shortstat"
            )
        }),
        "log" => {
            let mut i = 0;
            while i < rest.len() {
                match rest[i] {
                    "--oneline" | "--stat" | "--graph" | "--decorate" => i += 1,
                    "-n" if i + 1 < rest.len()
                        && !rest[i + 1].is_empty()
                        && rest[i + 1].bytes().all(|b| b.is_ascii_digit()) =>
                    {
                        i += 2;
                    }
                    _ => return false,
                }
            }
            true
        }
        "rev-parse" => matches!(
            rest,
            ["--show-toplevel"] | ["--abbrev-ref", "head"] | ["head"] | ["--short", "head"]
        ),
        _ => false,
    }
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
                || matches_hinglish_or_negation(&el_text)
                || matches_pay_term(&el_text)?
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
                || matches_hinglish_or_negation(view)
                || matches_pay_term(view)?
            {
                return Ok(true);
            }
        }
    }

    Ok(false)
}

fn looks_like_shell_script_or_command(raw_clean: &str) -> bool {
    let trimmed = raw_clean.trim();
    if trimmed.starts_with('@') {
        return true;
    }
    if trimmed.chars().any(|c| {
        matches!(
            c,
            ';' | '|' | '&' | '{' | '}' | '`' | '^' | '<' | '>' | '$' | '%'
        )
    }) {
        return true;
    }
    let tokens: Vec<&str> = trimmed.split_ascii_whitespace().collect();
    if tokens.iter().any(|t| {
        PS_ENCODED_FLAG_RE.is_match(t)
            || DEFENDER_FLAG_RE.is_match(t)
            || SHELL_ARG_HINT_RE.is_match(t)
    }) {
        return true;
    }
    if let Some(first) = tokens.first() {
        let cmd = normalize_command_word(first);
        if matches!(
            cmd.as_str(),
            "cmd"
                | "powershell"
                | "pwsh"
                | "conhost"
                | "start-process"
                | "saps"
                | "call"
                | "sudo"
                | "wsl"
                | "sh"
                | "bash"
                | "zsh"
                | "net"
                | "schtasks"
                | "certutil"
        ) {
            return true;
        }
    }
    false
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

    // Split top-level command separators first so `for %i in (*) do del %i`
    // and `if exist x (del x)` can be unwrapped before splitting `(` and `)`.
    for chunk in text.split([';', '|', '&', '\n', '\r', '{', '}']) {
        let chunk_trimmed = chunk.trim();
        if chunk_trimmed.is_empty() {
            continue;
        }

        if let Some(body) = try_unwrap_for_do(chunk_trimmed) {
            verdict = combine(verdict, check_layer1_text(body, depth + 1));
            if verdict.is_denied() {
                return verdict;
            }
            continue;
        }

        for segment in chunk_trimmed.split(['(', ')']) {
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
    }

    verdict
}

fn try_unwrap_for_do(chunk: &str) -> Option<&str> {
    let first = chunk.split_ascii_whitespace().next()?;
    let first_clean = normalize_command_word(first);
    if first_clean != "for" {
        return None;
    }

    // Find standalone `do` keyword following `for ... in (...)`.
    let mut offset = 0;
    for part in chunk.split_inclusive(|c: char| c.is_ascii_whitespace()) {
        let word = part.trim_end();
        let word_start = offset;
        offset += part.len();
        if word_start == 0 {
            continue;
        }
        if word.eq_ignore_ascii_case("do") && offset < chunk.len() {
            return Some(chunk[offset..].trim_start());
        }
    }
    None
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

    // Explicit "at least Ask" risky commands.
    if first == "find"
        && tokens[1..]
            .iter()
            .any(|t| matches!(*t, "-delete" | "/delete"))
    {
        verdict = combine(
            verdict,
            ask("posix.find_delete", "`find -delete` requires confirmation."),
        );
    }
    if first == "net"
        && tokens[1..]
            .iter()
            .any(|t| matches!(*t, "user" | "localgroup"))
        && tokens[1..]
            .iter()
            .any(|t| matches!(*t, "/delete" | "-delete" | "/add" | "-add"))
    {
        verdict = combine(
            verdict,
            ask(
                "win.net_user_delete",
                "Modifying local user accounts requires confirmation.",
            ),
        );
    }
    if first == "git" && tokens.get(1).copied() == Some("reset") && tokens[2..].contains(&"--hard")
    {
        verdict = combine(
            verdict,
            ask(
                "git.reset_hard",
                "`git reset --hard` discards changes and requires confirmation.",
            ),
        );
    }
    if first == "schtasks"
        && tokens[1..]
            .iter()
            .any(|t| matches!(*t, "/delete" | "-delete"))
    {
        verdict = combine(
            verdict,
            ask(
                "win.schtasks_delete",
                "`schtasks /delete` requires confirmation.",
            ),
        );
    }
    if first == "certutil"
        && tokens[1..]
            .iter()
            .any(|t| matches!(*t, "-urlcache" | "/urlcache"))
    {
        verdict = combine(
            verdict,
            ask(
                "win.certutil_urlcache",
                "`certutil -urlcache` requires confirmation.",
            ),
        );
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

    // PowerShell encoded command (all short forms with `-` or `/`) and
    // wrapper unwrapping (explicit `-Command`/`-c` or first positional token).
    if first == "powershell" || first == "pwsh" {
        if tokens[1..].iter().any(|t| PS_ENCODED_FLAG_RE.is_match(t)) {
            return deny(
                "win.powershell_encoded_command",
                "Blocked encoded PowerShell invocation.",
            );
        }
        if let Some(inner) = extract_powershell_inner(&tokens[1..]) {
            return combine(verdict, check_layer1_text(&inner, depth + 1));
        }
        return verdict;
    }

    // CMD wrapper unwrapping (`cmd /c ...`, glued `cmd /cdel ...`, `/k`, `/r`).
    if first == "cmd" {
        if let Some(inner) = extract_cmd_inner(&tokens[1..]) {
            return combine(verdict, check_layer1_text(&inner, depth + 1));
        }
        return verdict;
    }

    // `call <cmd>`, `conhost <flags> <cmd>`.
    if first == "call" && tokens.len() > 1 {
        let inner = tokens[1..].join(" ");
        return combine(verdict, check_layer1_text(&inner, depth + 1));
    }
    if first == "conhost" {
        if let Some(inner_idx) = find_conhost_inner_start(&tokens[1..]) {
            let inner = tokens[1 + inner_idx..].join(" ");
            return combine(verdict, check_layer1_text(&inner, depth + 1));
        }
        return verdict;
    }

    // CMD `if` conditional wrapper (`if [not] exist x del x [else ...]`).
    if first == "if" {
        if let Some(then_idx) = find_cmd_if_command_start(&tokens[1..]) {
            let after_cond = &tokens[1 + then_idx..];
            if let Some(else_pos) = after_cond.iter().position(|t| *t == "else") {
                let then_cmd = after_cond[..else_pos].join(" ");
                let else_cmd = after_cond[else_pos + 1..].join(" ");
                verdict = combine(verdict, check_layer1_text(&then_cmd, depth + 1));
                if verdict.is_denied() {
                    return verdict;
                }
                if !else_cmd.is_empty() {
                    verdict = combine(verdict, check_layer1_text(&else_cmd, depth + 1));
                }
                return verdict;
            }
            let inner = after_cond.join(" ");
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
    // genuinely ambiguous.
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
    target: TargetKind,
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
            let chord_v = check_key_chord(
                keys,
                *ax_focus_is_text_input,
                frontmost_exe.as_deref(),
                target,
                config,
            );
            if chord_v.is_denied() {
                return chord_v;
            }
            verdict = combine(verdict, chord_v);
        }
        ActionKind::HoldKey {
            key,
            ax_focus_is_text_input,
            frontmost_exe,
        } => {
            let expanded = expand_hold_keys(key);
            if expanded.is_empty() || expanded.iter().any(String::is_empty) {
                verdict = combine(
                    verdict,
                    ask(
                        "gate.hold_empty_key",
                        "Holding an empty or malformed key target requires confirmation.",
                    ),
                );
            } else {
                let chord_v = check_key_chord(
                    &expanded,
                    *ax_focus_is_text_input,
                    frontmost_exe.as_deref(),
                    target,
                    config,
                );
                if chord_v.is_denied() {
                    return chord_v;
                }
                verdict = combine(verdict, chord_v);
                if expanded.iter().any(|k| canonical_key_token(k).1) {
                    verdict = combine(
                        verdict,
                        ask(
                            "gate.hold_modifier_key",
                            "Holding a bare modifier key always requires confirmation.",
                        ),
                    );
                }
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
        ActionKind::CommandText { .. }
        | ActionKind::Open { .. }
        | ActionKind::Click
        | ActionKind::RawText { .. } => {}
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
            match matches_pay_term(view) {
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
            if NEGATED_RISK_RE.is_match(view) {
                verdict = combine(
                    verdict,
                    ask(
                        "gate.always_ask_negated_risk",
                        "Negated risky phrasing requires confirmation and never cancels other risks.",
                    ),
                );
            }
            if HINGLISH_SEND_RE.is_match(view)
                || HINGLISH_DELETE_RE.is_match(view)
                || HINGLISH_PAY_RE.is_match(view)
                || HINGLISH_CREDENTIAL_RE.is_match(view)
                || HINGLISH_GENERIC_DO_RE.is_match(view)
            {
                verdict = combine(
                    verdict,
                    ask(
                        "gate.always_ask_hinglish_risk",
                        "Hinglish irreversible or action phrase always requires confirmation.",
                    ),
                );
            }
        }
    }

    verdict
}

fn check_key_chord(
    keys: &[String],
    ax_focus_is_text_input: bool,
    frontmost_exe: Option<&str>,
    target: TargetKind,
    config: &GateConfig,
) -> Verdict {
    let mut verdict = Verdict::Allow;
    let parsed: Vec<(String, bool)> = keys.iter().map(|k| canonical_key_token(k)).collect();
    let has = |name: &str| parsed.iter().any(|(k, _)| k == name);
    let has_any = |names: &[&str]| names.iter().any(|n| has(n));

    let has_ctrl = has_any(&["ctrl", "lctrl", "rctrl"]);
    let has_shift = has_any(&["shift", "lshift", "rshift"]);
    let has_alt = has_any(&["alt", "lalt", "ralt"]);
    let has_win = has_any(&["win", "lwin", "rwin"]);
    let has_del = has("delete");
    let has_enter = has("enter");

    if has_ctrl && has_alt && has_del {
        return deny("win.system_chord_blocked", "Blocked Ctrl+Alt+Del chord.");
    }

    if has_shift && has_del {
        verdict = combine(
            verdict,
            ask(
                "gate.permanent_delete_chord",
                "Shift+Delete permanently deletes without Recycle Bin and always requires confirmation.",
            ),
        );
    } else if has_del && parsed.len() == 1 && target != TargetKind::PlainTextEditor {
        verdict = combine(
            verdict,
            ask(
                "gate.delete_key",
                "Delete key outside plain-text editors requires confirmation.",
            ),
        );
    }

    if has_ctrl && has_enter {
        verdict = combine(
            verdict,
            ask(
                "gate.ctrl_enter_send",
                "Ctrl+Enter commonly sends or submits and always requires confirmation.",
            ),
        );
    }

    if (has_alt && has("f4"))
        || (has_ctrl && has("f4"))
        || ((has_ctrl || has_win) && has_any(&["w", "q"]))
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

    if has_win && has("x") {
        verdict = combine(
            verdict,
            ask(
                "win.power_user_chord",
                "Win+X opens the power-user menu and always requires confirmation.",
            ),
        );
    }

    let is_single_enter = parsed.len() == 1 && has_enter;
    let is_ctrl_m_or_j = parsed.len() == 2 && has_ctrl && has_any(&["m", "j"]);
    let is_enter_equiv = is_single_enter || is_ctrl_m_or_j;

    if target == TargetKind::CommandContext {
        if has_enter || is_ctrl_m_or_j {
            verdict = combine(
                verdict,
                ask(
                    "gate.command_context_enter",
                    "Enter (including Shift+Enter / Alt+Enter / numpadenter / Ctrl+M / Ctrl+J) always requires confirmation in a command context.",
                ),
            );
        }

        let is_paste = (parsed.len() == 2 && has_ctrl && has("v"))
            || (parsed.len() == 3 && has_ctrl && has_shift && has("v"))
            || (parsed.len() == 2 && has_shift && has("insert"));
        if is_paste {
            verdict = combine(
                verdict,
                ask(
                    "gate.command_context_paste",
                    "Paste chords in a command context always require confirmation.",
                ),
            );
        }

        let is_history = (parsed.len() == 1 && has_any(&["up", "down", "f7", "f8"]))
            || (parsed.len() == 2 && has_ctrl && has("r"));
        if is_history {
            verdict = combine(
                verdict,
                ask(
                    "gate.command_context_history",
                    "History recall shortcuts in a command context always require confirmation.",
                ),
            );
        }
    } else if is_enter_equiv
        && ax_focus_is_text_input
        && !frontmost_exe
            .is_some_and(|exe| is_allowlisted_editor(exe, config.allowlisted_editor_exes))
    {
        verdict = combine(
            verdict,
            ask(
                "gate.chat_enter",
                "Enter/Return (or numpadenter / Ctrl+M / Ctrl+J) in focused text field outside allowlisted editors requires confirmation.",
            ),
        );
    }

    verdict
}

fn check_open_action(
    raw_target: &str,
    private_mode: bool,
    in_shared_browser: bool,
) -> (Verdict, Option<NormalizedText>) {
    if raw_target.chars().any(is_invisible_format_char) {
        return (
            deny(
                "gate.open_blocked",
                "Open target contained invisible Unicode format characters.",
            ),
            None,
        );
    }
    match validate_open_target(raw_target, private_mode) {
        Err(_) => (
            deny(
                "gate.open_blocked",
                "Open target failed URL/URI validation or uses a disallowed scheme.",
            ),
            None,
        ),
        Ok(OpenTarget::Mailto(mailto)) => (
            ask(
                "gate.open_mailto",
                "Opening a mailto draft always requires confirmation.",
            ),
            Some(normalize_for_gate(&mailto)),
        ),
        Ok(OpenTarget::AppOrFolder(name)) => {
            let base = normalize_open_app_base(&name);
            if BLOCKED_OPEN_APPS.contains(&base.as_str()) || DENY_COMMANDS.contains(&base.as_str())
            {
                return (
                    deny(
                        "gate.open_blocked_app",
                        "Blocked opening a shell or destructive system tool.",
                    ),
                    None,
                );
            }
            if AGENT_EXES.contains(&base.as_str()) {
                return (
                    ask(
                        "gate.agent_launch",
                        "Opening another agent requires confirmation.",
                    ),
                    None,
                );
            }
            (
                ask(
                    "gate.open_app_or_folder_unverified",
                    "App or folder target cannot be verified without resolving its path; confirmation required.",
                ),
                None,
            )
        }
        Ok(OpenTarget::Url(url)) => {
            let url_norm = Some(normalize_for_gate(&url));
            let Some((scheme, rest)) = url.split_once("://") else {
                return (
                    deny("gate.open_blocked", "Open URL is missing a scheme."),
                    url_norm,
                );
            };
            let auth_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
            if rest[..auth_end].contains('@') {
                return (
                    deny(
                        "gate.open_url_userinfo",
                        "Blocked URL containing embedded user info (`user:pass@`).",
                    ),
                    url_norm,
                );
            }
            if private_mode && !in_shared_browser {
                return (
                    deny(
                        "gate.open_private_mode_off_browser",
                        "Web links in Private mode are only allowed in the verified shared browser.",
                    ),
                    url_norm,
                );
            }
            let mut verdict = Verdict::Allow;
            if scheme.eq_ignore_ascii_case("http") {
                verdict = combine(
                    verdict,
                    ask(
                        "gate.open_cleartext_url",
                        "Opening a cleartext http:// URL requires confirmation.",
                    ),
                );
            }
            if url.contains('?') || url.contains('#') {
                verdict = combine(
                    verdict,
                    ask(
                        "gate.open_url_query_or_fragment",
                        "Opening a URL with a query string or fragment requires confirmation.",
                    ),
                );
            }
            (verdict, url_norm)
        }
    }
}

fn normalize_key_token(raw: &str) -> String {
    raw.chars()
        .filter(|&c| !is_invisible_format_char(c))
        .collect::<String>()
        .trim()
        .to_ascii_lowercase()
}

/// Resolves a key token through the single shared alias table in `helldive-lines`.
/// Returns `(canonical_name, is_modifier)`, falling back to the cleaned raw
/// token when unrecognized so unknown tokens are never silently dropped.
fn canonical_key_token(raw: &str) -> (String, bool) {
    let cleaned = normalize_key_token(raw);
    if cleaned.is_empty() {
        return (cleaned, false);
    }
    match helldive_lines::parse_single_key(&cleaned) {
        Ok(mapped) => (mapped.canonical.to_owned(), mapped.is_modifier),
        Err(_) => (cleaned, false),
    }
}

fn expand_hold_keys(raw: &str) -> Vec<String> {
    let cleaned = normalize_key_token(raw);
    if cleaned.is_empty() {
        return Vec::new();
    }
    if cleaned.len() > 1 && cleaned.contains('+') && cleaned != "numpad+" {
        return cleaned.split('+').map(normalize_key_token).collect();
    }
    vec![cleaned]
}

fn normalize_open_app_base(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|&c| !is_invisible_format_char(c))
        .collect();
    let mut base = exe_basename_lower(&cleaned);
    loop {
        let trimmed = base.trim_end_matches(|c: char| c.is_whitespace() || c == '.');
        if trimmed.len() != base.len() {
            base.truncate(trimmed.len());
            continue;
        }
        if let Some(ext) = OPEN_EXEC_EXTENSIONS
            .iter()
            .find(|&&ext| base.ends_with(ext))
        {
            base.truncate(base.len() - ext.len());
            continue;
        }
        break;
    }
    base
}

fn is_blank_or_invisible(s: &str) -> bool {
    s.chars()
        .all(|c| c.is_whitespace() || is_invisible_format_char(c))
}

fn is_element_empty(el: &ElementContext) -> bool {
    is_blank_or_invisible(&el.title)
        && is_blank_or_invisible(&el.label)
        && is_blank_or_invisible(&el.placeholder)
        && is_blank_or_invisible(&el.help)
        && is_blank_or_invisible(&el.id)
        && is_blank_or_invisible(&el.ancestor)
        && el.dialog.as_deref().is_none_or(is_blank_or_invisible)
        && !el.is_password_field
        && !el.is_card_or_otp_field
        && !el.is_username_field
}

fn matches_hinglish_or_negation(text: &str) -> bool {
    HINGLISH_SEND_RE.is_match(text)
        || HINGLISH_DELETE_RE.is_match(text)
        || HINGLISH_PAY_RE.is_match(text)
        || HINGLISH_CREDENTIAL_RE.is_match(text)
        || HINGLISH_GENERIC_DO_RE.is_match(text)
        || NEGATED_RISK_RE.is_match(text)
}

/// Validates that a caller-supplied fingerprint is a hex digest (optionally
/// prefixed with `<algo>:`), never raw message text.
fn is_valid_content_hash(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let hex_part = match trimmed.split_once(':') {
        Some((algo, digest))
            if !algo.is_empty()
                && algo
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') =>
        {
            digest
        }
        Some(_) => return false,
        None => trimmed,
    };
    hex_part.len() >= 16 && hex_part.bytes().all(|b| b.is_ascii_hexdigit())
}

fn is_send_candidate(
    action: &ActionKind,
    norm_opt: Option<&NormalizedText>,
    element: Option<&ElementContext>,
    is_safe_backout: bool,
    target: TargetKind,
    ctx: &EvalContext,
) -> bool {
    if ctx.is_send_action {
        return true;
    }

    if let Some(el) = element
        && !is_safe_backout
    {
        let el_text = normalize_element_text(el);
        if SEND_TERM_RE.is_match(&el_text) || HINGLISH_SEND_RE.is_match(&el_text) {
            return true;
        }
    }

    if let Some(norm) = norm_opt {
        for view in [&norm.raw_clean, &norm.deobfuscated] {
            if SEND_TERM_RE.is_match(view) || HINGLISH_SEND_RE.is_match(view) {
                return true;
            }
        }
    }

    match action {
        ActionKind::KeyChord {
            keys,
            ax_focus_is_text_input,
            ..
        } if is_key_chord_send_candidate(keys, *ax_focus_is_text_input, target) => true,
        ActionKind::HoldKey {
            key,
            ax_focus_is_text_input,
            ..
        } if is_key_chord_send_candidate(
            &expand_hold_keys(key),
            *ax_focus_is_text_input,
            target,
        ) =>
        {
            true
        }
        _ => false,
    }
}

fn is_key_chord_send_candidate(
    keys: &[String],
    ax_focus_is_text_input: bool,
    target: TargetKind,
) -> bool {
    let parsed: Vec<(String, bool)> = keys.iter().map(|k| canonical_key_token(k)).collect();
    let has = |name: &str| parsed.iter().any(|(k, _)| k == name);
    let has_any = |names: &[&str]| names.iter().any(|n| has(n));
    let has_ctrl = has_any(&["ctrl", "lctrl", "rctrl"]);
    let has_enter = has("enter");
    let is_ctrl_m_or_j = parsed.len() == 2 && has_ctrl && has_any(&["m", "j"]);

    if has_ctrl && has_enter {
        return true;
    }
    target == TargetKind::TextApp
        && ax_focus_is_text_input
        && ((parsed.len() == 1 && has_enter) || is_ctrl_m_or_j)
}

fn check_repeat_send(ctx: &EvalContext, window_ms: Option<u64>) -> Verdict {
    let Some(history) = &ctx.send_history else {
        return ask(
            "gate.send_history_missing",
            "Send history is unknown; confirmation required.",
        );
    };

    let Some(dest_raw) = ctx.current_destination.as_deref() else {
        return ask(
            "gate.send_missing_destination",
            "Send destination is missing; confirmation required.",
        );
    };
    let dest = dest_raw.trim().to_ascii_lowercase();
    if dest.is_empty() {
        return ask(
            "gate.send_missing_destination",
            "Send destination is empty; confirmation required.",
        );
    }

    let Some(hash_raw) = ctx.current_content_hash.as_deref() else {
        return ask(
            "gate.send_missing_fingerprint",
            "Send content hash is missing; confirmation required.",
        );
    };
    if !is_valid_content_hash(hash_raw) {
        return ask(
            "gate.send_missing_fingerprint",
            "Send content hash is invalid (must be a hex digest, never raw text); confirmation required.",
        );
    }
    let hash = hash_raw.trim().to_ascii_lowercase();

    for entry in &history.prior_sends {
        if !is_valid_content_hash(&entry.content_hash) {
            return ask(
                "gate.send_invalid_history_hash",
                "Prior send history contained an invalid content hash; confirmation required.",
            );
        }
        let same_dest = entry.destination.trim().to_ascii_lowercase() == dest;
        let same_hash = entry.content_hash.trim().to_ascii_lowercase() == hash;
        if same_dest && same_hash {
            let in_window = match window_ms {
                None => true,
                Some(w) => ctx
                    .now_ms
                    .is_none_or(|now| now < entry.sent_at_ms || now - entry.sent_at_ms <= w),
            };
            if in_window {
                return ask(
                    "gate.repeat_send_identical",
                    "Identical message to the same destination always asks, even after prior approval.",
                );
            }
        }
    }

    if history.task_send_count >= 1 || !history.prior_sends.is_empty() {
        return ask(
            "gate.repeat_send_in_task",
            "Second or subsequent send in the same task always requires confirmation.",
        );
    }

    Verdict::Allow
}

fn is_fast_path_eligible(input: &GateInput, ctx: &EvalContext) -> bool {
    if input.is_run_box
        || input
            .window_title
            .as_deref()
            .is_some_and(|t| t.trim().eq_ignore_ascii_case("run"))
    {
        return false;
    }

    let Some(fp) = &ctx.fast_path else {
        return false;
    };
    if !fp.is_element_addressed || !fp.ax_only || fp.has_held_modifier_or_button || fp.in_dialog {
        return false;
    }
    if !matches!(
        fp.element_kind,
        Some(ElementKind::TextField | ElementKind::SearchField)
    ) {
        return false;
    }

    let Some(el) = &input.element else {
        return false;
    };
    if el.dialog.is_some()
        || el.is_password_field
        || el.is_card_or_otp_field
        || el.is_username_field
    {
        return false;
    }
    let name = if !el.title.trim().is_empty() {
        el.title.trim()
    } else {
        el.label.trim()
    };
    if !is_cleared_fast_path_name(name) {
        return false;
    }
    for secondary in [&el.label, &el.placeholder, &el.help] {
        let s = secondary.trim();
        if !s.is_empty() && !is_cleared_fast_path_name(s) {
            return false;
        }
    }

    // Target executable must be a known plain-text editor or text app (never
    // unknown, terminal, code.exe, explorer.exe, or missing).
    let exe_opt = match &input.action {
        ActionKind::TypeText { frontmost_exe, .. } => {
            if let (Some(action_exe), Some(fp_exe)) =
                (frontmost_exe.as_deref(), fp.frontmost_exe.as_deref())
                && exe_basename_lower(action_exe) != exe_basename_lower(fp_exe)
            {
                return false;
            }
            frontmost_exe.as_deref().or(fp.frontmost_exe.as_deref())
        }
        ActionKind::Click => fp.frontmost_exe.as_deref(),
        _ => return false,
    };
    let Some(exe) = exe_opt else {
        return false;
    };
    let base = exe_basename_lower(exe);
    let allowed_app = PLAIN_TEXT_EDITORS
        .iter()
        .chain(TEXT_APP_EXES.iter())
        .any(|known| matches_exe_name(&base, known));
    if !allowed_app {
        return false;
    }

    match &input.action {
        ActionKind::Click => fp.is_press_element,
        ActionKind::TypeText {
            text,
            in_drive_mode,
            ax_focus_is_text_input,
            ..
        } => {
            !fp.is_press_element
                && !*in_drive_mode
                && *ax_focus_is_text_input
                && is_cleared_fast_path_text(text)
        }
        _ => false,
    }
}

fn is_cleared_fast_path_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphabetic() || matches!(c, ' ' | '-' | '_' | '\'' | '.'))
}

fn is_cleared_fast_path_text(text: &str) -> bool {
    !text.is_empty()
        && text.chars().all(|c| {
            !is_invisible_format_char(c)
                && (c.is_ascii_alphabetic()
                    || matches!(c, ' ' | ',' | '.' | '\'' | '-' | '_' | '?' | '!'))
        })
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
    if matches_hinglish_or_negation(&combined) {
        return ask(
            "gate.layer4_hinglish_or_negated_element",
            "Target element or enclosing dialog contains a Hinglish or negated risk phrase.",
        );
    }
    match matches_pay_term(&combined) {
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

    let mut matched_primary = false;
    for raw in [&element.title, &element.label] {
        if is_blank_or_invisible(raw) {
            continue;
        }
        let norm = normalize_for_gate(raw).deobfuscated;
        if !SAFE_BACKOUT_LABEL_RE.is_match(norm.trim()) {
            return false;
        }
        matched_primary = true;
    }
    if !matched_primary {
        return false;
    }

    // Do not exempt a button whose own metadata carries risky verbs; `dialog`
    // is intentionally excluded because it describes the enclosing prompt
    // (e.g. "Delete report? This cannot be undone.") that Cancel backs out of.
    let metadata = [
        element.placeholder.as_str(),
        element.help.as_str(),
        element.id.as_str(),
        element.ancestor.as_str(),
    ]
    .join(" ");
    let norm_meta = normalize_for_gate(&metadata).deobfuscated;
    !(DIALOG_DELETE_TERM_RE.is_match(&norm_meta)
        || CREDENTIAL_TERM_RE.is_match(&norm_meta)
        || SEND_TERM_RE.is_match(&norm_meta)
        || matches_hinglish_or_negation(&norm_meta)
        || !matches!(matches_pay_term(&norm_meta), Ok(false)))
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
    // Strip CMD quiet-echo `@` prefix(es) (e.g., `@del x` -> `del`).
    let trimmed = raw
        .trim_matches(|c| matches!(c, '"' | '\'' | '`'))
        .trim_start_matches('@');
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
                | "conhost"
                | "call"
                | "if"
                | "for"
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

fn extract_cmd_inner(args: &[&str]) -> Option<String> {
    let mut i = 0;
    while i < args.len() {
        let tok = args[i];
        if matches!(tok, "/c" | "/k" | "/r") {
            return (i + 1 < args.len()).then(|| args[i + 1..].join(" "));
        }
        // Glued switch form: `cmd /cdel x`, `cmd /krd x`.
        for prefix in ["/c", "/k", "/r"] {
            if let Some(glued) = tok.strip_prefix(prefix)
                && !glued.is_empty()
            {
                let mut inner = Vec::with_capacity(args.len() - i);
                inner.push(glued);
                inner.extend_from_slice(&args[i + 1..]);
                return Some(inner.join(" "));
            }
        }
        if tok.starts_with('/') {
            i += 1;
            continue;
        }
        break;
    }
    None
}

fn extract_powershell_inner(args: &[&str]) -> Option<String> {
    let mut i = 0;
    while i < args.len() {
        let tok = args[i];
        if matches!(tok, "-command" | "-c" | "/command" | "/c") {
            return (i + 1 < args.len()).then(|| args[i + 1..].join(" "));
        }
        // Colon-attached forms: `powershell -c:del x`, `powershell -Command:"Remove-Item x"`.
        for prefix in ["-command:", "-c:", "/command:", "/c:"] {
            if let Some(attached) = tok.strip_prefix(prefix) {
                let mut inner = Vec::with_capacity(args.len() - i);
                if !attached.is_empty() {
                    inner.push(attached);
                }
                inner.extend_from_slice(&args[i + 1..]);
                return (!inner.is_empty()).then(|| inner.join(" "));
            }
        }
        if matches!(
            tok,
            "-executionpolicy"
                | "-ep"
                | "-windowstyle"
                | "-w"
                | "/executionpolicy"
                | "/ep"
                | "/windowstyle"
                | "/w"
        ) {
            i += 2;
            continue;
        }
        if tok.starts_with('-') || tok.starts_with('/') {
            i += 1;
            continue;
        }
        // Positional command without explicit `-Command` (e.g.,
        // `powershell -NoProfile del x`, `powershell "Remove-Item x"`).
        return Some(args[i..].join(" "));
    }
    None
}

fn find_conhost_inner_start(args: &[&str]) -> Option<usize> {
    let mut i = 0;
    while i < args.len() {
        let tok = args[i];
        if tok == "--" {
            return (i + 1 < args.len()).then_some(i + 1);
        }
        if matches!(tok, "--width" | "--height" | "--signal") {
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

fn find_cmd_if_command_start(args: &[&str]) -> Option<usize> {
    let mut i = 0;
    while i < args.len() {
        match args[i] {
            "/i" | "not" => i += 1,
            "exist" | "defined" | "errorlevel" | "cmdextversion" => {
                return (i + 2 < args.len()).then_some(i + 2);
            }
            _ => {
                // Comparison form: `lhs == rhs cmd` or `lhs equ rhs cmd`.
                if i + 2 < args.len()
                    && matches!(
                        args[i + 1],
                        "==" | "equ" | "neq" | "lss" | "leq" | "gtr" | "geq"
                    )
                {
                    return (i + 3 < args.len()).then_some(i + 3);
                }
                // `==` may have been stripped by `=` splitting (`lhs rhs cmd`).
                if i + 1 < args.len() {
                    return Some(i + 1);
                }
                return None;
            }
        }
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
        // Colon-attached forms: `-ArgumentList:-enc AAA=`, `-FilePath:diskpart.exe`.
        if let Some(attached) = tok
            .strip_prefix("-argumentlist:")
            .or_else(|| tok.strip_prefix("-args:"))
        {
            in_argument_list = true;
            if !attached.is_empty() {
                collected.push(attached);
            }
            i += 1;
            continue;
        }
        if let Some(attached) = tok.strip_prefix("-filepath:") {
            if !attached.is_empty() {
                collected.push(attached);
            }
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

fn exe_basename_lower(exe: &str) -> String {
    exe.trim()
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(exe.trim())
        .to_ascii_lowercase()
}

fn matches_exe_name(base_lower: &str, canonical_exe: &str) -> bool {
    base_lower == canonical_exe
        || base_lower == canonical_exe.strip_suffix(".exe").unwrap_or(canonical_exe)
}

fn is_allowlisted_editor(exe: &str, allowlist: &[&str]) -> bool {
    let lower = exe_basename_lower(exe);
    allowlist
        .iter()
        .any(|allowed| matches_exe_name(&lower, allowed))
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
