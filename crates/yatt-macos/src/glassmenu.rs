//! A dropdown in the manner of Radian's: a glass popover of rows, one
//! highlight (the selector) that glides to the row under the pointer instead
//! of each row lighting on its own, a check at the chosen row.

use std::cell::RefCell;
use std::rc::Rc;

use objc2::{DefinedClass, MainThreadMarker};
use objc2::rc::Retained;
use objc2_app_kit::{
    NSAnimationContext, NSButton, NSColor, NSFont, NSImageView, NSPopover, NSPopoverBehavior,
    NSTextField, NSView, NSViewController,
};
use objc2_foundation::{NSPoint, NSRect, NSRectEdge, NSSize, NSString};

use crate::classes::{ActionTarget, FlippedView, HoverView};

use objc2::runtime::{AnyClass, AnyObject};
use objc2::{define_class, msg_send, MainThreadOnly};
use objc2_app_kit::{NSBezierPath, NSResponder};
use objc2::runtime::NSObject;

const MIN_RADIUS: f64 = 8.0;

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

        #[unsafe(method(viewDidChangeEffectiveCornerRadii))]
        fn did_change_radii(&self) {
            self.setNeedsDisplay(true);
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let b = self.bounds();
            let (tl, tr, bl, br) = radii(self).unwrap_or((MIN_RADIUS, MIN_RADIUS, MIN_RADIUS, MIN_RADIUS));
            let half = b.size.width.min(b.size.height) / 2.0;
            let (tl, tr, bl, br) = (tl.min(half), tr.min(half), bl.min(half), br.min(half));
            let (x0, y0) = (b.origin.x, b.origin.y);
            let (x1, y1) = (x0 + b.size.width, y0 + b.size.height);
            // Flipped: y0 is the top.
            let p = NSBezierPath::bezierPath();
            p.moveToPoint(NSPoint::new(x0 + tl, y0));
            p.appendBezierPathWithArcFromPoint_toPoint_radius(NSPoint::new(x1, y0), NSPoint::new(x1, y0 + tr), tr);
            p.appendBezierPathWithArcFromPoint_toPoint_radius(NSPoint::new(x1, y1), NSPoint::new(x1 - br, y1), br);
            p.appendBezierPathWithArcFromPoint_toPoint_radius(NSPoint::new(x0, y1), NSPoint::new(x0, y1 - bl), bl);
            p.appendBezierPathWithArcFromPoint_toPoint_radius(NSPoint::new(x0, y0), NSPoint::new(x0 + tl, y0), tl);
            p.closePath();
            NSColor::colorWithWhite_alpha(1.0, 0.12).setFill();
            p.fill();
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
    popover: Retained<NSPopover>,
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
        selector.setAlphaValue(0.0);
        root.addSubview(&selector);
        let popover = NSPopover::new(mtm);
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
            label.setTextColor(Some(&NSColor::labelColor()));
            label.setFrame(NSRect::new(NSPoint::new(10.0, 7.0), NSSize::new(frame.size.width - 40.0, 18.0)));
            row.addSubview(&label);
            let check = NSImageView::new(mtm);
            if let Some(img) = objc2_app_kit::NSImage::imageWithSystemSymbolName_accessibilityDescription(objc2_foundation::ns_string!("checkmark"), None) {
                check.setImage(Some(&img));
            }
            check.setContentTintColor(Some(&NSColor::labelColor()));
            check.setFrame(NSRect::new(NSPoint::new(frame.size.width - 28.0, 8.0), NSSize::new(16.0, 16.0)));
            check.setHidden(true);
            row.addSubview(&check);
            checks.push(check);
            // The whole row is the button.
            let cell = this_cell.clone();
            let target = ActionTarget::new(mtm, move || {
                action();
                if let Some(m) = cell.borrow().as_ref().and_then(|w| w.upgrade()) {
                    m.popover.close();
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
        let vc = NSViewController::new(mtm);
        vc.setView(&root);
        popover.setContentViewController(Some(&vc));
        popover.setContentSize(NSSize::new(WIDTH, h));
        popover.setBehavior(NSPopoverBehavior::Transient);
        popover.setAnimates(true);
        let this = Rc::new(GlassMenu { popover, checks, selector: selector.clone(), _keep: keep });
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
        }
    }

    pub fn toggle(&self, anchor: &NSView) {
        if self.popover.isShown() {
            self.popover.close();
            return;
        }
        self.popover.showRelativeToRect_ofView_preferredEdge(anchor.bounds(), anchor, NSRectEdge::MaxY);
    }
}

