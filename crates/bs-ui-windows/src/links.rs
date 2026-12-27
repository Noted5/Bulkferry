//! The own links on the servers, and links where others send files to this computer.

use crate::look::*;
use crate::window::{After, Message, Screen, Window};
use bs_core::text::{count, files, size, until};
use bs_ipc::{Change, Command, Inbox, Life, MyLink};
use windows_reactor::*;

type Context = ViewContext<Window>;

fn times(number: u64) -> String {
    match number {
        0 => "Not downloaded yet".into(),
        number => format!("Downloaded {}", count(number as usize, "time", "times")),
    }
}

fn end(link: &MyLink) -> String {
    match (&link.life, link.expires) {
        (Life::Uploading(percent), _) => format!("Uploading, {percent} %"),
        (Life::Withdrawn(Some(end)), _) => format!("Withdrawn. It can come back until {}", until(*end)),
        (Life::Withdrawn(None), _) => "Withdrawn".into(),
        (Life::Over, _) => "It has ended".into(),
        (Life::Ready, Some(end)) => format!("Until {}", until(end)),
        (Life::Ready, None) => "Without an end".into(),
    }
}

impl Window {
    pub fn my_link(&self) -> Option<&MyLink> {
        let (Screen::MyLink(server, id) | Screen::Extend(server, id)) = &self.screen else {
            return None;
        };
        let links = &self.state.links.as_ref()?.links;
        links.iter().find(|link| link.server == *server && link.id == *id)
    }

    pub fn inbox(&self) -> Option<&Inbox> {
        let Screen::Inbox(server, id) = &self.screen else {
            return None;
        };
        let inboxes = &self.state.links.as_ref()?.inboxes;
        inboxes.iter().find(|inbox| inbox.server == *server && inbox.id == *id)
    }

    /// Only worth a word if there are several.
    fn on_server(&self, id: &str) -> Option<&str> {
        let server = self.server_by(id).filter(|_| self.state.servers.len() > 1)?;
        Some(&server.name)
    }

    /// Servers that did not answer
    fn silent(&self) -> Vec<View> {
        let look = &self.look;
        let problems = self.state.links.iter().flat_map(|links| &links.problems);
        problems
            .map(|(name, problem)| {
                text(format!("{name}: {problem}"), 13.0, REGULAR, look.danger)
                    .text_wrapping(TextWrapping::Wrap)
                    .into()
            })
            .collect()
    }

    pub fn links(&self, context: &Context) -> View {
        let look = &self.look;
        let Some(all) = &self.state.links else {
            return self.page(context, "One moment", Border::new(), vec![]);
        };
        let rows = all.links.iter().filter(|link| link.life != Life::Over).map(|link| {
            let detail = match (&link.life, self.on_server(&link.server)) {
                (Life::Ready, Some(server)) => format!("{}, {server}", end(link)),
                (Life::Ready, None) => format!("{}, {}", end(link), times(link.downloads).to_lowercase()),
                _ => end(link),
            };
            let glyph = if link.from.is_some() { "\u{E896}" } else { "\u{E71B}" };
            let go = Message::Go(Screen::MyLink(link.server.clone(), link.id.clone()));
            let row = look.next(glyph, &link.name, &detail, context.message(go));
            (format!("{} {}", link.server, link.id), View::from(row))
        });
        let rows: Vec<_> = rows.collect();
        let mut parts = self.silent();
        let works = |link: &&MyLink| matches!(link.life, Life::Ready | Life::Uploading(_));
        let note = count(all.links.iter().filter(works).count(), "link works", "links work");
        if rows.is_empty() {
            parts.push(
                look.note("Choose files and \"Get a link\". The links that work appear here.")
                    .into(),
            );
        } else {
            parts.push(look.list(rows, self.lively()).into());
        }
        let note = if all.links.is_empty() { "" } else { &note };
        let content = scroll(StackPanel::new().spacing(12.0).children(parts));
        self.page(context, note, content, vec![])
    }

    pub fn one_link(&self, context: &Context) -> View {
        let look = &self.look;
        let Some(link) = self.my_link() else {
            let words = if self.state.links.is_none() {
                "One moment"
            } else {
                "This link is not in the list any more."
            };
            return self.page(context, "", look.note(words), vec![]);
        };
        let change = |what| {
            let command = Command::Change {
                server: link.server.clone(),
                link: link.id.clone(),
                what,
            };
            context.message(Message::Do(command, After::Say("Done")))
        };
        let mut rows: Vec<View> = Vec::new();
        let mut fact = |glyph, title: &str, detail: &str| {
            let words = lines(look.strong(title), look.small(detail));
            rows.push(look.row(icon(glyph, 18.0, look.secondary), words, Border::new()).into());
        };
        let title = if link.life == Life::Ready { "Works" } else { "State" };
        fact("\u{E823}", title, &end(link));
        if let Some(opens) = link.opens {
            fact("\u{E787}", "Opens", &until(opens));
        }
        fact("\u{E896}", "Downloads", &times(link.downloads));
        if link.encrypted {
            fact("\u{EA18}", "End-to-end encrypted", "Only the link has the key");
        }
        if link.password {
            fact("\u{E72E}", "Password", "Visitors have to enter it");
        }
        if let Some(from) = &link.from {
            fact("\u{E77B}", "Received from", from);
        }
        if let Some(server) = self.on_server(&link.server) {
            fact("\u{E753}", "Server", server);
        }
        let copy = || context.message(Message::Copy(link.url.clone()));
        let mut parts: Vec<View> = Vec::new();
        let mut buttons: Vec<View> = Vec::new();
        match link.life {
            Life::Ready | Life::Uploading(_) => {
                if link.encrypted && !link.url.contains('#') {
                    let words = "The whole link is only where it was made, because the server does not know its key.";
                    parts.push(look.note(words).into());
                } else {
                    parts.push(self.address_of(&link.url, copy()));
                    buttons.push(look.primary("Copy link", copy()).into());
                }
                let withdraw = usable(look.secondary("Withdraw", change(Change::Withdraw)), !self.busy);
                let extend = Message::Go(Screen::Extend(link.server.clone(), link.id.clone()));
                let extend = look.secondary("Change the end", context.message(extend));
                let both = Grid::new()
                    .columns([GridLength::STAR, GridLength::STAR])
                    .column_spacing(8.0)
                    .children((usable(extend, link.life == Life::Ready), withdraw.grid_column(1)));
                buttons.push(both.into());
            }
            Life::Withdrawn(Some(_)) => {
                let back = look.primary("Bring it back", change(Change::Restore));
                buttons.push(usable(back, !self.busy).into());
            }
            Life::Withdrawn(None) | Life::Over => {}
        }
        parts.push(look.group(rows).into());
        if let Some(server) = self.server_by(&link.server) {
            let page = format!("{}/links/{}", server.address.trim_end_matches('/'), link.id);
            let open = look.link(
                "More on the website",
                "Open this link on the website",
                context.message(Message::Website(page)),
            );
            parts.push(open.horizontal_alignment(HorizontalAlignment::Center).into());
        }
        let note = format!("{}, {}", files(link.files), size(link.bytes));
        let content = scroll(StackPanel::new().spacing(12.0).children(parts));
        self.page(context, &note, content, buttons)
    }

    pub fn extend(&self, context: &Context) -> View {
        let (part, fine) = self.lifetime(
            context,
            "From now on it works for",
            "The files stay as long as the link.",
        );
        let save = self.look.primary("Save", context.message(Message::Enter));
        let note = self.my_link().map(end).unwrap_or_default();
        self.page(
            context,
            &note,
            scroll(StackPanel::new().children((part,))),
            vec![usable(save, fine && !self.busy).into()],
        )
    }

    pub fn inboxes(&self, context: &Context) -> View {
        let look = &self.look;
        let new = look.primary("New link", context.message(Message::Go(Screen::NewInbox)));
        let note = "From phones and from people without BulkShare";
        let Some(all) = &self.state.links else {
            return self.page(context, note, Border::new(), vec![new.into()]);
        };
        let rows = all.inboxes.iter().map(|inbox| {
            let used = count(inbox.uploads as usize, "delivery", "deliveries");
            let detail = match (self.on_server(&inbox.server), inbox.expires) {
                (Some(server), _) => format!("{used}, {server}"),
                (None, Some(end)) => format!("{used}, open until {}", until(end)),
                (None, None) => used,
            };
            let go = Message::Go(Screen::Inbox(inbox.server.clone(), inbox.id.clone()));
            let row = look.next("\u{E896}", &inbox.title, &detail, context.message(go));
            (format!("{} {}", inbox.server, inbox.id), View::from(row))
        });
        let rows: Vec<_> = rows.collect();
        let mut parts = self.silent();
        if !rows.is_empty() {
            parts.push(look.list(rows, self.lively()).into());
        }
        parts.push(
            look.note(
                "Whoever has such a link can send you files, also through the internet. They arrive on this computer \
                 by themselves. If it is off, they wait on the server.",
            )
            .into(),
        );
        let content = scroll(StackPanel::new().spacing(12.0).children(parts));
        self.page(context, note, content, vec![new.into()])
    }

    pub fn new_inbox(&self, context: &Context) -> View {
        let look = &self.look;
        let typed = context.callback(|text: std::rc::Rc<str>| Message::Field(text.to_string()));
        let field = look.field(&self.field, "Photos from the trip", "Title", typed);
        let title = StackPanel::new().spacing(8.0).children((
            look.label("What is it for?"),
            self.enter_on(context, field),
            look.note("Visitors see it, and the files go into a folder with this name."),
        ));
        let (lifetime, fine) = self.lifetime(context, "Takes files for", "You can close it at any time.");
        let mut parts: Vec<View> = vec![title.into()];
        parts.extend(self.which_server(context));
        parts.push(lifetime);
        let label = if self.busy { "One moment" } else { "Create link" };
        let create = look.primary(label, context.message(Message::Enter));
        let ready = fine && !self.busy && !self.field.trim().is_empty();
        let content = scroll(StackPanel::new().spacing(24.0).children(parts));
        self.page(context, "", content, vec![usable(create, ready).into()])
    }

    pub fn one_inbox(&self, context: &Context) -> View {
        let look = &self.look;
        let Some(inbox) = self.inbox() else {
            // A new one appears in the list a moment later.
            let words = if self.settled && self.state.links.is_some() {
                "This link is closed."
            } else {
                "One moment"
            };
            return self.page(context, "", look.note(words), vec![]);
        };
        let centred = |words: TextBlock| -> View {
            words
                .horizontal_alignment(HorizontalAlignment::Center)
                .text_alignment(TextAlignment::Center)
                .into()
        };
        let state = match inbox.uploads {
            0 => "Nothing has come yet".to_owned(),
            number => format!("Used {}", count(number as usize, "time", "times")),
        };
        let state = match inbox.expires {
            Some(end) => format!("{state}. Open until {}", until(end)),
            None => format!("{state}. Open until you close it"),
        };
        let copy = || context.message(Message::Copy(inbox.url.clone()));
        let parts: Vec<View> = vec![
            look.qr(&inbox.url, 190.0).into(),
            centred(
                look.note("Scan it with a phone, or send the link to somebody. The files come here by themselves."),
            ),
            self.address_of(&inbox.url, copy()),
            centred(look.small(state)),
        ];
        let close = if self.expanded {
            let command = Command::CloseInbox {
                server: inbox.server.clone(),
                inbox: inbox.id.clone(),
            };
            let close = Message::Do(command, After::Go(Screen::Inboxes));
            look.secondary("Yes, close it", context.message(close))
        } else {
            look.secondary("Close this link", context.message(Message::Expand))
        };
        let content = scroll(StackPanel::new().spacing(12.0).children(parts));
        self.page(
            context,
            "",
            content,
            vec![
                look.primary("Copy link", copy()).into(),
                usable(close, !self.busy).into(),
            ],
        )
    }
}
