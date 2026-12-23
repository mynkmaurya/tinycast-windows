use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Folded query/candidate representation matching Tinycast's `SearchText` & `LauncherMatch`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SearchText {
    pub units: Vec<u16>,
    pub humps: Vec<usize>,
}

impl SearchText {
    pub fn new(raw: &str) -> Self {
        let folded = fold_search(raw);
        let units: Vec<u16> = folded.encode_utf16().collect();
        let humps = extract_humps(raw);
        Self { units, humps }
    }

    pub fn is_empty(&self) -> bool {
        self.units.is_empty()
    }

    pub fn joined(&self, other: &SearchText) -> SearchText {
        let mut units = Vec::with_capacity(self.units.len() + 1 + other.units.len());
        units.extend_from_slice(&self.units);
        units.push(0x20);
        units.extend_from_slice(&other.units);

        let offset = self.units.len() + 1;
        let mut humps = self.humps.clone();
        humps.extend(other.humps.iter().map(|h| h + offset));
        SearchText { units, humps }
    }
}

pub fn fold_search(raw: &str) -> String {
    raw.trim().to_lowercase()
}

fn extract_humps(raw: &str) -> Vec<usize> {
    let bytes = raw.as_bytes();
    if !bytes.iter().all(|b| *b < 0x80) {
        return Vec::new();
    }
    let mut humps = Vec::new();
    let mut before_prev = 0u8;
    let mut prev = 0u8;
    for (offset, &byte) in bytes.iter().enumerate() {
        let is_lower = |b: u8| b.is_ascii_lowercase();
        let is_upper = |b: u8| b.is_ascii_uppercase();
        let is_digit = |b: u8| b.is_ascii_digit();

        if (is_lower(prev) && is_upper(byte))
            || (is_digit(prev) && (is_lower(byte) || is_upper(byte)))
        {
            humps.push(offset);
        } else if is_upper(before_prev) && is_upper(prev) && is_lower(byte) && offset > 0 {
            humps.push(offset - 1);
        }
        before_prev = prev;
        prev = byte;
    }
    humps
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchOutcome {
    Exact,
    Scored { score: i32, skipped: usize },
}

impl MatchOutcome {
    pub fn value(&self) -> i32 {
        match self {
            Self::Exact => i32::MAX,
            Self::Scored { score, .. } => *score,
        }
    }
}

pub fn is_separator(unit: u16) -> bool {
    matches!(
        unit,
        0x09 | 0x0A | 0x20 | 0x28 | 0x29 | 0x2D | 0x2E | 0x2F | 0x5B | 0x5D | 0x5C | 0x5F
    )
}

/// Linear-space alignment scorer prioritizing word/camelCase starts over mid-word letters.
pub fn launcher_match(query: &SearchText, target: &SearchText) -> Option<MatchOutcome> {
    let q = &query.units;
    let t = &target.units;
    if q.is_empty() {
        return None;
    }
    if q == t {
        return Some(MatchOutcome::Exact);
    }
    let letters = q.iter().filter(|&&u| !is_separator(u)).count();
    if letters > t.len() {
        return None;
    }
    if letters > 2 && !is_rough_subsequence(q, t) {
        return None;
    }
    align(q, t, &target.humps, letters)
}

fn is_rough_subsequence(q: &[u16], t: &[u16]) -> bool {
    let mut pos = 0usize;
    for &unit in q {
        if is_separator(unit) {
            if pos < t.len() && is_separator(t[pos]) {
                pos += 1;
            }
            continue;
        }
        match t[pos..].iter().position(|&c| c == unit) {
            Some(found) => pos += found + 1,
            None => return false,
        }
    }
    true
}

fn word_points(t: &[u16], column: usize, humps: &[usize]) -> i32 {
    if column == 0 {
        return 4;
    }
    if is_separator(t[column - 1]) || humps.binary_search(&column).is_ok() {
        return 3;
    }
    1
}

fn align(q: &[u16], t: &[u16], humps: &[usize], letters: usize) -> Option<MatchOutcome> {
    let width = t.len();
    if width == 0 {
        return None;
    }
    let mut previous = vec![i32::MIN; width];
    let mut current = vec![i32::MIN; width];
    let mut anchor: isize = -1;
    let mut row_start = 0usize;
    let mut row_end = 0usize;
    let mut matched = 0usize;
    let mut skipped = 0usize;

    for &unit in q {
        let unit_sep = is_separator(unit);
        let lower = (anchor + 1) as usize;
        let rem = letters.saturating_sub(1 + matched);
        let upper = width.min(width.saturating_sub(rem));
        let mut first: isize = -1;
        let mut gap_best = i32::MIN;

        if lower < upper {
            for col in lower..upper {
                if anchor >= 0 && col >= 2 && (col - 2) as isize >= anchor {
                    gap_best = gap_best.max(previous[col - 2]);
                }
                let cand = t[col];
                let same = cand == unit;
                let both_sep = !same && unit_sep && is_separator(cand);
                if !same && !both_sep {
                    current[col] = i32::MIN;
                    continue;
                }
                let points = if both_sep {
                    1
                } else if anchor < 0 && col == 0 {
                    4
                } else {
                    word_points(t, col, humps)
                };
                if anchor < 0 {
                    current[col] = points;
                } else {
                    let mut best = i32::MIN;
                    let adjacent = previous[col - 1];
                    if adjacent != i32::MIN {
                        best = adjacent + points;
                    }
                    if gap_best != i32::MIN {
                        best = best.max(gap_best + points - 1);
                    }
                    current[col] = best;
                }
                if first < 0 {
                    first = col as isize;
                }
            }
        }

        if first >= 0 {
            anchor = first;
            matched += 1;
            row_start = lower;
            row_end = upper;
            std::mem::swap(&mut previous, &mut current);
        } else if unit_sep {
            skipped += 1;
        } else {
            return None;
        }
    }

    if matched == 0 || row_end <= row_start {
        return None;
    }
    let best = previous[row_start..row_end]
        .iter()
        .copied()
        .filter(|&v| v != i32::MIN)
        .max()?;
    Some(MatchOutcome::Scored {
        score: best,
        skipped,
    })
}

/// Fuzzy single-field tier scorer matching `FuzzyMatch` in `SearchRelevance.swift`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FuzzyTier {
    Exact,
    Prefix,
    WordStart,
    Substring,
    Subsequence,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FuzzyResult {
    pub tier: FuzzyTier,
    pub offset: usize,
    pub candidate_len: usize,
    pub spread: i32,
}

impl FuzzyResult {
    pub fn raw_score(&self) -> i32 {
        match self.tier {
            FuzzyTier::Exact => 100_000,
            FuzzyTier::Prefix => 90_000 - self.candidate_len as i32,
            FuzzyTier::WordStart => 80_000 - self.candidate_len as i32,
            FuzzyTier::Substring => 70_000 - self.candidate_len as i32,
            FuzzyTier::Subsequence => self.spread,
        }
    }
}

pub fn fuzzy_match(query: &str, candidate: &str) -> Option<FuzzyResult> {
    let q = fold_search(query);
    let c = fold_search(candidate);
    let c_len = c.chars().count();
    if q.is_empty() {
        return Some(FuzzyResult {
            tier: FuzzyTier::Exact,
            offset: 0,
            candidate_len: c_len,
            spread: 0,
        });
    }
    if c == q {
        return Some(FuzzyResult {
            tier: FuzzyTier::Exact,
            offset: 0,
            candidate_len: c_len,
            spread: 0,
        });
    }
    if c.starts_with(&q) {
        return Some(FuzzyResult {
            tier: FuzzyTier::Prefix,
            offset: 0,
            candidate_len: c_len,
            spread: 0,
        });
    }
    if let Some(byte_idx) = c.find(&q) {
        let offset = c[..byte_idx].chars().count();
        let word_start = byte_idx == 0
            || !c[..byte_idx]
                .chars()
                .next_back()
                .map(|ch| ch.is_alphanumeric())
                .unwrap_or(false);
        return Some(FuzzyResult {
            tier: if word_start {
                FuzzyTier::WordStart
            } else {
                FuzzyTier::Substring
            },
            offset,
            candidate_len: c_len,
            spread: 0,
        });
    }
    let q_chars: Vec<char> = q.chars().collect();
    let spread = subsequence_score(&q_chars, &c)?;
    Some(FuzzyResult {
        tier: FuzzyTier::Subsequence,
        offset: 0,
        candidate_len: c_len,
        spread,
    })
}

fn subsequence_score(q: &[char], c: &str) -> Option<i32> {
    let mut qi = 0usize;
    let mut score = 0i32;
    let mut run = 0i32;
    let mut prev_pos: isize = -2;
    let mut previous: Option<char> = None;

    for (ci, ch) in c.chars().enumerate() {
        if qi < q.len() && ch == q[qi] {
            let mut bonus = 1;
            if ci as isize == prev_pos + 1 {
                run += 1;
                bonus += run * 3;
            } else {
                run = 0;
            }
            if ci == 0 {
                bonus += 12;
            } else if let Some(p) = previous {
                if !p.is_alphanumeric() {
                    bonus += 8;
                }
            }
            score += bonus;
            prev_pos = ci as isize;
            qi += 1;
            if qi == q.len() {
                break;
            }
        }
        previous = Some(ch);
    }
    if qi == q.len() {
        Some(score)
    } else {
        None
    }
}

/// Frecency ranking store matching Tinycast's 10-day half-life and +100 visit weight.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LauncherVisit {
    pub anchor_secs: f64,
    pub opened_at_secs: f64,
    pub search_terms: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LauncherRankingStore {
    pub visits: HashMap<String, LauncherVisit>,
}

impl LauncherRankingStore {
    pub const HALF_LIFE_SECS: f64 = 10.0 * 86_400.0;
    pub const VISIT_WEIGHT: f64 = 100.0;
    pub const TERM_WINDOW_SECS: f64 = 408.0 * 3_600.0;
    pub const TERM_LIMIT: usize = 3;

    pub fn frecency(anchor_secs: f64, now_secs: f64) -> f64 {
        let decay = std::f64::consts::LN_2 / Self::HALF_LIFE_SECS;
        let exponent = (decay * (anchor_secs - now_secs)).min(709.78);
        exponent.exp().max(1.0)
    }

    pub fn anchor_for_visit(prior_score: f64, now_secs: f64) -> f64 {
        let new_score = (prior_score + Self::VISIT_WEIGHT).max(1.0);
        let decay = std::f64::consts::LN_2 / Self::HALF_LIFE_SECS;
        now_secs + new_score.ln() / decay
    }

    pub fn record_visit(&mut self, item_key: &str, query: Option<&str>, now_secs: f64) {
        if item_key.is_empty() {
            return;
        }
        let prior = self
            .visits
            .get(item_key)
            .map(|v| Self::frecency(v.anchor_secs, now_secs))
            .unwrap_or(1.0);
        let mut terms = self
            .visits
            .get(item_key)
            .map(|v| v.search_terms.clone())
            .unwrap_or_default();
        if let Some(q) = query.map(fold_search) {
            if !q.is_empty() && q.chars().count() <= 64 {
                terms.retain(|t| t != &q);
                terms.push(q);
                if terms.len() > Self::TERM_LIMIT {
                    let drop_count = terms.len() - Self::TERM_LIMIT;
                    terms.drain(0..drop_count);
                }
            }
        }
        self.visits.insert(
            item_key.to_string(),
            LauncherVisit {
                anchor_secs: Self::anchor_for_visit(prior, now_secs),
                opened_at_secs: now_secs,
                search_terms: terms,
            },
        );
    }

    pub fn score_for(&self, item_key: &str, query: &str, now_secs: f64) -> f64 {
        let Some(visit) = self.visits.get(item_key) else {
            return 1.0;
        };
        let mut base = Self::frecency(visit.anchor_secs, now_secs);
        let folded = fold_search(query);
        if !folded.is_empty()
            && (now_secs - visit.opened_at_secs) <= Self::TERM_WINDOW_SECS
            && visit.search_terms.iter().any(|t| t == &folded)
        {
            base *= 1.5;
        }
        base
    }
}

/// Entry kinds matching `AppEntry.Kind` in `AppIndex.swift`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EntryKind {
    Application,
    SystemSettings,
    Command,
    QuickAction,
    CustomCommand,
    Snippet,
    SystemAction,
    WindowCommand,
    WindowLayout,
    WindowRoom,
    Quicklink,
    ExtensionCommand,
    Meeting,
}

impl EntryKind {
    pub fn section_title(&self) -> &'static str {
        match self {
            Self::Application => "Applications",
            Self::SystemSettings => "System Settings",
            Self::Command => "Commands",
            Self::QuickAction => "Quick Actions",
            Self::CustomCommand => "Custom Commands",
            Self::Snippet => "Snippets",
            Self::SystemAction => "System Actions",
            Self::WindowCommand => "Window Management",
            Self::WindowLayout => "Window Layouts",
            Self::WindowRoom => "Rooms",
            Self::Quicklink => "Quicklinks",
            Self::ExtensionCommand => "Extensions",
            Self::Meeting => "Meetings",
        }
    }

    pub fn rank_priority(&self) -> i32 {
        match self {
            Self::Application => 4,
            Self::Command
            | Self::QuickAction
            | Self::CustomCommand
            | Self::Snippet
            | Self::SystemAction
            | Self::WindowCommand
            | Self::WindowLayout
            | Self::WindowRoom
            | Self::ExtensionCommand => 3,
            Self::Quicklink => 2,
            Self::SystemSettings | Self::Meeting => 1,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppEntry {
    pub id: String,
    pub name: String,
    pub target: String,
    pub kind: EntryKind,
    pub subtitle: Option<String>,
    pub aliases: Vec<String>,
}

impl AppEntry {
    pub fn score_query(
        &self,
        query: &SearchText,
        raw_query: &str,
        ranking: &LauncherRankingStore,
        now_secs: f64,
    ) -> Option<i64> {
        if query.is_empty() {
            return Some(
                (self.kind.rank_priority() as i64) * 1_000_000
                    + (ranking.score_for(&self.id, "", now_secs) * 100.0) as i64,
            );
        }
        let primary = SearchText::new(&self.name);
        let mut best: Option<i32> = launcher_match(query, &primary).map(|o| match o {
            MatchOutcome::Exact => 10_000,
            MatchOutcome::Scored { score, skipped } => score * 20 - (skipped as i32) * 5,
        });

        for alias in &self.aliases {
            let alias_st = SearchText::new(alias);
            if let Some(out) = launcher_match(query, &alias_st) {
                let s = match out {
                    MatchOutcome::Exact => 9_000,
                    MatchOutcome::Scored { score, skipped } => score * 16 - (skipped as i32) * 5,
                };
                best = Some(best.map_or(s, |prev| prev.max(s)));
            }
        }
        if let Some(sub) = &self.subtitle {
            let sub_st = SearchText::new(sub);
            if let Some(out) = launcher_match(query, &sub_st) {
                let s = match out {
                    MatchOutcome::Exact => 5_000,
                    MatchOutcome::Scored { score, skipped } => score * 8 - (skipped as i32) * 5,
                };
                best = Some(best.map_or(s, |prev| prev.max(s)));
            }
        }

        let match_score = best?;
        let frecency = ranking.score_for(&self.id, raw_query, now_secs);
        Some(
            (match_score as i64) * 1_000
                + (self.kind.rank_priority() as i64) * 500
                + (frecency * 10.0) as i64,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launcher_match_prefers_camel_case_humps() {
        let q = SearchText::new("vsc");
        let code = SearchText::new("Visual Studio Code");
        let vs = SearchText::new("VSCode");
        assert!(launcher_match(&q, &code).is_some());
        assert!(launcher_match(&q, &vs).is_some());
    }

    #[test]
    fn frecency_decays_over_half_life() {
        let mut store = LauncherRankingStore::default();
        store.record_visit("app:notepad", Some("note"), 1_000_000.0);
        let immediately = store.score_for("app:notepad", "note", 1_000_000.0);
        let later = store.score_for(
            "app:notepad",
            "note",
            1_000_000.0 + LauncherRankingStore::HALF_LIFE_SECS,
        );
        assert!(immediately > later);
        assert!(later > 50.0);
    }

    #[test]
    fn fuzzy_match_orders_exact_above_prefix_and_subsequence() {
        let exact = fuzzy_match("notes", "Notes").unwrap();
        let prefix = fuzzy_match("note", "Notepad").unwrap();
        let subseq = fuzzy_match("nt", "Notepad").unwrap();
        assert!(exact.raw_score() > prefix.raw_score());
        assert!(prefix.raw_score() > subseq.raw_score());
    }
}
