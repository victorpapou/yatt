//! The row under the titlebar, as in the design: the large «Мои задачи», a round
//! ▶ (the stopwatch; ⏸ while it runs), the 🍅 pill with its lengths menu, and,
//! only while a timer is on, the clock with skip and stop.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker};
use objc2_app_kit::{NSButton, NSColor, NSFont, NSFontWeightBold, NSFontWeightMedium, NSTextField, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString, ns_string};
use objc2_quartz_core::CALayer;
use objc2_app_kit::NSAnimatablePropertyContainer;
use objc2_foundation::NSObjectNSKeyValueCoding;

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
    /// The clock's pill: it comes in beside 🍅 while a timer is on.
    clock_box: Retained<FlippedView>,
    clock: NumericClock,
    on: Cell<bool>,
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

        let clock_box = FlippedView::new(mtm, NSRect::ZERO);
        disc(&clock_box, 18.0);
        clock_box.setAlphaValue(0.0);
        clock_box.setHidden(true);
        let clock = NumericClock::new(mtm);
        clock_box.addSubview(&clock.view);
        view.addSubview(&clock_box);
        let skip = {
            let sink = sink.clone();
            symbol_button(mtm, "forward.end.fill", "Пропустить (⌘])", retained, move || sink(UiEvent::Skip))
        };
        let stop = {
            let sink = sink.clone();
            symbol_button(mtm, "stop.fill", "Стоп (⌘.)", retained, move || sink(UiEvent::Stop))
        };
        for b in [&skip, &stop] {
            disc(b, 18.0);
            b.setHidden(true);
            b.setAlphaValue(0.0);
            view.addSubview(b);
        }
        let row = Self { view, play, pill, clock_box, clock, on: Cell::new(false), skip, stop, stopwatch, title_w };
        row.layout();
        row
    }

    /// Every control is 36 pt tall with 8 pt between them, as drawn.
    fn layout(&self) {
        const H: f64 = 36.0;
        const GAP: f64 = 8.0;
        let mut x = 22.0 + self.title_w + 14.0;
        self.play.setFrame(NSRect::new(NSPoint::new(x, 4.0), NSSize::new(H, H)));
        x += H + GAP;
        self.pill.setFrame(NSRect::new(NSPoint::new(x, 4.0), NSSize::new(58.0, H)));
        x += 58.0 + GAP;
        let w = self.clock.width() + 2.0 * 14.0;
        self.clock_box.setFrame(NSRect::new(NSPoint::new(x, 4.0), NSSize::new(w, H)));
        self.clock.view.setFrameOrigin(NSPoint::new(14.0, (H - CLOCK_H) / 2.0));
        x += w + GAP;
        for b in [&self.skip, &self.stop] {
            b.setFrame(NSRect::new(NSPoint::new(x, 4.0), NSSize::new(H, H)));
            if !b.isHidden() {
                x += H + GAP;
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
        let image = crate::window::symbol(name, tip).and_then(|i| {
            let config = objc2_app_kit::NSImageSymbolConfiguration::configurationWithPointSize_weight(
                15.0,
                unsafe { objc2_app_kit::NSFontWeightSemibold },
            );
            i.imageWithSymbolConfiguration(&config)
        });
        self.play.setImage(image.as_deref());
        self.play.setToolTip(Some(&NSString::from_str(tip)));
        let was = self.on.replace(on);
        if on {
            // The first time on, the digits are there at once; then each one that
            // changes rolls over.
            self.clock.set(&format_clock(t.clock_ms), was);
        }
        let skip = on && t.can_skip;
        let stop = t.can_stop;
        let shown = [(&*self.clock_box as &NSView, on), (&self.skip, skip), (&self.stop, stop)];
        for (v, want) in shown {
            if want && v.isHidden() {
                v.setHidden(false);
                v.setAlphaValue(0.0);
            }
        }
        self.layout();
        crate::window::animate(true, 0.25, || {
            for (v, want) in shown {
                v.animator().setAlphaValue(if want { 1.0 } else { 0.0 });
            }
        });
        for (v, want) in shown {
            if !want {
                let v = objc2::rc::Weak::from_retained(&objc2::Message::retain(v));
                let block = block2::RcBlock::new(move |_t: std::ptr::NonNull<objc2_foundation::NSTimer>| {
                    if let Some(v) = v.load()
                        && v.alphaValue() < 0.01
                    {
                        v.setHidden(true);
                    }
                });
                unsafe {
                    objc2_foundation::NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.3, false, &block);
                }
            }
        }
    }
}

const CLOCK_H: f64 = 22.0;
const CLOCK_SIZE: f64 = 17.0;

/// The clock as macOS shows a numeric text transition: the characters sit in
/// fixed slots, and a digit that changes slides out upwards, fading and
/// blurring, as the new one comes up from below.
struct NumericClock {
    view: Retained<FlippedView>,
    mtm: MainThreadMarker,
    chars: RefCell<Vec<(char, Retained<NSTextField>)>>,
}

impl NumericClock {
    fn new(mtm: MainThreadMarker) -> Self {
        let view = FlippedView::new(mtm, NSRect::new(NSPoint::ZERO, NSSize::new(0.0, CLOCK_H)));
        view.setWantsLayer(true);
        if let Some(l) = view.layer() {
            l.setMasksToBounds(true);
        }
        Self { view, mtm, chars: RefCell::new(Vec::new()) }
    }

    fn glyph(&self, c: char) -> Retained<NSTextField> {
        let l = NSTextField::labelWithString(&NSString::from_str(&c.to_string()), self.mtm);
        l.setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(CLOCK_SIZE, unsafe { NSFontWeightMedium })));
        l.setTextColor(Some(&srgb(0xed, 1.0)));
        l.setWantsLayer(true);
        l.setLayerUsesCoreImageFilters(true);
        l
    }

    fn advance(c: char) -> f64 {
        if c.is_ascii_digit() { 10.4 } else { 5.6 }
    }

    fn width(&self) -> f64 {
        self.chars.borrow().iter().map(|(c, _)| Self::advance(*c)).sum::<f64>().ceil()
    }

    fn set(&self, text: &str, animated: bool) {
        let new: Vec<char> = text.chars().collect();
        let mut chars = self.chars.borrow_mut();
        let same_shape = chars.len() == new.len();
        let mut x = 0.0;
        let mut next = Vec::with_capacity(new.len());
        for (i, c) in new.iter().enumerate() {
            let w = Self::advance(*c);
            let slot = NSRect::new(NSPoint::new(x - 2.0, 0.0), NSSize::new(w + 4.0, CLOCK_H));
            match chars.get(i) {
                Some((old, label)) if *old == *c => {
                    label.setFrame(slot);
                    next.push((*c, label.clone()));
                }
                prev => {
                    let label = self.glyph(*c);
                    self.view.addSubview(&label);
                    if animated && same_shape {
                        roll(&label, prev.map(|(_, l)| l.clone()), slot);
                    } else {
                        label.setFrame(slot);
                        if let Some((_, l)) = prev {
                            l.removeFromSuperview();
                        }
                    }
                    next.push((*c, label));
                }
            }
            x += w;
        }
        for (_, l) in chars.iter().skip(new.len()) {
            l.removeFromSuperview();
        }
        *chars = next;
        drop(chars);
        let w = self.width();
        self.view.setFrameSize(NSSize::new(w, CLOCK_H));
    }
}

/// The new glyph comes up from below into `slot` as the old one leaves upwards.
fn roll(new: &NSTextField, old: Option<Retained<NSTextField>>, slot: NSRect) {
    const SHIFT: f64 = 9.0;
    let below = NSRect::new(NSPoint::new(slot.origin.x, slot.origin.y + SHIFT), slot.size);
    let above = NSRect::new(NSPoint::new(slot.origin.x, slot.origin.y - SHIFT), slot.size);
    new.setFrame(below);
    new.setAlphaValue(0.0);
    let new_r = objc2::Message::retain(new);
    let old_c = old.clone();
    crate::window::animate_with_completion(
        0.3,
        || {
            new_r.animator().setFrame(slot);
            new_r.animator().setAlphaValue(1.0);
            if let Some(o) = &old_c {
                o.animator().setFrame(above);
                o.animator().setAlphaValue(0.0);
            }
        },
        move || {
            if let Some(o) = &old {
                o.removeFromSuperview();
            }
        },
    );
    animate_blur(new, 3.0, 0.0);
    if let Some(o) = &old_c {
        animate_blur(o, 0.0, 3.0);
    }
}

/// Blurs `v` from `from` to `to` points over the roll, on a filter of its layer.
fn animate_blur(v: &NSView, from: f64, to: f64) {
    use objc2_quartz_core::{CABasicAnimation, CAMediaTiming};
    let Some(layer) = v.layer() else { return };
    let Some(f) = crate::style::gaussian(to) else { return };
    unsafe { f.setValue_forKey(Some(ns_string!("blur")), ns_string!("name")) };
    let filters = objc2_foundation::NSArray::from_retained_slice(&[Retained::into_super(Retained::into_super(f))]);
    unsafe { layer.setFilters(Some(&filters)) };
    let a = CABasicAnimation::animationWithKeyPath(Some(ns_string!("filters.blur.inputRadius")));
    unsafe {
        a.setFromValue(Some(&objc2_foundation::NSNumber::new_f64(from)));
        a.setToValue(Some(&objc2_foundation::NSNumber::new_f64(to)));
    }
    a.setDuration(0.3);
    layer.addAnimation_forKey(&a, Some(ns_string!("numeric.blur")));
}
