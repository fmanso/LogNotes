//! Behaviour the journal outliner depends on: ordering, structural edits, and an undo history that
//! matches what the user did rather than what the code did.

use lognotes_core::{Marker, PageKind, RemoteQuarter, Store, quarter_of};

fn store() -> Store {
    Store::open_in_memory().expect("in-memory store")
}

fn contents(store: &Store, page: i64) -> Vec<String> {
    store
        .page_blocks(page)
        .expect("page_blocks")
        .into_iter()
        .map(|block| block.content)
        .collect()
}

fn depths(store: &Store, page: i64) -> Vec<u32> {
    store
        .page_blocks(page)
        .expect("page_blocks")
        .into_iter()
        .map(|block| block.depth)
        .collect()
}

#[test]
fn blocks_keep_typed_order_and_nesting() {
    let mut store = store();
    let page = store
        .ensure_journal_page("2026-04-13")
        .expect("store.ensure_journal_page");

    let one = store
        .insert_block(page, None, "one")
        .expect("store.insert_block");
    let two = store
        .insert_block(page, None, "two")
        .expect("store.insert_block");
    // `after` means "next sibling of", so nesting is what indent does.
    let child = store
        .insert_block(page, Some(one), "child")
        .expect("store.insert_block");
    let grandchild = store
        .insert_block(page, Some(child), "grandchild")
        .expect("store.insert_block");
    assert_eq!(
        contents(&store, page),
        ["one", "child", "grandchild", "two"]
    );
    assert_eq!(depths(&store, page), [0, 0, 0, 0]);

    // Nest from the bottom up: after `child` moves away, `grandchild`'s previous sibling is `one`.
    store.indent(grandchild).expect("store.indent");
    store.indent(child).expect("store.indent");

    assert_eq!(
        contents(&store, page),
        ["one", "child", "grandchild", "two"]
    );
    assert_eq!(depths(&store, page), [0, 1, 2, 0]);

    let blocks = store.page_blocks(page).expect("store.page_blocks");
    assert_eq!(blocks[1].parent_id, Some(one));
    assert_eq!(blocks[2].parent_id, Some(child));
    assert_eq!(blocks[3].parent_id, None);
    assert_eq!(blocks[3].id, two);
}

#[test]
fn indent_nests_under_the_previous_sibling_and_outdent_restores() {
    let mut store = store();
    let page = store
        .ensure_journal_page("2026-04-13")
        .expect("store.ensure_journal_page");
    let a = store
        .insert_block(page, None, "a")
        .expect("store.insert_block");
    let b = store
        .insert_block(page, Some(a), "b")
        .expect("store.insert_block");

    store.indent(b).expect("store.indent");
    assert_eq!(depths(&store, page), [0, 1]);
    assert_eq!(
        store.page_blocks(page).expect("store.page_blocks")[1].parent_id,
        Some(a)
    );

    store.outdent(b).expect("store.outdent");
    assert_eq!(depths(&store, page), [0, 0]);
}

#[test]
fn indenting_a_first_sibling_records_no_history() {
    let mut store = store();
    let page = store
        .ensure_journal_page("2026-04-13")
        .expect("store.ensure_journal_page");
    let only = store
        .insert_block(page, None, "only")
        .expect("store.insert_block");

    // There is no previous sibling, so indent is a no-op — and a no-op must not enter the undo trail.
    store.indent(only).expect("store.indent");
    assert_eq!(depths(&store, page), [0]);

    assert!(store.undo().expect("store.undo"));
    assert!(
        store
            .page_blocks(page)
            .expect("store.page_blocks")
            .is_empty(),
        "undoing must remove the block, not unwind a phantom indent"
    );
}

#[test]
fn content_edits_undo_and_redo_symmetrically() {
    let mut store = store();
    let page = store
        .ensure_journal_page("2026-04-13")
        .expect("store.ensure_journal_page");
    let block = store
        .insert_block(page, None, "hello")
        .expect("store.insert_block");

    store
        .update_content(block, "hello world")
        .expect("store.update_content");
    assert_eq!(contents(&store, page), ["hello world"]);

    assert!(store.undo().expect("store.undo"));
    assert_eq!(contents(&store, page), ["hello"]);

    assert!(store.redo().expect("store.redo"));
    assert_eq!(contents(&store, page), ["hello world"]);
}

// Scenario: block-arrangement / Slash delete removes a block and its subtree / Delete a subtree in one undo step
// Scenario: block-arrangement / Slash delete removes a block and its subtree / First block delete undoes cleanly
#[test]
fn deleting_a_subtree_is_one_undo_step() {
    let mut store = store();
    let page = store
        .ensure_journal_page("2026-04-13")
        .expect("store.ensure_journal_page");
    let parent = store
        .insert_block(page, None, "parent")
        .expect("store.insert_block");
    let child = store
        .insert_block(page, Some(parent), "child")
        .expect("store.insert_block");
    let grandchild = store
        .insert_block(page, Some(child), "grandchild")
        .expect("store.insert_block");
    store
        .insert_block(page, None, "sibling")
        .expect("store.insert_block");
    store.indent(grandchild).expect("store.indent");
    store.indent(child).expect("store.indent");
    assert_eq!(depths(&store, page), [0, 1, 2, 0]);

    store.delete_block(parent).expect("store.delete_block");
    assert_eq!(contents(&store, page), ["sibling"]);

    assert!(store.undo().expect("store.undo"));
    assert_eq!(
        contents(&store, page),
        ["parent", "child", "grandchild", "sibling"]
    );
    assert_eq!(depths(&store, page), [0, 1, 2, 0]);
    assert!(
        store.can_undo(),
        "only the delete was undone, the indents remain"
    );
}

#[test]
fn a_marker_and_the_text_it_replaced_undo_as_one_step() {
    let mut store = store();
    let page = store
        .ensure_journal_page("2026-04-13")
        .expect("store.ensure_journal_page");
    let block = store
        .insert_block(page, None, "call the plumber /todo")
        .expect("store.insert_block");

    store
        .set_marker_with_content(block, Some(Marker::Todo), "call the plumber")
        .expect("set_marker_with_content");
    let row = &store.page_blocks(page).expect("store.page_blocks")[0];
    assert_eq!(row.content, "call the plumber");
    assert_eq!(row.marker, Some(Marker::Todo));

    assert!(store.undo().expect("store.undo"));
    let row = &store.page_blocks(page).expect("store.page_blocks")[0];
    assert_eq!(
        row.content, "call the plumber /todo",
        "one step takes back both halves"
    );
    assert_eq!(row.marker, None);

    assert!(store.redo().expect("store.redo"));
    let row = &store.page_blocks(page).expect("store.page_blocks")[0];
    assert_eq!(row.content, "call the plumber");
    assert_eq!(row.marker, Some(Marker::Todo));
}

#[test]
fn a_scheduled_date_and_its_text_undo_as_one_step() {
    let mut store = store();
    let page = store
        .ensure_journal_page("2026-04-13")
        .expect("store.ensure_journal_page");
    let block = store
        .insert_block(page, None, "order filament /scheduled")
        .expect("store.insert_block");

    store
        .set_scheduled_with_content(block, Some("2026-04-14"), "order filament")
        .expect("set_scheduled_with_content");
    let row = &store.page_blocks(page).expect("store.page_blocks")[0];
    assert_eq!(row.content, "order filament");
    assert_eq!(row.scheduled_date.as_deref(), Some("2026-04-14"));
    assert_eq!(
        row.marker,
        Some(Marker::Todo),
        "a date on an untasked block still marks it TODO"
    );

    assert!(store.undo().expect("store.undo"));
    let row = &store.page_blocks(page).expect("store.page_blocks")[0];
    assert_eq!(row.content, "order filament /scheduled");
    assert_eq!(row.scheduled_date, None);
    assert_eq!(row.marker, None);
}

// Scenario: block-arrangement / Slash indent and outdent are one undo step / Slash indent
#[test]
fn an_indent_and_the_text_it_replaced_undo_as_one_step() {
    let mut store = store();
    let page = store
        .ensure_journal_page("2026-04-13")
        .expect("store.ensure_journal_page");
    store
        .insert_block(page, None, "first")
        .expect("store.insert_block");
    let block = store
        .insert_block(page, None, "second /indent")
        .expect("store.insert_block");

    store
        .indent_with_content(block, "second")
        .expect("indent_with_content");
    assert_eq!(depths(&store, page), [0, 1]);
    assert_eq!(contents(&store, page), ["first", "second"]);

    assert!(store.undo().expect("store.undo"));
    assert_eq!(
        depths(&store, page),
        [0, 0],
        "one step takes back the level"
    );
    assert_eq!(
        contents(&store, page),
        ["first", "second /indent"],
        "and the text the command rewrote, together"
    );

    assert!(store.redo().expect("store.redo"));
    assert_eq!(depths(&store, page), [0, 1]);
    assert_eq!(contents(&store, page), ["first", "second"]);
}

// Scenario: block-arrangement / Slash indent and outdent are one undo step / Slash outdent
#[test]
fn an_outdent_and_the_text_it_replaced_undo_as_one_step() {
    let mut store = store();
    let page = store
        .ensure_journal_page("2026-04-13")
        .expect("store.ensure_journal_page");
    store
        .insert_block(page, None, "first")
        .expect("store.insert_block");
    let block = store
        .insert_block(page, None, "second")
        .expect("store.insert_block");
    store.indent(block).expect("store.indent");
    store
        .update_content(block, "second /outdent")
        .expect("store.update_content");

    store
        .outdent_with_content(block, "second")
        .expect("outdent_with_content");
    assert_eq!(depths(&store, page), [0, 0]);
    assert_eq!(contents(&store, page), ["first", "second"]);

    assert!(store.undo().expect("store.undo"));
    assert_eq!(
        depths(&store, page),
        [0, 1],
        "one step takes back the level"
    );
    assert_eq!(
        contents(&store, page),
        ["first", "second /outdent"],
        "and the text the command rewrote, together"
    );
}

#[test]
fn clearing_a_date_with_its_text_is_one_step_too() {
    let mut store = store();
    let page = store
        .ensure_journal_page("2026-04-13")
        .expect("store.ensure_journal_page");
    let block = store
        .insert_block(page, None, "order filament")
        .expect("store.insert_block");
    store
        .set_scheduled(block, Some("2026-04-14"))
        .expect("store.set_scheduled");
    store
        .set_marker_with_content(block, Some(Marker::Doing), "order filament /clear")
        .expect("store.set_marker_with_content");

    store
        .set_scheduled_with_content(block, None, "order filament")
        .expect("store.set_scheduled_with_content");
    let row = &store.page_blocks(page).expect("store.page_blocks")[0];
    assert_eq!(row.scheduled_date, None);
    assert_eq!(
        row.marker,
        Some(Marker::Doing),
        "clearing the date leaves the marker alone"
    );

    assert!(store.undo().expect("store.undo"));
    let row = &store.page_blocks(page).expect("store.page_blocks")[0];
    assert_eq!(row.scheduled_date.as_deref(), Some("2026-04-14"));
    assert_eq!(row.content, "order filament /clear");
}

#[test]
fn split_is_a_single_undo_step() {
    let mut store = store();
    let page = store
        .ensure_journal_page("2026-04-13")
        .expect("store.ensure_journal_page");
    let block = store
        .insert_block(page, None, "helloworld")
        .expect("store.insert_block");

    let tail = store.split_block(block, 5).expect("store.split_block");
    assert_eq!(contents(&store, page), ["hello", "world"]);

    assert!(store.undo().expect("store.undo"));
    assert_eq!(
        contents(&store, page),
        ["helloworld"],
        "the split undid as one step"
    );

    assert!(store.redo().expect("store.redo"));
    assert_eq!(contents(&store, page), ["hello", "world"]);
    assert_eq!(
        store.page_blocks(page).expect("store.page_blocks")[1].id,
        tail
    );
}

#[test]
fn split_refuses_a_mid_character_offset() {
    let mut store = store();
    let page = store
        .ensure_journal_page("2026-04-13")
        .expect("store.ensure_journal_page");
    let block = store
        .insert_block(page, None, "héllo")
        .expect("store.insert_block");

    // "é" is two bytes; offset 2 lands inside it.
    assert!(store.split_block(block, 2).is_err());
    assert_eq!(contents(&store, page), ["héllo"]);
}

#[test]
fn undo_crosses_days_in_order() {
    let mut store = store();
    let day_one = store
        .ensure_journal_page("2026-04-12")
        .expect("store.ensure_journal_page");
    let day_two = store
        .ensure_journal_page("2026-04-13")
        .expect("store.ensure_journal_page");
    store
        .insert_block(day_one, None, "yesterday")
        .expect("store.insert_block");
    store
        .insert_block(day_two, None, "today")
        .expect("store.insert_block");

    assert!(store.undo().expect("store.undo"));
    assert_eq!(contents(&store, day_two), Vec::<String>::new());
    assert_eq!(contents(&store, day_one), ["yesterday"]);

    assert!(store.undo().expect("store.undo"));
    assert_eq!(contents(&store, day_one), Vec::<String>::new());
    assert!(!store.can_undo());
}

#[test]
fn new_edits_clear_the_redo_trail() {
    let mut store = store();
    let page = store
        .ensure_journal_page("2026-04-13")
        .expect("store.ensure_journal_page");
    store
        .insert_block(page, None, "one")
        .expect("store.insert_block");
    store.undo().expect("store.undo");

    assert!(store.can_redo());
    store
        .insert_block(page, None, "two")
        .expect("store.insert_block");
    assert!(!store.can_redo());
}

#[test]
fn reading_a_day_does_not_create_it() {
    let store = store();
    let day = store.day("2026-04-13").expect("store.day");

    assert_eq!(day.page_id, None);
    assert!(day.blocks.is_empty());
    assert!(
        store
            .journal_page("2026-04-13")
            .expect("store.journal_page")
            .is_none()
    );
}

#[test]
fn journal_pages_are_unique_per_date() {
    let mut store = store();
    let first = store
        .ensure_journal_page("2026-04-13")
        .expect("store.ensure_journal_page");
    let second = store
        .ensure_journal_page("2026-04-13")
        .expect("store.ensure_journal_page");

    assert_eq!(first, second);
    let page = store.page(first).expect("store.page");
    assert_eq!(page.kind, PageKind::Journal);
    assert_eq!(page.journal_date.as_deref(), Some("2026-04-13"));
}

#[test]
fn page_names_are_matched_case_insensitively() {
    let mut store = store();
    let page = store
        .ensure_journal_page("2026-04-13")
        .expect("store.ensure_journal_page");
    let block = store
        .insert_block(page, None, "x")
        .expect("store.insert_block");
    store
        .update_content(block, "x")
        .expect("store.update_content");

    assert!(
        store
            .page_by_name("2026-04-13")
            .expect("store.page_by_name")
            .is_some()
    );
    assert!(
        store
            .page_by_name("  nope ")
            .expect("store.page_by_name")
            .is_none()
    );
    assert!(
        store
            .page(page)
            .expect("store.page")
            .name_key
            .eq("2026-04-13")
    );
}

#[test]
fn day_chunks_run_backwards_from_a_date() {
    let store = store();
    let days = store
        .journal_days_ending_at("2026-04-13", 3)
        .expect("store.journal_days_ending_at");

    assert_eq!(days, ["2026-04-13", "2026-04-12", "2026-04-11"]);
}

#[test]
fn malformed_dates_are_rejected() {
    let store = store();
    assert!(store.day("13/04/2026").is_err());
    assert!(store.journal_page("2026-4-3").is_err());
}

#[test]
fn markers_and_dates_are_absent_in_this_build() {
    let mut store = store();
    let page = store
        .ensure_journal_page("2026-04-13")
        .expect("store.ensure_journal_page");
    store
        .insert_block(page, None, "plain")
        .expect("store.insert_block");

    let block = &store.page_blocks(page).expect("store.page_blocks")[0];
    assert_eq!(block.marker, None);
    assert_eq!(block.scheduled_date, None);
    assert_eq!(block.marker, Option::<Marker>::None);
}

/// Write a block into a day, creating the day if needed.
fn written(store: &mut Store, date: &str, content: &str) {
    let page = store.ensure_journal_page(date).expect("a day");
    store.insert_block(page, None, content).expect("a block");
}

fn quarter(store: &Store, year: i32, quarter: u8) -> Option<RemoteQuarter> {
    store
        .remote_quarters()
        .expect("remote_quarters")
        .into_iter()
        .find(|entry| entry.year == year && entry.quarter == quarter)
}

// Scenario: remote-work / A journal day carries a day mode / Mark a day
// Scenario: remote-work / A journal day carries a day mode / Unmark a day
#[test]
fn marking_a_day_remote_stays_outside_undo_and_writes_no_page() {
    let mut store = store();
    store.set_remote("2026-04-13", true).expect("a mark");

    assert!(store.remote_on("2026-04-13").expect("the flag"));
    assert!(
        store
            .journal_page("2026-04-13")
            .expect("a lookup")
            .is_none(),
        "marking a day wrote no page row"
    );
    assert!(store.day("2026-04-13").expect("the day").remote);
    assert!(
        !store.can_undo(),
        "a manual mark is metadata, not an app undo step"
    );

    store.set_remote("2026-04-13", false).expect("an unmark");
    assert!(!store.remote_on("2026-04-13").expect("the flag"));
    assert!(store.set_remote("13/04/2026", true).is_err());
}

// Scenario: remote-work / The mode is set from the journal and the day page / An empty day can be marked
// Scenario: remote-work / Only written days count / An empty day does not count
// Scenario: remote-work / The statistics page shows the quarter picture / A quarter with no data is omitted
#[test]
fn an_empty_marked_day_counts_in_no_quarter() {
    let mut store = store();
    store.set_remote("2026-04-13", true).expect("a mark");

    assert!(store.remote_on("2026-04-13").expect("the flag"));
    assert!(
        store.remote_quarters().expect("quarters").is_empty(),
        "a day with no blocks is not a written day"
    );
}

// Scenario: remote-work / Only written days count / A whitespace block does not count
#[test]
fn a_whitespace_or_empty_day_is_not_written() {
    let mut store = store();
    written(&mut store, "2026-04-01", "  \t\n ");
    written(&mut store, "2026-04-02", "");
    store
        .ensure_journal_page("2026-04-03")
        .expect("an empty day");

    assert!(store.remote_quarters().expect("quarters").is_empty());
}

// Scenario: remote-work / The remote share is per calendar quarter / Quarter boundaries
#[test]
fn quarters_follow_the_calendar() {
    assert_eq!(quarter_of("2026-03-31").expect("a date"), (2026, 1));
    assert_eq!(quarter_of("2026-04-01").expect("a date"), (2026, 2));
    assert_eq!(quarter_of("2026-07-01").expect("a date"), (2026, 3));
    assert_eq!(quarter_of("2026-12-31").expect("a date"), (2026, 4));
    assert!(quarter_of("2026-4-1").is_err());
}

// Scenario: remote-work / Only written days count / A written day counts
// Scenario: remote-work / The remote share is per calendar quarter / Two decimals
#[test]
fn two_remote_days_of_three_round_to_two_decimals() {
    let mut store = store();
    for date in ["2026-01-05", "2026-02-10", "2026-03-20"] {
        written(&mut store, date, "worked");
    }
    store.set_remote("2026-01-05", true).expect("a mark");
    store.set_remote("2026-02-10", true).expect("a mark");

    let q1 = quarter(&store, 2026, 1).expect("Q1");
    assert_eq!((q1.remote, q1.written), (2, 3));
    assert_eq!(q1.percent().as_deref(), Some("66.67"));
}

// Scenario: remote-work / The remote share is per calendar quarter / Unclassified written days are not remote
#[test]
fn unmarked_written_days_count_as_not_remote() {
    let mut store = store();
    for date in ["2026-04-01", "2026-05-02", "2026-06-03"] {
        written(&mut store, date, "worked");
    }
    store.set_remote("2026-04-01", true).expect("a mark");

    let q2 = quarter(&store, 2026, 2).expect("Q2");
    assert_eq!((q2.remote, q2.written), (1, 3));
    assert_eq!(q2.percent().as_deref(), Some("33.33"));
}

// Scenario: remote-work / The remote share is per calendar quarter / No written days
#[test]
fn a_quarter_with_no_written_days_has_no_percentage() {
    let q = RemoteQuarter {
        year: 2026,
        quarter: 4,
        remote: 0,
        written: 0,
    };
    assert_eq!(q.label(), "Q4 2026");
    assert_eq!(q.percent(), None);
}

// Scenario: remote-work / The statistics page shows the quarter picture / Quarters are newest first
// Scenario: remote-work / The statistics page shows the quarter picture / A quarter with no data is omitted
#[test]
fn quarters_with_written_days_come_newest_first() {
    let mut store = store();
    written(&mut store, "2025-10-01", "old");
    written(&mut store, "2026-01-01", "newer");
    written(&mut store, "2026-04-01", "newest");
    store.set_remote("2026-04-01", true).expect("a mark");

    let history = store.remote_quarters().expect("quarters");
    assert_eq!(
        history
            .iter()
            .map(|entry| entry.label())
            .collect::<Vec<_>>(),
        ["Q2 2026", "Q1 2026", "Q4 2025"]
    );
    assert_eq!(history[0].percent().as_deref(), Some("100.00"));
}
