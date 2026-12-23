use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteDocument {
    pub id: String,
    pub title: String,
    pub content: String,
    pub updated_at_secs: i64,
}

impl NoteDocument {
    pub fn derive_title(content: &str) -> String {
        content
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .map(|line| line.trim_start_matches(['#', ' ', '-', '*', '>']).trim().to_string())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "Untitled Note".to_string())
    }

    pub fn char_count(&self) -> usize {
        self.content.chars().count()
    }

    pub fn word_count(&self) -> usize {
        self.content.split_whitespace().count()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoteBlockKind {
    Heading(u8),
    Quote,
    CodeFence,
    CodeLine,
    TaskItem { checked: bool },
    BulletItem,
    Rule,
    Paragraph,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteLine {
    pub kind: NoteBlockKind,
    pub text: String,
    pub marker_len: usize,
}

pub fn parse_markdown_lines(source: &str) -> Vec<NoteLine> {
    let mut out = Vec::new();
    let mut in_fence = false;
    for raw in source.lines() {
        let trimmed = raw.trim_start();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            out.push(NoteLine {
                kind: NoteBlockKind::CodeFence,
                text: raw.to_string(),
                marker_len: 3,
            });
            continue;
        }
        if in_fence {
            out.push(NoteLine {
                kind: NoteBlockKind::CodeLine,
                text: raw.to_string(),
                marker_len: 0,
            });
            continue;
        }
        if trimmed == "---" || trimmed == "***" {
            out.push(NoteLine {
                kind: NoteBlockKind::Rule,
                text: raw.to_string(),
                marker_len: 3,
            });
            continue;
        }
        let hashes = trimmed.chars().take_while(|&c| c == '#').count();
        if (1..=6).contains(&hashes) && trimmed.chars().nth(hashes) == Some(' ') {
            out.push(NoteLine {
                kind: NoteBlockKind::Heading(hashes as u8),
                text: raw.to_string(),
                marker_len: hashes + 1,
            });
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("- [x] ").or_else(|| trimmed.strip_prefix("- [X] ")) {
            let _ = rest;
            out.push(NoteLine {
                kind: NoteBlockKind::TaskItem { checked: true },
                text: raw.to_string(),
                marker_len: 6,
            });
            continue;
        }
        if trimmed.starts_with("- [ ] ") {
            out.push(NoteLine {
                kind: NoteBlockKind::TaskItem { checked: false },
                text: raw.to_string(),
                marker_len: 6,
            });
            continue;
        }
        if trimmed.starts_with("- ") || trimmed.starts_with("* ") {
            out.push(NoteLine {
                kind: NoteBlockKind::BulletItem,
                text: raw.to_string(),
                marker_len: 2,
            });
            continue;
        }
        if trimmed.starts_with("> ") {
            out.push(NoteLine {
                kind: NoteBlockKind::Quote,
                text: raw.to_string(),
                marker_len: 2,
            });
            continue;
        }
        out.push(NoteLine {
            kind: NoteBlockKind::Paragraph,
            text: raw.to_string(),
            marker_len: 0,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_headings_tasks_and_code_blocks() {
        let src = "# Windows Port\n- [x] Build core\n```rust\nfn main() {}\n```";
        assert_eq!(NoteDocument::derive_title(src), "Windows Port");
        let lines = parse_markdown_lines(src);
        assert_eq!(lines[0].kind, NoteBlockKind::Heading(1));
        assert_eq!(lines[1].kind, NoteBlockKind::TaskItem { checked: true });
        assert_eq!(lines[2].kind, NoteBlockKind::CodeFence);
        assert_eq!(lines[3].kind, NoteBlockKind::CodeLine);
    }
}
