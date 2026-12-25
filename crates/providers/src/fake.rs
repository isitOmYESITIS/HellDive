//! Deterministic scripted [`Provider`] implementations for offline runs and tests.

use std::ops::ControlFlow;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use helldive_protocol::traits::{
    BoxFuture, DeclaredCoordSpace, Provider, ProviderError, ProviderErrorKind, ProviderRequest,
    ProviderTiming, StreamDelta,
};

/// Behavior of one attempt inside [`FakeProvider`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FakeAttempt {
    /// Emits each chunk in order, advancing byte `offset` from 0.
    Chunks(Vec<String>),
    /// Fails before emitting any delta (models a transient pre-output failure).
    ErrorBeforeDelta {
        kind: ProviderErrorKind,
        message: String,
    },
    /// Completes with zero output chunks.
    Empty,
}

/// Offline scripted planner provider (`fake:demo`, `fake:fixture`, custom).
#[derive(Debug, Clone)]
pub struct FakeProvider {
    id: String,
    coord_space: DeclaredCoordSpace,
    attempts: Vec<FakeAttempt>,
    call_count: Arc<AtomicUsize>,
}

impl FakeProvider {
    /// Safe offline demo script (`fake:demo`).
    #[must_use]
    pub fn demo() -> Self {
        Self::scripted(
            "fake:demo",
            DeclaredCoordSpace::Pixels,
            vec![FakeAttempt::Chunks(vec![
                "say \"Demo ready\"\n".to_owned(),
                "scroll 640 360 0 -120\n".to_owned(),
                "done \"Demo complete\"\n".to_owned(),
            ])],
        )
    }

    /// Minimal fixture script (`fake:fixture`).
    #[must_use]
    pub fn fixture() -> Self {
        Self::scripted(
            "fake:fixture",
            DeclaredCoordSpace::Pixels,
            vec![FakeAttempt::Chunks(vec!["done \"fixture\"\n".to_owned()])],
        )
    }

    /// Builds a scripted provider executing `attempts` (single retry on
    /// transient pre-delta errors).
    #[must_use]
    pub fn scripted(
        id: impl Into<String>,
        coord_space: DeclaredCoordSpace,
        attempts: Vec<FakeAttempt>,
    ) -> Self {
        Self {
            id: id.into(),
            coord_space,
            attempts,
            call_count: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// Number of times [`Provider::stream`] has been invoked.
    #[must_use]
    pub fn call_count(&self) -> usize {
        self.call_count.load(Ordering::SeqCst)
    }
}

impl Provider for FakeProvider {
    fn id(&self) -> &str {
        &self.id
    }

    fn coordinate_space(&self) -> DeclaredCoordSpace {
        self.coord_space
    }

    fn stream<'a>(
        &'a self,
        _req: &'a ProviderRequest,
        on_delta: &'a mut (dyn FnMut(StreamDelta) -> ControlFlow<()> + Send),
    ) -> BoxFuture<'a, Result<ProviderTiming, ProviderError>> {
        self.call_count.fetch_add(1, Ordering::SeqCst);

        let result = run_attempts(&self.attempts, on_delta);
        Box::pin(async move { result })
    }
}

fn run_attempts(
    attempts: &[FakeAttempt],
    on_delta: &mut (dyn FnMut(StreamDelta) -> ControlFlow<()> + Send),
) -> Result<ProviderTiming, ProviderError> {
    if attempts.is_empty() {
        return Err(ProviderError {
            kind: ProviderErrorKind::EmptyReply,
            message: "fake provider has no scripted attempts".to_owned(),
        });
    }

    let max_tries = attempts.len().min(2);
    for (idx, attempt) in attempts.iter().take(max_tries).enumerate() {
        let attempt_num = u32::try_from(idx).unwrap_or(u32::MAX);
        match attempt {
            FakeAttempt::Chunks(chunks) => {
                let mut offset = 0usize;
                for chunk in chunks {
                    let flow = on_delta(StreamDelta {
                        text: chunk.clone(),
                        offset,
                        attempt: attempt_num,
                    });
                    offset = offset.saturating_add(chunk.len());
                    if matches!(flow, ControlFlow::Break(())) {
                        return Ok(ProviderTiming {
                            ttft_ms: Some(0.0),
                            total_ms: 0.0,
                            input_tokens: None,
                            output_tokens: None,
                        });
                    }
                }
                if offset == 0 {
                    return Err(ProviderError {
                        kind: ProviderErrorKind::EmptyReply,
                        message: "fake provider emitted empty reply".to_owned(),
                    });
                }
                return Ok(ProviderTiming {
                    ttft_ms: Some(0.0),
                    total_ms: 0.0,
                    input_tokens: None,
                    output_tokens: None,
                });
            }
            FakeAttempt::ErrorBeforeDelta { kind, message } => {
                let is_retryable = matches!(
                    kind,
                    ProviderErrorKind::Network | ProviderErrorKind::RateLimit
                );
                if is_retryable && idx + 1 < max_tries {
                    continue;
                }
                return Err(ProviderError {
                    kind: *kind,
                    message: message.clone(),
                });
            }
            FakeAttempt::Empty => {
                return Err(ProviderError {
                    kind: ProviderErrorKind::EmptyReply,
                    message: "fake provider emitted empty reply".to_owned(),
                });
            }
        }
    }

    Err(ProviderError {
        kind: ProviderErrorKind::EmptyReply,
        message: "fake provider produced no output".to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::ops::ControlFlow;
    use std::task::{Context, Poll, Waker};

    use helldive_protocol::traits::{
        DeclaredCoordSpace, Provider, ProviderErrorKind, ProviderRequest, StreamDelta,
    };

    use super::{FakeAttempt, FakeProvider};

    fn block_on_ready<F: Future>(fut: F) -> F::Output {
        let mut cx = Context::from_waker(Waker::noop());
        let mut fut = std::pin::pin!(fut);
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(v) => v,
            Poll::Pending => panic!("expected ready future"),
        }
    }

    fn req() -> ProviderRequest {
        ProviderRequest {
            system: String::new(),
            prompt: "demo".to_owned(),
            frames: Vec::new(),
            max_tokens: 128,
            temperature: None,
        }
    }

    #[test]
    fn demo_streams_deltas_with_accurate_offsets_and_honors_break() {
        let provider = FakeProvider::demo();
        let mut deltas: Vec<StreamDelta> = Vec::new();
        let timing = block_on_ready(provider.stream(&req(), &mut |d| {
            deltas.push(d);
            ControlFlow::Continue(())
        }))
        .expect("demo ok");
        assert_eq!(timing.ttft_ms, Some(0.0));
        assert_eq!(deltas.len(), 3);
        assert_eq!(deltas[0].offset, 0);
        assert_eq!(deltas[1].offset, deltas[0].text.len());
        assert_eq!(provider.call_count(), 1);

        let mut stopped = Vec::new();
        let _ = block_on_ready(provider.stream(&req(), &mut |d| {
            stopped.push(d);
            ControlFlow::Break(())
        }))
        .expect("break ok");
        assert_eq!(stopped.len(), 1);
    }

    #[test]
    fn retries_once_before_delta_and_reports_empty_reply() {
        let retry = FakeProvider::scripted(
            "fake:retry",
            DeclaredCoordSpace::Norm1000,
            vec![
                FakeAttempt::ErrorBeforeDelta {
                    kind: ProviderErrorKind::Network,
                    message: "transient".to_owned(),
                },
                FakeAttempt::Chunks(vec!["done \"ok\"\n".to_owned()]),
            ],
        );
        let mut seen = Vec::new();
        block_on_ready(retry.stream(&req(), &mut |d| {
            seen.push(d);
            ControlFlow::Continue(())
        }))
        .expect("retry succeeds");
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].attempt, 1);
        assert_eq!(retry.coordinate_space(), DeclaredCoordSpace::Norm1000);

        let empty = FakeProvider::scripted(
            "fake:empty",
            DeclaredCoordSpace::Pixels,
            vec![FakeAttempt::Empty],
        );
        let err = block_on_ready(empty.stream(&req(), &mut |_| ControlFlow::Continue(())))
            .expect_err("must report EmptyReply");
        assert_eq!(err.kind, ProviderErrorKind::EmptyReply);
    }
}
