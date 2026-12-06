//! The notes editor, native: an NSTextView holding the Markdown text, styled live
//! (headings, emphasis, code, #tags, checklist lines) by `mdspans`. Same API as the
//! web editor in `editor.rs`: the notes come back as `EditorMsg::Notes` under the key
//! of the task they were typed into, debounced; ⌘Z is the text view's own undo.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, NSObject, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel,
};
use objc2_app_kit::NSStringDrawing;
use objc2_app_kit::{
    NSBackgroundColorAttributeName, NSColor, NSFont, NSFontAttributeName,
    NSForegroundColorAttributeName, NSKernAttributeName, NSMutableParagraphStyle, NSObliquenessAttributeName,
    NSParagraphStyleAttributeName, NSScrollView, NSStrikethroughStyleAttributeName, NSTextDelegate,
    NSTextView, NSTextViewDelegate, NSView,
};
use objc2_core_graphics::CGMutablePath;
use objc2_foundation::{
    NSAttributedStringKey, NSDictionary, NSNotification, NSNumber, NSPoint, NSRange, NSRect,
    NSSize, NSString, NSTimer,
};

use objc2_quartz_core::{
    CABasicAnimation, CALayer, CAMediaTiming, CAMediaTimingFunction, CAShapeLayer,
    kCALineCapRound, kCAMediaTimingFunctionEaseOut,
};
use objc2_foundation::ns_string;

use crate::editor::EditorMsg;
use crate::mdspans::{Kind, Span, parse};
use crate::style;

const BODY: f64 = 14.0;
const DEBOUNCE: f64 = 0.4;

pub struct State {
    key: RefCell<String>,
    on_msg: Box<dyn Fn(EditorMsg)>,
    /// A change not sent yet.
    dirty: Cell<bool>,
    /// Loading text from outside: not an edit.
    applying: Cell<bool>,
    ink: RefCell<Retained<NSColor>>,
    tag_colors: RefCell<HashMap<String, (u8, u8, u8)>>,
    timer: RefCell<Option<Retained<NSTimer>>>,
    text: RefCell<Option<Retained<NotesTextView>>>,
    heading: RefCell<Option<(Retained<objc2_app_kit::NSTextField>, Retained<crate::classes::FillView>)>>,
    boxes: RefCell<Vec<BoxLayer>>,
    /// Decoded images by their URL (None: not decodable).
    images: RefCell<HashMap<String, Option<Retained<objc2_app_kit::NSImage>>>>,
    image_layers: RefCell<Vec<Retained<CALayer>>>,
    bullet_layers: RefCell<Vec<Retained<CALayer>>>,
    /// The images shown: where their text starts, the URL and the size they take.
    image_slots: RefCell<Vec<(usize, usize, String, f64, f64)>>,
    /// Where each picture is shown: its frame and the range of its Markdown.
    image_hits: RefCell<Vec<(NSRect, usize, usize)>>,
    /// Where each shown checkbox is, and the index of its state character.
    hits: RefCell<Vec<(NSRect, usize)>>,
    /// The checkbox clicked last (for a Shift-click range).
    last_box: Cell<Option<usize>>,
    /// Capsule mode: ↩ sends (the argument: ⌘ held), the text never goes to the app as
    /// notes, and lines are tight.
    submit: RefCell<Option<Box<dyn Fn(bool)>>>,
    /// The text changed (the capsule may need another height).
    on_change: RefCell<Option<Box<dyn Fn()>>>,
    compact: Cell<bool>,
    /// The checkbox the button went down on (ticks on release).
    pressed_box: Cell<Option<usize>>,
    /// Our own edit in progress: the guard of the atomic markers stands aside.
    internal: Cell<bool>,
    /// The document is `title + "\n" + notes`: the first line is the task's
    /// title, part of the same text (selection and undo cover it). The title
    /// line itself always stays — deleting the newline parts the first notes
    /// line onto it, and an emptied document reloads the stored title.
    title_line: Cell<bool>,
}

/// One checkbox's layers: ring, accent fill and the tick drawn as a path.
pub(crate) struct BoxLayer {
    pub root: Retained<CALayer>,
    pub fill: Retained<CALayer>,
    pub ring: Retained<CAShapeLayer>,
    pub tick: Retained<CAShapeLayer>,
    pub checked: Cell<bool>,
}

pub(crate) const BOX: f64 = 18.0;
/// The room over a checklist for its «Подзадачи» heading.
const HEADING_ROOM: f64 = 33.0;
/// What a collapsed `- ` takes in the line.
const BULLET_W: f64 = 18.0;
/// The height of a checklist line.
const BOX_LINE: f64 = 20.0;
/// What a collapsed `- [ ] ` takes in the line.
const BOX_W: f64 = 32.0;

pub struct PinIvars {
    pinned: Cell<bool>,
}

define_class!(
    /// A clip view that, while `pinned`, never scrolls: the capsule's text shows from
    /// its top, however the text view tries to bring the caret into view (it did so
    /// for a frame, before the capsule had grown to hold the new line).
    // SAFETY: NSClipView has no subclassing requirements; no Drop impl.
    #[unsafe(super(objc2_app_kit::NSClipView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = PinIvars]
    pub struct PinClip;

    impl PinClip {
        #[unsafe(method(constrainBoundsRect:))]
        fn constrain_bounds_rect(&self, proposed: NSRect) -> NSRect {
            let mut r: NSRect = unsafe { msg_send![super(self), constrainBoundsRect: proposed] };
            if self.ivars().pinned.get() {
                r.origin.y = 0.0;
            }
            r
        }
    }
);

impl PinClip {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(PinIvars { pinned: Cell::new(false) });
        unsafe { msg_send![super(this), init] }
    }
}

pub struct DelegateIvars {
    state: Rc<State>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; no Drop impl.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = DelegateIvars]
    pub struct NotesDelegate;

    impl NotesDelegate {
        #[unsafe(method(textDidChange:))]
        fn text_did_change(&self, _note: &NSNotification) {
            let st = &self.ivars().state;
            if st.applying.get() {
                return;
            }
            // «[] » at the start of a line is a checklist item (not on the
            // title line, which is no Markdown).
            if let Some(text) = st.text.borrow().clone() {
                let string = text.string().to_string();
                let caret = text.selectedRange().location;
                let in_title = st.title_line.get()
                    && doc_boundary(&string).map_or(true, |b| caret <= b);
                let (ls, _) = line_range(&string, caret);
                if !in_title && caret == ls + 3 && utf16_slice(&string, ls, caret) == "[] " {
                    st.internal.set(true);
                    replace_range(&text, NSRange::new(ls, 3), "- [ ] ");
                    st.internal.set(false);
                    return;
                }
            }
            restyle(st);
            if let Some(f) = st.on_change.borrow().as_ref() {
                f();
            }
            if st.submit.borrow().is_none() {
                st.dirty.set(true);
                schedule(st);
            }
        }

        #[unsafe(method(textViewDidChangeSelection:))]
        fn selection_changed(&self, _note: &NSNotification) {
            let st = &self.ivars().state;
            if !st.applying.get() {
                restyle(st);
            }
        }

        #[unsafe(method(textView:willChangeSelectionFromCharacterRange:toCharacterRange:))]
        fn will_change_selection(&self, view: &NSTextView, old: NSRange, new: NSRange) -> NSRange {
            if new.length > 0 {
                return new;
            }
            // The checkbox is one atom: the caret stands before it or after it.
            let string = view.string().to_string();
            for (start, end) in box_markers(&self.ivars().state, &string) {
                if new.location > start && new.location < end {
                    let at = if new.location < old.location { start } else { end };
                    return NSRange::new(at, 0);
                }
            }
            new
        }

        #[unsafe(method(textView:shouldChangeTextInRange:replacementString:))]
        fn should_change(
            &self,
            view: &NSTextView,
            range: NSRange,
            _with: Option<&NSString>,
        ) -> Bool {
            let st = &self.ivars().state;
            if st.internal.get() {
                return Bool::YES;
            }
            let string = view.string().to_string();
            // The title is the first line: it stays one line (no newlines in
            // it). The newline parting it from the notes may be deleted — the
            // first notes line then glues onto the title, as asked.
            if st.title_line.get()
                && let Some(boundary) = doc_boundary(&string)
            {
                let (s, e) = (range.location, range.location + range.length);
                let with = _with.map(|w| w.to_string()).unwrap_or_default();
                if e <= boundary && with.contains(['\n', '\r']) {
                    let fixed = with.replace(['\n', '\r'], " ");
                    st.internal.set(true);
                    replace_range(view, range, &fixed);
                    st.internal.set(false);
                    return Bool::NO;
                }
            }
            // An edit that touches part of a checkbox takes all of it (a Backspace
            // after the circle turns the line plain).
            let (rs, re) = (range.location, range.location + range.length);
            for (start, end) in box_markers(st, &string) {
                let touches = if range.length == 0 {
                    false
                } else {
                    rs < end && re > start
                };
                let contains = rs <= start && re >= end;
                if touches && !contains {
                    let (from, to) = (rs.min(start), re.max(end));
                    let with = _with.map(|s| s.to_string()).unwrap_or_default();
                    replace_range(view, NSRange::new(from, to - from), &with);
                    return Bool::NO;
                }
            }
            Bool::YES
        }

        #[unsafe(method(textView:shouldSetSpellingState:range:))]
        fn should_set_spelling(&self, view: &NSTextView, value: isize, range: NSRange) -> isize {
            // No spelling marks on what is not text: hidden markers, pictures and
            // their URLs, code, tags.
            let string = view.string().to_string();
            let (rs, re) = (range.location, range.location + range.length);
            for sp in doc_spans(&self.ivars().state, &string) {
                let quiet = matches!(
                    sp.kind,
                    Kind::Hide | Kind::Bullet | Kind::Box { .. } | Kind::Image | Kind::Code | Kind::CodeBlock | Kind::Tag(_) | Kind::Marker
                );
                if quiet && rs < sp.end && re > sp.start {
                    return 0;
                }
            }
            value
        }

        #[unsafe(method(textView:doCommandBySelector:))]
        fn do_command(&self, view: &NSTextView, sel: Sel) -> Bool {
            if sel == sel!(insertNewline:) {
                let st = &self.ivars().state;
                if let Some(submit) = st.submit.borrow().as_ref() {
                    // The capsule: ↩ sends, ⇧↩ and ⌥↩ break the line.
                    let mtm = MainThreadMarker::from(self);
                    let flags = objc2_app_kit::NSApplication::sharedApplication(mtm)
                        .currentEvent()
                        .map(|e| e.modifierFlags())
                        .unwrap_or(objc2_app_kit::NSEventModifierFlags::empty());
                    if flags.contains(objc2_app_kit::NSEventModifierFlags::Shift)
                        || flags.contains(objc2_app_kit::NSEventModifierFlags::Option)
                    {
                        return Bool::new(continue_list(view));
                    }
                    submit(flags.contains(objc2_app_kit::NSEventModifierFlags::Command));
                    return Bool::YES;
                }
                // Return on the title line goes on to the notes: the title
                // itself stays one line (as Notion's page title). With no
                // boundary at all the whole document is the title — a plain
                // newline splits it again.
                let st = &self.ivars().state;
                if st.title_line.get() {
                    let string = view.string().to_string();
                    match doc_boundary(&string) {
                        Some(boundary) => {
                            let at = view.selectedRange();
                            if at.location <= boundary {
                                let to = (boundary + 1).min(string.encode_utf16().count());
                                view.setSelectedRange(NSRange::new(to, 0));
                                return Bool::YES;
                            }
                        }
                        None => return Bool::NO,
                    }
                }
                return Bool::new(continue_list(view));
            }
            if sel == sel!(cancelOperation:) {
                send_notes(&self.ivars().state);
                (self.ivars().state.on_msg)(EditorMsg::Close);
                return Bool::YES;
            }
            Bool::NO
        }
    }

    unsafe impl NSObjectProtocol for NotesDelegate {}
    unsafe impl NSTextDelegate for NotesDelegate {}
    unsafe impl NSTextViewDelegate for NotesDelegate {}
);


pub struct TextIvars {
    on_layout: RefCell<Option<Box<dyn Fn()>>>,
    on_click: RefCell<Option<Box<dyn Fn(NSPoint, bool, bool) -> bool>>>,
    /// Where the pointer is an arrow (checkboxes, pictures), not the text beam.
    cursor_rects: RefCell<Vec<NSRect>>,
    /// The side margin asked for; wider views centre a column of `MAX_TEXT_W`.
    base_x: std::cell::Cell<f64>,
    /// Shown in the title's place while the first line is empty.
    title_placeholder: std::cell::Cell<bool>,
}

/// The note's widest line, in points.
const MAX_TEXT_W: f64 = 540.0;

define_class!(
    // SAFETY: NSTextView has no extra subclassing requirements; no Drop impl.
    #[unsafe(super(NSTextView, objc2_app_kit::NSText, NSView, objc2_app_kit::NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = TextIvars]
    pub struct NotesTextView;

    impl NotesTextView {
        #[unsafe(method(layout))]
        fn layout(&self) {
            let w = self.bounds().size.width;
            let base = self.ivars().base_x.get();
            let x = base.max(((w - MAX_TEXT_W) / 2.0).round());
            let inset = self.textContainerInset();
            if (inset.width - x).abs() > 0.5 {
                self.setTextContainerInset(NSSize::new(x, inset.height));
            }
            let _: () = unsafe { msg_send![super(self), layout] };
            if let Some(f) = self.ivars().on_layout.borrow().as_ref() {
                f();
            }
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, dirty: NSRect) {
            let _: () = unsafe { msg_send![super(self), drawRect: dirty] };
            if !self.ivars().title_placeholder.get() {
                return;
            }
            let text = self.string().to_string();
            if !text.split('\n').next().unwrap_or("").is_empty() {
                return;
            }
            let font = NSFont::systemFontOfSize_weight(22.0, unsafe { objc2_app_kit::NSFontWeightSemibold });
            let color = NSColor::tertiaryLabelColor();
            let keys: [&objc2_foundation::NSString; 2] = unsafe { [NSFontAttributeName, NSForegroundColorAttributeName] };
            let vals: [&AnyObject; 2] = [&font, &color];
            let attrs = objc2_foundation::NSDictionary::from_slices(&keys, &vals);
            let origin = self.textContainerOrigin();
            let pad = unsafe { self.textContainer() }.map_or(0.0, |c| c.lineFragmentPadding());
            unsafe {
                objc2_foundation::ns_string!("Без названия").drawAtPoint_withAttributes(
                    NSPoint::new(origin.x + pad, origin.y),
                    Some(&*(&*attrs as *const _ as *const objc2_foundation::NSDictionary<objc2_foundation::NSAttributedStringKey, AnyObject>)),
                );
            }
        }

        #[unsafe(method(resetCursorRects))]
        fn reset_cursor_rects(&self) {
            let _: () = unsafe { msg_send![super(self), resetCursorRects] };
            let arrow = objc2_app_kit::NSCursor::arrowCursor();
            for r in self.ivars().cursor_rects.borrow().iter() {
                self.addCursorRect_cursor(*r, &arrow);
            }
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &objc2_app_kit::NSEvent) {
            let p = self.convertPoint_fromView(event.locationInWindow(), None);
            let hit = self
                .ivars()
                .on_click
                .borrow()
                .as_ref()
                .is_some_and(|f| f(p, event.modifierFlags().contains(objc2_app_kit::NSEventModifierFlags::Shift), false));
            if !hit {
                let _: () = unsafe { msg_send![super(self), mouseDown: event] };
            }
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &objc2_app_kit::NSEvent) {
            // A checkbox ticks on release inside it, as a button does.
            let p = self.convertPoint_fromView(event.locationInWindow(), None);
            let hit = self
                .ivars()
                .on_click
                .borrow()
                .as_ref()
                .is_some_and(|f| f(p, event.modifierFlags().contains(objc2_app_kit::NSEventModifierFlags::Shift), true));
            if !hit {
                let _: () = unsafe { msg_send![super(self), mouseUp: event] };
            }
        }
    }
);

impl NotesTextView {
    fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(TextIvars {
            on_layout: RefCell::default(),
            on_click: RefCell::default(),
            cursor_rects: RefCell::default(),
            base_x: std::cell::Cell::new(20.0),
            title_placeholder: std::cell::Cell::new(false),
        });
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }
}

pub struct NotesEditor {
    pub view: Retained<NSScrollView>,
    pin: RefCell<Option<Retained<PinClip>>>,
    text: Retained<NotesTextView>,
    state: Rc<State>,
    _delegate: Retained<NotesDelegate>,
}

impl NotesEditor {
    pub fn new(mtm: MainThreadMarker, on_msg: impl Fn(EditorMsg) + 'static) -> Self {
        let state = Rc::new(State {
            key: RefCell::default(),
            on_msg: Box::new(on_msg),
            dirty: Cell::new(false),
            applying: Cell::new(false),
            ink: RefCell::new(NSColor::labelColor()),
            tag_colors: RefCell::default(),
            timer: RefCell::default(),
            text: RefCell::default(),
            boxes: RefCell::default(),
            heading: RefCell::default(),
            images: RefCell::default(),
            image_layers: RefCell::default(),
            bullet_layers: RefCell::default(),
            image_slots: RefCell::default(),
            image_hits: RefCell::default(),
            hits: RefCell::default(),
            last_box: Cell::new(None),
            pressed_box: Cell::new(None),
            submit: RefCell::new(None),
            on_change: RefCell::new(None),
            compact: Cell::new(false),
            internal: Cell::new(false),
            title_line: Cell::new(false),
        });
        let scroll = NSScrollView::new(mtm);
        scroll.setDrawsBackground(false);
        scroll.setHasVerticalScroller(true);
        // Laid out below the panel's header by hand: no inset for the toolbar.
        scroll.setAutomaticallyAdjustsContentInsets(false);
        scroll.setAutohidesScrollers(true);
        let text = NotesTextView::new(
            mtm,
            NSRect::new(NSPoint::ZERO, NSSize::new(300.0, 300.0)),
        );
        text.setWantsLayer(true);
        crate::classes::enable_inline_prediction(&text);
        text.setDrawsBackground(false);
        text.setRichText(true);
        text.setImportsGraphics(false);
        text.setAllowsUndo(true);
        text.setUsesFindBar(true);
        text.setAutomaticQuoteSubstitutionEnabled(false);
        text.setAutomaticDashSubstitutionEnabled(false);
        text.setAutomaticTextReplacementEnabled(false);
        text.setAutomaticSpellingCorrectionEnabled(false);
        text.setContinuousSpellCheckingEnabled(false);
        text.setVerticallyResizable(true);
        text.setHorizontallyResizable(false);
        text.setTextContainerInset(NSSize::new(20.0, 12.0));
        text.setMinSize(NSSize::new(0.0, 0.0));
        text.setMaxSize(NSSize::new(f64::MAX, f64::MAX));
        if let Some(container) = unsafe { text.textContainer() } {
            container.setWidthTracksTextView(true);
        }
        text.setAutoresizingMask(objc2_app_kit::NSAutoresizingMaskOptions::ViewWidthSizable);
        let delegate = {
            let this = NotesDelegate::alloc(mtm).set_ivars(DelegateIvars {
                state: state.clone(),
            });
            let this: Retained<NotesDelegate> = unsafe { msg_send![super(this), init] };
            this
        };
        text.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        scroll.setDocumentView(Some(&text));
        *state.text.borrow_mut() = Some(text.clone());
        {
            let weak = Rc::downgrade(&state);
            *text.ivars().on_layout.borrow_mut() = Some(Box::new(move || {
                if let Some(st) = weak.upgrade() {
                    place_boxes(&st);
                }
            }));
            let weak = Rc::downgrade(&state);
            *text.ivars().on_click.borrow_mut() = Some(Box::new(move |p, shift, release| {
                weak.upgrade().is_some_and(|st| click_box(&st, p, shift, release))
            }));
        }
        Self {
            view: scroll,
            pin: RefCell::new(None),
            text,
            state,
            _delegate: delegate,
        }
    }

    /// Swaps in the clip view that can be pinned to the top (see `set_pinned`).
    pub fn use_pin_clip(&self, mtm: MainThreadMarker) {
        let clip = PinClip::new(mtm);
        clip.setDrawsBackground(false);
        self.view.setContentView(&clip);
        clip.setDocumentView(Some(&self.text));
        *self.pin.borrow_mut() = Some(clip);
    }

    /// While pinned the text shows from its top and does not scroll.
    pub fn set_pinned(&self, pinned: bool) {
        if let Some(c) = self.pin.borrow().as_ref() {
            c.ivars().pinned.set(pinned);
            if pinned {
                self.view.contentView().scrollToPoint(NSPoint::ZERO);
                self.view.reflectScrolledClipView(&self.view.contentView());
            }
        }
    }

    /// The capsule: ↩ calls `f` (with ⌘ held or not), edits are not notes, lines tight.
    pub fn set_submit(&self, f: impl Fn(bool) + 'static) {
        *self.state.submit.borrow_mut() = Some(Box::new(f));
        self.state.compact.set(true);
        restyle(&self.state);
    }

    pub fn set_on_change(&self, f: impl Fn() + 'static) {
        *self.state.on_change.borrow_mut() = Some(Box::new(f));
    }

    /// The text as typed.
    pub fn string(&self) -> String {
        self.text.string().to_string()
    }

    /// Replaces the text (not an edit of the user's).
    pub fn set_text(&self, s: &str) {
        self.state.applying.set(true);
        self.text.setString(&NSString::from_str(s));
        self.state.applying.set(false);
        if let Some(um) = self.text.undoManager() {
            um.removeAllActions();
        }
        restyle(&self.state);
        if let Some(f) = self.state.on_change.borrow().as_ref() {
            f();
        }
    }

    /// The room the text takes, insets included (for a capsule that grows with it).
    pub fn content_height(&self) -> f64 {
        let (Some(lm), Some(container)) = (unsafe { self.text.layoutManager() }, unsafe { self.text.textContainer() }) else {
            return 0.0;
        };
        unsafe { lm.ensureLayoutForTextContainer(&container) };
        let used = unsafe { lm.usedRectForTextContainer(&container) };
        // A trailing newline leaves an empty last line, which `used` leaves out.
        let extra = unsafe { lm.extraLineFragmentRect() };
        let bottom = (used.origin.y + used.size.height).max(extra.origin.y + extra.size.height);
        bottom + 2.0 * self.text.textContainerInset().height
    }

    /// When the text fits the height `h`, shows it from its top (the scroll view
    /// may have moved while the frame was still growing).
    pub fn keep_in_view(&self, h: f64) {
        if self.content_height() <= h + 0.5 {
            self.view.contentView().scrollToPoint(NSPoint::ZERO);
            self.view.reflectScrolledClipView(&self.view.contentView());
        }
    }

    /// A handle to look at the editor later without keeping it alive.
    pub fn weak_view(&self) -> impl Fn() -> Option<(Retained<NSScrollView>, f64)> + 'static {
        let weak = objc2::rc::Weak::from_retained(&self.view);
        let text = objc2::rc::Weak::from_retained(&self.text);
        move || {
            let view = weak.load()?;
            let text = text.load()?;
            Some((view, content_height_of(&text)))
        }
    }

    /// The text's margins inside the view (the lines start flush with them).
    pub fn set_inset(&self, size: NSSize) {
        self.text.ivars().base_x.set(size.width);
        self.text.setTextContainerInset(size);
        if let Some(c) = unsafe { self.text.textContainer() } {
            c.setLineFragmentPadding(0.0);
        }
    }

    /// What takes the keyboard when the pane opens.
    pub fn responder(&self) -> &NSView {
        &self.text
    }

    /// Loads `md`; the notes that come back from now on belong to `key`. A
    /// different task is a clean start: the old one is saved under its own key
    /// first, nothing of it (waiting timers, layers, caches, selection, undo
    /// history) is left behind.
    pub fn set_markdown(&self, md: &str, key: &str) {
        self.load(md, key);
    }

    /// Loads a task's document: `title` is the first line, `md` the notes
    /// under it. From now on the title is part of the text (selection and
    /// undo cover it) and comes back as `EditorMsg::Title`.
    pub fn set_task(&self, title: &str, md: &str, key: &str) {
        self.state.title_line.set(true);
        self.text.ivars().title_placeholder.set(true);
        let title = title.replace(['\n', '\r'], " ");
        self.load(&format!("{title}\n{md}"), key);
    }

    fn load(&self, md: &str, key: &str) {
        let st = &self.state;
        // Edits waiting go out under the old key first, synchronously.
        if st.dirty.get() {
            send_notes(st);
        }
        if let Some(t) = st.timer.borrow_mut().take() {
            t.invalidate();
        }
        let switching = *st.key.borrow() != key;
        *st.key.borrow_mut() = key.to_string();
        let same = self.text.string().to_string() == md;
        if switching || !same {
            // A reload keeps the caret where it was (clamped); only a switch
            // to another task starts it afresh — `focus` then puts it at the end.
            let sel = self.text.selectedRange();
            st.applying.set(true);
            // The whole text is replaced, never added to.
            if let Some(storage) = unsafe { self.text.textStorage() } {
                let all = NSRange::new(0, storage.length());
                storage.replaceCharactersInRange_withString(all, &NSString::from_str(md));
            } else {
                self.text.setString(&NSString::from_str(md));
            }
            let len = self.text.string().length();
            let (loc, l) = if switching {
                (0, 0)
            } else {
                (sel.location.min(len), sel.length.min(len.saturating_sub(sel.location.min(len))))
            };
            self.text.setSelectedRange(NSRange::new(loc, l));
            st.applying.set(false);
            if let Some(um) = self.text.undoManager() {
                um.removeAllActions();
            }
        }
        if switching {
            // Pictures, checkboxes and bullets of the old note: gone with it.
            for bl in st.boxes.borrow_mut().drain(..) {
                bl.root.removeFromSuperlayer();
            }
            for l in st.image_layers.borrow_mut().drain(..) {
                l.removeFromSuperlayer();
            }
            for l in st.bullet_layers.borrow_mut().drain(..) {
                l.removeFromSuperlayer();
            }
            st.hits.borrow_mut().clear();
            st.image_hits.borrow_mut().clear();
            st.image_slots.borrow_mut().clear();
            st.last_box.set(None);
            st.pressed_box.set(None);
            st.dirty.set(false);
        }
        restyle(st);
    }

    /// Development aid: loads A, B and A again and says whether anything of one was
    /// left in another (the text, the boxes, the pictures shown).
    pub fn self_test_switching(&self) -> String {
        let a = "# A\n- [x] один\n- [ ] два\n![](data:image/svg+xml,%3Csvg%20xmlns%3D%27http%3A%2F%2Fwww.w3.org%2F2000%2Fsvg%27%20width%3D%27100%27%20height%3D%2750%27%3E%3Crect%20width%3D%27100%27%20height%3D%2750%27%20fill%3D%27red%27%2F%3E%3C%2Fsvg%3E)\n#тег";
        let b = "просто текст B";
        let title = "Заголовок";
        let doc = |md: &str| format!("{title}\n{md}");
        let shown = |s: &State| {
            let boxes = s.boxes.borrow().iter().filter(|b| !b.root.isHidden()).count();
            let images = s.image_layers.borrow().iter().filter(|l| !l.isHidden()).count();
            (boxes, images)
        };
        self.set_task(title, a, "A");
        let sa = shown(&self.state);
        let ta = self.string();
        self.set_task(title, b, "B");
        let sb = shown(&self.state);
        let tb = self.string();
        self.set_task(title, a, "A");
        let sa2 = shown(&self.state);
        let ta2 = self.string();
        let ok = ta == doc(a) && tb == doc(b) && ta2 == doc(a) && sa == (2, 1) && sb == (0, 0) && sa2 == (2, 1);
        format!("switch test {}: A {sa:?}, B {sb:?}, A again {sa2:?}", if ok { "ok" } else { "FAILED" })
    }

    /// The colours of the tags written in the notes (JSON: name to "r,g,b").
    pub fn set_tag_colors(&self, json: &str) {
        let map = parse_colors(json);
        if *self.state.tag_colors.borrow() != map {
            *self.state.tag_colors.borrow_mut() = map;
            restyle(&self.state);
        }
    }

    /// Draws the notes in `css` (`#rrggbb`).
    pub fn set_ink(&self, css: &str) {
        if let Some(c) = hex_color(css) {
            *self.state.ink.borrow_mut() = c;
            restyle(&self.state);
        }
    }

    /// The text view lays itself out to the pane's width.
    pub fn set_page_width(&self, _w: f64) {}

    pub fn flush(&self) {
        if self.state.dirty.get() {
            send_notes(&self.state);
        }
    }

    pub fn flush_then(&self, done: impl FnOnce() + 'static) {
        self.flush();
        done();
    }

    pub fn undo(&self, redo: bool) {
        if let Some(um) = self.text.undoManager() {
            if redo {
                um.redo();
            } else {
                um.undo();
            }
        }
    }

    pub fn focus(&self) {
        let end = self.text.string().length();
        self.text.setSelectedRange(NSRange::new(end, 0));
        if let Some(w) = self.text.window() {
            w.makeFirstResponder(Some(&self.text));
        }
    }

    /// Development aid: clicks the centre of checkbox `k`, as the mouse would.
    pub fn debug_click_box(&self, k: usize, shift: bool) {
        // k ≥ 100: the picture k − 100.
        let hit = if k >= 100 {
            self.state.image_hits.borrow().get(k - 100).map(|(r, _, _)| *r)
        } else {
            self.state.hits.borrow().get(k).map(|(r, _)| *r)
        };
        if let Some(r) = hit {
            let c = NSPoint::new(r.origin.x + r.size.width / 2.0, r.origin.y + r.size.height / 2.0);
            let down = click_box(&self.state, c, shift, false);
            let up = click_box(&self.state, c, shift, true);
            eprintln!("editor: click box {k} at {:.0},{:.0}: {down} {up}", c.x, c.y);
        } else {
            eprintln!("editor: no box {k} ({} boxes)", self.state.hits.borrow().len());
        }
    }

    /// Development aid: where the scroll view and the text sit.
    pub fn debug_geometry(&self) -> String {
        let clip = self.view.contentView().bounds();
        let tf = self.text.frame();
        format!("clip origin y {:.1} h {:.1}; text frame y {:.1} h {:.1}; content_height {:.1}; view h {:.1}", clip.origin.y, clip.size.height, tf.origin.y, tf.size.height, self.content_height(), self.view.frame().size.height)
    }

    /// Development aid: the first text line's rectangle, in the text view's
    /// coordinates, and the text view's layer.
    pub fn debug_first_line(&self) -> Option<(NSRect, Retained<objc2_quartz_core::CALayer>)> {
        let lm = unsafe { self.text.layoutManager() }?;
        let r = unsafe { lm.lineFragmentRectForGlyphAtIndex_effectiveRange(0, std::ptr::null_mut()) };
        let o = self.text.textContainerOrigin();
        let rect = NSRect::new(NSPoint::new(r.origin.x + o.x, r.origin.y + o.y), r.size);
        Some((rect, self.text.layer()?))
    }

    /// Development aid: what the editor holds.
    pub fn debug_print_html(&self) {
        eprintln!("editor: {}", self.text.string());
    }

    /// Development aid: types `text` at the end of the notes.
    pub fn debug_type(&self, text: &str) {
        let end = self.text.string().length();
        self.text.setSelectedRange(NSRange::new(end, 0));
        unsafe { self.text.insertText(&NSString::from_str(text)) };
    }

    /// Development aid: replaces the title line's text.
    pub fn debug_set_title(&self, title: &str) {
        let string = self.text.string().to_string();
        if let Some(boundary) = doc_boundary(&string) {
            let title = title.replace(['\n', '\r'], " ");
            replace_range(&self.text, NSRange::new(0, boundary), &title);
        }
    }

    /// Development aid: the text as it stands.
    pub fn debug_string(&self) -> String {
        self.text.string().to_string()
    }

    /// Development aid: one step of undo in this editor's own undo manager.
    pub fn debug_undo(&self) -> bool {
        match self.text.undoManager() {
            Some(um) if um.canUndo() => {
                um.undo();
                true
            }
            _ => false,
        }
    }
}

/// Posts the notes now (the key they were typed under).
fn send_notes(st: &Rc<State>) {
    if let Some(t) = st.timer.borrow_mut().take() {
        t.invalidate();
    }
    if !st.dirty.replace(false) {
        return;
    }
    let string = st
        .text
        .borrow()
        .as_ref()
        .map(|t| t.string().to_string())
        .unwrap_or_default();
    let key = st.key.borrow().clone();
    if st.title_line.get() {
        let (title, notes) = split_doc(&string);
        (st.on_msg)(EditorMsg::Title { key: key.clone(), title });
        (st.on_msg)(EditorMsg::Notes { key, md: notes });
    } else {
        (st.on_msg)(EditorMsg::Notes { key, md: string });
    }
}

/// Posts the notes after the debounce.
fn schedule(st: &Rc<State>) {
    if let Some(t) = st.timer.borrow_mut().take() {
        t.invalidate();
    }
    let weak = Rc::downgrade(st);
    let block = block2::RcBlock::new(move |_t: std::ptr::NonNull<NSTimer>| {
        if let Some(st) = weak.upgrade() {
            send_notes(&st);
        }
    });
    let timer = unsafe {
        NSTimer::scheduledTimerWithTimeInterval_repeats_block(DEBOUNCE, false, &block)
    };
    *st.timer.borrow_mut() = Some(timer);
}

fn ns_range(start: usize, end: usize) -> NSRange {
    NSRange::new(start, end - start)
}

/// Styles the whole text from its Markdown. Attributes only: the text, the
/// selection and the undo history are left alone.
fn restyle(st: &Rc<State>) {
    let Some(text) = st.text.borrow().clone() else {
        return;
    };
    let Some(storage) = (unsafe { text.textStorage() }) else {
        return;
    };
    let string = storage.string().to_string();
    let total = storage.length();
    let ink = st.ink.borrow().clone();
    let dim = { let _ = &ink; NSColor::tertiaryLabelColor() };
    let colors = st.tag_colors.borrow();
    // The caret's line shows its raw `- [ ] `; the others collapse it to a box.
    let sel = text.selectedRange();
    let caret_line = line_range(&string, sel.location);
    let para = NSMutableParagraphStyle::new();
    para.setLineSpacing(if st.compact.get() { 0.0 } else { 3.0 });
    para.setParagraphSpacing(if st.compact.get() { 0.0 } else { 4.0 });
    let body = NSFont::systemFontOfSize(BODY);
    storage.beginEditing();
    let full = NSRange::new(0, total);
    unsafe {
        storage.setAttributes_range(None, full);
        storage.addAttribute_value_range(NSFontAttributeName, &body, full);
        // Body text at 80% (as drawn); subtasks get the full ink below.
        storage.addAttribute_value_range(NSForegroundColorAttributeName, &NSColor::labelColor(), full);
        storage.addAttribute_value_range(NSParagraphStyleAttributeName, &para, full);
    }
    let set = |name: &NSAttributedStringKey, value: &AnyObject, s: usize, e: usize| {
        if e > s && e <= total {
            unsafe { storage.addAttribute_value_range(name, value, ns_range(s, e)) };
        }
    };
    // The title line: semibold and larger, full ink, with room under it before
    // the notes. It is never Markdown-parsed (a «- » or «# » in it is text). A
    // document without a boundary is all title.
    if st.title_line.get() {
        let title_font = NSFont::systemFontOfSize_weight(22.0, unsafe {
            objc2_app_kit::NSFontWeightSemibold
        });
        let title_para = NSMutableParagraphStyle::new();
        title_para.setParagraphSpacing(if st.compact.get() { 0.0 } else { 12.0 });
        let end = doc_boundary(&string).map_or(total, |b| (b + 1).min(total));
        unsafe {
            set(NSFontAttributeName, &title_font, 0, end);
            set(NSForegroundColorAttributeName, &ink, 0, end);
            set(NSParagraphStyleAttributeName, &title_para, 0, end);
        }
    }
    let spans = doc_spans(st, &string);
    let mut slots: Vec<(usize, usize, String, f64, f64)> = Vec::new();
    for sp in &spans {
        match &sp.kind {
            Kind::Marker => unsafe { set(NSForegroundColorAttributeName, &dim, sp.start, sp.end) },
            Kind::Hide => collapse(&storage, &string, sp.start, sp.end, 0.0),
            Kind::Bullet => collapse(&storage, &string, sp.start, sp.end, BULLET_W),
            Kind::Heading(n) => {
                let size = [BODY + 8.0, BODY + 4.0, BODY + 2.0][(*n as usize - 1).min(2)];
                let f = NSFont::systemFontOfSize_weight(size, unsafe {
                    objc2_app_kit::NSFontWeightSemibold
                });
                unsafe { set(NSFontAttributeName, &f, sp.start, sp.end) };
            }
            Kind::Bold => {
                let f = NSFont::systemFontOfSize_weight(BODY, unsafe {
                    objc2_app_kit::NSFontWeightSemibold
                });
                unsafe { set(NSFontAttributeName, &f, sp.start, sp.end) };
            }
            Kind::Italic => {
                let v = NSNumber::new_f64(0.2);
                unsafe { set(NSObliquenessAttributeName, &v, sp.start, sp.end) };
            }
            Kind::Strike => {
                let v = NSNumber::new_isize(1);
                unsafe { set(NSStrikethroughStyleAttributeName, &v, sp.start, sp.end) };
            }
            Kind::Code | Kind::CodeBlock => {
                let f = NSFont::monospacedSystemFontOfSize_weight(BODY - 1.0, unsafe {
                    objc2_app_kit::NSFontWeightRegular
                });
                let bg = NSColor::quaternarySystemFillColor();
                unsafe {
                    set(NSFontAttributeName, &f, sp.start, sp.end);
                    set(NSBackgroundColorAttributeName, &bg, sp.start, sp.end);
                }
            }
            Kind::Quote => {
                let c = NSColor::secondaryLabelColor();
                unsafe { set(NSForegroundColorAttributeName, &c, sp.start, sp.end) };
            }
            // A ticked subtask reads as the others do: only its box says so.
            Kind::Done => {}
            Kind::Box { .. } => {
                // Always a circle, whoever has the caret: the marker is collapsed to
                // the width of the checkbox drawn in its place.
                collapse(&storage, &string, sp.start, sp.end, BOX_W);
                // A line of its own fixed height: the checkbox sits in the middle.
                let lp = NSMutableParagraphStyle::new();
                let (ls, _) = line_range(&string, sp.start);
                if !st.compact.get() {
                    // 12 pt between subtasks; the first leaves room for the heading.
                    let first = !string.encode_utf16().take(ls).collect::<Vec<_>>().is_empty()
                        && !previous_line_is_box(&string, &spans, ls)
                        || ls == 0;
                    lp.setParagraphSpacingBefore(if first { HEADING_ROOM } else { 12.0 });
                    lp.setHeadIndent(BOX_W);
                }
                lp.setMinimumLineHeight(BOX_LINE);
                lp.setMaximumLineHeight(BOX_LINE);
                let (ls, le) = line_range(&string, sp.start);
                unsafe { set(NSParagraphStyleAttributeName, &lp, ls, (le + 1).min(total)) };
                // The subtask's text at full ink (its marker stays hidden).
                if sp.end < le {
                    unsafe { set(NSForegroundColorAttributeName, &ink, sp.end, le.min(total)) };
                }
            }
            Kind::Image => {
                // Never the Markdown: the range is not drawn (no room, no spelling),
                // its line is as tall as the picture, drawn over it.
                let raw = utf16_slice(&string, sp.start, sp.end);
                let shown = url_of(&raw)
                    .and_then(|url| image_size(st, &text, &url).map(|(w, h)| (url, w, h)));
                let tiny = NSFont::systemFontOfSize(1.0);
                let clear = NSColor::clearColor();
                unsafe {
                    set(NSFontAttributeName, &tiny, sp.start, sp.end);
                    set(NSForegroundColorAttributeName, &clear, sp.start, sp.end);
                }
                if let Some((url, w, h)) = shown {
                    let p = NSMutableParagraphStyle::new();
                    p.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByClipping);
                    p.setMinimumLineHeight(h + 8.0);
                    p.setMaximumLineHeight(h + 8.0);
                    p.setParagraphSpacing(4.0);
                    let (ls, le) = line_range(&string, sp.start);
                    unsafe { set(NSParagraphStyleAttributeName, &p, ls, (le + 1).min(total)) };
                    slots.push((sp.start, sp.end, url, w, h));
                }
            }
            Kind::Link => {
                let c = NSColor::controlAccentColor();
                let one = NSNumber::new_isize(1);
                unsafe {
                    set(NSForegroundColorAttributeName, &c, sp.start, sp.end);
                    set(objc2_app_kit::NSUnderlineStyleAttributeName, &one, sp.start, sp.end);
                }
            }
            Kind::Tag(name) => {
                // Only the text takes the tag's colour (medium), no fill.
                let (r, g, b) = colors.get(name).copied().unwrap_or_else(|| {
                    style::tag_ink(name)
                });
                let c = NSColor::colorWithSRGBRed_green_blue_alpha(
                    r as f64 / 255.0,
                    g as f64 / 255.0,
                    b as f64 / 255.0,
                    1.0,
                );
                let f = NSFont::systemFontOfSize_weight(BODY, unsafe {
                    objc2_app_kit::NSFontWeightMedium
                });
                unsafe {
                    set(NSForegroundColorAttributeName, &c, sp.start, sp.end);
                    set(NSFontAttributeName, &f, sp.start, sp.end);
                }
            }
        }
    }
    storage.endEditing();
    *st.image_slots.borrow_mut() = slots;
    drop(colors);
    place_boxes(st);
    // What is typed next starts plain, not in the style of the text before it.
    let keys: [&NSAttributedStringKey; 3] = unsafe {
        [
            NSFontAttributeName,
            NSForegroundColorAttributeName,
            NSParagraphStyleAttributeName,
        ]
    };
    let vals: [Retained<AnyObject>; 3] = [
        Retained::into_super(Retained::into_super(body.clone())),
        Retained::into_super(Retained::into_super(ink.clone())),
        Retained::into_super(Retained::into_super(Retained::into_super(para.clone()))),
    ];
    let attrs = NSDictionary::from_retained_objects(&keys, &vals);
    unsafe { text.setTypingAttributes(&attrs) };
}

fn rgba(c: &NSColor) -> (u8, u8, u8, u8) {
    let c = c
        .colorUsingColorSpace(&objc2_app_kit::NSColorSpace::sRGBColorSpace())
        .unwrap_or_else(|| objc2::Message::retain(c));
    let q = |v: f64| (v * 255.0).round().clamp(0.0, 255.0) as u8;
    (q(c.redComponent()), q(c.greenComponent()), q(c.blueComponent()), q(c.alphaComponent()))
}

/// Enter on a list line starts the next item (or ends the list on an empty one).
fn continue_list(view: &NSTextView) -> bool {
    let string = view.string().to_string();
    let sel = view.selectedRange();
    if sel.length > 0 {
        return false;
    }
    // The line the caret is on, in UTF-16 units.
    let units: Vec<u16> = string.encode_utf16().collect();
    let caret = sel.location.min(units.len());
    let start = units[..caret].iter().rposition(|u| *u == b'\n' as u16).map_or(0, |i| i + 1);
    let end = units[caret..]
        .iter()
        .position(|u| *u == b'\n' as u16)
        .map_or(units.len(), |i| caret + i);
    let line = String::from_utf16_lossy(&units[start..end]);
    let Some((marker, rest)) = list_marker(&line) else {
        return false;
    };
    if caret < end {
        return false;
    }
    let replace = |range: NSRange, with: &str| replace_range(view, range, with);
    if rest.trim().is_empty() {
        // An empty item: the marker goes, the list ends.
        replace(NSRange::new(start, end - start), "");
    } else {
        replace(NSRange::new(caret, 0), &format!("\n{marker}"));
    }
    true
}

/// A list line's marker as the next line starts it, and the text after it.
fn list_marker(line: &str) -> Option<(String, String)> {
    let indent: String = line.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
    let body = &line[indent.len()..];
    for m in ["- [ ] ", "- [x] ", "- [X] "] {
        if let Some(rest) = body.strip_prefix(m) {
            return Some((format!("{indent}- [ ] "), rest.to_string()));
        }
    }
    for m in ["- ", "* ", "+ "] {
        if let Some(rest) = body.strip_prefix(m) {
            return Some((format!("{indent}{m}"), rest.to_string()));
        }
    }
    let digits: String = body.chars().take_while(|c| c.is_ascii_digit()).collect();
    if !digits.is_empty() {
        if let Some(rest) = body[digits.len()..].strip_prefix(". ") {
            let n: u64 = digits.parse().unwrap_or(0);
            return Some((format!("{indent}{}. ", n + 1), rest.to_string()));
        }
    }
    None
}


/// Collapses the marker [start, end) to `width` points (0: gone) while keeping the
/// body font on it, so a line with nothing else on it keeps the height of a line and
/// the caret its size. Each character is kerned back by its own advance.
fn collapse(
    storage: &objc2_app_kit::NSTextStorage,
    string: &str,
    start: usize,
    end: usize,
    width: f64,
) {
    let slice = utf16_slice(string, start, end);
    let font = NSFont::systemFontOfSize(BODY);
    let keys = unsafe { [NSFontAttributeName] };
    let vals: [Retained<AnyObject>; 1] = [Retained::into_super(Retained::into_super(font))];
    let attrs = NSDictionary::from_retained_objects(&keys, &vals);
    let chars: Vec<char> = slice.chars().collect();
    let mut at = start;
    for (i, c) in chars.iter().enumerate() {
        let adv = unsafe { NSString::from_str(&c.to_string()).sizeWithAttributes(Some(&attrs)) }.width;
        let keep = if i + 1 == chars.len() { width } else { 0.0 };
        let kern = NSNumber::new_f64(keep - adv);
        let len = c.len_utf16();
        unsafe {
            storage.addAttribute_value_range(NSKernAttributeName, &kern, NSRange::new(at, len));
            storage.addAttribute_value_range(
                NSForegroundColorAttributeName,
                &NSColor::clearColor(),
                NSRange::new(at, len),
            );
        }
        at += len;
    }
}

/// The UTF-16 offset of the newline that parts the title line from the notes
/// (the first `\n` of the document).
fn doc_boundary(string: &str) -> Option<usize> {
    string
        .find('\n')
        .map(|i| string[..i].encode_utf16().count())
}

/// The document as (title, notes): the first line and the rest.
fn split_doc(string: &str) -> (String, String) {
    match string.find('\n') {
        Some(i) => (string[..i].to_string(), string[i + 1..].to_string()),
        None => (string.to_string(), String::new()),
    }
}

/// The Markdown spans of the document. With a title line, only the notes are
/// Markdown: the title is styled on its own and never parsed (a «- » or «# »
/// in it is just text). Span offsets stay in whole-document UTF-16 units.
fn doc_spans(st: &Rc<State>, string: &str) -> Vec<Span> {
    if !st.title_line.get() {
        return parse(string);
    }
    let Some(i) = string.find('\n') else {
        return Vec::new();
    };
    let off = string[..i].encode_utf16().count() + 1;
    parse(&string[i + 1..])
        .into_iter()
        .map(|mut s| {
            s.start += off;
            s.end += off;
            s
        })
        .collect()
}

/// The checkbox markers of the text: (start, end) in UTF-16 units.
fn box_markers(st: &Rc<State>, string: &str) -> Vec<(usize, usize)> {
    doc_spans(st, string)
        .into_iter()
        .filter(|s| matches!(s.kind, Kind::Box { .. } | Kind::Hide | Kind::Bullet | Kind::Image))
        .map(|s| (s.start, s.end))
        .collect()
}

/// The UTF-16 range (start, end) of the line holding `loc`.
fn line_range(string: &str, loc: usize) -> (usize, usize) {
    let units: Vec<u16> = string.encode_utf16().collect();
    let loc = loc.min(units.len());
    let start = units[..loc].iter().rposition(|u| *u == b'\n' as u16).map_or(0, |i| i + 1);
    let end = units[loc..]
        .iter()
        .position(|u| *u == b'\n' as u16)
        .map_or(units.len(), |i| loc + i);
    (start, end)
}

fn check_blue() -> Retained<NSColor> {
    NSColor::systemBlueColor()
}

fn previous_line_is_box(string: &str, spans: &[Span], line_start: usize) -> bool {
    if line_start == 0 {
        return false;
    }
    let (s, _) = line_range(string, line_start - 1);
    spans
        .iter()
        .any(|p| matches!(p.kind, Kind::Box { .. }) && p.start >= s && p.start < line_start)
}

/// «Подзадачи» and its rule over the first checklist, as in the design.
fn place_heading(st: &Rc<State>, text: &NotesTextView, first_box_y: Option<f64>) {
    let mut slot = st.heading.borrow_mut();
    let Some(y) = first_box_y.filter(|_| !st.compact.get()) else {
        if let Some((label, rule)) = slot.as_ref() {
            label.setHidden(true);
            rule.setHidden(true);
        }
        return;
    };
    let (label, rule) = slot.get_or_insert_with(|| {
        let mtm = MainThreadMarker::new().expect("main thread");
        let label = objc2_app_kit::NSTextField::labelWithString(objc2_foundation::ns_string!("Подзадачи"), mtm);
        label.setFont(Some(&NSFont::systemFontOfSize(BODY)));
        label.setTextColor(Some(&NSColor::tertiaryLabelColor()));
        let rule = crate::classes::FillView::new(mtm, crate::classes::Fill::Separator);
        text.addSubview(&label);
        text.addSubview(&rule);
        (label, rule)
    });
    let x = text.textContainerOrigin().x + 5.0;
    let w = text.bounds().size.width - 2.0 * x;
    let top = y - 38.0;
    label.setHidden(false);
    rule.setHidden(false);
    label.setFrame(NSRect::new(NSPoint::new(x - 2.0, top), NSSize::new(80.0, 20.0)));
    rule.setFrame(NSRect::new(NSPoint::new(x + 87.0, top + 10.0), NSSize::new((w - 87.0).max(0.0), 1.0)));
}

/// Lays the checkbox layers over the collapsed markers.
fn place_boxes(st: &Rc<State>) {
    let Some(text) = st.text.borrow().clone() else {
        return;
    };
    let (Some(lm), Some(container)) = (unsafe { text.layoutManager() }, unsafe { text.textContainer() })
    else {
        return;
    };
    let string = text.string().to_string();
    let caret = line_range(&string, text.selectedRange().location);
    let boxes: Vec<(usize, bool)> = doc_spans(st, &string)
        .into_iter()
        .filter_map(|s| match s.kind {
            Kind::Box { checked } => Some((s.start, checked)),
            _ => None,
        })
        .collect();
    let origin = text.textContainerOrigin();
    let Some(layer) = text.layer() else { return };
    let ink = st.ink.borrow().clone();
    let mut layers = st.boxes.borrow_mut();
    while layers.len() < boxes.len() {
        layers.push(make_box());
        layer.addSublayer(&layers.last().unwrap().root);
    }
    let mut hits = Vec::new();
    unsafe { lm.ensureLayoutForTextContainer(&container) };
    for (k, bl) in layers.iter().enumerate() {
        let Some((start, checked)) = boxes.get(k).copied() else {
            bl.root.setHidden(true);
            continue;
        };
        let glyphs = unsafe {
            lm.glyphRangeForCharacterRange_actualCharacterRange(
                NSRange::new(start, 6),
                std::ptr::null_mut(),
            )
        };
        let used = unsafe {
            lm.lineFragmentUsedRectForGlyphAtIndex_effectiveRange(
                glyphs.location,
                std::ptr::null_mut(),
            )
        };
        let rect = lm.boundingRectForGlyphRange_inTextContainer(glyphs, &container);
        let frame = NSRect::new(
            NSPoint::new(
                (origin.x + rect.origin.x).round(),
                (origin.y + used.origin.y + used.size.height - BOX_LINE + (BOX_LINE - BOX) / 2.0).round(),
            ),
            NSSize::new(BOX, BOX),
        );
        bl.root.setHidden(false);
        crate::motion::quietly(|| bl.root.setFrame(frame));
        bl.ring.setStrokeColor(Some(&crate::style::cg(&ink.colorWithAlphaComponent(0.4))));
        bl.ring.setStrokeColor(None);
        bl.ring.setFillColor(Some(&crate::style::cg(&NSColor::quaternaryLabelColor())));
        bl.fill.setBackgroundColor(Some(&crate::style::cg(&check_blue())));
        if bl.checked.replace(checked) != checked {
            animate_box(bl, checked);
        } else {
            crate::motion::quietly(|| {
                bl.fill.setOpacity(if checked { 1.0 } else { 0.0 });
                bl.tick.setStrokeEnd(if checked { 1.0 } else { 0.0 });
            });
        }
        hits.push((frame, start + 3));
    }
    place_heading(st, &text, hits.first().map(|(r, _)| r.origin.y));
    *st.hits.borrow_mut() = hits;
    drop(layers);
    place_images(st, &text, &lm, &container, origin);
    place_bullets(st, &text, &lm, origin, &string);
    // Arrows over the checkboxes and pictures.
    let mut rects: Vec<NSRect> = st
        .hits
        .borrow()
        .iter()
        .map(|(r, _)| NSRect::new(NSPoint::new(r.origin.x - 4.0, r.origin.y - 2.0), NSSize::new(r.size.width + 8.0, r.size.height + 4.0)))
        .collect();
    rects.extend(st.image_hits.borrow().iter().map(|(r, _, _)| *r));
    if *text.ivars().cursor_rects.borrow() != rects {
        *text.ivars().cursor_rects.borrow_mut() = rects;
        if let Some(w) = text.window() {
            w.invalidateCursorRectsForView(&text);
        }
    }
}

/// The checkbox of a card: the icon's 24 pt tile (corners 6), empty or
/// filled with a tick the size of the icon's glyph.
pub(crate) fn make_tile_box() -> BoxLayer {
    let b = make_box();
    let size = NSRect::new(NSPoint::ZERO, NSSize::new(24.0, 24.0));
    b.root.setFrame(size);
    for l in [&*b.fill, &**b.ring, &**b.tick] {
        l.setFrame(size);
    }
    b.fill.setCornerRadius(6.0);
    b.fill.setCornerCurve(unsafe { objc2_quartz_core::kCACornerCurveContinuous });
    // No outline: the tile's own shape is the box, the ring would only peek
    // around the fill's corners.
    b.ring.removeFromSuperlayer();
    let path = CGMutablePath::new();
    unsafe {
        CGMutablePath::move_to_point(Some(&path), std::ptr::null(), 6.5, 12.4);
        CGMutablePath::add_line_to_point(Some(&path), std::ptr::null(), 10.3, 16.2);
        CGMutablePath::add_line_to_point(Some(&path), std::ptr::null(), 17.5, 8.2);
    }
    b.tick.setPath(Some(&path));
    b.tick.setLineWidth(2.1);
    b
}

pub(crate) fn make_box() -> BoxLayer {
    let root = CALayer::new();
    root.setBounds(NSRect::new(NSPoint::ZERO, NSSize::new(BOX, BOX)));
    let fill = CALayer::new();
    fill.setFrame(NSRect::new(NSPoint::ZERO, NSSize::new(BOX, BOX)));
    fill.setCornerRadius(6.5);
    fill.setOpacity(0.0);
    let ring = CAShapeLayer::new();
    ring.setFrame(NSRect::new(NSPoint::ZERO, NSSize::new(BOX, BOX)));
    ring.setFillColor(None);
    ring.setLineWidth(1.5);
    let circle = CGMutablePath::new();
    unsafe {
        CGMutablePath::add_rounded_rect(
            Some(&circle),
            std::ptr::null(),
            NSRect::new(NSPoint::new(0.75, 0.75), NSSize::new(BOX - 1.5, BOX - 1.5)),
            5.75,
            5.75,
        );
    }
    ring.setPath(Some(&circle));
    let tick = CAShapeLayer::new();
    tick.setFrame(NSRect::new(NSPoint::ZERO, NSSize::new(BOX, BOX)));
    tick.setFillColor(None);
    tick.setStrokeColor(Some(&crate::style::cg(&NSColor::whiteColor())));
    tick.setLineWidth(2.2);
    unsafe { tick.setLineCap(kCALineCapRound) };
    tick.setLineJoin(unsafe { objc2_quartz_core::kCALineJoinRound });
    let path = CGMutablePath::new();
    unsafe {
        CGMutablePath::move_to_point(Some(&path), std::ptr::null(), 5.2, 9.4);
        CGMutablePath::add_line_to_point(Some(&path), std::ptr::null(), 7.9, 12.1);
        CGMutablePath::add_line_to_point(Some(&path), std::ptr::null(), 13.0, 6.3);
    }
    tick.setPath(Some(&path));
    tick.setStrokeEnd(0.0);
    root.addSublayer(&ring);
    root.addSublayer(&fill);
    root.addSublayer(&tick);
    BoxLayer {
        root,
        fill,
        ring,
        tick,
        checked: Cell::new(false),
    }
}

/// The fill comes in, and the tick runs along its path (0.25 s, ease-out); or back.
pub(crate) fn animate_box(bl: &BoxLayer, checked: bool) {
    let timing = CAMediaTimingFunction::functionWithName(unsafe { kCAMediaTimingFunctionEaseOut });
    let (from_end, to_end) = if checked { (0.0, 1.0) } else { (1.0, 0.0) };
    let (from_op, to_op) = if checked { (0.0, 1.0) } else { (1.0, 0.0) };
    crate::motion::quietly(|| {
        bl.tick.setStrokeEnd(to_end);
        bl.fill.setOpacity(to_op as f32);
    });
    let a = unsafe { CABasicAnimation::animationWithKeyPath(Some(ns_string!("strokeEnd"))) };
    unsafe {
        a.setFromValue(Some(&NSNumber::new_f64(from_end)));
        a.setToValue(Some(&NSNumber::new_f64(to_end)));
    }
    a.setDuration(0.25);
    a.setTimingFunction(Some(&timing));
    bl.tick.addAnimation_forKey(&a, Some(ns_string!("tick")));
    let b = unsafe { CABasicAnimation::animationWithKeyPath(Some(ns_string!("opacity"))) };
    unsafe {
        b.setFromValue(Some(&NSNumber::new_f64(from_op)));
        b.setToValue(Some(&NSNumber::new_f64(to_op)));
    }
    b.setDuration(0.2);
    b.setTimingFunction(Some(&timing));
    bl.fill.addAnimation_forKey(&b, Some(ns_string!("fill")));
}

/// A click on a checkbox ticks or unticks its line (an edit of the text, so undoable).
/// With Shift, every checkbox from the last one clicked to this one takes the new
/// state, in one edit.
fn click_box(st: &Rc<State>, p: NSPoint, shift: bool, release: bool) -> bool {
    let box_at = |p: NSPoint| {
        st.hits.borrow().iter().position(|(r, _)| {
            p.x >= r.origin.x - 4.0
                && p.x <= r.origin.x + r.size.width + 4.0
                && p.y >= r.origin.y - 4.0
                && p.y <= r.origin.y + r.size.height + 4.0
        })
    };
    let Some(text) = st.text.borrow().clone() else {
        return false;
    };
    if release {
        // The button came up: it counts when it is still over the circle it went down on.
        let Some(k) = st.pressed_box.take() else {
            return false;
        };
        if box_at(p) == Some(k) {
            toggle_boxes(st, &text, k, shift);
        }
        return true;
    }
    let Some(k) = box_at(p) else {
        // A picture: the click selects it whole.
        let image = st.image_hits.borrow().iter().find(|(r, _, _)| {
            p.x >= r.origin.x && p.x <= r.origin.x + r.size.width && p.y >= r.origin.y && p.y <= r.origin.y + r.size.height
        }).map(|(_, s, e)| (*s, *e));
        if let Some((s, e)) = image {
            text.setSelectedRange(NSRange::new(s, e - s));
            if let Some(w) = text.window() {
                w.makeFirstResponder(Some(&text));
            }
            return true;
        }
        return false;
    };
    st.pressed_box.set(Some(k));
    true
}

/// Ticks or unticks checkbox `k` (and, with `shift`, the ones between it and the
/// last one clicked) as one edit.
fn toggle_boxes(st: &Rc<State>, text: &NSTextView, k: usize, shift: bool) {
    let idxs: Vec<usize> = st.hits.borrow().iter().map(|(_, i)| *i).collect();
    let Some(&idx) = idxs.get(k) else { return };
    let units: Vec<u16> = text.string().to_string().encode_utf16().collect();
    let checked_at = |i: usize| units.get(i).is_some_and(|u| *u != b' ' as u16);
    let target = !checked_at(idx);
    let from = if shift { st.last_box.get().unwrap_or(k) } else { k };
    st.last_box.set(Some(k));
    let (lo, hi) = (from.min(k), from.max(k));
    let (first, last) = (idxs[lo], idxs[hi]);
    let mut new: Vec<u16> = units[first..=last].to_vec();
    for &i in &idxs[lo..=hi] {
        new[i - first] = if target { b'x' as u16 } else { b' ' as u16 };
    }
    let changed = new != units[first..=last];
    if changed {
        st.internal.set(true);
        replace_range(text, NSRange::new(first, last - first + 1), &String::from_utf16_lossy(&new));
        st.internal.set(false);
    }
}

/// Replaces `range` with `with` as an edit the user made (undo, change notifications).
fn replace_range(view: &NSTextView, range: NSRange, with: &str) {
    let ns = NSString::from_str(with);
    if view.shouldChangeTextInRange_replacementString(range, Some(&ns)) {
        if let Some(storage) = unsafe { view.textStorage() } {
            storage.replaceCharactersInRange_withString(range, &ns);
        }
        view.didChangeText();
    }
}

/// The UTF-16 slice [s, e) of `string`.
fn utf16_slice(string: &str, s: usize, e: usize) -> String {
    let units: Vec<u16> = string.encode_utf16().collect();
    String::from_utf16_lossy(&units[s.min(units.len())..e.min(units.len())])
}

/// `![alt](url)` to its url.
fn url_of(raw: &str) -> Option<String> {
    let i = raw.find("](")? + 2;
    let j = raw.rfind(')')?;
    (j > i).then(|| raw[i..j].to_string())
}

/// The image of a `data:` URL (base64, or percent-encoded text such as SVG).
fn decode_image(url: &str) -> Option<Retained<objc2_app_kit::NSImage>> {
    let rest = url.strip_prefix("data:")?;
    let (meta, payload) = rest.split_once(',')?;
    let data = if meta.contains(";base64") {
        objc2_foundation::NSData::initWithBase64EncodedString_options(
            objc2_foundation::NSData::alloc(),
            &NSString::from_str(payload),
            objc2_foundation::NSDataBase64DecodingOptions::IgnoreUnknownCharacters,
        )?
    } else {
        let text = NSString::from_str(payload).stringByRemovingPercentEncoding()?;
        objc2_foundation::NSData::with_bytes(text.to_string().as_bytes())
    };
    objc2_app_kit::NSImage::initWithData(objc2_app_kit::NSImage::alloc(), &data)
}

/// The size an image takes in the text's width, if it can be shown.
fn image_size(st: &Rc<State>, text: &NSTextView, url: &str) -> Option<(f64, f64)> {
    let mut cache = st.images.borrow_mut();
    let img = cache
        .entry(url.to_string())
        .or_insert_with(|| decode_image(url))
        .clone()?;
    let natural = img.size();
    if natural.width <= 0.0 || natural.height <= 0.0 {
        return None;
    }
    let avail = {
        let w = text.frame().size.width - 2.0 * text.textContainerInset().width - 10.0;
        if w > 40.0 { w } else { 300.0 }
    };
    let w = natural.width.min(avail);
    let h = (w * natural.height / natural.width).min(360.0);
    Some((w, h))
}

/// The pictures over their collapsed lines.
fn place_images(
    st: &Rc<State>,
    text: &NSTextView,
    lm: &objc2_app_kit::NSLayoutManager,
    _container: &objc2_app_kit::NSTextContainer,
    origin: NSPoint,
) {
    let Some(layer) = text.layer() else { return };
    let slots = st.image_slots.borrow().clone();
    let mut hits: Vec<(NSRect, usize, usize)> = Vec::new();
    let mut layers = st.image_layers.borrow_mut();
    while layers.len() < slots.len() {
        let l = CALayer::new();
        l.setCornerRadius(12.0);
        l.setMasksToBounds(true);
        layer.addSublayer(&l);
        layers.push(l);
    }
    for (k, l) in layers.iter().enumerate() {
        let Some((start, end, url, w, h)) = slots.get(k) else {
            l.setHidden(true);
            continue;
        };
        let glyphs = unsafe {
            lm.glyphRangeForCharacterRange_actualCharacterRange(
                NSRange::new(*start, 1),
                std::ptr::null_mut(),
            )
        };
        let used = unsafe {
            lm.lineFragmentUsedRectForGlyphAtIndex_effectiveRange(
                glyphs.location,
                std::ptr::null_mut(),
            )
        };
        let frame = NSRect::new(
            NSPoint::new(origin.x + 5.0, (origin.y + used.origin.y + 4.0).round()),
            NSSize::new(*w, *h),
        );
        let img = st.images.borrow().get(url).cloned().flatten();
        hits.push((frame, *start, *end));
        // Selected as a whole: a ring in the accent colour, as in Notes.
        let sel = text.selectedRange();
        let selected = sel.location == *start && sel.length == end - start;
        l.setHidden(false);
        crate::motion::quietly(|| {
            l.setFrame(frame);
            l.setBorderWidth(if selected { 3.0 } else { 0.0 });
            l.setBorderColor(Some(&crate::style::cg(&NSColor::controlAccentColor())));
            if let Some(img) = img {
                unsafe { l.setContents(Some(&img)) };
            }
        });
    }
    *st.image_hits.borrow_mut() = hits;
}

/// The bullets of list items, drawn in the room their `- ` leaves.
fn place_bullets(
    st: &Rc<State>,
    text: &NSTextView,
    lm: &objc2_app_kit::NSLayoutManager,
    origin: NSPoint,
    string: &str,
) {
    let Some(layer) = text.layer() else { return };
    let starts: Vec<usize> = doc_spans(st, string)
        .into_iter()
        .filter(|s| matches!(s.kind, Kind::Bullet))
        .map(|s| s.start)
        .collect();
    let ink = st.ink.borrow().colorWithAlphaComponent(0.8);
    let mut layers = st.bullet_layers.borrow_mut();
    while layers.len() < starts.len() {
        let l = CALayer::new();
        l.setCornerRadius(2.5);
        layer.addSublayer(&l);
        layers.push(l);
    }
    for (k, l) in layers.iter().enumerate() {
        let Some(start) = starts.get(k).copied() else {
            l.setHidden(true);
            continue;
        };
        let glyphs = unsafe {
            lm.glyphRangeForCharacterRange_actualCharacterRange(
                NSRange::new(start, 1),
                std::ptr::null_mut(),
            )
        };
        let used = unsafe {
            lm.lineFragmentUsedRectForGlyphAtIndex_effectiveRange(
                glyphs.location,
                std::ptr::null_mut(),
            )
        };
        let rect = unsafe { lm.boundingRectForGlyphRange_inTextContainer(glyphs, &text.textContainer().unwrap()) };
        let frame = NSRect::new(
            NSPoint::new(
                (origin.x + rect.origin.x + 5.0).round(),
                (origin.y + used.origin.y + (BOX_LINE - 5.0) / 2.0).round(),
            ),
            NSSize::new(5.0, 5.0),
        );
        l.setHidden(false);
        crate::motion::quietly(|| {
            l.setFrame(frame);
            l.setBackgroundColor(Some(&crate::style::cg(&ink)));
        });
    }
}

/// The room the text of `text` takes, insets included.
fn content_height_of(text: &NSTextView) -> f64 {
    let (Some(lm), Some(container)) = (unsafe { text.layoutManager() }, unsafe { text.textContainer() }) else {
        return 0.0;
    };
    unsafe { lm.ensureLayoutForTextContainer(&container) };
    let used = unsafe { lm.usedRectForTextContainer(&container) };
    let extra = unsafe { lm.extraLineFragmentRect() };
    (used.origin.y + used.size.height).max(extra.origin.y + extra.size.height)
        + 2.0 * text.textContainerInset().height
}

/// Shows the text of the scroll view from its top when it fits `h` (its frame).
pub(crate) fn keep_in_view_of(view: &NSScrollView, content_h: f64) {
    if content_h <= view.frame().size.height + 0.5 {
        view.contentView().scrollToPoint(NSPoint::ZERO);
        view.reflectScrolledClipView(&view.contentView());
    }
}

fn hex_color(css: &str) -> Option<Retained<NSColor>> {
    let h = css.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some(NSColor::colorWithSRGBRed_green_blue_alpha(
        ((v >> 16) & 255) as f64 / 255.0,
        ((v >> 8) & 255) as f64 / 255.0,
        (v & 255) as f64 / 255.0,
        1.0,
    ))
}

/// `{"name":"r,g,b",…}` as a map.
fn parse_colors(json: &str) -> HashMap<String, (u8, u8, u8)> {
    let mut strings = Vec::new();
    let mut cur = String::new();
    let mut in_str = false;
    let mut esc = false;
    for c in json.chars() {
        if in_str {
            if esc {
                cur.push(c);
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c == '"' {
                strings.push(std::mem::take(&mut cur));
                in_str = false;
            } else {
                cur.push(c);
            }
        } else if c == '"' {
            in_str = true;
        }
    }
    let mut map = HashMap::new();
    for pair in strings.chunks(2) {
        if let [name, rgb] = pair {
            let n: Vec<u8> = rgb.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            if let [r, g, b] = n[..] {
                map.insert(name.clone(), (r, g, b));
            }
        }
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_markers_continue() {
        assert_eq!(list_marker("- a"), Some(("- ".into(), "a".into())));
        assert_eq!(list_marker("  - [x] done"), Some(("  - [ ] ".into(), "done".into())));
        assert_eq!(list_marker("3. c"), Some(("4. ".into(), "c".into())));
        assert_eq!(list_marker("plain"), None);
    }

    #[test]
    fn colours_parse() {
        let m = parse_colors("{\"a\":\"1,2,3\",\"б\":\"255,0,9\"}");
        assert_eq!(m["a"], (1, 2, 3));
        assert_eq!(m["б"], (255, 0, 9));
    }
}

/// The notes editor in use: the native one, or (YATT_WEB_EDITOR=1) the web one.
pub enum AnyEditor {
    Native(NotesEditor),
    Web(crate::editor::NotesEditor),
}

impl AnyEditor {
    /// The title is the document's first line (the native editor); the web one
    /// keeps it a field of its own above the notes.
    pub fn has_doc_title(&self) -> bool {
        matches!(self, Self::Native(_))
    }

    /// Loads a task: `title` and `md` (the web editor takes the notes only).
    pub fn set_document(&self, title: &str, md: &str, key: &str) {
        match self {
            Self::Native(e) => e.set_task(title, md, key),
            Self::Web(e) => e.set_markdown(md, key),
        }
    }

    pub fn new(mtm: MainThreadMarker, on_msg: impl Fn(EditorMsg) + 'static) -> Self {
        if std::env::var_os("YATT_WEB_EDITOR").is_some() {
            Self::Web(crate::editor::NotesEditor::new(mtm, on_msg))
        } else {
            Self::Native(NotesEditor::new(mtm, on_msg))
        }
    }

    /// The view that goes into the pane.
    pub fn view(&self) -> Retained<NSView> {
        match self {
            Self::Native(e) => Retained::into_super(e.view.clone()),
            Self::Web(e) => Retained::into_super(e.view.clone()),
        }
    }

    /// What takes the keyboard.
    pub fn responder(&self) -> Retained<NSView> {
        match self {
            Self::Native(e) => Retained::into_super(Retained::into_super(Retained::into_super(e.text.clone()))),
            Self::Web(e) => Retained::into_super(e.view.clone()),
        }
    }

    pub fn set_tag_colors(&self, json: &str) {
        match self {
            Self::Native(e) => e.set_tag_colors(json),
            Self::Web(e) => e.set_tag_colors(json),
        }
    }
    pub fn set_ink(&self, css: &str) {
        match self {
            Self::Native(e) => e.set_ink(css),
            Self::Web(e) => e.set_ink(css),
        }
    }
    pub fn set_page_width(&self, w: f64) {
        match self {
            Self::Native(e) => e.set_page_width(w),
            Self::Web(e) => e.set_page_width(w),
        }
    }
    pub fn flush(&self) {
        match self {
            Self::Native(e) => e.flush(),
            Self::Web(e) => e.flush(),
        }
    }
    pub fn flush_then(&self, done: impl FnOnce() + 'static) {
        match self {
            Self::Native(e) => e.flush_then(done),
            Self::Web(e) => e.flush_then(done),
        }
    }
    pub fn undo(&self, redo: bool) {
        match self {
            Self::Native(e) => e.undo(redo),
            Self::Web(e) => e.undo(redo),
        }
    }
    pub fn focus(&self) {
        match self {
            Self::Native(e) => e.focus(),
            Self::Web(e) => e.focus(),
        }
    }
    pub fn debug_self_test(&self) -> String {
        match self {
            Self::Native(e) => e.self_test_switching(),
            Self::Web(_) => "web editor".into(),
        }
    }
    pub fn debug_click_box(&self, k: usize, shift: bool) {
        if let Self::Native(e) = self {
            e.debug_click_box(k, shift);
        }
    }
    pub fn debug_print_html(&self) {
        match self {
            Self::Native(e) => e.debug_print_html(),
            Self::Web(e) => e.debug_print_html(),
        }
    }
    pub fn debug_type(&self, text: &str) {
        match self {
            Self::Native(e) => e.debug_type(text),
            Self::Web(e) => e.debug_type(text),
        }
    }

    /// Development aid: replaces the title (the native one: its first line).
    pub fn debug_set_title(&self, title: &str) {
        if let Self::Native(e) = self {
            e.debug_set_title(title);
        }
    }

    pub fn debug_string(&self) -> String {
        match self {
            Self::Native(e) => e.debug_string(),
            Self::Web(_) => String::new(),
        }
    }

    pub fn debug_undo(&self) -> bool {
        match self {
            Self::Native(e) => e.debug_undo(),
            Self::Web(_) => false,
        }
    }
}
