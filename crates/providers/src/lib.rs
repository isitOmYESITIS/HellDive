//! Zero-SDK planner provider adapters for HellDive.
//!
//! Implements `helldive_protocol::Provider`:
//! - [`fake::FakeProvider`] (`fake:demo`, `fake:fixture`, scripted streams)
//! - [`openai::OpenAiProvider`] (OpenAI Responses API streaming SSE, `"store": false`)
//! - [`anthropic::AnthropicProvider`] (Anthropic Messages API streaming SSE)
//! - [`gemini::GeminiProvider`] (Gemini `streamGenerateContent` SSE, `"store": false`)
//! - [`openrouter::OpenRouterProvider`] (OpenRouter Chat Completions SSE, ZDR routing)
//! - [`ollama::OllamaProvider`] (Ollama `/api/chat` NDJSON, loopback default, no key required)

#![forbid(unsafe_code)]

pub mod anthropic;
pub mod fake;
pub mod gemini;
pub mod http;
pub mod ollama;
pub mod openai;
pub mod openrouter;
pub mod sse;

pub use anthropic::{
    ANTHROPIC_DEFAULT_BASE_URL, ANTHROPIC_DEFAULT_VERSION, AnthropicConfig, AnthropicProvider,
};
pub use fake::{FakeAttempt, FakeProvider};
pub use gemini::{GEMINI_DEFAULT_BASE_URL, GeminiConfig, GeminiProvider};
pub use http::{
    DEFAULT_BLIP_DELAY, DEFAULT_IDLE_TIMEOUT, DEFAULT_REQUEST_TIMEOUT, build_http_client,
    is_loopback_host, validate_base_url,
};
pub use ollama::{OLLAMA_DEFAULT_BASE_URL, OllamaConfig, OllamaProvider};
pub use openai::{OPENAI_DEFAULT_BASE_URL, OpenAiConfig, OpenAiProvider};
pub use openrouter::{OPENROUTER_DEFAULT_BASE_URL, OpenRouterConfig, OpenRouterProvider};
pub use sse::{MAX_SSE_EVENT_BYTES, SseError, SseEvent, SseParser};
