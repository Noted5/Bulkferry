//! Data connections. See section 5 of `docs/protocol-lan.md`.

use bs_core::devices::to_hex;

pub const HEADER: usize = 48;
/// The connection is finished.
pub const END: u32 = u32::MAX;
/// The data is only there to measure the speed.
pub const PROBE: u32 = u32::MAX - 1;

pub const ANSWER_OK: u8 = 1;
pub const ANSWER_PROBE: u8 = 2;

/// First byte on every connection.
pub const KIND_CONTROL: u8 = 1;
pub const KIND_DATA: u8 = 2;
pub const KIND_SPEED: u8 = 3;

/// Stands in front of every block.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Header {
    pub file: u32,
    pub offset: u64,
    pub length: u32,
    pub hash: [u8; 32],
}

impl Header {
    pub fn marker(file: u32, length: u32) -> Self {
        Self {
            file,
            offset: 0,
            length,
            hash: [0; 32],
        }
    }

    pub fn write(&self, to: &mut [u8; HEADER]) {
        to[..4].copy_from_slice(&self.file.to_be_bytes());
        to[4..12].copy_from_slice(&self.offset.to_be_bytes());
        to[12..16].copy_from_slice(&self.length.to_be_bytes());
        to[16..].copy_from_slice(&self.hash);
    }

    /// `None` if the block is larger than allowed.
    pub fn read(from: &[u8; HEADER]) -> Option<Self> {
        let (numbers, hash) = from.split_at(16);
        let header = Self {
            file: u32::from_be_bytes(numbers[..4].try_into().ok()?),
            offset: u64::from_be_bytes(numbers[4..12].try_into().ok()?),
            length: u32::from_be_bytes(numbers[12..].try_into().ok()?),
            hash: hash.try_into().ok()?,
        };
        (header.length as usize <= crate::BLOCK).then_some(header)
    }
}

impl std::fmt::Debug for Header {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "file {} at {} + {} ({})",
            self.file,
            self.offset,
            self.length,
            to_hex(&self.hash[..4])
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers_survive_the_trip_and_have_a_limit() {
        let mut bytes = [0; HEADER];
        let mut header = Header {
            file: 7,
            offset: 1 << 40,
            length: 1 << 20,
            hash: [9; 32],
        };
        header.write(&mut bytes);
        assert_eq!(Header::read(&bytes), Some(header));
        header.length += 1;
        header.write(&mut bytes);
        assert_eq!(Header::read(&bytes), None);
    }
}
