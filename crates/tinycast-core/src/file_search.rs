use crate::search::fuzzy_match;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexedFile {
    pub path: String,
    pub name: String,
    pub is_dir: bool,
    pub modified_secs: u64,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileFilter {
    All,
    Folders,
    Documents,
    Images,
    Code,
}

impl FileFilter {
    pub fn matches(&self, file: &IndexedFile) -> bool {
        match self {
            Self::All => true,
            Self::Folders => file.is_dir,
            Self::Documents => !file.is_dir && has_ext(&file.name, &["pdf", "doc", "docx", "txt", "md", "rtf", "xlsx", "csv"]),
            Self::Images => !file.is_dir && has_ext(&file.name, &["png", "jpg", "jpeg", "webp", "gif", "bmp", "svg", "ico"]),
            Self::Code => !file.is_dir && has_ext(&file.name, &["rs", "swift", "ts", "tsx", "js", "py", "go", "c", "cpp", "h", "json", "toml", "yaml"]),
        }
    }
}

fn has_ext(name: &str, exts: &[&str]) -> bool {
    let Some((_, ext)) = name.rsplit_once('.') else {
        return false;
    };
    exts.iter().any(|e| ext.eq_ignore_ascii_case(e))
}

pub fn search_files<'a>(
    index: &'a [IndexedFile],
    query: &str,
    filter: FileFilter,
    limit: usize,
) -> Vec<&'a IndexedFile> {
    let q = query.trim();
    if q.is_empty() {
        return index
            .iter()
            .filter(|f| filter.matches(f))
            .take(limit)
            .collect();
    }
    let mut hits: Vec<(i32, &'a IndexedFile)> = index
        .iter()
        .filter(|f| filter.matches(f))
        .filter_map(|file| {
            let name_score = fuzzy_match(q, &file.name).map(|m| m.raw_score() + 10_000);
            let path_score = if name_score.is_none() {
                fuzzy_match(q, &file.path).map(|m| m.raw_score())
            } else {
                None
            };
            name_score.or(path_score).map(|s| (s, file))
        })
        .collect();
    hits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.modified_secs.cmp(&a.1.modified_secs)));
    hits.into_iter().take(limit).map(|(_, f)| f).collect()
}
