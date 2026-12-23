use serde::{Deserialize, Serialize};
use std::ops::Range;

/// 16 kHz mono Float32 sample limit (5 minutes = 4,800,000 samples), matching `DictationWire`.
pub const SAMPLE_RATE_HZ: usize = 16_000;
pub const MAX_SAMPLES: usize = SAMPLE_RATE_HZ * 300;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DictationRequest {
    Load { model_id: String },
    Transcribe { samples_b64_len: usize },
    Unload,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DictationReply {
    Ready,
    Transcript { text: String },
    Error { message: String },
}

/// Splits long 16 kHz audio near quiet passages (`DictationAudioChunks`).
pub fn chunk_audio_ranges(samples: &[f32], max_window: usize) -> Vec<Range<usize>> {
    if samples.is_empty() || max_window == 0 {
        return Vec::new();
    }
    if samples.len() <= max_window {
        return std::iter::once(0..samples.len()).collect();
    }
    let mut ranges = Vec::new();
    let mut start = 0usize;
    let search_tail = (max_window / 5).max(160);
    while start < samples.len() {
        let hard_end = (start + max_window).min(samples.len());
        if hard_end == samples.len() {
            ranges.push(start..hard_end);
            break;
        }
        let window_start = hard_end.saturating_sub(search_tail).max(start + 1);
        let mut best_pos = hard_end;
        let mut best_rms = f32::MAX;
        let frame = 160;
        let mut pos = window_start;
        while pos + frame <= hard_end {
            let energy: f32 = samples[pos..pos + frame].iter().map(|s| s * s).sum();
            if energy < best_rms {
                best_rms = energy;
                best_pos = pos + frame / 2;
            }
            pos += frame;
        }
        ranges.push(start..best_pos);
        start = best_pos;
    }
    ranges
}

/// Context-sensitive spacing and sentence capitalization (`DictationTextFormatter`).
pub fn format_insertion(transcript: &str, before_caret: Option<&str>, adapt_caps: bool) -> String {
    let trimmed = transcript.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let mut text = trimmed.to_string();
    if adapt_caps {
        let capitalize = match before_caret {
            None => false,
            Some(ctx) => {
                let t = ctx.trim_end();
                t.is_empty() || t.ends_with(['.', '!', '?', '\n'])
            }
        };
        if capitalize {
            let mut chars = text.chars();
            if let Some(first) = chars.next() {
                text = format!("{}{}", first.to_uppercase(), chars.as_str());
            }
        }
    }
    if let Some(ctx) = before_caret {
        if let Some(last) = ctx.chars().next_back() {
            if !last.is_whitespace() && !matches!(last, '(' | '[' | '"' | '\'') {
                return format!(" {text}");
            }
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_context_spacing_and_splits_silence() {
        assert_eq!(format_insertion("hello world", Some("Done."), true), " Hello world");
        assert_eq!(format_insertion("hello", Some("say "), true), "hello");

        let mut samples = vec![0.5f32; 2000];
        samples[900..1100].fill(0.0);
        let chunks = chunk_audio_ranges(&samples, 1200);
        assert_eq!(chunks.len(), 2);
        assert!((900..=1100).contains(&chunks[0].end));
    }
}
