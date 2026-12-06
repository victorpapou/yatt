//! A dropdown in the manner of Radian's: a glass popover of rows, one
//! highlight (the selector) that glides to the row under the pointer instead
//! of each row lighting on its own, a check at the chosen row.

use std::cell::RefCell;
use std::rc::Rc;

use objc2::{DefinedClass, MainThreadMarker};
use objc2::rc::Retained;
use objc2_app_kit::{
    NSAnimationContext, NSButton, NSColor, NSFont, NSImageView, NSTextField, NSView,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use crate::classes::{ActionTarget, FlippedView, HoverView};

use objc2::runtime::{AnyClass, AnyObject};
use objc2::{define_class, msg_send, MainThreadOnly};
use objc2_app_kit::{NSBezierPath, NSResponder};
use objc2::runtime::NSObject;

const MIN_RADIUS: f64 = 8.0;
/// The menu's own round: half the avatar's 36 pt.
const RADIUS: f64 = 18.0;
/// From the anchor's bottom to the menu's top.
const GAP: f64 = 6.0;
/// The scale it shrinks into its corner to.
const CLOSED_SCALE: f64 = 0.35;
/// Room round the glass in its panel, so the glass's shadow is never cut
/// square by the panel's edge.
const MARGIN: f64 = 30.0;

define_class!(
    // SAFETY: NSPanel has no subclassing requirements; no Drop impl.
    #[unsafe(super(objc2_app_kit::NSPanel, objc2_app_kit::NSWindow, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    /// A borderless panel that still takes the keyboard (rows hover only in
    /// the key window).
    pub struct KeyPanel;

    impl KeyPanel {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> bool {
            true
        }
    }
);

define_class!(
    // SAFETY: NSView has no subclassing requirements; no Drop impl.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    /// The selector: its corners are concentric with its container's (the
    /// system's container-concentric radius, macOS 27), so at the first and
    /// last rows they follow the popover's own round, elsewhere the minimum.
    pub struct ConcentricView;

    impl ConcentricView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method_id(cornerConfiguration))]
        fn corner_configuration(&self) -> Option<Retained<AnyObject>> {
            concentric_config()
        }


    }
);

fn concentric_config() -> Option<Retained<AnyObject>> {
    let conf = AnyClass::get(c"NSViewCornerConfiguration")?;
    let rad = AnyClass::get(c"NSViewCornerRadius")?;
    unsafe {
        let r: Retained<AnyObject> = msg_send![rad, containerConcentricRadiusWithMinimum: MIN_RADIUS];
        msg_send![conf, configurationWithRadius: &*r]
    }
}

fn radii(v: &NSView) -> Option<(f64, f64, f64, f64)> {
    unsafe {
        let ok: bool = msg_send![v, respondsToSelector: objc2::sel!(effectiveCornerRadii)];
        if !ok {
            return None;
        }
        let r: Option<Retained<AnyObject>> = msg_send![v, effectiveCornerRadii];
        let r = r?;
        let tl: f64 = msg_send![&*r, topLeft];
        let tr: f64 = msg_send![&*r, topRight];
        let bl: f64 = msg_send![&*r, bottomLeft];
        let br: f64 = msg_send![&*r, bottomRight];
        Some((tl, tr, bl, br))
    }
}

impl ConcentricView {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        let v: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        v.setLayerContentsRedrawPolicy(objc2_app_kit::NSViewLayerContentsRedrawPolicy::DuringViewResize);
        v
    }
}

const ROW_H: f64 = 32.0;
const PAD: f64 = 6.0;
const WIDTH: f64 = 200.0;

pub struct GlassMenu {
    panel: Retained<KeyPanel>,
    holder: Retained<NSView>,
    /// The state the menu is animating to.
    open: std::cell::Cell<bool>,
    /// The same, shared with the shut animation's completion.
    open_flag: Rc<std::cell::Cell<bool>>,
    /// The anchor on screen: a click on it is its own action's, not "elsewhere".
    anchor_rect: RefCell<NSRect>,
    /// The trigger's centre in the glass's coordinates: what it grows from.
    pivot: Rc<std::cell::Cell<NSPoint>>,
    monitor: RefCell<Option<Retained<AnyObject>>>,
    checks: Vec<Retained<NSImageView>>,
    selector: Retained<ConcentricView>,
    motion: RefCell<Option<crate::animation::value::Animated>>,
    leading: bool,
    _keep: Vec<Retained<objc2::runtime::AnyObject>>,
}

impl GlassMenu {
    /// `rows`: each row's title and what choosing it does.
    pub fn new(mtm: MainThreadMarker, rows: Vec<(String, Box<dyn Fn()>)>) -> Rc<Self> {
        Self::aligned(mtm, rows, false)
    }

    /// `leading`: its left edge on the trigger's left edge (bottom start),
    /// for a trigger at the window's leading side; else bottom end.
    pub fn aligned(mtm: MainThreadMarker, rows: Vec<(String, Box<dyn Fn()>)>, leading: bool) -> Rc<Self> {
        let h = PAD * 2.0 + ROW_H * rows.len() as f64;
        // As wide as its longest title needs (label inset 10, check room 40).
        let font = NSFont::systemFontOfSize(13.0);
        let widest = rows.iter().map(|(t, _)| {
            let l = NSTextField::labelWithString(&NSString::from_str(t), mtm);
            l.setFont(Some(&font));
            l.fittingSize().width.ceil()
        }).fold(0.0, f64::max);
        let w = WIDTH.max(widest + 50.0 + PAD * 2.0);
        let root = FlippedView::new(mtm, NSRect::new(NSPoint::ZERO, NSSize::new(w, h)));
        // The selector: one rounded fill, gliding between rows.
        let selector = ConcentricView::new(mtm);
        selector.setWantsLayer(true);
        // Continuous corners, concentric with the panel: its 18 less the
        // 6 pt inset.
        if let Some(l) = selector.layer() {
            l.setBackgroundColor(Some(&NSColor::colorWithWhite_alpha(1.0, 0.12).CGColor()));
            crate::style::round(&l, RADIUS - PAD);
        }
        selector.setAlphaValue(0.0);
        root.addSubview(&selector);
        let mut keep: Vec<Retained<objc2::runtime::AnyObject>> = Vec::new();
        let mut checks = Vec::new();
        let this_cell: Rc<RefCell<Option<std::rc::Weak<GlassMenu>>>> = Rc::new(RefCell::new(None));
        for (i, (title, action)) in rows.into_iter().enumerate() {
            let frame = NSRect::new(NSPoint::new(PAD, PAD + ROW_H * i as f64), NSSize::new(w - PAD * 2.0, ROW_H));
            let row = HoverView::new(mtm);
            row.setFrame(frame);
            {
                let selector = selector.clone();
                *row.ivars().on_hover.borrow_mut() = Some(Box::new(move |inside| {
                    let first = selector.alphaValue() < 0.01;
                    if inside && first {
                        selector.setFrame(frame);
                    }
                    selector.setNeedsDisplay(true);
                    let selector = selector.clone();
                    NSAnimationContext::runAnimationGroup(&block2::RcBlock::new(move |ctx: std::ptr::NonNull<NSAnimationContext>| {
                        let ctx = unsafe { ctx.as_ref() };
                        ctx.setDuration(0.18);
                        ctx.setAllowsImplicitAnimation(true);
                        if inside {
                            selector.setFrame(frame);
                            selector.setAlphaValue(1.0);
                        } else {
                            selector.setAlphaValue(0.0);
                        }
                    }));
                }));
            }
            let label = NSTextField::labelWithString(&NSString::from_str(&title), mtm);
            label.setFont(Some(&NSFont::systemFontOfSize(13.0)));
            label.setTextColor(Some(&crate::style::control_ink()));
            label.setFrame(NSRect::new(NSPoint::new(10.0, 7.0), NSSize::new(frame.size.width - 40.0, 18.0)));
            row.addSubview(&label);
            let check = NSImageView::new(mtm);
            if let Some(img) = objc2_app_kit::NSImage::imageWithSystemSymbolName_accessibilityDescription(objc2_foundation::ns_string!("checkmark"), None) {
                check.setImage(Some(&img));
            }
            check.setContentTintColor(Some(&crate::style::control_ink()));
            check.setFrame(NSRect::new(NSPoint::new(frame.size.width - 28.0, 8.0), NSSize::new(16.0, 16.0)));
            check.setHidden(true);
            row.addSubview(&check);
            checks.push(check);
            // The whole row is the button.
            let cell = this_cell.clone();
            let target = ActionTarget::new(mtm, move || {
                action();
                if let Some(m) = cell.borrow().as_ref().and_then(|w| w.upgrade()) {
                    m.close();
                }
            });
            let b = unsafe { NSButton::buttonWithTitle_target_action(objc2_foundation::ns_string!(""), Some(&target), Some(ActionTarget::sel()), mtm) };
            b.setBordered(false);
            b.setTransparent(true);
            b.setFrame(NSRect::new(NSPoint::ZERO, frame.size));
            row.addSubview(&b);
            keep.push(Retained::into_super(Retained::into_super(target)));
            root.addSubview(&row);
        }
        // The menu's own panel: no arrow, the system's glass rounded 18.
        let panel: Retained<KeyPanel> = unsafe {
            msg_send![KeyPanel::alloc(mtm), initWithContentRect: NSRect::new(NSPoint::ZERO, NSSize::new(w + MARGIN * 2.0, h + MARGIN * 2.0)),
                styleMask: objc2_app_kit::NSWindowStyleMask::Borderless | objc2_app_kit::NSWindowStyleMask::NonactivatingPanel,
                backing: objc2_app_kit::NSBackingStoreType::Buffered, defer: false]
        };
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        // The window's own shadow is square (drawn round the panel, not the
        // glass); the glass casts its own.
        panel.setHasShadow(false);
        panel.setLevel(objc2_app_kit::NSPopUpMenuWindowLevel);
        unsafe { panel.setReleasedWhenClosed(false) };
        panel.setHidesOnDeactivate(true);
        panel.setRestorable(false);
        panel.orderOut(None);
        if std::env::var_os("YATT_TBDBG").is_some() {
            eprintln!("glassmenu panel visible at birth: {}", panel.isVisible());
        }
        let glass = objc2_app_kit::NSGlassEffectView::new(mtm);
        glass.setCornerRadius(RADIUS);
        unsafe {
            let ok: bool = msg_send![&*glass, respondsToSelector: objc2::sel!(set_useReducedShadowRadius:)];
            if ok {
                let _: () = msg_send![&*glass, set_useReducedShadowRadius: true];
            }
        }
        glass.setFrame(NSRect::new(NSPoint::new(MARGIN, MARGIN), NSSize::new(w, h)));
        glass.setContentView(Some(&root));
        let holder = NSView::new(mtm);
        holder.setFrame(NSRect::new(NSPoint::ZERO, NSSize::new(w + MARGIN * 2.0, h + MARGIN * 2.0)));
        holder.addSubview(&glass);
        panel.setContentView(Some(&holder));
        let glass_holder: Retained<NSView> = Retained::into_super(glass.clone());
        let this = Rc::new(GlassMenu { panel, holder: glass_holder, open: std::cell::Cell::new(false), open_flag: Rc::new(std::cell::Cell::new(false)), anchor_rect: RefCell::new(NSRect::ZERO), pivot: Rc::new(std::cell::Cell::new(NSPoint::new(0.0, 0.0))), monitor: RefCell::new(None), checks, selector: selector.clone(), motion: RefCell::new(None), leading, _keep: keep });
        this.motion();
        this.panel.orderOut(None);
        *this_cell.borrow_mut() = Some(Rc::downgrade(&this));
        this
    }

    /// Puts the check at row `i`.
    pub fn set_checked(&self, i: usize) {
        for (j, c) in self.checks.iter().enumerate() {
            c.setHidden(j != i);
        }
        // Dev aid: the selector shown on a row without the pointer.
        if let Some(row) = std::env::var("YATT_SELTEST").ok().and_then(|v| v.parse::<usize>().ok()) {
            self.selector.setFrame(NSRect::new(NSPoint::new(PAD, PAD + ROW_H * row as f64), NSSize::new(self.holder.bounds().size.width - PAD * 2.0, ROW_H)));
            self.selector.setAlphaValue(1.0);
            self.selector.setNeedsDisplay(true);
        }
    }

    /// The one state the menu animates to: open or shut. Each change runs
    /// from wherever the menu is now (its presented scale and opacity), on
    /// a spring, so quick clicks turn it round mid-way instead of restarting.
    fn motion(&self) -> crate::animation::value::Animated {
        use crate::animation::{clock::{Clock, DisplayClock}, tuning, value::Animated};
        self.motion.borrow_mut().get_or_insert_with(|| {
            let v = self.holder.clone();
            v.setWantsLayer(true);
            let pivot = self.pivot.clone();
            let clock: Rc<dyn Clock> = Rc::new(DisplayClock::new(&self.holder));
            let w = objc2::rc::Weak::from_retained(&v);
            // One number, 0 shut and 1 open, carries the scale and the fade.
            Animated::new(clock, tuning::MENU, 0.0, move |p| {
                let Some(v) = w.load() else { return };
                let Some(l) = v.layer() else { return };
                let s = CLOSED_SCALE + (1.0 - CLOSED_SCALE) * p;
                objc2_quartz_core::CATransaction::begin();
                objc2_quartz_core::CATransaction::setDisableActions(true);
                // Scale about the trigger's centre, wherever AppKit keeps the
                // layer's anchor (view and layer share coordinates).
                let b = v.bounds().size;
                let ap = l.anchorPoint();
                let pv = pivot.get();
                let (dx, dy) = (pv.x - ap.x * b.width, pv.y - ap.y * b.height);
                let t = objc2_quartz_core::CATransform3D::new_translation(dx, dy, 0.0).scale(s, s, 1.0).translate(-dx, -dy, 0.0);
                l.setTransform(t);
                l.setOpacity(p.clamp(0.0, 1.0) as f32);
                objc2_quartz_core::CATransaction::commit();
            })
        }).clone()
    }

    fn set_open(&self, open: bool) {
        if self.open.replace(open) == open {
            return;
        }
        let motion = self.motion();
        if open {
            self.panel.setAlphaValue(1.0);
            self.panel.makeKeyAndOrderFront(None);
        }
        let done: Option<Box<dyn FnOnce()>> = if open {
            None
        } else {
            let (panel, selector, still_open) = (self.panel.clone(), self.selector.clone(), self.open_flag.clone());
            Some(Box::new(move || {
                if !still_open.get() {
                    panel.orderOut(None);
                    selector.setAlphaValue(0.0);
                }
            }))
        };
        motion.to(if open { 1.0 } else { 0.0 }, done);
    }

    pub fn close(&self) {
        if let Some(m) = self.monitor.borrow_mut().take() {
            unsafe { objc2_app_kit::NSEvent::removeMonitor(&m) };
        }
        self.open_flag.set(false);
        self.set_open(false);
    }

    /// Opens under `anchor`, the menu's right edge on the anchor's right
    /// edge (bottom end); or shuts it if open.
    pub fn toggle(self: &Rc<Self>, anchor: &NSView) {
        if self.open.get() {
            self.close();
            return;
        }
        let Some(win) = anchor.window() else { return };
        let r = win.convertRectToScreen(anchor.convertRect_toView(anchor.bounds(), None));
        *self.anchor_rect.borrow_mut() = r;
        // Placed only when it is not on screen (mid-way out it stays put).
        if !self.panel.isVisible() {
            let size = self.panel.frame().size;
            let x = if self.leading { r.origin.x - MARGIN } else { r.origin.x + r.size.width - size.width + MARGIN };
            let origin = NSPoint::new(x, r.origin.y - GAP - size.height + MARGIN);
            self.panel.setFrameOrigin(origin);
        }
        let c = NSPoint::new(r.origin.x + r.size.width / 2.0, r.origin.y + r.size.height / 2.0);
        let in_panel = self.panel.convertPointFromScreen(c);
        // It grows out of the edge that faces its trigger, at the trigger's edge,
        // so it never passes over the trigger itself.
        let p = self.holder.convertPoint_fromView(in_panel, None);
        let b = self.holder.bounds().size;
        let top = if self.holder.isFlipped() { 0.0 } else { b.height };
        let _ = p;
        // Its right edge is the trigger's right edge (bottom end): it zooms to that edge.
        self.pivot.set(NSPoint::new(if self.leading { 0.0 } else { b.width }, top));
        self.open_flag.set(true);
        self.set_open(true);
        // A click elsewhere or Esc shuts it.
        let weak = Rc::downgrade(self);
        let block = block2::RcBlock::new(move |event: std::ptr::NonNull<objc2_app_kit::NSEvent>| -> *mut objc2_app_kit::NSEvent {
            let e = unsafe { event.as_ref() };
            if let Some(m) = weak.upgrade() {
                let mtm = MainThreadMarker::new().expect("main thread");
                let mine = e.window(mtm).is_some_and(|w| std::ptr::eq(&*w as *const _ as *const u8, &*m.panel as *const _ as *const u8));
                // The margin round the glass is not the menu.
                let p = e.locationInWindow();
                let size = m.panel.frame().size;
                let on_glass = p.x >= MARGIN && p.y >= MARGIN && p.x <= size.width - MARGIN && p.y <= size.height - MARGIN;
                let mine = mine && on_glass;
                let esc = e.r#type() == objc2_app_kit::NSEventType::KeyDown && e.keyCode() == 53;
                let on_anchor = e.window(mtm).is_some_and(|w| {
                    let r = *m.anchor_rect.borrow();
                    let p = w.convertPointToScreen(e.locationInWindow());
                    p.x >= r.origin.x && p.x <= r.origin.x + r.size.width && p.y >= r.origin.y && p.y <= r.origin.y + r.size.height
                });
                if esc || (!mine && !on_anchor && e.r#type() != objc2_app_kit::NSEventType::KeyDown) {
                    m.close();
                    if esc {
                        return std::ptr::null_mut();
                    }
                }
            }
            event.as_ptr()
        });
        let mask = objc2_app_kit::NSEventMask::LeftMouseDown | objc2_app_kit::NSEventMask::RightMouseDown | objc2_app_kit::NSEventMask::KeyDown;
        if let Some(old) = self.monitor.borrow_mut().take() {
            unsafe { objc2_app_kit::NSEvent::removeMonitor(&old) };
        }
        let m = unsafe { objc2_app_kit::NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &block) };
        *self.monitor.borrow_mut() = m;
    }
}
