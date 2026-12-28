//! Pictures of the window. A program may always look at its own windows, so this needs no permission.

use super::*;
use std::ffi::c_void;
use std::path::Path;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGWindowListCreateImage(bounds: NSRect, list: u32, window: u32, image: u32) -> *mut c_void;
}

#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C" {
    fn CGImageDestinationCreateWithURL(
        address: *const NSURL,
        kind: *const NSString,
        count: usize,
        options: *const c_void,
    ) -> *mut c_void;
    fn CGImageDestinationAddImage(to: *mut c_void, image: *mut c_void, options: *const c_void);
    fn CGImageDestinationFinalize(to: *mut c_void) -> bool;
}

fn wait(seconds: f64) {
    let app = NSApplication::sharedApplication(MainThreadMarker::new().expect("the first thread"));
    let end = NSDate::dateWithTimeIntervalSinceNow(seconds);
    // SAFETY: a name that never changes.
    let mode = unsafe { NSDefaultRunLoopMode };
    while let Some(event) = app.nextEventMatchingMask_untilDate_inMode_dequeue(NSEventMask::Any, Some(&end), mode, true)
    {
        app.sendEvent(&event);
    }
}

pub fn take(pages: Vec<(&'static str, Model)>, themes: &[Theme], folder: &Path) {
    let main = MainThreadMarker::new().expect("the first thread");
    let app = NSApplication::sharedApplication(main);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    app.finishLaunching();
    let delegate = Delegate::new(main);
    for &theme in themes {
        for (name, model) in &pages {
            let mut model = model.clone();
            model.state.settings.theme = theme;
            open(main, &delegate, model, Place::Centre);
            wait(0.35);
            let window = APP
                .with_borrow(|app| app.as_ref().map(|app| app.window.clone()))
                .expect("it is open");
            let file = folder.join(format!(
                "{name}-{}.png",
                if theme == Theme::Dark { "dark" } else { "light" }
            ));
            save(window.windowNumber() as u32, &file);
            window.setDelegate(None);
            window.orderOut(None);
            APP.set(None);
        }
    }
}

fn save(window: u32, to: &Path) {
    let to = NSURL::fileURLWithPath(&NSString::from_str(&to.to_string_lossy()));
    // SAFETY: the empty place means the whole window. Everything lives until the last call.
    unsafe {
        // Only this window, without its shadow
        let image = CGWindowListCreateImage(rect(f64::INFINITY, f64::INFINITY, 0.0, 0.0), 1 << 3, window, 1);
        assert!(!image.is_null(), "macOS gives no picture");
        let file = CGImageDestinationCreateWithURL(&*to, &*NSString::from_str("public.png"), 1, std::ptr::null());
        CGImageDestinationAddImage(file, image, std::ptr::null());
        assert!(CGImageDestinationFinalize(file), "the picture cannot be written");
    }
}

/// Works the real window like a person: `press Send to Wendy`, `type hello`, `drop /a/file`, `shot name`, `wait 500`.
/// `film Settings` presses too, and takes 14 pictures of what moves then.
/// Every step begins when the one before it has ended.
pub fn work(mut steps: VecDeque<String>, folder: std::path::PathBuf) {
    let Some(step) = steps.pop_front() else {
        std::process::exit(0);
    };
    let (what, rest) = step.split_once(' ').unwrap_or((&step, ""));
    let window = APP.with_borrow(|app| app.as_ref().map(|app| (app.window.clone(), app.root.clone())));
    // It is not open yet.
    let Some((window, root)) = window else {
        steps.push_front(step);
        return later(0.1, move || work(steps, folder));
    };
    let mut pause = 0.5;
    match what {
        "wait" => pause = rest.parse::<f64>().expect("milliseconds") / 1000.0,
        "shot" => save(window.windowNumber() as u32, &folder.join(format!("{rest}.png"))),
        "drop" => say(Message::Dropped(vec![rest.into()])),
        "back" => say(Message::Back),
        "type" => {
            let field = window
                .firstResponder()
                .and_then(|first| first.downcast::<NSTextView>().ok());
            let field = field.expect("nothing to type in");
            // SAFETY: a text, and the place is what is selected.
            unsafe {
                field.insertText_replacementRange(&NSString::from_str(rest), NSTextInputClient::selectedRange(&*field))
            };
        }
        "press" => match find(&root, rest) {
            // SAFETY: nobody is named as the sender.
            Some(button) => unsafe { button.performClick(None) },
            None => println!("there is no {rest}"),
        },
        "film" => {
            let start = std::time::Instant::now();
            if rest == "back" {
                say(Message::Back);
            } else if let Some(button) = find(&root, rest) {
                // SAFETY: nobody is named as the sender.
                unsafe { button.performClick(None) };
            }
            print!(
                "{rest}: {} ms for the page, pictures after ",
                start.elapsed().as_millis()
            );
            for frame in 0..14 {
                let (window, file) = (window.clone(), folder.join(format!("{rest}-{frame:02}.png")));
                later(0.01 + 0.035 * f64::from(frame), move || {
                    save(window.windowNumber() as u32, &file)
                });
            }
            pause = 1.6;
        }
        "until" => {
            if find(&root, rest).is_none() {
                steps.push_front(step);
                return later(0.2, move || work(steps, folder));
            }
        }
        "say" => println!("{:?}: {:?}", window.isKeyWindow(), words(&root)),
        other => panic!("what is {other}?"),
    }
    later(pause, move || work(steps, folder));
}

/// The control with this title, or that is read out like this
fn find(view: &NSView, name: &str) -> Option<Retained<NSControl>> {
    view.subviews().to_vec().into_iter().rev().find_map(|view| {
        if let Some(control) = view.downcast_ref::<NSControl>()
            && control.downcast_ref::<NSTextField>().is_none()
        {
            let title = control
                .downcast_ref::<NSButton>()
                .map(|button| button.title().to_string());
            let spoken = control.accessibilityLabel().map(|label| label.to_string());
            let fits =
                |text: Option<String>| text.is_some_and(|text| text == name || text.starts_with(&format!("{name},")));
            if control.isEnabled() && (fits(title) || fits(spoken)) {
                return Some(objc2::Message::retain(control));
            }
        }
        find(&view, name)
    })
}

fn words(view: &NSView) -> Vec<String> {
    let mut found = Vec::new();
    for view in view.subviews() {
        if let Some(label) = view.downcast_ref::<NSTextField>() {
            found.push(label.stringValue().to_string());
        } else if let Some(button) = view.downcast_ref::<NSButton>() {
            found.push(format!("[{}]", button.title()));
        }
        found.extend(words(&view));
    }
    found.retain(|text| !text.is_empty() && text != "[]");
    found
}
