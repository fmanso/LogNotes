//! Day close: the scope sent for one journal day, the validated reply, the written close, the
//! replacement warning and the local standup draft.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use chrono::{Duration, NaiveDate};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::persistence::hash_text;
use super::registry::feature_by_id;
use super::schedule::latest_accepted;
use super::settings::{FeatureSettings, load_feature};
use super::validation::{
    CitableBlock, CitableScope, CitationError, TruncatedInput, apply_output_cap, resolve_citations,
};
use super::{MAX_RAW_BYTES, truncate_at};
use crate::ai::composite::{CompositeOp, PageRef};
use crate::model::{AgendaRow, BlockRow, Marker, NewBlock};
use crate::store::Store;
use crate::{Error, Result};

pub const FEATURE_ID: &str = "day_close";
pub const ROOT_TEXT: &str = "[ai] Day close";
pub const PARTIAL_NOTICE: &str =
    "This close will be partial; the weekly review will read the full day.";
pub const REPLACE_CONFIRM_LABEL: &str = "Replace the close";
pub const SOURCE_HASH_VERSION: &str = "day_close_source_v1";
pub const OUTPUT_HASH_VERSION: &str = "day_close_output_v1";

/// The four sections of a close, in their fixed order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Section {
    Moved,
    Blocked,
    Decisions,
    Tomorrow,
}

impl Section {
    pub const ALL: [Section; 4] = [
        Section::Moved,
        Section::Blocked,
        Section::Decisions,
        Section::Tomorrow,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Section::Moved => "moved",
            Section::Blocked => "blocked",
            Section::Decisions => "decisions",
            Section::Tomorrow => "tomorrow",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Section::Moved => "Moved",
            Section::Blocked => "Blocked",
            Section::Decisions => "Decisions",
            Section::Tomorrow => "Tomorrow",
        }
    }
}

/// The section switches and limits a run uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DayCloseSettings {
    pub budget_kib: u32,
    pub moved: bool,
    pub blocked: bool,
    pub decisions: bool,
    pub tomorrow: bool,
    pub max_items: usize,
    pub standup: bool,
}

impl Default for DayCloseSettings {
    fn default() -> Self {
        DayCloseSettings {
            budget_kib: 24,
            moved: true,
            blocked: true,
            decisions: true,
            tomorrow: true,
            max_items: 5,
            standup: true,
        }
    }
}

impl DayCloseSettings {
    pub fn from_feature_settings(settings: &FeatureSettings) -> DayCloseSettings {
        let defaults = DayCloseSettings::default();
        let bool_of = |key: &str, fallback: bool| {
            settings
                .values
                .get(key)
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(fallback)
        };
        let number_of = |key: &str, fallback: u64| {
            settings
                .values
                .get(key)
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(fallback)
        };
        DayCloseSettings {
            budget_kib: number_of("budget_kib", u64::from(defaults.budget_kib)) as u32,
            moved: bool_of("moved", defaults.moved),
            blocked: bool_of("blocked", defaults.blocked),
            decisions: bool_of("decisions", defaults.decisions),
            tomorrow: bool_of("tomorrow", defaults.tomorrow),
            max_items: number_of("max_items", defaults.max_items as u64) as usize,
            standup: bool_of("standup", defaults.standup),
        }
    }

    pub fn from_store(store: &Store) -> Result<DayCloseSettings> {
        let feature = feature_by_id(FEATURE_ID)
            .ok_or_else(|| Error::BadTree("day_close is not in the registry".to_string()))?;
        let settings = load_feature(store, &feature)?;
        Ok(DayCloseSettings::from_feature_settings(&settings))
    }

    pub fn section_enabled(&self, section: Section) -> bool {
        match section {
            Section::Moved => self.moved,
            Section::Blocked => self.blocked,
            Section::Decisions => self.decisions,
            Section::Tomorrow => self.tomorrow,
        }
    }

    pub fn all_sections_enabled(&self) -> bool {
        self.moved && self.blocked && self.decisions && self.tomorrow
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    DayBlock,
    AgendaRow,
}

impl SourceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SourceKind::DayBlock => "day_block",
            SourceKind::AgendaRow => "agenda_row",
        }
    }
}

/// Where a source lives: its home page, which decides what its citation renders as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Home {
    Journal(String),
    Page(String),
}

impl Home {
    pub fn citation_destination(&self) -> String {
        match self {
            Home::Journal(date) => date.clone(),
            Home::Page(page) => page.clone(),
        }
    }

    fn hash_fields(&self, out: &mut String) {
        match self {
            Home::Journal(date) => {
                push_field(out, "journal");
                push_field(out, date);
            }
            Home::Page(page) => {
                push_field(out, "page");
                push_field(out, page);
            }
        }
    }
}

/// One source in the sent scope: a human block of D or an agenda row anchored to D.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayCloseSource {
    pub kind: SourceKind,
    pub block_id: i64,
    pub parent_id: Option<i64>,
    pub depth: u32,
    pub marker: Option<Marker>,
    pub scheduled_date: Option<String>,
    pub home: Home,
    pub content: String,
}

/// The complete scope one day close sends and hashes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayCloseScope {
    pub date: String,
    pub sources: Vec<DayCloseSource>,
    pub source_hash: String,
    pub block_bytes: usize,
    pub agenda_bytes: usize,
    pub total_bytes: usize,
}

fn push_field(out: &mut String, value: &str) {
    out.push_str(&value.len().to_string());
    out.push(':');
    out.push_str(value);
}

fn push_opt(out: &mut String, value: Option<&str>) {
    match value {
        Some(text) => {
            push_field(out, "1");
            push_field(out, text);
        }
        None => push_field(out, "0"),
    }
}

/// Canonical serialisation of the exact source set sent, length-prefixed and versioned.
pub fn source_hash(sources: &[DayCloseSource]) -> String {
    let mut out = String::new();
    push_field(&mut out, SOURCE_HASH_VERSION);
    for source in sources {
        push_field(&mut out, source.kind.as_str());
        push_field(&mut out, &source.block_id.to_string());
        match source.parent_id {
            Some(parent) => {
                push_field(&mut out, "1");
                push_field(&mut out, &parent.to_string());
            }
            None => push_field(&mut out, "0"),
        }
        push_field(&mut out, &source.depth.to_string());
        push_opt(&mut out, source.marker.map(Marker::label));
        push_opt(&mut out, source.scheduled_date.as_deref());
        source.home.hash_fields(&mut out);
        push_field(&mut out, &source.content);
    }
    hash_text(&out)
}

fn depth_of_row(
    store: &Store,
    row: &AgendaRow,
    cache: &mut HashMap<String, Vec<BlockRow>>,
) -> Result<u32> {
    let key = row
        .journal_date
        .clone()
        .map(|date| format!("journal:{date}"))
        .unwrap_or_else(|| format!("page:{}", row.page_name));
    if !cache.contains_key(&key) {
        let page = match &row.journal_date {
            Some(date) => store.journal_page(date)?,
            None => store.page_by_name(&row.page_name)?,
        };
        let blocks = match page {
            Some(page) => store.page_blocks_all(page.id)?,
            None => Vec::new(),
        };
        cache.insert(key.clone(), blocks);
    }
    Ok(cache
        .get(&key)
        .and_then(|blocks| blocks.iter().find(|block| block.id == row.block.id))
        .map(|block| block.depth)
        .unwrap_or(row.block.depth))
}

impl DayCloseScope {
    /// Assemble D's human blocks from `page_blocks_all` (folded descendants included), excluding
    /// generated roots and sections, then append the agenda rows anchored to D through
    /// `Store::agenda_sources`, deduped by block id.
    pub fn assemble(store: &Store, date: &str) -> Result<DayCloseScope> {
        let page = store.journal_page(date)?;
        let generated = store.generated_block_ids()?;
        let mut sources = Vec::new();
        let mut day_block_ids = HashSet::new();
        if let Some(page) = &page {
            let blocks = store.page_blocks_all(page.id)?;
            for block in &blocks {
                if generated.contains(&block.id) {
                    continue;
                }
                day_block_ids.insert(block.id);
                if block.content.trim().is_empty() {
                    continue;
                }
                sources.push(DayCloseSource {
                    kind: SourceKind::DayBlock,
                    block_id: block.id,
                    parent_id: block.parent_id,
                    depth: block.depth,
                    marker: block.marker,
                    scheduled_date: block.scheduled_date.clone(),
                    home: Home::Journal(date.to_string()),
                    content: block.content.clone(),
                });
            }
        }
        let agenda = store.agenda_sources(date, 0)?;
        let mut depths = HashMap::new();
        for row in agenda {
            if day_block_ids.contains(&row.block.id) {
                continue;
            }
            let depth = depth_of_row(store, &row, &mut depths)?;
            let home = match &row.journal_date {
                Some(day) => Home::Journal(day.clone()),
                None => Home::Page(row.page_name.clone()),
            };
            sources.push(DayCloseSource {
                kind: SourceKind::AgendaRow,
                block_id: row.block.id,
                parent_id: row.block.parent_id,
                depth,
                marker: row.block.marker,
                scheduled_date: row.block.scheduled_date.clone(),
                home,
                content: row.block.content.clone(),
            });
        }
        let source_hash = source_hash(&sources);
        let scope = DayCloseScope {
            date: date.to_string(),
            sources,
            source_hash,
            block_bytes: 0,
            agenda_bytes: 0,
            total_bytes: 0,
        };
        let citable = scope.citable_blocks();
        let mut block_texts = Vec::new();
        let mut agenda_texts = Vec::new();
        for (source, block) in scope.sources.iter().zip(citable.iter()) {
            let text = CitableScope {
                blocks: vec![block.clone()],
                truncated_input: TruncatedInput::default(),
            }
            .text();
            match source.kind {
                SourceKind::DayBlock => block_texts.push(text),
                SourceKind::AgendaRow => agenda_texts.push(text),
            }
        }
        let blocks_joined = block_texts.join("\n\n");
        let agenda_joined = agenda_texts.join("\n\n");
        let has_blocks = !block_texts.is_empty();
        let has_agenda = !agenda_texts.is_empty();
        let block_bytes = blocks_joined.len() + usize::from(has_blocks && has_agenda) * 2;
        let agenda_bytes = agenda_joined.len();
        Ok(DayCloseScope {
            block_bytes,
            agenda_bytes,
            total_bytes: block_bytes + agenda_bytes,
            ..scope
        })
    }

    pub fn is_empty(&self) -> bool {
        self.sources.is_empty()
    }

    pub fn block_count(&self) -> usize {
        self.sources
            .iter()
            .filter(|source| source.kind == SourceKind::DayBlock)
            .count()
    }

    pub fn agenda_count(&self) -> usize {
        self.sources
            .iter()
            .filter(|source| source.kind == SourceKind::AgendaRow)
            .count()
    }

    pub fn oldest_agenda_due(&self) -> Option<String> {
        self.sources
            .iter()
            .filter(|source| source.kind == SourceKind::AgendaRow)
            .filter_map(|source| source.scheduled_date.clone())
            .min()
    }

    pub fn citable_blocks(&self) -> Vec<CitableBlock> {
        self.sources
            .iter()
            .enumerate()
            .map(|(index, source)| {
                let (day, page) = match &source.home {
                    Home::Journal(date) => (Some(date.clone()), None),
                    Home::Page(page) => (None, Some(page.clone())),
                };
                CitableBlock {
                    source_id: format!("b{}", index + 1),
                    day,
                    page,
                    content: source.content.clone(),
                }
            })
            .collect()
    }

    pub fn scope_text(&self) -> String {
        CitableScope {
            blocks: self.citable_blocks(),
            truncated_input: TruncatedInput::default(),
        }
        .text()
    }

    /// The `[id] → destination` citation map for validation.
    pub fn citation_sources(&self) -> BTreeMap<String, Option<String>> {
        self.citable_blocks()
            .into_iter()
            .map(|block| (block.source_id, block.day.or(block.page)))
            .collect()
    }

    pub fn source_by_id(&self, id: &str) -> Option<&DayCloseSource> {
        let index = id
            .strip_prefix('b')?
            .parse::<usize>()
            .ok()?
            .checked_sub(1)?;
        self.sources.get(index)
    }

    pub fn over_budget(&self, budget_kib: u32) -> bool {
        self.total_bytes > budget_kib as usize * 1024
    }

    pub fn confirm_line(&self, host: &str, model: &str) -> String {
        let blocks = self.block_count();
        let block_word = if blocks == 1 { "block" } else { "blocks" };
        let agenda = self.agenda_count();
        if agenda > 0 {
            let row_word = if agenda == 1 {
                "agenda row"
            } else {
                "agenda rows"
            };
            let oldest = self
                .oldest_agenda_due()
                .unwrap_or_else(|| self.date.clone());
            format!(
                "Sending {blocks} {block_word} from {} plus {agenda} {row_word} (oldest due {oldest}) to {host} · {model}.",
                self.date
            )
        } else {
            format!(
                "Sending {blocks} {block_word} from {} to {host} · {model}.",
                self.date
            )
        }
    }

    fn kib(bytes: usize) -> usize {
        bytes.div_ceil(1024)
    }

    /// The over-budget refusal sentence, naming D, total size, composition and the budget setting.
    pub fn budget_sentence(&self, budget_kib: u32) -> String {
        let blocks_kib = Self::kib(self.block_bytes);
        let total_kib = if self.agenda_bytes > 0 {
            blocks_kib + Self::kib(self.agenda_bytes)
        } else {
            blocks_kib
        };
        let composition = if self.agenda_count() > 0 {
            format!(
                "with agenda rows ({blocks_kib} KiB of blocks, {} KiB of agenda)",
                Self::kib(self.agenda_bytes)
            )
        } else {
            format!("({blocks_kib} KiB of blocks)")
        };
        format!(
            "{} is {total_kib} KiB {composition} — over the {budget_kib} KiB budget; nothing was sent. Raise “Input budget” under Day close in Settings › AI to send it.",
            self.date
        )
    }
}

/// One validated line of a close.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DayCloseLine {
    pub section: Section,
    pub text: String,
    #[serde(default)]
    pub cited_block_ids: Vec<i64>,
    pub destinations: Vec<String>,
}

impl DayCloseLine {
    /// The line as written into the close: text followed by one link per distinct destination.
    pub fn written_text(&self) -> String {
        if self.destinations.is_empty() {
            return self.text.clone();
        }
        let links: Vec<String> = self
            .destinations
            .iter()
            .map(|destination| format!("[[{destination}]]"))
            .collect();
        format!("{} {}", self.text, links.join(" "))
    }
}

/// The validated reply and its counters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayCloseProposal {
    pub lines: Vec<DayCloseLine>,
    pub dropped: usize,
    pub capped_output: usize,
    pub truncated_input: TruncatedInput,
    pub raw: String,
    pub all_sections_enabled: bool,
}

impl DayCloseProposal {
    /// True only when the accepted selection covers every validated line, nothing was dropped or
    /// capped, and all four sections were enabled.
    pub fn complete_when_accepting(&self, accepted_count: usize) -> bool {
        self.all_sections_enabled
            && self.dropped == 0
            && self.capped_output == 0
            && !self.lines.is_empty()
            && accepted_count == self.lines.len()
    }

    pub fn pending_payload(&self, date: &str) -> String {
        let payload = DayClosePayload {
            date: date.to_string(),
            all_sections_enabled: self.all_sections_enabled,
            lines: self.lines.clone(),
        };
        serde_json::to_string(&payload).unwrap_or_else(|_| "null".to_string())
    }
}

/// What a pending run stores so the sheet can be rebuilt after a restart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DayClosePayload {
    pub date: String,
    pub all_sections_enabled: bool,
    pub lines: Vec<DayCloseLine>,
}

impl DayClosePayload {
    pub fn decode(payload: &str) -> Option<DayClosePayload> {
        let value: DayClosePayload = serde_json::from_str(payload).ok()?;
        if NaiveDate::parse_from_str(&value.date, "%Y-%m-%d").is_err() {
            return None;
        }
        Some(value)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DayCloseParseError {
    #[error("the reply is not a JSON object: {0}")]
    NotJson(String),

    #[error("the \"{0}\" section is not an array")]
    SectionNotArray(String),
}

fn strip_fence(text: &str) -> &str {
    let text = text.trim();
    let Some(rest) = text.strip_prefix("```") else {
        return text;
    };
    let rest = rest.strip_prefix("json").unwrap_or(rest);
    match rest.rfind("```") {
        Some(end) => rest[..end].trim(),
        None => rest.trim(),
    }
}

fn json_object(body: &str) -> Option<&str> {
    let text = strip_fence(body);
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    (start < end).then(|| &text[start..=end])
}

/// Parse and validate one day-close reply against the sources actually sent.
pub fn validate_reply(
    body: &str,
    scope: &DayCloseScope,
    settings: &DayCloseSettings,
) -> std::result::Result<DayCloseProposal, DayCloseParseError> {
    let slice = json_object(body)
        .ok_or_else(|| DayCloseParseError::NotJson("no JSON object".to_string()))?;
    let value: serde_json::Value = serde_json::from_str(slice)
        .map_err(|error| DayCloseParseError::NotJson(error.to_string()))?;
    let object = value
        .as_object()
        .ok_or_else(|| DayCloseParseError::NotJson("the root is not an object".to_string()))?;
    let sent = scope.citation_sources();
    let mut lines = Vec::new();
    let mut dropped = 0usize;
    let mut capped_output = 0usize;

    for section in Section::ALL {
        if !settings.section_enabled(section) {
            continue;
        }
        let raw_items = match object.get(section.key()) {
            None | Some(serde_json::Value::Null) => continue,
            Some(serde_json::Value::Array(items)) => items,
            Some(_) => {
                return Err(DayCloseParseError::SectionNotArray(
                    section.key().to_string(),
                ));
            }
        };
        let mut validated = Vec::new();
        for item in raw_items {
            let Some(item) = item.as_object() else {
                dropped += 1;
                continue;
            };
            let text = item
                .get("text")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .trim();
            if text.is_empty() {
                dropped += 1;
                continue;
            }
            let Some(citation_values) = item.get("citations").and_then(serde_json::Value::as_array)
            else {
                dropped += 1;
                continue;
            };
            let mut citations = Vec::new();
            let mut valid = true;
            for citation in citation_values {
                let Some(id) = citation.as_str() else {
                    valid = false;
                    break;
                };
                citations.push(id.to_string());
            }
            if !valid {
                dropped += 1;
                continue;
            }
            let resolved = match resolve_citations(&citations, &sent) {
                Ok(resolved) => resolved,
                Err(CitationError::Missing | CitationError::Unknown) => {
                    dropped += 1;
                    continue;
                }
            };
            let mut cited_block_ids = Vec::new();
            for id in &resolved.ids {
                if let Some(source) = scope.source_by_id(id)
                    && !cited_block_ids.contains(&source.block_id)
                {
                    cited_block_ids.push(source.block_id);
                }
            }
            validated.push(DayCloseLine {
                section,
                text: text.to_string(),
                cited_block_ids,
                destinations: resolved.days,
            });
        }
        let kept = apply_output_cap(validated, settings.max_items, &mut capped_output);
        lines.extend(kept);
    }

    Ok(DayCloseProposal {
        lines,
        dropped,
        capped_output,
        truncated_input: TruncatedInput::default(),
        raw: truncate_at(body, MAX_RAW_BYTES).to_string(),
        all_sections_enabled: settings.all_sections_enabled(),
    })
}

/// The close root blocks on D's journal page (top-level blocks whose text is exactly `[ai] Day close`).
pub fn close_roots(store: &Store, date: &str) -> Result<Vec<i64>> {
    let Some(page) = store.journal_page(date)? else {
        return Ok(Vec::new());
    };
    let blocks = store.page_blocks_all(page.id)?;
    Ok(blocks
        .into_iter()
        .filter(|block| block.parent_id.is_none() && block.content.trim() == ROOT_TEXT)
        .map(|block| block.id)
        .collect())
}

/// Canonical hash of one written close subtree, matching the `output_hash` stored on acceptance.
pub fn close_subtree_hash(blocks: &[BlockRow], root_id: i64) -> Option<String> {
    let position = blocks.iter().position(|block| block.id == root_id)?;
    let root_depth = blocks[position].depth;
    let mut out = String::new();
    push_field(&mut out, OUTPUT_HASH_VERSION);
    for block in &blocks[position..] {
        if block.id != root_id && block.depth <= root_depth {
            break;
        }
        push_field(&mut out, &(block.depth - root_depth).to_string());
        push_opt(&mut out, block.marker.map(Marker::label));
        push_opt(&mut out, block.scheduled_date.as_deref());
        push_field(&mut out, &block.content);
    }
    Some(hash_text(&out))
}

pub fn close_output_hash(store: &Store, root_id: i64) -> Result<Option<String>> {
    let Ok(page) = store.page_of_block(root_id) else {
        return Ok(None);
    };
    let blocks = store.page_blocks_all(page.id)?;
    Ok(close_subtree_hash(&blocks, root_id))
}

/// A warning the sheet shows before replacing an existing close.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplaceWarning {
    HandEdited,
    UnknownHash,
}

impl ReplaceWarning {
    pub fn sentence(self, date: &str) -> String {
        match self {
            ReplaceWarning::HandEdited => format!(
                "The existing close on {date} was edited by hand; replacing it loses those edits."
            ),
            ReplaceWarning::UnknownHash => format!(
                "The existing close on {date} predates the run history, so I can't tell whether it was edited; replacing it may lose changes."
            ),
        }
    }
}

/// Compute the replacement warning for an existing close root against the latest accepted run row
/// for `(day_close, date, None)`.
pub fn replacement_warning(
    store: &Store,
    date: &str,
    root_id: i64,
) -> Result<Option<ReplaceWarning>> {
    let rows = store.ai_run_log()?;
    let Some(row) = latest_accepted(&rows, FEATURE_ID, date, None) else {
        return Ok(Some(ReplaceWarning::UnknownHash));
    };
    let Some(recorded) = row.output_hash.as_deref() else {
        return Ok(Some(ReplaceWarning::UnknownHash));
    };
    let current = close_output_hash(store, root_id)?.unwrap_or_default();
    if current == recorded {
        Ok(None)
    } else {
        Ok(Some(ReplaceWarning::HandEdited))
    }
}

/// The written close root and its output hash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrittenClose {
    pub root_id: i64,
    pub output_hash: String,
}

fn close_tree(accepted: &[&DayCloseLine]) -> NewBlock {
    let mut children = Vec::new();
    for section in Section::ALL {
        let items: Vec<&DayCloseLine> = accepted
            .iter()
            .copied()
            .filter(|line| line.section == section)
            .collect();
        if items.is_empty() {
            continue;
        }
        let item_blocks = items
            .into_iter()
            .map(|line| NewBlock {
                text: line.written_text(),
                marker: None,
                scheduled_date: None,
                children: Vec::new(),
            })
            .collect();
        children.push(NewBlock {
            text: section.label().to_string(),
            marker: None,
            scheduled_date: None,
            children: item_blocks,
        });
    }
    NewBlock {
        text: ROOT_TEXT.to_string(),
        marker: None,
        scheduled_date: None,
        children,
    }
}

/// Write the accepted close on D: replace any previous close root (delete + insert in one composite
/// undo group) and return the new root id and output hash.
pub fn write_close(
    store: &mut Store,
    date: &str,
    old_root: Option<i64>,
    accepted: &[&DayCloseLine],
) -> Result<WrittenClose> {
    if accepted.is_empty() {
        return Err(Error::BadTree("the close has no lines".to_string()));
    }
    let tree = close_tree(accepted);
    let mut ops = Vec::new();
    if let Some(root_id) = old_root {
        ops.push(CompositeOp::DeleteBlock { block_id: root_id });
    }
    ops.push(CompositeOp::InsertTree {
        page: PageRef::Journal(date.to_string()),
        parent_id: None,
        after: None,
        roots: vec![tree],
    });
    let outcome = store.apply_composite(&ops)?;
    let root_id = *outcome
        .inserted
        .first()
        .ok_or_else(|| Error::BadTree("the close wrote no root".to_string()))?;
    let output_hash = close_output_hash(store, root_id)?
        .ok_or_else(|| Error::BadTree("the written close could not be hashed".to_string()))?;
    Ok(WrittenClose {
        root_id,
        output_hash,
    })
}

/// Remove citation links, task markers, leading list markers, indentation and repeated whitespace
/// from a line of standup text.
pub fn clean_standup_line(text: &str) -> String {
    let mut stripped = String::new();
    let mut rest = text;
    loop {
        let Some(start) = rest.find("[[") else {
            stripped.push_str(rest);
            break;
        };
        stripped.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find("]]") else {
            stripped.push_str(&rest[start..]);
            break;
        };
        rest = &after[end + 2..];
    }
    let mut text = stripped.trim_start().to_string();
    loop {
        let trimmed = text.trim_start();
        if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("+ "))
        {
            text = rest.to_string();
            continue;
        }
        let mut changed = false;
        for marker in ["TODO ", "DONE ", "DOING "] {
            if let Some(rest) = trimmed.strip_prefix(marker) {
                text = rest.to_string();
                changed = true;
                break;
            }
        }
        if !changed {
            break;
        }
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The normalised text written-close dedupe compares.
pub fn normalize_standup_text(text: &str) -> String {
    clean_standup_line(text).to_lowercase()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StandupText {
    pub date: String,
    pub morning: String,
    pub text: String,
    pub sentence: String,
}

pub fn next_day(date: &str) -> Result<String> {
    let parsed = NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .map_err(|_| Error::BadDate(date.to_string()))?;
    Ok((parsed + Duration::days(1)).format("%Y-%m-%d").to_string())
}

pub fn standup_sentence(date: &str, morning: &str) -> String {
    format!("Copied standup for the morning of {morning} (day closed: {date}).")
}

enum Dedupe {
    ByBlockIds(Vec<Vec<i64>>),
    ByText,
}

fn build_standup(
    store: &Store,
    date: &str,
    moved: Vec<String>,
    blocked: Vec<String>,
    tomorrow: Vec<String>,
    dedupe: Dedupe,
) -> Result<StandupText> {
    let morning = next_day(date)?;
    let agenda = store.agenda_sources(&morning, 0)?;
    let tomorrow_clean: Vec<String> = tomorrow
        .into_iter()
        .map(|line| clean_standup_line(&line))
        .filter(|line| !line.is_empty())
        .collect();
    let tomorrow_normalized: Vec<String> = tomorrow_clean
        .iter()
        .map(|line| normalize_standup_text(line))
        .collect();
    let mut today = tomorrow_clean.clone();
    for row in agenda {
        match &dedupe {
            Dedupe::ByBlockIds(ids) if ids.iter().any(|cited| cited.contains(&row.block.id)) => {
                continue;
            }
            Dedupe::ByBlockIds(_) => {}
            Dedupe::ByText => {
                let agenda_norm = normalize_standup_text(&row.block.content);
                if !agenda_norm.is_empty()
                    && tomorrow_normalized.iter().any(|line| {
                        !line.is_empty()
                            && (agenda_norm == *line
                                || agenda_norm.contains(line)
                                || line.contains(&agenda_norm))
                    })
                {
                    continue;
                }
            }
        }
        let mut line = clean_standup_line(&row.block.content);
        if row.overdue
            && let Some(scheduled) = &row.block.scheduled_date
        {
            line.push_str(&format!(" (overdue {scheduled})"));
        }
        if !line.is_empty() {
            today.push(line);
        }
    }
    let moved: Vec<String> = moved
        .into_iter()
        .map(|line| clean_standup_line(&line))
        .filter(|line| !line.is_empty())
        .collect();
    let blocked: Vec<String> = blocked
        .into_iter()
        .map(|line| clean_standup_line(&line))
        .filter(|line| !line.is_empty())
        .collect();
    let join = |lines: &[String]| {
        if lines.is_empty() {
            "none".to_string()
        } else {
            lines.join("; ")
        }
    };
    let text = format!(
        "Yesterday: {}\nToday: {}\nBlockers: {}",
        join(&moved),
        join(&today),
        join(&blocked)
    );
    let sentence = standup_sentence(date, &morning);
    Ok(StandupText {
        date: date.to_string(),
        morning,
        text,
        sentence,
    })
}

/// Standup copied from the open sheet for D, using the checked line indices and exact block-id
/// dedupe against the D+1 agenda.
pub fn standup_from_proposal(
    store: &Store,
    date: &str,
    proposal: &DayCloseProposal,
    accepted: &BTreeSet<usize>,
) -> Result<StandupText> {
    let selected: Vec<&DayCloseLine> = proposal
        .lines
        .iter()
        .enumerate()
        .filter(|(index, _)| accepted.contains(index))
        .map(|(_, line)| line)
        .collect();
    let moved = selected
        .iter()
        .filter(|line| line.section == Section::Moved)
        .map(|line| line.text.clone())
        .collect();
    let blocked = selected
        .iter()
        .filter(|line| line.section == Section::Blocked)
        .map(|line| line.text.clone())
        .collect();
    let tomorrow: Vec<String> = selected
        .iter()
        .filter(|line| line.section == Section::Tomorrow)
        .map(|line| line.text.clone())
        .collect();
    let ids: Vec<Vec<i64>> = selected
        .iter()
        .filter(|line| line.section == Section::Tomorrow)
        .map(|line| line.cited_block_ids.clone())
        .collect();
    build_standup(
        store,
        date,
        moved,
        blocked,
        tomorrow,
        Dedupe::ByBlockIds(ids),
    )
}

/// Standup copied from a written `[ai] Day close` root: that root's journal day is D, and dedupe is
/// by normalised text because only citation links survive in the blocks.
pub fn standup_from_root(store: &Store, root_block_id: i64) -> Result<Option<StandupText>> {
    let Ok(page) = store.page_of_block(root_block_id) else {
        return Ok(None);
    };
    let Some(date) = page.journal_date.clone() else {
        return Ok(None);
    };
    let blocks = store.page_blocks_all(page.id)?;
    let Some(position) = blocks.iter().position(|block| block.id == root_block_id) else {
        return Ok(None);
    };
    let root = &blocks[position];
    if root.parent_id.is_some() || root.content.trim() != ROOT_TEXT {
        return Ok(None);
    }
    let root_depth = root.depth;
    let mut section: Option<Section> = None;
    let mut moved = Vec::new();
    let mut blocked = Vec::new();
    let mut tomorrow = Vec::new();
    for block in &blocks[position + 1..] {
        if block.depth <= root_depth {
            break;
        }
        if block.depth == root_depth + 1 {
            let title = block.content.trim();
            section = Section::ALL
                .into_iter()
                .find(|candidate| candidate.label() == title);
            continue;
        }
        let Some(section) = section else {
            continue;
        };
        match section {
            Section::Moved => moved.push(block.content.clone()),
            Section::Blocked => blocked.push(block.content.clone()),
            Section::Tomorrow => tomorrow.push(block.content.clone()),
            Section::Decisions => {}
        }
    }
    Ok(Some(build_standup(
        store,
        &date,
        moved,
        blocked,
        tomorrow,
        Dedupe::ByText,
    )?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_strips_links_markers_and_spacing() {
        assert_eq!(
            clean_standup_line("  - [[2026-12-29]] TODO  Review   the [[PR]]  "),
            "Review the"
        );
        assert_eq!(
            normalize_standup_text("DONE Ship the fix [[2026-12-29]]"),
            "ship the fix"
        );
    }
}
