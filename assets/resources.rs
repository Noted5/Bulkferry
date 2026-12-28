// For the build scripts: gives a Windows program its icon, its name and its version.
// The build script needs `winresource`.

#[path = "logo.rs"]
mod logo;

/// For programs with messages, a menu or a tray icon of their own: they are sharp on every screen and look like
/// the rest of Windows.
#[allow(dead_code)]
pub const MODERN: &str = include_str!("modern.manifest");

pub fn add_resources(file: &str, description: &str, manifest: Option<&str>) {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../assets/logo.rs");
    println!("cargo:rerun-if-changed=../../assets/resources.rs");
    if std::env::var("CARGO_CFG_WINDOWS").is_err() {
        return;
    }
    let icon = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("bulkferry.ico");
    std::fs::write(&icon, logo::ico(&logo::PROGRAM)).unwrap();
    let mut resources = winresource::WindowsResource::new();
    if let Some(manifest) = manifest {
        println!("cargo:rerun-if-changed=../../assets/modern.manifest");
        resources.set_manifest(manifest);
    }
    resources
        .set_icon(icon.to_str().unwrap())
        .set("ProductName", "Bulkferry")
        .set("FileDescription", description)
        .set("OriginalFilename", file)
        .set("InternalName", file)
        .set("CompanyName", "Noted5")
        .set("LegalCopyright", "MIT licence, Noted5")
        .compile()
        .unwrap();
}
