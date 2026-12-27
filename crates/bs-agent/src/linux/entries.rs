//! Everything BulkShare writes for the desktop: entries for file managers, the start with the system,
//! and the entry in the list of apps. All of it belongs to the current user, and [`remove_all`] removes it again.

use std::io::{self, ErrorKind};
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

const ICON: &str = include_str!("../../../../web/apps/server/public/icon.svg");
/// The mark in the file of Thunar, which holds other actions too
const THUNAR_ID: &str = "<unique-id>bulkshare</unique-id>";

struct Places {
    data: PathBuf,
    config: PathBuf,
    /// This program, as others have to start it
    program: PathBuf,
    /// A package has put the entry for the list of apps into the system.
    packaged: bool,
}

fn places() -> io::Result<Places> {
    let home = std::env::home_dir().ok_or(ErrorKind::NotFound)?;
    let folder = |variable: &str, usual: &str| {
        let set = std::env::var_os(variable).map(PathBuf::from);
        set.filter(|path| path.is_absolute())
            .unwrap_or_else(|| home.join(usual))
    };
    // An AppImage is only unpacked for as long as it runs. The file itself stays.
    let program = match std::env::var_os("APPIMAGE") {
        Some(image) => image.into(),
        None => std::env::current_exe()?,
    };
    Ok(Places {
        data: folder("XDG_DATA_HOME", ".local/share"),
        config: folder("XDG_CONFIG_HOME", ".config"),
        packaged: program.starts_with("/usr"),
        program,
    })
}

/// One argument in a line `Exec=`
fn quoted(path: &Path) -> String {
    let mut out = String::from('"');
    for letter in path.to_string_lossy().chars() {
        match letter {
            // Once for the argument, and once for the file.
            '"' | '`' | '$' => out.extend(['\\', '\\', letter]),
            '\\' => out.push_str("\\\\\\\\"),
            '%' => out.push_str("%%"),
            _ => out.push(letter),
        }
    }
    out.push('"');
    out
}

fn installed(program: &str) -> bool {
    let folders = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&folders).any(|folder| folder.join(program).is_file())
}

/// GNOME Files loads extensions in Python only with an extra package.
fn takes_python() -> bool {
    let roots = std::fs::read_dir("/usr/lib").into_iter().flatten().flatten();
    let folders = roots
        .map(|entry| entry.path())
        .chain(["/usr/lib".into(), "/usr/lib64".into()]);
    folders
        .flat_map(|folder| ["extensions-4", "extensions-3.0"].map(|version| folder.join("nautilus").join(version)))
        .any(|folder| folder.join("libnautilus-python.so").exists())
}

/// A file that belongs to BulkShare alone
struct Own {
    path: PathBuf,
    content: String,
    runs: bool,
}

impl Own {
    fn is_there(&self) -> bool {
        std::fs::read_to_string(&self.path).is_ok_and(|content| content == self.content)
    }

    fn write(&self) -> io::Result<()> {
        if self.is_there() {
            return Ok(());
        }
        std::fs::create_dir_all(self.path.parent().ok_or(ErrorKind::InvalidInput)?)?;
        std::fs::write(&self.path, &self.content)?;
        let mode = if self.runs { 0o755 } else { 0o644 };
        std::fs::set_permissions(&self.path, std::fs::Permissions::from_mode(mode))
    }
}

fn dolphin(places: &Places) -> Own {
    let program = quoted(&places.program);
    Own {
        path: places.data.join("kio/servicemenus/bulkshare.desktop"),
        content: format!(
            "[Desktop Entry]\nType=Service\nMimeType=application/octet-stream;inode/directory;\nActions=bulkshare;\n\
             X-KDE-Priority=TopLevel\n\n[Desktop Action bulkshare]\nName=BulkShare\nIcon=bulkshare\n\
             Exec={program} --send %F\n"
        ),
        // Dolphin wants that for files from the home folder.
        runs: true,
    }
}

fn nautilus_extension(places: &Places) -> Own {
    let program = serde_json::Value::from(places.program.to_string_lossy()).to_string();
    Own {
        path: places.data.join("nautilus-python/extensions/bulkshare.py"),
        content: include_str!("nautilus.py").replace("\"PROGRAM\"", &program),
        runs: false,
    }
}

fn nautilus_script(places: &Places) -> Own {
    let program = places.program.to_string_lossy().replace('\'', r"'\''");
    Own {
        path: places.data.join("nautilus/scripts/BulkShare"),
        content: format!(
            "#!/bin/sh\n# Made by BulkShare\nprintf '%s' \"$NAUTILUS_SCRIPT_SELECTED_FILE_PATHS\" | tr '\\n' '\\0' | \
             exec '{program}' --send -\n"
        ),
        runs: true,
    }
}

fn nemo(places: &Places) -> Own {
    let program = quoted(&places.program);
    Own {
        path: places.data.join("nemo/actions/bulkshare.nemo_action"),
        content: format!(
            "[Nemo Action]\nName=BulkShare\nComment=Send with BulkShare\nExec={program} --send %F\n\
             Icon-Name=bulkshare\nSelection=notnone\nExtensions=any;\nQuote=double\n"
        ),
        runs: false,
    }
}

/// The entries for the file managers of this computer
fn wanted(places: &Places) -> Vec<Own> {
    let mut files = Vec::new();
    if installed("dolphin") {
        files.push(dolphin(places));
    }
    if installed("nautilus") {
        files.push(if takes_python() {
            nautilus_extension(places)
        } else {
            nautilus_script(places)
        });
    }
    if installed("nemo") {
        files.push(nemo(places));
    }
    files
}

fn thunar_file(places: &Places) -> PathBuf {
    places.config.join("Thunar/uca.xml")
}

/// The actions of Thunar without the one of BulkShare
fn without_action(text: &str) -> String {
    let found = text.find(THUNAR_ID).and_then(|at| {
        let start = text[..at].rfind("<action>")?;
        let end = at + text[at..].find("</action>")? + "</action>".len();
        Some((text[..start].trim_end(), &text[end..]))
    });
    match found {
        Some((before, after)) => format!("{before}{after}"),
        None => text.to_owned(),
    }
}

fn with_action(text: &str, program: &Path) -> Option<String> {
    let text = without_action(text);
    let end = text.rfind("</actions>")?;
    let shell = program.to_string_lossy().replace('\'', r"'\''").replace('%', "%%");
    let shell = shell.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let action = format!(
        "<action>\n\t<icon>bulkshare</icon>\n\t<name>BulkShare</name>\n\t<submenu></submenu>\n\t{THUNAR_ID}\n\t\
         <command>'{shell}' --send %F</command>\n\t<description>Send with BulkShare</description>\n\t\
         <range>*</range>\n\t<patterns>*</patterns>\n\t<directories/>\n\t<audio-files/>\n\t<image-files/>\n\t\
         <other-files/>\n\t<text-files/>\n\t<video-files/>\n</action>\n"
    );
    Some(format!("{}\n{action}{}", text[..end].trim_end(), &text[end..]))
}

/// Replaces a file that also holds things of other programs, in one step.
fn replace(path: &Path, content: &str) -> io::Result<()> {
    std::fs::create_dir_all(path.parent().ok_or(ErrorKind::InvalidInput)?)?;
    let new = path.with_extension("bulkshare-new");
    std::fs::write(&new, content)?;
    std::fs::rename(new, path)
}

fn set_thunar(places: &Places, on: bool) -> io::Result<()> {
    let path = thunar_file(places);
    let own = std::fs::read_to_string(&path);
    if !on {
        return match own {
            Ok(text) if text.contains(THUNAR_ID) => replace(&path, &without_action(&text)),
            _ => Ok(()),
        };
    }
    let text = match own {
        Ok(text) => text,
        // The actions that come with Thunar would be gone with an own file that does not have them.
        Err(error) if error.kind() == ErrorKind::NotFound => std::fs::read_to_string("/etc/xdg/Thunar/uca.xml")
            .unwrap_or_else(|_| "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<actions>\n</actions>\n".into()),
        Err(error) => return Err(error),
    };
    let new = with_action(&text, &places.program).ok_or(ErrorKind::InvalidData)?;
    if new == text { Ok(()) } else { replace(&path, &new) }
}

fn thunar_is_there(places: &Places) -> bool {
    let text = std::fs::read_to_string(thunar_file(places)).unwrap_or_default();
    with_action(&text, &places.program).is_some_and(|new| new == text)
}

/// Every file manager here has its entry, and it leads to this copy of BulkShare.
pub fn menu() -> bool {
    let Ok(places) = places() else { return false };
    let (files, thunar) = (wanted(&places), installed("thunar"));
    (!files.is_empty() || thunar) && files.iter().all(Own::is_there) && (!thunar || thunar_is_there(&places))
}

pub fn set_menu(on: bool) -> Result<(), String> {
    let problem = |error: io::Error| format!("This change is not possible ({error})");
    let places = places().map_err(problem)?;
    // Also what belongs to a file manager that is gone, or to the other way for GNOME Files
    for old in [dolphin, nautilus_extension, nautilus_script, nemo].map(|make| make(&places)) {
        _ = std::fs::remove_file(old.path);
    }
    // Python keeps a second version of the extension.
    let copies = std::fs::read_dir(places.data.join("nautilus-python/extensions/__pycache__"));
    for copy in copies.into_iter().flatten().flatten() {
        if copy.file_name().to_string_lossy().starts_with("bulkshare.") {
            _ = std::fs::remove_file(copy.path());
        }
    }
    let thunar = installed("thunar");
    set_thunar(&places, on && thunar).map_err(problem)?;
    if !on {
        return Ok(());
    }
    let files = wanted(&places);
    if files.is_empty() && !thunar {
        return Err("There is no file manager here that BulkShare knows: Files, Dolphin, Nemo or Thunar".into());
    }
    files.iter().try_for_each(Own::write).map_err(problem)
}

fn has_entry(places: &Places) -> bool {
    let files = [dolphin, nautilus_extension, nautilus_script, nemo].map(|make| make(places));
    let thunar = std::fs::read_to_string(thunar_file(places)).unwrap_or_default();
    files.iter().any(|file| file.path.exists()) || thunar.contains(THUNAR_ID)
}

fn start_file(places: &Places) -> Own {
    let program = quoted(&places.program);
    Own {
        path: places.config.join("autostart/bulkshare.desktop"),
        content: format!(
            "[Desktop Entry]\nType=Application\nName=BulkShare\nComment=Receive files from people nearby\n\
             Exec={program} --background\nTryExec={}\nIcon=bulkshare\nX-GNOME-Autostart-enabled=true\n",
            places.program.display()
        ),
        runs: false,
    }
}

pub fn autostart() -> bool {
    places().is_ok_and(|places| {
        let text = std::fs::read_to_string(start_file(&places).path).unwrap_or_default();
        // Tools of the desktop switch it off like this.
        let off = |line: &str| matches!(line, "Hidden=true" | "X-GNOME-Autostart-enabled=false");
        !text.is_empty() && !text.lines().any(off)
    })
}

pub fn set_autostart(on: bool) -> io::Result<()> {
    let file = start_file(&places()?);
    if on {
        return file.write();
    }
    match std::fs::remove_file(file.path) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// The entry in the list of apps. The window also gets its name and icon from it.
fn app(places: &Places) -> [Own; 2] {
    let program = quoted(&places.program);
    let entry = include_str!("../../../../packaging/linux/bulkshare.desktop");
    [
        Own {
            path: places.data.join("applications/bulkshare.desktop"),
            content: entry.replace("Exec=bulkshare\n", &format!("Exec={program}\n")),
            runs: false,
        },
        Own {
            path: places.data.join("icons/hicolor/scalable/apps/bulkshare.svg"),
            content: ICON.into(),
            runs: false,
        },
    ]
}

/// At every start: brings the entries up to date, because an AppImage can be somewhere else now.
/// What somebody has switched off stays off. `new`: BulkShare starts here for the first time.
pub fn repair(new: bool) {
    let Ok(places) = places() else { return };
    for file in app(&places) {
        if places.packaged {
            // Left from an AppImage. It would hide the entry of the package.
            _ = std::fs::remove_file(file.path);
        } else {
            _ = file.write();
        }
    }
    if new || (has_entry(&places) && !menu()) {
        _ = set_menu(true);
    }
    if new || autostart() {
        _ = set_autostart(true);
    }
}

/// Leaves nothing of BulkShare in the desktop. Settings and received files stay.
pub fn remove_all() {
    _ = set_menu(false);
    _ = set_autostart(false);
    if let Ok(places) = places() {
        app(&places)
            .iter()
            .for_each(|file| _ = std::fs::remove_file(&file.path));
        // A few empty files that WebKit makes, although the window keeps nothing
        _ = std::fs::remove_dir_all(places.data.join("io.github.noted5.bulkshare"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OTHERS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<actions>\n<action>\n\t<name>Terminal</name>\n\t\
                          <unique-id>1-2</unique-id>\n</action>\n</actions>\n";

    #[test]
    fn thunar_keeps_the_actions_of_others() {
        let program = Path::new("/opt/a'b & 100%/app");
        let with = with_action(OTHERS, program).unwrap();
        assert!(
            with.contains("<command>'/opt/a'\\''b &amp; 100%%/app' --send %F</command>"),
            "{with}"
        );
        assert!(with.contains("<name>Terminal</name>"));
        assert_eq!(with.matches("<action>").count(), 2);
        // Again, and it does not get longer.
        assert_eq!(with_action(&with, program).unwrap(), with);
        assert_eq!(without_action(&with), OTHERS);
        assert_eq!(without_action(OTHERS), OTHERS);
        assert_eq!(with_action("not a list", program), None);
    }

    #[test]
    fn odd_paths_stay_one_argument() {
        assert_eq!(quoted(Path::new("/a b/100%/$x")), r#""/a b/100%%/\\$x""#);
    }
}
