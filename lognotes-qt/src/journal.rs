//! The bridge between the journal column and `lognotes-core`.
//!
//! The store lives on one worker thread, which owns the connection for its whole life. QML calls
//! invokables on the GUI thread; those send commands to the worker, and the worker queues the resulting
//! rows back onto the GUI thread before touching the model. Nothing here holds a `Connection`, so the
//! view cannot reach the database even by accident.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::OnceLock;
use std::sync::mpsc::{self, Sender};
use std::thread;

use cxx_qt::{CxxQtThread, CxxQtType, Threading};
use cxx_qt_lib::{QByteArray, QModelIndex, QString, QUrl, QVariant};
use fs2::FileExt;
use lognotes_core::markdown::{self, LinkKind};
use lognotes_core::{
    AgendaRow, BlockRow, Board, DayMode, ImportMode, JournalDay, Marker, ReferenceKind,
    ReferenceRow, RemoteCalendar, RemoteForecast, RemoteQuarter, ReplaceBlock, SearchResults,
    Store, is_overdue,
};

use serde_json::json;

use crate::ai;
use crate::diagram::{Diagrams, Drawn};
use crate::images::{ImageCache, Picture, pictures_json};
use crate::theme::{self, ResolvedTheme};
use lognotes_core::ai::project_digest;
use lognotes_core::ai::weekly_review;
use qobject::{Journal, QHash_i32_QByteArray, Role};

/// Where the database lives, set by `main` before the window loads.
static DATABASE_PATH: OnceLock<PathBuf> = OnceLock::new();
/// A failure that happened before the window could be created, such as a Windows data move that could
/// not complete. The model shows it instead of opening an empty graph.
static STARTUP_ERROR: OnceLock<String> = OnceLock::new();

#[path = "journal_day_close.rs"]
mod day_close;
#[path = "journal_digest.rs"]
mod digest;
#[path = "journal_snapshot.rs"]
mod snapshot;
#[path = "journal_weekly.rs"]
mod weekly;
#[path = "journal_worker.rs"]
mod worker;

use snapshot::*;
use worker::*;

pub fn set_database_path(path: impl Into<PathBuf>) {
    let _ = DATABASE_PATH.set(path.into());
}

pub(crate) fn database_path() -> Option<&'static Path> {
    DATABASE_PATH.get().map(PathBuf::as_path)
}

pub fn set_startup_error(message: impl Into<String>) {
    let _ = STARTUP_ERROR.set(message.into());
}

/// Take the one writer lock for a data folder. The OS releases it when the returned handle is dropped,
/// including when the process crashes, so there is no stale file for a person to remove.
pub fn lock_data_folder(database: &Path) -> std::io::Result<File> {
    let name = database
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("lognotes.db");
    let path = database.with_file_name(format!("{name}.lock"));
    let file = std::fs::OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .open(path)?;
    file.try_lock_exclusive()?;
    Ok(file)
}

/// How many days each lazy chunk of the column covers.
const CHUNK_DAYS: u32 = 14;

/// How far ahead the agenda looks. The rule itself lives in `lognotes`.
const AGENDA_HORIZON_DAYS: u32 = 7;

/// How many recently opened pages the sidebar remembers.
const SIDEBAR_RECENT: usize = 8;

/// How many page names and how many blocks the quick switcher previews for one query.
const SEARCH_PAGES: usize = 5;
const SEARCH_BLOCKS: usize = 20;

/// How many the full results view asks for: the preview's caps are what it exists to lift.
const ALL_PAGES: usize = 50;
const ALL_BLOCKS: usize = 500;

/// How many names the `[[` and `#` completion menus show at once; the rest are counted, not hidden.
const COMPLETION_LIMIT: usize = 8;

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!(< QAbstractListModel >);
        type QAbstractListModel;

        include!("cxx-qt-lib/qmodelindex.h");
        type QModelIndex = cxx_qt_lib::QModelIndex;

        include!("cxx-qt-lib/qvariant.h");
        type QVariant = cxx_qt_lib::QVariant;

        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;

        include!("cxx-qt-lib/qhash.h");
        type QHash_i32_QByteArray = cxx_qt_lib::QHash<cxx_qt_lib::QHashPair_i32_QByteArray>;
    }

    #[qenum(Journal)]
    enum Role {
        Kind,
        Text,
        Depth,
        Date,
        BlockId,
        Placeholder,
        Marker,
        Scheduled,
        Source,
        Overdue,
        /// A read-only row's text as escaped HTML: styled, with the markdown's own marks dropped.
        Html,
        /// `file://` URL of a block's drawn mermaid diagram, empty when it has none.
        Diagram,
        /// One line explaining why a diagram could not be drawn.
        DiagramError,
        /// A block's images as a JSON array: alt, `file://` source, pixel size, stored flag.
        Images,
        /// Whether a block's children are folded away.
        Collapsed,
        /// Whether a block has any children.
        Foldable,
        /// How many direct children a block has.
        Children,
        /// The mode the row's journal day carries: "", "remote", or "office".
        DayMode,
        /// Whether the row's journal day has a block with text — written, in the fact's sense.
        Written,
        /// Whether a day heading or day page header has an `[ai] Day close` root.
        Closed,
    }

    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[base = QAbstractListModel]
        #[qproperty(QString, error)]
        #[qproperty(bool, ready)]
        #[qproperty(bool, can_undo)]
        #[qproperty(bool, can_redo)]
        #[qproperty(u64, revision)]
        /// The last search answer: `{"error", "query", "total", "hits"}`. `query` is the exact
        /// dispatched query the answer belongs to, so QML can gate the leading create/go-to row.
        #[qproperty(QString, hits)]
        /// The last completion answer: `{"kind", "query", "generation", "total", "names"}`.
        #[qproperty(QString, completion)]
        #[qproperty(QString, theme)]
        /// The note font's family, from the store's settings; empty means the app default.
        #[qproperty(QString, font_family)]
        /// Every theme as JSON, built-ins first, each with its resolved tokens, `isDark`, and
        /// density factor. The palette's single source, computed on the worker.
        #[qproperty(QString, themes)]
        /// The note text size in DIP, from the store's settings; 12 to 24, default 16.
        #[qproperty(i32, note_size)]
        #[qproperty(QString, view)]
        /// The query the full results in view answer; empty outside search.
        #[qproperty(QString, view_query)]
        /// The page or board in view, so the shell can title it and act on it; empty in the journal
        /// and in search.
        #[qproperty(QString, page_name)]
        /// The board's Excalidraw document; empty outside a board.
        #[qproperty(QString, board)]
        /// The block cards on the board as JSON, keyed by block id; empty outside a board.
        #[qproperty(QString, board_blocks)]
        /// A pending block-picker request as `{"mode":"add"|"relink","elementId":"…"}`, else empty.
        #[qproperty(QString, board_pick)]
        /// A block a board card asked to open, as `{"blockId","page","date"}`, else empty. QML turns
        /// it into a navigation step and then clears it.
        #[qproperty(QString, board_open)]
        /// The current calendar quarter's remote share, as a JSON object.
        #[qproperty(QString, remote_current)]
        /// The quarters that have written days, newest first, as a JSON array.
        #[qproperty(QString, remote_history)]
        /// The current quarter's forecast, as a JSON object.
        #[qproperty(QString, remote_forecast)]
        /// The cumulative fact over every quarter, as a JSON object.
        #[qproperty(QString, remote_totals)]
        /// The remote-work quarter calendar for the quarter the bridge has shifted to, as one JSON
        /// object echoing its offset, today, year, and quarter, with its counts and days.
        #[qproperty(QString, remote_calendar)]
        /// The mode of the day page in view: "", "remote", or "office".
        #[qproperty(QString, page_day_mode)]
        #[qproperty(i32, loaded_days)]
        #[qproperty(QString, sidebar)]
        #[qproperty(bool, page_favourite)]
        /// How many blocks explicitly link to the page in view; deletion is refused while nonzero.
        #[qproperty(i32, page_linked)]
        /// The pages and written days, as JSON, for the move picker and link completion.
        #[qproperty(QString, page_names)]
        /// The board pages' names, as JSON, for the New board dialog and the type mark.
        #[qproperty(QString, board_names)]
        /// The Dump and sort sheet as one JSON value: `ready`, `hint`, `pending`, `sheet`, `applying`,
        /// `error`, and `raw`.
        #[qproperty(QString, dump_state)]
        /// The one JSON value the AI sub-view renders: provider, general settings, features, pending.
        #[qproperty(QString, ai_state)]
        /// The shared AI review sheet state (pending results and the #101 livetest fixture).
        #[qproperty(QString, ai_sheet)]
        /// A freshly computed standup copy, as `{"text","sentence","source","nonce"}`.
        #[qproperty(QString, ai_copy)]
        /// A message the next sync should announce once (accessibility feedback).
        #[qproperty(QString, ai_announce)]
        #[qproperty(i32, focus_row)]
        /// What the settings page did last: "Copied to …", "Exported 3 pages…", or why it could not.
        #[qproperty(QString, note)]
        /// The build version, from `CARGO_PKG_VERSION`; shown in the About section.
        #[qproperty(QString, version)]
        /// The backups there are, newest first, as `[{"name": "…", "bytes": 1234, "kind": "…", "failedCheck": false, "path": "…"}]`.
        #[qproperty(QString, backups)]
        /// The persistent backup-check failure as `{"failed", "lastGood", "ceilingExceeded"}`, or empty.
        #[qproperty(QString, backup_warning)]
        /// Where a restore check stands: empty, "checking", "ok" (awaiting confirmation), or "failed".
        #[qproperty(QString, restore_check)]
        /// Why a restore check refused a copy; shown in the refusal dialog.
        #[qproperty(QString, restore_error)]
        /// Whether this instance may replace the live database: true once it holds the data-folder lock.
        #[qproperty(bool, can_restore)]
        /// Where the notes live, and the folder holding it — shown and opened from the settings page.
        #[qproperty(QString, data_path)]
        #[qproperty(QString, backup_path)]
        #[qproperty(QString, data_folder)]
        #[qproperty(QString, backup_folder)]
        /// The stored image count and total BLOB bytes, the materialisation cache bytes, and the
        /// backup copy count and total folder bytes. `-1` means unavailable, never zero.
        #[qproperty(i64, image_count)]
        #[qproperty(i64, image_bytes)]
        #[qproperty(i64, cache_bytes)]
        #[qproperty(i64, backup_count)]
        #[qproperty(i64, backup_bytes)]
        /// True while the settings storage figures are being recomputed off the GUI thread.
        #[qproperty(bool, storage_loading)]
        type Journal = super::JournalRust;

        #[cxx_override]
        #[rust_name = "row_count"]
        fn rowCount(&self, parent: &QModelIndex) -> i32;

        #[cxx_override]
        fn data(&self, index: &QModelIndex, role: i32) -> QVariant;

        #[cxx_override]
        #[rust_name = "role_names"]
        fn roleNames(&self) -> QHash_i32_QByteArray;

        /// Open the database and render the first chunk. Call again to retry after an error.
        #[qinvokable]
        fn start(self: Pin<&mut Self>);

        /// Append the previous chunk of journal days.
        #[qinvokable]
        fn load_more(self: Pin<&mut Self>);

        /// Fill the settings page: where everything is, and which backups exist.
        #[qinvokable]
        fn open_settings(self: Pin<&mut Self>);

        /// Write a backup now, in addition to the daily one.
        #[qinvokable]
        fn back_up_now(self: Pin<&mut Self>);

        /// Write every page and day as Markdown under `directory`.
        #[qinvokable]
        fn export_to(self: Pin<&mut Self>, directory: &QString);

        /// Read a Logseq 0.x folder — `journals/` and `pages/` — into the notes.
        #[qinvokable]
        fn import_from(self: Pin<&mut Self>, directory: &QString);

        /// Read a Logseq 0.x folder, clearing every block first.
        #[qinvokable]
        fn import_replace_all(self: Pin<&mut Self>, directory: &QString);

        /// Replace the notes with a backup file. The current database is saved before the swap.
        #[qinvokable]
        fn restore_backup(self: Pin<&mut Self>, path: &QString);

        /// Check a chosen backup with `quick_check` before offering the restore confirmation.
        #[qinvokable]
        fn check_backup(self: Pin<&mut Self>, path: &QString);

        /// Clear a restore check state after the dialog closes.
        #[qinvokable]
        fn clear_restore_check(self: Pin<&mut Self>);

        /// Whether exporting into `directory` would replace notes that are already there.
        #[qinvokable]
        fn folder_has_notes(self: Pin<&mut Self>, directory: &QString) -> bool;

        /// Persist the text of a block (or materialise a day's placeholder block).
        #[qinvokable]
        fn edit(self: Pin<&mut Self>, row: i32, text: &QString);

        /// Enter: persist the text, then split at `offset` into a new block.
        #[qinvokable]
        fn submit_block(self: Pin<&mut Self>, row: i32, offset: i32, text: &QString);

        /// Persist an edit and wait for the worker to commit it — used when the window closes, where a
        /// debounced save would otherwise be lost with the process.
        #[qinvokable]
        fn save_now(self: Pin<&mut Self>, row: i32, text: &QString);

        #[qinvokable]
        fn indent(self: Pin<&mut Self>, row: i32);

        #[qinvokable]
        fn outdent(self: Pin<&mut Self>, row: i32);

        /// Indent a block and write the text a slash command rewrote, as one undo step.
        #[qinvokable]
        fn indent_with_content(self: Pin<&mut Self>, row: i32, text: &QString);

        /// Outdent a block and write the text a slash command rewrote, as one undo step.
        #[qinvokable]
        fn outdent_with_content(self: Pin<&mut Self>, row: i32, text: &QString);

        #[qinvokable]
        fn remove(self: Pin<&mut Self>, row: i32);

        /// Paste an image-only clipboard into the block at `row`, at the caret in its live text.
        /// Answers the inserted reference's length in characters, 0 when the clipboard held no
        /// such image (the paste stays the editor's, as a text or image-plus-text clipboard has
        /// always done), or -1 when the image was refused here, before dispatch, so the typing
        /// it was carrying is never at risk from a snapshot rebuild.
        #[qinvokable]
        fn paste_image(self: Pin<&mut Self>, row: i32, text: &QString, caret: i32) -> i32;

        /// Attach image files dropped on the block at `row`, appended to its live text in drop
        /// order as one undo step. `paths` is a JSON array of local paths; a file that is not a
        /// bounded raster image is refused by name on the note line, the rest still land.
        #[qinvokable]
        fn attach_image_files(
            self: Pin<&mut Self>,
            row: i32,
            text: &QString,
            caret: i32,
            paths: &QString,
        );

        /// Why a file would be refused as an image, or empty when it would land. The shell asks
        /// before dispatching, so a refusal never costs the typing the command was carrying;
        /// the worker validates again when it reads the file.
        #[qinvokable]
        fn image_file_refusal(self: Pin<&mut Self>, path: &QString) -> QString;

        /// Attach the one file `/Image` picked, at the caret in the text the command rewrote.
        /// Answers the inserted reference's length in characters, computed from the alt as
        /// sanitised, so the shell can put the caret past it without guessing.
        #[qinvokable]
        fn attach_image_file(
            self: Pin<&mut Self>,
            row: i32,
            text: &QString,
            caret: i32,
            path: &QString,
        ) -> i32;

        /// Persist whether the block at `row` has its children folded.
        #[qinvokable]
        fn set_collapsed(self: Pin<&mut Self>, row: i32, collapsed: bool);

        /// Set or clear a block's scheduled date. An empty string clears it.
        #[qinvokable]
        fn set_scheduled(self: Pin<&mut Self>, row: i32, date: &QString);

        /// Set a block's marker directly: "TODO", "DONE", or "" to clear it.
        #[qinvokable]
        fn set_marker(self: Pin<&mut Self>, row: i32, marker: &QString);

        /// Set a block's marker and the text a slash command rewrote, as one undo step.
        #[qinvokable]
        fn set_marker_with_content(
            self: Pin<&mut Self>,
            row: i32,
            marker: &QString,
            text: &QString,
        );

        /// The same, for a scheduled date with the text the command rewrote.
        #[qinvokable]
        fn set_scheduled_with_content(
            self: Pin<&mut Self>,
            row: i32,
            date: &QString,
            text: &QString,
        );

        /// Propose a tree for the block at `row`, built from `text`. The answer arrives in `dump_state`.
        #[qinvokable]
        fn dump_block(self: Pin<&mut Self>, row: i32, text: &QString);

        /// Apply the proposal with `generation`, keeping the lines whose flat indices are in `accepted`.
        #[qinvokable]
        fn accept_dump(self: Pin<&mut Self>, generation: u64, accepted: &QString);

        /// Throw the proposal away without writing anything.
        #[qinvokable]
        fn reject_dump(self: Pin<&mut Self>, generation: u64);

        /// Write one AI setting key after validation; malformed values leave the stored value alone.
        #[qinvokable]
        fn set_ai_setting(self: Pin<&mut Self>, key: &QString, value: &QString);

        /// Run the Test connection probe through the same `ai::complete` path as real runs.
        #[qinvokable]
        fn test_ai_connection(self: Pin<&mut Self>);

        /// Clear the last Test connection result when the page or sub-view is reopened.
        #[qinvokable]
        fn clear_ai_test(self: Pin<&mut Self>);

        /// Coarse timer and launch sweep for expired pending payloads.
        #[qinvokable]
        fn ai_tick(self: Pin<&mut Self>);

        /// Open one pending result in the shared review frame.
        #[qinvokable]
        fn review_ai_pending(self: Pin<&mut Self>, id: i64);

        /// Reject a pending result, deleting its payload and leaving the period satisfied.
        #[qinvokable]
        fn reject_ai_pending(self: Pin<&mut Self>, generation: u64, id: i64);

        /// Close the generic AI sheet without a write (fixture cancel / close).
        #[qinvokable]
        fn ai_sheet_reject(self: Pin<&mut Self>, generation: u64);

        /// Accept the generic AI sheet (fixture path).
        #[qinvokable]
        fn ai_sheet_accept(self: Pin<&mut Self>, generation: u64, accepted: &QString);

        /// Move the fixture confirm frame from Send to its result (driver tests only).
        #[qinvokable]
        fn ai_fixture_send(self: Pin<&mut Self>, generation: u64);

        /// Drive the #101 livetest fixture sheet and fixture pending run when enabled by env.
        #[qinvokable]
        fn ai_fixture(self: Pin<&mut Self>, command: &QString);

        /// Start a manual Day close for the journal day `date` (ISO YYYY-MM-DD).
        #[qinvokable]
        fn day_close(self: Pin<&mut Self>, date: &QString);

        /// Continue a Day close confirm sheet into the provider request.
        #[qinvokable]
        fn ai_sheet_send(self: Pin<&mut Self>, generation: u64);

        /// Copy the standup draft from the open Day close sheet with the checked line indices.
        #[qinvokable]
        fn day_close_copy_standup(self: Pin<&mut Self>, generation: u64, accepted: &QString);

        /// Copy the standup draft from a written `[ai] Day close` root block.
        #[qinvokable]
        fn day_close_copy_standup_root(self: Pin<&mut Self>, block_id: i64);

        /// Open the Weekly review sheet for the selected week (manual entry point).
        #[qinvokable]
        fn weekly_review(self: Pin<&mut Self>);

        /// Re-assemble the Weekly review confirm scope for the chosen week.
        #[qinvokable]
        fn weekly_select_week(self: Pin<&mut Self>, generation: u64, choice: &QString);

        /// Send the selected week scope from the Weekly review confirm state.
        #[qinvokable]
        fn weekly_send(self: Pin<&mut Self>, generation: u64);

        /// Accept the checked Weekly review lines, optionally including the current manager draft.
        #[qinvokable]
        fn weekly_accept(
            self: Pin<&mut Self>,
            generation: u64,
            accepted: &QString,
            include_draft: bool,
        );

        /// Start the manager-update draft call (with its own confirm when enabled).
        #[qinvokable]
        fn weekly_draft_start(self: Pin<&mut Self>, generation: u64, accepted: &QString);

        /// Continue the draft confirm sheet into the second provider request.
        #[qinvokable]
        fn weekly_draft_send(self: Pin<&mut Self>, generation: u64);

        /// Back out of the draft confirm to the review result without closing the sheet.
        #[qinvokable]
        fn weekly_draft_cancel(self: Pin<&mut Self>, generation: u64);

        /// Mark the current manager draft stale after any checked-line change.
        #[qinvokable]
        fn weekly_draft_selection_changed(self: Pin<&mut Self>, generation: u64);

        /// Start a manual project digest refresh for a named page (incremental or full).
        #[qinvokable]
        fn project_digest(self: Pin<&mut Self>, page: &QString, full: bool);

        /// Swap an incremental confirm for the full re-synthesis confirm, or open full from a result.
        #[qinvokable]
        fn digest_full(self: Pin<&mut Self>, generation: u64);

        /// Continue a Project digest confirm into the provider request.
        #[qinvokable]
        fn digest_send(self: Pin<&mut Self>, generation: u64);

        /// Accept the checked Project digest lines, optionally clearing the existing brief.
        #[qinvokable]
        fn digest_accept(
            self: Pin<&mut Self>,
            generation: u64,
            accepted: &QString,
            clear_brief: bool,
        );

        /// Back out of a secondary full-re-synthesis confirm to the result it came from.
        #[qinvokable]
        fn digest_confirm_back(self: Pin<&mut Self>, generation: u64);

        /// Discard a stale Project digest sheet and start a fresh incremental refresh.
        #[qinvokable]
        fn digest_stale_refresh(self: Pin<&mut Self>, generation: u64);

        /// Explicitly advance only the Last consolidated marker from an empty reply sheet.
        #[qinvokable]
        fn digest_advance(self: Pin<&mut Self>, generation: u64);

        /// Start Refresh all opted-in projects.
        #[qinvokable]
        fn digest_refresh_all(self: Pin<&mut Self>);

        /// Continue the Refresh all confirm into sequential requests.
        #[qinvokable]
        fn digest_batch_send(self: Pin<&mut Self>, generation: u64);

        /// Close the batch sheet when the batch has settled.
        #[qinvokable]
        fn digest_batch_close(self: Pin<&mut Self>, generation: u64);

        /// Add or remove a project page from scheduled refresh by page name.
        #[qinvokable]
        fn digest_set_opt_in(self: Pin<&mut Self>, page: &QString, opted: bool);

        /// Remove an opted-in project by page id from the AI sub-view.
        #[qinvokable]
        fn digest_remove_opt_in(self: Pin<&mut Self>, page_id: i64);

        /// Dismiss the reconciliation notice in the AI sub-view.
        #[qinvokable]
        fn digest_dismiss_reconciliation(self: Pin<&mut Self>);

        /// Clear the one-shot accessibility announcement after QML spoke it.
        #[qinvokable]
        fn clear_ai_announce(self: Pin<&mut Self>);

        /// Show the journal column again.
        #[qinvokable]
        fn show_journal(self: Pin<&mut Self>);

        /// Show the journal column with at least `days` days loaded, keeping the caller's place.
        #[qinvokable]
        fn show_journal_days(self: Pin<&mut Self>, days: i32);

        /// The row holding `block_id` in the current snapshot, or -1 when it is not shown.
        #[qinvokable]
        fn row_for_block(self: &Self, block_id: i32) -> i32;

        /// The first editable row in the current snapshot, or -1 when it has none.
        #[qinvokable]
        fn first_editable_row(self: &Self) -> i32;

        /// The first editable row at or after `start`, or -1 when the rest has none.
        #[qinvokable]
        fn first_editable_row_from(self: &Self, start: i32) -> i32;

        /// Open a named page: its board on the canvas when it has one, its outline otherwise. Opening
        /// never creates a board and never converts either type.
        #[qinvokable]
        fn open_page(self: Pin<&mut Self>, name: &QString);

        /// Show a page that already exists without recording a visit. This is the history path:
        /// Back and Forward must not reorder Recent.
        #[qinvokable]
        fn show_page(self: Pin<&mut Self>, name: &QString);

        /// Create a board from the New board dialog and open it.
        #[qinvokable]
        fn create_board(self: Pin<&mut Self>, name: &QString);

        /// Store the canvas document the web view handed back. A debounced write, outside app undo.
        #[qinvokable]
        #[cxx_name = "saveDocument"]
        fn board_save_document(self: Pin<&mut Self>, document: &QString);

        /// Ask the worker for the blocks named by the cards on the canvas.
        #[qinvokable]
        #[cxx_name = "blocks"]
        fn board_request_blocks(self: Pin<&mut Self>, ids: &QString);

        /// Open the block a card points at, with the caret in it.
        #[qinvokable]
        #[cxx_name = "openBlock"]
        fn board_open_block(
            self: Pin<&mut Self>,
            block_id: i32,
            page_name: &QString,
            journal_date: &QString,
        );

        /// The `file://` URL of the local canvas bundle.
        #[qinvokable]
        fn board_web_url(&self) -> QString;

        /// Open the block picker for adding a card (called by the board header).
        #[qinvokable]
        fn board_begin_pick(self: Pin<&mut Self>);

        /// Open the block picker to relink a missing card.
        #[qinvokable]
        #[cxx_name = "pickBlock"]
        fn board_pick_block(self: Pin<&mut Self>, element_id: &QString);

        /// Close the block picker without choosing.
        #[qinvokable]
        fn board_clear_pick(self: Pin<&mut Self>);

        /// Consume the board card's open request once QML has recorded the navigation step.
        #[qinvokable]
        fn board_clear_open(self: Pin<&mut Self>);

        /// Rename the page in view. The worker answers with a note and, on success, the new page.
        #[qinvokable]
        fn rename_page(self: Pin<&mut Self>, name: &QString);

        /// Delete the page in view. The worker answers with a note and, on success, the journal.
        #[qinvokable]
        fn delete_page(self: Pin<&mut Self>);

        /// The link under `position` in `text`, as `page:<name>` for a page link or a tag and the URL
        /// itself for an external one. Empty when the caret is not on a link.
        ///
        /// `text` is the editor's live text, not the stored one: a link that has not been saved yet must
        /// still be clickable.
        #[qinvokable]
        fn link_at(self: Pin<&mut Self>, text: &QString, position: i32) -> QString;

        /// The unclosed `[[` or `#tag` under the caret as JSON `{kind,start,end,query}` in UTF-16
        /// units, or empty. The kind is named so the view never infers the mode from the text.
        #[qinvokable]
        fn link_query(self: Pin<&mut Self>, text: &QString, position: i32) -> QString;

        /// Ask the store which names a completion of `kind` ("link" or "tag") for `query` offers.
        /// The answer arrives in `completion`, because the store lives on the worker thread.
        #[qinvokable]
        fn request_completion(self: Pin<&mut Self>, kind: &QString, query: &QString);

        /// Whether `position` in `text` sits inside a code fence, which is what makes Enter add a line
        /// to the block instead of starting a new one.
        #[qinvokable]
        fn in_fence(self: Pin<&mut Self>, text: &QString, position: i32) -> bool;

        /// Where a caret in the *rendered* text of `text` belongs in the raw text: a block at rest shows
        /// the marks removed, so a click there has to be translated back before the editor takes it.
        #[qinvokable]
        fn raw_position(self: Pin<&mut Self>, text: &QString, images: &QString, shown: i32) -> i32;

        /// Run the quick switcher's query: pages by name, then blocks by their text. The answer arrives
        /// in `search_results` with `search_revision` bumped, rather than as a return value, because the
        /// store lives on the worker thread.
        #[qinvokable]
        fn search(self: Pin<&mut Self>, query: &QString);

        /// Show the place a search hit names and put the caret in that block. `journal_date` is empty for
        /// a block on a named page; `page_name` is the page to open otherwise.
        #[qinvokable]
        fn open_block(
            self: Pin<&mut Self>,
            block_id: i32,
            page_name: &QString,
            journal_date: &QString,
        );

        /// Consumed once the view has moved the caret to `focus_row`.
        #[qinvokable]
        fn clear_focus_row(self: Pin<&mut Self>);

        /// Switch the window between light and dark, and remember it.
        #[qinvokable]
        fn apply_theme(self: Pin<&mut Self>, name: &QString);

        /// Recolour the Windows frame to the theme QML now shows; DWM cannot read a QML palette.
        #[qinvokable]
        fn apply_window_theme(self: Pin<&mut Self>, dark: bool);

        /// Choose the family the notes are set in, and remember it; empty restores the app default.
        /// The worker routes the write: the legacy setting under a built-in theme, the theme's
        /// own `fontFamily` token under a custom one.
        #[qinvokable]
        fn apply_font_family(self: Pin<&mut Self>, name: &QString);

        /// Save one custom-theme draft (JSON: id, name, base, token overrides, fontFamily,
        /// density), creating or replacing the theme with that id. Outside app undo.
        #[qinvokable]
        fn save_custom_theme(self: Pin<&mut Self>, draft: &QString);

        /// Delete one custom theme by id; deleting the active theme falls back to Light.
        #[qinvokable]
        fn delete_custom_theme(self: Pin<&mut Self>, id: &QString);

        /// Choose the size the note text is set in, from 12 to 24 DIP, and remember it.
        #[qinvokable]
        fn apply_note_size(self: Pin<&mut Self>, size: i32);

        /// Show every match for `query`, in the column area — what the preview's "all results" row
        /// opens.
        #[qinvokable]
        fn open_search(self: Pin<&mut Self>, query: &QString);

        /// Star or unstar a page: what the page header's star does, and what fills the
        /// sidebar's Favourites.
        #[qinvokable]
        fn toggle_favourite(self: Pin<&mut Self>, name: &QString, favourite: bool);

        /// Set a journal day's saved mode: "remote", "office", or "" for no saved mode. Writes
        /// outside app undo and answers with a fresh snapshot.
        #[qinvokable]
        fn set_day_mode(self: Pin<&mut Self>, date: &QString, mode: &QString);

        /// Show the remote-work calendar `steps` quarters away from the one now shown.
        #[qinvokable]
        fn shift_remote_calendar(self: Pin<&mut Self>, steps: i32);

        /// Show today's quarter in the remote-work calendar again.
        #[qinvokable]
        fn reset_remote_calendar(self: Pin<&mut Self>);

        /// Put a line in the note line without going to the worker: the same surface a refused
        /// rename answers on, for a refusal QML can state itself.
        #[qinvokable]
        fn show_note(self: Pin<&mut Self>, text: &QString);

        #[qinvokable]
        fn undo(self: Pin<&mut Self>);

        #[qinvokable]
        fn redo(self: Pin<&mut Self>);

        /// Whether a block editor currently owns the caret. The bridge refuses a write while it does,
        /// so an external consolidation cannot reset the model under unsaved text.
        #[qinvokable]
        fn set_agent_busy(self: Pin<&mut Self>, busy: bool);

        #[inherit]
        #[rust_name = "begin_reset_model"]
        fn beginResetModel(self: Pin<&mut Self>);

        #[inherit]
        #[rust_name = "end_reset_model"]
        fn endResetModel(self: Pin<&mut Self>);

        #[inherit]
        #[rust_name = "begin_insert_rows"]
        fn beginInsertRows(self: Pin<&mut Self>, parent: &QModelIndex, first: i32, last: i32);

        #[inherit]
        #[rust_name = "end_insert_rows"]
        fn endInsertRows(self: Pin<&mut Self>);
    }

    impl cxx_qt::Threading for Journal {}
}

/// What a column row is.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Heading,
    Block,
    Placeholder,
    AgendaHeader,
    AgendaRow,
    PageHeader,
    ReferenceHeader,
    ReferenceRow,
    UnlinkedHeader,
    UnlinkedRow,
    /// A page whose name matched a query, in the full results view.
    SearchPage,
}

/// One row of the column: a date heading, a block under it, or a row of the agenda.
#[derive(Clone, PartialEq)]
struct Row {
    kind: Kind,
    date: String,
    block_id: i32,
    depth: u32,
    text: String,
    marker: Option<Marker>,
    scheduled: Option<String>,
    source: String,
    overdue: bool,
    /// A read-only row's text, rendered from the same scan the editor styles with.
    html: String,
    /// A block's drawn diagram, as a `file://` URL.
    diagram: String,
    diagram_error: String,
    /// The block's images as JSON, for the column under the row. Empty on every other kind.
    images: String,
    collapsed: bool,
    /// How many direct children the block has; zero for every non-block row.
    children: u32,
    day_mode: Option<DayMode>,
    written: bool,
    closed: bool,
}

impl Row {
    fn is_editable_block(&self) -> bool {
        self.kind == Kind::Block || self.kind == Kind::Placeholder
    }
}

/// What the column is showing.
#[derive(Clone, Default, PartialEq, Debug)]
enum Mode {
    #[default]
    Journal,
    /// A named page. Its board row decides whether the snapshot shows the canvas or the outline.
    Page(String),
    /// The full results of a query: every match, in the column area.
    Search(String),
}

#[derive(Default)]
pub struct JournalRust {
    rows: Vec<Row>,
    mode: Mode,
    dates: Vec<String>,
    worker: Option<Sender<Job>>,
    /// The data-folder lock, held for the life of the process.
    lock: Option<File>,
    error: QString,
    ready: bool,
    can_restore: bool,
    can_undo: bool,
    can_redo: bool,
    /// Bumped on every applied snapshot. QML restores the caret from this: the row count alone does not
    /// change when a block is merely edited, so `countChanged` cannot be the trigger.
    revision: u64,
    /// The last search answer, as `{"error": "…", "hits": […]}`. Its own signal is what tells the view
    /// to rebuild, so no counter is needed.
    hits: QString,
    /// The last completion answer, as `{"kind", "query", "generation", "total", "names"}`. The
    /// generation rides along so re-asking the same query still changes the value and repaints.
    completion: QString,
    completion_generation: u64,
    /// The active theme's id, from the store's settings; "light" when that id is unavailable.
    theme: QString,
    /// The note font's family, from the store's settings; empty means the app default.
    font_family: QString,
    /// Every theme as JSON, built-ins first, with resolved tokens.
    themes: QString,
    /// The note text size in DIP, from the store's settings.
    note_size: i32,
    /// Which view the rows describe: "journal", "page", "board" or "search".
    view: QString,
    /// The query the full results in view answer; empty outside search.
    view_query: QString,
    /// The board's Excalidraw document. Empty outside a board.
    board: QString,
    /// The board the canvas is showing, so a debounced save still lands after the view moves on.
    board_name: String,
    /// The block cards on the board as JSON, keyed by block id.
    board_blocks: QString,
    /// A pending block-picker request, else empty.
    board_pick: QString,
    /// A block a board card asked to open, as JSON, else empty.
    board_open: QString,
    /// How many journal days are materialised in the column, empty ones included.
    loaded_days: i32,
    /// The current quarter's remote share as JSON.
    remote_current: QString,
    /// Every quarter with written days, newest first, as JSON.
    remote_history: QString,
    /// The current quarter's forecast as JSON.
    remote_forecast: QString,
    /// The cumulative fact over every quarter as JSON.
    remote_totals: QString,
    /// The shown quarter's calendar as one JSON object, echo and all.
    remote_calendar: QString,
    /// The mode of the day page in view.
    page_day_mode: QString,
    /// The sidebar as `{"favourites": […], "recent": […]}`, refreshed with every snapshot.
    sidebar: QString,
    /// Whether the page in view is starred, for the star in its header.
    page_favourite: bool,
    /// The page or board in view, so the shell can title it and act on it; empty in the journal
    /// and in search.
    page_name: QString,
    /// How many blocks explicitly link to the page in view.
    page_linked: i32,
    /// The page/day names as JSON, for the move picker and link completion.
    page_names: QString,
    /// The board pages' names as JSON, for the New board dialog and the type mark.
    board_names: QString,
    dump_state: QString,
    /// The proposal being shown, if any. QML only ever sees the flat projection in `dump_state`.
    dump: Option<OpenDump>,
    dump_generation: u64,
    ai_state: QString,
    ai_sheet: QString,
    ai_copy: QString,
    ai_announce: QString,
    /// The store-derived half of `ai_state`; the bridge merges provider and probe state into it.
    ai_store_data: String,
    ai_test_state: String,
    ai_test_message: String,
    ai_sheet_generation: u64,
    /// A block a search asked for, to be turned into a row once a snapshot containing it arrives.
    pending_focus: i32,
    /// The row the view should put the caret in, or -1.
    focus_row: i32,
    /// What the settings page did last, and the backups it lists.
    note: QString,
    version: QString,
    backups: QString,
    backup_warning: QString,
    restore_check: QString,
    restore_error: QString,
    /// The database file, its folder, and the backups folder — as text and as `file://` URLs.
    data_path: QString,
    backup_path: QString,
    data_folder: QString,
    backup_folder: QString,
    /// Storage figures for Settings; `-1` is unavailable or not yet read.
    image_count: i64,
    image_bytes: i64,
    cache_bytes: i64,
    backup_count: i64,
    backup_bytes: i64,
    storage_loading: bool,
    /// Whether the loopback agent bridge has been started for this process.
    bridge_started: bool,
}

/// Where a block that does not exist yet has to be created: a journal day, or a named page.
///
/// The placeholder row on a fresh page carries the page's *name* in its `date` field, so treating every
/// placeholder as a day tried to create a journal page called "My Project" and failed.
#[derive(Clone, Debug, PartialEq)]
enum Destination {
    Day(String),
    Page(String),
}

fn destination(mode: &Mode, row: &Row) -> Destination {
    match mode {
        Mode::Journal | Mode::Search(_) => Destination::Day(row.date.clone()),
        Mode::Page(name) => Destination::Page(name.clone()),
    }
}

enum Command {
    Update {
        block_id: i32,
        text: String,
    },
    Materialize {
        destination: Destination,
        text: String,
    },
    Submit {
        destination: Destination,
        block_id: i32,
        text: String,
        offset: usize,
    },
    /// Create a page if it does not exist and record the visit — what opening one does, whether the
    /// name came from a link or the sidebar.
    OpenPage {
        name: String,
    },
    SetTheme {
        name: String,
    },
    SetFontFamily {
        name: String,
    },
    SaveCustomTheme {
        json: String,
    },
    DeleteCustomTheme {
        id: String,
    },
    SetNoteSize {
        size: u32,
    },
    SetFavourite {
        name: String,
        favourite: bool,
    },
    Indent {
        block_id: i32,
    },
    Outdent {
        block_id: i32,
    },
    /// A slash command's indent with the text it rewrote, so one undo takes back both halves.
    IndentWithContent {
        block_id: i32,
        text: String,
    },
    OutdentWithContent {
        block_id: i32,
        text: String,
    },
    Delete {
        block_id: i32,
    },
    SetMarker {
        block_id: i32,
        marker: Option<Marker>,
    },
    /// A slash command's marker with the text it rewrote, so one undo takes back both halves.
    SetMarkerWithContent {
        block_id: i32,
        marker: Option<Marker>,
        text: String,
    },
    SetScheduled {
        block_id: i32,
        date: Option<String>,
    },
    SetScheduledWithContent {
        block_id: i32,
        date: Option<String>,
        text: String,
    },
    SetCollapsed {
        block_id: i32,
        collapsed: bool,
    },
    SetDayMode {
        date: String,
        mode: Option<DayMode>,
    },
    /// Move the shown remote-work calendar quarter; the offset itself is worker view state, so
    /// only the worker loop applies it, before the snapshot it answers with.
    ShiftRemoteCalendar {
        steps: i32,
    },
    ResetRemoteCalendar,
    BoardCreate {
        name: String,
    },
    /// A pasted screenshot: PNG bytes from the clipboard, inserted at the caret in the editor's
    /// live text. A placeholder row materialises carrying the image.
    AttachImage {
        destination: Destination,
        block_id: i32,
        content: String,
        caret: usize,
        bytes: Vec<u8>,
        alt: String,
    },
    /// Dropped or picked files, read and validated on the worker: the images land in order as
    /// one undo step, each refusal is named on the note line.
    AttachImageFiles {
        destination: Destination,
        block_id: i32,
        content: String,
        caret: usize,
        paths: Vec<String>,
    },
    Undo,
    Redo,
}

/// The marker a slash command or a checkbox names, or `None` for "no marker".
/// `DOING` from older input is accepted as an open task.
fn parse_marker(raw: &str) -> Option<Marker> {
    match raw {
        "TODO" | "DOING" => Some(Marker::Todo),
        "DONE" => Some(Marker::Done),
        _ => None,
    }
}

/// What the settings page asked for. None of these are row edits, so they answer with a note instead of a
/// fresh snapshot — except an import, which changes the notes and so reloads the column too.
enum SettingsAction {
    Refresh,
    BackUp,
    Export(String),
    Import(String, ImportMode),
    /// Replace the live database with a chosen backup. The worker saves the current one first.
    Restore(String),
    /// Run `quick_check` on a chosen copy before offering the restore confirmation.
    CheckBackup(String),
}

/// A change to the page in view, which may also change what page the view should show.
enum PageActionKind {
    Rename(String),
    Delete,
}

#[allow(private_interfaces)]
pub(crate) enum Job {
    /// The quick switcher's query: no snapshot, just an answer.
    Search {
        query: String,
        queue: CxxQtThread<Journal>,
    },
    /// A completion query for the `[[` or `#` menu: no snapshot, just the ranked names.
    Completion {
        kind: String,
        query: String,
        generation: u64,
        queue: CxxQtThread<Journal>,
    },
    Start {
        dates: Vec<String>,
        mode: Mode,
        queue: CxxQtThread<Journal>,
    },
    /// Rename or delete the page in view. A refusal answers with a note; a success answers with the
    /// snapshot for the view that should follow.
    PageAction {
        action: PageActionKind,
        dates: Vec<String>,
        mode: Mode,
        queue: CxxQtThread<Journal>,
    },
    /// Run an optional command, then hand back a fresh snapshot of `dates`.
    Run {
        command: Option<Command>,
        dates: Vec<String>,
        mode: Mode,
        queue: CxxQtThread<Journal>,
    },
    /// Something the settings page asked for; `dates` and `mode` are only used by an import, which
    /// reloads the column afterwards.
    Settings {
        action: SettingsAction,
        dates: Vec<String>,
        mode: Mode,
        queue: CxxQtThread<Journal>,
    },
    /// Run a command and signal completion, so the caller can wait for the write to land.
    Flush {
        command: Command,
        done: Sender<()>,
    },
    /// One call from the local agent bridge. The worker answers on `reply`; a write also refreshes the
    /// view so the app shows what the agent did.
    Agent {
        method: String,
        params: serde_json::Value,
        queue: CxxQtThread<Journal>,
        reply: Sender<Result<String, String>>,
    },
    /// Store the canvas document without producing a snapshot: the canvas already shows it.
    SaveDocument {
        name: String,
        document: String,
    },
    /// Build the block map for the cards on the canvas.
    Blocks {
        ids: Vec<i64>,
        queue: CxxQtThread<Journal>,
    },
    /// Append an older chunk of journal days without resetting the existing rows.
    LoadMore {
        dates: Vec<String>,
        mode: Mode,
        queue: CxxQtThread<Journal>,
    },
    AcceptDump {
        row: i32,
        request: ReplaceBlock,
        queue: CxxQtThread<Journal>,
    },
    AiSetSetting {
        key: String,
        value: String,
        queue: CxxQtThread<Journal>,
    },
    AiProbe {
        queue: CxxQtThread<Journal>,
    },
    DumpPreflight {
        generation: u64,
        source: String,
        pages: Vec<String>,
        queue: CxxQtThread<Journal>,
    },
    AiReviewPending {
        id: i64,
        generation: u64,
        queue: CxxQtThread<Journal>,
    },
    AiRejectPending {
        id: i64,
        queue: CxxQtThread<Journal>,
    },
    AiTick {
        queue: CxxQtThread<Journal>,
    },
    AiFixturePending {
        queue: CxxQtThread<Journal>,
    },
    DayCloseStart {
        date: String,
        generation: u64,
        queue: CxxQtThread<Journal>,
    },
    DayCloseSend {
        generation: u64,
        queue: CxxQtThread<Journal>,
    },
    DayCloseFinish {
        token: u64,
        generation: u64,
        call: ProviderCall,
        queue: CxxQtThread<Journal>,
    },
    DayCloseAccept {
        generation: u64,
        accepted: String,
        queue: CxxQtThread<Journal>,
    },
    DayCloseCopySheet {
        generation: u64,
        accepted: String,
        queue: CxxQtThread<Journal>,
    },
    DayCloseCopyRoot {
        block_id: i64,
        queue: CxxQtThread<Journal>,
    },
    DayCloseCancel {
        generation: u64,
    },
    WeeklyStart {
        generation: u64,
        queue: CxxQtThread<Journal>,
    },
    WeeklySelectWeek {
        generation: u64,
        choice: String,
        queue: CxxQtThread<Journal>,
    },
    WeeklySend {
        generation: u64,
        queue: CxxQtThread<Journal>,
    },
    WeeklyFinish {
        token: u64,
        generation: u64,
        call: ProviderCall,
        queue: CxxQtThread<Journal>,
    },
    WeeklyAccept {
        generation: u64,
        accepted: String,
        include_draft: bool,
        queue: CxxQtThread<Journal>,
    },
    WeeklyDraftStart {
        generation: u64,
        accepted: String,
        queue: CxxQtThread<Journal>,
    },
    WeeklyDraftSend {
        generation: u64,
        queue: CxxQtThread<Journal>,
    },
    WeeklyDraftCancel {
        generation: u64,
        queue: CxxQtThread<Journal>,
    },
    WeeklyDraftSelectionChanged {
        generation: u64,
        queue: CxxQtThread<Journal>,
    },
    WeeklyDraftFinish {
        call_id: u64,
        generation: u64,
        call: ProviderCall,
        queue: CxxQtThread<Journal>,
    },
    WeeklyCancel {
        generation: u64,
    },
    DigestStart {
        page: String,
        full: bool,
        generation: u64,
        queue: CxxQtThread<Journal>,
    },
    DigestFull {
        generation: u64,
        queue: CxxQtThread<Journal>,
    },
    DigestSend {
        generation: u64,
        queue: CxxQtThread<Journal>,
    },
    DigestFinish {
        token: u64,
        call: ProviderCall,
        queue: CxxQtThread<Journal>,
    },
    DigestAccept {
        generation: u64,
        accepted: String,
        clear_brief: bool,
        queue: CxxQtThread<Journal>,
    },
    DigestConfirmBack {
        generation: u64,
        queue: CxxQtThread<Journal>,
    },
    DigestStaleRefresh {
        generation: u64,
        queue: CxxQtThread<Journal>,
    },
    DigestAdvance {
        generation: u64,
        queue: CxxQtThread<Journal>,
    },
    DigestRefreshAll {
        generation: u64,
        queue: CxxQtThread<Journal>,
    },
    DigestBatchSend {
        generation: u64,
        queue: CxxQtThread<Journal>,
    },
    DigestCancel {
        generation: u64,
    },
    DigestOptIn {
        page: String,
        opted: bool,
        queue: CxxQtThread<Journal>,
    },
    DigestRemoveOptIn {
        page_id: i64,
        queue: CxxQtThread<Journal>,
    },
    DigestDismissReconciliation {
        queue: CxxQtThread<Journal>,
    },
}

/// What a provider thread sends back for a Day close or Weekly review request.
enum ProviderCall {
    Ok(String),
    Fetch { sentence: String, raw: String },
}

/// The page in view, when the column is showing one instead of the journal.
struct PageView {
    name: String,
    /// Set when this page *is* a journal day — a date is a name a block can link to. The header renders
    /// it as a day heading, and the star is hidden: journal days never appear in the sidebar.
    journal_date: Option<String>,
    blocks: Vec<BlockRow>,
    references: Vec<ReferenceRow>,
    /// How many blocks explicitly link to this page; page deletion is refused while this is nonzero.
    linked_count: usize,
    /// This day page's mode; a named page never carries one.
    mode: Option<DayMode>,
}

/// What the worker draws and materialises for the view, remembered across snapshots: mermaid
/// diagrams by content hash, and block images in the cache beside the database.
#[derive(Default)]
struct WorkerArt {
    diagrams: Diagrams,
    images: ImageCache,
}

/// What the worker sends back to the GUI thread.
struct Outcome {
    error: Option<String>,
    days: Vec<JournalDay>,
    agenda: Vec<AgendaRow>,
    /// Diagrams drawn for blocks on the worker thread, by block id.
    diagrams: HashMap<i64, Drawn>,
    /// Each shown block's images as JSON, by block id, materialised on the worker.
    images: HashMap<i64, Vec<Picture>>,
    /// Set when the column is showing a named page: what it is called, and what it holds.
    page: Option<PageView>,
    /// The sidebar as `{"favourites": […], "recent": […]}`.
    sidebar: String,
    /// The active theme's effective id: the stored id when it resolves, else "light".
    theme: String,
    /// Every theme as JSON, with resolved tokens, for the palette and the pickers.
    themes: String,
    /// The note font's family, from the store's settings; empty means the app default.
    font_family: String,
    /// The note text size in DIP, from the store's settings.
    note_size: u32,
    /// Which view these rows describe: "journal", "page", "board" or "search".
    view: &'static str,
    /// The board document, when this snapshot is a board.
    board: Option<Board>,
    /// The rows of the results view, which are built where the query is answered.
    search_rows: Vec<Row>,
    /// Whether the page in view is starred.
    page_favourite: bool,
    /// A result to show under the column: a rename's counts, a deletion, or why a page action was
    /// refused. `None` leaves the previous note in place.
    note: Option<String>,
    /// The persistent backup-check failure as JSON, or empty. Set on startup and cleared when a
    /// later daily copy passes.
    backup_warning: String,
    /// The pages and written days, as JSON, for the move picker and link completion.
    page_names: String,
    /// The board pages' names as JSON, for the New board dialog and the type mark.
    board_names: String,
    dump_state: Option<String>,
    focus_row: Option<i32>,
    /// The remote-work picture for this snapshot: fact, forecast, and the next days.
    remote: RemoteSummary,
    /// The view this snapshot describes. The worker can change it (a rename, a delete, or a page that
    /// disappeared after undo), so the model follows this rather than the mode it sent.
    mode: Mode,

    ready: bool,
    can_undo: bool,
    can_redo: bool,
}

impl JournalRust {
    fn send(&self, job: Job) -> bool {
        match &self.worker {
            Some(tx) => tx.send(job).is_ok(),
            None => false,
        }
    }

    /// The block id at `row`, ignoring headings and un-materialised placeholders.
    fn block_at(&self, row: i32) -> Option<i32> {
        let row = self.rows.get(row as usize)?;
        if row.is_editable_block() || row.kind == Kind::AgendaRow {
            Some(row.block_id)
        } else {
            None
        }
    }
}

struct OpenDump {
    generation: u64,
    block_id: i64,
    row: i32,
    source: String,
    proposal: Option<ai::DumpProposal>,
}

/// The value a role answers with when there is no row to read it from.
///
/// A delegate can ask for an index the model has just dropped — during a snapshot reset the view still
/// holds the old items for a turn. An invalid `QVariant` reaches QML as `undefined`, which warns on every
/// typed property it is assigned to (a block's `rowDepth`, its text, its diagram URL). Answering with the
/// role's own type keeps a delegate that is about to disappear quiet, and keeps the role contract true:
/// a bool role is always a bool.
fn role_default(role: Role) -> QVariant {
    match role {
        Role::Depth | Role::Children => QVariant::from(&0i32),
        // A row that is gone is not an editable block; -1 is the placeholder's "no block" id.
        Role::BlockId => QVariant::from(&(-1i64)),
        Role::Placeholder
        | Role::Overdue
        | Role::Collapsed
        | Role::Foldable
        | Role::Written
        | Role::Closed => QVariant::from(&false),
        _ => QVariant::from(&QString::from("")),
    }
}

impl qobject::Journal {
    fn row_count(&self, _parent: &QModelIndex) -> i32 {
        self.rows.len() as i32
    }

    fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        let role = Role { repr: role };
        let Some(row) = self.rows.get(index.row() as usize) else {
            return role_default(role);
        };
        match role {
            Role::Kind => {
                let kind = match row.kind {
                    Kind::Heading => "heading",
                    Kind::Block => "block",
                    Kind::Placeholder => "placeholder",
                    Kind::AgendaHeader => "agenda-header",
                    Kind::AgendaRow => "agenda-row",
                    Kind::PageHeader => "page-header",
                    Kind::ReferenceHeader => "reference-header",
                    Kind::ReferenceRow => "reference-row",
                    Kind::UnlinkedHeader => "unlinked-header",
                    Kind::UnlinkedRow => "unlinked-row",
                    Kind::SearchPage => "search-page",
                };
                QVariant::from(&QString::from(kind))
            }
            Role::Text => QVariant::from(&QString::from(row.text.as_str())),
            Role::Depth => QVariant::from(&(row.depth as i32)),
            Role::Date => QVariant::from(&QString::from(row.date.as_str())),
            Role::BlockId => QVariant::from(&row.block_id),
            Role::Placeholder => QVariant::from(&(row.kind == Kind::Placeholder)),
            Role::Marker => {
                QVariant::from(&QString::from(row.marker.map(Marker::label).unwrap_or("")))
            }
            Role::Scheduled => {
                QVariant::from(&QString::from(row.scheduled.as_deref().unwrap_or("")))
            }
            Role::Source => QVariant::from(&QString::from(row.source.as_str())),
            Role::Overdue => QVariant::from(&row.overdue),
            Role::Html => QVariant::from(&QString::from(row.html.as_str())),
            Role::Diagram => QVariant::from(&QString::from(row.diagram.as_str())),
            Role::DiagramError => QVariant::from(&QString::from(row.diagram_error.as_str())),
            Role::Images => QVariant::from(&QString::from(row.images.as_str())),
            Role::Collapsed => QVariant::from(&row.collapsed),
            Role::Foldable => QVariant::from(&(row.children > 0)),
            Role::Children => QVariant::from(&(row.children as i32)),
            Role::DayMode => QVariant::from(&QString::from(
                row.day_mode.map(DayMode::label).unwrap_or(""),
            )),
            Role::Written => QVariant::from(&row.written),
            Role::Closed => QVariant::from(&row.closed),
            _ => QVariant::default(),
        }
    }

    fn role_names(&self) -> QHash_i32_QByteArray {
        let mut hash = QHash_i32_QByteArray::default();
        hash.insert(Role::Kind.repr, QByteArray::from("kind"));
        hash.insert(Role::Text.repr, QByteArray::from("text"));
        hash.insert(Role::Depth.repr, QByteArray::from("depth"));
        hash.insert(Role::Date.repr, QByteArray::from("date"));
        hash.insert(Role::BlockId.repr, QByteArray::from("blockId"));
        hash.insert(Role::Placeholder.repr, QByteArray::from("placeholder"));
        hash.insert(Role::Marker.repr, QByteArray::from("marker"));
        hash.insert(Role::Scheduled.repr, QByteArray::from("scheduled"));
        hash.insert(Role::Source.repr, QByteArray::from("source"));
        hash.insert(Role::Overdue.repr, QByteArray::from("overdue"));
        hash.insert(Role::Html.repr, QByteArray::from("html"));
        hash.insert(Role::Diagram.repr, QByteArray::from("diagram"));
        hash.insert(Role::DiagramError.repr, QByteArray::from("diagramError"));
        hash.insert(Role::Images.repr, QByteArray::from("images"));
        hash.insert(Role::Collapsed.repr, QByteArray::from("collapsed"));
        hash.insert(Role::Foldable.repr, QByteArray::from("foldable"));
        hash.insert(Role::Children.repr, QByteArray::from("children"));
        hash.insert(Role::DayMode.repr, QByteArray::from("dayMode"));
        hash.insert(Role::Written.repr, QByteArray::from("written"));
        hash.insert(Role::Closed.repr, QByteArray::from("closed"));
        hash
    }

    fn start(mut self: Pin<&mut Self>) {
        // The window draws before the store answers (error pane included): seed the built-in
        // palette so no colour is ever the transparent fallback.
        self.as_mut()
            .set_themes(QString::from(theme::builtins_json().as_str()));
        self.as_mut().fill_paths();
        self.as_mut().set_dump_state(ai::initial_state());
        self.as_mut().rust_mut().ai_store_data = ai::empty_store_state();
        self.as_mut().rust_mut().ai_test_state = "idle".to_string();
        self.as_mut().rust_mut().ai_test_message = String::new();
        self.as_mut().rust_mut().ai_sheet_generation = 0;
        self.as_mut()
            .set_ai_sheet(QString::from(ai::sheet_closed()));
        self.as_mut().set_ai_copy(QString::from(
            "{\"text\":\"\",\"sentence\":\"\",\"source\":\"\",\"nonce\":0}",
        ));
        self.as_mut().set_ai_announce(QString::from(""));
        self.as_mut().rebuild_ai_state();

        if let Some(error) = STARTUP_ERROR.get() {
            self.as_mut().set_error(QString::from(error.as_str()));
            self.as_mut().set_ready(false);
            self.as_mut().set_can_restore(false);
            self.as_mut().bump_revision();
            return;
        }

        // One writer per data folder. The handle lives in this model, so it is released when the
        // process exits or crashes, not by a stale file somebody has to clean up.
        if self.lock.is_none() {
            let Some(database) = DATABASE_PATH.get() else {
                self.as_mut()
                    .set_error(QString::from("no database path was configured"));
                self.as_mut().set_ready(false);
                self.as_mut().set_can_restore(false);
                self.as_mut().bump_revision();
                return;
            };
            match lock_data_folder(database) {
                Ok(lock) => {
                    self.as_mut().rust_mut().lock = Some(lock);
                    crate::diagnostics::info("data-folder lock acquired");
                }
                Err(error) => {
                    let message = if error.kind() == std::io::ErrorKind::WouldBlock {
                        "LogNotes is already running. Close the other window and retry.".to_string()
                    } else {
                        format!("LogNotes could not lock its data folder: {error}")
                    };
                    crate::diagnostics::error(&message);
                    self.as_mut().set_error(QString::from(message.as_str()));
                    self.as_mut().set_ready(false);
                    self.as_mut().set_can_restore(false);
                    self.as_mut().bump_revision();
                    return;
                }
            }
        }
        self.as_mut().set_can_restore(true);

        let dates = if self.dates.is_empty() {
            let dates = today_chunk(CHUNK_DAYS);
            self.as_mut().rust_mut().dates = dates.clone();
            dates
        } else {
            self.dates.clone()
        };

        if self.worker.is_none() {
            let (tx, rx) = mpsc::channel();
            let worker_tx = tx.clone();
            thread::spawn(move || worker_loop(rx, worker_tx));
            self.as_mut().rust_mut().worker = Some(tx);
        }

        let queue = self.as_mut().qt_thread();
        let mode = self.mode.clone();
        self.send(Job::Start { dates, mode, queue });
    }

    /// Where the notes and the backups are, in the two spellings the page needs: a path to show and a URL
    /// to open. Both are fixed for the life of the process.
    fn fill_paths(mut self: Pin<&mut Self>) {
        self.as_mut()
            .set_version(QString::from(env!("CARGO_PKG_VERSION")));
        let Some(database) = DATABASE_PATH.get() else {
            return;
        };
        let backups = crate::backup::directory(database);
        let data_folder = database.parent().unwrap_or(Path::new("."));

        self.as_mut()
            .set_data_path(QString::from(database.to_string_lossy().as_ref()));
        self.as_mut().set_data_folder(url_of(data_folder));
        self.as_mut()
            .set_backup_path(QString::from(backups.to_string_lossy().as_ref()));
        self.as_mut().set_backup_folder(url_of(&backups));
    }

    fn send_settings(mut self: Pin<&mut Self>, action: SettingsAction) -> bool {
        let queue = self.as_mut().qt_thread();
        self.send(Job::Settings {
            action,
            dates: self.dates.clone(),
            mode: self.mode.clone(),
            queue,
        })
    }

    fn send_page_action(mut self: Pin<&mut Self>, action: PageActionKind) -> bool {
        let queue = self.as_mut().qt_thread();
        self.send(Job::PageAction {
            action,
            dates: self.dates.clone(),
            mode: self.mode.clone(),
            queue,
        })
    }

    fn rename_page(mut self: Pin<&mut Self>, name: &QString) {
        self.as_mut()
            .send_page_action(PageActionKind::Rename(name.to_string()));
    }

    fn delete_page(mut self: Pin<&mut Self>) {
        self.as_mut().send_page_action(PageActionKind::Delete);
    }

    fn open_settings(mut self: Pin<&mut Self>) {
        self.as_mut().fill_paths();
        self.as_mut().set_storage_loading(true);
        self.as_mut().send_settings(SettingsAction::Refresh);
    }

    fn back_up_now(mut self: Pin<&mut Self>) {
        self.as_mut().set_storage_loading(true);
        self.as_mut().send_settings(SettingsAction::BackUp);
    }

    fn export_to(mut self: Pin<&mut Self>, directory: &QString) {
        self.as_mut()
            .send_settings(SettingsAction::Export(directory.to_string()));
    }

    fn import_from(mut self: Pin<&mut Self>, directory: &QString) {
        self.as_mut().send_settings(SettingsAction::Import(
            directory.to_string(),
            ImportMode::Merge,
        ));
    }

    fn import_replace_all(mut self: Pin<&mut Self>, directory: &QString) {
        self.as_mut().send_settings(SettingsAction::Import(
            directory.to_string(),
            ImportMode::ReplaceAll,
        ));
    }

    fn restore_backup(mut self: Pin<&mut Self>, path: &QString) {
        self.as_mut().set_restore_check(QString::from("checking"));
        self.as_mut().set_restore_error(QString::from(""));
        self.as_mut()
            .send_settings(SettingsAction::Restore(path.to_string()));
    }

    fn check_backup(mut self: Pin<&mut Self>, path: &QString) {
        self.as_mut().set_restore_check(QString::from("checking"));
        self.as_mut().set_restore_error(QString::from(""));
        self.as_mut()
            .send_settings(SettingsAction::CheckBackup(path.to_string()));
    }

    fn clear_restore_check(mut self: Pin<&mut Self>) {
        self.as_mut().set_restore_check(QString::from(""));
        self.as_mut().set_restore_error(QString::from(""));
    }

    fn folder_has_notes(self: Pin<&mut Self>, directory: &QString) -> bool {
        // Only the two folders an export writes into can be replaced by one.
        ["pages", "journals"].iter().any(|folder| {
            let dir = Path::new(&directory.to_string()).join(folder);
            std::fs::read_dir(dir).is_ok_and(|entries| {
                entries
                    .filter_map(|entry| entry.ok())
                    .any(|entry| entry.path().extension().is_some_and(|ext| ext == "md"))
            })
        })
    }

    fn load_more(mut self: Pin<&mut Self>) {
        if !matches!(&self.mode, Mode::Journal) {
            return;
        }
        let Some(oldest) = self.dates.last().cloned() else {
            return;
        };
        if self.worker.is_none() {
            return;
        }
        let mut dates = self.dates.clone();
        dates.extend(older_chunk(&oldest, CHUNK_DAYS));
        self.as_mut().rust_mut().dates = dates.clone();

        let queue = self.as_mut().qt_thread();
        let mode = self.mode.clone();
        self.send(Job::LoadMore { dates, mode, queue });
    }

    fn edit(mut self: Pin<&mut Self>, row: i32, text: &QString) {
        let Some(target) = self.rows.get(row as usize).cloned() else {
            return;
        };
        let command = if target.kind == Kind::Placeholder {
            Command::Materialize {
                destination: destination(&self.mode, &target),
                text: text.to_string(),
            }
        } else if !target.is_editable_block() {
            return;
        } else {
            Command::Update {
                block_id: target.block_id,
                text: text.to_string(),
            }
        };
        self.as_mut().dispatch(Some(command));
    }

    fn save_now(self: Pin<&mut Self>, row: i32, text: &QString) {
        let Some(target) = self.rows.get(row as usize).cloned() else {
            return;
        };
        if !target.is_editable_block() {
            return;
        }
        let command = if target.kind == Kind::Placeholder {
            Command::Materialize {
                destination: destination(&self.mode, &target),
                text: text.to_string(),
            }
        } else {
            Command::Update {
                block_id: target.block_id,
                text: text.to_string(),
            }
        };
        let (done, wait) = mpsc::channel();
        if self.send(Job::Flush { command, done }) {
            // Bounded so a wedged worker cannot hang the close forever.
            let _ = wait.recv_timeout(std::time::Duration::from_secs(2));
        }
    }

    fn submit_block(mut self: Pin<&mut Self>, row: i32, offset: i32, text: &QString) {
        let Some(target) = self.rows.get(row as usize).cloned() else {
            return;
        };
        if !target.is_editable_block() {
            return;
        }
        let command = Command::Submit {
            destination: destination(&self.mode, &target),
            block_id: target.block_id,
            text: text.to_string(),
            offset: offset.max(0) as usize,
        };
        self.as_mut().dispatch(Some(command));
    }

    fn indent(mut self: Pin<&mut Self>, row: i32) {
        if let Some(block_id) = self.block_at(row) {
            self.as_mut().dispatch(Some(Command::Indent { block_id }));
        }
    }

    fn outdent(mut self: Pin<&mut Self>, row: i32) {
        if let Some(block_id) = self.block_at(row) {
            self.as_mut().dispatch(Some(Command::Outdent { block_id }));
        }
    }

    fn indent_with_content(mut self: Pin<&mut Self>, row: i32, text: &QString) {
        if let Some(block_id) = self.block_at(row) {
            let text = text.to_string();
            self.as_mut()
                .dispatch(Some(Command::IndentWithContent { block_id, text }));
        }
    }

    fn outdent_with_content(mut self: Pin<&mut Self>, row: i32, text: &QString) {
        if let Some(block_id) = self.block_at(row) {
            let text = text.to_string();
            self.as_mut()
                .dispatch(Some(Command::OutdentWithContent { block_id, text }));
        }
    }

    fn remove(mut self: Pin<&mut Self>, row: i32) {
        if let Some(block_id) = self.block_at(row) {
            self.as_mut().dispatch(Some(Command::Delete { block_id }));
        }
    }

    /// The block an image route lands in: an editable block or a placeholder, never a heading,
    /// an agenda row, or empty space — a drop there is a no-op, and no block is invented.
    fn image_target(&self, row: i32) -> Option<(Destination, i32)> {
        let target = self.rows.get(row as usize)?;
        if !target.is_editable_block() {
            return None;
        }
        Some((destination(&self.mode, target), target.block_id))
    }

    fn paste_image(mut self: Pin<&mut Self>, row: i32, text: &QString, caret: i32) -> i32 {
        let bytes = crate::clipboard::image_png();
        if bytes.is_empty() {
            return 0;
        }
        // Pre-validate on the GUI thread, like drop and /Image: a refused paste dispatches
        // nothing, so no snapshot rebuild can take the typed text the debounce had not saved.
        if let Err(error) = lognotes_core::validate_image(&bytes) {
            self.as_mut().set_note(QString::from(
                format!("could not attach image: {error}").as_str(),
            ));
            return -1;
        }
        let Some((destination, block_id)) = self.image_target(row) else {
            return 0;
        };
        let content = text.to_string();
        let caret = byte_offset(&content, caret.max(0) as u32);
        let alt = format!("Pasted image {}", chrono::Local::now().format("%Y-%m-%d"));
        let reference = reference_len(&alt);
        self.as_mut().dispatch(Some(Command::AttachImage {
            destination,
            block_id,
            content,
            caret,
            bytes,
            alt,
        }));
        reference
    }

    fn attach_image_files(
        mut self: Pin<&mut Self>,
        row: i32,
        text: &QString,
        caret: i32,
        paths: &QString,
    ) {
        let Ok(paths) = serde_json::from_str::<Vec<String>>(&paths.to_string()) else {
            return;
        };
        self.as_mut().attach_files(row, text, caret, paths);
    }

    fn image_file_refusal(self: Pin<&mut Self>, path: &QString) -> QString {
        // GUI thread: size from metadata and a bounded header read, never the whole file.
        // The header carries the magic and the declared size for every accepted format
        // except a JPEG whose frame header sits past the bound; that one passes here and
        // the worker's full validation decides. A small file is read whole, so a renamed
        // text file is still refused by name before anything is dispatched.
        const HEADER_BYTES: u64 = 256 * 1024;
        let path = path.to_string();
        let refusal = match std::fs::metadata(&path) {
            Ok(meta) if meta.len() > lognotes_core::MAX_IMAGE_BYTES as u64 => format!(
                "the image is {} bytes; the limit is {}",
                meta.len(),
                lognotes_core::MAX_IMAGE_BYTES
            ),
            Ok(meta) => {
                use std::io::Read;
                let header = std::fs::File::open(&path).and_then(|file| {
                    let mut bytes = Vec::new();
                    file.take(HEADER_BYTES).read_to_end(&mut bytes)?;
                    Ok(bytes)
                });
                match header {
                    Ok(bytes) => match lognotes_core::validate_image(&bytes) {
                        Ok(_) => String::new(),
                        Err(error) if meta.len() <= HEADER_BYTES => error.to_string(),
                        // Past the bound only a pixel-count refusal is already certain;
                        // anything else may be a header the prefix cut short.
                        Err(error @ lognotes_core::Error::ImageTooManyPixels { .. }) => {
                            error.to_string()
                        }
                        Err(_) => String::new(),
                    },
                    Err(error) => error.to_string(),
                }
            }
            Err(error) => error.to_string(),
        };
        QString::from(refusal.as_str())
    }

    fn attach_image_file(
        mut self: Pin<&mut Self>,
        row: i32,
        text: &QString,
        caret: i32,
        path: &QString,
    ) -> i32 {
        let path = path.to_string();
        let alt = std::path::Path::new(&path)
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .filter(|stem| !stem.trim().is_empty())
            .unwrap_or_else(|| "Image".to_string());
        let reference = reference_len(&alt);
        self.as_mut().attach_files(row, text, caret, vec![path]);
        reference
    }

    fn attach_files(
        mut self: Pin<&mut Self>,
        row: i32,
        text: &QString,
        caret: i32,
        paths: Vec<String>,
    ) {
        if paths.is_empty() {
            return;
        }
        let Some((destination, block_id)) = self.image_target(row) else {
            return;
        };
        let content = text.to_string();
        let caret = byte_offset(&content, caret.max(0) as u32);
        self.as_mut().dispatch(Some(Command::AttachImageFiles {
            destination,
            block_id,
            content,
            caret,
            paths,
        }));
    }

    fn set_collapsed(mut self: Pin<&mut Self>, row: i32, collapsed: bool) {
        if let Some(block_id) = self.block_at(row) {
            self.as_mut().rust_mut().pending_focus = block_id;
            self.as_mut().dispatch(Some(Command::SetCollapsed {
                block_id,
                collapsed,
            }));
        }
    }

    fn set_marker(mut self: Pin<&mut Self>, row: i32, marker: &QString) {
        if let Some(block_id) = self.block_at(row) {
            let marker = parse_marker(&marker.to_string());
            self.as_mut()
                .dispatch(Some(Command::SetMarker { block_id, marker }));
        }
    }

    fn set_marker_with_content(
        mut self: Pin<&mut Self>,
        row: i32,
        marker: &QString,
        text: &QString,
    ) {
        if let Some(block_id) = self.block_at(row) {
            let marker = parse_marker(&marker.to_string());
            let text = text.to_string();
            self.as_mut().dispatch(Some(Command::SetMarkerWithContent {
                block_id,
                marker,
                text,
            }));
        }
    }

    fn set_scheduled_with_content(
        mut self: Pin<&mut Self>,
        row: i32,
        date: &QString,
        text: &QString,
    ) {
        if let Some(block_id) = self.block_at(row) {
            let date = date.to_string();
            let text = text.to_string();
            let date = if date.is_empty() { None } else { Some(date) };
            self.as_mut()
                .dispatch(Some(Command::SetScheduledWithContent {
                    block_id,
                    date,
                    text,
                }));
        }
    }

    fn set_scheduled(mut self: Pin<&mut Self>, row: i32, date: &QString) {
        if let Some(block_id) = self.block_at(row) {
            let date = date.to_string();
            let date = if date.is_empty() { None } else { Some(date) };
            self.as_mut()
                .dispatch(Some(Command::SetScheduled { block_id, date }));
        }
    }

    fn dump_block(mut self: Pin<&mut Self>, row: i32, text: &QString) {
        let Some(block_id) = self.block_at(row) else {
            return;
        };
        let source = text.to_string();
        if let Err(error) = lognotes_core::ai::check_source(&source) {
            self.as_mut().rust_mut().dump = None;
            self.as_mut().set_dump_state(QString::from(
                ai::state_error(&error.to_string(), "").as_str(),
            ));
            return;
        }

        let generation = self.dump_generation.wrapping_add(1);
        self.as_mut().rust_mut().dump_generation = generation;
        self.as_mut().rust_mut().dump = Some(OpenDump {
            generation,
            block_id: block_id as i64,
            row,
            source: source.clone(),
            proposal: None,
        });
        self.as_mut()
            .set_dump_state(QString::from(ai::state_pending().as_str()));

        let pages = page_names_list(&self.page_names.to_string());
        let queue = self.as_mut().qt_thread();
        self.send(Job::DumpPreflight {
            generation,
            source,
            pages,
            queue,
        });
    }

    fn accept_dump(mut self: Pin<&mut Self>, generation: u64, accepted: &QString) {
        let prepared = {
            let Some(dump) = self.dump.as_ref() else {
                return;
            };
            if dump.generation != generation {
                return;
            }
            let Some(proposal) = dump.proposal.as_ref() else {
                return;
            };
            let Ok(indices) = serde_json::from_str::<Vec<usize>>(&accepted.to_string()) else {
                return;
            };
            let roots = proposal.prune(&indices);
            (!roots.is_empty()).then(|| {
                (
                    dump.row,
                    ReplaceBlock {
                        block_id: dump.block_id,
                        base_content: dump.source.clone(),
                        roots,
                    },
                )
            })
        };

        let Some((row, request)) = prepared else {
            self.as_mut().set_dump_state(QString::from(
                ai::state_error("Choose at least one line to keep.", "").as_str(),
            ));
            return;
        };

        self.as_mut().rust_mut().dump = None;
        self.as_mut()
            .set_dump_state(QString::from(ai::state_applying().as_str()));
        let queue = self.as_mut().qt_thread();
        self.send(Job::AcceptDump {
            row,
            request,
            queue,
        });
    }

    fn reject_dump(mut self: Pin<&mut Self>, generation: u64) {
        let Some(dump) = self.dump.as_ref() else {
            return;
        };
        if dump.generation != generation {
            return;
        }
        self.as_mut().rust_mut().dump = None;
        self.as_mut()
            .set_dump_state(QString::from(ai::state_idle().as_str()));
    }

    pub(crate) fn apply_dump(
        mut self: Pin<&mut Self>,
        generation: u64,
        result: Result<ai::DumpProposal, ai::DumpFailure>,
    ) {
        if !self
            .dump
            .as_ref()
            .is_some_and(|dump| dump.generation == generation)
        {
            return;
        }
        match result {
            Ok(proposal) => {
                let state = ai::state_ready(generation, &proposal);
                if let Some(dump) = self.as_mut().rust_mut().dump.as_mut() {
                    dump.proposal = Some(proposal);
                }
                self.as_mut().set_dump_state(QString::from(state.as_str()));
            }
            Err(failure) => {
                self.as_mut().rust_mut().dump = None;
                self.as_mut().set_dump_state(QString::from(
                    ai::state_error(&failure.message, &failure.raw).as_str(),
                ));
            }
        }
    }

    fn rebuild_ai_state(mut self: Pin<&mut Self>) {
        let provider = ai::provider_view();
        let store_data = self.ai_store_data.to_string();
        let test_state = self.rust().ai_test_state.clone();
        let test_message = self.rust().ai_test_message.clone();
        let state = ai::merged_state(&store_data, &provider, &test_state, &test_message);
        self.as_mut().set_ai_state(QString::from(state.as_str()));
    }

    pub(crate) fn apply_ai_store_data(mut self: Pin<&mut Self>, data: String) {
        self.as_mut().rust_mut().ai_store_data = data;
        self.as_mut().rebuild_ai_state();
    }

    pub(crate) fn apply_ai_probe(mut self: Pin<&mut Self>, state: &str, message: &str) {
        {
            let mut rust = self.as_mut().rust_mut();
            rust.ai_test_state = state.to_string();
            rust.ai_test_message = message.to_string();
        }
        self.as_mut().rebuild_ai_state();
    }

    pub(crate) fn apply_ai_sheet(mut self: Pin<&mut Self>, sheet: String) {
        let generation = serde_json::from_str::<serde_json::Value>(&sheet)
            .ok()
            .and_then(|value| {
                value
                    .get("active")
                    .and_then(serde_json::Value::as_bool)
                    .filter(|active| *active)
                    .and(value.get("generation").and_then(serde_json::Value::as_u64))
            })
            .unwrap_or(0);
        self.as_mut().rust_mut().ai_sheet_generation = generation;
        self.as_mut().set_ai_sheet(QString::from(sheet.as_str()));
    }

    pub(crate) fn apply_ai_copy(
        mut self: Pin<&mut Self>,
        text: String,
        sentence: String,
        source: &str,
        nonce: u64,
    ) {
        if source == "root" {
            self.as_mut().set_note(QString::from(sentence.as_str()));
        }
        let payload = serde_json::json!({
            "text": text,
            "sentence": sentence,
            "source": source,
            "nonce": nonce,
        })
        .to_string();
        self.as_mut().set_ai_copy(QString::from(payload.as_str()));
    }

    pub(crate) fn apply_ai_announce(mut self: Pin<&mut Self>, text: String) {
        self.as_mut().set_ai_announce(QString::from(text.as_str()));
    }

    fn set_ai_setting(mut self: Pin<&mut Self>, key: &QString, value: &QString) {
        let queue = self.as_mut().qt_thread();
        self.send(Job::AiSetSetting {
            key: key.to_string(),
            value: value.to_string(),
            queue,
        });
    }

    fn test_ai_connection(mut self: Pin<&mut Self>) {
        if self.rust().ai_test_state == "testing" {
            return;
        }
        {
            let mut rust = self.as_mut().rust_mut();
            rust.ai_test_state = "testing".to_string();
            rust.ai_test_message = "Testing connection…".to_string();
        }
        self.as_mut().rebuild_ai_state();
        let queue = self.as_mut().qt_thread();
        self.send(Job::AiProbe { queue });
    }

    fn clear_ai_test(mut self: Pin<&mut Self>) {
        {
            let mut rust = self.as_mut().rust_mut();
            rust.ai_test_state = "idle".to_string();
            rust.ai_test_message.clear();
        }
        self.as_mut().rebuild_ai_state();
    }

    fn ai_tick(mut self: Pin<&mut Self>) {
        if self.worker.is_none() {
            return;
        }
        let queue = self.as_mut().qt_thread();
        self.send(Job::AiTick { queue });
    }

    fn review_ai_pending(mut self: Pin<&mut Self>, id: i64) {
        let generation = self.rust().ai_sheet_generation.wrapping_add(1);
        self.as_mut().rust_mut().ai_sheet_generation = generation;
        let queue = self.as_mut().qt_thread();
        self.send(Job::AiReviewPending {
            id,
            generation,
            queue,
        });
    }

    fn reject_ai_pending(mut self: Pin<&mut Self>, generation: u64, id: i64) {
        if self.rust().ai_sheet_generation != generation {
            return;
        }
        let queue = self.as_mut().qt_thread();
        self.send(Job::AiRejectPending { id, queue });
    }

    fn ai_sheet_reject(mut self: Pin<&mut Self>, generation: u64) {
        if self.rust().ai_sheet_generation != generation {
            return;
        }
        let feature = serde_json::from_str::<serde_json::Value>(&self.ai_sheet.to_string())
            .ok()
            .and_then(|sheet| {
                sheet
                    .get("feature")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_string)
            });
        if feature.as_deref() == Some("day_close") {
            self.send(Job::DayCloseCancel { generation });
        }
        if feature.as_deref() == Some("weekly_review") {
            self.send(Job::WeeklyCancel { generation });
        }
        if feature.as_deref() == Some("project_digest") {
            self.send(Job::DigestCancel { generation });
        }
        self.as_mut().rust_mut().ai_sheet_generation = 0;
        self.as_mut()
            .set_ai_sheet(QString::from(ai::sheet_closed().as_str()));
    }

    fn ai_sheet_accept(mut self: Pin<&mut Self>, generation: u64, accepted: &QString) {
        if self.rust().ai_sheet_generation != generation {
            return;
        }
        let feature = serde_json::from_str::<serde_json::Value>(&self.ai_sheet.to_string())
            .ok()
            .and_then(|sheet| {
                sheet
                    .get("feature")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_string)
            });
        if feature.as_deref() == Some("day_close") {
            let queue = self.as_mut().qt_thread();
            self.send(Job::DayCloseAccept {
                generation,
                accepted: accepted.to_string(),
                queue,
            });
            return;
        }
        self.as_mut().rust_mut().ai_sheet_generation = 0;
        self.as_mut()
            .set_ai_sheet(QString::from(ai::sheet_closed().as_str()));
    }

    #[cfg_attr(not(feature = "driver"), allow(unused_mut))]
    fn ai_fixture_send(mut self: Pin<&mut Self>, generation: u64) {
        #[cfg(feature = "driver")]
        {
            if self.rust().ai_sheet_generation != generation {
                return;
            }
            let Ok(mut value) =
                serde_json::from_str::<serde_json::Value>(&self.ai_sheet.to_string())
            else {
                return;
            };
            if value.get("mode").and_then(serde_json::Value::as_str) != Some("confirm") {
                return;
            }
            if let Some(object) = value.as_object_mut() {
                object.insert("mode".to_string(), serde_json::json!("busy"));
            }
            self.as_mut()
                .set_ai_sheet(QString::from(value.to_string().as_str()));
            let queue = self.as_mut().qt_thread();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(80));
                let _ = queue.queue(move |journal: Pin<&mut Journal>| {
                    if journal.rust().ai_sheet_generation == generation {
                        journal
                            .set_ai_sheet(QString::from(ai::fixture_result(generation).as_str()));
                    }
                });
            });
        }
        #[cfg(not(feature = "driver"))]
        {
            let _ = generation;
        }
    }

    fn ai_fixture(mut self: Pin<&mut Self>, command: &QString) {
        if !ai::include_fixture() {
            return;
        }
        let command = command.to_string();
        if command == "pending" {
            let queue = self.as_mut().qt_thread();
            self.send(Job::AiFixturePending { queue });
            return;
        }
        #[cfg(feature = "driver")]
        {
            let provider = ai::provider_view();
            let sheet = ai::fixture_sheet(&command, &provider);
            let generation = self.rust().ai_sheet_generation.wrapping_add(1);
            let patched = serde_json::from_str::<serde_json::Value>(&sheet)
                .ok()
                .and_then(|mut value| {
                    value
                        .as_object_mut()?
                        .insert("generation".to_string(), serde_json::json!(generation));
                    Some(value.to_string())
                })
                .unwrap_or(sheet);
            self.as_mut().apply_ai_sheet(patched);
        }
        #[cfg(not(feature = "driver"))]
        {
            let _ = command;
        }
    }

    fn day_close(mut self: Pin<&mut Self>, date: &QString) {
        let date = date.to_string();
        if !lognotes_core::is_date_name(&date) {
            return;
        }
        let generation = self.rust().ai_sheet_generation.wrapping_add(1);
        self.as_mut().rust_mut().ai_sheet_generation = generation;
        let queue = self.as_mut().qt_thread();
        self.send(Job::DayCloseStart {
            date,
            generation,
            queue,
        });
    }

    fn ai_sheet_send(mut self: Pin<&mut Self>, generation: u64) {
        if self.rust().ai_sheet_generation != generation {
            return;
        }
        let queue = self.as_mut().qt_thread();
        self.send(Job::DayCloseSend { generation, queue });
    }

    fn day_close_copy_standup(mut self: Pin<&mut Self>, generation: u64, accepted: &QString) {
        if self.rust().ai_sheet_generation != generation {
            return;
        }
        let queue = self.as_mut().qt_thread();
        self.send(Job::DayCloseCopySheet {
            generation,
            accepted: accepted.to_string(),
            queue,
        });
    }

    fn day_close_copy_standup_root(mut self: Pin<&mut Self>, block_id: i64) {
        let queue = self.as_mut().qt_thread();
        self.send(Job::DayCloseCopyRoot { block_id, queue });
    }

    fn weekly_review(mut self: Pin<&mut Self>) {
        let generation = self.rust().ai_sheet_generation.wrapping_add(1);
        self.as_mut().rust_mut().ai_sheet_generation = generation;
        let queue = self.as_mut().qt_thread();
        self.send(Job::WeeklyStart { generation, queue });
    }

    fn weekly_select_week(mut self: Pin<&mut Self>, generation: u64, choice: &QString) {
        if self.rust().ai_sheet_generation != generation {
            return;
        }
        let queue = self.as_mut().qt_thread();
        self.send(Job::WeeklySelectWeek {
            generation,
            choice: choice.to_string(),
            queue,
        });
    }

    fn weekly_send(mut self: Pin<&mut Self>, generation: u64) {
        if self.rust().ai_sheet_generation != generation {
            return;
        }
        let queue = self.as_mut().qt_thread();
        self.send(Job::WeeklySend { generation, queue });
    }

    fn weekly_accept(
        mut self: Pin<&mut Self>,
        generation: u64,
        accepted: &QString,
        include_draft: bool,
    ) {
        if self.rust().ai_sheet_generation != generation {
            return;
        }
        let queue = self.as_mut().qt_thread();
        self.send(Job::WeeklyAccept {
            generation,
            accepted: accepted.to_string(),
            include_draft,
            queue,
        });
    }

    fn weekly_draft_start(mut self: Pin<&mut Self>, generation: u64, accepted: &QString) {
        if self.rust().ai_sheet_generation != generation {
            return;
        }
        let queue = self.as_mut().qt_thread();
        self.send(Job::WeeklyDraftStart {
            generation,
            accepted: accepted.to_string(),
            queue,
        });
    }

    fn weekly_draft_send(mut self: Pin<&mut Self>, generation: u64) {
        if self.rust().ai_sheet_generation != generation {
            return;
        }
        let queue = self.as_mut().qt_thread();
        self.send(Job::WeeklyDraftSend { generation, queue });
    }

    fn weekly_draft_cancel(mut self: Pin<&mut Self>, generation: u64) {
        if self.rust().ai_sheet_generation != generation {
            return;
        }
        let queue = self.as_mut().qt_thread();
        self.send(Job::WeeklyDraftCancel { generation, queue });
    }

    fn weekly_draft_selection_changed(mut self: Pin<&mut Self>, generation: u64) {
        if self.rust().ai_sheet_generation != generation {
            return;
        }
        let queue = self.as_mut().qt_thread();
        self.send(Job::WeeklyDraftSelectionChanged { generation, queue });
    }

    fn project_digest(mut self: Pin<&mut Self>, page: &QString, full: bool) {
        let page = page.to_string();
        if page.trim().is_empty() || self.worker.is_none() {
            return;
        }
        let generation = self.rust().ai_sheet_generation.wrapping_add(1);
        self.as_mut().rust_mut().ai_sheet_generation = generation;
        let queue = self.as_mut().qt_thread();
        self.send(Job::DigestStart {
            page,
            full,
            generation,
            queue,
        });
    }

    fn digest_full(mut self: Pin<&mut Self>, generation: u64) {
        if self.rust().ai_sheet_generation != generation {
            return;
        }
        let queue = self.as_mut().qt_thread();
        self.send(Job::DigestFull { generation, queue });
    }

    fn digest_send(mut self: Pin<&mut Self>, generation: u64) {
        if self.rust().ai_sheet_generation != generation {
            return;
        }
        let queue = self.as_mut().qt_thread();
        self.send(Job::DigestSend { generation, queue });
    }

    fn digest_accept(
        mut self: Pin<&mut Self>,
        generation: u64,
        accepted: &QString,
        clear_brief: bool,
    ) {
        if self.rust().ai_sheet_generation != generation {
            return;
        }
        let queue = self.as_mut().qt_thread();
        self.send(Job::DigestAccept {
            generation,
            accepted: accepted.to_string(),
            clear_brief,
            queue,
        });
    }

    fn digest_confirm_back(mut self: Pin<&mut Self>, generation: u64) {
        if self.rust().ai_sheet_generation != generation {
            return;
        }
        let queue = self.as_mut().qt_thread();
        self.send(Job::DigestConfirmBack { generation, queue });
    }

    fn digest_stale_refresh(mut self: Pin<&mut Self>, generation: u64) {
        if self.rust().ai_sheet_generation != generation {
            return;
        }
        let next = if generation == 0 {
            1
        } else {
            generation.wrapping_add(1)
        };
        self.as_mut().rust_mut().ai_sheet_generation = next;
        let queue = self.as_mut().qt_thread();
        self.send(Job::DigestStaleRefresh { generation, queue });
    }

    fn digest_advance(mut self: Pin<&mut Self>, generation: u64) {
        if self.rust().ai_sheet_generation != generation {
            return;
        }
        let queue = self.as_mut().qt_thread();
        self.send(Job::DigestAdvance { generation, queue });
    }

    fn digest_refresh_all(mut self: Pin<&mut Self>) {
        if self.worker.is_none() {
            return;
        }
        let generation = self.rust().ai_sheet_generation.wrapping_add(1);
        self.as_mut().rust_mut().ai_sheet_generation = generation;
        let queue = self.as_mut().qt_thread();
        self.send(Job::DigestRefreshAll { generation, queue });
    }

    fn digest_batch_send(mut self: Pin<&mut Self>, generation: u64) {
        if self.rust().ai_sheet_generation != generation {
            return;
        }
        let queue = self.as_mut().qt_thread();
        self.send(Job::DigestBatchSend { generation, queue });
    }

    fn digest_batch_close(mut self: Pin<&mut Self>, generation: u64) {
        if self.rust().ai_sheet_generation != generation {
            return;
        }
        let queue = self.as_mut().qt_thread();
        self.send(Job::DigestCancel { generation });
        self.as_mut().rust_mut().ai_sheet_generation = 0;
        self.as_mut()
            .set_ai_sheet(QString::from(ai::sheet_closed().as_str()));
        let _ = queue;
    }

    fn digest_set_opt_in(mut self: Pin<&mut Self>, page: &QString, opted: bool) {
        let queue = self.as_mut().qt_thread();
        self.send(Job::DigestOptIn {
            page: page.to_string(),
            opted,
            queue,
        });
    }

    fn digest_remove_opt_in(mut self: Pin<&mut Self>, page_id: i64) {
        let queue = self.as_mut().qt_thread();
        self.send(Job::DigestRemoveOptIn { page_id, queue });
    }

    fn digest_dismiss_reconciliation(mut self: Pin<&mut Self>) {
        let queue = self.as_mut().qt_thread();
        self.send(Job::DigestDismissReconciliation { queue });
    }

    fn clear_ai_announce(mut self: Pin<&mut Self>) {
        self.as_mut().set_ai_announce(QString::from(""));
    }

    fn show_journal(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().mode = Mode::Journal;
        self.as_mut().dispatch(None);
    }

    fn show_journal_days(mut self: Pin<&mut Self>, days: i32) {
        self.as_mut().rust_mut().mode = Mode::Journal;
        let mut dates = self.dates.clone();
        if dates.is_empty() {
            dates = today_chunk(CHUNK_DAYS);
        }
        while dates.len() < days.max(0) as usize {
            let Some(oldest) = dates.last().cloned() else {
                break;
            };
            dates.extend(older_chunk(&oldest, CHUNK_DAYS));
        }
        self.as_mut().rust_mut().dates = dates;
        self.as_mut().dispatch(None);
    }

    fn row_for_block(&self, block_id: i32) -> i32 {
        self.rows
            .iter()
            .position(|row| {
                (row.is_editable_block() || row.kind == Kind::AgendaRow) && row.block_id == block_id
            })
            .map_or(-1, |row| row as i32)
    }

    fn first_editable_row(&self) -> i32 {
        self.rows
            .iter()
            .position(Row::is_editable_block)
            .map_or(-1, |row| row as i32)
    }

    fn first_editable_row_from(&self, start: i32) -> i32 {
        let start = start.max(0) as usize;
        self.rows
            .iter()
            .enumerate()
            .skip(start)
            .find(|(_, row)| row.is_editable_block())
            .map_or(-1, |(row, _)| row as i32)
    }

    fn open_page(mut self: Pin<&mut Self>, name: &QString) {
        let name = name.to_string();
        if name.trim().is_empty() {
            return;
        }
        self.as_mut().rust_mut().mode = Mode::Page(name.clone());
        if lognotes_core::is_date_name(&name) {
            // A date is an address, not a document: opening one must not write a page row.
            self.as_mut().dispatch(None);
        } else {
            // Opening a page from a link can name one that was never written: create it, so the click
            // lands on a page you can type in rather than on an empty view that refuses a keystroke.
            self.as_mut().dispatch(Some(Command::OpenPage { name }));
        }
    }

    fn show_page(mut self: Pin<&mut Self>, name: &QString) {
        let name = name.to_string();
        if name.trim().is_empty() {
            return;
        }
        self.as_mut().rust_mut().mode = Mode::Page(name);
        self.as_mut().dispatch(None);
    }

    fn create_board(mut self: Pin<&mut Self>, name: &QString) {
        let name = name.to_string().trim().to_string();
        if name.is_empty() {
            return;
        }
        self.as_mut().rust_mut().mode = Mode::Page(name.clone());
        self.as_mut().dispatch(Some(Command::BoardCreate { name }));
    }

    fn board_save_document(self: Pin<&mut Self>, document: &QString) {
        let name = self.board_name.clone();
        if name.is_empty() {
            return;
        }
        if let Some(worker) = &self.worker {
            let _ = worker.send(Job::SaveDocument {
                name,
                document: document.to_string(),
            });
        }
    }

    fn board_request_blocks(mut self: Pin<&mut Self>, ids: &QString) {
        let ids: Vec<i64> = serde_json::from_str(&ids.to_string()).unwrap_or_default();
        if ids.is_empty() {
            self.as_mut().set_board_blocks(QString::from("{}"));
            return;
        }
        let queue = self.as_mut().qt_thread();
        self.send(Job::Blocks { ids, queue });
    }

    fn board_open_block(
        mut self: Pin<&mut Self>,
        block_id: i32,
        page_name: &QString,
        journal_date: &QString,
    ) {
        let json = json!({
            "blockId": block_id,
            "page": page_name.to_string(),
            "date": journal_date.to_string(),
        })
        .to_string();
        self.as_mut().set_board_open(QString::from(json.as_str()));
    }

    fn board_web_url(&self) -> QString {
        QString::from(&board_web_url())
    }

    fn board_begin_pick(mut self: Pin<&mut Self>) {
        self.as_mut()
            .set_board_pick(QString::from(r#"{"mode":"add","elementId":""}"#));
    }

    fn board_pick_block(mut self: Pin<&mut Self>, element_id: &QString) {
        let json = json!({
            "mode": "relink",
            "elementId": element_id.to_string(),
        })
        .to_string();
        self.as_mut().set_board_pick(QString::from(json.as_str()));
    }

    fn board_clear_pick(mut self: Pin<&mut Self>) {
        self.as_mut().set_board_pick(QString::from(""));
    }

    fn board_clear_open(mut self: Pin<&mut Self>) {
        self.as_mut().set_board_open(QString::from(""));
    }

    fn open_search(mut self: Pin<&mut Self>, query: &QString) {
        let query = query.to_string().trim().to_string();
        if query.is_empty() {
            return;
        }
        self.as_mut().rust_mut().mode = Mode::Search(query);
        self.as_mut().dispatch(None);
    }

    fn in_fence(self: Pin<&mut Self>, text: &QString, position: i32) -> bool {
        let text = text.to_string();
        markdown::in_fence(&text, byte_offset(&text, position.max(0) as u32))
    }

    fn raw_position(self: Pin<&mut Self>, text: &QString, images: &QString, shown: i32) -> i32 {
        let text = text.to_string();
        let stored = stored_hashes(&images.to_string());
        markdown::raw_position(&text, shown.max(0) as usize, &|hash| stored.contains(hash)) as i32
    }

    fn link_at(self: Pin<&mut Self>, text: &QString, position: i32) -> QString {
        let text = text.to_string();
        let Some(link) = markdown::link_at(&text, byte_offset(&text, position.max(0) as u32))
        else {
            return QString::from("");
        };
        let target = match link.kind {
            LinkKind::Url => link.target,
            LinkKind::Page | LinkKind::Tag => format!("page:{}", link.target),
        };
        QString::from(target.as_str())
    }

    fn link_query(self: Pin<&mut Self>, text: &QString, position: i32) -> QString {
        let text = text.to_string();
        let json = link_query_json(&text, position.max(0) as u32);
        QString::from(json.as_str())
    }

    fn request_completion(mut self: Pin<&mut Self>, kind: &QString, query: &QString) {
        if self.worker.is_none() {
            return;
        }
        let generation = self.completion_generation.wrapping_add(1);
        self.as_mut().rust_mut().completion_generation = generation;
        let queue = self.as_mut().qt_thread();
        self.send(Job::Completion {
            kind: kind.to_string(),
            query: query.to_string(),
            generation,
            queue,
        });
    }

    fn search(mut self: Pin<&mut Self>, query: &QString) {
        if self.worker.is_none() {
            return;
        }
        let queue = self.as_mut().qt_thread();
        self.send(Job::Search {
            query: query.to_string(),
            queue,
        });
    }

    fn open_block(
        mut self: Pin<&mut Self>,
        block_id: i32,
        page_name: &QString,
        journal_date: &QString,
    ) {
        let date = journal_date.to_string();
        let name = page_name.to_string();
        if !date.is_empty() {
            // A journalled block: load the chunk that ends on its day, as if the column had scrolled there.
            let mut rust = self.as_mut().rust_mut();
            rust.mode = Mode::Journal;
            rust.dates = chunk_from(&date, CHUNK_DAYS);
        } else if !name.trim().is_empty() {
            self.as_mut().rust_mut().mode = Mode::Page(name);
        } else {
            return;
        }
        self.as_mut().rust_mut().pending_focus = block_id;
        self.as_mut().dispatch(None);
    }

    fn clear_focus_row(mut self: Pin<&mut Self>) {
        self.as_mut().set_focus_row(-1);
    }

    fn apply_theme(mut self: Pin<&mut Self>, name: &QString) {
        let name = name.to_string().trim().to_string();
        if name.is_empty() {
            return;
        }
        let name = name.as_str();
        // Show it at once; the write only has to reach the store before the next launch.
        self.as_mut().set_theme(QString::from(name));
        // A fancy built-in's preset font lands in the legacy setting on activation, so the notes
        // change family with the colours rather than on the next snapshot.
        if let Some(family) = theme::preset_font_family(name) {
            self.as_mut().set_font_family(QString::from(family));
        }

        let dates = self.dates.clone();
        if dates.is_empty() || self.worker.is_none() {
            return;
        }
        let queue = self.as_mut().qt_thread();
        let mode = self.mode.clone();
        self.send(Job::Run {
            command: Some(Command::SetTheme {
                name: name.to_string(),
            }),
            dates,
            mode,
            queue,
        });
    }

    fn apply_window_theme(self: Pin<&mut Self>, dark: bool) {
        crate::window::set_dark_frame(dark);
    }

    fn apply_font_family(mut self: Pin<&mut Self>, name: &QString) {
        let name = name.to_string().trim().to_string();
        // Show it at once; the write only has to reach the store before the next launch.
        self.as_mut().set_font_family(QString::from(name.as_str()));

        let dates = self.dates.clone();
        if dates.is_empty() || self.worker.is_none() {
            return;
        }
        let queue = self.as_mut().qt_thread();
        let mode = self.mode.clone();
        self.send(Job::Run {
            command: Some(Command::SetFontFamily { name }),
            dates,
            mode,
            queue,
        });
    }

    fn save_custom_theme(mut self: Pin<&mut Self>, draft: &QString) {
        self.as_mut().dispatch(Some(Command::SaveCustomTheme {
            json: draft.to_string(),
        }));
    }

    fn delete_custom_theme(mut self: Pin<&mut Self>, id: &QString) {
        let id = id.to_string().trim().to_string();
        if !id.is_empty() {
            self.as_mut()
                .dispatch(Some(Command::DeleteCustomTheme { id }));
        }
    }

    fn apply_note_size(mut self: Pin<&mut Self>, size: i32) {
        let bounded = lognotes_core::note_size_from_setting(Some(&size.to_string())) as i32;
        // Show it at once; the write only has to reach the store before the next launch.
        self.as_mut().set_note_size(bounded);
        let dates = self.dates.clone();
        if dates.is_empty() || self.worker.is_none() {
            return;
        }
        let queue = self.as_mut().qt_thread();
        let mode = self.mode.clone();
        self.send(Job::Run {
            command: Some(Command::SetNoteSize {
                size: bounded as u32,
            }),
            dates,
            mode,
            queue,
        });
    }

    fn toggle_favourite(mut self: Pin<&mut Self>, name: &QString, favourite: bool) {
        let name = name.to_string();
        if name.trim().is_empty() {
            return;
        }
        self.as_mut()
            .dispatch(Some(Command::SetFavourite { name, favourite }));
    }

    fn set_day_mode(mut self: Pin<&mut Self>, date: &QString, mode: &QString) {
        let date = date.to_string();
        if date.trim().is_empty() {
            return;
        }
        let mode = match mode.to_string().trim() {
            "remote" => Some(DayMode::Remote),
            "office" => Some(DayMode::Office),
            "" => None,
            _ => return,
        };
        self.as_mut()
            .dispatch(Some(Command::SetDayMode { date, mode }));
    }

    fn shift_remote_calendar(mut self: Pin<&mut Self>, steps: i32) {
        self.as_mut()
            .dispatch(Some(Command::ShiftRemoteCalendar { steps }));
    }

    fn reset_remote_calendar(mut self: Pin<&mut Self>) {
        self.as_mut().dispatch(Some(Command::ResetRemoteCalendar));
    }

    fn show_note(mut self: Pin<&mut Self>, text: &QString) {
        let text = text.to_string();
        if !text.is_empty() {
            self.as_mut().set_note(QString::from(text.as_str()));
        }
    }

    /// Called on the GUI thread when a search answer arrives.
    /// Answer the settings page: what happened, the backups there are now, any check warning, and
    /// the disk-use figures. Passing `-1` marks a value unavailable rather than zero.
    #[allow(clippy::too_many_arguments)]
    fn apply_settings(
        mut self: Pin<&mut Self>,
        note: String,
        backups: String,
        warning: String,
        image_count: i64,
        image_bytes: i64,
        cache_bytes: i64,
        backup_count: i64,
        backup_bytes: i64,
    ) {
        self.as_mut().set_note(QString::from(note.as_str()));
        self.as_mut().set_backups(QString::from(backups.as_str()));
        self.as_mut()
            .set_backup_warning(QString::from(warning.as_str()));
        self.as_mut().set_image_count(image_count);
        self.as_mut().set_image_bytes(image_bytes);
        self.as_mut().set_cache_bytes(cache_bytes);
        self.as_mut().set_backup_count(backup_count);
        self.as_mut().set_backup_bytes(backup_bytes);
        self.as_mut().set_storage_loading(false);
    }

    /// The answer to a restore check: waiting for confirmation, or refused with a message.
    fn apply_restore_check(mut self: Pin<&mut Self>, state: String, error: String) {
        self.as_mut()
            .set_restore_check(QString::from(state.as_str()));
        self.as_mut()
            .set_restore_error(QString::from(error.as_str()));
    }

    fn apply_search(mut self: Pin<&mut Self>, json: String) {
        self.as_mut().set_hits(QString::from(json.as_str()));
    }

    /// Called on the GUI thread when a completion answer arrives.
    fn apply_completion(mut self: Pin<&mut Self>, json: String) {
        self.as_mut().set_completion(QString::from(json.as_str()));
    }

    fn apply_more(mut self: Pin<&mut Self>, outcome: Outcome) {
        let active_theme = theme::active_from_json(&outcome.themes, &outcome.theme);
        let agenda = agenda_rows(&outcome.agenda, &active_theme);
        let mut rows = Vec::new();
        for (index, day) in outcome.days.iter().enumerate() {
            if !shows_day(index, &day.blocks) {
                continue;
            }
            rows.extend(day_rows(
                &day.journal_date,
                &day.blocks,
                &outcome.diagrams,
                &outcome.images,
                &active_theme,
                day.mode,
                has_close_root(&day.blocks),
            ));
            if index == 0 && !agenda.is_empty() {
                rows.extend(agenda.iter().cloned());
            }
        }
        if rows.is_empty() {
            rows.extend(agenda.iter().cloned());
        }
        let old_len = self.rows.len();
        if old_len > 0 && rows.len() >= old_len && rows[..old_len] == self.rows[..] {
            if rows.len() > old_len {
                let first = old_len as i32;
                let last = (rows.len() - 1) as i32;
                let parent = QModelIndex::default();
                self.as_mut().begin_insert_rows(&parent, first, last);
                self.as_mut().rust_mut().rows = rows;
                self.as_mut().end_insert_rows();
            }
            self.as_mut().set_loaded_days(outcome.days.len() as i32);
            self.as_mut()
                .set_page_names(QString::from(outcome.page_names.as_str()));
            self.as_mut()
                .set_board_names(QString::from(outcome.board_names.as_str()));
            return;
        }
        self.apply(outcome);
    }

    fn undo(mut self: Pin<&mut Self>) {
        self.as_mut().dispatch(Some(Command::Undo));
    }

    fn redo(mut self: Pin<&mut Self>) {
        self.as_mut().dispatch(Some(Command::Redo));
    }

    fn set_agent_busy(self: Pin<&mut Self>, busy: bool) {
        crate::bridge::set_busy(busy);
    }

    fn start_bridge(mut self: Pin<&mut Self>) {
        if self.bridge_started {
            return;
        }
        let Some(database) = DATABASE_PATH.get() else {
            return;
        };
        let Some(worker) = self.worker.clone() else {
            return;
        };
        let queue = self.as_mut().qt_thread();
        if crate::bridge::start(database, worker, queue) {
            self.as_mut().rust_mut().bridge_started = true;
        }
    }

    fn dispatch(mut self: Pin<&mut Self>, command: Option<Command>) {
        let dates = self.dates.clone();
        if dates.is_empty() || self.worker.is_none() {
            return;
        }
        let queue = self.as_mut().qt_thread();
        let mode = self.mode.clone();
        self.send(Job::Run {
            command,
            dates,
            mode,
            queue,
        });
    }

    /// Called on the GUI thread once the worker has finished: swap in the new rows.
    fn apply_blocks(mut self: Pin<&mut Self>, json: String) {
        self.as_mut().set_board_blocks(QString::from(json.as_str()));
    }

    fn apply(mut self: Pin<&mut Self>, outcome: Outcome) {
        self.as_mut().rust_mut().mode = outcome.mode.clone();
        let query = match &outcome.mode {
            Mode::Search(query) => query.as_str(),
            Mode::Journal | Mode::Page(_) => "",
        };
        self.as_mut().set_view_query(QString::from(query));
        if let Some(note) = &outcome.note {
            self.as_mut().set_note(QString::from(note.as_str()));
        }
        if !outcome.backup_warning.is_empty() {
            self.as_mut()
                .set_backup_warning(QString::from(outcome.backup_warning.as_str()));
        }
        if let Some(state) = &outcome.dump_state {
            self.as_mut().set_dump_state(QString::from(state.as_str()));
        }

        if let Some(error) = &outcome.error {
            self.as_mut()
                .set_themes(QString::from(outcome.themes.as_str()));
            self.as_mut().set_error(QString::from(error.as_str()));
            self.as_mut().set_ready(false);
            self.as_mut().bump_revision();
            return;
        }

        self.as_mut().set_remote_current(QString::from(
            remote_quarter_json(&outcome.remote.current).as_str(),
        ));
        self.as_mut().set_remote_history(QString::from(
            remote_history_json(&outcome.remote.history).as_str(),
        ));
        self.as_mut().set_remote_forecast(QString::from(
            remote_forecast_json(&outcome.remote.forecast).as_str(),
        ));
        self.as_mut().set_remote_totals(QString::from(
            remote_totals_json(&outcome.remote.totals).as_str(),
        ));
        self.as_mut().set_remote_calendar(QString::from(
            remote_calendar_json(&outcome.remote.calendar).as_str(),
        ));
        self.as_mut().set_page_day_mode(QString::from(
            outcome
                .page
                .as_ref()
                .and_then(|page| page.mode)
                .map(DayMode::label)
                .unwrap_or(""),
        ));
        self.as_mut().set_page_name(match &outcome.mode {
            Mode::Page(name) => QString::from(name.as_str()),
            Mode::Journal | Mode::Search(_) => QString::from(""),
        });

        if outcome.ready {
            self.as_mut().start_bridge();
        }

        if let Some(board) = &outcome.board {
            let document = board.document.clone();
            if let Mode::Page(name) = &outcome.mode {
                self.as_mut().rust_mut().board_name = name.clone();
            }
            self.as_mut().begin_reset_model();
            {
                let mut rust = self.as_mut().rust_mut();
                rust.rows.clear();
                rust.pending_focus = -1;
                rust.can_undo = outcome.can_undo;
                rust.can_redo = outcome.can_redo;
            }
            self.as_mut().end_reset_model();
            self.as_mut().set_error(QString::from(""));
            self.as_mut().set_ready(outcome.ready);
            self.as_mut().set_can_undo(outcome.can_undo);
            self.as_mut().set_can_redo(outcome.can_redo);
            self.as_mut()
                .set_sidebar(QString::from(outcome.sidebar.as_str()));
            self.as_mut().set_loaded_days(outcome.days.len() as i32);
            self.as_mut()
                .set_theme(QString::from(outcome.theme.as_str()));
            self.as_mut()
                .set_font_family(QString::from(outcome.font_family.as_str()));
            self.as_mut()
                .set_themes(QString::from(outcome.themes.as_str()));
            self.as_mut().set_note_size(outcome.note_size as i32);
            self.as_mut().set_view(QString::from("board"));
            self.as_mut().set_board(QString::from(document.as_str()));
            self.as_mut().set_page_favourite(outcome.page_favourite);
            self.as_mut()
                .set_page_names(QString::from(outcome.page_names.as_str()));
            self.as_mut()
                .set_board_names(QString::from(outcome.board_names.as_str()));
            self.as_mut().set_focus_row(-1);
            self.as_mut().bump_revision();
            return;
        }
        self.as_mut().set_board(QString::from(""));
        self.as_mut().set_board_blocks(QString::from(""));

        let pending = self.pending_focus;
        let focus;
        {
            let active_theme = theme::active_from_json(&outcome.themes, &outcome.theme);
            let agenda = agenda_rows(&outcome.agenda, &active_theme);
            let mut rows = Vec::new();
            if outcome.view == "search" {
                rows.extend(outcome.search_rows.iter().cloned());
            }
            if let Some(page) = &outcome.page {
                self.as_mut().begin_reset_model();
                rows.push(page_header(
                    &page.name,
                    page.journal_date.as_deref(),
                    page.mode,
                    day_written(&page.blocks),
                    has_close_root(&page.blocks),
                ));
                rows.extend(
                    day_rows(
                        &page.name,
                        &page.blocks,
                        &outcome.diagrams,
                        &outcome.images,
                        &active_theme,
                        page.mode,
                        has_close_root(&page.blocks),
                    )
                    .into_iter()
                    .skip(1),
                );
                rows.extend(reference_rows(&page.references, &active_theme));
                focus = outcome
                    .focus_row
                    .unwrap_or_else(|| row_of_block(&rows, pending));
                let mut rust = self.as_mut().rust_mut();
                rust.pending_focus = -1;
                rust.rows = rows;
                rust.can_undo = outcome.can_undo;
                rust.can_redo = outcome.can_redo;
                drop(rust);
                self.as_mut().set_error(QString::from(""));
                self.as_mut().set_ready(true);
                self.as_mut().set_can_undo(outcome.can_undo);
                self.as_mut().set_can_redo(outcome.can_redo);
                self.as_mut()
                    .set_sidebar(QString::from(outcome.sidebar.as_str()));
                self.as_mut().set_loaded_days(outcome.days.len() as i32);
                self.as_mut()
                    .set_theme(QString::from(outcome.theme.as_str()));
                self.as_mut()
                    .set_font_family(QString::from(outcome.font_family.as_str()));
                self.as_mut()
                    .set_themes(QString::from(outcome.themes.as_str()));
                self.as_mut().set_note_size(outcome.note_size as i32);
                self.as_mut().set_view(QString::from(outcome.view));
                self.as_mut().set_page_favourite(outcome.page_favourite);
                self.as_mut().set_page_linked(
                    outcome
                        .page
                        .as_ref()
                        .map(|page| page.linked_count as i32)
                        .unwrap_or(0),
                );
                self.as_mut()
                    .set_page_names(QString::from(outcome.page_names.as_str()));
                self.as_mut()
                    .set_board_names(QString::from(outcome.board_names.as_str()));
                self.as_mut().set_focus_row(focus);
                self.as_mut().end_reset_model();
                self.as_mut().bump_revision();
                return;
            }
            for (index, day) in outcome.days.iter().enumerate() {
                if !shows_day(index, &day.blocks) {
                    continue;
                }
                rows.extend(day_rows(
                    &day.journal_date,
                    &day.blocks,
                    &outcome.diagrams,
                    &outcome.images,
                    &active_theme,
                    day.mode,
                    has_close_root(&day.blocks),
                ));
                if index == 0 && !agenda.is_empty() {
                    // "Right under today's blocks": today is the newest day in the column.
                    rows.extend(agenda.iter().cloned());
                }
            }
            if rows.is_empty() {
                rows.extend(agenda.iter().cloned());
            }

            focus = outcome
                .focus_row
                .unwrap_or_else(|| row_of_block(&rows, pending));
            self.as_mut().begin_reset_model();
            let mut rust = self.as_mut().rust_mut();
            rust.pending_focus = -1;
            rust.rows = rows;
            rust.can_undo = outcome.can_undo;
            rust.can_redo = outcome.can_redo;
        }
        self.as_mut().set_error(QString::from(""));
        self.as_mut().set_ready(outcome.ready);
        self.as_mut().set_can_undo(outcome.can_undo);
        self.as_mut().set_can_redo(outcome.can_redo);
        self.as_mut()
            .set_sidebar(QString::from(outcome.sidebar.as_str()));
        self.as_mut().set_loaded_days(outcome.days.len() as i32);
        self.as_mut()
            .set_theme(QString::from(outcome.theme.as_str()));
        self.as_mut()
            .set_font_family(QString::from(outcome.font_family.as_str()));
        self.as_mut()
            .set_themes(QString::from(outcome.themes.as_str()));
        self.as_mut().set_note_size(outcome.note_size as i32);
        self.as_mut().set_view(QString::from(outcome.view));
        self.as_mut().set_page_favourite(outcome.page_favourite);
        self.as_mut().set_page_linked(0);
        self.as_mut()
            .set_page_names(QString::from(outcome.page_names.as_str()));
        self.as_mut()
            .set_board_names(QString::from(outcome.board_names.as_str()));
        self.as_mut().set_focus_row(focus);
        self.as_mut().end_reset_model();
        self.as_mut().bump_revision();
    }

    fn bump_revision(mut self: Pin<&mut Self>) {
        let next = self.revision.wrapping_add(1);
        self.as_mut().set_revision(next);
    }
}

fn apply_page_action(
    store: &mut Store,
    mode: &Mode,
    action: PageActionKind,
) -> (String, Option<Mode>) {
    let page_name = match mode {
        Mode::Page(name) => name,
        Mode::Journal | Mode::Search(_) => {
            return ("no page is in view".to_string(), None);
        }
    };
    let page = store.page_by_name(page_name).ok().flatten();

    match action {
        PageActionKind::Rename(new_name) => match page {
            Some(page) => match store.rename_page(page.id, &new_name) {
                Ok(changed) => {
                    let note = format!(
                        "Renamed to {new_name}; {} blocks rewritten, {} plain mentions left",
                        changed.blocks, changed.mentions
                    );
                    (note, Some(Mode::Page(new_name)))
                }
                Err(error) => (error.to_string(), None),
            },
            None => (
                "that page is no longer there".to_string(),
                Some(Mode::Journal),
            ),
        },
        PageActionKind::Delete => match page {
            Some(page) => {
                let name = page.name.clone();
                match store.delete_page(page.id) {
                    Ok(()) => (format!("Deleted {name}"), Some(Mode::Journal)),
                    Err(error) => (error.to_string(), None),
                }
            }
            None => (
                "that page is no longer there".to_string(),
                Some(Mode::Journal),
            ),
        },
    }
}

/// The calendar offset a command leaves behind: only the two calendar commands move it, clamped to
/// core's bound so the worker's own state can never wander past what the query will echo. Every
/// other command — a day-mode change included — leaves it exactly where it was.
fn remote_calendar_offset_after(current: i32, command: &Command) -> i32 {
    let limit = lognotes_core::REMOTE_CALENDAR_OFFSET_LIMIT;
    match command {
        Command::ShiftRemoteCalendar { steps } => {
            current.saturating_add(*steps).clamp(-limit, limit)
        }
        Command::ResetRemoteCalendar => 0,
        _ => current.clamp(-limit, limit),
    }
}

#[cfg(test)]
mod tests {
    use super::day_close::{DayCloseRun, DayCloseWorker};
    use super::*;
    use lognotes_core::{RemoteCalendarCounts, RemoteCalendarDay, Store};

    fn run_test(store: &mut Store, command: Command) -> Result<(), String> {
        run_command(store, command).map(|_| ())
    }

    fn block(id: i64, depth: u32, content: &str) -> BlockRow {
        BlockRow {
            id,
            parent_id: None,
            depth,
            order_key: String::new(),
            content: content.to_string(),
            marker: None,
            scheduled_date: None,
            collapsed: false,
            child_count: 0,
        }
    }

    #[test]
    fn a_role_asked_for_a_row_the_model_dropped_answers_with_its_type() {
        assert_eq!(role_default(Role::Depth).value::<i32>(), Some(0));
        assert_eq!(role_default(Role::BlockId).value::<i64>(), Some(-1));
        assert_eq!(role_default(Role::Written).value::<bool>(), Some(false));
        assert_eq!(
            role_default(Role::Text)
                .value::<QString>()
                .map(|text| text.to_string()),
            Some(String::new())
        );
        assert_eq!(
            role_default(Role::Date)
                .value::<QString>()
                .map(|date| date.to_string()),
            Some(String::new())
        );
    }

    #[test]
    fn an_empty_day_renders_a_heading_and_one_placeholder() {
        let rows = day_rows(
            "2026-04-13",
            &[],
            &HashMap::new(),
            &HashMap::new(),
            &theme::active_from_json(&theme::builtins_json(), "light"),
            None,
            false,
        );

        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].kind, Kind::Heading);
        assert_eq!(rows[0].date, "2026-04-13");
        assert_eq!(rows[1].kind, Kind::Placeholder);
        assert_eq!(rows[1].block_id, -1, "the placeholder is never a real row");
    }

    #[test]
    fn a_day_renders_its_blocks_under_the_heading_with_depth() {
        let rows = day_rows(
            "2026-04-13",
            &[block(7, 0, "one"), block(8, 1, "two")],
            &HashMap::new(),
            &HashMap::new(),
            &theme::active_from_json(&theme::builtins_json(), "light"),
            None,
            false,
        );

        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].kind, Kind::Heading);
        assert_eq!((rows[1].block_id, rows[1].depth), (7, 0));
        assert_eq!((rows[2].block_id, rows[2].depth), (8, 1));
        assert!(rows[1..].iter().all(|row| row.kind == Kind::Block));
    }

    #[test]
    fn a_past_day_with_nothing_in_it_is_not_shown() {
        assert!(shows_day(0, &[]), "today is shown even when it is empty");
        assert!(
            !shows_day(1, &[]),
            "yesterday is not, when nothing was written"
        );
        assert!(shows_day(1, &[block(1, 0, "something")]));
    }

    #[test]
    fn an_agenda_renders_a_section_heading_and_its_rows() {
        let agenda = vec![lognotes_core::AgendaRow {
            block: block(9, 0, "pay the bill"),
            page_name: "2026-04-11".to_string(),
            journal_date: Some("2026-04-11".to_string()),
            overdue: true,
        }];

        let rows = agenda_rows(
            &agenda,
            &theme::active_from_json(&theme::builtins_json(), "light"),
        );

        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].kind, Kind::AgendaHeader);
        assert_eq!(rows[0].text, "Scheduled");
        assert_eq!(rows[1].kind, Kind::AgendaRow);
        assert_eq!(rows[1].block_id, 9);
        assert!(rows[1].overdue);
        assert_eq!(rows[1].source, "2026-04-11");
    }

    #[test]
    fn nothing_scheduled_means_no_section_at_all() {
        assert!(
            agenda_rows(
                &[],
                &theme::active_from_json(&theme::builtins_json(), "light")
            )
            .is_empty()
        );
    }

    #[test]
    fn a_chunk_runs_backwards_from_its_start_date() {
        let chunk = chunk_from("2026-04-13", 3);

        assert_eq!(chunk, ["2026-04-13", "2026-04-12", "2026-04-11"]);
    }

    #[test]
    fn the_next_chunk_continues_before_the_oldest_loaded_day() {
        let older = older_chunk("2026-04-11", 2);

        assert_eq!(older, ["2026-04-10", "2026-04-09"]);
    }

    fn session() -> Store {
        Store::open_in_memory().expect("in-memory store")
    }

    #[test]
    fn switching_theme_stays_outside_undo() {
        let mut store = session();
        run_test(
            &mut store,
            Command::SetTheme {
                name: "dark".to_string(),
            },
        )
        .expect("switch the theme");
        run_test(&mut store, Command::Undo).expect("undo, with nothing to undo");
        assert_eq!(
            store.setting("theme").expect("the setting").as_deref(),
            Some("dark"),
            "undo does not take the theme back"
        );
        assert!(!store.can_undo(), "switching recorded no history");
    }

    #[test]
    fn a_snapshot_reads_the_stored_note_size() {
        let mut store = session();
        let mut diagrams = WorkerArt::default();
        let outcome = snapshot(&mut store, &[], &Mode::Journal, &mut diagrams, 0);
        assert_eq!(outcome.note_size, lognotes_core::NOTE_SIZE_DEFAULT);

        store
            .set_setting("note_size", "22")
            .expect("write the size");
        let outcome = snapshot(&mut store, &[], &Mode::Journal, &mut diagrams, 0);
        assert_eq!(
            outcome.note_size, 22,
            "the snapshot carries the stored size"
        );
    }

    #[test]
    fn restore_is_closed_until_start_grants_it() {
        let journal = JournalRust::default();
        assert!(!journal.can_restore);
    }

    #[test]
    fn storage_use_counts_assets_cache_and_backups_and_marks_unreadable_as_unavailable() {
        let dir = std::env::temp_dir().join(format!("lognotes-storage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a directory");
        let database = dir.join("lognotes.db");
        let png = |tail: u8| {
            let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
            bytes.extend_from_slice(&13u32.to_be_bytes());
            bytes.extend_from_slice(b"IHDR");
            bytes.extend_from_slice(&800u32.to_be_bytes());
            bytes.extend_from_slice(&600u32.to_be_bytes());
            bytes.extend_from_slice(&[8, 2, 0, 0, 0, tail]);
            bytes
        };

        let mut store = Store::open_in_memory().expect("a store");
        let page = store.ensure_page("Notes").expect("a page");
        let block = store.insert_block(page, None, "").expect("a block");
        let first = png(1);
        let second = png(2);
        store
            .attach_image(block, 0, &second, "second")
            .expect("attach");
        store
            .attach_image(block, 0, &first, "first")
            .expect("attach");
        let asset_bytes = (first.len() + second.len()) as u64;
        assert_eq!(store.asset_usage().expect("asset usage"), (2, asset_bytes));

        let assets = dir.join("cache").join("assets");
        std::fs::create_dir_all(&assets).expect("the cache folder");
        std::fs::write(assets.join("one.png"), vec![0u8; 40]).expect("a cache file");
        std::fs::write(assets.join("two.png"), vec![0u8; 25]).expect("a cache file");
        let backups = crate::backup::directory(&database);
        std::fs::create_dir_all(&backups).expect("the backups folder");
        std::fs::write(backups.join("lognotes-2026-12-01.db"), vec![0u8; 100]).expect("a copy");
        std::fs::write(backups.join("lognotes-2026-12-02.db.tmp"), vec![0u8; 30])
            .expect("a leftover");

        let usage = storage_use(Some(&store), Some(&database));
        assert_eq!(usage.image_count, Some(2));
        assert_eq!(usage.image_bytes, Some(asset_bytes));
        assert_eq!(usage.cache_bytes, Some(65));
        assert_eq!(usage.backup_count, Some(1));
        assert_eq!(
            usage.backup_bytes,
            Some(crate::backup::folder_bytes(&backups)),
            "the backup total is the same byte measure the ceiling evaluates"
        );
        assert_eq!(usage.backup_bytes, Some(130));
        assert_eq!(usage.qml_values(), (2, asset_bytes as i64, 65, 1, 130));

        let broken = dir.join("broken");
        std::fs::create_dir_all(broken.join("cache")).expect("a cache parent");
        std::fs::write(broken.join("cache").join("assets"), b"x").expect("a blocking file");
        std::fs::write(broken.join("backups"), b"x").expect("a blocking file");
        let unavailable = storage_use(Some(&store), Some(&broken.join("lognotes.db")));
        assert_eq!(unavailable.cache_bytes, None);
        assert_eq!(unavailable.backup_count, None);
        assert_eq!(unavailable.backup_bytes, None);
        let values = unavailable.qml_values();
        assert_eq!((values.0, values.1), (2, asset_bytes as i64));
        assert_eq!((values.2, values.3, values.4), (-1, -1, -1));

        let empty = dir.join("empty");
        std::fs::create_dir_all(&empty).expect("an empty folder");
        let empty_usage = storage_use(None, Some(&empty.join("lognotes.db")));
        assert_eq!(empty_usage.cache_bytes, Some(0));
        assert_eq!(empty_usage.backup_count, Some(0));
        assert_eq!(empty_usage.backup_bytes, Some(0));
        assert_eq!(empty_usage.image_count, None);
        assert_eq!(empty_usage.qml_values().0, -1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_data_folder_has_one_writer_lock() {
        let dir = std::env::temp_dir().join(format!("lognotes-lock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a directory");
        let database = dir.join("lognotes.db");

        let first = lock_data_folder(&database).expect("the first lock");
        assert!(
            lock_data_folder(&database).is_err(),
            "a second handle cannot take the same folder"
        );
        drop(first);
        let after = lock_data_folder(&database).expect("the lock is released with its handle");
        drop(after);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unwritten_date_is_a_page_without_a_row() {
        let mut store = session();
        let mut diagrams = WorkerArt::default();
        let outcome = snapshot(
            &mut store,
            &[],
            &Mode::Page("2027-01-01".to_string()),
            &mut diagrams,
            0,
        );
        let page = outcome.page.expect("a day page");
        assert_eq!(page.journal_date.as_deref(), Some("2027-01-01"));
        assert!(page.blocks.is_empty());
        assert!(
            store
                .journal_page("2027-01-01")
                .expect("a lookup")
                .is_none(),
            "opening a date did not write a page"
        );
    }

    #[test]
    fn a_link_query_reports_utf16_offsets() {
        assert_eq!(
            link_query_json("see [[My", 8),
            "{\"kind\":\"link\",\"start\":4,\"end\":8,\"query\":\"My\"}"
        );
        // An emoji is two UTF-16 units, so the byte-offset helper and the returned start differ.
        assert_eq!(
            link_query_json("😀 [[My", 7),
            "{\"kind\":\"link\",\"start\":3,\"end\":7,\"query\":\"My\"}"
        );
        assert_eq!(
            link_query_json("see #My", 7),
            "{\"kind\":\"tag\",\"start\":4,\"end\":7,\"query\":\"My\"}"
        );
        assert_eq!(link_query_json("`#My`", 5), "", "no completion inside code");
        assert_eq!(link_query_json("plain", 5), "");
    }

    #[test]
    fn search_answers_echo_the_dispatched_query() {
        let results = SearchResults::default();
        let light = theme::active_from_json(&theme::builtins_json(), "light");
        let json = search_json(&results, &light.ink(), "  My Query ");
        assert!(
            json.contains("\"query\":\"  My Query \""),
            "the answer echoes the exact query: {json}"
        );
        let failed = search_failed("boom", "My Query");
        assert!(
            failed.contains("\"query\":\"My Query\""),
            "the failure echoes the query: {failed}"
        );
    }

    #[test]
    fn a_completion_answer_carries_the_ranked_names_and_the_total() {
        let mut store = session();
        store.ensure_page("Two Words").expect("a page");
        store.ensure_page("OneWord").expect("a page");

        assert_eq!(
            completion_json(&store, "tag", "", 3),
            "{\"kind\":\"tag\",\"query\":\"\",\"generation\":3,\"total\":1,\"names\":[\"OneWord\"]}"
        );
        assert_eq!(
            completion_json(&store, "link", "two", 4),
            "{\"kind\":\"link\",\"query\":\"two\",\"generation\":4,\"total\":1,\"names\":[\"Two Words\"]}"
        );
    }

    #[test]
    fn page_actions_rename_delete_and_refuse() {
        let mut store = session();
        store.ensure_page("Old").expect("a page");
        let day = store.ensure_journal_page("2026-11-02").expect("a day");
        store.insert_block(day, None, "[[Old]]").expect("a link");

        let (note, next) = apply_page_action(
            &mut store,
            &Mode::Page("Old".to_string()),
            PageActionKind::Rename("New".to_string()),
        );
        assert!(note.contains("Renamed"), "{note}");
        assert_eq!(next, Some(Mode::Page("New".to_string())));
        assert!(store.page_by_name("new").expect("a lookup").is_some());

        let (note, next) = apply_page_action(
            &mut store,
            &Mode::Page("New".to_string()),
            PageActionKind::Delete,
        );
        assert!(note.contains("linked references"), "{note}");
        assert_eq!(next, None, "a refusal keeps the view");

        let solo = store.ensure_page("Solo").expect("a page");
        assert!(solo > 0);
        let (note, next) = apply_page_action(
            &mut store,
            &Mode::Page("Solo".to_string()),
            PageActionKind::Delete,
        );
        assert!(note.contains("Deleted"), "{note}");
        assert_eq!(next, Some(Mode::Journal));

        let (note, next) = apply_page_action(
            &mut store,
            &Mode::Page("Gone".to_string()),
            PageActionKind::Delete,
        );
        assert!(note.contains("no longer"), "{note}");
        assert_eq!(next, Some(Mode::Journal));

        let journal = store.ensure_journal_page("2026-11-03").expect("a day");
        let _ = journal;
        let (note, next) = apply_page_action(
            &mut store,
            &Mode::Page("2026-11-03".to_string()),
            PageActionKind::Rename("Other".to_string()),
        );
        assert!(note.contains("journal day"), "{note}");
        assert_eq!(next, None);
    }

    fn blocks(store: &Store, date: &str) -> Vec<String> {
        let page = store
            .journal_page(date)
            .expect("store.journal_page")
            .expect("day exists");
        store
            .page_blocks(page.id)
            .expect("page_blocks")
            .into_iter()
            .map(|block| block.content)
            .collect()
    }

    /// A slash command's text and its state arrive as one bridge call, so undo takes back the command as
    /// the user performed it and not one half of it.
    #[test]
    fn a_slash_command_writes_its_text_and_its_state_in_one_command() {
        let mut store = session();
        let day = store
            .ensure_journal_page("2026-04-13")
            .expect("store.ensure_journal_page");
        let block = store
            .insert_block(day, None, "order filament /todo")
            .expect("store.insert_block") as i32;

        run_test(
            &mut store,
            Command::SetMarkerWithContent {
                block_id: block,
                marker: Some(Marker::Todo),
                text: "order filament".into(),
            },
        )
        .expect("run_command");
        assert_eq!(blocks(&store, "2026-04-13"), ["order filament"]);
        assert_eq!(
            store.page_blocks(day).expect("store.page_blocks")[0].marker,
            Some(Marker::Todo)
        );

        run_test(&mut store, Command::Undo).expect("run_command");
        assert_eq!(blocks(&store, "2026-04-13"), ["order filament /todo"]);
        assert_eq!(
            store.page_blocks(day).expect("store.page_blocks")[0].marker,
            None
        );

        run_test(
            &mut store,
            Command::SetScheduledWithContent {
                block_id: block,
                date: Some("2026-04-14".into()),
                text: "order filament /scheduled".into(),
            },
        )
        .expect("run_command");
        let row = &store.page_blocks(day).expect("store.page_blocks")[0];
        assert_eq!(row.content, "order filament /scheduled");
        assert_eq!(row.scheduled_date.as_deref(), Some("2026-04-14"));
    }

    /// A date is a name for a journal day, so a page view of one carries the day in the header's `date`
    /// role — that is what makes the header read as a day and hides the star.
    #[test]
    fn a_day_shown_as_a_page_carries_its_date_and_no_star() {
        let mut store = session();
        let day = store
            .ensure_journal_page("2026-04-13")
            .expect("store.ensure_journal_page");
        store
            .insert_block(day, None, "written that day")
            .expect("store.insert_block");
        store.set_favourite(day, true).expect("store.set_favourite");

        let mut diagrams = WorkerArt::default();
        let outcome = snapshot(
            &mut store,
            &[],
            &Mode::Page("2026-04-13".into()),
            &mut diagrams,
            0,
        );
        let page = outcome.page.expect("a page view");
        assert_eq!(page.journal_date.as_deref(), Some("2026-04-13"));
        assert_eq!(page.blocks.len(), 1);
        assert!(
            !outcome.page_favourite,
            "a journal day takes no star, even one the store says is starred"
        );
        let header = page_header(
            &page.name,
            page.journal_date.as_deref(),
            page.mode,
            day_written(&page.blocks),
            false,
        );
        assert_eq!(header.kind, Kind::PageHeader);
        assert_eq!(header.date, "2026-04-13");
    }

    #[test]
    fn a_named_page_has_no_date_in_its_header() {
        let mut store = session();
        store.ensure_page("My Project").expect("store.ensure_page");

        let mut diagrams = WorkerArt::default();
        let outcome = snapshot(
            &mut store,
            &[],
            &Mode::Page("My Project".into()),
            &mut diagrams,
            0,
        );
        let page = outcome.page.expect("a page view");
        assert_eq!(page.journal_date, None);
        assert_eq!(
            page_header(
                &page.name,
                page.journal_date.as_deref(),
                page.mode,
                day_written(&page.blocks),
                false
            )
            .date,
            ""
        );
    }

    #[test]
    fn opening_a_page_writes_no_board_and_opening_a_board_writes_no_page() {
        let mut store = session();
        let plain = store.ensure_page("Plain").expect("a page");
        let board_page = store.create_board("Canvas").expect("a board");

        run_test(
            &mut store,
            Command::OpenPage {
                name: "Plain".into(),
            },
        )
        .expect("open the page");
        assert!(
            store.board_of_page(plain).expect("a lookup").is_none(),
            "opening a page created no board row"
        );
        let mut diagrams = WorkerArt::default();
        let outcome = snapshot(
            &mut store,
            &[],
            &Mode::Page("Plain".into()),
            &mut diagrams,
            0,
        );
        assert_eq!(outcome.view, "page", "a page opens in its outline");
        assert!(outcome.board.is_none());

        let pages_before = store.pages().expect("pages").len();
        run_test(
            &mut store,
            Command::OpenPage {
                name: "Canvas".into(),
            },
        )
        .expect("open the board");
        assert_eq!(
            store.pages().expect("pages").len(),
            pages_before,
            "opening a board created no page row"
        );
        let outcome = snapshot(
            &mut store,
            &[],
            &Mode::Page("Canvas".into()),
            &mut diagrams,
            0,
        );
        assert_eq!(outcome.view, "board", "a board opens on its canvas");
        assert!(outcome.board.is_some());
        assert!(
            store
                .board_of_page(board_page.id)
                .expect("a lookup")
                .is_some(),
            "the board row is unchanged"
        );
    }

    #[test]
    fn the_first_keystroke_materialises_the_placeholder() {
        let mut store = session();
        run_test(
            &mut store,
            Command::Materialize {
                destination: Destination::Day("2026-04-13".into()),
                text: "hello".into(),
            },
        )
        .expect("run_command");

        assert_eq!(blocks(&store, "2026-04-13"), ["hello"]);
    }

    #[test]
    fn opening_a_page_that_does_not_exist_creates_it() {
        let mut store = session();
        run_test(
            &mut store,
            Command::OpenPage {
                name: "Fresh Page".into(),
            },
        )
        .expect("run_command");

        let page = store
            .page_by_name("Fresh Page")
            .expect("store.page_by_name")
            .expect("created");
        assert_eq!(
            page.kind,
            lognotes_core::PageKind::Page,
            "a page name is not a date"
        );
    }

    #[test]
    fn a_page_that_was_just_created_takes_a_keystroke() {
        let mut store = session();
        run_test(
            &mut store,
            Command::OpenPage {
                name: "Fresh Page".into(),
            },
        )
        .expect("run_command");
        run_test(
            &mut store,
            Command::Materialize {
                destination: Destination::Page("Fresh Page".into()),
                text: "first note".into(),
            },
        )
        .expect("run_command");

        let page = store
            .page_by_name("Fresh Page")
            .expect("store.page_by_name")
            .expect("created");
        let blocks = store.page_blocks(page.id).expect("store.page_blocks");
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].content, "first note");
    }

    #[test]
    fn enter_mid_block_splits_and_keeps_both_halves() {
        let mut store = session();
        run_test(
            &mut store,
            Command::Materialize {
                destination: Destination::Day("2026-04-13".into()),
                text: "helloworld".into(),
            },
        )
        .expect("run_command");
        let id = store
            .journal_page("2026-04-13")
            .expect("journal_page")
            .map(|page| store.page_blocks(page.id).expect("store.page_blocks")[0].id as i32)
            .expect("a block exists");

        run_test(
            &mut store,
            Command::Submit {
                destination: Destination::Day("2026-04-13".into()),
                block_id: id,
                text: "helloworld".into(),
                offset: 5,
            },
        )
        .expect("run_command");

        // Pre-setting the left half before splitting would leave an empty tail instead of "world".
        assert_eq!(blocks(&store, "2026-04-13"), ["hello", "world"]);
    }

    #[test]
    fn enter_at_the_end_appends_an_empty_block() {
        let mut store = session();
        run_test(
            &mut store,
            Command::Materialize {
                destination: Destination::Day("2026-04-13".into()),
                text: "hello".into(),
            },
        )
        .expect("run_command");
        let id = store
            .journal_page("2026-04-13")
            .expect("journal_page")
            .map(|page| store.page_blocks(page.id).expect("store.page_blocks")[0].id as i32)
            .expect("a block exists");

        run_test(
            &mut store,
            Command::Submit {
                destination: Destination::Day("2026-04-13".into()),
                block_id: id,
                text: "hello".into(),
                offset: 5,
            },
        )
        .expect("run_command");

        assert_eq!(blocks(&store, "2026-04-13"), ["hello", ""]);
    }

    #[test]
    fn enter_on_a_placeholder_splits_it_too() {
        let mut store = session();

        run_test(
            &mut store,
            Command::Submit {
                destination: Destination::Day("2026-04-13".into()),
                block_id: -1,
                text: "helloworld".into(),
                offset: 5,
            },
        )
        .expect("run_command");

        assert_eq!(blocks(&store, "2026-04-13"), ["hello", "world"]);
    }

    #[test]
    fn undo_steps_back_through_bridge_commands() {
        let mut store = session();
        run_test(
            &mut store,
            Command::Materialize {
                destination: Destination::Day("2026-04-13".into()),
                text: "hello".into(),
            },
        )
        .expect("run_command");
        let id = store
            .journal_page("2026-04-13")
            .expect("journal_page")
            .map(|page| store.page_blocks(page.id).expect("store.page_blocks")[0].id as i32)
            .expect("a block exists");
        run_test(
            &mut store,
            Command::Submit {
                destination: Destination::Day("2026-04-13".into()),
                block_id: id,
                text: "helloworld".into(),
                offset: 5,
            },
        )
        .expect("run_command");

        run_test(&mut store, Command::Undo).expect("run_command");
        assert_eq!(blocks(&store, "2026-04-13"), ["helloworld"]);

        run_test(&mut store, Command::Redo).expect("run_command");
        assert_eq!(blocks(&store, "2026-04-13"), ["hello", "world"]);
    }

    /// cxx-qt exposes a Rust identifier in QML verbatim — `submit_block`, not `submitBlock`. A typo
    /// there compiles and only fails when the key is pressed, so the names are checked here instead.
    #[test]
    fn qml_only_calls_invokables_the_bridge_declares() {
        let bridge = include_str!("journal.rs");
        // Every file that calls the model, not only the root: a delegate's typo is the same
        // compile-clean, press-time failure as the root's.
        let qml_owned = [
            include_str!("../qml/main.qml"),
            include_str!("../qml/BlockRow.qml"),
            include_str!("../qml/DayModeControl.qml"),
            include_str!("../qml/RemoteStatsPage.qml"),
            include_str!("../qml/RemoteCalendar.qml"),
            include_str!("../qml/RemoteStrip.qml"),
            include_str!("../qml/SettingsPage.qml"),
            include_str!("../qml/AiPendingStrip.qml"),
            include_str!("../qml/AiReviewDialog.qml"),
            include_str!("../qml/TreeLineBody.qml"),
            include_str!("../qml/WeeklyWeekSelector.qml"),
            include_str!("../qml/WeeklyDraftPanel.qml"),
        ]
        .concat();
        let qml = qml_owned.as_str();

        let mut invokables: Vec<String> = Vec::new();
        let mut lines = bridge.lines();
        while let Some(line) = lines.next() {
            if line.trim() == "#[qinvokable]"
                && let Some(declaration) = lines.next().map(str::trim)
                && let Some(rest) = declaration.strip_prefix("fn ")
            {
                let name = rest.split('(').next().unwrap_or("").trim();
                invokables.push(name.to_string());
            }
        }
        assert!(
            invokables.len() > 5,
            "expected to find the bridge's invokables, found {invokables:?}"
        );

        let mut calls: Vec<String> = Vec::new();
        let mut rest = qml;
        while let Some(at) = rest.find("journal.") {
            rest = &rest[at + "journal.".len()..];
            let name: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            if rest[name.len()..].starts_with('(') {
                calls.push(name);
            }
        }
        assert!(!calls.is_empty(), "expected the QML to call the model");

        for call in calls {
            assert!(
                invokables.contains(&call),
                "QML calls journal.{call}, but the bridge declares only {invokables:?}"
            );
        }
    }

    #[test]
    fn calendar_navigation_waits_until_ready() {
        let calendar = include_str!("../qml/RemoteCalendar.qml");
        let main = include_str!("../qml/main.qml");
        assert!(
            calendar.contains("if (!journal || !journal.ready)"),
            "the calendar emits no shift or reset before the first snapshot"
        );
        assert!(
            calendar.contains("journal.shift_remote_calendar(steps)")
                && calendar.contains("journal.reset_remote_calendar()"),
            "the calendar still navigates once ready"
        );
        assert!(
            main.contains("if (journal.ready)") && main.contains("journal.reset_remote_calendar()"),
            "opening the statistics page resets the calendar only once ready"
        );
    }

    #[test]
    fn an_unparseable_date_yields_no_chunk() {
        assert!(chunk_from("not-a-date", 3).is_empty());
    }

    #[test]
    fn a_day_row_and_its_page_header_report_the_stored_mode() {
        let mut store = session();
        let page = store.ensure_journal_page("2026-04-13").expect("a day");
        store.insert_block(page, None, "written").expect("a block");
        store
            .set_day_mode("2026-04-13", Some(DayMode::Office))
            .expect("a mark");

        let day = store.day("2026-04-13").expect("the day");
        let rows = day_rows(
            "2026-04-13",
            &day.blocks,
            &HashMap::new(),
            &HashMap::new(),
            &theme::active_from_json(&theme::builtins_json(), "light"),
            day.mode,
            false,
        );
        assert_eq!(
            rows[0].day_mode,
            Some(DayMode::Office),
            "the heading carries the mode"
        );
        assert_eq!(
            rows[1].day_mode,
            Some(DayMode::Office),
            "a block carries its day's mode"
        );
        assert!(
            rows[0].written && rows[1].written,
            "a day with text is written"
        );

        let mut diagrams = WorkerArt::default();
        let outcome = snapshot(
            &mut store,
            &[],
            &Mode::Page("2026-04-13".into()),
            &mut diagrams,
            0,
        );
        assert_eq!(
            outcome.page.expect("a page view").mode,
            Some(DayMode::Office),
            "the day page header reads the same mode"
        );
    }

    #[test]
    fn the_remote_json_is_the_object_the_strip_and_settings_read() {
        let quarter = RemoteQuarter {
            year: 2026,
            quarter: 4,
            remote: 3,
            office: 2,
            written: 5,
        };
        assert_eq!(
            remote_quarter_json(&quarter),
            r#"{"label":"Q4 2026","year":2026,"quarter":4,"remote":3,"office":2,"written":5,"percent":"60.00"}"#
        );
        assert_eq!(
            remote_history_json(std::slice::from_ref(&quarter)),
            r#"[{"label":"Q4 2026","year":2026,"quarter":4,"remote":3,"office":2,"written":5,"percent":"60.00"}]"#
        );
        let empty = RemoteQuarter {
            year: 2026,
            quarter: 4,
            remote: 0,
            office: 0,
            written: 0,
        };
        assert_eq!(
            remote_quarter_json(&empty),
            r#"{"label":"Q4 2026","year":2026,"quarter":4,"remote":0,"office":0,"written":0,"percent":null}"#
        );

        let forecast = RemoteForecast {
            year: 2026,
            quarter: 4,
            remote: 4,
            office: 2,
            known: 6,
            planned_remote: 1,
            planned_office: 0,
            unmarked_remaining: 12,
        };
        assert_eq!(
            remote_forecast_json(&forecast),
            r#"{"label":"Q4 2026","year":2026,"quarter":4,"remote":4,"office":2,"known":6,"plannedRemote":1,"plannedOffice":0,"unmarkedRemaining":12,"percent":"66.67"}"#
        );
        let totals = RemoteTotals {
            remote: 3,
            office: 2,
            written: 5,
        };
        assert_eq!(
            remote_totals_json(&totals),
            r#"{"remote":3,"office":2,"written":5,"percent":"60.00"}"#
        );
    }

    #[test]
    fn an_empty_graph_still_has_a_current_quarter() {
        let store = session();
        let summary = remote_summary(&store, 0);
        assert!(summary.history.is_empty(), "no written day, no history");
        assert_eq!((summary.current.remote, summary.current.written), (0, 0));
        assert_eq!(summary.current.percent(), None);
        assert_eq!(summary.forecast.known, 0);
        assert_eq!(summary.forecast.percent(), None);
        assert_eq!(summary.totals.written, 0);
        assert_eq!(summary.calendar.offset, 0);
        assert!(
            !summary.calendar.days.is_empty(),
            "the calendar is the whole current quarter even with nothing written"
        );
    }

    #[test]
    fn the_calendar_json_carries_the_echo_counts_and_each_day() {
        let calendar = RemoteCalendar {
            today: "2026-12-15".to_string(),
            year: 2027,
            quarter: 1,
            offset: 1,
            counts: RemoteCalendarCounts {
                written_remote: 0,
                written_office: 0,
                planned_remote: 1,
                planned_office: 1,
                unmarked_future: 88,
            },
            days: vec![
                RemoteCalendarDay {
                    date: "2027-01-01".to_string(),
                    saved_mode: Some(DayMode::Remote),
                    effective_mode: DayMode::Remote,
                    written: true,
                },
                RemoteCalendarDay {
                    date: "2027-01-02".to_string(),
                    saved_mode: None,
                    effective_mode: DayMode::Office,
                    written: false,
                },
            ],
        };
        assert_eq!(
            remote_calendar_json(&calendar),
            r#"{"offset":1,"today":"2026-12-15","year":2027,"quarter":1,"counts":{"writtenRemote":0,"writtenOffice":0,"plannedRemote":1,"plannedOffice":1,"unmarkedFuture":88},"days":[{"date":"2027-01-01","mode":"remote","effective":"remote","written":true},{"date":"2027-01-02","mode":null,"effective":"office","written":false}]}"#
        );
    }

    #[test]
    fn shifting_the_calendar_crosses_the_year_clamps_and_resets() {
        let store = session();

        let forward = remote_calendar_offset_after(0, &Command::ShiftRemoteCalendar { steps: 1 });
        assert_eq!(forward, 1);
        let next = store
            .remote_calendar("2026-12-15", forward)
            .expect("the next quarter's calendar");
        let json = remote_calendar_json(&next);
        assert!(
            json.starts_with(r#"{"offset":1,"today":"2026-12-15","year":2027,"quarter":1,"#),
            "one step forward from December 2026 is Q1 2027, echoed: {json}"
        );

        let backward = remote_calendar_offset_after(0, &Command::ShiftRemoteCalendar { steps: -1 });
        assert_eq!(backward, -1);
        let previous = store
            .remote_calendar("2026-01-15", backward)
            .expect("the previous quarter's calendar");
        assert_eq!(
            (previous.year, previous.quarter),
            (2025, 4),
            "one step back from January 2026 is Q4 2025"
        );

        assert_eq!(
            remote_calendar_offset_after(200, &Command::ShiftRemoteCalendar { steps: 1 }),
            200,
            "shifting past the bound stays at it"
        );
        assert_eq!(
            remote_calendar_offset_after(-200, &Command::ShiftRemoteCalendar { steps: -1 }),
            -200
        );
        assert_eq!(
            remote_calendar_offset_after(0, &Command::ShiftRemoteCalendar { steps: 999 }),
            200,
            "a wild step clamps to the bound, as the query itself does"
        );
        assert_eq!(
            remote_calendar_offset_after(200, &Command::ShiftRemoteCalendar { steps: i32::MAX }),
            200,
            "and saturates rather than overflowing"
        );
        assert_eq!(
            remote_calendar_offset_after(7, &Command::ResetRemoteCalendar),
            0,
            "reset returns to today's quarter"
        );
    }

    #[test]
    fn a_day_mode_change_never_returns_the_calendar_to_todays_quarter() {
        let mut store = session();
        let page = store.ensure_journal_page("2026-04-13").expect("a day");
        store.insert_block(page, None, "written").expect("a block");

        // The worker loop's composition, step by step: shift the calendar one quarter, then run
        // a day-mode command through the same offset arithmetic the loop runs, then snapshot
        // with whatever offset survives.
        let mut offset =
            remote_calendar_offset_after(0, &Command::ShiftRemoteCalendar { steps: 1 });
        assert_eq!(offset, 1, "the shift moved the calendar to next quarter");
        let command = Command::SetDayMode {
            date: "2026-04-13".to_string(),
            mode: Some(DayMode::Remote),
        };
        let after_toggle = remote_calendar_offset_after(offset, &command);
        run_test(&mut store, command).expect("the day-mode change");
        offset = after_toggle;
        assert_eq!(
            offset, 1,
            "regression B1: a day-mode change leaves the shifted offset at 1, never back at 0"
        );

        let mut diagrams = WorkerArt::default();
        let outcome = snapshot(&mut store, &[], &Mode::Journal, &mut diagrams, offset);
        assert_eq!(
            outcome.remote.calendar.offset, 1,
            "the snapshot after the toggle still shows the shifted quarter"
        );
        let json = remote_calendar_json(&outcome.remote.calendar);
        assert!(
            json.starts_with(r#"{"offset":1,"#),
            "and its payload echoes the shifted offset: {json}"
        );

        // The changed day itself reads in the shifted quarter's calendar.
        let mut store = session();
        let page = store.ensure_journal_page("2026-07-01").expect("a day");
        store
            .insert_block(page, None, "written ahead")
            .expect("a block");
        run_test(
            &mut store,
            Command::SetDayMode {
                date: "2026-07-01".to_string(),
                mode: Some(DayMode::Remote),
            },
        )
        .expect("the day-mode change");
        let shown = store
            .remote_calendar("2026-04-10", offset)
            .expect("the shifted quarter");
        let day = shown
            .days
            .iter()
            .find(|day| day.date == "2026-07-01")
            .expect("the changed day in the shown quarter");
        assert_eq!(
            (day.saved_mode, day.effective_mode, day.written),
            (Some(DayMode::Remote), DayMode::Remote, true),
            "the mode change is in the shifted quarter's calendar the snapshot carries"
        );
    }

    #[test]
    fn a_failed_calendar_read_still_echoes_the_shifted_quarter() {
        // QA M1: the fallback used today's year/quarter beside a shifted offset, so the echo
        // painted today's quarter as if it were the shown one. The fallback now names the
        // quarter the clamped offset points at, counts and days at their fallback empty.
        let forward = remote_calendar_fallback("2026-12-15", 2026, 4, 1);
        assert_eq!(forward.today, "2026-12-15");
        assert_eq!(
            (forward.year, forward.quarter, forward.offset),
            (2027, 1, 1),
            "one quarter on from Q4 2026, across the year"
        );
        assert_eq!(
            forward.counts,
            RemoteCalendarCounts::default(),
            "the counts stay at zero, like every other fallback"
        );
        assert!(forward.days.is_empty(), "a failed read has no days to show");

        let backward = remote_calendar_fallback("2026-01-15", 2026, 1, -1);
        assert_eq!(
            (backward.year, backward.quarter, backward.offset),
            (2025, 4, -1),
            "one quarter back from Q1 2026, across the year the other way"
        );

        let clamped = remote_calendar_fallback("2026-12-15", 2026, 4, 999);
        assert_eq!(
            (clamped.year, clamped.quarter, clamped.offset),
            (2076, 4, 200),
            "past the bound the fallback clamps first, then names that quarter"
        );
    }

    fn png_bytes(tail: u8) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        bytes.extend_from_slice(&13u32.to_be_bytes());
        bytes.extend_from_slice(b"IHDR");
        bytes.extend_from_slice(&64u32.to_be_bytes());
        bytes.extend_from_slice(&48u32.to_be_bytes());
        bytes.extend_from_slice(&[8, 2, 0, 0, 0, tail]);
        bytes
    }

    #[test]
    fn dropped_files_land_in_order_and_the_non_image_is_refused_by_name() {
        let dir = std::env::temp_dir().join(format!("lognotes-drop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a directory");
        let first = dir.join("first shot.png");
        let second = dir.join("second.png");
        let notes = dir.join("notes.txt");
        std::fs::write(&first, png_bytes(1)).expect("first");
        std::fs::write(&second, png_bytes(2)).expect("second");
        std::fs::write(&notes, b"not an image").expect("notes");

        let mut store = session();
        let page = store.ensure_page("Notes").expect("a page");
        let block = store.insert_block(page, None, "resting").expect("a block");

        let note = run_command(
            &mut store,
            Command::AttachImageFiles {
                destination: Destination::Page("Notes".to_string()),
                block_id: block as i32,
                content: "resting ".to_string(),
                caret: 8,
                paths: vec![
                    first.to_string_lossy().into_owned(),
                    notes.to_string_lossy().into_owned(),
                    second.to_string_lossy().into_owned(),
                ],
            },
        )
        .expect("the drop runs");
        let note = note.expect("a refusal line");
        assert!(note.contains("notes.txt"), "refused by name: {note}");

        let images = store.block_images(block).expect("images");
        assert_eq!(images.len(), 2, "both images landed");
        assert_eq!(images[0].alt, "first shot", "drop order, file name as alt");
        assert_eq!(images[1].alt, "second");

        assert!(store.undo().expect("undo"));
        assert!(
            store.block_images(block).expect("images").is_empty(),
            "one undo removes both references"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_refused_paste_is_a_note_and_changes_nothing() {
        let mut store = session();
        let page = store.ensure_page("Notes").expect("a page");
        let block = store.insert_block(page, None, "keep me").expect("a block");

        let note = run_command(
            &mut store,
            Command::AttachImage {
                destination: Destination::Page("Notes".to_string()),
                block_id: block as i32,
                content: "keep me".to_string(),
                caret: 7,
                bytes: b"plain text renamed .png".to_vec(),
                alt: "shot".to_string(),
            },
        )
        .expect("the paste runs");
        assert!(
            note.expect("a refusal line").contains("could not attach"),
            "one quiet line"
        );
        let blocks = store.page_blocks(page).expect("blocks");
        assert_eq!(blocks[0].content, "keep me", "the block is unchanged");
    }

    #[test]
    fn agenda_and_reference_rows_show_the_alt_in_brackets() {
        let mut store = session();
        let page = store.ensure_page("Notes").expect("a page");
        let block = store
            .insert_block(page, None, "call them ")
            .expect("a block");
        store
            .attach_image(block, 10, &png_bytes(3), "error dialog")
            .expect("attach");
        let theme = theme::active_from_json(&theme::builtins_json(), "light");
        let row = store.page_blocks(page).expect("blocks").remove(0);

        let agenda = agenda_rows(
            &[AgendaRow {
                block: row.clone(),
                page_name: "Notes".to_string(),
                journal_date: None,
                overdue: false,
            }],
            &theme,
        );
        assert!(
            agenda[1].html.contains("[error dialog]"),
            "the agenda reads words, not a picture: {}",
            agenda[1].html
        );
        assert!(agenda[1].images.is_empty(), "no picture on an agenda row");

        let references = reference_rows(
            &[ReferenceRow {
                block: row,
                page_name: "Notes".to_string(),
                journal_date: None,
                kind: ReferenceKind::Linked,
            }],
            &theme,
        );
        assert!(
            references[1].html.contains("[error dialog]"),
            "a reference row reads the same: {}",
            references[1].html
        );
    }

    #[test]
    fn the_moved_note_counts_images_and_missing_ones() {
        let moved = lognotes_core::Moved {
            pages: 2,
            days: 3,
            blocks: 4,
            images: 1,
            images_missing: 2,
        };
        assert_eq!(
            moved_note("Exported 2 pages and 3 days to /tmp/x", &moved),
            "Exported 2 pages and 3 days to /tmp/x, 1 image (2 images missing)"
        );
        let plain = lognotes_core::Moved {
            pages: 1,
            days: 0,
            blocks: 0,
            images: 0,
            images_missing: 0,
        };
        assert_eq!(moved_note("Exported", &plain), "Exported");
    }

    #[test]
    fn a_click_past_an_omitted_image_lands_on_the_word_clicked() {
        // Qt RichText shows "the error dialog from Tuesday": the two spaces around the
        // omitted reference collapse to one, so Tuesday starts one shown position earlier
        // than the HTML spelling suggests.
        let hash = "a".repeat(64);
        let text = format!("the error dialog ![dialog](asset:{hash}) from Tuesday");
        let shown_tuesday = "the error dialog from ".len();
        let stored = stored_hashes(&format!(
            r#"[{{"hash":"{hash}","stored":true}},{{"hash":"{}","stored":false}}]"#,
            "0".repeat(64)
        ));
        assert_eq!(stored, HashSet::from([hash.clone()]));
        assert_eq!(
            markdown::raw_position(&text, shown_tuesday, &|h| stored.contains(h)),
            text.find("Tuesday").expect("Tuesday")
        );
        // Before the reference nothing shifts.
        assert_eq!(markdown::raw_position(&text, 4, &|h| stored.contains(h)), 4);
    }

    #[test]
    fn a_search_match_inside_alt_text_is_highlighted_in_the_snippet() {
        let hash = "b".repeat(64);
        let snippet = format!("the ![error dialog](asset:{hash}) from Tuesday");
        let start = snippet.find("dialog").expect("alt word");
        let ink = markdown::Ink {
            link: "#00f",
            keyword: "#000",
            string: "#000",
            comment: "#000",
            number: "#000",
            highlight: "#ff0",
        };
        let html = highlighted(&snippet, Some((start, start + "dialog".len())), &ink);
        assert!(
            html.contains("[error <span style=\"background-color:#ff0\">dialog</span>]"),
            "the alt match is picked out inside the bracket: {html}"
        );
        assert!(!html.contains("asset:"), "no hash in the snippet: {html}");
    }
    #[test]
    fn day_close_worker_guards_active_start_and_repeated_send() {
        let run = |token: u64, generation: u64, scheduled: bool, sent: bool| DayCloseRun {
            token,
            generation,
            date: "2026-12-29".to_string(),
            scheduled,
            sent,
            scope: None,
            settings: lognotes_core::ai::day_close::DayCloseSettings::default(),
            proposal: None,
            run_id: None,
            pending_id: None,
            old_root: None,
        };
        let mut worker = DayCloseWorker::default();
        assert!(worker.can_start_manual());
        assert!(!worker.can_send(1));
        worker.runs.insert(1, run(1, 7, false, false));
        worker.active = Some(1);
        assert!(
            !worker.can_start_manual(),
            "a second start waits for the active run"
        );
        assert!(worker.can_send(7));
        assert!(!worker.can_send(8), "a stale generation cannot send");
        if let Some(active) = worker.runs.get_mut(&1) {
            active.sent = true;
        }
        assert!(
            !worker.can_send(7),
            "a request in flight cannot be sent twice"
        );
        worker.runs.insert(2, run(2, 9, true, false));
        worker.active = Some(2);
        assert!(
            !worker.can_send(9),
            "a scheduled run is not sent from the sheet"
        );
        worker.runs.insert(3, run(3, 10, false, false));
        worker.active = Some(3);
        worker.runs.get_mut(&3).expect("run").proposal = Some(
            lognotes_core::ai::day_close::validate_reply(
                r#"{"moved":[],"blocked":[],"decisions":[],"tomorrow":[]}"#,
                &lognotes_core::ai::day_close::DayCloseScope {
                    date: "2026-12-29".to_string(),
                    sources: Vec::new(),
                    source_hash: lognotes_core::ai::day_close::source_hash(&[]),
                    block_bytes: 0,
                    agenda_bytes: 0,
                    total_bytes: 0,
                },
                &lognotes_core::ai::day_close::DayCloseSettings::default(),
            )
            .expect("empty proposal"),
        );
        assert!(
            !worker.can_send(10),
            "a reviewed proposal has nothing left to send"
        );
    }
}
