//! Draws a page, and changes only what is different from the one before

use super::parts::{Does, Drop, Handler, Qr, RowButton, Sheet, rect, view};
use super::row::{self, RowView};
use super::text::{self, Font, words};
use super::{motion, still};
use crate::model::Message;
use crate::page::*;
use bs_ipc::words::about;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{MainThreadMarker, available};
use objc2_app_kit::*;
use objc2_foundation::*;
use std::mem::discriminant;

const EDGE: f64 = 20.0;
const BUTTON: f64 = 36.0;

pub struct PageView {
    main: MainThreadMarker,
    page: Page,
    notice: String,
    pub outer: Retained<Sheet>,
    back: Retained<NSBox>,
    scroll: Retained<NSScrollView>,
    canvas: Retained<Sheet>,
    title: Retained<NSTextField>,
    note: Retained<NSTextField>,
    parts: Vec<Drawn>,
    footer: Retained<Sheet>,
    fade: Retained<NSView>,
    said: Retained<NSTextField>,
    buttons: Vec<Vec<Pushed>>,
}

struct Drawn {
    part: Part,
    view: Retained<NSView>,
    inside: Inside,
    /// It was not there a moment ago.
    new: bool,
}

type Pressed = (Retained<NSButton>, Retained<Handler>);

enum Inside {
    Rows(Box<Rows>),
    Text(Retained<NSTextField>),
    Field {
        label: Retained<NSTextField>,
        field: Retained<NSTextField>,
        _handler: Retained<Handler>,
    },
    Area {
        label: Retained<NSTextField>,
        scroll: Retained<NSScrollView>,
        text: Retained<NSTextView>,
        _handler: Retained<Handler>,
    },
    Choice(Retained<NSSegmentedControl>, Retained<Handler>),
    Volume(Retained<NSSlider>, #[allow(dead_code)] Retained<Handler>),
    Tools(Vec<Pressed>),
    Bar(Retained<NSProgressIndicator>),
    Numbers(Retained<NSTextField>, Retained<NSTextField>),
    Drop {
        place: Retained<Drop>,
        arrow: Retained<NSImageView>,
        title: Retained<NSTextField>,
        note: Retained<NSTextField>,
    },
    Tiles(Vec<Pressed>),
    People(Vec<Face>),
    Face,
    Qr(Retained<Qr>),
    Symbol(Retained<NSImageView>),
}

/// A person that files can go to
struct Face {
    picture: Retained<NSView>,
    name: Retained<NSTextField>,
    button: Retained<RowButton>,
    _handler: Retained<Handler>,
}

struct Rows {
    card: Option<Retained<NSBox>>,
    scroll: Option<Retained<NSScrollView>>,
    /// The rows lie here.
    sheet: Retained<Sheet>,
    rows: Vec<RowView>,
    lines: Vec<Retained<NSBox>>,
}

struct Pushed {
    button: Retained<NSButton>,
    handler: Retained<Handler>,
    wheel: Retained<NSProgressIndicator>,
}

/// Moves to a place, or is just there.
fn put(part: &NSView, place: NSRect, lively: bool) {
    let old = part.frame();
    if old == place {
        return;
    }
    if lively && old.size.width > 11.0 {
        part.animator().setFrame(place);
    } else {
        part.setFrame(place);
    }
}

fn card(main: MainThreadMarker) -> Retained<NSBox> {
    let card = NSBox::new(main);
    card.setBoxType(NSBoxType::Custom);
    card.setTitlePosition(NSTitlePosition::NoTitle);
    card.setBorderWidth(0.0);
    card.setCornerRadius(16.0);
    card.setContentViewMargins(NSSize::new(0.0, 0.0));
    let fill = if available!(macos = 14.0) {
        NSColor::quaternarySystemFillColor()
    } else {
        NSColor::labelColor().colorWithAlphaComponent(0.05)
    };
    card.setFillColor(&fill);
    card
}

fn line(main: MainThreadMarker) -> Retained<NSBox> {
    let line = NSBox::new(main);
    line.setBoxType(NSBoxType::Custom);
    line.setTitlePosition(NSTitlePosition::NoTitle);
    line.setBorderWidth(0.0);
    line.setFillColor(&NSColor::separatorColor());
    line
}

impl Rows {
    fn new(main: MainThreadMarker, holder: &NSView, part: &Part) -> Self {
        let sheet = Sheet::new(main);
        let card = (!matches!(part, Part::Plain(_))).then(|| card(main));
        if let Some(card) = &card {
            holder.addSubview(card);
        }
        let scroll = matches!(part, Part::Tree(_)).then(|| {
            let scroll = NSScrollView::new(main);
            scroll.setDrawsBackground(false);
            scroll.setScrollerStyle(NSScrollerStyle::Overlay);
            scroll.setDocumentView(Some(&sheet));
            holder.addSubview(&scroll);
            scroll
        });
        if scroll.is_none() {
            holder.addSubview(&sheet);
        }
        Self {
            card,
            scroll,
            sheet,
            rows: Vec::new(),
            lines: Vec::new(),
        }
    }

    fn update(&mut self, main: MainThreadMarker, rows: &[Row], lively: bool) {
        let mut old = std::mem::take(&mut self.rows);
        for row in rows {
            let known = old.iter().position(|view| view.row.key == row.key);
            let view = match known.map(|at| old.remove(at)) {
                Some(mut view) => {
                    if view.update(row) {
                        view
                    } else {
                        let new = RowView::new(main, row);
                        new.holder.setFrame(view.holder.frame());
                        self.sheet.addSubview(&new.holder);
                        view.holder.removeFromSuperview();
                        new
                    }
                }
                None => {
                    let new = RowView::new(main, row);
                    self.sheet.addSubview(&new.holder);
                    if lively {
                        new.holder.setAlphaValue(0.0);
                        new.holder.animator().setAlphaValue(1.0);
                    }
                    new
                }
            };
            self.rows.push(view);
        }
        for gone in old {
            gone.holder.removeFromSuperview();
        }
    }

    /// `most` is the room that there is. Longer lists scroll.
    fn arrange(&mut self, main: MainThreadMarker, width: f64, most: f64, lively: bool) -> f64 {
        // Rows that belong together closely have no lines between them.
        let lines = if self.scroll.is_some() {
            0
        } else {
            self.rows.len().saturating_sub(1)
        };
        while self.lines.len() > lines {
            self.lines.pop().expect("there is one").removeFromSuperview();
        }
        while self.lines.len() < lines {
            let line = line(main);
            self.sheet.addSubview(&line);
            self.lines.push(line);
        }
        let around = if self.scroll.is_some() { 6.0 } else { 0.0 };
        let mut y = around;
        for (index, row) in self.rows.iter().enumerate() {
            let height = row.arrange(width, self.scroll.is_some());
            put(&row.holder, rect(0.0, y, width, height), lively);
            y += height;
            if let Some(line) = self.lines.get(index) {
                let left = row.text_left();
                put(line, rect(left, y, width - left - 14.0, 1.0), lively);
            }
        }
        y += around;
        let shown = y.min(most);
        put(&self.sheet, rect(0.0, 0.0, width, y), lively);
        if let Some(scroll) = &self.scroll {
            scroll.setHasVerticalScroller(y > shown);
            scroll.setFrame(rect(0.0, 0.0, width, shown));
        }
        if let Some(card) = &self.card {
            put(card, rect(0.0, 0.0, width, shown), lively);
        }
        shown
    }
}

fn rows(part: &Part) -> &[Row] {
    match part {
        Part::Group(rows) | Part::Tree(rows) => rows,
        Part::Plain(row) => std::slice::from_ref(row),
        _ => &[],
    }
}

impl Drawn {
    fn new(main: MainThreadMarker, part: &Part) -> Self {
        let sheet = Sheet::new(main);
        let holder = view(&*sheet);
        let label = |text: &str| {
            let label = words(main, text, Font::Label, false);
            holder.addSubview(&label);
            label
        };
        let pressed = |tool: &Tool| {
            let (button, handler) = row::tool_button(main, tool);
            holder.addSubview(&button);
            (button, handler)
        };
        let big = |name: &str, size: f64, color: &NSColor| {
            let image = NSImageView::new(main);
            image.setImage(text::symbol(name, size, NSFontWeight::from(0.0)).as_deref());
            image.setContentTintColor(Some(color));
            image.setAccessibilityElement(false);
            holder.addSubview(&image);
            image
        };
        let inside = match part {
            Part::Group(_) | Part::Tree(_) | Part::Plain(_) => {
                let mut inside = Rows::new(main, &holder, part);
                inside.update(main, rows(part), false);
                Inside::Rows(Box::new(inside))
            }
            Part::Note {
                words: text,
                tone,
                centred,
            } => {
                let font = match tone {
                    Tone::Small => Font::Small,
                    Tone::Strong => Font::Strong,
                    _ => Font::Body,
                };
                let note = words(main, text, font, true);
                let color = match tone {
                    Tone::Bad => NSColor::systemRedColor(),
                    Tone::Strong => NSColor::labelColor(),
                    _ => NSColor::secondaryLabelColor(),
                };
                note.setTextColor(Some(&color));
                if *centred {
                    note.setAlignment(NSTextAlignment::Center);
                }
                holder.addSubview(&note);
                Inside::Text(note)
            }
            Part::Label(text) => Inside::Text(label(text)),
            Part::Field {
                name,
                value,
                hint,
                typed,
                ..
            } => {
                let handler = Handler::new(main, Does::Typed(*typed));
                let field = NSTextField::textFieldWithString(&NSString::from_str(value), main);
                field.setPlaceholderString(Some(&NSString::from_str(hint)));
                field.setControlSize(NSControlSize::Large);
                field.setFont(Some(&text::font(Font::Body)));
                field.setBezelStyle(NSTextFieldBezelStyle::RoundedBezel);
                field.setAccessibilityLabel(Some(&NSString::from_str(name)));
                // SAFETY: the handler is kept next to the field.
                unsafe { field.setDelegate(Some(ProtocolObject::from_ref(&*handler))) };
                holder.addSubview(&field);
                Inside::Field {
                    label: label(name),
                    field,
                    _handler: handler,
                }
            }
            Part::Area { name, value } => {
                let handler = Handler::new(main, Does::Typed(Typed::Field));
                let scroll = NSTextView::scrollableTextView(main);
                let text = scroll
                    .documentView()
                    .and_then(|text| text.downcast::<NSTextView>().ok());
                let text = text.expect("macOS made it so");
                text.setString(&NSString::from_str(value));
                text.setFont(Some(&text::font(Font::Body)));
                text.setRichText(false);
                text.setAllowsUndo(true);
                text.setTextContainerInset(NSSize::new(10.0, 12.0));
                text.setDrawsBackground(false);
                // Codes and links must arrive as they were written.
                text.setAutomaticQuoteSubstitutionEnabled(false);
                text.setAutomaticDashSubstitutionEnabled(false);
                text.setAutomaticTextReplacementEnabled(false);
                text.setAccessibilityLabel(Some(&NSString::from_str(name)));
                text.setDelegate(Some(ProtocolObject::from_ref(&*handler)));
                scroll.setDrawsBackground(false);
                scroll.setScrollerStyle(NSScrollerStyle::Overlay);
                scroll.setAutohidesScrollers(true);
                scroll.setBorderType(NSBorderType::NoBorder);
                let card = card(main);
                card.setFrame(rect(0.0, 24.0, 10.0, 180.0));
                card.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
                holder.addSubview(&card);
                holder.addSubview(&scroll);
                Inside::Area {
                    label: label(name),
                    scroll,
                    text,
                    _handler: handler,
                }
            }
            Part::Choice { name, chooses, .. } => {
                let handler = Handler::new(main, Does::Choose(chooses.clone()));
                let choice = NSSegmentedControl::new(main);
                choice.setSegmentDistribution(NSSegmentDistribution::FillEqually);
                choice.setControlSize(NSControlSize::Large);
                choice.setAccessibilityLabel(Some(&NSString::from_str(name)));
                handler.hears(&choice);
                holder.addSubview(&choice);
                Inside::Choice(choice, handler)
            }
            Part::Volume(volume) => {
                let handler = Handler::new(main, Does::Volume);
                let slider = NSSlider::new(main);
                slider.setMinValue(0.0);
                slider.setMaxValue(100.0);
                slider.setDoubleValue(f64::from(*volume));
                slider.setAccessibilityLabel(Some(ns_string!("Volume")));
                handler.hears(&slider);
                holder.addSubview(&slider);
                Inside::Volume(slider, handler)
            }
            Part::Tools { tools, .. } => Inside::Tools(tools.iter().map(pressed).collect()),
            Part::Bar { .. } => {
                let bar = row::bar(main);
                bar.setControlSize(NSControlSize::Large);
                holder.addSubview(&bar);
                Inside::Bar(bar)
            }
            Part::Numbers(..) => {
                let number = || {
                    let number = words(main, "", Font::Body, false);
                    number.setTextColor(Some(&NSColor::secondaryLabelColor()));
                    holder.addSubview(&number);
                    number
                };
                let (left, right) = (number(), number());
                right.setAlignment(NSTextAlignment::Right);
                Inside::Numbers(left, right)
            }
            Part::Drop { .. } => {
                let place = Drop::new(main);
                holder.addSubview(&place);
                let arrow = big("square.and.arrow.up", 24.0, &NSColor::controlAccentColor());
                let title = words(main, "", Font::Strong, false);
                title.setAlignment(NSTextAlignment::Center);
                let note = words(main, "Anywhere in this window", Font::Small, false);
                note.setAlignment(NSTextAlignment::Center);
                note.setTextColor(Some(&NSColor::secondaryLabelColor()));
                holder.addSubview(&title);
                holder.addSubview(&note);
                Inside::Drop {
                    place,
                    arrow,
                    title,
                    note,
                }
            }
            Part::Tiles(tiles) => Inside::Tiles(
                tiles
                    .iter()
                    .map(|tile| {
                        let handler = Handler::new(main, Does::Say(tile.does.clone()));
                        let button = NSButton::new(main);
                        // macOS leaves no room between a symbol and its word.
                        button.setTitle(&NSString::from_str(&format!(" {}", tile.label)));
                        button.setAccessibilityLabel(Some(&NSString::from_str(tile.label)));
                        button.setImage(text::symbol(tile.symbol, 14.0, NSFontWeight::from(0.0)).as_deref());
                        button.setImagePosition(NSCellImagePosition::ImageLeading);
                        button.setImageHugsTitle(true);
                        look(&button, false);
                        handler.hears(&button);
                        holder.addSubview(&button);
                        (button, handler)
                    })
                    .collect(),
            ),
            Part::People(_) => Inside::People(Vec::new()),
            Part::Face(name, _) => {
                let own = bs_core::dirs::data_dir().map(|dir| dir.join("picture.jpg"));
                holder.addSubview(&row::face(main, name, own.as_deref(), 84.0));
                Inside::Face
            }
            Part::Qr { .. } => {
                let code = Qr::new(main);
                code.setAccessibilityElement(true);
                code.setAccessibilityLabel(Some(ns_string!("QR code")));
                holder.addSubview(&code);
                Inside::Qr(code)
            }
            Part::Mark(end) => {
                let (name, color) = match end {
                    End::Good => ("checkmark.circle.fill", NSColor::systemGreenColor()),
                    End::Bad => ("exclamationmark.circle.fill", NSColor::systemOrangeColor()),
                    End::Stopped => ("stop.circle.fill", NSColor::secondaryLabelColor()),
                };
                Inside::Symbol(big(name, 56.0, &color))
            }
            Part::Sign { symbol, .. } => Inside::Symbol(big(symbol, 34.0, &NSColor::secondaryLabelColor())),
        };
        let mut made = Self {
            part: part.clone(),
            view: holder,
            inside,
            new: true,
        };
        made.fill(main, part, false);
        if !still() {
            match (&made.inside, part) {
                (Inside::Symbol(image), Part::Mark(end)) => motion::land(image, *end == End::Bad),
                (Inside::Symbol(image), Part::Sign { breathes: true, .. }) => motion::breathe(image),
                _ => {}
            }
        }
        made
    }

    fn can_become(&self, part: &Part) -> bool {
        match (&self.part, part) {
            (
                Part::Note {
                    tone: a, centred: b, ..
                },
                Part::Note { tone, centred, .. },
            ) => (a, b) == (tone, centred),
            (Part::Field { name: a, .. }, Part::Field { name, .. }) => a == name,
            (
                Part::Choice {
                    name: a, options: b, ..
                },
                Part::Choice { name, options, .. },
            ) => (a, b) == (name, options),
            (Part::Tools { tools: old, .. }, Part::Tools { tools, .. }) => old.len() == tools.len(),
            (Part::Tiles(old), Part::Tiles(new)) => old == new,
            (Part::Face(..) | Part::Mark(_) | Part::Sign { .. }, new) => self.part == *new,
            (old, new) => discriminant(old) == discriminant(new),
        }
    }

    fn fill(&mut self, main: MainThreadMarker, part: &Part, lively: bool) {
        match (&mut self.inside, part) {
            (Inside::Rows(inside), part) => inside.update(main, rows(part), lively),
            (Inside::Text(label), Part::Note { words, .. } | Part::Label(words)) => text::set(label, words),
            (Inside::Field { field, .. }, Part::Field { value, .. }) => text::set(field, value),
            (Inside::Area { text, .. }, Part::Area { value, .. }) => {
                let value = NSString::from_str(value);
                if *text.string() != *value {
                    text.setString(&value);
                }
            }
            (
                Inside::Choice(choice, handler),
                Part::Choice {
                    options,
                    chosen,
                    chooses,
                    ..
                },
            ) => {
                handler.set(Does::Choose(chooses.clone()));
                if choice.segmentCount() != options.len() as isize {
                    choice.setSegmentCount(options.len() as isize);
                    for (index, option) in options.iter().enumerate() {
                        choice.setLabel_forSegment(&NSString::from_str(option), index as isize);
                    }
                }
                if choice.selectedSegment() != *chosen as isize {
                    choice.setSelectedSegment(*chosen as isize);
                }
            }
            (Inside::Tools(buttons), Part::Tools { tools, .. }) => {
                for ((button, handler), tool) in buttons.iter().zip(tools) {
                    row::set_tool(button, handler, tool);
                }
            }
            (Inside::Bar(bar), Part::Bar { name, done }) => {
                bar.setDoubleValue(*done);
                bar.setAccessibilityLabel(Some(&NSString::from_str(name)));
            }
            (Inside::Numbers(left, right), Part::Numbers(first, second)) => {
                text::set(left, first);
                text::set(right, second);
            }
            (
                Inside::Drop {
                    place, arrow, title, ..
                },
                Part::Drop { over, .. },
            ) => {
                let before = matches!(self.part, Part::Drop { over: true, .. });
                place.set(*over);
                text::set(title, if *over { "Drop to add" } else { "Drop files or folders" });
                if *over != before && !still() {
                    motion::lift(arrow, *over);
                }
            }
            (Inside::People(shown), Part::People(people)) => {
                let same = shown.len() == people.len() && matches!(&self.part, Part::People(old) if old == people);
                if !same {
                    for face in shown.drain(..) {
                        for part in [&*face.picture, &face.name, &face.button] {
                            part.removeFromSuperview();
                        }
                    }
                    for person in people {
                        let picture = row::face(main, &person.name, person.picture.as_deref(), 48.0);
                        let name = words(main, &person.name, Font::Small, false);
                        name.setAlignment(NSTextAlignment::Center);
                        name.setAccessibilityElement(false);
                        let handler = Handler::new(main, Does::Say(Message::To(person.id.clone())));
                        let button = RowButton::new(main, 14.0);
                        let spoken = format!("Send files to {}, {}", person.name, about(person));
                        button.setAccessibilityLabel(Some(&NSString::from_str(&spoken)));
                        button.setToolTip(Some(&NSString::from_str(&about(person))));
                        handler.hears(&button);
                        for part in [&*picture, &name, &button] {
                            self.view.addSubview(part);
                        }
                        shown.push(Face {
                            picture,
                            name,
                            button,
                            _handler: handler,
                        });
                    }
                }
            }
            (Inside::Qr(code), Part::Qr { text, .. }) => code.set(text),
            _ => {}
        }
        self.part = part.clone();
    }

    /// Puts everything in its place, and returns the height.
    fn arrange(&mut self, main: MainThreadMarker, width: f64, most: f64, lively: bool) -> f64 {
        let half = |count: usize| (width - 10.0 * (count as f64 - 1.0)) / count as f64;
        match (&mut self.inside, &self.part) {
            (Inside::Rows(inside), _) => inside.arrange(main, width, most, lively),
            (Inside::Text(label), _) => {
                let high = text::height(label, width);
                label.setFrame(rect(-2.0, 0.0, width + 4.0, high));
                high
            }
            (Inside::Field { label, field, .. }, _) => {
                label.setFrame(rect(-2.0, 0.0, width + 4.0, 17.0));
                let high = field.intrinsicContentSize().height;
                field.setFrame(rect(0.0, 24.0, width, high));
                24.0 + high
            }
            (Inside::Area { label, scroll, .. }, _) => {
                label.setFrame(rect(-2.0, 0.0, width + 4.0, 17.0));
                scroll.setFrame(rect(0.0, 24.0, width, 180.0));
                204.0
            }
            (Inside::Choice(choice, _), _) => {
                choice.setFrame(rect(0.0, 0.0, width, 32.0));
                32.0
            }
            (Inside::Volume(slider, _), _) => {
                slider.setFrame(rect(0.0, 0.0, width, 24.0));
                24.0
            }
            (Inside::Tools(buttons), Part::Tools { centred, .. }) => {
                let sizes: Vec<f64> = buttons.iter().map(|(button, _)| button.frame().size.width).collect();
                let all = sizes.iter().sum::<f64>() + 16.0 * (sizes.len() as f64 - 1.0);
                let mut x = if *centred { ((width - all) / 2.0).round() } else { -2.0 };
                for ((button, _), wide) in buttons.iter().zip(sizes) {
                    button.setFrame(rect(x, 0.0, wide, 20.0));
                    x += wide + 16.0;
                }
                20.0
            }
            (Inside::Bar(bar), _) => {
                bar.setFrame(rect(0.0, 0.0, width, 12.0));
                12.0
            }
            (Inside::Numbers(left, right), _) => {
                left.setFrame(rect(-2.0, 0.0, width / 2.0, 17.0));
                right.setFrame(rect(width / 2.0 + 2.0, 0.0, width / 2.0, 17.0));
                17.0
            }
            (
                Inside::Drop {
                    place,
                    arrow,
                    title,
                    note,
                },
                Part::Drop { height, .. },
            ) => {
                put(place, rect(0.0, 0.0, width, *height), lively);
                let top = ((height - 74.0) / 2.0).round();
                put(arrow, rect(0.0, top, width, 30.0), lively);
                put(title, rect(0.0, top + 38.0, width, 17.0), lively);
                put(note, rect(0.0, top + 57.0, width, 15.0), lively);
                *height
            }
            (Inside::Tiles(buttons), _) => {
                let wide = half(buttons.len());
                for (index, (button, _)) in buttons.iter().enumerate() {
                    button.setFrame(rect(index as f64 * (wide + 10.0), 0.0, wide, 34.0));
                }
                34.0
            }
            (Inside::People(shown), _) => {
                let wide = (width / shown.len().max(1) as f64).min(80.0);
                let start = ((width - wide * shown.len() as f64) / 2.0).round();
                for (index, face) in shown.iter().enumerate() {
                    let x = start + index as f64 * wide;
                    face.picture.setFrame(rect(x + (wide - 48.0) / 2.0, 6.0, 48.0, 48.0));
                    face.name.setFrame(rect(x, 58.0, wide, 15.0));
                    face.button.setFrame(rect(x + 2.0, 0.0, wide - 4.0, 78.0));
                }
                78.0
            }
            (Inside::Face, _) => {
                for face in self.view.subviews() {
                    face.setFrameOrigin(NSPoint::new(((width - 84.0) / 2.0).round(), 0.0));
                }
                84.0
            }
            (Inside::Qr(code), Part::Qr { side, .. }) => {
                code.setFrame(rect(((width - side) / 2.0).round(), 0.0, *side, *side));
                *side
            }
            (Inside::Symbol(image), Part::Mark(_)) => {
                image.setFrame(rect(0.0, 6.0, width, 72.0));
                84.0
            }
            (Inside::Symbol(image), _) => {
                image.setFrame(rect(0.0, 20.0, width, 48.0));
                74.0
            }
            _ => 0.0,
        }
    }
}

/// Liquid Glass where macOS has it, and its normal buttons before that
pub fn look(button: &NSButton, main: bool) {
    button.setControlSize(NSControlSize::Large);
    if available!(macos = 26.0) {
        button.setBezelStyle(NSBezelStyle::Glass);
        button.setBorderShape(NSControlBorderShape::Capsule);
        if main {
            button.setTintProminence(NSTintProminence::Primary);
        }
    } else {
        button.setBezelStyle(NSBezelStyle::Push);
    }
    if main {
        button.setBezelColor(Some(&NSColor::controlAccentColor()));
    }
}

impl Pushed {
    fn new(main: MainThreadMarker, button: &Button) -> Self {
        let handler = Handler::new(main, Does::Say(button.does.clone()));
        let pushed = NSButton::new(main);
        look(&pushed, button.main);
        pushed.setFont(Some(&text::font(Font::Strong)));
        handler.hears(&pushed);
        let wheel = NSProgressIndicator::new(main);
        wheel.setStyle(NSProgressIndicatorStyle::Spinning);
        wheel.setControlSize(NSControlSize::Small);
        wheel.setDisplayedWhenStopped(false);
        pushed.addSubview(&wheel);
        let made = Self {
            button: pushed,
            handler,
            wheel,
        };
        made.fill(button);
        made
    }

    fn fill(&self, button: &Button) {
        self.handler.set(Does::Say(button.does.clone()));
        let label = NSString::from_str(&button.label);
        if *self.button.title() != *label {
            self.button.setTitle(&label);
        }
        self.button.setEnabled(button.on && !button.busy);
        self.button
            .setKeyEquivalent(if button.key { ns_string!("\r") } else { ns_string!("") });
        // SAFETY: nobody sends it anything back.
        unsafe {
            if button.busy {
                self.wheel.startAnimation(None)
            } else {
                self.wheel.stopAnimation(None)
            }
        }
    }
}

impl PageView {
    pub fn new(main: MainThreadMarker, page: &Page, notice: &str, size: NSSize, top: f64) -> Self {
        let outer = Sheet::new(main);
        let back = NSBox::new(main);
        back.setBoxType(NSBoxType::Custom);
        back.setTitlePosition(NSTitlePosition::NoTitle);
        back.setBorderWidth(0.0);
        back.setFillColor(&NSColor::windowBackgroundColor());
        let scroll = NSScrollView::new(main);
        scroll.setDrawsBackground(false);
        scroll.setScrollerStyle(NSScrollerStyle::Overlay);
        scroll.setAutohidesScrollers(true);
        scroll.setAutomaticallyAdjustsContentInsets(false);
        let canvas = Sheet::new(main);
        scroll.setDocumentView(Some(&canvas));
        let title = words(main, &page.title, Font::Title, true);
        let note = words(main, &page.note, Font::Body, true);
        note.setTextColor(Some(&NSColor::secondaryLabelColor()));
        canvas.addSubview(&title);
        canvas.addSubview(&note);
        let footer = Sheet::new(main);
        let fade = motion::fade(main);
        let said = words(main, notice, Font::Body, true);
        said.setAlignment(NSTextAlignment::Center);
        said.setTextColor(Some(&NSColor::secondaryLabelColor()));
        footer.addSubview(&fade);
        footer.addSubview(&said);
        for part in [&**back, &scroll, &footer] {
            outer.addSubview(part);
        }
        outer.setWantsLayer(true);
        let mut made = Self {
            main,
            page: Page::default(),
            notice: String::new(),
            outer,
            back,
            scroll,
            canvas,
            title,
            note,
            parts: Vec::new(),
            footer,
            fade,
            said,
            buttons: Vec::new(),
        };
        made.update(page, notice, size, top, false);
        made.scroll.contentView().scrollToPoint(NSPoint::new(0.0, -top));
        made
    }

    pub fn update(&mut self, page: &Page, notice: &str, size: NSSize, top: f64, lively: bool) {
        let main = self.main;
        let same = self.page == *page && self.notice == notice;
        if same && self.outer.frame().size == size {
            return;
        }
        if self.notice != notice && !notice.is_empty() {
            super::announce(notice);
        }
        text::set(&self.title, &page.title);
        text::set(&self.note, &page.note);
        text::set(&self.said, notice);
        // What is the same kind of thing stays, so that nothing flickers and the keyboard stays where it is.
        let mut old = std::mem::take(&mut self.parts);
        for part in &page.content {
            let known = old.iter().position(|drawn| drawn.can_become(part));
            let drawn = match known.map(|at| old.remove(at)) {
                Some(mut drawn) => {
                    drawn.new = false;
                    if drawn.part != *part {
                        drawn.fill(main, part, lively);
                    }
                    drawn
                }
                None => {
                    let drawn = Drawn::new(main, part);
                    self.canvas.addSubview(&drawn.view);
                    drawn
                }
            };
            self.parts.push(drawn);
        }
        for gone in old {
            gone.view.removeFromSuperview();
        }
        let shape = |rows: &[Vec<Button>]| -> Vec<Vec<bool>> {
            rows.iter()
                .map(|row| row.iter().map(|button| button.main).collect())
                .collect()
        };
        if shape(&self.page.buttons) == shape(&page.buttons) {
            let pushed = self.buttons.iter().flatten();
            pushed
                .zip(page.buttons.iter().flatten())
                .for_each(|(pushed, button)| pushed.fill(button));
        } else {
            for pushed in self.buttons.drain(..).flatten() {
                pushed.button.removeFromSuperview();
            }
            for row in &page.buttons {
                let row = row.iter().map(|button| {
                    let pushed = Pushed::new(main, button);
                    self.footer.addSubview(&pushed.button);
                    pushed
                });
                self.buttons.push(row.collect());
            }
        }
        (self.page, self.notice) = (page.clone(), notice.to_owned());
        if lively {
            motion::group(|| self.arrange(size, top, true));
        } else {
            self.arrange(size, top, false);
        }
    }

    fn arrange(&mut self, size: NSSize, top: f64, lively: bool) {
        let main = self.main;
        let (whole, inner) = (size.width, size.width - 2.0 * EDGE);
        self.outer.setFrameSize(size);
        self.back.setFrame(rect(0.0, 0.0, whole, size.height));

        let said = if self.notice.is_empty() {
            0.0
        } else {
            text::height(&self.said, inner) + 10.0
        };
        let rows = self.buttons.len() as f64;
        let below = if rows + said > 0.0 {
            24.0 + said + rows * (BUTTON + 8.0) + 10.0
        } else {
            12.0
        };
        put(&self.footer, rect(0.0, size.height - below, whole, below), lively);
        self.fade.setFrame(rect(0.0, 0.0, whole, below));
        put(
            &self.said,
            rect(EDGE - 2.0, 20.0, inner + 4.0, (said - 10.0).max(0.0)),
            lively,
        );
        let mut y = 24.0 + said;
        for row in &self.buttons {
            let wide = (inner - 10.0 * (row.len() as f64 - 1.0)) / row.len() as f64;
            for (index, pushed) in row.iter().enumerate() {
                let place = rect(EDGE + index as f64 * (wide + 10.0), y, wide, BUTTON);
                pushed.button.setFrame(place);
                pushed.wheel.setFrame(rect(14.0, (BUTTON - 16.0) / 2.0, 16.0, 16.0));
            }
            y += BUTTON + 8.0;
        }

        let title = text::height(&self.title, inner);
        self.title.setFrame(rect(EDGE - 2.0, 6.0, inner + 4.0, title));
        let mut y = 6.0 + title;
        if self.page.note.is_empty() {
            self.note.setFrame(rect(EDGE - 2.0, y, inner + 4.0, 0.0));
        } else {
            let high = text::height(&self.note, inner);
            self.note.setFrame(rect(EDGE - 2.0, y + 2.0, inner + 4.0, high));
            y += 2.0 + high;
        }
        y += 18.0;
        let space = match self.page.space {
            Space::Tight => 14.0,
            Space::Normal => 18.0,
            Space::Wide => 24.0,
        };
        // First everything without a limit, then a list that is too long gets what is left.
        let count = self.parts.len();
        let gap = |at: usize, parts: &[Drawn]| match &parts[at].part {
            _ if at + 1 == count => 0.0,
            Part::Label(_) => 8.0,
            Part::Choice { .. } | Part::Field { .. } if matches!(parts[at + 1].part, Part::Note { .. }) => 8.0,
            Part::Bar { .. } | Part::Numbers(..) => 8.0,
            Part::Tiles(_) if matches!(parts[at + 1].part, Part::Tiles(_)) => 10.0,
            _ => space,
        };
        let mut high: Vec<f64> = self
            .parts
            .iter_mut()
            .map(|part| part.arrange(main, inner, f64::INFINITY, lively))
            .collect();
        let all: f64 = high.iter().sum::<f64>() + (0..count).map(|at| gap(at, &self.parts)).sum::<f64>();
        let room = size.height - top - below - y;
        if all > room
            && let Some(at) = self.parts.iter().position(|part| matches!(part.part, Part::Tree(_)))
        {
            let least = (high[at] - (all - room)).max(132.0);
            high[at] = self.parts[at].arrange(main, inner, least, lively);
        }
        for (at, high) in high.iter().enumerate() {
            let place = rect(EDGE, y, inner, *high);
            let part = &mut self.parts[at];
            if part.new && lively {
                part.view.setFrame(place);
                part.view.setAlphaValue(0.0);
                part.view.animator().setAlphaValue(1.0);
            } else {
                put(&part.view, place, lively && !part.new);
            }
            part.new = false;
            y += high + gap(at, &self.parts);
        }
        let shown = size.height - top - below;
        self.canvas.setFrameSize(NSSize::new(whole, y.max(shown)));
        self.scroll.setFrame(rect(0.0, 0.0, whole, size.height));
        let insets = NSEdgeInsets {
            top,
            left: 0.0,
            bottom: below,
            right: 0.0,
        };
        self.scroll.setContentInsets(insets);
        self.scroll.setHasVerticalScroller(y > shown);
        // A page that fits stands still.
        self.scroll.setVerticalScrollElasticity(if y > shown {
            NSScrollElasticity::Automatic
        } else {
            NSScrollElasticity::None
        });
    }

    /// Where typing begins
    pub fn first(&self) -> Option<Retained<NSView>> {
        self.parts.iter().find_map(|part| match (&part.inside, &part.part) {
            (Inside::Field { field, .. }, Part::Field { first: true, .. }) => Some(view(&**field)),
            (Inside::Area { text, .. }, _) => Some(view(&**text)),
            _ => None,
        })
    }

    /// Presses the main button, if it can be pressed.
    pub fn enter(&self) {
        let button = self
            .page
            .buttons
            .iter()
            .flatten()
            .find(|button| button.key && button.on && !button.busy);
        if let Some(button) = button {
            super::say(button.does.clone());
        } else if self.page.content.iter().any(|part| {
            matches!(
                part,
                Part::Field {
                    typed: Typed::Limit,
                    ..
                }
            )
        }) {
            super::say(Message::SaveLimit);
        }
    }
}
