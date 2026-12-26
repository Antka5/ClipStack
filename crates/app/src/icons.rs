//! Icons of apps, already drawn. macOS draws one in more time than a row takes, and the
//! panel shows the same few each time. Only their pixels are kept: an image would keep more.

use crate::views::{self, Sizes};
use objc2::rc::Retained;
use objc2_app_kit::{NSAppearance, NSImage, NSWorkspace};
use objc2_foundation::NSString;
use std::cell::{Cell, RefCell};
use std::os::unix::fs::MetadataExt;
use std::time::SystemTime;

const MOST: usize = 16;
const MOST_BYTES: usize = 256 * 1024;
/// After an hour an icon is drawn again, for what macOS does not say when it changes.
const HOUR: i64 = 3_600_000;

/// What the pixels depend on.
#[derive(Clone, PartialEq)]
struct Key {
    path: String,
    /// Which files its folder and what is written in it are, and when they changed. An
    /// update changes them, and another app in its place may keep the dates.
    files: [Option<(u64, SystemTime)>; 2],
    look: String,
    /// The name of the look may not say it.
    strong: bool,
    tile: u64,
}

/// Only pixels, for a unit test too: what belongs to AppKit stays on the main thread.
struct Icon {
    key: Key,
    drawn: i64,
    pixels: Vec<u8>,
    side: f64,
}

thread_local! {
    /// The last one used is at the end.
    static ICONS: RefCell<Vec<Icon>> = const { RefCell::new(Vec::new()) };
    static LOOK: Cell<u32> = const { Cell::new(0) };
}

/// The icon of an app, if it is installed, as the appearance being drawn wants it.
pub fn of_app(id: &str, sizes: &Sizes, now: i64) -> Option<Retained<NSImage>> {
    let path = views::app_path(id)?;
    let draw = || sizes.icon(&NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(&path)), views::APP);
    // Looking into other folders could make macOS ask for access to them.
    if !["/Applications/", "/System/"].iter().any(|folder| path.starts_with(folder)) {
        return draw();
    }
    let look = NSAppearance::currentDrawingAppearance().name().to_string();
    let key = Key::of(&path, look, views::more_contrast(), sizes.tile);
    ICONS.with_borrow_mut(|all| {
        if let Some(i) = find(all, &key, now) {
            return views::from_pixels(&i.pixels, i.side);
        }
        let icon = draw()?;
        if let Some((pixels, side)) = views::pixels_of(&icon) {
            keep(all, Icon { key, drawn: now, pixels, side });
        }
        Some(icon)
    })
}

/// How many times the look of the Mac has changed.
pub fn look() -> u32 {
    LOOK.get()
}

/// It has changed: every icon is drawn again.
pub fn forget() {
    ICONS.take();
    LOOK.set(LOOK.get() + 1);
}

impl Key {
    fn of(path: &str, look: String, strong: bool, tile: f64) -> Key {
        let file = |name: &str| {
            let about = std::fs::metadata(format!("{path}{name}")).ok()?;
            Some((about.ino(), about.modified().ok()?))
        };
        Key { path: path.into(), files: ["", "/Contents/Info.plist"].map(file), look, strong, tile: tile.to_bits() }
    }
}

fn find<'a>(all: &'a mut [Icon], key: &Key, now: i64) -> Option<&'a Icon> {
    let at = all.iter().position(|i| i.key == *key && (i.drawn..i.drawn + HOUR).contains(&now))?;
    all[at..].rotate_left(1);
    all.last()
}

fn keep(all: &mut Vec<Icon>, icon: Icon) {
    all.retain(|i| i.key.path != icon.key.path);
    all.push(icon);
    while all.len() > MOST || all.iter().map(|i| i.pixels.len()).sum::<usize>() > MOST_BYTES {
        all.remove(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, File};
    use std::path::PathBuf;

    /// A made-up app, in a folder of its own.
    struct App(PathBuf);

    impl App {
        fn new(name: &str) -> App {
            let path = std::env::temp_dir().join(format!("copylatch-test-{}-{name}.app", std::process::id()));
            fs::create_dir_all(path.join("Contents")).unwrap();
            fs::write(path.join("Contents/Info.plist"), "1").unwrap();
            App(path)
        }

        fn key(&self) -> Key {
            Key::of(self.0.to_str().unwrap(), "light".into(), false, 28.0)
        }

        fn set_date(&self, file: &str, at: SystemTime) {
            File::open(self.0.join(file)).unwrap().set_modified(at).unwrap();
        }
    }

    impl Drop for App {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[derive(Default)]
    struct Icons(Vec<Icon>);

    impl Icons {
        /// Whether it had to be drawn. `shade` is what it looks like.
        fn draws(&mut self, key: Key, now: i64, side: usize, shade: u8) -> bool {
            let new = find(&mut self.0, &key, now).is_none();
            if new {
                keep(&mut self.0, Icon { key, drawn: now, pixels: vec![shade; side * side * 16], side: side as f64 });
            }
            let last = self.0.last().unwrap();
            assert!(last.side == side as f64 && last.pixels.iter().all(|p| *p == shade), "another icon");
            new
        }
    }

    #[test]
    fn an_icon_is_drawn_again_when_something_changes() {
        let (mut icons, app) = (Icons::default(), App::new("changes"));
        assert!(icons.draws(app.key(), 0, 8, 7));
        assert!(!icons.draws(app.key(), 1, 8, 7));
        let dark = Key { look: "dark".into(), ..app.key() };
        for other in [dark, Key { strong: true, ..app.key() }, Key { tile: 42.0_f64.to_bits(), ..app.key() }] {
            assert!(icons.draws(other.clone(), 2, 8, 9) && !icons.draws(other, 2, 8, 9));
        }
        assert!(icons.draws(app.key(), 3, 8, 7));
        // An update that keeps the folder.
        let later = SystemTime::now() + std::time::Duration::from_secs(60);
        for file in ["Contents/Info.plist", ""] {
            app.set_date(file, later);
            assert!(icons.draws(app.key(), 4, 8, 8) && !icons.draws(app.key(), 4, 8, 8), "{file}");
        }
        // Another app in its place, with the same dates.
        let other = App::new("other");
        ["Contents/Info.plist", ""].iter().for_each(|file| other.set_date(file, later));
        fs::remove_dir_all(&app.0).unwrap();
        fs::rename(&other.0, &app.0).unwrap();
        assert!(app.key().files.iter().all(|f| f.unwrap().1 == later));
        assert!(icons.draws(app.key(), 5, 8, 9) && !icons.draws(app.key(), 5, 8, 9));
    }

    #[test]
    fn an_icon_lasts_an_hour_from_when_it_was_drawn() {
        let (mut icons, app) = (Icons::default(), App::new("hour"));
        assert!(icons.draws(app.key(), 1000, 8, 1));
        // Used again and again, it does not last longer.
        assert!([HOUR / 2, HOUR, HOUR + 999].iter().all(|now| !icons.draws(app.key(), *now, 8, 1)));
        assert!(icons.draws(app.key(), HOUR + 1000, 8, 2));
        // The clock went back.
        assert!(icons.draws(app.key(), 0, 8, 3));
    }

    #[test]
    fn only_the_last_icons_stay() {
        let mut icons = Icons::default();
        let key =
            |i: usize| Key { path: format!("/{i}"), files: [None; 2], look: String::new(), strong: false, tile: 0 };
        assert!((0..17).all(|i| icons.draws(key(i), 0, 8, i as u8)));
        assert!(!icons.draws(key(1), 0, 8, 1));
        assert!(icons.draws(key(17), 0, 8, 17));
        // The first two are gone, and the one just used is not.
        assert!(!icons.draws(key(1), 0, 8, 1) && icons.draws(key(2), 0, 8, 2));
        // Large ones: 64 KB each.
        assert!((20..25).all(|i| icons.draws(key(i), 0, 64, i as u8)));
        let (count, bytes) = (icons.0.len(), icons.0.iter().map(|i| i.pixels.len()).sum::<usize>());
        assert!(count == 4 && bytes == MOST_BYTES, "{count} icons, {bytes} bytes");
    }
}
