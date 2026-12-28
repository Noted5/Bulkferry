//! Notifications with buttons.

use super::{in_bundle, send};
use crate::{Buttons, Note, buttons};
use block2::{DynBlock, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, define_class, msg_send};
use objc2_foundation::{NSArray, NSError, NSSet, NSString};
use objc2_user_notifications::*;
use std::sync::OnceLock;

const KINDS: [Buttons; 7] = [
    Buttons::None,
    Buttons::Offer,
    Buttons::OpenFolder,
    Buttons::Retry,
    Buttons::CopyLink,
    Buttons::Update,
    Buttons::Links,
];

define_class!(
    // SAFETY: NSObject has no rules for classes below it, and this one has nothing to release.
    #[unsafe(super(NSObject))]
    #[name = "BulkShareNotes"]
    struct Notes;

    unsafe impl NSObjectProtocol for Notes {}

    unsafe impl UNUserNotificationCenterDelegate for Notes {
        /// Also while the window is in front. The agent only announces what is not on screen.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(
            &self,
            _: &UNUserNotificationCenter,
            _: &UNNotification,
            done: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            done.call((UNNotificationPresentationOptions::Banner | UNNotificationPresentationOptions::List,));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn pressed(&self, _: &UNUserNotificationCenter, response: &UNNotificationResponse, done: &DynBlock<dyn Fn()>) {
            let request = response.notification().request();
            let (id, kind) = (
                request.identifier().to_string(),
                request.content().categoryIdentifier().to_string(),
            );
            let action = response.actionIdentifier();
            // SAFETY: names that never change.
            let (click, away) = unsafe {
                (
                    UNNotificationDefaultActionIdentifier,
                    UNNotificationDismissActionIdentifier,
                )
            };
            if *action == *click {
                let kind = KINDS.into_iter().find(|known| name(*known) == kind);
                let note = note(id.clone(), kind.unwrap_or(Buttons::None));
                send(buttons::command(buttons::press(&note), id));
            } else if *action != *away {
                send(buttons::command(&action.to_string(), id));
            }
            done.call(());
        }
    }
);

struct Shared(Retained<Notes>);
// SAFETY: it has no contents, so every thread may use it.
unsafe impl Send for Shared {}
// SAFETY: as above.
unsafe impl Sync for Shared {}
static NOTES: OnceLock<Shared> = OnceLock::new();

fn name(kind: Buttons) -> String {
    format!("{kind:?}")
}

fn note(id: String, buttons: Buttons) -> Note {
    Note {
        id,
        title: String::new(),
        body: String::new(),
        buttons,
    }
}

fn centre() -> Option<Retained<UNUserNotificationCenter>> {
    // Outside of an app, macOS ends the program for this question.
    in_bundle().then(UNUserNotificationCenter::currentNotificationCenter)
}

/// Tells macOS about the buttons, and asks the person once.
pub fn prepare() {
    let Some(centre) = centre() else { return };
    // SAFETY: a normal new object.
    let notes = NOTES.get_or_init(|| Shared(unsafe { msg_send![Notes::alloc(), init] }));
    centre.setDelegate(Some(ProtocolObject::from_ref(&*notes.0)));
    let kinds = KINDS.map(|kind| {
        let actions: Vec<_> = buttons::of(&note(String::new(), kind))
            .iter()
            .map(|(label, argument)| {
                UNNotificationAction::actionWithIdentifier_title_options(
                    &NSString::from_str(argument),
                    &NSString::from_str(label),
                    UNNotificationActionOptions::empty(),
                )
            })
            .collect();
        UNNotificationCategory::categoryWithIdentifier_actions_intentIdentifiers_options(
            &NSString::from_str(&name(kind)),
            &NSArray::from_retained_slice(&actions),
            &NSArray::new(),
            UNNotificationCategoryOptions::empty(),
        )
    });
    centre.setNotificationCategories(&NSSet::from_retained_slice(&kinds));
    let answered = RcBlock::new(|_: Bool, _: *mut NSError| {});
    centre.requestAuthorizationWithOptions_completionHandler(UNAuthorizationOptions::Alert, &answered);
}

pub fn show(note: &Note) {
    let Some(centre) = centre() else { return };
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(&plain(&note.title)));
    content.setBody(&NSString::from_str(&plain(&note.body)));
    content.setCategoryIdentifier(&NSString::from_str(&name(note.buttons)));
    // The same name replaces the older one.
    let id = NSString::from_str(&note.id);
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(&id, &content, None);
    // Without the permission nothing is shown, which is what the person wanted.
    centre.addNotificationRequest_withCompletionHandler(&request, None);
}

pub fn remove(id: &str) {
    if let Some(centre) = centre() {
        let ids = NSArray::from_retained_slice(&[NSString::from_str(id)]);
        centre.removeDeliveredNotificationsWithIdentifiers(&ids);
    }
}

/// Nobody would hear a click on them any more.
pub fn remove_all() {
    if let Some(centre) = centre() {
        centre.removeAllDeliveredNotifications();
    }
}

/// Names and texts come from other devices. No line breaks and nothing else that is not text.
fn plain(text: &str) -> String {
    let letters = text
        .chars()
        .map(|letter| if letter.is_whitespace() { ' ' } else { letter });
    letters.filter(|letter| !letter.is_control()).collect()
}
