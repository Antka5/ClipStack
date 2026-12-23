//! The side panel with the selected clip, where it came from and what can be
//! done with it.

use crate::app::app;
use crate::images;
use crate::panel::{Panel, glass, picture};
use crate::strings::{self, tr};
use crate::views::{self, Flipped, rect};
use clipstack_core::{Clip, Kind, text, uti};
use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{
    NSBackingStoreType, NSBezelStyle, NSButton, NSColor, NSControlSize, NSFont, NSImageScaling, NSImageView,
    NSLineBreakMode, NSPanel, NSTextAlignment, NSTextField, NSTextView, NSView, NSVisualEffectView, NSWindow,
    NSWindowStyleMask,
};
use objc2_foundation::{NSRect, NSSize, NSString};

pub const WIDTH: f64 = 272.0;
const PAD: f64 = 12.0;
const INNER: f64 = WIDTH - 2.0 * PAD;
const MAX_CONTENT: f64 = 260.0;
/// Enough to recognize a text. The full version stays on disk.
const MAX_TEXT: u32 = 20_000;

pub struct Preview {
    window: Retained<NSPanel>,
    glass: Retained<NSVisualEffectView>,
}

impl Preview {
    pub fn new(mtm: MainThreadMarker) -> Preview {
        let window = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(mtm),
            rect(0.0, 0.0, WIDTH, 200.0),
            NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
            NSBackingStoreType::Buffered,
            false,
        );
        let glass = glass(mtm, &window, NSSize::new(WIDTH, 200.0));
        Preview { window, glass }
    }

    pub fn window(&self) -> &NSWindow {
        &self.window
    }

    pub fn close(&self) {
        self.window.orderOut(None);
        self.window.setContentView(None);
        self.window.close();
    }

    /// Shows a clip next to the main panel, whose frame is `main`.
    pub fn show(&self, clip: &Clip, target: &Panel, main: NSRect, left: bool) {
        let mtm = target.mtm();
        let page = Flipped::new(mtm, rect(0.0, 0.0, WIDTH, 100.0));
        let mut y = PAD;

        if let Some((view, height)) = content(mtm, clip) {
            view.setFrame(rect(PAD, y, INNER, height));
            page.addSubview(&view);
            y += height + PAD;
        }
        for (name, value) in facts(clip) {
            let l = views::label(mtm, name, 12.0, &NSColor::secondaryLabelColor());
            l.setFrame(rect(PAD - 2.0, y, 90.0, 16.0));
            page.addSubview(&l);
            let r = views::label(mtm, &value, 12.0, &NSColor::labelColor());
            r.setAlignment(NSTextAlignment::Right);
            r.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
            r.setFrame(rect(PAD + 80.0, y, INNER - 78.0, 16.0));
            r.setToolTip(Some(&NSString::from_str(&value)));
            page.addSubview(&r);
            y += 20.0;
        }
        y += 6.0;

        let mut x = PAD;
        for (title, action) in actions(clip) {
            // SAFETY: the actions exist on Panel, which outlives this window.
            let b = unsafe {
                NSButton::buttonWithTitle_target_action(&NSString::from_str(title), Some(target), Some(action), mtm)
            };
            b.setBezelStyle(NSBezelStyle::Push);
            b.setControlSize(NSControlSize::Small);
            b.setFont(Some(&NSFont::systemFontOfSize(11.0)));
            b.sizeToFit();
            let w = b.frame().size.width;
            // In some languages three buttons are too many for one line.
            if x > PAD && x + w > WIDTH - PAD {
                x = PAD;
                y += 24.0;
            }
            b.setFrame(rect(x, y, w, 20.0));
            x += w + 4.0;
            page.addSubview(&b);
        }
        let height = y + 20.0 + PAD;

        page.setFrame(rect(0.0, 0.0, WIDTH, height));
        for old in self.glass.subviews().iter() {
            old.removeFromSuperview();
        }
        let gap = 8.0;
        let x = if left { main.origin.x - WIDTH - gap } else { main.origin.x + main.size.width + gap };
        let top = main.origin.y + main.size.height;
        self.window.setFrame_display(rect(x, top - height, WIDTH, height), false);
        self.glass.addSubview(&page);
        self.window.invalidateShadow();
        crate::app::present(&self.window, false);
    }
}

/// The clip itself, and how tall it wants to be.
fn content(mtm: MainThreadMarker, clip: &Clip) -> Option<(Retained<NSView>, f64)> {
    match clip.kind {
        Kind::Image => {
            let data = app().store().image(clip.id).ok().flatten()?.data;
            let image = picture(&images::scaled(&data, (INNER * 2.0) as u32)?.png)?;
            let (w, h) = clip.size.map_or((1.0, 1.0), |(w, h)| (f64::from(w.max(1)), f64::from(h)));
            // Small pictures are not blown up.
            let shown = INNER.min(w);
            let height = (h * shown / w).clamp(24.0, MAX_CONTENT);
            image.setSize(NSSize::new(shown, h * shown / w));
            let view = NSImageView::imageViewWithImage(&image, mtm);
            view.setImageScaling(NSImageScaling::ScaleProportionallyDown);
            Some((Retained::into_super(Retained::into_super(view)), height))
        }
        Kind::File => {
            let paths = paths(clip.id);
            text_view(mtm, &paths.join("\n"))
        }
        Kind::Text | Kind::Link => {
            let text = app().store().text(clip.id, MAX_TEXT).ok().flatten().unwrap_or_else(|| views::clip_title(clip));
            text_view(mtm, text.trim_end())
        }
    }
}

fn text_view(mtm: MainThreadMarker, s: &str) -> Option<(Retained<NSView>, f64)> {
    let font = NSFont::systemFontOfSize(12.0);
    let sample = NSString::from_str(text::prefix(s, 1500));
    let measure = NSTextField::wrappingLabelWithString(&sample, mtm);
    measure.setFont(Some(&font));
    let wanted = measure.sizeThatFits(NSSize::new(INNER, 10_000.0)).height + 4.0;

    let scroll = NSTextView::scrollableTextView(mtm);
    let view = scroll.documentView()?.downcast::<NSTextView>().ok()?;
    view.setString(&NSString::from_str(s));
    view.setFont(Some(&font));
    view.setTextColor(Some(&NSColor::labelColor()));
    view.setEditable(false);
    view.setSelectable(false);
    view.setDrawsBackground(false);
    view.setTextContainerInset(NSSize::new(0.0, 0.0));
    scroll.setDrawsBackground(false);
    scroll.setAutohidesScrollers(true);
    Some((Retained::into_super(scroll), wanted.clamp(18.0, MAX_CONTENT)))
}

fn paths(id: i64) -> Vec<String> {
    let reps = app().store().representations(id).unwrap_or_default();
    let home = std::env::var("HOME").unwrap_or_default();
    let capture = clipstack_core::Capture { reps, ..Default::default() };
    let short = |p: String| match p.strip_prefix(&home) {
        Some(rest) if !home.is_empty() => format!("~{rest}"),
        _ => p,
    };
    capture.files().into_iter().take(100).map(short).collect()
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

fn actions(c: &Clip) -> Vec<(&'static str, Sel)> {
    let mut out = vec![(if c.pinned { tr().unpin } else { tr().pin }, sel!(pinClip:))];
    match c.kind {
        Kind::Image => out.push((tr().save, sel!(saveClip:))),
        Kind::Text => {
            let formatted = app()
                .store()
                .representations(c.id)
                .is_ok_and(|r| r.iter().any(|r| r.uti == uti::HTML || r.uti == uti::RTF));
            if formatted {
                out.push((tr().plain_text, sel!(pastePlain:)));
            }
        }
        _ => {}
    }
    if c.kind == Kind::Link || c.source_url.is_some() {
        out.push((tr().open_page, sel!(openSource:)));
    }
    out
}
