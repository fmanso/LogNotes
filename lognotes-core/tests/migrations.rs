//! Upgrading a graph that was written by an older build.
//!
//! The fixtures are the schemas as they shipped, with a small graph each. The live schema is built by
//! the store; these tests are the only ones that start from something older.

use std::path::{Path, PathBuf};

use lognotes_core::{DayMode, Error, Marker, PageKind, ReferenceKind, Store};
use rusqlite::Connection;

fn temp(name: &str) -> PathBuf {
    let path =
        std::env::temp_dir().join(format!("lognotes-migrations-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).expect("a directory");
    path
}

fn fixture(name: &str) -> &'static str {
    match name {
        "v1" => include_str!("fixtures/v1.sql"),
        "v2" => include_str!("fixtures/v2.sql"),
        "v3" => include_str!("fixtures/v3.sql"),
        "v4" => include_str!("fixtures/v4.sql"),
        "v5" => include_str!("fixtures/v5.sql"),
        "v6" => include_str!("fixtures/v6.sql"),
        "v7" => include_str!("fixtures/v7.sql"),
        "v8" => include_str!("fixtures/v8.sql"),
        other => panic!("unknown fixture {other}"),
    }
}

/// Write a fixture into a fresh database file and return it.
fn fixture_database(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join("lognotes.db");
    let conn = Connection::open(&path).expect("a connection");
    conn.execute_batch(fixture(name)).expect("the fixture");
    conn.close().expect("close");
    path
}

fn version(path: &Path) -> i64 {
    let conn = Connection::open(path).expect("a connection");
    conn.pragma_query_value(None, "user_version", |row| row.get(0))
        .expect("a version")
}

fn page_has_column(path: &Path, column: &str) -> bool {
    let conn = Connection::open(path).expect("a connection");
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('page') WHERE name = ?1",
            [column],
            |row| row.get(0),
        )
        .expect("table info");
    count > 0
}

fn table_exists(path: &Path, table: &str) -> bool {
    let conn = Connection::open(path).expect("a connection");
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [table],
            |row| row.get(0),
        )
        .expect("table count");
    count > 0
}

fn journal_day_has_column(path: &Path, column: &str) -> bool {
    let conn = Connection::open(path).expect("a connection");
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('journal_day') WHERE name = ?1",
            [column],
            |row| row.get(0),
        )
        .expect("table info");
    count > 0
}

#[test]
fn fixtures_open_at_the_version_they_declare() {
    for (name, expected) in [
        ("v1", 1),
        ("v2", 2),
        ("v3", 3),
        ("v4", 4),
        ("v5", 5),
        ("v6", 6),
        ("v7", 7),
        ("v8", 8),
    ] {
        let dir = temp(&format!("fixture-{name}"));
        let path = fixture_database(&dir, name);
        assert_eq!(version(&path), expected, "{name} declares its version");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

// Scenario: note-storage / Schema upgrades are atomic / An older file upgrades
// Scenario: note-storage / Schema v5 stores board documents / Version 3 goes through both steps
// Scenario: note-storage / Schema v6 stores the remote flag / Version 3 and 4 go through every step
#[test]
fn older_graphs_reach_the_current_schema_with_their_data() {
    for name in ["v1", "v2", "v3", "v4", "v5", "v6", "v7", "v8"] {
        let dir = temp(&format!("upgrade-{name}"));
        let path = fixture_database(&dir, name);

        let store = Store::open(&path).expect("an upgrade");
        assert_eq!(version(&path), 10, "{name} reaches the current version");

        let project = store
            .page_by_name("My Project")
            .expect("a lookup")
            .expect("the page");
        assert_eq!(project.kind, PageKind::Page);
        let blocks = store.page_blocks(project.id).expect("blocks");
        assert_eq!(blocks[0].content, "the project home");

        let day = store.day("2026-11-02").expect("the day");
        assert_eq!(day.blocks.len(), 1);
        assert_eq!(day.blocks[0].marker, Some(Marker::Todo));
        assert_eq!(day.blocks[0].scheduled_date.as_deref(), Some("2026-11-05"));

        // The link table and the FTS index both survived (or were rebuilt) and agree with the text.
        let references = store.references(project.id).expect("references");
        assert!(
            references
                .iter()
                .any(|row| row.kind == ReferenceKind::Linked
                    && row.block.content.contains("working on")),
            "{name} kept its link: {references:?}"
        );
        assert!(store.search("working", 0, 10).expect("search").total > 0);

        // The v3 additions are there: a setting can be written, and the page can be starred.
        store.setting("theme").expect("the setting table");
        assert!(
            !store
                .is_favourite(project.id)
                .expect("the favourite column")
        );

        drop(store);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

// Scenario: note-storage / Schema upgrades are atomic / A newer schema
#[test]
fn a_newer_schema_is_refused_and_left_alone() {
    let dir = temp("newer");
    let path = fixture_database(&dir, "v2");
    {
        let conn = Connection::open(&path).expect("a connection");
        conn.pragma_update(None, "user_version", 99)
            .expect("a version");
    }

    match Store::open(&path) {
        Err(Error::SchemaTooNew {
            found: 99,
            supported: 10,
        }) => {}
        Err(other) => panic!("wrong error: {other}"),
        Ok(_) => panic!("a newer schema was opened"),
    }
    assert_eq!(version(&path), 99, "the file was not touched");

    let _ = std::fs::remove_dir_all(&dir);
}

// Scenario: note-storage / Schema upgrades are atomic / A step fails
#[test]
fn a_failed_step_rolls_back_and_the_next_open_retries() {
    let dir = temp("rollback");
    let path = fixture_database(&dir, "v2");
    {
        // The v3 step creates a `setting` table. A legacy one makes that statement fail after the
        // two ALTERs have run; the transaction must take the ALTERs back with it.
        let conn = Connection::open(&path).expect("a connection");
        conn.execute_batch("CREATE TABLE setting (legacy TEXT);")
            .expect("the conflict");
    }

    assert!(Store::open(&path).is_err(), "the v3 step must fail");
    assert_eq!(version(&path), 2, "the version did not advance");
    assert!(
        !page_has_column(&path, "favourite"),
        "the failed ALTERs rolled back"
    );

    {
        let conn = Connection::open(&path).expect("a connection");
        conn.execute_batch("DROP TABLE setting;").expect("drop");
    }

    let store = Store::open(&path).expect("the retry");
    assert_eq!(version(&path), 10);
    let project = store
        .page_by_name("My Project")
        .expect("a lookup")
        .expect("the page");
    assert!(!store.is_favourite(project.id).expect("the column"));

    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_v4_step_rolls_back_and_the_next_open_retries() {
    let dir = temp("rollback-v4");
    let path = fixture_database(&dir, "v3");
    {
        // The v4 step creates a `board` table. A legacy one makes that statement fail after the
        // `node` table has been created; the transaction must take the node table back with it.
        let conn = Connection::open(&path).expect("a connection");
        conn.execute_batch("CREATE TABLE board (legacy TEXT);")
            .expect("the conflict");
    }

    assert!(Store::open(&path).is_err(), "the v4 step must fail");
    assert_eq!(version(&path), 3, "the version did not advance");
    {
        let conn = Connection::open(&path).expect("a connection");
        let node_tables: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'node'",
                [],
                |row| row.get(0),
            )
            .expect("table count");
        assert_eq!(node_tables, 0, "the failed STEP took its tables back");
    }

    {
        let conn = Connection::open(&path).expect("a connection");
        conn.execute_batch("DROP TABLE board;").expect("drop");
    }

    let store = Store::open(&path).expect("the retry");
    assert_eq!(version(&path), 10);
    let project = store
        .page_by_name("My Project")
        .expect("a lookup")
        .expect("the page");
    assert!(!store.is_favourite(project.id).expect("the column"));

    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
}

fn pre_migration_copies(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("pre-migration-") && name.ends_with(".db"))
        })
        .collect()
}

// Scenario: note-storage / An existing database is copied before upgrade / Upgrade makes a copy
#[test]
fn an_upgrade_writes_the_old_graph_before_it_changes_it() {
    let dir = temp("pre-migration");
    let path = fixture_database(&dir, "v2");
    let backups = dir.join("backups");

    let store = Store::open_with_migration_backup(&path, &backups).expect("an upgrade");
    assert_eq!(version(&path), 10);

    let copies = pre_migration_copies(&backups);
    assert_eq!(copies.len(), 1, "one copy: {copies:?}");
    assert_eq!(version(&copies[0]), 2, "the copy is the old version");
    assert_eq!(
        store.migration_copy(),
        Some(copies[0].as_path()),
        "the store knows which copy it made"
    );

    let copy = Store::open(&copies[0]).expect("the copy opens");
    let day = copy.day("2026-11-02").expect("the day");
    assert_eq!(day.blocks[0].content, "working on [[My Project]] #journal");

    drop(copy);
    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
}

// Scenario: note-storage / An existing database is copied before upgrade / Copy cannot be written
#[test]
fn an_unusable_backup_directory_blocks_the_upgrade() {
    let dir = temp("pre-migration-failure");
    let path = fixture_database(&dir, "v2");
    let blocker = dir.join("not-a-directory");
    std::fs::write(&blocker, b"x").expect("the blocker");
    let backups = blocker.join("backups");

    assert!(
        Store::open_with_migration_backup(&path, &backups).is_err(),
        "an upgrade without a copy must not run"
    );
    assert_eq!(version(&path), 2, "the live graph did not move");
    assert!(!page_has_column(&path, "favourite"));

    let _ = std::fs::remove_dir_all(&dir);
}

// Scenario: note-storage / An existing database is copied before upgrade / Fresh database
// Scenario: note-storage / Schema v5 stores board documents / Fresh database
#[test]
fn a_fresh_database_needs_no_pre_migration_copy() {
    let dir = temp("pre-migration-fresh");
    let path = dir.join("lognotes.db");
    let backups = dir.join("backups");

    let store = Store::open_with_migration_backup(&path, &backups).expect("a fresh store");
    assert_eq!(version(&path), 10);
    assert!(
        pre_migration_copies(&backups).is_empty(),
        "a new graph has nothing to copy"
    );

    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
}

// Scenario: note-storage / Schema v5 stores board documents / Version 4 upgrades
#[test]
fn a_v4_board_keeps_its_page_and_opens_with_the_empty_document() {
    let dir = temp("v4-board");
    let path = fixture_database(&dir, "v4");

    let mut store = Store::open(&path).expect("an upgrade");
    assert_eq!(version(&path), 10);
    let page = store
        .page_by_name("Auth flow")
        .expect("a lookup")
        .expect("the board page");
    let board = store
        .board_of_page(page.id)
        .expect("a board")
        .expect("a row");
    assert_eq!(board.document, lognotes_core::EMPTY_DOCUMENT);

    let conn = Connection::open(&path).expect("a connection");
    let old_tables: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master
             WHERE type = 'table' AND name IN ('node', 'edge')",
            [],
            |row| row.get(0),
        )
        .expect("table count");
    assert_eq!(old_tables, 0, "the native board tables are gone");
    drop(conn);

    let document = r#"{"type":"excalidraw","version":2,"elements":[{"id":"x"}],"appState":{}}"#;
    store
        .save_board_document(page.id, document)
        .expect("a document");
    assert_eq!(
        store.board_document(page.id).expect("the document"),
        document
    );
    assert!(
        store.save_board_document(page.id, "not json").is_err(),
        "an unreadable document is refused"
    );
    assert_eq!(
        store.board_document(page.id).expect("the document"),
        document,
        "the refused write did not replace the stored document"
    );

    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
}

// Scenario: note-storage / Schema v5 stores board documents / A failed step
#[test]
fn a_failed_v5_step_rolls_back_and_the_next_open_retries() {
    let dir = temp("rollback-v5");
    let path = fixture_database(&dir, "v4");
    {
        // A legacy `document` column makes the v5 ALTER fail after the transaction has started.
        let conn = Connection::open(&path).expect("a connection");
        conn.execute_batch("ALTER TABLE board ADD COLUMN document TEXT;")
            .expect("the conflict");
    }

    assert!(Store::open(&path).is_err(), "the v5 step must fail");
    assert_eq!(version(&path), 4, "the version did not advance");
    {
        let conn = Connection::open(&path).expect("a connection");
        let old_tables: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master
                 WHERE type = 'table' AND name IN ('node', 'edge')",
                [],
                |row| row.get(0),
            )
            .expect("table count");
        assert_eq!(old_tables, 2, "the failed step kept the v4 tables");
    }

    {
        let conn = Connection::open(&path).expect("a connection");
        conn.execute_batch("ALTER TABLE board DROP COLUMN document;")
            .expect("drop the conflict");
    }

    let store = Store::open(&path).expect("the retry");
    assert_eq!(version(&path), 10);
    let page = store
        .page_by_name("Auth flow")
        .expect("a lookup")
        .expect("the board page");
    assert_eq!(
        store.board_document(page.id).expect("the document"),
        lognotes_core::EMPTY_DOCUMENT
    );

    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
}

// Scenario: note-storage / Schema v6 stores the remote flag / Version 5 upgrades
#[test]
fn a_v5_database_upgrades_to_v6_with_an_empty_remote_table() {
    let dir = temp("v5-remote");
    let path = fixture_database(&dir, "v5");
    assert!(
        !table_exists(&path, "journal_day"),
        "v5 has no remote table"
    );

    let store = Store::open(&path).expect("an upgrade");
    assert_eq!(version(&path), 10);
    assert!(table_exists(&path, "journal_day"), "v6 adds journal_day");
    assert_eq!(
        store.day_mode("2026-11-02").expect("the mode"),
        None,
        "an existing journal page is unclassified"
    );

    let day = store.day("2026-11-02").expect("the day");
    assert_eq!(day.blocks[0].content, "working on [[My Project]] #journal");
    assert_eq!(day.mode, None);

    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
}

// Scenario: note-storage / Schema v6 stores the remote flag / A failed step
#[test]
fn a_failed_v6_step_rolls_back_to_v5_and_the_next_open_retries() {
    let dir = temp("rollback-v6");
    let path = fixture_database(&dir, "v5");
    {
        // A legacy `journal_day` table makes the v6 CREATE fail inside its transaction.
        let conn = Connection::open(&path).expect("a connection");
        conn.execute_batch("CREATE TABLE journal_day (legacy TEXT);")
            .expect("the conflict");
    }

    assert!(Store::open(&path).is_err(), "the v6 step must fail");
    assert_eq!(version(&path), 5, "the version did not advance");

    {
        let conn = Connection::open(&path).expect("a connection");
        conn.execute_batch("DROP TABLE journal_day;")
            .expect("drop the conflict");
    }

    let store = Store::open(&path).expect("the retry");
    assert_eq!(version(&path), 10);
    assert!(table_exists(&path, "journal_day"));

    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
}

// Scenario: note-storage / Schema v6 stores the remote flag / Fresh database
// Scenario: note-storage / Schema v7 stores the day mode / Fresh database
// Scenario: block-tasks / A block is a task by its task state / A dated unmarked block becomes an open task
// Scenario: block-tasks / DOING is gone from every surface / Existing DOING rows open
#[test]
fn a_v7_database_upgrades_mapping_doing_and_dated_plain_rows_to_open_tasks() {
    let dir = temp("v7-block-tasks");
    let path = fixture_database(&dir, "v7");
    assert_eq!(version(&path), 7);

    let store = Store::open(&path).expect("an upgrade");
    assert_eq!(version(&path), 10, "v7 reaches the current version");
    let page = store
        .page_by_name("My Project")
        .expect("a lookup")
        .expect("the project page");
    let blocks = store.page_blocks(page.id).expect("blocks");
    let block = |content: &str| {
        blocks
            .iter()
            .find(|block| block.content == content)
            .expect("the block")
    };
    assert_eq!(
        block("in progress").marker,
        Some(Marker::Todo),
        "DOING becomes open"
    );
    assert_eq!(
        block("dated plain").marker,
        Some(Marker::Todo),
        "a dated plain row becomes open"
    );
    assert_eq!(
        block("dated plain").scheduled_date.as_deref(),
        Some("2026-11-06"),
        "the date survives the mapping"
    );
    assert_eq!(
        block("finished").marker,
        Some(Marker::Done),
        "a done task stays done"
    );

    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_fresh_database_is_created_at_the_current_version_with_the_mode_column() {
    let dir = temp("fresh-v7");
    let path = dir.join("lognotes.db");

    let mut store = Store::open(&path).expect("a fresh store");
    assert_eq!(version(&path), 10);
    assert!(table_exists(&path, "journal_day"));
    assert!(
        journal_day_has_column(&path, "mode"),
        "the one nullable mode column is there"
    );
    assert!(
        !journal_day_has_column(&path, "remote"),
        "no integer flag survives beside the mode"
    );
    assert_eq!(store.day_mode("2026-12-10").expect("the mode"), None);

    store
        .set_day_mode("2026-12-10", Some(DayMode::Office))
        .expect("a mark");
    assert_eq!(
        store.day_mode("2026-12-10").expect("the mode"),
        Some(DayMode::Office)
    );

    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
}

// Scenario: note-storage / Schema v7 stores the day mode / Version 6 upgrades
#[test]
fn a_v6_database_upgrades_to_v7_without_losing_a_marking() {
    let dir = temp("v6-day-mode");
    let path = fixture_database(&dir, "v6");
    assert_eq!(version(&path), 6);

    let store = Store::open(&path).expect("an upgrade");
    assert_eq!(version(&path), 10, "v6 reaches the current version");
    assert!(
        journal_day_has_column(&path, "mode") && !journal_day_has_column(&path, "remote"),
        "one nullable mode column replaces the integer flag"
    );
    assert_eq!(
        store.day_mode("2026-11-02").expect("the mode"),
        Some(DayMode::Remote),
        "remote = 1 migrates to remote"
    );
    assert_eq!(
        store.day_mode("2026-11-03").expect("the mode"),
        None,
        "remote = 0 migrates to unclassified"
    );
    let day = store.day("2026-11-02").expect("the day");
    assert_eq!(day.blocks[0].content, "working on [[My Project]] #journal");
    assert_eq!(day.mode, Some(DayMode::Remote));

    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
}

// Scenario: note-storage / Schema v7 stores the day mode / A failed step
#[test]
fn a_failed_v7_step_rolls_back_to_v6_and_the_next_open_retries() {
    let dir = temp("rollback-v7");
    let path = fixture_database(&dir, "v6");
    {
        // A legacy `journal_day_new` table makes the v7 CREATE fail inside its transaction.
        let conn = Connection::open(&path).expect("a connection");
        conn.execute_batch("CREATE TABLE journal_day_new (legacy TEXT);")
            .expect("the conflict");
    }

    assert!(Store::open(&path).is_err(), "the v7 step must fail");
    assert_eq!(version(&path), 6, "the version did not advance");
    assert!(
        journal_day_has_column(&path, "remote"),
        "the failed step kept the v6 table untouched"
    );

    {
        let conn = Connection::open(&path).expect("a connection");
        conn.execute_batch("DROP TABLE journal_day_new;")
            .expect("drop the conflict");
    }

    let store = Store::open(&path).expect("the retry");
    assert_eq!(version(&path), 10);
    assert_eq!(
        store.day_mode("2026-11-02").expect("the mode"),
        Some(DayMode::Remote),
        "the retry migrates the marking the failed step preserved"
    );

    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
}

// Scenario: note-storage / Schema v9 stores image assets in the database / A version 8 database upgrades
#[test]
fn a_v8_database_upgrades_with_boards_settings_and_the_projection_backfilled() {
    let dir = temp("v8-images");
    let path = fixture_database(&dir, "v8");
    assert_eq!(version(&path), 8);

    let store = Store::open(&path).expect("an upgrade");
    assert_eq!(version(&path), 10, "v8 reaches v10");
    assert!(table_exists(&path, "asset"));
    assert!(table_exists(&path, "block_asset"));

    // The board and the setting survive.
    let board = store
        .page_by_name("Auth flow")
        .expect("a lookup")
        .expect("the board page");
    assert!(store.board_of_page(board.id).expect("the board").is_some());
    assert_eq!(
        store.setting("note_size").expect("the setting").as_deref(),
        Some("22")
    );

    // The hand-typed reference's alt text is searchable; its dangling hash is not.
    let found = store.search("error dialog", 5, 20).expect("a search");
    assert_eq!(found.blocks.len(), 1);
    assert!(found.blocks[0].block.content.contains("error dialog"));
    assert!(
        store
            .search(
                "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                5,
                20,
            )
            .expect("a hash search")
            .blocks
            .is_empty(),
        "the hash inside a reference is not indexed"
    );

    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_existing_database_gains_the_ai_tables_without_touching_notes() {
    let dir = temp("v10-ai");
    let path = fixture_database(&dir, "v8");
    let notes_before: Vec<(i64, String)> = {
        let conn = Connection::open(&path).expect("a connection");
        let mut stmt = conn
            .prepare("SELECT id, content FROM block ORDER BY id")
            .expect("a query");
        stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .expect("rows")
            .collect::<rusqlite::Result<Vec<_>>>()
            .expect("collected")
    };

    let store = Store::open(&path).expect("an upgrade");
    assert_eq!(version(&path), 10);
    for table in ["ai_run_log", "ai_pending_run", "ai_proposal", "ai_dedup"] {
        assert!(table_exists(&path, table), "{table} exists");
    }
    let notes_after: Vec<(i64, String)> = {
        let conn = Connection::open(&path).expect("a connection");
        let mut stmt = conn
            .prepare("SELECT id, content FROM block ORDER BY id")
            .expect("a query");
        stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .expect("rows")
            .collect::<rusqlite::Result<Vec<_>>>()
            .expect("collected")
    };
    assert_eq!(notes_before, notes_after, "every note is byte-identical");
    assert_eq!(
        store.setting("note_size").expect("the setting").as_deref(),
        Some("22"),
        "settings survived"
    );

    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_v10_step_rolls_back_and_the_next_open_retries() {
    let dir = temp("rollback-v10");
    let path = fixture_database(&dir, "v8");
    {
        let conn = Connection::open(&path).expect("a connection");
        conn.execute_batch("CREATE TABLE ai_run_log (legacy TEXT);")
            .expect("the conflict");
    }
    assert!(Store::open(&path).is_err(), "the v10 step must fail");
    assert_eq!(version(&path), 9, "v9 committed and v10 rolled back");
    {
        let conn = Connection::open(&path).expect("a connection");
        conn.execute_batch("DROP TABLE ai_run_log;").expect("drop");
    }
    let store = Store::open(&path).expect("the retry");
    assert_eq!(version(&path), 10);
    assert!(table_exists(&path, "ai_dedup"));
    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
}
