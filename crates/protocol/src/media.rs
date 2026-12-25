//! Binary media framing (`>BdI`) for screen frames, audio streams, and future video chunks.
//!
//! Layout:
//! - Byte `0`: `kind` (`u8`) — see [`MediaKind`]
//! - Bytes `1..9`: `ts` (`f64`, big-endian IEEE 754)
//! - Bytes `9..13`: `seq` (`u32`, big-endian)
//! - Bytes `13..`: raw payload bytes (JPEG, LE PCM16 24 kHz mono, or Annex-B video chunk)

use std::fmt;

/// Size in bytes of the big-endian binary media header (`kind: u8`, `ts: f64`, `seq: u32`).
pub const MEDIA_HEADER_LEN: usize = 13;

/// Maximum permitted raw payload size per binary media frame (16 MiB).
pub const MAX_MEDIA_PAYLOAD_LEN: usize = 16 * 1024 * 1024;

/// Media payload discriminator carried in byte `0` of the binary header.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MediaKind {
    /// JPEG-encoded screen or target-app frame.
    ScreenFrame = 1,
    /// Little-endian PCM16 24 kHz mono microphone input.
    AudioIn = 2,
    /// Little-endian PCM16 24 kHz mono voice output.
    VoiceOut = 3,
    /// Reserved for v1.0 H.264/HEVC/AV1 Annex-B continuous video chunks.
    VideoChunk = 4,
}

impl TryFrom<u8> for MediaKind {
    type Error = MediaError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            1 => Ok(Self::ScreenFrame),
            2 => Ok(Self::AudioIn),
            3 => Ok(Self::VoiceOut),
            4 => Ok(Self::VideoChunk),
            other => Err(MediaError::UnknownKind(other)),
        }
    }
}

/// Errors produced when encoding or decoding a binary media frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaError {
    /// Input buffer was shorter than [`MEDIA_HEADER_LEN`].
    TruncatedHeader { len: usize },
    /// Header `kind` byte did not match a known [`MediaKind`].
    UnknownKind(u8),
    /// Header timestamp was `NaN` or infinite.
    NonFiniteTimestamp,
    /// Frame payload exceeded [`MAX_MEDIA_PAYLOAD_LEN`].
    PayloadTooLarge { len: usize, max: usize },
}

impl fmt::Display for MediaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TruncatedHeader { len } => {
                write!(
                    f,
                    "media header truncated: expected at least {MEDIA_HEADER_LEN} bytes, got {len}"
                )
            }
            Self::UnknownKind(kind) => write!(f, "unknown media kind: {kind}"),
            Self::NonFiniteTimestamp => write!(f, "media timestamp must be finite"),
            Self::PayloadTooLarge { len, max } => {
                write!(
                    f,
                    "media payload too large: {len} bytes exceeds max {max} bytes"
                )
            }
        }
    }
}

impl std::error::Error for MediaError {}

/// Decoded 13-byte big-endian media header (`>BdI`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MediaHeader {
    pub kind: MediaKind,
    pub ts: f64,
    pub seq: u32,
}

impl MediaHeader {
    /// Constructs a new header, failing if `ts` is not finite.
    pub fn new(kind: MediaKind, ts: f64, seq: u32) -> Result<Self, MediaError> {
        if !ts.is_finite() {
            return Err(MediaError::NonFiniteTimestamp);
        }
        Ok(Self { kind, ts, seq })
    }

    /// Encodes the header into its 13-byte big-endian wire representation.
    pub fn encode_bytes(&self) -> Result<[u8; MEDIA_HEADER_LEN], MediaError> {
        if !self.ts.is_finite() {
            return Err(MediaError::NonFiniteTimestamp);
        }
        let mut buf = [0u8; MEDIA_HEADER_LEN];
        buf[0] = self.kind as u8;
        buf[1..9].copy_from_slice(&self.ts.to_be_bytes());
        buf[9..13].copy_from_slice(&self.seq.to_be_bytes());
        Ok(buf)
    }

    /// Decodes a header from the first [`MEDIA_HEADER_LEN`] bytes of `bytes`.
    pub fn decode_bytes(bytes: &[u8]) -> Result<Self, MediaError> {
        if bytes.len() < MEDIA_HEADER_LEN {
            return Err(MediaError::TruncatedHeader { len: bytes.len() });
        }
        let kind = MediaKind::try_from(bytes[0])?;
        let mut ts_bytes = [0u8; 8];
        ts_bytes.copy_from_slice(&bytes[1..9]);
        let ts = f64::from_be_bytes(ts_bytes);
        if !ts.is_finite() {
            return Err(MediaError::NonFiniteTimestamp);
        }
        let mut seq_bytes = [0u8; 4];
        seq_bytes.copy_from_slice(&bytes[9..13]);
        let seq = u32::from_be_bytes(seq_bytes);
        Ok(Self { kind, ts, seq })
    }
}

/// Complete binary media frame containing a header and owned payload.
///
/// Custom [`fmt::Debug`] summarizes payload byte length rather than dumping raw
/// screenshot/audio bytes into logs or panic messages.
#[derive(Clone, PartialEq)]
pub struct MediaFrame {
    pub header: MediaHeader,
    pub payload: Vec<u8>,
}

impl fmt::Debug for MediaFrame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MediaFrame")
            .field("header", &self.header)
            .field("payload", &format_args!("[{} bytes]", self.payload.len()))
            .finish()
    }
}

impl MediaFrame {
    /// Creates a new owned media frame.
    pub fn new(header: MediaHeader, payload: Vec<u8>) -> Self {
        Self { header, payload }
    }

    /// Encodes the header and payload into a newly allocated buffer.
    pub fn encode(&self) -> Result<Vec<u8>, MediaError> {
        validate_payload_len(self.payload.len())?;
        let mut out = Vec::with_capacity(MEDIA_HEADER_LEN + self.payload.len());
        self.encode_into(&mut out)?;
        Ok(out)
    }

    /// Appends the encoded header and payload into `out` atomically on error.
    pub fn encode_into(&self, out: &mut Vec<u8>) -> Result<(), MediaError> {
        validate_payload_len(self.payload.len())?;
        let header = self.header.encode_bytes()?;
        out.extend_from_slice(&header);
        out.extend_from_slice(&self.payload);
        Ok(())
    }

    /// Decodes a wire buffer into an owned [`MediaFrame`].
    pub fn decode(bytes: &[u8]) -> Result<Self, MediaError> {
        let (header, payload) = decode_borrowed(bytes)?;
        Ok(Self {
            header,
            payload: payload.to_vec(),
        })
    }
}

/// Decodes a wire buffer without copying the payload slice.
pub fn decode_borrowed(bytes: &[u8]) -> Result<(MediaHeader, &[u8]), MediaError> {
    let header = MediaHeader::decode_bytes(bytes)?;
    let payload = &bytes[MEDIA_HEADER_LEN..];
    validate_payload_len(payload.len())?;
    Ok((header, payload))
}

fn validate_payload_len(len: usize) -> Result<(), MediaError> {
    if len > MAX_MEDIA_PAYLOAD_LEN {
        return Err(MediaError::PayloadTooLarge {
            len,
            max: MAX_MEDIA_PAYLOAD_LEN,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_encodes_big_endian_layout() {
        let header = MediaHeader::new(MediaKind::AudioIn, 12.5, 0x0102_0304).unwrap();
        let bytes = header.encode_bytes().unwrap();

        assert_eq!(bytes.len(), MEDIA_HEADER_LEN);
        assert_eq!(bytes[0], 2);
        assert_eq!(&bytes[1..9], &12.5f64.to_be_bytes());
        assert_eq!(&bytes[9..13], &[0x01, 0x02, 0x03, 0x04]);
    }

    #[test]
    fn all_media_kinds_round_trip() {
        let kinds = [
            MediaKind::ScreenFrame,
            MediaKind::AudioIn,
            MediaKind::VoiceOut,
            MediaKind::VideoChunk,
        ];
        for (i, kind) in kinds.into_iter().enumerate() {
            let payload = if i % 2 == 0 {
                Vec::new()
            } else {
                vec![0xFF, 0xD8, 0x00, i as u8]
            };
            let frame = MediaFrame::new(
                MediaHeader::new(kind, i as f64 * 0.25, i as u32).unwrap(),
                payload,
            );
            let encoded = frame.encode().unwrap();
            let (hdr, raw_payload) = decode_borrowed(&encoded).unwrap();
            assert_eq!(hdr, frame.header);
            assert_eq!(raw_payload, frame.payload.as_slice());
            assert_eq!(MediaFrame::decode(&encoded).unwrap(), frame);
        }
    }

    #[test]
    fn rejects_truncated_header() {
        assert_eq!(
            MediaHeader::decode_bytes(&[]),
            Err(MediaError::TruncatedHeader { len: 0 })
        );
        assert_eq!(
            MediaFrame::decode(&[1u8; 12]),
            Err(MediaError::TruncatedHeader { len: 12 })
        );
    }

    #[test]
    fn rejects_unknown_kind() {
        for bad in [0u8, 5, 255] {
            let mut buf = [0u8; MEDIA_HEADER_LEN];
            buf[0] = bad;
            assert_eq!(
                MediaHeader::decode_bytes(&buf),
                Err(MediaError::UnknownKind(bad))
            );
        }
    }

    #[test]
    fn rejects_non_finite_timestamps() {
        for bad_ts in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(
                MediaHeader::new(MediaKind::ScreenFrame, bad_ts, 0),
                Err(MediaError::NonFiniteTimestamp)
            );
            let raw = MediaHeader {
                kind: MediaKind::ScreenFrame,
                ts: bad_ts,
                seq: 0,
            };
            assert_eq!(raw.encode_bytes(), Err(MediaError::NonFiniteTimestamp));

            let mut buf = [0u8; MEDIA_HEADER_LEN];
            buf[0] = MediaKind::ScreenFrame as u8;
            buf[1..9].copy_from_slice(&bad_ts.to_be_bytes());
            assert_eq!(
                MediaHeader::decode_bytes(&buf),
                Err(MediaError::NonFiniteTimestamp)
            );
        }
    }

    #[test]
    fn debug_redacts_raw_payload_bytes() {
        let frame = MediaFrame::new(
            MediaHeader::new(MediaKind::AudioIn, 1.0, 7).unwrap(),
            vec![0xDE, 0xAD, 0xBE, 0xEF],
        );
        let dbg = format!("{frame:?}");
        assert!(dbg.contains("[4 bytes]"), "unexpected Debug output: {dbg}");
        assert!(!dbg.contains("222"), "raw payload leaked in Debug: {dbg}");
        assert!(!dbg.contains("239"), "raw payload leaked in Debug: {dbg}");
    }

    #[test]
    fn rejects_oversized_payload_and_keeps_out_buffer_intact() {
        let header = MediaHeader::new(MediaKind::ScreenFrame, 2.0, 1).unwrap();
        let oversized = MediaFrame::new(header, vec![0u8; MAX_MEDIA_PAYLOAD_LEN + 1]);
        assert_eq!(
            oversized.encode(),
            Err(MediaError::PayloadTooLarge {
                len: MAX_MEDIA_PAYLOAD_LEN + 1,
                max: MAX_MEDIA_PAYLOAD_LEN,
            })
        );

        let mut out = vec![0xAA];
        assert_eq!(
            oversized.encode_into(&mut out),
            Err(MediaError::PayloadTooLarge {
                len: MAX_MEDIA_PAYLOAD_LEN + 1,
                max: MAX_MEDIA_PAYLOAD_LEN,
            })
        );
        assert_eq!(out, vec![0xAA]);

        let mut raw_wire = vec![0u8; MEDIA_HEADER_LEN + MAX_MEDIA_PAYLOAD_LEN + 1];
        raw_wire[..MEDIA_HEADER_LEN].copy_from_slice(&header.encode_bytes().unwrap());
        assert_eq!(
            decode_borrowed(&raw_wire),
            Err(MediaError::PayloadTooLarge {
                len: MAX_MEDIA_PAYLOAD_LEN + 1,
                max: MAX_MEDIA_PAYLOAD_LEN,
            })
        );
        assert_eq!(
            MediaFrame::decode(&raw_wire),
            Err(MediaError::PayloadTooLarge {
                len: MAX_MEDIA_PAYLOAD_LEN + 1,
                max: MAX_MEDIA_PAYLOAD_LEN,
            })
        );
    }

    #[test]
    fn encode_into_does_not_mutate_out_on_bad_timestamp() {
        let bad = MediaFrame::new(
            MediaHeader {
                kind: MediaKind::VoiceOut,
                ts: f64::NAN,
                seq: 3,
            },
            vec![1, 2, 3],
        );
        let mut out = vec![0x42];
        assert_eq!(
            bad.encode_into(&mut out),
            Err(MediaError::NonFiniteTimestamp)
        );
        assert_eq!(out, vec![0x42]);
    }
}
