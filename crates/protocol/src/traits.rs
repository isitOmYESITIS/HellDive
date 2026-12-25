//! Shared trait contracts across HellDive crates.
//!
//! Every trait returns [`BoxFuture`] so implementations are dyn-compatible
//! (`Arc<dyn Provider>`, `Box<dyn CaptureBackend>`, etc.) without requiring
//! `async-trait` or a runtime dependency in `helldive-protocol`.

use std::fmt;
use std::future::Future;
use std::ops::ControlFlow;
use std::pin::Pin;

use crate::commands::{CommandResult, WireCommand};
use crate::media::MediaFrame;
use crate::session::{BrainEvent, Capture, Mode};

/// Boxed, `Send` future used across protocol trait seams for dyn compatibility.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Coordinate grid explicitly declared by a model adapter.
///
/// Maps directly onto `helldive-lines`' `CoordinateSpace::Pixels` /
/// `CoordinateSpace::Norm1000` (when `Auto` is selected in parser config).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DeclaredCoordSpace {
    #[default]
    Pixels,
    Norm1000,
}

/// Incremental text chunk emitted by a streaming planner [`Provider`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamDelta {
    /// Newly generated text fragment.
    pub text: String,
    /// Byte offset from the start of the current attempt's output.
    pub offset: usize,
    /// Zero-based retry attempt index for deduplication by `StreamGuard`.
    pub attempt: u32,
}

/// Input payload supplied to a planner [`Provider`].
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderRequest {
    pub system: String,
    pub prompt: String,
    pub frames: Vec<MediaFrame>,
    pub max_tokens: u32,
    pub temperature: Option<f32>,
}

/// Timing and usage metrics reported when a [`Provider`] stream completes.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ProviderTiming {
    pub ttft_ms: Option<f64>,
    pub total_ms: f64,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
}

/// Category of failure returned by a [`Provider`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderErrorKind {
    Auth,
    RateLimit,
    Network,
    Timeout,
    BadResponse,
    EmptyReply,
    Cancelled,
    Other,
}

/// Error returned by a [`Provider`]. `message` must be scrubbed of secrets/keys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderError {
    pub kind: ProviderErrorKind,
    pub message: String,
}

impl fmt::Display for ProviderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.kind, self.message)
    }
}

impl std::error::Error for ProviderError {}

/// Streaming planner model adapter implemented in `crates/providers`.
pub trait Provider: Send + Sync {
    /// Canonical provider/model identifier (e.g. `"openai:<model>"`, `"fake:demo"`).
    fn id(&self) -> &str;

    /// Coordinate space emitted by this model adapter.
    fn coordinate_space(&self) -> DeclaredCoordSpace {
        DeclaredCoordSpace::Pixels
    }

    /// Streams output deltas to `on_delta`.
    ///
    /// Returning [`ControlFlow::Break`] from `on_delta` requests early stop.
    fn stream<'a>(
        &'a self,
        req: &'a ProviderRequest,
        on_delta: &'a mut (dyn FnMut(StreamDelta) -> ControlFlow<()> + Send),
    ) -> BoxFuture<'a, Result<ProviderTiming, ProviderError>>;
}

/// Input payload supplied to a fast [`Decider`] backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecisionRequest {
    pub question: String,
    pub context: String,
    pub options: Vec<String>,
}

/// Category of failure returned by a [`Decider`].
///
/// Callers must fail closed (ask the user or deny) on any [`DecisionError`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecisionErrorKind {
    Malformed,
    Timeout,
    Unavailable,
    Other,
}

/// Error returned by a [`Decider`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecisionError {
    pub kind: DecisionErrorKind,
    pub message: String,
}

impl fmt::Display for DecisionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.kind, self.message)
    }
}

impl std::error::Error for DecisionError {}

/// Fast safety/routing decision backend implemented in `crates/decide`.
pub trait Decider: Send + Sync {
    /// Canonical decider identifier (e.g. `"local"`, `"openai:<model>"`, `"fake"`).
    fn id(&self) -> &str;

    /// Returns a yes/no answer for `req`.
    fn predicate<'a>(
        &'a self,
        req: &'a DecisionRequest,
    ) -> BoxFuture<'a, Result<bool, DecisionError>>;

    /// Returns the selected index into `req.options` (`< req.options.len()`).
    ///
    /// Callers must fail closed if an implementation returns an out-of-range index.
    fn choice<'a>(
        &'a self,
        req: &'a DecisionRequest,
    ) -> BoxFuture<'a, Result<usize, DecisionError>>;

    /// Returns a finite normalized risk/confidence score in `0.0..=1.0`.
    ///
    /// Callers must fail closed on non-finite or out-of-range values.
    fn score<'a>(&'a self, req: &'a DecisionRequest) -> BoxFuture<'a, Result<f64, DecisionError>>;
}

/// Events emitted by a realtime [`LiveBackend`].
#[derive(Debug, Clone, PartialEq)]
pub enum LiveEvent {
    Transcript { text: String, is_final: bool },
    Activity { label: String },
    AudioOut(MediaFrame),
    BargedIn,
    Stopped,
    Error { message: String },
}

/// Error returned by a [`LiveBackend`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveError {
    pub message: String,
}

impl fmt::Display for LiveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for LiveError {}

/// Realtime audio/screen session adapter implemented in `crates/live`.
pub trait LiveBackend: Send + Sync {
    fn id(&self) -> &str;

    fn send_audio(&self, frame: MediaFrame) -> BoxFuture<'_, Result<(), LiveError>>;

    fn send_frame(&self, frame: MediaFrame) -> BoxFuture<'_, Result<(), LiveError>>;

    fn send_text<'a>(
        &'a self,
        text: &'a str,
        frame: Option<MediaFrame>,
    ) -> BoxFuture<'a, Result<(), LiveError>>;

    fn poll_event(&self) -> BoxFuture<'_, Result<Option<LiveEvent>, LiveError>>;

    fn stop(&self) -> BoxFuture<'_, Result<(), LiveError>>;
}

/// Error returned by Windows backend implementations (`crates/win-backend`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackendError {
    pub code: String,
    pub message: String,
}

impl fmt::Display for BackendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for BackendError {}

/// Parameters for grabbing a masked frame from [`CaptureBackend`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureRequest {
    pub capture: Capture,
    pub target_app: Option<String>,
    pub display_id: Option<u32>,
    pub max_width: u32,
}

/// Masked frame and metadata produced by [`CaptureBackend`].
#[derive(Debug, Clone, PartialEq)]
pub struct CapturedFrame {
    pub frame: MediaFrame,
    pub width: u32,
    pub height: u32,
    pub scale: f64,
    pub frames_held: bool,
}

/// Screen/window capture seam implemented in `crates/win-backend`.
pub trait CaptureBackend: Send + Sync {
    fn capture<'a>(
        &'a self,
        req: &'a CaptureRequest,
    ) -> BoxFuture<'a, Result<CapturedFrame, BackendError>>;
}

/// Accessibility element exposed to the planner (never contains password values).
#[derive(Debug, Clone, PartialEq)]
pub struct AxElement {
    pub id: u32,
    pub role: String,
    pub name: String,
    pub value: Option<String>,
    pub bounds: [f64; 4],
    pub enabled: bool,
    pub focused: bool,
    pub layer: Option<String>,
    pub dialog: Option<String>,
    pub ancestor: Option<String>,
    pub help: Option<String>,
}

/// Focused element metadata reported without reading its value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AxFocus {
    pub role: String,
    pub title: String,
    pub context: Option<String>,
    pub after_cmd: Option<u32>,
}

/// Accessibility tree snapshot returned by [`AxBackend`].
#[derive(Debug, Clone, PartialEq)]
pub struct AxSnapshot {
    pub elements: Vec<AxElement>,
    pub focus: Option<AxFocus>,
    pub unchanged: bool,
    pub truncated: bool,
}

/// UI Automation seam implemented in `crates/win-backend`.
pub trait AxBackend: Send + Sync {
    fn snapshot<'a>(
        &'a self,
        target_app: Option<&'a str>,
    ) -> BoxFuture<'a, Result<AxSnapshot, BackendError>>;
}

/// Input execution seam (`dry-run` / `background` / `drive` / `guide`).
pub trait InputBackend: Send + Sync {
    fn execute<'a>(&'a self, mode: Mode, cmd: &'a WireCommand) -> BoxFuture<'a, CommandResult>;

    /// Releases any held keys or mouse buttons and returns descriptions of what was released.
    fn release_all(&self) -> BoxFuture<'_, Vec<String>>;
}

/// Global low-level keyboard/mouse hook event emitted by [`HookBackend`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HookEvent {
    EmergencyStop,
    PttPressed,
    PttReleased,
    UserTakeover { reason: String },
    HookFailed { message: String },
}

/// Global hook monitoring seam implemented in `crates/win-backend`.
pub trait HookBackend: Send + Sync {
    fn poll_event(&self) -> BoxFuture<'_, Result<Option<HookEvent>, BackendError>>;

    fn stop(&self) -> BoxFuture<'_, Result<(), BackendError>>;
}

/// Visual companion states displayed on the click-through overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompanionState {
    Idle,
    Listening,
    Thinking,
    Working,
    Paused,
    Error,
    Done,
}

/// Sink for forwarding companion state and brain events to the desktop overlay.
pub trait OverlaySink: Send + Sync {
    fn set_state(&self, state: CompanionState) -> BoxFuture<'_, ()>;

    fn emit(&self, event: BrainEvent) -> BoxFuture<'_, ()>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::task::{Context, Poll, Waker};

    fn block_on_ready<F: Future>(fut: F) -> F::Output {
        let mut cx = Context::from_waker(Waker::noop());
        let mut fut = std::pin::pin!(fut);
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(v) => v,
            Poll::Pending => panic!("expected immediately ready future"),
        }
    }

    struct StubProvider;

    impl Provider for StubProvider {
        fn id(&self) -> &str {
            "fake:demo"
        }

        fn stream<'a>(
            &'a self,
            _req: &'a ProviderRequest,
            on_delta: &'a mut (dyn FnMut(StreamDelta) -> ControlFlow<()> + Send),
        ) -> BoxFuture<'a, Result<ProviderTiming, ProviderError>> {
            let _ = on_delta(StreamDelta {
                text: "scroll down\n".to_string(),
                offset: 0,
                attempt: 0,
            });
            Box::pin(async { Ok(ProviderTiming::default()) })
        }
    }

    struct StubDecider;

    impl Decider for StubDecider {
        fn id(&self) -> &str {
            "fake"
        }

        fn predicate<'a>(
            &'a self,
            _req: &'a DecisionRequest,
        ) -> BoxFuture<'a, Result<bool, DecisionError>> {
            Box::pin(async { Ok(false) })
        }

        fn choice<'a>(
            &'a self,
            _req: &'a DecisionRequest,
        ) -> BoxFuture<'a, Result<usize, DecisionError>> {
            Box::pin(async { Ok(0) })
        }

        fn score<'a>(
            &'a self,
            _req: &'a DecisionRequest,
        ) -> BoxFuture<'a, Result<f64, DecisionError>> {
            Box::pin(async { Ok(0.0) })
        }
    }

    #[test]
    fn traits_are_dyn_compatible() {
        fn assert_dyn_compat() {
            let _: Option<Arc<dyn Provider>> = None;
            let _: Option<Arc<dyn Decider>> = None;
            let _: Option<Arc<dyn LiveBackend>> = None;
            let _: Option<Arc<dyn CaptureBackend>> = None;
            let _: Option<Arc<dyn AxBackend>> = None;
            let _: Option<Arc<dyn InputBackend>> = None;
            let _: Option<Arc<dyn HookBackend>> = None;
            let _: Option<Arc<dyn OverlaySink>> = None;
        }
        assert_dyn_compat();
    }

    #[test]
    fn stub_provider_and_decider_work_behind_dyn() {
        let provider: Arc<dyn Provider> = Arc::new(StubProvider);
        let decider: Arc<dyn Decider> = Arc::new(StubDecider);

        assert_eq!(provider.id(), "fake:demo");
        assert_eq!(provider.coordinate_space(), DeclaredCoordSpace::Pixels);
        assert_eq!(decider.id(), "fake");

        let req = ProviderRequest {
            system: String::new(),
            prompt: "scroll".to_string(),
            frames: Vec::new(),
            max_tokens: 64,
            temperature: None,
        };
        let mut received = String::new();
        let timing = block_on_ready(provider.stream(&req, &mut |d| {
            received.push_str(&d.text);
            ControlFlow::Continue(())
        }))
        .unwrap();
        assert_eq!(received, "scroll down\n");
        assert_eq!(timing, ProviderTiming::default());

        let dreq = DecisionRequest {
            question: "risky?".to_string(),
            context: String::new(),
            options: vec!["no".to_string(), "yes".to_string()],
        };
        assert_eq!(block_on_ready(decider.predicate(&dreq)), Ok(false));
        assert_eq!(block_on_ready(decider.choice(&dreq)), Ok(0));
        assert_eq!(block_on_ready(decider.score(&dreq)), Ok(0.0));
    }
}
