//! Zip files that are made while they are sent. Nothing is compressed, so every byte has a known place:
//! the total size is right from the start, and a download can go on in the middle.

use crate::storage::Data;
use axum::body::Bytes;

pub struct Entry {
    pub name: String,
    pub size: u64,
    pub crc: u32,
    /// Milliseconds since 1970
    pub modified: i64,
    pub data: Data,
}

#[derive(Clone, Debug)]
pub enum Piece {
    Bytes(Bytes),
    File { data: Data, start: u64, size: u64 },
}

impl Piece {
    pub fn size(&self) -> u64 {
        match self {
            Self::Bytes(bytes) => bytes.len() as u64,
            Self::File { size, .. } => *size,
        }
    }
}

const FULL_32: u64 = u32::MAX as u64;
const UTF8_NAMES: u16 = 1 << 11;

pub fn layout(entries: Vec<Entry>) -> Vec<Piece> {
    let mut pieces = Vec::with_capacity(entries.len() * 2 + 1);
    let mut directory = Vec::new();
    let count = entries.len() as u64;
    let mut at = 0u64;
    for entry in entries {
        let large = entry.size >= FULL_32;
        let (date, time) = dos_time(entry.modified);
        let seconds = i32::try_from(entry.modified / 1000).ok();
        let common = |out: &mut Vec<u8>, extra: usize| {
            // Version 4.5 is needed for files over 4 GB.
            put16(out, if large { 45 } else { 20 });
            put16(out, UTF8_NAMES);
            put16(out, 0); // stored
            put16(out, time);
            put16(out, date);
            put32(out, entry.crc);
            for _ in 0..2 {
                put32(out, if large { u32::MAX } else { entry.size as u32 });
            }
            put16(out, entry.name.len() as u16);
            put16(out, extra as u16);
        };
        // The time in UTC. The old field above has no time zone.
        let mut stamp = Vec::new();
        if let Some(seconds) = seconds {
            put16(&mut stamp, 0x5455);
            put16(&mut stamp, 5);
            stamp.push(1);
            stamp.extend(seconds.to_le_bytes());
        }

        let mut local = Vec::with_capacity(64 + entry.name.len());
        let mut extra = Vec::new();
        if large {
            put16(&mut extra, 1);
            put16(&mut extra, 16);
            put64(&mut extra, entry.size);
            put64(&mut extra, entry.size);
        }
        extra.extend(&stamp);
        put32(&mut local, 0x0403_4b50);
        common(&mut local, extra.len());
        local.extend(entry.name.as_bytes());
        local.extend(&extra);

        let far = at >= FULL_32;
        let mut extra = Vec::new();
        if large || far {
            put16(&mut extra, 1);
            put16(&mut extra, if large { 16 } else { 0 } + if far { 8 } else { 0 });
            if large {
                put64(&mut extra, entry.size);
                put64(&mut extra, entry.size);
            }
            if far {
                put64(&mut extra, at);
            }
        }
        extra.extend(&stamp);
        put32(&mut directory, 0x0201_4b50);
        put16(&mut directory, 3 << 8 | 45); // made on Unix, so the rights below count
        common(&mut directory, extra.len());
        put16(&mut directory, 0); // comment
        put16(&mut directory, 0); // disk
        put16(&mut directory, 0); // internal attributes
        put32(&mut directory, 0o100_644 << 16);
        put32(&mut directory, if far { u32::MAX } else { at as u32 });
        directory.extend(entry.name.as_bytes());
        directory.extend(&extra);

        at += local.len() as u64 + entry.size;
        pieces.push(Piece::Bytes(local.into()));
        if entry.size > 0 {
            pieces.push(Piece::File {
                data: entry.data,
                start: 0,
                size: entry.size,
            });
        }
    }
    let size = directory.len() as u64;
    if at >= FULL_32 || size >= FULL_32 || count >= u64::from(u16::MAX) {
        let end = at + size;
        put32(&mut directory, 0x0606_4b50);
        put64(&mut directory, 44);
        put16(&mut directory, 3 << 8 | 45);
        put16(&mut directory, 45);
        put32(&mut directory, 0);
        put32(&mut directory, 0);
        put64(&mut directory, count);
        put64(&mut directory, count);
        put64(&mut directory, size);
        put64(&mut directory, at);
        put32(&mut directory, 0x0706_4b50);
        put32(&mut directory, 0);
        put64(&mut directory, end);
        put32(&mut directory, 1);
    }
    put32(&mut directory, 0x0605_4b50);
    put16(&mut directory, 0);
    put16(&mut directory, 0);
    put16(&mut directory, count.min(u16::MAX.into()) as u16);
    put16(&mut directory, count.min(u16::MAX.into()) as u16);
    put32(&mut directory, size.min(FULL_32) as u32);
    put32(&mut directory, at.min(FULL_32) as u32);
    put16(&mut directory, 0);
    pieces.push(Piece::Bytes(directory.into()));
    pieces
}

/// The part from `start` to `end` (not included).
pub fn cut(pieces: Vec<Piece>, start: u64, end: u64) -> Vec<Piece> {
    let mut at = 0;
    let mut kept = Vec::new();
    for piece in pieces {
        let (from, to) = (start.max(at), end.min(at + piece.size()));
        if from < to {
            let (skip, size) = (from - at, to - from);
            kept.push(match &piece {
                Piece::Bytes(bytes) => Piece::Bytes(bytes.slice(skip as usize..(skip + size) as usize)),
                Piece::File { data, start, .. } => Piece::File {
                    data: data.clone(),
                    start: start + skip,
                    size,
                },
            });
        }
        at += piece.size();
    }
    kept
}

fn put16(out: &mut Vec<u8>, value: u16) {
    out.extend(value.to_le_bytes());
}

fn put32(out: &mut Vec<u8>, value: u32) {
    out.extend(value.to_le_bytes());
}

fn put64(out: &mut Vec<u8>, value: u64) {
    out.extend(value.to_le_bytes());
}

/// Date and time as MS-DOS stored them, in UTC. Only 1980 to 2107 fit.
fn dos_time(ms: i64) -> (u16, u16) {
    let time = jiff::Timestamp::from_millisecond(ms)
        .unwrap_or_default()
        .to_zoned(jiff::tz::TimeZone::UTC);
    if !(1980..=2107).contains(&time.year()) {
        return (1 << 5 | 1, 0);
    }
    let date = (time.year() - 1980) << 9 | i16::from(time.month()) << 5 | i16::from(time.day());
    let clock = i32::from(time.hour()) << 11 | i32::from(time.minute()) << 5 | (i32::from(time.second()) / 2);
    (date as u16, clock as u16)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Spot;
    use std::io::{Read as _, Seek as _, SeekFrom};
    use std::path::PathBuf;

    fn somewhere(path: PathBuf) -> Data {
        Data {
            id: String::new(),
            spot: Spot::Disk(path),
        }
    }

    fn collect(pieces: &[Piece]) -> Vec<u8> {
        let mut out = Vec::new();
        for piece in pieces {
            match piece {
                Piece::Bytes(bytes) => out.extend(bytes),
                Piece::File { data, start, size } => {
                    let Spot::Disk(path) = &data.spot else { panic!() };
                    let mut file = std::fs::File::open(path).unwrap();
                    file.seek(SeekFrom::Start(*start)).unwrap();
                    file.take(*size).read_to_end(&mut out).unwrap();
                }
            }
        }
        out
    }

    fn entry(folder: &std::path::Path, name: &str, content: &[u8]) -> Entry {
        let path = folder.join(format!("{:x}", crc32fast::hash(name.as_bytes())));
        std::fs::write(&path, content).unwrap();
        Entry {
            name: name.into(),
            size: content.len() as u64,
            crc: crc32fast::hash(content),
            modified: 1_700_000_001_000,
            data: somewhere(path),
        }
    }

    #[test]
    fn other_programs_can_read_it_and_every_range_fits() {
        let folder = tempfile::tempdir().unwrap();
        let files = [("a.txt", &b"hello"[..]), ("Größe/日本.bin", &[7; 5000]), ("empty", b"")];
        let pieces = layout(
            files
                .iter()
                .map(|(name, content)| entry(folder.path(), name, content))
                .collect(),
        );
        let all = collect(&pieces);
        assert_eq!(all.len() as u64, pieces.iter().map(Piece::size).sum::<u64>());

        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&all)).unwrap();
        assert_eq!(archive.len(), 3);
        for (name, content) in files {
            let mut found = Vec::new();
            // Reading to the end also compares the checksum.
            archive.by_name(name).unwrap().read_to_end(&mut found).unwrap();
            assert_eq!(found, content);
        }
        for (start, end) in [
            (0, 1),
            (3, 40),
            (30, 4000),
            (5, all.len()),
            (all.len() - 1, all.len()),
            (0, all.len()),
        ] {
            assert_eq!(
                collect(&cut(pieces.clone(), start as u64, end as u64)),
                all[start..end],
                "{start}..{end}"
            );
        }
    }

    /// Without the content, because 9 GB are too much for a test.
    #[test]
    fn large_files_and_many_files_use_the_large_format() {
        let big = |name: &str| Entry {
            name: name.into(),
            size: 5 << 30,
            crc: 1,
            modified: 0,
            data: somewhere("none".into()),
        };
        let pieces = layout(vec![big("one"), big("two")]);
        let Some(Piece::Bytes(end)) = pieces.last() else {
            panic!()
        };
        assert!(end.windows(4).any(|w| w == 0x0606_4b50u32.to_le_bytes()));
        let small = |i: usize| Entry {
            name: i.to_string(),
            size: 0,
            crc: 0,
            modified: 0,
            data: somewhere("none".into()),
        };
        let many = collect(&layout((0..70_000).map(small).collect()));
        assert_eq!(zip::ZipArchive::new(std::io::Cursor::new(many)).unwrap().len(), 70_000);
    }

    #[test]
    fn times() {
        // 2023-11-14 22:13:20 UTC
        assert_eq!(
            dos_time(1_700_000_000_000),
            (43 << 9 | 11 << 5 | 14, 22 << 11 | 13 << 5 | 10)
        );
        assert_eq!(dos_time(0), (33, 0));
    }
}
