//! The few C interfaces AppKit does not cover: global hotkey, synthetic paste,
//! accessibility permission, keyboard layout and what was pressed last.

use copylatch_core::{Hotkey, settings::modifier};
use objc2_app_kit::{NSEventModifierFlags, NSWorkspace};
use objc2_foundation::{NSBundle, NSData, NSDictionary, NSNumber, NSString, NSURL, ns_string};
use std::ffi::{OsStr, c_void};
use std::process::{Command, Stdio};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

type Ref = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy)]
struct HotKeyId {
    signature: u32,
    id: u32,
}

#[repr(C)]
struct EventType {
    class: u32,
    kind: u32,
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    static kTISPropertyUnicodeKeyLayoutData: Ref;

    fn GetApplicationEventTarget() -> Ref;
    fn InstallEventHandler(
        target: Ref,
        handler: extern "C" fn(Ref, Ref, Ref) -> i32,
        count: usize,
        types: *const EventType,
        user: Ref,
        out: *mut Ref,
    ) -> i32;
    fn RegisterEventHotKey(code: u32, modifiers: u32, id: HotKeyId, target: Ref, options: u32, out: *mut Ref) -> i32;
    fn UnregisterEventHotKey(hotkey: Ref) -> i32;
    fn TISCopyCurrentASCIICapableKeyboardLayoutInputSource() -> Ref;
    fn TISGetInputSourceProperty(source: Ref, key: Ref) -> *const NSData;
    fn LMGetKbdType() -> u8;
    fn IsSecureEventInputEnabled() -> u8;
    fn UCKeyTranslate(
        layout: *const c_void,
        code: u16,
        action: u16,
        modifiers: u32,
        keyboard: u32,
        options: u32,
        dead_keys: *mut u32,
        max: usize,
        len: *mut usize,
        out: *mut u16,
    ) -> i32;
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrustedWithOptions(options: *const NSDictionary<NSString, NSNumber>) -> u8;
    fn CGEventSourceCreate(state: i32) -> Ref;
    fn CGEventSourceFlagsState(state: i32) -> u64;
    fn CGEventSourceCounterForEventType(state: i32, kind: u32) -> u32;
    fn CGEventSourceSecondsSinceLastEventType(state: i32, kind: u32) -> f64;
    fn CGEventCreateKeyboardEvent(source: Ref, code: u16, down: bool) -> Ref;
    fn CGEventSetFlags(event: Ref, flags: u64);
    fn CGEventPost(tap: u32, event: Ref);
    fn CFRelease(object: Ref);
}

unsafe extern "C" {
    static _dispatch_main_q: c_void;
    static _dispatch_source_type_timer: c_void;
    fn dispatch_async_f(queue: *const c_void, context: Ref, work: extern "C" fn(Ref));
    fn dispatch_source_create(kind: *const c_void, handle: usize, mask: usize, queue: *const c_void) -> Ref;
    fn dispatch_source_set_event_handler_f(source: Ref, work: extern "C" fn(Ref));
    fn dispatch_source_set_timer(source: Ref, start: u64, interval: u64, leeway: u64);
    fn dispatch_time(when: u64, nanoseconds: i64) -> u64;
    fn dispatch_activate(source: Ref);
    fn malloc_zone_pressure_relief(zone: Ref, goal: usize) -> usize;
}

/// The state of the keyboard, without the keys pressed by other programs.
const KEYBOARD: i32 = 1;

/// The modifiers that somebody is holding down. AppKit would also say those of a
/// shortcut pressed by a program, which stay down until the next key.
pub fn modifiers_down() -> NSEventModifierFlags {
    // SAFETY: only answers, and events have the same bits.
    NSEventModifierFlags(unsafe { CGEventSourceFlagsState(KEYBOARD) } as usize)
}

/// Milliseconds since 1970.
pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// Milliseconds of a clock that nobody can put back, and that goes on while the Mac sleeps.
pub fn steady() -> i64 {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: it only fills what it is given. This clock always exists.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut t) };
    let now = t.tv_sec * 1000 + t.tv_nsec / 1_000_000;
    #[cfg(feature = "self-test")]
    let now = now + crate::selftest::LATER.load(std::sync::atomic::Ordering::Relaxed);
    now
}

/// Seconds since the last key, click or movement of the mouse, in any app.
pub fn idle_seconds() -> f64 {
    const WHOLE_SESSION: i32 = 0;
    const ANY_INPUT: u32 = u32::MAX;
    // SAFETY: it only answers, and needs no permission: it does not say what was typed.
    unsafe { CGEventSourceSecondsSinceLastEventType(WHOLE_SESSION, ANY_INPUT) }
}

/// Local midnight, `days` days before the day `at` falls in.
pub fn day_start(at: i64, days: i32) -> i64 {
    at_hour(at, days, 0)
}

/// Six in the morning of the next day, or of today for those still up at night.
pub fn next_morning(at: i64) -> i64 {
    let today = at_hour(at, 0, 6);
    // Whoever is up at five has already started the day.
    if today - at >= 2 * 3_600_000 { today } else { at_hour(at, -1, 6) }
}

fn at_hour(at: i64, days: i32, hour: i32) -> i64 {
    let secs: libc::time_t = at.div_euclid(1000);
    // SAFETY: plain C calls on local values. `mktime` normalizes the day, which
    // also gets daylight saving changes right.
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&secs, &mut tm);
        tm.tm_hour = hour;
        tm.tm_min = 0;
        tm.tm_sec = 0;
        tm.tm_mday -= days;
        tm.tm_isdst = -1;
        libc::mktime(&mut tm) * 1000
    }
}

/// Runs `work` on the main thread, from any thread.
pub fn on_main(work: extern "C" fn(*mut c_void)) {
    // SAFETY: the main queue lives as long as the process, no context is passed.
    unsafe { dispatch_async_f(&raw const _dispatch_main_q, std::ptr::null_mut(), work) }
}

/// Rings on the main thread, and always on time. To save energy macOS puts off all other
/// timers: by a millisecond or so, but by 75 to 100 when it takes an app for a service.
pub struct Alarm(Ref);

impl Alarm {
    /// Never freed: the app needs one, and keeps it.
    pub fn new(ring: extern "C" fn(*mut c_void)) -> Alarm {
        const STRICT: usize = 1;
        // SAFETY: the main queue lives as long as the process, no context is passed.
        unsafe {
            let timer =
                dispatch_source_create(&raw const _dispatch_source_type_timer, 0, STRICT, &raw const _dispatch_main_q);
            dispatch_source_set_event_handler_f(timer, ring);
            dispatch_activate(timer);
            Alarm(timer)
        }
    }

    /// Rings once, in some seconds from now, and no longer when it was to ring before.
    pub fn set(&self, seconds: f64) {
        const NOW: u64 = 0;
        const NEVER: u64 = u64::MAX;
        // SAFETY: the timer is never freed.
        unsafe { dispatch_source_set_timer(self.0, dispatch_time(NOW, (seconds * 1e9) as i64), NEVER, 0) };
    }
}

/// Asks malloc to return free pages to the system.
pub fn trim_memory() {
    // SAFETY: a null zone means "all zones".
    unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0) };
}

/// The same for large blocks of about this size that have just been freed. malloc keeps
/// them for the next ones, and until then they would count as memory of the app.
pub fn give_back(size: usize) {
    /// What was read, and the two copies that SQLite makes of it to write it.
    const BLOCKS: usize = 3;
    // SAFETY: blocks of ours that nobody has written to. Only whole pages inside them lose
    // what they hold, and then they go back to malloc. All together, or it would give the
    // same one every time.
    unsafe {
        let page = libc::sysconf(libc::_SC_PAGESIZE) as usize;
        let blocks = [(); BLOCKS].map(|()| libc::malloc(size));
        for block in blocks.into_iter().filter(|b| !b.is_null()) {
            let at = block as usize;
            let (from, to) = (at.next_multiple_of(page), (at + size) / page * page);
            if from < to {
                libc::madvise(block.byte_add(from - at), to - from, libc::MADV_FREE_REUSABLE);
            }
        }
        blocks.into_iter().for_each(|b| libc::free(b));
    }
}

/// Leaves shell commands behind, for when the process `pid` has ended. They find
/// `args` from `$2` on.
pub fn after_quitting(pid: u32, commands: &str, args: &[&OsStr]) {
    const WAIT: &str = "i=0; while kill -0 \"$1\" 2>/dev/null && [ $i -lt 150 ]; do sleep 0.2; i=$((i+1)); done;";
    let started = Command::new("/bin/sh")
        .args(["-c", &format!("{WAIT} {commands}"), "copylatch-after", &pid.to_string()])
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    if let Err(e) = started {
        eprintln!("copylatch: cannot leave anything to do after quitting: {e}");
    }
}

/// A system-wide shortcut, active until dropped.
pub struct RegisteredHotkey(Ref);

impl RegisteredHotkey {
    pub fn new(hotkey: Hotkey) -> Option<RegisteredHotkey> {
        let mut out = std::ptr::null_mut();
        let id = HotKeyId { signature: u32::from_be_bytes(*b"ClSt"), id: 1 };
        // SAFETY: documented Carbon call. `out` is only used on success.
        let status = unsafe {
            RegisterEventHotKey(hotkey.key_code, hotkey.modifiers, id, GetApplicationEventTarget(), 0, &mut out)
        };
        (status == 0 && !out.is_null()).then_some(RegisteredHotkey(out))
    }
}

impl Drop for RegisteredHotkey {
    fn drop(&mut self) {
        // SAFETY: registered in `new`, unregistered once.
        unsafe { UnregisterEventHotKey(self.0) };
    }
}

/// Installs the callback for every registered hotkey. Call once.
pub fn on_hotkey(handler: extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> i32) {
    let pressed = EventType { class: u32::from_be_bytes(*b"keyb"), kind: 5 };
    // SAFETY: the handler is a plain function, valid for the whole process.
    unsafe {
        InstallEventHandler(
            GetApplicationEventTarget(),
            handler,
            1,
            &pressed,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
    }
}

/// Whether macOS lets us press Command-V for the user. With `ask`, macOS shows
/// its own dialog when the permission is missing.
pub fn can_paste(ask: bool) -> bool {
    let key = NSString::from_str("AXTrustedCheckOptionPrompt");
    let options = NSDictionary::from_slices(&[&*key], &[&*NSNumber::new_bool(ask)]);
    // SAFETY: NSDictionary is toll-free bridged to CFDictionary.
    unsafe { AXIsProcessTrustedWithOptions(&*options) != 0 }
}

/// Asks for the permission and opens the page of System Settings that grants it.
/// Asking is not enough: since macOS 27.3 the dialog stays hidden for most apps,
/// and nothing tells us so.
pub fn request_paste() {
    // Older versions add the app to the list only when asked this way.
    if can_paste(true) {
        return;
    }
    // Still the right address where Apple renamed the page.
    let page = ns_string!("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility");
    if let Some(url) = NSURL::URLWithString(page) {
        NSWorkspace::sharedWorkspace().openURL(&url);
    }
}

/// Opens the page of System Settings about our notifications.
pub fn open_notification_settings() {
    let id = NSBundle::mainBundle().bundleIdentifier().map(|id| id.to_string()).unwrap_or_default();
    let page = format!("x-apple.systempreferences:com.apple.Notifications-Settings.extension?id={id}");
    if let Some(url) = NSURL::URLWithString(&NSString::from_str(&page)) {
        NSWorkspace::sharedWorkspace().openURL(&url);
    }
}

const COMMAND: u64 = 0x0010_0000;

// Kinds of events, and where they come from.
const EVERYWHERE: i32 = 0;
const CLICK: u32 = 2;
const MENU: u32 = 3;
const KEY: u32 = 10;
const MODIFIER_KEY: u32 = 12;

/// A moment, and how much had been pressed on the keyboard up to then.
#[derive(Clone, Copy)]
pub struct Moment {
    at: Instant,
    keys: u32,
    modifiers: u32,
}

impl Moment {
    pub fn now() -> Moment {
        // SAFETY: it only answers, whatever the kind of event.
        let count = |kind| unsafe { CGEventSourceCounterForEventType(EVERYWHERE, kind) };
        Moment { at: Instant::now(), keys: count(KEY), modifiers: count(MODIFIER_KEY) }
    }

    /// Seconds since then.
    pub fn ago(self) -> f64 {
        self.at.elapsed().as_secs_f64()
    }
}

/// What somebody did last with the keyboard and the mouse. In seconds since then.
#[derive(Clone, Copy)]
struct Hands {
    key: f64,
    /// Any change of the modifiers, and whether Command is down now.
    modifiers: f64,
    command: bool,
    /// The left button came up, and the right one went down.
    click: f64,
    menu: f64,
    /// Somebody is in a password field: macOS keeps to itself when keys are pressed.
    secret: bool,
}

impl Hands {
    fn now() -> Hands {
        // SAFETY: they only answer, whatever the kind of event.
        let ago = |kind| unsafe { CGEventSourceSecondsSinceLastEventType(EVERYWHERE, kind) };
        let command = unsafe { CGEventSourceFlagsState(EVERYWHERE) } & COMMAND != 0;
        let secret = unsafe { IsSecureEventInputEnabled() } != 0;
        Hands { key: ago(KEY), modifiers: ago(MODIFIER_KEY), command, click: ago(CLICK), menu: ago(MENU), secret }
    }

    /// Whether this looks like a paste. Both times are in seconds: since what was pressed
    /// is for these contents, and since the app in front is there. Some apps read the
    /// pasteboard when they come to the front, and some when a menu opens.
    fn pasting(self, since: f64, in_front: f64) -> bool {
        let mouse = self.click.min(self.menu);
        // Whoever is quick has already let go of Command. A key pressed long ago, or before
        // the mouse, is not why somebody asks now.
        let with_command = self.command || self.modifiers < self.key;
        let by_key = with_command && self.key < since.min(in_front).min(mouse).min(3.0);
        // In a menu. The click that brought the app to the front does not count.
        let by_mouse = self.click < since.min(1.0) && self.click < self.menu && self.click + 0.5 < in_front;
        let in_secret = self.secret && (self.command || since.min(in_front).min(mouse) > 0.4);
        by_key || by_mouse || in_secret
    }

    /// How many keys were pressed with Command, at most. Each time it goes down and up
    /// again counts as two changes of the modifiers.
    fn with_command(self, keys: u32, changes: u32) -> u32 {
        let always_down = changes == 0 || (changes == 1 && !self.command);
        if always_down { keys } else { keys.min(changes.div_ceil(2)) }
    }
}

/// How many pastes the app that asks for what we put on the pasteboard has to do, this one
/// included: more than one if it is behind whoever presses the keys, none if it is only
/// looking. As far as one can tell without a permission: macOS says when a key was pressed
/// and how many were, not which ones.
pub fn pastes(since: Moment, in_front: Moment) -> u32 {
    let hands = Hands::now();
    if !hands.pasting(since.ago(), in_front.ago()) {
        return 0;
    }
    if hands.secret || hands.click < hands.key {
        return 1;
    }
    // What was pressed in another app is not for this one.
    let from = if in_front.at > since.at { in_front } else { since };
    let now = Moment::now();
    hands.with_command(now.keys.wrapping_sub(from.keys), now.modifiers.wrapping_sub(from.modifiers)).max(1)
}

/// Whether somebody opened a menu with the right button since then.
pub fn menu_opened(since: Moment) -> bool {
    Hands::now().menu < since.ago()
}

/// Presses Command-V in the active app.
pub fn press_paste() {
    const LEFT_COMMAND: u64 = 0x0000_0008;
    press_key(paste_key_code(), COMMAND | LEFT_COMMAND);
}

/// Sends a key press to whatever has the keyboard.
pub fn press_key(code: u16, flags: u64) {
    send_key(code, flags, true, false);
    send_key(code, flags, false, false);
}

/// Half of a key press: the key goes down, or comes back up. It comes from a program,
/// or as from the keyboard itself.
pub fn send_key(code: u16, flags: u64, down: bool, by_hand: bool) {
    let (state, tap) = if by_hand { (KEYBOARD, 0) } else { (0, 1) };
    // SAFETY: each object is checked for null and released once.
    unsafe {
        let source = CGEventSourceCreate(state);
        let event = CGEventCreateKeyboardEvent(source, code, down);
        if !event.is_null() {
            CGEventSetFlags(event, flags);
            CGEventPost(tap, event);
            CFRelease(event);
        }
        if !source.is_null() {
            CFRelease(source);
        }
    }
}

/// The key that types V with Command held, which moves on layouts like Dvorak.
fn paste_key_code() -> u16 {
    const V_ON_QWERTY: u16 = 9;
    if translate(V_ON_QWERTY, modifier::COMMAND).as_deref() == Some("v") {
        return V_ON_QWERTY;
    }
    (0..128).find(|c| translate(*c, modifier::COMMAND).as_deref() == Some("v")).unwrap_or(V_ON_QWERTY)
}

/// What a key is called in shortcuts, which is not always what it types: Russian
/// keyboards type "з" where P is, and French ones type digits only with Shift.
pub fn shortcut_key(code: u16, typed: String, shift: bool) -> String {
    const DIGITS: [u16; 9] = [18, 19, 20, 21, 23, 22, 26, 28, 25];
    let digit = DIGITS.iter().position(|c| *c == code).filter(|_| !shift && typed.parse::<u8>().is_err());
    match digit {
        Some(n) => (n + 1).to_string(),
        None if typed.is_ascii() => typed,
        None => translate(code, 0).unwrap_or(typed),
    }
}

fn translate(code: u16, modifiers: u32) -> Option<String> {
    const DISPLAY: u16 = 3;
    const NO_DEAD_KEYS: u32 = 1;
    // SAFETY: the layout data belongs to `source`, released after its last use.
    unsafe {
        let source = TISCopyCurrentASCIICapableKeyboardLayoutInputSource();
        if source.is_null() {
            return None;
        }
        let data = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData).as_ref();
        let text = data.and_then(|d| {
            let (mut dead, mut len, mut buf) = (0u32, 0usize, [0u16; 8]);
            let status = UCKeyTranslate(
                d.as_bytes_unchecked().as_ptr().cast(),
                code,
                DISPLAY,
                (modifiers >> 8) & 0xFF,
                u32::from(LMGetKbdType()),
                NO_DEAD_KEYS,
                &mut dead,
                buf.len(),
                &mut len,
                buf.as_mut_ptr(),
            );
            (status == 0 && len > 0).then(|| String::from_utf16_lossy(&buf[..len]))
        });
        CFRelease(source);
        text
    }
}

/// The modifiers of a shortcut, as events have them and as Carbon wants them.
const MODIFIERS: [(NSEventModifierFlags, u32); 4] = [
    (NSEventModifierFlags::Command, modifier::COMMAND),
    (NSEventModifierFlags::Shift, modifier::SHIFT),
    (NSEventModifierFlags::Option, modifier::OPTION),
    (NSEventModifierFlags::Control, modifier::CONTROL),
];

pub fn to_carbon(flags: NSEventModifierFlags) -> u32 {
    MODIFIERS.iter().filter(|(flag, _)| flags.contains(*flag)).map(|(_, carbon)| carbon).sum()
}

pub fn from_carbon(modifiers: u32) -> NSEventModifierFlags {
    MODIFIERS.iter().filter(|(_, carbon)| modifiers & carbon != 0).map(|(flag, _)| *flag).collect()
}

/// How a shortcut is written in menus, such as "⇧⌘C".
pub fn describe(hotkey: Hotkey) -> String {
    let mut s = String::new();
    for (flag, symbol) in
        [(modifier::CONTROL, '⌃'), (modifier::OPTION, '⌥'), (modifier::SHIFT, '⇧'), (modifier::COMMAND, '⌘')]
    {
        if hotkey.modifiers & flag != 0 {
            s.push(symbol);
        }
    }
    let named = match hotkey.key_code {
        36 => "↩",
        48 => "⇥",
        49 => "␣",
        51 => "⌫",
        53 => "⎋",
        117 => "⌦",
        123 => "←",
        124 => "→",
        125 => "↓",
        126 => "↑",
        122 => "F1",
        120 => "F2",
        99 => "F3",
        118 => "F4",
        96 => "F5",
        97 => "F6",
        98 => "F7",
        100 => "F8",
        101 => "F9",
        109 => "F10",
        103 => "F11",
        111 => "F12",
        _ => "",
    };
    if named.is_empty() {
        let key = translate(hotkey.key_code as u16, 0).filter(|k| !k.trim().is_empty());
        s.push_str(&key.map_or_else(|| format!("#{}", hotkey.key_code), |k| k.to_uppercase()));
    } else {
        s.push_str(named);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_start_at_local_midnight() {
        let t = now();
        let today = day_start(t, 0);
        assert!(today <= t && t - today < 25 * 3_600_000);
        let yesterday = day_start(t, 1);
        assert!((23..=25).contains(&((today - yesterday) / 3_600_000)));
        assert_eq!(day_start(today, 0), today);
    }

    #[test]
    fn the_next_morning_comes_after_a_night() {
        const HOUR: i64 = 3_600_000;
        let today = day_start(now(), 0);
        let (this, next) = (at_hour(today, 0, 6), at_hour(today, -1, 6));
        assert!((5..=7).contains(&((this - today) / HOUR)) && (23..=25).contains(&((next - this) / HOUR)));
        assert_eq!([today, this - 2 * HOUR].map(next_morning), [this; 2]);
        assert_eq!([this - HOUR, this, today + 15 * HOUR, day_start(now(), -1) - 1].map(next_morning), [next; 4]);
    }

    #[test]
    fn a_paste_is_told_from_a_look() {
        // Nobody has touched anything for an hour, and the contents are there for a minute.
        let idle = Hands { key: 3600.0, modifiers: 3600.0, command: false, click: 3600.0, menu: 3600.0, secret: false };
        let (since, in_front) = (60.0, 3600.0);
        let pasting = |hands: Hands| hands.pasting(since, in_front);
        assert!(!pasting(idle));
        // With the keys, which may be up again by the time a busy app asks.
        let with_keys = Hands { key: 0.02, modifiers: 0.2, command: true, ..idle };
        assert!(pasting(with_keys));
        assert!(pasting(Hands { key: 0.13, modifiers: 0.07, ..idle }));
        assert!(!pasting(Hands { key: 0.02, ..idle }), "it is only typing");
        assert!(!with_keys.pasting(0.01, in_front), "it was for what was there before");
        // Command-Tab, and the app that comes looks at the pasteboard.
        let switching = Hands { key: 0.6, modifiers: 0.3, ..idle };
        assert!(!switching.pasting(since, 0.2));
        assert!(Hands { modifiers: 0.1, ..with_keys }.pasting(since, 0.4));
        // Command-T, and then something else that makes an app look.
        let new_tab = Hands { key: 2.0, modifiers: 1.9, ..idle };
        assert!(!pasting(Hands { menu: 0.1, ..new_tab }) && !pasting(Hands { click: 1.5, ..new_tab }));
        assert!(!pasting(Hands { key: 9.0, modifiers: 8.9, ..idle }), "too long ago");
        // With a menu, after the click that chooses and not the one that opens it.
        assert!(pasting(Hands { click: 0.2, menu: 1.5, ..idle }));
        assert!(!pasting(Hands { click: 0.8, menu: 0.1, ..idle }), "the menu has just opened");
        assert!(!pasting(Hands { click: 5.0, ..idle }), "too long ago");
        assert!(!Hands { click: 0.1, ..idle }.pasting(since, 0.2), "the click brought the app to the front");
        // In a password field, where only Command can be seen.
        let secret = Hands { secret: true, ..idle };
        assert!(pasting(Hands { command: true, ..secret }) && pasting(secret));
        assert!(!secret.pasting(0.2, in_front), "somebody who reads all that is copied");
        assert!(!secret.pasting(since, 0.2) && !pasting(Hands { menu: 0.1, ..secret }));
    }

    #[test]
    fn a_busy_app_has_more_than_one_paste_to_do() {
        let (up, down) = (false, true);
        let pastes = |keys, changes, command| {
            let hands = Hands { key: 0.0, modifiers: 0.0, command, click: 9.0, menu: 9.0, secret: false };
            hands.with_command(keys, changes)
        };
        // One after the other, letting go of Command each time or not.
        assert_eq!([pastes(1, 2, down), pastes(1, 3, up)], [1, 1]);
        assert_eq!([pastes(3, 6, down), pastes(3, 7, up), pastes(3, 0, down), pastes(3, 1, up)], [3; 4]);
        // Tab goes to the next field, and a word was written in it.
        assert_eq!([pastes(2, 2, down), pastes(4, 4, down), pastes(6, 1, down)], [1, 2, 1]);
    }

    #[test]
    fn shortcuts_work_on_every_keyboard() {
        let key = |code, typed: &str, shift| shortcut_key(code, typed.into(), shift);
        assert_eq!(key(35, "p", false), "p");
        // French digits, with and without Shift. The latter on others is not a digit.
        assert_eq!([key(18, "&", false), key(19, "é", false), key(19, "2", true)], ["1", "2", "2"]);
        assert_eq!(key(18, "!", true), "!");
        // What a keyboard types wins over where the key is.
        assert_eq!([key(18, "1", false), key(25, "4", false)], ["1", "4"]);
        // Letters are left to the self-tests: macOS aborts when two threads ask for
        // the keyboard layout at once, and the test below already does.
    }

    #[test]
    fn modifiers_go_back_and_forth() {
        for carbon in (0..16).map(|n| (n & 3) << 8 | (n >> 2) << 11) {
            assert_eq!(to_carbon(from_carbon(carbon)), carbon);
        }
        // Caps Lock and the like are not part of a shortcut.
        assert_eq!(to_carbon(NSEventModifierFlags::CapsLock | NSEventModifierFlags::Shift), modifier::SHIFT);
    }

    #[test]
    fn shortcuts_are_readable() {
        let h = |key_code, modifiers| describe(Hotkey { key_code, modifiers });
        assert_eq!(h(49, modifier::CONTROL | modifier::OPTION), "⌃⌥␣");
        assert_eq!(h(122, 0), "F1");
        assert!(h(8, modifier::SHIFT | modifier::COMMAND).starts_with("⇧⌘"));
    }
}
