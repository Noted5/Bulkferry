//! What the pages say and what happens on them, without macOS

use crate::model::{After, Effect, Message, Model, Pick, Screen};
use crate::page::*;
use crate::samples::{all, state};
use crate::screens::page;
use bf_core::settings::Existing;
use bf_ipc::{Change, Command, Place, Push, Show, Stage, State};
use std::path::PathBuf;

fn open(state: State) -> Model {
    let mut model = Model::new(state, Show::Home, Place::Centre);
    model.effects();
    model
}

/// What the agent is asked, without what is only about this window
fn asked(model: &mut Model) -> Vec<Command> {
    let quiet = |command: &Command| matches!(command, Command::Viewing(_) | Command::Shown | Command::Links(_));
    let commands = model.effects().into_iter().filter_map(|effect| match effect {
        Effect::Ask(command, ..) => Some(command),
        _ => None,
    });
    commands.filter(|command| !quiet(command)).collect()
}

fn news(model: &mut Model, change: impl FnOnce(&mut State)) {
    let mut state = model.state.clone();
    change(&mut state);
    model.update(Message::Push(Box::new(Push::State(Box::new(state)))));
}

fn answer(model: &mut Model, after: After, result: Result<Option<&str>, &str>) {
    let result = result.map(|id| id.map(str::to_owned)).map_err(str::to_owned);
    model.update(Message::Answer(after, model.screen.clone(), result));
}

fn press(model: &mut Model, label: &str) {
    let page = page(model);
    let button = page.buttons.iter().flatten().find(|button| button.label == label);
    let button = button.unwrap_or_else(|| panic!("no {label} in {:?}", page.buttons));
    assert!(button.on && !button.busy, "{label} cannot be pressed");
    model.update(button.does.clone());
}

fn here(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(name)
}

#[test]
fn every_page_has_a_title_and_a_way_out() {
    for (name, model) in all() {
        let page = page(&model);
        assert!(!page.title.is_empty(), "{name}");
        let out = page.back || !page.buttons.is_empty();
        assert!(out, "{name} is a dead end");
        let keys = page.buttons.iter().flatten().filter(|button| button.key).count();
        assert!(keys <= 1, "{name}: the return key can only press one button");
        assert!(page.buttons.iter().all(|row| (1..=2).contains(&row.len())), "{name}");
        for part in &page.content {
            let rows: &[Row] = match part {
                Part::Group(rows) | Part::Tree(rows) => rows,
                _ => &[],
            };
            assert!(
                !matches!(part, Part::Group(rows) if rows.is_empty()),
                "{name} has an empty list"
            );
            let mut names: Vec<&str> = rows.iter().map(|row| row.key.as_str()).collect();
            names.sort_unstable();
            names.dedup();
            assert_eq!(names.len(), rows.len(), "{name}: rows with the same key");
            // Whoever does not see the symbol has to hear what it does.
            for row in rows {
                if let Tail::Symbol(_, tool) = &row.tail {
                    assert!(!tool.name.is_empty(), "{name}");
                }
            }
        }
    }
}

#[test]
fn files_go_to_somebody_nearby() {
    let mut model = open(state());
    model.update(Message::Pick(Pick::Files));
    assert_eq!(model.effects(), [Effect::Pick(Pick::Files)]);
    let files = vec![here("Cargo.toml"), here("src"), here("nothing")];
    model.update(Message::Picked(Pick::Files, files.clone()));
    assert_eq!((&model.screen, model.items.len()), (&Screen::Send, 2));
    assert_eq!(model.notice.as_deref(), Some("nothing cannot be read"));
    assert!(model.effects().contains(&Effect::Measure(here("src"))));
    assert!(page(&model).note.ends_with("still counting"));
    model.update(Message::Measured(here("src"), 500, 3));
    model.update(Message::Choose(Chooses::Zip, 1));
    press(&mut model, "Send to someone nearby");
    let rows = page(&model).content;
    let Part::Group(people) = &rows[0] else {
        panic!("{rows:?}")
    };
    model.update(people[0].does.clone().unwrap());
    let send = Command::Send {
        to: vec!["wendy".into()],
        paths: files[..2].to_vec(),
        zip: true,
    };
    assert_eq!(asked(&mut model), [send]);
    // A second click while the first one is at work sends nothing twice.
    model.update(people[0].does.clone().unwrap());
    assert_eq!(asked(&mut model), []);
    answer(&mut model, After::Sent, Ok(Some("running")));
    assert_eq!(model.screen, Screen::Transfer("running".into()));
    assert!(model.items.is_empty());
}

#[test]
fn an_offer_is_answered() {
    let mut model = open(state());
    model.update(Message::Push(Box::new(Push::Show(
        Show::Offer("offer".into()),
        Place::Quiet,
    ))));
    assert!(model.on_top && model.unasked);
    assert!(model.effects().contains(&Effect::Front(Place::Quiet)));
    let accept = page(&model).buttons[0][0].clone();
    assert!(
        !accept.key,
        "nobody presses this by accident while typing somewhere else"
    );
    // Without the first file, and the others take the place of old ones
    model.update(Message::Want(vec![0], false));
    model.update(Message::Choose(Chooses::Replace, 1));
    press(&mut model, "Accept");
    let accept = Command::Accept {
        offer: "offer".into(),
        files: Some(vec![1, 2]),
        replace: Some(true),
    };
    assert_eq!(asked(&mut model), [accept]);
    assert!(!model.on_top);
    // The offer leaves the list before the answer comes. That is no news.
    news(&mut model, |state| state.offers.clear());
    assert_eq!((&model.screen, &model.notice), (&Screen::Offer("offer".into()), &None));
    answer(&mut model, After::Go(Screen::Transfer("offer".into())), Ok(None));
    assert_eq!(page(&model).title, "Getting ready");
}

#[test]
fn an_offer_that_is_taken_back_leads_to_what_was_before() {
    let mut model = open(state());
    model.update(Message::Go(Screen::Write));
    model.update(Message::Typed(Typed::Field, "Half a sen".into()));
    model.update(Message::Push(Box::new(Push::Show(
        Show::Offer("offer".into()),
        Place::Quiet,
    ))));
    news(&mut model, |state| state.offers.clear());
    assert_eq!((&model.screen, model.field.as_str()), (&Screen::Write, "Half a sen"));
    assert!(model.notice.as_ref().unwrap().starts_with("The offer is gone"));
}

#[test]
fn an_offer_without_room_cannot_be_accepted() {
    let mut full = state();
    full.offers[0].free = Some(10);
    full.settings.existing = Existing::KeepBoth;
    let mut model = open(full);
    model.update(Message::Go(Screen::Offer("offer".into())));
    let shown = page(&model);
    assert!(!shown.buttons[0][0].on);
    assert!(
        shown
            .content
            .iter()
            .any(|part| matches!(part, Part::Note { words, .. } if words.contains("Both are kept")))
    );
}

#[test]
fn a_link_has_a_password_and_an_end() {
    let mut model = open(state());
    model.update(Message::Dropped(vec![here("Cargo.toml")]));
    press(&mut model, "Get a link");
    model.update(Message::Lock(true));
    model.update(Message::Typed(Typed::Field, " blue house ".into()));
    model.update(Message::Choose(Chooses::Lifetime, 4));
    model.update(Message::Typed(Typed::Days, "soon".into()));
    assert!(!page(&model).buttons[0][0].on);
    model.update(Message::Typed(Typed::Days, "2".into()));
    model.effects();
    press(&mut model, "Create link");
    let asked = asked(&mut model);
    let [
        Command::Share {
            server,
            password,
            lifetime,
            encrypt,
            ..
        },
    ] = asked.as_slice()
    else {
        panic!("{asked:?}");
    };
    assert_eq!((server.as_str(), password.as_deref()), ("home", Some("blue house")));
    assert_eq!((*lifetime, *encrypt), (Some(172_800_000), false));
    answer(&mut model, After::Sent, Err("The server does not answer"));
    assert_eq!((&model.screen, model.busy), (&Screen::Link, false));
    assert_eq!(model.notice.as_deref(), Some("The server does not answer"));
    assert_eq!(model.items.len(), 1, "another try needs them");
}

#[test]
fn a_server_is_connected_with_what_the_website_shows() {
    let mut alone = state();
    alone.servers.clear();
    let mut model = open(alone);
    model.update(Message::Dropped(vec![here("Cargo.toml")]));
    press(&mut model, "Connect a server");
    model.update(Message::Typed(
        Typed::Field,
        "https://share.example.com abcde-fghij".into(),
    ));
    model.effects();
    model.update(Message::Enter);
    let connect = Command::Connect {
        address: "https://share.example.com".into(),
        code: "abcde-fghij".into(),
        instead: None,
    };
    assert_eq!(asked(&mut model), [connect]);
    answer(&mut model, After::Connected, Ok(Some("home")));
    assert_eq!(model.screen, Screen::Link, "files are waiting for it");
}

#[test]
fn back_leads_where_it_came_from() {
    let mut model = open(state());
    for screen in [Screen::Settings, Screen::Receiving, Screen::Kinds] {
        model.update(Message::Go(screen));
    }
    for expected in [Screen::Receiving, Screen::Settings, Screen::Home, Screen::Home] {
        model.update(Message::Back);
        assert_eq!(model.screen, expected);
    }
    // The page for phones closes with its code.
    model.update(Message::Go(Screen::Guest));
    model.effects();
    model.update(Message::Back);
    assert_eq!(asked(&mut model), [Command::Invite(None)]);
}

#[test]
fn settings_are_saved() {
    let mut model = open(state());
    model.update(Message::Go(Screen::Sending));
    model.effects();
    model.update(Message::Choose(Chooses::Limit, 2));
    let saved = |model: &mut Model| match asked(model).as_slice() {
        [Command::Save(settings)] => settings.clone(),
        other => panic!("{other:?}"),
    };
    assert_eq!(saved(&mut model).speed_limit, Some(10_000_000));
    model.update(Message::Choose(Chooses::Limit, 4));
    model.update(Message::Typed(Typed::Limit, "7,5".into()));
    assert_eq!(model.effects(), [Effect::Later(Message::SaveLimit, 900)]);
    model.update(Message::SaveLimit);
    assert_eq!(saved(&mut model).speed_limit, Some(7_500_000));
    model.update(Message::Typed(Typed::Limit, "fast".into()));
    model.effects();
    model.update(Message::SaveLimit);
    assert_eq!(asked(&mut model), []);
    assert!(model.notice.is_some());
    // A name of an own folder, and back to none
    model.update(Message::Go(Screen::Kinds));
    let own = Pick::Own(crate::model::Own::Kind(bf_core::kind::Kind::Picture));
    model.update(Message::Picked(own, vec!["/Users/alex/Pictures".into()]));
    assert_eq!(saved(&mut model).kind_folders.len(), 1);
}

#[test]
fn a_link_is_withdrawn_and_comes_back() {
    let mut model = open(state());
    model.update(Message::Go(Screen::MyLink("home".into(), "a".into())));
    model.effects();
    press(&mut model, "Withdraw");
    let change = Command::Change {
        server: "home".into(),
        link: "a".into(),
        what: Change::Withdraw,
    };
    assert_eq!(asked(&mut model), [change]);
    answer(&mut model, After::Say("Done"), Ok(None));
    model.update(Message::Go(Screen::MyLink("home".into(), "b".into())));
    press(&mut model, "Bring it back");
}

#[test]
fn the_end_of_an_upload_says_that_the_link_is_copied() {
    let mut running = state();
    let link = running
        .transfers
        .iter_mut()
        .find(|transfer| transfer.id == "link")
        .unwrap();
    link.stage = Stage::Running;
    let mut model = open(running);
    model.update(Message::Go(Screen::Transfer("link".into())));
    assert_eq!(page(&model).buttons[0][0].label, "Copy link now");
    news(&mut model, |state| {
        state.transfers.iter_mut().find(|one| one.id == "link").unwrap().stage = Stage::Done;
    });
    assert_eq!(
        model.notice.as_deref(),
        Some("The link is copied. Paste it wherever you want")
    );
    assert_eq!(page(&model).title, "Your link is ready");
}

#[test]
fn what_nobody_sees_is_announced() {
    let mut model = open(state());
    model.update(Message::Go(Screen::Transfer("running".into())));
    let viewing = |model: &mut Model| {
        let effects = model.effects();
        effects.into_iter().find_map(|effect| match effect {
            Effect::Ask(Command::Viewing(what), ..) => Some(what),
            _ => None,
        })
    };
    assert_eq!(viewing(&mut model), Some(Some("running".into())));
    model.update(Message::Seen(false));
    assert_eq!(viewing(&mut model), Some(None));
}
