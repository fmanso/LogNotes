//! Shared test fixtures.

use std::path::PathBuf;

use lognotes_core::Store;

/// An older graph could have a block on a board page. The store refuses to create that state now, so the
/// fixture writes the block first and then the board row with raw SQL: that is what an old graph holds.
pub fn legacy_board_with_block(name: &str, content: &str) -> (PathBuf, i64, i64) {
    let dir = std::env::temp_dir().join(format!("lognotes-legacy-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a directory");
    let path = dir.join("lognotes.db");

    let (page, block) = {
        let mut store = Store::open(&path).expect("a store");
        let page = store.ensure_page(name).expect("a page");
        let block = store.insert_block(page, None, content).expect("a block");
        (page, block)
    };
    let conn = rusqlite::Connection::open(&path).expect("a raw connection");
    conn.execute(
        "INSERT INTO board (page_id, background, created_at, updated_at)
         VALUES (?1, 'grid', ?2, ?2)",
        rusqlite::params![page, "2026-12-12T00:00:00Z"],
    )
    .expect("a legacy board row");
    (path, page, block)
}
