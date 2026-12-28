//! Files below their folders, as in a file manager.

use crate::look::*;
use crate::window::{Message, Window};
use bs_core::kind::Kind;
use bs_core::text::size;
use bs_ipc::File;
use bs_ipc::tree::rows;
use windows_reactor::*;

/// Deeper folders do not move further to the right, or there would be no room for names.
const DEEPEST: usize = 4;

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
        let list = StackPanel::new().margin(Thickness::xy(0.0, 6.0)).children(views);
        look.panel(ScrollViewer::new().margin(1.0).content(list))
            .vertical_alignment(VerticalAlignment::Top)
    }
}
