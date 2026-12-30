//! Anthropic Messages API streaming SSE adapter (`POST /v1/messages`).
//!
//! Verified against the official Anthropic / Claude API documentation:
//! - Headers: `x-api-key: <key>`, `anthropic-version: 2023-06-01`,
//!   `content-type: application/json`, `accept: text/event-stream`.
//!   Key is sent only in headers, never in the URL.
//! - Body: `model`, `max_tokens`, `stream: true`, optional `system`,
//!   `temperature`, `messages` with raw base64 `image` blocks
//!   (`source.type = "base64"`, `media_type = "image/jpeg"`) and `text`.
//!   **Data retention note:** Anthropic Messages API has no per-request
//!   `"store": false` body field; Zero Data Retention (ZDR) is configured at
//!   the organization/account level.
//! - Completion signal: requires `message_stop` **and**
//!   `message_delta.delta.stop_reason` in `["end_turn", "stop_sequence"]`.
//!   `max_tokens`, `refusal`, missing `stop_reason`, or EOF without
//!   `message_stop` all fail as errors (no retry after any emitted delta).

use std::fmt;
use std::ops::ControlFlow;
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use helldive_privacy::SharedRedactor;
use helldive_protocol::media::MediaKind;
use helldive_protocol::traits::{
    BoxFuture, DeclaredCoordSpace, Provider, ProviderError, ProviderErrorKind, ProviderRequest,
    ProviderTiming, StreamDelta,
};
use serde_json::{Value, json};

use crate::http::{
    DEFAULT_BLIP_DELAY, DEFAULT_IDLE_TIMEOUT, DEFAULT_REQUEST_TIMEOUT, KeyOrigin, StreamAction,
    build_http_client, drive_sse_stream, finish_timing, scrub_error, send_checked_request,
    validate_base_url, validate_key_origin,
};

/// Default Anthropic API origin.
pub const ANTHROPIC_DEFAULT_BASE_URL: &str = "https://api.anthropic.com";

/// Default `anthropic-version` request header.
pub const ANTHROPIC_DEFAULT_VERSION: &str = "2023-06-01";

/// Configuration for [`AnthropicProvider`]. `Debug` redacts `api_key`.
#[derive(Clone)]
pub struct AnthropicConfig {
    pub model: String,
    pub api_key: String,
    pub base_url: String,
    pub api_version: String,
    pub allow_cleartext_remote: bool,
    pub request_timeout: Duration,
    pub idle_timeout: Duration,
    pub blip_delay: Duration,
}

impl fmt::Debug for AnthropicConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AnthropicConfig")
            .field("model", &self.model)
            .field("api_key", &"[REDACTED]")
            .field("base_url", &self.base_url)
            .field("api_version", &self.api_version)
            .field("allow_cleartext_remote", &self.allow_cleartext_remote)
            .field("request_timeout", &self.request_timeout)
            .field("idle_timeout", &self.idle_timeout)
            .field("blip_delay", &self.blip_delay)
            .finish()
    }
}

impl AnthropicConfig {
    #[must_use]
    pub fn new(model: impl Into<String>, api_key: impl Into<String>) -> Self {
        Self {
            model: model.into(),
            api_key: api_key.into(),
            base_url: ANTHROPIC_DEFAULT_BASE_URL.to_owned(),
            api_version: ANTHROPIC_DEFAULT_VERSION.to_owned(),
            allow_cleartext_remote: false,
            request_timeout: DEFAULT_REQUEST_TIMEOUT,
            idle_timeout: DEFAULT_IDLE_TIMEOUT,
            blip_delay: DEFAULT_BLIP_DELAY,
        }
    }
}

/// Zero-SDK streaming Anthropic Messages API adapter.
pub struct AnthropicProvider {
    id: String,
    model: String,
    api_key: String,
    api_version: String,
    endpoint_url: String,
    client: reqwest::Client,
    idle_timeout: Duration,
    blip_delay: Duration,
    redactor: SharedRedactor,
}

impl fmt::Debug for AnthropicProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AnthropicProvider")
            .field("id", &self.id)
            .field("model", &self.model)
            .field("api_key", &"[REDACTED]")
            .field("api_version", &self.api_version)
            .field("endpoint_url", &self.endpoint_url)
            .field("idle_timeout", &self.idle_timeout)
            .finish()
    }
}

impl AnthropicProvider {
    /// Constructs an Anthropic provider whose API key is strictly bound to
    /// `https://api.anthropic.com:443`.
    pub fn new(config: AnthropicConfig, redactor: SharedRedactor) -> Result<Self, ProviderError> {
        let fixed_origin = KeyOrigin::parse(ANTHROPIC_DEFAULT_BASE_URL)?;
        Self::with_bound_origin(config, fixed_origin, redactor)
    }

    #[cfg(test)]
    pub(crate) fn new_with_bound_origin_for_test(
        config: AnthropicConfig,
        bound_origin: KeyOrigin,
        redactor: SharedRedactor,
    ) -> Result<Self, ProviderError> {
        Self::with_bound_origin(config, bound_origin, redactor)
    }

    fn with_bound_origin(
        config: AnthropicConfig,
        bound_origin: KeyOrigin,
        redactor: SharedRedactor,
    ) -> Result<Self, ProviderError> {
        let api_key = config.api_key.trim().to_owned();
        redactor.remember_secret(&api_key);

        let model = config.model.trim();
        if model.is_empty() {
            return Err(scrub_error(
                &redactor,
                ProviderErrorKind::Other,
                "Anthropic model ID must not be empty",
            ));
        }
        if api_key.is_empty() {
            return Err(scrub_error(
                &redactor,
                ProviderErrorKind::Auth,
                "Anthropic API key must not be empty",
            ));
        }
        let api_version = config.api_version.trim();
        if api_version.is_empty() {
            return Err(scrub_error(
                &redactor,
                ProviderErrorKind::Other,
                "Anthropic API version header must not be empty",
            ));
        }

        let base_url = validate_base_url(&config.base_url, config.allow_cleartext_remote)
            .map_err(|e| scrub_error(&redactor, e.kind, &e.message))?;
        validate_key_origin(&base_url, true, Some(&bound_origin))
            .map_err(|e| scrub_error(&redactor, e.kind, &e.message))?;
        let client = build_http_client(&base_url, config.request_timeout)
            .map_err(|e| scrub_error(&redactor, e.kind, &e.message))?;

        Ok(Self {
            id: format!("anthropic:{model}"),
            model: model.to_owned(),
            api_key,
            api_version: api_version.to_owned(),
            endpoint_url: format!("{base_url}/v1/messages"),
            client,
            idle_timeout: config.idle_timeout,
            blip_delay: config.blip_delay,
            redactor,
        })
    }

    fn build_request_body(&self, req: &ProviderRequest) -> Value {
        let mut content = Vec::with_capacity(1 + req.frames.len());
        for frame in &req.frames {
            if frame.header.kind == MediaKind::ScreenFrame {
                content.push(json!({
                    "type": "image",
                    "source": {
                        "type": "base64",
                        "media_type": "image/jpeg",
                        "data": BASE64_STANDARD.encode(&frame.payload),
                    },
                }));
            }
        }
        content.push(json!({
            "type": "text",
            "text": req.prompt,
        }));

        let max_tokens = if req.max_tokens > 0 {
            req.max_tokens
        } else {
            1024
        };
        let mut body = json!({
            "model": self.model,
            "max_tokens": max_tokens,
            "stream": true,
            "messages": [{
                "role": "user",
                "content": content,
            }],
        });

        if !req.system.is_empty() {
            body["system"] = json!(req.system);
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
    ) -> Result<ProviderTiming, (ProviderError, bool)> {
        let body_bytes = serde_json::to_vec(body).map_err(|e| {
            (
                scrub_error(&self.redactor, ProviderErrorKind::Other, &e.to_string()),
                false,
            )
        })?;

        let req_builder = self
            .client
            .post(&self.endpoint_url)
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", &self.api_version)
            .header("content-type", "application/json")
            .header("accept", "text/event-stream")
            .body(body_bytes);

        let response =
            send_checked_request(req_builder, "Anthropic", self.idle_timeout, &self.redactor)
                .await?;

        let mut offset = 0usize;
        let mut ttft_ms: Option<f64> = None;
        let mut input_tokens: Option<u64> = None;
        let mut output_tokens: Option<u64> = None;
        let mut stop_reason: Option<String> = None;
        let mut saw_message_stop = false;

        let broke_early = drive_sse_stream(
            response,
            "Anthropic",
            self.idle_timeout,
            &self.redactor,
            &mut offset,
            |event_name, data, cur_offset| {
                let trimmed = data.trim();
                if trimmed.is_empty() {
                    return Ok(StreamAction::Continue);
                }
                let val: Value = serde_json::from_str(trimmed).map_err(|e| {
                    scrub_error(
                        &self.redactor,
                        ProviderErrorKind::BadResponse,
                        &format!("invalid JSON in Anthropic SSE event: {e}"),
                    )
                })?;
                let ev_type = val
                    .get("type")
                    .and_then(Value::as_str)
                    .or(event_name)
                    .unwrap_or("");

                match ev_type {
                    "message_start" => {
                        input_tokens = val
                            .get("message")
                            .and_then(|m| m.get("usage"))
                            .and_then(|u| u.get("input_tokens"))
                            .and_then(Value::as_u64);
                    }
                    "content_block_delta" => {
                        let delta = val.get("delta");
                        if delta.and_then(|d| d.get("type")).and_then(Value::as_str)
                            == Some("text_delta")
                            && let Some(text) =
                                delta.and_then(|d| d.get("text")).and_then(Value::as_str)
                            && !text.is_empty()
                        {
                            if ttft_ms.is_none() {
                                ttft_ms = Some(started.elapsed().as_secs_f64() * 1000.0);
                            }
                            let flow = on_delta(StreamDelta {
                                text: text.to_owned(),
                                offset: *cur_offset,
                                attempt,
                            });
                            *cur_offset = cur_offset.saturating_add(text.len());
                            if matches!(flow, ControlFlow::Break(())) {
                                return Ok(StreamAction::BreakEarly);
                            }
                        }
                    }
                    "message_delta" => {
                        if let Some(reason) = val
                            .get("delta")
                            .and_then(|d| d.get("stop_reason"))
                            .and_then(Value::as_str)
                        {
                            stop_reason = Some(reason.to_owned());
                        }
                        if let Some(out) = val
                            .get("usage")
                            .and_then(|u| u.get("output_tokens"))
                            .and_then(Value::as_u64)
                        {
                            output_tokens = Some(out);
                        }
                    }
                    "message_stop" => {
                        saw_message_stop = true;
                        return Ok(StreamAction::EndStream);
                    }
                    "error" => {
                        let msg = val
                            .get("error")
                            .and_then(|e| e.get("message"))
                            .and_then(Value::as_str)
                            .unwrap_or("Anthropic stream error");
                        return Err(scrub_error(&self.redactor, ProviderErrorKind::Other, msg));
                    }
                    _ => {}
                }
                Ok(StreamAction::Continue)
            },
        )
        .await?;

        if broke_early {
            return Ok(ProviderTiming {
                ttft_ms,
                total_ms: started.elapsed().as_secs_f64() * 1000.0,
                input_tokens,
                output_tokens,
            });
        }

        if !saw_message_stop {
            return Err((
                scrub_error(
                    &self.redactor,
                    ProviderErrorKind::BadResponse,
                    "Anthropic stream ended without message_stop",
                ),
                false,
            ));
        }

        match stop_reason.as_deref() {
            Some("end_turn" | "stop_sequence") => finish_timing(
                "Anthropic",
                offset,
                ttft_ms,
                started,
                input_tokens,
                output_tokens,
                &self.redactor,
            )
            .map_err(|e| (e, false)),
            Some("max_tokens") => Err((
                scrub_error(
                    &self.redactor,
                    ProviderErrorKind::BadResponse,
                    "Anthropic response stopped by max_tokens limit",
                ),
                false,
            )),
            Some("refusal") => Err((
                scrub_error(
                    &self.redactor,
                    ProviderErrorKind::Cancelled,
                    "Anthropic response stopped by safety refusal",
                ),
                false,
            )),
            Some(other) => Err((
                scrub_error(
                    &self.redactor,
                    ProviderErrorKind::BadResponse,
                    &format!("Anthropic response ended with non-final stop_reason: {other}"),
                ),
                false,
            )),
            None => Err((
                scrub_error(
                    &self.redactor,
                    ProviderErrorKind::BadResponse,
                    "Anthropic stream missing stop_reason",
                ),
                false,
            )),
        }
    }
}

impl Provider for AnthropicProvider {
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

    use super::{AnthropicConfig, AnthropicProvider};
    use crate::http::KeyOrigin;

    fn test_provider(cfg: AnthropicConfig, redactor: SharedRedactor) -> AnthropicProvider {
        let origin = KeyOrigin::parse(&cfg.base_url).expect("test origin");
        AnthropicProvider::new_with_bound_origin_for_test(cfg, origin, redactor).expect("ok")
    }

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
    async fn streams_end_turn_with_header_auth_and_raw_base64_image() {
        let fake_key = "sk-ant-fake-header-key-123456";
        let (tx, rx) = oneshot::channel::<String>();
        let tx = Arc::new(tokio::sync::Mutex::new(Some(tx)));
        let url = spawn_server(move |mut sock| {
            let tx = Arc::clone(&tx);
            async move {
                let req = read_req(&mut sock).await;
                if let Some(s) = tx.lock().await.take() {
                    let _ = s.send(req);
                }
                let body = concat!(
                    "event: message_start\r\n",
                    "data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":30}}}\r\n\r\n",
                    "event: content_block_delta\r\n",
                    "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"done \\\"ok\\\"\\n\"}}\r\n\r\n",
                    "event: message_delta\r\n",
                    "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":7}}\r\n\r\n",
                    "event: message_stop\r\n",
                    "data: {\"type\":\"message_stop\"}\r\n\r\n",
                );
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        })
        .await;

        let mut cfg = AnthropicConfig::new("claude-test", fake_key);
        cfg.base_url = url;
        let provider = test_provider(cfg, SharedRedactor::new(PrivacyRedactor::new()));
        assert!(!format!("{provider:?}").contains(fake_key));

        let mut deltas: Vec<StreamDelta> = Vec::new();
        let timing = provider
            .stream(&make_req(), &mut |d| {
                deltas.push(d);
                ControlFlow::Continue(())
            })
            .await
            .expect("ok");
        assert_eq!(deltas.len(), 1);
        assert_eq!(timing.input_tokens, Some(30));
        assert_eq!(timing.output_tokens, Some(7));

        let raw = rx.await.expect("req");
        let (hdrs, body) = raw.split_once("\r\n\r\n").expect("split");
        let request_line = hdrs.lines().next().expect("line");
        assert!(request_line.starts_with("POST /v1/messages "));
        assert!(!request_line.contains(fake_key));
        assert!(
            hdrs.to_ascii_lowercase()
                .contains(&format!("x-api-key: {}", fake_key.to_ascii_lowercase()))
        );
        assert!(
            hdrs.to_ascii_lowercase()
                .contains("anthropic-version: 2023-06-01")
        );
        let json: serde_json::Value = serde_json::from_str(body).expect("json");
        assert_eq!(json["messages"][0]["content"][0]["source"]["data"], "/9j/");
    }

    #[tokio::test]
    async fn rejects_truncation_max_tokens_refusal_redirect_and_scrubs_key() {
        // 1) Truncated stream without message_stop errors and does not retry.
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_c = Arc::clone(&hits);
        let trunc_url = spawn_server(move |mut sock| {
            let hits = Arc::clone(&hits_c);
            async move {
                hits.fetch_add(1, Ordering::SeqCst);
                let _ = read_req(&mut sock).await;
                let body = "event: content_block_delta\r\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"part\"}}\r\n\r\n";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        })
        .await;
        let mut cfg = AnthropicConfig::new("claude-test", "sk-ant-trunc-fake-0001");
        cfg.base_url = trunc_url;
        let p = test_provider(cfg, SharedRedactor::new(PrivacyRedactor::new()));
        let err = p
            .stream(&make_req(), &mut |_| ControlFlow::Continue(()))
            .await
            .expect_err("truncated must fail");
        assert_eq!(err.kind, ProviderErrorKind::BadResponse);
        assert_eq!(hits.load(Ordering::SeqCst), 1);

        // 2) max_tokens and refusal both fail.
        for (reason, expected_kind) in [
            ("max_tokens", ProviderErrorKind::BadResponse),
            ("refusal", ProviderErrorKind::Cancelled),
        ] {
            let url = spawn_server(move |mut sock| async move {
                let _ = read_req(&mut sock).await;
                let body = format!(
                    "event: content_block_delta\r\ndata: {{\"type\":\"content_block_delta\",\"delta\":{{\"type\":\"text_delta\",\"text\":\"hi\"}}}}\r\n\r\n\
                     event: message_delta\r\ndata: {{\"type\":\"message_delta\",\"delta\":{{\"stop_reason\":\"{reason}\"}}}}\r\n\r\n\
                     event: message_stop\r\ndata: {{\"type\":\"message_stop\"}}\r\n\r\n"
                );
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            })
            .await;
            let mut rcfg = AnthropicConfig::new("claude-test", "sk-ant-stop-fake-0002");
            rcfg.base_url = url;
            let rp = test_provider(rcfg, SharedRedactor::new(PrivacyRedactor::new()));
            let e = rp
                .stream(&make_req(), &mut |_| ControlFlow::Continue(()))
                .await
                .expect_err("must reject non-end_turn");
            assert_eq!(e.kind, expected_kind);
        }

        // 3) Redirect rejected without contacting destination.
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
                    "HTTP/1.1 302 Found\r\nLocation: {evil}/v1/messages\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        })
        .await;
        let mut rcfg = AnthropicConfig::new("claude-test", "sk-ant-redir-fake-0003");
        rcfg.base_url = redir;
        let rp = test_provider(rcfg, SharedRedactor::new(PrivacyRedactor::new()));
        assert!(
            rp.stream(&make_req(), &mut |_| ControlFlow::Continue(()))
                .await
                .is_err()
        );
        assert_eq!(redir_hits.load(Ordering::SeqCst), 0);

        // 4) Key leak in HTTP 401 body is redacted before truncation.
        let fake_key = "fake-anthropic-secret-KEY-444555";
        let auth_url = spawn_server(move |mut sock| async move {
            let _ = read_req(&mut sock).await;
            let body = format!("{}{fake_key}tail", "z".repeat(2040));
            let resp = format!(
                "HTTP/1.1 401 Unauthorized\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = sock.write_all(resp.as_bytes()).await;
        })
        .await;
        let mut acfg = AnthropicConfig::new("claude-test", fake_key);
        acfg.base_url = auth_url;
        let ap = test_provider(acfg, SharedRedactor::new(PrivacyRedactor::new()));
        let aerr = ap
            .stream(&make_req(), &mut |_| ControlFlow::Continue(()))
            .await
            .expect_err("401 must fail");
        assert_eq!(aerr.kind, ProviderErrorKind::Auth);
        assert!(!aerr.message.contains("fake-anthropic"));
        assert!(!aerr.message.contains("444555"));
    }

    #[test]
    fn public_new_binds_key_to_official_anthropic_origin() {
        let redactor = SharedRedactor::new(PrivacyRedactor::new());
        for bad_url in [
            "https://api.anthropic.com.evil.test",
            "https://api.anthropic.com:8443",
            "http://api.anthropic.com",
            "http://127.0.0.1:8080",
            "https://evil.test",
        ] {
            let mut cfg = AnthropicConfig::new("claude-test", "sk-ant-fake-origin-000");
            cfg.base_url = bad_url.to_owned();
            cfg.allow_cleartext_remote = true;
            assert!(
                AnthropicProvider::new(cfg, redactor.clone()).is_err(),
                "expected origin rejection for {bad_url}"
            );
        }

        let mut ok_cfg = AnthropicConfig::new("claude-test", "sk-ant-fake-origin-001");
        ok_cfg.base_url = "https://api.anthropic.com:443".to_owned();
        assert!(AnthropicProvider::new(ok_cfg, redactor).is_ok());
    }
}
