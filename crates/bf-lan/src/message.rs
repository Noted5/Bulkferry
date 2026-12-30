//! Control messages. See section 4 of `docs/protocol-lan.md`.

use crate::{Error, PROTOCOL_VERSION};
use base64::prelude::{BASE64_STANDARD, Engine as _};
use bf_core::devices::{parse_hex, to_hex};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Limit for `offer`, `accept` and `missing`.
pub const LARGE: usize = 32 << 20;
/// Limit for every other message.
pub const SMALL: usize = 128 << 10;
pub const MAX_FILES: usize = 100_000;
pub const MAX_TEXT: usize = 64 << 10;
const MAX_NAME_CHARS: usize = 64;
/// Bytes of a profile picture.
pub const MAX_PICTURE: usize = 64 << 10;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Message {
    Hello(Hello),
    Offer(Offer),
    Text { body: String },
    Accept(Accept),
    Decline { reason: Reason },
    Progress { bytes: u64 },
    Skip { file: u32, reason: String },
    Finish,
    Missing { have: Have },
    Complete { failed: Vec<Failure> },
    Cancel,
    Error { code: Reason, message: String },
    Ping,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Hello {
    pub name: String,
    pub os: String,
    pub app: String,
    pub port: u16,
    pub addresses: Vec<std::net::IpAddr>,
    /// JPEG or PNG as Base64.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    /// Hardware addresses. Only trusted devices get them, to wake this one.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub wake: Vec<String>,
}

/// Only pictures of the two expected types and sizes get through.
pub fn is_picture(bytes: &[u8]) -> bool {
    bytes.len() <= MAX_PICTURE && (bytes.starts_with(b"\xFF\xD8\xFF") || bytes.starts_with(b"\x89PNG\r\n\x1A\n"))
}

impl Hello {
    pub fn shown_picture(&self) -> Option<Vec<u8>> {
        let bytes = BASE64_STANDARD.decode(self.picture.as_ref()?).ok()?;
        is_picture(&bytes).then_some(bytes)
    }

    /// The name in a form that is safe to show in one line.
    pub fn shown_name(&self) -> String {
        shown_name(&self.name)
    }
}

pub fn shown_name(name: &str) -> String {
    let name = name.trim();
    if name.is_empty() {
        return "Unnamed device".into();
    }
    bf_core::filename::local_name(name)
        .chars()
        .take(MAX_NAME_CHARS)
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub transfer: TransferId,
    pub files: Vec<File>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct File {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimate: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified: Option<i64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dir: bool,
}

impl File {
    /// Bytes for the progress bar and the free space check.
    pub fn expected(&self) -> u64 {
        self.size.or(self.estimate).unwrap_or(0)
    }
}

/// `[from, to]`, with the end not included.
pub type Range = (u32, u32);
/// Stored blocks per file.
pub type Have = Vec<(u32, Vec<Range>)>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Accept {
    pub token: Token,
    pub files: Vec<Range>,
    #[serde(default)]
    pub have: Have,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
    pub file: u32,
    pub reason: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    Declined,
    Expired,
    Busy,
    NoSpace,
    Invalid,
    Version,
    /// Also stands for reasons that a newer version may add.
    #[serde(other)]
    Failed,
}

impl Reason {
    pub fn text(self) -> &'static str {
        match self {
            Self::Declined => "The other person declined",
            Self::Expired => "Nobody answered within 2 minutes. Send it again when the other person is there",
            Self::Busy => "The other device has too many open offers. Try again in a moment",
            Self::NoSpace => "The other device does not have enough free space",
            Self::Invalid => "The other device refused the file list, because a name or size in it is not allowed",
            Self::Version => "The other device uses another version of Bulkferry. Update both",
            Self::Failed => "The other device could not go on",
        }
    }
}

/// Bytes that are written as hex text in messages.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Hex<const N: usize>(pub [u8; N]);

pub type TransferId = Hex<16>;
pub type Token = Hex<32>;

impl<const N: usize> std::fmt::Display for Hex<N> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&to_hex(&self.0))
    }
}

impl<const N: usize> std::fmt::Debug for Hex<N> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Tokens are secret, so only the start may appear in logs.
        write!(f, "{}..", to_hex(&self.0[..4]))
    }
}

impl<const N: usize> Serialize for Hex<N> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&to_hex(&self.0))
    }
}

impl<'de, const N: usize> Deserialize<'de> for Hex<N> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = std::borrow::Cow::<str>::deserialize(deserializer)?;
        parse_hex(&text)
            .map(Self)
            .ok_or_else(|| serde::de::Error::custom(format!("expected {} hex characters", N * 2)))
    }
}

#[derive(Serialize)]
struct Envelope<'a> {
    v: u32,
    #[serde(flatten)]
    message: &'a Message,
}

impl Message {
    /// The message with its length in front.
    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = vec![0; 4];
        serde_json::to_writer(
            &mut bytes,
            &Envelope {
                v: PROTOCOL_VERSION,
                message: self,
            },
        )
        .expect("plain data");
        let length = u32::try_from(bytes.len() - 4).expect("limits keep messages small");
        bytes[..4].copy_from_slice(&length.to_be_bytes());
        bytes
    }

    /// Reads a message without its length.
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        #[derive(Deserialize)]
        struct Version {
            v: u32,
        }
        let version: Version = serde_json::from_slice(bytes).map_err(|e| Error::protocol(e.to_string()))?;
        if version.v != PROTOCOL_VERSION {
            return Err(Error::Declined(Reason::Version));
        }
        serde_json::from_slice(bytes).map_err(|e| Error::protocol(e.to_string()))
    }
}

/// Turns sorted numbers into ranges.
pub fn to_ranges(numbers: impl IntoIterator<Item = u32>) -> Vec<Range> {
    let mut ranges: Vec<Range> = Vec::new();
    for number in numbers {
        match ranges.last_mut() {
            Some(last) if last.1 == number => last.1 += 1,
            _ => ranges.push((number, number + 1)),
        }
    }
    ranges
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(json: &str) -> Result<Message, Error> {
        Message::decode(json.as_bytes())
    }

    #[test]
    fn messages_survive_the_trip() {
        let file = File {
            path: "a/b.txt".into(),
            size: Some(5),
            modified: Some(-1),
            ..File::default()
        };
        let messages = [
            Message::Offer(Offer {
                transfer: Hex([7; 16]),
                files: vec![
                    file,
                    File {
                        dir: true,
                        ..File::default()
                    },
                ],
            }),
            Message::Accept(Accept {
                token: Hex([1; 32]),
                files: vec![(0, 2)],
                have: vec![(0, vec![(0, 1), (3, 9)])],
            }),
            Message::Error {
                code: Reason::NoSpace,
                message: "full".into(),
            },
            Message::Finish,
        ];
        for message in messages {
            let bytes = message.encode();
            assert_eq!(
                u32::from_be_bytes(bytes[..4].try_into().unwrap()) as usize,
                bytes.len() - 4
            );
            assert_eq!(Message::decode(&bytes[4..]).unwrap(), message);
        }
    }

    #[test]
    fn newer_versions_are_handled() {
        assert_eq!(
            decode(r#"{"v":1,"type":"ping","new":{"a":[1]}}"#).unwrap(),
            Message::Ping
        );
        assert!(matches!(
            decode(r#"{"v":1,"type":"decline","reason":"moon_phase"}"#).unwrap(),
            Message::Decline { reason: Reason::Failed }
        ));
        assert!(matches!(
            decode(r#"{"v":2,"type":"other"}"#),
            Err(Error::Declined(Reason::Version))
        ));
        assert!(matches!(decode(r#"{"v":1,"type":"unknown"}"#), Err(Error::Protocol(_))));
        assert!(decode(r#"{"type":"ping"}"#).is_err());
        assert!(decode(r#"{"v":1,"type":"progress","bytes":-1}"#).is_err());
    }

    #[test]
    fn device_names_cannot_play_tricks() {
        let shown = |name: &str| {
            Hello {
                name: name.into(),
                ..Hello::default()
            }
            .shown_name()
        };
        assert_eq!(shown("  Mac\nAccept all "), "Mac_Accept all");
        assert_eq!(shown("a\u{202E}b"), "a[U+202E]b");
        assert_eq!(shown(" "), "Unnamed device");
        assert_eq!(shown(&"x".repeat(1000)).len(), 64);
    }

    #[test]
    fn ranges() {
        assert_eq!(to_ranges([0, 1, 2, 5, 7, 8]), [(0, 3), (5, 6), (7, 9)]);
        assert_eq!(to_ranges([]), []);
    }
}
