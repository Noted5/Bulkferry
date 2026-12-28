//! How the agent, the window and the right-click entry talk to each other.
//!
//! Every message is one line of JSON. A connection starts with a [`Request`]. After
//! [`Request::Do`] the agent sends one [`Reply`]. After [`Request::Watch`] it keeps
//! sending [`Push`] messages until the window closes.

mod client;
pub mod form;
mod messages;
#[cfg(windows)]
mod owner;
pub mod tree;
pub mod words;

pub use client::{Problem, Watch, send, watch};
pub use messages::*;

use interprocess::local_socket::{ListenerOptions, Name};
use std::io;
use std::path::Path;

/// One message, ready to be sent.
pub fn line(message: &impl serde::Serialize) -> io::Result<Vec<u8>> {
    let mut line = serde_json::to_vec(message)?;
    line.push(b'\n');
    Ok(line)
}

/// Set for a window that the agent has opened. If the agent ends in that moment, the window must not start it again.
pub const OPENED: &str = "BULKFERRY_OPENED";

/// The AppImage that this program came in. It is only unpacked for as long as it runs, and the file itself stays.
///
/// Every program that is started from an AppImage inherits these variables, so they may be about another one.
#[cfg(target_os = "linux")]
pub fn app_image() -> Option<std::path::PathBuf> {
    let unpacked = Path::new(&std::env::var_os("APPDIR")?).canonicalize().ok()?;
    let own = std::env::current_exe().ok()?.starts_with(unpacked);
    own.then(|| std::env::var_os("APPIMAGE").map(Into::into)).flatten()
}

/// The library of Microsoft that starts the window on Windows 10. The agent fetches it, and the window loads it.
#[cfg(windows)]
pub fn loader(data_dir: &Path) -> std::path::PathBuf {
    data_dir
        .join("loader")
        .join("Microsoft.WindowsAppRuntime.Bootstrap.dll")
}

/// Longest line. A selection of 100,000 long paths stays below it.
pub const MAX_LINE: u64 = 64 << 20;

/// The pipe depends on the data folder. So every user has an own one,
/// and tests with an own folder never meet the real agent.
#[cfg(windows)]
fn name(data_dir: &Path) -> io::Result<Name<'static>> {
    use interprocess::local_socket::{GenericNamespaced, ToNsName as _};
    // FNV-1a. The menu DLL and the agent can come from different builds, so the hash must never change.
    let text = data_dir.to_string_lossy().to_lowercase();
    let hash = text.bytes().fold(0xCBF2_9CE4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01B3)
    });
    format!("bulkferry-{hash:016x}").to_ns_name::<GenericNamespaced>()
}

/// A socket inside the data folder, which only the owner can open.
#[cfg(unix)]
fn name(data_dir: &Path) -> io::Result<Name<'static>> {
    use interprocess::local_socket::{GenericFilePath, ToFsName as _};
    data_dir.join("agent.sock").to_fs_name::<GenericFilePath>()
}

/// Options for the agent's side. Only the same user can connect.
pub fn listener(data_dir: &Path) -> io::Result<ListenerOptions<'static>> {
    let options = ListenerOptions::new().name(name(data_dir)?);
    #[cfg(windows)]
    {
        use interprocess::os::windows::local_socket::ListenerOptionsExt as _;
        use interprocess::os::windows::security_descriptor::SecurityDescriptor;
        // Full access for the owner of the pipe and for Windows itself, nobody else.
        let access = SecurityDescriptor::deserialize(widestring::u16cstr!("D:P(A;;GA;;;OW)(A;;GA;;;SY)"))?;
        Ok(options.security_descriptor(access))
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::create_dir_all(data_dir)?;
        std::fs::set_permissions(data_dir, std::fs::Permissions::from_mode(0o700))?;
        // A crash leaves the socket file behind. The library would also take it from an agent that is still running.
        if std::os::unix::net::UnixStream::connect(data_dir.join("agent.sock")).is_ok() {
            return Err(io::ErrorKind::AddrInUse.into());
        }
        Ok(options.try_overwrite(true))
    }
}
