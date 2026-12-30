//! What an admin can change while the server runs.

use crate::config;
use crate::scan::Trouble;
use crate::storage::Folders;
use serde::{Deserialize, Serialize};

pub const HOUR: i64 = 3_600_000;
pub const DAY: i64 = 24 * HOUR;
/// Whatever should stay longer can stay without an end.
pub const LONGEST: i64 = 100 * 365 * DAY;

/// Who may upload.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Uploaders {
    Admin,
    Users,
    Anyone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TypeRule {
    All,
    /// Everything except the list
    Except,
    /// Nothing but the list
    Only,
}

/// The accents of Arc UI
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(rename_all = "snake_case")]
pub enum Accent {
    Neutral,
    Violet,
    Blue,
    Green,
    Amber,
    Orange,
    Coral,
    Rose,
    /// `accent_color`
    Custom,
}

/// When the next background picture comes
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    /// Always the first one
    Never,
    /// Whenever the website is opened or loaded again
    Visit,
    /// Also with every page inside of the website
    Page,
    /// Every `slideshow` seconds
    Time,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    /// As on the device of the visitor
    System,
    Light,
    Dark,
}

/// Where the panel and the menu bar stand on a large screen
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// Shown on every page
    pub name: String,
    pub accent: Accent,
    /// Such as #7747ff. It stays while another accent is in use.
    pub accent_color: String,
    pub theme: Theme,
    pub side: Side,
    /// A few words below the panel, on every page
    pub note: String,
    /// The words stay while the note is switched off.
    pub show_note: bool,
    /// Missing in settings from before there was a choice
    pub background: Option<Change>,
    /// In any order, but never the same one twice in a row
    pub shuffle: bool,
    /// Seconds until the next background picture
    pub slideshow: u16,
    /// Texts of the admin. Empty ones have no page.
    pub imprint: String,
    pub privacy: String,
    /// Used in links
    pub public_url: Option<String>,
    /// Tried first by apps at home
    pub lan_url: Option<String>,
    pub uploaders: Uploaders,
    /// Whether a share may hide who sent it
    pub anonymous: bool,
    /// Whether links may be encrypted, so that nobody here can read their files
    pub encrypted: bool,
    /// Milliseconds. `None`: links do not end
    pub default_lifetime: Option<i64>,
    pub max_lifetime: Option<i64>,
    pub max_share_size: Option<i64>,
    /// For all shares together
    pub storage_limit: Option<i64>,
    /// Where new files go
    pub folders: Folders,
    /// This part of the disk always stays free.
    pub free_percent: u8,
    pub type_rule: TypeRule,
    /// Endings without the dot
    pub types: Vec<String>,
    /// Lets ClamAV check uploads
    pub scan: bool,
    pub scan_trouble: Trouble,
    /// How long replaced and removed files can come back
    pub version_days: u16,
    pub log_days: u16,
    pub log_addresses: bool,
    /// Ask GitHub once a day for a new version
    pub update_check: bool,
}

/// Such as #7747ff. It becomes part of the pages, so nothing else gets through.
pub fn color(text: &str) -> Result<String, String> {
    let color = text.trim().to_ascii_lowercase();
    let digits = color.strip_prefix('#').unwrap_or_default();
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Write the colour like #7747ff".into());
    }
    Ok(color)
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            name: bf_core::PRODUCT_NAME.into(),
            accent: Accent::Blue,
            accent_color: "#7747ff".into(),
            theme: Theme::System,
            side: Side::Center,
            note: String::new(),
            show_note: true,
            background: None,
            shuffle: true,
            slideshow: 0,
            imprint: String::new(),
            privacy: String::new(),
            public_url: None,
            lan_url: None,
            uploaders: Uploaders::Users,
            anonymous: true,
            encrypted: true,
            default_lifetime: Some(7 * DAY),
            max_lifetime: None,
            max_share_size: None,
            storage_limit: None,
            folders: Folders::default(),
            free_percent: 5,
            type_rule: TypeRule::All,
            types: Vec::new(),
            scan: false,
            scan_trouble: Trouble::Hold,
            version_days: 7,
            log_days: 30,
            log_addresses: true,
            update_check: true,
        }
    }
}

impl Settings {
    /// Brings everything into one form, or says what is wrong.
    pub fn checked(mut self) -> Result<Self, String> {
        self.name = crate::web::line(&self.name, 40);
        if self.name.is_empty() {
            self.name = bf_core::PRODUCT_NAME.into();
        }
        self.public_url = self
            .public_url
            .filter(|u| !u.trim().is_empty())
            .map(|u| config::public_url(&u))
            .transpose()?;
        self.lan_url = self
            .lan_url
            .filter(|u| !u.trim().is_empty())
            .map(|u| config::lan_url(&u))
            .transpose()?;
        if self.default_lifetime.is_some_and(|t| t < HOUR / 60) || self.max_lifetime.is_some_and(|t| t < HOUR / 60) {
            return Err("A link has to work for at least one minute".into());
        }
        if self.default_lifetime.max(self.max_lifetime) > Some(LONGEST) {
            return Err("A link can work for at most 100 years, or without an end".into());
        }
        if let Some(max) = self.max_lifetime
            && self.default_lifetime.is_none_or(|t| t > max)
        {
            return Err("The usual lifetime of a link is longer than the longest one that is allowed".into());
        }
        if self.max_share_size.is_some_and(|s| s < 1) || self.storage_limit.is_some_and(|s| s < 1) {
            return Err("A size limit must be larger than zero".into());
        }
        self.accent_color = color(&self.accent_color)?;
        self = self.complete();
        if !(5..=3600).contains(&self.slideshow) {
            return Err("A background picture stays for 5 seconds to one hour".into());
        }
        for text in [&mut self.imprint, &mut self.privacy] {
            *text = text.trim().replace("\r\n", "\n");
            if text.chars().count() > 50_000 {
                return Err("A legal text can have at most 50,000 characters".into());
            }
        }
        self.note = self.note.trim().replace("\r\n", "\n");
        if self.note.chars().count() > 300 || self.note.lines().count() > 4 {
            return Err("The note can have at most 300 characters in 4 lines".into());
        }
        self.folders.check()?;
        if self.version_days > 365 {
            return Err("Old versions can be kept for at most one year".into());
        }
        if self.free_percent > 90 {
            return Err("At most 90 percent of the disk can stay free".into());
        }
        if !(1..=3650).contains(&self.log_days) {
            return Err("The log can be kept for 1 to 3650 days".into());
        }
        self.types = self
            .types
            .iter()
            .map(|t| t.trim().trim_start_matches('.').to_lowercase())
            .filter(|t| !t.is_empty())
            .collect();
        self.types.sort();
        self.types.dedup();
        if self.type_rule == TypeRule::Only && self.types.is_empty() {
            return Err("Name at least one file type that is allowed".into());
        }
        Ok(self)
    }

    /// Fills in what settings of an older version do not say.
    pub fn complete(mut self) -> Self {
        // Before there was a choice, 0 seconds meant one picture per visit.
        self.background = Some(self.change());
        if self.slideshow == 0 {
            self.slideshow = 30;
        }
        self
    }

    pub fn change(&self) -> Change {
        self.background.unwrap_or(if self.slideshow == 0 {
            Change::Visit
        } else {
            Change::Time
        })
    }

    pub fn allows_type(&self, name: &str) -> bool {
        let ending = name
            .rsplit_once('.')
            .map(|(_, ending)| ending.to_lowercase())
            .unwrap_or_default();
        let listed = self.types.contains(&ending);
        match self.type_rule {
            TypeRule::All => true,
            TypeRule::Except => !listed,
            TypeRule::Only => listed,
        }
    }

    pub fn warnings(&self) -> Vec<&'static str> {
        let mut warnings = Vec::new();
        if self.uploaders == Uploaders::Anyone && self.public_url.is_some() {
            warnings.push("Anyone on the internet can upload files to this server");
        }
        warnings
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_types() {
        let rule = |type_rule, types: &[&str]| {
            Settings {
                type_rule,
                types: types.iter().map(ToString::to_string).collect(),
                ..Default::default()
            }
            .checked()
            .unwrap()
        };
        let except = rule(TypeRule::Except, &[".EXE", " bat ", "exe"]);
        assert_eq!(except.types, ["bat", "exe"]);
        assert!(!except.allows_type("a.jpg.Exe") && except.allows_type("exe") && except.allows_type("a.txt"));
        let only = rule(TypeRule::Only, &["jpg"]);
        assert!(only.allows_type("a.JPG") && !only.allows_type("a.png") && !only.allows_type("noending"));
        assert!(
            Settings {
                type_rule: TypeRule::Only,
                ..Default::default()
            }
            .checked()
            .is_err()
        );
    }

    #[test]
    fn contradictions_are_refused() {
        let wrong = |change: fn(&mut Settings)| {
            let mut settings = Settings::default();
            change(&mut settings);
            settings.checked().unwrap_err()
        };
        assert!(wrong(|s| s.max_lifetime = Some(DAY)).contains("longer"));
        assert!(wrong(|s| s.public_url = Some("http://share.example.com".into())).contains("https://"));
        wrong(|s| s.max_share_size = Some(0));
        wrong(|s| s.free_percent = 100);
        wrong(|s| s.log_days = 0);
        assert!(Settings::default().checked().is_ok());
    }
}
