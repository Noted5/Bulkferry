//! Links and the server they need.

use crate::look::*;
use crate::window::{After, Message, Screen, Window};
use bs_core::text::{count, size};
use bs_ipc::{Command, Server, Way};
use windows_reactor::*;

type Context = ViewContext<Window>;

const HOUR: i64 = 3_600_000;
const DAY: i64 = 24 * HOUR;
const LIFETIMES: [(&str, i64); 4] = [
    ("1 hour", HOUR),
    ("1 day", DAY),
    ("7 days", 7 * DAY),
    ("30 days", 30 * DAY),
];

/// How a new link should be. The password stands in the text field of the screen.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LinkForm {
    pub locked: bool,
    /// Only counts if the server takes such links
    pub encrypted: bool,
    /// Milliseconds. `None` for a link without an end
    lifetime: Option<i64>,
    /// Typed days, if none of the usual times fits
    days: Option<String>,
}

impl LinkForm {
    /// What the server usually does
    pub fn new(server: Option<&Server>) -> Self {
        let lifetime = server.and_then(|server| server.default_lifetime);
        let usual = lifetime.is_some_and(|time| LIFETIMES.iter().any(|(_, usual)| *usual == time));
        Self {
            locked: false,
            encrypted: false,
            lifetime,
            days: (!usual).then(|| lifetime.map(days).unwrap_or_default()),
        }
    }

    pub fn week() -> Self {
        Self {
            lifetime: Some(7 * DAY),
            ..Self::default()
        }
    }

    /// The same wishes for another server
    pub fn like(self, other: &Self) -> Self {
        Self {
            locked: other.locked,
            encrypted: other.encrypted,
            ..self
        }
    }

    pub fn choose(&mut self, index: usize, server: Option<&Server>) {
        match allowed(server).get(index) {
            Some((_, time)) => (self.lifetime, self.days) = (Some(*time), None),
            None => self.days = Some(self.lifetime.map(days).unwrap_or_default()),
        }
    }

    pub fn write_days(&mut self, text: String) {
        self.days = Some(text);
    }

    /// The time in milliseconds, or what is wrong with it
    pub fn time(&self, server: Option<&Server>) -> Result<Option<i64>, String> {
        let most = server.and_then(|server| server.max_lifetime);
        let time = match self.days.as_deref().map(str::trim) {
            None => self.lifetime,
            Some("") => None,
            Some(text) => {
                let days: Option<f64> = text.replace(',', ".").parse().ok();
                let days = days.filter(|days| (0.001..=36_500.0).contains(days));
                Some((days.ok_or("Enter a number of days, such as 14")? * DAY as f64) as i64)
            }
        };
        match most {
            Some(most) if time.is_none_or(|time| time > most) => {
                Err(format!("Links on this server work for at most {}", words(most)))
            }
            _ => Ok(time),
        }
    }
}

fn days(time: i64) -> String {
    let days = (time as f64 / DAY as f64 * 100.0).round() / 100.0;
    format!("{days}")
}

fn words(time: i64) -> String {
    match time {
        ..HOUR => count((time / 60_000) as usize, "minute", "minutes"),
        HOUR..DAY => count((time / HOUR) as usize, "hour", "hours"),
        _ if time % DAY == 0 => count((time / DAY) as usize, "day", "days"),
        _ => format!("{} days", days(time)),
    }
}

fn allowed(server: Option<&Server>) -> Vec<(&'static str, i64)> {
    let most = server.and_then(|server| server.max_lifetime).unwrap_or(i64::MAX);
    LIFETIMES.into_iter().filter(|(_, time)| *time <= most).collect()
}

/// One line about the way to the server
pub fn way(server: &Server) -> String {
    match &server.way {
        Way::Looking => "Connecting".into(),
        Way::Home => "Connected through your home network".into(),
        Way::Internet => "Connected through the internet".into(),
        Way::Lost(problem) => problem.clone(),
    }
}

/// The address without what every address has
fn place(server: &Server) -> String {
    let short = server
        .address
        .split_once("://")
        .map_or(server.address.as_str(), |(_, rest)| rest);
    short.trim_end_matches('/').to_owned()
}

/// The website shows address and code next to each other, so both can be pasted at once.
pub fn split(text: &str) -> Option<(String, String)> {
    let (address, code) = text.trim().split_once(char::is_whitespace)?;
    let code = code.trim();
    (code.len() == 11 && code.contains('-')).then(|| (address.to_owned(), code.to_owned()))
}

impl Window {
    pub fn link(&self, context: &Context) -> View {
        let look = &self.look;
        let server = self.limits();
        let form = &self.link_form;
        let total: u64 = self.items.iter().filter_map(|item| item.size).sum();

        let lock = context.message(Message::Lock(!form.locked));
        let lock = look.toggle("Password", "Visitors have to enter it", form.locked, lock);
        let mut rows: Vec<View> = vec![lock.into()];
        if server.is_some_and(|server| server.encrypted) {
            let detail = if form.encrypted {
                "Without the whole link, nobody can bring them back"
            } else {
                "Not even the server can read the files"
            };
            let encrypt = context.message(Message::Encrypt(!form.encrypted));
            rows.push(
                look.toggle("End-to-end encryption", detail, form.encrypted, encrypt)
                    .into(),
            );
        }
        let mut password: Vec<View> = vec![look.group(rows).into()];
        if form.locked {
            let typed = context.callback(|text: std::rc::Rc<str>| Message::Field(text.to_string()));
            let field = look
                .field(&self.field, "Password for the link", "Password for the link", typed)
                .element_ref(&self.limit_field);
            let tool = |label, name, message| look.link(label, name, context.message(message));
            let tools = StackPanel::new()
                .orientation(Orientation::Horizontal)
                .margin(Thickness::new(-10.0, 0.0, 0.0, 0.0))
                .children((
                    tool("Suggest another", "Suggest another password", Message::Suggest),
                    tool("Copy", "Copy the password", Message::Copy(self.field.clone())),
                ));
            let below = StackPanel::new().spacing(4.0).children((field, tools));
            password.push(self.joining(below));
        }

        let (lifetime, fine) = self.lifetime(context, "Works for", "The time starts when the upload is finished.");
        let mut parts: Vec<View> = Vec::new();
        parts.extend(self.which_server(context));
        parts.push(self.moving(StackPanel::new().spacing(10.0)).children(password).into());
        parts.push(lifetime);
        let problem = server.and_then(|server| {
            let anonymous = self.state.settings.shown_name() == bs_core::settings::ANONYMOUS;
            let most = server.max_size.unwrap_or(u64::MAX).min(server.room);
            if !server.uploads {
                Some(format!("Only admins can upload to {}.", server.name))
            } else if anonymous && !server.anonymous {
                Some(format!(
                    "{} does not accept anonymous links. Enter a name under Settings, Profile, and turn off \"Use \
                     BulkShare anonymously\".",
                    server.name
                ))
            } else if !server.version.is_empty() && total > most {
                Some(format!(
                    "This is too large. {} takes {} more in one link.",
                    server.name,
                    size(most)
                ))
            } else {
                None
            }
        });
        if let Some(problem) = &problem {
            let words = text(problem, 13.0, REGULAR, look.danger).text_wrapping(TextWrapping::Wrap);
            parts.push(words.into());
        }
        let ready = fine && problem.is_none() && !(form.locked && self.field.trim().is_empty());
        let create = look.primary("Create link", context.message(Message::Enter));
        let create = usable(create, ready && !self.busy);
        let note = server
            .map(|server| format!("{} on {}", size(total), server.name))
            .unwrap_or_default();
        let content = scroll(StackPanel::new().spacing(24.0).children(parts));
        self.page(context, &note, content, vec![create.into()])
    }

    /// How long a link works, and whether what is typed makes sense
    pub fn lifetime(&self, context: &Context, label: &str, note: &str) -> (View, bool) {
        let (look, form, server) = (&self.look, &self.link_form, self.limits());
        let usual = allowed(server);
        let mut names: Vec<&str> = usual.iter().map(|(name, _)| *name).collect();
        names.push("Other");
        let chosen = usual
            .iter()
            .position(|(_, time)| form.days.is_none() && form.lifetime == Some(*time))
            .unwrap_or(usual.len());
        let choose = context.callback(Message::Lifetime);
        let mut parts: Vec<View> = vec![look.label(label).into(), look.switcher(&names, chosen, choose).into()];
        if let Some(days) = &form.days {
            let typed = context.callback(|text: std::rc::Rc<str>| Message::Days(text.to_string()));
            let field = look.field(days, "Days. Empty for no end", "Number of days", typed);
            parts.push(self.joining(field));
        }
        let problem = form.time(server).err();
        let fine = problem.is_none();
        parts.push(look.note(problem.as_deref().unwrap_or(note)).into());
        (self.moving(StackPanel::new().spacing(8.0)).children(parts).into(), fine)
    }

    /// Only a question if there is more than one.
    pub fn which_server(&self, context: &Context) -> Option<View> {
        let look = &self.look;
        if self.state.servers.len() < 2 {
            return None;
        }
        let rows = self.state.servers.iter().map(|server| -> View {
            let lost = matches!(server.way, Way::Lost(_));
            let detail = if lost { "Not reachable".into() } else { place(server) };
            let row = look.row(
                icon("\u{E753}", 18.0, look.secondary),
                lines(look.strong(&server.name), look.small(&detail)),
                Border::new(),
            );
            let choose = context.message(Message::UseServer(server.id.clone()));
            let on = server.id == self.link_server;
            look.check(&format!("{}, {detail}", server.name), on, row, choose)
                .into()
        });
        let rows = look.group(rows.collect());
        Some(
            StackPanel::new()
                .spacing(8.0)
                .children((look.label("On which server"), rows))
                .into(),
        )
    }

    pub fn servers(&self, context: &Context) -> View {
        let look = &self.look;
        let rows = self.state.servers.iter().map(|server| -> View {
            let sign: View = match server.way {
                Way::Lost(_) => look.alarm(false).into(),
                _ => icon("\u{E753}", 18.0, look.secondary).into(),
            };
            let go = context.message(Message::Go(Screen::Server(server.id.clone())));
            look.next_with(sign, &server.name, &way(server), go).into()
        });
        let rows = look.group(rows.collect());
        let another = context.message(Message::Go(Screen::Connect(None)));
        let another = look.secondary("Connect another server", another);
        let note = "You choose one of them for every link";
        self.page(
            context,
            note,
            scroll(StackPanel::new().children((rows,))),
            vec![another.into()],
        )
    }

    pub fn connect(&self, context: &Context) -> View {
        let look = &self.look;
        let typed = context.callback(|text: std::rc::Rc<str>| Message::Field(text.to_string()));
        let address = look.field(&self.field, "share.example.com", "Address of the server", typed);
        let typed = context.callback(|text: std::rc::Rc<str>| Message::Code(text.to_string()));
        let code = look.field(&self.code, "abcde-fghij", "Code from the website", typed);
        let part = |label, field: View| -> View {
            StackPanel::new()
                .spacing(8.0)
                .children((look.label(label), field))
                .into()
        };
        let enter = context.message(Message::Enter);
        let code = Border::new()
            .on_preview_key_down(RoutedCallback::new(move |event: KeyEventInfo| {
                let pressed = event.key == VirtualKey::ENTER;
                if pressed {
                    enter.call(());
                }
                pressed
            }))
            .content(code);
        let content = StackPanel::new().spacing(20.0).children((
            part("Address", self.enter_on(context, address).into()),
            part("Code", code.into()),
            look.note(
                "Open the website of the server, sign in, and go to Account. \"Connect a computer\" shows a code that \
                 works for 10 minutes.",
            ),
        ));
        let label = if self.busy { "Connecting" } else { "Connect" };
        let connect = look.primary(label, context.message(Message::Enter));
        let ready = !self.busy && !self.field.trim().is_empty() && !self.code.trim().is_empty();
        let note = "For links that work everywhere, also when this computer is off";
        self.page(context, note, scroll(content), vec![usable(connect, ready).into()])
    }

    pub fn server(&self, context: &Context, id: &str) -> View {
        let look = &self.look;
        let Some(server) = self.server_by(id) else {
            return self.page(context, "", look.note("This server is not connected any more."), vec![]);
        };
        let lost = matches!(server.way, Way::Lost(_));
        let sign: View = if lost {
            look.alarm(false).into()
        } else {
            icon("\u{E753}", 18.0, look.secondary).into()
        };
        let words = StackPanel::new()
            .spacing(2.0)
            .vertical_alignment(VerticalAlignment::Center)
            .margin(Thickness::xy(0.0, 12.0))
            .children((
                look.strong("Connection"),
                look.small(way(server)).text_wrapping(TextWrapping::Wrap),
            ));
        let mut rows: Vec<View> = vec![look.row(sign, words, Border::new()).height(f64::NAN).into()];
        let mut fact = |glyph, title: &str, detail: String| {
            let words = lines(look.strong(title), look.small(detail));
            rows.push(look.row(icon(glyph, 18.0, look.secondary), words, Border::new()).into());
        };
        if !server.version.is_empty() {
            fact("\u{E77B}", "Account", server.user.clone());
            fact("\u{EDA2}", "Room for files", format!("{} left", size(server.room)));
            fact("\u{E946}", "Version", format!("BulkShare Server {}", server.version));
        }
        let mut parts: Vec<View> = vec![look.group(rows).into()];
        if !server.address.is_empty() {
            let open = context.message(Message::Website(server.address.clone()));
            let open = look.link("Open the website", "Open the website", open);
            parts.push(open.horizontal_alignment(HorizontalAlignment::Center).into());
        }
        if self.state.servers.len() == 1 {
            let another = context.message(Message::Go(Screen::Connect(None)));
            let another = look.link("Connect another server", "Connect another server", another);
            parts.push(another.horizontal_alignment(HorizontalAlignment::Center).into());
        }
        let mut buttons: Vec<View> = Vec::new();
        if lost {
            let again = context.message(Message::Go(Screen::Connect(Some(server.id.clone()))));
            buttons.push(look.secondary("Connect with a new code", again).into());
        }
        buttons.push(if self.expanded {
            let leave = Message::Do(Command::Disconnect(server.id.clone()), After::Go(Screen::Settings));
            look.secondary("Yes, disconnect", context.message(leave)).into()
        } else {
            look.secondary("Disconnect", context.message(Message::Expand)).into()
        });
        let content = scroll(StackPanel::new().spacing(12.0).children(parts));
        self.page(context, "", content, buttons)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_for_links() {
        let server = |default_lifetime, max_lifetime| Server {
            default_lifetime,
            max_lifetime,
            ..Server::default()
        };
        let free = server(Some(7 * DAY), None);
        let mut form = LinkForm::new(Some(&free));
        assert_eq!((form.time(Some(&free)), &form.days), (Ok(Some(7 * DAY)), &None));
        form.choose(4, Some(&free));
        assert_eq!(form.days.as_deref(), Some("7"), "it starts with what was chosen before");
        for (typed, expected) in [("0,5", Ok(Some(DAY / 2))), (" ", Ok(None)), ("14", Ok(Some(14 * DAY)))] {
            form.write_days(typed.into());
            assert_eq!(form.time(Some(&free)), expected, "{typed}");
        }
        form.write_days("soon".into());
        assert!(form.time(Some(&free)).is_err());

        let strict = server(Some(3 * DAY), Some(7 * DAY));
        let mut form = LinkForm::new(Some(&strict));
        assert_eq!(
            (form.time(Some(&strict)), form.days.as_deref()),
            (Ok(Some(3 * DAY)), Some("3"))
        );
        form.write_days(String::new());
        assert_eq!(
            form.time(Some(&strict)),
            Err("Links on this server work for at most 7 days".into())
        );
        assert_eq!(allowed(Some(&strict)).len(), 3);
    }

    #[test]
    fn address_and_code_can_come_together() {
        let both = split(" http://192.168.1.10:8080  abcde-fghij ").unwrap();
        assert_eq!(both, ("http://192.168.1.10:8080".into(), "abcde-fghij".into()));
        assert_eq!(split("share.example.com"), None);
        assert_eq!(split("share example"), None);
    }
}
