//! Every page with made-up news, for tests and pictures

use crate::model::{Message, Model, Screen};
use bs_core::devices::Trust;
use bs_core::history::{Direction, Entry};
use bs_core::settings::{Existing, Settings};
use bs_ipc::*;
use std::path::PathBuf;

const HOUR: i64 = 3_600_000;

fn person(id: &str, name: &str, os: &str) -> Person {
    Person {
        id: id.into(),
        name: name.into(),
        os: os.into(),
        known: true,
        ..Person::default()
    }
}

fn file(id: u32, path: &str, size: u64) -> File {
    File {
        id,
        path: path.into(),
        size: Some(size),
        dir: false,
    }
}

fn transfer(id: &str, stage: Stage) -> Transfer {
    Transfer {
        id: id.into(),
        receiving: false,
        other: person("wendy", "Wendy", "windows"),
        files: vec![
            file(0, "Trip/Day 1/beach.jpg", 4_200_000),
            file(1, "Trip/film.mp4", 812_000_000),
        ],
        count: 2,
        bytes: 312_000_000,
        total: 816_200_000,
        speed: 82_000_000,
        left: Some(7),
        current: Some("Trip/film.mp4".into()),
        stage,
        failed: Vec::new(),
        link: None,
    }
}

pub fn state() -> State {
    let now = bs_core::now_ms();
    let server = |id: &str, name: &str| Server {
        id: id.into(),
        name: name.into(),
        address: "https://share.example.com".into(),
        way: Way::Home,
        version: "0.1.0".into(),
        user: "Alex".into(),
        room: 812_000_000_000,
        uploads: true,
        anonymous: true,
        encrypted: true,
        default_lifetime: Some(7 * 24 * HOUR),
        max_lifetime: None,
        max_size: None,
    };
    let link = |id: &str, name: &str, life| MyLink {
        server: "home".into(),
        id: id.into(),
        url: format!("https://share.example.com/s/{id}"),
        name: name.into(),
        life,
        files: 12,
        bytes: 48_000_000,
        password: true,
        downloads: 3,
        created: now,
        expires: Some(now + 50 * HOUR),
        ..MyLink::default()
    };
    let known = |id: &str, name: &str, near| Known {
        id: id.into(),
        name: name.into(),
        trust: Trust::Ask,
        last_seen: now,
        folder: None,
        near,
        wakes: false,
    };
    State {
        version: "0.1.0".into(),
        settings: Settings {
            name: "Alex".into(),
            welcomed: true,
            download_dir: Some("/Users/alex/Downloads".into()),
            existing: Existing::Ask,
            ..Settings::default()
        },
        online: true,
        port: 53_111,
        addresses: vec!["192.0.2.10".into()],
        nearby: vec![
            person("wendy", "Wendy", "windows"),
            Person {
                known: false,
                ..person("lin", "Lin with a rather long name", "linux")
            },
        ],
        offers: vec![Offer {
            id: "offer".into(),
            from: person("wendy", "Wendy", "windows"),
            files: vec![
                file(0, "Holiday/Day 1/film.mp4", 60_000_000),
                file(1, "Holiday/Day 1/notes & plans.txt", 5),
                file(2, "letter.pdf", 90_000),
            ],
            count: 3,
            total: 60_090_005,
            folder: "/Users/alex/Downloads".into(),
            free: Some(27_100_000_000),
            taken: 1,
            elsewhere: 0,
        }],
        transfers: vec![
            Transfer {
                receiving: true,
                ..transfer("done", Stage::Done)
            },
            transfer("failed", Stage::Failed("The other computer did not answer".into())),
            transfer("waiting", Stage::Waiting),
            Transfer {
                link: Some(ShareLink {
                    url: "https://share.example.com/s/x7k2m9".into(),
                    password: true,
                    expires: Some(now + 50 * HOUR),
                }),
                ..transfer("link", Stage::Done)
            },
            transfer("running", Stage::Running),
        ],
        texts: vec![Text {
            id: "text-1".into(),
            from: person("wendy", "Wendy", "windows"),
            body: "The train leaves at 9:40 from platform 3.\nhttps://share.example.com/plan".into(),
        }],
        devices: vec![known("wendy", "Wendy", true), known("old", "Old laptop", false)],
        autostart: true,
        menu: true,
        servers: vec![server("home", "Home")],
        links: Some(Links {
            links: vec![
                link("a", "Holiday pictures", Life::Ready),
                link("b", "Plans for the house", Life::Withdrawn(Some(now + HOUR))),
            ],
            inboxes: vec![Inbox {
                server: "home".into(),
                id: "in".into(),
                url: "https://share.example.com/r/q8w3e5".into(),
                title: "Photos from the trip".into(),
                uploads: 2,
                expires: Some(now + 100 * HOUR),
            }],
            problems: Vec::new(),
        }),
        ..State::default()
    }
}

fn entry(name: &str, problem: Option<&str>) -> Entry {
    Entry {
        time: bs_core::now_ms(),
        direction: Direction::Sent,
        device: "wendy".into(),
        device_name: "Wendy".into(),
        names: vec![name.into(), "Trip/Day 1/beach.jpg".into()],
        files: 2,
        bytes: 816_200_000,
        sources: vec!["/Users/alex/Trip".into()],
        zip: false,
        folder: None,
        link: None,
        problem: problem.map(Into::into),
    }
}

/// All pages, each with a name
pub fn all() -> Vec<(&'static str, Model)> {
    let one = |id: &str| id.to_owned();
    let home = one("home");
    let pages = [
        ("welcome", Screen::Welcome),
        ("home", Screen::Home),
        ("send", Screen::Send),
        ("nearby", Screen::Nearby),
        ("address", Screen::Address),
        ("write", Screen::Write),
        ("guest", Screen::Guest),
        ("history", Screen::History),
        ("past", Screen::Past(0)),
        ("offer", Screen::Offer(one("offer"))),
        ("running", Screen::Transfer(one("running"))),
        ("done", Screen::Transfer(one("done"))),
        ("failed", Screen::Transfer(one("failed"))),
        ("waiting", Screen::Transfer(one("waiting"))),
        ("link-ready", Screen::Transfer(one("link"))),
        ("files", Screen::Files(one("running"))),
        ("text", Screen::Text(one("text-1"))),
        ("link", Screen::Link),
        ("servers", Screen::Servers),
        ("server", Screen::Server(home.clone())),
        ("connect", Screen::Connect(None)),
        ("links", Screen::Links),
        ("my-link", Screen::MyLink(home.clone(), one("a"))),
        ("extend", Screen::Extend(home.clone(), one("a"))),
        ("inboxes", Screen::Inboxes),
        ("new-inbox", Screen::NewInbox),
        ("inbox", Screen::Inbox(home, one("in"))),
        ("settings", Screen::Settings),
        ("profile", Screen::Profile),
        ("receiving", Screen::Receiving),
        ("kinds", Screen::Kinds),
        ("sending", Screen::Sending),
        ("sounds", Screen::Sounds),
        ("notifications", Screen::Notifications),
        ("devices", Screen::Devices),
        ("device", Screen::Device(one("wendy"))),
        ("general", Screen::General),
    ];
    let mut all: Vec<_> = pages.into_iter().map(|(name, screen)| (name, model(screen))).collect();
    let mut empty = Model::new(
        State {
            settings: state().settings,
            online: true,
            ..State::default()
        },
        Show::Home,
        Place::Centre,
    );
    empty.effects();
    all.push(("home-empty", empty));
    all
}

fn model(screen: Screen) -> Model {
    let mut state = state();
    if screen == Screen::Welcome {
        state.settings.welcomed = false;
        return Model::new(state, Show::Home, Place::Centre);
    }
    if screen == Screen::Guest {
        state.guest = Some(Guest {
            address: "http://192.0.2.10:53111/k3v9".into(),
            files: 2,
            ..Guest::default()
        });
    }
    let mut model = Model::new(state, Show::Home, Place::Centre);
    if matches!(screen, Screen::Send | Screen::Link) {
        // Any folder and file that every computer has while this runs
        let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        model.update(Message::Dropped(vec![here.join("src"), here.join("Cargo.toml")]));
        model.update(Message::Measured(here.join("src"), 214_000, 14));
    }
    model.update(Message::Go(screen.clone()));
    if matches!(screen, Screen::History | Screen::Past(_)) {
        let stopped = entry("Big film.mov", Some("The connection broke"));
        model.update(Message::Past(vec![entry("Trip/film.mp4", None), stopped]));
    }
    if screen == Screen::Link {
        model.update(Message::Lock(true));
    }
    model.update(Message::Settled);
    model.effects();
    model
}
