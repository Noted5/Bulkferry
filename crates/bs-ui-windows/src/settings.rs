//! Settings, one screen per topic.

use crate::look::*;
use crate::system::Pick;
use crate::window::{After, Message, Own, Screen, Window};
use bs_core::devices::Trust;
use bs_core::kind::Kind;
use bs_core::settings::{Events, Existing, Happening, Settings, Shortcut, Sort, Theme};
use bs_core::text::{count, size};
use bs_ipc::{Check, Command, Known, Link, Medium, Speed, Update};
use windows_reactor::*;

type Context = ViewContext<Window>;

/// Name, detail, and how to reach the switch.
type Event = (Happening, &'static str, &'static str, fn(&mut Events) -> &mut bool);

const EVENTS: [Event; 5] = [
    (Happening::Incoming, "Somebody sends you files", "", |events| {
        &mut events.incoming
    }),
    (Happening::Received, "Files have arrived", "", |events| {
        &mut events.received
    }),
    (Happening::Sent, "Your files were sent", "", |events| &mut events.sent),
    (Happening::LinkReady, "Your link is ready", "", |events| {
        &mut events.link_ready
    }),
    (Happening::Failed, "Something went wrong", "", |events| {
        &mut events.failed
    }),
];

/// Only a notification. It can happen all day, so it has no sound.
const DOWNLOADED: Event = (
    Happening::Downloaded,
    "Somebody downloads from your links",
    "Once in ten minutes for each link",
    |events| &mut events.downloaded,
);

/// Bytes per second for the switcher. The first one stands for no limit.
pub const LIMITS: [u64; 4] = [0, 2_000_000, 10_000_000, 50_000_000];

const SOURCE: &str = "https://github.com/Noted5/BulkShare";

impl Window {
    pub fn settings(&self, context: &Context) -> View {
        let content: Vec<View> = match &self.screen {
            Screen::Profile => return self.profile(context),
            Screen::Device(id) => return self.device(context, id),
            Screen::Receiving => self.receiving(context),
            Screen::Kinds => self.kinds(context),
            Screen::Sending => self.sending(context),
            Screen::Sounds => self.sounds(context),
            Screen::Notifications => self.notifications(context),
            Screen::Devices => self.devices(context),
            Screen::General => self.general(context),
            _ => self.topics(context),
        };
        let content = self.moving(StackPanel::new().spacing(16.0)).children(content);
        self.page(context, "", scroll(content), vec![])
    }

    fn topics(&self, context: &Context) -> Vec<View> {
        let look = &self.look;
        let settings = &self.state.settings;
        let online = self.state.online;
        let detail = match (&self.state.problem, online) {
            (Some(problem), _) => problem.as_str(),
            (None, true) => "People nearby can send you files",
            (None, false) => "You can still send files",
        };
        let switch = context.message(Message::Do(Command::Online(!settings.online), After::Nothing));
        let next = |glyph, title, detail: &str, screen| -> View {
            look.next(glyph, title, detail, context.message(Message::Go(screen)))
                .into()
        };
        let folder = settings.folder();
        let folder = folder
            .file_name()
            .unwrap_or(folder.as_os_str())
            .to_string_lossy()
            .into_owned();
        let sounds = if settings.sound {
            format!("On, volume {}", settings.volume)
        } else {
            "Off".into()
        };
        let sending = match settings.speed_limit {
            Some(limit) => format!("At most {} per second", size(limit)),
            None => "Full speed".into(),
        };
        let (title, server, to) = match self.state.servers.as_slice() {
            [] => ("Server", "None, local network only".into(), Screen::Connect(None)),
            [one] => {
                let lost = matches!(one.way, bs_ipc::Way::Lost(_));
                let words = if lost { ", not reachable" } else { "" };
                ("Server", format!("{}{words}", one.name), Screen::Server(one.id.clone()))
            }
            all => {
                let names: Vec<_> = all.iter().map(|server| server.name.as_str()).collect();
                ("Servers", names.join(", "), Screen::Servers)
            }
        };
        let off = EVENTS
            .iter()
            .chain([&DOWNLOADED])
            .filter(|(what, ..)| !settings.notifications.get(*what))
            .count();
        let notes = match off {
            0 => "All on".to_owned(),
            6 => "All off".to_owned(),
            off => format!("{off} off"),
        };
        vec![
            look.group(vec![look.toggle("Online", detail, settings.online, switch).into()])
                .into(),
            look.group(vec![
                next("\u{E77B}", "Profile", settings.shown_name(), Screen::Profile),
                next("\u{E896}", "Receiving", &format!("Into {folder}"), Screen::Receiving),
                next("\u{E898}", "Sending", &sending, Screen::Sending),
                next("\u{E753}", title, &server, to),
                next("\u{E767}", "Sounds", &sounds, Screen::Sounds),
                next("\u{EA8F}", "Notifications", &notes, Screen::Notifications),
                next(
                    "\u{E716}",
                    "Known devices",
                    &count(self.state.devices.len(), "device", "devices"),
                    Screen::Devices,
                ),
                next("\u{E713}", "General", "Start, right-click menu, theme", Screen::General),
            ])
            .into(),
        ]
    }

    fn profile(&self, context: &Context) -> View {
        let look = &self.look;
        let settings = &self.state.settings;
        // Not by its path: Windows would keep showing the old one after a change.
        let picture = bs_core::dirs::data_dir().and_then(|dir| std::fs::read(dir.join("picture.jpg")).ok());
        let picture = picture.map(|bytes| Image::new().source_data(EncodedImage::new(bytes)));
        let words = context.callback(|text: std::rc::Rc<str>| Message::Field(text.to_string()));
        let field = look.field(&self.field, "Your name", "Your name", words);
        let choose = context.message(Message::Pick(Pick::Picture));
        let mut links: Vec<View> = vec![look.link("Choose picture", "Choose picture", choose).into()];
        if picture.is_some() {
            let remove = context.message(Message::NoPicture);
            links.push(look.link("Remove", "Remove the picture", remove).into());
        }
        let face = StackPanel::new().spacing(8.0).children((
            look.face(&settings.name, picture, 84.0)
                .horizontal_alignment(HorizontalAlignment::Center),
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .horizontal_alignment(HorizontalAlignment::Center)
                .children(links),
        ));
        let hide: fn(&mut Settings) = |settings| settings.anonymous = !settings.anonymous;
        let anonymous = look.toggle(
            "Use BulkShare anonymously",
            "Hides your name and picture",
            settings.anonymous,
            context.message(Message::Set(hide)),
        );
        let content = StackPanel::new().spacing(20.0).children((
            face,
            StackPanel::new()
                .spacing(8.0)
                .children((look.label("Name"), self.enter_on(context, field))),
            look.group(vec![anonymous.into()]),
        ));
        let changed = self.field.trim() != settings.name;
        let save = look.primary("Save name", context.message(Message::Enter));
        let save = usable(save, changed && !self.busy);
        self.page(context, "What people nearby see", content, vec![save.into()])
    }

    /// A heading with a switcher below it.
    fn choice(&self, label: &str, options: &[&str], chosen: usize, choose: Callback<usize>) -> View {
        StackPanel::new()
            .spacing(8.0)
            .children((self.look.label(label), self.look.switcher(options, chosen, choose)))
            .into()
    }

    fn receiving(&self, context: &Context) -> Vec<View> {
        let look = &self.look;
        let settings = &self.state.settings;
        let folder = settings.folder();
        let row = look.row(
            icon("\u{E8B7}", 18.0, look.secondary),
            lines(look.strong("Folder"), look.small(folder.display().to_string())),
            look.link("Change", "Change folder", context.message(Message::Pick(Pick::Target))),
        );
        let sort: [fn(&mut Settings); 3] = [
            |settings| settings.sort = Sort::Off,
            |settings| settings.sort = Sort::Type,
            |settings| settings.sort = Sort::Date,
        ];
        let existing: [fn(&mut Settings); 3] = [
            |settings| settings.existing = Existing::KeepBoth,
            |settings| settings.existing = Existing::Replace,
            |settings| settings.existing = Existing::Ask,
        ];
        let note = match settings.sort {
            Sort::Off => "Everything goes straight into the folder",
            Sort::Type => "Single files go into Pictures, Videos, Documents and so on",
            Sort::Date => "Every day gets its own folder, such as 2026-12-24",
        };
        let own = match settings.kind_folders.len() {
            0 => "None".to_owned(),
            number => count(number, "type has its own", "types have their own"),
        };
        let kinds = context.message(Message::Go(Screen::Kinds));
        vec![
            look.group(vec![
                row.into(),
                look.next("\u{E8CB}", "Folders by type", &own, kinds).into(),
            ])
            .into(),
            self.choice(
                "Sort into folders",
                &["Off", "By type", "By date"],
                settings.sort as usize,
                context.callback(move |index: usize| Message::Set(sort[index])),
            ),
            look.note(note).into(),
            self.choice(
                "If a file is there already",
                &["Keep both", "Replace", "Ask"],
                settings.existing as usize,
                context.callback(move |index: usize| Message::Set(existing[index])),
            ),
        ]
    }

    /// Pictures here, documents there.
    fn kinds(&self, context: &Context) -> Vec<View> {
        let look = &self.look;
        let folders = &self.state.settings.kind_folders;
        let remove: [fn(&mut Settings); 6] = [
            |settings| _ = settings.kind_folders.remove(&Kind::Picture),
            |settings| _ = settings.kind_folders.remove(&Kind::Video),
            |settings| _ = settings.kind_folders.remove(&Kind::Audio),
            |settings| _ = settings.kind_folders.remove(&Kind::Document),
            |settings| _ = settings.kind_folders.remove(&Kind::Archive),
            |settings| _ = settings.kind_folders.remove(&Kind::Program),
        ];
        let rows = Kind::SORTED.into_iter().zip(remove).map(|(kind, remove)| -> View {
            let own = folders.get(&kind);
            let detail = own.map_or("Like everything else".into(), |own| own.display().to_string());
            let end = if own.is_some() {
                let name = format!("No own folder for {}", kind.folder());
                look.link("Reset", &name, context.message(Message::Set(remove)))
            } else {
                let name = format!("Choose a folder for {}", kind.folder());
                look.link("Choose", &name, context.message(Message::PickOwn(Own::Kind(kind))))
            };
            look.row(
                icon(glyph(kind), 18.0, look.secondary),
                lines(look.strong(kind.folder()), look.small(detail)),
                end,
            )
            .into()
        });
        vec![
            look.group(rows.collect()).into(),
            look.note(
                "This is for single files. A folder that somebody sends stays together. A device can have its own \
                 folder too, under Known devices, and that one counts more.",
            )
            .into(),
        ]
    }

    fn sending(&self, context: &Context) -> Vec<View> {
        let look = &self.look;
        let settings = &self.state.settings;
        let limit = settings.speed_limit.unwrap_or(0);
        let fixed = LIMITS.iter().position(|value| *value == limit);
        let chosen = fixed.filter(|_| !self.own_limit).unwrap_or(LIMITS.len());
        let switch: fn(&mut Settings) = |settings| {
            settings.shortcut = match settings.shortcut {
                Some(_) => None,
                None => Some(Shortcut::default()),
            }
        };
        let detail = match (&self.state.shortcut_problem, settings.shortcut) {
            (Some(problem), Some(_)) => problem.clone(),
            (_, Some(keys)) => keys.to_string(),
            (_, None) => "Off".into(),
        };
        let toggle = look.toggle(
            "Shortcut for copied files",
            &detail,
            settings.shortcut.is_some(),
            context.message(Message::Set(switch)),
        );
        let mut rows: Vec<View> = vec![toggle.into()];
        if settings.shortcut.is_some() {
            let (title, detail) = if self.recording {
                (
                    "Press the new keys now",
                    "Ctrl or Alt with a letter, a digit, or F1 to F11",
                )
            } else {
                ("Other keys", "")
            };
            let label = if self.recording { "Cancel" } else { "Change" };
            let change = look.link(label, title, context.message(Message::Record(!self.recording)));
            let words = if detail.is_empty() {
                StackPanel::new()
                    .vertical_alignment(VerticalAlignment::Center)
                    .children((look.strong(title),))
            } else {
                lines(look.strong(title), look.small(detail))
            };
            rows.push(look.row(icon("\u{E765}", 18.0, look.secondary), words, change).into());
        }
        let mut limit = vec![self.choice(
            "Speed limit, in MB per second",
            &["None", "2", "10", "50", "Custom"],
            chosen,
            context.callback(|index: usize| {
                match index {
                    0 => Message::FixedLimit(None),
                    _ => LIMITS
                        .get(index)
                        .map_or(Message::OwnLimit, |limit| Message::FixedLimit(Some(*limit))),
                }
            }),
        )];
        // Nobody has to look at a field that has no use right now.
        if chosen == LIMITS.len() {
            let typed = context.callback(|text: std::rc::Rc<str>| Message::Limit(text.to_string()));
            let field = look
                .field(
                    &self.field,
                    "Such as 7.5",
                    "Own speed limit in megabytes per second",
                    typed,
                )
                .element_ref(&self.limit_field);
            let done = context.message(Message::SaveLimit);
            let field = Border::new()
                .on_preview_key_down(RoutedCallback::new(move |event: KeyEventInfo| {
                    let pressed = event.key == VirtualKey::ENTER;
                    if pressed {
                        done.call(());
                    }
                    pressed
                }))
                .content(field);
            limit.push(self.joining(field));
        }
        vec![
            self.moving(StackPanel::new().spacing(8.0)).children(limit).into(),
            look.note("Slower sending leaves room for calls and games. It counts for all transfers together.")
                .into(),
            look.group(rows).into(),
            look.note(if self.recording {
                "If nothing happens, another program uses these keys already."
            } else {
                "Copy files in the Explorer and press the keys. BulkShare opens with them. It also works with a copied \
                 text or link."
            })
            .into(),
        ]
    }

    fn sounds(&self, context: &Context) -> Vec<View> {
        let look = &self.look;
        let settings = &self.state.settings;
        let all: fn(&mut Settings) = |settings| settings.sound = !settings.sound;
        let master = look.toggle("Play sounds", "", settings.sound, context.message(Message::Set(all)));
        let mut parts: Vec<View> = vec![look.group(vec![master.into()]).into()];
        if !settings.sound {
            return parts;
        }
        let volume = self.volume.unwrap_or(f64::from(settings.volume));
        let slider = Slider::new()
            .minimum(0.0)
            .maximum(100.0)
            .step_frequency(5.0)
            .value(volume)
            .automation_name("Volume")
            .on_value_changed(context.callback(Message::Volume));
        parts.push(
            StackPanel::new()
                .spacing(4.0)
                .children((look.label("Volume"), slider))
                .into(),
        );
        let change: [fn(&mut Settings); 5] = [
            |settings| settings.sounds.incoming ^= true,
            |settings| settings.sounds.received ^= true,
            |settings| settings.sounds.sent ^= true,
            |settings| settings.sounds.link_ready ^= true,
            |settings| settings.sounds.failed ^= true,
        ];
        let rows = EVENTS.iter().zip(change).map(|((what, name, ..), change)| -> View {
            let play = context.message(Message::Do(Command::Play(*what), After::Nothing));
            let on = settings.sounds.get(*what);
            Grid::new()
                .columns([GridLength::Auto, GridLength::STAR])
                .children((
                    look.icon_button("\u{E768}", &format!("Play the sound for: {name}"), play)
                        .margin(Thickness::new(8.0, 0.0, 0.0, 0.0)),
                    look.toggle(name, "", on, context.message(Message::Set(change)))
                        .grid_column(1),
                ))
                .into()
        });
        parts.push(look.group(rows.collect()).into());
        parts
    }

    fn notifications(&self, context: &Context) -> Vec<View> {
        let look = &self.look;
        let change: [fn(&mut Settings); 6] = [
            |settings| settings.notifications.incoming ^= true,
            |settings| settings.notifications.received ^= true,
            |settings| settings.notifications.sent ^= true,
            |settings| settings.notifications.link_ready ^= true,
            |settings| settings.notifications.failed ^= true,
            |settings| settings.notifications.downloaded ^= true,
        ];
        let rows = EVENTS
            .iter()
            .chain([&DOWNLOADED])
            .zip(change)
            .map(|((what, name, detail, _), change)| -> View {
                let on = self.state.settings.notifications.get(*what);
                look.toggle(name, detail, on, context.message(Message::Set(change)))
                    .into()
            });
        let quiet: fn(&mut Settings) = |settings| settings.quiet = !settings.quiet;
        let quiet = look.toggle(
            "Quiet mode",
            "During games, films and presentations",
            self.state.settings.quiet,
            context.message(Message::Set(quiet)),
        );
        vec![
            look.group(rows.collect()).into(),
            look.group(vec![quiet.into()]).into(),
            look.note(
                "Offers from others also open this window. In quiet mode they wait until the full-screen program is \
                 closed. The icon next to the clock shows them all the time.",
            )
            .into(),
        ]
    }

    fn devices(&self, context: &Context) -> Vec<View> {
        let look = &self.look;
        let rows = self.state.devices.iter().map(|known| -> View {
            let detail = match known.trust {
                Trust::Ask => "Asks every time",
                Trust::Trusted => "Trusted, may send without asking",
                Trust::Blocked => "Blocked",
            };
            let go = context.message(Message::Go(Screen::Device(known.id.clone())));
            look.next("\u{E977}", &known.name, detail, go).into()
        });
        let rows: Vec<_> = rows.collect();
        if rows.is_empty() {
            return vec![
                look.note("Devices appear here after the first transfer with them.")
                    .into(),
            ];
        }
        vec![look.group(rows).into()]
    }

    fn device(&self, context: &Context, id: &str) -> View {
        let look = &self.look;
        let Some(known) = self.state.devices.iter().find(|known| known.id == *id) else {
            return self.page(context, "", look.note("This device was forgotten."), vec![]);
        };
        let words = context.callback(|text: std::rc::Rc<str>| Message::Field(text.to_string()));
        let field = look.field(&self.field, "The name it uses itself", "Name", words);
        let (note, chosen) = match known.trust {
            Trust::Ask => ("You decide about every transfer", 0),
            Trust::Trusted => ("Its files are saved without asking you", 1),
            Trust::Blocked => ("Its transfers are refused without telling you", 2),
        };
        let device = known.id.clone();
        let choose = context.callback(move |index: usize| {
            let trust = [Trust::Ask, Trust::Trusted, Trust::Blocked][index];
            let device = device.clone();
            Message::Do(Command::Trust { device, trust }, After::Nothing)
        });
        let pick = |own| context.message(Message::PickOwn(own));
        let folder = match &known.folder {
            Some(folder) => {
                let reset = Command::Keep {
                    device: known.id.clone(),
                    folder: None,
                };
                let reset = context.message(Message::Do(reset, After::Nothing));
                look.row(
                    icon("\u{E8B7}", 18.0, look.secondary),
                    lines(look.strong("Own folder"), look.small(folder.display().to_string())),
                    look.link("Reset", "No own folder", reset),
                )
            }
            None => look.row(
                icon("\u{E8B7}", 18.0, look.secondary),
                lines(
                    look.strong("Own folder"),
                    look.small("None, its files go to the normal one"),
                ),
                look.link("Choose", "Choose a folder", pick(Own::Device(known.id.clone()))),
            ),
        };
        let content = StackPanel::new().spacing(20.0).children((
            StackPanel::new()
                .spacing(8.0)
                .children((look.label("Name on this computer"), self.enter_on(context, field))),
            look.group(vec![folder.into(), self.connection(context, known)]),
            StackPanel::new().spacing(10.0).children((
                look.label("When it wants to send you files"),
                look.switcher(&["Ask", "Trust", "Block"], chosen, choose),
                look.note(note),
            )),
            look.small(format!("Device ID {}", known.id)),
        ));
        let content = scroll(content);
        let changed = self.field.trim() != known.name;
        let save = look.primary("Save name", context.message(Message::Enter));
        let forget = Message::Do(Command::Forget(known.id.clone()), After::Go(Screen::Devices));
        let forget = look.secondary("Forget this device", context.message(forget));
        let save = usable(save, changed && !self.busy);
        self.page(context, "", content, vec![save.into(), forget.into()])
    }

    /// How fast the way to a device really is.
    fn connection(&self, context: &Context, known: &Known) -> View {
        let look = &self.look;
        let check = self.state.check.as_ref().filter(|check| check.device == known.id);
        let running = matches!(check, Some(Check { result: None, .. }));
        let start = Message::Do(Command::Check(known.id.clone()), After::Nothing);
        let start = look.link("Measure", "Measure the connection", context.message(start));
        let detail = match check {
            _ if !known.near && !running => "Only while it is on the network".into(),
            None => "Shows the real speed".into(),
            Some(Check { result: None, .. }) => "Measuring, a few seconds".into(),
            Some(Check {
                result: Some(Err(problem)),
                ..
            }) => problem.clone(),
            Some(Check {
                result: Some(Ok(speed)),
                ..
            }) => {
                format!("{} per second there, {} back", size(speed.there), size(speed.back))
            }
        };
        let row = look.row(
            icon("\u{EC4A}", 18.0, look.secondary),
            lines(look.strong("Connection"), look.small(detail)),
            usable(start, known.near && !running),
        );
        let Some(Check {
            result: Some(Ok(speed)),
            ..
        }) = check
        else {
            return row.into();
        };
        let words = look
            .note(explain(speed, &known.name))
            .margin(Thickness::new(44.0, 0.0, 16.0, 14.0));
        StackPanel::new().children((row, words)).into()
    }

    /// This version, the next one, and how it gets here.
    fn updates(&self, context: &Context) -> View {
        let look = &self.look;
        let update = &self.state.update;
        let detail = match update {
            Update::None => "This copy was not installed with the installer, so it stays as it is".into(),
            Update::Unknown => "Not checked yet".into(),
            Update::Looking => "Looking for a new version".into(),
            Update::Newest => "This is the newest version".into(),
            Update::Found(version) => format!("Version {version} is available"),
            Update::Loading(version, percent) => format!("Loading version {version}, {percent} %"),
            Update::Ready(version) if self.state.transfers.iter().any(|transfer| !transfer.stage.is_over()) => {
                format!("Version {version} comes after the transfers")
            }
            Update::Ready(version) => format!("Installing version {version}"),
            Update::Failed(problem) => problem.clone(),
        };
        let does = |command| context.message(Message::Do(command, After::Nothing));
        let link: View = match update {
            Update::Found(_) => look
                .link("Update", "Install the new version", does(Command::InstallUpdate))
                .into(),
            Update::Unknown | Update::Newest | Update::Failed(_) => look
                .link("Check now", "Look for a new version", does(Command::LookForUpdate))
                .into(),
            _ => Border::new().into(),
        };
        let words = StackPanel::new()
            .spacing(2.0)
            .vertical_alignment(VerticalAlignment::Center)
            .children((
                look.strong(format!("BulkShare {}", self.state.version)),
                look.small(detail).text_wrapping(TextWrapping::Wrap),
            ));
        let row = look
            .row(icon("\u{E895}", 18.0, look.secondary), words, link)
            .height(64.0);
        let mut rows: Vec<View> = vec![row.into()];
        if *update != Update::None {
            let daily: fn(&mut Settings) = |settings| settings.updates = !settings.updates;
            rows.push(
                look.toggle(
                    "Look once a day",
                    "Asks GitHub. You decide about installing",
                    self.state.settings.updates,
                    context.message(Message::Set(daily)),
                )
                .into(),
            );
        }
        StackPanel::new()
            .spacing(8.0)
            .children((look.label("Updates"), look.group(rows)))
            .into()
    }

    fn general(&self, context: &Context) -> Vec<View> {
        let look = &self.look;
        let state = &self.state;
        let does = |command| context.message(Message::Do(command, After::Nothing));
        let theme: [fn(&mut Settings); 3] = [
            |settings| settings.theme = Theme::System,
            |settings| settings.theme = Theme::Light,
            |settings| settings.theme = Theme::Dark,
        ];
        let addresses = if state.addresses.is_empty() {
            "None while offline".into()
        } else {
            state.addresses.join(", ")
        };
        vec![
            look.group(vec![
                look.toggle(
                    "Start with Windows",
                    "So that others can always reach you",
                    state.autostart,
                    does(Command::Autostart(!state.autostart)),
                )
                .into(),
                look.toggle(
                    "Right-click menu",
                    "On Windows 11 under \"Show more options\"",
                    state.menu,
                    does(Command::Menu(!state.menu)),
                )
                .into(),
            ])
            .into(),
            self.updates(context),
            self.choice(
                "Theme",
                &["Windows", "Light", "Dark"],
                state.settings.theme as usize,
                context.callback(move |index: usize| Message::Set(theme[index])),
            ),
            StackPanel::new()
                .spacing(6.0)
                .children((
                    look.label("Address of this computer"),
                    look.note(addresses).is_text_selection_enabled(true),
                ))
                .into(),
            StackPanel::new()
                .spacing(6.0)
                .children((
                    look.label("About"),
                    look.note(format!(
                        "BulkShare {}\nCreated by Noted5 with Claude\nMIT licence",
                        state.version
                    )),
                    look.link(
                        "Source code on GitHub",
                        "Source code on GitHub",
                        context.message(Message::Link(SOURCE)),
                    )
                    .margin(Thickness::new(-10.0, 0.0, 0.0, 0.0)),
                ))
                .into(),
        ]
    }
}

fn over(link: Link) -> String {
    let name = match link.medium {
        Medium::Cable => "cable",
        Medium::Wifi => "Wi-Fi",
        Medium::Other => return "an unknown or virtual network".into(),
    };
    match link.speed {
        0 => name.into(),
        // The number that is printed on routers and cables.
        speed if speed >= 1_000_000_000 => format!("{name}, {} Gbit/s", (speed as f64 / 1e8).round() / 10.0),
        speed => format!("{name}, {} Mbit/s", speed / 1_000_000),
    }
}

/// What the numbers mean, and what would help.
fn explain(speed: &Speed, name: &str) -> String {
    let ends = format!(
        "This computer uses {}. {name} uses {}.",
        over(speed.here),
        over(speed.other)
    );
    let slowest = speed.there.min(speed.back) * 8;
    let limits = [speed.here, speed.other]
        .map(|link| link.speed)
        .into_iter()
        .filter(|speed| *speed > 0);
    let wifi = [speed.here, speed.other].iter().any(|link| link.medium == Medium::Wifi);
    let advice = if wifi {
        " Wi-Fi is usually the limit here. A cable is faster."
    } else if limits.min().is_some_and(|limit| slowest > limit / 10 * 7) {
        " That is about as fast as this cable can be."
    } else {
        ""
    };
    ends + advice
}
