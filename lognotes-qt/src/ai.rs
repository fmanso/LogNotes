//! Dump and sort plus the shared AI state on the window's side: where the settings file is, the one
//! `ai_state` JSON the AI sub-view renders, the provider probe, and the shared review sheet state.

use std::path::PathBuf;
use std::pin::Pin;

use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, SecondsFormat, Utc};
use cxx_qt::CxxQtThread;
use cxx_qt_lib::QString;
use lognotes_core::ai::persistence::RunLogRow;
use lognotes_core::ai::registry::{Feature, canonical_features, feature_by_id, fixture_feature};
use lognotes_core::ai::schedule::{RunHistory, run_history};
use lognotes_core::ai::settings;
use lognotes_core::ai::{Config, ConfigError};
use lognotes_core::{Store, ai};
use serde_json::{Value, json};

use crate::journal::qobject::Journal;

pub(crate) use lognotes_core::ai::DumpProposal;

pub(crate) struct DumpFailure {
    pub message: String,
    pub raw: String,
}

pub(crate) fn config_path() -> Option<PathBuf> {
    crate::journal::database_path().map(Config::path_beside)
}

pub(crate) fn initial_state() -> QString {
    let state = match config_path() {
        Some(path) => match Config::load(&path) {
            Ok(_) => state_idle(),
            Err(error) => state_hint(&error.to_string()),
        },
        None => state_hint("no data folder is configured"),
    };
    QString::from(state.as_str())
}

pub(crate) fn state_idle() -> String {
    state(true, "", false, None, false, "", "")
}

pub(crate) fn state_pending() -> String {
    state(true, "", true, None, false, "", "")
}

pub(crate) fn state_applying() -> String {
    state(true, "", false, None, true, "", "")
}

pub(crate) fn state_ready(generation: u64, proposal: &DumpProposal) -> String {
    let lines: Vec<Value> = proposal
        .lines()
        .into_iter()
        .map(|line| {
            json!({
                "index": line.index,
                "depth": line.depth,
                "text": line.node.text,
                "marker": line.node.marker.map(|marker| marker.label()).unwrap_or(""),
                "scheduled": line.node.scheduled_date.clone().unwrap_or_default(),
                "badge": "",
                "citations": [],
            })
        })
        .collect();
    let sheet = json!({
        "generation": generation,
        "dropped": proposal.dropped,
        "truncated": proposal.truncated,
        "lines": lines,
    });
    state(true, "", false, Some(sheet), false, "", "")
}

pub(crate) fn state_error(message: &str, raw: &str) -> String {
    state(true, "", false, None, false, message, raw)
}

fn state_hint(hint: &str) -> String {
    state(false, hint, false, None, false, "", "")
}

fn state(
    ready: bool,
    hint: &str,
    pending: bool,
    sheet: Option<Value>,
    applying: bool,
    error: &str,
    raw: &str,
) -> String {
    json!({
        "ready": ready,
        "hint": hint,
        "pending": pending,
        "sheet": sheet,
        "applying": applying,
        "error": error,
        "raw": raw,
    })
    .to_string()
}

pub(crate) fn fetch(
    queue: CxxQtThread<Journal>,
    generation: u64,
    source: String,
    pages: Vec<String>,
    language: settings::Language,
) {
    std::thread::spawn(move || {
        let result = interpret_with_language(&source, &pages, language);
        let _ =
            queue.queue(move |journal: Pin<&mut Journal>| journal.apply_dump(generation, result));
    });
}

pub(crate) fn interpret_with_language(
    source: &str,
    pages: &[String],
    language: settings::Language,
) -> Result<DumpProposal, DumpFailure> {
    let Some(path) = config_path() else {
        return Err(DumpFailure {
            message: "no data folder is configured".to_string(),
            raw: String::new(),
        });
    };
    let config = Config::load(&path).map_err(|error| DumpFailure {
        message: error.to_string(),
        raw: String::new(),
    })?;
    let today = Local::now().format("%Y-%m-%d").to_string();
    let parsed =
        lognotes_core::ai::interpret_with_language(&config, language, source, pages, &today)
            .map_err(|error| DumpFailure {
                message: error.note(),
                raw: error.raw().to_string(),
            })?;
    Ok(DumpProposal::new(source.to_string(), parsed))
}

// ----- the AI sub-view state ---------------------------------------------------------------

#[derive(Debug, Clone)]
pub(crate) struct ProviderView {
    pub status: &'static str,
    pub path: String,
    pub error: String,
    pub host: String,
    pub model: String,
    pub session_configured: bool,
}

pub(crate) fn include_fixture() -> bool {
    #[cfg(feature = "driver")]
    {
        std::env::var_os("LOGNOTES_AI_FIXTURE").is_some()
    }
    #[cfg(not(feature = "driver"))]
    {
        false
    }
}

pub(crate) fn provider_view() -> ProviderView {
    let Some(path) = config_path() else {
        return ProviderView {
            status: "missing",
            path: String::new(),
            error: String::new(),
            host: String::new(),
            model: String::new(),
            session_configured: false,
        };
    };
    let path_text = path.to_string_lossy().into_owned();
    match Config::load(&path) {
        Ok(config) => ProviderView {
            status: "valid",
            path: path_text,
            error: String::new(),
            host: config.host(),
            model: config.model.clone(),
            session_configured: config.session_configured(),
        },
        Err(ConfigError::Missing { .. }) => ProviderView {
            status: "missing",
            path: path_text,
            error: String::new(),
            host: String::new(),
            model: String::new(),
            session_configured: false,
        },
        Err(error) => ProviderView {
            status: "invalid",
            path: path_text,
            error: error.to_string(),
            host: String::new(),
            model: String::new(),
            session_configured: false,
        },
    }
}

fn provider_json(provider: &ProviderView) -> Value {
    json!({
        "status": provider.status,
        "path": provider.path,
        "error": provider.error,
        "host": provider.host,
        "model": provider.model,
        "session_configured": provider.session_configured,
    })
}

pub(crate) fn now_utc_string() -> String {
    Local::now()
        .with_timezone(&Utc)
        .to_rfc3339_opts(SecondsFormat::Secs, true)
}

pub(crate) fn merged_state(
    store_data: &str,
    provider: &ProviderView,
    test_state: &str,
    test_message: &str,
) -> String {
    let mut value: Value = serde_json::from_str(store_data).unwrap_or_else(|_| json!({}));
    if !value.is_object() {
        value = json!({});
    }
    if let Some(object) = value.as_object_mut() {
        object.insert("provider".to_string(), provider_json(provider));
        object.insert(
            "test".to_string(),
            json!({"state": test_state, "message": test_message}),
        );
        object
            .entry("enabled".to_string())
            .or_insert_with(|| json!(true));
        object
            .entry("language".to_string())
            .or_insert_with(|| json!("auto"));
        object
            .entry("confirm_before_send".to_string())
            .or_insert_with(|| json!(true));
        object
            .entry("pending_runs".to_string())
            .or_insert_with(|| json!([]));
        object
            .entry("pending_total".to_string())
            .or_insert_with(|| json!(0));
        object
            .entry("features".to_string())
            .or_insert_with(|| json!([]));
    }
    value.to_string()
}

pub(crate) fn empty_store_state() -> String {
    json!({
        "enabled": true,
        "language": "auto",
        "confirm_before_send": true,
        "pending_runs": [],
        "pending_total": 0,
        "features": [],
    })
    .to_string()
}

fn format_period_label(feature_id: &str, period: &str) -> String {
    if feature_id == lognotes_core::ai::weekly_review::FEATURE_ID {
        return period.to_string();
    }
    if let Ok(date) = NaiveDate::parse_from_str(period, "%Y-%m-%d") {
        let month = month_label(date.month());
        return format!("{} {month} {}", date.day(), date.year());
    }
    if let Some(rest) = period.strip_prefix("20") {
        if let Some((year, week)) = rest.split_once("-W") {
            if let Ok(week) = week.parse::<u32>() {
                return format!("Week {week} of 20{year}");
            }
        }
        let _ = feature_id;
    }
    if let Some((year, week)) = period.split_once("-W")
        && let Ok(week) = week.parse::<u32>()
    {
        return format!("Week {week} of {year}");
    }
    period.to_string()
}

fn month_label(month: u32) -> &'static str {
    match month {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        _ => "Dec",
    }
}

pub(crate) fn day_close_title(date: &str) -> String {
    format!("Day close · {}", format_period_label("day_close", date))
}

pub(crate) fn weekly_review_title(week: &str) -> String {
    format!(
        "{} · {}",
        lognotes_core::ai::feature_by_id(lognotes_core::ai::weekly_review::FEATURE_ID)
            .map(|feature| feature.title)
            .unwrap_or("Weekly review"),
        week
    )
}

pub(crate) fn feature_destination(store: &Store, feature_id: &str) -> (String, String) {
    let provider = provider_view();
    let model_override = settings::load(store)
        .ok()
        .and_then(|loaded| loaded.features.get(feature_id).map(|f| f.model.clone()))
        .unwrap_or_default();
    let model = if model_override.trim().is_empty() {
        provider.model
    } else {
        model_override.trim().to_string()
    };
    (provider.host, model)
}

pub(crate) struct WeeklyDraftView {
    pub text: String,
    pub stale: bool,
    pub error: String,
    pub raw: String,
    pub revision: u64,
}

pub(crate) struct WeeklySheetView<'a> {
    pub kind: &'a str,
    pub generation: u64,
    pub mode: &'a str,
    pub week: &'a str,
    pub week_choice: &'a str,
    pub sentence: &'a str,
    pub confirm_line: &'a str,
    pub confirm_send_label: &'a str,
    pub confirm_back: bool,
    pub error: &'a str,
    pub raw: &'a str,
    pub hint: bool,
    pub week_switch: bool,
    pub lines: &'a [lognotes_core::ai::weekly_review::WeeklySheetLine],
    pub dropped: usize,
    pub capped_output: usize,
    pub truncated_input: lognotes_core::ai::TruncatedInput,
    pub warning: Option<lognotes_core::ai::weekly_review::WeeklyReplaceWarning>,
    pub partial_notice: &'a str,
    pub partial_always: bool,
    pub draft: Option<WeeklyDraftView>,
    pub pending_id: Option<i64>,
    pub pending_meta: Option<PendingSheetMeta>,
    pub host: &'a str,
    pub model: &'a str,
}

impl WeeklySheetView<'_> {
    pub fn to_json(&self) -> String {
        let lines: Vec<Value> = self
            .lines
            .iter()
            .map(|line| {
                json!({
                    "index": line.index,
                    "depth": line.depth,
                    "text": line.text,
                    "marker": "",
                    "scheduled": "",
                    "badge": line.badge,
                    "citations": line.citations,
                })
            })
            .collect();
        let has_lines = !self.lines.is_empty();
        let body = if self.mode == "result" && has_lines {
            "tree"
        } else {
            ""
        };
        let warning_text = self
            .warning
            .map(|warning| warning.sentence(self.week))
            .unwrap_or_default();
        let accept_confirm_label = if self.warning.is_some() {
            lognotes_core::ai::weekly_review::REPLACE_CONFIRM_LABEL
        } else {
            ""
        };
        let draft_json = self
            .draft
            .as_ref()
            .map(|draft| {
                json!({
                    "text": draft.text,
                    "stale": draft.stale,
                    "error": draft.error,
                    "raw": draft.raw,
                    "revision": draft.revision,
                })
            })
            .unwrap_or(Value::Null);
        let mut value = json!({
            "active": true,
            "kind": self.kind,
            "generation": self.generation,
            "mode": self.mode,
            "title": weekly_review_title(self.week),
            "week": self.week,
            "week_choice": self.week_choice,
            "sentence": self.sentence,
            "confirm_line": self.confirm_line,
            "confirm_send_label": self.confirm_send_label,
            "confirm_back": self.confirm_back,
            "error": self.error,
            "raw": self.raw,
            "hint": self.hint,
            "week_switch": self.week_switch,
            "counters": {
                "dropped": self.dropped,
                "capped_output": self.capped_output,
                "truncated_blocks": self.truncated_input.blocks,
                "truncated_days": self.truncated_input.days,
            },
            "body": body,
            "body_kind": if self.kind == "pending" { "pending" } else { "" },
            "fixture_text": "",
            "lines": lines,
            "selected_count": self.lines.len(),
            "total_count": self.lines.len(),
            "accept_label": "Accept",
            "cancel_label": "Cancel",
            "pending_id": self.pending_id,
            "feature": lognotes_core::ai::weekly_review::FEATURE_ID,
            "warning_text": warning_text,
            "accept_confirm_label": accept_confirm_label,
            "partial_notice": self.partial_notice,
            "partial_always": self.partial_always,
            "draft": draft_json,
            "host": self.host,
            "model": self.model,
        });
        if let (Some(object), Some(meta)) = (value.as_object_mut(), &self.pending_meta) {
            object.insert("created_at".to_string(), json!(meta.created_at));
            object.insert("expires_at".to_string(), json!(meta.expires_at));
            object.insert("ready_label".to_string(), json!(meta.ready_label));
            object.insert("expires_label".to_string(), json!(meta.expires_label));
        }
        value.to_string()
    }
}

pub(crate) fn pending_sheet_meta(
    created_at: &str,
    expires_at: &str,
    now: DateTime<Local>,
) -> PendingSheetMeta {
    PendingSheetMeta {
        created_at: created_at.to_string(),
        expires_at: expires_at.to_string(),
        ready_label: format!("Ready {}", relative_past(created_at, now)),
        expires_label: expires_phrase(expires_at, now),
    }
}

pub(crate) struct PendingSheetMeta {
    pub created_at: String,
    pub expires_at: String,
    pub ready_label: String,
    pub expires_label: String,
}

pub(crate) struct DayCloseSheetView<'a> {
    pub kind: &'a str,
    pub generation: u64,
    pub date: &'a str,
    pub mode: &'a str,
    pub sentence: &'a str,
    pub confirm_line: &'a str,
    pub error: &'a str,
    pub raw: &'a str,
    pub hint: bool,
    pub lines: &'a [lognotes_core::ai::day_close::DayCloseLine],
    pub dropped: usize,
    pub capped_output: usize,
    pub all_sections_enabled: bool,
    pub warning: Option<lognotes_core::ai::day_close::ReplaceWarning>,
    pub standup: bool,
    pub pending_id: Option<i64>,
    pub pending_meta: Option<PendingSheetMeta>,
}

impl DayCloseSheetView<'_> {
    pub fn to_json(&self) -> String {
        let lines: Vec<Value> = self
            .lines
            .iter()
            .enumerate()
            .map(|(index, line)| {
                json!({
                    "index": index,
                    "depth": 0,
                    "text": line.text,
                    "marker": "",
                    "scheduled": "",
                    "badge": line.section.label(),
                    "citations": line.destinations,
                })
            })
            .collect();
        let has_lines = !self.lines.is_empty();
        let body = if self.mode == "result" && has_lines {
            "tree"
        } else {
            ""
        };
        let partial_always =
            !self.all_sections_enabled || self.dropped > 0 || self.capped_output > 0;
        let warning_text = self
            .warning
            .map(|warning| warning.sentence(self.date))
            .unwrap_or_default();
        let accept_confirm_label = if self.warning.is_some() {
            lognotes_core::ai::day_close::REPLACE_CONFIRM_LABEL
        } else {
            ""
        };
        let partial_notice = if body == "tree" {
            lognotes_core::ai::day_close::PARTIAL_NOTICE
        } else {
            ""
        };
        let mut value = json!({
            "active": true,
            "kind": self.kind,
            "generation": self.generation,
            "mode": self.mode,
            "title": day_close_title(self.date),
            "sentence": self.sentence,
            "confirm_line": self.confirm_line,
            "error": self.error,
            "raw": self.raw,
            "hint": self.hint,
            "counters": {
                "dropped": self.dropped,
                "capped_output": self.capped_output,
                "truncated_blocks": 0,
                "truncated_days": 0,
            },
            "body": body,
            "body_kind": if self.kind == "pending" { "pending" } else { "" },
            "fixture_text": "",
            "lines": lines,
            "selected_count": self.lines.len(),
            "total_count": self.lines.len(),
            "accept_label": "Accept",
            "cancel_label": "Cancel",
            "pending_id": self.pending_id,
            "feature": "day_close",
            "warning_text": warning_text,
            "accept_confirm_label": accept_confirm_label,
            "partial_notice": partial_notice,
            "partial_always": partial_always,
            "standup": self.standup,
        });
        if let (Some(object), Some(meta)) = (value.as_object_mut(), &self.pending_meta) {
            object.insert("created_at".to_string(), json!(meta.created_at));
            object.insert("expires_at".to_string(), json!(meta.expires_at));
            object.insert("ready_label".to_string(), json!(meta.ready_label));
            object.insert("expires_label".to_string(), json!(meta.expires_label));
        }
        value.to_string()
    }
}

pub(crate) struct ProjectDigestSheetView<'a> {
    pub kind: &'a str,
    pub generation: u64,
    pub title: &'a str,
    pub page_name: &'a str,
    pub full_warning: &'a str,
    pub mode: &'a str,
    pub sentence: &'a str,
    pub confirm_line: &'a str,
    pub confirm_send_label: &'a str,
    pub confirm_back: bool,
    pub error: &'a str,
    pub raw: &'a str,
    pub hint: bool,
    pub full: bool,
    pub lines: &'a [lognotes_core::ai::project_digest::DigestSheetLine],
    pub dropped: usize,
    pub capped_output: usize,
    pub truncated_input: lognotes_core::ai::TruncatedInput,
    pub warning_text: &'a str,
    pub accept_confirm_label: &'a str,
    pub stale: bool,
    pub stale_sentence: &'a str,
    pub empty_reply: bool,
    pub deferred_notice: &'a str,
    pub has_existing_brief: bool,
    pub brief_off: bool,
    pub brief_line_indices: &'a [usize],
    pub total_days: usize,
    pub pending_id: Option<i64>,
    pub pending_meta: Option<&'a PendingSheetMeta>,
    pub extra_action_text: &'a str,
    pub extra_action_enabled: bool,
    pub close_enabled: bool,
    pub close_disabled_reason: &'a str,
    pub host: &'a str,
    pub model: &'a str,
    pub batch: Option<Value>,
    pub batch_confirm: bool,
}

impl ProjectDigestSheetView<'_> {
    pub fn to_json(&self) -> String {
        let lines: Vec<Value> = self
            .lines
            .iter()
            .map(|line| {
                json!({
                    "index": line.index,
                    "depth": line.depth,
                    "text": line.text,
                    "marker": "",
                    "scheduled": "",
                    "badge": line.badge,
                    "citations": line.citations,
                    "note": line.note,
                })
            })
            .collect();
        let body = if self.mode == "result"
            && !self.lines.is_empty()
            && !self.stale
            && !self.empty_reply
            && self.batch.is_none()
        {
            "tree"
        } else {
            ""
        };
        let mut value = json!({
            "active": true,
            "kind": self.kind,
            "feature": lognotes_core::ai::project_digest::FEATURE_ID,
            "generation": self.generation,
            "mode": self.mode,
            "title": self.title,
            "page_name": self.page_name,
            "full_warning": self.full_warning,
            "sentence": self.sentence,
            "confirm_line": self.confirm_line,
            "confirm_send_label": self.confirm_send_label,
            "confirm_back": self.confirm_back,
            "error": self.error,
            "raw": self.raw,
            "hint": self.hint,
            "full": self.full,
        });
        let counters = json!({
            "dropped": self.dropped,
            "capped_output": self.capped_output,
            "truncated_blocks": self.truncated_input.blocks,
            "truncated_days": self.truncated_input.days,
        });
        let tail = json!({
            "body": body,
            "body_kind": if self.kind == "pending" { "pending" } else { "" },
            "fixture_text": "",
            "lines": lines,
            "selected_count": self.lines.len(),
            "total_count": self.lines.len(),
            "accept_label": "Accept",
            "cancel_label": "Cancel",
            "pending_id": self.pending_id,
            "warning_text": self.warning_text,
            "accept_confirm_label": self.accept_confirm_label,
            "stale": self.stale,
            "stale_sentence": self.stale_sentence,
            "empty_reply": self.empty_reply,
            "deferred_notice": self.deferred_notice,
            "has_existing_brief": self.has_existing_brief,
            "brief_off": self.brief_off,
            "brief_line_indices": self.brief_line_indices,
            "total_days": self.total_days,
            "extra_action_text": self.extra_action_text,
            "extra_action_enabled": self.extra_action_enabled,
            "close_enabled": self.close_enabled,
            "close_disabled_reason": self.close_disabled_reason,
            "batch": self.batch,
            "batch_confirm": self.batch_confirm,
            "host": self.host,
            "model": self.model,
        });
        if let Some(object) = value.as_object_mut() {
            object.insert("counters".to_string(), counters);
            if let Some(tail_object) = tail.as_object() {
                for (key, item) in tail_object {
                    object.insert(key.clone(), item.clone());
                }
            }
        }
        if let (Some(object), Some(meta)) = (value.as_object_mut(), self.pending_meta) {
            object.insert("created_at".to_string(), json!(meta.created_at));
            object.insert("expires_at".to_string(), json!(meta.expires_at));
            object.insert("ready_label".to_string(), json!(meta.ready_label));
            object.insert("expires_label".to_string(), json!(meta.expires_label));
        }
        value.to_string()
    }
}

fn parse_time(text: &str) -> Option<DateTime<Local>> {
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|stamp| stamp.with_timezone(&Local))
}

fn relative_past(text: &str, now: DateTime<Local>) -> String {
    let Some(when) = parse_time(text) else {
        return "just now".to_string();
    };
    let seconds = (now - when).num_seconds().max(0);
    if seconds < 60 {
        "just now".to_string()
    } else if seconds < 3600 {
        format!("{} minute{} ago", seconds / 60, plural(seconds / 60))
    } else if seconds < 86_400 {
        format!("{} hour{} ago", seconds / 3600, plural(seconds / 3600))
    } else {
        format!("{} day{} ago", seconds / 86_400, plural(seconds / 86_400))
    }
}

fn expires_phrase(text: &str, now: DateTime<Local>) -> String {
    let Some(when) = parse_time(text) else {
        return "expires soon".to_string();
    };
    let seconds = (when - now).num_seconds();
    if seconds <= 0 {
        return "expired".to_string();
    }
    if seconds < 86_400 || when.date_naive() == now.date_naive() {
        return "expires today".to_string();
    }
    let days = (when.date_naive() - now.date_naive()).num_days();
    format!("expires in {days} day{}", plural(days))
}

fn plural(count: i64) -> &'static str {
    if count == 1 { "" } else { "s" }
}

fn history_line(history: &RunHistory, now: DateTime<Local>) -> String {
    let Some(attempt) = history.last_attempt.as_deref() else {
        return "No runs yet.".to_string();
    };
    let attempt_text = format_event_time(attempt, now);
    match history.last_success.as_deref() {
        Some(success) => format!(
            "Last attempt {} · last success {}",
            attempt_text,
            format_event_time(success, now)
        ),
        None => format!("Last attempt {attempt_text} · no success yet"),
    }
}

fn format_event_time(text: &str, now: DateTime<Local>) -> String {
    let Some(when) = parse_time(text) else {
        return text.to_string();
    };
    let today = now.date_naive();
    let date = when.date_naive();
    let day = if date == today {
        "today".to_string()
    } else if date == today - Duration::days(1) {
        "yesterday".to_string()
    } else {
        format!("{} {}", date.day(), month_label(date.month()))
    };
    format!("{day} {}", when.format("%H:%M"))
}

fn schedule_json(feature: &Feature, feature_settings: &settings::FeatureSettings) -> Option<Value> {
    let _ = feature;
    let schedule = feature_settings.schedule.as_ref()?;
    let summary = match schedule.mode {
        lognotes_core::ai::ScheduleMode::Off | lognotes_core::ai::ScheduleMode::Manual => {
            "Runs only when you start it.".to_string()
        }
        lognotes_core::ai::ScheduleMode::Daily => {
            format!("Runs daily at {} and sends without asking.", schedule.time)
        }
        lognotes_core::ai::ScheduleMode::Weekly => {
            let day = match schedule.day {
                lognotes_core::ai::DayOfWeek::Monday => "Monday",
                lognotes_core::ai::DayOfWeek::Tuesday => "Tuesday",
                lognotes_core::ai::DayOfWeek::Wednesday => "Wednesday",
                lognotes_core::ai::DayOfWeek::Thursday => "Thursday",
                lognotes_core::ai::DayOfWeek::Friday => "Friday",
                lognotes_core::ai::DayOfWeek::Saturday => "Saturday",
                lognotes_core::ai::DayOfWeek::Sunday => "Sunday",
            };
            format!(
                "Runs weekly on {day} at {} and sends without asking.",
                schedule.time
            )
        }
    };
    Some(json!({
        "mode": schedule.mode.as_str(),
        "day": schedule.day.as_str(),
        "time": schedule.time,
        "summary": summary,
    }))
}

pub(crate) fn store_state(store: &Store) -> String {
    let now_local = Local::now();
    let now_utc = now_local
        .with_timezone(&Utc)
        .to_rfc3339_opts(SecondsFormat::Secs, true);
    let loaded = settings::load(store).unwrap_or_else(|_| settings::defaults());
    let pending_runs = store
        .ai_pending_runs_unexpired(&now_utc)
        .unwrap_or_default();
    let proposals = store.ai_proposals_unexpired(&now_utc).unwrap_or_default();
    let runs = store.ai_run_log().unwrap_or_default();
    let run_by_id: std::collections::HashMap<i64, &RunLogRow> =
        runs.iter().map(|row| (row.id, row)).collect();

    let pending_json: Vec<Value> = pending_runs
        .iter()
        .map(|pending| {
            let title = feature_by_id(&pending.feature)
                .map(|feature| feature.title)
                .unwrap_or(pending.feature.as_str());
            let period_label = format_period_label(&pending.feature, &pending.period);
            let subject_name = pending
                .subject_id
                .and_then(|id| store.page(id).ok().map(|page| page.name));
            let subtitle = subject_name.clone().unwrap_or_else(|| period_label.clone());
            let run = run_by_id.get(&pending.run_id).copied();
            json!({
                "id": pending.id,
                "run_id": pending.run_id,
                "feature": pending.feature,
                "title": title,
                "period": pending.period,
                "period_label": period_label,
                "subject_id": pending.subject_id,
                "subject_name": subject_name,
                "label": format!("{title} · {subtitle}"),
                "sentence": run.map(|row| row.sentence.clone()).unwrap_or_default(),
                "dropped": run.map(|row| row.dropped).unwrap_or(0),
                "capped_output": run.map(|row| row.capped_output).unwrap_or(0),
                "truncated_blocks": run.map(|row| row.truncated_input_blocks).unwrap_or(0),
                "truncated_days": run.map(|row| row.truncated_input_days).unwrap_or(0),
                "created_at": pending.created_at,
                "expires_at": pending.expires_at,
                "ready_label": format!("Ready {}", relative_past(&pending.created_at, now_local)),
                "expires_label": expires_phrase(&pending.expires_at, now_local),
            })
        })
        .collect();

    let mut descriptors = canonical_features();
    if include_fixture() {
        descriptors.push(fixture_feature());
    }
    let features_json: Vec<Value> = descriptors
        .iter()
        .map(|feature| {
            let feature_settings = settings::load_feature(store, feature)
                .unwrap_or_else(|_| settings::default_feature_settings(feature));
            let badge_count = store.ai_badge_count(feature.id, &now_utc).unwrap_or(0);
            let pending_run_count = pending_runs
                .iter()
                .filter(|row| row.feature == feature.id)
                .count();
            let proposal_count = proposals
                .iter()
                .filter(|row| row.feature == feature.id)
                .count();
            let pending_count = pending_run_count + proposal_count;
            let history = run_history(&runs, feature.id, None);
            let settings_json: Vec<Value> = feature
                .settings
                .iter()
                .map(|spec| {
                    let value = if spec.kind == lognotes_core::ai::SettingKind::Schedule {
                        feature_settings
                            .schedule
                            .as_ref()
                            .map(|schedule| {
                                json!({
                                    "mode": schedule.mode.as_str(),
                                    "day": schedule.day.as_str(),
                                    "time": schedule.time,
                                })
                            })
                            .unwrap_or_else(|| spec.default.clone())
                    } else {
                        feature_settings
                            .values
                            .get(&spec.key)
                            .cloned()
                            .unwrap_or_else(|| spec.default.clone())
                    };
                    let mut item = spec.to_json(value);
                    if feature.id == lognotes_core::ai::project_digest::FEATURE_ID
                        && spec.kind == lognotes_core::ai::SettingKind::Schedule
                        && let Some(object) = item.as_object_mut()
                    {
                        let mode = feature_settings
                            .schedule
                            .as_ref()
                            .map(|schedule| schedule.mode);
                        let description = match mode {
                            Some(lognotes_core::ai::ScheduleMode::Daily) => {
                                "Runs daily at the chosen time and sends without asking."
                            }
                            Some(lognotes_core::ai::ScheduleMode::Weekly) => {
                                "Runs weekly on the chosen day and sends without asking."
                            }
                            _ => "Runs only when you start it.",
                        };
                        object.insert(
                            "description".to_string(),
                            json!(description),
                        );
                    }
                    item
                })
                .collect();
            let schedule = schedule_json(feature, &feature_settings);
            let mut value = json!({
                "id": feature.id,
                "title": feature.title,
                "blurb": feature.blurb,
                "leaves_the_machine": feature.leaves_the_machine,
                "default_model_hint": feature.default_model_hint,
                "badge_source": feature.badge_source.as_str(),
                "schedulable": feature.schedulable(),
                "enabled": feature_settings.enabled,
                "active": loaded.enabled && feature_settings.enabled,
                "model": feature_settings.model,
                "session_id": feature_settings.session_id,
                "badge_count": badge_count,
                "pending_run_count": pending_run_count,
                "proposal_count": proposal_count,
                "pending_count": pending_count,
                "settings": settings_json,
                "schedule": schedule,
                "history": {
                    "last_attempt": history.last_attempt,
                    "last_success": history.last_success,
                    "line": history_line(&history, now_local),
                },
            });
            if feature.id == lognotes_core::ai::project_digest::FEATURE_ID {
                let ids = lognotes_core::ai::project_digest::opt_in_ids(store).unwrap_or_default();
                let projects: Vec<Value> = ids
                    .iter()
                    .filter_map(|id| store.page(*id).ok())
                    .map(|page| {
                        json!({
                            "id": page.id,
                            "name": page.name,
                            "history": lognotes_core::ai::project_digest::history_line(&runs, page.id),
                        })
                    })
                    .collect();
                let removed = lognotes_core::ai::project_digest::reconciled_removed(store)
                    .unwrap_or(0);
                if let Some(object) = value.as_object_mut() {
                    object.insert("opted_in_projects".to_string(), json!(projects));
                    object.insert("reconciliation_removed".to_string(), json!(removed));
                    object.insert("projects_setting".to_string(), json!(ids));
                }
            }
            value
        })
        .collect();

    json!({
        "enabled": loaded.enabled,
        "language": loaded.language.as_str(),
        "confirm_before_send": loaded.confirm_before_send,
        "pending_total": pending_runs.len() + proposals.len(),
        "pending_runs": pending_json,
        "features": features_json,
    })
    .to_string()
}

// ----- provider probe ----------------------------------------------------------------------

pub(crate) fn probe_async(queue: CxxQtThread<Journal>) {
    std::thread::spawn(move || {
        let outcome = probe_now();
        let _ = queue.queue(move |journal: Pin<&mut Journal>| {
            journal.apply_ai_probe(&outcome.0, &outcome.1)
        });
    });
}

fn probe_now() -> (String, String) {
    let Some(path) = config_path() else {
        return (
            "failed".to_string(),
            "no data folder is configured".to_string(),
        );
    };
    let config = match Config::load(&path) {
        Ok(config) => config,
        Err(error) => return ("failed".to_string(), error.to_string()),
    };
    match ai::probe(&config) {
        Ok(probe) => (
            "ok".to_string(),
            format!("Connected · {} ms", probe.latency_ms),
        ),
        Err(error) => ("failed".to_string(), error.note()),
    }
}

// ----- review sheet ------------------------------------------------------------------------

pub(crate) fn sheet_closed() -> String {
    json!({"active": false}).to_string()
}

pub(crate) fn pending_sheet(store: &Store, id: i64, generation: u64) -> String {
    let Some(pending) = store.ai_pending_run(id).ok().flatten() else {
        return sheet_closed();
    };
    let now = Local::now();
    let title = feature_by_id(&pending.feature)
        .map(|feature| feature.title)
        .unwrap_or(pending.feature.as_str());
    let period_label = format_period_label(&pending.feature, &pending.period);
    let subject_name = pending
        .subject_id
        .and_then(|page_id| store.page(page_id).ok().map(|page| page.name));
    let subtitle = subject_name.unwrap_or_else(|| period_label.clone());
    let runs = store.ai_run_log().unwrap_or_default();
    let run = runs.iter().find(|row| row.id == pending.run_id);
    let sentence = run.map(|row| row.sentence.clone()).unwrap_or_default();
    let dropped = run.map(|row| row.dropped).unwrap_or(0);
    let capped = run.map(|row| row.capped_output).unwrap_or(0);
    let truncated_blocks = run.map(|row| row.truncated_input_blocks).unwrap_or(0);
    let truncated_days = run.map(|row| row.truncated_input_days).unwrap_or(0);
    if pending.feature == "day_close"
        && let Some(payload) =
            lognotes_core::ai::day_close::DayClosePayload::decode(&pending.payload)
    {
        let roots =
            lognotes_core::ai::day_close::close_roots(store, &payload.date).unwrap_or_default();
        let warning = if roots.len() == 1 {
            lognotes_core::ai::day_close::replacement_warning(store, &payload.date, roots[0])
                .ok()
                .flatten()
        } else {
            None
        };
        let standup = lognotes_core::ai::day_close::DayCloseSettings::from_store(store)
            .map(|settings| settings.standup)
            .unwrap_or(true);
        let meta = PendingSheetMeta {
            created_at: pending.created_at.clone(),
            expires_at: pending.expires_at.clone(),
            ready_label: format!("Ready {}", relative_past(&pending.created_at, now)),
            expires_label: expires_phrase(&pending.expires_at, now),
        };
        return DayCloseSheetView {
            kind: "pending",
            generation,
            date: &payload.date,
            mode: "result",
            sentence: &sentence,
            confirm_line: "",
            error: "",
            raw: "",
            hint: false,
            lines: &payload.lines,
            dropped,
            capped_output: capped,
            all_sections_enabled: payload.all_sections_enabled,
            warning,
            standup,
            pending_id: Some(pending.id),
            pending_meta: Some(meta),
        }
        .to_json();
    }
    if pending.feature == lognotes_core::ai::weekly_review::FEATURE_ID
        && let Some(payload) =
            lognotes_core::ai::weekly_review::WeeklyPayload::decode(&pending.payload)
    {
        let roots =
            lognotes_core::ai::weekly_review::week_roots(store, &payload.week).unwrap_or_default();
        let warning = if roots.len() == 1 {
            lognotes_core::ai::weekly_review::replacement_warning(store, &payload.week, roots[0])
                .ok()
                .flatten()
        } else {
            None
        };
        let proposal = payload.proposal();
        let lines = proposal.sheet_lines();
        let (host, model) =
            feature_destination(store, lognotes_core::ai::weekly_review::FEATURE_ID);
        let meta = PendingSheetMeta {
            created_at: pending.created_at.clone(),
            expires_at: pending.expires_at.clone(),
            ready_label: format!("Ready {}", relative_past(&pending.created_at, now)),
            expires_label: expires_phrase(&pending.expires_at, now),
        };
        return WeeklySheetView {
            kind: "pending",
            generation,
            mode: "result",
            week: &payload.week,
            week_choice: "",
            sentence: &payload.sentence,
            confirm_line: "",
            confirm_send_label: "",
            confirm_back: false,
            error: "",
            raw: "",
            hint: false,
            week_switch: false,
            lines: &lines,
            dropped: payload.dropped,
            capped_output: payload.capped_output,
            truncated_input: lognotes_core::ai::TruncatedInput {
                blocks: payload.truncated_input_blocks,
                days: payload.truncated_input_days,
            },
            warning,
            partial_notice: &payload.partial_notice,
            partial_always: payload.partial_always,
            draft: None,
            pending_id: Some(pending.id),
            pending_meta: Some(meta),
            host: &host,
            model: &model,
        }
        .to_json();
    }
    json!({
        "active": true,
        "kind": "pending",
        "generation": generation,
        "mode": "result",
        "title": format!("{title} · {subtitle}"),
        "sentence": sentence,
        "confirm_line": "",
        "error": "",
        "raw": "",
        "counters": {
            "dropped": dropped,
            "capped_output": capped,
            "truncated_blocks": truncated_blocks,
            "truncated_days": truncated_days,
        },
        "body": "fixture",
        "body_kind": "pending",
        "fixture_text": if sentence.is_empty() { "Prepared result waiting for review." } else { sentence.as_str() },
        "lines": [],
        "selected_count": 0,
        "total_count": 0,
        "accept_label": "Accept",
        "cancel_label": "Cancel",
        "pending_id": pending.id,
        "feature": pending.feature,
        "created_at": pending.created_at,
        "expires_at": pending.expires_at,
        "ready_label": format!("Ready {}", relative_past(&pending.created_at, now)),
        "expires_label": expires_phrase(&pending.expires_at, now),
    })
    .to_string()
}

// ----- fixture sheet and fixture actions (driver/livetest only) ----------------------------

#[cfg(feature = "driver")]
pub(crate) fn fixture_sheet(command: &str, provider: &ProviderView) -> String {
    let generation = 1u64;
    let host = if provider.host.is_empty() {
        "opencode.ai"
    } else {
        provider.host.as_str()
    };
    let model = if provider.model.is_empty() {
        "deepseek-v4.1-flash"
    } else {
        provider.model.as_str()
    };
    match command {
        "confirm" => json!({
            "active": true,
            "kind": "fixture",
            "generation": generation,
            "mode": "confirm",
            "title": "Day close · 22 Dec 2026",
            "sentence": "",
            "confirm_line": format!("Sending 42 blocks from 2026-12-22 to 2026-12-28 to {host} · {model}."),
            "error": "",
            "raw": "",
            "counters": {"dropped": 0, "capped_output": 0, "truncated_blocks": 0, "truncated_days": 0},
            "body": "tree",
            "fixture_text": "",
            "lines": [],
            "selected_count": 0,
            "total_count": 0,
            "accept_label": "Accept",
            "cancel_label": "Cancel",
            "pending_id": null,
        }).to_string(),
        "confirm_result" => fixture_result(generation),
        "counters" => json!({
            "active": true,
            "kind": "fixture",
            "generation": generation,
            "mode": "result",
            "title": "Day close · 22 Dec 2026",
            "sentence": "Closed the day.",
            "confirm_line": "",
            "error": "",
            "raw": "",
            "counters": {"dropped": 2, "capped_output": 1, "truncated_blocks": 3, "truncated_days": 2},
            "body": "fixture",
            "fixture_text": "A feature-owned body.",
            "lines": [],
            "selected_count": 0,
            "total_count": 0,
            "accept_label": "Accept",
            "cancel_label": "Cancel",
            "pending_id": null,
        }).to_string(),
        "counters_days_zero" => json!({
            "active": true,
            "kind": "fixture",
            "generation": generation,
            "mode": "result",
            "title": "Day close · 22 Dec 2026",
            "sentence": "Closed the day.",
            "confirm_line": "",
            "error": "",
            "raw": "",
            "counters": {"dropped": 0, "capped_output": 0, "truncated_blocks": 3, "truncated_days": 0},
            "body": "fixture",
            "fixture_text": "A feature-owned body.",
            "lines": [],
            "selected_count": 0,
            "total_count": 0,
            "accept_label": "Accept",
            "cancel_label": "Cancel",
            "pending_id": null,
        }).to_string(),
        "error" => json!({
            "active": true,
            "kind": "fixture",
            "generation": generation,
            "mode": "error",
            "title": "Day close · 22 Dec 2026",
            "sentence": "",
            "confirm_line": "",
            "error": "the model refused the credentials (401): bad key",
            "raw": "{\"error\":\"bad key\"}",
            "counters": {"dropped": 0, "capped_output": 0, "truncated_blocks": 0, "truncated_days": 0},
            "body": "fixture",
            "fixture_text": "",
            "lines": [],
            "selected_count": 0,
            "total_count": 0,
            "accept_label": "Accept",
            "cancel_label": "Cancel",
            "pending_id": null,
        }).to_string(),
        "tree" => json!({
            "active": true,
            "kind": "fixture",
            "generation": generation,
            "mode": "result",
            "title": "Preview feature · 22 Dec 2026",
            "sentence": "Closed the day.",
            "confirm_line": "",
            "error": "",
            "raw": "",
            "counters": {"dropped": 0, "capped_output": 0, "truncated_blocks": 0, "truncated_days": 0},
            "body": "tree",
            "fixture_text": "",
            "lines": [
                {"index": 0, "depth": 0, "text": "Parent task", "marker": "TODO", "scheduled": "2026-12-30", "badge": "new", "citations": ["2026-12-27", "2026-12-28"]},
                {"index": 1, "depth": 1, "text": "Child task", "marker": "", "scheduled": "", "badge": "", "citations": []},
                {"index": 2, "depth": 0, "text": "Second root", "marker": "", "scheduled": "", "badge": "", "citations": []}
            ],
            "selected_count": 3,
            "total_count": 3,
            "accept_label": "Accept",
            "cancel_label": "Cancel",
            "pending_id": null,
        }).to_string(),
        "body" => json!({
            "active": true,
            "kind": "fixture",
            "generation": generation,
            "mode": "result",
            "title": "Day close · 22 Dec 2026",
            "sentence": "A feature-owned body in the shared frame.",
            "confirm_line": "",
            "error": "",
            "raw": "",
            "counters": {"dropped": 0, "capped_output": 0, "truncated_blocks": 0, "truncated_days": 0},
            "body": "fixture",
            "fixture_text": "Editable rows, pickers and greyed duplicates belong to feature-owned bodies.",
            "lines": [],
            "selected_count": 0,
            "total_count": 1,
            "accept_label": "Accept",
            "cancel_label": "Cancel",
            "pending_id": null,
        }).to_string(),
        "empty" => json!({
            "active": true,
            "kind": "fixture",
            "generation": generation,
            "mode": "result",
            "title": "Day close · 22 Dec 2026",
            "sentence": "Nothing to close on this day.",
            "confirm_line": "",
            "error": "",
            "raw": "",
            "counters": {"dropped": 0, "capped_output": 0, "truncated_blocks": 0, "truncated_days": 0},
            "body": "",
            "fixture_text": "",
            "lines": [],
            "selected_count": 0,
            "total_count": 0,
            "accept_label": "Accept",
            "cancel_label": "Cancel",
            "pending_id": null,
        }).to_string(),
        _ => sheet_closed(),
    }
}

#[cfg(feature = "driver")]
pub(crate) fn fixture_result(generation: u64) -> String {
    json!({
        "active": true,
        "kind": "fixture",
        "generation": generation,
        "mode": "result",
        "title": "Day close · 22 Dec 2026",
        "sentence": "Closed the day.",
        "confirm_line": "",
        "error": "",
        "raw": "",
        "counters": {"dropped": 0, "capped_output": 0, "truncated_blocks": 0, "truncated_days": 0},
        "body": "tree",
        "fixture_text": "",
        "lines": [
            {"index": 0, "depth": 0, "text": "Parent task", "marker": "TODO", "scheduled": "2026-12-30", "badge": "", "citations": []},
            {"index": 1, "depth": 1, "text": "Child task", "marker": "", "scheduled": "", "badge": "", "citations": []}
        ],
        "selected_count": 2,
        "total_count": 2,
        "accept_label": "Accept",
        "cancel_label": "Cancel",
        "pending_id": null,
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use lognotes_core::ai::parse;

    fn proposal() -> DumpProposal {
        DumpProposal::new(
            "call the dentist".to_string(),
            parse(
                r#"{"children":[{"text":"call the dentist","marker":"TODO","scheduled":"2026-12-01"}]}"#,
                200,
            )
            .expect("a parsed tree"),
        )
    }

    #[test]
    fn a_ready_state_projects_the_flat_pre_order_lines() {
        let text = state_ready(7, &proposal());
        let value: Value = serde_json::from_str(&text).expect("state is JSON");
        assert_eq!(value["ready"], true);
        assert_eq!(value["sheet"]["generation"], 7);
        assert_eq!(value["sheet"]["lines"][0]["index"], 0);
        assert_eq!(value["sheet"]["lines"][0]["depth"], 0);
        assert_eq!(value["sheet"]["lines"][0]["text"], "call the dentist");
        assert_eq!(value["sheet"]["lines"][0]["marker"], "TODO");
        assert_eq!(value["sheet"]["lines"][0]["scheduled"], "2026-12-01");
    }

    #[test]
    fn an_error_state_carries_the_sentence_and_the_raw_reply() {
        let value: Value =
            serde_json::from_str(&state_error("the model refused", "nope")).expect("state is JSON");
        assert_eq!(value["error"], "the model refused");
        assert_eq!(value["raw"], "nope");
        assert_eq!(value["pending"], false);
        assert_eq!(value["sheet"], Value::Null);
    }
}
