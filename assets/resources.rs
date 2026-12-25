// For the build scripts: gives a Windows program its icon, its name and its version.
// The build script needs `winresource`.

#[path = "logo.rs"]
mod logo;

pub fn add_resources(file: &str, description: &str) {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../assets/logo.rs");
    println!("cargo:rerun-if-changed=../../assets/resources.rs");
    if std::env::var("CARGO_CFG_WINDOWS").is_err() {
        return;
    }
    let icon = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("bulkshare.ico");
    std::fs::write(&icon, logo::ico(&logo::PROGRAM)).unwrap();
    winresource::WindowsResource::new()
        .set_icon(icon.to_str().unwrap())
        .set("ProductName", "BulkShare")
        .set("FileDescription", description)
        .set("OriginalFilename", file)
        .set("InternalName", file)
        .set("CompanyName", "Noted5")
        .set("LegalCopyright", "MIT licence, Noted5")
        .compile()
        .unwrap();
}
