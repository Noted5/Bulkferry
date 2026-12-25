//! Small JSON files that survive a crash while they are written.

use serde::Serialize;
use serde::de::DeserializeOwned;
use std::io::Write as _;
use std::path::Path;

/// Reads a file. A missing file gives the default. A damaged one is kept as
/// `name.damaged` and also gives the default, so the program can still start.
pub fn load<T: DeserializeOwned + Default>(path: &Path) -> std::io::Result<T> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(T::default()),
        Err(error) => return Err(error),
    };
    match serde_json::from_slice(&bytes) {
        Ok(value) => Ok(value),
        Err(_) => {
            std::fs::rename(path, path.with_added_extension("damaged"))?;
            Ok(T::default())
        }
    }
}

/// Writes to a second file first and then swaps it in.
pub fn save<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let new = path.with_added_extension("new");
    let mut file = std::fs::File::create(&new)?;
    file.write_all(&serde_json::to_vec_pretty(value)?)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(new, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damaged_files_are_kept_and_replaced_by_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("deep/list.json");
        assert_eq!(load::<Vec<u32>>(&path).unwrap(), Vec::<u32>::new());
        save(&path, &vec![1, 2]).unwrap();
        save(&path, &vec![1, 2, 3]).unwrap();
        assert_eq!(load::<Vec<u32>>(&path).unwrap(), [1, 2, 3]);
        std::fs::write(&path, "[1, 2").unwrap();
        assert_eq!(load::<Vec<u32>>(&path).unwrap(), Vec::<u32>::new());
        assert!(dir.path().join("deep/list.json.damaged").exists());
    }
}
