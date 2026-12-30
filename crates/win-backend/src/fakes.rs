//! Offline fake implementations of `helldive-protocol` Windows backend traits.
//!
//! Lets P1 (`brain`, `cli`, `server`), P3 (`gate`, `privacy`), and P4
//! (`apps/desktop`) run deterministic unit/integration tests without real
//! screen capture, UI Automation, mouse/keyboard input, or global hooks.

use std::collections::VecDeque;
use std::sync::Mutex;

use helldive_protocol::commands::{CommandResult, WireCommand};
use helldive_protocol::media::{MediaFrame, MediaHeader, MediaKind};
use helldive_protocol::session::Mode;
use helldive_protocol::traits::{
    AxBackend, AxSnapshot, BackendError, BoxFuture, CaptureBackend, CaptureRequest, CapturedFrame,
    HookBackend, HookEvent, InputBackend,
};

/// Fake screen/window capture backend returning a configured synthetic frame.
#[derive(Debug)]
pub struct FakeCaptureBackend {
    state: Mutex<FakeCaptureState>,
}

#[derive(Debug)]
struct FakeCaptureState {
    next_frame: Option<CapturedFrame>,
    next_error: Option<BackendError>,
    requests: Vec<CaptureRequest>,
}

impl Default for FakeCaptureBackend {
    fn default() -> Self {
        let header = MediaHeader::new(MediaKind::ScreenFrame, 0.0, 1).expect("valid header");
        let frame = MediaFrame::new(header, vec![0xFF, 0xD8, 0xFF, 0xD9]);
        Self::new(CapturedFrame {
            frame,
            width: 1280,
            height: 720,
            scale: 1.0,
            frames_held: false,
        })
    }
}

impl FakeCaptureBackend {
    #[must_use]
    pub fn new(frame: CapturedFrame) -> Self {
        Self {
            state: Mutex::new(FakeCaptureState {
                next_frame: Some(frame),
                next_error: None,
                requests: Vec::new(),
            }),
        }
    }

    pub fn set_frame(&self, frame: CapturedFrame) {
        if let Ok(mut guard) = self.state.lock() {
            guard.next_frame = Some(frame);
            guard.next_error = None;
        }
    }

    pub fn set_error(&self, err: BackendError) {
        if let Ok(mut guard) = self.state.lock() {
            guard.next_error = Some(err);
        }
    }

    #[must_use]
    pub fn requests(&self) -> Vec<CaptureRequest> {
        self.state
            .lock()
            .map(|g| g.requests.clone())
            .unwrap_or_default()
    }
}

impl CaptureBackend for FakeCaptureBackend {
    fn capture<'a>(
        &'a self,
        req: &'a CaptureRequest,
    ) -> BoxFuture<'a, Result<CapturedFrame, BackendError>> {
        let result = (|| {
            let mut guard = self.state.lock().map_err(|_| BackendError {
                code: "lock_poisoned".to_owned(),
                message: "fake capture state lock poisoned".to_owned(),
            })?;
            guard.requests.push(req.clone());
            if let Some(err) = guard.next_error.take() {
                return Err(err);
            }
            guard.next_frame.clone().ok_or_else(|| BackendError {
                code: "no_frame".to_owned(),
                message: "no synthetic frame configured".to_owned(),
            })
        })();
        Box::pin(async move { result })
    }
}

/// Fake UI Automation backend returning a configured [`AxSnapshot`].
#[derive(Debug)]
pub struct FakeAxBackend {
    state: Mutex<FakeAxState>,
}

#[derive(Debug)]
struct FakeAxState {
    snapshot: AxSnapshot,
    next_error: Option<BackendError>,
    targets: Vec<Option<String>>,
}

impl Default for FakeAxBackend {
    fn default() -> Self {
        Self::new(AxSnapshot {
            elements: Vec::new(),
            focus: None,
            unchanged: false,
            truncated: false,
        })
    }
}

impl FakeAxBackend {
    #[must_use]
    pub fn new(snapshot: AxSnapshot) -> Self {
        Self {
            state: Mutex::new(FakeAxState {
                snapshot,
                next_error: None,
                targets: Vec::new(),
            }),
        }
    }

    pub fn set_snapshot(&self, snapshot: AxSnapshot) {
        if let Ok(mut guard) = self.state.lock() {
            guard.snapshot = snapshot;
            guard.next_error = None;
        }
    }

    pub fn set_error(&self, err: BackendError) {
        if let Ok(mut guard) = self.state.lock() {
            guard.next_error = Some(err);
        }
    }

    #[must_use]
    pub fn targets(&self) -> Vec<Option<String>> {
        self.state
            .lock()
            .map(|g| g.targets.clone())
            .unwrap_or_default()
    }
}

impl AxBackend for FakeAxBackend {
    fn snapshot<'a>(
        &'a self,
        target_app: Option<&'a str>,
    ) -> BoxFuture<'a, Result<AxSnapshot, BackendError>> {
        let result = (|| {
            let mut guard = self.state.lock().map_err(|_| BackendError {
                code: "lock_poisoned".to_owned(),
                message: "fake ax state lock poisoned".to_owned(),
            })?;
            guard.targets.push(target_app.map(ToOwned::to_owned));
            if let Some(err) = guard.next_error.take() {
                return Err(err);
            }
            Ok(guard.snapshot.clone())
        })();
        Box::pin(async move { result })
    }
}

/// Non-secret summary recorded by [`FakeInputBackend`] (typed text is never kept).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedInput {
    pub id: u32,
    pub mode: Mode,
    pub verb: String,
    pub executed: bool,
}

/// Fake input executor enforcing Dry-run/Guide read-only behavior and tracking
/// held keys/buttons for `release_all`.
#[derive(Debug, Default)]
pub struct FakeInputBackend {
    state: Mutex<FakeInputState>,
}

#[derive(Debug, Default)]
struct FakeInputState {
    recorded: Vec<RecordedInput>,
    held: Vec<String>,
}

impl FakeInputBackend {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_held(&self, item: impl Into<String>) {
        if let Ok(mut guard) = self.state.lock() {
            guard.held.push(item.into());
        }
    }

    #[must_use]
    pub fn recorded(&self) -> Vec<RecordedInput> {
        self.state
            .lock()
            .map(|g| g.recorded.clone())
            .unwrap_or_default()
    }
}

fn extract_verb(action: &str) -> String {
    let trimmed = action.trim_start_matches(|c: char| !c.is_ascii_alphabetic());
    trimmed
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
}

impl InputBackend for FakeInputBackend {
    fn execute<'a>(&'a self, mode: Mode, cmd: &'a WireCommand) -> BoxFuture<'a, CommandResult> {
        let verb = extract_verb(&cmd.action);
        let read_only_mode = matches!(mode, Mode::DryRun | Mode::Guide);
        let res = match self.state.lock() {
            Ok(mut guard) => {
                guard.recorded.push(RecordedInput {
                    id: cmd.id,
                    mode,
                    verb,
                    executed: !read_only_mode,
                });
                CommandResult {
                    id: cmd.id,
                    ok: true,
                    at: None,
                    error: None,
                    via: Some(if read_only_mode {
                        "fake-dry-run".to_owned()
                    } else {
                        "fake-input".to_owned()
                    }),
                }
            }
            Err(_) => CommandResult {
                id: cmd.id,
                ok: false,
                at: None,
                error: Some("fake input state lock poisoned".to_owned()),
                via: None,
            },
        };
        Box::pin(async move { res })
    }

    fn release_all(&self) -> BoxFuture<'_, Vec<String>> {
        let released = self
            .state
            .lock()
            .map(|mut g| std::mem::take(&mut g.held))
            .unwrap_or_default();
        Box::pin(async move { released })
    }
}

/// Fake global hook backend backed by a FIFO event queue.
#[derive(Debug, Default)]
pub struct FakeHookBackend {
    state: Mutex<FakeHookState>,
}

#[derive(Debug, Default)]
struct FakeHookState {
    events: VecDeque<HookEvent>,
    stopped: bool,
}

impl FakeHookBackend {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_event(&self, event: HookEvent) {
        if let Ok(mut guard) = self.state.lock() {
            guard.events.push_back(event);
        }
    }

    #[must_use]
    pub fn is_stopped(&self) -> bool {
        self.state.lock().map(|g| g.stopped).unwrap_or(true)
    }
}

impl HookBackend for FakeHookBackend {
    fn poll_event(&self) -> BoxFuture<'_, Result<Option<HookEvent>, BackendError>> {
        let result = self
            .state
            .lock()
            .map(|mut g| {
                if g.stopped {
                    None
                } else {
                    g.events.pop_front()
                }
            })
            .map_err(|_| BackendError {
                code: "lock_poisoned".to_owned(),
                message: "fake hook state lock poisoned".to_owned(),
            });
        Box::pin(async move { result })
    }

    fn stop(&self) -> BoxFuture<'_, Result<(), BackendError>> {
        let result = self
            .state
            .lock()
            .map(|mut g| {
                g.stopped = true;
                g.events.clear();
            })
            .map_err(|_| BackendError {
                code: "lock_poisoned".to_owned(),
                message: "fake hook state lock poisoned".to_owned(),
            });
        Box::pin(async move { result })
    }
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::sync::Arc;
    use std::task::{Context, Poll, Waker};

    use helldive_protocol::commands::WireCommand;
    use helldive_protocol::session::{Capture, Mode};
    use helldive_protocol::traits::{
        AxBackend, CaptureBackend, CaptureRequest, HookBackend, HookEvent, InputBackend,
    };

    use super::{FakeAxBackend, FakeCaptureBackend, FakeHookBackend, FakeInputBackend};

    fn block_on_ready<F: Future>(fut: F) -> F::Output {
        let mut cx = Context::from_waker(Waker::noop());
        let mut fut = std::pin::pin!(fut);
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(v) => v,
            Poll::Pending => panic!("expected immediately ready future"),
        }
    }

    #[test]
    fn fake_backends_satisfy_protocol_traits_and_redact_typed_text() {
        let cap: Arc<dyn CaptureBackend> = Arc::new(FakeCaptureBackend::default());
        let frame = block_on_ready(cap.capture(&CaptureRequest {
            capture: Capture::Screen,
            target_app: None,
            display_id: Some(1),
            max_width: 1280,
        }))
        .expect("capture");
        assert_eq!((frame.width, frame.height), (1280, 720));

        let ax: Arc<dyn AxBackend> = Arc::new(FakeAxBackend::default());
        let snap = block_on_ready(ax.snapshot(Some("Notepad.exe"))).expect("ax");
        assert!(snap.elements.is_empty());

        let input = Arc::new(FakeInputBackend::new());
        let input_dyn: Arc<dyn InputBackend> = input.clone();
        input.push_held("ctrl");
        let cmd = WireCommand {
            id: 7,
            action: "type \"secret-canary-999\"".to_owned(),
            frame_seq: None,
            mode: Some(Mode::DryRun),
            element: None,
            ax_only: false,
            confirmed: false,
            image: None,
        };
        let res = block_on_ready(input_dyn.execute(Mode::DryRun, &cmd));
        assert!(res.ok);
        let rec = input.recorded();
        assert_eq!(rec.len(), 1);
        assert_eq!(rec[0].verb, "type");
        assert!(!rec[0].executed);
        assert!(!format!("{rec:?}").contains("secret-canary"));
        assert_eq!(block_on_ready(input_dyn.release_all()), vec!["ctrl"]);
        assert!(block_on_ready(input_dyn.release_all()).is_empty());

        let hook = Arc::new(FakeHookBackend::new());
        let hook_dyn: Arc<dyn HookBackend> = hook.clone();
        hook.push_event(HookEvent::EmergencyStop);
        assert_eq!(
            block_on_ready(hook_dyn.poll_event()).expect("poll"),
            Some(HookEvent::EmergencyStop)
        );
        block_on_ready(hook_dyn.stop()).expect("stop");
        assert!(hook.is_stopped());
    }
}
