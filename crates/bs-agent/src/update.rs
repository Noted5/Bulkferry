//! New versions on Linux and macOS. On Windows, Velopack does this.
//!
//! Every release has a list, `SHA256SUMS`, with the checksum and the name of every file, and the version is part of
//! the name. The list is only used if it carries a signature made with the key of BulkShare. So nobody can pass off
//! another file, or an old one as new. See decision 0003.

use crate::Updates;
use crate::release::{self, MAX_PACKAGE, signed};
use std::io::{Read as _, Write as _};
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;

const LIST: &str = "SHA256SUMS";

/// How this copy came to the computer
#[derive(Debug, Clone, PartialEq)]
enum Copy {
    /// One file that the person has put somewhere
    #[cfg(target_os = "linux")]
    AppImage(PathBuf),
    /// Installed by the system
    #[cfg(target_os = "linux")]
    Package,
    /// The folder `BulkShare.app`
    #[cfg(target_os = "macos")]
    App(PathBuf),
}

impl Copy {
    #[cfg(target_os = "linux")]
    fn own() -> Option<Self> {
        if let Some(image) = bs_ipc::app_image() {
            return Some(Self::AppImage(image));
        }
        let own = std::env::current_exe().ok()?;
        own.starts_with("/usr/lib/bulkshare").then_some(Self::Package)
    }

    #[cfg(target_os = "macos")]
    fn own() -> Option<Self> {
        let own = std::env::current_exe().ok()?.canonicalize().ok()?;
        let app = own
            .ancestors()
            .find(|folder| folder.extension().is_some_and(|end| end == "app"))?;
        // Opened straight from the disk image or from the downloads, macOS shows it from a place that cannot change.
        let fixed = app.starts_with("/Volumes") || app.to_string_lossy().contains("/AppTranslocation/");
        (!fixed).then(|| Self::App(app.into()))
    }

    /// What stands before and after the version in the name of its file
    fn name(&self) -> (&'static str, &'static str) {
        let arm = cfg!(target_arch = "aarch64");
        match self {
            #[cfg(target_os = "linux")]
            Self::AppImage(_) if arm => ("BulkShare-", "-aarch64.AppImage"),
            #[cfg(target_os = "linux")]
            Self::AppImage(_) => ("BulkShare-", "-x86_64.AppImage"),
            #[cfg(target_os = "linux")]
            Self::Package if arm => ("bulkshare_", "_arm64.deb"),
            #[cfg(target_os = "linux")]
            Self::Package => ("bulkshare_", "_amd64.deb"),
            #[cfg(target_os = "macos")]
            Self::App(_) => {
                _ = arm;
                ("BulkShare-", ".dmg")
            }
        }
    }
}

type Version = [u32; 3];

/// Only finished versions: three numbers
fn version(text: &str) -> Option<Version> {
    let mut parts = text.split('.').map(|part| {
        let plain = !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
        plain.then(|| part.parse().ok()).flatten()
    });
    let version = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(version)
}

#[derive(Debug, Clone, PartialEq)]
struct File {
    name: String,
    version: String,
    checksum: [u8; 32],
}

/// The newest file for this copy, if it is newer than `own`
fn find(list: &str, (before, after): (&str, &str), own: &str) -> Option<File> {
    let files = list.lines().filter_map(|line| {
        let (checksum, name) = line.split_once("  ")?;
        let text = name.strip_prefix(before)?.strip_suffix(after)?;
        let file = File {
            name: name.into(),
            version: text.into(),
            checksum: bs_core::devices::parse_hex(checksum)?,
        };
        Some((version(text)?, file))
    });
    let (newest, file) = files.max_by_key(|(version, _)| *version)?;
    (newest > version(own)?).then_some(file)
}

pub struct Updater {
    agent: ureq::Agent,
    key: [u8; 32],
    copy: Copy,
    /// Downloads lie here, where nobody else can change them.
    folder: PathBuf,
    found: Mutex<Option<File>>,
}

impl Updater {
    /// `None` for a copy that nobody has installed, and as long as there is no key
    pub fn new(data_dir: &Path) -> Option<Self> {
        Some(Self {
            agent: release::agent(),
            key: release::key()?,
            copy: Copy::own()?,
            folder: data_dir.join("update"),
            found: Mutex::default(),
        })
    }

    fn found(&self) -> Result<File, String> {
        let found = self.found.lock().unwrap().clone();
        found.ok_or_else(|| "Look for updates first".into())
    }

    fn load(&self, file: &File, progress: &mut dyn FnMut(u8)) -> Result<PathBuf, String> {
        let trouble = |error: std::io::Error| format!("The update did not work ({})", bs_core::text::reason(&error));
        // Left from a download that was interrupted
        _ = std::fs::remove_dir_all(&self.folder);
        std::fs::create_dir_all(&self.folder).map_err(trouble)?;
        let path = self.folder.join(&file.name);
        let body = release::open(&self.agent, &file.name)?;
        let all = body.content_length().unwrap_or(0).max(1);
        let mut body = body.into_reader().take(MAX_PACKAGE);
        let mut out = std::fs::File::create(&path).map_err(trouble)?;
        let mut checksum = aws_lc_rs::digest::Context::new(&aws_lc_rs::digest::SHA256);
        let (mut buffer, mut done, mut shown) = (vec![0; 256 << 10], 0, 0);
        loop {
            let count = body.read(&mut buffer).map_err(trouble)?;
            if count == 0 {
                break;
            }
            checksum.update(&buffer[..count]);
            out.write_all(&buffer[..count]).map_err(trouble)?;
            done += count as u64;
            let percent = (done * 100 / all).min(100) as u8;
            if percent > shown {
                shown = percent;
                progress(percent);
            }
        }
        out.sync_all().map_err(trouble)?;
        if checksum.finish().as_ref() != file.checksum {
            _ = std::fs::remove_file(&path);
            return Err("The download was damaged, so it was not installed. Try again".into());
        }
        Ok(path)
    }
}

impl Updates for Updater {
    fn check(&self) -> Result<Option<String>, String> {
        let list = release::small(&self.agent, LIST)?;
        // Without one, it is as bad as a wrong one.
        let signature = release::small(&self.agent, &format!("{LIST}.sig")).unwrap_or_default();
        if !signed(&self.key, &list, &signature) {
            return Err("The release is not signed by BulkShare, so nothing was installed".into());
        }
        let list = String::from_utf8(list).map_err(|_| "The release has an unexpected form")?;
        let found = find(&list, self.copy.name(), bs_core::VERSION);
        let version = found.as_ref().map(|file| file.version.clone());
        *self.found.lock().unwrap() = found;
        Ok(version)
    }

    /// Also puts it in its place. The programs that run now keep what they have, and the next start is a new one.
    fn download(&self, progress: &mut dyn FnMut(u8)) -> Result<(), String> {
        let file = self.load(&self.found()?, progress)?;
        let result = put(&self.copy, &file);
        _ = std::fs::remove_dir_all(&self.folder);
        result
    }

    /// Starts the new version as soon as this one has ended.
    fn install(&self, window: bool) -> Result<(), String> {
        const WAIT: &str = "while kill -0 \"$1\" 2>/dev/null; do sleep 0.1; done; shift; exec \"$@\"";
        let mut next = Command::new("/bin/sh");
        next.args(["-c", WAIT, "sh", &std::process::id().to_string()]);
        match &self.copy {
            #[cfg(target_os = "linux")]
            Copy::AppImage(image) => next.arg(image),
            #[cfg(target_os = "linux")]
            Copy::Package => next.arg("/usr/lib/bulkshare/bulkshare-agent"),
            #[cfg(target_os = "macos")]
            Copy::App(app) => {
                next.arg("/usr/bin/open");
                // `open` starts it without the surroundings of this program.
                if let Ok(home) = std::env::var("BULKSHARE_HOME") {
                    next.args(["--env", &format!("BULKSHARE_HOME={home}")]);
                }
                next.arg(app).arg("--args")
            }
        };
        next.arg("--updated");
        if !window {
            next.arg("--background");
        }
        // A group of its own, so it does not end together with this program.
        next.process_group(0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let started = next.spawn();
        started
            .map(drop)
            .map_err(|error| format!("The new version does not start ({error}). Open BulkShare again"))
    }
}

/// Puts `new` in the place of `old`, or leaves everything as it was.
fn swap(new: &Path, old: &Path) -> std::io::Result<()> {
    let kept = beside(old, "old");
    std::fs::rename(old, &kept)?;
    if let Err(error) = std::fs::rename(new, old) {
        std::fs::rename(&kept, old)?;
        return Err(error);
    }
    _ = if kept.is_dir() {
        std::fs::remove_dir_all(&kept)
    } else {
        std::fs::remove_file(&kept)
    };
    Ok(())
}

/// A hidden name in the same folder. Only there can one thing take the place of another at once.
fn beside(path: &Path, what: &str) -> PathBuf {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!(".{name}.{what}"))
}

#[cfg(target_os = "linux")]
fn put(copy: &Copy, file: &Path) -> Result<(), String> {
    match copy {
        Copy::AppImage(image) => replace_image(image, file).map_err(|error| {
            let folder = image.parent().unwrap_or(image).display();
            let why = bs_core::text::reason(&error);
            format!("BulkShare cannot change its own file in {folder} ({why}). Load the new version from GitHub")
        }),
        // The system asks for the password.
        Copy::Package => {
            let file = file.to_string_lossy();
            let install = ["apt-get", "install", "--yes", &file];
            let done = Command::new("pkexec").args(install).stdin(Stdio::null()).output();
            match done {
                Ok(answer) if answer.status.success() => Ok(()),
                // Nobody entered the password, or it was wrong.
                Ok(answer) if matches!(answer.status.code(), Some(126 | 127)) => {
                    Err("The update needs the password of an administrator. Nothing was changed".into())
                }
                Ok(_) => Err("The system did not install the package. Load the new version from GitHub".into()),
                Err(_) => Err("This system cannot ask for a password. Load the new version from GitHub".into()),
            }
        }
    }
}

#[cfg(target_os = "linux")]
fn replace_image(image: &Path, file: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    // A link would be replaced itself, and the file behind it stay old.
    let image = image.canonicalize()?;
    let new = beside(&image, "new");
    let done = std::fs::copy(file, &new)
        .and_then(|_| std::fs::set_permissions(&new, std::fs::Permissions::from_mode(0o755)))
        .and_then(|()| swap(&new, &image));
    if done.is_err() {
        _ = std::fs::remove_file(&new);
    }
    done
}

#[cfg(target_os = "macos")]
fn put(copy: &Copy, file: &Path) -> Result<(), String> {
    let Copy::App(app) = copy;
    let place = file.with_extension("image");
    let run = |program: &str, arguments: &[&std::ffi::OsStr]| {
        let done = Command::new(program).args(arguments).stdin(Stdio::null()).output();
        match done {
            Ok(answer) if answer.status.success() => Ok(()),
            _ => Err("macOS did not accept the new version. Load it from GitHub".to_owned()),
        }
    };
    let text = std::ffi::OsStr::new;
    std::fs::create_dir_all(&place).map_err(|error| error.to_string())?;
    let open = ["attach", "-readonly", "-nobrowse", "-noautoopen", "-mountpoint"].map(text);
    run(
        "/usr/bin/hdiutil",
        &[&open[..], &[place.as_os_str(), file.as_os_str()]].concat(),
    )?;
    let new = beside(app, "new");
    let done = (|| {
        _ = std::fs::remove_dir_all(&new);
        run(
            "/usr/bin/ditto",
            &[place.join("BulkShare.app").as_os_str(), new.as_os_str()],
        )?;
        // Every part has to be there, exactly as it was built.
        run(
            "/usr/bin/codesign",
            &[text("--verify"), text("--deep"), text("--strict"), new.as_os_str()],
        )?;
        swap(&new, app).map_err(|error| {
            let folder = app.parent().unwrap_or(app).display();
            let why = bs_core::text::reason(&error);
            format!("BulkShare cannot change itself in {folder} ({why}). Load the new version from GitHub")
        })
    })();
    if done.is_err() {
        _ = std::fs::remove_dir_all(&new);
    }
    _ = run("/usr/bin/hdiutil", &[text("detach"), text("-force"), place.as_os_str()]);
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_newer_files_for_this_copy_count() {
        let sum = "ab".repeat(32);
        let list = [
            "BulkShare-1.2.0-x86_64.AppImage",
            "BulkShare-1.10.0-x86_64.AppImage",
            "BulkShare-9.0.0-aarch64.AppImage",
            "BulkShare-9.0.0-beta-x86_64.AppImage",
            "BulkShare-../9.0.0-x86_64.AppImage",
            "bulkshare_9.0.0_amd64.deb",
        ];
        let list: String = list.iter().map(|name| format!("{sum}  {name}\n")).collect();
        let image = ("BulkShare-", "-x86_64.AppImage");
        let found = find(&list, image, "1.9.9").unwrap();
        assert_eq!((found.version.as_str(), found.checksum), ("1.10.0", [0xAB; 32]));
        assert_eq!(find(&list, image, "1.10.0"), None, "not the same again");
        assert_eq!(find(&list, image, "2.0.0"), None, "never back to an old one");
        assert_eq!(
            find(&list, ("bulkshare_", "_amd64.deb"), "1.0.0").unwrap().version,
            "9.0.0"
        );
        for broken in [
            "",
            "x",
            "abcd  BulkShare-9.0.0-x86_64.AppImage",
            &format!("{sum} BulkShare-9.0.0-x86_64.AppImage"),
        ] {
            assert_eq!(find(broken, image, "1.0.0"), None, "{broken}");
        }
        for text in ["1.2", "1.2.3.4", "1.2.x", "+1.2.3", "1..3", "99999999999.0.0"] {
            assert_eq!(version(text), None, "{text}");
        }
    }

    #[test]
    fn a_new_version_takes_the_place_of_the_old_one_or_nothing_changes() {
        let folder = tempfile::tempdir().unwrap();
        let [old, new] = ["app", "new"].map(|name| folder.path().join(name));
        std::fs::write(&old, "old").unwrap();
        std::fs::write(&new, "new").unwrap();
        swap(&new, &old).unwrap();
        assert_eq!(std::fs::read_to_string(&old).unwrap(), "new");
        assert!(swap(&new, &old).is_err(), "it is gone now");
        assert_eq!(std::fs::read_to_string(&old).unwrap(), "new");
        assert_eq!(
            std::fs::read_dir(folder.path()).unwrap().count(),
            1,
            "nothing is left over"
        );
    }
}
