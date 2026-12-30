//! LogNotes' model and store.
//!
//! Owns pages, blocks, sibling order, and the durable state behind them. No Qt, no UI: the
//! `lognotes-qt` crate calls in here and never the other way round.
//!
//! See `lognotes-core/SPEC.md` for the contract this implements.

pub mod ai;
pub mod asset;
pub mod board;
pub mod code;
mod error;
pub mod export;
#[cfg(feature = "driver")]
mod legacy_seed;
pub mod markdown;
mod model;
mod order;
pub mod project;
mod store;
mod text;

pub use ai::{
    BadgeSource, Cadence, ChatRequest, CitableBlock, CitableScope, CitationError, Citations,
    CompositeOp, CompositeOutcome, Config, ConfigError, DedupInput, DedupRecord, DedupState,
    DumpProposal, FetchError, JsonMode, Line, Message, NewPendingRun, NewProposal, NewRunLog,
    PageRef, ParseError, ParsedDump, PendingRunRow, Probe, ProposalRow, Role, RunLogRow,
    RunOutcome, Session, SourceError, TruncatedInput, Validation,
};
pub use asset::{
    Asset, BlockImage, ImageInfo, MAX_IMAGE_BYTES, MAX_IMAGE_PIXELS,
    extension_of as asset_extension, validate_image,
};
pub use board::{Board, CardBlock, EMPTY_DOCUMENT};
pub use error::{Error, Result};
pub use export::{ImportMode, Moved, export_markdown, import_markdown};
#[cfg(feature = "driver")]
pub use legacy_seed::seed_legacy_doing_database;
pub use model::{
    AgendaRow, BlockHit, BlockRow, CatalogPage, CompletionMatches, DayMode, JournalDay, Marker,
    NOTE_SIZE_DEFAULT, NOTE_SIZE_MAX, NOTE_SIZE_MIN, NewBlock, Page, PageKind,
    REMOTE_CALENDAR_OFFSET_LIMIT, ReferenceKind, ReferenceRow, RemoteCalendar,
    RemoteCalendarCounts, RemoteCalendarDay, RemoteForecast, RemoteQuarter, Renamed, SearchResults,
    is_overdue, note_size_from_setting,
};
pub use order::key_between;
pub use project::{
    BlockRef, Brief, BriefItem, ConsolidationRequest, ConsolidationResult, DigestInfo,
    ExpectedBase, ProjectContext, ProjectSource, TaskRef, TaskToCreate, TaskUpdate, TimelineEntry,
};
pub use store::{ReplaceBlock, Replaced, Store, is_date_name, quarter_of};
