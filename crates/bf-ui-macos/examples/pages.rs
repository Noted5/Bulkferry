//! Pictures of every page: cargo run --features pictures --example pages -- folder [light|dark|both] [name,name]

fn main() {
    #[cfg(target_os = "macos")]
    {
        let folder = std::env::args().nth(1).expect("a folder for the pictures");
        use bf_core::settings::Theme::{Dark, Light};
        let themes: &[_] = match std::env::args().nth(2).as_deref() {
            Some("light") => &[Light],
            Some("dark") => &[Dark],
            _ => &[Light, Dark],
        };
        let only = std::env::args().nth(3);
        let mut pages = bulkferry_macos::samples::all();
        pages.retain(|(name, _)| only.as_ref().is_none_or(|only| only.split(',').any(|one| one == *name)));
        std::fs::create_dir_all(&folder).expect("the folder can be made");
        bulkferry_macos::appkit::pictures::take(pages, themes, folder.as_ref());
    }
}
