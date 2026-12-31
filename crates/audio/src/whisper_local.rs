//! Pure-Rust loopback-only `whisper-local` URL guard and PCM16 WAV encoder.

use std::net::IpAddr;

use crate::fakes::AudioError;

/// Validates a `whisper-local` endpoint URL, allowing **only literal
/// loopback IPs** (`127.0.0.1`, `::1`, `[::1]`) so DNS or remote hosts can
/// never capture local voice audio.
pub fn validate_whisper_local_url(raw: &str) -> Result<String, AudioError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '\\' | '?' | '#'))
    {
        return Err(AudioError {
            code: "invalid_whisper_url".to_owned(),
            message: "whisper-local URL is empty or contains invalid characters".to_owned(),
        });
    }
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return Err(AudioError {
            code: "invalid_whisper_url".to_owned(),
            message: "whisper-local URL must include http:// or https://".to_owned(),
        });
    };
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return Err(AudioError {
            code: "invalid_whisper_url".to_owned(),
            message: "whisper-local URL must use http:// or https://".to_owned(),
        });
    }
    let authority = rest.split('/').next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return Err(AudioError {
            code: "invalid_whisper_url".to_owned(),
            message: "whisper-local URL has invalid authority".to_owned(),
        });
    }
    let host = if authority.starts_with('[') {
        let Some(close) = authority.find(']') else {
            return Err(AudioError {
                code: "invalid_whisper_url".to_owned(),
                message: "malformed IPv6 host in whisper-local URL".to_owned(),
            });
        };
        let tail = &authority[close + 1..];
        if !tail.is_empty() {
            let port_str = tail.strip_prefix(':').ok_or_else(|| AudioError {
                code: "invalid_whisper_url".to_owned(),
                message: "malformed port after IPv6 host".to_owned(),
            })?;
            validate_port(port_str)?;
        }
        &authority[1..close]
    } else if let Some((h, port_str)) = authority.split_once(':') {
        validate_port(port_str)?;
        h
    } else {
        authority
    };
    let Ok(ip) = host.parse::<IpAddr>() else {
        return Err(AudioError {
            code: "non_literal_loopback".to_owned(),
            message: "whisper-local requires literal 127.0.0.1 or ::1 (no hostnames)".to_owned(),
        });
    };
    if !ip.is_loopback() {
        return Err(AudioError {
            code: "non_loopback_whisper_url".to_owned(),
            message: "whisper-local refuses non-loopback addresses".to_owned(),
        });
    }
    Ok(trimmed.trim_end_matches('/').to_owned())
}

fn validate_port(raw: &str) -> Result<u16, AudioError> {
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return Err(AudioError {
            code: "invalid_whisper_url".to_owned(),
            message: "whisper-local port must be numeric".to_owned(),
        });
    }
    let port = raw.parse::<u16>().map_err(|_| AudioError {
        code: "invalid_whisper_url".to_owned(),
        message: "whisper-local port out of range".to_owned(),
    })?;
    if port == 0 {
        return Err(AudioError {
            code: "invalid_whisper_url".to_owned(),
            message: "whisper-local port must be nonzero".to_owned(),
        });
    }
    Ok(port)
}

/// Encodes mono 16-bit PCM samples as a standard 44-byte RIFF/WAVE file.
pub fn encode_wav_pcm16(samples: &[i16], sample_rate_hz: u32) -> Result<Vec<u8>, AudioError> {
    if sample_rate_hz == 0 {
        return Err(AudioError {
            code: "invalid_sample_rate".to_owned(),
            message: "WAV sample rate must be nonzero".to_owned(),
        });
    }
    let data_bytes = samples.len().checked_mul(2).ok_or_else(|| AudioError {
        code: "wav_overflow".to_owned(),
        message: "WAV sample buffer overflowed usize".to_owned(),
    })?;
    let data_u32 = u32::try_from(data_bytes).map_err(|_| AudioError {
        code: "wav_too_large".to_owned(),
        message: "WAV audio exceeds 4 GiB RIFF limit".to_owned(),
    })?;
    let riff_size = 36u32.checked_add(data_u32).ok_or_else(|| AudioError {
        code: "wav_too_large".to_owned(),
        message: "WAV header size overflow".to_owned(),
    })?;
    let byte_rate = sample_rate_hz.saturating_mul(2);

    let mut out = Vec::with_capacity(44 + data_bytes);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // PCM chunk size
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM format
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&sample_rate_hz.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_u32.to_le_bytes());
    for &s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::{encode_wav_pcm16, validate_whisper_local_url};

    #[test]
    fn enforces_literal_loopback_and_encodes_valid_wav_header() {
        assert_eq!(
            validate_whisper_local_url("http://127.0.0.1:8178/").unwrap(),
            "http://127.0.0.1:8178"
        );
        assert!(validate_whisper_local_url("http://[::1]:8178").is_ok());
        assert!(validate_whisper_local_url("http://localhost:8178").is_err());
        assert!(validate_whisper_local_url("https://api.example.com").is_err());
        assert!(validate_whisper_local_url("http://127.0.0.1:8178?foo=bar").is_err());

        let wav = encode_wav_pcm16(&[0, 1200, -1200], 16_000).expect("wav");
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[36..40], b"data");
        assert_eq!(wav.len(), 44 + 6);
        assert!(encode_wav_pcm16(&[0], 0).is_err());
    }
}
