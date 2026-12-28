//! New versions from GitHub.
//!
//! Only finished releases count: drafts, previews and test builds have no place at this address. Velopack installs
//! them, but it believes everything that the address says. So the list of files is only used if it carries a
//! signature made with the key of BulkShare. The list holds the checksum of the package. See decision 0003.

use crate::Updates;
use crate::release::{self, MAX_PACKAGE, signed};
use std::io::{Read as _, Write as _};
use std::path::Path;
use std::sync::Mutex;
use std::sync::mpsc::Sender;
use velopack::bundle::Manifest;
use velopack::sources::UpdateSource;
use velopack::{Error, UpdateCheck, UpdateInfo, UpdateManager, VelopackAsset, VelopackAssetFeed};

/// Name of the package. It never changes, or installed copies would not find their updates.
const PACKAGE: &str = "BulkShare";

fn other(problem: impl std::fmt::Display) -> Error {
    Error::Other(problem.to_string())
}

/// Files that may be installed. Everything unusual is refused.
fn read_list(key: &[u8; 32], list: &[u8], signature: &[u8]) -> Result<VelopackAssetFeed, Error> {
    if !signed(key, list, signature) {
        return Err(other(
            "The release is not signed by BulkShare, so nothing was installed",
        ));
    }
    let feed: VelopackAssetFeed = serde_json::from_slice(list).map_err(other)?;
    let plain = |name: &str| name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
    let good = feed.Assets.iter().all(|file| {
        // Without this checksum, Velopack would be content with a weaker one.
        file.PackageId == PACKAGE && file.SHA256.len() == 64 && file.Size <= MAX_PACKAGE && plain(&file.FileName)
    });
    if !good {
        return Err(other("The release has an unexpected form, so nothing was installed"));
    }
    Ok(feed)
}

struct GitHub {
    agent: ureq::Agent,
    key: [u8; 32],
}

impl UpdateSource for GitHub {
    fn get_release_feed(&self, channel: &str, _: &Manifest, _: &str) -> Result<VelopackAssetFeed, Error> {
        let name = format!("releases.{channel}.json");
        let small = |name: &str| release::small(&self.agent, name).map_err(other);
        // Without a signature, it is as bad as with a wrong one.
        let signature = small(&format!("{name}.sig")).unwrap_or_default();
        read_list(&self.key, &small(&name)?, &signature)
    }

    /// Velopack compares the size and the checksum with the signed list afterwards.
    fn download_release_entry(
        &self,
        file: &VelopackAsset,
        to: &Path,
        progress: Option<Sender<i16>>,
    ) -> Result<(), Error> {
        let body = release::open(&self.agent, &file.FileName).map_err(other)?;
        let mut body = body.into_reader().take(file.Size + 1);
        let mut out = std::fs::File::create(to)?;
        let (mut buffer, mut done, mut shown) = (vec![0; 256 << 10], 0, 0);
        loop {
            let count = body.read(&mut buffer)?;
            if count == 0 {
                return Ok(());
            }
            out.write_all(&buffer[..count])?;
            done += count as u64;
            let percent = (done * 100 / file.Size.max(1)).min(100) as i16;
            if percent > shown {
                shown = percent;
                progress.iter().for_each(|progress| _ = progress.send(percent));
            }
        }
    }
}

pub struct Updater {
    manager: UpdateManager,
    found: Mutex<Option<UpdateInfo>>,
}

impl Updater {
    /// `None` for a copy that was not installed with the installer, and as long as there is no key.
    pub fn new() -> Option<Self> {
        let source = GitHub {
            agent: release::agent(),
            key: release::key()?,
        };
        Some(Self {
            manager: UpdateManager::new(source, None, None).ok()?,
            found: Mutex::default(),
        })
    }

    fn found(&self) -> Result<UpdateInfo, String> {
        let found = self.found.lock().unwrap().clone();
        found.ok_or_else(|| "Look for updates first".into())
    }
}

impl Updates for Updater {
    fn check(&self) -> Result<Option<String>, String> {
        let found = match self.manager.check_for_updates().map_err(words)? {
            UpdateCheck::UpdateAvailable(update) => Some(*update),
            _ => None,
        };
        let version = found.as_ref().map(|update| update.TargetFullRelease.Version.clone());
        *self.found.lock().unwrap() = found;
        Ok(version)
    }

    fn download(&self, progress: &mut dyn FnMut(u8)) -> Result<(), String> {
        let update = self.found()?;
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            let work = scope.spawn(|| self.manager.download_updates(&update, Some(send)));
            while let Ok(percent) = receive.recv() {
                progress(percent.clamp(0, 100) as u8);
            }
            work.join()
                .map_err(|_| "The update stopped unexpectedly".to_owned())?
                .map_err(words)
        })
    }

    fn install(&self, window: bool) -> Result<(), String> {
        let update = self.found()?;
        let arguments: &[&str] = if window {
            &["--updated"]
        } else {
            &["--updated", "--background"]
        };
        self.manager
            .wait_exit_then_apply_updates(&update, true, true, arguments)
            .map_err(words)
    }
}

fn words(error: Error) -> String {
    match error {
        Error::ChecksumInvalid(..) | Error::SizeInvalid(..) => {
            "The download was damaged, so it was not installed. Try again".into()
        }
        Error::Io(error) => format!("The update did not work ({})", bs_core::text::reason(&error)),
        Error::Other(words) => words,
        error => format!("The update did not work ({error})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair as _};

    #[test]
    fn only_signed_lists_with_strong_checksums_count() {
        let pair = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
        let key: [u8; 32] = pair.public_key().as_ref().try_into().unwrap();
        let list = |package: &str, name: &str, checksum: usize| {
            let checksum = "a".repeat(checksum);
            format!(
                r#"{{"Assets":[{{"PackageId":"{package}","Version":"9.0.0","Type":"Full","FileName":"{name}",
                "SHA1":"b","SHA256":"{checksum}","Size":10}}]}}"#
            )
        };
        let read = |list: &str| read_list(&key, list.as_bytes(), pair.sign(list.as_bytes()).as_ref());
        let good = list(PACKAGE, "BulkShare-9.0.0-full.nupkg", 64);
        assert_eq!(read(&good).unwrap().Assets[0].Version, "9.0.0");
        for bad in [
            list("Other", "a.nupkg", 64),
            list(PACKAGE, "../a.nupkg", 64),
            list(PACKAGE, "https://example.com/a", 64),
            list(PACKAGE, "a.nupkg", 0),
            "{}x".into(),
        ] {
            assert!(read(&bad).is_err(), "{bad}");
        }
        // Another key, a changed list, no signature.
        let stranger = Ed25519KeyPair::from_seed_unchecked(&[8; 32]).unwrap();
        let changed = good.replace("9.0.0", "9.0.1");
        for (list, signature) in [
            (&good, stranger.sign(good.as_bytes()).as_ref().to_vec()),
            (&changed, pair.sign(good.as_bytes()).as_ref().to_vec()),
            (&good, Vec::new()),
        ] {
            assert!(read_list(&key, list.as_bytes(), &signature).is_err());
        }
    }
}
