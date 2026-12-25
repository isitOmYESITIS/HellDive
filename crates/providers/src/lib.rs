//! Zero-SDK planner provider adapters for HellDive.
//!
//! Implements `helldive_protocol::Provider`:
//! - [`fake::FakeProvider`] (`fake:demo`, `fake:fixture`, scripted streams)
//! - [`openai::OpenAiProvider`] (OpenAI Responses API streaming SSE, `"store": false`,
//!   redirects disabled, idle timeout, single pre-delta retry, key-scrubbed errors)
//!
//! Additional adapters (Anthropic, Gemini, OpenRouter, Ollama) will follow
//! after review of the OpenAI adapter.

#![forbid(unsafe_code)]

pub mod fake;
pub mod http;
pub mod openai;
pub mod sse;

pub use fake::{FakeAttempt, FakeProvider};
pub use http::{
    DEFAULT_BLIP_DELAY, DEFAULT_IDLE_TIMEOUT, DEFAULT_REQUEST_TIMEOUT, build_http_client,
    is_loopback_host, validate_base_url,
};
pub use openai::{OPENAI_DEFAULT_BASE_URL, OpenAiConfig, OpenAiProvider};
pub use sse::{MAX_SSE_EVENT_BYTES, SseError, SseEvent, SseParser};
