//! The shared validation result every feature returns, and the counting helpers behind it.
//!
//! Counting order is entry cap -> validation -> output caps. `truncated_input` is counted while the
//! scope is assembled, before the request; it only counts citable source blocks. Context trimming
//! (page names, existing titles) is reported only in the sheet sentence, never in the counters.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TruncatedInput {
    pub blocks: usize,
    pub days: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Validation<T> {
    pub items: Vec<T>,
    pub sentence: String,
    pub dropped: usize,
    pub capped_output: usize,
    pub truncated_input: TruncatedInput,
    pub raw_reply: String,
}

impl<T> Validation<T> {
    pub fn new(
        items: Vec<T>,
        sentence: impl Into<String>,
        dropped: usize,
        capped_output: usize,
        truncated_input: TruncatedInput,
        raw_reply: impl Into<String>,
    ) -> Self {
        Self {
            items,
            sentence: sentence.into(),
            dropped,
            capped_output,
            truncated_input,
            raw_reply: raw_reply.into(),
        }
    }
}

impl<T: serde::Serialize> Validation<T> {
    pub fn to_json(&self) -> Value {
        json!({
            "items": self.items,
            "sentence": self.sentence,
            "dropped": self.dropped,
            "capped_output": self.capped_output,
            "truncated_input": {
                "blocks": self.truncated_input.blocks,
                "days": self.truncated_input.days,
            },
            "raw_reply": self.raw_reply,
        })
    }
}

/// Apply a feature's hard entry cap on the raw reply. Excess raw items are discarded before
/// validation and counted in `dropped`.
pub fn apply_entry_cap<T>(raw: Vec<T>, cap: usize, dropped: &mut usize) -> Vec<T> {
    if raw.len() <= cap {
        return raw;
    }
    *dropped += raw.len() - cap;
    raw.into_iter().take(cap).collect()
}

/// Apply an output cap to already-validated items. Overflow is counted in `capped_output`, never
/// in `dropped`.
pub fn apply_output_cap<T>(validated: Vec<T>, cap: usize, capped_output: &mut usize) -> Vec<T> {
    if validated.len() <= cap {
        return validated;
    }
    *capped_output += validated.len() - cap;
    validated.into_iter().take(cap).collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CitableBlock {
    pub source_id: String,
    pub day: Option<String>,
    pub page: Option<String>,
    pub content: String,
}

impl CitableBlock {
    /// The bytes this block contributes to `CitableScope::text()`, excluding the two-byte
    /// separator before a following block.
    pub fn byte_len(&self) -> usize {
        let mut bytes = 1 + self.source_id.len() + 1; // [id]
        if let Some(day) = &self.day {
            bytes += 1 + day.len(); // " day"
        }
        if let Some(page) = &self.page {
            bytes += if self.day.is_some() { " · ".len() } else { 1 } + page.len();
        }
        bytes += 1; // newline
        bytes + self.content.len()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CitableScope {
    pub blocks: Vec<CitableBlock>,
    pub truncated_input: TruncatedInput,
}

impl CitableScope {
    /// The text sent in the user message: one block per id with its day and page framing.
    pub fn text(&self) -> String {
        let mut out = String::new();
        for block in &self.blocks {
            if !out.is_empty() {
                out.push_str("\n\n");
            }
            out.push('[');
            out.push_str(&block.source_id);
            out.push(']');
            if let Some(day) = &block.day {
                out.push(' ');
                out.push_str(day);
            }
            if let Some(page) = &block.page {
                if block.day.is_some() {
                    out.push_str(" · ");
                } else {
                    out.push(' ');
                }
                out.push_str(page);
            }
            out.push('\n');
            out.push_str(&block.content);
        }
        out
    }

    /// Map every sent source id to the page a citation renders as: the journal date when the
    /// source lives on a journal day, otherwise the named page. The scheduled date is never a
    /// citation target.
    pub fn citation_sources(&self) -> BTreeMap<String, Option<String>> {
        self.blocks
            .iter()
            .map(|block| {
                (
                    block.source_id.clone(),
                    block.day.clone().or_else(|| block.page.clone()),
                )
            })
            .collect()
    }
}

/// Assemble citable source blocks under a byte budget. Only citable blocks omitted by the budget
/// count: `blocks` is their count and `days` the distinct source days among them.
pub fn assemble_scope(blocks: Vec<CitableBlock>, max_bytes: usize) -> CitableScope {
    let mut kept = Vec::new();
    let mut used = 0usize;
    let mut omitted_blocks = 0usize;
    let mut omitted_days = BTreeSet::new();
    for block in blocks {
        let separator = if kept.is_empty() { 0 } else { 2 };
        let size = separator + block.byte_len();
        if used + size > max_bytes {
            omitted_blocks += 1;
            if let Some(day) = block.day {
                omitted_days.insert(day);
            }
            continue;
        }
        used += size;
        kept.push(block);
    }
    CitableScope {
        blocks: kept,
        truncated_input: TruncatedInput {
            blocks: omitted_blocks,
            days: omitted_days.len(),
        },
    }
}

/// Number a list of source blocks `b1`, `b2`, … in the order supplied.
pub fn numbered(mut blocks: Vec<CitableBlock>) -> Vec<CitableBlock> {
    for (index, block) in blocks.iter_mut().enumerate() {
        block.source_id = format!("b{}", index + 1);
    }
    blocks
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CitationError {
    #[error("the item cites no source")]
    Missing,
    #[error("the item cites a source id that was not sent")]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Citations {
    pub ids: Vec<String>,
    pub days: Vec<String>,
}

impl Citations {
    /// One `[[destination]]` link per distinct destination, in first-cited order.
    pub fn rendered(&self) -> String {
        self.days
            .iter()
            .map(|day| format!("[[{day}]]"))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// Resolve a claim's citations. Any id not sent drops the claim; an empty citation list is a
/// missing source. Duplicate destinations collapse, order is preserved.
pub fn resolve_citations(
    raw: &[String],
    sent: &BTreeMap<String, Option<String>>,
) -> Result<Citations, CitationError> {
    if raw.is_empty() {
        return Err(CitationError::Missing);
    }
    let mut ids = Vec::new();
    let mut days = Vec::new();
    for id in raw {
        let trimmed = id.trim();
        let Some(day) = sent.get(trimmed) else {
            return Err(CitationError::Unknown);
        };
        ids.push(trimmed.to_string());
        if let Some(day) = day
            && !days.contains(day)
        {
            days.push(day.clone());
        }
    }
    Ok(Citations { ids, days })
}

/// What happened to non-citable context (page names, existing titles) trimmed to fit the prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrimmedContext<T> {
    pub kept: Vec<T>,
    pub omitted: usize,
}

/// Trim non-citable context to `cap` items. The omitted count is for the sheet sentence only and is
/// never folded into `truncated_input` or the run log.
pub fn trim_context<T>(items: Vec<T>, cap: usize) -> TrimmedContext<T> {
    let omitted = items.len().saturating_sub(cap);
    let kept = items.into_iter().take(cap).collect();
    TrimmedContext { kept, omitted }
}

/// The sentence fragment a feature appends for trimmed context, in its own unit.
pub fn context_omitted_sentence(unit: &str, omitted: usize) -> Option<String> {
    (omitted > 0).then(|| {
        let plural = if omitted == 1 {
            unit.to_string()
        } else {
            format!("{unit}s")
        };
        format!("{omitted} {plural} omitted")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blocks() -> Vec<CitableBlock> {
        vec![
            CitableBlock {
                source_id: "b1".to_string(),
                day: Some("2026-12-27".to_string()),
                page: None,
                content: "x".repeat(10),
            },
            CitableBlock {
                source_id: "b2".to_string(),
                day: Some("2026-12-27".to_string()),
                page: None,
                content: "y".repeat(10),
            },
            CitableBlock {
                source_id: "b3".to_string(),
                day: Some("2026-12-28".to_string()),
                page: None,
                content: "z".repeat(10),
            },
        ]
    }

    #[test]
    fn counting_order_never_double_counts() {
        let mut dropped = 0;
        let mut capped = 0;
        let raw: Vec<i32> = (0..6).collect();
        let capped_in = apply_entry_cap(raw, 4, &mut dropped);
        assert_eq!(dropped, 2);
        // Validation drops one malformed item.
        let validated: Vec<i32> = capped_in.into_iter().filter(|item| *item != 2).collect();
        dropped += 1;
        let kept = apply_output_cap(validated, 2, &mut capped);
        assert_eq!(dropped, 3, "entry-cap overflow plus validation drops");
        assert_eq!(capped, 1, "output cap only counts valid leftovers");
        assert_eq!(kept, vec![0, 1]);
    }

    #[test]
    fn source_ids_validate_and_render_day_links() {
        let scope = CitableScope {
            blocks: numbered(blocks()),
            truncated_input: TruncatedInput::default(),
        };
        let sent = scope.citation_sources();
        assert_eq!(
            resolve_citations(&["b1".to_string(), "b3".to_string()], &sent)
                .expect("known ids")
                .rendered(),
            "[[2026-12-27]] [[2026-12-28]]"
        );
        assert_eq!(
            resolve_citations(&["b1".to_string(), "b9".to_string()], &sent),
            Err(CitationError::Unknown)
        );
        assert_eq!(resolve_citations(&[], &sent), Err(CitationError::Missing));
        // Duplicate days collapse while order stays stable.
        assert_eq!(
            resolve_citations(&["b2".to_string(), "b1".to_string()], &sent)
                .expect("known ids")
                .rendered(),
            "[[2026-12-27]]"
        );
    }

    #[test]
    fn truncated_input_counts_only_citable_blocks_and_days() {
        // Each numbered block encoded is "[b1] 2026-12-27\n" (16) + 10 content = 26 bytes,
        // and blocks after the first add a two-byte separator: 26, 28, 28.
        let full = assemble_scope(numbered(blocks()), 82);
        assert_eq!(full.truncated_input, TruncatedInput::default());
        assert_eq!(full.text().len(), 82);
        let scope = assemble_scope(numbered(blocks()), 54);
        // Keep the first two blocks; the third is omitted from 2026-12-28.
        assert_eq!(scope.truncated_input, TruncatedInput { blocks: 1, days: 1 });
        assert_eq!(scope.blocks.len(), 2);
        assert_eq!(scope.text().len(), 54);
        // Two omitted blocks from two days count one each.
        let mut widened = blocks();
        widened[1].day = Some("2026-12-26".to_string());
        let scope = assemble_scope(numbered(widened), 26);
        assert_eq!(scope.truncated_input, TruncatedInput { blocks: 2, days: 2 });
        let scope = assemble_scope(numbered(blocks()), 1);
        assert_eq!(scope.truncated_input, TruncatedInput { blocks: 3, days: 2 });
        assert!(scope.blocks.is_empty());
    }

    #[test]
    fn context_trimming_is_reported_only_in_its_own_unit() {
        let trimmed = trim_context(
            vec!["one".to_string(), "two".to_string(), "three".to_string()],
            1,
        );
        assert_eq!(trimmed.kept.len(), 1);
        assert_eq!(trimmed.omitted, 2);
        assert_eq!(
            context_omitted_sentence("page name", trimmed.omitted).as_deref(),
            Some("2 page names omitted")
        );
    }
}
