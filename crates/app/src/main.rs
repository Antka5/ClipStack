//! Copylatch: a light clipboard manager living in the macOS menu bar.

mod alone;
mod app;
#[cfg(feature = "self-test")]
mod demo;
mod editor;
mod icons;
mod images;
mod incoming;
mod login;
mod maccy;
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
mod thumbs;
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
    if std::env::args_os().any(|a| a == "--self-test") {
        #[cfg(feature = "self-test")]
        return selftest::run(mtm);
        // It would open as usual, on the history of whoever is only trying it.
        #[cfg(not(feature = "self-test"))]
        {
            eprintln!("copylatch: built without --features self-test");
            std::process::exit(2);
        }
    }
    app::run(mtm);
}
