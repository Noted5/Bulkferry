//! Creates a zip while it is being sent. Nothing is written to a temporary file.

use crate::filename::{local_name, numbered};
use crate::sources::Source;
use std::collections::{HashMap, HashSet};
use std::io::{Read as _, Write};
use zip::CompressionMethod;
use zip::write::{SimpleFileOptions, ZipWriter};

/// Types that are compressed already, so trying again only costs time.
const COMPRESSED: &[&str] = &[
    "7z", "aac", "apk", "avif", "br", "bz2", "cab", "cr2", "cr3", "deb", "dmg", "docx", "epub", "flac", "gif", "gz",
    "heic", "heif", "jar", "jpeg", "jpg", "jxl", "m4a", "m4v", "mkv", "mov", "mp3", "mp4", "mpg", "msix", "odt", "ogg",
    "opus", "pdf", "png", "pptx", "rar", "rpm", "tgz", "webm", "webp", "wma", "wmv", "xlsx", "xz", "zip", "zst",
];

fn method(path: &str) -> CompressionMethod {
    let extension = path.rsplit_once('.').map(|(_, extension)| extension.to_lowercase());
    match extension {
        Some(extension) if COMPRESSED.contains(&extension.as_str()) => CompressionMethod::Stored,
        _ => CompressionMethod::Deflated,
    }
}

/// Names for the inside of the zip that every system can unpack. Nobody cleans them on the
/// other side, so "what?.txt" from a Mac has to change here. Two names never become one.
fn names(files: &[Source]) -> Vec<String> {
    let mut given: HashMap<&str, String> = HashMap::new();
    let mut used = HashSet::new();
    let name = |file| {
        let Source { path, dir, .. }: &Source = file;
        let ends = path.match_indices('/').map(|(end, _)| end).chain([path.len()]);
        let (mut start, mut parent) = (0, String::new());
        for end in ends {
            let name = given.entry(&path[..end]).or_insert_with(|| {
                let clean = local_name(&path[start..end]);
                let folder = *dir || end < path.len();
                (1..)
                    .map(|number| format!("{parent}{}", numbered(&clean, number, folder)))
                    .find(|name| used.insert(name.to_lowercase()))
                    .expect("there is always another number")
            });
            parent = format!("{name}/");
            start = end + 1;
        }
        parent.pop();
        parent
    };
    files.iter().map(name).collect()
}

/// The most a zip of these files can need, for progress and the free space check.
pub fn upper_limit(files: &[Source]) -> u64 {
    // Headers, ZIP64 fields and the path twice, plus the 5 bytes Deflate adds per 16 KiB.
    files
        .iter()
        .zip(names(files))
        .map(|(file, name)| file.size + file.size / 3000 + 300 + 2 * name.len() as u64)
        .sum::<u64>()
        + 200
}

/// Writes the zip to `out`. A file that cannot be read stops everything,
/// because a zip that silently misses a file is worse than none.
pub fn write(files: &[Source], out: impl Write) -> std::io::Result<()> {
    let mut zip = ZipWriter::new_stream(out);
    let mut buffer = vec![0; 256 * 1024];
    for (file, name) in files.iter().zip(names(files)) {
        let method = method(&name);
        let mut options = SimpleFileOptions::default()
            .compression_method(method)
            .large_file(file.size > 0xF000_0000)
            .unix_permissions(if file.dir { 0o755 } else { 0o644 });
        if method == CompressionMethod::Deflated {
            options = options.compression_level(Some(1));
        }
        if let Some(time) = file.modified.and_then(zip_time) {
            options = options.last_modified_time(time);
        }
        if file.dir {
            zip.add_directory(name, options).map_err(std::io::Error::from)?;
            continue;
        }
        zip.start_file(name, options).map_err(std::io::Error::from)?;
        let mut input = std::fs::File::open(&file.disk)?;
        let mut left = file.size;
        loop {
            let count = input.read(&mut buffer)?;
            if count as u64 > left || (count == 0 && left > 0) {
                return Err(std::io::Error::other(format!(
                    "{} changed while it was sent",
                    file.path
                )));
            }
            if count == 0 {
                break;
            }
            left -= count as u64;
            zip.write_all(&buffer[..count])?;
        }
    }
    zip.finish().map_err(std::io::Error::from)?;
    Ok(())
}

/// Zip files store local time without a time zone.
fn zip_time(ms: i64) -> Option<zip::DateTime> {
    let time = jiff::Timestamp::from_millisecond(ms)
        .ok()?
        .to_zoned(jiff::tz::TimeZone::system());
    let year = u16::try_from(time.year()).ok()?;
    let [month, day, hour, minute, second] =
        [time.month(), time.day(), time.hour(), time.minute(), time.second()].map(|part| part.cast_unsigned());
    zip::DateTime::from_date_and_time(year, month, day, hour, minute, second).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn zip_contains_everything_and_stays_below_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Ünï");
        std::fs::create_dir_all(folder.join("empty")).unwrap();
        std::fs::write(folder.join("text.txt"), "hello ".repeat(100_000)).unwrap();
        // Random bytes do not get smaller, so this tests the upper limit.
        let mut noise = vec![0; 3_000_000];
        blake3::Hasher::new().finalize_xof().fill(&mut noise);
        std::fs::write(folder.join("noise.bin"), &noise).unwrap();
        std::fs::write(folder.join("photo.JPG"), &noise[..1000]).unwrap();
        let files = crate::sources::collect(&[folder]).files;

        let mut bytes = Vec::new();
        write(&files, &mut bytes).unwrap();
        assert!((bytes.len() as u64) < upper_limit(&files));

        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        assert_eq!(zip.len(), 4);
        assert!(zip.by_name("Ünï/empty/").unwrap().is_dir());
        let mut text = String::new();
        zip.by_name("Ünï/text.txt").unwrap().read_to_string(&mut text).unwrap();
        assert_eq!(text.len(), 600_000);
        let photo = zip.by_name("Ünï/photo.JPG").unwrap();
        assert_eq!((photo.compression(), photo.size()), (CompressionMethod::Stored, 1000));
    }

    #[test]
    fn names_inside_the_zip_work_everywhere() {
        let file = |path: &str| Source {
            disk: Default::default(),
            path: path.into(),
            size: 0,
            modified: None,
            dir: path.ends_with("empty"),
        };
        let paths = [
            "x/what?.txt",
            "x/what_.txt",
            "x/CON.txt",
            "x/A.txt",
            "x/a.txt",
            "a_",
            "a?/b",
            "a?/c",
            "x/end. /empty",
        ];
        assert_eq!(
            names(&paths.map(file)),
            [
                "x/what_.txt",
                "x/what_ (2).txt",
                "x/CON_.txt",
                "x/A.txt",
                "x/a (2).txt",
                "a_",
                "a_ (2)/b",
                "a_ (2)/c",
                "x/end__/empty"
            ]
        );
    }

    #[test]
    fn a_changed_file_stops_the_zip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.txt");
        std::fs::write(&path, "12345").unwrap();
        let files = crate::sources::collect(std::slice::from_ref(&path)).files;
        for text in ["1234", "123456"] {
            std::fs::write(&path, text).unwrap();
            assert!(write(&files, std::io::sink()).is_err());
        }
    }
}
