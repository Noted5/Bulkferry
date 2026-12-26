//! Turns a selection of files and folders into the list that is offered.

use crate::filename::{numbered, wire_name};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// One file, or one empty folder, on this device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub disk: PathBuf,
    /// Relative path with `/`, as another device sees it.
    pub path: String,
    pub size: u64,
    pub modified: Option<i64>,
    pub dir: bool,
}

#[derive(Debug, Default)]
pub struct Selection {
    pub files: Vec<Source>,
    /// Links, devices and files that cannot be read, with the reason.
    pub skipped: Vec<(PathBuf, String)>,
}

impl Selection {
    pub fn total(&self) -> u64 {
        self.files.iter().map(|file| file.size).sum()
    }
}

/// Lists everything in the selection. Links are skipped, because they could
/// lead out of the selected folder or in circles.
pub fn collect(selection: &[PathBuf]) -> Selection {
    let mut result = Selection::default();
    let mut used = HashSet::new();
    for path in selection {
        // "." and ".." have no name of their own, so find out the real one.
        let named = if path.file_name().is_some() {
            path.clone()
        } else {
            path.canonicalize().unwrap_or(path.clone())
        };
        let name = named.file_name().map_or_else(|| "Files".into(), wire_name);
        // Two selected items from different folders can have the same name.
        let folder = path.is_dir();
        let name = (1..)
            .map(|n| numbered(&name, n, folder))
            .find(|n| used.insert(n.to_lowercase()));
        walk(path, name.unwrap_or_default(), true, &mut result);
    }
    result
}

fn walk(disk: &Path, path: String, selected: bool, result: &mut Selection) {
    // A link that the person selected on purpose is followed, links inside folders are not.
    let meta = if selected {
        std::fs::metadata(disk)
    } else {
        std::fs::symlink_metadata(disk)
    };
    let meta = match meta {
        Ok(meta) => meta,
        Err(error) => return result.skipped.push((disk.to_owned(), crate::text::reason(&error))),
    };
    let modified = meta.modified().ok().map(crate::to_ms);
    if meta.is_file() {
        let size = meta.len();
        result.files.push(Source {
            disk: disk.to_owned(),
            path,
            size,
            modified,
            dir: false,
        });
    } else if meta.is_dir() {
        let mut names: Vec<_> = match std::fs::read_dir(disk) {
            Ok(entries) => entries.flatten().map(|entry| entry.file_name()).collect(),
            Err(error) => return result.skipped.push((disk.to_owned(), crate::text::reason(&error))),
        };
        names.sort();
        if names.is_empty() {
            result.files.push(Source {
                disk: disk.to_owned(),
                path,
                size: 0,
                modified,
                dir: true,
            });
            return;
        }
        for name in names {
            walk(&disk.join(&name), format!("{path}/{}", wire_name(&name)), false, result);
        }
    } else {
        result
            .skipped
            .push((disk.to_owned(), "This is a link or a device, not a file".into()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_keep_their_structure_and_names_stay_unique() {
        let dir = tempfile::tempdir().unwrap();
        for file in [
            "x/photos/b/2.jpg",
            "x/photos/1.jpg",
            "y/photos/3.jpg",
            "x/a.txt",
            "y/a.txt",
        ] {
            let path = dir.path().join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, file).unwrap();
        }
        std::fs::create_dir(dir.path().join("x/photos/empty")).unwrap();
        let selection: Vec<_> = ["x/photos", "y/photos", "x/a.txt", "y/a.txt", "missing"]
            .iter()
            .map(|p| dir.path().join(p))
            .collect();
        let result = collect(&selection);
        let paths: Vec<_> = result.files.iter().map(|f| (f.path.as_str(), f.dir)).collect();
        assert_eq!(
            paths,
            [
                ("photos/1.jpg", false),
                ("photos/b/2.jpg", false),
                ("photos/empty", true),
                ("photos (2)/3.jpg", false),
                ("a.txt", false),
                ("a (2).txt", false),
            ]
        );
        assert_eq!(result.skipped.len(), 1);
        assert_eq!(result.total(), (16 + 14 + 14 + 7 + 7) as u64);
    }

    #[cfg(unix)]
    #[test]
    fn links_inside_folders_are_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("folder");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("with:colon"), "1").unwrap();
        std::os::unix::fs::symlink("/etc/passwd", folder.join("secret")).unwrap();
        std::os::unix::fs::symlink(&folder, folder.join("circle")).unwrap();
        let result = collect(&[folder]);
        assert_eq!(result.files.len(), 1);
        assert_eq!(result.files[0].path, "folder/with_colon");
        assert_eq!(result.skipped.len(), 2);
    }
}
