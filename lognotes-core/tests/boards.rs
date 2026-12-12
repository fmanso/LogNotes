//! The board document, its block-card projection, and the undo that keeps them together.

use std::path::PathBuf;

use lognotes_core::markdown::Ink;
use lognotes_core::{EMPTY_DOCUMENT, Error, Marker, Store};

fn ink() -> Ink<'static> {
    Ink {
        link: "",
        keyword: "",
        string: "",
        comment: "",
        number: "",
        highlight: "",
    }
}

fn store() -> Store {
    Store::open_in_memory().expect("a store")
}

fn board(store: &mut Store, name: &str) -> i64 {
    store.create_board(name).expect("a board").id
}

fn temp_database(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lognotes-boards-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a directory");
    dir.join("lognotes.db")
}

/// Pre-U2 data could have a block on a board page. The store refuses to create that state now, so the
/// fixture writes the block first and then the board row with raw SQL: that is what an old graph holds.
fn legacy_board_with_block(name: &str) -> (PathBuf, i64, i64) {
    let path = temp_database(name);
    let (page, block) = {
        let mut store = Store::open(&path).expect("a store");
        let page = store.ensure_page(name).expect("a page");
        let block = store
            .insert_block(page, None, "legacy block")
            .expect("a block");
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

#[test]
fn board_names_lists_only_boards_in_name_order() {
    let mut store = store();
    assert!(store.board_names().expect("names").is_empty());

    store.ensure_page("Plain page").expect("a page");
    store
        .ensure_journal_page("2026-12-09")
        .expect("a journal day");
    store.create_board("Zebra board").expect("a board");
    store.create_board("alpha board").expect("a board");

    assert_eq!(
        store.board_names().expect("names"),
        ["alpha board", "Zebra board"]
    );
}

// Scenario: whiteboard-canvas / A board is its own page / Create a board
#[test]
fn a_free_name_creates_a_page_and_its_board() {
    let mut store = store();
    let id = board(&mut store, "Auth flow");
    assert_eq!(store.page(id).expect("the page").name, "Auth flow");
    let row = store.board_of_page(id).expect("a board").expect("a row");
    assert_eq!(row.document, EMPTY_DOCUMENT);
    assert_eq!(row.background, "grid");
}

// Scenario: whiteboard-canvas / A board is its own page / Journal day refused
// Scenario: page-lifecycle / A board page is renamed and deleted like a named page / Journal day
#[test]
fn a_board_page_is_not_a_board_on_a_journal_day() {
    let mut store = store();
    let day = store.ensure_journal_page("2026-12-09").expect("a day");
    assert!(matches!(
        store.create_board("2026-12-09"),
        Err(Error::BoardOnJournal)
    ));
    assert!(store.board_of_page(day).expect("a lookup").is_none());
}

// Scenario: whiteboard-canvas / The board is one Excalidraw document / Save and reopen
#[test]
fn the_document_round_trips_and_refuses_unreadable_json() {
    let path = temp_database("document");
    let mut store = Store::open(&path).expect("a store");
    let page = board(&mut store, "Auth flow");
    let document = r#"{"type":"excalidraw","version":2,"elements":[{"id":"a","type":"rectangle"}],"appState":{}}"#;
    store.save_board_document(page, document).expect("a save");
    assert_eq!(store.board_document(page).expect("a read"), document);

    assert!(matches!(
        store.save_board_document(page, "{not json"),
        Err(Error::BadBoardDocument)
    ));
    assert!(matches!(
        store.save_board_document(page, "[]"),
        Err(Error::BadBoardDocument)
    ));
    assert_eq!(store.board_document(page).expect("a read"), document);

    drop(store);
    let reopened = Store::open(&path).expect("the graph reopens");
    assert_eq!(reopened.board_document(page).expect("a read"), document);
    drop(reopened);
    let _ = std::fs::remove_dir_all(path.parent().expect("a folder"));
}

// Scenario: whiteboard-cards / A card's text comes from a block / Markdown and mermaid
// Scenario: whiteboard-cards / A block card updates without a document save / Missing block
// Scenario: whiteboard-cards / A block card updates without a document save / Undo the block delete
// Scenario: whiteboard-portability / Import preserves board-only canvas data / Missing portal source
#[test]
fn a_card_reads_the_canonical_block_and_a_gone_block_is_missing() {
    let mut store = store();
    let page = board(&mut store, "Auth flow");
    let source = store.ensure_page("Project Alpha").expect("a page");
    let todo = store
        .insert_block(source, None, "Login with the **token**")
        .expect("a block");
    store
        .set_marker(todo, Some(Marker::Todo))
        .expect("a marker");

    let cards = store
        .board_blocks(&[todo, 999], &ink())
        .expect("a block map");
    let card = cards[0].as_ref().expect("the block");
    assert!(card.html.contains("<b>token</b>"), "{}", card.html);
    assert_eq!(card.marker, Some(Marker::Todo));
    assert_eq!(card.page_name, "Project Alpha");
    assert_eq!(card.source_label(), "Project Alpha");
    assert!(cards[1].is_none(), "a missing block has no card data");

    // The card stores no text of its own: editing the block changes the next projection.
    store
        .update_content(todo, "Login with the project token")
        .expect("an edit");
    let cards = store.board_blocks(&[todo], &ink()).expect("a block map");
    assert_eq!(
        cards[0].as_ref().expect("the block").content,
        "Login with the project token"
    );

    // Deleting the block leaves the id alone and makes the card missing; undo brings it back.
    store.delete_block(todo).expect("a delete");
    assert!(store.board_blocks(&[todo], &ink()).expect("a block map")[0].is_none());
    store.undo().expect("an undo");
    assert!(store.board_blocks(&[todo], &ink()).expect("a block map")[0].is_some());

    // The board page owns no card by accident: its document stays empty.
    assert_eq!(
        store.board_document(page).expect("a document"),
        EMPTY_DOCUMENT
    );
}

// Scenario: whiteboard-canvas / The board is one Excalidraw document / Page delete and undo
// Scenario: page-lifecycle / A board page is renamed and deleted like a named page / Delete a board
#[test]
fn deleting_a_board_page_and_undoing_restores_the_document() {
    let mut store = store();
    let page = board(&mut store, "Auth flow");
    let document =
        r#"{"type":"excalidraw","version":2,"elements":[{"id":"stroke"}],"appState":{}}"#;
    store.save_board_document(page, document).expect("a save");

    store.delete_page(page).expect("a delete");
    assert!(store.page(page).is_err());
    store.undo().expect("an undo");

    assert_eq!(store.page(page).expect("the page").name, "Auth flow");
    assert_eq!(store.board_document(page).expect("the document"), document);
}

// Scenario: whiteboard-canvas / A board is its own page / A page is refused
#[test]
fn an_existing_page_never_becomes_a_board() {
    let mut store = store();
    let page = store.ensure_page("Auth flow").expect("a page");
    let block = store.insert_block(page, None, "Login").expect("a block");

    assert!(
        matches!(store.create_board("Auth flow"), Err(Error::PageExists(_))),
        "an existing page is not a board name"
    );

    let blocks = store.page_blocks(page).expect("blocks");
    assert_eq!(blocks.len(), 1, "the page keeps its blocks");
    assert_eq!(blocks[0].id, block);
    assert!(
        store.board_of_page(page).expect("a lookup").is_none(),
        "the page did not gain a board"
    );
}

// Scenario: whiteboard-canvas / A board opens on its canvas / A board cannot hold blocks
// Scenario: note-storage / A board page cannot hold blocks / Insert on a board
#[test]
fn inserting_a_block_on_a_board_is_refused_and_writes_nothing() {
    let mut store = store();
    let page = board(&mut store, "Auth flow");

    let error = store
        .insert_block(page, None, "not on the canvas")
        .expect_err("a board cannot hold blocks");

    assert!(
        matches!(error, Error::BlockOnBoard(ref phrase) if phrase == "the page «Auth flow»"),
        "the refusal names the page: {error}"
    );
    assert_eq!(
        error.to_string(),
        "a board cannot hold blocks: the page «Auth flow»"
    );
    assert!(
        store.page_blocks(page).expect("blocks").is_empty(),
        "no block row was written"
    );
    assert_eq!(
        store.board_document(page).expect("a document"),
        EMPTY_DOCUMENT,
        "the canvas is unchanged"
    );
    assert!(
        store.page_by_name("Auth flow").expect("a lookup").is_some(),
        "the board page still exists"
    );
    assert!(
        store.board_of_page(page).expect("a lookup").is_some(),
        "the board row still exists"
    );
}

// Scenario: whiteboard-canvas / A board opens on its canvas / Legacy block delete
// Scenario: note-storage / A board page cannot hold blocks / Legacy block delete and undo
#[test]
fn deleting_a_legacy_block_on_a_board_still_works_and_undo_restores_it() {
    let (path, page, block) = legacy_board_with_block("legacy-delete");
    let mut store = Store::open(&path).expect("the legacy graph");
    assert_eq!(store.page_blocks(page).expect("blocks").len(), 1);

    store
        .delete_block(block)
        .expect("legacy data's block is still deletable");
    assert!(store.page_blocks(page).expect("blocks").is_empty());

    store.undo().expect("an undo");
    let blocks = store.page_blocks(page).expect("blocks");
    assert_eq!(blocks.len(), 1, "undo restored the legacy block");
    assert_eq!(blocks[0].id, block);
    drop(store);
    let _ = std::fs::remove_dir_all(path.parent().expect("a folder"));
}

// Scenario: whiteboard-canvas / A board is its own page / An existing board
#[test]
fn creating_an_existing_board_returns_the_same_row() {
    let mut store = store();
    let first = board(&mut store, "Auth flow");

    let second = store.create_board("auth flow").expect("the same board");

    assert_eq!(second.id, first, "the same board opens");
    assert_eq!(second.name, "Auth flow");
    assert_eq!(
        store.pages().expect("pages").len(),
        1,
        "no second page or board row"
    );
    assert_eq!(
        store.board_document(first).expect("a document"),
        EMPTY_DOCUMENT
    );
}

// Scenario: page-lifecycle / A board page is renamed and deleted like a named page / Rename a board
#[test]
fn renaming_a_board_keeps_its_document() {
    let mut store = store();
    let page = board(&mut store, "Auth flow");
    let document = r#"{"type":"excalidraw","version":2,"elements":[{"id":"x"}],"appState":{}}"#;
    store
        .save_board_document(page, document)
        .expect("a document");

    store.rename_page(page, "Login flow").expect("a rename");

    let renamed = store
        .page_by_name("Login flow")
        .expect("a lookup")
        .expect("the renamed page");
    assert_eq!(
        store.board_document(renamed.id).expect("the document"),
        document
    );
}

// Scenario: page-lifecycle / A board page is renamed and deleted like a named page / Cards are not page links
// Scenario: whiteboard-portability / A board document round-trips within LogNotes / Different graph
#[test]
fn deleting_a_board_is_allowed_while_another_board_holds_a_card() {
    let mut store = store();
    let auth = board(&mut store, "Auth flow");
    let other = board(&mut store, "Other");
    // A card names a block on a plain page: a board page cannot own blocks, and a card is not a
    // `[[link]]` reference to the board that holds it.
    let source = store.ensure_page("Project Alpha").expect("a page");
    let block = store.insert_block(source, None, "Login").expect("a block");
    let document = format!(
        r#"{{"type":"excalidraw","version":2,"elements":[{{"id":"c","type":"embeddable","link":"lognotes://block/{block}","customData":{{"blockId":{block}}}}}],"appState":{{}}}}"#
    );
    store
        .save_board_document(other, &document)
        .expect("a document");

    store
        .delete_page(auth)
        .expect("a card is not a block_link reference");
    assert!(
        store.board_blocks(&[block], &ink()).expect("a block map")[0].is_some(),
        "the card still reads its block on the plain page"
    );

    store.undo().expect("an undo");
    assert!(store.page(auth).is_ok(), "undo restored the deleted board");
    assert!(
        store.board_blocks(&[block], &ink()).expect("a block map")[0].is_some(),
        "the card still reads its block after undo"
    );
}
