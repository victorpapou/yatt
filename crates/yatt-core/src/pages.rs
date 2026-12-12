//! Task pages: one document per task under `tasks/<TaskId>.ydoc`, holding the
//! task's content (pictures today, more block kinds later). The column
//! documents keep only the board structure. See
//! `docs/plan-inspector-editor.md`, 3.1–3.2.
//!
//! Every existing page is loaded at open (they are small); a page file appears
//! with its first block and goes away when the page is empty again. A deleted
//! task's page moves to `tasks/.trash/`; the document stays in memory so undo
//! keeps its history.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use gpui_kit_block_editor::Document;

pub(crate) struct PageStore {
    dir: PathBuf,
    pages: HashMap<String, Document>,
    dirty: HashSet<String>,
    trashed: HashSet<String>,
}

impl PageStore {
    pub(crate) fn open(data_dir: &Path) -> io::Result<Self> {
        let dir = data_dir.join("tasks");
        let mut pages = HashMap::new();
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => Some(entries),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        for entry in entries.into_iter().flatten() {
            let path = entry?.path();
            if path.extension().and_then(|e| e.to_str()) != Some("ydoc") {
                continue;
            }
            let Some(task_id) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let mut document = Document::new();
            document
                .apply_update(&fs::read(&path)?)
                .map_err(|error| io::Error::other(error.to_string()))?;
            pages.insert(task_id.to_owned(), document);
        }
        Ok(Self { dir, pages, dirty: HashSet::new(), trashed: HashSet::new() })
    }

    /// The page of a live task, if it has one.
    pub(crate) fn get(&self, task_id: &str) -> Option<&Document> {
        if self.trashed.contains(task_id) {
            return None;
        }
        self.pages.get(task_id)
    }

    /// The page of a task, created empty when it has none; marked dirty.
    pub(crate) fn edit(&mut self, task_id: &str) -> &mut Document {
        self.dirty.insert(task_id.to_owned());
        self.pages.entry(task_id.to_owned()).or_insert_with(Document::new)
    }

    /// Move a deleted task's page to the trash. False when it has no page.
    pub(crate) fn trash(&mut self, task_id: &str) -> bool {
        if !self.pages.contains_key(task_id) {
            return false;
        }
        self.dirty.insert(task_id.to_owned());
        self.trashed.insert(task_id.to_owned())
    }

    /// Bring a trashed page back (undo of the delete).
    pub(crate) fn restore(&mut self, task_id: &str) {
        if self.trashed.remove(task_id) {
            self.dirty.insert(task_id.to_owned());
        }
    }

    pub(crate) fn is_dirty(&self) -> bool {
        !self.dirty.is_empty()
    }

    /// Write the changed pages (temp + rename); empty pages lose their file.
    pub(crate) fn flush(&mut self) -> io::Result<()> {
        for task_id in self.dirty.iter() {
            let Some(document) = self.pages.get(task_id) else {
                continue;
            };
            let live = self.dir.join(format!("{task_id}.ydoc"));
            let trash = self.dir.join(".trash").join(format!("{task_id}.ydoc"));
            let trashed = self.trashed.contains(task_id);
            let (path, stale) = if trashed { (&trash, &live) } else { (&live, &trash) };
            if document.sections().is_empty() {
                remove_if_present(path)?;
            } else {
                fs::create_dir_all(path.parent().unwrap_or(&self.dir))?;
                let tmp = path.with_extension("ydoc.tmp");
                fs::write(&tmp, document.encode_state())?;
                fs::rename(&tmp, path)?;
            }
            remove_if_present(stale)?;
        }
        self.dirty.clear();
        Ok(())
    }
}

fn remove_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit_block_editor::{BlockSpec, RichDocument, SectionKind};

    #[test]
    fn page_persists_goes_to_trash_and_comes_back() {
        let dir = std::env::temp_dir().join(format!("yatt-pages-{}", uuid::Uuid::new_v4()));
        let mut store = PageStore::open(&dir).unwrap();
        let spec = BlockSpec {
            kind: SectionKind::Text,
            content: RichDocument::paragraph("x"),
            children: vec![],
        };
        store.edit("t1").insert_block(None, None, &spec).unwrap();
        store.flush().unwrap();
        let live = dir.join("tasks/t1.ydoc");
        assert!(live.is_file());
        assert_eq!(PageStore::open(&dir).unwrap().get("t1").unwrap().sections().len(), 1);

        assert!(store.trash("t1"));
        store.flush().unwrap();
        assert!(!live.exists() && dir.join("tasks/.trash/t1.ydoc").is_file());
        assert!(store.get("t1").is_none());

        store.restore("t1");
        store.flush().unwrap();
        assert!(live.is_file() && !dir.join("tasks/.trash/t1.ydoc").exists());
        assert!(!store.trash("none"));
        fs::remove_dir_all(dir).unwrap();
    }
}
