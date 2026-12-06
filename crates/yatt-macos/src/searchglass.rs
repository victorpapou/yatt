//! The toolbar's search: a glass button with a magnifier that stretches
//! into a field on the motion engine's spring and folds back when left
//! empty. At rest it is the system's own interactive glass button: it
//! lights under the press and stretches when pulled.

use std::cell::Cell;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSButton, NSColor, NSFont, NSGlassEffectView, NSTextField, NSView, NSFocusRingType};
use objc2_foundation::{ns_string, NSPoint, NSRect, NSSize};

use crate::animation::{clock::{Clock, DisplayClock}, tuning, value::Animated};
use crate::classes::{ActionTarget, FlippedView, PassView};

/// The folded button and the open field.
pub const FOLDED: f64 = 36.0;
pub const OPEN: f64 = 220.0;
const H: f64 = 36.0;

pub struct SearchGlass {
    /// The toolbar item's view: as wide as the open field, the glass at its
    /// right; the rest lets clicks through to the bar.
    pub host: Retained<PassView>,
    glass: Retained<NSGlassEffectView>,
    pub field: Retained<NSTextField>,
    motion: Animated,
    open: Cell<bool>,
    _keep: Vec<Retained<objc2::runtime::AnyObject>>,
}

impl SearchGlass {
    /// `on_text`: every keystroke's text (an empty string when cleared).
    pub fn new(mtm: MainThreadMarker, on_text: impl Fn(String) + 'static) -> Rc<Self> {
        let host = PassView::new(mtm);
        host.setFrame(NSRect::new(NSPoint::ZERO, NSSize::new(OPEN, H)));
        let glass = NSGlassEffectView::new(mtm);
        glass.setCornerRadius(H / 2.0);
        glass.setFrame(NSRect::new(NSPoint::new(OPEN - FOLDED, 0.0), NSSize::new(FOLDED, H)));
        unsafe {
            use objc2::{msg_send, sel};
            let ok: bool = msg_send![&*glass, respondsToSelector: sel!(setEffectIsInteractive:)];
            if ok {
                let _: () = msg_send![&*glass, setEffectIsInteractive: true];
            }
        }
        let content = FlippedView::new(mtm, NSRect::new(NSPoint::ZERO, NSSize::new(FOLDED, H)));
        content.setAutoresizingMask(
            objc2_app_kit::NSAutoresizingMaskOptions::ViewWidthSizable | objc2_app_kit::NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        glass.setContentView(Some(&content));

        let field = NSTextField::new(mtm);
        field.setBordered(false);
        field.setBezeled(false);
        field.setDrawsBackground(false);
        field.setFocusRingType(NSFocusRingType::None);
        field.setFont(Some(&NSFont::systemFontOfSize(13.0)));
        field.setTextColor(Some(&NSColor::labelColor()));
        field.setPlaceholderAttributedString(Some(&placeholder("Поиск")));
        field.setFrame(NSRect::new(NSPoint::new(32.0, (H - 17.0) / 2.0), NSSize::new(OPEN - 32.0 - 14.0, 17.0)));
        field.setAlphaValue(0.0);
        field.setContinuous(true);
        unsafe { field.cell().map(|c| c.setScrollable(true)) };
        content.addSubview(&field);

        let mag = unsafe { NSButton::buttonWithTitle_target_action(ns_string!(""), None, None, mtm) };
        mag.setBordered(false);
        {
            let w = objc2::rc::Weak::from_retained(&mag);
            crate::style::themed(move || if let Some(b) = w.load() { b.setImage(crate::window::ink_symbol("magnifyingglass", "Поиск", true).as_deref()) });
        }
        mag.setFrame(NSRect::new(NSPoint::ZERO, NSSize::new(FOLDED, H)));
        mag.setToolTip(Some(ns_string!("Поиск (⌘F)")));
        content.addSubview(&mag);

        let clock: Rc<dyn Clock> = Rc::new(DisplayClock::new(&host));
        let (g, f) = (glass.clone(), field.clone());
        // Open, the magnifier is the field's small one (13 pt against the
        // button's 16): it shrinks with the same spring.
        let shrink = crate::animation::bind::scale(&mag);
        let motion = Animated::new(clock, tuning::SEARCH, 0.0, move |p| {
            let w = FOLDED + (OPEN - FOLDED) * p;
            g.setFrame(NSRect::new(NSPoint::new(OPEN - w, 0.0), NSSize::new(w, H)));
            f.setAlphaValue(((p - 0.35) / 0.65).clamp(0.0, 1.0));
            // Folded, the field takes no clicks.
            f.setHidden(p < 0.01);
            shrink(1.0 - (1.0 - 13.0 / 16.0) * p.clamp(0.0, 1.0));
        });

        let this = Rc::new_cyclic(|weak: &std::rc::Weak<SearchGlass>| {
            let mut keep: Vec<Retained<objc2::runtime::AnyObject>> = Vec::new();
            let w = weak.clone();
            let press = ActionTarget::new(mtm, move || {
                if let Some(s) = w.upgrade() {
                    s.expand();
                }
            });
            unsafe {
                mag.setTarget(Some(&press));
                mag.setAction(Some(ActionTarget::sel()));
            }
            keep.push(Retained::into_super(Retained::into_super(press)));
            // Every change of the text, typed or pasted, narrows the board.
            let on_text = Rc::new(on_text);
            let (f2, cb) = (field.clone(), on_text.clone());
            let typed = ActionTarget::new(mtm, move || cb(f2.stringValue().to_string()));
            unsafe {
                field.setTarget(Some(&typed));
                field.setAction(Some(ActionTarget::sel()));
            }
            keep.push(Retained::into_super(Retained::into_super(typed)));
            let f3 = field.clone();
            let changed = block2::RcBlock::new(move |_n: std::ptr::NonNull<objc2_foundation::NSNotification>| {
                on_text(f3.stringValue().to_string());
            });
            let token = unsafe {
                objc2_foundation::NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                    Some(objc2_app_kit::NSControlTextDidChangeNotification),
                    Some(&field),
                    None,
                    &changed,
                )
            };
            let token: Retained<objc2::runtime::AnyObject> = token.into();
            keep.push(token);
            host.addSubview(&glass);
            SearchGlass { host: host.clone(), glass: glass.clone(), field: field.clone(), motion, open: Cell::new(false), _keep: keep }
        });
        this.install_monitor();
        this
    }

    /// Stretches into the field and gives it the cursor.
    pub fn expand(&self) {
        if !self.open.replace(true) {
            self.motion.to(1.0, None);
        }
        if let Some(w) = self.field.window() {
            w.makeFirstResponder(Some(&self.field));
        }
    }

    /// Folds back to the button.
    pub fn fold(&self) {
        if self.open.replace(false) {
            self.motion.to(0.0, None);
        }
    }

    fn editing(&self) -> bool {
        self.field.currentEditor().is_some()
    }

    /// A click outside the open field ends editing (an empty field folds);
    /// Esc clears it, shows the whole board and folds.
    fn install_monitor(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        let block = block2::RcBlock::new(move |e: std::ptr::NonNull<objc2_app_kit::NSEvent>| -> *mut objc2_app_kit::NSEvent {
            let ev = unsafe { e.as_ref() };
            let pass = e.as_ptr();
            let Some(s) = weak.upgrade() else { return pass };
            if !s.editing() {
                return pass;
            }
            let Some(win) = s.field.window() else { return pass };
            if ev.r#type() == objc2_app_kit::NSEventType::KeyDown {
                if ev.keyCode() == 53 {
                    s.field.setStringValue(ns_string!(""));
                    unsafe { s.field.sendAction_to(s.field.action(), s.field.target().as_deref()) };
                    win.makeFirstResponder(None);
                    s.fold();
                    return std::ptr::null_mut();
                }
                return pass;
            }
            let r = s.glass.convertRect_toView(s.glass.bounds(), None);
            let p = ev.locationInWindow();
            let inside = p.x >= r.origin.x && p.x <= r.origin.x + r.size.width && p.y >= r.origin.y && p.y <= r.origin.y + r.size.height;
            let same = ev.window(MainThreadMarker::new().expect("main")).is_some_and(|w| std::ptr::eq(&*w, &*win));
            if !inside || !same {
                let empty = s.field.stringValue().to_string().is_empty();
                win.makeFirstResponder(None);
                if empty {
                    s.fold();
                }
            }
            pass
        });
        let mask = objc2_app_kit::NSEventMask::LeftMouseDown | objc2_app_kit::NSEventMask::RightMouseDown | objc2_app_kit::NSEventMask::KeyDown;
        let m = unsafe { objc2_app_kit::NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &block) };
        std::mem::forget(m);
    }
}

fn placeholder(s: &str) -> Retained<objc2_foundation::NSAttributedString> {
    use objc2_foundation::{NSAttributedString, NSDictionary, NSString};
    let color = NSColor::tertiaryLabelColor();
    let font = NSFont::systemFontOfSize(13.0);
    let keys: [&objc2_foundation::NSAttributedStringKey; 2] = unsafe { [objc2_app_kit::NSForegroundColorAttributeName, objc2_app_kit::NSFontAttributeName] };
    let vals: [&objc2::runtime::AnyObject; 2] = [&color, &font];
    let attrs = NSDictionary::from_slices(&keys, &vals);
    unsafe { NSAttributedString::initWithString_attributes(<NSAttributedString as objc2::AnyThread>::alloc(), &NSString::from_str(s), Some(&attrs)) }
}
