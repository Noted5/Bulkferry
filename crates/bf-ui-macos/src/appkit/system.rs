//! What macOS does for the window: dialogs, pictures, the clipboard and the menu

use super::parts::rect;
use crate::model::Pick;
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{AnyThread as _, MainThreadMarker, MainThreadOnly as _, msg_send, sel};
use objc2_app_kit::*;
use objc2_foundation::*;
use std::cell::Cell;
use std::path::{Path, PathBuf};

/// Somebody started the window itself. The agent does everything else.
pub fn start_agent() {
    if std::env::var_os(bf_ipc::OPENED).is_none()
        && let Ok(own) = std::env::current_exe()
    {
        _ = std::process::Command::new(own.with_file_name("bulkferry-agent")).spawn();
    }
}

/// Shows a dialog over the window. `then` gets nothing if somebody cancels it.
pub fn pick(window: &NSWindow, what: Pick, then: impl FnOnce(Pick, Vec<PathBuf>) + 'static) {
    let panel = NSOpenPanel::openPanel(window.mtm());
    let folders = matches!(what, Pick::Folders | Pick::Target | Pick::Own(_));
    panel.setCanChooseDirectories(folders);
    panel.setCanChooseFiles(!folders);
    panel.setCanCreateDirectories(folders);
    panel.setAllowsMultipleSelection(matches!(what, Pick::Files | Pick::Folders));
    panel.setResolvesAliases(true);
    if what == Pick::Picture {
        let kinds = ["jpg", "jpeg", "png", "heic", "heif", "tiff", "gif", "webp", "bmp"].map(NSString::from_str);
        let kinds = NSArray::from_retained_slice(&kinds);
        // The newer way needs one more library for the same list.
        // SAFETY: the method takes a list of texts.
        let () = unsafe { msg_send![&panel, setAllowedFileTypes: &*kinds] };
    }
    let shown = panel.clone();
    let then = Cell::new(Some((what, then)));
    let done = RcBlock::new(move |answer: NSModalResponse| {
        let chosen = if answer == NSModalResponseOK {
            shown.URLs().to_vec()
        } else {
            Vec::new()
        };
        let paths = chosen
            .iter()
            .filter_map(|address| Some(PathBuf::from(address.path()?.to_string())));
        if let Some((what, then)) = then.take() {
            then(what, paths.collect());
        }
    });
    panel.beginSheetModalForWindow_completionHandler(window, &done);
}

/// A square of at most 256 pixels and 64 KB, which is all that others get
pub fn save_picture(from: &Path) -> Result<(), String> {
    let problem = || "This picture cannot be used. Choose another one".to_owned();
    let to = bf_core::dirs::data_dir().ok_or_else(problem)?.join("picture.jpg");
    let path = NSString::from_str(&from.to_string_lossy());
    let picture = NSImage::initWithContentsOfFile(NSImage::alloc(), &path).ok_or_else(problem)?;
    let size = picture.size();
    let side = size.width.min(size.height);
    if side <= 0.0 {
        return Err(problem());
    }
    let middle = rect((size.width - side) / 2.0, (size.height - side) / 2.0, side, side);
    for pixels in [256, 192, 128, 96] {
        let bytes = jpeg(&picture, middle, pixels).ok_or_else(problem)?;
        if bytes.len() <= 64 << 10 {
            return std::fs::write(&to, bytes.to_vec()).map_err(|_| problem());
        }
    }
    Err(problem())
}

fn jpeg(picture: &NSImage, from: NSRect, pixels: isize) -> Option<Retained<NSData>> {
    let paper = rect(0.0, 0.0, pixels as f64, pixels as f64);
    // SAFETY: macOS makes room for the pixels, because no planes are given. The number is what the property wants.
    unsafe {
        let bitmap = NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            pixels,
            pixels,
            8,
            4,
            true,
            false,
            NSDeviceRGBColorSpace,
            0,
            0,
        )?;
        let context = NSGraphicsContext::graphicsContextWithBitmapImageRep(&bitmap)?;
        NSGraphicsContext::saveGraphicsState_class();
        NSGraphicsContext::setCurrentContext(Some(&context));
        context.setImageInterpolation(NSImageInterpolation::High);
        // Where the picture is transparent, it becomes white.
        NSColor::whiteColor().setFill();
        NSBezierPath::fillRect(paper);
        picture.drawInRect_fromRect_operation_fraction(paper, from, NSCompositingOperation::SourceOver, 1.0);
        NSGraphicsContext::restoreGraphicsState_class();
        let strength = NSNumber::new_f64(0.88);
        let options = NSDictionary::from_slices(&[NSImageCompressionFactor], &[strength.as_ref()]);
        bitmap.representationUsingType_properties(NSBitmapImageFileType::JPEG, &options)
    }
}

pub fn copy(text: &str) {
    let board = NSPasteboard::generalPasteboard();
    board.clearContents();
    // SAFETY: the name of a type, which never changes.
    board.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString });
}

pub fn copied() -> Option<String> {
    // SAFETY: as above.
    let text = NSPasteboard::generalPasteboard().stringForType(unsafe { NSPasteboardTypeString })?;
    Some(text.to_string())
}

/// Only addresses of websites and of the system settings
pub fn browse(address: &str) {
    let fine = ["https://", "http://", "x-apple.systempreferences:"];
    if fine.iter().any(|start| address.starts_with(start))
        && let Some(address) = NSURL::URLWithString(&NSString::from_str(address))
    {
        NSWorkspace::sharedWorkspace().openURL(&address);
    }
}

/// Without this menu, the usual keys for copying and closing do nothing.
pub fn menu(main: MainThreadMarker) -> Retained<NSMenu> {
    let bar = NSMenu::new(main);
    let list = |title: &str, items: &[(&str, Option<Sel>, &str)]| {
        let menu = NSMenu::initWithTitle(NSMenu::alloc(main), &NSString::from_str(title));
        for (title, action, key) in items {
            if title.is_empty() {
                menu.addItem(&NSMenuItem::separatorItem(main));
                continue;
            }
            let (title, key) = (NSString::from_str(title), NSString::from_str(key));
            // SAFETY: whoever has the keyboard answers these, or nobody does.
            unsafe { menu.addItemWithTitle_action_keyEquivalent(&title, *action, &key) };
        }
        let holder = NSMenuItem::new(main);
        holder.setSubmenu(Some(&menu));
        bar.addItem(&holder);
    };
    // The app goes on in the menu bar. "Quit Bulkferry" stands there and in the settings.
    list(
        "Bulkferry",
        &[
            ("Hide Bulkferry", Some(sel!(hide:)), "h"),
            ("", None, ""),
            ("Close Window and Stay in the Menu Bar", Some(sel!(performClose:)), "q"),
        ],
    );
    list(
        "Edit",
        &[
            ("Undo", Some(sel!(undo:)), "z"),
            ("Redo", Some(sel!(redo:)), "Z"),
            ("", None, ""),
            ("Cut", Some(sel!(cut:)), "x"),
            ("Copy", Some(sel!(copy:)), "c"),
            ("Paste", Some(sel!(paste:)), "v"),
            ("Select All", Some(sel!(selectAll:)), "a"),
        ],
    );
    list(
        "Window",
        &[
            ("Close", Some(sel!(performClose:)), "w"),
            ("Minimize", Some(sel!(performMiniaturize:)), "m"),
        ],
    );
    bar
}
