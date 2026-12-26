//! The history panel: search field, filters and list. Built when it opens and
//! thrown away when it closes, so it costs no memory while hidden.

use crate::app::{app, several_clips};
use crate::icons;
use crate::maccy;
use crate::pasteboard::MAX_BYTES;
use crate::preview::{MAX_ROOM, Picture, Preview, Subject};
use crate::strings::tr;
use crate::system;
use crate::thumbs::{self, Thumbs};
use crate::trouble::Trouble;
use crate::views::{
    self, ClipCell, ClipRow, FilterButton, FoldTitle, Front, HoverTable, IconButton, IconOf, ListScroll, SearchField,
    Sizes, rect,
};
use crate::voice;
use block2::{RcBlock, StackBlock};
use copylatch_core::{Arrangement, Kind, PanelPosition, Query, Row, Settings, Together, uti};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, ProtocolObject, Sel};
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityButtonRole, NSAccessibilityMenuButtonRole, NSAppearanceCustomization,
    NSAutoresizingMaskOptions, NSBackingStoreType, NSBezelStyle, NSButton, NSButtonType, NSColor, NSControlSize,
    NSControlTextEditingDelegate, NSDragOperation, NSDraggingInfo, NSDraggingSession, NSEvent, NSEventMask,
    NSEventModifierFlags, NSEventType, NSFocusRingType, NSFont, NSImage, NSMenu, NSMenuDelegate, NSMenuItem, NSPanel,
    NSPasteboard, NSPasteboardItem, NSPasteboardTypeFileURL, NSPasteboardTypeString, NSPasteboardWriting,
    NSPopUpMenuWindowLevel, NSScreen, NSScrollViewDidLiveScrollNotification, NSSearchField, NSSearchFieldDelegate,
    NSStandardKeyBindingResponding, NSSystemColorsDidChangeNotification, NSTableColumn, NSTableRowView, NSTableView,
    NSTableViewAnimationOptions, NSTableViewDataSource, NSTableViewDelegate, NSTableViewDropOperation,
    NSTableViewStyle, NSTextAlignment, NSTextField, NSTextFieldDelegate, NSTextView, NSUserInterfaceItemIdentification,
    NSView, NSViewBoundsDidChangeNotification, NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState,
    NSVisualEffectView, NSWindowCollectionBehavior, NSWindowDelegate, NSWindowOrderingMode, NSWindowStyleMask,
    NSWorkspace, NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification,
};
use objc2_app_kit::{NSAccessibilityCustomAction, NSAccessibilityRadioButtonRole, NSAccessibilityRadioGroupRole};
use objc2_foundation::{
    NSArray, NSData, NSIndexSet, NSInteger, NSIntersectionRect, NSMutableIndexSet, NSNotification,
    NSNotificationCenter, NSNumber, NSObject, NSObjectNSDelayedPerforming, NSObjectProtocol, NSPoint, NSProcessInfo,
    NSRange, NSRect, NSSize, NSString, NSURL, ns_string,
};
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::Range;
use std::ptr::NonNull;
use std::rc::Rc;
use std::time::Instant;

pub const WIDTH: f64 = 420.0;
pub const MARGIN: f64 = Sizes::MARGIN;
const MAX_LIST: f64 = 480.0;
const MIN_LIST: f64 = 180.0;
const FOOTER: f64 = 32.0;
/// Between a filter and the next.
const GAP: f64 = 6.0;
/// At the right of the text in the footer.
const BUTTONS: f64 = 119.0;
/// Where the footer begins, and how much there is between a notice and its button.
const FOOTER_LEFT: f64 = MARGIN + 10.0;
const NOTICE_GAP: f64 = 6.0;
/// Between what an empty list says and what comes under it.
const EMPTY_GAP: f64 = 6.0;
pub const RADIUS: f64 = 14.0;

const FILTERS: [Option<Kind>; 5] = [None, Some(Kind::Text), Some(Kind::Image), Some(Kind::Link), Some(Kind::File)];

/// A line of the list: a section title or a clip.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Entry {
    Header(Section),
    /// A title alone, and how many clips are under it, out of the list.
    Folded(Section, u32),
    Clip {
        id: i64,
        nth: u32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Section {
    Pinned,
    Today,
    Yesterday,
    Week,
    Older,
}

impl Entry {
    fn clip(&self) -> Option<i64> {
        match self {
            Entry::Clip { id, .. } => Some(*id),
            Entry::Header(_) | Entry::Folded(..) => None,
        }
    }

    /// The same line, wherever it is in the list.
    fn anywhere(self) -> Entry {
        match self {
            Entry::Clip { id, .. } => Entry::Clip { id, nth: 0 },
            Entry::Folded(section, _) => Entry::Folded(section, 0),
            title => title,
        }
    }

    /// Whether keys and mouse stop on this line, or pass over it.
    fn can_be_selected(&self) -> bool {
        match self {
            Entry::Clip { .. } | Entry::Folded(..) => true,
            Entry::Header(_) => false,
        }
    }
}

impl Section {
    fn title(self) -> &'static str {
        match self {
            Section::Pinned => tr().pinned,
            Section::Today => tr().today,
            Section::Yesterday => tr().yesterday,
            Section::Week => tr().last_week,
            Section::Older => tr().older,
        }
    }
}

/// Groups rows, already sorted, under section titles. `fold` leaves the pinned ones out,
/// and then the others are the first ones to have a number.
fn sections(rows: &[Row], now: i64, fold: bool) -> Vec<Entry> {
    let (today, yesterday, week) = (system::day_start(now, 0), system::day_start(now, 1), system::day_start(now, 7));
    let mut out = Vec::with_capacity(rows.len() + 5);
    let mut last = None;
    let hidden = if fold { rows.iter().take_while(|r| r.pinned).count() } else { 0 };
    if hidden > 0 {
        out.push(Entry::Folded(Section::Pinned, hidden as u32));
    }
    for (n, r) in rows[hidden..].iter().enumerate() {
        let s = match r.last_at {
            _ if r.pinned => Section::Pinned,
            t if t >= today => Section::Today,
            t if t >= yesterday => Section::Yesterday,
            t if t >= week => Section::Week,
            _ => Section::Older,
        };
        if last != Some(s) {
            out.push(Entry::Header(s));
            last = Some(s);
        }
        out.push(Entry::Clip { id: r.id, nth: n as u32 + 1 });
    }
    out
}

/// What turns a list into another. The rows are as the table wants them: those that go in
/// the old list, the one that moves among those that stay, and those that come in the new.
#[derive(Debug, PartialEq, Eq)]
struct Steps {
    gone: Vec<usize>,
    moved: Option<(usize, usize)>,
    new: Vec<usize>,
}

/// Nothing when more than one line has another place among the others. When two have
/// changed places either one may have moved: `clip` if it is one of them, or else a clip
/// and not a title.
fn steps(before: &[Entry], after: &[Entry], clip: Option<i64>) -> Option<Steps> {
    // Nearly always only a few rows are not the same. With a hundred thousand clips, looking at
    // all of them for each copy would leave 13 MB behind.
    let same = |(a, b): &(&Entry, &Entry)| a.anywhere() == b.anywhere();
    let above = before.iter().zip(after).take_while(same).count();
    let (before, after) = (&before[above..], &after[above..]);
    let below = before.iter().rev().zip(after.iter().rev()).take_while(same).count();
    let anywhere = |list: &[Entry]| list[..list.len() - below].iter().map(|e| e.anywhere()).collect::<Vec<_>>();
    let (before, after) = (anywhere(before), anywhere(after));
    let missing = |from: &[Entry], list: &[Entry]| {
        let from: HashSet<Entry> = from.iter().copied().collect();
        list.iter().enumerate().filter(|(_, e)| !from.contains(e)).map(|(row, _)| row).collect::<Vec<_>>()
    };
    let (gone, new) = (missing(&after, &before), missing(&before, &after));
    let rows = |rows: Vec<usize>| rows.into_iter().map(|row| row + above).collect::<Vec<_>>();
    let without = |list: &[Entry], rows: &[usize]| {
        let mut rows = rows.iter().peekable();
        let stays = |(row, _): &(usize, &Entry)| rows.next_if(|r| *r == row).is_none();
        list.iter().enumerate().filter(stays).map(|(_, e)| *e).collect::<Vec<_>>()
    };
    let (old, now) = (without(&before, &gone), without(&after, &new));
    let differ = |row: &usize| old[*row] != now[*row];
    let Some((first, last)) = (0..old.len()).find(differ).zip((0..old.len()).rev().find(differ)) else {
        return Some(Steps { gone: rows(gone), moved: None, new: rows(new) });
    };
    let down = (old[first + 1..=last] == now[first..last]).then_some((first, last));
    let up = (old[first..last] == now[first + 1..=last]).then_some((last, first));
    let better = |(from, _): &(usize, usize)| {
        let moved = old[*from].clip();
        (moved.is_some() && moved == clip, moved.is_some())
    };
    let (from, to) = down.into_iter().chain(up).max_by_key(better)?;
    Some(Steps { gone: rows(gone), moved: Some((from + above, to + above)), new: rows(new) })
}

/// Why the list is not the same any more. It decides how the rows get to their places.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// Anything, also what the rows say. They are all made again.
    Any,
    /// What the user did to the selected clips, and wants to see.
    Done,
    /// This clip goes where the new ones are. Nobody may be looking there, so the list
    /// stays where it is.
    Arrived(i64),
}

/// The chosen clips after one more step from the last of them, up or down the list.
/// Back the way it came, the step takes the last one away. Those chosen already are
/// passed over. Nothing at the end of the list.
fn extended(entries: &[Entry], chosen: &[i64], down: bool) -> Option<Vec<i64>> {
    let (last, others) = chosen.split_last()?;
    let row = entries.iter().position(|e| e.clip() == Some(*last))?;
    let goes = |clip: &i64| Some(clip) == others.last() || !others.contains(clip);
    let next = if down {
        entries[row + 1..].iter().filter_map(Entry::clip).find(goes)
    } else {
        entries[..row].iter().rev().filter_map(Entry::clip).find(goes)
    }?;
    Some(if Some(&next) == others.last() { others.to_vec() } else { [chosen, &[next]].concat() })
}

/// The chosen clips with all those from the last of them to the one in a row, in the
/// order they are met on the way. Those chosen already keep their place.
fn stretched(entries: &[Entry], chosen: &[i64], row: usize) -> Option<Vec<i64>> {
    let last = *chosen.last()?;
    let from = entries.iter().position(|e| e.clip() == Some(last))?;
    let already: HashSet<i64> = chosen.iter().copied().collect();
    let way = entries.get(from.min(row)..=from.max(row))?.iter().filter_map(Entry::clip);
    let mut new: Vec<i64> = way.filter(|id| !already.contains(id)).collect();
    if row < from {
        new.reverse();
    }
    Some([chosen, &new].concat())
}

/// The row to bring in sight to see another one: the first clip comes with all the titles
/// above it.
fn with_titles(entries: &[Entry], row: usize) -> usize {
    if entries.iter().take(row).any(|e| e.clip().is_some()) { row } else { 0 }
}

/// The rows of the pinned clips on show, which are always at the top.
fn pinned(entries: &[Entry]) -> Range<usize> {
    if entries.first() != Some(&Entry::Header(Section::Pinned)) {
        return 0..0;
    }
    1..1 + entries[1..].iter().take_while(|e| matches!(e, Entry::Clip { .. })).count()
}

/// Where a pinned clip goes when it is dropped above a row, or on it: the row that will
/// be under it, and the clip whose place it takes. On another clip, it takes its place.
/// Nothing unless it is pinned and so is what is around there.
fn place(entries: &[Entry], id: i64, row: usize, on: bool) -> Option<(usize, i64)> {
    let rows = pinned(entries);
    let from = rows.clone().find(|r| matches!(entries[*r], Entry::Clip { id: i, .. } if i == id))?;
    let gap = match row {
        // The title is part of the first place.
        0 => 1,
        r if on && r > from && r < rows.end => r + 1,
        r => r,
    };
    // The end of the section is a place too.
    let to = if gap > from { gap - 1 } else { gap };
    match entries.get(to).filter(|_| gap <= rows.end)? {
        Entry::Clip { id, .. } => Some((gap, *id)),
        Entry::Header(_) | Entry::Folded(..) => None,
    }
}

/// Where the shortcut starts from when it is pressed again: the last copy, unless it
/// is still on the pasteboard, where ⌘V already finds it. Pinned clips are above it
/// but are not copies to go back to, so they come last.
fn start(entries: &[Entry], current: Option<i64>) -> Option<usize> {
    let recent = entries.iter().position(|e| matches!(e, Entry::Header(s) if *s != Section::Pinned)).unwrap_or(0);
    let around = || (recent..entries.len()).chain(0..recent);
    let other = |i: &usize| matches!(entries[*i], Entry::Clip { id, .. } if Some(id) != current);
    around().find(other).or_else(|| around().find(|i| matches!(entries[*i], Entry::Clip { .. })))
}

/// The shortcut that opened the panel, until all of its modifiers are let go.
#[derive(Clone, Copy)]
struct Held {
    key: u16,
    modifiers: NSEventModifierFlags,
    /// It was pressed again, so letting go uses the selected clip. Any other key or
    /// click takes this back, except for those that move the selection.
    choosing: bool,
    /// They were already up at the last look at the keyboard.
    up: bool,
}

/// Seconds between two looks at the keyboard while the shortcut is held.
const LOOK_AFTER: f64 = 0.05;
/// Seconds that the selection rests on a clip before its preview comes.
const REST: f64 = 0.12;
/// Seconds without moving after which the mouse, on its way to the preview, is not going
/// there any more.
const STOPPED_AFTER: f64 = 0.15;
/// The way to the preview is this many points wider, above and below.
const WIDER: f64 = 24.0;
/// The direction of the mouse is read over at least this many points: from one to the
/// next it can only go straight or halfway.
const STRIDE: f64 = 10.0;
/// Seconds without a turn of the wheel after which the next one is another. After a
/// flick, a trackpad goes on by itself.
const SAME_TURN: f64 = 0.15;
/// Seconds that it takes to see which clip has come under a mouse that stands still.
const SEEN_AFTER: f64 = 0.25;
/// Seconds without a ⌫ before the next one can delete a clip, once the search is empty.
const EMPTIED_PAUSE: f64 = 0.7;
/// Seconds that a picture stays large without the mouse, which may only be on its
/// way from the list to the preview.
const LINGER: f64 = 0.25;
/// More seconds than the preview needs to grow.
const GROWN_AFTER: f64 = 0.5;
/// Seconds without changes after which the panel has been moved or resized.
const SETTLE_AFTER: f64 = 0.15;
/// A click may slip by this many points without moving or resizing the panel for good.
const SLIP: f64 = 5.0;

/// Whoever is changing the selection.
#[derive(Clone, Copy, PartialEq, Eq)]
enum By {
    /// Or a new copy, or whatever is not a key.
    Mouse,
    Key,
    /// A key that repeats, because it is still down.
    HeldKey,
}

/// Where the mouse has been in the list.
#[derive(Clone, Copy)]
struct Trail {
    /// A moment ago, and a little later: at least `STRIDE` apart, while it moves.
    from: NSPoint,
    later: NSPoint,
    /// The last time it moved.
    last: NSPoint,
    time: f64,
}

/// Seconds since the Mac is on, without those it slept: the clock of the events.
fn uptime() -> f64 {
    NSProcessInfo::processInfo().systemUptime()
}

/// What the wheel, or two fingers on a trackpad, did to the list.
#[derive(Clone, Copy, Default)]
struct Wheel {
    /// How far down the list is, and how much the last change was.
    top: f64,
    step: f64,
    /// Points it went by since the mouse stopped counting.
    turned: f64,
    last: Option<Instant>,
    /// It was turning when the mouse stopped counting, and is still the same turn.
    ignored: bool,
}

fn distance(a: NSPoint, b: NSPoint) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

/// Whether the mouse, that went from a point to another, may be on its way to a window
/// beside it: it goes neither over nor under the window, which is a little taller here.
/// The far corners count too: from below, a straight line to a button comes in from the
/// bottom, and passes under the near one.
fn heads_for(window: NSRect, from: NSPoint, to: NSPoint) -> bool {
    let (left, right) = (window.min().x, window.max().x);
    let (near, far) = if from.x < left { (left, right) } else { (right, left) };
    let gone = (to.x - from.x) * (near - from.x).signum();
    if (left..=right).contains(&from.x) || gone <= 0.0 || gone > (near - from.x).abs() {
        return false;
    }
    let slope = |x: f64, y: f64| (y - from.y) / (x - from.x).abs();
    let (bottom, top) = (window.min().y - WIDER, window.max().y + WIDER);
    let rise = (to.y - from.y) / gone;
    slope(near, bottom).min(slope(far, bottom)) <= rise && rise <= slope(near, top).max(slope(far, top))
}

/// Brings a window inside an area. It gets smaller only if there is no other way.
pub fn fit(window: NSRect, area: NSRect) -> NSRect {
    let (width, height) = (window.size.width.min(area.size.width), window.size.height.min(area.size.height));
    let x = window.origin.x.min(area.max().x - width).max(area.origin.x);
    let top = window.max().y.min(area.max().y).max(area.origin.y + height);
    rect(x, top - height, width, height)
}

/// Where the user may leave the panel: anywhere but over the menu bar.
fn below_menu_bar(screen: &NSScreen) -> NSRect {
    let all = screen.frame();
    rect(all.origin.x, all.origin.y, all.size.width, screen.visibleFrame().max().y - all.origin.y)
}

/// The top left corner of the menu of a button: below it, or above when there is
/// no room. Left to itself, macOS would push the menu up under the pointer, with
/// Quit right there for whoever lets the button go. Nor can it push the menu back from
/// the right: with another screen there, macOS 27 may draw it a whole screen away, and an
/// open menu that nobody sees waits for a click.
fn menu_corner(button: NSRect, menu: NSSize, area: NSRect) -> NSPoint {
    const GAP: f64 = 4.0;
    /// About twice the inset seen on macOS 27.3.1.
    const EDGE: f64 = 12.0;
    let below = button.origin.y - GAP;
    let fits = below - menu.height >= area.origin.y;
    let left = button.origin.x.min((area.max().x - EDGE - menu.width).max(area.origin.x));
    NSPoint::new(left, if fits { below } else { button.max().y + GAP + menu.height })
}

/// The app a clip is from, or the type of its first file.
fn icon_of(clip: &copylatch_core::Clip) -> IconOf {
    match clip.kind {
        Kind::File => {
            let file = app().store().first_file(clip.id).ok().flatten().unwrap_or_default();
            IconOf::File(file_type(&file).into())
        }
        _ => IconOf::App(clip.app_id.clone().unwrap_or_default()),
    }
}

/// What kind of file an address leads to, without looking at the file. Folders end
/// with a slash.
fn file_type(url: &str) -> &str {
    let name = url.trim_end_matches('/').rsplit('/').next().unwrap_or_default();
    match name.rsplit_once('.') {
        Some((before, extension)) if !before.is_empty() => extension,
        _ if url.ends_with('/') => "public.folder",
        _ => "public.data",
    }
}

const WHOLE: f64 = 1_000_000.0;

/// The top left corner of a window as `Arrangement` keeps it. That corner,
/// because a longer or shorter list moves the bottom.
fn spot(window: NSRect, screen: NSRect) -> (u32, u32) {
    let part = |length: f64, whole: f64| (length / whole * WHOLE).round().clamp(0.0, WHOLE) as u32;
    let from_top = screen.max().y - window.max().y;
    (part(window.origin.x - screen.origin.x, screen.size.width), part(from_top, screen.size.height))
}

fn corner(spot: (u32, u32), screen: NSRect) -> NSPoint {
    let length = |part: u32, whole: f64| f64::from(part) / WHOLE * whole;
    let (x, from_top) = (length(spot.0, screen.size.width), length(spot.1, screen.size.height));
    NSPoint::new((screen.origin.x + x).round(), (screen.max().y - from_top).round())
}

/// What is left to remember when the user takes the window from a frame to another.
fn rearrange(mine: Arrangement, before: NSRect, now: NSRect, screen: NSRect) -> Arrangement {
    // Something already changed on purpose follows the hand exactly.
    let counts = |by: f64, mine: bool| by.abs() > if mine { 0.0 } else { SLIP };
    // Pulling an edge leaves the opposite one where it was: the panel has not moved.
    let shift = |low: f64, high: f64| counts(low.abs().min(high.abs()), mine.spot.is_some());
    let moved = shift(now.min().x - before.min().x, now.max().x - before.max().x)
        || shift(now.min().y - before.min().y, now.max().y - before.max().y);
    let side = |mine: Option<u32>, before: f64, now: f64| {
        if counts(now - before, mine.is_some()) { Some(now.round() as u32) } else { mine }
    };
    Arrangement {
        spot: (moved || mine.spot.is_some()).then(|| spot(now, screen)),
        width: side(mine.width, before.size.width, now.size.width),
        height: side(mine.height, before.size.height, now.size.height),
    }
}

define_class!(
    // SAFETY: NSPanel may be subclassed and KeyPanel has no Drop.
    #[unsafe(super(NSPanel))]
    #[thread_kind = MainThreadOnly]
    #[name = "CopylatchPanel"]
    struct KeyPanel;

    unsafe impl NSObjectProtocol for KeyPanel {}

    impl KeyPanel {
        /// Borderless windows refuse the keyboard unless told otherwise.
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> bool {
            #[cfg(feature = "self-test")]
            let can = !crate::selftest::is_hidden();
            #[cfg(not(feature = "self-test"))]
            let can = true;
            can
        }

        #[unsafe(method(sendEvent:))]
        fn send_event(&self, event: &NSEvent) {
            let done = app().with_panel(|p| match event.r#type() {
                NSEventType::KeyDown => p.key_down(event),
                NSEventType::FlagsChanged => p.modifiers(event.modifierFlags()),
                NSEventType::LeftMouseDown | NSEventType::RightMouseDown => {
                    p.click_elsewhere(event);
                    p.arrive(event);
                    p.stop_choosing()
                }
                _ => false,
            });
            if done == Some(true) {
                return;
            }
            // SAFETY: same signature as the overridden method.
            unsafe { msg_send![super(self), sendEvent: event] }
        }

        /// While one of our windows is active there is an Edit menu, which comes before
        /// `sendEvent:`. Its ⌘Z only knows about the text of the search.
        #[unsafe(method(performKeyEquivalent:))]
        fn key_equivalent(&self, event: &NSEvent) -> bool {
            let command = event.modifierFlags().contains(NSEventModifierFlags::Command);
            let ours = command && letter(event) == "z" && app().with_panel(|p| p.key_down(event)) == Some(true);
            // SAFETY: same signature as the overridden method.
            ours || unsafe { msg_send![super(self), performKeyEquivalent: event] }
        }

        /// Since macOS 15 the keys for the menu of what is selected can be chosen, and
        /// may never get to `sendEvent:`. Without this the search field shows its own.
        #[unsafe(method(contextMenuKeyDown:))]
        fn menu_key(&self, _: &NSEvent) { app().with_panel(Panel::show_clip_menu); }
    }
);

/// What decides the usual place of the panel, as it was on opening.
struct Opening {
    mouse: NSPoint,
    /// Frame of the menu bar icon, when there is one.
    icon: Option<NSRect>,
    from_icon: bool,
}

/// A clip while its name is being written, in a field over its title.
struct Naming {
    clip: i64,
    field: Retained<NSTextField>,
    /// The field and what is around it.
    frame: Retained<NSView>,
}

/// What a pinned clip with nothing to give to other apps is dragged as, only to put it
/// in another place. No other app knows this type.
pub const PLACE_ONLY: &str = "io.github.antka5.clipstack.place";

/// Seconds that the footer says what could not be done.
fn passing() -> f64 {
    #[cfg(feature = "self-test")]
    return crate::selftest::passing();
    #[cfg(not(feature = "self-test"))]
    4.0
}

/// Something that has just happened, said in the footer in place of the keys.
struct Notice {
    text: String,
    /// The title of its button and what that does.
    button: (&'static str, Sel),
}

/// Something that can be dragged into another app.
type Writer = Retained<ProtocolObject<dyn NSPasteboardWriting>>;

pub struct Ivars {
    sizes: Sizes,
    window: Retained<KeyPanel>,
    table: Retained<HoverTable>,
    search: Retained<SearchField>,
    /// What there is in the middle of an empty list, one thing under the other.
    column: Retained<NSView>,
    empty: Retained<NSTextField>,
    /// The history could be read the last time.
    readable: Cell<bool>,
    /// How to come back here.
    then: Retained<NSTextField>,
    /// For those who have Maccy.
    import: OnceCell<Retained<FilterButton>>,
    hint: Retained<NSTextField>,
    about: Cell<About>,
    /// The last clip that was selected alone, until the list changes. Its traits are in the
    /// history, which is asked once.
    traits: Cell<Option<(i64, Traits)>>,
    /// There until the user does something else. No timer: some need longer to read it.
    notice: RefCell<Option<Notice>>,
    /// Something that could not be done, over the notice for a few seconds.
    brief: RefCell<Option<String>>,
    notice_button: OnceCell<Retained<NSButton>>,
    pause: OnceCell<Retained<IconButton>>,
    /// Only there when it has something to undo.
    reset: OnceCell<Retained<IconButton>>,
    chips: RefCell<Vec<Retained<FilterButton>>>,
    entries: RefCell<Vec<Entry>>,
    /// The words that found them, folded.
    words: RefCell<Vec<String>>,
    filter: Cell<usize>,
    /// The pinned clips can be folded now: a search and a filter show all they find.
    can_fold: Cell<bool>,
    icons: RefCell<HashMap<String, Option<Retained<NSImage>>>>,
    /// The small pictures of the first rows, which each takes once.
    thumbs: RefCell<Thumbs>,
    naming: RefCell<Option<Naming>>,
    preview: RefCell<Option<Rc<Preview>>>,
    preview_left: Cell<bool>,
    /// The hidden clip whose text the preview shows, until another one is selected.
    revealed: Cell<Option<i64>>,
    /// The selected clip, if it has no preview only because it could not be read.
    unread: Cell<Option<i64>>,
    /// The picture of a preview that has closed, for the one that is about to take its place.
    kept: RefCell<Option<Picture>>,
    /// The clip under the mouse, in the list or in the preview. Its picture is large.
    pointed: Cell<Option<i64>>,
    /// Where the mouse was when it stopped counting, for example at the last key. None
    /// once it has moved away from there.
    resting: Cell<Option<NSPoint>>,
    /// The direction it is going.
    trail: Cell<Option<Trail>>,
    /// It is over another clip than the selected one, maybe only on its way to the preview.
    passing: Cell<bool>,
    wheel: Cell<Wheel>,
    /// The last clip that came under a mouse that stood still, and when.
    landed: Cell<Option<(i64, f64)>>,
    /// Until when the rows are on their way to their places.
    moving: Cell<f64>,
    by: Cell<By>,
    /// When the key being handled went down.
    pressed: Cell<Option<f64>>,
    /// Where the self-tests say that the mouse is.
    #[cfg(feature = "self-test")]
    mouse: Cell<NSPoint>,
    held: Cell<Option<Held>>,
    /// The clips chosen to be used together, in that order. Empty as long as the only
    /// selected one follows the mouse and the arrows.
    chosen: RefCell<Vec<i64>>,
    /// The user is still writing a search: the selected clip, if any, is there because the
    /// search found it, and not because they went to it.
    found: Cell<bool>,
    /// The list is for a search with some text.
    searching: Cell<bool>,
    /// When the search was emptied, or ⌫ was last pressed on after that. None once it has
    /// been about clips.
    emptied: Cell<Option<f64>>,
    /// What was in the search at the last thing that can be undone, or undone.
    typed: RefCell<String>,
    /// What is being dragged and no row has given yet, until the drag begins.
    also_dragged: RefCell<VecDeque<Writer>>,
    /// The clip being dragged. By name and not by row: a new copy may move the rows.
    in_hand: Cell<Option<i64>>,
    /// The clip whose place it would take now, or itself. Nothing where it cannot land.
    landing_on: Cell<Option<i64>>,
    /// The rows go to their places at once: the hand is already there, or a key repeats
    /// faster than they would get there.
    at_once: Cell<bool>,
    opening: Opening,
    /// Without the changes of the user.
    usual_size: Cell<NSSize>,
    /// The last frame we know about. A different one comes from the user.
    known: Cell<NSRect>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and Panel has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "CopylatchPanelController"]
    #[ivars = Ivars]
    pub struct Panel;

    unsafe impl NSObjectProtocol for Panel {}

    unsafe impl NSTableViewDataSource for Panel {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn number_of_rows(&self, _: &NSTableView) -> NSInteger { self.ivars().entries.borrow().len() as NSInteger }

        #[unsafe(method_id(tableView:pasteboardWriterForRow:))]
        fn drag_item(&self, _: &NSTableView, row: NSInteger) -> Option<Writer> { self.drag_first(row) }

        /// A row can only give one thing. The other files join it here.
        #[unsafe(method(tableView:draggingSession:willBeginAtPoint:forRowIndexes:))]
        fn drag_begins(&self, _: &NSTableView, session: &NSDraggingSession, _: NSPoint, rows: &NSIndexSet) {
            self.drag_others(&session.draggingPasteboard());
            self.take(rows.firstIndex() as NSInteger);
            // The clip leaves with the mouse, maybe for a place behind a large preview.
            self.ignore_mouse();
            self.resize_preview();
        }

        #[unsafe(method(tableView:draggingSession:endedAtPoint:operation:))]
        fn drag_ended(&self, _: &NSTableView, _: &NSDraggingSession, _: NSPoint, _: NSDragOperation) {
            self.ivars().in_hand.set(None);
            self.ivars().landing_on.set(None);
        }

        /// Only called when the row changes, or whether the mouse is on it or between it
        /// and the next.
        #[unsafe(method(tableView:validateDrop:proposedRow:proposedDropOperation:))]
        fn drag_moves(
            &self,
            table: &NSTableView,
            _: &ProtocolObject<dyn NSDraggingInfo>,
            row: NSInteger,
            how: NSTableViewDropOperation,
        ) -> NSDragOperation {
            let landing = self.landing(row, how);
            self.feel(landing.map(|(id, _, to)| (id, to)));
            match landing {
                Some((_, gap, _)) => {
                    // The line that macOS draws is always between two clips.
                    table.setDropRow_dropOperation(gap as NSInteger, NSTableViewDropOperation::Above);
                    NSDragOperation::Move
                }
                None => NSDragOperation::None,
            }
        }

        #[unsafe(method(tableView:acceptDrop:row:dropOperation:))]
        fn dropped(
            &self,
            _: &NSTableView,
            _: &ProtocolObject<dyn NSDraggingInfo>,
            row: NSInteger,
            how: NSTableViewDropOperation,
        ) -> bool {
            let landing = self.landing(row, how);
            if let Some((id, _, to)) = landing {
                self.at_once(true, |p| _ = p.move_pinned(id, to));
            }
            landing.is_some()
        }
    }

    unsafe impl NSControlTextEditingDelegate for Panel {
        #[unsafe(method(controlTextDidChange:))]
        fn text_changed(&self, news: &NSNotification) {
            if is_about_search(news) {
                self.search();
            }
        }

        /// The keyboard went from a name to the search. AppKit is still at work on the
        /// field, which can only go later.
        #[unsafe(method(controlTextDidEndEditing:))]
        fn text_left(&self, news: &NSNotification) {
            if !is_about_search(news) {
                self.soon(sel!(stopNaming:), 0.0);
            }
        }
    }
    unsafe impl NSTextFieldDelegate for Panel {}
    unsafe impl NSSearchFieldDelegate for Panel {}

    unsafe impl NSTableViewDelegate for Panel {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn view_for_row(&self, _: &NSTableView, _: Option<&NSTableColumn>, row: NSInteger) -> Option<Retained<NSView>> {
            self.cell(row)
        }

        #[unsafe(method_id(tableView:rowViewForRow:))]
        fn row_view(&self, _: &NSTableView, _: NSInteger) -> Option<Retained<NSTableRowView>> {
            Some(Retained::into_super(ClipRow::new(self.mtm())))
        }

        #[unsafe(method(tableView:heightOfRow:))]
        fn height(&self, _: &NSTableView, row: NSInteger) -> f64 {
            self.entry(row).map_or(self.ivars().sizes.row, |e| self.height_of(e, row == 0))
        }

        #[unsafe(method(tableView:shouldSelectRow:))]
        fn should_select(&self, _: &NSTableView, row: NSInteger) -> bool {
            // A press does not undo a choice: it may be the beginning of a drag.
            self.can_select(row) && self.ivars().chosen.borrow().is_empty()
        }

        #[unsafe(method(tableViewSelectionDidChange:))]
        fn selection_changed(&self, _: &NSNotification) {
            self.hide_again();
            // With clips chosen one by one `set_chosen` does it, also when the rows stay the same.
            if self.ivars().chosen.borrow().is_empty() {
                self.show_keys();
            }
            self.schedule_preview(self.rest());
        }
    }

    unsafe impl NSWindowDelegate for Panel {
        #[unsafe(method(windowDidResignKey:))]
        fn resigned_key(&self, _: &NSNotification) {
            // Tests run unattended, where any other window may take the keyboard.
            if app().live() {
                app().close_panel();
            }
        }

        #[unsafe(method(windowDidMove:))]
        fn moved(&self, _: &NSNotification) { self.soon(sel!(settle:), SETTLE_AFTER) }

        #[unsafe(method(windowDidResize:))]
        fn resized(&self, _: &NSNotification) {
            self.ivars().window.invalidateShadow();
            // It steps aside, instead of running after the edge.
            self.keep_picture();
            self.close_preview();
            self.ivars().unread.set(None);
            self.lay_notice();
            self.soon(sel!(settle:), SETTLE_AFTER);
        }
    }

    unsafe impl NSMenuDelegate for Panel {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, menu: &NSMenu) { self.fill_menu(menu, self.ivars().table.clickedRow()) }

        /// An open menu keeps the mouse for itself, so nobody tells that it has left.
        #[unsafe(method(menuDidClose:))]
        fn menu_closed(&self, _: &NSMenu) { self.ignore_mouse() }
    }

    impl Panel {
        #[unsafe(method(rowClicked:))]
        fn row_clicked(&self, _: Option<&AnyObject>) {
            if let Some(Entry::Clip { id, .. }) = self.entry(self.ivars().table.clickedRow()) {
                // On one of the chosen ones, a click is for all of them.
                if self.order(id).is_some() {
                    return self.choose(None, |ids| app().use_clips(ids, false, true));
                }
                let plain = self.not_held(NSEvent::modifierFlags_class()).contains(NSEventModifierFlags::Shift);
                self.use_one(id, plain);
            }
        }

        #[unsafe(method(chipClicked:))]
        fn chip_clicked(&self, sender: &NSButton) { self.set_filter(sender.tag() as usize) }

        #[unsafe(method(chooseDate:))]
        fn choose_date(&self, item: &NSMenuItem) { self.search_date(item.tag() as usize) }

        #[unsafe(method(updatePreview:))]
        fn update_preview_action(&self, _: Option<&AnyObject>) { self.update_preview() }

        #[unsafe(method(mouseStopped:))]
        fn mouse_stopped(&self, _: Option<&AnyObject>) { self.land() }

        /// The list moved, whoever moved it.
        #[unsafe(method(listMoved:))]
        fn list_moved(&self, _: &NSNotification) {
            let (wheel, top) = (&self.ivars().wheel, self.ivars().table.visibleRect().origin.y);
            wheel.set(Wheel { top, step: top - wheel.get().top, ..wheel.get() });
        }

        /// The user moved it, with a wheel, a trackpad or the scroll bar.
        #[unsafe(method(listScrolled:))]
        fn list_scrolled(&self, _: &NSNotification) { self.turned() }

        #[unsafe(method(colorsChanged:))]
        fn colors_changed(&self, _: Option<&AnyObject>) { self.recolor() }

        #[unsafe(method(turnTitle:))]
        fn turn_title_action(&self, _: Option<&AnyObject>) {
            // A search may have come in the meantime.
            if self.can_fold(0) {
                if app().folds_pinned() { self.unfold() } else { self.fold() }
            }
        }

        #[unsafe(method(sayResults:))]
        fn say_results_action(&self, _: Option<&AnyObject>) { voice::say(|| self.all_results()) }

        /// A first copy may have come in the meantime.
        #[unsafe(method(sayEmpty:))]
        fn say_empty(&self, _: Option<&AnyObject>) {
            if self.first().is_none() {
                voice::say(|| self.all_results());
            }
        }

        #[unsafe(method(resizePreview:))]
        fn resize_preview_action(&self, _: Option<&AnyObject>) { self.resize_preview() }

        /// Called by the screen at every refresh, and once by a timer: a screen that
        /// sleeps calls nobody.
        #[unsafe(method(growPreview:))]
        fn grow_preview(&self, screen: Option<&AnyObject>) {
            let preview = self.ivars().preview.borrow().clone();
            if let Some(p) = preview {
                p.grow(screen.is_none());
            }
        }

        #[unsafe(method(lookAtKeyboard:))]
        fn look_at_keyboard(&self, _: Option<&AnyObject>) { self.look(system::modifiers_down()) }

        // The mouse over the preview.
        #[unsafe(method(mouseEntered:))]
        fn entered_preview(&self, event: &NSEvent) { self.hover_preview(Some(event)) }

        #[unsafe(method(mouseMoved:))]
        fn moved_on_preview(&self, event: &NSEvent) { self.hover_preview(Some(event)) }

        #[unsafe(method(mouseExited:))]
        fn left_preview(&self, _: &NSEvent) { self.hover_preview(None) }

        #[unsafe(method(settle:))]
        fn settle_action(&self, _: Option<&AnyObject>) {
            let dragging = app().live() && NSEvent::pressedMouseButtons() & 1 == 1;
            if dragging { self.soon(sel!(settle:), SETTLE_AFTER) } else { self.settle() }
        }

        #[unsafe(method(resetPanel:))]
        fn reset_panel(&self, _: Option<&AnyObject>) { app().reset_panel() }

        #[unsafe(method(togglePause:))]
        fn toggle_pause(&self, button: &IconButton) {
            if app().paused() { app().pause_until(0) } else { self.show_menu(button, &self.pause_menu()) }
        }

        #[unsafe(method(openMenu:))]
        fn open_menu(&self, gear: &IconButton) { self.show_menu(gear, &app().gear_menu()) }

        #[unsafe(method(openDays:))]
        fn open_days(&self, calendar: &IconButton) { self.show_menu(calendar, &self.date_menu()) }

        #[unsafe(method(pasteClip:))]
        fn paste_clip(&self, by: Option<&AnyObject>) { self.choose(by, |ids| app().use_clips(ids, false, true)) }

        #[unsafe(method(pastePlain:))]
        fn paste_plain(&self, by: Option<&AnyObject>) { self.choose(by, |ids| app().use_clips(ids, true, true)) }

        #[unsafe(method(pasteOneByOne:))]
        fn paste_one_by_one(&self, by: Option<&AnyObject>) { self.choose(by, |ids| app().use_in_turn(ids, false, true)) }

        #[unsafe(method(copyClip:))]
        fn copy_clip(&self, by: Option<&AnyObject>) { self.choose(by, |ids| app().use_clips(ids, false, false)) }

        #[unsafe(method(copyPlain:))]
        fn copy_plain(&self, by: Option<&AnyObject>) { self.choose(by, |ids| app().use_clips(ids, true, false)) }

        #[unsafe(method(copyImageText:))]
        fn copy_image_text(&self, by: Option<&AnyObject>) {
            self.act(by, |id| {
                self.try_with(&[id], |_| app().copy_image_text(id));
            });
        }

        #[unsafe(method(pinClip:))]
        fn pin_clip(&self, by: Option<&AnyObject>) { self.pin(by) }

        /// Shows a hidden clip in the preview.
        #[unsafe(method(showHidden:))]
        fn show_hidden(&self, by: Option<&AnyObject>) { self.turn_hidden(by, true) }

        #[unsafe(method(hideHidden:))]
        fn hide_hidden(&self, by: Option<&AnyObject>) { self.turn_hidden(by, false) }

        #[unsafe(method(keepClip:))]
        fn keep_clip(&self, by: Option<&AnyObject>) { self.act(by, |id| app().keep_hidden(id)) }

        #[unsafe(method(editClip:))]
        fn edit_clip(&self, by: Option<&AnyObject>) { self.act(by, |id| app().edit(id)) }

        #[unsafe(method(renameClip:))]
        fn rename_clip(&self, by: Option<&AnyObject>) { self.act(by, |id| self.start_naming(id)) }

        #[unsafe(method(stopNaming:))]
        fn stop_naming_action(&self, _: Option<&AnyObject>) { _ = self.finish_naming() }

        #[unsafe(method(deleteClip:))]
        fn delete_clip(&self, by: Option<&AnyObject>) { self.delete(by) }

        #[unsafe(method(saveClip:))]
        fn save_clip(&self, by: Option<&AnyObject>) { self.act(by, |id| app().save_image(id)) }

        #[unsafe(method(openSource:))]
        fn open_source(&self, by: Option<&AnyObject>) { self.act(by, |id| app().open_source(id)) }

        #[unsafe(method(shareClip:))]
        fn share_clip(&self, by: Option<&AnyObject>) { self.act(by, |id| app().share(id)) }

        #[unsafe(method(ignoreApp:))]
        fn ignore_app(&self, by: Option<&AnyObject>) {
            self.act(by, |id| {
                let clip = app().store().clip(id).ok().flatten();
                if let Some((bundle, name)) = clip.and_then(|c| c.app_id.zip(c.app_name)) {
                    self.settle_text();
                    app().never_save_from(&bundle, &name);
                }
            });
        }

        #[unsafe(method(endPassing:))]
        fn end_passing_action(&self, _: Option<&AnyObject>) { self.end_passing() }

        #[unsafe(method(importFromMaccy:))]
        fn import_from_maccy(&self, _: Option<&AnyObject>) { app().imports().start(true) }

        #[unsafe(method(undoLast:))]
        fn undo_last(&self, _: Option<&AnyObject>) { self.take_back() }
    }
);

/// For those who cannot see that a menu will open.
fn says_it_has_a_menu(button: &IconButton, menu: bool) {
    // SAFETY: the constants are AppKit's own.
    let role = unsafe { if menu { NSAccessibilityMenuButtonRole } else { NSAccessibilityButtonRole } };
    button.setAccessibilityRole(Some(role));
}

/// Whether a change in a text field is one of the search, and not of a name.
fn is_about_search(news: &NSNotification) -> bool {
    news.object().is_some_and(|o| o.downcast::<NSSearchField>().is_ok())
}

/// What there is to know of a clip to say what its keys do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Traits {
    pinned: bool,
    /// Pasted as plain text it would be different.
    formatted: bool,
    /// A pin would write it on the disk: the preview offers that in words.
    hidden: bool,
}

/// What the keys are about now, and so which ones are worth knowing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum About {
    /// There are no clips, and nothing to teach.
    Nothing,
    /// The same, and the middle of the list says that copies are not saved.
    Paused,
    /// There are none, but Maccy has some.
    Import,
    /// None is selected yet.
    List,
    /// The title that hides the pinned clips.
    Title,
    /// One.
    Clip(Traits),
    /// Several that go together.
    Together,
    /// Several that do not, and whether all of them are pinned.
    Apart(bool),
    /// The name being written.
    Name,
}

impl About {
    const ALL: [About; 11] = [
        About::Import,
        About::List,
        About::Title,
        About::Clip(Traits { pinned: false, formatted: false, hidden: false }),
        About::Clip(Traits { pinned: false, formatted: true, hidden: false }),
        About::Clip(Traits { pinned: true, formatted: false, hidden: false }),
        About::Clip(Traits { pinned: true, formatted: true, hidden: false }),
        About::Together,
        About::Apart(false),
        About::Apart(true),
        About::Name,
    ];

    /// The most useful keys that do something now, and what they do.
    fn keys(self) -> String {
        let t = tr();
        let choose = ("↩", if app().pastes() { t.key_paste } else { t.key_copy });
        let (in_turn, delete) = (("⌥↩", t.key_one_by_one), ("⌘⌫", t.key_delete));
        let pin = |pinned| ("⌘P", if pinned { t.key_unpin } else { t.key_pin });
        let keys = match self {
            About::Nothing | About::Paused => vec![],
            About::Import => vec![("↩", t.key_import)],
            About::List => vec![choose, ("↑↓", t.key_choose)],
            About::Title => vec![("↩", t.key_open), ("↑↓", t.key_choose)],
            About::Clip(clip) => {
                let plain = clip.formatted.then_some(("⇧↩", t.key_plain));
                let pin = (!clip.hidden).then(|| pin(clip.pinned));
                let delete = (!clip.formatted).then_some(delete);
                [Some(choose), plain, pin, delete].into_iter().flatten().collect()
            }
            About::Together => vec![choose, in_turn, delete],
            About::Apart(pinned) => vec![in_turn, pin(pinned), delete],
            About::Name => vec![("↩", t.key_save), ("⎋", t.key_cancel)],
        };
        keys.iter().map(|(key, what)| format!("{key} {what}")).collect::<Vec<_>>().join("    ")
    }
}

/// The keys that do the same as an action of the panel, as they are written. Nothing for
/// those that have none.
pub fn keys_of(action: Sel) -> &'static str {
    let all = [
        (sel!(pasteClip:), "↩"),
        (sel!(pastePlain:), "⇧↩"),
        (sel!(copyPlain:), "⇧↩"),
        // Also where Return copies: one command, one key.
        (sel!(copyClip:), "⌘C"),
        (sel!(pasteOneByOne:), "⌥↩"),
        (sel!(editClip:), "⌘E"),
        (sel!(pinClip:), "⌘P"),
        (sel!(renameClip:), "⌘R"),
        (sel!(saveClip:), "⌘S"),
        (sel!(openSource:), "⌘O"),
        (sel!(deleteClip:), "⌘⌫"),
    ];
    all.iter().find(|(a, _)| *a == action).map_or("", |(_, keys)| keys)
}

/// Whoever goes on writing would otherwise replace what is there.
fn put_caret_at_end(field: &NSTextField) {
    if let Some(e) = views::writer(field) {
        e.setSelectedRange(NSRange::new(e.string().length(), 0));
    }
}

/// These clips, for a menu item or a button to carry.
pub fn numbers(clips: &[i64]) -> Retained<NSArray<NSNumber>> {
    NSArray::from_retained_slice(&clips.iter().map(|id| NSNumber::new_i64(*id)).collect::<Vec<_>>())
}

/// The clips that whoever asks for something carries. VoiceOver has nothing but them.
fn given(by: Option<&AnyObject>) -> Option<Vec<i64>> {
    let by = by?;
    let of_item = by.downcast_ref::<NSMenuItem>().and_then(|i| i.representedObject());
    let of_button = || by.downcast_ref::<NSButton>()?.cell()?.representedObject();
    let carried = of_item.or_else(of_button);
    let clips = carried.as_deref().unwrap_or(by).downcast_ref::<NSArray>()?;
    Some(clips.iter().filter_map(|n| n.downcast_ref::<NSNumber>().map(|n| n.as_i64())).collect())
}

/// A translucent, rounded, floating window that never activates the app.
pub fn glass(mtm: MainThreadMarker, window: &NSPanel, size: NSSize) -> Retained<NSVisualEffectView> {
    // SAFETY: the window is owned by a Retained, which releases it.
    unsafe { window.setReleasedWhenClosed(false) };
    window.setLevel(NSPopUpMenuWindowLevel);
    window.setOpaque(false);
    window.setBackgroundColor(Some(&NSColor::clearColor()));
    window.setHasShadow(true);
    // The app is never the active one while they are open.
    window.setAllowsToolTipsWhenApplicationIsInactive(true);
    window.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Transient,
    );
    let glass =
        NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), rect(0.0, 0.0, size.width, size.height));
    glass.setMaterial(NSVisualEffectMaterial::Popover);
    glass.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
    glass.setState(NSVisualEffectState::Active);
    glass.setMaskImage(Some(&views::corner_mask(RADIUS)));
    window.setContentView(Some(&glass));
    glass
}

/// What takes long to measure and is almost always the same, with the texts it is about.
struct Measured {
    texts: String,
    filters: [f64; 5],
    /// The narrowest that a panel can be.
    least: f64,
}

thread_local! {
    static MEASURED: RefCell<Option<Measured>> = const { RefCell::new(None) };
}

/// Whatever the footer may say, but for the notices with a button.
fn footer_texts() -> Vec<String> {
    let t = tr();
    let always = [t.paused, t.paused_until_tomorrow, t.paused_for_next_copy];
    let refused = [t.copy_refused, t.text_not_saved, t.change_not_saved];
    let mut all: Vec<String> = always.into_iter().chain(refused).map(String::from).collect();
    all.push((t.still_to_paste)(100));
    all.extend(Trouble::ALL.map(Trouble::text));
    all.extend(About::ALL.map(About::keys));
    all
}

impl Panel {
    /// `icon` is the frame of the menu bar icon, when there is one.
    pub fn new(mtm: MainThreadMarker, icon: Option<NSRect>, from_icon: bool) -> Retained<Panel> {
        // SAFETY: NSWindow's designated initializer.
        let window: Retained<KeyPanel> = unsafe {
            msg_send![
                KeyPanel::alloc(mtm),
                initWithContentRect: rect(0.0, 0.0, WIDTH, 400.0),
                styleMask: NSWindowStyleMask::Borderless
                    | NSWindowStyleMask::NonactivatingPanel
                    | NSWindowStyleMask::Resizable,
                backing: NSBackingStoreType::Buffered,
                defer: false
            ]
        };
        window.setMovableByWindowBackground(true);
        // Never shown: VoiceOver says it when the panel opens.
        window.setTitle(ns_string!("Copylatch"));
        let soft = views::soft_text();
        let sizes = Sizes::chosen();
        let this = Self::alloc(mtm).set_ivars(Ivars {
            sizes,
            window,
            table: HoverTable::new(mtm),
            search: SearchField::new(mtm, &sizes),
            column: NSView::new(mtm),
            empty: views::label(mtm, "", 13.0, &soft),
            readable: Cell::new(true),
            then: views::label(mtm, "", 11.0, &soft),
            import: OnceCell::new(),
            hint: views::label(mtm, "", 11.0, &soft),
            about: Cell::new(About::Nothing),
            traits: Cell::default(),
            notice: RefCell::default(),
            brief: RefCell::default(),
            notice_button: OnceCell::new(),
            pause: OnceCell::new(),
            reset: OnceCell::new(),
            chips: RefCell::default(),
            entries: RefCell::default(),
            words: RefCell::default(),
            filter: Cell::new(0),
            can_fold: Cell::default(),
            icons: RefCell::default(),
            thumbs: RefCell::default(),
            naming: RefCell::default(),
            preview: RefCell::new(None),
            preview_left: Cell::new(false),
            revealed: Cell::new(None),
            unread: Cell::new(None),
            kept: RefCell::default(),
            pointed: Cell::new(None),
            resting: Cell::default(),
            trail: Cell::default(),
            passing: Cell::default(),
            wheel: Cell::default(),
            landed: Cell::default(),
            moving: Cell::default(),
            by: Cell::new(By::Mouse),
            pressed: Cell::default(),
            #[cfg(feature = "self-test")]
            mouse: Cell::default(),
            chosen: RefCell::default(),
            found: Cell::new(false),
            searching: Cell::new(false),
            emptied: Cell::new(None),
            typed: RefCell::default(),
            held: Cell::new(None),
            also_dragged: RefCell::default(),
            in_hand: Cell::new(None),
            landing_on: Cell::default(),
            at_once: Cell::new(false),
            // For the self-tests, a corner of the main screen.
            opening: Opening {
                mouse: if app().live() { NSEvent::mouseLocation() } else { NSPoint::ZERO },
                icon,
                from_icon,
            },
            usual_size: Cell::default(),
            known: Cell::default(),
        });
        // SAFETY: NSObject's designated initializer.
        let this: Retained<Panel> = unsafe { msg_send![super(this), init] };
        this.load();
        // Before the rest, which takes as long as they do.
        this.start_thumbs();
        this.build();
        this
    }

    /// Has a thread make the small pictures of the rows that will be on show, from what the
    /// history has. Never of a hidden clip.
    fn start_thumbs(&self) {
        let v = self.ivars();
        let around = Sizes::LIST + FOOTER + MARGIN;
        let mut room = app().settings().panel.height.map_or(MAX_LIST, |all| f64::from(all) - around);
        let mut wanted = Vec::new();
        for (row, e) in v.entries.borrow().iter().take(thumbs::MOST).enumerate() {
            if room <= 0.0 {
                break;
            }
            room -= self.height_of(*e, row == 0);
            let clip = e.clip().and_then(|id| app().store().clip(id).ok().flatten());
            if let Some(c) = clip.filter(|c| c.kind == Kind::Image && c.hidden.is_none()) {
                wanted.extend(app().store().thumbnail(c.id).ok().flatten().map(|png| (c.id, png)));
            }
        }
        v.thumbs.replace(Thumbs::start(wanted, v.sizes.tile));
    }

    /// Lays everything out at the usual size. From there the contents follow the window.
    fn build(&self) {
        use NSAutoresizingMaskOptions as Follow;
        let mtm = self.mtm();
        let v = self.ivars();
        let content: f64 = v.entries.borrow().iter().enumerate().map(|(row, e)| self.height_of(*e, row == 0)).sum();
        let list = content.clamp(MIN_LIST, MAX_LIST);
        let size = NSSize::new(WIDTH, Sizes::LIST + list + FOOTER + MARGIN);
        v.usual_size.set(size);
        // Before its contents, or they would take the change for a resize.
        v.window.setContentSize(size);
        let page = glass(mtm, &v.window, size);

        let from_top = |top: f64, height: f64| size.height - top - height;
        let bottom = from_top(Sizes::SEARCH, Sizes::SEARCH_HEIGHT);
        v.search.setFrame(rect(MARGIN, bottom, WIDTH - 2.0 * MARGIN, Sizes::SEARCH_HEIGHT));
        v.search.setAutoresizingMask(Follow::ViewWidthSizable | Follow::ViewMinYMargin);
        v.search.setPlaceholderString(Some(&NSString::from_str(tr().search)));
        v.search.setFocusRingType(NSFocusRingType::None);
        v.search.setFont(Some(&NSFont::systemFontOfSize(13.0)));
        // SAFETY: the delegate is this object, which outlives its views.
        unsafe { v.search.setDelegate(Some(ProtocolObject::from_ref(self))) };
        page.addSubview(&v.search);
        let calendar = views::icon_button(mtm, "calendar", tr().search_by_day, self, sel!(openDays:));
        calendar.set_quiet();
        calendar.setFrame(rect(WIDTH - Sizes::CALENDAR, bottom + 3.0, 26.0, 22.0));
        calendar.setAutoresizingMask(Follow::ViewMinXMargin | Follow::ViewMinYMargin);
        page.addSubview(&calendar);

        let names = [tr().all, tr().text, tr().images, tr().links, tr().files];
        let (footers, notices) = (footer_texts(), [tr().did_delete, tr().did_pin].map(|done| several_clips(done, 100)));
        let texts = footers.iter().chain(&notices).map(String::as_str).chain(names).chain([tr().undo]);
        let texts = texts.collect::<Vec<_>>().join("\n");
        let measured = MEASURED.with_borrow(|m| m.as_ref().filter(|m| m.texts == texts).map(|m| (m.filters, m.least)));
        let mut filters = [0.0; 5];
        // Together in a view of their own, which begins where the list does.
        let group = NSView::new(mtm);
        let mut wide = 0.0;
        for (i, name) in names.iter().enumerate() {
            let b = FilterButton::new(mtm, name, i == 0, self, sel!(chipClicked:));
            b.setTag(i as NSInteger);
            b.setRefusesFirstResponder(true);
            // One of them is on, and choosing another turns it off.
            // SAFETY: the constant is AppKit's own.
            b.setAccessibilityRole(Some(unsafe { NSAccessibilityRadioButtonRole }));
            b.setAccessibilitySubrole(None);
            let w = measured.map_or_else(
                || {
                    b.sizeToFit();
                    b.frame().size.width
                },
                |m| m.0[i],
            );
            filters[i] = w;
            if i > 0 {
                wide += GAP;
            }
            b.setFrame(rect(wide, 0.0, w, Sizes::FILTER_HEIGHT));
            wide += w;
            group.addSubview(&b);
            v.chips.borrow_mut().push(b);
        }
        self.mark_filter();
        group.setAccessibilityElement(true);
        // SAFETY: the constant is AppKit's own.
        group.setAccessibilityRole(Some(unsafe { NSAccessibilityRadioGroupRole }));
        group.setAccessibilityLabel(Some(&NSString::from_str(tr().filter)));

        let height = Sizes::FILTER_HEIGHT;
        group.setFrame(rect(MARGIN, from_top(Sizes::FILTERS, height), wide, height));
        group.setAutoresizingMask(Follow::ViewMaxXMargin | Follow::ViewMinYMargin);
        page.addSubview(&group);

        let area = rect(MARGIN, FOOTER + MARGIN, WIDTH - 2.0 * MARGIN, list);
        let scroll = ListScroll::new(mtm, area);
        scroll.setAutoresizingMask(Follow::ViewWidthSizable | Follow::ViewHeightSizable);
        scroll.setDrawsBackground(false);
        scroll.setHasVerticalScroller(true);
        scroll.setAutohidesScrollers(true);
        let t = &v.table;
        t.setFrame(rect(0.0, 0.0, area.size.width, list));
        let column = NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), ns_string!("clip"));
        column.setWidth(area.size.width);
        t.addTableColumn(&column);
        t.setHeaderView(None);
        t.setStyle(NSTableViewStyle::Plain);
        t.setIntercellSpacing(NSSize::new(0.0, 0.0));
        t.setBackgroundColor(&NSColor::clearColor());
        t.setAllowsEmptySelection(true);
        t.setFocusRingType(NSFocusRingType::None);
        t.setAccessibilityLabel(Some(&NSString::from_str(tr().history)));
        t.setDraggingSourceOperationMask_forLocal(NSDragOperation::Copy, false);
        // What clips are dragged as. Those of other apps are refused later.
        // SAFETY: the constants are AppKit's own.
        let kinds = unsafe { [NSPasteboardTypeString, NSPasteboardTypeFileURL, ns_string!(PLACE_ONLY)] };
        t.registerForDraggedTypes(&NSArray::from_slice(&kinds));
        // SAFETY: all of these point to this object, which outlives its views,
        // and it implements the action.
        unsafe {
            t.setDataSource(Some(ProtocolObject::from_ref(self)));
            t.setDelegate(Some(ProtocolObject::from_ref(self)));
            t.setTarget(Some(self));
            t.setAction(Some(sel!(rowClicked:)));
        }
        let menu = NSMenu::new(mtm);
        menu.setDelegate(Some(ProtocolObject::from_ref(self)));
        // SAFETY: a menu built and used on the main thread.
        unsafe { t.setMenu(Some(&menu)) };
        scroll.setDocumentView(Some(t));
        let clip = scroll.contentView();
        clip.setPostsBoundsChangedNotifications(true);
        // SAFETY: this object has these methods, and stops listening when it closes.
        unsafe {
            let center = NSNotificationCenter::defaultCenter();
            let moved = NSViewBoundsDidChangeNotification;
            center.addObserver_selector_name_object(self, sel!(listMoved:), Some(moved), Some(&clip));
            let scrolled = NSScrollViewDidLiveScrollNotification;
            center.addObserver_selector_name_object(self, sel!(listScrolled:), Some(scrolled), Some(&scroll));
        }
        page.addSubview(&scroll);
        scroll.add_edges(&page);
        // Scroll bars that always show, as with a mouse, take some of the width.
        t.sizeLastColumnToFit();

        for line in [&v.empty, &v.then] {
            line.setAlignment(NSTextAlignment::Center);
            line.setAutoresizingMask(Follow::ViewWidthSizable);
            v.column.addSubview(line);
        }
        v.column.setFrame(rect(20.0, FOOTER + MARGIN + list / 2.0 - 40.0, WIDTH - 40.0, 80.0));
        v.column.setAutoresizingMask(Follow::ViewWidthSizable | Follow::ViewMinYMargin | Follow::ViewMaxYMargin);
        page.addSubview(&v.column);

        v.hint.setFrame(rect(FOOTER_LEFT, 11.0, WIDTH - BUTTONS, 15.0));
        v.hint.setAutoresizingMask(Follow::ViewWidthSizable);
        page.addSubview(&v.hint);
        let gear = views::icon_button(mtm, "gearshape", tr().settings_and_more, self, sel!(openMenu:));
        let pause = views::icon_button(mtm, "pause.circle", "", self, sel!(togglePause:));
        for b in [&gear, &pause, &calendar] {
            // As every menu does, theirs open when the button goes down. Then one can
            // keep it down, reach an item and let it go there.
            b.sendActionOn(NSEventMask::LeftMouseDown);
            says_it_has_a_menu(b, true);
        }
        let reset = views::icon_button(mtm, "arrow.counterclockwise", tr().reset_panel, self, sel!(resetPanel:));
        for (b, further) in [(&gear, 0.0), (&pause, 28.0), (&reset, 56.0)] {
            b.setFrame(rect(WIDTH - Sizes::GEAR - further, 6.0, 26.0, 26.0));
            b.setAutoresizingMask(Follow::ViewMinXMargin);
            page.addSubview(b);
        }
        let _ = v.pause.set(pause);
        let _ = v.reset.set(reset);

        // The narrowest that shows every filter, and the footer whatever it says.
        let measure = || {
            let footer = footers.iter().map(|s| {
                v.hint.setStringValue(&NSString::from_str(s));
                // Margins included, which `intrinsicContentSize` leaves out.
                v.hint.cell().map_or(0.0, |c| c.cellSize().width) + BUTTONS
            });
            let undo = notices.iter().map(|n| self.show_notice(n, (tr().undo, sel!(undoLast:)))).fold(0.0, f64::max);
            self.end_notice();
            let least = footer.chain([undo + BUTTONS]).fold(wide + 2.0 * MARGIN, f64::max).ceil();
            MEASURED.set(Some(Measured { texts, filters, least }));
            least
        };
        let least = measured.map_or_else(measure, |m| m.1);
        // The shortest one can make by hand has a title and two clips.
        let shortest = v.sizes.section(true) + 2.0 * v.sizes.row;
        v.window.setMinSize(NSSize::new(least, Sizes::LIST + shortest + FOOTER + MARGIN));
        self.update_empty();
        self.update_footer();
        self.arrange();
    }

    // MARK: Place and size

    /// As the user left the panel, or else as usual.
    pub fn arrange(&self) {
        let v = self.ivars();
        let settings = app().settings();
        let (mine, opening) = (settings.panel, &v.opening);
        let position = if opening.from_icon { PanelPosition::MenuBar } else { settings.position };
        let anchor = match (position, opening.icon) {
            (PanelPosition::MenuBar, Some(i)) if mine.spot.is_none() => NSPoint::new(i.origin.x, i.origin.y - 4.0),
            _ => opening.mouse,
        };
        let screens = NSScreen::screens(self.mtm());
        let holds = |s: &NSScreen, p: NSPoint| {
            let f = s.frame();
            (f.origin.x..=f.origin.x + f.size.width).contains(&p.x)
                && (f.origin.y..=f.origin.y + f.size.height).contains(&p.y)
        };
        let Some(screen) = screens.iter().find(|s| holds(s, anchor)).or_else(|| screens.firstObject()) else { return };
        let (usual, least) = (v.usual_size.get(), v.window.minSize());
        let width = mine.width.map_or(usual.width, f64::from).max(least.width);
        let height = mine.height.map_or(usual.height, f64::from).max(least.height);
        let area = screen.visibleFrame();
        // Our own choices keep away from the edges. The user may not want to.
        let inside = rect(
            area.origin.x + MARGIN,
            area.origin.y + MARGIN,
            area.size.width - 2.0 * MARGIN,
            area.size.height - MARGIN - 4.0,
        );
        let (corner, room) = match (mine.spot, position) {
            (Some(spot), _) => (corner(spot, screen.frame()), below_menu_bar(&screen)),
            (None, PanelPosition::Center) => {
                (NSPoint::new(area.mid().x - width / 2.0, area.mid().y + height / 2.0), inside)
            }
            (None, _) => (anchor, inside),
        };
        self.put(fit(rect(corner.x, corner.y - height, width, height), room), &screen);
    }

    /// The frame of the panel, and the part of its screen that windows can use.
    pub fn place(&self) -> (NSRect, NSRect) {
        let window = &self.ivars().window;
        let frame = window.frame();
        (frame, window.screen().map_or(frame, |s| s.visibleFrame()))
    }

    fn put(&self, frame: NSRect, screen: &NSScreen) {
        let v = self.ivars();
        v.window.setFrame_display(frame, false);
        // Asked back, because macOS may align it to the pixels.
        v.known.set(v.window.frame());
        // One side for all previews, or they would jump around while browsing.
        let area = screen.visibleFrame();
        let (room_left, room_right) = (frame.origin.x - area.origin.x, area.max().x - frame.max().x);
        v.preview_left.set(room_right < MAX_ROOM && room_left > room_right);
        if let Some(b) = v.reset.get() {
            b.setHidden(app().settings().panel == Arrangement::default());
        }
        if v.window.isVisible() {
            self.schedule_preview(0.0);
        }
    }

    /// Remembers what the user did to the window, if anything, and brings it back
    /// when a part of it is outside the screen.
    fn settle(&self) {
        let v = self.ivars();
        let (now, before) = (v.window.frame(), v.known.get());
        let Some(screen) = v.window.screen().filter(|_| now != before) else {
            // An edge put back where it was closed the preview all the same.
            if v.preview.borrow().is_none() {
                self.schedule_preview(0.0);
            }
            return;
        };
        let room = below_menu_bar(&screen);
        // Moved outside, it comes back whole. Pulled outside, it ends at the edge.
        let frame = fit(if now.size == before.size { now } else { NSIntersectionRect(now, room) }, room);
        let s = app().settings();
        let panel = rearrange(s.panel, before, frame, screen.frame());
        if panel != s.panel {
            app().apply(Settings { panel, ..s });
        }
        self.put(frame, &screen);
    }

    pub fn show(&self) {
        let v = self.ivars();
        v.table.reloadData();
        self.start_over();
        crate::app::present(&v.window, true);
        self.write_in(&v.search);
        v.known.set(v.window.frame());
        // SAFETY: the selector exists on this class and takes one object. The names are
        // AppKit's own.
        unsafe {
            NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                self,
                sel!(colorsChanged:),
                Some(NSSystemColorsDidChangeNotification),
                None,
            );
            NSWorkspace::sharedWorkspace().notificationCenter().addObserver_selector_name_object(
                self,
                sel!(colorsChanged:),
                Some(NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification),
                None,
            );
        }
        // Set last, or activation changes while opening would close it.
        v.window.setDelegate(Some(ProtocolObject::from_ref(self)));
        // The keyboard is in the search, and nothing would read the middle of the list.
        if voice::on() && self.first().is_none() {
            self.soon(sel!(sayEmpty:), voice::PAUSE);
        }
    }

    /// The colors of the Mac, or how strong it wants them, have changed. What is on show
    /// takes the new ones where it is.
    fn recolor(&self) {
        let v = self.ivars();
        self.keep_picture();
        v.chips.borrow().iter().for_each(|b| b.recolor());
        self.icon_buttons().for_each(|b| b.recolor());
        self.update_footer();
        v.empty.setTextColor(Some(&views::soft_text()));
        self.renew_icons(|cell| match (cell.downcast_ref::<ClipCell>(), cell.downcast_ref::<FoldTitle>()) {
            (Some(clip), _) => clip.recolor(),
            (_, Some(title)) => title.recolor(),
            _ => cell.subviews().iter().filter_map(|l| l.downcast::<NSTextField>().ok()).for_each(|l| {
                l.setTextColor(Some(&views::small_text()));
            }),
        });
        if v.preview.borrow().is_some() {
            self.close_preview();
            self.update_preview();
        }
    }

    /// Draws the icons again, or the same app would have one here and another one there, and
    /// gives each row that is there to `and`. The others are made when they appear. Nothing
    /// else in a row changes: over its title one may be writing a name.
    pub fn renew_icons(&self, and: impl Fn(&NSView)) {
        let v = self.ivars();
        icons::forget();
        v.icons.borrow_mut().clear();
        let renew = RcBlock::new(|view: NonNull<NSTableRowView>, _: NSInteger| {
            // SAFETY: AppKit passes a valid view.
            let view = unsafe { view.as_ref() }.viewAtColumn(0).and_then(|v| v.downcast::<NSView>().ok());
            let Some(view) = view else { return };
            and(&view);
            let Some(cell) = view.downcast_ref::<ClipCell>() else { return };
            if let Some((of, missing)) = cell.icon_of() {
                cell.renew_icon(self.icon(&of).map_or(Front::Symbol(missing), Front::Icon));
            }
        });
        v.table.enumerateAvailableRowViewsUsingBlock(&renew);
    }

    /// Gives the keyboard to a text field, with the caret in the chosen color.
    fn write_in(&self, field: &NSTextField) {
        self.ivars().window.makeFirstResponder(Some(field));
        if let Some(e) = views::writer(field) {
            e.setInsertionPointColor(Some(&views::color(app().look().tint)));
        }
    }

    pub fn close(&self) {
        let v = self.ivars();
        // What was written so far is kept, as when one clicks elsewhere in the Finder.
        self.stop_naming(true);
        self.settle();
        // SAFETY: this object, which asked for the notifications.
        unsafe {
            NSNotificationCenter::defaultCenter().removeObserver(self);
            NSWorkspace::sharedWorkspace().notificationCenter().removeObserver(self);
        }
        // SAFETY: cancels only requests made by this object.
        unsafe { NSObject::cancelPreviousPerformRequestsWithTarget(self) };
        v.window.setDelegate(None);
        // SAFETY: clearing references to this object before it goes away.
        unsafe {
            v.search.setDelegate(None);
            v.table.setDataSource(None);
            v.table.setDelegate(None);
            v.table.setTarget(None);
        }
        self.close_preview();
        v.window.orderOut(None);
        v.window.setContentView(None);
        v.window.close();
        v.kept.take();
        v.icons.borrow_mut().clear();
        // Its thread may still be at work: what it makes goes with it.
        v.thumbs.take();
        *v.entries.borrow_mut() = Vec::new();
    }

    // MARK: Contents

    /// Gives what was in the list before.
    fn load(&self) -> Vec<Entry> {
        let v = self.ivars();
        let typed = v.search.stringValue().to_string();
        // Every change of the text comes here, whatever made it.
        if v.searching.replace(!typed.is_empty()) && typed.is_empty() {
            // The clock of the events. A pause that has begun only gets longer.
            let now = uptime();
            v.emptied.set(Some(v.emptied.get().map_or(now, |last| last.max(now))));
        }
        let query = Query::parse_dated(&typed, typed.contains([':', '：']) && views::month_first());
        let mut readable = true;
        let mut rows = app().store().rows(&query, FILTERS[v.filter.get()]).unwrap_or_else(|e| {
            eprintln!("copylatch: cannot read the history: {e}");
            readable = false;
            Vec::new()
        });
        v.readable.set(readable);
        let deleted = app().deleted();
        rows.retain(|r| !deleted.contains(&r.id));
        *v.words.borrow_mut() = query.terms;
        v.traits.set(None);
        v.can_fold.set(typed.is_empty() && v.filter.get() == 0);
        v.entries.replace(sections(&rows, system::now(), v.can_fold.get() && app().folds_pinned()))
    }

    fn refill(&self) {
        self.load();
        self.ivars().table.reloadData();
        self.update_empty();
        self.show_keys();
    }

    /// Lists what a search finds. The rows on show stay, and say what is in their place now:
    /// `reloadData` throws them all away and never uses them again.
    fn swap_rows(&self) {
        let v = self.ivars();
        let t = &v.table;
        let could_fold = v.can_fold.get();
        let before = self.load();
        // Not in the middle of a movement, and only from the top, where a search goes.
        if uptime() < v.moving.get() || t.visibleRect().origin.y > 0.5 {
            return t.reloadData();
        }
        let beyond = |from: usize, to: usize| NSIndexSet::indexSetWithIndexesInRange(NSRange::new(from, to - from));
        let (now, both, again) = {
            let after = v.entries.borrow();
            let both = before.len().min(after.len());
            let title =
                |r: &usize| before[*r] != after[*r] && [before[*r], after[*r]].iter().any(|e| e.clip().is_none());
            let titles = NSMutableIndexSet::new();
            (0..both).filter(title).for_each(|r| titles.addIndex(r));
            (after.len(), both, titles)
        };
        views::animate(0.0, || {
            t.beginUpdates();
            if before.len() > both {
                t.removeRowsAtIndexes_withAnimation(
                    &beyond(both, before.len()),
                    NSTableViewAnimationOptions::EffectNone,
                );
            }
            if now > both {
                t.insertRowsAtIndexes_withAnimation(&beyond(both, now), NSTableViewAnimationOptions::EffectNone);
            }
            if again.count() > 0 {
                t.noteHeightOfRowsWithIndexesChanged(&again);
            }
            t.endUpdates();
        });
        // As high as before, but another view when it can be folded.
        if could_fold != v.can_fold.get() && self.entry(0).is_some_and(|e| e.clip().is_none()) {
            again.addIndex(0);
        }
        self.fill_rows(&again, |_| true);
    }

    /// Writes the rows on show again, those with a clip that is `wanted`. One that cannot be
    /// read has its row made again, like the rows that are already in `again`.
    fn fill_rows(&self, again: &NSMutableIndexSet, wanted: impl Fn(i64) -> bool) {
        let t = &self.ivars().table;
        let fill = RcBlock::new(|view: NonNull<NSTableRowView>, row: NSInteger| {
            let Some(Entry::Clip { id, nth }) = self.entry(row).filter(|e| e.clip().is_some_and(&wanted)) else {
                return;
            };
            // SAFETY: AppKit passes a valid view.
            let cell = unsafe { view.as_ref() }.viewAtColumn(0).and_then(|c| c.downcast::<ClipCell>().ok());
            if !cell.is_some_and(|c| self.fill(&c, id, nth)) {
                again.addIndex(row as usize);
            }
        });
        t.enumerateAvailableRowViewsUsingBlock(&fill);
        if again.count() > 0 {
            t.reloadDataForRowIndexes_columnIndexes(again, &NSIndexSet::indexSetWithIndex(0));
        }
    }

    /// Lists what is wanted now, from the top.
    fn search(&self) {
        self.stop_naming(true);
        self.end_notice();
        let v = self.ivars();
        // A row that goes takes the selection with it, but its clip may be the first one now.
        let revealed = v.revealed.take();
        self.swap_rows();
        v.revealed.set(revealed);
        self.update_empty();
        let row = v.table.selectedRow();
        self.start_over();
        // Another clip may be in the same row, and the table does not say so.
        if row == v.table.selectedRow() {
            self.hide_again();
            if row >= 0 {
                self.schedule_preview(self.rest());
            }
            self.show_keys();
        }
        v.found.set(!v.search.stringValue().is_empty());
        if voice::on() {
            self.forget_opening();
            self.soon(sel!(sayResults:), voice::PAUSE);
        }
    }

    /// Reads the history again, for whatever reason.
    pub fn reload(&self) {
        self.change(Change::Any);
    }

    /// Reads the history again, keeping the selection where it was, if any. While a
    /// name is being written it waits: the field is in one of the rows.
    pub fn change(&self, why: Change) {
        let v = self.ivars();
        if v.naming.borrow().is_some() {
            return;
        }
        let on_title = self.is_on_title();
        let (row, id, chosen) = (v.table.selectedRow(), self.selected(), v.chosen.take());
        let (found, revealed) = (v.found.get(), v.revealed.take());
        self.catch_up();
        let before = self.load();
        if !chosen.is_empty() {
            let clips: HashSet<i64> = v.entries.borrow().iter().filter_map(Entry::clip).collect();
            let left: Vec<i64> = chosen.iter().copied().filter(|id| clips.contains(id)).collect();
            // With all of several gone, nothing is selected.
            if !left.is_empty() || chosen.len() > 1 {
                // One alone is as good as selected, and has to be seen too.
                let one = if let [id] = left[..] { Some(id) } else { None };
                let row = one.and_then(|id| self.row_of(id));
                self.move_rows(before, why, one, row.as_slice());
                self.put_chosen(left);
                if let Some(row) = row.filter(|_| why == Change::Done) {
                    self.bring_in_sight(row);
                }
                if !self.is_as_before(id, revealed, why) {
                    self.schedule_preview(0.0);
                }
                return;
            }
        }
        // The selected clip is gone: stay on the same line. It may have gone under a title
        // that was not there.
        let folded = |list: &[Entry]| matches!(list.first(), Some(Entry::Folded(..)));
        let is_folded = folded(&v.entries.borrow());
        let row = row + NSInteger::from(is_folded && !folded(&before));
        let near = || {
            let len = v.entries.borrow().len() as NSInteger;
            (row.clamp(0, (len - 1).max(0))..len).chain((0..row.clamp(0, len)).rev()).find(|r| self.can_select(*r))
        };
        let next = id.and_then(|id| self.row_of(id).or_else(near)).or((on_title && is_folded).then_some(0));
        self.move_rows(before, why, id, next.as_slice());
        let Some(row) = next else {
            v.revealed.set(revealed);
            self.hide_again();
            if on_title {
                self.select_none();
            }
            self.show_keys();
            return self.schedule_preview(0.0);
        };
        if why == Change::Done {
            self.show_row(row)
        } else {
            self.mark(row)
        }
        // The same clip may be pinned now, and another one the first.
        self.show_keys();
        v.found.set(found);
        // It is the same clip, but there may be something else to say about it.
        let as_before = self.is_as_before(id, revealed, why);
        if why != Change::Any && !as_before && self.selected() == id {
            self.schedule_preview(0.0);
        }
    }

    /// Whether a copy has left the only selected clip as it was, and so its preview. What was
    /// `revealed` stays so for as long as its clip is selected.
    fn is_as_before(&self, id: Option<i64>, revealed: Option<i64>, why: Change) -> bool {
        let v = self.ivars();
        // Its row may have gone and come back, which takes the selection away for a moment.
        v.revealed.set(revealed);
        self.hide_again();
        id.is_some()
            && self.selected() == id
            && matches!(why, Change::Arrived(new) if id != Some(new))
            && v.unread.get() != id
            && !v.preview.borrow().as_ref().is_some_and(|p| p.is_old())
    }

    /// Has the table put its rows in their places, if it has not yet, before they change. It
    /// does so only when it draws them, and what has no place yet does not move from there.
    fn catch_up(&self) {
        self.ivars().table.layoutSubtreeIfNeeded();
    }

    fn height_of(&self, entry: Entry, first: bool) -> f64 {
        match entry {
            Entry::Header(_) | Entry::Folded(..) => self.ivars().sizes.section(first),
            Entry::Clip { .. } => self.ivars().sizes.row,
        }
    }

    /// Where each row of a list begins, from its top. After the last one, how high the list
    /// is.
    fn places(&self, entries: &[Entry]) -> Vec<f64> {
        let mut places = vec![0.0];
        for (row, e) in entries.iter().enumerate() {
            places.push(places[row] + self.height_of(*e, row == 0));
        }
        places
    }

    /// Runs `f`. If `on`, what it does to the list is there at once.
    fn at_once(&self, on: bool, f: impl FnOnce(&Self)) {
        let before = self.ivars().at_once.replace(on);
        f(self);
        self.ivars().at_once.set(before);
    }

    /// Seconds that something may take. The self-tests ask for them, or they would have to
    /// wait after every key.
    fn takes(&self, seconds: f64) -> f64 {
        #[cfg(feature = "self-test")]
        if !app().live() && !crate::selftest::wants_motion() {
            return 0.0;
        }
        if self.ivars().at_once.get() { 0.0 } else { views::allowed(seconds) }
    }

    /// Brings the rows from where they were to where they are now. For the table, and so for
    /// the mouse and the keys, they are there at once: only what one sees takes a while. So
    /// it never scrolls meanwhile, or another row would be under the mouse at each moment.
    ///
    /// `selected` is the only clip that was, and `wanted` are the rows that the user has to
    /// see after what they did.
    fn move_rows(&self, mut before: Vec<Entry>, why: Change, selected: Option<i64>, wanted: &[NSInteger]) {
        let v = self.ivars();
        let t = &v.table;
        self.update_empty();
        let clip = t.enclosingScrollView().map(|s| s.contentView());
        let Some(clip) = clip.filter(|_| why != Change::Any) else { return t.reloadData() };
        let after = v.entries.borrow().clone();
        let row_in = |list: &[Entry], id: i64| list.iter().position(|e| e.clip() == Some(id));
        let (top, high) = (clip.bounds().origin.y, clip.bounds().size.height);
        let (were, are) = (self.places(&before), self.places(&after));
        let in_sight = |list: &[Entry], places: &[f64], row: usize| {
            places[with_titles(list, row)] >= top - 0.5 && places[row + 1] <= top + high + 0.5
        };
        let in_part = |places: &[f64], row: usize| places[row + 1] > top && places[row] < top + high;
        let most = (are[after.len()] - high).max(0.0);

        let (mut seconds, mut scroll_to, mut mover) = (self.takes(views::MOVE), None, selected);
        if let Change::Arrived(id) = why {
            mover = Some(id);
            let rows = |id: i64| row_in(&before, id).zip(row_in(&after, id));
            let leaves =
                |id: i64| rows(id).is_some_and(|(b, a)| in_sight(&before, &were, b) && !in_sight(&after, &are, a));
            // Whoever is aiming at a clip, or reading further down, finds it where it was.
            let aiming = v.pointed.get().is_some() || v.in_hand.get().is_some();
            if aiming || top > 0.5 || selected.is_some_and(leaves) {
                let first = before.iter().enumerate().filter(|(row, _)| in_sight(&before, &were, *row));
                let others = first.filter_map(|(_, e)| e.clip());
                let others = selected.into_iter().chain(others).filter(|i| *i != id).filter_map(rows);
                // The one under the mouse comes first, also when the edge of the list cuts it.
                let aimed = v.pointed.get().filter(|i| *i != id).and_then(rows).filter(|(b, _)| in_part(&were, *b));
                let still = aimed.or_else(|| others.into_iter().find(|(b, _)| in_sight(&before, &were, *b)));
                let to = still.map(|(b, a)| top + are[a] - were[b]);
                // With few clips there is nowhere to scroll, and all of them move.
                scroll_to = to.filter(|to| top > 0.5 || *to <= most + 0.5).map(|to| to.clamp(0.0, most));
            }
            if let Some(row) = row_in(&before, id).filter(|row| !in_sight(&before, &were, *row)) {
                // From out of sight it comes like a new one, and does not fly over the others.
                before[row] = Entry::Clip { id: -id, nth: 0 };
            }
        }
        let steps = steps(&before, &after, mover);
        // It may not be the selected one: of several, only one may have moved.
        let flies = steps.as_ref().and_then(|s| {
            let (from, to) = s.moved?;
            let from = (0..before.len()).filter(|row| !s.gone.contains(row)).nth(from)?;
            let to = (0..after.len()).filter(|row| !s.new.contains(row)).nth(to)?;
            Some(in_sight(&before, &were, from) && in_sight(&after, &are, to))
        });
        let out_of_sight = flies == Some(false)
            || wanted.iter().any(|row| why == Change::Done && !in_sight(&after, &are, *row as usize));
        if scroll_to.is_some() || top > most + 0.5 || out_of_sight {
            seconds = 0.0;
        }

        // A copy keeps the rows also when nothing is seen to move: `reloadData` throws them all
        // away. But only that ends a movement at once. And nobody tells what an import has changed
        // in the others, nor how many it has brought.
        let arrived = if let Change::Arrived(id) = why { Some(id) } else { None };
        let importing = arrived.is_some() && app().imports().is_running();
        let keeps = seconds > 0.0 || arrived.is_some() && uptime() >= v.moving.get();
        let steps = steps.filter(|_| keeps && !importing);
        let kept = steps.is_some();
        match steps {
            Some(steps) => self.play(&steps, seconds, &before, &after),
            None => t.reloadData(),
        }
        if t.numberOfRows() != after.len() as NSInteger {
            t.reloadData();
        }
        self.number_rows();
        if let Some(new) = arrived.filter(|_| kept) {
            // It has a new date. The others say again how long ago they were copied, unless they
            // are on their way.
            self.fill_rows(&NSMutableIndexSet::new(), |id| id == new || seconds == 0.0);
        }
        if let Some(to) = scroll_to {
            clip.scrollToPoint(NSPoint::new(clip.bounds().origin.x, to));
            if let Some(scroll) = t.enclosingScrollView() {
                scroll.reflectScrolledClipView(&clip);
            }
        }
    }

    /// Has the table move its rows. The data are already the new ones.
    fn play(&self, steps: &Steps, seconds: f64, before: &[Entry], after: &[Entry]) {
        let t = &self.ivars().table;
        let rows = |rows: &[usize]| {
            let set = NSMutableIndexSet::new();
            rows.iter().for_each(|r| set.addIndex(*r));
            set
        };
        // The first title has less room above it than the others.
        let title = |list: &[Entry], other: &[Entry]| {
            let first = list.first().filter(|e| matches!(e, Entry::Header(_)))?;
            other.iter().position(|e| e == first).filter(|row| *row > 0)
        };
        self.ivars().moving.set(uptime() + 2.0 * seconds);
        let resized = title(before, after).into_iter().chain(title(after, before).map(|_| 0));
        let effects = |shown| if seconds > 0.0 { shown } else { NSTableViewAnimationOptions::EffectNone };
        views::animate(seconds, || {
            t.beginUpdates();
            if !steps.gone.is_empty() {
                let effects = effects(NSTableViewAnimationOptions::EffectFade);
                t.removeRowsAtIndexes_withAnimation(&rows(&steps.gone), effects);
            }
            if let Some((from, to)) = steps.moved {
                t.moveRowAtIndex_toIndex(from as NSInteger, to as NSInteger);
            }
            if !steps.new.is_empty() {
                let effects = effects(NSTableViewAnimationOptions::EffectFade | NSTableViewAnimationOptions::SlideDown);
                t.insertRowsAtIndexes_withAnimation(&rows(&steps.new), effects);
            }
            let resized: Vec<usize> = resized.collect();
            if !resized.is_empty() {
                t.noteHeightOfRowsWithIndexesChanged(&rows(&resized));
            }
            t.endUpdates();
        });
        if seconds == 0.0 {
            // AppKit guesses the height of a new row out of sight, and leaves those below it where
            // the guess puts them. Once it is asked for that row, it knows.
            steps.new.iter().for_each(|row| _ = t.rectOfRow(*row as NSInteger));
            let put = RcBlock::new(|view: NonNull<NSTableRowView>, row: NSInteger| {
                if row >= 0 {
                    // SAFETY: AppKit passes a valid view.
                    unsafe { view.as_ref() }.setFrame(t.rectOfRow(row));
                }
            });
            t.enumerateAvailableRowViewsUsingBlock(&put);
        }
    }

    /// An image turned out to have a text in it. Only a search can list it now, and only
    /// its own preview changes.
    pub fn text_found(&self, id: i64) {
        if !self.ivars().search.stringValue().is_empty() {
            self.reload();
        } else if self.selected() == Some(id) {
            self.schedule_preview(0.0);
        }
    }

    pub fn update_empty(&self) {
        let v = self.ivars();
        let none = v.entries.borrow().is_empty();
        v.column.setHidden(!none);
        if !none {
            return;
        }
        let searching = v.filter.get() != 0 || !v.search.stringValue().is_empty();
        let paused = app().paused_text();
        let text = if !v.readable.get() {
            // Not the same as an empty one, which would seem to have lost everything.
            tr().cannot_open_history
        } else if searching {
            tr().no_results
        } else {
            // While paused, a copy would not get here.
            paused.as_deref().unwrap_or(tr().nothing_yet)
        };
        let importing = !searching && v.readable.get() && app().imports().is_running();
        let text = if importing { tr().importing } else { text };
        v.empty.setStringValue(&NSString::from_str(text));
        // Another app has the shortcut when macOS refused it.
        let begins = text == tr().nothing_yet && !app().shortcut_refused();
        v.then.setHidden(!begins);
        if begins {
            let keys = system::describe(app().settings().hotkey);
            v.then.setStringValue(&NSString::from_str(&(tr().then_press)(&keys)));
        }
        let offers = self.offers_import();
        if offers || v.import.get().is_some() {
            self.import_button().setHidden(!offers);
        }
        self.lay_empty();
    }

    /// Made only for those who have something to import.
    fn import_button(&self) -> &FilterButton {
        use NSAutoresizingMaskOptions as Follow;
        self.ivars().import.get_or_init(|| {
            let import = FilterButton::new(self.mtm(), tr().import_from_maccy, false, self, sel!(importFromMaccy:));
            // It chooses nothing, and does not stay down.
            import.setButtonType(NSButtonType::MomentaryPushIn);
            import.setRefusesFirstResponder(true);
            import.sizeToFit();
            import.setAutoresizingMask(Follow::ViewMinXMargin | Follow::ViewMaxXMargin);
            self.ivars().column.addSubview(&import);
            import
        })
    }

    /// Made for the first notice that has it. Its title and its action come with each one.
    fn undo_button(&self) -> &NSButton {
        self.ivars().notice_button.get_or_init(|| {
            // SAFETY: the action exists on this class.
            let button = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &NSString::from_str(tr().undo),
                    Some(self),
                    Some(sel!(undoLast:)),
                    self.mtm(),
                )
            };
            button.setBezelStyle(NSBezelStyle::AccessoryBarAction);
            button.setControlSize(NSControlSize::Small);
            button.setFont(Some(&NSFont::systemFontOfSize(11.0)));
            button.setRefusesFirstResponder(true);
            if let Some(page) = self.ivars().window.contentView() {
                // Next to the text, for whoever goes from one thing to the next.
                page.addSubview_positioned_relativeTo(&button, NSWindowOrderingMode::Above, Some(&self.ivars().hint));
            }
            button
        })
    }

    pub fn is_empty(&self) -> bool {
        self.ivars().entries.borrow().is_empty()
    }

    /// The history is empty, and nothing is coming.
    fn has_nothing(&self) -> bool {
        let v = self.ivars();
        let begins = self.is_empty() && v.readable.get() && v.filter.get() == 0;
        begins && v.search.stringValue().is_empty() && !app().imports().is_running()
    }

    /// The history is empty, and there is one to begin with.
    fn offers_import(&self) -> bool {
        self.has_nothing() && !app().paused() && maccy::is_there()
    }

    /// Puts what is shown of the column in the middle of it.
    fn lay_empty(&self) {
        let column = &self.ivars().column;
        let room = column.bounds().size;
        let shown: Vec<_> = column.subviews().iter().filter(|line| !line.isHidden()).collect();
        // A button has its own size, and more room above it.
        let button = |line: &NSView| line.downcast_ref::<FilterButton>().map(|b| b.frame().size.width);
        let high = |line: &NSView| match button(line) {
            Some(_) => Sizes::FILTER_HEIGHT,
            None => line.intrinsicContentSize().height,
        };
        let gap = |line: &NSView| if button(line).is_some() { 2.0 * EMPTY_GAP } else { EMPTY_GAP };
        let all = shown.iter().map(|line| high(line) + gap(line)).sum::<f64>() - EMPTY_GAP;
        let mut top = ((room.height + all) / 2.0).round() + EMPTY_GAP;
        for line in shown {
            top -= gap(&line) + high(&line);
            let wide = button(&line).unwrap_or(room.width);
            line.setFrame(rect(((room.width - wide) / 2.0).round(), top, wide, high(&line)));
        }
    }

    /// Gives the width that a notice would like.
    pub fn update_footer(&self) -> f64 {
        if let Some(b) = self.ivars().pause.get() {
            let paused = app().paused();
            let (name, tip) = if paused { ("play.circle.fill", tr().resume) } else { ("pause.circle", tr().pause) };
            b.setImage(views::symbol(name, tip).as_deref());
            b.setToolTip(Some(&NSString::from_str(tip)));
            // To resume, a press is enough.
            says_it_has_a_menu(b, !paused);
            b.set_active(paused);
        }
        self.write_footer(self.about())
    }

    /// Only its text, which may change at every step of a key held down.
    fn write_footer(&self, about: About) -> f64 {
        let v = self.ivars();
        let text = app().paused_text();
        let brief = v.brief.borrow().clone();
        let notice = brief.or_else(|| v.notice.borrow().as_ref().map(|n| n.text.clone()));
        // What is broken comes before what is only going on.
        let fault = || app().troubles().fault().map(Trouble::text);
        v.about.set(about);
        let name = || (about == About::Name).then(|| about.keys());
        let said = notice.or_else(name).or_else(fault).or_else(|| app().still_to_paste());
        // Once is enough.
        let said = said.or(text.filter(|_| about != About::Paused));
        let keys = about.keys();
        let hint = said.as_deref().unwrap_or(&keys);
        v.hint.setStringValue(&NSString::from_str(hint));
        // For VoiceOver an empty one would still be something.
        v.hint.setHidden(hint.is_empty());
        // The keys are as gray as the others in the list. What happens stands out more.
        let color = if hint == keys { views::small_text() } else { views::soft_text() };
        v.hint.setTextColor(Some(&color));
        self.lay_notice()
    }

    /// It asks the history about each selected clip: once is enough.
    fn about(&self) -> About {
        if self.ivars().naming.borrow().is_some() {
            return About::Name;
        }
        match self.chosen()[..] {
            [] if self.would_unfold() => About::Title,
            [] if self.offers_import() => About::Import,
            [] if self.has_nothing() && app().paused() => About::Paused,
            [] if self.first().is_none() => About::Nothing,
            [] => About::List,
            [id] => About::Clip(self.traits(id)),
            ref several => {
                let sum = app().sum(several);
                match sum.together(MAX_BYTES as u64) {
                    Together::Text | Together::Files => About::Together,
                    Together::Mixed | Together::TooLarge => About::Apart(sum.all_pinned()),
                }
            }
        }
    }

    fn traits(&self, id: i64) -> Traits {
        let known = &self.ivars().traits;
        if let Some((_, traits)) = known.get().filter(|(of, _)| *of == id) {
            return traits;
        }
        #[cfg(feature = "self-test")]
        crate::selftest::TRAITS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let clip = app().store().clip(id).ok().flatten();
        let traits = Traits {
            pinned: clip.as_ref().is_some_and(|c| c.pinned),
            formatted: clip.as_ref().is_some_and(|c| app().has_format(c)),
            hidden: clip.is_some_and(|c| c.hidden.is_some()),
        };
        known.set(Some((id, traits)));
        traits
    }

    /// After a change of the list or of the selection, writes the keys that do something now.
    fn show_keys(&self) {
        let v = self.ivars();
        let about = self.about();
        if about != v.about.get() {
            self.write_footer(about);
        }
        // The others have a number, whatever is selected.
        let first = v.entries.borrow().iter().position(|e| e.clip().is_some());
        let view = first.and_then(|r| v.table.viewAtColumn_row_makeIfNecessary(0, r as NSInteger, false));
        if let Some(cell) = view.and_then(|c| c.downcast::<ClipCell>().ok()) {
            cell.set_next(self.nothing_selected());
        }
    }

    /// Says something in the footer until the user does something else or the panel closes.
    /// `button` is a title and an action of this class. Gives the width it would like.
    pub fn show_notice(&self, text: &str, button: (&'static str, Sel)) -> f64 {
        self.ivars().brief.take();
        self.ivars().notice.replace(Some(Notice { text: text.into(), button }));
        self.update_footer()
    }

    /// Says for a few seconds that something was not done: there is nothing to press. A
    /// notice with a button comes back afterwards.
    pub fn show_passing(&self, text: &str) {
        self.ivars().brief.replace(Some(text.into()));
        self.update_footer();
        self.soon(sel!(endPassing:), passing());
    }

    fn end_passing(&self) {
        if self.ivars().brief.take().is_some() {
            self.update_footer();
        }
    }

    /// This is not true any more, if it is what the footer says.
    pub fn stop_saying(&self, text: &str) {
        if self.ivars().brief.borrow().as_deref() == Some(text) {
            self.end_passing();
        }
    }

    /// What can be undone is not the same any more, or there is nothing left. If the notice
    /// is still there it says so. What was not done has nothing to do with it.
    pub fn correct_notice(&self, text: Option<String>) {
        let Some(notice) = self.ivars().notice.take() else { return };
        self.ivars().notice.replace(text.map(|text| Notice { text, ..notice }));
        self.update_footer();
    }

    pub fn end_notice(&self) {
        let v = self.ivars();
        let (brief, notice) = (v.brief.take(), v.notice.take());
        if brief.is_some() || notice.is_some() {
            self.update_footer();
        }
    }

    /// Any click ends a notice, except the one on its button.
    fn click_elsewhere(&self, event: &NSEvent) {
        let on_it = self.ivars().notice_button.get().is_some_and(|b| {
            !b.isHidden() && b.mouse_inRect(b.convertPoint_fromView(event.locationInWindow(), None), b.bounds())
        });
        if !on_it {
            self.end_notice();
        }
    }

    /// Puts the button of the notice right after its text, which is cut to make room.
    /// Gives the width of both.
    fn lay_notice(&self) -> f64 {
        let v = self.ivars();
        let room = v.window.frame().size.width - BUTTONS;
        let notice = v.notice.borrow();
        let button = notice.as_ref().filter(|_| v.brief.borrow().is_none()).map(|n| n.button);
        if let Some(b) = v.notice_button.get() {
            b.setHidden(button.is_none());
        }
        let text = v.hint.cell().map_or(0.0, |c| c.cellSize().width).ceil();
        let (width, all) = match button {
            None => (room, text),
            Some((title, action)) => {
                let b = self.undo_button();
                b.setTitle(&NSString::from_str(&format!("{title}  ⌘Z")));
                // The keys are said after the notice.
                b.setAccessibilityLabel(Some(&NSString::from_str(title)));
                // SAFETY: callers pass an action of this class.
                unsafe { b.setAction(Some(action)) };
                b.sizeToFit();
                let size = b.frame().size;
                let width = text.min(room - NOTICE_GAP - size.width);
                let middle = v.hint.frame().mid().y;
                let left = FOOTER_LEFT + width + NOTICE_GAP;
                b.setFrame(rect(left, (middle - size.height / 2.0).round(), size.width, size.height));
                (width, text + NOTICE_GAP + size.width)
            }
        };
        v.hint.setFrameSize(NSSize::new(width, v.hint.frame().size.height));
        all
    }

    fn entry(&self, row: NSInteger) -> Option<Entry> {
        usize::try_from(row).ok().and_then(|r| self.ivars().entries.borrow().get(r).copied())
    }

    pub fn is_clip(&self, row: NSInteger) -> bool {
        matches!(self.entry(row), Some(Entry::Clip { .. }))
    }

    /// Whether a click on this row folds the pinned clips, or shows them.
    pub fn can_fold(&self, row: NSInteger) -> bool {
        match self.entry(row) {
            Some(Entry::Folded(..)) => true,
            Some(Entry::Header(Section::Pinned)) => self.ivars().can_fold.get(),
            _ => false,
        }
    }

    fn can_select(&self, row: NSInteger) -> bool {
        self.entry(row).is_some_and(|e| e.can_be_selected())
    }

    fn row_of(&self, id: i64) -> Option<NSInteger> {
        let entries = self.ivars().entries.borrow();
        entries.iter().position(|e| matches!(e, Entry::Clip { id: i, .. } if *i == id)).map(|r| r as NSInteger)
    }

    /// Whether a clip is in the list now, on show or further down.
    pub fn lists(&self, id: i64) -> bool {
        self.row_of(id).is_some()
    }

    /// Writes how long the hidden clips on show still have. Nothing else changes, so nothing
    /// that one is doing with the list is disturbed.
    pub fn count_down(&self) {
        let write = RcBlock::new(|view: NonNull<NSTableRowView>, _: NSInteger| {
            // SAFETY: AppKit passes a valid view.
            let cell = unsafe { view.as_ref() }.viewAtColumn(0);
            if let Some(cell) = cell.and_then(|c| c.downcast::<ClipCell>().ok()) {
                cell.count_down();
            }
        });
        self.ivars().table.enumerateAvailableRowViewsUsingBlock(&write);
        let preview = self.ivars().preview.borrow().clone();
        if let Some(p) = preview {
            p.count_down();
        }
    }

    /// The selected clip, when it is the only one.
    pub fn selected(&self) -> Option<i64> {
        match self.ivars().chosen.borrow()[..] {
            [] => self.entry(self.ivars().table.selectedRow())?.clip(),
            [id] => Some(id),
            _ => None,
        }
    }

    /// All the selected clips, in the order they were chosen.
    pub fn chosen(&self) -> Vec<i64> {
        let chosen = self.ivars().chosen.borrow().clone();
        if chosen.is_empty() { self.selected().into_iter().collect() } else { chosen }
    }

    /// The title of the folded clips is selected, and no clip.
    fn is_on_title(&self) -> bool {
        let v = self.ivars();
        v.chosen.borrow().is_empty() && matches!(self.entry(v.table.selectedRow()), Some(Entry::Folded(..)))
    }

    fn nothing_selected(&self) -> bool {
        self.chosen().is_empty() && !self.is_on_title()
    }

    /// Return is for the title of the folded clips: it is selected, or there is no clip that
    /// Return could use.
    fn would_unfold(&self) -> bool {
        let folded = || matches!(self.entry(0), Some(Entry::Folded(..)));
        self.is_on_title() || self.nothing_selected() && self.first().is_none() && folded()
    }

    fn cell(&self, row: NSInteger) -> Option<Retained<NSView>> {
        let mtm = self.mtm();
        let v = self.ivars();
        let width = v.table.frame().size.width;
        match self.entry(row)? {
            Entry::Folded(s, clips) => Some(Retained::into_super(Retained::into_super(FoldTitle::new(
                mtm,
                s.title(),
                &v.sizes,
                width,
                row == 0,
                Some(clips),
            )))),
            Entry::Header(s) if self.can_fold(row) => Some(Retained::into_super(Retained::into_super(FoldTitle::new(
                mtm,
                s.title(),
                &v.sizes,
                width,
                row == 0,
                None,
            )))),
            Entry::Header(s) => Some(views::section_title(mtm, s.title(), &v.sizes, width, row == 0)),
            Entry::Clip { id, nth } => {
                // SAFETY: only ClipCells are created with this identifier.
                let reused = unsafe { v.table.makeViewWithIdentifier_owner(ns_string!("clip"), None) };
                let cell = reused.and_then(|c| c.downcast::<ClipCell>().ok()).unwrap_or_else(|| {
                    let c = ClipCell::new(mtm, v.sizes);
                    c.setIdentifier(Some(ns_string!("clip")));
                    c
                });
                self.fill(&cell, id, nth).then(|| Retained::into_super(Retained::into_super(cell)))
            }
        }
    }

    /// Shows a clip in a row, whatever was there. False if it cannot be read.
    fn fill(&self, cell: &ClipCell, id: i64, nth: u32) -> bool {
        let v = self.ivars();
        let Some(clip) = app().store().clip(id).ok().flatten() else {
            cell.empty();
            return false;
        };
        let of = (!cell.shows(&clip)).then(|| icon_of(&clip));
        let front = of.as_ref().map(|of| {
            let thumb = || {
                let made = v.thumbs.borrow_mut().take(id);
                let own = || views::square_pixels(&app().store().thumbnail(id).ok().flatten()?, v.sizes.tile);
                views::from_pixels(&made.or_else(own)?, v.sizes.tile)
            };
            let thumb = if clip.kind == Kind::Image { thumb() } else { None };
            thumb.map_or_else(|| Front::of(&clip, self.icon(of)), Front::Picture)
        });
        let has_icon = matches!(front, Some(Front::Icon(_) | Front::Symbol(_)))
            && clip.hidden.is_none()
            && views::clip_color(&clip).is_none();
        let missing = has_icon.then(|| Front::missing(&clip));
        let nth = (nth <= 9).then_some(nth as usize);
        cell.show(v.table.frame().size.width, clip, front, &v.words.borrow(), system::now());
        if of.is_some() {
            cell.set_icon_of(of.zip(missing));
        }
        cell.set_nth(nth);
        cell.set_order(self.order(id));
        cell.set_next(nth == Some(1) && self.nothing_selected());
        true
    }

    fn icon(&self, of: &IconOf) -> Option<Retained<NSImage>> {
        let sizes = &self.ivars().sizes;
        let load = || {
            let kind = match of {
                IconOf::App(id) => return icons::of_app(id, sizes, system::now()),
                IconOf::File(kind) => kind,
            };
            // By type, not by path: looking at the file could make macOS ask for
            // access to the user's folders.
            #[allow(deprecated)]
            let icon = NSWorkspace::sharedWorkspace().iconForFileType(&NSString::from_str(kind));
            sizes.icon(&icon, views::FILE)
        };
        // As the window looks, and not as whatever macOS was drawing before.
        let look = self.ivars().window.effectiveAppearance();
        let draw = || {
            let icon = RefCell::new(None);
            look.performAsCurrentDrawingAppearance(&StackBlock::new(|| _ = icon.replace(load())));
            icon.take()
        };
        let key = format!("{} {of:?}", look.name());
        self.ivars().icons.borrow_mut().entry(key).or_insert_with(draw).clone()
    }

    /// With several clips, macOS asks their rows one after the other, from the top. They
    /// give what the clips are together, in the order they were chosen.
    fn drag_first(&self, row: NSInteger) -> Option<Writer> {
        let v = self.ivars();
        let chosen = v.chosen.borrow().clone();
        let together = chosen.len() > 1 && chosen.contains(&self.entry(row)?.clip()?);
        if !together {
            v.also_dragged.replace(self.dragged(row).into());
        } else if row == v.table.selectedRowIndexes().firstIndex() as NSInteger {
            v.also_dragged.replace(self.dragged_together(&chosen).into());
        }
        let next = v.also_dragged.borrow_mut().pop_front();
        next.or_else(|| self.place_only(row).filter(|_| !together))
    }

    /// Formatted text may come with no plain one. It cannot leave the panel, but if it
    /// is pinned it still has a place.
    fn place_only(&self, row: NSInteger) -> Option<Writer> {
        let row = usize::try_from(row).ok()?;
        if !pinned(&self.ivars().entries.borrow()).contains(&row) {
            return None;
        }
        let item = NSPasteboardItem::new();
        item.setData_forType(&NSData::new(), ns_string!(PLACE_ONLY));
        Some(ProtocolObject::from_retained(item))
    }

    fn drag_others(&self, board: &NSPasteboard) {
        let others = Vec::from(self.ivars().also_dragged.take());
        if !others.is_empty() {
            board.writeObjects(&NSArray::from_retained_slice(&others));
        }
    }

    /// What another app receives: every file or picture of the clip, or its text.
    fn dragged(&self, row: NSInteger) -> Vec<Writer> {
        let Some(Entry::Clip { id, .. }) = self.entry(row) else { return Vec::new() };
        let kind = app().store().clip(id).ok().flatten().map(|c| c.kind);
        let url = |u: Retained<NSURL>| -> Writer { ProtocolObject::from_retained(u) };
        match kind {
            Some(Kind::Image) => {
                let files = app().image_files(id, 0);
                files
                    .iter()
                    .filter_map(|f| Some(url(NSURL::fileURLWithPath(&NSString::from_str(f.to_str()?)))))
                    .collect()
            }
            Some(Kind::File) => {
                let reps = app().store().representations(id).unwrap_or_default();
                let files = reps.iter().filter(|r| r.uti == copylatch_core::uti::FILE_URL);
                let files = files.filter_map(|r| std::str::from_utf8(&r.data).ok());
                files.filter_map(|f| NSURL::URLWithString(&NSString::from_str(f))).map(url).collect()
            }
            Some(Kind::Text | Kind::Link) => {
                let text = app().store().text(id, 10_000_000).ok().flatten();
                text.map(|t| ProtocolObject::from_retained(NSString::from_str(&t))).into_iter().collect()
            }
            None => Vec::new(),
        }
    }

    /// The same for several clips, or nothing if they do not go together.
    fn dragged_together(&self, chosen: &[i64]) -> Vec<Writer> {
        let reps = app().together(chosen).unwrap_or_default();
        let files = reps.iter().any(|r| r.uti == uti::FILE_URL);
        let wanted = reps.iter().filter(|r| !files || r.uti == uti::FILE_URL);
        let texts = wanted.filter_map(|r| std::str::from_utf8(&r.data).ok()).map(NSString::from_str);
        if files {
            texts.filter_map(|t| NSURL::URLWithString(&t)).map(ProtocolObject::from_retained).collect()
        } else {
            texts.map(ProtocolObject::from_retained).collect()
        }
    }

    // MARK: Several clips

    /// A click with ⌘ adds a clip to the chosen ones, or takes it away. Once there are
    /// some, one with ⇧ adds all those up to there. False for the other clicks, which are
    /// not for this.
    pub fn pick(&self, row: NSInteger, flags: NSEventModifierFlags) -> bool {
        let clip = self.entry(row).and_then(|e| e.clip());
        let flags = self.not_held(flags);
        let picks = flags.contains(NSEventModifierFlags::Command) && !flags.contains(NSEventModifierFlags::Control);
        let stretches = !picks && flags.contains(NSEventModifierFlags::Shift);
        if clip.is_some() && stretches && !self.ivars().chosen.borrow().is_empty() {
            let more = stretched(&self.ivars().entries.borrow(), &self.chosen(), row as usize);
            if let Some(more) = more {
                self.set_chosen(more);
                self.say_chosen();
            }
            return true;
        }
        let Some(id) = clip.filter(|_| picks) else { return false };
        self.stop_naming(true);
        // Selected by the mouse that came to click it, it has not been chosen yet.
        let already = self.order(id).is_some();
        let mut chosen = self.chosen();
        chosen.retain(|c| *c != id);
        if !already {
            chosen.push(id);
        }
        // Without any it is selected as before, because the mouse is on it.
        if chosen.is_empty() {
            self.let_go()
        } else {
            self.set_chosen(chosen)
        }
        self.say_chosen();
        true
    }

    /// Chooses one more clip, above or below the last one, or goes back.
    pub fn extend(&self, down: bool) {
        let chosen = self.chosen();
        if chosen.is_empty() {
            return self.step_among(if down { 1 } else { -1 }, |e| e.clip().is_some());
        }
        self.ignore_mouse();
        let more = extended(&self.ivars().entries.borrow(), &chosen, down);
        let Some(more) = more else { return };
        let row = more.last().and_then(|id| self.row_of(*id));
        self.set_chosen(more);
        if let Some(row) = row {
            self.bring_in_sight(row);
        }
        self.say_chosen();
    }

    fn set_chosen(&self, chosen: Vec<i64>) {
        self.put_chosen(chosen);
        self.schedule_preview(self.rest());
    }

    fn put_chosen(&self, chosen: Vec<i64>) {
        let v = self.ivars();
        let rows = NSMutableIndexSet::new();
        let wanted: HashSet<i64> = chosen.iter().copied().collect();
        for (row, e) in v.entries.borrow().iter().enumerate() {
            if e.clip().is_some_and(|id| wanted.contains(&id)) {
                rows.addIndex(row);
            }
        }
        v.chosen.replace(chosen);
        v.found.set(false);
        v.table.selectRowIndexes_byExtendingSelection(&rows, false);
        self.number_rows();
        self.show_keys();
    }

    /// From here on there is only one selected clip again, or none.
    fn let_go(&self) {
        if !self.ivars().chosen.take().is_empty() {
            self.number_rows();
        }
    }

    /// The place of a clip among the chosen ones, from 1.
    fn order(&self, id: i64) -> Option<usize> {
        self.ivars().chosen.borrow().iter().position(|c| *c == id).map(|i| i + 1)
    }

    /// Writes their place in the list, or the order, on the rows that are there. The others
    /// get it when they come.
    fn number_rows(&self) {
        let number = RcBlock::new(|view: NonNull<NSTableRowView>, row: NSInteger| {
            // SAFETY: AppKit passes a valid view.
            let view = unsafe { view.as_ref() };
            // One that has moved may still believe that what it left is around it.
            let selected = |row: NSInteger| row >= 0 && self.ivars().table.isRowSelected(row);
            if view.isPreviousRowSelected() != selected(row - 1) {
                view.setPreviousRowSelected(selected(row - 1));
            }
            if view.isNextRowSelected() != selected(row + 1) {
                view.setNextRowSelected(selected(row + 1));
            }
            let cell = view.viewAtColumn(0);
            if let Some(Entry::Folded(_, clips)) = self.entry(row)
                && let Some(title) = cell.as_ref().and_then(|c| c.downcast_ref::<FoldTitle>())
            {
                title.set_hidden_clips(Some(clips));
            }
            let cell = cell.and_then(|c| c.downcast::<ClipCell>().ok());
            if let (Some(cell), Some(Entry::Clip { id, nth })) = (cell, self.entry(row)) {
                cell.set_nth((nth <= 9).then_some(nth as usize));
                cell.set_order(self.order(id));
                // The first one, until another takes its place, is what Return would use.
                cell.set_next(nth == 1 && self.nothing_selected());
            }
        });
        self.ivars().table.enumerateAvailableRowViewsUsingBlock(&number);
    }

    fn pin(&self, by: Option<&AnyObject>) {
        let chosen = self.meant(by);
        if !chosen.is_empty() {
            app().toggle_pin(&chosen);
        }
    }

    /// One clip or several, at once: they can come back until the panel closes.
    fn delete(&self, by: Option<&AnyObject>) {
        let chosen = self.meant(by);
        if !chosen.is_empty() && (given(by).is_some() || !self.just_landed(&chosen)) {
            self.settle_text();
            app().delete(&chosen);
        }
    }

    // MARK: Undo

    /// What is typed from here on comes after what was just done, or undone.
    pub fn settle_text(&self) {
        let v = self.ivars();
        v.typed.replace(v.search.stringValue().to_string());
        if let Some(e) = views::writer(&v.search) {
            // Or the letters before and after would go away together.
            e.breakUndoCoalescing();
        }
    }

    /// ⌘Z takes back the last thing done, whether to the text of the search or to clips.
    fn undo(&self) {
        let v = self.ivars();
        let editor = views::writer(&v.search).filter(|e| e.undoManager().is_some_and(|u| u.canUndo()));
        let edited = *v.typed.borrow() != v.search.stringValue().to_string();
        match editor.filter(|_| edited || !app().can_undo()) {
            Some(e) => {
                views::edit_key(&e, "z", false);
                // Nobody is told about this change of the text.
                self.search();
            }
            None => self.take_back(),
        }
    }

    /// The last thing done to clips, whatever was typed. It is what the notice is about.
    fn take_back(&self) {
        self.end_notice();
        self.ignore_mouse();
        app().undo();
        self.settle_text();
    }

    /// Lists again clips that were deleted, and selects them. A search or a filter that
    /// would hide them goes away, and so does the fold they are in.
    pub fn bring_back(&self, ids: &[i64]) {
        let v = self.ivars();
        self.forget_results();
        self.catch_up();
        let before = self.load();
        let hidden = || ids.iter().any(|id| self.row_of(*id).is_none());
        if hidden() {
            v.search.setStringValue(ns_string!(""));
            v.filter.set(0);
            self.mark_filter();
            self.refill();
            if hidden() && app().folds_pinned() {
                app().fold_pinned(false);
                self.refill();
            }
        } else {
            let rows: Vec<NSInteger> = ids.iter().filter_map(|id| self.row_of(*id)).collect();
            self.move_rows(before, Change::Done, None, &rows);
        }
        match ids {
            [id] => {
                if let Some(row) = self.row_of(*id) {
                    self.show_row(row);
                }
            }
            _ => {
                self.set_chosen(ids.to_vec());
                // The first one is the one to see, if they are far from each other.
                let rows = [ids.last(), ids.first()].into_iter().flatten().filter_map(|id| self.row_of(*id));
                rows.for_each(|row| self.bring_in_sight(row));
            }
        }
    }

    // MARK: Folding the pinned clips

    /// Leaves only their title, or lists them again. At once, as all that a key does to the
    /// list.
    fn set_folded(&self, on: bool) {
        self.stop_naming(true);
        app().fold_pinned(on);
        self.reload();
    }

    /// With the keyboard: from a pinned clip to the title.
    fn fold(&self) {
        self.set_folded(true);
        self.show_row(0);
        self.say_selected();
    }

    /// From the title to the first of its clips.
    fn unfold(&self) {
        self.set_folded(false);
        self.show_row(1);
        voice::say(|| {
            self.forget_results();
            [Some(tr().did_open.into()), self.selected_words()].into_iter().flatten().collect::<Vec<_>>().join(". ")
        });
    }

    /// With the mouse, which is on the title. No clip is under it, so none gets selected.
    pub fn turn_title(&self) {
        let fold = !app().folds_pinned();
        self.set_folded(fold);
        // Clips chosen one by one stay, if they are still there.
        if fold && self.ivars().chosen.borrow().is_empty() {
            self.show_row(0);
        }
    }

    /// The same as with the keyboard, but only after VoiceOver has got its answer.
    pub fn press_title(&self) {
        self.soon(sel!(turnTitle:), 0.0);
    }

    /// What VoiceOver says of the title: how many clips it has, and whether they are listed.
    pub fn title_words(&self) -> String {
        let entries = self.ivars().entries.borrow();
        let (clips, state) = match entries.first() {
            Some(Entry::Folded(_, clips)) => (u64::from(*clips), tr().is_folded),
            _ => (pinned(&entries).len() as u64, tr().is_open),
        };
        format!("{}, {}, {state}", tr().pinned, (tr().found)(clips))
    }

    // MARK: Order of the pinned clips

    /// A row leaves with the mouse. Several clips together only go to other apps.
    fn take(&self, row: NSInteger) {
        let clip = self.entry(row).and_then(|e| e.clip());
        let chosen = self.ivars().chosen.borrow();
        let together = |id: &i64| chosen.len() > 1 && chosen.contains(id);
        let clip = clip.filter(|id| !together(id));
        self.ivars().in_hand.set(clip);
        self.ivars().landing_on.set(clip);
    }

    /// The finger feels each new place that the clip in hand finds, going from one to
    /// another: not when it comes back over the list, nor to where it was.
    fn feel(&self, landing: Option<(i64, i64)>) {
        let before = self.ivars().landing_on.replace(landing.map(|(_, to)| to));
        if let (Some(before), Some((id, to))) = (before, landing)
            && to != before
            && to != id
        {
            app().tap();
        }
    }

    /// The clip in hand has left the list.
    pub fn drag_left(&self) {
        self.ivars().landing_on.set(None);
    }

    /// The clip being dragged and where it goes if it is dropped there, as in `place`.
    fn landing(&self, row: NSInteger, how: NSTableViewDropOperation) -> Option<(i64, usize, i64)> {
        let id = self.ivars().in_hand.get()?;
        let on = how == NSTableViewDropOperation::On;
        let (gap, to) = place(&self.ivars().entries.borrow(), id, usize::try_from(row).ok()?, on)?;
        Some((id, gap, to))
    }

    /// Moves the selected clip to the place of the one above or below, if both are pinned.
    fn nudge(&self, by: isize) {
        let to = self.selected().and_then(|id| {
            let row = (self.row_of(id)? + by) as usize;
            Some((id, place(&self.ivars().entries.borrow(), id, row, true)?.1))
        });
        if let Some((id, to)) = to
            && self.move_pinned(id, to)
        {
            // Its place, which is what has changed.
            voice::say(|| {
                let place = self.row_of(id).unwrap_or_default();
                [Some(place.to_string()), voice::describe(id)].into_iter().flatten().collect::<Vec<_>>().join(". ")
            });
        }
    }

    fn move_pinned(&self, id: i64, to: i64) -> bool {
        self.ignore_mouse();
        let done = app().move_pinned(id, to);
        if let Some(row) = self.row_of(id) {
            self.show_row(row);
        }
        done
    }

    // MARK: Selection

    fn select(&self, row: NSInteger) {
        self.mark(row);
        self.ivars().table.scrollRowToVisible(row);
    }

    /// The same, wherever that row is.
    fn mark(&self, row: NSInteger) {
        self.let_go();
        self.ivars().found.set(false);
        let set = NSIndexSet::indexSetWithIndex(row as usize);
        self.ivars().table.selectRowIndexes_byExtendingSelection(&set, false);
    }

    /// The same, with the titles above it when it is the first clip.
    fn show_row(&self, row: NSInteger) {
        self.mark(row);
        self.bring_in_sight(row);
    }

    fn bring_in_sight(&self, row: NSInteger) {
        let top = with_titles(&self.ivars().entries.borrow(), row as usize) as NSInteger;
        self.ivars().table.scrollRowToVisible(row);
        if top != row {
            self.ivars().table.scrollRowToVisible(top);
        }
    }

    /// Back to the top of the list. Nothing is selected until the user points at a
    /// clip or moves to it, except for the best result of a search.
    fn start_over(&self) {
        let v = self.ivars();
        if !v.search.stringValue().is_empty() {
            return self.select_first();
        }
        self.ignore_mouse();
        self.select_none();
        v.table.scrollRowToVisible(0);
    }

    fn select_none(&self) {
        self.let_go();
        // SAFETY: a change of selection with no sender is allowed.
        unsafe { self.ivars().table.deselectAll(None) };
        self.schedule_preview(0.0);
    }

    /// The clip at the top of the list.
    fn first(&self) -> Option<i64> {
        self.ivars().entries.borrow().iter().find_map(Entry::clip)
    }

    pub fn select_first(&self) {
        self.ignore_mouse();
        self.ivars().table.scrollRowToVisible(0);
        match (0..self.ivars().entries.borrow().len() as NSInteger).find(|r| self.can_select(*r)) {
            Some(r) => self.show_row(r),
            None => self.select_none(),
        }
    }

    /// Moves by `step` rows, skipping titles. Single steps wrap around, but not those of a
    /// key held down: nobody could stop at the end. With nothing selected they start from
    /// either end, and with several clips from the last one.
    pub fn step(&self, step: isize) {
        self.step_among(step, Entry::can_be_selected);
    }

    /// The same, but it stops only on some of the rows.
    fn step_among(&self, step: isize, stops: impl Fn(&Entry) -> bool) {
        let v = self.ivars();
        let rows =
            v.entries.borrow().iter().enumerate().filter(|(_, e)| stops(e)).map(|(r, _)| r as NSInteger).collect();
        let rows: Vec<NSInteger> = rows;
        if rows.is_empty() {
            return;
        }
        self.ignore_mouse();
        let held = v.by.get() == By::HeldKey;
        let several = v.chosen.borrow().last().and_then(|id| self.row_of(*id));
        let row = several.unwrap_or_else(|| v.table.selectedRow());
        let len = rows.len() as isize;
        let outside = if step == -1 { len } else { -1 };
        let at = rows.iter().position(|r| *r == row).map_or(outside, |p| p as isize);
        let wraps = step.abs() == 1 && !held;
        let next = if wraps { (at + step).rem_euclid(len) } else { at.saturating_add(step).clamp(0, len - 1) };
        if held && next == at && several.is_none() {
            // Already there, and already said.
            return;
        }
        if next == 0 {
            v.table.scrollRowToVisible(0);
            self.show_row(rows[0])
        } else {
            self.select(rows[next as usize])
        }
        self.say_selected();
    }

    /// How long the preview waits. Whoever goes from clip to clip with a key wants to see
    /// each one. The mouse and a key held down also cross those nobody wants.
    fn rest(&self) -> f64 {
        let v = self.ivars();
        if v.by.get() == By::Key && v.preview.borrow().is_some() { 0.0 } else { REST }
    }

    // MARK: Mouse

    /// From here on the mouse counts once it moves by more than a bump: a list that opens
    /// or scrolls under it, or a preview that comes there, means nothing.
    fn ignore_mouse(&self) {
        let v = self.ivars();
        v.resting.set(Some(self.mouse()));
        v.trail.set(None);
        self.forget_stop();
        let wheel = v.wheel.get();
        let ignored = wheel.last.is_some_and(|t| t.elapsed().as_secs_f64() < SAME_TURN);
        v.wheel.set(Wheel { turned: 0.0, ignored, ..wheel });
        self.point_at(None);
    }

    fn mouse_counts(&self) -> bool {
        let v = self.ivars();
        if v.naming.borrow().is_some() {
            return false;
        }
        let (from, now) = (v.resting.get(), self.mouse());
        if from.is_some_and(|from| distance(from, now) <= SLIP) {
            return false;
        }
        v.resting.set(None);
        if let Some(from) = from {
            v.trail.set(Some(Trail { from, later: now, last: now, time: uptime() }));
        }
        true
    }

    /// Where the mouse is on the screen.
    fn mouse(&self) -> NSPoint {
        #[cfg(feature = "self-test")]
        if !app().live() {
            return self.ivars().mouse.get();
        }
        NSEvent::mouseLocation()
    }

    /// The mouse is on a row, or on none.
    pub fn hover(&self, row: NSInteger) {
        // Whoever runs the tests may move it over the panel.
        if app().live() && self.mouse_counts() {
            self.point_at_row(row);
        }
    }

    fn hover_preview(&self, event: Option<&NSEvent>) {
        if app().live() && self.mouse_counts() {
            self.ivars().trail.set(None);
            self.point_at_preview(event.map(|e| e.locationInWindow()));
        }
    }

    pub fn point_at_row(&self, row: NSInteger) {
        let v = self.ivars();
        // The mouse only has to be bumped, and letting go would use another clip.
        if v.held.get().is_some_and(|h| h.choosing) {
            return;
        }
        let from = self.follow_mouse(row);
        // Chosen clips stay: the mouse is only on its way to the next one.
        let follows = v.chosen.borrow().is_empty();
        if follows && from.is_some_and(|from| self.heads_for_preview(from, row)) {
            // Asked again at every move, so it only comes when the mouse stops.
            v.passing.set(true);
            return self.soon(sel!(mouseStopped:), STOPPED_AFTER);
        }
        self.forget_stop();
        self.point_at(self.entry(row).and_then(|e| e.clip()));
        if follows && self.can_select(row) {
            v.found.set(false);
            if row != v.table.selectedRow() {
                let set = NSIndexSet::indexSetWithIndex(row as usize);
                v.table.selectRowIndexes_byExtendingSelection(&set, false);
            }
        }
    }

    /// Takes note of where the mouse is, and gives where it was a moment ago. Outside the
    /// list it starts again, and after a pause from where it stood still.
    fn follow_mouse(&self, row: NSInteger) -> Option<NSPoint> {
        let (trail, now, time) = (&self.ivars().trail, self.mouse(), uptime());
        if row < 0 {
            trail.set(None);
            return None;
        }
        let mut t = trail.get().unwrap_or(Trail { from: now, later: now, last: now, time });
        if time - t.time > STOPPED_AFTER {
            (t.from, t.later) = (t.last, t.last);
        }
        let from = t.from;
        if distance(t.later, now) >= STRIDE {
            (t.from, t.later) = (t.later, now);
        }
        trail.set(Some(Trail { last: now, time, ..t }));
        Some(from)
    }

    /// Going to the buttons of the preview, the mouse crosses other clips. If it selected
    /// them, those buttons would be about another clip.
    fn heads_for_preview(&self, from: NSPoint, row: NSInteger) -> bool {
        let v = self.ivars();
        let selected = v.table.selectedRow();
        let preview = v.preview.borrow().as_ref().map(|p| p.window().frame());
        selected >= 0 && row != selected && preview.is_some_and(|window| heads_for(window, from, self.mouse()))
    }

    fn forget_stop(&self) {
        self.ivars().passing.set(false);
        // SAFETY: cancels only a request made by this object.
        unsafe {
            NSObject::cancelPreviousPerformRequestsWithTarget_selector_object(self, sel!(mouseStopped:), None);
        }
    }

    fn row_under_mouse(&self) -> NSInteger {
        self.row_at(self.ivars().window.convertPointFromScreen(self.mouse()))
    }

    /// The row at a point of the window, if that part of the list is on show.
    fn row_at(&self, point: NSPoint) -> NSInteger {
        let table = &self.ivars().table;
        let at = table.convertPoint_fromView(point, None);
        if table.mouse_inRect(at, table.visibleRect()) { table.rowAtPoint(at) } else { -1 }
    }

    /// The wheel counts like the mouse, after as many points. Where the list goes by
    /// itself, after a flick, a key that came meanwhile wins until the next turn.
    fn turned(&self) {
        let v = self.ivars();
        // With a button down it is the scroll bar, or a clip on its way.
        if v.naming.borrow().is_some() || app().live() && NSEvent::pressedMouseButtons() != 0 {
            return;
        }
        let wheel = v.wheel.get();
        let same = wheel.last.is_some_and(|t| t.elapsed().as_secs_f64() < SAME_TURN);
        let ignored = wheel.ignored && same;
        let turned = if ignored { 0.0 } else { wheel.turned + wheel.step.abs() };
        v.wheel.set(Wheel { turned, ignored, step: 0.0, last: Some(Instant::now()), ..wheel });
        if ignored || v.resting.get().is_some() && turned <= SLIP {
            return;
        }
        v.resting.set(None);
        self.land();
    }

    /// A click says that the mouse was not on its way to anything else. It is about the clip
    /// where it happened: by now the mouse may be somewhere else.
    fn arrive(&self, click: &NSEvent) {
        let v = self.ivars();
        v.landed.set(None);
        if v.passing.get() {
            v.trail.set(None);
            self.point_at_row(self.row_at(click.locationInWindow()));
        }
    }

    /// Points at the row that is now under a mouse that stands still.
    fn land(&self) {
        let v = self.ivars();
        v.trail.set(None);
        let before = v.table.selectedRow();
        self.point_at_row(self.row_under_mouse());
        if let Some(id) = self.selected().filter(|_| v.table.selectedRow() != before) {
            v.landed.set(Some((id, uptime())));
        }
    }

    /// Whether this clip came under the mouse by itself, and nobody could have seen it yet
    /// when the key went down. On a busy Mac the key may be handled much later.
    fn just_landed(&self, chosen: &[i64]) -> bool {
        let v = self.ivars();
        let when = v.pressed.get().unwrap_or_else(uptime);
        v.landed.get().is_some_and(|(id, landed)| chosen == [id] && when - landed < SEEN_AFTER)
    }

    /// The same, on a point of the preview or outside it.
    pub fn point_at_preview(&self, at: Option<NSPoint>) {
        let preview = self.ivars().preview.borrow().clone();
        match (at, preview) {
            (Some(at), Some(p)) if p.is_on_picture(at) => self.point_at(self.selected()),
            (Some(_), _) => {}
            (None, _) => self.point_at(None),
        }
    }

    /// The picture of a clip is large only while the mouse is on it.
    pub fn point_at(&self, clip: Option<i64>) {
        if self.ivars().pointed.replace(clip) != clip {
            self.soon(sel!(resizePreview:), if clip.is_some() { REST } else { LINGER });
        }
    }

    fn resize_preview(&self) {
        let (id, preview) = (self.selected(), self.ivars().preview.borrow().clone());
        if id.zip(preview).is_some_and(|(id, p)| p.differs(id, self.points_at(id))) {
            self.update_preview();
        }
    }

    fn points_at(&self, clip: i64) -> bool {
        self.ivars().pointed.get() == Some(clip)
    }

    pub fn set_filter(&self, index: usize) {
        let v = self.ivars();
        v.filter.set(index % FILTERS.len());
        self.mark_filter();
        self.search();
        self.say_filter();
    }

    fn mark_filter(&self) {
        let v = self.ivars();
        v.chips.borrow().iter().enumerate().for_each(|(i, b)| b.turn(i == v.filter.get()));
    }

    // MARK: Names

    /// Puts a field over the title of a clip in the list, to write its name.
    fn start_naming(&self, id: i64) {
        self.name(id, None);
    }

    /// The same. `written` is a name that could not be saved, to go on with.
    fn name(&self, id: i64, written: Option<String>) {
        let v = self.ivars();
        let clip = app().store().clip(id).ok().flatten();
        // A name is written on the disk, and a hidden clip is not to leave anything there.
        let Some((clip, row)) = clip.filter(|c| c.hidden.is_none()).zip(self.row_of(id)) else { return };
        self.ignore_mouse();
        v.table.scrollRowToVisible(row);
        let line = v.table.rowViewAtRow_makeIfNecessary(row, true);
        let cell = v.table.viewAtColumn_row_makeIfNecessary(0, row, true).and_then(|c| c.downcast::<ClipCell>().ok());
        let Some((line, cell)) = line.zip(cell) else { return };
        let title = line.convertRect_fromView(cell.make_room(), Some(&cell));
        let (frame, field) = views::name_field(self.mtm(), title, &v.sizes);
        // What the clip is called without a name, which is what an empty field gives.
        field.setPlaceholderString(Some(&NSString::from_str(&views::own_title(&clip))));
        let again = written.is_some();
        field.setStringValue(&NSString::from_str(&written.or(clip.name).unwrap_or_default()));
        field.setAccessibilityLabel(Some(&NSString::from_str(tr().rename)));
        // SAFETY: the delegate is this object, which outlives its views.
        unsafe { field.setDelegate(Some(ProtocolObject::from_ref(self))) };
        line.addSubview(&frame);
        v.naming.replace(Some(Naming { clip: id, field: field.clone(), frame }));
        self.write_in(&field);
        if again {
            put_caret_at_end(&field);
        }
        self.show_keys();
    }

    /// Goes back to the list, with or without the name just written. False when
    /// nobody was writing one.
    pub fn stop_naming(&self, save: bool) -> bool {
        self.leave_name(save).is_some()
    }

    /// The same. Gives the clip, and the name if the disk refused it.
    fn leave_name(&self, save: bool) -> Option<(i64, Option<String>)> {
        let v = self.ivars();
        let Naming { clip, field, frame } = v.naming.take()?;
        // SAFETY: nobody has to hear about a field that goes away.
        unsafe { field.setDelegate(None) };
        if v.search.currentEditor().is_none() {
            self.write_in(&v.search);
            // It would select what was searched, and the next key would replace it.
            put_caret_at_end(&v.search);
        }
        // Read only now: by leaving the field, a word still being composed is final.
        let name = field.stringValue().to_string();
        let refused = (save && !app().rename(clip, &name)).then_some(name);
        frame.removeFromSuperview();
        self.ignore_mouse();
        self.reload();
        // What arrived meanwhile comes only now, and may have pushed it away.
        if let Some(row) = self.selected().and_then(|id| self.row_of(id)) {
            self.ivars().table.scrollRowToVisible(row);
        }
        Some((clip, refused))
    }

    /// Keeps the name, and says the clip with it, also if a search does not find it any more.
    /// If the disk refuses it, it stays there to try again, or to copy it.
    pub fn finish_naming(&self) -> bool {
        let Some((id, refused)) = self.leave_name(true) else { return false };
        if refused.is_some() {
            self.name(id, refused);
            return true;
        }
        voice::say(|| {
            self.forget_results();
            voice::describe(id).unwrap_or_else(|| self.results())
        });
        true
    }

    /// Handles a key while a name is being written. All that is not here goes to the
    /// field: no key does anything to the clip.
    fn naming_key(&self, event: &NSEvent, editor: Option<&NSTextView>) -> bool {
        match event.keyCode() {
            36 | 76 | 48 => self.finish_naming(),
            53 => self.stop_naming(false),
            _ if event.modifierFlags().contains(NSEventModifierFlags::Command) => {
                let shift = event.modifierFlags().contains(NSEventModifierFlags::Shift);
                editor.is_some_and(|e| views::edit_key(e, &letter(event), shift))
            }
            _ => false,
        }
    }

    // MARK: Shortcut held down

    /// The shortcut has just opened the panel, and its modifiers are still down.
    pub fn hold(&self, key: u16, modifiers: NSEventModifierFlags) {
        self.ivars().held.set(Some(Held { key, modifiers, choosing: false, up: false }));
        self.look_later();
    }

    fn look_later(&self) {
        if app().live() {
            self.soon(sel!(lookAtKeyboard:), LOOK_AFTER);
        }
    }

    /// The shortcut again. True if it was still held and moved down the list.
    pub fn press_again(&self) -> bool {
        let v = self.ivars();
        let Some(held) = v.held.get() else { return false };
        v.held.set(Some(Held { choosing: true, ..held }));
        if self.selected().is_some() {
            v.by.set(By::Key);
            // Under a folded title there is nothing to choose by letting go.
            self.step_among(1, |e| e.clip().is_some());
            v.by.set(By::Mouse);
            return true;
        }
        self.ignore_mouse();
        let row = start(&v.entries.borrow(), app().on_pasteboard());
        if let Some(row) = row {
            self.select(row as NSInteger);
            self.say_selected();
        }
        true
    }

    /// Letting go of the shortcut will only leave the panel open. Never consumes the
    /// event.
    fn stop_choosing(&self) -> bool {
        let held = &self.ivars().held;
        held.set(held.get().map(|h| Held { choosing: false, ..h }));
        false
    }

    /// Some modifiers were pressed or let go, and these are still down. True if that
    /// used a clip.
    ///
    /// It waits for all those of the shortcut: nobody lets go of two keys at once, and
    /// whoever lifts only one can still go on.
    pub fn modifiers(&self, down: NSEventModifierFlags) -> bool {
        let held = &self.ivars().held;
        let Some(before) = held.get().filter(|h| !down.intersects(h.modifiers)) else { return false };
        held.set(None);
        let clip = self.selected().filter(|_| before.choosing);
        if let Some(id) = clip {
            self.use_one(id, false);
        }
        clip.is_some()
    }

    /// Whoever is quick lets go before the panel has the keyboard, and then nobody
    /// tells it. So it also looks by itself, until the modifiers are up. That counts
    /// the second time: the news may be on its way, behind another press.
    pub fn look(&self, down: NSEventModifierFlags) {
        let held = &self.ivars().held;
        let Some(before) = held.get() else { return };
        let up = !down.intersects(before.modifiers);
        if up && before.up {
            self.modifiers(down);
            return;
        }
        held.set(Some(Held { up, ..before }));
        self.look_later();
    }

    /// Without the modifiers that are only down because of the shortcut.
    fn not_held(&self, flags: NSEventModifierFlags) -> NSEventModifierFlags {
        flags.difference(self.ivars().held.get().map_or(NSEventModifierFlags::empty(), |h| h.modifiers))
    }

    // MARK: Keyboard

    /// A key is down. After any of them the mouse has to move again, and a check that was
    /// waiting for it to stop would change the clip that the key is about.
    pub fn key_down(&self, event: &NSEvent) -> bool {
        let (by, pressed) = (&self.ivars().by, &self.ivars().pressed);
        self.ignore_mouse();
        pressed.set(Some(event.timestamp()));
        by.set(if event.isARepeat() { By::HeldKey } else { By::Key });
        let done = self.key(event);
        by.set(By::Mouse);
        pressed.set(None);
        done
    }

    /// Handles a key before the search field sees it. True when consumed.
    pub fn key(&self, event: &NSEvent) -> bool {
        let v = self.ivars();
        let code = event.keyCode();
        // A key without the modifiers: they were let go, and nobody said so.
        let held = v.held.get().filter(|h| event.modifierFlags().intersects(h.modifiers));
        // The key of the shortcut repeats while it is down, and counts once.
        if held.is_some_and(|h| h.key == code) && event.isARepeat() {
            return true;
        }
        v.held.set(held);
        self.stop_choosing();
        let name = v.naming.borrow().as_ref().map(|n| n.field.clone());
        let editor = views::writer(name.as_deref().unwrap_or(&v.search));
        // ⌫ and the forward delete of full keyboards. What is being composed is text too.
        let erases = matches!(code, 51 | 117);
        let about_text = erases && self.still_erasing_text(event);
        // Never interfere with accents and Asian input methods while composing.
        if editor.as_ref().is_some_and(|e| {
            let marked: bool = unsafe { msg_send![&**e, hasMarkedText] };
            marked
        }) {
            return false;
        }
        if name.is_some() {
            return self.naming_key(event, editor.as_deref());
        }
        let moves = matches!(code, 116 | 121 | 125 | 126);
        // Shift and Command change what these do, but not when they are down for the
        // shortcut.
        let plain = moves || matches!(code, 36 | 48 | 76);
        let flags = if plain { self.not_held(event.modifierFlags()) } else { event.modifierFlags() };
        let command = flags.contains(NSEventModifierFlags::Command);
        let shift = flags.contains(NSEventModifierFlags::Shift);
        let control = flags.contains(NSEventModifierFlags::Control);
        let option = flags.contains(NSEventModifierFlags::Option);
        let page = 8;
        // ⌫ alone, also when the modifiers of the shortcut are still down, is for clips
        // once there is no text left.
        let for_clips =
            erases && v.search.stringValue().is_empty() && system::to_carbon(self.not_held(event.modifierFlags())) == 0;
        // One press is one clip deleted or pinned, however long it is.
        if event.isARepeat() && (for_clips || command && (code == 51 || letter(event) == "p")) {
            return true;
        }
        // The arrows that fold and unfold belong to the text while there is some.
        let sideways = matches!(code, 123 | 124)
            && v.can_fold.get()
            && system::to_carbon(self.not_held(event.modifierFlags())) == 0;
        let undo = command && !shift && letter(event) == "z";
        if !undo {
            self.end_notice();
        }
        match code {
            126 if command && option => self.at_once(event.isARepeat(), |p| p.nudge(-1)),
            125 if command && option => self.at_once(event.isARepeat(), |p| p.nudge(1)),
            126 if command => {
                self.select_first();
                self.say_selected();
            }
            125 if command => self.step(isize::MAX / 2),
            126 if shift => self.extend(false),
            125 if shift => self.extend(true),
            126 => self.step(-1),
            125 => self.step(1),
            116 => self.step(-page),
            121 => self.step(page),
            // The usual keys for what a right click opens. macOS 14 leaves them to us.
            36 | 76 if control => self.show_clip_menu(),
            // Still down after it has opened a title, it would use a clip nobody has seen.
            36 | 76 if event.isARepeat() => {}
            36 | 76 if self.would_unfold() => self.unfold(),
            36 | 76 if self.offers_import() => app().imports().start(true),
            124 if sideways && self.would_unfold() => self.unfold(),
            123 if sideways && matches!(self.about(), About::Clip(clip) if clip.pinned) => self.fold(),
            36 | 76 if option => self.choose(None, |ids| app().use_in_turn(ids, shift, !command)),
            36 | 76 => self.choose(None, |ids| app().use_clips(ids, shift, !command)),
            53 => {
                let chosen = !v.chosen.borrow().is_empty();
                if held.is_none() && chosen {
                    self.select_none();
                } else if held.is_some() || v.search.stringValue().is_empty() {
                    app().close_panel();
                } else {
                    v.search.setStringValue(ns_string!(""));
                    self.search();
                }
            }
            48 => self.set_filter((v.filter.get() + if shift { FILTERS.len() - 1 } else { 1 }) % FILTERS.len()),
            51 | 117 if for_clips => {
                if !about_text {
                    self.delete(None);
                }
            }
            // Whoever is still writing means the text, as everywhere else on the Mac.
            51 if command && v.found.get() => {
                if let Some(e) = editor {
                    // SAFETY: an editing action with no sender is allowed.
                    unsafe { e.deleteToBeginningOfLine(None) };
                }
            }
            51 if command => self.delete(None),
            _ if undo => self.at_once(event.isARepeat(), Self::undo),
            _ if command || control => {
                let done = self.shortcut(&letter(event), command, editor.as_deref());
                // Control-N and Control-P move too.
                if done && !command {
                    v.held.set(held);
                }
                return done;
            }
            _ => return false,
        }
        if moves || sideways {
            v.held.set(held);
        }
        true
    }

    /// Whether this ⌫ is still about the text of the search. Whoever empties it with many
    /// presses, or a long one, does not stop at the last letter, and a mouse that is only
    /// bumped selects a clip meanwhile. So the ones that follow do nothing, until a pause.
    fn still_erasing_text(&self, event: &NSEvent) -> bool {
        let v = self.ivars();
        let now = event.timestamp();
        let goes_on = v.emptied.get().is_some_and(|last| event.isARepeat() || now - last < EMPTIED_PAUSE);
        let about_text = goes_on || !v.search.stringValue().is_empty();
        // Keys pressed before the search was emptied may arrive after.
        let last = v.emptied.get().map_or(now, |last| last.max(now));
        v.emptied.set(about_text.then_some(last));
        about_text
    }

    /// `key` was pressed with Command, or else with Control.
    fn shortcut(&self, key: &str, command: bool, editor: Option<&NSTextView>) -> bool {
        if !command {
            match key {
                "n" => self.step(1),
                "p" => self.step(-1),
                _ => return false,
            }
            return true;
        }
        let hidden = || self.selected().is_some_and(|id| self.traits(id).hidden);
        match key {
            // They would write it elsewhere.
            "r" | "s" | "o" | "e" if hidden() => app().beep(),
            "p" => self.pin(None),
            "r" => self.act(None, |id| self.start_naming(id)),
            "s" => self.act(None, |id| {
                if matches!(app().store().clip(id), Ok(Some(c)) if c.kind == Kind::Image) {
                    app().save_image(id);
                }
            }),
            "o" => self.act(None, |id| app().open_source(id)),
            "e" => self.act(None, |id| app().edit(id)),
            "n" => app().new_text(),
            "," => app().open_settings(),
            // Copies the clip, unless part of the search text is selected.
            "c" if editor.is_none_or(|e| e.selectedRange().length == 0) => {
                self.choose(None, |ids| app().use_clips(ids, false, false));
            }
            "a" | "c" | "v" | "x" => return editor.is_some_and(|e| views::edit_key(e, key, false)),
            k => match k.parse::<u32>() {
                Ok(n @ 1..=9) => {
                    let found = self.ivars().entries.borrow().iter().find_map(|e| match e {
                        Entry::Clip { id, nth } if *nth == n => Some(*id),
                        _ => None,
                    });
                    if let Some(id) = found {
                        self.use_one(id, false);
                    }
                }
                _ => return false,
            },
        }
        true
    }

    /// The clips that a command is about: those its menu, its button or VoiceOver had when it
    /// was offered, whatever has happened to the list since then, and otherwise the selected
    /// ones. It beeps if they have gone.
    fn meant(&self, by: Option<&AnyObject>) -> Vec<i64> {
        let Some(mut given) = given(by) else { return self.chosen() };
        let deleted = app().deleted();
        given.retain(|id| !deleted.contains(id) && matches!(app().store().clip(*id), Ok(Some(_))));
        if given.is_empty() {
            app().beep();
        }
        given
    }

    /// Runs `f` on the clip that is meant, or on the selected one, if it is the only one: for
    /// what makes no sense with several.
    fn act(&self, by: Option<&AnyObject>, f: impl FnOnce(i64)) {
        self.stop_naming(true);
        let one = if given(by).is_some() { self.meant(by).first().copied() } else { self.selected() };
        if let Some(id) = one {
            f(id);
        }
    }

    /// Runs `f` on all the clips that are meant, in the order they were chosen, or on the one
    /// at the top when there are none. Only to copy or paste: whatever changes a clip
    /// waits for a choice. A title that is selected is not a clip. False means that it could
    /// not.
    fn choose(&self, by: Option<&AnyObject>, f: impl FnOnce(&[i64]) -> bool) {
        let free = given(by).is_none();
        if free && self.is_on_title() {
            return;
        }
        let mut chosen = self.meant(by);
        if chosen.is_empty() && free {
            chosen.extend(self.first());
        }
        if !chosen.is_empty() {
            self.try_with(&chosen, f);
        }
    }

    /// The same as Return, for the other ways to choose a clip.
    fn use_one(&self, id: i64, plain: bool) {
        self.try_with(&[id], |ids| app().use_clips(ids, plain, true));
    }

    /// Nothing that was asked fails in silence. `f` returns whether it worked.
    fn try_with(&self, ids: &[i64], f: impl FnOnce(&[i64]) -> bool) {
        if !f(ids) {
            // It says why, but maybe it was not there yet.
            self.update_preview();
            app().beep();
        }
    }

    // MARK: Menus

    /// The menu of a button. Waits until it is closed. Its items belong to the app, so
    /// they work also when they close the panel.
    fn show_menu(&self, button: &IconButton, menu: &NSMenu) {
        let window = &self.ivars().window;
        let (Some(page), Some(screen)) = (window.contentView(), window.screen()) else { return };
        let frame = window.convertRectToScreen(button.convertRect_toView(button.bounds(), None));
        let corner = window.convertPointFromScreen(menu_corner(frame, menu.size(), screen.visibleFrame()));
        menu.popUpMenuPositioningItem_atLocation_inView(None, corner, Some(&page));
        button.look_for_mouse();
    }

    /// The same choices as in the menu of the icon, under a title.
    fn pause_menu(&self) -> Retained<NSMenu> {
        let menu = app().pause_menu();
        let title = NSMenuItem::sectionHeaderWithTitle(&NSString::from_str(tr().pause), self.mtm());
        menu.insertItem_atIndex(&title, 0);
        menu
    }

    /// The menu of the calendar, with the days to choose from.
    pub fn date_menu(&self) -> Retained<NSMenu> {
        let mtm = self.mtm();
        let menu = NSMenu::new(mtm);
        menu.addItem(&NSMenuItem::sectionHeaderWithTitle(&NSString::from_str(tr().copied), mtm));
        let days = [tr().today, tr().yesterday, tr().last_week, tr().last_month, tr().another_day];
        for (i, title) in days.iter().enumerate() {
            // SAFETY: the action exists on this class, and this object outlives its views.
            let item = unsafe {
                let item = NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(mtm),
                    &NSString::from_str(title),
                    Some(sel!(chooseDate:)),
                    ns_string!(""),
                );
                item.setTarget(Some(self));
                item
            };
            item.setTag(i as NSInteger);
            menu.addItem(&item);
        }
        menu
    }

    /// Types a date in the search, where it can be seen and changed, with room for a word
    /// after it. "Another day" is the date of today, selected to type over it.
    fn search_date(&self, index: usize) {
        let search = &self.ivars().search;
        let (date, selected) = match tr().dates.get(index) {
            Some(date) => (date.to_string(), 0),
            None => {
                let (key, today) = (tr().dates[0].split(':').next(), views::short_day(system::now()));
                (format!("{}:{today}", key.unwrap_or_default()), today.len())
            }
        };
        let typed = format!("{} ", Query::redated(&search.stringValue().to_string(), &date));
        search.setStringValue(&NSString::from_str(&typed));
        // Before the selection: it brings the keyboard back from a name being written.
        self.search();
        if let Some(e) = search.currentEditor() {
            let until = if selected > 0 { &date } else { &typed };
            e.setSelectedRange(NSRange::new(until.encode_utf16().count() - selected, selected));
        }
    }

    /// What can be done with the clip in a row.
    fn fill_menu(&self, menu: &NSMenu, row: isize) {
        menu.removeAllItems();
        let Some(Entry::Clip { id, .. }) = self.entry(row) else { return };
        // This may bring clips that were waiting, and move the row.
        self.stop_naming(true);
        let Some(row) = self.row_of(id) else { return };
        if !self.chosen().contains(&id) || self.chosen().len() < 2 {
            self.select(row);
        }
        self.add_actions_to_chosen(menu);
    }

    /// The same menu, from the keyboard: under the last selected clip, or the first one.
    fn show_clip_menu(&self) {
        if self.nothing_selected()
            && let Some(row) = self.first().and_then(|id| self.row_of(id))
        {
            self.show_row(row);
        }
        let Some(row) = self.chosen().last().and_then(|id| self.row_of(*id)) else { return };
        // What is chosen in a menu is chosen on purpose.
        self.ivars().landed.set(None);
        let menu = NSMenu::new(self.mtm());
        self.add_actions_to_chosen(&menu);
        let table = &self.ivars().table;
        let row = table.rectOfRow(row);
        let corner = NSPoint::new(row.origin.x + 10.0, row.max().y);
        menu.popUpMenuPositioningItem_atLocation_inView(None, corner, Some(table));
        self.ignore_mouse();
    }

    fn add_actions_to_chosen(&self, menu: &NSMenu) {
        match self.chosen()[..] {
            [] => {}
            [id] => self.add_actions(menu, id),
            ref several => self.add_actions_to_several(menu, several),
        }
    }

    fn add_action(&self, menu: &NSMenu, clips: &[i64], title: &str, symbol: &str, action: Sel) {
        // SAFETY: every action passed here exists on this class.
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(self.mtm()),
                &NSString::from_str(title),
                Some(action),
                ns_string!(""),
            )
        };
        // SAFETY: the menu belongs to the table, which this object outlives.
        unsafe {
            item.setTarget(Some(self));
            item.setRepresentedObject(Some(&numbers(clips)));
        }
        views::set_symbol(&item, symbol);
        views::set_keys(&item, keys_of(action));
        menu.addItem(&item);
    }

    fn add_pin(&self, menu: &NSMenu, clips: &[i64], pinned: bool) {
        let (title, symbol) = if pinned { (tr().unpin, "pin.slash") } else { (tr().pin, "pin") };
        self.add_action(menu, clips, title, symbol, sel!(pinClip:));
    }

    fn add_actions_to_several(&self, menu: &NSMenu, chosen: &[i64]) {
        let add = |title: &str, symbol, action| self.add_action(menu, chosen, title, symbol, action);
        let sum = app().sum(chosen);
        if matches!(sum.together(MAX_BYTES as u64), Together::Text | Together::Files) {
            if app().pastes() {
                add(tr().paste, "doc.on.clipboard", sel!(pasteClip:));
            }
            add(tr().copy, "doc.on.doc", sel!(copyClip:));
        }
        add(tr().one_by_one, "list.number", sel!(pasteOneByOne:));
        menu.addItem(&NSMenuItem::separatorItem(self.mtm()));
        self.add_pin(menu, chosen, sum.all_pinned());
        menu.addItem(&NSMenuItem::separatorItem(self.mtm()));
        add(&(tr().delete_clips)(chosen.len() as u64), "trash", sel!(deleteClip:));
    }

    /// Everything that can be done with a clip. VoiceOver offers it too, on its row.
    fn add_actions(&self, menu: &NSMenu, id: i64) {
        let Some(clip) = app().store().clip(id).ok().flatten() else { return };
        let add = |title: &str, symbol, action| self.add_action(menu, &[id], title, symbol, action);
        let formatted = app().has_format(&clip);
        if app().pastes() {
            add(tr().paste, "doc.on.clipboard", sel!(pasteClip:));
            if formatted {
                add(tr().paste_plain, "doc.plaintext", sel!(pastePlain:));
            }
            add(tr().copy, "doc.on.doc", sel!(copyClip:));
        } else {
            add(tr().copy, "doc.on.doc", sel!(copyClip:));
            if formatted {
                add(tr().copy_plain, "doc.plaintext", sel!(copyPlain:));
            }
        }
        if clip.hidden.is_some() {
            menu.addItem(&NSMenuItem::separatorItem(self.mtm()));
            let (show, symbol) = if self.reveals(id) { (tr().hide, "eye.slash") } else { (tr().show, "eye") };
            add(show, symbol, self.turns_hidden(id));
            add(tr().keep, "tray.and.arrow.down", sel!(keepClip:));
        }
        if app().can_edit(&clip) {
            add(tr().edit, "square.and.pencil", sel!(editClip:));
        }
        if clip.kind == Kind::Image && app().store().has_image_text(id).unwrap_or(false) {
            add(tr().copy_text, "text.viewfinder", sel!(copyImageText:));
        }
        menu.addItem(&NSMenuItem::separatorItem(self.mtm()));
        self.add_pin(menu, &[id], clip.pinned);
        if clip.hidden.is_none() {
            add(tr().rename, "pencil", sel!(renameClip:));
        }
        if clip.kind == Kind::Image {
            add(tr().save_image, "square.and.arrow.down", sel!(saveClip:));
        }
        if app().source_of(id).is_some() {
            add(tr().open_page, "safari", sel!(openSource:));
        }
        if app().can_share(&clip) {
            add(tr().share, "square.and.arrow.up", sel!(shareClip:));
        }
        menu.addItem(&NSMenuItem::separatorItem(self.mtm()));
        if let (Some(id), Some(name)) = (&clip.app_id, &clip.app_name)
            && !app().ignores(id)
        {
            add(&(tr().never_save_from)(name), "hand.raised", sel!(ignoreApp:));
            // Away from the most used one, which is always alone at the end.
            menu.addItem(&NSMenuItem::separatorItem(self.mtm()));
        }
        add(tr().delete, "trash", sel!(deleteClip:));
    }

    // MARK: VoiceOver

    /// How many clips there are and the one that Return would use, or why there are none.
    fn results(&self) -> String {
        if self.ivars().entries.borrow().is_empty() {
            return self.ivars().empty.stringValue().to_string();
        }
        if self.first().is_none() {
            return self.title_words();
        }
        let folded = if let Some(Entry::Folded(_, clips)) = self.entry(0) { clips as usize } else { 0 };
        let count = (tr().found)((self.count() + folded) as u64);
        match self.selected_words() {
            Some(clip) => format!("{count}. {clip}"),
            None => count,
        }
    }

    /// The same, with all that an empty panel shows.
    fn all_results(&self) -> String {
        let then = &self.ivars().then;
        let more = (self.is_empty() && !then.isHidden()).then(|| then.stringValue().to_string());
        let import = self.offers_import().then(|| tr().import_from_maccy.to_string());
        [Some(self.results()), more, import].into_iter().flatten().collect::<Vec<_>>().join(". ")
    }

    /// After a key has moved the selection. What the mouse points at says nothing.
    fn say_selected(&self) {
        voice::say(|| {
            self.forget_results();
            self.selected_words().unwrap_or_else(|| self.results())
        });
    }

    /// The selected clip, or the title.
    fn selected_words(&self) -> Option<String> {
        if self.is_on_title() { Some(self.title_words()) } else { self.selected().and_then(voice::describe) }
    }

    /// After a clip was added to the chosen ones, or taken away: how many they are, and
    /// the last one.
    fn say_chosen(&self) {
        voice::say(|| {
            self.forget_results();
            let chosen = self.chosen();
            let last = chosen.last().and_then(|id| voice::describe(*id));
            [Some((tr().found)(chosen.len() as u64)), last].into_iter().flatten().collect::<Vec<_>>().join(". ")
        });
    }

    fn say_filter(&self) {
        voice::say(|| {
            self.forget_results();
            let filter = self.ivars().chips.borrow()[self.ivars().filter.get()].title();
            format!("{filter}, {}", self.results())
        });
    }

    /// The empty panel is still to be read, and something else has been said.
    pub fn forget_opening(&self) {
        // SAFETY: cancels only a request made by this object.
        unsafe {
            NSObject::cancelPreviousPerformRequestsWithTarget_selector_object(self, sel!(sayEmpty:), None);
        }
    }

    /// The results of the last search are still to be read, and no longer matter.
    pub fn forget_results(&self) {
        self.forget_opening();
        // SAFETY: cancels only a request made by this object.
        unsafe {
            NSObject::cancelPreviousPerformRequestsWithTarget_selector_object(self, sel!(sayResults:), None);
        }
    }

    /// After a clip is gone: the one selected in its place.
    pub fn after_delete(&self) -> String {
        self.forget_results();
        self.selected_words().unwrap_or_else(|| self.results())
    }

    /// The same, when these clips are not in the list any more.
    pub fn next_if_gone(&self, ids: &[i64]) -> Option<String> {
        ids.iter().all(|id| self.row_of(*id).is_none()).then(|| self.after_delete())
    }

    /// The menu of a clip, for the row where VoiceOver is. It is about that clip also when
    /// it is one of several chosen: ⌃↩ has the menu of them all.
    pub fn spoken_actions(&self, id: i64) -> Retained<NSArray<NSAccessibilityCustomAction>> {
        let menu = NSMenu::new(self.mtm());
        self.add_actions(&menu, id);
        let actions: Vec<_> = menu
            .itemArray()
            .iter()
            .filter_map(|item| {
                let action = item.action()?;
                let run = RcBlock::new(move || Bool::new(app().with_panel(|p| p.run(id, action)) == Some(true)));
                let new = NSAccessibilityCustomAction::alloc();
                Some(NSAccessibilityCustomAction::initWithName_handler(new, &item.title(), Some(&run)))
            })
            .collect();
        NSArray::from_retained_slice(&actions)
    }

    /// The same as a click on a clip.
    pub fn press(&self, id: i64) -> bool {
        if self.order(id).is_some() {
            self.soon_by(sel!(pasteClip:), Some(&numbers(&self.chosen())), 0.0);
            return true;
        }
        self.run(id, sel!(pasteClip:))
    }

    /// Selects a clip and does something with it, but only after VoiceOver has got
    /// its answer: it would wait for as long as a window stays open.
    fn run(&self, id: i64, action: Sel) -> bool {
        // Until then the list stands still. It may also bring clips that were waiting, and
        // move the row.
        self.stop_naming(true);
        let Some(row) = self.row_of(id) else { return false };
        self.select(row);
        self.soon_by(action, Some(&numbers(&[id])), 0.0);
        true
    }

    // MARK: Preview

    fn schedule_preview(&self, delay: f64) {
        self.ivars().unread.set(None);
        self.soon(sel!(updatePreview:), delay);
    }

    /// Runs an action of this class once, `delay` seconds after the last request.
    fn soon(&self, action: Sel, delay: f64) {
        self.soon_by(action, None, delay);
    }

    /// The same, as if `by` had asked for it.
    fn soon_by(&self, action: Sel, by: Option<&AnyObject>, delay: f64) {
        // SAFETY: callers pass an action this class implements, which takes any object.
        unsafe {
            NSObject::cancelPreviousPerformRequestsWithTarget_selector_object(self, action, by);
            self.performSelector_withObject_afterDelay(action, by, delay);
        }
    }

    fn close_preview(&self) {
        let v = self.ivars();
        // Taken out first: the mouse may leave it just then, which calls us again.
        let Some(p) = v.preview.take() else { return };
        v.window.removeChildWindow(p.window());
        p.close();
    }

    /// Before the preview closes only to be made again: its picture stays for the next one,
    /// which drops it if it is about something else.
    fn keep_picture(&self) {
        let v = self.ivars();
        // A panel pulled by an edge comes here at every step, and at the first the preview has gone.
        if let Some(p) = v.preview.borrow().as_ref() {
            v.kept.replace(p.picture_on_show());
        }
    }

    /// The picture that waits for the next preview, if there is one.
    pub fn with_kept(&self, f: impl FnOnce(&Picture)) {
        if let Some(p) = self.ivars().kept.borrow().as_ref() {
            f(p);
        }
    }

    /// Hiding never shows, whatever has been selected since it was asked for.
    fn turn_hidden(&self, by: Option<&AnyObject>, shows: bool) {
        self.act(by, |id| {
            // Only the selected one can be seen.
            if self.selected() != Some(id) {
                let Some(row) = self.row_of(id) else { return app().beep() };
                self.select(row);
            }
            self.ivars().revealed.set(shows.then_some(id));
            self.update_preview();
            voice::say(|| if shows { tr().did_show } else { tr().did_hide }.into());
        });
    }

    /// What the button of a hidden clip does now.
    pub fn turns_hidden(&self, id: i64) -> Sel {
        if self.reveals(id) { sel!(hideHidden:) } else { sel!(showHidden:) }
    }

    /// Whether the preview shows this clip, which is a hidden one.
    pub fn reveals(&self, id: i64) -> bool {
        self.ivars().revealed.get() == Some(id)
    }

    /// Nothing stays revealed once it is not the selected clip.
    fn hide_again(&self) {
        let v = self.ivars();
        let Some(id) = v.revealed.get().filter(|id| self.selected() != Some(*id)) else { return };
        v.revealed.set(None);
        // At once: the next preview waits for as long as one goes on typing.
        let Some(preview) = v.preview.borrow().clone().filter(|p| p.clip() == Some(id)) else { return };
        match self.subject(&[id]) {
            // The same clip, which does not grow.
            Some(dots) => _ = preview.show(dots, self, &v.window, v.preview_left.get(), false),
            None => self.close_preview(),
        }
    }

    /// What the preview can show of these clips. Nothing without a screen to lay it out on: the
    /// page of before would stay, with a key on it.
    fn subject(&self, ids: &[i64]) -> Option<Subject> {
        Subject::of(ids).filter(|_| self.ivars().window.screen().is_some())
    }

    pub fn update_preview(&self) {
        let v = self.ivars();
        self.hide_again();
        let kept = v.kept.take();
        let subject = self.subject(&self.chosen());
        v.unread.set(self.selected().filter(|_| subject.is_none()));
        let Some(subject) = subject else { return self.close_preview() };
        // Not borrowed from here on: the mouse may be where its window comes.
        let open = v.preview.borrow().clone();
        // The first one comes by itself, while one is reading the list.
        let fades = if open.is_none() { self.takes(views::APPEAR) } else { 0.0 };
        let preview = open.unwrap_or_else(|| {
            let p = Rc::new(Preview::new(self, kept));
            if fades > 0.0 {
                p.window().setAlphaValue(0.0);
            }
            // SAFETY: a plain child window, detached before either one goes away.
            unsafe { v.window.addChildWindow_ordered(p.window(), NSWindowOrderingMode::Above) };
            v.preview.replace(Some(p.clone()));
            p
        });
        let large = self.selected().is_some_and(|id| self.points_at(id));
        if preview.show(subject, self, &v.window, v.preview_left.get(), large) {
            self.soon(sel!(growPreview:), GROWN_AFTER);
        }
        if fades > 0.0 {
            preview.appear(fades);
        }
    }

    #[cfg(feature = "self-test")]
    pub fn windows(&self) -> (Retained<objc2_app_kit::NSWindow>, Option<Retained<objc2_app_kit::NSWindow>>) {
        let v = self.ivars();
        use objc2::Message;
        let main: &objc2_app_kit::NSWindow = &v.window;
        (main.retain(), v.preview.borrow().as_ref().map(|p| p.window().retain()))
    }

    #[cfg(feature = "self-test")]
    pub fn select_clip(&self, id: i64) {
        self.select(self.row_of(id).expect("it is in the list"));
    }

    pub fn preview(&self) -> Option<Rc<Preview>> {
        self.ivars().preview.borrow().clone()
    }

    /// What a right click on a row shows.
    #[cfg(feature = "self-test")]
    pub fn clip_menu(&self, row: NSInteger) -> Retained<NSMenu> {
        let menu = NSMenu::new(self.mtm());
        self.fill_menu(&menu, row);
        menu
    }

    /// Nothing when there is nothing to undo.
    #[cfg(feature = "self-test")]
    pub fn reset_button(&self) -> Option<Retained<IconButton>> {
        self.ivars().reset.get().filter(|b| !b.isHidden()).cloned()
    }

    /// Where the filters are in the window.
    #[cfg(feature = "self-test")]
    pub fn filters(&self) -> Vec<NSRect> {
        self.ivars().chips.borrow().iter().map(|b| b.convertRect_toView(b.bounds(), None)).collect()
    }

    #[cfg(feature = "self-test")]
    pub fn gear(&self) -> Option<Retained<NSButton>> {
        let page = self.ivars().window.contentView()?;
        let opens_menu = |b: &NSButton| b.action() == Some(sel!(openMenu:));
        page.subviews().iter().filter_map(|v| v.downcast::<NSButton>().ok()).find(|b| opens_menu(b))
    }

    /// The buttons in the footer, from the right.
    #[cfg(feature = "self-test")]
    pub fn footer_buttons(&self) -> Vec<Retained<IconButton>> {
        self.icon_buttons().filter(|b| b.action() != Some(sel!(openDays:))).collect()
    }

    /// The one at the end of the search.
    #[cfg(feature = "self-test")]
    pub fn calendar(&self) -> Option<Retained<IconButton>> {
        self.icon_buttons().find(|b| b.action() == Some(sel!(openDays:)))
    }

    fn icon_buttons(&self) -> impl Iterator<Item = Retained<IconButton>> {
        let page = self.ivars().window.contentView().expect("contents");
        page.subviews().to_vec().into_iter().filter_map(|v| v.downcast::<IconButton>().ok())
    }

    /// The field with the name being written.
    #[cfg(feature = "self-test")]
    pub fn name_field(&self) -> Option<Retained<NSTextField>> {
        self.ivars().naming.borrow().as_ref().map(|n| n.field.clone())
    }

    /// What macOS does with a pasteboard when a row is dragged.
    #[cfg(feature = "self-test")]
    pub fn drag(&self, row: NSInteger, board: &NSPasteboard) {
        board.clearContents();
        let selected = self.ivars().table.selectedRowIndexes();
        let last = self.ivars().entries.borrow().len();
        // The selected ones all leave together.
        let rows: Vec<usize> = match row as usize {
            row if selected.containsIndex(row) => (0..last).filter(|r| selected.containsIndex(*r)).collect(),
            row => vec![row],
        };
        let given: Vec<Writer> = rows.into_iter().filter_map(|r| self.drag_first(r as NSInteger)).collect();
        if !given.is_empty() {
            board.writeObjects(&NSArray::from_retained_slice(&given));
        }
        self.drag_others(board);
    }

    /// The mouse clicks a row, through the same path as the real one.
    #[cfg(feature = "self-test")]
    pub fn click(&self, row: NSInteger, flags: NSEventModifierFlags) {
        let (table, window) = (&self.ivars().table, &self.ivars().window);
        let at = table.convertPoint_toView(table.rectOfRow(row).mid(), None);
        let event = |kind| {
            NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                kind, at, flags, 0.0, window.windowNumber(), None, 0, 1, 1.0,
            )
            .expect("an event")
        };
        // As when it is open for somebody. Without the keyboard, the first click may do nothing
        // else than give it. A hidden one refuses it, and then every click counts.
        window.makeKeyWindow();
        // Queued first: from the press on, the list waits for the button to come up.
        window.postEvent_atStart(&event(NSEventType::LeftMouseUp), true);
        window.sendEvent(&event(NSEventType::LeftMouseDown));
    }

    /// The mouse goes to a point of the screen, as the self-tests say.
    #[cfg(feature = "self-test")]
    pub fn move_mouse(&self, to: NSPoint) {
        self.ivars().mouse.set(to);
        if self.mouse_counts() {
            self.point_at_row(self.row_under_mouse());
        }
    }

    /// The same, before the panel hears about it.
    #[cfg(feature = "self-test")]
    pub fn mouse_is_at(&self, at: NSPoint) {
        self.ivars().mouse.set(at);
    }

    /// The next panel measures its texts again.
    #[cfg(feature = "self-test")]
    pub fn forget_measures() {
        MEASURED.take();
    }

    /// The button of what the footer says, when it has one.
    #[cfg(feature = "self-test")]
    pub fn notice_button(&self) -> Option<Retained<NSButton>> {
        self.ivars().notice_button.get().filter(|b| !b.isHidden()).cloned()
    }

    #[cfg(feature = "self-test")]
    pub fn footer_text(&self) -> String {
        self.ivars().hint.stringValue().to_string()
    }

    /// The titles in the menu of the selected clips.
    #[cfg(feature = "self-test")]
    pub fn menu_of_chosen(&self) -> Vec<String> {
        let menu = NSMenu::new(self.mtm());
        self.fill_menu(&menu, self.ivars().table.selectedRow());
        menu.itemArray().iter().filter(|i| !i.isSeparatorItem()).map(|i| i.title().to_string()).collect()
    }

    /// Whether the last change to the window has been taken in.
    #[cfg(feature = "self-test")]
    pub fn settled(&self) -> bool {
        self.ivars().window.frame() == self.ivars().known.get()
    }

    #[cfg(feature = "self-test")]
    pub fn type_text(&self, s: &str) {
        self.ivars().search.setStringValue(&NSString::from_str(s));
        self.search();
    }

    pub fn count(&self) -> usize {
        self.ivars().entries.borrow().iter().filter(|e| matches!(e, Entry::Clip { .. })).count()
    }
}

/// What a key is called in shortcuts.
fn letter(event: &NSEvent) -> String {
    let typed = event.charactersIgnoringModifiers().map(|s| s.to_string().to_lowercase());
    let shift = event.modifierFlags().contains(NSEventModifierFlags::Shift);
    system::shortcut_key(event.keyCode(), typed.unwrap_or_default(), shift)
}

pub fn picture(data: &[u8]) -> Option<Retained<NSImage>> {
    NSImage::initWithData(NSImage::alloc(), &objc2_foundation::NSData::with_bytes(data))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_folders_look_like_folders() {
        assert_eq!(file_type("file:///Users/me/Report.pdf"), "pdf");
        assert_eq!(file_type("file:///Users/me/Makefile"), "public.data");
        assert_eq!(file_type("file:///Users/me/.zshrc"), "public.data");
        assert_eq!(file_type("file:///Users/me.you/Pictures/"), "public.folder");
        assert_eq!(file_type("file:///Applications/Safari.app/"), "app");
        assert_eq!(file_type(""), "public.data");
    }

    #[test]
    fn clips_are_grouped_by_day() {
        let now = system::now();
        let day = |d| system::day_start(now, d);
        let row = |id, last_at, pinned| Row { id, last_at, pinned };
        let rows = [
            row(1, day(90), true),
            row(2, now, false),
            row(3, day(0), false),
            row(4, day(1), false),
            row(5, day(6), false),
            row(6, day(40), false),
        ];
        let c = |id, nth| Entry::Clip { id, nth };
        assert_eq!(
            sections(&rows, now, false),
            [
                Entry::Header(Section::Pinned),
                c(1, 1),
                Entry::Header(Section::Today),
                c(2, 2),
                c(3, 3),
                Entry::Header(Section::Yesterday),
                c(4, 4),
                Entry::Header(Section::Week),
                c(5, 5),
                Entry::Header(Section::Older),
                c(6, 6),
            ]
        );
        let folded = sections(&rows, now, true);
        assert_eq!(folded[..3], [Entry::Folded(Section::Pinned, 1), Entry::Header(Section::Today), c(2, 1)]);
        assert_eq!(folded.last(), Some(&c(6, 5)));
        assert_eq!(sections(&rows[1..], now, true), sections(&rows[1..], now, false), "nothing to fold");
        assert_eq!(sections(&rows[..1], now, true), [Entry::Folded(Section::Pinned, 1)]);
        for fold in [false, true] {
            assert!(sections(&[], now, fold).is_empty());
        }
    }

    #[test]
    fn a_list_turns_into_another() {
        let title = |s| Entry::Header(s);
        let clip = |id| Entry::Clip { id, nth: 0 };
        let (pinned, today) = (title(Section::Pinned), title(Section::Today));
        let some = |gone: &[usize], moved, new: &[usize]| Some(Steps { gone: gone.into(), moved, new: new.into() });
        let list = [pinned, clip(1), clip(2), today, clip(3), clip(4)];
        assert_eq!(steps(&list, &list, None), some(&[], None, &[]));
        // Another place among the first nine is not another line.
        assert_eq!(
            steps(&[Entry::Clip { id: 1, nth: 2 }], &[Entry::Clip { id: 1, nth: 1 }], None),
            some(&[], None, &[])
        );
        // Deleted and brought back, one or several, with their title.
        let fewer = [pinned, clip(1), today, clip(4)];
        assert_eq!(steps(&list, &fewer, None), some(&[2, 4], None, &[]));
        assert_eq!(steps(&fewer, &list, None), some(&[], None, &[2, 4]));
        assert_eq!(steps(&list, &list[3..], None), some(&[0, 1, 2], None, &[]));
        assert_eq!(steps(&list, &[], None), some(&[0, 1, 2, 3, 4, 5], None, &[]));
        // Pinned, also when it is the first one.
        let more = [pinned, clip(1), clip(2), clip(4), today, clip(3)];
        assert_eq!(steps(&list, &more, Some(4)), some(&[], Some((5, 3)), &[]));
        assert_eq!(steps(&more, &list, Some(4)), some(&[], Some((3, 5)), &[]));
        let none = [today, clip(1), clip(2), clip(3)];
        let one = [pinned, clip(2), today, clip(1), clip(3)];
        assert_eq!(steps(&none, &one, Some(2)), some(&[], Some((2, 0)), &[0]));
        assert_eq!(steps(&one, &none, Some(2)), some(&[0], Some((0, 2)), &[]));
        // Of two that change places, the one in hand moves. Never a title.
        let swapped = [pinned, clip(2), clip(1), today, clip(3), clip(4)];
        assert_eq!(steps(&list, &swapped, Some(1)), some(&[], Some((1, 2)), &[]));
        assert_eq!(steps(&list, &swapped, Some(2)), some(&[], Some((2, 1)), &[]));
        let (above, under) = ([clip(1), today, clip(2)], [today, clip(1), clip(2)]);
        assert_eq!(steps(&above, &under, None), some(&[], Some((0, 1)), &[]));
        assert_eq!(steps(&under, &above, None), some(&[], Some((1, 0)), &[]));
        // Under a folded title, which only changes its number.
        let folded = |n| Entry::Folded(Section::Pinned, n);
        assert_eq!(
            steps(&[folded(2), today, clip(3), clip(4)], &[folded(3), today, clip(4)], None),
            some(&[2], None, &[])
        );
        // Two in new places are too many to follow.
        assert_eq!(steps(&list, &[pinned, clip(2), clip(1), today, clip(4), clip(3)], None), None);
    }

    #[test]
    fn the_selection_grows_and_goes_back() {
        let clip = |id| Entry::Clip { id, nth: id as u32 };
        let mut list = vec![Entry::Header(Section::Pinned), clip(1), clip(2), Entry::Header(Section::Today)];
        list.extend((3..=6).map(clip));
        let after = |chosen: &[i64], steps: &[bool]| {
            steps.iter().fold(chosen.to_vec(), |c, down| extended(&list, &c, *down).unwrap_or(c))
        };
        let (up, down) = (false, true);
        assert_eq!(after(&[2], &[down, down]), [2, 3, 4], "past a title");
        assert_eq!(after(&[2], &[down, down, up]), [2, 3], "back");
        assert_eq!(after(&[3], &[down, up, up, up]), [3, 2, 1], "and over to the other side");
        assert_eq!(after(&[2], &[up, up, up]), [2, 1], "no further than the top");
        assert_eq!(after(&[5], &[down, down]), [5, 6], "nor than the bottom");
        assert_eq!(after(&[5, 2], &[down]), [5, 2, 3], "from the last one");
        assert_eq!(after(&[5, 3], &[down, down]), [5, 3, 4, 6], "over one chosen before");
        assert_eq!(after(&[5, 3], &[down, down, up, up]), [5, 3], "and back over it");
        assert_eq!(extended(&list, &[], down), None);
        assert_eq!(extended(&list, &[99], down), None, "a clip that is gone");
    }

    #[test]
    fn the_selection_stretches_to_a_row() {
        let clip = |id| Entry::Clip { id, nth: id as u32 };
        // Clip 1 is in row 1, clip 3 in row 4.
        let mut list = vec![Entry::Header(Section::Pinned), clip(1), clip(2), Entry::Header(Section::Today)];
        list.extend((3..=6).map(clip));
        let to = |chosen: &[i64], row| stretched(&list, chosen, row);
        assert_eq!(to(&[2], 5), Some(vec![2, 3, 4]), "past a title");
        assert_eq!(to(&[4], 1), Some(vec![4, 3, 2, 1]), "upwards, in that order");
        assert_eq!(to(&[1, 5, 3], 7), Some(vec![1, 5, 3, 4, 6]), "from the last one, over those already there");
        assert_eq!(to(&[2, 3], 4), Some(vec![2, 3]), "to the last one");
        assert_eq!(to(&[2, 3], 2), Some(vec![2, 3]), "nothing new on the way");
        assert_eq!(to(&[], 4), None);
        assert_eq!(to(&[99], 4), None, "a clip that is gone");
        assert_eq!(to(&[2], 8), None, "a row that is gone");
    }

    #[test]
    fn pinned_clips_land_among_themselves() {
        let clip = |id| Entry::Clip { id, nth: id as u32 };
        let list = [
            Entry::Header(Section::Pinned),
            clip(1),
            clip(2),
            clip(3),
            Entry::Header(Section::Today),
            clip(4),
            clip(5),
        ];
        assert_eq!(pinned(&list), 1..4);
        // From the first title to under the last clip.
        let all = |id, on| (0..=list.len()).map(|row| place(&list, id, row, on)).collect::<Vec<_>>();
        let [one, two, three] = [1, 2, 3].map(|id| move |gap| Some((gap, id)));
        // Between two rows.
        assert_eq!(all(1, false), [one(1), one(1), one(2), two(3), three(4), None, None, None]);
        assert_eq!(all(2, false), [one(1), one(1), two(2), two(3), three(4), None, None, None]);
        assert_eq!(all(3, false), [one(1), one(1), two(2), three(3), three(4), None, None, None]);
        // On a row.
        assert_eq!(all(1, true), [one(1), one(1), two(3), three(4), three(4), None, None, None]);
        assert_eq!(all(2, true), [one(1), one(1), two(2), three(4), three(4), None, None, None]);
        assert_eq!(all(3, true), [one(1), one(1), two(2), three(3), three(4), None, None, None]);
        for id in [4, 99] {
            assert_eq!([all(id, true), all(id, false)], [vec![None; 8], vec![None; 8]], "not pinned, or gone");
        }

        assert_eq!(place(&list[..4], 1, 4, false), three(4), "with nothing else in the list");
        assert_eq!(pinned(&list[4..]), 0..0);
        assert_eq!(place(&list[4..], 4, 2, false), None, "with nothing pinned");
        assert_eq!(place(&[], 1, 0, false), None);
    }

    #[test]
    fn the_shortcut_starts_from_the_copy_before() {
        let (pinned, today, older) =
            (Entry::Header(Section::Pinned), Entry::Header(Section::Today), Entry::Header(Section::Older));
        let c = |id| Entry::Clip { id, nth: 1 };
        let list = [pinned, c(1), c(2), today, c(3), c(4), older, c(5)];
        assert_eq!(start(&list, Some(3)), Some(5), "the last copy is on the pasteboard");
        assert_eq!(start(&list, None), Some(4), "something else is");
        assert_eq!(start(&list, Some(2)), Some(4), "a pinned one is");
        assert_eq!(start(&[today, c(3), older, c(5)], Some(3)), Some(3), "past a title");
        assert_eq!(start(&list[..5], Some(3)), Some(1), "only pinned clips are left");
        assert_eq!(start(&list[..3], Some(1)), Some(2), "there are no others");
        assert_eq!(start(&[today, c(3)], Some(3)), Some(1), "it is the only one");
        let folded = Entry::Folded(Section::Pinned, 2);
        assert_eq!(start(&[folded, today, c(3), c(4)], Some(3)), Some(3), "a folded title is passed over");
        assert_eq!(start(&[folded], None), None, "also alone");
        assert_eq!(start(&[], None), None);
    }

    #[test]
    fn the_mouse_goes_to_the_preview_or_not() {
        let from = NSPoint::new(100.0, 200.0);
        let to = |x: f64, y: f64| NSPoint::new(from.x + x, from.y + y);
        // On the right, from 100 points under the mouse to 300 over it, with some margin.
        let right = rect(300.0, 100.0 + WIDER, 272.0, 400.0 - 2.0 * WIDER);
        for (x, y) in [(10.0, 0.0), (10.0, 14.0), (10.0, -4.0), (200.0, 300.0), (200.0, -100.0)] {
            assert!(heads_for(right, from, to(x, y)), "to {x}, {y}");
        }
        for (x, y) in [(0.0, 0.0), (0.0, 10.0), (0.0, -10.0), (10.0, 16.0), (10.0, -6.0), (-10.0, 0.0), (210.0, 0.0)] {
            assert!(!heads_for(right, from, to(x, y)), "not to {x}, {y}");
        }
        // The same on the left.
        let left = rect(-372.0, right.origin.y, 272.0, right.size.height);
        assert!(heads_for(left, from, to(-10.0, 14.0)) && heads_for(left, from, to(-200.0, -100.0)));
        assert!(!heads_for(left, from, to(-10.0, 16.0)) && !heads_for(left, from, to(10.0, 0.0)));
        // From below, a button at the far end is on a line that passes under the near corner.
        let above = rect(300.0, 400.0 + WIDER, 300.0, 100.0);
        assert!(heads_for(above, from, to(10.0, 5.0)) && heads_for(above, from, to(10.0, 15.0)));
        assert!(!heads_for(above, from, to(10.0, 3.0)) && !heads_for(above, from, to(10.0, 18.0)));
        // Under or over it, as with a very wide panel, there is no way to go.
        let over = rect(50.0, 300.0, 272.0, 400.0);
        assert!(!heads_for(over, from, to(0.0, 50.0)) && !heads_for(over, from, to(50.0, 50.0)));
        let touching = rect(100.0, 100.0, 272.0, 400.0);
        assert!(!heads_for(touching, from, to(10.0, 0.0)));
    }

    #[test]
    fn windows_stay_in_their_area() {
        let area = rect(100.0, 50.0, 1000.0, 600.0);
        let fits = rect(300.0, 200.0, 400.0, 300.0);
        assert_eq!(fit(fits, area), fits);
        assert_eq!(fit(rect(-500.0, -500.0, 400.0, 300.0), area), rect(100.0, 50.0, 400.0, 300.0));
        assert_eq!(fit(rect(5000.0, 5000.0, 400.0, 300.0), area), rect(700.0, 350.0, 400.0, 300.0));
        assert_eq!(fit(rect(0.0, 0.0, 5000.0, 5000.0), area), area);
    }

    #[test]
    fn menus_never_cover_their_button() {
        let (area, menu) = (rect(0.0, 80.0, 1500.0, 900.0), NSSize::new(220.0, 130.0));
        let at = |y: f64| menu_corner(rect(700.0, y, 22.0, 22.0), menu, area);
        assert_eq!(at(400.0), NSPoint::new(700.0, 396.0), "below");
        assert_eq!(at(214.0), NSPoint::new(700.0, 210.0), "below, down to the Dock");
        assert_eq!(at(213.0), NSPoint::new(700.0, 369.0), "above");
        assert_eq!(at(10.0).y - menu.height, 36.0, "above, from a panel left over the Dock");
        let by_the_edge = menu_corner(rect(1420.0, 400.0, 22.0, 22.0), menu, area);
        assert_eq!(by_the_edge, NSPoint::new(1268.0, 396.0), "whole on its screen, not halfway to the next");
        let narrow = menu_corner(rect(6.0, 400.0, 22.0, 22.0), menu, rect(0.0, 80.0, 228.0, 900.0));
        assert_eq!(narrow.x, 0.0, "nor halfway to the one on the left");
    }

    #[test]
    fn the_panel_goes_back_to_its_corner() {
        let screen = rect(-1920.0, 200.0, 1920.0, 1080.0);
        let window = rect(-1503.0, 411.0, 420.0, 596.0);
        let at = spot(window, screen);
        assert_eq!(corner(at, screen), NSPoint::new(-1503.0, 1007.0));
        // The list got shorter: the search field stays where it was.
        assert_eq!(spot(rect(-1503.0, 600.0, 420.0, 407.0), screen), at);
        // Twice as large, twice as far.
        assert_eq!(corner(at, rect(0.0, 0.0, 3840.0, 2160.0)), NSPoint::new(834.0, 1614.0));
        // Damaged settings are brought back by `fit`.
        assert!(corner((u32::MAX, u32::MAX), screen).x > screen.max().x);
    }

    #[test]
    fn only_what_the_user_changed_is_remembered() {
        let (screen, usual) = (rect(0.0, 0.0, 2000.0, 1000.0), rect(500.0, 200.0, 420.0, 600.0));
        let untouched = Arrangement::default();
        let after = |mine, now| rearrange(mine, usual, now, screen);
        assert_eq!(after(untouched, usual), untouched);
        assert_eq!(after(untouched, rect(503.0, 196.0, 420.0, 600.0)), untouched, "a click that slips");
        assert_eq!(after(untouched, rect(500.0, 198.0, 420.0, 602.0)), untouched, "the same, on an edge");

        let moved = after(untouched, rect(600.0, 100.0, 420.0, 600.0));
        assert_eq!(moved, Arrangement { spot: Some((300_000, 300_000)), ..untouched });
        let wider = Arrangement { width: Some(520), ..untouched };
        assert_eq!(after(untouched, rect(500.0, 200.0, 520.0, 600.0)), wider, "from the right edge");
        assert_eq!(after(untouched, rect(400.0, 200.0, 520.0, 600.0)), wider, "from the left edge");
        let taller = Arrangement { height: Some(700), ..untouched };
        assert_eq!(after(untouched, rect(500.0, 200.0, 420.0, 700.0)), taller, "from the top edge");
        // Another app put it on a half of the screen.
        let half = after(untouched, rect(0.0, 0.0, 1000.0, 1000.0));
        assert_eq!(half, Arrangement { spot: Some((0, 0)), width: Some(1000), height: Some(1000) });

        // Once changed on purpose, every point counts.
        let mine = Arrangement { spot: Some((250_000, 200_000)), width: Some(420), height: None };
        let nudged = after(mine, rect(501.0, 200.0, 421.0, 600.0));
        assert_eq!(nudged, Arrangement { spot: Some((250_500, 200_000)), width: Some(421), height: None });
    }
}
