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
    let dir = std::env::temp_dir().join(format!(
        "lognotes-boards-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a directory");
    dir.join("lognotes.db")
}

#[test]
fn a_free_name_creates_a_page_and_its_board() {
    let mut store = store();
    let id = board(&mut store, "Auth flow");
    assert_eq!(store.page(id).expect("the page").name, "Auth flow");
    let row = store.board_of_page(id).expect("a board").expect("a row");
    assert_eq!(row.document, EMPTY_DOCUMENT);
    assert_eq!(row.background, "grid");
}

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

#[test]
fn the_document_round_trips_and_refuses_unreadable_json() {
    let path = temp_database("document");
    let mut store = Store::open(&path).expect("a store");
    let page = board(&mut store, "Auth flow");
    let document = r#"{"type":"excalidraw","version":2,"elements":[{"id":"a","type":"rectangle"}],"appState":{}}"#;
    store
        .save_board_document(page, document)
        .expect("a save");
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
    assert!(
        store
            .board_blocks(&[todo], &ink())
            .expect("a block map")[0]
            .is_none()
    );
    store.undo().expect("an undo");
    assert!(
        store
            .board_blocks(&[todo], &ink())
            .expect("a block map")[0]
            .is_some()
    );

    // The board page owns no card by accident: its document stays empty.
    assert_eq!(store.board_document(page).expect("a document"), EMPTY_DOCUMENT);
}

#[test]
fn deleting_a_board_page_and_undoing_restores_the_document() {
    let mut store = store();
    let page = board(&mut store, "Auth flow");
    let document = r#"{"type":"excalidraw","version":2,"elements":[{"id":"stroke"}],"appState":{}}"#;
    store
        .save_board_document(page, document)
        .expect("a save");

    store.delete_page(page).expect("a delete");
    assert!(store.page(page).is_err());
    store.undo().expect("an undo");

    assert_eq!(store.page(page).expect("the page").name, "Auth flow");
    assert_eq!(store.board_document(page).expect("the document"), document);
}
