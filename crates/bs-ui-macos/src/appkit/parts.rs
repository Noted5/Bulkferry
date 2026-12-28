//! The few views that AppKit does not have, and the way from a click to a message

use super::say;
use crate::model::Message;
use crate::page::{Chooses, Typed};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{
    AnyThread as _, DefinedClass as _, MainThreadMarker, MainThreadOnly, Message as _, define_class, msg_send, sel,
};
use objc2_app_kit::*;
use objc2_foundation::*;
use qrcodegen::{QrCode, QrCodeEcc};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;

pub fn rect(x: f64, y: f64, width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
}

/// What a control means
#[derive(Debug, Clone)]
pub enum Does {
    Say(Message),
    Choose(Chooses),
    Typed(Typed),
    Volume,
}

define_class!(
    // SAFETY: NSObject has no rules for classes below it, and Rust releases what is inside.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "BulkShareHandler"]
    #[ivars = RefCell<Does>]
    #[derive(Debug)]
    pub struct Handler;

    unsafe impl NSObjectProtocol for Handler {}

    impl Handler {
        #[unsafe(method(fire:))]
        fn fire(&self, sender: &NSControl) {
            let does = self.ivars().borrow().clone();
            match does {
                Does::Say(message) => say(message),
                Does::Choose(what) => {
                    // SAFETY: only the segmented control has this meaning.
                    let chosen: isize = unsafe { msg_send![sender, selectedSegment] };
                    say(Message::Choose(what, chosen.max(0) as usize));
                }
                Does::Volume => say(Message::Volume(sender.doubleValue().round() as u8)),
                Does::Typed(_) => {}
            }
        }
    }

    unsafe impl NSControlTextEditingDelegate for Handler {
        #[unsafe(method(controlTextDidChange:))]
        fn typed(&self, news: &NSNotification) {
            let Some(field) = news.object().and_then(|field| field.downcast::<NSTextField>().ok()) else {
                return;
            };
            if let Does::Typed(typed) = *self.ivars().borrow() {
                say(Message::Typed(typed, field.stringValue().to_string()));
            }
        }

        /// The return key does what the main button of the page does.
        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn command(&self, _: &NSControl, _: &NSTextView, command: Sel) -> bool {
            let enter = command == sel!(insertNewline:);
            if enter {
                super::enter();
            }
            enter
        }
    }

    unsafe impl NSTextFieldDelegate for Handler {}

    unsafe impl NSTextDelegate for Handler {
        #[unsafe(method(textDidChange:))]
        fn text_changed(&self, news: &NSNotification) {
            if let Some(area) = news.object().and_then(|area| area.downcast::<NSTextView>().ok()) {
                say(Message::Typed(Typed::Field, area.string().to_string()));
            }
        }
    }

    unsafe impl NSTextViewDelegate for Handler {}
);

impl Handler {
    pub fn new(main: MainThreadMarker, does: Does) -> Retained<Self> {
        let this = Self::alloc(main).set_ivars(RefCell::new(does));
        // SAFETY: a normal new object.
        unsafe { msg_send![super(this), init] }
    }

    pub fn set(&self, does: Does) {
        self.ivars().replace(does);
    }

    /// The control calls it. Whoever keeps the control has to keep this too.
    pub fn hears(&self, control: &NSControl) {
        // SAFETY: this class has the method, and its target is weak.
        unsafe {
            control.setTarget(Some(self));
            control.setAction(Some(sel!(fire:)));
        }
    }
}

define_class!(
    /// Counts from the top, like everything else in the world
    // SAFETY: NSView asks nothing special of classes below it.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "BulkShareSheet"]
    #[derive(Debug)]
    pub struct Sheet;

    impl Sheet {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

impl Sheet {
    pub fn new(main: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(main).set_ivars(());
        // SAFETY: a normal new view.
        unsafe { msg_send![super(this), initWithFrame: rect(0.0, 0.0, 10.0, 10.0)] }
    }
}

define_class!(
    /// Everything in the window. Files can be dropped anywhere on it.
    // SAFETY: NSView asks nothing special of classes below it.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "BulkShareRoot"]
    #[derive(Debug)]
    pub struct Root;

    unsafe impl NSObjectProtocol for Root {}

    impl Root {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstResponder))]
        fn accepts(&self) -> bool {
            true
        }

        /// Escape, from wherever the keyboard is
        #[unsafe(method(cancelOperation:))]
        fn cancel(&self, _: Option<&AnyObject>) {
            say(Message::Back);
        }

        #[unsafe(method(keyDown:))]
        fn key(&self, event: &NSEvent) {
            if event.keyCode() == 53 {
                say(Message::Back);
            } else {
                // SAFETY: the same event goes on to the class above.
                unsafe { msg_send![super(self), keyDown: event] }
            }
        }

        #[unsafe(method(setFrameSize:))]
        fn resized(&self, size: NSSize) {
            // SAFETY: as above.
            unsafe { msg_send![super(self), setFrameSize: size] }
            super::resized();
        }
    }

    unsafe impl NSDraggingDestination for Root {
        #[unsafe(method(draggingEntered:))]
        fn entered(&self, _: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            say(Message::Hover(true));
            NSDragOperation::Copy
        }

        #[unsafe(method(draggingExited:))]
        fn exited(&self, _: Option<&ProtocolObject<dyn NSDraggingInfo>>) {
            say(Message::Hover(false));
        }

        #[unsafe(method(performDragOperation:))]
        fn perform(&self, drag: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            say(Message::Dropped(files(&drag.draggingPasteboard())));
            true
        }
    }
);

impl Root {
    pub fn new(main: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(main).set_ivars(());
        // SAFETY: a normal new view.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: rect(0.0, 0.0, 440.0, 600.0)] };
        // SAFETY: the name of a type, which never changes.
        this.registerForDraggedTypes(&NSArray::from_slice(&[unsafe { NSPasteboardTypeFileURL }]));
        this
    }
}

/// The files on a pasteboard, as the Finder puts them there
fn files(board: &NSPasteboard) -> Vec<PathBuf> {
    let items = board.pasteboardItems().map(|items| items.to_vec()).unwrap_or_default();
    // SAFETY: the name of a type, which never changes.
    let kind = unsafe { NSPasteboardTypeFileURL };
    let paths = items.iter().filter_map(|item| {
        let address = NSURL::URLWithString(&*item.stringForType(kind)?)?;
        // The Finder may only give a number for the file.
        Some(PathBuf::from(address.filePathURL()?.path()?.to_string()))
    });
    paths.collect()
}

#[derive(Debug, Default)]
pub struct Over {
    hover: Cell<bool>,
    radius: Cell<f64>,
}

define_class!(
    /// Lies over a row and makes all of it one button
    // SAFETY: NSButton asks nothing special of classes below it.
    #[unsafe(super(NSButton))]
    #[thread_kind = MainThreadOnly]
    #[name = "BulkShareRowButton"]
    #[ivars = Over]
    #[derive(Debug)]
    pub struct RowButton;

    impl RowButton {
        #[unsafe(method(drawRect:))]
        fn draw(&self, _: NSRect) {
            let strength = match (self.isHighlighted(), self.ivars().hover.get()) {
                (true, _) => 0.10,
                (false, true) => 0.05,
                (false, false) => return,
            };
            NSColor::labelColor().colorWithAlphaComponent(strength).setFill();
            let radius = self.ivars().radius.get();
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(self.bounds(), radius, radius).fill();
        }

        #[unsafe(method(updateTrackingAreas))]
        fn track(&self) {
            // SAFETY: the class above does its part first.
            unsafe { msg_send![super(self), updateTrackingAreas] }
            for area in self.trackingAreas() {
                self.removeTrackingArea(&area);
            }
            let options = NSTrackingAreaOptions::MouseEnteredAndExited
                | NSTrackingAreaOptions::ActiveInKeyWindow
                | NSTrackingAreaOptions::InVisibleRect;
            // SAFETY: the area only calls this view, which removes it before it ends.
            let area = unsafe {
                NSTrackingArea::initWithRect_options_owner_userInfo(
                    NSTrackingArea::alloc(),
                    self.bounds(),
                    options,
                    Some(self),
                    None,
                )
            };
            self.addTrackingArea(&area);
        }

        #[unsafe(method(mouseEntered:))]
        fn entered(&self, _: &NSEvent) {
            self.ivars().hover.set(true);
            NSView::setNeedsDisplay(self, true);
        }

        #[unsafe(method(mouseExited:))]
        fn exited(&self, _: &NSEvent) {
            self.ivars().hover.set(false);
            NSView::setNeedsDisplay(self, true);
        }

        #[unsafe(method(drawFocusRingMask))]
        fn focus(&self) {
            let radius = self.ivars().radius.get();
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(self.bounds(), radius, radius).fill();
        }

        #[unsafe(method(focusRingMaskBounds))]
        fn focus_bounds(&self) -> NSRect {
            self.bounds()
        }
    }
);

impl RowButton {
    pub fn new(main: MainThreadMarker, radius: f64) -> Retained<Self> {
        let over = Over::default();
        over.radius.set(radius);
        let this = Self::alloc(main).set_ivars(over);
        // SAFETY: a normal new view.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: rect(0.0, 0.0, 10.0, 10.0)] };
        this.setTitle(&NSString::new());
        this.setBordered(false);
        this
    }
}

define_class!(
    /// The place for files, with a dashed edge
    // SAFETY: NSView asks nothing special of classes below it.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "BulkShareDrop"]
    #[ivars = Cell<bool>]
    #[derive(Debug)]
    pub struct Drop;

    impl Drop {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw(&self, _: NSRect) {
            let over = self.ivars().get();
            let bounds = self.bounds();
            let place = rect(1.0, 1.0, bounds.size.width - 2.0, bounds.size.height - 2.0);
            let path = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(place, 20.0, 20.0);
            let accent = NSColor::controlAccentColor();
            if over {
                accent.colorWithAlphaComponent(0.12).setFill();
                path.fill();
                accent.setStroke();
            } else {
                NSColor::tertiaryLabelColor().setStroke();
            }
            path.setLineWidth(1.5);
            let dashes = [6.0, 5.0];
            // SAFETY: the pattern lives until the call returns, and its length is right.
            unsafe { path.setLineDash_count_phase(dashes.as_ptr(), 2, 0.0) };
            path.stroke();
        }
    }
);

impl Drop {
    pub fn new(main: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(main).set_ivars(Cell::new(false));
        // SAFETY: a normal new view.
        unsafe { msg_send![super(this), initWithFrame: rect(0.0, 0.0, 10.0, 10.0)] }
    }
    pub fn set(&self, over: bool) {
        self.ivars().set(over);
        self.setNeedsDisplay(true);
    }
}

define_class!(
    // SAFETY: NSView asks nothing special of classes below it.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "BulkShareQr"]
    #[ivars = RefCell<Option<QrCode>>]
    pub struct Qr;

    impl Qr {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        /// Always dark on white, because not every phone reads the opposite.
        #[unsafe(method(drawRect:))]
        fn draw(&self, _: NSRect) {
            let bounds = self.bounds();
            NSColor::whiteColor().setFill();
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(bounds, 18.0, 18.0).fill();
            let code = self.ivars().borrow();
            let Some(code) = &*code else { return };
            // Four empty places around it are part of the standard. The white corners help.
            let count = code.size() + 6;
            let side = bounds.size.width / f64::from(count);
            NSColor::blackColor().setFill();
            let path = NSBezierPath::bezierPath();
            for y in 0..code.size() {
                for x in 0..code.size() {
                    if code.get_module(x, y) {
                        let at = |place: i32| f64::from(place + 3) * side;
                        path.appendBezierPathWithRect(rect(at(x), at(y), side, side));
                    }
                }
            }
            path.fill();
        }
    }
);

impl Qr {
    pub fn new(main: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(main).set_ivars(RefCell::new(None));
        // SAFETY: a normal new view.
        unsafe { msg_send![super(this), initWithFrame: rect(0.0, 0.0, 10.0, 10.0)] }
    }
    pub fn set(&self, text: &str) {
        self.ivars().replace(QrCode::encode_text(text, QrCodeEcc::Medium).ok());
        self.setNeedsDisplay(true);
    }
}

/// The same object, as the plain view that it is
pub fn view<T: AsRef<NSView>>(part: &T) -> Retained<NSView> {
    part.as_ref().retain()
}
