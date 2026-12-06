//! The Objective-C subclasses the window needs. Each one only forwards AppKit
//! callbacks to a Rust closure; the logic lives in `window.rs`.

use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, Sel};
use objc2::{
    AnyThread, ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class,
    msg_send, sel,
};
use objc2_app_kit::{
    NSColor, NSControl, NSControlTextEditingDelegate, NSEvent, NSEventModifierFlags, NSResponder,
    NSTextFieldDelegate, NSTextView, NSToolbarDelegate, NSToolbarItem, NSTrackingArea,
    NSTrackingAreaOptions, NSView, NSWindow, NSWindowDelegate,
};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSString};
use objc2_web_kit::{WKScriptMessage, WKScriptMessageHandler, WKUserContentController};

pub type KeyHandler = Box<dyn Fn(&NSEvent) -> bool>;
pub type CanvasHandler = Box<dyn Fn(CanvasMsg)>;

// ---- target/action ----

pub struct ActionIvars {
    f: Box<dyn Fn()>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; no Drop impl.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ActionIvars]
    pub struct ActionTarget;

    impl ActionTarget {
        #[unsafe(method(fire:))]
        fn fire(&self, _sender: Option<&NSObject>) {
            (self.ivars().f)();
        }
    }

    unsafe impl NSObjectProtocol for ActionTarget {}
);

impl ActionTarget {
    pub fn new(mtm: MainThreadMarker, f: impl Fn() + 'static) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(ActionIvars { f: Box::new(f) });
        unsafe { msg_send![super(this), init] }
    }

    pub fn sel() -> objc2::runtime::Sel {
        sel!(fire:)
    }
}

// ---- window delegate ----

pub struct WindowIvars {
    on_close: Box<dyn Fn()>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; no Drop impl.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = WindowIvars]
    pub struct WindowDelegate;

    unsafe impl NSObjectProtocol for WindowDelegate {}

    unsafe impl NSWindowDelegate for WindowDelegate {
        // The red button hides the window instead of closing it: the app, its
        // timer and the menu-bar clock go on. Nothing here closes the window.
        #[unsafe(method(windowShouldClose:))]
        fn window_should_close(&self, _sender: &NSWindow) -> bool {
            (self.ivars().on_close)();
            false
        }
    }
);

impl WindowDelegate {
    pub fn new(mtm: MainThreadMarker, on_close: impl Fn() + 'static) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(WindowIvars {
            on_close: Box::new(on_close),
        });
        unsafe { msg_send![super(this), init] }
    }
}

// ---- toolbar ----

pub struct ToolbarIvars {
    items: Vec<Retained<NSToolbarItem>>,
    /// Identifiers in order, the system's spaces included.
    order: Vec<Retained<NSString>>,
    /// Allowed too, but not there to begin with (the inspector's section).
    extra: Vec<Retained<NSString>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; no Drop impl.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ToolbarIvars]
    /// Serves the window's toolbar its items, in a fixed order.
    pub struct ToolbarDelegate;

    unsafe impl NSObjectProtocol for ToolbarDelegate {}

    unsafe impl NSToolbarDelegate for ToolbarDelegate {
        #[unsafe(method_id(toolbar:itemForItemIdentifier:willBeInsertedIntoToolbar:))]
        fn item_for(
            &self,
            _toolbar: &objc2_app_kit::NSToolbar,
            id: &NSString,
            _flag: bool,
        ) -> Option<Retained<NSToolbarItem>> {
            self.ivars()
                .items
                .iter()
                .find(|item| *item.itemIdentifier() == *id)
                .cloned()
        }

        #[unsafe(method_id(toolbarDefaultItemIdentifiers:))]
        fn default_ids(&self, _toolbar: &objc2_app_kit::NSToolbar) -> Retained<NSArray<NSString>> {
            NSArray::from_retained_slice(&self.ivars().order)
        }

        #[unsafe(method_id(toolbarAllowedItemIdentifiers:))]
        fn allowed_ids(&self, _toolbar: &objc2_app_kit::NSToolbar) -> Retained<NSArray<NSString>> {
            let all: Vec<Retained<NSString>> = self
                .ivars()
                .order
                .iter()
                .chain(self.ivars().extra.iter())
                .cloned()
                .collect();
            NSArray::from_retained_slice(&all)
        }
    }
);

impl ToolbarDelegate {
    pub fn new(
        mtm: MainThreadMarker,
        items: Vec<Retained<NSToolbarItem>>,
        order: Vec<Retained<NSString>>,
        extra: Vec<Retained<NSString>>,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(ToolbarIvars {
            items,
            order,
            extra,
        });
        unsafe { msg_send![super(this), init] }
    }
}

define_class!(
    // SAFETY: NSToolbarItem has no subclassing requirements; no Drop impl.
    #[unsafe(super(NSToolbarItem, NSObject))]
    #[thread_kind = MainThreadOnly]
    /// A toolbar item for plain content: it asks the toolbar for no glass bubble.
    /// `glassBehavior` is AppKit's own private, read-only switch for that on
    /// macOS 26 and later; `hidesSharedBackground` is not there on 27.2.
    pub struct PlainToolbarItem;

    impl PlainToolbarItem {
        #[unsafe(method(glassBehavior))]
        fn glass_behavior(&self) -> usize {
            // 0: no glass. Any other value (1–3 tried) gives the item a bubble.
            0
        }
    }
);

impl PlainToolbarItem {
    /// A new item, as the plain toolbar item it is to everyone else.
    pub fn item(mtm: MainThreadMarker, id: &NSString) -> Retained<NSToolbarItem> {
        let this = Self::alloc(mtm).set_ivars(());
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithItemIdentifier: id] };
        Retained::into_super(this)
    }
}

// ---- views ----

/// A flipped plain view: y grows downwards, like the layouts here.
#[derive(Default)]
pub struct NoIvars;

define_class!(
    // SAFETY: NSView has no subclassing requirements; no Drop impl.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = NoIvars]
    pub struct FlippedView;

    impl FlippedView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

impl FlippedView {
    pub fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(NoIvars);
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }
}

pub struct HoverIvars {
    /// The pointer entered (true) or left (false) the view.
    pub on_hover: RefCell<Option<Box<dyn Fn(bool)>>>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements; no Drop impl.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = HoverIvars]
    /// A flipped view that reports the pointer entering and leaving it, for
    /// hover states drawn by hand (the title row's glass buttons).
    pub struct HoverView;

    impl HoverView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(updateTrackingAreas))]
        fn update_tracking_areas(&self) {
            for area in self.trackingAreas().iter() {
                self.removeTrackingArea(&area);
            }
            let options = NSTrackingAreaOptions::MouseEnteredAndExited
                | NSTrackingAreaOptions::ActiveAlways
                | NSTrackingAreaOptions::InVisibleRect;
            let area = unsafe {
                NSTrackingArea::initWithRect_options_owner_userInfo(
                    NSTrackingArea::alloc(),
                    NSRect::ZERO,
                    options,
                    Some(self),
                    None,
                )
            };
            self.addTrackingArea(&area);
            unsafe { msg_send![super(self), updateTrackingAreas] }
        }

        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _event: &NSEvent) {
            if let Some(f) = self.ivars().on_hover.borrow().as_ref() {
                f(true);
            }
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            if let Some(f) = self.ivars().on_hover.borrow().as_ref() {
                f(false);
            }
        }
    }
);

impl HoverView {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(HoverIvars {
            on_hover: RefCell::new(None),
        });
        unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] }
    }
}

pub struct PanelIvars {
    pub on_layout: RefCell<Option<Box<dyn Fn()>>>,
}

define_class!(
    /// The inspector's content view: flipped, tells its owner when it is resized.
    // SAFETY: NSView has no subclassing requirements; no Drop impl.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = PanelIvars]
    pub struct PanelView;

    impl PanelView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(resizeSubviewsWithOldSize:))]
        fn resize_subviews(&self, _old: objc2_foundation::NSSize) {
            if let Some(f) = self.ivars().on_layout.borrow().as_ref() {
                f();
            }
        }
    }
);

impl PanelView {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(PanelIvars {
            on_layout: RefCell::new(None),
        });
        unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] }
    }
}

/// The standard edit commands as they reach the board: from the Edit menu (or
/// its shortcuts) when no text field is editing, and Delete/Backspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditCmd {
    Copy,
    Cut,
    Paste,
    SelectAll,
    Delete,
}

pub type EditHandler = Box<dyn Fn(EditCmd)>;

pub struct RootIvars {
    pub on_layout: RefCell<Option<Box<dyn Fn()>>>,
    /// Copy, cut, paste, select all and delete for the board's selection.
    pub on_edit: RefCell<Option<EditHandler>>,
    /// Esc anywhere in the window that nothing else handled (`cancelOperation:`).
    pub on_cancel: RefCell<Option<Box<dyn Fn()>>>,
    /// Returns true when it handled the key.
    pub on_key: RefCell<Option<KeyHandler>>,
    /// The window turned light or dark.
    pub on_appearance: RefCell<Option<Box<dyn Fn()>>>,
}

pub struct SplitIvars {
    /// Called after every layout pass of the split view (its items' frames moved).
    pub on_layout: RefCell<Option<Box<dyn Fn()>>>,
}

define_class!(
    /// The board and the inspector side by side, with the system's own divider.
    // SAFETY: NSSplitView has no subclassing requirements; no Drop impl.
    #[unsafe(super(objc2_app_kit::NSSplitView, NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = SplitIvars]
    pub struct ColumnsSplit;

    impl ColumnsSplit {
        #[unsafe(method(layout))]
        fn layout(&self) {
            let _: () = unsafe { msg_send![super(self), layout] };
            if let Some(f) = self.ivars().on_layout.borrow().as_ref() {
                f();
            }
        }

        /// No straight divider line: as drawn, the board's own rim, which
        /// follows its rounded corners, is the only edge between the two.
        #[unsafe(method(drawDividerInRect:))]
        fn draw_divider(&self, _rect: NSRect) {}
    }
);

impl ColumnsSplit {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(SplitIvars {
            on_layout: RefCell::new(None),
        });
        unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] }
    }
}

define_class!(
    // SAFETY: NSView has no subclassing requirements; no Drop impl.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = RootIvars]
    pub struct RootView;

    impl RootView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(viewDidChangeEffectiveAppearance))]
        fn did_change_appearance(&self) {
            if let Some(f) = self.ivars().on_appearance.borrow().as_ref() {
                f();
            }
        }

        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }

        #[unsafe(method(resizeSubviewsWithOldSize:))]
        fn resize_subviews(&self, _old: objc2_foundation::NSSize) {
            if let Some(f) = self.ivars().on_layout.borrow().as_ref() {
                f();
            }
        }

        // The Edit menu's actions travel the responder chain: a text field that is
        // editing takes them first; otherwise they land here, for the board.
        #[unsafe(method(copy:))]
        fn copy(&self, _sender: Option<&AnyObject>) {
            self.edit(EditCmd::Copy);
        }

        #[unsafe(method(cut:))]
        fn cut(&self, _sender: Option<&AnyObject>) {
            self.edit(EditCmd::Cut);
        }

        #[unsafe(method(paste:))]
        fn paste(&self, _sender: Option<&AnyObject>) {
            self.edit(EditCmd::Paste);
        }

        #[unsafe(method(selectAll:))]
        fn select_all(&self, _sender: Option<&AnyObject>) {
            self.edit(EditCmd::SelectAll);
        }

        #[unsafe(method(delete:))]
        fn delete(&self, _sender: Option<&AnyObject>) {
            self.edit(EditCmd::Delete);
        }

        #[unsafe(method(cancelOperation:))]
        fn cancel_operation(&self, _sender: Option<&AnyObject>) {
            if let Some(f) = self.ivars().on_cancel.borrow().as_ref() {
                f();
            }
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            let handled = self
                .ivars()
                .on_key
                .borrow()
                .as_ref()
                .is_some_and(|f| f(event));
            if !handled {
                unsafe { msg_send![super(self), keyDown: event] }
            }
        }
    }
);

impl RootView {
    fn edit(&self, cmd: EditCmd) {
        if let Some(f) = self.ivars().on_edit.borrow().as_ref() {
            f(cmd);
        }
    }

    pub fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(RootIvars {
            on_layout: RefCell::new(None),
            on_edit: RefCell::new(None),
            on_cancel: RefCell::new(None),
            on_key: RefCell::new(None),
            on_appearance: RefCell::new(None),
        });
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }
}

/// What a [`FillView`] paints.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Fill {
    /// A card's tint; `selected` adds an accent ring.
    Card {
        hue: usize,
        tracking: bool,
        selected: bool,
    },
    /// A column's header pill, tinted in the column's colour.
    Chip(usize),
    /// A 1 px divider line.
    Separator,
    /// The faint tint, in the column's own colour, over the column a card is
    /// dragged over.
    Tint(usize),
    /// The backdrop behind the task modal.
    Dim,
    /// The modal panel itself.
    Panel,
    /// The task panel's white body under its tinted header: rounded at the
    /// bottom only.
    Sheet,
}

pub struct FillIvars {
    pub fill: Cell<Fill>,
    /// A card's corners shrink with the card: its radius is CARD_RADIUS × this.
    pub corner_scale: Cell<f64>,
    pub on_click: RefCell<Option<Box<dyn Fn()>>>,
    /// A card under the pointer: 5% more white.
    pub hover: Cell<bool>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements; no Drop impl.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = FillIvars]
    pub struct FillView;

    impl FillView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(wantsUpdateLayer))]
        fn wants_update_layer(&self) -> bool {
            true
        }

        #[unsafe(method(updateLayer))]
        fn update_layer(&self) {
            let Some(layer) = self.layer() else { return };
            let fill = self.ivars().fill.get();
            let color = match fill {
                Fill::Card { .. } => crate::style::card_color(self.ivars().hover.get()),
                Fill::Chip(i) => crate::style::column_color(i).colorWithAlphaComponent(0.14),
                Fill::Separator => NSColor::separatorColor(),
                Fill::Tint(i) => crate::style::column_color(i).colorWithAlphaComponent(0.045),
                Fill::Dim => NSColor::shadowColor().colorWithAlphaComponent(0.28),
                // The panel's look comes from the card material inside it.
                Fill::Panel => NSColor::clearColor(),
                Fill::Sheet => NSColor::textBackgroundColor(),
            };
            layer.setBackgroundColor(Some(&crate::style::cg(&color)));
            match fill {
                Fill::Card { .. } => {
                    crate::style::round(
                        &layer,
                        crate::style::CARD_RADIUS * self.ivars().corner_scale.get(),
                    );
                    // No stroke or shadow: the card's edge, and the selection ring
                    // outside it, are layers of their own (`style::Edges`). A
                    // running timer shows as ● in the text.
                    // The redesign: a 1 pt hairline of 8% white inside the edge.
                    layer.setBorderWidth(1.0);
                    layer.setBorderColor(Some(&crate::style::cg(&NSColor::tertiarySystemFillColor())));
                    // The design's shadow: 3% black, 2 down, 8 blur.
                    layer.setShadowColor(Some(&crate::style::cg(&NSColor::shadowColor())));
                    layer.setShadowOpacity(0.03);
                    layer.setShadowRadius(4.0);
                    layer.setShadowOffset(objc2_core_foundation::CGSize::new(0.0, if self.isFlipped() { 2.0 } else { -2.0 }));
                }
                Fill::Chip(_) => crate::style::round(&layer, 9.0),
                Fill::Sheet => {
                    crate::style::round(&layer, crate::style::CARD_RADIUS);
                    // The flipped view's layer counts y down: the bottom corners.
                    layer.setMaskedCorners(
                        objc2_quartz_core::CACornerMask::LayerMinXMaxYCorner
                            | objc2_quartz_core::CACornerMask::LayerMaxXMaxYCorner,
                    );
                }
                _ => {}
            }
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            match self.ivars().on_click.borrow().as_ref() {
                Some(f) => f(),
                // Panels swallow clicks so they do not reach the board below.
                None if self.ivars().fill.get() == Fill::Panel => {}
                None => unsafe { msg_send![super(self), mouseDown: event] },
            }
        }
    }
);

impl FillView {
    /// A card's tint at `scale` of its size: the corners go with it.
    pub fn set_corner_scale(&self, scale: f64) {
        self.ivars().corner_scale.set(scale);
        if let Some(layer) = self.layer() {
            layer.setCornerRadius(crate::style::CARD_RADIUS * scale);
        }
    }

    /// Draws again in the current colours (the appearance changed), easing over.
    pub fn repaint(&self) {
        crate::motion::soften(self);
        self.setNeedsDisplay(true);
    }

    pub fn set_hover(&self, on: bool) {
        if self.ivars().hover.replace(on) != on {
            crate::motion::soften_for(self, crate::motion::HOVER_SECS);
            self.setNeedsDisplay(true);
        }
    }

    pub fn set_fill(&self, fill: Fill) {
        if self.ivars().fill.replace(fill) != fill {
            // Selection rings, tints and fills ease over instead of jumping.
            crate::motion::soften(self);
            self.setNeedsDisplay(true);
        }
    }

    pub fn new(mtm: MainThreadMarker, fill: Fill) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(FillIvars {
            fill: Cell::new(fill),
            corner_scale: Cell::new(1.0),
            on_click: RefCell::new(None),
            hover: Cell::new(false),
        });
        let view: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        view.setWantsLayer(true);
        view
    }
}

// ---- WebKit bridge ----

pub struct ScriptIvars {
    on_message: Box<dyn Fn(String)>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; no Drop impl.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ScriptIvars]
    pub struct ScriptHandler;

    unsafe impl NSObjectProtocol for ScriptHandler {}

    unsafe impl WKScriptMessageHandler for ScriptHandler {
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn did_receive(&self, _controller: &WKUserContentController, message: &WKScriptMessage) {
            let body = unsafe { message.body() };
            if let Ok(text) = body.downcast::<NSString>() {
                (self.ivars().on_message)(text.to_string());
            }
        }
    }
);

impl ScriptHandler {
    pub fn new(mtm: MainThreadMarker, on_message: impl Fn(String) + 'static) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(ScriptIvars {
            on_message: Box::new(on_message),
        });
        unsafe { msg_send![super(this), init] }
    }
}

/// Pointer input on the board canvas, in the canvas's coordinates. The board
/// decides what is a click, a drag or a scroll.
pub enum CanvasMsg {
    Down {
        at: NSPoint,
        shift: bool,
        cmd: bool,
        /// 2 for the second click of a double-click.
        clicks: isize,
    },
    Dragged(NSPoint),
    Up(NSPoint),
    Scroll(Scroll),
    /// The pointer moved over the canvas, or left it (`None`).
    Hover(Option<NSPoint>),
    /// A right-click (or ctrl-click): the context menu, shown in `view`.
    Context {
        at: NSPoint,
        view: Retained<NSView>,
    },
}

#[derive(Debug, Clone)]
pub struct Scroll {
    /// The trackpad or wheel event itself, for handing on to a column's scroll view.
    pub event: Option<Retained<NSEvent>>,
    pub at: NSPoint,
    /// How far the fingers (or the wheel) move down, in points (negative: up),
    /// the same whatever the natural-scrolling setting.
    pub down: f64,
    /// Where in a trackpad gesture this step is.
    pub touch: Touch,
}

/// Where a scroll step sits in a gesture.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Touch {
    /// A mouse wheel (no gesture): each step on its own.
    Wheel,
    /// Fingers on the trackpad, moving or resting.
    Hold,
    /// The fingers just lifted (or the system cancelled the gesture).
    Release,
    /// The system's momentum after the fingers lifted.
    Coast,
}

pub struct CanvasIvars {
    pub on_msg: RefCell<Option<CanvasHandler>>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements; no Drop impl.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = CanvasIvars]
    pub struct CanvasView;

    impl CanvasView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        // The canvas takes every click inside it; the cards are only pictures.
        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> Option<Retained<NSView>> {
            let hit: Option<Retained<NSView>> = unsafe { msg_send![super(self), hitTest: point] };
            // The columns' scrollers keep their own clicks; everything else is ours.
            hit.map(|v| {
                if v.isKindOfClass(objc2_app_kit::NSScroller::class()) {
                    v
                } else {
                    Retained::into_super(self.retain())
                }
            })
        }

        #[unsafe(method(updateTrackingAreas))]
        fn update_tracking_areas(&self) {
            for area in self.trackingAreas().iter() {
                self.removeTrackingArea(&area);
            }
            let options = NSTrackingAreaOptions::MouseMoved
                | NSTrackingAreaOptions::MouseEnteredAndExited
                | NSTrackingAreaOptions::ActiveInKeyWindow
                | NSTrackingAreaOptions::InVisibleRect;
            let area = unsafe {
                NSTrackingArea::initWithRect_options_owner_userInfo(
                    NSTrackingArea::alloc(),
                    NSRect::ZERO,
                    options,
                    Some(self),
                    None,
                )
            };
            self.addTrackingArea(&area);
            unsafe { msg_send![super(self), updateTrackingAreas] }
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            // Over something drawn above the canvas (the capsule, a chip, the
            // panel) the pointer is that view's: it keeps its own cursor.
            let on_top = self.window().and_then(|w| w.contentView()).and_then(|content| {
                let frame = unsafe { content.superview() }.unwrap_or(content.clone());
                frame.hitTest(frame.convertPoint_fromView(event.locationInWindow(), None))
            });
            let ours = on_top.is_some_and(|v| std::ptr::eq::<NSView>(&*v, self.as_ref()));
            self.send(CanvasMsg::Hover(ours.then(|| self.local(event))));
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            self.send(CanvasMsg::Hover(None));
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let flags = event.modifierFlags();
            self.send(CanvasMsg::Down {
                at: self.local(event),
                shift: flags.contains(NSEventModifierFlags::Shift),
                cmd: flags.contains(NSEventModifierFlags::Command),
                clicks: event.clickCount(),
            });
        }

        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down(&self, event: &NSEvent) {
            self.send(CanvasMsg::Context {
                at: self.local(event),
                view: Retained::into_super(self.retain()),
            });
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            self.send(CanvasMsg::Dragged(self.local(event)));
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            self.send(CanvasMsg::Up(self.local(event)));
        }

        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: &NSEvent) {
            let k = if event.hasPreciseScrollingDeltas() { 1.0 } else { 16.0 };
            self.send(CanvasMsg::Scroll(Scroll {
                event: Some(event.retain()),
                at: self.local(event),
                down: crate::cardmotion::gesture_down(
                    event.scrollingDeltaY() * k,
                    event.isDirectionInvertedFromDevice(),
                ),
                touch: {
                    use objc2_app_kit::NSEventPhase as P;
                    let (phase, coast) = (event.phase(), event.momentumPhase());
                    if coast != P::None {
                        Touch::Coast
                    } else if phase.intersects(P::Ended | P::Cancelled) {
                        Touch::Release
                    } else if phase != P::None {
                        Touch::Hold
                    } else {
                        Touch::Wheel
                    }
                },
            }));
        }
    }
);

impl CanvasView {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(CanvasIvars {
            on_msg: RefCell::new(None),
        });
        unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] }
    }

    fn local(&self, event: &NSEvent) -> NSPoint {
        self.convertPoint_fromView(event.locationInWindow(), None)
    }

    fn send(&self, msg: CanvasMsg) {
        if let Some(f) = self.ivars().on_msg.borrow().as_ref() {
            f(msg);
        }
    }
}

define_class!(
    // SAFETY: NSView has no subclassing requirements; no Drop impl.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = NoIvars]
    /// A flipped view that never takes clicks: cards being dragged ride on it.
    pub struct OverlayView;

    impl OverlayView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, _point: NSPoint) -> Option<Retained<NSView>> {
            None
        }
    }
);

impl OverlayView {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(NoIvars);
        unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] }
    }
}

define_class!(
    // SAFETY: NSView has no subclassing requirements; no Drop impl.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = NoIvars]
    /// A flipped view that takes clicks only on its subviews; the rest falls through.
    pub struct PassView;

    impl PassView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> Option<Retained<NSView>> {
            let hit: Option<Retained<NSView>> = unsafe { msg_send![super(self), hitTest: point] };
            hit.filter(|v| !std::ptr::eq::<NSView>(&**v, &**self))
        }
    }
);

impl PassView {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(NoIvars);
        unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] }
    }
}

define_class!(
    // SAFETY: NSView has no subclassing requirements; no Drop impl.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = NoIvars]
    /// A column divider: one device pixel in the separator colour, full height.
    /// Drawn, so it follows the appearance.
    pub struct FadeLine;

    impl FadeLine {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            // A hard line, Finder's: the separator colour over the whole height.
            NSColor::separatorColor().setFill();
            objc2_app_kit::NSRectFill(self.bounds());
        }
    }
);

define_class!(
    // SAFETY: NSView has no subclassing requirements; no Drop impl.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = NoIvars]
    /// The board's bottom edge: the window's background fading in from clear at
    /// the top to nearly solid at the bottom, so the cards fade out under the
    /// new-task capsule. Drawn, so it follows the appearance; clicks go through.
    pub struct BottomFade;

    impl BottomFade {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, _point: NSPoint) -> Option<Retained<NSView>> {
            None
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let b = self.bounds();
            let bg = NSColor::textBackgroundColor();
            let Some(gradient) = objc2_app_kit::NSGradient::initWithStartingColor_endingColor(
                objc2_app_kit::NSGradient::alloc(),
                &bg.colorWithAlphaComponent(0.0),
                &bg.colorWithAlphaComponent(0.92),
            ) else {
                return;
            };
            objc2_app_kit::NSBezierPath::bezierPathWithRect(b).addClip();
            gradient.drawFromPoint_toPoint_options(
                NSPoint::new(b.origin.x, b.origin.y),
                NSPoint::new(b.origin.x, b.origin.y + b.size.height),
                objc2_app_kit::NSGradientDrawingOptions::empty(),
            );
        }
    }
);

impl BottomFade {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(NoIvars);
        unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] }
    }
}

impl FadeLine {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(NoIvars);
        unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] }
    }
}

// ---- text field delegate ----

pub struct FieldIvars {
    /// Gets each editing command (`insertNewline:` …); returns true when it handled it.
    on_command: Box<dyn Fn(Sel) -> bool>,
    /// The text changed (typing, paste): the capsule may need another height.
    pub on_change: RefCell<Option<Box<dyn Fn()>>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; no Drop impl.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = FieldIvars]
    pub struct FieldDelegate;

    unsafe impl NSObjectProtocol for FieldDelegate {}

    unsafe impl NSControlTextEditingDelegate for FieldDelegate {
        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn do_command(&self, _control: &NSControl, _view: &NSTextView, sel: Sel) -> bool {
            (self.ivars().on_command)(sel)
        }

        #[unsafe(method(controlTextDidChange:))]
        fn text_did_change(&self, _note: &objc2_foundation::NSNotification) {
            if let Some(f) = self.ivars().on_change.borrow().as_ref() {
                f();
            }
        }
    }

    unsafe impl NSTextFieldDelegate for FieldDelegate {}
);

impl FieldDelegate {
    pub fn set_on_change(&self, f: impl Fn() + 'static) {
        *self.ivars().on_change.borrow_mut() = Some(Box::new(f));
    }

    pub fn new(
        mtm: MainThreadMarker,
        on_command: impl Fn(Sel) -> bool + 'static,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(FieldIvars {
            on_command: Box::new(on_command),
            on_change: RefCell::new(None),
        });
        unsafe { msg_send![super(this), init] }
    }
}

/// The window's current first responder is a text editor (a field being edited or a text view).
/// Whether the first responder is inside a web view (the notes editor).
pub fn editing_in_web_view(window: &NSWindow) -> bool {
    let Some(r) = window.firstResponder() else {
        return false;
    };
    let mut view = r.downcast::<NSView>().ok();
    while let Some(v) = view {
        if v.isKindOfClass(objc2_web_kit::WKWebView::class()) {
            return true;
        }
        view = unsafe { v.superview() };
    }
    false
}

pub fn editing_text(window: &NSWindow) -> bool {
    let Some(r) = window.firstResponder() else {
        return false;
    };
    if r.isKindOfClass(objc2_app_kit::NSText::class()) {
        return true;
    }
    // Inside a web view the first responder is one of WebKit's private subviews.
    let mut view = r.downcast::<NSView>().ok();
    while let Some(v) = view {
        if v.isKindOfClass(objc2_web_kit::WKWebView::class()) {
            return true;
        }
        view = unsafe { v.superview() };
    }
    false
}

// ---- a button that also knows a long press ----

pub type HoldHandler = Box<dyn Fn(&NSView)>;

pub struct HoldIvars {
    /// Held down for [`HOLD_SECS`]: this runs instead of the click.
    pub on_hold: RefCell<Option<HoldHandler>>,
}

/// How long a press must last to count as a hold.
pub const HOLD_SECS: f64 = 0.4;

define_class!(
    // SAFETY: NSButton has no subclassing requirements; no Drop impl.
    #[unsafe(super(objc2_app_kit::NSButton, NSControl, NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = HoldIvars]
    pub struct HoldButton;

    impl HoldButton {
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let Some(window) = self.window() else { return };
            let until = objc2_foundation::NSDate::dateWithTimeIntervalSinceNow(HOLD_SECS);
            let up = window.nextEventMatchingMask_untilDate_inMode_dequeue(
                objc2_app_kit::NSEventMask::LeftMouseUp,
                Some(&until),
                unsafe { objc2_foundation::NSDefaultRunLoopMode },
                false,
            );
            if up.is_some() {
                // A click: the button's own tracking takes the mouse-up.
                unsafe { msg_send![super(self), mouseDown: event] }
            } else if let Some(f) = self.ivars().on_hold.borrow().as_ref() {
                f(self);
            }
        }
    }
);

impl HoldButton {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(HoldIvars {
            on_hold: RefCell::new(None),
        });
        unsafe { msg_send![super(this), init] }
    }
}

/// The system's inline text predictions (macOS 14+) for a text view or field, when
/// it takes them; older systems and views that cannot are left as they are.
pub fn enable_inline_prediction(obj: &AnyObject) {
    let sel = sel!(setInlinePredictionType:);
    let responds: bool = unsafe { msg_send![obj, respondsToSelector: sel] };
    if responds {
        // NSTextInputTraitTypeYes
        let _: () = unsafe { msg_send![obj, setInlinePredictionType: 2isize] };
    }
}

/// Every text field of ours gets the system's inline predictions in its field
/// editor when editing begins (the fields themselves do not take the setting).
/// Returns the observer token, to be kept.
pub fn predictions_in_field_editors() -> Retained<objc2::runtime::ProtocolObject<dyn NSObjectProtocol>> {
    let block = block2::RcBlock::new(|note: std::ptr::NonNull<objc2_foundation::NSNotification>| {
        let note = unsafe { note.as_ref() };
        if let Some(info) = note.userInfo()
            && let Some(editor) = info.objectForKey(&*NSString::from_str("NSFieldEditor"))
        {
            enable_inline_prediction(&editor);
        }
    });
    unsafe {
        objc2_foundation::NSNotificationCenter::defaultCenter()
            .addObserverForName_object_queue_usingBlock(
                Some(&NSString::from_str("NSControlTextDidBeginEditingNotification")),
                None,
                None,
                &block,
            )
    }
}
