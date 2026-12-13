//! Behaviour the journal outliner depends on: ordering, structural edits, and an undo history that
//! matches what the user did rather than what the code did.

use lognotes_core::{
    DayMode, Marker, PageKind, RemoteCalendar, RemoteCalendarDay, RemoteQuarter, Store, quarter_of,
};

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
    quarter_at(store, year, quarter, "2026-12-31")
}

fn quarter_at(store: &Store, year: i32, quarter: u8, today: &str) -> Option<RemoteQuarter> {
    store
        .remote_quarters(today)
        .expect("remote_quarters")
        .into_iter()
        .find(|entry| entry.year == year && entry.quarter == quarter)
}

// Scenario: remote-work / A journal day carries a day mode / Mark a day
// Scenario: remote-work / A journal day carries a day mode / Mark a day office
// Scenario: remote-work / A journal day carries a day mode / Toggle a day
#[test]
fn marking_a_day_stays_outside_undo_and_writes_no_page() {
    let mut store = store();
    store
        .set_day_mode("2026-04-13", Some(DayMode::Remote))
        .expect("a mark");

    assert_eq!(
        store.day_mode("2026-04-13").expect("the mode"),
        Some(DayMode::Remote)
    );
    assert!(
        store
            .journal_page("2026-04-13")
            .expect("a lookup")
            .is_none(),
        "marking a day wrote no page row"
    );
    assert_eq!(
        store.day("2026-04-13").expect("the day").mode,
        Some(DayMode::Remote)
    );
    assert!(
        !store.can_undo(),
        "a manual mark is metadata, not an app undo step"
    );

    store
        .set_day_mode("2026-04-13", Some(DayMode::Office))
        .expect("an office mark");
    assert_eq!(
        store.day_mode("2026-04-13").expect("the mode"),
        Some(DayMode::Office),
        "one mode per day: office replaces remote outright"
    );

    store.set_day_mode("2026-04-13", None).expect("an unmark");
    assert_eq!(
        store.day_mode("2026-04-13").expect("the mode"),
        None,
        "cleared is no saved mode"
    );
    assert!(
        store
            .set_day_mode("13/04/2026", Some(DayMode::Remote))
            .is_err()
    );
    assert!(store.day_mode("2026-4-3").is_err());
}

// Scenario: remote-work / The mode is set from the journal and the day page / An empty day can be marked
// Scenario: remote-work / Only written days count / An empty day does not count
// Scenario: remote-work / The statistics page shows the quarter picture / A quarter with no data is omitted
#[test]
fn an_empty_marked_day_counts_in_no_quarter() {
    let mut store = store();
    store
        .set_day_mode("2026-04-13", Some(DayMode::Remote))
        .expect("a mark");

    assert_eq!(
        store.day_mode("2026-04-13").expect("the mode"),
        Some(DayMode::Remote)
    );
    assert!(
        store
            .remote_quarters("2026-04-13")
            .expect("quarters")
            .is_empty(),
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

    assert!(
        store
            .remote_quarters("2026-12-31")
            .expect("quarters")
            .is_empty()
    );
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
    store
        .set_day_mode("2026-01-05", Some(DayMode::Remote))
        .expect("a mark");
    store
        .set_day_mode("2026-02-10", Some(DayMode::Remote))
        .expect("a mark");

    let q1 = quarter(&store, 2026, 1).expect("Q1");
    assert_eq!((q1.remote, q1.office, q1.written), (2, 1, 3));
    assert_eq!(q1.percent().as_deref(), Some("66.67"));
}

// Scenario: remote-work / The remote share is per calendar quarter / Written days without a mode are not remote
#[test]
fn written_days_without_a_mode_count_as_office_not_remote() {
    let mut store = store();
    for date in ["2026-04-01", "2026-05-02", "2026-06-03"] {
        written(&mut store, date, "worked");
    }
    store
        .set_day_mode("2026-04-01", Some(DayMode::Remote))
        .expect("a mark");

    let q2 = quarter(&store, 2026, 2).expect("Q2");
    assert_eq!((q2.remote, q2.office, q2.written), (1, 2, 3));
    assert_eq!(q2.percent().as_deref(), Some("33.33"));
}

// Scenario: remote-work / The remote share is per calendar quarter / No written days
#[test]
fn a_quarter_with_no_written_days_has_no_percentage() {
    let q = RemoteQuarter {
        year: 2026,
        quarter: 4,
        remote: 0,
        office: 0,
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
    store
        .set_day_mode("2026-04-01", Some(DayMode::Remote))
        .expect("a mark");

    let history = store.remote_quarters("2026-12-31").expect("quarters");
    assert_eq!(
        history
            .iter()
            .map(|entry| entry.label())
            .collect::<Vec<_>>(),
        ["Q2 2026", "Q1 2026", "Q4 2025"]
    );
    assert_eq!(history[0].percent().as_deref(), Some("100.00"));
}

// Scenario: remote-work / Only written days count / Written days without a mode count as office
#[test]
fn a_quarter_splits_its_written_days_by_mode() {
    let mut store = store();
    for date in ["2026-04-01", "2026-04-02", "2026-04-03"] {
        written(&mut store, date, "worked");
    }
    store
        .set_day_mode("2026-04-01", Some(DayMode::Remote))
        .expect("a remote mark");
    store
        .set_day_mode("2026-04-02", Some(DayMode::Office))
        .expect("an office mark");

    let q2 = quarter(&store, 2026, 2).expect("Q2");
    assert_eq!(
        (q2.remote, q2.office, q2.written),
        (1, 2, 3),
        "explicit office is office, and the written day with no saved mode counts as office too"
    );
    assert_eq!(
        q2.remote + q2.office,
        q2.written,
        "the two effective modes are the whole written count"
    );
    assert_eq!(q2.percent().as_deref(), Some("33.33"));
}

// Scenario: remote-work / Only written days count / A future written day is not in the fact yet
// Scenario: remote-work / A journal day carries a day mode / The date interprets the mode
#[test]
fn a_future_written_day_enters_the_fact_on_its_date() {
    let mut store = store();
    written(&mut store, "2026-04-09", "done");
    written(&mut store, "2026-04-11", "written ahead");
    store
        .set_day_mode("2026-04-09", Some(DayMode::Remote))
        .expect("a mark");
    store
        .set_day_mode("2026-04-11", Some(DayMode::Remote))
        .expect("a plan");

    let before = quarter_at(&store, 2026, 2, "2026-04-10").expect("Q2 before");
    assert_eq!(
        (before.remote, before.written),
        (1, 1),
        "tomorrow's written-ahead day is planned, not done, so the fact excludes it"
    );
    let on_the_day = quarter_at(&store, 2026, 2, "2026-04-11").expect("Q2 on the day");
    assert_eq!(
        (on_the_day.remote, on_the_day.written),
        (2, 2),
        "on its date the planned day counts as done, unchanged"
    );
}

// Scenario: remote-work / The current quarter has a forecast / A written-ahead future day is counted once
// Scenario: remote-work / The current quarter has a forecast / Today is not counted twice
// Scenario: remote-work / The current quarter has a forecast / Forecast percent is over known days
#[test]
fn the_forecast_counts_each_known_day_once() {
    let mut store = store();
    // Written up to today (2026-04-10): 04-08 remote, 04-09 office, today remote.
    written(&mut store, "2026-04-08", "worked");
    written(&mut store, "2026-04-09", "worked");
    written(&mut store, "2026-04-10", "today");
    store
        .set_day_mode("2026-04-08", Some(DayMode::Remote))
        .expect("a mark");
    store
        .set_day_mode("2026-04-09", Some(DayMode::Office))
        .expect("a mark");
    // Today is marked as well as written: still one known day, in the written half only.
    store
        .set_day_mode("2026-04-10", Some(DayMode::Remote))
        .expect("today's mark");
    // A future day already written into, marked remote: known once, planned once.
    written(&mut store, "2026-04-12", "written ahead");
    store
        .set_day_mode("2026-04-12", Some(DayMode::Remote))
        .expect("a plan");
    // A future day with no blocks, marked office: known through its mode alone.
    store
        .set_day_mode("2026-04-13", Some(DayMode::Office))
        .expect("a plan");
    // A future day written into but unmarked is not known at all.
    written(&mut store, "2026-04-14", "written ahead, unmarked");

    let forecast = store.remote_forecast("2026-04-10").expect("the forecast");
    assert_eq!(forecast.label(), "Q2 2026");
    assert_eq!(
        (forecast.remote, forecast.office, forecast.known),
        (3, 2, 5),
        "remote: 04-08, today, and the written-ahead 04-12 counted once; office: 04-09 and the \
         planned 04-13; the unmarked written-ahead 04-14 is not known"
    );
    assert_eq!(
        (forecast.planned_remote, forecast.planned_office),
        (1, 1),
        "only the future part is planned: 04-12 and 04-13"
    );
    assert_eq!(
        forecast.percent().as_deref(),
        Some("60.00"),
        "3 remote of 5 known days — the denominator is the known set, future days included"
    );
}

// Scenario: remote-work / The current quarter has a forecast / Forecast percent is over known days
// Scenario: remote-work / The current quarter has a forecast / A future day without a mode is office by default but unmarked
#[test]
fn written_days_without_a_mode_are_effective_office_in_the_forecast() {
    let mut store = store();
    // Up to today (2026-04-10): 3 remote, 1 explicit office, and today written with no saved mode.
    for date in ["2026-04-06", "2026-04-07", "2026-04-08"] {
        written(&mut store, date, "worked");
        store
            .set_day_mode(date, Some(DayMode::Remote))
            .expect("a mark");
    }
    written(&mut store, "2026-04-09", "worked");
    store
        .set_day_mode("2026-04-09", Some(DayMode::Office))
        .expect("a mark");
    written(&mut store, "2026-04-10", "today, unmarked");
    // Future days with no saved mode — one written ahead, one untouched — are effective office by
    // default but unmarked: they add to neither `known` nor `planned_office`.
    written(&mut store, "2026-04-11", "written ahead, unmarked");

    let forecast = store.remote_forecast("2026-04-10").expect("the forecast");
    assert_eq!(
        (forecast.remote, forecast.office, forecast.known),
        (3, 2, 5),
        "office is the explicit office day plus today's written day with no saved mode"
    );
    assert_eq!(
        forecast.remote + forecast.office,
        forecast.known,
        "known is remote plus office"
    );
    assert_eq!(
        (forecast.planned_remote, forecast.planned_office),
        (0, 0),
        "a future day with no saved mode is not planned office until explicitly marked"
    );
    assert_eq!(forecast.percent().as_deref(), Some("60.00"));
}

// Scenario: remote-work / The current quarter has a forecast / Remaining unmarked days are calendar days
#[test]
fn remaining_unmarked_days_are_the_calendar_left_in_the_quarter() {
    let mut store = store();
    // 2026-03-22 is 9 calendar days before Q1 ends on 2026-03-31.
    store
        .set_day_mode("2026-03-25", Some(DayMode::Remote))
        .expect("a plan");
    store
        .set_day_mode("2026-03-30", Some(DayMode::Office))
        .expect("a plan");
    store
        .set_day_mode("2026-03-31", Some(DayMode::Remote))
        .expect("a plan on the last day");
    // Next quarter's plan is not this quarter's remaining day.
    store
        .set_day_mode("2026-04-01", Some(DayMode::Remote))
        .expect("next quarter's plan");

    let forecast = store.remote_forecast("2026-03-22").expect("the forecast");
    assert_eq!(
        forecast.unmarked_remaining, 6,
        "Mar 23–31 is 9 calendar days, weekends included, minus the 3 planned"
    );
    assert_eq!(
        (forecast.planned_remote, forecast.planned_office),
        (2, 1),
        "the April plan belongs to Q2, not this forecast"
    );

    let at_quarter_end = store.remote_forecast("2026-03-31").expect("the forecast");
    assert_eq!(at_quarter_end.unmarked_remaining, 0);
    assert_eq!(
        at_quarter_end.planned_remote, 0,
        "on the last day nothing in the quarter is future any more"
    );
}

// Scenario: remote-work / The next fourteen days can be planned / Next days carry their mode
#[test]
fn the_next_days_carry_their_modes_across_a_quarter_boundary() {
    let mut store = store();
    store
        .set_day_mode("2026-12-31", Some(DayMode::Office))
        .expect("tomorrow's plan");
    store
        .set_day_mode("2027-01-14", Some(DayMode::Remote))
        .expect("the last day's plan");

    let days = store.next_days("2026-12-30", 14).expect("the next days");
    assert_eq!(days.len(), 14);
    assert_eq!(days[0].date, "2026-12-31");
    assert_eq!(days[0].mode, Some(DayMode::Office));
    assert_eq!(days[1].date, "2027-01-01");
    assert_eq!(days[1].mode, None, "no mode planned is no saved mode");
    assert_eq!(days[13].date, "2027-01-13");
    assert_eq!(days[13].mode, None);
    let last = store.next_days("2026-12-31", 14).expect("from the 31st");
    assert_eq!(last[13].date, "2027-01-14");
    assert_eq!(last[13].mode, Some(DayMode::Remote));
    assert!(store.next_days("30/12/2026", 14).is_err());
}

fn calendar_day(calendar: &RemoteCalendar, date: &str) -> RemoteCalendarDay {
    calendar
        .days
        .iter()
        .find(|day| day.date == date)
        .expect("a day of the shown quarter")
        .clone()
}

/// The shown quarter holding, around today 2026-04-10: a written remote day, a written day with no
/// saved mode, today written explicit office, a future written-ahead day with no saved mode, a
/// future office plan with no blocks, and a future written-ahead remote plan.
fn calendar_store() -> Store {
    let mut store = store();
    written(&mut store, "2026-04-08", "worked");
    store
        .set_day_mode("2026-04-08", Some(DayMode::Remote))
        .expect("a mark");
    written(&mut store, "2026-04-09", "worked");
    written(&mut store, "2026-04-10", "today");
    store
        .set_day_mode("2026-04-10", Some(DayMode::Office))
        .expect("today's mark");
    written(&mut store, "2026-04-11", "written ahead, unmarked");
    store
        .set_day_mode("2026-04-12", Some(DayMode::Office))
        .expect("a plan");
    written(&mut store, "2026-04-13", "written ahead");
    store
        .set_day_mode("2026-04-13", Some(DayMode::Remote))
        .expect("a plan");
    store
}

// Scenario: remote-work / The quarter calendar data is one core query / Echoes today and the shown quarter
#[test]
fn the_calendar_echoes_today_and_crosses_the_year_both_ways() {
    let store = store();

    let next = store
        .remote_calendar("2026-12-15", 1)
        .expect("next year's Q1");
    assert_eq!(next.today, "2026-12-15");
    assert_eq!((next.year, next.quarter, next.offset), (2027, 1, 1));
    assert_eq!(next.days.len(), 90, "January to March in a common year");
    assert_eq!(next.days[0].date, "2027-01-01");
    assert_eq!(next.days[89].date, "2027-03-31");

    let previous = store
        .remote_calendar("2026-01-15", -1)
        .expect("last year's Q4");
    assert_eq!(previous.today, "2026-01-15");
    assert_eq!(
        (previous.year, previous.quarter, previous.offset),
        (2025, 4, -1)
    );
    assert_eq!(previous.days.len(), 92, "October to December");
    assert_eq!(previous.days[0].date, "2025-10-01");
    assert_eq!(previous.days[91].date, "2025-12-31");

    let leap = store
        .remote_calendar("2024-02-29", 0)
        .expect("the leap quarter");
    assert_eq!((leap.year, leap.quarter, leap.offset), (2024, 1, 0));
    assert_eq!(leap.days.len(), 91, "31 + 29 + 31");
    assert!(
        leap.days.iter().any(|day| day.date == "2024-02-29"),
        "the leap day is a day of the quarter"
    );

    let second = store
        .remote_calendar("2026-05-20", 0)
        .expect("Q2's calendar");
    assert_eq!(second.days.len(), 91, "30 + 31 + 30");
    assert_eq!(second.days[0].date, "2026-04-01");
    assert_eq!(second.days[90].date, "2026-06-30");

    assert!(
        store.remote_calendar("15/12/2026", 1).is_err(),
        "an invalid today is refused, as elsewhere"
    );
    assert!(store.remote_calendar("2026-2-29", 0).is_err());
}

// Scenario: remote-work / The quarter calendar data is one core query / Every day carries its saved, effective and written state
#[test]
fn every_calendar_day_carries_saved_effective_and_written() {
    let store = calendar_store();
    let calendar = store
        .remote_calendar("2026-04-10", 0)
        .expect("the current quarter");

    let remote_day = calendar_day(&calendar, "2026-04-08");
    assert_eq!(
        (
            remote_day.saved_mode,
            remote_day.effective_mode,
            remote_day.written
        ),
        (Some(DayMode::Remote), DayMode::Remote, true),
        "a written remote day reads remote in both modes"
    );

    let unmarked_written = calendar_day(&calendar, "2026-04-09");
    assert_eq!(
        (
            unmarked_written.saved_mode,
            unmarked_written.effective_mode,
            unmarked_written.written
        ),
        (None, DayMode::Office, true),
        "no saved mode is effective office, and the day was written"
    );

    let future_unmarked = calendar_day(&calendar, "2026-04-11");
    assert_eq!(
        (
            future_unmarked.saved_mode,
            future_unmarked.effective_mode,
            future_unmarked.written
        ),
        (None, DayMode::Office, true),
        "a future day without a mode is effective office by default, saved none, written per its notes"
    );

    let future_office = calendar_day(&calendar, "2026-04-12");
    assert_eq!(
        (
            future_office.saved_mode,
            future_office.effective_mode,
            future_office.written
        ),
        (Some(DayMode::Office), DayMode::Office, false),
        "a marked but unwritten future day carries its plan and no writing"
    );

    let untouched = calendar_day(&calendar, "2026-06-30");
    assert_eq!(
        (
            untouched.saved_mode,
            untouched.effective_mode,
            untouched.written
        ),
        (None, DayMode::Office, false),
        "an untouched day is unmarked office, unwritten"
    );
}

// Scenario: remote-work / The quarter calendar data is one core query / Counts in the current quarter follow the date
#[test]
fn the_current_quarter_counts_follow_each_date_against_today() {
    let store = calendar_store();
    let calendar = store
        .remote_calendar("2026-04-10", 0)
        .expect("the current quarter");

    assert_eq!(
        (
            calendar.counts.written_remote,
            calendar.counts.written_office
        ),
        (1, 2),
        "up to today: 04-08 remote, and 04-09 unmarked plus today explicit office as effective office"
    );
    assert_eq!(
        (
            calendar.counts.planned_remote,
            calendar.counts.planned_office
        ),
        (1, 1),
        "beyond today: the written-ahead remote plan and the office plan"
    );
    assert_eq!(
        calendar.counts.unmarked_future, 79,
        "Apr 11 to Jun 30 is 81 calendar days; the 2 planned days come out, the written-ahead \
         unmarked day stays unmarked, and none of the future days counts as written"
    );
    assert_eq!(
        calendar.counts.written_remote
            + calendar.counts.planned_remote
            + calendar.counts.planned_office
            + calendar.counts.unmarked_future
            + calendar.counts.written_office,
        84,
        "the 3 written days up to today plus all 81 future days; the quarter's earlier unwritten \
         days are in no bucket, and no day is in two"
    );
}

// Scenario: remote-work / The quarter calendar data is one core query / Counts in a past quarter have no planned days
#[test]
fn a_past_quarter_has_no_planned_or_unmarked_days() {
    let mut store = store();
    written(&mut store, "2026-01-05", "worked");
    store
        .set_day_mode("2026-01-05", Some(DayMode::Remote))
        .expect("a mark");
    written(&mut store, "2026-02-10", "worked");
    store
        .set_day_mode("2026-03-15", Some(DayMode::Remote))
        .expect("a mark that was never written");

    let calendar = store
        .remote_calendar("2026-04-10", -1)
        .expect("Q1, in the past");
    assert_eq!((calendar.year, calendar.quarter), (2026, 1));
    assert_eq!(
        (
            calendar.counts.written_remote,
            calendar.counts.written_office
        ),
        (1, 1),
        "the written remote day and the written day with no saved mode as effective office"
    );
    assert_eq!(
        (
            calendar.counts.planned_remote,
            calendar.counts.planned_office,
            calendar.counts.unmarked_future
        ),
        (0, 0, 0),
        "every date is up to today, so nothing is planned or unmarked — the unwritten marked \
         March day counts nowhere"
    );
}

// Scenario: remote-work / The quarter calendar data is one core query / Counts in a future quarter have no written days
#[test]
fn a_future_quarter_has_no_written_days() {
    let mut store = store();
    written(&mut store, "2026-07-01", "written ahead");
    store
        .set_day_mode("2026-07-01", Some(DayMode::Remote))
        .expect("a plan");
    store
        .set_day_mode("2026-07-02", Some(DayMode::Office))
        .expect("a plan");

    let calendar = store
        .remote_calendar("2026-04-10", 1)
        .expect("Q3, in the future");
    assert_eq!((calendar.year, calendar.quarter), (2026, 3));
    assert_eq!(
        (
            calendar.counts.written_remote,
            calendar.counts.written_office
        ),
        (0, 0),
        "a written-ahead day in a future quarter does not count as written yet"
    );
    assert_eq!(
        (
            calendar.counts.planned_remote,
            calendar.counts.planned_office,
            calendar.counts.unmarked_future
        ),
        (1, 1, 90),
        "Q3 has 92 days: the 2 planned come out of the unmarked rest"
    );
    let ahead = calendar_day(&calendar, "2026-07-01");
    assert!(
        ahead.written,
        "its notes are there; only the counting waits"
    );
}

// Scenario: remote-work / The quarter calendar data is one core query / An offset beyond the bound still gives a whole quarter
#[test]
fn an_offset_beyond_the_bound_clamps_to_a_whole_quarter() {
    let store = store();

    let far = store
        .remote_calendar("2026-12-15", 999)
        .expect("the far quarter");
    assert_eq!(far.offset, 200, "the offset clamps to the bound");
    assert_eq!(
        (far.year, far.quarter),
        (2076, 4),
        "50 years on from Q4 2026"
    );
    assert_eq!(far.days.len(), 92);
    assert_eq!(far.days[0].date, "2076-10-01");
    assert_eq!(far.days[91].date, "2076-12-31");

    let near = store
        .remote_calendar("2026-12-15", -999)
        .expect("the distant past");
    assert_eq!(near.offset, -200);
    assert_eq!((near.year, near.quarter), (1976, 4));
    assert_eq!(near.days.len(), 92);
    assert_eq!(near.days[0].date, "1976-10-01");
    assert_eq!(near.days[91].date, "1976-12-31");
}
