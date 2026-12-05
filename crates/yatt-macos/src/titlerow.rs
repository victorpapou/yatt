//! The row under the titlebar, as in the design: the large «Мои задачи», a round
//! ▶ (the stopwatch; ⏸ while it runs), the 🍅 pill with its lengths menu, and,
//! only while a timer is on, the clock with skip and stop.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSButton, NSColor, NSFont, NSFontWeightBold, NSFontWeightMedium,
    NSTextField, NSView,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString, ns_string};
use objc2_quartz_core::CALayer;
use objc2_app_kit::NSAnimatablePropertyContainer;
use objc2_foundation::NSObjectNSKeyValueCoding;

use crate::classes::{ActionTarget, FlippedView, HoverView};
use crate::durations::Durations;
use crate::model::{TimerSnap, UiEvent, format_clock};
use crate::window::Sink;

/// The row's height: the title's 44 pt and 16 pt under it.
pub const TITLE_ROW_H: f64 = 60.0;

pub struct TitleRow {
    pub view: Retained<FlippedView>,
    title: Retained<NSTextField>,
    /// The running timer's digits, drawn where the title stands.
    clock_box: Retained<FlippedView>,
    clock: NumericClock,
    on: Cell<bool>,
    play_box: Retained<HoverView>,
    play: Retained<NSButton>,
    pill: Retained<HoverView>,
    /// What ▶ does now.
    stopwatch: Rc<Cell<bool>>,
    /// Which mode's button is shown: (▶, 🍅).
    modes: Cell<(bool, bool)>,
    title_w: f64,
}

fn srgb(v: u8, a: f64) -> Retained<NSColor> {
    let c = v as f64 / 255.0;
    NSColor::colorWithSRGBRed_green_blue_alpha(c, c, c, a)
}

/// A control's capsule: the drawn disc fill with a hover wash inside. Frames go
/// on the returned view; whatever is added to it next sits above the fill and
/// the wash.
fn capsule(mtm: MainThreadMarker, radius: f64) -> Retained<HoverView> {
    let view = HoverView::new(mtm);
    let fill =
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable;
    let bg = FlippedView::new(mtm, NSRect::ZERO);
    bg.setWantsLayer(true);
    bg.setAutoresizingMask(fill);
    if let Some(layer) = bg.layer() {
        let layer: &CALayer = &layer;
        layer.setBackgroundColor(Some(&NSColor::colorWithWhite_alpha(1.0, 0.07).CGColor()));
        layer.setCornerRadius(radius);
        layer.setCornerCurve(unsafe { objc2_quartz_core::kCACornerCurveContinuous });
    }
    view.addSubview(&bg);
    let wash = FlippedView::new(mtm, NSRect::ZERO);
    wash.setWantsLayer(true);
    wash.setAutoresizingMask(fill);
    if let Some(layer) = wash.layer() {
        let layer: &CALayer = &layer;
        layer.setBackgroundColor(Some(&NSColor::colorWithWhite_alpha(1.0, 0.12).CGColor()));
        layer.setCornerRadius(radius);
        layer.setCornerCurve(unsafe { objc2_quartz_core::kCACornerCurveContinuous });
    }
    wash.setAlphaValue(0.0);
    view.addSubview(&wash);
    {
        let wash = wash.clone();
        *view.ivars().on_hover.borrow_mut() = Some(Box::new(move |inside| {
            let wash = wash.clone();
            crate::window::animate(true, crate::motion::SOFTEN_SECS, move || {
                wash.animator().setAlphaValue(if inside { 1.0 } else { 0.0 });
            });
        }));
    }
    view
}

/// Sizes `b` to fill the capsule it was added to.
fn fill(b: &NSButton) {
    b.setFrame(NSRect::ZERO);
    b.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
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

        // While a timer runs its digits take the title's place, big.
        let clock_box = FlippedView::new(mtm, NSRect::ZERO);
        clock_box.setHidden(true);
        clock_box.setAlphaValue(0.0);
        let clock = NumericClock::new(mtm);
        clock_box.addSubview(&clock.view);
        view.addSubview(&clock_box);

        let stopwatch = Rc::new(Cell::new(true));
        let play_box = capsule(mtm, 18.0);
        let play = {
            let (sink, stopwatch) = (sink.clone(), stopwatch.clone());
            symbol_button(mtm, "play.fill", "Секундомер", retained, move || {
                sink(if stopwatch.get() { UiEvent::StartStopwatch } else { UiEvent::StartPause })
            })
        };
        fill(&play);
        play_box.addSubview(&play);
        view.addSubview(&play_box);

        let pill = capsule(mtm, 18.0);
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

        let row = Self {
            view,
            title,
            clock_box,
            clock,
            on: Cell::new(false),
            play_box,
            play,
            pill,
            stopwatch,
            modes: Cell::new((true, true)),
            title_w,
        };
        row.clock_box.setFrameOrigin(NSPoint::new(22.0, 0.0));
        row.layout(false);
        row
    }

    /// Every control is 36 pt tall with 8 pt between them, as drawn. The
    /// buttons stand after whatever leads the row now (the title or the
    /// clock) and only the shown mode's buttons take room.
    fn layout(&self, animated: bool) {
        const H: f64 = 36.0;
        const GAP: f64 = 8.0;
        let lead = if self.on.get() { self.clock.width() } else { self.title_w };
        let (play, _) = self.modes.get();
        let mut x = 22.0 + lead + 14.0;
        let play_f = NSRect::new(NSPoint::new(x, 4.0), NSSize::new(H, H));
        if play {
            x += H + GAP;
        }
        let pill_f = NSRect::new(NSPoint::new(x, 4.0), NSSize::new(58.0, H));
        // The running clock stands where the title does, as big.
        let cw = self.clock.width().max(1.0);
        self.clock_box.setFrameSize(NSSize::new(cw, 44.0));
        self.clock.view.setFrameOrigin(NSPoint::new(0.0, (44.0 - CLOCK_H) / 2.0));
        crate::window::animate(animated && !crate::motion::reduce_motion(), SWAP_SECS, || {
            if animated {
                self.play_box.animator().setFrame(play_f);
                self.pill.animator().setFrame(pill_f);
            } else {
                self.play_box.setFrame(play_f);
                self.pill.setFrame(pill_f);
            }
        });
    }

    pub fn update(&self, t: &TimerSnap) {
        use yatt_platform::MenuBarTimer;
        // The clock only while a timer runs; idle or paused, the title.
        let on = t.running;
        let (stopwatch_on, pomodoro_on) = match t.menu_bar {
            MenuBarTimer::Idle => (false, false),
            MenuBarTimer::Stopwatch { .. } => (true, false),
            MenuBarTimer::Pomodoro { .. } => (false, true),
        };
        // One mode at a time: while one runs, the other's button is gone.
        let modes = (!pomodoro_on, !stopwatch_on);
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
        let old_modes = self.modes.replace(modes);
        let changed = was != on || old_modes != modes;
        // The title and the clock trade places as one discrete text change:
        // the old rolls up, fading and blurring, the new comes up from below.
        if was != on {
            let (out, inn): (&NSView, &NSView) =
                if on { (&self.title, &self.clock_box) } else { (&self.clock_box, &self.title) };
            swap(out, inn);
        }
        for (v, want, old) in [
            (&*self.play_box as &NSView, modes.0, old_modes.0),
            (&self.pill, modes.1, old_modes.1),
        ] {
            if want != old {
                fade(v, want);
            }
        }
        self.layout(changed);
    }
}

const SWAP_SECS: f64 = 0.35;

/// Rests a view of the row at its place: the title's line.
fn home(v: &NSView) -> NSPoint {
    let f = v.frame();
    NSPoint::new(22.0, if f.size.height > 43.0 { 0.0 } else { 1.0 })
}

/// `out` leaves upwards and `inn` comes up from below, both fading and blurring.
fn swap(out: &NSView, inn: &NSView) {
    const SHIFT: f64 = 16.0;
    let (oh, ih) = (home(out), home(inn));
    inn.setHidden(false);
    inn.setWantsLayer(true);
    out.setWantsLayer(true);
    if crate::motion::reduce_motion() {
        inn.setFrameOrigin(ih);
        inn.setAlphaValue(1.0);
        out.setAlphaValue(0.0);
        out.setHidden(true);
        return;
    }
    inn.setFrameOrigin(NSPoint::new(ih.x, ih.y + SHIFT));
    inn.setAlphaValue(0.0);
    let (o, i) = (objc2::Message::retain(out), objc2::Message::retain(inn));
    let gone = o.clone();
    crate::window::animate_with_completion(
        SWAP_SECS,
        || {
            i.animator().setFrameOrigin(ih);
            i.animator().setAlphaValue(1.0);
            o.animator().setFrameOrigin(NSPoint::new(oh.x, oh.y - SHIFT));
            o.animator().setAlphaValue(0.0);
        },
        move || {
            if gone.alphaValue() < 0.01 {
                gone.setHidden(true);
                gone.setFrameOrigin(oh);
            }
        },
    );
    animate_blur(inn, 4.0, 0.0);
    animate_blur(out, 0.0, 4.0);
}

/// Shows or hides a button of the row, fading and scaling about its centre.
fn fade(v: &NSView, show: bool) {
    v.setWantsLayer(true);
    if show {
        v.setHidden(false);
    }
    let r = objc2::Message::retain(v);
    let done = r.clone();
    crate::window::animate_with_completion(
        if crate::motion::reduce_motion() { 0.0 } else { SWAP_SECS },
        || r.animator().setAlphaValue(if show { 1.0 } else { 0.0 }),
        move || {
            if !show && done.alphaValue() < 0.01 {
                done.setHidden(true);
            }
        },
    );
    if let Some(layer) = v.layer() {
        use objc2_quartz_core::{CABasicAnimation, CAMediaTiming};
        let a = CABasicAnimation::animationWithKeyPath(Some(ns_string!("transform.scale")));
        let (from, to) = if show { (0.8, 1.0) } else { (1.0, 0.8) };
        unsafe {
            a.setFromValue(Some(&objc2_foundation::NSNumber::new_f64(from)));
            a.setToValue(Some(&objc2_foundation::NSNumber::new_f64(to)));
        }
        a.setDuration(SWAP_SECS);
        a.setRemovedOnCompletion(false);
        a.setFillMode(unsafe { objc2_quartz_core::kCAFillModeForwards });
        layer.addAnimation_forKey(&a, Some(ns_string!("row.scale")));
        if show {
            // Settle at full size for good once it is in.
            layer.removeAnimationForKey(ns_string!("row.scale.rest"));
        }
    }
}

const CLOCK_H: f64 = 42.0;
const CLOCK_SIZE: f64 = 34.0;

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
        l.setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(CLOCK_SIZE, unsafe { NSFontWeightBold })));
        l.setTextColor(Some(&srgb(0xed, 1.0)));
        l.setWantsLayer(true);
        l.setLayerUsesCoreImageFilters(true);
        l
    }

    fn advance(c: char) -> f64 {
        if c.is_ascii_digit() { 20.9 } else { 11.2 }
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
    const SHIFT: f64 = 13.0;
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
