//! OpenRouter Chat Completions streaming SSE adapter
//! (`POST /api/v1/chat/completions`).
//!
//! Verified against the official OpenRouter API documentation:
//! - Headers: `Authorization: Bearer <key>`, `content-type: application/json`,
//!   `accept: text/event-stream`. Key is sent only in headers, never in URLs.
//! - Privacy / zero-storage routing: every request sets
//!   `"provider": { "data_collection": "deny", "zdr": true }` so OpenRouter
//!   only routes to endpoints with Zero Data Retention and no data collection.
//!   Tracks recipient vendors via [`OpenRouterProvider::recipients`] (always
//!   includes `"openrouter"`, any `vendor/` prefix from `model`, and the last
//!   streamed `provider` field reported by OpenRouter).
//! - Completion signal: requires `choices[0].finish_reason == "stop"`.
//!   `[DONE]` alone without `finish_reason == "stop"`, EOF truncation,
//!   `"length"`, `"content_filter"`, `"error"`, or inline `error` objects all
//!   fail without retrying after any emitted delta.

use std::fmt;
use std::ops::ControlFlow;
use std::sync::Mutex;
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

/// Default OpenRouter API origin.
pub const OPENROUTER_DEFAULT_BASE_URL: &str = "https://openrouter.ai";

/// Configuration for [`OpenRouterProvider`]. `Debug` redacts `api_key`.
#[derive(Clone)]
pub struct OpenRouterConfig {
    pub model: String,
    pub api_key: String,
    pub base_url: String,
    pub coord_space: DeclaredCoordSpace,
    pub allow_cleartext_remote: bool,
    pub request_timeout: Duration,
    pub idle_timeout: Duration,
    pub blip_delay: Duration,
}

impl fmt::Debug for OpenRouterConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenRouterConfig")
            .field("model", &self.model)
            .field("api_key", &"[REDACTED]")
            .field("base_url", &self.base_url)
            .field("coord_space", &self.coord_space)
            .field("allow_cleartext_remote", &self.allow_cleartext_remote)
            .field("request_timeout", &self.request_timeout)
            .field("idle_timeout", &self.idle_timeout)
            .field("blip_delay", &self.blip_delay)
            .finish()
    }
}

impl OpenRouterConfig {
    #[must_use]
    pub fn new(model: impl Into<String>, api_key: impl Into<String>) -> Self {
        Self {
            model: model.into(),
            api_key: api_key.into(),
            base_url: OPENROUTER_DEFAULT_BASE_URL.to_owned(),
            coord_space: DeclaredCoordSpace::Pixels,
            allow_cleartext_remote: false,
            request_timeout: DEFAULT_REQUEST_TIMEOUT,
            idle_timeout: DEFAULT_IDLE_TIMEOUT,
            blip_delay: DEFAULT_BLIP_DELAY,
        }
    }
}

/// Zero-SDK streaming OpenRouter Chat Completions adapter with ZDR routing.
pub struct OpenRouterProvider {
    id: String,
    model: String,
    api_key: String,
    endpoint_url: String,
    coord_space: DeclaredCoordSpace,
    last_provider: Mutex<Option<String>>,
    client: reqwest::Client,
    idle_timeout: Duration,
    blip_delay: Duration,
    redactor: SharedRedactor,
}

impl fmt::Debug for OpenRouterProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenRouterProvider")
            .field("id", &self.id)
            .field("model", &self.model)
            .field("api_key", &"[REDACTED]")
            .field("endpoint_url", &self.endpoint_url)
            .field("coord_space", &self.coord_space)
            .field("idle_timeout", &self.idle_timeout)
            .finish()
    }
}

impl OpenRouterProvider {
    /// Constructs an OpenRouter provider whose API key is strictly bound to
    /// `https://openrouter.ai:443`.
    pub fn new(config: OpenRouterConfig, redactor: SharedRedactor) -> Result<Self, ProviderError> {
        let fixed_origin = KeyOrigin::parse(OPENROUTER_DEFAULT_BASE_URL)?;
        Self::with_bound_origin(config, fixed_origin, redactor)
    }

    #[cfg(test)]
    pub(crate) fn new_with_bound_origin_for_test(
        config: OpenRouterConfig,
        bound_origin: KeyOrigin,
        redactor: SharedRedactor,
    ) -> Result<Self, ProviderError> {
        Self::with_bound_origin(config, bound_origin, redactor)
    }

    fn with_bound_origin(
        config: OpenRouterConfig,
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
                "OpenRouter model ID must not be empty",
            ));
        }
        if api_key.is_empty() {
            return Err(scrub_error(
                &redactor,
                ProviderErrorKind::Auth,
                "OpenRouter API key must not be empty",
            ));
        }

        let base_url = validate_base_url(&config.base_url, config.allow_cleartext_remote)
            .map_err(|e| scrub_error(&redactor, e.kind, &e.message))?;
        validate_key_origin(&base_url, true, Some(&bound_origin))
            .map_err(|e| scrub_error(&redactor, e.kind, &e.message))?;
        let client = build_http_client(&base_url, config.request_timeout)
            .map_err(|e| scrub_error(&redactor, e.kind, &e.message))?;

        Ok(Self {
            id: format!("openrouter:{model}"),
            model: model.to_owned(),
            api_key,
            endpoint_url: format!("{base_url}/api/v1/chat/completions"),
            coord_space: config.coord_space,
            last_provider: Mutex::new(None),
            client,
            idle_timeout: config.idle_timeout,
            blip_delay: config.blip_delay,
            redactor,
        })
    }

    /// Returns the known data recipients for this adapter: always
    /// `"openrouter"`, the model's `vendor/` prefix when present, and the last
    /// upstream `provider` reported in a streamed chunk.
    #[must_use]
    pub fn recipients(&self) -> Vec<String> {
        let mut out = vec!["openrouter".to_owned()];
        if let Some((vendor, _)) = self.model.split_once('/') {
            let v = vendor.trim();
            if !v.is_empty() && !out.iter().any(|existing| existing.eq_ignore_ascii_case(v)) {
                out.push(v.to_owned());
            }
        }
        if let Ok(guard) = self.last_provider.lock()
            && let Some(ref p) = *guard
            && !p.is_empty()
            && !out.iter().any(|existing| existing.eq_ignore_ascii_case(p))
        {
            out.push(p.clone());
        }
        out
    }

    fn build_request_body(&self, req: &ProviderRequest) -> Value {
        let mut messages = Vec::with_capacity(2);
        if !req.system.is_empty() {
            messages.push(json!({
                "role": "system",
                "content": req.system,
            }));
        }

        let mut user_content = Vec::with_capacity(1 + req.frames.len());
        for frame in &req.frames {
            if frame.header.kind == MediaKind::ScreenFrame {
                let encoded = BASE64_STANDARD.encode(&frame.payload);
                user_content.push(json!({
                    "type": "image_url",
                    "image_url": {
                        "url": format!("data:image/jpeg;base64,{encoded}"),
                    },
                }));
            }
        }
        user_content.push(json!({
            "type": "text",
            "text": req.prompt,
        }));
        messages.push(json!({
            "role": "user",
            "content": user_content,
        }));

        let max_tokens = if req.max_tokens > 0 {
            req.max_tokens
        } else {
            1024
        };
        let mut body = json!({
            "model": self.model,
            "stream": true,
            "stream_options": { "include_usage": true },
            "max_tokens": max_tokens,
            "provider": {
                "data_collection": "deny",
                "zdr": true,
            },
            "messages": messages,
        });

        if let Some(temp) = req.temperature
            && temp.is_finite()
        {
            body["temperature"] = json!(temp);
        }
        body
    }

    fn classify_finish_reason(&self, reason: &str) -> ProviderError {
        match reason {
            "length" => scrub_error(
                &self.redactor,
                ProviderErrorKind::BadResponse,
                "OpenRouter response stopped by length limit",
            ),
            "content_filter" => scrub_error(
                &self.redactor,
                ProviderErrorKind::Cancelled,
                "OpenRouter response stopped by content_filter",
            ),
            "error" => scrub_error(
                &self.redactor,
                ProviderErrorKind::Other,
                "OpenRouter stream terminated with finish_reason error",
            ),
            other => scrub_error(
                &self.redactor,
                ProviderErrorKind::BadResponse,
                &format!("OpenRouter response ended with non-stop finish_reason: {other}"),
            ),
        }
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
            .bearer_auth(&self.api_key)
            .header("content-type", "application/json")
            .header("accept", "text/event-stream")
            .body(body_bytes);

        let response =
            send_checked_request(req_builder, "OpenRouter", self.idle_timeout, &self.redactor)
                .await?;

        let mut offset = 0usize;
        let mut ttft_ms: Option<f64> = None;
        let mut input_tokens: Option<u64> = None;
        let mut output_tokens: Option<u64> = None;
        let mut finish_reason: Option<String> = None;

        let broke_early = drive_sse_stream(
            response,
            "OpenRouter",
            self.idle_timeout,
            &self.redactor,
            &mut offset,
            |_event_name, data, cur_offset| {
                let trimmed = data.trim();
                if trimmed.is_empty() {
                    return Ok(StreamAction::Continue);
                }
                if trimmed == "[DONE]" {
                    return Ok(StreamAction::EndStream);
                }

                let val: Value = serde_json::from_str(trimmed).map_err(|e| {
                    scrub_error(
                        &self.redactor,
                        ProviderErrorKind::BadResponse,
                        &format!("invalid JSON in OpenRouter SSE event: {e}"),
                    )
                })?;

                if let Some(err_obj) = val.get("error") {
                    let msg = err_obj
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("OpenRouter stream error");
                    return Err(scrub_error(&self.redactor, ProviderErrorKind::Other, msg));
                }

                if let Some(provider_name) = val.get("provider").and_then(Value::as_str)
                    && !provider_name.trim().is_empty()
                    && let Ok(mut guard) = self.last_provider.lock()
                {
                    *guard = Some(provider_name.trim().to_owned());
                }

                if let Some(usage) = val.get("usage") {
                    if let Some(p_tok) = usage.get("prompt_tokens").and_then(Value::as_u64) {
                        input_tokens = Some(p_tok);
                    }
                    if let Some(c_tok) = usage.get("completion_tokens").and_then(Value::as_u64) {
                        output_tokens = Some(c_tok);
                    }
                }

                if let Some(choice) = val
                    .get("choices")
                    .and_then(Value::as_array)
                    .and_then(|arr| arr.first())
                {
                    if let Some(text) = choice
                        .get("delta")
                        .and_then(|d| d.get("content"))
                        .and_then(Value::as_str)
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

                    if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str) {
                        if reason != "stop" {
                            return Err(self.classify_finish_reason(reason));
                        }
                        finish_reason = Some(reason.to_owned());
                    }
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

        match finish_reason.as_deref() {
            Some("stop") => finish_timing(
                "OpenRouter",
                offset,
                ttft_ms,
                started,
                input_tokens,
                output_tokens,
                &self.redactor,
            )
            .map_err(|e| (e, false)),
            Some(other) => Err((self.classify_finish_reason(other), false)),
            None => Err((
                scrub_error(
                    &self.redactor,
                    ProviderErrorKind::BadResponse,
                    "OpenRouter stream ended without finish_reason stop",
                ),
                false,
            )),
        }
    }
}

impl Provider for OpenRouterProvider {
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

    use super::{OpenRouterConfig, OpenRouterProvider};
    use crate::http::KeyOrigin;

    fn test_provider(cfg: OpenRouterConfig, redactor: SharedRedactor) -> OpenRouterProvider {
        let origin = KeyOrigin::parse(&cfg.base_url).expect("test origin");
        OpenRouterProvider::new_with_bound_origin_for_test(cfg, origin, redactor).expect("ok")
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
    async fn streams_stop_with_zdr_routing_usage_and_vendor_tracking() {
        let fake_key = "sk-or-v1-fake-header-key-123456";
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
                    "data: {\"provider\":\"Amazon Bedrock\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"done\\n\"},\"finish_reason\":null}]}\r\n\r\n",
                    "data: {\"provider\":\"Amazon Bedrock\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":55,\"completion_tokens\":11}}\r\n\r\n",
                    "data: [DONE]\r\n\r\n",
                );
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        })
        .await;

        let mut cfg = OpenRouterConfig::new("anthropic/claude-test", fake_key);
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
        assert_eq!(timing.input_tokens, Some(55));
        assert_eq!(timing.output_tokens, Some(11));
        assert_eq!(
            provider.recipients(),
            vec!["openrouter", "anthropic", "Amazon Bedrock"]
        );

        let raw = rx.await.expect("req");
        let (hdrs, body) = raw.split_once("\r\n\r\n").expect("split");
        let request_line = hdrs.lines().next().expect("line");
        assert!(request_line.starts_with("POST /api/v1/chat/completions "));
        assert!(!request_line.contains(fake_key));
        assert!(hdrs.to_ascii_lowercase().contains(&format!(
            "authorization: bearer {}",
            fake_key.to_ascii_lowercase()
        )));

        let json: serde_json::Value = serde_json::from_str(body).expect("json");
        assert_eq!(json["provider"]["data_collection"], "deny");
        assert_eq!(json["provider"]["zdr"], true);
        assert_eq!(
            json["messages"][1]["content"][0]["image_url"]["url"],
            "data:image/jpeg;base64,/9j/"
        );
    }

    #[tokio::test]
    async fn rejects_done_without_stop_truncation_bad_finish_redirect_and_scrubs_key() {
        // 1) [DONE] without finish_reason: "stop" fails without retry.
        let done_hits = Arc::new(AtomicUsize::new(0));
        let dh = Arc::clone(&done_hits);
        let done_url = spawn_server(move |mut sock| {
            let dh = Arc::clone(&dh);
            async move {
                dh.fetch_add(1, Ordering::SeqCst);
                let _ = read_req(&mut sock).await;
                let body = concat!(
                    "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"part\"},\"finish_reason\":null}]}\r\n\r\n",
                    "data: [DONE]\r\n\r\n",
                );
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        })
        .await;
        let mut dcfg = OpenRouterConfig::new("openai/gpt-test", "sk-or-v1-done-0001");
        dcfg.base_url = done_url;
        let dp = test_provider(dcfg, SharedRedactor::new(PrivacyRedactor::new()));
        assert_eq!(
            dp.stream(&make_req(), &mut |_| ControlFlow::Continue(()))
                .await
                .expect_err("[DONE] without stop must fail")
                .kind,
            ProviderErrorKind::BadResponse
        );
        assert_eq!(done_hits.load(Ordering::SeqCst), 1);

        // 2) EOF truncation without [DONE] or finish_reason fails without retry.
        let trunc_hits = Arc::new(AtomicUsize::new(0));
        let th = Arc::clone(&trunc_hits);
        let trunc_url = spawn_server(move |mut sock| {
            let th = Arc::clone(&th);
            async move {
                th.fetch_add(1, Ordering::SeqCst);
                let _ = read_req(&mut sock).await;
                let body = "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"half\"}}]}\r\n\r\n";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        })
        .await;
        let mut tcfg = OpenRouterConfig::new("openai/gpt-test", "sk-or-v1-trunc-0002");
        tcfg.base_url = trunc_url;
        let tp = test_provider(tcfg, SharedRedactor::new(PrivacyRedactor::new()));
        assert_eq!(
            tp.stream(&make_req(), &mut |_| ControlFlow::Continue(()))
                .await
                .expect_err("truncated EOF must fail")
                .kind,
            ProviderErrorKind::BadResponse
        );
        assert_eq!(trunc_hits.load(Ordering::SeqCst), 1);

        // 3) length, content_filter, and error finish reasons fail.
        for (reason, expected_kind) in [
            ("length", ProviderErrorKind::BadResponse),
            ("content_filter", ProviderErrorKind::Cancelled),
            ("error", ProviderErrorKind::Other),
        ] {
            let url = spawn_server(move |mut sock| async move {
                let _ = read_req(&mut sock).await;
                let body = format!(
                    "data: {{\"choices\":[{{\"index\":0,\"delta\":{{\"content\":\"hi\"}},\"finish_reason\":\"{reason}\"}}]}}\r\n\r\n"
                );
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            })
            .await;
            let mut rcfg = OpenRouterConfig::new("openai/gpt-test", "sk-or-v1-stop-0003");
            rcfg.base_url = url;
            let rp = test_provider(rcfg, SharedRedactor::new(PrivacyRedactor::new()));
            assert_eq!(
                rp.stream(&make_req(), &mut |_| ControlFlow::Continue(()))
                    .await
                    .expect_err("non-stop must fail")
                    .kind,
                expected_kind
            );
        }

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
                    "HTTP/1.1 302 Found\r\nLocation: {evil}/api/v1/chat/completions\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        })
        .await;
        let mut rcfg = OpenRouterConfig::new("openai/gpt-test", "sk-or-v1-redir-0004");
        rcfg.base_url = redir;
        let rp = test_provider(rcfg, SharedRedactor::new(PrivacyRedactor::new()));
        assert!(
            rp.stream(&make_req(), &mut |_| ControlFlow::Continue(()))
                .await
                .is_err()
        );
        assert_eq!(redir_hits.load(Ordering::SeqCst), 0);

        // 5) Key leak in HTTP 401 body is redacted before truncation.
        let fake_key = "fake-openrouter-secret-KEY-111222";
        let auth_url = spawn_server(move |mut sock| async move {
            let _ = read_req(&mut sock).await;
            let body = format!("{}{fake_key}tail", "r".repeat(2040));
            let resp = format!(
                "HTTP/1.1 401 Unauthorized\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = sock.write_all(resp.as_bytes()).await;
        })
        .await;
        let mut acfg = OpenRouterConfig::new("openai/gpt-test", fake_key);
        acfg.base_url = auth_url;
        let ap = test_provider(acfg, SharedRedactor::new(PrivacyRedactor::new()));
        let aerr = ap
            .stream(&make_req(), &mut |_| ControlFlow::Continue(()))
            .await
            .expect_err("401 must fail");
        assert_eq!(aerr.kind, ProviderErrorKind::Auth);
        assert!(!aerr.message.contains("fake-openrouter"));
        assert!(!aerr.message.contains("111222"));
    }

    #[test]
    fn public_new_binds_key_to_official_openrouter_origin() {
        let redactor = SharedRedactor::new(PrivacyRedactor::new());
        for bad_url in [
            "https://openrouter.ai.evil.test",
            "https://openrouter.ai:8443",
            "http://openrouter.ai",
            "http://127.0.0.1:8080",
            "https://evil.test",
        ] {
            let mut cfg = OpenRouterConfig::new("openai/gpt-test", "sk-or-v1-fake-origin-000");
            cfg.base_url = bad_url.to_owned();
            cfg.allow_cleartext_remote = true;
            assert!(
                OpenRouterProvider::new(cfg, redactor.clone()).is_err(),
                "expected origin rejection for {bad_url}"
            );
        }

        let mut ok_cfg = OpenRouterConfig::new("openai/gpt-test", "sk-or-v1-fake-origin-001");
        ok_cfg.base_url = "https://openrouter.ai:443".to_owned();
        assert!(OpenRouterProvider::new(ok_cfg, redactor).is_ok());
    }
}
