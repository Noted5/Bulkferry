//! What a page consists of, without a word about how macOS draws it.

use crate::model::Message;
use bf_ipc::Person;
use std::path::PathBuf;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Page {
    pub title: String,
    pub note: String,
    pub back: bool,
    /// The way to the settings, beside the title
    pub gear: bool,
    pub content: Vec<Part>,
    pub space: Space,
    /// Rows of buttons below everything, always in sight
    pub buttons: Vec<Vec<Button>>,
}

/// Between the parts
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum Space {
    Tight,
    #[default]
    Normal,
    Wide,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Button {
    pub label: String,
    pub main: bool,
    pub on: bool,
    pub busy: bool,
    /// The return key presses it.
    pub key: bool,
    pub does: Message,
}

pub fn main(label: impl Into<String>, does: Message) -> Button {
    Button {
        label: label.into(),
        main: true,
        on: true,
        busy: false,
        key: true,
        does,
    }
}

pub fn other(label: impl Into<String>, does: Message) -> Button {
    Button {
        main: false,
        key: false,
        ..main(label, does)
    }
}

impl Button {
    pub fn on(self, on: bool) -> Self {
        Self { on, ..self }
    }
    pub fn busy(self, busy: bool) -> Self {
        Self { busy, ..self }
    }
    pub fn no_key(self) -> Self {
        Self { key: false, ..self }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Part {
    Group(Vec<Row>),
    /// A long list. If the page has no room for it, it scrolls for itself.
    Tree(Vec<Row>),
    /// A row without anything around it
    Plain(Box<Row>),
    Note {
        words: String,
        tone: Tone,
        centred: bool,
    },
    Label(String),
    Field {
        name: String,
        value: String,
        hint: String,
        typed: Typed,
        /// The first one gets the keyboard.
        first: bool,
    },
    /// Several lines
    Area {
        name: String,
        value: String,
    },
    Choice {
        name: String,
        options: Vec<String>,
        chosen: usize,
        chooses: Chooses,
    },
    Volume(u8),
    Tools {
        tools: Vec<Tool>,
        centred: bool,
    },
    Bar {
        name: String,
        /// 0 to 1
        done: f64,
    },
    /// Left and right
    Numbers(String, String),
    Drop {
        over: bool,
        height: f64,
    },
    Tiles(Vec<Tile>),
    People(Vec<Person>),
    /// The own picture. The number changes with it.
    Face(String, u32),
    Qr {
        text: String,
        side: f64,
    },
    Mark(End),
    /// A large quiet sign, such as for waiting
    Sign {
        symbol: &'static str,
        breathes: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Tone {
    Normal,
    Small,
    Strong,
    Bad,
}

/// How a transfer ended
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum End {
    Good,
    Bad,
    Stopped,
}

/// Which text changes
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Typed {
    Field,
    Code,
    Days,
    Limit,
}

/// Which answer changes
#[derive(Debug, Clone, PartialEq)]
pub enum Chooses {
    Zip,
    Replace,
    Lifetime,
    Sort,
    Existing,
    Limit,
    Theme,
    Trust(String),
}

/// A small button that looks like a link
#[derive(Debug, Clone, PartialEq)]
pub struct Tool {
    pub label: String,
    /// What it does, for somebody who does not see where it stands
    pub name: String,
    pub on: bool,
    pub does: Message,
}

pub fn tool(label: &str, name: &str, does: Message) -> Tool {
    Tool {
        label: label.into(),
        name: name.into(),
        on: true,
        does,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Tile {
    pub symbol: &'static str,
    pub label: &'static str,
    pub does: Message,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// Tells rows apart while they come and go
    pub key: String,
    pub lead: Lead,
    pub title: String,
    pub detail: String,
    pub bad: bool,
    /// Long words get more lines instead of dots.
    pub wrap: bool,
    /// Percent of something that runs, instead of the detail
    pub bar: Option<f64>,
    /// Somebody chooses it, among others.
    pub check: Option<bool>,
    /// How far it stands to the right, in steps
    pub depth: usize,
    pub tail: Tail,
    /// What a click does
    pub does: Option<Message>,
    /// What is read out, if it is not the title
    pub spoken: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Lead {
    None,
    /// A symbol to press, such as for a sound
    Play(Tool),
    Symbol(&'static str),
    Alarm,
    Face {
        name: String,
        picture: Option<PathBuf>,
        side: f64,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Tail {
    None,
    /// It leads to another page.
    Chevron,
    Words(String),
    Tool(Tool),
    /// A symbol to press
    Symbol(&'static str, Tool),
    Switch(bool, Message),
    /// A copy sign, because a click copies the row
    Copy,
}

impl Row {
    pub fn new(title: impl Into<String>, detail: impl Into<String>) -> Self {
        let title = title.into();
        Self {
            key: title.clone(),
            lead: Lead::None,
            title,
            detail: detail.into(),
            bad: false,
            wrap: false,
            bar: None,
            check: None,
            depth: 0,
            tail: Tail::None,
            does: None,
            spoken: None,
        }
    }
    pub fn key(self, key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            ..self
        }
    }
    pub fn symbol(self, symbol: &'static str) -> Self {
        Self {
            lead: Lead::Symbol(symbol),
            ..self
        }
    }
    pub fn alarm(self, alarm: bool) -> Self {
        if alarm {
            Self {
                lead: Lead::Alarm,
                ..self
            }
        } else {
            self
        }
    }
    pub fn face(self, person: &Person, side: f64) -> Self {
        let (name, picture) = (person.name.clone(), person.picture.clone());
        Self {
            lead: Lead::Face { name, picture, side },
            ..self
        }
    }
    pub fn wrap(self) -> Self {
        Self { wrap: true, ..self }
    }
    pub fn tail(self, tail: Tail) -> Self {
        Self { tail, ..self }
    }
    pub fn tool(self, tool: Tool) -> Self {
        self.tail(Tail::Tool(tool))
    }
    /// Leads to another page
    pub fn next(self, does: Message) -> Self {
        Self {
            does: Some(does),
            tail: Tail::Chevron,
            ..self
        }
    }
    pub fn does(self, does: Message) -> Self {
        Self {
            does: Some(does),
            ..self
        }
    }
    pub fn switch(self, on: bool, does: Message) -> Self {
        Self {
            wrap: true,
            ..self.tail(Tail::Switch(on, does))
        }
    }
    pub fn play(self, tool: Tool) -> Self {
        Self {
            lead: Lead::Play(tool),
            ..self
        }
    }
    pub fn spoken(self, words: String) -> Self {
        Self {
            spoken: Some(words),
            ..self
        }
    }
}

pub fn note(words: impl Into<String>) -> Part {
    Part::Note {
        words: words.into(),
        tone: Tone::Normal,
        centred: false,
    }
}
pub fn centred(words: impl Into<String>) -> Part {
    toned(words, Tone::Normal)
}
pub fn toned(words: impl Into<String>, tone: Tone) -> Part {
    Part::Note {
        words: words.into(),
        tone,
        centred: true,
    }
}
pub fn bad(words: impl Into<String>) -> Part {
    Part::Note {
        words: words.into(),
        tone: Tone::Bad,
        centred: false,
    }
}
pub fn label(words: &str) -> Part {
    Part::Label(words.into())
}
pub fn link(label: &str, does: Message) -> Part {
    Part::Tools {
        tools: vec![tool(label, label, does)],
        centred: true,
    }
}
