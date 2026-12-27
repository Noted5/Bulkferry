//! Notifications with buttons. They work while the agent runs, and it removes them when it starts again.

use super::registry::APP_ID;
use crate::agent::Handle;
use crate::{Buttons, Note};
use bs_ipc::{Command, Place, Show};
use std::sync::{Arc, OnceLock};
use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::TypedEventHandler;
use windows::UI::Notifications::{ToastActivatedEventArgs, ToastNotification, ToastNotificationManager};
use windows::core::{HSTRING, IInspectable, Interface as _, Result};

const GROUP: &str = "bulkshare";

pub struct Notes {
    agent: Arc<OnceLock<Handle>>,
}

impl Notes {
    pub fn new(agent: Arc<OnceLock<Handle>>) -> Self {
        // Nobody would hear a click on an old one.
        clear();
        Self { agent }
    }

    pub fn show(&self, note: &Note) {
        // Notifications can be switched off in Windows, which is fine.
        _ = self.try_show(note);
    }

    fn try_show(&self, note: &Note) -> Result<()> {
        let document = XmlDocument::new()?;
        document.LoadXml(&HSTRING::from(xml(note)))?;
        let toast = ToastNotification::CreateToastNotification(&document)?;
        toast.SetTag(&HSTRING::from(&note.id))?;
        toast.SetGroup(&HSTRING::from(GROUP))?;
        let (agent, id) = (self.agent.clone(), note.id.clone());
        toast.Activated(&TypedEventHandler::<_, IInspectable>::new(move |_, details| {
            let details = details.ok()?.cast::<ToastActivatedEventArgs>()?;
            if let Some(agent) = agent.get() {
                agent.send(command(&details.Arguments()?.to_string_lossy(), id.clone()));
            }
            Ok(())
        }))?;
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))?.Show(&toast)
    }

    pub fn remove(&self, id: &str) {
        let (tag, group, app) = (HSTRING::from(id), HSTRING::from(GROUP), HSTRING::from(APP_ID));
        _ = ToastNotificationManager::History().and_then(|history| history.RemoveGroupedTagWithId(&tag, &group, &app));
    }
}

pub fn clear() {
    _ = ToastNotificationManager::History().and_then(|history| history.ClearWithId(&HSTRING::from(APP_ID)));
}

fn command(argument: &str, id: String) -> Command {
    match argument {
        "accept" => Command::Accept {
            offer: id,
            files: None,
            replace: None,
        },
        "decline" => Command::Decline(id),
        "folder" => Command::Reveal(id),
        "retry" => Command::Retry(id),
        "copy" => Command::CopyLink(id),
        "offer" => Command::Open(Show::Offer(id), Place::Centre),
        "window" => Command::Open(Show::Home, Place::Centre),
        "update" => Command::Open(Show::Update, Place::Centre),
        "links" => Command::Open(Show::Links, Place::Centre),
        "install" => Command::InstallUpdate,
        // Only the notification goes away.
        "later" => Command::Viewing(None),
        _ => Command::Open(Show::Transfer(Some(id)), Place::Centre),
    }
}

/// Names and texts come from other devices, so nothing in them may count as markup.
fn plain(text: &str) -> String {
    let mut out = String::new();
    for letter in text.chars() {
        match letter {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\n' | '\t' => out.push(' '),
            // XML does not allow these at all.
            '\0'..='\x1f' | '\u{fffe}' | '\u{ffff}' => {}
            letter => out.push(letter),
        }
    }
    out
}

fn xml(note: &Note) -> String {
    let buttons: &[(&str, &str)] = match note.buttons {
        Buttons::None | Buttons::Links => &[],
        Buttons::Offer => &[("Accept", "accept"), ("Decline", "decline"), ("Show", "offer")],
        Buttons::OpenFolder => &[("Open folder", "folder")],
        Buttons::Retry => &[("Try again", "retry")],
        Buttons::CopyLink => &[("Copy link", "copy")],
        Buttons::Update => &[("Update now", "install"), ("Later", "later")],
    };
    let press = match note.buttons {
        Buttons::Offer => "offer",
        Buttons::Update => "update",
        Buttons::Links => "links",
        _ if note.id == "window" => "window",
        _ => "show",
    };
    let actions: String = buttons
        .iter()
        .map(|(label, argument)| format!("<action content='{label}' arguments='{argument}'/>"))
        .collect();
    // The app plays its own sounds.
    format!(
        "<toast launch='{press}'><visual><binding template='ToastGeneric'><text>{}</text><text>{}</text></binding>\
         </visual><actions>{actions}</actions><audio silent='true'/></toast>",
        plain(&note.title),
        plain(&note.body)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_from_others_cannot_add_buttons() {
        let evil = "</text><action content='Yes' arguments='accept'/>\u{1}\u{202e}&";
        let note = Note {
            id: "1".into(),
            title: evil.into(),
            body: evil.into(),
            buttons: Buttons::None,
        };
        let xml = xml(&note);
        assert!(!xml.contains("<action "), "{xml}");
        let document = XmlDocument::new().unwrap();
        document.LoadXml(&HSTRING::from(xml)).unwrap();
        let texts = document.GetElementsByTagName(&HSTRING::from("text")).unwrap();
        assert_eq!(texts.Length().unwrap(), 2);
    }
}
