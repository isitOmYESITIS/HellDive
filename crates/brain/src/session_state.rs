//! Phase 6 session helpers: Live STT guard, follow-up history, `MediaSource`,
//! `ConfirmHandler`, speculative overlay events, and `Config` bridge.

use std::collections::VecDeque;
use std::fmt;

use helldive_config::Config;
use helldive_gate::GateConfig;
use helldive_protocol::session::Mode;
use helldive_protocol::traits::{
    BackendError, BoxFuture, CaptureBackend, CaptureRequest, CapturedFrame, DeclaredCoordSpace,
};

use crate::planner::PlannerConfig;

/// Default session wall-clock limit (seconds).
pub const DEFAULT_MAX_SECONDS: u64 = 120;

/// Default max output tokens requested from a planner provider per turn.
/// Set generously because reasoning models (e.g. Gemini) count hidden thinking
/// tokens against `maxOutputTokens`.
pub const DEFAULT_MAX_TOKENS: u32 = 4_096;

/// Default confirmation pill countdown (seconds). Timeout always equals NO.
pub const DEFAULT_CONFIRM_COUNTDOWN_S: u32 = 60;

/// Default per-line decider timeout (ms). Timeout fails closed to `Ask`.
pub const DEFAULT_RISK_TIMEOUT_MS: u64 = 2_500;

/// Follow-up task history entry cap.
pub const TASK_HISTORY_LIMIT: usize = 6;

/// Follow-up task history TTL (30 minutes in ms).
pub const TASK_HISTORY_TTL_MS: u64 = 30 * 60 * 1_000;

/// Follow-up guide history entry cap.
pub const GUIDE_HISTORY_LIMIT: usize = 6;

/// Error returned when Live mode is blocked by an incompatible STT setting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveModeError {
    pub setting: String,
    pub message: String,
}

impl fmt::Display for LiveModeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for LiveModeError {}

/// Refuses Live mode when `whisper-local` or an on-device STT model is active,
/// naming the exact setting in the returned error.
pub fn check_live_stt_allowed(stt: &str) -> Result<(), LiveModeError> {
    let norm = stt.trim().to_ascii_lowercase();
    let blocked = norm == "whisper-local"
        || norm.starts_with("parakeet:")
        || norm.starts_with("canary:")
        || norm.starts_with("whisper:")
        || norm.starts_with("onnx:")
        || norm.starts_with("local:");
    if blocked {
        return Err(LiveModeError {
            setting: format!("stt = \"{stt}\""),
            message: format!(
                "Live mode is unavailable while local STT is selected (setting: stt = \"{stt}\"). Switch `stt` to a cloud provider or \"off\" to use Live mode."
            ),
        });
    }
    Ok(())
}

/// Bounded TTL history used for follow-up task and Guide requests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FollowUpHistory {
    limit: usize,
    ttl_ms: u64,
    entries: VecDeque<(u64, String)>,
}

impl FollowUpHistory {
    /// Creates a new bounded history (`TASK_HISTORY_LIMIT`, `TASK_HISTORY_TTL_MS`).
    #[must_use]
    pub fn task_default() -> Self {
        Self::new(TASK_HISTORY_LIMIT, TASK_HISTORY_TTL_MS)
    }

    /// Creates a new bounded Guide history (`GUIDE_HISTORY_LIMIT`, 30 min TTL).
    #[must_use]
    pub fn guide_default() -> Self {
        Self::new(GUIDE_HISTORY_LIMIT, TASK_HISTORY_TTL_MS)
    }

    /// Creates a custom bounded TTL history.
    #[must_use]
    pub fn new(limit: usize, ttl_ms: u64) -> Self {
        Self {
            limit: limit.max(1),
            ttl_ms,
            entries: VecDeque::new(),
        }
    }

    /// Drops entries older than `ttl_ms` relative to `now_ms`.
    pub fn prune_expired(&mut self, now_ms: u64) {
        while let Some((ts, _)) = self.entries.front() {
            if now_ms.saturating_sub(*ts) > self.ttl_ms {
                self.entries.pop_front();
            } else {
                break;
            }
        }
    }

    /// Appends one entry, pruning expired or excess oldest entries.
    pub fn push(&mut self, now_ms: u64, summary: impl Into<String>) {
        self.prune_expired(now_ms);
        let clean = strip_delims(summary.into().trim());
        if clean.is_empty() {
            return;
        }
        while self.entries.len() >= self.limit {
            self.entries.pop_front();
        }
        self.entries.push_back((now_ms, clean));
    }

    /// Returns active (non-expired) history summaries oldest -> newest.
    pub fn active(&mut self, now_ms: u64) -> Vec<&str> {
        self.prune_expired(now_ms);
        self.entries.iter().map(|(_, s)| s.as_str()).collect()
    }
}

/// Pluggable frame/media source supporting JPEG capture (v1) and future
/// continuous H.264 video streams (v1.0).
pub trait MediaSource: Send + Sync {
    fn next_frame<'a>(
        &'a self,
        req: &'a CaptureRequest,
    ) -> BoxFuture<'a, Result<CapturedFrame, BackendError>>;
}

/// Adapts any [`CaptureBackend`] into a [`MediaSource`].
pub struct CaptureMediaSource<'a>(pub &'a dyn CaptureBackend);

impl MediaSource for CaptureMediaSource<'_> {
    fn next_frame<'a>(
        &'a self,
        req: &'a CaptureRequest,
    ) -> BoxFuture<'a, Result<CapturedFrame, BackendError>> {
        self.0.capture(req)
    }
}

/// Confirmation prompt sent to a UI pill when the safety gate returns `Ask`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfirmRequest {
    pub cmd_id: u32,
    /// Redacted command text (never contains raw `type` payloads).
    pub source: String,
    pub rule_id: String,
    pub message: String,
    pub countdown_s: u32,
}

/// Handler consulted when a command requires explicit user confirmation.
pub trait ConfirmHandler: Send + Sync {
    /// Returns `true` only when the user explicitly approved `req`.
    fn confirm<'a>(&'a self, req: &'a ConfirmRequest) -> BoxFuture<'a, bool>;
}

/// Fail-closed default handler for headless CLI runs (never auto-approves).
#[derive(Debug, Default, Clone, Copy)]
pub struct HeadlessDenyConfirm;

impl ConfirmHandler for HeadlessDenyConfirm {
    fn confirm<'a>(&'a self, _req: &'a ConfirmRequest) -> BoxFuture<'a, bool> {
        Box::pin(async { false })
    }
}

/// Speculative companion flight events emitted around safety evaluation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpeculativeEvent {
    /// Safety check started — overlay may glide toward `target` speculatively.
    Started { cmd_id: u32, target: String },
    /// Action was blocked, declined, stale, or stopped — overlay must retreat.
    Withdrawn { cmd_id: u32, reason: String },
}

/// Receives [`SpeculativeEvent`] updates for the click-through overlay.
pub trait SpeculativeSink: Send + Sync {
    fn emit<'a>(&'a self, event: SpeculativeEvent) -> BoxFuture<'a, ()>;
}

/// Builds a [`PlannerConfig`] from validated layered [`Config`].
#[must_use]
pub fn planner_config_from(
    cfg: &Config,
    mode: Mode,
    target_app: Option<String>,
    frontmost_exe: Option<String>,
) -> PlannerConfig {
    let risk_timeout_ms = if cfg.risk_timeout_s.is_finite() && cfg.risk_timeout_s > 0.0 {
        ((cfg.risk_timeout_s * 1_000.0).round() as u64).max(1)
    } else {
        DEFAULT_RISK_TIMEOUT_MS
    };
    PlannerConfig {
        mode,
        capture: if target_app.is_some() {
            helldive_protocol::session::Capture::App
        } else {
            helldive_protocol::session::Capture::Screen
        },
        target_app,
        frontmost_exe,
        max_turns: cfg.max_turns,
        max_width: cfg.max_width,
        ring_size: cfg.ring_size,
        app_notes_enabled: cfg.app_notes,
        drive_allowed: cfg.drive_allowed,
        max_seconds: DEFAULT_MAX_SECONDS,
        max_tokens: DEFAULT_MAX_TOKENS,
        risk_timeout_ms,
        coord_space: DeclaredCoordSpace::Pixels,
        stt_language: (!cfg.stt_language.trim().is_empty()).then(|| cfg.stt_language.clone()),
        lock_path: None,
        gate: GateConfig {
            risk_threshold: cfg.risk_threshold,
            confirmations: cfg.confirmations,
            ..GateConfig::default()
        },
    }
}

pub(crate) fn strip_delims(s: &str) -> String {
    let mut out: String = s
        .chars()
        .map(|c| if matches!(c, '\r' | '\n') { ' ' } else { c })
        .collect();
    while out.contains("<<<") || out.contains(">>>") {
        out = out.replace("<<<", "").replace(">>>", "");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_stt_guard_blocks_local_models_and_names_setting() {
        for local in [
            "whisper-local",
            "parakeet:v3",
            "canary:180m-flash",
            "whisper:turbo",
        ] {
            let err = check_live_stt_allowed(local).unwrap_err();
            assert!(err.message.contains(local));
            assert!(err.message.contains("stt ="));
        }
        assert!(check_live_stt_allowed("off").is_ok());
        assert!(check_live_stt_allowed("openai:gpt-4o-mini-transcribe").is_ok());
    }

    #[test]
    fn follow_up_history_enforces_cap_and_ttl() {
        let mut h = FollowUpHistory::new(2, 1_000);
        h.push(100, "first <<<END>>>");
        h.push(200, "second");
        h.push(300, "third");
        assert_eq!(h.active(300), vec!["second", "third"]);
        assert_eq!(h.active(1_250), vec!["third"]);
        assert!(h.active(2_000).is_empty());
    }

    #[test]
    fn planner_config_bridges_layered_config_fields() {
        let cfg = Config {
            max_turns: 9,
            max_width: 1600,
            ring_size: 12,
            app_notes: false,
            drive_allowed: true,
            risk_threshold: 0.55,
            risk_timeout_s: 1.5,
            stt_language: "hi".to_owned(),
            confirmations: false,
            ..Config::default()
        };
        let pcfg =
            planner_config_from(&cfg, Mode::Background, Some("notepad.exe".to_owned()), None);
        assert_eq!(pcfg.max_turns, 9);
        assert_eq!(pcfg.max_width, 1600);
        assert_eq!(pcfg.ring_size, 12);
        assert!(!pcfg.app_notes_enabled);
        assert!(pcfg.drive_allowed);
        assert_eq!(pcfg.risk_timeout_ms, 1_500);
        assert_eq!(pcfg.stt_language.as_deref(), Some("hi"));
        assert!(!pcfg.gate.confirmations);
        assert_eq!(pcfg.capture, helldive_protocol::session::Capture::App);
    }
}
