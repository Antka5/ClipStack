//! Temporary, never to be merged. On GitHub's machine only: clips pasted one by one in
//! real apps, with real keys and clicks.

use crate::app::app;
use crate::selftest::{copy, spin};
use copylatch_core::{Query, Settings, uti};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSPasteboard, NSPasteboardContentsOptions, NSPasteboardItem, NSPasteboardItemDataProvider, NSPasteboardType,
    NSPasteboardWriting, NSWorkspace,
};
use objc2_foundation::{NSArray, NSData, NSObject, NSObjectProtocol, NSPoint, NSSize, NSString};
use std::cell::Cell;
use std::ffi::c_void;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

/// Printing takes ten milliseconds on that machine, so what happens is told later.
static SAID: Mutex<Vec<(Instant, String)>> = Mutex::new(Vec::new());
static BEGINNING: LazyLock<Instant> = LazyLock::new(Instant::now);

pub fn say(what: String) {
    SAID.lock().expect("said").push((Instant::now(), what));
}

macro_rules! say {
    ($($t:tt)*) => { say(format!($($t)*)) };
}

fn tell() {
    let all = std::mem::take(&mut *SAID.lock().expect("said"));
    for (at, what) in all {
        println!("PROBE {:>7} {what}", at.saturating_duration_since(*BEGINNING).as_millis());
    }
}

const V: u16 = 9;
const S_KEY: u16 = 1;
const D: u16 = 2;
const TAB: u16 = 48;
const COMMAND: u64 = 0x0010_0000 | 0x0000_0008;
const CONTROL: u64 = 0x0004_0000 | 0x0000_0001;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn CGEventSourceCreate(state: i32) -> *mut c_void;
    fn CGEventCreateKeyboardEvent(source: *mut c_void, code: u16, down: bool) -> *mut c_void;
    fn CGEventCreateMouseEvent(source: *mut c_void, kind: u32, at: NSPoint, button: u32) -> *mut c_void;
    fn CGEventSetFlags(event: *mut c_void, flags: u64);
    fn CGEventPost(tap: u32, event: *mut c_void);
    fn CGEventSourceCounterForEventType(state: i32, kind: u32) -> u32;
    fn CGEventSourceSecondsSinceLastEventType(state: i32, kind: u32) -> f64;
    fn CGEventSourceFlagsState(state: i32) -> u64;
    fn CFRelease(object: *mut c_void);
    fn AXIsProcessTrusted() -> bool;
    fn AXUIElementCreateApplication(pid: i32) -> *mut AnyObject;
    fn AXUIElementCreateSystemWide() -> *mut AnyObject;
    fn AXUIElementCopyAttributeValue(e: *const AnyObject, name: *const NSString, value: *mut *mut AnyObject) -> i32;
    fn AXUIElementCopyElementAtPosition(e: *const AnyObject, x: f32, y: f32, out: *mut *mut AnyObject) -> i32;
    fn AXValueGetValue(value: *const AnyObject, kind: u32, out: *mut c_void) -> bool;
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn IsSecureEventInputEnabled() -> u8;
}

// MARK: Hands

fn key(code: u16, down: bool, flags: u64) {
    // SAFETY: each object is checked for null and released once.
    unsafe {
        let source = CGEventSourceCreate(0);
        let e = CGEventCreateKeyboardEvent(source, code, down);
        if !e.is_null() {
            CGEventSetFlags(e, flags);
            CGEventPost(0, e);
            CFRelease(e);
        }
        if !source.is_null() {
            CFRelease(source);
        }
    }
}

fn mouse(kind: u32, at: NSPoint, button: u32) {
    // SAFETY: the event is checked for null and released once.
    unsafe {
        let e = CGEventCreateMouseEvent(std::ptr::null_mut(), kind, at, button);
        if !e.is_null() {
            CGEventPost(0, e);
            CFRelease(e);
        }
    }
}

fn live(mtm: MainThreadMarker, ms: u64) {
    spin(mtm, ms as f64 / 1000.0);
}

fn click(mtm: MainThreadMarker, at: NSPoint) {
    mouse(5, at, 0);
    live(mtm, 80);
    mouse(1, at, 0);
    live(mtm, 70);
    mouse(2, at, 0);
}

fn press(mtm: MainThreadMarker, code: u16, modifier: Option<(u16, u64)>) {
    let flags = modifier.map_or(0, |m| m.1);
    if let Some((m, f)) = modifier {
        key(m, true, f);
    }
    key(code, true, flags);
    live(mtm, 50);
    key(code, false, flags);
    if let Some((m, _)) = modifier {
        key(m, false, 0);
    }
}

thread_local! { static V_AT: Cell<Option<Instant>> = const { Cell::new(None) }; }

fn since_v() -> String {
    V_AT.get().map_or("-".into(), |t| format!("{} ms", t.elapsed().as_millis()))
}

/// ⌘V, held as long as a finger does.
fn command_v(mtm: MainThreadMarker, hold: u64) {
    key(55, true, COMMAND);
    key(V, true, COMMAND);
    V_AT.set(Some(Instant::now()));
    if hold > 0 {
        live(mtm, hold);
    }
    key(V, false, COMMAND);
    key(55, false, 0);
}

fn live_until(mtm: MainThreadMarker, at: Instant) {
    spin(mtm, at.saturating_duration_since(Instant::now()).as_secs_f64());
}

/// ⌘V, and then waits for the rest of `gap`.
fn paste(mtm: MainThreadMarker, gap: u64) {
    pastes(mtm, &[gap]);
}

/// ⌘V again and again, with these milliseconds from one to the next.
fn pastes(mtm: MainThreadMarker, gaps: &[u64]) {
    let mut at = Instant::now();
    for gap in gaps {
        command_v(mtm, 50);
        at += Duration::from_millis(*gap);
        live_until(mtm, at);
    }
}

/// Somebody asked for a clip of the queue.
pub fn asked(clip: i64, kind: &NSString) {
    let title = app().store().clip(clip).ok().flatten().map(|c| c.title).unwrap_or_default();
    say!("   {title:?} as {kind}, {} after V: {}", since_v(), hands());
}

/// What the app can know, without a permission.
pub fn hands() -> String {
    // SAFETY: they only answer.
    unsafe {
        let ago = |kind| CGEventSourceSecondsSinceLastEventType(0, kind);
        format!(
            "keys {}, changes {}, key {:.3}, modifiers {:.3}, flags {:x}, click {:.2}, right {:.2}, secure {}",
            CGEventSourceCounterForEventType(0, 10),
            CGEventSourceCounterForEventType(0, 12),
            ago(10),
            ago(12),
            CGEventSourceFlagsState(0) & 0x00FF_0000,
            ago(2),
            ago(3),
            IsSecureEventInputEnabled() != 0
        )
    }
}

// MARK: Other apps

fn attribute(e: &AnyObject, name: &str) -> Option<Retained<AnyObject>> {
    let mut value = std::ptr::null_mut();
    // SAFETY: the element is valid, and what is copied is released by `Retained`.
    unsafe {
        let failed = AXUIElementCopyAttributeValue(e, &*NSString::from_str(name), &mut value);
        if failed != 0 { None } else { Retained::from_raw(value) }
    }
}

fn children(e: &AnyObject) -> Vec<Retained<AnyObject>> {
    let all = attribute(e, "AXChildren").and_then(|c| c.downcast::<NSArray>().ok());
    all.map(|a| a.to_vec()).unwrap_or_default()
}

fn title(e: &AnyObject) -> String {
    attribute(e, "AXTitle").and_then(|t| t.downcast::<NSString>().ok()).map(|t| t.to_string()).unwrap_or_default()
}

fn middle(e: &AnyObject) -> Option<NSPoint> {
    let (mut at, mut size) = (NSPoint::ZERO, NSSize::ZERO);
    let (p, s) = (attribute(e, "AXPosition")?, attribute(e, "AXSize")?);
    // SAFETY: 1 is a point and 2 a size.
    let there =
        unsafe { AXValueGetValue(&*p, 1, (&raw mut at).cast()) && AXValueGetValue(&*s, 2, (&raw mut size).cast()) };
    (there && size.width > 0.0).then(|| NSPoint::new(at.x + size.width / 2.0, at.y + size.height / 2.0))
}

fn front() -> (String, i32) {
    let app = NSWorkspace::sharedWorkspace().frontmostApplication();
    let id = app.as_ref().and_then(|a| a.bundleIdentifier()).map(|s| s.to_string()).unwrap_or_default();
    (id, app.map_or(0, |a| a.processIdentifier()))
}

fn wait_front(mtm: MainThreadMarker, id: &str, seconds: u64) -> bool {
    let end = Instant::now() + Duration::from_secs(seconds);
    while Instant::now() < end {
        if front().0 == id {
            live(mtm, 1500);
            return true;
        }
        live(mtm, 100);
    }
    say!("   {id} never came to the front, {} is there", front().0);
    false
}

/// Clicks a menu of the app in front, and then one of its items.
fn choose_in_menu(mtm: MainThreadMarker, menu: &str, item: &str) -> Option<()> {
    // SAFETY: plain calls, and `Retained` releases the element.
    let app = unsafe { Retained::from_raw(AXUIElementCreateApplication(front().1)) }?;
    let bar = attribute(&app, "AXMenuBar")?;
    let top = children(&bar).into_iter().find(|m| title(m) == menu)?;
    click(mtm, middle(&top)?);
    live(mtm, 700);
    let list = children(&top).into_iter().next()?;
    let target = children(&list).into_iter().find(|i| title(i) == item)?;
    click(mtm, middle(&target)?);
    Some(())
}

/// Opens the menu of a point with the right button, and clicks one of its items.
fn choose_in_context(mtm: MainThreadMarker, at: NSPoint, item: &str) -> Option<()> {
    mouse(5, at, 0);
    live(mtm, 80);
    mouse(3, at, 1);
    live(mtm, 60);
    mouse(4, at, 1);
    live(mtm, 900);
    // SAFETY: plain calls, and `Retained` releases the elements.
    let all = unsafe { Retained::from_raw(AXUIElementCreateSystemWide()) }?;
    let found = (-70..70).flat_map(|y| [25.0, 90.0, -90.0].map(|x| (x, f64::from(y) * 9.0))).find_map(|(x, y)| {
        let mut e = std::ptr::null_mut();
        let failed = unsafe { AXUIElementCopyElementAtPosition(&*all, (at.x + x) as f32, (at.y + y) as f32, &mut e) };
        let e = unsafe { Retained::from_raw(e) }.filter(|_| failed == 0)?;
        (title(&e) == item).then(|| middle(&e)).flatten()
    });
    match found {
        Some(p) => click(mtm, p),
        None => press(mtm, 53, None),
    }
    found.map(|_| ())
}

fn picture(shots: Option<&Path>, name: &str) {
    tell();
    if let Some(dir) = shots {
        let _ = Command::new("screencapture").arg("-x").arg(dir.join(format!("probe-{name}.png"))).status();
    }
}

// MARK: How long an app takes for one paste

struct Given(Vec<(String, Vec<u8>)>);

define_class!(
    // SAFETY: NSObject has no subclassing requirements and Careful has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "CopylatchProbe"]
    #[ivars = Given]
    struct Careful;

    unsafe impl NSObjectProtocol for Careful {}

    unsafe impl NSPasteboardItemDataProvider for Careful {
        /// Gives only what is asked for, so that every question of an app is seen.
        #[unsafe(method(pasteboard:item:provideDataForType:))]
        fn provide(&self, _: Option<&NSPasteboard>, item: &NSPasteboardItem, kind: &NSPasteboardType) {
            say!("     {kind}, {} after V", since_v());
            let name = kind.to_string();
            if let Some((_, data)) = self.ivars().0.iter().find(|(k, _)| *k == name) {
                item.setData_forType(&NSData::with_bytes(data), kind);
            }
        }
    }
);

/// Pastes something once, and tells what the app in front asks for and when.
fn span(mtm: MainThreadMarker, name: &str, items: &[&[(&str, &[u8])]]) {
    tell();
    let (objects, givers): (Vec<_>, Vec<_>) = items
        .iter()
        .map(|kinds| {
            let given = Given(kinds.iter().map(|(k, d)| (k.to_string(), d.to_vec())).collect());
            let this = Careful::alloc(mtm).set_ivars(given);
            // SAFETY: NSObject's designated initializer.
            let giver: Retained<Careful> = unsafe { msg_send![super(this), init] };
            let types: Vec<_> = kinds.iter().map(|(k, _)| NSString::from_str(k)).collect();
            let item = NSPasteboardItem::new();
            item.setDataProvider_forTypes(ProtocolObject::from_ref(&*giver), &NSArray::from_retained_slice(&types));
            item.setData_forType(&NSData::new(), &NSString::from_str("org.nspasteboard.TransientType"));
            (ProtocolObject::from_retained(item), giver)
        })
        .unzip();
    let board = NSPasteboard::generalPasteboard();
    // As the clips one by one do, or something in macOS asks for files right away.
    board.prepareForNewContentsWithOptions(NSPasteboardContentsOptions::CurrentHostOnly);
    let objects: Vec<Retained<ProtocolObject<dyn NSPasteboardWriting>>> = objects;
    board.writeObjects(&NSArray::from_retained_slice(&objects));
    live(mtm, 700);
    say!("-- {name}, one paste, in front {}", front().0);
    paste(mtm, 1300);
    drop(givers);
}

const FORMATTED: [&[(&str, &[u8])]; 1] = [&[
    (uti::TEXT, b"misura "),
    (uti::HTML, b"<meta charset=utf-8><b>misura</b> "),
    (uti::RTF, br"{\rtf1\ansi\b misura }"),
]];

// MARK: Clips

/// Copies these texts and begins to paste them one by one, in the same order. They have a
/// format, like most of what is copied from a page.
fn start(mtm: MainThreadMarker, name: &str, texts: &[&str], directly: bool) {
    let board = NSPasteboard::generalPasteboard();
    app().store().clear().expect("cleared");
    for t in texts {
        let html = format!("<b>{}</b>{}", t.trim(), if t.ends_with('\n') { "<br>" } else { "" });
        copy(mtm, &board, "Notes", &[&[(uti::TEXT, t.as_bytes()), (uti::HTML, html.as_bytes())]]);
    }
    begin(mtm, name, directly);
}

/// All that is in the history, from the oldest.
fn begin(mtm: MainThreadMarker, name: &str, directly: bool) {
    tell();
    let mut ids: Vec<i64> = app().store().rows(&Query::default(), None).expect("rows").iter().map(|r| r.id).collect();
    ids.reverse();
    app().use_in_turn(&ids, false, directly);
    say!("== {name}: {} to paste, in front {}", app().queue().left(), front().0);
    live(mtm, 1000);
}

fn left() -> usize {
    app().queue().left()
}

const WORDS: [&str; 6] = ["uno\n", "due\n", "tre\n", "quattro\n", "cinque\n", "sei\n"];
const QUICKLY: [u64; 6] = [500, 300, 250, 200, 160, 900];
const AT_ONCE: [u64; 6] = [130, 130, 130, 130, 130, 900];

// MARK: A page

type Told = Arc<Mutex<Vec<String>>>;

const PAGE: &str = "<!doctype html><meta charset=utf-8><title>probe</title>
<style>input,textarea,div{position:fixed;left:40px;width:400px;height:40px;font-size:18px} div{background:#eee;overflow:auto}</style>
<input id=name style='top:20px'><input id=word type=password style='top:80px'><input id=mail style='top:140px'>
<textarea id=busy style='top:20px;left:500px;height:200px'></textarea><textarea id=own style='top:240px;left:500px;height:90px'></textarea><textarea id=soft style='top:350px;left:500px;height:90px'></textarea><textarea id=note style='top:200px;height:130px'></textarea><div id=rich contenteditable style='top:350px;height:130px'></div>
<script>const tell = s => fetch('/log?' + encodeURIComponent(s).replaceAll('%0A','/'));
const all = [...document.querySelectorAll('input,textarea,div')];
const top0 = () => window.mozInnerScreenY ?? (screenY + outerHeight - innerHeight);
const where = () => all.forEach(e => { const r = e.getBoundingClientRect();
  tell('at ' + e.id + ' ' + (screenX + r.x + r.width/2) + ' ' + (top0() + r.y + r.height/2)) });
setTimeout(where, 1500); setTimeout(where, 4000);
const work = ms => { const from = performance.now(); while (performance.now() - from < ms); };
all.forEach(e => {
  e.onpaste = p => { const d = p.clipboardData, t = d.getData('text/plain'), h = d.getData('text/html');
    tell('paste in ' + e.id + ': ' + t + ' and ' + h.length + ' of html');
    if (e.id == 'own') { p.preventDefault(); e.setRangeText(t, e.selectionStart, e.selectionEnd, 'end'); work(450); tell('own = ' + e.value) } };
  e.oninput = () => { if (e.id == 'busy') work(450); if (e.id == 'soft') work(200); tell(e.id + ' = ' + (e.value ?? e.innerText)) } });
</script>";

/// A page that tells what is pasted in it.
fn serve(told: Told) -> u16 {
    let server = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = server.local_addr().expect("an address").port();
    // One thread each: browsers open more connections than they use.
    std::thread::spawn(move || {
        for stream in server.incoming().flatten() {
            let told = told.clone();
            std::thread::spawn(move || answer(&stream, &told));
        }
    });
    port
}

fn answer(stream: &std::net::TcpStream, told: &Told) {
    let mut line = String::new();
    let mut reader = BufReader::new(stream);
    if reader.read_line(&mut line).is_ok_and(|n| n == 0) {
        return;
    }
    let mut header = String::new();
    while reader.read_line(&mut header).is_ok_and(|n| n > 2) {
        header.clear();
    }
    let path = line.split(' ').nth(1).unwrap_or_default().to_string();
    let body = if let Some(s) = path.strip_prefix("/log?") {
        let all = [("%20", " "), ("%3D", "="), ("%2F", "/"), ("%2C", ","), ("%3A", ":"), ("%C2%A0", " ")];
        let s = all.iter().fold(s.to_string(), |s, (from, to)| s.replace(from, to));
        say!("   page: {s}");
        told.lock().expect("told").push(s);
        ""
    } else {
        PAGE
    };
    let mut stream = stream;
    let _ = write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}

fn place(told: &Told, id: &str) -> Option<NSPoint> {
    let all = told.lock().expect("told");
    let line = all.iter().rev().find_map(|l| l.strip_prefix(&format!("at {id} ")).map(str::to_string))?;
    let mut n = line.split(' ').filter_map(|n| n.parse::<f64>().ok());
    Some(NSPoint::new(n.next()?, n.next()?))
}

const A: u16 = 0;
const ESCAPE: u16 = 53;

/// Clicks a field, empties it and leaves the cursor there.
fn enter(mtm: MainThreadMarker, at: NSPoint) {
    click(mtm, at);
    live(mtm, 300);
    press(mtm, A, Some((55, COMMAND)));
    live(mtm, 100);
    press(mtm, 51, None);
    live(mtm, 300);
}

fn browser(mtm: MainThreadMarker, shots: Option<&Path>, name: &str, id: &str, told: &Told) {
    let there = || ["name", "word", "note", "rich", "busy", "own", "soft"].map(|id| place(told, id));
    let end = Instant::now() + Duration::from_secs(60);
    while there().iter().any(Option::is_none) && Instant::now() < end {
        live(mtm, 200);
    }
    live(mtm, 3000);
    // One that is not in front gets there with a click.
    if let (Some(at), true) = (there()[2], front().0 != id) {
        say!("   {} is in front, clicking {name}", front().0);
        click(mtm, at);
        live(mtm, 1500);
    }
    let [Some(first), Some(word), Some(note), Some(rich), Some(busy), Some(own), Some(soft)] = there() else {
        picture(shots, name);
        return say!("   {name} never told where its fields are");
    };
    for (at, field) in [(note, "plain"), (rich, "formatted")] {
        enter(mtm, at);
        span(mtm, &format!("{name}, {field} field"), &FORMATTED);
        span(mtm, &format!("{name}, {field} field again"), &FORMATTED);
    }
    // A form, field after field: the second one is a password.
    enter(mtm, first);
    start(mtm, &format!("{name}, a form"), &["michele", "segreto", "posta", "nota"], false);
    for _ in 0..4 {
        paste(mtm, 450);
        say!("   left {}", left());
        press(mtm, TAB, None);
        live(mtm, 350);
    }
    enter(mtm, first);
    start(mtm, &format!("{name}, a form in a hurry"), &["michele2", "segreto2", "posta2", "nota2"], false);
    for _ in 0..4 {
        let at = Instant::now();
        paste(mtm, 150);
        press(mtm, TAB, None);
        live_until(mtm, at + Duration::from_millis(300));
    }
    live(mtm, 700);
    say!("   left {}", left());
    picture(shots, &format!("{name}-form"));
    // ⌘ comes up before the browser asks, and in this field nobody knows when it was down.
    enter(mtm, word);
    start(mtm, &format!("{name}, a password with quick fingers"), &["chiave1", "chiave2"], false);
    for _ in 0..2 {
        command_v(mtm, 0);
        live(mtm, 1000);
        say!("   left {}", left());
    }
    for (at, field) in [(note, "plain"), (rich, "formatted")] {
        enter(mtm, at);
        start(mtm, &format!("{name}, quickly in the {field} field"), &WORDS, false);
        pastes(mtm, &QUICKLY);
        say!("   left {}", left());
    }
    enter(mtm, note);
    start(mtm, &format!("{name}, as quickly as one can"), &WORDS, false);
    pastes(mtm, &AT_ONCE);
    say!("   left {}", left());
    // V again and again, without letting go of Command.
    enter(mtm, note);
    start(mtm, &format!("{name}, with Command held down"), &WORDS, false);
    key(55, true, COMMAND);
    for _ in 0..6 {
        key(V, true, COMMAND);
        V_AT.set(Some(Instant::now()));
        live(mtm, 60);
        key(V, false, COMMAND);
        live(mtm, 140);
    }
    key(55, false, 0);
    live(mtm, 700);
    say!("   left {}", left());
    // It takes a while for each one, and the keys do not wait for it.
    for (at, how) in [(busy, "busy after it"), (own, "that pastes by itself"), (soft, "a little busy")] {
        enter(mtm, at);
        live(mtm, 600);
        start(mtm, &format!("{name}, quickly in a page {how}"), &WORDS, false);
        pastes(mtm, &[200, 200, 200, 200, 200, 3500]);
        say!("   left {}", left());
    }
    picture(shots, &format!("{name}-quickly"));
    enter(mtm, note);
    start(mtm, &format!("{name}, with the menus"), &["edit1", "edit2", "context1", "context2"], false);
    for _ in 0..2 {
        say!("   menu {:?}", choose_in_menu(mtm, "Edit", "Paste"));
        live(mtm, 900);
        say!("   left {}", left());
    }
    for _ in 0..2 {
        say!("   context {:?}", choose_in_context(mtm, note, "Paste"));
        live(mtm, 900);
        say!("   left {}", left());
    }
    // Nobody pastes here, and yet something is pressed with ⌘ and a menu opens.
    enter(mtm, note);
    start(mtm, &format!("{name}, a menu and nothing else"), &["solo1", "solo2"], false);
    press(mtm, A, Some((55, COMMAND)));
    live(mtm, 500);
    mouse(3, note, 1);
    live(mtm, 60);
    mouse(4, note, 1);
    live(mtm, 900);
    press(mtm, ESCAPE, None);
    live(mtm, 500);
    say!("   left {}, it must be 2", left());
    pastes(mtm, &[700, 700]);
    say!("   left {}", left());
    picture(shots, &format!("{name}-menus"));
    // The address bar offers to paste and go, and for that it may look. Just before,
    // something else is pressed with Command, which may seem one more paste.
    let bar = match name {
        "safari" => NSPoint::new(512.0, 57.0),
        "chrome" => NSPoint::new(512.0, 116.0),
        _ => NSPoint::new(512.0, 86.0),
    };
    enter(mtm, note);
    start(mtm, &format!("{name}, the menu of the address"), &["barra1", "barra2", "barra3"], false);
    paste(mtm, 400);
    press(mtm, A, Some((55, COMMAND)));
    live(mtm, 200);
    paste(mtm, 700);
    say!("   now the menu, left {}", left());
    mouse(5, bar, 0);
    live(mtm, 80);
    mouse(3, bar, 1);
    live(mtm, 60);
    mouse(4, bar, 1);
    live(mtm, 1000);
    picture(shots, &format!("{name}-address"));
    say!("   left {}, it must be 1", left());
    press(mtm, ESCAPE, None);
    live(mtm, 500);
    enter(mtm, note);
    paste(mtm, 700);
    say!("   left {}", left());
}

/// Another process that reads whatever is copied, and does not care about markers.
pub fn read_all() -> ! {
    let board = NSPasteboard::generalPasteboard();
    let mut seen = board.changeCount();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(20) {
        let count = board.changeCount();
        if count != seen {
            seen = count;
            let text = board.stringForType(&NSString::from_str(uti::TEXT)).map(|s| s.to_string());
            say!("   the other manager read {text:?}");
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    std::process::exit(0)
}

// MARK: Everything

fn text_of(file: &Path) -> String {
    let out = Command::new("textutil").args(["-convert", "txt", "-stdout"]).arg(file).output();
    out.map(|o| String::from_utf8_lossy(&o.stdout).trim().replace('\n', " / ")).unwrap_or_default()
}

fn save(mtm: MainThreadMarker) {
    press(mtm, S_KEY, Some((55, COMMAND)));
    live(mtm, 1200);
}

pub fn run(mtm: MainThreadMarker, dir: &Path, shots: Option<&Path>) {
    LazyLock::force(&BEGINNING);
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(600));
        say!("gave up");
        tell();
        std::process::exit(0);
    });
    // SAFETY: only answers.
    say!("trusted: {}, {}", unsafe { AXIsProcessTrusted() }, hands());
    // The window of a new version would come to the front, over the pages.
    app().apply(Settings { paste_directly: true, check_updates: false, ..Settings::default() });
    let dir: PathBuf = dir.join("probe");
    std::fs::create_dir_all(&dir).expect("folder");

    let told = Told::default();
    let url = format!("http://127.0.0.1:{}/", serve(told.clone()));
    let profile = format!("--user-data-dir={}", dir.join("chrome").display());
    let chrome =
        ["--no-first-run", "--no-default-browser-check", "--use-mock-keychain", "--disable-sync", &profile, &url];
    let fox = dir.join("firefox");
    std::fs::create_dir_all(&fox).expect("folder");
    let quiet = [
        "browser.aboutwelcome.enabled\", false",
        "browser.preonboarding.enabled\", false",
        "termsofuse.bypassNotification\", true",
        "datareporting.policy.dataSubmissionEnabled\", false",
        "browser.shell.checkDefaultBrowser\", false",
        "browser.startup.homepage_override.mstone\", \"ignore\"",
        "startup.homepage_welcome_url\", \"\"",
        "signon.rememberSignons\", false",
    ];
    let quiet: String = quiet.iter().map(|q| format!("user_pref(\"{q});\n")).collect();
    std::fs::write(fox.join("user.js"), quiet).expect("preferences");
    let profile = fox.display().to_string();
    let firefox = ["-no-remote", "-profile", &profile, &url];
    let try_in = |name: &str, id: &str, program: &str, args: &[&str]| {
        told.lock().expect("told").clear();
        let quiet = || std::process::Stdio::null();
        let child = Command::new(program).args(args).stdout(quiet()).stderr(quiet()).spawn();
        if child.is_ok() {
            browser(mtm, shots, name, id, &told);
        } else {
            say!("   no {name}: {child:?}");
        }
        if let Ok(mut c) = child {
            let _ = c.kill();
        }
        live(mtm, 500);
    };
    try_in("safari", "com.apple.Safari", "/usr/bin/open", &["-a", "Safari", &url]);
    let _ = Command::new("pkill").args(["-x", "Safari"]).status();
    try_in("chrome", "com.google.Chrome", "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome", &chrome);
    try_in("firefox", "org.mozilla.firefox", "/Applications/Firefox.app/Contents/MacOS/firefox", &firefox);

    text_edit(mtm, &dir, shots);
    terminal(mtm, &dir, shots);
    finder(mtm, &dir, shots);
    say!("done");
    tell();
    let _ = std::io::stdout().flush();
}

fn text_edit(mtm: MainThreadMarker, dir: &Path, shots: Option<&Path>) {
    let file = dir.join("prova.rtf");
    std::fs::write(&file, r"{\rtf1\ansi }").expect("file");
    let _ = Command::new("open").args(["-a", "TextEdit"]).arg(&file).status();
    if !wait_front(mtm, "com.apple.TextEdit", 30) {
        return;
    }
    span(mtm, "TextEdit, for the first time", &FORMATTED);
    span(mtm, "TextEdit", &FORMATTED);
    live(mtm, 1500);
    start(mtm, "TextEdit, quickly", &WORDS, false);
    pastes(mtm, &QUICKLY);
    save(mtm);
    say!("   left {}, text: {}", left(), text_of(&file));

    live(mtm, 1500);
    start(mtm, "TextEdit, quickly again", &WORDS, false);
    pastes(mtm, &QUICKLY);
    save(mtm);
    say!("   left {}, text: {}", left(), text_of(&file));

    start(mtm, "TextEdit, after going to another app and back", &["qui1\n", "qui2\n", "qui3\n"], false);
    paste(mtm, 700);
    let _ = Command::new("open").args(["-a", "Finder"]).status();
    live(mtm, 1500);
    say!("   left {} in {}", left(), front().0);
    let _ = Command::new("open").args(["-a", "TextEdit"]).status();
    live(mtm, 1500);
    say!("   left {} in {}", left(), front().0);
    paste(mtm, 700);
    paste(mtm, 700);
    save(mtm);
    say!("   left {}, text: {}", left(), text_of(&file));

    start(mtm, "TextEdit, with the menus", &["edit1\n", "edit2\n", "context1\n", "context2\n"], false);
    for _ in 0..2 {
        say!("   menu {:?}", choose_in_menu(mtm, "Edit", "Paste"));
        live(mtm, 900);
        say!("   left {}", left());
    }
    let window = unsafe { Retained::from_raw(AXUIElementCreateApplication(front().1)) };
    let at = window.and_then(|w| attribute(&w, "AXFocusedWindow")).and_then(|w| middle(&w));
    for _ in 0..2 {
        let done = at.and_then(|at| choose_in_context(mtm, at, "Paste"));
        say!("   context {done:?} at {at:?}");
        live(mtm, 900);
        say!("   left {}", left());
    }
    save(mtm);
    say!("   left {}, text: {}", left(), text_of(&file));

    start(mtm, "TextEdit, the first pasted by the app", &["noi1\n", "noi2\n", "noi3\n"], true);
    paste(mtm, 500);
    paste(mtm, 500);
    save(mtm);
    say!("   left {}, text: {}", left(), text_of(&file));
    picture(shots, "textedit");

    let reader = Command::new(std::env::current_exe().expect("path")).args(["--self-test", "--probe-reader"]).spawn();
    live(mtm, 1000);
    start(mtm, "TextEdit, with a manager that reads everything", &["altro1\n", "altro2\n", "altro3\n"], false);
    (0..3).for_each(|_| paste(mtm, 1200));
    save(mtm);
    say!("   left {}, text: {}", left(), text_of(&file));
    if let Ok(mut r) = reader {
        let _ = r.kill();
    }
    app().queue().stop();
    let _ = Command::new("pkill").args(["-x", "TextEdit"]).status();
    live(mtm, 500);

    // A picture between two texts.
    let folder = dir.join("mista.rtfd");
    std::fs::create_dir_all(&folder).expect("folder");
    std::fs::write(folder.join("TXT.rtf"), r"{\rtf1\ansi }").expect("file");
    let _ = Command::new("open").args(["-a", "TextEdit"]).arg(&folder).status();
    if wait_front(mtm, "com.apple.TextEdit", 30) {
        let board = NSPasteboard::generalPasteboard();
        app().store().clear().expect("cleared");
        copy(mtm, &board, "Notes", &[&[(uti::TEXT, b"prima ")]]);
        let png = std::fs::read("docs/images/panel-light.png").expect("a picture");
        copy(mtm, &board, "Preview", &[&[(uti::PNG, &png)]]);
        copy(mtm, &board, "Notes", &[&[(uti::TEXT, b" dopo")]]);
        begin(mtm, "TextEdit, a picture between two texts", false);
        (0..3).for_each(|_| paste(mtm, 900));
        save(mtm);
        let names: Vec<_> = std::fs::read_dir(&folder).expect("dir").flatten().map(|e| e.file_name()).collect();
        say!("   left {}, text: {:?}, files {names:?}", left(), text_of(&folder));
        picture(shots, "mixed");
    }
    let _ = Command::new("pkill").args(["-x", "TextEdit"]).status();
    live(mtm, 500);
}

fn terminal(mtm: MainThreadMarker, dir: &Path, shots: Option<&Path>) {
    let (script, out) = (dir.join("prova.command"), dir.join("terminal.txt"));
    std::fs::write(&script, format!("#!/bin/bash\ncat > '{}'\n", out.display())).expect("script");
    let _ = Command::new("chmod").arg("+x").arg(&script).status();
    let _ = Command::new("open").args(["-a", "Terminal"]).arg(&script).status();
    if !wait_front(mtm, "com.apple.Terminal", 30) {
        return;
    }
    live(mtm, 1500);
    start(mtm, "Terminal, quickly", &WORDS, false);
    pastes(mtm, &QUICKLY);
    picture(shots, "terminal");
    press(mtm, D, Some((59, CONTROL)));
    live(mtm, 800);
    let text = std::fs::read_to_string(&out).unwrap_or_default().trim().replace('\n', " / ");
    say!("   left {}, text: {text}", left());
    tell();
    let _ = Command::new("pkill").args(["-x", "Terminal"]).status();
    live(mtm, 500);
}

fn finder(mtm: MainThreadMarker, dir: &Path, shots: Option<&Path>) {
    let (from, to) = (dir.join("da"), dir.join("a"));
    std::fs::create_dir_all(&from).expect("folder");
    std::fs::create_dir_all(&to).expect("folder");
    let board = NSPasteboard::generalPasteboard();
    app().store().clear().expect("cleared");
    let url = |n: &str| {
        let file = from.join(n);
        std::fs::write(&file, n).expect("file");
        format!("file://{}", file.display())
    };
    let [a, b, c] = ["a.txt", "b.txt", "c.txt"].map(url);
    copy(mtm, &board, "Finder", &[&[(uti::FILE_URL, a.as_bytes())], &[(uti::FILE_URL, b.as_bytes())]]);
    copy(mtm, &board, "Finder", &[&[(uti::FILE_URL, c.as_bytes())]]);
    let _ = Command::new("open").arg(&to).status();
    if !wait_front(mtm, "com.apple.finder", 20) {
        return;
    }
    let more = ["d.txt", "e.txt", "f.txt"].map(url);
    let three = more.each_ref().map(|u| [(uti::FILE_URL, u.as_bytes())]);
    span(mtm, "Finder, three files", &three.each_ref().map(|f| &f[..]));
    begin(mtm, "Finder, two files and then one", false);
    for _ in 0..2 {
        paste(mtm, 2000);
        let names: Vec<_> = std::fs::read_dir(&to).expect("dir").flatten().map(|e| e.file_name()).collect();
        say!("   left {}, files {names:?}", left());
    }
    picture(shots, "finder");
}
