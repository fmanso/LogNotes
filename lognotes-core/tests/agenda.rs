//! The agenda rule from `lognotes`: TODO/DOING within a horizon, overdue kept, DONE gone.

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

#[test]
fn the_cycle_runs_none_todo_doing_done_none() {
    let mut store = store();
    let page = store
        .ensure_journal_page("2026-04-13")
        .expect("store.ensure_journal_page");
    let block = store
        .insert_block(page, None, "x")
        .expect("store.insert_block");

    let marker = |store: &Store| store.page_blocks(page).expect("store.page_blocks")[0].marker;

    assert_eq!(marker(&store), None);
    store.cycle_marker(block).expect("store.cycle_marker");
    assert_eq!(marker(&store), Some(Marker::Todo));
    store.cycle_marker(block).expect("store.cycle_marker");
    assert_eq!(marker(&store), Some(Marker::Doing));
    store.cycle_marker(block).expect("store.cycle_marker");
    assert_eq!(marker(&store), Some(Marker::Done));
    store.cycle_marker(block).expect("store.cycle_marker");
    assert_eq!(marker(&store), None);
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
