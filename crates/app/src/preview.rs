//! The side panel with the selected clip, where it came from and what can be
//! done with it. With several clips it says how many, which ones and in what order.

use crate::app::app;
use crate::images::{self, Scaled};
use crate::panel::{Panel, glass, keys_of, numbers, picture};
use crate::pasteboard::{self, MAX_BYTES};
use crate::strings::{self, tr};
use crate::system;
use crate::views::{self, Flipped, Front, Sizes, Tile, rect};
use copylatch_core::{Clip, Hidden, Kind, Sum, Together, store::Pieces, text};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, msg_send, sel};
use objc2_app_kit::{NSAccessibility, NSAccessibilityFloatingWindowSubrole, NSAccessibilityImageRole};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSBackingStoreType, NSBezelStyle, NSButton, NSButtonType, NSControlSize, NSFont,
    NSImage, NSLineBreakMode, NSPanel, NSScrollView, NSTextAlignment, NSTextField, NSTextView, NSView,
    NSVisualEffectView, NSWindow, NSWindowStyleMask, NSWorkspace,
};
use objc2_foundation::{NSObject, NSPoint, NSPointInRect, NSRect, NSRunLoop, NSRunLoopCommonModes, NSSize, NSString};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

/// For everything but a picture under the mouse.
pub const WIDTH: f64 = 272.0;
const PAD: f64 = 12.0;
const INNER: f64 = WIDTH - 2.0 * PAD;
pub const MAX_CONTENT: f64 = 260.0;
/// Under the mouse a picture grows up to this size, where the screen has room.
const MAX_PICTURE: NSSize = NSSize::new(720.0, 600.0);
/// Room that a preview may need next to the panel.
pub const MAX_ROOM: f64 = MAX_PICTURE.width + 2.0 * (PAD + GAP);
/// From the panel, and from the edges of the screen.
const GAP: f64 = 8.0;
/// How tall a color is.
const SWATCH: f64 = 96.0;
const LINE: f64 = 20.0;
/// Between the buttons, as between the filters of the panel.
const BETWEEN: f64 = 6.0;
const GUTTER: f64 = 24.0;
/// Enough to recognize a text. The full version stays on disk.
const MAX_TEXT: u32 = 20_000;
/// Room for the number of a clip in the list of several.
const NUMBER: f64 = 18.0;
/// Several clips are listed up to this many. The others are only counted.
const LISTED: usize = 8;
/// Seconds that a picture takes to grow, or to go back.
const GROWTH: f64 = 0.25;

pub struct Preview {
    /// Its own number, or that of the one it takes the place of. A picture may still be on its
    /// way when its preview has gone.
    life: u64,
    window: Retained<NSPanel>,
    glass: Retained<NSVisualEffectView>,
    shown: RefCell<Option<Shown>>,
    /// The picture of the one it takes the place of, until it shows something.
    before: RefCell<Option<Picture>>,
    growth: RefCell<Option<Growth>>,
    /// Of the buttons, by title.
    widths: RefCell<HashMap<String, f64>>,
}

/// What the panel has selected.
pub enum Subject {
    One(Clip),
    Several(Several),
}

/// Several clips, in the order they were chosen.
pub struct Several {
    /// Only the first ones: there may be a thousand.
    listed: Vec<Clip>,
    all: Vec<i64>,
    sum: Sum,
}

impl Subject {
    /// Nothing when there is no clip.
    pub fn of(chosen: &[i64]) -> Option<Subject> {
        let clip = |id: &i64| app().store().clip(*id).ok().flatten();
        if let [] | [_] = chosen {
            return chosen.first().and_then(clip).map(Subject::One);
        }
        // "And 1 more" would take the same room as that one.
        let listed = if chosen.len() == LISTED + 1 { chosen.len() } else { LISTED.min(chosen.len()) };
        let listed = chosen[..listed].iter().filter_map(clip).collect();
        Some(Subject::Several(Several { listed, all: chosen.to_vec(), sum: app().sum(chosen) }))
    }

    /// The clip, when it is the only one.
    fn id(&self) -> Option<i64> {
        match self {
            Subject::One(clip) => Some(clip.id),
            Subject::Several(_) => None,
        }
    }

    fn clips(&self) -> Vec<i64> {
        match self {
            Subject::One(clip) => vec![clip.id],
            Subject::Several(several) => several.all.clone(),
        }
    }
}

/// What is on show and the parts of its page.
struct Shown {
    /// As it was then. Nothing with several clips.
    clip: Option<Clip>,
    /// Whether the mouse makes its picture larger, and whether it has.
    grows: bool,
    large: bool,
    page: Retained<Flipped>,
    content: Option<Retained<NSView>>,
    picture: Option<Picture>,
    /// Of the content, once it has arrived.
    size: NSSize,
    /// Side by side.
    columns: Vec<Retained<Flipped>>,
    buttons: Retained<Flipped>,
    /// What they say and do, how far they are from what comes before, and for which clips.
    actions: (Vec<(String, Sel)>, f64),
    clips: Vec<i64>,
    /// Right now, also on its way to another one.
    extent: Cell<Extent>,
}

impl Shown {
    fn id(&self) -> Option<i64> {
        self.clip.as_ref().map(|c| c.id)
    }
}

/// A picture on show. At first it is whatever was at hand, until a thread has made it.
#[derive(Clone)]
pub struct Picture {
    tile: Retained<Tile>,
    image: RefCell<Option<Retained<NSImage>>>,
    wanted: Wanted,
    stage: Cell<Stage>,
    /// Its size, as the history has it until it is read. There it may be missing, or wrong.
    pixels: Cell<Option<(u32, u32)>>,
}

/// The contents of a clip, as a preview shows them.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Source {
    life: u64,
    clip: i64,
    /// One more, and there may be something else under the same name.
    copies: u32,
}

/// A picture, and the pixels of its longer side.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Wanted {
    of: Source,
    side: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    Waiting,
    There,
    /// It cannot be read. Nobody tries again while the clip is on show.
    Refused,
}

/// The picture that is being made.
struct Making {
    wanted: Wanted,
    read: Pieces,
}

thread_local! {
    /// One at a time, also when the panel closes meanwhile.
    static MAKING: RefCell<Option<Making>> = const { RefCell::new(None) };
    static LIVES: Cell<u64> = const { Cell::new(0) };
}

/// Bytes read in a turn of the main loop: about 1 ms.
const PIECE: usize = 4_000_000;

/// What the thread has made, for as long as the main one takes to come for it.
static MADE: Mutex<Option<(Wanted, Option<Scaled>)>> = Mutex::new(None);

/// Reaches the main thread however the other one ends, also if it never starts. Without an
/// answer no other picture would ever be made.
struct Answer(Wanted, Option<Scaled>);

impl Drop for Answer {
    fn drop(&mut self) {
        *MADE.lock().unwrap_or_else(PoisonError::into_inner) = Some((self.0, self.1.take()));
        system::on_main(picture_made);
    }
}

/// The preview, if it is of what is selected. Otherwise that is about to come, after the
/// delay of the panel, and will ask for its own picture.
fn on_show() -> Option<Rc<Preview>> {
    let (selected, preview) = app().with_panel(|p| (p.selected(), p.preview()))?;
    preview.filter(|p| p.clip() == selected)
}

fn answering(mut answer: Answer, make: impl FnOnce() -> Option<Scaled>) {
    answer.1 = make();
}

/// The history belongs to the main thread, which reads a little at a time and does what
/// else there is to do in between.
extern "C" fn read_more(_: *mut c_void) {
    let Some(mut m) = MAKING.take() else { return };
    let Some(preview) = on_show() else { return };
    if preview.wants() != Some(m.wanted) {
        return preview.ask();
    }
    #[cfg(feature = "self-test")]
    if !crate::selftest::next_piece() {
        return go_on(m);
    }
    let Source { clip, copies, .. } = m.wanted.of;
    let read = app().store().read_image(clip, copies, &mut m.read, PIECE);
    match read {
        Ok(Some(true)) => make(m),
        Ok(Some(false)) => go_on(m),
        // Copied again meanwhile. Shown as it is now, it asks by itself.
        Ok(None) if preview.is_old() => {
            app().with_panel(|p| p.update_preview());
        }
        _ => preview.receive(m.wanted, None),
    }
}

fn go_on(m: Making) {
    MAKING.set(Some(m));
    system::on_main(read_more);
}

/// Has a thread make a picture for the screen, with no more pixels than it needs.
fn make(mut m: Making) {
    let (data, wanted) = (std::mem::take(&mut m.read.data), m.wanted);
    let answer = Answer(wanted, None);
    MAKING.set(Some(m));
    // One that cannot start drops the answer.
    let _ = std::thread::Builder::new().spawn(move || {
        #[cfg(feature = "self-test")]
        crate::selftest::hold_picture(wanted.of.clip);
        answering(answer, move || {
            let made = images::scaled_from(data, wanted.side);
            system::trim_memory();
            made
        });
    });
}

extern "C" fn picture_made(_: *mut c_void) {
    MAKING.take();
    let Some((wanted, made)) = MADE.lock().unwrap_or_else(PoisonError::into_inner).take() else { return };
    // Copied again meanwhile, it may be of what the clip was before. The panel can take long to
    // know, as while a name is being written. Another clip on show has nothing to do with it.
    if on_show().is_some_and(|p| p.wants() == Some(wanted) && p.is_old()) {
        app().with_panel(|p| p.update_preview());
    }
    // With the panel closed, or another picture on show, it goes.
    if let Some(preview) = on_show() {
        return preview.receive(wanted, made);
    }
    // While the preview is away, as when the panel is pulled by an edge, its picture waits.
    app().with_panel(|p| {
        p.with_kept(|kept| {
            let selected = p.selected() == Some(wanted.of.clip);
            if selected && kept.wanted == wanted && kept.stage.get() == Stage::Waiting {
                kept.receive(made);
            }
        });
    });
}

#[cfg(feature = "self-test")]
pub fn is_making() -> bool {
    MAKING.with_borrow(Option::is_some)
}

#[cfg(feature = "self-test")]
pub fn nothing_made() -> bool {
    MADE.lock().is_ok_and(|m| m.is_none())
}

/// How large everything is.
#[derive(Clone, Copy, PartialEq)]
struct Extent {
    window: NSRect,
    content: NSSize,
    /// The width of a column of facts.
    column: f64,
}

impl Extent {
    /// This far on the way to another one.
    fn towards(self, to: Extent, way: f64) -> Extent {
        let mix = |a: f64, b: f64| a + (b - a) * way;
        // Edge by edge, so that those which stay do not tremble.
        let point = |a: NSPoint, b: NSPoint| (mix(a.x, b.x).round(), mix(a.y, b.y).round());
        let (left, bottom) = point(self.window.min(), to.window.min());
        let (right, top) = point(self.window.max(), to.window.max());
        Extent {
            window: rect(left, bottom, right - left, top - bottom),
            content: NSSize::new(
                mix(self.content.width, to.content.width),
                mix(self.content.height, to.content.height),
            ),
            column: mix(self.column, to.column),
        }
    }
}

/// A window on its way to another size.
struct Growth {
    from: Extent,
    to: Extent,
    /// Only since the first step: getting a large picture ready takes a moment.
    start: Cell<Option<Instant>>,
    /// Asks for a step at every refresh of the screen.
    link: Retained<NSObject>,
}

impl Drop for Growth {
    fn drop(&mut self) {
        // SAFETY: a method of CADisplayLink, which keeps its target alive until then.
        let _: () = unsafe { msg_send![&*self.link, invalidate] };
    }
}

impl Picture {
    /// Its size, if there is something to show.
    fn room(&self) -> Option<(u32, u32)> {
        let nothing = self.stage.get() == Stage::Refused && self.image.borrow().is_none();
        self.pixels.get().filter(|_| !nothing)
    }

    /// Takes what was made for it, or nothing if it could not be. True when it needs another
    /// room now.
    fn receive(&self, made: Option<Scaled>) -> bool {
        let had = self.room();
        let size = made.as_ref().map(|m| (m.width, m.height));
        let image = made.and_then(|m| self::picture(&m.png));
        if image.is_some() {
            self.pixels.set(size);
        }
        // If the history was wrong about its size, so was how many pixels it needs: it still
        // waits, and is asked for once more with the right one.
        if image.is_none() || had.is_none() || had == size {
            self.stage.set(if image.is_some() { Stage::There } else { Stage::Refused });
            // The one on show may be of what the clip had before.
            let image = image.or_else(|| small(self.wanted.of.clip));
            self.tile.show(Front::Preview(image.clone().unwrap_or_default()));
            self.image.replace(image);
        }
        self.room() != had
    }
}

impl Preview {
    /// `target` does what the buttons say and hears about the mouse. It outlives
    /// this window. If the clip is still as it was, its picture `before` is neither made nor
    /// tried again.
    pub fn new(target: &Panel, before: Option<Picture>) -> Preview {
        let mtm = target.mtm();
        let window = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(mtm),
            rect(0.0, 0.0, WIDTH, 200.0),
            NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
            NSBackingStoreType::Buffered,
            false,
        );
        let glass = glass(mtm, &window, NSSize::new(WIDTH, 200.0));
        window.setTitle(&NSString::from_str(tr().preview));
        // macOS takes it for a dialog of the system, which would ask for attention.
        // SAFETY: the constant is AppKit's own.
        window.setAccessibilitySubrole(Some(unsafe { NSAccessibilityFloatingWindowSubrole }));
        views::track(&glass, target);
        let life = LIVES.get() + 1;
        LIVES.set(life);
        let life = before.as_ref().map_or(life, |p| p.wanted.of.life);
        let (shown, growth, widths) = (RefCell::new(None), RefCell::new(None), RefCell::default());
        Preview { life, window, glass, shown, before: RefCell::new(before), growth, widths }
    }

    pub fn window(&self) -> &NSWindow {
        &self.window
    }

    /// The picture on show, for the preview that takes the place of this one.
    pub fn picture_on_show(&self) -> Option<Picture> {
        let shown = self.shown.borrow();
        shown.as_ref().and_then(|s| s.picture.clone()).or_else(|| self.before.borrow().clone())
    }

    /// Lets the window be seen, a little at a time.
    pub fn appear(&self, seconds: f64) {
        views::animate(seconds, || {
            // SAFETY: the animator answers for the window, which has this method.
            unsafe {
                let animator: Retained<AnyObject> = msg_send![&*self.window, animator];
                let _: () = msg_send![&*animator, setAlphaValue: 1.0];
            }
        });
    }

    pub fn close(&self) {
        self.growth.take();
        self.window.orderOut(None);
        self.window.setContentView(None);
        self.window.close();
    }

    /// Shows what is selected next to the main window, on its left or right, within the
    /// screen. Pictures are small, or as large as they can be. True when the window is not
    /// there yet, and `grow` has to take it.
    pub fn show(&self, what: Subject, target: &Panel, main: &NSWindow, left: bool, large: bool) -> bool {
        let Some(screen) = main.screen().map(|s| s.visibleFrame()) else { return false };
        let mtm = target.mtm();
        let panel = main.frame();
        let (facts, actions, pixels) = match &what {
            Subject::One(clip) => (facts(clip), actions(clip, target), self.pixels(clip)),
            Subject::Several(several) => (Vec::new(), several.actions(), None),
        };
        // The last fact leaves some room of its own, and the list of several clips does not.
        let actions = (actions, if facts.is_empty() { 0.0 } else { 6.0 });
        // Making them is a large part of the work. For another clip they are always made: what
        // is pressed, or what VoiceOver has found, must never act on the one that came after.
        let clips = what.clips();
        let same = |s: &&Shown| s.clips == clips && s.actions == actions;
        let kept = self.shown.borrow().as_ref().filter(same).map(|s| s.buttons.clone());
        let buttons = kept.unwrap_or_else(|| self.buttons(&actions.0, &clips, actions.1, target));
        // Under something this wide.
        let rows = |width: f64| facts.len().div_ceil(columns(width));
        let below = |width: f64| PAD + rows(width) as f64 * LINE + buttons.frame().size.height;
        let room = if left { panel.origin.x - screen.origin.x } else { screen.max().x - panel.max().x };
        let limits = [
            NSSize::new(INNER, MAX_CONTENT),
            NSSize::new(
                (room - 2.0 * (GAP + PAD)).clamp(INNER, MAX_PICTURE.width),
                (screen.size.height - 2.0 * GAP - PAD - below(INNER)).clamp(MAX_CONTENT, MAX_PICTURE.height),
            ),
        ];
        let sizes = pixels.map(|pixels| limits.map(|limit| images::fit(pixels, limit)));
        let grows = sizes.is_some_and(|[small, large]| small != large);
        let large = large && grows;

        let mut picture = None;
        let content = match &what {
            Subject::One(clip) if clip.hidden.is_some() => hidden(mtm, clip, target.reveals(clip.id)),
            Subject::One(clip) if clip.kind == Kind::Image => {
                let limit = limits[usize::from(large)];
                let p = picture.insert(self.picture(mtm, clip, limit, main.backingScaleFactor()));
                p.room().map(|pixels| (Retained::into_super(p.tile.clone()), images::fit(pixels, limit)))
            }
            Subject::One(clip) => content(mtm, clip),
            Subject::Several(several) => Some(several.list(mtm)),
        };
        let (content, size) = content.map_or((None, NSSize::ZERO), |(view, size)| (Some(view), size));
        let around = |content: NSSize| {
            let inner = content.width.max(INNER);
            let (width, columns) = (inner + 2.0 * PAD, columns(inner) as f64);
            let height = if content.height > 0.0 { PAD + content.height } else { 0.0 } + below(inner);
            let x = if left { panel.origin.x - width - GAP } else { panel.max().x + GAP };
            // A very wide panel leaves no room: better over it than outside the screen.
            let x = x.min(screen.max().x - width - GAP).max(screen.origin.x + GAP);
            // Level with the panel, or higher when it would not fit.
            let y = (panel.max().y - height).max(screen.origin.y + GAP);
            Extent { window: rect(x, y, width, height), content, column: (inner + GUTTER) / columns - GUTTER }
        };
        let to = around(size);
        let from = match (self.shown.borrow().as_ref(), sizes) {
            // From where it is, even halfway.
            (Some(s), _) if s.large && large || s.id() == what.id() && s.large != large => s.extent.get(),
            // Or as it would be without the mouse.
            (_, Some([small, _])) if large => around(small),
            _ => to,
        };
        let moves = from != to && !NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();

        self.growth.take();
        let old = self.glass.subviews();
        let page = Flipped::new(mtm, rect(0.0, 0.0, WIDTH, 100.0));
        self.glass.addSubview(&page);
        if let Some(c) = &content {
            page.addSubview(c);
        }
        let columns: Vec<_> = facts.chunks(rows(size.width).max(1)).map(|f| column(mtm, f)).collect();
        columns.iter().for_each(|c| page.addSubview(c));
        // From one page to the other without leaving the window, or they are drawn again.
        page.addSubview(&buttons);
        old.iter().for_each(|o| o.removeFromSuperview());
        let extent = Cell::new(from);
        let clip = if let Subject::One(clip) = what { Some(clip) } else { None };
        let shown =
            Shown { clip, grows, large, page, content, picture, size, columns, buttons, actions, clips, extent };
        self.arrange(&shown, if moves { from } else { to });
        self.shown.replace(Some(shown));
        self.before.take();
        crate::app::present(&self.window, false);
        self.ask();
        if moves {
            // SAFETY: the panel has this method. The window and the run loop belong to
            // this thread.
            let link = unsafe {
                let link = self.window.displayLinkWithTarget_selector(target, sel!(growPreview:));
                link.addToRunLoop_forMode(&NSRunLoop::currentRunLoop(), NSRunLoopCommonModes);
                link
            };
            let link = Retained::into_super(link);
            self.growth.replace(Some(Growth { from, to, start: Cell::new(None), link }));
        }
        moves
    }

    fn source(&self, clip: &Clip) -> Source {
        Source { life: self.life, clip: clip.id, copies: clip.copies }
    }

    /// The size of a picture: the one it was found to have, if it is on show already.
    fn pixels(&self, clip: &Clip) -> Option<(u32, u32)> {
        let picture = self.picture_on_show().filter(|p| p.wanted.of == self.source(clip));
        picture.and_then(|p| p.pixels.get()).or(clip.size)
    }

    /// The picture of a clip, with what there already is to show: the one on show if it is of
    /// the same clip, or the small one of the list. Copied again, a clip hardly ever has
    /// anything else, and the small one would flash in between.
    fn picture(&self, mtm: MainThreadMarker, clip: &Clip, limit: NSSize, scale: f64) -> Picture {
        let (of, pixels) = (self.source(clip), self.pixels(clip));
        // Without knowing its size, as many pixels as it could ever need.
        let most = limit.width.max(limit.height) * scale;
        let side = pixels.map_or(most, |pixels| {
            let size = images::fit(pixels, limit);
            size.width.max(size.height) * scale
        });
        let (side, most) = (side.ceil() as u32, most.ceil() as u32);
        // That of the preview before may have come when there was none, and nobody has seen it.
        let seen = self.shown.borrow().is_some();
        let same = |p: &Picture| p.wanted.of == of || seen && p.wanted.of.clip == clip.id;
        let on_show = self.picture_on_show().filter(same);
        let on_show = on_show.as_ref();
        let before = on_show.filter(|p| p.wanted.of == of);
        // One that was made before its size was known may have a few more.
        let there = |p: &Picture| p.stage.get() == Stage::There && (side..=most).contains(&p.wanted.side);
        let ended = before.filter(|p| there(p) || p.stage.get() == Stage::Refused);
        let (wanted, stage) = ended.map_or((Wanted { of, side }, Stage::Waiting), |p| (p.wanted, p.stage.get()));
        let image = on_show.and_then(|p| p.image.borrow().clone()).or_else(|| small(clip.id));
        // The same one, or VoiceOver would lose its place each time the clip is shown again.
        let tile = on_show.map_or_else(|| Tile::new(mtm, 8.0), |p| p.tile.clone());
        tile.show(Front::Preview(image.clone().unwrap_or_default()));
        tile.setAccessibilityElement(true);
        // SAFETY: the constant is AppKit's own.
        tile.setAccessibilityRole(Some(unsafe { NSAccessibilityImageRole }));
        tile.setAccessibilityLabel(Some(&NSString::from_str(&views::clip_title(clip))));
        Picture { tile, image: RefCell::new(image), wanted, stage: Cell::new(stage), pixels: Cell::new(pixels) }
    }

    /// The picture on show, if it still has to be made.
    fn wants(&self) -> Option<Wanted> {
        let shown = self.shown.borrow();
        let picture = shown.as_ref().and_then(|s| s.picture.as_ref());
        picture.filter(|p| p.stage.get() == Stage::Waiting).map(|p| p.wanted)
    }

    /// Has it made, unless another one is: then this is asked again at the end of that.
    fn ask(&self) {
        if let Some(wanted) = self.wants().filter(|_| MAKING.with_borrow(Option::is_none)) {
            // Not right now: what is on show has just taken its time.
            go_on(Making { wanted, read: Pieces::default() });
        }
    }

    /// Takes a picture that was made, or could not be, if it is the one on show.
    fn receive(&self, wanted: Wanted, made: Option<Scaled>) {
        let shown = self.shown.borrow();
        let picture = shown.as_ref().and_then(|s| s.picture.as_ref()).filter(|p| p.wanted == wanted);
        let Some(p) = picture else {
            drop(shown);
            return self.ask();
        };
        let changes = p.receive(made);
        drop(shown);
        if changes {
            // Only now it is known how much room it takes, or that there is nothing to show.
            app().with_panel(|p| p.update_preview());
        }
    }

    /// What can be done with the clips on show, this far from what comes before.
    fn buttons(&self, actions: &[(String, Sel)], clips: &[i64], top: f64, target: &Panel) -> Retained<Flipped> {
        let mtm = target.mtm();
        let page = Flipped::new(mtm, NSRect::ZERO);
        let (mut x, mut y) = (PAD, top);
        let clips = numbers(clips);
        let mut widths = self.widths.borrow_mut();
        for (title, action) in actions {
            let b = NSButton::initWithFrame(NSButton::alloc(mtm), rect(0.0, 0.0, 40.0, 20.0));
            b.setButtonType(NSButtonType::MomentaryPushIn);
            b.setBezelStyle(NSBezelStyle::Push);
            b.setControlSize(NSControlSize::Small);
            b.setFont(Some(&NSFont::systemFontOfSize(11.0)));
            b.setTitle(&NSString::from_str(title));
            // SAFETY: the actions exist on Panel, which outlives this window.
            unsafe {
                b.setTarget(Some(target));
                b.setAction(Some(*action));
            }
            // Another clip may be selected by the time it is pressed.
            if let Some(cell) = b.cell() {
                // As in every other button: one line.
                cell.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
                // SAFETY: it is only read back, in `Panel::given`.
                unsafe { cell.setRepresentedObject(Some(&clips)) };
            }
            b.setToolTip(Some(&NSString::from_str(keys_of(*action))));
            // Measuring takes as long as making, and there are only a few titles.
            let w = *widths.entry(title.clone()).or_insert_with(|| {
                b.sizeToFit();
                b.frame().size.width
            });
            // In some languages three buttons are too many for one line.
            if x > PAD && x + w > WIDTH - PAD {
                x = PAD;
                y += 20.0 + BETWEEN;
            }
            b.setFrame(rect(x, y, w, 20.0));
            x += w + BETWEEN;
            page.addSubview(&b);
        }
        page.setFrameSize(NSSize::new(WIDTH, y + 20.0 + PAD));
        page
    }

    /// Puts every part in its place.
    fn arrange(&self, shown: &Shown, extent: Extent) {
        let Extent { window, content, column } = extent;
        shown.extent.set(extent);
        self.window.setFrame_display(window, false);
        let (width, height) = (window.size.width, window.size.height);
        shown.page.setFrame(rect(0.0, 0.0, width, height));
        let mut y = PAD;
        if let Some(c) = &shown.content {
            // The one before may have had another shape: this one keeps its own.
            let NSSize { width: w, height: h } = shown.size;
            let fit = (content.width / w).min(content.height / h);
            let (w, h) = (w * fit, h * fit);
            c.setFrame(rect((width - w) / 2.0, y + (content.height - h) / 2.0, w, h));
            y += content.height + PAD;
        }
        // The facts stay under the picture, and the buttons at the bottom.
        let buttons = shown.buttons.frame().size.height;
        shown.buttons.setFrameOrigin(NSPoint::new(0.0, height - buttons));
        for (i, c) in shown.columns.iter().enumerate() {
            let x = PAD + (column + GUTTER) * i as f64;
            // On the way there may be less room for the second one.
            let column = column.min((width - PAD - x).max(INNER));
            // Labels keep two points free on each side.
            c.setFrame(rect(x - 2.0, y, column + 4.0, height - buttons - y));
        }
        self.window.invalidateShadow();
    }

    /// The next step towards the size it should have, or all that are left.
    pub fn grow(&self, at_once: bool) {
        let arrived = {
            let (growth, shown) = (self.growth.borrow(), self.shown.borrow());
            let (Some(g), Some(shown)) = (growth.as_ref(), shown.as_ref()) else { return };
            let start = g.start.get().unwrap_or_else(Instant::now);
            g.start.set(Some(start));
            let time = if at_once { 1.0 } else { (start.elapsed().as_secs_f64() / GROWTH).min(1.0) };
            // Fast at first, and slower and slower.
            self.arrange(shown, g.from.towards(g.to, 1.0 - (1.0 - time).powi(3)));
            time == 1.0
        };
        if arrived {
            self.growth.take();
        }
    }

    /// Writes how long the hidden clip on show still has, which is its last fact. The text
    /// stays where it was scrolled to, and the buttons under the mouse.
    pub fn count_down(&self) {
        let shown = self.shown.borrow();
        // The time a hidden one still has is its last fact.
        let hidden = shown.as_ref().filter(|s| s.clip.as_ref().is_some_and(|c| c.hidden.is_some()));
        let Some((id, column)) = hidden.and_then(|s| s.id().zip(s.columns.last())) else { return };
        let hidden = app().store().clip(id).ok().flatten().and_then(|c| c.hidden);
        let value = column.subviews().lastObject().and_then(|v| v.downcast::<NSTextField>().ok());
        if let Some((hidden, value)) = hidden.zip(value) {
            let left = NSString::from_str(&time_left(&hidden));
            if value.stringValue() != left {
                value.setStringValue(&left);
                value.setToolTip(Some(&left));
            }
        }
    }

    /// Whether the clip on show is no longer as it was, or cannot be read any more.
    pub fn is_old(&self) -> bool {
        let shown = self.shown.borrow();
        let clip = shown.as_ref().and_then(|s| s.clip.as_ref());
        clip.is_some_and(|c| app().store().clip(c.id).ok().flatten().as_ref() != Some(c))
    }

    /// Whether this clip is on show, with a picture that should not have that size.
    pub fn differs(&self, id: i64, large: bool) -> bool {
        self.shown.borrow().as_ref().is_some_and(|s| s.id() == Some(id) && s.grows && s.large != large)
    }

    /// Whether the mouse, at a point of the window, is on the picture. A large one
    /// takes the whole window, or its buttons would run away from the mouse.
    pub fn is_on_picture(&self, at: NSPoint) -> bool {
        self.shown.borrow().as_ref().is_some_and(|s| {
            let on = |c: &Retained<NSView>| NSPointInRect(s.page.convertPoint_fromView(at, None), c.frame());
            s.grows && (s.large || s.content.as_ref().is_some_and(on))
        })
    }

    /// The clip on show, when it is only one.
    pub fn clip(&self) -> Option<i64> {
        self.shown.borrow().as_ref().and_then(|s| s.id())
    }

    /// Whether nothing more will come for what is on show.
    #[cfg(feature = "self-test")]
    pub fn is_ready(&self) -> bool {
        self.shown.borrow().is_some() && self.wants().is_none()
    }

    /// Whether the picture on show has all the pixels that it should, and not those of the
    /// small one.
    #[cfg(feature = "self-test")]
    pub fn is_sharp(&self) -> bool {
        self.shown.borrow().as_ref().and_then(|s| s.picture.as_ref()).is_some_and(|p| {
            let side = |i: &NSImage| i.representations().iter().map(|r| r.pixelsWide().max(r.pixelsHigh())).max();
            let most = p.pixels.get().map_or(0, |(w, h)| w.max(h)).min(p.wanted.side);
            p.stage.get() == Stage::There && p.image.borrow().as_deref().and_then(side) == Some(most as isize)
        })
    }

    /// Whether the picture is large. Nothing while it changes size.
    #[cfg(feature = "self-test")]
    pub fn is_large(&self) -> Option<bool> {
        self.growth.borrow().is_none().then(|| self.shown.borrow().as_ref().is_some_and(|s| s.large))
    }

    /// The step in the middle, whatever the time. False when nothing moves.
    #[cfg(feature = "self-test")]
    pub fn halfway(&self) -> bool {
        let (growth, shown) = (self.growth.borrow(), self.shown.borrow());
        let (Some(g), Some(shown)) = (growth.as_ref(), shown.as_ref()) else { return false };
        self.arrange(shown, g.from.towards(g.to, 0.5));
        true
    }

    /// Where the clip is, from the bottom left of the window.
    #[cfg(feature = "self-test")]
    pub fn content(&self) -> Option<NSRect> {
        let shown = self.shown.borrow();
        let s = shown.as_ref()?;
        Some(s.page.convertRect_toView(s.content.as_ref()?.frame(), None))
    }
}

/// The small picture of the list.
fn small(clip: i64) -> Option<Retained<NSImage>> {
    app().store().thumbnail(clip).ok().flatten().and_then(|png| picture(&png))
}

/// Under a wide picture the facts go in two columns.
fn columns(width: f64) -> usize {
    if width >= 2.0 * INNER + GUTTER { 2 } else { 1 }
}

/// Facts about a clip, one per line. The values follow the right edge.
fn column(mtm: MainThreadMarker, facts: &[(&'static str, String)]) -> Retained<Flipped> {
    let page = Flipped::new(mtm, rect(0.0, 0.0, INNER + 4.0, 0.0));
    page.setClipsToBounds(true);
    for (i, (name, value)) in facts.iter().enumerate() {
        let y = LINE * i as f64;
        let l = views::label(mtm, name, 12.0, &views::small_text());
        // A date can need all the room its name leaves.
        let named = l.intrinsicContentSize().width;
        l.setFrame(rect(0.0, y, named + 4.0, 16.0));
        page.addSubview(&l);
        let r = views::label(mtm, value, 12.0, &views::title_text());
        r.setAlignment(NSTextAlignment::Right);
        r.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
        r.setFrame(rect(named + 2.0, y, INNER + 2.0 - named, 16.0));
        r.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
        r.setToolTip(Some(&NSString::from_str(value)));
        page.addSubview(&r);
    }
    page
}

/// The clip itself, and the room it takes, when it is not a picture.
fn content(mtm: MainThreadMarker, clip: &Clip) -> Option<(Retained<NSView>, NSSize)> {
    if let Some(color) = views::clip_color(clip) {
        return Some(color_view(mtm, color, &clip.title));
    }
    match clip.kind {
        Kind::Image => None,
        Kind::File => {
            let paths = paths(clip.id);
            text_view(mtm, &paths.join("\n"))
        }
        Kind::Text | Kind::Link => {
            let text = app().store().text(clip.id, MAX_TEXT).ok().flatten().unwrap_or_else(|| views::own_title(clip));
            text_view(mtm, text.trim_end())
        }
    }
}

/// The dots of a key, or the key itself while the user wants to see it. VoiceOver would say
/// it aloud, so it does not find it. It is what pasting it as plain text gives: some programs
/// copy only a format.
fn hidden(mtm: MainThreadMarker, clip: &Clip, shown: bool) -> Option<(Retained<NSView>, NSSize)> {
    let text = shown.then(|| pasteboard::plain_text(&app().contents(clip.id).unwrap_or_default()));
    let Some(text) = text.filter(|t| !t.is_empty()) else { return text_view(mtm, &views::own_title(clip)) };
    let (view, size) = text_view(mtm, text::prefix(&text, MAX_TEXT as usize).trim_end())?;
    view.setAccessibilityHidden(true);
    if let Some(text) = view.downcast_ref::<NSScrollView>().and_then(|s| s.documentView()) {
        text.setAccessibilityHidden(true);
        text.setAccessibilityElement(false);
    }
    Some((view, size))
}

/// A color, with its code under it.
fn color_view(mtm: MainThreadMarker, color: [u8; 4], code: &str) -> (Retained<NSView>, NSSize) {
    let page = Flipped::new(mtm, NSRect::ZERO);
    let swatch = Tile::new(mtm, 8.0);
    swatch.setFrame(rect(0.0, 0.0, INNER, SWATCH));
    swatch.show(Front::Color(color));
    page.addSubview(&swatch);
    let code = views::label(mtm, code, 12.0 * Sizes::chosen().scale, &views::title_text());
    let (y, height) = (SWATCH + 8.0, code.intrinsicContentSize().height.ceil());
    // Labels keep two points free on each side.
    code.setFrame(rect(-2.0, y, INNER + 4.0, height));
    page.addSubview(&code);
    // A code hardly ever goes below its line: without this it would seem further from the
    // facts than anything else.
    (Retained::into_super(page), NSSize::new(INNER, y + height - 2.0))
}

/// Of a text, all of it up to `MAX_CONTENT`. Beyond that it scrolls.
pub fn text_view(mtm: MainThreadMarker, s: &str) -> Option<(Retained<NSView>, NSSize)> {
    let font = NSFont::systemFontOfSize(12.0 * Sizes::chosen().scale);
    let scroll = NSTextView::scrollableTextView(mtm);
    let view = scroll.documentView()?.downcast::<NSTextView>().ok()?;
    view.setString(&NSString::from_str(s));
    view.setFont(Some(&font));
    view.setTextColor(Some(&views::title_text()));
    view.setEditable(false);
    view.setSelectable(false);
    view.setDrawsBackground(false);
    view.setTextContainerInset(NSSize::new(0.0, 0.0));
    // In line with the facts.
    // SAFETY: the container belongs to the view.
    if let Some(container) = unsafe { view.textContainer() } {
        container.setLineFragmentPadding(0.0);
    }
    scroll.setDrawsBackground(false);
    scroll.setAutohidesScrollers(true);
    // A bar that is always visible takes room from the text, which then may need one more
    // line, and the bar would stay because of itself.
    scroll.setHasVerticalScroller(false);
    scroll.setFrameSize(NSSize::new(INNER, MAX_CONTENT));
    // Asked to the layout itself: a label breaks some lines elsewhere, and its lines are
    // not as high. It stops after the paragraph that reaches the end of what is on show,
    // which is laid out whole.
    let height = view.textLayoutManager().map_or(MAX_CONTENT, |layout| {
        layout.ensureLayoutForBounds(rect(0.0, 0.0, INNER, MAX_CONTENT));
        layout.usageBoundsForTextContainer().size.height.ceil()
    });
    scroll.setHasVerticalScroller(height > MAX_CONTENT);
    Some((Retained::into_super(scroll), NSSize::new(INNER, height.min(MAX_CONTENT))))
}

fn paths(id: i64) -> Vec<String> {
    let reps = app().store().representations(id).unwrap_or_default();
    let home = std::env::var("HOME").unwrap_or_default();
    let capture = copylatch_core::Capture { reps, ..Default::default() };
    let short = |p: String| match p.strip_prefix(&home) {
        Some(rest) if !home.is_empty() => format!("~{rest}"),
        _ => p,
    };
    capture.files().into_iter().take(100).map(short).collect()
}

fn time_left(hidden: &Hidden) -> String {
    (tr().minutes)(views::minutes_left(hidden))
}

fn facts(c: &Clip) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    if let Some(app) = &c.app_name {
        out.push((tr().app, app.clone()));
    }
    if let Some(site) = c.source_url.as_deref().and_then(text::host) {
        out.push((tr().from, site.to_string()));
    }
    out.push((tr().copied, views::full_date(c.last_at)));
    if let Some(hidden) = &c.hidden {
        // The last one: `count_down` looks for it there.
        out.push((tr().time_left, time_left(hidden)));
        return out;
    }
    if c.copies > 1 {
        out.push((tr().first_time, views::full_date(c.first_at)));
        out.push((tr().copies, c.copies.to_string()));
    }
    if let Some((w, h)) = c.size {
        out.push((tr().dimensions, format!("{w} × {h}")));
    }
    if c.kind != Kind::File {
        out.push((tr().size, strings::bytes(c.bytes)));
    }
    out
}

fn actions(c: &Clip, panel: &Panel) -> Vec<(String, Sel)> {
    if c.hidden.is_some() {
        let show = if panel.reveals(c.id) { tr().hide } else { tr().show };
        return vec![(show.into(), panel.turns_hidden(c.id)), (tr().keep.into(), sel!(keepClip:))];
    }
    let mut out = vec![(if c.pinned { tr().unpin } else { tr().pin }, sel!(pinClip:))];
    if app().can_edit(c) {
        out.push((tr().edit, sel!(editClip:)));
    }
    match c.kind {
        Kind::Image => {
            out.push((tr().save, sel!(saveClip:)));
            if app().store().has_image_text(c.id).unwrap_or(false) {
                out.push((tr().copy_text, sel!(copyImageText:)));
            }
        }
        _ if app().has_format(c) => {
            out.push(if app().pastes() {
                (tr().paste_plain, sel!(pastePlain:))
            } else {
                (tr().copy_plain, sel!(copyPlain:))
            });
        }
        _ => {}
    }
    if c.kind == Kind::Link || c.source_url.is_some() {
        out.push((tr().open_page, sel!(openSource:)));
    }
    out.into_iter().map(|(title, action)| (title.into(), action)).collect()
}

impl Several {
    /// How many they are, the first ones by name, and what there is to know before
    /// using them.
    fn list(&self, mtm: MainThreadMarker) -> (Retained<NSView>, NSSize) {
        let page = Flipped::new(mtm, NSRect::ZERO);
        let (ink, soft) = (views::title_text(), views::small_text());
        // Labels keep two points free on each side.
        let add = |l: &NSTextField, x: f64, y: f64, height: f64| {
            l.setFrame(rect(x - 2.0, y, INNER - x + 4.0, height));
            page.addSubview(l);
        };
        let count = self.sum.count();
        let title = views::label(mtm, &(tr().selected)(count as u64), 13.0, &ink);
        title.setFont(Some(&NSFont::boldSystemFontOfSize(13.0)));
        add(&title, 0.0, 0.0, 17.0);
        let mut y = LINE + 2.0;
        for (i, clip) in self.listed.iter().enumerate() {
            add(&views::label(mtm, &(i + 1).to_string(), 12.0, &soft), 0.0, y, 16.0);
            add(&views::label(mtm, &views::clip_title(clip), 12.0, &ink), NUMBER, y, 16.0);
            y += LINE;
        }
        let more = count.saturating_sub(self.listed.len());
        if more > 0 {
            add(&views::label(mtm, &(tr().and_more)(more as u64), 12.0, &soft), NUMBER, y, 16.0);
            y += LINE;
        }
        if let Some(note) = self.note() {
            let l = NSTextField::wrappingLabelWithString(&NSString::from_str(&note), mtm);
            l.setFont(Some(&NSFont::systemFontOfSize(12.0)));
            l.setSelectable(false);
            let height = l.sizeThatFits(NSSize::new(INNER + 4.0, 1000.0)).height.ceil();
            add(&l, 0.0, y + 6.0, height);
            y += 6.0 + height;
        } else {
            // What a line leaves free under it.
            y -= 4.0;
        }
        page.setFrameSize(NSSize::new(INNER, y));
        (Retained::into_super(page), NSSize::new(INNER, y))
    }

    fn note(&self) -> Option<String> {
        match self.sum.together(MAX_BYTES as u64) {
            Together::Mixed => Some(tr().not_together.into()),
            Together::TooLarge => Some((tr().too_large)(&strings::bytes(MAX_BYTES as u64))),
            Together::Text | Together::Files => None,
        }
    }

    fn actions(&self) -> Vec<(String, Sel)> {
        let mut out = Vec::new();
        if self.note().is_none() {
            let (name, action) =
                if app().pastes() { (tr().paste, sel!(pasteClip:)) } else { (tr().copy, sel!(copyClip:)) };
            out.push((name.into(), action));
        }
        out.push((tr().one_by_one.into(), sel!(pasteOneByOne:)));
        out.push((if self.sum.all_pinned() { tr().unpin } else { tr().pin }.into(), sel!(pinClip:)));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// In the app itself a panic ends the program, and this is for a thread that cannot start.
    #[test]
    fn there_is_an_answer_however_the_thread_ends() {
        let taken = || MADE.lock().unwrap_or_else(PoisonError::into_inner).take();
        let made = || Some(Scaled { png: vec![1], width: 2, height: 3 });
        let wanted = |clip| Wanted { of: Source { life: 1, clip, copies: 1 }, side: 100 };
        answering(Answer(wanted(7), None), made);
        assert!(matches!(taken(), Some((w, Some(m))) if w == wanted(7) && m.png == [1]));
        // The same thing that `spawn` does with what it could not start.
        let never = Answer(wanted(8), None);
        drop(move || answering(never, made));
        assert!(matches!(taken(), Some((w, None)) if w == wanted(8)));
        let answer = Answer(wanted(9), None);
        assert!(std::thread::spawn(move || answering(answer, || panic!("on purpose"))).join().is_err());
        assert!(matches!(taken(), Some((w, None)) if w == wanted(9)));
    }
}
