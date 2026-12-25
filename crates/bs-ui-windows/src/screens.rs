//! Everything about sending and receiving.

use crate::look::*;
use crate::system::Pick;
use crate::window::{After, Click, Item, Message, Screen, Window};
use bs_core::kind::Kind;
use bs_core::settings::Existing;
use bs_core::text::{count, files, size, time_left};
use bs_ipc::{Command, File, Offer, Person, Stage, Transfer};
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
    if person.name_taken {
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
        let mut page = Border::new().content(self.screen(context));
        if !self.look.glide.is_zero() {
            page = page.transitions([ThemeTransition::Entrance]);
        }
        // Windows does not repaint a reused button when its colours change, so a new screen
        // or theme gets new controls.
        let page = Grid::new()
            .grid_row(1)
            .margin(Thickness::new(EDGE, 12.0, EDGE, EDGE))
            .keyed_children([keyed(self.theme_key(), page)]);
        let back = context.message(Message::Back);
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
                if !matches!(self.screen, Screen::Address | Screen::Profile | Screen::Device(_)) {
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
            Screen::Offer(_) => match self.offer() {
                Some(offer) => format!("{} sends you {}", offer.from.name, files(offer.count)),
                None => "One moment".into(),
            },
            Screen::Transfer(_) => self.transfer().map_or("Getting ready".into(), transfer_title),
            Screen::Text(id) => {
                let text = self.state.texts.iter().find(|text| text.id == *id);
                text.map_or("Text".into(), |text| format!("Text from {}", text.from.name))
            }
            Screen::Settings => "Settings".into(),
            Screen::Profile => "Profile".into(),
            Screen::Receiving => "Receiving".into(),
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
            Screen::Offer(_) => match self.offer() {
                Some(offer) => self.incoming(context, offer),
                None => self.page(context, "", self.look.note(""), vec![]),
            },
            Screen::Transfer(_) => match self.transfer() {
                Some(transfer) => self.progress(context, transfer),
                None => self.page(context, "", self.look.bar(0.0, INNER), vec![]),
            },
            Screen::Text(id) => self.text(context, id),
            _ => self.settings(context),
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
            now.push(look.next("\u{E896}", &title, &files(offer.count), go).into());
        }
        for transfer in state.transfers.iter().rev() {
            if !transfer.stage.is_over() {
                now.push(self.transfer_row(context, transfer));
            } else if before.len() < 3 {
                before.push(self.transfer_row(context, transfer));
            }
        }
        for words in state.texts.iter().rev().take(3) {
            let go = context.message(Message::Go(Screen::Text(words.id.clone())));
            let start = words.body.lines().next().unwrap_or_default();
            let title = format!("Text from {}", words.from.name);
            before.push(look.next("\u{E8BD}", &title, start, go).into());
        }
        let height = if now.is_empty() && before.is_empty() {
            208.0
        } else {
            132.0
        };
        let mut parts: Vec<View> = vec![self.drop_area(height).into()];
        if !now.is_empty() {
            parts.push(look.group(now).into());
        }
        if state.online || !state.nearby.is_empty() {
            parts.push(self.people(context));
        }
        if !before.is_empty() {
            parts.push(look.group(before).into());
        }
        let pick = |what| context.message(Message::Pick(what));
        let note = match (&state.problem, state.online) {
            (Some(problem), _) => problem.clone(),
            (None, true) => format!("Online as {}", state.settings.shown_name()),
            (None, false) => "Offline. Others cannot send you files".into(),
        };
        let choose = look.primary("Choose files", pick(Pick::Files)).element_ref(&self.first);
        let buttons = Grid::new()
            .columns([GridLength::STAR, GridLength::STAR])
            .column_spacing(8.0)
            .children((
                choose,
                look.secondary("Choose folder", pick(Pick::Folders)).grid_column(1),
            ));
        let content = ScrollViewer::new().content(StackPanel::new().spacing(16.0).children(parts));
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
                    icon("\u{E898}", 26.0, look.accent).margin(Thickness::new(0.0, 0.0, 0.0, 8.0)),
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
        let faces = people.iter().take(5).map(|person| -> View {
            let face = StackPanel::new().spacing(6.0).children((
                look.avatar(person, 44.0)
                    .horizontal_alignment(HorizontalAlignment::Center),
                text(&person.name, 12.0, MEDIUM, look.secondary)
                    .max_width(68.0)
                    .horizontal_alignment(HorizontalAlignment::Center)
                    .text_trimming(TextTrimming::CharacterEllipsis),
            ));
            let send = context.message(Message::To(person.id.clone()));
            look.row_button(&format!("Send files to {}, {}", person.name, about(person)), face, send)
                .width(76.0)
                .height(84.0)
                .into()
        });
        StackPanel::new()
            .spacing(6.0)
            .children((
                look.label("Nearby"),
                // The first face stands under the heading, not its invisible button.
                StackPanel::new()
                    .margin(Thickness::new(-14.0, 0.0, 0.0, 0.0))
                    .orientation(Orientation::Horizontal)
                    .children(faces.collect::<Vec<_>>()),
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
            stage => stage_words(stage),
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
        let rows = self.items.iter().enumerate().map(|(index, item)| -> View {
            let remove = context.message(Message::Remove(index));
            let row = look.row(
                icon(glyph(item.kind), 18.0, look.secondary),
                lines(look.strong(&item.name), look.small(item_detail(item))),
                look.icon_button("\u{E711}", &format!("Remove {}", item.name), remove),
            );
            row.into()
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
        let more = look.secondary("Add files", context.message(Message::Pick(Pick::Files)));
        let content = Grid::new()
            .rows([GridLength::STAR, GridLength::Auto])
            .row_spacing(16.0)
            .children((look.group(rows.collect()), below));
        let main = usable(main, !self.busy);
        self.page(context, &note, content, vec![main.into(), more.into()])
    }

    fn send_to(&self, context: &Context, person: &Person) -> Click {
        let command = Command::Send {
            to: person.id.clone(),
            paths: self.items.iter().map(|item| item.path.clone()).collect(),
            zip: self.zip && self.can_zip(),
        };
        context.message(Message::Do(command, After::Sent))
    }

    fn nearby(&self, context: &Context) -> View {
        let look = &self.look;
        let rows = self.state.nearby.iter().map(|person| -> View {
            let row = look.row(
                look.avatar(person, 36.0),
                lines(look.strong(&person.name), look.small(about(person))),
                icon("\u{E76C}", 11.0, look.quiet).margin(Thickness::xy(8.0, 0.0)),
            );
            let name = format!("Send to {}, {}", person.name, about(person));
            look.row_button(&name, row, self.send_to(context, person))
                .is_enabled(!self.busy)
                .into()
        });
        let rows: Vec<_> = rows.collect();
        let content: View = if rows.is_empty() {
            StackPanel::new()
                .spacing(12.0)
                .vertical_alignment(VerticalAlignment::Center)
                .children((
                    icon("\u{E701}", 28.0, look.quiet).horizontal_alignment(HorizontalAlignment::Center),
                    wide_note(look.strong("Looking for devices")),
                    wide_note(look.note(
                        "Open BulkShare on the other computer and check that it is online. Both have to be in the \
                         same network.",
                    )),
                ))
                .into()
        } else {
            look.group(rows).into()
        };
        let address = context.message(Message::Go(Screen::Address));
        let address = look.secondary("Enter an address", address);
        self.page(
            context,
            "People with BulkShare on this network",
            content,
            vec![address.into()],
        )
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

    fn incoming(&self, context: &Context, offer: &Offer) -> View {
        let look = &self.look;
        let person = &offer.from;
        let sender = Grid::new()
            .columns([GridLength::Auto, GridLength::STAR])
            .column_spacing(14.0)
            .children((
                look.avatar(person, 44.0),
                lines(
                    look.strong(format!("From a {} on your network", system_name(&person.os))),
                    if person.name_taken {
                        text("Not the device you know by this name", 12.0, REGULAR, look.danger)
                    } else if person.known {
                        look.small("You have shared with this device before")
                    } else {
                        look.small("New device. Accept only if you expect this")
                    },
                )
                .grid_column(1),
            ));
        let choice = offer.count > 1 && offer.count == offer.files.len();
        let mut rows: Vec<View> = Vec::new();
        for file in &offer.files {
            let words = lines(look.strong(&file.path), look.small(file_detail(file)));
            let row = look.row(icon(glyph(kind(file)), 18.0, look.secondary), words, Border::new());
            rows.push(if choice {
                let on = !self.without.contains(&file.id);
                look.check(&file.path, on, row, context.message(Message::Untick(file.id)))
                    .into()
            } else {
                row.into()
            });
        }
        if offer.count > offer.files.len() {
            let more = format!("and {} more", files(offer.count - offer.files.len()));
            rows.push(look.note(more).margin(Thickness::xy(16.0, 12.0)).into());
        }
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
                look.group(rows).grid_row(1),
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
        let mut parts: Vec<View> = Vec::new();
        let mut buttons: Vec<View> = Vec::new();
        let mut note = String::new();
        if transfer.stage.is_over() {
            let good = transfer.stage == Stage::Done && transfer.failed.is_empty();
            parts.push(look.mark(good).margin(Thickness::new(0.0, 8.0, 0.0, 4.0)).into());
            let words = match &transfer.stage {
                Stage::Done => format!("{}, {}", files(transfer.count), size(transfer.total)),
                Stage::Failed(reason) => reason.clone(),
                _ if transfer.receiving => "Unfinished files were removed".into(),
                _ => "Nothing more is sent".into(),
            };
            parts.push(wide_note(look.note(words)).into());
            if transfer.stage == Stage::Done && transfer.receiving {
                buttons.push(
                    look.primary("Open folder", does(Command::Reveal(id()), After::Nothing))
                        .into(),
                );
            } else if transfer.stage != Stage::Done && !transfer.receiving {
                buttons.push(
                    look.primary("Try again", does(Command::Retry(id()), After::Nothing))
                        .into(),
                );
            }
            let home = context.message(Message::Back);
            buttons.push(look.secondary("Done", home).into());
        } else {
            note = match transfer.stage {
                Stage::Running => match transfer.left {
                    Some(left) => format!("{} per second, {}", size(transfer.speed), time_left(left)),
                    None => "Just started".into(),
                },
                _ => stage_words(&transfer.stage),
            };
            let done = share(transfer);
            let numbers = Grid::new().columns([GridLength::STAR, GridLength::Auto]).children((
                look.note(format!("{} of {}", size(transfer.bytes), size(transfer.total))),
                text(format!("{:.0}%", (done * 100.0).floor()), 13.0, MEDIUM, look.text).grid_column(1),
            ));
            let current = transfer.current.as_deref().unwrap_or(" ");
            parts.push(look.bar(done, INNER).into());
            parts.push(numbers.into());
            parts.push(
                look.small(current)
                    .text_trimming(TextTrimming::CharacterEllipsis)
                    .into(),
            );
            buttons.push(
                look.secondary("Cancel", does(Command::Cancel(id()), After::Nothing))
                    .into(),
            );
        }
        if !transfer.failed.is_empty() {
            let rows = transfer.failed.iter().take(100).map(|(path, reason)| -> View {
                let words = lines(look.strong(path), look.small(reason));
                look.row(icon("\u{E783}", 18.0, look.danger), words, Border::new())
                    .into()
            });
            parts.push(look.label(format!("{} missing", files(transfer.failed.len()))).into());
            parts.push(look.group(rows.collect()).max_height(180.0).into());
        }
        if transfer.count > 0 {
            let words = if self.expanded { "Hide files" } else { "Show files" };
            let show = look.link(words, words, context.message(Message::Expand));
            parts.push(show.horizontal_alignment(HorizontalAlignment::Center).into());
        }
        let mut list: View = Border::new().into();
        if self.expanded {
            let mut rows: Vec<View> = transfer.files.iter().map(|file| self.file_row(file)).collect();
            if transfer.count > transfer.files.len() {
                let more = format!("and {} more", files(transfer.count - transfer.files.len()));
                rows.push(look.note(more).margin(Thickness::xy(16.0, 12.0)).into());
            }
            list = look.group(rows).into();
        }
        let content = Grid::new()
            .rows([GridLength::Auto, GridLength::STAR])
            .row_spacing(12.0)
            .children((
                StackPanel::new().spacing(12.0).children(parts),
                Border::new().grid_row(1).content(list),
            ));
        self.page(context, &note, content, buttons)
    }

    fn file_row(&self, file: &File) -> View {
        let look = &self.look;
        let words = lines(look.strong(&file.path), look.small(file_detail(file)));
        look.row(icon(glyph(kind(file)), 18.0, look.secondary), words, Border::new())
            .into()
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

fn kind(file: &File) -> Kind {
    if file.dir { Kind::Folder } else { Kind::of(&file.path) }
}

fn file_detail(file: &File) -> String {
    match file.size {
        Some(bytes) => format!("{}, {}", kind(file).word(), size(bytes)),
        None => kind(file).word().into(),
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
    match (&transfer.stage, transfer.receiving) {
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

fn stage_words(stage: &Stage) -> String {
    match stage {
        Stage::Connecting => "Connecting".into(),
        Stage::Asking => "Waiting for the other person to accept".into(),
        Stage::Running => "Running".into(),
        Stage::Paused => "The connection broke. It goes on by itself".into(),
        Stage::Done => "Done".into(),
        Stage::Failed(reason) => reason.clone(),
        Stage::Cancelled => "Cancelled".into(),
    }
}
