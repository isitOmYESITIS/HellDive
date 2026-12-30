//! Google Gemini Developer API streaming SSE adapter
//! (`POST /v1beta/models/{model}:streamGenerateContent?alt=sse`).
//!
//! Verified against the official Gemini REST API documentation:
//! - Headers: `x-goog-api-key: <key>`, `content-type: application/json`,
//!   `accept: text/event-stream`. The key is sent only in the header, never
//!   as a `?key=` query parameter, and model IDs are validated against path /
//!   query injection.
//! - Body: top-level `"store": false` (supported by the Gemini Developer API
//!   for `generateContent`/`streamGenerateContent`, opting out of AI Studio
//!   request/response logging; note Google may still retain transient logs for
//!   safety/abuse monitoring, and Vertex AI is recommended for strict ZDR),
//!   `contents` with `inlineData` raw base64 image parts and `text`, optional
//!   `systemInstruction`, and `generationConfig` (including optional
//!   `thinkingConfig.thinkingBudget`).
//! - Coordinate space: [`DeclaredCoordSpace::Norm1000`].
//! - Completion signal: requires `candidates[0].finishReason == "STOP"` and
//!   no `promptFeedback.blockReason`. `MAX_TOKENS`, `SAFETY`, `RECITATION`,
//!   other non-`STOP` reasons, missing `finishReason` (truncated EOF), or
//!   inline errors all fail without retrying after any emitted delta.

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

/// Default Gemini Developer API origin.
pub const GEMINI_DEFAULT_BASE_URL: &str = "https://generativelanguage.googleapis.com";

/// Configuration for [`GeminiProvider`]. `Debug` redacts `api_key`.
#[derive(Clone)]
pub struct GeminiConfig {
    pub model: String,
    pub api_key: String,
    pub base_url: String,
    pub thinking_budget: Option<u32>,
    pub allow_cleartext_remote: bool,
    pub request_timeout: Duration,
    pub idle_timeout: Duration,
    pub blip_delay: Duration,
}

impl fmt::Debug for GeminiConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GeminiConfig")
            .field("model", &self.model)
            .field("api_key", &"[REDACTED]")
            .field("base_url", &self.base_url)
            .field("thinking_budget", &self.thinking_budget)
            .field("allow_cleartext_remote", &self.allow_cleartext_remote)
            .field("request_timeout", &self.request_timeout)
            .field("idle_timeout", &self.idle_timeout)
            .field("blip_delay", &self.blip_delay)
            .finish()
    }
}

impl GeminiConfig {
    #[must_use]
    pub fn new(model: impl Into<String>, api_key: impl Into<String>) -> Self {
        Self {
            model: model.into(),
            api_key: api_key.into(),
            base_url: GEMINI_DEFAULT_BASE_URL.to_owned(),
            thinking_budget: None,
            allow_cleartext_remote: false,
            request_timeout: DEFAULT_REQUEST_TIMEOUT,
            idle_timeout: DEFAULT_IDLE_TIMEOUT,
            blip_delay: DEFAULT_BLIP_DELAY,
        }
    }
}

/// Zero-SDK streaming Gemini `streamGenerateContent` adapter.
pub struct GeminiProvider {
    id: String,
    api_key: String,
    endpoint_url: String,
    thinking_budget: Option<u32>,
    client: reqwest::Client,
    idle_timeout: Duration,
    blip_delay: Duration,
    redactor: SharedRedactor,
}

impl fmt::Debug for GeminiProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GeminiProvider")
            .field("id", &self.id)
            .field("api_key", &"[REDACTED]")
            .field("endpoint_url", &self.endpoint_url)
            .field("thinking_budget", &self.thinking_budget)
            .field("idle_timeout", &self.idle_timeout)
            .finish()
    }
}

impl GeminiProvider {
    /// Constructs a Gemini provider whose API key is strictly bound to
    /// `https://generativelanguage.googleapis.com:443`.
    pub fn new(config: GeminiConfig, redactor: SharedRedactor) -> Result<Self, ProviderError> {
        let fixed_origin = KeyOrigin::parse(GEMINI_DEFAULT_BASE_URL)?;
        Self::with_bound_origin(config, fixed_origin, redactor)
    }

    #[cfg(test)]
    pub(crate) fn new_with_bound_origin_for_test(
        config: GeminiConfig,
        bound_origin: KeyOrigin,
        redactor: SharedRedactor,
    ) -> Result<Self, ProviderError> {
        Self::with_bound_origin(config, bound_origin, redactor)
    }

    fn with_bound_origin(
        config: GeminiConfig,
        bound_origin: KeyOrigin,
        redactor: SharedRedactor,
    ) -> Result<Self, ProviderError> {
        let api_key = config.api_key.trim().to_owned();
        redactor.remember_secret(&api_key);

        let model = config.model.trim();
        if model.is_empty()
            || model.contains(['/', '\\', '?', '#', ':', '%'])
            || model.contains("..")
            || model.chars().any(|c| c.is_control() || c.is_whitespace())
        {
            return Err(scrub_error(
                &redactor,
                ProviderErrorKind::Other,
                "Gemini model ID is empty or contains invalid URL path characters",
            ));
        }
        if api_key.is_empty() {
            return Err(scrub_error(
                &redactor,
                ProviderErrorKind::Auth,
                "Gemini API key must not be empty",
            ));
        }

        let base_url = validate_base_url(&config.base_url, config.allow_cleartext_remote)
            .map_err(|e| scrub_error(&redactor, e.kind, &e.message))?;
        validate_key_origin(&base_url, true, Some(&bound_origin))
            .map_err(|e| scrub_error(&redactor, e.kind, &e.message))?;
        let client = build_http_client(&base_url, config.request_timeout)
            .map_err(|e| scrub_error(&redactor, e.kind, &e.message))?;

        Ok(Self {
            id: format!("gemini:{model}"),
            api_key,
            endpoint_url: format!("{base_url}/v1beta/models/{model}:streamGenerateContent?alt=sse"),
            thinking_budget: config.thinking_budget,
            client,
            idle_timeout: config.idle_timeout,
            blip_delay: config.blip_delay,
            redactor,
        })
    }

    fn build_request_body(&self, req: &ProviderRequest) -> Value {
        let mut parts = Vec::with_capacity(1 + req.frames.len());
        for frame in &req.frames {
            if frame.header.kind == MediaKind::ScreenFrame {
                parts.push(json!({
                    "inlineData": {
                        "mimeType": "image/jpeg",
                        "data": BASE64_STANDARD.encode(&frame.payload),
                    },
                }));
            }
        }
        parts.push(json!({
            "text": req.prompt,
        }));

        let max_output_tokens = if req.max_tokens > 0 {
            req.max_tokens
        } else {
            1024
        };
        let mut generation_config = json!({
            "maxOutputTokens": max_output_tokens,
        });
        if let Some(temp) = req.temperature
            && temp.is_finite()
        {
            generation_config["temperature"] = json!(temp);
        }
        if let Some(budget) = self.thinking_budget {
            generation_config["thinkingConfig"] = json!({
                "thinkingBudget": budget,
            });
        }

        let mut body = json!({
            "store": false,
            "contents": [{
                "role": "user",
                "parts": parts,
            }],
            "generationConfig": generation_config,
        });

        if !req.system.is_empty() {
            body["systemInstruction"] = json!({
                "parts": [{ "text": req.system }],
            });
        }
        body
    }

    fn classify_finish_reason(&self, reason: &str) -> ProviderError {
        match reason {
            "MAX_TOKENS" => scrub_error(
                &self.redactor,
                ProviderErrorKind::BadResponse,
                "Gemini response stopped by MAX_TOKENS limit",
            ),
            "SAFETY" | "RECITATION" | "BLOCKLIST" | "PROHIBITED_CONTENT" | "SPII"
            | "IMAGE_SAFETY" => scrub_error(
                &self.redactor,
                ProviderErrorKind::Cancelled,
                &format!("Gemini response stopped by safety filter: {reason}"),
            ),
            other => scrub_error(
                &self.redactor,
                ProviderErrorKind::BadResponse,
                &format!("Gemini response ended with non-STOP finishReason: {other}"),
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
            .header("x-goog-api-key", &self.api_key)
            .header("content-type", "application/json")
            .header("accept", "text/event-stream")
            .body(body_bytes);

        let response =
            send_checked_request(req_builder, "Gemini", self.idle_timeout, &self.redactor).await?;

        let mut offset = 0usize;
        let mut ttft_ms: Option<f64> = None;
        let mut input_tokens: Option<u64> = None;
        let mut output_tokens: Option<u64> = None;
        let mut finish_reason: Option<String> = None;

        let broke_early = drive_sse_stream(
            response,
            "Gemini",
            self.idle_timeout,
            &self.redactor,
            &mut offset,
            |_event_name, data, cur_offset| {
                let trimmed = data.trim();
                if trimmed.is_empty() {
                    return Ok(StreamAction::Continue);
                }
                let val: Value = serde_json::from_str(trimmed).map_err(|e| {
                    scrub_error(
                        &self.redactor,
                        ProviderErrorKind::BadResponse,
                        &format!("invalid JSON in Gemini SSE event: {e}"),
                    )
                })?;

                if let Some(err_obj) = val.get("error") {
                    let msg = err_obj
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("Gemini stream error");
                    return Err(scrub_error(&self.redactor, ProviderErrorKind::Other, msg));
                }

                if let Some(block_reason) = val
                    .get("promptFeedback")
                    .and_then(|pf| pf.get("blockReason"))
                    .and_then(Value::as_str)
                    && !block_reason.is_empty()
                {
                    return Err(scrub_error(
                        &self.redactor,
                        ProviderErrorKind::Cancelled,
                        &format!("Gemini prompt blocked: {block_reason}"),
                    ));
                }

                if let Some(usage) = val.get("usageMetadata") {
                    if let Some(prompt_tok) = usage.get("promptTokenCount").and_then(Value::as_u64)
                    {
                        input_tokens = Some(prompt_tok);
                    }
                    if let Some(cand_tok) =
                        usage.get("candidatesTokenCount").and_then(Value::as_u64)
                    {
                        output_tokens = Some(cand_tok);
                    }
                }

                if let Some(candidate) = val
                    .get("candidates")
                    .and_then(Value::as_array)
                    .and_then(|arr| arr.first())
                {
                    if let Some(parts) = candidate
                        .get("content")
                        .and_then(|c| c.get("parts"))
                        .and_then(Value::as_array)
                    {
                        for part in parts {
                            if part.get("thought").and_then(Value::as_bool) == Some(true) {
                                continue;
                            }
                            if let Some(text) = part.get("text").and_then(Value::as_str)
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
                    }

                    if let Some(reason) = candidate.get("finishReason").and_then(Value::as_str) {
                        if reason != "STOP" {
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
            Some("STOP") => finish_timing(
                "Gemini",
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
                    "Gemini stream ended without finishReason",
                ),
                false,
            )),
        }
    }
}

impl Provider for GeminiProvider {
    fn id(&self) -> &str {
        &self.id
    }

    fn coordinate_space(&self) -> DeclaredCoordSpace {
        DeclaredCoordSpace::Norm1000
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
    use helldive_protocol::traits::{
        DeclaredCoordSpace, Provider, ProviderErrorKind, ProviderRequest, StreamDelta,
    };
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    use tokio::net::TcpListener;
    use tokio::sync::oneshot;

    use super::{GeminiConfig, GeminiProvider};
    use crate::http::KeyOrigin;

    fn test_provider(cfg: GeminiConfig, redactor: SharedRedactor) -> GeminiProvider {
        let origin = KeyOrigin::parse(&cfg.base_url).expect("test origin");
        GeminiProvider::new_with_bound_origin_for_test(cfg, origin, redactor).expect("ok")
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

    #[test]
    fn rejects_model_with_path_or_query_injection() {
        for bad in ["gemini?key=leak", "../models/x", "gemini:evil", ""] {
            let cfg = GeminiConfig::new(bad, "AIzaFakeKey-12345");
            assert!(
                GeminiProvider::new(cfg, SharedRedactor::new(PrivacyRedactor::new())).is_err(),
                "expected rejection for model {bad:?}"
            );
        }
    }

    #[tokio::test]
    async fn streams_stop_with_header_auth_store_false_inline_data_and_norm1000() {
        let fake_key = "AIzaFakeHeaderOnlyKey-987654";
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
                    "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"internal\",\"thought\":true},{\"text\":\"click 500 500\\n\"}]}}]}\r\n\r\n",
                    "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"done\\n\"}]},\"finishReason\":\"STOP\"}],\"usageMetadata\":{\"promptTokenCount\":42,\"candidatesTokenCount\":9}}\r\n\r\n",
                );
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        })
        .await;

        let mut cfg = GeminiConfig::new("gemini-test", fake_key);
        cfg.base_url = url;
        cfg.thinking_budget = Some(0);
        let provider = test_provider(cfg, SharedRedactor::new(PrivacyRedactor::new()));
        assert_eq!(provider.coordinate_space(), DeclaredCoordSpace::Norm1000);
        assert!(!format!("{provider:?}").contains(fake_key));

        let mut deltas: Vec<StreamDelta> = Vec::new();
        let timing = provider
            .stream(&make_req(), &mut |d| {
                deltas.push(d);
                ControlFlow::Continue(())
            })
            .await
            .expect("ok");
        assert_eq!(deltas.len(), 2);
        assert_eq!(deltas[0].text, "click 500 500\n");
        assert_eq!(deltas[1].offset, deltas[0].text.len());
        assert_eq!(timing.input_tokens, Some(42));
        assert_eq!(timing.output_tokens, Some(9));

        let raw = rx.await.expect("req");
        let (hdrs, body) = raw.split_once("\r\n\r\n").expect("split");
        let request_line = hdrs.lines().next().expect("line");
        assert!(
            request_line
                .starts_with("POST /v1beta/models/gemini-test:streamGenerateContent?alt=sse ")
        );
        assert!(!request_line.contains(fake_key));
        assert!(!request_line.contains("key="));
        assert!(hdrs.to_ascii_lowercase().contains(&format!(
            "x-goog-api-key: {}",
            fake_key.to_ascii_lowercase()
        )));

        let json: serde_json::Value = serde_json::from_str(body).expect("json");
        assert_eq!(json["store"], false);
        assert_eq!(
            json["contents"][0]["parts"][0]["inlineData"]["data"],
            "/9j/"
        );
        assert_eq!(
            json["generationConfig"]["thinkingConfig"]["thinkingBudget"],
            0
        );
        assert_eq!(json["systemInstruction"]["parts"][0]["text"], "System note");
    }

    #[tokio::test]
    async fn rejects_truncation_safety_max_tokens_prompt_block_redirect_and_scrubs_key() {
        // 1) Truncated stream without finishReason errors and does not retry.
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_c = Arc::clone(&hits);
        let trunc_url = spawn_server(move |mut sock| {
            let hits = Arc::clone(&hits_c);
            async move {
                hits.fetch_add(1, Ordering::SeqCst);
                let _ = read_req(&mut sock).await;
                let body = "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"part\"}]}}]}\r\n\r\n";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        })
        .await;
        let mut cfg = GeminiConfig::new("gemini-test", "AIzaFakeTrunc-0001");
        cfg.base_url = trunc_url;
        let p = test_provider(cfg, SharedRedactor::new(PrivacyRedactor::new()));
        let err = p
            .stream(&make_req(), &mut |_| ControlFlow::Continue(()))
            .await
            .expect_err("truncated must fail");
        assert_eq!(err.kind, ProviderErrorKind::BadResponse);
        assert_eq!(hits.load(Ordering::SeqCst), 1);

        // 2) MAX_TOKENS, SAFETY, RECITATION fail appropriately.
        for (reason, expected_kind) in [
            ("MAX_TOKENS", ProviderErrorKind::BadResponse),
            ("SAFETY", ProviderErrorKind::Cancelled),
            ("RECITATION", ProviderErrorKind::Cancelled),
        ] {
            let url = spawn_server(move |mut sock| async move {
                let _ = read_req(&mut sock).await;
                let body = format!(
                    "data: {{\"candidates\":[{{\"content\":{{\"parts\":[{{\"text\":\"hi\"}}]}},\"finishReason\":\"{reason}\"}}]}}\r\n\r\n"
                );
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            })
            .await;
            let mut rcfg = GeminiConfig::new("gemini-test", "AIzaFakeStop-0002");
            rcfg.base_url = url;
            let rp = test_provider(rcfg, SharedRedactor::new(PrivacyRedactor::new()));
            let e = rp
                .stream(&make_req(), &mut |_| ControlFlow::Continue(()))
                .await
                .expect_err("must reject non-STOP");
            assert_eq!(e.kind, expected_kind);
        }

        // 3) promptFeedback.blockReason fails as Cancelled.
        let block_url = spawn_server(move |mut sock| async move {
            let _ = read_req(&mut sock).await;
            let body = "data: {\"promptFeedback\":{\"blockReason\":\"SAFETY\"}}\r\n\r\n";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = sock.write_all(resp.as_bytes()).await;
        })
        .await;
        let mut bcfg = GeminiConfig::new("gemini-test", "AIzaFakeBlock-0003");
        bcfg.base_url = block_url;
        let bp = test_provider(bcfg, SharedRedactor::new(PrivacyRedactor::new()));
        assert_eq!(
            bp.stream(&make_req(), &mut |_| ControlFlow::Continue(()))
                .await
                .expect_err("prompt block must fail")
                .kind,
            ProviderErrorKind::Cancelled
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
                    "HTTP/1.1 302 Found\r\nLocation: {evil}/v1beta/models/x:streamGenerateContent\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        })
        .await;
        let mut rcfg = GeminiConfig::new("gemini-test", "AIzaFakeRedir-0004");
        rcfg.base_url = redir;
        let rp = test_provider(rcfg, SharedRedactor::new(PrivacyRedactor::new()));
        assert!(
            rp.stream(&make_req(), &mut |_| ControlFlow::Continue(()))
                .await
                .is_err()
        );
        assert_eq!(redir_hits.load(Ordering::SeqCst), 0);

        // 5) Key leak in HTTP 401 body is redacted before truncation.
        let fake_key = "fake-gemini-secret-KEY-777888";
        let auth_url = spawn_server(move |mut sock| async move {
            let _ = read_req(&mut sock).await;
            let body = format!("{}{fake_key}tail", "q".repeat(2040));
            let resp = format!(
                "HTTP/1.1 401 Unauthorized\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = sock.write_all(resp.as_bytes()).await;
        })
        .await;
        let mut acfg = GeminiConfig::new("gemini-test", fake_key);
        acfg.base_url = auth_url;
        let ap = test_provider(acfg, SharedRedactor::new(PrivacyRedactor::new()));
        let aerr = ap
            .stream(&make_req(), &mut |_| ControlFlow::Continue(()))
            .await
            .expect_err("401 must fail");
        assert_eq!(aerr.kind, ProviderErrorKind::Auth);
        assert!(!aerr.message.contains("fake-gemini"));
        assert!(!aerr.message.contains("777888"));
    }

    #[test]
    fn public_new_binds_key_to_official_gemini_origin() {
        let redactor = SharedRedactor::new(PrivacyRedactor::new());
        for bad_url in [
            "https://generativelanguage.googleapis.com.evil.test",
            "https://generativelanguage.googleapis.com:8443",
            "http://generativelanguage.googleapis.com",
            "http://127.0.0.1:8080",
            "https://evil.test",
        ] {
            let mut cfg = GeminiConfig::new("gemini-test", "AIzaFakeOrigin-000");
            cfg.base_url = bad_url.to_owned();
            cfg.allow_cleartext_remote = true;
            assert!(
                GeminiProvider::new(cfg, redactor.clone()).is_err(),
                "expected origin rejection for {bad_url}"
            );
        }

        let mut ok_cfg = GeminiConfig::new("gemini-test", "AIzaFakeOrigin-001");
        ok_cfg.base_url = "https://generativelanguage.googleapis.com:443".to_owned();
        assert!(GeminiProvider::new(ok_cfg, redactor).is_ok());
    }
}
