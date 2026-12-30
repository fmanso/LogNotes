//! The model adapter behind Dump and sort and the shared AI foundation: one request shape, one reply
//! shape, one settings schema, one persistence layer and one set of scheduling rules. The transport
//! stays private so nothing above this crate names `ureq`.

mod client;
pub mod composite;
mod config;
pub mod day_close;
mod dump;
pub mod persistence;
pub mod project_digest;
pub mod registry;
pub mod request;
pub mod schedule;
pub mod settings;
pub mod validation;
pub mod weekly_review;

pub use client::{ChatRequest, FetchError, Message, Role, complete};
pub use composite::{CompositeOp, CompositeOutcome, PageRef};
pub use config::{Config, ConfigError, JsonMode, Session};
pub use day_close::{
    DayCloseLine, DayCloseParseError, DayClosePayload, DayCloseProposal, DayCloseScope,
    DayCloseSettings, DayCloseSource, Home, ReplaceWarning, Section, SourceKind, StandupText,
    WrittenClose, clean_standup_line, close_output_hash, close_roots, close_subtree_hash,
    normalize_standup_text, replacement_warning, source_hash, standup_from_proposal,
    standup_from_root, standup_sentence, validate_reply, write_close,
};
pub use dump::{
    DumpProposal, Line, MAX_DEPTH, MAX_NODES, MAX_SOURCE_BYTES, ParseError, ParsedDump,
    SourceError, check_source, interpret, interpret_with_language, parse, request,
    request_with_language,
};
pub use persistence::{
    DedupInput, DedupRecord, DedupState, NewPendingRun, NewProposal, NewRunLog, PendingRunRow,
    ProposalRow, RunLogRow, RunOutcome, hash_text,
};
pub use registry::{
    BadgeSource, Cadence, Feature, SettingKind, SettingSpec, bundled_prompt, canonical_features,
    feature_by_id, fixture_feature,
};
pub use request::{Probe, build_request, feature_request, language_line, probe};
pub use schedule::{
    DayOfWeek, DueContext, DueDecision, NotDueReason, OtherReason, RunHistory, ScheduleConfig,
    ScheduleMode, accepted_output_stands_in, backoff_delay, billed_attempts, due, has_accepted,
    latest_accepted, period_satisfied, run_history, schedule_period, schedule_period_for_feature,
    slot_consumed,
};
pub use settings::{AiSettings, FeatureSettings, Language, feature_active, feature_enabled};
pub use validation::{
    CitableBlock, CitableScope, CitationError, Citations, TrimmedContext, TruncatedInput,
    Validation, apply_entry_cap, apply_output_cap, assemble_scope, context_omitted_sentence,
    numbered, resolve_citations, trim_context,
};

pub(crate) const MAX_RAW_BYTES: usize = 8 * 1024;

pub(crate) fn truncate_at(text: &str, limit: usize) -> &str {
    if text.len() <= limit {
        return text;
    }
    let mut end = limit;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}
