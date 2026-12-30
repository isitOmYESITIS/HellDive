//! DeepSeek Chat Completions SSE adapter (`POST /chat/completions`).
//!
//! Verified against DeepSeek's official API documentation:
//! - Endpoint: `https://api.deepseek.com/chat/completions` (also accepts
//!   `/v1/chat/completions`).
//! - API keys are required, trimmed and registered with [`SharedRedactor`]
//!   immediately, sent only in the `Authorization: Bearer` header, and **always
//!   bound inside [`DeepSeekProvider::new`] to `https://api.deepseek.com:443`**
//!   (callers cannot override the bound origin).
//! - `disable_thinking` defaults to `true`, sending `"thinking": { "type":
//!   "disabled" }`; any streamed `delta.reasoning_content` is skipped.
//! - `supports_vision` defaults to `false`, failing closed on requests carrying
//!   image frames until a vision-capable model is explicitly enabled.
//! - **Data retention note:** DeepSeek's Chat Completions API does not document
//!   a per-request `"store": false` parameter; prompt retention is governed by
//!   DeepSeek's platform privacy policy and account terms.
//! - Reuses [`OpenAiCompatProvider`] for SSE framing, redirect blocking,
//!   bounded error scrubbing, and strict `finish_reason == "stop"` completion
//!   checks (`"length"`, `"content_filter"`, `"tool_calls"`, `[DONE]` without
//!   `"stop"`, and EOF truncation all fail).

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
use crate::openai_compat::{OpenAiCompatConfig, OpenAiCompatProvider};

/// Official DeepSeek API origin (keys are fixed to this exact origin).
pub const DEEPSEEK_DEFAULT_BASE_URL: &str = "https://api.deepseek.com";

/// DeepSeek Chat Completions endpoint path.
pub const DEEPSEEK_CHAT_COMPLETIONS_PATH: &str = "/chat/completions";

/// Configuration for [`DeepSeekProvider`]. `Debug` redacts `api_key`.
#[derive(Clone)]
pub struct DeepSeekConfig {
    pub model: String,
    pub api_key: String,
    pub base_url: String,
    /// Defaults to `true` (`"thinking": { "type": "disabled" }`).
    pub disable_thinking: bool,
    /// Defaults to `false` so image frames fail closed unless opted in.
    pub supports_vision: bool,
    pub coord_space: DeclaredCoordSpace,
    pub request_timeout: Duration,
    pub idle_timeout: Duration,
    pub blip_delay: Duration,
}

impl fmt::Debug for DeepSeekConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeepSeekConfig")
            .field("model", &self.model)
            .field("api_key", &"[REDACTED]")
            .field("base_url", &self.base_url)
            .field("disable_thinking", &self.disable_thinking)
            .field("supports_vision", &self.supports_vision)
            .field("coord_space", &self.coord_space)
            .field("request_timeout", &self.request_timeout)
            .field("idle_timeout", &self.idle_timeout)
            .field("blip_delay", &self.blip_delay)
            .finish()
    }
}

impl DeepSeekConfig {
    /// Creates a DeepSeek config targeting `https://api.deepseek.com` with
    /// thinking disabled and vision off by default.
    #[must_use]
    pub fn new(model: impl Into<String>, api_key: impl Into<String>) -> Self {
        Self {
            model: model.into(),
            api_key: api_key.into(),
            base_url: DEEPSEEK_DEFAULT_BASE_URL.to_owned(),
            disable_thinking: true,
            supports_vision: false,
            coord_space: DeclaredCoordSpace::Pixels,
            request_timeout: DEFAULT_REQUEST_TIMEOUT,
            idle_timeout: DEFAULT_IDLE_TIMEOUT,
            blip_delay: DEFAULT_BLIP_DELAY,
        }
    }
}

/// Zero-SDK streaming DeepSeek adapter backed by [`OpenAiCompatProvider`].
#[derive(Debug)]
pub struct DeepSeekProvider {
    inner: OpenAiCompatProvider,
}

impl DeepSeekProvider {
    /// Constructs a DeepSeek provider whose API key is strictly bound to
    /// `https://api.deepseek.com:443`.
    pub fn new(config: DeepSeekConfig, redactor: SharedRedactor) -> Result<Self, ProviderError> {
        let fixed_origin = KeyOrigin::parse(DEEPSEEK_DEFAULT_BASE_URL)?;
        Self::with_bound_origin(config, fixed_origin, redactor)
    }

    #[cfg(test)]
    pub(crate) fn new_with_bound_origin_for_test(
        config: DeepSeekConfig,
        bound_origin: KeyOrigin,
        redactor: SharedRedactor,
    ) -> Result<Self, ProviderError> {
        Self::with_bound_origin(config, bound_origin, redactor)
    }

    fn with_bound_origin(
        config: DeepSeekConfig,
        bound_origin: KeyOrigin,
        redactor: SharedRedactor,
    ) -> Result<Self, ProviderError> {
        let mut inner_cfg =
            OpenAiCompatConfig::new("deepseek", "DeepSeek", config.model, config.base_url);
        inner_cfg.chat_path = DEEPSEEK_CHAT_COMPLETIONS_PATH.to_owned();
        inner_cfg.api_key = Some(config.api_key);
        inner_cfg.key_bound_origin = Some(bound_origin);
        inner_cfg.require_api_key = true;
        inner_cfg.supports_vision = config.supports_vision;
        inner_cfg.coord_space = config.coord_space;
        inner_cfg.allow_cleartext_remote = false;
        inner_cfg.request_timeout = config.request_timeout;
        inner_cfg.idle_timeout = config.idle_timeout;
        inner_cfg.blip_delay = config.blip_delay;
        if config.disable_thinking {
            inner_cfg
                .extra_body
                .insert("thinking".to_owned(), json!({ "type": "disabled" }));
        }
        Ok(Self {
            inner: OpenAiCompatProvider::new(inner_cfg, redactor)?,
        })
    }

    #[must_use]
    pub fn recipients(&self) -> Vec<String> {
        self.inner.recipients()
    }
}

impl Provider for DeepSeekProvider {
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
    use helldive_protocol::media::{MediaFrame, MediaHeader, MediaKind};
    use helldive_protocol::traits::{Provider, ProviderErrorKind, ProviderRequest, StreamDelta};
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    use tokio::net::TcpListener;
    use tokio::sync::oneshot;

    use super::{DeepSeekConfig, DeepSeekProvider};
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
            system: "Respond with one line.".to_owned(),
            prompt: "scroll".to_owned(),
            frames,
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
    fn public_new_binds_key_to_official_deepseek_origin() {
        let redactor = SharedRedactor::new(PrivacyRedactor::new());

        let empty = DeepSeekConfig::new("deepseek-chat", "   ");
        assert!(DeepSeekProvider::new(empty, redactor.clone()).is_err());

        for bad_url in [
            "https://api.deepseek.com.evil.test",
            "https://api.deepseek.com:8443",
            "http://api.deepseek.com",
            "http://127.0.0.1:1234",
            "https://evil.test",
        ] {
            let mut cfg = DeepSeekConfig::new("deepseek-chat", "sk-fake-deepseek-origin-000");
            cfg.base_url = bad_url.to_owned();
            assert!(
                DeepSeekProvider::new(cfg, redactor.clone()).is_err(),
                "expected origin rejection for {bad_url}"
            );
        }

        // Official host with explicit default port is accepted.
        let mut ok_cfg = DeepSeekConfig::new("deepseek-chat", "sk-fake-deepseek-origin-001");
        ok_cfg.base_url = "https://api.deepseek.com:443".to_owned();
        assert!(DeepSeekProvider::new(ok_cfg, redactor).is_ok());
    }

    #[tokio::test]
    async fn streams_stop_sends_thinking_disabled_and_rejects_vision_by_default() {
        let fake_key = "sk-fake-deepseek-stream-123456";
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
                    "data: {\"choices\":[{\"index\":0,\"delta\":{\"reasoning_content\":\"cot\"},\"finish_reason\":null}]}\r\n\r\n",
                    "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"done\\n\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":3}}\r\n\r\n",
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

        let mut cfg = DeepSeekConfig::new("deepseek-chat", fake_key);
        assert!(!cfg.supports_vision);
        cfg.base_url = url.clone();
        let origin = KeyOrigin::parse(&url).expect("origin");
        let p = DeepSeekProvider::new_with_bound_origin_for_test(
            cfg,
            origin,
            SharedRedactor::new(PrivacyRedactor::new()),
        )
        .expect("ok");
        assert_eq!(p.id(), "deepseek:deepseek-chat");
        assert!(!format!("{p:?}").contains(fake_key));

        // Vision is off by default, so image frames fail closed.
        assert_eq!(
            p.stream(&make_req(true), &mut |_| ControlFlow::Continue(()))
                .await
                .expect_err("frames must fail when vision disabled")
                .kind,
            ProviderErrorKind::BadResponse
        );

        let mut deltas: Vec<StreamDelta> = Vec::new();
        let timing = p
            .stream(&make_req(false), &mut |d| {
                deltas.push(d);
                ControlFlow::Continue(())
            })
            .await
            .expect("ok");
        assert_eq!(deltas.len(), 1);
        assert_eq!(deltas[0].text, "done\n");
        assert_eq!(timing.input_tokens, Some(10));
        assert_eq!(timing.output_tokens, Some(3));

        let raw = rx.await.expect("req");
        let (hdrs, body) = raw.split_once("\r\n\r\n").expect("split");
        assert!(hdrs.starts_with("POST /chat/completions HTTP/1.1"));
        assert!(
            hdrs.to_ascii_lowercase()
                .contains(&format!("authorization: bearer {fake_key}"))
        );
        let json: serde_json::Value = serde_json::from_str(body).expect("json");
        assert_eq!(json["thinking"]["type"], "disabled");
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
        let mut tcfg = DeepSeekConfig::new("deepseek-chat", "sk-fake-ds-trunc-001");
        tcfg.base_url = trunc_url.clone();
        let tp = DeepSeekProvider::new_with_bound_origin_for_test(
            tcfg,
            KeyOrigin::parse(&trunc_url).expect("orig"),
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
        let mut dcfg = DeepSeekConfig::new("deepseek-chat", "sk-fake-ds-done-002");
        dcfg.base_url = done_url.clone();
        let dp = DeepSeekProvider::new_with_bound_origin_for_test(
            dcfg,
            KeyOrigin::parse(&done_url).expect("orig"),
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
            let mut rcfg = DeepSeekConfig::new("deepseek-chat", "sk-fake-ds-stop-003");
            rcfg.base_url = url.clone();
            let rp = DeepSeekProvider::new_with_bound_origin_for_test(
                rcfg,
                KeyOrigin::parse(&url).expect("orig"),
                SharedRedactor::new(PrivacyRedactor::new()),
            )
            .expect("ok");
            assert_eq!(
                rp.stream(&make_req(false), &mut |_| ControlFlow::Continue(()))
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
                    "HTTP/1.1 302 Found\r\nLocation: {evil}/chat/completions\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        })
        .await;
        let mut rcfg = DeepSeekConfig::new("deepseek-chat", "sk-fake-ds-redir-004");
        rcfg.base_url = redir.clone();
        let rp = DeepSeekProvider::new_with_bound_origin_for_test(
            rcfg,
            KeyOrigin::parse(&redir).expect("orig"),
            SharedRedactor::new(PrivacyRedactor::new()),
        )
        .expect("ok");
        assert!(
            rp.stream(&make_req(false), &mut |_| ControlFlow::Continue(()))
                .await
                .is_err()
        );
        assert_eq!(evil_hits.load(Ordering::SeqCst), 0);

        // 401 key leak straddling 2048-char cut
        let fake_key = "sk-fake-deepseek-secret-KEY-991122";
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
        let mut acfg = DeepSeekConfig::new("deepseek-chat", fake_key);
        acfg.base_url = auth_url.clone();
        let ap = DeepSeekProvider::new_with_bound_origin_for_test(
            acfg,
            KeyOrigin::parse(&auth_url).expect("orig"),
            SharedRedactor::new(PrivacyRedactor::new()),
        )
        .expect("ok");
        let err = ap
            .stream(&make_req(false), &mut |_| ControlFlow::Continue(()))
            .await
            .expect_err("401 must fail");
        assert_eq!(err.kind, ProviderErrorKind::Auth);
        assert!(!err.message.contains("fake-deepseek"));
        assert!(!err.message.contains("991122"));
    }
}
