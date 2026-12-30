//! vLLM OpenAI-compatible Chat Completions SSE adapter
//! (`POST /v1/chat/completions`).
//!
//! Verified against vLLM's OpenAI-compatible server documentation:
//! - Defaults to loopback (`http://127.0.0.1:8000`), bypassing system proxies
//!   via [`build_http_client`](crate::http::build_http_client).
//! - No API key is required. When `api_key` is provided (e.g. for an
//!   authenticated vLLM deployment), it **must** carry a matching
//!   [`KeyOrigin`] (`scheme`, `host`, and effective `port`), is registered with
//!   [`SharedRedactor`] immediately, and is sent only in the `Authorization:
//!   Bearer` header.
//! - Custom non-loopback base URLs must use HTTPS (`allow_cleartext_remote`
//!   defaults to `false`).
//! - Supports optional `reasoning_effort` (`"none"`, `"low"`, `"medium"`,
//!   `"high"`) and skips streamed `delta.reasoning` / `delta.reasoning_content`
//!   fields so internal reasoning never enters the command parser.
//! - **Data retention note:** vLLM's `/v1/chat/completions` endpoint does not
//!   document a per-request `"store": false` parameter; self-hosted instances
//!   keep prompts and screenshots on the host server.
//! - Reuses [`OpenAiCompatProvider`] for SSE framing, redirect blocking,
//!   bounded error scrubbing, and strict `finish_reason == "stop"` completion
//!   checks.

use std::fmt;
use std::ops::ControlFlow;
use std::time::Duration;

use helldive_privacy::SharedRedactor;
use helldive_protocol::traits::{
    BoxFuture, DeclaredCoordSpace, Provider, ProviderError, ProviderRequest, ProviderTiming,
    StreamDelta,
};

use crate::http::{DEFAULT_BLIP_DELAY, DEFAULT_IDLE_TIMEOUT, DEFAULT_REQUEST_TIMEOUT, KeyOrigin};
use crate::openai_compat::{
    DEFAULT_CHAT_COMPLETIONS_PATH, OpenAiCompatConfig, OpenAiCompatProvider,
};

/// Default local vLLM loopback origin.
pub const VLLM_DEFAULT_BASE_URL: &str = "http://127.0.0.1:8000";

/// Configuration for [`VllmProvider`]. `Debug` redacts `api_key`.
#[derive(Clone)]
pub struct VllmConfig {
    pub model: String,
    pub base_url: String,
    pub api_key: Option<String>,
    /// Required whenever `api_key` is `Some`. Must match `base_url`'s
    /// `(scheme, host, effective_port)` exactly.
    pub key_bound_origin: Option<KeyOrigin>,
    pub supports_vision: bool,
    pub reasoning_effort: Option<String>,
    pub coord_space: DeclaredCoordSpace,
    pub allow_cleartext_remote: bool,
    pub request_timeout: Duration,
    pub idle_timeout: Duration,
    pub blip_delay: Duration,
}

impl fmt::Debug for VllmConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let key_dbg = self.api_key.as_ref().map(|_| "[REDACTED]");
        f.debug_struct("VllmConfig")
            .field("model", &self.model)
            .field("base_url", &self.base_url)
            .field("api_key", &key_dbg)
            .field("key_bound_origin", &self.key_bound_origin)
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

impl VllmConfig {
    /// Creates a vLLM config defaulting to loopback with no API key.
    #[must_use]
    pub fn new(model: impl Into<String>) -> Self {
        Self {
            model: model.into(),
            base_url: VLLM_DEFAULT_BASE_URL.to_owned(),
            api_key: None,
            key_bound_origin: None,
            supports_vision: true,
            reasoning_effort: None,
            coord_space: DeclaredCoordSpace::Pixels,
            allow_cleartext_remote: false,
            request_timeout: DEFAULT_REQUEST_TIMEOUT,
            idle_timeout: DEFAULT_IDLE_TIMEOUT,
            blip_delay: DEFAULT_BLIP_DELAY,
        }
    }
}

/// Zero-SDK streaming vLLM adapter backed by [`OpenAiCompatProvider`].
#[derive(Debug)]
pub struct VllmProvider {
    inner: OpenAiCompatProvider,
}

impl VllmProvider {
    pub fn new(config: VllmConfig, redactor: SharedRedactor) -> Result<Self, ProviderError> {
        let mut inner_cfg = OpenAiCompatConfig::new("vllm", "vLLM", config.model, config.base_url);
        inner_cfg.chat_path = DEFAULT_CHAT_COMPLETIONS_PATH.to_owned();
        inner_cfg.api_key = config.api_key;
        inner_cfg.key_bound_origin = config.key_bound_origin;
        inner_cfg.require_api_key = false;
        inner_cfg.supports_vision = config.supports_vision;
        inner_cfg.reasoning_effort = config.reasoning_effort;
        inner_cfg.coord_space = config.coord_space;
        inner_cfg.allow_cleartext_remote = config.allow_cleartext_remote;
        inner_cfg.request_timeout = config.request_timeout;
        inner_cfg.idle_timeout = config.idle_timeout;
        inner_cfg.blip_delay = config.blip_delay;
        Ok(Self {
            inner: OpenAiCompatProvider::new(inner_cfg, redactor)?,
        })
    }

    #[must_use]
    pub fn recipients(&self) -> Vec<String> {
        self.inner.recipients()
    }
}

impl Provider for VllmProvider {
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

    use super::{VllmConfig, VllmProvider};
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
    fn enforces_https_and_strict_key_origin_binding() {
        let redactor = SharedRedactor::new(PrivacyRedactor::new());

        let mut remote_http = VllmConfig::new("qwen/vllm-test");
        remote_http.base_url = "http://vllm.example.test:8000".to_owned();
        assert!(VllmProvider::new(remote_http, redactor.clone()).is_err());

        let mut unbound_key = VllmConfig::new("qwen/vllm-test");
        unbound_key.api_key = Some("fake-vllm-key-123".to_owned());
        assert!(VllmProvider::new(unbound_key, redactor.clone()).is_err());

        for bad_url in [
            "https://vllm.example.test:8443",
            "http://vllm.example.test",
            "https://vllm.example.test.evil.test",
        ] {
            let mut cfg = VllmConfig::new("qwen/vllm-test");
            cfg.base_url = bad_url.to_owned();
            cfg.api_key = Some("fake-vllm-key-456".to_owned());
            cfg.key_bound_origin =
                Some(KeyOrigin::parse("https://vllm.example.test").expect("origin"));
            assert!(
                VllmProvider::new(cfg, redactor.clone()).is_err(),
                "expected origin rejection for {bad_url}"
            );
        }
    }

    #[tokio::test]
    async fn streams_stop_without_key_sends_reasoning_effort_and_skips_reasoning() {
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
                    "data: {\"choices\":[{\"index\":0,\"delta\":{\"reasoning\":\"cot\",\"reasoning_content\":\"cot2\"},\"finish_reason\":null}]}\r\n\r\n",
                    "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"done\\n\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":14,\"completion_tokens\":5}}\r\n\r\n",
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

        let mut cfg = VllmConfig::new("Qwen/Qwen2.5-VL");
        cfg.base_url = url;
        cfg.reasoning_effort = Some("low".to_owned());
        let p = VllmProvider::new(cfg, SharedRedactor::new(PrivacyRedactor::new())).expect("ok");
        assert_eq!(p.id(), "vllm:Qwen/Qwen2.5-VL");
        assert_eq!(p.recipients(), vec!["vllm", "Qwen"]);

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
        assert_eq!(timing.input_tokens, Some(14));
        assert_eq!(timing.output_tokens, Some(5));

        let raw = rx.await.expect("req");
        let (hdrs, body) = raw.split_once("\r\n\r\n").expect("split");
        assert!(hdrs.starts_with("POST /v1/chat/completions HTTP/1.1"));
        assert!(!hdrs.to_ascii_lowercase().contains("authorization:"));
        let json: serde_json::Value = serde_json::from_str(body).expect("json");
        assert_eq!(json["reasoning_effort"], "low");
    }

    #[tokio::test]
    async fn rejects_truncation_done_without_stop_length_redirect_and_scrubs_optional_key() {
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
        let mut tcfg = VllmConfig::new("m");
        tcfg.base_url = trunc_url;
        let tp = VllmProvider::new(tcfg, SharedRedactor::new(PrivacyRedactor::new())).expect("ok");
        assert_eq!(
            tp.stream(&make_req(), &mut |_| ControlFlow::Continue(()))
                .await
                .expect_err("truncated stream must fail")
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
        let mut dcfg = VllmConfig::new("m");
        dcfg.base_url = done_url;
        let dp = VllmProvider::new(dcfg, SharedRedactor::new(PrivacyRedactor::new())).expect("ok");
        assert_eq!(
            dp.stream(&make_req(), &mut |_| ControlFlow::Continue(()))
                .await
                .expect_err("[DONE] without stop must fail")
                .kind,
            ProviderErrorKind::BadResponse
        );

        // finish_reason: length
        let len_url = spawn_server(|mut sock| async move {
            let _ = read_req(&mut sock).await;
            let body = "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"x\"},\"finish_reason\":\"length\"}]}\r\n\r\n";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = sock.write_all(resp.as_bytes()).await;
        })
        .await;
        let mut lcfg = VllmConfig::new("m");
        lcfg.base_url = len_url;
        let lp = VllmProvider::new(lcfg, SharedRedactor::new(PrivacyRedactor::new())).expect("ok");
        assert_eq!(
            lp.stream(&make_req(), &mut |_| ControlFlow::Continue(()))
                .await
                .expect_err("length must fail")
                .kind,
            ProviderErrorKind::BadResponse
        );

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
        let mut rcfg = VllmConfig::new("m");
        rcfg.base_url = redir;
        let rp = VllmProvider::new(rcfg, SharedRedactor::new(PrivacyRedactor::new())).expect("ok");
        assert!(
            rp.stream(&make_req(), &mut |_| ControlFlow::Continue(()))
                .await
                .is_err()
        );
        assert_eq!(evil_hits.load(Ordering::SeqCst), 0);

        // Optional key leak in 401 body straddling 2048-char cut
        let fake_key = "fake-vllm-opt-KEY-334455";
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
        let mut acfg = VllmConfig::new("m");
        acfg.base_url = auth_url.clone();
        acfg.api_key = Some(fake_key.to_owned());
        acfg.key_bound_origin = Some(KeyOrigin::parse(&auth_url).expect("origin"));
        let ap = VllmProvider::new(acfg, SharedRedactor::new(PrivacyRedactor::new())).expect("ok");
        assert!(!format!("{ap:?}").contains(fake_key));
        let err = ap
            .stream(&make_req(), &mut |_| ControlFlow::Continue(()))
            .await
            .expect_err("401 must fail");
        assert_eq!(err.kind, ProviderErrorKind::Auth);
        assert!(!err.message.contains("fake-vllm"));
        assert!(!err.message.contains("334455"));
    }
}
