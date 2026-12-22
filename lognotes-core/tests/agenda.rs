//! The agenda rule from `lognotes`: open scheduled tasks within a horizon, overdue kept, done gone.

use lognotes_core::{Marker, Store};

fn store() -> Store {
    Store::open_in_memory().expect("in-memory store")
}

fn scheduled(store: &mut Store, day: &str, content: &str) -> i64 {
    let page = store
        .ensure_journal_page(day)
        .expect("store.ensure_journal_page");
    store
        .insert_block(page, None, content)
        .expect("store.insert_block")
}

fn contents(store: &Store, today: &str) -> Vec<String> {
    store
        .agenda(today, 7)
        .expect("agenda")
        .into_iter()
        .map(|row| row.block.content)
        .collect()
}

// Scenario: block-tasks / The routes that make, close and remove a task / Remove task returns the block to plain
#[test]
fn removing_a_task_clears_its_marker_and_date_in_one_undo_step() {
    let mut store = store();
    let block = scheduled(&mut store, "2026-04-13", "x");
    store
        .set_scheduled(block, Some("2026-04-13"))
        .expect("store.set_scheduled");
    assert_eq!(
        store
            .page_blocks(
                store
                    .journal_page("2026-04-13")
                    .expect("store.journal_page")
                    .expect("the journal page exists")
                    .id
            )
            .expect("store.page_blocks")[0]
            .marker,
        Some(Marker::Todo)
    );

    store.set_marker(block, None).expect("store.set_marker");
    let page = store
        .journal_page("2026-04-13")
        .expect("store.journal_page")
        .expect("the journal page exists");
    let row = &store.page_blocks(page.id).expect("store.page_blocks")[0];
    assert_eq!(row.marker, None);
    assert_eq!(row.scheduled_date, None);

    assert!(store.undo().expect("store.undo"));
    let row = &store.page_blocks(page.id).expect("store.page_blocks")[0];
    assert_eq!(row.marker, Some(Marker::Todo));
    assert_eq!(row.scheduled_date.as_deref(), Some("2026-04-13"));
}

#[test]
fn a_doing_marker_from_old_input_reads_as_open() {
    assert_eq!(Marker::parse("DOING"), Some(Marker::Todo));
    assert_eq!(Marker::parse("TODO"), Some(Marker::Todo));
    assert_eq!(Marker::parse("DONE"), Some(Marker::Done));
    assert_eq!(Marker::parse("NOW"), None);
}

#[test]
fn the_agenda_stops_at_the_horizon_and_keeps_the_boundaries() {
    let mut store = store();
    let overdue = scheduled(&mut store, "2026-04-10", "overdue");
    let today = scheduled(&mut store, "2026-04-13", "today");
    let edge = scheduled(&mut store, "2026-04-20", "day seven");
    let beyond = scheduled(&mut store, "2026-04-21", "day eight");

    for block in [overdue, today, edge, beyond] {
        store
            .set_scheduled(block, Some("2026-04-13"))
            .expect("store.set_scheduled");
    }
    // Give each its own date now that they are all tasks.
    store
        .set_scheduled(overdue, Some("2026-04-10"))
        .expect("store.set_scheduled");
    store
        .set_scheduled(today, Some("2026-04-13"))
        .expect("store.set_scheduled");
    store
        .set_scheduled(edge, Some("2026-04-20"))
        .expect("store.set_scheduled");
    store
        .set_scheduled(beyond, Some("2026-04-21"))
        .expect("store.set_scheduled");

    assert_eq!(
        contents(&store, "2026-04-13"),
        ["overdue", "today", "day seven"]
    );
}

#[test]
fn overdue_rows_are_flagged_and_sorted_first() {
    let mut store = store();
    let later = scheduled(&mut store, "2026-04-13", "later");
    let earlier = scheduled(&mut store, "2026-04-13", "earlier");
    store
        .set_scheduled(later, Some("2026-04-14"))
        .expect("store.set_scheduled");
    store
        .set_scheduled(earlier, Some("2026-04-11"))
        .expect("store.set_scheduled");

    let rows = store.agenda("2026-04-13", 7).expect("store.agenda");
    assert_eq!(rows[0].block.content, "earlier");
    assert!(rows[0].overdue);
    assert_eq!(rows[1].block.content, "later");
    assert!(!rows[1].overdue);
}

// Scenario: block-tasks / The agenda lists open scheduled tasks only / The agenda lists open scheduled tasks only
#[test]
fn done_blocks_leave_the_agenda() {
    let mut store = store();
    let block = scheduled(&mut store, "2026-04-13", "finish me");
    store
        .set_scheduled(block, Some("2026-04-13"))
        .expect("store.set_scheduled");
    assert_eq!(contents(&store, "2026-04-13"), ["finish me"]);

    store
        .set_marker(block, Some(Marker::Done))
        .expect("store.set_marker");
    assert!(contents(&store, "2026-04-13").is_empty());
}

// Scenario: block-tasks / A block is a task by its task state / Scheduling makes a task
#[test]
fn scheduling_an_untasked_block_also_marks_it_todo() {
    let mut store = store();
    let block = scheduled(&mut store, "2026-04-13", "plain");
    assert_eq!(
        store
            .page_blocks(
                store
                    .journal_page("2026-04-13")
                    .expect("store.journal_page")
                    .expect("the journal page exists")
                    .id
            )
            .expect("store.page_blocks")[0]
            .marker,
        None
    );

    store
        .set_scheduled(block, Some("2026-04-13"))
        .expect("store.set_scheduled");

    let row = &store
        .page_blocks(
            store
                .journal_page("2026-04-13")
                .expect("store.journal_page")
                .expect("the journal page exists")
                .id,
        )
        .expect("store.page_blocks")[0];
    assert_eq!(row.marker, Some(Marker::Todo));
    assert_eq!(row.scheduled_date.as_deref(), Some("2026-04-13"));
    assert_eq!(contents(&store, "2026-04-13"), ["plain"]);
}

// Scenario: block-tasks / A block is a task by its task state / Scheduling makes a task
#[test]
fn one_undo_removes_both_the_date_and_the_auto_marker() {
    let mut store = store();
    let block = scheduled(&mut store, "2026-04-13", "plain");
    store
        .set_scheduled(block, Some("2026-04-13"))
        .expect("store.set_scheduled");

    assert!(store.undo().expect("store.undo"));

    let page = store
        .journal_page("2026-04-13")
        .expect("store.journal_page")
        .expect("the journal page exists");
    let row = &store.page_blocks(page.id).expect("store.page_blocks")[0];
    assert_eq!(row.marker, None);
    assert_eq!(row.scheduled_date, None);
}

// Scenario: block-tasks / A block is a task by its task state / A task keeps its state without a date
// Scenario: block-tasks / A block is a task by its task state / Clearing a date leaves the task
#[test]
fn clearing_the_date_keeps_the_marker() {
    let mut store = store();
    let block = scheduled(&mut store, "2026-04-13", "x");
    store
        .set_scheduled(block, Some("2026-04-13"))
        .expect("store.set_scheduled");
    store
        .set_scheduled(block, None)
        .expect("store.set_scheduled");

    let page = store
        .journal_page("2026-04-13")
        .expect("store.journal_page")
        .expect("the journal page exists");
    let row = &store.page_blocks(page.id).expect("store.page_blocks")[0];
    assert_eq!(row.marker, Some(Marker::Todo));
    assert_eq!(row.scheduled_date, None);
    assert!(contents(&store, "2026-04-13").is_empty());
}

#[test]
fn agenda_rows_name_the_page_they_came_from() {
    let mut store = store();
    let block = scheduled(&mut store, "2026-04-11", "from saturday");
    store
        .set_scheduled(block, Some("2026-04-13"))
        .expect("store.set_scheduled");

    let rows = store.agenda("2026-04-13", 7).expect("store.agenda");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].journal_date.as_deref(), Some("2026-04-11"));
    assert_eq!(rows[0].page_name, "2026-04-11");
}

#[test]
fn a_malformed_schedule_date_is_refused() {
    let mut store = store();
    let block = scheduled(&mut store, "2026-04-13", "x");
    assert!(store.set_scheduled(block, Some("13/04/2026")).is_err());
}

// Scenario: block-tasks / Done and overdue read without colour / A done task is never overdue
#[test]
fn overdue_is_an_open_scheduled_task_before_today() {
    assert!(lognotes_core::is_overdue(
        Some(Marker::Todo),
        Some("2026-04-12"),
        "2026-04-13"
    ));
    assert!(!lognotes_core::is_overdue(
        Some(Marker::Todo),
        Some("2026-04-13"),
        "2026-04-13"
    ));
    assert!(!lognotes_core::is_overdue(
        Some(Marker::Done),
        Some("2026-04-12"),
        "2026-04-13"
    ));
    assert!(!lognotes_core::is_overdue(
        None,
        Some("2026-04-12"),
        "2026-04-13"
    ));
}
