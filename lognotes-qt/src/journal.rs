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

#[derive(Default)]
struct DayCloseWorker {
    next_token: u64,
    runs: HashMap<u64, DayCloseRun>,
    active: Option<u64>,
    copy_nonce: u64,
}

impl DayCloseWorker {
    fn token(&mut self) -> u64 {
        self.next_token = self.next_token.wrapping_add(1).max(1);
        self.next_token
    }

    fn next_copy_nonce(&mut self) -> u64 {
        self.copy_nonce = self.copy_nonce.wrapping_add(1);
        self.copy_nonce
    }

    fn can_start_manual(&self) -> bool {
        self.active.is_none()
    }

    fn can_send(&self, generation: u64) -> bool {
        let Some(active) = self.active else {
            return false;
        };
        self.runs.get(&active).is_some_and(|run| {
            run.generation == generation && !run.scheduled && !run.sent && run.proposal.is_none()
        })
    }
}

struct DayCloseRun {
    token: u64,
    generation: u64,
    date: String,
    scheduled: bool,
    sent: bool,
    scope: Option<lognotes_core::ai::day_close::DayCloseScope>,
    settings: lognotes_core::ai::day_close::DayCloseSettings,
    proposal: Option<lognotes_core::ai::day_close::DayCloseProposal>,
    run_id: Option<i64>,
    pending_id: Option<i64>,
    old_root: Option<i64>,
}

fn queue_sheet(queue: &CxxQtThread<Journal>, sheet: String) {
    let queue = queue.clone();
    let _ = queue.queue(move |mut journal: Pin<&mut Journal>| {
        journal.as_mut().apply_ai_sheet(sheet);
    });
}

fn queue_store_state(queue: &CxxQtThread<Journal>, data: String) {
    let queue = queue.clone();
    let _ = queue.queue(move |mut journal: Pin<&mut Journal>| {
        journal.as_mut().apply_ai_store_data(data);
    });
}

fn day_close_confirm_line(
    store: &Store,
    scope: &lognotes_core::ai::day_close::DayCloseScope,
) -> String {
    let provider = ai::provider_view();
    let model_override = lognotes_core::ai::settings::load(store)
        .ok()
        .and_then(|settings| {
            settings
                .features
                .get(lognotes_core::ai::day_close::FEATURE_ID)
                .map(|feature| feature.model.clone())
        })
        .unwrap_or_default();
    let model = if model_override.trim().is_empty() {
        provider.model
    } else {
        model_override.trim().to_string()
    };
    scope.confirm_line(&provider.host, &model)
}

fn empty_local_sentence(date: &str) -> String {
    format!("Nothing to close on {date}: no blocks and no scheduled tasks.")
}

fn empty_billed_sentence(date: &str) -> String {
    format!("Nothing to close on {date}: none of the drafted lines could be kept.")
}

fn success_sentence(date: &str) -> String {
    format!("Drafted the close for {date}.")
}

fn duplicate_close_sentence() -> &'static str {
    "This day has more than one [ai] Day close. Delete the extra ones, then close the day again; nothing was written."
}

fn log_day_close_row(
    store: &mut Store,
    date: &str,
    outcome: lognotes_core::RunOutcome,
    billed: bool,
    sentence: &str,
    source_hash: Option<&str>,
    dropped: usize,
    capped_output: usize,
) -> lognotes_core::Result<i64> {
    store.record_ai_run(&lognotes_core::NewRunLog {
        feature: lognotes_core::ai::day_close::FEATURE_ID,
        period: date,
        schedule_period: Some(date),
        subject_id: None,
        started_at: None,
        outcome,
        billed,
        sentence,
        dropped,
        capped_output,
        truncated_input_blocks: 0,
        truncated_input_days: 0,
        source_hash,
        output_hash: None,
    })
}

fn day_close_sheet(
    generation: u64,
    date: &str,
    mode: &str,
    sentence: &str,
    confirm_line: &str,
    error: &str,
    raw: &str,
    hint: bool,
    lines: &[lognotes_core::ai::day_close::DayCloseLine],
    dropped: usize,
    capped_output: usize,
    all_sections_enabled: bool,
    warning: Option<lognotes_core::ai::day_close::ReplaceWarning>,
    standup: bool,
    kind: &str,
    pending_id: Option<i64>,
) -> String {
    ai::DayCloseSheetView {
        kind,
        generation,
        date,
        mode,
        sentence,
        confirm_line,
        error,
        raw,
        hint,
        lines,
        dropped,
        capped_output,
        all_sections_enabled,
        warning,
        standup,
        pending_id,
        pending_meta: None,
    }
    .to_json()
}

fn spawn_day_close_provider(
    store: &Store,
    run: &DayCloseRun,
    queue: &CxxQtThread<Journal>,
    tx: &Sender<Job>,
    show_busy: bool,
) -> bool {
    let token = run.token;
    let generation = run.generation;
    let date = run.date.clone();
    let Some(scope) = run.scope.as_ref() else {
        return false;
    };
    if show_busy {
        let sheet = day_close_sheet(
            generation,
            &date,
            "busy",
            "",
            "",
            "",
            "",
            false,
            &[],
            0,
            0,
            run.settings.all_sections_enabled(),
            None,
            run.settings.standup,
            "day_close",
            None,
        );
        queue_sheet(queue, sheet);
    }
    let config = match ai::config_path() {
        Some(path) => match lognotes_core::ai::Config::load(&path) {
            Ok(config) => config,
            Err(error) => {
                if show_busy {
                    let message = error.to_string();
                    let sheet = day_close_sheet(
                        generation,
                        &date,
                        "error",
                        "",
                        "",
                        &message,
                        "",
                        false,
                        &[],
                        0,
                        0,
                        run.settings.all_sections_enabled(),
                        None,
                        run.settings.standup,
                        "day_close",
                        None,
                    );
                    queue_sheet(queue, sheet);
                }
                return false;
            }
        },
        None => {
            if show_busy {
                let sheet = day_close_sheet(
                    generation,
                    &date,
                    "error",
                    "",
                    "",
                    "no data folder is configured",
                    "",
                    false,
                    &[],
                    0,
                    0,
                    run.settings.all_sections_enabled(),
                    None,
                    run.settings.standup,
                    "day_close",
                    None,
                );
                queue_sheet(queue, sheet);
            }
            return false;
        }
    };
    let feature_settings =
        lognotes_core::ai::feature_by_id(lognotes_core::ai::day_close::FEATURE_ID)
            .and_then(|feature| lognotes_core::ai::settings::load_feature(store, &feature).ok());
    let config = config
        .with_model(
            feature_settings
                .as_ref()
                .map(|settings| settings.model.as_str()),
        )
        .with_feature_session(
            feature_settings
                .as_ref()
                .map(|settings| settings.session_id.as_str()),
        );
    let language = lognotes_core::ai::settings::load(store)
        .map(|settings| settings.language)
        .unwrap_or(lognotes_core::ai::Language::Auto);
    let scope_text = scope.scope_text();
    let Some(request) = lognotes_core::ai::feature_request(
        lognotes_core::ai::day_close::FEATURE_ID,
        &config,
        language,
        &date,
        &scope_text,
    ) else {
        return false;
    };
    let tx = tx.clone();
    let queue = queue.clone();
    std::thread::spawn(move || {
        let call = match lognotes_core::ai::complete(&config, &request) {
            Ok(reply) => ProviderCall::Ok(reply),
            Err(error) => ProviderCall::Fetch {
                sentence: error.note(),
                raw: error.raw().to_string(),
            },
        };
        let _ = tx.send(Job::DayCloseFinish {
            token,
            generation,
            call,
            queue,
        });
    });
    true
}

fn start_day_close_manual(
    store: &mut Store,
    worker: &mut DayCloseWorker,
    generation: u64,
    date: &str,
    queue: &CxxQtThread<Journal>,
    tx: &Sender<Job>,
) {
    let Some(feature) = lognotes_core::ai::feature_by_id(lognotes_core::ai::day_close::FEATURE_ID)
    else {
        return;
    };
    if !lognotes_core::ai::settings::feature_active(store, &feature).unwrap_or(false) {
        return;
    }
    let settings =
        lognotes_core::ai::day_close::DayCloseSettings::from_store(store).unwrap_or_default();
    let roots = lognotes_core::ai::day_close::close_roots(store, date).unwrap_or_default();
    if roots.len() > 1 {
        let sentence = duplicate_close_sentence();
        let _ = store.log_ai_refusal(
            lognotes_core::ai::day_close::FEATURE_ID,
            date,
            Some(date),
            None,
            None,
            sentence,
            None,
        );
        let sheet = day_close_sheet(
            generation,
            date,
            "error",
            "",
            "",
            sentence,
            "",
            true,
            &[],
            0,
            0,
            settings.all_sections_enabled(),
            None,
            settings.standup,
            "day_close",
            None,
        );
        queue_sheet(queue, sheet);
        queue_store_state(queue, ai::store_state(store));
        return;
    }
    let scope = match lognotes_core::ai::day_close::DayCloseScope::assemble(store, date) {
        Ok(scope) => scope,
        Err(error) => {
            let message = error.to_string();
            let sheet = day_close_sheet(
                generation,
                date,
                "error",
                "",
                "",
                &message,
                "",
                false,
                &[],
                0,
                0,
                settings.all_sections_enabled(),
                None,
                settings.standup,
                "day_close",
                None,
            );
            queue_sheet(queue, sheet);
            return;
        }
    };
    if scope.over_budget(settings.budget_kib) {
        let sentence = scope.budget_sentence(settings.budget_kib);
        let _ = store.log_ai_refusal(
            lognotes_core::ai::day_close::FEATURE_ID,
            date,
            Some(date),
            None,
            None,
            &sentence,
            Some(&scope.source_hash),
        );
        let sheet = day_close_sheet(
            generation,
            date,
            "error",
            "",
            "",
            &sentence,
            "",
            true,
            &[],
            0,
            0,
            settings.all_sections_enabled(),
            None,
            settings.standup,
            "day_close",
            None,
        );
        queue_sheet(queue, sheet);
        queue_store_state(queue, ai::store_state(store));
        return;
    }
    if scope.is_empty() {
        let sentence = empty_local_sentence(date);
        let _ = log_day_close_row(
            store,
            date,
            lognotes_core::RunOutcome::Empty,
            false,
            &sentence,
            Some(&scope.source_hash),
            0,
            0,
        );
        let sheet = day_close_sheet(
            generation,
            date,
            "result",
            &sentence,
            "",
            "",
            "",
            false,
            &[],
            0,
            0,
            settings.all_sections_enabled(),
            None,
            settings.standup,
            "day_close",
            None,
        );
        queue_sheet(queue, sheet);
        queue_store_state(queue, ai::store_state(store));
        return;
    }
    let token = worker.token();
    let run = DayCloseRun {
        token,
        generation,
        date: date.to_string(),
        scheduled: false,
        sent: false,
        scope: Some(scope),
        settings,
        proposal: None,
        run_id: None,
        pending_id: None,
        old_root: roots.first().copied(),
    };
    worker.runs.insert(token, run);
    let confirm_on = lognotes_core::ai::settings::read_bool(
        store,
        lognotes_core::ai::settings::CONFIRM_KEY,
        true,
    )
    .unwrap_or(true);
    worker.active = Some(token);
    if confirm_on {
        let confirm_line = worker
            .runs
            .get(&token)
            .and_then(|run| run.scope.as_ref())
            .map(|scope| day_close_confirm_line(store, scope))
            .unwrap_or_default();
        let sheet = day_close_sheet(
            generation,
            date,
            "confirm",
            "",
            &confirm_line,
            "",
            "",
            false,
            &[],
            0,
            0,
            settings.all_sections_enabled(),
            None,
            settings.standup,
            "day_close",
            None,
        );
        queue_sheet(queue, sheet);
    } else if let Some(run) = worker.runs.get_mut(&token) {
        run.sent = true;
        let spawned = worker
            .runs
            .get(&token)
            .is_some_and(|run| spawn_day_close_provider(store, run, queue, tx, true));
        if !spawned {
            worker.runs.remove(&token);
            worker.active = None;
        }
    }
}

fn start_day_close_scheduled(
    store: &mut Store,
    worker: &mut DayCloseWorker,
    date: &str,
    queue: &CxxQtThread<Journal>,
    tx: &Sender<Job>,
) -> bool {
    let settings =
        lognotes_core::ai::day_close::DayCloseSettings::from_store(store).unwrap_or_default();
    let roots = lognotes_core::ai::day_close::close_roots(store, date).unwrap_or_default();
    if roots.len() > 1 {
        let sentence = duplicate_close_sentence();
        let _ = store.log_ai_refusal(
            lognotes_core::ai::day_close::FEATURE_ID,
            date,
            Some(date),
            None,
            None,
            sentence,
            None,
        );
        queue_store_state(queue, ai::store_state(store));
        return true;
    }
    let scope = match lognotes_core::ai::day_close::DayCloseScope::assemble(store, date) {
        Ok(scope) => scope,
        Err(_) => return false,
    };
    if scope.over_budget(settings.budget_kib) {
        let sentence = scope.budget_sentence(settings.budget_kib);
        let _ = store.log_ai_refusal(
            lognotes_core::ai::day_close::FEATURE_ID,
            date,
            Some(date),
            None,
            None,
            &sentence,
            Some(&scope.source_hash),
        );
        queue_store_state(queue, ai::store_state(store));
        return true;
    }
    if scope.is_empty() {
        let sentence = empty_local_sentence(date);
        let _ = log_day_close_row(
            store,
            date,
            lognotes_core::RunOutcome::Empty,
            false,
            &sentence,
            Some(&scope.source_hash),
            0,
            0,
        );
        queue_store_state(queue, ai::store_state(store));
        return true;
    }
    let token = worker.token();
    let run = DayCloseRun {
        token,
        generation: 0,
        date: date.to_string(),
        scheduled: true,
        sent: false,
        scope: Some(scope),
        settings,
        proposal: None,
        run_id: None,
        pending_id: None,
        old_root: roots.first().copied(),
    };
    worker.runs.insert(token, run);
    if let Some(run) = worker.runs.get_mut(&token) {
        run.sent = true;
    }
    let spawned = worker
        .runs
        .get(&token)
        .is_some_and(|run| spawn_day_close_provider(store, run, queue, tx, false));
    if !spawned {
        worker.runs.remove(&token);
    }
    spawned
}

fn sweep_scheduled_day_close(
    store: &mut Store,
    worker: &mut DayCloseWorker,
    tx: &Sender<Job>,
    queue: &CxxQtThread<Journal>,
) -> bool {
    let Some(feature) = lognotes_core::ai::feature_by_id(lognotes_core::ai::day_close::FEATURE_ID)
    else {
        return false;
    };
    if !lognotes_core::ai::settings::feature_active(store, &feature).unwrap_or(false) {
        return false;
    }
    let loaded = lognotes_core::ai::settings::load(store)
        .unwrap_or_else(|_| lognotes_core::ai::settings::defaults());
    let Some(feature_settings) = loaded
        .features
        .get(lognotes_core::ai::day_close::FEATURE_ID)
    else {
        return false;
    };
    let Some(schedule) = feature_settings.schedule.clone() else {
        return false;
    };
    if schedule.mode != lognotes_core::ai::ScheduleMode::Daily {
        return false;
    }
    if ai::provider_view().status != "valid" {
        return false;
    }
    let local_now = chrono::Local::now().naive_local();
    let Some(slot_date) = schedule.latest_slot_date(local_now) else {
        return false;
    };
    let date = slot_date.format("%Y-%m-%d").to_string();
    if worker
        .runs
        .values()
        .any(|run| run.date == date && run.proposal.is_none())
    {
        return false;
    }
    let source_hash = lognotes_core::ai::day_close::DayCloseScope::assemble(store, &date)
        .ok()
        .map(|scope| scope.source_hash);
    let rows = store.ai_run_log().unwrap_or_default();
    let now_utc = chrono::Local::now().with_timezone(&chrono::Utc);
    let now_text = ai::now_utc_string();
    let live_pending = store
        .ai_pending_runs_unexpired(&now_text)
        .unwrap_or_default()
        .iter()
        .any(|pending| {
            pending.feature == lognotes_core::ai::day_close::FEATURE_ID
                && pending.period == date
                && pending.subject_id.is_none()
        });
    let decision = lognotes_core::ai::schedule::due(&lognotes_core::ai::DueContext {
        feature_id: lognotes_core::ai::day_close::FEATURE_ID,
        cadence: lognotes_core::ai::Cadence::Daily,
        schedule: &schedule,
        local_now,
        utc_now: now_utc,
        subject_id: None,
        rows: &rows,
        current_source_hash: source_hash.as_deref(),
        live_pending_for_slot: live_pending,
    });
    if !decision.due {
        return false;
    }
    start_day_close_scheduled(store, worker, &date, queue, tx)
}

fn finish_day_close(
    store: &mut Store,
    worker: &mut DayCloseWorker,
    token: u64,
    generation: u64,
    call: ProviderCall,
    queue: &CxxQtThread<Journal>,
) {
    let Some(mut run) = worker.runs.remove(&token) else {
        return;
    };
    if !run.scheduled && run.generation != generation {
        worker.runs.insert(token, run);
        return;
    }
    let Some(scope) = run.scope.take() else {
        return;
    };
    let date = run.date.clone();
    let scheduled = run.scheduled;
    if scheduled {
        let active = lognotes_core::ai::feature_by_id(lognotes_core::ai::day_close::FEATURE_ID)
            .is_some_and(|feature| {
                lognotes_core::ai::settings::feature_active(store, &feature).unwrap_or(false)
            });
        if !active {
            return;
        }
    }
    match call {
        ProviderCall::Ok(reply) => {
            match lognotes_core::ai::day_close::validate_reply(&reply, &scope, &run.settings) {
                Err(error) => {
                    let raw = truncate_raw(&reply);
                    let failure = lognotes_core::ai::FetchError::Malformed {
                        detail: error.to_string(),
                        raw: raw.clone(),
                    };
                    let sentence = failure.note();
                    let _ = log_day_close_row(
                        store,
                        &date,
                        lognotes_core::RunOutcome::Failure,
                        true,
                        &sentence,
                        Some(&scope.source_hash),
                        0,
                        0,
                    );
                    if !scheduled {
                        let sheet = day_close_sheet(
                            generation,
                            &date,
                            "error",
                            "",
                            "",
                            &sentence,
                            &raw,
                            false,
                            &[],
                            0,
                            0,
                            run.settings.all_sections_enabled(),
                            None,
                            run.settings.standup,
                            "day_close",
                            None,
                        );
                        queue_sheet(queue, sheet);
                        worker.active = None;
                    }
                    queue_store_state(queue, ai::store_state(store));
                }
                Ok(proposal) => {
                    if proposal.lines.is_empty() {
                        let sentence = empty_billed_sentence(&date);
                        let _ = log_day_close_row(
                            store,
                            &date,
                            lognotes_core::RunOutcome::Empty,
                            true,
                            &sentence,
                            Some(&scope.source_hash),
                            proposal.dropped,
                            proposal.capped_output,
                        );
                        if !scheduled {
                            let sheet = day_close_sheet(
                                generation,
                                &date,
                                "result",
                                &sentence,
                                "",
                                "",
                                "",
                                false,
                                &[],
                                proposal.dropped,
                                proposal.capped_output,
                                proposal.all_sections_enabled,
                                None,
                                run.settings.standup,
                                "day_close",
                                None,
                            );
                            queue_sheet(queue, sheet);
                            worker.active = None;
                        }
                        queue_store_state(queue, ai::store_state(store));
                        return;
                    }
                    let sentence = success_sentence(&date);
                    let run_id = match log_day_close_row(
                        store,
                        &date,
                        lognotes_core::RunOutcome::Success,
                        true,
                        &sentence,
                        Some(&scope.source_hash),
                        proposal.dropped,
                        proposal.capped_output,
                    ) {
                        Ok(id) => id,
                        Err(_) => return,
                    };
                    if scheduled {
                        let payload = proposal.pending_payload(&date);
                        let created_at = ai::now_utc_string();
                        let _ = store.create_ai_pending_run(&lognotes_core::NewPendingRun {
                            run_id,
                            feature: lognotes_core::ai::day_close::FEATURE_ID,
                            period: &date,
                            subject_id: None,
                            payload: &payload,
                            created_at: Some(&created_at),
                            expires_at: None,
                        });
                        queue_store_state(queue, ai::store_state(store));
                        return;
                    }
                    let roots =
                        lognotes_core::ai::day_close::close_roots(store, &date).unwrap_or_default();
                    let old_root = if roots.len() == 1 {
                        roots.first().copied()
                    } else {
                        run.old_root
                    };
                    let warning = old_root.and_then(|root_id| {
                        lognotes_core::ai::day_close::replacement_warning(store, &date, root_id)
                            .ok()
                            .flatten()
                    });
                    let all_sections_enabled = proposal.all_sections_enabled;
                    let dropped = proposal.dropped;
                    let capped_output = proposal.capped_output;
                    let lines = proposal.lines.clone();
                    run.proposal = Some(proposal);
                    run.run_id = Some(run_id);
                    run.old_root = old_root;
                    worker.runs.insert(token, run);
                    worker.active = Some(token);
                    let standup = worker
                        .runs
                        .get(&token)
                        .is_some_and(|run| run.settings.standup);
                    let sheet = day_close_sheet(
                        generation,
                        &date,
                        "result",
                        &sentence,
                        "",
                        "",
                        "",
                        false,
                        &lines,
                        dropped,
                        capped_output,
                        all_sections_enabled,
                        warning,
                        standup,
                        "day_close",
                        None,
                    );
                    queue_sheet(queue, sheet);
                    queue_store_state(queue, ai::store_state(store));
                }
            }
        }
        ProviderCall::Fetch { sentence, raw } => {
            let _ = log_day_close_row(
                store,
                &date,
                lognotes_core::RunOutcome::Failure,
                true,
                &sentence,
                Some(&scope.source_hash),
                0,
                0,
            );
            if !scheduled {
                let sheet = day_close_sheet(
                    generation,
                    &date,
                    "error",
                    "",
                    "",
                    &sentence,
                    &raw,
                    false,
                    &[],
                    0,
                    0,
                    run.settings.all_sections_enabled(),
                    None,
                    run.settings.standup,
                    "day_close",
                    None,
                );
                queue_sheet(queue, sheet);
                worker.active = None;
            }
            queue_store_state(queue, ai::store_state(store));
        }
    }
}

#[derive(Default)]
struct WeeklyWorker {
    next_token: u64,
    runs: HashMap<u64, WeeklyRun>,
    active: Option<u64>,
}

impl WeeklyWorker {
    fn token(&mut self) -> u64 {
        self.next_token = self.next_token.wrapping_add(1).max(1);
        self.next_token
    }

    fn can_start_manual(&self) -> bool {
        self.active.is_none()
    }
}

struct WeeklyDraftState {
    text: String,
    stale: bool,
}

struct WeeklyRun {
    token: u64,
    generation: u64,
    kind: &'static str,
    week: weekly_review::WeekRange,
    week_choice: String,
    scheduled: bool,
    sent: bool,
    scope: Option<weekly_review::WeeklyScope>,
    settings: weekly_review::WeeklyReviewSettings,
    proposal: Option<weekly_review::WeeklyProposal>,
    run_id: Option<i64>,
    pending_id: Option<i64>,
    old_root: Option<i64>,
    warning: Option<weekly_review::WeeklyReplaceWarning>,
    sentence: String,
    partial_notice: String,
    partial_always: bool,
    draft: Option<WeeklyDraftState>,
    draft_error: Option<(String, String)>,
    draft_revision: u64,
    draft_selection: Option<BTreeSet<usize>>,
    draft_call: Option<u64>,
    host: String,
    model: String,
}

impl WeeklyRun {
    fn draft_view(&self) -> Option<ai::WeeklyDraftView> {
        if let Some((sentence, raw)) = &self.draft_error {
            return Some(ai::WeeklyDraftView {
                text: self
                    .draft
                    .as_ref()
                    .map(|draft| draft.text.clone())
                    .unwrap_or_default(),
                stale: self.draft.as_ref().is_some_and(|draft| draft.stale),
                error: sentence.clone(),
                raw: raw.clone(),
                revision: self.draft_revision,
            });
        }
        self.draft.as_ref().map(|draft| ai::WeeklyDraftView {
            text: draft.text.clone(),
            stale: draft.stale,
            error: String::new(),
            raw: String::new(),
            revision: self.draft_revision,
        })
    }

    fn sheet(
        &self,
        mode: &str,
        confirm_line: &str,
        error: &str,
        raw: &str,
        hint: bool,
        confirm_send_label: &str,
        confirm_back: bool,
    ) -> String {
        let lines = self
            .proposal
            .as_ref()
            .map(|proposal| proposal.sheet_lines())
            .unwrap_or_default();
        let truncated = self
            .proposal
            .as_ref()
            .map(|proposal| proposal.truncated_input)
            .unwrap_or_default();
        let dropped = self
            .proposal
            .as_ref()
            .map(|proposal| proposal.dropped)
            .unwrap_or(0);
        let capped = self
            .proposal
            .as_ref()
            .map(|proposal| proposal.capped_output)
            .unwrap_or(0);
        let sentence = if mode == "result" {
            self.sentence.as_str()
        } else {
            ""
        };
        ai::WeeklySheetView {
            kind: self.kind,
            generation: self.generation,
            mode,
            week: &self.week.label,
            week_choice: &self.week_choice,
            sentence,
            confirm_line,
            confirm_send_label,
            confirm_back,
            error,
            raw,
            hint,
            week_switch: false,
            lines: &lines,
            dropped,
            capped_output: capped,
            truncated_input: truncated,
            warning: self.warning,
            partial_notice: &self.partial_notice,
            partial_always: self.partial_always,
            draft: self.draft_view(),
            pending_id: self.pending_id,
            pending_meta: None,
            host: &self.host,
            model: &self.model,
        }
        .to_json()
    }
}

fn weekly_hint_sheet(
    generation: u64,
    week: &str,
    week_choice: &str,
    sentence: &str,
    host: &str,
    model: &str,
    week_switch: bool,
) -> String {
    let lines: &[weekly_review::WeeklySheetLine] = &[];
    ai::WeeklySheetView {
        kind: "",
        generation,
        mode: "error",
        week,
        week_choice,
        sentence: "",
        confirm_line: "",
        confirm_send_label: "",
        confirm_back: false,
        error: sentence,
        raw: "",
        hint: true,
        week_switch,
        lines,
        dropped: 0,
        capped_output: 0,
        truncated_input: Default::default(),
        warning: None,
        partial_notice: "",
        partial_always: false,
        draft: None,
        pending_id: None,
        pending_meta: None,
        host,
        model,
    }
    .to_json()
}

fn log_weekly_row(
    store: &mut Store,
    week: &str,
    outcome: lognotes_core::RunOutcome,
    billed: bool,
    sentence: &str,
    source_hash: Option<&str>,
    dropped: usize,
    capped_output: usize,
    truncated: lognotes_core::ai::TruncatedInput,
) -> lognotes_core::Result<i64> {
    store.record_ai_run(&lognotes_core::NewRunLog {
        feature: weekly_review::FEATURE_ID,
        period: week,
        schedule_period: Some(week),
        subject_id: None,
        started_at: None,
        outcome,
        billed,
        sentence,
        dropped,
        capped_output,
        truncated_input_blocks: truncated.blocks,
        truncated_input_days: truncated.days,
        source_hash,
        output_hash: None,
    })
}

fn weekly_provider_config(store: &Store) -> Result<lognotes_core::Config, String> {
    let Some(path) = ai::config_path() else {
        return Err("no data folder is configured".to_string());
    };
    let config = lognotes_core::Config::load(&path).map_err(|error| error.to_string())?;
    let feature_settings = lognotes_core::ai::feature_by_id(weekly_review::FEATURE_ID)
        .and_then(|feature| lognotes_core::ai::settings::load_feature(store, &feature).ok());
    Ok(config
        .with_model(
            feature_settings
                .as_ref()
                .map(|settings| settings.model.as_str()),
        )
        .with_feature_session(
            feature_settings
                .as_ref()
                .map(|settings| settings.session_id.as_str()),
        ))
}

fn spawn_weekly_provider(
    store: &Store,
    run: &WeeklyRun,
    queue: &CxxQtThread<Journal>,
    tx: &Sender<Job>,
    show_busy: bool,
) -> bool {
    let token = run.token;
    let generation = run.generation;
    let Some(scope) = run.scope.as_ref() else {
        return false;
    };
    let config = match weekly_provider_config(store) {
        Ok(config) => config,
        Err(message) => {
            if show_busy {
                queue_sheet(
                    queue,
                    run.sheet("error", "", &message, "", false, "", false),
                );
            }
            return false;
        }
    };
    if show_busy {
        queue_sheet(queue, run.sheet("busy", "", "", "", false, "", false));
    }
    let language = lognotes_core::ai::settings::load(store)
        .map(|settings| settings.language)
        .unwrap_or(lognotes_core::ai::Language::Auto);
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let Some(request) = lognotes_core::ai::feature_request(
        weekly_review::FEATURE_ID,
        &config,
        language,
        &today,
        &scope.scope_text(),
    ) else {
        return false;
    };
    let tx = tx.clone();
    let queue = queue.clone();
    std::thread::spawn(move || {
        let call = match lognotes_core::ai::complete(&config, &request) {
            Ok(reply) => ProviderCall::Ok(reply),
            Err(error) => ProviderCall::Fetch {
                sentence: error.note(),
                raw: error.raw().to_string(),
            },
        };
        let _ = tx.send(Job::WeeklyFinish {
            token,
            generation,
            call,
            queue,
        });
    });
    true
}

fn start_weekly_manual(
    store: &mut Store,
    worker: &mut WeeklyWorker,
    generation: u64,
    queue: &CxxQtThread<Journal>,
    tx: &Sender<Job>,
) {
    let Some(feature) = lognotes_core::ai::feature_by_id(weekly_review::FEATURE_ID) else {
        return;
    };
    if !lognotes_core::ai::settings::feature_active(store, &feature).unwrap_or(false) {
        return;
    }
    let settings = weekly_review::WeeklyReviewSettings::from_store(store).unwrap_or_default();
    let confirm_on = lognotes_core::ai::settings::read_bool(
        store,
        lognotes_core::ai::settings::CONFIRM_KEY,
        true,
    )
    .unwrap_or(true);
    let today = chrono::Local::now().date_naive();
    let (week, week_choice) = if confirm_on {
        let week = weekly_review::default_manual_week(store, today, settings.week)
            .unwrap_or_else(|_| weekly_review::week_for_setting(today, settings.week));
        let setting_week = weekly_review::week_for_setting(today, settings.week);
        let choice = if week.label == setting_week.label {
            settings.week.as_str()
        } else {
            weekly_review::WeekSetting::LastComplete.as_str()
        };
        (week, choice.to_string())
    } else {
        (
            weekly_review::week_for_setting(today, settings.week),
            settings.week.as_str().to_string(),
        )
    };
    let (host, model) = ai::feature_destination(store, weekly_review::FEATURE_ID);
    let roots = weekly_review::week_roots(store, &week.label).unwrap_or_default();
    if roots.len() > 1 {
        let sentence = weekly_review::duplicate_roots_sentence(&week.label);
        let _ = log_weekly_row(
            store,
            &week.label,
            lognotes_core::RunOutcome::Refused,
            false,
            &sentence,
            None,
            0,
            0,
            Default::default(),
        );
        let sheet = weekly_hint_sheet(
            generation,
            &week.label,
            &week_choice,
            &sentence,
            &host,
            &model,
            false,
        );
        queue_sheet(queue, sheet);
        queue_store_state(queue, ai::store_state(store));
        return;
    }
    let assembly = match weekly_review::WeeklyScope::assemble(store, &week, today, &settings) {
        Ok(assembly) => assembly,
        Err(error) => {
            let message = error.to_string();
            let sheet = weekly_hint_sheet(
                generation,
                &week.label,
                &week_choice,
                &message,
                &host,
                &model,
                false,
            );
            queue_sheet(queue, sheet);
            return;
        }
    };
    let scope = match assembly {
        weekly_review::WeeklyAssembly::OverBudget(stop) => {
            let _ = log_weekly_row(
                store,
                &week.label,
                lognotes_core::RunOutcome::Refused,
                false,
                &stop.sentence,
                Some(&stop.source_hash),
                0,
                0,
                Default::default(),
            );
            let sheet = weekly_hint_sheet(
                generation,
                &week.label,
                &week_choice,
                &stop.sentence,
                &host,
                &model,
                false,
            );
            queue_sheet(queue, sheet);
            queue_store_state(queue, ai::store_state(store));
            return;
        }
        weekly_review::WeeklyAssembly::Ready(scope) => scope,
    };
    if scope.is_empty() {
        let sentence = weekly_review::empty_local_sentence(&week.label);
        let _ = log_weekly_row(
            store,
            &week.label,
            lognotes_core::RunOutcome::Empty,
            false,
            &sentence,
            Some(&scope.source_hash),
            0,
            0,
            Default::default(),
        );
        let run = WeeklyRun {
            token: 0,
            generation,
            kind: "",
            week,
            week_choice,
            scheduled: false,
            sent: false,
            scope: None,
            settings,
            proposal: None,
            run_id: None,
            pending_id: None,
            old_root: None,
            warning: None,
            sentence,
            partial_notice: String::new(),
            partial_always: false,
            draft: None,
            draft_error: None,
            draft_revision: 0,
            draft_selection: None,
            draft_call: None,
            host,
            model,
        };
        queue_sheet(queue, run.sheet("result", "", "", "", false, "", false));
        queue_store_state(queue, ai::store_state(store));
        return;
    }
    let token = worker.token();
    let run = WeeklyRun {
        token,
        generation,
        kind: "",
        week,
        week_choice,
        scheduled: false,
        sent: false,
        scope: Some(scope),
        settings,
        proposal: None,
        run_id: None,
        pending_id: None,
        old_root: roots.first().copied(),
        warning: None,
        sentence: String::new(),
        partial_notice: String::new(),
        partial_always: false,
        draft: None,
        draft_error: None,
        draft_revision: 0,
        draft_selection: None,
        draft_call: None,
        host,
        model,
    };
    let confirm_line = if confirm_on {
        run.scope
            .as_ref()
            .map(|scope| scope.confirm_line(&run.host, &run.model))
            .unwrap_or_default()
    } else {
        String::new()
    };
    worker.runs.insert(token, run);
    worker.active = Some(token);
    if confirm_on {
        if let Some(run) = worker.runs.get(&token) {
            queue_sheet(
                queue,
                run.sheet("confirm", &confirm_line, "", "", false, "Send", false),
            );
        }
    } else if let Some(run) = worker.runs.get_mut(&token) {
        run.sent = true;
    }
    if !confirm_on {
        let spawned = worker
            .runs
            .get(&token)
            .is_some_and(|run| spawn_weekly_provider(store, run, queue, tx, true));
        if !spawned {
            worker.runs.remove(&token);
            worker.active = None;
        }
    }
}

fn spawn_weekly_draft(
    store: &Store,
    run: &mut WeeklyRun,
    call_id: u64,
    queue: &CxxQtThread<Journal>,
    tx: &Sender<Job>,
) -> bool {
    let Some(selection) = run.draft_selection.clone() else {
        return false;
    };
    let Some(proposal) = run.proposal.as_ref() else {
        return false;
    };
    let lines = weekly_review::draft_lines_from_selection(proposal, &selection);
    let config = match weekly_provider_config(store) {
        Ok(config) => config,
        Err(message) => {
            run.draft_call = None;
            run.draft_error = Some((message, String::new()));
            run.draft_revision = run.draft_revision.wrapping_add(1);
            queue_sheet(queue, run.sheet("result", "", "", "", false, "", false));
            return true;
        }
    };
    let language = lognotes_core::ai::settings::load(store)
        .map(|settings| settings.language)
        .unwrap_or(lognotes_core::ai::Language::Auto);
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let request = weekly_review::draft_request(
        language,
        &run.week.label,
        run.settings.draft_tone,
        &lines,
        &today,
    );
    let generation = run.generation;
    run.draft_call = Some(call_id);
    queue_sheet(queue, run.sheet("draft_busy", "", "", "", false, "", false));
    let tx = tx.clone();
    let queue = queue.clone();
    std::thread::spawn(move || {
        let call = match lognotes_core::ai::complete(&config, &request) {
            Ok(reply) => ProviderCall::Ok(reply),
            Err(error) => ProviderCall::Fetch {
                sentence: error.note(),
                raw: error.raw().to_string(),
            },
        };
        let _ = tx.send(Job::WeeklyDraftFinish {
            call_id,
            generation,
            call,
            queue,
        });
    });
    true
}

fn finish_weekly_draft(
    worker: &mut WeeklyWorker,
    generation: u64,
    call_id: u64,
    call: ProviderCall,
    queue: &CxxQtThread<Journal>,
) {
    let Some(active) = worker.active else {
        return;
    };
    let Some(run) = worker.runs.get_mut(&active) else {
        return;
    };
    if run.generation != generation || run.draft_call != Some(call_id) {
        return;
    }
    run.draft_call = None;
    match call {
        ProviderCall::Ok(reply) => {
            let text = reply.trim().to_string();
            if text.is_empty() {
                let failure = lognotes_core::ai::FetchError::Malformed {
                    detail: "the update was empty".to_string(),
                    raw: truncate_raw(&reply),
                };
                run.draft_error = Some((failure.note(), failure.raw().to_string()));
            } else {
                run.draft_error = None;
                run.draft = Some(WeeklyDraftState { text, stale: false });
            }
            run.draft_revision = run.draft_revision.wrapping_add(1);
        }
        ProviderCall::Fetch { sentence, raw } => {
            run.draft_error = Some((sentence, raw));
            run.draft_revision = run.draft_revision.wrapping_add(1);
        }
    }
    queue_sheet(queue, run.sheet("result", "", "", "", false, "", false));
}

fn finish_weekly(
    store: &mut Store,
    worker: &mut WeeklyWorker,
    token: u64,
    generation: u64,
    call: ProviderCall,
    queue: &CxxQtThread<Journal>,
) {
    let Some(mut run) = worker.runs.remove(&token) else {
        return;
    };
    if !run.scheduled && run.generation != generation {
        worker.runs.insert(token, run);
        return;
    }
    let Some(scope) = run.scope.take() else {
        return;
    };
    let scheduled = run.scheduled;
    if scheduled {
        let active =
            lognotes_core::ai::feature_by_id(weekly_review::FEATURE_ID).is_some_and(|feature| {
                lognotes_core::ai::settings::feature_active(store, &feature).unwrap_or(false)
            });
        if !active {
            return;
        }
    }
    match call {
        ProviderCall::Ok(reply) => {
            match weekly_review::validate_reply(&reply, &scope, &run.settings) {
                Err(error) => {
                    let raw = truncate_raw(&reply);
                    let failure = lognotes_core::ai::FetchError::Malformed {
                        detail: error.to_string(),
                        raw: raw.clone(),
                    };
                    let sentence = failure.note();
                    let _ = log_weekly_row(
                        store,
                        &run.week.label,
                        lognotes_core::RunOutcome::Failure,
                        true,
                        &sentence,
                        Some(&scope.source_hash),
                        0,
                        0,
                        Default::default(),
                    );
                    if !scheduled {
                        queue_sheet(
                            queue,
                            run.sheet("error", "", &sentence, &raw, false, "", false),
                        );
                        worker.active = None;
                    }
                    queue_store_state(queue, ai::store_state(store));
                }
                Ok(proposal) => {
                    if proposal.is_empty() {
                        let sentence = weekly_review::empty_billed_sentence(&run.week.label);
                        let _ = log_weekly_row(
                            store,
                            &run.week.label,
                            lognotes_core::RunOutcome::Empty,
                            true,
                            &sentence,
                            Some(&scope.source_hash),
                            proposal.dropped,
                            proposal.capped_output,
                            proposal.truncated_input,
                        );
                        if !scheduled {
                            run.proposal = Some(proposal);
                            run.sentence = sentence;
                            run.partial_notice = scope.partial_notice();
                            run.partial_always = scope.partial_always();
                            queue_sheet(queue, run.sheet("result", "", "", "", false, "", false));
                            worker.active = None;
                        }
                        queue_store_state(queue, ai::store_state(store));
                        return;
                    }
                    let sheet_sentence = scope.success_sentence();
                    let log_sentence = scope.run_log_sentence();
                    let run_id = match log_weekly_row(
                        store,
                        &run.week.label,
                        lognotes_core::RunOutcome::Success,
                        true,
                        &log_sentence,
                        Some(&scope.source_hash),
                        proposal.dropped,
                        proposal.capped_output,
                        proposal.truncated_input,
                    ) {
                        Ok(id) => id,
                        Err(_) => return,
                    };
                    if scheduled {
                        let partial_notice = scope.partial_notice();
                        let partial_always = scope.partial_always();
                        let payload = proposal.pending_payload(
                            &run.week.label,
                            &sheet_sentence,
                            &partial_notice,
                            partial_always,
                        );
                        let created_at = ai::now_utc_string();
                        let _ = store.create_ai_pending_run(&lognotes_core::NewPendingRun {
                            run_id,
                            feature: weekly_review::FEATURE_ID,
                            period: &run.week.label,
                            subject_id: None,
                            payload: &payload,
                            created_at: Some(&created_at),
                            expires_at: None,
                        });
                        queue_store_state(queue, ai::store_state(store));
                        return;
                    }
                    let roots =
                        weekly_review::week_roots(store, &run.week.label).unwrap_or_default();
                    let old_root = if roots.len() == 1 {
                        roots.first().copied()
                    } else {
                        run.old_root
                    };
                    let warning = old_root.and_then(|root_id| {
                        weekly_review::replacement_warning(store, &run.week.label, root_id)
                            .ok()
                            .flatten()
                    });
                    run.proposal = Some(proposal);
                    run.run_id = Some(run_id);
                    run.old_root = old_root;
                    run.warning = warning;
                    run.sentence = sheet_sentence;
                    run.partial_notice = scope.partial_notice();
                    run.partial_always = scope.partial_always();
                    worker.runs.insert(token, run);
                    worker.active = Some(token);
                    if let Some(run) = worker.runs.get(&token) {
                        queue_sheet(queue, run.sheet("result", "", "", "", false, "", false));
                    }
                    queue_store_state(queue, ai::store_state(store));
                }
            }
        }
        ProviderCall::Fetch { sentence, raw } => {
            let _ = log_weekly_row(
                store,
                &run.week.label,
                lognotes_core::RunOutcome::Failure,
                true,
                &sentence,
                Some(&scope.source_hash),
                0,
                0,
                Default::default(),
            );
            if !scheduled {
                queue_sheet(
                    queue,
                    run.sheet("error", "", &sentence, &raw, false, "", false),
                );
                worker.active = None;
            }
            queue_store_state(queue, ai::store_state(store));
        }
    }
}

fn sweep_scheduled_weekly(
    store: &mut Store,
    worker: &mut WeeklyWorker,
    tx: &Sender<Job>,
    queue: &CxxQtThread<Journal>,
) -> bool {
    let Some(feature) = lognotes_core::ai::feature_by_id(weekly_review::FEATURE_ID) else {
        return false;
    };
    if !lognotes_core::ai::settings::feature_active(store, &feature).unwrap_or(false) {
        return false;
    }
    let loaded = lognotes_core::ai::settings::load(store)
        .unwrap_or_else(|_| lognotes_core::ai::settings::defaults());
    let Some(feature_settings) = loaded.features.get(weekly_review::FEATURE_ID) else {
        return false;
    };
    let Some(schedule) = feature_settings.schedule.clone() else {
        return false;
    };
    if schedule.mode != lognotes_core::ai::ScheduleMode::Weekly {
        return false;
    }
    if ai::provider_view().status != "valid" {
        return false;
    }
    let local_now = chrono::Local::now().naive_local();
    let Some(slot_date) = schedule.latest_slot_date(local_now) else {
        return false;
    };
    let week = weekly_review::WeekRange::from_date(slot_date);
    if worker
        .runs
        .values()
        .any(|run| run.week.label == week.label && run.proposal.is_none())
    {
        return false;
    }
    let rows = store.ai_run_log().unwrap_or_default();
    let now_utc = chrono::Local::now().with_timezone(&chrono::Utc);
    let now_text = ai::now_utc_string();
    let live_pending = store
        .ai_pending_runs_unexpired(&now_text)
        .unwrap_or_default()
        .iter()
        .any(|pending| {
            pending.feature == weekly_review::FEATURE_ID
                && pending.period == week.label
                && pending.subject_id.is_none()
        });
    let probe = lognotes_core::ai::schedule::due(&lognotes_core::ai::DueContext {
        feature_id: weekly_review::FEATURE_ID,
        cadence: lognotes_core::ai::Cadence::Weekly,
        schedule: &schedule,
        local_now,
        utc_now: now_utc,
        subject_id: None,
        rows: &rows,
        current_source_hash: None,
        live_pending_for_slot: live_pending,
    });
    if !probe.due {
        return false;
    }
    let (host, model) = ai::feature_destination(store, weekly_review::FEATURE_ID);
    let settings = weekly_review::WeeklyReviewSettings::from_store(store).unwrap_or_default();
    let today = local_now.date();
    let assembly = match weekly_review::WeeklyScope::assemble(store, &week, today, &settings) {
        Ok(assembly) => assembly,
        Err(_) => return false,
    };
    let scope = match assembly {
        weekly_review::WeeklyAssembly::OverBudget(stop) => {
            let _ = log_weekly_row(
                store,
                &week.label,
                lognotes_core::RunOutcome::Refused,
                false,
                &stop.sentence,
                Some(&stop.source_hash),
                0,
                0,
                Default::default(),
            );
            queue_store_state(queue, ai::store_state(store));
            return true;
        }
        weekly_review::WeeklyAssembly::Ready(scope) => scope,
    };
    let decision = lognotes_core::ai::schedule::due(&lognotes_core::ai::DueContext {
        feature_id: weekly_review::FEATURE_ID,
        cadence: lognotes_core::ai::Cadence::Weekly,
        schedule: &schedule,
        local_now,
        utc_now: chrono::Local::now().with_timezone(&chrono::Utc),
        subject_id: None,
        rows: &rows,
        current_source_hash: Some(&scope.source_hash),
        live_pending_for_slot: live_pending,
    });
    if !decision.due {
        return false;
    }
    let roots = weekly_review::week_roots(store, &week.label).unwrap_or_default();
    if roots.len() > 1 {
        let sentence = weekly_review::duplicate_roots_sentence(&week.label);
        let _ = log_weekly_row(
            store,
            &week.label,
            lognotes_core::RunOutcome::Refused,
            false,
            &sentence,
            Some(&scope.source_hash),
            0,
            0,
            Default::default(),
        );
        queue_store_state(queue, ai::store_state(store));
        return true;
    }
    if scope.is_empty() {
        let sentence = weekly_review::empty_local_sentence(&week.label);
        let _ = log_weekly_row(
            store,
            &week.label,
            lognotes_core::RunOutcome::Empty,
            false,
            &sentence,
            Some(&scope.source_hash),
            0,
            0,
            Default::default(),
        );
        queue_store_state(queue, ai::store_state(store));
        return true;
    }
    let token = worker.token();
    let run = WeeklyRun {
        token,
        generation: 0,
        kind: "",
        week,
        week_choice: String::new(),
        scheduled: true,
        sent: true,
        scope: Some(scope),
        settings,
        proposal: None,
        run_id: None,
        pending_id: None,
        old_root: roots.first().copied(),
        warning: None,
        sentence: String::new(),
        partial_notice: String::new(),
        partial_always: false,
        draft: None,
        draft_error: None,
        draft_revision: 0,
        draft_selection: None,
        draft_call: None,
        host,
        model,
    };
    worker.runs.insert(token, run);
    let spawned = worker
        .runs
        .get(&token)
        .is_some_and(|run| spawn_weekly_provider(store, run, queue, tx, false));
    if !spawned {
        worker.runs.remove(&token);
    }
    spawned
}

enum WeeklyAcceptResult {
    Written { data: String, closed: String },
    Done,
}

fn weekly_accept_core(
    store: &mut Store,
    worker: &mut WeeklyWorker,
    generation: u64,
    accepted: &str,
    include_draft: bool,
    queue: &CxxQtThread<Journal>,
) -> WeeklyAcceptResult {
    let Some(active) = worker.active else {
        return WeeklyAcceptResult::Done;
    };
    let Some(run) = worker.runs.get(&active) else {
        return WeeklyAcceptResult::Done;
    };
    if run.generation != generation {
        return WeeklyAcceptResult::Done;
    }
    let Some(proposal) = run.proposal.clone() else {
        return WeeklyAcceptResult::Done;
    };
    let accepted_set: BTreeSet<usize> = parse_accepted_indices(accepted).into_iter().collect();
    if accepted_set.is_empty() {
        return WeeklyAcceptResult::Done;
    }
    let week_label = run.week.label.clone();
    let host = run.host.clone();
    let model = run.model.clone();
    let pending_id = run.pending_id;
    let run_id = run.run_id;
    let source_hash = run.scope.as_ref().map(|scope| scope.source_hash.clone());
    let draft_text = if include_draft {
        run.draft
            .as_ref()
            .filter(|draft| !draft.stale)
            .map(|draft| draft.text.clone())
    } else {
        None
    };
    let roots = weekly_review::week_roots(store, &week_label).unwrap_or_default();
    if roots.len() > 1 {
        let sentence = weekly_review::duplicate_roots_sentence(&week_label);
        let _ = log_weekly_row(
            store,
            &week_label,
            lognotes_core::RunOutcome::Refused,
            false,
            &sentence,
            source_hash.as_deref(),
            0,
            0,
            Default::default(),
        );
        let sheet = weekly_hint_sheet(generation, &week_label, "", &sentence, &host, &model, false);
        queue_sheet(queue, sheet);
        queue_store_state(queue, ai::store_state(store));
        return WeeklyAcceptResult::Done;
    }
    let old_root = roots.first().copied();
    let written = match weekly_review::write_review(
        store,
        &week_label,
        old_root,
        &proposal,
        &accepted_set,
        draft_text.as_deref(),
    ) {
        Ok(written) => written,
        Err(_) => return WeeklyAcceptResult::Done,
    };
    let complete = proposal.complete_with(accepted_set.len());
    let accepted_at = ai::now_utc_string();
    if let Some(pending_id) = pending_id {
        let _ =
            store.accept_ai_pending_run(pending_id, &accepted_at, &written.output_hash, complete);
    } else if let Some(run_id) = run_id {
        let _ = store.accept_ai_run(run_id, &accepted_at, &written.output_hash, complete);
    }
    // A manual acceptance replaces any waiting scheduled sheet for the same week rather than
    // leaving a second pending copy behind.
    if let Ok(pending_rows) = store.ai_pending_runs() {
        for pending in pending_rows {
            if pending.feature == weekly_review::FEATURE_ID
                && pending.period == week_label
                && Some(pending.id) != pending_id
            {
                let _ = store.discard_ai_pending_run(pending.id);
            }
        }
    }
    worker.runs.remove(&active);
    worker.active = None;
    let data = ai::store_state(store);
    let closed = ai::sheet_closed();
    WeeklyAcceptResult::Written { data, closed }
}

fn weekly_select_week(
    store: &mut Store,
    worker: &mut WeeklyWorker,
    generation: u64,
    choice: &str,
    queue: &CxxQtThread<Journal>,
) {
    let Some(active) = worker.active else {
        return;
    };
    let Some(run) = worker.runs.get_mut(&active) else {
        return;
    };
    if run.generation != generation || run.sent || run.proposal.is_some() {
        return;
    }
    let setting = match choice {
        "current" => weekly_review::WeekSetting::Current,
        "last_complete" => weekly_review::WeekSetting::LastComplete,
        _ => return,
    };
    let today = chrono::Local::now().date_naive();
    let week = weekly_review::week_for_setting(today, setting);
    let host = run.host.clone();
    let model = run.model.clone();
    let roots = weekly_review::week_roots(store, &week.label).unwrap_or_default();
    if roots.len() > 1 {
        let sentence = weekly_review::duplicate_roots_sentence(&week.label);
        let _ = log_weekly_row(
            store,
            &week.label,
            lognotes_core::RunOutcome::Refused,
            false,
            &sentence,
            None,
            0,
            0,
            Default::default(),
        );
        run.week = week.clone();
        run.week_choice = choice.to_string();
        run.scope = None;
        run.old_root = roots.first().copied();
        let sheet = weekly_hint_sheet(
            generation,
            &week.label,
            choice,
            &sentence,
            &host,
            &model,
            true,
        );
        queue_sheet(queue, sheet);
        queue_store_state(queue, ai::store_state(store));
        return;
    }
    let settings = run.settings.clone();
    let assembly = match weekly_review::WeeklyScope::assemble(store, &week, today, &settings) {
        Ok(assembly) => assembly,
        Err(error) => {
            let message = error.to_string();
            let _ = log_weekly_row(
                store,
                &week.label,
                lognotes_core::RunOutcome::Refused,
                false,
                &message,
                None,
                0,
                0,
                Default::default(),
            );
            run.week = week.clone();
            run.week_choice = choice.to_string();
            run.scope = None;
            run.old_root = roots.first().copied();
            let sheet = weekly_hint_sheet(
                generation,
                &week.label,
                choice,
                &message,
                &host,
                &model,
                true,
            );
            queue_sheet(queue, sheet);
            queue_store_state(queue, ai::store_state(store));
            return;
        }
    };
    let scope = match assembly {
        weekly_review::WeeklyAssembly::OverBudget(stop) => {
            let _ = log_weekly_row(
                store,
                &week.label,
                lognotes_core::RunOutcome::Refused,
                false,
                &stop.sentence,
                Some(&stop.source_hash),
                0,
                0,
                Default::default(),
            );
            run.week = week.clone();
            run.week_choice = choice.to_string();
            run.scope = None;
            run.old_root = roots.first().copied();
            let sheet = weekly_hint_sheet(
                generation,
                &week.label,
                choice,
                &stop.sentence,
                &host,
                &model,
                true,
            );
            queue_sheet(queue, sheet);
            queue_store_state(queue, ai::store_state(store));
            return;
        }
        weekly_review::WeeklyAssembly::Ready(scope) => scope,
    };
    if scope.is_empty() {
        let sentence = weekly_review::empty_local_sentence(&week.label);
        let _ = log_weekly_row(
            store,
            &week.label,
            lognotes_core::RunOutcome::Empty,
            false,
            &sentence,
            Some(&scope.source_hash),
            0,
            0,
            Default::default(),
        );
        run.week = week;
        run.week_choice = choice.to_string();
        run.scope = Some(scope);
        run.old_root = roots.first().copied();
        run.sentence = sentence;
        run.partial_notice = String::new();
        run.partial_always = false;
        run.proposal = None;
        run.warning = None;
        let sheet = run.sheet("result", "", "", "", false, "", false);
        queue_sheet(queue, sheet);
        worker.runs.remove(&active);
        worker.active = None;
        queue_store_state(queue, ai::store_state(store));
        return;
    }
    let confirm_line = scope.confirm_line(&host, &model);
    run.week = week;
    run.week_choice = choice.to_string();
    run.scope = Some(scope);
    run.old_root = roots.first().copied();
    let sheet = run.sheet("confirm", &confirm_line, "", "", false, "Send", false);
    queue_sheet(queue, sheet);
}

fn weekly_send(
    store: &mut Store,
    worker: &mut WeeklyWorker,
    generation: u64,
    queue: &CxxQtThread<Journal>,
    tx: &Sender<Job>,
) {
    let Some(active) = worker.active else {
        return;
    };
    let state = worker.runs.get(&active).and_then(|run| {
        (run.generation == generation && !run.sent && run.proposal.is_none()).then(|| {
            (
                run.week.label.clone(),
                run.host.clone(),
                run.model.clone(),
                run.scope.clone(),
            )
        })
    });
    let Some((week_label, host, model, scope_opt)) = state else {
        return;
    };
    let roots = weekly_review::week_roots(store, &week_label).unwrap_or_default();
    if roots.len() > 1 {
        let sentence = weekly_review::duplicate_roots_sentence(&week_label);
        let source_hash = scope_opt.as_ref().map(|scope| scope.source_hash.clone());
        let _ = log_weekly_row(
            store,
            &week_label,
            lognotes_core::RunOutcome::Refused,
            false,
            &sentence,
            source_hash.as_deref(),
            0,
            0,
            Default::default(),
        );
        let sheet = weekly_hint_sheet(generation, &week_label, "", &sentence, &host, &model, false);
        queue_sheet(queue, sheet);
        worker.runs.remove(&active);
        worker.active = None;
        queue_store_state(queue, ai::store_state(store));
        return;
    }
    if let Some(run) = worker.runs.get_mut(&active) {
        run.old_root = roots.first().copied();
    }
    let Some(scope) = scope_opt else {
        return;
    };
    if scope.is_empty() {
        let sentence = weekly_review::empty_local_sentence(&week_label);
        let _ = log_weekly_row(
            store,
            &week_label,
            lognotes_core::RunOutcome::Empty,
            false,
            &sentence,
            Some(&scope.source_hash),
            0,
            0,
            Default::default(),
        );
        let sheet = if let Some(run) = worker.runs.get_mut(&active) {
            run.sentence = sentence;
            run.partial_notice = String::new();
            run.partial_always = false;
            run.sheet("result", "", "", "", false, "", false)
        } else {
            ai::sheet_closed()
        };
        queue_sheet(queue, sheet);
        worker.runs.remove(&active);
        worker.active = None;
        queue_store_state(queue, ai::store_state(store));
        return;
    }
    if let Some(run) = worker.runs.get_mut(&active) {
        run.sent = true;
    }
    let spawned = worker
        .runs
        .get(&active)
        .is_some_and(|run| spawn_weekly_provider(store, run, queue, tx, true));
    if !spawned {
        worker.runs.remove(&active);
        worker.active = None;
    }
}

fn weekly_draft_start(
    store: &Store,
    worker: &mut WeeklyWorker,
    generation: u64,
    accepted: &str,
    queue: &CxxQtThread<Journal>,
    tx: &Sender<Job>,
) {
    let Some(active) = worker.active else {
        return;
    };
    let call_id = worker.token();
    let Some(run) = worker.runs.get_mut(&active) else {
        return;
    };
    if run.generation != generation || run.proposal.is_none() || run.draft_call.is_some() {
        return;
    }
    let selection: BTreeSet<usize> = parse_accepted_indices(accepted);
    if selection.is_empty() {
        return;
    }
    run.draft_selection = Some(selection.clone());
    let confirm_on = lognotes_core::ai::settings::read_bool(
        store,
        lognotes_core::ai::settings::CONFIRM_KEY,
        true,
    )
    .unwrap_or(true);
    if confirm_on {
        let line = weekly_review::draft_confirm_line(
            &run.week.label,
            selection.len(),
            &run.host,
            &run.model,
        );
        let sheet = run.sheet("draft_confirm", &line, "", "", false, "Send draft", true);
        queue_sheet(queue, sheet);
        return;
    }
    run.draft_call = Some(call_id);
    if !spawn_weekly_draft(store, run, call_id, queue, tx) {
        run.draft_call = None;
    }
}

fn weekly_draft_send(
    store: &Store,
    worker: &mut WeeklyWorker,
    generation: u64,
    queue: &CxxQtThread<Journal>,
    tx: &Sender<Job>,
) {
    let Some(active) = worker.active else {
        return;
    };
    let call_id = worker.token();
    let Some(run) = worker.runs.get_mut(&active) else {
        return;
    };
    if run.generation != generation
        || run.proposal.is_none()
        || run.draft_selection.is_none()
        || run.draft_call.is_some()
    {
        return;
    }
    run.draft_call = Some(call_id);
    if !spawn_weekly_draft(store, run, call_id, queue, tx) {
        run.draft_call = None;
    }
}

fn weekly_draft_cancel(worker: &mut WeeklyWorker, generation: u64, queue: &CxxQtThread<Journal>) {
    let Some(active) = worker.active else {
        return;
    };
    let Some(run) = worker.runs.get_mut(&active) else {
        return;
    };
    if run.generation != generation || run.draft_call.is_some() {
        return;
    }
    run.draft_selection = None;
    let sheet = run.sheet("result", "", "", "", false, "", false);
    queue_sheet(queue, sheet);
}

fn weekly_draft_selection_changed(
    worker: &mut WeeklyWorker,
    generation: u64,
    queue: &CxxQtThread<Journal>,
) {
    let Some(active) = worker.active else {
        return;
    };
    let Some(run) = worker.runs.get_mut(&active) else {
        return;
    };
    if run.generation != generation {
        return;
    }
    if let Some(draft) = run.draft.as_mut()
        && !draft.stale
    {
        draft.stale = true;
        run.draft_revision = run.draft_revision.wrapping_add(1);
        let sheet = run.sheet("result", "", "", "", false, "", false);
        queue_sheet(queue, sheet);
    }
}

fn weekly_cancel(worker: &mut WeeklyWorker, generation: u64) {
    if let Some(active) = worker.active
        && worker
            .runs
            .get(&active)
            .is_some_and(|run| run.generation == generation)
    {
        worker.runs.remove(&active);
        worker.active = None;
    }
}

// ----- Project digest (#104) ---------------------------------------------------------------

#[derive(Default)]
struct ProjectDigestWorker {
    next_token: u64,
    runs: HashMap<u64, DigestRun>,
    active: Option<u64>,
    batch: Option<DigestBatch>,
}

impl ProjectDigestWorker {
    fn token(&mut self) -> u64 {
        self.next_token = self.next_token.wrapping_add(1).max(1);
        self.next_token
    }
}

#[derive(Clone)]
struct DigestRun {
    token: u64,
    generation: u64,
    page_id: i64,
    page_name: String,
    full: bool,
    scheduled: bool,
    sent: bool,
    kind: &'static str,
    settings: project_digest::ProjectDigestSettings,
    host: String,
    model: String,
    schedule_period: Option<String>,
    scope: Option<project_digest::ProjectDigestScope>,
    payload: Option<project_digest::DigestPayload>,
    proposal: Option<project_digest::ProjectDigestProposal>,
    run_id: Option<i64>,
    pending_id: Option<i64>,
    sentence: String,
    warning: Option<project_digest::DigestReplaceWarning>,
    stale: bool,
    empty_reply: bool,
    hint_error: Option<String>,
    confirm_line: String,
    confirm_back: bool,
    saved: Option<Box<DigestRun>>,
}

impl DigestRun {
    fn title(&self) -> String {
        format!("Project digest · {}", self.page_name)
    }

    fn proposal_ref(&self) -> Option<project_digest::ProjectDigestProposal> {
        if let Some(proposal) = &self.proposal {
            return Some(proposal.clone());
        }
        self.payload.as_ref().map(|payload| payload.proposal())
    }

    fn lines(&self) -> Vec<project_digest::DigestSheetLine> {
        if self.stale || self.empty_reply || self.hint_error.is_some() {
            return Vec::new();
        }
        self.proposal_ref()
            .map(|proposal| proposal.sheet_lines())
            .unwrap_or_default()
    }

    fn brief_line_indices(&self) -> Vec<usize> {
        self.lines()
            .into_iter()
            .filter(|line| {
                matches!(
                    line.target,
                    project_digest::DigestTarget::BriefCurrent(_)
                        | project_digest::DigestTarget::BriefDecisions(_)
                        | project_digest::DigestTarget::BriefOpen(_)
                )
            })
            .map(|line| line.index)
            .collect()
    }

    fn effective_deferred_notice(&self) -> String {
        if let Some(payload) = &self.payload {
            return payload.deferred_sentence().unwrap_or_default();
        }
        self.scope
            .as_ref()
            .and_then(|scope| scope.deferred_sentence())
            .unwrap_or_default()
    }

    fn effective_has_existing_brief(&self) -> bool {
        if let Some(payload) = &self.payload {
            return payload.existing_brief;
        }
        self.scope
            .as_ref()
            .is_some_and(|scope| scope.existing_brief)
    }

    fn effective_total_days(&self) -> usize {
        if let Some(payload) = &self.payload {
            return payload.total_days;
        }
        self.scope
            .as_ref()
            .map(|scope| scope.total_source_days)
            .unwrap_or(0)
    }

    fn effective_through(&self) -> String {
        if let Some(payload) = &self.payload {
            return payload.through.clone();
        }
        self.scope
            .as_ref()
            .map(|scope| scope.through.clone())
            .unwrap_or_default()
    }
}

fn digest_sheet_json(
    store: &Store,
    run: &DigestRun,
    generation: u64,
    mode: &str,
    error: &str,
    raw: &str,
    hint: bool,
    pending_meta: Option<ai::PendingSheetMeta>,
    extra_action_text: &str,
    close_enabled: bool,
    close_disabled_reason: &str,
    batch: Option<serde_json::Value>,
) -> String {
    let lines = run.lines();
    let brief_line_indices = run.brief_line_indices();
    let proposal = run.proposal_ref();
    let dropped = proposal.as_ref().map(|p| p.dropped).unwrap_or(0);
    let capped_output = proposal.as_ref().map(|p| p.capped_output).unwrap_or(0);
    let truncated_input = proposal
        .as_ref()
        .map(|p| p.truncated_input)
        .unwrap_or_default();
    let warning_text = run
        .warning
        .as_ref()
        .filter(|_| !run.stale && !run.empty_reply)
        .map(|warning| warning.sentence(&run.page_name))
        .unwrap_or_default();
    let accept_confirm_label = if run.warning.is_some() && !run.stale && !run.empty_reply {
        project_digest::REPLACE_CONFIRM_LABEL
    } else {
        ""
    };
    let stale_sentence =
        "The digest or its sources changed since this sheet was prepared; re-run the refresh.";
    let sentence = if run.stale && mode == "result" {
        stale_sentence
    } else if run.hint_error.is_some() && mode == "error" {
        ""
    } else {
        run.sentence.as_str()
    };
    let confirm_send_label = if run.full {
        "Send full re-synthesis"
    } else {
        "Send"
    };
    let deferred_notice = run.effective_deferred_notice();
    let title = run.title();
    let full_warning = if run.full && !run.stale && !run.empty_reply && mode == "confirm" {
        run.scope
            .as_ref()
            .map(|scope| scope.full_confirm_warning())
            .unwrap_or_default()
    } else {
        String::new()
    };
    let _ = store;
    ai::ProjectDigestSheetView {
        kind: run.kind,
        generation,
        title: title.as_str(),
        page_name: run.page_name.as_str(),
        full_warning: full_warning.as_str(),
        mode,
        sentence,
        confirm_line: &run.confirm_line,
        confirm_send_label,
        confirm_back: run.confirm_back,
        error: if mode == "error" { error } else { "" },
        raw: if mode == "error" { raw } else { "" },
        hint,
        full: run.full,
        lines: &lines,
        dropped,
        capped_output,
        truncated_input,
        warning_text: &warning_text,
        accept_confirm_label,
        stale: run.stale,
        stale_sentence,
        empty_reply: run.empty_reply,
        deferred_notice: &deferred_notice,
        has_existing_brief: run.effective_has_existing_brief(),
        brief_off: !run.settings.brief,
        brief_line_indices: &brief_line_indices,
        total_days: run.effective_total_days(),
        pending_id: run.pending_id,
        pending_meta: pending_meta.as_ref(),
        extra_action_text,
        extra_action_enabled: true,
        close_enabled,
        close_disabled_reason,
        host: &run.host,
        model: &run.model,
        batch,
        batch_confirm: false,
    }
    .to_json()
}

fn digest_hint_sheet(
    store: &Store,
    generation: u64,
    page_name: &str,
    sentence: &str,
    host: &str,
    model: &str,
) -> String {
    let run = DigestRun {
        token: 0,
        generation,
        page_id: 0,
        page_name: page_name.to_string(),
        full: false,
        scheduled: false,
        sent: false,
        kind: "",
        settings: project_digest::ProjectDigestSettings::default(),
        host: host.to_string(),
        model: model.to_string(),
        schedule_period: None,
        scope: None,
        payload: None,
        proposal: None,
        run_id: None,
        pending_id: None,
        sentence: String::new(),
        warning: None,
        stale: false,
        empty_reply: false,
        hint_error: Some(sentence.to_string()),
        confirm_line: String::new(),
        confirm_back: false,
        saved: None,
    };
    let mut value: serde_json::Value = serde_json::from_str(&digest_sheet_json(
        store, &run, generation, "error", sentence, "", true, None, "", true, "", None,
    ))
    .unwrap_or_else(|_| serde_json::json!({"active": false}));
    if let Some(object) = value.as_object_mut() {
        object.insert(
            "title".to_string(),
            serde_json::json!(format!("Project digest · {page_name}")),
        );
    }
    value.to_string()
}

fn digest_provider_config(store: &Store) -> Result<lognotes_core::Config, String> {
    let Some(path) = ai::config_path() else {
        return Err("no data folder is configured".to_string());
    };
    let config = lognotes_core::Config::load(&path).map_err(|error| error.to_string())?;
    let feature_settings = lognotes_core::ai::feature_by_id(project_digest::FEATURE_ID)
        .and_then(|feature| lognotes_core::ai::settings::load_feature(store, &feature).ok());
    Ok(config
        .with_model(
            feature_settings
                .as_ref()
                .map(|settings| settings.model.as_str()),
        )
        .with_feature_session(
            feature_settings
                .as_ref()
                .map(|settings| settings.session_id.as_str()),
        ))
}

fn digest_current_slot(store: &Store) -> Option<String> {
    let feature = lognotes_core::ai::feature_by_id(project_digest::FEATURE_ID)?;
    let settings = lognotes_core::ai::settings::load_feature(store, &feature).ok()?;
    let mode = settings
        .schedule
        .as_ref()
        .map(|schedule| schedule.mode)
        .unwrap_or(lognotes_core::ai::ScheduleMode::Manual);
    let cadence = if mode == lognotes_core::ai::ScheduleMode::Daily {
        lognotes_core::ai::Cadence::Daily
    } else {
        lognotes_core::ai::Cadence::Weekly
    };
    let local_now = chrono::Local::now().naive_local();
    let slot_date = settings
        .schedule
        .as_ref()
        .and_then(|schedule| schedule.latest_slot_date(local_now))
        .unwrap_or_else(|| local_now.date());
    Some(lognotes_core::ai::schedule_period(cadence, slot_date))
}

#[allow(clippy::too_many_arguments)]
fn record_digest_row(
    store: &mut Store,
    page_id: i64,
    period: &str,
    schedule_period: Option<&str>,
    outcome: lognotes_core::RunOutcome,
    billed: bool,
    sentence: &str,
    dropped: usize,
    capped_output: usize,
    truncated: lognotes_core::TruncatedInput,
    source_hash: Option<&str>,
    output_hash: Option<&str>,
) -> lognotes_core::Result<i64> {
    store.record_ai_run(&lognotes_core::NewRunLog {
        feature: project_digest::FEATURE_ID,
        period,
        schedule_period,
        subject_id: Some(page_id),
        started_at: None,
        outcome,
        billed,
        sentence,
        dropped,
        capped_output,
        truncated_input_blocks: truncated.blocks,
        truncated_input_days: truncated.days,
        source_hash,
        output_hash,
    })
}

fn log_digest_refusal(
    store: &mut Store,
    page_id: Option<i64>,
    period: &str,
    schedule_period: Option<&str>,
    detail: &str,
    source_hash: Option<&str>,
) {
    let _ = store.record_ai_run(&lognotes_core::NewRunLog {
        feature: project_digest::FEATURE_ID,
        period,
        schedule_period,
        subject_id: page_id,
        started_at: None,
        outcome: lognotes_core::RunOutcome::Refused,
        billed: false,
        sentence: detail,
        dropped: 0,
        capped_output: 0,
        truncated_input_blocks: 0,
        truncated_input_days: 0,
        source_hash,
        output_hash: None,
    });
}

fn log_digest_local_empty(
    store: &mut Store,
    page_id: i64,
    period: &str,
    schedule_period: Option<&str>,
    detail: &str,
    source_hash: &str,
) {
    let _ = record_digest_row(
        store,
        page_id,
        period,
        schedule_period,
        lognotes_core::RunOutcome::Empty,
        false,
        detail,
        0,
        0,
        Default::default(),
        Some(source_hash),
        None,
    );
}

fn digest_refusal_detail(sentence: &str, budget_kib: u32) -> String {
    if sentence.contains("more than one") {
        "refused, duplicate digest sections".to_string()
    } else if sentence.contains("budget") {
        format!("refused, over the {budget_kib} KiB budget")
    } else {
        "refused".to_string()
    }
}

fn duplicate_digest_hint(page_name: &str) -> String {
    format!(
        "There is more than one “Agent digest (auto-generated)” section on {page_name}. Delete the extra ones, then refresh again; nothing was written."
    )
}

fn project_digest_error_hint(page_name: &str, error: &str) -> Option<String> {
    if error.contains("Agent digest (auto-generated)") || error.contains("agent digest") {
        return Some(duplicate_digest_hint(page_name));
    }
    None
}

fn digest_provider_available(store: &Store) -> bool {
    let Some(feature) = lognotes_core::ai::feature_by_id(project_digest::FEATURE_ID) else {
        return false;
    };
    lognotes_core::ai::settings::feature_active(store, &feature).unwrap_or(false)
        && ai::provider_view().status == "valid"
}

fn spawn_digest_provider(
    store: &Store,
    run: &DigestRun,
    queue: &CxxQtThread<Journal>,
    tx: &Sender<Job>,
) -> bool {
    let Some(scope) = run.scope.as_ref() else {
        return false;
    };
    let config = match digest_provider_config(store) {
        Ok(config) => config,
        Err(_) => return false,
    };
    let language = lognotes_core::ai::settings::load(store)
        .map(|settings| settings.language)
        .unwrap_or(lognotes_core::ai::Language::Auto);
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let Some(request) = lognotes_core::ai::feature_request(
        project_digest::FEATURE_ID,
        &config,
        language,
        &today,
        &scope.text,
    ) else {
        return false;
    };
    let token = run.token;
    let tx = tx.clone();
    let queue = queue.clone();
    std::thread::spawn(move || {
        let call = match lognotes_core::ai::complete(&config, &request) {
            Ok(reply) => ProviderCall::Ok(reply),
            Err(error) => ProviderCall::Fetch {
                sentence: error.note(),
                raw: error.raw().to_string(),
            },
        };
        let _ = tx.send(Job::DigestFinish { token, call, queue });
    });
    true
}

fn digest_settings_for(store: &Store) -> project_digest::ProjectDigestSettings {
    project_digest::ProjectDigestSettings::from_store(store).unwrap_or_default()
}

fn make_digest_run(
    worker: &mut ProjectDigestWorker,
    generation: u64,
    page_id: i64,
    page_name: &str,
    full: bool,
    scheduled: bool,
    settings: project_digest::ProjectDigestSettings,
    host: &str,
    model: &str,
    scope: project_digest::ProjectDigestScope,
    schedule_period: Option<String>,
) -> DigestRun {
    let token = worker.token();
    let confirm_line = scope.confirm_line(host, model);
    DigestRun {
        token,
        generation,
        page_id,
        page_name: page_name.to_string(),
        full,
        scheduled,
        sent: false,
        kind: "manual",
        settings,
        host: host.to_string(),
        model: model.to_string(),
        schedule_period,
        scope: Some(scope),
        payload: None,
        proposal: None,
        run_id: None,
        pending_id: None,
        sentence: String::new(),
        warning: None,
        stale: false,
        empty_reply: false,
        hint_error: None,
        confirm_line,
        confirm_back: false,
        saved: None,
    }
}

fn queue_note_and_announce(
    queue: &CxxQtThread<Journal>,
    note: Option<String>,
    announce: Option<String>,
) {
    if note.is_none() && announce.is_none() {
        return;
    }
    let queue = queue.clone();
    let _ = queue.queue(move |mut journal: Pin<&mut Journal>| {
        if let Some(text) = note {
            journal.as_mut().set_note(QString::from(text.as_str()));
        }
        if let Some(text) = announce {
            journal.as_mut().apply_ai_announce(text);
        }
    });
}

fn start_digest_manual(
    store: &mut Store,
    worker: &mut ProjectDigestWorker,
    generation: u64,
    page_name: &str,
    full: bool,
    queue: &CxxQtThread<Journal>,
    tx: &Sender<Job>,
) {
    if !digest_provider_available(store) {
        return;
    }
    let settings = digest_settings_for(store);
    let auto_incremental = settings.mode == project_digest::DigestMode::Auto && !full;
    let slot = digest_current_slot(store);
    let (host, model) = ai::feature_destination(store, project_digest::FEATURE_ID);
    let Some(page) = store.page_by_name(page_name).ok().flatten() else {
        let sentence = format!("{page_name} no longer exists.");
        log_digest_refusal(
            store,
            None,
            slot.as_deref().unwrap_or(""),
            slot.as_deref(),
            "refused, missing page",
            None,
        );
        if auto_incremental {
            queue_note_and_announce(queue, Some(sentence.clone()), Some(sentence));
        } else {
            queue_sheet(
                queue,
                digest_hint_sheet(store, generation, page_name, &sentence, &host, &model),
            );
        }
        queue_store_state(queue, ai::store_state(store));
        return;
    };
    if page.kind != lognotes_core::PageKind::Page {
        let sentence = "A journal day has no project digest; refresh a named project page instead.";
        log_digest_refusal(
            store,
            Some(page.id),
            slot.as_deref().unwrap_or(""),
            slot.as_deref(),
            "refused, journal day target",
            None,
        );
        if auto_incremental {
            queue_note_and_announce(
                queue,
                Some(sentence.to_string()),
                Some(sentence.to_string()),
            );
        } else {
            queue_sheet(
                queue,
                digest_hint_sheet(store, generation, &page.name, sentence, &host, &model),
            );
        }
        queue_store_state(queue, ai::store_state(store));
        return;
    }
    if store.board_by_name(&page.name).ok().flatten().is_some() {
        let sentence = "A board has no project digest; refresh a named project page instead.";
        log_digest_refusal(
            store,
            Some(page.id),
            slot.as_deref().unwrap_or(""),
            slot.as_deref(),
            "refused, board target",
            None,
        );
        if auto_incremental {
            queue_note_and_announce(
                queue,
                Some(sentence.to_string()),
                Some(sentence.to_string()),
            );
        } else {
            queue_sheet(
                queue,
                digest_hint_sheet(store, generation, &page.name, sentence, &host, &model),
            );
        }
        queue_store_state(queue, ai::store_state(store));
        return;
    }
    if let Err(error) = store.check_generated_section_headings(page.id) {
        let message = error.to_string();
        let sentence =
            project_digest_error_hint(&page.name, &message).unwrap_or_else(|| message.clone());
        let detail = if sentence.contains("more than one") {
            "refused, duplicate digest sections".to_string()
        } else {
            format!("refused, {message}")
        };
        log_digest_refusal(
            store,
            Some(page.id),
            slot.as_deref().unwrap_or(""),
            slot.as_deref(),
            &detail,
            None,
        );
        if auto_incremental {
            queue_note_and_announce(queue, Some(sentence.clone()), Some(sentence));
        } else {
            queue_sheet(
                queue,
                digest_hint_sheet(store, generation, &page.name, &sentence, &host, &model),
            );
        }
        queue_store_state(queue, ai::store_state(store));
        return;
    }
    let assembly =
        match project_digest::ProjectDigestScope::assemble(store, &page.name, full, &settings) {
            Ok(assembly) => assembly,
            Err(error) => {
                let message = error.to_string();
                let sentence = project_digest_error_hint(&page.name, &message)
                    .unwrap_or_else(|| message.clone());
                let detail = if sentence.contains("more than one") {
                    "refused, duplicate digest sections".to_string()
                } else {
                    format!("refused, {message}")
                };
                log_digest_refusal(
                    store,
                    Some(page.id),
                    slot.as_deref().unwrap_or(""),
                    slot.as_deref(),
                    &detail,
                    None,
                );
                if auto_incremental {
                    queue_note_and_announce(queue, Some(sentence.clone()), Some(sentence));
                } else {
                    queue_sheet(
                        queue,
                        digest_hint_sheet(store, generation, &page.name, &sentence, &host, &model),
                    );
                }
                queue_store_state(queue, ai::store_state(store));
                return;
            }
        };
    match assembly {
        project_digest::ProjectDigestAssembly::Refused(stop) => {
            let detail = digest_refusal_detail(&stop.sentence, stop.budget_kib);
            let period = slot.as_deref().unwrap_or("");
            log_digest_refusal(
                store,
                Some(page.id),
                period,
                slot.as_deref(),
                &detail,
                stop.source_hash.as_deref(),
            );
            if auto_incremental {
                queue_note_and_announce(queue, Some(stop.sentence.clone()), Some(stop.sentence));
            } else {
                queue_sheet(
                    queue,
                    digest_hint_sheet(store, generation, &page.name, &stop.sentence, &host, &model),
                );
            }
            queue_store_state(queue, ai::store_state(store));
        }
        project_digest::ProjectDigestAssembly::NothingNew(nothing) => {
            let detail = project_digest::nothing_new_detail(
                nothing.last_consolidated.as_deref(),
                &page.name,
            );
            let period = nothing
                .last_consolidated
                .clone()
                .unwrap_or_else(|| slot.clone().unwrap_or_default());
            log_digest_local_empty(
                store,
                page.id,
                &period,
                slot.as_deref(),
                &detail,
                &nothing.source_hash,
            );
            if auto_incremental {
                let note = match nothing.last_consolidated.as_deref() {
                    Some(last) => format!("Nothing new for {} since {last}.", page.name),
                    None => format!("Nothing new for {}.", page.name),
                };
                queue_note_and_announce(queue, Some(note.clone()), Some(note));
                queue_store_state(queue, ai::store_state(store));
                return;
            }
            let mut run = DigestRun {
                token: 0,
                generation,
                page_id: page.id,
                page_name: page.name.clone(),
                full,
                scheduled: false,
                sent: false,
                kind: "",
                settings,
                host,
                model,
                schedule_period: slot,
                scope: None,
                payload: None,
                proposal: None,
                run_id: None,
                pending_id: None,
                sentence: nothing.sentence,
                warning: None,
                stale: false,
                empty_reply: false,
                hint_error: None,
                confirm_line: String::new(),
                confirm_back: false,
                saved: None,
            };
            run.kind = "";
            queue_sheet(
                queue,
                digest_sheet_json(
                    store, &run, generation, "result", "", "", false, None, "", true, "", None,
                ),
            );
            queue_store_state(queue, ai::store_state(store));
        }
        project_digest::ProjectDigestAssembly::Ready(scope) => {
            if full
                && let Some(current) = scope.last_consolidated.as_deref()
                && scope.through.as_str() < current
            {
                let sentence = format!(
                    "Full re-synthesis would move Last consolidated back from {current} to {}; nothing was sent.",
                    scope.through
                );
                log_digest_refusal(
                    store,
                    Some(page.id),
                    &scope.through,
                    slot.as_deref(),
                    "refused, marker would move backwards",
                    Some(&scope.source_hash),
                );
                queue_sheet(
                    queue,
                    digest_hint_sheet(store, generation, &page.name, &sentence, &host, &model),
                );
                queue_store_state(queue, ai::store_state(store));
                return;
            }
            let run = make_digest_run(
                worker,
                generation,
                page.id,
                &page.name,
                full,
                false,
                settings.clone(),
                &host,
                &model,
                scope,
                slot,
            );
            let token = run.token;
            worker.runs.insert(token, run);
            let confirm_on = lognotes_core::ai::settings::read_bool(
                store,
                lognotes_core::ai::settings::CONFIRM_KEY,
                true,
            )
            .unwrap_or(true);
            let auto_mode = settings.mode == project_digest::DigestMode::Auto;
            let needs_confirm = full || (!auto_mode && confirm_on);
            if !needs_confirm && auto_mode && !full {
                if let Some(run) = worker.runs.get_mut(&token) {
                    run.sent = true;
                }
                let note = format!("Refreshing {}…", page.name);
                queue_note_and_announce(queue, Some(note.clone()), Some(note));
                let spawned = worker
                    .runs
                    .get(&token)
                    .is_some_and(|run| spawn_digest_provider(store, run, queue, tx));
                if !spawned {
                    worker.runs.remove(&token);
                }
            } else if needs_confirm {
                worker.active = Some(token);
                if let Some(run) = worker.runs.get(&token) {
                    queue_sheet(
                        queue,
                        digest_sheet_json(
                            store, run, generation, "confirm", "", "", false, None, "", true, "",
                            None,
                        ),
                    );
                }
            } else {
                worker.active = Some(token);
                if let Some(run) = worker.runs.get_mut(&token) {
                    run.sent = true;
                    queue_sheet(
                        queue,
                        digest_sheet_json(
                            store, run, generation, "busy", "", "", false, None, "", true, "", None,
                        ),
                    );
                }
                let spawned = worker
                    .runs
                    .get(&token)
                    .is_some_and(|run| spawn_digest_provider(store, run, queue, tx));
                if !spawned {
                    worker.runs.remove(&token);
                    worker.active = None;
                }
            }
        }
    }
}

fn digest_confirm_to_full(
    store: &mut Store,
    worker: &mut ProjectDigestWorker,
    generation: u64,
    queue: &CxxQtThread<Journal>,
) {
    let Some(active) = worker.active else {
        return;
    };
    let Some(run) = worker.runs.get(&active) else {
        return;
    };
    if run.generation != generation {
        return;
    }
    if run.sent && run.payload.is_none() {
        return;
    }
    let page_id = run.page_id;
    let page_name = run.page_name.clone();
    let settings = digest_settings_for(store);
    let (host, model) = ai::feature_destination(store, project_digest::FEATURE_ID);
    let slot = run.schedule_period.clone();
    match project_digest::ProjectDigestScope::assemble(store, &page_name, true, &settings) {
        Ok(project_digest::ProjectDigestAssembly::Ready(scope)) => {
            if let Some(current) = scope.last_consolidated.as_deref()
                && scope.through.as_str() < current
            {
                let sentence = format!(
                    "Full re-synthesis would move Last consolidated back from {current} to {}; nothing was sent.",
                    scope.through
                );
                log_digest_refusal(
                    store,
                    Some(page_id),
                    &scope.through,
                    slot.as_deref(),
                    "refused, marker would move backwards",
                    Some(&scope.source_hash),
                );
                worker.runs.remove(&active);
                worker.active = None;
                queue_sheet(
                    queue,
                    digest_hint_sheet(store, generation, &page_name, &sentence, &host, &model),
                );
                queue_store_state(queue, ai::store_state(store));
                return;
            }
            let confirm_line = scope.confirm_line(&host, &model);
            if let Some(run) = worker.runs.get_mut(&active) {
                let previous = run.clone();
                run.full = true;
                run.settings = settings;
                run.scope = Some(scope);
                run.confirm_line = confirm_line;
                if run.payload.is_some() {
                    run.saved = Some(Box::new(previous));
                    run.payload = None;
                    run.proposal = None;
                    run.pending_id = None;
                    run.run_id = None;
                    run.kind = "manual";
                    run.scheduled = false;
                    run.sentence = String::new();
                    run.warning = None;
                    run.stale = false;
                    run.empty_reply = false;
                    run.sent = false;
                    run.confirm_back = true;
                }
                queue_sheet(
                    queue,
                    digest_sheet_json(
                        store, run, generation, "confirm", "", "", false, None, "", true, "", None,
                    ),
                );
            }
        }
        Ok(project_digest::ProjectDigestAssembly::Refused(stop)) => {
            log_digest_refusal(
                store,
                Some(page_id),
                slot.as_deref().unwrap_or(""),
                slot.as_deref(),
                &digest_refusal_detail(&stop.sentence, stop.budget_kib),
                stop.source_hash.as_deref(),
            );
            worker.runs.remove(&active);
            worker.active = None;
            queue_sheet(
                queue,
                digest_hint_sheet(store, generation, &page_name, &stop.sentence, &host, &model),
            );
            queue_store_state(queue, ai::store_state(store));
        }
        Ok(project_digest::ProjectDigestAssembly::NothingNew(nothing)) => {
            let detail = project_digest::nothing_new_detail(
                nothing.last_consolidated.as_deref(),
                &page_name,
            );
            log_digest_local_empty(
                store,
                page_id,
                &slot.clone().unwrap_or_default(),
                slot.as_deref(),
                &detail,
                &nothing.source_hash,
            );
            if let Some(run) = worker.runs.get_mut(&active) {
                run.full = false;
                run.scope = None;
                run.sentence = nothing.sentence;
            }
            if let Some(run) = worker.runs.get(&active) {
                queue_sheet(
                    queue,
                    digest_sheet_json(
                        store, run, generation, "result", "", "", false, None, "", true, "", None,
                    ),
                );
            }
            queue_store_state(queue, ai::store_state(store));
            worker.runs.remove(&active);
            worker.active = None;
        }
        Err(error) => {
            let message = error.to_string();
            let sentence = project_digest_error_hint(&page_name, &message).unwrap_or(message);
            queue_sheet(
                queue,
                digest_hint_sheet(store, generation, &page_name, &sentence, &host, &model),
            );
        }
    }
}

fn digest_send(
    store: &mut Store,
    worker: &mut ProjectDigestWorker,
    generation: u64,
    queue: &CxxQtThread<Journal>,
    tx: &Sender<Job>,
) {
    let Some(active) = worker.active else {
        return;
    };
    let ready = worker
        .runs
        .get(&active)
        .is_some_and(|run| run.generation == generation && !run.sent && run.scope.is_some());
    if !ready {
        return;
    }
    let saved_pending = worker
        .runs
        .get(&active)
        .and_then(|run| run.saved.as_ref())
        .and_then(|saved| saved.pending_id);
    if let Some(pending_id) = saved_pending {
        let _ = store.discard_ai_pending_run(pending_id);
    }
    if let Some(run) = worker.runs.get_mut(&active) {
        run.sent = true;
        queue_sheet(
            queue,
            digest_sheet_json(
                store, run, generation, "busy", "", "", false, None, "", true, "", None,
            ),
        );
    }
    let page_name = worker
        .runs
        .get(&active)
        .map(|run| run.page_name.clone())
        .unwrap_or_default();
    let spawned = worker
        .runs
        .get(&active)
        .is_some_and(|run| spawn_digest_provider(store, run, queue, tx));
    if !spawned {
        worker.runs.remove(&active);
        worker.active = None;
        queue_sheet(
            queue,
            digest_hint_sheet(
                store,
                generation,
                &page_name,
                "No provider configured.",
                "",
                "",
            ),
        );
    }
}

fn finish_digest_provider(
    store: &mut Store,
    worker: &mut ProjectDigestWorker,
    token: u64,
    call: ProviderCall,
    queue: &CxxQtThread<Journal>,
) -> bool {
    let Some(mut run) = worker.runs.remove(&token) else {
        return false;
    };
    let scheduled = run.scheduled;
    let sheet_active = worker.active == Some(token);
    if scheduled && !digest_provider_available(store) {
        return false;
    }
    let Some(scope) = run.scope.take() else {
        return false;
    };
    let page_id = run.page_id;
    let page_name = run.page_name.clone();
    let auto_mode = run.settings.mode == project_digest::DigestMode::Auto;
    let through = scope.through.clone();
    let slot = run.schedule_period.clone();
    let source_hash = scope.source_hash.clone();
    let mut needs_snapshot = false;

    match call {
        ProviderCall::Ok(reply) => {
            match project_digest::validate_reply(&reply, &scope, &run.settings) {
                Err(error) => {
                    let raw = truncate_raw(&reply);
                    let failure = lognotes_core::ai::FetchError::Malformed {
                        detail: error.to_string(),
                        raw: raw.clone(),
                    };
                    let sentence = failure.note();
                    let _ = record_digest_row(
                        store,
                        page_id,
                        &through,
                        slot.as_deref(),
                        lognotes_core::RunOutcome::Failure,
                        true,
                        &sentence,
                        0,
                        0,
                        scope.truncated_input,
                        Some(&source_hash),
                        None,
                    );
                    if sheet_active {
                        run.sentence = sentence.clone();
                        run.hint_error = Some(sentence.clone());
                        worker.runs.insert(token, run);
                        worker.active = Some(token);
                        if let Some(run) = worker.runs.get(&token) {
                            queue_sheet(
                                queue,
                                digest_sheet_json(
                                    store,
                                    run,
                                    run.generation,
                                    "error",
                                    &sentence,
                                    &raw,
                                    false,
                                    None,
                                    "",
                                    true,
                                    "",
                                    None,
                                ),
                            );
                        }
                    } else if scheduled {
                        queue_store_state(queue, ai::store_state(store));
                    } else {
                        let note = sentence.clone();
                        queue_note_and_announce(queue, Some(note.clone()), Some(note));
                    }
                    if sheet_active {
                        worker.runs.remove(&token);
                        worker.active = None;
                    }
                    queue_store_state(queue, ai::store_state(store));
                    return needs_snapshot;
                }
                Ok(proposal) => {
                    if proposal.is_empty() {
                        let sentence = scope.empty_sentence();
                        let payload = project_digest::DigestPayload::from_result(
                            &scope, &proposal, &sentence,
                        );
                        let detail = project_digest::empty_detail(scope.source_days_count());
                        if let Ok(run_id) = record_digest_row(
                            store,
                            page_id,
                            &through,
                            slot.as_deref(),
                            lognotes_core::RunOutcome::Empty,
                            true,
                            &detail,
                            proposal.dropped,
                            proposal.capped_output,
                            proposal.truncated_input,
                            Some(&source_hash),
                            None,
                        ) {
                            run.run_id = Some(run_id);
                            if scheduled || auto_mode {
                                let encoded = payload.encode();
                                let created_at = ai::now_utc_string();
                                if let Ok(pending_id) =
                                    store.create_ai_pending_run(&lognotes_core::NewPendingRun {
                                        run_id,
                                        feature: project_digest::FEATURE_ID,
                                        period: &through,
                                        subject_id: Some(page_id),
                                        payload: &encoded,
                                        created_at: Some(&created_at),
                                        expires_at: None,
                                    })
                                {
                                    run.pending_id = Some(pending_id);
                                }
                            }
                        }
                        run.payload = Some(payload);
                        run.proposal = Some(proposal);
                        run.sentence = sentence;
                        run.stale = false;
                        run.empty_reply = true;
                        run.scope = None;
                        if sheet_active {
                            worker.runs.insert(token, run);
                            worker.active = Some(token);
                            if let Some(run) = worker.runs.get(&token) {
                                queue_sheet(
                                    queue,
                                    digest_sheet_json(
                                        store,
                                        run,
                                        run.generation,
                                        "result",
                                        "",
                                        "",
                                        false,
                                        None,
                                        &run_advance_label(run),
                                        true,
                                        "",
                                        None,
                                    ),
                                );
                            }
                        }
                        queue_store_state(queue, ai::store_state(store));
                        return needs_snapshot;
                    }

                    let payload_sentence = scope.result_sentence();
                    let payload = project_digest::DigestPayload::from_result(
                        &scope,
                        &proposal,
                        &payload_sentence,
                    );
                    let stale = project_digest::payload_is_stale(store, &payload);
                    let warnings = if !stale
                        && (proposal.has_brief()
                            || !proposal.timeline.is_empty()
                            || scope.existing_brief)
                    {
                        project_digest::replacement_warning(
                            store,
                            page_id,
                            &page_name,
                            true,
                            scope.existing_brief,
                            &scope.existing_timeline,
                        )
                        .ok()
                        .flatten()
                    } else {
                        None
                    };
                    if auto_mode {
                        if stale {
                            let sentence = "Nothing was written: the digest or its sources changed; run the refresh again.".to_string();
                            let _ = record_digest_row(
                                store,
                                page_id,
                                &through,
                                slot.as_deref(),
                                lognotes_core::RunOutcome::Failure,
                                true,
                                &sentence,
                                proposal.dropped,
                                proposal.capped_output,
                                proposal.truncated_input,
                                Some(&source_hash),
                                None,
                            );
                            if sheet_active {
                                worker.runs.insert(token, run);
                                worker.active = Some(token);
                                if let Some(run) = worker.runs.get_mut(&token) {
                                    run.stale = true;
                                    run.payload = Some(payload);
                                    run.sentence = sentence.clone();
                                    queue_sheet(
                                        queue,
                                        digest_sheet_json(
                                            store,
                                            run,
                                            run.generation,
                                            "result",
                                            "",
                                            "",
                                            false,
                                            None,
                                            "Refresh again",
                                            true,
                                            "",
                                            None,
                                        ),
                                    );
                                }
                            } else if !scheduled {
                                queue_note_and_announce(
                                    queue,
                                    Some(sentence.clone()),
                                    Some(sentence),
                                );
                            }
                            queue_store_state(queue, ai::store_state(store));
                            return false;
                        }
                        match apply_digest_auto(
                            store,
                            &page_id,
                            &page_name,
                            &proposal,
                            &payload,
                            slot.as_deref(),
                            queue,
                            !scheduled,
                        ) {
                            Ok(applied_snapshot) => {
                                needs_snapshot |= applied_snapshot;
                                if sheet_active {
                                    worker.active = None;
                                    queue_sheet(queue, ai::sheet_closed());
                                }
                            }
                            Err(sentence) => {
                                if sheet_active {
                                    run.sentence = sentence.clone();
                                    run.hint_error = Some(sentence.clone());
                                    worker.runs.insert(token, run);
                                    worker.active = Some(token);
                                    if let Some(run) = worker.runs.get(&token) {
                                        queue_sheet(
                                            queue,
                                            digest_sheet_json(
                                                store,
                                                run,
                                                run.generation,
                                                "error",
                                                &sentence,
                                                "",
                                                false,
                                                None,
                                                "",
                                                true,
                                                "",
                                                None,
                                            ),
                                        );
                                    }
                                    worker.runs.remove(&token);
                                    worker.active = None;
                                }
                            }
                        }
                        queue_store_state(queue, ai::store_state(store));
                        return needs_snapshot;
                    }

                    if stale {
                        let sentence = "Nothing was written: the digest or its sources changed; run the refresh again.";
                        let _ = record_digest_row(
                            store,
                            page_id,
                            &through,
                            slot.as_deref(),
                            lognotes_core::RunOutcome::Failure,
                            true,
                            sentence,
                            proposal.dropped,
                            proposal.capped_output,
                            proposal.truncated_input,
                            Some(&source_hash),
                            None,
                        );
                        run.run_id = None;
                        run.pending_id = None;
                        run.payload = Some(payload);
                        run.proposal = Some(proposal);
                        run.sentence = sentence.to_string();
                        run.warning = None;
                        run.stale = true;
                        run.empty_reply = false;
                        run.scope = None;
                        if sheet_active {
                            worker.runs.insert(token, run);
                            worker.active = Some(token);
                            if let Some(run) = worker.runs.get(&token) {
                                queue_sheet(
                                    queue,
                                    digest_sheet_json(
                                        store,
                                        run,
                                        run.generation,
                                        "result",
                                        "",
                                        "",
                                        false,
                                        None,
                                        "Refresh again",
                                        true,
                                        "",
                                        None,
                                    ),
                                );
                            }
                        } else if !scheduled {
                            queue_note_and_announce(
                                queue,
                                Some(sentence.to_string()),
                                Some(sentence.to_string()),
                            );
                        }
                        queue_store_state(queue, ai::store_state(store));
                        return false;
                    }

                    let applied_deferred = payload.deferred_days;
                    let applied_sentence = project_digest::applied_detail(
                        &through,
                        proposal.tasks.len(),
                        proposal.closes.len(),
                        applied_deferred,
                    );
                    let run_id = match record_digest_row(
                        store,
                        page_id,
                        &through,
                        slot.as_deref(),
                        lognotes_core::RunOutcome::Success,
                        true,
                        &applied_sentence,
                        proposal.dropped,
                        proposal.capped_output,
                        proposal.truncated_input,
                        Some(&source_hash),
                        None,
                    ) {
                        Ok(id) => id,
                        Err(_) => return false,
                    };
                    run.run_id = Some(run_id);
                    run.payload = Some(payload.clone());
                    run.proposal = Some(proposal.clone());
                    run.sentence = payload_sentence;
                    run.warning = warnings;
                    run.stale = stale;
                    run.empty_reply = false;
                    run.scope = None;
                    if scheduled {
                        let encoded = payload.encode();
                        let created_at = ai::now_utc_string();
                        if let Ok(pending_id) =
                            store.create_ai_pending_run(&lognotes_core::NewPendingRun {
                                run_id,
                                feature: project_digest::FEATURE_ID,
                                period: &through,
                                subject_id: Some(page_id),
                                payload: &encoded,
                                created_at: Some(&created_at),
                                expires_at: None,
                            })
                        {
                            run.pending_id = Some(pending_id);
                        }
                        queue_store_state(queue, ai::store_state(store));
                        return false;
                    }
                    if sheet_active {
                        worker.runs.insert(token, run);
                        worker.active = Some(token);
                        if let Some(run) = worker.runs.get(&token) {
                            let extra = if run.stale {
                                "Refresh again".to_string()
                            } else if !run.full {
                                "Full re-synthesis…".to_string()
                            } else {
                                String::new()
                            };
                            queue_sheet(
                                queue,
                                digest_sheet_json(
                                    store,
                                    run,
                                    run.generation,
                                    "result",
                                    "",
                                    "",
                                    false,
                                    None,
                                    &extra,
                                    true,
                                    "",
                                    None,
                                ),
                            );
                        }
                    }
                    queue_store_state(queue, ai::store_state(store));
                }
            }
        }
        ProviderCall::Fetch { sentence, raw } => {
            let _ = record_digest_row(
                store,
                page_id,
                &through,
                slot.as_deref(),
                lognotes_core::RunOutcome::Failure,
                true,
                &sentence,
                0,
                0,
                scope.truncated_input,
                Some(&source_hash),
                None,
            );
            if sheet_active {
                run.sentence = sentence.clone();
                worker.runs.insert(token, run);
                worker.active = Some(token);
                if let Some(run) = worker.runs.get(&token) {
                    queue_sheet(
                        queue,
                        digest_sheet_json(
                            store,
                            run,
                            run.generation,
                            "error",
                            &sentence,
                            &raw,
                            false,
                            None,
                            "",
                            true,
                            "",
                            None,
                        ),
                    );
                }
                worker.runs.remove(&token);
                worker.active = None;
            } else if !scheduled {
                let note = sentence.clone();
                queue_note_and_announce(queue, Some(note.clone()), Some(note));
            }
            queue_store_state(queue, ai::store_state(store));
        }
    }
    let _ = needs_snapshot;
    false
}

fn run_advance_label(run: &DigestRun) -> String {
    format!(
        "Mark consolidated through {} anyway",
        run.effective_through()
    )
}

#[allow(clippy::too_many_arguments)]
fn digest_auto_failure(
    store: &mut Store,
    page_id: i64,
    page_name: &str,
    proposal: &project_digest::ProjectDigestProposal,
    payload: &project_digest::DigestPayload,
    slot: Option<&str>,
    queue: &CxxQtThread<Journal>,
    announce: bool,
    sentence: String,
) -> String {
    let _ = record_digest_row(
        store,
        page_id,
        &payload.through,
        slot,
        lognotes_core::RunOutcome::Failure,
        true,
        &sentence,
        proposal.dropped,
        proposal.capped_output,
        proposal.truncated_input,
        Some(&payload.source_hash),
        None,
    );
    if announce {
        queue_note_and_announce(queue, Some(sentence.clone()), Some(sentence.clone()));
    }
    let _ = page_name;
    queue_store_state(queue, ai::store_state(store));
    sentence
}

fn apply_digest_auto(
    store: &mut Store,
    page_id: &i64,
    page_name: &str,
    proposal: &project_digest::ProjectDigestProposal,
    payload: &project_digest::DigestPayload,
    slot: Option<&str>,
    queue: &CxxQtThread<Journal>,
    announce: bool,
) -> std::result::Result<bool, String> {
    let accepted: BTreeSet<usize> = proposal
        .sheet_lines()
        .into_iter()
        .map(|line| line.index)
        .collect();
    let written = match project_digest::apply_accepted(
        store,
        *page_id,
        page_name,
        &payload.through,
        proposal,
        &accepted,
        false,
        Some(lognotes_core::project::ExpectedBase {
            last_consolidated: payload.last_consolidated.clone(),
            digest_hash: payload.digest_hash.clone(),
        }),
    ) {
        Ok(written) if written.result.applied => written,
        Ok(_) => {
            return Err(digest_auto_failure(
                store,
                *page_id,
                page_name,
                proposal,
                payload,
                slot,
                queue,
                announce,
                "Nothing was written: the reply had no new changes to apply.".to_string(),
            ));
        }
        Err(error) => {
            let message = error.to_string();
            let sentence = project_digest_error_hint(page_name, &message)
                .unwrap_or_else(|| format!("Nothing was written: {message}."));
            return Err(digest_auto_failure(
                store, *page_id, page_name, proposal, payload, slot, queue, announce, sentence,
            ));
        }
    };
    let complete = project_digest::is_complete(proposal, accepted.len(), payload.deferred_days);
    let accepted_at = ai::now_utc_string();
    let detail = project_digest::applied_detail(
        &payload.through,
        written.result.tasks_created,
        written.result.tasks_closed,
        payload.deferred_days,
    );
    let run_id = match record_digest_row(
        store,
        *page_id,
        &payload.through,
        slot,
        lognotes_core::RunOutcome::Success,
        true,
        &detail,
        proposal.dropped,
        proposal.capped_output,
        proposal.truncated_input,
        Some(&payload.source_hash),
        written.output_hash.as_deref(),
    ) {
        Ok(id) => id,
        Err(error) => {
            let sentence =
                format!("Nothing was written: the success row could not be recorded ({error}).");
            return Err(digest_auto_failure(
                store, *page_id, page_name, proposal, payload, slot, queue, announce, sentence,
            ));
        }
    };
    let _ = store.accept_ai_run(
        run_id,
        &accepted_at,
        written.output_hash.as_deref().unwrap_or(""),
        complete,
    );
    let clauses = applied_note_clauses(written.result.tasks_created, written.result.tasks_closed);
    let mut note = if payload.full {
        let count = payload.kept_dates.len();
        let range = match (payload.kept_dates.first(), payload.kept_dates.last()) {
            (Some(first), Some(last)) if first == last => first.clone(),
            (Some(first), Some(last)) => format!("{first}…{last}"),
            _ => String::new(),
        };
        format!(
            "Drafted a full re-synthesis of {page_name} from {count} {} ({range})",
            if count == 1 {
                "source day"
            } else {
                "source days"
            }
        )
    } else {
        let mut text = format!("Refreshed {page_name} through {}", payload.through);
        if !clauses.is_empty() {
            text.push_str(": ");
            text.push_str(&clauses);
        }
        text
    };
    if payload.deferred_days > 0 {
        let day_word = if payload.deferred_days == 1 {
            "source day"
        } else {
            "source days"
        };
        note.push_str(&format!(
            "; {} {day_word} deferred to the next refresh",
            payload.deferred_days
        ));
    }
    note.push_str(". Ctrl+Z undoes it.");
    if announce {
        queue_note_and_announce(queue, Some(note.clone()), Some(note));
    }
    queue_store_state(queue, ai::store_state(store));
    Ok(true)
}

fn applied_note_clauses(created: usize, closed: usize) -> String {
    let mut parts = Vec::new();
    if created > 0 {
        parts.push(format!(
            "{created} task{} created",
            if created == 1 { "" } else { "s" }
        ));
    }
    if closed > 0 {
        parts.push(format!(
            "{closed} task{} closed",
            if closed == 1 { "" } else { "s" }
        ));
    }
    parts.join(", ")
}

fn digest_accept(
    store: &mut Store,
    worker: &mut ProjectDigestWorker,
    generation: u64,
    accepted: &str,
    clear_brief: bool,
    queue: &CxxQtThread<Journal>,
) -> bool {
    let Some(active) = worker.active else {
        return false;
    };
    let Some(run) = worker.runs.get(&active) else {
        return false;
    };
    if run.generation != generation {
        return false;
    }
    let Some(payload) = run.payload.clone() else {
        return false;
    };
    let proposal = payload.proposal();
    if project_digest::payload_is_stale(store, &payload) {
        if let Some(run) = worker.runs.get_mut(&active) {
            run.stale = true;
            run.sentence = "The digest or its sources changed since this sheet was prepared; re-run the refresh.".to_string();
            queue_sheet(
                queue,
                digest_sheet_json(
                    store,
                    run,
                    generation,
                    "result",
                    "",
                    "",
                    false,
                    None,
                    "Refresh again",
                    true,
                    "",
                    None,
                ),
            );
        }
        return false;
    }
    let accepted_set: BTreeSet<usize> = parse_accepted_indices(accepted);
    if accepted_set.is_empty() && !clear_brief {
        return false;
    }
    let page_id = payload.page_id;
    let page_name = run.page_name.clone();
    let expected = Some(lognotes_core::project::ExpectedBase {
        last_consolidated: payload.last_consolidated.clone(),
        digest_hash: payload.digest_hash.clone(),
    });
    let written = match project_digest::apply_accepted(
        store,
        page_id,
        &page_name,
        &payload.through,
        &proposal,
        &accepted_set,
        clear_brief,
        expected,
    ) {
        Ok(written) => written,
        Err(error) => {
            let message = error.to_string();
            let sentence = project_digest_error_hint(&page_name, &message).unwrap_or(message);
            if let Some(run) = worker.runs.get_mut(&active) {
                run.hint_error = Some(sentence.clone());
                run.stale = false;
                queue_sheet(
                    queue,
                    digest_sheet_json(
                        store, run, generation, "error", &sentence, "", true, None, "", true, "",
                        None,
                    ),
                );
            }
            return false;
        }
    };
    if !written.result.applied {
        return false;
    }
    let complete =
        project_digest::is_complete(&proposal, accepted_set.len(), payload.deferred_days);
    let accepted_at = ai::now_utc_string();
    let output_hash = written.output_hash.clone().unwrap_or_default();
    let pending_id = worker.runs.get(&active).and_then(|run| run.pending_id);
    let row_id = if let Some(pending_id) = pending_id {
        let run_id = store
            .ai_pending_run(pending_id)
            .ok()
            .flatten()
            .map(|pending| pending.run_id);
        let _ = store.accept_ai_pending_run(pending_id, &accepted_at, &output_hash, complete);
        run_id
    } else {
        let run_id = worker.runs.get(&active).and_then(|run| run.run_id);
        if let Some(run_id) = run_id {
            let _ = store.accept_ai_run(run_id, &accepted_at, &output_hash, complete);
        }
        run_id
    };
    if let Some(row_id) = row_id {
        let detail = project_digest::applied_detail(
            &payload.through,
            written.result.tasks_created,
            written.result.tasks_closed,
            payload.deferred_days,
        );
        let _ = store.update_ai_run_sentence(row_id, &detail);
    }
    worker.runs.remove(&active);
    worker.active = None;
    queue_sheet(queue, ai::sheet_closed());
    queue_store_state(queue, ai::store_state(store));
    true
}

fn digest_advance(
    store: &mut Store,
    worker: &mut ProjectDigestWorker,
    generation: u64,
    queue: &CxxQtThread<Journal>,
) -> bool {
    let Some(active) = worker.active else {
        return false;
    };
    let Some(run) = worker.runs.get(&active) else {
        return false;
    };
    if run.generation != generation {
        return false;
    }
    let Some(payload) = run.payload.clone() else {
        return false;
    };
    let page_id = payload.page_id;
    let page_name = run.page_name.clone();
    let slot = run.schedule_period.clone();
    if project_digest::payload_is_stale(store, &payload) {
        if let Some(run) = worker.runs.get_mut(&active) {
            run.stale = true;
            run.sentence = "The digest or its sources changed since this sheet was prepared; re-run the refresh.".to_string();
            queue_sheet(
                queue,
                digest_sheet_json(
                    store,
                    run,
                    generation,
                    "result",
                    "",
                    "",
                    false,
                    None,
                    "Refresh again",
                    true,
                    "",
                    None,
                ),
            );
        }
        return false;
    }
    let current_marker = store.digest_base(page_id).ok().and_then(|(last, _)| last);
    if let Some(current) = current_marker.as_deref()
        && payload.through.as_str() <= current
    {
        let sentence = format!("Last consolidated is already {current} or later; nothing changed.");
        if let Some(run) = worker.runs.get_mut(&active) {
            run.hint_error = Some(sentence.clone());
            queue_sheet(
                queue,
                digest_sheet_json(
                    store, run, generation, "error", &sentence, "", true, None, "", true, "", None,
                ),
            );
        }
        return false;
    }
    let expected = lognotes_core::project::ExpectedBase {
        last_consolidated: payload.last_consolidated.clone(),
        digest_hash: payload.digest_hash.clone(),
    };
    match store.advance_consolidation(&page_name, &payload.through, Some(&expected)) {
        Ok(result) => {
            if let Some(pending_id) = worker.runs.get(&active).and_then(|run| run.pending_id) {
                let _ = store.discard_ai_pending_run(pending_id);
            }
            let output_hash = store.digest_output_hash(page_id).ok().flatten();
            let sentence = project_digest::advance_detail(&payload.through);
            if let Ok(run_id) = record_digest_row(
                store,
                page_id,
                &payload.through,
                slot.as_deref(),
                lognotes_core::RunOutcome::Success,
                false,
                &sentence,
                0,
                0,
                Default::default(),
                Some(&payload.source_hash),
                output_hash.as_deref(),
            ) {
                let accepted_at = ai::now_utc_string();
                let _ = store.accept_ai_run(
                    run_id,
                    &accepted_at,
                    output_hash.as_deref().unwrap_or(""),
                    payload.deferred_days == 0,
                );
            }
            worker.runs.remove(&active);
            worker.active = None;
            queue_sheet(queue, ai::sheet_closed());
            queue_note_and_announce(
                queue,
                None,
                Some(format!("Marked consolidated through {}.", payload.through)),
            );
            queue_store_state(queue, ai::store_state(store));
            result.applied
        }
        Err(error) => {
            let message = error.to_string();
            let sentence = if message.contains("more than one Last consolidated") {
                format!(
                    "The digest on {page_name} has more than one Last consolidated line; nothing was changed."
                )
            } else if message.contains("more than one") {
                duplicate_digest_hint(&page_name)
            } else if message.contains("already") {
                let current = current_marker.unwrap_or_default();
                format!("Last consolidated is already {current} or later; nothing changed.")
            } else {
                message
            };
            if let Some(run) = worker.runs.get_mut(&active) {
                run.hint_error = Some(sentence.clone());
                queue_sheet(
                    queue,
                    digest_sheet_json(
                        store, run, generation, "error", &sentence, "", true, None, "", true, "",
                        None,
                    ),
                );
            }
            false
        }
    }
}

#[derive(Clone)]
struct DigestBatchRow {
    page_id: i64,
    name: String,
    state: String,
    scope: Option<project_digest::ProjectDigestScope>,
    sentence: String,
    log_detail: String,
    budget_kib: u32,
    last_consolidated: Option<String>,
    source_hash: Option<String>,
    through: Option<String>,
    tasks_created: usize,
    tasks_closed: usize,
    deferred_days: usize,
    lines: usize,
    pending_id: Option<i64>,
    source_days: usize,
    date_range: String,
}

impl DigestBatchRow {
    fn confirm_text(&self) -> String {
        match self.state.as_str() {
            "nothing_new" => {
                if let Some(last) = &self.last_consolidated {
                    format!("{} — nothing new since {last}; no call", self.name)
                } else {
                    format!("{} — nothing new; no call", self.name)
                }
            }
            "refused" => {
                if self.sentence.contains("more than one") {
                    format!("{} — duplicate digest sections; no call", self.name)
                } else {
                    format!(
                        "{} — over the {} KiB budget; no call",
                        self.name, self.budget_kib
                    )
                }
            }
            _ => {
                let mut text = format!(
                    "{} — {} source days ({})",
                    self.name, self.source_days, self.date_range
                );
                if self.deferred_days > 0 {
                    text.push_str(&format!(
                        "; {} {} deferred",
                        self.deferred_days,
                        if self.deferred_days == 1 {
                            "source day"
                        } else {
                            "source days"
                        }
                    ));
                }
                text
            }
        }
    }

    fn result_text(&self) -> String {
        match self.state.as_str() {
            "waiting" => "Waiting".to_string(),
            "inflight" => "Sending…".to_string(),
            "ready" => format!(
                "Ready to review · {} {}",
                self.lines,
                if self.lines == 1 { "line" } else { "lines" }
            ),
            "empty" => format!(
                "Nothing to consolidate from {} source days",
                self.source_days
            ),
            "applied" => {
                let mut text = format!(
                    "Applied · through {} · {} {} created",
                    self.through.clone().unwrap_or_default(),
                    self.tasks_created,
                    if self.tasks_created == 1 {
                        "task"
                    } else {
                        "tasks"
                    }
                );
                if self.tasks_closed > 0 {
                    text.push_str(&format!(
                        ", {} {} closed",
                        self.tasks_closed,
                        if self.tasks_closed == 1 {
                            "task"
                        } else {
                            "tasks"
                        }
                    ));
                }
                if self.deferred_days > 0 {
                    text.push_str(&format!(
                        "; {} {} deferred",
                        self.deferred_days,
                        if self.deferred_days == 1 {
                            "source day"
                        } else {
                            "source days"
                        }
                    ));
                }
                text
            }
            "nothing_new" => {
                if let Some(last) = &self.last_consolidated {
                    format!("Nothing new since {last}; no call.")
                } else {
                    format!(
                        "Nothing new: no journal blocks link {} yet; no call.",
                        self.name
                    )
                }
            }
            "refused" => format!("Refused · {}", self.sentence),
            "failed" => format!("Failed · {}", self.sentence),
            _ => self.sentence.clone(),
        }
    }

    fn review_enabled(&self, settled: bool) -> bool {
        settled && (self.state == "ready" || self.state == "empty") && self.pending_id.is_some()
    }
}

struct DigestBatch {
    generation: u64,
    phase: String,
    rows: Vec<DigestBatchRow>,
    call_indices: Vec<usize>,
    current_call: usize,
    token: Option<u64>,
    settings: project_digest::ProjectDigestSettings,
    host: String,
    model: String,
    slot: Option<String>,
}

fn batch_value(batch: &DigestBatch) -> serde_json::Value {
    let settled = batch.phase == "result";
    let rows: Vec<serde_json::Value> = batch
        .rows
        .iter()
        .map(|row| {
            let confirming = batch.phase == "confirm";
            serde_json::json!({
                "page_id": row.page_id,
                "name": row.name,
                "state": row.state,
                "text": if confirming { row.confirm_text() } else { row.result_text() },
                "confirm_text": row.confirm_text(),
                "result_text": row.result_text(),
                "pending_id": row.pending_id,
                "review_enabled": row.review_enabled(settled),
                "review_name": format!("Review {}", row.name),
            })
        })
        .collect();
    serde_json::json!({
        "rows": rows,
        "confirming": batch.phase == "confirm",
        "settled": settled,
        "total": batch.rows.len(),
    })
}

fn digest_batch_sheet_json(
    batch: &DigestBatch,
    mode: &str,
    sentence: &str,
    confirm_line: &str,
    confirm_send_label: &str,
    close_enabled: bool,
) -> String {
    let body = "";
    let _ = body;
    let mut value = serde_json::json!({
        "active": true,
        "kind": "",
        "feature": project_digest::FEATURE_ID,
        "generation": batch.generation,
        "mode": mode,
        "title": "Refresh all opted-in projects",
        "sentence": sentence,
        "confirm_line": confirm_line,
        "confirm_send_label": confirm_send_label,
        "confirm_back": false,
        "error": "",
        "raw": "",
        "hint": false,
        "full": false,
    });
    let tail = serde_json::json!({
        "counters": {"dropped": 0, "capped_output": 0, "truncated_blocks": 0, "truncated_days": 0},
        "body": "",
        "body_kind": "",
        "fixture_text": "",
        "lines": [],
        "selected_count": 0,
        "total_count": 0,
        "accept_label": "Accept",
        "cancel_label": "Cancel",
        "pending_id": null,
        "warning_text": "",
        "accept_confirm_label": "",
        "stale": false,
        "stale_sentence": "",
        "empty_reply": false,
        "deferred_notice": "",
        "has_existing_brief": false,
        "brief_off": false,
        "brief_line_indices": [],
        "total_days": 0,
        "extra_action_text": "",
        "extra_action_enabled": true,
        "close_enabled": close_enabled,
        "close_disabled_reason": if close_enabled { "" } else { "Wait for the current project to finish." },
        "batch": batch_value(batch),
        "batch_confirm": batch.phase == "confirm",
        "host": batch.host,
        "model": batch.model,
    });
    if let (Some(object), Some(tail_object)) = (value.as_object_mut(), tail.as_object()) {
        for (key, item) in tail_object {
            object.insert(key.clone(), item.clone());
        }
    }
    value.to_string()
}

fn batch_summary_sentence(batch: &DigestBatch) -> String {
    let count = |states: &[&str]| -> usize {
        batch
            .rows
            .iter()
            .filter(|row| states.contains(&row.state.as_str()))
            .count()
    };
    let ready = count(&["ready"]) + count(&["empty"]);
    let applied = count(&["applied"]);
    let nothing_new = count(&["nothing_new"]);
    let refused = count(&["refused"]);
    let failed = count(&["failed"]);
    let mut parts = Vec::new();
    if ready > 0 {
        parts.push(format!("{ready} ready to review"));
    }
    if applied > 0 {
        parts.push(format!("{applied} applied"));
    }
    if nothing_new > 0 {
        parts.push(format!("{nothing_new} nothing new"));
    }
    if refused > 0 {
        parts.push(format!("{refused} refused"));
    }
    if failed > 0 {
        parts.push(format!("{failed} failed"));
    }
    let project = if batch.rows.len() == 1 {
        "project"
    } else {
        "projects"
    };
    format!(
        "Checked {} {}: {}.",
        batch.rows.len(),
        project,
        if parts.is_empty() {
            "nothing to do".to_string()
        } else {
            parts.join(", ")
        }
    )
}

fn prepare_digest_batch(store: &mut Store, generation: u64) -> DigestBatch {
    let _ = reconcile_opt_in_store(store);
    let settings = digest_settings_for(store);
    let slot = digest_current_slot(store);
    let (host, model) = ai::feature_destination(store, project_digest::FEATURE_ID);
    let mut rows = Vec::new();
    for id in project_digest::opt_in_ids(store).unwrap_or_default() {
        let Ok(page) = store.page(id) else {
            continue;
        };
        let mut row = DigestBatchRow {
            page_id: page.id,
            name: page.name.clone(),
            state: "waiting".to_string(),
            scope: None,
            sentence: String::new(),
            log_detail: String::new(),
            budget_kib: settings.budget_kib,
            last_consolidated: None,
            source_hash: None,
            through: None,
            tasks_created: 0,
            tasks_closed: 0,
            deferred_days: 0,
            lines: 0,
            pending_id: None,
            source_days: 0,
            date_range: String::new(),
        };
        if page.kind != lognotes_core::PageKind::Page
            || store.board_by_name(&page.name).ok().flatten().is_some()
        {
            row.state = "refused".to_string();
            row.sentence =
                "A project must be a named page, not a journal day or board.".to_string();
            row.log_detail = "refused, invalid target".to_string();
            rows.push(row);
            continue;
        }
        if let Err(error) = store.check_generated_section_headings(page.id) {
            let message = error.to_string();
            row.state = "refused".to_string();
            row.sentence =
                project_digest_error_hint(&page.name, &message).unwrap_or_else(|| message.clone());
            row.log_detail = if row.sentence.contains("more than one") {
                "refused, duplicate digest sections".to_string()
            } else {
                format!("refused, {message}")
            };
            rows.push(row);
            continue;
        }
        match project_digest::ProjectDigestScope::assemble(store, &page.name, false, &settings) {
            Ok(project_digest::ProjectDigestAssembly::NothingNew(nothing)) => {
                row.state = "nothing_new".to_string();
                row.sentence = nothing.sentence;
                row.log_detail = project_digest::nothing_new_detail(
                    nothing.last_consolidated.as_deref(),
                    &page.name,
                );
                row.last_consolidated = nothing.last_consolidated;
                row.source_hash = Some(nothing.source_hash);
                row.through = row.last_consolidated.clone();
            }
            Ok(project_digest::ProjectDigestAssembly::Refused(stop)) => {
                row.state = "refused".to_string();
                row.sentence = stop.sentence;
                row.log_detail = digest_refusal_detail(&row.sentence, stop.budget_kib);
                row.source_hash = stop.source_hash;
            }
            Ok(project_digest::ProjectDigestAssembly::Ready(scope)) => {
                row.state = "waiting".to_string();
                row.source_days = scope.source_days_count();
                row.date_range = scope.date_range();
                row.deferred_days = scope.deferred_dates.len();
                row.through = Some(scope.through.clone());
                row.source_hash = Some(scope.source_hash.clone());
                row.deferred_days = scope.deferred_dates.len();
                row.scope = Some(scope);
            }
            Err(error) => {
                let message = error.to_string();
                row.state = "refused".to_string();
                row.sentence = project_digest_error_hint(&page.name, &message)
                    .unwrap_or_else(|| message.clone());
                row.log_detail = if row.sentence.contains("more than one") {
                    "refused, duplicate digest sections".to_string()
                } else {
                    format!("refused, {message}")
                };
            }
        }
        rows.push(row);
    }
    let call_indices: Vec<usize> = rows
        .iter()
        .enumerate()
        .filter(|(_, row)| row.state == "waiting")
        .map(|(index, _)| index)
        .collect();
    DigestBatch {
        generation,
        phase: if call_indices.is_empty() {
            "result".to_string()
        } else {
            "confirm".to_string()
        },
        rows,
        call_indices,
        current_call: 0,
        token: None,
        settings,
        host,
        model,
        slot,
    }
}

fn reconcile_opt_in_store(store: &mut Store) -> usize {
    project_digest::reconcile_opt_in(store)
        .map(|removed| removed.len())
        .unwrap_or(0)
}

fn execute_batch_no_call_rows(store: &mut Store, batch: &mut DigestBatch) -> bool {
    let mut needed = false;
    for row in &mut batch.rows {
        if row.state == "nothing_new" {
            let sentence = row.log_detail.clone();
            let source_hash = row.source_hash.clone().unwrap_or_default();
            let period = row
                .last_consolidated
                .clone()
                .unwrap_or_else(|| batch.slot.clone().unwrap_or_default());
            log_digest_local_empty(
                store,
                row.page_id,
                &period,
                batch.slot.as_deref(),
                &sentence,
                &source_hash,
            );
            needed = true;
        } else if row.state == "refused" {
            log_digest_refusal(
                store,
                Some(row.page_id),
                batch.slot.as_deref().unwrap_or(""),
                batch.slot.as_deref(),
                &row.log_detail,
                row.source_hash.as_deref(),
            );
            needed = true;
        }
    }
    needed
}

fn start_next_batch_call(
    store: &mut Store,
    worker: &mut ProjectDigestWorker,
    queue: &CxxQtThread<Journal>,
    tx: &Sender<Job>,
) {
    let token = worker.token();
    let Some(batch) = worker.batch.as_mut() else {
        return;
    };
    if batch.current_call >= batch.call_indices.len() {
        batch.phase = "result".to_string();
        let sentence = batch_summary_sentence(batch);
        let sheet = digest_batch_sheet_json(batch, "result", &sentence, "", "", true);
        queue_sheet(queue, sheet);
        queue_store_state(queue, ai::store_state(store));
        return;
    }
    let row_index = batch.call_indices[batch.current_call];
    let row = &batch.rows[row_index];
    let Some(scope) = row.scope.clone() else {
        batch.current_call += 1;
        return;
    };
    let run = DigestRun {
        token,
        generation: batch.generation,
        page_id: row.page_id,
        page_name: row.name.clone(),
        full: false,
        scheduled: true,
        sent: true,
        kind: "",
        settings: batch.settings.clone(),
        host: batch.host.clone(),
        model: batch.model.clone(),
        schedule_period: batch.slot.clone(),
        scope: Some(scope),
        payload: None,
        proposal: None,
        run_id: None,
        pending_id: None,
        sentence: String::new(),
        warning: None,
        stale: false,
        empty_reply: false,
        hint_error: None,
        confirm_line: String::new(),
        confirm_back: false,
        saved: None,
    };
    let spawned = spawn_digest_provider(store, &run, queue, tx);
    if !spawned {
        batch.rows[row_index].state = "failed".to_string();
        batch.rows[row_index].sentence = "no provider configured".to_string();
        batch.current_call += 1;
        if batch.current_call >= batch.call_indices.len() {
            batch.phase = "result".to_string();
            let sentence = batch_summary_sentence(batch);
            let sheet = digest_batch_sheet_json(batch, "result", &sentence, "", "", true);
            queue_sheet(queue, sheet);
        }
        return;
    }
    batch.token = Some(token);
    batch.rows[row_index].state = "inflight".to_string();
    let progress = format!(
        "Sending project {} of {}: {}…",
        batch.current_call + 1,
        batch.call_indices.len(),
        batch.rows[row_index].name
    );
    let sheet = digest_batch_sheet_json(batch, "result", &progress, "", "", false);
    queue_sheet(queue, sheet);
}

fn start_digest_refresh_all(
    store: &mut Store,
    worker: &mut ProjectDigestWorker,
    generation: u64,
    queue: &CxxQtThread<Journal>,
) {
    if !digest_provider_available(store) {
        return;
    }
    let mut batch = prepare_digest_batch(store, generation);
    if batch.phase == "result" {
        execute_batch_no_call_rows(store, &mut batch);
        let sentence = batch_summary_sentence(&batch);
        let sheet = digest_batch_sheet_json(&batch, "result", &sentence, "", "", true);
        worker.batch = Some(batch);
        queue_sheet(queue, sheet);
        queue_store_state(queue, ai::store_state(store));
        return;
    }
    let count = batch.call_indices.len();
    let confirm_line = format!(
        "Sending {count} {} to {} · {}; each sends the project's page notes, current digest, open tasks and linked journal sources since its last refresh.",
        if count == 1 { "request" } else { "requests" },
        batch.host,
        batch.model
    );
    let send_label = format!(
        "Send {count} {}",
        if count == 1 { "request" } else { "requests" }
    );
    let sheet = digest_batch_sheet_json(&batch, "confirm", "", &confirm_line, &send_label, true);
    worker.batch = Some(batch);
    worker.active = None;
    queue_sheet(queue, sheet);
}

fn digest_batch_send(
    store: &mut Store,
    worker: &mut ProjectDigestWorker,
    generation: u64,
    queue: &CxxQtThread<Journal>,
    tx: &Sender<Job>,
) {
    let _ = tx;
    let Some(batch) = worker.batch.as_mut() else {
        return;
    };
    if batch.generation != generation || batch.phase != "confirm" {
        return;
    }
    batch.phase = "running".to_string();
    execute_batch_no_call_rows(store, batch);
    start_next_batch_call(store, worker, queue, tx);
    queue_store_state(queue, ai::store_state(store));
}

fn finish_digest_batch(
    store: &mut Store,
    worker: &mut ProjectDigestWorker,
    token: u64,
    call: ProviderCall,
    queue: &CxxQtThread<Journal>,
    tx: &Sender<Job>,
) -> bool {
    let Some(batch) = worker.batch.as_ref() else {
        return false;
    };
    if batch.token != Some(token) {
        return false;
    }
    let Some(row_index) = batch.call_indices.get(batch.current_call).copied() else {
        return false;
    };
    let Some(scope) = batch.rows[row_index].scope.clone() else {
        return false;
    };
    let page_id = batch.rows[row_index].page_id;
    let page_name = batch.rows[row_index].name.clone();
    let settings = batch.settings.clone();
    let slot = batch.slot.clone();
    let auto_mode = settings.mode == project_digest::DigestMode::Auto;
    let through = scope.through.clone();
    let source_hash = scope.source_hash.clone();
    let mut needs_snapshot = false;
    match call {
        ProviderCall::Ok(reply) => {
            match project_digest::validate_reply(&reply, &scope, &settings) {
                Err(error) => {
                    let failure = lognotes_core::ai::FetchError::Malformed {
                        detail: error.to_string(),
                        raw: truncate_raw(&reply),
                    };
                    let sentence = failure.note();
                    let _ = record_digest_row(
                        store,
                        page_id,
                        &through,
                        slot.as_deref(),
                        lognotes_core::RunOutcome::Failure,
                        true,
                        &sentence,
                        0,
                        0,
                        scope.truncated_input,
                        Some(&source_hash),
                        None,
                    );
                    if let Some(batch) = worker.batch.as_mut() {
                        batch.token = None;
                        batch.rows[row_index].state = "failed".to_string();
                        batch.rows[row_index].sentence = sentence;
                    }
                }
                Ok(proposal) => {
                    if proposal.is_empty() {
                        let sentence = scope.empty_sentence();
                        let payload = project_digest::DigestPayload::from_result(
                            &scope, &proposal, &sentence,
                        );
                        let detail = project_digest::empty_detail(scope.source_days_count());
                        if let Ok(run_id) = record_digest_row(
                            store,
                            page_id,
                            &through,
                            slot.as_deref(),
                            lognotes_core::RunOutcome::Empty,
                            true,
                            &detail,
                            proposal.dropped,
                            proposal.capped_output,
                            proposal.truncated_input,
                            Some(&source_hash),
                            None,
                        ) {
                            let encoded = payload.encode();
                            let created_at = ai::now_utc_string();
                            let pending_id = store
                                .create_ai_pending_run(&lognotes_core::NewPendingRun {
                                    run_id,
                                    feature: project_digest::FEATURE_ID,
                                    period: &through,
                                    subject_id: Some(page_id),
                                    payload: &encoded,
                                    created_at: Some(&created_at),
                                    expires_at: None,
                                })
                                .ok();
                            if let Some(batch) = worker.batch.as_mut() {
                                batch.token = None;
                                batch.rows[row_index].state = "empty".to_string();
                                batch.rows[row_index].sentence = sentence;
                                batch.rows[row_index].pending_id = pending_id;
                                batch.rows[row_index].source_days = scope.source_days_count();
                            }
                        }
                    } else {
                        let payload_sentence = scope.result_sentence();
                        let payload = project_digest::DigestPayload::from_result(
                            &scope,
                            &proposal,
                            &payload_sentence,
                        );
                        let stale = project_digest::payload_is_stale(store, &payload);
                        if auto_mode {
                            if stale {
                                let sentence = "Nothing was written: the digest or its sources changed; run the refresh again.".to_string();
                                let _ = record_digest_row(
                                    store,
                                    page_id,
                                    &through,
                                    slot.as_deref(),
                                    lognotes_core::RunOutcome::Failure,
                                    true,
                                    &sentence,
                                    proposal.dropped,
                                    proposal.capped_output,
                                    proposal.truncated_input,
                                    Some(&source_hash),
                                    None,
                                );
                                if let Some(batch) = worker.batch.as_mut() {
                                    batch.token = None;
                                    batch.rows[row_index].state = "failed".to_string();
                                    batch.rows[row_index].sentence = sentence;
                                }
                            } else {
                                let accepted: BTreeSet<usize> = proposal
                                    .sheet_lines()
                                    .into_iter()
                                    .map(|line| line.index)
                                    .collect();
                                match project_digest::apply_accepted(
                                    store,
                                    page_id,
                                    &page_name,
                                    &through,
                                    &proposal,
                                    &accepted,
                                    false,
                                    Some(lognotes_core::project::ExpectedBase {
                                        last_consolidated: payload.last_consolidated.clone(),
                                        digest_hash: payload.digest_hash.clone(),
                                    }),
                                ) {
                                    Ok(written) if written.result.applied => {
                                        let complete = project_digest::is_complete(
                                            &proposal,
                                            accepted.len(),
                                            payload.deferred_days,
                                        );
                                        let accepted_at = ai::now_utc_string();
                                        let detail = project_digest::applied_detail(
                                            &through,
                                            written.result.tasks_created,
                                            written.result.tasks_closed,
                                            payload.deferred_days,
                                        );
                                        if let Ok(run_id) = record_digest_row(
                                            store,
                                            page_id,
                                            &through,
                                            slot.as_deref(),
                                            lognotes_core::RunOutcome::Success,
                                            true,
                                            &detail,
                                            proposal.dropped,
                                            proposal.capped_output,
                                            proposal.truncated_input,
                                            Some(&source_hash),
                                            written.output_hash.as_deref(),
                                        ) {
                                            let _ = store.accept_ai_run(
                                                run_id,
                                                &accepted_at,
                                                written.output_hash.as_deref().unwrap_or(""),
                                                complete,
                                            );
                                        }
                                        needs_snapshot = true;
                                        if let Some(batch) = worker.batch.as_mut() {
                                            batch.token = None;
                                            batch.rows[row_index].state = "applied".to_string();
                                            batch.rows[row_index].through = Some(through.clone());
                                            batch.rows[row_index].tasks_created =
                                                written.result.tasks_created;
                                            batch.rows[row_index].tasks_closed =
                                                written.result.tasks_closed;
                                            batch.rows[row_index].deferred_days =
                                                payload.deferred_days;
                                        }
                                    }
                                    Ok(_) => {
                                        let sentence = "Nothing was written: the reply had no new changes to apply.".to_string();
                                        let _ = record_digest_row(
                                            store,
                                            page_id,
                                            &through,
                                            slot.as_deref(),
                                            lognotes_core::RunOutcome::Failure,
                                            true,
                                            &sentence,
                                            proposal.dropped,
                                            proposal.capped_output,
                                            proposal.truncated_input,
                                            Some(&source_hash),
                                            None,
                                        );
                                        if let Some(batch) = worker.batch.as_mut() {
                                            batch.token = None;
                                            batch.rows[row_index].state = "failed".to_string();
                                            batch.rows[row_index].sentence = sentence;
                                        }
                                    }
                                    Err(error) => {
                                        let message = error.to_string();
                                        let sentence =
                                            project_digest_error_hint(&page_name, &message)
                                                .unwrap_or_else(|| {
                                                    format!("Nothing was written: {message}.")
                                                });
                                        let _ = record_digest_row(
                                            store,
                                            page_id,
                                            &through,
                                            slot.as_deref(),
                                            lognotes_core::RunOutcome::Failure,
                                            true,
                                            &sentence,
                                            proposal.dropped,
                                            proposal.capped_output,
                                            proposal.truncated_input,
                                            Some(&source_hash),
                                            None,
                                        );
                                        if let Some(batch) = worker.batch.as_mut() {
                                            batch.token = None;
                                            batch.rows[row_index].state = "failed".to_string();
                                            batch.rows[row_index].sentence = sentence;
                                        }
                                    }
                                }
                            }
                        } else if stale {
                            let sentence = "Nothing was written: the digest or its sources changed; run the refresh again.".to_string();
                            let _ = record_digest_row(
                                store,
                                page_id,
                                &through,
                                slot.as_deref(),
                                lognotes_core::RunOutcome::Failure,
                                true,
                                &sentence,
                                proposal.dropped,
                                proposal.capped_output,
                                proposal.truncated_input,
                                Some(&source_hash),
                                None,
                            );
                            if let Some(batch) = worker.batch.as_mut() {
                                batch.token = None;
                                batch.rows[row_index].state = "failed".to_string();
                                batch.rows[row_index].sentence = sentence;
                            }
                        } else {
                            let detail = project_digest::applied_detail(
                                &through,
                                proposal.tasks.len(),
                                proposal.closes.len(),
                                payload.deferred_days,
                            );
                            let run_id = record_digest_row(
                                store,
                                page_id,
                                &through,
                                slot.as_deref(),
                                lognotes_core::RunOutcome::Success,
                                true,
                                &detail,
                                proposal.dropped,
                                proposal.capped_output,
                                proposal.truncated_input,
                                Some(&source_hash),
                                None,
                            )
                            .ok();
                            let pending_id = run_id.and_then(|run_id| {
                                store
                                    .create_ai_pending_run(&lognotes_core::NewPendingRun {
                                        run_id,
                                        feature: project_digest::FEATURE_ID,
                                        period: &through,
                                        subject_id: Some(page_id),
                                        payload: &payload.encode(),
                                        created_at: Some(&ai::now_utc_string()),
                                        expires_at: None,
                                    })
                                    .ok()
                            });
                            if let Some(batch) = worker.batch.as_mut() {
                                batch.token = None;
                                batch.rows[row_index].state = "ready".to_string();
                                batch.rows[row_index].lines = proposal.sheet_lines().len();
                                batch.rows[row_index].pending_id = pending_id;
                                batch.rows[row_index].through = Some(through.clone());
                                batch.rows[row_index].source_days = scope.source_days_count();
                                batch.rows[row_index].sentence = payload_sentence;
                            }
                        }
                    }
                }
            }
        }
        ProviderCall::Fetch { sentence, raw: _ } => {
            let _ = record_digest_row(
                store,
                page_id,
                &through,
                slot.as_deref(),
                lognotes_core::RunOutcome::Failure,
                true,
                &sentence,
                0,
                0,
                scope.truncated_input,
                Some(&source_hash),
                None,
            );
            if let Some(batch) = worker.batch.as_mut() {
                batch.token = None;
                batch.rows[row_index].state = "failed".to_string();
                batch.rows[row_index].sentence = sentence;
            }
        }
    }
    if let Some(batch) = worker.batch.as_mut() {
        batch.current_call += 1;
    }
    start_next_batch_call(store, worker, queue, tx);
    queue_store_state(queue, ai::store_state(store));
    needs_snapshot
}

fn digest_confirm_back(
    store: &Store,
    worker: &mut ProjectDigestWorker,
    generation: u64,
    queue: &CxxQtThread<Journal>,
) {
    let Some(active) = worker.active else {
        return;
    };
    let Some(run) = worker.runs.get_mut(&active) else {
        return;
    };
    if run.generation != generation || !run.confirm_back {
        return;
    }
    let Some(saved) = run.saved.take() else {
        return;
    };
    let mut restored = *saved;
    restored.token = active;
    restored.generation = generation;
    restored.saved = None;
    restored.confirm_back = false;
    let extra = if restored.stale {
        "Refresh again".to_string()
    } else if restored.empty_reply {
        run_advance_label(&restored)
    } else if !restored.full {
        "Full re-synthesis…".to_string()
    } else {
        String::new()
    };
    *run = restored;
    let run = worker.runs.get(&active).expect("restored run");
    queue_sheet(
        queue,
        digest_sheet_json(
            store, run, generation, "result", "", "", false, None, &extra, true, "", None,
        ),
    );
}

fn digest_stale_refresh(
    store: &mut Store,
    worker: &mut ProjectDigestWorker,
    generation: u64,
    queue: &CxxQtThread<Journal>,
    tx: &Sender<Job>,
) {
    let Some(active) = worker.active else {
        return;
    };
    let Some(run) = worker.runs.get(&active) else {
        return;
    };
    if run.generation != generation {
        return;
    }
    let page_name = run.page_name.clone();
    if let Some(pending_id) = run.pending_id {
        let _ = store.discard_ai_pending_run(pending_id);
    }
    worker.runs.remove(&active);
    worker.active = None;
    let next = if generation == 0 {
        1
    } else {
        generation.wrapping_add(1)
    };
    start_digest_manual(store, worker, next, &page_name, false, queue, tx);
}

fn open_digest_pending(
    store: &Store,
    worker: &mut ProjectDigestWorker,
    pending: lognotes_core::PendingRunRow,
    generation: u64,
) -> String {
    let Some(payload) = project_digest::DigestPayload::decode(&pending.payload) else {
        return ai::sheet_closed();
    };
    let stale = project_digest::payload_is_stale(store, &payload);
    let proposal = payload.proposal();
    let page_name = store
        .page(payload.page_id)
        .map(|page| page.name)
        .unwrap_or(payload.page_name.clone());
    let warning = if !stale
        && (proposal.has_brief() || !proposal.timeline.is_empty() || payload.existing_brief)
    {
        project_digest::replacement_warning(
            store,
            payload.page_id,
            &page_name,
            true,
            payload.existing_brief,
            &[],
        )
        .ok()
        .flatten()
    } else {
        None
    };
    let runs = store.ai_run_log().unwrap_or_default();
    let slot = runs
        .iter()
        .find(|row| row.id == pending.run_id)
        .and_then(|row| row.schedule_period.clone())
        .or_else(|| digest_current_slot(store));
    let (host, model) = ai::feature_destination(store, project_digest::FEATURE_ID);
    let token = worker.token();
    let empty_reply = payload.kind == "empty";
    let run = DigestRun {
        token,
        generation,
        page_id: payload.page_id,
        page_name,
        full: payload.full,
        scheduled: true,
        sent: true,
        kind: "pending",
        settings: payload.settings.clone(),
        host,
        model,
        schedule_period: slot,
        scope: None,
        payload: Some(payload.clone()),
        proposal: Some(proposal),
        run_id: Some(pending.run_id),
        pending_id: Some(pending.id),
        sentence: payload.sentence.clone(),
        warning,
        stale,
        empty_reply,
        hint_error: None,
        confirm_line: String::new(),
        confirm_back: false,
        saved: None,
    };
    worker.batch = None;
    worker.runs.insert(token, run);
    worker.active = Some(token);
    let now = chrono::Local::now();
    let meta = ai::pending_sheet_meta(&pending.created_at, &pending.expires_at, now);
    let run = worker.runs.get(&token).expect("pending run");
    let extra = if run.stale {
        "Refresh again".to_string()
    } else if run.empty_reply {
        run_advance_label(run)
    } else if !run.full {
        "Full re-synthesis…".to_string()
    } else {
        String::new()
    };
    digest_sheet_json(
        store,
        run,
        generation,
        "result",
        "",
        "",
        false,
        Some(meta),
        &extra,
        true,
        "",
        None,
    )
}

fn sweep_scheduled_project_digest(
    store: &mut Store,
    worker: &mut ProjectDigestWorker,
    tx: &Sender<Job>,
    queue: &CxxQtThread<Journal>,
) -> bool {
    let Some(feature) = lognotes_core::ai::feature_by_id(project_digest::FEATURE_ID) else {
        return false;
    };
    if !lognotes_core::ai::settings::feature_active(store, &feature).unwrap_or(false) {
        return false;
    }
    let loaded = lognotes_core::ai::settings::load(store)
        .unwrap_or_else(|_| lognotes_core::ai::settings::defaults());
    let Some(feature_settings) = loaded.features.get(project_digest::FEATURE_ID) else {
        return false;
    };
    let Some(schedule) = feature_settings.schedule.clone() else {
        return false;
    };
    let cadence = match schedule.mode {
        lognotes_core::ai::ScheduleMode::Daily => lognotes_core::ai::Cadence::Daily,
        lognotes_core::ai::ScheduleMode::Weekly => lognotes_core::ai::Cadence::Weekly,
        _ => return false,
    };
    if ai::provider_view().status != "valid" {
        return false;
    }
    let local_now = chrono::Local::now().naive_local();
    let Some(slot_date) = schedule.latest_slot_date(local_now) else {
        return false;
    };
    let slot = lognotes_core::ai::schedule_period(cadence, slot_date);
    let rows = store.ai_run_log().unwrap_or_default();
    let now_utc = chrono::Local::now().with_timezone(&chrono::Utc);
    let now_text = ai::now_utc_string();
    let pendings = store
        .ai_pending_runs_unexpired(&now_text)
        .unwrap_or_default();
    let _ = reconcile_opt_in_store(store);
    let ids = project_digest::opt_in_ids(store).unwrap_or_default();
    let mut handled = false;
    for id in ids {
        let Ok(page) = store.page(id) else {
            continue;
        };
        if page.kind != lognotes_core::PageKind::Page {
            continue;
        }
        if store.board_by_name(&page.name).ok().flatten().is_some() {
            continue;
        }
        if worker
            .runs
            .values()
            .any(|run| run.page_id == id && run.scheduled)
        {
            continue;
        }
        if worker.batch.as_ref().is_some_and(|batch| {
            batch.phase != "result" && batch.rows.iter().any(|row| row.page_id == id)
        }) {
            continue;
        }
        let settings = digest_settings_for(store);
        let live_pending = pendings.iter().any(|pending| {
            pending.feature == project_digest::FEATURE_ID
                && pending.subject_id == Some(id)
                && rows
                    .iter()
                    .find(|row| row.id == pending.run_id)
                    .is_some_and(|row| row.schedule_period.as_deref() == Some(slot.as_str()))
        });
        let mut refusal_error: Option<String> = None;
        let mut assembly = None;
        match store.check_generated_section_headings(page.id) {
            Err(error) => refusal_error = Some(error.to_string()),
            Ok(()) => match project_digest::ProjectDigestScope::assemble(
                store, &page.name, false, &settings,
            ) {
                Ok(value) => assembly = Some(value),
                Err(error) => refusal_error = Some(error.to_string()),
            },
        }
        let source_hash = match &assembly {
            Some(project_digest::ProjectDigestAssembly::NothingNew(nothing)) => {
                Some(nothing.source_hash.clone())
            }
            Some(project_digest::ProjectDigestAssembly::Ready(scope)) => {
                Some(scope.source_hash.clone())
            }
            Some(project_digest::ProjectDigestAssembly::Refused(stop)) => stop.source_hash.clone(),
            None => None,
        };
        let decision = lognotes_core::ai::schedule::due(&lognotes_core::ai::DueContext {
            feature_id: project_digest::FEATURE_ID,
            cadence,
            schedule: &schedule,
            local_now,
            utc_now: now_utc,
            subject_id: Some(id),
            rows: &rows,
            current_source_hash: source_hash.as_deref(),
            live_pending_for_slot: live_pending,
        });
        if !decision.due {
            continue;
        }
        if let Some(message) = refusal_error {
            let sentence = project_digest_error_hint(&page.name, &message).unwrap_or(message);
            let detail = if sentence.contains("more than one") {
                "refused, duplicate digest sections".to_string()
            } else {
                format!("refused, {sentence}")
            };
            log_digest_refusal(store, Some(id), slot.as_str(), Some(&slot), &detail, None);
            handled = true;
            continue;
        }
        match assembly {
            Some(project_digest::ProjectDigestAssembly::NothingNew(nothing)) => {
                let detail = project_digest::nothing_new_detail(
                    nothing.last_consolidated.as_deref(),
                    &page.name,
                );
                let period = nothing
                    .last_consolidated
                    .clone()
                    .unwrap_or_else(|| slot.clone());
                log_digest_local_empty(
                    store,
                    id,
                    &period,
                    Some(&slot),
                    &detail,
                    &nothing.source_hash,
                );
                handled = true;
            }
            Some(project_digest::ProjectDigestAssembly::Refused(stop)) => {
                let detail = digest_refusal_detail(&stop.sentence, stop.budget_kib);
                let period = slot.clone();
                log_digest_refusal(
                    store,
                    Some(id),
                    &period,
                    Some(&slot),
                    &detail,
                    stop.source_hash.as_deref(),
                );
                handled = true;
            }
            Some(project_digest::ProjectDigestAssembly::Ready(scope)) => {
                let (host, model) = ai::feature_destination(store, project_digest::FEATURE_ID);
                let token = worker.token();
                let run = DigestRun {
                    token,
                    generation: 0,
                    page_id: id,
                    page_name: page.name.clone(),
                    full: false,
                    scheduled: true,
                    sent: true,
                    kind: "",
                    settings,
                    host,
                    model,
                    schedule_period: Some(slot.clone()),
                    scope: Some(scope),
                    payload: None,
                    proposal: None,
                    run_id: None,
                    pending_id: None,
                    sentence: String::new(),
                    warning: None,
                    stale: false,
                    empty_reply: false,
                    hint_error: None,
                    confirm_line: String::new(),
                    confirm_back: false,
                    saved: None,
                };
                worker.runs.insert(token, run);
                let spawned = worker
                    .runs
                    .get(&token)
                    .is_some_and(|run| spawn_digest_provider(store, run, queue, tx));
                if !spawned {
                    worker.runs.remove(&token);
                } else {
                    handled = true;
                }
            }
            None => {}
        }
    }
    handled
}

fn truncate_raw(text: &str) -> String {
    const LIMIT: usize = 8 * 1024;
    if text.len() <= LIMIT {
        return text.to_string();
    }
    let mut end = LIMIT;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_string()
}

fn parse_accepted_indices(raw: &str) -> std::collections::BTreeSet<usize> {
    serde_json::from_str::<Vec<usize>>(raw)
        .unwrap_or_default()
        .into_iter()
        .collect()
}

fn worker_loop(rx: mpsc::Receiver<Job>, tx: Sender<Job>) {
    let mut store: Option<Store> = None;
    let mut day_close = DayCloseWorker::default();
    let mut weekly = WeeklyWorker::default();
    let mut project_digest = ProjectDigestWorker::default();
    // Diagrams are drawn and images materialised here, off the GUI thread, remembered by hash.
    let mut diagrams = WorkerArt::default();
    // The latest view the app asked for. An agent write refreshes that view after it lands.
    let mut current_dates: Vec<String> = Vec::new();
    let mut current_mode = Mode::Journal;
    // Which quarter the remote-work calendar shows, in quarters from today's. View state of the
    // worker loop, beside the view state above: it survives between snapshots, so a day-mode
    // change (or any other command) never snaps the calendar back to today's quarter.
    let mut current_remote_calendar_offset: i32 = 0;

    while let Ok(job) = rx.recv() {
        match job {
            Job::Start { dates, mode, queue } => {
                current_dates = dates.clone();
                current_mode = mode.clone();
                let opened = match DATABASE_PATH.get() {
                    // The storage error already names the file, so it is not appended again. Opening
                    // through the backup-aware path makes an upgrade write the pre-migration copy.
                    Some(path) => {
                        Store::open_with_migration_backup(path, crate::backup::directory(path))
                            .map_err(|error| error.to_string())
                    }
                    None => Err("no database path was configured".to_string()),
                };
                match opened {
                    Ok(mut opened) => {
                        let _ = opened.expire_ai_pending(&ai::now_utc_string());
                        // A copy before any typing, at most once a day. Failing to write one must not stop
                        // the notes from opening.
                        if let Some(path) = DATABASE_PATH.get() {
                            crate::diagnostics::info(&format!("opened {}", path.display()));
                            if let Some(copy) = opened.migration_copy() {
                                crate::diagnostics::info(&format!(
                                    "pre-migration copy: {}",
                                    copy.display()
                                ));
                            }
                            let today = chrono::Local::now().format("%Y-%m-%d").to_string();
                            match crate::backup::daily_and_vacuum(&mut opened, path, &today) {
                                Some(copy) => crate::diagnostics::info(&format!(
                                    "daily backup: {}",
                                    copy.display()
                                )),
                                None => {
                                    crate::diagnostics::warn("could not write the daily backup")
                                }
                            }
                        }
                        // The store swept orphaned assets as it opened; their cache files go
                        // with them, before the first snapshot draws anything.
                        if let Some(path) = DATABASE_PATH.get() {
                            diagrams.images.beside_database(path);
                            diagrams.images.prune(&opened);
                        }
                        let mut outcome = snapshot(
                            &mut opened,
                            &dates,
                            &mode,
                            &mut diagrams,
                            current_remote_calendar_offset,
                        );
                        outcome.backup_warning = backup_warning_json();
                        if !outcome.backup_warning.is_empty() {
                            // Once per launch, on the existing note line: no modal dialog.
                            outcome.note = Some(
                                "A backup copy failed its check — Settings › Backups.".to_string(),
                            );
                        }
                        let _ = reconcile_opt_in_store(&mut opened);
                        let _ = sweep_scheduled_day_close(&mut opened, &mut day_close, &tx, &queue);
                        let _ = sweep_scheduled_weekly(&mut opened, &mut weekly, &tx, &queue);
                        let _ = sweep_scheduled_project_digest(
                            &mut opened,
                            &mut project_digest,
                            &tx,
                            &queue,
                        );
                        let ai_data = ai::store_state(&opened);
                        store = Some(opened);
                        let _ = queue.clone().queue(move |mut journal: Pin<&mut Journal>| {
                            journal.as_mut().apply_ai_store_data(ai_data);
                        });
                        deliver(queue, outcome);
                    }
                    Err(error) => {
                        crate::diagnostics::error(&format!("could not open the database: {error}"));
                        deliver(
                            queue,
                            Outcome {
                                error: Some(error),
                                days: Vec::new(),
                                agenda: Vec::new(),
                                diagrams: HashMap::new(),
                                images: HashMap::new(),
                                page: None,
                                sidebar: "{\"favourites\":[],\"recent\":[]}".to_string(),
                                theme: "light".to_string(),
                                themes: theme::builtins_json(),
                                font_family: String::new(),
                                note_size: lognotes_core::NOTE_SIZE_DEFAULT,
                                view: "journal",
                                board: None,
                                search_rows: Vec::new(),
                                page_favourite: false,
                                note: None,
                                backup_warning: String::new(),
                                page_names: "[]".to_string(),
                                board_names: "[]".to_string(),
                                dump_state: None,
                                focus_row: None,
                                mode: Mode::Journal,
                                ready: false,
                                can_undo: false,
                                can_redo: false,
                                remote: RemoteSummary::default(),
                            },
                        )
                    }
                }
            }
            Job::PageAction {
                action,
                dates,
                mode,
                queue,
            } => {
                current_dates = dates.clone();
                current_mode = mode.clone();
                let Some(store) = store.as_mut() else {
                    continue;
                };
                let (note, next) = apply_page_action(store, &mode, action);

                queue_settings(&queue, note, Some(&*store), None);
                if let Some(next) = next {
                    let outcome = snapshot(
                        store,
                        &dates,
                        &next,
                        &mut diagrams,
                        current_remote_calendar_offset,
                    );
                    deliver(queue, outcome);
                }
            }
            Job::Search { query, queue } => {
                let json = match store.as_ref() {
                    Some(store) => match store.search(&query, SEARCH_PAGES, SEARCH_BLOCKS) {
                        Ok(results) => search_json(
                            &results,
                            &theme::resolve_bundle(store).active.ink(),
                            &query,
                        ),
                        Err(error) => search_failed(&error.to_string(), &query),
                    },
                    None => search_failed("the database is not open", &query),
                };
                let _ = queue.queue(move |journal: Pin<&mut Journal>| journal.apply_search(json));
            }
            Job::Completion {
                kind,
                query,
                generation,
                queue,
            } => {
                let json = match store.as_ref() {
                    Some(store) => completion_json(store, &kind, &query, generation),
                    None => completion_json_empty(&kind, &query, generation),
                };
                let _ =
                    queue.queue(move |journal: Pin<&mut Journal>| journal.apply_completion(json));
            }
            Job::Settings {
                action,
                dates,
                mode,
                queue,
            } => {
                current_dates = dates.clone();
                current_mode = mode.clone();
                if let SettingsAction::CheckBackup(backup) = &action {
                    let chosen = Path::new(backup.as_str());
                    let name = chosen
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| backup.clone());
                    if let Err(error) = crate::backup::check_file(chosen) {
                        crate::diagnostics::warn(&format!(
                            "restore check refused {}: {error}",
                            chosen.display()
                        ));
                        let _ = queue.queue(move |journal: Pin<&mut Journal>| {
                            journal.apply_restore_check("failed".to_string(), name)
                        });
                    } else {
                        let _ = queue.queue(move |journal: Pin<&mut Journal>| {
                            journal.apply_restore_check("ok".to_string(), String::new())
                        });
                    }
                    continue;
                }
                if let SettingsAction::Restore(backup) = &action {
                    let Some(database) = DATABASE_PATH.get() else {
                        continue;
                    };
                    let backups_dir = crate::backup::directory(database);
                    let chosen = Path::new(backup.as_str());
                    let chose = chosen
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| backup.clone());
                    crate::diagnostics::info(&format!("restoring {}", chosen.display()));

                    match crate::backup::restore_database(
                        store.as_ref(),
                        database,
                        chosen,
                        &backups_dir,
                    ) {
                        Ok(prepared) => {
                            let pre_restore = prepared.pre_restore().to_path_buf();
                            // The swap needs the file, not the open connection.
                            drop(store.take());
                            let applied = prepared.apply();
                            let applied_ok = applied.is_ok();
                            let saved = applied
                                .as_ref()
                                .map(|path| path.clone())
                                .unwrap_or_else(|_| pre_restore.clone());

                            let reopened = match applied {
                                Ok(_) => Store::open_with_migration_backup(database, &backups_dir),
                                Err(_) => {
                                    // The swap failed. Keep the live graph if it is still there and
                                    // opens; only fall back to the pre-restore copy when it does not.
                                    // Clear stale WAL/SHM sidecars before copying, or the copy would be
                                    // read alongside the old log and come back malformed.
                                    let current = if database.exists() {
                                        Store::open_with_migration_backup(database, &backups_dir)
                                            .ok()
                                    } else {
                                        None
                                    };
                                    match current {
                                        Some(opened) => Ok(opened),
                                        None => {
                                            for suffix in ["-wal", "-shm"] {
                                                let name = database
                                                    .file_name()
                                                    .and_then(|name| name.to_str())
                                                    .unwrap_or("lognotes.db");
                                                let sidecar = database
                                                    .with_file_name(format!("{name}{suffix}"));
                                                let _ = std::fs::remove_file(sidecar);
                                            }
                                            let _ = std::fs::copy(&pre_restore, database);
                                            Store::open_with_migration_backup(
                                                database,
                                                &backups_dir,
                                            )
                                        }
                                    }
                                }
                            };
                            match reopened {
                                Ok(opened) => {
                                    store = Some(opened);
                                    let note = if applied_ok {
                                        format!(
                                            "Restored {chose}; previous database saved as {}",
                                            saved.display()
                                        )
                                    } else {
                                        format!(
                                            "could not finish the restore; previous database saved as {}",
                                            saved.display()
                                        )
                                    };
                                    if applied_ok {
                                        crate::diagnostics::info(&note);
                                    } else {
                                        crate::diagnostics::error(&note);
                                    }
                                    if let Some(path) = DATABASE_PATH.get() {
                                        diagrams.images.beside_database(path);
                                        if let Some(opened) = store.as_ref() {
                                            diagrams.images.prune(opened);
                                        }
                                    }
                                    let outcome = snapshot(
                                        store.as_mut().expect("just opened"),
                                        &dates,
                                        &mode,
                                        &mut diagrams,
                                        current_remote_calendar_offset,
                                    );
                                    queue_settings(
                                        &queue,
                                        note,
                                        store.as_ref(),
                                        Some((String::new(), String::new())),
                                    );
                                    deliver(queue, outcome);
                                }
                                Err(error) => {
                                    let message = format!(
                                        "could not open the restored notes: {error}; the previous database is at {}",
                                        saved.display()
                                    );
                                    crate::diagnostics::error(&message);
                                    deliver(queue, failed_outcome(message));
                                }
                            }
                        }
                        Err(error) => {
                            let check_failed =
                                matches!(error, lognotes_core::Error::BackupCheckFailed(..));
                            let refusal = match &error {
                                lognotes_core::Error::BackupCheckFailed(name, _) => name.clone(),
                                _ => String::new(),
                            };
                            let note = format!("could not restore: {error}");
                            crate::diagnostics::error(&note);
                            if store.is_some() {
                                // The current store was never touched: say so where the user asked.
                                let state = if check_failed { "failed" } else { "" }.to_string();
                                queue_settings(
                                    &queue,
                                    note,
                                    store.as_ref(),
                                    Some((state, refusal)),
                                );
                            } else {
                                deliver(queue, failed_outcome(note));
                            }
                        }
                    }
                    continue;
                }
                let Some(store) = store.as_mut() else {
                    continue;
                };
                let _ = reconcile_opt_in_store(store);
                let (note, reload) = match action {
                    SettingsAction::Refresh => (String::new(), false),
                    SettingsAction::BackUp => {
                        let copied = DATABASE_PATH
                            .get()
                            .and_then(|database| crate::backup::now(store, database));
                        let note = match copied {
                            Some(path) => format!("Copied to {}", path.display()),
                            None => "could not write a backup".to_string(),
                        };
                        if note.starts_with("could not") {
                            crate::diagnostics::error(&note);
                        } else {
                            crate::diagnostics::info(&note);
                        }
                        (note, false)
                    }
                    SettingsAction::Export(directory) => {
                        let note =
                            match lognotes_core::export_markdown(store, Path::new(&directory)) {
                                Ok(moved) => moved_note(
                                    &format!(
                                        "Exported {} pages and {} days to {directory}",
                                        moved.pages, moved.days
                                    ),
                                    &moved,
                                ),
                                Err(error) => format!("could not export: {error}"),
                            };
                        if note.starts_with("could not") {
                            crate::diagnostics::error(&note);
                        } else {
                            crate::diagnostics::info(&note);
                        }
                        (note, false)
                    }
                    SettingsAction::Import(directory, mode) => {
                        let note = match lognotes_core::import_markdown(
                            store,
                            Path::new(&directory),
                            mode,
                        ) {
                            Ok(moved) => moved_note(
                                &format!(
                                    "Imported {} pages and {} days from {directory}",
                                    moved.pages, moved.days
                                ),
                                &moved,
                            ),
                            Err(error) => format!("could not import: {error}"),
                        };
                        if note.starts_with("could not") {
                            crate::diagnostics::error(&note);
                        } else {
                            crate::diagnostics::info(&note);
                        }
                        // Imported notes are notes: show them without asking for a restart.
                        (note, true)
                    }
                    SettingsAction::Restore(_) | SettingsAction::CheckBackup(_) => {
                        (String::new(), false)
                    }
                };
                queue_settings(&queue, note, Some(&*store), None);
                if reload {
                    let outcome = snapshot(
                        store,
                        &dates,
                        &mode,
                        &mut diagrams,
                        current_remote_calendar_offset,
                    );
                    deliver(queue, outcome);
                }
            }
            Job::Agent {
                method,
                params,
                queue,
                reply,
            } => {
                let Some(store) = store.as_mut() else {
                    let _ = reply.send(Err("LogNotes is not ready".to_string()));
                    continue;
                };
                let answer = crate::agent::handle(store, &method, &params);
                if answer.changed {
                    if let Ok(json_text) = &answer.result {
                        if let Some(line) = crate::agent::audit_line(&params, json_text) {
                            crate::diagnostics::info(&line);
                        }
                    }
                    let outcome = snapshot(
                        store,
                        &current_dates,
                        &current_mode,
                        &mut diagrams,
                        current_remote_calendar_offset,
                    );
                    deliver(queue, outcome);
                }
                let _ = reply.send(answer.result);
            }
            Job::AcceptDump {
                row,
                request,
                queue,
            } => {
                let Some(store) = store.as_mut() else {
                    let state = ai::state_error("LogNotes is not ready", "");
                    let _ = queue.queue(move |journal: Pin<&mut Journal>| {
                        journal.set_dump_state(QString::from(state.as_str()))
                    });
                    continue;
                };
                let outcome = match store.replace_block_with_tree(&request) {
                    Ok(replaced) => {
                        let mut outcome = snapshot(
                            store,
                            &current_dates,
                            &current_mode,
                            &mut diagrams,
                            current_remote_calendar_offset,
                        );
                        outcome.note = Some(format!(
                            "Replaced the dump with {} blocks",
                            replaced.inserted
                        ));
                        outcome.dump_state = Some(ai::state_idle());
                        outcome.focus_row = Some(row);
                        outcome
                    }
                    Err(error) => {
                        let mut outcome = snapshot(
                            store,
                            &current_dates,
                            &current_mode,
                            &mut diagrams,
                            current_remote_calendar_offset,
                        );
                        let message = error.to_string();
                        outcome.note = Some(message.clone());
                        outcome.dump_state = Some(ai::state_error(&message, ""));
                        outcome
                    }
                };
                deliver(queue, outcome);
            }
            Job::AiSetSetting { key, value, queue } => {
                if let Some(store) = store.as_mut() {
                    let _ = lognotes_core::ai::settings::set_setting(store, &key, &value);
                    if key.ends_with(".projects") {
                        let _ = reconcile_opt_in_store(store);
                    }
                    let data = ai::store_state(store);
                    let _ = queue.queue(move |mut journal: Pin<&mut Journal>| {
                        journal.as_mut().apply_ai_store_data(data);
                    });
                }
            }
            Job::AiProbe { queue } => {
                let enabled = store
                    .as_ref()
                    .map(|store| {
                        lognotes_core::ai::settings::read_bool(
                            store,
                            lognotes_core::ai::settings::ENABLED_KEY,
                            true,
                        )
                        .unwrap_or(false)
                    })
                    .unwrap_or(false);
                if enabled {
                    ai::probe_async(queue);
                } else {
                    let _ = queue.queue(move |mut journal: Pin<&mut Journal>| {
                        journal.as_mut().apply_ai_probe("idle", "");
                    });
                }
            }
            Job::DumpPreflight {
                generation,
                source,
                pages,
                queue,
            } => {
                let (active, language) = match store.as_ref() {
                    Some(store) => {
                        let active = lognotes_core::ai::feature_by_id("dump")
                            .map(|feature| {
                                lognotes_core::ai::feature_active(store, &feature).unwrap_or(false)
                            })
                            .unwrap_or(false);
                        let language = lognotes_core::ai::settings::load(store)
                            .map(|settings| settings.language)
                            .unwrap_or(lognotes_core::ai::Language::Auto);
                        (active, language)
                    }
                    None => (false, lognotes_core::ai::Language::Auto),
                };
                if active {
                    ai::fetch(queue, generation, source, pages, language);
                } else {
                    let failure = ai::DumpFailure {
                        message: "AI features are turned off.".to_string(),
                        raw: String::new(),
                    };
                    let _ = queue.queue(move |journal: Pin<&mut Journal>| {
                        journal.apply_dump(generation, Err(failure));
                    });
                }
            }
            Job::AiReviewPending {
                id,
                generation,
                queue,
            } => {
                let sheet = match store.as_mut() {
                    Some(store) => {
                        let pending = store.ai_pending_run(id).ok().flatten();
                        if let Some(pending) = pending
                            && pending.feature == project_digest::FEATURE_ID
                        {
                            open_digest_pending(store, &mut project_digest, pending, generation)
                        } else {
                            let sheet = ai::pending_sheet(store, id, generation);
                            let pending = store.ai_pending_run(id).ok().flatten();
                            match pending {
                                Some(pending) if pending.feature == weekly_review::FEATURE_ID => {
                                    if let Some(payload) =
                                        weekly_review::WeeklyPayload::decode(&pending.payload)
                                    {
                                        let proposal = payload.proposal();
                                        let roots = weekly_review::week_roots(store, &payload.week)
                                            .unwrap_or_default();
                                        let old_root = if roots.len() == 1 {
                                            roots.first().copied()
                                        } else {
                                            None
                                        };
                                        let warning = old_root.and_then(|root_id| {
                                            weekly_review::replacement_warning(
                                                store,
                                                &payload.week,
                                                root_id,
                                            )
                                            .ok()
                                            .flatten()
                                        });
                                        let token = weekly.token();
                                        let settings =
                                            weekly_review::WeeklyReviewSettings::from_store(store)
                                                .unwrap_or_default();
                                        let (host, model) = ai::feature_destination(
                                            store,
                                            weekly_review::FEATURE_ID,
                                        );
                                        weekly.runs.insert(
                                            token,
                                            WeeklyRun {
                                                token,
                                                generation,
                                                kind: "pending",
                                                week: weekly_review::parse_week_label(
                                                    &payload.week,
                                                )
                                                .unwrap_or_else(|| {
                                                    weekly_review::WeekRange::from_date(
                                                        chrono::Local::now().date_naive(),
                                                    )
                                                }),
                                                week_choice: String::new(),
                                                scheduled: true,
                                                sent: true,
                                                scope: None,
                                                settings,
                                                proposal: Some(proposal),
                                                run_id: Some(pending.run_id),
                                                pending_id: Some(pending.id),
                                                old_root,
                                                warning,
                                                sentence: payload.sentence,
                                                partial_notice: payload.partial_notice,
                                                partial_always: payload.partial_always,
                                                draft: None,
                                                draft_error: None,
                                                draft_revision: 0,
                                                draft_selection: None,
                                                draft_call: None,
                                                host,
                                                model,
                                            },
                                        );
                                        weekly.active = Some(token);
                                    } else {
                                        weekly.active = None;
                                    }
                                }
                                Some(pending)
                                    if pending.feature
                                        == lognotes_core::ai::day_close::FEATURE_ID =>
                                {
                                    if let Some(payload) =
                                        lognotes_core::ai::day_close::DayClosePayload::decode(
                                            &pending.payload,
                                        )
                                    {
                                        let run_row = store.ai_run_log().ok().and_then(|rows| {
                                            rows.into_iter().find(|row| row.id == pending.run_id)
                                        });
                                        let (dropped, capped) = run_row
                                            .map(|row| (row.dropped, row.capped_output))
                                            .unwrap_or((0, 0));
                                        let proposal =
                                            lognotes_core::ai::day_close::DayCloseProposal {
                                                lines: payload.lines.clone(),
                                                dropped,
                                                capped_output: capped,
                                                truncated_input: Default::default(),
                                                raw: String::new(),
                                                all_sections_enabled: payload.all_sections_enabled,
                                            };
                                        let roots = lognotes_core::ai::day_close::close_roots(
                                            store,
                                            &payload.date,
                                        )
                                        .unwrap_or_default();
                                        let old_root = if roots.len() == 1 {
                                            roots.first().copied()
                                        } else {
                                            None
                                        };
                                        let token = day_close.token();
                                        let settings =
                                        lognotes_core::ai::day_close::DayCloseSettings::from_store(
                                            store,
                                        )
                                        .unwrap_or_default();
                                        day_close.runs.insert(
                                            token,
                                            DayCloseRun {
                                                token,
                                                generation,
                                                date: payload.date,
                                                scheduled: true,
                                                sent: false,
                                                scope: None,
                                                settings,
                                                proposal: Some(proposal),
                                                run_id: Some(pending.run_id),
                                                pending_id: Some(pending.id),
                                                old_root,
                                            },
                                        );
                                        day_close.active = Some(token);
                                        weekly.active = None;
                                    } else {
                                        day_close.active = None;
                                        weekly.active = None;
                                    }
                                }
                                _ => {
                                    day_close.active = None;
                                    weekly.active = None;
                                }
                            }
                            sheet
                        }
                    }
                    None => ai::sheet_closed(),
                };
                let _ = queue.queue(move |mut journal: Pin<&mut Journal>| {
                    journal.as_mut().apply_ai_sheet(sheet);
                });
            }
            Job::AiRejectPending { id, queue } => {
                if let Some(store) = store.as_mut() {
                    let _ = store.discard_ai_pending_run(id);
                    if let Some(active) = day_close.active
                        && day_close
                            .runs
                            .get(&active)
                            .is_some_and(|run| run.pending_id == Some(id))
                    {
                        day_close.runs.remove(&active);
                        day_close.active = None;
                    }
                    if let Some(active) = weekly.active
                        && weekly
                            .runs
                            .get(&active)
                            .is_some_and(|run| run.pending_id == Some(id))
                    {
                        weekly.runs.remove(&active);
                        weekly.active = None;
                    }
                    if let Some(active) = project_digest.active
                        && project_digest
                            .runs
                            .get(&active)
                            .is_some_and(|run| run.pending_id == Some(id))
                    {
                        project_digest.runs.remove(&active);
                        project_digest.active = None;
                    }
                    let data = ai::store_state(store);
                    let _ = queue.queue(move |mut journal: Pin<&mut Journal>| {
                        journal.as_mut().apply_ai_store_data(data);
                        journal.as_mut().apply_ai_sheet(ai::sheet_closed());
                    });
                }
            }
            Job::AiTick { queue } => {
                if let Some(store) = store.as_mut() {
                    let _ = store.expire_ai_pending(&ai::now_utc_string());
                    let _ = reconcile_opt_in_store(store);
                    let _ = sweep_scheduled_day_close(store, &mut day_close, &tx, &queue);
                    let _ = sweep_scheduled_weekly(store, &mut weekly, &tx, &queue);
                    let _ = sweep_scheduled_project_digest(store, &mut project_digest, &tx, &queue);
                    let data = ai::store_state(store);
                    let _ = queue.queue(move |mut journal: Pin<&mut Journal>| {
                        journal.as_mut().apply_ai_store_data(data);
                    });
                }
            }
            Job::DayCloseStart {
                date,
                generation,
                queue,
            } => {
                if !day_close.can_start_manual() {
                    continue;
                }
                if let Some(store) = store.as_mut() {
                    start_day_close_manual(store, &mut day_close, generation, &date, &queue, &tx);
                }
            }
            Job::DayCloseSend { generation, queue } => {
                let Some(store) = store.as_mut() else {
                    continue;
                };
                if !day_close.can_send(generation) {
                    continue;
                }
                let Some(active) = day_close.active else {
                    continue;
                };
                if let Some(run) = day_close.runs.get_mut(&active) {
                    run.sent = true;
                }
                let spawned = day_close
                    .runs
                    .get(&active)
                    .is_some_and(|run| spawn_day_close_provider(store, run, &queue, &tx, true));
                if !spawned {
                    day_close.runs.remove(&active);
                    day_close.active = None;
                }
            }
            Job::DayCloseFinish {
                token,
                generation,
                call,
                queue,
            } => {
                if let Some(store) = store.as_mut() {
                    finish_day_close(store, &mut day_close, token, generation, call, &queue);
                }
            }
            Job::DayCloseAccept {
                generation,
                accepted,
                queue,
            } => {
                let Some(store) = store.as_mut() else {
                    continue;
                };
                let Some(active) = day_close.active else {
                    continue;
                };
                let Some(run) = day_close.runs.get(&active) else {
                    continue;
                };
                if run.generation != generation {
                    continue;
                }
                let date = run.date.clone();
                let pending_id = run.pending_id;
                let run_id = run.run_id;
                let Some(proposal) = run.proposal.clone() else {
                    continue;
                };
                let accepted_set = parse_accepted_indices(&accepted);
                let selected: Vec<&lognotes_core::ai::day_close::DayCloseLine> = proposal
                    .lines
                    .iter()
                    .enumerate()
                    .filter(|(index, _)| accepted_set.contains(index))
                    .map(|(_, line)| line)
                    .collect();
                if selected.is_empty() {
                    continue;
                }
                let roots =
                    lognotes_core::ai::day_close::close_roots(store, &date).unwrap_or_default();
                if roots.len() > 1 {
                    let sentence = duplicate_close_sentence();
                    let _ = store.log_ai_refusal(
                        lognotes_core::ai::day_close::FEATURE_ID,
                        &date,
                        Some(&date),
                        None,
                        None,
                        sentence,
                        None,
                    );
                    let sheet = day_close_sheet(
                        generation,
                        &date,
                        "error",
                        "",
                        "",
                        sentence,
                        "",
                        true,
                        &[],
                        0,
                        0,
                        proposal.all_sections_enabled,
                        None,
                        true,
                        "day_close",
                        pending_id,
                    );
                    queue_sheet(&queue, sheet);
                    queue_store_state(&queue, ai::store_state(store));
                    continue;
                }
                let old_root = roots.first().copied();
                let written = match lognotes_core::ai::day_close::write_close(
                    store, &date, old_root, &selected,
                ) {
                    Ok(written) => written,
                    Err(_) => continue,
                };
                let complete = proposal.complete_when_accepting(selected.len());
                let accepted_at = ai::now_utc_string();
                if let Some(pending_id) = pending_id {
                    let _ = store.accept_ai_pending_run(
                        pending_id,
                        &accepted_at,
                        &written.output_hash,
                        complete,
                    );
                } else if let Some(run_id) = run_id {
                    let _ =
                        store.accept_ai_run(run_id, &accepted_at, &written.output_hash, complete);
                }
                day_close.runs.remove(&active);
                day_close.active = None;
                let outcome = snapshot(
                    store,
                    &current_dates,
                    &current_mode,
                    &mut diagrams,
                    current_remote_calendar_offset,
                );
                let data = ai::store_state(store);
                let closed = ai::sheet_closed();
                let _ = queue.clone().queue(move |mut journal: Pin<&mut Journal>| {
                    journal.as_mut().apply(outcome);
                    journal.as_mut().apply_ai_store_data(data);
                    journal.as_mut().apply_ai_sheet(closed);
                });
            }
            Job::DayCloseCopySheet {
                generation,
                accepted,
                queue,
            } => {
                let Some(store) = store.as_ref() else {
                    continue;
                };
                let Some(active) = day_close.active else {
                    continue;
                };
                let copied = {
                    let Some(run) = day_close.runs.get(&active) else {
                        continue;
                    };
                    if run.generation != generation {
                        continue;
                    }
                    let Some(proposal) = run.proposal.as_ref() else {
                        continue;
                    };
                    let indices = parse_accepted_indices(&accepted);
                    lognotes_core::ai::day_close::standup_from_proposal(
                        store, &run.date, proposal, &indices,
                    )
                    .ok()
                };
                if let Some(standup) = copied {
                    let nonce = day_close.next_copy_nonce();
                    let _ = queue.clone().queue(move |mut journal: Pin<&mut Journal>| {
                        journal.as_mut().apply_ai_copy(
                            standup.text,
                            standup.sentence,
                            "sheet",
                            nonce,
                        );
                    });
                }
            }
            Job::DayCloseCopyRoot { block_id, queue } => {
                let Some(store) = store.as_ref() else {
                    continue;
                };
                let copied = lognotes_core::ai::day_close::standup_from_root(store, block_id)
                    .ok()
                    .flatten();
                if let Some(standup) = copied {
                    let nonce = day_close.next_copy_nonce();
                    let _ = queue.clone().queue(move |mut journal: Pin<&mut Journal>| {
                        journal.as_mut().apply_ai_copy(
                            standup.text,
                            standup.sentence,
                            "root",
                            nonce,
                        );
                    });
                }
            }
            Job::DayCloseCancel { generation } => {
                if let Some(active) = day_close.active
                    && day_close
                        .runs
                        .get(&active)
                        .is_some_and(|run| run.generation == generation)
                {
                    day_close.runs.remove(&active);
                    day_close.active = None;
                }
            }
            Job::WeeklyStart { generation, queue } => {
                if !weekly.can_start_manual() {
                    continue;
                }
                if let Some(store) = store.as_mut() {
                    start_weekly_manual(store, &mut weekly, generation, &queue, &tx);
                }
            }
            Job::WeeklySelectWeek {
                generation,
                choice,
                queue,
            } => {
                if let Some(store) = store.as_mut() {
                    weekly_select_week(store, &mut weekly, generation, &choice, &queue);
                }
            }
            Job::WeeklySend { generation, queue } => {
                if let Some(store) = store.as_mut() {
                    weekly_send(store, &mut weekly, generation, &queue, &tx);
                }
            }
            Job::WeeklyFinish {
                token,
                generation,
                call,
                queue,
            } => {
                if let Some(store) = store.as_mut() {
                    finish_weekly(store, &mut weekly, token, generation, call, &queue);
                }
            }
            Job::WeeklyAccept {
                generation,
                accepted,
                include_draft,
                queue,
            } => {
                let Some(store) = store.as_mut() else {
                    continue;
                };
                match weekly_accept_core(
                    store,
                    &mut weekly,
                    generation,
                    &accepted,
                    include_draft,
                    &queue,
                ) {
                    WeeklyAcceptResult::Written { data, closed } => {
                        let outcome = snapshot(
                            store,
                            &current_dates,
                            &current_mode,
                            &mut diagrams,
                            current_remote_calendar_offset,
                        );
                        let _ = queue.clone().queue(move |mut journal: Pin<&mut Journal>| {
                            journal.as_mut().apply(outcome);
                            journal.as_mut().apply_ai_store_data(data);
                            journal.as_mut().apply_ai_sheet(closed);
                        });
                    }
                    WeeklyAcceptResult::Done => {}
                }
            }
            Job::WeeklyDraftStart {
                generation,
                accepted,
                queue,
            } => {
                if let Some(store) = store.as_ref() {
                    weekly_draft_start(store, &mut weekly, generation, &accepted, &queue, &tx);
                }
            }
            Job::WeeklyDraftSend { generation, queue } => {
                if let Some(store) = store.as_ref() {
                    weekly_draft_send(store, &mut weekly, generation, &queue, &tx);
                }
            }
            Job::WeeklyDraftCancel { generation, queue } => {
                weekly_draft_cancel(&mut weekly, generation, &queue);
            }
            Job::WeeklyDraftSelectionChanged { generation, queue } => {
                weekly_draft_selection_changed(&mut weekly, generation, &queue);
            }
            Job::WeeklyDraftFinish {
                call_id,
                generation,
                call,
                queue,
            } => {
                finish_weekly_draft(&mut weekly, generation, call_id, call, &queue);
            }
            Job::WeeklyCancel { generation } => {
                weekly_cancel(&mut weekly, generation);
            }
            Job::DigestStart {
                page,
                full,
                generation,
                queue,
            } => {
                if let Some(store) = store.as_mut() {
                    start_digest_manual(
                        store,
                        &mut project_digest,
                        generation,
                        &page,
                        full,
                        &queue,
                        &tx,
                    );
                }
            }
            Job::DigestFull { generation, queue } => {
                if let Some(store) = store.as_mut() {
                    digest_confirm_to_full(store, &mut project_digest, generation, &queue);
                }
            }
            Job::DigestSend { generation, queue } => {
                if let Some(store) = store.as_mut() {
                    digest_send(store, &mut project_digest, generation, &queue, &tx);
                }
            }
            Job::DigestFinish { token, call, queue } => {
                if let Some(store) = store.as_mut() {
                    let in_batch = project_digest
                        .batch
                        .as_ref()
                        .is_some_and(|batch| batch.token == Some(token));
                    let needs_snapshot = if in_batch {
                        finish_digest_batch(store, &mut project_digest, token, call, &queue, &tx)
                    } else {
                        finish_digest_provider(store, &mut project_digest, token, call, &queue)
                    };
                    if needs_snapshot {
                        let outcome = snapshot(
                            store,
                            &current_dates,
                            &current_mode,
                            &mut diagrams,
                            current_remote_calendar_offset,
                        );
                        deliver(queue, outcome);
                    }
                }
            }
            Job::DigestAccept {
                generation,
                accepted,
                clear_brief,
                queue,
            } => {
                if let Some(store) = store.as_mut() {
                    let needs_snapshot = digest_accept(
                        store,
                        &mut project_digest,
                        generation,
                        &accepted,
                        clear_brief,
                        &queue,
                    );
                    if needs_snapshot {
                        let outcome = snapshot(
                            store,
                            &current_dates,
                            &current_mode,
                            &mut diagrams,
                            current_remote_calendar_offset,
                        );
                        deliver(queue, outcome);
                    }
                }
            }
            Job::DigestConfirmBack { generation, queue } => {
                if let Some(store) = store.as_ref() {
                    digest_confirm_back(store, &mut project_digest, generation, &queue);
                }
            }
            Job::DigestStaleRefresh { generation, queue } => {
                if let Some(store) = store.as_mut() {
                    digest_stale_refresh(store, &mut project_digest, generation, &queue, &tx);
                }
            }
            Job::DigestAdvance { generation, queue } => {
                if let Some(store) = store.as_mut() {
                    let needs_snapshot =
                        digest_advance(store, &mut project_digest, generation, &queue);
                    if needs_snapshot {
                        let outcome = snapshot(
                            store,
                            &current_dates,
                            &current_mode,
                            &mut diagrams,
                            current_remote_calendar_offset,
                        );
                        deliver(queue, outcome);
                    }
                }
            }
            Job::DigestRefreshAll { generation, queue } => {
                if let Some(store) = store.as_mut() {
                    start_digest_refresh_all(store, &mut project_digest, generation, &queue);
                }
            }
            Job::DigestBatchSend { generation, queue } => {
                if let Some(store) = store.as_mut() {
                    digest_batch_send(store, &mut project_digest, generation, &queue, &tx);
                }
            }
            Job::DigestCancel { generation } => {
                if let Some(active) = project_digest.active
                    && project_digest
                        .runs
                        .get(&active)
                        .is_some_and(|run| run.generation == generation)
                {
                    project_digest.runs.remove(&active);
                    project_digest.active = None;
                }
                if project_digest
                    .batch
                    .as_ref()
                    .is_some_and(|batch| batch.generation == generation)
                {
                    project_digest.batch = None;
                }
            }
            Job::DigestOptIn { page, opted, queue } => {
                if let Some(store) = store.as_mut() {
                    if let Ok(Some(page)) = store.page_by_name(&page) {
                        if opted {
                            let _ = project_digest::add_opted_in(store, page.id);
                        } else {
                            let _ = project_digest::remove_opted_in(store, page.id);
                        }
                        let verb = if opted { "added to" } else { "removed from" };
                        let sentence = format!("{} {verb} scheduled refresh.", page.name);
                        queue_note_and_announce(&queue, None, Some(sentence));
                    }
                    let data = ai::store_state(store);
                    queue_store_state(&queue, data);
                }
            }
            Job::DigestRemoveOptIn { page_id, queue } => {
                if let Some(store) = store.as_mut() {
                    let name = store
                        .page(page_id)
                        .ok()
                        .map(|page| page.name)
                        .unwrap_or_default();
                    let _ = project_digest::remove_opted_in(store, page_id);
                    if !name.is_empty() {
                        queue_note_and_announce(
                            &queue,
                            None,
                            Some(format!("{name} removed from scheduled refresh.")),
                        );
                    }
                    let data = ai::store_state(store);
                    queue_store_state(&queue, data);
                }
            }
            Job::DigestDismissReconciliation { queue } => {
                if let Some(store) = store.as_mut() {
                    let _ = project_digest::dismiss_reconciliation(store);
                    let data = ai::store_state(store);
                    queue_store_state(&queue, data);
                }
            }
            Job::AiFixturePending { queue } => {
                if let Some(store) = store.as_mut() {
                    let now = ai::now_utc_string();
                    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
                    if let Ok(run) = store.record_ai_run(&lognotes_core::NewRunLog {
                        feature: "day_close",
                        period: &today,
                        schedule_period: Some(&today),
                        subject_id: None,
                        started_at: Some(&now),
                        outcome: lognotes_core::RunOutcome::Success,
                        billed: true,
                        sentence: "Closed the day.",
                        dropped: 0,
                        capped_output: 0,
                        truncated_input_blocks: 0,
                        truncated_input_days: 0,
                        source_hash: Some("fixture-source"),
                        output_hash: Some("fixture-output"),
                    }) && store
                        .create_ai_pending_run(&lognotes_core::NewPendingRun {
                            run_id: run,
                            feature: "day_close",
                            period: &today,
                            subject_id: None,
                            payload: "{}",
                            created_at: Some(&now),
                            expires_at: None,
                        })
                        .is_ok()
                    {
                        let data = ai::store_state(store);
                        let _ = queue.queue(move |mut journal: Pin<&mut Journal>| {
                            journal.as_mut().apply_ai_store_data(data);
                        });
                    }
                }
            }
            Job::Flush { command, done } => {
                current_remote_calendar_offset =
                    remote_calendar_offset_after(current_remote_calendar_offset, &command);
                if let Some(store) = store.as_mut() {
                    let _ = run_command(store, command);
                }
                let _ = done.send(());
            }
            Job::SaveDocument { name, document } => {
                if let Some(store) = store.as_mut()
                    && let Ok(Some(board)) = store.board_by_name(&name)
                {
                    if let Err(error) = store.save_board_document(board.page_id, &document) {
                        crate::diagnostics::warn(&format!(
                            "could not save the board document: {error}"
                        ));
                    }
                }
            }
            Job::Blocks { ids, queue } => {
                let Some(store) = store.as_mut() else {
                    continue;
                };
                let json = block_map_json(store, &ids, &mut diagrams);
                let _ = queue.queue(move |journal: Pin<&mut Journal>| journal.apply_blocks(json));
            }
            Job::LoadMore { dates, mode, queue } => {
                if !matches!(&mode, Mode::Journal) {
                    continue;
                }
                current_dates = dates.clone();
                current_mode = mode.clone();
                let Some(store) = store.as_mut() else {
                    continue;
                };
                let outcome = snapshot(
                    store,
                    &dates,
                    &mode,
                    &mut diagrams,
                    current_remote_calendar_offset,
                );
                let _ = queue.queue(move |journal: Pin<&mut Journal>| journal.apply_more(outcome));
            }
            Job::Run {
                command,
                dates,
                mode,
                queue,
            } => {
                current_dates = dates.clone();
                current_mode = mode.clone();
                let Some(store) = store.as_mut() else {
                    continue;
                };
                let soft_command = matches!(
                    command.as_ref(),
                    Some(
                        Command::BoardCreate { .. }
                            | Command::SaveCustomTheme { .. }
                            | Command::DeleteCustomTheme { .. }
                    )
                );
                if let Some(command) = &command {
                    current_remote_calendar_offset =
                        remote_calendar_offset_after(current_remote_calendar_offset, command);
                }
                let run = match command {
                    Some(command) => run_command(store, command),
                    None => Ok(None),
                };
                // A named page can disappear under the view (undoing its rename). Fall back to the
                // journal rather than leaving an empty page you could type into and recreate.
                let mut mode = mode;
                if let Mode::Page(name) = &mode {
                    if !lognotes_core::is_date_name(name)
                        && store.page_by_name(name).ok().flatten().is_none()
                    {
                        mode = Mode::Journal;
                    }
                }
                let outcome = match run {
                    Ok(note) => {
                        let mut outcome = snapshot(
                            store,
                            &dates,
                            &mode,
                            &mut diagrams,
                            current_remote_calendar_offset,
                        );
                        if note.is_some() {
                            outcome.note = note;
                        }
                        outcome
                    }
                    Err(error) if soft_command => {
                        // A refused gesture must not replace the canvas with the fatal error pane.
                        let mut outcome = snapshot(
                            store,
                            &dates,
                            &mode,
                            &mut diagrams,
                            current_remote_calendar_offset,
                        );
                        outcome.note = Some(error);
                        outcome
                    }
                    Err(error) => Outcome {
                        error: Some(error),
                        days: Vec::new(),
                        agenda: Vec::new(),
                        diagrams: HashMap::new(),
                        images: HashMap::new(),
                        page: None,
                        sidebar: sidebar_json(store),
                        theme: theme::resolve_bundle(store).active.id,
                        themes: theme::resolve_bundle(store).to_json(),
                        font_family: theme::effective_font_family(
                            store,
                            &theme::resolve_bundle(store),
                        ),
                        note_size: note_size_value(store),
                        view: "journal",
                        board: None,
                        search_rows: Vec::new(),
                        page_favourite: false,
                        note: None,
                        backup_warning: String::new(),
                        page_names: page_names_json(store),
                        board_names: board_names_json(store),
                        dump_state: None,
                        focus_row: None,
                        mode: mode.clone(),
                        ready: true,
                        can_undo: store.can_undo(),
                        can_redo: store.can_redo(),
                        remote: RemoteSummary::default(),
                    },
                };
                deliver(queue, outcome);
            }
        }
    }
}

/// A folder as a `file://` URL, so QML can hand it to the system's file manager.
fn url_of(path: &Path) -> QString {
    QString::from(
        QUrl::from_local_file(&QString::from(path.to_string_lossy().as_ref()))
            .to_string()
            .to_string()
            .as_str(),
    )
}

fn page_names_list(json: &str) -> Vec<String> {
    serde_json::from_str(json).unwrap_or_default()
}

/// The backups there are, newest first, as `[{"name": "…", "bytes": 1234}]`.
fn page_names_json(store: &Store) -> String {
    let pages = store.pages().unwrap_or_default();
    let mut out = String::from("[");
    for (index, page) in pages.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(&json_string(&page.name));
    }
    out.push(']');
    out
}

/// The board pages' names as JSON, in name order.
fn board_names_json(store: &Store) -> String {
    let names = store.board_names().unwrap_or_default();
    let mut out = String::from("[");
    for (index, name) in names.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(&json_string(name));
    }
    out.push(']');
    out
}

fn backups_json() -> String {
    let copies = DATABASE_PATH
        .get()
        .map(|database| crate::backup::copies(&crate::backup::directory(database)))
        .unwrap_or_default();

    let mut out = String::from("[");
    for (index, copy) in copies.iter().rev().enumerate() {
        let Some(name) = copy.path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let bytes = std::fs::metadata(&copy.path)
            .map(|meta| meta.len())
            .unwrap_or(0);
        if index > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "{{\"name\": \"{name}\", \"bytes\": {bytes}, \"kind\": \"{}\", \"failedCheck\": {}, \"path\": {}}}",
            copy.kind.label(),
            copy.failed_check,
            json_string(&copy.path.to_string_lossy())
        ));
    }
    out.push(']');
    out
}

/// The disk-use figures for Settings, computed off the GUI thread. `None` means the value could not
/// be read and must reach QML as unavailable (`-1`), never as zero.
#[derive(Clone, Debug, PartialEq)]
struct StorageUse {
    image_count: Option<u64>,
    image_bytes: Option<u64>,
    cache_bytes: Option<u64>,
    backup_count: Option<u64>,
    backup_bytes: Option<u64>,
}

impl StorageUse {
    fn qml_values(&self) -> (i64, i64, i64, i64, i64) {
        let value =
            |bytes: Option<u64>| bytes.map_or(-1, |bytes| i64::try_from(bytes).unwrap_or(i64::MAX));
        (
            value(self.image_count),
            value(self.image_bytes),
            value(self.cache_bytes),
            value(self.backup_count),
            value(self.backup_bytes),
        )
    }
}

/// Read the stored image aggregate, cache size, and backup count/total for a database folder.
/// Kept separate from the global database path so the aggregates are unit-testable.
fn storage_use(store: Option<&Store>, database: Option<&Path>) -> StorageUse {
    let (image_count, image_bytes) = match store.map(Store::asset_usage) {
        Some(Ok((count, bytes))) => (Some(count), Some(bytes)),
        Some(Err(_)) | None => (None, None),
    };
    let cache_bytes = database.and_then(crate::images::cache_bytes);
    let (backup_count, backup_bytes) = match database
        .and_then(|database| crate::backup::usage(&crate::backup::directory(database)))
    {
        Some((count, bytes)) => (Some(count), Some(bytes)),
        None => (None, None),
    };
    StorageUse {
        image_count,
        image_bytes,
        cache_bytes,
        backup_count,
        backup_bytes,
    }
}

/// The backups list, the persistent check warning, and the storage figures, computed together on
/// the worker.
fn settings_state(store: Option<&Store>) -> (String, String, StorageUse) {
    let database = DATABASE_PATH.get().map(PathBuf::as_path);
    (
        backups_json(),
        backup_warning_json(),
        storage_use(store, database),
    )
}

/// Queue the refreshed settings state onto the GUI thread, optionally with a restore-check state.
fn queue_settings(
    queue: &CxxQtThread<Journal>,
    note: String,
    store: Option<&Store>,
    restore: Option<(String, String)>,
) {
    let (backups, warning, usage) = settings_state(store);
    let (image_count, image_bytes, cache_bytes, backup_count, backup_bytes) = usage.qml_values();
    let ai_data = store.map(ai::store_state);
    let _ = queue.clone().queue(move |mut journal: Pin<&mut Journal>| {
        journal.as_mut().apply_settings(
            note,
            backups,
            warning,
            image_count,
            image_bytes,
            cache_bytes,
            backup_count,
            backup_bytes,
        );
        if let Some(data) = ai_data {
            journal.as_mut().apply_ai_store_data(data);
        }
        if let Some((state, error)) = restore {
            journal.as_mut().apply_restore_check(state, error);
        }
    });
}

/// The failed-check warning as one JSON value: the copy that failed, the newest copy that has not
/// failed, and whether the byte ceiling is currently crossed while pruning is frozen.
fn backup_warning_json() -> String {
    let Some(database) = DATABASE_PATH.get() else {
        return String::new();
    };
    let dir = crate::backup::directory(database);
    let Some(failure) = crate::backup::CheckFailure::read(&dir) else {
        return String::new();
    };
    let copies = crate::backup::copies(&dir);
    let last_good = copies
        .iter()
        .rev()
        .find(|copy| {
            !copy.failed_check
                && copy
                    .path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_none_or(|name| name != failure.copy)
        })
        .and_then(|copy| copy.path.file_name())
        .and_then(|name| name.to_str())
        .unwrap_or("");
    let failed_kind = copies
        .iter()
        .find(|copy| {
            copy.path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name == failure.copy)
        })
        .map(|copy| copy.kind.label())
        .unwrap_or("daily");
    let ceiling_exceeded = crate::backup::folder_bytes(&dir) > crate::backup::BACKUP_CEILING_BYTES;
    format!(
        "{{\"failed\": {}, \"failedKind\": {}, \"lastGood\": {}, \"ceilingExceeded\": {}}}",
        json_string(&failure.copy),
        json_string(failed_kind),
        json_string(last_good),
        ceiling_exceeded
    )
}

fn failed_outcome(error: String) -> Outcome {
    Outcome {
        error: Some(error),
        days: Vec::new(),
        agenda: Vec::new(),
        diagrams: HashMap::new(),
        images: HashMap::new(),
        page: None,
        sidebar: "{\"favourites\":[],\"recent\":[]}".to_string(),
        theme: "light".to_string(),
        themes: theme::builtins_json(),
        font_family: String::new(),
        note_size: lognotes_core::NOTE_SIZE_DEFAULT,
        view: "journal",
        board: None,
        search_rows: Vec::new(),
        page_favourite: false,
        note: None,
        backup_warning: String::new(),
        page_names: "[]".to_string(),
        board_names: "[]".to_string(),
        dump_state: None,
        focus_row: None,
        mode: Mode::Journal,
        ready: false,
        can_undo: false,
        can_redo: false,
        remote: RemoteSummary::default(),
    }
}

fn deliver(queue: CxxQtThread<Journal>, outcome: Outcome) {
    let _ = queue.queue(move |journal: Pin<&mut Journal>| journal.apply(outcome));
}

/// The export/import report line, with the images it moved and the ones it could not.
fn moved_note(base: &str, moved: &lognotes_core::Moved) -> String {
    let mut note = base.to_string();
    if moved.images > 0 {
        note.push_str(&format!(
            ", {} image{}",
            moved.images,
            if moved.images == 1 { "" } else { "s" }
        ));
    }
    if moved.images_missing > 0 {
        note.push_str(&format!(
            " ({} image{} missing)",
            moved.images_missing,
            if moved.images_missing == 1 { "" } else { "s" }
        ));
    }
    note
}

/// Run one command. The answer is a note for the quiet line — an image refusal names its file
/// there — or an error, which the caller shows instead of the column unless the command is soft.
fn run_command(store: &mut Store, command: Command) -> Result<Option<String>, String> {
    // The image routes answer with a note rather than an error: a refusal is one quiet line,
    // and the column — token, typing and all — stays exactly as it was.
    match command {
        Command::AttachImage {
            destination,
            block_id,
            content,
            caret,
            bytes,
            alt,
        } => {
            return Ok(attach_images(
                store,
                &destination,
                block_id,
                &content,
                caret,
                &[(bytes, alt)],
            ));
        }
        Command::AttachImageFiles {
            destination,
            block_id,
            content,
            caret,
            paths,
        } => {
            return Ok(attach_image_files(
                store,
                &destination,
                block_id,
                &content,
                caret,
                &paths,
            ));
        }
        command => run_plain_command(store, command).map(|()| None),
    }
}

/// The length in characters of the reference an alt will be inserted as:
/// `![<sanitised alt>](asset:<64 hex>)`. The shell puts the caret past it.
fn reference_len(alt: &str) -> i32 {
    (lognotes_core::markdown::sanitise_alt(alt).chars().count() + 75) as i32
}

/// Attach validated-or-not image bytes to a block (or materialise its placeholder), answering
/// with the refusal line when the core says no. Nothing changes on a refusal.
fn attach_images(
    store: &mut Store,
    destination: &Destination,
    block_id: i32,
    content: &str,
    caret: usize,
    images: &[(Vec<u8>, String)],
) -> Option<String> {
    let borrowed: Vec<(&[u8], &str)> = images
        .iter()
        .map(|(bytes, alt)| (bytes.as_slice(), alt.as_str()))
        .collect();
    let done = if block_id < 0 {
        page_for(store, destination).and_then(|page| {
            store
                .insert_block_with_images(page, content, caret, &borrowed)
                .map(|_| ())
                .map_err(|error| error.to_string())
        })
    } else {
        store
            .attach_images_with_content(block_id as i64, content, caret, &borrowed)
            .map(|_| ())
            .map_err(|error| error.to_string())
    };
    done.err()
        .map(|error| format!("could not attach image: {error}"))
}

/// Read dropped or picked files on the worker, refuse each non-image by name, and land the
/// images in drop order as one undo step. The note names every refusal, and only refusals.
fn attach_image_files(
    store: &mut Store,
    destination: &Destination,
    block_id: i32,
    content: &str,
    caret: usize,
    paths: &[String],
) -> Option<String> {
    let mut images: Vec<(Vec<u8>, String)> = Vec::new();
    let mut refusals: Vec<String> = Vec::new();
    for path in paths {
        let name = Path::new(path)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.clone());
        match std::fs::read(path) {
            Ok(bytes) => match lognotes_core::validate_image(&bytes) {
                Ok(_) => {
                    let alt = Path::new(path)
                        .file_stem()
                        .map(|stem| stem.to_string_lossy().into_owned())
                        .filter(|stem| !stem.trim().is_empty())
                        .unwrap_or_else(|| "Image".to_string());
                    images.push((bytes, alt));
                }
                Err(error) => refusals.push(format!("{name}: {error}")),
            },
            Err(error) => refusals.push(format!("{name}: {error}")),
        }
    }
    let mut note = if images.is_empty() {
        None
    } else {
        attach_images(store, destination, block_id, content, caret, &images)
    };
    if !refusals.is_empty() {
        let refused = format!("could not attach {}", refusals.join("; "));
        note = Some(match note {
            Some(note) => format!("{note}; {refused}"),
            None => refused,
        });
    }
    note
}

fn run_plain_command(store: &mut Store, command: Command) -> Result<(), String> {
    let fail = |error: lognotes_core::Error| error.to_string();

    match command {
        Command::BoardCreate { name } => store.create_board(&name).map(|_| ()).map_err(fail),
        Command::Update { block_id, text } => {
            store.update_content(block_id as i64, &text).map_err(fail)
        }
        Command::OpenPage { name } => {
            // Opening a page from a link can name one that was never written: create it, so the
            // click lands on a page you can type in, and record the visit for the sidebar.
            let page = store.ensure_page(&name).map_err(fail)?;
            store.record_visit(page).map_err(fail)?;
            Ok(())
        }
        Command::SetTheme { name } => theme::activate_theme(store, &name),
        Command::SetFontFamily { name } => theme::apply_font(store, &name),
        Command::SaveCustomTheme { json } => theme::save_custom(store, &json).map(|_| ()),
        Command::DeleteCustomTheme { id } => theme::delete_custom(store, &id),
        Command::SetNoteSize { size } => store
            .set_setting("note_size", &size.to_string())
            .map_err(fail),
        Command::SetFavourite { name, favourite } => {
            let page = store.ensure_page(&name).map_err(fail)?;
            store.set_favourite(page, favourite).map_err(fail)
        }
        Command::Materialize { destination, text } => {
            let page = page_for(store, &destination)?;
            store.insert_block(page, None, &text).map_err(fail)?;
            Ok(())
        }
        Command::Submit {
            destination,
            block_id,
            text,
            offset,
        } => {
            let page = page_for(store, &destination)?;
            let boundary = text
                .char_indices()
                .nth(offset)
                .map(|(index, _)| index)
                .unwrap_or(text.len());
            // Write the whole text first: `split_block` cuts what is stored, so trimming it to the left
            // half beforehand would throw the tail away.
            let target = if block_id < 0 {
                store.insert_block(page, None, &text).map_err(fail)?
            } else {
                store.update_content(block_id as i64, &text).map_err(fail)?;
                block_id as i64
            };
            if boundary >= text.len() {
                store.insert_block(page, Some(target), "").map_err(fail)?;
            } else {
                store.split_block(target, boundary).map_err(fail)?;
            }
            Ok(())
        }
        Command::Indent { block_id } => store.indent(block_id as i64).map_err(fail),
        Command::Outdent { block_id } => store.outdent(block_id as i64).map_err(fail),
        Command::IndentWithContent { block_id, text } => store
            .indent_with_content(block_id as i64, &text)
            .map_err(fail),
        Command::OutdentWithContent { block_id, text } => store
            .outdent_with_content(block_id as i64, &text)
            .map_err(fail),
        Command::Delete { block_id } => store.delete_block(block_id as i64).map_err(fail),
        Command::SetMarker { block_id, marker } => {
            store.set_marker(block_id as i64, marker).map_err(fail)
        }
        Command::SetMarkerWithContent {
            block_id,
            marker,
            text,
        } => store
            .set_marker_with_content(block_id as i64, marker, &text)
            .map_err(fail),
        Command::SetScheduled { block_id, date } => store
            .set_scheduled(block_id as i64, date.as_deref())
            .map_err(fail),
        Command::SetScheduledWithContent {
            block_id,
            date,
            text,
        } => store
            .set_scheduled_with_content(block_id as i64, date.as_deref(), &text)
            .map_err(fail),
        Command::SetCollapsed {
            block_id,
            collapsed,
        } => store
            .set_collapsed(block_id as i64, collapsed)
            .map_err(fail),
        Command::SetDayMode { date, mode } => store.set_day_mode(&date, mode).map_err(fail),
        // The calendar offset is the worker loop's view state, applied there before this runs;
        // the store has nothing to write for it.
        Command::ShiftRemoteCalendar { .. } | Command::ResetRemoteCalendar => Ok(()),
        // The image routes are answered in `run_command`, which owns the note line.
        Command::AttachImage { .. } | Command::AttachImageFiles { .. } => Ok(()),
        Command::Undo => store.undo().map(|_| ()).map_err(fail),
        Command::Redo => store.redo().map(|_| ()).map_err(fail),
    }
}

/// The full results of a query, as rows: a heading, then the pages whose name matched and the blocks
/// whose text did. Block rows carry the block and where it lives, so their "from …" label can go there.
fn search_outcome(store: &Store, query: &str, calendar_offset: i32) -> Outcome {
    let bundle = theme::resolve_bundle(store);
    let colours = bundle.active.ink();
    let found = store
        .search(query, ALL_PAGES, ALL_BLOCKS)
        .unwrap_or_default();
    let mut rows = vec![section_row(
        Kind::PageHeader,
        &format!("All results ({}) · {query}", found.total),
    )];

    if !found.pages.is_empty() {
        rows.push(section_row(Kind::ReferenceHeader, "Pages"));
        for page in &found.pages {
            rows.push(Row {
                kind: Kind::SearchPage,
                date: String::new(),
                block_id: -1,
                depth: 0,
                html: markdown::to_html(&page.name, &colours),
                text: page.name.clone(),
                marker: None,
                scheduled: None,
                source: String::new(),
                overdue: false,
                diagram: String::new(),
                diagram_error: String::new(),
                images: String::new(),
                collapsed: false,
                children: 0,
                day_mode: None,
                written: false,
                closed: false,
            });
        }
    }

    if !found.blocks.is_empty() {
        rows.push(section_row(Kind::ReferenceHeader, "Blocks"));
        for hit in &found.blocks {
            let entry = ReferenceRow {
                block: hit.block.clone(),
                page_name: hit.page_name.clone(),
                journal_date: hit.journal_date.clone(),
                kind: ReferenceKind::Mention,
            };
            let mut row = reference_row(&entry, Kind::ReferenceRow, &bundle.active);
            row.html = highlighted(&hit.snippet, hit.matched, &colours);
            rows.push(row);
        }
    }

    let remote = remote_summary(store, calendar_offset);
    Outcome {
        error: None,
        days: Vec::new(),
        agenda: Vec::new(),
        diagrams: HashMap::new(),
        images: HashMap::new(),
        page: None,
        sidebar: sidebar_json(store),
        theme: bundle.active.id.clone(),
        themes: bundle.to_json(),
        font_family: theme::effective_font_family(store, &bundle),
        note_size: note_size_value(store),
        view: "search",
        board: None,
        search_rows: rows,
        page_favourite: false,
        note: bundle.notice.clone(),
        backup_warning: String::new(),
        page_names: page_names_json(store),
        board_names: board_names_json(store),
        dump_state: None,
        focus_row: None,
        mode: Mode::Search(query.to_string()),
        ready: true,
        can_undo: store.can_undo(),
        can_redo: store.can_redo(),
        remote,
    }
}

/// A block snippet rendered like any other row, with the words that matched picked out.
/// The core's marked rendering brackets an image reference to its alt and highlights a
/// match inside that alt, so the bridge only forwards the matched range.
fn highlighted(snippet: &str, matched: Option<(usize, usize)>, colours: &markdown::Ink) -> String {
    match matched {
        Some(range) => markdown::to_html_marked(snippet, range, colours),
        None => markdown::to_html(snippet, colours),
    }
}

/// The page a block should be created on, making it — and its day, or its name — exist if it does not.
fn page_for(store: &mut Store, destination: &Destination) -> Result<i64, String> {
    let fail = |error: lognotes_core::Error| error.to_string();
    match destination {
        Destination::Day(date) => store.ensure_journal_page(date).map_err(fail),
        Destination::Page(name) => store.ensure_page(name).map_err(fail),
    }
}

fn snapshot(
    store: &mut Store,
    dates: &[String],
    mode: &Mode,
    diagrams: &mut WorkerArt,
    calendar_offset: i32,
) -> Outcome {
    let outcome = build_snapshot(store, dates, mode, diagrams, calendar_offset);
    let hashes: HashSet<String> = outcome
        .images
        .values()
        .flatten()
        .map(|picture| picture.hash.clone())
        .collect();
    diagrams.images.finish_snapshot(store, hashes);
    outcome
}

fn build_snapshot(
    store: &mut Store,
    dates: &[String],
    mode: &Mode,
    diagrams: &mut WorkerArt,
    calendar_offset: i32,
) -> Outcome {
    let bundle = theme::resolve_bundle(store);
    let theme = &bundle.active;
    if let Mode::Search(query) = mode {
        return search_outcome(store, query, calendar_offset);
    }
    if let Mode::Page(name) = mode {
        let page = store.page_by_name(name).ok().flatten();
        if page
            .as_ref()
            .is_some_and(|page| store.board_of_page(page.id).ok().flatten().is_some())
        {
            return board_outcome(store, name, calendar_offset);
        }
        let (blocks, references) = match &page {
            Some(page) => (
                store.page_blocks(page.id).unwrap_or_default(),
                store.references(page.id).unwrap_or_default(),
            ),
            None => (Vec::new(), Vec::new()),
        };
        let journal_date = page
            .as_ref()
            .and_then(|page| page.journal_date.clone())
            .or_else(|| {
                // A date can be opened before it has a row: the header still reads as the day, and the
                // empty page gets a placeholder. The first keystroke creates the row.
                if lognotes_core::is_date_name(name) {
                    Some(name.clone())
                } else {
                    None
                }
            });
        let linked_count = references
            .iter()
            .filter(|row| row.kind == ReferenceKind::Linked)
            .count();
        let day_mode = journal_date
            .as_deref()
            .and_then(|date| store.day_mode(date).ok())
            .flatten();
        let drawn = drawn_for(&blocks, &mut diagrams.diagrams, theme);
        let pictures = pictures_for(store, &blocks, &mut diagrams.images);
        let view = PageView {
            name: name.clone(),
            journal_date,
            blocks,
            references,
            linked_count,
            mode: day_mode,
        };
        let remote = remote_summary(store, calendar_offset);
        return Outcome {
            error: None,
            days: Vec::new(),
            agenda: Vec::new(),
            diagrams: drawn,
            images: pictures,
            view: "page",
            board: None,
            search_rows: Vec::new(),
            // A day is never starred: the sidebar lists named pages, so a star on one would lead
            // nowhere. Everything else follows the store.
            page_favourite: match (&view.journal_date, &page) {
                (Some(_), _) => false,
                (None, Some(page)) => store.is_favourite(page.id).ok().unwrap_or(false),
                (None, None) => false,
            },
            note: bundle.notice.clone(),
            backup_warning: String::new(),
            page_names: page_names_json(store),
            board_names: board_names_json(store),
            dump_state: None,
            focus_row: None,
            mode: mode.clone(),
            page: Some(view),
            sidebar: sidebar_json(store),
            theme: bundle.active.id.clone(),
            themes: bundle.to_json(),
            font_family: theme::effective_font_family(store, &bundle),
            note_size: note_size_value(store),
            ready: true,
            can_undo: store.can_undo(),
            can_redo: store.can_redo(),
            remote,
        };
    }

    let days: Vec<JournalDay> = dates
        .iter()
        .map(|date| {
            store.day(date).unwrap_or_else(|_| JournalDay {
                journal_date: date.clone(),
                page_id: None,
                blocks: Vec::new(),
                mode: None,
            })
        })
        .collect();

    // The agenda is anchored to the newest day in the column, which is today's page.
    let agenda = dates
        .first()
        .and_then(|today| store.agenda(today, AGENDA_HORIZON_DAYS).ok())
        .unwrap_or_default();

    let drawn = days
        .iter()
        .flat_map(|day| drawn_for(&day.blocks, &mut diagrams.diagrams, theme))
        .collect();
    let mut pictures = HashMap::new();
    for day in &days {
        pictures.extend(pictures_for(store, &day.blocks, &mut diagrams.images));
    }
    let remote = remote_summary(store, calendar_offset);

    Outcome {
        error: None,
        days,
        agenda,
        diagrams: drawn,
        images: pictures,
        page: None,
        sidebar: sidebar_json(store),
        theme: bundle.active.id.clone(),
        themes: bundle.to_json(),
        font_family: theme::effective_font_family(store, &bundle),
        note_size: note_size_value(store),
        view: "journal",
        board: None,
        search_rows: Vec::new(),
        page_favourite: false,
        note: bundle.notice.clone(),
        backup_warning: String::new(),
        page_names: page_names_json(store),
        board_names: board_names_json(store),
        dump_state: None,
        focus_row: None,
        mode: mode.clone(),
        ready: true,
        can_undo: store.can_undo(),
        can_redo: store.can_redo(),
        remote,
    }
}

fn block_map_json(store: &Store, ids: &[i64], diagrams: &mut WorkerArt) -> String {
    let bundle = theme::resolve_bundle(store);
    let theme = &bundle.active;
    let mut map = serde_json::Map::new();
    let cards = store.board_blocks(ids, &theme.ink()).unwrap_or_default();
    for (index, card) in cards.into_iter().enumerate() {
        let Some(id) = ids.get(index).copied() else {
            continue;
        };
        let mut entry = serde_json::Map::new();
        entry.insert("blockId".to_string(), json!(id));
        match card {
            Some(card) => {
                let drawn = diagrams.diagrams.for_text(&card.content, theme);
                entry.insert("html".to_string(), json!(card.html));
                entry.insert(
                    "marker".to_string(),
                    json!(card.marker.map(Marker::label).unwrap_or("")),
                );
                entry.insert(
                    "scheduled".to_string(),
                    json!(card.scheduled_date.clone().unwrap_or_default()),
                );
                entry.insert("source".to_string(), json!(card.source_label()));
                entry.insert(
                    "date".to_string(),
                    json!(card.journal_date.clone().unwrap_or_default()),
                );
                entry.insert("missing".to_string(), json!(false));
                entry.insert(
                    "diagram".to_string(),
                    json!(
                        drawn
                            .as_ref()
                            .map(|drawn| drawn.source.clone())
                            .unwrap_or_default()
                    ),
                );
                entry.insert(
                    "diagramError".to_string(),
                    json!(
                        drawn
                            .as_ref()
                            .map(|drawn| drawn.error.clone())
                            .unwrap_or_default()
                    ),
                );
            }
            None => {
                for key in [
                    "html",
                    "marker",
                    "scheduled",
                    "source",
                    "date",
                    "diagram",
                    "diagramError",
                ] {
                    entry.insert(key.to_string(), json!(""));
                }
                entry.insert("missing".to_string(), json!(true));
            }
        }
        map.insert(id.to_string(), serde_json::Value::Object(entry));
    }
    serde_json::Value::Object(map).to_string()
}

/// The canvas bundle's `file://` URL: a packaged copy beside the binary, or the build output in a
/// development tree. `LOGNOTES_WEB` overrides both for a smoke test.
fn board_web_url() -> String {
    let mut candidates = Vec::new();
    if let Some(path) = std::env::var_os("LOGNOTES_WEB") {
        candidates.push(PathBuf::from(path));
    }
    if let Ok(executable) = std::env::current_exe()
        && let Some(folder) = executable.parent()
    {
        candidates.push(folder.join("web/index.html"));
    }
    candidates.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("web/dist/index.html"));
    let path = candidates
        .into_iter()
        .find(|path| path.exists())
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("web/dist/index.html"));
    QUrl::from_local_file(&QString::from(path.to_string_lossy().as_ref())).to_string()
}

fn board_outcome(store: &mut Store, name: &str, calendar_offset: i32) -> Outcome {
    let bundle = theme::resolve_bundle(store);
    let Some(board) = store.board_by_name(name).ok().flatten() else {
        return failed_outcome(format!("no board named {name}"));
    };
    let page_favourite = store.is_favourite(board.page_id).unwrap_or(false);
    let remote = remote_summary(store, calendar_offset);

    Outcome {
        error: None,
        days: Vec::new(),
        agenda: Vec::new(),
        diagrams: HashMap::new(),
        images: HashMap::new(),
        page: None,
        sidebar: sidebar_json(store),
        theme: bundle.active.id.clone(),
        themes: bundle.to_json(),
        font_family: theme::effective_font_family(store, &bundle),
        note_size: note_size_value(store),
        view: "board",
        board: Some(board),
        search_rows: Vec::new(),
        page_favourite,
        note: bundle.notice.clone(),
        backup_warning: String::new(),
        page_names: page_names_json(store),
        board_names: board_names_json(store),
        dump_state: None,
        focus_row: None,
        mode: Mode::Page(name.to_string()),
        ready: true,
        can_undo: store.can_undo(),
        can_redo: store.can_redo(),
        remote,
    }
}

/// The images of every block that carries one, as JSON by block id. Materialising is
/// content-hashed, so a snapshot that changes one block elsewhere rewrites nothing.
fn pictures_for(
    store: &Store,
    blocks: &[BlockRow],
    cache: &mut ImageCache,
) -> HashMap<i64, Vec<Picture>> {
    let mut pictures = HashMap::new();
    for block in blocks {
        if block.content.contains("](asset:") {
            let found = cache.for_block(store, block.id);
            if !found.is_empty() {
                pictures.insert(block.id, found);
            }
        }
    }
    pictures
}

/// The stored hashes in a row's images JSON: the same set `day_rows` rendered with, so a
/// click maps through exactly the references the line omitted.
fn stored_hashes(images_json: &str) -> HashSet<String> {
    let Ok(serde_json::Value::Array(items)) = serde_json::from_str(images_json) else {
        return HashSet::new();
    };
    items
        .iter()
        .filter(|item| item["stored"].as_bool() == Some(true))
        .filter_map(|item| item["hash"].as_str().map(str::to_string))
        .collect()
}

/// Draw the diagrams of every block that has a mermaid fence. Content-hashed, so a snapshot that changes
/// one block elsewhere in the column redraws nothing.
fn drawn_for(
    blocks: &[BlockRow],
    diagrams: &mut Diagrams,
    theme: &ResolvedTheme,
) -> HashMap<i64, Drawn> {
    let mut drawn = HashMap::new();
    for block in blocks {
        if let Some(diagram) = diagrams.for_text(&block.content, theme) {
            drawn.insert(block.id, diagram);
        }
    }
    drawn
}

fn heading(date: &str, mode: Option<DayMode>, written: bool, closed: bool) -> Row {
    Row {
        kind: Kind::Heading,
        date: date.to_string(),
        block_id: -1,
        depth: 0,
        text: String::new(),
        marker: None,
        scheduled: None,
        source: String::new(),
        overdue: false,
        html: String::new(),
        diagram: String::new(),
        diagram_error: String::new(),
        images: String::new(),
        collapsed: false,
        children: 0,
        day_mode: mode,
        written,
        closed,
    }
}

/// Whether a day has a block with text — written, in the fact's sense. The keyboard announcement
/// needs it per row, and the column only holds some of a day's delegates on screen at once.
fn day_written(blocks: &[BlockRow]) -> bool {
    blocks.iter().any(|block| !block.content.trim().is_empty())
}

fn has_close_root(blocks: &[BlockRow]) -> bool {
    blocks.iter().any(|block| {
        block.parent_id.is_none() && block.content.trim() == lognotes_core::ai::day_close::ROOT_TEXT
    })
}

/// Whether a day at this position in the column is worth a heading. The newest day always is — that is
/// where the cursor goes — and every day after it only if someone wrote in it: the journal is a record
/// of what was written, not of the calendar.
fn shows_day(index: usize, blocks: &[BlockRow]) -> bool {
    index == 0 || !blocks.is_empty()
}

/// A block at rest as HTML: a stored reference is omitted and the drawn image below the
/// line represents it; a remote, file, or dangling one shows its alt in brackets. The one
/// call site for block HTML, sharing its stored predicate with the click mapping.
fn block_html(content: &str, colours: &markdown::Ink, stored: &HashSet<String>) -> String {
    markdown::to_html_block(content, colours, &|hash| stored.contains(hash))
}

fn day_rows(
    date: &str,
    blocks: &[BlockRow],
    drawn: &HashMap<i64, Drawn>,
    images: &HashMap<i64, Vec<Picture>>,
    theme: &ResolvedTheme,
    mode: Option<DayMode>,
    closed: bool,
) -> Vec<Row> {
    let colours = theme.ink();
    let written = day_written(blocks);
    let mut rows = vec![heading(date, mode, written, closed)];

    if blocks.is_empty() {
        // The empty block the cursor lands in. It is never persisted: the first keystroke
        // materialises it, so scrolling a year back cannot fill the database with empty days.
        rows.push(Row {
            kind: Kind::Placeholder,
            marker: None,
            scheduled: None,
            source: String::new(),
            overdue: false,
            ..heading(date, mode, written, closed)
        });
        return rows;
    }

    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    rows.extend(blocks.iter().map(|block| {
        let diagram = drawn.get(&block.id).cloned().unwrap_or_default();
        let pictures = images.get(&block.id).map(Vec::as_slice).unwrap_or(&[]);
        let stored: HashSet<String> = pictures
            .iter()
            .filter(|picture| picture.stored)
            .map(|picture| picture.hash.clone())
            .collect();
        Row {
            kind: Kind::Block,
            date: date.to_string(),
            block_id: block.id as i32,
            depth: block.depth,
            // A block is shown as this until it is clicked, so it keeps its line breaks — a fence has to
            // still read as a block of code.
            html: block_html(&block.content, &colours, &stored),
            text: block.content.clone(),
            marker: block.marker,
            scheduled: block.scheduled_date.clone(),
            source: String::new(),
            overdue: is_overdue(block.marker, block.scheduled_date.as_deref(), &today),
            diagram: diagram.source,
            diagram_error: diagram.error,
            images: pictures_json(pictures),
            collapsed: block.collapsed,
            children: block.child_count as u32,
            day_mode: mode,
            written,
            closed,
        }
    }));
    rows
}

fn page_header(
    name: &str,
    journal_date: Option<&str>,
    mode: Option<DayMode>,
    written: bool,
    closed: bool,
) -> Row {
    Row {
        kind: Kind::PageHeader,
        // A day page's header reads as a day; a named page's header carries no date at all.
        date: journal_date.unwrap_or_default().to_string(),
        block_id: -1,
        depth: 0,
        text: name.to_string(),
        marker: None,
        scheduled: None,
        source: String::new(),
        overdue: false,
        html: String::new(),
        diagram: String::new(),
        diagram_error: String::new(),
        images: String::new(),
        collapsed: false,
        children: 0,
        day_mode: mode,
        written,
        closed,
    }
}

/// The reference panels: explicit links first, then a collapsed group of plain mentions.
fn reference_rows(references: &[ReferenceRow], theme: &ResolvedTheme) -> Vec<Row> {
    let mut rows = Vec::new();
    let linked: Vec<&ReferenceRow> = references
        .iter()
        .filter(|entry| entry.kind == ReferenceKind::Linked)
        .collect();
    let mentions: Vec<&ReferenceRow> = references
        .iter()
        .filter(|entry| entry.kind == ReferenceKind::Mention)
        .collect();

    if !linked.is_empty() {
        rows.push(section_row(Kind::ReferenceHeader, "Linked References"));
        rows.extend(
            linked
                .into_iter()
                .map(|entry| reference_row(entry, Kind::ReferenceRow, theme)),
        );
    }

    if !mentions.is_empty() {
        rows.push(section_row(
            Kind::UnlinkedHeader,
            &format!("Unlinked mentions ({})", mentions.len()),
        ));
        rows.extend(
            mentions
                .into_iter()
                .map(|entry| reference_row(entry, Kind::UnlinkedRow, theme)),
        );
    }

    rows
}

fn section_row(kind: Kind, text: &str) -> Row {
    Row {
        kind,
        date: String::new(),
        block_id: -1,
        depth: 0,
        text: text.to_string(),
        marker: None,
        scheduled: None,
        source: String::new(),
        overdue: false,
        html: String::new(),
        diagram: String::new(),
        diagram_error: String::new(),
        images: String::new(),
        collapsed: false,
        children: 0,
        day_mode: None,
        written: false,
        closed: false,
    }
}

fn reference_row(entry: &ReferenceRow, kind: Kind, theme: &ResolvedTheme) -> Row {
    Row {
        kind,
        date: String::new(),
        block_id: entry.block.id as i32,
        depth: 0,
        // A summary row has no editor, so its styling comes ready-made as HTML.
        html: markdown::to_html(&entry.block.content, &theme.ink()),
        text: entry.block.content.clone(),
        marker: entry.block.marker,
        scheduled: None,
        source: entry
            .journal_date
            .clone()
            .unwrap_or_else(|| entry.page_name.clone()),
        overdue: false,
        diagram: String::new(),
        diagram_error: String::new(),
        images: String::new(),
        collapsed: false,
        children: 0,
        day_mode: None,
        written: false,
        closed: false,
    }
}

/// The row holding `block_id`, or -1 when this snapshot does not contain it.
fn row_of_block(rows: &[Row], block_id: i32) -> i32 {
    if block_id < 0 {
        return -1;
    }
    rows.iter()
        .position(|row| row.block_id == block_id)
        .map(|index| index as i32)
        .unwrap_or(-1)
}

/// A search answer the view can read: `{"error": "", "query": "…", "total": 0, "hits": […]}`. The
/// query echoes what was dispatched so QML can tell whether an answer belongs to the text being typed.
fn search_failed(error: &str, query: &str) -> String {
    format!(
        "{{\"error\":{},\"query\":{},\"total\":0,\"hits\":[]}}",
        json_string(error),
        json_string(query)
    )
}

fn search_json(results: &SearchResults, colours: &markdown::Ink, query: &str) -> String {
    let mut hits: Vec<String> = Vec::new();

    for page in &results.pages {
        hits.push(format!(
            "{{\"kind\":\"page\",\"title\":{},\"where\":\"page\",\"blockId\":-1,\"page\":{},\"date\":\"\"}}",
            json_string(&page.name),
            json_string(&page.name)
        ));
    }

    for hit in &results.blocks {
        let where_ = hit
            .journal_date
            .clone()
            .unwrap_or_else(|| hit.page_name.clone());
        hits.push(format!(
            "{{\"kind\":\"block\",\"title\":{},\"where\":{},\"blockId\":{},\"page\":{},\"date\":{}}}",
            // The block's text is rendered here as it is everywhere else it is read: marks gone.
            json_string(&markdown::to_html(&hit.snippet, colours)),
            json_string(&where_),
            hit.block.id,
            json_string(&hit.page_name),
            json_string(hit.journal_date.as_deref().unwrap_or(""))
        ));
    }

    format!(
        "{{\"error\":\"\",\"query\":{},\"total\":{},\"hits\":[{}]}}",
        json_string(query),
        results.total,
        hits.join(",")
    )
}

/// A completion answer: the ranked names core chose, the total behind them, and the generation
/// that asked so the property always changes. A failed query answers empty rather than stale.
fn completion_json(store: &Store, kind: &str, query: &str, generation: u64) -> String {
    let kind = completion_kind(kind);
    match store.completion_candidates(query, kind, COMPLETION_LIMIT) {
        Ok(found) => {
            let names: Vec<String> = found.names.iter().map(|name| json_string(name)).collect();
            format!(
                "{{\"kind\":{},\"query\":{},\"generation\":{generation},\"total\":{},\"names\":[{}]}}",
                json_string(kind.as_str()),
                json_string(query),
                found.total,
                names.join(",")
            )
        }
        Err(_) => completion_json_empty(kind.as_str(), query, generation),
    }
}

fn completion_json_empty(kind: &str, query: &str, generation: u64) -> String {
    format!(
        "{{\"kind\":{},\"query\":{},\"generation\":{generation},\"total\":0,\"names\":[]}}",
        json_string(kind),
        json_string(query)
    )
}

fn completion_kind(kind: &str) -> markdown::CompletionKind {
    if kind == markdown::CompletionKind::Tag.as_str() {
        markdown::CompletionKind::Tag
    } else {
        markdown::CompletionKind::Link
    }
}

fn json_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for character in value.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other if (other as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", other as u32)),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

/// The stored note size, bounded to what Settings offers and defaulting to 16.
fn note_size_value(store: &Store) -> u32 {
    lognotes_core::note_size_from_setting(store.setting("note_size").ok().flatten().as_deref())
}

/// The cumulative fact over every quarter with written days: the sums behind the statistics page's
/// total line, whose percentage is remote over written across all of them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct RemoteTotals {
    remote: usize,
    office: usize,
    written: usize,
}

impl RemoteTotals {
    fn percent(&self) -> Option<String> {
        (self.written > 0)
            .then(|| format!("{:.2}", self.remote as f64 / self.written as f64 * 100.0))
    }
}

/// Everything the remote-work surfaces read from one snapshot: the fact (current quarter and history),
/// the current quarter's forecast, and the calendar of the quarter the bridge currently shows.
/// Computed in core queries on the worker, so QML never filters days into shape.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct RemoteSummary {
    current: RemoteQuarter,
    history: Vec<RemoteQuarter>,
    forecast: RemoteForecast,
    totals: RemoteTotals,
    calendar: RemoteCalendar,
}

/// The current quarter and every quarter with written days, newest first. The current quarter is always
/// present, with zero counts when it has no written days, so the strip has something to show.
fn remote_summary(store: &Store, calendar_offset: i32) -> RemoteSummary {
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let history = store.remote_quarters(&today).unwrap_or_default();
    let (year, quarter) = lognotes_core::quarter_of(&today).unwrap_or((0, 1));
    let current = history
        .iter()
        .find(|entry| entry.year == year && entry.quarter == quarter)
        .cloned()
        .unwrap_or(RemoteQuarter {
            year,
            quarter,
            remote: 0,
            office: 0,
            written: 0,
        });
    let mut totals = RemoteTotals::default();
    for entry in &history {
        totals.remote += entry.remote;
        totals.office += entry.office;
        totals.written += entry.written;
    }
    RemoteSummary {
        current,
        history,
        forecast: store.remote_forecast(&today).unwrap_or(RemoteForecast {
            year,
            quarter,
            ..RemoteForecast::default()
        }),
        totals,
        // The calendar is asked as of the same today the rest of the summary reads, with the
        // worker's offset; the query clamps it, and the fallback keeps the echo's shape if the
        // read itself fails (today here is the clock's, so it validates).
        calendar: store
            .remote_calendar(&today, calendar_offset)
            .unwrap_or_else(|_| remote_calendar_fallback(&today, year, quarter, calendar_offset)),
    }
}

/// What the calendar reads as when its query fails: the same echo shape, counts at zero like every
/// other fallback here — but the shown year and quarter are the ones the clamped offset names
/// (the same euclid arithmetic core uses), so a failed read never paints today's quarter beside a
/// shifted offset. `year`/`quarter` are today's, as the summary already read them.
fn remote_calendar_fallback(
    today: &str,
    year: i32,
    quarter: u8,
    calendar_offset: i32,
) -> RemoteCalendar {
    let limit = lognotes_core::REMOTE_CALENDAR_OFFSET_LIMIT;
    let offset = calendar_offset.clamp(-limit, limit);
    let total = year * 4 + (i32::from(quarter) - 1) + offset;
    RemoteCalendar {
        today: today.to_string(),
        year: total.div_euclid(4),
        quarter: (total.rem_euclid(4) + 1) as u8,
        offset,
        ..RemoteCalendar::default()
    }
}

fn percent_json(percent: Option<String>) -> String {
    match percent {
        Some(value) => json_string(&value),
        None => "null".to_string(),
    }
}

fn remote_quarter_json(quarter: &RemoteQuarter) -> String {
    format!(
        "{{\"label\":{},\"year\":{},\"quarter\":{},\"remote\":{},\"office\":{},\
         \"written\":{},\"percent\":{}}}",
        json_string(&quarter.label()),
        quarter.year,
        quarter.quarter,
        quarter.remote,
        quarter.office,
        quarter.written,
        percent_json(quarter.percent())
    )
}

fn remote_forecast_json(forecast: &RemoteForecast) -> String {
    format!(
        "{{\"label\":{},\"year\":{},\"quarter\":{},\"remote\":{},\"office\":{},\"known\":{},\
         \"plannedRemote\":{},\"plannedOffice\":{},\"unmarkedRemaining\":{},\"percent\":{}}}",
        json_string(&forecast.label()),
        forecast.year,
        forecast.quarter,
        forecast.remote,
        forecast.office,
        forecast.known,
        forecast.planned_remote,
        forecast.planned_office,
        forecast.unmarked_remaining,
        percent_json(forecast.percent())
    )
}

/// The shown quarter's calendar as one atomic payload: the offset, today, year, and quarter the
/// query echoed, the counts in their wire names, and each day's saved mode (`null` for none), its
/// effective mode, and whether it was written. The view paints from this echo alone.
fn remote_calendar_json(calendar: &RemoteCalendar) -> String {
    let days: Vec<String> = calendar
        .days
        .iter()
        .map(|day| {
            let mode = match day.saved_mode {
                Some(mode) => json_string(mode.label()),
                None => "null".to_string(),
            };
            format!(
                "{{\"date\":{},\"mode\":{},\"effective\":{},\"written\":{}}}",
                json_string(&day.date),
                mode,
                json_string(day.effective_mode.label()),
                day.written
            )
        })
        .collect();
    format!(
        "{{\"offset\":{},\"today\":{},\"year\":{},\"quarter\":{},\
         \"counts\":{{\"writtenRemote\":{},\"writtenOffice\":{},\"plannedRemote\":{},\
         \"plannedOffice\":{},\"unmarkedFuture\":{}}},\"days\":[{}]}}",
        calendar.offset,
        json_string(&calendar.today),
        calendar.year,
        calendar.quarter,
        calendar.counts.written_remote,
        calendar.counts.written_office,
        calendar.counts.planned_remote,
        calendar.counts.planned_office,
        calendar.counts.unmarked_future,
        days.join(",")
    )
}

fn remote_totals_json(totals: &RemoteTotals) -> String {
    format!(
        "{{\"remote\":{},\"office\":{},\"written\":{},\"percent\":{}}}",
        totals.remote,
        totals.office,
        totals.written,
        percent_json(totals.percent())
    )
}

fn remote_history_json(quarters: &[RemoteQuarter]) -> String {
    let items: Vec<String> = quarters.iter().map(remote_quarter_json).collect();
    format!("[{}]", items.join(","))
}

/// The sidebar as the view reads it: the starred pages, then the most recently opened ones.
fn sidebar_json(store: &Store) -> String {
    let names = |pages: Vec<lognotes_core::Page>| -> String {
        let quoted: Vec<String> = pages.iter().map(|page| json_string(&page.name)).collect();
        format!("[{}]", quoted.join(","))
    };

    let favourites = names(store.pages_by_favourite().unwrap_or_default());
    let recent = names(store.recent_pages(SIDEBAR_RECENT).unwrap_or_default());
    format!("{{\"favourites\":{favourites},\"recent\":{recent}}}")
}

/// The scheduled section that sits directly under today's blocks. Absent entirely when nothing is due.
fn agenda_rows(agenda: &[AgendaRow], theme: &ResolvedTheme) -> Vec<Row> {
    let colours = theme.ink();
    if agenda.is_empty() {
        return Vec::new();
    }

    let mut rows = vec![Row {
        kind: Kind::AgendaHeader,
        date: String::new(),
        block_id: -1,
        depth: 0,
        text: "Scheduled".to_string(),
        marker: None,
        scheduled: None,
        source: String::new(),
        overdue: false,
        html: String::new(),
        diagram: String::new(),
        diagram_error: String::new(),
        images: String::new(),
        collapsed: false,
        children: 0,
        day_mode: None,
        written: false,
        closed: false,
    }];

    rows.extend(agenda.iter().map(|entry| {
        Row {
            kind: Kind::AgendaRow,
            date: entry.block.scheduled_date.clone().unwrap_or_default(),
            block_id: entry.block.id as i32,
            depth: 0,
            html: markdown::to_html(&entry.block.content, &colours),
            text: entry.block.content.clone(),
            marker: entry.block.marker,
            scheduled: entry.block.scheduled_date.clone(),
            source: entry
                .journal_date
                .clone()
                .unwrap_or_else(|| entry.page_name.clone()),
            overdue: entry.overdue,
            diagram: String::new(),
            diagram_error: String::new(),
            images: String::new(),
            collapsed: false,
            children: 0,
            day_mode: None,
            written: false,
            closed: false,
        }
    }));
    rows
}

fn today_chunk(count: u32) -> Vec<String> {
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    chunk_from(&today, count)
}

/// A QML caret position counts UTF-16 units; the markdown scanner counts bytes.
fn link_query_json(text: &str, position: u32) -> String {
    let bytes = byte_offset(text, position);
    let Some(open) = markdown::open_completion(text, bytes) else {
        return String::new();
    };
    let start = text[..open.start].encode_utf16().count();
    let end = text[..open.end].encode_utf16().count();
    format!(
        "{{\"kind\":{},\"start\":{start},\"end\":{end},\"query\":{}}}",
        json_string(open.kind.as_str()),
        json_string(&open.query)
    )
}

fn byte_offset(text: &str, position: u32) -> usize {
    let mut utf16 = 0;
    for (byte, character) in text.char_indices() {
        if utf16 >= position {
            return byte;
        }
        utf16 += character.len_utf16() as u32;
    }
    text.len()
}

fn older_chunk(oldest: &str, count: u32) -> Vec<String> {
    match chrono::NaiveDate::parse_from_str(oldest, "%Y-%m-%d")
        .ok()
        .and_then(|date| date.checked_sub_days(chrono::Days::new(1)))
    {
        Some(previous) => chunk_from(&previous.format("%Y-%m-%d").to_string(), count),
        None => Vec::new(),
    }
}

fn chunk_from(start: &str, count: u32) -> Vec<String> {
    match chrono::NaiveDate::parse_from_str(start, "%Y-%m-%d") {
        Ok(date) => (0..count)
            .filter_map(|back| date.checked_sub_days(chrono::Days::new(back as u64)))
            .map(|day| day.format("%Y-%m-%d").to_string())
            .collect(),
        Err(_) => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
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

    // Scenario: journal-navigation / A written day opens as its page / Written day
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

    // Scenario: custom-themes / Themes persist without a schema change / Switching stays outside undo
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
        // Scenario: accessibility / Note text scales / The size is remembered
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

    // Scenario: note-storage / Settings shows storage use / Totals match what the ceiling measures
    // Scenario: note-storage / Settings shows storage use / Refreshes do not block the window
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

    // Scenario: app-lifecycle / One running instance per data folder / Second launch
    // Scenario: app-lifecycle / One running instance per data folder / Lock released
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

    // Scenario: journal-navigation / An unwritten day opens without creating a row / An empty past day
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

    // Scenario: page-lifecycle / Page actions live on the page they change / Header actions
    // Scenario: page-lifecycle / Page actions live on the page they change / Refusal keeps the notes open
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

    // Scenario: whiteboard-canvas / A board opens on its canvas / Open a board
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

    // Scenario: remote-work / The quarter calendar is planned and toggled from the statistics page / Navigation waits until ready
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

    // Scenario: remote-work / The journal shows the current quarter / Current quarter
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

    // Scenario: remote-work / The quarter calendar data is one core query / Echoes today and the shown quarter
    // Scenario: remote-work / The quarter calendar data is one core query / Every day carries its saved, effective and written state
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

    // Scenario: remote-work / The quarter calendar data is one core query / Echoes today and the shown quarter
    // Scenario: remote-work / The quarter calendar data is one core query / An offset beyond the bound still gives a whole quarter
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

    // Scenario: remote-work / The quarter calendar data is one core query / The calendar offset survives a day-mode change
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

    // Scenario: remote-work / The quarter calendar data is one core query / Echoes today and the shown quarter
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

    // Scenario: block-images / Paste, drop, and the slash command insert an image / Drop several files, one of them not an image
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

    // Scenario: block-images / Only bounded raster images are stored / A renamed file is refused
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

    // Scenario: block-images / Images draw under the block, words elsewhere / A scheduled task with a screenshot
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
