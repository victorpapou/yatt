//! The task in a window of its own, when that is how the settings want it: a
//! native window with a toolbar holding the pane's buttons (look, trash, close)
//! and the same pane as its content, the one the inspector shows otherwise.

use std::cell::Cell;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
    NSBackingStoreType, NSColor, NSGlassEffectView, NSGlassEffectViewStyle, NSImage,
    NSNormalWindowLevel, NSToolbar, NSToolbarDisplayMode, NSToolbarFlexibleSpaceItemIdentifier,
    NSToolbarItem, NSView, NSWindow, NSWindowStyleMask, NSWindowToolbarStyle,
};
use objc2_foundation::{NSCopying, NSPoint, NSRect, NSSize, NSString, ns_string};

use crate::classes::{ActionTarget, ToolbarDelegate, WindowDelegate};

pub struct TaskWindow {
    window: Retained<NSWindow>,
    /// The window's content: the `.inspector` glass with the pane on top.
    host: Retained<NSView>,
    glass: Retained<NSGlassEffectView>,
    /// The glass took the inspector's make already.
    glass_done: Cell<bool>,
    /// The bottom edge over the notes: a blur that deepens and a fade to
    /// the window's background.
    bottom: Retained<NSView>,
    _retained: Vec<Retained<AnyObject>>,
}

fn symbol(name: &str, description: &str) -> Option<Retained<NSImage>> {
    NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str(name),
        Some(&NSString::from_str(description)),
    )
}

impl TaskWindow {
    /// `on_look`, `on_trash` and `on_close` are the toolbar buttons; `on_closed`
    /// the window's own red button.
    pub fn new(
        mtm: MainThreadMarker,
        on_look: Rc<dyn Fn()>,
        on_trash: Rc<dyn Fn()>,
        on_close: Rc<dyn Fn()>,
        on_closed: impl Fn() + 'static,
    ) -> Self {
        let mut retained: Vec<Retained<AnyObject>> = Vec::new();
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                NSRect::new(NSPoint::ZERO, NSSize::new(520.0, 640.0)),
                NSWindowStyleMask::Titled
                    | NSWindowStyleMask::Closable
                    | NSWindowStyleMask::Resizable
                    | NSWindowStyleMask::Miniaturizable
                    | NSWindowStyleMask::FullSizeContentView,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        unsafe { window.setReleasedWhenClosed(false) };
        // The same appearance as the main window: the notes' ink is drawn for it
        // (near-white), so a light system theme must not make the pane light.
        window.setAppearance(
            objc2_app_kit::NSAppearance::appearanceNamed(unsafe {
                objc2_app_kit::NSAppearanceNameDarkAqua
            })
            .as_deref(),
        );
        if let Ok(name) = std::env::var("YATT_APPEARANCE") {
            let name = if name == "dark" {
                unsafe { NSAppearanceNameDarkAqua }
            } else {
                unsafe { NSAppearanceNameAqua }
            };
            window.setAppearance(objc2_app_kit::NSAppearance::appearanceNamed(name).as_deref());
        }
        window.setLevel(NSNormalWindowLevel);
        window.setMinSize(NSSize::new(380.0, 360.0));
        window.setTitlebarAppearsTransparent(true);
        window.setTitleVisibility(objc2_app_kit::NSWindowTitleVisibility::Hidden);
        window.setFrameAutosaveName(ns_string!("yatt.task"));

        let mut items: Vec<Retained<NSToolbarItem>> = Vec::new();
        for (id, sym, tip, f) in [
            ("yatt.win.look", "paintpalette", "Цвет, иконка, статус", on_look),
            ("yatt.win.trash", "trash", "Удалить (⌘Z вернёт)", on_trash),
            ("yatt.win.close", "xmark", "Закрыть (esc)", on_close),
        ] {
            let item = NSToolbarItem::initWithItemIdentifier(
                NSToolbarItem::alloc(mtm),
                &NSString::from_str(id),
            );
            item.setLabel(&NSString::from_str(tip));
            item.setToolTip(Some(&NSString::from_str(tip)));
            item.setImage(symbol(sym, tip).as_deref());
            let t = ActionTarget::new(mtm, move || f());
            unsafe {
                item.setTarget(Some(&t));
                item.setAction(Some(ActionTarget::sel()));
            }
            retained.push(Retained::into_super(Retained::into_super(t)));
            items.push(item);
        }
        let flexible = unsafe { NSToolbarFlexibleSpaceItemIdentifier }.copy();
        let order: Vec<Retained<NSString>> = vec![
            flexible,
            items[0].itemIdentifier(),
            items[1].itemIdentifier(),
            items[2].itemIdentifier(),
        ];
        let toolbar = NSToolbar::initWithIdentifier(NSToolbar::alloc(mtm), ns_string!("yatt.task.toolbar"));
        let delegate = ToolbarDelegate::new(mtm, items, order, Vec::new());
        toolbar.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        toolbar.setDisplayMode(NSToolbarDisplayMode::IconOnly);
        toolbar.setAllowsUserCustomization(false);
        retained.push(Retained::into_super(Retained::into_super(delegate)));
        let closed = WindowDelegate::new(mtm, on_closed);
        window.setDelegate(Some(ProtocolObject::from_ref(&*closed)));
        retained.push(Retained::into_super(Retained::into_super(closed)));
        window.setToolbar(Some(&toolbar));
        window.setToolbarStyle(NSWindowToolbarStyle::Unified);
        retained.push(Retained::<AnyObject>::from(Retained::into_super(toolbar)));
        // The `.inspector` glass under the whole content, like the main
        // window's sheet and Shortcuts' right block: the window is not opaque
        // and shows what is behind it through the glass.
        let host = NSView::new(mtm);
        let glass = NSGlassEffectView::new(mtm);
        glass.setStyle(NSGlassEffectViewStyle::Regular);
        glass.setCornerRadius(0.0);
        glass.setFrame(host.bounds());
        glass.setAutoresizingMask(
            objc2_app_kit::NSAutoresizingMaskOptions::ViewWidthSizable
                | objc2_app_kit::NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        host.addSubview(&glass);
        // A note's own window is solid, not see-through: the system's window
        // background, the glass kept but hidden.
        glass.setHidden(true);
        window.setContentView(Some(&host));
        window.setOpaque(true);
        window.setBackgroundColor(Some(&NSColor::windowBackgroundColor()));
        let bottom = bottom_edge(mtm, &host);
        Self {
            window,
            bottom,
            host,
            glass,
            glass_done: Cell::new(false),
            _retained: retained,
        }
    }

    /// The glass takes the inspector glass's make (variant, appearance), the
    /// same copy the main window's sheet gets: the task window then is the
    /// `.inspector` material, not a plain one.
    pub fn match_glass(&self, from: &NSGlassEffectView) {
        if self.glass_done.replace(true) {
            return;
        }
        crate::window::copy_glass_make(from, &self.glass);
    }

    /// Shows the pane in the window, on the glass.
    pub fn attach(&self, pane: &NSView) {
        unsafe {
            if pane.superview().is_some() {
                pane.removeFromSuperview();
            }
        }
        pane.setFrame(self.host.bounds());
        pane.setAutoresizingMask(
            objc2_app_kit::NSAutoresizingMaskOptions::ViewWidthSizable
                | objc2_app_kit::NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        self.host.addSubview(pane);
        // The bottom edge stays over the notes.
        self.host.addSubview(&self.bottom);
        self.window.makeKeyAndOrderFront(None);
    }

    pub fn frame(&self) -> NSRect {
        self.window.frame()
    }

    /// Puts the window exactly on `frame` (screen points).
    pub fn place(&self, frame: NSRect) {
        self.window.setFrame_display(frame, false);
    }

    /// Takes the pane out and hides the window.
    pub fn detach(&self, pane: &NSView) {
        self.window.orderOut(None);
        pane.removeFromSuperview();
    }

    /// One of several windows: its own frame, not the shared autosaved one, and a
    /// title the Window menu and Mission Control can tell it by.
    pub fn make_extra(&self, title: &str) {
        self.window.setFrameAutosaveName(ns_string!(""));
        self.window.setTitle(&NSString::from_str(title));
    }

    pub fn set_title(&self, title: &str) {
        self.window.setTitle(&NSString::from_str(title));
    }

    /// Steps the window down and right of the last one; returns the point for the next.
    pub fn cascade(&self, from: NSPoint) -> NSPoint {
        self.window.cascadeTopLeftFromPoint(from)
    }

    /// Brings the window forward.
    pub fn focus(&self) {
        self.window.makeKeyAndOrderFront(None);
    }

    /// Closes the window.
    pub fn close(&self) {
        self.window.close();
    }

    /// Development aid: saves the task window as a PNG.
    pub fn capture_png(&self, path: &str) -> bool {
        let Some(content) = self.window.contentView() else {
            return false;
        };
        let view = unsafe { content.superview() }.unwrap_or(content);
        let bounds = view.bounds();
        let Some(rep) = view.bitmapImageRepForCachingDisplayInRect(bounds) else {
            return false;
        };
        view.cacheDisplayInRect_toBitmapImageRep(bounds, &rep);
        let props = objc2_foundation::NSDictionary::new();
        let Some(data) = (unsafe {
            rep.representationUsingType_properties(objc2_app_kit::NSBitmapImageFileType::PNG, &props)
        }) else {
            return false;
        };
        data.writeToFile_atomically(&NSString::from_str(path), true)
    }

    pub fn is_visible(&self) -> bool {
        self.window.isVisible()
    }

    /// How far the toolbar reaches into the content, where the pane starts.
    pub fn top_inset(&self) -> f64 {
        let frame = self.window.frame().size.height;
        let layout = self.window.contentLayoutRect().size.height;
        let inset = frame - layout;
        if inset > 20.0 && inset < 100.0 { inset } else { 52.0 }
    }
}

/// Height of the note window's bottom edge, in points.
const BOTTOM_EDGE_H: f64 = 56.0;

/// The bottom edge of a note window, as Radian's settings bar has at its
/// edge: the text under it blurs more the lower it goes (a blur behind,
/// masked by a gradient) and fades out into the window's background.
fn bottom_edge(mtm: MainThreadMarker, host: &NSView) -> Retained<NSView> {
    use objc2_quartz_core::{CAGradientLayer, CALayer};
    let w = host.bounds().size.width;
    let view = NSView::new(mtm);
    view.setFrame(NSRect::new(NSPoint::ZERO, NSSize::new(w, BOTTOM_EDGE_H)));
    view.setAutoresizingMask(
        objc2_app_kit::NSAutoresizingMaskOptions::ViewWidthSizable
            | objc2_app_kit::NSAutoresizingMaskOptions::ViewMaxYMargin,
    );
    view.setWantsLayer(true);
    view.setLayerUsesCoreImageFilters(true);
    // Bands of blur, each deeper and lower than the last, each faded in at
    // its top: together a blur that grows towards the edge.
    let bands = [(1.0, 1.0), (2.5, 0.75), (5.0, 0.5), (9.0, 0.28)];
    for (radius, top) in bands {
        let band = NSView::new(mtm);
        band.setFrame(view.bounds());
        band.setAutoresizingMask(
            objc2_app_kit::NSAutoresizingMaskOptions::ViewWidthSizable
                | objc2_app_kit::NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        band.setWantsLayer(true);
        band.setLayerUsesCoreImageFilters(true);
        if let Some(f) = crate::style::gaussian(radius) {
            band.setBackgroundFilters(&objc2_foundation::NSArray::from_retained_slice(&[f]));
        }
        if let Some(layer) = band.layer() {
            let mask = CAGradientLayer::new();
            mask.setFrame(layer.bounds());
            mask.setAutoresizingMask(objc2_quartz_core::CAAutoresizingMask::LayerWidthSizable | objc2_quartz_core::CAAutoresizingMask::LayerHeightSizable);
            let on = NSColor::colorWithWhite_alpha(0.0, 1.0).CGColor();
            let off = NSColor::colorWithWhite_alpha(0.0, 0.0).CGColor();
            unsafe {
                let colors = objc2_foundation::NSArray::from_retained_slice(&[
                    cg_obj(on.clone()),
                    cg_obj(on),
                    cg_obj(off),
                ]);
                mask.setColors(Some(&colors));
                // Not flipped: y 0 at the bottom.
                mask.setLocations(Some(&objc2_foundation::NSArray::from_retained_slice(&[
                    objc2_foundation::NSNumber::new_f64(0.0),
                    objc2_foundation::NSNumber::new_f64(1.0 - top),
                    objc2_foundation::NSNumber::new_f64((1.0 - top + 0.25).min(1.0)),
                ])));
            }
            mask.setStartPoint(objc2_foundation::NSPoint::new(0.5, 0.0));
            mask.setEndPoint(objc2_foundation::NSPoint::new(0.5, 1.0));
            unsafe { layer.setMask(Some(&mask)) };
        }
        view.addSubview(&band);
    }
    // The fade: the window's background, from nothing at the top to whole
    // at the very edge.
    let fade = CAGradientLayer::new();
    fade.setFrame(view.bounds());
    fade.setAutoresizingMask(objc2_quartz_core::CAAutoresizingMask::LayerWidthSizable | objc2_quartz_core::CAAutoresizingMask::LayerHeightSizable);
    let bg = NSColor::windowBackgroundColor();
    let solid = bg.colorWithAlphaComponent(1.0).CGColor();
    let clear = bg.colorWithAlphaComponent(0.0).CGColor();
    unsafe {
        fade.setColors(Some(&objc2_foundation::NSArray::from_retained_slice(&[
            cg_obj(solid),
            cg_obj(clear),
        ])));
    }
    fade.setStartPoint(objc2_foundation::NSPoint::new(0.5, 0.0));
    fade.setEndPoint(objc2_foundation::NSPoint::new(0.5, 1.0));
    if let Some(layer) = view.layer() {
        let _: &CALayer = &layer;
        layer.addSublayer(&fade);
    }
    view
}

/// A Core Graphics colour as the object a layer's colour list holds.
fn cg_obj(c: Retained<objc2_core_graphics::CGColor>) -> Retained<AnyObject> {
    let p = Retained::as_ptr(&c) as *mut AnyObject;
    unsafe { Retained::retain(p) }.expect("colour")
}
