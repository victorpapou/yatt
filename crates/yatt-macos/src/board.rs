//! The cards, laid out and moved on springs ([`crate::cardmotion`]) stepped by a
//! display-rate timer while anything moves.
//!
//! - Each column is a plain list by default in its own native scroll view (rubber
//!   band, momentum, scroller), the cards in its document view. A header button
//!   collapses the board into stacks like the reference clip
//!   (docs/reference/card-motion.md): the top card shows its text, the next
//!   ones peek out below it as slivers. A click fans the stack out into a
//!   rosette whose spread grows with the count; the card under the pointer lifts.
//!   Dragging the folded stack takes it whole.
//! - Every card is tinted glass: a blur of what is behind, the card's colour over
//!   it, a 1 px dark edge shadow (no stroke) and a soft white glow.
//! - Click opens a card, ⌘-click toggles it in the selection, ⇧-click selects a
//!   range within the column.
//! - Dragging one card is a plain drag: it follows the pointer and the list makes
//!   room. Dragging a selection blurs the pressed card's content and writes the
//!   target column and the count on it; the other selected cards follow right
//!   under it on stiff springs, almost at once.
//! - A two-finger swipe across a card drags it (or the selection) the same way;
//!   a vertical swipe scrolls the column.
//!
//! The canvas takes all pointer input and hit-tests the cards itself, handing
//! scroll gestures on to the column's scroll view. Stacks and fans sit on the canvas
//! (a fan is wider than its column). A card that changes home (dragged, moved to
//! another column, or switching between list and stack) rides the overlay above
//! everything and lands in its new home once it comes to rest, so it is never
//! clipped on the way.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::ptr::NonNull;
use std::rc::Rc;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAnimatablePropertyContainer, NSAutoresizingMaskOptions, NSCursor, NSEvent, NSFont,
    NSFontWeightMedium, NSLineBreakMode, NSScrollElasticity, NSScrollView, NSScrollerStyle,
    NSTextAlignment, NSTextField, NSView, NSViewBoundsDidChangeNotification,
    NSImageView,
    NSViewLayerContentsRedrawPolicy, NSWindowOrderingMode,
};
use objc2_core_image::CIFilter;
use objc2_foundation::{
    NSArray, NSNotification, NSNotificationCenter, NSPoint, NSRect, NSSize, NSString, NSTimer,
};
use objc2_quartz_core::CACurrentMediaTime;
use yatt_core::{Status, TaskId};

use crate::classes::{
    CanvasMsg, CanvasView, Fill, FillView, FlippedView, OverlayView, Scroll, Touch,
};
use crate::model::{COLS, CardSnap, ColumnSnap, UiEvent, format_duration, moves_into};
use crate::motion;
use crate::cardmotion::{self, Body};
use crate::style::{self, CARD_H, CARD_W};
use crate::window::{Sink, animate};

/// Pixels the pointer (or fingers) must travel before a press becomes a drag.
const DRAG_THRESHOLD: f64 = 4.0;
/// How far beyond a column's visible area list rows stay drawn, in screens:
/// enough that a fast scroll never shows an empty slot, few enough glass views.
const ROW_OVERSCAN: f64 = 0.5;
/// The longest a landing group keeps its flight order, in case a card never
/// comes to rest.
const LANDING_MAX_SECS: f64 = 2.0;
/// The new-task field's text inset from the capsule's left edge.
const FIELD_TEXT_X: f64 = 20.0;
/// Content blur on a lifted card, in points.
const LIFT_BLUR: f64 = 5.0;
/// List layout: first slot's top below the toolbar (and the column chips, which
/// float over the cards), and the gap between cards.
const LIST_TOP: f64 = 56.0;
/// The overlay's layer z on the board: under the bottom fade (20) and the
/// new-task capsule (30), over them while a card grows out of the capsule.
pub const OVERLAY_Z: f64 = 10.0;
const OVERLAY_Z_LIFTED: f64 = 40.0;
const LIST_GAP: f64 = 8.0;
/// Room left under the last card for the new-task field floating over the board.
const LIST_BOTTOM: f64 = 96.0;
/// What the new-task capsule takes at the board's bottom (with its gap): a
/// stack centres in the column above it.
const CAPSULE_ROOM: f64 = 76.0;
/// Dragging this close to the top or bottom edge scrolls the column.
const AUTOSCROLL_EDGE: f64 = 56.0;
const AUTOSCROLL_SPEED: f64 = 700.0;

/// Synthetic pointer input for demos, in canvas coordinates.
#[derive(Debug, Clone, Copy)]
pub enum DemoPointer {
    Down {
        at: (f64, f64),
        shift: bool,
        cmd: bool,
    },
    Drag((f64, f64)),
    Up((f64, f64)),
    Hover(Option<(f64, f64)>),
}

/// Told how far a list has scrolled (points).
pub type ScrollHandler = Box<dyn Fn(f64)>;

/// One column's horizontal extent on the canvas.
#[derive(Clone, Copy, Default)]
pub struct ColumnGeom {
    pub x: f64,
    pub w: f64,
}

/// Which view a card's view sits in; its body is in that view's coordinates (the
/// overlay's are the canvas's).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
enum Space {
    Canvas,
    Doc(usize),
    Overlay,
}

/// A column's native scroll view and the document view its list cards live in.
struct Column {
    scroll: Retained<NSScrollView>,
    doc: Retained<FlippedView>,
    /// The group titles over the cards, while the board is grouped.
    heads: RefCell<Vec<Head>>,
}

/// A group's title strip: the full width of its column, a row of its own. Bare at
/// rest; a blurred band with a hairline under it while it holds under the toolbar.
struct Head {
    backing: Retained<FlippedView>,
    strip: Retained<FlippedView>,
    material: Retained<NSView>,
    line: Retained<FillView>,
    /// The column's drag tint over the backing, so the header is not a hole in it.
    tint: Retained<FillView>,
    label: Retained<objc2_app_kit::NSTextField>,
    /// The column's symbol before its name (the first title only).
    icon: Retained<objc2_app_kit::NSImageView>,
}

/// How the cards of each column are grouped.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Grouping {
    #[default]
    None,
    Tag,
    Color,
}

/// A symbol for each column's name: backlog, in progress, review, done.
const COLUMN_SYMBOLS: [&str; 4] = ["tray", "hammer", "eyes", "checkmark.seal"];

/// The height of a group's title row in a list.
const HEAD_H: f64 = 36.0;
/// How far under the toolbar's bottom edge a sticky group title holds: none, flush.
const CHIP_STICK: f64 = 0.0;

/// Names of the card colours, by palette index.
pub(crate) const HUE_NAMES: [&str; 15] = [
    "Синий",
    "Коралловый",
    "Фиолетовый",
    "Жёлтый",
    "Зелёный",
    "Белый",
    "Коралловый",
    "Оранжевый",
    "Оранжевый",
    "Зелёный",
    "Зелёный",
    "Синий",
    "Оранжевый",
    "Фиолетовый",
    "Фиолетовый",
]; 





#[derive(Clone, PartialEq)]
enum Look {
    Solid,
    /// Leading a dragged group: content blurred, the target column written on it
    /// and, under it, how many cards are coming along.
    Lifted {
        column: String,
        count: usize,
    },
}

struct Card {
    /// Height: the card hugs its cover and title.
    h: f64,
    cover: Retained<NSView>,
    cover_path: Option<std::path::PathBuf>,
    view: Retained<FlippedView>,
    face: Retained<FillView>,
    content: Retained<FlippedView>,
    icon: Retained<NSView>,
    /// The checkbox that takes the glyph's place under the pointer.
    check: Retained<FlippedView>,
    check_box: crate::notes::BoxLayer,
    /// The system checkmark over the filled tile (the drawn tick is off).
    check_img: Retained<NSImageView>,
    hovered: bool,
    time: Retained<NSTextField>,
    title: Retained<NSTextField>,
    /// The tags the meta line shows (it is redrawn in a new colour with them).
    dots: Retained<objc2_app_kit::NSImageView>,
    tag_names: Vec<String>,
    /// What the title and dots were last fitted for.
    title_key: (String, Vec<String>, usize),
    label: Retained<NSTextField>,
    /// "3 задачи" under the label while leading a group drag.
    count: Retained<NSTextField>,
    hue: usize,
    glyph: &'static str,
    tracking: bool,
    selected: bool,
    body: Body,
    look: Look,
    z: f64,
    removing: bool,
    /// Where the view is now, and where it belongs once it comes to rest.
    space: Space,
    home: Space,
    /// Flying in from the new-task field.
    flying: bool,
    /// Drawn scale about the centre, easing towards `target_scale`.
    scale: f64,
    target_scale: f64,
    /// Text hidden: behind the top card of a stack.
    muted: bool,
    /// Riding under the lead of a group drag: no squash and stretch.
    light: bool,
    /// Carried: its lift shadow shows.
    lifted: bool,
    /// The view's opacity as a stack sets it, and the share of its text that
    /// shows; set only when they change, so other fades are left alone.
    fade: f64,
    text: f64,
    /// The blur and the tint, sized to the card by hand while it grows.
    parts: [Retained<NSView>; 2],
    /// Growing from the new-task capsule: progress 0…1 and the capsule's size.
    grow: Option<(f64, NSSize)>,
    /// Faded out and out of the render tree; shared with the fade's completion.
    parked: Rc<Cell<bool>>,
    /// A list row far outside its column's visible area: hidden at once, no
    /// fade, until it scrolls near.
    culled: bool,
    /// The geometry last applied to the view; a card at rest is not touched again.
    placed: Cell<[f64; 8]>,
    /// The size the edge layers were last laid out for.
    shadow_size: Cell<(f64, f64)>,
    /// The scale the corners were last cut for.
    corner_scale: Cell<f64>,
    edges: style::Edges,
}

struct Press {
    id: Option<TaskId>,
    start: NSPoint,
    /// No modifiers: a click opens the card (or fans its stack).
    plain: bool,
    clicks: isize,
    /// Pressed on a card's checkbox: it ticks on release inside it, not on the press.
    check: bool,
}

struct Drag {
    /// Lead first, then the cards that trail it.
    ids: Vec<TaskId>,
    /// More than one card: glass lead and a train of followers.
    group: bool,
    grab: (f64, f64),
    cursor: (f64, f64),
    target: Option<usize>,
    /// Where the cards go in the target column, counted without them.
    index: usize,
}

/// A dropped group on its way into its column, all of it at once: it keeps the
/// stacking order it flew in until the last card is down.
struct Landing {
    /// Lead first, in the order they flew.
    ids: Vec<TaskId>,
    start: f64,
}

pub struct Board {
    mtm: MainThreadMarker,
    pub canvas: Retained<CanvasView>,
    /// Above the column headers; dragged cards ride here.
    pub overlay: Retained<OverlayView>,
    /// The canvas's top edge in overlay coordinates.
    overlay_dy: Cell<f64>,
    /// How far the toolbar reaches over the board (it runs under it, blurred).
    top: Cell<f64>,
    sink: Sink,
    cols: [Column; COLS],
    grouping: Cell<Grouping>,
    tint_on: Cell<[bool; COLS]>,
    /// The scroll view round all the columns (they scroll sideways in it).
    outer: RefCell<Option<Retained<NSScrollView>>>,
    /// Per column, per slot: the title of the group that starts there.
    group_starts: RefCell<[Vec<Option<String>>; COLS]>,
    col_titles: RefCell<[String; COLS]>,
    /// Scroll observers of the columns, kept for as long as the board.
    observers: RefCell<Vec<Retained<ProtocolObject<dyn NSObjectProtocol>>>>,
    statuses: [Status; COLS],
    titles: RefCell<[String; COLS]>,
    geom: Cell<[ColumnGeom; COLS]>,
    height: Cell<f64>,
    order: RefCell<[Vec<TaskId>; COLS]>,
    cards: RefCell<HashMap<TaskId, Card>>,
    /// `YATT_DUMP`: the glass's layer tree has been printed once.
    dumped: Cell<bool>,
    started: Cell<f64>,
    /// Selected cards, and the one a ⇧-click range starts from.
    selected: RefCell<HashSet<TaskId>>,
    /// Called when the selection changed (the colour button follows it).
    pub on_selection: RefCell<Option<Box<dyn Fn()>>>,
    last_selection: RefCell<Vec<TaskId>>,
    anchor: Cell<Option<TaskId>>,
    press: RefCell<Option<Press>>,
    drag: RefCell<Option<Drag>>,
    /// The card order last applied to the views, and where each sat.
    stacking: RefCell<Vec<(TaskId, Space)>>,
    /// A card changed parent since the views were last ordered.
    restack_due: Cell<bool>,
    /// A dropped group flying in, one card after another.
    landing: RefCell<Option<Landing>>,
    /// Development aid: stepped by hand at a fixed timestep, for frame-by-frame
    /// comparison with the reference clip.
    manual: Cell<bool>,
    fixed_dt: Cell<Option<f64>>,
    /// The card under the pointer, for the glass highlight in a fanned stack.
    hover: Cell<Option<TaskId>>,
    /// The card standing in for the open task modal, kept invisible.
    hidden: Cell<Option<TaskId>>,
    /// A task just typed into the new-task field: its card starts as the field's
    /// capsule, at this frame (canvas coordinates).
    spawn: Cell<Option<(NSRect, Status)>>,
    timer: RefCell<Option<Retained<NSTimer>>>,
    last_tick: Cell<f64>,
    /// `YATT_PERF`: frame intervals and tick times (seconds) during a drag.
    perf: RefCell<Option<Vec<(f64, f64)>>>,
    /// Tells the window which column to tint while dragging.
    on_target: Box<dyn Fn(Option<usize>)>,
    /// Told how far the furthest-scrolled list has gone up under the toolbar
    /// (points; 0 at the top or rubber-banding past it), on every scroll.
    pub on_scrolled: RefCell<Option<ScrollHandler>>,
}

impl Board {
    pub fn new(
        mtm: MainThreadMarker,
        sink: Sink,
        on_target: impl Fn(Option<usize>) + 'static,
    ) -> Rc<Self> {
        let canvas = CanvasView::new(mtm);
        canvas.setClipsToBounds(true);
        let overlay = OverlayView::new(mtm);
        overlay.setClipsToBounds(false);
        let cols = std::array::from_fn::<_, COLS, _>(|_| {
            let scroll = NSScrollView::new(mtm);
            scroll.setDrawsBackground(false);
            scroll.setHasVerticalScroller(true);
            scroll.setHasHorizontalScroller(false);
            scroll.setAutohidesScrollers(true);
            scroll.setScrollerStyle(NSScrollerStyle::Overlay);
            // Rubber band only when the list is taller than the column.
            scroll.setVerticalScrollElasticity(NSScrollElasticity::Automatic);
            scroll.setHorizontalScrollElasticity(NSScrollElasticity::None);
            scroll.contentView().setDrawsBackground(false);
            // The system keeps the list clear of the toolbar (a top content
            // inset, the scroller starting below it) and softens the edge where
            // the rows go under it.
            scroll.setAutomaticallyAdjustsContentInsets(false);
            let doc = FlippedView::new(mtm, NSRect::ZERO);
            scroll.setDocumentView(Some(&doc));
            // The scroll view's home is a split-view item of the window (see
            // `scroll_view`); the canvas lies over it and forwards the scrolls.
            scroll.setAutoresizingMask(
                NSAutoresizingMaskOptions::ViewWidthSizable
                    | NSAutoresizingMaskOptions::ViewHeightSizable,
            );
            Column {
                scroll,
                doc,
                heads: RefCell::new(Vec::new()),
            }
        });
        let board = Rc::new(Self {
            mtm,
            canvas,
            overlay,
            overlay_dy: Cell::new(0.0),
            top: Cell::new(0.0),
            sink,
            cols,
            grouping: Cell::new(Grouping::None),
            tint_on: Cell::new([false; COLS]),
            outer: RefCell::new(None),
            group_starts: RefCell::new(Default::default()),
            col_titles: RefCell::new(Default::default()),
            observers: RefCell::new(Vec::new()),
            statuses: Status::ALL,
            titles: RefCell::new(Default::default()),
            geom: Cell::new(Default::default()),
            height: Cell::new(0.0),
            order: RefCell::new(Default::default()),
            cards: RefCell::new(HashMap::new()),
            dumped: Cell::new(false),
            started: Cell::new(CACurrentMediaTime()),
            selected: RefCell::new(HashSet::new()),
            on_selection: RefCell::new(None),
            last_selection: RefCell::new(Vec::new()),
            anchor: Cell::new(None),
            press: RefCell::new(None),
            drag: RefCell::new(None),
            hover: Cell::new(None),
            stacking: RefCell::new(Default::default()),
            restack_due: Cell::new(false),
            landing: RefCell::new(None),
            manual: Cell::new(false),
            fixed_dt: Cell::new(None),
            hidden: Cell::new(None),
            spawn: Cell::new(None),
            timer: RefCell::new(None),
            last_tick: Cell::new(0.0),
            perf: RefCell::new(std::env::var_os("YATT_PERF").map(|_| Vec::new())),
            on_target: Box::new(on_target),
            on_scrolled: RefCell::new(None),
        });
        // Scrolling (momentum and rubber band included) shows the rows coming near.
        for (ci, col) in board.cols.iter().enumerate() {
            let clip = col.scroll.contentView();
            clip.setPostsBoundsChangedNotifications(true);
            let weak = Rc::downgrade(&board);
            let block = RcBlock::new(move |_note: NonNull<NSNotification>| {
                if let Some(b) = weak.upgrade() {
                    b.cull_lists();
                    b.report_scroll();
                    // The group titles stick under the column's chip as it scrolls.
                    if ci < COLS {
                        b.place_heads(ci, b.grouping.get() != Grouping::None);
                    }
                }
            });
            let token = unsafe {
                NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                    Some(NSViewBoundsDidChangeNotification),
                    Some(&clip),
                    None,
                    &block,
                )
            };
            board.observers.borrow_mut().push(token);
        }
        let weak = Rc::downgrade(&board);
        *board.canvas.ivars().on_msg.borrow_mut() = Some(Box::new(move |msg| {
            if let Some(b) = weak.upgrade() {
                b.on_msg(msg);
            }
        }));
        board
    }

    /// Column extents, the canvas height, and where the canvas's top is on the overlay.
    /// Puts the overlay (flying and dragged cards) over the capsule while a new
    /// card grows out of it, under the capsule and its fade otherwise.
    fn lift_overlay(&self, over_capsule: bool) {
        if let Some(layer) = self.overlay.layer() {
            let z = if over_capsule {
                OVERLAY_Z_LIFTED
            } else {
                OVERLAY_Z
            };
            if layer.zPosition() != z {
                layer.setZPosition(z);
            }
        }
    }

    /// How far the furthest-scrolled list has gone up (stacks do not scroll),
    /// to whoever listens.
    /// The running timers' times on the cards, nothing else touched (a tick that
    /// only moved the clocks).
    pub fn refresh_timers(&self, columns: &[ColumnSnap; COLS]) {
        let cards = self.cards.borrow();
        for col in columns {
            for snap in &col.cards {
                if let Some(c) = cards.get(&snap.id) {
                    set_card_timer(&c.time, None::<String>);
                }
            }
        }
    }

    pub fn report_scroll(&self) {
        let up = self
            .cols
            .iter().zip(0..)
            .map(|(c, _)| c.scroll.contentView().bounds().origin.y + c.scroll.contentInsets().top)
            .fold(0.0_f64, f64::max);
        if let Some(f) = self.on_scrolled.borrow().as_ref() {
            f(up);
        }
    }

    /// A column's native scroll view, for the window to put into the column's
    /// split-view item.
    /// The board's horizontal scroll view, to pass sideways scrolls to.
    /// The column under a dragged card is tinted; the header's own backing
    /// takes the tint too, in step with the column's.
    pub fn set_head_tint(&self, ci: usize, on: bool) {
        let mut t = self.tint_on.get();
        t[ci] = on;
        self.tint_on.set(t);
        if let Some(h) = self.cols[ci].heads.borrow().first() {
            let tint = h.tint.clone();
            let alpha = if on { 1.0 } else { 0.0 };
            animate(true, motion::COLUMN_TINT_SECS, move || tint.animator().setAlphaValue(alpha));
        }
    }

    pub fn set_outer_scroll(&self, s: Retained<NSScrollView>) {
        *self.outer.borrow_mut() = Some(s);
    }

    pub fn scroll_view(&self, ci: usize) -> &NSScrollView {
        &self.cols[ci].scroll
    }

    /// Where the list starts: below the toolbar and the chips.
    fn list_top(&self) -> f64 {
        LIST_TOP + self.top.get()
    }

    /// Where the first row sits in a list's own (document) coordinates: the
    /// scroll view's automatic top inset already keeps the list below the toolbar,
    /// so only the chips' room is left.
    fn doc_top(&self) -> f64 {
        // Grouped, the first title sits right under the toolbar (its row is the
        // gap); ungrouped, the first card keeps its breathing room.
        // The column's own header is a fixed view above the scroll view (its
        // height is part of the content inset), so no room for it here.
        if self.grouping.get() == Grouping::None {
            20.0
        } else {
            0.0
        }
    }

    /// `top`: how far the toolbar reaches over the board, which runs under it.
    pub fn set_geometry(
        self: &Rc<Self>,
        geom: [ColumnGeom; COLS],
        height: f64,
        overlay_dy: f64,
        top: f64,
    ) {
        self.top.set(top);
        // Lists start under the titlebar and the column's fixed header, so the
        // scroller starts below the header too.
        let top = top + HEAD_H;
        for c in &self.cols {
            let was = c.scroll.contentInsets().top;
            if (was - top).abs() > 0.5 {
                let at_top = c.scroll.contentView().bounds().origin.y <= -was + 0.5;
                c.scroll.setContentInsets(objc2_foundation::NSEdgeInsets { top, left: 0.0, bottom: 0.0, right: 0.0 });
                if at_top {
                    c.scroll.contentView().scrollToPoint(NSPoint::new(0.0, -top));
                    c.scroll.reflectScrolledClipView(&c.scroll.contentView());
                }
            }
        }
        // The bottom of every column's list fades out the way the sidebar's text
        // does (the same mask), on the clip view only so the scroller stays whole.
        for c in &self.cols {
            crate::modal::fade_edges(&c.scroll.contentView(), 0.0);
        }
        self.geom.set(geom);
        self.height.set(height);
        for ci in 0..COLS {
            self.place_heads(ci, self.grouping.get() != Grouping::None);
        }
        self.overlay_dy.set(overlay_dy);
        self.retarget();
        // A resize moves the columns under the cards: put the cards there now
        // instead of letting them spring after.
        let dragged = self.dragged();
        for (id, card) in self.cards.borrow_mut().iter_mut() {
            if !dragged.contains(id) && !card.flying {
                card.body.settle();
                card.apply_frame(overlay_dy);
                if card.space == Space::Overlay {
                    land(card, self);
                }
            }
        }
        self.kick();
    }

    /// Brings cards in line with a snapshot: new ones fade in at their spot (or fly
    /// in from the new-task field), gone ones fade out, the rest spring to their places.
    /// The window turned light or dark: every card in the new colours.
    pub fn restyle(&self) {
        for card in self.cards.borrow_mut().values_mut() {
            card.restyle();
        }
    }

    /// Development aid: scrolls a list column to `y` (document coordinates).
    pub fn demo_scroll_to(&self, ci: usize, y: f64) {
        let scroll = &self.cols[ci].scroll;
        let clip = scroll.contentView();
        // As the user's scroll would be: held within what the clip view allows.
        let want = NSRect::new(NSPoint::new(0.0, y), clip.bounds().size);
        let at = clip.constrainBoundsRect(want).origin;
        eprintln!("scroll: asked {y}, allowed {}", at.y);
        clip.scrollToPoint(at);
        scroll.reflectScrolledClipView(&clip);
    }

    pub fn grouping(&self) -> Grouping {
        self.grouping.get()
    }

    /// Groups the columns' cards (or not) from now on; the caller renders again.
    pub fn set_grouping(&self, g: Grouping) {
        self.grouping.set(g);
    }

    /// The columns with their cards clustered by group, in the order groups first
    /// appear, and the title of the group that starts at each slot.
    fn grouped(&self, columns: &[ColumnSnap; COLS]) -> ([ColumnSnap; COLS], [Vec<Option<String>>; COLS]) {
        let mode = self.grouping.get();
        let mut starts: [Vec<Option<String>>; COLS] = Default::default();
        let out = std::array::from_fn(|ci| {
            let col = &columns[ci];
            if mode == Grouping::None {
                starts[ci] = vec![None; col.cards.len()];
                return col.clone();
            }
            let key = |c: &CardSnap| -> String {
                match mode {
                    Grouping::Tag => c.tags.first().cloned().unwrap_or_else(|| "Без тега".into()),
                    _ => HUE_NAMES[style::hue_of(c.id) % HUE_NAMES.len()].to_string(),
                }
            };
            let mut keys: Vec<String> = Vec::new();
            for c in &col.cards {
                let k = key(c);
                if !keys.contains(&k) {
                    keys.push(k);
                }
            }
            let mut cards = Vec::with_capacity(col.cards.len());
            for k in &keys {
                for (i, c) in col.cards.iter().filter(|c| key(c) == *k).enumerate() {
                    starts[ci].push((i == 0).then(|| k.clone()));
                    cards.push(c.clone());
                }
            }
            ColumnSnap {
                cards,
                ..col.clone()
            }
        });
        (out, starts)
    }

    /// A title strip (blur band, hairline, grey semibold label), hidden.
    fn new_head(&self, parent: &NSView, ci: usize) -> Head {
        let strip = FlippedView::new(self.mtm, NSRect::ZERO);
        strip.setWantsLayer(true);
        let backing = FlippedView::new(self.mtm, NSRect::ZERO);
        backing.setWantsLayer(true);
        style::themed_bg(&backing, style::ground);
        backing.setHidden(true);
        strip.addSubview(&backing);
        let tint = FillView::new(self.mtm, Fill::Tint(ci));
        tint.setAlphaValue(if self.tint_on.get()[ci] { 1.0 } else { 0.0 });
        strip.addSubview(&tint);
        // Finder's header band: the titlebar-toned blur material, square-edged.
        let blur = objc2_app_kit::NSVisualEffectView::new(self.mtm);
        blur.setMaterial(objc2_app_kit::NSVisualEffectMaterial::HeaderView);
        blur.setBlendingMode(objc2_app_kit::NSVisualEffectBlendingMode::WithinWindow);
        blur.setState(objc2_app_kit::NSVisualEffectState::Active);
        let material: Retained<NSView> = Retained::into_super(blur);
        material.setAlphaValue(0.0);
        let line = FillView::new(self.mtm, Fill::Separator);
        line.setAlphaValue(0.0);
        let label = objc2_app_kit::NSTextField::labelWithString(
            objc2_foundation::ns_string!(""),
            self.mtm,
        );
        label.setFont(Some(&objc2_app_kit::NSFont::systemFontOfSize_weight(14.0, unsafe {
            objc2_app_kit::NSFontWeightRegular
        })));
        let grey = objc2_app_kit::NSColor::secondaryLabelColor();
        label.setTextColor(Some(&grey));
        strip.addSubview(&material);
        strip.addSubview(&line);
        let icon = objc2_app_kit::NSImageView::new(self.mtm);
        icon.setContentTintColor(Some(&grey));
        icon.setHidden(true);
        strip.addSubview(&icon);
        strip.addSubview(&label);
        strip.setHidden(true);
        parent.addSubview(&strip);
        Head { strip, backing, tint, material, line, label, icon }
    }

    /// Puts a column's titles in one row of headers: its own name first, then
    /// (grouped) each group's. All look alike and behave alike: the one in view
    /// holds under the toolbar, and the next, coming up from below, pushes it up
    /// and takes its place (as in Finder).
    fn place_heads(&self, ci: usize, show: bool) {
        let col = &self.cols[ci];
        // Nothing until the scroll view has its home: the column's header goes
        // there, never into the scrolling document.
        if unsafe { col.scroll.superview() }.is_none() {
            return;
        }
        let mut heads = col.heads.borrow_mut();
        let is_list = true;
        let groups: Vec<(usize, String)> = if show && is_list {
            self.group_starts.borrow()[ci]
                .iter()
                .enumerate()
                .filter_map(|(i, g)| g.clone().map(|g| (i, g)))
                .collect()
        } else {
            Vec::new()
        };
        // (natural top, title) in order down the list.
        let mut items: Vec<(f64, String)> = Vec::new();
        if is_list {
            items.push((0.0, self.col_titles.borrow()[ci].clone()));
        }
        for (i, g) in &groups {
            items.push((self.list_y(ci, *i, &[]) - HEAD_H, g.clone()));
        }
        while heads.len() < items.len() {
            // The column's own header is not part of the scrolling document: it
            // sits fixed over the scroll view's frame, the scroller below it.
            let h = match (heads.is_empty(), unsafe { col.scroll.superview() }) {
                (true, Some(host)) => self.new_head(&host, ci),
                _ => self.new_head(&col.doc, ci),
            };
            heads.push(h);
            self.stacking.borrow_mut().clear();
        }
        let x = self.list_x(ci);
        let width = col.doc.frame().size.width;
        // The top edge of what is seen below the toolbar, in document coordinates.
        let seen_top = col.scroll.contentView().bounds().origin.y
            + col.scroll.contentInsets().top
            + CHIP_STICK;
        let bar_top = self.top.get();
        // The first header may have been made before the scroll view had a home.
        if let (Some(h0), Some(host)) = (heads.first(), unsafe { col.scroll.superview() }) {
            let home = unsafe { h0.strip.superview() };
            if home.as_deref().map(|v| v as *const NSView) != Some(&*host as *const NSView) {
                host.addSubview(&h0.strip);
            }
        }
        for (k, h) in heads.iter().enumerate() {
            let Some((natural, title)) = items.get(k) else {
                h.strip.setHidden(true);
                continue;
            };
            h.label
                .setStringValue(&objc2_foundation::NSString::from_str(title));
            // The column's own title holds at the top whatever the list does,
            // rubber-banding included; group titles stick under it.
            let y = if k == 0 && is_list {
                // In the column's own view: right under the toolbar.
                bar_top
            } else {
                let mut y = natural.max(seen_top);
                if let Some((next, _)) = items.get(k + 1) {
                    y = y.min(next - HEAD_H);
                }
                y.max(*natural)
            };
            // The blurred band and its hairline only while it holds over cards
            // going under it.
            let want = if k == 0 && is_list { 0.0 } else if y > natural + 0.5 { 1.0 } else { 0.0 };
            // The column's own header always keeps its hairline (the design's grid).
            if k == 0 && is_list {
                h.line.setAlphaValue(1.0);
            }
            if (h.material.alphaValue() - want).abs() > 0.01 {
                let (m, l) = (h.material.clone(), h.line.clone());
                animate(true, motion::SOFTEN_SECS, move || {
                    m.animator().setAlphaValue(want);
                    if !(k == 0 && is_list) {
                        l.animator().setAlphaValue(want);
                    }
                });
            }
            h.strip
                .setFrame(NSRect::new(NSPoint::new(0.0, y), NSSize::new(width, HEAD_H)));
            h.material
                .setFrame(NSRect::new(NSPoint::ZERO, NSSize::new(width, HEAD_H)));
            // Under the column's title and above it, up to the window's top, the
            // board's own colour: the cards go behind it.
            if k == 0 && is_list {
                if let Some(l) = h.strip.layer() {
                    l.setMasksToBounds(false);
                }
                h.backing.setFrame(NSRect::new(NSPoint::new(0.0, -bar_top), NSSize::new(width - 1.0, bar_top + HEAD_H - px_hair())));
                h.tint.setFrame(NSRect::new(NSPoint::ZERO, NSSize::new(width - 1.0, HEAD_H - px_hair())));
                h.backing.setHidden(false);
            }
            // Finder's section rule: 1 pt.
            // As drawn: the header box's 0.67 pt hairline of 5% white.
            let px = 0.67;
            h.line.setFrame(NSRect::new(
                NSPoint::new(0.0, HEAD_H - px),
                NSSize::new(width, px),
            ));
            // The first title is the column's own: its symbol stands before the name.
            let symbol = (k == 0 && is_list).then(|| COLUMN_SYMBOLS[ci.min(COLUMN_SYMBOLS.len() - 1)]);
            let shift = if let Some(name) = symbol {
                let img = objc2_app_kit::NSImage::imageWithSystemSymbolName_accessibilityDescription(
                    &objc2_foundation::NSString::from_str(name),
                    None,
                );
                let config = objc2_app_kit::NSImageSymbolConfiguration::configurationWithPointSize_weight(
                    14.0,
                    unsafe { objc2_app_kit::NSFontWeightRegular },
                );
                h.icon.setImage(img.and_then(|i| i.imageWithSymbolConfiguration(&config)).as_deref());
                h.icon.setHidden(false);
                h.icon
                    .setFrame(NSRect::new(NSPoint::new(x, 0.0), NSSize::new(20.0, 20.0)));
                26.0
            } else {
                h.icon.setHidden(true);
                0.0
            };
            h.label.setFrame(NSRect::new(
                NSPoint::new(x - 2.0 + shift, 1.0),
                NSSize::new((width - x - shift).max(0.0), 18.0),
            ));
            if h.strip.isHidden() {
                h.strip.setAlphaValue(0.0);
                h.strip.setHidden(false);
                let s2 = h.strip.clone();
                animate(true, 0.4, move || s2.animator().setAlphaValue(1.0));
            }
        }
        // Later titles lie over earlier ones, so the one coming up covers. Touch
        // the stacking only when it is off: re-adding views on every tick makes the
        // window recompute its scroll edges (the toolbar's line flickered).
        let subs = col.doc.subviews();
        let n = heads.len().saturating_sub(1);
        let ordered = subs.count() >= n
            && heads.iter().skip(1).enumerate().all(|(k, h)| {
                let at = subs.count() - n + k;
                (&*subs.objectAtIndex(at) as *const NSView as usize) == (&**h.strip as *const _ as usize)
            });
        if !ordered {
            for h in heads.iter().skip(1) {
                col.doc.addSubview(&h.strip);
            }
        }
    }

    /// The top of slot `i` of a list column: the group titles above it count.
    fn list_y(&self, ci: usize, i: usize, skip: &[TaskId]) -> f64 {
        let starts = self.group_starts.borrow();
        let s = &starts[ci];
        let heads = s.iter().take(i + 1).filter(|g| g.is_some()).count();
        let order = self.order.borrow();
        let above: f64 = order[ci]
            .iter()
            .filter(|id| !skip.contains(id))
            .take(i)
            .map(|id| style::card_h(*id) + LIST_GAP)
            .sum();
        self.doc_top() + above + heads as f64 * HEAD_H
    }

    pub fn render(self: &Rc<Self>, columns: &[ColumnSnap; COLS]) {
        for col in columns {
            for snap in &col.cards {
                style::set_look(snap.id, snap.color, snap.icon.as_deref());
                style::set_first_tag(snap.id, snap.tags.first().map(String::as_str));
                style::set_card_h(snap.id, card_height(self.mtm, &snap.title, cover_of(&snap.notes).is_some()));
            }
        }
        let (grouped, starts) = self.grouped(columns);
        *self.group_starts.borrow_mut() = starts;
        for (i, c) in columns.iter().enumerate() {
            self.col_titles.borrow_mut()[i] = c.title.clone();
        }
        let columns = &grouped;
        let dragging: HashSet<TaskId> = self.dragged().into_iter().collect();
        let mut seen = HashSet::new();
        {
            let mut titles = self.titles.borrow_mut();
            let mut order = self.order.borrow_mut();
            for (i, col) in columns.iter().enumerate() {
                titles[i] = col.title.clone();
                order[i] = col.cards.iter().map(|c| c.id).collect();
            }
        }
        for col in columns {
            for snap in &col.cards {
                style::set_look(snap.id, snap.color, snap.icon.as_deref());
                style::set_first_tag(snap.id, snap.tags.first().map(String::as_str));
            }
        }
        for (ci, col) in columns.iter().enumerate() {
            for (i, snap) in col.cards.iter().enumerate() {
                seen.insert(snap.id);
                let exists = self.cards.borrow().contains_key(&snap.id);
                if !exists {
                    let mut card = self.make_card(snap);
                    let spawn = self.spawn.get().filter(|(_, s)| *s == col.status);
                    if let (Some((r, _)), 0) = (spawn, i) {
                        // Born as the new-task capsule, typed text and all; it grows
                        // into the card on the way to its slot.
                        self.spawn.set(None);
                        card.body = Body::at(r.origin.x, r.origin.y);
                        card.flying = true;
                        card.grow = Some((0.0, r.size));
                        card.space = Space::Overlay;
                        self.lift_overlay(true);
                        // On the capsule before it is ever drawn: a new view
                        // stands at the origin until its first frame is applied.
                        motion::quietly(|| card.apply_frame(self.overlay_dy.get()));
                        self.overlay.addSubview(&card.view);
                    } else {
                        let (x, y) = self.slot(ci, i);
                        card.body = Body::at(x, y - 8.0);
                        card.space = self.home_of(ci);
                        card.home = card.space;
                        motion::quietly(|| card.apply_frame(self.overlay_dy.get()));
                        self.parent(card.space).addSubview(&card.view);
                        card.view.setAlphaValue(0.0);
                        let view = card.view.clone();
                        animate(true, motion::APPEAR_SECS, move || {
                            view.animator().setAlphaValue(1.0)
                        });
                    }
                    self.cards.borrow_mut().insert(snap.id, card);
                }
                if let Some(card) = self.cards.borrow_mut().get_mut(&snap.id) {
                    card.removing = false;
                    card.update(snap);
                }
            }
        }
        self.selected.borrow_mut().retain(|id| seen.contains(id));
        let gone: Vec<TaskId> = self
            .cards
            .borrow()
            .iter()
            .filter(|(id, c)| !seen.contains(id) && !c.removing && !dragging.contains(id))
            .map(|(id, _)| *id)
            .collect();
        for id in gone {
            self.remove_card(id);
        }
        self.retarget();
        self.kick();
    }

    /// The next new card of `status` starts as the new-task capsule at `capsule`
    /// (canvas coordinates) and grows into a card as it flies to its slot.
    pub fn spawn_from(&self, capsule: NSRect, status: Status) {
        self.spawn.set(Some((capsule, status)));
    }

    /// The card's frame on the canvas, unrotated, where it is headed.
    pub fn card_rect(&self, id: TaskId) -> Option<NSRect> {
        self.cards.borrow().get(&id).map(|c| {
            let (ox, oy) = self.offset(c.space);
            NSRect::new(
                NSPoint::new(c.body.tx + ox, c.body.ty + oy),
                NSSize::new(CARD_W, c.h),
            )
        })
    }

    /// Keeps a card invisible while the task modal stands in for it.
    pub fn set_hidden(&self, id: Option<TaskId>) {
        let old = self.hidden.replace(id);
        let cards = self.cards.borrow();
        if let Some(c) = old.and_then(|id| cards.get(&id)) {
            c.view.setAlphaValue(c.fade);
        }
        if let Some(c) = id.and_then(|id| cards.get(&id)) {
            c.view.setAlphaValue(0.0);
        }
    }

    /// The card's rotation where it rests, in degrees.
    pub fn card_angle(&self, id: TaskId) -> f64 {
        self.cards.borrow().get(&id).map_or(0.0, |_| 0.0)
    }

    /// Development aid: scrolls a column's list to `y`.
    pub fn demo_scroll(&self, column: usize, y: f64) {
        let scroll = &self.cols[column].scroll;
        scroll.contentView().scrollToPoint(NSPoint::new(0.0, y));
        scroll.reflectScrolledClipView(&scroll.contentView());
    }

    /// Development aid: where a card's view is drawn, its centre in canvas
    /// coordinates.
    pub fn demo_view_center(&self, id: TaskId) -> Option<(f64, f64)> {
        let cards = self.cards.borrow();
        let card = cards.get(&id)?;
        let f = card.view.frame();
        let p = self.canvas.convertPoint_fromView(
            NSPoint::new(
                f.origin.x + f.size.width / 2.0,
                f.origin.y + f.size.height / 2.0,
            ),
            unsafe { card.view.superview() }.as_deref(),
        );
        Some((p.x, p.y))
    }

    /// Development aid: every card whose tint, backdrop or inner edge is not
    /// exactly the card's own size (a layer that would show round it as a halo).
    pub fn demo_misfit_parts(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (id, card) in self.cards.borrow().iter() {
            if card.view.isHidden() || card.grow.is_some() {
                continue;
            }
            let b = card.view.bounds().size;
            let parts: [(&str, &NSView); 3] = [
                ("backdrop", &card.parts[0]),
                ("tint", &card.face),
                ("inner edge", &card.edges.inner),
            ];
            for (name, v) in parts {
                let f = v.frame();
                if f.origin.x.abs() > 0.5
                    || f.origin.y.abs() > 0.5
                    || (f.size.width - b.width).abs() > 0.5
                    || (f.size.height - b.height).abs() > 0.5
                {
                    out.push(format!("{id:?} {name}: {f:?} in a card of {b:?}"));
                }
            }
        }
        out
    }

    /// Development aid: the lowest opacity among a column's drawn cards (the
    /// card and its text), and how many are drawn.
    pub fn demo_column_opacity(&self, column: usize) -> (f64, usize) {
        let cards = self.cards.borrow();
        let mut low = 1.0f64;
        let mut drawn = 0;
        for id in &self.order.borrow()[column] {
            if let Some(c) = cards.get(id)
                && !c.view.isHidden()
            {
                drawn += 1;
                low = low.min(c.view.alphaValue());
                if !c.muted {
                    low = low.min(c.content.alphaValue());
                }
            }
        }
        (low, drawn)
    }

    /// Development aid: from now on the board moves only when stepped by hand
    /// (`demo_step`), a fixed timestep per call, so frames are exactly
    /// reproducible.
    pub fn demo_manual(&self) {
        self.manual.set(true);
        if let Some(t) = self.timer.borrow_mut().take() {
            t.invalidate();
        }
    }

    /// Development aid: runs fixed steps until every card is at rest on its place
    /// and every stack has finished opening or folding; returns the seconds it took
    /// and the highest card speed (pt/s) met on the way.
    pub fn demo_settle_time(self: &Rc<Self>) -> (f64, f64) {
        self.demo_manual();
        let (mut t, mut fastest) = (0.0, 0.0_f64);
        let dt = 1.0 / 240.0;
        {
            let cards = self.cards.borrow();
            let far = cards
                .values()
                .map(|c| (c.body.y - c.body.ty).abs().max((c.body.x - c.body.tx).abs()))
                .fold(0.0_f64, f64::max);
            eprintln!("demo_settle_time: farthest card {far:.0} pt from its place, window {:.0} pt", self.height.get());
        }
        while t < 4.0 {
            self.demo_step(dt);
            t += dt;
            let done = {
                let cards = self.cards.borrow();
                for c in cards.values() {
                    fastest = fastest.max(c.body.vx.hypot(c.body.vy));
                }
                cards.values().all(|c| {
                        // Settled to the eye: within a point, and nearly still.
                        c.culled
                            || (c.parked.get() && c.view.isHidden())
                            || ((c.body.x - c.body.tx).abs() < 1.0
                                && (c.body.y - c.body.ty).abs() < 1.0
                                && c.body.vx.hypot(c.body.vy) < 30.0)
                    })
            };
            if done {
                break;
            }
        }
        (t, fastest)
    }

    /// Development aid: one fixed step of `dt` seconds.
    pub fn demo_step(self: &Rc<Self>, dt: f64) {
        self.fixed_dt.set(Some(dt));
        self.tick();
    }

    /// Development aid: a card's centre (canvas coordinates), angle and scale.
    pub fn demo_card_state(&self, id: TaskId) -> Option<(f64, f64, f64, f64)> {
        let cards = self.cards.borrow();
        let c = cards.get(&id)?;
        let (ox, oy) = self.offset(c.space);
        Some((
            c.body.x + ox + CARD_W / 2.0,
            c.body.y + oy + c.h / 2.0,
            0.0,
            c.scale,
        ))
    }

    /// Development aid: a scroll of `down` points over `at` (canvas coordinates).
    pub fn demo_scroll_at(self: &Rc<Self>, at: (f64, f64), down: f64) {
        self.on_scroll(Scroll {
            event: None,
            at: NSPoint::new(at.0, at.1),
            down,
            touch: Touch::Wheel,
        });
    }

    /// Development aid: selects exactly these cards.
    pub fn demo_select(self: &Rc<Self>, ids: &[TaskId]) {
        *self.selected.borrow_mut() = ids.iter().copied().collect();
        self.retarget();
        self.kick();
    }




    /// Esc: drops the selection and folds fanned stacks. Returns true when there was any.
    /// The selected cards in board order: column by column, top to bottom.
    pub fn selection(&self) -> Vec<TaskId> {
        let selected = self.selected.borrow();
        self.order
            .borrow()
            .iter()
            .flatten()
            .filter(|id| selected.contains(id))
            .copied()
            .collect()
    }

    /// The column the selection (or the last card clicked) is in.
    pub fn focused_column(&self) -> Option<usize> {
        self.selection()
            .first()
            .copied()
            .or(self.anchor.get())
            .and_then(|id| self.column_of(id))
    }

    /// Selects every card in `column`, or on the whole board.
    pub fn select_all(self: &Rc<Self>, column: Option<usize>) {
        let order = self.order.borrow().clone();
        *self.selected.borrow_mut() = match column {
            Some(c) => order[c].iter().copied().collect(),
            None => order.iter().flatten().copied().collect(),
        };
        self.retarget();
        self.kick();
    }

    pub fn clear_selection(self: &Rc<Self>) -> bool {
        let had = !self.selected.borrow().is_empty();
        self.selected.borrow_mut().clear();
        self.retarget();
        self.kick();
        had
    }

    pub fn demo_center(&self, id: TaskId) -> Option<(f64, f64)> {
        self.card_rect(id).map(|r| {
            (
                r.origin.x + r.size.width / 2.0,
                r.origin.y + r.size.height / 2.0,
            )
        })
    }

    pub fn demo_column_x(&self, column: usize) -> f64 {
        let g = self.geom.get()[column];
        g.x + g.w / 2.0
    }

    pub fn demo_pointer(self: &Rc<Self>, input: DemoPointer) {
        let pt = |(x, y): (f64, f64)| NSPoint::new(x, y);
        let msg = match input {
            DemoPointer::Down { at, shift, cmd } => CanvasMsg::Down {
                at: pt(at),
                shift,
                cmd,
                clicks: 1,
            },
            DemoPointer::Drag(at) => CanvasMsg::Dragged(pt(at)),
            DemoPointer::Up(at) => CanvasMsg::Up(pt(at)),
            DemoPointer::Hover(at) => CanvasMsg::Hover(at.map(pt)),
        };
        self.on_msg(msg);
    }

    fn dragged(&self) -> Vec<TaskId> {
        self.drag
            .borrow()
            .as_ref()
            .map(|d| d.ids.clone())
            .unwrap_or_default()
    }

    fn column_of(&self, id: TaskId) -> Option<usize> {
        self.order.borrow().iter().position(|o| o.contains(&id))
    }

    fn column_at(&self, x: f64) -> Option<usize> {
        self.geom
            .get()
            .iter()
            .position(|g| x >= g.x && x < g.x + g.w)
    }

    fn slot(&self, ci: usize, i: usize) -> (f64, f64) {
        (self.list_x(ci), self.list_y(ci, i, &[]))
    }

    /// A list card's left edge in its column's document view.
    fn list_x(&self, ci: usize) -> f64 {
        cardmotion::centred_left(0.0, self.geom.get()[ci].w, CARD_W)
    }

    fn home_of(&self, ci: usize) -> Space {
        Space::Doc(ci)
    }

    fn parent(&self, space: Space) -> &NSView {
        match space {
            Space::Canvas => &self.canvas,
            Space::Doc(ci) => &self.cols[ci].doc,
            Space::Overlay => &self.overlay,
        }
    }

    /// Where a space's origin is on the canvas (the overlay shares the canvas's).
    fn offset(&self, space: Space) -> (f64, f64) {
        match space {
            Space::Doc(ci) => {
                let p = self
                    .canvas
                    .convertPoint_fromView(NSPoint::ZERO, Some(&self.cols[ci].doc));
                (p.x, p.y)
            }
            _ => (0.0, 0.0),
        }
    }

    /// A column's scroll offset (negative or past the end while rubber-banding).
    fn scrolled(&self, ci: usize) -> f64 {
        self.cols[ci].scroll.contentView().bounds().origin.y
    }


    // ---- cards ----

    fn make_card(self: &Rc<Self>, snap: &CardSnap) -> Card {
        let mtm = self.mtm;
        let hue = style::hue_of(snap.id);
        let bounds = NSRect::new(NSPoint::ZERO, NSSize::new(CARD_W, style::card_h(snap.id)));
        let view = FlippedView::new(mtm, bounds);
        // Scaling shrinks the frame and keeps card-sized bounds; the parts must not
        // follow the frame, or they would shrink twice.
        view.setAutoresizesSubviews(false);
        view.setWantsLayer(true);
        let fill_mask = NSAutoresizingMaskOptions::ViewWidthSizable
            | NSAutoresizingMaskOptions::ViewHeightSizable;

        let face = FillView::new(
            mtm,
            Fill::Card {
                hue,
                tracking: false,
                selected: false,
            },
        );
        face.setFrame(bounds);
        face.setAutoresizingMask(fill_mask);

        // Real blur of whatever is behind the card inside the window.
        let glass = style::card_blur(mtm);
        style::tint_glass(&glass, hue);
        glass.setFrame(bounds);
        glass.setAutoresizingMask(fill_mask);

        let Face {
            content,
            icon,
            time,
            title,
            dots,
        } = card_face(mtm, snap.id, &snap.title, hue);
        content.setAutoresizingMask(fill_mask);
        // The checkbox over the glyph's place, shown while the pointer is on the card.
        // The checkbox is the icon's own tile (same 24 pt shape), only what is in
        // it changes.
        let check = FlippedView::new(
            mtm,
            NSRect::new(NSPoint::new(14.0, 14.0), NSSize::new(24.0, 24.0)),
        );
        check.setWantsLayer(true);
        let check_box = crate::notes::make_tile_box();
        check_box
            .fill
            .setBackgroundColor(Some(&crate::style::cg(&objc2_app_kit::NSColor::controlAccentColor())));
        // The tick is the system's checkmark symbol, not the drawn path.
        check_box.tick.setHidden(true);
        let check_img = NSImageView::new(mtm);
        {
            let colors = NSArray::from_retained_slice(&[objc2_app_kit::NSColor::whiteColor()]);
            let palette =
                objc2_app_kit::NSImageSymbolConfiguration::configurationWithPaletteColors(&colors);
            let sized = objc2_app_kit::NSImageSymbolConfiguration::configurationWithPointSize_weight_scale(
                14.0,
                unsafe { objc2_app_kit::NSFontWeightRegular },
                objc2_app_kit::NSImageSymbolScale::Medium,
            );
            let config = sized.configurationByApplyingConfiguration(&palette);
            if let Some(img) = crate::window::symbol("checkmark", "Готово")
                .and_then(|i| i.imageWithSymbolConfiguration(&config))
            {
                check_img.setImage(Some(&img));
            }
        }
        check_img.setFrame(NSRect::new(
            NSPoint::new(5.0, 5.0),
            NSSize::new(14.0, 14.0),
        ));
        check_img.setAlphaValue(0.0);
        if let Some(layer) = check.layer() {
            layer.addSublayer(&check_box.root);
        }
        check.addSubview(&check_img);
        check.setAlphaValue(0.0);
        content.addSubview(&check);

        // While leading a group drag: the target column, and how many cards come along.
        let label = text_label(mtm, "", 22.0, unsafe { NSFontWeightMedium });
        label.setAlignment(NSTextAlignment::Center);
        label.setTextColor(Some(&style::text(hue)));
        label.setAlphaValue(0.0);
        let count = text_label(mtm, "", 13.0, unsafe { NSFontWeightMedium });
        count.setAlignment(NSTextAlignment::Center);
        count.setTextColor(Some(&objc2_app_kit::NSColor::secondaryLabelColor()));
        count.setAlphaValue(0.0);

        // The edge: the outline under everything, the white inner shadow over the
        // tint and under the text.
        let edges = style::Edges::new(mtm);
        // The redesign's card is flat: no backdrop blur, no outline or inner glow.
        glass.setHidden(true);
        // The outer edge is the design's drop shadow (6% black, 2 down, 4 blur).
        edges.inner.setHidden(true);
        // One edge: the card's own 1 pt border (classes::Fill::Card); the
        // drawn outline bitmap on top of it read as a second, harder rim.
        edges.outer.setHidden(true);
        for v in [
            &*edges.lift,
            &edges.ring,
            &edges.outer,
            &glass,
            &face,
            &edges.inner,
            &content,
            &label,
            &count,
        ] {
            view.addSubview(v);
        }
        // Squash, stretch and scale change the parts' sizes every frame while a
        // card moves; redrawing the tint and the text for a few percent would cost
        // a full redisplay per card per frame, so their pixels stretch instead and
        // they redraw only when their content changes.
        let policy = NSViewLayerContentsRedrawPolicy::OnSetNeedsDisplay;
        for v in [&*face as &NSView, &content, &label, &count] {
            v.setLayerContentsRedrawPolicy(policy);
        }
        // The text only: the glyph is a layer of its own, whose picture AppKit
        // must not take over (it would drop it).
        for v in [&*time as &NSView, &title] {
            v.setLayerContentsRedrawPolicy(policy);
        }

        if std::env::var_os("YATT_DUMP").is_some() {
            eprintln!("card view tree (bottom to top):");
            style::dump_tree(&view, 0);
        }
        let parts = [glass.clone(), Retained::into_super(face.clone())];
        let cover = cover_view(mtm);
        content.addSubview(&cover);
        // The icon sits on the cover's lower edge.
        content.addSubview(&icon);
        content.addSubview(&check);
        let mut card = Card {
            h: style::card_h(snap.id),
            cover,
            cover_path: None,
            view,
            face,
            content,
            icon,
            check,
            check_box,
            check_img,
            hovered: false,
            time,
            title,
            dots,
            tag_names: snap.tags.clone(),
            title_key: (String::new(), Vec::new(), usize::MAX),
            label,
            count,
            hue,
            glyph: style::glyph_of(snap.id),
            tracking: false,
            selected: false,
            body: Body::at(0.0, 0.0),
            look: Look::Lifted {
                column: String::new(),
                count: 0,
            },
            z: 0.0,
            removing: false,
            space: Space::Canvas,
            home: Space::Canvas,
            flying: false,
            scale: 1.0,
            target_scale: 1.0,
            muted: false,
            light: false,
            lifted: false,
            fade: 1.0,
            text: 1.0,
            parts,
            grow: None,
            shadow_size: Cell::new((0.0, 0.0)),
            corner_scale: Cell::new(f64::NAN),
            placed: Cell::new([f64::NAN; 8]),
            parked: Rc::new(Cell::new(false)),
            culled: false,
            edges,
        };
        card.set_look(Look::Solid, false);
        card
    }

    fn remove_card(self: &Rc<Self>, id: TaskId) {
        let view = {
            let mut cards = self.cards.borrow_mut();
            let Some(card) = cards.get_mut(&id) else {
                return;
            };
            card.removing = true;
            card.view.clone()
        };
        let done_view = view.clone();
        let weak = Rc::downgrade(self);
        crate::window::animate_with_completion(
            motion::APPEAR_SECS,
            move || view.animator().setAlphaValue(0.0),
            move || {
                if let Some(b) = weak.upgrade() {
                    let mut cards = b.cards.borrow_mut();
                    if cards.get(&id).is_some_and(|c| c.removing) {
                        done_view.removeFromSuperview();
                        cards.remove(&id);
                    }
                }
            },
        );
    }

    // ---- layout ----

    /// Recomputes every card's target, springiness, look and stacking order.
    fn retarget(&self) {
        {
            let now = self.selection();
            if *self.last_selection.borrow() != now {
                *self.last_selection.borrow_mut() = now;
                if let Some(f) = self.on_selection.borrow().as_ref() {
                    f();
                }
            }
        }
        let drag = self.drag.borrow();
        let drag_ids = drag.as_ref().map(|d| d.ids.clone()).unwrap_or_default();
        let order = self.order.borrow().clone();
        let selected = self.selected.borrow();
        // Cards that need not draw: deep in a folded stack, or far down a dragged
        // group's tail, right under the cards in front.
        let mut parked: HashSet<TaskId> = HashSet::new();
        let mut at_once: HashSet<TaskId> = HashSet::new();
        let mut cards = self.cards.borrow_mut();
        for (ci, ids) in order.iter().enumerate() {
            let ids: Vec<TaskId> = ids
                .iter()
                .copied()
                .filter(|id| !drag_ids.contains(id))
                .collect();
            let n = ids.len();
            // Make room where the dragged cards would land.
            let gap = match drag.as_ref() {
                // One card's room, however many come: they land as a stack.
                Some(d) if d.target == Some(ci) => Some((d.index, 1)),
                _ => None,
            };
            let x = self.list_x(ci);
            // The document is as tall as the list (room for the gap included).
            let gap_h = gap.map_or(0.0, |_| {
                drag_ids.first().map_or(CARD_H, |id| style::card_h(*id)) + LIST_GAP
            });
            let cards_h: f64 = ids.iter().map(|id| style::card_h(*id) + LIST_GAP).sum::<f64>() + gap_h;
            let heads = self.group_starts.borrow()[ci].iter().filter(|g| g.is_some()).count();
            // A short list must not scroll at all (card flush under the toolbar,
            // its group title stuck over it): the document is then no taller
            // than what shows below the toolbar, less one more inset's worth.
            let inset = self.cols[ci].scroll.contentInsets().top.max(self.top.get() + HEAD_H);
            let doc_h = (self.doc_top()
                + cards_h
                + heads as f64 * HEAD_H
                + LIST_BOTTOM)
                .max(self.height.get() - inset - self.top.get());
            // A list that fits does not scroll at all, not even elastically; one
            // that overflows rubber-bands as usual.
            let content_h = self.doc_top()
                + cards_h
                + heads as f64 * HEAD_H
                + LIST_BOTTOM;
            let overflows = content_h > self.height.get() - inset;
            self.cols[ci].scroll.setVerticalScrollElasticity(if overflows {
                NSScrollElasticity::Automatic
            } else {
                NSScrollElasticity::None
            });
            let doc = &self.cols[ci].doc;
            if doc.frame().size.height != doc_h
                || doc.frame().size.width != self.geom.get()[ci].w
            {
                motion::quietly(|| {
                    doc.setFrameSize(NSSize::new(self.geom.get()[ci].w, doc_h))
                });
            }
            self.place_heads(ci, true);
            for (i, id) in ids.iter().enumerate() {
                let Some(card) = cards.get_mut(id) else {
                    continue;
                };
                let shift = match gap {
                    Some((at, _)) if i >= at => gap_h,
                    _ => 0.0,
                };
                let y = self.list_y(ci, i, &drag_ids) + shift;
                self.send_home(card, Space::Doc(ci), (x, y));
                // Rows far out of sight jump to their slot: only what can be
                // seen animates, however long the list.
                if (card.space == Space::Doc(ci)
                    && !self.row_near(ci, y)
                    && !self.row_near(ci, card.body.y))
                {
                    card.body.settle();
                }
                card.set_muted(false);
                // Arriving cards land ; the ones already
                // there just glide over to make room.
                card.body.spring = if card.space == Space::Doc(ci) {
                    cardmotion::SHIFT
                } else {
                    cardmotion::SLOT
                };
                card.z = 1.0;
                card.target_scale = 1.0;
                card.set_look(Look::Solid, true);
            }
        }

        if let Some(drag) = drag.as_ref() {
            let label = drag
                .target
                .map(|c| self.titles.borrow()[c].clone())
                .unwrap_or_default();
            for (i, id) in drag.ids.iter().enumerate() {
                let Some(card) = cards.get_mut(id) else {
                    continue;
                };
                card.z = cardmotion::group_z(i);
                card.set_muted(false);
                card.target_scale = if i == 0 { 1.0 } else { cardmotion::trail(i).1 };
                if i == 0 {
                    card.set_lifted(true);
                    card.body.spring = cardmotion::LEAD;
                    let look = if drag.group {
                        Look::Lifted {
                            column: label.clone(),
                            count: drag.ids.len(),
                        }
                    } else {
                        Look::Solid
                    };
                    card.set_look(look, true);
                } else {
                    // Followers replay the lead's path in `tick`.
                    card.set_look(Look::Solid, true);
                    // Under the lead, the lead's blur is the whole group's.
                    card.set_light(true);
                }
            }
        }

        let followers: HashSet<TaskId> = drag
            .as_ref()
            .map(|d| d.ids.iter().skip(1).copied().collect())
            .unwrap_or_default();
        if let Some(d) = drag.as_ref() {
            parked.extend(d.ids.iter().skip(1 + cardmotion::TRAIL_SHOWN).copied());
            // These never come to rest while dragged: out of the tree at once.
            at_once.extend(d.ids.iter().skip(1 + cardmotion::TRAIL_SHOWN).copied());
        }
        // A landing group keeps the stacking order it flew in until the last of
        // its cards is down.
        if let Some(l) = self.landing.borrow().as_ref() {
            for (k, id) in l.ids.iter().enumerate() {
                if let Some(card) = cards.get_mut(id) {
                    card.z = cardmotion::group_z(k);
                }
            }
        }
        let lead = drag.as_ref().and_then(|d| d.ids.first().copied());
        let hidden = self.hidden.get();
        for (id, card) in cards.iter_mut() {
            if !followers.contains(id) {
                card.set_light(false);
            }
            // Only the carried card (the head of a group) casts the lift shadow.
            if lead != Some(*id) {
                card.set_lifted(false);
            }
            card.set_parked(parked.contains(id), at_once.contains(id));
            if hidden != Some(*id) {
                card.set_fade(1.0);
            }
            if card.flying {
                card.body.spring = cardmotion::FLY;
                card.z = 900.0;
            }
            // The selection ring shows while choosing, not while dragging.
            card.set_selected(cardmotion::ring_shown(selected.contains(id), drag.is_some()));
        }
        self.restack(&cards);
        drop(cards);
        self.cull_lists();
    }

    /// Hides list rows more than half a screen above or below their column's
    /// visible area and shows the ones that come near: a long list costs what one screen
    /// of it does. Runs after layout changes and on every scroll.
    fn cull_lists(&self) {
        thread_local! {
            // `YATT_NO_CULL=1`: draw every row, to measure what culling saves.
            static OFF: bool = std::env::var_os("YATT_NO_CULL").is_some();
        }
        if OFF.with(|off| *off) {
            return;
        }
        let Ok(mut cards) = self.cards.try_borrow_mut() else {
            return;
        };
        let drag_ids = self.dragged();
        let overlay_dy = self.overlay_dy.get();
        for ci in 0..COLS {
            let near = |y: f64| self.row_near(ci, y);
            for id in self.order.borrow()[ci].iter() {
                let Some(card) = cards.get_mut(id) else {
                    continue;
                };
                let far = card.space == Space::Doc(ci)
                    && !drag_ids.contains(id)
                    && !near(card.body.y)
                    && !near(card.body.ty);
                if card.set_culled(far) && !far {
                    card.apply_frame(overlay_dy);
                }
            }
        }
    }

    /// Whether a row at `y` in column `ci`'s list is within [`ROW_OVERSCAN`] of
    /// what the column shows.
    fn row_near(&self, ci: usize, y: f64) -> bool {
        let clip = self.cols[ci].scroll.contentView().bounds();
        let overscan = ROW_OVERSCAN * clip.size.height;
        y + CARD_H >= clip.origin.y - overscan && y <= clip.origin.y + clip.size.height + overscan
    }

    /// Points a card at its place `(x, y, degrees)` in `home`'s coordinates. A card
    /// away from home flies there on the overlay (in canvas coordinates) and lands
    /// once it is at rest.
    fn send_home(&self, card: &mut Card, home: Space, (x, y): (f64, f64)) {
        card.home = home;
        if card.space != home && card.space != Space::Overlay {
            relocate(card, Space::Overlay, self);
        }
        let (ox, oy) = if card.space == home {
            (0.0, 0.0)
        } else {
            self.offset(home)
        };
        card.body.target(x + ox, y + oy);
    }

    /// Orders each parent's subviews by the cards' `z`. Layer zPosition alone does
    /// not hold once a view has moved between parents.
    fn restack(&self, cards: &HashMap<TaskId, Card>) {
        let mut sorted: Vec<(&TaskId, &Card)> = cards.iter().collect();
        sorted.sort_by(|a, b| a.1.z.total_cmp(&b.1.z).then(a.0.cmp(b.0)));
        let key: Vec<(TaskId, Space)> = sorted.iter().map(|(id, c)| (**id, c.space)).collect();
        if *self.stacking.borrow() == key {
            return;
        }
        let spaces = [
            Space::Canvas,
            Space::Doc(0),
            Space::Doc(1),
            Space::Doc(2),
            Space::Overlay,
        ];
        for space in spaces {
            let mut views: Vec<Retained<NSView>> = Vec::new();
            views.extend(
                sorted
                    .iter()
                    .filter(|(_, c)| c.space == space)
                    .map(|(_, c)| Retained::into_super(c.view.clone())),
            );
            // A list column's group titles lie over its cards (they stick, the
            // cards go under them).
            if let Space::Doc(ci) = space {
                views.extend(
                    self.cols[ci]
                        .heads
                        .borrow()
                        .iter()
                        // The first is the column's own header: it lives over
                        // the scroll view, not in the document.
                        .skip(1)
                        .map(|h| Retained::into_super(h.strip.clone())),
                );
            }
            let parent = self.parent(space);
            motion::quietly(|| parent.setSubviews(&NSArray::from_retained_slice(&views)));
        }
        *self.stacking.borrow_mut() = key;
    }

    // ---- motion ----

    /// Starts the frame timer if it is not running.
    fn kick(self: &Rc<Self>) {
        // Stepped by hand (the comparison harness): no timer of its own.
        if self.manual.get() || self.timer.borrow().is_some() {
            return;
        }
        self.last_tick.set(CACurrentMediaTime());
        let weak = Rc::downgrade(self);
        let block = RcBlock::new(move |_timer: NonNull<NSTimer>| {
            if let Some(b) = weak.upgrade() {
                b.tick();
            }
        });
        let timer = unsafe {
            NSTimer::scheduledTimerWithTimeInterval_repeats_block(1.0 / 120.0, true, &block)
        };
        *self.timer.borrow_mut() = Some(timer);
    }

    fn tick(self: &Rc<Self>) {
        let now = CACurrentMediaTime();
        let dt = match self.fixed_dt.take() {
            Some(dt) => dt,
            None => (now - self.last_tick.replace(now)).clamp(0.0, 1.0 / 30.0),
        };
        let reduce = motion::reduce_motion();
        self.autoscroll(dt);
        let dragging = self.drag.borrow().is_some();
        let overlay_dy = self.overlay_dy.get();
        let mut cards = self.cards.borrow_mut();

        // The system glass makes and remakes its rounded layers as it
        // displays, with circular corners: keep them continuous. A few layers
        // per card, and a property set to the value it has costs nothing.
        for card in cards.values() {
            if let Some(layer) = card.parts[0].layer() {
                style::continuous_layers(&layer);
            }
        }
        if std::env::var_os("YATT_DUMP").is_some()
            && now - self.started.get() > 2.0
            && !self.dumped.replace(true)
        {
            if let Some(layer) = cards.values().next().and_then(|c| c.parts[0].layer()) {
                eprintln!("glass layers after first display:");
                style::dump_layers(&layer, 0);
            }
        }

        if let Some(drag) = self.drag.borrow_mut().as_mut() {
            // The lead sits under the pointer exactly where it was grabbed;
            // the rest of the group sits right under it. No lag, no turn.
            let pointer = (drag.cursor.0 - drag.grab.0, drag.cursor.1 - drag.grab.1);
            if let Some(lead) = drag.ids.first().and_then(|id| cards.get_mut(id)) {
                let spring = lead.body.spring;
                lead.body = Body { spring, ..Body::at(pointer.0, pointer.1) };
            }
            for id in drag.ids.iter().skip(1) {
                let Some(card) = cards.get_mut(id) else {
                    continue;
                };
                card.body.spring = cardmotion::LEAD;
                card.body.target(pointer.0, pointer.1);
            }
        }

        let mut moving = dragging;
        let drag_ids = self.dragged();
        let started = now;
        for card in cards.values_mut() {
            // Parked and arrived under the stack (faded out on its way in): now
            // it can leave the tree.
            if card.parked.get()
                && !card.view.isHidden()
                && card.body.at_rest()
            {
                card.view.setHidden(true);
            }
            // Out of sight (a culled row, or a card hidden in a stack or under a
            // dragged group): it lands at once and draws when it shows again.
            if card.culled || (card.parked.get() && card.view.isHidden()) {
                card.body.settle();
                card.scale = card.target_scale;
                continue;
            }
            // A card at rest on its place, at its size, has nothing to step. It may
            // still have been put somewhere new (a single dragged card is set right
            // on the pointer, at rest there), so its frame is applied; that returns
            // at once when nothing changed.
            if card.grow.is_none()
                && card.scale == card.target_scale
                && card.body.x == card.body.tx
                && card.body.y == card.body.ty
                && card.body.vx == 0.0
                && card.body.vy == 0.0
            {
                card.apply_frame(overlay_dy);
                continue;
            }
            if reduce && !dragging {
                card.body.settle();
            } else {
                card.body.step(dt);
            }
            let ease = if reduce {
                1.0
            } else {
                1.0 - (-dt * 16.0).exp()
            };
            card.scale += (card.target_scale - card.scale) * ease;
            if let Some((t, from)) = card.grow {
                // Slower than the scale, and with no overshoot: a smooth morph.
                let t = if reduce {
                    1.0
                } else {
                    t + (1.0 - t) * (1.0 - (-dt * 7.0).exp())
                };
                if t > 0.995 {
                    card.end_grow();
                } else {
                    card.grow = Some((t, from));
                    moving = true;
                }
            }
            if (card.scale - card.target_scale).abs() < 0.002 {
                card.scale = card.target_scale;
            } else {
                moving = true;
            }
            if card.body.at_rest() {
                card.body.settle();
                card.flying = false;
            } else {
                moving = true;
            }
            card.apply_frame(overlay_dy);
        }
        let mut land_now = false;
        // A dropped group lands together; it keeps its stacking order until the
        // last of its cards is down in its column.
        if let Some(l) = self.landing.borrow().as_ref() {
            let down = l
                .ids
                .iter()
                .all(|id| cards.get(id).is_none_or(|c| c.space != Space::Overlay));
            if down || now - l.start > LANDING_MAX_SECS {
                land_now = true;
            } else {
                moving = true;
            }
        }
        // Cards that came to rest away from home land there, but only once every
        // card on its way to the same home has: one that landed early would drop
        // under those still on the overlay and show behind cards it should cover.
        let busy: HashSet<Space> = cards
            .iter()
            .filter(|(id, c)| {
                c.space == Space::Overlay
                    && (c.flying || drag_ids.contains(id) || !c.body.at_rest())
            })
            .map(|(_, c)| c.home)
            .collect();
        for (id, card) in cards.iter_mut() {
            if card.space == Space::Overlay
                && !card.flying
                && !drag_ids.contains(id)
                && card.body.at_rest()
                && !busy.contains(&card.home)
            {
                land(card, self);
                card.apply_frame(overlay_dy);
            }
        }
        if self.restack_due.replace(false) {
            self.restack(&cards);
        }
        // While a card is still the capsule growing into a card, it rides
        // above the capsule; otherwise the capsule and the fade under it stand
        // over every card (see `OVERLAY_Z`).
        self.lift_overlay(cards.values().any(|c| c.grow.is_some()));
        drop(cards);
        if land_now {
            *self.landing.borrow_mut() = None;
            self.retarget();
        }
        if dragging && let Some(perf) = self.perf.borrow_mut().as_mut() {
            perf.push((dt, CACurrentMediaTime() - started));
        }
        let dump_pending = std::env::var_os("YATT_DUMP").is_some() && !self.dumped.get();
        if !moving
            && !dump_pending
            && let Some(timer) = self.timer.borrow_mut().take()
        {
            timer.invalidate();
        }
    }

    /// While dragging near the top or bottom edge of a list, scroll it.
    fn autoscroll(self: &Rc<Self>, dt: f64) {
        let Some((ci, y)) = self
            .drag
            .borrow()
            .as_ref()
            .and_then(|d| d.target.map(|t| (t, d.cursor.1)))
        else {
            return;
        };
        let h = self.height.get();
        let speed = if y > h - AUTOSCROLL_EDGE {
            (y - (h - AUTOSCROLL_EDGE)) / AUTOSCROLL_EDGE
        } else if y < self.list_top() + AUTOSCROLL_EDGE {
            -(self.list_top() + AUTOSCROLL_EDGE - y) / AUTOSCROLL_EDGE
        } else {
            return;
        };
        let scroll = &self.cols[ci].scroll;
        let clip = scroll.contentView();
        let max = (self.cols[ci].doc.frame().size.height - clip.bounds().size.height).max(0.0);
        let from = self.scrolled(ci);
        let min = -scroll.contentInsets().top;
        let to = (from + speed.clamp(-1.0, 1.0) * AUTOSCROLL_SPEED * dt).clamp(min, max);
        if to != from {
            clip.scrollToPoint(NSPoint::new(0.0, to));
            scroll.reflectScrolledClipView(&clip);
            let cursor = self.drag.borrow().as_ref().map(|d| d.cursor);
            if let Some((x, y)) = cursor {
                self.drag_to(NSPoint::new(x, y));
            }
        }
    }

    // ---- input ----

    fn on_msg(self: &Rc<Self>, msg: CanvasMsg) {
        match msg {
            CanvasMsg::Down {
                at,
                shift,
                cmd,
                clicks,
            } => self.on_down(at, shift, cmd, clicks),
            CanvasMsg::Context { at, view } => self.context_menu(at, &view),
            CanvasMsg::Dragged(p) => {
                if self.drag.borrow().is_none() {
                    let Some(press) = self.press.borrow_mut().take() else {
                        crate::eventlog::log("board: dragged, but no press: not dragging");
                        return;
                    };
                    let d = (p.x - press.start.x).hypot(p.y - press.start.y);
                    let far = d >= DRAG_THRESHOLD;
                    match press.id {
                        Some(id) if far => {
                            crate::eventlog::log(format!("board: drag starts with {id:?}"));
                            self.set_check_pressed(false);
                            self.begin_drag(id, press.start, p)
                        }
                        _ => {
                            crate::eventlog::log(format!(
                                "board: dragged {d:.1} pt, {}",
                                if press.id.is_none() {
                                    "pressed on no card"
                                } else {
                                    "below the threshold"
                                }
                            ));
                            *self.press.borrow_mut() = Some(press);
                            return;
                        }
                    }
                }
                self.drag_to(p);
            }
            CanvasMsg::Up(p) => {
                crate::eventlog::log(format!(
                    "board: up at ({:.0}, {:.0}), {}",
                    p.x,
                    p.y,
                    if self.drag.borrow().is_some() {
                        "drop"
                    } else {
                        "click"
                    }
                ));
                if self.drag.borrow().is_some() {
                    self.drop_at(p);
                } else if let Some(press) = self.press.borrow_mut().take() {
                    self.set_check_pressed(false);
                    if press.check {
                        // Like a button: it counts on release, inside the circle.
                        self.check_press(p);
                    } else if press.plain {
                        self.click(press.id, press.clicks);
                    }
                }
            }
            CanvasMsg::Scroll(s) => self.on_scroll(s),
            CanvasMsg::Hover(p) => {
                let id = p.and_then(|p| self.hit(p));
                if let Some(p) = p {
                    self.show_cursor(id, p);
                }
                if self.drag.borrow().is_none() {
                    let old = self.hover.replace(id);
                    if old != id {
                        self.set_check_hover(old, false);
                        self.set_check_hover(id, true);
                        self.retarget();
                        self.kick();
                    }
                }
            }
        }
    }

    /// Shows or hides the hover checkbox of a card, at once.
    fn set_check_hover(self: &Rc<Self>, id: Option<TaskId>, on: bool) {
        let Some(id) = id else { return };
        let done = self
            .order
            .borrow()
            .get(COLS - 1)
            .is_some_and(|col| col.contains(&id));
        if let Some(card) = self.cards.borrow_mut().get_mut(&id) {
            card.set_hover(on, done);
        }
    }

    /// Whether `at` is on the hover checkbox of the card under the pointer.
    fn on_check(&self, at: NSPoint) -> Option<TaskId> {
        let id = self.hover.get()?;
        let cards = self.cards.borrow();
        let c = cards.get(&id)?;
        if !c.hovered {
            return None;
        }
        let (ox, oy) = self.offset(c.space);
        let local = NSPoint::new(at.x - ox - c.body.x, at.y - oy - c.body.y);
        let iy = c.icon.frame().origin.y + 4.0;
        (local.x >= 8.0 && local.x <= 44.0 && local.y >= iy - 6.0 && local.y <= iy + 30.0)
            .then_some(id)
    }

    /// The checkbox of the hovered card looks pressed (dimmer) while the button is down.
    fn set_check_pressed(&self, on: bool) {
        if let Some(id) = self.hover.get()
            && let Some(card) = self.cards.borrow().get(&id)
            && card.hovered
        {
            card.check.setAlphaValue(if on { 0.55 } else { 1.0 });
        }
    }

    /// A press on a card's checkbox (where the glyph is): done, or back to the
    /// column it came from when it was done. Returns true when it was one.
    fn check_press(&self, at: NSPoint) -> bool {
        let Some(id) = self.on_check(at) else { return false };
        let order = self.order.borrow();
        let done = order.get(COLS - 1).is_some_and(|col| col.contains(&id));
        drop(order);
        if let Some(card) = self.cards.borrow().get(&id) {
            crate::notes::animate_box(&card.check_box, !done);
            // The system checkmark fades in with the fill.
            let img = card.check_img.clone();
            let to = if done { 0.0 } else { 1.0 };
            animate(true, 0.2, move || img.animator().setAlphaValue(to));
        }
        (self.sink)(if done {
            UiEvent::Uncheck(id)
        } else {
            UiEvent::Move { id, status: Status::Done, index: 0 }
        });
        true
    }

    /// Right-click on a card: «Удалить» for it, or for the whole selection when
    /// the card is part of it. Undoable (⌘Z) like any delete.
    fn context_menu(self: &Rc<Self>, at: NSPoint, view: &NSView) {
        let Some(id) = self.hit(at) else { return };
        if !self.selected.borrow().contains(&id) {
            self.selected.borrow_mut().clear();
            self.selected.borrow_mut().insert(id);
            self.anchor.set(Some(id));
            self.retarget();
        }
        let mut ids: Vec<TaskId> = self.selected.borrow().iter().copied().collect();
        ids.sort();
        let single = ids.len() == 1;
        let pressed = id;
        let mtm = MainThreadMarker::new().expect("main thread");
        let title = if ids.len() > 1 {
            format!("Удалить ({})", ids.len())
        } else {
            "Удалить".to_string()
        };
        let sink = self.sink.clone();
        let weak = Rc::downgrade(self);
        let target = crate::classes::ActionTarget::new(mtm, move || {
            let deletes = ids.iter().copied().map(UiEvent::Delete).collect();
            sink(UiEvent::Group(deletes));
            if let Some(b) = weak.upgrade() {
                b.clear_selection();
            }
        });
        let item = unsafe {
            objc2_app_kit::NSMenuItem::initWithTitle_action_keyEquivalent(
                objc2_app_kit::NSMenuItem::alloc(mtm),
                &objc2_foundation::NSString::from_str(&title),
                Some(crate::classes::ActionTarget::sel()),
                &objc2_foundation::NSString::from_str(""),
            )
        };
        unsafe { item.setTarget(Some(&target)) };
        let menu = objc2_app_kit::NSMenu::new(mtm);
        // «Открыть в отдельном окне» for the one card pressed (not for a selection).
        let open_target = {
            let sink = self.sink.clone();
            crate::classes::ActionTarget::new(mtm, move || sink(UiEvent::OpenInWindow(pressed)))
        };
        if single {
            let open_item = unsafe {
                objc2_app_kit::NSMenuItem::initWithTitle_action_keyEquivalent(
                    objc2_app_kit::NSMenuItem::alloc(mtm),
                    &objc2_foundation::NSString::from_str("Открыть в отдельном окне"),
                    Some(crate::classes::ActionTarget::sel()),
                    &objc2_foundation::NSString::from_str(""),
                )
            };
            unsafe { open_item.setTarget(Some(&open_target)) };
            menu.addItem(&open_item);
            menu.addItem(&objc2_app_kit::NSMenuItem::separatorItem(mtm));
        }
        menu.addItem(&item);
        // Blocks until the menu closes, so the target outlives the click.
        menu.popUpMenuPositioningItem_atLocation_inView(None, at, Some(view));
        drop(target);
    }

    fn on_down(self: &Rc<Self>, at: NSPoint, shift: bool, cmd: bool, clicks: isize) {
        let id = self.hit(at);
        if crate::eventlog::enabled() {
            let what = id.and_then(|id| {
                let cards = self.cards.borrow();
                let c = cards.get(&id)?;
                Some(format!(
                    "card {id:?} in {:?} at ({:.0}, {:.0}) scale {:.2} hidden {}",
                    c.space,
                    c.body.x,
                    c.body.y,
                    c.scale,
                    c.view.isHidden()
                ))
            });
            crate::eventlog::log(format!(
                "board: down at ({:.0}, {:.0}) clicks {clicks} shift {shift} cmd {cmd} on {}",
                at.x,
                at.y,
                what.unwrap_or_else(|| "no card".into())
            ));
        }
        if let Some(id) = id {
            if cmd {
                let mut sel = self.selected.borrow_mut();
                if !sel.remove(&id) {
                    sel.insert(id);
                }
                self.anchor.set(Some(id));
            } else if shift {
                self.select_range(id);
            }
            if cmd || shift {
                self.retarget();
            }
        }
        *self.press.borrow_mut() = Some(Press {
            id,
            start: at,
            plain: !cmd && !shift,
            clicks,
            check: !cmd && !shift && self.on_check(at).is_some(),
        });
        if !cmd && !shift && self.on_check(at).is_some() {
            self.set_check_pressed(true);
        }
    }

    /// ⇧-click: everything between the anchor and `id` in the anchor's column.
    fn select_range(&self, id: TaskId) {
        let order = self.order.borrow();
        let col = self.column_of(id);
        let range = self.anchor.get().and_then(|a| {
            let ids = &order[col?];
            let (i, j) = (
                ids.iter().position(|x| *x == a)?,
                ids.iter().position(|x| *x == id)?,
            );
            Some(ids[i.min(j)..=i.max(j)].to_vec())
        });
        let mut sel = self.selected.borrow_mut();
        match range {
            Some(ids) => sel.extend(ids),
            None => {
                sel.insert(id);
                self.anchor.set(Some(id));
            }
        }
    }

    /// A plain click: fan a folded stack, open a card, or clear on empty board.
    /// A plain click: opens the card (a stack's or a fan's too: the fan is only a
    /// way of looking at the stack), or clears the selection on empty board.
    fn click(self: &Rc<Self>, id: Option<TaskId>, clicks: isize) {
        let Some(id) = id else {
            self.clear_selection();
            return;
        };
        self.selected.borrow_mut().clear();
        self.anchor.set(Some(id));
        self.retarget();
        // The second click of a double-click takes the task to a window of its own
        // (the first already opened it as usual: no waiting for a second click).
        if clicks >= 2 {
            (self.sink)(UiEvent::OpenInWindow(id));
        } else {
            (self.sink)(UiEvent::ToggleExpand(id));
        }
    }



    /// `YATT_PERF`: prints the frame times of the drag that just ended.
    fn report_perf(&self, cards: usize) {
        let Some(perf) = self.perf.borrow_mut().as_mut().map(std::mem::take) else {
            return;
        };
        if perf.len() < 2 {
            return;
        }
        let mut gaps: Vec<f64> = perf.iter().skip(1).map(|p| p.0 * 1000.0).collect();
        gaps.sort_by(f64::total_cmp);
        let mean = gaps.iter().sum::<f64>() / gaps.len() as f64;
        let p50 = gaps[gaps.len() / 2];
        let p95 = gaps[(gaps.len() * 95 / 100).min(gaps.len() - 1)];
        let late = gaps.iter().filter(|g| **g > 1000.0 / 55.0).count();
        let tick = perf.iter().map(|p| p.1 * 1000.0).sum::<f64>() / perf.len() as f64;
        eprintln!(
            "perf: drag of {cards} cards ({}): {} frames, interval mean {mean:.1} ms, \
             p50 {p50:.1} ms, p95 {p95:.1} ms, {late} over 18 ms; tick {tick:.2} ms",
            if style::real_glass() { "glass" } else { "blur" },
            perf.len()
        );
    }

    /// The pointer over the canvas: an open hand over a card (it can be taken),
    /// closed while carrying one, the arrow elsewhere.
    fn show_cursor(&self, over: Option<TaskId>, at: NSPoint) {
        let cursor = if self.drag.borrow().is_some() {
            NSCursor::closedHandCursor()
        } else if self.on_check(at).is_some() {
            // The checkbox is a button: an arrow, not the hand that drags the card.
            NSCursor::arrowCursor()
        } else if over.is_some() {
            NSCursor::openHandCursor()
        } else {
            NSCursor::arrowCursor()
        };
        cursor.set();
    }


    /// The topmost card under the point.
    fn hit(&self, p: NSPoint) -> Option<TaskId> {
        self.cards
            .borrow()
            .iter()
            .filter(|(_, c)| {
                let (ox, oy) = self.offset(c.space);
                !c.removing && c.contains(NSPoint::new(p.x - ox, p.y - oy))
            })
            .max_by(|a, b| a.1.z.total_cmp(&b.1.z))
            .map(|(id, _)| *id)
    }

    /// Hands a trackpad or wheel event to a column's native scroll view.
    fn forward(&self, ci: Option<usize>, event: Option<&NSEvent>) {
        // A sideways scroll belongs to the board's own horizontal scroll view.
        if let Some(event) = event
            && event.scrollingDeltaX().abs() > event.scrollingDeltaY().abs()
            && let Some(outer) = self.outer.borrow().as_ref()
        {
            outer.scrollWheel(event);
            return;
        }
        if let (Some(ci), Some(event)) = (ci, event)
        {
            self.cols[ci].scroll.scrollWheel(event);
        }
    }

    /// Scrolling is native: a column's scroll view gets the events. A two-finger
    /// swipe that starts sideways over a card drags it instead.
    fn on_scroll(self: &Rc<Self>, s: Scroll) {
        let col = self.column_at(s.at.x);
        self.forward(col, s.event.as_deref());
    }




    fn begin_drag(self: &Rc<Self>, id: TaskId, start: NSPoint, p: NSPoint) {
        let Some(col) = self.column_of(id) else {
            crate::eventlog::log(format!("board: drag refused: {id:?} is in no column"));
            return;
        };
        let mut ids = vec![id];
        let selected = self.selected.borrow().clone();
        let _ = col;
        if selected.contains(&id) && selected.len() > 1 {
            for o in self.order.borrow().iter() {
                ids.extend(o.iter().filter(|x| **x != id && selected.contains(x)));
            }
        }
        {
            let mut cards = self.cards.borrow_mut();
            for x in &ids {
                if let Some(card) = cards.get_mut(x) {
                    relocate(card, Space::Overlay, self);
                }
            }
        }
        let Some(body) = self.cards.borrow().get(&id).map(|c| c.body) else {
            return;
        };
        *self.press.borrow_mut() = None;
        let group = ids.len() > 1;
        *self.drag.borrow_mut() = Some(Drag {
            ids,
            group,
            grab: (start.x - body.x, start.y - body.y),
            cursor: (p.x, p.y),
            target: Some(col),
            index: 0,
        });
        // Rings off, followers stacked, the tail hidden: right away, not at the
        // first change of target.
        self.retarget();
        self.kick();
    }

    fn drag_to(self: &Rc<Self>, p: NSPoint) {
        let target = self.column_at(p.x);
        let changed = {
            let mut drag = self.drag.borrow_mut();
            let Some(drag) = drag.as_mut() else { return };
            drag.cursor = (p.x, p.y);
            let index = match target {
                Some(ci) => {
                    let n = self.order.borrow()[ci]
                        .iter()
                        .filter(|id| !drag.ids.contains(id))
                        .count();
                    let lead = drag.ids.first().map_or(CARD_H, |id| style::card_h(*id));
                    let centre = p.y - drag.grab.1 + lead / 2.0 - self.offset(Space::Doc(ci)).1;
                    (0..n)
                        .take_while(|&i| {
                            centre + LIST_GAP / 2.0
                                >= self.list_y(ci, i + 1, &drag.ids)
                        })
                        .count()
                }
                _ => 0,
            };
            let changed = drag.target != target;
            let moved = changed || drag.index != index;
            NSCursor::closedHandCursor().set();
            drag.target = target;
            drag.index = index;
            (changed, moved)
        };
        let (changed, moved) = changed;
        if changed {
            (self.on_target)(target);
        }
        // The cards chase the pointer in `tick`; the board's layout only changes
        // when the drop target does.
        if moved {
            self.retarget();
        }
        self.kick();
    }

    fn drop_at(self: &Rc<Self>, p: NSPoint) {
        self.drag_to(p);
        let Some(drag) = self.drag.borrow_mut().take() else {
            return;
        };
        (self.on_target)(None);
        self.report_perf(drag.ids.len());
        // Released over the card it carried: ready to take it again.
        NSCursor::openHandCursor().set();
        if drag.group && drag.target.is_some() {
            *self.landing.borrow_mut() = Some(Landing {
                ids: drag.ids.clone(),
                start: CACurrentMediaTime(),
            });
        }
        if let Some(col) = drag.target {
            let before = self.order.borrow()[col].clone();
            // The cards land in the order they had on the board, whichever one led.
            let flat: Vec<TaskId> = self.order.borrow().iter().flatten().copied().collect();
            let mut ids = drag.ids.clone();
            ids.sort_by_key(|id| flat.iter().position(|x| x == id));
            // Reorder right away so the cards spring to their new places before the
            // snapshot comes back.
            {
                let mut order = self.order.borrow_mut();
                for o in order.iter_mut() {
                    o.retain(|id| !ids.contains(id));
                }
                let at = drag.index.min(order[col].len());
                for (i, id) in ids.iter().enumerate() {
                    order[col].insert(at + i, *id);
                }
            }
            // One undo step for the whole group.
            let moves = moves_into(&before, &ids, drag.index, self.statuses[col]);
            if !moves.is_empty() {
                (self.sink)(UiEvent::Group(moves));
            }
        }
        // Let go at speed, the cards were carrying a lot of it (a chain on stiff
        // springs): bound it so they settle in with a little give instead of
        // flying past their places and crawling back.
        if let Ok(mut cards) = self.cards.try_borrow_mut() {
            for id in &drag.ids {
                if let Some(c) = cards.get_mut(id) {
                    c.body.limit_speed(cardmotion::RELEASE_SPEED);
                }
            }
        }
        self.retarget();
        self.kick();
    }
}

impl Card {
    fn update(&mut self, snap: &CardSnap) {
        // A new colour or icon: the tint, the ink and the glyph follow.
        let hue = style::hue_of(snap.id);
        let glyph = style::glyph_of(snap.id);
        if hue != self.hue || glyph != self.glyph {
            self.hue = hue;
            self.glyph = glyph;
            self.restyle();
        }
        // The title, the dots and their fitting (text measured, up to three times)
        // only when what they show has changed: not on every render of the board.
        if self.title_key.0 != snap.title || self.title_key.1 != snap.tags || self.title_key.2 != self.hue {
            set_title(&self.title, &snap.title);
            self.tag_names = snap.tags.clone();
            set_tag_dots(&self.dots, &snap.tags, self.hue);
            place_dots(&self.title, &self.dots, !snap.tags.is_empty());
            self.title_key = (snap.title.clone(), snap.tags.clone(), self.hue);
        }
        let cover = cover_of(&snap.notes);
        if cover != self.cover_path {
            set_cover(&self.cover, cover.as_deref());
            self.cover_path = cover;
        }
        let covered = self.cover_path.is_some();
        self.cover.setHidden(!covered);
        let h = style::card_h(snap.id);
        if (h - self.h).abs() > 0.5 {
            self.h = h;
            self.placed.set([f64::NAN; 8]);
            self.shadow_size.set((0.0, 0.0));
            self.end_size();
        }
        place_face(&self.icon, &self.check, &self.title, covered, h);
        set_card_timer(&self.time, None::<String>);
        self.tracking = snap.tracking;
        self.refill();
    }

    /// Ink, glyph and edge in the current colours (a new colour, icon or
    /// appearance).
    fn restyle(&mut self) {
        let (hue, glyph) = (self.hue, self.glyph);
        {
            let ink = style::text(hue);
            self.title.setTextColor(Some(&ink));
            self.time
                .setTextColor(Some(&objc2_app_kit::NSColor::tertiaryLabelColor()));
            refresh_title(&self.title);
            refresh_meta(&self.time);
            set_tag_dots(&self.dots, &self.tag_names, self.hue);
            place_dots(&self.title, &self.dots, !self.tag_names.is_empty());
            self.label.setTextColor(Some(&ink));
            self.count
                .setTextColor(Some(&objc2_app_kit::NSColor::secondaryLabelColor()));
            let mtm = MainThreadMarker::new().expect("main thread");
            let icon = card_icon(mtm, glyph, hue);
            icon.setFrameOrigin(self.icon.frame().origin);
            self.content.replaceSubview_with(&self.icon, &icon);
            self.icon = icon;
        }
        self.edges.restyle();
        style::tint_glass(&self.parts[0], hue);
        self.face.repaint();
    }

    /// Under the pointer the glyph gives way to a checkbox (about 150 ms), ticked
    /// when the task is done.
    fn set_hover(&mut self, on: bool, done: bool) {
        if self.hovered == on {
            return;
        }
        self.hovered = on;
        // Hover is not layout: every part of it eases (SOFTEN_SECS).
        crate::motion::soften_for(&self.check_img, crate::motion::HOVER_SECS);
        crate::motion::eased(crate::motion::HOVER_SECS, || {
            self.check_box.checked.set(done);
            self.check_box.fill.setOpacity(if done { 1.0 } else { 0.0 });
            self.check_box.tick.setStrokeEnd(if done { 1.0 } else { 0.0 });
            self.check_img.setAlphaValue(if done { 1.0 } else { 0.0 });
        });
        self.face.set_hover(on);
        // The tile stays; only the glyph in it gives way to the checkbox.
        let glyph = self.icon.subviews().firstObject().and_then(|t| t.subviews().firstObject());
        let check = self.check.clone();
        if let Some(g) = &glyph {
            crate::motion::soften_for(g, crate::motion::HOVER_SECS);
        }
        crate::motion::soften_for(&check, crate::motion::HOVER_SECS);
        crate::motion::eased(crate::motion::HOVER_SECS, move || {
            if let Some(g) = &glyph {
                g.setAlphaValue(if on { 0.0 } else { 0.6 });
            }
            check.setAlphaValue(if on { 1.0 } else { 0.0 });
        });
    }

    fn set_selected(&mut self, on: bool) {
        if self.selected != on {
            self.selected = on;
            self.edges.set_selected(on);
        }
    }

    fn refill(&self) {
        self.face.set_fill(Fill::Card {
            hue: self.hue,
            tracking: self.tracking,
            selected: self.selected,
        });
    }

    /// Blurs the content and shows the target label while leading a drag,
    /// cross-fading when `animated`.
    fn set_look(&mut self, look: Look, animated: bool) {
        if self.look == look {
            return;
        }
        let lifted = matches!(look, Look::Lifted { .. });
        if let Look::Lifted { column, count } = &look {
            self.label.setStringValue(&NSString::from_str(column));
            self.count
                .setStringValue(&NSString::from_str(&tasks_count(*count)));
        }
        let filters: Retained<NSArray<CIFilter>> = if lifted {
            style::gaussian(LIFT_BLUR)
                .map_or_else(NSArray::new, |f| NSArray::from_retained_slice(&[f]))
        } else {
            NSArray::new()
        };
        self.content.setContentFilters(&filters);
        let (label, content) = match (lifted, self.muted) {
            (true, _) => (1.0, 0.45),
            (false, _) => (0.0, self.text),
        };
        let views = (self.label.clone(), self.content.clone(), self.count.clone());
        animate(animated, motion::GLASS_SECS, move || {
            views.0.animator().setAlphaValue(label);
            views.1.animator().setAlphaValue(content);
            views.2.animator().setAlphaValue(label);
        });
        self.look = look;
    }

    /// The parts at the card's size.
    fn end_size(&self) {
        let bounds = NSRect::new(NSPoint::ZERO, NSSize::new(CARD_W, self.h));
        self.view.setFrameSize(bounds.size);
        self.view.setBoundsSize(bounds.size);
        for part in &self.parts {
            part.setFrame(bounds);
        }
        self.content.setFrame(bounds);
        self.content.setBoundsSize(bounds.size);
    }

    /// Finishes the capsule-to-card morph: everything back to card size.
    fn end_grow(&mut self) {
        self.grow = None;
        self.placed.set([f64::NAN; 8]);
        let bounds = NSRect::new(NSPoint::ZERO, NSSize::new(CARD_W, self.h));
        for part in &self.parts {
            part.setFrame(bounds);
        }
        self.content.setFrame(bounds);
        for v in [&*self.icon as &NSView, &self.time, &self.face] {
            v.setAlphaValue(1.0);
        }
    }

    /// A drawn follower of a group drag keeps its full material (glass and all;
    /// only three are ever drawn) but rides without squash and stretch.
    fn set_light(&mut self, on: bool) {
        if self.light == on {
            return;
        }
        self.light = on;
    }

    /// Fades the whole card out and takes it out of the render tree (no blur, no
    /// edges, nothing to composite), or brings it back.
    ///
    /// Never by fading: a card that leaves the render tree first travels to
    /// where it is covered (under a stack's top cards) and goes when it comes to
    /// rest there (`tick`), or at once (`at_once`) when it is already covered;
    /// one that comes back is whole from its first frame, still covered, and
    /// travels out from there.
    fn set_parked(&mut self, on: bool, at_once: bool) {
        if self.parked.get() == on {
            if on && at_once && !self.view.isHidden() {
                self.view.setHidden(true);
            }
            return;
        }
        self.parked.set(on);
        if on {
            if at_once {
                self.view.setHidden(true);
            }
        } else {
            self.view.setAlphaValue(self.fade);
            self.view.setHidden(self.culled);
        }
    }

    /// Takes a far off-screen list row out of the render tree, or puts it back;
    /// it is out of sight either way, so there is nothing to fade.
    /// Returns whether it changed.
    fn set_culled(&mut self, on: bool) -> bool {
        if self.culled == on {
            return false;
        }
        self.culled = on;
        self.view.setHidden(on || self.parked.get());
        // Out of sight a row lets go of its glass, so even the system's layout
        // passes skip it; it gets it back, under the tint, when it comes near.
        let glass = &self.parts[0];
        if on {
            glass.removeFromSuperview();
        } else if unsafe { glass.superview() }.is_none() {
            self.view.addSubview_positioned_relativeTo(
                glass,
                NSWindowOrderingMode::Below,
                Some(&self.face),
            );
        }
        // Whatever moved while it was hidden is applied when it shows.
        self.placed.set([f64::NAN; 8]);
        true
    }

    /// The carried card casts a soft shadow; set down, it lets go of it.
    fn set_lifted(&mut self, on: bool) {
        if self.lifted != on {
            self.lifted = on;
            self.edges.set_lifted(on);
        }
    }

    /// Shows all of the card's text.
    fn set_muted(&mut self, on: bool) {
        self.set_text(if on { 0.0 } else { 1.0 });
    }

    /// Shows this share of the card's text: a card behind the top of a stack
    /// shows none, and lets it show as the stack opens, with the openness.
    fn set_text(&mut self, a: f64) {
        if (self.text - a).abs() < 1e-3 {
            return;
        }
        self.text = a;
        self.muted = a <= 0.0;
        if self.look == Look::Solid {
            self.content.setAlphaValue(a);
        }
    }

    /// The view's opacity as its stack sets it. Only changes are applied, so a
    /// card fading in or out on its own (new, removed) is left to that fade.
    fn set_fade(&mut self, a: f64) {
        if self.removing || (self.fade - a).abs() < 1e-3 {
            return;
        }
        self.fade = a;
        self.view.setAlphaValue(a);
    }

    /// Places the view; on the overlay the canvas's offset is added.
    fn apply_frame(&self, overlay_dy: f64) {
        let b = &self.body;
        let dy = if self.space == Space::Overlay {
            overlay_dy
        } else {
            0.0
        };
        if let Some((t, from)) = self.grow {
            self.placed.set([f64::NAN; 8]);
            // Capsule → card: the frame grows, the typed text (now the title) slides
            // to its place, the colour and the rest of the card fade in.
            let lerp = |a: f64, b: f64| a + (b - a) * t;
            let (w, h) = (lerp(from.width, CARD_W), lerp(from.height, self.h));
            self.view.setFrameCenterRotation(0.0);
            self.view
                .setFrame(NSRect::new(NSPoint::new(b.x, b.y + dy), NSSize::new(w, h)));
            self.view.setBoundsSize(NSSize::new(w, h));
            for part in &self.parts {
                part.setFrame(NSRect::new(NSPoint::ZERO, NSSize::new(w, h)));
            }
            self.cut_shadows(w, h, self.scale);
            // Where the title sits so that it covers the text in the field.
            let start = (
                FIELD_TEXT_X - TEXT_X,
                (from.height - 20.0) / 2.0 + 1.0 - self.title.frame().origin.y,
            );
            self.content.setFrame(NSRect::new(
                NSPoint::new(lerp(start.0, 0.0), lerp(start.1, 0.0)),
                NSSize::new(CARD_W, self.h),
            ));
            self.content.setBoundsSize(NSSize::new(CARD_W, self.h));
            for v in [&*self.icon as &NSView, &self.time, &self.face] {
                v.setAlphaValue(t);
            }
            return;
        }
        let s = self.scale;
        let space = match self.space {
            Space::Canvas => 0.0,
            Space::Doc(i) => 1.0 + i as f64,
            Space::Overlay => 9.0,
        };
        let key = [
            b.x,
            b.y + dy,
            0.0,
            s,
            b.vx,
            b.vy,
            space,
            f64::from(self.light),
        ];
        if self.placed.replace(key) == key {
            return;
        }
        let (sx, sy) = (1.0, 1.0);
        let (w, h) = (CARD_W * s * sx, self.h * s * sy);
        self.view.setFrameCenterRotation(0.0);
        self.view.setFrame(NSRect::new(
            NSPoint::new(b.x + (CARD_W - w) / 2.0, b.y + dy + (self.h - h) / 2.0),
            NSSize::new(w, h),
        ));
        // Scale by sizing the parts, not the card's bounds: the blur layer ignores
        // bounds scaling and would draw full-size from the card's top-left corner.
        // Only the text scales, through the content view's own bounds.
        let size = NSSize::new(w, h);
        self.view.setBoundsSize(size);
        let local = NSRect::new(NSPoint::ZERO, size);
        for part in &self.parts {
            part.setFrame(local);
        }
        self.cut_shadows(w, h, self.scale);
        self.content.setFrame(local);
        self.content.setBoundsSize(NSSize::new(CARD_W, self.h));
        // The column label a touch above the middle, the count under it.
        self.label.setFrame(NSRect::new(
            NSPoint::new(8.0 * s, h / 2.0 - 24.0 * s),
            NSSize::new(w - 16.0 * s, 30.0 * s),
        ));
        self.count.setFrame(NSRect::new(
            NSPoint::new(8.0 * s, h / 2.0 + 6.0 * s),
            NSSize::new(w - 16.0 * s, 16.0 * s),
        ));
    }

    /// Fits the edge layers to a `w` × `h` card, when its size has changed.
    /// Its corners too: a smaller card has a smaller radius everywhere (tint,
    /// backdrop, both edges, the selection ring), as if the whole card scaled.
    /// The corners follow the card's scale, not its squash, so they hold still
    /// while it moves.
    fn cut_shadows(&self, w: f64, h: f64, scale: f64) {
        let scale_changed = self.corner_scale.replace(scale) != scale;
        if self.shadow_size.replace((w, h)) != (w, h) || scale_changed {
            self.edges.layout_scaled(w, h, scale);
        }
        if scale_changed {
            self.face.set_corner_scale(scale);
            style::set_blur_corners(&self.parts[0], scale);
        }
    }

    /// Point-in-card test.
    fn contains(&self, p: NSPoint) -> bool {
        let b = &self.body;
        let (cx, cy) = (b.x + CARD_W / 2.0, b.y + self.h / 2.0);
        let (lx, ly) = (p.x - cx, p.y - cy);
        lx.abs() <= self.scale * CARD_W / 2.0 && ly.abs() <= self.scale * self.h / 2.0
    }
}

/// Moves a card's view to another parent, keeping it where it is on screen.
fn relocate(card: &mut Card, to: Space, board: &Board) {
    if card.space == to {
        return;
    }
    let (ax, ay) = board.offset(card.space);
    let (bx, by) = board.offset(to);
    let (dx, dy) = (ax - bx, ay - by);
    let b = &mut card.body;
    b.x += dx;
    b.tx += dx;
    b.y += dy;
    b.ty += dy;
    let parent = board.parent(to);
    motion::quietly(|| {
        card.view.removeFromSuperview();
        parent.addSubview(&card.view);
    });
    card.space = to;
    board.restack_due.set(true);
    card.apply_frame(board.overlay_dy.get());
}

/// A card at rest on the overlay goes into its home view.
fn land(card: &mut Card, board: &Board) {
    let home = card.home;
    relocate(card, home, board);
}

/// Card text layout: left inset, and where the meta line and the title sit.
pub(crate) const TEXT_X: f64 = 14.0;
pub(crate) const META_Y: f64 = CARD_H - 47.0;
pub(crate) const TITLE_Y: f64 = CARD_H - 31.0;

/// A card's text: glyph top-left, `···` top-right, then the meta line over a bold
/// title near the bottom, all in dark tones of the card's hue. The board's cards
/// and the task panel's opening and closing face are built from the same.
pub(crate) struct Face {
    pub content: Retained<FlippedView>,
    pub icon: Retained<NSView>,
    pub time: Retained<NSTextField>,
    pub title: Retained<NSTextField>,
    /// The task's tags as Finder-style dots on the meta line.
    pub dots: Retained<objc2_app_kit::NSImageView>,
}

/// A task's fixed random seed (its id's random tail).
fn seed_of(id: TaskId) -> u64 {
    let s = id.0.as_u128();
    (s ^ (s >> 64)) as u64
}

pub(crate) fn card_face(mtm: MainThreadMarker, id: TaskId, title: &str, hue: usize) -> Face {
    let ink = style::text(hue);
    let content = FlippedView::new(mtm, NSRect::new(NSPoint::ZERO, NSSize::new(CARD_W, CARD_H)));
    content.setWantsLayer(true);
    content.setLayerUsesCoreImageFilters(true);

    // The glyph as a cached bitmap on a plain layer: an image view would
    // rasterise the vector symbol again on every layer update, for every card.
    let icon = card_icon(mtm, style::glyph_of(id), hue);

    // No "···": nothing on a card that does not do something.

    // Meta: small, medium weight, tabular digits, opened up a touch and well
    // below the title in contrast, so the two never compete.
    let time = text_label(mtm, "", 11.0, unsafe { NSFontWeightMedium });
    time.setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(
        11.0,
        unsafe { NSFontWeightMedium },
    )));
    // The running timer: top right, in line with the glyph.
    time.setAlignment(NSTextAlignment::Right);
    time.setFrame(NSRect::new(
        NSPoint::new(CARD_W - TEXT_X - 90.0, 14.0 + (22.0 - 14.0) / 2.0),
        NSSize::new(90.0, 14.0),
    ));
    time.setTextColor(Some(&objc2_app_kit::NSColor::tertiaryLabelColor()));

    // Title: two steps up in size, semibold, tracked in a little as display text
    // is, nearly full ink.
    let title_label = text_label(mtm, "", 13.0, unsafe { objc2_app_kit::NSFontWeightRegular });
    title_label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    title_label.setFrame(NSRect::new(
        NSPoint::new(TEXT_X, TITLE_Y),
        NSSize::new(CARD_W - 2.0 * TEXT_X, 20.0),
    ));
    title_label.setTextColor(Some(&ink));
    set_title(&title_label, title);
    let title = title_label;

    // The tag dots on the meta line (the time is gone from the card; its place
    // shows the tags, and only a running timer's dot in the label).
    let dots = objc2_app_kit::NSImageView::new(mtm);
    dots.setFrame(NSRect::new(
        NSPoint::new(TEXT_X, META_Y),
        NSSize::new(CARD_W - 2.0 * TEXT_X, 14.0),
    ));
    dots.setImageAlignment(objc2_app_kit::NSImageAlignment::AlignLeft);
    dots.setImageScaling(objc2_app_kit::NSImageScaling::ScaleNone);
    for v in [&*icon as &NSView, &time, &title, &dots] {
        content.addSubview(v);
    }
    Face {
        content,
        icon,
        time,
        title,
        dots,
    }
}

/// The card's icon as drawn: a 32 pt backing of the card's colour (corners 10,
/// so on a cover it rims the tile), and on it the glyph in a 24 pt tile of 10%
/// white, corners 6.
pub(crate) fn card_icon(mtm: MainThreadMarker, glyph: &str, hue: usize) -> Retained<NSView> {
    let back = FlippedView::new(mtm, NSRect::new(NSPoint::new(10.0, 10.0), NSSize::new(32.0, 32.0)));
    back.setWantsLayer(true);
    if let Some(layer) = back.layer() {
        style::round(&layer, 10.0);
    }

    let tile = FlippedView::new(mtm, NSRect::new(NSPoint::new(4.0, 4.0), NSSize::new(24.0, 24.0)));
    tile.setWantsLayer(true);
    if let Some(layer) = tile.layer() {
        style::round(&layer, 6.0);
    }
    style::themed_bg(&tile, style::faint_fill);
    if false {
    }
    let g = style::glyph_view(mtm, glyph, hue);
    g.setFrame(NSRect::new(NSPoint::new(5.0, 5.0), NSSize::new(14.0, 14.0)));
    g.setAlphaValue(0.6);
    tile.addSubview(&g);
    back.addSubview(&tile);
    Retained::into_super(back)
}

/// Tracking of a card's title and of its meta line, in points.
const TITLE_KERN: f64 = 0.0;
const META_KERN: f64 = 0.15;

/// A card's title, tracked.
pub(crate) fn set_title(label: &NSTextField, text: &str) {
    style::set_tracked(label, text, TITLE_KERN);
    fit_title(label);
}

/// A long title wraps by words onto a second line (cut with an ellipsis after
/// that), growing up from the same bottom edge; the meta line above it moves up
/// by the same. One-line titles sit exactly where they always did.
fn fit_title(label: &NSTextField) {
    if let Some(cell) = label.cell() {
        cell.setWraps(true);
        cell.setUsesSingleLineMode(false);
        cell.setTruncatesLastVisibleLine(true);
    }
    label.setMaximumNumberOfLines(4);
    label.setLineBreakMode(NSLineBreakMode::ByWordWrapping);
    let width = CARD_W - 2.0 * TEXT_X;
    label.setPreferredMaxLayoutWidth(width + 4.0);
    // 16 pt lines, top-aligned under the icon (as in the design).
    let text = label.stringValue().to_string();
    let para = objc2_app_kit::NSMutableParagraphStyle::new();
    para.setMinimumLineHeight(16.0);
    para.setMaximumLineHeight(16.0);
    para.setLineBreakMode(NSLineBreakMode::ByWordWrapping);
    let attrs = objc2_foundation::NSMutableDictionary::<objc2_foundation::NSAttributedStringKey, objc2::runtime::AnyObject>::new();
    unsafe {
        if let Some(f) = label.font() {
            attrs.insert(objc2_app_kit::NSFontAttributeName, &*Retained::into_super(Retained::into_super(f)));
        }
        if let Some(c) = label.textColor() {
            attrs.insert(objc2_app_kit::NSForegroundColorAttributeName, &*Retained::into_super(c));
        }
        attrs.insert(objc2_app_kit::NSParagraphStyleAttributeName, &*Retained::into_super(Retained::into_super(para)));
        let a = objc2_foundation::NSAttributedString::new_with_attributes(&NSString::from_str(&text), &attrs);
        label.setAttributedStringValue(&a);
    }
    label.setFrame(NSRect::new(NSPoint::new(TEXT_X - 2.0, 46.0), NSSize::new(width + 4.0, 66.0)));
}

/// A card's height: icon (or cover and icon), the title's lines, the margin.
fn card_height(mtm: MainThreadMarker, title: &str, covered: bool) -> f64 {
    thread_local! {
        static LINES: RefCell<std::collections::HashMap<String, usize>> = Default::default();
    }
    let known = LINES.with(|l| l.borrow().get(title).copied());
    let lines = known.unwrap_or_else(|| {
        let l = text_label(mtm, "", 13.0, unsafe { objc2_app_kit::NSFontWeightRegular });
        set_title(&l, title);
        // The label's cell keeps 2 pt on each side of its text.
        let n = measure_lines(&l, CARD_W - 2.0 * TEXT_X).0.clamp(1, 4);
        LINES.with(|c| c.borrow_mut().insert(title.to_string(), n));
        n
    });
    let (top, bottom) = if covered { (78.0, 12.0) } else { (46.0, 14.0) };
    top + 16.0 * lines as f64 + bottom
}

/// A card's cover: the first image the note shows (`![…](path)`), if the file
/// is there. Relative paths are taken from the notes folder.
fn cover_of(notes: &str) -> Option<std::path::PathBuf> {
    use std::path::PathBuf;
    let at = notes.find("![")?;
    let rest = &notes[at..];
    let open = rest.find("](")? + 2;
    let close = rest[open..].find(')')? + open;
    let raw = rest[open..close].trim().trim_start_matches("file://").replace("%20", " ");
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let path = if let Some(r) = raw.strip_prefix("~/") {
        home.join(r)
    } else if raw.starts_with('/') {
        PathBuf::from(raw)
    } else {
        let dir = std::env::var_os("YATT_NOTES").map(PathBuf::from).unwrap_or_else(|| {
            std::env::var_os("YATT_DB")
                .and_then(|db| PathBuf::from(db).parent().map(|p| p.join("notes")))
                .unwrap_or_else(|| home.join("Library/Application Support/yatt/notes"))
        });
        dir.join(raw)
    };
    path.is_file().then_some(path)
}

fn cover_view(mtm: MainThreadMarker) -> Retained<NSView> {
    // Only the top corners are round: the picture is a radius taller than the
    // strip that shows it, so its bottom corners are cut off.
    let strip = FlippedView::new(mtm, NSRect::new(NSPoint::ZERO, NSSize::new(CARD_W, style::COVER_H)));
    strip.setWantsLayer(true);
    if let Some(layer) = strip.layer() {
        layer.setMasksToBounds(true);
    }
    let picture = FlippedView::new(mtm, NSRect::new(NSPoint::ZERO, NSSize::new(CARD_W, style::COVER_H + style::CARD_RADIUS)));
    picture.setWantsLayer(true);
    if let Some(layer) = picture.layer() {
        style::round(&layer, style::CARD_RADIUS);
        layer.setMasksToBounds(true);
        layer.setContentsGravity(unsafe { objc2_quartz_core::kCAGravityResizeAspectFill });
    }
    strip.addSubview(&picture);
    // The icon's rim is a hole cut in the picture (4 pt round the tile), not a
    // painted ring: whatever the card's colour or glass shows through it.
    if let Some(layer) = strip.layer() {
        use objc2_core_graphics::CGMutablePath;
        let mask = objc2_quartz_core::CAShapeLayer::new();
        mask.setFrame(NSRect::new(NSPoint::ZERO, NSSize::new(CARD_W, style::COVER_H)));
        let path = CGMutablePath::new();
        unsafe {
            CGMutablePath::add_rect(Some(&path), std::ptr::null(), NSRect::new(NSPoint::ZERO, NSSize::new(CARD_W, style::COVER_H)));
            CGMutablePath::add_rounded_rect(
                Some(&path),
                std::ptr::null(),
                NSRect::new(NSPoint::new(10.0, 42.0), NSSize::new(32.0, 32.0)),
                10.0,
                10.0,
            );
        }
        mask.setPath(Some(&path));
        mask.setFillRule(unsafe { objc2_quartz_core::kCAFillRuleEvenOdd });
        unsafe { layer.setMask(Some(&mask)) };
    }
    strip.setHidden(true);
    Retained::into_super(strip)
}

fn set_cover(view: &NSView, path: Option<&std::path::Path>) {
    use objc2::AnyThread;
    let Some(layer) = view.subviews().firstObject().and_then(|p| p.layer()) else { return };
    let image = path.and_then(|p| {
        objc2_app_kit::NSImage::initWithContentsOfFile(
            objc2_app_kit::NSImage::alloc(),
            &NSString::from_str(&p.to_string_lossy()),
        )
    });
    unsafe { layer.setContents(image.as_deref().map(|i| i.as_ref() as &objc2::runtime::AnyObject)) };
}

/// Icon and title under the cover, when there is one.
fn place_face(icon: &NSView, check: &NSView, title: &NSTextField, covered: bool, h: f64) {
    let (iy, ty) = if covered { (46.0, 78.0) } else { (14.0, 46.0) };
    icon.setFrameOrigin(NSPoint::new(10.0, iy - 4.0));
    check.setFrameOrigin(NSPoint::new(14.0, iy));
    // The label's cell keeps 2 pt each side: the text itself starts at TEXT_X.
    title.setFrame(NSRect::new(
        NSPoint::new(TEXT_X - 2.0, ty),
        NSSize::new(CARD_W - 2.0 * TEXT_X + 4.0, (h - ty - 4.0).max(16.0)),
    ));
}

/// A card's meta line, tracked.
pub(crate) fn set_meta(label: &NSTextField, text: &str) {
    style::set_tracked(label, text, META_KERN);
}

/// A running timer's time, top right on the card: fades in when it starts and
/// out when it stops; while it runs only its text changes.
pub(crate) fn set_card_timer(label: &NSTextField, text: Option<String>) {
    use objc2_quartz_core::{CABasicAnimation, CAMediaTiming};
    // On while it has text that is not fading out.
    let shown = !label.stringValue().to_string().is_empty()
        && label.layer().is_none_or(|l| l.opacity() > 0.5);
    label.setWantsLayer(true);
    let fade = |from: f64, to: f64| {
        let a = CABasicAnimation::animationWithKeyPath(Some(objc2_foundation::ns_string!("opacity")));
        unsafe {
            a.setFromValue(Some(&objc2_foundation::NSNumber::new_f64(from)));
            a.setToValue(Some(&objc2_foundation::NSNumber::new_f64(to)));
        }
        a.setDuration(0.25);
        a
    };
    match text {
        Some(t) => {
            set_meta(label, &t);
            if !shown {
                if let Some(layer) = label.layer() {
                    layer.setOpacity(1.0);
                    layer.addAnimation_forKey(&fade(0.0, 1.0), Some(objc2_foundation::ns_string!("timer")));
                }
            }
        }
        None if shown => {
            if let Some(layer) = label.layer() {
                // The text stays until it has faded.
                layer.addAnimation_forKey(&fade(1.0, 0.0), Some(objc2_foundation::ns_string!("timer")));
                layer.setOpacity(0.0);
                let weak = objc2::rc::Weak::from_retained(&objc2::Message::retain(label));
                let block = block2::RcBlock::new(move |_t: std::ptr::NonNull<objc2_foundation::NSTimer>| {
                    if let Some(l) = weak.load() {
                        if l.layer().is_none_or(|ly| ly.opacity() < 0.5) {
                            l.setStringValue(&NSString::from_str(""));
                        }
                    }
                });
                unsafe {
                    objc2_foundation::NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.27, false, &block);
                }
            } else {
                label.setStringValue(&NSString::from_str(""));
            }
        }
        None => {}
    }
}

/// Puts the tag dots right after the title's last line (centred on it), as one
/// run with the text. A title that would leave no room for them on its line (or
/// a third line) steps down in size, one step at a time; the tags are never cut.
pub(crate) fn place_dots(title: &NSTextField, dots: &objc2_app_kit::NSImageView, has_tags: bool) {
    // The redesign shows no tags on cards.
    let _ = (title, has_tags);
    dots.setHidden(true);
    if true {
        return;
    }
    let (width, gap) = (CARD_W - 2.0 * TEXT_X, 7.0);
    // The dots' width (the image carries a 1 pt margin).
    let dots_w = dots.image().map_or(0.0, |i| i.size().width);
    let sizes: &[f64] = if has_tags { &[15.0, 14.0, 13.0] } else { &[15.0] };
    let mut placed = None;
    for (k, size) in sizes.iter().enumerate() {
        title.setFont(Some(&NSFont::systemFontOfSize_weight(*size, unsafe { NSFontWeightMedium })));
        style::refresh_tracked(title, TITLE_KERN);
        fit_title(title);
        if !has_tags {
            return;
        }
        let (lines, last_end, last_mid, line_h) = measure_lines(title, width);
        let fits = lines <= 2 && last_end + gap + dots_w <= width;
        if fits {
            placed = Some((last_end, last_mid, true));
            break;
        }
        if k == sizes.len() - 1 {
            // Cut to two lines: the dots sit at the end of the second.
            placed = Some((last_end, last_mid - line_h * lines.saturating_sub(2) as f64, false));
        }
    }
    let Some((end, mid, fits)) = placed else { return };
    let f = title.frame();
    // Out of room even at the smallest size: the text yields (a narrower label
    // wraps and cuts earlier), the dots stay at the end of the line.
    let x = if fits {
        TEXT_X + end + gap
    } else {
        title.setFrame(NSRect::new(f.origin, NSSize::new(width - dots_w - gap, f.size.height)));
        TEXT_X + width - dots_w
    };
    let h = dots.image().map_or(14.0, |i| i.size().height);
    dots.setFrame(NSRect::new(
        NSPoint::new(x, f.origin.y + mid - h / 2.0),
        NSSize::new(dots_w, h),
    ));
}

/// How many lines the title takes at `width`, where the last one ends (x), and its
/// middle (y), from the top of the label.
fn measure_lines(title: &NSTextField, width: f64) -> (usize, f64, f64, f64) {
    use objc2::AnyThread;
    use objc2_app_kit::{NSLayoutManager, NSTextContainer, NSTextStorage};
    let attr = title.attributedStringValue();
    let storage = NSTextStorage::new();
    storage.setAttributedString(&attr);
    let lm = NSLayoutManager::new();
    let tc = unsafe {
        NSTextContainer::initWithSize(NSTextContainer::alloc(), NSSize::new(width, 10_000.0))
    };
    tc.setLineFragmentPadding(0.0);
    lm.addTextContainer(&tc);
    storage.addLayoutManager(&lm);
    unsafe { lm.ensureLayoutForTextContainer(&tc) };
    let total = unsafe { lm.numberOfGlyphs() };
    let (mut lines, mut end, mut mid, mut line_h) = (0, 0.0, 10.0, 18.0);
    let mut g = 0;
    while g < total {
        let mut range = objc2_foundation::NSRange::new(0, 0);
        let used = unsafe { lm.lineFragmentUsedRectForGlyphAtIndex_effectiveRange(g, &mut range) };
        lines += 1;
        end = used.origin.x + used.size.width;
        line_h = used.size.height;
        // The optical centre of the line: halfway between the middles of the
        // lowercase and the capitals, up from the baseline.
        let base = unsafe { lm.locationForGlyphAtIndex(g) }.y;
        let (xh, ch) = title.font().map_or((7.0, 10.0), |f| (f.xHeight(), f.capHeight()));
        mid = used.origin.y + base - (xh + ch) / 4.0;
        g = (range.location + range.length).max(g + 1);
    }
    (lines.max(1), end, mid, line_h)
}

/// The tags as Finder's tag dots: small filled circles in the tags' colours, each
/// next one over the one before it with a ring cut out round it; the names are
/// the tooltip.
pub(crate) fn set_tag_dots(view: &objc2_app_kit::NSImageView, tags: &[String], hue: usize) {
    if tags.is_empty() {
        view.setImage(None);
        view.setToolTip(None);
        return;
    }
    const D: f64 = 12.0;
    const STEP: f64 = 8.0;
    let colors: Vec<Retained<objc2_app_kit::NSColor>> =
        tags.iter().take(6).map(|t| style::swatch(style::tag_hue(t))).collect();
    let rim = style::text(hue).colorWithAlphaComponent(0.15);
    let n = colors.len();
    let width = D + STEP * (n as f64 - 1.0);
    let block = block2::RcBlock::new(move |_rect: NSRect| {
        // From the last to the first, so the first lies on top.
        for i in (0..n).rev() {
            let r = NSRect::new(NSPoint::new(1.0 + STEP * i as f64, 1.0), NSSize::new(D, D));
            // The cut-out: a little wider than the dot, clearing what lies under it.
            if i + 1 < n {
                if let Some(ctx) = objc2_app_kit::NSGraphicsContext::currentContext() {
                    ctx.saveGraphicsState();
                    ctx.setCompositingOperation(objc2_app_kit::NSCompositingOperation::Clear);
                    let cut = NSRect::new(
                        NSPoint::new(r.origin.x - 1.5, r.origin.y - 1.5),
                        NSSize::new(D + 3.0, D + 3.0),
                    );
                    objc2_app_kit::NSBezierPath::bezierPathWithOvalInRect(cut).fill();
                    ctx.restoreGraphicsState();
                }
            }
            colors[i].setFill();
            let dot = objc2_app_kit::NSBezierPath::bezierPathWithOvalInRect(r);
            dot.fill();
            rim.setStroke();
            dot.setLineWidth(0.75);
            dot.stroke();
        }
        objc2::runtime::Bool::YES
    });
    let image = objc2_app_kit::NSImage::imageWithSize_flipped_drawingHandler(
        NSSize::new(width + 2.0, D + 2.0),
        false,
        &block,
    );
    view.setImage(Some(&image));
    view.setToolTip(Some(&NSString::from_str(&tags.join(", "))));
}

pub(crate) fn refresh_title(label: &NSTextField) {
    style::refresh_tracked(label, TITLE_KERN);
}

pub(crate) fn refresh_meta(label: &NSTextField) {
    style::refresh_tracked(label, META_KERN);
}

/// The card's meta line: tracked time, a dot while it runs, a pencil if it has notes.
pub(crate) fn time_text(snap: &CardSnap) -> String {
    let notes = if snap.notes.trim().is_empty() {
        ""
    } else {
        "  ·  ✎"
    };
    format!(
        "{}{}{}",
        if snap.tracking { "● " } else { "" },
        format_duration(snap.total_ms),
        notes
    )
}

/// "1 задача", "3 задачи", "5 задач".
fn tasks_count(n: usize) -> String {
    let word = match (n % 10, n % 100) {
        (1, r) if r != 11 => "задача",
        (2..=4, r) if !(12..=14).contains(&r) => "задачи",
        _ => "задач",
    };
    format!("{n} {word}")
}

fn text_label(mtm: MainThreadMarker, text: &str, size: f64, weight: f64) -> Retained<NSTextField> {
    let l = NSTextField::labelWithString(&NSString::from_str(text), mtm);
    l.setFont(Some(&NSFont::systemFontOfSize_weight(size, weight)));
    l
}

/// A card as the canvas draws it (glass, tint, edges, glyph, time, title), for the
/// settings' preview: the same parts in the same order, only without a board.
pub(crate) struct CardPreview {
    pub view: Retained<FlippedView>,
    glass: Retained<NSView>,
    face: Retained<FillView>,
    content: RefCell<Retained<FlippedView>>,
    id: TaskId,
    title: String,
    mtm: MainThreadMarker,
}

impl CardPreview {
    pub fn new(mtm: MainThreadMarker, title: &str, hue: usize) -> Self {
        let id = TaskId::new();
        let bounds = NSRect::new(NSPoint::ZERO, NSSize::new(CARD_W, CARD_H));
        let view = FlippedView::new(mtm, bounds);
        view.setAutoresizesSubviews(false);
        view.setWantsLayer(true);
        let face = FillView::new(
            mtm,
            Fill::Card {
                hue,
                tracking: false,
                selected: false,
            },
        );
        face.setFrame(bounds);
        let glass = style::card_blur(mtm);
        style::tint_glass(&glass, hue);
        glass.setFrame(bounds);
        let content = Self::face_for(mtm, id, title, hue);
        let edges = style::Edges::new(mtm);
        for v in [&*edges.lift, &edges.ring, &edges.outer, &glass, &face, &edges.inner, &content] {
            view.addSubview(v);
        }
        Self {
            view,
            glass,
            face,
            content: RefCell::new(content),
            id,
            title: title.to_string(),
            mtm,
        }
    }

    fn face_for(mtm: MainThreadMarker, id: TaskId, title: &str, hue: usize) -> Retained<FlippedView> {
        let Face { content, dots, time, title, .. } = card_face(mtm, id, title, hue);
        set_tag_dots(&dots, &["дизайн".to_string()], hue);
        place_dots(&title, &dots, true);
        // A running timer, top right, as on the board.
        set_meta(&time, "0:12:40");
        content
    }

    /// Eases to the card's colour (text and glyph included).
    pub fn set_hue(&self, hue: usize, eased: bool) {
        if eased {
            crate::motion::soften(&self.glass);
        }
        style::tint_glass(&self.glass, hue);
        self.face.set_fill(Fill::Card {
            hue,
            tracking: false,
            selected: false,
        });
        let new = Self::face_for(self.mtm, self.id, &self.title, hue);
        let old = self.content.replace(new.clone());
        self.view.replaceSubview_with(&old, &new);
    }
}

/// The header's bottom hairline stays clear of its backing.
fn px_hair() -> f64 {
    0.67
}
