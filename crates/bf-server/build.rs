//! Puts the built website into the program. Without it, the server still builds and says what is missing.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

fn main() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/apps/server/dist");
    println!("cargo:rerun-if-changed={}", folder.display());
    let mut files = Vec::new();
    collect(&folder, &mut files);
    files.sort();
    let mut code = String::from("static PAGES: &[Page] = &[\n");
    for file in files.iter().filter(|file| file.extension().is_some_and(|e| e != "br")) {
        println!("cargo:rerun-if-changed={}", file.display());
        let path = file.strip_prefix(&folder).unwrap().to_string_lossy().replace('\\', "/");
        let small = PathBuf::from(format!("{}.br", file.display()));
        let small = if small.exists() {
            format!("Some(include_bytes!({small:?}))")
        } else {
            "None".into()
        };
        let kind = kind(&path);
        writeln!(
            code,
            "Page {{ path: {path:?}, kind: {kind:?}, plain: include_bytes!({file:?}), small: {small} }},"
        )
        .unwrap();
    }
    code.push_str("];\n");
    std::fs::write(Path::new(&std::env::var("OUT_DIR").unwrap()).join("pages.rs"), code).unwrap();
}

fn collect(folder: &Path, files: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, files)
        } else {
            files.push(path)
        }
    }
}

fn kind(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or_default() {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "woff2" => "font/woff2",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        _ => "application/octet-stream",
    }
}
