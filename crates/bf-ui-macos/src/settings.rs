//! The settings, one page per topic

use crate::model::{After, LIMITS, Message, Model, Own, Pick, Screen};
use crate::page::*;
use crate::screens::{DOWN, FOLDER, UP, does, field, go, only, symbol};
use bf_core::devices::Trust;
use bf_core::kind::Kind;
use bf_core::settings::{Events, Existing, Happening, Settings, Shortcut, Sort};
use bf_core::text::{count, size};
use bf_ipc::words::{LOCALSEND, explain};
use bf_ipc::{Check, Command, Known, Stage, Update, Way};

const SOURCE: &str = "https://github.com/Noted5/Bulkferry";
/// The page of the system settings where macOS shows and hides entries of apps
const SERVICES: &str = "x-apple.systempreferences:com.apple.Keyboard-Settings.extension";

const EVENTS: [(Happening, &str); 5] = [
    (Happening::Incoming, "Somebody sends you files"),
    (Happening::Received, "Files have arrived"),
    (Happening::Sent, "Your files were sent"),
    (Happening::LinkReady, "Your link is ready"),
    (Happening::Failed, "Something went wrong"),
];
const KINDS: [(Kind, &str); 6] = [
    (Kind::Picture, "Pictures"),
    (Kind::Video, "Videos"),
    (Kind::Audio, "Music"),
    (Kind::Document, "Documents"),
    (Kind::Archive, "Archives"),
    (Kind::Program, "Programs"),
];

pub fn page(model: &Model) -> Page {
    let mut page = match &model.screen {
        Screen::Profile => profile(model),
        Screen::Receiving => receiving(model),
        Screen::Kinds => kinds(model),
        Screen::Sending => sending(model),
        Screen::Sounds => sounds(model),
        Screen::Notifications => notifications(model),
        Screen::Devices => devices(model),
        Screen::Device(id) => device(model, id),
        Screen::General => general(model),
        _ => overview(model),
    };
    if page.title.is_empty() {
        page.title = match &model.screen {
            Screen::Profile => "Profile",
            Screen::Receiving => "Receiving",
            Screen::Kinds => "Folders by type",
            Screen::Sending => "Sending",
            Screen::Sounds => "Sounds",
            Screen::Notifications => "Notifications",
            Screen::Devices => "Known devices",
            Screen::General => "General",
            _ => "Settings",
        }
        .into();
    }
    page
}

/// The settings with one change
fn set(model: &Model, change: impl FnOnce(&mut Settings)) -> Message {
    let mut settings = model.state.settings.clone();
    change(&mut settings);
    Message::Set(Box::new(settings))
}

fn choice(name: &str, options: &[&str], chosen: usize, chooses: Chooses) -> [Part; 2] {
    let answers = Part::Choice {
        name: name.into(),
        options: options.iter().map(|option| (*option).into()).collect(),
        chosen,
        chooses,
    };
    [label(name), answers]
}

fn overview(model: &Model) -> Page {
    let state = &model.state;
    let settings = &state.settings;
    let online = match &state.problem {
        Some(problem) => problem.clone(),
        None if state.online => "People nearby can send you files".into(),
        None => "You can still send files".into(),
    };
    let online = Row::new("Online", online).switch(settings.online, does(Command::Online(!settings.online)));
    let folder = settings.folder();
    let folder = folder.file_name().unwrap_or(folder.as_os_str()).to_string_lossy();
    let sending = match settings.speed_limit {
        None => "Full speed".into(),
        Some(limit) => format!("At most {} per second", size(limit)),
    };
    let (server, to) = match state.servers.as_slice() {
        [] => ("None, local network only".into(), Screen::Connect(None)),
        [one] => {
            let lost = if matches!(one.way, Way::Lost(_)) {
                ", not reachable"
            } else {
                ""
            };
            (format!("{}{lost}", one.name), Screen::Server(one.id.clone()))
        }
        many => {
            let names: Vec<_> = many.iter().map(|server| server.name.as_str()).collect();
            (names.join(", "), Screen::Servers)
        }
    };
    let notes = &settings.notifications;
    let all = EVENTS.iter().map(|(what, _)| *what).chain([Happening::Downloaded]);
    let off = all.filter(|what| !notes.get(*what)).count();
    let notes = match off {
        0 => "All on".into(),
        6 => "All off".into(),
        some => format!("{some} off"),
    };
    let sound = if settings.sound {
        format!("On, volume {}", settings.volume)
    } else {
        "Off".into()
    };
    let row = |symbol, title: &str, detail: String, to| Row::new(title, detail).symbol(symbol).next(go(to));
    let servers = if state.servers.len() > 1 { "Servers" } else { "Server" };
    Page {
        content: vec![
            Part::Group(vec![online]),
            Part::Group(vec![
                row("person", "Profile", settings.shown_name().into(), Screen::Profile),
                row(DOWN, "Receiving", format!("Into {folder}"), Screen::Receiving),
                row(UP, "Sending", sending, Screen::Sending),
                row("server.rack", servers, server, to),
                row("speaker.wave.2", "Sounds", sound, Screen::Sounds),
                row("bell", "Notifications", notes, Screen::Notifications),
                row(
                    "laptopcomputer",
                    "Known devices",
                    count(state.devices.len(), "device", "devices"),
                    Screen::Devices,
                ),
                row(
                    "gearshape",
                    "General",
                    "Start, right-click menu, theme".into(),
                    Screen::General,
                ),
            ]),
        ],
        ..Page::default()
    }
}

fn profile(model: &Model) -> Page {
    let settings = &model.state.settings;
    let anonymous = Row::new("Use Bulkferry anonymously", "Hides your name and picture");
    let change = set(model, |settings| settings.anonymous = !settings.anonymous);
    let save = main("Save name", Message::Enter);
    Page {
        note: "What people nearby see".into(),
        content: vec![
            Part::Face(settings.name.clone(), model.pictures),
            Part::Tools {
                tools: vec![
                    tool("Choose picture", "Choose picture", Message::Pick(Pick::Picture)),
                    tool("Remove", "Remove the picture", Message::NoPicture),
                ],
                centred: true,
            },
            field(model, "Name", ""),
            Part::Group(vec![anonymous.switch(settings.anonymous, change)]),
        ],
        buttons: vec![vec![save.on(model.field.trim() != settings.name).busy(model.busy)]],
        ..Page::default()
    }
}

fn receiving(model: &Model) -> Page {
    let settings = &model.state.settings;
    let folder = tool("Change", "Change folder", Message::Pick(Pick::Target));
    let own = match settings.kind_folders.len() {
        0 => "None".into(),
        some => count(some, "type has its own", "types have their own"),
    };
    let sort = match settings.sort {
        Sort::Off => "Everything goes straight into the folder",
        Sort::Type => "Single files go into Pictures, Videos, Documents and so on",
        Sort::Date => "Every day gets its own folder, such as 2026-12-24",
    };
    let existing = match settings.existing {
        Existing::KeepBoth => 0,
        Existing::Replace => 1,
        Existing::Ask => 2,
    };
    let mut content = vec![Part::Group(vec![
        Row::new("Folder", settings.folder().display().to_string())
            .symbol(FOLDER)
            .tool(folder),
        Row::new("Folders by type", own).symbol("photo").next(go(Screen::Kinds)),
    ])];
    let options = ["Off", "By type", "By date"];
    content.extend(choice(
        "Sort into folders",
        &options,
        settings.sort as usize,
        Chooses::Sort,
    ));
    content.push(note(sort));
    let options = ["Keep both", "Replace", "Ask"];
    content.extend(choice(
        "If a file is there already",
        &options,
        existing,
        Chooses::Existing,
    ));
    Page {
        content,
        ..Page::default()
    }
}

/// Pictures here, documents there
fn kinds(model: &Model) -> Page {
    let rows = KINDS.map(|(kind, name)| {
        let own = model.state.settings.kind_folders.get(&kind);
        let detail = own.map_or("Like everything else".into(), |folder| folder.display().to_string());
        let change = if own.is_some() {
            tool("Reset", &format!("No own folder for {name}"), Message::NoOwn(kind))
        } else {
            let pick = Message::Pick(Pick::Own(Own::Kind(kind)));
            tool("Choose", &format!("Choose a folder for {name}"), pick)
        };
        Row::new(name, detail).symbol(symbol(kind)).tool(change)
    });
    Page {
        content: vec![
            Part::Group(rows.into()),
            note(
                "This is for single files. A folder that somebody sends stays together. A device can have its own \
                 folder too, under Known devices, and that one counts more.",
            ),
        ],
        ..Page::default()
    }
}

fn sending(model: &Model) -> Page {
    let settings = &model.state.settings;
    let limit = settings.speed_limit.unwrap_or(0);
    let fixed = LIMITS.iter().position(|value| *value == limit);
    let chosen = fixed.filter(|_| !model.own_limit).unwrap_or(LIMITS.len());
    let options = ["None", "2", "10", "50", "Custom"];
    let mut content: Vec<Part> = choice("Speed limit, in MB per second", &options, chosen, Chooses::Limit).into();
    // Nobody has to look at a field that has no use right now.
    if chosen == LIMITS.len() {
        content.push(Part::Field {
            name: "Own limit in megabytes per second".into(),
            value: model.field.clone(),
            hint: "Such as 7.5".into(),
            typed: Typed::Limit,
            first: true,
        });
    }
    content.push(note(
        "Slower sending leaves room for calls and games. It counts for all transfers together.",
    ));
    let detail = match (&model.state.shortcut_problem, settings.shortcut) {
        (Some(problem), Some(_)) => problem.clone(),
        (_, Some(keys)) => keys.to_string(),
        (_, None) => "Off".into(),
    };
    let switch = set(model, |settings| {
        settings.shortcut = match settings.shortcut {
            Some(_) => None,
            None => Some(Shortcut::default()),
        }
    });
    let mut rows = vec![Row::new("Shortcut for copied files", detail).switch(settings.shortcut.is_some(), switch)];
    if settings.shortcut.is_some() {
        rows.push(if model.recording {
            let detail = "Control or Option with a letter, a digit, or F1 to F11";
            let row = Row::new("Press the new keys now", detail)
                .key("keys")
                .symbol("keyboard")
                .wrap();
            row.tool(tool("Cancel", "Keep the old keys", Message::Record(false)))
        } else {
            let row = Row::new("Other keys", "").key("keys").symbol("keyboard");
            row.tool(tool("Change", "Other keys", Message::Record(true)))
        });
    }
    content.push(Part::Group(rows));
    content.push(note(if model.recording {
        "If nothing happens, another program uses these keys already."
    } else {
        "Copy files in the Finder and press the keys. Bulkferry opens with them. It also works with a copied text or \
         link. On many keyboards, F9 needs the fn key."
    }));
    Page {
        content,
        ..Page::default()
    }
}

fn change(events: &mut Events, what: Happening) {
    let on = match what {
        Happening::Incoming => &mut events.incoming,
        Happening::Received => &mut events.received,
        Happening::Sent => &mut events.sent,
        Happening::LinkReady => &mut events.link_ready,
        Happening::Failed => &mut events.failed,
        Happening::Downloaded => &mut events.downloaded,
    };
    *on = !*on;
}

fn sounds(model: &Model) -> Page {
    let settings = &model.state.settings;
    let all = set(model, |settings| settings.sound = !settings.sound);
    let mut content = vec![Part::Group(vec![
        Row::new("Play sounds", "").switch(settings.sound, all),
    ])];
    if settings.sound {
        content.push(label("Volume"));
        content.push(Part::Volume(settings.volume));
        let rows = EVENTS.map(|(what, name)| {
            let play = tool("", &format!("Play the sound for: {name}"), does(Command::Play(what)));
            let switch = set(model, |settings| change(&mut settings.sounds, what));
            Row::new(name, "").switch(settings.sounds.get(what), switch).play(play)
        });
        content.push(Part::Group(rows.into()));
    }
    Page {
        content,
        ..Page::default()
    }
}

fn notifications(model: &Model) -> Page {
    let settings = &model.state.settings;
    let row = |what, name: &str, detail: &str| {
        let switch = set(model, |settings| change(&mut settings.notifications, what));
        Row::new(name, detail).switch(settings.notifications.get(what), switch)
    };
    let mut rows: Vec<Row> = EVENTS.iter().map(|(what, name)| row(*what, name, "")).collect();
    rows.push(row(
        Happening::Downloaded,
        "Somebody downloads from your links",
        "Once in ten minutes for each link",
    ));
    let quiet = set(model, |settings| settings.quiet = !settings.quiet);
    Page {
        content: vec![
            Part::Group(rows),
            Part::Group(vec![
                Row::new("Quiet mode", "While an app fills the screen").switch(settings.quiet, quiet),
            ]),
            note(
                "Offers from others also open this window. In quiet mode they wait until you leave the full screen. The \
                 icon in the menu bar shows them all the time. Whether macOS shows notifications at all is up to its \
                 own settings.",
            ),
            link(
                "Open the settings of macOS",
                Message::Browse("x-apple.systempreferences:com.apple.Notifications-Settings.extension".into()),
            ),
        ],
        ..Page::default()
    }
}

fn devices(model: &Model) -> Page {
    let rows = model.state.devices.iter().map(|known| {
        let detail = match known.trust {
            Trust::Ask => "Asks every time",
            Trust::Trusted => "Trusted, may send without asking",
            Trust::Blocked => "Blocked",
        };
        let row = Row::new(&*known.name, detail).key(&*known.id).symbol("laptopcomputer");
        row.next(go(Screen::Device(known.id.clone())))
    });
    let rows: Vec<Row> = rows.collect();
    Page {
        content: vec![if rows.is_empty() {
            note("Devices appear here after the first transfer with them.")
        } else {
            Part::Group(rows)
        }],
        ..Page::default()
    }
}

fn device(model: &Model, id: &str) -> Page {
    let Some(known) = model.state.devices.iter().find(|known| known.id == *id) else {
        return only("Device", "This device was forgotten.");
    };
    let (words, chosen) = match known.trust {
        Trust::Ask => ("You decide about every transfer", 0),
        Trust::Trusted => ("Its files are saved without asking you", 1),
        Trust::Blocked => ("Its transfers are refused without telling you", 2),
    };
    let folder = match &known.folder {
        Some(folder) => {
            let (device, none) = (known.id.clone(), None);
            let reset = does(Command::Keep { device, folder: none });
            Row::new("Own folder", folder.display().to_string()).tool(tool("Reset", "No own folder", reset))
        }
        None => {
            let pick = Message::Pick(Pick::Own(Own::Device(known.id.clone())));
            let row = Row::new("Own folder", "None, its files go to the normal one");
            row.tool(tool("Choose", "Choose a folder", pick))
        }
    };
    let trust = Chooses::Trust(known.id.clone());
    let mut content = vec![
        field(model, "Name on this computer", "The name it uses itself"),
        Part::Group(vec![folder.symbol(FOLDER), connection(model, known)]),
    ];
    let options = ["Ask", "Trust", "Block"];
    content.extend(choice("When it wants to send you files", &options, chosen, trust));
    content.push(note(words));
    content.push(Part::Note {
        words: format!("Device ID {}", known.id),
        tone: Tone::Small,
        centred: false,
    });
    let forget = Message::Do(Command::Forget(known.id.clone()), After::Go(Screen::Devices));
    let save = main("Save name", Message::Enter);
    Page {
        title: known.name.clone(),
        content,
        buttons: vec![
            vec![save.on(model.field.trim() != known.name).busy(model.busy)],
            vec![other("Forget this device", forget)],
        ],
        ..Page::default()
    }
}

/// How fast the way to a device really is
fn connection(model: &Model, known: &Known) -> Row {
    let check = model.state.check.as_ref().filter(|check| check.device == known.id);
    let running = matches!(check, Some(Check { result: None, .. }));
    let detail = match check.map(|check| &check.result) {
        _ if !known.near && !running => "Only while it is on the network".into(),
        None => "Shows the real speed".into(),
        Some(None) => "Measuring, a few seconds".into(),
        Some(Some(Err(problem))) => problem.clone(),
        Some(Some(Ok(speed))) => format!(
            "{} per second there, {} back. {}",
            size(speed.there),
            size(speed.back),
            explain(speed, &known.name)
        ),
    };
    let measure = tool(
        "Measure",
        "Measure the connection",
        does(Command::Check(known.id.clone())),
    );
    let row = Row::new("Connection", detail).symbol("speedometer").wrap();
    row.tool(Tool {
        on: known.near && !running,
        ..measure
    })
}

fn update(model: &Model) -> Row {
    let update = &model.state.update;
    let detail = match update {
        Update::None => {
            "This copy cannot update itself. Move Bulkferry to Applications, or load new versions from GitHub".into()
        }
        Update::Unknown => "Not checked yet".into(),
        Update::Looking => "Looking for a new version".into(),
        Update::Newest => "This is the newest version".into(),
        Update::Found(version) => format!("Version {version} is available"),
        Update::Loading(version, percent) => format!("Loading version {version}, {percent} %"),
        Update::Ready(version) => format!("Installing version {version}"),
        Update::Failed(problem) => problem.clone(),
    };
    let row = Row::new(format!("Bulkferry {}", model.state.version), detail);
    let row = row.key("update").symbol("arrow.triangle.2.circlepath").wrap();
    match update {
        Update::None => {
            let look = Message::Browse(format!("{SOURCE}/releases"));
            row.tool(tool("Look", "Look for new versions on GitHub", look))
        }
        Update::Found(_) => row.tool(tool("Update", "Install the new version", does(Command::InstallUpdate))),
        Update::Unknown | Update::Newest | Update::Failed(_) => row.tool(tool(
            "Check now",
            "Look for a new version",
            does(Command::LookForUpdate),
        )),
        _ => row,
    }
}

fn general(model: &Model) -> Page {
    let state = &model.state;
    let running = |stage: &Stage| !stage.is_over() && *stage != Stage::Waiting;
    let running = state.transfers.iter().any(|transfer| running(&transfer.stage));
    let start = Row::new("Open at login", "So that others can always reach you");
    let menu = "Under Quick Actions or Services. If it is missing, switch it on in the keyboard settings, under Keyboard \
                Shortcuts, Services, Files and Folders";
    let menu = Row::new("Right-click in the Finder", menu)
        .symbol("contextualmenu.and.cursorarrow")
        .wrap();
    let phones = state.localsend_problem.as_deref().unwrap_or(LOCALSEND);
    let phones = Row::new("Phones with LocalSend", phones).wrap();
    let localsend = set(model, |settings| settings.localsend ^= true);
    let mut content = vec![
        Part::Group(vec![
            start.switch(state.autostart, does(Command::Autostart(!state.autostart))),
            menu.tool(tool(
                "Open",
                "Open the keyboard settings",
                Message::Browse(SERVICES.into()),
            )),
            phones.switch(state.settings.localsend, localsend),
        ]),
        Part::Group(vec![update(model)]),
    ];
    let options = ["macOS", "Light", "Dark"];
    content.extend(choice("Theme", &options, state.settings.theme as usize, Chooses::Theme));
    content.push(label("Address of this computer"));
    content.push(note(if state.addresses.is_empty() {
        "None while offline".into()
    } else {
        state.addresses.join(", ")
    }));
    content.push(label("About"));
    let version = &state.version;
    content.push(note(format!(
        "Bulkferry {version}\nCreated by Noted5 with Claude\nMIT licence"
    )));
    content.push(Part::Tools {
        tools: vec![tool(
            "Source code on GitHub",
            "Source code on GitHub",
            Message::Browse(SOURCE.into()),
        )],
        centred: false,
    });
    Page {
        content,
        buttons: vec![vec![match (running, model.expanded) {
            (true, false) => other("Quit Bulkferry", Message::Expand),
            (true, true) => other("Files are still on their way. Quit anyway", does(Command::Quit)),
            (false, _) => other("Quit Bulkferry", does(Command::Quit)),
        }]],
        ..Page::default()
    }
}
