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
    monitor: RefCell<Option<Retained<AnyObject>>>,
    checks: Vec<Retained<NSImageView>>,
    selector: Retained<ConcentricView>,
    _keep: Vec<Retained<objc2::runtime::AnyObject>>,
}

impl GlassMenu {
    /// `rows`: each row's title and what choosing it does.
    pub fn new(mtm: MainThreadMarker, rows: Vec<(String, Box<dyn Fn()>)>) -> Rc<Self> {
        let h = PAD * 2.0 + ROW_H * rows.len() as f64;
        let root = FlippedView::new(mtm, NSRect::new(NSPoint::ZERO, NSSize::new(WIDTH, h)));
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
            let frame = NSRect::new(NSPoint::new(PAD, PAD + ROW_H * i as f64), NSSize::new(WIDTH - PAD * 2.0, ROW_H));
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
            msg_send![KeyPanel::alloc(mtm), initWithContentRect: NSRect::new(NSPoint::ZERO, NSSize::new(WIDTH + MARGIN * 2.0, h + MARGIN * 2.0)),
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
        let glass = objc2_app_kit::NSGlassEffectView::new(mtm);
        glass.setCornerRadius(RADIUS);
        unsafe {
            let ok: bool = msg_send![&*glass, respondsToSelector: objc2::sel!(set_useReducedShadowRadius:)];
            if ok {
                let _: () = msg_send![&*glass, set_useReducedShadowRadius: true];
            }
        }
        glass.setFrame(NSRect::new(NSPoint::new(MARGIN, MARGIN), NSSize::new(WIDTH, h)));
        glass.setContentView(Some(&root));
        let holder = NSView::new(mtm);
        holder.setFrame(NSRect::new(NSPoint::ZERO, NSSize::new(WIDTH + MARGIN * 2.0, h + MARGIN * 2.0)));
        holder.addSubview(&glass);
        panel.setContentView(Some(&holder));
        let glass_holder: Retained<NSView> = Retained::into_super(glass.clone());
        let this = Rc::new(GlassMenu { panel, holder: glass_holder, monitor: RefCell::new(None), checks, selector: selector.clone(), _keep: keep });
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
            self.selector.setFrame(NSRect::new(NSPoint::new(PAD, PAD + ROW_H * row as f64), NSSize::new(WIDTH - PAD * 2.0, ROW_H)));
            self.selector.setAlphaValue(1.0);
            self.selector.setNeedsDisplay(true);
        }
    }

    /// As a popover comes: it grows out of its anchor's corner (the top
    /// right) on a spring and fades in.
    fn pop_in(&self) {
        use objc2_quartz_core::{CABasicAnimation, CASpringAnimation, CAMediaTimingFunction, CAMediaTiming};
        let v = &self.holder;
        v.setWantsLayer(true);
        let Some(l) = v.layer() else { return };
        let f = v.frame();
        // Grow from the top right corner (the view is not flipped: top is max y).
        l.setAnchorPoint(objc2_core_foundation::CGPoint::new(1.0, 1.0));
        l.setPosition(objc2_core_foundation::CGPoint::new(f.origin.x + f.size.width, f.origin.y + f.size.height));
        let spring = CASpringAnimation::animationWithKeyPath(Some(objc2_foundation::ns_string!("transform.scale")));
        unsafe {
            spring.setFromValue(Some(&objc2_foundation::NSNumber::new_f64(0.6)));
            spring.setToValue(Some(&objc2_foundation::NSNumber::new_f64(1.0)));
        }
        spring.setMass(1.0);
        spring.setStiffness(420.0);
        spring.setDamping(30.0);
        spring.setDuration(spring.settlingDuration());
        l.addAnimation_forKey(&spring, Some(objc2_foundation::ns_string!("pop")));
        let fade = CABasicAnimation::animationWithKeyPath(Some(objc2_foundation::ns_string!("opacity")));
        unsafe {
            fade.setFromValue(Some(&objc2_foundation::NSNumber::new_f64(0.0)));
            fade.setToValue(Some(&objc2_foundation::NSNumber::new_f64(1.0)));
        }
        fade.setDuration(0.12);
        fade.setTimingFunction(Some(&CAMediaTimingFunction::functionWithName(unsafe { objc2_quartz_core::kCAMediaTimingFunctionEaseOut })));
        l.addAnimation_forKey(&fade, Some(objc2_foundation::ns_string!("fade")));
    }

    pub fn close(&self) {
        if let Some(m) = self.monitor.borrow_mut().take() {
            unsafe { objc2_app_kit::NSEvent::removeMonitor(&m) };
        }
        if !self.panel.isVisible() {
            return;
        }
        // Back into the avatar's corner, as a popover goes.
        use objc2_quartz_core::{CABasicAnimation, CAMediaTiming, CAMediaTimingFunction, CATransaction};
        let Some(l) = self.holder.layer() else {
            self.panel.orderOut(None);
            return;
        };
        let panel = self.panel.clone();
        let selector = self.selector.clone();
        CATransaction::begin();
        unsafe {
            CATransaction::setCompletionBlock(Some(&block2::RcBlock::new(move || {
                panel.orderOut(None);
                selector.setAlphaValue(0.0);
            })))
        };
        // Soft at both ends (not linear, no hard cut at the end).
        let ease = unsafe { CAMediaTimingFunction::functionWithControlPoints(0.32, 0.0, 0.2, 1.0) };
        let scale = CABasicAnimation::animationWithKeyPath(Some(objc2_foundation::ns_string!("transform.scale")));
        let fade = CABasicAnimation::animationWithKeyPath(Some(objc2_foundation::ns_string!("opacity")));
        unsafe {
            scale.setFromValue(Some(&objc2_foundation::NSNumber::new_f64(1.0)));
            scale.setToValue(Some(&objc2_foundation::NSNumber::new_f64(0.8)));
            fade.setFromValue(Some(&objc2_foundation::NSNumber::new_f64(1.0)));
            fade.setToValue(Some(&objc2_foundation::NSNumber::new_f64(0.0)));
        }
        for a in [&scale, &fade] {
            a.setDuration(0.24);
            a.setTimingFunction(Some(&ease));
            a.setFillMode(unsafe { objc2_quartz_core::kCAFillModeForwards });
            a.setRemovedOnCompletion(false);
        }
        l.addAnimation_forKey(&scale, Some(objc2_foundation::ns_string!("pop")));
        l.addAnimation_forKey(&fade, Some(objc2_foundation::ns_string!("fade")));
        CATransaction::commit();
    }

    /// Opens under `anchor`, the menu's right edge on the anchor's right
    /// edge (bottom end); or shuts it if open.
    pub fn toggle(self: &Rc<Self>, anchor: &NSView) {
        if self.panel.isVisible() {
            self.close();
            return;
        }
        let Some(win) = anchor.window() else { return };
        let r = win.convertRectToScreen(anchor.convertRect_toView(anchor.bounds(), None));
        let size = self.panel.frame().size;
        let origin = NSPoint::new(r.origin.x + r.size.width - size.width + MARGIN, r.origin.y - GAP - size.height + MARGIN);
        self.panel.setFrameOrigin(origin);
        self.panel.setAlphaValue(1.0);
        if let Some(l) = self.holder.layer() {
            l.removeAllAnimations();
        }
        self.panel.makeKeyAndOrderFront(None);
        self.pop_in();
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
                if esc || (!mine && e.r#type() != objc2_app_kit::NSEventType::KeyDown) {
                    m.close();
                    if esc {
                        return std::ptr::null_mut();
                    }
                }
            }
            event.as_ptr()
        });
        let mask = objc2_app_kit::NSEventMask::LeftMouseDown | objc2_app_kit::NSEventMask::RightMouseDown | objc2_app_kit::NSEventMask::KeyDown;
        let m = unsafe { objc2_app_kit::NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &block) };
        *self.monitor.borrow_mut() = m;
    }
}
