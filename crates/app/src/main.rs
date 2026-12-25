//! Copylatch: a light clipboard manager living in the macOS menu bar.

mod app;
#[cfg(feature = "self-test")]
mod demo;
mod editor;
mod images;
mod incoming;
mod login;
mod panel;
mod pasteboard;
mod prefs;
mod preview;
mod queue;
mod reader;
#[cfg(feature = "self-test")]
mod selftest;
mod settings_file;
mod share;
mod sounds;
mod strings;
mod system;
mod trouble;
mod uninstall;
mod update;
mod update_window;
mod views;
mod voice;

fn main() {
    // The app calls itself this way to read an image. Before anything else: this one
    // must stay a small program without windows.
    if std::env::args_os().nth(1).is_some_and(|a| a == reader::ARGUMENT) {
        reader::read_and_exit();
    }
    if std::env::args_os().nth(1).is_some_and(|a| a == login::ARGUMENT) {
        login::open_and_exit();
    }
    let mtm = objc2::MainThreadMarker::new().expect("main() runs on the main thread");
    if std::env::args().nth(1).as_deref() == Some(share::FLAG) {
        return share::run(mtm);
    }
    #[cfg(feature = "self-test")]
    if std::env::args().any(|a| a == "--self-test") {
        return selftest::run(mtm);
    }
    app::run(mtm);
}
