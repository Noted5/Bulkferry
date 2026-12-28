//! File names from other devices are hostile until proven otherwise.
//!
//! [`SafePath::parse`] refuses paths that could leave the destination folder.
//! [`local_name`] then turns each part into a name that every system can store.

use std::fmt;
use std::path::{Path, PathBuf};
use unicode_normalization::UnicodeNormalization as _;

const MAX_PATH_BYTES: usize = 4096;
const MAX_DEPTH: usize = 65;
/// Most file systems stop at 255 bytes. The rest is room for additions such as " (12)".
const MAX_NAME_BYTES: usize = 240;
const MAX_EXTENSION_BYTES: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathError {
    Empty,
    TooLong,
    TooDeep,
    Forbidden,
}

impl fmt::Display for PathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Empty => "The name is empty",
            Self::TooLong => "The path is too long",
            Self::TooDeep => "The path has too many folders",
            Self::Forbidden => "The path points outside the folder or contains forbidden characters",
        })
    }
}

impl std::error::Error for PathError {}

/// A relative path from another device that stays inside the destination folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SafePath(Vec<String>);

impl SafePath {
    pub fn parse(wire: &str) -> Result<Self, PathError> {
        if wire.is_empty() {
            return Err(PathError::Empty);
        }
        if wire.len() > MAX_PATH_BYTES {
            return Err(PathError::TooLong);
        }
        // A colon covers drive letters and alternate data streams.
        if wire.contains(['\\', ':', '\0']) {
            return Err(PathError::Forbidden);
        }
        let parts: Vec<&str> = wire.split('/').collect();
        if parts.len() > MAX_DEPTH {
            return Err(PathError::TooDeep);
        }
        if parts.iter().any(|part| matches!(*part, "" | "." | "..")) {
            return Err(PathError::Forbidden);
        }
        Ok(Self(parts.into_iter().map(local_name).collect()))
    }

    /// Names that are safe to create, from the outermost folder to the file.
    pub fn parts(&self) -> &[String] {
        &self.0
    }

    pub fn file_name(&self) -> &str {
        self.0.last().map_or("", String::as_str)
    }

    pub fn to_path(&self) -> PathBuf {
        self.0.iter().collect()
    }
}

/// Turns one part of a path into a name that Windows, Linux and macOS can store
/// and that shows what it really is.
pub fn local_name(part: &str) -> String {
    let mut name = String::with_capacity(part.len());
    // macOS often stores "ü" as "u" plus dots. Other systems see that as a different name.
    for c in part.nfc() {
        match c {
            // These reorder text, so "exe.jpg" could really be "gpj.exe".
            '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' => {
                name.push_str(&format!("[U+{:04X}]", c as u32));
            }
            '<' | '>' | '"' | '|' | '?' | '*' | '/' | '\\' | ':' => name.push('_'),
            c if c.is_control() => name.push('_'),
            c => name.push(c),
        }
    }
    // Windows drops spaces and dots at the end, which would make another name of it.
    let kept = name.trim_end_matches(['.', ' ']).len();
    if kept < name.len() {
        let dropped = name.len() - kept;
        name.truncate(kept);
        name.push_str(&"_".repeat(dropped));
    }
    if name.is_empty() {
        return "_".into();
    }
    let base_end = name.find('.').unwrap_or(name.len());
    if is_reserved(name[..base_end].trim_end()) {
        name.insert(base_end, '_');
    }
    // Last, so nothing makes the name longer again.
    shorten(&name)
}

fn is_reserved(base: &str) -> bool {
    let base = base.to_uppercase();
    if matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") {
        return true;
    }
    let Some(number) = base.strip_prefix("COM").or_else(|| base.strip_prefix("LPT")) else {
        return false;
    };
    let mut chars = number.chars();
    matches!(
        (chars.next(), chars.next()),
        (Some('0'..='9' | '\u{00B9}' | '\u{00B2}' | '\u{00B3}'), None)
    )
}

/// Cuts the part before the extension, so the extension stays visible.
fn shorten(name: &str) -> String {
    if name.len() <= MAX_NAME_BYTES {
        return name.to_owned();
    }
    let (stem, extension) = split_extension(name);
    let extension = if extension.len() <= MAX_EXTENSION_BYTES {
        extension
    } else {
        ""
    };
    let room = MAX_NAME_BYTES - extension.len() - 1;
    let mut end = room.min(stem.len());
    while !stem.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}~{extension}", &stem[..end])
}

/// Splits "photo.jpg" into "photo" and ".jpg". A name such as ".gitignore" has no extension.
fn split_extension(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(dot) if dot > 0 => name.split_at(dot),
        _ => (name, ""),
    }
}

/// The name another device gets to see. Backslashes and colons are allowed on
/// Linux and macOS, but receivers refuse them.
pub fn wire_name(name: &std::ffi::OsStr) -> String {
    name.to_string_lossy().replace(['\\', ':', '\0', '/'], "_")
}

/// The first free name of "a.txt", "a (2).txt", "a (3).txt" and so on.
/// `folder` keeps the number at the very end, because folders have no extension.
pub fn numbered(name: &str, number: u32, folder: bool) -> String {
    if number < 2 {
        return name.to_owned();
    }
    let (stem, extension) = if folder { (name, "") } else { split_extension(name) };
    format!("{stem} ({number}){extension}")
}

/// Creates a new folder in `parent` without touching an existing one.
pub fn create_unique_folder(parent: &Path, name: &str) -> std::io::Result<PathBuf> {
    for number in 1..10_000 {
        let path = parent.join(numbered(name, number, true));
        match std::fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

/// Moves a finished file to `name` in `folder` without replacing anything.
/// The name is reserved first, so two files that finish together cannot collide.
pub fn move_to_unique(from: &Path, folder: &Path, name: &str) -> std::io::Result<PathBuf> {
    for number in 1..10_000 {
        let path = folder.join(numbered(name, number, false));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => {
                return match std::fs::rename(from, &path) {
                    Ok(()) => Ok(path),
                    Err(error) => {
                        _ = std::fs::remove_file(&path);
                        Err(error)
                    }
                };
            }
            // Windows answers "access denied" if a folder has this name.
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists || path.is_dir() => {}
            Err(error) => return Err(error),
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn path(wire: &str) -> Result<String, PathError> {
        SafePath::parse(wire).map(|p| p.parts().join("/"))
    }

    #[test]
    fn normal_paths_stay_the_same() {
        for wire in [
            "a.txt",
            "Holiday/Day 1/photo.jpg",
            "Ünïcode/日本語.txt",
            ".gitignore",
            "a..b",
            "👩‍👧.png",
        ] {
            assert_eq!(path(wire).as_deref(), Ok(wire));
        }
    }

    #[test]
    fn paths_that_leave_the_folder_are_refused() {
        for wire in [
            "../a",
            "a/../b",
            "/etc/passwd",
            "a//b",
            "a/",
            "./a",
            "..",
            "C:/a",
            "C:a",
            "\\\\pc\\share",
            "a\\..\\b",
            "a.txt:stream",
            "a\0b",
        ] {
            assert_eq!(path(wire), Err(PathError::Forbidden), "{wire:?}");
        }
        assert_eq!(path(""), Err(PathError::Empty));
        assert_eq!(path("a/".repeat(80).trim_end_matches('/')), Err(PathError::TooDeep));
        assert_eq!(path(&"a".repeat(5000)), Err(PathError::TooLong));
    }

    #[test]
    fn names_windows_cannot_store_are_changed() {
        for (from, to) in [
            ("CON", "CON_"),
            ("nul.txt", "nul_.txt"),
            ("com1.tar.gz", "com1_.tar.gz"),
            ("LPT\u{00B9}", "LPT\u{00B9}_"),
            ("nul .txt", "nul _.txt"),
            ("console.log", "console.log"),
            ("com10", "com10"),
            ("a. .", "a___"),
            ("...", "___"),
            ("a<b>|?.txt", "a_b___.txt"),
            ("line\nbreak", "line_break"),
        ] {
            assert_eq!(local_name(from), to, "{from:?}");
        }
    }

    #[test]
    fn letters_from_macos_are_put_together() {
        assert_eq!(local_name("Mu\u{308}ll.txt"), "Müll.txt");
        assert_eq!(local_name("か\u{3099}.txt"), "が.txt");
    }

    #[test]
    fn direction_characters_become_visible() {
        assert_eq!(local_name("holiday\u{202E}gpj.exe"), "holiday[U+202E]gpj.exe");
    }

    #[test]
    fn long_names_keep_their_extension() {
        let name = local_name(&format!("{}.jpeg", "ü".repeat(300)));
        assert!(name.len() <= 240 && name.ends_with("~.jpeg"), "{name}");
        assert!(local_name(&"x".repeat(400)).len() <= 240);
        assert!(local_name(&format!("a.{}", "x".repeat(400))).len() <= 240);
    }

    #[test]
    fn existing_files_and_folders_are_never_replaced() {
        let dir = tempfile::tempdir().unwrap();
        for (number, expected) in [(1, "a.txt"), (2, "a (2).txt"), (3, "a (3).txt")] {
            let part = dir.path().join("part");
            std::fs::write(&part, number.to_string()).unwrap();
            let done = move_to_unique(&part, dir.path(), "a.txt").unwrap();
            assert_eq!(done, dir.path().join(expected));
            assert_eq!(std::fs::read_to_string(done).unwrap(), number.to_string());
        }
        std::fs::create_dir(dir.path().join("b")).unwrap();
        let part = dir.path().join("part");
        std::fs::write(&part, "x").unwrap();
        assert_eq!(
            move_to_unique(&part, dir.path(), "b").unwrap(),
            dir.path().join("b (2)")
        );
        assert_eq!(
            create_unique_folder(dir.path(), "v1.0").unwrap(),
            dir.path().join("v1.0")
        );
        assert_eq!(
            create_unique_folder(dir.path(), "v1.0").unwrap(),
            dir.path().join("v1.0 (2)")
        );
    }

    proptest! {
        #[test]
        fn accepted_paths_are_always_safe(wire in any::<String>()) {
            check(&wire);
        }

        #[test]
        fn accepted_paths_are_always_safe_with_nasty_parts(
            parts in proptest::collection::vec("(\\.\\.|\\.|CON|nul|[eu<]\u{338}?\u{308}|[a-c. ]{0,4}|[:/\\\\\u{202E}*?\u{0}-\u{1F}]|é{100,130}){1,3}", 1..5)
        ) {
            check(&parts.join("/"));
        }
    }

    #[test]
    fn cleaning_twice_changes_nothing() {
        let long = format!("CONIN$.{}", "a".repeat(233));
        let once = local_name(&long);
        assert_eq!(local_name(&once), once);
    }

    /// The rules that must hold for any input. The fuzzer uses the same ones.
    fn check(wire: &str) {
        let Ok(path) = SafePath::parse(wire) else { return };
        for part in path.parts() {
            assert!(!part.is_empty() && part.len() <= 255, "{part:?}");
            assert!(
                !part.contains(['/', '\\', ':', '\0', '<', '>', '"', '|', '?', '*']),
                "{part:?}"
            );
            assert!(
                !part
                    .chars()
                    .any(|c| c.is_control() || matches!(c, '\u{202A}'..='\u{202E}')),
                "{part:?}"
            );
            assert!(!part.ends_with(['.', ' ']), "{part:?}");
            assert_eq!(&local_name(part), part, "not stable");
        }
        assert!(
            path.to_path()
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_)))
        );
    }
}
