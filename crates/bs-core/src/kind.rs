//! What a file is, judged by its extension. Only for icons, words and sorting, never for safety.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Folder,
    Picture,
    Video,
    Audio,
    Document,
    Archive,
    Program,
    Other,
}

impl Kind {
    /// The kinds that can have a folder of their own.
    pub const SORTED: [Self; 6] = [
        Self::Picture,
        Self::Video,
        Self::Audio,
        Self::Document,
        Self::Archive,
        Self::Program,
    ];

    pub fn of(name: &str) -> Self {
        let extension = name.rsplit_once('.').map_or("", |(_, extension)| extension);
        match extension.to_lowercase().as_str() {
            "jpg" | "jpeg" | "png" | "gif" | "webp" | "heic" | "heif" | "avif" | "jxl" | "bmp" | "tif" | "tiff"
            | "svg" | "psd" | "ai" | "raw" | "cr2" | "cr3" | "nef" | "arw" | "dng" => Self::Picture,
            "mp4" | "mov" | "mkv" | "avi" | "webm" | "m4v" | "wmv" | "mpg" | "mpeg" => Self::Video,
            "mp3" | "wav" | "flac" | "m4a" | "aac" | "ogg" | "opus" | "wma" | "aiff" => Self::Audio,
            "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "odt" | "ods" | "odp" | "txt" | "md" | "rtf"
            | "csv" | "epub" | "pages" | "numbers" | "key" => Self::Document,
            "zip" | "7z" | "rar" | "tar" | "gz" | "xz" | "bz2" | "zst" | "tgz" | "iso" => Self::Archive,
            "exe" | "msi" | "msix" | "bat" | "cmd" | "ps1" | "com" | "scr" | "js" | "vbs" | "jar" | "lnk" | "dmg"
            | "pkg" | "app" | "deb" | "rpm" | "appimage" | "sh" => Self::Program,
            _ => Self::Other,
        }
    }

    /// Name of the folder when files are sorted by type.
    pub fn folder(self) -> &'static str {
        match self {
            Self::Picture => "Pictures",
            Self::Video => "Videos",
            Self::Audio => "Music",
            Self::Document => "Documents",
            Self::Archive => "Archives",
            Self::Program => "Programs",
            Self::Folder | Self::Other => "Other",
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Self::Folder => "Folder",
            Self::Picture => "Picture",
            Self::Video => "Video",
            Self::Audio => "Audio",
            Self::Document => "Document",
            Self::Archive => "Archive",
            Self::Program => "Program",
            Self::Other => "File",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Kind;

    #[test]
    fn only_the_last_extension_counts() {
        assert_eq!(Kind::of("holiday.jpg.exe"), Kind::Program);
        assert_eq!(Kind::of("Photo.JPG"), Kind::Picture);
        assert_eq!(Kind::of("jpg"), Kind::Other);
    }
}
