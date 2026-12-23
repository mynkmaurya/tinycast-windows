use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClipboardKind {
    Text,
    Image,
    File,
    Color,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipboardItem {
    pub id: Uuid,
    pub kind: ClipboardKind,
    pub text: Option<String>,
    pub image_path: Option<String>,
    pub created_at: DateTime<Utc>,
    pub source_app: Option<String>,
    pub pinned_at: Option<DateTime<Utc>>,
    pub ocr_text: Option<String>,
}

impl ClipboardItem {
    pub fn text(content: impl Into<String>, source_app: Option<String>) -> Self {
        let content = content.into();
        let kind = if looks_like_color(&content) {
            ClipboardKind::Color
        } else {
            ClipboardKind::Text
        };
        Self {
            id: Uuid::new_v4(),
            kind,
            text: Some(content),
            image_path: None,
            created_at: Utc::now(),
            source_app,
            pinned_at: None,
            ocr_text: None,
        }
    }

    pub fn image(image_path: impl Into<String>, source_app: Option<String>) -> Self {
        Self {
            id: Uuid::new_v4(),
            kind: ClipboardKind::Image,
            text: None,
            image_path: Some(image_path.into()),
            created_at: Utc::now(),
            source_app,
            pinned_at: None,
            ocr_text: None,
        }
    }

    pub fn file(path: impl Into<String>, source_app: Option<String>) -> Self {
        Self {
            id: Uuid::new_v4(),
            kind: ClipboardKind::File,
            text: Some(path.into()),
            image_path: None,
            created_at: Utc::now(),
            source_app,
            pinned_at: None,
            ocr_text: None,
        }
    }

    pub fn is_pinned(&self) -> bool {
        self.pinned_at.is_some()
    }

    pub fn preview_title(&self) -> String {
        match self.kind {
            ClipboardKind::Image => self
                .ocr_text
                .as_deref()
                .filter(|t| !t.trim().is_empty())
                .map(|t| single_line(t, 80))
                .unwrap_or_else(|| "Image".to_string()),
            _ => single_line(self.text.as_deref().unwrap_or(""), 80),
        }
    }

    pub fn matches(&self, query: &str, filter: ClipboardFilter) -> bool {
        let type_ok = match filter {
            ClipboardFilter::All => true,
            ClipboardFilter::Text => matches!(self.kind, ClipboardKind::Text),
            ClipboardFilter::Images => matches!(self.kind, ClipboardKind::Image),
            ClipboardFilter::Files => matches!(self.kind, ClipboardKind::File),
            ClipboardFilter::Colors => matches!(self.kind, ClipboardKind::Color),
        };
        if !type_ok {
            return false;
        }
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return true;
        }
        self.text
            .as_deref()
            .is_some_and(|t| t.to_ascii_lowercase().contains(&q))
            || self
                .ocr_text
                .as_deref()
                .is_some_and(|t| t.to_ascii_lowercase().contains(&q))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClipboardFilter {
    All,
    Text,
    Images,
    Files,
    Colors,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClipboardRetention {
    Day = 1,
    Week = 7,
    Month = 30,
    ThreeMonths = 90,
    SixMonths = 180,
    Year = 365,
    Forever = -1,
}

fn single_line(raw: &str, max_chars: usize) -> String {
    let collapsed: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out: String = collapsed.chars().take(max_chars).collect();
    if collapsed.chars().count() > max_chars {
        out.push('…');
    }
    out
}

pub fn looks_like_color(raw: &str) -> bool {
    let t = raw.trim();
    if let Some(hex) = t.strip_prefix('#') {
        return matches!(hex.len(), 3 | 6 | 8) && hex.chars().all(|c| c.is_ascii_hexdigit());
    }
    let low = t.to_ascii_lowercase();
    (low.starts_with("rgb(") || low.starts_with("rgba(") || low.starts_with("hsl("))
        && low.ends_with(')')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_hex_color_clips_and_filters() {
        let c = ClipboardItem::text("#33aaFF", Some("Code.exe".into()));
        assert_eq!(c.kind, ClipboardKind::Color);
        assert!(c.matches("33aa", ClipboardFilter::Colors));
        assert!(!c.matches("33aa", ClipboardFilter::Images));
    }
}
