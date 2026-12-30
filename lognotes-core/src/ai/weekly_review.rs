//! Weekly review: ISO week selection, the week scope (full days, fresh day closes, open agenda and
//! known page names), the deterministic input budget, validated project reply, the written root on
//! the fixed `Weekly review` page, replacement warnings and the optional manager update draft.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use chrono::{Datelike, Duration, NaiveDate, Weekday};
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use super::day_close::Home as WeeklyHome;
use super::day_close::{DayCloseScope, Home};
use super::persistence::hash_text;
use super::registry::feature_by_id;
use super::request::build_request;
use super::schedule::latest_accepted;
use super::settings::{FeatureSettings, Language, load_feature};
use super::validation::{
    CitableBlock, CitableScope, CitationError, TruncatedInput, apply_output_cap, resolve_citations,
};
use super::{ChatRequest, MAX_RAW_BYTES, truncate_at};
use crate::ai::composite::{CompositeOp, PageRef};
use crate::markdown::{LinkKind, scan};
use crate::model::{AgendaRow, BlockRow, Marker, NewBlock, PageKind};
use crate::store::Store;
use crate::{Error, Result};

pub const FEATURE_ID: &str = "weekly_review";
pub const PAGE_NAME: &str = "Weekly review";
pub const PARTIAL_UNCHECKED_NOTICE: &str =
    "This review will be partial; unchecked lines are not written.";
pub const REPLACE_CONFIRM_LABEL: &str = "Replace the review";
pub const SOURCE_HASH_VERSION: &str = "weekly_review_source_v2";
pub const OUTPUT_HASH_VERSION: &str = "weekly_review_output_v1";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeekSetting {
    Current,
    LastComplete,
}

impl WeekSetting {
    pub fn as_str(self) -> &'static str {
        match self {
            WeekSetting::Current => "current",
            WeekSetting::LastComplete => "last_complete",
        }
    }

    pub fn parse(raw: Option<&str>) -> WeekSetting {
        match raw {
            Some("last_complete") => WeekSetting::LastComplete,
            _ => WeekSetting::Current,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DraftTone {
    Plain,
    Formal,
    Brief,
}

impl DraftTone {
    pub fn as_str(self) -> &'static str {
        match self {
            DraftTone::Plain => "plain",
            DraftTone::Formal => "formal",
            DraftTone::Brief => "brief",
        }
    }

    pub fn parse(raw: Option<&str>) -> DraftTone {
        match raw {
            Some("formal") => DraftTone::Formal,
            Some("brief") => DraftTone::Brief,
            _ => DraftTone::Plain,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            DraftTone::Plain => "plain",
            DraftTone::Formal => "formal",
            DraftTone::Brief => "brief",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeeklyReviewSettings {
    pub week: WeekSetting,
    pub budget_kib: u32,
    pub max_pages: usize,
    pub progress: bool,
    pub achievements: bool,
    pub recurring_blockers: bool,
    pub open_commitments: bool,
    pub next_week: bool,
    pub draft_button: bool,
    pub draft_tone: DraftTone,
    pub max_items: usize,
}

impl Default for WeeklyReviewSettings {
    fn default() -> Self {
        WeeklyReviewSettings {
            week: WeekSetting::Current,
            budget_kib: 64,
            max_pages: 300,
            progress: true,
            achievements: true,
            recurring_blockers: true,
            open_commitments: true,
            next_week: true,
            draft_button: false,
            draft_tone: DraftTone::Plain,
            max_items: 7,
        }
    }
}

impl WeeklyReviewSettings {
    pub fn from_feature_settings(settings: &FeatureSettings) -> WeeklyReviewSettings {
        let defaults = WeeklyReviewSettings::default();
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
        WeeklyReviewSettings {
            week: WeekSetting::parse(
                settings
                    .values
                    .get("week")
                    .and_then(serde_json::Value::as_str),
            ),
            budget_kib: number_of("budget_kib", u64::from(defaults.budget_kib)) as u32,
            max_pages: number_of("max_pages", defaults.max_pages as u64) as usize,
            progress: bool_of("progress", defaults.progress),
            achievements: bool_of("achievements", defaults.achievements),
            recurring_blockers: bool_of("recurring_blockers", defaults.recurring_blockers),
            open_commitments: bool_of("open_commitments", defaults.open_commitments),
            next_week: bool_of("next_week", defaults.next_week),
            draft_button: bool_of("draft_button", defaults.draft_button),
            draft_tone: DraftTone::parse(
                settings
                    .values
                    .get("draft_tone")
                    .and_then(serde_json::Value::as_str),
            ),
            max_items: number_of("max_items", defaults.max_items as u64) as usize,
        }
    }

    pub fn from_store(store: &Store) -> Result<WeeklyReviewSettings> {
        let feature = feature_by_id(FEATURE_ID)
            .ok_or_else(|| Error::BadTree("weekly_review is not in the registry".to_string()))?;
        let settings = load_feature(store, &feature)?;
        Ok(WeeklyReviewSettings::from_feature_settings(&settings))
    }

    pub fn flat_section_enabled(&self, section: FlatSection) -> bool {
        match section {
            FlatSection::Achievements => self.achievements,
            FlatSection::RecurringBlockers => self.recurring_blockers,
            FlatSection::OpenCommitments => self.open_commitments,
            FlatSection::NextWeek => self.next_week,
        }
    }

    pub fn all_sections_enabled(&self) -> bool {
        self.progress
            && self.achievements
            && self.recurring_blockers
            && self.open_commitments
            && self.next_week
    }
}

/// An ISO week, Monday through Sunday, labelled with the ISO week-year (`%G-W%V`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeekRange {
    pub start: NaiveDate,
    pub end: NaiveDate,
    pub label: String,
}

impl WeekRange {
    pub fn from_date(date: NaiveDate) -> WeekRange {
        let offset = i64::from(date.weekday().num_days_from_monday());
        let start = date - Duration::days(offset);
        let end = start + Duration::days(6);
        WeekRange {
            start,
            end,
            label: iso_week_label(date),
        }
    }

    pub fn start_string(&self) -> String {
        self.start.format("%Y-%m-%d").to_string()
    }

    pub fn end_string(&self) -> String {
        self.end.format("%Y-%m-%d").to_string()
    }

    pub fn anchor_string(&self, today: NaiveDate) -> String {
        std::cmp::min(today, self.end)
            .format("%Y-%m-%d")
            .to_string()
    }
}

pub fn iso_week_label(date: NaiveDate) -> String {
    let week = date.iso_week();
    format!("{}-W{:02}", week.year(), week.week())
}

pub fn parse_week_label(label: &str) -> Option<WeekRange> {
    let (year, week) = label.split_once("-W")?;
    let year = year.parse::<i32>().ok()?;
    let week = week.parse::<u32>().ok()?;
    let monday = NaiveDate::from_isoywd_opt(year, week, Weekday::Mon)?;
    let range = WeekRange::from_date(monday);
    (range.label == label).then_some(range)
}

pub fn current_week(today: NaiveDate) -> WeekRange {
    WeekRange::from_date(today)
}

pub fn last_complete_week(today: NaiveDate) -> WeekRange {
    WeekRange::from_date(today - Duration::days(7))
}

pub fn week_for_setting(today: NaiveDate, setting: WeekSetting) -> WeekRange {
    match setting {
        WeekSetting::Current => current_week(today),
        WeekSetting::LastComplete => last_complete_week(today),
    }
}

/// Whether the current ISO week already has any human journal entry.
pub fn current_week_has_entries(store: &Store, today: NaiveDate) -> Result<bool> {
    let week = current_week(today);
    let generated = store.generated_block_ids()?;
    for page in store.journal_pages()? {
        let Some(date) = page
            .journal_date
            .as_deref()
            .and_then(|text| NaiveDate::parse_from_str(text, "%Y-%m-%d").ok())
        else {
            continue;
        };
        if date < week.start || date > week.end {
            continue;
        }
        for block in store.page_blocks_all(page.id)? {
            if !generated.contains(&block.id) && !block.content.trim().is_empty() {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// The week a manual sheet starts on: the setting wins, except on a Monday whose current week has
/// no entries yet, where the sheet pre-selects last complete week. This is presentation only and
/// never writes the setting.
pub fn default_manual_week(
    store: &Store,
    today: NaiveDate,
    setting: WeekSetting,
) -> Result<WeekRange> {
    if today.weekday() == Weekday::Mon
        && setting == WeekSetting::Current
        && !current_week_has_entries(store, today)?
    {
        return Ok(last_complete_week(today));
    }
    Ok(week_for_setting(today, setting))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeeklySourceKind {
    DayBlock,
    CloseLine,
    AgendaRow,
}

impl WeeklySourceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            WeeklySourceKind::DayBlock => "day_block",
            WeeklySourceKind::CloseLine => "close_line",
            WeeklySourceKind::AgendaRow => "agenda_row",
        }
    }
}

/// One citable source sent to the model: a journal block of a full day, a line of a substituted
/// day close, or an open agenda row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeeklySource {
    pub kind: WeeklySourceKind,
    pub block_id: i64,
    pub parent_id: Option<i64>,
    pub depth: u32,
    pub marker: Option<Marker>,
    pub scheduled_date: Option<String>,
    pub home: Home,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeekDay {
    pub date: String,
    pub substituted: bool,
    pub sources: Vec<WeeklySource>,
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

fn home_fields(out: &mut String, home: &Home) {
    match home {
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

fn push_source(out: &mut String, source: &WeeklySource) {
    push_field(out, source.kind.as_str());
    push_field(out, &source.block_id.to_string());
    match source.parent_id {
        Some(parent) => {
            push_field(out, "1");
            push_field(out, &parent.to_string());
        }
        None => push_field(out, "0"),
    }
    push_field(out, &source.depth.to_string());
    push_opt(out, source.marker.map(Marker::label));
    push_opt(out, source.scheduled_date.as_deref());
    home_fields(out, &source.home);
    push_field(out, &source.content);
}

/// Canonical hash of the scope actually sent: the week range, the agenda anchor, the sorted
/// selected page names, each kept day in order with its full blocks or close lines, and the deduped
/// agenda rows. Every variable part of the sent user message is covered. An empty scope has no
/// sent message, so its hash anchors at the week end instead of the moving `today` anchor.
pub fn source_hash(
    week: &WeekRange,
    anchor: &str,
    page_names: &[String],
    days: &[WeekDay],
    agenda: &[WeeklySource],
) -> String {
    let mut out = String::new();
    push_field(&mut out, SOURCE_HASH_VERSION);
    push_field(&mut out, &week.label);
    push_field(&mut out, &week.start_string());
    let week_end = week.end_string();
    push_field(&mut out, &week_end);
    if days.is_empty() && agenda.is_empty() {
        push_field(&mut out, &week_end);
    } else {
        push_field(&mut out, anchor);
    }
    push_field(&mut out, &page_names.len().to_string());
    for name in page_names {
        push_field(&mut out, name);
    }
    push_field(&mut out, &days.len().to_string());
    for day in days {
        push_field(&mut out, &day.date);
        push_field(&mut out, if day.substituted { "1" } else { "0" });
        push_field(&mut out, &day.sources.len().to_string());
        for source in &day.sources {
            push_source(&mut out, source);
        }
    }
    push_field(&mut out, &agenda.len().to_string());
    for source in agenda {
        push_source(&mut out, source);
    }
    hash_text(&out)
}

fn depth_of_agenda_row(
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

fn close_line_sources(store: &Store, root_id: i64, date: &str) -> Result<Vec<WeeklySource>> {
    let page = store.page_of_block(root_id)?;
    let blocks = store.page_blocks_all(page.id)?;
    let Some(position) = blocks.iter().position(|block| block.id == root_id) else {
        return Ok(Vec::new());
    };
    let root_depth = blocks[position].depth;
    let mut sources = Vec::new();
    for block in &blocks[position + 1..] {
        if block.depth <= root_depth {
            break;
        }
        if block.depth <= root_depth + 1 || block.content.trim().is_empty() {
            continue;
        }
        sources.push(WeeklySource {
            kind: WeeklySourceKind::CloseLine,
            block_id: block.id,
            parent_id: block.parent_id,
            depth: block.depth,
            marker: block.marker,
            scheduled_date: block.scheduled_date.clone(),
            home: Home::Journal(date.to_string()),
            content: block.content.clone(),
        });
    }
    Ok(sources)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageNameSelection {
    pub selected: Vec<String>,
    pub total: usize,
    pub omitted: usize,
}

/// Select up to `max_pages` known page names in three tiers: pages linked from sent sources
/// (most-linked first), pages holding sent agenda rows, then the most recently updated remaining
/// named pages. Ties break by `name_key`; the selected names are finally sorted.
pub fn select_page_names(
    store: &Store,
    sent_sources: &[WeeklySource],
    agenda: &[WeeklySource],
    max_pages: usize,
) -> Result<PageNameSelection> {
    let catalog = store.page_catalog()?;
    let mut candidates: Vec<(String, String, String)> = catalog
        .into_iter()
        .filter(|entry| {
            entry.page.kind == PageKind::Page
                && !entry.is_board
                && entry.page.name_key != PAGE_NAME.to_lowercase()
        })
        .map(|entry| (entry.page.name_key, entry.page.name, entry.updated_at))
        .collect();
    candidates.sort_by(|left, right| left.0.cmp(&right.0));
    let index_by_key: HashMap<&str, usize> = candidates
        .iter()
        .enumerate()
        .map(|(index, (key, _, _))| (key.as_str(), index))
        .collect();
    let total = candidates.len();
    let mut link_counts = vec![0usize; total];
    for source in sent_sources.iter().chain(agenda.iter()) {
        let mut seen_here: HashSet<usize> = HashSet::new();
        for link in scan(&source.content).links {
            if link.kind == LinkKind::Url {
                continue;
            }
            let key = link.target.trim().to_lowercase();
            if let Some(index) = index_by_key.get(key.as_str())
                && seen_here.insert(*index)
            {
                link_counts[*index] += 1;
            }
        }
    }
    let mut agenda_pages: HashSet<usize> = HashSet::new();
    for source in agenda {
        if let Home::Page(name) = &source.home {
            let key = name.trim().to_lowercase();
            if let Some(index) = index_by_key.get(key.as_str()) {
                agenda_pages.insert(*index);
            }
        }
    }
    let mut selected_indices: Vec<usize> = Vec::new();
    let mut used = vec![false; total];
    let mut tier1: Vec<usize> = (0..total).filter(|index| link_counts[*index] > 0).collect();
    tier1.sort_by(|left, right| {
        link_counts[*right]
            .cmp(&link_counts[*left])
            .then(candidates[*left].0.cmp(&candidates[*right].0))
    });
    for index in tier1 {
        if selected_indices.len() >= max_pages {
            break;
        }
        used[index] = true;
        selected_indices.push(index);
    }
    let mut tier2: Vec<usize> = (0..total)
        .filter(|index| !used[*index] && agenda_pages.contains(index))
        .collect();
    tier2.sort_by(|left, right| candidates[*left].0.cmp(&candidates[*right].0));
    for index in tier2 {
        if selected_indices.len() >= max_pages {
            break;
        }
        used[index] = true;
        selected_indices.push(index);
    }
    let mut tier3: Vec<usize> = (0..total).filter(|index| !used[*index]).collect();
    tier3.sort_by(|left, right| {
        candidates[*right]
            .2
            .cmp(&candidates[*left].2)
            .then(candidates[*left].0.cmp(&candidates[*right].0))
    });
    for index in tier3 {
        if selected_indices.len() >= max_pages {
            break;
        }
        selected_indices.push(index);
    }
    let mut selected: Vec<(String, String)> = selected_indices
        .iter()
        .map(|index| (candidates[*index].0.clone(), candidates[*index].1.clone()))
        .collect();
    selected.sort_by(|left, right| left.0.cmp(&right.0));
    let selected: Vec<String> = selected.into_iter().map(|(_, name)| name).collect();
    let omitted = total.saturating_sub(selected.len());
    Ok(PageNameSelection {
        selected,
        total,
        omitted,
    })
}

struct Composition {
    days: Vec<WeekDay>,
    agenda: Vec<WeeklySource>,
    page_names: Vec<String>,
    page_names_total: usize,
    page_names_omitted: usize,
    source_hash: String,
    text: String,
    days_bytes: usize,
    agenda_bytes: usize,
    page_names_bytes: usize,
    fixed_bytes: usize,
    total_bytes: usize,
}

fn compose(
    store: &Store,
    week: &WeekRange,
    anchor: &str,
    all_days: &[WeekDay],
    kept: &[usize],
    all_agenda: &[WeeklySource],
    max_pages: usize,
) -> Result<Composition> {
    let days: Vec<WeekDay> = kept.iter().map(|index| all_days[*index].clone()).collect();
    let mut full_ids: HashSet<i64> = HashSet::new();
    for day in &days {
        if !day.substituted {
            for source in &day.sources {
                full_ids.insert(source.block_id);
            }
        }
    }
    let agenda: Vec<WeeklySource> = all_agenda
        .iter()
        .filter(|row| !full_ids.contains(&row.block_id))
        .cloned()
        .collect();
    let day_sources: Vec<WeeklySource> = days
        .iter()
        .flat_map(|day| day.sources.iter().cloned())
        .collect();
    let selection = select_page_names(store, &day_sources, &agenda, max_pages)?;
    let mut counter = 0usize;
    let mut day_chunks: Vec<String> = Vec::new();
    for day in &days {
        let mut blocks = Vec::new();
        for source in &day.sources {
            counter += 1;
            blocks.push(CitableBlock {
                source_id: format!("b{counter}"),
                day: Some(day.date.clone()),
                page: None,
                content: source.content.clone(),
            });
        }
        let body = CitableScope {
            blocks,
            truncated_input: TruncatedInput::default(),
        }
        .text();
        let header = if day.substituted {
            format!("DAY {} (day close)", day.date)
        } else {
            format!("DAY {}", day.date)
        };
        day_chunks.push(if body.is_empty() {
            header
        } else {
            format!("{header}\n{body}")
        });
    }
    let mut agenda_blocks = Vec::new();
    for source in &agenda {
        let (day, page) = match &source.home {
            Home::Journal(date) => (Some(date.clone()), None),
            Home::Page(page) => (None, Some(page.clone())),
        };
        agenda_blocks.push(CitableBlock {
            source_id: format!("b{}", agenda_blocks.len() + counter + 1),
            day,
            page,
            content: source.content.clone(),
        });
    }
    let agenda_body = CitableScope {
        blocks: agenda_blocks,
        truncated_input: TruncatedInput::default(),
    }
    .text();
    let agenda_chunk = if agenda_body.is_empty() {
        format!("AGENDA due by {anchor}\n(no open agenda rows)")
    } else {
        format!("AGENDA due by {anchor}\n{agenda_body}")
    };
    let page_names_chunk = if selection.selected.is_empty() {
        "PAGE NAMES\n(no known page names)".to_string()
    } else {
        format!("PAGE NAMES\n{}", selection.selected.join("\n"))
    };
    let day_text = day_chunks.join("\n\n");
    let fixed_text = format!("{agenda_chunk}\n\n{page_names_chunk}");
    let parts: Vec<&str> = day_chunks
        .iter()
        .map(String::as_str)
        .chain([agenda_chunk.as_str(), page_names_chunk.as_str()])
        .collect();
    let text = parts.join("\n\n");
    let source_hash = source_hash(week, anchor, &selection.selected, &days, &agenda);
    Ok(Composition {
        days,
        agenda,
        page_names: selection.selected,
        page_names_total: selection.total,
        page_names_omitted: selection.omitted,
        source_hash,
        days_bytes: day_text.len(),
        agenda_bytes: agenda_chunk.len(),
        page_names_bytes: page_names_chunk.len(),
        fixed_bytes: fixed_text.len(),
        total_bytes: text.len(),
        text,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BudgetStop {
    pub sentence: String,
    pub source_hash: String,
    pub budget_kib: u32,
    pub day: Option<String>,
    pub day_bytes: usize,
    pub fixed_bytes: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)]
pub enum WeeklyAssembly {
    Ready(WeeklyScope),
    OverBudget(BudgetStop),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeeklyScope {
    pub week: WeekRange,
    pub anchor: String,
    pub days: Vec<WeekDay>,
    pub agenda: Vec<WeeklySource>,
    pub dropped_dates: Vec<String>,
    pub dropped_blocks: usize,
    pub truncated_input: TruncatedInput,
    pub page_names: Vec<String>,
    pub page_names_total: usize,
    pub page_names_omitted: usize,
    pub source_hash: String,
    pub text: String,
    pub days_bytes: usize,
    pub agenda_bytes: usize,
    pub page_names_bytes: usize,
    pub fixed_bytes: usize,
    pub total_bytes: usize,
    pub total_days: usize,
    pub full_days: usize,
    pub close_days: usize,
    pub dropped_days: usize,
}

impl WeeklyScope {
    /// Assemble the week's scope and apply the deterministic budget: fresh day closes stand in for
    /// their days, oldest whole days are dropped until the scope fits, and a scope that still does
    /// not fit stops before sending. An empty week resolves as an empty ready scope.
    pub fn assemble(
        store: &Store,
        week: &WeekRange,
        today: NaiveDate,
        settings: &WeeklyReviewSettings,
    ) -> Result<WeeklyAssembly> {
        let anchor = week.anchor_string(today);
        let generated = store.generated_block_ids()?;
        let rows = store.ai_run_log()?;
        let mut all_days: Vec<WeekDay> = Vec::new();
        for page in store.journal_pages()? {
            let Some(date) = page.journal_date.clone() else {
                continue;
            };
            let Ok(parsed) = NaiveDate::parse_from_str(&date, "%Y-%m-%d") else {
                continue;
            };
            if parsed < week.start || parsed > week.end {
                continue;
            }
            let blocks = store.page_blocks_all(page.id)?;
            let human: Vec<&BlockRow> = blocks
                .iter()
                .filter(|block| !generated.contains(&block.id) && !block.content.trim().is_empty())
                .collect();
            let mut substituted_sources: Option<Vec<WeeklySource>> = None;
            if let Some(row) = latest_accepted(&rows, super::day_close::FEATURE_ID, &date, None)
                && row.complete == Some(true)
                && let Some(recorded) = row.source_hash.as_deref()
                && let Ok(close_scope) = DayCloseScope::assemble(store, &date)
                && close_scope.source_hash == recorded
            {
                let roots = super::day_close::close_roots(store, &date)?;
                if roots.len() == 1 {
                    let lines = close_line_sources(store, roots[0], &date)?;
                    if !lines.is_empty() {
                        substituted_sources = Some(lines);
                    }
                }
            }
            if let Some(sources) = substituted_sources {
                all_days.push(WeekDay {
                    date,
                    substituted: true,
                    sources,
                });
            } else if !human.is_empty() {
                let sources = human
                    .into_iter()
                    .map(|block| WeeklySource {
                        kind: WeeklySourceKind::DayBlock,
                        block_id: block.id,
                        parent_id: block.parent_id,
                        depth: block.depth,
                        marker: block.marker,
                        scheduled_date: block.scheduled_date.clone(),
                        home: Home::Journal(date.clone()),
                        content: block.content.clone(),
                    })
                    .collect();
                all_days.push(WeekDay {
                    date,
                    substituted: false,
                    sources,
                });
            }
        }
        let mut depths = HashMap::new();
        let mut all_agenda = Vec::new();
        for row in store.agenda_sources(&anchor, 0)? {
            let depth = depth_of_agenda_row(store, &row, &mut depths)?;
            let home = match &row.journal_date {
                Some(day) => Home::Journal(day.clone()),
                None => Home::Page(row.page_name.clone()),
            };
            all_agenda.push(WeeklySource {
                kind: WeeklySourceKind::AgendaRow,
                block_id: row.block.id,
                parent_id: row.block.parent_id,
                depth,
                marker: row.block.marker,
                scheduled_date: row.block.scheduled_date.clone(),
                home,
                content: row.block.content.clone(),
            });
        }
        if all_days.is_empty() && all_agenda.is_empty() {
            let hash = source_hash(week, &anchor, &[], &[], &[]);
            return Ok(WeeklyAssembly::Ready(WeeklyScope {
                week: week.clone(),
                anchor,
                days: Vec::new(),
                agenda: Vec::new(),
                dropped_dates: Vec::new(),
                dropped_blocks: 0,
                truncated_input: TruncatedInput::default(),
                page_names: Vec::new(),
                page_names_total: 0,
                page_names_omitted: 0,
                source_hash: hash,
                text: String::new(),
                days_bytes: 0,
                agenda_bytes: 0,
                page_names_bytes: 0,
                fixed_bytes: 0,
                total_bytes: 0,
                total_days: 0,
                full_days: 0,
                close_days: 0,
                dropped_days: 0,
            }));
        }
        let budget_bytes = settings.budget_kib as usize * 1024;
        let fixed_only = compose(
            store,
            week,
            &anchor,
            all_days.as_slice(),
            &[],
            &all_agenda,
            settings.max_pages,
        )?;
        if fixed_only.total_bytes > budget_bytes {
            let fixed_kib = fixed_only.total_bytes.div_ceil(1024);
            let sentence = format!(
                "{} KiB of agenda and page names — over the {} KiB budget; nothing was sent. Raise “Input budget” under Weekly review in Settings › AI to send it.",
                fixed_kib, settings.budget_kib
            );
            return Ok(WeeklyAssembly::OverBudget(BudgetStop {
                sentence,
                source_hash: fixed_only.source_hash,
                budget_kib: settings.budget_kib,
                day: None,
                day_bytes: 0,
                fixed_bytes: fixed_only.total_bytes,
            }));
        }
        let mut kept: Vec<usize> = (0..all_days.len()).collect();
        let mut dropped: Vec<usize> = Vec::new();
        let composition = loop {
            let composition = compose(
                store,
                week,
                &anchor,
                all_days.as_slice(),
                &kept,
                &all_agenda,
                settings.max_pages,
            )?;
            if composition.total_bytes <= budget_bytes {
                break composition;
            }
            if kept.len() <= 1 {
                let day = &all_days[kept[0]];
                let day_kib = composition.days_bytes.div_ceil(1024);
                let fixed_kib = composition.fixed_bytes.div_ceil(1024);
                let sentence = format!(
                    "{} alone is {} KiB, plus {} KiB of agenda and page names — over the {} KiB budget; nothing was sent. Raise “Input budget” under Weekly review in Settings › AI to send it.",
                    day.date, day_kib, fixed_kib, settings.budget_kib
                );
                return Ok(WeeklyAssembly::OverBudget(BudgetStop {
                    sentence,
                    source_hash: composition.source_hash,
                    budget_kib: settings.budget_kib,
                    day: Some(day.date.clone()),
                    day_bytes: composition.days_bytes,
                    fixed_bytes: composition.fixed_bytes,
                }));
            }
            let oldest = kept.remove(0);
            dropped.push(oldest);
        };
        let dropped_dates: Vec<String> = dropped
            .iter()
            .map(|index| all_days[*index].date.clone())
            .collect();
        let dropped_blocks: usize = dropped
            .iter()
            .map(|index| all_days[*index].sources.len())
            .sum();
        let dropped_days = dropped.len();
        let total_days = all_days.len();
        let full_days = composition
            .days
            .iter()
            .filter(|day| !day.substituted)
            .count();
        let close_days = composition.days.len().saturating_sub(full_days);
        Ok(WeeklyAssembly::Ready(WeeklyScope {
            week: week.clone(),
            anchor,
            days: composition.days,
            agenda: composition.agenda,
            dropped_dates,
            dropped_blocks,
            truncated_input: TruncatedInput {
                blocks: dropped_blocks,
                days: dropped_days,
            },
            page_names: composition.page_names,
            page_names_total: composition.page_names_total,
            page_names_omitted: composition.page_names_omitted,
            source_hash: composition.source_hash,
            text: composition.text,
            days_bytes: composition.days_bytes,
            agenda_bytes: composition.agenda_bytes,
            page_names_bytes: composition.page_names_bytes,
            fixed_bytes: composition.fixed_bytes,
            total_bytes: composition.total_bytes,
            total_days,
            full_days,
            close_days,
            dropped_days,
        }))
    }

    pub fn is_empty(&self) -> bool {
        self.days.is_empty() && self.agenda.is_empty()
    }

    pub fn day_count(&self) -> usize {
        self.days.len()
    }

    pub fn agenda_count(&self) -> usize {
        self.agenda.len()
    }

    pub fn page_names_count(&self) -> usize {
        self.page_names.len()
    }

    #[allow(clippy::type_complexity)]
    fn ordered_sources(
        &self,
    ) -> Vec<(
        WeeklySourceKind,
        i64,
        Option<String>,
        Option<String>,
        String,
    )> {
        let mut out = Vec::new();
        for day in &self.days {
            for source in &day.sources {
                let (home_day, home_page) = match &source.home {
                    Home::Journal(date) => (Some(date.clone()), None),
                    Home::Page(page) => (None, Some(page.clone())),
                };
                out.push((
                    source.kind,
                    source.block_id,
                    home_day,
                    home_page,
                    source.content.clone(),
                ));
            }
        }
        for source in &self.agenda {
            let (home_day, home_page) = match &source.home {
                Home::Journal(date) => (Some(date.clone()), None),
                Home::Page(page) => (None, Some(page.clone())),
            };
            out.push((
                source.kind,
                source.block_id,
                home_day,
                home_page,
                source.content.clone(),
            ));
        }
        out
    }

    pub fn citable_blocks(&self) -> Vec<CitableBlock> {
        self.ordered_sources()
            .into_iter()
            .enumerate()
            .map(|(index, (_, _, day, page, content))| CitableBlock {
                source_id: format!("b{}", index + 1),
                day,
                page,
                content,
            })
            .collect()
    }

    pub fn scope_text(&self) -> String {
        self.text.clone()
    }

    pub fn citation_sources(&self) -> BTreeMap<String, Option<String>> {
        self.citable_blocks()
            .into_iter()
            .map(|block| (block.source_id, block.day.or(block.page)))
            .collect()
    }

    pub fn block_id_for_source(&self, source_id: &str) -> Option<i64> {
        let trimmed = source_id.trim();
        let index = trimmed
            .strip_prefix("[b")
            .or_else(|| trimmed.strip_prefix('b'))?
            .trim_end_matches(']')
            .parse::<usize>()
            .ok()?
            .checked_sub(1)?;
        self.ordered_sources()
            .get(index)
            .map(|(_, block_id, _, _, _)| *block_id)
    }

    fn day_clause(&self) -> String {
        let mut parts = Vec::new();
        if self.full_days > 0 {
            parts.push(format!("{} in full", self.full_days));
        }
        if self.close_days > 0 {
            if self.close_days == 1 {
                parts.push("1 from its day close".to_string());
            } else {
                parts.push(format!("{} from their day closes", self.close_days));
            }
        }
        if self.dropped_days > 0 {
            let noun = if self.dropped_days == 1 {
                "oldest day dropped"
            } else {
                "oldest days dropped"
            };
            parts.push(format!(
                "{} {}: {}",
                self.dropped_days,
                noun,
                self.dropped_dates.join(", ")
            ));
        }
        let word = if self.total_days == 1 { "day" } else { "days" };
        if parts.is_empty() {
            format!("{} {word}", self.total_days)
        } else {
            format!("{} {word} ({})", self.total_days, parts.join(", "))
        }
    }

    fn agenda_clause(&self) -> String {
        let count = self.agenda.len();
        let word = if count == 1 {
            "open agenda row"
        } else {
            "open agenda rows"
        };
        format!("{count} {word} due by {}", self.anchor)
    }

    fn page_clause(&self, include_omitted: bool) -> String {
        let count = self.page_names.len();
        let word = if count == 1 {
            "page name"
        } else {
            "page names"
        };
        if include_omitted && self.page_names_omitted > 0 {
            format!("{count} {word} ({} omitted)", self.page_names_omitted)
        } else {
            format!("{count} {word}")
        }
    }

    pub fn confirm_line(&self, host: &str, model: &str) -> String {
        format!(
            "Sending {}…{}: {}; {}; {}; to {host} · {model}.",
            self.week.start_string(),
            self.week.end_string(),
            self.day_clause(),
            self.agenda_clause(),
            self.page_clause(true)
        )
    }

    pub fn success_sentence(&self) -> String {
        format!(
            "Drafted the review for {} from {}, {} and {}.",
            self.week.label,
            self.day_clause(),
            self.agenda_clause(),
            self.page_clause(true)
        )
    }

    /// The sentence stored on the run-log row. Omitted page names are trimmed context and are never
    /// recorded in the run log; the sheet sentence keeps them.
    pub fn run_log_sentence(&self) -> String {
        format!(
            "Drafted the review for {} from {}, {} and {}.",
            self.week.label,
            self.day_clause(),
            self.agenda_clause(),
            self.page_clause(false)
        )
    }

    pub fn partial_days_sentence(&self) -> Option<String> {
        if self.dropped_days == 0 {
            return None;
        }
        if self.dropped_days == 1 {
            return Some(format!(
                "This review will be partial: 1 oldest day was not sent ({}); open commitments and next week may be incomplete.",
                self.dropped_dates.join(", ")
            ));
        }
        Some(format!(
            "This review will be partial: {} oldest days were not sent ({}); open commitments and next week may be incomplete.",
            self.dropped_days,
            self.dropped_dates.join(", ")
        ))
    }

    pub fn partial_notice(&self) -> String {
        self.partial_days_sentence()
            .unwrap_or_else(|| PARTIAL_UNCHECKED_NOTICE.to_string())
    }

    pub fn partial_always(&self) -> bool {
        self.dropped_days > 0
    }
}

pub fn empty_local_sentence(week_label: &str) -> String {
    format!("Nothing to review for {week_label}: no blocks and no scheduled tasks in that week.")
}

pub fn empty_billed_sentence(week_label: &str) -> String {
    format!("Nothing to review for {week_label}: none of the drafted lines could be kept.")
}

pub fn root_text(week_label: &str) -> String {
    format!("[ai] Weekly review · {week_label}")
}

pub fn duplicate_roots_sentence(week_label: &str) -> String {
    format!(
        "There is more than one {} on the Weekly review page. Delete the extra ones, then run the review again; nothing was written.",
        root_text(week_label)
    )
}

/// Top-level `[ai] Weekly review · YYYY-Www` roots for one week on the fixed page.
pub fn week_roots(store: &Store, week_label: &str) -> Result<Vec<i64>> {
    let Some(page) = store.page_by_name(PAGE_NAME)? else {
        return Ok(Vec::new());
    };
    let blocks = store.page_blocks_all(page.id)?;
    let expected = root_text(week_label);
    Ok(blocks
        .into_iter()
        .filter(|block| block.parent_id.is_none() && block.content.trim() == expected)
        .map(|block| block.id)
        .collect())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeeklyReplaceWarning {
    HandEdited,
    UnknownHash,
}

impl WeeklyReplaceWarning {
    pub fn sentence(self, week_label: &str) -> String {
        match self {
            WeeklyReplaceWarning::HandEdited => format!(
                "The existing review for {week_label} was edited by hand; replacing it loses those edits."
            ),
            WeeklyReplaceWarning::UnknownHash => format!(
                "The existing review for {week_label} predates the run history, so I can't tell whether it was edited; replacing it may lose changes."
            ),
        }
    }
}

fn subtree_hash(blocks: &[BlockRow], root_id: i64) -> Option<String> {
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

pub fn review_output_hash(store: &Store, root_id: i64) -> Result<Option<String>> {
    let Ok(page) = store.page_of_block(root_id) else {
        return Ok(None);
    };
    let blocks = store.page_blocks_all(page.id)?;
    Ok(subtree_hash(&blocks, root_id))
}

pub fn replacement_warning(
    store: &Store,
    week_label: &str,
    root_id: i64,
) -> Result<Option<WeeklyReplaceWarning>> {
    let rows = store.ai_run_log()?;
    let Some(row) = latest_accepted(&rows, FEATURE_ID, week_label, None) else {
        return Ok(Some(WeeklyReplaceWarning::UnknownHash));
    };
    let Some(recorded) = row.output_hash.as_deref() else {
        return Ok(Some(WeeklyReplaceWarning::UnknownHash));
    };
    let current = review_output_hash(store, root_id)?.unwrap_or_default();
    if current == recorded {
        Ok(None)
    } else {
        Ok(Some(WeeklyReplaceWarning::HandEdited))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FlatSection {
    Achievements,
    RecurringBlockers,
    OpenCommitments,
    NextWeek,
}

impl FlatSection {
    pub const ALL: [FlatSection; 4] = [
        FlatSection::Achievements,
        FlatSection::RecurringBlockers,
        FlatSection::OpenCommitments,
        FlatSection::NextWeek,
    ];

    pub fn key(self) -> &'static str {
        match self {
            FlatSection::Achievements => "achievements",
            FlatSection::RecurringBlockers => "recurring_blockers",
            FlatSection::OpenCommitments => "open_commitments",
            FlatSection::NextWeek => "next_week",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            FlatSection::Achievements => "Achievements",
            FlatSection::RecurringBlockers => "Recurring blockers",
            FlatSection::OpenCommitments => "Open commitments",
            FlatSection::NextWeek => "Next week",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectSection {
    Progress,
    Blocked,
}

impl ProjectSection {
    pub fn label(self) -> &'static str {
        match self {
            ProjectSection::Progress => "Progress",
            ProjectSection::Blocked => "Blocked",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeeklyItem {
    pub text: String,
    #[serde(default)]
    pub cited_block_ids: Vec<i64>,
    pub destinations: Vec<String>,
}

impl WeeklyItem {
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeeklyProject {
    pub name: String,
    pub other: bool,
    pub progress: Vec<WeeklyItem>,
    pub blocked: Vec<WeeklyItem>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeeklyProposal {
    pub projects: Vec<WeeklyProject>,
    pub achievements: Vec<WeeklyItem>,
    pub recurring_blockers: Vec<WeeklyItem>,
    pub open_commitments: Vec<WeeklyItem>,
    pub next_week: Vec<WeeklyItem>,
    pub dropped: usize,
    pub capped_output: usize,
    pub truncated_input: TruncatedInput,
    pub raw: String,
    pub all_sections_enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeeklyPayload {
    pub week: String,
    pub sentence: String,
    pub projects: Vec<WeeklyProject>,
    pub achievements: Vec<WeeklyItem>,
    pub recurring_blockers: Vec<WeeklyItem>,
    pub open_commitments: Vec<WeeklyItem>,
    pub next_week: Vec<WeeklyItem>,
    pub dropped: usize,
    pub capped_output: usize,
    pub truncated_input_blocks: usize,
    pub truncated_input_days: usize,
    pub partial_notice: String,
    pub partial_always: bool,
}

impl WeeklyPayload {
    pub fn decode(payload: &str) -> Option<WeeklyPayload> {
        let value: WeeklyPayload = serde_json::from_str(payload).ok()?;
        parse_week_label(&value.week)?;
        Some(value)
    }

    pub fn proposal(&self) -> WeeklyProposal {
        WeeklyProposal {
            projects: self.projects.clone(),
            achievements: self.achievements.clone(),
            recurring_blockers: self.recurring_blockers.clone(),
            open_commitments: self.open_commitments.clone(),
            next_week: self.next_week.clone(),
            dropped: self.dropped,
            capped_output: self.capped_output,
            truncated_input: TruncatedInput {
                blocks: self.truncated_input_blocks,
                days: self.truncated_input_days,
            },
            raw: String::new(),
            all_sections_enabled: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetTarget {
    ProjectHeading {
        project: usize,
    },
    ProjectItem {
        project: usize,
        section: ProjectSection,
        item: usize,
    },
    Flat {
        section: FlatSection,
        item: usize,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeeklySheetLine {
    pub index: usize,
    pub depth: u32,
    pub text: String,
    pub badge: String,
    pub citations: Vec<String>,
    pub target: SheetTarget,
}

impl WeeklyProposal {
    pub fn is_empty(&self) -> bool {
        self.projects
            .iter()
            .all(|project| project.progress.is_empty() && project.blocked.is_empty())
            && self.achievements.is_empty()
            && self.recurring_blockers.is_empty()
            && self.open_commitments.is_empty()
            && self.next_week.is_empty()
    }

    pub fn flat_items(&self, section: FlatSection) -> &[WeeklyItem] {
        match section {
            FlatSection::Achievements => &self.achievements,
            FlatSection::RecurringBlockers => &self.recurring_blockers,
            FlatSection::OpenCommitments => &self.open_commitments,
            FlatSection::NextWeek => &self.next_week,
        }
    }

    pub fn sheet_lines(&self) -> Vec<WeeklySheetLine> {
        let mut lines = Vec::new();
        for (project_index, project) in self.projects.iter().enumerate() {
            if project.progress.is_empty() && project.blocked.is_empty() {
                continue;
            }
            let index = lines.len();
            lines.push(WeeklySheetLine {
                index,
                depth: 0,
                text: project.name.clone(),
                badge: "Project".to_string(),
                citations: Vec::new(),
                target: SheetTarget::ProjectHeading {
                    project: project_index,
                },
            });
            for (item_index, item) in project.progress.iter().enumerate() {
                let index = lines.len();
                lines.push(WeeklySheetLine {
                    index,
                    depth: 1,
                    text: item.text.clone(),
                    badge: ProjectSection::Progress.label().to_string(),
                    citations: item.destinations.clone(),
                    target: SheetTarget::ProjectItem {
                        project: project_index,
                        section: ProjectSection::Progress,
                        item: item_index,
                    },
                });
            }
            for (item_index, item) in project.blocked.iter().enumerate() {
                let index = lines.len();
                lines.push(WeeklySheetLine {
                    index,
                    depth: 1,
                    text: item.text.clone(),
                    badge: ProjectSection::Blocked.label().to_string(),
                    citations: item.destinations.clone(),
                    target: SheetTarget::ProjectItem {
                        project: project_index,
                        section: ProjectSection::Blocked,
                        item: item_index,
                    },
                });
            }
        }
        for section in FlatSection::ALL {
            for (item_index, item) in self.flat_items(section).iter().enumerate() {
                let index = lines.len();
                lines.push(WeeklySheetLine {
                    index,
                    depth: 0,
                    text: item.text.clone(),
                    badge: section.label().to_string(),
                    citations: item.destinations.clone(),
                    target: SheetTarget::Flat {
                        section,
                        item: item_index,
                    },
                });
            }
        }
        lines
    }

    /// True only for a full acceptance with nothing dropped, capped or truncated by the budget.
    pub fn complete_with(&self, accepted_count: usize) -> bool {
        self.dropped == 0
            && self.capped_output == 0
            && self.truncated_input.blocks == 0
            && self.truncated_input.days == 0
            && accepted_count == self.sheet_lines().len()
    }

    pub fn pending_payload(
        &self,
        week: &str,
        sentence: &str,
        partial_notice: &str,
        partial_always: bool,
    ) -> String {
        let payload = WeeklyPayload {
            week: week.to_string(),
            sentence: sentence.to_string(),
            projects: self.projects.clone(),
            achievements: self.achievements.clone(),
            recurring_blockers: self.recurring_blockers.clone(),
            open_commitments: self.open_commitments.clone(),
            next_week: self.next_week.clone(),
            dropped: self.dropped,
            capped_output: self.capped_output,
            truncated_input_blocks: self.truncated_input.blocks,
            truncated_input_days: self.truncated_input.days,
            partial_notice: partial_notice.to_string(),
            partial_always,
        };
        serde_json::to_string(&payload).unwrap_or_else(|_| "null".to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum WeeklyParseError {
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

fn item_array<'a>(
    object: &'a serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> std::result::Result<Option<&'a [serde_json::Value]>, WeeklyParseError> {
    match object.get(key) {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::Array(items)) => Ok(Some(items)),
        Some(_) => Err(WeeklyParseError::SectionNotArray(key.to_string())),
    }
}

fn validate_items(
    raw_items: &[serde_json::Value],
    scope: &WeeklyScope,
    sent: &BTreeMap<String, Option<String>>,
    dropped: &mut usize,
) -> Vec<WeeklyItem> {
    let mut validated = Vec::new();
    for item in raw_items {
        let Some(item) = item.as_object() else {
            *dropped += 1;
            continue;
        };
        let text = item
            .get("text")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .trim();
        if text.is_empty() {
            *dropped += 1;
            continue;
        }
        let Some(citation_values) = item.get("citations").and_then(serde_json::Value::as_array)
        else {
            *dropped += 1;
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
            *dropped += 1;
            continue;
        }
        let resolved = match resolve_citations(&citations, sent) {
            Ok(resolved) => resolved,
            Err(CitationError::Missing | CitationError::Unknown) => {
                *dropped += 1;
                continue;
            }
        };
        let mut cited_block_ids = Vec::new();
        for id in &resolved.ids {
            if let Some(block_id) = scope.block_id_for_source(id)
                && !cited_block_ids.contains(&block_id)
            {
                cited_block_ids.push(block_id);
            }
        }
        validated.push(WeeklyItem {
            text: text.to_string(),
            cited_block_ids,
            destinations: resolved.days,
        });
    }
    validated
}

pub fn validate_reply(
    body: &str,
    scope: &WeeklyScope,
    settings: &WeeklyReviewSettings,
) -> std::result::Result<WeeklyProposal, WeeklyParseError> {
    let slice =
        json_object(body).ok_or_else(|| WeeklyParseError::NotJson("no JSON object".to_string()))?;
    let value: serde_json::Value = serde_json::from_str(slice)
        .map_err(|error| WeeklyParseError::NotJson(error.to_string()))?;
    let object = value
        .as_object()
        .ok_or_else(|| WeeklyParseError::NotJson("the root is not an object".to_string()))?;
    let sent = scope.citation_sources();
    let sent_names: BTreeSet<String> = scope.page_names.iter().cloned().collect();
    let mut dropped = 0usize;
    let mut capped_output = 0usize;
    let mut projects: Vec<WeeklyProject> = Vec::new();
    let mut other_progress: Vec<WeeklyItem> = Vec::new();
    let mut other_blocked: Vec<WeeklyItem> = Vec::new();

    if settings.progress {
        let raw_projects = match object.get("projects") {
            None | Some(serde_json::Value::Null) => &Vec::new(),
            Some(serde_json::Value::Array(items)) => items,
            Some(_) => return Err(WeeklyParseError::SectionNotArray("projects".to_string())),
        };
        for raw_project in raw_projects {
            let Some(project) = raw_project.as_object() else {
                dropped += 1;
                continue;
            };
            let name = project
                .get("name")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .trim();
            if name.is_empty() {
                dropped += 1;
                continue;
            }
            let mut progress = Vec::new();
            let mut blocked = Vec::new();
            if let Some(raw) = item_array(project, "progress")? {
                let validated = validate_items(raw, scope, &sent, &mut dropped);
                progress = apply_output_cap(validated, settings.max_items, &mut capped_output);
            }
            if let Some(raw) = item_array(project, "blocked")? {
                let validated = validate_items(raw, scope, &sent, &mut dropped);
                blocked = apply_output_cap(validated, settings.max_items, &mut capped_output);
            }
            if sent_names.contains(name) {
                if !progress.is_empty() || !blocked.is_empty() {
                    projects.push(WeeklyProject {
                        name: name.to_string(),
                        other: false,
                        progress,
                        blocked,
                    });
                }
            } else {
                other_progress.extend(progress);
                other_blocked.extend(blocked);
            }
        }
        if !other_progress.is_empty() || !other_blocked.is_empty() {
            let progress = apply_output_cap(other_progress, settings.max_items, &mut capped_output);
            let blocked = apply_output_cap(other_blocked, settings.max_items, &mut capped_output);
            projects.push(WeeklyProject {
                name: "Other".to_string(),
                other: true,
                progress,
                blocked,
            });
        }
    }

    let mut flat =
        |section: FlatSection| -> std::result::Result<Vec<WeeklyItem>, WeeklyParseError> {
            if !settings.flat_section_enabled(section) {
                return Ok(Vec::new());
            }
            let Some(raw) = item_array(object, section.key())? else {
                return Ok(Vec::new());
            };
            let validated = validate_items(raw, scope, &sent, &mut dropped);
            Ok(apply_output_cap(
                validated,
                settings.max_items,
                &mut capped_output,
            ))
        };
    let achievements = flat(FlatSection::Achievements)?;
    let recurring_blockers = flat(FlatSection::RecurringBlockers)?;
    let open_commitments = flat(FlatSection::OpenCommitments)?;
    let next_week = flat(FlatSection::NextWeek)?;

    Ok(WeeklyProposal {
        projects,
        achievements,
        recurring_blockers,
        open_commitments,
        next_week,
        dropped,
        capped_output,
        truncated_input: scope.truncated_input,
        raw: truncate_at(body, MAX_RAW_BYTES).to_string(),
        all_sections_enabled: settings.all_sections_enabled(),
    })
}

/// One selected sheet line passed to the manager-update draft call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftLine {
    pub text: String,
    pub depth: u32,
    pub badge: String,
    pub citations: Vec<String>,
}

pub fn draft_lines_from_selection(
    proposal: &WeeklyProposal,
    accepted: &BTreeSet<usize>,
) -> Vec<DraftLine> {
    proposal
        .sheet_lines()
        .into_iter()
        .filter(|line| accepted.contains(&line.index))
        .map(|line| DraftLine {
            text: line.text,
            depth: line.depth,
            badge: line.badge,
            citations: line.citations,
        })
        .collect()
}

pub fn draft_confirm_line(week_label: &str, count: usize, host: &str, model: &str) -> String {
    let word = if count == 1 {
        "selected review line"
    } else {
        "selected review lines"
    };
    format!("Sending {count} {word} for {week_label} — no journal blocks — to {host} · {model}.")
}

pub fn draft_scope_text(week_label: &str, lines: &[DraftLine]) -> String {
    let mut out = format!("Selected review lines for {week_label}:\n");
    for (index, line) in lines.iter().enumerate() {
        let indent = if line.depth == 0 { "" } else { "  " };
        out.push_str(&format!(
            "{}{}. [{}] {}",
            indent,
            index + 1,
            line.badge,
            line.text
        ));
        if !line.citations.is_empty() {
            let links: Vec<String> = line
                .citations
                .iter()
                .map(|destination| format!("[[{destination}]]"))
                .collect();
            out.push(' ');
            out.push_str(&links.join(" "));
        }
        out.push('\n');
    }
    out
}

pub fn draft_request(
    language: Language,
    week_label: &str,
    tone: DraftTone,
    lines: &[DraftLine],
    today: &str,
) -> ChatRequest {
    let prompt = format!(
        "You are drafting a short manager or 1:1 update from the selected weekly review lines for {week_label}. Use only facts in those lines. Do not add citations, wiki links, task markers or markdown formatting. Return plain text with short paragraphs labelled Achievements:, In progress:, Blockers: and Asks: as needed, separated by a blank line. Omit labels with nothing to say. Tone: {}.",
        tone.label()
    );
    build_request(
        &prompt,
        language,
        today,
        &draft_scope_text(week_label, lines),
    )
}

/// Split a draft into paragraphs on blank lines, preserving inner line breaks.
pub fn draft_paragraphs(text: &str) -> Vec<String> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut paragraphs = Vec::new();
    let mut current = Vec::new();
    for line in normalized.lines() {
        if line.trim().is_empty() {
            if !current.is_empty() {
                paragraphs.push(current.join("\n").trim().to_string());
                current.clear();
            }
        } else {
            current.push(line.trim_end().to_string());
        }
    }
    if !current.is_empty() {
        paragraphs.push(current.join("\n").trim().to_string());
    }
    paragraphs
        .into_iter()
        .filter(|paragraph| !paragraph.is_empty())
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrittenReview {
    pub root_id: i64,
    pub output_hash: String,
}

fn review_tree(
    week_label: &str,
    proposal: &WeeklyProposal,
    accepted: &BTreeSet<usize>,
    manager_draft: Option<&str>,
) -> NewBlock {
    let lines = proposal.sheet_lines();
    let accepted_index = |target: &SheetTarget| -> Option<usize> {
        lines
            .iter()
            .find(|line| &line.target == target && accepted.contains(&line.index))
            .map(|line| line.index)
    };
    let item_block = |item: &WeeklyItem| NewBlock {
        text: item.written_text(),
        marker: None,
        scheduled_date: None,
        children: Vec::new(),
    };
    let mut children = Vec::new();
    for (project_index, project) in proposal.projects.iter().enumerate() {
        let heading_accepted = accepted_index(&SheetTarget::ProjectHeading {
            project: project_index,
        })
        .is_some();
        if !heading_accepted {
            continue;
        }
        let mut project_children = Vec::new();
        for (item_index, item) in project.progress.iter().enumerate() {
            if accepted_index(&SheetTarget::ProjectItem {
                project: project_index,
                section: ProjectSection::Progress,
                item: item_index,
            })
            .is_some()
            {
                project_children.push(item_block(item));
            }
        }
        for (item_index, item) in project.blocked.iter().enumerate() {
            if accepted_index(&SheetTarget::ProjectItem {
                project: project_index,
                section: ProjectSection::Blocked,
                item: item_index,
            })
            .is_some()
            {
                project_children.push(item_block(item));
            }
        }
        if project_children.is_empty() {
            continue;
        }
        let heading = if project.other {
            "Other".to_string()
        } else {
            format!("[[{}]]", project.name)
        };
        children.push(NewBlock {
            text: heading,
            marker: None,
            scheduled_date: None,
            children: project_children,
        });
    }
    for section in FlatSection::ALL {
        let mut items = Vec::new();
        for (item_index, item) in proposal.flat_items(section).iter().enumerate() {
            if accepted_index(&SheetTarget::Flat {
                section,
                item: item_index,
            })
            .is_some()
            {
                items.push(item_block(item));
            }
        }
        if items.is_empty() {
            continue;
        }
        children.push(NewBlock {
            text: section.label().to_string(),
            marker: None,
            scheduled_date: None,
            children: items,
        });
    }
    if let Some(draft) = manager_draft {
        let paragraphs = draft_paragraphs(draft);
        if !paragraphs.is_empty() {
            children.push(NewBlock {
                text: "Manager update".to_string(),
                marker: None,
                scheduled_date: None,
                children: paragraphs
                    .into_iter()
                    .map(|paragraph| NewBlock {
                        text: paragraph,
                        marker: None,
                        scheduled_date: None,
                        children: Vec::new(),
                    })
                    .collect(),
            });
        }
    }
    NewBlock {
        text: root_text(week_label),
        marker: None,
        scheduled_date: None,
        children,
    }
}

/// Write (or replace) the week's root on the fixed `Weekly review` page in one composite undo step.
/// A new page is created in the same undo group; human blocks stay byte-identical.
pub fn write_review(
    store: &mut Store,
    week_label: &str,
    old_root: Option<i64>,
    proposal: &WeeklyProposal,
    accepted: &BTreeSet<usize>,
    manager_draft: Option<&str>,
) -> Result<WrittenReview> {
    let tree = review_tree(week_label, proposal, accepted, manager_draft);
    let mut ops = Vec::new();
    if let Some(root_id) = old_root {
        ops.push(CompositeOp::DeleteBlock { block_id: root_id });
    }
    ops.push(CompositeOp::InsertTree {
        page: PageRef::Named(PAGE_NAME.to_string()),
        parent_id: None,
        after: None,
        roots: vec![tree],
    });
    let outcome = store.apply_composite(&ops)?;
    let root_id = *outcome
        .inserted
        .first()
        .ok_or_else(|| Error::BadTree("the review wrote no root".to_string()))?;
    let output_hash = review_output_hash(store, root_id)?
        .ok_or_else(|| Error::BadTree("the written review could not be hashed".to_string()))?;
    Ok(WrittenReview {
        root_id,
        output_hash,
    })
}
