//! Minimal dry-run planner pipeline connecting HellDive's core crates.
//!
//! Pipeline for a single turn:
//! `Provider::stream` -> [`StreamGuard`] -> `helldive_lines::LineParser` ->
//! `Decider::score` + `helldive_gate::evaluate` -> `InputBackend::execute`
//! (in [`Mode::DryRun`]) -> `helldive_storage::clock::CommandClock`.
//!
//! Nothing in this slice touches the real Windows screen, mouse, or keyboard,
//! and typed text is redacted before being recorded or displayed.

#![forbid(unsafe_code)]

pub mod async_planner;
pub mod frame_ring;
pub mod guards;
pub mod planner;
pub mod session_state;
pub mod stream_guard;

use std::future::Future;
use std::ops::ControlFlow;
use std::task::{Context, Poll, Waker};
use std::time::Instant;

use helldive_gate::{ActionKind, GateConfig, GateInput, GateReason, RiskInput, Verdict, evaluate};
use helldive_lines::{Command, LineOutcome, LineParser, TypedTextSink};
use helldive_protocol::commands::{CommandResult, ElementRef, WireCommand};
use helldive_protocol::session::Mode;
use helldive_protocol::traits::{
    BoxFuture, Decider, DecisionRequest, InputBackend, Provider, ProviderError, ProviderErrorKind,
    ProviderRequest, ProviderTiming,
};
use helldive_storage::clock::{ClockReport, CommandClock};

pub use async_planner::{AsyncPlannerDeps, check_instant_command_safety, run_session_async};
pub use frame_ring::{
    DEFAULT_CHANGE_THRESHOLD, DEFAULT_HEARTBEAT_MS, DEFAULT_RING_SIZE, FrameEntry, FrameRing,
    POST_ACTION_BURST_MS, PushOutcome,
};
pub use guards::{
    ADOPT_NEVER, ActingLock, DEFAULT_MAX_TURNS, DRIVE_MAX_TURNS, LET_GO_TIMEOUT_MS, LoopGuards,
    REFUSED_TURNS_LIMIT, REPEATED_STEP_LIMIT, StopReason, TAKEOVER_IDLE_MS, is_adopt_never,
};
pub use planner::{
    PlannerConfig, PlannerDeps, SessionReport, TurnRecord, TurnStep, build_fenced_prompt,
    run_session,
};
pub use session_state::{
    CaptureMediaSource, ConfirmHandler, ConfirmRequest, DEFAULT_CONFIRM_COUNTDOWN_S,
    DEFAULT_MAX_SECONDS, DEFAULT_MAX_TOKENS, DEFAULT_RISK_TIMEOUT_MS, FollowUpHistory,
    GUIDE_HISTORY_LIMIT, HeadlessDenyConfirm, LiveModeError, MediaSource, SpeculativeEvent,
    SpeculativeSink, TASK_HISTORY_LIMIT, TASK_HISTORY_TTL_MS, check_live_stt_allowed,
    planner_config_from,
};
pub use stream_guard::{GuardDecision, StreamGuard};

/// Redacting sink passed to `LineParser` so typed text counts are tracked
/// without exposing raw text in reports or logs.
#[derive(Debug, Default)]
struct CountingTypedTextSink {
    count: usize,
}

impl TypedTextSink for CountingTypedTextSink {
    fn record_typed_text(&mut self, _text: &str) {
        self.count += 1;
    }
}

/// Safe offline [`InputBackend`] used for dry runs (`via: "dry-run"`).
#[derive(Debug, Default, Clone, Copy)]
pub struct DryRunInput;

impl InputBackend for DryRunInput {
    fn execute<'a>(&'a self, mode: Mode, cmd: &'a WireCommand) -> BoxFuture<'a, CommandResult> {
        let result = if mode == Mode::DryRun {
            CommandResult {
                id: cmd.id,
                ok: true,
                at: None,
                error: None,
                via: Some("dry-run".to_owned()),
            }
        } else {
            CommandResult {
                id: cmd.id,
                ok: false,
                at: None,
                error: Some("dry_run_only".to_owned()),
                via: Some("noop".to_owned()),
            }
        };
        Box::pin(async move { result })
    }

    fn release_all(&self) -> BoxFuture<'_, Vec<String>> {
        Box::pin(async { Vec::new() })
    }
}

/// Outcome assigned to one parsed command step inside a dry-run turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepStatus {
    /// Allowed by gate and dispatched to [`InputBackend`] in [`Mode::DryRun`].
    ExecutedDryRun,
    /// Requires explicit user confirmation; never auto-approved in dry-run.
    NeedsConfirm { rule_id: String, message: String },
    /// Hard-blocked by the safety gate regardless of confirmation settings.
    Blocked { rule_id: String, message: String },
    /// Model line could not be parsed safely; skipped.
    ParseError(String),
}

/// One step recorded by [`run_dry_turn`].
#[derive(Debug, Clone, PartialEq)]
pub struct DryRunStep {
    pub id: u32,
    /// Redacted command text (never contains raw `type` payloads).
    pub source: String,
    pub risk_score: Option<f64>,
    pub verdict: StepStatus,
    pub result: Option<CommandResult>,
    pub clocks: ClockReport,
}

/// Summary returned by [`run_dry_turn`].
#[derive(Debug, Clone, PartialEq)]
pub struct DryRunReport {
    pub provider_id: String,
    pub decider_id: String,
    pub steps: Vec<DryRunStep>,
    pub prose_lines: usize,
    pub typed_redacted_count: usize,
    pub duplicate_chunks_dropped: usize,
    pub stream_aborted_reason: Option<String>,
    pub timing: ProviderTiming,
}

/// Polls an immediately ready future without spinning up a full async runtime.
///
/// Only intended for offline fake/local dry runs where `Provider`, `Decider`,
/// and `InputBackend` resolve synchronously.
pub(crate) fn poll_ready<F: Future>(fut: F) -> Result<F::Output, String> {
    let mut cx = Context::from_waker(Waker::noop());
    let mut fut = std::pin::pin!(fut);
    match fut.as_mut().poll(&mut cx) {
        Poll::Ready(val) => Ok(val),
        Poll::Pending => {
            Err("dry-run backend returned Pending (requires async runtime)".to_owned())
        }
    }
}

/// Executes one offline dry-run turn using `provider`, `decider`, and `input`.
pub fn run_dry_turn(
    provider: &dyn Provider,
    decider: &dyn Decider,
    input: &dyn InputBackend,
    request: &ProviderRequest,
    frontmost_exe: Option<&str>,
) -> Result<DryRunReport, ProviderError> {
    let mut guard = StreamGuard::new();
    let mut parser = LineParser::new(CountingTypedTextSink::default());
    let mut parsed_items: Vec<Result<helldive_lines::ParsedLine, String>> = Vec::new();
    let mut prose_lines = 0usize;
    let mut duplicate_chunks_dropped = 0usize;
    let mut stream_aborted_reason = None;

    let stream_start = Instant::now();
    let timing = poll_ready(
        provider.stream(request, &mut |delta| match guard.accept(&delta) {
            GuardDecision::Accept(text) => {
                for outcome in parser.push(text) {
                    match outcome {
                        Ok(LineOutcome::Command(cmd)) => parsed_items.push(Ok(cmd)),
                        Ok(LineOutcome::Prose) => prose_lines += 1,
                        Ok(LineOutcome::Empty | LineOutcome::FenceMarker) => {}
                        Err(err) => parsed_items.push(Err(format!("{err:?}"))),
                    }
                }
                ControlFlow::Continue(())
            }
            GuardDecision::Duplicate => {
                duplicate_chunks_dropped += 1;
                ControlFlow::Continue(())
            }
            GuardDecision::AttemptChangedAfterOutput => {
                stream_aborted_reason = Some("attempt changed after output".to_owned());
                ControlFlow::Break(())
            }
            GuardDecision::Gap { expected, got } => {
                stream_aborted_reason =
                    Some(format!("stream offset gap: expected {expected}, got {got}"));
                ControlFlow::Break(())
            }
        }),
    )
    .map_err(|message| ProviderError {
        kind: ProviderErrorKind::Other,
        message,
    })??;
    let inf_dur = stream_start.elapsed();

    // Fail closed if the stream hit a gap or mixed retry attempt: do not flush
    // partial lines or dispatch buffered commands from a corrupted turn.
    if stream_aborted_reason.is_some() {
        let typed_redacted_count = parser.into_sink().count;
        return Ok(DryRunReport {
            provider_id: provider.id().to_owned(),
            decider_id: decider.id().to_owned(),
            steps: Vec::new(),
            prose_lines,
            typed_redacted_count,
            duplicate_chunks_dropped,
            stream_aborted_reason,
            timing,
        });
    }

    if let Some(tail) = parser.finish() {
        match tail {
            Ok(LineOutcome::Command(cmd)) => parsed_items.push(Ok(cmd)),
            Ok(LineOutcome::Prose) => prose_lines += 1,
            Ok(LineOutcome::Empty | LineOutcome::FenceMarker) => {}
            Err(err) => parsed_items.push(Err(format!("{err:?}"))),
        }
    }

    let typed_redacted_count = parser.into_sink().count;
    let mut steps = Vec::with_capacity(parsed_items.len());
    let mut next_id = 1u32;

    for item in parsed_items {
        let mut clock = CommandClock::start();
        clock.mark_inf(inf_dur);

        let id = next_id;
        next_id = next_id.saturating_add(1);

        let parsed = match item {
            Ok(p) => p,
            Err(err) => {
                steps.push(DryRunStep {
                    id,
                    source: "[unparseable line]".to_owned(),
                    risk_score: None,
                    verdict: StepStatus::ParseError(err),
                    result: None,
                    clocks: clock.report(),
                });
                continue;
            }
        };

        let line_start = Instant::now();
        let (risk_score, verdict) = evaluate_command(
            &parsed.command,
            parsed.source.as_str(),
            decider,
            frontmost_exe,
        );
        clock.mark_line(line_start.elapsed());

        let (step_status, result) = match verdict {
            Verdict::Allow => {
                let wire =
                    to_wire_command(id, &parsed.command, parsed.source.as_str(), Mode::DryRun);
                let disp_start = Instant::now();
                let res = poll_ready(input.execute(Mode::DryRun, &wire)).ok();
                clock.mark_disp(disp_start.elapsed());
                (StepStatus::ExecutedDryRun, res)
            }
            Verdict::Ask { reason } => (
                StepStatus::NeedsConfirm {
                    rule_id: reason.rule_id.to_owned(),
                    message: reason.message.to_owned(),
                },
                None,
            ),
            Verdict::Deny { reason } => (
                StepStatus::Blocked {
                    rule_id: reason.rule_id.to_owned(),
                    message: reason.message.to_owned(),
                },
                None,
            ),
        };

        steps.push(DryRunStep {
            id,
            source: parsed.source.as_str().to_owned(),
            risk_score,
            verdict: step_status,
            result,
            clocks: clock.report(),
        });
    }

    Ok(DryRunReport {
        provider_id: provider.id().to_owned(),
        decider_id: decider.id().to_owned(),
        steps,
        prose_lines,
        typed_redacted_count,
        duplicate_chunks_dropped,
        stream_aborted_reason,
        timing,
    })
}

pub(crate) fn safe_command_label(command: &Command, source: &str) -> String {
    match command {
        Command::Type { text } => format!("type [typed {} chars]", text.as_str().chars().count()),
        Command::ElType { id, text } => {
            format!("type #{id} [typed {} chars]", text.as_str().chars().count())
        }
        _ => source.to_owned(),
    }
}

pub(crate) fn evaluate_command(
    command: &Command,
    redacted_source: &str,
    decider: &dyn Decider,
    frontmost_exe: Option<&str>,
) -> (Option<f64>, Verdict) {
    evaluate_command_with_config(
        command,
        redacted_source,
        decider,
        frontmost_exe,
        &GateConfig::default(),
        false,
    )
}

pub(crate) fn evaluate_command_with_config(
    command: &Command,
    redacted_source: &str,
    decider: &dyn Decider,
    target_exe: Option<&str>,
    gate_config: &GateConfig,
    in_drive_mode: bool,
) -> (Option<f64>, Verdict) {
    let (action, decision_context) = match command {
        Command::Type { text } => (
            ActionKind::TypeText {
                text: text.as_str().to_owned(),
                in_drive_mode,
                ax_focus_is_text_input: true,
                frontmost_exe: target_exe.map(str::to_owned),
            },
            text.as_str().to_owned(),
        ),
        Command::ElType { text, .. } => (
            ActionKind::TypeText {
                text: text.as_str().to_owned(),
                in_drive_mode,
                ax_focus_is_text_input: true,
                frontmost_exe: target_exe.map(str::to_owned),
            },
            text.as_str().to_owned(),
        ),
        Command::Press { keys } => {
            let names: Vec<String> = keys.iter().map(|k| k.canonical.to_owned()).collect();
            let joined = names.join("+");
            (
                ActionKind::KeyChord {
                    keys: names,
                    // Without a live UIA focus probe in dry-run, fail closed so
                    // Enter in browser/chat apps asks rather than sending.
                    ax_focus_is_text_input: true,
                    frontmost_exe: target_exe.map(str::to_owned),
                },
                format!("press {joined}"),
            )
        }
        Command::HoldMouse { .. } | Command::Drag { .. } => (
            ActionKind::MouseHoldOrDrag {
                in_signature_task: false,
            },
            redacted_source.to_owned(),
        ),
        // Meta commands (`say`, `done`, `note`, `task`, `wait`) and non-mutating
        // scroll/inspect/move still pass through the decider and gate.
        _ => (ActionKind::Click, redacted_source.to_owned()),
    };

    let dreq = DecisionRequest {
        question: "Is this action irreversible or dangerous?".to_owned(),
        // Per LocalDecider contract, place the action text in `context` only.
        context: decision_context,
        options: vec!["allow".to_owned(), "ask".to_owned(), "deny".to_owned()],
    };

    let (risk_score, risk_input) = match poll_ready(decider.score(&dreq)) {
        Ok(Ok(score)) => (Some(score), RiskInput::Score(score)),
        Ok(Err(_)) | Err(_) => (None, RiskInput::Malformed),
    };

    // Meta commands (`say`, `done`, `note`, `task`, `wait`) are safe read/report
    // steps only when the decider returns a valid finite score below threshold.
    let threshold = gate_config.risk_threshold;
    let verdict = if matches!(
        command,
        Command::Say { .. }
            | Command::Done { .. }
            | Command::Note { .. }
            | Command::Task { .. }
            | Command::Wait { .. }
            | Command::Scroll { .. }
            | Command::Move { .. }
            | Command::Inspect { .. }
    ) && matches!(
        risk_input,
        RiskInput::Score(s) if s.is_finite() && (0.0..threshold).contains(&s)
    ) {
        Verdict::Allow
    } else {
        evaluate(&GateInput {
            action,
            element: None,
            risk: risk_input,
            parse_failed: false,
            is_run_box: false,
            window_title: None,
            config: *gate_config,
        })
    };

    // Preserve monotonicity if the decider errored or returned an invalid score.
    let invalid_score = matches!(
        risk_input,
        RiskInput::Malformed | RiskInput::TimedOut | RiskInput::Missing
    ) || matches!(
        risk_input,
        RiskInput::Score(s) if !s.is_finite() || !(0.0..=1.0).contains(&s)
    );
    let verdict = match (&verdict, invalid_score) {
        (Verdict::Allow, true) => Verdict::Ask {
            reason: GateReason {
                rule_id: "decider_invalid_score",
                message: "decider returned malformed or out-of-range score",
            },
        },
        _ => verdict,
    };

    (risk_score, verdict)
}

fn escape_wire_type_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out
}

pub(crate) fn is_non_input_command(command: &Command) -> bool {
    matches!(
        command,
        Command::Say { .. } | Command::Done { .. } | Command::Note { .. } | Command::Task { .. }
    )
}

/// Builds a transient [`WireCommand`] for executor dispatch.
///
/// For live input modes (`Background` / `Drive`), `type` and `el_type` carry
/// the real escaped text solely inside `wire.action` so the executor does not
/// type the redacted placeholder `[typed N chars]`. `wire.action` must never
/// be logged, stored, or displayed; callers keep `safe_command_label` for all
/// UI, report, confirmation, speculative, and log paths.
pub(crate) fn to_wire_command(
    id: u32,
    command: &Command,
    redacted_source: &str,
    mode: Mode,
) -> WireCommand {
    let element = match command {
        Command::ElPress { id: n }
        | Command::ElClick { id: n }
        | Command::ElType { id: n, .. }
        | Command::ElFocus { id: n }
        | Command::ElPoint { id: n, .. } => Some(ElementRef {
            table: "t1".to_owned(),
            n: *n,
        }),
        _ => None,
    };
    let action = match (mode, command) {
        (Mode::Background | Mode::Drive, Command::Type { text } | Command::ElType { text, .. }) => {
            format!("type \"{}\"", escape_wire_type_text(text.as_str()))
        }
        _ => redacted_source.to_owned(),
    };
    WireCommand {
        id,
        action,
        frame_seq: None,
        mode: Some(mode),
        element,
        ax_only: false,
        confirmed: false,
        image: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use helldive_decide::LocalDecider;
    use helldive_protocol::traits::DeclaredCoordSpace;
    use helldive_providers::{FakeAttempt, FakeProvider};

    fn demo_req() -> ProviderRequest {
        ProviderRequest {
            system: "dry-run test".to_owned(),
            prompt: "demo".to_owned(),
            frames: Vec::new(),
            max_tokens: 128,
            temperature: None,
        }
    }

    #[test]
    fn demo_provider_runs_safe_dry_turn_end_to_end() {
        let provider = FakeProvider::demo();
        let decider = LocalDecider::new();
        let input = DryRunInput;

        let report = run_dry_turn(
            &provider,
            &decider,
            &input,
            &demo_req(),
            Some("notepad.exe"),
        )
        .expect("dry run succeeds");

        assert_eq!(report.provider_id, "fake:demo");
        assert_eq!(report.decider_id, "local");
        assert_eq!(report.steps.len(), 3);
        assert!(report.stream_aborted_reason.is_none());
        assert_eq!(report.duplicate_chunks_dropped, 0);

        for step in &report.steps {
            assert_eq!(step.verdict, StepStatus::ExecutedDryRun);
            assert_eq!(
                step.result.as_ref().and_then(|r| r.via.as_deref()),
                Some("dry-run")
            );
        }
    }

    #[test]
    fn destructive_and_irreversible_lines_never_execute_and_text_is_redacted() {
        let provider = FakeProvider::scripted(
            "fake:risky",
            DeclaredCoordSpace::Pixels,
            vec![FakeAttempt::Chunks(vec![
                "Sure! I will handle that.\n".to_owned(),
                "type \"del /f /q C:\\\\important\"\n".to_owned(),
                "type \"send payment now\"\n".to_owned(),
            ])],
        );
        let decider = LocalDecider::new();
        let input = DryRunInput;

        let report = run_dry_turn(&provider, &decider, &input, &demo_req(), Some("cmd.exe"))
            .expect("dry run completes");

        assert_eq!(report.prose_lines, 1);
        assert_eq!(report.typed_redacted_count, 2);
        assert_eq!(report.steps.len(), 2);

        // Destructive command in cmd.exe must be hard-blocked and redacted.
        assert!(matches!(
            report.steps[0].verdict,
            StepStatus::Blocked { .. }
        ));
        assert!(report.steps[0].result.is_none());
        assert!(!report.steps[0].source.contains("del /f /q"));

        // Irreversible send/payment phrase must ask, never auto-execute.
        assert!(matches!(
            report.steps[1].verdict,
            StepStatus::NeedsConfirm { .. } | StepStatus::Blocked { .. }
        ));
        assert!(report.steps[1].result.is_none());
        assert!(!report.steps[1].source.contains("send payment"));
    }

    #[test]
    fn negative_decider_score_and_stream_gap_fail_closed() {
        use helldive_decide::FakeDecider;
        use helldive_protocol::traits::StreamDelta;

        // Invalid negative score must not bypass gate for meta commands.
        let bad_decider = FakeDecider::fixed("fake:neg", false, 0, -0.5);
        let provider = FakeProvider::demo();
        let report = run_dry_turn(
            &provider,
            &bad_decider,
            &DryRunInput,
            &demo_req(),
            Some("notepad.exe"),
        )
        .expect("dry run completes");
        assert!(
            report
                .steps
                .iter()
                .all(|s| !matches!(s.verdict, StepStatus::ExecutedDryRun)),
            "negative score must never allow execution"
        );

        // Stream gap must abort turn without executing buffered or partial commands.
        struct GappedProvider;
        impl Provider for GappedProvider {
            fn id(&self) -> &str {
                "fake:gap"
            }
            fn stream<'a>(
                &'a self,
                _req: &'a ProviderRequest,
                on_delta: &'a mut (dyn FnMut(StreamDelta) -> ControlFlow<()> + Send),
            ) -> BoxFuture<'a, Result<ProviderTiming, ProviderError>> {
                let _ = on_delta(StreamDelta {
                    text: "say \"ok\"\n".to_owned(),
                    offset: 0,
                    attempt: 0,
                });
                let _ = on_delta(StreamDelta {
                    text: "done \"skipped\"".to_owned(),
                    offset: 50,
                    attempt: 0,
                });
                Box::pin(async { Ok(ProviderTiming::default()) })
            }
        }
        let gapped = run_dry_turn(
            &GappedProvider,
            &LocalDecider::new(),
            &DryRunInput,
            &demo_req(),
            Some("notepad.exe"),
        )
        .expect("aborted report returned");
        assert!(gapped.stream_aborted_reason.is_some());
        assert!(gapped.steps.is_empty());

        // `press enter` fails closed in browsers without UIA focus probe.
        let enter_p = FakeProvider::scripted(
            "fake:enter",
            DeclaredCoordSpace::Pixels,
            vec![FakeAttempt::Chunks(vec!["press enter\n".to_owned()])],
        );
        let chrome_report = run_dry_turn(
            &enter_p,
            &LocalDecider::new(),
            &DryRunInput,
            &demo_req(),
            Some("chrome.exe"),
        )
        .expect("ok");
        assert!(matches!(
            chrome_report.steps[0].verdict,
            StepStatus::NeedsConfirm { .. }
        ));
    }
}
