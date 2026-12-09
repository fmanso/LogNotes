//! Board commands, schema rules, and undo.

use std::path::PathBuf;

use lognotes_core::board::NodeKind;
use lognotes_core::markdown::Ink;
use lognotes_core::{Error, Rect, ShapeKind, Store};
use rusqlite::Connection;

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

fn source_block(store: &mut Store) -> i64 {
    let page = store.ensure_page("Source").expect("a page");
    store.insert_block(page, None, "a portal source").expect("a block")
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
    let page = store.create_board("Auth flow").expect("a board");
    assert_eq!(page.kind, lognotes_core::PageKind::Page);
    assert!(store.board_of_page(page.id).expect("a lookup").is_some());
}

#[test]
fn a_page_with_blocks_converts_to_a_board() {
    let mut store = store();
    let page = store.ensure_page("Existing").expect("a page");
    store.insert_block(page, None, "first").expect("a block");
    let board = store.create_board("Existing").expect("a board");
    assert_eq!(board.id, page);
    assert_eq!(store.page_blocks(page).expect("blocks").len(), 1);
}

#[test]
fn a_journal_day_cannot_become_a_board() {
    let mut store = store();
    let day = store.ensure_journal_page("2026-12-09").expect("a day");
    match store.create_board("2026-12-09") {
        Err(Error::BoardOnJournal) => {}
        other => panic!("expected a journal refusal, got {other:?}"),
    }
    assert!(store.board_of_page(day).expect("a lookup").is_none());
}

#[test]
fn the_first_snapshot_gives_every_owned_card_a_stable_id_and_a_derived_frame() {
    let mut store = store();
    let page = store.ensure_page("Board").expect("a page");
    store.insert_block(page, None, "one").expect("a block");
    store.create_board("Board").expect("a board");
    let first = store.board_snapshot(page, &ink()).expect("a snapshot");
    assert_eq!(first.nodes.len(), 1);
    assert_eq!(first.nodes[0].node.kind, NodeKind::Card);
    assert_eq!(
        first.nodes[0].node.frame_source,
        lognotes_core::board::FrameSource::Derived
    );
    let id = first.nodes[0].node.id;
    let second = store.board_snapshot(page, &ink()).expect("a second snapshot");
    assert_eq!(second.nodes[0].node.id, id, "the id is stable");
}

#[test]
fn a_card_cannot_hold_text_and_a_shape_cannot_hold_a_block() {
    let mut store = store();
    let page = board(&mut store, "Board");
    let block = store.add_owned_card(page, None, None, "card", Rect::new(0.0, 0.0, 240.0, 60.0)).expect("a card");
    let node = store.board_snapshot(page, &ink()).expect("a snapshot").nodes[0].node.id;

    assert!(
        store.set_node_text(node, "not allowed").is_err(),
        "a card has no authored text"
    );

    let shape = store
        .add_shape(page, ShapeKind::Rect, Rect::new(300.0, 0.0, 120.0, 80.0))
        .expect("a shape");
    assert!(
        store.repoint_card(shape, block).is_err(),
        "a shape cannot point at a block"
    );
}

#[test]
fn a_portal_reads_its_block_and_appears_once() {
    let mut store = store();
    let page = board(&mut store, "Board");
    let source = source_block(&mut store);
    let node = store
        .add_portal(page, source, Rect::new(300.0, 100.0, 240.0, 60.0))
        .expect("a portal");
    let again = store
        .add_portal(page, source, Rect::new(0.0, 0.0, 240.0, 60.0))
        .expect("the existing portal");
    assert_eq!(node, again);

    let snapshot = store.board_snapshot(page, &ink()).expect("a snapshot");
    let row = snapshot
        .nodes
        .iter()
        .find(|row| row.node.id == node)
        .expect("the portal row");
    assert_eq!(
        row.card.as_ref().map(|card| card.content.as_str()),
        Some("a portal source")
    );
}

#[test]
fn a_duplicate_or_self_edge_is_refused() {
    let mut store = store();
    let page = board(&mut store, "Board");
    let a = store
        .add_shape(page, ShapeKind::Rect, Rect::new(0.0, 0.0, 120.0, 80.0))
        .expect("a");
    let b = store
        .add_shape(page, ShapeKind::Rect, Rect::new(300.0, 0.0, 120.0, 80.0))
        .expect("b");
    assert!(store.add_edge(page, a, a).is_err());
    store.add_edge(page, a, b).expect("an edge");
    assert!(store.add_edge(page, a, b).is_err());
}

#[test]
fn a_block_appears_once_per_board_across_owned_and_portal() {
    let mut store = store();
    let page = board(&mut store, "Board");
    let block = store
        .add_owned_card(page, None, None, "owned", Rect::new(0.0, 0.0, 240.0, 60.0))
        .expect("a card");
    assert!(
        store
            .add_portal(page, block, Rect::new(300.0, 0.0, 240.0, 60.0))
            .is_err(),
        "the same block cannot also be a portal on this board"
    );
}

#[test]
fn moving_and_resizing_are_one_undo_each() {
    let mut store = store();
    let page = store.ensure_page("Board").expect("a page");
    store.insert_block(page, None, "move").expect("a block");
    store.create_board("Board").expect("a board");
    let node = store.board_snapshot(page, &ink()).expect("a snapshot").nodes[0].node.id;
    assert_eq!(
        store.board_snapshot(page, &ink()).expect("a snapshot").nodes[0]
            .node
            .frame_source,
        lognotes_core::board::FrameSource::Derived
    );
    store
        .set_frames(&[(node, Rect::new(400.0, 200.0, 240.0, 60.0))])
        .expect("a move");
    let moved = store.board_snapshot(page, &ink()).expect("a snapshot").nodes[0].node.clone();
    assert!((moved.x - 400.0).abs() < 1e-9);
    assert_eq!(
        moved.frame_source,
        lognotes_core::board::FrameSource::Authored
    );
    store.undo().expect("undo");
    let back = store.board_snapshot(page, &ink()).expect("a snapshot").nodes[0].node.clone();
    assert_eq!(back.frame_source, lognotes_core::board::FrameSource::Derived);
}

#[test]
fn deleting_an_owned_block_removes_its_card_and_undo_brings_both_back() {
    let mut store = store();
    let page = board(&mut store, "Board");
    let block = store
        .add_owned_card(page, None, None, "owned", Rect::new(0.0, 0.0, 240.0, 60.0))
        .expect("a card");
    store.delete_block(block).expect("delete");
    assert!(store.board_snapshot(page, &ink()).expect("a snapshot").nodes.is_empty());
    store.undo().expect("undo");
    assert_eq!(store.board_snapshot(page, &ink()).expect("a snapshot").nodes.len(), 1);
    assert_eq!(store.page_blocks(page).expect("blocks").len(), 1);
}

#[test]
fn deleting_a_portal_source_detaches_the_card_and_undo_reattaches_it() {
    let mut store = store();
    let page = board(&mut store, "Board");
    let source = source_block(&mut store);
    let node = store
        .add_portal(page, source, Rect::new(300.0, 100.0, 240.0, 60.0))
        .expect("a portal");
    store.delete_block(source).expect("delete");
    let detached = store.board_snapshot(page, &ink()).expect("a snapshot");
    let row = detached
        .nodes
        .iter()
        .find(|row| row.node.id == node)
        .expect("the detached card");
    assert!(row.missing);
    store.undo().expect("undo");
    let attached = store.board_snapshot(page, &ink()).expect("a snapshot");
    let row = attached
        .nodes
        .iter()
        .find(|row| row.node.id == node)
        .expect("the attached card");
    assert!(!row.missing);
}

#[test]
fn a_board_page_delete_restores_the_board_and_its_nodes() {
    let mut store = store();
    let page = board(&mut store, "Board");
    store
        .add_shape(page, ShapeKind::Diamond, Rect::new(0.0, 0.0, 120.0, 80.0))
        .expect("a shape");
    let page_row = store.page(page).expect("the page");
    store.delete_page(page_row.id).expect("delete");
    assert!(store.board_of_page(page).expect("a lookup").is_none());
    store.undo().expect("undo");
    assert!(store.board_of_page(page).expect("a lookup").is_some());
    assert_eq!(store.board_snapshot(page, &ink()).expect("a snapshot").nodes.len(), 1);
}

#[test]
fn an_edge_label_and_style_are_one_undo_each() {
    let mut store = store();
    let page = board(&mut store, "Board");
    let a = store
        .add_shape(page, ShapeKind::Rect, Rect::new(0.0, 0.0, 120.0, 80.0))
        .expect("a");
    let b = store
        .add_shape(page, ShapeKind::Rect, Rect::new(300.0, 0.0, 120.0, 80.0))
        .expect("b");
    let edge = store.add_edge(page, a, b).expect("an edge");
    store.set_edge_label(edge, "depends on").expect("a label");
    assert_eq!(
        store.board_snapshot(page, &ink()).expect("a snapshot").edges[0]
            .edge
            .label,
        "depends on"
    );
    store.undo().expect("undo");
    assert_eq!(
        store.board_snapshot(page, &ink()).expect("a snapshot").edges[0]
            .edge
            .label,
        ""
    );
    assert!(store.set_edge_label(edge, &"x".repeat(121)).is_err());
}

#[test]
fn arrange_returns_owned_cards_to_the_derived_layout_and_leaves_a_shape() {
    let mut store = store();
    let page = board(&mut store, "Board");
    let block = store
        .add_owned_card(page, None, None, "owned", Rect::new(0.0, 0.0, 240.0, 60.0))
        .expect("a card");
    let shape = store
        .add_shape(page, ShapeKind::Rect, Rect::new(900.0, 900.0, 120.0, 80.0))
        .expect("a shape");
    let node = store.board_snapshot(page, &ink()).expect("a snapshot").nodes[0].node.id;
    store
        .set_frames(&[(node, Rect::new(400.0, 200.0, 240.0, 60.0))])
        .expect("a move");
    assert_eq!(store.arrange_board(page).expect("arrange"), 1);
    let snapshot = store.board_snapshot(page, &ink()).expect("a snapshot");
    let card = snapshot
        .nodes
        .iter()
        .find(|row| row.node.own_block_id == Some(block))
        .expect("the card");
    assert_eq!(
        card.node.frame_source,
        lognotes_core::board::FrameSource::Derived
    );
    let shape_row = snapshot
        .nodes
        .iter()
        .find(|row| row.node.id == shape)
        .expect("the shape");
    assert_eq!(shape_row.node.x, 900.0);
}

#[test]
fn the_schema_refuses_a_card_with_text() {
    let path = temp_database("card-text");
    {
        let mut store = Store::open(&path).expect("a store");
        let page = store.create_board("Board").expect("a board").id;
        store
            .add_owned_card(page, None, None, "card", Rect::new(0.0, 0.0, 120.0, 80.0))
            .expect("a card");
    }
    let conn = Connection::open(&path).expect("a connection");
    assert!(
        conn.execute("UPDATE node SET text = 'not allowed' WHERE kind = 'card'", [])
            .is_err(),
        "a card cannot store text"
    );
    let _ = std::fs::remove_dir_all(path.parent().expect("a parent"));
}

#[test]
fn the_schema_refuses_a_cross_board_edge_and_a_self_edge() {
    let path = temp_database("edge-rules");
    let (a, b) = {
        let mut store = Store::open(&path).expect("a store");
        let a_page = store.create_board("A").expect("a board").id;
        let b_page = store.create_board("B").expect("a board").id;
        let a = store
            .add_shape(a_page, ShapeKind::Rect, Rect::new(0.0, 0.0, 120.0, 80.0))
            .expect("a");
        let b = store
            .add_shape(b_page, ShapeKind::Rect, Rect::new(0.0, 0.0, 120.0, 80.0))
            .expect("b");
        (a, b)
    };
    let conn = Connection::open(&path).expect("a connection");
    let now = "2026-12-09T00:00:00Z";
    assert!(
        conn.execute(
            "INSERT INTO edge (id, board_id, from_node, to_node, label, style, arrow, created_at, updated_at)
             VALUES (1, 1, ?1, ?1, '', 'solid', 'end', ?2, ?2)",
            rusqlite::params![a, now],
        )
        .is_err(),
        "a self-edge is a CHECK failure"
    );
    assert!(
        conn.execute(
            "INSERT INTO edge (id, board_id, from_node, to_node, label, style, arrow, created_at, updated_at)
             VALUES (2, 2, ?1, ?2, '', 'solid', 'end', ?3, ?3)",
            rusqlite::params![a, b, now],
        )
        .is_err(),
        "an edge between different boards is a composite foreign-key failure"
    );
    let _ = std::fs::remove_dir_all(path.parent().expect("a parent"));
}

#[test]
fn the_schema_refuses_a_board_on_a_journal_day() {
    let path = temp_database("journal-board");
    {
        let mut store = Store::open(&path).expect("a store");
        store
            .ensure_journal_page("2026-12-09")
            .expect("a journal day");
    }
    let conn = Connection::open(&path).expect("a connection");
    let now = "2026-12-09T00:00:00Z";
    assert!(
        conn.execute(
            "INSERT INTO board (page_id, background, created_at, updated_at)
             SELECT id, 'grid', ?1, ?1 FROM page WHERE kind = 'journal'",
            [now],
        )
        .is_err(),
        "the board_named_page trigger refuses a journal day"
    );
    let _ = std::fs::remove_dir_all(path.parent().expect("a parent"));
}
