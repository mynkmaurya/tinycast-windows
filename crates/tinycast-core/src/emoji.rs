use crate::emoji_data::{RawEmojiEntry, EMOJI_DATA};
use crate::search::fuzzy_match;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkinTone {
    Default,
    Light,
    MediumLight,
    Medium,
    MediumDark,
    Dark,
}

impl SkinTone {
    pub fn modifier(&self) -> Option<char> {
        match self {
            Self::Default => None,
            Self::Light => Some('\u{1F3FB}'),
            Self::MediumLight => Some('\u{1F3FC}'),
            Self::Medium => Some('\u{1F3FD}'),
            Self::MediumDark => Some('\u{1F3FE}'),
            Self::Dark => Some('\u{1F3FF}'),
        }
    }
}

pub fn apply_skin_tone(entry: &RawEmojiEntry, tone: SkinTone) -> String {
    let Some(mod_ch) = tone.modifier() else {
        return entry.glyph.to_string();
    };
    if !entry.supports_tone {
        return entry.glyph.to_string();
    }
    let mut chars = entry.glyph.chars();
    let Some(first) = chars.next() else {
        return entry.glyph.to_string();
    };
    let mut out = String::new();
    out.push(first);
    out.push(mod_ch);
    for ch in chars {
        if ch != '\u{FE0F}' {
            out.push(ch);
        }
    }
    out
}

pub fn search_emojis(
    query: &str,
    category: Option<&str>,
    limit: usize,
) -> Vec<&'static RawEmojiEntry> {
    let q = query.trim();
    if q.is_empty() {
        return EMOJI_DATA
            .iter()
            .filter(|e| category.is_none_or(|c| e.category == c))
            .take(limit)
            .collect();
    }
    let mut scored: Vec<(i32, &'static RawEmojiEntry)> = EMOJI_DATA
        .iter()
        .filter(|e| category.is_none_or(|c| e.category == c))
        .filter_map(|entry| {
            let name_score = fuzzy_match(q, entry.name).map(|r| r.raw_score() + 20_000);
            let kw_score = entry
                .keywords
                .split(',')
                .filter(|k| !k.is_empty())
                .filter_map(|kw| fuzzy_match(q, kw).map(|r| r.raw_score()))
                .max();
            let best = match (name_score, kw_score) {
                (Some(a), Some(b)) => a.max(b),
                (Some(a), None) => a,
                (None, Some(b)) => b,
                (None, None) => return None,
            };
            Some((best, entry))
        })
        .collect();
    scored.sort_by_key(|a| std::cmp::Reverse(a.0));
    scored.into_iter().take(limit).map(|(_, e)| e).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searches_tinycast_emoji_dataset_and_applies_skin_tone() {
        assert!(EMOJI_DATA.len() > 1500);
        let fire = search_emojis("fire", None, 10);
        assert!(fire.iter().any(|e| e.glyph == "\u{1F525}"));
        let wave = EMOJI_DATA.iter().find(|e| e.glyph == "\u{1F44B}").unwrap();
        assert_eq!(apply_skin_tone(wave, SkinTone::Medium), "\u{1F44B}\u{1F3FD}");
    }
}
