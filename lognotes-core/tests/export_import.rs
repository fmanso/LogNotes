//! The point of an export is that the notes survive it: what goes out has to come back.

use std::path::PathBuf;

use lognotes_core::{DayMode, Error, ImportMode, Marker, Store, export_markdown, import_markdown};

fn temp(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(name);
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).expect("a directory");
    path
}

/// Pages, each page's block count, and board rows — the state a refused import must not disturb.
fn graph_counts(store: &Store) -> (usize, Vec<(String, usize)>, usize) {
    let pages = store.pages().expect("pages");
    let mut blocks = Vec::new();
    let mut boards = 0;
    for page in &pages {
        blocks.push((
            page.name.clone(),
            store.page_blocks(page.id).expect("page blocks").len(),
        ));
        if store.board_of_page(page.id).expect("board").is_some() {
            boards += 1;
        }
    }
    (pages.len(), blocks, boards)
}

// Scenario: markdown-portability / Export writes the whole graph in Logseq's shape / Export a graph
// Scenario: whiteboard-portability / Import refuses a marked file with bullets / Unmarked page
#[test]
fn a_graph_survives_a_round_trip() {
    let dir = temp("lognotes-round-trip");
    let mut store = Store::open_in_memory().expect("a store");

    let day = store.ensure_journal_page("2026-11-02").expect("a day");
    let first = store
        .insert_block(day, None, "hello #journal")
        .expect("a block");
    store
        .set_marker(first, Some(Marker::Todo))
        .expect("a marker");
    store
        .set_scheduled(first, Some("2026-11-05"))
        .expect("a date");
    // `after` inserts a sibling; indent it to make it a child.
    let child = store
        .insert_block(day, Some(first), "a child [[My Project]]")
        .expect("a block");
    store.indent(child).expect("a child");
    store
        .update_content(child, "a child [[My Project]]")
        .expect("indexed");

    let page = store.ensure_page("My Project").expect("a page");
    store
        .insert_block(page, None, "```python\ndef f():\n    return 1\n```")
        .expect("a block");

    // Two pages, not one: `#journal` is a tag, and a tag is a page in its own right.
    let moved = export_markdown(&store, &dir).expect("an export");
    assert_eq!((moved.days, moved.pages, moved.blocks), (1, 2, 3));

    let mut fresh = Store::open_in_memory().expect("a fresh store");
    let read = import_markdown(&mut fresh, &dir, ImportMode::Merge).expect("an import");
    assert_eq!((read.days, read.pages, read.blocks), (1, 2, 3));

    // The day: the marker, the schedule, the nesting and the link all came back.
    let day_back = fresh.day("2026-11-02").expect("a day");
    assert_eq!(day_back.blocks.len(), 2);
    assert_eq!(day_back.blocks[0].content, "hello #journal");
    assert_eq!(day_back.blocks[0].marker, Some(Marker::Todo));
    assert_eq!(
        day_back.blocks[0].scheduled_date.as_deref(),
        Some("2026-11-05")
    );
    assert_eq!(day_back.blocks[1].content, "a child [[My Project]]");
    assert_eq!(day_back.blocks[1].depth, 1, "the child is still nested");

    // The page: one block, its three lines intact.
    let page_back = fresh
        .page_by_name("My Project")
        .expect("a lookup")
        .expect("a page");
    let blocks = fresh.page_blocks(page_back.id).expect("blocks");
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].content, "```python\ndef f():\n    return 1\n```");

    let _ = std::fs::remove_dir_all(&dir);
}

// Scenario: whiteboard-portability / Board documents travel beside the Markdown / Logseq shape preserved
#[test]
fn an_export_writes_the_folders_logseq_reads() {
    let dir = temp("lognotes-export-shape");
    let mut store = Store::open_in_memory().expect("a store");
    store.ensure_journal_page("2026-11-02").expect("a day");
    store.ensure_page("My Project").expect("a page");

    export_markdown(&store, &dir).expect("an export");

    assert!(dir.join("journals/2026_11_02.md").is_file());
    assert!(dir.join("pages/My Project.md").is_file());

    let _ = std::fs::remove_dir_all(&dir);
}

fn folder(name: &str, pages: &[(&str, &str)]) -> PathBuf {
    let dir = temp(name);
    std::fs::create_dir_all(dir.join("pages")).expect("pages");
    for (page, body) in pages {
        std::fs::write(dir.join("pages").join(format!("{page}.md")), body).expect("a page");
    }
    dir
}

fn contents(store: &Store, name: &str) -> Vec<String> {
    store
        .page_by_name(name)
        .expect("a lookup")
        .map(|page| {
            store
                .page_blocks(page.id)
                .expect("blocks")
                .into_iter()
                .map(|block| block.content)
                .collect()
        })
        .unwrap_or_default()
}

// Scenario: markdown-portability / Import mode is explicit / Merge
#[test]
fn merge_replaces_named_pages_and_leaves_the_rest_alone() {
    let dir = folder(
        "lognotes-merge",
        &[("My Project", "- fresh project\n  - a child\n")],
    );
    let mut store = Store::open_in_memory().expect("a store");
    let other = store.ensure_page("Other").expect("a page");
    store.insert_block(other, None, "keep me").expect("a block");
    let project = store.ensure_page("My Project").expect("a page");
    store
        .insert_block(project, None, "old project")
        .expect("a block");

    let moved = import_markdown(&mut store, &dir, ImportMode::Merge).expect("a merge");
    assert_eq!((moved.pages, moved.blocks), (1, 2));
    assert_eq!(contents(&store, "Other"), ["keep me"]);
    assert_eq!(contents(&store, "My Project"), ["fresh project", "a child"]);

    // The same folder again leaves the same graph.
    import_markdown(&mut store, &dir, ImportMode::Merge).expect("the second merge");
    assert_eq!(contents(&store, "Other"), ["keep me"]);
    assert_eq!(contents(&store, "My Project"), ["fresh project", "a child"]);
    assert_eq!(
        store.page_blocks(project).expect("blocks").len(),
        2,
        "a re-import did not duplicate the bullets"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

// Scenario: markdown-portability / Import is one atomic action / Successful import
// Scenario: markdown-portability / Import mode is explicit / Replace all
#[test]
fn replace_all_clears_unnamed_pages_and_one_undo_restores_everything() {
    let dir = folder("lognotes-replace", &[("My Project", "- fresh project\n")]);
    let mut store = Store::open_in_memory().expect("a store");
    let other = store.ensure_page("Other").expect("a page");
    store.insert_block(other, None, "keep me").expect("a block");
    let project = store.ensure_page("My Project").expect("a page");
    store
        .insert_block(project, None, "old project")
        .expect("a block");

    import_markdown(&mut store, &dir, ImportMode::ReplaceAll).expect("a replace");
    assert_eq!(contents(&store, "Other"), Vec::<String>::new());
    assert_eq!(contents(&store, "My Project"), ["fresh project"]);
    assert!(store.page_by_name("Other").expect("a lookup").is_some());

    store.undo().expect("one undo");
    assert_eq!(contents(&store, "Other"), ["keep me"]);
    assert_eq!(contents(&store, "My Project"), ["old project"]);

    let _ = std::fs::remove_dir_all(&dir);
}

// Scenario: markdown-portability / Import is one atomic action / A file cannot be read
// Scenario: markdown-portability / Import and export report what moved / Failure note
#[test]
fn an_unreadable_page_stops_before_anything_is_written() {
    let dir = folder("lognotes-bad-page", &[("My Project", "- fresh project\n")]);
    std::fs::write(dir.join("pages").join("Broken.md"), [0xff, 0xfe, 0xfd]).expect("bad bytes");

    let mut store = Store::open_in_memory().expect("a store");
    let other = store.ensure_page("Other").expect("a page");
    store.insert_block(other, None, "keep me").expect("a block");

    let result = import_markdown(&mut store, &dir, ImportMode::Merge);
    let error = result
        .expect_err("the bad file stops the import")
        .to_string();
    assert!(
        error.contains("Broken.md"),
        "the error names the file: {error}"
    );
    assert_eq!(contents(&store, "Other"), ["keep me"]);
    assert!(
        store
            .page_by_name("My Project")
            .expect("a lookup")
            .is_none(),
        "nothing from the folder was created"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

// Scenario: markdown-portability / Import reads a Logseq 0.x folder tolerantly / Board document
// Scenario: whiteboard-portability / Import refuses a marked file with bullets / Marked page
#[test]
fn a_marked_page_imports_as_a_board_without_automatic_cards() {
    let dir = folder(
        "lognotes-board-import",
        &[("Auth flow", "whiteboard:: true\n")],
    );
    let mut store = Store::open_in_memory().expect("a store");
    import_markdown(&mut store, &dir, ImportMode::Merge).expect("an import");

    let board = store
        .board_by_name("Auth flow")
        .expect("a lookup")
        .expect("a board");
    assert!(
        store.page_blocks(board.page_id).expect("blocks").is_empty(),
        "the board has no blocks"
    );
    assert_eq!(
        board.document,
        lognotes_core::EMPTY_DOCUMENT,
        "no block becomes a card automatically"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// Scenario: whiteboard-portability / Import refuses a marked file with bullets / Marked file with bullets
// Scenario: whiteboard-portability / Import refuses a marked file with bullets / Rejected folder
// Scenario: markdown-portability / Import is one atomic action / Rejected folder
#[test]
fn a_marked_file_with_bullets_rejects_the_whole_folder_and_changes_nothing() {
    let dir = temp("lognotes-board-bullets-rejected");
    std::fs::create_dir_all(dir.join("pages")).expect("pages");
    std::fs::create_dir_all(dir.join("boards")).expect("boards");
    std::fs::write(dir.join("pages/Good page.md"), "- a good block\n").expect("a good page");
    std::fs::write(dir.join("pages/Good board.md"), "whiteboard:: true\n").expect("a good board");
    std::fs::write(
        dir.join("boards/Good board.excalidraw"),
        r#"{"type":"excalidraw","version":2,"elements":[],"appState":{}}"#,
    )
    .expect("a good document");
    std::fs::write(
        dir.join("pages/Auth flow.md"),
        "whiteboard:: true\n\n- Login\n- Token\n",
    )
    .expect("a bad board file");

    let mut store = Store::open_in_memory().expect("a store");
    let existing = store.ensure_page("Existing").expect("a page");
    store
        .insert_block(existing, None, "keep me")
        .expect("a block");
    let before = graph_counts(&store);

    let error = import_markdown(&mut store, &dir, ImportMode::Merge)
        .expect_err("a marked file with bullets rejects the folder");

    assert!(matches!(error, Error::BlockOnBoard(_)));
    assert_eq!(
        error.to_string(),
        "a board cannot hold blocks: the file «pages/Auth flow.md» has bullets; remove them or import it as a plain page"
    );
    assert_eq!(graph_counts(&store), before, "nothing was written");
    assert!(
        store.page_by_name("Good page").expect("a lookup").is_none(),
        "the good page did not leak in"
    );
    assert!(
        store
            .board_by_name("Good board")
            .expect("a lookup")
            .is_none(),
        "the good board did not leak in"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// Scenario: whiteboard-portability / Import refuses a marked file with bullets / Unmarked page
// Scenario: markdown-portability / Import reads a Logseq 0.x folder tolerantly / Plain page with bullets
#[test]
fn an_unmarked_page_with_bullets_still_imports_as_a_page() {
    let dir = temp("lognotes-unmarked-page");
    std::fs::create_dir_all(dir.join("pages")).expect("pages");
    std::fs::write(dir.join("pages/Plain page.md"), "- first\n- second\n").expect("a page");

    let mut store = Store::open_in_memory().expect("a store");
    import_markdown(&mut store, &dir, ImportMode::Merge).expect("an import");

    let page = store
        .page_by_name("Plain page")
        .expect("a lookup")
        .expect("the page");
    let blocks = store.page_blocks(page.id).expect("blocks");
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[0].content, "first");
    assert_eq!(blocks[1].content, "second");
    assert!(
        store.board_of_page(page.id).expect("a board").is_none(),
        "an unmarked page stays a page"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_marker_with_no_blocks_imports_as_an_empty_board() {
    let dir = folder(
        "lognotes-board-empty",
        &[("Empty board", "whiteboard:: true\n")],
    );
    let mut store = Store::open_in_memory().expect("a store");
    import_markdown(&mut store, &dir, ImportMode::Merge).expect("an import");
    let board = store
        .board_by_name("Empty board")
        .expect("a lookup")
        .expect("a board");
    assert!(store.page_blocks(board.page_id).expect("blocks").is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

// Scenario: whiteboard-portability / A board marker in a journal file is ignored / Hand-edited journal
#[test]
fn a_board_marker_in_a_journal_file_is_ignored() {
    let dir = temp("lognotes-board-journal");
    std::fs::create_dir_all(dir.join("journals")).expect("journals");
    std::fs::write(
        dir.join("journals/2026_12_09.md"),
        "whiteboard:: true\n\n- a day note\n",
    )
    .expect("a day");
    let mut store = Store::open_in_memory().expect("a store");
    import_markdown(&mut store, &dir, ImportMode::Merge).expect("an import");
    assert!(
        store
            .board_by_name("2026-12-09")
            .expect("a lookup")
            .is_none(),
        "a journal day is never a board"
    );
    let day = store.day("2026-12-09").expect("a day");
    assert_eq!(day.blocks.len(), 1);
    assert_eq!(day.blocks[0].content, "a day note");
    let _ = std::fs::remove_dir_all(&dir);
}

// Scenario: whiteboard-portability / Import refuses a marked file with bullets / Marked page
// Scenario: whiteboard-portability / Import preserves board-only canvas data / Re-import a board
// Scenario: whiteboard-portability / Import reads board documents atomically / Board document import
#[test]
fn a_board_document_travels_beside_the_page_markdown() {
    let dir = temp("lognotes-board-document");
    let mut store = Store::open_in_memory().expect("a store");
    let board = store.create_board("Auth flow").expect("a board");
    let document = r##"{"type":"excalidraw","version":2,"elements":[{"id":"card","type":"embeddable","link":"lognotes://block/7"}],"appState":{"viewBackgroundColor":"#faf9f7"}}"##;
    store
        .save_board_document(board.id, document)
        .expect("a document");

    export_markdown(&store, &dir).expect("an export");
    let file = dir.join("boards/Auth flow.excalidraw");
    assert!(file.exists(), "the canvas is written beside the page");
    assert_eq!(std::fs::read_to_string(&file).expect("the file"), document);

    std::fs::write(dir.join("pages/Auth flow.md"), "whiteboard:: true\n")
        .expect("a marker-only board file");
    import_markdown(&mut store, &dir, ImportMode::Merge).expect("a re-import");

    assert_eq!(
        store.board_document(board.id).expect("the document"),
        document
    );
    assert!(
        store.page_blocks(board.id).expect("blocks").is_empty(),
        "a board imports no blocks"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// Scenario: whiteboard-portability / Import refuses a marked file with bullets / Marker with no blocks
#[test]
fn a_marked_page_without_a_document_becomes_an_empty_board() {
    let dir = temp("lognotes-board-empty-document");
    std::fs::create_dir_all(dir.join("pages")).expect("pages");
    std::fs::write(dir.join("pages/Auth flow.md"), "whiteboard:: true\n").expect("a page");
    let mut store = Store::open_in_memory().expect("a store");

    import_markdown(&mut store, &dir, ImportMode::Merge).expect("an import");
    let board = store
        .board_by_name("Auth flow")
        .expect("a lookup")
        .expect("a board");
    assert_eq!(board.document, lognotes_core::EMPTY_DOCUMENT);
    assert!(store.page_blocks(board.page_id).expect("blocks").is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

// Scenario: whiteboard-portability / Import reads board documents atomically / Unreadable document
#[test]
fn an_unreadable_board_document_stops_the_import_before_writing() {
    let dir = temp("lognotes-board-bad-document");
    std::fs::create_dir_all(dir.join("pages")).expect("pages");
    std::fs::create_dir_all(dir.join("boards")).expect("boards");
    std::fs::write(
        dir.join("pages/Auth flow.md"),
        "whiteboard:: true\n\n- a note\n",
    )
    .expect("a page");
    std::fs::write(dir.join("boards/Auth flow.excalidraw"), "{not json")
        .expect("a broken document");
    let mut store = Store::open_in_memory().expect("a store");

    assert!(
        import_markdown(&mut store, &dir, ImportMode::Merge).is_err(),
        "an invalid document stops the import"
    );
    assert!(
        store.page_by_name("Auth flow").expect("a lookup").is_none(),
        "nothing was written"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_page_name_that_looks_like_a_path_survives_the_round_trip() {
    let dir = temp("lognotes-escaped-name");
    let mut store = Store::open_in_memory().expect("a store");
    let name = "a/b:c\\d";
    let page = store.ensure_page(name).expect("a page");
    store.insert_block(page, None, "body").expect("a block");

    export_markdown(&store, &dir).expect("an export");
    let mut fresh = Store::open_in_memory().expect("a fresh store");
    import_markdown(&mut fresh, &dir, ImportMode::Merge).expect("an import");

    let back = fresh
        .page_by_name(name)
        .expect("a lookup")
        .expect("the page");
    assert_eq!(contents(&fresh, name), ["body"]);
    assert_eq!(back.name, name);

    let _ = std::fs::remove_dir_all(&dir);
}

// Scenario: whiteboard-portability / Export marks a board page and writes its document / Export a board
// Scenario: whiteboard-portability / Board documents travel beside the Markdown / File name
// Scenario: markdown-portability / Export writes the whole graph in Logseq's shape / Board document
// Scenario: markdown-portability / Export writes the whole graph in Logseq's shape / Names that are paths
#[test]
fn a_board_with_no_blocks_still_exports_its_document_under_an_escaped_name() {
    let dir = temp("lognotes-board-no-blocks");
    let mut store = Store::open_in_memory().expect("a store");
    let board = store.create_board("a/b:c").expect("a board");
    let document = r#"{"type":"excalidraw","version":2,"elements":[{"id":"x"}],"appState":{}}"#;
    store
        .save_board_document(board.id, document)
        .expect("a document");

    export_markdown(&store, &dir).expect("an export");

    let page = std::fs::read_to_string(dir.join("pages/a%2Fb%3Ac.md")).expect("the page file");
    assert_eq!(page, "whiteboard:: true\n\n");
    assert_eq!(
        std::fs::read_to_string(dir.join("boards/a%2Fb%3Ac.excalidraw")).expect("the canvas"),
        document
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// Scenario: whiteboard-portability / Export marks a board page and writes its document / Portal source is on another page
#[test]
fn a_card_to_another_page_exports_the_source_once() {
    let dir = temp("lognotes-board-card-export");
    let mut store = Store::open_in_memory().expect("a store");
    let board = store.create_board("Auth flow").expect("a board");
    let source = store.ensure_page("Project Alpha").expect("a page");
    let block = store
        .insert_block(source, None, "portal source")
        .expect("a block");
    let document = format!(
        r#"{{"type":"excalidraw","version":2,"elements":[{{"id":"c","type":"embeddable","link":"lognotes://block/{block}","customData":{{"blockId":{block}}}}}],"appState":{{}}}}"#
    );
    store
        .save_board_document(board.id, &document)
        .expect("a document");

    export_markdown(&store, &dir).expect("an export");

    let source_page =
        std::fs::read_to_string(dir.join("pages/Project Alpha.md")).expect("the source page");
    let canvas =
        std::fs::read_to_string(dir.join("boards/Auth flow.excalidraw")).expect("the canvas");
    assert_eq!(source_page.matches("portal source").count(), 1);
    assert!(canvas.contains(&format!("lognotes://block/{block}")));
    assert!(
        !canvas.contains("portal source"),
        "the board file copies no text"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// Scenario: markdown-portability / Remote days travel in the Markdown / Export a remote day
// Scenario: markdown-portability / Remote days travel in the Markdown / Import a remote day
#[test]
fn a_done_remote_day_exports_true_and_comes_back_remote() {
    // A date far in the past stays done whatever day the test runs on: done remote is `true`.
    let dir = temp("lognotes-remote-round-trip");
    let mut store = Store::open_in_memory().expect("a store");
    let day = store.ensure_journal_page("2000-01-04").expect("a day");
    store
        .insert_block(day, None, "remote day")
        .expect("a block");
    store
        .set_day_mode("2000-01-04", Some(DayMode::Remote))
        .expect("a mark");

    export_markdown(&store, &dir).expect("an export");
    let text = std::fs::read_to_string(dir.join("journals/2000_01_04.md")).expect("the file");
    assert!(
        text.starts_with("remote-work:: true\n"),
        "the marker is the first line: {text:?}"
    );
    assert!(text.contains("- remote day"), "the bullets stay: {text:?}");

    let mut fresh = Store::open_in_memory().expect("a fresh store");
    import_markdown(&mut fresh, &dir, ImportMode::Merge).expect("an import");
    assert_eq!(
        fresh.day_mode("2000-01-04").expect("the mode"),
        Some(DayMode::Remote)
    );
    assert_eq!(
        fresh.day("2000-01-04").expect("the day").blocks[0].content,
        "remote day"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

// Scenario: markdown-portability / Remote days travel in the Markdown / Export an office day
// Scenario: markdown-portability / Remote days travel in the Markdown / Import an office day
#[test]
fn a_done_office_day_exports_office_and_comes_back_office() {
    let dir = temp("lognotes-office-round-trip");
    let mut store = Store::open_in_memory().expect("a store");
    let day = store.ensure_journal_page("2000-01-05").expect("a day");
    store
        .insert_block(day, None, "office day")
        .expect("a block");
    store
        .set_day_mode("2000-01-05", Some(DayMode::Office))
        .expect("a mark");

    export_markdown(&store, &dir).expect("an export");
    let text = std::fs::read_to_string(dir.join("journals/2000_01_05.md")).expect("the file");
    assert!(
        text.starts_with("remote-work:: office\n"),
        "office is its own value, not the absence of remote: {text:?}"
    );

    let mut fresh = Store::open_in_memory().expect("a fresh store");
    import_markdown(&mut fresh, &dir, ImportMode::Merge).expect("an import");
    assert_eq!(
        fresh.day_mode("2000-01-05").expect("the mode"),
        Some(DayMode::Office),
        "office comes back as office, not as no saved mode"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

// Scenario: markdown-portability / Remote days travel in the Markdown / Export a planned future day
// Scenario: markdown-portability / Remote days travel in the Markdown / Import a planned day
#[test]
fn planned_future_days_export_their_plans_and_come_back() {
    // A date far in the future stays planned whatever day the test runs on.
    let dir = temp("lognotes-planned-round-trip");
    let mut store = Store::open_in_memory().expect("a store");
    let written = store.ensure_journal_page("2099-01-04").expect("a day");
    store
        .insert_block(written, None, "written ahead")
        .expect("a block");
    store
        .set_day_mode("2099-01-04", Some(DayMode::Remote))
        .expect("a plan");
    // No blocks at all: the plan alone must still travel.
    store
        .set_day_mode("2099-01-05", Some(DayMode::Office))
        .expect("a written-free plan");

    export_markdown(&store, &dir).expect("an export");
    let ahead = std::fs::read_to_string(dir.join("journals/2099_01_04.md")).expect("the file");
    assert!(
        ahead.starts_with("remote-work:: remote planned\n"),
        "a future remote day exports as planned, not as the done value true: {ahead:?}"
    );
    assert!(ahead.contains("- written ahead"), "bullets stay: {ahead:?}");
    let unwritten =
        std::fs::read_to_string(dir.join("journals/2099_01_05.md")).expect("the planned file");
    assert_eq!(
        unwritten, "remote-work:: office planned\n\n",
        "a planned day with no page exports as a property-only file"
    );

    let mut fresh = Store::open_in_memory().expect("a fresh store");
    import_markdown(&mut fresh, &dir, ImportMode::Merge).expect("an import");
    assert_eq!(
        fresh.day_mode("2099-01-04").expect("the mode"),
        Some(DayMode::Remote)
    );
    assert_eq!(
        fresh.day_mode("2099-01-05").expect("the mode"),
        Some(DayMode::Office),
        "the unwritten plan survived the folder"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

// Scenario: markdown-portability / Remote days travel in the Markdown / An absent property is no saved mode
// Scenario: markdown-portability / Remote days travel in the Markdown / Export a day with no saved mode
#[test]
fn a_journal_file_without_the_marker_imports_as_no_saved_mode() {
    let dir = temp("lognotes-remote-absent");
    std::fs::create_dir_all(dir.join("journals")).expect("journals");
    std::fs::write(dir.join("journals/2000_01_04.md"), "- a plain day\n").expect("a day");

    let mut store = Store::open_in_memory().expect("a store");
    store
        .set_day_mode("2000-01-04", Some(DayMode::Office))
        .expect("a prior mark");
    import_markdown(&mut store, &dir, ImportMode::Merge).expect("an import");

    assert_eq!(
        store.day_mode("2000-01-04").expect("the mode"),
        None,
        "a file without the marker wins and clears the mode to no saved mode"
    );
    export_markdown(&store, &dir).expect("an export");
    let text = std::fs::read_to_string(dir.join("journals/2000_01_04.md")).expect("the file");
    assert!(
        !text.contains("remote-work"),
        "a day with no saved mode carries no remote-work line: {text:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// Scenario: markdown-portability / Remote days travel in the Markdown / One undo
// Scenario: markdown-portability / Remote days travel in the Markdown / Import the legacy true
#[test]
fn one_undo_restores_the_modes_and_blocks_together() {
    // The file below is hand-written in the older build's shape: `true` on its own first line.
    let dir = temp("lognotes-remote-undo");
    std::fs::create_dir_all(dir.join("journals")).expect("journals");
    std::fs::write(
        dir.join("journals/2000_01_04.md"),
        "remote-work:: true\n\n- imported\n",
    )
    .expect("a day");

    let mut store = Store::open_in_memory().expect("a store");
    let day = store.ensure_journal_page("2000-01-04").expect("a day");
    store.insert_block(day, None, "original").expect("a block");
    store
        .set_day_mode("2000-01-04", Some(DayMode::Office))
        .expect("a prior mark");

    import_markdown(&mut store, &dir, ImportMode::Merge).expect("an import");
    assert_eq!(
        store.day_mode("2000-01-04").expect("the mode"),
        Some(DayMode::Remote),
        "the legacy true imports as remote"
    );
    assert_eq!(contents(&store, "2000-01-04"), ["imported"]);

    store.undo().expect("one undo");
    assert_eq!(
        store.day_mode("2000-01-04").expect("the mode"),
        Some(DayMode::Office),
        "the mode came back with the blocks, in the same one step"
    );
    assert_eq!(contents(&store, "2000-01-04"), ["original"]);

    let _ = std::fs::remove_dir_all(&dir);
}

// Scenario: block-tasks / A block is a task by its task state / A dated unmarked block becomes an open task
// Scenario: block-tasks / Import and export speak two task states / Import maps every Logseq marker
// Scenario: block-tasks / Import and export speak two task states / A dated unmarked bullet imports as a task
// Scenario: markdown-portability / Import reads a Logseq 0.x folder tolerantly / Every Logseq marker maps to open or done
// Scenario: markdown-portability / Import reads a Logseq 0.x folder tolerantly / A dated unmarked bullet imports as a task
#[test]
fn import_maps_every_logseq_marker_and_a_dated_unmarked_bullet_to_a_task() {
    let dir = folder(
        "lognotes-marker-map",
        &[(
            "Markers",
            "- TODO one\n- LATER two\n- WAITING three\n- DOING four\n- NOW five\n- DONE six\n- CANCELED seven\n- CANCELLED eight\n- SCHEDULED: <2026-12-18> dated\n",
        )],
    );
    let mut store = Store::open_in_memory().expect("a store");
    import_markdown(&mut store, &dir, ImportMode::Merge).expect("an import");

    let page = store
        .page_by_name("Markers")
        .expect("a lookup")
        .expect("the page");
    let blocks = store.page_blocks(page.id).expect("blocks");
    assert_eq!(blocks.len(), 9);
    for block in &blocks[..5] {
        assert_eq!(block.marker, Some(Marker::Todo), "{}", block.content);
    }
    for block in &blocks[5..8] {
        assert_eq!(block.marker, Some(Marker::Done), "{}", block.content);
    }
    assert_eq!(blocks[8].content, "dated");
    assert_eq!(blocks[8].marker, Some(Marker::Todo));
    assert_eq!(blocks[8].scheduled_date.as_deref(), Some("2026-12-18"));

    let _ = std::fs::remove_dir_all(&dir);
}

// Scenario: block-tasks / A block is a task by its task state / Plain, open and done
// Scenario: block-tasks / Import and export speak two task states / Export keeps working with Logseq
// Scenario: block-tasks / DOING is gone from every surface / No surface offers DOING
// Scenario: markdown-portability / Export writes the whole graph in Logseq's shape / Task markers export as TODO and DONE
#[test]
fn export_writes_only_todo_and_done_and_round_trips_the_task_states() {
    let dir = temp("lognotes-task-round-trip");
    let mut store = Store::open_in_memory().expect("a store");
    let page = store.ensure_page("Tasks").expect("a page");
    store.insert_block(page, None, "plain").expect("a block");
    let open = store.insert_block(page, None, "open").expect("a block");
    store
        .set_marker(open, Some(Marker::Todo))
        .expect("a marker");
    let scheduled = store
        .insert_block(page, None, "scheduled")
        .expect("a block");
    store
        .set_scheduled(scheduled, Some("2026-12-01"))
        .expect("a date");
    let done = store.insert_block(page, None, "done").expect("a block");
    store
        .set_marker(done, Some(Marker::Done))
        .expect("a marker");
    let done_dated = store
        .insert_block(page, None, "done dated")
        .expect("a block");
    store
        .set_scheduled(done_dated, Some("2026-12-02"))
        .expect("a date");
    store
        .set_marker(done_dated, Some(Marker::Done))
        .expect("a marker");

    export_markdown(&store, &dir).expect("an export");
    let text = std::fs::read_to_string(dir.join("pages/Tasks.md")).expect("the file");
    assert!(text.contains("- TODO open"), "{text:?}");
    assert!(text.contains("- TODO scheduled"), "{text:?}");
    assert!(text.contains("SCHEDULED: <2026-12-01>"), "{text:?}");
    assert!(text.contains("- DONE done"), "{text:?}");
    assert!(text.contains("- DONE done dated"), "{text:?}");
    assert!(text.contains("SCHEDULED: <2026-12-02>"), "{text:?}");
    assert!(!text.contains("DOING"), "{text:?}");

    let mut fresh = Store::open_in_memory().expect("a fresh store");
    import_markdown(&mut fresh, &dir, ImportMode::Merge).expect("an import");
    let page = fresh
        .page_by_name("Tasks")
        .expect("a lookup")
        .expect("the page");
    let blocks = fresh.page_blocks(page.id).expect("blocks");
    let by_content = |content: &str| {
        blocks
            .iter()
            .find(|block| block.content == content)
            .expect("the block")
    };
    assert_eq!(by_content("plain").marker, None);
    assert_eq!(by_content("open").marker, Some(Marker::Todo));
    assert_eq!(by_content("scheduled").marker, Some(Marker::Todo));
    assert_eq!(
        by_content("scheduled").scheduled_date.as_deref(),
        Some("2026-12-01")
    );
    assert_eq!(by_content("done").marker, Some(Marker::Done));
    assert_eq!(by_content("done dated").marker, Some(Marker::Done));
    assert_eq!(
        by_content("done dated").scheduled_date.as_deref(),
        Some("2026-12-02")
    );

    let _ = std::fs::remove_dir_all(&dir);
}
