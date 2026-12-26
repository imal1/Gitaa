//! Exercise the actual AppKit event loop on the main thread, in isolated repositories.
#![cfg(target_os = "macos")]
#[path = "../src/ui/mod.rs"]
mod ui;
fn main() {
    if std::env::var_os("GITAA_TEST_SCENARIO").is_some() {
        ui::run();
        return;
    }
    let status = std::process::Command::new("/usr/bin/env")
        .arg("python3")
        .arg("-B")
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/appkit/run.py"))
        .arg(std::env::current_exe().unwrap())
        .status()
        .expect("python3");
    if !status.success() {
        std::process::exit(1)
    }
}
