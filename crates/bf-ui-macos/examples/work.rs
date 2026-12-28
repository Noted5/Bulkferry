//! Works the real window by itself, together with an agent that is running:
//! cargo run --features pictures --example work -- folder "press Settings" "shot settings"

fn main() {
    #[cfg(target_os = "macos")]
    {
        use bulkferry_macos::appkit;
        let mut arguments = std::env::args().skip(1);
        let folder: std::path::PathBuf = arguments.next().expect("a folder for the pictures").into();
        std::fs::create_dir_all(&folder).expect("the folder can be made");
        let steps = arguments.collect();
        appkit::later(0.5, move || appkit::pictures::work(steps, folder));
        appkit::run();
    }
}
