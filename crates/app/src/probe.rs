//! Temporary, never to be merged. On GitHub's machine only: what other apps do when
//! they paste data that is promised, and what a click on the new menus looks like.

use crate::app::app;
use crate::strings::tr;
use crate::system;
use copylatch_core::uti;
use objc2::rc::{Retained, autoreleasepool};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSPasteboard, NSPasteboardItem, NSPasteboardItemDataProvider, NSPasteboardWriting, NSScreen, NSSearchField,
    NSWorkspace,
};
use objc2_foundation::{NSArray, NSData, NSObject, NSObjectProtocol, NSPoint, NSString};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

const V: u16 = 9;
const S_KEY: u16 = 1;
const COMMAND_KEY: u16 = 55;
const COMMAND: u64 = 0x0010_0000 | 0x0000_0008;
const KEY_DOWN: u32 = 10;
const MOUSE_UP: u32 = 2;
/// After the last request, the next one takes its place.
const REST: Duration = Duration::from_millis(100);

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn CGEventSourceKeyState(state: i32, key: u16) -> bool;
    fn CGEventSourceFlagsState(state: i32) -> u64;
    fn CGEventSourceCounterForEventType(state: i32, kind: u32) -> u32;
    fn CGEventSourceSecondsSinceLastEventType(state: i32, kind: u32) -> f64;
    fn CGEventSourceCreate(state: i32) -> *mut c_void;
    fn CGEventCreateKeyboardEvent(source: *mut c_void, code: u16, down: bool) -> *mut c_void;
    fn CGEventCreateMouseEvent(source: *mut c_void, kind: u32, at: NSPoint, button: u32) -> *mut c_void;
    fn CGEventSetFlags(event: *mut c_void, flags: u64);
    fn CGEventPost(tap: u32, event: *mut c_void);
    fn CFRelease(object: *mut c_void);
    fn AXIsProcessTrusted() -> bool;
    fn CGPreflightListenEventAccess() -> bool;
    fn CGPreflightPostEventAccess() -> bool;
}

/// V, the modifiers, how many keys went down and how long ago the last one did.
fn keys() -> (bool, u64, u32, f64) {
    // SAFETY: they only answer.
    unsafe {
        (
            CGEventSourceKeyState(0, V),
            CGEventSourceFlagsState(0) & 0x00FF_0000,
            CGEventSourceCounterForEventType(0, KEY_DOWN),
            CGEventSourceSecondsSinceLastEventType(0, KEY_DOWN),
        )
    }
}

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

fn mouse(kind: u32, at: NSPoint) {
    // SAFETY: the event is checked for null and released once.
    unsafe {
        let e = CGEventCreateMouseEvent(std::ptr::null_mut(), kind, at, 0);
        if !e.is_null() {
            CGEventPost(0, e);
            CFRelease(e);
        }
    }
}

fn click(at: NSPoint) {
    mouse(5, at);
    std::thread::sleep(Duration::from_millis(60));
    mouse(1, at);
    std::thread::sleep(Duration::from_millis(60));
    mouse(2, at);
}

struct Row {
    texts: Vec<String>,
    at: usize,
    written: Instant,
    /// Key presses when it was written.
    before: u32,
    asked: Option<Instant>,
    /// When V went down the last time.
    pressed: Instant,
}

thread_local! {
    static ROW: RefCell<Option<Row>> = const { RefCell::new(None) };
    static SOURCE: RefCell<Vec<Retained<Source>>> = const { RefCell::new(Vec::new()) };
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

#[derive(Default)]
struct Which(Cell<usize>);

define_class!(
    // SAFETY: NSObject has no subclassing requirements and Source has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "CopylatchProbeSource"]
    #[ivars = Which]
    struct Source;

    unsafe impl NSObjectProtocol for Source {}

    unsafe impl NSPasteboardItemDataProvider for Source {
        #[unsafe(method(pasteboard:item:provideDataForType:))]
        fn provide(&self, _: Option<&NSPasteboard>, item: &NSPasteboardItem, kind: &NSString) {
            use objc2::DefinedClass;
            let which = self.ivars().0.get();
            let (v, flags, count, last) = keys();
            ROW.with(|r| {
                let mut r = r.borrow_mut();
                let Some(r) = r.as_mut() else { return println!("PROBE    asked for {which} with no row") };
                println!(
                    "PROBE    asked for {} ({kind}): {:.0} ms after V, {:.0} after writing; V {v}, flags {flags:x}, {} new keys, last {:.0} ms ago",
                    r.texts.get(which).map_or("?", |t| t.trim()),
                    ms(r.pressed.elapsed()),
                    ms(r.written.elapsed()),
                    count.wrapping_sub(r.before),
                    last * 1000.0,
                );
                r.asked = Some(Instant::now());
                let text = r.texts.get(which).cloned().unwrap_or_default();
                for (t, data) in contents(&text) {
                    item.setData_forType(&NSData::with_bytes(data.as_bytes()), &NSString::from_str(t));
                }
            });
        }

        #[unsafe(method(pasteboardFinishedWithDataProvider:))]
        fn finished(&self, _: &NSPasteboard) {
            use objc2::DefinedClass;
            println!("PROBE    done with {}", self.ivars().0.get());
        }
    }
);

fn contents(text: &str) -> [(&'static str, String); 2] {
    [(uti::TEXT, text.to_string()), (uti::HTML, format!("<b>{}</b><br>", text.trim()))]
}

/// Promises a text of the row to whoever asks.
fn put(mtm: MainThreadMarker, at: usize) {
    let source = Source::alloc(mtm).set_ivars(Which(Cell::new(at)));
    // SAFETY: NSObject's designated initializer.
    let source: Retained<Source> = unsafe { msg_send![super(source), init] };
    let item = NSPasteboardItem::new();
    let types = NSArray::from_retained_slice(&contents("").map(|(t, _)| NSString::from_str(t)));
    item.setDataProvider_forTypes(objc2::runtime::ProtocolObject::from_ref(&*source), &types);
    let board = NSPasteboard::generalPasteboard();
    board.clearContents();
    let item: Retained<objc2::runtime::ProtocolObject<dyn NSPasteboardWriting>> =
        objc2::runtime::ProtocolObject::from_retained(item);
    board.writeObjects(&NSArray::from_retained_slice(&[item]));
    SOURCE.with(|s| s.borrow_mut().push(source));
    let (_, _, count, _) = keys();
    ROW.with(|r| {
        if let Some(r) = r.borrow_mut().as_mut() {
            (r.at, r.written, r.before, r.asked) = (at, Instant::now(), count, None);
        }
    });
}

/// Lets the app live, and puts the next text once the last one was read.
fn live(mtm: MainThreadMarker, time: Duration) {
    let end = Instant::now() + time;
    while Instant::now() < end {
        crate::selftest::spin(mtm, 0.004);
        let next = ROW.with(|r| {
            let r = r.borrow();
            let r = r.as_ref()?;
            (r.asked?.elapsed() >= REST && r.at + 1 < r.texts.len()).then_some(r.at + 1)
        });
        if let Some(next) = next {
            autoreleasepool(|_| put(mtm, next));
        }
    }
}

fn front() -> String {
    let app = NSWorkspace::sharedWorkspace().frontmostApplication();
    app.and_then(|a| a.bundleIdentifier()).map(|s| s.to_string()).unwrap_or_default()
}

fn wait_front(mtm: MainThreadMarker, id: &str, seconds: u64) -> bool {
    let end = Instant::now() + Duration::from_secs(seconds);
    while Instant::now() < end {
        if front() == id {
            live(mtm, Duration::from_millis(1500));
            return true;
        }
        live(mtm, Duration::from_millis(100));
    }
    println!("PROBE    {id} never came to the front, {} is there", front());
    false
}

/// Pastes as fast as a person can, and faster and faster.
fn paste_all(mtm: MainThreadMarker, name: &str) {
    let words = ["uno", "due", "tre", "quattro", "cinque", "sei"];
    let texts = words.iter().map(|w| format!("{w}\n")).collect();
    let now = Instant::now();
    ROW.with(|r| *r.borrow_mut() = Some(Row { texts, at: 0, written: now, before: 0, asked: None, pressed: now }));
    put(mtm, 0);
    println!("PROBE == {name}, in front {}", front());
    live(mtm, Duration::from_millis(1500));
    println!("PROBE    pressing");
    for gap in [900, 500, 300, 200, 160, 900] {
        ROW.with(|r| {
            if let Some(r) = r.borrow_mut().as_mut() {
                r.pressed = Instant::now();
            }
        });
        key(COMMAND_KEY, true, COMMAND);
        key(V, true, COMMAND);
        live(mtm, Duration::from_millis(60));
        key(V, false, COMMAND);
        key(COMMAND_KEY, false, 0);
        println!("PROBE    V up, next in {} ms", gap - 60);
        live(mtm, Duration::from_millis(gap - 60));
    }
}

fn save(mtm: MainThreadMarker) {
    key(COMMAND_KEY, true, COMMAND);
    key(S_KEY, true, COMMAND);
    live(mtm, Duration::from_millis(40));
    key(S_KEY, false, COMMAND);
    key(COMMAND_KEY, false, 0);
    live(mtm, Duration::from_millis(1500));
}

fn picture(shots: Option<&Path>, name: &str) {
    if let Some(dir) = shots {
        let done = Command::new("screencapture").arg("-x").arg(dir.join(format!("probe-{name}.png"))).status();
        println!("PROBE    picture {name}: {done:?}");
    }
}

/// A page that tells what is pasted in it.
fn serve() -> u16 {
    let server = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = server.local_addr().expect("an address").port();
    std::thread::spawn(move || {
        for stream in server.incoming().flatten() {
            let mut line = String::new();
            let mut reader = BufReader::new(&stream);
            let _ = reader.read_line(&mut line);
            let mut header = String::new();
            while reader.read_line(&mut header).is_ok_and(|n| n > 2) {
                header.clear();
            }
            let path = line.split(' ').nth(1).unwrap_or_default().to_string();
            let body = if path.starts_with("/log") {
                println!("PROBE    page: {}", path.trim_start_matches("/log?"));
                ""
            } else {
                "<!doctype html><title>probe</title><div id=t contenteditable autofocus style='position:fixed;inset:0;font-size:30px'></div>
                <script>t.focus(); const tell = s => fetch('/log?' + encodeURIComponent(s).replaceAll('%0A','/'));
                tell('ready ' + document.hasFocus());
                t.onpaste = e => tell('paste [' + e.clipboardData.types + '] ' + e.clipboardData.getData('text/plain'));
                setInterval(() => { if (t.innerText != window.old) { window.old = t.innerText; tell('text ' + t.innerText) } }, 300);
                </script>"
            };
            let _ = write!(
                &stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    port
}

fn middle(mtm: MainThreadMarker) -> NSPoint {
    let s = NSScreen::screens(mtm).objectAtIndex(0).frame().size;
    NSPoint::new(s.width / 2.0, s.height / 2.0)
}

/// Runs as an app of its own, which nobody gave a permission.
pub fn watch_keys(out: &Path) {
    let mut f = std::fs::File::create(out).expect("a file");
    // SAFETY: they only answer.
    let may = unsafe { (AXIsProcessTrusted(), CGPreflightListenEventAccess(), CGPreflightPostEventAccess()) };
    let _ = writeln!(f, "trusted, listen, post: {may:?}");
    let (start, mut last) = (Instant::now(), (false, 0, 0));
    while start.elapsed() < Duration::from_secs(150) {
        let (v, flags, count, _) = keys();
        if (v, flags, count) != last {
            last = (v, flags, count);
            let _ = writeln!(f, "{} V {v} flags {flags:x} keys {count}", system::now() % 1_000_000);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn start_watcher(dir: &Path) -> PathBuf {
    let bundle = dir.join("KeyProbe.app");
    let program = bundle.join("Contents/MacOS/KeyProbe");
    std::fs::create_dir_all(program.parent().expect("a folder")).expect("a bundle");
    std::fs::copy(std::env::current_exe().expect("path"), &program).expect("a program");
    let plist = r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict>
        <key>CFBundleExecutable</key><string>KeyProbe</string><key>CFBundlePackageType</key><string>APPL</string>
        <key>CFBundleIdentifier</key><string>test.copylatch.keyprobe</string><key>LSUIElement</key><true/></dict></plist>"#;
    std::fs::write(bundle.join("Contents/Info.plist"), plist).expect("plist");
    let sign = Command::new("codesign").args(["--force", "--sign", "-"]).arg(&bundle).output();
    println!("PROBE    signed {:?}", sign.map(|o| o.status.success()));
    let out = dir.join("keys.txt");
    let done = Command::new("open")
        .args(["-g", "-n"])
        .arg(&bundle)
        .args(["--args", "--self-test", "--probe-keys"])
        .arg(&out)
        .status();
    println!("PROBE    watcher {done:?}");
    out
}

pub fn run(mtm: MainThreadMarker, shots: Option<&Path>) {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(280));
        println!("PROBE gave up");
        std::process::exit(0);
    });
    let dir = std::env::temp_dir().join(format!("copylatch-probe-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("folder");
    // SAFETY: they only answer.
    let may = unsafe { (AXIsProcessTrusted(), CGPreflightListenEventAccess(), CGPreflightPostEventAccess()) };
    println!("PROBE trusted, listen, post: {may:?}, now {}", system::now() % 1_000_000);
    let watched = start_watcher(&dir);

    println!("PROBE == nobody pastes");
    let now = Instant::now();
    let texts = vec!["fermo\n".to_string(), "mai\n".to_string()];
    ROW.with(|r| *r.borrow_mut() = Some(Row { texts, at: 0, written: now, before: 0, asked: None, pressed: now }));
    put(mtm, 0);
    live(mtm, Duration::from_secs(4));

    for (name, rich) in [("prova.txt", false), ("prova.rtf", true)] {
        let file = dir.join(name);
        std::fs::write(&file, if rich { r"{\rtf1\ansi }" } else { "" }).expect("file");
        let _ = Command::new("open").args(["-a", "TextEdit"]).arg(&file).status();
        if wait_front(mtm, "com.apple.TextEdit", 30) {
            paste_all(mtm, name);
            save(mtm);
            let text = std::fs::read_to_string(&file).unwrap_or_default();
            println!("PROBE    {name} says {:?}", text.replace('\n', "/"));
        }
        picture(shots, name);
    }

    let (script, typed) = (dir.join("prova.command"), dir.join("terminal.txt"));
    std::fs::write(&script, format!("#!/bin/sh\nexec cat > '{}'\n", typed.display())).expect("script");
    let _ = Command::new("chmod").arg("+x").arg(&script).status();
    let _ = Command::new("open").args(["-a", "Terminal"]).arg(&script).status();
    if wait_front(mtm, "com.apple.Terminal", 30) {
        paste_all(mtm, "Terminal");
        println!("PROBE    Terminal says {:?}", std::fs::read_to_string(&typed).unwrap_or_default().replace('\n', "/"));
    }
    picture(shots, "terminal");

    let port = serve();
    let url = format!("http://127.0.0.1:{port}/");
    let _ = Command::new("open").args(["-a", "Safari", &url]).status();
    if wait_front(mtm, "com.apple.Safari", 40) {
        live(mtm, Duration::from_secs(3));
        click(middle(mtm));
        live(mtm, Duration::from_millis(500));
        paste_all(mtm, "Safari");
    }
    picture(shots, "safari");
    let profile = format!("--user-data-dir={}", dir.join("chrome").display());
    let _ = Command::new("open")
        .args(["-na", "Google Chrome", "--args", "--no-first-run", "--no-default-browser-check", &profile, &url])
        .status();
    if wait_front(mtm, "com.google.Chrome", 40) {
        live(mtm, Duration::from_secs(5));
        click(middle(mtm));
        live(mtm, Duration::from_millis(500));
        paste_all(mtm, "Chrome");
    }
    picture(shots, "chrome");
    ROW.with(|r| *r.borrow_mut() = None);
    println!("PROBE == without permissions");
    let seen = std::fs::read_to_string(&watched).unwrap_or_default();
    seen.lines().take(70).for_each(|l| println!("PROBE    {l}"));

    menus(mtm, shots);
    let _ = Command::new("pkill").args(["-f", "KeyProbe"]).status();
    println!("PROBE done");
    let _ = std::io::stdout().flush();
}

/// Real clicks on the magnifying glass and on the pause.
fn menus(mtm: MainThreadMarker, shots: Option<&Path>) {
    println!("PROBE == menus");
    app().open_panel(false);
    crate::selftest::spin(mtm, 0.8);
    let window = app().with_panel(|p| p.windows().0).expect("the panel");
    let page = window.contentView().expect("contents");
    let high = NSScreen::screens(mtm).objectAtIndex(0).frame().size.height;
    let on_screen = |r| {
        let m = window.convertRectToScreen(r).mid();
        NSPoint::new(m.x, high - m.y)
    };
    let search = page.subviews().iter().find_map(|v| v.downcast::<NSSearchField>().ok()).expect("the search");
    let glass = search.convertRect_toView(search.searchButtonBounds(), None);
    let pause = app().with_panel(|p| p.footer_buttons()).expect("buttons")[1].clone();
    let pause = on_screen(pause.convertRect_toView(pause.bounds(), None));
    let glass = on_screen(glass);
    println!("PROBE    the glass is at {glass:?}, the pause at {pause:?}");
    let dir = shots.map(Path::to_path_buf);
    let hand = move |at: NSPoint, name: &'static str, downs: u32| {
        let dir = dir.clone();
        std::thread::spawn(move || {
            click(at);
            std::thread::sleep(Duration::from_millis(1000));
            picture(dir.as_deref(), name);
            for _ in 0..downs {
                key(125, true, 0);
                key(125, false, 0);
                std::thread::sleep(Duration::from_millis(120));
            }
            if downs > 0 {
                key(36, true, 0);
                key(36, false, 0);
            }
            std::thread::sleep(Duration::from_millis(600));
        })
    };
    let run = |h: std::thread::JoinHandle<()>| {
        while !h.is_finished() {
            crate::selftest::spin(mtm, 0.01);
        }
        crate::selftest::spin(mtm, 0.3);
    };
    run(hand(glass, "date-menu", 2));
    println!("PROBE    typed {:?}, wanted {:?}", search.stringValue().to_string(), tr().dates[1]);
    picture(shots, "date");
    run(hand(pause, "pause-menu", 2));
    println!("PROBE    paused {:?}", app().paused_text());
    picture(shots, "paused");
    run(hand(pause, "resumed", 0));
    println!("PROBE    paused {:?}", app().paused_text());
    app().close_panel();
    // SAFETY: only asks.
    println!("PROBE    last click {:.1} s ago", unsafe { CGEventSourceSecondsSinceLastEventType(0, MOUSE_UP) });
}
