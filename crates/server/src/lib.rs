//! Loopback WebSocket/owner-auth helpers and MCP server (`stdio` + Bearer HTTP).
//!
//! Security invariants:
//! - Mutual HMAC-SHA256 owner proof is enforced by [`OwnerSessionGate`] before
//!   any command or frame is accepted.
//! - HTTP MCP binds strictly to `127.0.0.1`, requires `HELLDIVE_MCP_TOKEN`
//!   (>= 32 printable ASCII, no spaces), and compares Bearer tokens in constant
//!   time (returning `401` + `WWW-Authenticate: Bearer` on failure).
//! - `answer.insert` strips Unicode `Cc`/`Cf` characters and collapses
//!   whitespace via [`sanitize_answer_insert`].
//! - Every `helldive_act` MCP call runs through `helldive_gate`.

#![forbid(unsafe_code)]

pub mod auth;
pub mod mcp;
pub mod sanitize;
pub mod session_server;

pub use auth::{
    MIN_MCP_TOKEN_LEN, ct_eq, hmac_sha256, owner_app_proof, owner_brain_proof, sha256, to_hex,
    validate_mcp_token, verify_bearer_header, verify_owner_app_proof,
};
pub use mcp::{
    MAX_HTTP_BODY_BYTES, MAX_HTTP_HEADER_BYTES, MCP_TOOL_NAMES, McpBackend, McpTaskStatus,
    client_config_snippets, handle_http_connection, handle_jsonrpc_line, serve_mcp_http,
    tool_definitions,
};
pub use sanitize::{
    DEFAULT_MCP_PORT, DEFAULT_PORT_FALLBACK, DEFAULT_WS_PORT, MAX_ANSWER_INSERT_CHARS,
    bind_loopback_with_fallback, sanitize_answer_insert,
};
pub use session_server::{
    MAX_SESSION_LINE_BYTES, handle_session_connection, serve_owner_session_loopback,
};

/// Enforces mutual HMAC-SHA256 owner verification before a detached session
/// accepts any commands or media frames.
#[derive(Debug, Clone)]
pub struct OwnerSessionGate {
    token: Vec<u8>,
    verified: bool,
}

impl OwnerSessionGate {
    /// Creates an unverified session gate bound to `token`.
    #[must_use]
    pub fn new(token: Vec<u8>) -> Self {
        Self {
            token,
            verified: false,
        }
    }

    /// Returns `true` only after a valid owner proof has been verified.
    #[must_use]
    pub const fn is_verified(&self) -> bool {
        self.verified
    }

    /// Verifies the app's HMAC proof and returns the brain's mutual proof on success.
    pub fn verify_handshake(&mut self, nonce: &str, app_proof: &str) -> Result<String, String> {
        if !verify_owner_app_proof(&self.token, nonce, app_proof) {
            return Err("owner HMAC proof mismatch".to_owned());
        }
        self.verified = true;
        Ok(owner_brain_proof(&self.token, nonce))
    }

    /// Rejects any command/frame arriving before mutual authentication completes.
    pub fn require_verified(&self) -> Result<(), String> {
        if self.verified {
            Ok(())
        } else {
            Err("refusing command or frame before owner proof handshake".to_owned())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owner_session_gate_blocks_until_mutual_hmac_succeeds() {
        let token = b"0123456789abcdef0123456789abcdef".to_vec();
        let mut gate = OwnerSessionGate::new(token.clone());
        assert!(!gate.is_verified());
        assert!(gate.require_verified().is_err());

        assert!(gate.verify_handshake("n1", "bad-proof").is_err());
        assert!(!gate.is_verified());

        let app_proof = owner_app_proof(&token, "n1");
        let brain_proof = gate.verify_handshake("n1", &app_proof).unwrap();
        assert_eq!(brain_proof, owner_brain_proof(&token, "n1"));
        assert!(gate.is_verified());
        assert!(gate.require_verified().is_ok());
    }
}
