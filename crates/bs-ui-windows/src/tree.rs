//! Files below their folders, as in a file manager.

use crate::look::*;
use crate::window::{Message, Window};
use bs_core::kind::Kind;
use bs_core::text::size;
use bs_ipc::File;
use std::collections::BTreeMap;
use windows_reactor::*;

/// Deeper folders do not move further to the right, or there would be no room for names.
const DEEPEST: usize = 4;

#[derive(Debug, PartialEq)]
struct Row {
    name: String,
    depth: usize,
    /// Places in the list: the file itself, or everything in the folder
    files: Vec<usize>,
    folder: bool,
}

#[derive(Default)]
struct Folder {
    /// Sorted without looking at capital letters
    folders: BTreeMap<(String, String), Folder>,
    files: BTreeMap<(String, String), usize>,
    own: Option<usize>,
}

fn rows<'a>(list: impl Iterator<Item = (&'a str, bool)>) -> Vec<Row> {
    let key = |name: &str| (name.to_lowercase(), name.to_owned());
    let mut top = Folder::default();
    for (index, (path, dir)) in list.enumerate() {
        let mut parts: Vec<&str> = path.split('/').collect();
        let name = if dir { None } else { parts.pop() };
        let mut folder = &mut top;
        for part in parts {
            folder = folder.folders.entry(key(part)).or_default();
        }
        match name {
            Some(name) => _ = folder.files.insert(key(name), index),
            None => folder.own = Some(index),
        }
    }
    let mut rows = Vec::new();
    write(&top, 0, &mut rows);
    rows
}

fn write(folder: &Folder, depth: usize, rows: &mut Vec<Row>) {
    for ((_, name), mut inner) in &folder.folders {
        let mut name = name.clone();
        // Folders that only lead to one other folder share its row.
        while let (true, true, Some(((_, next), only))) = (
            inner.files.is_empty() && inner.own.is_none(),
            inner.folders.len() == 1,
            inner.folders.first_key_value(),
        ) {
            name = format!("{name} / {next}");
            inner = only;
        }
        let at = rows.len();
        rows.push(Row {
            name,
            depth,
            files: Vec::new(),
            folder: true,
        });
        write(inner, depth + 1, rows);
        // An empty folder stands in the list itself.
        let mut files: Vec<usize> = inner.own.into_iter().collect();
        files.extend(rows[at + 1..].iter().flat_map(|row| &row.files));
        files.sort_unstable();
        files.dedup();
        rows[at].files = files;
    }
    let files = folder.files.iter().map(|((_, name), index)| Row {
        name: name.clone(),
        depth,
        files: vec![*index],
        folder: false,
    });
    rows.extend(files);
}

/// The name without the folders before it
pub fn name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

impl Window {
    /// `count` is how many there are, because long lists come shortened. With `choice`, files can be left out.
    pub fn tree(&self, context: &ViewContext<Self>, list: &[File], count: usize, choice: bool) -> Border {
        let look = &self.look;
        let rows = rows(list.iter().map(|file| (file.path.as_str(), file.dir)));
        let mut views: Vec<View> = Vec::with_capacity(rows.len() + 1);
        for row in rows {
            let (kind, font) = if row.folder {
                (Kind::Folder, MEDIUM)
            } else {
                (Kind::of(&row.name), REGULAR)
            };
            // Never cut off: the end of a name says what kind of file it is.
            let name = text(&row.name, 13.0, font, look.text)
                .text_wrapping(TextWrapping::Wrap)
                .vertical_alignment(VerticalAlignment::Center);
            let bytes = if row.folder { None } else { list[row.files[0]].size };
            let bytes = look.small(bytes.map(size).unwrap_or_default());
            let left = 12.0 + 20.0 * row.depth.min(DEEPEST) as f64;
            let content = Grid::new()
                .min_height(34.0)
                .margin(Thickness::new(left, 0.0, 14.0, 0.0))
                .columns([GridLength::Auto, GridLength::STAR, GridLength::Auto])
                .column_spacing(10.0)
                .children((
                    icon(glyph(kind), 16.0, if row.folder { look.accent } else { look.secondary }),
                    Border::new()
                        .grid_column(1)
                        .margin(Thickness::xy(0.0, 7.0))
                        .vertical_alignment(VerticalAlignment::Center)
                        .content(name),
                    Border::new()
                        .grid_column(2)
                        .vertical_alignment(VerticalAlignment::Center)
                        .content(bytes),
                ));
            views.push(if choice {
                // The box of a folder stands for everything in it.
                let ids: Vec<u32> = row.files.iter().map(|index| list[*index].id).collect();
                let on = ids.iter().all(|id| !self.without.contains(id));
                let click = context.message(Message::Want(ids, !on));
                look.check(&row.name, on, content, click).into()
            } else {
                content.into()
            });
        }
        if count > list.len() {
            let more = bs_core::text::count(count - list.len(), "more file", "more files");
            views.push(look.note(format!("and {more}")).margin(Thickness::xy(12.0, 8.0)).into());
        }
        Border::new()
            .background(look.surface)
            .border_brush(look.border)
            .border_thickness(1.0)
            .corner_radius(PANEL)
            .vertical_alignment(VerticalAlignment::Top)
            .content(ScrollViewer::new().content(StackPanel::new().margin(Thickness::xy(0.0, 6.0)).children(views)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_stand_below_their_folders() {
        let list = [
            ("Trip/day 2/raw/more/a.mp4", false),
            ("Trip/b.txt", false),
            ("Trip/Day 1/z.jpg", false),
            ("Trip/Day 1/A.jpg", false),
            ("Trip/empty", true),
            ("plan.pdf", false),
        ];
        let shown: Vec<String> = rows(list.into_iter())
            .iter()
            .map(|row| {
                format!(
                    "{}{}{}",
                    "  ".repeat(row.depth),
                    row.name,
                    if row.folder { "/" } else { "" }
                )
            })
            .collect();
        assert_eq!(
            shown,
            [
                "Trip/",
                "  Day 1/",
                "    A.jpg",
                "    z.jpg",
                "  day 2 / raw / more/",
                "    a.mp4",
                "  empty/",
                "  b.txt",
                "plan.pdf",
            ]
        );
        let places: Vec<Vec<usize>> = rows(list.into_iter()).into_iter().map(|row| row.files).collect();
        assert_eq!(places[0], [0, 1, 2, 3, 4], "a folder stands for everything in it");
        assert_eq!((&places[1], &places[6], &places[8]), (&vec![2, 3], &vec![4], &vec![5]));
        assert_eq!(name("Trip/Day 1/z.jpg"), "z.jpg");
    }
}
