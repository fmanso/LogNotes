//! Extracted from `livetest.rs` (agent-efficiency split): same scenario code, smaller
//! file to read. Items are `pub(super)`; `super` re-exports them for the entry points.

use super::*;

pub(super) fn run_board(
    root: &std::path::Path,
    check: &mut impl FnMut(&str, bool, String),
    shot: &impl Fn(&str),
) {
    driver::call_journal(&QString::from("open_page"), &QString::from("Canvas Source"));
    wait_until(|| {
        driver::named_text(&QString::from("pageHeading"), 0).to_string() == "Canvas Source"
    });
    driver::click_block(0);
    wait_until(|| driver::focus_name().to_string() == "blockEditor");
    driver::type_text(&QString::from("Canvas source block"));
    driver::settle();
    // A board already exists so the dialog's existing-board path can run before the fresh name.
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open the livetest database");
        store
            .create_board("Existing Board")
            .expect("an existing board");
    }
    // Take a fresh snapshot so the dialog's board_names includes the board seeded above.
    driver::call_journal(&QString::from("open_page"), &QString::from("Canvas Source"));
    driver::settle();

    driver::click_named(&QString::from("newBoardButton"), 0);
    wait_until(|| driver::visible(&QString::from("boardNameField")));
    let copy = driver::named_text(&QString::from("newBoardCopy"), 0).to_string();
    check(
        "the new-board dialog explains cards, not notes in an outline",
        copy == "A board is a canvas. Its cards point at blocks that live on pages and days.",
        format!("copy={copy:?}"),
    );

    driver::click_named(&QString::from("createNewBoard"), 0);
    wait_until(|| driver::named_text(&QString::from("newBoardMessage"), 0).to_string() != "");
    let empty_message = driver::named_text(&QString::from("newBoardMessage"), 0).to_string();
    check(
        "an empty board name is refused inline and the dialog stays open",
        empty_message == "A board needs a name."
            && driver::visible(&QString::from("boardNameField")),
        format!("message={empty_message:?}"),
    );

    driver::click_named(&QString::from("boardNameField"), 0);
    driver::press_key(key::A, modifier::CTRL);
    driver::type_text(&QString::from("Auth [flow]"));
    driver::click_named(&QString::from("createNewBoard"), 0);
    wait_until(|| {
        driver::named_text(&QString::from("newBoardMessage"), 0).to_string()
            == "A board name cannot contain brackets or a line break."
    });
    check(
        "a name with brackets is refused inline and the dialog stays open",
        driver::named_text(&QString::from("newBoardMessage"), 0).to_string()
            == "A board name cannot contain brackets or a line break."
            && driver::visible(&QString::from("boardNameField")),
        format!(
            "message={:?}",
            driver::named_text(&QString::from("newBoardMessage"), 0)
        ),
    );

    driver::click_named(&QString::from("boardNameField"), 0);
    driver::press_key(key::A, modifier::CTRL);
    driver::type_text(&QString::from("2026-12-12"));
    driver::click_named(&QString::from("createNewBoard"), 0);
    wait_until(|| {
        driver::named_text(&QString::from("newBoardMessage"), 0).to_string()
            == "A date is a journal day, not a board."
    });
    check(
        "a date is refused inline and the dialog stays open",
        driver::named_text(&QString::from("newBoardMessage"), 0).to_string()
            == "A date is a journal day, not a board."
            && driver::visible(&QString::from("boardNameField")),
        format!(
            "message={:?}",
            driver::named_text(&QString::from("newBoardMessage"), 0)
        ),
    );

    let pages_before = Store::open(root.join("lognotes.db"))
        .expect("open the livetest database")
        .pages()
        .expect("pages")
        .len();
    driver::click_named(&QString::from("boardNameField"), 0);
    driver::press_key(key::A, modifier::CTRL);
    driver::type_text(&QString::from("Canvas Source"));
    driver::click_named(&QString::from("createNewBoard"), 0);
    wait_until(|| {
        driver::named_text(&QString::from("newBoardMessage"), 0).to_string()
            == "It is already a page."
    });
    let pages_after = Store::open(root.join("lognotes.db"))
        .expect("open the livetest database")
        .pages()
        .expect("pages")
        .len();
    check(
        "an existing page is refused inline and no page is created",
        driver::named_text(&QString::from("newBoardMessage"), 0).to_string()
            == "It is already a page."
            && driver::visible(&QString::from("boardNameField"))
            && pages_after == pages_before,
        format!(
            "message={:?} pages={pages_before}->{pages_after}",
            driver::named_text(&QString::from("newBoardMessage"), 0)
        ),
    );

    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::wait_ms(200);
    check(
        "escape closes the New board dialog",
        !driver::visible(&QString::from("boardNameField")),
        format!(
            "field={}",
            driver::visible(&QString::from("boardNameField"))
        ),
    );
    driver::click_named(&QString::from("newBoardButton"), 0);
    wait_until(|| driver::visible(&QString::from("boardNameField")));

    let boards_before = Store::open(root.join("lognotes.db"))
        .expect("open the livetest database")
        .board_names()
        .expect("board names")
        .len();
    let board_names_json = driver::journal_property(&QString::from("board_names")).to_string();
    driver::click_named(&QString::from("boardNameField"), 0);
    driver::press_key(key::A, modifier::CTRL);
    driver::type_text(&QString::from("Existing Board"));
    driver::click_named(&QString::from("createNewBoard"), 0);
    wait_until(|| {
        driver::journal_property(&QString::from("view")).to_string() == "board"
            && driver::named_text(&QString::from("pageHeading"), 0).to_string() == "Existing Board"
    });
    let boards_after = Store::open(root.join("lognotes.db"))
        .expect("open the livetest database")
        .board_names()
        .expect("board names")
        .len();
    check(
        "an existing board name opens its canvas without a second board",
        !driver::visible(&QString::from("boardNameField"))
            && driver::journal_property(&QString::from("view")).to_string() == "board"
            && driver::named_text(&QString::from("pageHeading"), 0).to_string() == "Existing Board"
            && boards_after == boards_before
            && board_names_json.contains("\"Existing Board\""),
        format!(
            "heading={:?} boards={boards_before}->{boards_after} names={board_names_json}",
            driver::named_text(&QString::from("pageHeading"), 0)
        ),
    );

    driver::click_named(&QString::from("newBoardButton"), 0);
    wait_until(|| driver::visible(&QString::from("boardNameField")));
    driver::click_named(&QString::from("boardNameField"), 0);
    driver::press_key(key::A, modifier::CTRL);
    driver::type_text(&QString::from("Board Test"));
    driver::click_named(&QString::from("createNewBoard"), 0);
    wait_until(|| driver::journal_property(&QString::from("view")).to_string() == "board");
    wait_until(|| {
        driver::named_text(&QString::from("pageHeading"), 0).to_string() == "Board Test"
            && driver::named_string(&QString::from("boardView"), &QString::from("title"))
                .to_string()
                == "LogNotes board"
    });
    driver::wait_ms(300);
    shot("34a-board-empty");
    let document = board_value();
    check(
        "a board opens under its shared page header with no view switch",
        driver::visible(&QString::from("boardView"))
            && driver::visible(&QString::from("pageHeading"))
            && !driver::visible(&QString::from("outlineButton"))
            && !driver::visible(&QString::from("boardButton"))
            && driver::visible(&QString::from("boardBlockButton"))
            && document["type"] == "excalidraw"
            && document["elements"]
                .as_array()
                .is_some_and(|elements| elements.is_empty()),
        format!(
            "heading={:?} view={} outline={} board={} add={} document={document}",
            driver::named_text(&QString::from("pageHeading"), 0).to_string(),
            driver::journal_property(&QString::from("view")),
            driver::visible(&QString::from("outlineButton")),
            driver::visible(&QString::from("boardButton")),
            driver::visible(&QString::from("boardBlockButton"))
        ),
    );
    driver::wait_ms(300);

    // A block from another named page makes the WebChannel card path exercise the shared header.
    let source_store = Store::open(root.join("lognotes.db")).expect("open the livetest database");
    let source_page = source_store
        .page_by_name("Canvas Source")
        .expect("find the card's source page")
        .expect("the source page exists");
    let source = source_store
        .page_blocks(source_page.id)
        .expect("read the card's source blocks")
        .first()
        .map(|block| block.id)
        .expect("the source page has a block");
    drop(source_store);
    driver::call_journal(
        &QString::from("blocks"),
        &QString::from(format!("[{source}]")),
    );
    wait_until(|| {
        serde_json::from_str::<Value>(
            &driver::journal_property(&QString::from("board_blocks")).to_string(),
        )
        .map(|map| map.get(source.to_string()).is_some())
        .unwrap_or(false)
    });
    let map: Value =
        serde_json::from_str(&driver::journal_property(&QString::from("board_blocks")).to_string())
            .unwrap_or(Value::Null);
    check(
        "the canvas receives the live block map for its cards",
        map.get(source.to_string())
            .and_then(|card| card["html"].as_str())
            .is_some_and(|html| !html.is_empty())
            && map
                .get(source.to_string())
                .and_then(|card| card["missing"].as_bool())
                == Some(false),
        format!("map={map}"),
    );

    // The page adds a card and saves the document it owns; no app command does this.
    driver::run_web(&QString::from(format!("window.lognotesAddBlock({source})")));
    wait_until(|| stored_board_document(&root).contains(&format!("lognotes://block/{source}")));
    shot("34b-board-card");
    let stored = stored_board_document(&root);
    check(
        "the canvas document saves the card it drew",
        stored.contains(&format!("\"blockId\":{source}"))
            && stored.contains(&format!("lognotes://block/{source}")),
        format!("stored={stored}"),
    );

    // The native picker searches the graph and asks the canvas to add a second, independent card.
    driver::click_named(&QString::from("searchField"), 0);
    wait_until(|| driver::focus_name().to_string() == "searchField");
    let reached_add = tab_until("boardBlockButton", 20);
    driver::press_key(key::RETURN, modifier::NONE);
    wait_until(|| driver::named_bool(&QString::from("blockPicker"), &QString::from("visible")));
    check(
        "Block + is in the Tab chain and Enter opens the block picker",
        reached_add
            && driver::visible(&QString::from("boardBlockButton"))
            && driver::named_bool(&QString::from("blockPicker"), &QString::from("visible")),
        format!(
            "reached={reached_add} visible={} picker={}",
            driver::visible(&QString::from("boardBlockButton")),
            driver::named_bool(&QString::from("blockPicker"), &QString::from("visible"))
        ),
    );
    driver::click_named(&QString::from("pickerField"), 0);
    driver::type_text(&QString::from("Canvas source block"));
    wait_until(|| driver::visible(&QString::from("pickerHit")));
    driver::press_key(key::RETURN, modifier::NONE);
    wait_until(|| {
        stored_board_document(&root)
            .matches("\"type\":\"embeddable\"")
            .count()
            >= 2
    });
    shot("34c-board-picker");
    check(
        "the block picker adds a second card",
        stored_board_document(&root)
            .matches("\"type\":\"embeddable\"")
            .count()
            >= 2,
        stored_board_document(&root),
    );

    driver::run_web(&QString::from(format!("window.lognotesAddBlock({source})")));
    wait_until(|| {
        stored_board_document(&root)
            .matches(&format!("lognotes://block/{source}"))
            .count()
            >= 2
    });
    check(
        "the same block can appear as two independent cards",
        stored_board_document(&root)
            .matches(&format!("lognotes://block/{source}"))
            .count()
            >= 2,
        stored_board_document(&root),
    );

    // The card opens a named page through WebChannel's bridge.openBlock path to journal.open_block.
    driver::run_web(&QString::from(
        "document.querySelectorAll('.ln-card')[1]?.click()",
    ));
    wait_until(|| {
        driver::focus_name().to_string() == "blockEditor"
            && driver::named_text(&QString::from("pageHeading"), 0).to_string() == "Canvas Source"
            && driver::visible(&QString::from("activeSidebarRow"))
    });
    check(
        "clicking a card opens its named page under the shared header",
        driver::journal_property(&QString::from("view")).to_string() == "page"
            && driver::named_text(&QString::from("pageHeading"), 0).to_string() == "Canvas Source"
            && driver::visible(&QString::from("activeSidebarRow"))
            && driver::focus_name().to_string() == "blockEditor",
        format!(
            "view={} heading={:?} active={} focus={}",
            driver::journal_property(&QString::from("view")),
            driver::named_text(&QString::from("pageHeading"), 0).to_string(),
            driver::visible(&QString::from("activeSidebarRow")),
            driver::focus_name()
        ),
    );
    // Edit the block on its page; the card reads the new text when the canvas is back.
    driver::type_text(&QString::from(" edited"));
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::press_key(key::K, modifier::CTRL);
    driver::wait_ms(300);
    driver::type_text(&QString::from("Board Test"));
    driver::settle();
    driver::press_key(key::RETURN, modifier::NONE);
    wait_until(|| {
        driver::journal_property(&QString::from("view")).to_string() == "board"
            && driver::named_text(&QString::from("pageHeading"), 0).to_string() == "Board Test"
    });
    check(
        "a board reached from a Ctrl+K result opens on its canvas with no view switch",
        driver::journal_property(&QString::from("view")).to_string() == "board"
            && driver::named_text(&QString::from("pageHeading"), 0).to_string() == "Board Test"
            && !driver::visible(&QString::from("outlineButton"))
            && !driver::visible(&QString::from("boardButton"))
            && driver::visible(&QString::from("boardBlockButton")),
        format!(
            "view={} heading={:?} outline={} board={} add={}",
            driver::journal_property(&QString::from("view")),
            driver::named_text(&QString::from("pageHeading"), 0).to_string(),
            driver::visible(&QString::from("outlineButton")),
            driver::visible(&QString::from("boardButton")),
            driver::visible(&QString::from("boardBlockButton"))
        ),
    );
    wait_until(|| {
        driver::journal_property(&QString::from("board_blocks"))
            .to_string()
            .contains("edited")
    });
    driver::wait_ms(300);
    shot("34c-board-live-edit");
    check(
        "editing the block on its page reaches the card map",
        driver::journal_property(&QString::from("board_blocks"))
            .to_string()
            .contains("edited"),
        driver::journal_property(&QString::from("board_blocks")).to_string(),
    );

    let journal_source = {
        let mut store = Store::open(root.join("lognotes.db")).expect("open the card source store");
        let day = store
            .ensure_journal_page("2026-12-09")
            .expect("create the card source day");
        store
            .insert_block(day, None, "Journal card source")
            .expect("create the card source block")
    };
    driver::call_journal(
        &QString::from("blocks"),
        &QString::from(format!("[{journal_source}]")),
    );
    wait_until(|| {
        driver::journal_property(&QString::from("board_blocks"))
            .to_string()
            .contains(&format!("\"blockId\":{journal_source}"))
    });
    driver::run_web(&QString::from(format!(
        "window.lognotesAddBlock({journal_source})"
    )));
    wait_until(|| {
        stored_board_document(&root).contains(&format!("lognotes://block/{journal_source}"))
    });
    driver::run_web(&QString::from(format!(
        "document.querySelector('.ln-card[data-block-id=\"{journal_source}\"]')?.click()"
    )));
    wait_until(|| {
        driver::journal_property(&QString::from("view")).to_string() == "journal"
            && driver::focus_name().to_string() == "blockEditor"
    });
    driver::type_text(&QString::from(" opened"));
    driver::settle();
    let journal_blocks = Store::open(root.join("lognotes.db"))
        .expect("read the card source store")
        .day("2026-12-09")
        .expect("read the card source day")
        .blocks;
    check(
        "clicking a card opens its journal day with the caret in the block",
        driver::journal_property(&QString::from("view")).to_string() == "journal"
            && driver::focus_name().to_string() == "blockEditor"
            && journal_blocks.iter().any(|block| {
                block.content.contains("Journal card source") && block.content.contains("opened")
            }),
        format!(
            "view={} focus={} blocks={:?}",
            driver::journal_property(&QString::from("view")),
            driver::focus_name(),
            journal_blocks
                .iter()
                .map(|block| &block.content)
                .collect::<Vec<_>>()
        ),
    );
    driver::call_journal(&QString::from("open_page"), &QString::from("Board Test"));
    wait_until(|| {
        driver::journal_property(&QString::from("view")).to_string() == "board"
            && driver::named_text(&QString::from("pageHeading"), 0).to_string() == "Board Test"
    });

    let board_export = root.join("board-export");
    driver::call_journal(
        &QString::from("export_to"),
        &QString::from(board_export.to_string_lossy().as_ref()),
    );
    wait_until(|| {
        std::fs::read_to_string(board_export.join("pages/Board Test.md"))
            .map(|text| text.starts_with("whiteboard:: true"))
            .unwrap_or(false)
    });
    let page_file =
        std::fs::read_to_string(board_export.join("pages/Board Test.md")).unwrap_or_default();
    let canvas_file = std::fs::read_to_string(board_export.join("boards/Board Test.excalidraw"))
        .unwrap_or_default();
    check(
        "the board exports the marker and its canvas beside it",
        page_file.starts_with("whiteboard:: true")
            && canvas_file.contains(&format!("lognotes://block/{source}")),
        format!("page={page_file:?} canvas={canvas_file:?}"),
    );

    driver::call_journal(
        &QString::from("import_from"),
        &QString::from(board_export.to_string_lossy().as_ref()),
    );
    wait_until(|| stored_board_document(&root).contains(&format!("lognotes://block/{source}")));
    check(
        "re-importing the folder keeps the canvas document",
        stored_board_document(&root).contains(&format!("lognotes://block/{source}")),
        "the document did not round-trip".to_string(),
    );

    driver::call_journal(&QString::from("apply_theme"), &QString::from("dark"));
    driver::settle();
    shot("34d-board-dark");
    check(
        "the canvas follows the dark theme",
        driver::journal_property(&QString::from("theme")).to_string() == "dark",
        format!(
            "theme={}",
            driver::journal_property(&QString::from("theme"))
        ),
    );
    driver::call_journal(&QString::from("apply_theme"), &QString::from("light"));
    driver::settle();

    let starred = driver::click_named(&QString::from("favouriteStar"), 0);
    driver::settle();
    let sidebar = driver::journal_property(&QString::from("sidebar")).to_string();
    check(
        "the board can be starred from its canvas header",
        starred
            && driver::journal_property(&QString::from("page_favourite")).to_string() == "true"
            && sidebar.contains("\"favourites\":[\"Board Test\""),
        format!(
            "favourite={} sidebar={sidebar}",
            driver::journal_property(&QString::from("page_favourite"))
        ),
    );

    // Canvas Source is the plain page the mark check compares against: star it so it sits in both
    // collections, then refresh the sidebar with a new snapshot.
    {
        let mut store = Store::open(root.join("lognotes.db")).expect("open the livetest database");
        let page = store
            .page_by_name("Canvas Source")
            .expect("find Canvas Source")
            .expect("Canvas Source exists");
        store
            .set_favourite(page.id, true)
            .expect("star Canvas Source");
    }
    driver::call_journal(&QString::from("open_page"), &QString::from("Board Test"));
    driver::settle();
    let sidebar = driver::journal_property(&QString::from("sidebar")).to_string();
    let body: Value = serde_json::from_str(&sidebar).unwrap_or(Value::Null);
    let listed = |list: &str, name: &str| {
        body[list]
            .as_array()
            .is_some_and(|items| items.iter().any(|item| item.as_str() == Some(name)))
    };
    let board_mark = driver::named_text(&QString::from("boardMark:Board Test"), 0).to_string();
    let page_mark = driver::named_text(&QString::from("boardMark:Canvas Source"), 0).to_string();
    check(
        "a board carries the type mark in Favourites and Recent while a page does not",
        listed("favourites", "Board Test")
            && listed("recent", "Board Test")
            && listed("favourites", "Canvas Source")
            && listed("recent", "Canvas Source")
            && board_mark == "▦"
            && page_mark == "",
        format!("board_mark={board_mark:?} page_mark={page_mark:?} sidebar={sidebar}"),
    );

    let board_row_name =
        driver::accessible(&QString::from("sidebarRow"), 0, &QString::from("name")).to_string();
    let page_row_name =
        driver::accessible(&QString::from("sidebarRow"), 1, &QString::from("name")).to_string();
    check(
        "a board row says it is a board and a plain page row does not",
        board_row_name == "Board Test, board" && page_row_name == "Canvas Source",
        format!("board={board_row_name:?} page={page_row_name:?}"),
    );

    driver::press_key(key::K, modifier::CTRL);
    wait_until(|| driver::focus_name().to_string() == "searchField");
    driver::type_text(&QString::from("Board Test"));
    wait_until(|| {
        driver::named_text(&QString::from("searchBoardMark:Board Test"), 0).to_string() == "▦"
    });
    let board_search_mark =
        driver::named_text(&QString::from("searchBoardMark:Board Test"), 0).to_string();
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::wait_ms(200);
    driver::press_key(key::K, modifier::CTRL);
    wait_until(|| driver::focus_name().to_string() == "searchField");
    driver::type_text(&QString::from("Canvas Source"));
    wait_until(|| driver::search_count() > 0);
    let page_search_mark =
        driver::named_text(&QString::from("searchBoardMark:Canvas Source"), 0).to_string();
    check(
        "a board page hit carries the type mark in Ctrl+K while a page hit does not",
        board_search_mark == "▦" && page_search_mark == "",
        format!("board={board_search_mark:?} page={page_search_mark:?}"),
    );
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::wait_ms(200);

    // The same board reached from Favourites is still the canvas, never an outline with a switch.
    driver::click_named(&QString::from("journalButton"), 0);
    wait_until(|| driver::journal_property(&QString::from("view")).to_string() == "journal");
    driver::press_key(key::K, modifier::CTRL);
    wait_until(|| driver::focus_name().to_string() == "searchField");
    let on_favourite = tab_until("sidebarRow", 20);
    let favourite_page = driver::focus_property(&QString::from("rowPage")).to_string();
    driver::press_key(key::RETURN, modifier::NONE);
    wait_until(|| {
        driver::journal_property(&QString::from("view")).to_string() == "board"
            && driver::named_text(&QString::from("pageHeading"), 0).to_string() == "Board Test"
    });
    check(
        "a board reached from Favourites opens on its canvas with no view switch",
        on_favourite
            && favourite_page == "Board Test"
            && driver::journal_property(&QString::from("view")).to_string() == "board"
            && driver::named_text(&QString::from("pageHeading"), 0).to_string() == "Board Test"
            && !driver::visible(&QString::from("outlineButton"))
            && !driver::visible(&QString::from("boardButton"))
            && driver::visible(&QString::from("boardBlockButton")),
        format!(
            "row={on_favourite}/{favourite_page:?} view={} heading={:?} outline={} board={} add={}",
            driver::journal_property(&QString::from("view")),
            driver::named_text(&QString::from("pageHeading"), 0).to_string(),
            driver::visible(&QString::from("outlineButton")),
            driver::visible(&QString::from("boardButton")),
            driver::visible(&QString::from("boardBlockButton"))
        ),
    );

    driver::click_named(&QString::from("pageMenuButton"), 0);
    driver::settle();
    driver::click_named(&QString::from("renamePageMenuItem"), 0);
    driver::settle();
    driver::click_named(&QString::from("renamePageField"), 0);
    driver::press_key(key::A, modifier::CTRL);
    driver::type_text(&QString::from("Board Header Test"));
    driver::press_key(key::RETURN, modifier::NONE);
    wait_until(|| {
        driver::journal_property(&QString::from("view")).to_string() == "board"
            && driver::named_text(&QString::from("pageHeading"), 0).to_string()
                == "Board Header Test"
    });
    shot("34e-board-renamed");
    check(
        "renaming a board from its canvas header keeps the canvas open",
        driver::visible(&QString::from("boardView"))
            && driver::named_text(&QString::from("pageHeading"), 0).to_string()
                == "Board Header Test"
            && driver::journal_property(&QString::from("view")).to_string() == "board"
            && driver::journal_property(&QString::from("page_favourite")).to_string() == "true"
            && driver::visible(&QString::from("activeSidebarRow")),
        format!(
            "view={} heading={:?} canvas={}",
            driver::journal_property(&QString::from("view")),
            driver::named_text(&QString::from("pageHeading"), 0).to_string(),
            driver::visible(&QString::from("boardView"))
        ),
    );

    driver::click_named(&QString::from("journalButton"), 0);
    driver::settle();
}

pub(super) fn run_remote_work(
    root: &std::path::Path,
    check: &mut impl FnMut(&str, bool, String),
    shot: &impl Fn(&str),
) -> String {
    // ---- remote work: mark today, the strip, Settings, export/import, the shortcut ---------------
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let (year, quarter) = lognotes_core::quarter_of(&today).expect("today's quarter");
    let quarter_label = format!("Q{quarter} {year}");
    let today_mode = || {
        lognotes_core::Store::open(root.join("lognotes.db"))
            .ok()
            .and_then(|store| store.day_mode(&today).ok())
            .flatten()
    };
    let remote_today = || today_mode() == Some(DayMode::Remote);
    // Tomorrow and the day after, for planning from the statistics page's next-days list.
    let next_day = |offset: u32| {
        (chrono::Local::now().date_naive() + chrono::Days::new(offset as u64))
            .format("%Y-%m-%d")
            .to_string()
    };
    let mode_on = |date: &str| {
        lognotes_core::Store::open(root.join("lognotes.db"))
            .ok()
            .and_then(|store| store.day_mode(date).ok())
            .flatten()
    };
    // The date in the words QML's `dddd, MMMM d, yyyy` prints: the switch's accessible name and
    // its spoken flip both carry them.
    let long_date = |date: &str| {
        chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d")
            .expect("an ISO date")
            .format("%A, %B %-d, %Y")
            .to_string()
    };
    let switch_name = |date: &str| format!("Remote, {}", long_date(date));
    let planned_switch_name = |date: &str| format!("Remote, {}, planned", long_date(date));

    // Today starts with no saved mode, so its one control is the Remote switch, drawn off. One
    // press saves remote, the next clears the row rather than writing office, and the third leaves
    // it remote for the strip and the export below. Its day page is where the switch is the only
    // one on screen: the journal column's first control is not reliably today's.
    driver::call_journal(&QString::from("open_page"), &QString::from(&today));
    wait_until(|| driver::journal_property(&QString::from("view")).to_string() == "page");
    driver::settle();
    // 135 is the switch role.
    let switch_role =
        driver::accessible(&QString::from("dayModeSwitch"), 0, &QString::from("role")).to_string();
    let switch_name_off =
        driver::accessible(&QString::from("dayModeSwitch"), 0, &QString::from("name")).to_string();
    let switch_checked_off = driver::accessible(
        &QString::from("dayModeSwitch"),
        0,
        &QString::from("checked"),
    )
    .to_string();
    let office_gone = !driver::visible(&QString::from("dayModeOffice"))
        && !driver::visible(&QString::from("dayModeRemote"));
    let switch_size_off = driver::named_size(&QString::from("dayModeSwitch"), 0).to_string();
    let strip_hidden_on_day_page = !driver::visible(&QString::from("remoteStripLabel"));
    shot("35a-switch-off-light");
    // A press on the Remote switch flips the day before the button comes up. Aim at the track's
    // right end, hold the button down, and read the saved mode and the checked state before
    // releasing: a switch that waits for the release is still off here.
    let switch_pressed = driver::press_named_at(&QString::from("dayModeSwitch"), 0, 0.97, 0.5);
    let switch_hold_engaged = driver::named_bool(
        &QString::from("mainWindow"),
        &QString::from("switchPressHeld"),
    );
    let column_rested_while_held =
        !driver::named_bool(&QString::from("column"), &QString::from("interactive"));
    let scrollbar_disabled_while_held =
        !driver::named_bool(&QString::from("columnScrollBar"), &QString::from("enabled"));
    wait_until(|| {
        remote_today()
            && driver::accessible(
                &QString::from("dayModeSwitch"),
                0,
                &QString::from("checked"),
            )
            .to_string()
                == "true"
    });
    let switch_checked_while_held = driver::accessible(
        &QString::from("dayModeSwitch"),
        0,
        &QString::from("checked"),
    )
    .to_string();
    let switch_saved_while_held = remote_today();
    let switch_released = driver::release_pressed();
    driver::settle();
    let switched_on = switch_pressed && switch_released;
    check(
        "the Remote switch flips on the press while the button is still down",
        switch_pressed
            && switch_hold_engaged
            && column_rested_while_held
            && scrollbar_disabled_while_held
            && switch_checked_while_held == "true"
            && switch_saved_while_held
            && switch_released,
        format!(
            "pressed={switch_pressed} released={switch_released} hold={switch_hold_engaged} column_rested={column_rested_while_held} scrollbar_disabled={scrollbar_disabled_while_held} checked_while_held={switch_checked_while_held:?} saved_while_held={switch_saved_while_held}"
        ),
    );
    // The press rests the column for 350 ms so a hand that drifts during the write's rebuild cannot
    // scroll it; once that window passes, the column and its scrollbar are interactive again.
    driver::wait_ms(500);
    let switch_hold_cleared = !driver::named_bool(
        &QString::from("mainWindow"),
        &QString::from("switchPressHeld"),
    );
    let column_interactive_after =
        driver::named_bool(&QString::from("column"), &QString::from("interactive"));
    let scrollbar_enabled_after =
        driver::named_bool(&QString::from("columnScrollBar"), &QString::from("enabled"));
    check(
        "the journal column and its scrollbar recover after the Remote press window",
        switch_hold_cleared && column_interactive_after && scrollbar_enabled_after,
        format!(
            "hold_cleared={switch_hold_cleared} interactive={column_interactive_after} scrollbar_enabled={scrollbar_enabled_after}"
        ),
    );
    let switch_name_on =
        driver::accessible(&QString::from("dayModeSwitch"), 0, &QString::from("name")).to_string();
    let switch_checked_on = driver::accessible(
        &QString::from("dayModeSwitch"),
        0,
        &QString::from("checked"),
    )
    .to_string();
    let focus_name_on = driver::focus_name().to_string();
    let focus_switch_on = driver::focus_accessible(&QString::from("name")).to_string();
    let switch_size_on = driver::named_size(&QString::from("dayModeSwitch"), 0).to_string();
    shot("35a2-focus-ring-on-light");
    driver::call_journal(&QString::from("apply_theme"), &QString::from("dark"));
    driver::settle();
    shot("35a3-switch-on-dark");
    driver::call_journal(&QString::from("apply_theme"), &QString::from("light"));
    driver::settle();
    // Aim at the track's right end, where the thumb rests while on — not the centre: the centre
    // landed even while the column's overlay scrollbar covered that end and ate the press there.
    let switched_off = driver::click_named_at(&QString::from("dayModeSwitch"), 0, 0.97, 0.5);
    wait_until(|| today_mode().is_none());
    driver::settle();
    let switch_checked_cleared = driver::accessible(
        &QString::from("dayModeSwitch"),
        0,
        &QString::from("checked"),
    )
    .to_string();
    let focus_name_off = driver::focus_name().to_string();
    let focus_switch_off = driver::focus_accessible(&QString::from("name")).to_string();
    // The ring hugs the track, so the off state gets a light-theme shot of its own.
    shot("35a4-focus-ring-off-light");
    // The same track-right press, but the hand drifts 6 DIP right during it, so the release lands
    // past the switch's right edge, in the scrollbar lane: a release-activated switch would not
    // flip (measured on Windows), and the press must.
    let switched_back =
        driver::click_named_at_drag(&QString::from("dayModeSwitch"), 0, 0.97, 0.5, 6.0, 0.0, 60);
    wait_until(remote_today);
    driver::settle();
    driver::click_named(&QString::from("journalButton"), 0);
    wait_until(|| driver::journal_property(&QString::from("view")).to_string() == "journal");
    driver::settle();
    // Both surfaces render the one saved mode. The column's first visible heading belongs to an
    // earlier written day (today's own blocks fill the end of the viewport), so flip that
    // heading's switch, read the date it focused, then open that date's page: same name, same
    // checked state, same stored mode.
    // The journal heading gets the drifting press too: it is the surface Fernando clicks.
    let journal_switch_clicked =
        driver::click_named_at_drag(&QString::from("dayModeSwitch"), 0, 0.97, 0.5, 6.0, 0.0, 60);
    driver::settle();
    let journal_switch_date = driver::focus_property(&QString::from("dayDate")).to_string();
    let journal_switch_checked = driver::focus_accessible(&QString::from("checked")).to_string();
    let journal_switch_named = driver::focus_accessible(&QString::from("name")).to_string();
    driver::call_journal(
        &QString::from("open_page"),
        &QString::from(&journal_switch_date),
    );
    wait_until(|| driver::journal_property(&QString::from("view")).to_string() == "page");
    driver::settle();
    let page_switch_checked = driver::accessible(
        &QString::from("dayModeSwitch"),
        0,
        &QString::from("checked"),
    )
    .to_string();
    let page_switch_named =
        driver::accessible(&QString::from("dayModeSwitch"), 0, &QString::from("name")).to_string();
    let both_surfaces_agree = journal_switch_clicked
        && !journal_switch_date.is_empty()
        && journal_switch_named == switch_name(&journal_switch_date)
        && journal_switch_named == page_switch_named
        && journal_switch_checked == page_switch_checked
        && match mode_on(&journal_switch_date) {
            Some(DayMode::Remote) => page_switch_checked == "true",
            _ => page_switch_checked == "false",
        };
    driver::click_named(&QString::from("journalButton"), 0);
    wait_until(|| driver::journal_property(&QString::from("view")).to_string() == "journal");
    driver::settle();
    // The quarter's figures, worked out from the store rather than assumed: another written
    // day in the same quarter (the board card's day, when it falls in this quarter) counts too.
    let (expected_remote, expected_written) = {
        let store = Store::open(root.join("lognotes.db")).expect("open the quarter store");
        let start = chrono::NaiveDate::from_ymd_opt(year, u32::from((quarter - 1) * 3 + 1), 1)
            .expect("the quarter's first day");
        let mut written = 0;
        let mut remote = 0;
        for offset in 0..92 {
            let date = start
                .checked_add_days(chrono::Days::new(offset))
                .expect("a day in the quarter")
                .format("%Y-%m-%d")
                .to_string();
            let day = store.day(&date).expect("read a day in the quarter");
            if day
                .blocks
                .iter()
                .any(|block| !block.content.trim().is_empty())
            {
                written += 1;
                if store.day_mode(&date).ok().flatten() == Some(DayMode::Remote) {
                    remote += 1;
                }
            }
        }
        (remote, written)
    };
    let expected_percent = if expected_written == 0 {
        String::new()
    } else {
        format!(
            "{:.2}%",
            expected_remote as f64 * 100.0 / expected_written as f64
        )
    };
    let expected_counts = format!("{expected_remote} of {expected_written} written days");
    let strip_label = driver::named_text(&QString::from("remoteStripLabel"), 0).to_string();
    let strip_percent = driver::named_text(&QString::from("remoteStripPercent"), 0).to_string();
    let strip_counts = driver::named_text(&QString::from("remoteStripCounts"), 0).to_string();
    check(
        "the Remote switch saves remote, clears it on a second press, and keeps one name",
        both_surfaces_agree
            && switched_on
            && switched_off
            && switched_back
            && office_gone
            && strip_hidden_on_day_page
            && switch_role == "135"
            && switch_name_off == switch_name(&today)
            && switch_name_on == switch_name(&today)
            && switch_checked_off == "false"
            && switch_checked_on == "true"
            && switch_checked_cleared == "false"
            && focus_name_on == "dayModeSwitch"
            && focus_switch_on == switch_name(&today)
            && focus_name_off == "dayModeSwitch"
            && focus_switch_off == switch_name(&today)
            && !switch_size_off.is_empty()
            && switch_size_off == switch_size_on
            && remote_today()
            && !driver::visible(&QString::from("dayModeRemote"))
            && !driver::visible(&QString::from("remoteStripPlanned"))
            && strip_label == quarter_label
            && strip_percent == expected_percent
            && strip_counts == expected_counts,
        format!(
            "on={switched_on} off={switched_off} back={switched_back} pills_gone={office_gone} both_surfaces={both_surfaces_agree}/{journal_switch_date:?} role={switch_role} size={switch_size_off}/{switch_size_on} names={switch_name_off:?}/{switch_name_on:?} checked={switch_checked_off}/{switch_checked_on}/{switch_checked_cleared} focus={focus_name_on}/{focus_switch_on:?} off_focus={focus_name_off}/{focus_switch_off:?} remote={} planned={} label={strip_label:?} percent={strip_percent:?} counts={strip_counts:?} expected={expected_percent:?}/{expected_counts:?}",
            remote_today(),
            driver::visible(&QString::from("remoteStripPlanned")),
        ),
    );
    shot("35a-remote-journal");

    // The keyboard toggle, announced: remote to no saved mode and back to remote — the note line
    // names the date and the mode each time, with no suffix on a written day and never an
    // unclassified result. Done on today's day page, where the first block is today's: back in the
    // column the first visible block belongs to whichever day the column was left scrolled at.
    driver::call_journal(&QString::from("open_page"), &QString::from(&today));
    wait_until(|| driver::journal_property(&QString::from("view")).to_string() == "page");
    driver::settle();
    driver::click_block(0);
    wait_until(|| driver::focus_name().to_string() == "blockEditor");
    driver::settle();
    driver::press_key(key::R, modifier::CTRL | modifier::SHIFT);
    wait_until(|| today_mode().is_none());
    driver::settle();
    let announced_office = note() == format!("{today} office");
    let switch_off_after_shortcut = driver::accessible(
        &QString::from("dayModeSwitch"),
        0,
        &QString::from("checked"),
    )
    .to_string()
        == "false";
    driver::press_key(key::R, modifier::CTRL | modifier::SHIFT);
    wait_until(remote_today);
    driver::settle();
    let announced_remote = note() == format!("{today} remote");
    check(
        "ctrl+shift+r announces each step of the toggle in the note line",
        announced_office
            && announced_remote
            && switch_off_after_shortcut
            && note() == format!("{today} remote")
            && !note().contains("unclassified"),
        format!(
            "office={announced_office} remote={announced_remote} switch_off={switch_off_after_shortcut} note={:?}",
            note()
        ),
    );
    driver::click_named(&QString::from("journalButton"), 0);
    wait_until(|| driver::journal_property(&QString::from("view")).to_string() == "journal");
    driver::settle();

    driver::click_named(&QString::from("settingsButton"), 0);
    driver::settle();
    // Scroll the REMOTE WORK section into view before reading or clicking it: the section sits
    // below APPEARANCE and DATA, and a click at off-screen coordinates writes nothing.
    driver::scroll_named(&QString::from("settingsFlickable"), 350.0);
    driver::settle();
    let settings_line = driver::named_text(&QString::from("remoteSettingsCurrent"), 0).to_string();
    let settings_line_expected = {
        let store = Store::open(root.join("lognotes.db")).expect("open the settings store");
        match store
            .remote_quarters(&today)
            .expect("the quarters")
            .into_iter()
            .find(|entry| entry.year == year && entry.quarter == quarter)
        {
            Some(entry) => {
                let share = entry
                    .percent()
                    .map(|percent| format!("{percent}%"))
                    .unwrap_or_else(|| "no written days".to_string());
                format!(
                    "{} · {} · {} remote, {} office of {} written days",
                    entry.label(),
                    share,
                    entry.remote,
                    entry.office,
                    entry.written
                )
            }
            None => {
                format!("{quarter_label} · no written days · 0 remote, 0 office of 0 written days")
            }
        }
    };
    check(
        "Settings shows the current quarter line, not the history",
        settings_line == settings_line_expected,
        format!("line={settings_line:?} expected={settings_line_expected:?}"),
    );
    let remote_before_refusal = remote_today();
    driver::press_key(key::R, modifier::CTRL | modifier::SHIFT);
    driver::wait_ms(400);
    shot("35b-remote-settings-refusal");
    check(
        "ctrl+shift+r in settings refuses in the note line and changes nothing",
        note().starts_with("could not toggle remote")
            && note().contains("no journal day in view")
            && remote_today() == remote_before_refusal,
        format!(
            "note={:?} remote={} before={remote_before_refusal}",
            note(),
            remote_today()
        ),
    );
    check(
        "the refusal is visible in settings",
        driver::named_text(&QString::from("settingsNote"), 0)
            .to_string()
            .starts_with("could not toggle remote"),
        format!(
            "note={:?}",
            driver::named_text(&QString::from("settingsNote"), 0).to_string()
        ),
    );
    shot("35b-remote-settings");

    // The statistics page from Settings: Esc comes back to the button that opened it.
    let opened_stats = driver::click_named(&QString::from("remoteStatsButton"), 0);
    wait_until(|| driver::visible(&QString::from("remoteStatsPage")));
    driver::settle();
    check(
        "the statistics button opens the page over settings",
        opened_stats
            && driver::named_text(&QString::from("remoteStatsTitle"), 0).to_string()
                == "Remote work",
        format!(
            "title={:?}",
            driver::named_text(&QString::from("remoteStatsTitle"), 0).to_string()
        ),
    );
    let mode_before_stats_refusal = today_mode();
    driver::press_key(key::R, modifier::CTRL | modifier::SHIFT);
    driver::wait_ms(400);
    check(
        "ctrl+shift+r on the statistics page refuses and changes nothing",
        driver::named_text(&QString::from("remoteStatsNote"), 0)
            .to_string()
            .starts_with("could not toggle remote")
            && today_mode() == mode_before_stats_refusal,
        format!(
            "note={:?} mode={mode_before_stats_refusal:?} after={:?}",
            driver::named_text(&QString::from("remoteStatsNote"), 0).to_string(),
            today_mode()
        ),
    );
    shot("35b2-remote-stats-settings");
    driver::press_key(key::ESCAPE, modifier::NONE);
    wait_until(|| !driver::visible(&QString::from("remoteStatsPage")));
    driver::settle();
    check(
        "escape closes the statistics page with focus back on its button",
        driver::focus_name().to_string() == "remoteStatsButton",
        format!(
            "focus={} back_in_settings={}",
            driver::focus_name(),
            driver::visible(&QString::from("remoteStatsButton"))
        ),
    );
    driver::close_settings();
    driver::settle();

    // The statistics page from the journal strip: hero and forecast first, then planning.
    let opened_from_strip = driver::click_named(&QString::from("remoteStripPercent"), 0);
    wait_until(|| driver::visible(&QString::from("remoteStatsPage")));
    driver::settle();
    let stats_oracle = || {
        let store = Store::open(root.join("lognotes.db")).expect("open the statistics store");
        let quarters = store.remote_quarters(&today).expect("the quarters");
        let current = quarters
            .iter()
            .find(|entry| entry.year == year && entry.quarter == quarter)
            .cloned();
        let forecast = store.remote_forecast(&today).expect("the forecast");
        (current, forecast, quarters)
    };
    let (current_at_stats, forecast_at_stats, _quarters_at_stats) = stats_oracle();
    let hero_expected = match &current_at_stats {
        Some(entry) => format!("{}%", entry.percent().unwrap_or_default()),
        None => "no written days".to_string(),
    };
    let counts_expected = match &current_at_stats {
        Some(entry) => format!(
            "{} remote · {} office · {} written days",
            entry.remote, entry.office, entry.written
        ),
        None => "0 remote · 0 office · 0 written days".to_string(),
    };
    let forecast_percent_expected = match forecast_at_stats.percent() {
        Some(percent) => format!("Remote share of known days: {percent}%"),
        None => "Remote share of known days: no known days yet".to_string(),
    };
    let forecast_planned_expected = format!(
        "{} remote planned · {} office planned",
        forecast_at_stats.planned_remote, forecast_at_stats.planned_office
    );
    check(
        "the statistics page hero and forecast show the fact and the known days",
        opened_from_strip
            && driver::named_text(&QString::from("remoteStatsPercent"), 0).to_string()
                == hero_expected
            && driver::named_text(&QString::from("remoteStatsCounts"), 0).to_string()
                == counts_expected
            && driver::named_text(&QString::from("remoteForecastPercent"), 0).to_string()
                == forecast_percent_expected
            && driver::named_text(&QString::from("remoteForecastPlanned"), 0).to_string()
                == forecast_planned_expected
            && driver::named_text(&QString::from("remoteForecastRemaining"), 0)
                .to_string()
                .ends_with("unmarked days to quarter end, counted as calendar days")
            && driver::named_text(&QString::from("remoteStatsFootnote"), 0).to_string()
                == "Only written days count toward the fact.",
        format!(
            "hero={:?}/{hero_expected:?} counts={:?}/{counts_expected:?} forecast={:?}/{forecast_percent_expected:?} planned={:?}/{forecast_planned_expected:?} remaining={:?} footnote={:?}",
            driver::named_text(&QString::from("remoteStatsPercent"), 0).to_string(),
            driver::named_text(&QString::from("remoteStatsCounts"), 0).to_string(),
            driver::named_text(&QString::from("remoteForecastPercent"), 0).to_string(),
            driver::named_text(&QString::from("remoteForecastPlanned"), 0).to_string(),
            driver::named_text(&QString::from("remoteForecastRemaining"), 0).to_string(),
            driver::named_text(&QString::from("remoteStatsFootnote"), 0).to_string()
        ),
    );
    shot("35f-remote-stats");

    // ---- the quarter calendar --------------------------------------------------------------
    use chrono::Datelike;
    // Scroll the calendar into the viewport before clicking a cell: a cell clicked while clipped
    // writes nothing (the PR #50 lesson from the next-days rows this replaces).
    let written_on = |date: &str| {
        Store::open(root.join("lognotes.db"))
            .ok()
            .and_then(|store| store.day(date).ok())
            .map(|day| {
                day.blocks
                    .iter()
                    .any(|block| !block.content.trim().is_empty())
            })
            .unwrap_or(false)
    };
    let announce = |date: &str, mode: &str, written: bool| {
        let mut text = format!("{date} {mode}");
        if date > today.as_str() {
            text.push_str(" (planned)");
        }
        if !written {
            text.push_str(" \u{2014} will count once the day has notes");
        }
        text
    };
    let cal_counts = |offset: i32| {
        Store::open(root.join("lognotes.db"))
            .expect("open the calendar store")
            .remote_calendar(&today, offset)
            .expect("the calendar counts")
            .counts
    };
    let summary_expected = |offset: i32| {
        let counts = cal_counts(offset);
        let mut parts: Vec<String> = Vec::new();
        if counts.written_remote + counts.written_office > 0 {
            parts.push(format!(
                "{} written remote · {} written office",
                counts.written_remote, counts.written_office
            ));
        }
        if counts.planned_remote > 0 {
            parts.push(format!("{} remote planned", counts.planned_remote));
        }
        if counts.planned_office > 0 {
            parts.push(format!("{} office planned", counts.planned_office));
        }
        if counts.unmarked_future > 0 {
            parts.push(format!("{} future unmarked", counts.unmarked_future));
        }
        if parts.is_empty() {
            "No days marked in this quarter.".to_string()
        } else {
            parts.join(" · ")
        }
    };
    let quarter_end = {
        let (next_year, next_month) = if quarter == 4 {
            (year + 1, 1)
        } else {
            (year, quarter * 3 + 1)
        };
        chrono::NaiveDate::from_ymd_opt(next_year, u32::from(next_month), 1)
            .expect("the next quarter's first day")
            - chrono::TimeDelta::days(1)
    };
    let quarter_end_s = quarter_end.format("%Y-%m-%d").to_string();
    let next_quarter_label = if quarter == 4 {
        format!("Q1 {}", year + 1)
    } else {
        format!("Q{} {}", quarter + 1, year)
    };
    let cell_name = |date: &str| format!("remoteCalCell-{date}");
    let flipped = |mode: Option<DayMode>| {
        if mode == Some(DayMode::Remote) {
            Some(DayMode::Office)
        } else {
            Some(DayMode::Remote)
        }
    };
    let mode_word = |mode: Option<DayMode>| {
        if mode == Some(DayMode::Remote) {
            "remote"
        } else {
            "office"
        }
    };
    let parse_date =
        |text: &str| chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d").expect("an ISO date");
    let focus_matches = |date: &str| driver::focus_name().to_string() == cell_name(date);

    driver::scroll_named(&QString::from("remoteStatsFlickable"), 0.0);
    driver::settle();
    check(
        "the calendar opens on today's quarter with its counts summary and legend",
        driver::named_text(&QString::from("remoteCalQuarter"), 0).to_string() == quarter_label
            && !driver::visible(&QString::from("remoteCalCurrent"))
            && driver::named_text(&QString::from("remoteCalSummary"), 0).to_string()
                == summary_expected(0)
            && driver::named_text(&QString::from("remoteCalLegend"), 0).to_string()
                == "Remote · Office (marked) · Office (default) · dot = written · ring = today"
            && driver::visible(&QString::from(cell_name(&today))),
        format!(
            "quarter={:?} expected={quarter_label:?} current={} summary={:?} expected_summary={:?}",
            driver::named_text(&QString::from("remoteCalQuarter"), 0).to_string(),
            driver::visible(&QString::from("remoteCalCurrent")),
            driver::named_text(&QString::from("remoteCalSummary"), 0).to_string(),
            summary_expected(0)
        ),
    );

    // Tomorrow falls outside the shown quarter only on its last day: shift there first when so.
    let tomorrow = next_day(1);
    let mut cal_offset: i32 = 0;
    if tomorrow > quarter_end_s {
        driver::click_named(&QString::from("remoteCalNext"), 0);
        wait_until(|| {
            driver::named_text(&QString::from("remoteCalQuarter"), 0).to_string()
                == next_quarter_label
        });
        cal_offset = 1;
    }
    driver::scroll_named(&QString::from("remoteStatsFlickable"), 250.0);
    driver::settle();
    let tomorrow_cell = cell_name(&tomorrow);
    let tomorrow_acc_name =
        driver::accessible(&QString::from(&tomorrow_cell), 0, &QString::from("name")).to_string();
    let tomorrow_role =
        driver::accessible(&QString::from(&tomorrow_cell), 0, &QString::from("role")).to_string();
    let tomorrow_checked =
        driver::accessible(&QString::from(&tomorrow_cell), 0, &QString::from("checked"))
            .to_string();
    check(
        "a future unmarked cell says its mode in words and starts unchecked",
        tomorrow_acc_name.contains("office (default)")
            && tomorrow_acc_name.contains("planned")
            && tomorrow_acc_name.contains("not written")
            && tomorrow_role == "43"
            && tomorrow_checked == "false",
        format!("name={tomorrow_acc_name:?} role={tomorrow_role} checked={tomorrow_checked}"),
    );
    let planned_before = cal_counts(cal_offset).planned_remote;
    let tomorrow_page_before = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| store.journal_page(&tomorrow).ok())
        .flatten()
        .is_none();
    let clicked_future = driver::click_named(&QString::from(&tomorrow_cell), 0);
    wait_until(|| mode_on(&tomorrow) == Some(DayMode::Remote));
    driver::settle();
    let future_note = note();
    let future_checked =
        driver::accessible(&QString::from(&tomorrow_cell), 0, &QString::from("checked"))
            .to_string();
    let tomorrow_page_after = Store::open(root.join("lognotes.db"))
        .ok()
        .and_then(|store| store.journal_page(&tomorrow).ok())
        .flatten()
        .is_none();
    let clicked_future_back = driver::click_named(&QString::from(&tomorrow_cell), 0);
    wait_until(|| mode_on(&tomorrow) == Some(DayMode::Office));
    driver::settle();
    let future_back_note = note();
    let office_acc_name =
        driver::accessible(&QString::from(&tomorrow_cell), 0, &QString::from("name")).to_string();
    check(
        "clicking a future day plans it, then writes explicit office, without creating its page",
        clicked_future
            && clicked_future_back
            && future_note == announce(&tomorrow, "remote", written_on(&tomorrow))
            && future_back_note == announce(&tomorrow, "office", written_on(&tomorrow))
            && future_checked == "true"
            && office_acc_name.contains(", office, planned")
            && cal_counts(cal_offset).planned_remote == planned_before
            && cal_counts(cal_offset).planned_office >= 1
            && tomorrow_page_before
            && tomorrow_page_after,
        format!(
            "note={future_note:?} back={future_back_note:?} checked={future_checked} name={office_acc_name:?} planned_remote={} planned_office={} page={tomorrow_page_before}/{tomorrow_page_after}",
            cal_counts(cal_offset).planned_remote,
            cal_counts(cal_offset).planned_office
        ),
    );
    shot("35g-remote-calendar");

    // Back to today's quarter when the future toggle above had to shift, then today's own toggle:
    // a date up to the echoed today is done, so no planned suffix on a written today.
    if cal_offset != 0 {
        driver::click_named(&QString::from("remoteCalCurrent"), 0);
        wait_until(|| {
            driver::named_text(&QString::from("remoteCalQuarter"), 0).to_string() == quarter_label
        });
        driver::settle();
    }
    driver::scroll_named(&QString::from("remoteStatsFlickable"), 250.0);
    driver::settle();
    let today_cell = cell_name(&today);
    let clicked_today = driver::click_named(&QString::from(&today_cell), 0);
    wait_until(|| mode_on(&today) == Some(DayMode::Office));
    driver::settle();
    let today_office_note = note();
    let today_cell_office_name =
        driver::accessible(&QString::from(&today_cell), 0, &QString::from("name")).to_string();

    // The calendar pinned today office; the journal reads it as off, and switching it on and off
    // leaves the day with no saved mode, so the cell goes plain. This is the whole of the two
    // write rules: only the calendar creates explicit office, and the journal can take it away.
    driver::press_key(key::ESCAPE, modifier::NONE);
    wait_until(|| !driver::visible(&QString::from("remoteStatsPage")));
    driver::settle();
    driver::call_journal(&QString::from("open_page"), &QString::from(&today));
    wait_until(|| driver::journal_property(&QString::from("view")).to_string() == "page");
    driver::settle();
    let pinned_office_reads_off = driver::accessible(
        &QString::from("dayModeSwitch"),
        0,
        &QString::from("checked"),
    )
    .to_string()
        == "false"
        && driver::journal_property(&QString::from("page_day_mode")).to_string() == "office"
        && driver::accessible(&QString::from("dayModeSwitch"), 0, &QString::from("name"))
            .to_string()
            == switch_name(&today);
    let pinned_turned_on = driver::click_named(&QString::from("dayModeSwitch"), 0);
    wait_until(remote_today);
    driver::settle();
    let pinned_cleared = driver::click_named(&QString::from("dayModeSwitch"), 0);
    wait_until(|| today_mode().is_none());
    driver::settle();
    let journal_unpinned = pinned_turned_on
        && pinned_cleared
        && today_mode().is_none()
        && driver::journal_property(&QString::from("page_day_mode")).to_string() == ""
        && driver::focus_accessible(&QString::from("name")).to_string() == switch_name(&today);
    driver::click_named(&QString::from("journalButton"), 0);
    wait_until(|| driver::journal_property(&QString::from("view")).to_string() == "journal");
    driver::settle();
    driver::click_named(&QString::from("remoteStripPercent"), 0);
    wait_until(|| driver::visible(&QString::from("remoteStatsPage")));
    wait_until(|| {
        driver::named_text(&QString::from("remoteCalQuarter"), 0).to_string() == quarter_label
    });
    driver::scroll_named(&QString::from("remoteStatsFlickable"), 250.0);
    driver::settle();
    let plain_cell_name =
        driver::accessible(&QString::from(&today_cell), 0, &QString::from("name")).to_string();
    let plain_cell_checked =
        driver::accessible(&QString::from(&today_cell), 0, &QString::from("checked")).to_string();
    let cell_plain = plain_cell_name.contains("office (default)") && plain_cell_checked == "false";
    let clicked_today_back = driver::click_named(&QString::from(&today_cell), 0);
    wait_until(|| mode_on(&today) == Some(DayMode::Remote));
    driver::settle();
    check(
        "clicking today toggles its done mode with no planned suffix",
        clicked_today
            && today_cell_office_name.contains(", office,")
            && today_office_note == format!("{today} office")
            && pinned_office_reads_off
            && journal_unpinned
            && cell_plain
            && clicked_today_back
            && note() == format!("{today} remote"),
        format!(
            "office_note={today_office_note:?} cell_office={today_cell_office_name:?} pinned_off={pinned_office_reads_off} unpinned={journal_unpinned} plain={cell_plain}/{plain_cell_name:?}/{plain_cell_checked} remote_note={:?} written={}",
            note(),
            written_on(&today)
        ),
    );

    // Navigation, and the offset surviving a toggle in the shifted quarter (M2, end to end).
    driver::click_named(&QString::from("remoteCalNext"), 0);
    wait_until(|| {
        driver::named_text(&QString::from("remoteCalQuarter"), 0).to_string() == next_quarter_label
    });
    let current_shown_away = driver::visible(&QString::from("remoteCalCurrent"));
    // A day well inside the next quarter, never the first of January the export steps toggle later.
    let first_next = (quarter_end + chrono::TimeDelta::days(31))
        .format("%Y-%m-%d")
        .to_string();
    driver::scroll_named(&QString::from("remoteStatsFlickable"), 250.0);
    driver::settle();
    let clicked_shifted = driver::click_named(&QString::from(cell_name(&first_next)), 0);
    wait_until(|| mode_on(&first_next) == Some(DayMode::Remote));
    driver::settle();
    let header_after_toggle = driver::named_text(&QString::from("remoteCalQuarter"), 0).to_string();
    let payload_after_toggle =
        driver::journal_property(&QString::from("remote_calendar")).to_string();
    driver::click_named(&QString::from("remoteCalCurrent"), 0);
    wait_until(|| {
        driver::named_text(&QString::from("remoteCalQuarter"), 0).to_string() == quarter_label
    });
    driver::settle();
    check(
        "the arrows shift quarters, the offset survives a toggle there, and current returns",
        current_shown_away
            && clicked_shifted
            && header_after_toggle == next_quarter_label
            && payload_after_toggle.contains("\"offset\":1")
            && !driver::visible(&QString::from("remoteCalCurrent")),
        format!(
            "current_away={current_shown_away} clicked={clicked_shifted} mode={:?} header_after_toggle={header_after_toggle:?} payload_offset1={} current_back={}",
            mode_on(&first_next),
            payload_after_toggle.contains("\"offset\":1"),
            driver::visible(&QString::from("remoteCalCurrent"))
        ),
    );

    // The keyboard, on the cells themselves: click today to land focus, then walk by keys.
    driver::scroll_named(&QString::from("remoteStatsFlickable"), 250.0);
    driver::settle();
    driver::click_named(&QString::from(&today_cell), 0);
    wait_until(|| mode_on(&today) == Some(DayMode::Office));
    wait_until(|| focus_matches(&today));
    let focused_today = focus_matches(&today);
    driver::press_key(key::RIGHT, modifier::NONE);
    wait_until(|| focus_matches(&tomorrow));
    let right_ok = focus_matches(&tomorrow);
    let week_date = (parse_date(&tomorrow) + chrono::TimeDelta::days(7))
        .format("%Y-%m-%d")
        .to_string();
    driver::press_key(key::DOWN, modifier::NONE);
    wait_until(|| focus_matches(&week_date));
    let down_ok = focus_matches(&week_date);
    check(
        "arrows move focus one day and one week, following the date",
        focused_today && right_ok && down_ok,
        format!(
            "today={focused_today} right={right_ok} down={down_ok} focus={}",
            driver::focus_name()
        ),
    );
    let before_space = mode_on(&week_date);
    driver::press_key(key::SPACE, modifier::NONE);
    wait_until(|| mode_on(&week_date) == flipped(before_space));
    driver::settle();
    let space_result = mode_on(&week_date);
    let space_note_ok =
        note() == announce(&week_date, mode_word(space_result), written_on(&week_date));
    driver::press_key(key::RETURN, modifier::NONE);
    wait_until(|| mode_on(&week_date) == flipped(space_result));
    driver::settle();
    check(
        "space and enter toggle the focused cell with the click announcement",
        space_note_ok && mode_on(&week_date) == flipped(space_result),
        format!(
            "before={before_space:?} after_space={space_result:?} after_enter={:?} note={:?}",
            mode_on(&week_date),
            note()
        ),
    );
    let focused_now = driver::focus_name()
        .to_string()
        .strip_prefix("remoteCalCell-")
        .map(str::to_string)
        .unwrap_or_else(|| week_date.clone());
    let focused_day = parse_date(&focused_now);
    let month_first = chrono::NaiveDate::from_ymd_opt(focused_day.year(), focused_day.month(), 1)
        .expect("the focused month's first day")
        .format("%Y-%m-%d")
        .to_string();
    driver::press_key(key::HOME, modifier::NONE);
    wait_until(|| focus_matches(&month_first));
    let home_ok = focus_matches(&month_first);
    let month_last = {
        let (next_year, next_month) = if focused_day.month() == 12 {
            (focused_day.year() + 1, 1)
        } else {
            (focused_day.year(), focused_day.month() + 1)
        };
        chrono::NaiveDate::from_ymd_opt(next_year, next_month, 1)
            .expect("the next month's first day")
            - chrono::TimeDelta::days(1)
    }
    .format("%Y-%m-%d")
    .to_string();
    driver::press_key(key::END, modifier::NONE);
    wait_until(|| focus_matches(&month_last));
    let end_ok = focus_matches(&month_last);
    check(
        "home and end jump to the focused month's edges",
        home_ok && end_ok,
        format!(
            "home={home_ok} end={end_ok} first={month_first} last={month_last} focus={}",
            driver::focus_name()
        ),
    );
    let before_pd = driver::focus_name()
        .to_string()
        .strip_prefix("remoteCalCell-")
        .map(str::to_string)
        .unwrap_or_else(|| month_last.clone());
    let pd_day = parse_date(&before_pd);
    let expected_pd = {
        use chrono::Datelike;
        let total = pd_day.year() * 12 + (pd_day.month() - 1) as i32 + 3;
        let (target_year, target_month0) = (total.div_euclid(12), total.rem_euclid(12));
        let (after_year, after_month) = if target_month0 == 11 {
            (target_year + 1, 1)
        } else {
            (target_year, target_month0 + 2)
        };
        let last = chrono::NaiveDate::from_ymd_opt(after_year, after_month as u32, 1)
            .expect("the month after the target")
            - chrono::TimeDelta::days(1);
        chrono::NaiveDate::from_ymd_opt(
            target_year,
            (target_month0 + 1) as u32,
            pd_day.day().min(last.day()),
        )
        .expect("the clamped PageDown target")
        .format("%Y-%m-%d")
        .to_string()
    };
    driver::press_key(key::PAGEDOWN, modifier::NONE);
    wait_until(|| focus_matches(&expected_pd));
    check(
        "pagedown moves three months keeping the position, day clamped",
        focus_matches(&expected_pd),
        format!(
            "before={before_pd} expected={expected_pd} focus={} quarter={:?}",
            driver::focus_name(),
            driver::named_text(&QString::from("remoteCalQuarter"), 0).to_string()
        ),
    );
    let before_r = mode_on(&expected_pd);
    driver::press_key(key::R, modifier::CTRL | modifier::SHIFT);
    wait_until(|| mode_on(&expected_pd) == flipped(before_r));
    driver::settle();
    let r_result = mode_on(&expected_pd);
    check(
        "ctrl+shift+r toggles the focused calendar cell with the same announcement",
        r_result == flipped(before_r)
            && note() == announce(&expected_pd, mode_word(r_result), written_on(&expected_pd)),
        format!(
            "before={before_r:?} after={r_result:?} note={:?} focus={}",
            note(),
            driver::focus_name()
        ),
    );
    // The keyboard segment toggled today to office to land focus: put today back to remote, which
    // the export steps below expect, returning to today's quarter first.
    driver::click_named(&QString::from("remoteCalCurrent"), 0);
    wait_until(|| {
        driver::named_text(&QString::from("remoteCalQuarter"), 0).to_string() == quarter_label
    });
    driver::scroll_named(&QString::from("remoteStatsFlickable"), 250.0);
    driver::settle();
    driver::click_named(&QString::from(&today_cell), 0);
    wait_until(|| mode_on(&today) == Some(DayMode::Remote));
    driver::settle();
    driver::call_journal(&QString::from("apply_theme"), &QString::from("dark"));
    driver::settle();
    shot("35h-remote-calendar-dark");
    driver::call_journal(&QString::from("apply_theme"), &QString::from("light"));
    driver::settle();
    driver::press_key(key::ESCAPE, modifier::NONE);
    wait_until(|| !driver::visible(&QString::from("remoteStatsPage")));
    driver::settle();
    let escape_focus = driver::focus_name().to_string();
    let escaped = !driver::visible(&QString::from("remoteStatsPage"))
        && !escape_focus.starts_with("remoteCalCell-");
    // Reopen from the strip for the quarters checks below; opening also resets the offset.
    let reopened = driver::click_named(&QString::from("remoteStripPercent"), 0);
    wait_until(|| driver::visible(&QString::from("remoteStatsPage")));
    wait_until(|| {
        driver::named_text(&QString::from("remoteCalQuarter"), 0).to_string() == quarter_label
    });
    driver::settle();
    check(
        "escape closes the page with focus out of the cells, and reopening resets the quarter",
        escaped
            && reopened
            && driver::named_text(&QString::from("remoteCalQuarter"), 0).to_string()
                == quarter_label,
        format!(
            "focus_after_escape={escape_focus:?} reopened={reopened} quarter={:?}",
            driver::named_text(&QString::from("remoteCalQuarter"), 0).to_string()
        ),
    );

    // Back to the top for the forecast the calendar planning just changed.
    driver::scroll_named(&QString::from("remoteStatsFlickable"), 0.0);
    driver::settle();
    let (_, forecast_after_planning, _) = stats_oracle();
    let planned_after = format!(
        "{} remote planned · {} office planned",
        forecast_after_planning.planned_remote, forecast_after_planning.planned_office
    );
    check(
        "the forecast's planned counts follow planning from the calendar",
        driver::named_text(&QString::from("remoteForecastPlanned"), 0).to_string() == planned_after,
        format!(
            "planned={:?} expected={planned_after:?}",
            driver::named_text(&QString::from("remoteForecastPlanned"), 0).to_string()
        ),
    );

    // The quarters table and the cumulative total, at the bottom of the page.
    driver::scroll_named(&QString::from("remoteStatsFlickable"), 100000.0);
    driver::settle();
    // The total is over the fact as of now: planned days are not written, so planning changed
    // no quarter's fact — but read them fresh anyway, after everything above.
    let (_, _, quarters_now) = stats_oracle();
    let (total_remote, total_written) = quarters_now
        .iter()
        .fold((0usize, 0usize), |(remote, written), entry| {
            (remote + entry.remote, written + entry.written)
        });
    let total_expected = if total_written == 0 {
        "All quarters: no written days yet".to_string()
    } else {
        format!(
            "All quarters: {:.2}% remote · {} of {} written days",
            total_remote as f64 * 100.0 / total_written as f64,
            total_remote,
            total_written
        )
    };
    check(
        "the statistics page shows the cumulative total and the newest quarter first",
        driver::named_text(&QString::from("remoteStatsTotal"), 0).to_string() == total_expected
            && driver::named_text(&QString::from("remoteQuarterRow"), 0)
                .to_string()
                .starts_with(&quarter_label),
        format!(
            "total={:?} expected={total_expected:?} first_row={:?}",
            driver::named_text(&QString::from("remoteStatsTotal"), 0).to_string(),
            driver::named_text(&QString::from("remoteQuarterRow"), 0).to_string()
        ),
    );
    shot("35i-remote-stats-quarters");
    // Never leave the page scrolled away and then act on it: back to the top, then close.
    driver::scroll_named(&QString::from("remoteStatsFlickable"), 0.0);
    driver::settle();
    driver::press_key(key::ESCAPE, modifier::NONE);
    wait_until(|| !driver::visible(&QString::from("remoteStatsPage")));
    driver::settle();

    // The strip now carries the planned segment the planning just created.
    let (_, forecast_on_strip, _) = stats_oracle();
    let strip_planned_expected = {
        let (remote, office) = (
            forecast_on_strip.planned_remote,
            forecast_on_strip.planned_office,
        );
        if remote > 0 && office > 0 {
            format!("+{remote} remote planned · +{office} office planned")
        } else if remote > 0 {
            format!("+{remote} remote planned")
        } else if office > 0 {
            format!("+{office} office planned")
        } else {
            String::new()
        }
    };
    let strip_planned_shown = driver::visible(&QString::from("remoteStripPlanned"));
    let strip_planned = driver::named_text(&QString::from("remoteStripPlanned"), 0).to_string();
    check(
        "the strip adds the planned segment once future days are planned",
        (strip_planned_expected.is_empty() && !strip_planned_shown)
            || (!strip_planned_expected.is_empty()
                && strip_planned_shown
                && strip_planned == strip_planned_expected),
        format!(
            "shown={strip_planned_shown} segment={strip_planned:?} expected={strip_planned_expected:?}"
        ),
    );
    shot("35a2-remote-strip-planned");

    // Blur the editor for good: Ctrl+K clears the caret's claim on focus, and the sidebar
    // toggle then holds focus outside every editor (closing Settings alone hands focus back
    // to the column's current editor). The current row is whichever block held the caret.
    driver::press_key(key::K, modifier::CTRL);
    driver::wait_ms(400);
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::wait_ms(300);
    let toggle_blurred = driver::click_named(&QString::from("sidebarButton"), 0);
    driver::wait_ms(400);
    let focus_without_editor = driver::focus_name().to_string();
    let blurred_without_editor = toggle_blurred && focus_without_editor == "sidebarButton";

    driver::press_key(key::S, modifier::CTRL | modifier::SHIFT);
    driver::wait_ms(400);
    let picker_without_editor = driver::visible(&QString::from("datePopupContent"));
    shot("35e-schedule-picker-no-editor");
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::wait_ms(400);
    check(
        "ctrl+shift+s without an editor opens the picker for the current block",
        blurred_without_editor
            && picker_without_editor
            && !driver::visible(&QString::from("datePopupContent")),
        format!(
            "before={focus_without_editor:?} picker={picker_without_editor} open={} focus={}",
            driver::visible(&QString::from("datePopupContent")),
            driver::focus_name()
        ),
    );

    // Whichever day toggles is the current row's day; the first press alone is the flip that gets
    // counted, and a second press toggles it back between remote and office.
    let remote_flags = || {
        let store = Store::open(root.join("lognotes.db")).expect("open the remote flags store");
        let mut flags = Vec::new();
        for page in store.journal_pages().expect("list the journal pages") {
            if let Some(date) = &page.journal_date {
                let mode = store.day_mode(date).expect("the mode");
                flags.push((date.clone(), mode));
            }
        }
        flags
    };
    let flags_before_toggle = remote_flags();
    driver::press_key(key::R, modifier::CTRL | modifier::SHIFT);
    wait_until(|| remote_flags() != flags_before_toggle);
    driver::settle();
    let flags_after_toggle = remote_flags();
    let flipped_day = flags_before_toggle.iter().find(|(date, mode)| {
        flags_after_toggle
            .iter()
            .find(|(after_date, _)| after_date == date)
            .is_some_and(|(_, after_mode)| after_mode != mode)
    });
    let flipped = flags_before_toggle
        .iter()
        .filter(|(date, mode)| {
            flags_after_toggle
                .iter()
                .find(|(after_date, _)| after_date == date)
                .is_some_and(|(_, after_mode)| after_mode != mode)
        })
        .count();
    let (flipped_date, toggled_back) = match flipped_day {
        Some((date, _)) => {
            let back = match mode_on(date) {
                Some(DayMode::Remote) => None,
                _ => Some(DayMode::Remote),
            };
            (date.clone(), back)
        }
        None => (String::new(), None),
    };
    driver::press_key(key::R, modifier::CTRL | modifier::SHIFT);
    wait_until(|| remote_flags() != flags_after_toggle);
    driver::settle();
    let toggled_back_ok = mode_on(&flipped_date) == toggled_back;
    check(
        "ctrl+shift+r without an editor toggles the current journal day",
        blurred_without_editor && flipped == 1 && toggled_back_ok,
        format!(
            "before={focus_without_editor:?} flipped={flipped} day={flipped_date} back={toggled_back_ok} flags={flags_after_toggle:?}",
        ),
    );
    driver::click_named(&QString::from("sidebarButton"), 0);
    driver::wait_ms(400);

    driver::call_journal(&QString::from("open_page"), &QString::from("2027-01-01"));
    wait_until(|| driver::journal_property(&QString::from("view")).to_string() == "page");
    driver::settle();
    let future_switch_fresh_off = driver::accessible(
        &QString::from("dayModeSwitch"),
        0,
        &QString::from("checked"),
    )
    .to_string()
        == "false";
    driver::click_block(0);
    wait_until(|| driver::focus_name().to_string() == "blockEditor");
    // Toggle the unwritten future day from its day page: the announcement carries both suffixes.
    driver::press_key(key::R, modifier::CTRL | modifier::SHIFT);
    wait_until(|| {
        driver::journal_property(&QString::from("page_day_mode")).to_string() == "remote"
    });
    driver::settle();
    let empty_announced =
        note() == "2027-01-01 remote (planned) \u{2014} will count once the day has notes";
    let empty_marked = Store::open(root.join("lognotes.db"))
        .ok()
        .map(|store| {
            store.day_mode("2027-01-01").ok().flatten() == Some(DayMode::Remote)
                && store.journal_page("2027-01-01").ok().flatten().is_none()
        })
        .unwrap_or(false);
    check(
        "an empty day can be marked without creating a page row",
        empty_marked
            && empty_announced
            && driver::journal_property(&QString::from("page_day_mode")).to_string() == "remote",
        format!(
            "page_day_mode={} stored={} announced={} note={:?}",
            driver::journal_property(&QString::from("page_day_mode")),
            empty_marked,
            empty_announced,
            note()
        ),
    );
    // The future day's header says planned while its switch is on, in the switch's name too; a
    // press turns it off, which clears the row and drops the word, and another turns it back on.
    let planned_shown = driver::visible(&QString::from("dayPagePlanned"))
        && driver::named_text(&QString::from("dayPagePlanned"), 0).to_string() == "planned";
    let future_switch_name =
        driver::accessible(&QString::from("dayModeSwitch"), 0, &QString::from("name")).to_string();
    let future_switch_checked = driver::accessible(
        &QString::from("dayModeSwitch"),
        0,
        &QString::from("checked"),
    )
    .to_string();
    shot("35c-switch-future-planned");
    let cleared = driver::click_named(&QString::from("dayModeSwitch"), 0);
    wait_until(|| driver::journal_property(&QString::from("page_day_mode")).to_string() == "");
    driver::settle();
    let cleared_store = mode_on("2027-01-01").is_none();
    let planned_gone = !driver::visible(&QString::from("dayPagePlanned"));
    let cleared_switch_checked = driver::accessible(
        &QString::from("dayModeSwitch"),
        0,
        &QString::from("checked"),
    )
    .to_string();
    let turned_back_on = driver::click_named(&QString::from("dayModeSwitch"), 0);
    wait_until(|| {
        driver::journal_property(&QString::from("page_day_mode")).to_string() == "remote"
    });
    driver::settle();
    check(
        "a future day page shows planned while on, and its switch clears and saves the day",
        future_switch_fresh_off
            && planned_shown
            && future_switch_name == planned_switch_name("2027-01-01")
            && future_switch_checked == "true"
            && cleared
            && cleared_store
            && planned_gone
            && cleared_switch_checked == "false"
            && turned_back_on
            && mode_on("2027-01-01") == Some(DayMode::Remote)
            && driver::visible(&QString::from("dayPagePlanned")),
        format!(
            "fresh_off={future_switch_fresh_off} planned={planned_shown} name={future_switch_name:?} checked={future_switch_checked} cleared={cleared}/{cleared_store}/{planned_gone}/{cleared_switch_checked} back_on={turned_back_on} stored={:?}",
            mode_on("2027-01-01")
        ),
    );
    driver::click_named(&QString::from("journalButton"), 0);
    wait_until(|| driver::journal_property(&QString::from("view")).to_string() == "journal");
    driver::settle();

    let remote_export = root.join("remote-export");
    driver::call_journal(
        &QString::from("export_to"),
        &QString::from(remote_export.to_string_lossy().as_ref()),
    );
    // Not a bare "could not": the refusal note above starts with those words already.
    wait_until(|| note().starts_with("Exported") || note().starts_with("could not export"));
    let remote_file = remote_export.join(format!("journals/{}.md", today.replace('-', "_")));
    let exported = std::fs::read_to_string(&remote_file).unwrap_or_default();
    check(
        "a remote day exports remote-work:: true as its first line",
        exported.starts_with("remote-work:: true\n"),
        format!(
            "file={} head={:?}",
            remote_file.display(),
            exported.lines().next().unwrap_or("")
        ),
    );

    // Open today so the block click lands in today, not in whichever day the column shows first.
    driver::call_journal(&QString::from("open_page"), &QString::from(&today));
    wait_until(|| driver::journal_property(&QString::from("view")).to_string() == "page");
    driver::click_block(0);
    wait_until(|| driver::focus_name().to_string() == "blockEditor");
    driver::settle();
    driver::press_key(key::R, modifier::CTRL | modifier::SHIFT);
    wait_until(|| today_mode().is_none());
    driver::settle();
    check(
        "Ctrl+Shift+R clears the day of the focused block",
        today_mode().is_none() && note() == format!("{today} office"),
        format!("mode={:?} note={:?}", today_mode(), note()),
    );
    shot("35c-remote-shortcut-office");

    driver::call_journal(
        &QString::from("import_from"),
        &QString::from(remote_export.to_string_lossy().as_ref()),
    );
    wait_until(|| note().starts_with("Imported") || note().starts_with("could not import"));
    wait_until(remote_today);
    check(
        "importing the folder restores the day remote from the file",
        remote_today(),
        format!("note={:?} remote={}", note(), remote_today()),
    );
    shot("35d-remote-round-trip");

    // The card click above left the journal scrolled to its day, and `blocks` below reads today's
    // row. Open today so the first visible editor is the block the check reads back.
    driver::call_journal(&QString::from("open_page"), &QString::from(&today));
    wait_until(|| driver::journal_property(&QString::from("view")).to_string() == "page");
    driver::settle();

    today
}

pub(super) fn run_completion_and_close(
    root: &std::path::Path,
    check: &mut impl FnMut(&str, bool, String),
    shot: &impl Fn(&str),
    today: String,
) {
    // ---- `[[` and `#` completion: core-ranked candidates, tags, and the limit ------------------
    // Pages for the steps below, created the way a person creates them: typed links and tags, saved.
    driver::press_key(key::END, modifier::CTRL);
    driver::wait_ms(100);
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::type_text(&QString::from("[[Zapple]] [[Zapricot]] #Zephyr #Zebra"));
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    driver::press_key(key::END, modifier::CTRL);
    driver::wait_ms(100);
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::type_text(&QString::from(
        "[[Limit01]] [[Limit02]] [[Limit03]] [[Limit04]] [[Limit05]]",
    ));
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    driver::press_key(key::END, modifier::CTRL);
    driver::wait_ms(100);
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::type_text(&QString::from(
        "[[Limit06]] [[Limit07]] [[Limit08]] [[Limit09]] [[Limit10]]",
    ));
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    wait_until(|| {
        let store = Store::open(root.join("lognotes.db")).expect("the store");
        store.page_by_name("zapricot").expect("a lookup").is_some()
            && store.page_by_name("zebra").expect("a lookup").is_some()
            && store.page_by_name("limit10").expect("a lookup").is_some()
    });

    // Open Zapple first and Zapricot second: Zapricot is the more recent visit, Zapple the
    // alphabetically earlier name, so only recency can put Zapricot first.
    driver::call_journal(&QString::from("open_page"), &QString::from("Zapple"));
    wait_until(|| driver::named_text(&QString::from("pageHeading"), 0).to_string() == "Zapple");
    driver::call_journal(&QString::from("open_page"), &QString::from("Zapricot"));
    wait_until(|| driver::named_text(&QString::from("pageHeading"), 0).to_string() == "Zapricot");
    driver::call_journal(&QString::from("open_page"), &QString::from(&today));
    wait_until(|| driver::journal_property(&QString::from("view")).to_string() == "page");
    driver::click_block(0);
    wait_until(|| driver::focus_name().to_string() == "blockEditor");
    driver::settle();

    driver::press_key(key::END, modifier::CTRL);
    driver::wait_ms(100);
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::type_text(&QString::from("[[Zap"));
    wait_until(|| driver::visible(&QString::from("linkRow")));
    check(
        "a more recently opened prefix beats alphabetical order in [[ completion",
        driver::named_text(&QString::from("linkName"), 0).to_string() == "Zapricot"
            && driver::named_text(&QString::from("linkName"), 1).to_string() == "Zapple",
        format!(
            "first={:?} second={:?}",
            driver::named_text(&QString::from("linkName"), 0).to_string(),
            driver::named_text(&QString::from("linkName"), 1).to_string()
        ),
    );
    shot("35e-link-ranking");
    driver::press_key(key::DOWN, modifier::NONE);
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    check(
        "down then enter inserts the second completion",
        blocks(&root).iter().any(|block| block == "[[Zapple]]"),
        format!("blocks={:?}", blocks(&root)),
    );

    driver::press_key(key::END, modifier::CTRL);
    driver::wait_ms(100);
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::type_text(&QString::from("[[Zap"));
    wait_until(|| driver::visible(&QString::from("linkRow")));
    driver::type_text(&QString::from("p"));
    wait_until(|| {
        driver::named_text(&QString::from("linkName"), 0).to_string() == "Zapple"
            && driver::named_text(&QString::from("linkName"), 1)
                .to_string()
                .is_empty()
    });
    shot("35e2-link-filter");
    check(
        "typing more narrows the [[ list to the names still matching",
        driver::named_text(&QString::from("linkName"), 0).to_string() == "Zapple"
            && driver::named_text(&QString::from("linkName"), 1)
                .to_string()
                .is_empty(),
        format!(
            "first={:?} second={:?} completion={}",
            driver::named_text(&QString::from("linkName"), 0).to_string(),
            driver::named_text(&QString::from("linkName"), 1).to_string(),
            driver::journal_property(&QString::from("completion"))
        ),
    );
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    check(
        "esc leaves a typed [[ query exactly as typed",
        blocks(&root).iter().any(|block| block == "[[Zapp"),
        format!("blocks={:?}", blocks(&root)),
    );

    driver::press_key(key::END, modifier::CTRL);
    driver::wait_ms(100);
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::type_text(&QString::from(format!("[[{today}").as_str()));
    wait_until(|| driver::visible(&QString::from("linkRow")));
    check(
        "a written day is offered in [[ completion",
        driver::named_text(&QString::from("linkName"), 0).to_string() == today,
        format!(
            "first={:?}",
            driver::named_text(&QString::from("linkName"), 0).to_string()
        ),
    );
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();

    driver::press_key(key::END, modifier::CTRL);
    driver::wait_ms(100);
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::type_text(&QString::from(format!("#{today}").as_str()));
    wait_until(|| driver::visible(&QString::from("linkRow")));
    check(
        "a written day is offered as a #tag",
        driver::named_text(&QString::from("linkName"), 0).to_string() == format!("#{today}"),
        format!(
            "first={:?}",
            driver::named_text(&QString::from("linkName"), 0).to_string()
        ),
    );
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();

    driver::press_key(key::END, modifier::CTRL);
    driver::wait_ms(100);
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::type_text(&QString::from("#Ze"));
    wait_until(|| driver::visible(&QString::from("linkRow")));
    check(
        "typing # offers the single-token pages beside the caret without taking focus",
        driver::visible(&QString::from("linkRow"))
            && driver::named_text(&QString::from("linkName"), 0).to_string() == "#Zebra"
            && driver::named_text(&QString::from("linkName"), 1).to_string() == "#Zephyr"
            && driver::focus_name().to_string() == "blockEditor",
        format!(
            "first={:?} second={:?} focus={}",
            driver::named_text(&QString::from("linkName"), 0).to_string(),
            driver::named_text(&QString::from("linkName"), 1).to_string(),
            driver::focus_name()
        ),
    );
    driver::type_text(&QString::from("p"));
    wait_until(|| {
        driver::named_text(&QString::from("linkName"), 0).to_string() == "#Zephyr"
            && driver::named_text(&QString::from("linkName"), 1)
                .to_string()
                .is_empty()
    });
    check(
        "typing more after # narrows the tag list",
        driver::named_text(&QString::from("linkName"), 0).to_string() == "#Zephyr"
            && driver::named_text(&QString::from("linkName"), 1)
                .to_string()
                .is_empty(),
        format!(
            "first={:?} second={:?}",
            driver::named_text(&QString::from("linkName"), 0).to_string(),
            driver::named_text(&QString::from("linkName"), 1).to_string()
        ),
    );
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    // The caret sits right after the inserted tag, so the next keystroke lands there. A space
    // also ends the token, where a `!` would reopen completion with `!` in the query.
    driver::type_text(&QString::from(" "));
    driver::settle();
    shot("35f-tag-complete");
    check(
        "enter inserts #Name with the caret after it and no brackets",
        blocks(&root).iter().any(|block| block == "#Zephyr ")
            && driver::focus_name().to_string() == "blockEditor",
        format!("blocks={:?} focus={}", blocks(&root), driver::focus_name()),
    );

    driver::press_key(key::END, modifier::CTRL);
    driver::wait_ms(100);
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::type_text(&QString::from("#Zephyr"));
    wait_until(|| driver::visible(&QString::from("linkRow")));
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    check(
        "esc leaves a typed #tag exactly as typed",
        blocks(&root).iter().any(|block| block == "#Zephyr"),
        format!("blocks={:?}", blocks(&root)),
    );

    driver::press_key(key::END, modifier::CTRL);
    driver::wait_ms(100);
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::type_text(&QString::from("#Can"));
    driver::settle();
    check(
        "a page with spaces is not offered under #",
        !driver::visible(&QString::from("linkRow")),
        format!(
            "first={:?} focus={}",
            driver::named_text(&QString::from("linkName"), 0).to_string(),
            driver::focus_name()
        ),
    );
    // The token still owns Enter (an unmatched query commits), so dismiss it before splitting.
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();

    driver::press_key(key::END, modifier::CTRL);
    driver::wait_ms(100);
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::type_text(&QString::from("#Brandnewtag"));
    driver::settle();
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    wait_until(|| {
        Store::open(root.join("lognotes.db"))
            .ok()
            .and_then(|store| store.page_by_name("brandnewtag").ok().flatten())
            .is_some()
    });
    check(
        "enter on an unmatched #tag closes it as #query and saving creates the page",
        blocks(&root).iter().any(|block| block == "#Brandnewtag")
            && Store::open(root.join("lognotes.db"))
                .expect("the store")
                .page_by_name("brandnewtag")
                .expect("a lookup")
                .is_some(),
        format!("blocks={:?}", blocks(&root)),
    );

    driver::press_key(key::END, modifier::CTRL);
    driver::wait_ms(100);
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::type_text(&QString::from("[[Brandnew"));
    wait_until(|| driver::visible(&QString::from("linkRow")));
    check(
        "the page the tag created is offered in [[ completion afterwards",
        driver::named_text(&QString::from("linkName"), 0).to_string() == "Brandnewtag",
        format!(
            "first={:?}",
            driver::named_text(&QString::from("linkName"), 0).to_string()
        ),
    );
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();

    driver::press_key(key::END, modifier::CTRL);
    driver::wait_ms(100);
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::type_text(&QString::from("#"));
    wait_until(|| driver::visible(&QString::from("linkRow")));
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    check(
        "enter on an empty # query inserts nothing",
        blocks(&root).iter().any(|block| block == "#")
            && !driver::visible(&QString::from("linkRow")),
        format!("blocks={:?}", blocks(&root)),
    );

    driver::press_key(key::END, modifier::CTRL);
    driver::wait_ms(100);
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::type_text(&QString::from("[["));
    wait_until(|| driver::visible(&QString::from("linkRow")));
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    check(
        "enter on an empty [[ query inserts nothing",
        blocks(&root).iter().any(|block| block == "[[")
            && !driver::visible(&QString::from("linkRow")),
        format!("blocks={:?}", blocks(&root)),
    );

    driver::press_key(key::END, modifier::CTRL);
    driver::wait_ms(100);
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::type_text(&QString::from("[[Limit"));
    wait_until(|| driver::visible(&QString::from("linkMore")));
    check(
        "more matches than the limit show a +N more row",
        driver::named_text(&QString::from("linkMore"), 0).to_string() == "+2 more"
            && driver::named_text(&QString::from("linkName"), 0).to_string() == "Limit01"
            && driver::named_text(&QString::from("linkName"), 7).to_string() == "Limit08",
        format!(
            "more={:?} first={:?} eighth={:?}",
            driver::named_text(&QString::from("linkMore"), 0).to_string(),
            driver::named_text(&QString::from("linkName"), 0).to_string(),
            driver::named_text(&QString::from("linkName"), 7).to_string()
        ),
    );
    shot("35g-link-more");
    driver::press_key(key::DOWN, modifier::NONE);
    driver::press_key(key::DOWN, modifier::NONE);
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    check(
        "down and enter still pick among the names shown past the +N row",
        blocks(&root).iter().any(|block| block == "[[Limit03]]"),
        format!("blocks={:?}", blocks(&root)),
    );

    // Up from the first name wraps to the last *name*, not onto the +N row: the row is an
    // indicator, so a ninth item would be picked here and insert the wrong text.
    driver::press_key(key::END, modifier::CTRL);
    driver::wait_ms(100);
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::type_text(&QString::from("[[Limit"));
    wait_until(|| driver::visible(&QString::from("linkMore")));
    driver::press_key(key::UP, modifier::NONE);
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    check(
        "up from the first name wraps to the last name, not onto the +N row",
        blocks(&root).iter().any(|block| block == "[[Limit08]]"),
        format!("blocks={:?}", blocks(&root)),
    );

    driver::press_key(key::END, modifier::CTRL);
    driver::wait_ms(100);
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::type_text(&QString::from("[[Brand New Page"));
    wait_until(|| {
        driver::named_text(&QString::from("linkCreateLabel"), 0).to_string()
            == "Create page “Brand New Page”"
    });
    check(
        "a [[ query with no match offers a create row",
        driver::visible(&QString::from("linkCreateRow"))
            && driver::named_text(&QString::from("linkCreateLabel"), 0).to_string()
                == "Create page “Brand New Page”",
        format!(
            "row={} label={:?}",
            driver::visible(&QString::from("linkCreateRow")),
            driver::named_text(&QString::from("linkCreateLabel"), 0)
        ),
    );
    driver::press_key(key::RETURN, modifier::NONE);
    let create_row = row_with("[[Brand New Page]]");
    let created_link = driver::editor_text(create_row).to_string();
    let page_created = Store::open(root.join("lognotes.db"))
        .expect("the store")
        .page_by_name("Brand New Page")
        .expect("a lookup")
        .is_some();
    check(
        "the [[ create row inserts the link without creating the page",
        created_link.contains("[[Brand New Page]]") && !page_created,
        format!("editor={created_link:?} page_created={page_created}"),
    );
    driver::settle();

    driver::press_key(key::END, modifier::CTRL);
    driver::wait_ms(100);
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::type_text(&QString::from("[[Canvas"));
    wait_until(|| driver::named_text(&QString::from("linkName"), 0).to_string() == "Canvas Source");
    check(
        "a matching name suppresses the create row",
        driver::visible(&QString::from("linkName"))
            && driver::named_text(&QString::from("linkName"), 0).to_string() == "Canvas Source"
            && !driver::visible(&QString::from("linkCreateRow")),
        format!(
            "first={:?} create={}",
            driver::named_text(&QString::from("linkName"), 0),
            driver::visible(&QString::from("linkCreateRow"))
        ),
    );
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();

    driver::press_key(key::END, modifier::CTRL);
    driver::wait_ms(100);
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::type_text(&QString::from("`#Fresh`"));
    driver::settle();
    check(
        "typing # inside inline code opens no tag menu",
        !driver::visible(&QString::from("linkRow")),
        format!("focus={}", driver::focus_name()),
    );

    driver::press_key(key::END, modifier::CTRL);
    driver::wait_ms(100);
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::type_text(&QString::from("`[[Fresh]]`"));
    driver::settle();
    check(
        "typing [[ inside inline code opens no link menu",
        !driver::visible(&QString::from("linkRow")),
        format!("focus={}", driver::focus_name()),
    );

    driver::press_key(key::END, modifier::CTRL);
    driver::wait_ms(100);
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::type_text(&QString::from("```"));
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::type_text(&QString::from("#Fresh"));
    driver::settle();
    check(
        "typing # inside a fence opens no tag menu",
        !driver::visible(&QString::from("linkRow")),
        format!("focus={}", driver::focus_name()),
    );
    shot("35h-tag-in-fence");

    // ---- Ctrl+K leading rows: go to a date and create a page without a button -----------------
    driver::press_key(key::K, modifier::CTRL);
    wait_until(|| driver::focus_name().to_string() == "searchField");
    driver::type_text(&QString::from("U5 Fresh Page"));
    wait_until(|| {
        driver::named_text(&QString::from("searchTitle"), 0).to_string()
            == "Create page “U5 Fresh Page”"
    });
    check(
        "Ctrl+K offers a create row for a fresh name",
        driver::named_text(&QString::from("searchTitle"), 0).to_string()
            == "Create page “U5 Fresh Page”",
        format!(
            "first={:?} count={} field={:?} focus={} selected={} open={} hits={}",
            driver::named_text(&QString::from("searchTitle"), 0),
            driver::search_count(),
            driver::named_string(&QString::from("searchField"), &QString::from("text")),
            driver::focus_name(),
            driver::named_string(
                &QString::from("mainWindow"),
                &QString::from("searchSelected")
            ),
            driver::named_bool(&QString::from("mainWindow"), &QString::from("searchOpen")),
            driver::journal_property(&QString::from("hits"))
        ),
    );
    driver::press_key(key::RETURN, modifier::NONE);
    wait_until(|| {
        driver::journal_property(&QString::from("view")).to_string() == "page"
            && driver::journal_property(&QString::from("page_name")).to_string() == "U5 Fresh Page"
    });
    driver::type_text(&QString::from("first block on a new page"));
    driver::settle();
    let fresh = Store::open(root.join("lognotes.db")).expect("the store");
    let fresh_page = fresh
        .page_by_name("U5 Fresh Page")
        .expect("a lookup")
        .expect("the page was created");
    let fresh_blocks = fresh.page_blocks(fresh_page.id).expect("blocks");
    check(
        "Enter on the Ctrl+K create row opens a writable new page",
        fresh_blocks
            .iter()
            .any(|block| block.content == "first block on a new page"),
        format!(
            "page={:?} blocks={:?}",
            fresh_page.name,
            fresh_blocks
                .iter()
                .map(|block| &block.content)
                .collect::<Vec<_>>()
        ),
    );

    driver::press_key(key::K, modifier::CTRL);
    wait_until(|| driver::focus_name().to_string() == "searchField");
    driver::type_text(&QString::from("2030-01-02"));
    wait_until(|| {
        driver::named_text(&QString::from("searchTitle"), 0).to_string() == "Go to “2030-01-02”"
    });
    check(
        "Ctrl+K offers a go-to row for a strict date",
        driver::named_text(&QString::from("searchTitle"), 0).to_string() == "Go to “2030-01-02”",
        format!(
            "first={:?}",
            driver::named_text(&QString::from("searchTitle"), 0)
        ),
    );
    driver::press_key(key::RETURN, modifier::NONE);
    wait_until(|| {
        driver::journal_property(&QString::from("view")).to_string() == "page"
            && driver::journal_property(&QString::from("page_name")).to_string() == "2030-01-02"
    });
    let date_store = Store::open(root.join("lognotes.db")).expect("the store");
    let date_page = date_store
        .page_by_name("2030-01-02")
        .expect("a lookup")
        .is_some();
    let date_day = date_store
        .journal_page("2030-01-02")
        .expect("a lookup")
        .is_some();
    check(
        "the Ctrl+K date row opens the day without writing a row",
        !date_page && !date_day,
        format!("page={date_page} journal={date_day}"),
    );

    driver::press_key(key::K, modifier::CTRL);
    wait_until(|| driver::focus_name().to_string() == "searchField");
    driver::type_text(&QString::from("Bad ] Name"));
    driver::wait_ms(300);
    let bracket_title = driver::named_text(&QString::from("searchTitle"), 0).to_string();
    check(
        "a Ctrl+K query with a bracket gets no create row",
        !bracket_title.starts_with("Create page ") && !bracket_title.starts_with("Go to “"),
        format!("count={} title={bracket_title:?}", driver::search_count()),
    );
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::wait_ms(200);

    check(
        "page creation has no sidebar button",
        !driver::visible(&QString::from("newPageButton")),
        format!(
            "visible={}",
            driver::visible(&QString::from("newPageButton"))
        ),
    );

    // Open today again from the quick switcher. A page opened this way resets the remembered
    // caret and puts it in the day's first block, which is where the close test below types;
    // a bare reopen kept the caret in the block these steps ended on.
    driver::press_key(key::K, modifier::CTRL);
    wait_until(|| driver::focus_name().to_string() == "searchField");
    driver::type_text(&QString::from(&today));
    wait_until(|| driver::visible(&QString::from("searchList")));
    driver::press_key(key::RETURN, modifier::NONE);
    wait_until(|| driver::journal_property(&QString::from("view")).to_string() == "page");
    driver::settle();

    // The close test below types into row 0, so leave the caret there.
    driver::click_block(0);
    wait_until(|| driver::focus_name().to_string() == "blockEditor");
    driver::settle();

    // Quit straight after a keystroke: the debounce has not fired, so only the close handler can
    // save it. This is the difference between losing and keeping the last thing you typed.
    let before_flush = blocks(&root);
    driver::press_key(key::END, modifier::CTRL);
    driver::wait_ms(100);
    driver::type_text(&QString::from(" now"));
    let typed = driver::editor_text(0);
    let focus = driver::focus_name();
    driver::close_window();
    driver::wait_ms(400);
    let after_flush = blocks(&root);
    check(
        "closing flushed text typed within the debounce window",
        !before_flush.is_empty()
            && after_flush.len() == before_flush.len()
            && after_flush[0] == format!("{} now", before_flush[0]),
        format!("{before_flush:?} -> {after_flush:?} editor={typed:?} focus={focus}"),
    );
}
