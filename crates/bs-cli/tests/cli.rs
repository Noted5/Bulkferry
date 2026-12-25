use std::process::Command;

fn bs_cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_bs-cli"))
}

#[test]
fn version_names_the_product() {
    let out = bs_cli().arg("--version").output().unwrap();
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    assert_eq!(
        text.trim(),
        concat!("BulkShare ", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn unknown_command_fails_with_a_hint() {
    let out = bs_cli().arg("nonsense").output().unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("--version"));
}
