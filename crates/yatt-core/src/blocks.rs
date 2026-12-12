//! The block schema of task pages: one entry per kind says how it is written
//! in markdown and how that writing is read back. A new block kind is one new
//! entry here plus a renderer in the app; the file format does not change.
//! See `docs/plan-inspector-editor.md`, 3.3.

use gpui_kit_block_editor::{BlockSpec, RichDocument, SectionKind};

use crate::PageBlock;

/// Node attribute naming a kind the editor crate has no section for.
pub(crate) const KIND_ATTR: &str = "yatt.kind";

pub(crate) struct BlockKind {
    pub kind: &'static str,
    /// Whether an agent is told about it (`md_dialect`).
    pub enabled: bool,
    /// The markdown writing, for people and agents.
    pub syntax: &'static str,
    pub to_markdown: fn(&PageBlock) -> String,
    /// Reads its own writing back; `None` when the text is something else.
    pub from_markdown: fn(&str) -> Option<BlockSpec>,
}

pub(crate) const BLOCKS: &[BlockKind] = &[
    BlockKind {
        kind: "image",
        enabled: true,
        syntax: "![name](../attachments/<file>)",
        to_markdown: |block| {
            let file = std::path::Path::new(&block.path)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy();
            format!("![{}](../attachments/{file})", block.name)
        },
        // A picture is added as a file (`AddImage`), not from text.
        from_markdown: |_| None,
    },
    BlockKind {
        kind: "quote",
        enabled: true,
        syntax: "> quoted text",
        to_markdown: |block| {
            block.text.lines().map(|line| format!("> {line}")).collect::<Vec<_>>().join("\n")
        },
        from_markdown: |markdown| {
            let text = markdown
                .lines()
                .map(|line| line.strip_prefix('>').map(str::trim_start))
                .collect::<Option<Vec<_>>>()?
                .join("\n");
            Some(BlockSpec {
                kind: SectionKind::Quote,
                content: RichDocument::default(),
                children: vec![text_spec(&text)],
            })
        },
    },
    // Descriptions are postponed (owner 2026-12-12): switch `enabled` on then.
    BlockKind {
        kind: "paragraph",
        enabled: false,
        syntax: "plain text",
        to_markdown: |block| block.text.clone(),
        from_markdown: |markdown| Some(text_spec(markdown)),
    },
];

fn text_spec(text: &str) -> BlockSpec {
    BlockSpec {
        kind: SectionKind::Text,
        content: RichDocument::paragraph(text),
        children: vec![],
    }
}

/// A block in markdown. A kind without an entry keeps its text in a
/// `:::kind` directive, so nothing is lost on the way to an agent and back.
pub(crate) fn to_markdown(block: &PageBlock) -> String {
    match BLOCKS.iter().find(|entry| entry.kind == block.kind) {
        Some(entry) => (entry.to_markdown)(block),
        None => format!(":::{}\n{}\n:::", block.kind, block.text),
    }
}

/// The block a piece of markdown stands for. Anything unrecognized stays a
/// paragraph with its source text.
#[allow(dead_code)] // The agent's writes (phase D) come through here.
pub(crate) fn from_markdown(markdown: &str) -> BlockSpec {
    BLOCKS
        .iter()
        .find_map(|entry| (entry.from_markdown)(markdown))
        .unwrap_or_else(|| text_spec(markdown))
}

/// The description of our markdown, generated from the entries.
pub fn md_dialect() -> String {
    let mut out = String::from(
        "Task page markdown. Subtasks are `- [ ] title` lines. Blocks:\n",
    );
    for entry in BLOCKS.iter().filter(|entry| entry.enabled) {
        out.push_str(&format!("- {}: `{}`\n", entry.kind, entry.syntax));
    }
    out.push_str("A block of another kind is written `:::kind` … `:::`.\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(kind: &str, text: &str) -> PageBlock {
        PageBlock {
            id: "1".into(),
            kind: kind.into(),
            asset_id: String::new(),
            name: "a.png".into(),
            path: "/d/attachments/u.png".into(),
            text: text.into(),
        }
    }

    #[test]
    fn kinds_write_and_read_their_markdown() {
        assert_eq!(to_markdown(&block("image", "")), "![a.png](../attachments/u.png)");
        assert_eq!(to_markdown(&block("quote", "x\ny")), "> x\n> y");
        assert_eq!(to_markdown(&block("board", "raw")), ":::board\nraw\n:::");
        assert_eq!(from_markdown("> x\n> y").kind, SectionKind::Quote);
        assert_eq!(from_markdown("plain").kind, SectionKind::Text);
        let dialect = md_dialect();
        assert!(dialect.contains("quote") && !dialect.contains("paragraph"));
    }
}
