//! Mono PCM16 resampling and little-endian byte conversion helpers.

/// Resamples mono PCM16 audio from `src_hz` to `dst_hz` using linear
/// interpolation.
///
/// Returns an empty vector when `samples` is empty or either sample rate is 0.
#[must_use]
pub fn resample_pcm16(samples: &[i16], src_hz: u32, dst_hz: u32) -> Vec<i16> {
    if samples.is_empty() || src_hz == 0 || dst_hz == 0 {
        return Vec::new();
    }
    if src_hz == dst_hz {
        return samples.to_vec();
    }
    if samples.len() == 1 {
        let out_len = ((u64::from(dst_hz) + u64::from(src_hz) / 2) / u64::from(src_hz)).max(1);
        return vec![samples[0]; out_len as usize];
    }

    let ratio = f64::from(src_hz) / f64::from(dst_hz);
    let out_len = ((samples.len() as f64) * f64::from(dst_hz) / f64::from(src_hz))
        .round()
        .max(1.0) as usize;
    let last_idx = samples.len() - 1;
    let mut out = Vec::with_capacity(out_len);

    for i in 0..out_len {
        let pos = (i as f64) * ratio;
        let idx = (pos.floor() as usize).min(last_idx);
        let frac = pos - (idx as f64);
        let s0 = f64::from(samples[idx]);
        let s1 = f64::from(samples[(idx + 1).min(last_idx)]);
        let interpolated = s0 + (s1 - s0) * frac;
        let clamped = interpolated
            .round()
            .clamp(f64::from(i16::MIN), f64::from(i16::MAX));
        out.push(clamped as i16);
    }

    out
}

/// Encodes mono PCM16 samples as little-endian bytes.
#[must_use]
pub fn pcm16_to_le_bytes(samples: &[i16]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(samples.len() * 2);
    for &sample in samples {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    bytes
}

/// Decodes little-endian bytes into mono PCM16 samples (ignores a trailing odd
/// byte safely).
#[must_use]
pub fn le_bytes_to_pcm16(bytes: &[u8]) -> Vec<i16> {
    let (chunks, _) = bytes.as_chunks::<2>();
    let mut out = Vec::with_capacity(chunks.len());
    for &chunk in chunks {
        out.push(i16::from_le_bytes(chunk));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{le_bytes_to_pcm16, pcm16_to_le_bytes, resample_pcm16};

    #[test]
    fn handles_empty_zero_rates_and_identity() {
        assert!(resample_pcm16(&[], 48_000, 16_000).is_empty());
        assert!(resample_pcm16(&[1, 2, 3], 0, 16_000).is_empty());
        assert!(resample_pcm16(&[1, 2, 3], 16_000, 0).is_empty());
        assert_eq!(
            resample_pcm16(&[100, -200, 300], 16_000, 16_000),
            [100, -200, 300]
        );
    }

    #[test]
    fn resamples_common_rates_and_round_trips_le_bytes() {
        let input_48k: Vec<i16> = (0..480)
            .map(|i| {
                let t = (i as f64) / 48_000.0;
                ((t * 440.0 * std::f64::consts::TAU).sin() * 12_000.0) as i16
            })
            .collect();
        let down_16k = resample_pcm16(&input_48k, 48_000, 16_000);
        assert_eq!(down_16k.len(), 160);
        let up_24k = resample_pcm16(&down_16k, 16_000, 24_000);
        assert_eq!(up_24k.len(), 240);

        let bytes = pcm16_to_le_bytes(&down_16k);
        assert_eq!(bytes.len(), 320);
        assert_eq!(le_bytes_to_pcm16(&bytes), down_16k);

        let mut odd = bytes;
        odd.push(0xFF);
        assert_eq!(le_bytes_to_pcm16(&odd), down_16k);
    }
}
