//! One row of a list

use super::parts::{Does, Handler, RowButton, Sheet, rect, view};
use super::text::{self, Font, words};
use crate::page::{Lead, Row, Tail, Tool};
use objc2::rc::Retained;
use objc2::{AnyThread as _, MainThreadMarker};
use objc2_app_kit::*;
use objc2_foundation::*;
use std::path::Path;

const EDGE: f64 = 14.0;

#[derive(Debug)]
pub struct RowView {
    pub row: Row,
    pub holder: Retained<Sheet>,
    button: Option<(Retained<RowButton>, Retained<Handler>)>,
    check: Option<(Retained<NSButton>, Retained<Handler>)>,
    lead: Option<(Retained<NSView>, Option<Retained<Handler>>, f64)>,
    title: Retained<NSTextField>,
    detail: Retained<NSTextField>,
    bar: Option<Retained<NSProgressIndicator>>,
    tail: Option<(Retained<NSView>, Option<Retained<Handler>>)>,
}

/// Whether the same views can show both
fn alike(old: &Row, new: &Row) -> bool {
    let lead = match (&old.lead, &new.lead) {
        (Lead::Play(_), Lead::Play(_)) => true,
        (old, new) => old == new,
    };
    let tail = match (&old.tail, &new.tail) {
        (Tail::Tool(old), Tail::Tool(new)) => old.label == new.label,
        (Tail::Symbol(old, _), Tail::Symbol(new, _)) => old == new,
        (old, new) => std::mem::discriminant(old) == std::mem::discriminant(new),
    };
    lead && tail
        && old.key == new.key
        && old.check.is_some() == new.check.is_some()
        && old.does.is_some() == new.does.is_some()
        && old.bar.is_some() == new.bar.is_some()
        && old.wrap == new.wrap
        && old.depth == new.depth
}

/// A button that is only a symbol
fn symbol_button(main: MainThreadMarker, symbol: &str, tool: &Tool) -> (Retained<NSButton>, Retained<Handler>) {
    let handler = Handler::new(main, Does::Say(tool.does.clone()));
    let button = NSButton::new(main);
    button.setBordered(false);
    button.setTitle(&NSString::new());
    button.setImage(text::symbol(symbol, 12.0, NSFontWeight::from(0.3)).as_deref());
    button.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
    let name = NSString::from_str(&tool.name);
    button.setAccessibilityLabel(Some(&name));
    button.setToolTip(Some(&name));
    handler.hears(&button);
    (button, handler)
}

/// Looks like a link
pub fn tool_button(main: MainThreadMarker, tool: &Tool) -> (Retained<NSButton>, Retained<Handler>) {
    let handler = Handler::new(main, Does::Say(tool.does.clone()));
    let button = NSButton::new(main);
    button.setBordered(false);
    set_tool(&button, &handler, tool);
    handler.hears(&button);
    (button, handler)
}

pub fn set_tool(button: &NSButton, handler: &Handler, tool: &Tool) {
    handler.set(Does::Say(tool.does.clone()));
    if !tool.label.is_empty() {
        button.setFont(Some(&text::font(Font::Body)));
        button.setTitle(&NSString::from_str(&tool.label));
        button.setContentTintColor(Some(&NSColor::controlAccentColor()));
        button.sizeToFit();
    }
    button.setEnabled(tool.on);
    button.setAccessibilityLabel(Some(&NSString::from_str(&tool.name)));
}

/// The picture of a person, or the first letter of the name
pub fn face(main: MainThreadMarker, name: &str, picture: Option<&Path>, side: f64) -> Retained<NSView> {
    let round = NSBox::new(main);
    round.setBoxType(NSBoxType::Custom);
    round.setBorderWidth(0.0);
    round.setTitlePosition(NSTitlePosition::NoTitle);
    round.setCornerRadius(side / 2.0);
    round.setContentViewMargins(NSSize::new(0.0, 0.0));
    round.setFillColor(&NSColor::controlAccentColor().colorWithAlphaComponent(0.18));
    round.setFrame(rect(0.0, 0.0, side, side));
    let path = picture.map(|path| NSString::from_str(&path.to_string_lossy()));
    let image = path.and_then(|path| NSImage::initWithContentsOfFile(NSImage::alloc(), &path));
    if let Some(image) = image {
        let shown = NSImageView::imageViewWithImage(&image, main);
        shown.setImageScaling(NSImageScaling::ScaleAxesIndependently);
        shown.setFrame(rect(0.0, 0.0, side, side));
        shown.setWantsLayer(true);
        if let Some(layer) = shown.layer() {
            layer.setCornerRadius(side / 2.0);
            layer.setMasksToBounds(true);
        }
        round.addSubview(&shown);
    } else {
        let letter = name
            .trim()
            .chars()
            .next()
            .map(|letter| letter.to_uppercase().to_string());
        let letter = words(main, &letter.unwrap_or_default(), Font::Letter(side * 0.42), false);
        letter.setTextColor(Some(&NSColor::controlAccentColor()));
        letter.setAlignment(NSTextAlignment::Center);
        let high = text::height(&letter, side);
        letter.setFrame(rect(0.0, ((side - high) / 2.0).round(), side, high));
        round.addSubview(&letter);
    }
    round.setAccessibilityElement(false);
    view(&*round)
}

impl RowView {
    pub fn new(main: MainThreadMarker, row: &Row) -> Self {
        let holder = Sheet::new(main);
        let small = row.check.is_some() && row.detail.is_empty() || row.depth > 0;
        let title = words(
            main,
            &row.title,
            if small { Font::Body } else { Font::Strong },
            row.wrap,
        );
        let font = if row.title.is_empty() { Font::Body } else { Font::Small };
        let detail = words(main, &row.detail, font, row.wrap);
        if row.title.is_empty() {
            // A text that somebody sent. It can be selected, but nothing in it is opened.
            detail.setSelectable(true);
        } else {
            detail.setTextColor(Some(&NSColor::secondaryLabelColor()));
        }
        holder.addSubview(&title);
        holder.addSubview(&detail);
        let bar = row.bar.map(|_| {
            let bar = bar(main);
            holder.addSubview(&bar);
            bar
        });
        let lead = match &row.lead {
            Lead::None => None,
            Lead::Symbol(_) | Lead::Alarm => {
                let (name, color) = match row.lead {
                    Lead::Symbol(name) => (name, NSColor::secondaryLabelColor()),
                    _ => ("exclamationmark.triangle.fill", NSColor::systemOrangeColor()),
                };
                let image = NSImageView::new(main);
                image.setImage(text::symbol(name, 15.0, NSFontWeight::from(0.0)).as_deref());
                image.setContentTintColor(Some(&color));
                image.setAccessibilityElement(false);
                Some((view(&*image), None, 24.0))
            }
            Lead::Play(tool) => {
                let (button, handler) = symbol_button(main, "play.fill", tool);
                Some((view(&*button), Some(handler), 24.0))
            }
            Lead::Face { name, picture, side } => Some((face(main, name, picture.as_deref(), *side), None, *side)),
        };
        if let Some((lead, ..)) = &lead {
            holder.addSubview(lead);
        }
        let button = row.does.as_ref().map(|does| {
            let handler = Handler::new(main, Does::Say(does.clone()));
            let button = RowButton::new(main, 12.0);
            handler.hears(&button);
            holder.addSubview(&button);
            (button, handler)
        });
        let check = row.check.zip(row.does.as_ref()).map(|(_, does)| {
            let handler = Handler::new(main, Does::Say(does.clone()));
            let check = NSButton::new(main);
            check.setButtonType(NSButtonType::Switch);
            check.setTitle(&NSString::new());
            handler.hears(&check);
            holder.addSubview(&check);
            (check, handler)
        });
        let tail: Option<(Retained<NSView>, _)> = match &row.tail {
            Tail::None => None,
            Tail::Chevron | Tail::Copy => {
                let copy = row.tail == Tail::Copy;
                let image = NSImageView::new(main);
                let (name, size) = if copy {
                    ("doc.on.doc", 13.0)
                } else {
                    ("chevron.right", 11.0)
                };
                image.setImage(text::symbol(name, size, NSFontWeight::from(0.3)).as_deref());
                image.setContentTintColor(Some(&NSColor::tertiaryLabelColor()));
                image.setAccessibilityElement(false);
                image.setFrameSize(NSSize::new(18.0, 18.0));
                Some((view(&*image), None))
            }
            Tail::Words(text) => {
                let label = words(main, text, Font::Small, false);
                label.setTextColor(Some(&NSColor::secondaryLabelColor()));
                label.sizeToFit();
                Some((view(&*label), None))
            }
            Tail::Tool(tool) => {
                let (button, handler) = tool_button(main, tool);
                Some((view(&*button), Some(handler)))
            }
            Tail::Symbol(symbol, tool) => {
                let (button, handler) = symbol_button(main, symbol, tool);
                button.setFrameSize(NSSize::new(24.0, 24.0));
                Some((view(&*button), Some(handler)))
            }
            Tail::Switch(_, does) => {
                let handler = Handler::new(main, Does::Say(does.clone()));
                let switch = NSSwitch::new(main);
                handler.hears(&switch);
                switch.sizeToFit();
                Some((view(&*switch), Some(handler)))
            }
        };
        if let Some((tail, _)) = &tail {
            holder.addSubview(tail);
        }
        let mut made = Self {
            row: row.clone(),
            holder,
            button,
            check,
            lead,
            title,
            detail,
            bar,
            tail,
        };
        made.fill(row);
        made
    }

    /// Returns false if it needs new views.
    pub fn update(&mut self, row: &Row) -> bool {
        if self.row == *row {
            return true;
        }
        if !alike(&self.row, row) {
            return false;
        }
        self.fill(row);
        true
    }

    fn fill(&mut self, row: &Row) {
        text::set(&self.title, &row.title);
        text::set(&self.detail, &row.detail);
        if !row.title.is_empty() {
            let color = if row.bad {
                NSColor::systemRedColor()
            } else {
                NSColor::secondaryLabelColor()
            };
            self.detail.setTextColor(Some(&color));
        }
        let spoken = match (&row.spoken, row.detail.is_empty()) {
            (Some(spoken), _) => spoken.clone(),
            (None, true) => row.title.clone(),
            (None, false) => format!("{}, {}", row.title, row.detail),
        };
        let spoken = NSString::from_str(&spoken);
        if let (Some(bar), Some(done)) = (&self.bar, row.bar) {
            bar.setDoubleValue(done);
        }
        if let (Some((button, handler)), Some(does)) = (&self.button, &row.does) {
            handler.set(Does::Say(does.clone()));
            // With a box, the box is what is read out.
            button.setAccessibilityElement(self.check.is_none());
            button.setAccessibilityLabel(Some(&spoken));
            for text in [&self.title, &self.detail] {
                text.setAccessibilityElement(false);
            }
        }
        if let (Some((check, handler)), Some(on), Some(does)) = (&self.check, row.check, &row.does) {
            handler.set(Does::Say(does.clone()));
            check.setState(state(on));
            check.setAccessibilityLabel(Some(&spoken));
        }
        if let (Some((lead, Some(handler), _)), Lead::Play(tool)) = (&self.lead, &row.lead) {
            handler.set(Does::Say(tool.does.clone()));
            lead.setToolTip(Some(&NSString::from_str(&tool.name)));
        }
        match (&self.tail, &row.tail) {
            (Some((tail, _)), Tail::Words(words)) => {
                if let Some(label) = tail.downcast_ref::<NSTextField>() {
                    text::set(label, words);
                    label.sizeToFit();
                }
            }
            (Some((tail, Some(handler))), Tail::Tool(tool) | Tail::Symbol(_, tool)) => {
                if let Some(button) = tail.downcast_ref::<NSButton>() {
                    set_tool(button, handler, tool);
                }
            }
            (Some((tail, Some(handler))), Tail::Switch(on, does)) => {
                handler.set(Does::Say(does.clone()));
                if let Some(switch) = tail.downcast_ref::<NSSwitch>() {
                    if switch.state() != state(*on) {
                        switch.setState(state(*on));
                    }
                    switch.setAccessibilityLabel(Some(&spoken));
                }
            }
            _ => {}
        }
        self.row = row.clone();
    }

    /// Where the words begin. Lines between rows begin there too.
    pub fn text_left(&self) -> f64 {
        let check = if self.check.is_some() { 28.0 } else { 0.0 };
        let lead = self.lead.as_ref().map_or(0.0, |(_, _, wide)| wide + 10.0);
        EDGE + check + lead + self.row.depth as f64 * 18.0
    }

    /// Puts everything in its place, and returns the height.
    pub fn arrange(&self, width: f64, tree: bool) -> f64 {
        let left = self.text_left();
        let tail = self
            .tail
            .as_ref()
            .map_or(0.0, |(tail, _)| tail.frame().size.width + 10.0);
        let room = width - left - EDGE - tail;
        let title = if self.row.title.is_empty() {
            0.0
        } else {
            text::height(&self.title, room)
        };
        let detail = if self.row.detail.is_empty() {
            0.0
        } else {
            text::height(&self.detail, room)
        };
        let bar = if self.bar.is_some() { 14.0 } else { 0.0 };
        let gap = if title > 0.0 && detail > 0.0 { 1.0 } else { 0.0 };
        let words = title + gap + detail + bar;
        let least = match (tree, self.row.detail.is_empty(), &self.row.lead) {
            (_, _, Lead::Face { side, .. }) => side + 14.0,
            (true, _, _) => 32.0,
            (_, true, _) => 42.0,
            _ => 50.0,
        };
        let height = (words + 16.0).max(least).ceil();
        let middle = |high: f64| ((height - high) / 2.0).round();
        let top = middle(words);
        self.title.setFrame(rect(left - 2.0, top, room + 4.0, title));
        self.detail
            .setFrame(rect(left - 2.0, top + title + gap, room + 4.0, detail));
        if let Some(bar) = &self.bar {
            bar.setFrame(rect(left, top + title + 4.0, room, 6.0));
        }
        let mut x = EDGE + self.row.depth as f64 * 18.0;
        if let Some((check, _)) = &self.check {
            check.setFrame(rect(x, middle(18.0), 20.0, 18.0));
            x += 28.0;
        }
        if let Some((lead, _, wide)) = &self.lead {
            lead.setFrame(rect(x, middle(*wide), *wide, *wide));
        }
        if let Some((tail, _)) = &self.tail {
            let size = tail.frame().size;
            tail.setFrame(rect(
                width - EDGE - size.width,
                middle(size.height),
                size.width,
                size.height,
            ));
        }
        if let Some((button, _)) = &self.button {
            button.setFrame(rect(4.0, 3.0, width - 8.0, height - 6.0));
        }
        height
    }
}

pub fn state(on: bool) -> NSControlStateValue {
    if on {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    }
}

pub fn bar(main: MainThreadMarker) -> Retained<NSProgressIndicator> {
    let bar = NSProgressIndicator::new(main);
    bar.setStyle(NSProgressIndicatorStyle::Bar);
    bar.setIndeterminate(false);
    bar.setMinValue(0.0);
    bar.setMaxValue(1.0);
    bar
}
