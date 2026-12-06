//! The main window, drawn with AppKit. [`MainWindow::render`] diffs a [`Snapshot`]
//! against the views it already has: cards are kept per task id, updated in place
//! and moved with animations, so reorders and column moves stay smooth.
//!
//! Layout: the timer row in a native toolbar unified with the titlebar (the
//! digits in its middle, the controls on the right), the board running under it,
//! split into four columns by 1 px dividers that fade in from the top. Each
//! column's title and count sit in a small glass chip right under the toolbar, in
//! the column's colour, floating over the cards; one header button switches the
//! whole board between lists and stacks.
//! The new-task field floats over the bottom of the board as a glass capsule.
//! A click on a card opens the task modal (`modal.rs`); minimal mode hides the
//! toolbar and shrinks the window to the timer row alone, at a larger size.

use std::cell::{Cell, RefCell};
use std::ptr::NonNull;
use std::rc::Rc;

use block2::{RcBlock, StackBlock};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::NSStringDrawing;
use objc2_app_kit::{
    NSAnimatablePropertyContainer, NSAnimationContext, NSAppearanceCustomization,
    NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSApplication, NSAutoresizingMaskOptions,
    NSBackingStoreType, NSBezelStyle, NSButton, NSColor, NSControlSize, NSEvent,
    NSEventModifierFlags, NSEventType, NSFloatingWindowLevel, NSFont,
    NSFontWeightMedium, NSFontWeightRegular, NSImage, NSLineBreakMode, NSNormalWindowLevel,
    NSPasteboard, NSPasteboardTypeString, NSSearchField, NSSearchToolbarItem, NSTextAlignment,
    NSTextField, NSToolbar, NSToolbarDisplayMode, NSToolbarFlexibleSpaceItemIdentifier,
    NSToolbarItem, NSToolbarSpaceItemIdentifier, NSView, NSWindow, NSWindowOrderingMode,
    NSWindowStyleMask, NSWindowTitleVisibility, NSWindowToolbarStyle,
};
use objc2_core_graphics::CGMutablePath;
use objc2_foundation::{NSArray, NSNumber, NSObjectNSKeyValueCoding, NSValue};
use objc2_foundation::{NSCopying, NSPoint, NSRect, NSSize, NSString, ns_string};
use objc2_quartz_core::{
    CABasicAnimation, CALayer, CAMediaTiming, CAMediaTimingFunction, CAShapeLayer,
    CASpringAnimation, NSValueCATransform3DAdditions, kCALineCapRound,
};
use yatt_core::{Status, TaskId};

pub use crate::board::DemoPointer;
use crate::board::{Board, ColumnGeom};

/// A real mouse event for the demo script to send through the window.
#[derive(Debug, Clone, Copy)]
pub enum DemoMouse {
    Down,
    Drag,
    Up,
}
use crate::titlerow::TITLE_ROW_H;
use crate::classes::{
    ActionTarget, BottomFade, EditCmd, Fill, FillView, FlippedView,
    PassView, PlainToolbarItem, RootView, ToolbarDelegate, WindowDelegate, editing_in_web_view,
    editing_text,
};
use crate::modal::Modal;
use crate::model::{COLS, Snapshot, TimerSnap, UiEvent, format_clock};
use crate::motion;
use crate::cardmotion;
use crate::style;

pub type Sink = Rc<dyn Fn(UiEvent)>;

/// The toolbar's timer item: room for the longest clock («0:00:00»), the
/// digits centred in it; the item itself stands in the toolbar's middle.
const TIMER_ITEM_W: f64 = 100.0;
/// Height of the timer row in the toolbar.
const TOOLBAR_H: f64 = 40.0;
/// The progress ring (minimal mode only): diameter and stroke.
const RING_D_MINI: f64 = 34.0;
const RING_LINE: f64 = 3.0;
const PAD: f64 = 16.0;
const GROUPING_KEY: &str = "grouping";
/// A column's width, as drawn: the 216 pt card with 24 pt of air on each side.
/// Four fit when the board is four times this wide, otherwise three do and the
/// rest scroll in.
const COLUMN_W: f64 = 264.0;
const COLUMN_MIN_W: f64 = COLUMN_W;
const COLUMN_MAX_W: f64 = COLUMN_W;
/// The board's least width: three columns of the least width.
const MIN_BOARD_W: f64 = 2.25 * COLUMN_MIN_W;
/// The inspector's width.
const INSPECTOR_W: f64 = 400.0;
/// The board at its widest: every column at its most.
const BOARD_MAX_W: f64 = COLS as f64 * COLUMN_MAX_W;
/// Column chips: height and distance from the top of the board.
const CHIP_H: f64 = 16.0;
const CHIP_TOP: f64 = 4.0;
/// Column chips: the text's inset at each end, and the gap before the count
/// (labels bring 2 pt of inset of their own, so the ink sits 2 pt further in).
const CHIP_PAD: f64 = 4.0;
const CHIP_GAP: f64 = 1.0;
/// The new-task capsule.
const CAPSULE_H: f64 = 36.0;
const CAPSULE_MAX_W: f64 = 370.0;
/// The bottom bar's height, as the toolbar's; the capsule is centred in it.
const BOTTOM_BAR_H: f64 = 52.0;
/// The colour swatch in the capsule's end: its size and its distance from the edge.
const SWATCH_D: f64 = 24.0;
/// The design's hairline: 0.67 pt (one device pixel at 1.5x, as Sketch draws it).
const HAIR: f64 = 0.67;
/// Where «open in a window»'s disc starts in its toolbar view, so that it
/// stands 8 pt from the board's edge.
const LOOK_X: f64 = 3.0;
/// The board's rim: lighter than drawn (asked for).
const BOARD_RIM_ALPHA: f64 = 0.25;
/// How far past shut the closing pane is aimed (see `set_inspector`).
const CLOSE_PAST: f64 = 24.0;

/// Lets a hidden view (the inspector's own glass) be squeezed to nothing:
/// its content keeps a least width of 10 pt otherwise, and the split view
/// would hold the closing pane there and finish the slide in one jump.
fn let_shrink(v: &NSView) {
    v.setContentCompressionResistancePriority_forOrientation(1.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
    for s in v.subviews().iter() {
        let_shrink(&s);
    }
}

/// The board strip for a viewport this wide: how many columns show and how
/// wide the strip is. Four columns when they fit at their least width, else
/// three, the rest scrolling in; always whole columns across the viewport.
fn strip_for(vw: f64, minimal: bool) -> (usize, f64) {
    let visible = if vw >= COLS as f64 * COLUMN_MIN_W { COLS } else { 3 };
    let col_w = (vw / visible as f64).floor().clamp(COLUMN_MIN_W, COLUMN_MAX_W);
    let w = if minimal || visible == COLS { vw } else { col_w * COLS as f64 };
    (visible, w)
}
/// The column divider beside a header, as drawn: dashes (top, length) down
/// from the header's top, then solid from `HEAD_SOLID` on.
const HEAD_DASHES: [(f64, f64); 5] = [(0.0, 2.0), (5.5, 3.5), (12.5, 3.5), (20.0, 3.5), (27.0, 3.5)];
const HEAD_SOLID: f64 = 34.0;
/// The text's margin from the capsule's left end (and above and below one line).
const CAPSULE_INSET: f64 = 12.0;
const SWATCH_INSET: f64 = 6.0;
const CAPSULE_BOTTOM: f64 = (BOTTOM_BAR_H - CAPSULE_H) / 2.0;
/// The fade under the capsule: from clear to the background over this height.
const BOTTOM_FADE_H: f64 = 72.0;
/// How far a list scrolls under the toolbar before the bar's material and
/// hairline are fully in.
const BAR_FADE_IN: f64 = 12.0;
/// The clock's digits in minimal mode: font size, the step from one digit to the
/// next and from a colon on (tabular figures, tracked tight), and height.
const DIGITS_MINI: (f64, f64, f64, f64) = (46.0, 26.0, 12.0, 56.0);
/// The same in the toolbar.
const DIGITS_BAR: (f64, f64, f64, f64) = (24.0, 15.0, 7.0, 32.0);
/// Each digit's label is this much wider than its step, so the glyph is never
/// clipped by the field's inset; neighbouring labels overlap, glyphs don't.
const DIGIT_PAD: f64 = 6.0;
/// Minimal mode: just the timer.
const MINI_SIZE: (f64, f64) = (300.0, 136.0);

pub struct MainWindow {
    ui: Rc<Ui>,
}

/// A task in a window of its own: its pane (editor, title, tags, time) and the window.
struct ExtraWin {
    modal: Rc<Modal>,
    win: Rc<crate::taskwindow::TaskWindow>,
}

struct Ui {
    title_row: crate::titlerow::TitleRow,
    mtm: MainThreadMarker,
    window: Retained<NSWindow>,
    root: Retained<RootView>,
    /// The board's horizontal scroll view, its document, and what stays put over it.
    hscroll: Retained<objc2_app_kit::NSScrollView>,
    /// The window's material under everything, and on it the board's rim: as
    /// drawn, 0.67 pt of 25% white outside the board's rounded edge.
    under: Retained<NSView>,
    /// `under` took the inspector glass's make (so task windows can copy it).
    under_matched: Cell<bool>,
    strip: Retained<FlippedView>,
    pinned: Retained<PassView>,
    /// The columns' split view, under the board's other layers.
    _split_view: Retained<crate::classes::ColumnsSplit>,
    sink: Sink,
    header: Header,
    /// The timer in the system's menu bar.
    status: crate::menubar::StatusBar,
    toolbar: Retained<NSToolbar>,
    /// The toolbar's one item, holding the header's view outside minimal mode.
    timer_item: Retained<NSToolbarItem>,
    search: Rc<crate::searchglass::SearchGlass>,
    /// Height of the titlebar with the toolbar: where the board starts.
    top_inset: Cell<f64>,
    /// Everything below the header; hidden in minimal mode.
    board: Retained<FlippedView>,
    dividers: [Retained<FillView>; COLS - 1],
    /// The dividers' dashes beside the column headers, as drawn.
    dashes: Vec<Retained<FillView>>,
    columns: [Column; COLS],
    /// Holds the column chips above the cards; clicks elsewhere fall through.
    heads: Retained<PassView>,
    capsule: Retained<NSView>,
    bottom_fade: Retained<BottomFade>,
    new_task: crate::notes::NotesEditor,
    placeholder: Retained<NSTextField>,
    cards: Rc<Board>,
    modal: Modal,
    /// The inspector pane on the right: the open task.
    inspector: Retained<objc2_app_kit::NSSplitViewItem>,
    /// The grouping menu's three items, to tick the chosen one.
    grouping_items: Vec<Retained<objc2_app_kit::NSMenuItem>>,
    /// The new-task capsule's colour: the button, its popover, the chosen colour.
    palette_button: Retained<NSButton>,
    palette: crate::palette::Palette,
    settings: crate::settings::SettingsWindow,
    /// The task in a window of its own (when the settings say so).
    task_window: crate::taskwindow::TaskWindow,
    /// The inspector's view controller: the pane goes back to it from the window.
    inspector_vc: Retained<objc2_app_kit::NSViewController>,
    /// The inspector's own view: clips the pane, which keeps its width inside.
    pane_host: Retained<crate::classes::PanelView>,
    /// The pane's width while it slides (0 when it follows the host).
    pane_full: Rc<Cell<f64>>,
    /// Whether the pane is in the task window now (not in the inspector).
    in_window: Cell<bool>,
    /// The open task goes to its own window whatever the setting (a double click).
    force_window: Rc<Cell<bool>>,
    /// More tasks open in windows of their own, one window per task.
    extra: RefCell<std::collections::HashMap<TaskId, Rc<ExtraWin>>>,
    /// Where the next such window cascades from.
    cascade: Cell<NSPoint>,
    new_color: Cell<usize>,
    /// The capsule's height now: one line, or taller while the text wraps.
    capsule_h: Cell<f64>,
    /// The board strip's width as shown, and its glide to a new column count:
    /// a spring (position, velocity, last step's clock, target).
    strip_shown: Cell<f64>,
    strip_anim: RefCell<Option<StripAnim>>,
    visible_cols: Cell<usize>,
    /// How many items the toolbar has without the inspector's section.
    base_toolbar_len: Cell<usize>,
    /// Identifiers of that section (its tracking separator first), in the
    /// toolbar only while the inspector is open.
    inspector_ids: Vec<Retained<NSString>>,
    /// Set once the `Ui` exists, for the toolbar items' actions.
    _inspector_ui: Rc<RefCell<Option<std::rc::Weak<Ui>>>>,
    /// The pane's width as it slides (on the motion engine).
    pane_w: RefCell<Option<crate::animation::value::Animated>>,
    /// The pane is on its way shut.
    pane_closing: Cell<bool>,
    /// While the pane slides: the strip's width at the start, its width and
    /// column count at the end, and how far the slide has got (0 to 1).
    strip_slide: Cell<Option<(f64, f64, usize, f64)>>,
    /// A pane dragged shut waits for the mouse to be let go.
    waiting_let_go: Cell<bool>,
    minimal: Cell<bool>,
    /// The window frame to go back to when leaving minimal mode.
    saved_frame: Cell<NSRect>,
    last: RefCell<Option<Snapshot>>,
    /// Copied cards, `(title, notes)`, and the text put on the pasteboard with them.
    clipboard: RefCell<(Vec<(String, String)>, String)>,
    // Kept alive for as long as the window: AppKit holds targets and delegates weakly.
    _retained: RefCell<Vec<Retained<AnyObject>>>,
}

struct Header {
    view: Retained<FlippedView>,
    digits_box: Retained<FlippedView>,
    digits: RefCell<Vec<Retained<NSTextField>>>,
    shown_clock: RefCell<String>,
    phase: Retained<NSTextField>,
    tasks: Retained<NSTextField>,
    primary: Retained<NSButton>,
    stopwatch: Retained<NSButton>,
    skip: Retained<NSButton>,
    stop: Retained<NSButton>,
    mini: Retained<NSButton>,
    ring: Ring,
    /// The 🍅 in the toolbar: a click starts or pauses, the chevron opens the
    /// pomodoro's lengths.
    durations: Rc<crate::durations::Durations>,
    /// The same controls as native toolbar items.
    bar: Bar,
    minimal: Cell<bool>,
}

struct Column {
    view: Retained<FlippedView>,
    tint: Retained<FillView>,
    chip: Retained<FillView>,
    /// The card material under the chip: blur and saturation.
    chip_glass: Retained<NSView>,
    title: Retained<NSTextField>,
    count: Retained<NSTextField>,
    highlighted: Cell<bool>,
    /// The column's middle on the board, set by the layout.
    middle: Cell<f64>,
}

impl MainWindow {
    pub fn new(mtm: MainThreadMarker, sink: Sink) -> Self {
        // Text as the design draws it: no font smoothing (it thickens every stroke).
        // (Read when the app starts: from the second launch on.)
        objc2_foundation::NSUserDefaults::standardUserDefaults()
            .setInteger_forKey(0, &NSString::from_str("AppleFontSmoothing"));
        // A double click (or the context menu) opens a task in a window of its own
        // whatever the setting: noted here, then it is an ordinary open.
        let force_window = Rc::new(Cell::new(false));
        let ui_slot: Rc<RefCell<Option<std::rc::Weak<Ui>>>> = Rc::new(RefCell::new(None));
        let sink: Sink = {
            let (real, flag, slot) = (sink, force_window.clone(), ui_slot.clone());
            Rc::new(move |e| {
                match e {
                    UiEvent::OpenInWindow(id) | UiEvent::OpenTask(id)
                        if slot
                            .borrow()
                            .as_ref()
                            .and_then(|w| w.upgrade())
                            .is_some_and(|ui| ui.focus_extra(id)) => {}
                    UiEvent::OpenInWindow(id) => {
                        let other_open = slot
                            .borrow()
                            .as_ref()
                            .and_then(|w| w.upgrade())
                            .and_then(|ui| ui.modal.open_task())
                            .is_some_and(|open| open != id);
                        if other_open {
                            // The inspector keeps its task; this one gets a window.
                            real(UiEvent::OpenInWindow(id));
                        } else {
                            flag.set(true);
                            real(UiEvent::OpenTask(id));
                        }
                    }
                    // The open note stands in a window of its own: another
                    // one gets a window too, never takes that one's place.
                    UiEvent::OpenTask(id)
                        if slot
                            .borrow()
                            .as_ref()
                            .and_then(|w| w.upgrade())
                            .is_some_and(|ui| ui.in_window.get() && ui.modal.open_task().is_some_and(|o| o != id)) =>
                    {
                        real(UiEvent::OpenInWindow(id));
                    }
                    UiEvent::OpenSettings(tab) => {
                        if let Some(ui) = slot.borrow().as_ref().and_then(|w| w.upgrade()) {
                            ui.settings.show_tab(tab);
                        }
                    }
                    e => real(e),
                }
            })
        };
        // Room for three columns of cards, no more; the system keeps the size the
        // window had last time.
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(980.0, 640.0));
        let style = NSWindowStyleMask::Titled
            | NSWindowStyleMask::Closable
            | NSWindowStyleMask::Miniaturizable
            | NSWindowStyleMask::Resizable
            | NSWindowStyleMask::FullSizeContentView;
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                frame,
                style,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(ns_string!("yatt"));
        // The board runs under the toolbar; the system softens the edge where
        // each column's rows go under it (the columns are split-view items, so
        // all three get the same effect).
        // Transparent: no titlebar background of its own, so the bar never
        // lights up when the mouse goes over it.
        window.setTitlebarAppearsTransparent(true);
        // The system's own separator, as in Finder: the line shows when content has
        // gone under the toolbar and not before.
        window.setTitlebarSeparatorStyle(objc2_app_kit::NSTitlebarSeparatorStyle::None);
        eprintln!(
            "window titlebar separator style: {:?}, titlebar transparent: {}",
            window.titlebarSeparatorStyle(),
            window.titlebarAppearsTransparent()
        );
        window.setTitleVisibility(NSWindowTitleVisibility::Hidden);
        window.setMinSize(NSSize::new(760.0, 480.0));
        window.setMaxSize(NSSize::new(BOARD_MAX_W, f64::MAX));

        // Opaque and theme-aware: pure white in light mode, the system's dark
        // text background in dark mode.
        window.setOpaque(true);
        window.setBackgroundColor(Some(&NSColor::textBackgroundColor()));
        let root = RootView::new(mtm, frame);
        // The board's width follows the inspector (`Ui::fit_root`): only the
        // height is automatic.
        root.setAutoresizingMask(NSAutoresizingMaskOptions::ViewHeightSizable);
        // The content comes from a view controller: the columns are the items of
        // a split-view controller, as in Finder.
        let root_vc = objc2_app_kit::NSViewController::new(mtm);
        root_vc.setView(&root);

        let mut retained: Vec<Retained<AnyObject>> = Vec::new();
        retained.extend(crate::eventlog::install());
        // The system's inline predictions in every text field of ours (kept for the
        // life of the app).
        std::mem::forget(crate::classes::predictions_in_field_editors());
        let header = Header::new(mtm, &sink, &mut retained);
        let status = {
            let (a, b, c) = (sink.clone(), sink.clone(), sink.clone());
            let front = || {
                let mtm = MainThreadMarker::new().expect("main thread");
                let app = NSApplication::sharedApplication(mtm);
                #[allow(deprecated)]
                app.activateIgnoringOtherApps(true);
                if let Some(w) = app.windows().firstObject() {
                    w.deminiaturize(None);
                    w.makeKeyAndOrderFront(None);
                }
            };
            crate::menubar::StatusBar::new(
                mtm,
                move || {
                    let mtm = MainThreadMarker::new().expect("main thread");
                    let app = NSApplication::sharedApplication(mtm);
                    #[allow(deprecated)]
                    app.activateIgnoringOtherApps(true);
                    if let Some(w) = app.windows().firstObject() {
                        w.makeKeyAndOrderFront(None);
                    }
                },
                move || a(UiEvent::StartPause),
                move || b(UiEvent::Stop),
                move |id| {
                    front();
                    c(UiEvent::OpenTask(id));
                },
            )
        };
        // The timer row lives in a native toolbar, unified with the titlebar.
        let timer_item = PlainToolbarItem::item(mtm, ns_string!("yatt.timer"));
        timer_item.setView(Some(&header.view));
        // Plain text in the toolbar: no bubble (see `PlainToolbarItem`).
        timer_item.setBordered(false);
        #[allow(deprecated)]
        {
            timer_item.setMinSize(NSSize::new(TIMER_ITEM_W, TOOLBAR_H));
            timer_item.setMaxSize(NSSize::new(TIMER_ITEM_W, TOOLBAR_H));
        }
        // Search: our own glass button that stretches into a field on the
        // motion engine's spring; every keystroke narrows the board.
        let search = {
            let sink = sink.clone();
            crate::searchglass::SearchGlass::new(mtm, move |t| sink(UiEvent::SetFilter(t)))
        };
        let search_item = crate::classes::PlainToolbarItem::item(mtm, ns_string!("yatt.search"));
        search_item.setView(Some(&search.host));
        search_item.setToolTip(Some(ns_string!("Поиск (⌘F)")));
        let split_view = crate::classes::ColumnsSplit::new(mtm);
        split_view.setVertical(true);
        split_view.setDividerStyle(objc2_app_kit::NSSplitViewDividerStyle::Thin);
        // The toolbar follows the column dividers: one section per column, so each
        // column's scroll view gets the edge effect under its own part of the bar.
        let seps: Vec<Retained<NSToolbarItem>> = (0..COLS - 1)
            .map(|i| {
                let t = objc2_app_kit::NSTrackingSeparatorToolbarItem::trackingSeparatorToolbarItemWithIdentifier_splitView_dividerIndex(
                    &NSString::from_str(&format!("yatt.sep{i}")),
                    &split_view,
                    i as isize,
                );
                Retained::into_super(t)
            })
            .collect();
        let toolbar =
            NSToolbar::initWithIdentifier(NSToolbar::alloc(mtm), ns_string!("yatt.toolbar"));
        // … [digits] … [Старт] [Секундомер] [Пропустить] [Стоп] [▤ ⤡]
        let bar = &header.bar;
        let inspector_ui = ui_slot.clone();
        // The inspector's own section of the toolbar (right of the inspector's
        // tracking separator): palette, trash, close. Hidden while it is shut.
        let inspector_items: Vec<Retained<NSToolbarItem>> = [
            ("yatt.look", "rectangle.on.rectangle.dashed", "Открыть в отдельном окне"),
            ("yatt.trash", "trash", "Удалить (⌘Z вернёт)"),
            ("yatt.closeTask", "xmark", "Закрыть (esc)"),
        ]
        .iter()
        .enumerate()
        .map(|(i, (id, sym, tip))| {
            let item = NSToolbarItem::initWithItemIdentifier(
                NSToolbarItem::alloc(mtm),
                &NSString::from_str(id),
            );
            item.setToolTip(Some(&NSString::from_str(tip)));
            {
                let (w, sym, tip) = (objc2::rc::Weak::from_retained(&item), sym.to_string(), tip.to_string());
                crate::style::themed(move || if let Some(i) = w.load() { i.setImage(dim_symbol(&sym, &tip).as_deref()) });
            }
            item.setMinSize(NSSize::new(36.0, 36.0));
            item.setMaxSize(NSSize::new(36.0, 36.0));
            let weak = inspector_ui.clone();
            let target = ActionTarget::new(mtm, move || {
                if let Some(ui) = weak.borrow().as_ref().and_then(|w| w.upgrade()) {
                    match i {
                        // The task goes to a window of its own; the pane shuts.
                        0 => {
                            if ui.modal.open_task().is_some() {
                                ui.force_window.set(true);
                                ui.present(true);
                            }
                        }
                        1 => ui.modal.delete_open(),
                        _ => ui.modal.close_open(),
                    }
                }
            });
            unsafe {
                item.setTarget(Some(&target));
                item.setAction(Some(ActionTarget::sel()));
            }
            retained.push(Retained::into_super(Retained::into_super(target)));
            item
        })
        .collect();
        // «Open in a window» stands 8 pt from the board's edge, as the
        // header's buttons stand from theirs: the toolbar's own bubble sits
        // a point further in (the divider), so this one is a plain item with
        // a glass disc of its own, placed by hand.
        // «Open in a window» stands as far from the board's edge as from the
        // window's top (8 pt): a plain item with the system's glass button,
        // placed by hand (the toolbar's own bubble sits a point further in).
        let inspector_items: Vec<Retained<NSToolbarItem>> = {
            let mut v = inspector_items;
            let old = v[0].clone();
            let item = crate::classes::PlainToolbarItem::item(mtm, &old.itemIdentifier());
            item.setLabel(&old.label());
            item.setToolTip(old.toolTip().as_deref());
            let host = FlippedView::new(mtm, NSRect::new(NSPoint::ZERO, NSSize::new(LOOK_X + 36.0, 36.0)));
            let b = unsafe { NSButton::buttonWithTitle_target_action(ns_string!(""), None, None, mtm) };
            b.setBezelStyle(objc2_app_kit::NSBezelStyle::Glass);
            // A plain symbol tinted with the bar's ink (the dimmed palette
            // image went opaque under the Large scale).
            {
                let w = objc2::rc::Weak::from_retained(&b);
                crate::style::themed(move || if let Some(b) = w.load() { b.setImage(ink_symbol("rectangle.on.rectangle.dashed", "Открыть в отдельном окне", true).as_deref()) });
            }
            b.setImagePosition(objc2_app_kit::NSCellImagePosition::ImageOnly);
            unsafe {
                b.setTarget(old.target().as_deref());
                b.setAction(old.action());
            }
            b.setToolTip(old.toolTip().as_deref());
            b.setFrame(NSRect::new(NSPoint::new(LOOK_X, 0.0), NSSize::new(36.0, 36.0)));
            host.addSubview(&b);
            item.setView(Some(&host));
            v[0] = item;
            v
        };
        // The grouping dropdown: the avatar as its own glass disc (like the
        // search button's platter), the menu on click. A plain view item —
        // the menu toolbar item padded its disc and sat its button wider than
        // the picture, which threw the header's 8 pt spacing off.
        let grouping_item = {
            use crate::board::Grouping;
            let menu = objc2_app_kit::NSMenu::new(mtm);
            let saved = load_grouping();
            let mut menu_items: Vec<Retained<objc2_app_kit::NSMenuItem>> = Vec::new();
            for (title, g) in [
                ("Без группировки", Grouping::None),
                ("По тегу", Grouping::Tag),
                ("По цвету", Grouping::Color),
            ] {
                let weak = inspector_ui.clone();
                let target = ActionTarget::new(mtm, move || {
                    if let Some(ui) = weak.borrow().as_ref().and_then(|w| w.upgrade()) {
                        ui.set_grouping(g);
                    }
                });
                let it = unsafe {
                    objc2_app_kit::NSMenuItem::initWithTitle_action_keyEquivalent(
                        objc2_app_kit::NSMenuItem::alloc(mtm),
                        &NSString::from_str(title),
                        Some(ActionTarget::sel()),
                        ns_string!(""),
                    )
                };
                unsafe { it.setTarget(Some(&target)) };
                it.setState(if g == saved {
                    objc2_app_kit::NSControlStateValueOn
                } else {
                    objc2_app_kit::NSControlStateValueOff
                });
                menu.addItem(&it);
                menu_items.push(it);
                retained.push(Retained::into_super(Retained::into_super(target)));
            }
            let item = crate::classes::PlainToolbarItem::item(mtm, ns_string!("yatt.grouping"));
            item.setToolTip(Some(ns_string!("Группировка карточек")));
            // The disc sits at the view's left; the 4 pt the wider view adds on
            // the right are the 8 pt from the disc to the window's edge (the
            // toolbar's own inset is 4). The viewer keeps the view 36 pt tall,
            // centred in the bar like the search button's platter.
            let host = FlippedView::new(mtm, NSRect::new(NSPoint::ZERO, NSSize::new(41.0, 36.0)));
            let b = unsafe {
                NSButton::buttonWithTitle_target_action(ns_string!(""), None, None, mtm)
            };
            b.setBordered(false);
            b.setImage(avatar().or_else(|| symbol("person.crop.circle.fill", "Профиль")).as_deref());
            b.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(36.0, 36.0)));
            {
                // Radian's kind of dropdown: a glass popover whose one
                // highlight glides between the rows (the NSMenu keeps the
                // state and the actions).
                let rows: Vec<(String, Box<dyn Fn()>)> = menu_items
                    .iter()
                    .map(|it| {
                        let title = it.title().to_string();
                        let it = it.clone();
                        let f: Box<dyn Fn()> = Box::new(move || unsafe {
                            if let (Some(t), Some(a)) = (it.target(), it.action()) {
                                let _: () = objc2::msg_send![&*t, performSelector: a, withObject: &*it];
                            }
                        });
                        (title, f)
                    })
                    .collect();
                let glass_menu = crate::glassmenu::GlassMenu::new(mtm, rows);
                let items = menu_items.clone();
                let anchor: Retained<NSView> = Retained::into_super(Retained::into_super(b.clone()));
                let _ = &menu;
                let target = ActionTarget::new(mtm, move || {
                    let on = items.iter().position(|it| it.state() == objc2_app_kit::NSControlStateValueOn).unwrap_or(0);
                    glass_menu.set_checked(on);
                    glass_menu.toggle(&anchor);
                });
                unsafe {
                    b.setTarget(Some(&target));
                    b.setAction(Some(ActionTarget::sel()));
                }
                retained.push(Retained::into_super(Retained::into_super(target)));
            }
            // On the system's glass, like «open in a window»: the picture is
            // the glass's content, its rim the glass's own.
            let glass = objc2_app_kit::NSGlassEffectView::new(mtm);
            glass.setCornerRadius(18.0);
            glass.setFrame(NSRect::new(NSPoint::new(0.5, 0.0), NSSize::new(36.0, 36.0)));
            glass.setContentView(Some(&b));
            // The glass of a button: it stretches and lights under the press
            // (as Radian's avatar: an interactive glass, the picture edge to
            // edge inside it, no padding).
            unsafe {
                use objc2::{msg_send, sel};
                let ok: bool = msg_send![&*glass, respondsToSelector: sel!(setEffectIsInteractive:)];
                if ok {
                    let _: () = msg_send![&*glass, setEffectIsInteractive: true];
                }
            }
            host.addSubview(&glass);
            item.setView(Some(&host));
            (item, menu_items)
        };
        // Dev aid: the system's own compact search beside ours, to compare.
        let native_cmp = {
            let it = NSSearchToolbarItem::initWithItemIdentifier(NSSearchToolbarItem::alloc(mtm), ns_string!("yatt.nativeSearch"));
            unsafe { let _: () = objc2::msg_send![&*it, setPrefersCompactRepresentation: true]; }
            Retained::into_super(it)
        };
        let mut items: Vec<Retained<NSToolbarItem>> = vec![
            timer_item.clone(),
            bar.start.clone(),
            bar.stopwatch.clone(),
            bar.skip.clone(),
            bar.stop.clone(),
            bar.mini.clone(),
            search_item.clone(),
            seps[0].clone(),
            seps[1].clone(),
            inspector_items[0].clone(),
            inspector_items[1].clone(),
            inspector_items[2].clone(),
            seps[2].clone(),
            grouping_item.0.clone(),
        ];
        // The toolbar gives neighbouring items one shared bubble; a fixed space
        // between two items gives each its own.
        let id = |item: &Retained<NSToolbarItem>| item.itemIdentifier();
        let flexible = unsafe { NSToolbarFlexibleSpaceItemIdentifier }.copy();
        let space = unsafe { NSToolbarSpaceItemIdentifier }.copy();
        // The design's titlebar: only search and the avatar, at the right.
        let mut order: Vec<Retained<NSString>> = vec![flexible, id(&items[6]), space.clone(), id(&items[13])];
        if std::env::var_os("YATT_NATIVECMP").is_some() {
            order.insert(1, native_cmp.itemIdentifier());
            items.push(native_cmp.clone());
        }
        // The inspector's palette and trash in one bubble at the left of its section,
        // «close» in a bubble of its own at the right edge.
        let inspector_ids: Vec<Retained<NSString>> = vec![
            unsafe { objc2_app_kit::NSToolbarInspectorTrackingSeparatorItemIdentifier }.copy(),
            id(&items[9]),
            unsafe { NSToolbarFlexibleSpaceItemIdentifier }.copy(),
            id(&items[11]),
        ];
        let order = if crate::model::MINIMAL_MODE {
            [order, vec![id(&items[5])]].concat()
        } else {
            order
        };
        let toolbar_delegate = ToolbarDelegate::new(mtm, items, order, inspector_ids.clone());
        toolbar.setDelegate(Some(ProtocolObject::from_ref(&*toolbar_delegate)));
        toolbar.setDisplayMode(NSToolbarDisplayMode::IconOnly);
        toolbar.setAllowsUserCustomization(false);
        // The toolbar's own rule is on (the system draws it only when content is under
        // the toolbar; the style on the window and the split items decides when).
        #[allow(deprecated)]
        toolbar.setShowsBaselineSeparator(true);
        retained.push(Retained::into_super(Retained::into_super(toolbar_delegate)));

        // The board tints the column under a dragged card through a weak handle,
        // filled in once `Ui` exists.
        let tint_target: Rc<RefCell<Option<std::rc::Weak<Ui>>>> = Rc::new(RefCell::new(None));
        let tint_target_for_board = tint_target.clone();
        let columns: [Column; COLS] = std::array::from_fn(|i| Column::new(mtm, i));
        let split_vc = objc2_app_kit::NSSplitViewController::new(mtm);
        split_vc.setSplitView(&split_view);
        let modal = Modal::new(mtm, &sink);
        // Created before its cards: each column's scroll view goes into the
        // column's own view controller (the canvas and the chips float over them).
        let cards = {
            let tint_target = tint_target_for_board.clone();
            Board::new(mtm, sink.clone(), move |col| {
                if let Some(ui) = tint_target.borrow().as_ref().and_then(|w| w.upgrade()) {
                    for i in 0..COLS {
                        ui.set_highlight(i, Some(i) == col);
                    }
                }
            })
        };
        // The columns' scroll views go into the column views, which lie side by
        // side in `strip`, the document of one horizontal scroll view: the board's
        // own split-view item, with the inspector the other.
        for (i, c) in columns.iter().enumerate() {
            let scroll = cards.scroll_view(i);
            scroll.setFrame(c.view.bounds());
            c.view.addSubview(scroll);
        }
        let hscroll = objc2_app_kit::NSScrollView::new(mtm);
        hscroll.setDrawsBackground(false);
        hscroll.setHasHorizontalScroller(false);
        hscroll.setHasVerticalScroller(false);
        hscroll.setHorizontalScrollElasticity(objc2_app_kit::NSScrollElasticity::Automatic);
        hscroll.setVerticalScrollElasticity(objc2_app_kit::NSScrollElasticity::None);
        // The columns run under the toolbar themselves; this one adds no inset.
        hscroll.setAutomaticallyAdjustsContentInsets(false);
        let strip = FlippedView::new(mtm, NSRect::ZERO);
        hscroll.setDocumentView(Some(&strip));
        cards.set_outer_scroll(hscroll.clone());
        {
            let vc = objc2_app_kit::NSViewController::new(mtm);
            // The board is a plain container holding the scroll view: its own
            // layer carries the corner, the clip and the rim. The scroll
            // view's layer on macOS 26 does not draw a border (its content
            // sits in system layers of its own).
            let board = NSView::new(mtm);
            board.setWantsLayer(true);
            hscroll.setFrame(board.bounds());
            hscroll.setAutoresizingMask(
                objc2_app_kit::NSAutoresizingMaskOptions::ViewWidthSizable
                    | objc2_app_kit::NSAutoresizingMaskOptions::ViewHeightSizable,
            );
            board.addSubview(&hscroll);
            vc.setView(&board);
            let item = objc2_app_kit::NSSplitViewItem::splitViewItemWithViewController(&vc);
            item.setCanCollapse(false);
            // The board scrolls sideways when narrow: it may give the pane room.
            item.setMinimumThickness(760.0 - INSPECTOR_W);
            // The system's line under the toolbar, as in Finder: there while rows
            // are scrolled under it, gone at the top. The outer horizontal scroll
            // view hides the columns from the system, so we say when: only when it
            // changes, and nothing in the toolbar is touched.
            item.setTitlebarSeparatorStyle(objc2_app_kit::NSTitlebarSeparatorStyle::None);
            {
                let item = item.clone();
                let window = window.clone();
                let shown = std::cell::Cell::new(false);
                *cards.on_scrolled.borrow_mut() = Some(Box::new(move |up: f64| {
                    let want = up > 0.5;
                    if shown.replace(want) != want {
                        let style = if want {
                            objc2_app_kit::NSTitlebarSeparatorStyle::Line
                        } else {
                            objc2_app_kit::NSTitlebarSeparatorStyle::None
                        };
                        // The window's own style and the board item's, together.
                        window.setTitlebarSeparatorStyle(style);
                        item.setTitlebarSeparatorStyle(style);
                        #[allow(deprecated)]
                        let rule = window.toolbar().is_some_and(|t| t.showsBaselineSeparator());
                        eprintln!(
                            "toolbar line: {want}: window {:?}, item {:?}, toolbar style {:?}, rule {}",
                            window.titlebarSeparatorStyle(),
                            item.titlebarSeparatorStyle(),
                            window.toolbarStyle(),
                            rule,
                        );
                    }
                }));
            }
            split_vc.addSplitViewItem(&item);
            unsafe { retained.push(Retained::cast_unchecked::<AnyObject>(vc)) };
        }
        // The open task lives in an inspector pane on the right, as in Calendar:
        // collapsed until a card is opened.
        // The pane's content keeps its width while the pane slides: it sits in
        // a clipping host, anchored to the host's left edge, so the slide
        // uncovers it instead of squeezing it (the text never reflows).
        let pane_full: Rc<Cell<f64>> = Rc::new(Cell::new(0.0));
        let pane_host = crate::classes::PanelView::new(mtm);
        pane_host.setClipsToBounds(true);
        pane_host.addSubview(&modal.panel);
        modal.set_material(false);
        *pane_host.ivars().on_layout.borrow_mut() = Some(Box::new({
            let (host, panel, full) = (pane_host.clone(), modal.panel.clone(), pane_full.clone());
            move || lay_out_pane(&host, &panel, full.get())
        }));
        let inspector = {
            let vc = objc2_app_kit::NSViewController::new(mtm);
            vc.setView(&pane_host);
            let item = objc2_app_kit::NSSplitViewItem::inspectorWithViewController(&vc);
            item.setMinimumThickness(INSPECTOR_W);
            item.setMaximumThickness(640.0);
            item.setPreferredThicknessFraction(0.0);
            item.setCanCollapse(true);
            item.setCollapsed(true);
            // Shutting the pane never resizes the window: the board takes its room.
            item.setCollapseBehavior(objc2_app_kit::NSSplitViewItemCollapseBehavior::PreferResizingSiblingsWithFixedSplitView);
            item.setTitlebarSeparatorStyle(objc2_app_kit::NSTitlebarSeparatorStyle::None);
            split_vc.addSplitViewItem(&item);
            let vc_keep = vc.clone();
            unsafe { retained.push(Retained::cast_unchecked::<AnyObject>(vc)) };
            (item, vc_keep)
        };
        let (inspector, inspector_vc) = inspector;
        // The system's soft scroll edges (its progressive blur) over the
        // notes, at the pane's top and bottom: accessories of the pane's
        // split item with the soft style, as AppKit offers it (macOS 26.1).
        if std::env::var_os("YATT_NO_SOFT_EDGES").is_none() {
            soft_edge_accessories(mtm, &inspector);
            // Off: its accessory makes the titlebar 36 pt taller, over the
            // title row, and the titlebar takes the row's clicks (▶, 🍅).
            if std::env::var_os("YATT_SOFT_TITLEBAR").is_some() {
                soft_titlebar(mtm, &window);
            }
        }
        // The split-view controller is the window's own content controller, as in
        // Finder, so the toolbar knows the three columns and gives each one its
        // scroll edge effect. Everything else (board, modal) lies over it in
        // `root`, a non-arranged subview of the split view.
        // The toolbar after the columns are split items (its tracking separators
        // follow their dividers), before the controller becomes the content.
        window.setToolbar(Some(&toolbar));
        // The window follows the system's theme; the board is the system's
        // window background (#1E1E1E in the dark).
        window.setBackgroundColor(Some(&NSColor::windowBackgroundColor()));
        window.setToolbarStyle(NSWindowToolbarStyle::Unified);
        window.setContentViewController(Some(&split_vc));
        // The design's window: glass behind everything, the board a rounded tile
        // of #1E1E1E on it (corners 16, a hairline of 25% white), the task pane
        // straight on the glass.
        // The pane itself is the system's inspector glass (the window is not
        // opaque, so it shows what is behind the window); round the board's
        // corners the window shows the design's tint, #0C0C0C at 85%.
        window.setOpaque(false);
        window.setBackgroundColor(Some(&NSColor::underPageBackgroundColor().colorWithAlphaComponent(0.85)));
        // Round the board's corners the window is the same inspector material as
        // the pane, never a dark hole.
        let under_view: Retained<NSView>;
        {
            let sv = split_vc.view();
            if let Some(split) = sv.downcast_ref::<objc2_app_kit::NSSplitView>() {
                split.setArrangesAllSubviews(false);
            }
            // The system's inspector glass, one sheet under the whole window:
            // what shows round the board's corners and the pane itself are
            // the same material (the pane's own glass is switched off, see
            // `unify_pane_glass`).
            let under_fx = objc2_app_kit::NSGlassEffectView::new(mtm);
            let under = &under_fx;
            under.setStyle(objc2_app_kit::NSGlassEffectViewStyle::Regular);
            under.setCornerRadius(0.0);
            // The glass draws its own rim at its edge; laid 4 pt past every
            // side of the window, that rim is cut off and the window keeps
            // only its native edge.
            let b = sv.bounds();
            under.setFrame(NSRect::new(
                NSPoint::new(b.origin.x - 4.0, b.origin.y - 4.0),
                NSSize::new(b.size.width + 8.0, b.size.height + 8.0),
            ));
            under.setAutoresizingMask(
                objc2_app_kit::NSAutoresizingMaskOptions::ViewWidthSizable
                    | objc2_app_kit::NSAutoresizingMaskOptions::ViewHeightSizable,
            );
            sv.addSubview_positioned_relativeTo(&under, objc2_app_kit::NSWindowOrderingMode::Below, None);
            // Under the glass, the window's own sidebar material (the
            // desktop blurred behind the window, as Shortcuts' and other
            // sidebars have it): the glass lies on it, not on nothing.
            let base = objc2_app_kit::NSVisualEffectView::new(mtm);
            base.setMaterial(objc2_app_kit::NSVisualEffectMaterial::Sidebar);
            base.setBlendingMode(objc2_app_kit::NSVisualEffectBlendingMode::BehindWindow);
            base.setState(objc2_app_kit::NSVisualEffectState::FollowsWindowActiveState);
            // Past every edge too, like the glass: no rim of its own at the
            // window's edge.
            base.setFrame(NSRect::new(
                NSPoint::new(b.origin.x - 4.0, b.origin.y - 4.0),
                NSSize::new(b.size.width + 8.0, b.size.height + 8.0),
            ));
            base.setAutoresizingMask(
                objc2_app_kit::NSAutoresizingMaskOptions::ViewWidthSizable
                    | objc2_app_kit::NSAutoresizingMaskOptions::ViewHeightSizable,
            );
            sv.addSubview_positioned_relativeTo(&base, objc2_app_kit::NSWindowOrderingMode::Below, Some(&under));
            under_view = Retained::into_super(under_fx);
        }
        window.setBackgroundColor(Some(&NSColor::clearColor()));
        hscroll.setWantsLayer(true);
        hscroll.setDrawsBackground(true);
        hscroll.setBackgroundColor(&NSColor::windowBackgroundColor());
        hscroll.contentView().setDrawsBackground(true);
        hscroll.contentView().setBackgroundColor(&NSColor::windowBackgroundColor());
        crate::style::themed_bg(&hscroll, crate::style::ground);
        if let Some(b) = unsafe { hscroll.superview() } {
            crate::style::themed_bg(&b, crate::style::ground);
        }
        // The plate: its corner on its own layer, the content clipped by the
        // scroll view's (so nothing outside the plate's bounds is cut off).
        if let Some(layer) = unsafe { hscroll.superview() }.and_then(|b| b.layer()) {
            crate::style::round(&layer, 16.0);
            layer.setMasksToBounds(false);
        }
        if let Some(layer) = hscroll.layer() {
            crate::style::round(&layer, 16.0);
            layer.setMasksToBounds(true);
        }
        // The plate's rim is an outside stroke of its own layer (a hard shadow
        // HAIR wider than it): it takes no room in the layout, and where the
        // plate meets the window's edge the window cuts it off. White at 25% in
        // the dark (the design), the system separator in the light.
        if let Some(b) = unsafe { hscroll.superview() } {
            if let Some(l) = b.layer() {
                // Over the pane beside it, so the stroke on that side shows.
                l.setZPosition(1.0);
                let stroke = objc2_quartz_core::CALayer::new();
                stroke.setName(Some(objc2_foundation::ns_string!("yatt.plateStroke")));
                stroke.setBorderWidth(HAIR);
                stroke.setZPosition(1000.0);
                l.addSublayer(&stroke);
            }
            // The stroke's path follows the plate's own frame, every change.
            b.setPostsFrameChangedNotifications(true);
            plate_rim_path(&b);
            {
                let w = objc2::rc::Weak::from_retained(&b);
                let block = block2::RcBlock::new(move |_n: std::ptr::NonNull<objc2_foundation::NSNotification>| {
                    if let Some(v) = w.load() {
                        plate_rim_path(&v);
                    }
                });
                let token = unsafe {
                    objc2_foundation::NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                        Some(objc2_app_kit::NSViewFrameDidChangeNotification),
                        Some(&b),
                        None,
                        &block,
                    )
                };
                std::mem::forget(token);
            }
            let w = objc2::rc::Weak::from_retained(&b);
            crate::style::themed(move || {
                if let Some(l) = w.load().and_then(|v| v.layer()) {
                    let c = if crate::style::dark() {
                        NSColor::colorWithWhite_alpha(1.0, BOARD_RIM_ALPHA)
                    } else {
                        NSColor::separatorColor()
                    };
                    if let Some(st) = plate_stroke(&l) {
                        st.setBorderColor(Some(&crate::style::cg(&c)));
                    }
                }
            });
        }
        split_vc.view().layoutSubtreeIfNeeded();
        // The board layers (cards, chips, drops) lie over the columns in the same
        // strip, so they scroll sideways with them.
        for c in &columns {
            root.addSubview(&c.view);
        }
        strip.addSubview(&root);
        unsafe {
            retained.push(Retained::cast_unchecked::<AnyObject>(root_vc.clone()));
            retained.push(Retained::cast_unchecked::<AnyObject>(split_vc.clone()));
        }

        let board = FlippedView::new(mtm, NSRect::ZERO);
        root.addSubview(&board);
        // The capsule and the fade under it stay put over the scrolling columns.
        let pinned = PassView::new(mtm);
        split_view.addSubview(&pinned);
        let dividers: [Retained<FillView>; COLS - 1] = std::array::from_fn(|_| FillView::new(mtm, Fill::Separator));
        // The lines between the columns, under the cards.
        for d in &dividers {
            board.addSubview(d);
        }
        let dashes: Vec<Retained<FillView>> =
            (0..(COLS - 1) * HEAD_DASHES.len()).map(|_| FillView::new(mtm, Fill::Separator)).collect();
        for d in &dashes {
            board.addSubview(d);
        }
        board.addSubview(&cards.canvas);
        let heads = PassView::new(mtm);
        board.addSubview(&heads);

        let title_row = crate::titlerow::TitleRow::new(mtm, &sink, &header.durations, &mut retained);
        // The new-task capsule floats over the cards, under the dragged ones.
        let (capsule, capsule_content) = style::glass(mtm, CAPSULE_H / 2.0);
        // Nothing of the editor shows outside the capsule while it grows.
        capsule_content.setWantsLayer(true);
        if let Some(l) = capsule_content.layer() {
            l.setMasksToBounds(true);
            // The buttons' glass as it is, no fill of its own on top.
            l.setCornerRadius(CAPSULE_H / 2.0);
        }
        // The capsule is a small editor of the same native kind as the notes: the first
        // line is the task's name, lines after it may be checklists, lists, #tags.
        let new_task = crate::notes::NotesEditor::new(mtm, |_| {});
        new_task.use_pin_clip(mtm);
        new_task.view.setDrawsBackground(false);
        new_task.view.setHasVerticalScroller(false);
        new_task.set_inset(NSSize::new(CAPSULE_INSET, (CAPSULE_H - 17.0) / 2.0));
        capsule_content.addSubview(&new_task.view);
        let placeholder = NSTextField::labelWithString(
            ns_string!("Что еще сегодня сделаем…"),
            mtm,
        );
        placeholder.setFont(Some(&NSFont::systemFontOfSize(13.0)));
        placeholder.setTextColor(Some(&NSColor::tertiaryLabelColor()));
        capsule_content.addSubview_positioned_relativeTo(
            &placeholder,
            objc2_app_kit::NSWindowOrderingMode::Below,
            Some(&new_task.view),
        );
        let palette_button = {
            let b = NSButton::new(mtm);
            // The native hover: a circular bezel that shows only under the pointer.
            // Borderless: a bezel washes the dot's yellow out; the design has none.
            b.setBordered(false);
            b.setImagePosition(objc2_app_kit::NSCellImagePosition::ImageOnly);
            b.setToolTip(Some(ns_string!("Цвет новой задачи")));
            capsule_content.addSubview(&b);
            // The dot as layers, not an image: an image in the glass is drawn
            // washed out. #FFD600, 1 pt of 12% white inside, 0.67 pt of 50% black
            // outside.
            b.setWantsLayer(true);
            if let Some(l) = b.layer() {
                let pad = (28.0 - SWATCH_D) / 2.0;
                let rim = objc2_quartz_core::CALayer::new();
                rim.setFrame(NSRect::new(NSPoint::new(pad - HAIR, pad - HAIR), NSSize::new(SWATCH_D + 2.0 * HAIR, SWATCH_D + 2.0 * HAIR)));
                rim.setCornerRadius(SWATCH_D / 2.0 + HAIR);
                {
                    let rim = rim.clone();
                    crate::style::themed(move || rim.setBackgroundColor(Some(&crate::style::cg(&NSColor::separatorColor()))));
                }
                let dot = objc2_quartz_core::CALayer::new();
                dot.setFrame(NSRect::new(NSPoint::new(HAIR, HAIR), NSSize::new(SWATCH_D, SWATCH_D)));
                dot.setCornerRadius(SWATCH_D / 2.0);
                dot.setBackgroundColor(Some(&crate::style::cg(&NSColor::systemYellowColor())));
                dot.setBorderWidth(1.0);
                {
                    let dot = dot.clone();
                    crate::style::themed(move || dot.setBorderColor(Some(&crate::style::cg(&NSColor::secondarySystemFillColor()))));
                }
                rim.addSublayer(&dot);
                l.addSublayer(&rim);
            }
            b
        };
        style::set_recolor_by_tag(crate::settings::recolor_by_tag());
        style::set_tag_colors(crate::settings::tag_colors());
        style::set_tag_colors(crate::settings::tag_colors());
        // Flying and dragged cards ride a borderless child window over the whole
        // window, so they pass over the title row, the toolbar and the inspector.
        overlay_host(mtm, &window).contentView().expect("content").addSubview(&cards.overlay);
        // The cards fade out under the capsule: the fade and the capsule above
        // every card, flying and dragged ones too, explicitly (own layers, own
        // z), so nothing added in a hurry ends up over them.
        let bottom_fade = BottomFade::new(mtm);
        bottom_fade.setWantsLayer(true);
        // No gradient under the capsule.
        bottom_fade.setHidden(true);
        pinned.addSubview(&bottom_fade);
        pinned.addSubview(&capsule);
        pinned.addSubview(&title_row.view);
        for (v, z) in [
            (&*cards.overlay as &NSView, crate::board::OVERLAY_Z),
            (&bottom_fade, 20.0),
            (&capsule, 30.0),
            (&title_row.view, 25.0),
        ] {
            v.setWantsLayer(true);
            if let Some(layer) = v.layer() {
                layer.setZPosition(z);
            }
        }

        let palette = {
            let pick_ui = inspector_ui.clone();
            crate::palette::Palette::new(mtm, move |hue| {
                if let Some(ui) = pick_ui.borrow().as_ref().and_then(|w| w.upgrade()) {
                    ui.pick_color(hue);
                }
            })
        };
        let settings = {
            let ui_slot = inspector_ui.clone();
            let tags_slot = inspector_ui.clone();
            crate::settings::SettingsWindow::new(
                mtm,
                Rc::new(move || {
                    if let Some(ui) = ui_slot.borrow().as_ref().and_then(|w| w.upgrade()) {
                        ui.apply_settings();
                    }
                }),
                Rc::new(move || {
                    // Every tag on the board, once, in order of first appearance.
                    let mut out: Vec<String> = Vec::new();
                    if let Some(ui) = tags_slot.borrow().as_ref().and_then(|w| w.upgrade())
                        && let Some(snap) = ui.last.borrow().as_ref()
                    {
                        for col in &snap.columns {
                            for card in &col.cards {
                                for t in &card.tags {
                                    if !out.contains(t) {
                                        out.push(t.clone());
                                    }
                                }
                            }
                        }
                    }
                    out
                }),
                sink.clone(),
            )
        };
        let task_window = {
            let (look, trash, close, closed) = (
                inspector_ui.clone(),
                inspector_ui.clone(),
                inspector_ui.clone(),
                inspector_ui.clone(),
            );
            let call = |slot: Rc<RefCell<Option<std::rc::Weak<Ui>>>>, f: fn(&Ui)| -> Rc<dyn Fn()> {
                Rc::new(move || {
                    if let Some(ui) = slot.borrow().as_ref().and_then(|w| w.upgrade()) {
                        f(&ui);
                    }
                })
            };
            let closed_slot = closed;
            crate::taskwindow::TaskWindow::new(
                mtm,
                call(look, |ui| ui.modal.toggle_picker()),
                call(trash, |ui| ui.modal.delete_open()),
                call(close, |ui| ui.modal.close_open()),
                move || {
                    if let Some(ui) = closed_slot.borrow().as_ref().and_then(|w| w.upgrade()) {
                        ui.modal.close_open();
                    }
                },
            )
        };
        let ui = Rc::new(Ui {
            mtm,
            window,
            root,
            hscroll,
            under: under_view,
            under_matched: Cell::new(false),
            strip,
            pinned,
            _split_view: split_view,
            sink: sink.clone(),
            header,
            status,
            toolbar,
            timer_item,
            search,
            top_inset: Cell::new(52.0),
            board,
            dividers,
            dashes,
            columns,
            heads,
            capsule,
            title_row,
            bottom_fade,
            new_task,
            placeholder,
            cards,
            modal,
            inspector,
            grouping_items: grouping_item.1,
            palette_button,
            palette,
            settings,
            task_window,
            inspector_vc,
            pane_host,
            pane_full,
            in_window: Cell::new(false),
            force_window,
            extra: RefCell::default(),
            cascade: Cell::new(NSPoint::ZERO),
            new_color: Cell::new(crate::settings::default_color()),
            capsule_h: Cell::new(CAPSULE_H),
            strip_shown: Cell::new(0.0),
            strip_anim: RefCell::new(None),
            visible_cols: Cell::new(0),
            inspector_ids,
            base_toolbar_len: Cell::new(0),
            _inspector_ui: inspector_ui.clone(),
            pane_w: RefCell::new(None),
            pane_closing: Cell::new(false),
            strip_slide: Cell::new(None),
            waiting_let_go: Cell::new(false),
            minimal: Cell::new(false),
            saved_frame: Cell::new(NSRect::ZERO),
            last: RefCell::new(None),
            clipboard: RefCell::default(),
            _retained: RefCell::new(retained),
        });
        *tint_target.borrow_mut() = Some(Rc::downgrade(&ui));
        *inspector_ui.borrow_mut() = Some(Rc::downgrade(&ui));
        Ui::wire(&ui);

        // The red button hides the window (the app and its timer keep running; the
        // Dock icon brings it back), once the edits still in the fields are saved.
        let weak = Rc::downgrade(&ui);
        let delegate = WindowDelegate::new(mtm, move || {
            if let Some(ui) = weak.upgrade() {
                let target = ui.clone();
                ui.save_edits_then(move || target.window.orderOut(None));
            }
        });
        ui.window
            .setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        ui._retained
            .borrow_mut()
            .push(Retained::into_super(Retained::into_super(delegate)));

        ui.layout();
        // Size and place come back from the last run; the first run centres.
        let frame_name = ns_string!("yatt.main");
        if !ui.window.setFrameUsingName(frame_name) {
            ui.window.center();
        }
        ui.window.setFrameAutosaveName(frame_name);
        ui.window.makeKeyAndOrderFront(None);
        ui.window.makeFirstResponder(Some(&ui.root));
        // The compact search item's magnifier in the bar's ink.
        {
            let w = ui.window.clone();
            let block = block2::RcBlock::new(move |_t: std::ptr::NonNull<objc2_foundation::NSTimer>| {
                if let Some(frame) = w.contentView().and_then(|v| unsafe { v.superview() }) {
                    ink_search_buttons(&frame);
                }
            });
            let _ = unsafe { objc2_foundation::NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.5, true, &block) };
        }
        Self { ui }
    }

    pub fn render(&self, snap: &Snapshot) {
        self.ui.render(snap);
    }

    /// Saves what is still being typed (the open task's title and notes), then
    /// calls `done`, which sends its events behind those edits. For quitting.
    pub fn save_edits_then(&self, done: impl FnOnce() + 'static) {
        self.ui.save_edits_then(done);
    }

    /// Brings the window back after the red button hid it.
    pub fn show(&self) {
        self.ui.window.makeKeyAndOrderFront(None);
    }

    /// cmd-N: put the cursor into the new-task field.
    pub fn focus_new_task(&self) {
        if self.ui.minimal.get() {
            self.ui.toggle_minimal();
        }
        self.ui.window.makeFirstResponder(Some(&*self.ui.new_task.responder()));
    }

    /// cmd-F: the toolbar search expands and takes the cursor.
    pub fn focus_search(&self) {
        if self.ui.minimal.get() {
            self.ui.toggle_minimal();
        }
        self.ui.search.expand();
    }

    /// cmd-shift-M: the timer alone in a small floating window, or back to the board.
    pub fn toggle_minimal(&self) {
        self.ui.toggle_minimal();
    }

    pub fn is_minimal(&self) -> bool {
        self.ui.minimal.get()
    }

    /// cmd-Z while typing undoes the typing, not the board. Returns true when it did.
    pub fn text_undo(&self, redo: bool) -> bool {
        // The key window's editor: the board's, the inspector's or any task window's.
        let key = NSApplication::sharedApplication(self.ui.mtm)
            .keyWindow()
            .unwrap_or_else(|| self.ui.window.clone());
        if !editing_text(&key) {
            return false;
        }
        // The notes editor keeps its own history.
        if self.ui.modal.open_task().is_some() && editing_in_web_view(&self.ui.window) {
            self.ui.modal.editor_undo(redo);
            return true;
        }
        let action = if redo { sel!(redo:) } else { sel!(undo:) };
        unsafe {
            NSApplication::sharedApplication(self.ui.mtm).sendAction_to_from(action, None, None);
        }
        true
    }

    /// Development aid: synthetic pointer input for the demo script, in canvas
    /// coordinates (y down from the top of the cards area).
    pub fn demo_pointer(&self, input: DemoPointer) {
        self.ui.cards.demo_pointer(input);
    }

    /// Development aid: the centre of a card, in canvas coordinates.
    pub fn demo_center(&self, id: TaskId) -> Option<(f64, f64)> {
        self.ui.cards.demo_center(id)
    }

    /// Development aid: the horizontal centre of a column, in canvas coordinates.
    pub fn demo_column_x(&self, column: usize) -> f64 {
        self.ui.cards.demo_column_x(column)
    }

    /// Development aid: resizes the window's content, keeping its top-left corner.
    pub fn demo_resize(&self, w: f64, h: f64) {
        let f = self.ui.window.frame();
        let content = self.ui.window.contentRectForFrameRect(f);
        let frame = self.ui.window.frameRectForContentRect(NSRect::new(
            NSPoint::new(content.origin.x, content.origin.y + content.size.height - h),
            NSSize::new(w, h),
        ));
        self.ui.window.setFrame_display(frame, true);
    }

    /// Development aid: a real click at `at` (canvas coordinates), sent through the
    /// window like a mouse click, so it goes through hit-testing. `clicks` is the
    /// click count the event carries.
    pub fn demo_real_click(&self, at: (f64, f64), clicks: isize) {
        let canvas = &self.ui.cards.canvas;
        let p = canvas.convertPoint_toView(NSPoint::new(at.0, at.1), None);
        let window = &self.ui.window;
        let number = window.windowNumber();
        for kind in [NSEventType::LeftMouseDown, NSEventType::LeftMouseUp] {
            let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                kind,
                p,
                NSEventModifierFlags::empty(),
                objc2_quartz_core::CACurrentMediaTime(),
                number,
                None,
                0,
                clicks,
                1.0,
            );
            if let Some(event) = event {
                // Through the application, as the system delivers them.
                NSApplication::sharedApplication(self.ui.mtm).sendEvent(&event);
            }
        }
    }

    /// Development aid: scrolls a column's list to `y`.
    pub fn demo_scroll(&self, column: usize, y: f64) {
        self.ui.cards.demo_scroll(column, y);
    }

    /// Development aid: where a card's view is drawn, its centre in canvas
    /// coordinates.
    pub fn demo_view_center(&self, id: TaskId) -> Option<(f64, f64)> {
        self.ui.cards.demo_view_center(id)
    }

    /// Development aid: card parts that are not the card's own size.
    pub fn demo_misfit_parts(&self) -> Vec<String> {
        self.ui.cards.demo_misfit_parts()
    }

    /// Development aid: the lowest opacity among a column's drawn cards, and how
    /// many are drawn.
    pub fn demo_column_opacity(&self, column: usize) -> (f64, usize) {
        self.ui.cards.demo_column_opacity(column)
    }

    /// Development aid: the board moves only when stepped by hand from now on.
    pub fn demo_manual(&self) {
        self.ui.cards.demo_manual();
    }

    /// Development aid: one fixed board step of `dt` seconds, then the window
    /// lays out and draws, as a display cycle would.
    /// Development aid: see `Board::demo_settle_time`.
    pub fn demo_settle_time(&self) -> (f64, f64) {
        self.ui.cards.demo_settle_time()
    }

    pub fn demo_step(&self, dt: f64) {
        self.ui.cards.demo_step(dt);
        if let Some(content) = self.ui.window.contentView() {
            content.layoutSubtreeIfNeeded();
        }
        self.ui.window.displayIfNeeded();
        objc2_quartz_core::CATransaction::flush();
    }

    /// Development aid: a card's centre, angle and scale.
    pub fn demo_card_state(&self, id: TaskId) -> Option<(f64, f64, f64, f64)> {
        self.ui.cards.demo_card_state(id)
    }

    pub fn show_settings(&self) {
        self.ui.show_settings();
    }

    /// Development aid: sets the window's frame to `w` × `h` points.
    /// Development aid: drags the pane's edge to the window's right edge
    /// and back (synthetic mouse events), the button held throughout, saving
    /// the window and logging the toolbar at each step; lets go at the end.
    pub fn debug_drag(&self, path: &str, hold_shut: usize) {
        use objc2_app_kit::{NSApplication, NSEvent, NSEventModifierFlags, NSEventType};
        let split = &self.ui._split_view;
        let subs = split.subviews();
        let edge = subs.objectAtIndex(0).frame().size.width + split.dividerThickness() / 2.0;
        let p0 = split.convertPoint_toView(NSPoint::new(edge, 300.0), None);
        let wn = self.ui.window.windowNumber();
        let ww = self.ui.window.frame().size.width;
        let ev = move |t: NSEventType, x: f64| {
            NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                t, NSPoint::new(x, p0.y), NSEventModifierFlags::empty(), unsafe { objc2_quartz_core::CACurrentMediaTime() }, wn, None, 0, 1, 1.0,
            ).unwrap()
        };
        // Out to the edge in 20 steps, held shut a while, back in 20 steps.
        let mut xs: Vec<f64> = (1..=20).map(|k| p0.x + (ww - 2.0 - p0.x) * k as f64 / 20.0).collect();
        xs.extend(std::iter::repeat_n(ww - 2.0, hold_shut));
        xs.extend((1..=20).map(|k| (ww - 2.0) + (p0.x - (ww - 2.0)) * k as f64 / 20.0));
        let step = std::rc::Rc::new(Cell::new(0usize));
        let ui = self.ui.clone();
        let path = path.to_string();
        DEBUG_HELD.with(|h| h.set(true));
        let block = RcBlock::new(move |t: NonNull<objc2_foundation::NSTimer>| {
            let k = step.get();
            step.set(k + 1);
            let app = NSApplication::sharedApplication(ui.mtm);
            let mw = MainWindow { ui: ui.clone() };
            mw.capture_png(&format!("{path}.d{k:04}.png"));
            eprintln!("drag d{k:04} x={:.0}: {}", xs.get(k).copied().unwrap_or(-1.0), mw.debug_toolbar());
            std::mem::forget(mw);
            if k < xs.len() {
                app.postEvent_atStart(&ev(NSEventType::LeftMouseDragged, xs[k]), false);
            } else {
                DEBUG_HELD.with(|h| h.set(false));
                app.postEvent_atStart(&ev(NSEventType::LeftMouseUp, xs[xs.len() - 1]), false);
                unsafe { t.as_ref().invalidate() };
            }
        });
        let timer = unsafe { objc2_foundation::NSTimer::timerWithTimeInterval_repeats_block(0.03, true, &block) };
        unsafe { objc2_foundation::NSRunLoop::mainRunLoop().addTimer_forMode(&timer, objc2_foundation::NSRunLoopCommonModes) };
        let down = ev(NSEventType::LeftMouseDown, p0.x);
        eprintln!("drag down at {:?} edge {edge}", p0);
        self.ui.window.sendEvent(&down);
    }

    /// Development aid: the window's view tree (class, frame, material).
    pub fn debug_tree(&self) -> String {
        fn walk(v: &NSView, depth: usize, out: &mut String) {
            let cls = v.class().name().to_string_lossy().into_owned();
            let f = v.frame();
            let mut extra = String::new();
            if let Some(fx) = v.downcast_ref::<objc2_app_kit::NSVisualEffectView>() {
                extra = format!(" material={:?} blend={:?} hidden={}", fx.material(), fx.blendingMode(), fx.isHidden());
            }
            if v.isHidden() { extra.push_str(" HIDDEN"); }
            out.push_str(&format!("{}{} ({:.0},{:.0} {:.0}x{:.0}){}\n", "  ".repeat(depth), cls, f.origin.x, f.origin.y, f.size.width, f.size.height, extra));
            if depth < 7 {
                for c in v.subviews().iter() { walk(&c, depth + 1, out); }
            }
        }
        let mut out = String::new();
        if let Some(c) = self.ui.window.contentView() {
            let top = unsafe { c.superview() }.unwrap_or(c);
            walk(&top, 0, &mut out);
        }
        out
    }

    /// Development aid: closes the open task (as its close button does).
    pub fn debug_close_task(&self) {
        self.ui.modal.close_open();
    }

    /// Development aid: an event as the board sends it (through the
    /// window's own routing).
    pub fn debug_send(&self, e: UiEvent) {
        (self.ui.sink)(e);
    }

    /// Development aid: the note windows, main pane's and extra ones.
    pub fn debug_windows(&self) -> String {
        let mut out = format!("main in_window={} win={:?} panel={:?}", self.ui.in_window.get(), self.ui.task_window.frame().size, self.ui.modal.panel.frame().size);
        for (id, ex) in self.ui.extra.borrow().iter() {
            out.push_str(&format!(" | extra {id:?} win={:?} panel={:?}", ex.win.frame().size, ex.modal.panel.frame().size));
        }
        out
    }

    /// Development aid: logs the pane's toolbar platters (with YATT_TBDBG).
    pub fn debug_platters(&self) {
        let p = &self.ui.pane_host;
        reveal_pane_buttons(&self.ui.window, p.convertRect_toView(p.bounds(), None).origin.x);
    }

    /// Development aid: the pane's «open in a window» button.
    pub fn debug_look(&self) {
        let h = &self.ui.pane_host;
        eprintln!("look pane={:?}", self.ui.window.convertRectToScreen(h.convertRect_toView(h.bounds(), None)));
        if self.ui.modal.open_task().is_some() {
            self.ui.force_window.set(true);
            self.ui.present(true);
            eprintln!("look win={:?}", self.ui.task_window.frame());
        }
    }

    /// Development aid: where the pane is and whether it can be seen.
    pub fn debug_pane(&self) -> String {
        let p = &self.ui.modal.panel;
        let sup = unsafe { p.superview() };
        let in_host = sup.as_ref().is_some_and(|s| (Retained::as_ptr(s) as usize) == (&*self.ui.pane_host as *const _ as usize));
        let f = p.frame();
        format!(
            "host_frame={:?} tamic={} hostcons={} host_sup={:?} host_sup_w={:.0} in_host={in_host} sup={:?} alpha={:.2} hidden={} frame=({:.0},{:.0},{:.0},{:.0}) host_w={:.0} collapsed={} in_window={} force={} open={:?}",
            self.ui.pane_host.frame(), self.ui.pane_host.translatesAutoresizingMaskIntoConstraints(), self.ui.pane_host.constraints().len(),
            unsafe { self.ui.pane_host.superview() }.map(|s| s.class().name().to_str().unwrap_or("?").to_string()),
            unsafe { self.ui.pane_host.superview() }.map_or(-1.0, |s| s.frame().size.width),
            sup.map(|s| s.class().name().to_str().unwrap_or("?").to_string()),
            p.alphaValue(), p.isHidden(), f.origin.x, f.origin.y, f.size.width, f.size.height,
            self.ui.pane_host.frame().size.width, self.ui.inspector.isCollapsed(),
            self.ui.in_window.get(), self.ui.force_window.get(), self.ui.modal.open_task().is_some()
        )
    }

    /// Development aid: the toolbar's items (identifier, hidden) and the
    /// pane's width and collapsed state.
    pub fn debug_toolbar(&self) -> String {
        let items = self.ui.toolbar.items();
        let mut out = format!(
            "collapsed={} pane={:.1} base={} |",
            self.ui.inspector.isCollapsed(),
            self.ui.pane_host.frame().size.width,
            self.ui.base_toolbar_len.get()
        );
        for k in 0..items.len() {
            let it = items.objectAtIndex(k);
            let id = it.itemIdentifier();
            let f = it
                .view()
                .map(|v| format!("{:?}", v.frame()))
                .unwrap_or_else(|| "-".into());
            out.push_str(&format!(" {}{}@{}", id, if it.isHidden() { "(h)" } else { "" }, f));
        }
        out
    }

    pub fn demo_set_size(&self, w: f64, h: f64) {
        let mut f = self.ui.window.frame();
        f.size = NSSize::new(w, h);
        self.ui.window.setFrame_display(f, true);
    }

    pub fn capture_task_window_png(&self, path: &str) -> bool {
        self.ui.task_window.capture_png(path)
    }

    pub fn capture_settings_png(&self, path: &str) -> bool {
        self.ui.settings.capture_png(path)
    }


    pub fn demo_scroll_to(&self, ci: usize, y: f64) {
        self.ui.cards.demo_scroll_to(ci, y);
    }

    pub fn demo_scroll_at(&self, at: (f64, f64), down: f64) {
        self.ui.cards.demo_scroll_at(at, down);
    }

    /// Development aid: selects exactly these cards.
    pub fn demo_select(&self, ids: &[TaskId]) {
        self.ui.cards.demo_select(ids);
    }

    /// Development aid: one real mouse event of `kind` at `at` (canvas
    /// coordinates), sent through the window like the system's.
    pub fn demo_real_mouse(&self, kind: DemoMouse, at: (f64, f64)) {
        let canvas = &self.ui.cards.canvas;
        let p = canvas.convertPoint_toView(NSPoint::new(at.0, at.1), None);
        let window = &self.ui.window;
        let kind = match kind {
            DemoMouse::Down => NSEventType::LeftMouseDown,
            DemoMouse::Drag => NSEventType::LeftMouseDragged,
            DemoMouse::Up => NSEventType::LeftMouseUp,
        };
        let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind,
            p,
            NSEventModifierFlags::empty(),
            objc2_quartz_core::CACurrentMediaTime(),
            window.windowNumber(),
            None,
            0,
            1,
            1.0,
        );
        if let Some(event) = event {
            NSApplication::sharedApplication(self.ui.mtm).sendEvent(&event);
        }
    }


    /// Development aid: the task panel's frame, angle, openness and alphas (dim, panel,
    /// controls, card text).
    pub fn demo_modal_state(&self) -> (NSRect, f64, f64, [f64; 4]) {
        self.ui.modal.debug_state()
    }

    /// Development aid: types into the open task's title and notes, as a user
    /// still in the middle of both.
    /// Development aid: how many task windows besides the inspector are open, and
    /// each one's task and editor text.
    pub fn demo_extra_report(&self) -> Vec<(TaskId, String)> {
        self.ui
            .extra
            .borrow()
            .iter()
            .map(|(id, ex)| (*id, ex.modal.debug_notes()))
            .collect()
    }

    /// Development aid: types into the task window of `id` (title and notes).
    pub fn demo_extra_type(&self, id: TaskId, title: &str, notes: &str) {
        let ex = self.ui.extra.borrow().get(&id).cloned();
        if let Some(ex) = ex {
            ex.modal.debug_type(title, notes);
        }
    }

    /// Development aid: the task window of `id`'s pane and window state.
    pub fn demo_extra_state(&self, id: TaskId) -> String {
        let ex = self.ui.extra.borrow().get(&id).cloned();
        ex.map(|ex| ex.modal.debug_window_state())
            .unwrap_or_else(|| "no window".into())
    }

    /// Development aid: saves the task window of `id` as a PNG.
    pub fn demo_extra_png(&self, id: TaskId, path: &str) -> bool {
        let ex = self.ui.extra.borrow().get(&id).cloned();
        ex.is_some_and(|ex| ex.win.capture_png(path))
    }

    /// Development aid: undoes in the editor of the task window of `id`, as ⌘Z
    /// with that window key would.
    pub fn demo_extra_undo(&self, id: TaskId) -> bool {
        let ex = self.ui.extra.borrow().get(&id).cloned();
        let Some(ex) = ex else { return false };
        ex.win.focus();
        ex.modal.editor_undo_native()
    }

    pub fn demo_type(&self, title: &str, notes: &str) {
        self.ui.modal.debug_type(title, notes);
    }

    /// Development aid: the notes editor's place and its text's, on stderr.
    pub fn demo_editor_geometry(&self) {
        self.ui.modal.debug_editor_geometry();
    }

    /// Development aid: switches the window to the dark or light appearance, as
    /// the system would.
    pub fn demo_appearance(&self, dark: bool) {
        let name = if dark {
            unsafe { NSAppearanceNameDarkAqua }
        } else {
            unsafe { NSAppearanceNameAqua }
        };
        self.ui
            .window
            .setAppearance(objc2_app_kit::NSAppearance::appearanceNamed(name).as_deref());
    }

    /// Development aid: the clock digits' middle and the window's, in window
    /// points, and how wide a rounded clock digit and colon draw.
    pub fn demo_timer_center(&self) -> (f64, f64, f64, f64) {
        let b = &self.ui.header.digits_box;
        let r = b.convertRect_toView(b.bounds(), None);
        let digit = |c: &str| {
            let font = clock_font(DIGITS_BAR.0);
            let attrs = objc2_foundation::NSDictionary::from_retained_objects(
                &[unsafe { objc2_app_kit::NSFontAttributeName }],
                &[Retained::into_super(Retained::into_super(font))],
            );
            unsafe { NSString::from_str(c).sizeWithAttributes(Some(&attrs)) }.width
        };
        (
            r.origin.x + r.size.width / 2.0,
            self.ui.window.frame().size.width / 2.0,
            digit("0"),
            digit(":"),
        )
    }

    /// Development aid: whether the bottom fade is shown and stands above every
    /// other view on the board (subview order and layer z).
    pub fn demo_fade_on_top(&self) -> bool {
        let views = self.ui.pinned.subviews();
        let fade: &NSView = &self.ui.bottom_fade;
        let Some(i) = views.iter().position(|v| std::ptr::eq(&*v, fade)) else {
            return false;
        };
        let z = |v: &NSView| v.layer().map_or(0.0, |l| l.zPosition());
        let capsule: &NSView = &self.ui.capsule;
        !fade.isHidden()
            && fade.alphaValue() > 0.99
            && views.iter().enumerate().all(|(j, v)| {
                std::ptr::eq(&*v, capsule) || std::ptr::eq(&*v, fade) || (j < i && z(&v) < z(fade))
            })
    }

    /// Development aid: each column's chip frame and the column's middle, in the
    /// board's points.
    pub fn demo_chips(&self) -> Vec<(NSRect, f64)> {
        self.ui
            .columns
            .iter()
            .map(|c| (c.chip.frame(), c.middle.get()))
            .collect()
    }


    /// Development aid: types a task into the new-task field and submits it.
    pub fn demo_new_task(&self, title: &str, in_progress: bool) {
        self.ui.new_task.set_text(title);
        self.ui.submit_new_task(in_progress);
    }

    /// Development aid: types `text` into the capsule as the keyboard would (the
    /// text view's own insertion path, caret scrolling and all).
    pub fn demo_capsule_type(&self, text: &str) {
        self.ui.new_task.debug_type(text);
    }

    /// Development aid: a real ⇧↩ (posted to the event queue, so the run loop
    /// delivers it as it would a key) into the capsule, or plain typed `text` as
    /// key events when `text` is not empty.
    pub fn demo_capsule_key(&self, text: &str, shift_return: bool) {
        use objc2_app_kit::{NSApplication, NSEvent, NSEventModifierFlags, NSEventType};
        let Some(window) = self.ui.root.window() else { return };
        window.makeFirstResponder(Some(self.ui.new_task.responder()));
        let mtm = self.ui.mtm;
        let app = NSApplication::sharedApplication(mtm);
        let post = |chars: &str, code: u16, flags: NSEventModifierFlags| {
            let s = NSString::from_str(chars);
            for kind in [NSEventType::KeyDown, NSEventType::KeyUp] {
                if let Some(e) = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
                    kind, NSPoint::ZERO, flags, 0.0, window.windowNumber(), None, &s, &s, false, code,
                ) {
                    app.postEvent_atStart(&e, false);
                }
            }
        };
        if shift_return {
            post("\r", 36, NSEventModifierFlags::Shift);
        }
        if text == "\u{8}" {
            // Backspace.
            post("\u{7f}", 51, NSEventModifierFlags::empty());
            return;
        }
        for ch in text.chars() {
            post(&ch.to_string(), 0, NSEventModifierFlags::empty());
        }
    }

    /// Development aid: one sample of the capsule while it grows, from the
    /// presentation layers (what is on screen), in the window's coordinates:
    /// the capsule's edges, the first text line's, and their distances.
    pub fn demo_capsule_probe(&self) -> String {
        use objc2_quartz_core::CALayer;
        let pres = |l: &CALayer| unsafe { l.presentationLayer() }.unwrap_or_else(|| objc2::Message::retain(l));
        let Some(root) = self.ui.root.layer() else { return "no root layer".into() };
        let root = pres(&root);
        let Some(cl) = self.ui.capsule.layer() else { return "no capsule layer".into() };
        let cap = pres(&cl).convertRect_toLayer(self.ui.capsule.bounds(), Some(&root));
        let Some((line, tl)) = self.ui.new_task.debug_first_line() else { return "no text".into() };
        let ln = pres(&tl).convertRect_toLayer(line, Some(&root));
        format!(
            "cap y {:.2}..{:.2} line y {:.2}..{:.2} d_min {:.2} d_max {:.2}",
            cap.origin.y,
            cap.origin.y + cap.size.height,
            ln.origin.y,
            ln.origin.y + ln.size.height,
            ln.origin.y - cap.origin.y,
            (cap.origin.y + cap.size.height) - (ln.origin.y + ln.size.height),
        )
    }

    /// Development aid: prints the notes editor's rendered HTML to stderr.
    pub fn demo_capsule_text(&self, text: &str) {
        self.ui.new_task.set_text(text);
        self.ui.update_capsule_height();
        eprintln!("capsule: h {:.1}; {}", self.ui.capsule_h.get(), self.ui.new_task.debug_geometry());
    }

    /// Development aid: the time editor with a sample log, as a PNG.
    pub fn demo_time_editor_png(&self, path: &str) -> bool {
        self.ui.modal.debug_time_editor(path)
    }

    /// Development aid: what lies over and under the toolbar's bottom edge: the
    /// frame view's children in z-order, and every view of the content that
    /// crosses that edge.
    pub fn demo_dump_toolbar_edge(&self) {
        let Some(content) = self.ui.window.contentView() else { return };
        let Some(frame_view) = (unsafe { content.superview() }) else { return };
        let top = self.ui.top_inset.get();
        eprintln!("edge: top inset {top}, content frame {:?}, frame view {:?}", content.frame(), frame_view.frame());
        for (i, v) in frame_view.subviews().iter().enumerate() {
            eprintln!("edge: frame view child {i}: {} frame {:?} hidden {} alpha {}", v.class().name().to_str().unwrap_or("?"), v.frame(), v.isHidden(), v.alphaValue());
            if i > 0 || v.class().name().to_str().unwrap_or("").contains("Titlebar") {
                for (j, s) in v.subviews().iter().enumerate().take(12) {
                    eprintln!("edge:    child {j}: {} frame {:?} hidden {}", s.class().name().to_str().unwrap_or("?"), s.frame(), s.isHidden());
                }
            }
        }
        // The band of the edge, in window coordinates (y from the top).
        let h = frame_view.bounds().size.height;
        let edge_y = h - top;
        fn walk(v: &objc2_app_kit::NSView, root: &objc2_app_kit::NSView, edge_y: f64, depth: usize, out: &mut usize) {
            for s in v.subviews().iter() {
                if s.isHidden() { continue; }
                let r = root.convertRect_fromView(s.bounds(), Some(&s));
                let (lo, hi) = (r.origin.y, r.origin.y + r.size.height);
                if lo <= edge_y && hi >= edge_y && *out < 60 {
                    *out += 1;
                    eprintln!("edge: {}{} frame in window {:?} alpha {}", "  ".repeat(depth), s.class().name().to_str().unwrap_or("?"), r, s.alphaValue());
                }
                walk(&s, root, edge_y, depth + 1, out);
            }
        }
        let mut n = 0;
        walk(&frame_view, &frame_view, edge_y, 0, &mut n);
    }

    /// Development aid: every view in the toolbar band of the window, with its
    /// frame in window coordinates — to measure the header's spacing.
    pub fn demo_dump_toolbar_layout(&self) {
        let Some(content) = self.ui.window.contentView() else { return };
        let Some(frame_view) = (unsafe { content.superview() }) else { return };
        let top = self.ui.top_inset.get();
        eprintln!("tb: pane frame {:?}", self.ui.pane_host.frame());
        if let Some(w) = self.ui.window.contentView() {
            let r = self.ui.pane_host.convertRect_toView(
                self.ui.pane_host.bounds(),
                Some(&w),
            );
            eprintln!("tb: pane in window {:?}", r);
        }
        let h = frame_view.bounds().size.height;
        let band_top = h - top - 4.0;
        fn walk(v: &objc2_app_kit::NSView, root: &objc2_app_kit::NSView, band_top: f64, depth: usize) {
            for s in v.subviews().iter() {
                if s.isHidden() { continue; }
                let r = root.convertRect_fromView(s.bounds(), Some(&s));
                if r.origin.y >= band_top && r.size.height > 4.0 && r.size.width > 0.5 {
                    eprintln!(
                        "tb: {}{} frame {:?} alpha {:.2}",
                        "  ".repeat(depth.min(6)),
                        s.class().name().to_str().unwrap_or("?"),
                        r,
                        s.alphaValue()
                    );
                }
                walk(&s, root, band_top, depth + 1);
            }
        }
        walk(&frame_view, &frame_view, band_top, 0);
        // The title row under the toolbar: its controls' frames in window
        // coordinates, to measure the header's spacing.
        let row = self.ui.title_row.view.clone();
        let origin = row.convertPoint_toView(NSPoint::ZERO, None);
        eprintln!("tb: title row at {origin:?} size {:?}", row.frame().size);
        fn walk2(v: &objc2_app_kit::NSView, depth: usize) {
            for s in v.subviews().iter() {
                if s.isHidden() { continue; }
                eprintln!(
                    "tb:   {}{} frame {:?} alpha {:.2}",
                    "  ".repeat(depth.min(6)),
                    s.class().name().to_str().unwrap_or("?"),
                    s.frame(),
                    s.alphaValue()
                );
                walk2(&s, depth + 1);
            }
        }
        walk2(&row, 0);
    }

    /// Development aid: the colour popover with `selected` ticked, as a PNG.
    pub fn demo_palette_png(&self, selected: usize, path: &str) -> bool {
        self.ui.palette.debug_png(self.ui.mtm, selected, path)
    }

    pub fn demo_editor_self_test(&self) -> String {
        self.ui.modal.debug_self_test()
    }

    pub fn demo_click_box(&self, k: usize, shift: bool) {
        self.ui.modal.debug_click_box(k, shift);
    }

    pub fn debug_print_editor(&self) {
        self.ui.modal.debug_print_editor();
    }

    /// Development aid: renders the window's layers with Core Animation into a
    /// PNG. Unlike [`Self::capture_png`] it shows layers with pictures of their
    /// own (card glyphs, edges); backdrops still do not render.
    pub fn capture_layers_png(&self, path: &str) -> bool {
        use objc2::AnyThread;
        use objc2_core_graphics::{
            CGBitmapContextCreate, CGBitmapContextCreateImage, CGColorSpace, CGContext,
            CGImageAlphaInfo, CGImageByteOrderInfo,
        };
        let Some(content) = self.ui.window.contentView() else {
            return false;
        };
        let view = unsafe { content.superview() }.unwrap_or(content);
        let Some(layer) = view.layer() else {
            return false;
        };
        let scale = self.ui.window.backingScaleFactor();
        let size = view.bounds().size;
        let (w, h) = (
            (size.width * scale) as usize,
            (size.height * scale) as usize,
        );
        let Some(space) = CGColorSpace::new_device_rgb() else {
            return false;
        };
        let info = CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0;
        let Some(cx) = (unsafe {
            CGBitmapContextCreate(std::ptr::null_mut(), w, h, 8, 0, Some(&space), info)
        }) else {
            return false;
        };
        CGContext::set_fill_color_with_color(
            Some(&cx),
            Some(&objc2_core_graphics::CGColor::new_srgb(1.0, 1.0, 1.0, 1.0)),
        );
        CGContext::fill_rect(
            Some(&cx),
            objc2_core_foundation::CGRect::new(
                objc2_core_foundation::CGPoint::ZERO,
                objc2_core_foundation::CGSize::new(w as f64, h as f64),
            ),
        );
        CGContext::scale_ctm(Some(&cx), scale, scale);
        layer.renderInContext(&cx);
        let Some(image) = CGBitmapContextCreateImage(Some(&cx)) else {
            return false;
        };
        let rep = objc2_app_kit::NSBitmapImageRep::initWithCGImage(
            objc2_app_kit::NSBitmapImageRep::alloc(),
            &image,
        );
        let props = objc2_foundation::NSDictionary::new();
        let Some(data) = (unsafe {
            rep.representationUsingType_properties(
                objc2_app_kit::NSBitmapImageFileType::PNG,
                &props,
            )
        }) else {
            return false;
        };
        data.writeToFile_atomically(&NSString::from_str(path), true)
    }

    /// Draws the window's content into a PNG, without screen-recording permission.
    /// Web content (the notes editor) does not show up; native views do.
    pub fn capture_png(&self, path: &str) -> bool {
        let Some(content) = self.ui.window.contentView() else {
            return false;
        };
        // The frame view holds the toolbar too.
        let view = unsafe { content.superview() }.unwrap_or(content);
        let bounds = view.bounds();
        let Some(rep) = view.bitmapImageRepForCachingDisplayInRect(bounds) else {
            return false;
        };
        view.cacheDisplayInRect_toBitmapImageRep(bounds, &rep);
        let props = objc2_foundation::NSDictionary::new();
        let Some(data) = (unsafe {
            rep.representationUsingType_properties(
                objc2_app_kit::NSBitmapImageFileType::PNG,
                &props,
            )
        }) else {
            return false;
        };
        data.writeToFile_atomically(&NSString::from_str(path), true)
    }
}

/// The board strip's width on a spring between column counts.
struct StripAnim {
    x: f64,
    v: f64,
    target: f64,
    at: f64,
}

impl Ui {
    fn save_edits_then(&self, done: impl FnOnce() + 'static) {
        // Ending the title's editing sends its rename.
        self.window.makeFirstResponder(None);
        self.modal.flush_then(done);
    }

    /// Hooks AppKit callbacks (resize, keys, drops) up to this object.
    fn wire(this: &Rc<Self>) {
        let weak = Rc::downgrade(this);
        *this.root.ivars().on_layout.borrow_mut() = Some(Box::new({
            let weak = weak.clone();
            move || {
                if let Some(ui) = weak.upgrade() {
                    ui.layout();
                }
            }
        }));
        // The board is what the inspector leaves: follow the split view's and the
        // inspector's frames (the pane animates open and shut).
        *this.modal.panel.ivars().on_layout.borrow_mut() = Some(Box::new({
            let weak = weak.clone();
            move || {
                if let Some(ui) = weak.upgrade() {
                    ui.modal.layout(ui.panel_top());
                }
            }
        }));
        *this._split_view.ivars().on_layout.borrow_mut() = Some(Box::new({
            let weak = weak.clone();
            move || {
                if let Some(ui) = weak.upgrade() {
                    ui.fit_root();
                }
            }
        }));
        // Dragging the pane's edge (even shut, by the system's own collapse)
        // moves the board, its capsule and the toolbar together: one layout
        // per change of the split, and a pane dragged shut is a closed task.
        {
            let weak = weak.clone();
            let block = RcBlock::new(move |_n: NonNull<objc2_foundation::NSNotification>| {
                let Some(ui) = weak.upgrade() else { return };
                ui.fit_root();
                // Dragged shut: nothing closes while the edge is still held
                // (it may come back); once let go shut, the task closes.
                if ui.inspector.isCollapsed() && !ui.pane_closing.get() && ui.modal.open_task().is_some() {
                    ui.close_when_let_go();
                }
            });
            let token = unsafe {
                objc2_foundation::NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                    Some(objc2_app_kit::NSSplitViewDidResizeSubviewsNotification),
                    Some(&this._split_view),
                    None,
                    &block,
                )
            };
            std::mem::forget(token);
        }
        this.base_toolbar_len.set(this.toolbar.items().len());
        this.fit_root();
        this.set_new_color(this.new_color.get());
        {
            let weak = weak.clone();
            this.modal.on_subtasks_resize(move || {
                if let Some(ui) = weak.upgrade() {
                    ui.modal.layout(ui.panel_top());
                }
            });
        }
        this.cards.set_grouping(load_grouping());
        {
            let weak = weak.clone();
            let target = ActionTarget::new(this.mtm, move || {
                if let Some(ui) = weak.upgrade() {
                    ui.refresh_palette();
                    ui.palette.toggle(&ui.palette_button);
                }
            });
            unsafe {
                this.palette_button.setTarget(Some(&target));
                this.palette_button.setAction(Some(ActionTarget::sel()));
            }
            this._retained
                .borrow_mut()
                .push(Retained::into_super(Retained::into_super(target)));
        }
        *this.root.ivars().on_key.borrow_mut() = Some(Box::new({
            let weak = weak.clone();
            move |event: &NSEvent| weak.upgrade().is_some_and(|ui| ui.key_down(event))
        }));
        *this.root.ivars().on_appearance.borrow_mut() = Some(Box::new({
            let weak = weak.clone();
            move || {
                if let Some(ui) = weak.upgrade() {
                    ui.restyle();
                }
            }
        }));
        // The window losing or gaining key status: the cards' ink follows (grey when
        // inactive, for every colour).
        for (name, inactive) in [
            (unsafe { objc2_app_kit::NSWindowDidBecomeKeyNotification }, false),
            (unsafe { objc2_app_kit::NSWindowDidResignKeyNotification }, true),
        ] {
            let weak = weak.clone();
            let block = RcBlock::new(move |_n: NonNull<objc2_foundation::NSNotification>| {
                if let Some(ui) = weak.upgrade() {
                    style::set_inactive(inactive);
                    ui.cards.restyle();
                }
            });
            let token = unsafe {
                objc2_foundation::NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                    Some(name),
                    Some(&this.window),
                    None,
                    &block,
                )
            };
            this._retained.borrow_mut().push(unsafe { Retained::cast_unchecked::<AnyObject>(token) });
        }
        // `YATT_APPEARANCE=dark|light`: one appearance whatever the system's
        // (for the demo's captures of both).
        if let Ok(name) = std::env::var("YATT_APPEARANCE") {
            let name = if name == "dark" {
                unsafe { NSAppearanceNameDarkAqua }
            } else {
                unsafe { NSAppearanceNameAqua }
            };
            objc2_app_kit::NSApplication::sharedApplication(this.mtm)
                .setAppearance(objc2_app_kit::NSAppearance::appearanceNamed(name).as_deref());
        }
        this.restyle();
        *this.root.ivars().on_edit.borrow_mut() = Some(Box::new({
            let weak = weak.clone();
            move |cmd| {
                if let Some(ui) = weak.upgrade() {
                    ui.edit(cmd);
                }
            }
        }));
        *this.root.ivars().on_cancel.borrow_mut() = Some(Box::new({
            let weak = weak.clone();
            move || {
                let Some(ui) = weak.upgrade() else { return };
                if let Some(id) = ui.modal.open_task() {
                    (ui.sink)(UiEvent::ToggleExpand(id));
                } else {
                    ui.cards.clear_selection();
                }
            }
        }));
        let target = ActionTarget::new(this.mtm, {
            let weak = weak.clone();
            move || {
                if let Some(ui) = weak.upgrade() {
                    ui.toggle_minimal();
                }
            }
        });
        unsafe {
            this.header.mini.setTarget(Some(&target));
            this.header.mini.setAction(Some(ActionTarget::sel()));
            this.header.bar.mini.setTarget(Some(&target));
            this.header.bar.mini.setAction(Some(ActionTarget::sel()));
        }
        this._retained
            .borrow_mut()
            .push(Retained::into_super(Retained::into_super(target)));

        // Return files the task into the backlog, ⌘Return straight into "В работе",
        // ⇧Return and ⌥Return break the line.
        {
            let submit_weak = weak.clone();
            this.new_task.set_submit(move |cmd| {
                if let Some(ui) = submit_weak.upgrade() {
                    ui.submit_new_task(cmd);
                }
            });
            let weak = weak.clone();
            this.new_task.set_on_change(move || {
                if let Some(ui) = weak.upgrade() {
                    ui.update_capsule_height();
                }
            });
        }
    }

    fn submit_new_task(&self, in_progress: bool) {
        let text = self.new_task.string();
        // The first line names the task; what follows is its notes.
        let (first, rest) = text.split_once('\n').unwrap_or((&text, ""));
        let title = first.trim();
        if text.trim().is_empty() {
            return;
        }
        // A first line that is itself a construct (a checkbox, a list item, a heading,
        // a quote, a picture) is no name: the task is «Новая задача», all of it notes.
        let is_construct = ["- ", "* ", "+ ", "[] ", "# ", "## ", "### ", "> ", "![", "```"]
            .iter()
            .any(|p| title.starts_with(p))
            || title
                .split_once(". ")
                .is_some_and(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
        let (title, rest) = if is_construct {
            ("Новая задача", text.as_str())
        } else {
            (title, rest)
        };
        if title.is_empty() {
            return;
        }
        let status = if in_progress {
            Status::InProgress
        } else {
            Status::Backlog
        };
        // The capsule itself, typed text and all, becomes the card and flies to its
        // column; the field is left empty behind it.
        let at = self
            .cards
            .canvas
            .convertRect_fromView(self.capsule.frame(), Some(&self.pinned));
        self.cards.spawn_from(at, status);
        (self.sink)(UiEvent::NewTaskNotes {
            title: title.to_string(),
            notes: rest.to_string(),
            status,
            color: Some(self.new_color.get() as u8),
        });
        self.new_task.set_text("");
        self.update_capsule_height();
    }

    /// Groups the board's cards by tag or colour, or not.
    fn set_grouping(self: &Rc<Self>, g: crate::board::Grouping) {
        use crate::board::Grouping;
        self.cards.set_grouping(g);
        save_grouping(g);
        for (item, mode) in self
            .grouping_items
            .iter()
            .zip([Grouping::None, Grouping::Tag, Grouping::Color])
        {
            item.setState(if mode == g {
                objc2_app_kit::NSControlStateValueOn
            } else {
                objc2_app_kit::NSControlStateValueOff
            });
        }
        if let Some(snap) = self.last.borrow().clone() {
            self.cards.render(&snap.columns);
        }
    }

    /// Puts the capsule, its field and its colour button at the current height: the
    /// bottom edge stays, so a taller capsule grows upwards. Animated, the frames
    /// of all three go together.
    fn place_capsule(&self, animated: bool) {
        let view_w = self.hscroll.bounds().size.width;
        let board_h = self.board.frame().size.height;
        let cw = (view_w - 120.0).min(CAPSULE_MAX_W - 50.0);
        let ch = self.capsule_h.get();
        let capsule = NSRect::new(
            NSPoint::new(
                // Centred in what shows of the board, pane open or shut.
                ((view_w - cw) / 2.0).round(),
                board_h - (self.top_inset.get() - CAPSULE_H) / 2.0 - ch,
            ),
            NSSize::new(cw, ch),
        );
        // The swatch is set concentric with the capsule's end: 6 pt from the right,
        // the bottom and (one line) the top. The editor takes the rest; its own
        // margins keep the text off the edges.
        let field = NSRect::new(
            NSPoint::ZERO,
            NSSize::new(cw - (SWATCH_INSET + SWATCH_D + 4.0), ch),
        );
        // A label draws its text 2 pt in from its frame; the editor's text starts
        // flush at the inset, so the placeholder sits 2 pt further left.
        self.placeholder.setFrame(NSRect::new(
            NSPoint::new(CAPSULE_INSET - 2.0, (CAPSULE_H - 17.0) / 2.0),
            NSSize::new(cw - CAPSULE_INSET - SWATCH_INSET - SWATCH_D - 8.0, 17.0),
        ));
        // The button is a little larger than the swatch it holds (its hover disc).
        let pad = (28.0 - SWATCH_D) / 2.0;
        let button = NSRect::new(
            NSPoint::new(cw - SWATCH_INSET - SWATCH_D - pad, ch - SWATCH_INSET - SWATCH_D - pad),
            NSSize::new(28.0, 28.0),
        );
        if animated {
            // The editor takes its final size at once, so the text stands still in
            // the window while the capsule grows round it (the capsule's content is
            // clipped to it, so a line not yet inside shows only as it comes in);
            // the capsule and the colour button follow in the animation.
            self.new_task.view.setFrame(field);
            let (c, b) = (self.capsule.clone(), self.palette_button.clone());
            animate(true, motion::APPEAR_SECS, move || {
                c.animator().setFrame(capsule);
                b.animator().setFrame(button);
            });
        } else {
            self.capsule.setFrame(capsule);
            self.new_task.view.setFrame(field);
            self.palette_button.setFrame(button);
        }
    }

    /// The height the capsule needs for what is typed: a line, up to five.
    fn update_capsule_height(&self) {
        let empty = self.new_task.string().is_empty();
        self.placeholder.setHidden(!empty);
        let max = (self.board.frame().size.height * 0.6).max(CAPSULE_H);
        let content = self.new_task.content_height();
        let want = if empty {
            CAPSULE_H
        } else {
            // As tall as the text, whatever it is; only a sane share of the window
            // is the limit (then it scrolls inside).
            content.clamp(CAPSULE_H, max)
        };
        // While the text fits the editor never scrolls: the caret scroll the text
        // view does on a new line came a frame before the capsule had grown.
        self.new_task.set_pinned(empty || content <= max + 0.5);
        if (want - self.capsule_h.get()).abs() > 0.5 {
            self.capsule_h.set(want);
            self.place_capsule(true);
        }
        // What fits shows from its top; the editor scrolls only when it must. Again a
        // moment later: the text view scrolls its caret into view after the edit that
        // brought us here, and again while the capsule is still growing.
        self.new_task.keep_in_view(want);
    }

    /// The capsule's colour for the next new card.
    fn set_new_color(&self, hue: usize) {
        self.new_color.set(hue);
        self.refresh_palette();
    }

    /// The palette button shows the colour new cards get, or, with cards selected,
    /// their colours as sectors of one circle.
    fn refresh_palette(&self) {
        let selection = self.cards.selection();
        let mut hues: Vec<usize> = Vec::new();
        for id in &selection {
            let h = style::hue_of(*id);
            if !hues.contains(&h) {
                hues.push(h);
            }
        }
        if hues.is_empty() {
            hues.push(self.new_color.get());
        }
        // The dot is the button's own layers (see its making).
        self.palette_button.setImage(None);
        // One colour: ticked; several (mixed): none.
        self.palette
            .show_state(if hues.len() == 1 { hues[0] } else { usize::MAX });
    }

    /// A colour chosen in the popover: for the selected cards, all in one step of
    /// undo, or, with none selected, for the next new card.
    fn pick_color(&self, hue: usize) {
        let selection = self.cards.selection();
        if selection.is_empty() {
            self.set_new_color(hue);
            return;
        }
        let looks: Vec<UiEvent> = selection
            .into_iter()
            .map(|id| UiEvent::SetLook {
                id,
                color: Some(hue as u8),
                icon: style::icon_of(id).map(str::to_string),
            })
            .collect();
        (self.sink)(UiEvent::Group(looks));
    }

    /// The settings changed: the colour new cards get and the first-tag colouring.
    /// Where the pane's header starts: below the toolbar of whichever window shows it.
    fn panel_top(&self) -> f64 {
        if self.in_window.get() {
            self.task_window.top_inset()
        } else {
            self.top_inset.get()
        }
    }

    /// Shows or hides the open task, in the inspector or in a window of its own.
    fn present(self: &Rc<Self>, show: bool) {
        let want_window = crate::settings::open_in_window() || self.force_window.get();
        if show {
            if want_window {
                // The window stands where the sidebar is (or would be): the
                // window's right edge, the sidebar's full width, its height.
                {
                    let main = self.window.frame();
                    let w = INSPECTOR_W;
                    let r = NSRect::new(NSPoint::new(main.origin.x + main.size.width - w, main.origin.y), NSSize::new(w, main.size.height));
                    self.task_window.place(r);
                }
                if !self.inspector.isCollapsed() {
                    self.set_inspector(false);
                }
                self.in_window.set(true);
                self.task_window.attach(&self.modal.panel);
                // The window's own `.inspector` glass is the pane's material.
                self.modal.set_material(false);
                self.modal.layout(self.panel_top());
                // The pane was fading out for the inspector: it shows whole here.
                let panel = self.modal.panel.clone();
                animate(true, motion::FADE_SECS, move || panel.animator().setAlphaValue(1.0));
            } else {
                if self.in_window.replace(false) {
                    self.leave_window();
                }
                self.set_inspector(true);
            }
        } else {
            self.force_window.set(false);
            if self.in_window.replace(false) {
                self.leave_window();
            } else {
                self.set_inspector(false);
            }
        }
    }

    /// Takes the pane back from the task window to the inspector's view controller.
    fn leave_window(&self) {
        self.task_window.detach(&self.modal.panel);
        self.modal.set_material(false);
        self.pane_host.addSubview(&self.modal.panel);
        lay_out_pane(&self.pane_host, &self.modal.panel, self.pane_full.get());
    }

    fn apply_settings(self: &Rc<Self>) {
        self.set_new_color(crate::settings::default_color());
        // The board's grouping follows the settings (and the toolbar, the
        // other way, writes the same preferences the window reads when it opens).
        let g = match crate::settings::grouping() {
            1 => crate::board::Grouping::Tag,
            2 => crate::board::Grouping::Color,
            _ => crate::board::Grouping::None,
        };
        if self.cards.grouping() != g {
            self.set_grouping(g);
        }
        // Where an open task shows follows the setting at once.
        if self.modal.open_task().is_some() && self.in_window.get() != (crate::settings::open_in_window() || self.force_window.get()) {
            if self.in_window.get() {
                self.in_window.set(false);
                self.leave_window();
                self.set_inspector(true);
            } else {
                self.present(true);
            }
        }
        style::set_recolor_by_tag(crate::settings::recolor_by_tag());
        style::set_tag_colors(crate::settings::tag_colors());
        self.modal.refresh_tag_colors();
        for ex in self.extra.borrow().values() {
            ex.modal.refresh_tag_colors();
        }
        self.cards.restyle();
        if let Some(snap) = self.last.borrow().clone() {
            self.sync_modal(&snap);
        }
    }

    pub fn show_settings(&self) {
        self.settings.show();
    }


    fn key_down(&self, event: &NSEvent) -> bool {
        let mods = event.modifierFlags()
            & (NSEventModifierFlags::Command
                | NSEventModifierFlags::Control
                | NSEventModifierFlags::Option);
        if !mods.is_empty() {
            return false;
        }
        match event.keyCode() {
            // Space
            49 => {
                (self.sink)(UiEvent::StartPause);
                true
            }
            // Backspace and forward delete remove the selected cards.
            51 | 117 if !self.cards.selection().is_empty() => {
                self.edit(EditCmd::Delete);
                true
            }
            _ => false,
        }
    }

    /// Copy, cut, paste, select all and delete on the board's selection. Copied
    /// cards also go on the pasteboard as text, one title a line; pasting text
    /// copied elsewhere makes a card of each line.
    fn edit(&self, cmd: EditCmd) {
        let selection = self.cards.selection();
        let status = Status::ALL[self.cards.focused_column().unwrap_or(0)];
        let pasteboard = NSPasteboard::generalPasteboard();
        match cmd {
            EditCmd::Copy | EditCmd::Cut => {
                if selection.is_empty() {
                    return;
                }
                let items: Vec<(String, String)> = {
                    let last = self.last.borrow();
                    let cards: Vec<&crate::model::CardSnap> = last
                        .iter()
                        .flat_map(|s| s.columns.iter())
                        .flat_map(|c| c.cards.iter())
                        .collect();
                    selection
                        .iter()
                        .filter_map(|id| cards.iter().find(|c| c.id == *id))
                        .map(|c| (c.title.clone(), c.notes.clone()))
                        .collect()
                };
                let text = items
                    .iter()
                    .map(|(t, _)| t.as_str())
                    .collect::<Vec<_>>()
                    .join("\n");
                pasteboard.clearContents();
                unsafe {
                    pasteboard.setString_forType(&NSString::from_str(&text), NSPasteboardTypeString)
                };
                *self.clipboard.borrow_mut() = (items, text);
                if cmd == EditCmd::Cut {
                    let deletes = selection.into_iter().map(UiEvent::Delete).collect();
                    (self.sink)(UiEvent::Group(deletes));
                }
            }
            EditCmd::Paste => {
                let text = unsafe { pasteboard.stringForType(NSPasteboardTypeString) }
                    .map(|s| s.to_string())
                    .unwrap_or_default();
                let clipboard = self.clipboard.borrow();
                let items = if !clipboard.0.is_empty() && clipboard.1 == text {
                    clipboard.0.clone()
                } else {
                    text.lines()
                        .map(str::trim)
                        .filter(|l| !l.is_empty())
                        .map(|l| (l.to_string(), String::new()))
                        .collect()
                };
                if !items.is_empty() {
                    (self.sink)(UiEvent::Paste { items, status });
                }
            }
            EditCmd::SelectAll => self.cards.select_all(self.cards.focused_column()),
            EditCmd::Delete => {
                let deletes = selection.into_iter().map(UiEvent::Delete).collect();
                (self.sink)(UiEvent::Group(deletes));
                self.cards.clear_selection();
            }
        }
    }

    // ---- layout ----

    fn layout(&self) {
        let bounds = self.root.bounds();
        let size = bounds.size;
        self.modal.layout(self.panel_top());
        if self.minimal.get() {
            self.header.view.setFrame(NSRect::new(NSPoint::ZERO, size));
            self.header.layout(size.width, size.height);
            return;
        }
        let row = self.header.view.frame().size;
        self.header.layout(row.width, row.height);

        // The board starts where the toolbar ends (the content runs under it).
        // `contentLayoutRect` lags behind while the window resizes; between
        // toolbar changes the inset stays the same, so an odd reading is ignored.
        let inset = size.height - self.window.contentLayoutRect().size.height;
        if inset > 20.0 && inset < TOOLBAR_H + 40.0 {
            self.top_inset.set(inset);
        }
        // The board runs under the toolbar, which blurs it as the system's own
        // bar does; what must stay clear of it starts `top` down. No rule
        // between them.
        let bar = self.top_inset.get();
        let top = bar + TITLE_ROW_H;
        self.title_row.view.setFrame(NSRect::new(
            NSPoint::new(0.0, bar),
            NSSize::new(self.hscroll.bounds().size.width, TITLE_ROW_H),
        ));
        let board_h = size.height.max(100.0);
        self.board
            .setFrame(NSRect::new(NSPoint::ZERO, NSSize::new(size.width, board_h)));
        let canvas_h = board_h;
        self.cards.canvas.setFrame(NSRect::new(
            NSPoint::ZERO,
            NSSize::new(size.width, canvas_h),
        ));
        let full = NSRect::new(NSPoint::ZERO, NSSize::new(size.width, board_h));

        // The overlay lies exactly over the board, in the host window's coordinates.
        let host = overlay_host(self.mtm, &self.window);
        let frame = self.window.frame();
        if host.frame() != frame {
            host.setFrame_display(frame, false);
        }
        self.cards.overlay.setFrame(self.board.convertRect_toView(full, None));
        self.heads.setFrame(full);
        // The capsule and the fade are as wide as what shows of the board.
        let view_w = self.hscroll.bounds().size.width;
        self.bottom_fade.setFrame(NSRect::new(
            NSPoint::new(0.0, board_h - BOTTOM_FADE_H),
            NSSize::new(view_w, BOTTOM_FADE_H),
        ));
        self.place_capsule(false);
        self.set_new_color(self.new_color.get());
        // Columns keep their drawn 264 pt width; when they are narrower than the
        // board the spare width splits into equal margins on both sides.
        let col_w = (size.width / COLS as f64).floor().clamp(COLUMN_MIN_W, COLUMN_MAX_W);
        let margin = ((size.width - col_w * COLS as f64) / 2.0).max(0.0);
        let mut geom = [ColumnGeom::default(); COLS];
        for (i, c) in self.columns.iter().enumerate() {
            let x = margin + i as f64 * col_w;
            let w = col_w;
            c.view
                .setFrame(NSRect::new(NSPoint::new(x, 0.0), NSSize::new(w, board_h)));
            // The drag tint starts at the column's header: above it is the
            // toolbar's area, where nothing of the column shows.
            c.tint.setFrame(NSRect::new(
                NSPoint::new(0.0, top),
                NSSize::new(w, (board_h - top).max(0.0)),
            ));
            c.middle.set(x + w / 2.0);
            c.layout_chip(x + w / 2.0, top + CHIP_TOP);
            if i < COLS - 1 {
                // As drawn: each column is boxed by a 0.67 pt hairline of 5%
                // white inside its edge, so two of them meet at a boundary.
                // A 0.67 pt line of 5% white at the left column's edge: dashed
                // beside the headers, solid from just above the lists down.
                self.dividers[i].setFrame(NSRect::new(
                    NSPoint::new(x + w - HAIR, top + HEAD_SOLID),
                    NSSize::new(HAIR, board_h - top - HEAD_SOLID),
                ));
                for (k, (y, h)) in HEAD_DASHES.iter().enumerate() {
                    self.dashes[i * HEAD_DASHES.len() + k].setFrame(NSRect::new(
                        NSPoint::new(x + w - HAIR, top + y),
                        NSSize::new(HAIR, *h),
                    ));
                }
            }
            geom[i] = ColumnGeom { x, w };
        }
        self.cards.set_geometry(geom, canvas_h, 0.0, top);
    }

    fn set_highlight(&self, index: usize, on: bool) {
        let c = &self.columns[index];
        if c.highlighted.replace(on) == on {
            return;
        }
        self.cards.set_head_tint(index, on);
        let tint = c.tint.clone();
        let alpha = if on { 1.0 } else { 0.0 };
        animate(true, motion::COLUMN_TINT_SECS, move || {
            tint.animator().setAlphaValue(alpha)
        });
    }

    // ---- minimal mode ----

    fn toggle_minimal(&self) {
        let to_minimal = !self.minimal.get();
        if to_minimal && !crate::model::MINIMAL_MODE {
            return;
        }
        if to_minimal {
            if let Some(id) = self.modal.open_task() {
                (self.sink)(UiEvent::ToggleExpand(id));
            }
            let frame = self.window.frame();
            self.saved_frame.set(frame);
            self.minimal.set(true);
            self.header.minimal.set(true);
            self.board.setHidden(true);
            // The timer row leaves the toolbar for the window itself.
            self.toolbar.setVisible(false);
            self.timer_item.setView(None);
            self.header.view.removeFromSuperview();
            self.root.addSubview_positioned_relativeTo(
                &self.header.view,
                NSWindowOrderingMode::Below,
                None,
            );
            self.header.reset_clock();
            self.window
                .setMinSize(NSSize::new(MINI_SIZE.0, MINI_SIZE.1));
            // Keep the top-left corner where it is.
            let target = NSRect::new(
                NSPoint::new(
                    frame.origin.x,
                    frame.origin.y + frame.size.height - MINI_SIZE.1,
                ),
                NSSize::new(MINI_SIZE.0, MINI_SIZE.1),
            );
            self.window
                .setFrame_display_animate(target, true, !motion::reduce_motion());
            self.window.setLevel(NSFloatingWindowLevel);
        } else {
            self.minimal.set(false);
            self.header.minimal.set(false);
            self.header.view.removeFromSuperview();
            self.timer_item.setView(Some(&self.header.view));
            self.toolbar.setVisible(true);
            self.header.reset_clock();
            self.window.setLevel(NSNormalWindowLevel);
            self.window.setFrame_display_animate(
                self.saved_frame.get(),
                true,
                !motion::reduce_motion(),
            );
            self.window.setMinSize(NSSize::new(760.0, 480.0));
            self.board.setAlphaValue(0.0);
            self.board.setHidden(false);
            let board = self.board.clone();
            animate(true, motion::APPEAR_SECS, move || {
                board.animator().setAlphaValue(1.0)
            });
        }
        self.header.update_mini_icon();
        self.layout();
        if let Some(snap) = self.last.borrow().as_ref() {
            self.header.update(&snap.timer);
        }
    }

    // ---- render ----

    fn render(self: &Rc<Self>, snap: &Snapshot) {
        if self.last.borrow().as_ref() == Some(snap) {
            return;
        }
        self.header.update(&snap.timer);
        self.title_row.update(&snap.timer);
        yatt_platform::MenuBar::show(
            &self.status,
            &yatt_platform::menu_bar_look(snap.timer.menu_bar),
        );
        // The tasks being counted, or else those «В работе».
        let working = &snap.columns[1].cards;
        let counted: Vec<_> = working.iter().filter(|c| c.tracking).collect();
        let shown = if counted.is_empty() {
            working.iter().collect()
        } else {
            counted
        };
        let tasks: Vec<crate::menubar::MenuTask> = shown
            .into_iter()
            .map(|c| crate::menubar::MenuTask {
                id: c.id,
                title: c.title.clone(),
                hue: style::hue_of(c.id),
                time: crate::model::format_duration(c.total_ms),
            })
            .collect();
        self.status
            .show_tasks(&crate::model::format_clock(snap.timer.clock_ms), &tasks);
        for (c, col) in self.columns.iter().zip(&snap.columns) {
            c.title.setStringValue(&NSString::from_str(&col.title));
            let count = col.cards.len().to_string();
            if c.count.stringValue().to_string() != count {
                motion::soften(&c.chip);
                c.count.setStringValue(&NSString::from_str(&count));
            }
            c.layout_chip(c.middle.get(), self.top_inset.get() + CHIP_TOP);
        }
        // A tick that only moved the clocks (the board draws no times) leaves the
        // board alone: re-laying it out each second made the toolbar's line flicker.
        let board_same = self.last.borrow().as_ref().is_some_and(|last| {
            last.expanded == snap.expanded
                && last.columns.iter().zip(&snap.columns).all(|(a, b)| {
                    a.status == b.status
                        && a.title == b.title
                        && a.cards.len() == b.cards.len()
                        && a.cards.iter().zip(&b.cards).all(|(x, y)| {
                            let mut x = x.clone();
                            x.total_ms = y.total_ms;
                            x.today_ms = y.today_ms;
                            x.entries = y.entries.clone();
                            x.log = y.log.clone();
                            x == *y
                        })
                })
        });
        if board_same {
            self.cards.refresh_timers(&snap.columns);
        } else {
            self.cards.render(&snap.columns);
        }
        self.sync_modal(snap);
        self.sync_extra(snap);
        self.settings.show_timer(&snap.timer);
        *self.last.borrow_mut() = Some(snap.clone());
    }

    /// Follows the system's light or dark appearance: the cards' colours, their
    /// edges and the open panel.
    fn restyle(self: &Rc<Self>) {
        let appearance = self.root.effectiveAppearance();
        let names = NSArray::from_slice(&[unsafe { NSAppearanceNameAqua }, unsafe {
            NSAppearanceNameDarkAqua
        }]);
        let dark = appearance
            .bestMatchFromAppearancesWithNames(&names)
            .is_some_and(|n| &*n == unsafe { NSAppearanceNameDarkAqua });
        if dark == style::dark() {
            return;
        }
        style::set_dark(dark);
        // Layer colours in system colours, resolved again for the new theme.
        style::retheme();
        self.cards.restyle();
        self.modal.restyle();
        if let Some(snap) = self.last.borrow().clone() {
            self.sync_modal(&snap);
        }
    }

    /// A task already in a window of its own: that window comes forward.
    fn focus_extra(&self, id: TaskId) -> bool {
        let win = self.extra.borrow().get(&id).map(|e| e.win.clone());
        if let Some(win) = win {
            win.focus();
            true
        } else {
            false
        }
    }

    /// Makes the window and pane for a task of its own.
    fn open_extra(self: &Rc<Self>, id: TaskId) -> Rc<ExtraWin> {
        let mtm = self.mtm;
        // The pane's own close (esc) closes its window, not the inspector.
        let sink: Sink = {
            let real = self.sink.clone();
            Rc::new(move |e| match e {
                UiEvent::ToggleExpand(i) => real(UiEvent::CloseWindow(i)),
                e => real(e),
            })
        };
        let modal = Rc::new(Modal::new(mtm, &sink));
        let wm = Rc::downgrade(&modal);
        let (look, trash) = (wm.clone(), wm.clone());
        let close = {
            let real = self.sink.clone();
            move || real(UiEvent::CloseWindow(id))
        };
        let win = Rc::new(crate::taskwindow::TaskWindow::new(
            mtm,
            Rc::new(move || {
                if let Some(m) = look.upgrade() {
                    m.toggle_picker()
                }
            }),
            Rc::new(move || {
                if let Some(m) = trash.upgrade() {
                    m.delete_open()
                }
            }),
            Rc::new(close.clone()),
            close,
        ));
        win.make_extra("");
        win.attach(&modal.panel);
        // The window's own `.inspector` glass is the pane's material.
        modal.set_material(false);
        modal.layout(win.top_inset());
        {
            let (wm, ww) = (Rc::downgrade(&modal), Rc::downgrade(&win));
            *modal.panel.ivars().on_layout.borrow_mut() = Some(Box::new(move || {
                if let (Some(m), Some(w)) = (wm.upgrade(), ww.upgrade()) {
                    m.layout(w.top_inset());
                }
            }));
            let (wm, ww) = (Rc::downgrade(&modal), Rc::downgrade(&win));
            modal.on_subtasks_resize(move || {
                if let (Some(m), Some(w)) = (wm.upgrade(), ww.upgrade()) {
                    m.layout(w.top_inset());
                }
            });
        }
        self.cascade.set(win.cascade(self.cascade.get()));
        let extra = Rc::new(ExtraWin { modal, win });
        self.extra.borrow_mut().insert(id, extra.clone());
        extra
    }

    /// The tasks in windows of their own follow the snapshot: a window for each,
    /// its pane synced, and none for a task that left.
    fn sync_extra(self: &Rc<Self>, snap: &Snapshot) {
        let find = |id: TaskId| {
            snap.columns.iter().find_map(|c| {
                c.cards
                    .iter()
                    .find(|card| card.id == id)
                    .map(|card| (card.clone(), c.status))
            })
        };
        let gone: Vec<TaskId> = self
            .extra
            .borrow()
            .keys()
            .filter(|id| !snap.windows.contains(id))
            .copied()
            .collect();
        for id in gone {
            let removed = self.extra.borrow_mut().remove(&id);
            if let Some(ex) = removed {
                // Saves the typed title and notes, then the window goes.
                ex.modal.close();
                ex.win.close();
            }
        }
        for id in &snap.windows {
            let Some((card, status)) = find(*id) else {
                (self.sink)(UiEvent::CloseWindow(*id));
                continue;
            };
            let existing = self.extra.borrow().get(id).cloned();
            let ex = match existing {
                Some(ex) => ex,
                None => self.open_extra(*id),
            };
            ex.win.set_title(&card.title);
            if ex.modal.open_task() == Some(*id) {
                ex.modal.update(&card, status);
            } else {
                ex.modal.open(&card, status);
                ex.win.focus();
            }
        }
    }

    /// Opens, closes or refreshes the modal to match `snap.expanded`.
    fn sync_modal(self: &Rc<Self>, snap: &Snapshot) {
        let open = self.modal.open_task();
        let want = snap.expanded;
        let find = |id: TaskId| {
            snap.columns.iter().find_map(|c| {
                c.cards
                    .iter()
                    .find(|card| card.id == id)
                    .map(|card| (card.clone(), c.status))
            })
        };
        if open == want {
            if let Some((card, status)) = want.and_then(find) {
                self.modal.update(&card, status);
                // Double-clicked while it is open in the inspector: to the window.
                if self.force_window.get() && !self.in_window.get() {
                    self.present(true);
                }
            }
            return;
        }
        if open.is_some() {
            // Saves the typed title and notes of the task being left.
            self.modal.close();
            self.window.makeFirstResponder(Some(&self.root));
        }
        match want.and_then(find) {
            Some((card, status)) => {
                self.modal.open(&card, status);
                self.present(true);
            }
            None => self.present(false),
        }
    }

    /// Slides the inspector pane open or shut (the split item's own animation,
    /// the board narrowing as it goes); the content fades with it.
    fn set_inspector(&self, show: bool) {
        // Already there and staying: nothing to do. A pane still sliding shut
        // counts as open for this: `isCollapsed` only flips when the spring
        // lands, so a reopen mid-slide must retarget the spring — returning
        // here would let it finish, collapse the pane and leave the panel at
        // alpha ~0 with the task apparently open but invisible.
        let settled_open = !self.inspector.isCollapsed() && !self.pane_closing.get();
        if (show && settled_open) || (!show && self.inspector.isCollapsed()) {
            return;
        }
        // Development aid: `YATT_REC_MARK` shows which way the pane last
        // went in a 6 pt square at the window's bottom left corner (red
        // opening, blue shutting), to sort frames filmed from outside.
        if std::env::var_os("YATT_REC_MARK").is_some() {
            if let Some(content) = self.window.contentView() {
                thread_local! { static MARK: std::cell::RefCell<Option<Retained<NSView>>> = const { std::cell::RefCell::new(None) }; }
                MARK.with(|m| {
                    let mut m = m.borrow_mut();
                    let v = m.get_or_insert_with(|| {
                        let v = NSView::new(self.mtm);
                        v.setWantsLayer(true);
                        v.setFrame(NSRect::new(NSPoint::new(40.0, 0.0), NSSize::new(6.0, 6.0)));
                        content.addSubview(&v);
                        v
                    });
                    let c = if show { NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 0.0, 0.0, 1.0) } else { NSColor::colorWithSRGBRed_green_blue_alpha(0.0, 0.0, 1.0, 1.0) };
                    if let Some(l) = v.layer() { l.setBackgroundColor(Some(&crate::style::cg(&c))); }
                    let f = v.frame();
                    v.removeFromSuperview();
                    content.addSubview(v);
                    v.setFrame(f);
                });
            }
        }
        // The window keeps its width both ways: the board gives the pane its
        // room and takes it back. Only how wide the window may be grows by
        // the pane while it is open.
        // Shutting, the cap comes down only once the pane is gone (and never
        // below the window as it is): a lower cap mid-slide holds the board
        // back and leaves a strip of empty pane at the edge.
        if show {
            self.window.setMaxSize(NSSize::new(BOARD_MAX_W + INSPECTOR_W, f64::MAX));
        }
        // The inspector's own section of the toolbar exists only while it is open:
        // shut, there is no gap at the right edge and no bar over empty space.
        let present = self.toolbar.items().len();
        if show && present == self.base_toolbar_len.get() {
            for (k, id) in self.inspector_ids.iter().enumerate() {
                self.toolbar
                    .insertItemWithItemIdentifier_atIndex(id, (present + k) as isize);
            }
        }
        // The pane slides in from the right edge on the engine's spring; the
        // window stays put and the board gives way frame by frame. Its content
        // fades with the slide. While it moves, its least width is lifted so
        // the split view lets it be narrow.
        use crate::animation::{clock::{Clock, DisplayClock}, tuning, value::Animated};
        let item = self.inspector.clone();
        let full = self.modal.panel.frame().size.width.max(INSPECTOR_W);
        // While it slides it may be narrow and must not snap shut on its own.
        if show {
            item.setMinimumThickness(0.0);
            crate::motion::quietly(|| item.setCollapsed(false));
        }
        item.setCanCollapse(false);
        let anim = self.pane_w.borrow().clone();
        let anim = match anim {
            Some(a) => a,
            None => {
                let clock: std::rc::Rc<dyn Clock> = std::rc::Rc::new(DisplayClock::of_window(&self.window.contentView().unwrap()));
                let weak = self._inspector_ui.borrow().clone();
                let a = Animated::new(clock, tuning::SIDEBAR, 0.0, move |w| {
                    let Some(ui) = weak.as_ref().and_then(|w| w.upgrade()) else { return };
                    if ui.inspector.isCollapsed() {
                        return;
                    }
                    // Shut for good the moment it is all but gone, whatever
                    // became of the spring's own landing.
                    // The split view will not take the pane under 10 pt (the
                    // toolbar's inspector section keeps that much): it shuts
                    // from there, in stride with the slide, not after a stall.
                    if ui.pane_closing.get() && w < 1.0 {
                        ui.finish_closing_pane();
                        return;
                    }
                    let split = &ui._split_view;
                    let total = split.bounds().size.width;
                    let t0 = unsafe { objc2_quartz_core::CACurrentMediaTime() };
                    if let Some((a, b, v, _)) = ui.strip_slide.get() {
                        let full = ui.pane_full.get().max(1.0);
                        let p = if ui.pane_closing.get() { 1.0 - w.max(0.0) / full } else { w / full };
                        ui.strip_slide.set(Some((a, b, v, p)));
                    }
                    let pos = total - w.max(1.0) - split.dividerThickness();
                    split.setPosition_ofDividerAtIndex(pos, 0);
                    // The pane's own fade rides the slide only while the pane
                    // is in the inspector: in a window of its own the closing
                    // spring would keep overwriting the fade-in and leave the
                    // notes at alpha 0.
                    if !ui.in_window.get() {
                        ui.modal.panel.setAlphaValue((w / INSPECTOR_W).clamp(0.0, 1.0));
                    }
                    let ta = unsafe { objc2_quartz_core::CACurrentMediaTime() };
                    ui._split_view.layoutSubtreeIfNeeded();
                    let tb = unsafe { objc2_quartz_core::CACurrentMediaTime() };
                    ui.fit_root();
                    if std::env::var_os("YATT_FRAMES").is_some() {
                        let t1 = unsafe { objc2_quartz_core::CACurrentMediaTime() };
                        eprintln!("frame dir={} t={t0:.4} w={w:.1} cost={:.1}ms strip={:.1} vw={:.1}", if ui.pane_closing.get() { "close" } else { "open" }, (t1 - t0) * 1000.0, ui.strip_shown.get(), ui.hscroll.bounds().size.width);
                    }
                });
                *self.pane_w.borrow_mut() = Some(a.clone());
                a
            }
        };
        self.pane_closing.set(!show);
        // The content keeps the full width all the way.
        self.pane_full.set(full);
        {
            let split = &self._split_view;
            let total = split.bounds().size.width;
            let end_vw = if show { total - full - split.dividerThickness() } else { total };
            let (vis, end_w) = strip_for(end_vw, self.minimal.get());
            self.strip_slide.set(Some((self.strip_shown.get(), end_w, vis, 0.0)));
            if std::env::var_os("YATT_FRAMES").is_some() {
                eprintln!("frame slide show={show} from={:.1} to={end_w:.1} vis={vis} total={total:.1}", self.strip_shown.get());
            }
        }
        lay_out_pane(&self.pane_host, &self.modal.panel, full);
        if show {
            if anim.value() < 1.0 {
                anim.set(0.0);
            }
            let item = item.clone();
            let weak = self._inspector_ui.borrow().clone();
            anim.to(full, Some(Box::new(move || {
                item.setMinimumThickness(INSPECTOR_W);
                item.setCanCollapse(true);
                if let Some(ui) = weak.as_ref().and_then(|w| w.upgrade()) {
                    ui.pane_full.set(0.0);
                    ui.strip_slide.set(None);
                    lay_out_pane(&ui.pane_host, &ui.modal.panel, 0.0);
                    ui.fit_root();
                }
            })));
        } else {
            item.setMinimumThickness(0.0);
            if anim.value() < 1.0 {
                anim.set(full);
            }
            let weak = self._inspector_ui.borrow().clone();
            // Aimed a little past shut: the pane reaches its last points still
            // moving, so the final step is like the ones before it, not a
            // snap after a slow crawl.
            anim.to(-CLOSE_PAST, Some(Box::new(move || {
                if let Some(ui) = weak.as_ref().and_then(|w| w.upgrade()) {
                    ui.finish_closing_pane();
                }
            })));
        }
        let _ = present;
    }

    /// Waits for the mouse to be let go, then closes the task if its pane is
    /// still dragged shut.
    fn close_when_let_go(self: &Rc<Self>) {
        if self.waiting_let_go.replace(true) {
            return;
        }
        let weak = Rc::downgrade(self);
        let block = RcBlock::new(move |t: NonNull<objc2_foundation::NSTimer>| {
            let Some(ui) = weak.upgrade() else {
                unsafe { t.as_ref().invalidate() };
                return;
            };
            if objc2_app_kit::NSEvent::pressedMouseButtons() != 0 || DEBUG_HELD.with(|h| h.get()) {
                return;
            }
            unsafe { t.as_ref().invalidate() };
            ui.waiting_let_go.set(false);
            if ui.inspector.isCollapsed() && !ui.in_window.get() && ui.modal.open_task().is_some() {
                ui.modal.close_open();
            }
            ui.fit_root();
        });
        let _ = unsafe { objc2_foundation::NSTimer::scheduledTimerWithTimeInterval_repeats_block(1.0 / 60.0, true, &block) };
    }

    /// The pane has slid shut: collapse it and take its toolbar section off.
    fn finish_closing_pane(&self) {
        if self.inspector.isCollapsed() {
            return;
        }
        self.inspector.setCanCollapse(true);
        crate::motion::quietly(|| self.inspector.setCollapsed(true));
        self.pane_closing.set(false);
        self.inspector.setMinimumThickness(INSPECTOR_W);
        self.pane_full.set(0.0);
        self.strip_slide.set(None);
        let now_w = self.window.frame().size.width;
        self.window.setMaxSize(NSSize::new(BOARD_MAX_W.max(now_w), f64::MAX));
        let base = self.base_toolbar_len.get();
        while self.toolbar.items().len() > base {
            self.toolbar.removeItemAtIndex(self.toolbar.items().len() as isize - 1);
        }
        self._split_view.layoutSubtreeIfNeeded();
        self.fit_root();
    }

    /// While the strip glides, lays it out again every frame.
    fn tick_strip(&self) {
        use crate::animation::clock::{Clock, DisplayClock};
        let Some(weak) = self._inspector_ui.borrow().clone() else { return };
        // On the window's one clock, in step with the pane's slide: one
        // layout a frame, never two timers out of phase.
        let Some(content) = self.window.contentView() else { return };
        DisplayClock::of_window(&content).run(Box::new(move |_dt| {
            let Some(ui) = weak.upgrade() else { return false };
            // The pane's slide lays the board out every frame already.
            if ui.pane_full.get() == 0.0 && !ui.pane_closing.get() {
                ui.fit_root();
                if std::env::var_os("YATT_FRAMES").is_some() {
                    eprintln!("frame t={:.4} strip-only strip={:.1} vw={:.1}", unsafe { objc2_quartz_core::CACurrentMediaTime() }, ui.strip_shown.get(), ui.hscroll.bounds().size.width);
                }
            }
            ui.strip_anim.borrow().is_some()
        }));
    }

    /// The inspector's own glass would be a second sheet over the window's
    /// one (a lighter pane, a darker hole round the board's corners): the
    /// pane leaves it and stands on the window's glass like everything else.
    fn unify_pane_glass(&self) {
        // The inspector keeps its own native glass: the system's soft scroll
        // edge then lies over the notes under the bar, one material with it.
        if std::env::var_os("YATT_NATIVE_PANE").is_some() {
            // One sheet each: the pane is the inspector's own glass on the
            // window's base; round the board's corners lies one glass of the
            // very same make on the same base (the window's own sheet is
            // hidden, so nowhere are two stacked).
            if self.under_matched.get() {
                return;
            }
            let mut v = unsafe { self.pane_host.superview() };
            while let Some(cur) = v {
                if let Some(g) = cur.downcast_ref::<objc2_app_kit::NSGlassEffectView>() {
                    let mtm = MainThreadMarker::from(&*self.pane_host);
                    if let Some(item) = unsafe { self.hscroll.superview() }.and_then(|c| unsafe { c.superview() }) {
                        let corner = objc2_app_kit::NSGlassEffectView::new(mtm);
                        copy_glass_make(g, &corner);
                        corner.setCornerRadius(0.0);
                        corner.setFrame(item.bounds());
                        corner.setAutoresizingMask(
                            objc2_app_kit::NSAutoresizingMaskOptions::ViewWidthSizable
                                | objc2_app_kit::NSAutoresizingMaskOptions::ViewHeightSizable,
                        );
                        item.addSubview_positioned_relativeTo(&corner, objc2_app_kit::NSWindowOrderingMode::Below, None);
                        self.under.setHidden(true);
                        if let Some(u) = self.under.downcast_ref::<objc2_app_kit::NSGlassEffectView>() {
                            copy_glass_make(g, u);
                        }
                        self.under_matched.set(true);
                    }
                    break;
                }
                v = unsafe { cur.superview() };
            }
            return;
        }
        // The pane is taken out of the inspector's own glass and stands on
        // the item's wrapper itself, the glass hidden: what shows behind it
        // is the window's one sheet, the same as round the board's corners.
        let host: &NSView = &self.pane_host;
        let Some(parent) = (unsafe { host.superview() }) else { return };
        // Already moved: keep it as large as the wrapper.
        if parent.class().name().to_bytes().ends_with(b"NSSplitViewItemViewWrapper") {
            // The system pins the item's view again when the pane shuts
            // (Auto Layout then sizes it to nothing once it stands outside
            // its glass): frames rule it here, as large as the wrapper.
            if !host.translatesAutoresizingMaskIntoConstraints() {
                host.setTranslatesAutoresizingMaskIntoConstraints(true);
            }
            let b = parent.bounds();
            if host.frame() != b {
                host.setFrame(b);
            }
            for sub in parent.subviews().iter() {
                if sub.downcast_ref::<objc2_app_kit::NSGlassEffectView>().is_some() && !sub.isHidden() {
                    sub.setHidden(true);
                    let_shrink(&sub);
                }
            }
            return;
        }
        let mut v: Option<Retained<NSView>> = Some(parent.clone());
        let mut glass: Option<Retained<NSView>> = None;
        while let Some(cur) = v {
            if cur.downcast_ref::<objc2_app_kit::NSGlassEffectView>().is_some() {
                glass = Some(cur);
                break;
            }
            if std::ptr::eq(Retained::as_ptr(&cur) as *const u8, &*self._split_view as *const _ as *const u8) {
                break;
            }
            v = unsafe { cur.superview() };
        }
        if let Some(glass) = glass {
            // The window's sheet takes the inspector glass's own make (its
            // variant and appearance, private switches of the system's), so
            // the whole window is the `.inspector` glass.
            if let (Some(g), Some(u)) = (
                glass.downcast_ref::<objc2_app_kit::NSGlassEffectView>(),
                self.under.downcast_ref::<objc2_app_kit::NSGlassEffectView>(),
            ) {
                copy_glass_make(g, u);
                self.under_matched.set(true);
            }
            if let Some(wrapper) = unsafe { glass.superview() } {
                glass.setHidden(true);
                let_shrink(&glass);
                host.removeFromSuperview();
                wrapper.addSubview(host);
                host.setFrame(wrapper.bounds());
                host.setAutoresizingMask(
                    objc2_app_kit::NSAutoresizingMaskOptions::ViewWidthSizable
                        | objc2_app_kit::NSAutoresizingMaskOptions::ViewHeightSizable,
                );
            }
        }
    }

    /// The task windows' glass takes the same `.inspector` make the window's
    /// sheet got, once `under` has it.
    fn share_glass(&self) {
        if !self.under_matched.get() {
            return;
        }
        let Some(u) = self.under.downcast_ref::<objc2_app_kit::NSGlassEffectView>() else {
            return;
        };
        self.task_window.match_glass(u);
        for ex in self.extra.borrow().values() {
            ex.win.match_glass(u);
        }
    }

    /// The board is what is left of the split view left of the inspector.
    fn fit_root(&self) {
        self.unify_pane_glass();
        self.share_glass();
        // The pane's own section of the toolbar exists exactly while the pane
        // does: shut (even while its edge is still held), it goes at once, so
        // the board's buttons reach the window's edge with the board; dragged
        // open again, it comes back.
        let base = self.base_toolbar_len.get();
        if base > 0 {
            let present = self.toolbar.items().len();
            if self.inspector.isCollapsed() {
                while self.toolbar.items().len() > base {
                    self.toolbar.removeItemAtIndex(self.toolbar.items().len() as isize - 1);
                }
            } else if present == base && !self.in_window.get() {
                for (k, id) in self.inspector_ids.iter().enumerate() {
                    self.toolbar.insertItemWithItemIdentifier_atIndex(id, (base + k) as isize);
                }
            }
        }
        {
            // Its buttons hide while the pane slides shut, or is still too
            // narrow for them: they would spill into the board's part of the
            // bar as an overflow chevron. The tracking separator stays, so
            // the board's buttons follow the pane's edge.
            let shut = self.inspector.isCollapsed()
                || self.pane_closing.get()
                || self.pane_host.frame().size.width < 140.0;
            let items = self.toolbar.items();
            let mut revealed = false;
            for k in (base + 1)..items.len() {
                let it = items.objectAtIndex(k);
                if it.isHidden() != shut {
                    it.setHidden(shut);
                    revealed |= !shut;
                }
            }
            if revealed {
                // Once the bar has laid them out, they come in from a blur.
                let window = self.window.clone();
                let pane = self.pane_host.clone();
                let block = block2::RcBlock::new(move |_: std::ptr::NonNull<objc2_foundation::NSTimer>| {
                    let edge = pane.convertRect_toView(pane.bounds(), None).origin.x;
                    reveal_pane_buttons(&window, edge);
                });
                let _ = unsafe { objc2_foundation::NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.0, false, &block) };
            }
        }
        // The board's viewport is the scroll view's: what the inspector leaves.
        let viewport = self.hscroll.bounds().size;
        let vw = viewport.width.max(1.0);
        // Four columns when they fit at their least width, else three, the rest
        // scrolling in; always whole columns across the viewport.
        let (mut visible, mut target_w) = strip_for(vw, self.minimal.get());
        // While the pane slides, the board goes straight to the layout it will
        // have when the pane is done, in step with the slide: the columns never
        // squeeze and stretch back, and nothing is still moving after the edge
        // has stopped.
        if let Some((from, to_w, to_vis, p)) = self.strip_slide.get() {
            visible = to_vis;
            target_w = from + (to_w - from) * p.clamp(0.0, 1.0);
            self.strip_anim.borrow_mut().take();
            self.visible_cols.set(visible);
        }
        // A change of the column count (four to three or back) glides: the strip's
        // width follows a spring from where it was to where it goes. Live resizing
        // otherwise follows the window at once.
        let now = unsafe { objc2_quartz_core::CACurrentMediaTime() };
        if self.visible_cols.get() != 0 && self.visible_cols.get() != visible {
            *self.strip_anim.borrow_mut() = Some(StripAnim {
                x: self.strip_shown.get(),
                v: 0.0,
                target: target_w,
                at: now,
            });
            self.tick_strip();
        }
        self.visible_cols.set(visible);
        let strip_w = {
            let mut anim = self.strip_anim.borrow_mut();
            let mut settled = false;
            let w = match anim.as_mut() {
                Some(a) => {
                    a.target = target_w;
                    let dt = (now - a.at).clamp(0.0, 0.1);
                    // Several layouts in one frame step it once: the same
                    // width each time, so the board is laid out once.
                    let dt = if dt < 0.002 { 0.0 } else { a.at = now; dt };
                    let steps = (dt / (1.0 / 240.0)).ceil() as usize;
                    let h = dt / steps as f64;
                    let (k, c) = (cardmotion::GLIDE.k, cardmotion::GLIDE.damping());
                    for _ in 0..steps {
                        a.v += (-k * (a.x - a.target) - c * a.v) * h;
                        a.x += a.v * h;
                    }
                    if (a.x - a.target).abs() < 0.5 && a.v.abs() < 5.0 {
                        a.x = a.target;
                        settled = true;
                    }
                    a.x
                }
                None => target_w,
            };
            if settled {
                anim.take();
            }
            w
        };
        self.strip_shown.set(strip_w);
        // On the pixel grid (as AppKit keeps the frame): a fraction of a
        // point more than the frame holds would lay the board out again for
        // nothing on every call.
        let strip_w = (strip_w * 2.0).round() / 2.0;
        let strip = NSRect::new(NSPoint::ZERO, NSSize::new(strip_w, viewport.height));
        if self.strip.frame() != strip {
            self.strip.setFrame(strip);
        }
        if self.root.frame() != strip {
            self.root.setFrame(strip);
        }
        // What stays put over the scrolling columns: the capsule and its fade.
        let pinned = self
            ._split_view
            .convertRect_fromView(self.hscroll.bounds(), Some(&self.hscroll));
        if self.pinned.frame() != pinned {
            self.pinned.setFrame(pinned);
            // What is pinned follows the visible board at once, every frame
            // of the pane's slide: the title row, the fade and the capsule.
            if !self.minimal.get() {
                let view_w = pinned.size.width;
                let mut row = self.title_row.view.frame();
                row.size.width = view_w;
                self.title_row.view.setFrame(row);
                let board_h = self.board.frame().size.height;
                self.bottom_fade.setFrame(NSRect::new(
                    NSPoint::new(0.0, board_h - BOTTOM_FADE_H),
                    NSSize::new(view_w, BOTTOM_FADE_H),
                ));
                self.place_capsule(false);
            }
        }
    }

}

impl Header {
    fn new(mtm: MainThreadMarker, sink: &Sink, retained: &mut Vec<Retained<AnyObject>>) -> Self {
        let view = FlippedView::new(mtm, NSRect::ZERO);
        let digits_box = FlippedView::new(mtm, NSRect::ZERO);
        view.addSubview(&digits_box);

        let phase = label(mtm, "", 15.0, unsafe { NSFontWeightMedium });
        let tasks = label(mtm, "", 12.0, unsafe { NSFontWeightRegular });
        tasks.setTextColor(Some(&NSColor::secondaryLabelColor()));
        tasks.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        view.addSubview(&phase);
        view.addSubview(&tasks);

        // Each control is both a button (minimal mode) and a native toolbar item of
        // its own, so the toolbar gives it its own bubble.
        let mut items: Vec<Retained<NSToolbarItem>> = Vec::new();
        let mut button = |title: &str, id: &str, event: UiEvent| {
            let sink = sink.clone();
            let target = ActionTarget::new(mtm, move || sink(event.clone()));
            let item = NSToolbarItem::initWithItemIdentifier(
                NSToolbarItem::alloc(mtm),
                &NSString::from_str(id),
            );
            item.setTitle(&NSString::from_str(title));
            item.setLabel(&NSString::from_str(title));
            unsafe {
                item.setTarget(Some(&target));
                item.setAction(Some(ActionTarget::sel()));
            }
            items.push(item);
            let b = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &NSString::from_str(title),
                    Some(&target),
                    Some(ActionTarget::sel()),
                    mtm,
                )
            };
            b.setBezelStyle(NSBezelStyle::Push);
            b.setControlSize(NSControlSize::Regular);
            view.addSubview(&b);
            retained.push(Retained::into_super(Retained::into_super(target)));
            b
        };
        let primary = button("Старт", "yatt.start", UiEvent::StartPause);
        primary.setBezelColor(Some(&NSColor::controlAccentColor()));
        let stopwatch = button("Секундомер", "yatt.stopwatch", UiEvent::StartStopwatch);
        let skip = button("Пропустить", "yatt.skip", UiEvent::Skip);
        let stop = button("Стоп", "yatt.stop", UiEvent::Stop);
        let [start_item, stopwatch_item, skip_item, stop_item]: [Retained<NSToolbarItem>; 4] =
            items.try_into().expect("four control items");
        // Icons, not words: ▶ starts the stopwatch; the main button's icon follows
        // the timer (`primary_icon`).
        stopwatch_item.setTitle(ns_string!(""));
        stopwatch_item.setImage(symbol("play.fill", "Секундомер").as_deref());
        stopwatch_item.setToolTip(Some(ns_string!("Секундомер")));
        stopwatch.setTitle(ns_string!(""));
        stopwatch.setImage(symbol("play.fill", "Секундомер").as_deref());
        for (item, b, name, tip) in [
            (&skip_item, &skip, "forward.end.fill", "Пропустить (⌘])"),
            (&stop_item, &stop, "stop.fill", "Стоп (⌘.)"),
        ] {
            let image = symbol(name, tip);
            item.setTitle(ns_string!(""));
            item.setImage(image.as_deref());
            item.setToolTip(Some(&NSString::from_str(tip)));
            b.setTitle(ns_string!(""));
            b.setImage(image.as_deref());
            b.setToolTip(Some(&NSString::from_str(tip)));
        }
        // The 🍅 item is a native menu item: a click on the main part starts or
        // pauses, the chevron opens the menu of the pomodoro's lengths.
        let durations = Rc::new(crate::durations::Durations::new(mtm, sink));
        let start_item: Retained<NSToolbarItem> = {
            let menu_item = objc2_app_kit::NSMenuToolbarItem::initWithItemIdentifier(
                objc2_app_kit::NSMenuToolbarItem::alloc(mtm),
                &start_item.itemIdentifier(),
            );
            menu_item.setLabel(&start_item.label());
            unsafe {
                menu_item.setTarget(start_item.target().as_deref());
                menu_item.setAction(start_item.action());
            }
            menu_item.setMenu(durations.menu());
            menu_item.setShowsIndicator(true);
            Retained::into_super(menu_item)
        };
        // The view switches: two icons side by side, which the toolbar puts in one
        // shared bubble. Their targets are set in `Ui::wire`.
        let icon_item = |id: &str| {
            NSToolbarItem::initWithItemIdentifier(
                NSToolbarItem::alloc(mtm),
                &NSString::from_str(id),
            )
        };
        let mini_item = icon_item("yatt.mini");

        // Target and action are set in `Ui::wire`: minimal mode is window state, not an event.
        let mini =
            unsafe { NSButton::buttonWithTitle_target_action(ns_string!(""), None, None, mtm) };
        mini.setBordered(false);
        mini.setToolTip(Some(ns_string!("Только таймер (⇧⌘M)")));
        view.addSubview(&mini);
        let ring = Ring::new(mtm);
        view.addSubview(&ring.view);

        let header = Self {
            view,
            digits_box,
            digits: RefCell::new(Vec::new()),
            shown_clock: RefCell::new(String::new()),
            phase,
            tasks,
            primary,
            stopwatch,
            skip,
            stop,
            mini,
            ring,
            durations,
            bar: Bar {
                start: start_item,
                stopwatch: stopwatch_item,
                skip: skip_item,
                stop: stop_item,
                mini: mini_item,
            },
            minimal: Cell::new(false),
        };
        header.update_mini_icon();
        header
    }

    fn update_mini_icon(&self) {
        let (symbol, tip) = if self.minimal.get() {
            ("arrow.up.left.and.arrow.down.right", "Показать доску (⇧⌘M)")
        } else {
            ("arrow.down.right.and.arrow.up.left", "Только таймер (⇧⌘M)")
        };
        let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
            &NSString::from_str(symbol),
            Some(&NSString::from_str(tip)),
        );
        self.mini.setImage(image.as_deref());
        self.mini.setToolTip(Some(&NSString::from_str(tip)));
        self.bar.mini.setImage(image.as_deref());
        self.bar.mini.setToolTip(Some(&NSString::from_str(tip)));
        self.bar.mini.setLabel(&NSString::from_str(tip));
    }

    fn layout(&self, width: f64, height: f64) {
        let digits_w: f64 = self
            .digits
            .borrow()
            .iter()
            .map(|d| d.frame().size.width - DIGIT_PAD)
            .sum();
        let minimal = self.minimal.get();
        for b in [&self.stopwatch, &self.skip, &self.stop] {
            if minimal {
                b.setHidden(true);
            }
        }
        // Only the timer: the ring and the digits.
        self.phase.setHidden(true);
        self.tasks.setHidden(true);
        if minimal {
            self.primary.setHidden(false);
            self.mini.setHidden(false);
            // Under the traffic lights: the ring, then the big digits, the phase
            // under them, the main button on the right.
            let top = 30.0;
            let (_, _, _, dh) = DIGITS_MINI;
            self.ring.view.setFrame(NSRect::new(
                NSPoint::new(PAD, top + (dh - RING_D_MINI) / 2.0),
                NSSize::new(RING_D_MINI, RING_D_MINI),
            ));
            self.ring.layout();
            let dx = PAD + RING_D_MINI + 10.0;
            self.digits_box.setFrame(NSRect::new(
                NSPoint::new(dx, top),
                NSSize::new(digits_w.max(1.0), dh),
            ));
            self.phase
                .setFont(Some(&NSFont::systemFontOfSize_weight(15.0, unsafe {
                    NSFontWeightMedium
                })));
            self.phase.setFrame(NSRect::new(
                NSPoint::new(PAD + 2.0, top + dh + 2.0),
                NSSize::new(width - 2.0 * PAD - 110.0, 20.0),
            ));
            self.mini.setFrame(NSRect::new(
                NSPoint::new(width - 34.0, 4.0),
                NSSize::new(24.0, 22.0),
            ));
            let w = self.primary.fittingSize().width.max(88.0);
            self.primary.setFrame(NSRect::new(
                NSPoint::new(width - PAD - w, top + (dh - 28.0) / 2.0),
                NSSize::new(w, 28.0),
            ));
            return;
        }
        // One toolbar row: just the digits, centred in the item (no ring), the
        // controls are items of their own on the right.
        let mid = height / 2.0;
        let (_, _, _, dh) = DIGITS_BAR;
        self.ring.view.setHidden(true);
        let dx = ((width - digits_w) / 2.0).max(0.0).round();
        // Optically centred: the digits' line box sits a little high of their
        // ink (measured on the toolbar capture: 1.5 pt).
        self.digits_box.setFrame(NSRect::new(
            NSPoint::new(dx, mid - dh / 2.0 + DIGITS_DROP),
            NSSize::new(digits_w.max(1.0), dh),
        ));
        // The controls are toolbar items of their own here.
        for b in [
            &self.primary,
            &self.stopwatch,
            &self.skip,
            &self.stop,
            &self.mini,
        ] {
            b.setHidden(true);
        }
        let text_x = dx + digits_w + 12.0;
        let text_w = (width - text_x - 12.0).max(40.0);
        self.phase
            .setFont(Some(&NSFont::systemFontOfSize_weight(13.0, unsafe {
                NSFontWeightMedium
            })));
        self.phase.setFrame(NSRect::new(
            NSPoint::new(text_x, mid - 17.0),
            NSSize::new(text_w, 17.0),
        ));
        self.tasks.setFrame(NSRect::new(
            NSPoint::new(text_x, mid + 1.0),
            NSSize::new(text_w, 15.0),
        ));
    }

    /// Drops the clock's digits, so the next update builds them at the size of
    /// the current mode.
    fn reset_clock(&self) {
        for d in self.digits.borrow_mut().drain(..) {
            d.removeFromSuperview();
        }
        self.shown_clock.borrow_mut().clear();
    }

    fn update(&self, t: &TimerSnap) {
        self.set_clock(&format_clock(t.clock_ms));
        self.phase
            .setStringValue(&NSString::from_str(&t.phase_label));
        self.tasks
            .setStringValue(&NSString::from_str(&t.tasks_label));
        // The main button: a tomato to start a pomodoro, then pause and play.
        let (icon, tip) = primary_icon(t);
        self.primary.setTitle(ns_string!(""));
        self.primary.setImage(icon.as_deref());
        self.primary.setToolTip(Some(&NSString::from_str(tip)));
        // The phase and the tasks it counts for are no longer shown; they stay a
        // hover away.
        let summary = format!("{} · {}", t.phase_label, t.tasks_label);
        self.view.setToolTip(Some(&NSString::from_str(&summary)));
        self.stopwatch.setHidden(!t.can_start_stopwatch);
        self.skip.setHidden(!t.can_skip);
        self.stop.setHidden(!t.can_stop);
        self.bar.start.setImage(icon.as_deref());
        self.bar.start.setLabel(&NSString::from_str(tip));
        let hint = format!("{tip} · шеврон: длительность помидора");
        self.bar.start.setToolTip(Some(&NSString::from_str(&hint)));
        self.durations.show_values(t);
        self.bar.stopwatch.setHidden(!t.can_start_stopwatch);
        self.bar.skip.setHidden(!t.can_skip);
        self.bar.stop.setHidden(!t.can_stop);
        self.ring.set(t.progress as f64);
        let size = self.view.frame().size;
        self.layout(size.width, size.height);
    }

    /// One label per character; a changed digit rolls in from the top.
    fn set_clock(&self, clock: &str) {
        let mut shown = self.shown_clock.borrow_mut();
        if *shown == clock {
            return;
        }
        let mtm = MainThreadMarker::new().expect("main thread");
        let mut digits = self.digits.borrow_mut();
        let chars: Vec<char> = clock.chars().collect();
        if digits.len() != chars.len() {
            for d in digits.drain(..) {
                d.removeFromSuperview();
            }
            let (size, digit_w, colon_w, h) = if self.minimal.get() {
                DIGITS_MINI
            } else {
                DIGITS_BAR
            };
            let mut x = 0.0;
            for ch in &chars {
                let w = if ch.is_ascii_digit() {
                    digit_w
                } else {
                    colon_w
                };
                let d = label(mtm, &ch.to_string(), size, unsafe { NSFontWeightMedium });
                d.setFont(Some(&clock_font(size)));
                d.setAlignment(NSTextAlignment::Center);
                d.setWantsLayer(true);
                // Filters on layers hosted in the toolbar make the window re-render
                // its titlebar (the separator line flickered); the blur is only for
                // the mini window, where there is no toolbar.
                d.setLayerUsesCoreImageFilters(self.minimal.get());
                d.setFrame(NSRect::new(
                    NSPoint::new(x - DIGIT_PAD / 2.0, 0.0),
                    NSSize::new(w + DIGIT_PAD, h),
                ));
                self.digits_box.addSubview(&d);
                digits.push(d);
                x += w;
            }
        } else {
            let old: Vec<char> = shown.chars().collect();
            let reduce = motion::reduce_motion();
            for (i, ch) in chars.iter().enumerate() {
                if old.get(i) == Some(ch) {
                    continue;
                }
                let d = &digits[i];
                // In the toolbar the digit just changes: animated layers there made
                // the toolbar's separator line flicker on every change (measured).
                if !self.minimal.get() {
                    d.setStringValue(&NSString::from_str(&ch.to_string()));
                    continue;
                }
                // The system's numeric transition: the old glyph shrinks, blurs and
                // fades away upwards on a ghost copy, the new one grows in from
                // below, sharpening. Only this digit moves.
                let ghost = label(
                    mtm,
                    &old.get(i).map(|c| c.to_string()).unwrap_or_default(),
                    1.0,
                    0.0,
                );
                ghost.setFont(d.font().as_deref());
                ghost.setAlignment(NSTextAlignment::Center);
                ghost.setFrame(d.frame());
                ghost.setWantsLayer(true);
                ghost.setLayerUsesCoreImageFilters(self.minimal.get());
                self.digits_box.addSubview(&ghost);
                let (w, h) = (d.frame().size.width, d.frame().size.height);
                if let Some(layer) = ghost.layer() {
                    numeric_morph(&layer, (w, h), DigitPose::REST, DigitPose::OUT, reduce, self.minimal.get());
                }
                if let Some(layer) = d.layer() {
                    numeric_morph(&layer, (w, h), DigitPose::IN, DigitPose::REST, reduce, self.minimal.get());
                }
                let block = RcBlock::new(move |_t: NonNull<objc2_foundation::NSTimer>| {
                    ghost.removeFromSuperview();
                });
                unsafe {
                    objc2_foundation::NSTimer::scheduledTimerWithTimeInterval_repeats_block(
                        motion::DIGIT_SECS + 0.15,
                        false,
                        &block,
                    );
                }
                d.setStringValue(&NSString::from_str(&ch.to_string()));
            }
        }
        *shown = clock.to_string();
    }
}

/// A digit's look in the numeric transition: scale, vertical offset (in its
/// height), blur radius (pt) and opacity.
#[derive(Clone, Copy)]
struct DigitPose {
    scale: f64,
    rise: f64,
    blur: f64,
    alpha: f32,
}

impl DigitPose {
    const REST: Self = Self {
        scale: 1.0,
        rise: 0.0,
        blur: 0.0,
        alpha: 1.0,
    };
    const IN: Self = Self {
        scale: 0.8,
        rise: 0.22,
        blur: 4.0,
        alpha: 0.0,
    };
    const OUT: Self = Self {
        scale: 0.8,
        rise: -0.22,
        blur: 4.0,
        alpha: 0.0,
    };

    /// About the glyph's centre (a view's layer scales about its corner).
    fn transform(self, (w, h): (f64, f64)) -> objc2_quartz_core::CATransform3D {
        let s = self.scale;
        objc2_quartz_core::CATransform3D {
            m11: s,
            m12: 0.0,
            m13: 0.0,
            m14: 0.0,
            m21: 0.0,
            m22: s,
            m23: 0.0,
            m24: 0.0,
            m31: 0.0,
            m32: 0.0,
            m33: 1.0,
            m34: 0.0,
            m41: w * (1.0 - s) / 2.0,
            m42: h * (1.0 - s) / 2.0 + self.rise * h,
            m43: 0.0,
            m44: 1.0,
        }
    }
}

/// Animates a digit's layer from one pose to another: the scale and offset on a
/// critically damped spring (no bounce), opacity and blur alongside. The layer
/// ends in `to` (kept for a pose other than rest, for a ghost on its way out).
fn numeric_morph(layer: &CALayer, size: (f64, f64), from: DigitPose, to: DigitPose, reduce: bool, blurred: bool) {
    let keep = |a: &CABasicAnimation| {
        if to.alpha < 1.0 {
            a.setFillMode(unsafe { objc2_quartz_core::kCAFillModeForwards });
            a.setRemovedOnCompletion(false);
        }
    };
    let opacity = CABasicAnimation::animationWithKeyPath(Some(ns_string!("opacity")));
    unsafe {
        opacity.setFromValue(Some(&NSNumber::new_f32(from.alpha)));
        opacity.setToValue(Some(&NSNumber::new_f32(to.alpha)));
    }
    opacity.setDuration(motion::DIGIT_SECS);
    keep(&opacity);
    layer.addAnimation_forKey(&opacity, Some(ns_string!("digit.opacity")));
    if reduce {
        return;
    }
    let spring = CASpringAnimation::animationWithKeyPath(Some(ns_string!("transform")));
    spring.setMass(1.0);
    spring.setStiffness(DIGIT_STIFFNESS);
    spring.setDamping(2.0 * DIGIT_STIFFNESS.sqrt());
    unsafe {
        spring.setFromValue(Some(&NSValue::valueWithCATransform3D(from.transform(size))));
        spring.setToValue(Some(&NSValue::valueWithCATransform3D(to.transform(size))));
    }
    spring.setDuration(spring.settlingDuration().min(0.3));
    keep(&spring);
    layer.addAnimation_forKey(&spring, Some(ns_string!("digit.transform")));
    // The blur runs on a filter named on the layer for the length of the change.
    if let Some(blur) = style::gaussian(0.0).filter(|_| blurred) {
        unsafe { blur.setValue_forKey(Some(ns_string!("blur")), ns_string!("name")) };
        let filters =
            NSArray::from_retained_slice(&[Retained::into_super(Retained::into_super(blur))]);
        unsafe { layer.setFilters(Some(&filters)) };
        let radius =
            CABasicAnimation::animationWithKeyPath(Some(ns_string!("filters.blur.inputRadius")));
        unsafe {
            radius.setFromValue(Some(&NSNumber::new_f64(from.blur)));
            radius.setToValue(Some(&NSNumber::new_f64(to.blur)));
        }
        radius.setDuration(motion::DIGIT_SECS);
        keep(&radius);
        layer.addAnimation_forKey(&radius, Some(ns_string!("digit.blur")));
    }
}

/// Stiffness of the digits' spring: settled in about 0.3 s.
const DIGIT_STIFFNESS: f64 = 707.0;

/// The toolbar's control items, each its own bubble; then the view switch.
struct Bar {
    start: Retained<NSToolbarItem>,
    stopwatch: Retained<NSToolbarItem>,
    skip: Retained<NSToolbarItem>,
    stop: Retained<NSToolbarItem>,
    mini: Retained<NSToolbarItem>,
}

/// The phase's progress as a ring: a faint track and an accent arc that grows
/// clockwise from the top. Its layers are its own, so the arc eases over.
struct Ring {
    view: Retained<FlippedView>,
    track: Retained<CAShapeLayer>,
    arc: Retained<CAShapeLayer>,
}

impl Ring {
    fn new(mtm: MainThreadMarker) -> Self {
        let view = FlippedView::new(mtm, NSRect::ZERO);
        view.setWantsLayer(true);
        let track = CAShapeLayer::new();
        let arc = CAShapeLayer::new();
        for (layer, color) in [
            (&track, NSColor::quaternaryLabelColor()),
            (&arc, NSColor::controlAccentColor()),
        ] {
            layer.setFillColor(None);
            layer.setStrokeColor(Some(&crate::style::cg(&color)));
            layer.setLineWidth(RING_LINE);
            layer.setLineCap(unsafe { kCALineCapRound });
            if let Some(host) = view.layer() {
                host.addSublayer(layer);
            }
        }
        arc.setStrokeEnd(0.0);
        Self { view, track, arc }
    }

    /// Fits the circle to the view's current size.
    fn layout(&self) {
        let d = self.view.frame().size.width;
        let path = CGMutablePath::new();
        let r = (d - RING_LINE) / 2.0;
        // The view is flipped, so going from −90° with growing angles runs
        // clockwise from the top.
        unsafe {
            CGMutablePath::add_arc(
                Some(&path),
                std::ptr::null(),
                d / 2.0,
                d / 2.0,
                r.max(0.0),
                -std::f64::consts::FRAC_PI_2,
                3.0 * std::f64::consts::FRAC_PI_2,
                false,
            );
        }
        motion::quietly(|| {
            for layer in [&self.track, &self.arc] {
                layer.setFrame(NSRect::new(NSPoint::ZERO, NSSize::new(d, d)));
                layer.setPath(Some(&path));
            }
        });
    }

    fn set(&self, progress: f64) {
        self.arc.setStrokeEnd(progress.clamp(0.0, 1.0));
    }
}

impl Column {
    fn new(mtm: MainThreadMarker, index: usize) -> Self {
        let view = FlippedView::new(mtm, NSRect::ZERO);
        let tint = FillView::new(mtm, Fill::Tint(index));
        tint.setAlphaValue(0.0);
        view.addSubview(&tint);
        let color = style::column_color(index);
        // A small glass pill: the cards' blur under a light tint of the column's
        // colour, the text in that colour, the count a little dimmer.
        let chip = FillView::new(mtm, Fill::Chip(index));
        let chip_glass = style::chip_blur(mtm, CHIP_H / 2.0);
        let title = label(mtm, "", 11.5, unsafe { NSFontWeightMedium });
        title.setTextColor(Some(&color));
        let count = label(mtm, "0", 11.0, unsafe { NSFontWeightMedium });
        let _ = &color; count.setTextColor(Some(&NSColor::secondaryLabelColor()));
        chip.addSubview(&title);
        chip.addSubview(&count);
        Self {
            view,
            tint,
            chip,
            chip_glass,
            title,
            count,
            highlighted: Cell::new(false),
            middle: Cell::new(0.0),
        }
    }

    /// Sizes the chip to its title and count, centred on `centre_x` (the
    /// column's middle, the cards' centre line), its top at `y`.
    fn layout_chip(&self, centre_x: f64, y: f64) {
        let (tw, cw) = (
            self.title.fittingSize().width.ceil(),
            self.count.fittingSize().width.ceil(),
        );
        let (pad, gap, text_h) = (CHIP_PAD, CHIP_GAP, 14.0);
        let frame = chip_frame(centre_x, y, tw, cw);
        self.chip.setFrame(frame);
        self.chip_glass.setFrame(frame);
        let y = ((CHIP_H - text_h) / 2.0).round();
        self.title
            .setFrame(NSRect::new(NSPoint::new(pad, y), NSSize::new(tw, text_h)));
        self.count.setFrame(NSRect::new(
            NSPoint::new(pad + tw + gap, y),
            NSSize::new(cw, text_h),
        ));
    }
}

/// Seconds the pane's toolbar buttons take to come in from a blur.
const BUTTON_REVEAL_SECS: f64 = 0.25;
/// The blur they start from, in points.
const BUTTON_REVEAL_BLUR: f64 = 6.0;

/// The pane's toolbar buttons (the bar's glass platters right of `edge`, in
/// window points) fade in out of a blur, as Radian's do when its pane opens.
/// Only their layers animate: the items themselves are already in place.
fn reveal_pane_buttons(window: &NSWindow, edge: f64) {
    use objc2_quartz_core::{CABasicAnimation, CAMediaTiming, CAMediaTimingFunction};
    // The bar's own bubbles, and our hand-placed ones (plain views in it).
    fn platters(v: &NSView, in_bar: bool, out: &mut Vec<Retained<NSView>>) {
        let name = v.class().name().to_str().unwrap_or("");
        if name.contains("ToolbarPlatter") || (in_bar && name.contains("FlippedView")) {
            out.push(objc2::Message::retain(v));
            return;
        }
        let in_bar = in_bar || name.contains("NSToolbarView");
        for s in v.subviews().iter() {
            platters(&s, in_bar, out);
        }
    }
    let Some(frame) = window.contentView().and_then(|c| unsafe { c.superview() }) else { return };
    let mut found = Vec::new();
    platters(&frame, false, &mut found);
    for v in found {
        let r = v.convertRect_toView(v.bounds(), None);
        if std::env::var_os("YATT_TBDBG").is_some() {
            eprintln!("platter edge={edge:.1} x={:.1} w={:.1} y={:.1} h={:.1} subs={}", r.origin.x, r.size.width, r.origin.y, r.size.height, v.subviews().len());
            for s in v.subviews().iter() { for t in s.subviews().iter() { let q = t.convertRect_toView(t.bounds(), None); eprintln!("   {} x={:.1} w={:.1} y={:.1}", t.class().name().to_str().unwrap_or("?"), q.origin.x, q.size.width, q.origin.y); } }
        }
        if r.origin.x < edge - 1.0 || v.isHidden() {
            continue;
        }
        v.setWantsLayer(true);
        v.setLayerUsesCoreImageFilters(true);
        let Some(layer) = v.layer() else { continue };
        let Some(blur) = crate::style::gaussian(0.0) else { continue };
        unsafe { blur.setValue_forKey(Some(ns_string!("reveal")), ns_string!("name")) };
        let blur: Retained<AnyObject> = Retained::into_super(Retained::into_super(blur));
        unsafe { layer.setFilters(Some(&objc2_foundation::NSArray::from_retained_slice(&[blur]))) };
        let ease = CAMediaTimingFunction::functionWithControlPoints(0.2, 0.0, 0.0, 1.0);
        let anim = |key: &NSString, from: f64, to: f64| {
            let a = CABasicAnimation::animationWithKeyPath(Some(key));
            unsafe {
                a.setFromValue(Some(&objc2_foundation::NSNumber::new_f64(from)));
                a.setToValue(Some(&objc2_foundation::NSNumber::new_f64(to)));
            }
            a.setDuration(BUTTON_REVEAL_SECS);
            a.setTimingFunction(Some(&ease));
            a
        };
        layer.addAnimation_forKey(&anim(ns_string!("opacity"), 0.0, 1.0), Some(ns_string!("revealFade")));
        layer.addAnimation_forKey(&anim(ns_string!("filters.reveal.inputRadius"), BUTTON_REVEAL_BLUR, 0.0), Some(ns_string!("revealBlur")));
    }
}

/// Height of the pane's soft-edge accessories, in points.
const SOFT_EDGE_H: f64 = 1.0;

/// Adds a top and a bottom accessory to `item` whose preferred scroll edge
/// effect is the system's soft style: the notes scrolling under them blur
/// and fade natively. Does nothing where the system lacks the API.
fn soft_edge_accessories(mtm: MainThreadMarker, item: &objc2_app_kit::NSSplitViewItem) {
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2::{msg_send, sel};
    let (Some(acc_cls), Some(style_cls)) = (
        AnyClass::get(c"NSSplitViewItemAccessoryViewController"),
        AnyClass::get(c"NSScrollEdgeEffectStyle"),
    ) else {
        return;
    };
    let responds: bool = unsafe { msg_send![item, respondsToSelector: sel!(addBottomAlignedAccessoryViewController:)] };
    if !responds {
        return;
    }
    let soft: Option<Retained<AnyObject>> = unsafe { msg_send![style_cls, softStyle] };
    let Some(soft) = soft else { return };
    for bottom in [false, true] {
        unsafe {
            let acc: Retained<AnyObject> = msg_send![acc_cls, new];
            let view = NSView::new(mtm);
            view.setFrame(NSRect::new(NSPoint::ZERO, NSSize::new(10.0, SOFT_EDGE_H)));
            let _: () = msg_send![&*acc, setView: &*view];
            let _: () = msg_send![&*acc, setAutomaticallyAppliesContentInsets: false];
            let can: bool = msg_send![&*acc, respondsToSelector: sel!(setPreferredScrollEdgeEffectStyle:)];
            if can {
                let _: () = msg_send![&*acc, setPreferredScrollEdgeEffectStyle: &*soft];
            }
            if bottom {
                let _: () = msg_send![item, addBottomAlignedAccessoryViewController: &*acc];
            } else {
                let _: () = msg_send![item, addTopAlignedAccessoryViewController: &*acc];
            }
        }
    }
}

/// A titlebar accessory with the system's soft scroll edge: what scrolls
/// under the toolbar blurs into it softly, not under a hard cut.
pub(crate) fn soft_titlebar(mtm: MainThreadMarker, window: &NSWindow) {
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2::{msg_send, sel};
    let Some(style_cls) = AnyClass::get(c"NSScrollEdgeEffectStyle") else { return };
    let soft: Option<Retained<AnyObject>> = unsafe { msg_send![style_cls, softStyle] };
    let Some(soft) = soft else { return };
    let acc = objc2_app_kit::NSTitlebarAccessoryViewController::new(mtm);
    let view = NSView::new(mtm);
    view.setFrame(NSRect::new(NSPoint::ZERO, NSSize::new(10.0, 0.0)));
    acc.setView(&view);
    acc.setLayoutAttribute(objc2_app_kit::NSLayoutAttribute::Bottom);
    unsafe {
        let can: bool = msg_send![&*acc, respondsToSelector: sel!(setPreferredScrollEdgeEffectStyle:)];
        if can {
            let _: () = msg_send![&*acc, setPreferredScrollEdgeEffectStyle: &*soft];
        }
    }
    window.addTitlebarAccessoryViewController(&acc);
}

// ---- helpers ----

/// The user's picture from `avatar.png` beside the database, as a 36 pt disc,
/// the picture edge to edge, with a soft light glow inside its edge (as Siri
/// lights a screen's rim) and a fine bright line on the edge itself.
fn avatar() -> Option<Retained<NSImage>> {
    let home = std::env::var_os("HOME")?;
    let path = std::path::Path::new(&home).join("Library/Application Support/yatt/avatar.png");
    let source = NSImage::initWithContentsOfFile(<NSImage as objc2::AnyThread>::alloc(), &NSString::from_str(path.to_str()?))?;
    let size = NSSize::new(36.0, 36.0);
    let block = block2::RcBlock::new(move |rect: NSRect| -> objc2::runtime::Bool {
        use objc2_app_kit::{NSBezierPath, NSGradient, NSGradientDrawingOptions, NSGraphicsContext};
        let disc = NSBezierPath::bezierPathWithOvalInRect(rect);
        NSGraphicsContext::saveGraphicsState_class();
        disc.addClip();
        source.drawInRect(rect);
        // The glow: clear through the middle, rising to light at the rim.
        let alphas = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.06, 0.22, 0.5];
        let colors: Vec<Retained<NSColor>> = alphas.iter().map(|a| NSColor::colorWithWhite_alpha(1.0, *a)).collect();
        let colors = objc2_foundation::NSArray::from_retained_slice(&colors);
        if let Some(g) = NSGradient::initWithColors(<NSGradient as objc2::AnyThread>::alloc(), &colors) {
            let c = NSPoint::new(rect.origin.x + rect.size.width / 2.0, rect.origin.y + rect.size.height / 2.0);
            g.drawFromCenter_radius_toCenter_radius_options(c, 0.0, c, rect.size.width / 2.0, NSGradientDrawingOptions::empty());
        }
        NSGraphicsContext::restoreGraphicsState_class();
        // The edge line.
        NSColor::colorWithWhite_alpha(1.0, 0.4).setStroke();
        let d = 0.25;
        let edge = NSBezierPath::bezierPathWithOvalInRect(NSRect::new(
            NSPoint::new(rect.origin.x + d, rect.origin.y + d),
            NSSize::new(rect.size.width - 2.0 * d, rect.size.height - 2.0 * d),
        ));
        edge.setLineWidth(0.5);
        edge.stroke();
        objc2::runtime::Bool::YES
    });
    let image = NSImage::imageWithSize_flipped_drawingHandler(size, false, &block);
    image.setTemplate(false);
    Some(image)
}


/// The toolbar's material and hairline for a list scrolled `up` points under
/// it: none at the top (or rubber-banding past it), all of it by
/// [`BAR_FADE_IN`], in proportion between, so it never switches.
#[allow(dead_code)]
fn bar_alpha(up: f64) -> f64 {
    (up / BAR_FADE_IN).clamp(0.0, 1.0)
}

/// A column chip's frame for a title `tw` and a count `cw` wide: [`CHIP_H`]
/// tall, [`CHIP_PAD`] at the ends, [`CHIP_GAP`] between, centred on `centre_x`.
fn chip_frame(centre_x: f64, y: f64, tw: f64, cw: f64) -> NSRect {
    let w = CHIP_PAD + tw + CHIP_GAP + cw + CHIP_PAD;
    NSRect::new(
        NSPoint::new((centre_x - w / 2.0).round(), y),
        NSSize::new(w, CHIP_H),
    )
}

/// An SF Symbol by name.
/// How far the toolbar digits sit below their box's geometric centre line.
const DIGITS_DROP: f64 = 1.5;

pub(crate) fn symbol(name: &str, description: &str) -> Option<Retained<NSImage>> {
    NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str(name),
        Some(&NSString::from_str(description)),
    )
}

/// A symbol drawn in 60% white, as the design's glass buttons have it.
/// A symbol in the bar's ink, at the bar's large scale if `large`.
pub(crate) fn ink_symbol(name: &str, description: &str, large: bool) -> Option<Retained<NSImage>> {
    let colors = objc2_foundation::NSArray::from_retained_slice(&[crate::style::control_ink()]);
    let mut config = objc2_app_kit::NSImageSymbolConfiguration::configurationWithPaletteColors(&colors);
    if large {
        config = config.configurationByApplyingConfiguration(&objc2_app_kit::NSImageSymbolConfiguration::configurationWithScale(objc2_app_kit::NSImageSymbolScale::Large));
    }
    symbol(name, description)?.imageWithSymbolConfiguration(&config)
}

fn dump_tree(v: &NSView, d: usize) {
    let f = v.frame();
    eprintln!("tree {}{} {:?} hidden={} alpha={:.2}", "  ".repeat(d), v.class().name().to_string_lossy(), (f.origin.x, f.origin.y, f.size.width, f.size.height), v.isHidden(), v.alphaValue());
    for s in v.subviews().iter() { dump_tree(&s, d + 1); }
}

fn ink_search_buttons(v: &NSView) {
    let name = v.class().name().to_string_lossy().to_string();
    if std::env::var_os("YATT_DUMP").is_some() && name.contains("SearchToolbarItemView") { dump_tree(v, 0); }
    // The magnifier is drawn white by SwiftUI inside AppKit's search field;
    // at the ink's alpha it reads as the bar's other symbols.
    if name.contains("SearchFieldAccessoryButton") {
        v.setAlphaValue(0.72);
    }
    // Folded, the item is a glass button of its own (the field hidden): its
    // symbol takes the ink as a tint.
    if name.contains("SearchToolbarItemView") {
        for c in v.subviews().iter() {
            if let Some(b) = c.downcast_ref::<objc2_app_kit::NSButton>() {
                b.setContentTintColor(Some(&crate::style::control_ink()));
                let mine = b.image().is_some_and(|i| i.accessibilityDescription().is_some_and(|d| d.to_string() == "Поиск·"));
                if !mine {
                    if let Some(img) = dim_symbol("magnifyingglass", "Поиск·") {
                        b.setImage(Some(&img));
                    }
                }
                if std::env::var_os("YATT_DUMP").is_some() { eprintln!("compact img template={:?}", b.image().map(|i| i.isTemplate())); }
            }
        }
    }
    for s in v.subviews().iter() { ink_search_buttons(&s); }
}

pub(crate) fn dim_symbol(name: &str, description: &str) -> Option<Retained<NSImage>> {
    let colors = objc2_foundation::NSArray::from_retained_slice(&[crate::style::control_ink()]);
    let config = objc2_app_kit::NSImageSymbolConfiguration::configurationWithPaletteColors(&colors);
    symbol(name, description)?.imageWithSymbolConfiguration(&config)
}

/// The main button's icon and tooltip: a red tomato to start a pomodoro, pause
/// while running, play to resume.
fn primary_icon(t: &TimerSnap) -> (Option<Retained<NSImage>>, &'static str) {
    if t.running {
        (symbol("pause.fill", "Пауза"), "Пауза")
    } else if t.can_start_stopwatch {
        (Some(tomato()), "Помидор")
    } else {
        (symbol("play.fill", "Продолжить"), "Продолжить")
    }
}

/// A small red tomato with a green stem, drawn from the emoji in full colour
/// (not a template image, so the toolbar keeps its colours).
fn tomato() -> Retained<NSImage> {
    thread_local! {
        static TOMATO: Retained<NSImage> = {
            let size = NSSize::new(18.0, 18.0);
            let block = block2::RcBlock::new(move |rect: NSRect| -> objc2::runtime::Bool {
                let font = NSFont::systemFontOfSize(14.0);
                let attrs = objc2_foundation::NSDictionary::from_retained_objects(
                    &[unsafe { objc2_app_kit::NSFontAttributeName }],
                    &[Retained::into_super(Retained::into_super(font))],
                );
                let text = ns_string!("🍅");
                let fit = unsafe { text.sizeWithAttributes(Some(&attrs)) };
                let at = NSPoint::new(
                    rect.origin.x + (rect.size.width - fit.width) / 2.0,
                    rect.origin.y + (rect.size.height - fit.height) / 2.0,
                );
                unsafe { text.drawAtPoint_withAttributes(at, Some(&attrs)) };
                objc2::runtime::Bool::YES
            });
            let image = NSImage::imageWithSize_flipped_drawingHandler(size, false, &block);
            image.setTemplate(false);
            image
        };
    }
    TOMATO.with(|t| t.clone())
}

/// The clock's digits: SF Rounded, medium, tabular, with case-sensitive forms
/// on. Each character is a label of its own, so the font never sees the colon
/// between figures and would leave it low, at lowercase height; the
/// case-sensitive colon sits on the figures' middle.
fn clock_font(size: f64) -> Retained<NSFont> {
    use objc2_app_kit::{
        NSFontDescriptorAttributeName, NSFontFeatureSelectorIdentifierKey,
        NSFontFeatureSettingsAttribute, NSFontFeatureTypeIdentifierKey,
    };
    let base = NSFont::monospacedDigitSystemFontOfSize_weight(size, unsafe { NSFontWeightMedium });
    let Some(rounded) = base
        .fontDescriptor()
        .fontDescriptorWithDesign(unsafe { objc2_app_kit::NSFontDescriptorSystemDesignRounded })
    else {
        return base;
    };
    // kCaseSensitiveLayoutType (33), kCaseSensitiveLayoutOnSelector (0).
    let feature = objc2_foundation::NSDictionary::<
        objc2_app_kit::NSFontDescriptorFeatureKey,
        AnyObject,
    >::from_retained_objects(
        &[unsafe { NSFontFeatureTypeIdentifierKey }, unsafe {
            NSFontFeatureSelectorIdentifierKey
        }],
        &[
            Retained::into_super(Retained::into_super(Retained::into_super(
                NSNumber::new_i64(33),
            ))),
            Retained::into_super(Retained::into_super(Retained::into_super(
                NSNumber::new_i64(0),
            ))),
        ],
    );
    let mut settings: Vec<Retained<AnyObject>> = unsafe {
        rounded
            .objectForKey(NSFontFeatureSettingsAttribute)
            .and_then(|v| v.downcast::<NSArray>().ok())
            .map(|a| a.to_vec())
            .unwrap_or_default()
    };
    settings.push(Retained::into_super(Retained::into_super(feature)));
    let attrs = objc2_foundation::NSDictionary::<NSFontDescriptorAttributeName, AnyObject>::from_retained_objects(
        &[unsafe { NSFontFeatureSettingsAttribute }],
        &[Retained::into_super(Retained::into_super(
            NSArray::from_retained_slice(&settings),
        ))],
    );
    let desc = unsafe { rounded.fontDescriptorByAddingAttributes(&attrs) };
    NSFont::fontWithDescriptor_size(&desc, size).unwrap_or(base)
}

fn label(mtm: MainThreadMarker, text: &str, size: f64, weight: f64) -> Retained<NSTextField> {
    let l = NSTextField::labelWithString(&NSString::from_str(text), mtm);
    l.setFont(Some(&NSFont::systemFontOfSize_weight(size, weight)));
    l
}

fn timing() -> Retained<CAMediaTimingFunction> {
    let [a, b, c, d] = motion::SPRING_CURVE;
    CAMediaTimingFunction::functionWithControlPoints(a, b, c, d)
}

/// Runs `changes` inside an animation group (or right away when `animated` is false).
pub(crate) fn animate(animated: bool, secs: f64, changes: impl Fn()) {
    if !animated {
        changes();
        return;
    }
    // The changes block runs before runAnimationGroup returns, so it may borrow.
    let changes = &changes;
    let block = StackBlock::new(move |ctx: NonNull<NSAnimationContext>| {
        let ctx = unsafe { ctx.as_ref() };
        ctx.setDuration(secs);
        ctx.setTimingFunction(Some(&timing()));
        ctx.setAllowsImplicitAnimation(true);
        changes();
    });
    NSAnimationContext::runAnimationGroup(&block);
}

pub(crate) fn animate_with_completion(secs: f64, changes: impl Fn(), done: impl Fn() + 'static) {
    let changes = &changes;
    let block = StackBlock::new(move |ctx: NonNull<NSAnimationContext>| {
        let ctx = unsafe { ctx.as_ref() };
        ctx.setDuration(secs);
        ctx.setTimingFunction(Some(&timing()));
        changes();
    });
    let done = RcBlock::new(done);
    NSAnimationContext::runAnimationGroup_completionHandler(&block, Some(&done));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_shows_its_material_only_as_lists_go_under_it() {
        assert_eq!(bar_alpha(0.0), 0.0);
        // Rubber-banding past the top.
        assert_eq!(bar_alpha(-30.0), 0.0);
        assert!((bar_alpha(BAR_FADE_IN / 2.0) - 0.5).abs() < 1e-9);
        assert_eq!(bar_alpha(BAR_FADE_IN), 1.0);
        assert_eq!(bar_alpha(400.0), 1.0);
        // Continuous: no step anywhere.
        let mut last = 0.0;
        for k in 0..=200 {
            let a = bar_alpha(k as f64 * 0.1);
            assert!(a - last <= 0.1 / BAR_FADE_IN + 1e-9);
            last = a;
        }
    }

    #[test]
    fn a_chip_is_snug_and_centred_on_its_column() {
        let f = chip_frame(300.0, 44.0, 50.0, 8.0);
        assert_eq!(f.size.height, CHIP_H);
        assert_eq!(f.size.width, CHIP_PAD + 50.0 + CHIP_GAP + 8.0 + CHIP_PAD);
        assert!((f.origin.x + f.size.width / 2.0 - 300.0).abs() <= 0.5);
        assert_eq!(f.origin.y, 44.0);
        const { assert!(CHIP_H <= 16.0 && CHIP_PAD <= 6.0 && CHIP_GAP <= 3.0) };
    }
}

fn load_grouping() -> crate::board::Grouping {
    use crate::board::Grouping;
    // `YATT_GROUPING=tag|color`: a grouping whatever was saved (for the demo).
    match std::env::var("YATT_GROUPING").as_deref() {
        Ok("tag") => return Grouping::Tag,
        Ok("color") => return Grouping::Color,
        _ => {}
    }
    match objc2_foundation::NSUserDefaults::standardUserDefaults()
        .integerForKey(&NSString::from_str(GROUPING_KEY))
    {
        1 => Grouping::Tag,
        2 => Grouping::Color,
        _ => Grouping::None,
    }
}

fn save_grouping(g: crate::board::Grouping) {
    use crate::board::Grouping;
    let v = match g {
        Grouping::None => 0,
        Grouping::Tag => 1,
        Grouping::Color => 2,
    };
    objc2_foundation::NSUserDefaults::standardUserDefaults()
        .setInteger_forKey(v, &NSString::from_str(GROUPING_KEY));
}


/// The pane in its clipping host: as wide as the host, or `full` while it
/// slides, anchored to the host's left edge.
fn lay_out_pane(host: &NSView, panel: &NSView, full: f64) {
    if unsafe { panel.superview() }.is_none_or(|s| !std::ptr::eq(&*s, host)) {
        return;
    }
    let b = host.bounds();
    let w = b.size.width.max(full);
    let f = NSRect::new(NSPoint::ZERO, NSSize::new(w, b.size.height));
    if panel.frame() != f {
        panel.setFrame(f);
    }
}

thread_local! {
    /// Development aid: the mouse counts as held (synthetic drags).
    static DEBUG_HELD: Cell<bool> = const { Cell::new(false) };
}

/// Gives `to` the make of `from`: style, corners, tint and the system's own
/// variant and appearance (private, so each is asked for first).
pub(crate) fn copy_glass_make(from: &objc2_app_kit::NSGlassEffectView, to: &objc2_app_kit::NSGlassEffectView) {
    use objc2::runtime::{AnyObject, Sel};
    to.setStyle(from.style());
    to.setTintColor(from.tintColor().as_deref());
    let responds = |o: &AnyObject, s: Sel| -> bool { unsafe { objc2::msg_send![o, respondsToSelector: s] } };
    unsafe {
        let (f, t): (&AnyObject, &AnyObject) = (from.as_ref(), to.as_ref());
        if responds(f, sel!(_variant)) && responds(t, sel!(set_variant:)) {
            let v: isize = objc2::msg_send![f, _variant];
            let _: () = objc2::msg_send![t, set_variant: v];
        }
        if responds(f, sel!(_subvariant)) && responds(t, sel!(set_subvariant:)) {
            let v: Option<Retained<AnyObject>> = objc2::msg_send![f, _subvariant];
            let _: () = objc2::msg_send![t, set_subvariant: v.as_deref()];
        }
        if responds(f, sel!(_adaptiveAppearance)) && responds(t, sel!(set_adaptiveAppearance:)) {
            let v: isize = objc2::msg_send![f, _adaptiveAppearance];
            let _: () = objc2::msg_send![t, set_adaptiveAppearance: v];
        }
    }
}


/// The child window that carries the cards' overlay above everything in `parent`:
/// clear, without a shadow, letting every click through to the window under it.
fn overlay_host(mtm: MainThreadMarker, parent: &NSWindow) -> Retained<NSWindow> {
    thread_local! {
        static HOST: std::cell::OnceCell<Retained<NSWindow>> = const { std::cell::OnceCell::new() };
    }
    HOST.with(|h| {
        h.get_or_init(|| {
            let w = unsafe {
                NSWindow::initWithContentRect_styleMask_backing_defer(
                    NSWindow::alloc(mtm),
                    parent.frame(),
                    objc2_app_kit::NSWindowStyleMask::Borderless,
                    objc2_app_kit::NSBackingStoreType::Buffered,
                    false,
                )
            };
            unsafe { w.setReleasedWhenClosed(false) };
            w.setOpaque(false);
            w.setBackgroundColor(Some(&NSColor::clearColor()));
            w.setHasShadow(false);
            w.setIgnoresMouseEvents(true);
            if let Some(c) = w.contentView() {
                c.setWantsLayer(true);
            }
            unsafe { parent.addChildWindow_ordered(&w, objc2_app_kit::NSWindowOrderingMode::Above) };
            w
        })
        .clone()
    })
}


/// The plate's outside stroke: a hard shadow `HAIR` wider than the plate on
/// every side, on the plate's own corner, from its bounds now.
fn plate_rim_path(plate: &NSView) {
    let Some(l) = plate.layer() else { return };
    let Some(st) = plate_stroke(&l) else { return };
    let r = plate.bounds();
    // The split view item's wrapper clips to its bounds: the stroke lies
    // outside them, so it must let it show (the window still cuts it off).
    if let Some(w) = unsafe { plate.superview() } {
        if w.class().name().to_string_lossy().contains("SplitViewItemViewWrapper") && w.clipsToBounds() {
            w.setClipsToBounds(false);
        }
    }
    crate::motion::quietly(|| {
        st.setFrame(NSRect::new(
            NSPoint::new(r.origin.x - HAIR, r.origin.y - HAIR),
            NSSize::new(r.size.width + 2.0 * HAIR, r.size.height + 2.0 * HAIR),
        ));
        crate::style::round(&st, 16.0 + HAIR);
    });
}

/// The plate's outside stroke layer (a sublayer of its own layer).
fn plate_stroke(l: &objc2_quartz_core::CALayer) -> Option<Retained<objc2_quartz_core::CALayer>> {
    unsafe { l.sublayers() }?.iter().find(|s| s.name().is_some_and(|n| n.to_string() == "yatt.plateStroke"))
}
