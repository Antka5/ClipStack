//! Copylatch: a light clipboard manager living in the macOS menu bar.

mod app;
#[cfg(feature = "self-test")]
mod demo;
mod images;
mod panel;
mod pasteboard;
mod prefs;
mod preview;
#[cfg(feature = "self-test")]
mod selftest;
mod share;
mod sounds;
mod strings;
mod system;
mod update;
mod update_window;
mod views;

fn main() {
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
