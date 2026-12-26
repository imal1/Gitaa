#[cfg(target_os = "macos")]
mod ui;

#[cfg(target_os = "macos")]
fn main() {
    ui::run()
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("Gitaa requires macOS.");
}
#[cfg(all(test, target_os = "macos"))]
#[path = "../tests/unit/providers.rs"]
mod providers_test;
