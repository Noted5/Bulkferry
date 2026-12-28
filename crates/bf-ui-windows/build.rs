#[path = "../../assets/resources.rs"]
mod resources;

use std::path::Path;
use std::{env, fs};

fn main() {
    resources::add_resources("bulkferry-ui.exe", "Bulkferry window", None);
    println!("cargo:rerun-if-changed=fonts");
    if env::var("CARGO_CFG_WINDOWS").is_err() {
        return;
    }
    // Windows 10 does not have these functions. `src/older.rs` stands in for them.
    println!("cargo:rustc-link-arg-bins=/DELAYLOAD:api-ms-win-appmodel-runtime-l1-1-5.dll");
    println!("cargo:rustc-link-arg-bins=delayimp.lib");
    // The fonts lie next to the program; nothing is installed on the computer.
    let out = env::var("OUT_DIR").unwrap();
    let build = Path::new(&out).ancestors().find(|dir| dir.ends_with("build")).unwrap();
    let target = build.with_file_name("fonts");
    fs::create_dir_all(&target).unwrap();
    for font in fs::read_dir("fonts").unwrap().flatten() {
        fs::copy(font.path(), target.join(font.file_name())).unwrap();
    }
}
