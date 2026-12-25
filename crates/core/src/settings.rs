//! User preferences, saved as plain key/value pairs next to the history.

use std::collections::{HashMap, HashSet};

/// Carbon modifier flags, the ones `RegisterEventHotKey` expects.
pub mod modifier {
    pub const COMMAND: u32 = 1 << 8;
    pub const SHIFT: u32 = 1 << 9;
    pub const OPTION: u32 = 1 << 11;
    pub const CONTROL: u32 = 1 << 12;
    pub const ALL: u32 = COMMAND | SHIFT | OPTION | CONTROL;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hotkey {
    pub key_code: u32,
    pub modifiers: u32,
}

impl Hotkey {
    /// Without a real modifier the shortcut would swallow normal typing.
    pub fn spares_typing(self) -> bool {
        let function_key = matches!(self.key_code, 96..=101 | 103 | 109 | 111 | 118 | 120 | 122);
        self.modifiers & !modifier::SHIFT != 0 || function_key
    }

    fn exists(self) -> bool {
        self.key_code < 128 && self.modifiers & !modifier::ALL == 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i64)]
pub enum PanelPosition {
    Cursor = 0,
    MenuBar = 1,
    Center = 2,
}

/// What the user changed by dragging the panel or its edges. Nothing by default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Arrangement {
    /// The top left corner, in millionths of the screen from its own top left:
    /// screens differ, and the panel opens on the one in use.
    pub spot: Option<(u32, u32)>,
    /// In points. A side that was never pulled keeps its usual length.
    pub width: Option<u32>,
    pub height: Option<u32>,
}

/// Light or dark, for every window. Saved as a number, so the order must not change.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Theme {
    /// Whatever the Mac does.
    #[default]
    Mac,
    Light,
    Dark,
}

impl Theme {
    pub const ALL: [Theme; 3] = [Theme::Mac, Theme::Light, Theme::Dark];
}

/// The color of what is selected in the panel, saved in the same way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tint {
    #[default]
    Mac,
    Blue,
    Purple,
    Pink,
    Red,
    Orange,
    Yellow,
    Green,
    Graphite,
}

impl Tint {
    pub const ALL: [Tint; 9] = [
        Tint::Mac,
        Tint::Blue,
        Tint::Purple,
        Tint::Pink,
        Tint::Red,
        Tint::Orange,
        Tint::Yellow,
        Tint::Green,
        Tint::Graphite,
    ];
}

/// How the user wants the panel to look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub theme: Theme,
    pub tint: Tint,
    /// For each clip: 1 is only its text, 2 adds where it comes from and 3 gives
    /// the text one more.
    pub lines: u32,
    /// Percent of the usual size.
    pub text_size: u32,
}

impl Look {
    pub const LINES: [u32; 3] = [1, 2, 3];
    pub const TEXT_SIZES: [u32; 5] = [90, 100, 115, 130, 150];
}

impl Default for Look {
    fn default() -> Self {
        Look { theme: Theme::Mac, tint: Tint::Mac, lines: 2, text_size: 100 }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub hotkey: Hotkey,
    /// Off by default: it takes a permission that lets an app control the Mac.
    pub paste_directly: bool,
    pub position: PanelPosition,
    /// Wins over `position`.
    pub panel: Arrangement,
    pub look: Look,
    pub sound: bool,
    /// Which one: the app knows the names.
    pub sound_name: String,
    pub notify: bool,
    pub flash_icon: bool,
    pub save_images: bool,
    pub save_files: bool,
    /// Read the text inside images, to search and copy it.
    pub read_images: bool,
    /// Hold keys and card numbers only in memory, for some minutes.
    pub hide_secrets: bool,
    /// Days to keep each kind. 0 means forever.
    pub text_days: u32,
    pub image_days: u32,
    pub file_days: u32,
    /// Space for unpinned clips, in MB. 0 means no limit.
    pub max_mb: u32,
    /// Bundle identifiers whose copies are never stored.
    pub ignored_apps: Vec<String>,
    /// The sections of the list that show only their title. The pinned clips have no name
    /// here, because theirs changes with the language.
    pub folded: Vec<String>,
    /// Look for a new version once a day.
    pub check_updates: bool,
    /// When the last check went well, in milliseconds since 1970.
    pub last_update_check: i64,
    /// The version the user does not want to hear about.
    pub skipped_version: String,
    /// When to start saving again, in milliseconds since 1970. 0 while not paused.
    pub paused_until: i64,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            // Shift-Command-C, the same as Maccy.
            hotkey: Hotkey { key_code: 8, modifiers: modifier::COMMAND | modifier::SHIFT },
            paste_directly: false,
            position: PanelPosition::Cursor,
            panel: Arrangement::default(),
            look: Look::default(),
            sound: false,
            sound_name: "pop".into(),
            notify: false,
            flash_icon: true,
            save_images: true,
            save_files: true,
            read_images: true,
            hide_secrets: true,
            text_days: 0,
            image_days: 90,
            file_days: 90,
            max_mb: 1000,
            ignored_apps: [
                "com.apple.Passwords",
                "com.apple.keychainaccess",
                "com.1password.1password",
                "com.agilebits.onepassword7",
                "com.bitwarden.desktop",
                "org.keepassxc.keepassxc",
            ]
            .map(String::from)
            .to_vec(),
            folded: Vec::new(),
            check_updates: true,
            last_update_check: 0,
            skipped_version: String::new(),
            paused_until: 0,
        }
    }
}

impl Settings {
    /// What the menus offer. 0 means forever, and no limit.
    pub const DAYS: [u32; 7] = [1, 7, 30, 90, 180, 365, 0];
    pub const SPACES: [u32; 6] = [100, 250, 500, 1000, 5000, 0];

    /// What makes sense on another Mac too: not what this copy of the app did, nor a
    /// pause that is about now, nor what is folded among the clips that are here.
    pub fn portable_pairs(&self) -> Vec<(&'static str, String)> {
        const HERE_ONLY: [&str; 4] = ["last_update_check", "skipped_version", "paused_until", "folded"];
        self.to_pairs().into_iter().filter(|(k, _)| !HERE_ONLY.contains(k)).collect()
    }

    /// These settings, changed by those of a file. What the file does not have, or
    /// has wrong, stays as it is. Nothing if there is not a single setting in it. The
    /// ignored apps are added to those already here: a file made for something else
    /// must not let the passwords of an app into the history.
    pub fn updated(&self, file: &HashMap<String, String>) -> Option<Settings> {
        let mut now = self.clone();
        let mut known = false;
        for (key, _) in self.portable_pairs() {
            let Some(value) = file.get(key).filter(|_| key != "ignored_apps") else { continue };
            let mut pairs: HashMap<String, String> = now.to_pairs().into_iter().map(|(k, v)| (k.into(), v)).collect();
            pairs.insert(key.into(), value.clone());
            let next = Settings::from_pairs(&pairs);
            // A wrong value becomes a default, which reads differently.
            if next.to_pairs().iter().any(|(k, v)| *k == key && v == value) && next.offers(key) {
                now = next;
                known = true;
            }
        }
        if let Some(theirs) = file.get("ignored_apps") {
            let mut there: HashSet<&str> = self.ignored_apps.iter().map(String::as_str).collect();
            let new = theirs.lines().filter(|l| !l.is_empty() && there.insert(l));
            now.ignored_apps.extend(new.map(String::from));
            known = true;
        }
        known.then_some(now)
    }

    /// Whether the settings window could have made this choice. A limit that is not
    /// in its menus would delete clips while the window shows another one.
    fn offers(&self, key: &str) -> bool {
        match key {
            "hotkey" => self.hotkey.exists() && self.hotkey.spares_typing(),
            "text_days" => Settings::DAYS.contains(&self.text_days),
            "image_days" => Settings::DAYS.contains(&self.image_days),
            "file_days" => Settings::DAYS.contains(&self.file_days),
            "max_mb" => Settings::SPACES.contains(&self.max_mb),
            _ => true,
        }
    }

    /// A pause that never ends by itself.
    pub const UNTIL_RESUMED: i64 = i64::MAX;
    /// One that ends with the next copy. Like the other, a time that never comes.
    pub const UNTIL_NEXT_COPY: i64 = i64::MAX - 1;

    pub fn to_pairs(&self) -> Vec<(&'static str, String)> {
        let b = |v: bool| if v { "1" } else { "0" }.to_string();
        let maybe = |v: Option<u32>| v.map(|n| n.to_string()).unwrap_or_default();
        vec![
            ("hotkey", format!("{},{}", self.hotkey.key_code, self.hotkey.modifiers)),
            ("paste_directly", b(self.paste_directly)),
            ("position", (self.position as i64).to_string()),
            ("panel_spot", self.panel.spot.map(|(x, y)| format!("{x},{y}")).unwrap_or_default()),
            ("panel_width", maybe(self.panel.width)),
            ("panel_height", maybe(self.panel.height)),
            ("theme", (self.look.theme as u32).to_string()),
            ("tint", (self.look.tint as u32).to_string()),
            ("lines", self.look.lines.to_string()),
            ("text_size", self.look.text_size.to_string()),
            ("sound", b(self.sound)),
            ("sound_name", self.sound_name.clone()),
            ("notify", b(self.notify)),
            ("flash_icon", b(self.flash_icon)),
            ("save_images", b(self.save_images)),
            ("save_files", b(self.save_files)),
            ("read_images", b(self.read_images)),
            ("hide_secrets", b(self.hide_secrets)),
            ("text_days", self.text_days.to_string()),
            ("image_days", self.image_days.to_string()),
            ("file_days", self.file_days.to_string()),
            ("max_mb", self.max_mb.to_string()),
            ("ignored_apps", self.ignored_apps.join("\n")),
            // Each name ends its line, or an empty one alone would be the same as none.
            ("folded", self.folded.iter().map(|name| format!("{name}\n")).collect()),
            ("check_updates", b(self.check_updates)),
            ("last_update_check", self.last_update_check.to_string()),
            ("skipped_version", self.skipped_version.clone()),
            ("paused_until", self.paused_until.to_string()),
        ]
    }

    /// Missing or damaged values fall back to the default, one by one.
    pub fn from_pairs(map: &HashMap<String, String>) -> Settings {
        let d = Settings::default();
        let flag = |k: &str, or: bool| match map.get(k).map(String::as_str) {
            Some("1") => true,
            Some("0") => false,
            _ => or,
        };
        let maybe = |k: &str| map.get(k).and_then(|v| v.parse().ok());
        let number = |k: &str, or: u32| maybe(k).unwrap_or(or);
        let time = |k: &str| map.get(k).and_then(|v| v.parse().ok()).unwrap_or(0);
        let among = |k: &str, all: &[u32], or: u32| maybe(k).filter(|n| all.contains(n)).unwrap_or(or);
        let pair = |k: &str| {
            let (a, b) = map.get(k)?.split_once(',')?;
            Some((a.parse().ok()?, b.parse().ok()?))
        };
        Settings {
            hotkey: pair("hotkey").map_or(d.hotkey, |(key_code, modifiers)| Hotkey { key_code, modifiers }),
            paste_directly: flag("paste_directly", d.paste_directly),
            position: match map.get("position").map(String::as_str) {
                Some("1") => PanelPosition::MenuBar,
                Some("2") => PanelPosition::Center,
                _ => PanelPosition::Cursor,
            },
            panel: Arrangement { spot: pair("panel_spot"), width: maybe("panel_width"), height: maybe("panel_height") },
            look: Look {
                theme: Theme::ALL.get(number("theme", 0) as usize).copied().unwrap_or_default(),
                tint: Tint::ALL.get(number("tint", 0) as usize).copied().unwrap_or_default(),
                lines: among("lines", &Look::LINES, d.look.lines),
                text_size: among("text_size", &Look::TEXT_SIZES, d.look.text_size),
            },
            sound: flag("sound", d.sound),
            sound_name: map.get("sound_name").cloned().unwrap_or(d.sound_name),
            notify: flag("notify", d.notify),
            flash_icon: flag("flash_icon", d.flash_icon),
            save_images: flag("save_images", d.save_images),
            save_files: flag("save_files", d.save_files),
            read_images: flag("read_images", d.read_images),
            hide_secrets: flag("hide_secrets", d.hide_secrets),
            text_days: number("text_days", d.text_days),
            image_days: number("image_days", d.image_days),
            file_days: number("file_days", d.file_days),
            max_mb: number("max_mb", d.max_mb),
            ignored_apps: match map.get("ignored_apps") {
                Some(v) => v.lines().filter(|l| !l.is_empty()).map(String::from).collect(),
                None => d.ignored_apps,
            },
            folded: map.get("folded").map(|v| v.lines().map(String::from).collect()).unwrap_or_default(),
            check_updates: flag("check_updates", d.check_updates),
            last_update_check: time("last_update_check"),
            skipped_version: map.get("skipped_version").cloned().unwrap_or_default(),
            paused_until: time("paused_until"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(s: &Settings) -> HashMap<String, String> {
        s.to_pairs().into_iter().map(|(k, v)| (k.to_string(), v)).collect()
    }

    #[test]
    fn round_trip() {
        let s = Settings {
            hotkey: Hotkey { key_code: 9, modifiers: modifier::CONTROL },
            position: PanelPosition::Center,
            panel: Arrangement { spot: Some((250_000, 1_000)), width: Some(640), height: None },
            look: Look { theme: Theme::Dark, tint: Tint::Graphite, lines: 3, text_size: 130 },
            sound: true,
            sound_name: "drop".into(),
            paste_directly: true,
            read_images: false,
            text_days: 7,
            ignored_apps: vec!["a.b".into(), "c.d".into()],
            folded: vec!["".into(), "Work".into()],
            check_updates: false,
            last_update_check: 1_800_000_000_000,
            skipped_version: "0.2.0".into(),
            paused_until: Settings::UNTIL_RESUMED,
            ..Default::default()
        };
        assert_eq!(Settings::from_pairs(&map(&s)), s);
    }

    #[test]
    fn a_pause_for_the_next_copy_is_kept() {
        let s = Settings { paused_until: Settings::UNTIL_NEXT_COPY, ..Default::default() };
        assert_eq!(Settings::from_pairs(&map(&s)), s);
    }

    #[test]
    fn the_pinned_clips_can_be_the_only_ones_folded() {
        for folded in [vec![], vec![String::new()]] {
            let s = Settings { folded, ..Default::default() };
            assert_eq!(Settings::from_pairs(&map(&s)), s);
        }
        assert!(Settings::default().folded.is_empty());
    }

    #[test]
    fn an_emptied_ignore_list_stays_empty() {
        let s = Settings { ignored_apps: vec![], ..Default::default() };
        assert_eq!(Settings::from_pairs(&map(&s)).ignored_apps, Vec::<String>::new());
    }

    #[test]
    fn damaged_values_use_defaults() {
        let bad = [
            ("hotkey", "x"),
            ("sound", "maybe"),
            ("max_mb", "-4"),
            ("position", "9"),
            ("panel_spot", "12,"),
            ("panel_width", "wide"),
            ("panel_height", "-1"),
            ("theme", "3"),
            ("tint", "pink"),
            ("lines", "0"),
            ("text_size", "1000"),
            ("paused_until", "tomorrow"),
        ]
        .map(|(k, v)| (k.to_string(), v.to_string()));
        assert_eq!(Settings::from_pairs(&bad.into()), Settings::default());
    }

    fn file(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn settings_move_to_another_mac() {
        let there = Settings {
            hotkey: Hotkey { key_code: 9, modifiers: modifier::CONTROL },
            panel: Arrangement { spot: Some((250_000, 1_000)), width: Some(640), height: None },
            look: Look { theme: Theme::Dark, tint: Tint::Pink, lines: 1, text_size: 115 },
            image_days: 7,
            max_mb: 0,
            ignored_apps: vec!["a.b".into(), "c.d".into()],
            last_update_check: 5,
            skipped_version: "9.9.9".into(),
            folded: vec!["Work".into()],
            paused_until: Settings::UNTIL_RESUMED,
            ..Default::default()
        };
        let file: HashMap<_, _> = there.portable_pairs().into_iter().map(|(k, v)| (k.to_string(), v)).collect();
        let folded = vec![String::new()];
        let here = Settings {
            last_update_check: 7,
            skipped_version: "0.5.0".into(),
            folded: folded.clone(),
            ..Default::default()
        };
        // Those of this Mac stay, and the others come after them.
        let ignored_apps = [here.ignored_apps.clone(), there.ignored_apps.clone()].concat();
        let kept = Settings { last_update_check: 7, skipped_version: "0.5.0".into(), folded, paused_until: 0, ..there };
        assert_eq!(here.updated(&file), Some(Settings { ignored_apps, ..kept }));
    }

    #[test]
    fn a_file_never_shortens_the_list_of_ignored_apps() {
        let here = Settings { ignored_apps: vec!["a.b".into(), "c.d".into()], ..Default::default() };
        let after = |list: &str| here.updated(&file(&[("ignored_apps", list)])).map(|s| s.ignored_apps.join(" "));
        assert_eq!(after("").as_deref(), Some("a.b c.d"));
        assert_eq!(after("c.d").as_deref(), Some("a.b c.d"));
        assert_eq!(after("e.f\nc.d\ne.f\n").as_deref(), Some("a.b c.d e.f"));
        // As long as a file can be. Looking through the list for each one would take minutes.
        let many: Vec<String> = (0..100_000).map(|n| format!("app.{n}")).collect();
        let start = std::time::Instant::now();
        assert_eq!(after(&many.join("\n")).map(|all| all.split(' ').count()), Some(100_002));
        assert!(start.elapsed().as_secs() < 5);
        let none = Settings { ignored_apps: vec![], ..Default::default() };
        assert_eq!(none.updated(&file(&[("ignored_apps", "")])), Some(none));
    }

    #[test]
    fn a_file_changes_only_what_it_says() {
        let here = Settings { sound: true, text_days: 30, ignored_apps: vec!["a.b".into()], ..Default::default() };
        let expected = Settings { notify: true, ..here.clone() };
        assert_eq!(here.updated(&file(&[("notify", "1"), ("from_the_future", "x")])), Some(expected));
        // What belongs to the other Mac is not taken even when it is there.
        assert_eq!(here.updated(&file(&[("skipped_version", "9.9.9"), ("last_update_check", "1")])), None);
        assert_eq!(here.updated(&file(&[])), None);
    }

    #[test]
    fn wrong_values_in_a_file_change_nothing() {
        let here = Settings { text_days: 30, max_mb: 500, sound: true, ..Default::default() };
        let wrong = [
            ("sound", "maybe"),
            // Not in the menus: they would delete clips without showing it.
            ("text_days", "2"),
            ("max_mb", "1"),
            // The letter A on its own, Shift-A, a key and a modifier that do not exist.
            ("hotkey", "0,0"),
            ("hotkey", "0,512"),
            ("hotkey", "900,256"),
            ("hotkey", "8,1"),
            ("theme", "7"),
            ("lines", "9"),
        ];
        for (k, v) in wrong {
            assert_eq!(here.updated(&file(&[(k, v)])), None, "{k} = {v}");
            let mixed = here.updated(&file(&[(k, v), ("notify", "1")]));
            assert_eq!(mixed, Some(Settings { notify: true, ..here.clone() }), "{k} = {v}");
        }
    }

    #[test]
    fn every_look_is_kept() {
        for (i, tint) in Tint::ALL.into_iter().enumerate() {
            let theme = Theme::ALL[i % Theme::ALL.len()];
            let s = Settings { look: Look { theme, tint, ..Look::default() }, ..Default::default() };
            assert_eq!(Settings::from_pairs(&map(&s)).look, s.look);
        }
    }

    #[test]
    fn copying_is_silent_by_default() {
        let d = Settings::default();
        assert!(!d.sound && !d.notify);
    }

    #[test]
    fn no_permission_is_needed_by_default() {
        assert!(!Settings::default().paste_directly);
    }
}
