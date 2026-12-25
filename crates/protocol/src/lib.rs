//! HellDive protocol v1 shared types, binary media framing (`>BdI`), and bus traits.

#![forbid(unsafe_op_in_unsafe_fn)]

pub mod commands;
pub mod session;

/// Wire protocol version identifier.
pub const PROTOCOL_VERSION: u32 = 1;

/// Size in bytes of the big-endian binary media header (`kind: u8`, `ts: f64`, `seq: u32`).
pub const MEDIA_HEADER_LEN: usize = 13;

#[cfg(test)]
mod tests {
    use super::{MEDIA_HEADER_LEN, PROTOCOL_VERSION};

    #[test]
    fn protocol_constants_match_v1() {
        assert_eq!(PROTOCOL_VERSION, 1);
        assert_eq!(MEDIA_HEADER_LEN, 1 + 8 + 4);
    }
}
