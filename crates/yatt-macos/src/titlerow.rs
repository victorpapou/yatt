//! The row under the titlebar, as in the design: the large «Мои задачи», a round
//! ▶ (the stopwatch; ⏸ while it runs), the 🍅 pill with its lengths menu, and,
//! only while a timer is on, the clock with skip and stop.

use std::cell::Cell;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSButton, NSColor, NSFont, NSFontWeightBold, NSFontWeightMedium, NSTextField, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString, ns_string};
use objc2_quartz_core::CALayer;

use crate::classes::{ActionTarget, FlippedView};
use crate::durations::Durations;
use crate::model::{TimerSnap, UiEvent, format_clock};
use crate::window::Sink;

/// The row's height: the title's 44 pt and 16 pt under it.
pub const TITLE_ROW_H: f64 = 60.0;

pub struct TitleRow {
    pub view: Retained<FlippedView>,
    play: Retained<NSButton>,
    pill: Retained<FlippedView>,
    clock: Retained<NSTextField>,
    skip: Retained<NSButton>,
    stop: Retained<NSButton>,
    /// What ▶ does now.
    stopwatch: Rc<Cell<bool>>,
    title_w: f64,
}

fn srgb(v: u8, a: f64) -> Retained<NSColor> {
    let c = v as f64 / 255.0;
    NSColor::colorWithSRGBRed_green_blue_alpha(c, c, c, a)
}

fn disc(view: &NSView, radius: f64) {
    view.setWantsLayer(true);
    if let Some(layer) = view.layer() {
        let layer: &CALayer = &layer;
        layer.setBackgroundColor(Some(&NSColor::colorWithWhite_alpha(1.0, 0.07).CGColor()));
        layer.setCornerRadius(radius);
    }
}

fn symbol_button(
    mtm: MainThreadMarker,
    name: &str,
    tip: &str,
    retained: &mut Vec<Retained<AnyObject>>,
    f: impl Fn() + 'static,
) -> Retained<NSButton> {
    let target = ActionTarget::new(mtm, f);
    let b = unsafe {
        NSButton::buttonWithTitle_target_action(ns_string!(""), Some(&target), Some(ActionTarget::sel()), mtm)
    };
    b.setBordered(false);
    b.setImage(crate::window::symbol(name, tip).as_deref());
    b.setContentTintColor(Some(&NSColor::colorWithWhite_alpha(1.0, 0.6)));
    b.setToolTip(Some(&NSString::from_str(tip)));
    retained.push(Retained::into_super(Retained::into_super(target)));
    b
}

impl TitleRow {
    pub fn new(mtm: MainThreadMarker, sink: &Sink, durations: &Rc<Durations>, retained: &mut Vec<Retained<AnyObject>>) -> Self {
        let view = FlippedView::new(mtm, NSRect::ZERO);
        view.setWantsLayer(true);
        if let Some(l) = view.layer() {
            l.setBackgroundColor(Some(&srgb(0x1e, 1.0).CGColor()));
        }
        let title = NSTextField::labelWithString(ns_string!("Мои задачи"), mtm);
        title.setFont(Some(&NSFont::systemFontOfSize_weight(34.0, unsafe { NSFontWeightBold })));
        title.setTextColor(Some(&srgb(0xed, 1.0)));
        let title_w = title.fittingSize().width.ceil();
        title.setFrame(NSRect::new(NSPoint::new(22.0, 1.0), NSSize::new(title_w, 42.0)));
        view.addSubview(&title);

        let stopwatch = Rc::new(Cell::new(true));
        let play = {
            let (sink, stopwatch) = (sink.clone(), stopwatch.clone());
            symbol_button(mtm, "play.fill", "Секундомер", retained, move || {
                sink(if stopwatch.get() { UiEvent::StartStopwatch } else { UiEvent::StartPause })
            })
        };
        disc(&play, 18.0);
        view.addSubview(&play);

        let pill = FlippedView::new(mtm, NSRect::ZERO);
        disc(&pill, 18.0);
        let tomato = {
            let sink = sink.clone();
            symbol_button(mtm, "circle", "Помидор", retained, move || sink(UiEvent::StartPause))
        };
        tomato.setImage(None);
        tomato.setTitle(ns_string!("🍅"));
        tomato.setFont(Some(&NSFont::systemFontOfSize(15.0)));
        tomato.setFrame(NSRect::new(NSPoint::new(6.0, 4.0), NSSize::new(28.0, 28.0)));
        pill.addSubview(&tomato);
        let chevron = {
            let (durations, pill) = (durations.clone(), pill.clone());
            symbol_button(mtm, "chevron.down", "Длительность помидора", retained, move || {
                durations
                    .menu()
                    .popUpMenuPositioningItem_atLocation_inView(None, NSPoint::new(0.0, 40.0), Some(&pill));
            })
        };
        chevron.setContentTintColor(Some(&NSColor::colorWithWhite_alpha(1.0, 0.3)));
        chevron.setFrame(NSRect::new(NSPoint::new(34.0, 4.0), NSSize::new(20.0, 28.0)));
        pill.addSubview(&chevron);
        view.addSubview(&pill);

        let clock = NSTextField::labelWithString(ns_string!(""), mtm);
        clock.setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(17.0, unsafe { NSFontWeightMedium })));
        clock.setTextColor(Some(&srgb(0xed, 1.0)));
        view.addSubview(&clock);
        let skip = {
            let sink = sink.clone();
            symbol_button(mtm, "forward.end.fill", "Пропустить (⌘])", retained, move || sink(UiEvent::Skip))
        };
        let stop = {
            let sink = sink.clone();
            symbol_button(mtm, "stop.fill", "Стоп (⌘.)", retained, move || sink(UiEvent::Stop))
        };
        for b in [&skip, &stop] {
            disc(b, 16.0);
            b.setHidden(true);
            view.addSubview(b);
        }
        let row = Self { view, play, pill, clock, skip, stop, stopwatch, title_w };
        row.layout();
        row
    }

    fn layout(&self) {
        let mut x = 22.0 + self.title_w + 18.0;
        self.play.setFrame(NSRect::new(NSPoint::new(x, 4.0), NSSize::new(36.0, 36.0)));
        x += 40.0;
        self.pill.setFrame(NSRect::new(NSPoint::new(x, 4.0), NSSize::new(58.0, 36.0)));
        x += 58.0 + 14.0;
        let w = self.clock.fittingSize().width.ceil();
        self.clock.setFrame(NSRect::new(NSPoint::new(x, 11.0), NSSize::new(w, 22.0)));
        x += w + 10.0;
        for b in [&self.skip, &self.stop] {
            if !b.isHidden() {
                b.setFrame(NSRect::new(NSPoint::new(x, 6.0), NSSize::new(32.0, 32.0)));
                x += 36.0;
            }
        }
    }

    pub fn update(&self, t: &TimerSnap) {
        // Idle: nothing but ▶ and 🍅, as drawn.
        let on = t.running || t.can_stop;
        self.stopwatch.set(!t.running && t.can_start_stopwatch);
        let (name, tip) = if t.running {
            ("pause.fill", "Пауза")
        } else if t.can_start_stopwatch {
            ("play.fill", "Секундомер")
        } else {
            ("play.fill", "Продолжить")
        };
        self.play.setImage(crate::window::symbol(name, tip).as_deref());
        self.play.setToolTip(Some(&NSString::from_str(tip)));
        let text = if on { format_clock(t.clock_ms) } else { String::new() };
        self.clock.setStringValue(&NSString::from_str(&text));
        self.skip.setHidden(!(on && t.can_skip));
        self.stop.setHidden(!t.can_stop);
        self.layout();
    }
}
