//! Yatt core: one `gpui_kit_block_editor::Document` per column, commands,
//! `TaskId` attrs, `.ydoc` storage and one undo stack for the whole app.
//!
//! No GPUI context is required: `Document` is a plain yrs-backed structure.
//! Everything here must be called from the thread that opened the `Board`;
//! `Board` itself is not `Send`/`Sync` because `Document` is not.

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use gpui_kit_block_editor::{
    BlockSpec, Document, RICH_DOCUMENT_VERSION, RichDocument, RichNode, RichRun, Section,
    SectionKind,
};
use serde_json::Value;

/// The task-list attr that survives section recreation across columns.
const TASK_ID_ATTR: &str = "task_id";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ColumnId {
    Backlog,
    InProgress,
    Review,
    Done,
}

impl ColumnId {
    pub const ALL: [ColumnId; 4] = [
        ColumnId::Backlog,
        ColumnId::InProgress,
        ColumnId::Review,
        ColumnId::Done,
    ];

    pub fn file_name(self) -> &'static str {
        match self {
            ColumnId::Backlog => "backlog",
            ColumnId::InProgress => "in_progress",
            ColumnId::Review => "review",
            ColumnId::Done => "done",
        }
    }

    fn index(self) -> usize {
        match self {
            ColumnId::Backlog => 0,
            ColumnId::InProgress => 1,
            ColumnId::Review => 2,
            ColumnId::Done => 3,
        }
    }
}

/// User-facing board settings, persisted in `settings.json` next to
/// `columns/`. Defaults apply when the file is missing or unreadable.
#[derive(Clone, Copy, Debug)]
pub struct Settings {
    /// Checking a top-level task outside Done moves it (with its subtree)
    /// to the top of Done as one undo step.
    pub auto_move_done: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            auto_move_done: true,
        }
    }
}

/// One task row in a column snapshot. `id` is the `SectionId`; `task_id` is
/// the ULID stored in the content attrs and stable across columns.
#[derive(Clone, Debug)]
pub struct TaskRow {
    pub id: String,
    pub task_id: String,
    pub title: String,
    pub done: bool,
    /// Number of ancestor tasks; top-level tasks have depth 0.
    pub depth: u32,
    /// Nearest ancestor task's `SectionId`, if any.
    pub parent: Option<String>,
}

#[derive(Clone, Debug)]
pub enum Command {
    Create {
        column: ColumnId,
        /// Insert after this task; `None` appends at the end.
        after: Option<String>,
        title: String,
    },
    Rename {
        id: String,
        title: String,
    },
    Toggle {
        id: String,
    },
    Delete {
        ids: Vec<String>,
    },
    Indent {
        id: String,
    },
    Outdent {
        id: String,
    },
    Move {
        ids: Vec<String>,
        to: ColumnId,
        after: Option<String>,
    },
    SetAutoMoveDone {
        enabled: bool,
    },
    Undo,
    Redo,
}

#[derive(Debug)]
pub enum CoreError {
    NotFound,
    InvalidMove,
    Storage(String),
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CoreError::NotFound => write!(f, "task not found"),
            CoreError::InvalidMove => write!(f, "invalid move"),
            CoreError::Storage(message) => write!(f, "storage: {message}"),
        }
    }
}

impl std::error::Error for CoreError {}

/// One `columns_changed` notification, drained by the FFI layer.
#[derive(Clone, Debug)]
pub struct BoardEvent {
    pub columns: Vec<ColumnId>,
    pub version: u64,
    pub origin: Option<u64>,
}

/// A cross-column move kept whole so one undo step reverses it. yrs undo
/// managers are per `Document`, so the inverse is replayed manually.
struct MoveRecord {
    from: ColumnId,
    to: ColumnId,
    /// Subtree specs captured at move time, in order. Restoring these on
    /// undo also restores the pre-toggle checkbox state.
    specs: Vec<BlockSpec>,
    /// Specs re-inserted on redo; differ from `specs` when the move was
    /// triggered by `Toggle` (the checked flag is part of the move).
    redo_specs: Vec<BlockSpec>,
    /// Per-spec sibling anchor in the source column for restore.
    anchors_src: Vec<Option<String>>,
    /// Sibling anchor in the target column (`before` of `after`).
    anchor_dst: Option<String>,
    /// SectionIds currently living in `to`.
    live_ids: Vec<String>,
    /// SectionIds living in `from` right after an undo; `Some` only then.
    restored_ids: Option<Vec<String>>,
    /// Whether the tasks currently sit in `to`.
    in_target: bool,
}

/// One subtree participating in a cross-column move. `insert` is what lands
/// in the target (may carry a toggled checkbox), `restore` is what undo puts
/// back into the source.
struct MoveItem {
    /// Live `SectionId` in the source document, removed by the move.
    id: String,
    insert: BlockSpec,
    restore: BlockSpec,
    /// Next sibling in the source column at capture time.
    anchor_src: Option<String>,
}

/// Ops consumed by `Op::Doc`; `Move` records are produced by `move_across`.
enum Op {
    /// One or more column documents changed by a single command.
    Doc { columns: Vec<ColumnId> },
    Move(MoveRecord),
}

/// The whole board state. One per thread; see the module docs.
pub struct Board {
    root: PathBuf,
    dir: PathBuf,
    docs: [Document; 4],
    dirty: [bool; 4],
    settings: Settings,
    undo_ops: Vec<Op>,
    redo_ops: Vec<Op>,
    events: Vec<BoardEvent>,
    version: u64,
    next_command: u64,
    /// Set by `move_across`; consumed by the `Move` dispatch arm.
    pending_op: Option<Op>,
}

impl Board {
    /// Open (or create) the board under `data_dir`. Loads every column's
    /// `.ydoc` through `apply_update`; never through JSON or Markdown.
    pub fn open(data_dir: &Path) -> Result<Self, CoreError> {
        let columns_dir = data_dir.join("columns");
        fs::create_dir_all(&columns_dir).map_err(storage)?;

        let mut docs = Vec::with_capacity(4);
        for column in ColumnId::ALL {
            let path = columns_dir.join(format!("{}.ydoc", column.file_name()));
            let mut document = Document::new();
            match fs::read(&path) {
                Ok(bytes) => document
                    .apply_update(&bytes)
                    .map_err(|error| CoreError::Storage(error.to_string()))?,
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(storage(error)),
            }
            docs.push(document);
        }
        let docs: [Document; 4] = docs
            .try_into()
            .map_err(|_| CoreError::Storage("column count".into()))?;

        Ok(Self {
            root: data_dir.to_path_buf(),
            dir: columns_dir,
            docs,
            dirty: [false; 4],
            settings: load_settings(&data_dir.join("settings.json")),
            undo_ops: Vec::new(),
            redo_ops: Vec::new(),
            events: Vec::new(),
            version: 0,
            next_command: 0,
            pending_op: None,
        })
    }

    /// Current settings snapshot.
    pub fn settings(&self) -> Settings {
        self.settings
    }

    /// All tasks of a column in display order.
    pub fn snapshot(&self, column: ColumnId) -> Vec<TaskRow> {
        task_rows(&self.docs[column.index()])
    }

    /// Direct child tasks of `id`, in order. Searches every column.
    pub fn children(&self, id: &str) -> Vec<TaskRow> {
        let mut rows = Vec::new();
        for document in &self.docs {
            for row in task_rows(document) {
                if row.parent.as_deref() == Some(id) {
                    rows.push(row);
                }
            }
        }
        rows
    }

    /// Apply one command. Returns the command id echoed back in events.
    /// Mutations mark the touched columns dirty; `flush` persists them.
    pub fn dispatch(&mut self, command: Command) -> Result<u64, CoreError> {
        let command_id = self.next_id();
        match command {
            Command::Create {
                column,
                after,
                title,
            } => {
                let doc = &mut self.docs[column.index()];
                doc.stop_capturing();
                let list = ensure_root_list(doc)?;
                check_sibling(doc, &list, after.as_deref())?;
                let spec = task_spec(&title);
                let id = doc
                    .insert_block(Some(&list), after.as_deref(), &spec)
                    .map_err(invalid)?;
                self.after_mutation(command_id, &[column], Op::Doc {
                    columns: vec![column],
                });
                let _ = id;
            }
            Command::Rename { id, title } => {
                let (column, _) = self.locate(&id)?;
                let doc = &mut self.docs[column.index()];
                doc.stop_capturing();
                rename(doc, &id, &title)?;
                self.after_mutation(command_id, &[column], Op::Doc {
                    columns: vec![column],
                });
            }
            Command::Toggle { id } => {
                let (column, section) = self.locate(&id)?;
                let done = match section.kind {
                    SectionKind::ListItem { checked } => checked.unwrap_or(false),
                    _ => return Err(CoreError::InvalidMove),
                };
                if !done
                    && self.settings.auto_move_done
                    && column != ColumnId::Done
                    && !has_task_ancestor(&self.docs[column.index()], &section)
                {
                    // Check + move to the top of Done as one undo step: the
                    // checked flag travels inside the moved spec, so no
                    // separate `set_kind` entry is needed.
                    self.toggle_move_to_done(column, &id)?;
                    let columns = [column, ColumnId::Done];
                    match self.pending_op.take() {
                        Some(op) => self.after_mutation(command_id, &columns, op),
                        None => {
                            return Err(CoreError::Storage(
                                "toggle move produced no op".into(),
                            ));
                        }
                    }
                } else {
                    let doc = &mut self.docs[column.index()];
                    doc.stop_capturing();
                    doc.set_kind(
                        &id,
                        SectionKind::ListItem {
                            checked: Some(!done),
                        },
                    )
                    .map_err(invalid)?;
                    self.after_mutation(command_id, &[column], Op::Doc {
                        columns: vec![column],
                    });
                }
            }
            Command::Delete { ids } => {
                if ids.is_empty() {
                    return Ok(command_id);
                }
                // Group ids by column so each document removes its own subtree.
                let mut by_column: HashMap<ColumnId, Vec<String>> = HashMap::new();
                for id in &ids {
                    let (column, _) = self.locate(id)?;
                    by_column.entry(column).or_default().push(id.clone());
                }
                let mut columns = Vec::new();
                for (column, column_ids) in &by_column {
                    let doc = &mut self.docs[column.index()];
                    doc.begin_history_group();
                    for id in column_ids {
                        doc.remove_section(id).map_err(invalid)?;
                    }
                    doc.end_history_group();
                    doc.stop_capturing();
                    columns.push(*column);
                }
                columns.sort_by_key(|c| c.index());
                self.after_mutation(command_id, &columns, Op::Doc {
                    columns: columns.clone(),
                });
            }
            Command::Indent { id } => {
                let (column, _) = self.locate(&id)?;
                let doc = &mut self.docs[column.index()];
                doc.stop_capturing();
                doc.indent_section(&id).map_err(invalid)?;
                self.after_mutation(command_id, &[column], Op::Doc {
                    columns: vec![column],
                });
            }
            Command::Outdent { id } => {
                let (column, _) = self.locate(&id)?;
                let doc = &mut self.docs[column.index()];
                doc.stop_capturing();
                doc.outdent_section(&id).map_err(invalid)?;
                self.after_mutation(command_id, &[column], Op::Doc {
                    columns: vec![column],
                });
            }
            Command::Move { ids, to, after } => {
                if ids.is_empty() {
                    return Ok(command_id);
                }
                let (from, _) = self.locate(&ids[0])?;
                for id in &ids[1..] {
                    let (column, _) = self.locate(id)?;
                    if column != from {
                        return Err(CoreError::InvalidMove);
                    }
                }
                let columns = if from == to {
                    self.move_within(from, &ids, after.as_deref())?;
                    vec![from]
                } else {
                    self.move_across(from, to, &ids, after.as_deref())?;
                    vec![from, to]
                };
                // `move_within` produced a doc-level change; `move_across`
                // produced a manual record. Rebuild the op for the log.
                match self.pending_op.take() {
                    Some(op) => self.after_mutation(command_id, &columns, op),
                    None => self.after_mutation(command_id, &columns, Op::Doc {
                        columns: columns.clone(),
                    }),
                }
            }
            Command::SetAutoMoveDone { enabled } => {
                if self.settings.auto_move_done != enabled {
                    self.settings.auto_move_done = enabled;
                    self.save_settings()?;
                }
            }
            Command::Undo => self.undo(command_id)?,
            Command::Redo => self.redo(command_id)?,
        }
        Ok(command_id)
    }

    /// Persist `settings.json` atomically (temp file + rename).
    fn save_settings(&self) -> Result<(), CoreError> {
        let path = self.root.join("settings.json");
        let tmp = path.with_extension("json.tmp");
        let body = serde_json::json!({ "auto_move_done": self.settings.auto_move_done });
        fs::write(&tmp, body.to_string()).map_err(storage)?;
        fs::rename(&tmp, &path).map_err(storage)
    }

    /// Persist every dirty column. Atomic per file: temp + rename.
    pub fn flush(&mut self) -> Result<(), CoreError> {
        for column in ColumnId::ALL {
            if !self.dirty[column.index()] {
                continue;
            }
            let bytes = self.docs[column.index()].encode_state();
            let path = self.dir.join(format!("{}.ydoc", column.file_name()));
            let tmp = path.with_extension("ydoc.tmp");
            fs::write(&tmp, &bytes).map_err(storage)?;
            fs::rename(&tmp, &path).map_err(storage)?;
            self.dirty[column.index()] = false;
        }
        Ok(())
    }

    /// Drain pending `columns_changed` notifications.
    pub fn drain_events(&mut self) -> Vec<BoardEvent> {
        std::mem::take(&mut self.events)
    }

    fn next_id(&mut self) -> u64 {
        self.next_command += 1;
        self.next_command
    }

    /// Shared tail of every mutating command: task-id repair, dirty flags,
    /// event emission and undo-log bookkeeping.
    fn after_mutation(&mut self, command_id: u64, columns: &[ColumnId], op: Op) {
        for column in columns {
            let doc = &mut self.docs[column.index()];
            ensure_task_ids(doc);
            self.dirty[column.index()] = true;
        }
        self.version += 1;
        let mut touched: Vec<ColumnId> = columns.to_vec();
        touched.sort_by_key(|c| c.index());
        touched.dedup();
        self.events.push(BoardEvent {
            columns: touched,
            version: self.version,
            origin: Some(command_id),
        });
        self.undo_ops.push(op);
        self.redo_ops.clear();
    }

    fn locate(&self, id: &str) -> Result<(ColumnId, Section), CoreError> {
        for column in ColumnId::ALL {
            if let Some(section) = find_section(&self.docs[column.index()], id) {
                return Ok((column, section));
            }
        }
        Err(CoreError::NotFound)
    }

    fn undo(&mut self, command_id: u64) -> Result<(), CoreError> {
        let Some(mut op) = self.undo_ops.pop() else {
            return Ok(());
        };
        let columns = match &op {
            Op::Doc { columns } => columns.clone(),
            Op::Move(record) => vec![record.from, record.to],
        };
        match &mut op {
            Op::Doc { columns } => {
                for column in columns.iter().rev() {
                    self.docs[column.index()].undo();
                    self.dirty[column.index()] = true;
                }
            }
            Op::Move(record) => self.undo_move(record)?,
        }
        self.version += 1;
        self.events.push(BoardEvent {
            columns,
            version: self.version,
            origin: Some(command_id),
        });
        self.redo_ops.push(op);
        Ok(())
    }

    fn redo(&mut self, command_id: u64) -> Result<(), CoreError> {
        let Some(mut op) = self.redo_ops.pop() else {
            return Ok(());
        };
        let columns = match &op {
            Op::Doc { columns } => columns.clone(),
            Op::Move(record) => vec![record.from, record.to],
        };
        match &mut op {
            Op::Doc { columns } => {
                for column in columns.iter() {
                    self.docs[column.index()].redo();
                    self.dirty[column.index()] = true;
                }
            }
            Op::Move(record) => self.redo_move(record)?,
        }
        self.version += 1;
        self.events.push(BoardEvent {
            columns,
            version: self.version,
            origin: Some(command_id),
        });
        self.undo_ops.push(op);
        Ok(())
    }

    /// Reorder inside one column through the document's own `move_sections`,
    /// so the crate's undo manager handles it.
    fn move_within(
        &mut self,
        column: ColumnId,
        ids: &[String],
        after: Option<&str>,
    ) -> Result<(), CoreError> {
        let doc = &mut self.docs[column.index()];
        doc.stop_capturing();
        let list = ensure_root_list(doc)?;
        let before = after
            .map(|id| next_sibling(doc, id))
            .transpose()?
            .flatten();
        check_sibling(doc, &list, before.as_deref())?;
        doc.move_sections(ids, Some(&list), before.as_deref())
            .map_err(invalid)?;
        Ok(())
    }

    /// Move tasks between two column documents as one manual undo record.
    fn move_across(
        &mut self,
        from: ColumnId,
        to: ColumnId,
        ids: &[String],
        after: Option<&str>,
    ) -> Result<Vec<ColumnId>, CoreError> {
        // Read phase: specs and restore anchors, before anything is removed.
        let (items, anchor_dst) = {
            let src = &self.docs[from.index()];
            let mut items = Vec::with_capacity(ids.len());
            for id in ids {
                let section = find_section(src, id).ok_or(CoreError::NotFound)?;
                let spec = spec_of(src, &section)?;
                items.push(MoveItem {
                    id: id.clone(),
                    insert: spec.clone(),
                    restore: spec,
                    anchor_src: next_sibling(src, id)?,
                });
            }
            let dst = &self.docs[to.index()];
            let anchor_dst = match after {
                Some(id) => {
                    let list = root_list_id(dst).ok_or(CoreError::InvalidMove)?;
                    check_sibling(dst, &list, Some(id))?;
                    next_sibling(dst, id)?
                }
                None => None,
            };
            (items, anchor_dst)
        };
        self.commit_move(from, to, items, anchor_dst)?;
        Ok(vec![from, to])
    }

    /// `Toggle` on a top-level task outside Done with `auto_move_done`:
    /// check the box and move the subtree to the top of Done in one step.
    /// The checked flag is baked into the inserted spec; undo restores the
    /// original (unchecked) spec, so one `⌘Z` reverts both.
    fn toggle_move_to_done(&mut self, from: ColumnId, id: &str) -> Result<(), CoreError> {
        let to = ColumnId::Done;
        let (item, anchor_dst) = {
            let src = &self.docs[from.index()];
            let section = find_section(src, id).ok_or(CoreError::NotFound)?;
            let restore = spec_of(src, &section)?;
            let mut insert = restore.clone();
            insert.kind = SectionKind::ListItem {
                checked: Some(true),
            };
            let dst = &self.docs[to.index()];
            // Insert before the first existing task = top of the column.
            let anchor_dst = root_list_id(dst)
                .and_then(|list| dst.children(Some(&list)).first().map(|c| c.id.clone()));
            (
                MoveItem {
                    id: id.to_owned(),
                    insert,
                    restore,
                    anchor_src: next_sibling(src, id)?,
                },
                anchor_dst,
            )
        };
        self.commit_move(from, to, vec![item], anchor_dst)
    }

    /// Shared tail of `move_across`/`toggle_move_to_done`: remove from the
    /// source, insert into the target, record one manual undo op.
    fn commit_move(
        &mut self,
        from: ColumnId,
        to: ColumnId,
        items: Vec<MoveItem>,
        anchor_dst: Option<String>,
    ) -> Result<(), CoreError> {
        let (src, dst) = two_docs(&mut self.docs, from, to);
        src.begin_history_group();
        for item in &items {
            src.remove_section(&item.id).map_err(invalid)?;
        }
        src.end_history_group();
        src.stop_capturing();

        let list_to = ensure_root_list(dst)?;
        let mut live_ids = Vec::with_capacity(items.len());
        dst.begin_history_group();
        for item in &items {
            let id = dst
                .insert_block(Some(&list_to), anchor_dst.as_deref(), &item.insert)
                .map_err(invalid)?;
            live_ids.push(id);
        }
        dst.end_history_group();
        dst.stop_capturing();

        let record = MoveRecord {
            from,
            to,
            specs: items.iter().map(|item| item.restore.clone()).collect(),
            redo_specs: items.iter().map(|item| item.insert.clone()).collect(),
            anchors_src: items.iter().map(|item| item.anchor_src.clone()).collect(),
            anchor_dst,
            live_ids,
            restored_ids: None,
            in_target: true,
        };
        self.pending_op = Some(Op::Move(record));
        Ok(())
    }

    fn undo_move(&mut self, record: &mut MoveRecord) -> Result<(), CoreError> {
        debug_assert!(record.in_target);
        // Remove the copies from the target, restore the specs in the source.
        {
            let dst = &mut self.docs[record.to.index()];
            dst.begin_history_group();
            for id in &record.live_ids {
                dst.remove_section(id).map_err(invalid)?;
            }
            dst.end_history_group();
            dst.stop_capturing();
        }
        let src = &mut self.docs[record.from.index()];
        src.begin_history_group();
        let mut restored = Vec::with_capacity(record.specs.len());
        let list = ensure_root_list(src)?;
        for (spec, anchor) in record
            .specs
            .iter()
            .zip(record.anchors_src.iter())
        {
            let id = insert_tolerant(src, &list, anchor.as_deref(), spec)?;
            restored.push(id);
        }
        src.end_history_group();
        src.stop_capturing();
        record.restored_ids = Some(restored);
        record.in_target = false;
        for column in [record.from, record.to] {
            self.dirty[column.index()] = true;
        }
        Ok(())
    }

    fn redo_move(&mut self, record: &mut MoveRecord) -> Result<(), CoreError> {
        debug_assert!(!record.in_target);
        let ids = record.restored_ids.take().ok_or(CoreError::InvalidMove)?;
        {
            let src = &mut self.docs[record.from.index()];
            src.begin_history_group();
            for id in &ids {
                src.remove_section(id).map_err(invalid)?;
            }
            src.end_history_group();
            src.stop_capturing();
        }
        let dst = &mut self.docs[record.to.index()];
        dst.begin_history_group();
        let list = ensure_root_list(dst)?;
        let mut live = Vec::with_capacity(record.redo_specs.len());
        for spec in &record.redo_specs {
            live.push(insert_tolerant(dst, &list, record.anchor_dst.as_deref(), spec)?);
        }
        dst.end_history_group();
        dst.stop_capturing();
        record.live_ids = live;
        record.in_target = true;
        for column in [record.from, record.to] {
            self.dirty[column.index()] = true;
        }
        Ok(())
    }
}

fn storage(error: io::Error) -> CoreError {
    CoreError::Storage(error.to_string())
}

fn invalid(_error: anyhow::Error) -> CoreError {
    CoreError::InvalidMove
}

fn two_docs(
    docs: &mut [Document; 4],
    a: ColumnId,
    b: ColumnId,
) -> (&mut Document, &mut Document) {
    let (ai, bi) = (a.index(), b.index());
    assert_ne!(ai, bi);
    let (lo, hi) = if ai < bi { (ai, bi) } else { (bi, ai) };
    let (left, right) = docs.split_at_mut(hi);
    let (first, second) = (&mut left[lo], &mut right[0]);
    if ai < bi {
        (first, second)
    } else {
        (second, first)
    }
}

fn find_section(document: &Document, id: &str) -> Option<Section> {
    document.sections().into_iter().find(|s| s.id == id)
}

/// True when any ancestor of `section` is a task (`ListItem`), i.e. the
/// section is a subtask rather than a top-level task of its column.
fn has_task_ancestor(document: &Document, section: &Section) -> bool {
    let sections = document.sections();
    let by_id: HashMap<&str, &Section> = sections
        .iter()
        .map(|s| (s.id.as_str(), s))
        .collect();
    let mut ancestor = section.parent.as_deref();
    while let Some(id) = ancestor {
        let Some(owner) = by_id.get(id) else {
            return false;
        };
        if owner.kind.is_list_item() {
            return true;
        }
        ancestor = owner.parent.as_deref();
    }
    false
}

/// Read `settings.json`; missing or malformed fields fall back to defaults.
fn load_settings(path: &Path) -> Settings {
    let Ok(bytes) = fs::read(path) else {
        return Settings::default();
    };
    let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
        return Settings::default();
    };
    Settings {
        auto_move_done: value
            .get("auto_move_done")
            .and_then(Value::as_bool)
            .unwrap_or(true),
    }
}

/// The existing root `List` container id, without creating one.
fn root_list_id(document: &Document) -> Option<String> {
    document
        .children(None)
        .into_iter()
        .find(|section| matches!(section.kind, SectionKind::List { .. }))
        .map(|section| section.id)
}

/// The root `List` container of a column, created on demand. All tasks of a
/// column are `ListItem` children of this one list.
fn ensure_root_list(document: &mut Document) -> Result<String, CoreError> {
    if let Some(id) = root_list_id(document) {
        return Ok(id);
    }
    document
        .insert_block(
            None,
            None,
            &BlockSpec {
                kind: SectionKind::List {
                    ordered: false,
                    start: 1,
                },
                content: RichDocument::default(),
                children: vec![],
            },
        )
        .map_err(invalid)
}

/// `after`/`before` anchors must be direct children of `list`, otherwise the
/// document's own placement validation would reject the insert later.
fn check_sibling(
    document: &Document,
    list: &str,
    anchor: Option<&str>,
) -> Result<(), CoreError> {
    let Some(anchor) = anchor else {
        return Ok(());
    };
    let section = find_section(document, anchor).ok_or(CoreError::NotFound)?;
    if section.parent.as_deref() != Some(list) {
        return Err(CoreError::InvalidMove);
    }
    Ok(())
}

/// The next sibling section id of `id` inside its parent, if any.
fn next_sibling(document: &Document, id: &str) -> Result<Option<String>, CoreError> {
    let sections = document.sections();
    let index = sections
        .iter()
        .position(|section| section.id == id)
        .ok_or(CoreError::NotFound)?;
    let parent = sections[index].parent.clone();
    Ok(sections[index + 1..]
        .iter()
        .find(|section| section.parent == parent)
        .map(|section| section.id.clone()))
}

/// Insert a spec before `anchor`, falling back to `fallback`, then to append.
/// Anchors captured before a batch removal can go stale when their section
/// was itself moved; the task list tolerates appending in that case.
fn insert_tolerant(
    document: &mut Document,
    list: &str,
    anchor: Option<&str>,
    spec: &BlockSpec,
) -> Result<String, CoreError> {
    if let Some(anchor) = anchor
        && let Ok(id) = document.insert_block(Some(list), Some(anchor), spec)
    {
        return Ok(id);
    }
    document
        .insert_block(Some(list), None, spec)
        .map_err(invalid)
}

/// Rebuild the `BlockSpec` subtree of a section: kind, content and children.
fn spec_of(document: &Document, section: &Section) -> Result<BlockSpec, CoreError> {
    let mut children = Vec::new();
    for child in document.children(Some(&section.id)) {
        let child_section = find_section(document, &child.id).ok_or(CoreError::NotFound)?;
        children.push(spec_of(document, &child_section)?);
    }
    Ok(BlockSpec {
        kind: section.kind.clone(),
        content: section.content.clone(),
        children,
    })
}

fn task_spec(title: &str) -> BlockSpec {
    let mut node = RichNode::paragraph(title);
    node.attrs
        .insert(TASK_ID_ATTR.to_owned(), Value::String(new_ulid()));
    BlockSpec {
        kind: SectionKind::ListItem {
            checked: Some(false),
        },
        content: RichDocument {
            version: RICH_DOCUMENT_VERSION,
            blocks: vec![node],
        },
        children: vec![],
    }
}

/// First `task_id` attr found in the content tree.
fn task_id_of(content: &RichDocument) -> Option<String> {
    fn walk(nodes: &[RichNode]) -> Option<String> {
        for node in nodes {
            if let Some(id) = node
                .attrs
                .get(TASK_ID_ATTR)
                .and_then(Value::as_str)
                .map(str::to_owned)
            {
                return Some(id);
            }
            if let Some(id) = walk(&node.children) {
                return Some(id);
            }
        }
        None
    }
    walk(&content.blocks)
}

/// Give every task section a `TaskId` if it lacks one. Runs after each
/// mutation; `set_content` preserves node ids and attrs.
fn ensure_task_ids(document: &mut Document) {
    let missing: Vec<String> = document
        .sections()
        .into_iter()
        .filter(|section| section.kind.is_list_item())
        .filter(|section| task_id_of(&section.content).is_none())
        .map(|section| section.id)
        .collect();
    for id in missing {
        let Some(mut section) = find_section(document, &id) else {
            continue;
        };
        if section.content.blocks.is_empty() {
            section.content.blocks.push(RichNode::paragraph(""));
        }
        if let Some(node) = section.content.blocks.first_mut() {
            node.attrs
                .insert(TASK_ID_ATTR.to_owned(), Value::String(new_ulid()));
        }
        let _ = document.set_content(&id, &section.content);
    }
}

/// Replace a task's text with `title`, keeping node ids, attrs (`TaskId`)
/// and the section kind untouched.
fn rename(document: &mut Document, id: &str, title: &str) -> Result<(), CoreError> {
    let section = find_section(document, id).ok_or(CoreError::NotFound)?;
    let mut content = section.content.clone();
    if content.blocks.is_empty() {
        content.blocks.push(RichNode::paragraph(""));
    }
    let node = content.blocks.first_mut().unwrap();
    node.runs = if title.is_empty() {
        Vec::new()
    } else {
        vec![RichRun {
            text: title.to_owned(),
            ..RichRun::default()
        }]
    };
    document.set_content(id, &content).map_err(invalid)
}

/// Flatten a document into task rows with task-ancestor depth and parent.
fn task_rows(document: &Document) -> Vec<TaskRow> {
    let sections = document.sections();
    let by_id: HashMap<&str, &Section> = sections
        .iter()
        .map(|section| (section.id.as_str(), section))
        .collect();
    let mut rows = Vec::new();
    for section in &sections {
        if !section.kind.is_list_item() {
            continue;
        }
        let done = match section.kind {
            SectionKind::ListItem { checked } => checked.unwrap_or(false),
            _ => false,
        };
        // Walk ancestors; List containers are skipped, the first ListItem
        // ancestor is the parent task.
        let mut parent = None;
        let mut depth = 0u32;
        let mut ancestor = section.parent.as_deref();
        while let Some(id) = ancestor {
            let Some(owner) = by_id.get(id) else {
                break;
            };
            if owner.kind.is_list_item() {
                if parent.is_none() {
                    parent = Some(owner.id.clone());
                }
                depth += 1;
            }
            ancestor = owner.parent.as_deref();
        }
        rows.push(TaskRow {
            id: section.id.clone(),
            task_id: task_id_of(&section.content).unwrap_or_default(),
            title: section.content.plain_text(),
            done,
            depth,
            parent,
        });
    }
    rows
}

/// Crockford base32 ULID: 48-bit ms timestamp + 80-bit random, 26 chars.
/// `uuid` is already in the dependency tree via the block editor; it only
/// supplies the random tail.
pub fn new_ulid() -> String {
    const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
        & 0xFFFF_FFFF_FFFF;
    let random = uuid::Uuid::new_v4();
    let bytes = random.as_bytes();

    let mut value: u128 = (millis as u128) << 80;
    let mut random: u128 = 0;
    for &byte in bytes.iter().take(10) {
        random = (random << 8) | byte as u128;
    }
    value |= random;

    // 26 chars x 5 bits = 130 bits; the value is 128 bits, so the first
    // character's top two bits are always zero, as in real ULIDs.
    let mut out = String::with_capacity(26);
    for i in (0..26).rev() {
        out.push(ALPHABET[((value >> (i * 5)) & 0x1F) as usize] as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_board() -> (Board, PathBuf) {
        let dir = std::env::temp_dir().join(format!("yatt-core-{}", uuid::Uuid::new_v4()));
        (Board::open(&dir).unwrap(), dir)
    }

    #[test]
    fn create_snapshot_toggle_delete() {
        let (mut board, _dir) = temp_board();
        board
            .dispatch(Command::SetAutoMoveDone { enabled: false })
            .unwrap();
        board
            .dispatch(Command::Create {
                column: ColumnId::Backlog,
                after: None,
                title: "first".into(),
            })
            .unwrap();
        board
            .dispatch(Command::Create {
                column: ColumnId::Backlog,
                after: None,
                title: "second".into(),
            })
            .unwrap();
        let rows = board.snapshot(ColumnId::Backlog);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].title, "first");
        assert_eq!(rows[1].title, "second");
        assert!(!rows[0].task_id.is_empty());
        assert_ne!(rows[0].task_id, rows[1].task_id);

        board
            .dispatch(Command::Toggle { id: rows[0].id.clone() })
            .unwrap();
        assert!(board.snapshot(ColumnId::Backlog)[0].done);

        let task_id = rows[1].task_id.clone();
        board
            .dispatch(Command::Rename {
                id: rows[1].id.clone(),
                title: "renamed".into(),
            })
            .unwrap();
        let rows = board.snapshot(ColumnId::Backlog);
        assert_eq!(rows[1].title, "renamed");
        assert_eq!(rows[1].task_id, task_id);

        board
            .dispatch(Command::Delete {
                ids: vec![rows[0].id.clone()],
            })
            .unwrap();
        let rows = board.snapshot(ColumnId::Backlog);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title, "renamed");
    }

    #[test]
    fn indent_outdent_nesting() {
        let (mut board, _dir) = temp_board();
        for title in ["a", "b"] {
            board
                .dispatch(Command::Create {
                    column: ColumnId::Backlog,
                    after: None,
                    title: title.into(),
                })
                .unwrap();
        }
        let rows = board.snapshot(ColumnId::Backlog);
        board
            .dispatch(Command::Indent { id: rows[1].id.clone() })
            .unwrap();
        let rows = board.snapshot(ColumnId::Backlog);
        assert_eq!(rows[1].depth, 1);
        assert_eq!(rows[1].parent.as_deref(), Some(rows[0].id.as_str()));
        assert_eq!(board.children(&rows[0].id).len(), 1);

        board
            .dispatch(Command::Outdent { id: rows[1].id.clone() })
            .unwrap();
        let rows = board.snapshot(ColumnId::Backlog);
        assert_eq!(rows[1].depth, 0);
        assert_eq!(rows[1].parent, None);
    }

    #[test]
    fn undo_redo_per_command() {
        let (mut board, _dir) = temp_board();
        board
            .dispatch(Command::Create {
                column: ColumnId::Backlog,
                after: None,
                title: "x".into(),
            })
            .unwrap();
        board.dispatch(Command::Undo).unwrap();
        assert!(board.snapshot(ColumnId::Backlog).is_empty());
        board.dispatch(Command::Redo).unwrap();
        assert_eq!(board.snapshot(ColumnId::Backlog).len(), 1);
    }

    #[test]
    fn move_across_columns_preserves_task_id_and_undo() {
        let (mut board, _dir) = temp_board();
        board
            .dispatch(Command::Create {
                column: ColumnId::Backlog,
                after: None,
                title: "move me".into(),
            })
            .unwrap();
        board
            .dispatch(Command::Create {
                column: ColumnId::Backlog,
                after: None,
                title: "stay".into(),
            })
            .unwrap();
        let rows = board.snapshot(ColumnId::Backlog);
        let task_id = rows[0].task_id.clone();
        let id = rows[0].id.clone();

        board
            .dispatch(Command::Move {
                ids: vec![id.clone()],
                to: ColumnId::Review,
                after: None,
            })
            .unwrap();
        assert!(board.snapshot(ColumnId::Backlog).iter().all(|r| r.id != id));
        let moved = board.snapshot(ColumnId::Review);
        assert_eq!(moved.len(), 1);
        assert_eq!(moved[0].task_id, task_id);
        assert_eq!(moved[0].title, "move me");

        // One undo returns the task to Backlog.
        board.dispatch(Command::Undo).unwrap();
        let back = board.snapshot(ColumnId::Backlog);
        assert_eq!(back.len(), 2);
        assert!(board.snapshot(ColumnId::Review).is_empty());
        assert_eq!(back[0].task_id, task_id);

        // And redo moves it forward again.
        board.dispatch(Command::Redo).unwrap();
        assert_eq!(board.snapshot(ColumnId::Review).len(), 1);
        assert_eq!(board.snapshot(ColumnId::Review)[0].task_id, task_id);
    }

    #[test]
    fn persistence_roundtrip() {
        let dir = std::env::temp_dir().join(format!("yatt-core-{}", uuid::Uuid::new_v4()));
        let task_id;
        {
            let mut board = Board::open(&dir).unwrap();
            board
                .dispatch(Command::SetAutoMoveDone { enabled: false })
                .unwrap();
            board
                .dispatch(Command::Create {
                    column: ColumnId::InProgress,
                    after: None,
                    title: "persisted".into(),
                })
                .unwrap();
            board
                .dispatch(Command::Toggle {
                    id: board.snapshot(ColumnId::InProgress)[0].id.clone(),
                })
                .unwrap();
            board.flush().unwrap();
            task_id = board.snapshot(ColumnId::InProgress)[0].task_id.clone();
        }
        let board = Board::open(&dir).unwrap();
        let rows = board.snapshot(ColumnId::InProgress);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title, "persisted");
        assert!(rows[0].done);
        assert_eq!(rows[0].task_id, task_id);
        let _ = fs::remove_dir_all(&dir);
    }

    fn create(board: &mut Board, column: ColumnId, title: &str) {
        board
            .dispatch(Command::Create {
                column,
                after: None,
                title: title.into(),
            })
            .unwrap();
    }

    #[test]
    fn auto_move_done_toggle_moves_top_level_to_done_top() {
        let (mut board, _dir) = temp_board();
        assert!(board.settings().auto_move_done);
        create(&mut board, ColumnId::Backlog, "a");
        create(&mut board, ColumnId::Backlog, "b");
        let rows = board.snapshot(ColumnId::Backlog);
        let a = rows[0].id.clone();
        let task_id = rows[0].task_id.clone();

        board.dispatch(Command::Toggle { id: a }).unwrap();

        // Task left Backlog, landed checked at the top of Done, TaskId kept.
        let backlog = board.snapshot(ColumnId::Backlog);
        assert_eq!(backlog.len(), 1);
        assert_eq!(backlog[0].title, "b");
        let done = board.snapshot(ColumnId::Done);
        assert_eq!(done.len(), 1);
        assert_eq!(done[0].title, "a");
        assert!(done[0].done);
        assert_eq!(done[0].task_id, task_id);
        assert_ne!(done[0].id, rows[0].id, "section is recreated");

        // Second task also goes to the top, ahead of the first.
        let b = backlog[0].id.clone();
        board.dispatch(Command::Toggle { id: b }).unwrap();
        let done = board.snapshot(ColumnId::Done);
        assert_eq!(done.len(), 2);
        assert_eq!(done[0].title, "b");
        assert_eq!(done[1].title, "a");

        // One undo restores "b" unchecked in Backlog; Done keeps "a".
        board.dispatch(Command::Undo).unwrap();
        let backlog = board.snapshot(ColumnId::Backlog);
        assert_eq!(backlog.len(), 1);
        assert_eq!(backlog[0].title, "b");
        assert!(!backlog[0].done);
        assert_eq!(board.snapshot(ColumnId::Done).len(), 1);

        // Redo checks and moves it again.
        board.dispatch(Command::Redo).unwrap();
        let done = board.snapshot(ColumnId::Done);
        assert_eq!(done.len(), 2);
        assert!(done.iter().all(|r| r.done));
        assert!(board.snapshot(ColumnId::Backlog).is_empty());
    }

    #[test]
    fn auto_move_done_subtask_only_checks() {
        let (mut board, _dir) = temp_board();
        create(&mut board, ColumnId::Backlog, "parent");
        create(&mut board, ColumnId::Backlog, "child");
        let rows = board.snapshot(ColumnId::Backlog);
        board
            .dispatch(Command::Indent {
                id: rows[1].id.clone(),
            })
            .unwrap();
        let rows = board.snapshot(ColumnId::Backlog);
        assert_eq!(rows[1].depth, 1);

        board
            .dispatch(Command::Toggle {
                id: rows[1].id.clone(),
            })
            .unwrap();

        assert!(board.snapshot(ColumnId::Done).is_empty());
        let rows = board.snapshot(ColumnId::Backlog);
        assert_eq!(rows.len(), 2);
        assert!(rows[1].done);
        assert!(!rows[0].done);
    }

    #[test]
    fn auto_move_done_uncheck_in_done_stays() {
        let (mut board, _dir) = temp_board();
        create(&mut board, ColumnId::Backlog, "a");
        let id = board.snapshot(ColumnId::Backlog)[0].id.clone();
        board.dispatch(Command::Toggle { id }).unwrap();
        let done_id = board.snapshot(ColumnId::Done)[0].id.clone();

        board
            .dispatch(Command::Toggle { id: done_id })
            .unwrap();

        let done = board.snapshot(ColumnId::Done);
        assert_eq!(done.len(), 1);
        assert!(!done[0].done);
    }

    #[test]
    fn manual_move_to_done_keeps_flag() {
        let (mut board, _dir) = temp_board();
        create(&mut board, ColumnId::Backlog, "a");
        let id = board.snapshot(ColumnId::Backlog)[0].id.clone();

        board
            .dispatch(Command::Move {
                ids: vec![id],
                to: ColumnId::Done,
                after: None,
            })
            .unwrap();

        let done = board.snapshot(ColumnId::Done);
        assert_eq!(done.len(), 1);
        assert!(!done[0].done);
    }

    #[test]
    fn auto_move_done_disabled_only_checks() {
        let (mut board, dir) = temp_board();
        board
            .dispatch(Command::SetAutoMoveDone { enabled: false })
            .unwrap();
        assert!(!board.settings().auto_move_done);
        create(&mut board, ColumnId::Backlog, "a");
        let id = board.snapshot(ColumnId::Backlog)[0].id.clone();

        board.dispatch(Command::Toggle { id }).unwrap();

        assert!(board.snapshot(ColumnId::Done).is_empty());
        let rows = board.snapshot(ColumnId::Backlog);
        assert!(rows[0].done);

        // The setting survives a reopen.
        board.flush().unwrap();
        drop(board);
        let board = Board::open(&dir).unwrap();
        assert!(!board.settings().auto_move_done);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ulid_format() {
        let id = new_ulid();
        assert_eq!(id.len(), 26);
        assert!(id
            .chars()
            .all(|c| "0123456789ABCDEFGHJKMNPQRSTVWXYZ".contains(c)));
    }
}
