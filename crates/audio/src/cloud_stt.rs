//! Zero-SDK HTTP STT adapters (feature `cloud-stt`):
//! - `openai:<model>` (e.g. `openai:gpt-4o-mini-transcribe`)
//! - Groq / custom OpenAI-compatible `/audio/transcriptions`
//! - `deepseek:asr` (`POST https://api.deepseek.com/v1/tools/asr`)
//! - `gemini:<model>` (`POST .../v1beta/models/{model}:generateContent`)
//! - `whisper-local` (literal `127.0.0.1` / `::1` only)
//!
//! Security invariants:
//! - Redirects are disabled (`Policy::none()`) so API keys and audio bytes only
//!   hit the configured origin.
//! - Non-loopback endpoints strictly require `https://`.
//! - Secret API keys are scrubbed from returned error messages.
//! - DeepSeek ASR enforces the documented 8 MiB / 120 s WAV limits client-side.

use std::net::IpAddr;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use helldive_protocol::traits::BoxFuture;
use reqwest::Client;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, HeaderValue};
use reqwest::redirect::Policy;
use serde_json::{Value, json};

use crate::fakes::{AudioError, SttBackend, SttResult};
use crate::whisper_local::{encode_wav_pcm16, validate_whisper_local_url};

pub const OPENAI_AUDIO_BASE_URL: &str = "https://api.openai.com/v1";
pub const GROQ_AUDIO_BASE_URL: &str = "https://api.groq.com/openai/v1";
pub const DEEPSEEK_ASR_URL: &str = "https://api.deepseek.com/v1/tools/asr";
pub const GEMINI_AUDIO_BASE_URL: &str = "https://generativelanguage.googleapis.com/v1beta";

const DEFAULT_STT_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_DEFAULT_WAV_BYTES: usize = 25 * 1024 * 1024;
const MAX_DEEPSEEK_WAV_BYTES: usize = 8 * 1024 * 1024;
const MAX_DEEPSEEK_DURATION_SECS: u64 = 120;
const MAX_ERROR_BODY_BYTES: usize = 2048;

fn stt_err(code: &str, message: impl Into<String>) -> AudioError {
    AudioError {
        code: code.to_owned(),
        message: message.into(),
    }
}

fn scrub_secret(text: &str, secret: Option<&str>) -> String {
    let mut out = text.to_owned();
    if let Some(key) = secret.map(str::trim).filter(|k| !k.is_empty()) {
        out = out.replace(key, "[REDACTED]");
    }
    if out.len() > MAX_ERROR_BODY_BYTES {
        let mut end = MAX_ERROR_BODY_BYTES;
        while !out.is_char_boundary(end) {
            end -= 1;
        }
        out.truncate(end);
    }
    out
}

fn build_http_client(timeout: Duration) -> Result<Client, AudioError> {
    Client::builder()
        .redirect(Policy::none())
        .timeout(timeout)
        .build()
        .map_err(|e| stt_err("http_client_failed", e.to_string()))
}

fn validate_endpoint_url(raw: &str, allow_http_loopback: bool) -> Result<String, AudioError> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty()
        || trimmed
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '\\' | '?' | '#'))
    {
        return Err(stt_err("invalid_stt_url", "STT endpoint URL is invalid"));
    }
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return Err(stt_err(
            "invalid_stt_url",
            "STT endpoint URL must include scheme",
        ));
    };
    let authority = rest.split('/').next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return Err(stt_err(
            "invalid_stt_url",
            "STT endpoint authority is invalid",
        ));
    }
    if scheme.eq_ignore_ascii_case("https") {
        return Ok(trimmed.to_owned());
    }
    if allow_http_loopback && scheme.eq_ignore_ascii_case("http") {
        let host = if authority.starts_with('[') {
            let Some(close) = authority.find(']') else {
                return Err(stt_err("invalid_stt_url", "malformed IPv6 host"));
            };
            &authority[1..close]
        } else {
            authority.split(':').next().unwrap_or(authority)
        };
        let is_loopback = host.eq_ignore_ascii_case("localhost")
            || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback());
        if is_loopback {
            return Ok(trimmed.to_owned());
        }
    }
    Err(stt_err(
        "cleartext_stt_refused",
        "non-loopback STT endpoints must use https://",
    ))
}

fn validate_model_segment(model: &str) -> Result<String, AudioError> {
    let m = model.trim();
    if m.is_empty()
        || m.len() > 128
        || !m
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return Err(stt_err(
            "invalid_stt_model",
            "STT model identifier contains disallowed characters",
        ));
    }
    Ok(m.to_owned())
}

/// Builds a deterministic RFC 7578 `multipart/form-data` payload without
/// pulling in extra `reqwest` feature flags.
fn build_multipart_wav(fields: &[(&str, &str)], wav_bytes: &[u8]) -> (String, Vec<u8>) {
    let boundary = "----helldive-stt-7c9f2a4b6e1d";
    let mut body = Vec::with_capacity(wav_bytes.len() + 512);
    for (name, value) in fields {
        let clean_val = value.replace(['\r', '\n'], "");
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n{clean_val}\r\n")
                .as_bytes(),
        );
    }
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        b"Content-Disposition: form-data; name=\"file\"; filename=\"speech.wav\"\r\n",
    );
    body.extend_from_slice(b"Content-Type: audio/wav\r\n\r\n");
    body.extend_from_slice(wav_bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}

async fn read_json_text_response(
    resp: reqwest::Response,
    secret: Option<&str>,
    extract_gemini: bool,
) -> Result<String, AudioError> {
    let status = resp.status();
    if status.is_redirection() {
        return Err(stt_err(
            "stt_redirect_blocked",
            format!("STT endpoint returned redirect {status} (blocked)"),
        ));
    }
    let body = resp
        .bytes()
        .await
        .map_err(|e| stt_err("stt_read_failed", scrub_secret(&e.to_string(), secret)))?;
    let text_body = String::from_utf8_lossy(&body);
    if !status.is_success() {
        return Err(stt_err(
            "stt_http_error",
            format!("HTTP {status}: {}", scrub_secret(&text_body, secret)),
        ));
    }
    let parsed: Value = serde_json::from_slice(&body)
        .map_err(|e| stt_err("stt_bad_json", format!("invalid STT JSON: {e}")))?;
    let transcript = if extract_gemini {
        parsed
            .pointer("/candidates/0/content/parts/0/text")
            .and_then(Value::as_str)
    } else {
        parsed.get("text").and_then(Value::as_str)
    };
    transcript.map(|s| s.trim().to_owned()).ok_or_else(|| {
        stt_err(
            "stt_missing_text",
            "STT JSON response lacked transcript text",
        )
    })
}

/// OpenAI / Groq / OpenAI-compatible `/audio/transcriptions` STT adapter.
pub struct OpenAiCompatSttBackend {
    id: String,
    endpoint_url: String,
    model: String,
    api_key: Option<String>,
    client: Client,
}

impl OpenAiCompatSttBackend {
    pub fn openai(
        model: impl Into<String>,
        api_key: impl Into<String>,
    ) -> Result<Self, AudioError> {
        Self::new("openai", OPENAI_AUDIO_BASE_URL, model, Some(api_key.into()))
    }

    pub fn groq(model: impl Into<String>, api_key: impl Into<String>) -> Result<Self, AudioError> {
        Self::new("groq", GROQ_AUDIO_BASE_URL, model, Some(api_key.into()))
    }

    pub fn new(
        provider_label: &str,
        base_url: &str,
        model: impl Into<String>,
        api_key: Option<String>,
    ) -> Result<Self, AudioError> {
        let base = validate_endpoint_url(base_url, true)?;
        let model = validate_model_segment(&model.into())?;
        let trimmed_key = api_key
            .map(|k| k.trim().to_owned())
            .filter(|k| !k.is_empty());
        let endpoint_url = format!("{base}/audio/transcriptions");
        Ok(Self {
            id: format!("{provider_label}:{model}"),
            endpoint_url,
            model,
            api_key: trimmed_key,
            client: build_http_client(DEFAULT_STT_TIMEOUT)?,
        })
    }
}

impl SttBackend for OpenAiCompatSttBackend {
    fn id(&self) -> &str {
        &self.id
    }

    fn transcribe<'a>(
        &'a self,
        pcm16: &'a [i16],
        sample_rate_hz: u32,
        language_hint: Option<&'a str>,
    ) -> BoxFuture<'a, Result<SttResult, AudioError>> {
        Box::pin(async move {
            let wav = encode_wav_pcm16(pcm16, sample_rate_hz)?;
            if wav.len() > MAX_DEFAULT_WAV_BYTES {
                return Err(stt_err("stt_payload_too_large", "WAV exceeds 25 MiB limit"));
            }
            let mut fields = vec![("model", self.model.as_str())];
            let lang_clean = language_hint.map(str::trim).filter(|s| !s.is_empty());
            if let Some(lang) = lang_clean {
                fields.push(("language", lang));
            }
            let (ct, body) = build_multipart_wav(&fields, &wav);
            let ct_val =
                HeaderValue::from_str(&ct).map_err(|e| stt_err("bad_header", e.to_string()))?;
            let mut req = self
                .client
                .post(&self.endpoint_url)
                .header(CONTENT_TYPE, ct_val)
                .body(body);
            if let Some(key) = &self.api_key {
                let auth = HeaderValue::from_str(&format!("Bearer {key}"))
                    .map_err(|e| stt_err("bad_header", e.to_string()))?;
                req = req.header(AUTHORIZATION, auth);
            }
            let resp = req.send().await.map_err(|e| {
                stt_err(
                    "stt_network_error",
                    scrub_secret(&e.to_string(), self.api_key.as_deref()),
                )
            })?;
            let text = read_json_text_response(resp, self.api_key.as_deref(), false).await?;
            Ok(SttResult {
                text,
                language: lang_clean.map(ToOwned::to_owned),
                backend_id: self.id.clone(),
            })
        })
    }
}

/// DeepSeek ASR adapter (`POST https://api.deepseek.com/v1/tools/asr`).
pub struct DeepSeekAsrBackend {
    endpoint_url: String,
    api_key: String,
    client: Client,
}

impl DeepSeekAsrBackend {
    pub fn new(api_key: impl Into<String>) -> Result<Self, AudioError> {
        let key = api_key.into().trim().to_owned();
        if key.is_empty() {
            return Err(stt_err(
                "missing_api_key",
                "DeepSeek ASR requires an API key",
            ));
        }
        Ok(Self {
            endpoint_url: DEEPSEEK_ASR_URL.to_owned(),
            api_key: key,
            client: build_http_client(DEFAULT_STT_TIMEOUT)?,
        })
    }
}

impl SttBackend for DeepSeekAsrBackend {
    fn id(&self) -> &str {
        "deepseek:asr"
    }

    fn transcribe<'a>(
        &'a self,
        pcm16: &'a [i16],
        sample_rate_hz: u32,
        _language_hint: Option<&'a str>,
    ) -> BoxFuture<'a, Result<SttResult, AudioError>> {
        Box::pin(async move {
            if sample_rate_hz == 0 {
                return Err(stt_err("invalid_sample_rate", "sample rate must be > 0"));
            }
            let max_samples = (sample_rate_hz as u64).saturating_mul(MAX_DEEPSEEK_DURATION_SECS);
            if (pcm16.len() as u64) > max_samples {
                return Err(stt_err(
                    "stt_duration_too_long",
                    "DeepSeek ASR accepts at most 120 seconds of audio",
                ));
            }
            let wav = encode_wav_pcm16(pcm16, sample_rate_hz)?;
            if wav.len() > MAX_DEEPSEEK_WAV_BYTES {
                return Err(stt_err(
                    "stt_payload_too_large",
                    "DeepSeek ASR accepts at most 8 MiB WAV payloads",
                ));
            }
            let (ct, body) = build_multipart_wav(&[], &wav);
            let ct_val =
                HeaderValue::from_str(&ct).map_err(|e| stt_err("bad_header", e.to_string()))?;
            let auth = HeaderValue::from_str(&format!("Bearer {}", self.api_key))
                .map_err(|e| stt_err("bad_header", e.to_string()))?;
            let resp = self
                .client
                .post(&self.endpoint_url)
                .header(CONTENT_TYPE, ct_val)
                .header(AUTHORIZATION, auth)
                .body(body)
                .send()
                .await
                .map_err(|e| {
                    stt_err(
                        "stt_network_error",
                        scrub_secret(&e.to_string(), Some(&self.api_key)),
                    )
                })?;
            let text = read_json_text_response(resp, Some(&self.api_key), false).await?;
            Ok(SttResult {
                text,
                language: None,
                backend_id: "deepseek:asr".to_owned(),
            })
        })
    }
}

/// Gemini multimodal audio transcription adapter (`gemini:<model>`).
pub struct GeminiSttBackend {
    id: String,
    endpoint_url: String,
    api_key: String,
    client: Client,
}

impl GeminiSttBackend {
    pub fn new(model: impl Into<String>, api_key: impl Into<String>) -> Result<Self, AudioError> {
        let model = validate_model_segment(&model.into())?;
        let key = api_key.into().trim().to_owned();
        if key.is_empty() {
            return Err(stt_err("missing_api_key", "Gemini STT requires an API key"));
        }
        Ok(Self {
            id: format!("gemini:{model}"),
            endpoint_url: format!("{GEMINI_AUDIO_BASE_URL}/models/{model}:generateContent"),
            api_key: key,
            client: build_http_client(DEFAULT_STT_TIMEOUT)?,
        })
    }
}

impl SttBackend for GeminiSttBackend {
    fn id(&self) -> &str {
        &self.id
    }

    fn transcribe<'a>(
        &'a self,
        pcm16: &'a [i16],
        sample_rate_hz: u32,
        language_hint: Option<&'a str>,
    ) -> BoxFuture<'a, Result<SttResult, AudioError>> {
        Box::pin(async move {
            let wav = encode_wav_pcm16(pcm16, sample_rate_hz)?;
            if wav.len() > MAX_DEFAULT_WAV_BYTES {
                return Err(stt_err("stt_payload_too_large", "WAV exceeds 25 MiB limit"));
            }
            let prompt = match language_hint.map(str::trim).filter(|s| !s.is_empty()) {
                Some(lang) => format!(
                    "Transcribe this speech verbatim in ISO 639-1 language `{lang}`. Output only the transcript text."
                ),
                None => {
                    "Transcribe this speech verbatim. Output only the transcript text.".to_owned()
                }
            };
            let payload = json!({
                "contents": [{
                    "parts": [
                        { "text": prompt },
                        {
                            "inline_data": {
                                "mime_type": "audio/wav",
                                "data": BASE64.encode(&wav),
                            }
                        }
                    ]
                }],
                "generationConfig": { "temperature": 0 }
            });
            let key_hdr = HeaderValue::from_str(&self.api_key)
                .map_err(|e| stt_err("bad_header", e.to_string()))?;
            let resp = self
                .client
                .post(&self.endpoint_url)
                .header("x-goog-api-key", key_hdr)
                .header(CONTENT_TYPE, HeaderValue::from_static("application/json"))
                .body(payload.to_string())
                .send()
                .await
                .map_err(|e| {
                    stt_err(
                        "stt_network_error",
                        scrub_secret(&e.to_string(), Some(&self.api_key)),
                    )
                })?;
            let text = read_json_text_response(resp, Some(&self.api_key), true).await?;
            Ok(SttResult {
                text,
                language: language_hint.map(ToOwned::to_owned),
                backend_id: self.id.clone(),
            })
        })
    }
}

/// Literal-loopback-only `whisper-local` server STT adapter (`POST /inference`).
pub struct WhisperLocalSttBackend {
    endpoint_url: String,
    client: Client,
}

impl WhisperLocalSttBackend {
    pub fn new(base_url: &str) -> Result<Self, AudioError> {
        let base = validate_whisper_local_url(base_url)?;
        Ok(Self {
            endpoint_url: format!("{base}/inference"),
            client: build_http_client(DEFAULT_STT_TIMEOUT)?,
        })
    }
}

impl SttBackend for WhisperLocalSttBackend {
    fn id(&self) -> &str {
        "whisper-local"
    }

    fn transcribe<'a>(
        &'a self,
        pcm16: &'a [i16],
        sample_rate_hz: u32,
        language_hint: Option<&'a str>,
    ) -> BoxFuture<'a, Result<SttResult, AudioError>> {
        Box::pin(async move {
            let wav = encode_wav_pcm16(pcm16, sample_rate_hz)?;
            let mut fields = vec![("response_format", "json")];
            let lang_clean = language_hint.map(str::trim).filter(|s| !s.is_empty());
            if let Some(lang) = lang_clean {
                fields.push(("language", lang));
            }
            let (ct, body) = build_multipart_wav(&fields, &wav);
            let ct_val =
                HeaderValue::from_str(&ct).map_err(|e| stt_err("bad_header", e.to_string()))?;
            let resp = self
                .client
                .post(&self.endpoint_url)
                .header(CONTENT_TYPE, ct_val)
                .body(body)
                .send()
                .await
                .map_err(|e| stt_err("stt_network_error", e.to_string()))?;
            let text = read_json_text_response(resp, None, false).await?;
            Ok(SttResult {
                text,
                language: lang_clean.map(ToOwned::to_owned),
                backend_id: "whisper-local".to_owned(),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{
        DeepSeekAsrBackend, GeminiSttBackend, OpenAiCompatSttBackend, WhisperLocalSttBackend,
        build_multipart_wav, scrub_secret, validate_endpoint_url, validate_model_segment,
    };

    #[test]
    fn validates_urls_models_multipart_and_redaction() {
        assert!(validate_endpoint_url("https://api.openai.com/v1", true).is_ok());
        assert!(validate_endpoint_url("http://127.0.0.1:8000/v1", true).is_ok());
        assert!(validate_endpoint_url("http://[::1]:8000/v1", true).is_ok());
        assert!(validate_endpoint_url("http://evil.example/v1", true).is_err());
        assert!(validate_endpoint_url("https://user:pass@api.openai.com/v1", true).is_err());
        assert!(validate_model_segment("gpt-4o-mini-transcribe").is_ok());
        assert!(validate_model_segment("../secret?x=1").is_err());
        assert!(DeepSeekAsrBackend::new("  ").is_err());
        assert!(GeminiSttBackend::new("gemini-2.5-flash", "").is_err());
        assert!(OpenAiCompatSttBackend::openai("gpt-4o-mini-transcribe", "sk-test").is_ok());
        assert!(WhisperLocalSttBackend::new("http://localhost:8178").is_err());
        assert!(WhisperLocalSttBackend::new("http://127.0.0.1:8178").is_ok());

        let (ct, body) = build_multipart_wav(&[("model", "m1\r\nbad")], b"RIFFtest");
        assert!(ct.starts_with("multipart/form-data; boundary="));
        let body_s = String::from_utf8_lossy(&body);
        assert!(body_s.contains("m1bad"));
        assert!(!body_s.contains("m1\r\nbad"));
        assert!(body_s.contains("filename=\"speech.wav\""));
        assert_eq!(
            scrub_secret("err key sk-12345 failed", Some("sk-12345")),
            "err key [REDACTED] failed"
        );
    }
}
