//! Zero-SDK planner provider adapters for HellDive.
//!
//! Implements `helldive_protocol::Provider`:
//! - [`fake::FakeProvider`] (`fake:demo`, `fake:fixture`, scripted streams)
//! - [`openai::OpenAiProvider`] (OpenAI Responses API streaming SSE, `"store": false`)
//! - [`openai_compat::OpenAiCompatProvider`] (reusable Chat Completions SSE with origin-bound keys)
//! - [`deepseek::DeepSeekProvider`] (DeepSeek `/chat/completions` SSE, fixed origin binding, vision off by default)
//! - [`anthropic::AnthropicProvider`] (Anthropic Messages API streaming SSE)
//! - [`gemini::GeminiProvider`] (Gemini `streamGenerateContent` SSE, `"store": false`)
//! - [`openrouter::OpenRouterProvider`] (OpenRouter Chat Completions SSE, ZDR routing)
//! - [`ollama::OllamaProvider`] (Ollama `/api/chat` NDJSON, loopback default, no key required)
//! - [`lmstudio::LmStudioProvider`] (LM Studio `/v1/chat/completions` SSE, loopback default, no key required)
//! - [`vllm::VllmProvider`] (vLLM `/v1/chat/completions` SSE, loopback default, no key required)
//! - [`vercel::VercelProvider`] (Vercel AI Gateway `/v1/chat/completions` SSE, fixed origin binding, ZDR)

#![forbid(unsafe_code)]

pub mod anthropic;
pub mod deepseek;
pub mod fake;
pub mod gemini;
pub mod http;
pub mod lmstudio;
pub mod ollama;
pub mod openai;
pub mod openai_compat;
pub mod openrouter;
pub mod sse;
pub mod vercel;
pub mod vllm;

pub use anthropic::{
    ANTHROPIC_DEFAULT_BASE_URL, ANTHROPIC_DEFAULT_VERSION, AnthropicConfig, AnthropicProvider,
};
pub use deepseek::{
    DEEPSEEK_CHAT_COMPLETIONS_PATH, DEEPSEEK_DEFAULT_BASE_URL, DeepSeekConfig, DeepSeekProvider,
};
pub use fake::{FakeAttempt, FakeProvider};
pub use gemini::{GEMINI_DEFAULT_BASE_URL, GeminiConfig, GeminiProvider};
pub use http::{
    DEFAULT_BLIP_DELAY, DEFAULT_IDLE_TIMEOUT, DEFAULT_REQUEST_TIMEOUT, KeyOrigin,
    build_http_client, is_loopback_host, validate_base_url, validate_key_origin,
};
pub use lmstudio::{LMSTUDIO_DEFAULT_BASE_URL, LmStudioConfig, LmStudioProvider};
pub use ollama::{
    MAX_OLLAMA_TAGS_BYTES, OLLAMA_DEFAULT_BASE_URL, OllamaConfig, OllamaProvider,
    lookup_ollama_locality,
};
pub use openai::{OPENAI_DEFAULT_BASE_URL, OpenAiConfig, OpenAiProvider};
pub use openai_compat::{DEFAULT_CHAT_COMPLETIONS_PATH, OpenAiCompatConfig, OpenAiCompatProvider};
pub use openrouter::{OPENROUTER_DEFAULT_BASE_URL, OpenRouterConfig, OpenRouterProvider};
pub use sse::{MAX_SSE_EVENT_BYTES, SseError, SseEvent, SseParser};
pub use vercel::{VERCEL_DEFAULT_BASE_URL, VercelConfig, VercelProvider};
pub use vllm::{VLLM_DEFAULT_BASE_URL, VllmConfig, VllmProvider};
