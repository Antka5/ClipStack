//! How much work the panel is, for `--speed`. `CONTRIBUTING.md` says how to lower a limit.

use super::footer::{tick, timer};
use super::helpers::*;
use super::{CELLS, FAILED, MOTION, TITLES};
use crate::app::app;
use crate::views::Tile;
use copylatch_core::store::READS;
use copylatch_core::{PanelPosition, Query, Settings, uti};
use objc2::MainThreadMarker;
use objc2::rc::autoreleasepool;
use objc2_app_kit::{NSBitmapImageFileType, NSColor, NSPasteboard, NSScreen};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering::Relaxed;
use std::time::Instant;

/// The one rule: a limit is the highest of equal runs, this many times.
const MARGIN: f64 = 1.3;

/// How the program ends after this many failures, when so many of them were only milliseconds.
/// If all were, it is 4, and only then another try makes sense.
pub(super) fn ending(failed: u32, slow: u32) -> i32 {
    match failed {
        0 => 0,
        _ if failed == slow => 4,
        _ => 1,
    }
}

/// The highest of equal runs, if what is twice the lowest would still fail. Otherwise the
/// measure is only printed.
fn highest(runs: &[f64]) -> Option<f64> {
    let (low, high) = runs.iter().fold((f64::MAX, 0.0), |(l, h): (f64, f64), r| (l.min(*r), h.max(*r)));
    (high * MARGIN < low * 2.0).then_some(high)
}

/// What was measured. The margin is not in it yet.
struct Limit {
    name: &'static str,
    /// Of the main thread: millions of instructions, and the longest stop in milliseconds.
    here: [Option<f64>; 2],
    /// Where macOS does not count instructions, as in the virtual Macs of GitHub: milliseconds
    /// of CPU, and the longest stop.
    github: [Option<f64>; 2],
    /// In one pass: rows made, titles laid out, times the list is read. Always the same, so
    /// they have no margin.
    counts: [u32; 3],
}

const fn limit(name: &'static str, here: [Option<f64>; 2], github: [Option<f64>; 2], counts: [u32; 3]) -> Limit {
    Limit { name, here, github, counts }
}

impl Limit {
    /// The work and the stop, each with its unit and the most it can be, if it is judged.
    fn against(&self, [instructions, ms, stop]: [f64; 3]) -> [(f64, &'static str, Option<f64>); 2] {
        let ([most, longest], work, unit) = if instructions > 0.0 {
            (self.here, instructions, "M instructions")
        } else {
            (self.github, ms, "ms of work")
        };
        let ceiling = CEILINGS.iter().find(|(name, _)| *name == self.name && instructions > 0.0).map(|c| c.1);
        let longest = longest.map(|m| m * MARGIN).into_iter().chain(ceiling).reduce(f64::min);
        [(work, unit, most.map(|m| m * MARGIN)), (stop, "ms of stop", longest)]
    }
}

/// Written by `--speed --limits`.
#[rustfmt::skip]
const LIMITS: &[Limit] = &[
    limit("first", [Some(901.669), Some(136.607)], [None, None], [13, 0, 1]),
    limit("open", [Some(270.666), Some(31.738)], [None, None], [13, 0, 1]),
    limit("tick", [Some(6.386), None], [Some(0.592), None], [0, 0, 0]),
    limit("arrows", [Some(9.318), None], [None, None], [0, 0, 0]),
    limit("search", [Some(40.463), None], [None, None], [0, 111, 14]),
    limit("arrival", [Some(38.123), None], [None, None], [1, 0, 1]),
    limit("moving", [Some(57.752), None], [None, None], [1, 0, 1]),
    limit("read_20k", [Some(21.923), None], [Some(1.485), None], [0, 0, 1]),
    limit("find_20k", [Some(90.966), None], [Some(8.658), None], [0, 0, 3]),
    limit("search_20k", [Some(135.875), None], [None, None], [0, 111, 14]),
    limit("first_preview", [Some(66.614), None], [None, None], [0, 0, 0]),
    limit("preview_2k", [Some(72.264), None], [None, None], [0, 0, 0]),
    limit("preview_5k", [Some(85.81), None], [None, None], [0, 0, 0]),
];

/// The longest a stop can be on a MacBook, in milliseconds and all included, whatever the table
/// says: the lower of the two counts. Not one of the rule, but by hand: equal runs differ too
/// much for it, and the instructions do not see a main thread that waits, for a picture to be
/// decoded for example. Out of the table, `--limits` can neither take it away nor raise it.
const CEILINGS: [(&str, f64); 1] = [("preview_5k", 50.0)];

/// Those whose stop says something. In others it is all the work again, or the worst of many
/// steps, which is luck. On GitHub, where the clock is less steady, only that of the previews.
const STOPS: [&str; 7] = ["first", "open", "arrival", "moving", "first_preview", "preview_2k", "preview_5k"];

pub(super) fn names() -> Vec<&'static str> {
    LIMITS.iter().map(|l| l.name).collect()
}

const TOLD: [&str; 6] = ["instructions", "ms", "stop", "rows", "titles", "reads"];

/// The scenario of a line, and its numbers. GitHub writes something else before them. After a
/// bar there is what does not count, as the words of another launch.
fn told(line: &str) -> Option<(&str, [f64; 6])> {
    let mut words = line.split_whitespace().take_while(|w| *w != "|").skip_while(|w| *w != "speed").skip(1);
    let (name, mut numbers) = (words.next()?, [0.0; 6]);
    for (what, n) in TOLD.iter().zip(&mut numbers) {
        *n = words.next().filter(|w| w == what).and_then(|_| words.next()?.parse().ok())?;
    }
    Some((name, numbers))
}

/// The table above again, from the outputs of equal runs or from the logs of GitHub.
pub(super) fn write_limits(files: &[String]) {
    let text =
        |f: &String| String::from_utf8_lossy(&std::fs::read(f).unwrap_or_else(|e| panic!("{f}: {e}"))).into_owned();
    let text: String = files.iter().map(text).collect();
    let all: Vec<_> = text.lines().filter_map(told).collect();
    for l in LIMITS {
        let (here, github): (Vec<_>, Vec<_>) =
            all.iter().filter(|(name, _)| *name == l.name).map(|(_, n)| n).partition(|n| n[0] > 0.0);
        let column = |runs: &[&[f64; 6]], i: usize| runs.iter().map(|n| n[i]).collect::<Vec<_>>();
        let pair = |runs: &[&[f64; 6]], old, work, stop| match runs.len() {
            0..3 => old,
            _ => [highest(&column(runs, work)), highest(&column(runs, 2)).filter(|_| stop)],
        };
        let new = [
            pair(&here, l.here, 0, STOPS.contains(&l.name)),
            pair(&github, l.github, 1, l.name.starts_with("preview")),
        ];
        let both = [&here[..], &github].concat();
        let counts =
            [3, 4, 5].map(|i| column(&both, i).into_iter().reduce(f64::max).map_or(l.counts[i - 3], |n| n as u32));
        let runs = format!("{} runs here, {} on GitHub", here.len(), github.len());
        println!("    limit({:?}, {:?}, {:?}, {counts:?}), // {runs}", l.name, new[0], new[1]);
    }
    for (name, most) in CEILINGS {
        println!("    {name}: a stop of {most} ms at most, by hand, also where the table allows more or says None.");
    }
    println!("With less than three runs the numbers stay as they were. None: equal runs differ too much.");
}

/// The rule itself.
pub(super) fn limiting() {
    let low = [10.0, 12.0, 15.0];
    check!("a limit is the highest of equal runs", highest(&low) == Some(15.0));
    check!("and there is none if something twice as slow could pass", highest(&[10.0, 15.4]).is_none());
    let near = highest(&[0.36, 0.45, 0.55]);
    check!("also when it is close", near.is_some_and(|most| most * MARGIN < 0.72) && highest(&[0.36, 0.554]).is_none());
    let line = "speed open instructions 0.00 ms 61.80 stop 50.4 rows 13 titles 0 reads 1 | in the middle 70.10";
    let read = Some(("open", [0.0, 61.8, 50.4, 13.0, 0.0, 1.0]));
    check!(
        "the lines of the logs of GitHub are read",
        told(&format!("Mac 1\tSpeed\t2026-12-25T20:00:00Z {line}")) == read
    );
    let others = ["speed open instructions", "Run --speed", &format!("     | {line}")];
    check!("others are not, nor what another launch says", others.iter().all(|l| told(l).is_none()));
    let made_up = limit("made up", [Some(10.0), Some(10.0)], [Some(10.0), None], [0; 3]);
    let ends = |numbers| {
        let over = made_up.against(numbers).map(|(n, unit, most)| (most.is_some_and(|m| n > m), is_time(unit)));
        let count = |f: &dyn Fn(&(bool, bool)) -> bool| over.iter().filter(|o| f(o)).count() as u32;
        ending(count(&|o| o.0), count(&|o| o.0 && o.1))
    };
    let (few, many) = (12.0, 14.0);
    check!("nothing too much ends well", ends([few, many, few]) == 0);
    check!("only time can be tried again", ends([few, few, many]) == 4 && ends([0.0, many, many]) == 4);
    let (name, ceiling) = CEILINGS[0];
    let longest =
        |table, instructions| limit(name, [None, table], [None, table], [0; 3]).against([instructions, few, few])[1].2;
    check!("a ceiling by hand has no margin", longest(None, few) == Some(ceiling));
    check!("a table that allows more does not raise it", longest(Some(ceiling - 1.0), few) == Some(ceiling));
    check!("one that allows less counts", longest(Some(10.0), few) == Some(10.0 * MARGIN));
    check!("and it is not for GitHub", {
        longest(None, 0.0).is_none() && longest(Some(ceiling), 0.0) == Some(ceiling * MARGIN)
    });
    check!("instructions cannot, alone or with time", ends([many, few, few]) == 1 && ends([many, few, many]) == 1);
}

fn is_time(unit: &str) -> bool {
    unit.starts_with("ms")
}

fn cpu(clock: libc::clockid_t) -> f64 {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: fills a plain struct.
    unsafe { libc::clock_gettime(clock, &mut t) };
    t.tv_sec as f64 * 1000.0 + t.tv_nsec as f64 / 1e6
}

/// Of this thread, so far: millions of instructions, zero where macOS does not count them, and
/// milliseconds. Then those of all threads.
fn work() -> [f64; 3] {
    unsafe extern "C" {
        /// Instructions, then cycles.
        fn thread_selfcounts(kind: i32, out: *mut u64, size: usize) -> i32;
    }
    let mut counted = [0u64; 2];
    // SAFETY: fills the two numbers, or says that it did not.
    let failed = unsafe { thread_selfcounts(1, counted.as_mut_ptr(), size_of_val(&counted)) } != 0;
    let instructions = if failed { 0.0 } else { counted[0] as f64 / 1e6 };
    [instructions, cpu(libc::CLOCK_THREAD_CPUTIME_ID), cpu(libc::CLOCK_PROCESS_CPUTIME_ID)]
}

/// `scripts/flame.py` looks for this name.
#[inline(never)]
fn measured(step: &dyn Fn()) -> [f64; 3] {
    let before = work();
    autoreleasepool(|_| step());
    let after = work();
    [0, 1, 2].map(|i| after[i] - before[i])
}

thread_local! {
    /// Since when the main thread has not rested.
    static SINCE: Cell<Option<Instant>> = const { Cell::new(None) };
    static LONGEST: Cell<f64> = const { Cell::new(0.0) };
}

fn rests() {
    if let Some(since) = SINCE.take() {
        LONGEST.set(LONGEST.get().max(since.elapsed().as_secs_f64() * 1000.0));
    }
}

/// From one sleep of the main thread to the next, whatever it does in between: turns inside
/// others, events, drawing.
fn watch() {
    type Tells = extern "C" fn(*const c_void, usize, *mut c_void);
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRunLoopGetMain() -> *const c_void;
        #[rustfmt::skip]
        fn CFRunLoopObserverCreate(
            a: *const c_void,
            when: usize,
            again: u8,
            order: isize,
            f: Tells,
            c: *const c_void,
        ) -> *const c_void;
        fn CFRunLoopAddObserver(run_loop: *const c_void, observer: *const c_void, mode: *const c_void);
        static kCFRunLoopCommonModes: *const c_void;
    }
    const BEFORE_WAITING: usize = 32;
    const AFTER_WAITING: usize = 64;
    extern "C" fn turn(_: *const c_void, when: usize, _: *mut c_void) {
        if when == BEFORE_WAITING { rests() } else { SINCE.set(Some(Instant::now())) }
    }
    // The last one before it sleeps, after what draws, and the first one after.
    for (when, order) in [(BEFORE_WAITING, isize::MAX), (AFTER_WAITING, isize::MIN)] {
        // SAFETY: documented calls. Both observers stay until the process ends.
        unsafe {
            let o = CFRunLoopObserverCreate(std::ptr::null(), when, 1, order, turn, std::ptr::null());
            CFRunLoopAddObserver(CFRunLoopGetMain(), o, kCFRunLoopCommonModes);
        }
    }
}

/// The passes of one scenario, so far.
#[derive(Default)]
struct Found {
    passes: usize,
    /// For each step: instructions, milliseconds, stops, and milliseconds of all threads.
    steps: Vec<[Vec<f64>; 4]>,
    counts: [u32; 3],
}

pub(super) struct Speed {
    only: Option<Vec<usize>>,
    /// Something that disturbs lasts a few seconds. In rounds, it cannot cover all the passes
    /// of a scenario.
    rounds: usize,
    /// Or it only measures.
    judges: bool,
    found: RefCell<BTreeMap<&'static str, Found>>,
}

impl Speed {
    /// `again` is for those who want to look at a scenario for longer.
    pub(super) fn new(only: Option<Vec<usize>>, again: usize, judges: bool) -> Speed {
        Speed { only, rounds: 3 * again, judges, found: RefCell::default() }
    }

    fn wants(&self, names: &[&str]) -> bool {
        self.only.as_ref().is_none_or(|o| o.iter().any(|i| names.contains(&LIMITS[*i].name)))
    }

    /// `prepare` is not measured. Both know the pass, counted over all the rounds, and the step.
    fn scenario(
        &self,
        name: &'static str,
        passes: usize,
        steps: usize,
        prepare: &dyn Fn(usize, usize),
        step: &dyn Fn(usize, usize),
    ) {
        if !self.wants(&[name]) {
            return;
        }
        let mut all = self.found.borrow_mut();
        let found = all.entry(name).or_default();
        found.steps.resize_with(steps, Default::default);
        let count = || [&CELLS, &TITLES, &READS].map(|c| c.load(Relaxed));
        for p in found.passes..found.passes + passes {
            let mut pass = [0; 3];
            for (s, step_found) in found.steps.iter_mut().enumerate() {
                prepare(p, s);
                let counts = count();
                LONGEST.set(0.0);
                SINCE.set(Some(Instant::now()));
                let [instructions, ms, whole] = measured(&|| step(p, s));
                rests();
                step_found.iter_mut().zip([instructions, ms, LONGEST.get(), whole]).for_each(|(f, n)| f.push(n));
                let now = count();
                pass = [0, 1, 2].map(|i| pass[i] + now[i] - counts[i]);
            }
            found.counts = [0, 1, 2].map(|i| found.counts[i].max(pass[i]));
        }
        found.passes += passes;
    }

    /// The first opening happens once for each launch, so two more are launched for it. They
    /// only measure: it is judged here, with the lowest of all.
    fn launch_again(&self) {
        if !self.judges || !self.wants(&["first"]) {
            return;
        }
        for _ in 0..2 {
            let mut other = Command::new(std::env::current_exe().expect("this program"));
            other.args(["--self-test", "--speed", "--unjudged", "--only", "first"]).stderr(Stdio::inherit());
            let ended = other.output().expect("launched again");
            let said = String::from_utf8_lossy(&ended.stdout).into_owned();
            said.lines().for_each(|l| println!("     | {l}"));
            let numbers = said.lines().find_map(told).map(|(_, n)| n);
            let well = ended.status.success() && numbers.is_some();
            check!(format!("launched again, it opens the panel: {}", ended.status), well);
            let mut all = self.found.borrow_mut();
            let first = all.get_mut("first").expect("measured here too");
            if let Some(n) = numbers {
                first.steps[0].iter_mut().zip(&n[..3]).for_each(|(f, n)| f.push(*n));
                first.counts = [0, 1, 2].map(|i| first.counts[i].max(n[i + 3] as u32));
            }
        }
    }

    /// What disturbs a step only adds to it, so the lowest pass is what counts: for the work
    /// the average of the steps, for the stop the worst of them. Gives how many failures were
    /// only milliseconds.
    fn judge(&self, l: &Limit) -> u32 {
        let mut all = self.found.borrow_mut();
        let Some(Found { steps, counts, .. }) = all.get_mut(l.name) else { return 0 };
        steps.iter_mut().flatten().for_each(|f| f.sort_by(f64::total_cmp));
        let each =
            |i: usize, at: &dyn Fn(usize) -> usize| steps.iter().map(|s| s[i][at(s[i].len())]).collect::<Vec<_>>();
        let numbers = |at: &dyn Fn(usize) -> usize| {
            let mean = |i| each(i, at).iter().sum::<f64>() / steps.len() as f64;
            [mean(0), mean(1), each(2, at).into_iter().fold(0.0, f64::max)]
        };
        let ([instructions, ms, stop], [a, b, c]) = (numbers(&|_| 0), numbers(&|n| n / 2));
        let most = [0, 1, 2].map(|i| each(i, &|n| n - 1).into_iter().fold(0.0, f64::max));
        let [rows, titles, reads] = *counts;
        println!(
            "speed {:13} instructions {instructions:.3} ms {ms:.3} stop {stop:.3} rows {rows} titles {titles} reads {reads} \
             | in the middle {a:.2} {b:.2} {c:.1} | the worst {:.2} {:.2} {:.1} | ms of all threads {:.2}",
            l.name,
            most[0],
            most[1],
            most[2],
            each(3, &|_| 0).iter().sum::<f64>() / steps.len() as f64,
        );
        if !self.judges {
            return 0;
        }
        let mut slow = 0;
        for (found, unit, most) in l.against([instructions, ms, stop]) {
            if let Some(most) = most {
                slow += u32::from(found > most && is_time(unit));
                check!(format!("{}: {found:.1} {unit}, at most {most:.1}", l.name), found <= most);
            } else {
                println!("     {}: {found:.1} {unit}, not judged on this Mac", l.name);
            }
        }
        let within = counts.iter().zip(l.counts).all(|(n, most)| *n <= most);
        let lower = if within && *counts != l.counts { ": lower the limit" } else { "" };
        check!(format!("{}: {counts:?} rows, titles and lists read, at most {:?}{lower}", l.name, l.counts), within);
        slow
    }
}

/// The preview is of the clip selected, a picture of this size, and has all the pixels that it
/// should: not nothing, nor a small one that stands in for it.
fn shows(size: Option<(u32, u32)>, large: bool) -> bool {
    autoreleasepool(|_| {
        let (id, preview) = app().with_panel(|p| (p.selected(), p.preview()))?;
        let preview = preview.filter(|p| p.clip() == id && p.is_large() == Some(large))?;
        let clip = app().store().clip(id?).ok()??;
        let (room, page) = (preview.content()?.size, preview.window().contentView()?);
        let (w, h) = find::<Tile>(&page).first()?.pixels()?;
        let scale = preview.window().backingScaleFactor();
        let whole = w as f64 == (room.width * scale).ceil() && (h as f64 - room.height * scale).abs() <= 2.0;
        Some(whole && size.is_none_or(|s| clip.size == Some(s)))
    })
    .unwrap_or(false)
}

/// Gives how many failures were only milliseconds.
pub(super) fn speed(run: Speed, mtm: MainThreadMarker, board: &NSPasteboard, dir: &Path) -> u32 {
    let begun = Instant::now();
    for s in NSScreen::screens(mtm).iter() {
        println!("     screen {:?} x{}", s.frame().size, s.backingScaleFactor());
    }
    let real = reduce_motion(false);
    app().apply(Settings {
        position: PanelPosition::Center,
        check_updates: false,
        read_images: false,
        ..app().settings()
    });
    for i in 0..100u32 {
        let mut png = painting(1280, 720, i, NSBitmapImageFileType::PNG);
        png.extend(i.to_le_bytes());
        copy(mtm, board, "Safari", &[&[(uti::PNG, &png)]]);
    }
    let now = crate::system::now();
    let texts = |base: usize, from: usize, to: usize| {
        meddle(dir, &format!("
      PRAGMA foreign_keys=ON; BEGIN;
      CREATE TEMP TABLE n AS WITH RECURSIVE r(i) AS (SELECT {from} UNION ALL SELECT i+1 FROM r WHERE i<{to})
        SELECT i, 'Appunto numero '||i||'. '||replace(hex(zeroblob(1+i*37%40)),'00','Una riga di esempio, lunga. ')||'fine '||(i*7919%100003) AS t FROM r;
      INSERT INTO clips(id,kind,title,fingerprint,app_id,app_name,app_folded,first_at,last_at,bytes)
        SELECT {base}+i,0,substr(t,1,200),randomblob(32),'com.apple.Notes','Notes','notes',{now}-i*600000,{now}-i*600000,length(t) FROM n;
      INSERT INTO reps SELECT {base}+i,0,0,'public.utf8-plain-text',CAST(t AS BLOB) FROM n;
      INSERT INTO search SELECT {base}+i,lower(t) FROM n; COMMIT;"))
    };
    texts(100_000, 1, 900);
    spin(mtm, 0.5);
    watch();
    let nothing = |_, _| ();

    let open = |_, _| {
        autoreleasepool(|_| app().open_panel(false));
        spin(mtm, 0.06);
        autoreleasepool(|_| app().close_panel());
        spin(mtm, 0.03);
    };
    run.scenario("first", 1, 1, &nothing, &open);
    // One for all, as in the app.
    let timer = timer();
    tick(&timer);
    let ticks = |_, _| (0..500).for_each(|_| tick(&timer));

    let panel = |f: &dyn Fn(&crate::panel::Panel)| {
        app().with_panel(f).expect("the panel is open");
    };
    let arrow = |_, s: usize| {
        panel(&|p| if s == 0 { p.select_first() } else { p.step(1) });
        spin(mtm, 0.03);
    };
    let word: Vec<char> = "esempio fine 7".chars().collect();
    let cleared = |_, s: usize| {
        if s == 0 {
            panel(&|p| p.type_text(""));
            spin(mtm, 0.1);
        }
    };
    let letter = |_, s: usize| {
        let typed: String = word[..=s].iter().collect();
        panel(&|p| p.type_text(&typed));
        spin(mtm, 0.03);
    };
    let n = Cell::new(0);
    let copied = |_, _| {
        let i = n.replace(n.get() + 1);
        let s = format!("Copia nuova {i}. {}", "Testo di prova abbastanza lungo. ".repeat(20));
        std::thread::sleep(std::time::Duration::from_millis(2));
        autoreleasepool(|_| write_items(board, &[&[(uti::TEXT, s.as_bytes())]]));
    };
    let arrives = |after: f64| {
        app().check_pasteboard(origin("Notes"));
        while app().pending() > 0 {
            spin(mtm, 0.01);
        }
        spin(mtm, after);
    };
    let opened = |f: &dyn Fn()| {
        autoreleasepool(|_| app().open_panel(false));
        spin(mtm, 0.3);
        f();
        autoreleasepool(|_| app().close_panel());
        spin(mtm, 0.2);
    };
    let small = run.wants(&["open", "tick", "arrows", "search", "arrival", "moving"]);
    for _ in 0..if small { run.rounds } else { 0 } {
        run.scenario("open", 5, 1, &nothing, &open);
        run.scenario("tick", 5, 1, &nothing, &ticks);
        opened(&|| {
            run.scenario("arrows", 3, 13, &nothing, &arrow);
            run.scenario("search", 2, word.len(), &cleared, &letter);
            panel(&|p| p.type_text(""));
            spin(mtm, 0.2);
            run.scenario("arrival", 4, 1, &copied, &|_, _| arrives(0.05));
            MOTION.set(true);
            run.scenario("moving", 3, 1, &copied, &|_, _| arrives(0.35));
            MOTION.set(false);
        });
    }

    if run.wants(&["read_20k", "find_20k", "search_20k", "first_preview", "preview_2k", "preview_5k"]) {
        // The first of the list is the last one copied. Before those of each size there is one to
        // begin from: every picture is measured the first time it is shown.
        const EACH: usize = 4;
        let pictures = run.rounds * EACH;
        let (white, black) = (NSColor::whiteColor(), NSColor::blackColor());
        for i in 0..2 * (pictures + 1) {
            let (w, h) = if i < pictures { (5120, 2880) } else { (2560, 1440) };
            let lines: Vec<String> =
                (0..50).map(|n| format!("Riga {n} della schermata {i}, con del testo di prova un po' lungo")).collect();
            let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
            let png = written(w, h, 26.0 * w as f64 / 2560.0, Some(&white), &black, &lines);
            copy(mtm, board, "Safari", &[&[(uti::PNG, &png)]]);
        }
        texts(1_000_000, 901, 19_900);
        let ask = |words: &str| {
            std::hint::black_box(app().store().rows(&Query::parse(words), None).expect("rows"));
        };
        let (of_2k, of_5k) = ((2560, 1440), (5120, 2880));
        // A pass without it would cost less, and the lowest one counts.
        let seen = |size: Option<(u32, u32)>, large: bool| {
            spin(mtm, 0.45);
            assert!(wait(mtm, &|| shows(size, large)), "the preview of a picture is there, all of it");
        };
        let large = |size: Option<(u32, u32)>| {
            panel(&|p| p.point_at(p.selected()));
            seen(size, true);
        };
        for round in 0..run.rounds {
            run.scenario("tick", 5, 1, &nothing, &ticks);
            run.scenario("read_20k", 8, 1, &nothing, &|_, _| ask(""));
            run.scenario("find_20k", 4, 3, &nothing, &|_, s| ask(["esempio", "fine 7919", "esempio fine 7"][s]));
            opened(&|| run.scenario("search_20k", 2, word.len(), &cleared, &letter));
            for _ in 0..2 {
                opened(&|| {
                    run.scenario("first_preview", 1, 1, &nothing, &|_, _| {
                        panel(&|p| p.select_first());
                        seen(Some(of_2k), false);
                    })
                });
            }
            opened(&|| {
                for (name, before, size) in [("preview_2k", 0, of_2k), ("preview_5k", pictures + 1, of_5k)] {
                    // On the one before, which is not measured any more.
                    let near = |p: usize, _| {
                        if p == round * EACH {
                            panel(&|x| x.select_first());
                            if before + p > 0 {
                                panel(&|x| x.step((before + p) as isize));
                            }
                            large(None);
                        }
                    };
                    run.scenario(name, EACH, 1, &near, &|_, _| {
                        panel(&|x| x.step(1));
                        large(Some(size));
                    });
                }
            });
        }
    }
    answer_setting(objc2::sel!(accessibilityDisplayShouldReduceMotion), real);
    run.launch_again();
    let slow = LIMITS.iter().map(|l| run.judge(l)).sum();
    println!("     all done after {:.1} s", begun.elapsed().as_secs_f64());
    slow
}
