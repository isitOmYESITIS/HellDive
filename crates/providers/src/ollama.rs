//! Ollama local/remote Chat API streaming NDJSON adapter (`POST /api/chat`).
//!
//! Verified against the official Ollama API documentation:
//! - Defaults to loopback (`http://127.0.0.1:11434`), bypassing system proxies
//!   via [`build_http_client`].
//! - No API key is required. When `api_key` is explicitly configured (e.g. for
//!   a protected Ollama endpoint), it is sent only in the `Authorization:
//!   Bearer` header, never in the URL, and registered with [`SharedRedactor`].
//! - Body: `model`, `stream: true`, optional `think`, `messages` (raw base64
//!   `images` array on the user message), and `options` (`num_predict`,
//!   optional `temperature`).
//!   **Data retention note:** Ollama `/api/chat` has no per-request `"store":
//!   false` parameter; local instances keep all data on the machine, and
//!   Ollama's hosted cloud service documents Zero Data Retention (transient
//!   processing without storing prompts/responses).
//! - Framing: newline-delimited JSON (NDJSON), bounded per line by
//!   [`MAX_SSE_EVENT_BYTES`], under the configured idle timeout.
//! - Completion signal: requires `done: true` **and** `done_reason == "stop"`.
//!   `"length"`, `"unload"`, missing `done_reason`, EOF without `done: true`,
//!   or inline `"error"` objects all fail without retrying after any emitted
//!   delta.

use std::fmt;
use std::ops::ControlFlow;
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use futures_util::StreamExt as _;
use helldive_privacy::{OllamaLocality, SharedRedactor};
use helldive_protocol::media::MediaKind;
use helldive_protocol::traits::{
    BoxFuture, DeclaredCoordSpace, Provider, ProviderError, ProviderErrorKind, ProviderRequest,
    ProviderTiming, StreamDelta,
};
use serde_json::{Value, json};

use crate::http::{
    DEFAULT_BLIP_DELAY, DEFAULT_IDLE_TIMEOUT, DEFAULT_REQUEST_TIMEOUT, KeyOrigin,
    build_http_client, finish_timing, scrub_error, send_checked_request, validate_base_url,
    validate_key_origin,
};
use crate::sse::MAX_SSE_EVENT_BYTES;

/// Default local Ollama loopback origin.
pub const OLLAMA_DEFAULT_BASE_URL: &str = "http://127.0.0.1:11434";

/// Maximum bytes read from `GET /api/tags` during locality verification.
pub const MAX_OLLAMA_TAGS_BYTES: usize = 2 * 1024 * 1024;

/// Configuration for [`OllamaProvider`]. `Debug` redacts `api_key`.
#[derive(Clone)]
pub struct OllamaConfig {
    pub model: String,
    pub base_url: String,
    pub api_key: Option<String>,
    /// Required when `api_key` is `Some`: binds the key to an exact origin
    /// (scheme, host, and effective port) so it can never be forwarded to a
    /// different endpoint.
    pub key_bound_origin: Option<KeyOrigin>,
    pub think: Option<bool>,
    pub coord_space: DeclaredCoordSpace,
    pub allow_cleartext_remote: bool,
    pub request_timeout: Duration,
    pub idle_timeout: Duration,
    pub blip_delay: Duration,
}

impl fmt::Debug for OllamaConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let key_dbg = self.api_key.as_ref().map(|_| "[REDACTED]");
        f.debug_struct("OllamaConfig")
            .field("model", &self.model)
            .field("base_url", &self.base_url)
            .field("api_key", &key_dbg)
            .field("key_bound_origin", &self.key_bound_origin)
            .field("think", &self.think)
            .field("coord_space", &self.coord_space)
            .field("allow_cleartext_remote", &self.allow_cleartext_remote)
            .field("request_timeout", &self.request_timeout)
            .field("idle_timeout", &self.idle_timeout)
            .field("blip_delay", &self.blip_delay)
            .finish()
    }
}

impl OllamaConfig {
    #[must_use]
    pub fn new(model: impl Into<String>) -> Self {
        Self {
            model: model.into(),
            base_url: OLLAMA_DEFAULT_BASE_URL.to_owned(),
            api_key: None,
            key_bound_origin: None,
            think: None,
            coord_space: DeclaredCoordSpace::Pixels,
            allow_cleartext_remote: false,
            request_timeout: DEFAULT_REQUEST_TIMEOUT,
            idle_timeout: DEFAULT_IDLE_TIMEOUT,
            blip_delay: DEFAULT_BLIP_DELAY,
        }
    }
}

/// Zero-SDK streaming Ollama `/api/chat` NDJSON adapter.
pub struct OllamaProvider {
    id: String,
    model: String,
    api_key: Option<String>,
    think: Option<bool>,
    coord_space: DeclaredCoordSpace,
    endpoint_url: String,
    client: reqwest::Client,
    idle_timeout: Duration,
    blip_delay: Duration,
    redactor: SharedRedactor,
}

impl fmt::Debug for OllamaProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let key_dbg = self.api_key.as_ref().map(|_| "[REDACTED]");
        f.debug_struct("OllamaProvider")
            .field("id", &self.id)
            .field("model", &self.model)
            .field("api_key", &key_dbg)
            .field("think", &self.think)
            .field("coord_space", &self.coord_space)
            .field("endpoint_url", &self.endpoint_url)
            .field("idle_timeout", &self.idle_timeout)
            .finish()
    }
}

#[derive(Default)]
struct NdjsonLineParser {
    line_buf: Vec<u8>,
}

impl NdjsonLineParser {
    fn push_chunk(&mut self, chunk: &[u8]) -> Vec<Result<String, ProviderErrorKind>> {
        let mut out = Vec::new();
        let mut remaining = chunk;

        while let Some(nl_pos) = remaining.iter().position(|b| *b == b'\n') {
            let segment = &remaining[..nl_pos];
            remaining = &remaining[nl_pos + 1..];

            if self.line_buf.len().saturating_add(segment.len()) > MAX_SSE_EVENT_BYTES {
                self.line_buf.clear();
                out.push(Err(ProviderErrorKind::BadResponse));
                continue;
            }

            self.line_buf.extend_from_slice(segment);
            if self.line_buf.last() == Some(&b'\r') {
                self.line_buf.pop();
            }
            let raw = std::mem::take(&mut self.line_buf);
            if let Some(res) = decode_ndjson_line(&raw) {
                out.push(res);
            }
        }

        if !remaining.is_empty() {
            if self.line_buf.len().saturating_add(remaining.len()) > MAX_SSE_EVENT_BYTES {
                self.line_buf.clear();
                out.push(Err(ProviderErrorKind::BadResponse));
            } else {
                self.line_buf.extend_from_slice(remaining);
            }
        }

        out
    }

    fn finish(&mut self) -> Option<Result<String, ProviderErrorKind>> {
        if self.line_buf.is_empty() {
            return None;
        }
        if self.line_buf.last() == Some(&b'\r') {
            self.line_buf.pop();
        }
        let raw = std::mem::take(&mut self.line_buf);
        decode_ndjson_line(&raw)
    }
}

fn decode_ndjson_line(raw: &[u8]) -> Option<Result<String, ProviderErrorKind>> {
    let text = match std::str::from_utf8(raw) {
        Ok(s) => s.trim(),
        Err(_) => return Some(Err(ProviderErrorKind::BadResponse)),
    };
    if text.is_empty() {
        return None;
    }
    Some(Ok(text.to_owned()))
}

impl OllamaProvider {
    pub fn new(config: OllamaConfig, redactor: SharedRedactor) -> Result<Self, ProviderError> {
        let api_key = config.api_key.and_then(|k| {
            let trimmed = k.trim();
            if trimmed.is_empty() {
                None
            } else {
                redactor.remember_secret(trimmed);
                Some(trimmed.to_owned())
            }
        });

        let model = config.model.trim();
        if model.is_empty() {
            return Err(scrub_error(
                &redactor,
                ProviderErrorKind::Other,
                "Ollama model ID must not be empty",
            ));
        }

        let base_url = validate_base_url(&config.base_url, config.allow_cleartext_remote)
            .map_err(|e| scrub_error(&redactor, e.kind, &e.message))?;
        validate_key_origin(
            &base_url,
            api_key.is_some(),
            config.key_bound_origin.as_ref(),
        )
        .map_err(|e| scrub_error(&redactor, e.kind, &e.message))?;
        let client = build_http_client(&base_url, config.request_timeout)
            .map_err(|e| scrub_error(&redactor, e.kind, &e.message))?;

        Ok(Self {
            id: format!("ollama:{model}"),
            model: model.to_owned(),
            api_key,
            think: config.think,
            coord_space: config.coord_space,
            endpoint_url: format!("{base_url}/api/chat"),
            client,
            idle_timeout: config.idle_timeout,
            blip_delay: config.blip_delay,
            redactor,
        })
    }

    fn build_request_body(&self, req: &ProviderRequest) -> Value {
        let mut messages = Vec::with_capacity(2);
        if !req.system.is_empty() {
            messages.push(json!({
                "role": "system",
                "content": req.system,
            }));
        }

        let mut images = Vec::new();
        for frame in &req.frames {
            if frame.header.kind == MediaKind::ScreenFrame {
                images.push(BASE64_STANDARD.encode(&frame.payload));
            }
        }
        let mut user_msg = json!({
            "role": "user",
            "content": req.prompt,
        });
        if !images.is_empty() {
            user_msg["images"] = json!(images);
        }
        messages.push(user_msg);

        let num_predict = if req.max_tokens > 0 {
            req.max_tokens
        } else {
            1024
        };
        let mut options = json!({
            "num_predict": num_predict,
        });
        if let Some(temp) = req.temperature
            && temp.is_finite()
        {
            options["temperature"] = json!(temp);
        }

        let mut body = json!({
            "model": self.model,
            "stream": true,
            "messages": messages,
            "options": options,
        });
        if let Some(think) = self.think {
            body["think"] = json!(think);
        }
        body
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_line(
        &self,
        line: &str,
        attempt: u32,
        started: Instant,
        offset: &mut usize,
        ttft_ms: &mut Option<f64>,
        input_tokens: &mut Option<u64>,
        output_tokens: &mut Option<u64>,
        saw_done: &mut bool,
        done_reason: &mut Option<String>,
        on_delta: &mut (dyn FnMut(StreamDelta) -> ControlFlow<()> + Send),
    ) -> Result<NdjsonAction, ProviderError> {
        let val: Value = serde_json::from_str(line).map_err(|e| {
            scrub_error(
                &self.redactor,
                ProviderErrorKind::BadResponse,
                &format!("invalid JSON in Ollama NDJSON line: {e}"),
            )
        })?;

        if let Some(err_msg) = val.get("error").and_then(Value::as_str) {
            return Err(scrub_error(
                &self.redactor,
                ProviderErrorKind::Other,
                err_msg,
            ));
        }

        if let Some(text) = val
            .get("message")
            .and_then(|m| m.get("content"))
            .and_then(Value::as_str)
            && !text.is_empty()
        {
            if ttft_ms.is_none() {
                *ttft_ms = Some(started.elapsed().as_secs_f64() * 1000.0);
            }
            let flow = on_delta(StreamDelta {
                text: text.to_owned(),
                offset: *offset,
                attempt,
            });
            *offset = offset.saturating_add(text.len());
            if matches!(flow, ControlFlow::Break(())) {
                return Ok(NdjsonAction::BreakEarly);
            }
        }

        if val.get("done").and_then(Value::as_bool) == Some(true) {
            *saw_done = true;
            if let Some(p_tok) = val.get("prompt_eval_count").and_then(Value::as_u64) {
                *input_tokens = Some(p_tok);
            }
            if let Some(e_tok) = val.get("eval_count").and_then(Value::as_u64) {
                *output_tokens = Some(e_tok);
            }
            let reason = val.get("done_reason").and_then(Value::as_str);
            *done_reason = reason.map(ToOwned::to_owned);
            if reason != Some("stop") {
                let msg = match reason {
                    Some("length") => {
                        "Ollama response stopped by num_predict length limit".to_owned()
                    }
                    Some(other) => {
                        format!("Ollama response ended with non-stop done_reason: {other}")
                    }
                    None => "Ollama stream missing done_reason".to_owned(),
                };
                return Err(scrub_error(
                    &self.redactor,
                    ProviderErrorKind::BadResponse,
                    &msg,
                ));
            }
            return Ok(NdjsonAction::EndStream);
        }

        Ok(NdjsonAction::Continue)
    }

    async fn run_single_attempt(
        &self,
        body: &Value,
        attempt: u32,
        started: Instant,
        on_delta: &mut (dyn FnMut(StreamDelta) -> ControlFlow<()> + Send),
    ) -> Result<ProviderTiming, (ProviderError, bool)> {
        let body_bytes = serde_json::to_vec(body).map_err(|e| {
            (
                scrub_error(&self.redactor, ProviderErrorKind::Other, &e.to_string()),
                false,
            )
        })?;

        let mut req_builder = self
            .client
            .post(&self.endpoint_url)
            .header("content-type", "application/json")
            .header("accept", "application/x-ndjson")
            .body(body_bytes);
        if let Some(ref key) = self.api_key {
            req_builder = req_builder.bearer_auth(key);
        }

        let response =
            send_checked_request(req_builder, "Ollama", self.idle_timeout, &self.redactor).await?;

        let mut bytes_stream = response.bytes_stream();
        let mut parser = NdjsonLineParser::default();
        let mut offset = 0usize;
        let mut ttft_ms: Option<f64> = None;
        let mut input_tokens: Option<u64> = None;
        let mut output_tokens: Option<u64> = None;
        let mut saw_done = false;
        let mut done_reason: Option<String> = None;
        let mut broke_early = false;
        let mut ended_by_done = false;
        let mut stream_err: Option<(ProviderError, bool)> = None;

        'stream: loop {
            let next_item = tokio::time::timeout(self.idle_timeout, bytes_stream.next()).await;
            let chunk = match next_item {
                Err(_) => {
                    stream_err = Some((
                        scrub_error(
                            &self.redactor,
                            ProviderErrorKind::Timeout,
                            "Ollama stream idle timeout exceeded",
                        ),
                        false,
                    ));
                    break 'stream;
                }
                Ok(None) => break 'stream,
                Ok(Some(Err(e))) => {
                    stream_err = Some((
                        scrub_error(
                            &self.redactor,
                            ProviderErrorKind::Network,
                            &format!("Ollama stream read failed: {e}"),
                        ),
                        offset == 0,
                    ));
                    break 'stream;
                }
                Ok(Some(Ok(bytes))) => bytes,
            };

            for line_res in parser.push_chunk(&chunk) {
                let line = match line_res {
                    Ok(line) => line,
                    Err(kind) => {
                        stream_err = Some((
                            scrub_error(
                                &self.redactor,
                                kind,
                                "Ollama NDJSON line was invalid UTF-8 or exceeded size limit",
                            ),
                            false,
                        ));
                        break 'stream;
                    }
                };
                match self.handle_line(
                    &line,
                    attempt,
                    started,
                    &mut offset,
                    &mut ttft_ms,
                    &mut input_tokens,
                    &mut output_tokens,
                    &mut saw_done,
                    &mut done_reason,
                    on_delta,
                ) {
                    Ok(NdjsonAction::Continue) => {}
                    Ok(NdjsonAction::EndStream) => {
                        ended_by_done = true;
                        break 'stream;
                    }
                    Ok(NdjsonAction::BreakEarly) => {
                        broke_early = true;
                        break 'stream;
                    }
                    Err(err) => {
                        stream_err = Some((err, false));
                        break 'stream;
                    }
                }
            }
        }

        drop(bytes_stream);

        if let Some((err, retryable)) = stream_err {
            return Err((err, retryable && offset == 0));
        }
        if broke_early {
            return Ok(ProviderTiming {
                ttft_ms,
                total_ms: started.elapsed().as_secs_f64() * 1000.0,
                input_tokens,
                output_tokens,
            });
        }
        if !ended_by_done && let Some(line_res) = parser.finish() {
            let line = line_res.map_err(|kind| {
                (
                    scrub_error(
                        &self.redactor,
                        kind,
                        "Ollama trailing NDJSON line was invalid UTF-8 or exceeded size limit",
                    ),
                    false,
                )
            })?;
            match self.handle_line(
                &line,
                attempt,
                started,
                &mut offset,
                &mut ttft_ms,
                &mut input_tokens,
                &mut output_tokens,
                &mut saw_done,
                &mut done_reason,
                on_delta,
            ) {
                Ok(NdjsonAction::Continue | NdjsonAction::EndStream) => {}
                Ok(NdjsonAction::BreakEarly) => {
                    return Ok(ProviderTiming {
                        ttft_ms,
                        total_ms: started.elapsed().as_secs_f64() * 1000.0,
                        input_tokens,
                        output_tokens,
                    });
                }
                Err(err) => return Err((err, false)),
            }
        }

        if !saw_done || done_reason.as_deref() != Some("stop") {
            return Err((
                scrub_error(
                    &self.redactor,
                    ProviderErrorKind::BadResponse,
                    "Ollama stream ended without done: true and done_reason stop",
                ),
                false,
            ));
        }

        finish_timing(
            "Ollama",
            offset,
            ttft_ms,
            started,
            input_tokens,
            output_tokens,
            &self.redactor,
        )
        .map_err(|e| (e, false))
    }
}

enum NdjsonAction {
    Continue,
    EndStream,
    BreakEarly,
}

impl Provider for OllamaProvider {
    fn id(&self) -> &str {
        &self.id
    }

    fn coordinate_space(&self) -> DeclaredCoordSpace {
        self.coord_space
    }

    fn stream<'a>(
        &'a self,
        req: &'a ProviderRequest,
        on_delta: &'a mut (dyn FnMut(StreamDelta) -> ControlFlow<()> + Send),
    ) -> BoxFuture<'a, Result<ProviderTiming, ProviderError>> {
        let body = self.build_request_body(req);
        Box::pin(async move {
            let started = Instant::now();
            match self.run_single_attempt(&body, 0, started, on_delta).await {
                Ok(timing) => Ok(timing),
                Err((_err, true)) => {
                    tokio::time::sleep(self.blip_delay).await;
                    self.run_single_attempt(&body, 1, started, on_delta)
                        .await
                        .map_err(|(err, _)| err)
                }
                Err((err, false)) => Err(err),
            }
        })
    }
}

/// Queries `GET {base_url}/api/tags` to determine whether `model` is backed
/// locally or proxies to a `remote_host` (catching `ollama cp` / `Modelfile`
/// aliases that omit `:cloud` / `-cloud`).
///
/// Safety guarantees:
/// - Disables HTTP redirects (`Policy::none()` via [`build_http_client`]).
/// - Trims and registers any supplied `api_key` with `redactor` immediately,
///   sends it only in `Authorization: Bearer`, and enforces `bound_origin`
///   matching `(scheme, host, port)` when a key is present.
/// - Matches `model` **exactly** after appending the default `:latest` tag when
///   the segment after the last `/` has no `:`.
/// - Fails closed to [`OllamaLocality::Unknown`] on any error, redirect,
///   timeout, oversized body, invalid JSON, missing model, `remote_model`
///   without `remote_host`, or conflicting duplicate entries.
/// - **Known limit:** a malicious or misconfigured local proxy on loopback can
///   misreport `/api/tags` or forward requests elsewhere undetected.
pub async fn lookup_ollama_locality(
    base_url: &str,
    model: &str,
    api_key: Option<&str>,
    bound_origin: Option<&KeyOrigin>,
    allow_cleartext_remote: bool,
    timeout: Duration,
    redactor: &SharedRedactor,
) -> OllamaLocality {
    let trimmed_key = api_key.and_then(|raw| {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            None
        } else {
            redactor.remember_secret(trimmed);
            Some(trimmed.to_owned())
        }
    });

    let Some(target_canon) = canonicalize_ollama_model_name(model) else {
        return OllamaLocality::Unknown;
    };
    let Ok(validated_url) = validate_base_url(base_url, allow_cleartext_remote) else {
        return OllamaLocality::Unknown;
    };
    if validate_key_origin(&validated_url, trimmed_key.is_some(), bound_origin).is_err() {
        return OllamaLocality::Unknown;
    }
    let Ok(client) = build_http_client(&validated_url, timeout) else {
        return OllamaLocality::Unknown;
    };

    let mut req = client
        .get(format!("{validated_url}/api/tags"))
        .header("accept", "application/json");
    if let Some(ref key) = trimmed_key {
        req = req.bearer_auth(key);
    }

    let deadline = tokio::time::Instant::now() + timeout;
    let Ok(response) = tokio::time::timeout_at(deadline, req.send()).await else {
        return OllamaLocality::Unknown;
    };
    let Ok(response) = response else {
        return OllamaLocality::Unknown;
    };
    if !response.status().is_success() {
        return OllamaLocality::Unknown;
    }

    let mut stream = response.bytes_stream();
    let mut buf = Vec::new();
    loop {
        let next = match tokio::time::timeout_at(deadline, stream.next()).await {
            Ok(Some(Ok(chunk))) => chunk,
            Ok(None) => break,
            Ok(Some(Err(_))) | Err(_) => return OllamaLocality::Unknown,
        };
        if buf.len().saturating_add(next.len()) > MAX_OLLAMA_TAGS_BYTES {
            return OllamaLocality::Unknown;
        }
        buf.extend_from_slice(&next);
    }

    resolve_locality_from_tags_json(&buf, &target_canon)
}

fn canonicalize_ollama_model_name(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let last_segment = trimmed.rsplit('/').next().unwrap_or(trimmed);
    if last_segment.is_empty() || last_segment.starts_with(':') || last_segment.ends_with(':') {
        return None;
    }
    if last_segment.contains(':') {
        Some(trimmed.to_owned())
    } else {
        Some(format!("{trimmed}:latest"))
    }
}

fn resolve_locality_from_tags_json(body: &[u8], target_canon: &str) -> OllamaLocality {
    let Ok(parsed) = serde_json::from_slice::<Value>(body) else {
        return OllamaLocality::Unknown;
    };
    let Some(models) = parsed.get("models").and_then(Value::as_array) else {
        return OllamaLocality::Unknown;
    };

    let mut matched: Option<OllamaLocality> = None;
    for entry in models {
        let name_matches = entry
            .get("name")
            .and_then(Value::as_str)
            .and_then(canonicalize_ollama_model_name)
            .is_some_and(|c| c == target_canon);
        let model_matches = entry
            .get("model")
            .and_then(Value::as_str)
            .and_then(canonicalize_ollama_model_name)
            .is_some_and(|c| c == target_canon);
        if !name_matches && !model_matches {
            continue;
        }

        let remote_host = match entry.get("remote_host") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => {
                let t = s.trim();
                (!t.is_empty()).then(|| t.to_owned())
            }
            Some(_) => return OllamaLocality::Unknown,
        };
        let has_remote_model = match entry.get("remote_model") {
            None | Some(Value::Null) => false,
            Some(Value::String(s)) => !s.trim().is_empty(),
            Some(_) => return OllamaLocality::Unknown,
        };

        let entry_locality = match remote_host {
            Some(host) => OllamaLocality::Remote(host),
            None if has_remote_model => return OllamaLocality::Unknown,
            None => OllamaLocality::Local,
        };

        match &matched {
            None => matched = Some(entry_locality),
            Some(prev) if prev == &entry_locality => {}
            Some(_) => return OllamaLocality::Unknown,
        }
    }

    matched.unwrap_or(OllamaLocality::Unknown)
}

#[cfg(test)]
mod tests {
    use std::ops::ControlFlow;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use helldive_privacy::{PrivacyRedactor, SharedRedactor};
    use helldive_protocol::media::{MediaFrame, MediaHeader, MediaKind};
    use helldive_protocol::traits::{Provider, ProviderErrorKind, ProviderRequest, StreamDelta};
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    use tokio::net::TcpListener;
    use tokio::sync::oneshot;

    use super::{OLLAMA_DEFAULT_BASE_URL, OllamaConfig, OllamaProvider};

    fn make_req() -> ProviderRequest {
        ProviderRequest {
            system: "System note".to_owned(),
            prompt: "scroll".to_owned(),
            frames: vec![MediaFrame::new(
                MediaHeader::new(MediaKind::ScreenFrame, 1.0, 1).expect("hdr"),
                vec![0xFF, 0xD8, 0xFF],
            )],
            max_tokens: 128,
            temperature: Some(0.0),
        }
    }

    async fn spawn_server<F, Fut>(handler: F) -> String
    where
        F: Fn(tokio::net::TcpStream) -> Fut + Send + Sync + 'static,
        Fut: std::future::Future<Output = ()> + Send + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let handler = Arc::new(handler);
        tokio::spawn(async move {
            while let Ok((sock, _)) = listener.accept().await {
                let h = Arc::clone(&handler);
                tokio::spawn(async move { h(sock).await });
            }
        });
        format!("http://{addr}")
    }

    async fn read_req(sock: &mut tokio::net::TcpStream) -> String {
        let mut buf = Vec::new();
        let mut tmp = [0u8; 4096];
        let header_end;
        loop {
            let n = sock.read(&mut tmp).await.expect("read");
            if n == 0 {
                return String::from_utf8_lossy(&buf).into_owned();
            }
            buf.extend_from_slice(&tmp[..n]);
            if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                header_end = pos + 4;
                break;
            }
        }
        let headers = String::from_utf8_lossy(&buf[..header_end]).into_owned();
        let len = headers
            .lines()
            .find_map(|l| {
                let (k, v) = l.split_once(':')?;
                k.eq_ignore_ascii_case("content-length")
                    .then(|| v.trim().parse::<usize>().ok())
                    .flatten()
            })
            .unwrap_or(0);
        while buf.len() < header_end + len {
            let n = sock.read(&mut tmp).await.expect("read body");
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&tmp[..n]);
        }
        String::from_utf8_lossy(&buf).into_owned()
    }

    #[tokio::test]
    async fn streams_ndjson_without_key_on_loopback_and_parses_usage() {
        assert_eq!(OLLAMA_DEFAULT_BASE_URL, "http://127.0.0.1:11434");

        let (tx, rx) = oneshot::channel::<String>();
        let tx = Arc::new(tokio::sync::Mutex::new(Some(tx)));
        let url = spawn_server(move |mut sock| {
            let tx = Arc::clone(&tx);
            async move {
                let req = read_req(&mut sock).await;
                if let Some(s) = tx.lock().await.take() {
                    let _ = s.send(req);
                }
                let part1 = "{\"message\":{\"role\":\"assistant\",\"thinking\":\"hidden\",\"content\":\"down\"},\"done\":false}\n";
                let part2 = "{\"message\":{\"role\":\"assistant\",\"content\":\"\\n\"},\"done\":true,\"done_reason\":\"stop\",\"prompt_eval_count\":19,\"eval_count\":5}";
                let total = part1.len() + part2.len();
                let hdr = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nContent-Length: {total}\r\nConnection: close\r\n\r\n"
                );
                let _ = sock.write_all(hdr.as_bytes()).await;
                let _ = sock.write_all(&part1.as_bytes()[..20]).await;
                let _ = sock.write_all(&part1.as_bytes()[20..]).await;
                let _ = sock.write_all(part2.as_bytes()).await;
            }
        })
        .await;

        let mut cfg = OllamaConfig::new("gemma4");
        cfg.base_url = url;
        cfg.think = Some(false);
        let provider =
            OllamaProvider::new(cfg, SharedRedactor::new(PrivacyRedactor::new())).expect("ok");

        let mut deltas: Vec<StreamDelta> = Vec::new();
        let timing = provider
            .stream(&make_req(), &mut |d| {
                deltas.push(d);
                ControlFlow::Continue(())
            })
            .await
            .expect("ok");
        assert_eq!(deltas.len(), 2);
        assert_eq!(deltas[0].text, "down");
        assert_eq!(deltas[1].text, "\n");
        assert_eq!(deltas[1].offset, 4);
        assert_eq!(timing.input_tokens, Some(19));
        assert_eq!(timing.output_tokens, Some(5));

        let raw = rx.await.expect("req");
        let (hdrs, body) = raw.split_once("\r\n\r\n").expect("split");
        assert!(
            hdrs.lines()
                .next()
                .expect("line")
                .starts_with("POST /api/chat ")
        );
        assert!(!hdrs.to_ascii_lowercase().contains("authorization:"));
        let json: serde_json::Value = serde_json::from_str(body).expect("json");
        assert_eq!(json["think"], false);
        assert_eq!(json["options"]["num_predict"], 128);
        assert_eq!(json["messages"][1]["images"][0], "/9j/");
    }

    #[tokio::test]
    async fn rejects_truncation_length_error_redirect_and_scrubs_optional_key() {
        // 1) Truncated stream without done: true errors without retry.
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_c = Arc::clone(&hits);
        let trunc_url = spawn_server(move |mut sock| {
            let hits = Arc::clone(&hits_c);
            async move {
                hits.fetch_add(1, Ordering::SeqCst);
                let _ = read_req(&mut sock).await;
                let body = "{\"message\":{\"content\":\"part\"},\"done\":false}\n";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        })
        .await;
        let mut tcfg = OllamaConfig::new("gemma4");
        tcfg.base_url = trunc_url;
        let tp =
            OllamaProvider::new(tcfg, SharedRedactor::new(PrivacyRedactor::new())).expect("ok");
        assert_eq!(
            tp.stream(&make_req(), &mut |_| ControlFlow::Continue(()))
                .await
                .expect_err("truncated stream must fail")
                .kind,
            ProviderErrorKind::BadResponse
        );
        assert_eq!(hits.load(Ordering::SeqCst), 1);

        // 2) done_reason: "length" fails as BadResponse.
        let len_url = spawn_server(move |mut sock| async move {
            let _ = read_req(&mut sock).await;
            let body = "{\"message\":{\"content\":\"cut\"},\"done\":true,\"done_reason\":\"length\"}\n";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = sock.write_all(resp.as_bytes()).await;
        })
        .await;
        let mut lcfg = OllamaConfig::new("gemma4");
        lcfg.base_url = len_url;
        let lp =
            OllamaProvider::new(lcfg, SharedRedactor::new(PrivacyRedactor::new())).expect("ok");
        assert_eq!(
            lp.stream(&make_req(), &mut |_| ControlFlow::Continue(()))
                .await
                .expect_err("length must fail")
                .kind,
            ProviderErrorKind::BadResponse
        );

        // 3) Inline error JSON fails as Other.
        let err_url = spawn_server(move |mut sock| async move {
            let _ = read_req(&mut sock).await;
            let body = "{\"error\":\"model not found\"}\n";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = sock.write_all(resp.as_bytes()).await;
        })
        .await;
        let mut ecfg = OllamaConfig::new("gemma4");
        ecfg.base_url = err_url;
        let ep =
            OllamaProvider::new(ecfg, SharedRedactor::new(PrivacyRedactor::new())).expect("ok");
        assert_eq!(
            ep.stream(&make_req(), &mut |_| ControlFlow::Continue(()))
                .await
                .expect_err("inline error must fail")
                .kind,
            ProviderErrorKind::Other
        );

        // 4) Redirect rejected without contacting destination.
        let redir_hits = Arc::new(AtomicUsize::new(0));
        let rh = Arc::clone(&redir_hits);
        let evil = spawn_server(move |mut sock| {
            let rh = Arc::clone(&rh);
            async move {
                rh.fetch_add(1, Ordering::SeqCst);
                let _ = read_req(&mut sock).await;
                let _ = sock
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")
                    .await;
            }
        })
        .await;
        let redir = spawn_server(move |mut sock| {
            let evil = evil.clone();
            async move {
                let _ = read_req(&mut sock).await;
                let resp = format!(
                    "HTTP/1.1 302 Found\r\nLocation: {evil}/api/chat\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        })
        .await;
        let mut rcfg = OllamaConfig::new("gemma4");
        rcfg.base_url = redir;
        let rp =
            OllamaProvider::new(rcfg, SharedRedactor::new(PrivacyRedactor::new())).expect("ok");
        assert!(
            rp.stream(&make_req(), &mut |_| ControlFlow::Continue(()))
                .await
                .is_err()
        );
        assert_eq!(redir_hits.load(Ordering::SeqCst), 0);

        // 5) Optional key is sent in header only, redacted in Debug, and scrubbed on 401.
        let fake_key = "fake-ollama-secret-KEY-333666";
        let (tx, rx) = oneshot::channel::<String>();
        let tx = Arc::new(tokio::sync::Mutex::new(Some(tx)));
        let auth_url = spawn_server(move |mut sock| {
            let tx = Arc::clone(&tx);
            async move {
                let req = read_req(&mut sock).await;
                if let Some(s) = tx.lock().await.take() {
                    let _ = s.send(req);
                }
                let body = format!("{}{fake_key}tail", "m".repeat(2040));
                let resp = format!(
                    "HTTP/1.1 401 Unauthorized\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        })
        .await;
        let mut acfg = OllamaConfig::new("gemma4");
        acfg.key_bound_origin =
            Some(super::KeyOrigin::parse(&auth_url).expect("valid auth_url origin"));
        acfg.base_url = auth_url;
        acfg.api_key = Some(fake_key.to_owned());
        let ap =
            OllamaProvider::new(acfg, SharedRedactor::new(PrivacyRedactor::new())).expect("ok");
        assert!(!format!("{ap:?}").contains(fake_key));
        let aerr = ap
            .stream(&make_req(), &mut |_| ControlFlow::Continue(()))
            .await
            .expect_err("401 must fail");
        assert_eq!(aerr.kind, ProviderErrorKind::Auth);
        assert!(!aerr.message.contains("fake-ollama"));
        assert!(!aerr.message.contains("333666"));

        let raw = rx.await.expect("req");
        let (hdrs, _) = raw.split_once("\r\n\r\n").expect("split");
        assert!(hdrs.to_ascii_lowercase().contains(&format!(
            "authorization: bearer {}",
            fake_key.to_ascii_lowercase()
        )));
    }

    #[tokio::test]
    async fn lookup_ollama_locality_detects_aliased_cloud_matches_latest_and_fails_closed() {
        use std::time::Duration;

        use helldive_privacy::{
            ConsentDecision, ConsentDenyReason, MemoryConsentStore, OllamaLocality, check_consent,
            record_consent,
        };

        use super::lookup_ollama_locality;
        use crate::http::KeyOrigin;

        let redactor = SharedRedactor::new(PrivacyRedactor::new());
        let tags_body = concat!(
            r#"{"models":["#,
            r#"{"name":"my-alias:latest","model":"my-alias:latest","remote_host":"https://ollama.com","remote_model":"gemma4:31b"},"#,
            r#"{"name":"llama3.2:latest","model":"llama3.2:latest"},"#,
            r#"{"name":"plain-local","model":"plain-local"},"#,
            r#"{"name":"localhost:5000/org/m:latest","model":"localhost:5000/org/m:latest"},"#,
            r#"{"name":"only-8b:8b","model":"only-8b:8b"},"#,
            r#"{"name":"sus-remote-model:latest","remote_model":"gemma4:31b"},"#,
            r#"{"name":"dup:latest","model":"dup:latest"},"#,
            r#"{"name":"dup:latest","model":"dup:latest","remote_host":"https://ollama.com"}"#,
            r#"]}"#,
        );
        let tags_url = spawn_server(move |mut sock| async move {
            let req = read_req(&mut sock).await;
            assert!(req.starts_with("GET /api/tags HTTP/1.1"));
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{tags_body}",
                tags_body.len()
            );
            let _ = sock.write_all(resp.as_bytes()).await;
        })
        .await;
        let timeout = Duration::from_secs(5);

        // Aliased cloud model with no :cloud / -cloud suffix reports Remote(host).
        let alias_loc =
            lookup_ollama_locality(&tags_url, "my-alias", None, None, false, timeout, &redactor)
                .await;
        assert_eq!(
            alias_loc,
            OllamaLocality::Remote("https://ollama.com".to_owned())
        );

        // End-to-end: loopback consent does NOT cover the aliased cloud model;
        // only consent recorded for https://ollama.com allows it.
        let store = MemoryConsentStore::new();
        assert_eq!(
            check_consent(
                &store,
                "ollama",
                &tags_url,
                "my-alias",
                &alias_loc,
                &["ollama"]
            ),
            ConsentDecision::NotConsented {
                reason: ConsentDenyReason::MissingFile
            }
        );
        record_consent(&store, "ollama", &tags_url, &["ollama"], 1_798_620_000).expect("local");
        assert_eq!(
            check_consent(
                &store,
                "ollama",
                &tags_url,
                "my-alias",
                &alias_loc,
                &["ollama"]
            ),
            ConsentDecision::NotConsented {
                reason: ConsentDenyReason::HostChanged
            }
        );
        record_consent(
            &store,
            "ollama",
            "https://ollama.com",
            &["ollama"],
            1_798_620_010,
        )
        .expect("cloud");
        assert!(
            check_consent(
                &store,
                "ollama",
                &tags_url,
                "my-alias",
                &alias_loc,
                &["ollama"]
            )
            .is_allowed()
        );

        // Exact matching with default :latest tag (both directions + registry port).
        assert_eq!(
            lookup_ollama_locality(&tags_url, "llama3.2", None, None, false, timeout, &redactor)
                .await,
            OllamaLocality::Local
        );
        assert_eq!(
            lookup_ollama_locality(
                &tags_url,
                "plain-local:latest",
                None,
                None,
                false,
                timeout,
                &redactor
            )
            .await,
            OllamaLocality::Local
        );
        assert_eq!(
            lookup_ollama_locality(
                &tags_url,
                "localhost:5000/org/m",
                None,
                None,
                false,
                timeout,
                &redactor
            )
            .await,
            OllamaLocality::Local
        );

        // Missing model, mismatched tag, remote_model without host, and conflicting duplicates -> Unknown.
        for model in [
            "missing-model",
            "only-8b",
            "llama3.2:8b",
            "sus-remote-model",
            "dup",
        ] {
            assert_eq!(
                lookup_ollama_locality(&tags_url, model, None, None, false, timeout, &redactor)
                    .await,
                OllamaLocality::Unknown,
                "expected Unknown for {model}"
            );
        }

        // Failed lookups (500, invalid JSON) -> Unknown.
        for (status, body) in [
            ("500 Internal Server Error", "boom"),
            ("200 OK", "not valid json"),
        ] {
            let url = spawn_server(move |mut sock| async move {
                let _ = read_req(&mut sock).await;
                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            })
            .await;
            assert_eq!(
                lookup_ollama_locality(&url, "llama3.2", None, None, false, timeout, &redactor)
                    .await,
                OllamaLocality::Unknown,
                "expected Unknown for {status}"
            );
        }

        // 302 redirect is never followed and yields Unknown.
        let evil_hits = Arc::new(AtomicUsize::new(0));
        let eh = Arc::clone(&evil_hits);
        let evil = spawn_server(move |mut sock| {
            let eh = Arc::clone(&eh);
            async move {
                eh.fetch_add(1, Ordering::SeqCst);
                let _ = read_req(&mut sock).await;
                let _ = sock
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")
                    .await;
            }
        })
        .await;
        let redir = spawn_server(move |mut sock| {
            let evil = evil.clone();
            async move {
                let _ = read_req(&mut sock).await;
                let resp = format!(
                    "HTTP/1.1 302 Found\r\nLocation: {evil}/api/tags\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        })
        .await;
        assert_eq!(
            lookup_ollama_locality(&redir, "llama3.2", None, None, false, timeout, &redactor).await,
            OllamaLocality::Unknown
        );
        assert_eq!(evil_hits.load(Ordering::SeqCst), 0);

        // Unbound key fails closed without contacting server.
        let key_hits = Arc::new(AtomicUsize::new(0));
        let kh = Arc::clone(&key_hits);
        let guarded = spawn_server(move |mut sock| {
            let kh = Arc::clone(&kh);
            async move {
                kh.fetch_add(1, Ordering::SeqCst);
                let _ = read_req(&mut sock).await;
                let _ = sock
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 13\r\n\r\n{\"models\":[]}")
                    .await;
            }
        })
        .await;
        assert_eq!(
            lookup_ollama_locality(
                &guarded,
                "llama3.2",
                Some("fake-ollama-unbound-000"),
                None,
                false,
                timeout,
                &redactor,
            )
            .await,
            OllamaLocality::Unknown
        );
        assert_eq!(key_hits.load(Ordering::SeqCst), 0);
        // With matching bound_origin it contacts the server (missing model -> Unknown).
        let orig = KeyOrigin::parse(&guarded).expect("orig");
        assert_eq!(
            lookup_ollama_locality(
                &guarded,
                "llama3.2",
                Some("fake-ollama-bound-001"),
                Some(&orig),
                false,
                timeout,
                &redactor,
            )
            .await,
            OllamaLocality::Unknown
        );
        assert_eq!(key_hits.load(Ordering::SeqCst), 1);

        // Malformed empty tag/name rejected fail-closed.
        assert_eq!(super::canonicalize_ollama_model_name("llama3.2:"), None);
        assert_eq!(super::canonicalize_ollama_model_name(":latest"), None);
        assert_eq!(super::canonicalize_ollama_model_name("repo/"), None);

        // Slow-drip server exceeding total deadline fails closed to Unknown.
        let drip = spawn_server(|mut sock| async move {
            let _ = read_req(&mut sock).await;
            let _ = sock
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 100\r\n\r\n{")
                .await;
            for _ in 0..8 {
                tokio::time::sleep(Duration::from_millis(35)).await;
                if sock.write_all(b" ").await.is_err() {
                    break;
                }
            }
        })
        .await;
        assert_eq!(
            lookup_ollama_locality(
                &drip,
                "llama3.2",
                None,
                None,
                false,
                Duration::from_millis(120),
                &redactor,
            )
            .await,
            OllamaLocality::Unknown
        );
    }

    #[test]
    fn h12_ollama_provider_rejects_unbound_api_key() {
        let mut cfg = OllamaConfig::new("gemma4");
        cfg.api_key = Some("fake-ollama-unbound-KEY-901".to_owned());
        let err = OllamaProvider::new(cfg, SharedRedactor::new(PrivacyRedactor::new()))
            .expect_err("keyed OllamaProvider without key_bound_origin must fail closed");
        assert_eq!(err.kind, ProviderErrorKind::Auth);
        assert!(!err.message.contains("fake-ollama"));

        let bound = super::KeyOrigin::parse("https://ollama.example.com:443").expect("origin");
        for bad_url in [
            "http://127.0.0.1:11434",
            "https://ollama.example.com:8443",
            "https://ollama.example.com.evil.test",
            "https://other.example.com",
        ] {
            let mut mcfg = OllamaConfig::new("gemma4");
            mcfg.base_url = bad_url.to_owned();
            mcfg.api_key = Some("fake-ollama-bound-KEY-902".to_owned());
            mcfg.key_bound_origin = Some(bound.clone());
            let err = OllamaProvider::new(mcfg, SharedRedactor::new(PrivacyRedactor::new()))
                .expect_err("mismatched key_bound_origin must fail closed");
            assert_eq!(err.kind, ProviderErrorKind::Auth, "url `{bad_url}`");
            assert!(!err.message.contains("fake-ollama"));
        }

        let mut ok_cfg = OllamaConfig::new("gemma4");
        ok_cfg.base_url = "https://ollama.example.com".to_owned();
        ok_cfg.api_key = Some("fake-ollama-ok-KEY-903".to_owned());
        ok_cfg.key_bound_origin = Some(bound);
        assert!(OllamaProvider::new(ok_cfg, SharedRedactor::new(PrivacyRedactor::new())).is_ok());
    }
}
