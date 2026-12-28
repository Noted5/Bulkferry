//! The window itself: AppKit from Rust, with Liquid Glass where macOS has it
#![allow(unsafe_code)]

mod draw;
mod motion;
mod parts;
#[cfg(feature = "pictures")]
pub mod pictures;
mod row;
mod system;
mod text;

use crate::model::{Effect, Message, Model, Pick};
use crate::page::Page;
use crate::screens;
use block2::RcBlock;
use bs_core::history::History;
use bs_core::settings::{Happening, Shortcut, Theme};
use bs_ipc::{Command, Place, Push, State};
use dispatch2::{DispatchQueue, DispatchTime};
use draw::PageView;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::*;
use objc2_foundation::*;
use parts::{Root, rect};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ptr::NonNull;

const WIDTH: f64 = 440.0;
const HEIGHT: f64 = 600.0;
const BACK: &str = "back";
const GEAR: &str = "gear";

struct App {
    model: Model,
    window: Retained<NSWindow>,
    root: Retained<Root>,
    toolbar: Retained<NSToolbar>,
    page: PageView,
    shown: Page,
    theme: Theme,
    /// A newer message of this kind counts, and older ones do not.
    later: u64,
    turns: u64,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static QUEUE: RefCell<VecDeque<Message>> = const { RefCell::new(VecDeque::new()) };
    static AT_WORK: Cell<bool> = const { Cell::new(false) };
    static DELEGATE: RefCell<Option<Retained<Delegate>>> = const { RefCell::new(None) };
}

/// Something has happened. A message that comes while another one is at work waits for it.
pub fn say(message: Message) {
    QUEUE.with_borrow_mut(|queue| queue.push_back(message));
    if AT_WORK.replace(true) {
        return;
    }
    while let Some(message) = QUEUE.with_borrow_mut(VecDeque::pop_front) {
        let effects = APP.with_borrow_mut(|app| app.as_mut().map(|app| app.update(message)));
        effects.unwrap_or_default().into_iter().for_each(perform);
    }
    AT_WORK.set(false);
}

/// The same from another thread
fn tell(message: Message) {
    DispatchQueue::main().exec_async(move || say(message));
}

pub fn later(seconds: f64, work: impl FnOnce() + 'static) {
    let work = Cell::new(Some(work));
    let block = RcBlock::new(move || {
        if let Some(work) = work.take() {
            work();
        }
    });
    let after = (seconds * 1e9) as i64;
    let time = DispatchTime::try_from(std::time::Duration::from_nanos(after as u64)).unwrap_or(DispatchTime::NOW);
    // SAFETY: the main queue runs it on this same thread, so nothing in it changes threads.
    unsafe {
        unsafe extern "C" {
            fn dispatch_after(when: DispatchTime, queue: &DispatchQueue, block: &block2::DynBlock<dyn Fn()>);
        }
        dispatch_after(time, DispatchQueue::main(), &block);
    }
}

/// Nothing moves for people who do not want it.
pub fn still() -> bool {
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

pub fn enter() {
    // The field may still be telling what was typed.
    later(0.0, || {
        APP.with_borrow(|app| app.as_ref().map(|app| app.page.enter()))
            .unwrap_or_default()
    });
}

pub fn resized() {
    // While something else is at work, that draws everything anyway.
    APP.with(|app| {
        if let Ok(mut app) = app.try_borrow_mut()
            && let Some(app) = &mut *app
        {
            app.draw(false);
        }
    });
}

/// Reads out what has just happened.
pub fn announce(words: &str) {
    let words = NSString::from_str(words);
    // SAFETY: names that never change, and a text as macOS wants it.
    unsafe {
        let info = NSDictionary::<NSString, AnyObject>::from_slices(
            &[NSAccessibilityAnnouncementKey],
            &[words.as_ref() as &AnyObject],
        );
        let app = NSApplication::sharedApplication(MainThreadMarker::new().expect("the window is on this thread"));
        NSAccessibilityPostNotificationWithUserInfo(
            &app,
            NSAccessibilityAnnouncementRequestedNotification,
            Some(&info),
        );
    }
}

pub fn run() {
    let Some(mut watch) = bs_core::dirs::data_dir().and_then(|dir| bs_ipc::watch(&dir).ok()) else {
        return system::start_agent();
    };
    // The first news come at once, so the window opens with the right page.
    let (mut state, mut first) = (State::default(), None);
    for push in &mut watch {
        match push {
            Push::State(new) => state = *new,
            Push::Show(show, place) => {
                first = Some((show, place));
                break;
            }
        }
    }
    let Some((show, place)) = first else { return };
    let main = MainThreadMarker::new().expect("the program begins on the first thread");
    let app = NSApplication::sharedApplication(main);
    // As long as the window is open, it is an app like every other: in the Dock and with Cmd+Tab.
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    let delegate = Delegate::new(main);
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    app.setMainMenu(Some(&system::menu(main)));
    DELEGATE.set(Some(delegate.clone()));
    open(main, &delegate, Model::new(state, show, place), place);
    std::thread::spawn(move || {
        for push in watch {
            tell(Message::Push(Box::new(push)));
        }
        // The agent has ended.
        DispatchQueue::main().exec_async(|| std::process::exit(0));
    });
    app.run();
}

fn open(main: MainThreadMarker, delegate: &Retained<Delegate>, mut model: Model, place: Place) {
    let style = NSWindowStyleMask::Titled
        | NSWindowStyleMask::Closable
        | NSWindowStyleMask::Miniaturizable
        | NSWindowStyleMask::Resizable
        | NSWindowStyleMask::FullSizeContentView;
    // SAFETY: a normal new window, which is kept until the program ends.
    let window = unsafe {
        let window = NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(main),
            rect(0.0, 0.0, WIDTH, HEIGHT),
            style,
            NSBackingStoreType::Buffered,
            true,
        );
        window.setReleasedWhenClosed(false);
        window
    };
    window.setTitle(ns_string!("BulkShare"));
    window.setTitleVisibility(NSWindowTitleVisibility::Hidden);
    window.setTitlebarAppearsTransparent(true);
    window.setMovableByWindowBackground(true);
    window.setTabbingMode(NSWindowTabbingMode::Disallowed);
    window.setCollectionBehavior(
        NSWindowCollectionBehavior::MoveToActiveSpace | NSWindowCollectionBehavior::FullScreenNone,
    );
    if let Some(zoom) = window.standardWindowButton(NSWindowButton::ZoomButton) {
        zoom.setEnabled(false);
    }
    let toolbar = NSToolbar::initWithIdentifier(NSToolbar::alloc(main), ns_string!("main"));
    toolbar.setDelegate(Some(ProtocolObject::from_ref(&**delegate)));
    toolbar.setAllowsUserCustomization(false);
    toolbar.setDisplayMode(NSToolbarDisplayMode::IconOnly);
    window.setToolbar(Some(&toolbar));
    window.setToolbarStyle(NSWindowToolbarStyle::Unified);
    let root = Root::new(main);
    window.setContentView(Some(&root));
    window.setContentMinSize(NSSize::new(WIDTH, 480.0));
    window.setContentMaxSize(NSSize::new(WIDTH, 760.0));
    window.setContentSize(NSSize::new(WIDTH, HEIGHT));
    window.setDelegate(Some(ProtocolObject::from_ref(&**delegate)));

    let shown = screens::page(&model);
    let effects = model.effects();
    let theme = model.state.settings.theme;
    paint(main, theme);
    let top = top(&window, &root);
    let page = PageView::new(main, &shown, "", root.frame().size, top);
    root.addSubview(&page.outer);
    let mut app = App {
        model,
        window,
        root,
        toolbar,
        page,
        shown: Page::default(),
        theme,
        later: 0,
        turns: 0,
    };
    app.tools(&shown);
    app.shown = shown;
    app.stand(place);
    APP.set(Some(app));
    effects.into_iter().for_each(perform);
    perform(Effect::Front(place));
    focus();
    listen_for_keys();
}

/// What the title bar covers
fn top(window: &NSWindow, root: &Root) -> f64 {
    (root.frame().size.height - window.contentLayoutRect().size.height).max(28.0)
}

fn paint(main: MainThreadMarker, theme: Theme) {
    // SAFETY: names that never change.
    let name = unsafe {
        match theme {
            Theme::System => None,
            Theme::Light => Some(NSAppearanceNameAqua),
            Theme::Dark => Some(NSAppearanceNameDarkAqua),
        }
    };
    let look = name.and_then(NSAppearance::appearanceNamed);
    NSApplication::sharedApplication(main).setAppearance(look.as_deref());
}

impl App {
    fn update(&mut self, message: Message) -> Vec<Effect> {
        let before = self.model.screen.clone();
        let old_buttons = self.shown.back;
        self.model.update(message);
        let effects = self.model.effects();
        let main = self.window.mtm();
        if self.model.state.settings.theme != self.theme {
            self.theme = self.model.state.settings.theme;
            paint(main, self.theme);
        }
        let shown = screens::page(&self.model);
        if shown.back != old_buttons || shown.gear != self.shown.gear {
            self.tools(&shown);
        }
        self.shown = shown;
        if self.model.screen == before {
            self.draw(self.model.settled && !still());
        } else {
            self.turn();
        }
        let level = if self.model.on_top {
            NSFloatingWindowLevel
        } else {
            NSNormalWindowLevel
        };
        if self.window.level() != level {
            self.window.setLevel(level);
        }
        effects
    }

    fn draw(&mut self, lively: bool) {
        let notice = self.model.notice.clone().unwrap_or_default();
        let (size, top) = (self.root.frame().size, top(&self.window, &self.root));
        self.page.update(&self.shown, &notice, size, top, lively);
    }

    /// Another page. The old one stays below it until it is covered.
    fn turn(&mut self) {
        let notice = self.model.notice.clone().unwrap_or_default();
        let (size, top) = (self.root.frame().size, top(&self.window, &self.root));
        let new = PageView::new(self.window.mtm(), &self.shown, &notice, size, top);
        self.root.addSubview(&new.outer);
        // Drawn now, so that the page and its movement reach the screen together.
        new.outer.displayIfNeeded();
        let old = std::mem::replace(&mut self.page, new);
        // What leaves takes no more clicks, and nobody reads it out.
        self.window.makeFirstResponder(Some(&self.root));
        old.outer.setAccessibilityElement(false);
        let seconds = if still() {
            0.0
        } else {
            motion::turn(self.model.arrive, &old.outer, &self.page.outer)
        };
        later(seconds, move || old.outer.removeFromSuperview());
        later(0.0, focus);
    }

    /// The buttons in the title bar: the way back, and the settings
    fn tools(&self, page: &Page) {
        for index in (0..self.toolbar.items().len()).rev() {
            self.toolbar.removeItemAtIndex(index as isize);
        }
        let mut names: Vec<Retained<NSString>> = Vec::new();
        if page.back {
            names.push(NSString::from_str(BACK));
        }
        // SAFETY: a name that never changes.
        names.push(unsafe { NSToolbarFlexibleSpaceItemIdentifier }.copy());
        if page.gear {
            names.push(NSString::from_str(GEAR));
        }
        for (index, name) in names.iter().enumerate() {
            self.toolbar.insertItemWithItemIdentifier_atIndex(name, index as isize);
        }
    }

    /// Below the icon in the menu bar, or in the middle of the screen that the person works on
    fn stand(&self, place: Place) {
        let main = self.window.mtm();
        let mouse = NSEvent::mouseLocation();
        let inside = |screen: &NSScreen| {
            let frame = screen.frame();
            (frame.origin.x..frame.origin.x + frame.size.width).contains(&mouse.x)
                && (frame.origin.y..=frame.origin.y + frame.size.height).contains(&mouse.y)
        };
        let screens = NSScreen::screens(main);
        let Some(screen) = screens
            .iter()
            .find(|screen| inside(screen))
            .or_else(|| NSScreen::mainScreen(main))
        else {
            return self.window.center();
        };
        let (free, size) = (screen.visibleFrame(), self.window.frame().size);
        let right = free.origin.x + free.size.width;
        let (x, y) = match place {
            Place::Centre => (
                free.origin.x + (free.size.width - size.width) / 2.0,
                // A little above the middle, where macOS puts windows too
                free.origin.y + (free.size.height - size.height) * 0.6,
            ),
            Place::Tray => (
                (mouse.x - size.width / 2.0).clamp(free.origin.x + 12.0, right - size.width - 12.0),
                free.origin.y + free.size.height - size.height - 8.0,
            ),
            Place::Quiet => (
                right - size.width - 12.0,
                free.origin.y + free.size.height - size.height - 8.0,
            ),
        };
        self.window.setFrameOrigin(NSPoint::new(x.round(), y.round()));
    }
}

/// Whoever wants to type can begin at once.
fn focus() {
    APP.with(|app| {
        if let Ok(app) = app.try_borrow()
            && let Some(app) = &*app
        {
            let first = app.page.first();
            app.window.makeFirstResponder(Some(match &first {
                Some(field) => field,
                None => &app.root,
            }));
        }
    });
}

/// Keys that somebody wants for copied files. Everything else goes its normal way.
fn listen_for_keys() {
    let heard = RcBlock::new(|event: NonNull<NSEvent>| -> *mut NSEvent {
        // SAFETY: macOS gives a valid event for this call.
        let pressed = unsafe { event.as_ref() };
        let recording = APP.with(|app| {
            app.try_borrow()
                .is_ok_and(|app| app.as_ref().is_some_and(|app| app.model.recording))
        });
        if !recording {
            return event.as_ptr();
        }
        if pressed.keyCode() == 53 {
            say(Message::Record(false));
            return std::ptr::null_mut();
        }
        let held = pressed.modifierFlags();
        let keys = Shortcut {
            control: held.contains(NSEventModifierFlags::Control),
            alt: held.contains(NSEventModifierFlags::Option),
            shift: held.contains(NSEventModifierFlags::Shift),
            key: Shortcut::from_mac(pressed.keyCode()).unwrap_or_default(),
        };
        if keys.is_allowed() {
            say(Message::Keys(keys));
        }
        std::ptr::null_mut()
    });
    // SAFETY: the block returns the same event or none. It is never removed.
    let monitor = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &heard) };
    std::mem::forget(monitor);
}

fn ask(command: Command) -> Result<Option<String>, String> {
    let dir = bs_core::dirs::data_dir().ok_or("macOS does not say where settings belong")?;
    let reply = bs_ipc::send(&dir, command).map_err(|problem| problem.to_string())?;
    Ok(reply.id)
}

/// Asks the agent in the right order, and never lets the window wait.
fn in_order(work: impl FnOnce() + Send + 'static) {
    use std::sync::{OnceLock, mpsc};
    type Work = Box<dyn FnOnce() + Send>;
    static LINE: OnceLock<mpsc::Sender<Work>> = OnceLock::new();
    let line = LINE.get_or_init(|| {
        let (line, works) = mpsc::channel::<Work>();
        std::thread::spawn(move || works.into_iter().for_each(|work| work()));
        line
    });
    _ = line.send(Box::new(work));
}

fn perform(effect: Effect) {
    match effect {
        Effect::Ask(command, after, from) => {
            // These can take long, and nothing has to wait for them.
            let slow = matches!(
                command,
                Command::Text { .. }
                    | Command::Find(_)
                    | Command::Connect { .. }
                    | Command::Change { .. }
                    | Command::OpenInbox { .. }
                    | Command::CloseInbox { .. }
                    | Command::Disconnect(_)
            );
            let work = move || tell(Message::Answer(after, from, ask(command)));
            if slow {
                std::thread::spawn(work);
            } else {
                in_order(work);
            }
        }
        Effect::Volume(settings) => in_order(|| {
            // One after the other, or the sound could still have the old volume.
            _ = ask(Command::Save(settings));
            _ = ask(Command::Play(Happening::Received));
        }),
        Effect::Past => in_order(|| {
            let history = bs_core::dirs::data_dir().map(|dir| History::new(dir.join("history.json")));
            let mut entries = history.and_then(|history| history.entries().ok()).unwrap_or_default();
            entries.reverse();
            tell(Message::Past(entries));
        }),
        Effect::Measure(path) => {
            std::thread::spawn(move || {
                let found = bs_core::sources::collect(std::slice::from_ref(&path));
                let files = found.files.iter().filter(|file| !file.dir).count();
                tell(Message::Measured(path, found.total(), files));
            });
        }
        Effect::Pick(what) => pick(what),
        Effect::Picture(path) => say(Message::Picture(system::save_picture(&path))),
        Effect::NoPicture => {
            if let Some(dir) = bs_core::dirs::data_dir() {
                _ = std::fs::remove_file(dir.join("picture.jpg"));
            }
            say(Message::Picture(Ok(())));
        }
        Effect::Copy(text) => system::copy(&text),
        Effect::Paste => {
            if let Some(text) = system::copied() {
                say(Message::Pasted(text));
            }
        }
        Effect::Browse(address) => system::browse(&address),
        Effect::Later(message, milliseconds) => {
            let count = with_app(|app| {
                app.later += 1;
                app.later
            });
            later(milliseconds as f64 / 1000.0, move || {
                if with_app(|app| app.later) == count {
                    say(message);
                }
            });
        }
        Effect::Turn => {
            let count = with_app(|app| {
                app.turns += 1;
                app.turns
            });
            later(0.45, move || {
                if with_app(|app| app.turns) == count {
                    say(Message::Settled);
                }
            });
        }
        Effect::Front(place) => with_app(|app| {
            if app.window.isMiniaturized() {
                app.window.deminiaturize(None);
            }
            if place == Place::Quiet {
                app.window.orderFrontRegardless();
                return;
            }
            app.window.makeKeyAndOrderFront(None);
            // The newer way only asks, and macOS refuses a program that has just started.
            #[allow(deprecated)]
            NSApplication::sharedApplication(app.window.mtm()).activateIgnoringOtherApps(true);
        }),
    }
}

fn with_app<T: Default>(work: impl FnOnce(&mut App) -> T) -> T {
    APP.with_borrow_mut(|app| app.as_mut().map(work)).unwrap_or_default()
}

fn pick(what: Pick) {
    // Not while the model is at work: the dialog has a life of its own.
    later(0.0, move || {
        let window = APP.with_borrow(|app| app.as_ref().map(|app| app.window.clone()));
        if let Some(window) = window {
            system::pick(&window, what, |what, paths| say(Message::Picked(what, paths)));
        }
    });
}

define_class!(
    // SAFETY: NSObject has no rules for classes below it, and this one has nothing to release.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "BulkShareWindow"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl NSApplicationDelegate for Delegate {
        #[unsafe(method(applicationShouldTerminateAfterLastWindowClosed:))]
        fn ends_with_window(&self, _: &NSApplication) -> bool {
            true
        }

        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn reopen(&self, _: &NSApplication, _: bool) -> bool {
            perform(Effect::Front(Place::Centre));
            false
        }

        #[unsafe(method(applicationSupportsSecureRestorableState:))]
        fn secure(&self, _: &NSApplication) -> bool {
            true
        }
    }

    unsafe impl NSWindowDelegate for Delegate {
        /// Whether somebody can see what is on this page
        #[unsafe(method(windowDidChangeOcclusionState:))]
        fn seen(&self, _: &NSNotification) {
            let seen = with_quiet_app(|app| {
                let seen = app.window.occlusionState().contains(NSWindowOcclusionState::Visible);
                (seen != app.model.seen).then_some(seen)
            });
            if let Some(seen) = seen.flatten() {
                say(Message::Seen(seen));
            }
        }

        #[unsafe(method(windowWillClose:))]
        fn closes(&self, _: &NSNotification) {
            // The agent notices the end of the connection and does the rest.
            std::process::exit(0);
        }
    }

    unsafe impl NSToolbarDelegate for Delegate {
        #[unsafe(method_id(toolbar:itemForItemIdentifier:willBeInsertedIntoToolbar:))]
        fn item(&self, _: &NSToolbar, name: &NSToolbarItemIdentifier, _: bool) -> Option<Retained<NSToolbarItem>> {
            self.tool(name)
        }

        #[unsafe(method_id(toolbarAllowedItemIdentifiers:))]
        fn allowed(&self, _: &NSToolbar) -> Retained<NSArray<NSToolbarItemIdentifier>> {
            // SAFETY: a name that never changes.
            let space = unsafe { NSToolbarFlexibleSpaceItemIdentifier };
            NSArray::from_slice(&[ns_string!("back"), space, ns_string!("gear")])
        }

        #[unsafe(method_id(toolbarDefaultItemIdentifiers:))]
        fn default(&self, _: &NSToolbar) -> Retained<NSArray<NSToolbarItemIdentifier>> {
            NSArray::new()
        }
    }

    impl Delegate {
        #[unsafe(method(back:))]
        fn back(&self, _: Option<&AnyObject>) {
            say(Message::Back);
        }

        #[unsafe(method(gear:))]
        fn gear(&self, _: Option<&AnyObject>) {
            say(Message::Go(crate::model::Screen::Settings));
        }
    }
);

/// For calls that can come while the model is at work
fn with_quiet_app<T>(work: impl FnOnce(&App) -> T) -> Option<T> {
    APP.with(|app| app.try_borrow().ok().and_then(|app| app.as_ref().map(work)))
}

impl Delegate {
    fn new(main: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(main).set_ivars(());
        // SAFETY: a normal new object.
        unsafe { msg_send![super(this), init] }
    }

    fn tool(&self, name: &NSToolbarItemIdentifier) -> Option<Retained<NSToolbarItem>> {
        let (symbol, words, action) = match name.to_string().as_str() {
            BACK => ("chevron.left", "Back", sel!(back:)),
            GEAR => ("gearshape", "Settings", sel!(gear:)),
            _ => return None,
        };
        let item = NSToolbarItem::initWithItemIdentifier(NSToolbarItem::alloc(self.mtm()), name);
        let words = NSString::from_str(words);
        let symbol = NSString::from_str(symbol);
        item.setImage(NSImage::imageWithSystemSymbolName_accessibilityDescription(&symbol, Some(&words)).as_deref());
        item.setLabel(&words);
        item.setToolTip(Some(&words));
        item.setBordered(true);
        item.setNavigational(name.to_string() == BACK);
        // SAFETY: this class has both methods, and lives as long as the program.
        unsafe {
            item.setTarget(Some(self));
            item.setAction(Some(action));
        }
        Some(item)
    }
}
