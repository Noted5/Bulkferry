//! What LocalSend devices say to each other, version 2.2 of its protocol.

use crate::message::{File, shown_name};
use crate::node::Inner;
use crate::{Peer, Target};
use bf_core::devices::{DeviceId, parse_hex};
use bf_core::kind::Kind;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::SocketAddr;

const VERSION: &str = "2.2";
/// How Bulkferry devices recognise each other, so nobody is in the list twice.
pub const MODEL: &str = "Bulkferry";
const ROOT: &str = "/api/localsend/v2/";

/// Who somebody is. All of it is a claim, except for the fingerprint of a certificate that was shown.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Info {
    pub alias: String,
    pub version: String,
    pub device_model: Option<String>,
    pub device_type: Option<String>,
    pub fingerprint: String,
    pub port: u16,
    pub protocol: String,
    pub download: bool,
    /// Only for the whole network: `true` asks for an answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub announce: Option<bool>,
}

impl Info {
    pub fn own(node: &Inner, alias: String) -> Self {
        Self {
            alias,
            version: VERSION.into(),
            device_model: Some(MODEL.into()),
            device_type: Some("desktop".into()),
            fingerprint: node.id().to_string().to_uppercase(),
            port: node.localsend.port(),
            protocol: "https".into(),
            download: false,
            announce: None,
        }
    }

    pub fn id(&self) -> Option<DeviceId> {
        parse_hex(&self.fingerprint).map(DeviceId)
    }

    pub fn is_bulkferry(&self) -> bool {
        self.device_model.as_deref() == Some(MODEL)
    }

    /// `proven` if the certificate of the device has this ID.
    pub fn peer(&self, node: &Inner, id: DeviceId, proven: bool, address: SocketAddr) -> Peer {
        let name = shown_name(&self.alias);
        Peer {
            id,
            standing: node.standing(id, &name),
            name,
            os: format!("{} with LocalSend", self.device()),
            picture: None,
            guest: false,
            server: None,
            localsend: true,
            nameless: !proven,
            addresses: if proven { vec![address] } else { Vec::new() },
            wake: Vec::new(),
            folder: None,
        }
    }

    fn device(&self) -> &'static str {
        let model = self.device_model.as_deref().unwrap_or_default().to_lowercase();
        match self.device_type.as_deref() {
            Some("mobile") => "Phone",
            Some("web") => "Browser",
            _ if model.contains("windows") => "Windows PC",
            _ if model.contains("linux") => "Linux PC",
            _ if model.contains("mac") => "Mac",
            _ => "Computer",
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Times {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modified: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FileInfo {
    pub id: String,
    pub file_name: String,
    pub size: u64,
    pub file_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    /// The content of a text, or nothing that matters here
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Times>,
}

impl FileInfo {
    pub fn new(id: usize, file: &File, size: u64) -> Self {
        Self {
            id: id.to_string(),
            file_name: file.path.clone(),
            size,
            file_type: mime(&file.path),
            metadata: file.modified.map(|time| Times {
                modified: bf_core::write_time(time),
            }),
            ..Self::default()
        }
    }

    /// Folders are separated by `/`. Everything else in a name goes through the usual checks.
    pub fn file(&self) -> File {
        let parts = self
            .file_name
            .split('/')
            .map(|part| bf_core::filename::wire_name(part.as_ref()));
        let modified = self.metadata.as_ref().and_then(|times| times.modified.as_deref());
        File {
            path: parts.collect::<Vec<_>>().join("/"),
            size: Some(self.size),
            modified: modified.and_then(bf_core::read_time),
            ..File::default()
        }
    }
}

/// Phones put pictures and videos where they belong only if the type is right.
fn mime(path: &str) -> String {
    let extension = path
        .rsplit_once('.')
        .map_or("", |(_, extension)| extension)
        .to_lowercase();
    let known = match extension.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "svg" => "image/svg+xml",
        "tif" => "image/tiff",
        "mov" => "video/quicktime",
        "mkv" => "video/x-matroska",
        "avi" => "video/x-msvideo",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        "apk" => "application/vnd.android.package-archive",
        "txt" | "log" => "text/plain",
        _ => "",
    };
    let family = match Kind::of(path) {
        _ if !known.is_empty() => return known.into(),
        Kind::Picture => "image",
        Kind::Video => "video",
        Kind::Audio => "audio",
        _ => return "application/octet-stream".into(),
    };
    format!("{family}/{extension}")
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Wish {
    pub info: Info,
    pub files: HashMap<String, FileInfo>,
}

impl Wish {
    /// LocalSend sends a text as a single file that is complete in its preview.
    pub fn text(&self) -> Option<&str> {
        let mut files = self.files.values();
        let (file, None) = (files.next()?, files.next()) else {
            return None;
        };
        let text = file.preview.as_deref()?;
        (file.file_type.starts_with("text") && text.len() as u64 == file.size).then_some(text)
    }
}

/// The answer to a [`Wish`]: a token for every accepted file
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Yes {
    pub session_id: String,
    pub files: HashMap<String, String>,
}

pub fn path(name: &str, query: &[(&str, &str)]) -> String {
    let mut path = format!("{ROOT}{name}");
    for (number, (key, value)) in query.iter().enumerate() {
        path.push(if number == 0 { '?' } else { '&' });
        path.push_str(key);
        path.push('=');
        for byte in value.bytes() {
            match byte {
                b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'.' | b'-' | b'_' => path.push(byte.into()),
                _ => path.push_str(&format!("%{byte:02X}")),
            }
        }
    }
    path
}

/// The name behind the common beginning of all addresses
pub fn name(path: &str) -> &str {
    path.strip_prefix(ROOT).unwrap_or_default()
}

pub fn value(query: &str, key: &str) -> Option<String> {
    let text = query
        .split('&')
        .find_map(|part| part.strip_prefix(key)?.strip_prefix('='))?;
    let (mut bytes, mut rest) = (Vec::with_capacity(text.len()), text.as_bytes());
    while let [first, more @ ..] = rest {
        rest = more;
        match (first, more) {
            (b'%', [high, low, more @ ..]) => {
                let digits = [*high, *low];
                let [byte] = parse_hex::<1>(std::str::from_utf8(&digits).ok()?)?;
                bytes.push(byte);
                rest = more;
            }
            (b'+', _) => bytes.push(b' '),
            _ => bytes.push(*first),
        }
    }
    String::from_utf8(bytes).ok()
}

pub fn target(id: DeviceId, address: SocketAddr) -> Target {
    Target {
        addresses: vec![address],
        id: Some(id.to_string()),
        localsend: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_survive_strange_ids() {
        for id in ["a b&c=d/ü%", "%41", "", "+"] {
            let path = path("upload", &[("sessionId", "s"), ("fileId", id), ("token", "t")]);
            let (start, query) = path.split_once('?').unwrap();
            assert_eq!(name(start), "upload");
            assert_eq!(value(query, "fileId").as_deref(), Some(id), "{path}");
            assert_eq!(value(query, "token").as_deref(), Some("t"));
        }
        assert_eq!(value("fileId=%4", "fileId").as_deref(), Some("%4"));
        assert_eq!(value("fileId=%zz", "fileId"), None);
        assert_eq!(value("myfileId=1", "fileId"), None);
        assert_eq!(name("/api/localsend/v3/upload"), "");
    }

    #[test]
    fn only_a_complete_text_is_a_text() {
        let wish = |json: &str| serde_json::from_str::<Wish>(json).unwrap();
        let file = |kind: &str, size: usize, preview: &str| {
            wish(&format!(
                r#"{{"info":{{"alias":"P"}},"files":{{"1":{{"id":"1","fileName":"a","size":{size},"fileType":"{kind}","preview":{preview}}}}}}}"#
            ))
        };
        assert_eq!(file("text/plain", 5, r#""hello""#).text(), Some("hello"));
        assert_eq!(file("text/plain", 900, r#""hello""#).text(), None, "only the beginning");
        assert_eq!(file("image/png", 5, r#""hello""#).text(), None);
        assert_eq!(file("text/plain", 5, "null").text(), None);
        let two = r#"{"info":{},"files":{"1":{"preview":"","fileType":"text"},"2":{}}}"#;
        assert_eq!(wish(two).text(), None);
    }

    #[test]
    fn names_and_times_are_cleaned() {
        let file = FileInfo {
            file_name: r"Trip/a:b\c.jpg".into(),
            metadata: Some(Times {
                modified: Some("2026-12-30T09:41:00.250Z".into()),
            }),
            ..FileInfo::default()
        };
        let file = file.file();
        assert_eq!(file.path, "Trip/a_b_c.jpg");
        assert_eq!(
            bf_core::write_time(file.modified.unwrap()).unwrap(),
            "2026-12-30T09:41:00.25Z"
        );
        assert_eq!(mime("a/b.JPG"), "image/jpeg");
        assert_eq!(mime("b.webm"), "video/webm");
        assert_eq!(mime("folder.jpg/none"), "application/octet-stream");
    }
}
