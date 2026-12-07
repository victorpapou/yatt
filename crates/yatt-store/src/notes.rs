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
/// Copies of files that were edited outside while we held a newer version.
const CONFLICTS: &str = ".conflicts";
/// A note file bigger than this is left alone and never read.
const MAX_BYTES: u64 = 4 << 20;

#[derive(Debug, Clone)]
struct Known {
    path: PathBuf,
    body: String,
    /// Title and column last written to the file's header.
    head: Option<String>,
    /// The whole file as last written or read by us; a different file on
    /// disk at write time means someone else edited it.
    disk: String,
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
            let Ok(entry) = entry else { continue };
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("tmp") {
                // A write that never finished: the real file is still whole.
                let _ = std::fs::remove_file(&path);
                continue;
            }
            if path.extension().and_then(|e| e.to_str()) != Some("md") {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            if !meta.is_file() || meta.len() > MAX_BYTES {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            if let Some((id, body)) = parse(&text) {
                // Two files claiming one task (a copied file): the newer wins.
                let newer = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
                if known
                    .get(&id)
                    .is_some_and(|k: &Known| newer(&k.path) >= newer(&path))
                {
                    continue;
                }
                known.insert(
                    id,
                    Known {
                        path,
                        body,
                        head: None,
                        disk: text,
                    },
                );
            }
        }
        Ok(Self {
            dir: dir.to_path_buf(),
            known: RefCell::new(known),
        })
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
            Some(k)
                if stem_matches(&k.path, &wanted)
                    && k.path.parent() == Some(self.dir.as_path()) =>
            {
                k.path.clone()
            }
            Some(k) => {
                let to = self.free_path(&wanted, t.id);
                if k.path.exists() {
                    std::fs::rename(&k.path, &to)?;
                }
                self.known.borrow_mut().insert(
                    t.id,
                    Known {
                        path: to.clone(),
                        body: k.body.clone(),
                        head: k.head.clone(),
                        disk: k.disk.clone(),
                    },
                );
                to
            }
            None => self.free_path(&wanted, t.id),
        };
        let head = head_key(t);
        let same = current
            .as_ref()
            .is_some_and(|k| k.body == t.notes && k.head.as_deref() == Some(head.as_str()))
            && path.exists();
        if !same {
            let text = render(t, &t.notes);
            if let Some(k) = &current {
                self.keep_outside_edit(&path, &k.disk);
            }
            write_atomic(&path, &text)?;
            self.known.borrow_mut().insert(
                t.id,
                Known {
                    path,
                    body: t.notes.clone(),
                    head: Some(head),
                    disk: text,
                },
            );
        }
        Ok(())
    }

    /// If the file on disk is not what we last wrote, someone edited it while
    /// the app ran: keep a copy before it is replaced. Best effort, never fails.
    fn keep_outside_edit(&self, path: &Path, ours: &str) {
        let Ok(now) = std::fs::read_to_string(path) else {
            return;
        };
        if now == ours {
            return;
        }
        let dir = self.dir.join(CONFLICTS);
        if std::fs::create_dir_all(&dir).is_err() {
            return;
        }
        let stamp = jiff::Timestamp::now().as_second();
        let name = format!("{} {stamp}.md", file_stem_of(path));
        let _ = std::fs::write(dir.join(name), now);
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
        let Some(k) = self.known.borrow().get(&id).cloned() else {
            return Ok(());
        };
        let trash = self.dir.join(TRASH);
        if k.path.parent() == Some(trash.as_path()) {
            return Ok(());
        }
        std::fs::create_dir_all(&trash)?;
        let name = k
            .path
            .file_name()
            .map(PathBuf::from)
            .unwrap_or_else(|| format!("{}.md", id.0).into());
        let mut to = trash.join(&name);
        if to.exists() {
            to = trash.join(format!(
                "{} {}.md",
                file_stem_of(&name),
                &id.0.to_string()[..8]
            ));
        }
        if k.path.exists() {
            std::fs::rename(&k.path, &to)?;
        }
        self.known.borrow_mut().insert(
            id,
            Known {
                path: to,
                body: k.body,
                head: k.head,
                disk: k.disk,
            },
        );
        Ok(())
    }

    /// `<stem>.md`, or `<stem> 2.md` and on when another task has the name.
    fn free_path(&self, stem: &str, id: TaskId) -> PathBuf {
        let known = self.known.borrow();
        let taken = |p: &Path| {
            known.iter().any(|(other, k)| *other != id && k.path == p)
                || (p.exists() && !known.get(&id).is_some_and(|k| k.path == p))
        };
        let mut n = 1;
        loop {
            let name = if n == 1 {
                format!("{stem}.md")
            } else {
                format!("{stem} {n}.md")
            };
            let p = self.dir.join(name);
            if !taken(&p) {
                return p;
            }
            n += 1;
        }
    }
}

fn file_stem_of(name: &Path) -> String {
    name.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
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
    if s.is_empty() {
        "Без названия".into()
    } else {
        s
    }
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
    let mut out = format!(
        "---\nid: {}\ntitle: {}\nstatus: {}\n---\n",
        t.id.0,
        yaml_quote(&t.title),
        t.status.as_str()
    );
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
    let rest = text
        .strip_prefix("---\n")
        .or_else(|| text.strip_prefix("---\r\n"))?;
    let end = if rest.starts_with("---") {
        0
    } else {
        rest.match_indices("\n---")
            .find(|(i, _)| matches!(rest[i + 4..].chars().next(), None | Some('\n' | '\r')))?
            .0
            + 1
    };
    let head = &rest[..end.saturating_sub(1)];
    let after = &rest[end + 3..];
    let after = after
        .strip_prefix("\r\n")
        .or_else(|| after.strip_prefix('\n'))
        .unwrap_or(after);
    let id = head.lines().find_map(|l| {
        l.trim()
            .strip_prefix("id:")
            .map(|v| v.trim().trim_matches('"').to_string())
    })?;
    let id = TaskId(Uuid::parse_str(&id).ok()?);
    let body = after
        .strip_prefix("\r\n")
        .or_else(|| after.strip_prefix('\n'))
        .unwrap_or(after);
    let body = body.strip_suffix('\n').unwrap_or(body);
    Some((id, body.to_string()))
}

fn write_atomic(path: &Path, text: &str) -> io::Result<()> {
    use std::io::Write;
    let tmp = path.with_extension("md.tmp");
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(text.as_bytes())?;
    f.sync_all()?;
    drop(f);
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    if let Some(dir) = path.parent().and_then(|d| std::fs::File::open(d).ok()) {
        let _ = dir.sync_all();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(title: &str, notes: &str) -> Task {
        let mut t = Task::new(
            TaskId(Uuid::now_v7()),
            title,
            yatt_core::Status::Backlog,
            "a".into(),
            jiff::Timestamp::now(),
        );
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
        for body in [
            "",
            "одна строка",
            "# заголовок\n\n- [x] пункт\n",
            "---\nне шапка",
        ] {
            let id = TaskId(Uuid::now_v7());
            let (got, b) = parse(&render(
                &{
                    let mut t = task("т", body);
                    t.id = id;
                    t
                },
                body,
            ))
            .unwrap();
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
        assert!(
            first.exists(),
            "{:?}",
            std::fs::read_dir(&dir).unwrap().collect::<Vec<_>>()
        );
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
        std::fs::write(
            dir.join("Заметка.md"),
            format!("---\nid: {}\n---\n\nновое\n", t.id.0),
        )
        .unwrap();
        assert_eq!(
            NoteFiles::open(&dir).unwrap().body(t.id).as_deref(),
            Some("новое")
        );
    }

    #[test]
    fn an_edit_made_while_running_is_copied_before_it_is_replaced() {
        let dir = tmp();
        let notes = NoteFiles::open(&dir).unwrap();
        let mut t = task("Заметка", "наше");
        notes.sync(&t).unwrap();
        std::fs::write(
            dir.join("Заметка.md"),
            format!("---\nid: {}\n---\n\nчужое\n", t.id.0),
        )
        .unwrap();
        t.notes = "наше новое".into();
        notes.sync(&t).unwrap();
        let kept: Vec<_> = std::fs::read_dir(dir.join(CONFLICTS)).unwrap().collect();
        assert_eq!(kept.len(), 1);
        assert!(
            std::fs::read_to_string(kept[0].as_ref().unwrap().path())
                .unwrap()
                .contains("чужое")
        );
        assert!(
            std::fs::read_to_string(dir.join("Заметка.md"))
                .unwrap()
                .contains("наше новое")
        );
    }

    #[test]
    fn junk_never_breaks_opening_and_is_never_overwritten() {
        let dir = tmp();
        std::fs::write(dir.join("пустой.md"), "").unwrap();
        std::fs::write(dir.join("мусор.md"), [0xff, 0xfe, 0x00]).unwrap();
        std::fs::write(dir.join("без шапки.md"), "просто текст").unwrap();
        std::fs::write(
            dir.join("битый id.md"),
            "---\nid: не-uuid\nstatus: ???\n---\nx",
        )
        .unwrap();
        std::fs::write(dir.join("Задача.md.tmp"), "недописано").unwrap();
        let notes = NoteFiles::open(&dir).unwrap();
        assert!(!dir.join("Задача.md.tmp").exists());
        // A task whose title collides with a junk file gets its own name.
        let t = task("без шапки", "текст");
        notes.sync(&t).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("без шапки.md")).unwrap(),
            "просто текст"
        );
        assert!(dir.join("без шапки 2.md").exists());
    }

    #[test]
    fn unknown_header_keys_and_bad_status_are_ignored() {
        let id = TaskId(Uuid::now_v7());
        let text = format!("---\nstatus: ???\nid: {}\ntags: [a]\n---\n\nтело\n", id.0);
        assert_eq!(parse(&text), Some((id, "тело".into())));
        // `---x` inside the body or header is not the end of the header.
        let text = format!("---\nid: {}\n---\n\n---x\n", id.0);
        assert_eq!(parse(&text), Some((id, "---x".into())));
    }

    #[test]
    fn two_files_for_one_task_do_not_lose_either() {
        let dir = tmp();
        let t = task("Копия", "т");
        NoteFiles::open(&dir).unwrap().sync(&t).unwrap();
        std::fs::copy(dir.join("Копия.md"), dir.join("Копия (копия).md")).unwrap();
        let notes = NoteFiles::open(&dir).unwrap();
        assert!(notes.body(t.id).is_some());
        assert!(dir.join("Копия.md").exists() && dir.join("Копия (копия).md").exists());
    }
}
