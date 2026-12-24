//! Copylatch: a light clipboard manager living in the macOS menu bar.

mod app;
#[cfg(feature = "self-test")]
mod demo;
mod editor;
mod images;
mod panel;
mod pasteboard;
mod prefs;
mod preview;
mod reader;
#[cfg(feature = "self-test")]
mod selftest;
mod sounds;
mod strings;
mod system;
mod update;
mod update_window;
mod views;

fn main() {
    if let Some(code) = reader::answer() {
        std::process::exit(code);
    }
    let mtm = objc2::MainThreadMarker::new().expect("main() runs on the main thread");
    #[cfg(feature = "self-test")]
    if std::env::args().any(|a| a == "--self-test") {
        return selftest::run(mtm);
    }
    app::run(mtm);
}
