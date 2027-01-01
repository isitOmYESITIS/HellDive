//! HellDive protocol v1 shared types, binary media framing (`>BdI`), and bus traits.

#![forbid(unsafe_op_in_unsafe_fn)]

pub mod bus;
pub mod commands;
pub mod events;
pub mod media;
pub mod session;
pub mod traits;

/// Wire protocol version identifier.
pub const PROTOCOL_VERSION: u32 = 1;

pub use bus::{BrainBusHandle, BusMessage, ClientBusHandle, InProcessBus};
pub use media::{MAX_MEDIA_PAYLOAD_LEN, MEDIA_HEADER_LEN};

#[cfg(test)]
mod tests {
    use super::{MEDIA_HEADER_LEN, PROTOCOL_VERSION};

    #[test]
    fn protocol_constants_match_v1() {
        assert_eq!(PROTOCOL_VERSION, 1);
        assert_eq!(MEDIA_HEADER_LEN, 1 + 8 + 4);
    }
}
