//! The quick switcher's query: pages by name first, then blocks by their text.

use std::path::PathBuf;

use lognotes_core::Store;

fn store() -> Store {
    Store::open_in_memory().expect("in-memory store")
}

fn temp_database(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lognotes-search-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a directory");
    dir.join("lognotes.db")
}

/// Pre-U2 data could have a block on a board page. The store refuses to create that state now, so the
/// fixture writes the block first and then the board row with raw SQL: that is what an old graph holds.
fn legacy_board_with_block(name: &str, content: &str) -> (PathBuf, i64, i64) {
    let path = temp_database(name);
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

fn write(store: &mut Store, day: &str, content: &str) -> i64 {
    let page = store
        .ensure_journal_page(day)
        .expect("store.ensure_journal_page");
    let block = store
        .insert_block(page, None, content)
        .expect("store.insert_block");
    store
        .update_content(block, content)
        .expect("store.update_content");
    block
}

#[test]
fn pages_rank_exact_then_prefix_then_anywhere() {
    let mut store = store();
    store.ensure_page("project").expect("store.ensure_page");
    store
        .ensure_page("project notes")
        .expect("store.ensure_page");
    store.ensure_page("My Project").expect("store.ensure_page");
    store.ensure_page("unrelated").expect("store.ensure_page");

    let found = store.search("project", 10, 10).expect("store.search");
    let names: Vec<&str> = found.pages.iter().map(|page| page.name.as_str()).collect();

    // Exact first, then the name that starts with it, then the one that merely contains it.
    assert_eq!(names, ["project", "project notes", "My Project"]);
}

#[test]
fn a_page_search_is_capped() {
    let mut store = store();
    for index in 0..6 {
        store
            .ensure_page(&format!("note {index}"))
            .expect("store.ensure_page");
    }
    store
        .ensure_journal_page("2026-04-13")
        .expect("store.ensure_journal_page");

    let found = store.search("note", 4, 10).expect("store.search");

    assert_eq!(found.pages.len(), 4, "the list is capped, not the index");
    assert!(found.pages.iter().all(|page| page.name.starts_with("note")));
}

#[test]
fn a_written_day_is_found_by_its_date() {
    let mut store = store();
    store
        .ensure_journal_page("2026-04-13")
        .expect("store.ensure_journal_page");
    store.ensure_page("notes").expect("store.ensure_page");

    let found = store.search("2026-04", 5, 10).expect("store.search");
    let names: Vec<&str> = found.pages.iter().map(|page| page.name.as_str()).collect();

    assert_eq!(
        names,
        ["2026-04-13"],
        "a date is a name, so the switcher can find it"
    );
}

#[test]
fn a_half_typed_word_already_matches_block_text() {
    let mut store = store();
    let block = write(
        &mut store,
        "2026-04-13",
        "call the plumber about the boiler",
    );

    let found = store.search("plumb", 5, 20).expect("store.search");

    assert_eq!(found.blocks.len(), 1);
    assert_eq!(found.blocks[0].block.id, block);
    assert_eq!(found.blocks[0].journal_date.as_deref(), Some("2026-04-13"));
    assert!(found.blocks[0].snippet.contains("plumber"));
}

#[test]
fn words_inside_a_block_match_too() {
    let mut store = store();
    write(&mut store, "2026-04-13", "the boiler needs a service");

    assert_eq!(
        store
            .search("boiler", 5, 20)
            .expect("store.search")
            .blocks
            .len(),
        1
    );
    assert_eq!(
        store
            .search("service", 5, 20)
            .expect("store.search")
            .blocks
            .len(),
        1
    );
}

#[test]
fn a_block_hit_says_which_page_it_lives_on() {
    let mut store = store();
    let page = store
        .ensure_page("Reading list")
        .expect("store.ensure_page");
    store
        .insert_block(page, None, "finish the search chapter")
        .expect("store.insert_block");

    let found = store.search("chapter", 5, 20).expect("store.search");

    assert_eq!(found.blocks.len(), 1);
    assert_eq!(found.blocks[0].page_name, "Reading list");
    assert_eq!(found.blocks[0].journal_date, None);
}

#[test]
fn nothing_matching_is_an_empty_answer_not_an_error() {
    let mut store = store();
    write(&mut store, "2026-04-13", "hello");

    let found = store.search("zeppelin", 5, 20).expect("store.search");

    assert!(found.pages.is_empty());
    assert!(found.blocks.is_empty());
}

#[test]
fn an_empty_query_finds_nothing() {
    let mut store = store();
    write(&mut store, "2026-04-13", "hello");

    let found = store.search("   ", 5, 20).expect("store.search");

    assert!(found.pages.is_empty() && found.blocks.is_empty());
}

#[test]
fn a_long_block_is_shown_as_a_window_around_the_match() {
    let mut store = store();
    let long = format!("{}needle{}", "word ".repeat(40), " tail".repeat(40));
    write(&mut store, "2026-04-13", &long);

    let found = store.search("needle", 5, 20).expect("store.search");
    let snippet = &found.blocks[0].snippet;

    assert!(snippet.contains("needle"));
    assert!(
        snippet.starts_with('…') && snippet.ends_with('…'),
        "got {snippet:?}"
    );
    assert!(snippet.chars().count() < long.chars().count() / 2);
}

#[test]
fn a_block_remembers_the_page_it_belongs_to() {
    let mut store = store();
    let page = store.ensure_page("My Project").expect("store.ensure_page");
    let block = store
        .insert_block(page, None, "a note")
        .expect("store.insert_block");

    assert_eq!(
        store.page_of_block(block).expect("store.page_of_block").id,
        page
    );
}

#[test]
fn query_punctuation_cannot_break_the_search() {
    let mut store = store();
    write(
        &mut store,
        "2026-04-13",
        "a note about the \"boiler\" and (pipes)",
    );

    // None of these is FTS syntax once the query is quoted; all of them must answer, not error.
    for query in ["\"boiler", "pipes)", "a-note", "*", "(pipes"] {
        assert!(
            store.search(query, 5, 20).is_ok(),
            "query {query:?} was refused"
        );
    }
}

// Scenario: note-storage / A board page cannot hold blocks / Search over a board
#[test]
fn a_legacy_block_on_a_board_is_not_in_block_search_or_the_total() {
    let (path, _page, _block) = legacy_board_with_block("Board Legacy", "legacy text on a board");
    let mut store = Store::open(&path).expect("the legacy graph");

    let found = store.search("legacy", 5, 20).expect("store.search");

    assert!(
        found.pages.iter().any(|page| page.name == "Board Legacy"),
        "the board is still a page you can find and open"
    );
    assert!(
        found.blocks.is_empty(),
        "a board's legacy block is not a block hit"
    );
    assert_eq!(found.total, 1, "the total counts the page, not the block");

    let plain = store.ensure_page("Plain").expect("a page");
    let block = store
        .insert_block(plain, None, "legacy text on a plain page")
        .expect("a block");
    let found = store.search("legacy", 5, 20).expect("store.search");
    assert_eq!(found.blocks.len(), 1);
    assert_eq!(found.blocks[0].block.id, block);
    assert_eq!(found.total, 2, "the page plus the plain page's block");

    drop(store);
    let _ = std::fs::remove_dir_all(path.parent().expect("a folder"));
}
