//! The icon in the menu bar with its menu, and everything that macOS tells the app.

use super::{files, send};
use crate::view::{View, logo};
use bf_ipc::{Command, Place, Show, Update};
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, NSObject, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{AnyThread as _, DefinedClass as _, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::*;
use objc2_foundation::*;
use std::cell::{Cell, RefCell};

/// Points in the menu bar
const SIDE: f64 = 17.0;

pub struct Inside {
    item: Retained<NSStatusItem>,
    view: RefCell<View>,
    /// Somebody did not ask for the window with this start.
    quiet: bool,
    /// The agent has stopped everything.
    ended: Cell<bool>,
}

define_class!(
    // SAFETY: NSObject has no rules for classes below it, and Rust releases what is inside.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "BulkferryDelegate"]
    #[ivars = Inside]
    pub struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl NSApplicationDelegate for Delegate {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn launched(&self, _: &NSNotification) {
            if !self.ivars().quiet && !started_by_system() {
                send(Command::Open(Show::Home, Place::Centre));
            }
        }

        /// Opened again, from the Finder or with Spotlight
        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn reopen(&self, _: &NSApplication, _: bool) -> bool {
            send(Command::Open(Show::Home, Place::Centre));
            false
        }

        /// The person logs out, or shuts the computer down. Transfers end properly, so they can go on later.
        #[unsafe(method(applicationShouldTerminate:))]
        fn should_terminate(&self, _: &NSApplication) -> NSApplicationTerminateReply {
            if self.ivars().ended.get() {
                return NSApplicationTerminateReply::TerminateNow;
            }
            send(Command::Quit);
            NSApplicationTerminateReply::TerminateLater
        }
    }

    unsafe impl NSMenuDelegate for Delegate {
        /// Built when somebody opens it, so it is always right.
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, menu: &NSMenu) {
            self.fill(menu);
        }
    }

    impl Delegate {
        /// The entry "Bulkferry" in the Finder. `Info.plist` has its name.
        #[unsafe(method(sendFiles:userData:error:))]
        fn send_files(&self, board: &NSPasteboard, _: Option<&NSString>, _: *mut *mut NSString) {
            let files = files(board);
            if !files.is_empty() {
                send(Command::Open(Show::Send(files), Place::Centre));
            }
        }

        #[unsafe(method(online:))]
        fn online(&self, _: Option<&AnyObject>) {
            let on = !self.ivars().view.borrow().wants_online;
            send(Command::Online(on));
        }

        #[unsafe(method(home:))]
        fn home(&self, _: Option<&AnyObject>) {
            open(Show::Home);
        }

        #[unsafe(method(transfers:))]
        fn transfers(&self, _: Option<&AnyObject>) {
            let one = match self.ivars().view.borrow().running.as_slice() {
                [one] => Some(one.clone()),
                _ => None,
            };
            open(Show::Transfer(one));
        }

        #[unsafe(method(settings:))]
        fn settings(&self, _: Option<&AnyObject>) {
            open(Show::Settings);
        }

        #[unsafe(method(update:))]
        fn update(&self, _: Option<&AnyObject>) {
            if !matches!(self.ivars().view.borrow().update, Update::Found(_)) {
                send(Command::LookForUpdate);
            }
            open(Show::Update);
        }

        #[unsafe(method(quit:))]
        fn quit(&self, _: Option<&AnyObject>) {
            send(Command::Quit);
        }
    }
);

fn open(show: Show) {
    send(Command::Open(show, Place::Tray));
}

/// At login, or because somebody used the entry in the Finder. Then nobody asked for the first screen.
fn started_by_system() -> bool {
    const REASON: u32 = u32::from_be_bytes(*b"prdt");
    let event = NSAppleEventManager::sharedAppleEventManager().currentAppleEvent();
    // SAFETY: the method takes one number and may return nothing.
    let reason: Option<Retained<NSAppleEventDescriptor>> =
        event.and_then(|event| unsafe { msg_send![&event, paramDescriptorForKeyword: REASON] });
    reason.is_some_and(|reason| [*b"lgit", *b"svit"].contains(&reason.enumCodeValue().to_be_bytes()))
}

impl Delegate {
    pub fn new(main: MainThreadMarker, quiet: bool) -> Retained<Self> {
        let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSSquareStatusItemLength);
        let this = Self::alloc(main).set_ivars(Inside {
            item,
            view: RefCell::default(),
            quiet,
            ended: Cell::new(false),
        });
        // SAFETY: a normal new object.
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        let menu = NSMenu::new(main);
        menu.setAutoenablesItems(false);
        menu.setDelegate(Some(ProtocolObject::from_ref(&*this)));
        this.ivars().item.setMenu(Some(&menu));
        this.draw(main);
        this
    }

    pub fn show(&self, view: View, main: MainThreadMarker) {
        if *self.ivars().view.borrow() != view {
            self.ivars().view.replace(view);
            self.draw(main);
        }
    }

    pub fn end(&self, main: MainThreadMarker) {
        let app = NSApplication::sharedApplication(main);
        self.ivars().ended.set(true);
        // One of them does nothing: either macOS waits for the answer, or nobody has asked yet.
        app.replyToApplicationShouldTerminate(true);
        app.terminate(None);
    }

    fn draw(&self, main: MainThreadMarker) {
        let view = self.ivars().view.borrow();
        let Some(button) = self.ivars().item.button(main) else {
            return;
        };
        let words = NSString::from_str(&view.words());
        button.setToolTip(Some(&words));
        button.setAccessibilityLabel(Some(&words));
        button.setImage(Some(&icon(&view)));
    }

    fn fill(&self, menu: &NSMenu) {
        let main = self.mtm();
        let view = self.ivars().view.borrow();
        menu.removeAllItems();
        let item = |title: &str, action: Option<Sel>| {
            // SAFETY: this class has a method for every action below.
            let item = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(main),
                    &NSString::from_str(title),
                    action,
                    &NSString::new(),
                )
            };
            // SAFETY: the delegate lives as long as the program.
            unsafe { item.setTarget(Some(self)) };
            item.setEnabled(action.is_some());
            item
        };
        let online = item("Online", Some(sel!(online:)));
        online.setState(if view.wants_online {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        menu.addItem(&online);
        menu.addItem(&NSMenuItem::separatorItem(main));
        let running = !view.running.is_empty();
        menu.addItem(&item("Send files...", Some(sel!(home:))));
        menu.addItem(&item("Active transfers", running.then_some(sel!(transfers:))));
        menu.addItem(&item("Settings", Some(sel!(settings:))));
        if view.update != Update::None {
            let title = match &view.update {
                Update::Found(version) => format!("Update to {version}"),
                _ => "Check for updates".into(),
            };
            menu.addItem(&item(&title, Some(sel!(update:))));
        }
        menu.addItem(&NSMenuItem::separatorItem(main));
        if running {
            let sure = NSMenu::new(main);
            sure.setAutoenablesItems(false);
            sure.addItem(&item("Files are still on their way", None));
            sure.addItem(&item("Quit anyway", Some(sel!(quit:))));
            let quit = item("Quit Bulkferry", None);
            quit.setEnabled(true);
            quit.setSubmenu(Some(&sure));
            menu.addItem(&quit);
        } else {
            menu.addItem(&item("Quit Bulkferry", Some(sel!(quit:))));
        }
    }
}

/// Drawn again whenever the menu bar becomes lighter or darker.
fn icon(view: &View) -> Retained<NSImage> {
    let plain = view.running.is_empty() && view.waiting == 0 && view.problem.is_none();
    let view = view.clone();
    let draw = RcBlock::new(move |place: NSRect| {
        // SAFETY: names that never change.
        let (light, dark) = unsafe { (NSAppearanceNameAqua, NSAppearanceNameDarkAqua) };
        let names = NSArray::from_slice(&[light, dark]);
        let look = NSAppearance::currentDrawingAppearance().bestMatchFromAppearancesWithNames(&names);
        // macOS colours a plain icon itself, and only looks at its shape.
        let light = plain || look.is_none_or(|look| *look == *light);
        Bool::new(picture(&view, light).is_some_and(|picture| picture.drawInRect(place)))
    });
    let image = NSImage::imageWithSize_flipped_drawingHandler(NSSize::new(SIDE, SIDE), false, &draw);
    image.setTemplate(plain);
    image
}

fn picture(view: &View, light: bool) -> Option<Retained<NSBitmapImageRep>> {
    let side = (SIDE * 2.0) as u32;
    let pixels = logo::draw(side, &view.mark(light));
    let count = side as isize;
    // SAFETY: macOS makes room for exactly this many bytes, because no planes are given.
    unsafe {
        let picture = NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bitmapFormat_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            count,
            count,
            8,
            4,
            true,
            false,
            NSDeviceRGBColorSpace,
            NSBitmapFormat::AlphaNonpremultiplied,
            count * 4,
            32,
        )?;
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), picture.bitmapData(), pixels.len());
        Some(picture)
    }
}
