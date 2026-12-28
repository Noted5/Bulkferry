//! Files below their folders, as in a file manager

use std::collections::BTreeMap;

#[derive(Debug, PartialEq)]
pub struct Row {
    pub name: String,
    pub depth: usize,
    /// Places in the list: the file itself, or everything in the folder
    pub files: Vec<usize>,
    pub folder: bool,
}

#[derive(Default)]
struct Folder {
    /// Sorted without looking at capital letters
    folders: BTreeMap<(String, String), Folder>,
    files: BTreeMap<(String, String), usize>,
    own: Option<usize>,
}

pub fn rows<'a>(list: impl Iterator<Item = (&'a str, bool)>) -> Vec<Row> {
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
