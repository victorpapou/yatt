//! The task inspector: the open task in a native inspector pane on the right of
//! the board (a split-view item, as in Calendar or Finder), so the board stays in
//! view and clickable. Title and stats under a header in the card's colour, the
//! markdown notes editor and the latest time entries. Opening and closing is the
//! split item's own collapse animation; the content fades with it.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use objc2::rc::{Retained, Weak as ObjcWeak};
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAppearanceCustomization, NSButton, NSColor, NSFont, NSFontWeightMedium, NSFontWeightRegular,
    NSLineBreakMode, NSMenu, NSMenuItem, NSPasteboard,
    NSPasteboardTypeString, NSTextField, NSView,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString, ns_string};
use yatt_core::{Status, TaskId};

use crate::classes::{ActionTarget, Fill, FillView, FlippedView, PanelView};
use crate::editor::EditorMsg;
use crate::notes::AnyEditor;
use crate::model::{CardSnap, UiEvent, format_duration};
use crate::picker::{Current, Picker};
use crate::style;
use crate::window::Sink;

/// The time entries' line at the bottom.
const FOOTER_H: f64 = 52.0;
const PANEL_PAD: f64 = 24.0;

pub struct Modal {
    /// The inspector's content view.
    pub panel: Retained<PanelView>,
    material: Retained<objc2_app_kit::NSVisualEffectView>,
    title: Retained<NSTextField>,
    /// Covers the header; a click on it starts editing the title.
    rename: Retained<NSButton>,
    stats: Retained<NSTextField>,
    /// The subtasks the checklist lines of the notes make, as last sent.
    subs_known: Rc<RefCell<HashMap<TaskId, Vec<(String, bool)>>>>,
    /// The tags the #tags of the notes make, as last sent.
    tags_known: Rc<RefCell<HashMap<TaskId, Vec<String>>>>,
    /// The tag colours last given to the editor.
    colors_sent: RefCell<String>,
    /// The tags, as capsules; Enter or a comma adds one.
    tags: Rc<crate::tags::Tags>,
    rules: [Retained<FillView>; 2],
    editor: AnyEditor,
    editor_clip: Retained<FlippedView>,
    /// The time entries' one line, and every entry, as written.
    times: Retained<NSButton>,
    all_entries: Rc<RefCell<Vec<String>>>,
    /// The open task's time log, for the time editor.
    log: Rc<RefCell<(Option<TaskId>, Vec<crate::model::LogEntry>)>>,
    time_editor: Rc<crate::timeedit::TimeEditor>,
    look: Retained<NSButton>,
    picker: Rc<Picker>,
    /// The open task's colour.
    hue: Cell<usize>,
    /// The height of the titlebar with the toolbar: where the header starts.
    top: Cell<f64>,
    /// The task on screen, shared with the callbacks.
    open: Rc<Cell<Option<TaskId>>>,
    /// Last title known to match the store, per task, to tell edits from echoes.
    title_known: Rc<RefCell<HashMap<TaskId, String>>>,
    sink: Sink,
    /// Notes known to match the store, per task: a late flush from the editor may
    /// belong to a task that is no longer open.
    notes_known: Rc<RefCell<HashMap<TaskId, String>>>,
    /// The editor's keys for the tasks it has shown.
    keys: Rc<RefCell<HashMap<String, TaskId>>>,
    _retained: Vec<Retained<AnyObject>>,
}

impl Modal {
    /// Development aid: the time editor with a sample log, as a PNG.
    pub fn debug_time_editor(&self, path: &str) -> bool {
        let now = 1_800_000_000_000_i64;
        let log: Vec<crate::model::LogEntry> = (0..4)
            .map(|i| crate::model::LogEntry {
                id: format!("e{i}"),
                start_ms: now - (i + 1) * 5_400_000,
                end_ms: Some(now - (i + 1) * 5_400_000 + (i + 1) * 900_000),
            })
            .collect();
        self.time_editor.debug_png(yatt_core::TaskId::new(), &log, path)
    }

    pub fn new(mtm: MainThreadMarker, sink: &Sink) -> Self {
        let open: Rc<Cell<Option<TaskId>>> = Rc::new(Cell::new(None));
        let title_known = Rc::new(RefCell::new(HashMap::new()));
        let notes_known: Rc<RefCell<HashMap<TaskId, String>>> = Rc::default();
        let keys: Rc<RefCell<HashMap<String, TaskId>>> = Rc::default();
        let mut retained: Vec<Retained<AnyObject>> = Vec::new();

        let panel = PanelView::new(mtm);
        // The system's own material behind the pane, as an inspector has it.
        let material = objc2_app_kit::NSVisualEffectView::new(mtm);
        material.setMaterial(objc2_app_kit::NSVisualEffectMaterial::Sidebar);
        material.setBlendingMode(objc2_app_kit::NSVisualEffectBlendingMode::BehindWindow);
        material.setState(objc2_app_kit::NSVisualEffectState::FollowsWindowActiveState);
        material.setAutoresizingMask(
            objc2_app_kit::NSAutoresizingMaskOptions::ViewWidthSizable
                | objc2_app_kit::NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        // The inspector's own translucent material (the window is not opaque, so it
        // shows what lies behind the window, blurred).
        material.setState(objc2_app_kit::NSVisualEffectState::Active);
        panel.addSubview(&material);
        panel.setWantsLayer(true);
        // The pane is the window's glass itself: nothing of its own behind it.
        let content = &panel;
        let title = NSTextField::textFieldWithString(ns_string!(""), mtm);
        // Semibold (asked for), with Notion's placeholder when it is empty.
        title.setFont(Some(&NSFont::systemFontOfSize_weight(22.0, unsafe {
            objc2_app_kit::NSFontWeightSemibold
        })));
        title.setPlaceholderString(Some(ns_string!("Без названия")));
        // `textFieldWithString` makes a read-only label; the title must be typed into.
        title.setEditable(true);
        title.setSelectable(true);
        title.setBordered(false);
        title.setBezeled(false);
        title.setDrawsBackground(false);
        title.setFocusRingType(objc2_app_kit::NSFocusRingType::None);
        title.setLineBreakMode(NSLineBreakMode::ByWordWrapping);
        title.setUsesSingleLineMode(false);
        title.setMaximumNumberOfLines(0);
        if let Some(cell) = title.cell() {
            cell.setSendsActionOnEndEditing(true);
            cell.setScrollable(false);
            cell.setWraps(true);
        }
        let on_return: Rc<RefCell<Option<Box<dyn Fn()>>>> = Rc::default();
        {
            let (sink, open, known) = (sink.clone(), open.clone(), title_known.clone());
            let field = ObjcWeak::from_retained(&title);
            let on_return = on_return.clone();
            let target = ActionTarget::new(mtm, move || {
                // Return (not a click elsewhere) goes on into the text.
                let event = objc2_app_kit::NSApplication::sharedApplication(mtm).currentEvent();
                if event.is_some_and(|e| e.r#type() == objc2_app_kit::NSEventType::KeyDown && matches!(e.keyCode(), 36 | 76))
                    && let Some(f) = on_return.borrow().as_ref()
                {
                    f();
                }
                let (Some(field), Some(id)) = (field.load(), open.get()) else {
                    return;
                };
                let text = field.stringValue().to_string().trim().to_string();
                crate::eventlog::log(format!("title action: {text:?} known {:?}", known.borrow().get(&id)));
                if !text.is_empty() && known.borrow().get(&id) != Some(&text) {
                    known.borrow_mut().insert(id, text.clone());
                    sink(UiEvent::Rename(id, text));
                }
            });
            unsafe {
                title.setTarget(Some(&target));
                title.setAction(Some(ActionTarget::sel()));
            }
            retained.push(Retained::into_super(Retained::into_super(target)));
        }

        // The title grows and shrinks with what is typed: lay the page out again.
        {
            let pane = ObjcWeak::from_retained(&panel);
            let block = block2::RcBlock::new(move |_n: std::ptr::NonNull<objc2_foundation::NSNotification>| {
                if let Some(p) = pane.load()
                    && let Some(f) = objc2::DefinedClass::ivars(&*p).on_layout.borrow().as_ref()
                {
                    f();
                }
            });
            for name in [
                unsafe { objc2_app_kit::NSControlTextDidChangeNotification },
                unsafe { objc2_app_kit::NSControlTextDidEndEditingNotification },
            ] {
                let observer = unsafe {
                    objc2_foundation::NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                        Some(name),
                        Some(&title),
                        None,
                        &block,
                    )
                };
                retained.push(unsafe { Retained::cast_unchecked::<AnyObject>(observer) });
            }
        }

        let stats = small_label(mtm);

        let subs_known: Rc<RefCell<HashMap<TaskId, Vec<(String, bool)>>>> = Rc::default();
        let tags_known: Rc<RefCell<HashMap<TaskId, Vec<String>>>> = Rc::default();
        let tags = crate::tags::Tags::new(mtm);

        let editor = {
            let (sink, open, known) = (sink.clone(), open.clone(), notes_known.clone());
            let (keys, subs_known, tags_known, title_known) =
                (keys.clone(), subs_known.clone(), tags_known.clone(), title_known.clone());
            AnyEditor::new(mtm, move |msg| match msg {
                EditorMsg::Title { key, title } => {
                    // The title line of the document, filed under its task.
                    let Some(id) = keys.borrow().get(&key).copied() else {
                        return;
                    };
                    let text = title.trim().to_string();
                    let known = title_known.borrow().get(&id).cloned();
                    title_known.borrow_mut().insert(id, text.clone());
                    // An empty title is no title: the stored one stays (the
                    // document's title line cannot be emptied for good — the
                    // next update puts the stored title back).
                    if !text.is_empty() && known.as_deref() != Some(text.as_str()) {
                        sink(UiEvent::Rename(id, text));
                    }
                }
                EditorMsg::Notes { key, md } => {
                    // Filed under the task the notes were typed into, open or not.
                    let Some(id) = keys.borrow().get(&key).copied() else {
                        return;
                    };
                    if known.borrow().get(&id) != Some(&md) {
                        known.borrow_mut().insert(id, md.clone());
                        // The notes first: a render between the events below must
                        // not see the old text and reload the editor under the caret.
                        sink(UiEvent::SetNotes(id, md.clone()));
                        // The checklist lines are the task's subtasks.
                        let list = checklist(&md);
                        if subs_known.borrow().get(&id) != Some(&list) {
                            subs_known.borrow_mut().insert(id, list.clone());
                            sink(UiEvent::SetSubtasks { id, subtasks: list });
                        }
                        // The #tags are its tags.
                        let tags = hashtags(&md);
                        if tags_known.borrow().get(&id) != Some(&tags) {
                            tags_known.borrow_mut().insert(id, tags.clone());
                            sink(UiEvent::SetTags { id, tags });
                        }
                    }
                }
                EditorMsg::Close => {
                    if let Some(id) = open.get() {
                        sink(UiEvent::ToggleExpand(id));
                    }
                }
            })
        };
        // WKWebView is hosted by WebKit and can paint outside the panel's
        // animated bounds. Keep it in a flipped, layer-backed viewport so its
        // frame uses the same top-left coordinates as the panel content.
        let editor_clip = FlippedView::new(mtm, NSRect::ZERO);
        editor_clip.setWantsLayer(true);
        if let Some(layer) = editor_clip.layer() {
            layer.setMasksToBounds(true);
        }
        editor.view().setWantsLayer(true);
        if let Some(layer) = editor.view().layer() {
            layer.setMasksToBounds(true);
        }
        editor_clip.addSubview(&editor.view());
        // As in Notion: Return in the title goes on to a fresh line at the top of
        // the text (the field alone would just select its own text).
        {
            let body = ObjcWeak::from_retained(&editor.responder());
            *on_return.borrow_mut() = Some(Box::new(move || {
                let body = body.clone();
                // After the field has finished ending its editing.
                let later = block2::RcBlock::new(move |_: std::ptr::NonNull<objc2_foundation::NSTimer>| {
                    let Some(view) = body.load() else { return };
                    let Some(window) = view.window() else { return };
                    // The field sends its action twice for one Return: one new line.
                    if window.firstResponder().is_some_and(|r| std::ptr::addr_eq(&*r, &*view)) {
                        return;
                    }
                    window.makeFirstResponder(Some(&view));
                    if let Some(text) = view.downcast_ref::<objc2_app_kit::NSTextView>() {
                        let top = objc2_foundation::NSRange::new(0, 0);
                        if text.string().length() > 0 {
                            let _: () = unsafe {
                                objc2::msg_send![text, insertText: &*NSString::from_str("\n"), replacementRange: top]
                            };
                        }
                        text.setSelectedRange(top);
                    }
                });
                let _ = unsafe {
                    objc2_foundation::NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.0, false, &later)
                };
            }));
        }

        // The look and status, in a popover off a small button in the header.
        let picker = Rc::new(Picker::new(mtm, sink));
        let look = {
            let picker = picker.clone();
            let slot: Rc<RefCell<Option<Retained<NSButton>>>> = Rc::default();
            let anchor = slot.clone();
            let target = ActionTarget::new(mtm, move || {
                if let Some(b) = anchor.borrow().as_ref() {
                    picker.open(b);
                }
            });
            // No image of its own: AppKit stretched the button's image layer
            // out of shape. The icon is a bitmap under it (`look_icon`), drawn
            // like the cards' glyphs, aspect kept at any size.
            let b = unsafe {
                NSButton::buttonWithTitle_target_action(
                    ns_string!(""),
                    Some(&target),
                    Some(ActionTarget::sel()),
                    mtm,
                )
            };
            b.setBordered(false);
            b.setTransparent(true);
            b.setToolTip(Some(ns_string!("Цвет, иконка, статус")));
            *slot.borrow_mut() = Some(b.clone());
            retained.push(Retained::into_super(Retained::into_super(target)));
            b
        };
        // The time entries: one quiet line; a click lists them to copy, one or
        // all, exactly as written. A menu, so it scrolls however many there are.
        let all_entries: Rc<RefCell<Vec<String>>> = Rc::default();
        let log: Rc<RefCell<(Option<TaskId>, Vec<crate::model::LogEntry>)>> = Rc::default();
        let time_editor = crate::timeedit::TimeEditor::new(mtm, sink);
        let times = {
            let entries = all_entries.clone();
            let (log, editor) = (log.clone(), time_editor.clone());
            let slot: Rc<RefCell<Option<Retained<NSButton>>>> = Rc::default();
            let anchor = slot.clone();
            let target = ActionTarget::new(mtm, move || {
                let list = entries.borrow().clone();
                if let Some(b) = anchor.borrow().as_ref() {
                    // A click edits the time; with Option held it copies instead.
                    let option = objc2_app_kit::NSEvent::modifierFlags_class()
                        .contains(objc2_app_kit::NSEventModifierFlags::Option);
                    if option {
                        copy_menu(mtm, b, &list);
                    } else if let (Some(id), l) = &*log.borrow() {
                        editor.show(b, *id, l);
                    }
                }
            });
            let b = unsafe {
                NSButton::buttonWithTitle_target_action(
                    ns_string!(""),
                    Some(&target),
                    Some(ActionTarget::sel()),
                    mtm,
                )
            };
            b.setBordered(false);
            b.setAlignment(objc2_app_kit::NSTextAlignment::Left);
            b.setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(
                12.0,
                unsafe { NSFontWeightRegular },
            )));
            b.setToolTip(Some(ns_string!("Изменить время (с ⌥ — скопировать)")));
            *slot.borrow_mut() = Some(b.clone());
            retained.push(Retained::into_super(Retained::into_super(target)));
            b
        };

        // The whole header is a way into the title: a click anywhere on it puts
        // the caret there with the text selected, ready to be typed over.
        let rename = {
            let field = ObjcWeak::from_retained(&title);
            let target = ActionTarget::new(mtm, move || {
                if let Some(field) = field.load() {
                    if let Some(window) = field.window() {
                        window.makeFirstResponder(Some(&field));
                    }
                    unsafe { field.selectText(None) };
                }
            });
            let b = unsafe {
                NSButton::buttonWithTitle_target_action(
                    ns_string!(""),
                    Some(&target),
                    Some(ActionTarget::sel()),
                    mtm,
                )
            };
            b.setBordered(false);
            b.setTransparent(true);
            b.setToolTip(Some(ns_string!("Переименовать")));
            retained.push(Retained::into_super(Retained::into_super(target)));
            b
        };

        let rules = [
            FillView::new(mtm, Fill::Separator),
            FillView::new(mtm, Fill::Separator),
        ];
        let views: [&NSView; 9] = [
            &rename,
            &title,
            &stats,
            tags.as_view(),
            &look,
            &rules[0],
            &editor_clip,
            &rules[1],
            &times,
        ];
        for v in views {
            content.addSubview(v);
        }


        Self {
            panel,
            material,
            title,
            stats,
            subs_known,
            tags_known,
            colors_sent: RefCell::new(String::new()),
            tags,
            rules,
            editor,
            editor_clip,
            times,
            all_entries,
            log,
            time_editor,
            look,
            picker,
            hue: Cell::new(0),
            top: Cell::new(52.0),
            open,
            title_known,
            sink: sink.clone(),
            rename,
            notes_known,
            keys,
            _retained: retained,
        }
    }

    /// Sends the notes still waiting to be saved, then calls `done`.
    pub fn flush_then(&self, done: impl FnOnce() + 'static) {
        self.editor.flush_then(done);
    }

    /// Undo or redo in the notes editor.
    pub fn editor_undo(&self, redo: bool) {
        self.editor.undo(redo);
    }

    /// Development aid: types `title` over the open task's title and `notes` into
    /// its notes, leaving both still being edited.
    pub fn debug_type(&self, title: &str, notes: &str) {
        if self.editor.has_doc_title() {
            self.editor.debug_set_title(title);
        } else {
            if let Some(window) = self.panel.window() {
                window.makeFirstResponder(Some(&self.title));
            }
            if let Some(field) = self.title.currentEditor() {
                field.setString(&NSString::from_str(title));
            }
        }
        self.editor.debug_type(notes);
    }

    /// Development aid: the notes editor's text.
    pub fn debug_notes(&self) -> String {
        self.editor.debug_string()
    }

    /// Development aid: undo in the notes editor, through its own undo manager.
    pub fn editor_undo_native(&self) -> bool {
        self.editor.debug_undo()
    }

    pub fn debug_click_box(&self, k: usize, shift: bool) {
        self.editor.debug_click_box(k, shift);
    }

    pub fn debug_self_test(&self) -> String {
        self.editor.debug_self_test()
    }

    pub fn debug_print_editor(&self) {
        self.editor.debug_print_html();
    }

    /// Development aid: the panel's material and window state, on stderr.
    pub fn debug_window_state(&self) -> String {
        let appearance = self.panel.effectiveAppearance().name().to_string();
        let (opaque, bg) = self.panel.window().map_or((false, String::new()), |w| {
            let bg = format!("{:?}", w.backgroundColor());
            (w.isOpaque(), bg)
        });
        format!(
            "panel alpha {:.2} material hidden {} window opaque {} appearance {} bg {}",
            self.panel.alphaValue(),
            self.material.isHidden(),
            opaque,
            appearance,
            bg
        )
    }

    /// Development aid: the panel's frame, angle (always 0), how open it is
    /// (0 or 1) and its alphas (dim and card text are gone: 0).
    pub fn debug_state(&self) -> (NSRect, f64, f64, [f64; 4]) {
        let open = if self.open.get().is_some() { 1.0 } else { 0.0 };
        (
            self.panel.frame(),
            0.0,
            open,
            [0.0, self.panel.alphaValue(), self.panel.alphaValue(), 0.0],
        )
    }

    /// Development aid: where the editor sits in the panel, on stderr.
    pub fn debug_editor_geometry(&self) {
        let f = self
            .editor
            .view()
            .convertRect_toView(self.editor.view().bounds(), Some(&self.panel));
        eprintln!(
            "editor view in panel: x {:.1} y {:.1} w {:.1} h {:.1}; panel w {:.1} h {:.1}",
            f.origin.x,
            f.origin.y,
            f.size.width,
            f.size.height,
            self.panel.frame().size.width,
            self.panel.frame().size.height
        );
    }

    /// Lets the tags' relayout reach the pane (set once the window exists).
    pub fn on_subtasks_resize(&self, f: impl Fn() + Clone + 'static) {
        *self.tags.on_resize.borrow_mut() = Some(Box::new(f));
    }

    /// The tags' capsules in their (possibly new) colours.
    pub fn refresh_tag_colors(&self) {
        self.tags.refresh();
    }

    pub fn open_task(&self) -> Option<TaskId> {
        self.open.get()
    }

    /// Lays the content out in the panel's current size; the header starts `top`
    /// down, below the toolbar.
    /// The pane's own material: on in a window of its own; off in the
    /// inspector, where the split view's inspector background shows.
    pub fn set_material(&self, on: bool) {
        self.material.setHidden(!on);
    }

    pub fn layout(&self, top: f64) {
        self.top.set(top);
        self.material.setFrame(self.panel.bounds());
        let size = self.panel.bounds().size;
        let (w, h) = (size.width, size.height);
        let pad = PANEL_PAD;
        let iw = (w - 2.0 * pad).max(0.0);
        let ty = top + 12.0;
        // The title is the document's first line in the native editor; the web
        // one keeps it a field of its own above the notes.
        let doc_title = self.editor.has_doc_title();
        self.title.setHidden(doc_title);
        // Tags live in the notes' text only; the design's header is the title.
        self.tags.view.setHidden(true);
        self.stats.setHidden(true);
        self.times.setHidden(true);
        for r in &self.rules {
            r.setHidden(true);
        }
        // The title wraps to whatever it needs (an empty one keeps its
        // placeholder's line).
        // While it is typed into, the text is the field editor's, not the cell's:
        // measure that on a copy of the cell.
        let title_h: f64 = if doc_title {
            0.0
        } else {
            self.title.cell().map_or(28.0, |c| {
                let typed = self.title.currentEditor().map(|e| e.string());
                let measure: Retained<objc2_app_kit::NSCell> = match &typed {
                    Some(t) => {
                        let copy: Retained<objc2_app_kit::NSCell> = unsafe { Retained::cast_unchecked(objc2_foundation::NSCopying::copy(&*c)) };
                        copy.setStringValue(t);
                        copy
                    }
                    None => c,
                };
                measure.cellSizeForBounds(NSRect::new(NSPoint::ZERO, NSSize::new(iw, 10_000.0))).height
            })
            .max(28.0)
        };
        let header_h = if doc_title { 0.0 } else { title_h + 12.0 };
        self.rename.setHidden(doc_title);
        self.rename.setFrame(NSRect::new(
            NSPoint::new(0.0, top),
            NSSize::new(w, header_h),
        ));
        if !doc_title {
            self.title.setFrame(NSRect::new(
                NSPoint::new(pad - 2.0, ty),
                NSSize::new(iw, title_h),
            ));
        }
        // The look button is only the picker's anchor, at the pane's top right
        // (its real button is in the toolbar's inspector section).
        self.look.setFrame(NSRect::new(
            NSPoint::new(w - pad - 28.0, top - 40.0),
            NSSize::new(28.0, 28.0),
        ));
        self.stats.setFrame(NSRect::new(
            NSPoint::new(pad, ty + 32.0),
            NSSize::new(iw, 16.0),
        ));
        self.rules[0].setFrame(NSRect::new(
            NSPoint::new(0.0, top + header_h),
            NSSize::new(w, 1.0),
        ));
        let editor_top = top + header_h;
        // The notes run up under the bar, inset by it: the system's own soft
        // scroll edge (its progressive blur) lies over them up there.
        let editor_size = NSSize::new(w, h.max(0.0));
        self.editor_clip
            .setFrame(NSRect::new(NSPoint::ZERO, editor_size));
        let view = self.editor.view();
        view.setFrame(NSRect::new(NSPoint::ZERO, editor_size));
        if let Some(scroll) = view.downcast_ref::<objc2_app_kit::NSScrollView>() {
            let inset = objc2_foundation::NSEdgeInsets { top: editor_top, left: 0.0, bottom: 0.0, right: 0.0 };
            if scroll.contentInsets().top != editor_top {
                scroll.setContentInsets(inset);
            }
            // No system pocket over the notes: on the window's one sheet it
            // draws a hard band; the notes' own fade is the soft edge.
            unsafe {
                use objc2::{msg_send, sel};
                let ok: bool = msg_send![scroll, respondsToSelector: sel!(setAllowedPocketEdges:)];
                if ok {
                    let _: () = msg_send![scroll, setAllowedPocketEdges: 0usize];
                }
            }
            if std::env::var_os("YATT_NO_FADE").is_none() {
                fade_edges(&scroll.contentView(), editor_top);
            }
        }
        self.editor.set_page_width(w);
    }

    /// Shows `snap` in the inspector (the pane itself opens in the window).
    pub fn open(&self, snap: &CardSnap, status: Status) {
        self.open.set(Some(snap.id));
        self.title_known
            .borrow_mut()
            .insert(snap.id, snap.title.clone());
        let key = snap.id.to_string();
        self.keys.borrow_mut().insert(key.clone(), snap.id);
        self.notes_known
            .borrow_mut()
            .insert(snap.id, snap.notes.clone());
        self.title.setStringValue(&NSString::from_str(&snap.title));
        // Subtasks made before the checklist lived in the notes join them as
        // checklist lines (once; the notes are then the one place for them).
        let mut notes = snap.notes.clone();
        if !snap.subtasks.is_empty() && checklist(&notes).is_empty() {
            if !notes.trim().is_empty() {
                notes.push_str("\n\n");
            }
            let lines: Vec<String> = snap
                .subtasks
                .iter()
                .map(|(t, d)| format!("- [{}] {t}", if *d { "x" } else { " " }))
                .collect();
            notes.push_str(&lines.join("\n"));
            self.notes_known.borrow_mut().insert(snap.id, notes.clone());
            (self.sink)(UiEvent::SetNotes(snap.id, notes.clone()));
        }
        // Tags set before they lived in the notes join them as #tags (once).
        let present = hashtags(&notes);
        let missing: Vec<&String> = snap.tags.iter().filter(|t| !present.contains(t)).collect();
        if !missing.is_empty() {
            if !notes.trim().is_empty() {
                notes.push_str("\n\n");
            }
            let line: Vec<String> = missing.iter().map(|t| format!("#{t}")).collect();
            notes.push_str(&line.join(" "));
            self.notes_known.borrow_mut().insert(snap.id, notes.clone());
            (self.sink)(UiEvent::SetNotes(snap.id, notes.clone()));
        }
        self.tags_known
            .borrow_mut()
            .insert(snap.id, hashtags(&notes));
        self.subs_known
            .borrow_mut()
            .insert(snap.id, checklist(&notes));
        self.editor.set_document(&snap.title, &notes, &key);
        self.update(snap, status);
        self.layout(self.top.get());
        if let Some(window) = self.panel.window() {
            window.makeFirstResponder(Some(&self.editor.responder()));
        }
        self.editor.focus();
    }

    /// Sends the title field's text as a rename if it differs from the stored one.
    fn commit_title(&self) {
        let Some(id) = self.open.get() else { return };
        let text = self.title.stringValue().to_string().trim().to_string();
        crate::eventlog::log(format!("commit_title on close: {text:?}"));
        if !text.is_empty() && self.title_known.borrow().get(&id) != Some(&text) {
            self.title_known.borrow_mut().insert(id, text.clone());
            (self.sink)(UiEvent::Rename(id, text));
        }
    }

    /// Saves what is typed and lets go of the open task (the pane itself closes
    /// in the window, or the next task is shown in it).
    pub fn close(&self) {
        self.editor.flush();
        // Another card or the close button comes before the field's end-editing
        // action runs: commit the typed title here, while the task is still open.
        self.commit_title();
        self.picker.close();
        if let Some(window) = self.panel.window() {
            window.makeFirstResponder(None);
        }
        self.open.set(None);
    }

    /// The window turned light or dark: the header in the new colours (the next
    /// `update` sets the ink).
    pub fn restyle(&self) {}

    /// The palette button in the toolbar: the look and status popover.
    pub fn toggle_picker(&self) {
        self.picker.open(&self.look);
    }

    /// The trash button in the toolbar.
    pub fn delete_open(&self) {
        if let Some(id) = self.open.get() {
            (self.sink)(UiEvent::Delete(id));
        }
    }

    /// The close button in the toolbar.
    pub fn close_open(&self) {
        if let Some(id) = self.open.get() {
            (self.sink)(UiEvent::ToggleExpand(id));
        }
    }

    /// Refreshes what the open task shows, without touching what is being typed.
    pub fn update(&self, snap: &CardSnap, status: Status) {
        let title_changed =
            self.title_known.borrow().get(&snap.id) != Some(&snap.title);
        if self.title.currentEditor().is_none() && title_changed {
            self.title.setStringValue(&NSString::from_str(&snap.title));
            self.layout(self.top.get());
        }
        self.title_known
            .borrow_mut()
            .insert(snap.id, snap.title.clone());
        // The document changed elsewhere (undo): reload the editor. The title
        // is its first line, so a new title reloads it too.
        if title_changed || self.notes_known.borrow().get(&snap.id) != Some(&snap.notes) {
            self.notes_known
                .borrow_mut()
                .insert(snap.id, snap.notes.clone());
            self.keys.borrow_mut().insert(snap.id.to_string(), snap.id);
            self.editor
                .set_document(&snap.title, &snap.notes, &snap.id.to_string());
        }
        self.tags.set(&snap.tags);
        // The capsules of the #tags in the notes, in their colours.
        let colors: Vec<String> = hashtags(&snap.notes)
            .iter()
            .map(|t| format!("{}:{}", json_str(t), json_str(&style::tag_css(t))))
            .collect();
        let json = format!("{{{}}}", colors.join(","));
        if *self.colors_sent.borrow() != json {
            self.editor.set_tag_colors(&json);
            *self.colors_sent.borrow_mut() = json;
        }
        let stats = format!(
            "{}{}  ·  сегодня {}  ·  🍅 {}",
            if snap.tracking { "● " } else { "" },
            format_duration(snap.total_ms),
            format_duration(snap.today_ms),
            snap.pomodoros
        );
        self.stats.setStringValue(&NSString::from_str(&stats));
        let hue = style::hue_of(snap.id);
        self.hue.set(hue);
        self.title.setTextColor(Some(&NSColor::labelColor()));
        self.stats.setTextColor(Some(&NSColor::secondaryLabelColor()));
        self.picker.show_task(Current {
            id: Some(snap.id),
            color: snap.color,
            icon: snap.icon.clone(),
            status: Some(status),
        });
        // The notes sit on the window's own background, in its ordinary ink.
        self.editor.set_ink(&style::editor_ink_css());
        let line = match snap.entries.len() {
            0 => "Записей времени пока нет".to_string(),
            n => format!(
                "{}  ·  {}  ⌄",
                snap.entries[0],
                if n == 1 {
                    "1 запись".to_string()
                } else {
                    format!("{n} {}", plural(n, "запись", "записи", "записей"))
                }
            ),
        };
        self.times.setTitle(&NSString::from_str(&line));
        self.times
            .setContentTintColor(Some(&NSColor::secondaryLabelColor()));
        *self.all_entries.borrow_mut() = snap.entries.clone();
        *self.log.borrow_mut() = (Some(snap.id), snap.log.clone());
        self.time_editor.refresh(snap.id, &snap.log);
    }
}

/// A string as a JSON literal.
fn json_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push(' '),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The #tags written in Markdown notes, once each, in order of appearance: a `#`
/// at the start of a word followed by letters, digits, `_` or `-` (so `# Title`
/// is a heading, not a tag); code (fenced or inline) is left out.
pub fn hashtags(md: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut fenced = false;
    for line in md.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        // Without `inline code` spans.
        let mut text = String::new();
        let mut in_code = false;
        for c in line.chars() {
            if c == '`' {
                in_code = !in_code;
            } else if !in_code {
                text.push(c);
            }
        }
        let chars: Vec<char> = text.chars().collect();
        for i in 0..chars.len() {
            if chars[i] != '#' || (i > 0 && !(chars[i - 1].is_whitespace() || chars[i - 1] == '(')) {
                continue;
            }
            let tag: String = chars[i + 1..]
                .iter()
                .take_while(|c| c.is_alphanumeric() || **c == '_' || **c == '-')
                .collect();
            if !tag.is_empty() && !out.contains(&tag) {
                out.push(tag);
            }
        }
    }
    out
}

/// The checklist lines of Markdown notes (`- [ ] title`, `- [x] title`, at any
/// indent, also with `*`): the task's subtasks, title and whether it is ticked.
pub fn checklist(md: &str) -> Vec<(String, bool)> {
    md.lines()
        .filter_map(|line| {
            let t = line.trim_start();
            let rest = t.strip_prefix("- ").or_else(|| t.strip_prefix("* "))?;
            let (done, title) = if let Some(r) = rest.strip_prefix("[ ] ") {
                (false, r)
            } else if let Some(r) = rest.strip_prefix("[x] ").or_else(|| rest.strip_prefix("[X] ")) {
                (true, r)
            } else {
                return None;
            };
            let title = title.trim();
            (!title.is_empty()).then(|| (title.to_string(), done))
        })
        .collect()
}

fn plural(n: usize, one: &'static str, few: &'static str, many: &'static str) -> &'static str {
    match (n % 10, n % 100) {
        (1, x) if x != 11 => one,
        (2..=4, x) if !(12..=14).contains(&x) => few,
        _ => many,
    }
}

/// The time entries to copy, under `anchor`: all of them, or any one, each
/// exactly as written.
fn copy_menu(mtm: MainThreadMarker, anchor: &NSButton, entries: &[String]) {
    if entries.is_empty() {
        return;
    }
    let menu = NSMenu::new(mtm);
    let mut targets = Vec::new();
    let mut item = |title: &str, text: String| {
        let t = ActionTarget::new(mtm, move || {
            let pb = NSPasteboard::generalPasteboard();
            pb.clearContents();
            unsafe { pb.setString_forType(&NSString::from_str(&text), NSPasteboardTypeString) };
        });
        let it = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(title),
                Some(ActionTarget::sel()),
                ns_string!(""),
            )
        };
        unsafe { it.setTarget(Some(&t)) };
        menu.addItem(&it);
        targets.push(t);
    };
    item("Скопировать всё", entries.join("\n"));
    menu.addItem(&NSMenuItem::separatorItem(mtm));
    for e in entries {
        item(e, e.clone());
    }
    let at = NSPoint::new(0.0, anchor.bounds().size.height + 4.0);
    menu.popUpMenuPositioningItem_atLocation_inView(None, at, Some(anchor));
    drop(targets);
}

fn small_label(mtm: MainThreadMarker) -> Retained<NSTextField> {
    let l = NSTextField::labelWithString(ns_string!(""), mtm);
    l.setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(
        12.0,
        unsafe { NSFontWeightRegular },
    )));
    l.setTextColor(Some(&NSColor::secondaryLabelColor()));
    l
}

#[cfg(test)]
mod tests {
    use super::{checklist, hashtags};

    #[test]
    fn checklist_lines_are_the_subtasks() {
        let md = "# План\n\n- [x] Макеты\n- [ ] Сверстать\n  - [ ] вложенная\n* [X] Готово\n- обычный пункт\n- [ ] \nтекст";
        assert_eq!(
            checklist(md),
            vec![
                ("Макеты".to_string(), true),
                ("Сверстать".to_string(), false),
                ("вложенная".to_string(), false),
                ("Готово".to_string(), true),
            ]
        );
    }

    #[test]
    fn hashtags_are_words_after_a_hash() {
        let md = "# Заголовок\nпро #дизайн и #motion, ещё #дизайн\n`#код` и (#в-скобках)\n```\n#вблоке\n```\nссылка a#b";
        assert_eq!(hashtags(md), vec!["дизайн", "motion", "в-скобках"]);
    }

    #[test]
    fn two_tasks_keep_their_own_checklists() {
        let a = "- [x] a1\n- [ ] a2";
        let b = "заметка без подзадач";
        assert_eq!(checklist(a).len(), 2);
        assert!(checklist(b).is_empty());
    }
}

/// Height of the notes' fade at the bottom edge, in points.
const FADE_H: f64 = 56.0;

/// The notes fade out at the bottom edge (and into the bar at the top): an
/// alpha mask on the scroll view's clip view only, so its scroller is left
/// whole.
pub(crate) fn fade_edges(clip: &NSView, top: f64) {
    use objc2_quartz_core::{CAGradientLayer, CATransaction};
    clip.setWantsLayer(true);
    let Some(layer) = clip.layer() else { return };
    let mask = match unsafe { layer.mask() }.and_then(|m| m.downcast::<CAGradientLayer>().ok()) {
        Some(m) => m,
        None => {
            let m = CAGradientLayer::new();
            let obj = |a: f64| -> Retained<AnyObject> {
                let c = NSColor::colorWithWhite_alpha(0.0, a).CGColor();
                unsafe { Retained::retain(Retained::as_ptr(&c) as *mut AnyObject) }.expect("colour")
            };
            unsafe { m.setColors(Some(&objc2_foundation::NSArray::from_retained_slice(&[obj(0.0), obj(1.0), obj(1.0), obj(0.0)]))) };
            unsafe { layer.setMask(Some(&m)) };
            // The clip view's bounds move as it scrolls, and the mask with
            // them: it is put back on the visible rect at every scroll.
            clip.setPostsBoundsChangedNotifications(true);
            let weak_layer = objc2::rc::Weak::from_retained(&layer);
            let block = block2::RcBlock::new(move |_: std::ptr::NonNull<objc2_foundation::NSNotification>| {
                if let Some(l) = weak_layer.load() {
                    if let Some(m) = unsafe { l.mask() } {
                        CATransaction::begin();
                        CATransaction::setDisableActions(true);
                        m.setFrame(l.bounds());
                        CATransaction::commit();
                    }
                }
            });
            let token = unsafe {
                objc2_foundation::NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                    Some(objc2_app_kit::NSViewBoundsDidChangeNotification),
                    Some(clip),
                    None,
                    &block,
                )
            };
            std::mem::forget(token);
            m
        }
    };
    // The clip view's layer moves with its bounds as it scrolls: the mask is
    // set on the visible rect, in its own geometry (top-down when flipped).
    let b = layer.bounds();
    let h = b.size.height.max(1.0);
    let flipped = layer.isGeometryFlipped() || clip.isFlipped();
    let (start, end) = if flipped { (0.0, 1.0) } else { (1.0, 0.0) };
    mask.setStartPoint(objc2_foundation::NSPoint::new(0.5, start));
    mask.setEndPoint(objc2_foundation::NSPoint::new(0.5, end));
    let t = ((top - 20.0).max(0.0) / h).min(0.5);
    let t2 = (top / h).min(0.5);
    let f = (1.0 - FADE_H / h).max(0.5);
    unsafe {
        mask.setLocations(Some(&objc2_foundation::NSArray::from_retained_slice(&[
            objc2_foundation::NSNumber::new_f64(t),
            objc2_foundation::NSNumber::new_f64(t2),
            objc2_foundation::NSNumber::new_f64(f),
            objc2_foundation::NSNumber::new_f64(1.0),
        ])));
    }
    CATransaction::begin();
    CATransaction::setDisableActions(true);
    mask.setFrame(b);
    CATransaction::commit();
}

