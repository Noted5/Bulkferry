//! The pages for links and the servers they need

use crate::model::{After, Message, Model, Screen};
use crate::page::*;
use crate::screens::{CLOCK, DOWN, LINK, address_part, field, go, only};
use bf_core::settings::ANONYMOUS;
use bf_core::text::{count, files, size, until};
use bf_ipc::form::allowed;
use bf_ipc::words::{end, place, times, way};
use bf_ipc::{Change, Command, Life, Links, MyLink, Way};

/// How long a link works, and whether what is typed makes sense
fn lifetime(model: &Model, name: &str, words: &str) -> (Vec<Part>, bool) {
    let (form, server) = (&model.link_form, model.limits());
    let usual = allowed(server);
    let fits = |time: i64| form.days.is_none() && form.lifetime == Some(time);
    let mut parts = vec![
        label(name),
        Part::Choice {
            name: name.into(),
            chosen: usual.iter().position(|(_, time)| fits(*time)).unwrap_or(usual.len()),
            options: usual
                .iter()
                .map(|(name, _)| *name)
                .chain(["Other"])
                .map(Into::into)
                .collect(),
            chooses: Chooses::Lifetime,
        },
    ];
    if let Some(days) = &form.days {
        parts.push(Part::Field {
            name: "Days, or empty for no end".into(),
            value: days.clone(),
            hint: String::new(),
            typed: Typed::Days,
            first: false,
        });
    }
    let time = form.time(server);
    let fine = time.is_ok();
    parts.push(note(time.err().unwrap_or_else(|| words.into())));
    (parts, fine)
}

/// Only a question if there is more than one
fn which_server(model: &Model) -> Vec<Part> {
    let servers = &model.state.servers;
    if servers.len() < 2 {
        return Vec::new();
    }
    let rows = servers.iter().map(|server| {
        let lost = matches!(server.way, Way::Lost(_));
        let detail = if lost { "Not reachable".into() } else { place(server) };
        let row = Row::new(&*server.name, detail).key(&*server.id).symbol("server.rack");
        Row {
            check: Some(server.id == model.link_server),
            ..row.does(Message::UseServer(server.id.clone()))
        }
    });
    vec![label("On which server"), Part::Group(rows.collect())]
}

pub fn new_link(model: &Model) -> Page {
    let (form, server) = (&model.link_form, model.limits());
    let total: u64 = model.items.iter().filter_map(|item| item.size).sum();
    let mut content = which_server(model);
    let lock = Row::new("Password", "Visitors have to enter it");
    let mut rows = vec![lock.switch(form.locked, Message::Lock(!form.locked))];
    if server.is_some_and(|server| server.encrypted) {
        let detail = if form.encrypted {
            "Without the whole link, nobody can bring them back"
        } else {
            "Not even the server can read the files"
        };
        let row = Row::new("End-to-end encryption", detail);
        rows.push(row.switch(form.encrypted, Message::Encrypt(!form.encrypted)));
    }
    content.push(Part::Group(rows));
    if form.locked {
        content.push(field(model, "Password for the link", ""));
        content.push(Part::Tools {
            tools: vec![
                tool("Suggest another", "Suggest another password", Message::Suggest),
                tool("Copy", "Copy the password", Message::Copy(model.field.clone())),
            ],
            centred: false,
        });
    }
    let (parts, fine) = lifetime(model, "Works for", "The time starts when the upload is finished.");
    content.extend(parts);
    let problem = server.and_then(|server| {
        let most = server.max_size.unwrap_or(u64::MAX).min(server.room);
        if !server.uploads {
            Some(format!("Only admins can upload to {}.", server.name))
        } else if model.state.settings.shown_name() == ANONYMOUS && !server.anonymous {
            Some(format!(
                "{} does not accept anonymous links. Enter a name under Settings, Profile, and turn off \"Use \
                 Bulkferry anonymously\".",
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
    let ready = fine && problem.is_none() && !(form.locked && model.field.trim().is_empty());
    content.extend(problem.map(bad));
    Page {
        title: "Get a link".into(),
        note: server
            .map(|server| format!("{} on {}", size(total), server.name))
            .unwrap_or_default(),
        content,
        buttons: vec![vec![main("Create link", Message::Enter).on(ready).busy(model.busy)]],
        ..Page::default()
    }
}

pub fn servers(model: &Model) -> Page {
    let rows = model.state.servers.iter().map(|server| {
        let row = Row::new(&*server.name, way(server))
            .key(&*server.id)
            .symbol("server.rack");
        row.alarm(matches!(server.way, Way::Lost(_)))
            .next(go(Screen::Server(server.id.clone())))
    });
    Page {
        title: "Servers".into(),
        note: "You choose one of them for every link".into(),
        content: vec![Part::Group(rows.collect())],
        buttons: vec![vec![other("Connect another server", go(Screen::Connect(None)))]],
        ..Page::default()
    }
}

pub fn connect(model: &Model) -> Page {
    let ready = !model.field.trim().is_empty() && !model.code.trim().is_empty();
    Page {
        title: "Connect a server".into(),
        note: "For links that work everywhere, also when this computer is off".into(),
        content: vec![
            field(model, "Address of the server", "share.example.com"),
            Part::Field {
                name: "Code from the website".into(),
                value: model.code.clone(),
                hint: "abcde-fghij".into(),
                typed: Typed::Code,
                first: false,
            },
            note(
                "Open the website of the server, sign in, and go to Account. \"Connect a computer\" shows a code that \
                 works for 10 minutes.",
            ),
        ],
        buttons: vec![vec![main("Connect", Message::Enter).on(ready).busy(model.busy)]],
        ..Page::default()
    }
}

pub fn server(model: &Model, id: &str) -> Page {
    let Some(server) = model.server_by(id) else {
        return only("Server", "This server is not connected any more.");
    };
    let lost = matches!(server.way, Way::Lost(_));
    let connection = Row::new("Connection", way(server))
        .symbol("server.rack")
        .alarm(lost)
        .wrap();
    let mut rows = vec![connection];
    if !server.version.is_empty() {
        rows.push(Row::new("Account", &*server.user).symbol("person"));
        rows.push(Row::new("Room for files", format!("{} left", size(server.room))).symbol("internaldrive"));
        rows.push(Row::new("Version", format!("Bulkferry Server {}", server.version)).symbol("info.circle"));
    }
    let mut content = vec![Part::Group(rows)];
    if !server.address.is_empty() {
        content.push(link("Open the website", Message::Browse(server.address.clone())));
    }
    if model.state.servers.len() == 1 {
        content.push(link("Connect another server", go(Screen::Connect(None))));
    }
    let mut buttons = Vec::new();
    if lost {
        let again = go(Screen::Connect(Some(server.id.clone())));
        buttons.push(vec![other("Connect with a new code", again)]);
    }
    let sure = Message::Do(Command::Disconnect(server.id.clone()), After::Go(Screen::Settings));
    buttons.push(vec![if model.expanded {
        other("Yes, disconnect", sure).busy(model.busy)
    } else {
        other("Disconnect", Message::Expand)
    }]);
    Page {
        title: server.name.clone(),
        content,
        space: Space::Tight,
        buttons,
        ..Page::default()
    }
}

/// Only worth a word if there are several
fn on_server<'a>(model: &'a Model, id: &str) -> Option<&'a str> {
    let several = model.state.servers.len() > 1;
    model
        .server_by(id)
        .filter(|_| several)
        .map(|server| server.name.as_str())
}

fn silent(links: &Links) -> impl Iterator<Item = Part> {
    links
        .problems
        .iter()
        .map(|(name, problem)| bad(format!("{name}: {problem}")))
}

pub fn links(model: &Model) -> Page {
    let Some(links) = &model.state.links else {
        return Page {
            title: "My links".into(),
            note: "One moment".into(),
            ..Page::default()
        };
    };
    let works = |link: &&MyLink| matches!(link.life, Life::Ready | Life::Uploading(_));
    let working = links.links.iter().filter(works).count();
    let rows = links.links.iter().filter(|link| link.life != Life::Over).map(|link| {
        let detail = match (&link.life, on_server(model, &link.server)) {
            (Life::Ready, Some(server)) => format!("{}, {server}", end(link)),
            (Life::Ready, None) => format!("{}, {}", end(link), times(link.downloads).to_lowercase()),
            _ => end(link),
        };
        let row = Row::new(&*link.name, detail).key(format!("{} {}", link.server, link.id));
        let row = row.symbol(if link.from.is_some() { DOWN } else { LINK });
        row.next(go(Screen::MyLink(link.server.clone(), link.id.clone())))
    });
    let rows: Vec<Row> = rows.collect();
    let mut content: Vec<Part> = silent(links).collect();
    content.push(if rows.is_empty() {
        note("Choose files and \"Get a link\". The links that work appear here.")
    } else {
        Part::Group(rows)
    });
    Page {
        title: "My links".into(),
        note: if links.links.is_empty() {
            String::new()
        } else {
            count(working, "link works", "links work")
        },
        content,
        space: Space::Tight,
        ..Page::default()
    }
}

fn found<'a>(model: &'a Model, server: &str, id: &str) -> Option<&'a MyLink> {
    let links = &model.state.links.as_ref()?.links;
    links.iter().find(|link| link.server == *server && link.id == *id)
}

pub fn my_link(model: &Model, server: &str, id: &str) -> Page {
    let Some(link) = found(model, server, id) else {
        let words = if model.state.links.is_some() {
            "This link is not in the list any more."
        } else {
            "One moment"
        };
        return only("Link", words);
    };
    let works = matches!(link.life, Life::Ready | Life::Uploading(_));
    let whole = !link.encrypted || link.url.contains('#');
    let change = |what| {
        let (server, link) = (server.to_owned(), id.to_owned());
        Message::Do(Command::Change { server, link, what }, After::Say("Done"))
    };
    let mut content = Vec::new();
    if works && whole {
        content.push(address_part(&link.url, Message::Copy(link.url.clone())));
    } else if works {
        content.push(note(
            "The whole link is only where it was made, because the server does not know its key.",
        ));
    }
    let title = if link.life == Life::Ready { "Works" } else { "State" };
    let mut rows = vec![Row::new(title, end(link)).key("state").symbol(CLOCK)];
    if let Some(opens) = link.opens {
        rows.push(Row::new("Opens", until(opens)).symbol("calendar"));
    }
    rows.push(Row::new("Downloads", times(link.downloads)).symbol(DOWN));
    if link.encrypted {
        rows.push(Row::new("End-to-end encrypted", "Only the link has the key").symbol("lock.shield"));
    }
    if link.password {
        rows.push(Row::new("Password", "Visitors have to enter it").symbol("key"));
    }
    if let Some(from) = &link.from {
        rows.push(Row::new("Received from", &**from).symbol("person"));
    }
    if let Some(name) = on_server(model, server) {
        rows.push(Row::new("Server", name).symbol("server.rack"));
    }
    content.push(Part::Group(rows));
    if let Some(server) = model.server_by(server) {
        let page = format!("{}/links/{id}", server.address.trim_end_matches('/'));
        content.push(crate::page::link("More on the website", Message::Browse(page)));
    }
    let mut buttons = Vec::new();
    if works {
        if whole {
            buttons.push(vec![main("Copy link", Message::Copy(link.url.clone()))]);
        }
        let extend = go(Screen::Extend(server.to_owned(), id.to_owned()));
        buttons.push(vec![
            other("Change the end", extend).on(link.life == Life::Ready),
            other("Withdraw", change(Change::Withdraw)).on(!model.busy),
        ]);
    } else if matches!(link.life, Life::Withdrawn(Some(_))) {
        buttons.push(vec![main("Bring it back", change(Change::Restore)).busy(model.busy)]);
    }
    Page {
        title: link.name.clone(),
        note: format!("{}, {}", files(link.files), size(link.bytes)),
        content,
        space: Space::Tight,
        buttons,
        ..Page::default()
    }
}

pub fn extend(model: &Model, server: &str, id: &str) -> Page {
    let (content, fine) = lifetime(model, "From now on it works for", "The files stay as long as the link.");
    Page {
        title: "Change the end".into(),
        note: found(model, server, id).map(end).unwrap_or_default(),
        content,
        buttons: vec![vec![main("Save", Message::Enter).on(fine).busy(model.busy)]],
        ..Page::default()
    }
}

pub fn inboxes(model: &Model) -> Page {
    let mut content = Vec::new();
    if let Some(links) = &model.state.links {
        content.extend(silent(links));
        let rows = links.inboxes.iter().map(|inbox| {
            let used = count(inbox.uploads as usize, "delivery", "deliveries");
            let detail = match (on_server(model, &inbox.server), inbox.expires) {
                (Some(server), _) => format!("{used}, {server}"),
                (None, Some(end)) => format!("{used}, open until {}", until(end)),
                (None, None) => used,
            };
            let row = Row::new(&*inbox.title, detail).key(format!("{} {}", inbox.server, inbox.id));
            row.symbol(DOWN)
                .next(go(Screen::Inbox(inbox.server.clone(), inbox.id.clone())))
        });
        let rows: Vec<Row> = rows.collect();
        if !rows.is_empty() {
            content.push(Part::Group(rows));
        }
        content.push(note(
            "Whoever has such a link can send you files, also through the internet. They arrive on this computer by \
             themselves. If it is off, they wait on the server.",
        ));
    }
    Page {
        title: "Receive files".into(),
        note: "From phones and from people without Bulkferry".into(),
        content,
        space: Space::Tight,
        buttons: vec![vec![main("New link", go(Screen::NewInbox))]],
        ..Page::default()
    }
}

pub fn new_inbox(model: &Model) -> Page {
    let mut content = vec![
        field(model, "What is it for?", "Photos from the trip"),
        note("Visitors see it, and the files go into a folder with this name."),
    ];
    content.extend(which_server(model));
    let (parts, fine) = lifetime(model, "Takes files for", "You can close it at any time.");
    content.extend(parts);
    let ready = fine && !model.field.trim().is_empty();
    Page {
        title: "New link".into(),
        content,
        buttons: vec![vec![main("Create link", Message::Enter).on(ready).busy(model.busy)]],
        ..Page::default()
    }
}

pub fn inbox(model: &Model, server: &str, id: &str) -> Page {
    let links = model.state.links.as_ref();
    let same = |inbox: &&bf_ipc::Inbox| inbox.server == *server && inbox.id == *id;
    let Some(inbox) = links.and_then(|links| links.inboxes.iter().find(same)) else {
        // A new one appears in the list a moment later.
        let closed = model.settled && links.is_some();
        return only("Link", if closed { "This link is closed." } else { "One moment" });
    };
    let used = match inbox.uploads {
        0 => "Nothing has come yet".into(),
        number => format!("Used {}", count(number as usize, "time", "times")),
    };
    let open = match inbox.expires {
        None => "Open until you close it".into(),
        Some(end) => format!("Open until {}", until(end)),
    };
    let close = Command::CloseInbox {
        server: server.to_owned(),
        inbox: id.to_owned(),
    };
    Page {
        title: inbox.title.clone(),
        content: vec![
            Part::Qr {
                text: inbox.url.clone(),
                side: 180.0,
            },
            centred("Scan it with a phone, or send the link to somebody. The files come here by themselves."),
            address_part(&inbox.url, Message::Copy(inbox.url.clone())),
            toned(format!("{used}. {open}"), Tone::Small),
        ],
        space: Space::Tight,
        buttons: vec![
            vec![main("Copy link", Message::Copy(inbox.url.clone()))],
            vec![if model.expanded {
                other("Yes, close it", Message::Do(close, After::Go(Screen::Inboxes))).busy(model.busy)
            } else {
                other("Close this link", Message::Expand)
            }],
        ],
        ..Page::default()
    }
}
