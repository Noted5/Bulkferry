//! Everything about sending and receiving.

use crate::look::*;
use crate::motion::{self, Page, Turning, spring};
use crate::system::Pick;
use crate::tree;
use crate::window::{After, Click, Item, Message, Screen, Window};
use bs_core::devices::Trust;
use bs_core::history::{CANCELLED, Direction, Entry};
use bs_core::kind::Kind;
use bs_core::settings::{Existing, Shortcut};
use bs_core::text::{count, files, size, time_left, until, when};
use bs_ipc::{Command, File, Offer, Person, Server, Stage, Transfer, Update, Way};
use windows_reactor::*;

type Context = ViewContext<Window>;

pub fn system_name(os: &str) -> &str {
    match os {
        "windows" => "Windows PC",
        "macos" => "Mac",
        "linux" => "Linux PC",
        "" => "Computer",
        other => other,
    }
}

fn about(person: &Person) -> String {
    let device = system_name(&person.os);
    if person.guest {
        format!("{device}, in a browser")
    } else if person.name_taken {
        format!("{device}, not the one you know by this name")
    } else if person.known {
        device.to_owned()
    } else {
        format!("{device}, new")
    }
}

fn wide_note(note: TextBlock) -> TextBlock {
    note.horizontal_alignment(HorizontalAlignment::Center)
        .text_alignment(TextAlignment::Center)
}

impl Window {
    /// Everything around a screen.
    pub fn frame(&self, context: &Context) -> View {
        let name = text("BulkShare", 12.0, MEDIUM, self.look.quiet)
            .margin(Thickness::new(EDGE, 0.0, 0.0, 0.0))
            .is_hit_test_visible(false);
        let (arrive, still) = (self.arrive, self.look.still);
        let turning = |key: String, content: View, leaving: bool| {
            let page = Page {
                arrive,
                leaving,
                still,
                content,
            };
            keyed(key, View::component::<Turning>(page))
        };
        // Windows does not repaint a reused button when its colours change, so a new screen
        // or theme gets new controls.
        let (key, content) = (self.theme_key(), self.screen(context));
        self.shown.replace(Some((key.clone(), content.clone())));
        let old = self.leaving.clone().filter(|(old, _)| *old != key);
        let old = old.map(|(old, content)| turning(old, content, true));
        let page = Grid::new()
            .grid_row(1)
            .margin(Thickness::new(EDGE, 12.0, EDGE, EDGE))
            .keyed_children(old.into_iter().chain([turning(key, content, false)]));
        let back = context.message(Message::Back);
        let (recording, keys) = (self.recording, context.callback(Message::Keys));
        let stop = context.message(Message::Record(false));
        // Files can be dropped anywhere in the window.
        Border::new()
            .background(self.look.background)
            .drop_policy(
                DragDropPolicy::new()
                    .storage_items(DragDropAction::new(DragDropOperation::Copy).caption("Add to the selection")),
            )
            .on_drag_enter(context.callback(|_| Message::Hover(true)))
            .on_drag_leave(context.message(Message::Hover(false)))
            .on_drop(context.callback(Message::Drop))
            .on_preview_key_down(RoutedCallback::new(move |event: KeyEventInfo| {
                let escape = event.key == VirtualKey::ESCAPE;
                if recording && escape {
                    stop.call(());
                    return true;
                }
                if recording {
                    let held = |modifier| event.modifiers.contains(modifier);
                    let pressed = Shortcut {
                        control: held(InputModifiers::CONTROL),
                        alt: held(InputModifiers::ALT),
                        shift: held(InputModifiers::SHIFT),
                        key: event.key.0 as u16,
                    };
                    // Ctrl alone is only the beginning.
                    if pressed.is_allowed() {
                        keys.call(pressed);
                    }
                    return true;
                }
                if escape {
                    back.call(());
                }
                escape
            }))
            .content(Grid::new().rows([GridLength::Pixel(32.0), GridLength::STAR]).children((
                TitleBar::new(),
                name,
                page,
            )))
            .into()
    }

    /// Title with a way back, the content, and the buttons at the bottom edge.
    pub fn page(&self, context: &Context, note: &str, content: impl Into<View>, buttons: Vec<View>) -> View {
        let look = &self.look;
        let title = look.title(self.title());
        let heading: View = if note.is_empty() {
            title.into()
        } else {
            StackPanel::new().spacing(4.0).children((title, look.note(note))).into()
        };
        let head: View = match self.back() {
            Some(_) => {
                let back = look.icon_button("\u{E72B}", "Back", context.message(Message::Back));
                let mut back = back
                    .horizontal_alignment(HorizontalAlignment::Left)
                    .margin(Thickness::new(-10.0, 0.0, 0.0, 0.0));
                // Only one control can be the first. If there is something to type, it is that one.
                if !matches!(
                    self.screen,
                    Screen::Address
                        | Screen::Write
                        | Screen::Profile
                        | Screen::Device(_)
                        | Screen::Connect(_)
                        | Screen::NewInbox
                ) {
                    back = back.element_ref(&self.first);
                }
                StackPanel::new().spacing(4.0).children((back, heading)).into()
            }
            None if self.screen == Screen::Home => {
                let open = context.message(Message::Go(Screen::Settings));
                let open = look.icon_button("\u{E713}", "Settings", open);
                Grid::new()
                    .margin(Thickness::new(0.0, 8.0, 0.0, 0.0))
                    .columns([GridLength::STAR, GridLength::Auto])
                    .children((
                        heading,
                        open.grid_column(1)
                            .vertical_alignment(VerticalAlignment::Top)
                            .margin(Thickness::new(0.0, 2.0, -8.0, 0.0)),
                    ))
                    .into()
            }
            None => Border::new()
                .margin(Thickness::new(0.0, 8.0, 0.0, 0.0))
                .content(heading)
                .into(),
        };
        let mut below: Vec<View> = Vec::new();
        if let Some(notice) = &self.notice {
            let words = wide_note(look.note(notice)).automation_live_setting(AutomationLiveSetting::Assertive);
            below.push(words.into());
        }
        // Another number of buttons means other colours, and those need new controls.
        let count = buttons.len();
        let buttons = buttons.into_iter().enumerate();
        let buttons = buttons.map(|(index, button)| keyed(format!("{index} of {count}"), button));
        below.push(StackPanel::new().spacing(8.0).keyed_children(buttons).into());
        // Without anything below, the content goes down to the edge.
        let gap = if count == 0 && self.notice.is_none() { 0.0 } else { 20.0 };
        Grid::new()
            .rows([GridLength::Auto, GridLength::STAR, GridLength::Auto])
            .children((
                head,
                Border::new()
                    .grid_row(1)
                    .margin(Thickness::new(0.0, 20.0, 0.0, gap))
                    .content(content),
                StackPanel::new().grid_row(2).spacing(8.0).children(below),
            ))
            .into()
    }

    pub fn title(&self) -> String {
        match &self.screen {
            Screen::Welcome => "Welcome".into(),
            Screen::Home => "Share files".into(),
            Screen::Send => format!("Share {}", count(self.items.len(), "item", "items")),
            Screen::Nearby => "Who gets it?".into(),
            Screen::Address => "Enter an address".into(),
            Screen::Link => "Get a link".into(),
            Screen::Servers => "Servers".into(),
            Screen::Server(id) => self.server_by(id).map_or("Server".into(), |server| server.name.clone()),
            Screen::Connect(_) => "Connect a server".into(),
            Screen::Links => "My links".into(),
            Screen::MyLink(..) => self.my_link().map_or("Link".into(), |link| link.name.clone()),
            Screen::Extend(..) => "Change the end".into(),
            Screen::Inboxes => "Receive files".into(),
            Screen::NewInbox => "New link".into(),
            Screen::Inbox(..) => self.inbox().map_or("Link".into(), |inbox| inbox.title.clone()),
            Screen::Write => "Send a text".into(),
            Screen::Guest => match self.state.guest.as_ref().and_then(|guest| guest.browser.as_ref()) {
                Some(browser) => format!("{browser} is connected"),
                None => "Scan with a phone".into(),
            },
            Screen::History => "History".into(),
            Screen::Past(index) => self.past.get(*index).map_or("History".into(), past_title),
            Screen::Offer(_) => match self.offer() {
                Some(offer) => format!("{} sends you {}", offer.from.name, files(offer.count)),
                None => "One moment".into(),
            },
            Screen::Transfer(_) => match self.transfer() {
                Some(transfer) => transfer_title(transfer),
                None if self.about_to_start() => "Getting ready".into(),
                None => "Transfer".into(),
            },
            Screen::Files(_) => "Files".into(),
            Screen::Text(id) => {
                let text = self.state.texts.iter().find(|text| text.id == *id);
                text.map_or("Text".into(), |text| format!("Text from {}", text.from.name))
            }
            Screen::Settings => "Settings".into(),
            Screen::Profile => "Profile".into(),
            Screen::Receiving => "Receiving".into(),
            Screen::Kinds => "Folders by type".into(),
            Screen::Sending => "Sending".into(),
            Screen::Sounds => "Sounds".into(),
            Screen::Notifications => "Notifications".into(),
            Screen::Devices => "Known devices".into(),
            Screen::Device(id) => {
                let known = self.state.devices.iter().find(|known| known.id == *id);
                known.map_or("Device".into(), |known| known.name.clone())
            }
            Screen::General => "General".into(),
        }
    }

    fn screen(&self, context: &Context) -> View {
        match &self.screen {
            Screen::Welcome => self.welcome(context),
            Screen::Home => self.home(context),
            Screen::Send => self.send(context),
            Screen::Nearby => self.nearby(context),
            Screen::Address => self.address(context),
            Screen::Link => self.link(context),
            Screen::Servers => self.servers(context),
            Screen::Server(id) => self.server(context, id),
            Screen::Connect(_) => self.connect(context),
            Screen::Links => self.links(context),
            Screen::MyLink(..) => self.one_link(context),
            Screen::Extend(..) => self.extend(context),
            Screen::Inboxes => self.inboxes(context),
            Screen::NewInbox => self.new_inbox(context),
            Screen::Inbox(..) => self.one_inbox(context),
            Screen::Write => self.write(context),
            Screen::Guest => self.guest(context),
            Screen::History => self.history(context),
            Screen::Past(index) => self.past(context, *index),
            Screen::Offer(_) => match self.offer() {
                Some(offer) => self.incoming(context, offer),
                None => self.page(context, "", self.look.note(""), vec![]),
            },
            Screen::Files(_) => match self.transfer() {
                Some(transfer) => self.listed(context, transfer),
                None => self.page(
                    context,
                    "",
                    self.look.note("This transfer is not in the list any more."),
                    vec![],
                ),
            },
            Screen::Transfer(_) => match self.transfer() {
                Some(transfer) => self.progress(context, transfer),
                None if self.about_to_start() => self.page(context, "", self.look.bar(0.0, INNER), vec![]),
                None => self.page(
                    context,
                    "",
                    self.look.note("This transfer is not in the list any more."),
                    vec![],
                ),
            },
            Screen::Text(id) => self.text(context, id),
            _ => self.settings(context),
        }
    }

    /// Something that can appear while the page is open.
    pub fn joining(&self, content: impl Into<View>) -> View {
        let phases = if self.lively() { motion::JOIN } else { motion::HERE };
        motion::play(phases, self.look.still, content)
    }

    /// Children of this panel make room for each other.
    pub fn moving(&self, panel: StackPanel) -> StackPanel {
        if self.lively() {
            panel.children_transitions(motion::ROWS)
        } else {
            panel
        }
    }

    pub fn enter_on(&self, context: &Context, field: TextBox) -> Border {
        let enter = context.message(Message::Enter);
        Border::new()
            .on_preview_key_down(RoutedCallback::new(move |event: KeyEventInfo| {
                let pressed = event.key == VirtualKey::ENTER;
                if pressed {
                    enter.call(());
                }
                pressed
            }))
            .content(field.element_ref(&self.first))
    }

    fn welcome(&self, context: &Context) -> View {
        let look = &self.look;
        let words = context.callback(|text: std::rc::Rc<str>| Message::Field(text.to_string()));
        let field = look.field(&self.field, "Your name", "Your name", words);
        let content = StackPanel::new().spacing(20.0).children((
            StackPanel::new()
                .spacing(8.0)
                .children((look.label("Your name"), self.enter_on(context, field))),
            look.note("People nearby see this name when you send them something. You can change it at any time."),
            look.note(
                "Windows may ask next if BulkShare can use the network. Choose Allow, so that others can send \
                 you files. They always need your permission first.",
            ),
        ));
        let label = if self.field.trim().is_empty() {
            "Stay anonymous"
        } else {
            "Start"
        };
        let start = look.primary(label, context.message(Message::Enter));
        self.page(
            context,
            "Send files straight to people nearby",
            content,
            vec![start.into()],
        )
    }

    fn home(&self, context: &Context) -> View {
        let look = &self.look;
        let state = &self.state;
        // What waits or runs comes first, then people, then what is over.
        let (mut now, mut before) = (Vec::new(), Vec::new());
        for offer in &state.offers {
            let go = context.message(Message::Go(Screen::Offer(offer.id.clone())));
            let title = format!("{} wants to send you files", offer.from.name);
            now.push((
                offer.id.clone(),
                look.next("\u{E896}", &title, &files(offer.count), go).into(),
            ));
        }
        if let Some(guest) = &state.guest {
            let go = context.message(Message::Go(Screen::Guest));
            let detail = match &guest.browser {
                Some(browser) => format!("{browser} is connected"),
                None => "Waiting for a phone".into(),
            };
            let row = look.next("\u{ED14}", "The page for phones is open", &detail, go);
            now.push(("guest".to_owned(), row.into()));
        }
        if let Update::Found(version) = &state.update {
            let go = context.message(Message::Go(Screen::General));
            let title = format!("BulkShare {version} is available");
            let row = look.next("\u{E895}", &title, "Installed in a few seconds", go);
            now.push(("update".to_owned(), row.into()));
        }
        for transfer in state.transfers.iter().rev() {
            if !transfer.stage.is_over() {
                now.push((transfer.id.clone(), self.transfer_row(context, transfer)));
            } else if before.len() < 3 {
                before.push((transfer.id.clone(), self.transfer_row(context, transfer)));
            }
        }
        for words in state.texts.iter().rev().take(3) {
            let go = context.message(Message::Go(Screen::Text(words.id.clone())));
            let start = words.body.lines().next().unwrap_or_default();
            let title = format!("Text from {}", words.from.name);
            before.push((words.id.clone(), look.next("\u{E8BD}", &title, start, go).into()));
        }
        let height = if now.is_empty() && before.is_empty() && state.nearby.is_empty() {
            168.0
        } else if state.servers.is_empty() {
            132.0
        } else {
            // Everything that the servers add fits on the page.
            96.0
        };
        let mut parts: Vec<View> = vec![self.drop_area(height).into()];
        if !now.is_empty() {
            parts.push(look.list(now, self.lively()).into());
        }
        if state.online || !state.nearby.is_empty() {
            parts.push(self.people(context));
        }
        let tool = |column, glyph, label, message| -> View {
            look.tile(glyph, label, context.message(message))
                .grid_column(column)
                .into()
        };
        let mut tiles: Vec<View> = vec![
            Grid::new()
                .columns([GridLength::STAR; 3])
                .column_spacing(8.0)
                .children(vec![
                    tool(0, "\u{E8BD}", "Text", Message::Go(Screen::Write)),
                    tool(1, "\u{ED14}", "QR code", Message::Invite),
                    tool(2, "\u{E81C}", "History", Message::Go(Screen::History)),
                ])
                .into(),
        ];
        if !state.servers.is_empty() {
            let online = Grid::new()
                .columns([GridLength::STAR; 2])
                .column_spacing(8.0)
                .children(vec![
                    tool(0, "\u{E71B}", "My links", Message::Go(Screen::Links)),
                    tool(1, "\u{E896}", "Receive files", Message::Go(Screen::Inboxes)),
                ]);
            tiles.push(online.into());
        }
        parts.push(StackPanel::new().spacing(8.0).children(tiles).into());
        if !before.is_empty() {
            parts.push(look.list(before, self.lively()).into());
        }
        let pick = |what| context.message(Message::Pick(what));
        let note = match (&state.problem, state.online) {
            (Some(problem), _) => problem.clone(),
            (None, true) => format!("Online as {}", state.settings.shown_name()),
            (None, false) => "Offline. Others cannot send you files".into(),
        };
        let lost = |server: &&Server| matches!(server.way, Way::Lost(_));
        let note = match (state.servers.as_slice(), state.servers.iter().find(lost)) {
            ([], _) => note,
            (_, Some(server)) => format!("{note}\n{} is not reachable", server.name),
            ([server], None) => format!("{note}\nConnected to {}", server.name),
            (all, None) => format!("{note}\nConnected to {} servers", all.len()),
        };
        let choose = look.primary("Choose files", pick(Pick::Files)).element_ref(&self.first);
        let buttons = Grid::new()
            .columns([GridLength::STAR, GridLength::STAR])
            .column_spacing(8.0)
            .children((
                choose,
                look.secondary("Choose folder", pick(Pick::Folders)).grid_column(1),
            ));
        let content = scroll(self.moving(StackPanel::new().spacing(16.0)).children(parts));
        self.page(context, &note, content, vec![buttons.into()])
    }

    fn drop_area(&self, height: f64) -> Grid {
        let look = &self.look;
        let words = if self.hover {
            "Drop to add"
        } else {
            "Drop files or folders"
        };
        Grid::new().height(height).children((
            look.dashes(INNER, height, self.hover),
            StackPanel::new()
                .spacing(4.0)
                .vertical_alignment(VerticalAlignment::Center)
                .horizontal_alignment(HorizontalAlignment::Center)
                .children((
                    // Files above the window lift it, so everybody sees that they can be dropped.
                    spring(
                        0.0,
                        if self.hover { -8.0 } else { 0.0 },
                        look.still,
                        icon("\u{E898}", 26.0, look.accent).margin(Thickness::new(0.0, 0.0, 0.0, 8.0)),
                    ),
                    text(words, 15.0, MEDIUM, look.text).horizontal_alignment(HorizontalAlignment::Center),
                    wide_note(look.note("Anywhere in this window")),
                )),
        ))
    }

    fn people(&self, context: &Context) -> View {
        let look = &self.look;
        let people = &self.state.nearby;
        if people.is_empty() {
            return wide_note(look.note("Nobody nearby yet. Open BulkShare on the other device")).into();
        }
        let faces = people.iter().take(5).map(|person| {
            let face = StackPanel::new().spacing(6.0).children((
                look.avatar(person, 44.0)
                    .horizontal_alignment(HorizontalAlignment::Center),
                text(&person.name, 12.0, MEDIUM, look.secondary)
                    .max_width(68.0)
                    .horizontal_alignment(HorizontalAlignment::Center)
                    .text_trimming(TextTrimming::CharacterEllipsis),
            ));
            let send = context.message(Message::To(person.id.clone()));
            let name = format!("Send files to {}, {}", person.name, about(person));
            let button = look.row_button(&name, face, send).width(INNER / 5.0).height(84.0);
            keyed(person.id.clone(), self.joining(button))
        });
        let row = StackPanel::new().orientation(Orientation::Horizontal);
        StackPanel::new()
            .spacing(6.0)
            .children((
                look.label("Nearby"),
                // Five of them fill the row from edge to edge, so no highlight leaves it.
                self.moving(row).keyed_children(faces),
            ))
            .into()
    }

    fn transfer_row(&self, context: &Context, transfer: &Transfer) -> View {
        let look = &self.look;
        let glyph = if transfer.receiving { "\u{E896}" } else { "\u{E898}" };
        let title = transfer_title(transfer);
        let detail = match &transfer.stage {
            Stage::Done if transfer.failed.is_empty() => format!("{}, {}", files(transfer.count), size(transfer.total)),
            Stage::Done => format!("{} missing", files(transfer.failed.len())),
            Stage::Running => format!("{} of {}", size(transfer.bytes), size(transfer.total)),
            _ => state_words(transfer),
        };
        let go = context.message(Message::Go(Screen::Transfer(transfer.id.clone())));
        if transfer.stage != Stage::Running {
            return look.next(glyph, &title, &detail, go).into();
        }
        let middle = StackPanel::new()
            .spacing(8.0)
            .vertical_alignment(VerticalAlignment::Center)
            .children((
                look.strong(&title).text_trimming(TextTrimming::CharacterEllipsis),
                look.bar(share(transfer), 270.0)
                    .horizontal_alignment(HorizontalAlignment::Left),
            ));
        let end = icon("\u{E76C}", 11.0, look.quiet).margin(Thickness::xy(8.0, 0.0));
        let row = look.row(icon(glyph, 18.0, look.secondary), middle, end);
        look.row_button(&format!("{title}, {detail}"), row, go).into()
    }

    fn send(&self, context: &Context) -> View {
        let look = &self.look;
        let rows = self.items.iter().enumerate().map(|(index, item)| {
            let remove = context.message(Message::Remove(index));
            let row = look.row(
                icon(glyph(item.kind), 18.0, look.secondary),
                lines(look.strong(&item.name), look.small(item_detail(item))),
                look.icon_button("\u{E711}", &format!("Remove {}", item.name), remove),
            );
            (item.path.to_string_lossy().into_owned(), View::from(row))
        });
        let mut below = StackPanel::new().grid_row(1).spacing(10.0);
        if self.can_zip() {
            let note = if self.zip {
                "Everything arrives as one zip file"
            } else {
                "Files and folders arrive just as they are"
            };
            let choose = context.callback(|index| Message::Zip(index == 1));
            below = below.children((
                look.switcher(&["As is", "Zip"], usize::from(self.zip), choose),
                wide_note(look.note(note)),
            ));
        }
        let total: u64 = self.items.iter().filter_map(|item| item.size).sum();
        let note = if self.items.iter().any(|item| item.size.is_none()) {
            format!("{} so far, still counting", size(total))
        } else {
            format!("{} in total", size(total))
        };
        let to = self
            .to
            .as_ref()
            .and_then(|id| self.state.nearby.iter().find(|person| person.id == *id));
        let main = match to {
            Some(person) => look.primary(&format!("Send to {}", person.name), self.send_to(context, person)),
            None => look.primary("Send to someone nearby", context.message(Message::Go(Screen::Nearby))),
        };
        let (label, screen) = match self.state.servers.is_empty() {
            false => ("Get a link", Screen::Link),
            true => ("Connect a server", Screen::Connect(None)),
        };
        let link = usable(look.secondary(label, context.message(Message::Go(screen))), !self.busy);
        let more = look.secondary("Add files", context.message(Message::Pick(Pick::Files)));
        let more = Grid::new()
            .columns([GridLength::STAR, GridLength::STAR])
            .column_spacing(8.0)
            .children((link, more.grid_column(1)));
        let content = Grid::new()
            .rows([GridLength::STAR, GridLength::Auto])
            .row_spacing(16.0)
            .children((look.list(rows.collect(), self.lively()), below));
        let main = usable(main, !self.busy);
        self.page(context, &note, content, vec![main.into(), more.into()])
    }

    fn send_to(&self, context: &Context, person: &Person) -> Click {
        self.send_all(context, vec![person.id.clone()])
    }

    /// The files or the text, to everybody in the list.
    fn send_all(&self, context: &Context, to: Vec<String>) -> Click {
        context.message(match &self.words {
            Some(words) => Message::Do(
                Command::Text {
                    to,
                    body: words.clone(),
                },
                After::Told,
            ),
            None => {
                let command = Command::Send {
                    to,
                    paths: self.items.iter().map(|item| item.path.clone()).collect(),
                    zip: self.zip && self.can_zip(),
                };
                Message::Do(command, After::Sent)
            }
        })
    }

    fn nearby(&self, context: &Context) -> View {
        let look = &self.look;
        let entry = |person: &Person, detail: String| -> View {
            let words = lines(look.strong(&person.name), look.small(&detail));
            let face = look.avatar(person, 36.0);
            if let Some(several) = &self.several {
                let on = several.contains(&person.id);
                let row = look.row(face, words, Border::new());
                let choose = context.message(Message::Choose(person.id.clone()));
                return look
                    .check(&format!("{}, {detail}", person.name), on, row, choose)
                    .into();
            }
            let row = look.row(
                face,
                words,
                icon("\u{E76C}", 11.0, look.quiet).margin(Thickness::xy(8.0, 0.0)),
            );
            let name = format!("Send to {}, {detail}", person.name);
            look.row_button(&name, row, self.send_to(context, person)).into()
        };
        let here = self.state.nearby.iter();
        let here = here.map(|person| (person.id.clone(), entry(person, about(person))));
        let here: Vec<_> = here.collect();
        // Files can wait for a device. A text would be old news by then.
        let known = self
            .state
            .devices
            .iter()
            .filter(|known| !known.near && known.trust != Trust::Blocked);
        let away = known.filter(|_| self.words.is_none()).take(20).map(|known| {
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
            (known.id.clone(), entry(&person, detail.into()))
        });
        let away: Vec<_> = away.collect();
        let people = here.len() + away.len();
        let mut parts: Vec<View> = Vec::new();
        if here.is_empty() {
            let empty = StackPanel::new()
                .spacing(12.0)
                .margin(Thickness::xy(0.0, if away.is_empty() { 60.0 } else { 12.0 }))
                .children((
                    motion::play(
                        motion::BREATHE,
                        look.still,
                        icon("\u{E701}", 28.0, look.quiet).horizontal_alignment(HorizontalAlignment::Center),
                    ),
                    wide_note(look.strong("Looking for devices")),
                    wide_note(look.note(
                        "Open BulkShare on the other computer and check that it is online. Both have to be in the \
                         same network.",
                    )),
                ));
            parts.push(empty.into());
        } else {
            parts.push(look.list(here, self.lively()).into());
        }
        if !away.is_empty() {
            parts.push(look.label("Not here right now").into());
            parts.push(look.list(away, self.lively()).into());
        }
        if people > 1 {
            let words = if self.several.is_some() {
                "Send to one person"
            } else {
                "Send to several people"
            };
            let several = look.link(words, words, context.message(Message::Several));
            parts.push(several.horizontal_alignment(HorizontalAlignment::Center).into());
        }
        let content = scroll(StackPanel::new().spacing(12.0).children(parts));
        let mut buttons: Vec<View> = Vec::new();
        if let Some(several) = &self.several {
            let label = match several.len() {
                0 => "Choose who gets it".to_owned(),
                number => format!("Send to {}", count(number, "person", "people")),
            };
            let send = look.primary(&label, self.send_all(context, several.clone()));
            buttons.push(usable(send, !several.is_empty() && !self.busy).into());
        }
        let address = context.message(Message::Go(Screen::Address));
        let address = look.secondary("Enter an address", address);
        let mut others = Grid::new().column_spacing(8.0);
        if self.words.is_none() {
            let code = look.secondary("QR code for a phone", context.message(Message::Invite));
            others = others
                .columns([GridLength::STAR, GridLength::STAR])
                .children((address, usable(code, !self.busy).grid_column(1)));
        } else {
            others = others.children((address,));
        }
        buttons.push(others.into());
        self.page(context, "People with BulkShare on this network", content, buttons)
    }

    fn address(&self, context: &Context) -> View {
        let look = &self.look;
        let words = context.callback(|text: std::rc::Rc<str>| Message::Field(text.to_string()));
        let field = look.field(&self.field, "192.0.2.10", "IP address or computer name", words);
        let own = match self.state.addresses.as_slice() {
            [] => "The other computer shows its address under Settings, General".into(),
            addresses => format!(
                "The other computer shows its address under Settings, General. Yours is {}",
                addresses.join(" or ")
            ),
        };
        let content = StackPanel::new()
            .spacing(12.0)
            .children((self.enter_on(context, field), look.note(own)));
        let label = if self.busy { "Looking" } else { "Find device" };
        let find = look.primary(label, context.message(Message::Enter));
        let find = usable(find, !self.busy && !self.field.trim().is_empty());
        self.page(context, "For devices that do not show up", content, vec![find.into()])
    }

    fn write(&self, context: &Context) -> View {
        let look = &self.look;
        let words = context.callback(|text: std::rc::Rc<str>| Message::Field(text.to_string()));
        let field = look
            .field(&self.field, "A link, a note, or anything else", "Text", words)
            .accepts_return(true)
            .text_wrapping(TextWrapping::Wrap)
            .height(220.0)
            .element_ref(&self.first);
        let content = StackPanel::new().spacing(12.0).children((
            field,
            look.note("The other person can read and copy it. It is not opened by itself and not kept in the history."),
        ));
        let next = look.primary("Choose who gets it", context.message(Message::Words));
        let next = usable(next, !self.field.trim().is_empty());
        let paste = look.secondary("Paste", context.message(Message::Paste));
        self.page(
            context,
            "To people with BulkShare nearby",
            content,
            vec![next.into(), paste.into()],
        )
    }

    /// Only the first phone gets in, so a used code is not shown any more.
    fn guest(&self, context: &Context) -> View {
        let look = &self.look;
        let Some(guest) = &self.state.guest else {
            return self.page(context, "", look.note("The page is closed."), vec![]);
        };
        let files = match (guest.files, guest.downloaded) {
            (0, _) => "The phone can send you files. You accept them here first.".to_owned(),
            (all, 0) => format!("{} can be loaded there, and files can be sent back.", files(all)),
            (all, done) => format!("{done} of {} loaded.", files(all)),
        };
        let mut parts: Vec<View> = Vec::new();
        let mut buttons: Vec<View> = Vec::new();
        if guest.browser.is_some() {
            parts.push(look.mark(End::Good, 24.0));
            parts.push(wide_note(look.note(files)).into());
            parts.push(wide_note(look.note("Keep this open until everything is done there.")).into());
            let new = look.secondary("New code for another phone", context.message(Message::Invite));
            buttons.push(usable(new, !guest.busy && !self.busy).into());
        } else {
            parts.push(look.qr(&guest.address, 230.0).into());
            parts.push(wide_note(look.note(files)).into());
            let words = "For one phone in this network. The connection is not encrypted, so use it only in a \
                         network that you trust.";
            parts.push(wide_note(look.small(words).text_wrapping(TextWrapping::Wrap)).into());
            let copy = look.link(
                "Copy the link",
                "Copy the link",
                context.message(Message::Copy(guest.address.clone())),
            );
            parts.push(copy.horizontal_alignment(HorizontalAlignment::Center).into());
            let choose = look.secondary(
                "Choose files for the phone",
                context.message(Message::Pick(Pick::Files)),
            );
            buttons.push(usable(choose, !self.busy).into());
        }
        let content = scroll(StackPanel::new().spacing(12.0).children(parts));
        self.page(context, "", content, buttons)
    }

    fn history(&self, context: &Context) -> View {
        let look = &self.look;
        if self.past.is_empty() {
            return self.page(
                context,
                "",
                look.note("What you send and receive appears here."),
                vec![],
            );
        }
        let rows = self.past.iter().take(100).enumerate().map(|(index, entry)| -> View {
            let glyph = match entry.direction {
                Direction::Sent => "\u{E898}",
                Direction::Received => "\u{E896}",
            };
            let sign = match entry.problem.as_deref() {
                Some(problem) if problem != CANCELLED => View::from(look.alarm(false)),
                _ => icon(glyph, 18.0, look.secondary).into(),
            };
            let way = match entry.direction {
                Direction::Sent => "To",
                Direction::Received => "From",
            };
            let detail = format!(
                "{way} {}, {}, {}",
                entry.device_name,
                files(entry.files),
                when(entry.time)
            );
            let go = context.message(Message::Go(Screen::Past(index)));
            look.next_with(sign, &past_names(entry), &detail, go).into()
        });
        let clear = if self.expanded {
            look.secondary(
                "Yes, delete the list",
                context.message(Message::Do(Command::ClearHistory, After::Nothing)),
            )
        } else {
            look.secondary("Delete the history", context.message(Message::Expand))
        };
        let note = "Kept only on this computer";
        self.page(context, note, look.group(rows.collect()), vec![clear.into()])
    }

    fn past(&self, context: &Context, index: usize) -> View {
        let look = &self.look;
        let Some(entry) = self.past.get(index) else {
            return self.page(context, "", look.note("This entry is gone."), vec![]);
        };
        let names = (0..).zip(&entry.names).map(|(id, name)| File {
            id,
            path: name.clone(),
            size: None,
            dir: false,
        });
        let names: Vec<File> = names.collect();
        let mut buttons: Vec<View> = Vec::new();
        if let Some(link) = &entry.link {
            let copy = context.message(Message::Copy(link.clone()));
            buttons.push(look.primary("Copy link", copy).into());
        }
        if !entry.sources.is_empty() {
            let short = entry.device.get(..16).unwrap_or_default();
            if self.state.devices.iter().any(|known| known.id == short) {
                let again = Command::Send {
                    to: vec![short.to_owned()],
                    paths: entry.sources.clone(),
                    zip: entry.zip,
                };
                let again = context.message(Message::Do(again, After::Sent));
                let again = look.primary(&format!("Send again to {}", entry.device_name), again);
                buttons.push(usable(again, !self.busy).into());
            }
            let other = look.secondary("Send to somebody else", context.message(Message::Again(index)));
            buttons.push(other.into());
        } else if let Some(folder) = &entry.folder {
            let open = context.message(Message::Do(Command::Locate(folder.clone()), After::Nothing));
            buttons.push(look.primary("Open folder", open).into());
        }
        let note = format!("{}, {}, {}", when(entry.time), files(entry.files), size(entry.bytes));
        let problem: View = match &entry.problem {
            Some(problem) => text(problem, 13.0, REGULAR, look.danger)
                .text_wrapping(TextWrapping::Wrap)
                .margin(Thickness::new(0.0, 0.0, 0.0, 12.0))
                .into(),
            None => Border::new().into(),
        };
        let link: View = match &entry.link {
            Some(link) => Border::new()
                .margin(Thickness::new(0.0, 0.0, 0.0, 12.0))
                .content(self.address_of(link, context.message(Message::Copy(link.clone()))))
                .grid_row(1)
                .into(),
            None => Border::new().into(),
        };
        let list = self.tree(context, &names, entry.files, false).grid_row(2);
        let content = Grid::new()
            .rows([GridLength::Auto, GridLength::Auto, GridLength::STAR])
            .children((problem, link, list));
        self.page(context, &note, content, buttons)
    }

    fn incoming(&self, context: &Context, offer: &Offer) -> View {
        let look = &self.look;
        let person = &offer.from;
        let sender = Grid::new()
            .columns([GridLength::Auto, GridLength::STAR])
            .column_spacing(14.0)
            .children((
                look.avatar(person, 44.0),
                lines(
                    look.strong(match person.server {
                        Some(true) => "From the server, local user".into(),
                        Some(false) => "From the server, remote user".into(),
                        None if person.guest => format!("From the {} that used your code", system_name(&person.os)),
                        None => format!("From a {} on your network", system_name(&person.os)),
                    }),
                    if person.name_taken {
                        text("Not the device you know by this name", 12.0, REGULAR, look.danger)
                    } else if person.server.is_some() {
                        look.small("Sent on the website. Accept only if you expect this")
                    } else if person.guest {
                        look.small("A browser. Accept only if you expect this")
                    } else if person.known {
                        look.small("You have shared with this device before")
                    } else {
                        look.small("New device. Accept only if you expect this")
                    },
                )
                .grid_column(1),
            ));
        let choice = offer.count > 1 && offer.count == offer.files.len();
        let left_out = offer.files.iter().filter(|file| self.without.contains(&file.id));
        let total = offer.total - left_out.filter_map(|file| file.size).sum::<u64>().min(offer.total);
        let space = offer.free.is_none_or(|free| free > total);
        let free = offer
            .free
            .map(|free| format!(", {} free", size(free)))
            .unwrap_or_default();
        let folder = offer
            .folder
            .file_name()
            .unwrap_or(offer.folder.as_os_str())
            .to_string_lossy();
        let place = look.group(vec![
            look.row(
                icon("\u{E8B7}", 18.0, look.secondary),
                lines(
                    look.strong(format!("Save in {folder}")),
                    if space {
                        look.small(format!("{}{free}", size(total)))
                    } else {
                        text(format!("Not enough space{free}"), 12.0, REGULAR, look.danger)
                    },
                ),
                look.link("Change", "Change folder", context.message(Message::Pick(Pick::Target))),
            )
            .into(),
        ]);
        let mut below: Vec<View> = vec![place.into()];
        if offer.elsewhere > 0 {
            let goes = count(
                offer.elsewhere,
                "file goes into its own folder",
                "files go into their own folders",
            );
            below.push(wide_note(look.note(format!("{goes}, because of the type"))).into());
        }
        if offer.taken > 0 {
            let same = format!(
                "{} with the same name",
                count(offer.taken, "item is there already", "items are there already")
            );
            let words = match self.state.settings.existing {
                Existing::Ask => same,
                Existing::KeepBoth => format!("{same}. Both are kept"),
                Existing::Replace => format!("{same} and will be replaced"),
            };
            below.push(wide_note(look.note(words)).into());
            if self.state.settings.existing == Existing::Ask {
                let choose = context.callback(|index| Message::Replace(index == 1));
                below.push(
                    look.switcher(&["Keep both", "Replace"], usize::from(self.replace), choose)
                        .into(),
                );
            }
        }
        let content = Grid::new()
            .rows([GridLength::Auto, GridLength::STAR, GridLength::Auto])
            .row_spacing(16.0)
            .children((
                sender,
                self.tree(context, &offer.files, offer.count, choice).grid_row(1),
                StackPanel::new().grid_row(2).spacing(10.0).children(below),
            ));
        let nothing = choice && self.without.len() >= offer.files.len();
        let accept = look.primary("Accept", context.message(Message::Accept));
        let accept = usable(accept, space && !nothing && !self.busy).element_ref(&self.first);
        let decline = context.message(Message::Do(Command::Decline(offer.id.clone()), After::Declined));
        let decline = look.secondary("Decline", decline);
        self.page(context, "", content, vec![accept.into(), decline.into()])
    }

    fn progress(&self, context: &Context, transfer: &Transfer) -> View {
        let look = &self.look;
        let does = |command, after| context.message(Message::Do(command, after));
        let id = || transfer.id.clone();
        let url = transfer.link.as_ref().map(|link| link.url.as_str()).unwrap_or_default();
        let mut parts: Vec<View> = Vec::new();
        let mut buttons: Vec<View> = Vec::new();
        let mut note = String::new();
        if transfer.stage.is_over() {
            let end = match transfer.stage {
                Stage::Done if transfer.failed.is_empty() => End::Good,
                Stage::Cancelled => End::Stopped,
                _ => End::Bad,
            };
            parts.push(look.mark(end, 8.0));
            let words = match &transfer.stage {
                Stage::Done => {
                    let what = format!("{}, {}", files(transfer.count), size(transfer.total));
                    match transfer.link.as_ref().map(|link| link.expires) {
                        Some(Some(end)) => format!("{what}. It works until {}", until(end)),
                        Some(None) => format!("{what}. It works until you withdraw it"),
                        None => what,
                    }
                }
                Stage::Failed(reason) => reason.clone(),
                _ if transfer.receiving => "Unfinished files were removed".into(),
                _ => "Nothing more is sent".into(),
            };
            parts.push(wide_note(look.note(words)).into());
            if transfer.stage == Stage::Done && transfer.link.is_some() {
                let copy = does(Command::CopyLink(id()), After::Say("Copied"));
                parts.push(self.address_of(url, copy));
                buttons.push(
                    look.primary("Copy link", does(Command::CopyLink(id()), After::Say("Copied")))
                        .into(),
                );
            } else if transfer.stage == Stage::Done && transfer.receiving {
                buttons.push(
                    look.primary("Open folder", does(Command::Reveal(id()), After::Nothing))
                        .into(),
                );
            } else if transfer.stage != Stage::Done && !transfer.receiving {
                buttons.push(
                    look.primary("Try again", does(Command::Retry(id()), After::Nothing))
                        .into(),
                );
                let there = self.state.nearby.iter().any(|person| person.id == transfer.other.id);
                if !there && transfer.link.is_none() && matches!(transfer.stage, Stage::Failed(_)) {
                    let label = format!("Send when {} is there", transfer.other.name);
                    let wait = does(Command::Wait(id()), After::Nothing);
                    buttons.push(look.secondary(&label, wait).into());
                }
            }
            let home = context.message(Message::Back);
            buttons.push(look.secondary("Done", home).into());
        } else if transfer.stage == Stage::Waiting {
            parts.push(
                icon("\u{E823}", 40.0, look.quiet)
                    .horizontal_alignment(HorizontalAlignment::Center)
                    .margin(Thickness::new(0.0, 16.0, 0.0, 8.0))
                    .into(),
            );
            let name = &transfer.other.name;
            let words = format!(
                "The files go out as soon as {name} is on the network and BulkShare runs on both computers. Leave \
                 them where they are until then."
            );
            parts.push(wide_note(look.note(words)).into());
            buttons.push(
                look.secondary("Do not send", does(Command::Cancel(id()), After::Nothing))
                    .into(),
            );
        } else {
            note = match transfer.stage {
                Stage::Running => match transfer.left {
                    Some(left) => format!("{} per second, {}", size(transfer.speed), time_left(left)),
                    None => "Just started".into(),
                },
                _ => state_words(transfer),
            };
            if transfer.link.as_ref().is_some_and(|link| !link.url.is_empty()) {
                let copy = || {
                    does(
                        Command::CopyLink(id()),
                        After::Say("Copied. It works already, and shows the progress"),
                    )
                };
                parts.push(self.address_of(url, copy()));
                buttons.push(look.primary("Copy link now", copy()).into());
            }
            let done = share(transfer);
            let numbers = Grid::new().columns([GridLength::STAR, GridLength::Auto]).children((
                look.note(format!("{} of {}", size(transfer.bytes), size(transfer.total))),
                text(format!("{:.0}%", (done * 100.0).floor()), 13.0, MEDIUM, look.text).grid_column(1),
            ));
            let current = transfer.current.as_deref().map_or(" ", tree::name);
            parts.push(look.bar(done, INNER).into());
            parts.push(numbers.into());
            parts.push(
                look.small(current)
                    .text_trimming(TextTrimming::CharacterEllipsis)
                    .into(),
            );
            let cancel = look.secondary("Cancel", does(Command::Cancel(id()), After::Nothing));
            let waits = matches!(transfer.stage, Stage::Held | Stage::Queued);
            // Only the side that sends can pause, and only when it has begun.
            if !transfer.receiving && (waits || matches!(transfer.stage, Stage::Running | Stage::Paused)) {
                let pause = if waits {
                    look.secondary("Go on", does(Command::Resume(id()), After::Nothing))
                } else {
                    look.secondary("Pause", does(Command::Pause(id()), After::Nothing))
                };
                let both = Grid::new()
                    .columns([GridLength::STAR, GridLength::STAR])
                    .column_spacing(8.0)
                    .children((pause, cancel.grid_column(1)));
                buttons.push(both.into());
                let busy = |other: &&Transfer| {
                    other.id != transfer.id
                        && !other.receiving
                        && matches!(other.stage, Stage::Running | Stage::Paused | Stage::Connecting)
                };
                if self.state.transfers.iter().any(|other| busy(&other)) {
                    let first = does(
                        Command::First(id()),
                        After::Say("The others wait until this one is through"),
                    );
                    let first = look.link("Send this one first", "Send this one first", first);
                    parts.push(first.horizontal_alignment(HorizontalAlignment::Center).into());
                }
            } else {
                buttons.push(cancel.into());
            }
        }
        if !transfer.failed.is_empty() {
            let rows = transfer.failed.iter().take(100).map(|(path, reason)| -> View {
                let words = lines(look.strong(tree::name(path)), look.small(reason));
                look.row(look.alarm(false), words, Border::new()).into()
            });
            parts.push(look.label(format!("{} missing", files(transfer.failed.len()))).into());
            parts.push(look.group(rows.collect()).max_height(180.0).into());
        }
        if transfer.count > 0 {
            let show = context.message(Message::Go(Screen::Files(transfer.id.clone())));
            let show = look.link("Show files", "Show files", show);
            parts.push(show.horizontal_alignment(HorizontalAlignment::Center).into());
        }
        let content = scroll(StackPanel::new().spacing(12.0).children(parts));
        self.page(context, &note, content, buttons)
    }

    /// The link itself, to see where it leads. A click copies it.
    pub fn address_of(&self, url: &str, click: Callback<()>) -> View {
        let look = &self.look;
        let short = url.split_once("://").map_or(url, |(_, rest)| rest);
        let words = text(short, 14.0, MEDIUM, look.accent)
            .horizontal_alignment(HorizontalAlignment::Center)
            .text_trimming(TextTrimming::CharacterEllipsis)
            .margin(Thickness::xy(12.0, 0.0));
        let sign = icon("\u{E8C8}", 14.0, look.quiet).margin(Thickness::new(0.0, 0.0, 14.0, 0.0));
        let row = Grid::new()
            .columns([GridLength::STAR, GridLength::Auto])
            .children((words, sign.grid_column(1)));
        let copy = look
            .row_button(&format!("Copy the link {short}"), row, click)
            .tooltip("Click to copy");
        look.group(vec![copy]).into()
    }

    fn listed(&self, context: &Context, transfer: &Transfer) -> View {
        let note = format!("{}, {}", files(transfer.count), size(transfer.total));
        let list = self.tree(context, &transfer.files, transfer.count, false);
        self.page(context, &note, list, vec![])
    }

    fn text(&self, context: &Context, id: &str) -> View {
        let look = &self.look;
        let Some(words) = self.state.texts.iter().find(|text| text.id == *id) else {
            return self.page(context, "", look.note("This text was removed"), vec![]);
        };
        // Links are not opened and nothing is run. The person decides what to do with the text.
        let body = text(&words.body, 14.0, REGULAR, look.text)
            .text_wrapping(TextWrapping::Wrap)
            .is_text_selection_enabled(true)
            .margin(Thickness::xy(14.0, 12.0));
        let copy = look.primary("Copy", context.message(Message::Copy(words.body.clone())));
        let remove = Message::Do(Command::Dismiss(id.to_owned()), After::Go(Screen::Home));
        let remove = look.secondary("Delete", context.message(remove));
        self.page(
            context,
            "",
            look.group(vec![body.into()]),
            vec![copy.into(), remove.into()],
        )
    }
}

fn past_title(entry: &Entry) -> String {
    let name = &entry.device_name;
    match (entry.direction, &entry.problem) {
        (Direction::Sent, None) if entry.link.is_some() => format!("Link on {name}"),
        (Direction::Sent, None) => format!("Sent to {name}"),
        (Direction::Received, None) => format!("Received from {name}"),
        // Some of it may have arrived. The reason stands below.
        (Direction::Sent, _) => format!("To {name}"),
        (Direction::Received, _) => format!("From {name}"),
    }
}

/// The first file or folder, without the path inside it.
fn past_names(entry: &Entry) -> String {
    let mut tops = entry.names.iter().map(|name| name.split('/').next().unwrap_or(name));
    let first = tops.next().unwrap_or("Nothing");
    if tops.any(|other| other != first) {
        format!("{first} and more")
    } else {
        first.to_owned()
    }
}

fn item_detail(item: &Item) -> String {
    match item.size {
        None => "Folder, counting".into(),
        Some(bytes) if item.kind == Kind::Folder => format!("{}, {}", files(item.files), size(bytes)),
        Some(bytes) => format!("{}, {}", item.kind.word(), size(bytes)),
    }
}

fn share(transfer: &Transfer) -> f64 {
    if transfer.total == 0 {
        0.0
    } else {
        transfer.bytes as f64 / transfer.total as f64
    }
}

fn transfer_title(transfer: &Transfer) -> String {
    let name = &transfer.other.name;
    if transfer.link.is_some() {
        return match &transfer.stage {
            Stage::Done if !transfer.failed.is_empty() => "Not everything is in the link".into(),
            Stage::Done => "Your link is ready".into(),
            Stage::Failed(_) => "There is no link".into(),
            Stage::Cancelled => "Cancelled".into(),
            _ => format!("Uploading to {name}"),
        };
    }
    match (&transfer.stage, transfer.receiving) {
        (Stage::Waiting, _) => format!("Waiting for {name}"),
        (Stage::Done, _) if !transfer.failed.is_empty() => "Not everything arrived".into(),
        (Stage::Done, true) => format!("Received from {name}"),
        (Stage::Done, false) => format!("Sent to {name}"),
        (Stage::Failed(_), true) => format!("Not received from {name}"),
        (Stage::Failed(_), false) => format!("Not sent to {name}"),
        (Stage::Cancelled, _) => "Cancelled".into(),
        (_, true) => format!("Receiving from {name}"),
        (_, false) => format!("Sending to {name}"),
    }
}

fn state_words(transfer: &Transfer) -> String {
    match &transfer.stage {
        Stage::Paused if transfer.link.is_some() => "The server does not answer. It goes on by itself".into(),
        Stage::Connecting if transfer.link.is_some() => "Making the link".into(),
        Stage::Connecting if transfer.other.server.is_some() => "The files are on their way to the server".into(),
        stage => stage_words(stage),
    }
}

fn stage_words(stage: &Stage) -> String {
    match stage {
        Stage::Waiting => "Starts when the device is there".into(),
        Stage::Connecting => "Connecting".into(),
        Stage::Asking => "Waiting for the other person to accept".into(),
        Stage::Running => "Running".into(),
        Stage::Paused => "The connection broke. It goes on by itself".into(),
        Stage::Held => "Paused".into(),
        Stage::Queued => "Waits until another one is through".into(),
        Stage::Done => "Done".into(),
        Stage::Failed(reason) => reason.clone(),
        Stage::Cancelled => "Cancelled".into(),
    }
}
