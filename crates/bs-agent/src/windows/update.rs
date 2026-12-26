//! New versions from GitHub.
//!
//! Only finished releases count: drafts, previews and test builds have no place at this address. Velopack installs
//! them, but it believes everything that the address says. So the list of files is only used if it carries a
//! signature made with the key of BulkShare. The list holds the checksum of the package. See decision 0003.

use crate::Updates;
use std::io::{Read as _, Write as _};
use std::path::Path;
use std::sync::Mutex;
use std::sync::mpsc::Sender;
use std::time::Duration;
use velopack::bundle::Manifest;
use velopack::sources::UpdateSource;
use velopack::{Error, UpdateCheck, UpdateInfo, UpdateManager, VelopackAsset, VelopackAssetFeed};

/// GitHub leads this to the newest release. Only a build for tests uses another one.
const ADDRESS: &str = match option_env!("BULKSHARE_TEST_UPDATES") {
    Some(address) => address,
    None => "https://github.com/Noted5/BulkShare/releases/latest/download",
};
/// The public half of the key, as 64 hex characters.
const KEY: &str = match option_env!("BULKSHARE_TEST_KEY") {
    Some(key) => key,
    None => include_str!("../../../../assets/update-key.txt"),
};
/// Name of the package. It never changes, or installed copies would not find their updates.
const PACKAGE: &str = "BulkShare";
const MAX_LIST: u64 = 1 << 20;
const MAX_PACKAGE: u64 = 500 << 20;

fn other(problem: impl std::fmt::Display) -> Error {
    Error::Other(problem.to_string())
}

fn key(text: &str) -> Option<[u8; 32]> {
    bs_core::devices::parse_hex(text.trim())
}

/// Whether the key of BulkShare has signed exactly these bytes.
fn signed(key: &[u8; 32], list: &[u8], signature: &[u8]) -> bool {
    let key = aws_lc_rs::signature::UnparsedPublicKey::new(&aws_lc_rs::signature::ED25519, key);
    key.verify(list, signature).is_ok()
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

impl GitHub {
    fn new(key: [u8; 32]) -> Self {
        let config = ureq::Agent::config_builder()
            .https_only(ADDRESS.starts_with("https:"))
            .user_agent("BulkShare")
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_response(Some(Duration::from_secs(20)))
            // Slow, but not for ever.
            .timeout_recv_body(Some(Duration::from_secs(60 * 60)));
        Self {
            agent: config.build().into(),
            key,
        }
    }

    fn open(&self, name: &str) -> Result<ureq::Body, Error> {
        match self.agent.get(format!("{ADDRESS}/{name}")).call() {
            Ok(answer) => Ok(answer.into_body()),
            Err(ureq::Error::StatusCode(404)) => Err(other("There is no release yet")),
            Err(_) => Err(other("GitHub does not answer. Check the internet connection")),
        }
    }

    fn small(&self, name: &str) -> Result<Vec<u8>, Error> {
        let mut bytes = Vec::new();
        let mut body = self.open(name)?.into_reader().take(MAX_LIST);
        body.read_to_end(&mut bytes)?;
        Ok(bytes)
    }
}

impl UpdateSource for GitHub {
    fn get_release_feed(&self, channel: &str, _: &Manifest, _: &str) -> Result<VelopackAssetFeed, Error> {
        let name = format!("releases.{channel}.json");
        read_list(&self.key, &self.small(&name)?, &self.small(&format!("{name}.sig"))?)
    }

    /// Velopack compares the size and the checksum with the signed list afterwards.
    fn download_release_entry(
        &self,
        file: &VelopackAsset,
        to: &Path,
        progress: Option<Sender<i16>>,
    ) -> Result<(), Error> {
        let mut body = self.open(&file.FileName)?.into_reader().take(file.Size + 1);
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
        let source = GitHub::new(key(KEY)?);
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
