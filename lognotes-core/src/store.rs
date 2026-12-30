//! The SQLite store: schema, commands, queries, and the session undo history.
//!
//! Every mutation goes through `Store::exec`, which is the single point that records an inverse action.
//! Nothing else may write, so no command can forget to be undoable.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use chrono::{Datelike, Days, Local, NaiveDate, Utc};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};

use crate::ai::composite::{CompositeOp, CompositeOutcome, PageRef};
use crate::ai::persistence::{
    DedupInput, DedupRecord, DedupState, NewPendingRun, NewProposal, NewRunLog, PendingRunRow,
    ProposalRow, RunLogRow, RunOutcome,
};
use crate::ai::registry::BadgeSource;
use crate::ai::{MAX_DEPTH, MAX_NODES};
use crate::asset::{self, Asset, BlockImage};
use crate::board::{self, Board, CardBlock};
use crate::error::{Error, Result};
use crate::export::{ImportMode, Moved, ParsedPage};
use crate::markdown;
use crate::markdown::{CompletionKind, LinkKind};
use crate::model::{
    AgendaRow, BlockHit, BlockRecord, BlockRow, CatalogPage, CompletionMatches, DayMode,
    JournalDay, Marker, NewBlock, Page, PageKind, REMOTE_CALENDAR_OFFSET_LIMIT, ReferenceKind,
    ReferenceRow, RemoteCalendar, RemoteCalendarCounts, RemoteCalendarDay, RemoteForecast,
    RemoteQuarter, Renamed, SearchResults, is_overdue,
};
use crate::order::key_between;
use crate::project::{
    self, BlockRef, Brief, BriefItem, ConsolidationRequest, ConsolidationResult, DigestInfo,
    ExpectedBase, ProjectContext, ProjectSource, TaskRef, TaskToCreate, TaskUpdate,
};
use crate::text::{extract_links, mentions_whole_words};

const SCHEMA_VERSION: i64 = 10;

const SCHEMA: &str = r#"
CREATE TABLE page (
  id           INTEGER PRIMARY KEY,
  name         TEXT NOT NULL,
  name_key     TEXT NOT NULL UNIQUE,
  kind         TEXT NOT NULL CHECK (kind IN ('page', 'journal')),
  journal_date TEXT,
  created_at   TEXT NOT NULL,
  updated_at   TEXT NOT NULL,
  CHECK ((kind = 'journal') = (journal_date IS NOT NULL))
);
CREATE UNIQUE INDEX page_journal_date ON page (journal_date) WHERE journal_date IS NOT NULL;

CREATE TABLE block (
  id             INTEGER PRIMARY KEY,
  page_id        INTEGER NOT NULL REFERENCES page (id) ON DELETE CASCADE,
  parent_id      INTEGER REFERENCES block (id) ON DELETE CASCADE,
  order_key      TEXT NOT NULL,
  content        TEXT NOT NULL DEFAULT '',
  marker         TEXT CHECK (marker IN ('TODO', 'DONE')),
  scheduled_date TEXT,
  collapsed      INTEGER NOT NULL DEFAULT 0,
  created_at     TEXT NOT NULL,
  updated_at     TEXT NOT NULL
);
CREATE UNIQUE INDEX block_sibling_order ON block (page_id, IFNULL(parent_id, 0), order_key);
CREATE INDEX block_page ON block (page_id);
CREATE INDEX block_agenda ON block (scheduled_date)
  WHERE scheduled_date IS NOT NULL AND marker IS NOT NULL;

CREATE TABLE block_link (
  block_id INTEGER NOT NULL REFERENCES block (id) ON DELETE CASCADE,
  page_id  INTEGER NOT NULL REFERENCES page (id) ON DELETE CASCADE,
  kind     TEXT NOT NULL CHECK (kind IN ('link', 'tag')),
  PRIMARY KEY (block_id, page_id)
);
CREATE INDEX block_link_page ON block_link (page_id);

CREATE VIRTUAL TABLE block_fts USING fts5 (content, content = 'block', content_rowid = 'id');
"#;

/// v2: the full-text index has to follow block writes. Triggers are the mechanism FTS5 external-content
/// tables expect — keeping it current by hand means every write path has to remember.
const SCHEMA_V2: &str = r#"
CREATE TRIGGER block_fts_insert AFTER INSERT ON block BEGIN
  INSERT INTO block_fts (rowid, content) VALUES (new.id, new.content);
END;
CREATE TRIGGER block_fts_delete AFTER DELETE ON block BEGIN
  INSERT INTO block_fts (block_fts, rowid, content) VALUES ('delete', old.id, old.content);
END;
CREATE TRIGGER block_fts_update AFTER UPDATE OF content ON block BEGIN
  INSERT INTO block_fts (block_fts, rowid, content) VALUES ('delete', old.id, old.content);
  INSERT INTO block_fts (rowid, content) VALUES (new.id, new.content);
END;
INSERT INTO block_fts (block_fts) VALUES ('rebuild');
"#;

/// Schema v3: a page can be starred and remembers when it was last opened, and the app keeps its own
/// settings — the theme, today — in the same file as the notes, so there is nothing to keep in step.
const SCHEMA_V3: &str = r#"
ALTER TABLE page ADD COLUMN favourite INTEGER NOT NULL DEFAULT 0;
ALTER TABLE page ADD COLUMN visit_order INTEGER;
CREATE INDEX page_recent ON page (visit_order DESC) WHERE visit_order IS NOT NULL;
CREATE INDEX page_favourite ON page (name_key) WHERE favourite = 1;
CREATE TABLE setting (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
);
"#;

/// Schema v4: a named page can own a board. A board owns nodes and edges; a card points at a block and
/// never stores its text. The CHECKs and triggers are the contract, so a caller cannot write a shape
/// with a block, a card with text, a block twice on one board, or a board on a journal day.
const SCHEMA_V4: &str = r#"
CREATE TABLE board (
  page_id    INTEGER PRIMARY KEY REFERENCES page (id) ON DELETE CASCADE,
  background TEXT NOT NULL DEFAULT 'grid' CHECK (background IN ('grid','dots','plain')),
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);

CREATE TABLE node (
  id              INTEGER PRIMARY KEY,
  board_id        INTEGER NOT NULL REFERENCES board (page_id) ON DELETE CASCADE,
  kind            TEXT NOT NULL CHECK (kind IN ('card','shape')),
  own_block_id    INTEGER REFERENCES block (id) ON DELETE CASCADE,
  portal_block_id INTEGER REFERENCES block (id) ON DELETE SET NULL,
  shape           TEXT CHECK (shape IN ('rect','ellipse','diamond','path')),
  text            TEXT NOT NULL DEFAULT '',
  points          TEXT,
  x               REAL NOT NULL,
  y               REAL NOT NULL,
  w               REAL NOT NULL CHECK (w >= 48),
  h               REAL NOT NULL CHECK (h >= 32),
  z_key           TEXT NOT NULL,
  frame_source    TEXT NOT NULL DEFAULT 'derived'
                    CHECK (frame_source IN ('derived','authored')),
  stroke          TEXT NOT NULL DEFAULT 'border'
                    CHECK (stroke IN ('border','text','textMuted','accent','danger','success','warning','none')),
  fill            TEXT NOT NULL DEFAULT 'none'
                    CHECK (fill IN ('none','page','panel','rule','hover','accentBg','dangerBg','successBg','warningBg')),
  stroke_width    REAL NOT NULL DEFAULT 2 CHECK (stroke_width >= 0),
  dash            TEXT NOT NULL DEFAULT 'solid' CHECK (dash IN ('solid','dashed','dotted')),
  opacity         REAL NOT NULL DEFAULT 1 CHECK (opacity > 0 AND opacity <= 1),
  created_at      TEXT NOT NULL,
  updated_at      TEXT NOT NULL,
  CHECK ((kind = 'shape') = (shape IS NOT NULL)),
  CHECK (kind <> 'shape' OR (own_block_id IS NULL AND portal_block_id IS NULL)),
  CHECK (own_block_id IS NULL OR portal_block_id IS NULL),
  CHECK (kind <> 'card' OR text = ''),
  CHECK (length(text) <= 120),
  CHECK (instr(text, char(10)) = 0),
  CHECK (shape IS NOT 'path' OR points IS NOT NULL),
  CHECK (points IS NULL OR shape IS 'path'),
  CHECK (frame_source = 'authored' OR (kind = 'card' AND own_block_id IS NOT NULL)),
  UNIQUE (id, board_id)
);
CREATE UNIQUE INDEX node_z ON node (board_id, z_key);
CREATE UNIQUE INDEX node_own ON node (board_id, own_block_id) WHERE own_block_id IS NOT NULL;
CREATE UNIQUE INDEX node_portal ON node (board_id, portal_block_id) WHERE portal_block_id IS NOT NULL;
CREATE INDEX node_own_block ON node (own_block_id);
CREATE INDEX node_portal_block ON node (portal_block_id);

CREATE TRIGGER node_block_once_insert BEFORE INSERT ON node
WHEN (NEW.own_block_id IS NOT NULL AND EXISTS (
        SELECT 1 FROM node WHERE board_id = NEW.board_id AND portal_block_id = NEW.own_block_id))
  OR (NEW.portal_block_id IS NOT NULL AND EXISTS (
        SELECT 1 FROM node WHERE board_id = NEW.board_id AND own_block_id = NEW.portal_block_id))
BEGIN SELECT RAISE(ABORT, 'a block appears once per board'); END;

CREATE TRIGGER node_block_once_update BEFORE UPDATE OF own_block_id, portal_block_id ON node
WHEN (NEW.own_block_id IS NOT NULL AND EXISTS (
        SELECT 1 FROM node WHERE board_id = NEW.board_id AND id <> NEW.id
          AND portal_block_id = NEW.own_block_id))
  OR (NEW.portal_block_id IS NOT NULL AND EXISTS (
        SELECT 1 FROM node WHERE board_id = NEW.board_id AND id <> NEW.id
          AND own_block_id = NEW.portal_block_id))
BEGIN SELECT RAISE(ABORT, 'a block appears once per board'); END;

CREATE TRIGGER node_card_owner_insert BEFORE INSERT ON node
WHEN (NEW.own_block_id IS NOT NULL
      AND (SELECT page_id FROM block WHERE id = NEW.own_block_id)
          IS NOT (SELECT page_id FROM board WHERE page_id = NEW.board_id))
  OR (NEW.portal_block_id IS NOT NULL
      AND (SELECT page_id FROM block WHERE id = NEW.portal_block_id)
          IS (SELECT page_id FROM board WHERE page_id = NEW.board_id))
BEGIN SELECT RAISE(ABORT, 'owned and portal cards point at different pages'); END;

CREATE TRIGGER node_card_owner_update BEFORE UPDATE OF own_block_id, portal_block_id ON node
WHEN (NEW.own_block_id IS NOT NULL
      AND (SELECT page_id FROM block WHERE id = NEW.own_block_id)
          IS NOT (SELECT page_id FROM board WHERE page_id = NEW.board_id))
  OR (NEW.portal_block_id IS NOT NULL
      AND (SELECT page_id FROM block WHERE id = NEW.portal_block_id)
          IS (SELECT page_id FROM board WHERE page_id = NEW.board_id))
BEGIN SELECT RAISE(ABORT, 'owned and portal cards point at different pages'); END;

CREATE TABLE edge (
  id         INTEGER PRIMARY KEY,
  board_id   INTEGER NOT NULL,
  from_node  INTEGER NOT NULL,
  to_node    INTEGER NOT NULL,
  label      TEXT NOT NULL DEFAULT '',
  style      TEXT NOT NULL DEFAULT 'solid' CHECK (style IN ('solid','dashed')),
  arrow      TEXT NOT NULL DEFAULT 'end' CHECK (arrow IN ('none','end','both')),
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  FOREIGN KEY (from_node, board_id) REFERENCES node (id, board_id) ON DELETE CASCADE,
  FOREIGN KEY (to_node, board_id) REFERENCES node (id, board_id) ON DELETE CASCADE,
  CHECK (from_node <> to_node),
  CHECK (length(label) <= 120),
  CHECK (instr(label, char(10)) = 0),
  UNIQUE (board_id, from_node, to_node)
);

CREATE TRIGGER board_named_page BEFORE INSERT ON board
WHEN (SELECT kind FROM page WHERE id = NEW.page_id) <> 'page'
BEGIN SELECT RAISE(ABORT, 'a board must be a named page'); END;
"#;

/// Schema v5: the canvas is one Excalidraw document, not a node and edge graph. The old tables are
/// dropped; an existing board keeps its page identity and opens with the empty document the column
/// default writes. Block cards are references inside the document and store no block text.
const SCHEMA_V5: &str = r#"
ALTER TABLE board ADD COLUMN document TEXT NOT NULL DEFAULT '{"type":"excalidraw","version":2,"elements":[],"appState":{}}';
DROP TABLE edge;
DROP TABLE node;
"#;

/// Schema v6: a journal day can be marked remote. The flag is keyed by the date, not carried on a page,
/// so a day can be marked before it has notes and reading a day still writes no page row.
const SCHEMA_V6: &str = r#"
CREATE TABLE journal_day (
  date   TEXT PRIMARY KEY,
  remote INTEGER NOT NULL DEFAULT 0 CHECK (remote IN (0,1))
);
"#;

/// Schema v7: the binary flag becomes the day's one nullable mode. A marked row becomes `remote`, an
/// unmarked row becomes a NULL mode (unclassified, but the row is kept so nothing is silently dropped),
/// and there is no flag column beside the mode — one column is the whole tri-state.
const SCHEMA_V7: &str = r#"
CREATE TABLE journal_day_new (
  date TEXT PRIMARY KEY,
  mode TEXT CHECK (mode IN ('remote', 'office'))
);
INSERT INTO journal_day_new (date, mode)
SELECT date, CASE WHEN remote = 1 THEN 'remote' ELSE NULL END FROM journal_day;
DROP TABLE journal_day;
ALTER TABLE journal_day_new RENAME TO journal_day;
"#;

/// Schema v8: DOING becomes an open task (`TODO`), and a dated row with no marker becomes an open task
/// (`TODO`), so a scheduled block is always a task.
const SCHEMA_V8: &str = r#"
UPDATE block SET marker = 'TODO' WHERE marker = 'DOING';
UPDATE block SET marker = 'TODO' WHERE marker IS NULL AND scheduled_date IS NOT NULL;
"#;

/// Schema v9: image bytes live in the database, addressed by content, and the full-text index reads
/// a derived projection of the block text instead of the text itself — an image reference is replaced
/// by its alt text there, so the hash inside it is never searchable. The step's SQL is only half of
/// it: `migrate` backfills `search_text` and `block_asset` through the scanner and rebuilds the index
/// inside the same transaction.
const SCHEMA_V9: &str = r#"
ALTER TABLE block ADD COLUMN search_text TEXT NOT NULL DEFAULT '';

CREATE TABLE asset (
  hash       TEXT PRIMARY KEY,
  mime       TEXT NOT NULL CHECK (mime IN ('image/png', 'image/jpeg', 'image/webp', 'image/gif')),
  width      INTEGER NOT NULL,
  height     INTEGER NOT NULL,
  bytes      BLOB NOT NULL,
  created_at TEXT NOT NULL
);

CREATE TABLE block_asset (
  block_id INTEGER NOT NULL REFERENCES block (id) ON DELETE CASCADE,
  hash     TEXT NOT NULL REFERENCES asset (hash),
  PRIMARY KEY (block_id, hash)
);
CREATE INDEX block_asset_hash ON block_asset (hash);

DROP TRIGGER block_fts_insert;
DROP TRIGGER block_fts_delete;
DROP TRIGGER block_fts_update;
DROP TABLE block_fts;
CREATE VIRTUAL TABLE block_fts USING fts5 (search_text, content = 'block', content_rowid = 'id');
CREATE TRIGGER block_fts_insert AFTER INSERT ON block BEGIN
  INSERT INTO block_fts (rowid, search_text) VALUES (new.id, new.search_text);
END;
CREATE TRIGGER block_fts_delete AFTER DELETE ON block BEGIN
  INSERT INTO block_fts (block_fts, rowid, search_text) VALUES ('delete', old.id, old.search_text);
END;
CREATE TRIGGER block_fts_update AFTER UPDATE OF search_text ON block BEGIN
  INSERT INTO block_fts (block_fts, rowid, search_text) VALUES ('delete', old.id, old.search_text);
  INSERT INTO block_fts (rowid, search_text) VALUES (new.id, new.search_text);
END;
-- Index the empty projection first: the backfill's updates then delete a row the index actually
-- holds, which an external-content FTS5 table requires.
INSERT INTO block_fts (block_fts) VALUES ('rebuild');
"#;

/// Schema v10: the shared AI persistence layer — run log, pending runs, proposals and hash-only
/// dedup records. Note content and every existing table are untouched.
const SCHEMA_V10: &str = r#"
CREATE TABLE ai_run_log (
  id                      INTEGER PRIMARY KEY,
  feature                 TEXT NOT NULL,
  period                  TEXT NOT NULL,
  schedule_period         TEXT,
  subject_id              INTEGER,
  started_at              TEXT NOT NULL,
  outcome                 TEXT NOT NULL
                            CHECK (outcome IN ('success','failure','empty','refused','expired','purged')),
  billed                  INTEGER NOT NULL CHECK (billed IN (0,1)),
  complete                INTEGER CHECK (complete IN (0,1)),
  sentence                TEXT NOT NULL DEFAULT '',
  dropped                 INTEGER NOT NULL DEFAULT 0,
  capped_output           INTEGER NOT NULL DEFAULT 0,
  truncated_input_blocks  INTEGER NOT NULL DEFAULT 0,
  truncated_input_days    INTEGER NOT NULL DEFAULT 0,
  source_hash             TEXT,
  output_hash             TEXT,
  accepted_at             TEXT
);
CREATE INDEX ai_run_log_feature ON ai_run_log (feature, subject_id, started_at);
CREATE INDEX ai_run_log_slot ON ai_run_log (feature, schedule_period, subject_id);
CREATE INDEX ai_run_log_period ON ai_run_log (feature, period, subject_id, accepted_at);

CREATE TABLE ai_pending_run (
  id          INTEGER PRIMARY KEY,
  run_id      INTEGER NOT NULL REFERENCES ai_run_log (id) ON DELETE CASCADE,
  feature     TEXT NOT NULL,
  period      TEXT NOT NULL,
  subject_id  INTEGER,
  payload     TEXT NOT NULL,
  created_at  TEXT NOT NULL,
  expires_at  TEXT NOT NULL
);
CREATE INDEX ai_pending_run_feature ON ai_pending_run (feature, expires_at);
CREATE INDEX ai_pending_run_run ON ai_pending_run (run_id);

CREATE TABLE ai_proposal (
  id           INTEGER PRIMARY KEY,
  feature      TEXT NOT NULL,
  payload      TEXT NOT NULL,
  fingerprint  TEXT NOT NULL,
  created_at   TEXT NOT NULL,
  expires_at   TEXT NOT NULL
);
CREATE INDEX ai_proposal_feature ON ai_proposal (feature, expires_at);

CREATE TABLE ai_dedup (
  feature        TEXT NOT NULL,
  fingerprint    TEXT NOT NULL,
  state          TEXT NOT NULL CHECK (state IN ('accepted','rejected','judged_leave')),
  source_hash    TEXT NOT NULL,
  title_hash     TEXT NOT NULL,
  target_page_id INTEGER,
  created_at     TEXT NOT NULL,
  PRIMARY KEY (feature, fingerprint)
);
"#;

/// One reversible mutation. `apply` performs an action and returns the action that undoes it, which is
/// how undo and redo stay symmetric without a second, hand-written undo path per command.
#[derive(Debug, Clone)]
enum Action {
    CreatePage {
        page: PageRecord,
    },
    SetContent {
        block_id: i64,
        content: String,
    },
    Insert {
        record: BlockRecord,
    },
    Delete {
        block_id: i64,
    },
    SetPosition {
        block_id: i64,
        page_id: i64,
        parent_id: Option<i64>,
        order_key: String,
    },
    SetMarker {
        block_id: i64,
        marker: Option<Marker>,
    },
    SetScheduled {
        block_id: i64,
        date: Option<String>,
    },
    /// A journal day's mode. Only an import uses this action, so the modes it writes undo with the
    /// blocks it wrote; a manual mark goes through `Store::set_day_mode` and stays outside the history.
    /// `None` is no saved mode, carried by deleting the row — one spelling, so no row can disagree.
    SetDayMode {
        date: String,
        mode: Option<DayMode>,
    },
    /// Rename a page and rewrite the block texts that name it, in that order. The inverse carries the
    /// old texts so the same action can undo and redo without a second path.
    RenamePage {
        page_id: i64,
        from_name: String,
        from_key: String,
        to_name: String,
        to_key: String,
        changes: Vec<(i64, String)>,
    },
    /// Move a board from one document to another, or create/remove the board row. `None` means the
    /// page was not a board; an import uses this to carry the canvas inside its single undo step.
    SetBoard {
        page_id: i64,
        before: Option<String>,
        after: Option<String>,
    },
    /// Deleting a page captures its board document so one undo restores the canvas with the page.
    DeletePage {
        page: PageRecord,
        blocks: Vec<BlockRecord>,
        capture: BoardCapture,
    },
    RestorePage {
        page: PageRecord,
        blocks: Vec<BlockRecord>,
        capture: BoardCapture,
    },
    InsertSubtree {
        records: Vec<BlockRecord>,
        capture: BoardCapture,
    },
    Composite(Vec<Action>),
}

/// What a page delete removes from the boards. The document is copied out before the cascade so undo
/// can put the page and its canvas back together.
#[derive(Debug, Clone, Default)]
struct BoardCapture {
    board: Option<Board>,
}

#[derive(Debug, Clone)]
struct PageRecord {
    id: i64,
    name: String,
    name_key: String,
    kind: PageKind,
    journal_date: Option<String>,
    favourite: bool,
    visit_order: Option<i64>,
    created_at: String,
    updated_at: String,
}

type RawBlock = (
    i64,
    Option<i64>,
    String,
    String,
    Option<String>,
    Option<String>,
    bool,
);

/// A request to swap one block for a tree of new blocks.
#[derive(Debug, Clone, PartialEq)]
pub struct ReplaceBlock {
    pub block_id: i64,
    /// The text the proposal was built from. A mismatch means the block changed under the sheet.
    pub base_content: String,
    pub roots: Vec<NewBlock>,
}

/// What a completed replacement wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replaced {
    pub block_id: i64,
    pub first_id: Option<i64>,
    pub inserted: usize,
}

pub struct Store {
    conn: Connection,
    undo: Vec<Action>,
    redo: Vec<Action>,
    /// The consistent copy written before an older schema was upgraded, if one was needed.
    migration_copy: Option<PathBuf>,
}

impl Store {
    /// Open (or create) the database at `path`.
    pub fn open(path: impl AsRef<Path>) -> Result<Store> {
        Store::from_connection(Connection::open(path)?, None)
    }

    /// Open (or create) the database, copying an older one into `backup_dir` before upgrading it.
    ///
    /// The copy is written with `VACUUM INTO` from the open connection, so it includes anything still
    /// in the write-ahead log. If it cannot be written, the upgrade does not run: opening without a
    /// copy is the one risk this path exists to avoid.
    pub fn open_with_migration_backup(
        path: impl AsRef<Path>,
        backup_dir: impl AsRef<Path>,
    ) -> Result<Store> {
        Store::from_connection(Connection::open(path)?, Some(backup_dir.as_ref()))
    }

    /// Open an existing database without touching it: no migration, and no orphan
    /// sweep — a reader beside the running app must not delete an image the app's
    /// undo history can still reach.
    pub fn open_read_only(path: impl AsRef<Path>) -> Result<Store> {
        let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        Ok(Store {
            conn,
            undo: Vec::new(),
            redo: Vec::new(),
            migration_copy: None,
        })
    }

    /// An ephemeral store, used by tests.
    pub fn open_in_memory() -> Result<Store> {
        Store::from_connection(Connection::open_in_memory()?, None)
    }

    fn from_connection(conn: Connection, migration_backup: Option<&Path>) -> Result<Store> {
        conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON;")?;
        let migration_copy = match migration_backup {
            Some(backup_dir) => copy_before_migration(&conn, backup_dir)?,
            None => None,
        };
        migrate(&conn)?;
        // The orphan sweep runs here and nowhere else: before the first snapshot of a session, when
        // the undo history is still empty, so no undo can reach for an image that is gone.
        conn.execute(
            "DELETE FROM asset WHERE hash NOT IN (SELECT hash FROM block_asset)",
            [],
        )?;
        Ok(Store {
            conn,
            undo: Vec::new(),
            redo: Vec::new(),
            migration_copy,
        })
    }

    /// The copy written before this store upgraded an older database, when one was made.
    pub fn migration_copy(&self) -> Option<&Path> {
        self.migration_copy.as_deref()
    }

    // ----- pages -------------------------------------------------------------------------------

    pub fn page(&self, id: i64) -> Result<Page> {
        self.conn
            .query_row(
                "SELECT id, name, name_key, kind, journal_date FROM page WHERE id = ?1",
                [id],
                read_page,
            )
            .optional()?
            .ok_or(Error::NotFound(id))
    }

    pub fn page_by_name(&self, name: &str) -> Result<Option<Page>> {
        let key = name.trim().to_lowercase();
        Ok(self
            .conn
            .query_row(
                "SELECT id, name, name_key, kind, journal_date FROM page WHERE name_key = ?1",
                [key],
                read_page,
            )
            .optional()?)
    }

    /// Find or create a named page — what a `[[link]]` or `#tag` does when it names something new.
    pub fn ensure_page(&mut self, name: &str) -> Result<i64> {
        ensure_page_on(&self.conn, name)
    }

    /// The named pages that have a board row, in name order. One query, never a per-page lookup.
    pub fn board_names(&self) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT p.name FROM page p JOIN board ON board.page_id = p.id ORDER BY p.name_key",
        )?;
        let names = stmt
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        Ok(names)
    }

    /// Every page, for the page switcher — written journal days included, because a date is a name a
    /// block can link to. A day nobody wrote has no row and so cannot be found this way: scrolling the
    /// column is what reaches it.
    pub fn pages(&self) -> Result<Vec<Page>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, name, name_key, kind, journal_date FROM page ORDER BY name_key")?;
        let pages = stmt
            .query_map([], read_page)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(pages)
    }

    /// Rename a named page and rewrite the explicit references that resolve to it. One undo step.
    pub fn rename_page(&mut self, page_id: i64, new_name: &str) -> Result<Renamed> {
        let page = self.page(page_id)?;
        if page.kind == PageKind::Journal {
            return Err(Error::CannotRenameJournal);
        }

        let name = new_name.trim();
        if name.is_empty() {
            return Err(Error::BadRenameName("a page needs a name".to_string()));
        }
        if name.contains(['[', ']', '\n', '\r']) {
            return Err(Error::BadRenameName(
                "a page name cannot contain brackets or a line break".to_string(),
            ));
        }
        if is_date_name(name) {
            return Err(Error::BadRenameName(
                "a date is a journal day, not a page name".to_string(),
            ));
        }

        let key = page_key(name);
        if let Some(other) = self.page_by_name(&key)? {
            if other.id != page_id {
                return Err(Error::PageExists(name.to_string()));
            }
        }

        let mentions = self
            .references(page_id)?
            .into_iter()
            .filter(|row| row.kind == ReferenceKind::Mention)
            .count();

        let mut changes = Vec::new();
        {
            let mut stmt = self.conn.prepare("SELECT id, content FROM block")?;
            let rows = stmt.query_map([], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })?;
            for row in rows {
                let (block_id, content) = row?;
                if let Some(rewritten) = rewrite_page_links(&content, &page.name_key, name) {
                    changes.push((block_id, rewritten));
                }
            }
        }

        let changed = changes.len();
        self.exec(Action::RenamePage {
            page_id,
            from_name: page.name,
            from_key: page.name_key,
            to_name: name.to_string(),
            to_key: key,
            changes,
        })?;
        Ok(Renamed {
            blocks: changed,
            mentions,
        })
    }

    /// Delete a named page and its blocks. Refused while any block explicitly links to it.
    pub fn delete_page(&mut self, page_id: i64) -> Result<()> {
        let page = self.page(page_id)?;
        if page.kind == PageKind::Journal {
            return Err(Error::CannotDeleteJournal);
        }
        let linked: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM block_link WHERE page_id = ?1",
            [page_id],
            |row| row.get(0),
        )?;
        if linked > 0 {
            return Err(Error::PageHasLinks(linked as usize));
        }

        let record = page_record(&self.conn, page_id)?;
        let blocks = page_block_records(&self.conn, page_id)?;
        let capture = capture_page(&self.conn, page_id, &blocks)?;
        self.exec(Action::DeletePage {
            page: record,
            blocks,
            capture,
        })
    }

    /// Look up a journal day without creating it. Reading is not writing.
    pub fn journal_page(&self, date: &str) -> Result<Option<Page>> {
        ensure_date(date)?;
        Ok(self
            .conn
            .query_row(
                "SELECT id, name, name_key, kind, journal_date FROM page WHERE journal_date = ?1",
                [date],
                read_page,
            )
            .optional()?)
    }

    /// Find or create the journal page for `date`.
    pub fn ensure_journal_page(&mut self, date: &str) -> Result<i64> {
        ensure_journal_page_on(&self.conn, date)
    }

    /// The saved mode a journal day carries, or `None` when no mode is saved — no row, or a row whose
    /// mode is NULL (what the v7 migration leaves for an old unmarked row), both read the same. The
    /// day's effective mode is then office.
    pub fn day_mode(&self, date: &str) -> Result<Option<DayMode>> {
        ensure_date(date)?;
        let mode: Option<Option<String>> = self
            .conn
            .query_row(
                "SELECT mode FROM journal_day WHERE date = ?1",
                [date],
                |row| row.get(0),
            )
            .optional()?;
        Ok(mode.flatten().and_then(|text| DayMode::parse(&text)))
    }

    /// Set a journal day's saved mode, or clear it to no saved mode with `None`. Outside the undo
    /// history, like the star: a mode is metadata, and marking a day must not create the page row a
    /// note would. Clearing deletes the row, so no saved mode has one spelling however it was reached.
    pub fn set_day_mode(&mut self, date: &str, mode: Option<DayMode>) -> Result<()> {
        ensure_date(date)?;
        match mode {
            Some(mode) => {
                self.conn.execute(
                    "INSERT INTO journal_day (date, mode) VALUES (?1, ?2)
                     ON CONFLICT (date) DO UPDATE SET mode = excluded.mode",
                    params![date, mode.as_str()],
                )?;
            }
            None => {
                self.conn
                    .execute("DELETE FROM journal_day WHERE date = ?1", [date])?;
            }
        }
        Ok(())
    }

    /// Every date that carries a mode, with that mode — the planned days, written or not. Used by the
    /// forecast, the quarter calendar, and the Markdown export, which all need the whole set at once.
    pub(crate) fn journal_day_modes(&self) -> Result<BTreeMap<String, DayMode>> {
        let mut stmt = self
            .conn
            .prepare("SELECT date, mode FROM journal_day WHERE mode IS NOT NULL")?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut modes = BTreeMap::new();
        for row in rows {
            let (date, text) = row?;
            if let Some(mode) = DayMode::parse(&text) {
                modes.insert(date, mode);
            }
        }
        Ok(modes)
    }

    /// The journal dates someone actually wrote in: a page with at least one block whose content is
    /// not whitespace. A page left empty after deleting its blocks is not a day someone wrote, and a
    /// future day written ahead of time is written — the callers decide whether its date has arrived.
    fn written_journal_dates(&self) -> Result<BTreeSet<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT p.journal_date FROM page p
             WHERE p.kind = 'journal' AND p.journal_date IS NOT NULL
               AND EXISTS (
                 SELECT 1 FROM block b
                 WHERE b.page_id = p.id
                   AND trim(b.content, ' ' || char(9) || char(10) || char(13)) <> ''
               )",
        )?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        Ok(rows
            .collect::<rusqlite::Result<Vec<_>>>()?
            .into_iter()
            .collect())
    }

    /// The fact: for every quarter with written days up to `today`, the remote and office written
    /// counts beside the written total, newest first — a written day with no saved mode counts as
    /// office, so remote plus office equals written. A future day is planned, not done, so blocks
    /// written ahead into it enter the fact only on its date — the string compare is a calendar
    /// compare, dates being strict `YYYY-MM-DD`.
    pub fn remote_quarters(&self, today: &str) -> Result<Vec<RemoteQuarter>> {
        ensure_date(today)?;
        let modes = self.journal_day_modes()?;
        let mut quarters: BTreeMap<(i32, u8), RemoteQuarter> = BTreeMap::new();
        for date in self.written_journal_dates()? {
            if date.as_str() > today {
                continue;
            }
            let Ok((year, quarter)) = quarter_of(&date) else {
                continue;
            };
            let entry = quarters.entry((year, quarter)).or_insert(RemoteQuarter {
                year,
                quarter,
                remote: 0,
                office: 0,
                written: 0,
            });
            entry.written += 1;
            match DayMode::effective(modes.get(&date).copied()) {
                DayMode::Remote => entry.remote += 1,
                DayMode::Office => entry.office += 1,
            }
        }

        let mut out: Vec<RemoteQuarter> = quarters.into_values().collect();
        out.reverse();
        Ok(out)
    }

    /// The current quarter's forecast, as of `today`: the known days are the written days up to today
    /// plus the future days in the quarter that carry a saved mode, keyed by date in one map so a day
    /// written ahead of time is counted once, never once as written and again as planned. Today is in
    /// the written half only, so it cannot be counted twice either. Known office is the explicit known
    /// office plus the written days up to today with no saved mode (effective office), so known equals
    /// remote plus office; the planned counts stay future-only and explicit. The remaining unmarked
    /// count is calendar days from tomorrow to the quarter's end with the planned days taken out —
    /// every calendar day counts, with no weekdays, weekends, or holidays assumed.
    pub fn remote_forecast(&self, today: &str) -> Result<RemoteForecast> {
        let today_date = ensure_date(today)?;
        let (year, quarter) = quarter_of(today)?;
        let end = quarter_end(year, quarter, today)?;
        let modes = self.journal_day_modes()?;

        let mut known: BTreeMap<String, Option<DayMode>> = BTreeMap::new();
        for date in self.written_journal_dates()? {
            if date.as_str() <= today && quarter_of(&date).ok() == Some((year, quarter)) {
                known.insert(date.clone(), modes.get(&date).copied());
            }
        }
        let (mut planned_remote, mut planned_office) = (0, 0);
        for (date, mode) in &modes {
            if date.as_str() > today && quarter_of(date).ok() == Some((year, quarter)) {
                known.insert(date.clone(), Some(*mode));
                match mode {
                    DayMode::Remote => planned_remote += 1,
                    DayMode::Office => planned_office += 1,
                }
            }
        }

        let (mut remote, mut office) = (0, 0);
        for mode in known.values() {
            // Only written days up to today can be in `known` with no saved mode (future days
            // enter only through an explicit mode); their effective mode is office.
            match DayMode::effective(*mode) {
                DayMode::Remote => remote += 1,
                DayMode::Office => office += 1,
            }
        }
        let calendar_days_left = (end - today_date).num_days().max(0) as usize;
        let planned = planned_remote + planned_office;
        Ok(RemoteForecast {
            year,
            quarter,
            remote,
            office,
            known: known.len(),
            planned_remote,
            planned_office,
            unmarked_remaining: calendar_days_left - planned.min(calendar_days_left),
        })
    }

    /// The calendar of the quarter `quarter_offset` quarters from today's, clamped to
    /// ±`REMOTE_CALENDAR_OFFSET_LIMIT`: a structured quarter for any offset, never an empty answer
    /// because the offset wandered off. Every natural day of the shown quarter appears once — the
    /// enumeration itself is the dedupe the forecast keeps with its map — with its saved and effective
    /// modes and whether it was written. The counts split each date against `today`: written days up
    /// to today by effective mode (a written day with no saved mode is office), future days with a
    /// saved mode as planned, and future days with none as unmarked; a written-ahead future day is
    /// planned or unmarked, never written, until its date arrives. An invalid `today` is refused
    /// exactly as elsewhere.
    pub fn remote_calendar(&self, today: &str, quarter_offset: i32) -> Result<RemoteCalendar> {
        let today_date = ensure_date(today)?;
        let (year, quarter) = quarter_of(today)?;
        let offset =
            quarter_offset.clamp(-REMOTE_CALENDAR_OFFSET_LIMIT, REMOTE_CALENDAR_OFFSET_LIMIT);
        let total = year * 4 + (i32::from(quarter) - 1) + offset;
        let shown_year = total.div_euclid(4);
        let shown_quarter = (total.rem_euclid(4) + 1) as u8;
        let start = quarter_start(shown_year, shown_quarter, today)?;
        let end = quarter_end(shown_year, shown_quarter, today)?;
        let modes = self.journal_day_modes()?;
        let written = self.written_journal_dates()?;

        let mut counts = RemoteCalendarCounts::default();
        let mut days = Vec::new();
        let mut day = start;
        loop {
            let date = day.format("%Y-%m-%d").to_string();
            let saved_mode = modes.get(&date).copied();
            let effective_mode = DayMode::effective(saved_mode);
            let is_written = written.contains(&date);
            if date.as_str() <= today {
                if is_written {
                    match effective_mode {
                        DayMode::Remote => counts.written_remote += 1,
                        DayMode::Office => counts.written_office += 1,
                    }
                }
            } else {
                match saved_mode {
                    Some(DayMode::Remote) => counts.planned_remote += 1,
                    Some(DayMode::Office) => counts.planned_office += 1,
                    None => counts.unmarked_future += 1,
                }
            }
            days.push(RemoteCalendarDay {
                date,
                saved_mode,
                effective_mode,
                written: is_written,
            });
            if day == end {
                break;
            }
            let Some(next) = day.checked_add_days(Days::new(1)) else {
                break;
            };
            day = next;
        }

        Ok(RemoteCalendar {
            today: today_date.format("%Y-%m-%d").to_string(),
            year: shown_year,
            quarter: shown_quarter,
            offset,
            counts,
            days,
        })
    }

    // ----- boards ------------------------------------------------------------------------------

    /// A named page's board, or `None` when the page is not a board.
    pub fn board_of_page(&self, page_id: i64) -> Result<Option<Board>> {
        read_board(&self.conn, page_id)
    }

    pub fn board_by_name(&self, name: &str) -> Result<Option<Board>> {
        let Some(page) = self.page_by_name(name)? else {
            return Ok(None);
        };
        self.board_of_page(page.id)
    }

    /// Create a page and its board, or return the board of a name that already has one. A page never
    /// becomes a board: a name that is already a plain page is refused. Creation is outside undo, like
    /// page creation: a page is an address. A journal day is refused.
    pub fn create_board(&mut self, name: &str) -> Result<Page> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(Error::BadPageName);
        }
        if let Some(page) = self.page_by_name(trimmed)? {
            if page.kind == PageKind::Journal {
                return Err(Error::BoardOnJournal);
            }
            if read_board(&self.conn, page.id)?.is_some() {
                return Ok(page);
            }
            return Err(Error::PageExists(page.name));
        }
        if is_date_name(trimmed) {
            return Err(Error::BoardOnJournal);
        }

        let tx = self.conn.transaction()?;
        let page_id = ensure_page_on(&tx, trimmed)?;
        let now = now();
        tx.execute(
            "INSERT INTO board (page_id, background, created_at, updated_at)
             VALUES (?1, 'grid', ?2, ?2)",
            params![page_id, now],
        )?;
        tx.commit()?;
        self.page(page_id)
    }

    /// The stored canvas document for a board page.
    pub fn board_document(&self, page_id: i64) -> Result<String> {
        Ok(self
            .board_of_page(page_id)?
            .ok_or(Error::NotABoard)?
            .document)
    }

    /// Store the canvas document. The view owns the canvas undo, so this is a plain debounced write,
    /// not an app undo step. An unreadable document is refused rather than stored.
    pub fn save_board_document(&mut self, page_id: i64, document: &str) -> Result<()> {
        if self.board_of_page(page_id)?.is_none() {
            return Err(Error::NotABoard);
        }
        let parsed: serde_json::Value =
            serde_json::from_str(document).map_err(|_| Error::BadBoardDocument)?;
        if !parsed.is_object() {
            return Err(Error::BadBoardDocument);
        }
        self.conn.execute(
            "UPDATE board SET document = ?2, updated_at = ?3 WHERE page_id = ?1",
            params![page_id, document, now()],
        )?;
        Ok(())
    }

    /// The blocks named by the cards on a board, in the order asked for. A block that is gone comes
    /// back as `None`; the caller renders its card as missing.
    pub fn board_blocks(
        &self,
        ids: &[i64],
        ink: &markdown::Ink<'_>,
    ) -> Result<Vec<Option<CardBlock>>> {
        ids.iter()
            .map(|id| card_block(&self.conn, *id, ink))
            .collect()
    }

    // ----- commands ----------------------------------------------------------------------------

    /// Insert a block after `after` (or at the end of the page's top level) and return its id.
    pub fn insert_block(&mut self, page_id: i64, after: Option<i64>, content: &str) -> Result<i64> {
        self.page(page_id)?;

        let (parent_id, prev_key, next_key) = match after {
            Some(after_id) => {
                let anchor = block_record(&self.conn, after_id)?;
                if anchor.page_id != page_id {
                    return Err(Error::NotFound(after_id));
                }
                let next = self.next_sibling_key(page_id, anchor.parent_id, &anchor.order_key)?;
                (anchor.parent_id, Some(anchor.order_key), next)
            }
            None => {
                let last: Option<String> = self
                    .conn
                    .query_row(
                        "SELECT order_key FROM block
                         WHERE page_id = ?1 AND parent_id IS NULL
                         ORDER BY order_key DESC LIMIT 1",
                        [page_id],
                        |row| row.get(0),
                    )
                    .optional()?;
                (None, last, None)
            }
        };

        let id = self.next_block_id()?;
        let now = now();
        let record = BlockRecord {
            id,
            page_id,
            parent_id,
            order_key: key_between(prev_key.as_deref(), next_key.as_deref())?,
            content: content.to_string(),
            marker: None,
            scheduled_date: None,
            collapsed: false,
            created_at: now.clone(),
            updated_at: now,
        };
        self.exec(Action::Insert { record })?;
        Ok(id)
    }

    pub fn update_content(&mut self, block_id: i64, content: &str) -> Result<()> {
        self.exec(Action::SetContent {
            block_id,
            content: content.to_string(),
        })
    }

    /// Attach one image to a block at `caret` (a byte offset into its text): validate the bytes,
    /// store them under their hash, and insert the `![alt](asset:<hash>)` reference, all in one
    /// transaction and one undo step. Returns the hash. A refusal changes nothing.
    pub fn attach_image(
        &mut self,
        block_id: i64,
        caret: usize,
        bytes: &[u8],
        alt: &str,
    ) -> Result<String> {
        let hashes = self.attach_images(block_id, caret, &[(bytes, alt)])?;
        Ok(hashes.into_iter().next().unwrap_or_default())
    }

    /// Attach several images at `caret`, in order, as one undo step — what a multi-file drop does
    /// once the shell has refused the files that are not images. Every image is validated before
    /// anything is written, so a refusal among them changes nothing. An empty slice attaches
    /// nothing and records no undo step.
    pub fn attach_images(
        &mut self,
        block_id: i64,
        caret: usize,
        images: &[(&[u8], &str)],
    ) -> Result<Vec<String>> {
        if images.is_empty() {
            return Ok(Vec::new());
        }
        let record = block_record(&self.conn, block_id)?;
        self.attach_images_with_content(block_id, &record.content, caret, images)
    }

    /// Attach several images into `content` — the editor's live text, which may hold typing the
    /// debounce has not written yet, or the text a slash command rewrote — and store that text
    /// with the references inserted at `caret`, as one undo step. This is the shell's route:
    /// paste, drop, and `/Image` all carry the text they saw, so unsaved words and the token's
    /// removal land in the same step as the image. A refusal changes nothing, `content` included.
    pub fn attach_images_with_content(
        &mut self,
        block_id: i64,
        content: &str,
        caret: usize,
        images: &[(&[u8], &str)],
    ) -> Result<Vec<String>> {
        block_record(&self.conn, block_id)?;
        let validated = validate_images(images)?;
        let content = insert_references(content, caret, &validated)?;

        let tx = self.conn.transaction()?;
        for (info, bytes, _) in &validated {
            insert_asset_on(&tx, info, bytes)?;
        }
        let inverse = apply_action(&tx, &Action::SetContent { block_id, content })?;
        tx.commit()?;
        self.undo.push(inverse);
        self.redo.clear();
        Ok(validated
            .into_iter()
            .map(|(info, _, _)| info.hash)
            .collect())
    }

    /// Materialise a block carrying images: insert a block holding `content` with the references
    /// inserted at `caret`, storing the bytes in the same transaction and undo step. What pasting
    /// a screenshot into an untouched day's placeholder does — the placeholder is not a block yet,
    /// and one undo takes the whole thing back.
    pub fn insert_block_with_images(
        &mut self,
        page_id: i64,
        content: &str,
        caret: usize,
        images: &[(&[u8], &str)],
    ) -> Result<i64> {
        self.page(page_id)?;
        let validated = validate_images(images)?;
        let content = insert_references(content, caret, &validated)?;

        let last: Option<String> = self
            .conn
            .query_row(
                "SELECT order_key FROM block
                 WHERE page_id = ?1 AND parent_id IS NULL
                 ORDER BY order_key DESC LIMIT 1",
                [page_id],
                |row| row.get(0),
            )
            .optional()?;
        let id = self.next_block_id()?;
        let now = now();
        let record = BlockRecord {
            id,
            page_id,
            parent_id: None,
            order_key: key_between(last.as_deref(), None)?,
            content,
            marker: None,
            scheduled_date: None,
            collapsed: false,
            created_at: now.clone(),
            updated_at: now,
        };

        let tx = self.conn.transaction()?;
        for (info, bytes, _) in &validated {
            insert_asset_on(&tx, info, bytes)?;
        }
        let inverse = apply_action(&tx, &Action::Insert { record })?;
        tx.commit()?;
        self.undo.push(inverse);
        self.redo.clear();
        Ok(id)
    }

    /// Every stored asset's hash — what the shell's cache prune keeps, and nothing else.
    pub fn stored_asset_hashes(&self) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare("SELECT hash FROM asset")?;
        let hashes = stmt
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        Ok(hashes)
    }

    /// How many image assets are stored and the total bytes of their BLOBs — what Settings shows
    /// beside the stored image count. `length()` reads the BLOB header without loading the bytes.
    pub fn asset_usage(&self) -> Result<(u64, u64)> {
        let (count, bytes): (i64, i64) = self.conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(length(bytes)), 0) FROM asset",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        Ok((count.max(0) as u64, bytes.max(0) as u64))
    }

    /// The images a block carries, in the order its text names them. A reference whose bytes are
    /// not stored comes back with `stored: false`; the caller shows its alt text and a
    /// missing-image note.
    pub fn block_images(&self, block_id: i64) -> Result<Vec<BlockImage>> {
        let record = block_record(&self.conn, block_id)?;
        let mut out = Vec::new();
        for image in markdown::scan(&record.content).images {
            let markdown::ImageTarget::Asset(hash) = image.target else {
                continue;
            };
            let stored: Option<(String, u32, u32)> = self
                .conn
                .query_row(
                    "SELECT mime, width, height FROM asset WHERE hash = ?1",
                    [&hash],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .optional()?;
            out.push(BlockImage {
                alt: image.alt,
                hash,
                stored: stored.is_some(),
                mime: stored.as_ref().map(|(mime, _, _)| mime.clone()),
                width: stored.as_ref().map(|(_, width, _)| *width),
                height: stored.as_ref().map(|(_, _, height)| *height),
            });
        }
        Ok(out)
    }

    /// One stored image by hash, bytes included — what the bridge materialises for the view.
    pub fn asset(&self, hash: &str) -> Result<Option<Asset>> {
        Ok(self
            .conn
            .query_row(
                "SELECT hash, mime, width, height, bytes FROM asset WHERE hash = ?1",
                [hash],
                |row| {
                    Ok(Asset {
                        hash: row.get(0)?,
                        mime: row.get(1)?,
                        width: row.get(2)?,
                        height: row.get(3)?,
                        bytes: row.get(4)?,
                    })
                },
            )
            .optional()?)
    }

    /// Split a block at `offset`: the text before stays, the text after moves into a new sibling.
    /// One command, therefore one undo step.
    pub fn split_block(&mut self, block_id: i64, offset: usize) -> Result<i64> {
        let record = block_record(&self.conn, block_id)?;
        if offset > record.content.len() || !record.content.is_char_boundary(offset) {
            return Err(Error::BadOffset(offset));
        }
        let left = record.content[..offset].to_string();
        let right = record.content[offset..].to_string();
        let next = self.next_sibling_key(record.page_id, record.parent_id, &record.order_key)?;

        let id = self.next_block_id()?;
        let now = now();
        let created = BlockRecord {
            id,
            page_id: record.page_id,
            parent_id: record.parent_id,
            order_key: key_between(Some(&record.order_key), next.as_deref())?,
            content: right,
            marker: None,
            scheduled_date: None,
            collapsed: false,
            created_at: now.clone(),
            updated_at: now,
        };
        self.exec(Action::Composite(vec![
            Action::SetContent {
                block_id,
                content: left,
            },
            Action::Insert { record: created },
        ]))?;
        Ok(id)
    }

    /// Nest a block under its previous sibling. The first sibling has nowhere to go, so this is a no-op.
    pub fn indent(&mut self, block_id: i64) -> Result<()> {
        match self.indent_action(block_id)? {
            Some(action) => self.exec(action),
            None => Ok(()),
        }
    }

    /// Nest a block and rewrite its text together, as one undo step: what the `/indent` slash
    /// command does when it takes the token it replaced out of the text in the same gesture.
    /// Where the block has nowhere to indent to, the text write is the whole step.
    pub fn indent_with_content(&mut self, block_id: i64, content: &str) -> Result<()> {
        let mut actions = vec![Action::SetContent {
            block_id,
            content: content.to_string(),
        }];
        if let Some(action) = self.indent_action(block_id)? {
            actions.push(action);
        }
        self.exec(Action::Composite(actions))
    }

    fn indent_action(&self, block_id: i64) -> Result<Option<Action>> {
        let record = block_record(&self.conn, block_id)?;
        let previous: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM block
                 WHERE page_id = ?1 AND parent_id IS ?2 AND order_key < ?3
                 ORDER BY order_key DESC LIMIT 1",
                params![record.page_id, record.parent_id, record.order_key],
                |row| row.get(0),
            )
            .optional()?;
        let Some(previous) = previous else {
            return Ok(None);
        };
        let new_parent = block_record(&self.conn, previous)?.id;
        let last_child: Option<String> = self
            .conn
            .query_row(
                "SELECT order_key FROM block WHERE parent_id = ?1 ORDER BY order_key DESC LIMIT 1",
                [new_parent],
                |row| row.get(0),
            )
            .optional()?;
        Ok(Some(Action::SetPosition {
            block_id,
            page_id: record.page_id,
            parent_id: Some(new_parent),
            order_key: key_between(last_child.as_deref(), None)?,
        }))
    }

    /// Lift a block out of its parent, placing it just after the parent. A top-level block is a no-op.
    pub fn outdent(&mut self, block_id: i64) -> Result<()> {
        match self.outdent_action(block_id)? {
            Some(action) => self.exec(action),
            None => Ok(()),
        }
    }

    /// Lift a block out and rewrite its text together, as one undo step — the `/outdent` slash
    /// command's shape, mirror of `indent_with_content`.
    pub fn outdent_with_content(&mut self, block_id: i64, content: &str) -> Result<()> {
        let mut actions = vec![Action::SetContent {
            block_id,
            content: content.to_string(),
        }];
        if let Some(action) = self.outdent_action(block_id)? {
            actions.push(action);
        }
        self.exec(Action::Composite(actions))
    }

    fn outdent_action(&self, block_id: i64) -> Result<Option<Action>> {
        let record = block_record(&self.conn, block_id)?;
        let Some(parent_id) = record.parent_id else {
            return Ok(None);
        };
        let parent = block_record(&self.conn, parent_id)?;
        let next = self.next_sibling_key(parent.page_id, parent.parent_id, &parent.order_key)?;
        Ok(Some(Action::SetPosition {
            block_id,
            page_id: parent.page_id,
            parent_id: parent.parent_id,
            order_key: key_between(Some(&parent.order_key), next.as_deref())?,
        }))
    }

    /// Set or clear a block's marker directly. Clearing the marker removes the task state and its
    /// scheduled date in the same step, so a date never survives on a plain block.
    pub fn set_marker(&mut self, block_id: i64, marker: Option<Marker>) -> Result<()> {
        let actions = self.marker_actions(block_id, marker, Vec::new());
        self.exec(Action::Composite(actions))
    }

    /// The writes a marker implies: the marker itself, and — when clearing it — the scheduled date.
    fn marker_actions(
        &self,
        block_id: i64,
        marker: Option<Marker>,
        mut actions: Vec<Action>,
    ) -> Vec<Action> {
        actions.push(Action::SetMarker { block_id, marker });
        if marker.is_none() {
            actions.push(Action::SetScheduled {
                block_id,
                date: None,
            });
        }
        actions
    }

    /// Set a block's marker and its text together, as one undo step: what a slash command does when it
    /// takes the token it replaced out of the text and marks the block in the same gesture. Two commands
    /// would cost two presses of undo for one thing the user did. Clearing the marker also clears the
    /// scheduled date in the same step.
    pub fn set_marker_with_content(
        &mut self,
        block_id: i64,
        marker: Option<Marker>,
        content: &str,
    ) -> Result<()> {
        let actions = self.marker_actions(
            block_id,
            marker,
            vec![Action::SetContent {
                block_id,
                content: content.to_string(),
            }],
        );
        self.exec(Action::Composite(actions))
    }

    /// Schedule a block for `date`, or clear the date with `None`.
    ///
    /// Scheduling a block that is not a task also marks it TODO: the agenda lists tasks, so a date on an
    /// untasked block would silently never appear. Both writes are one action, so one undo steps back over
    /// the whole thing.
    pub fn set_scheduled(&mut self, block_id: i64, date: Option<&str>) -> Result<()> {
        if let Some(date) = date {
            ensure_date(date)?;
        }
        let actions = self.schedule_actions(block_id, date)?;
        self.exec(Action::Composite(actions))
    }

    /// The same for a scheduled date plus the text the command rewrote, so one undo takes back the whole
    /// slash command rather than the two halves of it.
    pub fn set_scheduled_with_content(
        &mut self,
        block_id: i64,
        date: Option<&str>,
        content: &str,
    ) -> Result<()> {
        if let Some(date) = date {
            ensure_date(date)?;
        }
        let mut actions = vec![Action::SetContent {
            block_id,
            content: content.to_string(),
        }];
        actions.extend(self.schedule_actions(block_id, date)?);
        self.exec(Action::Composite(actions))
    }

    /// The writes a scheduled date implies, in order: the date itself, then the TODO that makes the block
    /// visible to the agenda.
    fn schedule_actions(&self, block_id: i64, date: Option<&str>) -> Result<Vec<Action>> {
        let record = block_record(&self.conn, block_id)?;
        let mut actions = vec![Action::SetScheduled {
            block_id,
            date: date.map(str::to_string),
        }];
        if date.is_some() && record.marker.is_none() {
            actions.push(Action::SetMarker {
                block_id,
                marker: Some(Marker::first()),
            });
        }
        Ok(actions)
    }

    /// Everything due: open scheduled tasks, with a date up to `horizon_days` ahead. Past dates stay,
    /// flagged overdue, until the block is marked `DONE`.
    pub fn agenda(&self, today: &str, horizon_days: u32) -> Result<Vec<AgendaRow>> {
        let today_date = ensure_date(today)?;
        let horizon = today_date
            .checked_add_days(Days::new(horizon_days as u64))
            .ok_or_else(|| Error::BadDate(today.to_string()))?
            .format("%Y-%m-%d")
            .to_string();

        let mut stmt = self.conn.prepare(
            "SELECT b.id, b.parent_id, b.order_key, b.content, b.marker, b.scheduled_date, b.collapsed,
                    p.name, p.journal_date
             FROM block b JOIN page p ON p.id = b.page_id
             WHERE b.marker IN ('TODO', 'DOING')
               AND b.scheduled_date IS NOT NULL
               AND b.scheduled_date <= ?1
             ORDER BY b.scheduled_date, p.id, b.order_key",
        )?;

        let rows = stmt
            .query_map([horizon], |row| {
                let scheduled: Option<String> = row.get(5)?;
                Ok((
                    BlockRow {
                        id: row.get(0)?,
                        parent_id: row.get(1)?,
                        depth: 0,
                        order_key: row.get(2)?,
                        content: row.get(3)?,
                        marker: row
                            .get::<_, Option<String>>(4)?
                            .as_deref()
                            .and_then(Marker::parse),
                        scheduled_date: scheduled.clone(),
                        collapsed: row.get(6)?,
                        child_count: 0,
                    },
                    row.get::<_, String>(7)?,
                    row.get::<_, Option<String>>(8)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        Ok(rows
            .into_iter()
            .map(|(block, page_name, journal_date)| {
                let overdue = is_overdue(block.marker, block.scheduled_date.as_deref(), today);
                AgendaRow {
                    block,
                    page_name,
                    journal_date,
                    overdue,
                }
            })
            .collect())
    }

    /// The agenda rows a feature may use as sources: [`Store::agenda`] with every row inside a
    /// generated root or generated section excluded by the #101 predicates. The agenda view itself
    /// keeps using [`Store::agenda`] unchanged.
    pub fn agenda_sources(&self, anchor: &str, horizon_days: u32) -> Result<Vec<AgendaRow>> {
        let excluded = generated_block_ids_on(&self.conn)?;
        Ok(self
            .agenda(anchor, horizon_days)?
            .into_iter()
            .filter(|row| !excluded.contains(&row.block.id))
            .collect())
    }

    /// Blocks that reference `page`: explicit links first, then plain mentions.
    ///
    /// Mentions come from the full-text index, minus the blocks that already link, and are matched on
    /// whole words so a page called "Pla" is not "found" inside "Plastic".
    /// The quick switcher's query: pages whose name contains `query`, then blocks whose text matches it.
    ///
    /// Pages rank exact name, then prefix, then anywhere, alphabetical within a rank. Blocks are ranked by
    /// FTS5's bm25 over `block_fts` — the index exists for exactly this — and queried as a phrase with a
    /// prefix on its last word, so a half-typed word already matches. Both are capped: this feeds a list,
    /// not an archive.
    pub fn search(
        &self,
        query: &str,
        page_limit: usize,
        block_limit: usize,
    ) -> Result<SearchResults> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Ok(SearchResults::default());
        }
        let needle = trimmed.to_lowercase();

        let mut stmt = self.conn.prepare(
            "SELECT id, name, name_key, kind, journal_date FROM page
             WHERE instr(name_key, ?1) > 0
             ORDER BY CASE WHEN name_key = ?1 THEN 0
                           WHEN instr(name_key, ?1) = 1 THEN 1
                           ELSE 2 END,
                      name_key
             LIMIT ?2",
        )?;
        let pages = stmt
            .query_map(params![needle, page_limit as i64], read_page)?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        // Quoted, so the query is a phrase and its punctuation cannot become syntax.
        let fts_query = format!("\"{}\"*", trimmed.replace('"', ""));
        let excluded = generated_block_ids_on(&self.conn)?;
        let mut stmt = self.conn.prepare(
            "SELECT b.id, b.parent_id, b.order_key, b.content, b.marker, b.scheduled_date, b.collapsed,
                    p.name, p.journal_date
             FROM block_fts f
             JOIN block b ON b.id = f.rowid
             JOIN page p ON p.id = b.page_id
             WHERE block_fts MATCH ?1
               AND NOT EXISTS (SELECT 1 FROM board WHERE board.page_id = p.id)
             ORDER BY bm25(block_fts)",
        )?;
        let all_blocks = stmt
            .query_map(params![fts_query], |row| {
                let block = read_block_row(row, 0)?;
                let (snippet, matched) = snippet(&block.content, &needle);
                Ok(BlockHit {
                    snippet,
                    matched,
                    block,
                    page_name: row.get(7)?,
                    journal_date: row.get(8)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let visible: Vec<&BlockHit> = all_blocks
            .iter()
            .filter(|hit| !excluded.contains(&hit.block.id))
            .collect();

        // The caps decide what is shown, not what exists: an "all results (N)" count needs the latter.
        let total = {
            let page_total: i64 = self.conn.query_row(
                "SELECT COUNT(*) FROM page WHERE kind = 'page' AND instr(name_key, ?1) > 0",
                params![needle],
                |row| row.get(0),
            )?;
            (page_total.max(0) as usize) + visible.len()
        };
        let blocks = visible.into_iter().take(block_limit).cloned().collect();

        Ok(SearchResults {
            pages,
            blocks,
            total,
        })
    }

    /// Every journal day that was ever written, oldest first — what an export walks.
    pub fn journal_pages(&self) -> Result<Vec<Page>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, name_key, kind, journal_date FROM page
             WHERE kind = 'journal'
             ORDER BY journal_date",
        )?;
        let pages = stmt
            .query_map([], read_page)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(pages)
    }

    /// Every page with its update time and board flag, for the known-page-name candidate tiers.
    pub fn page_catalog(&self) -> Result<Vec<CatalogPage>> {
        let mut stmt = self.conn.prepare(
            "SELECT p.id, p.name, p.name_key, p.kind, p.journal_date,
                    MAX(p.updated_at, COALESCE((SELECT MAX(b.updated_at) FROM block b
                                                WHERE b.page_id = p.id), '')),
                    EXISTS (SELECT 1 FROM board WHERE board.page_id = p.id)
             FROM page p
             ORDER BY p.name_key",
        )?;
        let pages = stmt
            .query_map([], |row| {
                Ok(CatalogPage {
                    page: read_page(row)?,
                    updated_at: row.get(5)?,
                    is_board: row.get::<_, i64>(6)? != 0,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(pages)
    }

    /// Star or unstar a page. Outside the undo history: a note's text is what undo walks, and a star is
    /// not an edit to the note.
    pub fn set_favourite(&mut self, page_id: i64, favourite: bool) -> Result<()> {
        self.conn
            .execute(
                "UPDATE page SET favourite = ?2 WHERE id = ?1",
                params![page_id, i64::from(favourite)],
            )
            .map_err(Error::from)?;
        Ok(())
    }

    /// Whether a page is starred.
    pub fn is_favourite(&self, page_id: i64) -> Result<bool> {
        let favourite: Option<i64> = self
            .conn
            .query_row(
                "SELECT favourite FROM page WHERE id = ?1",
                [page_id],
                |row| row.get(0),
            )
            .optional()?;
        Ok(favourite.unwrap_or(0) != 0)
    }

    /// Record that a page was opened. Also outside the undo history: opening is not editing.
    ///
    /// The order is a counter, not a clock: two pages opened in the same second — the same millisecond, in
    /// a test — still have a definite order, and a wall clock that jumps backwards cannot reshuffle the
    /// sidebar.
    pub fn record_visit(&mut self, page_id: i64) -> Result<()> {
        self.conn
            .execute(
                "UPDATE page SET visit_order = (SELECT IFNULL(MAX(visit_order), 0) + 1 FROM page)
                 WHERE id = ?1",
                [page_id],
            )
            .map_err(Error::from)?;
        Ok(())
    }

    /// The starred pages, by name — the sidebar's Favourites.
    pub fn pages_by_favourite(&self) -> Result<Vec<Page>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, name_key, kind, journal_date FROM page
             WHERE kind = 'page' AND favourite = 1
             ORDER BY name_key",
        )?;
        let pages = stmt
            .query_map([], read_page)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(pages)
    }

    /// The names completion can offer for `query`: exact matches first, then prefixes, then
    /// substrings, most recently opened first inside each level — the same visit counter
    /// `recent_pages` reads — then by name. Never-opened pages rank after opened ones in their
    /// level. An empty query puts every name in the prefix level, so recency leads there too.
    ///
    /// A tag completion only offers names writable as one `#tag` token; a link completion offers
    /// every page, written journal days included either way. At most `limit` names come back,
    /// with the total match count beside them.
    pub fn completion_candidates(
        &self,
        query: &str,
        kind: CompletionKind,
        limit: usize,
    ) -> Result<CompletionMatches> {
        let mut stmt = self
            .conn
            .prepare("SELECT name, name_key, visit_order FROM page")?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<i64>>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        let needle = page_key(query);
        let mut ranked: Vec<(u8, Option<i64>, String, String)> = Vec::new();
        for (name, name_key, visit_order) in rows {
            if kind == CompletionKind::Tag && !tag_representable(&name) {
                continue;
            }
            let level = if name_key == needle {
                0
            } else if name_key.starts_with(&needle) {
                1
            } else if name_key.contains(&needle) {
                2
            } else {
                continue;
            };
            ranked.push((level, visit_order, name_key, name));
        }
        ranked.sort_by(|left, right| {
            left.0
                .cmp(&right.0)
                .then_with(|| match (left.1, right.1) {
                    (Some(a), Some(b)) => b.cmp(&a),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => std::cmp::Ordering::Equal,
                })
                .then_with(|| left.2.cmp(&right.2))
        });

        let total = ranked.len();
        let names = ranked
            .into_iter()
            .take(limit)
            .map(|(_, _, _, name)| name)
            .collect();
        Ok(CompletionMatches { names, total })
    }

    /// Named pages opened most recently, newest first — the sidebar's Recent.
    pub fn recent_pages(&self, limit: usize) -> Result<Vec<Page>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, name_key, kind, journal_date FROM page
             WHERE kind = 'page' AND visit_order IS NOT NULL
             ORDER BY visit_order DESC
             LIMIT ?1",
        )?;
        let pages = stmt
            .query_map([limit as i64], read_page)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(pages)
    }

    /// Write a consistent copy of the whole database to `path`.
    ///
    /// `VACUUM INTO` is the one way to copy a live SQLite database and get a file that is not a torn mix of
    /// pages: it reads under the connection's own snapshot and writes a compacted copy that opens on its
    /// own. The copy is prepared under a temporary name and only swapped in once it is complete, so a
    /// failed backup leaves the previous file exactly where it was.
    pub fn backup_into(&self, path: &Path) -> Result<()> {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| Error::Backup(format!("{} has no file name", path.display())))?;
        let temp = path.with_file_name(format!("{name}.tmp"));
        let old = path.with_file_name(format!("{name}.old"));
        let failed = |error: std::io::Error| Error::Backup(error.to_string());

        // A leftover temporary or old file is not data; clear it before writing. If one is a directory,
        // this fails and the real target is still untouched.
        if temp.exists() {
            std::fs::remove_file(&temp).map_err(failed)?;
        }
        if old.exists() {
            std::fs::remove_file(&old).map_err(failed)?;
        }

        self.conn
            .execute("VACUUM INTO ?1", params![temp.to_string_lossy()])
            .map_err(Error::from)?;

        let had_target = path.exists();
        if had_target {
            std::fs::rename(path, &old).map_err(failed)?;
        }
        if let Err(error) = std::fs::rename(&temp, path) {
            if had_target {
                let _ = std::fs::rename(&old, path);
            }
            let _ = std::fs::remove_file(&temp);
            return Err(failed(error));
        }
        if had_target {
            let _ = std::fs::remove_file(&old);
        }
        Ok(())
    }

    /// How many pages SQLite reports on the freelist for this connection.
    pub fn freelist_count(&self) -> Result<i64> {
        Ok(self
            .conn
            .pragma_query_value(None, "freelist_count", |row| row.get(0))?)
    }

    /// How many pages the database file holds, as SQLite counts them.
    pub fn page_count(&self) -> Result<i64> {
        Ok(self
            .conn
            .pragma_query_value(None, "page_count", |row| row.get(0))?)
    }

    /// Whether the freelist is large enough to vacuum: strictly more than one fifth of the database
    /// pages. At or below that threshold the file is left alone.
    pub fn should_vacuum(freelist_count: i64, page_count: i64) -> bool {
        page_count > 0 && freelist_count.saturating_mul(5) > page_count
    }

    /// Rebuild the database file with a plain `VACUUM`, then truncate the WAL checkpoint so the
    /// smaller file reaches disk while this connection stays open. Schema, data, and WAL mode are kept.
    pub fn vacuum(&mut self) -> Result<()> {
        self.conn.execute_batch("VACUUM")?;
        // In WAL mode the rebuilt pages sit in the log until a checkpoint truncates it; without this
        // the file on disk keeps its old length until the connection closes.
        let _: (i64, i64, i64) =
            self.conn
                .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| {
                    Ok((row.get(0)?, row.get(1)?, row.get(2)?))
                })?;
        Ok(())
    }

    /// Run [`Store::vacuum`] when the freelist exceeds one fifth of the database pages. Returns
    /// whether a vacuum ran.
    pub fn vacuum_if_needed(&mut self) -> Result<bool> {
        let freelist = self.freelist_count()?;
        let pages = self.page_count()?;
        if !Self::should_vacuum(freelist, pages) {
            return Ok(false);
        }
        self.vacuum()?;
        Ok(true)
    }

    /// Run SQLite's `PRAGMA quick_check` on this connection. Returns the first problem SQLite
    /// reports when the database is corrupt, or `Ok(())` when it reports `ok`.
    pub fn quick_check(&self) -> Result<()> {
        check_connection(&self.conn)
    }

    /// Run `PRAGMA quick_check` on a database file without migrating or sweeping it.
    pub fn quick_check_file(path: impl AsRef<Path>) -> Result<()> {
        let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        check_connection(&conn)
    }

    /// A stored setting, or `None` when it was never written.
    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT value FROM setting WHERE key = ?1", [key], |row| {
                row.get(0)
            })
            .optional()?)
    }

    /// Write a setting, replacing any previous value.
    pub fn set_setting(&mut self, key: &str, value: &str) -> Result<()> {
        self.conn
            .execute(
                "INSERT INTO setting (key, value) VALUES (?1, ?2)
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )
            .map_err(Error::from)?;
        Ok(())
    }

    /// Write parsed pages into the store as one transaction and one undo step.
    ///
    /// `Merge` replaces the blocks of every page or day the folder names; `ReplaceAll` clears every block
    /// first. The page rows are addresses and stay (or are created) outside the history.
    pub(crate) fn import_pages(&mut self, pages: &[ParsedPage], mode: ImportMode) -> Result<Moved> {
        let mut moved = Moved::default();
        let tx = self.conn.transaction()?;
        let mut inverses: Vec<Action> = Vec::new();

        // Images land before the blocks that reference them, inside the same transaction; undoing
        // the import removes the blocks and leaves the bytes for the next startup sweep.
        let mut image_hashes = std::collections::BTreeSet::new();
        for page in pages {
            for (info, bytes) in &page.assets {
                insert_asset_on(&tx, info, bytes)?;
                image_hashes.insert(info.hash.clone());
            }
            moved.images_missing += page.images_missing;
        }
        moved.images = image_hashes.len();

        if mode == ImportMode::ReplaceAll {
            for block_id in top_level_blocks(&tx, None)? {
                inverses.push(apply_action(&tx, &Action::Delete { block_id })?);
            }
        }

        for page in pages {
            let page_id = match page.journal_date.as_deref() {
                Some(date) => ensure_journal_page_on(&tx, date)?,
                None => ensure_page_on(&tx, &page.name)?,
            };

            if page.board && page.journal_date.is_none() {
                let before = read_board(&tx, page_id)?.map(|board| board.document);
                let after = Some(
                    page.document
                        .clone()
                        .unwrap_or_else(|| board::EMPTY_DOCUMENT.to_string()),
                );
                if before != after {
                    inverses.push(apply_action(
                        &tx,
                        &Action::SetBoard {
                            page_id,
                            before,
                            after,
                        },
                    )?);
                }
            }

            if let Some(date) = page.journal_date.as_deref() {
                inverses.push(apply_action(
                    &tx,
                    &Action::SetDayMode {
                        date: date.to_string(),
                        mode: page.mode,
                    },
                )?);
            }

            if mode == ImportMode::Merge {
                for block_id in top_level_blocks(&tx, Some(page_id))? {
                    inverses.push(apply_action(&tx, &Action::Delete { block_id })?);
                }
            }

            // The last block at each depth, so a bullet lands as the child of the nearest shallower one.
            let mut last_at_depth: HashMap<usize, i64> = HashMap::new();
            for bullet in &page.bullets {
                let depth = bullet.depth;
                let (parent_id, last_key) = if depth == 0 {
                    (None, last_top_key(&tx, page_id)?)
                } else {
                    match (0..depth)
                        .rev()
                        .find(|level| last_at_depth.contains_key(level))
                    {
                        Some(level) => {
                            let parent = last_at_depth[&level];
                            (Some(parent), last_child_key(&tx, parent)?)
                        }
                        None => (None, last_top_key(&tx, page_id)?),
                    }
                };

                let id = next_block_id_on(&tx)?;
                let now = now();
                let record = BlockRecord {
                    id,
                    page_id,
                    parent_id,
                    order_key: key_between(last_key.as_deref(), None)?,
                    content: bullet.content.clone(),
                    marker: bullet.marker,
                    scheduled_date: bullet.scheduled.clone(),
                    collapsed: false,
                    created_at: now.clone(),
                    updated_at: now,
                };
                inverses.push(apply_action(&tx, &Action::Insert { record })?);

                last_at_depth.insert(depth, id);
                for level in last_at_depth.keys().copied().collect::<Vec<_>>() {
                    if level > depth {
                        last_at_depth.remove(&level);
                    }
                }
                moved.blocks += 1;
            }

            if page.journal_date.is_some() {
                moved.days += 1;
            } else {
                moved.pages += 1;
            }
        }

        tx.commit()?;
        inverses.reverse();
        self.undo.push(Action::Composite(inverses));
        self.redo.clear();
        Ok(moved)
    }

    /// The page a block belongs to — what the view needs to show a block a search found.
    pub fn page_of_block(&self, block_id: i64) -> Result<Page> {
        self.conn
            .query_row(
                "SELECT p.id, p.name, p.name_key, p.kind, p.journal_date
                 FROM page p JOIN block b ON b.page_id = p.id
                 WHERE b.id = ?1",
                [block_id],
                read_page,
            )
            .optional()?
            .ok_or(Error::NotFound(block_id))
    }

    pub fn references(&self, page_id: i64) -> Result<Vec<ReferenceRow>> {
        let page = self.page(page_id)?;
        let mut out = Vec::new();

        let mut stmt = self.conn.prepare(
            "SELECT b.id, b.parent_id, b.order_key, b.content, b.marker, b.scheduled_date, b.collapsed,
                    p.name, p.journal_date
             FROM block_link l
             JOIN block b ON b.id = l.block_id
             JOIN page p ON p.id = b.page_id
             WHERE l.page_id = ?1
             ORDER BY p.journal_date IS NULL, p.journal_date DESC, b.order_key",
        )?;
        let linked = stmt
            .query_map([page_id], |row| {
                Ok(ReferenceRow {
                    block: read_block_row(row, 0)?,
                    page_name: row.get(7)?,
                    journal_date: row.get(8)?,
                    kind: ReferenceKind::Linked,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let linked_ids: Vec<i64> = linked.iter().map(|row| row.block.id).collect();
        out.extend(linked);

        let trimmed = page.name.trim();
        if trimmed.is_empty() {
            return Ok(out);
        }

        // Quoted so FTS treats it as a phrase rather than a query.
        let query = format!("\"{}\"", trimmed.replace('"', ""));
        let mut stmt = self.conn.prepare(
            "SELECT b.id, b.parent_id, b.order_key, b.content, b.marker, b.scheduled_date, b.collapsed,
                    p.name, p.journal_date
             FROM block_fts f
             JOIN block b ON b.id = f.rowid
             JOIN page p ON p.id = b.page_id
             WHERE block_fts MATCH ?1
             ORDER BY p.journal_date IS NULL, p.journal_date DESC, b.order_key
             LIMIT 200",
        )?;
        let mentions = stmt
            .query_map([query], |row| {
                Ok(ReferenceRow {
                    block: read_block_row(row, 0)?,
                    page_name: row.get(7)?,
                    journal_date: row.get(8)?,
                    kind: ReferenceKind::Mention,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        out.extend(
            mentions
                .into_iter()
                .filter(|row| !linked_ids.contains(&row.block.id))
                .filter(|row| mentions_whole_words(&row.block.content, trimmed)),
        );
        Ok(out)
    }

    /// Context for consolidating one named project page.
    ///
    /// Sources are journal blocks that explicitly link the page. Each source is returned with its
    /// descendants and ancestor framing. The project page itself, and any `[agent]` task subtree, is
    /// excluded. Plain mentions are not sources.
    pub fn project_context(
        &self,
        page_name: &str,
        since: Option<&str>,
        full: bool,
    ) -> Result<ProjectContext> {
        let page = self
            .page_by_name(page_name)?
            .ok_or_else(|| Error::PageNotFound(page_name.to_string()))?;
        if page.kind != PageKind::Page {
            return Err(Error::InvalidConsolidation(
                "a project must be a named page, not a journal day".to_string(),
            ));
        }
        if read_board(&self.conn, page.id)?.is_some() {
            return Err(Error::InvalidConsolidation(
                "a project cannot be a board".to_string(),
            ));
        }
        if let Some(since) = since {
            ensure_date(since)?;
        }

        self.check_generated_section_headings(page.id)?;
        let blocks = self.page_blocks_all(page.id)?;
        let digest_roots: Vec<&BlockRow> = blocks
            .iter()
            .filter(|block| {
                block.parent_id.is_none() && block.content.trim() == project::DIGEST_HEADING
            })
            .collect();
        let digest_root = digest_roots.first().copied();
        let digest_blocks = digest_root
            .map(|root| descendants_of(&blocks, root.id))
            .unwrap_or_default();
        let last_consolidated = digest_blocks
            .iter()
            .find(|block| {
                block
                    .content
                    .trim_start()
                    .starts_with(project::LAST_CONSOLIDATED_PREFIX)
            })
            .and_then(|block| project::first_date_link(&block.content));
        let mut generated_ids = generated_block_ids_on(&self.conn)?;
        if let Some(root) = digest_root {
            generated_ids.insert(root.id);
            generated_ids.extend(digest_blocks.iter().map(|block| block.id));
        }
        let human_notes = blocks
            .iter()
            .filter(|block| !generated_ids.contains(&block.id))
            .map(block_ref)
            .collect();

        let digest = DigestInfo {
            exists: digest_root.is_some(),
            block_id: digest_root.map(|block| block.id),
            last_consolidated: last_consolidated.clone(),
            blocks: digest_blocks,
            human_notes,
        };

        let effective_since = if full {
            None
        } else {
            since
                .map(str::to_string)
                .or_else(|| last_consolidated.clone())
        };
        let all_sources = self.project_sources(page.id, &generated_ids)?;
        let latest_day = all_sources.iter().map(|source| source.day.clone()).max();
        let nothing_new = match (effective_since.as_deref(), latest_day.as_deref()) {
            (Some(since), Some(latest)) => latest <= since,
            (Some(_), None) => true,
            (None, None) => true,
            (None, Some(_)) => false,
        };
        let sources = all_sources
            .into_iter()
            .filter(|source| {
                effective_since
                    .as_deref()
                    .is_none_or(|since| source.day.as_str() > since)
            })
            .collect();

        let agent_tasks = self.agent_tasks(page.id)?;
        let human_open_tasks = self.human_open_tasks(page.id)?;

        Ok(ProjectContext {
            project: page,
            digest,
            sources,
            agent_tasks,
            human_open_tasks,
            nothing_new,
        })
    }

    /// The current hash of a page's digest subtree, or `None` when it has no digest section.
    /// Duplicate digest sections are refused rather than picking one.
    pub fn digest_output_hash(&self, page_id: i64) -> Result<Option<String>> {
        let blocks = blocks_of_page(&self.conn, page_id, true)?;
        let root = digest_root_from_blocks(&blocks)?;
        let Some(root) = root else {
            return Ok(None);
        };
        Ok(Some(subtree_hash_on(&blocks, root.id)))
    }

    /// The digest's visible marker date and subtree hash, for an expected-base check.
    pub fn digest_base(&self, page_id: i64) -> Result<(Option<String>, Option<String>)> {
        let blocks = blocks_of_page(&self.conn, page_id, true)?;
        let root = digest_root_from_blocks(&blocks)?;
        let Some(root) = root else {
            return Ok((None, None));
        };
        let last = digest_markers_from_blocks(&blocks, &root)
            .first()
            .and_then(|(_, content)| project::first_date_link(content));
        let hash = subtree_hash_on(&blocks, root.id);
        Ok((last, Some(hash)))
    }

    /// Apply one project consolidation as a single undoable action.
    pub fn apply_consolidation(
        &mut self,
        request: &ConsolidationRequest,
    ) -> Result<ConsolidationResult> {
        let page = self
            .page_by_name(&request.page)?
            .ok_or_else(|| Error::PageNotFound(request.page.clone()))?;
        if page.kind != PageKind::Page {
            return Err(Error::InvalidConsolidation(
                "a project must be a named page, not a journal day".to_string(),
            ));
        }
        if read_board(&self.conn, page.id)?.is_some() {
            return Err(Error::InvalidConsolidation(
                "a project cannot be a board".to_string(),
            ));
        }
        self.check_generated_section_headings(page.id)?;

        let through_date = ensure_date(&request.through)?;
        let today = Local::now().date_naive();
        if through_date > today {
            return Err(Error::BadDate(format!(
                "{} is in the future",
                request.through
            )));
        }
        validate_consolidation_text(request, &page)?;

        let blocks = self.page_blocks_all(page.id)?;
        let digest_roots: Vec<&BlockRow> = blocks
            .iter()
            .filter(|block| {
                block.parent_id.is_none() && block.content.trim() == project::DIGEST_HEADING
            })
            .collect();
        if digest_roots.len() > 1 {
            return Err(Error::InvalidConsolidation(duplicate_digest_message()));
        }
        let digest_root = digest_roots.first().copied();
        let previous_markers: Vec<(i64, String)> = digest_root
            .map(|root| {
                descendants_of(&blocks, root.id)
                    .iter()
                    .filter_map(|block| {
                        block
                            .content
                            .trim_start()
                            .starts_with(project::LAST_CONSOLIDATED_PREFIX)
                            .then(|| {
                                blocks
                                    .iter()
                                    .find(|row| row.id == block.id)
                                    .map(|row| (row.id, row.content.clone()))
                            })
                            .flatten()
                    })
                    .collect()
            })
            .unwrap_or_default();
        let previous_last = previous_markers
            .first()
            .and_then(|(_, content)| project::first_date_link(content));
        if let Some(previous) = previous_last.as_deref()
            && request.through.as_str() < previous
        {
            return Err(Error::InvalidConsolidation(format!(
                "Last consolidated cannot move backwards from {previous} to {}",
                request.through
            )));
        }
        if request.expected_base.is_some() {
            let current_last = previous_last.clone();
            let current_hash = digest_root.map(|root| subtree_hash_on(&blocks, root.id));
            check_expected_base(
                request.expected_base.as_ref(),
                current_last.as_deref(),
                current_hash.as_deref(),
            )?;
        }
        let source_days = self.source_days(page.id, previous_last.as_deref(), &request.through)?;

        let new_tasks = self.new_agent_tasks(page.id, &request.tasks_to_create)?;
        let updates = self.closable_agent_tasks(&request.task_updates)?;
        let brief = if request.clear_brief {
            Brief::default()
        } else {
            request.brief.clone()
        };
        let brief_will_write = !request.clear_brief && !brief.is_empty();
        let existing_brief_blocks: Vec<i64> = digest_root
            .map(|root| {
                let timeline_id = blocks
                    .iter()
                    .find(|block| {
                        block.parent_id == Some(root.id)
                            && block.content.trim() == project::TIMELINE_HEADING
                    })
                    .map(|block| block.id);
                let marker_ids: HashSet<i64> = previous_markers.iter().map(|(id, _)| *id).collect();
                blocks
                    .iter()
                    .filter(|block| {
                        block.parent_id == Some(root.id)
                            && Some(block.id) != timeline_id
                            && !marker_ids.contains(&block.id)
                    })
                    .map(|block| block.id)
                    .collect()
            })
            .unwrap_or_default();
        let clear_will_write = request.clear_brief && !existing_brief_blocks.is_empty();
        let timeline_will_write = !request.timeline_entries.is_empty();
        let has_effective_change = brief_will_write
            || clear_will_write
            || timeline_will_write
            || !new_tasks.is_empty()
            || !updates.is_empty();
        if !has_effective_change {
            return Ok(ConsolidationResult {
                applied: false,
                through: request.through.clone(),
                source_days,
                tasks_created: 0,
                tasks_closed: 0,
                digest_block_id: digest_root.map(|block| block.id),
                task_root_block_id: None,
            });
        }

        let tx = self.conn.transaction()?;
        let mut inverses: Vec<Action> = Vec::new();
        let today_string = today.format("%Y-%m-%d").to_string();

        let digest_id = ensure_digest_root(&tx, page.id, &mut inverses)?;
        let children = direct_children(&tx, digest_id)?;
        let marker_ids: Vec<i64> = children
            .iter()
            .filter(|(_, content, _)| {
                content
                    .trim_start()
                    .starts_with(project::LAST_CONSOLIDATED_PREFIX)
            })
            .map(|(id, _, _)| *id)
            .collect();
        let last_id = marker_ids.first().copied();
        let timeline_id = children
            .iter()
            .find(|(_, content, _)| content.trim() == project::TIMELINE_HEADING)
            .map(|(id, _, _)| *id);

        // The brief sections are everything directly under the digest other than the marker and the
        // timeline heading. An empty brief keeps them untouched; a non-empty brief or the explicit
        // clear flag replaces them.
        if brief_will_write || request.clear_brief {
            for (id, content, _) in &children {
                let is_marker = content
                    .trim_start()
                    .starts_with(project::LAST_CONSOLIDATED_PREFIX);
                let is_timeline = content.trim() == project::TIMELINE_HEADING;
                if !is_marker && !is_timeline {
                    inverses.push(apply_action(&tx, &Action::Delete { block_id: *id })?);
                }
            }
        }

        let last_content = format!(
            "{} [[{}]]",
            project::LAST_CONSOLIDATED_PREFIX,
            request.through
        );
        let last_id = match last_id {
            Some(id) => {
                update_block_content(&tx, id, &last_content, &mut inverses)?;
                id
            }
            None => {
                insert_digest_child_at_start(&tx, page.id, digest_id, &last_content, &mut inverses)?
            }
        };
        let last_key = block_record(&tx, last_id)?.order_key;

        let timeline_id = match timeline_id {
            Some(id) => Some(id),
            None if timeline_will_write || brief_will_write || digest_root.is_none() => {
                Some(insert_digest_child_at_end(
                    &tx,
                    page.id,
                    digest_id,
                    project::TIMELINE_HEADING,
                    &mut inverses,
                )?)
            }
            None => None,
        };

        if brief_will_write {
            let timeline_id = timeline_id.expect("a brief writes above the timeline heading");
            let timeline_key = block_record(&tx, timeline_id)?.order_key;
            let mut previous_key = last_key;
            let mut insert_brief_section =
                |heading: &str, items: &[BriefItem], previous_key: &mut String| -> Result<()> {
                    let key =
                        key_between(Some(previous_key.as_str()), Some(timeline_key.as_str()))?;
                    let id = insert_block_at(
                        &tx,
                        page.id,
                        Some(digest_id),
                        &key,
                        heading,
                        None,
                        None,
                        &mut inverses,
                    )?;
                    *previous_key = key;
                    for item in items {
                        let content = project::format_brief_item(item);
                        append_child(&tx, page.id, id, &content, None, &mut inverses)?;
                    }
                    Ok(())
                };
            insert_brief_section("### Current state", &brief.current_state, &mut previous_key)?;
            insert_brief_section("### Decisions", &brief.decisions, &mut previous_key)?;
            insert_brief_section(
                "### Open questions",
                &brief.open_questions,
                &mut previous_key,
            )?;
        }

        // Merge timeline entries by date: one child per day.
        if let Some(timeline_id) = timeline_id {
            for entry in &request.timeline_entries {
                ensure_date(&entry.date)?;
                let content = project::format_timeline_entry(&entry.date, &entry.text);
                let entries = direct_children(&tx, timeline_id)?;
                let mut matches: Vec<i64> = entries
                    .iter()
                    .filter(|(_, content, _)| {
                        project::timeline_entry_date(content).as_deref()
                            == Some(entry.date.as_str())
                    })
                    .map(|(id, _, _)| *id)
                    .collect();
                if let Some(first) = matches.first().copied() {
                    update_block_content(&tx, first, &content, &mut inverses)?;
                    for duplicate in matches.drain(1..) {
                        inverses.push(apply_action(
                            &tx,
                            &Action::Delete {
                                block_id: duplicate,
                            },
                        )?);
                    }
                } else {
                    append_child(&tx, page.id, timeline_id, &content, None, &mut inverses)?;
                }
            }
        }

        let mut task_root_block_id = None;
        if !new_tasks.is_empty() {
            let today_page = ensure_journal_page_on(&tx, &today_string)?;
            let root_id = find_or_create_agent_task_root(
                &tx,
                today_page,
                page.id,
                &page.name,
                &mut inverses,
            )?;
            task_root_block_id = Some(root_id);
            for task in &new_tasks {
                let content = project::format_task(&task.text, &task.source_day);
                append_child(
                    &tx,
                    today_page,
                    root_id,
                    &content,
                    Some(Marker::Todo),
                    &mut inverses,
                )?;
            }
        }

        for block_id in &updates {
            inverses.push(apply_action(
                &tx,
                &Action::SetMarker {
                    block_id: *block_id,
                    marker: Some(Marker::Done),
                },
            )?);
        }

        tx.commit()?;
        inverses.reverse();
        self.undo.push(Action::Composite(inverses));
        self.redo.clear();

        Ok(ConsolidationResult {
            applied: true,
            through: request.through.clone(),
            source_days,
            tasks_created: new_tasks.len(),
            tasks_closed: updates.len(),
            digest_block_id: Some(digest_id),
            task_root_block_id,
        })
    }

    /// Move only the `Last consolidated` marker, creating the digest section with only the marker
    /// when the page has none. One undo step covers the whole change.
    pub fn advance_consolidation(
        &mut self,
        page_name: &str,
        through: &str,
        expected_base: Option<&ExpectedBase>,
    ) -> Result<ConsolidationResult> {
        let page = self
            .page_by_name(page_name)?
            .ok_or_else(|| Error::PageNotFound(page_name.to_string()))?;
        if page.kind != PageKind::Page {
            return Err(Error::InvalidConsolidation(
                "a project must be a named page, not a journal day".to_string(),
            ));
        }
        if read_board(&self.conn, page.id)?.is_some() {
            return Err(Error::InvalidConsolidation(
                "a project cannot be a board".to_string(),
            ));
        }
        let through_date = ensure_date(through)?;
        let today = Local::now().date_naive();
        if through_date > today {
            return Err(Error::BadDate(format!("{through} is in the future")));
        }
        let blocks = self.page_blocks_all(page.id)?;
        let digest_roots: Vec<&BlockRow> = blocks
            .iter()
            .filter(|block| {
                block.parent_id.is_none() && block.content.trim() == project::DIGEST_HEADING
            })
            .collect();
        if digest_roots.len() > 1 {
            return Err(Error::InvalidConsolidation(duplicate_digest_message()));
        }
        let digest_root = digest_roots.first().copied();
        let markers: Vec<(i64, String)> = digest_root
            .map(|root| {
                descendant_rows(&blocks, root.id)
                    .into_iter()
                    .filter(|block| {
                        block
                            .content
                            .trim_start()
                            .starts_with(project::LAST_CONSOLIDATED_PREFIX)
                    })
                    .map(|block| (block.id, block.content.clone()))
                    .collect()
            })
            .unwrap_or_default();
        if markers.len() > 1 {
            return Err(Error::InvalidConsolidation(
                "the digest has more than one Last consolidated line".to_string(),
            ));
        }
        let current_last = markers
            .first()
            .and_then(|(_, content)| project::first_date_link(content));
        if let Some(current) = current_last.as_deref()
            && through <= current
        {
            return Err(Error::InvalidConsolidation(format!(
                "Last consolidated is already {current} or later; nothing changed."
            )));
        }
        if expected_base.is_some() {
            let current_hash = digest_root.map(|root| subtree_hash_on(&blocks, root.id));
            check_expected_base(
                expected_base,
                current_last.as_deref(),
                current_hash.as_deref(),
            )?;
        }
        let source_days = self.source_days(page.id, current_last.as_deref(), through)?;

        let tx = self.conn.transaction()?;
        let mut inverses: Vec<Action> = Vec::new();
        let content = format!("{} [[{}]]", project::LAST_CONSOLIDATED_PREFIX, through);
        let digest_id = match digest_root {
            Some(root) => {
                let id = root.id;
                match markers.first().map(|(id, _)| *id) {
                    Some(marker_id) => {
                        update_block_content(&tx, marker_id, &content, &mut inverses)?;
                    }
                    None => {
                        insert_digest_child_at_start(&tx, page.id, id, &content, &mut inverses)?;
                    }
                }
                id
            }
            None => {
                let id = ensure_digest_root(&tx, page.id, &mut inverses)?;
                insert_digest_child_at_start(&tx, page.id, id, &content, &mut inverses)?;
                id
            }
        };
        tx.commit()?;
        inverses.reverse();
        self.undo.push(Action::Composite(inverses));
        self.redo.clear();
        Ok(ConsolidationResult {
            applied: true,
            through: through.to_string(),
            source_days,
            tasks_created: 0,
            tasks_closed: 0,
            digest_block_id: Some(digest_id),
            task_root_block_id: None,
        })
    }

    fn project_sources(
        &self,
        project_id: i64,
        generated_ids: &HashSet<i64>,
    ) -> Result<Vec<ProjectSource>> {
        let mut stmt = self.conn.prepare(
            "SELECT b.id, b.page_id, p.journal_date
             FROM block_link l
             JOIN block b ON b.id = l.block_id
             JOIN page p ON p.id = b.page_id
             WHERE l.page_id = ?1 AND p.kind = 'journal' AND l.kind IN ('link', 'tag')
             ORDER BY p.journal_date, b.order_key",
        )?;
        let refs = stmt
            .query_map([project_id], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        let mut by_page: HashMap<i64, Vec<BlockRow>> = HashMap::new();
        for (_, page_id, _) in &refs {
            if !by_page.contains_key(page_id) {
                by_page.insert(*page_id, self.page_blocks_all(*page_id)?);
            }
        }

        let mut sources = Vec::new();
        for day in refs
            .iter()
            .map(|(_, _, day)| day.clone())
            .collect::<HashSet<_>>()
        {
            let day_refs: Vec<(i64, i64)> = refs
                .iter()
                .filter(|(_, _, d)| *d == day)
                .map(|(block_id, page_id, _)| (*block_id, *page_id))
                .collect();
            let ref_ids: HashSet<i64> = day_refs.iter().map(|(id, _)| *id).collect();
            for (block_id, page_id) in day_refs {
                let blocks = &by_page[&page_id];
                let Some(root_id) = top_root_id(blocks, block_id) else {
                    continue;
                };
                let Some(root) = blocks.iter().find(|block| block.id == root_id) else {
                    continue;
                };
                if project::is_generated_block_root(&root.content)
                    || generated_ids.contains(&root_id)
                    || generated_ids.contains(&block_id)
                {
                    continue;
                }
                // A descendant reference under a reference root is already in that root's subtree.
                if ancestors_of(blocks, block_id)
                    .iter()
                    .any(|ancestor| ref_ids.contains(&ancestor.id))
                {
                    continue;
                }
                let Some(block) = blocks.iter().find(|block| block.id == block_id) else {
                    continue;
                };
                sources.push(ProjectSource {
                    day: day.clone(),
                    root: block_ref(block),
                    ancestors: ancestors_of(blocks, block_id)
                        .into_iter()
                        .filter(|ancestor| !generated_ids.contains(&ancestor.id))
                        .collect(),
                    children: descendants_of(blocks, block_id)
                        .into_iter()
                        .filter(|child| !generated_ids.contains(&child.id))
                        .collect(),
                });
            }
        }
        sources.sort_by(|left, right| {
            left.day
                .cmp(&right.day)
                .then_with(|| left.root.content.cmp(&right.root.content))
        });
        Ok(sources)
    }

    fn source_days(
        &self,
        project_id: i64,
        since: Option<&str>,
        through: &str,
    ) -> Result<Vec<String>> {
        let generated_ids = generated_block_ids_on(&self.conn)?;
        let mut days: Vec<String> = self
            .project_sources(project_id, &generated_ids)?
            .into_iter()
            .map(|source| source.day)
            .filter(|day| day.as_str() <= through)
            .filter(|day| since.is_none_or(|since| day.as_str() > since))
            .collect();
        days.sort();
        days.dedup();
        Ok(days)
    }

    fn agent_tasks(&self, project_id: i64) -> Result<Vec<TaskRef>> {
        let roots = self.agent_task_roots(project_id)?;
        let mut tasks = Vec::new();
        for (root_id, page_id, day) in roots {
            let blocks = self.page_blocks_all(page_id)?;
            for block in descendants_of(&blocks, root_id) {
                if block.marker.is_none() {
                    continue;
                }
                tasks.push(TaskRef {
                    block_id: block.id,
                    text: block.content.clone(),
                    marker: block.marker,
                    source_day: project::first_date_link(&block.content),
                    page_name: day.clone(),
                    journal_date: Some(day.clone()),
                    agent_owned: true,
                });
            }
        }
        Ok(tasks)
    }

    fn human_open_tasks(&self, project_id: i64) -> Result<Vec<TaskRef>> {
        let generated_ids = generated_block_ids_on(&self.conn)?;
        let mut stmt = self.conn.prepare(
            "SELECT b.id, b.page_id, p.name, p.journal_date, b.content, b.marker
             FROM block_link l
             JOIN block b ON b.id = l.block_id
             JOIN page p ON p.id = b.page_id
             WHERE l.page_id = ?1 AND b.marker IN ('TODO', 'DOING')
               AND l.kind IN ('link', 'tag')
             ORDER BY p.journal_date IS NULL, p.journal_date DESC, b.order_key",
        )?;
        let rows = stmt
            .query_map([project_id], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, Option<String>>(5)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        let mut tasks = Vec::new();
        for (block_id, page_id, page_name, journal_date, content, marker) in rows {
            let blocks = self.page_blocks_all(page_id)?;
            let Some(root_id) = top_root_id(&blocks, block_id) else {
                continue;
            };
            let Some(root) = blocks.iter().find(|block| block.id == root_id) else {
                continue;
            };
            if project::is_generated_block_root(&root.content)
                || generated_ids.contains(&block_id)
                || generated_ids.contains(&root_id)
            {
                continue;
            }
            tasks.push(TaskRef {
                block_id,
                text: content.clone(),
                marker: marker.as_deref().and_then(Marker::parse),
                source_day: journal_date
                    .clone()
                    .or_else(|| project::first_date_link(&content)),
                page_name,
                journal_date,
                agent_owned: false,
            });
        }
        Ok(tasks)
    }

    fn agent_task_roots(&self, project_id: i64) -> Result<Vec<(i64, i64, String)>> {
        let mut stmt = self.conn.prepare(
            "SELECT b.id, b.page_id, p.journal_date
             FROM block b
             JOIN page p ON p.id = b.page_id
             WHERE p.kind = 'journal' AND b.parent_id IS NULL
               AND substr(trim(b.content), 1, 7) = ?2
               AND EXISTS (SELECT 1 FROM block_link l
                           WHERE l.block_id = b.id AND l.page_id = ?1)
             ORDER BY p.journal_date, b.order_key",
        )?;
        Ok(stmt
            .query_map(params![project_id, project::AGENT_PREFIX], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?)
    }

    fn new_agent_tasks(
        &self,
        project_id: i64,
        proposed: &[TaskToCreate],
    ) -> Result<Vec<TaskToCreate>> {
        let mut existing = HashSet::new();
        for (root_id, page_id, _) in self.agent_task_roots(project_id)? {
            let blocks = self.page_blocks_all(page_id)?;
            for block in descendants_of(&blocks, root_id) {
                if block.marker.is_none() {
                    continue;
                }
                if let Some(day) = project::first_date_link(&block.content) {
                    existing.insert((day, project::normalized_task_text(&block.content)));
                }
            }
        }
        let mut out = Vec::new();
        for task in proposed {
            ensure_date(&task.source_day)?;
            let key = (
                task.source_day.clone(),
                project::normalized_task_text(&task.text),
            );
            if existing.insert(key) {
                out.push(task.clone());
            }
        }
        Ok(out)
    }

    fn closable_agent_tasks(&self, updates: &[TaskUpdate]) -> Result<Vec<i64>> {
        let mut out = Vec::new();
        for update in updates {
            if update.marker != Marker::Done {
                return Err(Error::InvalidConsolidation(
                    "only closing an agent task is supported".to_string(),
                ));
            }
            let page_id: i64 = self
                .conn
                .query_row(
                    "SELECT page_id FROM block WHERE id = ?1",
                    [update.block_id],
                    |row| row.get(0),
                )
                .optional()?
                .ok_or(Error::NotFound(update.block_id))?;
            let blocks = self.page_blocks_all(page_id)?;
            let Some(root_id) = top_root_id(&blocks, update.block_id) else {
                continue;
            };
            let Some(root) = blocks.iter().find(|block| block.id == root_id) else {
                continue;
            };
            if !project::is_agent_root(&root.content) {
                return Err(Error::InvalidConsolidation(
                    "a task outside an [agent] root cannot be closed".to_string(),
                ));
            }
            if root_id == update.block_id {
                return Err(Error::InvalidConsolidation(
                    "the task root itself cannot be closed".to_string(),
                ));
            }
            let Some(block) = blocks.iter().find(|block| block.id == update.block_id) else {
                return Err(Error::NotFound(update.block_id));
            };
            if block.marker.is_none() {
                return Err(Error::InvalidConsolidation(
                    "only a marked task can be closed".to_string(),
                ));
            }
            if block.marker != Some(Marker::Done) {
                out.push(update.block_id);
            }
        }
        Ok(out)
    }

    /// Replace one block with a tree of blocks in a single undo step.
    ///
    /// The new rows land after the source and the source is deleted last, so no id the history still
    /// references is handed out again.
    pub fn replace_block_with_tree(&mut self, request: &ReplaceBlock) -> Result<Replaced> {
        let source = block_record(&self.conn, request.block_id)?;
        if source.content != request.base_content {
            return Err(Error::BlockChanged {
                current: source.content,
            });
        }
        let children = direct_children(&self.conn, request.block_id)?;
        if !children.is_empty() {
            return Err(Error::HasChildren(children.len()));
        }
        validate_tree(&request.roots)?;

        let next = self.next_sibling_key(source.page_id, source.parent_id, &source.order_key)?;

        let tx = self.conn.transaction()?;
        let mut inverses: Vec<Action> = Vec::new();
        let mut inserted = 0;
        let mut first_id = None;
        let mut prev = Some(source.order_key.clone());

        for root in &request.roots {
            let key = key_between(prev.as_deref(), next.as_deref())?;
            let id = insert_tree(
                &tx,
                source.page_id,
                source.parent_id,
                &key,
                root,
                &mut inverses,
                &mut inserted,
            )?;
            first_id.get_or_insert(id);
            prev = Some(key);
        }

        inverses.push(apply_action(
            &tx,
            &Action::Delete {
                block_id: request.block_id,
            },
        )?);
        tx.commit()?;
        inverses.reverse();
        self.undo.push(Action::Composite(inverses));
        self.redo.clear();

        Ok(Replaced {
            block_id: request.block_id,
            first_id,
            inserted,
        })
    }

    /// Delete a block and everything under it. One undo step restores the whole subtree.
    pub fn delete_block(&mut self, block_id: i64) -> Result<()> {
        self.exec(Action::Delete { block_id })
    }

    /// One transaction and one undo group: page creation, inserts, deletes, content updates and
    /// marker/schedule changes. A failure anywhere rolls the whole transaction back. Undo restores
    /// prior content byte-identical; redo reapplies the group. It covers note content only, not AI
    /// inbox/dedup/run-log state.
    pub fn apply_composite(&mut self, ops: &[CompositeOp]) -> Result<CompositeOutcome> {
        let tx = self.conn.transaction()?;
        let mut inverses: Vec<Action> = Vec::new();
        let mut outcome = CompositeOutcome::default();

        for op in ops {
            match op {
                CompositeOp::CreatePage { name } => {
                    let id = create_named_page_on(&tx, name, &mut inverses)?;
                    outcome.pages.push((name.clone(), id));
                }
                CompositeOp::EnsureJournalPage { date } => {
                    let (id, _) = ensure_composite_journal_page(&tx, date, &mut inverses)?;
                    outcome.pages.push((date.clone(), id));
                }
                CompositeOp::Insert {
                    page,
                    parent_id,
                    after,
                    content,
                    marker,
                    scheduled_date,
                } => {
                    let (page_id, label) = match page {
                        PageRef::Existing(id) => {
                            page_record(&tx, *id)?;
                            (*id, id.to_string())
                        }
                        PageRef::Named(name) => {
                            let (id, _) = ensure_composite_named_page(&tx, name, &mut inverses)?;
                            (id, name.clone())
                        }
                        PageRef::Journal(date) => {
                            let (id, _) = ensure_composite_journal_page(&tx, date, &mut inverses)?;
                            (id, date.clone())
                        }
                    };
                    outcome.pages.push((label, page_id));
                    if content.trim().is_empty() {
                        return Err(Error::BadTree("a block has no text".to_string()));
                    }
                    if let Some(date) = scheduled_date {
                        ensure_date(date)?;
                    }
                    let (resolved_parent, order_key) = match after {
                        Some(anchor_id) => {
                            let anchor = block_record(&tx, *anchor_id)?;
                            if anchor.page_id != page_id {
                                return Err(Error::NotFound(*anchor_id));
                            }
                            if let Some(parent) = parent_id
                                && Some(*parent) != anchor.parent_id
                            {
                                return Err(Error::InvalidPosition {
                                    prev: None,
                                    next: None,
                                });
                            }
                            let next = next_sibling_key_on(
                                &tx,
                                page_id,
                                anchor.parent_id,
                                &anchor.order_key,
                            )?;
                            let key = key_between(Some(&anchor.order_key), next.as_deref())?;
                            (anchor.parent_id, key)
                        }
                        None => {
                            if let Some(parent) = parent_id {
                                let parent_record = block_record(&tx, *parent)?;
                                if parent_record.page_id != page_id {
                                    return Err(Error::NotFound(*parent));
                                }
                            }
                            let last = match parent_id {
                                Some(parent) => last_child_key(&tx, *parent)?,
                                None => last_top_key(&tx, page_id)?,
                            };
                            let key = key_between(last.as_deref(), None)?;
                            (*parent_id, key)
                        }
                    };
                    let id = next_block_id_on(&tx)?;
                    let now = now();
                    let record = BlockRecord {
                        id,
                        page_id,
                        parent_id: resolved_parent,
                        order_key,
                        content: content.clone(),
                        marker: *marker,
                        scheduled_date: scheduled_date.clone(),
                        collapsed: false,
                        created_at: now.clone(),
                        updated_at: now,
                    };
                    inverses.push(apply_action(&tx, &Action::Insert { record })?);
                    outcome.inserted.push(id);
                }
                CompositeOp::InsertTree {
                    page,
                    parent_id,
                    after,
                    roots,
                } => {
                    validate_tree(roots)?;
                    let (page_id, label) = match page {
                        PageRef::Existing(id) => {
                            page_record(&tx, *id)?;
                            (*id, id.to_string())
                        }
                        PageRef::Named(name) => {
                            let (id, _) = ensure_composite_named_page(&tx, name, &mut inverses)?;
                            (id, name.clone())
                        }
                        PageRef::Journal(date) => {
                            let (id, _) = ensure_composite_journal_page(&tx, date, &mut inverses)?;
                            (id, date.clone())
                        }
                    };
                    outcome.pages.push((label, page_id));
                    let (resolved_parent, order_key) = match after {
                        Some(anchor_id) => {
                            let anchor = block_record(&tx, *anchor_id)?;
                            if anchor.page_id != page_id {
                                return Err(Error::NotFound(*anchor_id));
                            }
                            if let Some(parent) = parent_id
                                && Some(*parent) != anchor.parent_id
                            {
                                return Err(Error::InvalidPosition {
                                    prev: None,
                                    next: None,
                                });
                            }
                            let next = next_sibling_key_on(
                                &tx,
                                page_id,
                                anchor.parent_id,
                                &anchor.order_key,
                            )?;
                            let key = key_between(Some(&anchor.order_key), next.as_deref())?;
                            (anchor.parent_id, key)
                        }
                        None => {
                            if let Some(parent) = parent_id {
                                let parent_record = block_record(&tx, *parent)?;
                                if parent_record.page_id != page_id {
                                    return Err(Error::NotFound(*parent));
                                }
                            }
                            let last = match parent_id {
                                Some(parent) => last_child_key(&tx, *parent)?,
                                None => last_top_key(&tx, page_id)?,
                            };
                            let key = key_between(last.as_deref(), None)?;
                            (*parent_id, key)
                        }
                    };
                    let mut key = order_key;
                    for root in roots {
                        let mut ids = Vec::new();
                        insert_composite_tree(
                            &tx,
                            page_id,
                            resolved_parent,
                            &key,
                            root,
                            &mut inverses,
                            &mut ids,
                        )?;
                        outcome.inserted.extend(ids);
                        let next = next_sibling_key_on(&tx, page_id, resolved_parent, &key)?;
                        key = key_between(Some(&key), next.as_deref())?;
                    }
                }
                CompositeOp::DeleteBlock { block_id } => {
                    inverses.push(apply_action(
                        &tx,
                        &Action::Delete {
                            block_id: *block_id,
                        },
                    )?);
                }
                CompositeOp::SetContent { block_id, content } => {
                    inverses.push(apply_action(
                        &tx,
                        &Action::SetContent {
                            block_id: *block_id,
                            content: content.clone(),
                        },
                    )?);
                }
                CompositeOp::SetMarker { block_id, marker } => {
                    inverses.push(apply_action(
                        &tx,
                        &Action::SetMarker {
                            block_id: *block_id,
                            marker: *marker,
                        },
                    )?);
                    if marker.is_none() {
                        inverses.push(apply_action(
                            &tx,
                            &Action::SetScheduled {
                                block_id: *block_id,
                                date: None,
                            },
                        )?);
                    }
                }
                CompositeOp::SetScheduled { block_id, date } => {
                    if let Some(date) = date {
                        ensure_date(date)?;
                    }
                    let record = block_record(&tx, *block_id)?;
                    inverses.push(apply_action(
                        &tx,
                        &Action::SetScheduled {
                            block_id: *block_id,
                            date: date.clone(),
                        },
                    )?);
                    if date.is_some() && record.marker.is_none() {
                        inverses.push(apply_action(
                            &tx,
                            &Action::SetMarker {
                                block_id: *block_id,
                                marker: Some(Marker::first()),
                            },
                        )?);
                    }
                }
            }
        }

        tx.commit()?;
        inverses.reverse();
        self.undo.push(Action::Composite(inverses));
        self.redo.clear();
        Ok(outcome)
    }

    /// Return the existing top-level block for `heading` on a page, or `None`, refusing with a
    /// sentence naming the page and heading when the page carries two or more of them. Features call
    /// this before reading or replacing their previous generated section.
    pub fn unique_generated_section(&self, page_id: i64, heading: &str) -> Result<Option<i64>> {
        let page = page_record(&self.conn, page_id)?;
        let mut stmt = self.conn.prepare(
            "SELECT id, content FROM block
             WHERE page_id = ?1 AND parent_id IS NULL
             ORDER BY order_key",
        )?;
        let rows = stmt
            .query_map([page_id], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut ids = Vec::new();
        for (id, content) in rows {
            if project::is_generated_section(&content) && content.trim() == heading {
                ids.push(id);
            }
        }
        if ids.len() > 1 {
            return Err(Error::InvalidConsolidation(format!(
                "the page «{}» has more than one {} section",
                page.name, heading
            )));
        }
        Ok(ids.first().copied())
    }

    /// Run [`Store::unique_generated_section`] for every AI-owned heading on the page.
    pub fn check_generated_section_headings(&self, page_id: i64) -> Result<()> {
        for heading in project::GENERATED_SECTION_HEADINGS {
            self.unique_generated_section(page_id, heading)?;
        }
        Ok(())
    }

    /// Every block inside a generated root or generated section subtree on any page.
    pub fn generated_block_ids(&self) -> Result<HashSet<i64>> {
        generated_block_ids_on(&self.conn)
    }

    /// Persist whether a block's children are folded. This is view state, like a star or a visit: it
    /// stays outside the undo history, so undo never unfolds something the user folded.
    pub fn set_collapsed(&mut self, block_id: i64, collapsed: bool) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE block SET collapsed = ?2, updated_at = ?3 WHERE id = ?1",
            params![block_id, collapsed, now()],
        )?;
        if changed == 0 {
            return Err(Error::NotFound(block_id));
        }
        Ok(())
    }

    // ----- AI persistence ----------------------------------------------------------------------

    pub fn record_ai_run(&mut self, input: &NewRunLog<'_>) -> Result<i64> {
        let started_at = input.started_at.map(str::to_string).unwrap_or_else(now);
        self.conn.execute(
            "INSERT INTO ai_run_log
               (feature, period, schedule_period, subject_id, started_at, outcome, billed, complete,
                sentence, dropped, capped_output, truncated_input_blocks, truncated_input_days,
                source_hash, output_hash, accepted_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL, ?8, ?9, ?10, ?11, ?12, ?13, ?14, NULL)",
            params![
                input.feature,
                input.period,
                input.schedule_period,
                input.subject_id,
                started_at,
                input.outcome.as_str(),
                i64::from(input.billed),
                input.sentence,
                input.dropped as i64,
                input.capped_output as i64,
                input.truncated_input_blocks as i64,
                input.truncated_input_days as i64,
                input.source_hash,
                input.output_hash,
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Record a pre-send refusal: zero provider calls, not billed, no output and no counters. Used
    /// after the pre-provider checks (duplicate AI-owned heading, over-budget scope, invalid scope).
    #[allow(clippy::too_many_arguments)]
    pub fn log_ai_refusal(
        &mut self,
        feature: &str,
        period: &str,
        schedule_period: Option<&str>,
        subject_id: Option<i64>,
        started_at: Option<&str>,
        sentence: &str,
        source_hash: Option<&str>,
    ) -> Result<i64> {
        self.record_ai_run(&NewRunLog {
            feature,
            period,
            schedule_period,
            subject_id,
            started_at,
            outcome: RunOutcome::Refused,
            billed: false,
            sentence,
            dropped: 0,
            capped_output: 0,
            truncated_input_blocks: 0,
            truncated_input_days: 0,
            source_hash,
            output_hash: None,
        })
    }

    pub fn ai_run_log(&self) -> Result<Vec<RunLogRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, feature, period, schedule_period, subject_id, started_at, outcome, billed,
                    complete, sentence, dropped, capped_output, truncated_input_blocks,
                    truncated_input_days, source_hash, output_hash, accepted_at
             FROM ai_run_log
             ORDER BY started_at, id",
        )?;
        let rows = stmt
            .query_map([], read_ai_run_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn create_ai_pending_run(&mut self, input: &NewPendingRun<'_>) -> Result<i64> {
        let created_at = input.created_at.map(str::to_string).unwrap_or_else(now);
        let expires_at = match input.expires_at {
            Some(value) => value.to_string(),
            None => add_days_rfc3339(
                &created_at,
                crate::ai::persistence::PENDING_RUN_DEFAULT_DAYS,
            ),
        };
        self.conn.execute(
            "INSERT INTO ai_pending_run
               (run_id, feature, period, subject_id, payload, created_at, expires_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                input.run_id,
                input.feature,
                input.period,
                input.subject_id,
                input.payload,
                created_at,
                expires_at
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn ai_pending_runs(&self) -> Result<Vec<PendingRunRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, run_id, feature, period, subject_id, payload, created_at, expires_at
             FROM ai_pending_run
             ORDER BY created_at, id",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok(PendingRunRow {
                    id: row.get(0)?,
                    run_id: row.get(1)?,
                    feature: row.get(2)?,
                    period: row.get(3)?,
                    subject_id: row.get(4)?,
                    payload: row.get(5)?,
                    created_at: row.get(6)?,
                    expires_at: row.get(7)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn ai_pending_run(&self, id: i64) -> Result<Option<PendingRunRow>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id, run_id, feature, period, subject_id, payload, created_at, expires_at
                 FROM ai_pending_run WHERE id = ?1",
                [id],
                |row| {
                    Ok(PendingRunRow {
                        id: row.get(0)?,
                        run_id: row.get(1)?,
                        feature: row.get(2)?,
                        period: row.get(3)?,
                        subject_id: row.get(4)?,
                        payload: row.get(5)?,
                        created_at: row.get(6)?,
                        expires_at: row.get(7)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn ai_pending_runs_unexpired(&self, at: &str) -> Result<Vec<PendingRunRow>> {
        Ok(self
            .ai_pending_runs()?
            .into_iter()
            .filter(|row| row.expires_at.as_str() > at)
            .collect())
    }

    pub fn create_ai_proposal(&mut self, input: &NewProposal<'_>) -> Result<i64> {
        let created_at = input.created_at.map(str::to_string).unwrap_or_else(now);
        let expires_at = match input.expires_at {
            Some(value) => value.to_string(),
            None => add_days_rfc3339(&created_at, crate::ai::persistence::PROPOSAL_DEFAULT_DAYS),
        };
        self.conn.execute(
            "INSERT INTO ai_proposal (feature, payload, fingerprint, created_at, expires_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                input.feature,
                input.payload,
                input.fingerprint,
                created_at,
                expires_at
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn ai_proposals(&self) -> Result<Vec<ProposalRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, feature, payload, fingerprint, created_at, expires_at
             FROM ai_proposal ORDER BY created_at, id",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok(ProposalRow {
                    id: row.get(0)?,
                    feature: row.get(1)?,
                    payload: row.get(2)?,
                    fingerprint: row.get(3)?,
                    created_at: row.get(4)?,
                    expires_at: row.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn ai_proposals_unexpired(&self, at: &str) -> Result<Vec<ProposalRow>> {
        Ok(self
            .ai_proposals()?
            .into_iter()
            .filter(|row| row.expires_at.as_str() > at)
            .collect())
    }

    /// Decide a pending proposal: delete its payload row and write the hash-only dedup record in the
    /// same transaction. The producing run-log row is not touched.
    pub fn decide_ai_proposal(
        &mut self,
        id: i64,
        state: DedupState,
        source_hash: &str,
        title_hash: &str,
        target_page_id: Option<i64>,
    ) -> Result<DedupRecord> {
        let proposal = self
            .ai_proposals()?
            .into_iter()
            .find(|proposal| proposal.id == id)
            .ok_or(Error::NotFound(id))?;
        let created_at = now();
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO ai_dedup
               (feature, fingerprint, state, source_hash, title_hash, target_page_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (feature, fingerprint) DO UPDATE SET
               state = excluded.state,
               source_hash = excluded.source_hash,
               title_hash = excluded.title_hash,
               target_page_id = excluded.target_page_id,
               created_at = excluded.created_at",
            params![
                proposal.feature,
                proposal.fingerprint,
                state.as_str(),
                source_hash,
                title_hash,
                target_page_id,
                created_at
            ],
        )?;
        tx.execute("DELETE FROM ai_proposal WHERE id = ?1", [id])?;
        tx.commit()?;
        Ok(DedupRecord {
            feature: proposal.feature,
            state,
            fingerprint: proposal.fingerprint,
            source_hash: source_hash.to_string(),
            title_hash: title_hash.to_string(),
            target_page_id,
            created_at,
        })
    }

    pub fn write_ai_dedup(&mut self, input: &DedupInput<'_>) -> Result<()> {
        let created_at = now();
        self.conn.execute(
            "INSERT INTO ai_dedup
               (feature, fingerprint, state, source_hash, title_hash, target_page_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (feature, fingerprint) DO UPDATE SET
               state = excluded.state,
               source_hash = excluded.source_hash,
               title_hash = excluded.title_hash,
               target_page_id = excluded.target_page_id,
               created_at = excluded.created_at",
            params![
                input.feature,
                input.fingerprint,
                input.state.as_str(),
                input.source_hash,
                input.title_hash,
                input.target_page_id,
                created_at
            ],
        )?;
        Ok(())
    }

    pub fn ai_dedup_records(&self) -> Result<Vec<DedupRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT feature, state, fingerprint, source_hash, title_hash, target_page_id, created_at
             FROM ai_dedup ORDER BY feature, fingerprint",
        )?;
        let rows = stmt
            .query_map([], |row| {
                let state: String = row.get(1)?;
                Ok(DedupRecord {
                    feature: row.get(0)?,
                    state: DedupState::parse(&state).unwrap_or(DedupState::Rejected),
                    fingerprint: row.get(2)?,
                    source_hash: row.get(3)?,
                    title_hash: row.get(4)?,
                    target_page_id: row.get(5)?,
                    created_at: row.get(6)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Replace the human summary on an existing run row, after an acceptance knows the final counts.
    pub fn update_ai_run_sentence(&mut self, run_id: i64, sentence: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE ai_run_log SET sentence = ?2 WHERE id = ?1",
            params![run_id, sentence],
        )?;
        Ok(())
    }

    /// Accept a run that has no pending payload (a manual review sheet): set `accepted_at`, the
    /// post-edit `output_hash` and `complete` on the run's own row. `complete` is forced false when
    /// the run recorded dropped or capped items. `source_hash` and `outcome` are unchanged.
    pub fn accept_ai_run(
        &mut self,
        run_id: i64,
        accepted_at: &str,
        output_hash: &str,
        complete: bool,
    ) -> Result<()> {
        let (dropped, capped): (i64, i64) = self
            .conn
            .query_row(
                "SELECT dropped, capped_output FROM ai_run_log WHERE id = ?1",
                [run_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .ok_or(Error::NotFound(run_id))?;
        let complete = complete && dropped == 0 && capped == 0;
        self.conn.execute(
            "UPDATE ai_run_log
             SET accepted_at = ?2, output_hash = ?3, complete = ?4
             WHERE id = ?1",
            params![run_id, accepted_at, output_hash, i64::from(complete)],
        )?;
        Ok(())
    }

    /// Accept a pending run: set `accepted_at`, the post-edit `output_hash` and `complete` on the
    /// producing run's own row, then delete the payload. `source_hash` and `outcome` are unchanged.
    pub fn accept_ai_pending_run(
        &mut self,
        id: i64,
        accepted_at: &str,
        output_hash: &str,
        complete: bool,
    ) -> Result<()> {
        let pending = self.ai_pending_run(id)?.ok_or(Error::NotFound(id))?;
        let tx = self.conn.transaction()?;
        let (dropped, capped): (i64, i64) = tx
            .query_row(
                "SELECT dropped, capped_output FROM ai_run_log WHERE id = ?1",
                [pending.run_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .ok_or(Error::NotFound(pending.run_id))?;
        let complete = complete && dropped == 0 && capped == 0;
        tx.execute(
            "UPDATE ai_run_log
             SET accepted_at = ?2, output_hash = ?3, complete = ?4
             WHERE id = ?1",
            params![
                pending.run_id,
                accepted_at,
                output_hash,
                i64::from(complete)
            ],
        )?;
        tx.execute("DELETE FROM ai_pending_run WHERE id = ?1", [id])?;
        tx.commit()?;
        Ok(())
    }

    /// Reject/dismiss a pending run: delete the payload, leave the run row at `success` with
    /// `accepted_at` and `complete` null. The period and slot stay satisfied.
    pub fn discard_ai_pending_run(&mut self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM ai_pending_run WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Expire pending runs and proposals at `at`: pending runs transition their linked unaccepted
    /// `success` row to `expired`; proposals are deleted and their producing outcomes stay `success`.
    pub fn expire_ai_pending(&mut self, at: &str) -> Result<usize> {
        let tx = self.conn.transaction()?;
        let expired_runs: Vec<(i64, i64)> = {
            let mut stmt =
                tx.prepare("SELECT id, run_id FROM ai_pending_run WHERE expires_at <= ?1")?;
            let rows = stmt
                .query_map([at], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };
        for (pending_id, run_id) in &expired_runs {
            tx.execute(
                "UPDATE ai_run_log SET outcome = 'expired'
                 WHERE id = ?1 AND outcome = 'success' AND accepted_at IS NULL",
                [run_id],
            )?;
            tx.execute("DELETE FROM ai_pending_run WHERE id = ?1", [pending_id])?;
        }
        tx.execute("DELETE FROM ai_proposal WHERE expires_at <= ?1", [at])?;
        tx.commit()?;
        Ok(expired_runs.len())
    }

    /// Purge pending payloads for one feature or all features (master switch off). Linked
    /// unaccepted `success` rows transition to `purged`; proposals are deleted; dedup and history
    /// survive.
    pub fn purge_ai_pending(&mut self, feature: Option<&str>) -> Result<usize> {
        let tx = self.conn.transaction()?;
        let pending_runs: Vec<(i64, i64)> = match feature {
            Some(feature) => {
                let mut stmt =
                    tx.prepare("SELECT id, run_id FROM ai_pending_run WHERE feature = ?1")?;
                stmt.query_map([feature], |row| Ok((row.get(0)?, row.get(1)?)))?
                    .collect::<rusqlite::Result<Vec<_>>>()?
            }
            None => {
                let mut stmt = tx.prepare("SELECT id, run_id FROM ai_pending_run")?;
                stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                    .collect::<rusqlite::Result<Vec<_>>>()?
            }
        };
        for (pending_id, run_id) in &pending_runs {
            tx.execute(
                "UPDATE ai_run_log SET outcome = 'purged'
                 WHERE id = ?1 AND outcome = 'success' AND accepted_at IS NULL",
                [run_id],
            )?;
            tx.execute("DELETE FROM ai_pending_run WHERE id = ?1", [pending_id])?;
        }
        let removed_proposals = match feature {
            Some(feature) => tx.execute("DELETE FROM ai_proposal WHERE feature = ?1", [feature])?,
            None => tx.execute("DELETE FROM ai_proposal", [])?,
        };
        tx.commit()?;
        Ok(pending_runs.len() + removed_proposals)
    }

    /// The derived badge count from the feature's single declared source, counting only unexpired
    /// rows and never summing sources.
    pub fn ai_badge_count(&self, feature: &str, at: &str) -> Result<usize> {
        let Some(descriptor) = crate::ai::registry::feature_by_id(feature) else {
            return Ok(0);
        };
        match descriptor.badge_source {
            BadgeSource::PendingRun => Ok(self
                .ai_pending_runs()?
                .into_iter()
                .filter(|row| row.feature == feature && row.expires_at.as_str() > at)
                .count()),
            BadgeSource::Proposals => Ok(self
                .ai_proposals()?
                .into_iter()
                .filter(|row| row.feature == feature && row.expires_at.as_str() > at)
                .count()),
            BadgeSource::None => Ok(0),
        }
    }

    // ----- history -----------------------------------------------------------------------------

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Undo the last change. Returns `false` when there was nothing to undo.
    pub fn undo(&mut self) -> Result<bool> {
        let Some(action) = self.undo.pop() else {
            return Ok(false);
        };
        let inverse = self.apply(&action)?;
        self.redo.push(inverse);
        Ok(true)
    }

    /// Redo the last undone change. Returns `false` when there was nothing to redo.
    pub fn redo(&mut self) -> Result<bool> {
        let Some(action) = self.redo.pop() else {
            return Ok(false);
        };
        let inverse = self.apply(&action)?;
        self.undo.push(inverse);
        Ok(true)
    }

    // ----- queries -----------------------------------------------------------------------------

    /// Every block of a page, flattened in render order with its depth.
    pub fn page_blocks(&self, page_id: i64) -> Result<Vec<BlockRow>> {
        blocks_of_page(&self.conn, page_id, false)
    }

    /// Every block of a page, including descendants of folded blocks. Agent context must see what a
    /// folded view hides: a project's history is not gone because the user folded it.
    pub fn page_blocks_all(&self, page_id: i64) -> Result<Vec<BlockRow>> {
        blocks_of_page(&self.conn, page_id, true)
    }

    /// One journal day, created or not.
    pub fn day(&self, date: &str) -> Result<JournalDay> {
        let mode = self.day_mode(date)?;
        match self.journal_page(date)? {
            Some(page) => Ok(JournalDay {
                journal_date: date.to_string(),
                page_id: Some(page.id),
                blocks: self.page_blocks(page.id)?,
                mode,
            }),
            None => Ok(JournalDay {
                journal_date: date.to_string(),
                page_id: None,
                blocks: Vec::new(),
                mode,
            }),
        }
    }

    /// `count` dates ending at `date`, newest first — the chunk the journal column loads.
    pub fn journal_days_ending_at(&self, date: &str, count: u32) -> Result<Vec<String>> {
        let end = ensure_date(date)?;
        Ok((0..count)
            .map_while(|back| end.checked_sub_days(Days::new(back as u64)))
            .map(|day| day.format("%Y-%m-%d").to_string())
            .collect())
    }

    // ----- internals ---------------------------------------------------------------------------

    fn exec(&mut self, action: Action) -> Result<()> {
        let inverse = self.apply(&action)?;
        self.undo.push(inverse);
        self.redo.clear();
        Ok(())
    }

    fn apply(&mut self, action: &Action) -> Result<Action> {
        let tx = self.conn.transaction()?;
        let inverse = apply_action(&tx, action)?;
        tx.commit()?;
        Ok(inverse)
    }

    fn next_block_id(&self) -> Result<i64> {
        next_block_id_on(&self.conn)
    }

    fn next_sibling_key(
        &self,
        page_id: i64,
        parent_id: Option<i64>,
        current: &str,
    ) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT order_key FROM block
                 WHERE page_id = ?1 AND parent_id IS ?2 AND order_key > ?3
                 ORDER BY order_key LIMIT 1",
                params![page_id, parent_id, current],
                |row| row.get(0),
            )
            .optional()?)
    }
}

fn read_ai_run_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<RunLogRow> {
    let outcome: String = row.get(6)?;
    let complete: Option<i64> = row.get(8)?;
    Ok(RunLogRow {
        id: row.get(0)?,
        feature: row.get(1)?,
        period: row.get(2)?,
        schedule_period: row.get(3)?,
        subject_id: row.get(4)?,
        started_at: row.get(5)?,
        outcome: RunOutcome::parse(&outcome).unwrap_or(RunOutcome::Failure),
        billed: row.get::<_, i64>(7)? != 0,
        complete: complete.map(|value| value != 0),
        sentence: row.get(9)?,
        dropped: row.get::<_, i64>(10)?.max(0) as usize,
        capped_output: row.get::<_, i64>(11)?.max(0) as usize,
        truncated_input_blocks: row.get::<_, i64>(12)?.max(0) as usize,
        truncated_input_days: row.get::<_, i64>(13)?.max(0) as usize,
        source_hash: row.get(14)?,
        output_hash: row.get(15)?,
        accepted_at: row.get(16)?,
    })
}

#[expect(
    clippy::disallowed_methods,
    reason = "fallback timestamp when a stored timestamp is malformed"
)]
fn add_days_rfc3339(base: &str, days: i64) -> String {
    let parsed = chrono::DateTime::parse_from_rfc3339(base)
        .map(|stamp| stamp.with_timezone(&Utc))
        .unwrap_or_else(|_| Utc::now());
    (parsed + chrono::Duration::days(days)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

fn next_page_id_on(conn: &Connection) -> Result<i64> {
    Ok(
        conn.query_row("SELECT IFNULL(MAX(id), 0) + 1 FROM page", [], |row| {
            row.get(0)
        })?,
    )
}

fn insert_created_page_on(
    conn: &Connection,
    record: &PageRecord,
    inverses: &mut Vec<Action>,
) -> Result<()> {
    inverses.push(apply_action(
        conn,
        &Action::CreatePage {
            page: record.clone(),
        },
    )?);
    Ok(())
}

fn create_named_page_on(conn: &Connection, name: &str, inverses: &mut Vec<Action>) -> Result<i64> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(Error::BadPageName);
    }
    if is_date_name(trimmed) {
        return Err(Error::BadPageName);
    }
    let key = page_key(trimmed);
    if conn
        .query_row("SELECT id FROM page WHERE name_key = ?1", [&key], |row| {
            row.get::<_, i64>(0)
        })
        .optional()?
        .is_some()
    {
        return Err(Error::PageExists(trimmed.to_string()));
    }
    let id = next_page_id_on(conn)?;
    let now = now();
    let record = PageRecord {
        id,
        name: trimmed.to_string(),
        name_key: key,
        kind: PageKind::Page,
        journal_date: None,
        favourite: false,
        visit_order: None,
        created_at: now.clone(),
        updated_at: now,
    };
    insert_created_page_on(conn, &record, inverses)?;
    Ok(id)
}

fn ensure_composite_named_page(
    conn: &Connection,
    name: &str,
    inverses: &mut Vec<Action>,
) -> Result<(i64, bool)> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(Error::BadPageName);
    }
    if is_date_name(trimmed) {
        return ensure_composite_journal_page(conn, trimmed, inverses);
    }
    let key = page_key(trimmed);
    if let Some(id) = conn
        .query_row("SELECT id FROM page WHERE name_key = ?1", [&key], |row| {
            row.get::<_, i64>(0)
        })
        .optional()?
    {
        return Ok((id, false));
    }
    let id = next_page_id_on(conn)?;
    let now = now();
    let record = PageRecord {
        id,
        name: trimmed.to_string(),
        name_key: key,
        kind: PageKind::Page,
        journal_date: None,
        favourite: false,
        visit_order: None,
        created_at: now.clone(),
        updated_at: now,
    };
    insert_created_page_on(conn, &record, inverses)?;
    Ok((id, true))
}

fn ensure_composite_journal_page(
    conn: &Connection,
    date: &str,
    inverses: &mut Vec<Action>,
) -> Result<(i64, bool)> {
    ensure_date(date)?;
    if let Some(id) = conn
        .query_row(
            "SELECT id FROM page WHERE journal_date = ?1",
            [date],
            |row| row.get::<_, i64>(0),
        )
        .optional()?
    {
        return Ok((id, false));
    }
    let id = next_page_id_on(conn)?;
    let now = now();
    let record = PageRecord {
        id,
        name: date.to_string(),
        name_key: date.to_string(),
        kind: PageKind::Journal,
        journal_date: Some(date.to_string()),
        favourite: false,
        visit_order: None,
        created_at: now.clone(),
        updated_at: now,
    };
    insert_created_page_on(conn, &record, inverses)?;
    Ok((id, true))
}

fn next_sibling_key_on(
    conn: &Connection,
    page_id: i64,
    parent_id: Option<i64>,
    current: &str,
) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT order_key FROM block
             WHERE page_id = ?1 AND parent_id IS ?2 AND order_key > ?3
             ORDER BY order_key LIMIT 1",
            params![page_id, parent_id, current],
            |row| row.get(0),
        )
        .optional()?)
}

fn next_block_id_on(conn: &Connection) -> Result<i64> {
    Ok(
        conn.query_row("SELECT IFNULL(MAX(id), 0) + 1 FROM block", [], |row| {
            row.get(0)
        })?,
    )
}

fn last_top_key(conn: &Connection, page_id: i64) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT order_key FROM block
             WHERE page_id = ?1 AND parent_id IS NULL
             ORDER BY order_key DESC LIMIT 1",
            [page_id],
            |row| row.get(0),
        )
        .optional()?)
}

fn last_child_key(conn: &Connection, parent_id: i64) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT order_key FROM block WHERE parent_id = ?1 ORDER BY order_key DESC LIMIT 1",
            [parent_id],
            |row| row.get(0),
        )
        .optional()?)
}

fn top_level_blocks(conn: &Connection, page_id: Option<i64>) -> Result<Vec<i64>> {
    let mut out = Vec::new();
    match page_id {
        Some(page_id) => {
            let mut stmt = conn.prepare(
                "SELECT id FROM block WHERE page_id = ?1 AND parent_id IS NULL ORDER BY order_key",
            )?;
            let rows = stmt.query_map([page_id], |row| row.get(0))?;
            for row in rows {
                out.push(row?);
            }
        }
        None => {
            let mut stmt = conn.prepare(
                "SELECT id FROM block WHERE parent_id IS NULL ORDER BY page_id, order_key",
            )?;
            let rows = stmt.query_map([], |row| row.get(0))?;
            for row in rows {
                out.push(row?);
            }
        }
    }
    Ok(out)
}

/// The identity a page name resolves to: trimmed, lowercased.
fn page_key(name: &str) -> String {
    name.trim().to_lowercase()
}

/// Whether a name is a strict `YYYY-MM-DD` and therefore a journal day, not a page.
pub fn is_date_name(name: &str) -> bool {
    ensure_date(name).is_ok()
}

/// Whether a page name can be written as a `#tag`: one token, no `#` and no brackets.
fn tag_representable(name: &str) -> bool {
    !name.is_empty()
        && !name
            .chars()
            .any(|character| character.is_whitespace() || matches!(character, '#' | '[' | ']'))
}

/// Rewrite the links and tags that resolve to `old_key`, or return `None` when the block names it in no
/// explicit way. Ranges come from the one markdown scanner, so code is already excluded.
fn rewrite_page_links(content: &str, old_key: &str, new_name: &str) -> Option<String> {
    let scan = markdown::scan(content);
    let matches: Vec<&markdown::LinkRef> = scan
        .links
        .iter()
        .filter(|link| {
            matches!(link.kind, LinkKind::Page | LinkKind::Tag) && page_key(&link.target) == old_key
        })
        .collect();
    if matches.is_empty() {
        return None;
    }

    let mut rewritten = content.to_string();
    for link in matches.into_iter().rev() {
        let replacement = match link.kind {
            LinkKind::Page => format!("[[{new_name}]]"),
            LinkKind::Tag if tag_representable(new_name) => format!("#{new_name}"),
            LinkKind::Tag => format!("[[{new_name}]]"),
            LinkKind::Url => continue,
        };
        rewritten.replace_range(link.start..link.end, &replacement);
    }
    Some(rewritten)
}

fn page_record(conn: &Connection, page_id: i64) -> Result<PageRecord> {
    conn.query_row(
        "SELECT id, name, name_key, kind, journal_date, favourite, visit_order, created_at, updated_at
         FROM page WHERE id = ?1",
        [page_id],
        |row| {
            Ok(PageRecord {
                id: row.get(0)?,
                name: row.get(1)?,
                name_key: row.get(2)?,
                kind: PageKind::parse(&row.get::<_, String>(3)?),
                journal_date: row.get(4)?,
                favourite: row.get(5)?,
                visit_order: row.get(6)?,
                created_at: row.get(7)?,
                updated_at: row.get(8)?,
            })
        },
    )
    .optional()?
    .ok_or(Error::NotFound(page_id))
}

fn page_block_records(conn: &Connection, page_id: i64) -> Result<Vec<BlockRecord>> {
    let mut stmt = conn.prepare(
        "SELECT id, page_id, parent_id, order_key, content, marker, scheduled_date, collapsed,
                created_at, updated_at
         FROM block WHERE page_id = ?1 ORDER BY id",
    )?;
    let rows = stmt.query_map([page_id], |row| {
        Ok(BlockRecord {
            id: row.get(0)?,
            page_id: row.get(1)?,
            parent_id: row.get(2)?,
            order_key: row.get(3)?,
            content: row.get(4)?,
            marker: row
                .get::<_, Option<String>>(5)?
                .as_deref()
                .and_then(Marker::parse),
            scheduled_date: row.get(6)?,
            collapsed: row.get(7)?,
            created_at: row.get(8)?,
            updated_at: row.get(9)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

fn ensure_page_on(conn: &Connection, name: &str) -> Result<i64> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(Error::BadPageName);
    }
    let key = page_key(trimmed);

    // An existing row wins, whatever its kind: a page that was already named like a date keeps its
    // blocks, and no link is silently re-pointed at a different page.
    if let Some(id) = conn
        .query_row("SELECT id FROM page WHERE name_key = ?1", [&key], |row| {
            row.get::<_, i64>(0)
        })
        .optional()?
    {
        return Ok(id);
    }

    // A date is a name for a journal day: `[[2025-11-02]]` means that day, not a page beside the
    // calendar that merely looks like it. One rule here, and links, `open_page` and the placeholder's
    // materialise path all land on the real day.
    if ensure_date(trimmed).is_ok() {
        return ensure_journal_page_on(conn, trimmed);
    }

    let now = now();
    conn.execute(
        "INSERT INTO page (name, name_key, kind, journal_date, created_at, updated_at)
         VALUES (?1, ?2, 'page', NULL, ?3, ?3)",
        params![trimmed, key, now],
    )?;
    Ok(conn.last_insert_rowid())
}

fn ensure_journal_page_on(conn: &Connection, date: &str) -> Result<i64> {
    ensure_date(date)?;
    if let Some(id) = conn
        .query_row(
            "SELECT id FROM page WHERE journal_date = ?1",
            [date],
            |row| row.get::<_, i64>(0),
        )
        .optional()?
    {
        return Ok(id);
    }
    let now = now();
    conn.execute(
        "INSERT INTO page (name, name_key, kind, journal_date, created_at, updated_at)
         VALUES (?1, ?1, 'journal', ?1, ?2, ?2)",
        params![date, now],
    )?;
    Ok(conn.last_insert_rowid())
}

/// Rebuild a block's derived rows from its text: its links, its images, and its searchable
/// projection. Called on every write, inside the same transaction, so the derived state can never
/// lag the text it came from. The projection write is what the FTS triggers follow.
fn reindex(conn: &Connection, block_id: i64) -> Result<()> {
    let content: Option<String> = conn
        .query_row(
            "SELECT content FROM block WHERE id = ?1",
            [block_id],
            |row| row.get(0),
        )
        .optional()?;
    let Some(content) = content else {
        return Ok(());
    };

    conn.execute(
        "UPDATE block SET search_text = ?2 WHERE id = ?1",
        params![block_id, markdown::searchable_text(&content)],
    )?;

    conn.execute("DELETE FROM block_link WHERE block_id = ?1", [block_id])?;
    for link in extract_links(&content) {
        let page_id = ensure_page_on(conn, &link.target)?;
        conn.execute(
            "INSERT OR IGNORE INTO block_link (block_id, page_id, kind) VALUES (?1, ?2, ?3)",
            params![block_id, page_id, link.kind],
        )?;
    }

    // Only references whose bytes are stored get a row: the foreign key says so, and a dangling
    // reference is a note about a missing image, not a relation.
    conn.execute("DELETE FROM block_asset WHERE block_id = ?1", [block_id])?;
    for image in markdown::scan(&content).images {
        if let markdown::ImageTarget::Asset(hash) = image.target {
            conn.execute(
                "INSERT OR IGNORE INTO block_asset (block_id, hash)
                 SELECT ?1, ?2 WHERE EXISTS (SELECT 1 FROM asset WHERE hash = ?2)",
                params![block_id, hash],
            )?;
        }
    }
    Ok(())
}

/// Validate every image before anything is written, so a refusal among them changes nothing.
fn validate_images<'a>(
    images: &[(&'a [u8], &'a str)],
) -> Result<Vec<(asset::ImageInfo, &'a [u8], &'a str)>> {
    let mut validated = Vec::with_capacity(images.len());
    for (bytes, alt) in images {
        validated.push((asset::validate_image(bytes)?, *bytes, *alt));
    }
    Ok(validated)
}

/// `content` with one reference per validated image inserted at `caret`, in order.
fn insert_references(
    content: &str,
    caret: usize,
    validated: &[(asset::ImageInfo, &[u8], &str)],
) -> Result<String> {
    if caret > content.len() || !content.is_char_boundary(caret) {
        return Err(Error::BadOffset(caret));
    }
    let mut references = String::new();
    for (info, _, alt) in validated {
        references.push_str(&format!(
            "![{}](asset:{})",
            markdown::sanitise_alt(alt),
            info.hash
        ));
    }
    let mut content = content.to_string();
    content.insert_str(caret, &references);
    Ok(content)
}

/// Store validated image bytes under their hash, reusing the row when the same bytes are already
/// there. The caller owns the transaction.
pub(crate) fn insert_asset_on(
    conn: &Connection,
    info: &asset::ImageInfo,
    bytes: &[u8],
) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO asset (hash, mime, width, height, bytes, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![info.hash, info.mime, info.width, info.height, bytes, now()],
    )?;
    Ok(())
}

fn read_block_row(row: &rusqlite::Row<'_>, offset: usize) -> rusqlite::Result<BlockRow> {
    Ok(BlockRow {
        id: row.get(offset)?,
        parent_id: row.get(offset + 1)?,
        depth: 0,
        order_key: row.get(offset + 2)?,
        content: row.get(offset + 3)?,
        marker: row
            .get::<_, Option<String>>(offset + 4)?
            .as_deref()
            .and_then(Marker::parse),
        scheduled_date: row.get(offset + 5)?,
        collapsed: row.get(offset + 6)?,
        child_count: 0,
    })
}

fn check_connection(conn: &Connection) -> Result<()> {
    let result: String = conn.query_row("PRAGMA quick_check", [], |row| row.get(0))?;
    if result.eq_ignore_ascii_case("ok") {
        Ok(())
    } else {
        Err(Error::Backup(result))
    }
}

/// Copy an existing graph before a schema step touches it. A fresh file has nothing to copy.
fn copy_before_migration(conn: &Connection, backup_dir: &Path) -> Result<Option<PathBuf>> {
    let version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version < 1 || version >= SCHEMA_VERSION {
        return Ok(None);
    }

    std::fs::create_dir_all(backup_dir).map_err(|error| Error::Backup(error.to_string()))?;
    let stamp = Local::now().format("%Y-%m-%dT%H%M%S").to_string();
    let name = format!(
        "pre-migration-v{version}-to-v{SCHEMA_VERSION}-{stamp}-{}.db",
        std::process::id()
    );
    let path = backup_dir.join(name);
    conn.execute("VACUUM INTO ?1", params![path.to_string_lossy()])
        .map_err(|error| Error::Backup(error.to_string()))?;
    Ok(Some(path))
}

fn migrate(conn: &Connection) -> Result<()> {
    let mut version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version > SCHEMA_VERSION {
        // A newer build wrote this file. Refuse rather than open it and damage it.
        return Err(Error::SchemaTooNew {
            found: version,
            supported: SCHEMA_VERSION,
        });
    }

    // Each step and the version it claims commit together. A failure leaves the file at the last
    // version that fully applied, so a retry never meets a half-created schema and an ALTER it has
    // already run.
    for (target, sql) in [
        (1, SCHEMA),
        (2, SCHEMA_V2),
        (3, SCHEMA_V3),
        (4, SCHEMA_V4),
        (5, SCHEMA_V5),
        (6, SCHEMA_V6),
        (7, SCHEMA_V7),
        (8, SCHEMA_V8),
        (9, SCHEMA_V9),
        (10, SCHEMA_V10),
    ] {
        if version < target {
            let step = conn.unchecked_transaction()?;
            step.execute_batch(sql)?;
            if target == 9 {
                backfill_search_text(&step)?;
            }
            step.pragma_update(None, "user_version", target)?;
            step.commit()?;
            version = target;
        }
    }
    Ok(())
}

/// The Rust half of the v9 step: every existing block gets its searchable projection and its image
/// rows from the scanner, then the index is rebuilt over the projection. Runs inside the step's
/// transaction, so a failure leaves the file at v8.
fn backfill_search_text(conn: &Connection) -> Result<()> {
    let blocks: Vec<(i64, String)> = {
        let mut stmt = conn.prepare("SELECT id, content FROM block")?;
        let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    for (block_id, content) in &blocks {
        conn.execute(
            "UPDATE block SET search_text = ?2 WHERE id = ?1",
            params![block_id, markdown::searchable_text(content)],
        )?;
        for image in markdown::scan(content).images {
            if let markdown::ImageTarget::Asset(hash) = image.target {
                conn.execute(
                    "INSERT OR IGNORE INTO block_asset (block_id, hash)
                     SELECT ?1, ?2 WHERE EXISTS (SELECT 1 FROM asset WHERE hash = ?2)",
                    params![block_id, hash],
                )?;
            }
        }
    }
    conn.execute_batch("INSERT INTO block_fts (block_fts) VALUES ('rebuild');")?;
    Ok(())
}

fn apply_action(conn: &Connection, action: &Action) -> Result<Action> {
    match action {
        Action::CreatePage { page } => {
            conn.execute(
                "INSERT INTO page
                   (id, name, name_key, kind, journal_date, favourite, visit_order, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    page.id,
                    page.name,
                    page.name_key,
                    match page.kind {
                        PageKind::Journal => "journal",
                        PageKind::Page => "page",
                    },
                    page.journal_date,
                    page.favourite,
                    page.visit_order,
                    page.created_at,
                    page.updated_at
                ],
            )?;
            Ok(Action::DeletePage {
                page: page.clone(),
                blocks: Vec::new(),
                capture: BoardCapture::default(),
            })
        }
        Action::SetContent { block_id, content } => {
            let old: String = conn
                .query_row(
                    "SELECT content FROM block WHERE id = ?1",
                    [block_id],
                    |row| row.get(0),
                )
                .optional()?
                .ok_or(Error::NotFound(*block_id))?;
            conn.execute(
                "UPDATE block SET content = ?2, updated_at = ?3 WHERE id = ?1",
                params![block_id, content, now()],
            )?;
            reindex(conn, *block_id)?;
            Ok(Action::SetContent {
                block_id: *block_id,
                content: old,
            })
        }
        Action::Insert { record } => {
            if read_board(conn, record.page_id)?.is_some() {
                let page_name: String = conn
                    .query_row(
                        "SELECT name FROM page WHERE id = ?1",
                        [record.page_id],
                        |row| row.get(0),
                    )
                    .optional()?
                    .ok_or(Error::NotFound(record.page_id))?;
                return Err(Error::BlockOnBoard(format!("the page «{page_name}»")));
            }
            insert_row(conn, record)?;
            reindex(conn, record.id)?;
            Ok(Action::Delete {
                block_id: record.id,
            })
        }
        Action::Delete { block_id } => {
            let records = subtree(conn, *block_id)?;
            // A card on another board is a reference: nothing is copied out. The document keeps the
            // block id, and the card reads as missing while the block is gone.
            let capture = BoardCapture::default();
            conn.execute("DELETE FROM block WHERE id = ?1", [block_id])?;
            Ok(Action::InsertSubtree { records, capture })
        }
        Action::InsertSubtree { records, capture } => {
            for record in records {
                insert_row(conn, record)?;
                reindex(conn, record.id)?;
            }
            restore_capture(conn, capture)?;
            records
                .first()
                .map(|first| Action::Delete { block_id: first.id })
                .ok_or(Error::NotFound(0))
        }
        Action::SetPosition {
            block_id,
            page_id,
            parent_id,
            order_key,
        } => {
            let (old_page, old_parent, old_key): (i64, Option<i64>, String) = conn
                .query_row(
                    "SELECT page_id, parent_id, order_key FROM block WHERE id = ?1",
                    [block_id],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .optional()?
                .ok_or(Error::NotFound(*block_id))?;
            conn.execute(
                "UPDATE block
                 SET page_id = ?2, parent_id = ?3, order_key = ?4, updated_at = ?5
                 WHERE id = ?1",
                params![block_id, page_id, parent_id, order_key, now()],
            )?;
            Ok(Action::SetPosition {
                block_id: *block_id,
                page_id: old_page,
                parent_id: old_parent,
                order_key: old_key,
            })
        }
        Action::SetMarker { block_id, marker } => {
            let old: Option<String> = conn
                .query_row(
                    "SELECT marker FROM block WHERE id = ?1",
                    [block_id],
                    |row| row.get(0),
                )
                .optional()?
                .ok_or(Error::NotFound(*block_id))?;
            conn.execute(
                "UPDATE block SET marker = ?2, updated_at = ?3 WHERE id = ?1",
                params![block_id, marker.map(Marker::as_str), now()],
            )?;
            Ok(Action::SetMarker {
                block_id: *block_id,
                marker: old.as_deref().and_then(Marker::parse),
            })
        }
        Action::SetScheduled { block_id, date } => {
            let old: Option<String> = conn
                .query_row(
                    "SELECT scheduled_date FROM block WHERE id = ?1",
                    [block_id],
                    |row| row.get(0),
                )
                .optional()?
                .ok_or(Error::NotFound(*block_id))?;
            conn.execute(
                "UPDATE block SET scheduled_date = ?2, updated_at = ?3 WHERE id = ?1",
                params![block_id, date, now()],
            )?;
            Ok(Action::SetScheduled {
                block_id: *block_id,
                date: old,
            })
        }
        Action::SetDayMode { date, mode } => {
            let old: Option<Option<String>> = conn
                .query_row(
                    "SELECT mode FROM journal_day WHERE date = ?1",
                    [date],
                    |row| row.get(0),
                )
                .optional()?;
            let old_mode = old.flatten().and_then(|text| DayMode::parse(&text));
            match mode {
                Some(mode) => {
                    conn.execute(
                        "INSERT INTO journal_day (date, mode) VALUES (?1, ?2)
                         ON CONFLICT (date) DO UPDATE SET mode = excluded.mode",
                        params![date, mode.as_str()],
                    )?;
                }
                None => {
                    conn.execute("DELETE FROM journal_day WHERE date = ?1", [date])?;
                }
            }
            Ok(Action::SetDayMode {
                date: date.clone(),
                mode: old_mode,
            })
        }
        Action::RenamePage {
            page_id,
            from_name,
            from_key,
            to_name,
            to_key,
            changes,
        } => {
            let mut old_contents = Vec::with_capacity(changes.len());
            for (block_id, _) in changes {
                let old: String = conn
                    .query_row(
                        "SELECT content FROM block WHERE id = ?1",
                        [block_id],
                        |row| row.get(0),
                    )
                    .optional()?
                    .ok_or(Error::NotFound(*block_id))?;
                old_contents.push((*block_id, old));
            }

            // The page row changes first so the reindex below finds the renamed page instead of
            // creating a second one for the new name.
            let changed = conn.execute(
                "UPDATE page SET name = ?2, name_key = ?3, updated_at = ?4 WHERE id = ?1",
                params![page_id, to_name, to_key, now()],
            )?;
            if changed == 0 {
                return Err(Error::NotFound(*page_id));
            }
            for (block_id, content) in changes {
                conn.execute(
                    "UPDATE block SET content = ?2, updated_at = ?3 WHERE id = ?1",
                    params![block_id, content, now()],
                )?;
                reindex(conn, *block_id)?;
            }

            Ok(Action::RenamePage {
                page_id: *page_id,
                from_name: to_name.clone(),
                from_key: to_key.clone(),
                to_name: from_name.clone(),
                to_key: from_key.clone(),
                changes: old_contents,
            })
        }
        Action::SetBoard {
            page_id,
            before,
            after,
        } => {
            match after {
                Some(document) => {
                    let now = now();
                    if read_board(conn, *page_id)?.is_some() {
                        conn.execute(
                            "UPDATE board SET document = ?2, updated_at = ?3 WHERE page_id = ?1",
                            params![page_id, document, now],
                        )?;
                    } else {
                        insert_board(
                            conn,
                            &Board {
                                page_id: *page_id,
                                document: document.clone(),
                                background: "grid".to_string(),
                                created_at: now.clone(),
                                updated_at: now,
                            },
                        )?;
                    }
                }
                None => {
                    conn.execute("DELETE FROM board WHERE page_id = ?1", [page_id])?;
                }
            }
            Ok(Action::SetBoard {
                page_id: *page_id,
                before: after.clone(),
                after: before.clone(),
            })
        }
        Action::DeletePage {
            page,
            blocks,
            capture,
        } => {
            conn.execute("DELETE FROM page WHERE id = ?1", [page.id])?;
            Ok(Action::RestorePage {
                page: page.clone(),
                blocks: blocks.clone(),
                capture: capture.clone(),
            })
        }
        Action::RestorePage {
            page,
            blocks,
            capture,
        } => {
            conn.execute(
                "INSERT INTO page
                   (id, name, name_key, kind, journal_date, favourite, visit_order, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    page.id,
                    page.name,
                    page.name_key,
                    match page.kind {
                        PageKind::Journal => "journal",
                        PageKind::Page => "page",
                    },
                    page.journal_date,
                    page.favourite,
                    page.visit_order,
                    page.created_at,
                    page.updated_at
                ],
            )?;
            let mut ordered = blocks.clone();
            ordered.sort_by_key(|block| block.id);
            for record in &ordered {
                insert_row(conn, record)?;
                reindex(conn, record.id)?;
            }
            restore_capture(conn, capture)?;
            Ok(Action::DeletePage {
                page: page.clone(),
                blocks: blocks.clone(),
                capture: capture.clone(),
            })
        }
        Action::Composite(actions) => {
            let mut inverses = Vec::with_capacity(actions.len());
            for action in actions {
                inverses.push(apply_action(conn, action)?);
            }
            inverses.reverse();
            Ok(Action::Composite(inverses))
        }
    }
}

fn insert_row(conn: &Connection, record: &BlockRecord) -> Result<()> {
    conn.execute(
        "INSERT INTO block
           (id, page_id, parent_id, order_key, content, search_text, marker, scheduled_date,
            collapsed, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            record.id,
            record.page_id,
            record.parent_id,
            record.order_key,
            record.content,
            markdown::searchable_text(&record.content),
            record.marker.map(Marker::as_str),
            record.scheduled_date,
            record.collapsed,
            record.created_at,
            record.updated_at,
        ],
    )?;
    Ok(())
}

fn read_board(conn: &Connection, page_id: i64) -> Result<Option<Board>> {
    Ok(conn
        .query_row(
            "SELECT page_id, document, background, created_at, updated_at
             FROM board WHERE page_id = ?1",
            [page_id],
            |row| {
                Ok(Board {
                    page_id: row.get(0)?,
                    document: row.get(1)?,
                    background: row.get(2)?,
                    created_at: row.get(3)?,
                    updated_at: row.get(4)?,
                })
            },
        )
        .optional()?)
}

fn insert_board(conn: &Connection, board: &Board) -> Result<()> {
    conn.execute(
        "INSERT INTO board (page_id, document, background, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            board.page_id,
            board.document,
            board.background,
            board.created_at,
            board.updated_at
        ],
    )?;
    Ok(())
}

fn card_block(
    conn: &Connection,
    block_id: i64,
    ink: &markdown::Ink<'_>,
) -> Result<Option<CardBlock>> {
    Ok(conn
        .query_row(
            "SELECT b.content, b.marker, b.scheduled_date, p.name, p.journal_date
             FROM block b JOIN page p ON p.id = b.page_id WHERE b.id = ?1",
            [block_id],
            |row| {
                let content: String = row.get(0)?;
                Ok(CardBlock {
                    block_id,
                    html: board::card_html(&content, ink),
                    content,
                    marker: row
                        .get::<_, Option<String>>(1)?
                        .as_deref()
                        .and_then(Marker::parse),
                    scheduled_date: row.get(2)?,
                    page_name: row.get(3)?,
                    journal_date: row.get(4)?,
                })
            },
        )
        .optional()?)
}

fn capture_page(conn: &Connection, page_id: i64, _blocks: &[BlockRecord]) -> Result<BoardCapture> {
    Ok(BoardCapture {
        board: read_board(conn, page_id)?,
    })
}

fn restore_capture(conn: &Connection, capture: &BoardCapture) -> Result<()> {
    if let Some(board) = &capture.board {
        insert_board(conn, board)?;
    }
    Ok(())
}

fn block_record(conn: &Connection, id: i64) -> Result<BlockRecord> {
    conn.query_row(
        "SELECT id, page_id, parent_id, order_key, content, marker, scheduled_date, collapsed,
                created_at, updated_at
         FROM block WHERE id = ?1",
        [id],
        |row| {
            Ok(BlockRecord {
                id: row.get(0)?,
                page_id: row.get(1)?,
                parent_id: row.get(2)?,
                order_key: row.get(3)?,
                content: row.get(4)?,
                marker: row
                    .get::<_, Option<String>>(5)?
                    .as_deref()
                    .and_then(Marker::parse),
                scheduled_date: row.get(6)?,
                collapsed: row.get(7)?,
                created_at: row.get(8)?,
                updated_at: row.get(9)?,
            })
        },
    )
    .optional()?
    .ok_or(Error::NotFound(id))
}

/// A block and its descendants, parents before children so they can be re-inserted in order.
fn subtree(conn: &Connection, root: i64) -> Result<Vec<BlockRecord>> {
    let mut out = Vec::new();
    let mut pending = vec![root];
    while let Some(id) = pending.pop() {
        out.push(block_record(conn, id)?);
        let mut stmt =
            conn.prepare("SELECT id FROM block WHERE parent_id = ?1 ORDER BY order_key DESC")?;
        let children = stmt
            .query_map([id], |row| row.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        pending.extend(children);
    }
    Ok(out)
}

/// Every block inside a generated root or generated section subtree on any page. A generated section
/// is its heading block plus descendants only; the next top-level sibling stays human content.
fn generated_block_ids_on(conn: &Connection) -> Result<HashSet<i64>> {
    let mut stmt = conn.prepare("SELECT id, parent_id, content FROM block")?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, Option<i64>>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut children: HashMap<i64, Vec<i64>> = HashMap::new();
    let mut roots: Vec<i64> = Vec::new();
    for (id, parent_id, content) in rows {
        match parent_id {
            Some(parent) => children.entry(parent).or_default().push(id),
            None => {
                if project::is_generated_block_root(&content) {
                    roots.push(id);
                }
            }
        }
    }
    let mut excluded = HashSet::new();
    let mut stack = roots;
    while let Some(id) = stack.pop() {
        if !excluded.insert(id) {
            continue;
        }
        if let Some(descendants) = children.get(&id) {
            stack.extend(descendants.iter().copied());
        }
    }
    Ok(excluded)
}

fn block_ref(block: &BlockRow) -> BlockRef {
    BlockRef {
        id: block.id,
        parent_id: block.parent_id,
        depth: block.depth,
        content: block.content.clone(),
        marker: block.marker,
        scheduled_date: block.scheduled_date.clone(),
    }
}

fn top_root_id(blocks: &[BlockRow], id: i64) -> Option<i64> {
    let mut current = id;
    loop {
        let block = blocks.iter().find(|block| block.id == current)?;
        match block.parent_id {
            Some(parent) => current = parent,
            None => return Some(current),
        }
    }
}

fn ancestors_of(blocks: &[BlockRow], id: i64) -> Vec<BlockRef> {
    let mut out = Vec::new();
    let mut current = blocks
        .iter()
        .find(|block| block.id == id)
        .and_then(|block| block.parent_id);
    while let Some(parent) = current {
        let Some(block) = blocks.iter().find(|block| block.id == parent) else {
            break;
        };
        out.push(block_ref(block));
        current = block.parent_id;
    }
    out.reverse();
    out
}

fn descendants_of(blocks: &[BlockRow], id: i64) -> Vec<BlockRef> {
    let Some(index) = blocks.iter().position(|block| block.id == id) else {
        return Vec::new();
    };
    let depth = blocks[index].depth;
    blocks[index + 1..]
        .iter()
        .take_while(|block| block.depth > depth)
        .map(block_ref)
        .collect()
}

fn direct_children(conn: &Connection, parent_id: i64) -> Result<Vec<(i64, String, String)>> {
    let mut stmt = conn.prepare(
        "SELECT id, content, order_key FROM block WHERE parent_id = ?1 ORDER BY order_key",
    )?;
    Ok(stmt
        .query_map([parent_id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?)
}

fn validate_consolidation_text(request: &ConsolidationRequest, page: &Page) -> Result<()> {
    let mut size = 0usize;
    for item in request
        .brief
        .current_state
        .iter()
        .chain(&request.brief.decisions)
        .chain(&request.brief.open_questions)
    {
        check_consolidation_item(&item.text, &item.sources, page, &mut size)?;
    }
    for entry in &request.timeline_entries {
        ensure_date(&entry.date)?;
        if entry.date.as_str() > request.through.as_str() {
            return Err(Error::InvalidConsolidation(
                "a timeline entry is later than the through date".to_string(),
            ));
        }
        check_consolidation_item(
            &entry.text,
            std::slice::from_ref(&entry.date),
            page,
            &mut size,
        )?;
    }
    for task in &request.tasks_to_create {
        size += task.text.len() + task.source_day.len();
        if size > project::MAX_CONSOLIDATION_TEXT {
            return Err(Error::InvalidConsolidation(
                "the consolidation payload is too large".to_string(),
            ));
        }
        if task.text.trim().is_empty() {
            return Err(Error::InvalidConsolidation(
                "a task cannot be empty".to_string(),
            ));
        }
        ensure_date(&task.source_day)?;
        if task.source_day.as_str() > request.through.as_str() {
            return Err(Error::InvalidConsolidation(
                "a task source is later than the through date".to_string(),
            ));
        }
    }
    Ok(())
}

fn check_consolidation_item(
    text: &str,
    sources: &[String],
    page: &Page,
    size: &mut usize,
) -> Result<()> {
    *size += text.len() + sources.iter().map(String::len).sum::<usize>();
    if *size > project::MAX_CONSOLIDATION_TEXT {
        return Err(Error::InvalidConsolidation(
            "the consolidation payload is too large".to_string(),
        ));
    }
    if text.trim().is_empty() {
        return Err(Error::InvalidConsolidation(
            "a digest item cannot be empty".to_string(),
        ));
    }
    if contains_self_link(text, page) {
        return Err(Error::InvalidConsolidation(
            "the digest cannot link the page it lives on".to_string(),
        ));
    }
    for source in sources {
        ensure_date(source)?;
    }
    Ok(())
}

fn contains_self_link(text: &str, page: &Page) -> bool {
    markdown::scan(text).links.iter().any(|link| {
        matches!(link.kind, LinkKind::Page | LinkKind::Tag)
            && page_key(&link.target) == page.name_key
    })
}

const DIGEST_OUTPUT_HASH_VERSION: &str = "project_digest_output_v1";

fn duplicate_digest_message() -> String {
    "the project page has more than one agent digest section".to_string()
}

fn digest_root_from_blocks(blocks: &[BlockRow]) -> Result<Option<BlockRow>> {
    let roots: Vec<BlockRow> = blocks
        .iter()
        .filter(|block| {
            block.parent_id.is_none() && block.content.trim() == project::DIGEST_HEADING
        })
        .cloned()
        .collect();
    if roots.len() > 1 {
        return Err(Error::InvalidConsolidation(duplicate_digest_message()));
    }
    Ok(roots.into_iter().next())
}

fn descendant_rows(blocks: &[BlockRow], root_id: i64) -> Vec<&BlockRow> {
    let Some(index) = blocks.iter().position(|block| block.id == root_id) else {
        return Vec::new();
    };
    let depth = blocks[index].depth;
    blocks[index + 1..]
        .iter()
        .take_while(|block| block.depth > depth)
        .collect()
}

fn digest_markers_from_blocks(blocks: &[BlockRow], root: &BlockRow) -> Vec<(i64, String)> {
    descendant_rows(blocks, root.id)
        .into_iter()
        .filter(|block| {
            block
                .content
                .trim_start()
                .starts_with(project::LAST_CONSOLIDATED_PREFIX)
        })
        .map(|block| (block.id, block.content.clone()))
        .collect()
}

fn subtree_hash_on(blocks: &[BlockRow], root_id: i64) -> String {
    let Some(index) = blocks.iter().position(|block| block.id == root_id) else {
        return String::new();
    };
    let root_depth = blocks[index].depth;
    let mut out = String::new();
    let push = |out: &mut String, value: &str| {
        out.push_str(&value.len().to_string());
        out.push(':');
        out.push_str(value);
    };
    push(&mut out, DIGEST_OUTPUT_HASH_VERSION);
    for block in &blocks[index..] {
        if block.id != root_id && block.depth <= root_depth {
            break;
        }
        push(&mut out, &(block.depth - root_depth).to_string());
        match block.marker {
            Some(marker) => {
                push(&mut out, "1");
                push(&mut out, marker.label());
            }
            None => push(&mut out, "0"),
        }
        match block.scheduled_date.as_deref() {
            Some(date) => {
                push(&mut out, "1");
                push(&mut out, date);
            }
            None => push(&mut out, "0"),
        }
        push(&mut out, &block.content);
    }
    crate::ai::hash_text(&out)
}

fn check_expected_base(
    expected: Option<&ExpectedBase>,
    current_last: Option<&str>,
    current_hash: Option<&str>,
) -> Result<()> {
    let Some(expected) = expected else {
        return Ok(());
    };
    if expected.last_consolidated.as_deref() != current_last
        || expected.digest_hash.as_deref() != current_hash
    {
        return Err(Error::InvalidConsolidation(
            "the digest changed since the expected base".to_string(),
        ));
    }
    Ok(())
}

fn ensure_digest_root(conn: &Connection, page_id: i64, inverses: &mut Vec<Action>) -> Result<i64> {
    let mut stmt = conn.prepare(
        "SELECT id FROM block
         WHERE page_id = ?1 AND parent_id IS NULL AND trim(content) = ?2
         ORDER BY order_key",
    )?;
    let mut roots = stmt
        .query_map(params![page_id, project::DIGEST_HEADING], |row| {
            row.get::<_, i64>(0)
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if roots.len() > 1 {
        return Err(Error::InvalidConsolidation(
            "the project page has more than one agent digest section".to_string(),
        ));
    }
    if let Some(root) = roots.pop() {
        return Ok(root);
    }

    let first: Option<String> = conn
        .query_row(
            "SELECT order_key FROM block
             WHERE page_id = ?1 AND parent_id IS NULL
             ORDER BY order_key LIMIT 1",
            [page_id],
            |row| row.get(0),
        )
        .optional()?;
    let key = key_between(None, first.as_deref())?;
    insert_block_at(
        conn,
        page_id,
        None,
        &key,
        project::DIGEST_HEADING,
        None,
        None,
        inverses,
    )
}

fn insert_digest_child_at_start(
    conn: &Connection,
    page_id: i64,
    digest_id: i64,
    content: &str,
    inverses: &mut Vec<Action>,
) -> Result<i64> {
    let first = direct_children(conn, digest_id)?
        .first()
        .map(|(_, _, key)| key.clone());
    let key = key_between(None, first.as_deref())?;
    insert_block_at(
        conn,
        page_id,
        Some(digest_id),
        &key,
        content,
        None,
        None,
        inverses,
    )
}

fn insert_digest_child_at_end(
    conn: &Connection,
    page_id: i64,
    digest_id: i64,
    content: &str,
    inverses: &mut Vec<Action>,
) -> Result<i64> {
    let last = direct_children(conn, digest_id)?
        .last()
        .map(|(_, _, key)| key.clone());
    let key = key_between(last.as_deref(), None)?;
    insert_block_at(
        conn,
        page_id,
        Some(digest_id),
        &key,
        content,
        None,
        None,
        inverses,
    )
}

fn insert_block_at(
    conn: &Connection,
    page_id: i64,
    parent_id: Option<i64>,
    order_key: &str,
    content: &str,
    marker: Option<Marker>,
    scheduled_date: Option<String>,
    inverses: &mut Vec<Action>,
) -> Result<i64> {
    let id = next_block_id_on(conn)?;
    let now = now();
    let record = BlockRecord {
        id,
        page_id,
        parent_id,
        order_key: order_key.to_string(),
        content: content.to_string(),
        marker,
        scheduled_date,
        collapsed: false,
        created_at: now.clone(),
        updated_at: now,
    };
    inverses.push(apply_action(conn, &Action::Insert { record })?);
    Ok(id)
}

fn append_child(
    conn: &Connection,
    page_id: i64,
    parent_id: i64,
    content: &str,
    marker: Option<Marker>,
    inverses: &mut Vec<Action>,
) -> Result<i64> {
    let last = last_child_key(conn, parent_id)?;
    let key = key_between(last.as_deref(), None)?;
    insert_block_at(
        conn,
        page_id,
        Some(parent_id),
        &key,
        content,
        marker,
        None,
        inverses,
    )
}

/// Insert one `NewBlock` subtree inside a composite transaction, recording each block id in
/// pre-order and each inverse in the same group.
fn insert_composite_tree(
    conn: &Connection,
    page_id: i64,
    parent_id: Option<i64>,
    order_key: &str,
    node: &NewBlock,
    inverses: &mut Vec<Action>,
    inserted: &mut Vec<i64>,
) -> Result<i64> {
    let id = insert_block_at(
        conn,
        page_id,
        parent_id,
        order_key,
        &node.text,
        node.marker,
        node.scheduled_date.clone(),
        inverses,
    )?;
    inserted.push(id);
    for child in &node.children {
        let last = last_child_key(conn, id)?;
        let key = key_between(last.as_deref(), None)?;
        insert_composite_tree(conn, page_id, Some(id), &key, child, inverses, inserted)?;
    }
    Ok(id)
}

fn insert_tree(
    conn: &Connection,
    page_id: i64,
    parent_id: Option<i64>,
    order_key: &str,
    node: &NewBlock,
    inverses: &mut Vec<Action>,
    inserted: &mut usize,
) -> Result<i64> {
    let id = insert_block_at(
        conn,
        page_id,
        parent_id,
        order_key,
        &node.text,
        node.marker,
        node.scheduled_date.clone(),
        inverses,
    )?;
    *inserted += 1;
    for child in &node.children {
        let last = last_child_key(conn, id)?;
        let key = key_between(last.as_deref(), None)?;
        insert_tree(conn, page_id, Some(id), &key, child, inverses, inserted)?;
    }
    Ok(id)
}

fn validate_tree(roots: &[NewBlock]) -> Result<()> {
    if roots.is_empty() {
        return Err(Error::BadTree("no blocks to write".to_string()));
    }
    let mut total = 0;
    for root in roots {
        validate_node(root, 0, &mut total)?;
    }
    Ok(())
}

fn validate_node(node: &NewBlock, depth: usize, total: &mut usize) -> Result<()> {
    if depth > MAX_DEPTH {
        return Err(Error::BadTree(format!("deeper than {MAX_DEPTH} levels")));
    }
    if node.text.trim().is_empty() {
        return Err(Error::BadTree("a block has no text".to_string()));
    }
    if let Some(date) = &node.scheduled_date
        && !is_date_name(date)
    {
        return Err(Error::BadTree(format!("{date} is not a date")));
    }
    *total += 1;
    if *total > MAX_NODES {
        return Err(Error::BadTree(format!("more than {MAX_NODES} blocks")));
    }
    for child in &node.children {
        validate_node(child, depth + 1, total)?;
    }
    Ok(())
}

fn update_block_content(
    conn: &Connection,
    block_id: i64,
    content: &str,
    inverses: &mut Vec<Action>,
) -> Result<()> {
    let current: String = conn.query_row(
        "SELECT content FROM block WHERE id = ?1",
        [block_id],
        |row| row.get(0),
    )?;
    if current != content {
        inverses.push(apply_action(
            conn,
            &Action::SetContent {
                block_id,
                content: content.to_string(),
            },
        )?);
    }
    Ok(())
}

fn find_or_create_agent_task_root(
    conn: &Connection,
    page_id: i64,
    project_id: i64,
    project_name: &str,
    inverses: &mut Vec<Action>,
) -> Result<i64> {
    let mut stmt = conn.prepare(
        "SELECT b.id
         FROM block b
         JOIN block_link l ON l.block_id = b.id
         WHERE b.page_id = ?1 AND b.parent_id IS NULL
           AND substr(trim(b.content), 1, 7) = ?2 AND l.page_id = ?3
         ORDER BY b.order_key",
    )?;
    let mut roots = stmt
        .query_map(params![page_id, project::AGENT_PREFIX, project_id], |row| {
            row.get::<_, i64>(0)
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if roots.len() > 1 {
        return Err(Error::InvalidConsolidation(
            "the journal day has more than one matching agent task root".to_string(),
        ));
    }
    if let Some(root) = roots.pop() {
        return Ok(root);
    }

    let first: Option<String> = conn
        .query_row(
            "SELECT order_key FROM block
             WHERE page_id = ?1 AND parent_id IS NULL
             ORDER BY order_key LIMIT 1",
            [page_id],
            |row| row.get(0),
        )
        .optional()?;
    let key = key_between(None, first.as_deref())?;
    let content = format!("{} [[{project_name}]] tasks", project::AGENT_PREFIX);
    insert_block_at(conn, page_id, None, &key, &content, None, None, inverses)
}

fn blocks_of_page(
    conn: &Connection,
    page_id: i64,
    include_collapsed: bool,
) -> Result<Vec<BlockRow>> {
    let mut stmt = conn.prepare(
        "SELECT id, parent_id, order_key, content, marker, scheduled_date, collapsed
         FROM block WHERE page_id = ?1 ORDER BY order_key",
    )?;
    let raw = stmt
        .query_map([page_id], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, Option<i64>>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, bool>(6)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<RawBlock>>>()?;

    let mut by_parent: HashMap<Option<i64>, Vec<usize>> = HashMap::new();
    for (index, row) in raw.iter().enumerate() {
        by_parent.entry(row.1).or_default().push(index);
    }

    let mut out = Vec::with_capacity(raw.len());
    push_rows(&raw, &by_parent, None, 0, include_collapsed, &mut out);
    Ok(out)
}

fn push_rows(
    raw: &[RawBlock],
    by_parent: &HashMap<Option<i64>, Vec<usize>>,
    parent: Option<i64>,
    depth: u32,
    include_collapsed: bool,
    out: &mut Vec<BlockRow>,
) {
    let Some(indices) = by_parent.get(&parent) else {
        return;
    };
    for index in indices {
        let row = &raw[*index];
        let child_count = by_parent.get(&Some(row.0)).map_or(0, Vec::len);
        out.push(BlockRow {
            id: row.0,
            parent_id: row.1,
            depth,
            order_key: row.2.clone(),
            content: row.3.clone(),
            marker: row.4.as_deref().and_then(Marker::parse),
            scheduled_date: row.5.clone(),
            collapsed: row.6,
            child_count,
        });
        if include_collapsed || !row.6 {
            push_rows(
                raw,
                by_parent,
                Some(row.0),
                depth + 1,
                include_collapsed,
                out,
            );
        }
    }
}

/// A window of `text` around the first match of `needle`, cut at character boundaries and marked with
/// ellipses where it was cut — with the match's own range inside that window.
///
/// The match is found in the searchable projection (image references replaced by their alt text), the
/// same text the index read, and mapped back to raw offsets: a word from an alt text matches inside
/// the alt, never inside a hash that happens to contain it. The window never cuts a reference in
/// half — one the match sits in is kept whole, one it merely overlaps is left out whole — so a
/// snippet never shows a raw fragment of `](asset:<hash>`.
fn snippet(text: &str, needle: &str) -> (String, Option<(usize, usize)>) {
    const WINDOW: usize = 60;

    let scan = markdown::scan(text);
    let projected = markdown::searchable_text(text);
    let found = projected.to_lowercase().find(needle).map(|at| {
        (
            projection_to_raw(text, &scan, at, false),
            projection_to_raw(text, &scan, at + needle.len(), true),
        )
    });
    let (start, end) = found.unwrap_or((0, 0));

    let mut from = start.saturating_sub(WINDOW / 2);
    while from > 0 && !text.is_char_boundary(from) {
        from -= 1;
    }
    let mut to = (end + WINDOW / 2).min(text.len());
    while to < text.len() && !text.is_char_boundary(to) {
        to += 1;
    }
    for image in &scan.images {
        let overlaps = image.start < end && start < image.end;
        if image.start < from && from < image.end {
            from = if overlaps { image.start } else { image.end };
        }
        if image.start < to && to < image.end {
            to = if overlaps { image.end } else { image.start };
        }
    }

    let mut out = String::new();
    if from > 0 {
        out.push('…');
    }
    let lead = out.len();
    let window = &text[from..to];
    let body = window.trim();
    let trimmed = window.len() - window.trim_start().len();
    let matched =
        found.map(|(start, end)| (lead + start - from - trimmed, lead + end - from - trimmed));
    out.push_str(body);
    if to < text.len() {
        out.push('…');
    }
    (out, matched)
}

/// Where a byte offset in the searchable projection sits in the raw text. The projection is the raw
/// text with each reference replaced by its alt, so it walks as alternating raw gaps and alt texts;
/// a boundary offset belongs to the segment it ends (`is_end`) or the one it starts.
fn projection_to_raw(text: &str, scan: &markdown::Scan, offset: usize, is_end: bool) -> usize {
    // (projection start, projection end, raw start) per segment.
    let mut segments: Vec<(usize, usize, usize)> = Vec::new();
    let mut projected = 0;
    let mut cursor = 0;
    // The projection separates an alt flush against a word or another reference with a
    // space (see `searchable_text`); those separators occupy projection offsets too.
    let mut last_projected: Option<char> = None;
    for image in &scan.images {
        if image.start > cursor {
            segments.push((projected, projected + image.start - cursor, cursor));
            projected += image.start - cursor;
            last_projected = text[cursor..image.start].chars().last();
        }
        if last_projected.is_some_and(|c| !c.is_whitespace()) {
            projected += 1;
            last_projected = Some(' ');
        }
        if !image.alt.is_empty() {
            segments.push((projected, projected + image.alt.len(), image.start + 2));
            projected += image.alt.len();
            last_projected = image.alt.chars().last();
        }
        if text[image.end..]
            .chars()
            .next()
            .is_some_and(|c| !c.is_whitespace())
        {
            projected += 1;
            last_projected = Some(' ');
        }
        cursor = image.end;
    }
    if cursor < text.len() {
        segments.push((projected, projected + text.len() - cursor, cursor));
    }

    for &(from, to, raw) in &segments {
        if offset < to || (is_end && offset == to) {
            return raw + offset.saturating_sub(from);
        }
    }
    text.len()
}

fn read_page(row: &rusqlite::Row<'_>) -> rusqlite::Result<Page> {
    Ok(Page {
        id: row.get(0)?,
        name: row.get(1)?,
        name_key: row.get(2)?,
        kind: PageKind::parse(&row.get::<_, String>(3)?),
        journal_date: row.get(4)?,
    })
}

fn ensure_date(date: &str) -> Result<NaiveDate> {
    let parsed = NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .map_err(|_| Error::BadDate(date.to_string()))?;
    // chrono parses "2026-4-3" happily; a date that does not round-trip is not the date we accept.
    if parsed.format("%Y-%m-%d").to_string() != date {
        return Err(Error::BadDate(date.to_string()));
    }
    Ok(parsed)
}

/// The calendar quarter a date falls in: `Q1` is January–March, `Q4` October–December.
pub fn quarter_of(date: &str) -> Result<(i32, u8)> {
    let parsed = ensure_date(date)?;
    let quarter = ((parsed.month() - 1) / 3 + 1) as u8;
    Ok((parsed.year(), quarter))
}

/// The first calendar day of a quarter. `within` is only named in the error, as at the quarter's end.
fn quarter_start(year: i32, quarter: u8, within: &str) -> Result<NaiveDate> {
    let month = (u32::from(quarter.saturating_sub(1)) * 3) + 1;
    NaiveDate::from_ymd_opt(year, month, 1).ok_or_else(|| Error::BadDate(within.to_string()))
}

/// The last calendar day of a quarter. `within` is only named in the error: a quarter of 1–4 always
/// has a last day, so the fallback is unreachable in practice and says which date asked.
fn quarter_end(year: i32, quarter: u8, within: &str) -> Result<NaiveDate> {
    let (month, last) = match quarter {
        1 => (3, 31),
        2 => (6, 30),
        3 => (9, 30),
        _ => (12, 31),
    };
    NaiveDate::from_ymd_opt(year, month, last).ok_or_else(|| Error::BadDate(within.to_string()))
}

#[expect(clippy::disallowed_methods, reason = "stored timestamps are UTC")]
fn now() -> String {
    Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::{Bullet, ParsedPage};

    #[test]
    fn the_note_size_setting_round_trips_and_stays_in_range() {
        // Scenario: accessibility / Note text scales / The size is remembered
        let mut store = Store::open_in_memory().expect("a store");
        let missing = store.setting("note_size").expect("read the setting");
        assert_eq!(
            crate::note_size_from_setting(missing.as_deref()),
            crate::NOTE_SIZE_DEFAULT,
            "a store that never wrote a size uses the default"
        );

        store
            .set_setting("note_size", "22")
            .expect("write the setting");
        let stored = store.setting("note_size").expect("read it back");
        assert_eq!(stored.as_deref(), Some("22"));
        assert_eq!(crate::note_size_from_setting(stored.as_deref()), 22);

        assert_eq!(
            crate::note_size_from_setting(Some("99")),
            crate::NOTE_SIZE_MAX,
            "a value above the range clamps to the top"
        );
        assert_eq!(
            crate::note_size_from_setting(Some("3")),
            crate::NOTE_SIZE_MIN,
            "a value below the range clamps to the bottom"
        );
        assert_eq!(
            crate::note_size_from_setting(Some("large")),
            crate::NOTE_SIZE_DEFAULT,
            "an unreadable value falls back to the default"
        );
    }

    // Scenario: markdown-portability / Import is one atomic action / A write fails
    #[test]
    fn an_import_that_fails_while_writing_leaves_the_graph_unchanged() {
        let mut store = Store::open_in_memory().expect("a store");
        let page = store.ensure_page("Kept").expect("a page");
        store.insert_block(page, None, "keep me").expect("a block");

        let bad = ParsedPage {
            name: String::new(),
            journal_date: None,
            bullets: vec![Bullet {
                depth: 0,
                marker: None,
                scheduled: None,
                content: "should not land".to_string(),
            }],
            board: false,
            document: None,
            mode: None,
            assets: Vec::new(),
            images_missing: 0,
        };

        assert!(matches!(
            store.import_pages(&[bad], ImportMode::Merge),
            Err(Error::BadPageName)
        ));

        let blocks = store.page_blocks(page).expect("blocks");
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].content, "keep me");
        let total: i64 = store
            .conn
            .query_row("SELECT COUNT(*) FROM block", [], |row| row.get(0))
            .expect("a count");
        assert_eq!(total, 1, "the failed import wrote nothing");
    }
}
