//! Reclaiming freelist pages at open: the threshold, the file shrink, and what must survive it.

use std::path::PathBuf;

use lognotes_core::Store;

fn temp(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("lognotes-vacuum-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).expect("a directory");
    path
}

/// A PNG header stating `width`x`height`, padded so one stored asset spans many pages.
fn png(width: u32, height: u32, tag: u8, padding: usize) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.extend_from_slice(&13u32.to_be_bytes());
    bytes.extend_from_slice(b"IHDR");
    bytes.extend_from_slice(&width.to_be_bytes());
    bytes.extend_from_slice(&height.to_be_bytes());
    bytes.extend_from_slice(&[8, 2, 0, 0, 0, tag]);
    bytes.resize(bytes.len() + padding, tag);
    bytes
}

fn attach_bulk(store: &mut Store, page: i64, count: u8, padding: usize) {
    for index in 0..count {
        let block = store.insert_block(page, None, "").expect("a bulk block");
        let image = png(20, 20, index, padding);
        store
            .attach_image(block, 0, &image, "bulk")
            .expect("a bulk asset");
        store.delete_block(block).expect("delete the block");
    }
}

// Covers delta: note-storage / The database file shrinks after deletions / A small freelist is left alone
#[test]
fn the_vacuum_threshold_is_strictly_more_than_one_fifth() {
    assert!(!Store::should_vacuum(0, 0));
    assert!(!Store::should_vacuum(0, 5));
    assert!(!Store::should_vacuum(1, 5));
    assert!(!Store::should_vacuum(2, 10));
    assert!(!Store::should_vacuum(20, 100));
    assert!(Store::should_vacuum(1, 4));
    assert!(Store::should_vacuum(2, 9));
    assert!(Store::should_vacuum(21, 100));
}

// Covers delta: note-storage / The database file shrinks after deletions / A small freelist is left alone
#[test]
fn a_freelist_at_or_below_one_fifth_is_left_alone() {
    let dir = temp("small-freelist");
    let path = dir.join("lognotes.db");
    {
        let mut store = Store::open(&path).expect("a store");
        let page = store.ensure_page("Notes").expect("a page");
        for index in 0..10u8 {
            let block = store.insert_block(page, None, "").expect("a block");
            store
                .attach_image(block, 0, &png(10, 10, index, 250_000), "image")
                .expect("an asset");
            if index == 9 {
                store.delete_block(block).expect("delete one block");
            }
        }
    }
    let mut store = Store::open(&path).expect("reopen");
    let freelist = store.freelist_count().expect("freelist");
    let pages = store.page_count().expect("pages");
    assert!(freelist > 0, "the sweep freed the deleted asset's pages");
    assert!(
        !Store::should_vacuum(freelist, pages),
        "one deleted asset is at or below one fifth: {freelist}/{pages}"
    );
    let before = std::fs::metadata(&path).expect("metadata").len();
    assert!(
        !store.vacuum_if_needed().expect("threshold check"),
        "no vacuum runs"
    );
    let after = std::fs::metadata(&path).expect("metadata").len();
    assert_eq!(after, before, "the file is left alone");
    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
}

// Covers delta: note-storage / The database file shrinks after deletions / Deleting many assets shrinks the file after restart
#[test]
fn deleting_many_assets_shrinks_the_file_after_reopen_and_keeps_the_graph() {
    let dir = temp("shrink");
    let path = dir.join("lognotes.db");
    let kept_image = png(10, 10, 1, 128);
    let board_document = r#"{"type":"excalidraw","elements":[],"appState":{}}"#;
    let kept_hash;
    let (kept_page, linked_page, journal_page, board_page, kept_block_id);
    {
        let mut store = Store::open(&path).expect("a store");
        kept_page = store.ensure_page("Kept").expect("a page");
        linked_page = store.ensure_page("Linked").expect("a linked page");
        let content = "links to [[Linked]] #tag ";
        let kept_block = store
            .insert_block(kept_page, None, content)
            .expect("a block");
        store
            .update_content(kept_block, content)
            .expect("index the block");
        kept_block_id = kept_block;
        kept_hash = store
            .attach_image(kept_block, content.len(), &kept_image, "kept")
            .expect("an image");
        journal_page = store
            .ensure_journal_page("2026-12-28")
            .expect("a journal day");
        let journal_block = store
            .insert_block(journal_page, None, "journal note")
            .expect("a journal block");
        store
            .update_content(journal_block, "journal note")
            .expect("index the journal block");
        let board = store.create_board("Board").expect("a board");
        board_page = board.id;
        store
            .save_board_document(board_page, board_document)
            .expect("a board document");
        store.set_setting("note_size", "18").expect("a setting");

        let bulk_page = store.ensure_page("Bulk").expect("a bulk page");
        attach_bulk(&mut store, bulk_page, 24, 250_000);
    }
    let before = std::fs::metadata(&path).expect("metadata").len();
    let mut store = Store::open(&path).expect("reopen");
    let freelist = store.freelist_count().expect("freelist");
    let pages = store.page_count().expect("pages");
    assert!(
        Store::should_vacuum(freelist, pages),
        "bulk deletion leaves more than one fifth free: {freelist}/{pages}"
    );
    assert!(store.vacuum_if_needed().expect("vacuum"), "a vacuum runs");
    let after = std::fs::metadata(&path).expect("metadata").len();
    assert!(after < before, "the file shrank: {after} < {before}");
    store
        .quick_check()
        .expect("the vacuumed file passes quick_check");

    // WAL mode survives the vacuum.
    let reader = rusqlite::Connection::open(&path).expect("a reader");
    let mode: String = reader
        .pragma_query_value(None, "journal_mode", |row| row.get(0))
        .expect("journal mode");
    assert_eq!(mode.to_ascii_lowercase(), "wal", "WAL mode is preserved");
    drop(reader);

    // Pages, blocks, links, boards, settings, and kept assets are intact.
    let kept = store.page_by_name("Kept").expect("lookup").expect("page");
    assert_eq!(kept.id, kept_page);
    let blocks = store.page_blocks(kept_page).expect("blocks");
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].id, kept_block_id);
    assert!(blocks[0].content.starts_with("links to [[Linked]] #tag"));
    assert!(store.page_by_name("Linked").expect("lookup").is_some());
    assert!(
        store
            .references(linked_page)
            .expect("references")
            .iter()
            .any(|row| row.block.id == kept_block_id),
        "the block link survived"
    );
    let day = store.day("2026-12-28").expect("journal day");
    assert_eq!(day.blocks.len(), 1);
    assert_eq!(day.blocks[0].content, "journal note");
    assert_eq!(
        store.board_document(board_page).expect("board document"),
        board_document
    );
    assert_eq!(
        store.setting("note_size").expect("setting").as_deref(),
        Some("18")
    );
    let asset = store
        .asset(&kept_hash)
        .expect("asset lookup")
        .expect("kept asset");
    assert_eq!(asset.bytes, kept_image);
    assert_eq!(
        store.stored_asset_hashes().expect("hashes").len(),
        1,
        "only the kept asset remains after the sweep"
    );

    // The connection still writes after the vacuum, and the write survives reopening.
    let extra = store
        .insert_block(journal_page, None, "after vacuum")
        .expect("write after vacuum");
    store
        .update_content(extra, "after vacuum")
        .expect("index after vacuum");
    drop(store);
    let reopened = Store::open(&path).expect("reopen after vacuum");
    let day = reopened.day("2026-12-28").expect("journal day");
    assert_eq!(day.blocks.len(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}
