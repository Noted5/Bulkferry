//! Where uploads lie. There can be several disks, and every type of file can have a folder of its own.

use crate::app::App;
use crate::error::{Fail, Result};
use axum::http::StatusCode;
use bs_core::filename::SafePath;
use bs_core::kind::Kind;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// A disk or folder that whoever started the server gave to it
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Place {
    /// Empty for the first one
    pub id: String,
    /// As the server sees it
    pub path: PathBuf,
    /// As the person knows it, for example the folder outside of the container
    pub name: String,
}

/// A folder on one of them
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, sqlx::FromRow)]
#[serde(default, deny_unknown_fields)]
pub struct At {
    pub place: String,
    /// Empty for no folder of its own. With `/` between folders
    pub folder: String,
}

/// Missing types go where everything goes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Folders {
    pub usual: At,
    pub types: BTreeMap<Kind, At>,
}

impl At {
    fn check(&mut self) -> Result<(), String> {
        let typed = self.folder.trim().replace('\\', "/");
        let typed = typed.trim_matches('/');
        if typed.is_empty() {
            self.folder.clear();
            return Ok(());
        }
        let path = SafePath::parse(typed).map_err(|e| format!("The folder {typed} cannot be used: {e}"))?;
        if path.parts().len() > 4 {
            return Err("At most 4 folders can lie in each other".into());
        }
        self.folder = path.parts().join("/");
        Ok(())
    }
}

impl Folders {
    pub fn check(&mut self) -> Result<(), String> {
        self.types.retain(|kind, _| Kind::SORTED.contains(kind));
        self.types.values_mut().chain([&mut self.usual]).try_for_each(At::check)
    }

    pub fn of(&self, name: &str) -> &At {
        self.types.get(&Kind::of(name)).unwrap_or(&self.usual)
    }

    pub fn all(&self) -> impl Iterator<Item = &At> {
        self.types.values().chain([&self.usual])
    }
}

impl App {
    pub fn place(&self, id: &str) -> Option<&Place> {
        self.config.places.iter().find(|place| place.id == id)
    }

    /// Where a new file goes. If a disk is gone from the settings of the container, the first one takes over.
    pub fn home_for(&self, name: &str) -> At {
        let settings = self.settings();
        let wanted = settings.folders.of(name);
        if self.place(&wanted.place).is_some() {
            return wanted.clone();
        }
        At::default()
    }

    /// The folder of one link at this place
    pub fn folder(&self, at: &At, share: &str) -> Result<PathBuf> {
        let place = self.place(&at.place).ok_or_else(|| {
            Fail::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "folder_missing",
                "The disk with these files is not connected to the server right now",
            )
        })?;
        // The names were checked when the folder was chosen.
        Ok(at
            .folder
            .split('/')
            .filter(|part| !part.is_empty())
            .fold(place.path.clone(), |path, part| path.join(part))
            .join(share))
    }

    /// Every folder that holds something of this link. The first disk is always part of it.
    pub async fn folders_of(&self, share: &str) -> Result<Vec<At>> {
        let mut found: Vec<At> = sqlx::query_as("SELECT DISTINCT place, folder FROM files WHERE share_id = ?")
            .bind(share)
            .fetch_all(&self.db)
            .await?;
        if !found.contains(&At::default()) {
            found.push(At::default());
        }
        Ok(found)
    }
}

/// Whether the server can really write there
pub fn probe(folder: &Path) -> std::io::Result<()> {
    let probe = folder.join(".bulkshare-probe");
    std::fs::create_dir_all(folder)?;
    std::fs::write(&probe, b"")?;
    std::fs::remove_file(&probe)
}

#[derive(Clone, Debug, Serialize)]
pub struct Disk {
    pub place: String,
    pub name: String,
    pub total: i64,
    pub free: i64,
    /// Promised to uploads that are still running
    pub promised: i64,
    /// For new uploads. Below zero if the disk is too full.
    pub usable: i64,
    #[serde(skip)]
    device: u64,
}

#[cfg(unix)]
fn device(path: &Path) -> std::io::Result<u64> {
    std::fs::metadata(path).map(|folder| std::os::unix::fs::MetadataExt::dev(&folder))
}

#[cfg(not(unix))]
fn device(_: &Path) -> std::io::Result<u64> {
    Ok(0)
}

impl Disk {
    /// Several folders can lie on one disk, and then they share its room.
    pub fn is_with(&self, other: &Self) -> bool {
        // The number of the disk alone is not enough: some systems show many disks as one, each with its own size.
        // Windows gives no number, but two disks hardly have exactly the same room.
        (self.device, self.total) == (other.device, other.total) && (cfg!(unix) || self.free == other.free)
    }
}

/// Every place with its room. One that cannot be reached is missing.
pub async fn disks(app: &App) -> Result<Vec<Disk>> {
    let promised: Vec<(String, i64)> = sqlx::query_as(
        "SELECT f.place, coalesce(sum(f.size - coalesce((SELECT sum(size) FROM parts WHERE file_id = f.id), 0)), 0)
         FROM files f JOIN shares s ON s.id = f.share_id WHERE f.crc IS NULL AND s.status IN ('uploading', 'ready') GROUP BY f.place",
    )
    .fetch_all(&app.db)
    .await?;
    let places = app.config.places.clone();
    // A sleeping disk may take seconds to answer.
    let room = tokio::task::spawn_blocking(move || {
        let number = |n: u64| i64::try_from(n).unwrap_or(i64::MAX);
        places
            .into_iter()
            .filter_map(|place| {
                Some(Disk {
                    total: number(fs4::total_space(&place.path).ok()?),
                    free: number(fs4::available_space(&place.path).ok()?),
                    device: device(&place.path).ok()?,
                    place: place.id,
                    name: place.name,
                    promised: 0,
                    usable: 0,
                })
            })
            .collect::<Vec<_>>()
    })
    .await
    .map_err(Fail::internal)?;
    let percent = i64::from(app.settings().free_percent);
    let with_promises = |disk: &Disk| {
        let on_it = |place: &str| room.iter().any(|one| one.place == place && one.is_with(disk));
        let promised = promised
            .iter()
            .filter(|(place, _)| on_it(place))
            .map(|(_, size)| size)
            .sum();
        Disk {
            promised,
            usable: disk.free - promised - disk.total / 100 * percent,
            ..disk.clone()
        }
    };
    Ok(room.iter().map(with_promises).collect())
}

/// The room for files that go where everything goes
pub async fn usual_room(app: &App) -> Result<i64> {
    let place = app.home_for("").place;
    let disks = disks(app).await?;
    Ok(disks
        .iter()
        .find(|disk| disk.place == place)
        .map_or(0, |disk| disk.usable))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_for_types() {
        let mut folders = Folders {
            usual: At {
                place: String::new(),
                folder: " /Uploads\\new/ ".into(),
            },
            types: BTreeMap::from([(
                Kind::Video,
                At {
                    place: "2".into(),
                    folder: String::new(),
                },
            )]),
        };
        folders.check().unwrap();
        assert_eq!(folders.usual.folder, "Uploads/new");
        assert_eq!(folders.of("film.MKV").place, "2");
        assert_eq!(folders.of("a.txt"), &folders.usual);
        for bad in ["../x", "a/../../b", "a/b/c/d/e", "con"] {
            let mut at = At {
                place: String::new(),
                folder: bad.into(),
            };
            let result = at.check();
            assert!(result.is_err() || !at.folder.contains(".."), "{bad}: {}", at.folder);
        }
    }
}
