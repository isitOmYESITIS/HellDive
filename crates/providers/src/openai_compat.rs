//! Reusable OpenAI-compatible Chat Completions streaming SSE adapter.
//!
//! Shared by `lmstudio`, `vllm`, `deepseek`, and `vercel` (and usable directly
//! for custom OpenAI-compatible endpoints).
//!
//! Safety guarantees:
//! - Custom base URLs must use HTTPS unless the host is loopback
//!   (`allow_cleartext_remote` defaults to `false`).
//! - Any configured API key **must** be bound to an explicit [`KeyOrigin`]
//!   (`scheme`, `host`, and effective `port`) matching `base_url`; unbound keys
//!   and scheme/host/port mismatches are rejected before any request is sent.
//! - Keys are trimmed and registered with [`SharedRedactor`] immediately, sent
//!   only in `Authorization: Bearer` headers (never URLs), and redacted before
//!   error truncation.
//! - Redirects are disabled (`Policy::none()`).
//! - Streams skip `delta.reasoning` / `delta.reasoning_content` so internal
//!   chain-of-thought is never emitted as executable commands.
//! - Succeeds **only** on `choices[0].finish_reason == "stop"`. `[DONE]` alone,
//!   EOF truncation, `"length"`, `"content_filter"`, `"tool_calls"`, `"error"`,
//!   or inline `error` JSON all fail without retrying after any emitted delta.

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
use serde_json::{Map, Value, json};

use crate::http::{
    DEFAULT_BLIP_DELAY, DEFAULT_IDLE_TIMEOUT, DEFAULT_REQUEST_TIMEOUT, KeyOrigin, StreamAction,
    build_http_client, drive_sse_stream, finish_timing, scrub_error, send_checked_request,
    validate_base_url, validate_key_origin,
};

/// Default OpenAI-compatible Chat Completions endpoint path.
pub const DEFAULT_CHAT_COMPLETIONS_PATH: &str = "/v1/chat/completions";

/// Configuration for [`OpenAiCompatProvider`]. `Debug` redacts `api_key`.
#[derive(Clone)]
pub struct OpenAiCompatConfig {
    pub id_prefix: String,
    pub provider_label: String,
    pub model: String,
    pub base_url: String,
    pub chat_path: String,
    pub api_key: Option<String>,
    /// Required whenever `api_key` is `Some`. Must match `base_url`'s
    /// `(scheme, host, effective_port)` exactly.
    pub key_bound_origin: Option<KeyOrigin>,
    pub require_api_key: bool,
    /// When `false`, requests carrying image frames fail closed instead of
    /// silently dropping screenshots or sending invalid payloads.
    pub supports_vision: bool,
    pub send_stream_options_usage: bool,
    pub reasoning_effort: Option<String>,
    /// Extra top-level JSON fields merged into the request body (cannot
    /// override `model`, `stream`, or `messages`).
    pub extra_body: Map<String, Value>,
    pub coord_space: DeclaredCoordSpace,
    pub allow_cleartext_remote: bool,
    pub request_timeout: Duration,
    pub idle_timeout: Duration,
    pub blip_delay: Duration,
}

impl fmt::Debug for OpenAiCompatConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let key_dbg = self.api_key.as_ref().map(|_| "[REDACTED]");
        f.debug_struct("OpenAiCompatConfig")
            .field("id_prefix", &self.id_prefix)
            .field("provider_label", &self.provider_label)
            .field("model", &self.model)
            .field("base_url", &self.base_url)
            .field("chat_path", &self.chat_path)
            .field("api_key", &key_dbg)
            .field("key_bound_origin", &self.key_bound_origin)
            .field("require_api_key", &self.require_api_key)
            .field("supports_vision", &self.supports_vision)
            .field("reasoning_effort", &self.reasoning_effort)
            .field("coord_space", &self.coord_space)
            .field("allow_cleartext_remote", &self.allow_cleartext_remote)
            .field("request_timeout", &self.request_timeout)
            .field("idle_timeout", &self.idle_timeout)
            .field("blip_delay", &self.blip_delay)
            .finish()
    }
}

impl OpenAiCompatConfig {
    /// Creates a config with safe defaults (`allow_cleartext_remote = false`,
    /// `supports_vision = true`, no API key).
    #[must_use]
    pub fn new(
        id_prefix: impl Into<String>,
        provider_label: impl Into<String>,
        model: impl Into<String>,
        base_url: impl Into<String>,
    ) -> Self {
        Self {
            id_prefix: id_prefix.into(),
            provider_label: provider_label.into(),
            model: model.into(),
            base_url: base_url.into(),
            chat_path: DEFAULT_CHAT_COMPLETIONS_PATH.to_owned(),
            api_key: None,
            key_bound_origin: None,
            require_api_key: false,
            supports_vision: true,
            send_stream_options_usage: true,
            reasoning_effort: None,
            extra_body: Map::new(),
            coord_space: DeclaredCoordSpace::Pixels,
            allow_cleartext_remote: false,
            request_timeout: DEFAULT_REQUEST_TIMEOUT,
            idle_timeout: DEFAULT_IDLE_TIMEOUT,
            blip_delay: DEFAULT_BLIP_DELAY,
        }
    }
}

/// Zero-SDK streaming OpenAI-compatible Chat Completions adapter.
pub struct OpenAiCompatProvider {
    id: String,
    id_prefix: String,
    provider_label: String,
    model: String,
    api_key: Option<String>,
    endpoint_url: String,
    supports_vision: bool,
    send_stream_options_usage: bool,
    reasoning_effort: Option<String>,
    extra_body: Map<String, Value>,
    coord_space: DeclaredCoordSpace,
    last_provider: Mutex<Option<String>>,
    client: reqwest::Client,
    idle_timeout: Duration,
    blip_delay: Duration,
    redactor: SharedRedactor,
}

impl fmt::Debug for OpenAiCompatProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let key_dbg = self.api_key.as_ref().map(|_| "[REDACTED]");
        f.debug_struct("OpenAiCompatProvider")
            .field("id", &self.id)
            .field("model", &self.model)
            .field("api_key", &key_dbg)
            .field("endpoint_url", &self.endpoint_url)
            .field("supports_vision", &self.supports_vision)
            .field("coord_space", &self.coord_space)
            .field("idle_timeout", &self.idle_timeout)
            .finish()
    }
}

impl OpenAiCompatProvider {
    pub fn new(
        config: OpenAiCompatConfig,
        redactor: SharedRedactor,
    ) -> Result<Self, ProviderError> {
        // Trim and register any supplied key before any validation error can fire.
        let api_key = config.api_key.and_then(|raw| {
            let trimmed = raw.trim().to_owned();
            if trimmed.is_empty() {
                None
            } else {
                redactor.remember_secret(&trimmed);
                Some(trimmed)
            }
        });

        let label = config.provider_label.trim();
        let label = if label.is_empty() {
            "openai-compatible"
        } else {
            label
        };
        let id_prefix = config.id_prefix.trim();
        if id_prefix.is_empty() {
            return Err(scrub_error(
                &redactor,
                ProviderErrorKind::Other,
                &format!("{label} id_prefix must not be empty"),
            ));
        }
        let model = config.model.trim();
        if model.is_empty() {
            return Err(scrub_error(
                &redactor,
                ProviderErrorKind::Other,
                &format!("{label} model ID must not be empty"),
            ));
        }
        if config.require_api_key && api_key.is_none() {
            return Err(scrub_error(
                &redactor,
                ProviderErrorKind::Auth,
                &format!("{label} API key must not be empty"),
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

        let chat_path = validate_chat_path(&config.chat_path)
            .map_err(|e| scrub_error(&redactor, e.kind, &e.message))?;
        let client = build_http_client(&base_url, config.request_timeout)
            .map_err(|e| scrub_error(&redactor, e.kind, &e.message))?;

        let reasoning_effort = config.reasoning_effort.and_then(|s| {
            let trimmed = s.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        });

        Ok(Self {
            id: format!("{id_prefix}:{model}"),
            id_prefix: id_prefix.to_owned(),
            provider_label: label.to_owned(),
            model: model.to_owned(),
            api_key,
            endpoint_url: format!("{base_url}{chat_path}"),
            supports_vision: config.supports_vision,
            send_stream_options_usage: config.send_stream_options_usage,
            reasoning_effort,
            extra_body: config.extra_body,
            coord_space: config.coord_space,
            last_provider: Mutex::new(None),
            client,
            idle_timeout: config.idle_timeout,
            blip_delay: config.blip_delay,
            redactor,
        })
    }

    /// Returns the known data recipients: `id_prefix`, any `vendor/` prefix
    /// from `model`, and the last upstream `provider` reported in a chunk.
    #[must_use]
    pub fn recipients(&self) -> Vec<String> {
        let mut out = vec![self.id_prefix.clone()];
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

    /// Returns the last upstream `provider` field emitted in a streamed chunk.
    #[must_use]
    pub fn last_provider(&self) -> Option<String> {
        self.last_provider.lock().ok().and_then(|g| g.clone())
    }

    fn build_request_body(&self, req: &ProviderRequest) -> Result<Value, ProviderError> {
        let has_frames = req
            .frames
            .iter()
            .any(|f| f.header.kind == MediaKind::ScreenFrame);
        if has_frames && !self.supports_vision {
            return Err(scrub_error(
                &self.redactor,
                ProviderErrorKind::BadResponse,
                &format!(
                    "{} model `{}` is not configured for vision/image inputs",
                    self.provider_label, self.model
                ),
            ));
        }

        let mut messages = Vec::with_capacity(2);
        if !req.system.is_empty() {
            messages.push(json!({
                "role": "system",
                "content": req.system,
            }));
        }

        if has_frames {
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
        } else {
            messages.push(json!({
                "role": "user",
                "content": req.prompt,
            }));
        }

        let max_tokens = if req.max_tokens > 0 {
            req.max_tokens
        } else {
            1024
        };
        let mut obj = Map::new();
        obj.insert("model".to_owned(), json!(self.model));
        obj.insert("stream".to_owned(), json!(true));
        obj.insert("max_tokens".to_owned(), json!(max_tokens));
        obj.insert("messages".to_owned(), json!(messages));
        if self.send_stream_options_usage {
            obj.insert(
                "stream_options".to_owned(),
                json!({ "include_usage": true }),
            );
        }
        if let Some(temp) = req.temperature
            && temp.is_finite()
        {
            obj.insert("temperature".to_owned(), json!(temp));
        }
        if let Some(ref effort) = self.reasoning_effort {
            obj.insert("reasoning_effort".to_owned(), json!(effort));
        }
        for (k, v) in &self.extra_body {
            if !matches!(k.as_str(), "model" | "stream" | "messages") {
                obj.insert(k.clone(), v.clone());
            }
        }
        Ok(Value::Object(obj))
    }

    fn classify_finish_reason(&self, reason: &str) -> ProviderError {
        let label = &self.provider_label;
        match reason {
            "length" => scrub_error(
                &self.redactor,
                ProviderErrorKind::BadResponse,
                &format!("{label} response stopped by length limit"),
            ),
            "content_filter" => scrub_error(
                &self.redactor,
                ProviderErrorKind::Cancelled,
                &format!("{label} response stopped by content_filter"),
            ),
            "tool_calls" => scrub_error(
                &self.redactor,
                ProviderErrorKind::BadResponse,
                &format!("{label} response unexpectedly requested tool_calls"),
            ),
            "error" => scrub_error(
                &self.redactor,
                ProviderErrorKind::Other,
                &format!("{label} stream terminated with finish_reason error"),
            ),
            other => scrub_error(
                &self.redactor,
                ProviderErrorKind::BadResponse,
                &format!("{label} response ended with non-stop finish_reason: {other}"),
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

        let mut req_builder = self
            .client
            .post(&self.endpoint_url)
            .header("content-type", "application/json")
            .header("accept", "text/event-stream")
            .body(body_bytes);
        if let Some(ref key) = self.api_key {
            req_builder = req_builder.bearer_auth(key);
        }

        let response = send_checked_request(
            req_builder,
            &self.provider_label,
            self.idle_timeout,
            &self.redactor,
        )
        .await?;

        let mut offset = 0usize;
        let mut ttft_ms: Option<f64> = None;
        let mut input_tokens: Option<u64> = None;
        let mut output_tokens: Option<u64> = None;
        let mut finish_reason: Option<String> = None;

        let broke_early = drive_sse_stream(
            response,
            &self.provider_label,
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
                        &format!("invalid JSON in {} SSE event: {e}", self.provider_label),
                    )
                })?;

                if let Some(err_obj) = val.get("error").filter(|v| !v.is_null()) {
                    let msg = err_obj
                        .get("message")
                        .and_then(Value::as_str)
                        .or_else(|| err_obj.as_str())
                        .unwrap_or("upstream stream error");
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
                    // Skip `delta.reasoning` / `delta.reasoning_content` so internal
                    // reasoning tokens never enter the command parser.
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
                &self.provider_label,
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
                    &format!(
                        "{} stream ended without finish_reason stop",
                        self.provider_label
                    ),
                ),
                false,
            )),
        }
    }
}

impl Provider for OpenAiCompatProvider {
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
        let body_res = self.build_request_body(req);
        Box::pin(async move {
            let body = body_res?;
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

fn validate_chat_path(path: &str) -> Result<String, ProviderError> {
    let trimmed = path.trim();
    if !trimmed.starts_with('/')
        || trimmed.starts_with("//")
        || trimmed.contains("://")
        || trimmed.contains("..")
        || trimmed
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\' || c == '?' || c == '#')
    {
        return Err(ProviderError {
            kind: ProviderErrorKind::BadResponse,
            message: "chat_path must be a clean absolute path starting with `/`".to_owned(),
        });
    }
    Ok(trimmed.to_owned())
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

    use super::{OpenAiCompatConfig, OpenAiCompatProvider};
    use crate::http::KeyOrigin;

    fn make_req(with_frame: bool) -> ProviderRequest {
        let frames = if with_frame {
            vec![MediaFrame::new(
                MediaHeader::new(MediaKind::ScreenFrame, 1.0, 1).expect("hdr"),
                vec![0xFF, 0xD8, 0xFF],
            )]
        } else {
            Vec::new()
        };
        ProviderRequest {
            system: "System note".to_owned(),
            prompt: "scroll".to_owned(),
            frames,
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
    fn enforces_https_non_loopback_and_strict_key_origin_binding() {
        let redactor = SharedRedactor::new(PrivacyRedactor::new());

        // Remote cleartext HTTP rejected.
        let http_cfg = OpenAiCompatConfig::new("compat", "Compat", "m", "http://example.com");
        assert!(OpenAiCompatProvider::new(http_cfg, redactor.clone()).is_err());

        // Key without bound origin rejected.
        let mut unbound = OpenAiCompatConfig::new("compat", "Compat", "m", "https://example.com");
        unbound.api_key = Some("fake-unbound-key-123".to_owned());
        assert!(OpenAiCompatProvider::new(unbound, redactor.clone()).is_err());

        // Different port or lookalike host rejected.
        for bad_url in [
            "https://api.example.com:8443",
            "http://api.example.com",
            "https://api.example.com.evil.test",
            "https://evil.test",
        ] {
            let mut cfg = OpenAiCompatConfig::new("compat", "Compat", "m", bad_url);
            cfg.api_key = Some("fake-bound-key-456".to_owned());
            cfg.key_bound_origin = Some(KeyOrigin::parse("https://api.example.com").expect("orig"));
            assert!(
                OpenAiCompatProvider::new(cfg, redactor.clone()).is_err(),
                "expected origin rejection for {bad_url}"
            );
        }

        // Bad chat_path rejected.
        let mut bad_path =
            OpenAiCompatConfig::new("compat", "Compat", "m", "http://127.0.0.1:8000");
        bad_path.chat_path = "//evil.test/v1/chat/completions".to_owned();
        assert!(OpenAiCompatProvider::new(bad_path, redactor).is_err());
    }

    #[tokio::test]
    async fn streams_stop_skips_reasoning_tracks_provider_and_rejects_vision_when_off() {
        let fake_key = "fake-compat-header-key-123456";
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
                    "data: {\"error\":null,\"provider\":\"UpstreamX\",\"choices\":[{\"index\":0,\"delta\":{\"reasoning\":\"hidden\",\"reasoning_content\":\"secret_cot\"},\"finish_reason\":null}]}\r\n\r\n",
                    "data: {\"provider\":\"UpstreamX\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"done\\n\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":12,\"completion_tokens\":3}}\r\n\r\n",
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

        let mut cfg = OpenAiCompatConfig::new("compat", "Compat", "vendor/model-x", &url);
        cfg.api_key = Some(fake_key.to_owned());
        cfg.key_bound_origin = Some(KeyOrigin::parse(&url).expect("origin"));
        cfg.reasoning_effort = Some("low".to_owned());
        let provider = OpenAiCompatProvider::new(cfg, SharedRedactor::new(PrivacyRedactor::new()))
            .expect("ok");
        assert!(!format!("{provider:?}").contains(fake_key));

        let mut deltas: Vec<StreamDelta> = Vec::new();
        let timing = provider
            .stream(&make_req(true), &mut |d| {
                deltas.push(d);
                ControlFlow::Continue(())
            })
            .await
            .expect("ok");
        assert_eq!(deltas.len(), 1);
        assert_eq!(deltas[0].text, "done\n");
        assert_eq!(timing.input_tokens, Some(12));
        assert_eq!(timing.output_tokens, Some(3));
        assert_eq!(provider.recipients(), vec!["compat", "vendor", "UpstreamX"]);

        let raw = rx.await.expect("req");
        let (hdrs, body) = raw.split_once("\r\n\r\n").expect("split");
        assert!(
            hdrs.to_ascii_lowercase()
                .contains(&format!("authorization: bearer {fake_key}"))
        );
        let json: serde_json::Value = serde_json::from_str(body).expect("json");
        assert_eq!(json["reasoning_effort"], "low");
        assert_eq!(
            json["messages"][1]["content"][0]["image_url"]["url"],
            "data:image/jpeg;base64,/9j/"
        );

        // `supports_vision: false` fails closed when frames are present.
        let mut novision_cfg = OpenAiCompatConfig::new("compat", "Compat", "m", &url);
        novision_cfg.supports_vision = false;
        let nv =
            OpenAiCompatProvider::new(novision_cfg, SharedRedactor::new(PrivacyRedactor::new()))
                .expect("ok");
        assert_eq!(
            nv.stream(&make_req(true), &mut |_| ControlFlow::Continue(()))
                .await
                .expect_err("must reject image when vision disabled")
                .kind,
            ProviderErrorKind::BadResponse
        );
    }

    #[tokio::test]
    async fn rejects_done_without_stop_truncation_bad_finish_redirect_and_scrubs_key() {
        // 1) [DONE] without stop fails without retry.
        let hits = Arc::new(AtomicUsize::new(0));
        let h = Arc::clone(&hits);
        let done_url = spawn_server(move |mut sock| {
            let h = Arc::clone(&h);
            async move {
                h.fetch_add(1, Ordering::SeqCst);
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
        let dp = OpenAiCompatProvider::new(
            OpenAiCompatConfig::new("compat", "Compat", "m", &done_url),
            SharedRedactor::new(PrivacyRedactor::new()),
        )
        .expect("ok");
        assert_eq!(
            dp.stream(&make_req(false), &mut |_| ControlFlow::Continue(()))
                .await
                .expect_err("[DONE] without stop must fail")
                .kind,
            ProviderErrorKind::BadResponse
        );
        assert_eq!(hits.load(Ordering::SeqCst), 1);

        // 2) EOF truncation without finish_reason fails.
        let trunc_url = spawn_server(move |mut sock| async move {
            let _ = read_req(&mut sock).await;
            let body = "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"half\"}}]}\r\n\r\n";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = sock.write_all(resp.as_bytes()).await;
        })
        .await;
        let tp = OpenAiCompatProvider::new(
            OpenAiCompatConfig::new("compat", "Compat", "m", &trunc_url),
            SharedRedactor::new(PrivacyRedactor::new()),
        )
        .expect("ok");
        assert_eq!(
            tp.stream(&make_req(false), &mut |_| ControlFlow::Continue(()))
                .await
                .expect_err("truncated must fail")
                .kind,
            ProviderErrorKind::BadResponse
        );

        // 3) length, content_filter, tool_calls, error fail.
        for (reason, expected) in [
            ("length", ProviderErrorKind::BadResponse),
            ("content_filter", ProviderErrorKind::Cancelled),
            ("tool_calls", ProviderErrorKind::BadResponse),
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
            let p = OpenAiCompatProvider::new(
                OpenAiCompatConfig::new("compat", "Compat", "m", &url),
                SharedRedactor::new(PrivacyRedactor::new()),
            )
            .expect("ok");
            assert_eq!(
                p.stream(&make_req(false), &mut |_| ControlFlow::Continue(()))
                    .await
                    .expect_err("non-stop must fail")
                    .kind,
                expected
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
                    "HTTP/1.1 302 Found\r\nLocation: {evil}/v1/chat/completions\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        })
        .await;
        let rp = OpenAiCompatProvider::new(
            OpenAiCompatConfig::new("compat", "Compat", "m", &redir),
            SharedRedactor::new(PrivacyRedactor::new()),
        )
        .expect("ok");
        assert!(
            rp.stream(&make_req(false), &mut |_| ControlFlow::Continue(()))
                .await
                .is_err()
        );
        assert_eq!(redir_hits.load(Ordering::SeqCst), 0);

        // 5) Key leak in HTTP 401 body redacted before truncation cut.
        let fake_key = "fake-compat-secret-KEY-555999";
        let auth_url = spawn_server(move |mut sock| async move {
            let _ = read_req(&mut sock).await;
            let body = format!("{}{fake_key}tail", "x".repeat(2040));
            let resp = format!(
                "HTTP/1.1 401 Unauthorized\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = sock.write_all(resp.as_bytes()).await;
        })
        .await;
        let mut acfg = OpenAiCompatConfig::new("compat", "Compat", "m", &auth_url);
        acfg.api_key = Some(fake_key.to_owned());
        acfg.key_bound_origin = Some(KeyOrigin::parse(&auth_url).expect("origin"));
        let ap = OpenAiCompatProvider::new(acfg, SharedRedactor::new(PrivacyRedactor::new()))
            .expect("ok");
        let aerr = ap
            .stream(&make_req(false), &mut |_| ControlFlow::Continue(()))
            .await
            .expect_err("401 must fail");
        assert_eq!(aerr.kind, ProviderErrorKind::Auth);
        assert!(!aerr.message.contains("fake-compat"));
        assert!(!aerr.message.contains("555999"));
    }
}
