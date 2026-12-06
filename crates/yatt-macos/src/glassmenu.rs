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

const ROW_H: f64 = 32.0;
const PAD: f64 = 6.0;
const WIDTH: f64 = 200.0;

pub struct GlassMenu {
    popover: Retained<NSPopover>,
    checks: Vec<Retained<NSImageView>>,
    _keep: Vec<Retained<objc2::runtime::AnyObject>>,
}

impl GlassMenu {
    /// `rows`: each row's title and what choosing it does.
    pub fn new(mtm: MainThreadMarker, rows: Vec<(String, Box<dyn Fn()>)>) -> Rc<Self> {
        let h = PAD * 2.0 + ROW_H * rows.len() as f64;
        let root = FlippedView::new(mtm, NSRect::new(NSPoint::ZERO, NSSize::new(WIDTH, h)));
        // The selector: one rounded fill, gliding between rows.
        let selector = NSView::new(mtm);
        selector.setWantsLayer(true);
        if let Some(l) = selector.layer() {
            l.setBackgroundColor(Some(&NSColor::colorWithWhite_alpha(1.0, 0.12).CGColor()));
            crate::style::round(&l, 10.0);
        }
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
        let this = Rc::new(GlassMenu { popover, checks, _keep: keep });
        *this_cell.borrow_mut() = Some(Rc::downgrade(&this));
        this
    }

    /// Puts the check at row `i`.
    pub fn set_checked(&self, i: usize) {
        for (j, c) in self.checks.iter().enumerate() {
            c.setHidden(j != i);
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

