//! Optional Dexter-1 pointer-lane contract, endpoint validator, and guardrails.
//!
//! Safety invariants:
//! - Enforces `wss://` for remote hosts; cleartext `ws://` is permitted only on
//!   loopback (`localhost`, `127.0.0.1`, `[::1]`) unless explicitly opted in.
//! - Rejects userinfo (`user:pass@`), query strings, and fragments in URLs.
//! - Caps runtime (`max_seconds`, default `20 s`) and presses (`max_presses`,
//!   default `2`), and bounds coordinates to an optional [`GuardBox`].
//! - Any live WebSocket transport plugs into [`PointerBackend`]; callers must
//!   still pass every returned action through `helldive_gate`.

#![forbid(unsafe_code)]

use helldive_protocol::traits::BoxFuture;
use helldive_providers::http::is_loopback_host;

/// Default maximum wall-clock duration for a pointer-lane turn (seconds).
pub const DEFAULT_POINTER_MAX_SECONDS: u64 = 20;

/// Default maximum button presses permitted in one pointer-lane turn.
pub const DEFAULT_POINTER_MAX_PRESSES: u32 = 2;

/// Inclusive pixel bounding box restricting pointer-lane coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GuardBox {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl GuardBox {
    /// Returns `true` when `(px, py)` lies strictly inside this box.
    #[must_use]
    pub fn contains(&self, px: i32, py: i32) -> bool {
        if self.width <= 0 || self.height <= 0 {
            return false;
        }
        let max_x = self.x.saturating_add(self.width);
        let max_y = self.y.saturating_add(self.height);
        px >= self.x && px < max_x && py >= self.y && py < max_y
    }
}

/// Configuration for the optional pointer lane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PointerLaneConfig {
    pub endpoint_url: String,
    pub allow_cleartext_remote: bool,
    pub max_seconds: u64,
    pub max_presses: u32,
    pub guard_box: Option<GuardBox>,
}

impl PointerLaneConfig {
    #[must_use]
    pub fn loopback_default(endpoint_url: impl Into<String>) -> Self {
        Self {
            endpoint_url: endpoint_url.into(),
            allow_cleartext_remote: false,
            max_seconds: DEFAULT_POINTER_MAX_SECONDS,
            max_presses: DEFAULT_POINTER_MAX_PRESSES,
            guard_box: None,
        }
    }
}

/// One candidate pointer-lane target proposal (must still pass `helldive_gate`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PointerTarget {
    pub x: i32,
    pub y: i32,
    pub presses: u32,
    pub label: String,
}

/// Validates a pointer-lane WebSocket endpoint (`wss://` or loopback `ws://`).
pub fn validate_pointer_endpoint(
    raw: &str,
    allow_cleartext_remote: bool,
) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("pointer endpoint URL must not be empty".to_owned());
    }
    if trimmed.contains(['?', '#', '\\']) || trimmed.chars().any(char::is_control) {
        return Err("pointer endpoint URL must not contain ?, #, \\, or control chars".to_owned());
    }
    let (scheme, rest) = if let Some(r) = trimmed.strip_prefix("wss://") {
        ("wss", r)
    } else if let Some(r) = trimmed.strip_prefix("ws://") {
        ("ws", r)
    } else {
        return Err("pointer endpoint URL must start with wss:// or ws://".to_owned());
    };
    let authority = rest.split('/').next().unwrap_or_default();
    if authority.is_empty() || authority.contains('@') {
        return Err("pointer endpoint URL must not contain userinfo or an empty host".to_owned());
    }
    let host = if let Some(bracketed) = authority.strip_prefix('[') {
        let Some((ipv6, tail)) = bracketed.split_once(']') else {
            return Err("malformed IPv6 host in pointer endpoint URL".to_owned());
        };
        if !tail.is_empty() && !tail.starts_with(':') {
            return Err("malformed IPv6 port suffix in pointer endpoint URL".to_owned());
        }
        format!("[{ipv6}]")
    } else {
        authority.split(':').next().unwrap_or_default().to_owned()
    };
    if scheme == "ws" && !is_loopback_host(&host) && !allow_cleartext_remote {
        return Err(
            "cleartext ws:// pointer endpoint is allowed only on loopback hosts".to_owned(),
        );
    }
    Ok(trimmed.to_owned())
}

/// Checks a proposed [`PointerTarget`] against [`PointerLaneConfig`] budgets
/// and optional [`GuardBox`].
pub fn enforce_pointer_limits(
    cfg: &PointerLaneConfig,
    target: &PointerTarget,
    elapsed_s: u64,
    used_presses: u32,
) -> Result<(), String> {
    if elapsed_s > cfg.max_seconds {
        return Err("pointer-lane wall-clock budget exceeded".to_owned());
    }
    if used_presses.saturating_add(target.presses) > cfg.max_presses {
        return Err("pointer-lane press budget exceeded".to_owned());
    }
    if let Some(ref gbox) = cfg.guard_box
        && !gbox.contains(target.x, target.y)
    {
        return Err("pointer-lane target lies outside guard box".to_owned());
    }
    Ok(())
}

/// Trait seam for a pointer-lane grounding backend (e.g. Dexter-1 over `wss://`).
pub trait PointerBackend: Send + Sync {
    fn id(&self) -> &str;
    fn locate<'a>(&'a self, prompt: &'a str) -> BoxFuture<'a, Result<PointerTarget, String>>;
}

/// Deterministic offline [`PointerBackend`] for tests.
#[derive(Debug, Clone)]
pub struct FakePointerBackend {
    pub target: PointerTarget,
}

impl PointerBackend for FakePointerBackend {
    fn id(&self) -> &str {
        "fake:pointer"
    }

    fn locate<'a>(&'a self, _prompt: &'a str) -> BoxFuture<'a, Result<PointerTarget, String>> {
        let tgt = self.target.clone();
        Box::pin(async move { Ok(tgt) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_wss_loopback_guard_box_and_budgets() {
        assert!(validate_pointer_endpoint("wss://pointer.example/ws", false).is_ok());
        assert!(validate_pointer_endpoint("ws://127.0.0.1:9000/ws", false).is_ok());
        assert!(validate_pointer_endpoint("ws://[::1]:9000/ws", false).is_ok());
        assert!(validate_pointer_endpoint("ws://evil.example/ws", false).is_err());
        assert!(validate_pointer_endpoint("wss://user:pass@evil.example/ws", false).is_err());
        assert!(validate_pointer_endpoint("wss://evil.example/ws?tok=1", false).is_err());

        let mut cfg = PointerLaneConfig::loopback_default("ws://127.0.0.1:9000/ws");
        cfg.guard_box = Some(GuardBox {
            x: 100,
            y: 100,
            width: 200,
            height: 100,
        });
        let ok = PointerTarget {
            x: 150,
            y: 120,
            presses: 1,
            label: "Apply".to_owned(),
        };
        assert!(enforce_pointer_limits(&cfg, &ok, 5, 1).is_ok());
        assert!(enforce_pointer_limits(&cfg, &ok, 21, 0).is_err());
        assert!(enforce_pointer_limits(&cfg, &ok, 0, 2).is_err());

        let outside = PointerTarget {
            x: 50,
            y: 120,
            presses: 1,
            label: "Outside".to_owned(),
        };
        assert!(enforce_pointer_limits(&cfg, &outside, 0, 0).is_err());
    }
}
