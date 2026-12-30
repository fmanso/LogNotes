//! Project digest refresh: the scope sent for one project page under a whole-day input budget, the
//! validated reply, pending payloads and stale checks, and the mapping to `ConsolidationRequest`.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::persistence::hash_text;
use super::registry::feature_by_id;
use super::settings::{FeatureSettings, load_feature};
use super::validation::{
    CitableBlock, CitableScope, CitationError, TruncatedInput, apply_output_cap, resolve_citations,
};
use super::{MAX_RAW_BYTES, truncate_at};
use crate::model::{Marker, PageKind};
use crate::project::{
    BlockRef, Brief, BriefItem, ConsolidationRequest, ConsolidationResult, ExpectedBase,
    ProjectContext, TaskToCreate, TaskUpdate, TimelineEntry,
};
use crate::store::Store;
use crate::{Error, Result};

pub const FEATURE_ID: &str = "project_digest";
pub const SOURCE_HASH_VERSION: &str = "project_digest_source_v1";
pub const OPT_IN_KEY: &str = "ai.feature.project_digest.projects";
pub const RECONCILIATION_KEY: &str = "ai.feature.project_digest.reconciliation_removed";
pub const REPLACE_CONFIRM_LABEL: &str = "Replace the digest";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DigestMode {
    Review,
    Auto,
}

impl DigestMode {
    pub fn as_str(self) -> &'static str {
        match self {
            DigestMode::Review => "review",
            DigestMode::Auto => "auto",
        }
    }

    pub fn parse(raw: Option<&str>) -> DigestMode {
        match raw {
            Some("auto") => DigestMode::Auto,
            _ => DigestMode::Review,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectDigestSettings {
    pub budget_kib: u32,
    pub brief: bool,
    pub timeline: bool,
    pub tasks: bool,
    pub close_tasks: bool,
    pub max_tasks: usize,
    pub mode: DigestMode,
}

impl Default for ProjectDigestSettings {
    fn default() -> Self {
        ProjectDigestSettings {
            budget_kib: 64,
            brief: true,
            timeline: true,
            tasks: true,
            close_tasks: true,
            max_tasks: 5,
            mode: DigestMode::Review,
        }
    }
}

impl ProjectDigestSettings {
    pub fn from_feature_settings(settings: &FeatureSettings) -> ProjectDigestSettings {
        let defaults = ProjectDigestSettings::default();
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
        ProjectDigestSettings {
            budget_kib: number_of("budget_kib", u64::from(defaults.budget_kib)) as u32,
            brief: bool_of("brief", defaults.brief),
            timeline: bool_of("timeline", defaults.timeline),
            tasks: bool_of("tasks", defaults.tasks),
            close_tasks: bool_of("close_tasks", defaults.close_tasks),
            max_tasks: number_of("max_tasks", defaults.max_tasks as u64) as usize,
            mode: DigestMode::parse(
                settings
                    .values
                    .get("mode")
                    .and_then(serde_json::Value::as_str),
            ),
        }
    }

    pub fn from_store(store: &Store) -> Result<ProjectDigestSettings> {
        let feature = feature_by_id(FEATURE_ID)
            .ok_or_else(|| Error::BadTree("project_digest is not in the registry".to_string()))?;
        let settings = load_feature(store, &feature)?;
        Ok(ProjectDigestSettings::from_feature_settings(&settings))
    }
}

/// Stored per-project opt-in ids. The setting is a JSON list of numeric page ids.
pub fn opt_in_ids(store: &Store) -> Result<Vec<i64>> {
    let Some(raw) = store.setting(OPT_IN_KEY)? else {
        return Ok(Vec::new());
    };
    let Ok(serde_json::Value::Array(items)) = serde_json::from_str::<serde_json::Value>(&raw)
    else {
        return Ok(Vec::new());
    };
    let mut ids = Vec::new();
    for item in items {
        let id = match item {
            serde_json::Value::Number(number) => number.as_i64(),
            serde_json::Value::String(text) => text.trim().parse::<i64>().ok(),
            _ => None,
        };
        if let Some(id) = id
            && id > 0
            && !ids.contains(&id)
        {
            ids.push(id);
        }
    }
    Ok(ids)
}

pub fn set_opt_in_ids(store: &mut Store, ids: &[i64]) -> Result<()> {
    let mut unique = Vec::new();
    for id in ids {
        if *id > 0 && !unique.contains(id) {
            unique.push(*id);
        }
    }
    store.set_setting(
        OPT_IN_KEY,
        &serde_json::to_string(&unique).unwrap_or_else(|_| "[]".to_string()),
    )
}

/// Drop opted-in ids whose page no longer exists and remember how many were removed for the
/// sub-view's reconciliation notice. Returns the ids removed this pass.
pub fn reconcile_opt_in(store: &mut Store) -> Result<Vec<i64>> {
    let configured = opt_in_ids(store)?;
    let mut kept = Vec::new();
    let mut removed = Vec::new();
    for id in configured {
        if store.page(id).is_ok() {
            kept.push(id);
        } else {
            removed.push(id);
        }
    }
    if !removed.is_empty() {
        set_opt_in_ids(store, &kept)?;
        let previous = reconciled_removed(store).unwrap_or(0) as usize;
        store.set_setting(RECONCILIATION_KEY, &(previous + removed.len()).to_string())?;
    }
    Ok(removed)
}

pub fn reconciled_removed(store: &Store) -> Result<u32> {
    Ok(store
        .setting(RECONCILIATION_KEY)?
        .and_then(|raw| raw.trim().parse::<u32>().ok())
        .unwrap_or(0))
}

pub fn dismiss_reconciliation(store: &mut Store) -> Result<()> {
    store.set_setting(RECONCILIATION_KEY, "0")
}

pub fn add_opted_in(store: &mut Store, page_id: i64) -> Result<()> {
    let mut ids = opt_in_ids(store)?;
    if !ids.contains(&page_id) {
        ids.push(page_id);
        set_opt_in_ids(store, &ids)?;
    }
    Ok(())
}

pub fn remove_opted_in(store: &mut Store, page_id: i64) -> Result<()> {
    let mut ids = opt_in_ids(store)?;
    ids.retain(|id| *id != page_id);
    set_opt_in_ids(store, &ids)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DigestAgentTask {
    pub source_id: String,
    pub block_id: i64,
    pub text: String,
    pub source_day: Option<String>,
    pub done: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DigestBlock {
    pub source_id: String,
    pub block_id: i64,
    pub day: String,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DigestDay {
    pub date: String,
    pub blocks: Vec<DigestBlock>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DigestRefusal {
    pub sentence: String,
    pub source_hash: Option<String>,
    pub budget_kib: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NothingNew {
    pub page_id: i64,
    pub page_name: String,
    pub last_consolidated: Option<String>,
    pub has_linked_sources: bool,
    pub source_hash: String,
    pub sentence: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)]
pub enum ProjectDigestAssembly {
    NothingNew(NothingNew),
    Ready(ProjectDigestScope),
    Refused(DigestRefusal),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectDigestScope {
    pub page_id: i64,
    pub page_name: String,
    pub full: bool,
    pub last_consolidated: Option<String>,
    pub digest_hash: Option<String>,
    pub settings: ProjectDigestSettings,
    pub days: Vec<DigestDay>,
    pub kept_dates: Vec<String>,
    pub through: String,
    pub deferred_dates: Vec<String>,
    pub deferred_blocks: usize,
    pub truncated_input: TruncatedInput,
    pub source_hash: String,
    pub text: String,
    pub fixed_bytes: usize,
    pub notes_bytes: usize,
    pub digest_bytes: usize,
    pub tasks_bytes: usize,
    pub sources_bytes: usize,
    pub total_bytes: usize,
    pub total_source_days: usize,
    pub new_days: usize,
    pub agent_tasks: Vec<DigestAgentTask>,
    pub existing_brief: bool,
    pub existing_timeline: Vec<(String, String)>,
    pub existing_task_keys: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct FixedParts {
    text: String,
    notes_text: String,
    digest_text: String,
    tasks_text: String,
    notes_bytes: usize,
    digest_bytes: usize,
    tasks_bytes: usize,
    agent_tasks: Vec<DigestAgentTask>,
    existing_brief: bool,
    existing_timeline: Vec<(String, String)>,
    existing_task_keys: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct RawBlock {
    block_id: i64,
    content: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct RawDay {
    date: String,
    blocks: Vec<RawBlock>,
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

fn kib(bytes: usize) -> usize {
    bytes.div_ceil(1024)
}

fn format_block_lines(blocks: &[BlockRef]) -> String {
    let mut out = String::new();
    for block in blocks {
        out.push_str(&"  ".repeat(block.depth as usize));
        out.push_str(&block.content);
        out.push('\n');
    }
    out
}

fn task_display_text(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    loop {
        let Some(start) = rest.find("[[") else {
            out.push_str(rest);
            break;
        };
        let after = &rest[start + 2..];
        let Some(end) = after.find("]]") else {
            out.push_str(rest);
            break;
        };
        let target = &after[..end];
        if crate::is_date_name(target) {
            out.push_str(&rest[..start]);
            rest = &after[end + 2..];
        } else {
            out.push_str(&rest[..start + 2 + end + 2]);
            rest = &after[end + 2..];
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn existing_brief_and_timeline(context: &ProjectContext) -> (bool, Vec<(String, String)>) {
    let Some(root_id) = context.digest.block_id else {
        return (false, Vec::new());
    };
    let blocks = &context.digest.blocks;
    let mut existing_brief = false;
    let mut timeline_heading_depth: Option<u32> = None;
    for block in blocks {
        if block.content.trim() == crate::project::TIMELINE_HEADING {
            timeline_heading_depth = Some(block.depth);
        }
    }
    for block in blocks {
        if block.parent_id == Some(root_id) {
            let is_marker = block
                .content
                .trim_start()
                .starts_with(crate::project::LAST_CONSOLIDATED_PREFIX);
            let is_timeline = block.content.trim() == crate::project::TIMELINE_HEADING;
            if !is_marker && !is_timeline {
                let has_child = blocks.iter().any(|other| {
                    other.parent_id == Some(block.id) && !other.content.trim().is_empty()
                });
                if has_child || !block.content.trim_start().starts_with("###") {
                    existing_brief = true;
                }
            }
        }
    }
    let mut timeline = Vec::new();
    if let Some(depth) = timeline_heading_depth {
        let mut started = false;
        for block in blocks {
            if block.depth == depth && block.content.trim() == crate::project::TIMELINE_HEADING {
                started = true;
                continue;
            }
            if started {
                if block.depth <= depth {
                    break;
                }
                if let Some(date) = crate::project::timeline_entry_date(&block.content) {
                    timeline.push((date, block.content.clone()));
                }
            }
        }
    }
    (existing_brief, timeline)
}

fn build_fixed(context: &ProjectContext) -> FixedParts {
    let (existing_brief, existing_timeline) = existing_brief_and_timeline(context);
    let mut notes_text = String::from("PAGE NOTES\n");
    if context.digest.human_notes.is_empty() {
        notes_text.push_str("(no page notes)\n");
    } else {
        notes_text.push_str(&format_block_lines(&context.digest.human_notes));
    }
    let mut digest_text = String::from("CURRENT DIGEST\n");
    if !context.digest.exists {
        digest_text.push_str("(no digest yet)\n");
    } else if context.digest.blocks.is_empty() {
        digest_text.push_str("(empty digest)\n");
    } else {
        digest_text.push_str(&format_block_lines(&context.digest.blocks));
    }
    let mut tasks_text = String::from("OPEN TASKS\nAGENT TASKS\n");
    let mut agent_tasks = Vec::new();
    if context.agent_tasks.is_empty() {
        tasks_text.push_str("(no agent tasks)\n");
    } else {
        for (index, task) in context.agent_tasks.iter().enumerate() {
            let id = format!("t{}", index + 1);
            tasks_text.push_str(&format!("{id}: {}\n", task.text));
            agent_tasks.push(DigestAgentTask {
                source_id: id,
                block_id: task.block_id,
                text: task.text.clone(),
                source_day: task.source_day.clone(),
                done: task.marker == Some(Marker::Done),
            });
        }
    }
    tasks_text.push_str("HUMAN OPEN TASKS\n");
    if context.human_open_tasks.is_empty() {
        tasks_text.push_str("(no human open tasks)\n");
    } else {
        for task in &context.human_open_tasks {
            tasks_text.push_str(&format!("- {}\n", task.text));
        }
    }
    let notes_bytes = notes_text.len();
    let digest_bytes = digest_text.len();
    let tasks_bytes = tasks_text.len();
    let mut text = String::new();
    text.push_str(&notes_text);
    text.push_str(&digest_text);
    text.push_str(&tasks_text);
    let mut existing_task_keys = Vec::new();
    for task in &context.agent_tasks {
        if let Some(day) = task
            .source_day
            .clone()
            .or_else(|| crate::project::first_date_link(&task.text))
        {
            existing_task_keys.push((day, crate::project::normalized_task_text(&task.text)));
        }
    }
    FixedParts {
        text,
        notes_text,
        digest_text,
        tasks_text,
        notes_bytes,
        digest_bytes,
        tasks_bytes,
        agent_tasks,
        existing_brief,
        existing_timeline,
        existing_task_keys,
    }
}

fn raw_days(context: &ProjectContext) -> Vec<RawDay> {
    let mut by_day: BTreeMap<String, Vec<RawBlock>> = BTreeMap::new();
    for source in &context.sources {
        let entry = by_day.entry(source.day.clone()).or_default();
        for ancestor in &source.ancestors {
            entry.push(RawBlock {
                block_id: ancestor.id,
                content: format!("(around) {}", ancestor.content),
            });
        }
        entry.push(RawBlock {
            block_id: source.root.id,
            content: source.root.content.clone(),
        });
        for child in &source.children {
            entry.push(RawBlock {
                block_id: child.id,
                content: format!(
                    "{}{}",
                    "  ".repeat(child.depth.saturating_sub(source.root.depth) as usize),
                    child.content
                ),
            });
        }
    }
    by_day
        .into_iter()
        .map(|(date, blocks)| RawDay { date, blocks })
        .collect()
}

fn render_day(day: &RawDay, next_source_number: &mut usize) -> (DigestDay, String) {
    let mut citable = Vec::new();
    let mut assigned = Vec::new();
    for block in &day.blocks {
        *next_source_number += 1;
        let source_id = format!("b{}", *next_source_number);
        assigned.push(DigestBlock {
            source_id: source_id.clone(),
            block_id: block.block_id,
            day: day.date.clone(),
            content: block.content.clone(),
        });
        citable.push(CitableBlock {
            source_id,
            day: Some(day.date.clone()),
            page: None,
            content: block.content.clone(),
        });
    }
    let body = CitableScope {
        blocks: citable,
        truncated_input: TruncatedInput::default(),
    }
    .text();
    let chunk = format!("DAY {}\n{body}\n", day.date);
    (
        DigestDay {
            date: day.date.clone(),
            blocks: assigned,
        },
        chunk,
    )
}

#[allow(clippy::too_many_arguments)]
fn chunk_hash(
    page_id: i64,
    page_name: &str,
    full: bool,
    base_last: Option<&str>,
    through: &str,
    settings: &ProjectDigestSettings,
    fixed: &FixedParts,
    days: &[RawDay],
) -> String {
    let mut out = String::new();
    push_field(&mut out, SOURCE_HASH_VERSION);
    push_field(&mut out, &page_id.to_string());
    push_field(&mut out, page_name);
    push_field(&mut out, if full { "1" } else { "0" });
    push_opt(&mut out, base_last);
    push_field(&mut out, through);
    push_field(&mut out, &settings.budget_kib.to_string());
    push_field(&mut out, if settings.brief { "1" } else { "0" });
    push_field(&mut out, if settings.timeline { "1" } else { "0" });
    push_field(&mut out, if settings.tasks { "1" } else { "0" });
    push_field(&mut out, if settings.close_tasks { "1" } else { "0" });
    push_field(&mut out, &settings.max_tasks.to_string());
    push_field(&mut out, &fixed.notes_text);
    push_field(&mut out, &fixed.digest_text);
    push_field(&mut out, &fixed.tasks_text);
    push_field(&mut out, &days.len().to_string());
    for day in days {
        push_field(&mut out, &day.date);
        push_field(&mut out, &day.blocks.len().to_string());
        for block in &day.blocks {
            push_field(&mut out, &block.block_id.to_string());
            push_field(&mut out, &block.content);
        }
    }
    hash_text(&out)
}

fn day_range(dates: &[String]) -> String {
    match (dates.first(), dates.last()) {
        (Some(first), Some(last)) if first == last => first.clone(),
        (Some(first), Some(last)) => format!("{first}…{last}"),
        _ => String::new(),
    }
}

fn day_word(count: usize) -> &'static str {
    if count == 1 {
        "source day"
    } else {
        "source days"
    }
}

pub fn deferred_notice(dates: &[String]) -> Option<String> {
    if dates.is_empty() {
        return None;
    }
    let count = dates.len();
    let word = if count == 1 {
        "source day"
    } else {
        "source days"
    };
    Some(format!(
        "{count} {word} deferred to the next refresh: {}",
        day_range(dates)
    ))
}

impl ProjectDigestScope {
    /// Assemble a project's scope. Incremental runs send complete day groups oldest first until the
    /// next whole day would exceed the budget; full runs send all linked history or refuse.
    pub fn assemble(
        store: &Store,
        page_name: &str,
        full: bool,
        settings: &ProjectDigestSettings,
    ) -> Result<ProjectDigestAssembly> {
        let page = store
            .page_by_name(page_name)?
            .ok_or_else(|| Error::PageNotFound(page_name.to_string()))?;
        if page.kind != PageKind::Page {
            return Err(Error::InvalidConsolidation(
                "a project must be a named page, not a journal day".to_string(),
            ));
        }
        let context = store.project_context(page_name, None, full)?;
        let last_consolidated = context.digest.last_consolidated.clone();
        let digest_hash = store.digest_output_hash(page.id)?;
        let fixed = build_fixed(&context);
        let all_raw = raw_days(&context);
        let new_days = all_raw
            .iter()
            .filter(|day| {
                last_consolidated
                    .as_deref()
                    .is_none_or(|last| day.date.as_str() > last)
            })
            .count();

        if all_raw.is_empty() {
            let through = last_consolidated.clone().unwrap_or_default();
            let source_hash = chunk_hash(
                page.id,
                &page.name,
                full,
                last_consolidated.as_deref(),
                &through,
                settings,
                &fixed,
                &[],
            );
            let sentence = match &last_consolidated {
                Some(last) => format!("Nothing new since {last}; no provider call was made."),
                None => format!(
                    "Nothing new: no journal blocks link {} yet; no provider call was made.",
                    page.name
                ),
            };
            return Ok(ProjectDigestAssembly::NothingNew(NothingNew {
                page_id: page.id,
                page_name: page.name.clone(),
                last_consolidated,
                has_linked_sources: false,
                source_hash,
                sentence,
            }));
        }

        let budget_bytes = settings.budget_kib as usize * 1024;
        let fixed_bytes = fixed.text.len();
        if fixed_bytes > budget_bytes {
            let total = kib(fixed_bytes);
            let notes = kib(fixed.notes_bytes);
            let digest = kib(fixed.digest_bytes);
            let tasks = kib(fixed.tasks_bytes);
            let sentence = format!(
                "[[{}]] context alone is {total} KiB — {notes} KiB of page notes, {digest} KiB of current digest, {tasks} KiB of open tasks — over the {} KiB budget; nothing was sent. Raise Input budget under Project digest in Settings › AI or trim the page notes.",
                page.name, settings.budget_kib
            );
            let source_hash = chunk_hash(
                page.id,
                &page.name,
                full,
                last_consolidated.as_deref(),
                &last_consolidated.clone().unwrap_or_else(|| {
                    all_raw
                        .last()
                        .map(|day| day.date.clone())
                        .unwrap_or_default()
                }),
                settings,
                &fixed,
                &[],
            );
            return Ok(ProjectDigestAssembly::Refused(DigestRefusal {
                sentence,
                source_hash: Some(source_hash),
                budget_kib: settings.budget_kib,
            }));
        }

        // Render every source day once with its final b-id numbering. A kept prefix therefore keeps
        // exactly the ids and byte sizes it will actually send.
        let mut all_rendered: Vec<(DigestDay, String)> = Vec::new();
        let mut counter = 0usize;
        for day in &all_raw {
            all_rendered.push(render_day(day, &mut counter));
        }
        let all_sources_bytes: usize = all_rendered.iter().map(|(_, chunk)| 1 + chunk.len()).sum();
        let all_total_bytes = fixed_bytes + all_sources_bytes;
        if full && all_total_bytes > budget_bytes {
            let sentence = format!(
                "The full history is {} KiB — {} source days, {} KiB of linked journal sources, {} KiB of page notes, {} KiB of open tasks — over the {} KiB budget; nothing was sent. Raise Input budget under Project digest in Settings › AI or trim the page notes.",
                kib(all_total_bytes),
                all_raw.len(),
                kib(all_sources_bytes),
                kib(fixed.notes_bytes),
                kib(fixed.tasks_bytes),
                settings.budget_kib
            );
            let through = all_raw
                .last()
                .map(|day| day.date.clone())
                .unwrap_or_default();
            let hash = chunk_hash(
                page.id,
                &page.name,
                full,
                last_consolidated.as_deref(),
                &through,
                settings,
                &fixed,
                &all_raw,
            );
            return Ok(ProjectDigestAssembly::Refused(DigestRefusal {
                sentence,
                source_hash: Some(hash),
                budget_kib: settings.budget_kib,
            }));
        }

        let mut kept_count = 0usize;
        let mut kept_bytes = fixed_bytes;
        let mut first_refusal: Option<DigestRefusal> = None;
        if full {
            kept_count = all_raw.len();
        } else {
            for (index, day) in all_raw.iter().enumerate() {
                let (_, chunk) = &all_rendered[index];
                let added = 1 + chunk.len();
                if kept_bytes + added > budget_bytes {
                    if kept_count == 0 {
                        let sentence = format!(
                            "{} alone is {} KiB, plus {} KiB of page notes, current digest and open tasks — over the {} KiB budget; nothing was sent. Raise Input budget under Project digest in Settings › AI or trim the page notes.",
                            day.date,
                            kib(chunk.len()),
                            kib(fixed_bytes),
                            settings.budget_kib
                        );
                        let hash = chunk_hash(
                            page.id,
                            &page.name,
                            full,
                            last_consolidated.as_deref(),
                            &day.date,
                            settings,
                            &fixed,
                            &[],
                        );
                        first_refusal = Some(DigestRefusal {
                            sentence,
                            source_hash: Some(hash),
                            budget_kib: settings.budget_kib,
                        });
                    }
                    break;
                }
                kept_bytes += added;
                kept_count += 1;
            }
        }
        if let Some(refusal) = first_refusal {
            return Ok(ProjectDigestAssembly::Refused(refusal));
        }
        let deferred_indices: Vec<usize> = (kept_count..all_raw.len()).collect();
        let deferred_dates: Vec<String> = deferred_indices
            .iter()
            .map(|index| all_raw[*index].date.clone())
            .collect();
        let deferred_blocks: usize = deferred_indices
            .iter()
            .map(|index| all_raw[*index].blocks.len())
            .sum();
        let kept_raw: Vec<RawDay> = all_raw[..kept_count].to_vec();
        let days: Vec<DigestDay> = all_rendered[..kept_count]
            .iter()
            .map(|(day, _)| day.clone())
            .collect();
        let mut text = fixed.text.clone();
        let mut sources_bytes = 0usize;
        for (_, chunk) in &all_rendered[..kept_count] {
            text.push('\n');
            text.push_str(chunk);
            sources_bytes += 1 + chunk.len();
        }
        let total_bytes = text.len();
        let through = kept_raw
            .last()
            .map(|day| day.date.clone())
            .unwrap_or_else(|| all_raw[0].date.clone());
        let source_hash = chunk_hash(
            page.id,
            &page.name,
            full,
            last_consolidated.as_deref(),
            &through,
            settings,
            &fixed,
            &kept_raw,
        );
        Ok(ProjectDigestAssembly::Ready(ProjectDigestScope {
            page_id: page.id,
            page_name: page.name.clone(),
            full,
            last_consolidated,
            digest_hash,
            settings: settings.clone(),
            days,
            kept_dates: kept_raw.iter().map(|day| day.date.clone()).collect(),
            through,
            deferred_dates,
            deferred_blocks,
            truncated_input: TruncatedInput {
                blocks: deferred_blocks,
                days: deferred_indices.len(),
            },
            source_hash,
            text,
            fixed_bytes: fixed.text.len(),
            notes_bytes: fixed.notes_bytes,
            digest_bytes: fixed.digest_bytes,
            tasks_bytes: fixed.tasks_bytes,
            sources_bytes,
            total_bytes,
            total_source_days: all_raw.len(),
            new_days,
            agent_tasks: fixed.agent_tasks.clone(),
            existing_brief: fixed.existing_brief,
            existing_timeline: fixed.existing_timeline.clone(),
            existing_task_keys: fixed.existing_task_keys.clone(),
        }))
    }

    pub fn citation_sources(&self) -> BTreeMap<String, Option<String>> {
        let mut out = BTreeMap::new();
        for day in &self.days {
            for block in &day.blocks {
                out.insert(block.source_id.clone(), Some(day.date.clone()));
            }
        }
        out
    }

    pub fn source_days_count(&self) -> usize {
        self.kept_dates.len()
    }

    pub fn date_range(&self) -> String {
        day_range(&self.kept_dates)
    }

    pub fn deferred_sentence(&self) -> Option<String> {
        deferred_notice(&self.deferred_dates)
    }

    pub fn confirm_line(&self, host: &str, model: &str) -> String {
        let count = self.source_days_count();
        let range = self.date_range();
        if self.full {
            format!(
                "Sending {} in full: {count} {} ({range}); page notes, current digest and open tasks included; to {host} · {model}.",
                self.page_name,
                day_word(count)
            )
        } else {
            format!(
                "Sending {}: {count} {} ({range}); page notes, current digest and open tasks included; to {host} · {model}.",
                self.page_name,
                day_word(count)
            )
        }
    }

    pub fn full_confirm_warning(&self) -> String {
        let count = self.total_source_days;
        let range = match (self.days.first(), self.days.last()) {
            (Some(first), Some(last)) => day_range(&[first.date.clone(), last.date.clone()]),
            _ => self.date_range(),
        };
        let base = format!(
            "Full re-synthesis reads all {count} linked {} again ({range})",
            day_word(count)
        );
        if self.new_days > 0 {
            format!("{base}, not just the {} new ones.", self.new_days)
        } else {
            format!("{base}.")
        }
    }

    pub fn result_sentence(&self) -> String {
        let count = self.source_days_count();
        let range = self.date_range();
        if self.full {
            format!(
                "Drafted a full re-synthesis of {} from {count} {} ({range}).",
                self.page_name,
                day_word(count)
            )
        } else {
            format!(
                "Drafted a refresh of {} from {count} {} ({range}).",
                self.page_name,
                day_word(count)
            )
        }
    }

    pub fn empty_sentence(&self) -> String {
        let count = self.source_days_count();
        format!(
            "The model found nothing to consolidate from {count} {}.",
            day_word(count)
        )
    }
}

/// Hash the exact chunk a pending sheet was built from, using current content for the captured day
/// range. Sources on days after `through` are deliberately excluded.
pub fn recompute_chunk_hash(
    store: &Store,
    page_name: &str,
    full: bool,
    base_last: Option<&str>,
    through: &str,
    settings: &ProjectDigestSettings,
) -> Result<String> {
    let context = if full {
        store.project_context(page_name, None, true)?
    } else {
        store.project_context(page_name, base_last, false)?
    };
    let page = store
        .page_by_name(page_name)?
        .ok_or_else(|| Error::PageNotFound(page_name.to_string()))?;
    let fixed = build_fixed(&context);
    let all = raw_days(&context);
    let days: Vec<RawDay> = all
        .into_iter()
        .filter(|day| {
            day.date.as_str() <= through
                && (full || base_last.is_none_or(|base| day.date.as_str() > base))
        })
        .collect();
    Ok(chunk_hash(
        page.id, &page.name, full, base_last, through, settings, &fixed, &days,
    ))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DigestTarget {
    BriefCurrent(usize),
    BriefDecisions(usize),
    BriefOpen(usize),
    Timeline(usize),
    Task(usize),
    Close(usize),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DigestBriefItem {
    pub text: String,
    pub citations: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DigestTimelineItem {
    pub date: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DigestTaskItem {
    pub text: String,
    pub source_day: String,
    pub cited_days: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DigestCloseItem {
    pub block_id: i64,
    pub text: String,
    pub source_day: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectDigestProposal {
    pub brief_current: Vec<DigestBriefItem>,
    pub brief_decisions: Vec<DigestBriefItem>,
    pub brief_open: Vec<DigestBriefItem>,
    pub timeline: Vec<DigestTimelineItem>,
    pub tasks: Vec<DigestTaskItem>,
    pub closes: Vec<DigestCloseItem>,
    pub dropped: usize,
    pub capped_output: usize,
    pub truncated_input: TruncatedInput,
    pub raw: String,
}

impl ProjectDigestProposal {
    pub fn is_empty(&self) -> bool {
        self.brief_current.is_empty()
            && self.brief_decisions.is_empty()
            && self.brief_open.is_empty()
            && self.timeline.is_empty()
            && self.tasks.is_empty()
            && self.closes.is_empty()
    }

    pub fn has_brief(&self) -> bool {
        !self.brief_current.is_empty()
            || !self.brief_decisions.is_empty()
            || !self.brief_open.is_empty()
    }

    pub fn sheet_lines(&self) -> Vec<DigestSheetLine> {
        let mut lines: Vec<DigestSheetLine> = Vec::new();
        for (item_index, item) in self.brief_current.iter().enumerate() {
            let index = lines.len();
            lines.push(DigestSheetLine {
                index,
                depth: 0,
                text: item.text.clone(),
                badge: "Current state".to_string(),
                citations: item.citations.clone(),
                note: String::new(),
                target: DigestTarget::BriefCurrent(item_index),
            });
        }
        for (item_index, item) in self.brief_decisions.iter().enumerate() {
            let index = lines.len();
            lines.push(DigestSheetLine {
                index,
                depth: 0,
                text: item.text.clone(),
                badge: "Decisions".to_string(),
                citations: item.citations.clone(),
                note: String::new(),
                target: DigestTarget::BriefDecisions(item_index),
            });
        }
        for (item_index, item) in self.brief_open.iter().enumerate() {
            let index = lines.len();
            lines.push(DigestSheetLine {
                index,
                depth: 0,
                text: item.text.clone(),
                badge: "Open questions".to_string(),
                citations: item.citations.clone(),
                note: String::new(),
                target: DigestTarget::BriefOpen(item_index),
            });
        }
        let mut timeline: Vec<&DigestTimelineItem> = self.timeline.iter().collect();
        timeline.sort_by(|left, right| left.date.cmp(&right.date));
        for item in timeline {
            let item_index = self
                .timeline
                .iter()
                .position(|candidate| std::ptr::eq(candidate, item))
                .unwrap_or(0);
            let index = lines.len();
            lines.push(DigestSheetLine {
                index,
                depth: 0,
                text: item.text.clone(),
                badge: "Timeline".to_string(),
                citations: vec![item.date.clone()],
                note: String::new(),
                target: DigestTarget::Timeline(item_index),
            });
        }
        for (item_index, item) in self.tasks.iter().enumerate() {
            let index = lines.len();
            lines.push(DigestSheetLine {
                index,
                depth: 0,
                text: item.text.clone(),
                badge: "Tasks created".to_string(),
                citations: item.cited_days.clone(),
                note: format!("Source day {}", item.source_day),
                target: DigestTarget::Task(item_index),
            });
        }
        for (item_index, item) in self.closes.iter().enumerate() {
            let index = lines.len();
            lines.push(DigestSheetLine {
                index,
                depth: 0,
                text: item.text.clone(),
                badge: "Tasks to close".to_string(),
                citations: item.source_day.clone().into_iter().collect(),
                note: String::new(),
                target: DigestTarget::Close(item_index),
            });
        }
        lines
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DigestSheetLine {
    pub index: usize,
    pub depth: u32,
    pub text: String,
    pub badge: String,
    pub citations: Vec<String>,
    pub note: String,
    pub target: DigestTarget,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposalWire {
    brief_current: Vec<DigestBriefItem>,
    brief_decisions: Vec<DigestBriefItem>,
    brief_open: Vec<DigestBriefItem>,
    timeline: Vec<DigestTimelineItem>,
    tasks: Vec<DigestTaskItem>,
    closes: Vec<DigestCloseItem>,
    dropped: usize,
    capped_output: usize,
    truncated_blocks: usize,
    truncated_days: usize,
}

impl ProposalWire {
    fn from_proposal(proposal: &ProjectDigestProposal) -> ProposalWire {
        ProposalWire {
            brief_current: proposal.brief_current.clone(),
            brief_decisions: proposal.brief_decisions.clone(),
            brief_open: proposal.brief_open.clone(),
            timeline: proposal.timeline.clone(),
            tasks: proposal.tasks.clone(),
            closes: proposal.closes.clone(),
            dropped: proposal.dropped,
            capped_output: proposal.capped_output,
            truncated_blocks: proposal.truncated_input.blocks,
            truncated_days: proposal.truncated_input.days,
        }
    }

    fn into_proposal(self) -> ProjectDigestProposal {
        ProjectDigestProposal {
            brief_current: self.brief_current,
            brief_decisions: self.brief_decisions,
            brief_open: self.brief_open,
            timeline: self.timeline,
            tasks: self.tasks,
            closes: self.closes,
            dropped: self.dropped,
            capped_output: self.capped_output,
            truncated_input: TruncatedInput {
                blocks: self.truncated_blocks,
                days: self.truncated_days,
            },
            raw: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DigestPayload {
    pub kind: String,
    pub page_id: i64,
    pub page_name: String,
    pub full: bool,
    pub last_consolidated: Option<String>,
    pub digest_hash: Option<String>,
    pub source_hash: String,
    pub through: String,
    pub kept_dates: Vec<String>,
    pub settings: ProjectDigestSettings,
    pub sentence: String,
    pub deferred_dates: Vec<String>,
    pub deferred_blocks: usize,
    pub deferred_days: usize,
    pub total_days: usize,
    pub new_days: usize,
    pub existing_brief: bool,
    pub dropped: usize,
    pub capped_output: usize,
    pub raw: String,
    pub proposal: ProposalWire,
}

impl DigestPayload {
    pub fn from_result(
        scope: &ProjectDigestScope,
        proposal: &ProjectDigestProposal,
        sentence: &str,
    ) -> DigestPayload {
        DigestPayload {
            kind: if proposal.is_empty() {
                "empty"
            } else {
                "result"
            }
            .to_string(),
            page_id: scope.page_id,
            page_name: scope.page_name.clone(),
            full: scope.full,
            last_consolidated: scope.last_consolidated.clone(),
            digest_hash: scope.digest_hash.clone(),
            source_hash: scope.source_hash.clone(),
            through: scope.through.clone(),
            kept_dates: scope.kept_dates.clone(),
            settings: scope.settings.clone(),
            sentence: sentence.to_string(),
            deferred_dates: scope.deferred_dates.clone(),
            deferred_blocks: scope.deferred_blocks,
            deferred_days: scope.deferred_dates.len(),
            total_days: scope.total_source_days,
            new_days: scope.new_days,
            existing_brief: scope.existing_brief,
            dropped: proposal.dropped,
            capped_output: proposal.capped_output,
            raw: proposal.raw.clone(),
            proposal: ProposalWire::from_proposal(proposal),
        }
    }

    pub fn encode(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "null".to_string())
    }

    pub fn decode(payload: &str) -> Option<DigestPayload> {
        serde_json::from_str(payload).ok()
    }

    pub fn proposal(&self) -> ProjectDigestProposal {
        self.proposal.clone().into_proposal()
    }

    pub fn deferred_sentence(&self) -> Option<String> {
        deferred_notice(&self.deferred_dates)
    }
}

/// True when the base marker/hash changed or the recomputed hash of the captured chunk differs.
pub fn payload_is_stale(store: &Store, payload: &DigestPayload) -> bool {
    let Ok(page) = store.page(payload.page_id) else {
        return true;
    };
    if page.kind != PageKind::Page {
        return true;
    }
    let Ok((current_last, current_hash)) = store.digest_base(page.id) else {
        return true;
    };
    if current_last != payload.last_consolidated || current_hash != payload.digest_hash {
        return true;
    }
    let Ok(current_chunk) = recompute_chunk_hash(
        store,
        &page.name,
        payload.full,
        payload.last_consolidated.as_deref(),
        &payload.through,
        &payload.settings,
    ) else {
        return true;
    };
    current_chunk != payload.source_hash
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DigestReplaceWarning {
    pub hand_edited: bool,
}

impl DigestReplaceWarning {
    pub fn sentence(&self, page_name: &str) -> String {
        if self.hand_edited {
            format!(
                "The existing digest on {page_name} was edited by hand; accepting replaces the brief and any timeline entry for the same day, losing those edits."
            )
        } else {
            format!(
                "The existing digest on {page_name} predates the run history, so I can't tell whether it was edited; accepting may replace changes."
            )
        }
    }
}

/// The latest accepted project_digest row for a page, by subject id, regardless of through date.
pub fn latest_accepted_for_project(
    rows: &[super::persistence::RunLogRow],
    page_id: i64,
) -> Option<&super::persistence::RunLogRow> {
    rows.iter()
        .filter(|row| {
            row.feature == FEATURE_ID
                && row.subject_id == Some(page_id)
                && row.accepted_at.is_some()
        })
        .max_by_key(|row| {
            row.accepted_at
                .as_deref()
                .and_then(|text| chrono::DateTime::parse_from_rfc3339(text).ok())
                .map(|when| when.with_timezone(&chrono::Utc))
                .unwrap_or(chrono::DateTime::<chrono::Utc>::MIN_UTC)
        })
}

/// The hand-edit (or unknown-hash) warning when accepting would write brief or timeline content.
/// `None` means no warning: new digest, untouched since its accepted hash, or a task/close-only write.
pub fn replacement_warning(
    store: &Store,
    page_id: i64,
    page_name: &str,
    writes_brief_or_timeline: bool,
    existing_brief: bool,
    existing_timeline: &[(String, String)],
) -> Result<Option<DigestReplaceWarning>> {
    if !writes_brief_or_timeline {
        return Ok(None);
    }
    let Some(current_hash) = store.digest_output_hash(page_id)? else {
        return Ok(None);
    };
    let _ = (existing_brief, existing_timeline);
    let rows = store.ai_run_log()?;
    let Some(row) = latest_accepted_for_project(&rows, page_id) else {
        return Ok(Some(DigestReplaceWarning { hand_edited: false }));
    };
    let Some(recorded) = row.output_hash.as_deref() else {
        return Ok(Some(DigestReplaceWarning { hand_edited: false }));
    };
    let _ = page_name;
    if current_hash == recorded {
        Ok(None)
    } else {
        Ok(Some(DigestReplaceWarning { hand_edited: true }))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DigestParseError {
    #[error("the reply is not a JSON object: {0}")]
    NotJson(String),
    #[error("the {0} section is not an array")]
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

fn array_value<'a>(
    object: &'a serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> std::result::Result<&'a [serde_json::Value], DigestParseError> {
    match object.get(key) {
        None | Some(serde_json::Value::Null) => Ok(&[]),
        Some(serde_json::Value::Array(items)) => Ok(items.as_slice()),
        Some(_) => Err(DigestParseError::SectionNotArray(key.to_string())),
    }
}

fn validate_brief_items(
    raw: &[serde_json::Value],
    sent: &BTreeMap<String, Option<String>>,
    dropped: &mut usize,
) -> Vec<DigestBriefItem> {
    let mut out = Vec::new();
    for item in raw {
        let Some(object) = item.as_object() else {
            *dropped += 1;
            continue;
        };
        let text = object
            .get("text")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .trim();
        if text.is_empty() {
            *dropped += 1;
            continue;
        }
        let Some(raw_citations) = object
            .get("citations")
            .and_then(serde_json::Value::as_array)
        else {
            *dropped += 1;
            continue;
        };
        let mut ids = Vec::new();
        let mut valid = true;
        for citation in raw_citations {
            let Some(id) = citation.as_str() else {
                valid = false;
                break;
            };
            ids.push(id.to_string());
        }
        if !valid {
            *dropped += 1;
            continue;
        }
        match resolve_citations(&ids, sent) {
            Ok(resolved) => out.push(DigestBriefItem {
                text: text.to_string(),
                citations: resolved.days,
            }),
            Err(CitationError::Missing | CitationError::Unknown) => *dropped += 1,
        }
    }
    out
}

pub fn validate_reply(
    body: &str,
    scope: &ProjectDigestScope,
    settings: &ProjectDigestSettings,
) -> std::result::Result<ProjectDigestProposal, DigestParseError> {
    let slice =
        json_object(body).ok_or_else(|| DigestParseError::NotJson("no JSON object".to_string()))?;
    let value: serde_json::Value = serde_json::from_str(slice)
        .map_err(|error| DigestParseError::NotJson(error.to_string()))?;
    let object = value
        .as_object()
        .ok_or_else(|| DigestParseError::NotJson("the root is not an object".to_string()))?;
    let sent = scope.citation_sources();
    let mut dropped = 0usize;
    let mut capped_output = 0usize;

    let (brief_current, brief_decisions, brief_open) = if settings.brief {
        let brief = match object.get("brief") {
            None | Some(serde_json::Value::Null) => None,
            Some(serde_json::Value::Object(map)) => Some(map),
            Some(_) => {
                return Err(DigestParseError::SectionNotArray("brief".to_string()));
            }
        };
        if let Some(brief) = brief {
            (
                validate_brief_items(array_value(brief, "current_state")?, &sent, &mut dropped),
                validate_brief_items(array_value(brief, "decisions")?, &sent, &mut dropped),
                validate_brief_items(array_value(brief, "open_questions")?, &sent, &mut dropped),
            )
        } else {
            (Vec::new(), Vec::new(), Vec::new())
        }
    } else {
        (Vec::new(), Vec::new(), Vec::new())
    };

    let mut timeline: Vec<DigestTimelineItem> = Vec::new();
    if settings.timeline {
        for item in array_value(object, "timeline")? {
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
            let Some(raw_citations) = item.get("citations").and_then(serde_json::Value::as_array)
            else {
                dropped += 1;
                continue;
            };
            let mut ids = Vec::new();
            let mut valid = true;
            for citation in raw_citations {
                let Some(id) = citation.as_str() else {
                    valid = false;
                    break;
                };
                ids.push(id.to_string());
            }
            if !valid {
                dropped += 1;
                continue;
            }
            let resolved = match resolve_citations(&ids, &sent) {
                Ok(resolved) => resolved,
                Err(CitationError::Missing | CitationError::Unknown) => {
                    dropped += 1;
                    continue;
                }
            };
            if resolved.days.len() != 1 {
                dropped += 1;
                continue;
            }
            let date = resolved.days[0].clone();
            let formatted = crate::project::format_timeline_entry(&date, text);
            if scope
                .existing_timeline
                .iter()
                .any(|(existing_date, existing_content)| {
                    existing_date == &date && existing_content == &formatted
                })
            {
                continue;
            }
            if let Some(existing) = timeline.iter_mut().find(|entry| entry.date == date) {
                existing.text = text.to_string();
            } else {
                timeline.push(DigestTimelineItem {
                    date,
                    text: text.to_string(),
                });
            }
        }
        timeline.sort_by(|left, right| left.date.cmp(&right.date));
    }

    let mut tasks: Vec<DigestTaskItem> = Vec::new();
    if settings.tasks {
        let existing: HashSet<(String, String)> =
            scope.existing_task_keys.iter().cloned().collect();
        let mut seen = existing;
        let mut validated = Vec::new();
        for item in array_value(object, "tasks")? {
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
            let Some(raw_citations) = item.get("citations").and_then(serde_json::Value::as_array)
            else {
                dropped += 1;
                continue;
            };
            let mut ids = Vec::new();
            let mut valid = true;
            for citation in raw_citations {
                let Some(id) = citation.as_str() else {
                    valid = false;
                    break;
                };
                ids.push(id.to_string());
            }
            if !valid {
                dropped += 1;
                continue;
            }
            let resolved = match resolve_citations(&ids, &sent) {
                Ok(resolved) => resolved,
                Err(CitationError::Missing | CitationError::Unknown) => {
                    dropped += 1;
                    continue;
                }
            };
            let Some(source_day) = resolved.days.iter().max().cloned() else {
                dropped += 1;
                continue;
            };
            let key = (
                source_day.clone(),
                crate::project::normalized_task_text(text),
            );
            if !seen.insert(key) {
                continue;
            }
            let mut cited_days = resolved.days;
            cited_days.sort();
            cited_days.dedup();
            validated.push(DigestTaskItem {
                text: text.to_string(),
                source_day,
                cited_days,
            });
        }
        tasks = apply_output_cap(validated, settings.max_tasks, &mut capped_output);
    }

    let mut closes: Vec<DigestCloseItem> = Vec::new();
    if settings.close_tasks {
        let by_id: BTreeMap<&str, &DigestAgentTask> = scope
            .agent_tasks
            .iter()
            .map(|task| (task.source_id.as_str(), task))
            .collect();
        let mut seen = HashSet::new();
        for item in array_value(object, "close_tasks")? {
            let Some(id) = item
                .as_object()
                .and_then(|object| object.get("id"))
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
            else {
                dropped += 1;
                continue;
            };
            let Some(task) = by_id.get(id) else {
                dropped += 1;
                continue;
            };
            if task.done || !seen.insert(task.block_id) {
                continue;
            }
            closes.push(DigestCloseItem {
                block_id: task.block_id,
                text: task_display_text(&task.text),
                source_day: task.source_day.clone(),
            });
        }
    }

    Ok(ProjectDigestProposal {
        brief_current,
        brief_decisions,
        brief_open,
        timeline,
        tasks,
        closes,
        dropped,
        capped_output,
        truncated_input: scope.truncated_input,
        raw: truncate_at(body, MAX_RAW_BYTES).to_string(),
    })
}

/// Build the `ConsolidationRequest` for an accepted selection. Indices are sheet line indices.
#[allow(clippy::too_many_arguments)]
pub fn build_request(
    page_name: &str,
    through: &str,
    proposal: &ProjectDigestProposal,
    accepted: &BTreeSet<usize>,
    clear_brief: bool,
    expected_base: Option<ExpectedBase>,
) -> ConsolidationRequest {
    let lines = proposal.sheet_lines();
    let mut current = Vec::new();
    let mut decisions = Vec::new();
    let mut open = Vec::new();
    let mut timeline = Vec::new();
    let mut tasks = Vec::new();
    let mut updates = Vec::new();
    for line in &lines {
        if !accepted.contains(&line.index) {
            continue;
        }
        match line.target {
            DigestTarget::BriefCurrent(index) => {
                let item = &proposal.brief_current[index];
                current.push(BriefItem {
                    text: item.text.clone(),
                    sources: item.citations.clone(),
                });
            }
            DigestTarget::BriefDecisions(index) => {
                let item = &proposal.brief_decisions[index];
                decisions.push(BriefItem {
                    text: item.text.clone(),
                    sources: item.citations.clone(),
                });
            }
            DigestTarget::BriefOpen(index) => {
                let item = &proposal.brief_open[index];
                open.push(BriefItem {
                    text: item.text.clone(),
                    sources: item.citations.clone(),
                });
            }
            DigestTarget::Timeline(index) => {
                let item = &proposal.timeline[index];
                timeline.push(TimelineEntry {
                    date: item.date.clone(),
                    text: item.text.clone(),
                });
            }
            DigestTarget::Task(index) => {
                let item = &proposal.tasks[index];
                tasks.push(TaskToCreate {
                    text: item.text.clone(),
                    source_day: item.source_day.clone(),
                });
            }
            DigestTarget::Close(index) => {
                let item = &proposal.closes[index];
                updates.push(TaskUpdate {
                    block_id: item.block_id,
                    marker: Marker::Done,
                });
            }
        }
    }
    ConsolidationRequest {
        page: page_name.to_string(),
        through: through.to_string(),
        brief: Brief {
            current_state: current,
            decisions,
            open_questions: open,
        },
        timeline_entries: timeline,
        tasks_to_create: tasks,
        task_updates: updates,
        clear_brief,
        expected_base,
    }
}

pub struct WrittenDigest {
    pub result: ConsolidationResult,
    pub output_hash: Option<String>,
}

/// Apply the accepted selection through core's shared consolidation path.
#[allow(clippy::too_many_arguments)]
pub fn apply_accepted(
    store: &mut Store,
    page_id: i64,
    page_name: &str,
    through: &str,
    proposal: &ProjectDigestProposal,
    accepted: &BTreeSet<usize>,
    clear_brief: bool,
    expected_base: Option<ExpectedBase>,
) -> Result<WrittenDigest> {
    let request = build_request(
        page_name,
        through,
        proposal,
        accepted,
        clear_brief,
        expected_base,
    );
    let result = store.apply_consolidation(&request)?;
    let output_hash = store.digest_output_hash(page_id)?;
    Ok(WrittenDigest {
        result,
        output_hash,
    })
}

pub fn is_complete(
    proposal: &ProjectDigestProposal,
    accepted_count: usize,
    deferred_days: usize,
) -> bool {
    deferred_days == 0
        && proposal.dropped == 0
        && proposal.capped_output == 0
        && proposal.truncated_input.blocks == 0
        && accepted_count == proposal.sheet_lines().len()
}

/// Format the per-project history line for the AI sub-view from the run log.
pub fn history_line(rows: &[super::persistence::RunLogRow], page_id: i64) -> String {
    let Some(row) = rows
        .iter()
        .filter(|row| row.feature == FEATURE_ID && row.subject_id == Some(page_id))
        .max_by_key(|row| (row.started_at.clone(), row.id))
    else {
        return "No refreshes yet.".to_string();
    };
    let date = chrono::DateTime::parse_from_rfc3339(&row.started_at)
        .ok()
        .map(|when| {
            when.with_timezone(&chrono::Local)
                .format("%Y-%m-%d")
                .to_string()
        })
        .unwrap_or_else(|| {
            row.started_at
                .get(..10)
                .unwrap_or(row.started_at.as_str())
                .to_string()
        });
    let detail = match row.outcome {
        super::persistence::RunOutcome::Success => row.sentence.clone(),
        super::persistence::RunOutcome::Empty => row.sentence.clone(),
        super::persistence::RunOutcome::Refused => {
            if row.sentence.starts_with("refused") {
                row.sentence.clone()
            } else {
                format!("refused, {}", row.sentence)
            }
        }
        super::persistence::RunOutcome::Failure => "failed".to_string(),
        super::persistence::RunOutcome::Expired | super::persistence::RunOutcome::Purged => {
            row.sentence.clone()
        }
    };
    format!("Last refresh {date}: {detail}")
}

/// Build the success run-log detail stored in `sentence`.
pub fn applied_detail(
    through: &str,
    tasks_created: usize,
    tasks_closed: usize,
    deferred_days: usize,
) -> String {
    let task_word = |count: usize| if count == 1 { "task" } else { "tasks" };
    let mut out = format!(
        "applied, through {through}, {tasks_created} {} created",
        task_word(tasks_created)
    );
    if tasks_closed > 0 {
        out.push_str(&format!(
            ", {tasks_closed} {} closed",
            task_word(tasks_closed)
        ));
    }
    if deferred_days > 0 {
        let day_word = if deferred_days == 1 {
            "source day"
        } else {
            "source days"
        };
        out.push_str(&format!("; {deferred_days} {day_word} deferred"));
    }
    out
}

pub fn nothing_new_detail(last_consolidated: Option<&str>, page_name: &str) -> String {
    match last_consolidated {
        Some(last) => format!("nothing new since {last}"),
        None => format!("nothing new: no journal blocks link {page_name} yet"),
    }
}

pub fn empty_detail(source_days: usize) -> String {
    format!(
        "nothing to consolidate from {source_days} {}",
        if source_days == 1 {
            "source day"
        } else {
            "source days"
        }
    )
}

pub fn advance_detail(through: &str) -> String {
    format!("marked consolidated through {through}")
}

pub fn refused_detail(sentence: &str) -> String {
    if sentence.contains("more than one") {
        "refused, duplicate digest sections".to_string()
    } else if sentence.contains("KiB budget") || sentence.contains("budget; nothing was sent") {
        "refused, over budget".to_string()
    } else {
        "refused".to_string()
    }
}

/// Find the first date day in a scope; used by the Qt layer for the result range.
pub fn date_range(scope: &ProjectDigestScope) -> String {
    scope.date_range()
}
