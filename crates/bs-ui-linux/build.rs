#[cfg(target_os = "linux")]
fn main() {
    // Rust can be checked without the page. `npm run build:linux` in `web` makes the real one.
    let page = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/apps/linux/dist");
    if !page.join("index.html").exists() {
        std::fs::create_dir_all(&page).expect("the folder can be made");
        std::fs::write(page.join("index.html"), "Build the page first: npm run build:linux")
            .expect("it can be written");
    }
    println!("cargo:rerun-if-changed={}", page.display());
    tauri_build::build();
}

#[cfg(not(target_os = "linux"))]
fn main() {}
