//! Registers Bulkferry in Windows, removes it again, and gets the part of Windows that the window needs.

use super::{registry, say};
use bf_ipc::Command;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use windows::Win32::Foundation::{ERROR_SUCCESS, HANDLE, HWND, WIN32_ERROR};
use windows::Win32::Security::Cryptography::{CERT_NAME_SIMPLE_DISPLAY_TYPE, CertGetNameStringW};
use windows::Win32::Security::WinTrust::*;
use windows::Win32::System::Com::Urlmon::URLDownloadToFileW;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, PWSTR, w};

/// The window needs at least this version. It comes from `windows-reactor`.
const NEEDED: [u16; 3] = [2, 6, 4];
/// The first version of Windows that starts the window without the loader below
const WINDOWS_11: u32 = 22_000;
/// Where the loader comes from: a package of Microsoft with a fixed version and checksum. Its licence allows only
/// Microsoft and apps to hand it out, so it comes from there, and only where somebody needs it. See decision 0002.
const LOADER: &str = "https://api.nuget.org/v3-flatcontainer/microsoft.windowsappsdk.foundation/2.7.2/microsoft.windowsappsdk.foundation.2.7.2.nupkg";
const LOADER_SHA256: &str = "a9adc6a1b868aa3ff4b726a27998f2c6d40de025ca3aa5f695d7d93b04062b38";
/// The version that Bulkferry installs, from Microsoft's list of downloads.
const RUNTIME: &str = "2.7/2.7.2";
const PAGE: &str = "https://learn.microsoft.com/windows/apps/windows-app-sdk/downloads";

// Not from the `windows` crate: its part for packages would keep the window from starting on Windows 10.
// `crates/bf-ui-windows/tests/windows_10.rs` checks that.
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetPackagesByPackageFamily(
        family: PCWSTR,
        count: *mut u32,
        names: *mut PWSTR,
        length: *mut u32,
        buffer: PWSTR,
    ) -> WIN32_ERROR;
}

/// An update leaves off what the person has switched off.
pub fn install(autostart: bool, menu: bool) -> i32 {
    let result = registry::set_menu(menu).and_then(|()| registry::set_autostart(autostart));
    if let Err(error) = result {
        say(&format!("Bulkferry is not set up completely ({error})"), MB_ICONERROR);
        return 1;
    }
    0
}

/// Stops the running agent and leaves no trace in Windows. Settings and received files stay.
pub fn uninstall(data_dir: &Path) -> i32 {
    if bf_ipc::send(data_dir, Command::Quit).is_ok() {
        // It says goodbye to other devices first.
        std::thread::sleep(Duration::from_secs(1));
    }
    super::notify::clear();
    registry::remove_all();
    _ = std::fs::remove_file(data_dir.join("icon.ico"));
    0
}

/// Whether the window can open.
pub fn window_can_open(data_dir: &Path) -> bool {
    runtime_is_there() && loader_is_there(data_dir)
}

fn loader_is_there(data_dir: &Path) -> bool {
    let build = windows_version::OsVersion::current().build;
    build >= WINDOWS_11 || bf_ipc::loader(data_dir).is_file()
}

/// Takes the one small library out of Microsoft's package.
fn get_loader(data_dir: &Path) -> Result<(), String> {
    let trouble = |error: String| format!("A part from Microsoft for Windows 10 is missing ({error}).");
    let package = crate::release::known(LOADER, LOADER_SHA256).map_err(trouble)?;
    let kind = if std::env::consts::ARCH == "aarch64" {
        "win-arm64"
    } else {
        "win-x64"
    };
    let path = bf_ipc::loader(data_dir);
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(package)).map_err(|error| trouble(error.to_string()))?;
    let mut save = |inside: &str, to: &Path| -> std::io::Result<()> {
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut zip.by_name(inside).map_err(std::io::Error::other)?, &mut bytes)?;
        std::fs::create_dir_all(to.parent().unwrap_or(to))?;
        // It counts as there only when it is complete.
        let part = to.with_extension("part");
        let mut file = std::fs::File::create(&part)?;
        std::io::Write::write_all(&mut file, &bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(part, to)
    };
    save("license.txt", &path.with_extension("license.txt"))
        .and_then(|()| save(&format!("runtimes/{kind}/native/{name}"), &path))
        .map_err(|error| trouble(bf_core::text::reason(&error)))
}

/// Whether the Windows App Runtime for this user is new enough.
fn runtime_is_there() -> bool {
    let architecture = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        _ => "x64",
    };
    packages(w!("Microsoft.WindowsAppRuntime.2_8wekyb3d8bbwe"))
        .iter()
        .any(|name| fits(name, architecture))
}

/// A full name is `name_version_architecture__publisher`.
fn fits(name: &str, architecture: &str) -> bool {
    let mut parts = name.split('_').skip(1);
    let version = parts.next().unwrap_or_default();
    let version: Vec<u16> = version.split('.').filter_map(|part| part.parse().ok()).collect();
    parts.next() == Some(architecture) && version.as_slice() >= NEEDED.as_slice()
}

fn packages(family: PCWSTR) -> Vec<String> {
    let (mut count, mut length) = (0, 0);
    // SAFETY: the first call only asks for the sizes, and the second gets buffers of these sizes.
    unsafe {
        _ = GetPackagesByPackageFamily(family, &mut count, std::ptr::null_mut(), &mut length, PWSTR::null());
        let mut names = vec![PWSTR::null(); count as usize];
        let mut buffer = vec![0_u16; length as usize];
        let start = PWSTR(buffer.as_mut_ptr());
        let result = GetPackagesByPackageFamily(family, &mut count, names.as_mut_ptr(), &mut length, start);
        if result != ERROR_SUCCESS {
            return Vec::new();
        }
        names.truncate(count as usize);
        names.iter().filter_map(|name| name.to_string().ok()).collect()
    }
}

/// Asks once, then downloads and installs. Blocks until it is done.
/// Returns whether the window can open now.
pub fn offer_runtime(data_dir: &Path) -> bool {
    static ASKING: AtomicBool = AtomicBool::new(false);
    if ASKING.swap(true, Ordering::Relaxed) {
        return false;
    }
    let question = "Bulkferry needs a free part of Windows from Microsoft to show its window: \
                    the Windows App Runtime.\n\nDownload it from Microsoft (125 MB) and install it now? \
                    This can take a few minutes. The licence terms of Microsoft apply to it.";
    let mut done = false;
    if say(question, MB_YESNO | MB_ICONQUESTION) == IDYES {
        match get_runtime().and_then(|()| get_missing_loader(data_dir)) {
            Ok(()) => done = true,
            Err(problem) => {
                let words = format!("{problem}\n\nOpen the download page of Microsoft to install it by hand?");
                if say(&words, MB_YESNO | MB_ICONWARNING) == IDYES {
                    // SAFETY: opens a fixed address in the browser.
                    unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(PAGE), None, None, SW_SHOWNORMAL) };
                }
            }
        }
    }
    ASKING.store(false, Ordering::Relaxed);
    done
}

fn get_missing_loader(data_dir: &Path) -> Result<(), String> {
    if loader_is_there(data_dir) {
        Ok(())
    } else {
        get_loader(data_dir)
    }
}

fn get_runtime() -> Result<(), String> {
    // On Windows 10, only the small loader may be missing.
    if runtime_is_there() {
        return Ok(());
    }
    let architecture = if std::env::consts::ARCH == "aarch64" {
        "arm64"
    } else {
        "x64"
    };
    let address = format!("https://aka.ms/windowsappsdk/{RUNTIME}/windowsappruntimeinstall-{architecture}.exe");
    // A new folder with a random name, only for this file. It disappears at the end.
    let folder = tempfile::tempdir().map_err(|error| error.to_string())?;
    let file = folder.path().join("windowsappruntimeinstall.exe");
    // SAFETY: both strings live until the end of the call.
    unsafe { URLDownloadToFileW(None, &HSTRING::from(address), &HSTRING::from(file.as_path()), 0, None) }
        .map_err(|error| format!("The download from Microsoft did not work ({}).", error.message()))?;
    if signer(&file).as_deref() != Some("Microsoft Corporation") {
        return Err(
            "The downloaded file does not have a valid signature from Microsoft, so Bulkferry did not run it.".into(),
        );
    }
    // It is a console program and would open an empty black window.
    let status = std::process::Command::new(&file)
        .arg("--quiet")
        .creation_flags(CREATE_NO_WINDOW.0)
        .status();
    let status = status.map_err(|error| format!("The installer from Microsoft does not start ({error})."))?;
    if runtime_is_there() {
        return Ok(());
    }
    let code = status.code().unwrap_or_default();
    Err(format!(
        "The installer from Microsoft did not finish (code 0x{code:08x})."
    ))
}

/// Who signed a program. `None` if the file was changed or Windows does not trust the signature.
fn signer(file: &Path) -> Option<String> {
    let path = HSTRING::from(file);
    let mut info = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: PCWSTR(path.as_ptr()),
        hFile: HANDLE::default(),
        pgKnownSubject: std::ptr::null_mut(),
    };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_WHOLECHAIN,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut info },
        dwStateAction: WTD_STATEACTION_VERIFY,
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    let nobody = HWND(-1_isize as _);
    // SAFETY: the structures live until the last call, which frees what the first one made.
    unsafe {
        let trusted = WinVerifyTrust(nobody, &mut action, (&raw mut data).cast()) == 0;
        let name = trusted.then(|| {
            let signer = WTHelperGetProvSignerFromChain(WTHelperProvDataFromStateData(data.hWVTStateData), 0, false, 0);
            let certificate = signer.as_ref()?.pasCertChain.as_ref()?.pCert;
            let mut name = [0_u16; 256];
            let length = CertGetNameStringW(certificate, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, None, Some(&mut name));
            Some(String::from_utf16_lossy(&name[..(length as usize).saturating_sub(1)]))
        });
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        _ = WinVerifyTrust(nobody, &mut action, (&raw mut data).cast());
        name.flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_compared_as_numbers() {
        let name = |version: &str| format!("Microsoft.WindowsAppRuntime.2_{version}_x64__8wekyb3d8bbwe");
        for good in ["2.6.4.0", "2.10.0.0", "2.7.2.0"] {
            assert!(fits(&name(good), "x64"), "{good}");
            assert!(!fits(&name(good), "arm64"), "{good}");
        }
        for old in ["2.6.3.0", "2.5.10.0", "1.9.9.0", "", "x"] {
            assert!(!fits(&name(old), "x64"), "{old}");
        }
    }

    #[test]
    #[ignore = "loads 7 MB from Microsoft"]
    fn the_loader_for_windows_10_comes_from_microsoft() {
        let folder = tempfile::tempdir().unwrap();
        get_loader(folder.path()).unwrap();
        let library = bf_ipc::loader(folder.path());
        assert_eq!(signer(&library).as_deref(), Some("Microsoft Corporation"));
        assert!(library.with_extension("license.txt").is_file());
    }

    #[test]
    fn only_untouched_signed_files_have_a_signer() {
        // This program has just been built, and nobody signed it.
        let own = std::env::current_exe().unwrap();
        assert_eq!(signer(&own), None);
        assert_eq!(signer(Path::new("does not exist")), None);
        // Part of every Windows, with the signature inside the file.
        let shell = Path::new(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe");
        let edge = Path::new(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe");
        for signed in [shell, edge] {
            let Some(name) = signer(signed) else { continue };
            assert!(name.starts_with("Microsoft"), "{name}");
            let folder = tempfile::tempdir().unwrap();
            let copy = folder.path().join("changed.exe");
            let mut bytes = std::fs::read(signed).unwrap();
            let middle = bytes.len() / 2;
            bytes[middle] ^= 1;
            std::fs::write(&copy, bytes).unwrap();
            assert_eq!(signer(&copy), None);
            println!("checked with {} by {name}", signed.display());
        }
    }
}
