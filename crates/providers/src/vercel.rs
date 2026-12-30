//! Vercel AI Gateway OpenAI-compatible Chat Completions SSE adapter
//! (`POST /v1/chat/completions`).
//!
//! Verified against Vercel AI Gateway official REST API documentation:
//! - Endpoint: `https://ai-gateway.vercel.sh/v1/chat/completions`.
//! - Model IDs use `provider/model-name` format.
//! - API keys (`AI_GATEWAY_API_KEY`) are required, trimmed and registered with
//!   [`SharedRedactor`] immediately, sent only in the `Authorization: Bearer`
//!   header, and **always bound inside [`VercelProvider::new`] to
//!   `https://ai-gateway.vercel.sh:443`** (callers cannot override the bound
//!   origin).
//! - **Data retention note:** Vercel's REST API documentation documents
//!   `"providerOptions": { "gateway": { "zeroDataRetention": true,
//!   "disallowPromptTraining": true } }` on `/v1/chat/completions`, which this
//!   adapter sends on every request by default.
//! - Tracks data recipients via [`VercelProvider::recipients`] (`"vercel"`,
//!   the model's `vendor/` prefix when present, and any upstream `provider`
//!   reported in streamed chunks).
//! - Reuses [`OpenAiCompatProvider`] for SSE framing, reasoning skipping,
//!   redirect blocking, bounded error scrubbing, and strict
//!   `finish_reason == "stop"` completion checks.

use std::fmt;
use std::ops::ControlFlow;
use std::time::Duration;

use helldive_privacy::SharedRedactor;
use helldive_protocol::traits::{
    BoxFuture, DeclaredCoordSpace, Provider, ProviderError, ProviderRequest, ProviderTiming,
    StreamDelta,
};
use serde_json::json;

use crate::http::{DEFAULT_BLIP_DELAY, DEFAULT_IDLE_TIMEOUT, DEFAULT_REQUEST_TIMEOUT, KeyOrigin};
use crate::openai_compat::{
    DEFAULT_CHAT_COMPLETIONS_PATH, OpenAiCompatConfig, OpenAiCompatProvider,
};

/// Official Vercel AI Gateway origin (keys are fixed to this exact origin).
pub const VERCEL_DEFAULT_BASE_URL: &str = "https://ai-gateway.vercel.sh";

/// Configuration for [`VercelProvider`]. `Debug` redacts `api_key`.
#[derive(Clone)]
pub struct VercelConfig {
    pub model: String,
    pub api_key: String,
    pub base_url: String,
    pub supports_vision: bool,
    pub coord_space: DeclaredCoordSpace,
    pub request_timeout: Duration,
    pub idle_timeout: Duration,
    pub blip_delay: Duration,
}

impl fmt::Debug for VercelConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VercelConfig")
            .field("model", &self.model)
            .field("api_key", &"[REDACTED]")
            .field("base_url", &self.base_url)
            .field("supports_vision", &self.supports_vision)
            .field("coord_space", &self.coord_space)
            .field("request_timeout", &self.request_timeout)
            .field("idle_timeout", &self.idle_timeout)
            .field("blip_delay", &self.blip_delay)
            .finish()
    }
}

impl VercelConfig {
    /// Creates a Vercel AI Gateway config targeting
    /// `https://ai-gateway.vercel.sh`.
    #[must_use]
    pub fn new(model: impl Into<String>, api_key: impl Into<String>) -> Self {
        Self {
            model: model.into(),
            api_key: api_key.into(),
            base_url: VERCEL_DEFAULT_BASE_URL.to_owned(),
            supports_vision: true,
            coord_space: DeclaredCoordSpace::Pixels,
            request_timeout: DEFAULT_REQUEST_TIMEOUT,
            idle_timeout: DEFAULT_IDLE_TIMEOUT,
            blip_delay: DEFAULT_BLIP_DELAY,
        }
    }
}

/// Zero-SDK streaming Vercel AI Gateway adapter backed by
/// [`OpenAiCompatProvider`].
#[derive(Debug)]
pub struct VercelProvider {
    inner: OpenAiCompatProvider,
}

impl VercelProvider {
    /// Constructs a Vercel AI Gateway provider whose API key is strictly bound
    /// to `https://ai-gateway.vercel.sh:443`.
    pub fn new(config: VercelConfig, redactor: SharedRedactor) -> Result<Self, ProviderError> {
        let fixed_origin = KeyOrigin::parse(VERCEL_DEFAULT_BASE_URL)?;
        Self::with_bound_origin(config, fixed_origin, redactor)
    }

    #[cfg(test)]
    pub(crate) fn new_with_bound_origin_for_test(
        config: VercelConfig,
        bound_origin: KeyOrigin,
        redactor: SharedRedactor,
    ) -> Result<Self, ProviderError> {
        Self::with_bound_origin(config, bound_origin, redactor)
    }

    fn with_bound_origin(
        config: VercelConfig,
        bound_origin: KeyOrigin,
        redactor: SharedRedactor,
    ) -> Result<Self, ProviderError> {
        let mut inner_cfg =
            OpenAiCompatConfig::new("vercel", "Vercel AI Gateway", config.model, config.base_url);
        inner_cfg.chat_path = DEFAULT_CHAT_COMPLETIONS_PATH.to_owned();
        inner_cfg.api_key = Some(config.api_key);
        inner_cfg.key_bound_origin = Some(bound_origin);
        inner_cfg.require_api_key = true;
        inner_cfg.supports_vision = config.supports_vision;
        inner_cfg.coord_space = config.coord_space;
        inner_cfg.allow_cleartext_remote = false;
        inner_cfg.request_timeout = config.request_timeout;
        inner_cfg.idle_timeout = config.idle_timeout;
        inner_cfg.blip_delay = config.blip_delay;
        inner_cfg.extra_body.insert(
            "providerOptions".to_owned(),
            json!({
                "gateway": {
                    "zeroDataRetention": true,
                    "disallowPromptTraining": true,
                }
            }),
        );
        Ok(Self {
            inner: OpenAiCompatProvider::new(inner_cfg, redactor)?,
        })
    }

    #[must_use]
    pub fn recipients(&self) -> Vec<String> {
        self.inner.recipients()
    }
}

impl Provider for VercelProvider {
    fn id(&self) -> &str {
        self.inner.id()
    }

    fn coordinate_space(&self) -> DeclaredCoordSpace {
        self.inner.coordinate_space()
    }

    fn stream<'a>(
        &'a self,
        req: &'a ProviderRequest,
        on_delta: &'a mut (dyn FnMut(StreamDelta) -> ControlFlow<()> + Send),
    ) -> BoxFuture<'a, Result<ProviderTiming, ProviderError>> {
        self.inner.stream(req, on_delta)
    }
}

#[cfg(test)]
mod tests {
    use std::ops::ControlFlow;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use helldive_privacy::{PrivacyRedactor, SharedRedactor};
    use helldive_protocol::traits::{Provider, ProviderErrorKind, ProviderRequest, StreamDelta};
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    use tokio::net::TcpListener;
    use tokio::sync::oneshot;

    use super::{VercelConfig, VercelProvider};
    use crate::http::KeyOrigin;

    fn make_req() -> ProviderRequest {
        ProviderRequest {
            system: "Respond with one line.".to_owned(),
            prompt: "scroll".to_owned(),
            frames: Vec::new(),
            max_tokens: 64,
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
    fn public_new_binds_key_to_official_vercel_origin() {
        let redactor = SharedRedactor::new(PrivacyRedactor::new());

        let empty = VercelConfig::new("openai/gpt-test", "   ");
        assert!(VercelProvider::new(empty, redactor.clone()).is_err());

        for bad_url in [
            "https://ai-gateway.vercel.sh.evil.test",
            "https://ai-gateway.vercel.sh:8443",
            "http://ai-gateway.vercel.sh",
            "http://127.0.0.1:8000",
            "https://evil.test",
        ] {
            let mut cfg = VercelConfig::new("openai/gpt-test", "vck_fake_origin_000");
            cfg.base_url = bad_url.to_owned();
            assert!(
                VercelProvider::new(cfg, redactor.clone()).is_err(),
                "expected origin rejection for {bad_url}"
            );
        }

        let mut ok_cfg = VercelConfig::new("openai/gpt-test", "vck_fake_origin_001");
        ok_cfg.base_url = "https://ai-gateway.vercel.sh:443".to_owned();
        assert!(VercelProvider::new(ok_cfg, redactor).is_ok());
    }

    #[tokio::test]
    async fn streams_stop_sends_zdr_options_and_tracks_recipients() {
        let fake_key = "vck_fake_vercel_stream_123456";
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
                    "data: {\"provider\":\"Bedrock\",\"choices\":[{\"index\":0,\"delta\":{\"reasoning\":\"hidden\"},\"finish_reason\":null}]}\r\n\r\n",
                    "data: {\"provider\":\"Bedrock\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"done\\n\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":11,\"completion_tokens\":4}}\r\n\r\n",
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

        let mut cfg = VercelConfig::new("anthropic/claude-test", fake_key);
        cfg.base_url = url.clone();
        let p = VercelProvider::new_with_bound_origin_for_test(
            cfg,
            KeyOrigin::parse(&url).expect("orig"),
            SharedRedactor::new(PrivacyRedactor::new()),
        )
        .expect("ok");
        assert_eq!(p.id(), "vercel:anthropic/claude-test");
        assert!(!format!("{p:?}").contains(fake_key));

        let mut deltas: Vec<StreamDelta> = Vec::new();
        let timing = p
            .stream(&make_req(), &mut |d| {
                deltas.push(d);
                ControlFlow::Continue(())
            })
            .await
            .expect("ok");
        assert_eq!(deltas.len(), 1);
        assert_eq!(deltas[0].text, "done\n");
        assert_eq!(timing.input_tokens, Some(11));
        assert_eq!(timing.output_tokens, Some(4));
        assert_eq!(p.recipients(), vec!["vercel", "anthropic", "Bedrock"]);

        let raw = rx.await.expect("req");
        let (hdrs, body) = raw.split_once("\r\n\r\n").expect("split");
        assert!(hdrs.starts_with("POST /v1/chat/completions HTTP/1.1"));
        assert!(
            hdrs.to_ascii_lowercase()
                .contains(&format!("authorization: bearer {fake_key}"))
        );
        let json: serde_json::Value = serde_json::from_str(body).expect("json");
        assert_eq!(
            json["providerOptions"]["gateway"]["zeroDataRetention"],
            true
        );
        assert_eq!(
            json["providerOptions"]["gateway"]["disallowPromptTraining"],
            true
        );
    }

    #[tokio::test]
    async fn rejects_truncation_done_without_stop_length_content_filter_redirect_and_scrubs_key() {
        // EOF truncation
        let trunc_url = spawn_server(|mut sock| async move {
            let _ = read_req(&mut sock).await;
            let body = "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"half\"}}]}\r\n\r\n";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = sock.write_all(resp.as_bytes()).await;
        })
        .await;
        let mut tcfg = VercelConfig::new("openai/gpt-test", "vck_fake_trunc_001");
        tcfg.base_url = trunc_url.clone();
        let tp = VercelProvider::new_with_bound_origin_for_test(
            tcfg,
            KeyOrigin::parse(&trunc_url).expect("orig"),
            SharedRedactor::new(PrivacyRedactor::new()),
        )
        .expect("ok");
        assert_eq!(
            tp.stream(&make_req(), &mut |_| ControlFlow::Continue(()))
                .await
                .expect_err("truncated must fail")
                .kind,
            ProviderErrorKind::BadResponse
        );

        // [DONE] without stop
        let done_url = spawn_server(|mut sock| async move {
            let _ = read_req(&mut sock).await;
            let body = "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"x\"}}]}\r\n\r\ndata: [DONE]\r\n\r\n";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = sock.write_all(resp.as_bytes()).await;
        })
        .await;
        let mut dcfg = VercelConfig::new("openai/gpt-test", "vck_fake_done_002");
        dcfg.base_url = done_url.clone();
        let dp = VercelProvider::new_with_bound_origin_for_test(
            dcfg,
            KeyOrigin::parse(&done_url).expect("orig"),
            SharedRedactor::new(PrivacyRedactor::new()),
        )
        .expect("ok");
        assert_eq!(
            dp.stream(&make_req(), &mut |_| ControlFlow::Continue(()))
                .await
                .expect_err("[DONE] without stop must fail")
                .kind,
            ProviderErrorKind::BadResponse
        );

        // length and content_filter
        for (reason, expected) in [
            ("length", ProviderErrorKind::BadResponse),
            ("content_filter", ProviderErrorKind::Cancelled),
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
            let mut rcfg = VercelConfig::new("openai/gpt-test", "vck_fake_stop_003");
            rcfg.base_url = url.clone();
            let rp = VercelProvider::new_with_bound_origin_for_test(
                rcfg,
                KeyOrigin::parse(&url).expect("orig"),
                SharedRedactor::new(PrivacyRedactor::new()),
            )
            .expect("ok");
            assert_eq!(
                rp.stream(&make_req(), &mut |_| ControlFlow::Continue(()))
                    .await
                    .expect_err("non-stop must fail")
                    .kind,
                expected
            );
        }

        // 302 redirect blocked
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
                    "HTTP/1.1 302 Found\r\nLocation: {evil}/v1/chat/completions\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        })
        .await;
        let mut rcfg = VercelConfig::new("openai/gpt-test", "vck_fake_redir_004");
        rcfg.base_url = redir.clone();
        let rp = VercelProvider::new_with_bound_origin_for_test(
            rcfg,
            KeyOrigin::parse(&redir).expect("orig"),
            SharedRedactor::new(PrivacyRedactor::new()),
        )
        .expect("ok");
        assert!(
            rp.stream(&make_req(), &mut |_| ControlFlow::Continue(()))
                .await
                .is_err()
        );
        assert_eq!(evil_hits.load(Ordering::SeqCst), 0);

        // 401 key leak straddling 2048-char cut
        let fake_key = "vck_fake_vercel_secret_KEY_667788";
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
        let mut acfg = VercelConfig::new("openai/gpt-test", fake_key);
        acfg.base_url = auth_url.clone();
        let ap = VercelProvider::new_with_bound_origin_for_test(
            acfg,
            KeyOrigin::parse(&auth_url).expect("orig"),
            SharedRedactor::new(PrivacyRedactor::new()),
        )
        .expect("ok");
        let err = ap
            .stream(&make_req(), &mut |_| ControlFlow::Continue(()))
            .await
            .expect_err("401 must fail");
        assert_eq!(err.kind, ProviderErrorKind::Auth);
        assert!(!err.message.contains("fake_vercel"));
        assert!(!err.message.contains("667788"));
    }
}
