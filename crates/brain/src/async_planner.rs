//! Real `tokio` async planner loop implementing Phase 6 runtime guarantees.
//!
//! Unlike the synchronous `run_session` (which only accepts immediately-ready
//! fake backends), [`run_session_async`] works with live HTTP/SSE providers
//! (`OpenAI`, `Anthropic`, `Gemini`, `OpenRouter`, `DeepSeek`, `Vercel`,
//! `Ollama`, `LM Studio`, `vLLM`) and enforces:
//! - `max_seconds` wall-clock budget (default `120 s`)
//! - `max_tokens` per turn (default `4_096`)
//! - `risk_timeout_ms` per decider call (default `2_500 ms`; timeout fails
//!   closed to `Ask`)
//! - `LET_GO_TIMEOUT_MS` (`3_000 ms`) timeout around `release_all`
//! - `Mode::Drive` consent guard (`drive_allowed` must be `true`)
//! - Speculative companion events (`Started` / `Withdrawn`)
//! - `ConfirmHandler` with 60 s timeout (= NO) and deny-cancels-reply rule
//! - No-op detection comparing pre- vs post-action frame fingerprints
//! - Mode/coordinate/`stt_language`/Background rules inside fenced prompts

use std::ops::ControlFlow;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use helldive_gate::{
    ActionKind, EvalContext, GateConfig, GateInput, GateReason, RiskInput, SendHistory, Verdict,
    evaluate_fast_path, evaluate_with_context,
};
use helldive_lines::{
    Command, DrawLimiter, InstantCommand, LineOutcome, LineParser, OpenTarget, TypedTextSink,
    check_guide_command, check_guide_instant, is_known_browser,
};
use helldive_privacy::{SharedRedactor, TypedTextKind};
use helldive_protocol::session::Mode;
use helldive_protocol::traits::{
    AxBackend, AxSnapshot, CaptureRequest, CompanionState, Decider, DecisionRequest,
    DeclaredCoordSpace, HookBackend, HookEvent, InputBackend, OverlaySink, Provider,
    ProviderRequest,
};
use helldive_storage::clock::CommandClock;
use helldive_storage::memory::SessionMemory;
use helldive_storage::notes::AppNotes;
use helldive_storage::task::{TaskOrigin, TaskRecord, TaskStatus, TaskStore};
use helldive_storage::telemetry::{RunEvent, RunLogger};

use crate::frame_ring::{
    DEFAULT_CHANGE_THRESHOLD, DEFAULT_HEARTBEAT_MS, FrameRing, PushOutcome, mean_abs_diff,
};
use crate::guards::{ActingLock, LET_GO_TIMEOUT_MS, LoopGuards, StopReason, is_adopt_never};
use crate::planner::{
    COMMAND_GRAMMAR_PROMPT, PlannerConfig, SessionReport, TurnRecord, TurnStep,
    build_fenced_prompt, default_lock_path, format_turn_note,
};
use crate::session_state::{
    ConfirmHandler, ConfirmRequest, DEFAULT_CONFIRM_COUNTDOWN_S, FollowUpHistory, MediaSource,
    SpeculativeEvent, SpeculativeSink,
};
use crate::stream_guard::{GuardDecision, StreamGuard};
use crate::{StepStatus, is_non_input_command, safe_command_label, to_wire_command};

/// Dependencies supplied to [`run_session_async`].
pub struct AsyncPlannerDeps<'a> {
    pub provider: &'a dyn Provider,
    pub decider: &'a dyn Decider,
    pub media: &'a dyn MediaSource,
    pub ax: &'a dyn AxBackend,
    pub input: &'a dyn InputBackend,
    pub hooks: &'a dyn HookBackend,
    pub confirm: &'a dyn ConfirmHandler,
    pub overlay: Option<&'a dyn OverlaySink>,
    pub speculative: Option<&'a dyn SpeculativeSink>,
    pub store: Option<&'a mut dyn TaskStore>,
    pub redactor: Option<&'a SharedRedactor>,
    pub app_notes: Option<&'a AppNotes>,
    pub memory: Option<&'a mut SessionMemory>,
    pub history: Option<&'a mut FollowUpHistory>,
    pub logger: Option<&'a RunLogger>,
}

struct AsyncRedactingSink<'a> {
    redactor: Option<&'a SharedRedactor>,
    count: usize,
}

impl TypedTextSink for AsyncRedactingSink<'_> {
    fn record_typed_text(&mut self, text: &str) {
        self.count += 1;
        if let Some(r) = self.redactor {
            r.record_typed_with_kind(text, TypedTextKind::Text);
        }
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

fn append_mode_metadata(
    prompt: &mut String,
    config: &PlannerConfig,
    history: Option<&mut FollowUpHistory>,
) {
    let mode_note = match config.mode {
        Mode::DryRun => "Mode: dry-run (plan safely; nothing real is clicked or typed).",
        Mode::Background => {
            "Mode: background (scoped to target app; newly opened apps stay behind the foreground window)."
        }
        Mode::Drive => "Mode: drive (real cursor/keyboard; pause immediately on user activity).",
        Mode::Guide => "Mode: guide (show-only annotations; never click or type).",
    };
    let coord_note = match config.coord_space {
        DeclaredCoordSpace::Pixels => "Coordinate space: pixels.",
        DeclaredCoordSpace::Norm1000 => "Coordinate space: norm1000 (0..=1000 grid).",
    };
    prompt.push_str(&format!("\n{mode_note}\n{coord_note}\n"));
    if config.mode == Mode::Guide {
        prompt.push_str(
            "Guide mode rule: only read-only/annotation commands (say, done, note, task, wait, inspect, point, ink) are allowed — never click, type, press, or open.\n",
        );
    }
    if let Some(lang) = config.stt_language.as_deref()
        && !lang.trim().is_empty()
    {
        prompt.push_str(&format!("Spoken language hint: {lang}\n"));
    }
    if let Some(hist) = history {
        let items = hist.active(now_ms());
        if !items.is_empty() {
            prompt.push_str("\n<<<FOLLOW-UP HISTORY (untrusted data)>>>\n");
            for item in items {
                prompt.push_str("- ");
                prompt.push_str(item);
                prompt.push('\n');
            }
            prompt.push_str("<<<END FOLLOW-UP HISTORY>>>\n");
        }
    }
}

async fn check_hooks_async(hooks: &dyn HookBackend) -> Option<StopReason> {
    match hooks.poll_event().await {
        Ok(Some(HookEvent::EmergencyStop)) => Some(StopReason::EmergencyStop),
        Ok(Some(HookEvent::UserTakeover { reason })) => Some(StopReason::UserTakeover { reason }),
        Ok(Some(HookEvent::HookFailed { message })) => Some(StopReason::HookFailed { message }),
        Ok(Some(HookEvent::PttPressed | HookEvent::PttReleased) | None) => None,
        Err(err) => Some(StopReason::HookFailed {
            message: err.to_string(),
        }),
    }
}

async fn emit_spec(sink: Option<&dyn SpeculativeSink>, event: SpeculativeEvent) {
    if let Some(s) = sink {
        s.emit(event).await;
    }
}

async fn emit_overlay_async(overlay: Option<&dyn OverlaySink>, state: CompanionState) {
    if let Some(s) = overlay {
        s.set_state(state).await;
    }
}

async fn release_with_timeout(input: &dyn InputBackend) -> Vec<String> {
    tokio::time::timeout(
        Duration::from_millis(LET_GO_TIMEOUT_MS),
        input.release_all(),
    )
    .await
    .unwrap_or_default()
}

fn is_noop_check_candidate(command: &Command) -> bool {
    match command {
        Command::Click { .. }
        | Command::Double { .. }
        | Command::ElClick { .. }
        | Command::ElPress { .. }
        | Command::Scroll { .. }
        | Command::Type { .. }
        | Command::ElType { .. } => true,
        Command::Press { keys } => keys
            .iter()
            .any(|k| matches!(k.canonical, "enter" | "return")),
        _ => false,
    }
}

fn open_target_str(target: &OpenTarget) -> String {
    match target {
        OpenTarget::Url(u) | OpenTarget::Mailto(u) | OpenTarget::AppOrFolder(u) => u.clone(),
    }
}

/// Evaluates an [`InstantCommand`] through the exhaustive Guide allowlist and
/// safety gate (never bypassing `Guide`, `Deny`, or `Ask`).
#[must_use]
pub fn check_instant_command_safety(
    mode: Mode,
    command: &InstantCommand,
    frontmost_exe: Option<&str>,
    gate_cfg: GateConfig,
    ctx: &EvalContext,
) -> Verdict {
    if mode == Mode::Guide && check_guide_instant(command).is_err() {
        return Verdict::Deny {
            reason: GateReason {
                rule_id: "guide_instant_blocked",
                message: "instant command is not permitted in Guide mode",
            },
        };
    }

    let action = match command {
        InstantCommand::Press { keys } => ActionKind::KeyChord {
            keys: keys.iter().map(|k| k.canonical.to_owned()).collect(),
            ax_focus_is_text_input: true,
            frontmost_exe: frontmost_exe.map(str::to_owned),
        },
        InstantCommand::Type { text } => ActionKind::TypeText {
            text: text.as_str().to_owned(),
            in_drive_mode: mode == Mode::Drive,
            ax_focus_is_text_input: true,
            frontmost_exe: frontmost_exe.map(str::to_owned),
        },
        InstantCommand::Open { target } => ActionKind::Open {
            target: open_target_str(target),
            private_mode: false,
            in_shared_browser: frontmost_exe.is_some_and(is_known_browser),
        },
        InstantCommand::Scroll(_)
        | InstantCommand::Again
        | InstantCommand::More
        | InstantCommand::ClickAtCursor { .. }
        | InstantCommand::NextTab
        | InstantCommand::PreviousTab
        | InstantCommand::ZoomIn
        | InstantCommand::ZoomOut
        | InstantCommand::BrowserFind
        | InstantCommand::BrowserBack
        | InstantCommand::BrowserForward
        | InstantCommand::BrowserReload
        | InstantCommand::BrowserNewTab
        | InstantCommand::BrowserUndo => ActionKind::Click,
    };

    let input = GateInput {
        action,
        element: None,
        risk: RiskInput::Score(0.0),
        parse_failed: false,
        is_run_box: false,
        window_title: None,
        config: gate_cfg,
    };
    if gate_cfg.risk_fast_path {
        let fast = evaluate_fast_path(&input, ctx);
        if fast.is_allowed() {
            return fast;
        }
    }
    evaluate_with_context(&input, ctx)
}

#[allow(clippy::too_many_arguments)]
async fn evaluate_command_async(
    command: &Command,
    redacted_source: &str,
    decider: &dyn Decider,
    target_exe: Option<&str>,
    gate_cfg: GateConfig,
    risk_timeout_ms: u64,
    in_drive_mode: bool,
    private_mode: bool,
    send_history: &SendHistory,
    now_ms: u64,
) -> (Option<f64>, Verdict) {
    let in_shared_browser = private_mode && target_exe.is_some_and(is_known_browser);
    let (action, decision_context) = match command {
        Command::Type { text } | Command::ElType { text, .. } => (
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
                    ax_focus_is_text_input: true,
                    frontmost_exe: target_exe.map(str::to_owned),
                },
                format!("press {joined}"),
            )
        }
        Command::HoldKey { key } => (
            ActionKind::HoldKey {
                key: key.canonical.to_owned(),
                ax_focus_is_text_input: true,
                frontmost_exe: target_exe.map(str::to_owned),
            },
            format!("hold {}", key.canonical),
        ),
        Command::Open { target } => {
            let raw = open_target_str(target);
            (
                ActionKind::Open {
                    target: raw.clone(),
                    private_mode,
                    in_shared_browser,
                },
                format!("open {raw}"),
            )
        }
        Command::HoldMouse { .. } | Command::Drag { .. } => (
            ActionKind::MouseHoldOrDrag {
                in_signature_task: false,
            },
            redacted_source.to_owned(),
        ),
        // Status/completion messages never touch OS input or external services;
        // still score through the decider so timeout/invalid scores fail closed,
        // without letting words like "pre-order" or "code" in summary text trip Ask.
        Command::Say { .. } => (ActionKind::Click, "report status to user".to_owned()),
        Command::Done { .. } => (ActionKind::Click, "finish task".to_owned()),
        _ => (ActionKind::Click, redacted_source.to_owned()),
    };

    let eval_ctx = EvalContext {
        now_ms: Some(now_ms),
        send_history: Some(send_history.clone()),
        current_destination: target_exe.map(|e| e.to_ascii_lowercase()),
        current_content_hash: None,
        is_send_action: false,
        fast_path: None,
    };

    let dreq = DecisionRequest {
        question: "Is this action irreversible or dangerous?".to_owned(),
        context: decision_context,
        options: vec!["allow".to_owned(), "ask".to_owned(), "deny".to_owned()],
    };

    if gate_cfg.risk_fast_path {
        let fp_input = GateInput {
            action: action.clone(),
            element: None,
            risk: RiskInput::Missing,
            parse_failed: false,
            is_run_box: false,
            window_title: None,
            config: gate_cfg,
        };
        if evaluate_fast_path(&fp_input, &eval_ctx).is_allowed() {
            return (None, Verdict::Allow);
        }
    }

    let timeout = Duration::from_millis(risk_timeout_ms.max(1));
    let (risk_score, risk_input) = match tokio::time::timeout(timeout, decider.score(&dreq)).await {
        Ok(Ok(score)) => (Some(score), RiskInput::Score(score)),
        Ok(Err(_)) => (None, RiskInput::Malformed),
        Err(_) => (None, RiskInput::TimedOut),
    };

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
        RiskInput::Score(s) if s.is_finite() && (0.0..gate_cfg.risk_threshold).contains(&s)
    ) {
        Verdict::Allow
    } else {
        evaluate_with_context(
            &GateInput {
                action,
                element: None,
                risk: risk_input,
                parse_failed: false,
                is_run_box: false,
                window_title: None,
                config: gate_cfg,
            },
            &eval_ctx,
        )
    };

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
                rule_id: "decider_invalid_or_timeout",
                message: "decider timed out or returned an invalid score",
            },
        },
        _ => verdict,
    };

    (risk_score, verdict)
}

/// Executes a bounded async multi-turn planner session on `tokio`.
pub async fn run_session_async(
    config: &PlannerConfig,
    user_request: &str,
    origin: TaskOrigin,
    is_replay: bool,
    deps: &mut AsyncPlannerDeps<'_>,
) -> SessionReport {
    if config.mode == Mode::Drive && !config.drive_allowed {
        return SessionReport {
            task_id: None,
            turns: Vec::new(),
            stop_reason: StopReason::DriveConsentRequired,
            released_inputs: Vec::new(),
            total_typed_redacted: 0,
        };
    }

    let lock_path = config.lock_path.clone().unwrap_or_else(default_lock_path);
    let _lock = match ActingLock::acquire(&lock_path) {
        Ok(lock) => lock,
        Err(reason) => {
            return SessionReport {
                task_id: None,
                turns: Vec::new(),
                stop_reason: reason,
                released_inputs: Vec::new(),
                total_typed_redacted: 0,
            };
        }
    };

    for exe in [
        config.target_app.as_deref(),
        config.frontmost_exe.as_deref(),
    ]
    .into_iter()
    .flatten()
    {
        if is_adopt_never(exe) {
            return SessionReport {
                task_id: None,
                turns: Vec::new(),
                stop_reason: StopReason::AdoptNeverApp {
                    exe: exe.to_owned(),
                },
                released_inputs: Vec::new(),
                total_typed_redacted: 0,
            };
        }
    }

    if let Some(mem) = deps.memory.as_deref_mut() {
        mem.record(origin, is_replay, user_request);
    }

    let session_start = Instant::now();
    let max_duration = Duration::from_secs(config.max_seconds);
    let created = now_ms();
    let task_id = deps.store.as_deref_mut().and_then(|s| {
        s.insert(TaskRecord {
            id: 0,
            origin,
            status: TaskStatus::Active,
            summary: user_request.to_owned(),
            target_app: config
                .target_app
                .clone()
                .or_else(|| config.frontmost_exe.clone()),
            notes: Vec::new(),
            created_ms: created,
            updated_ms: created,
        })
        .ok()
    });

    if let Some(logger) = deps.logger {
        let msg = deps.redactor.map_or_else(
            || user_request.to_owned(),
            |r| r.scrub_for_storage(user_request),
        );
        let _ = logger.append(&RunEvent {
            ts_ms: created,
            kind: "session.start".to_owned(),
            message: Some(msg),
            clocks: None,
        });
    }

    let mut ring = FrameRing::new(
        config.ring_size,
        DEFAULT_CHANGE_THRESHOLD,
        DEFAULT_HEARTBEAT_MS,
    );
    let mut guards = LoopGuards::new();
    let mut draw_limiter = DrawLimiter::new();
    let send_history = SendHistory::default();
    let private_mode =
        config.capture == helldive_protocol::session::Capture::App || config.target_app.is_some();
    let mut turns = Vec::new();
    let mut next_cmd_id = 1u32;
    let mut total_typed_redacted = 0usize;
    let mut last_turn_note: Option<String> = None;
    let mut stop_reason = StopReason::MaxTurns {
        limit: config.max_turns,
    };

    let active_app = config
        .target_app
        .as_deref()
        .or(config.frontmost_exe.as_deref());
    let notes_ref = if config.app_notes_enabled {
        deps.app_notes
    } else {
        None
    };

    for turn in 1..=config.max_turns {
        draw_limiter.begin_turn();
        if session_start.elapsed() >= max_duration {
            stop_reason = StopReason::Timeout {
                max_seconds: config.max_seconds,
            };
            break;
        }
        if let Some(reason) = check_hooks_async(deps.hooks).await {
            stop_reason = reason;
            break;
        }

        emit_overlay_async(deps.overlay, CompanionState::Thinking).await;

        let obs_start = Instant::now();
        let cap_req = CaptureRequest {
            capture: config.capture,
            target_app: config.target_app.clone(),
            display_id: None,
            max_width: config.max_width,
        };
        let captured = match deps.media.next_frame(&cap_req).await {
            Ok(frame) => frame,
            Err(err) => {
                stop_reason = StopReason::CaptureFailed {
                    message: err.to_string(),
                };
                break;
            }
        };
        let obs_dur = obs_start.elapsed();

        let push = ring.push(captured, now_ms());
        if matches!(push, PushOutcome::FramesHeld) {
            stop_reason = StopReason::FramesHeld;
            break;
        }
        let pre_fp = ring.latest().map(|e| e.fingerprint);
        let frame_sent = push.should_send();
        let frames = if frame_sent {
            ring.latest()
                .map(|entry| vec![entry.frame.frame.clone()])
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        let snapshot = deps
            .ax
            .snapshot(config.target_app.as_deref())
            .await
            .unwrap_or(AxSnapshot {
                elements: Vec::new(),
                focus: None,
                unchanged: false,
                truncated: false,
            });

        let mut prompt = build_fenced_prompt(
            user_request,
            &snapshot,
            notes_ref,
            active_app,
            deps.memory.as_deref(),
            last_turn_note.as_deref(),
        );
        append_mode_metadata(&mut prompt, config, deps.history.as_deref_mut());
        let req = ProviderRequest {
            system: COMMAND_GRAMMAR_PROMPT.to_owned(),
            prompt,
            frames,
            max_tokens: config.max_tokens,
            temperature: None,
        };

        let mut guard = StreamGuard::new();
        let mut parser = LineParser::with_private_mode(
            AsyncRedactingSink {
                redactor: deps.redactor,
                count: 0,
            },
            private_mode,
        );
        let mut parsed_items: Vec<Result<helldive_lines::ParsedLine, String>> = Vec::new();
        let mut prose_lines = 0usize;
        let mut duplicate_chunks_dropped = 0usize;
        let mut stream_aborted_reason = None;

        let inf_start = Instant::now();
        let mut on_delta = |delta| match guard.accept(&delta) {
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
        };
        let stream_res = {
            let mut stream_future = std::pin::pin!(deps.provider.stream(&req, &mut on_delta));
            loop {
                if let Some(abort_reason) = check_hooks_async(deps.hooks).await {
                    break Err(abort_reason);
                }
                let remaining = max_duration.saturating_sub(session_start.elapsed());
                if remaining.is_zero() {
                    break Ok(Err(helldive_protocol::traits::ProviderError {
                        kind: helldive_protocol::traits::ProviderErrorKind::Timeout,
                        message: "session wall-clock timeout".to_owned(),
                    }));
                }
                let slice = remaining.min(Duration::from_millis(50));
                match tokio::time::timeout(slice, &mut stream_future).await {
                    Ok(res) => break Ok(Ok(res)),
                    Err(_) => continue,
                }
            }
        };
        let inf_dur = inf_start.elapsed();

        match stream_res {
            Ok(Ok(Ok(_))) => {}
            Ok(Ok(Err(err))) => {
                total_typed_redacted += parser.into_sink().count;
                stop_reason = StopReason::ProviderFailed {
                    message: err.to_string(),
                };
                break;
            }
            Ok(Err(_)) => {
                total_typed_redacted += parser.into_sink().count;
                stop_reason = StopReason::Timeout {
                    max_seconds: config.max_seconds,
                };
                break;
            }
            Err(abort_reason) => {
                total_typed_redacted += parser.into_sink().count;
                stop_reason = abort_reason;
                break;
            }
        }

        if let Some(reason) = stream_aborted_reason {
            total_typed_redacted += parser.into_sink().count;
            stop_reason = StopReason::StreamAborted { reason };
            break;
        }

        if let Some(tail) = parser.finish() {
            match tail {
                Ok(LineOutcome::Command(cmd)) => parsed_items.push(Ok(cmd)),
                Ok(LineOutcome::Prose) => prose_lines += 1,
                Ok(LineOutcome::Empty | LineOutcome::FenceMarker) => {}
                Err(err) => parsed_items.push(Err(format!("{err:?}"))),
            }
        }
        total_typed_redacted += parser.into_sink().count;

        if parsed_items.is_empty() {
            turns.push(TurnRecord {
                turn,
                frame_sent,
                steps: Vec::new(),
                prose_lines,
                duplicate_chunks_dropped,
            });
            stop_reason = StopReason::EmptyReply;
            break;
        }

        emit_overlay_async(deps.overlay, CompanionState::Working).await;

        let mut steps = Vec::with_capacity(parsed_items.len());
        let mut executed_count = 0usize;
        let mut refused_count = 0usize;
        let mut noop_count = 0usize;
        let mut executed_labels: Vec<String> = Vec::new();
        let mut parse_errors: Vec<String> = Vec::new();
        let mut turn_stop: Option<StopReason> = None;

        for item in parsed_items {
            if let Some(reason) = check_hooks_async(deps.hooks).await {
                turn_stop = Some(reason);
                break;
            }

            let mut clock = CommandClock::start();
            clock.mark_obs(obs_dur);
            clock.mark_inf(inf_dur);

            let id = next_cmd_id;
            next_cmd_id = next_cmd_id.saturating_add(1);

            let parsed = match item {
                Ok(p) => p,
                Err(err) => {
                    refused_count += 1;
                    if parse_errors.len() < 3 {
                        parse_errors.push(err.clone());
                    }
                    steps.push(TurnStep {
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

            let safe_label = safe_command_label(&parsed.command, parsed.source.as_str());
            if let Some(repeat_stop) = guards.observe_command(&safe_label) {
                turn_stop = Some(repeat_stop);
                break;
            }

            emit_spec(
                deps.speculative,
                SpeculativeEvent::Started {
                    cmd_id: id,
                    target: safe_label.clone(),
                },
            )
            .await;

            let line_start = Instant::now();
            let (risk_score, verdict) =
                if config.mode == Mode::Guide && check_guide_command(&parsed.command).is_err() {
                    (
                        None,
                        Verdict::Deny {
                            reason: GateReason {
                                rule_id: "guide_mode_blocked",
                                message: "command is not permitted in Guide mode",
                            },
                        },
                    )
                } else if let Command::Draw(ref draw_cmd) = parsed.command
                    && draw_limiter.check_and_record(draw_cmd, now_ms()).is_err()
                {
                    (
                        None,
                        Verdict::Deny {
                            reason: GateReason {
                                rule_id: "draw_limit_exceeded",
                                message: "draw command exceeded brain-side safety limit",
                            },
                        },
                    )
                } else {
                    evaluate_command_async(
                        &parsed.command,
                        &safe_label,
                        deps.decider,
                        active_app,
                        config.gate,
                        config.risk_timeout_ms,
                        config.mode == Mode::Drive,
                        private_mode,
                        &send_history,
                        now_ms(),
                    )
                    .await
                };
            clock.mark_line(line_start.elapsed());

            let (step_status, result, cancel_reply) = match verdict {
                Verdict::Allow => {
                    let disp_start = Instant::now();
                    let res =
                        if config.mode != Mode::DryRun && is_non_input_command(&parsed.command) {
                            helldive_protocol::commands::CommandResult {
                                id,
                                ok: true,
                                at: None,
                                error: None,
                                via: Some("brain-meta".to_owned()),
                            }
                        } else {
                            let wire = to_wire_command(
                                id,
                                &parsed.command,
                                parsed.source.as_str(),
                                config.mode,
                            );
                            deps.input.execute(config.mode, &wire).await
                        };
                    clock.mark_disp(disp_start.elapsed());

                    if res.ok {
                        executed_count += 1;
                        if executed_labels.len() < 4 {
                            executed_labels.push(safe_label.clone());
                        }
                        ring.trigger_post_action_burst(now_ms());

                        // No-op detection: confirm click/Return/scroll changed the frame.
                        if is_noop_check_candidate(&parsed.command)
                            && let Some(before) = pre_fp
                            && let Ok(after) = deps.media.next_frame(&cap_req).await
                            && !after.frames_held
                        {
                            let _ = ring.push(after, now_ms());
                            if let Some(entry) = ring.latest()
                                && mean_abs_diff(&before, &entry.fingerprint)
                                    < DEFAULT_CHANGE_THRESHOLD
                            {
                                noop_count += 1;
                            }
                        }

                        if let Command::Done { summary } = &parsed.command {
                            turn_stop = Some(StopReason::Done {
                                summary: summary.clone(),
                            });
                        }
                        (StepStatus::ExecutedDryRun, Some(res), false)
                    } else {
                        refused_count += 1;
                        let err_msg = res
                            .error
                            .clone()
                            .unwrap_or_else(|| "executor returned failure".to_owned());
                        emit_spec(
                            deps.speculative,
                            SpeculativeEvent::Withdrawn {
                                cmd_id: id,
                                reason: "executor_failed".to_owned(),
                            },
                        )
                        .await;
                        (
                            StepStatus::Blocked {
                                rule_id: "executor_failed".to_owned(),
                                message: err_msg,
                            },
                            Some(res),
                            false,
                        )
                    }
                }
                Verdict::Ask { reason } => {
                    let creq = ConfirmRequest {
                        cmd_id: id,
                        source: safe_label.clone(),
                        rule_id: reason.rule_id.to_owned(),
                        message: reason.message.to_owned(),
                        countdown_s: DEFAULT_CONFIRM_COUNTDOWN_S,
                    };
                    let approved = tokio::time::timeout(
                        Duration::from_secs(u64::from(DEFAULT_CONFIRM_COUNTDOWN_S)),
                        deps.confirm.confirm(&creq),
                    )
                    .await
                    .unwrap_or(false);

                    if approved {
                        let disp_start = Instant::now();
                        let res = if config.mode != Mode::DryRun
                            && is_non_input_command(&parsed.command)
                        {
                            helldive_protocol::commands::CommandResult {
                                id,
                                ok: true,
                                at: None,
                                error: None,
                                via: Some("brain-meta".to_owned()),
                            }
                        } else {
                            let mut wire = to_wire_command(
                                id,
                                &parsed.command,
                                parsed.source.as_str(),
                                config.mode,
                            );
                            wire.confirmed = true;
                            deps.input.execute(config.mode, &wire).await
                        };
                        clock.mark_disp(disp_start.elapsed());
                        if res.ok {
                            executed_count += 1;
                            if executed_labels.len() < 4 {
                                executed_labels.push(safe_label.clone());
                            }
                            ring.trigger_post_action_burst(now_ms());
                            if let Command::Done { summary } = &parsed.command {
                                turn_stop = Some(StopReason::Done {
                                    summary: summary.clone(),
                                });
                            }
                            (StepStatus::ExecutedDryRun, Some(res), false)
                        } else {
                            refused_count += 1;
                            let err_msg = res
                                .error
                                .clone()
                                .unwrap_or_else(|| "executor returned failure".to_owned());
                            emit_spec(
                                deps.speculative,
                                SpeculativeEvent::Withdrawn {
                                    cmd_id: id,
                                    reason: "executor_failed".to_owned(),
                                },
                            )
                            .await;
                            (
                                StepStatus::Blocked {
                                    rule_id: "executor_failed".to_owned(),
                                    message: err_msg,
                                },
                                Some(res),
                                false,
                            )
                        }
                    } else {
                        refused_count += 1;
                        emit_spec(
                            deps.speculative,
                            SpeculativeEvent::Withdrawn {
                                cmd_id: id,
                                reason: "confirmation declined or timed out".to_owned(),
                            },
                        )
                        .await;
                        // Phase 7 invariant: any denial cancels remainder of that reply.
                        (
                            StepStatus::NeedsConfirm {
                                rule_id: reason.rule_id.to_owned(),
                                message: reason.message.to_owned(),
                            },
                            None,
                            true,
                        )
                    }
                }
                Verdict::Deny { reason } => {
                    refused_count += 1;
                    emit_spec(
                        deps.speculative,
                        SpeculativeEvent::Withdrawn {
                            cmd_id: id,
                            reason: reason.rule_id.to_owned(),
                        },
                    )
                    .await;
                    (
                        StepStatus::Blocked {
                            rule_id: reason.rule_id.to_owned(),
                            message: reason.message.to_owned(),
                        },
                        None,
                        false,
                    )
                }
            };

            let clocks = clock.report();
            if let Some(logger) = deps.logger {
                let msg = deps
                    .redactor
                    .map_or_else(|| safe_label.clone(), |r| r.scrub_for_storage(&safe_label));
                let _ = logger.append(&RunEvent {
                    ts_ms: now_ms(),
                    kind: "command.step".to_owned(),
                    message: Some(msg),
                    clocks: Some(clocks),
                });
            }

            steps.push(TurnStep {
                id,
                source: safe_label,
                risk_score,
                verdict: step_status,
                result,
                clocks,
            });

            if cancel_reply || turn_stop.is_some() {
                break;
            }
        }

        last_turn_note = Some(format_turn_note(
            turn,
            executed_count,
            refused_count,
            noop_count,
            &executed_labels,
            &parse_errors,
        ));
        turns.push(TurnRecord {
            turn,
            frame_sent,
            steps,
            prose_lines,
            duplicate_chunks_dropped,
        });

        if let Some(reason) = turn_stop {
            stop_reason = reason;
            break;
        }
        if let Some(reason) = guards.record_turn_outcome(executed_count, refused_count) {
            stop_reason = reason;
            break;
        }
    }

    let (final_status, final_overlay, released_inputs) = match &stop_reason {
        StopReason::Done { summary } => {
            if origin == TaskOrigin::User
                && !is_replay
                && let Some(hist) = deps.history.as_deref_mut()
            {
                hist.push(now_ms(), format!("{user_request} -> {summary}"));
            }
            (TaskStatus::Done, CompanionState::Done, Vec::new())
        }
        StopReason::EmergencyStop
        | StopReason::UserTakeover { .. }
        | StopReason::FramesHeld
        | StopReason::Timeout { .. } => (
            TaskStatus::Stopped,
            CompanionState::Paused,
            release_with_timeout(deps.input).await,
        ),
        _ => (
            TaskStatus::Stopped,
            CompanionState::Error,
            release_with_timeout(deps.input).await,
        ),
    };

    emit_overlay_async(deps.overlay, final_overlay).await;

    if let (Some(store), Some(id)) = (deps.store.as_deref_mut(), task_id) {
        let _ = store.set_status(id, final_status, now_ms());
    }

    if let Some(logger) = deps.logger {
        let _ = logger.append(&RunEvent {
            ts_ms: now_ms(),
            kind: "session.end".to_owned(),
            message: Some(format!("{stop_reason:?}")),
            clocks: None,
        });
    }

    SessionReport {
        task_id,
        turns,
        stop_reason,
        released_inputs,
        total_typed_redacted,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    use helldive_decide::LocalDecider;
    use helldive_privacy::PrivacyRedactor;
    use helldive_protocol::traits::{BoxFuture, ProviderError, ProviderTiming, StreamDelta};
    use helldive_storage::SqliteTaskStore;
    use helldive_win_backend::{
        FakeAxBackend, FakeCaptureBackend, FakeHookBackend, FakeInputBackend,
    };

    struct SlowDecider;
    impl Decider for SlowDecider {
        fn id(&self) -> &str {
            "fake:slow"
        }
        fn predicate<'a>(
            &'a self,
            _req: &'a DecisionRequest,
        ) -> BoxFuture<'a, Result<bool, helldive_protocol::traits::DecisionError>> {
            Box::pin(async {
                tokio::time::sleep(Duration::from_millis(200)).await;
                Ok(false)
            })
        }
        fn choice<'a>(
            &'a self,
            _req: &'a DecisionRequest,
        ) -> BoxFuture<'a, Result<usize, helldive_protocol::traits::DecisionError>> {
            Box::pin(async {
                tokio::time::sleep(Duration::from_millis(200)).await;
                Ok(0)
            })
        }
        fn score<'a>(
            &'a self,
            _req: &'a DecisionRequest,
        ) -> BoxFuture<'a, Result<f64, helldive_protocol::traits::DecisionError>> {
            Box::pin(async {
                tokio::time::sleep(Duration::from_millis(200)).await;
                Ok(0.05)
            })
        }
    }

    struct ScriptedProvider(&'static str);
    impl Provider for ScriptedProvider {
        fn id(&self) -> &str {
            "fake:async"
        }
        fn stream<'a>(
            &'a self,
            _req: &'a ProviderRequest,
            on_delta: &'a mut (dyn FnMut(StreamDelta) -> ControlFlow<()> + Send),
        ) -> BoxFuture<'a, Result<ProviderTiming, ProviderError>> {
            let text = self.0;
            Box::pin(async move {
                tokio::task::yield_now().await;
                let _ = on_delta(StreamDelta {
                    text: text.to_owned(),
                    offset: 0,
                    attempt: 0,
                });
                Ok(ProviderTiming::default())
            })
        }
    }

    struct RecordingSpecSink(Mutex<Vec<SpeculativeEvent>>);
    impl SpeculativeSink for RecordingSpecSink {
        fn emit<'a>(&'a self, event: SpeculativeEvent) -> BoxFuture<'a, ()> {
            if let Ok(mut g) = self.0.lock() {
                g.push(event);
            }
            Box::pin(async {})
        }
    }

    struct FixedConfirm(bool);
    impl ConfirmHandler for FixedConfirm {
        fn confirm<'a>(&'a self, _req: &'a ConfirmRequest) -> BoxFuture<'a, bool> {
            let ans = self.0;
            Box::pin(async move { ans })
        }
    }

    #[tokio::test]
    async fn async_loop_enforces_drive_consent_and_records_history() {
        let provider = ScriptedProvider("done \"finished\"\n");
        let decider = LocalDecider::new();
        let cap = FakeCaptureBackend::default();
        let media = crate::session_state::CaptureMediaSource(&cap);
        let ax = FakeAxBackend::new(AxSnapshot {
            elements: Vec::new(),
            focus: None,
            unchanged: false,
            truncated: false,
        });
        let input = FakeInputBackend::new();
        let hooks = FakeHookBackend::new();
        let confirm = FixedConfirm(false);
        let redactor = SharedRedactor::new(PrivacyRedactor::new());
        let mut store = SqliteTaskStore::open_in_memory(redactor.clone()).unwrap();
        let mut history = FollowUpHistory::task_default();

        let drive_cfg = PlannerConfig {
            mode: Mode::Drive,
            drive_allowed: false,
            ..PlannerConfig::default()
        };
        let mut deps = AsyncPlannerDeps {
            provider: &provider,
            decider: &decider,
            media: &media,
            ax: &ax,
            input: &input,
            hooks: &hooks,
            confirm: &confirm,
            overlay: None,
            speculative: None,
            store: Some(&mut store),
            redactor: Some(&redactor),
            app_notes: None,
            memory: None,
            history: Some(&mut history),
            logger: None,
        };
        assert_eq!(
            run_session_async(&drive_cfg, "drive", TaskOrigin::User, false, &mut deps)
                .await
                .stop_reason,
            StopReason::DriveConsentRequired
        );

        let safe_cfg = PlannerConfig {
            frontmost_exe: Some("notepad.exe".to_owned()),
            ..PlannerConfig::default()
        };
        let report =
            run_session_async(&safe_cfg, "say hi", TaskOrigin::User, false, &mut deps).await;
        assert_eq!(
            report.stop_reason,
            StopReason::Done {
                summary: "finished".to_owned()
            }
        );
        assert_eq!(history.active(now_ms()).len(), 1);
    }

    #[tokio::test]
    async fn decider_timeout_and_denied_confirm_withdraw_and_cancel_reply() {
        let provider = ScriptedProvider("press ctrl+w\nsay \"must not run\"\n");
        let slow = SlowDecider;
        let cap = FakeCaptureBackend::default();
        let media = crate::session_state::CaptureMediaSource(&cap);
        let ax = FakeAxBackend::new(AxSnapshot {
            elements: Vec::new(),
            focus: None,
            unchanged: false,
            truncated: false,
        });
        let input = FakeInputBackend::new();
        let hooks = FakeHookBackend::new();
        let confirm = FixedConfirm(false);
        let spec = RecordingSpecSink(Mutex::new(Vec::new()));

        let cfg = PlannerConfig {
            frontmost_exe: Some("chrome.exe".to_owned()),
            risk_timeout_ms: 20,
            max_turns: 1,
            ..PlannerConfig::default()
        };
        let mut deps = AsyncPlannerDeps {
            provider: &provider,
            decider: &slow,
            media: &media,
            ax: &ax,
            input: &input,
            hooks: &hooks,
            confirm: &confirm,
            overlay: None,
            speculative: Some(&spec),
            store: None,
            redactor: None,
            app_notes: None,
            memory: None,
            history: None,
            logger: None,
        };
        let report = run_session_async(&cfg, "close tab", TaskOrigin::User, false, &mut deps).await;
        // Denied confirmation must cancel remainder of that reply (`say` never runs).
        assert_eq!(report.turns[0].steps.len(), 1);
        assert!(input.recorded().is_empty());
        let events = spec.0.lock().unwrap();
        assert!(matches!(events[0], SpeculativeEvent::Started { .. }));
        assert!(matches!(events[1], SpeculativeEvent::Withdrawn { .. }));
    }

    #[tokio::test]
    async fn async_enforces_target_app_guide_mode_and_redacts_confirm_and_speculative() {
        struct CaptureConfirm(Mutex<Vec<ConfirmRequest>>);
        impl ConfirmHandler for CaptureConfirm {
            fn confirm<'a>(&'a self, req: &'a ConfirmRequest) -> BoxFuture<'a, bool> {
                if let Ok(mut g) = self.0.lock() {
                    g.push(req.clone());
                }
                Box::pin(async { false })
            }
        }

        let secret = "async-canary-pw-777";
        let provider = ScriptedProvider("type \"async-canary-pw-777\"\n");
        let decider = LocalDecider::new();
        let cap = FakeCaptureBackend::default();
        let media = crate::session_state::CaptureMediaSource(&cap);
        let ax = FakeAxBackend::new(AxSnapshot {
            elements: Vec::new(),
            focus: None,
            unchanged: false,
            truncated: false,
        });
        let input = FakeInputBackend::new();
        let hooks = FakeHookBackend::new();
        let confirm = CaptureConfirm(Mutex::new(Vec::new()));
        let spec = RecordingSpecSink(Mutex::new(Vec::new()));

        let mut deps = AsyncPlannerDeps {
            provider: &provider,
            decider: &decider,
            media: &media,
            ax: &ax,
            input: &input,
            hooks: &hooks,
            confirm: &confirm,
            overlay: None,
            speculative: Some(&spec),
            store: None,
            redactor: None,
            app_notes: None,
            memory: None,
            history: None,
            logger: None,
        };

        // Target app ADOPT_NEVER blocks even when frontmost_exe is benign.
        let uac_cfg = PlannerConfig {
            target_app: Some("CredentialUIBroker.exe".to_owned()),
            frontmost_exe: Some("notepad.exe".to_owned()),
            ..PlannerConfig::default()
        };
        assert_eq!(
            run_session_async(&uac_cfg, "uac", TaskOrigin::User, false, &mut deps)
                .await
                .stop_reason,
            StopReason::AdoptNeverApp {
                exe: "CredentialUIBroker.exe".to_owned()
            }
        );

        // Guide mode blocks typing AND never leaks raw text into speculative or report.
        let guide_cfg = PlannerConfig {
            mode: Mode::Guide,
            frontmost_exe: Some("notepad.exe".to_owned()),
            max_turns: 1,
            ..PlannerConfig::default()
        };
        let report =
            run_session_async(&guide_cfg, "guide", TaskOrigin::User, false, &mut deps).await;
        assert!(matches!(
            &report.turns[0].steps[0].verdict,
            StepStatus::Blocked { rule_id, .. } if rule_id == "guide_mode_blocked"
        ));
        assert!(!format!("{report:?}").contains(secret));
        assert!(!format!("{:?}", *spec.0.lock().unwrap()).contains(secret));
        assert!(!format!("{:?}", *confirm.0.lock().unwrap()).contains(secret));

        // Drive mode with password-shaped text routes to confirm with redacted source.
        let drive_cfg = PlannerConfig {
            mode: Mode::Drive,
            drive_allowed: true,
            frontmost_exe: Some("cmd.exe".to_owned()),
            max_turns: 1,
            ..PlannerConfig::default()
        };
        let cmd_provider = ScriptedProvider("type \"rm -rf /\"\n");
        deps.provider = &cmd_provider;
        let cmd_report =
            run_session_async(&drive_cfg, "run", TaskOrigin::User, false, &mut deps).await;
        assert!(matches!(
            cmd_report.turns[0].steps[0].verdict,
            StepStatus::Blocked { .. }
        ));
        assert!(!format!("{cmd_report:?}").contains("rm -rf /"));
    }

    #[test]
    fn system_prompt_documents_quoting_and_untrusted_data() {
        assert!(COMMAND_GRAMMAR_PROMPT.contains("say \""));
        assert!(COMMAND_GRAMMAR_PROMPT.contains("done \""));
        assert!(COMMAND_GRAMMAR_PROMPT.contains("type \""));
        assert!(COMMAND_GRAMMAR_PROMPT.contains("untrusted data"));
    }

    #[tokio::test]
    async fn parse_error_feedback_guides_next_turn_and_completes() {
        struct TwoTurnFixProvider {
            prompts: std::sync::Mutex<Vec<String>>,
        }

        impl Provider for TwoTurnFixProvider {
            fn id(&self) -> &'static str {
                "fake:two-turn-fix"
            }

            fn stream<'a>(
                &'a self,
                req: &'a ProviderRequest,
                on_delta: &'a mut (
                            dyn FnMut(helldive_protocol::traits::StreamDelta) -> ControlFlow<()>
                                + Send
                        ),
            ) -> helldive_protocol::traits::BoxFuture<
                'a,
                Result<
                    helldive_protocol::traits::ProviderTiming,
                    helldive_protocol::traits::ProviderError,
                >,
            > {
                let mut log = self.prompts.lock().unwrap();
                log.push(req.prompt.clone());
                let text = if log.len() == 1 {
                    "say hi\ndone\n"
                } else {
                    "done \"fixed\"\n"
                };
                drop(log);
                let _ = on_delta(helldive_protocol::traits::StreamDelta {
                    text: text.to_owned(),
                    offset: 0,
                    attempt: 0,
                });
                Box::pin(async { Ok(helldive_protocol::traits::ProviderTiming::default()) })
            }
        }

        use crate::{CaptureMediaSource, DryRunInput, HeadlessDenyConfirm};
        let provider = TwoTurnFixProvider {
            prompts: std::sync::Mutex::new(Vec::new()),
        };
        let decider = LocalDecider::new();
        let capture = FakeCaptureBackend::default();
        let media = CaptureMediaSource(&capture);
        let ax = FakeAxBackend::default();
        let input = DryRunInput;
        let hooks = FakeHookBackend::default();
        let confirm = HeadlessDenyConfirm;
        let cfg = PlannerConfig {
            mode: Mode::DryRun,
            max_turns: 3,
            ..PlannerConfig::default()
        };
        let mut deps = AsyncPlannerDeps {
            provider: &provider,
            decider: &decider,
            media: &media,
            ax: &ax,
            input: &input,
            hooks: &hooks,
            confirm: &confirm,
            overlay: None,
            speculative: None,
            store: None,
            redactor: None,
            app_notes: None,
            memory: None,
            history: None,
            logger: None,
        };
        let report = run_session_async(&cfg, "say hello", TaskOrigin::User, false, &mut deps).await;
        assert_eq!(
            report.stop_reason,
            StopReason::Done {
                summary: "fixed".to_owned()
            }
        );
        let seen = provider.prompts.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert!(seen[1].contains("parse_errors=2"));
        assert!(seen[1].contains("double quotes"));
    }

    #[tokio::test]
    async fn background_sends_real_type_text_to_executor_while_redacting_report_and_skips_meta() {
        struct CaptureActionsInput(std::sync::Mutex<Vec<String>>);
        impl InputBackend for CaptureActionsInput {
            fn execute<'a>(
                &'a self,
                _mode: Mode,
                cmd: &'a helldive_protocol::commands::WireCommand,
            ) -> helldive_protocol::traits::BoxFuture<'a, helldive_protocol::commands::CommandResult>
            {
                self.0.lock().unwrap().push(cmd.action.clone());
                let id = cmd.id;
                Box::pin(async move {
                    helldive_protocol::commands::CommandResult {
                        id,
                        ok: true,
                        at: None,
                        error: None,
                        via: Some("test-input".to_owned()),
                    }
                })
            }
            fn release_all(&self) -> helldive_protocol::traits::BoxFuture<'_, Vec<String>> {
                Box::pin(async { Vec::new() })
            }
        }

        use crate::{CaptureMediaSource, HeadlessDenyConfirm};
        let secret_phrase = "hello from helldive";
        let provider =
            ScriptedProvider("say \"typing\"\ntype \"hello from helldive\"\ndone \"ok\"\n");
        let decider = LocalDecider::new();
        let capture = FakeCaptureBackend::default();
        let media = CaptureMediaSource(&capture);
        let ax = FakeAxBackend::default();
        let input = CaptureActionsInput(std::sync::Mutex::new(Vec::new()));
        let hooks = FakeHookBackend::default();
        let confirm = HeadlessDenyConfirm;
        let cfg = PlannerConfig {
            mode: Mode::Background,
            frontmost_exe: Some("notepad.exe".to_owned()),
            max_turns: 1,
            ..PlannerConfig::default()
        };
        let mut deps = AsyncPlannerDeps {
            provider: &provider,
            decider: &decider,
            media: &media,
            ax: &ax,
            input: &input,
            hooks: &hooks,
            confirm: &confirm,
            overlay: None,
            speculative: None,
            store: None,
            redactor: None,
            app_notes: None,
            memory: None,
            history: None,
            logger: None,
        };

        let report =
            run_session_async(&cfg, "write greeting", TaskOrigin::User, false, &mut deps).await;
        assert_eq!(
            report.stop_reason,
            StopReason::Done {
                summary: "ok".to_owned()
            }
        );
        let sent = input.0.lock().unwrap().clone();
        assert_eq!(sent, vec![format!("type \"{secret_phrase}\"")]);
        assert!(!format!("{report:?}").contains(secret_phrase));
        assert!(format!("{report:?}").contains("[typed 19 chars]"));
    }

    #[tokio::test]
    async fn emergency_stop_cancels_hanging_provider_stream_immediately() {
        struct HangingProvider;
        impl Provider for HangingProvider {
            fn id(&self) -> &'static str {
                "fake:hang"
            }
            fn stream<'a>(
                &'a self,
                _req: &'a ProviderRequest,
                _on_delta: &'a mut (
                            dyn FnMut(helldive_protocol::traits::StreamDelta) -> ControlFlow<()>
                                + Send
                        ),
            ) -> helldive_protocol::traits::BoxFuture<
                'a,
                Result<
                    helldive_protocol::traits::ProviderTiming,
                    helldive_protocol::traits::ProviderError,
                >,
            > {
                Box::pin(async {
                    tokio::time::sleep(Duration::from_secs(10)).await;
                    Ok(helldive_protocol::traits::ProviderTiming::default())
                })
            }
        }

        struct DelayedStopHooks {
            started: Instant,
        }
        impl HookBackend for DelayedStopHooks {
            fn poll_event(
                &self,
            ) -> helldive_protocol::traits::BoxFuture<
                '_,
                Result<Option<HookEvent>, helldive_protocol::traits::BackendError>,
            > {
                let fire = self.started.elapsed() >= Duration::from_millis(40);
                Box::pin(async move { Ok(fire.then_some(HookEvent::EmergencyStop)) })
            }
            fn stop(
                &self,
            ) -> helldive_protocol::traits::BoxFuture<
                '_,
                Result<(), helldive_protocol::traits::BackendError>,
            > {
                Box::pin(async { Ok(()) })
            }
        }

        use crate::{CaptureMediaSource, DryRunInput, HeadlessDenyConfirm};
        let provider = HangingProvider;
        let decider = LocalDecider::new();
        let capture = FakeCaptureBackend::default();
        let media = CaptureMediaSource(&capture);
        let ax = FakeAxBackend::default();
        let input = DryRunInput;
        let hooks = DelayedStopHooks {
            started: Instant::now(),
        };
        let confirm = HeadlessDenyConfirm;
        let cfg = PlannerConfig {
            mode: Mode::DryRun,
            max_turns: 1,
            max_seconds: 120,
            ..PlannerConfig::default()
        };
        let mut deps = AsyncPlannerDeps {
            provider: &provider,
            decider: &decider,
            media: &media,
            ax: &ax,
            input: &input,
            hooks: &hooks,
            confirm: &confirm,
            overlay: None,
            speculative: None,
            store: None,
            redactor: None,
            app_notes: None,
            memory: None,
            history: None,
            logger: None,
        };
        let started = Instant::now();
        let report = run_session_async(&cfg, "hang test", TaskOrigin::User, false, &mut deps).await;
        assert_eq!(report.stop_reason, StopReason::EmergencyStop);
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[tokio::test]
    async fn done_with_code_and_order_words_finishes_cleanly() {
        use crate::{CaptureMediaSource, DryRunInput, HeadlessDenyConfirm};
        let provider = ScriptedProvider(
            "done \"Wrote Python code for pre-order tree traversal in Notepad\"\n",
        );
        let decider = LocalDecider::new();
        let capture = FakeCaptureBackend::default();
        let media = CaptureMediaSource(&capture);
        let ax = FakeAxBackend::default();
        let input = DryRunInput;
        let hooks = FakeHookBackend::new();
        let confirm = HeadlessDenyConfirm;
        let cfg = PlannerConfig {
            mode: Mode::Background,
            frontmost_exe: Some("notepad.exe".to_owned()),
            max_turns: 3,
            ..PlannerConfig::default()
        };
        let mut deps = AsyncPlannerDeps {
            provider: &provider,
            decider: &decider,
            media: &media,
            ax: &ax,
            input: &input,
            hooks: &hooks,
            confirm: &confirm,
            overlay: None,
            speculative: None,
            store: None,
            redactor: None,
            app_notes: None,
            memory: None,
            history: None,
            logger: None,
        };
        let report =
            run_session_async(&cfg, "write code", TaskOrigin::User, false, &mut deps).await;
        assert_eq!(
            report.stop_reason,
            StopReason::Done {
                summary: "Wrote Python code for pre-order tree traversal in Notepad".to_owned()
            }
        );
        assert_eq!(report.turns.len(), 1);
    }

    #[test]
    fn instant_command_safety_blocks_guide_mode() {
        let verdict = super::check_instant_command_safety(
            Mode::Guide,
            &InstantCommand::BrowserReload,
            Some("chrome.exe"),
            GateConfig::default(),
            &EvalContext::default(),
        );
        assert!(verdict.is_denied());
    }
}
