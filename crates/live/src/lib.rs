//! Realtime Live session contract, same-vendor fallback guard, UIA-first
//! grounding resolver, and offline [`FakeLiveBackend`].
//!
//! Safety invariants:
//! - Same-vendor fallback only: [`same_vendor_fallback`] never silently switches
//!   from one cloud vendor to another.
//! - UIA-first grounding: [`resolve_grounding_target`] resolves matching enabled
//!   UI Automation elements in-process before falling back to a remote grounder.
//! - Live WebSocket vendor transports (Gemini Live / Duplex, OpenAI Realtime,
//!   Qwen Omni) plug into `helldive_protocol::traits::LiveBackend`.

#![forbid(unsafe_code)]

use std::collections::VecDeque;
use std::sync::Mutex;

use helldive_protocol::media::MediaFrame;
use helldive_protocol::traits::{AxSnapshot, BoxFuture, LiveBackend, LiveError, LiveEvent};

/// Supported Live realtime provider families.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveVendor {
    GeminiLive,
    GeminiDuplex,
    OpenAiRealtime,
    QwenOmni,
    Fake,
}

impl LiveVendor {
    /// Parses a `<vendor>:<model>` live spec prefix.
    #[must_use]
    pub fn parse_prefix(spec: &str) -> Option<Self> {
        let prefix = spec
            .trim()
            .split(':')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        match prefix.as_str() {
            "gemini-live" => Some(Self::GeminiLive),
            "gemini-duplex" => Some(Self::GeminiDuplex),
            "openai-realtime" => Some(Self::OpenAiRealtime),
            "qwen" | "qwen-omni" => Some(Self::QwenOmni),
            "fake" => Some(Self::Fake),
            _ => None,
        }
    }

    /// Canonical vendor group used to forbid cross-vendor silent fallbacks.
    #[must_use]
    pub const fn vendor_group(self) -> &'static str {
        match self {
            Self::GeminiLive | Self::GeminiDuplex => "gemini",
            Self::OpenAiRealtime => "openai",
            Self::QwenOmni => "qwen",
            Self::Fake => "fake",
        }
    }
}

/// Returns `true` only when `candidate` belongs to the exact same vendor group
/// as `primary` (never silently switching vendors on Live errors).
#[must_use]
pub fn same_vendor_fallback(primary: LiveVendor, candidate: LiveVendor) -> bool {
    primary.vendor_group() == candidate.vendor_group()
}

/// Resolved target produced by [`resolve_grounding_target`].
#[derive(Debug, Clone, PartialEq)]
pub enum GroundedTarget {
    /// Matched directly to an enabled UI Automation element (no model call).
    UiaElement {
        id: u32,
        name: String,
        center: (f64, f64),
    },
    /// Returned by a caller-supplied fallback grounder model.
    ModelPoint { x: f64, y: f64 },
}

/// Resolves a target description against `snapshot` first (matching enabled
/// elements by case-insensitive substring), calling `fallback` only if no UIA
/// element matches.
pub fn resolve_grounding_target<F>(
    query: &str,
    snapshot: &AxSnapshot,
    fallback: F,
) -> Option<GroundedTarget>
where
    F: FnOnce(&str) -> Option<(f64, f64)>,
{
    let needle = query.trim().to_ascii_lowercase();
    if needle.is_empty() {
        return None;
    }

    if let Some(el) = snapshot.elements.iter().find(|el| {
        el.enabled && !el.name.trim().is_empty() && el.name.to_ascii_lowercase().contains(&needle)
    }) {
        let [x, y, w, h] = el.bounds;
        return Some(GroundedTarget::UiaElement {
            id: el.id,
            name: el.name.clone(),
            center: (x + w / 2.0, y + h / 2.0),
        });
    }

    fallback(query).map(|(x, y)| GroundedTarget::ModelPoint { x, y })
}

/// Deterministic offline [`LiveBackend`] queuing scripted [`LiveEvent`]s.
pub struct FakeLiveBackend {
    id: String,
    events: Mutex<VecDeque<LiveEvent>>,
    stopped: Mutex<bool>,
}

impl FakeLiveBackend {
    #[must_use]
    pub fn new(id: impl Into<String>, events: Vec<LiveEvent>) -> Self {
        Self {
            id: id.into(),
            events: Mutex::new(VecDeque::from(events)),
            stopped: Mutex::new(false),
        }
    }

    #[must_use]
    pub fn is_stopped(&self) -> bool {
        self.stopped.lock().map(|g| *g).unwrap_or(true)
    }
}

impl LiveBackend for FakeLiveBackend {
    fn id(&self) -> &str {
        &self.id
    }

    fn send_audio(&self, _frame: MediaFrame) -> BoxFuture<'_, Result<(), LiveError>> {
        Box::pin(async { Ok(()) })
    }

    fn send_frame(&self, _frame: MediaFrame) -> BoxFuture<'_, Result<(), LiveError>> {
        Box::pin(async { Ok(()) })
    }

    fn send_text<'a>(
        &'a self,
        text: &'a str,
        _frame: Option<MediaFrame>,
    ) -> BoxFuture<'a, Result<(), LiveError>> {
        let owned = text.to_owned();
        Box::pin(async move {
            if let Ok(mut q) = self.events.lock() {
                q.push_back(LiveEvent::Transcript {
                    text: owned,
                    is_final: true,
                });
            }
            Ok(())
        })
    }

    fn poll_event(&self) -> BoxFuture<'_, Result<Option<LiveEvent>, LiveError>> {
        let next = self.events.lock().ok().and_then(|mut q| q.pop_front());
        Box::pin(async move { Ok(next) })
    }

    fn stop(&self) -> BoxFuture<'_, Result<(), LiveError>> {
        if let Ok(mut stopped) = self.stopped.lock() {
            *stopped = true;
        }
        if let Ok(mut q) = self.events.lock() {
            q.push_back(LiveEvent::Stopped);
        }
        Box::pin(async { Ok(()) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use helldive_protocol::traits::AxElement;

    #[test]
    fn enforces_same_vendor_fallback_and_uia_first_grounding() {
        assert!(same_vendor_fallback(
            LiveVendor::GeminiLive,
            LiveVendor::GeminiDuplex
        ));
        assert!(!same_vendor_fallback(
            LiveVendor::GeminiLive,
            LiveVendor::OpenAiRealtime
        ));
        assert_eq!(
            LiveVendor::parse_prefix("gemini-live:gemini-2.5"),
            Some(LiveVendor::GeminiLive)
        );
        assert_eq!(LiveVendor::parse_prefix("unknown:x"), None);

        let snap = AxSnapshot {
            elements: vec![
                AxElement {
                    id: 1,
                    role: "button".to_owned(),
                    name: "Export PDF".to_owned(),
                    value: None,
                    bounds: [10.0, 20.0, 100.0, 40.0],
                    enabled: true,
                    focused: false,
                    layer: None,
                    dialog: None,
                    ancestor: None,
                    help: None,
                },
                AxElement {
                    id: 2,
                    role: "button".to_owned(),
                    name: "Disabled Save".to_owned(),
                    value: None,
                    bounds: [0.0, 0.0, 20.0, 20.0],
                    enabled: false,
                    focused: false,
                    layer: None,
                    dialog: None,
                    ancestor: None,
                    help: None,
                },
            ],
            focus: None,
            unchanged: false,
            truncated: false,
        };

        let hit = resolve_grounding_target("export", &snap, |_| panic!("must not call fallback"));
        assert_eq!(
            hit,
            Some(GroundedTarget::UiaElement {
                id: 1,
                name: "Export PDF".to_owned(),
                center: (60.0, 40.0),
            })
        );

        let miss = resolve_grounding_target("disabled save", &snap, |_| Some((9.0, 8.0)));
        assert_eq!(miss, Some(GroundedTarget::ModelPoint { x: 9.0, y: 8.0 }));
    }
}
