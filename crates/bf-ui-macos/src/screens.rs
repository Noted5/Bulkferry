//! The pages for sending and receiving

use crate::model::{After, Item, Message, Model, Pick, Screen};
use crate::page::*;
use bf_core::devices::Trust;
use bf_core::history::{CANCELLED, Direction, Entry};
use bf_core::kind::Kind;
use bf_core::settings::Existing;
use bf_core::text::{count, files, size, time_left, until, when};
use bf_ipc::words::{about, past_names, past_title, share, state_words, system_name, transfer_title};
use bf_ipc::{Command, File, Person, Stage, Transfer, Update, Way, tree};

pub const UP: &str = "arrow.up";
pub const DOWN: &str = "arrow.down";
pub const CLOCK: &str = "clock";
pub const FOLDER: &str = "folder";
pub const LINK: &str = "link";
/// Deeper folders do not move further to the right, or there would be no room for names.
const DEEPEST: usize = 4;

pub fn page(model: &Model) -> Page {
    let mut page = match &model.screen {
        Screen::Welcome => welcome(model),
        Screen::Home => home(model),
        Screen::Send => send(model),
        Screen::Nearby => nearby(model),
        Screen::Address => address(model),
        Screen::Write => write(model),
        Screen::Guest => guest(model),
        Screen::History => history(model),
        Screen::Past(index) => past(model, *index),
        Screen::Offer(_) => offer(model),
        Screen::Transfer(_) => transfer(model),
        Screen::Files(_) => all_files(model),
        Screen::Text(id) => text(model, id),
        Screen::Link => crate::links::new_link(model),
        Screen::Servers => crate::links::servers(model),
        Screen::Server(id) => crate::links::server(model, id),
        Screen::Connect(_) => crate::links::connect(model),
        Screen::Links => crate::links::links(model),
        Screen::MyLink(server, id) => crate::links::my_link(model, server, id),
        Screen::Extend(server, id) => crate::links::extend(model, server, id),
        Screen::Inboxes => crate::links::inboxes(model),
        Screen::NewInbox => crate::links::new_inbox(model),
        Screen::Inbox(server, id) => crate::links::inbox(model, server, id),
        _ => crate::settings::page(model),
    };
    page.back = model.back().is_some();
    page
}

pub fn go(screen: Screen) -> Message {
    Message::Go(screen)
}
pub fn does(command: Command) -> Message {
    Message::Do(command, After::Nothing)
}

/// A page with one sentence
pub fn only(title: &str, words: &str) -> Page {
    Page {
        title: title.into(),
        content: vec![note(words)],
        ..Page::default()
    }
}

pub fn symbol(kind: Kind) -> &'static str {
    match kind {
        Kind::Folder => "folder.fill",
        Kind::Picture => "photo",
        Kind::Video => "film",
        Kind::Audio => "music.note",
        Kind::Document => "doc.text",
        Kind::Archive => "archivebox",
        Kind::Program => "app",
        Kind::Other => "doc",
    }
}

fn welcome(model: &Model) -> Page {
    let start = if model.field.trim().is_empty() {
        "Stay anonymous"
    } else {
        "Start"
    };
    Page {
        title: "Welcome".into(),
        note: "Send files straight to people nearby".into(),
        content: vec![
            field(model, "Your name", ""),
            note("People nearby see this name when you send them something. You can change it at any time."),
            note(
                "macOS may ask next if Bulkferry can find devices on your network and send notifications. Choose Allow, \
                 so that others can send you files. They always need your permission first.",
            ),
            note("In the Finder, right-click files and choose Bulkferry. It may be under Quick Actions or Services."),
        ],
        buttons: vec![vec![main(start, Message::Enter).busy(model.busy)]],
        ..Page::default()
    }
}

/// The first text field of a page
pub fn field(model: &Model, name: &str, hint: &str) -> Part {
    Part::Field {
        name: name.into(),
        value: model.field.clone(),
        hint: hint.into(),
        typed: Typed::Field,
        first: true,
    }
}

fn home(model: &Model) -> Page {
    let state = &model.state;
    // What waits or runs comes first, then people, then what is over.
    let mut now = Vec::new();
    for offer in &state.offers {
        let title = format!("{} wants to send you files", offer.from.name);
        let row = Row::new(title, files(offer.count)).key(&*offer.id).symbol(DOWN);
        now.push(row.next(go(Screen::Offer(offer.id.clone()))));
    }
    if let Some(guest) = &state.guest {
        let detail = match &guest.browser {
            Some(browser) => format!("{browser} is connected"),
            None => "Waiting for a phone".into(),
        };
        let row = Row::new("The page for phones is open", detail).key("guest");
        now.push(row.symbol("qrcode").next(go(Screen::Guest)));
    }
    if let Update::Found(version) = &state.update {
        let row = Row::new(
            format!("Bulkferry {version} is available"),
            "Installed in a few seconds",
        )
        .key("update");
        now.push(row.symbol("arrow.triangle.2.circlepath").next(go(Screen::General)));
    }
    let (over, running): (Vec<_>, Vec<_>) = state.transfers.iter().rev().partition(|one| one.stage.is_over());
    now.extend(running.into_iter().map(transfer_row));
    let mut before: Vec<Row> = over.into_iter().take(3).map(transfer_row).collect();
    before.extend(state.texts.iter().rev().take(3).map(|text| {
        let first = text.body.lines().next().unwrap_or_default();
        let row = Row::new(format!("Text from {}", text.from.name), first).key(&*text.id);
        row.symbol("text.alignleft").next(go(Screen::Text(text.id.clone())))
    }));

    let servers = &state.servers;
    let empty = now.is_empty() && before.is_empty() && state.nearby.is_empty();
    let height = match (empty, servers.is_empty()) {
        (true, _) => 168.0,
        (false, true) => 132.0,
        (false, false) => 96.0,
    };
    let mut content = vec![Part::Drop {
        over: model.hover,
        height,
    }];
    if !now.is_empty() {
        content.push(Part::Group(now));
    }
    if !state.nearby.is_empty() {
        content.push(Part::People(state.nearby.iter().take(5).cloned().collect()));
    } else if state.online {
        content.push(centred("Nobody nearby yet. Open Bulkferry on the other device"));
    }
    let tile = |symbol, label, does| Tile { symbol, label, does };
    content.push(Part::Tiles(vec![
        tile("text.alignleft", "Text", go(Screen::Write)),
        tile("qrcode", "QR code", Message::Invite),
        tile(CLOCK, "History", go(Screen::History)),
    ]));
    if !servers.is_empty() {
        content.push(Part::Tiles(vec![
            tile(LINK, "My links", go(Screen::Links)),
            tile(DOWN, "Receive files", go(Screen::Inboxes)),
        ]));
    }
    if !before.is_empty() {
        content.push(Part::Group(before));
    }

    let mut words = match &state.problem {
        Some(problem) => problem.clone(),
        None if state.online => format!("Online as {}", state.settings.shown_name()),
        None => "Offline. Others cannot send you files".into(),
    };
    let gone = servers.iter().find(|server| matches!(server.way, Way::Lost(_)));
    let connected = match (gone, servers.as_slice()) {
        (Some(gone), _) => Some(format!("{} is not reachable", gone.name)),
        (None, []) => None,
        (None, [one]) => Some(format!("Connected to {}", one.name)),
        (None, many) => Some(format!("Connected to {} servers", many.len())),
    };
    if let Some(connected) = connected {
        words = format!("{words}\n{connected}");
    }
    Page {
        title: "Share files".into(),
        note: words,
        gear: true,
        content,
        buttons: vec![vec![
            main("Choose files", Message::Pick(Pick::Files)),
            other("Choose folder", Message::Pick(Pick::Folders)),
        ]],
        ..Page::default()
    }
}

fn transfer_row(transfer: &Transfer) -> Row {
    let title = transfer_title(transfer);
    let detail = match &transfer.stage {
        Stage::Done if transfer.failed.is_empty() => {
            format!("{}, {}", files(transfer.count), size(transfer.total))
        }
        Stage::Done => format!("{} missing", files(transfer.failed.len())),
        Stage::Running => String::new(),
        _ => state_words(transfer),
    };
    let row = Row::new(&*title, detail).key(&*transfer.id);
    let row = row.symbol(if transfer.receiving { DOWN } else { UP });
    let row = row.next(go(Screen::Transfer(transfer.id.clone())));
    if transfer.stage != Stage::Running {
        return row;
    }
    let done = format!("{title}, {} of {}", size(transfer.bytes), size(transfer.total));
    Row {
        bar: Some(share(transfer)),
        ..row.spoken(done)
    }
}

fn send(model: &Model) -> Page {
    let detail = |item: &Item| match item.size {
        None => "Folder, counting".into(),
        Some(bytes) if item.kind == Kind::Folder => format!("{}, {}", files(item.files), size(bytes)),
        Some(bytes) => format!("{}, {}", item.kind.word(), size(bytes)),
    };
    let rows = model.items.iter().enumerate().map(|(index, item)| {
        let remove = tool("", &format!("Remove {}", item.name), Message::Remove(index));
        let row = Row::new(&*item.name, detail(item)).key(item.path.to_string_lossy());
        row.symbol(symbol(item.kind)).tail(Tail::Symbol("xmark", remove))
    });
    let mut content = vec![Part::Group(rows.collect())];
    if model.can_zip() {
        content.push(Part::Choice {
            name: "How the files are sent".into(),
            options: vec!["As is".into(), "Zip".into()],
            chosen: model.zip.into(),
            chooses: Chooses::Zip,
        });
        content.push(centred(if model.zip {
            "Everything arrives as one zip file"
        } else {
            "Files and folders arrive just as they are"
        }));
    }
    let total: u64 = model.items.iter().filter_map(|item| item.size).sum();
    let counting = model.items.iter().any(|item| item.size.is_none());
    let to = model.to.as_ref();
    let person = to.and_then(|to| model.state.nearby.iter().find(|person| person.id == *to));
    let first = match person {
        Some(person) => main(
            format!("Send to {}", person.name),
            send_to(model, vec![person.id.clone()]),
        )
        .busy(model.busy),
        None => main("Send to someone nearby", go(Screen::Nearby)),
    };
    let link = if model.state.servers.is_empty() {
        other("Connect a server", go(Screen::Connect(None)))
    } else {
        other("Get a link", go(Screen::Link))
    };
    Page {
        title: format!("Share {}", count(model.items.len(), "item", "items")),
        note: if counting {
            format!("{} so far, still counting", size(total))
        } else {
            format!("{} in total", size(total))
        },
        content,
        buttons: vec![
            vec![first],
            vec![link.on(!model.busy), other("Add files", Message::Pick(Pick::Files))],
        ],
        ..Page::default()
    }
}

/// The files or the text, to everybody in the list
fn send_to(model: &Model, to: Vec<String>) -> Message {
    match &model.words {
        Some(body) => Message::Do(Command::Text { to, body: body.clone() }, After::Told),
        None => {
            let paths = model.items.iter().map(|item| item.path.clone()).collect();
            let zip = model.zip && model.can_zip();
            Message::Do(Command::Send { to, paths, zip }, After::Sent)
        }
    }
}

fn nearby(model: &Model) -> Page {
    let state = &model.state;
    let entry = |person: &Person, detail: String| {
        let row = Row::new(&*person.name, &*detail).key(&*person.id).face(person, 34.0);
        match &model.several {
            Some(several) => Row {
                check: Some(several.contains(&person.id)),
                ..row.does(Message::Person(person.id.clone()))
            },
            None => {
                let words = format!("Send to {}, {detail}", person.name);
                row.next(send_to(model, vec![person.id.clone()])).spoken(words)
            }
        }
    };
    let mut content = Vec::new();
    // Files can wait for a device. A text would be old news by then.
    let away: Vec<Row> = state
        .devices
        .iter()
        .filter(|known| model.words.is_none() && !known.near && known.trust != Trust::Blocked)
        .take(20)
        .map(|known| {
            let person = Person {
                id: known.id.clone(),
                name: known.name.clone(),
                ..Person::default()
            };
            let detail = if known.wakes {
                "Is woken up. The files wait until then"
            } else {
                "The files wait until it is there"
            };
            entry(&person, detail.into())
        })
        .collect();
    if state.nearby.is_empty() {
        content.push(Part::Sign {
            symbol: "wifi",
            breathes: true,
        });
        content.push(toned("Looking for devices", Tone::Strong));
        content.push(centred(
            "Open Bulkferry on the other computer and check that it is online. Both have to be in the same network.",
        ));
    } else {
        content.push(Part::Group(
            state.nearby.iter().map(|person| entry(person, about(person))).collect(),
        ));
    }
    let all = state.nearby.len() + away.len();
    if !away.is_empty() {
        content.push(label("Not here right now"));
        content.push(Part::Group(away));
    }
    if all > 1 {
        let words = if model.several.is_some() {
            "Send to one person"
        } else {
            "Send to several people"
        };
        content.push(link(words, Message::Several));
    }
    let mut buttons = Vec::new();
    if let Some(several) = &model.several {
        let words = match several.len() {
            0 => "Choose who gets it".into(),
            number => format!("Send to {}", count(number, "person", "people")),
        };
        let button = main(words, send_to(model, several.clone()));
        buttons.push(vec![button.on(!several.is_empty()).busy(model.busy)]);
    }
    let mut last = vec![other("Enter an address", go(Screen::Address))];
    if model.words.is_none() {
        last.push(other("QR code for a phone", Message::Invite).on(!model.busy));
    }
    buttons.push(last);
    Page {
        title: "Who gets it?".into(),
        note: "People with Bulkferry on this network".into(),
        content,
        space: Space::Tight,
        buttons,
        ..Page::default()
    }
}

fn address(model: &Model) -> Page {
    let own = match model.state.addresses.as_slice() {
        [] => String::new(),
        own => format!(" Yours is {}", own.join(" or ")),
    };
    let find = main("Find device", Message::Enter);
    Page {
        title: "Enter an address".into(),
        note: "For devices that do not show up".into(),
        content: vec![
            field(model, "IP address or computer name", "192.0.2.10"),
            note(format!(
                "The other computer shows its address under Settings, General.{own}"
            )),
        ],
        buttons: vec![vec![find.on(!model.field.trim().is_empty()).busy(model.busy)]],
        ..Page::default()
    }
}

fn write(model: &Model) -> Page {
    let choose = main("Choose who gets it", Message::Words).no_key();
    Page {
        title: "Send a text".into(),
        note: "To people with Bulkferry nearby".into(),
        content: vec![
            Part::Area {
                name: "Text".into(),
                value: model.field.clone(),
            },
            note(
                "A link, a note, or anything else. The other person can read and copy it. It is not opened by itself \
                 and not kept in the history.",
            ),
        ],
        buttons: vec![
            vec![choose.on(!model.field.trim().is_empty())],
            vec![other("Paste", Message::Paste)],
        ],
        ..Page::default()
    }
}

/// Only the first phone gets in, so a used code is not shown any more.
fn guest(model: &Model) -> Page {
    let Some(guest) = &model.state.guest else {
        return only("Scan with a phone", "The page is closed.");
    };
    let state = match (guest.files, guest.downloaded) {
        (0, _) => "The phone can send you files. You accept them here first.".into(),
        (all, 0) => format!("{} can be loaded there, and files can be sent back.", files(all)),
        (all, done) => format!("{done} of {} loaded.", files(all)),
    };
    if let Some(browser) = &guest.browser {
        let new = other("New code for another phone", Message::Invite);
        return Page {
            title: format!("{browser} is connected"),
            content: vec![
                Part::Mark(End::Good),
                centred(state),
                centred("Keep this open until everything is done there."),
            ],
            space: Space::Tight,
            buttons: vec![vec![new.on(!guest.busy && !model.busy)]],
            ..Page::default()
        };
    }
    Page {
        title: "Scan with a phone".into(),
        content: vec![
            Part::Qr {
                text: guest.address.clone(),
                side: 210.0,
            },
            centred(state),
            toned(
                "For one phone in this network. The connection is not encrypted, so use it only in a network that you \
                 trust.",
                Tone::Small,
            ),
            link("Copy the link", Message::Copy(guest.address.clone())),
        ],
        space: Space::Tight,
        buttons: vec![vec![
            other("Choose files for the phone", Message::Pick(Pick::Files)).on(!model.busy),
        ]],
        ..Page::default()
    }
}

fn history(model: &Model) -> Page {
    if model.past.is_empty() {
        return only("History", "What you send and receive appears here.");
    }
    let rows = model.past.iter().take(100).enumerate().map(|(index, entry)| {
        let sent = entry.direction == Direction::Sent;
        let detail = format!(
            "{} {}, {}, {}",
            if sent { "To" } else { "From" },
            entry.device_name,
            files(entry.files),
            when(entry.time)
        );
        let failed = entry.problem.as_ref().is_some_and(|problem| problem != CANCELLED);
        let row = Row::new(past_names(entry), detail).key(format!("{} {index}", entry.time));
        let row = row.symbol(if sent { UP } else { DOWN }).alarm(failed);
        row.next(go(Screen::Past(index)))
    });
    let delete = if model.expanded {
        other("Yes, delete the list", does(Command::ClearHistory))
    } else {
        other("Delete the history", Message::Expand)
    };
    Page {
        title: "History".into(),
        note: "Kept only on this computer".into(),
        content: vec![Part::Group(rows.collect())],
        buttons: vec![vec![delete]],
        ..Page::default()
    }
}

fn past(model: &Model, index: usize) -> Page {
    let Some(entry) = model.past.get(index) else {
        return only("History", "This entry is gone.");
    };
    let mut content = Vec::new();
    content.extend(entry.problem.as_ref().map(bad));
    content.extend(
        entry
            .link
            .as_ref()
            .map(|url| address_part(url, Message::Copy(url.clone()))),
    );
    let list = entry.names.iter().enumerate().map(|(id, path)| File {
        id: id as u32,
        path: path.clone(),
        size: None,
        dir: false,
    });
    content.push(tree(&list.collect::<Vec<_>>(), entry.files, None));
    Page {
        title: past_title(entry),
        note: format!("{}, {}, {}", when(entry.time), files(entry.files), size(entry.bytes)),
        content,
        buttons: past_buttons(model, entry, index),
        ..Page::default()
    }
}

fn past_buttons(model: &Model, entry: &Entry, index: usize) -> Vec<Vec<Button>> {
    let mut buttons = Vec::new();
    if let Some(url) = &entry.link {
        buttons.push(vec![main("Copy link", Message::Copy(url.clone()))]);
    }
    if entry.sources.is_empty() {
        if let Some(folder) = &entry.folder {
            buttons.push(vec![main("Open folder", does(Command::Locate(folder.clone())))]);
        }
        return buttons;
    }
    let device: String = entry.device.chars().take(16).collect();
    if model.state.devices.iter().any(|known| known.id == device) {
        let again = Command::Send {
            to: vec![device],
            paths: entry.sources.clone(),
            zip: entry.zip,
        };
        let words = format!("Send again to {}", entry.device_name);
        buttons.push(vec![main(words, Message::Do(again, After::Sent)).busy(model.busy)]);
    }
    buttons.push(vec![other("Send to somebody else", Message::Again(index))]);
    buttons
}

/// The link itself, to see where it leads. A click copies it.
pub fn address_part(url: &str, copy: Message) -> Part {
    let short = url
        .split_once("://")
        .map_or(url, |(_, rest)| rest)
        .trim_end_matches('/');
    let row = Row::new(short, "").key("address").tail(Tail::Copy).does(copy);
    Part::Group(vec![row.spoken(format!("Copy the link {short}"))])
}

/// `all` is how many there are, because long lists come shortened. With `without`, files can be left out.
fn tree(list: &[File], all: usize, without: Option<&[u32]>) -> Part {
    let rows = tree::rows(list.iter().map(|file| (file.path.as_str(), file.dir)));
    let mut rows: Vec<Row> = rows
        .into_iter()
        .map(|row| {
            let kind = if row.folder { Kind::Folder } else { Kind::of(&row.name) };
            let bytes = if row.folder { None } else { list[row.files[0]].size };
            // The box of a folder stands for everything in it.
            let ids: Vec<u32> = row.files.iter().map(|index| list[*index].id).collect();
            let on = without.map(|without| ids.iter().all(|id| !without.contains(id)));
            let tail = bytes.map_or(Tail::None, |bytes| Tail::Words(size(bytes)));
            Row {
                check: on,
                depth: row.depth.min(DEEPEST),
                wrap: true,
                does: on.map(|on| Message::Want(ids.clone(), !on)),
                ..Row::new(&*row.name, "")
                    .key(format!("{} {} {ids:?}", row.depth, row.name))
                    .symbol(symbol(kind))
                    .tail(tail)
            }
        })
        .collect();
    if all > list.len() {
        rows.push(Row::new(
            "",
            format!("and {}", count(all - list.len(), "more file", "more files")),
        ));
    }
    Part::Tree(rows)
}

fn origin(person: &Person) -> String {
    let system = system_name(&person.os);
    match person.server {
        Some(true) => "From the server, local user".into(),
        Some(false) => "From the server, remote user".into(),
        None if person.guest => format!("From the {system} that used your code"),
        None => format!("From a {system} on your network"),
    }
}

fn advice(person: &Person) -> &'static str {
    match person {
        Person { name_taken: true, .. } => "Not the device you know by this name",
        Person { server: Some(_), .. } => "Sent on the website. Accept only if you expect this",
        Person { guest: true, .. } => "A browser. Accept only if you expect this",
        Person { known: true, .. } => "You have shared with this device before",
        _ => "New device. Accept only if you expect this",
    }
}

fn offer(model: &Model) -> Page {
    let Some(offer) = model.offer() else {
        return Page {
            title: "One moment".into(),
            ..Page::default()
        };
    };
    let choice = offer.count > 1 && offer.count == offer.files.len();
    let left: u64 = offer
        .files
        .iter()
        .filter(|file| model.without.contains(&file.id))
        .filter_map(|file| file.size)
        .sum();
    let total = offer.total.saturating_sub(left);
    let space = offer.free.is_none_or(|free| free > total);
    let room = offer
        .free
        .map(|free| format!(", {} free", size(free)))
        .unwrap_or_default();
    let folder = offer
        .folder
        .file_name()
        .unwrap_or(offer.folder.as_os_str())
        .to_string_lossy();
    let detail = if space {
        format!("{}{room}", size(total))
    } else {
        format!("Not enough space{room}")
    };
    let change = tool("Change", "Change folder", Message::Pick(Pick::Target));
    let save = Row {
        bad: !space,
        ..Row::new(format!("Save in {folder}"), detail)
            .key("folder")
            .symbol(FOLDER)
            .tool(change)
    };
    let from = Row {
        bad: offer.from.name_taken,
        ..Row::new(origin(&offer.from), advice(&offer.from))
            .key("from")
            .face(&offer.from, 44.0)
            .wrap()
    };
    let mut content = vec![
        Part::Plain(from.into()),
        tree(&offer.files, offer.count, choice.then_some(&model.without)),
        Part::Group(vec![save]),
    ];
    if offer.elsewhere > 0 {
        let many = count(
            offer.elsewhere,
            "file goes into its own folder",
            "files go into their own folders",
        );
        content.push(centred(format!("{many}, because of the type")));
    }
    let existing = model.state.settings.existing;
    if offer.taken > 0 {
        let many = count(offer.taken, "item is there already", "items are there already");
        let same = format!("{many} with the same name");
        content.push(centred(match existing {
            Existing::Replace => format!("{same} and will be replaced"),
            Existing::Ask => same,
            Existing::KeepBoth => format!("{same}. Both are kept"),
        }));
    }
    if offer.taken > 0 && existing == Existing::Ask {
        content.push(Part::Choice {
            name: "If a file is there already".into(),
            options: vec!["Keep both".into(), "Replace".into()],
            chosen: model.replace.into(),
            chooses: Chooses::Replace,
        });
    }
    let some = !choice || model.without.len() < offer.files.len();
    let accept = main("Accept", Message::Accept).on(space && some).busy(model.busy);
    let decline = Message::Do(Command::Decline(offer.id.clone()), After::Declined);
    Page {
        title: format!("{} sends you {}", offer.from.name, files(offer.count)),
        content,
        buttons: vec![
            vec![if model.unasked { accept.no_key() } else { accept }],
            vec![other("Decline", decline).on(!model.busy)],
        ],
        ..Page::default()
    }
}

fn transfer(model: &Model) -> Page {
    let Some(transfer) = model.transfer() else {
        if !model.about_to_start() {
            return only("Transfer", "This transfer is not in the list any more.");
        }
        let name = "Getting ready".to_owned();
        return Page {
            title: name.clone(),
            content: vec![Part::Bar { name, done: 0.0 }],
            ..Page::default()
        };
    };
    let title = transfer_title(transfer);
    let id = &transfer.id;
    let mut below = Vec::new();
    if !transfer.failed.is_empty() {
        below.push(label(&format!("{} missing", files(transfer.failed.len()))));
        let rows = transfer
            .failed
            .iter()
            .take(100)
            .map(|(path, reason)| Row::new(tree::name(path), &**reason).key(&**path).alarm(true).wrap());
        below.push(Part::Group(rows.collect()));
    }
    if transfer.count > 0 {
        below.push(link("Show files", go(Screen::Files(id.clone()))));
    }
    let mut page = match &transfer.stage {
        stage if stage.is_over() => ended(model, transfer),
        Stage::Waiting => Page {
            content: vec![
                Part::Sign {
                    symbol: CLOCK,
                    breathes: false,
                },
                centred(format!(
                    "The files go out as soon as {} is on the network and Bulkferry runs on both computers. Leave them \
                     where they are until then.",
                    transfer.other.name
                )),
            ],
            buttons: vec![vec![other("Do not send", does(Command::Cancel(id.clone())))]],
            ..Page::default()
        },
        _ => under_way(model, transfer),
    };
    page.title = title;
    page.space = Space::Tight;
    page.content.extend(below);
    page
}

fn ended(model: &Model, transfer: &Transfer) -> Page {
    let id = &transfer.id;
    let copy = Message::Do(Command::CopyLink(id.clone()), After::Say("Copied"));
    let done = transfer.stage == Stage::Done;
    let link = transfer.link.as_ref().filter(|_| done);
    let words = match (&transfer.stage, link) {
        (Stage::Failed(reason), _) => reason.clone(),
        (Stage::Cancelled, _) if transfer.receiving => "Unfinished files were removed".into(),
        (Stage::Cancelled, _) => "Nothing more is sent".into(),
        (_, link) => {
            let what = format!("{}, {}", files(transfer.count), size(transfer.total));
            match link.map(|link| link.expires) {
                None => what,
                Some(None) => format!("{what}. It works until you withdraw it"),
                Some(Some(end)) => format!("{what}. It works until {}", until(end)),
            }
        }
    };
    let mark = match transfer.stage {
        Stage::Done if transfer.failed.is_empty() => End::Good,
        Stage::Cancelled => End::Stopped,
        _ => End::Bad,
    };
    let mut content = vec![Part::Mark(mark), centred(words)];
    content.extend(link.map(|link| address_part(&link.url, copy.clone())));
    let mut buttons = Vec::new();
    if link.is_some() {
        buttons.push(vec![main("Copy link", copy)]);
    } else if done && transfer.receiving {
        buttons.push(vec![main("Open folder", does(Command::Reveal(id.clone())))]);
    }
    if !done && !transfer.receiving {
        buttons.push(vec![main("Try again", does(Command::Retry(id.clone())))]);
        let there = model.state.nearby.iter().any(|person| person.id == transfer.other.id);
        if matches!(transfer.stage, Stage::Failed(_)) && transfer.link.is_none() && !there {
            let words = format!("Send when {} is there", transfer.other.name);
            buttons.push(vec![other(words, does(Command::Wait(id.clone())))]);
        }
    }
    buttons.push(vec![other("Done", go(Screen::Home))]);
    Page {
        content,
        buttons,
        ..Page::default()
    }
}

fn under_way(model: &Model, transfer: &Transfer) -> Page {
    let id = &transfer.id;
    let waits = matches!(transfer.stage, Stage::Held | Stage::Queued);
    // Only the side that sends can pause, and only when it has begun.
    let pauses = !transfer.receiving && (waits || matches!(transfer.stage, Stage::Running | Stage::Paused));
    let others = model.state.transfers.iter().any(|one| {
        one.id != *id && !one.receiving && matches!(one.stage, Stage::Running | Stage::Paused | Stage::Connecting)
    });
    let after = After::Say("Copied. It works already, and shows the progress");
    let copy = Message::Do(Command::CopyLink(id.clone()), after);
    let link = transfer.link.as_ref().filter(|link| !link.url.is_empty());
    let done = share(transfer);
    let mut content = Vec::new();
    content.extend(link.map(|link| address_part(&link.url, copy.clone())));
    content.push(Part::Bar {
        name: transfer_title(transfer),
        done,
    });
    content.push(Part::Numbers(
        format!("{} of {}", size(transfer.bytes), size(transfer.total)),
        format!("{}%", (done * 100.0).floor()),
    ));
    let current = transfer.current.as_deref().map_or(" ", tree::name);
    content.push(toned(current, Tone::Small));
    if pauses && others {
        let first = Command::First(id.clone());
        let after = After::Say("The others wait until this one is through");
        content.push(crate::page::link("Send this one first", Message::Do(first, after)));
    }
    let cancel = other("Cancel", does(Command::Cancel(id.clone())));
    let mut buttons = Vec::new();
    if link.is_some() {
        buttons.push(vec![main("Copy link now", copy)]);
    }
    buttons.push(match (pauses, waits) {
        (true, true) => vec![other("Go on", does(Command::Resume(id.clone()))), cancel],
        (true, false) => vec![other("Pause", does(Command::Pause(id.clone()))), cancel],
        (false, _) => vec![cancel],
    });
    let note = match (&transfer.stage, transfer.left) {
        (Stage::Running, Some(left)) => format!("{} per second, {}", size(transfer.speed), time_left(left)),
        (Stage::Running, None) => "Just started".into(),
        _ => state_words(transfer),
    };
    Page {
        note,
        content,
        buttons,
        ..Page::default()
    }
}

fn all_files(model: &Model) -> Page {
    let Some(transfer) = model.transfer() else {
        return only("Transfer", "This transfer is not in the list any more.");
    };
    Page {
        title: "Files".into(),
        note: format!("{}, {}", files(transfer.count), size(transfer.total)),
        content: vec![tree(&transfer.files, transfer.count, None)],
        ..Page::default()
    }
}

/// Links in it are not opened and nothing is run. The person decides what to do with the text.
fn text(model: &Model, id: &str) -> Page {
    let Some(text) = model.state.texts.iter().find(|text| text.id == *id) else {
        return only("Text", "This text was removed");
    };
    let delete = Message::Do(Command::Dismiss(id.to_owned()), After::Go(Screen::Home));
    Page {
        title: format!("Text from {}", text.from.name),
        content: vec![Part::Group(vec![Row::new("", &*text.body).key("text").wrap()])],
        buttons: vec![
            vec![main("Copy", Message::Copy(text.body.clone()))],
            vec![other("Delete", delete)],
        ],
        ..Page::default()
    }
}
