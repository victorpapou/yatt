//! Every task's note as its own Markdown file: `<notes dir>/<title>.md`, with
//! the task's id in a front matter block so a rename never loses the link.
//!
//! The file wins over the database: a note edited in another app is read back
//! when the store opens. The database keeps a copy of the text all the same.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};

use uuid::Uuid;
use yatt_core::{Task, TaskId};

/// Where deleted tasks' files go (never removed until the task is purged).
const TRASH: &str = ".deleted";

#[derive(Debug, Clone)]
struct Known {
    path: PathBuf,
    body: String,
    /// Title and column last written to the file's header.
    head: Option<String>,
}

pub struct NoteFiles {
    dir: PathBuf,
    known: RefCell<HashMap<TaskId, Known>>,
}

impl NoteFiles {
    /// Reads every `.md` file in `dir` that carries a task id.
    pub fn open(dir: &Path) -> io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        let mut known = HashMap::new();
        for entry in std::fs::read_dir(dir)? {
            let path = entry?.path();
            if path.extension().and_then(|e| e.to_str()) != Some("md") {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            if let Some((id, body)) = parse(&text) {
                known.insert(id, Known { path, body, head: None });
            }
        }
        Ok(Self { dir: dir.to_path_buf(), known: RefCell::new(known) })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The note as the file has it, if the task has a file.
    pub fn body(&self, id: TaskId) -> Option<String> {
        self.known.borrow().get(&id).map(|k| k.body.clone())
    }

    /// Brings the task's file in line with the task: written when the text
    /// changed, renamed when the title did, set aside when the task is deleted.
    pub fn sync(&self, t: &Task) -> io::Result<()> {
        if t.deleted_at.is_some() {
            return self.set_aside(t.id);
        }
        let wanted = file_stem(&t.title);
        let current = self.known.borrow().get(&t.id).cloned();
        let path = match &current {
            Some(k) if stem_matches(&k.path, &wanted) && k.path.parent() == Some(self.dir.as_path()) => k.path.clone(),
            Some(k) => {
                let to = self.free_path(&wanted, t.id);
                if k.path.exists() {
                    std::fs::rename(&k.path, &to)?;
                }
                self.known.borrow_mut().insert(t.id, Known { path: to.clone(), body: k.body.clone(), head: k.head.clone() });
                to
            }
            None => self.free_path(&wanted, t.id),
        };
        let head = head_key(t);
        let same = current.as_ref().is_some_and(|k| k.body == t.notes && k.head.as_deref() == Some(head.as_str())) && path.exists();
        if !same {
            write_atomic(&path, &render(t, &t.notes))?;
            self.known.borrow_mut().insert(t.id, Known { path, body: t.notes.clone(), head: Some(head) });
        }
        Ok(())
    }

    /// A purged task's file goes for good.
    pub fn purge(&self, id: TaskId) -> io::Result<()> {
        if let Some(k) = self.known.borrow_mut().remove(&id) {
            match std::fs::remove_file(&k.path) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
        }
        Ok(())
    }

    fn set_aside(&self, id: TaskId) -> io::Result<()> {
        let Some(k) = self.known.borrow().get(&id).cloned() else { return Ok(()) };
        let trash = self.dir.join(TRASH);
        if k.path.parent() == Some(trash.as_path()) {
            return Ok(());
        }
        std::fs::create_dir_all(&trash)?;
        let name = k.path.file_name().map(PathBuf::from).unwrap_or_else(|| format!("{}.md", id.0).into());
        let mut to = trash.join(&name);
        if to.exists() {
            to = trash.join(format!("{} {}.md", file_stem_of(&name), &id.0.to_string()[..8]));
        }
        if k.path.exists() {
            std::fs::rename(&k.path, &to)?;
        }
        self.known.borrow_mut().insert(id, Known { path: to, body: k.body, head: k.head });
        Ok(())
    }

    /// `<stem>.md`, or `<stem> 2.md` and on when another task has the name.
    fn free_path(&self, stem: &str, id: TaskId) -> PathBuf {
        let known = self.known.borrow();
        let taken = |p: &Path| known.iter().any(|(other, k)| *other != id && k.path == p) || (p.exists() && !known.get(&id).is_some_and(|k| k.path == p));
        let mut n = 1;
        loop {
            let name = if n == 1 { format!("{stem}.md") } else { format!("{stem} {n}.md") };
            let p = self.dir.join(name);
            if !taken(&p) {
                return p;
            }
            n += 1;
        }
    }
}

fn file_stem_of(name: &Path) -> String {
    name.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// True when `path` is `<stem>.md` or `<stem> <n>.md`.
fn stem_matches(path: &Path, stem: &str) -> bool {
    let have = file_stem_of(path);
    have == stem
        || have
            .strip_prefix(stem)
            .and_then(|rest| rest.strip_prefix(' '))
            .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

/// A title made safe for a file name: no slashes or colons, no leading dot,
/// at most 120 characters, never empty.
pub fn file_stem(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|c| match c {
            '/' | ':' | '\\' | '\n' | '\r' | '\t' | '\0' => ' ',
            c => c,
        })
        .collect();
    let mut s = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    while s.starts_with('.') {
        s.remove(0);
    }
    let s: String = s.chars().take(120).collect();
    let s = s.trim().to_string();
    if s.is_empty() { "Без названия".into() } else { s }
}

fn head_key(t: &Task) -> String {
    format!("{}\u{0}{}", t.title, t.status.as_str())
}

/// A YAML double-quoted string.
fn yaml_quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' | '\r' => out.push(' '),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// `id` links the file to its task; `title` and `status` (the board column)
/// are written for readers and agents. Only the body is read back.
fn render(t: &Task, body: &str) -> String {
    let mut out = format!("---\nid: {}\ntitle: {}\nstatus: {}\n---\n", t.id.0, yaml_quote(&t.title), t.status.as_str());
    if !body.is_empty() {
        out.push('\n');
        out.push_str(body);
        if !body.ends_with('\n') {
            out.push('\n');
        }
    }
    out
}

/// The id and body of a note file; `None` without a front matter id.
fn parse(text: &str) -> Option<(TaskId, String)> {
    let rest = text.strip_prefix("---\n").or_else(|| text.strip_prefix("---\r\n"))?;
    let end = rest.find("\n---")?;
    let head = &rest[..end];
    let after = &rest[end + 4..];
    let after = after.strip_prefix("\r\n").or_else(|| after.strip_prefix('\n')).unwrap_or(after);
    let id = head.lines().find_map(|l| l.trim().strip_prefix("id:").map(|v| v.trim().trim_matches('"').to_string()))?;
    let id = TaskId(Uuid::parse_str(&id).ok()?);
    let body = after.strip_prefix("\r\n").or_else(|| after.strip_prefix('\n')).unwrap_or(after);
    let body = body.strip_suffix('\n').unwrap_or(body);
    Some((id, body.to_string()))
}

fn write_atomic(path: &Path, text: &str) -> io::Result<()> {
    let tmp = path.with_extension("md.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(title: &str, notes: &str) -> Task {
        let mut t = Task::new(TaskId(Uuid::now_v7()), title, yatt_core::Status::Backlog, "a".into(), jiff::Timestamp::now());
        t.notes = notes.into();
        t
    }

    fn tmp() -> PathBuf {
        let d = std::env::temp_dir().join(format!("yatt-notes-{}", Uuid::now_v7()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn round_trip_keeps_the_text() {
        for body in ["", "одна строка", "# заголовок\n\n- [x] пункт\n", "---\nне шапка"] {
            let id = TaskId(Uuid::now_v7());
            let (got, b) = parse(&render(&{ let mut t = task("т", body); t.id = id; t }, body)).unwrap();
            assert_eq!(got, id);
            assert_eq!(b, body.strip_suffix('\n').unwrap_or(body));
        }
    }

    #[test]
    fn a_task_gets_a_file_named_after_it_and_follows_renames() {
        let dir = tmp();
        let notes = NoteFiles::open(&dir).unwrap();
        let mut t = task("Купить: хлеб/молоко", "текст");
        notes.sync(&t).unwrap();
        let first = dir.join("Купить  хлеб молоко.md".replace("  ", " "));
        assert!(first.exists(), "{:?}", std::fs::read_dir(&dir).unwrap().collect::<Vec<_>>());
        t.title = "Другое".into();
        notes.sync(&t).unwrap();
        assert!(!first.exists());
        assert!(dir.join("Другое.md").exists());
        let again = NoteFiles::open(&dir).unwrap();
        assert_eq!(again.body(t.id).as_deref(), Some("текст"));
    }

    #[test]
    fn same_titles_get_numbered_and_deleted_ones_are_set_aside() {
        let dir = tmp();
        let notes = NoteFiles::open(&dir).unwrap();
        let a = task("Задача", "a");
        let mut b = task("Задача", "b");
        notes.sync(&a).unwrap();
        notes.sync(&b).unwrap();
        notes.sync(&b).unwrap();
        assert!(dir.join("Задача.md").exists());
        assert!(dir.join("Задача 2.md").exists());
        b.deleted_at = Some(jiff::Timestamp::now());
        notes.sync(&b).unwrap();
        assert!(!dir.join("Задача 2.md").exists());
        assert!(dir.join(TRASH).join("Задача 2.md").exists());
        notes.purge(b.id).unwrap();
        assert!(!dir.join(TRASH).join("Задача 2.md").exists());
    }

    #[test]
    fn the_header_carries_title_and_column() {
        let dir = tmp();
        let notes = NoteFiles::open(&dir).unwrap();
        let mut t = task("Заметка", "текст");
        notes.sync(&t).unwrap();
        let read = || std::fs::read_to_string(dir.join("Заметка.md")).unwrap();
        assert!(read().contains("status: backlog"));
        t.status = yatt_core::Status::InProgress;
        notes.sync(&t).unwrap();
        assert!(read().contains("status: in_progress"));
        assert!(read().contains("title: \"Заметка\""));
    }

    #[test]
    fn an_outside_edit_is_read_back() {
        let dir = tmp();
        let t = task("Заметка", "старое");
        NoteFiles::open(&dir).unwrap().sync(&t).unwrap();
        std::fs::write(dir.join("Заметка.md"), format!("---\nid: {}\n---\n\nновое\n", t.id.0)).unwrap();
        assert_eq!(NoteFiles::open(&dir).unwrap().body(t.id).as_deref(), Some("новое"));
    }
}
