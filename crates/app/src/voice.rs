//! What VoiceOver says when nothing else would. The keyboard stays in the search
//! field, so moving through the list, searching and changing a clip need words.
//! They are put together only while VoiceOver is on.

use crate::app::app;
use crate::strings::tr;
use crate::{system, views};
use copylatch_core::{Clip, Kind, text};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{
    NSAccessibilityAnnouncementKey, NSAccessibilityAnnouncementRequestedNotification,
    NSAccessibilityPostNotificationWithUserInfo, NSAccessibilityPriorityKey, NSAccessibilityPriorityLevel,
    NSApplication, NSWorkspace,
};
use objc2_foundation::{NSDictionary, NSNumber, NSString};

/// Seconds after the last letter before the results are read. Any sooner, they
/// would talk over VoiceOver repeating what is typed.
pub const PAUSE: f64 = 0.7;
/// The start of a text is enough to recognize it. The preview has the rest.
const MAX_TITLE: usize = 100;

/// Whether there is someone to talk to.
pub fn on() -> bool {
    #[cfg(feature = "self-test")]
    if !app().live() {
        return heard::listening();
    }
    NSWorkspace::sharedWorkspace().isVoiceOverEnabled()
}

/// Says something at once, in place of what is being said.
pub fn say(words: impl FnOnce() -> String) {
    if !on() {
        return;
    }
    let words = words();
    #[cfg(feature = "self-test")]
    if !app().live() {
        return heard::keep(words);
    }
    post(&words);
}

/// Who says it: the window with the keyboard, the one VoiceOver listens to. The panel
/// has it while another app stays in front.
pub fn speaker() -> Retained<AnyObject> {
    let ns = NSApplication::sharedApplication(app().main_thread());
    match ns.keyWindow() {
        Some(w) => w.into(),
        None => ns.into(),
    }
}

fn post(words: &str) {
    let words = NSString::from_str(words);
    let priority = NSNumber::new_isize(NSAccessibilityPriorityLevel::High.0);
    // SAFETY: the constants are AppKit's own, with the values their documentation
    // asks for: a text and a number.
    unsafe {
        let info = NSDictionary::from_slices::<NSString>(
            &[NSAccessibilityAnnouncementKey, NSAccessibilityPriorityKey],
            &[&*words as &AnyObject, &*priority],
        );
        NSAccessibilityPostNotificationWithUserInfo(
            &speaker(),
            NSAccessibilityAnnouncementRequestedNotification,
            Some(&info),
        );
    }
}

/// A clip in a few words, the most useful ones first.
pub fn clip(c: &Clip, now: i64) -> String {
    if let Some(hidden) = &c.hidden {
        let end = hidden.secret.tail.as_deref().map(|t| {
            // One by one, or it would be read as a word.
            let letters: Vec<String> = t.chars().map(String::from).collect();
            (tr().ends_with)(&letters.join(" "))
        });
        let name = Some(views::hidden_name(hidden).to_string());
        let left = Some((tr().minutes_left)(views::minutes_left(hidden)));
        return [name, end, c.app_name.clone(), left].into_iter().flatten().collect::<Vec<_>>().join(", ");
    }
    let mut parts = Vec::new();
    match c.kind {
        Kind::Link => parts.push(tr().link.to_string()),
        Kind::File => parts.push(tr().file.to_string()),
        Kind::Text if !c.title.is_empty() => parts.push(tr().text.to_string()),
        // The title says it.
        Kind::Text | Kind::Image => {}
    }
    let title = views::clip_title(c);
    // Nobody wants to hear "https colon slash slash" at every link.
    let title = title.split_once("://").filter(|_| c.kind == Kind::Link).map_or(&*title, |(_, rest)| rest);
    let short = text::prefix(title, MAX_TITLE);
    parts.push(if short.len() < title.len() { format!("{short}…") } else { short.into() });
    parts.extend(c.app_name.clone());
    if c.kind == Kind::Image {
        parts.extend(c.source_url.as_deref().and_then(text::host).map(String::from));
    }
    let when = views::when(c.last_at, now);
    // The list says the day in the title of the section.
    let yesterday =
        (system::day_start(now, 1)..system::day_start(now, 0)).contains(&c.last_at) && now - c.last_at >= 3_600_000;
    parts.push(if yesterday { format!("{} {when}", tr().yesterday) } else { when });
    if c.copies > 1 {
        parts.push((tr().copied_times)(c.copies));
    }
    if c.pinned {
        parts.push(tr().is_pinned.into());
    }
    parts.join(", ")
}

/// The same, for a clip of the history.
pub fn describe(id: i64) -> Option<String> {
    let c = app().store().clip(id).ok().flatten()?;
    Some(clip(&c, system::now()))
}

/// The self-tests write down what would be said, and nothing leaves the app.
#[cfg(feature = "self-test")]
pub mod heard {
    use std::cell::RefCell;

    thread_local! {
        static HEARD: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
    }

    /// As if VoiceOver were turned on or off.
    pub fn listen(on: bool) {
        HEARD.set(on.then(Vec::new));
    }

    pub fn listening() -> bool {
        HEARD.with_borrow(Option::is_some)
    }

    pub fn keep(words: String) {
        HEARD.with_borrow_mut(|h| h.as_mut().expect("listening").push(words));
    }

    /// What was said since the last time, as if no time had passed.
    pub fn take() -> Vec<String> {
        let heard = HEARD.with_borrow_mut(|h| h.as_mut().map(std::mem::take).unwrap_or_default());
        heard.into_iter().map(fresh).collect()
    }

    /// On a slow Mac a clip can be some minutes old before a check ends.
    pub fn fresh(said: String) -> String {
        let t = crate::strings::tr();
        // From the longest: "11 min ago" ends like "1 min ago".
        (1..60).rev().fold(said, |s, n| s.replace(&(t.minutes_ago)(n), t.now))
    }
}
