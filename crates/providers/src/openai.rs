//! OpenAI Responses API streaming SSE adapter (`POST /v1/responses`).
//!
//! Verified against the official OpenAI API reference:
//! - Endpoint: `POST {base_url}/v1/responses`
//! - Body: `"store": false`, `"stream": true`, `"model"`, `"instructions"`,
//!   `"max_output_tokens"`, optional `"temperature"`, `"input"` with
//!   `input_text` and `input_image` (`data:image/jpeg;base64,...`).
//! - SSE events: `response.output_text.delta` (`delta`), `response.completed`
//!   (`response.usage.{input_tokens, output_tokens}`), `response.failed`,
//!   `response.incomplete`, `response.cancelled`, `[DONE]`.
//!
//! Safety guarantees:
//! - Always sends `"store": false`.
//! - Disables HTTP redirects (`reqwest::redirect::Policy::none()`).
//! - Registers `api_key` with [`SharedRedactor`] immediately and scrubs every
//!   [`ProviderError`] message.
//! - Enforces a per-read idle timeout on the SSE stream and immediately drops
//!   the stream/response on timeout or `ControlFlow::Break(())` so the TCP
//!   connection closes promptly.
//! - Retries at most once (`attempt = 1`) on transient pre-delta failures.

use std::fmt;
use std::ops::ControlFlow;
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use futures_util::StreamExt as _;
use helldive_privacy::SharedRedactor;
use helldive_protocol::media::MediaKind;
use helldive_protocol::traits::{
    BoxFuture, DeclaredCoordSpace, Provider, ProviderError, ProviderErrorKind, ProviderRequest,
    ProviderTiming, StreamDelta,
};
use serde_json::{Value, json};

use crate::http::{
    DEFAULT_BLIP_DELAY, DEFAULT_IDLE_TIMEOUT, DEFAULT_REQUEST_TIMEOUT, KeyOrigin,
    build_http_client, validate_base_url, validate_key_origin,
};
use crate::sse::SseParser;

/// Default OpenAI API origin.
pub const OPENAI_DEFAULT_BASE_URL: &str = "https://api.openai.com";

/// Maximum bytes read from a non-2xx HTTP error response body (bounds memory).
const MAX_ERROR_BODY_READ_BYTES: usize = 64 * 1024;

/// Maximum characters kept in a scrubbed HTTP error message after redaction.
const MAX_ERROR_MESSAGE_CHARS: usize = 2048;

/// Configuration for [`OpenAiProvider`]. `Debug` redacts `api_key`.
#[derive(Clone)]
pub struct OpenAiConfig {
    pub model: String,
    pub api_key: String,
    pub base_url: String,
    pub allow_cleartext_remote: bool,
    pub request_timeout: Duration,
    pub idle_timeout: Duration,
    pub blip_delay: Duration,
}

impl fmt::Debug for OpenAiConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenAiConfig")
            .field("model", &self.model)
            .field("api_key", &"[REDACTED]")
            .field("base_url", &self.base_url)
            .field("allow_cleartext_remote", &self.allow_cleartext_remote)
            .field("request_timeout", &self.request_timeout)
            .field("idle_timeout", &self.idle_timeout)
            .field("blip_delay", &self.blip_delay)
            .finish()
    }
}

impl OpenAiConfig {
    /// Creates a config with safe defaults and explicit model + API key.
    #[must_use]
    pub fn new(model: impl Into<String>, api_key: impl Into<String>) -> Self {
        Self {
            model: model.into(),
            api_key: api_key.into(),
            base_url: OPENAI_DEFAULT_BASE_URL.to_owned(),
            allow_cleartext_remote: false,
            request_timeout: DEFAULT_REQUEST_TIMEOUT,
            idle_timeout: DEFAULT_IDLE_TIMEOUT,
            blip_delay: DEFAULT_BLIP_DELAY,
        }
    }
}

/// Zero-SDK streaming OpenAI Responses API adapter.
pub struct OpenAiProvider {
    id: String,
    model: String,
    api_key: String,
    endpoint_url: String,
    client: reqwest::Client,
    idle_timeout: Duration,
    blip_delay: Duration,
    redactor: SharedRedactor,
}

impl fmt::Debug for OpenAiProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenAiProvider")
            .field("id", &self.id)
            .field("model", &self.model)
            .field("api_key", &"[REDACTED]")
            .field("endpoint_url", &self.endpoint_url)
            .field("idle_timeout", &self.idle_timeout)
            .finish()
    }
}

impl OpenAiProvider {
    /// Builds the provider and registers `config.api_key` with `redactor`
    /// immediately so no error message can ever leak the key. Keys are
    /// strictly bound to `https://api.openai.com:443`.
    pub fn new(config: OpenAiConfig, redactor: SharedRedactor) -> Result<Self, ProviderError> {
        let fixed_origin = KeyOrigin::parse(OPENAI_DEFAULT_BASE_URL)?;
        Self::with_bound_origin(config, fixed_origin, redactor)
    }

    #[cfg(test)]
    pub(crate) fn new_with_bound_origin_for_test(
        config: OpenAiConfig,
        bound_origin: KeyOrigin,
        redactor: SharedRedactor,
    ) -> Result<Self, ProviderError> {
        Self::with_bound_origin(config, bound_origin, redactor)
    }

    fn with_bound_origin(
        config: OpenAiConfig,
        bound_origin: KeyOrigin,
        redactor: SharedRedactor,
    ) -> Result<Self, ProviderError> {
        let api_key = config.api_key.trim().to_owned();
        // Register the trimmed key before any validation that could return an error.
        redactor.remember_secret(&api_key);

        let model = config.model.trim();
        if model.is_empty() {
            return Err(scrub_error(
                &redactor,
                ProviderErrorKind::Other,
                "OpenAI model ID must not be empty",
            ));
        }
        if api_key.is_empty() {
            return Err(scrub_error(
                &redactor,
                ProviderErrorKind::Auth,
                "OpenAI API key must not be empty",
            ));
        }

        let base_url = validate_base_url(&config.base_url, config.allow_cleartext_remote)
            .map_err(|e| scrub_error(&redactor, e.kind, &e.message))?;
        validate_key_origin(&base_url, true, Some(&bound_origin))
            .map_err(|e| scrub_error(&redactor, e.kind, &e.message))?;
        let client = build_http_client(&base_url, config.request_timeout)
            .map_err(|e| scrub_error(&redactor, e.kind, &e.message))?;

        Ok(Self {
            id: format!("openai:{model}"),
            model: model.to_owned(),
            api_key,
            endpoint_url: format!("{base_url}/v1/responses"),
            client,
            idle_timeout: config.idle_timeout,
            blip_delay: config.blip_delay,
            redactor,
        })
    }

    fn build_request_body(&self, req: &ProviderRequest) -> Value {
        let mut content = Vec::with_capacity(1 + req.frames.len());
        content.push(json!({
            "type": "input_text",
            "text": req.prompt,
        }));

        for frame in &req.frames {
            if frame.header.kind == MediaKind::ScreenFrame {
                let encoded = BASE64_STANDARD.encode(&frame.payload);
                content.push(json!({
                    "type": "input_image",
                    "image_url": format!("data:image/jpeg;base64,{encoded}"),
                    "detail": "auto",
                }));
            }
        }

        let mut body = json!({
            "model": self.model,
            "store": false,
            "stream": true,
            "input": [{
                "role": "user",
                "content": content,
            }],
        });

        if !req.system.is_empty() {
            body["instructions"] = json!(req.system);
        }
        if req.max_tokens > 0 {
            body["max_output_tokens"] = json!(req.max_tokens);
        }
        if let Some(temp) = req.temperature
            && temp.is_finite()
        {
            body["temperature"] = json!(temp);
        }

        body
    }

    async fn run_single_attempt(
        &self,
        body: &Value,
        attempt: u32,
        started: Instant,
        on_delta: &mut (dyn FnMut(StreamDelta) -> ControlFlow<()> + Send),
    ) -> Result<(ProviderTiming, bool), (ProviderError, bool)> {
        let body_bytes = serde_json::to_vec(body).map_err(|e| {
            (
                scrub_error(&self.redactor, ProviderErrorKind::Other, &e.to_string()),
                false,
            )
        })?;

        let response = self
            .client
            .post(&self.endpoint_url)
            .bearer_auth(&self.api_key)
            .header("content-type", "application/json")
            .header("accept", "text/event-stream")
            .body(body_bytes)
            .send()
            .await
            .map_err(|e| {
                let kind = if e.is_timeout() {
                    ProviderErrorKind::Timeout
                } else {
                    ProviderErrorKind::Network
                };
                (
                    scrub_error(&self.redactor, kind, &format!("OpenAI request failed: {e}")),
                    matches!(kind, ProviderErrorKind::Network),
                )
            })?;

        let status = response.status();
        if !status.is_success() {
            let err_body =
                read_and_redact_error_body(response, self.idle_timeout, &self.redactor).await;
            let (kind, retryable) = classify_http_status(status.as_u16());
            let detail = if err_body.is_empty() {
                format!("HTTP {}", status.as_u16())
            } else {
                format!("HTTP {}: {err_body}", status.as_u16())
            };
            // `err_body` is already redacted before truncation; `ProviderError`
            // keeps that exact scrubbed message.
            return Err((
                ProviderError {
                    kind,
                    message: detail,
                },
                retryable,
            ));
        }

        let mut bytes_stream = response.bytes_stream();
        let mut parser = SseParser::new();
        let mut offset = 0usize;
        let mut ttft_ms: Option<f64> = None;
        let mut input_tokens: Option<u64> = None;
        let mut output_tokens: Option<u64> = None;
        let mut broke_early = false;
        let mut saw_completed = false;

        let mut stream_err: Option<(ProviderError, bool)> = None;
        let mut hit_done = false;

        'stream: loop {
            let next_item = tokio::time::timeout(self.idle_timeout, bytes_stream.next()).await;
            let chunk = match next_item {
                Err(_) => {
                    stream_err = Some((
                        scrub_error(
                            &self.redactor,
                            ProviderErrorKind::Timeout,
                            "OpenAI stream idle timeout exceeded",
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
                            &format!("OpenAI stream read failed: {e}"),
                        ),
                        offset == 0,
                    ));
                    break 'stream;
                }
                Ok(Some(Ok(bytes))) => bytes,
            };

            let events = parser.push_chunk(&chunk);
            for ev_res in events {
                let ev = match ev_res {
                    Ok(ev) => ev,
                    Err(e) => {
                        stream_err = Some((
                            scrub_error(
                                &self.redactor,
                                ProviderErrorKind::BadResponse,
                                &e.to_string(),
                            ),
                            false,
                        ));
                        break 'stream;
                    }
                };

                match self.handle_sse_event(
                    ev.event.as_deref(),
                    &ev.data,
                    attempt,
                    started,
                    &mut offset,
                    &mut ttft_ms,
                    &mut input_tokens,
                    &mut output_tokens,
                    on_delta,
                ) {
                    Ok(EventAction::Continue) => {}
                    Ok(EventAction::Completed) => {
                        saw_completed = true;
                        break 'stream;
                    }
                    Ok(EventAction::DoneMarker) => {
                        hit_done = true;
                        break 'stream;
                    }
                    Ok(EventAction::BreakEarly) => {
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

        // Explicitly drop the HTTP body stream immediately so the underlying
        // TCP connection closes on timeout, error, completion, or early break.
        drop(bytes_stream);

        if let Some((err, retryable)) = stream_err {
            // Never retry once any delta has been emitted.
            return Err((err, retryable && offset == 0));
        }

        if broke_early {
            return Ok((
                ProviderTiming {
                    ttft_ms,
                    total_ms: started.elapsed().as_secs_f64() * 1000.0,
                    input_tokens,
                    output_tokens,
                },
                true,
            ));
        }

        if !saw_completed && !hit_done {
            for ev_res in parser.finish() {
                let ev = ev_res.map_err(|e| {
                    (
                        scrub_error(
                            &self.redactor,
                            ProviderErrorKind::BadResponse,
                            &e.to_string(),
                        ),
                        false,
                    )
                })?;
                match self.handle_sse_event(
                    ev.event.as_deref(),
                    &ev.data,
                    attempt,
                    started,
                    &mut offset,
                    &mut ttft_ms,
                    &mut input_tokens,
                    &mut output_tokens,
                    on_delta,
                ) {
                    Ok(EventAction::Continue) => {}
                    Ok(EventAction::Completed) => {
                        saw_completed = true;
                        break;
                    }
                    Ok(EventAction::DoneMarker) => break,
                    Ok(EventAction::BreakEarly) => {
                        broke_early = true;
                        break;
                    }
                    Err(err) => return Err((err, false)),
                }
            }
        }

        if broke_early {
            return Ok((
                ProviderTiming {
                    ttft_ms,
                    total_ms: started.elapsed().as_secs_f64() * 1000.0,
                    input_tokens,
                    output_tokens,
                },
                true,
            ));
        }

        if !saw_completed {
            // EOF or `[DONE]` without `response.completed` is always an error
            // and must never retry once any delta was emitted.
            return Err((
                scrub_error(
                    &self.redactor,
                    ProviderErrorKind::BadResponse,
                    "OpenAI stream ended without response.completed",
                ),
                false,
            ));
        }

        finish_timing(
            offset,
            ttft_ms,
            started,
            input_tokens,
            output_tokens,
            &self.redactor,
        )
        .map(|t| (t, false))
        .map_err(|e| (e, false))
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_sse_event(
        &self,
        event_name: Option<&str>,
        data: &str,
        attempt: u32,
        started: Instant,
        offset: &mut usize,
        ttft_ms: &mut Option<f64>,
        input_tokens: &mut Option<u64>,
        output_tokens: &mut Option<u64>,
        on_delta: &mut (dyn FnMut(StreamDelta) -> ControlFlow<()> + Send),
    ) -> Result<EventAction, ProviderError> {
        let trimmed = data.trim();
        if trimmed.is_empty() {
            return Ok(EventAction::Continue);
        }
        if trimmed == "[DONE]" {
            return Ok(EventAction::DoneMarker);
        }

        let val: Value = serde_json::from_str(trimmed).map_err(|e| {
            scrub_error(
                &self.redactor,
                ProviderErrorKind::BadResponse,
                &format!("invalid JSON in OpenAI SSE event: {e}"),
            )
        })?;

        let ev_type = val
            .get("type")
            .and_then(Value::as_str)
            .or(event_name)
            .unwrap_or("");

        match ev_type {
            "response.output_text.delta" => {
                let Some(delta) = val.get("delta").and_then(Value::as_str) else {
                    return Ok(EventAction::Continue);
                };
                if delta.is_empty() {
                    return Ok(EventAction::Continue);
                }
                if ttft_ms.is_none() {
                    *ttft_ms = Some(started.elapsed().as_secs_f64() * 1000.0);
                }
                let flow = on_delta(StreamDelta {
                    text: delta.to_owned(),
                    offset: *offset,
                    attempt,
                });
                *offset = offset.saturating_add(delta.len());
                if matches!(flow, ControlFlow::Break(())) {
                    return Ok(EventAction::BreakEarly);
                }
            }
            "response.completed" => {
                if let Some(usage) = val.get("response").and_then(|r| r.get("usage")) {
                    *input_tokens = usage.get("input_tokens").and_then(Value::as_u64);
                    *output_tokens = usage.get("output_tokens").and_then(Value::as_u64);
                }
                return Ok(EventAction::Completed);
            }
            "response.failed" => {
                let msg = val
                    .get("response")
                    .and_then(|r| r.get("error"))
                    .and_then(|e| e.get("message"))
                    .and_then(Value::as_str)
                    .unwrap_or("OpenAI response failed");
                return Err(scrub_error(&self.redactor, ProviderErrorKind::Other, msg));
            }
            "response.incomplete" => {
                return Err(scrub_error(
                    &self.redactor,
                    ProviderErrorKind::BadResponse,
                    "OpenAI response ended incomplete",
                ));
            }
            "response.cancelled" => {
                return Err(scrub_error(
                    &self.redactor,
                    ProviderErrorKind::Cancelled,
                    "OpenAI response was cancelled",
                ));
            }
            "error" => {
                let msg = val
                    .get("error")
                    .and_then(|e| e.get("message"))
                    .and_then(Value::as_str)
                    .or_else(|| val.get("message").and_then(Value::as_str))
                    .unwrap_or("OpenAI stream error");
                return Err(scrub_error(&self.redactor, ProviderErrorKind::Other, msg));
            }
            _ => {}
        }

        Ok(EventAction::Continue)
    }
}

impl Provider for OpenAiProvider {
    fn id(&self) -> &str {
        &self.id
    }

    fn coordinate_space(&self) -> DeclaredCoordSpace {
        DeclaredCoordSpace::Pixels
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
                Ok((timing, _broke)) => Ok(timing),
                Err((_err, true)) => {
                    tokio::time::sleep(self.blip_delay).await;
                    self.run_single_attempt(&body, 1, started, on_delta)
                        .await
                        .map(|(timing, _broke)| timing)
                        .map_err(|(err, _)| err)
                }
                Err((err, false)) => Err(err),
            }
        })
    }
}

enum EventAction {
    Continue,
    Completed,
    DoneMarker,
    BreakEarly,
}

fn finish_timing(
    offset: usize,
    ttft_ms: Option<f64>,
    started: Instant,
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    redactor: &SharedRedactor,
) -> Result<ProviderTiming, ProviderError> {
    if offset == 0 {
        return Err(scrub_error(
            redactor,
            ProviderErrorKind::EmptyReply,
            "OpenAI stream returned empty reply",
        ));
    }
    Ok(ProviderTiming {
        ttft_ms,
        total_ms: started.elapsed().as_secs_f64() * 1000.0,
        input_tokens,
        output_tokens,
    })
}

fn classify_http_status(code: u16) -> (ProviderErrorKind, bool) {
    match code {
        401 | 403 => (ProviderErrorKind::Auth, false),
        429 => (ProviderErrorKind::RateLimit, true),
        300..=399 => (ProviderErrorKind::BadResponse, false),
        500..=599 => (ProviderErrorKind::Network, true),
        _ => (ProviderErrorKind::BadResponse, false),
    }
}

async fn read_and_redact_error_body(
    response: reqwest::Response,
    timeout: Duration,
    redactor: &SharedRedactor,
) -> String {
    let mut stream = response.bytes_stream();
    let mut buf = Vec::new();

    while buf.len() < MAX_ERROR_BODY_READ_BYTES {
        match tokio::time::timeout(timeout, stream.next()).await {
            Ok(Some(Ok(chunk))) => {
                let remaining = MAX_ERROR_BODY_READ_BYTES - buf.len();
                let take = chunk.len().min(remaining);
                buf.extend_from_slice(&chunk[..take]);
                if take < chunk.len() {
                    break;
                }
            }
            _ => break,
        }
    }
    drop(stream);

    // Redact the full bounded body FIRST so a secret straddling the display
    // truncation boundary is fully scrubbed before truncating.
    let raw = String::from_utf8_lossy(&buf);
    let scrubbed = redactor.scrub_for_storage(raw.trim());
    truncate_chars(&scrubbed, MAX_ERROR_MESSAGE_CHARS)
}

fn truncate_chars(input: &str, max_chars: usize) -> String {
    let mut chars = input.char_indices();
    let Some((byte_idx, _)) = chars.nth(max_chars) else {
        return input.to_owned();
    };
    let mut end = byte_idx;
    // Avoid slicing through a `[REDACTED_SECRET]` placeholder.
    let placeholder = helldive_privacy::SECRET_PLACEHOLDER;
    if let Some(pos) = input[..end].rfind('[')
        && pos + placeholder.len() > end
        && input[pos..].starts_with(placeholder)
    {
        end = pos;
    }
    format!("{}...", &input[..end])
}

fn scrub_error(redactor: &SharedRedactor, kind: ProviderErrorKind, raw: &str) -> ProviderError {
    ProviderError {
        kind,
        message: redactor.scrub_for_storage(raw),
    }
}

#[cfg(test)]
mod tests {
    use std::ops::ControlFlow;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use helldive_privacy::{PrivacyRedactor, SharedRedactor};
    use helldive_protocol::media::{MediaFrame, MediaHeader, MediaKind};
    use helldive_protocol::traits::{Provider, ProviderErrorKind, ProviderRequest, StreamDelta};
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    use tokio::net::TcpListener;
    use tokio::sync::oneshot;

    use super::{OpenAiConfig, OpenAiProvider};
    use crate::http::KeyOrigin;

    fn test_provider(cfg: OpenAiConfig, redactor: SharedRedactor) -> OpenAiProvider {
        let origin = KeyOrigin::parse(&cfg.base_url).expect("test origin");
        OpenAiProvider::new_with_bound_origin_for_test(cfg, origin, redactor).expect("provider ok")
    }

    fn make_req(with_frame: bool) -> ProviderRequest {
        let frames = if with_frame {
            vec![MediaFrame::new(
                MediaHeader::new(MediaKind::ScreenFrame, 1.0, 1).expect("valid header"),
                vec![0xFF, 0xD8, 0xFF],
            )]
        } else {
            Vec::new()
        };
        ProviderRequest {
            system: "Be brief.".to_owned(),
            prompt: "scroll down".to_owned(),
            frames,
            max_tokens: 200,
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
            loop {
                let Ok((socket, _)) = listener.accept().await else {
                    break;
                };
                let h = Arc::clone(&handler);
                tokio::spawn(async move {
                    h(socket).await;
                });
            }
        });
        format!("http://{addr}")
    }

    async fn read_http_request(socket: &mut tokio::net::TcpStream) -> String {
        let mut buf = Vec::new();
        let mut tmp = [0u8; 4096];
        let header_end;
        loop {
            let n = socket.read(&mut tmp).await.expect("read");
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
        let content_len = headers
            .lines()
            .find_map(|line| {
                let (k, v) = line.split_once(':')?;
                if k.eq_ignore_ascii_case("content-length") {
                    v.trim().parse::<usize>().ok()
                } else {
                    None
                }
            })
            .unwrap_or(0);
        while buf.len() < header_end + content_len {
            let n = socket.read(&mut tmp).await.expect("read body");
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&tmp[..n]);
        }
        String::from_utf8_lossy(&buf).into_owned()
    }

    #[tokio::test]
    async fn sends_store_false_streams_deltas_and_reads_usage() {
        let (tx, rx) = oneshot::channel::<String>();
        let tx = Arc::new(tokio::sync::Mutex::new(Some(tx)));

        let base_url = spawn_server(move |mut sock| {
            let tx = Arc::clone(&tx);
            async move {
                let req_str = read_http_request(&mut sock).await;
                if let Some(sender) = tx.lock().await.take() {
                    let _ = sender.send(req_str);
                }
                let body = concat!(
                    "event: response.output_text.delta\r\n",
                    "data: {\"type\":\"response.output_text.delta\",\"delta\":\"say \\\"hi\\\"\\n\"}\r\n\r\n",
                    "event: response.output_text.delta\r\n",
                    "data: {\"type\":\"response.output_text.delta\",\"delta\":\"done \\\"ok\\\"\\n\"}\r\n\r\n",
                    "event: response.completed\r\n",
                    "data: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":42,\"output_tokens\":11}}}\r\n\r\n",
                );
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        })
        .await;

        let redactor = SharedRedactor::new(PrivacyRedactor::new());
        let mut cfg = OpenAiConfig::new("test-model", "sk-test-fake-key-12345");
        cfg.base_url = base_url;
        let provider = test_provider(cfg, redactor);

        let mut deltas: Vec<StreamDelta> = Vec::new();
        let timing = provider
            .stream(&make_req(true), &mut |d| {
                deltas.push(d);
                ControlFlow::Continue(())
            })
            .await
            .expect("stream ok");

        assert_eq!(deltas.len(), 2);
        assert_eq!(deltas[0].offset, 0);
        assert_eq!(deltas[1].offset, deltas[0].text.len());
        assert_eq!(timing.input_tokens, Some(42));
        assert_eq!(timing.output_tokens, Some(11));
        assert!(timing.ttft_ms.is_some());

        let raw_req = rx.await.expect("captured request");
        assert!(raw_req.starts_with("POST /v1/responses "));
        let (_hdrs, json_body) = raw_req.split_once("\r\n\r\n").expect("body");
        let parsed: serde_json::Value = serde_json::from_str(json_body).expect("valid json");
        assert_eq!(parsed["store"], serde_json::json!(false));
        assert_eq!(parsed["stream"], serde_json::json!(true));
        assert_eq!(parsed["model"], serde_json::json!("test-model"));
        assert_eq!(parsed["instructions"], serde_json::json!("Be brief."));
        assert_eq!(
            parsed["input"][0]["content"][1]["image_url"],
            serde_json::json!("data:image/jpeg;base64,/9j/")
        );
    }

    #[tokio::test]
    async fn disables_redirects_and_scrubs_api_key_from_errors() {
        let fake_key = "fake-openai-key-super-secret-777";
        let redirect_hits = Arc::new(AtomicUsize::new(0));
        let hits_clone = Arc::clone(&redirect_hits);

        let evil_url = spawn_server(move |mut sock| {
            let hits = Arc::clone(&hits_clone);
            async move {
                hits.fetch_add(1, Ordering::SeqCst);
                let _ = read_http_request(&mut sock).await;
                let _ = sock
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")
                    .await;
            }
        })
        .await;

        let base_url = spawn_server(move |mut sock| {
            let target = format!("{evil_url}/v1/responses");
            async move {
                let _ = read_http_request(&mut sock).await;
                let resp = format!(
                    "HTTP/1.1 302 Found\r\nLocation: {target}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        })
        .await;

        let redactor = SharedRedactor::new(PrivacyRedactor::new());
        let mut cfg = OpenAiConfig::new("test-model", fake_key);
        cfg.base_url = base_url;
        let provider = test_provider(cfg, redactor.clone());
        assert!(!format!("{provider:?}").contains(fake_key));

        let err = provider
            .stream(&make_req(false), &mut |_| ControlFlow::Continue(()))
            .await
            .expect_err("redirect must fail");
        assert_eq!(err.kind, ProviderErrorKind::BadResponse);
        assert_eq!(redirect_hits.load(Ordering::SeqCst), 0);

        // Verify HTTP 401 echoing the API key is scrubbed completely.
        let auth_url = spawn_server(move |mut sock| async move {
            let _ = read_http_request(&mut sock).await;
            let body = format!(r#"{{"error":{{"message":"invalid key {fake_key}"}}}}"#);
            let resp = format!(
                "HTTP/1.1 401 Unauthorized\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = sock.write_all(resp.as_bytes()).await;
        })
        .await;

        let mut auth_cfg = OpenAiConfig::new("test-model", fake_key);
        auth_cfg.base_url = auth_url;
        let auth_provider = test_provider(auth_cfg, redactor);
        let auth_err = auth_provider
            .stream(&make_req(false), &mut |_| ControlFlow::Continue(()))
            .await
            .expect_err("401 must error");
        assert_eq!(auth_err.kind, ProviderErrorKind::Auth);
        assert!(!auth_err.message.contains(fake_key));
        assert!(auth_err.message.contains("[REDACTED_SECRET]"));
    }

    #[tokio::test]
    async fn idle_timeout_and_break_close_connection() {
        // 1) Idle timeout fires when stream stops sending and closes socket.
        let (closed_tx, closed_rx) = oneshot::channel::<()>();
        let closed_tx = Arc::new(tokio::sync::Mutex::new(Some(closed_tx)));
        let stall_url = spawn_server(move |mut sock| {
            let closed_tx = Arc::clone(&closed_tx);
            async move {
                let _ = read_http_request(&mut sock).await;
                let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n";
                let _ = sock.write_all(head.as_bytes()).await;
                let ev = "event: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"delta\":\"hi\"}\n\n";
                let chunk = format!("{:x}\r\n{ev}\r\n", ev.len());
                let _ = sock.write_all(chunk.as_bytes()).await;
                let _ = sock.flush().await;
                let mut buf = [0u8; 16];
                let _ = tokio::time::timeout(Duration::from_secs(2), sock.read(&mut buf)).await;
                if let Some(tx) = closed_tx.lock().await.take() {
                    let _ = tx.send(());
                }
            }
        })
        .await;

        let mut cfg = OpenAiConfig::new("test-model", "sk-idle-fake-key");
        cfg.base_url = stall_url;
        cfg.idle_timeout = Duration::from_millis(120);
        let provider = test_provider(cfg, SharedRedactor::new(PrivacyRedactor::new()));
        let err = provider
            .stream(&make_req(false), &mut |_| ControlFlow::Continue(()))
            .await
            .expect_err("must timeout on idle stream");
        assert_eq!(err.kind, ProviderErrorKind::Timeout);
        tokio::time::timeout(Duration::from_secs(1), closed_rx)
            .await
            .expect("server must observe closed socket")
            .expect("channel ok");

        // 2) Breaking on first delta closes the connection immediately.
        let (break_tx, break_rx) = oneshot::channel::<()>();
        let break_tx = Arc::new(tokio::sync::Mutex::new(Some(break_tx)));
        let break_url = spawn_server(move |mut sock| {
            let break_tx = Arc::clone(&break_tx);
            async move {
                let _ = read_http_request(&mut sock).await;
                let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n";
                let _ = sock.write_all(head.as_bytes()).await;
                let ev = "event: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"delta\":\"stop\"}\n\n";
                let chunk = format!("{:x}\r\n{ev}\r\n", ev.len());
                let _ = sock.write_all(chunk.as_bytes()).await;
                let _ = sock.flush().await;
                let mut buf = [0u8; 16];
                let _ = tokio::time::timeout(Duration::from_secs(2), sock.read(&mut buf)).await;
                if let Some(tx) = break_tx.lock().await.take() {
                    let _ = tx.send(());
                }
            }
        })
        .await;

        let mut bcfg = OpenAiConfig::new("test-model", "sk-break-fake-key");
        bcfg.base_url = break_url;
        bcfg.idle_timeout = Duration::from_secs(5);
        let bprovider = test_provider(bcfg, SharedRedactor::new(PrivacyRedactor::new()));
        let mut count = 0usize;
        bprovider
            .stream(&make_req(false), &mut |_| {
                count += 1;
                ControlFlow::Break(())
            })
            .await
            .expect("break ok");
        assert_eq!(count, 1);
        tokio::time::timeout(Duration::from_secs(1), break_rx)
            .await
            .expect("server must observe closed socket on break")
            .expect("channel ok");
    }

    #[tokio::test]
    async fn retries_once_before_delta_and_rejects_empty_reply() {
        let attempts = Arc::new(AtomicUsize::new(0));
        let attempts_c = Arc::clone(&attempts);
        let url = spawn_server(move |mut sock| {
            let attempts = Arc::clone(&attempts_c);
            async move {
                let _ = read_http_request(&mut sock).await;
                let n = attempts.fetch_add(1, Ordering::SeqCst);
                if n == 0 {
                    let _ = sock
                        .write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                        .await;
                } else {
                    let body = concat!(
                        "event: response.output_text.delta\r\n",
                        "data: {\"type\":\"response.output_text.delta\",\"delta\":\"ok\"}\r\n\r\n",
                        "event: response.completed\r\n",
                        "data: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":1,\"output_tokens\":1}}}\r\n\r\n",
                    );
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                }
            }
        })
        .await;

        let mut cfg = OpenAiConfig::new("test-model", "sk-retry-fake-key");
        cfg.base_url = url;
        cfg.blip_delay = Duration::from_millis(10);
        let provider = test_provider(cfg, SharedRedactor::new(PrivacyRedactor::new()));
        let mut seen = Vec::new();
        provider
            .stream(&make_req(false), &mut |d| {
                seen.push(d);
                ControlFlow::Continue(())
            })
            .await
            .expect("retry succeeds");
        assert_eq!(attempts.load(Ordering::SeqCst), 2);
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].attempt, 1);

        let empty_url = spawn_server(|mut sock| async move {
            let _ = read_http_request(&mut sock).await;
            let body = "event: response.completed\r\ndata: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":1,\"output_tokens\":0}}}\r\n\r\n";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = sock.write_all(resp.as_bytes()).await;
        })
        .await;
        let mut ecfg = OpenAiConfig::new("test-model", "sk-empty-fake-key");
        ecfg.base_url = empty_url;
        let eprovider = test_provider(ecfg, SharedRedactor::new(PrivacyRedactor::new()));
        let err = eprovider
            .stream(&make_req(false), &mut |_| ControlFlow::Continue(()))
            .await
            .expect_err("empty must fail");
        assert_eq!(err.kind, ProviderErrorKind::EmptyReply);
    }

    #[tokio::test]
    async fn truncated_stream_without_completed_errors_and_does_not_retry() {
        // Test both EOF and `[DONE]` without `response.completed`.
        for suffix in ["", "data: [DONE]\r\n\r\n"] {
            let hits = Arc::new(AtomicUsize::new(0));
            let hits_c = Arc::clone(&hits);
            let suffix_owned = suffix.to_owned();
            let url = spawn_server(move |mut sock| {
                let hits = Arc::clone(&hits_c);
                let suffix = suffix_owned.clone();
                async move {
                    hits.fetch_add(1, Ordering::SeqCst);
                    let _ = read_http_request(&mut sock).await;
                    let body = format!(
                        "event: response.output_text.delta\r\ndata: {{\"type\":\"response.output_text.delta\",\"delta\":\"partial\"}}\r\n\r\n{suffix}"
                    );
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                }
            })
            .await;

            let mut cfg = OpenAiConfig::new("test-model", "sk-trunc-fake-key");
            cfg.base_url = url;
            let provider = test_provider(cfg, SharedRedactor::new(PrivacyRedactor::new()));
            let mut seen = Vec::new();
            let err = provider
                .stream(&make_req(false), &mut |d| {
                    seen.push(d);
                    ControlFlow::Continue(())
                })
                .await
                .expect_err("stream without response.completed must error");
            assert_eq!(err.kind, ProviderErrorKind::BadResponse);
            assert_eq!(seen.len(), 1);
            assert_eq!(hits.load(Ordering::SeqCst), 1, "must not retry after delta");
        }
    }

    #[tokio::test]
    async fn error_body_redacts_key_straddling_truncation_cut_and_caps_read() {
        let fake_key = "fake-straddle-secret-KEY-987654";
        let prefix = "x".repeat(super::MAX_ERROR_MESSAGE_CHARS - 8);
        let tail = "y".repeat(100_000); // exceeds MAX_ERROR_BODY_READ_BYTES
        let body = format!("{prefix}{fake_key}{tail}");

        let url = spawn_server(move |mut sock| {
            let body = body.clone();
            async move {
                let _ = read_http_request(&mut sock).await;
                let resp = format!(
                    "HTTP/1.1 500 Internal Server Error\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        })
        .await;

        let mut cfg = OpenAiConfig::new("test-model", fake_key);
        cfg.base_url = url;
        cfg.blip_delay = Duration::from_millis(5);
        let provider = test_provider(cfg, SharedRedactor::new(PrivacyRedactor::new()));
        let err = provider
            .stream(&make_req(false), &mut |_| ControlFlow::Continue(()))
            .await
            .expect_err("500 must error");

        assert!(!err.message.contains("fake-straddle"));
        assert!(!err.message.contains("KEY-987654"));
        assert!(!err.message.contains(fake_key));
        assert!(err.message.len() <= super::MAX_ERROR_MESSAGE_CHARS + 32);
    }

    #[test]
    fn public_new_binds_key_to_official_openai_origin() {
        let redactor = SharedRedactor::new(PrivacyRedactor::new());
        for bad_url in [
            "https://api.openai.com.evil.test",
            "https://api.openai.com:8443",
            "http://api.openai.com",
            "http://127.0.0.1:8080",
            "https://evil.test",
        ] {
            let mut cfg = OpenAiConfig::new("test-model", "sk-fake-openai-origin-000");
            cfg.base_url = bad_url.to_owned();
            cfg.allow_cleartext_remote = true;
            assert!(
                OpenAiProvider::new(cfg, redactor.clone()).is_err(),
                "expected origin rejection for {bad_url}"
            );
        }

        let mut ok_cfg = OpenAiConfig::new("test-model", "sk-fake-openai-origin-001");
        ok_cfg.base_url = "https://api.openai.com:443".to_owned();
        assert!(OpenAiProvider::new(ok_cfg, redactor).is_ok());
    }

    #[test]
    fn trims_and_registers_trimmed_api_key_in_redactor() {
        let redactor = SharedRedactor::new(PrivacyRedactor::new());
        let cfg = OpenAiConfig::new("test-model", "  fake-padded-secret-42  ");
        let _provider = OpenAiProvider::new(cfg, redactor.clone()).expect("ok");
        assert_eq!(
            redactor.scrub_for_storage("echo fake-padded-secret-42"),
            format!("echo {}", helldive_privacy::SECRET_PLACEHOLDER)
        );
    }
}
