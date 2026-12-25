//! Settings, one screen per topic.

use crate::look::*;
use crate::system::Pick;
use crate::window::{After, Message, Screen, Window};
use bs_core::devices::Trust;
use bs_core::settings::{Events, Existing, Happening, Settings, Sort, Theme};
use bs_core::text::count;
use bs_ipc::Command;
use windows_reactor::*;

type Context = ViewContext<Window>;

/// Name, detail, and how to reach the switch.
type Event = (Happening, &'static str, &'static str, fn(&mut Events) -> &mut bool);

const EVENTS: [Event; 4] = [
    (Happening::Incoming, "Somebody sends you files", "", |events| {
        &mut events.incoming
    }),
    (Happening::Received, "Files have arrived", "", |events| {
        &mut events.received
    }),
    (Happening::Sent, "Your files were sent", "", |events| &mut events.sent),
    (Happening::Failed, "Something went wrong", "", |events| {
        &mut events.failed
    }),
];

const SOURCE: &str = "https://github.com/Noted5/BulkShare";

impl Window {
    pub fn settings(&self, context: &Context) -> View {
        let content: Vec<View> = match &self.screen {
            Screen::Profile => return self.profile(context),
            Screen::Device(id) => return self.device(context, id),
            Screen::Receiving => self.receiving(context),
            Screen::Sounds => self.sounds(context),
            Screen::Notifications => self.notifications(context),
            Screen::Devices => self.devices(context),
            Screen::General => self.general(context),
            _ => self.topics(context),
        };
        let content = StackPanel::new().spacing(16.0).children(content);
        self.page(context, "", ScrollViewer::new().content(content), vec![])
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
        let off = EVENTS
            .iter()
            .filter(|(what, ..)| !settings.notifications.get(*what))
            .count();
        let notes = match off {
            0 => "All on".to_owned(),
            4 => "All off".to_owned(),
            off => format!("{off} off"),
        };
        vec![
            look.group(vec![look.toggle("Online", detail, settings.online, switch).into()])
                .into(),
            look.group(vec![
                next("\u{E77B}", "Profile", settings.shown_name(), Screen::Profile),
                next("\u{E896}", "Receiving", &format!("Into {folder}"), Screen::Receiving),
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
        let picture = bs_core::dirs::data_dir().map(|dir| dir.join("picture.jpg"));
        let picture = picture.filter(|path| path.exists());
        let words = context.callback(|text: std::rc::Rc<str>| Message::Field(text.to_string()));
        let field = look.field(&self.field, "Your name", "Your name", words);
        let choose = context.message(Message::Pick(Pick::Picture));
        let face = StackPanel::new().spacing(8.0).children((
            look.face(&settings.name, picture.as_deref(), 84.0)
                .horizontal_alignment(HorizontalAlignment::Center),
            look.link("Choose picture", "Choose picture", choose)
                .horizontal_alignment(HorizontalAlignment::Center),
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
        vec![
            look.group(vec![row.into()]).into(),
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
        let change: [fn(&mut Settings); 4] = [
            |settings| settings.sounds.incoming ^= true,
            |settings| settings.sounds.received ^= true,
            |settings| settings.sounds.sent ^= true,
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
        let change: [fn(&mut Settings); 4] = [
            |settings| settings.notifications.incoming ^= true,
            |settings| settings.notifications.received ^= true,
            |settings| settings.notifications.sent ^= true,
            |settings| settings.notifications.failed ^= true,
        ];
        let rows = EVENTS
            .iter()
            .zip(change)
            .map(|((what, name, detail, _), change)| -> View {
                let on = self.state.settings.notifications.get(*what);
                look.toggle(name, detail, on, context.message(Message::Set(change)))
                    .into()
            });
        vec![
            look.group(rows.collect()).into(),
            look.note("Offers from others also open this window, except during games, films and presentations.")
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
        let content = StackPanel::new().spacing(20.0).children((
            StackPanel::new()
                .spacing(8.0)
                .children((look.label("Name on this computer"), self.enter_on(context, field))),
            StackPanel::new().spacing(10.0).children((
                look.label("When it wants to send you files"),
                look.switcher(&["Ask", "Trust", "Block"], chosen, choose),
                look.note(note),
            )),
            look.small(format!("Device ID {}", known.id)),
        ));
        let changed = self.field.trim() != known.name;
        let save = look.primary("Save name", context.message(Message::Enter));
        let forget = Message::Do(Command::Forget(known.id.clone()), After::Go(Screen::Devices));
        let forget = look.secondary("Forget this device", context.message(forget));
        let save = usable(save, changed && !self.busy);
        self.page(context, "", content, vec![save.into(), forget.into()])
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
