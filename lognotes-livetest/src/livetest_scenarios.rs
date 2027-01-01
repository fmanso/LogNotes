//! Extracted from `livetest.rs` (agent-efficiency split): same scenario code, smaller
//! file to read. Items are `pub(super)`; `super` re-exports them for the entry points.

use super::ai_scenarios::*;
use super::*;

pub(super) fn run_open_and_blocks(
    root: &std::path::Path,
    check: &mut impl FnMut(&str, bool, String),
    shot: &impl Fn(&str),
) {
    shot("01-open");
    // A window nobody can see still screenshots, so its visibility is asserted rather than assumed.
    check(
        "the window is on screen",
        driver::window_visible(),
        "window()->isVisible()".to_string(),
    );
    check(
        "caret is in today's block on launch",
        driver::focus_name().to_string() == "blockEditor",
        format!("focus={}", driver::focus_name()),
    );
    check(
        "the column loaded",
        driver::row_count() >= 2,
        format!("rows={}", driver::row_count()),
    );
    // Only the Linux/macOS branches keep the compositor frame; Windows deliberately sets the
    // expanded-client-area flag so the top bar can act as the title bar. On Windows the check is not
    // applicable, and the run says so instead of failing on the expected flag.
    if cfg!(windows) {
        println!(
            "N/A linux keeps its own window frame: not applicable on Windows: the app draws its own frame (ExpandedClientAreaHint)"
        );
    } else {
        check(
            "linux keeps its own window frame",
            !driver::window_expands_client_area(),
            "flags expand client area".to_string(),
        );
    }
    let placeholder = driver::named_text(&QString::from("searchPlaceholder"), 0).to_string();
    let search_width =
        driver::named_string(&QString::from("searchFieldBox"), &QString::from("width"))
            .to_string()
            .parse::<f64>()
            .unwrap_or(0.0);
    check(
        "the top bar search keeps its full placeholder",
        driver::visible(&QString::from("searchPlaceholder"))
            && placeholder == "Search pages and notes…"
            && search_width >= 200.0,
        format!("placeholder={placeholder:?} width={search_width}"),
    );

    driver::type_text(&QString::from("hello world"));
    driver::settle();
    shot("02-typed");
    check(
        "typing reached the store",
        blocks(&root) == ["hello world"],
        format!("blocks={:?}", blocks(&root)),
    );

    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    shot("03-enter");
    check(
        "enter split the block and left an empty one",
        blocks(&root) == ["hello world", ""],
        format!("blocks={:?}", blocks(&root)),
    );
    wait_until(|| driver::focus_name().to_string() == "blockEditor");
    check(
        "the caret followed into the new block",
        driver::focus_name().to_string() == "blockEditor",
        format!("focus={}", driver::focus_name()),
    );

    driver::type_text(&QString::from("second"));
    driver::settle();
    shot("04-second-block");
    check(
        "typing continues in the new block",
        blocks(&root) == ["hello world", "second"],
        format!("blocks={:?}", blocks(&root)),
    );

    // Up/Down at the text edge move the caret into the neighbouring block, and a keystroke lands
    // there immediately afterwards.
    driver::press_key(key::UP, modifier::NONE);
    driver::settle();
    driver::type_text(&QString::from("!"));
    driver::settle();
    check(
        "up from the first line moves to the previous block and takes a keystroke",
        blocks(&root) == ["hello world!", "second"],
        format!("blocks={:?}", blocks(&root)),
    );
    driver::press_key(key::Z, modifier::CTRL);
    driver::settle();
    driver::press_key(key::DOWN, modifier::NONE);
    driver::settle();
    driver::type_text(&QString::from("?"));
    driver::settle();
    check(
        "down from the last line moves to the next block and takes a keystroke",
        blocks(&root) == ["hello world", "?second"],
        format!("blocks={:?}", blocks(&root)),
    );
    driver::press_key(key::Z, modifier::CTRL);
    driver::settle();
    check(
        "the navigation edits undo back to the original text",
        blocks(&root) == ["hello world", "second"],
        format!("blocks={:?}", blocks(&root)),
    );

    // Put the caret back in the second block for the indent step.
    driver::click_block_at(row_with("second"), 0.25);
    driver::settle();

    driver::press_key(key::TAB, modifier::NONE);
    driver::settle();
    shot("05-indent");
    check(
        "tab indented the block",
        depths(&root) == [0, 1],
        format!("depths={:?}", depths(&root)),
    );
    let guides = driver::visible(&QString::from("indentGuide"));
    check(
        "the nested block draws its indent guides",
        guides,
        format!("indentGuide visible={guides}"),
    );

    // Folding hides the child, and unfolding restores it; neither enters undo.
    let rows_before_fold = driver::row_count();
    driver::click_named(&QString::from("foldButton"), 0);
    driver::settle();
    check(
        "folding hides a block's children",
        driver::row_count() < rows_before_fold,
        format!("{} -> {}", rows_before_fold, driver::row_count()),
    );
    driver::click_named(&QString::from("foldButton"), 0);
    driver::settle();
    check(
        "unfolding brings them back",
        driver::row_count() == rows_before_fold,
        format!("{} -> {}", rows_before_fold, driver::row_count()),
    );

    let fold_size = driver::named_size(&QString::from("foldButton"), 0).to_string();
    let (fold_w, fold_h) = fold_size
        .split_once('x')
        .map(|(w, h)| {
            (
                w.trim().parse::<f64>().unwrap_or(0.0),
                h.trim().parse::<f64>().unwrap_or(0.0),
            )
        })
        .unwrap_or((0.0, 0.0));
    check(
        "the fold target is at least 24x24 DIP",
        fold_w >= 24.0 && fold_h >= 24.0,
        format!("foldButton {fold_size}"),
    );
    let fold_name =
        driver::accessible(&QString::from("foldButton"), 0, &QString::from("name")).to_string();
    let fold_role =
        driver::accessible(&QString::from("foldButton"), 0, &QString::from("role")).to_string();
    check(
        "the fold control announces Fold block and the Button role",
        fold_name == "Fold block" && fold_role == "43",
        format!("name={fold_name:?} role={fold_role}"),
    );
    // A plain block has no task control in its gutter: just its bullet.
    check(
        "plain blocks show bullets and no task box",
        driver::visible(&QString::from("blockBullet"))
            && !driver::visible(&QString::from("blockCheck")),
        format!(
            "bullet={} box={}",
            driver::visible(&QString::from("blockBullet")),
            driver::visible(&QString::from("blockCheck"))
        ),
    );

    // Ctrl+. on the parent folds it, flushing a character typed inside the debounce window, and
    // the caret stays on the parent.
    driver::click_block_at(row_with("hello world"), 0.25);
    driver::settle();
    driver::type_text(&QString::from("?"));
    driver::press_key(key::PERIOD, modifier::CTRL);
    driver::settle();
    shot("05a-keyboard-fold");
    let parent_folded = rows(&root)
        .first()
        .map(|row| row.collapsed)
        .unwrap_or(false);
    check(
        "ctrl+. folds the current block and flushes the pending text",
        parent_folded
            && rows(&root)[0].content.contains('?')
            && driver::row_count() < rows_before_fold,
        format!(
            "collapsed={parent_folded} rows={} blocks={:?}",
            driver::row_count(),
            blocks(&root)
        ),
    );
    // The fold is not on the undo stack: Ctrl+Z takes back the flushed "?", and the parent
    // stays folded. The "?" stays undone, which is where the text was before this section.
    driver::press_key(key::Z, modifier::CTRL);
    driver::settle();
    let still_folded = rows(&root)
        .first()
        .map(|row| row.collapsed)
        .unwrap_or(false);
    check(
        "ctrl+z after a keyboard fold does not unfold",
        still_folded && blocks(&root).first().map(String::as_str) == Some("hello world"),
        format!("collapsed={still_folded} blocks={:?}", blocks(&root)),
    );
    driver::press_key(key::PERIOD, modifier::CTRL);
    driver::settle();
    check(
        "ctrl+. again unfolds, from the parent the caret stayed on",
        !rows(&root)[0].collapsed && driver::row_count() == rows_before_fold,
        format!(
            "collapsed={} rows={} blocks={:?}",
            rows(&root)[0].collapsed,
            driver::row_count(),
            blocks(&root)
        ),
    );

    // No editor focused (the sidebar toggle holds focus): the current row still folds.
    let blurred_to_toggle = driver::click_named(&QString::from("sidebarButton"), 0);
    driver::wait_ms(400);
    driver::press_key(key::PERIOD, modifier::CTRL);
    driver::settle();
    let folded_without_editor = rows(&root)[0].collapsed;
    driver::press_key(key::PERIOD, modifier::CTRL);
    driver::settle();
    driver::click_named(&QString::from("sidebarButton"), 0);
    driver::wait_ms(400);
    check(
        "ctrl+. without an editor folds and unfolds the current block",
        blurred_to_toggle
            && folded_without_editor
            && !rows(&root)[0].collapsed
            && driver::row_count() == rows_before_fold,
        format!(
            "blurred={blurred_to_toggle} folded={folded_without_editor} rows={} blocks={:?}",
            driver::row_count(),
            blocks(&root)
        ),
    );

    driver::click_block_at(row_with("hello world"), 0.25);
    driver::settle();
    driver::press_key(key::SLASH, modifier::CTRL);
    driver::wait_ms(400);
    let rows_at_help = driver::row_count();
    driver::press_key(key::PERIOD, modifier::CTRL);
    driver::wait_ms(300);
    let help_open = driver::visible(&QString::from("shortcutsContent"));
    let modal_no_fold =
        help_open && driver::row_count() == rows_at_help && !rows(&root)[0].collapsed;
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::wait_ms(400);
    check(
        "ctrl+. behind a modal dialog folds nothing",
        modal_no_fold,
        format!(
            "help={help_open} rows={rows_at_help} -> {} collapsed={}",
            driver::row_count(),
            rows(&root)[0].collapsed
        ),
    );

    driver::click_block_at(row_with("second"), 0.25);
    driver::settle();
    let blocks_before_leaf = blocks(&root);
    let rows_before_leaf = driver::row_count();
    driver::press_key(key::PERIOD, modifier::CTRL);
    driver::settle();
    check(
        "ctrl+. on a leaf changes nothing and leaves a note",
        blocks(&root) == blocks_before_leaf
            && driver::row_count() == rows_before_leaf
            && driver::journal_property(&QString::from("note"))
                .to_string()
                .contains("could not fold"),
        format!(
            "note={:?} blocks={:?}",
            driver::journal_property(&QString::from("note")).to_string(),
            blocks(&root)
        ),
    );
    // The fold moved the caret to the parent; put it back in the child before outdenting.
    let child_row = row_with("second");
    driver::click_block_at(child_row, 0.25);
    driver::settle();

    driver::press_key(key::BACKTAB, modifier::SHIFT);
    driver::settle();
    shot("06-outdent");
    check(
        "shift+tab outdented it",
        depths(&root) == [0, 0],
        format!(
            "depths={:?} focus={} rebuilding={}",
            depths(&root),
            driver::focus_name(),
            driver::journal_property(&QString::from("ready"))
        ),
    );

    driver::press_key(key::Z, modifier::CTRL);
    driver::settle();
    shot("07-undo");
    check(
        "ctrl+z undid the outdent",
        depths(&root) == [0, 1],
        format!("depths={:?}", depths(&root)),
    );

    // Clicking a block puts the caret in it. Find the editor that shows the first block, click that,
    // and the text must land there — not in whichever block happened to hold the focus.
    let seen: Vec<String> = (0..6)
        .map(|index| driver::editor_text(index).to_string())
        .collect();
    let first_block = (0..6).find(|index| seen[*index] == "hello world");
    check(
        "the first block is on screen",
        first_block.is_some(),
        format!("rows seen={seen:?}"),
    );
    let first_block = first_block.unwrap_or(0);
    driver::click_block(first_block as i32);
    driver::wait_ms(400);
    // A click leaves the caret where it landed, so jump to the end before appending.
    driver::press_key(key::END, modifier::NONE);
    driver::wait_ms(200);
    driver::type_text(&QString::from("!"));
    driver::settle();
    shot("08-clicked");
    check(
        "clicking a block edits that block",
        blocks(&root) == ["hello world!", "second"],
        format!("blocks={:?}", blocks(&root)),
    );

    // Empty past days are hidden, so a column with nothing older is shorter than the window; the app
    // pulls older days until it fills rather than leaving a dead scroll. That is what grows here.
    for _ in 0..4 {
        driver::scroll_to_end();
        driver::wait_ms(300);
    }
    driver::settle();
    shot("09-scrolled");
    let loaded_after = driver::journal_property(&QString::from("loaded_days")).to_string();
    check(
        "older days are pulled in to fill the column",
        loaded_after != "14",
        format!("loaded days={loaded_after}"),
    );
    check(
        "empty past days take no room in the column",
        driver::row_count() < 10,
        format!("rows={} loaded={loaded_after}", driver::row_count()),
    );

    // ---- markers, scheduling and the agenda ------------------------------------------------
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let yesterday_date = chrono::Local::now().date_naive() - chrono::Days::new(1);
    let yesterday = yesterday_date.format("%Y-%m-%d").to_string();
    let yesterday_label = yesterday_date.format("%b %-d").to_string();

    // A plain block keeps its bullet while hovered and while edited; hover or editing never turns
    // it into a checkbox.
    let hovered = driver::hover_block(0);
    driver::wait_ms(120);
    let hovered_plain = hovered
        && driver::visible(&QString::from("blockBullet"))
        && !driver::visible(&QString::from("blockCheck"));
    driver::clear_pointer();
    driver::click_block_at(row_with("hello world"), 0.25);
    driver::settle();
    check(
        "a plain block keeps its bullet while hovered and edited, with no task box",
        hovered_plain
            && driver::visible(&QString::from("blockBullet"))
            && !driver::visible(&QString::from("blockCheck")),
        format!(
            "hover={hovered} bullet={} box={}",
            driver::visible(&QString::from("blockBullet")),
            driver::visible(&QString::from("blockCheck"))
        ),
    );

    // Ctrl+Enter makes a plain block an open task, and its box is the one accessible CheckBox.
    driver::press_key(key::RETURN, modifier::CTRL);
    driver::settle();
    shot("10-todo");
    let task_box_role =
        driver::accessible(&QString::from("blockCheck"), 0, &QString::from("role")).to_string();
    let task_box_name =
        driver::accessible(&QString::from("blockCheck"), 0, &QString::from("name")).to_string();
    let task_box_checked =
        driver::accessible(&QString::from("blockCheck"), 0, &QString::from("checked")).to_string();
    check(
        "ctrl+enter makes a plain block an open task with a CheckBox named Task: <text>",
        markers(&root) == [Some(lognotes_core::Marker::Todo), None]
            && task_box_role == "44"
            && task_box_name == "Task: hello world!"
            && task_box_checked == "false"
            && driver::visible(&QString::from("blockBullet")),
        format!(
            "markers={:?} role={task_box_role} name={task_box_name:?} checked={task_box_checked} bullet={}",
            markers(&root),
            driver::visible(&QString::from("blockBullet"))
        ),
    );
    let box_hit = driver::named_size(&QString::from("blockCheckHit"), 0).to_string();
    let box_hit_ok = box_hit.split_once('x').is_some_and(|(w, h)| {
        w.parse::<f64>().unwrap_or(0.0) >= 24.0 && h.parse::<f64>().unwrap_or(0.0) >= 24.0
    });
    check(
        "the task box target is at least 24x24 DIP",
        box_hit_ok,
        format!("blockCheckHit {box_hit}"),
    );

    // Ctrl+Enter closes an open task and reopens a done one; it never returns a task to plain.
    driver::press_key(key::RETURN, modifier::CTRL);
    driver::settle();
    shot("10a-task-done");
    let done_checked =
        driver::accessible(&QString::from("blockCheck"), 0, &QString::from("checked")).to_string();
    let closed = markers(&root) == [Some(lognotes_core::Marker::Done), None]
        && done_checked == "true"
        && driver::visible(&QString::from("blockCheck"));
    driver::press_key(key::RETURN, modifier::CTRL);
    driver::settle();
    let reopened = markers(&root) == [Some(lognotes_core::Marker::Todo), None]
        && driver::visible(&QString::from("blockCheck"));
    check(
        "ctrl+enter marks an open task done and reopens a done task, never plain",
        closed && reopened,
        format!(
            "markers={:?} done_checked={done_checked} box={}",
            markers(&root),
            driver::visible(&QString::from("blockCheck"))
        ),
    );

    // Ctrl+Shift+S, then Enter accepts today's date.
    let rows_before_agenda = driver::row_count();
    driver::press_key(key::S, modifier::CTRL | modifier::SHIFT);
    driver::wait_ms(400);
    shot("11-date-picker");
    // The calendar cells carry the same formatted date the Pick label uses, and report the picked day.
    let date_name = {
        use chrono::Datelike;
        let now = chrono::Local::now().date_naive();
        let first = now.with_day(1).expect("the first of the month");
        let index = (now.day() - 1 + first.weekday().num_days_from_sunday()) as i32;
        let name = driver::accessible(&QString::from("dateCell"), index, &QString::from("name"))
            .to_string();
        let role = driver::accessible(&QString::from("dateCell"), index, &QString::from("role"))
            .to_string();
        let selected = driver::accessible(
            &QString::from("dateCell"),
            index,
            &QString::from("selected"),
        )
        .to_string();
        check(
            "the date cells announce the formatted date and the picked day",
            !name.is_empty() && name.contains(", ") && role == "29" && selected == "true",
            format!("name={name:?} role={role} selected={selected}"),
        );
        let cell_size = driver::named_size(&QString::from("dateCell"), 0).to_string();
        let cell_ok = cell_size.split_once('x').is_some_and(|(w, h)| {
            w.parse::<f64>().unwrap_or(0.0) >= 24.0 && h.parse::<f64>().unwrap_or(0.0) >= 24.0
        });
        check(
            "a date cell is at least 24 DIP in both directions",
            cell_ok,
            format!("dateCell {cell_size}"),
        );
        name
    };
    let _ = date_name;
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    shot("12-agenda");
    check(
        "picking today scheduled the block",
        scheduled(&root) == [Some(today.clone()), None],
        format!("scheduled={:?}", scheduled(&root)),
    );
    check(
        "the agenda section appeared under today's blocks",
        driver::row_count() > rows_before_agenda,
        format!("rows {} -> {}", rows_before_agenda, driver::row_count()),
    );

    // The agenda row is note text too: it follows the size without a restart.
    driver::apply_note_size(24);
    driver::settle();
    let agenda_size = driver::named_font_size(&QString::from("summaryRow"), 0);
    shot("12a-agenda-size-24");
    check(
        "the agenda row follows the note text size",
        agenda_size == 24,
        format!("summaryRow pixelSize={agenda_size}"),
    );
    driver::apply_note_size(16);
    driver::settle();

    // Checking it off from the agenda marks the block DONE, and the row leaves.
    let rows_with_agenda = driver::row_count();
    check(
        "the agenda row can be clicked",
        driver::click_named(&QString::from("agendaCheck"), 0),
        "clicked the agenda checkbox".to_string(),
    );
    driver::settle();
    shot("13-agenda-done");
    check(
        "checking it off marks the block DONE",
        markers(&root).first().copied().flatten() == Some(lognotes_core::Marker::Done),
        format!("markers={:?}", markers(&root)),
    );
    check(
        "the completed row left the agenda",
        driver::row_count() < rows_with_agenda,
        format!("rows {} -> {}", rows_with_agenda, driver::row_count()),
    );

    // Scheduling a plain block makes it an open task; its overdue chip reads on the block row and
    // the agenda row alike, and the agenda row's checkbox is the same named control.
    let second_row = row_with("second");
    driver::click_block(second_row);
    driver::settle();
    driver::press_key(key::S, modifier::CTRL | modifier::SHIFT);
    driver::wait_ms(400);
    driver::press_key(key::LEFT, modifier::NONE);
    driver::wait_ms(100);
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    shot("13a-task-overdue");
    let block_chip = driver::named_text(&QString::from("scheduledChip"), 1).to_string();
    let agenda_chip = driver::named_text(&QString::from("sourceLabel"), 0).to_string();
    let agenda_role =
        driver::accessible(&QString::from("agendaCheck"), 0, &QString::from("role")).to_string();
    let agenda_name =
        driver::accessible(&QString::from("agendaCheck"), 0, &QString::from("name")).to_string();
    let agenda_checked =
        driver::accessible(&QString::from("agendaCheck"), 0, &QString::from("checked")).to_string();
    check(
        "scheduling a plain block makes an open task, overdue on its block and agenda rows",
        markers(&root)
            == [
                Some(lognotes_core::Marker::Done),
                Some(lognotes_core::Marker::Todo),
            ]
            && scheduled(&root) == [Some(today.clone()), Some(yesterday.clone())]
            && block_chip.starts_with("Overdue · ")
            && block_chip.contains(&yesterday_label)
            && driver::visible(&QString::from("agendaCheck"))
            && agenda_name == "Task: second"
            && agenda_role == "44"
            && agenda_checked == "false"
            && agenda_chip.starts_with("Overdue · ")
            && agenda_chip.contains(&yesterday_label),
        format!(
            "markers={:?} scheduled={:?} block_chip={block_chip:?} agenda_chip={agenda_chip:?} name={agenda_name:?} role={agenda_role} checked={agenda_checked}",
            markers(&root),
            scheduled(&root)
        ),
    );

    // Checking it off from the agenda marks it done, the row leaves and a done task never reads
    // overdue even with a past date.
    let checked = driver::click_named(&QString::from("agendaCheck"), 0);
    driver::settle();
    shot("13b-task-done-neutral");
    let done_chip = driver::named_text(&QString::from("scheduledChip"), 1).to_string();
    check(
        "checking an agenda row marks the task done and a done task is never overdue",
        checked
            && markers(&root)
                == [
                    Some(lognotes_core::Marker::Done),
                    Some(lognotes_core::Marker::Done),
                ]
            && scheduled(&root)[1].as_deref() == Some(yesterday.as_str())
            && !driver::visible(&QString::from("agendaCheck"))
            && done_chip.contains(&yesterday_label)
            && !done_chip.contains("Overdue"),
        format!(
            "markers={:?} scheduled={:?} chip={done_chip:?} agenda={}",
            markers(&root),
            scheduled(&root),
            driver::visible(&QString::from("agendaCheck"))
        ),
    );

    // The box on the block toggles done/open; reopening brings the task back to the agenda while its
    // date is still due.
    let reopen_click = driver::click_named(&QString::from("blockCheck"), 1);
    driver::settle();
    shot("13c-task-reopened");
    let reopened_opened = reopen_click
        && markers(&root)[1] == Some(lognotes_core::Marker::Todo)
        && scheduled(&root)[1].as_deref() == Some(yesterday.as_str())
        && driver::visible(&QString::from("agendaCheck"))
        && driver::named_text(&QString::from("scheduledChip"), 1)
            .to_string()
            .starts_with("Overdue · ");
    driver::click_named(&QString::from("blockCheck"), 1);
    driver::settle();
    let toggled_done = markers(&root)[1] == Some(lognotes_core::Marker::Done)
        && !driver::visible(&QString::from("agendaCheck"));
    driver::click_named(&QString::from("blockCheck"), 1);
    driver::settle();
    let toggled_open = markers(&root)[1] == Some(lognotes_core::Marker::Todo)
        && driver::visible(&QString::from("agendaCheck"));
    check(
        "the task box toggles done and open, and reopening puts the task back in the agenda",
        reopened_opened && toggled_done && toggled_open,
        format!(
            "reopened={reopened_opened} done={toggled_done} open={toggled_open} markers={:?}",
            markers(&root)
        ),
    );

    // Clearing a task's date leaves its task state and box unchanged.
    driver::click_block(second_row);
    driver::settle();
    driver::press_key(key::HOME, modifier::NONE);
    driver::type_text(&QString::from("/date"));
    driver::settle();
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    let date_cleared = scheduled(&root)[1].is_none()
        && markers(&root)[1] == Some(lognotes_core::Marker::Todo)
        && blocks(&root)[1].trim() == "second"
        && !driver::visible(&QString::from("agendaCheck"))
        && driver::visible(&QString::from("blockCheck"))
        && driver::named_text(&QString::from("scheduledChip"), 1).is_empty();
    check(
        "clearing a task's date keeps the task, its box and leaves the agenda",
        date_cleared,
        format!(
            "markers={:?} scheduled={:?} blocks={:?} agenda={} box={}",
            markers(&root),
            scheduled(&root),
            blocks(&root),
            driver::visible(&QString::from("agendaCheck")),
            driver::visible(&QString::from("blockCheck"))
        ),
    );

    // The slash Done command closes the task; Ctrl+Enter reopens it.
    driver::click_block(second_row);
    driver::settle();
    driver::press_key(key::HOME, modifier::NONE);
    driver::type_text(&QString::from("/done"));
    driver::settle();
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    let slash_done = markers(&root)[1] == Some(lognotes_core::Marker::Done)
        && scheduled(&root)[1].is_none()
        && blocks(&root)[1].trim() == "second";
    driver::press_key(key::RETURN, modifier::CTRL);
    driver::settle();
    let slash_reopened = markers(&root)[1] == Some(lognotes_core::Marker::Todo);
    check(
        "the slash Done command marks the block done and Ctrl+Enter reopens it",
        slash_done && slash_reopened,
        format!(
            "done={slash_done} reopened={slash_reopened} markers={:?}",
            markers(&root)
        ),
    );

    // Reschedule it, then Remove task clears marker and date in one undo step.
    driver::press_key(key::S, modifier::CTRL | modifier::SHIFT);
    driver::wait_ms(400);
    driver::press_key(key::LEFT, modifier::NONE);
    driver::wait_ms(100);
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    let rescheduled = markers(&root)[1] == Some(lognotes_core::Marker::Todo)
        && scheduled(&root)[1].as_deref() == Some(yesterday.as_str())
        && driver::visible(&QString::from("agendaCheck"));
    driver::click_block(second_row);
    driver::settle();
    driver::press_key(key::HOME, modifier::NONE);
    driver::type_text(&QString::from("/remove"));
    driver::settle();
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    shot("13d-task-removed");
    let removed = markers(&root) == [Some(lognotes_core::Marker::Done), None]
        && scheduled(&root)[1].is_none()
        && blocks(&root)[1].trim() == "second"
        && !driver::visible(&QString::from("agendaCheck"))
        && driver::accessible(&QString::from("blockCheck"), 1, &QString::from("name")).to_string()
            == "<no item>"
        && driver::visible(&QString::from("blockBullet"));
    driver::press_key(key::Z, modifier::CTRL);
    driver::settle();
    let restored = markers(&root)[1] == Some(lognotes_core::Marker::Todo)
        && scheduled(&root)[1].as_deref() == Some(yesterday.as_str())
        && driver::visible(&QString::from("agendaCheck"));
    driver::press_key(key::Z, modifier::CTRL | modifier::SHIFT);
    driver::settle();
    let plain_again = markers(&root)[1].is_none()
        && scheduled(&root)[1].is_none()
        && blocks(&root)[1].trim() == "second";
    check(
        "Remove task returns the block to plain, clearing marker and date in one undo step",
        rescheduled && removed && restored && plain_again,
        format!(
            "rescheduled={rescheduled} removed={removed} restored={restored} plain={plain_again} markers={:?} scheduled={:?}",
            markers(&root),
            scheduled(&root)
        ),
    );

    // ---- links, pages and references -------------------------------------------------------
    // Mentioning a page by name in prose, then linking it, must show up as two different kinds of
    // reference on that page.
    driver::click_block(0);
    driver::wait_ms(300);
    driver::press_key(key::END, modifier::NONE);
    driver::wait_ms(100);
    driver::type_text(&QString::from(" and My Project matters"));
    driver::settle();
    driver::press_key(key::DOWN, modifier::NONE);
    driver::wait_ms(200);
    driver::press_key(key::END, modifier::NONE);
    driver::type_text(&QString::from(" see [[My Project]]"));
    driver::settle();
    shot("14-links-typed");

    // The page the link created is reachable from the bar's search; the sidebar will list it once it
    // has been opened.
    driver::press_key(key::K, modifier::CTRL);
    driver::wait_ms(300);
    driver::type_text(&QString::from("My Project"));
    driver::settle();
    shot("15-search-for-page");
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    shot("16-page-view");
    check(
        "the page created by the link can be opened from search",
        driver::visible(&QString::from("favouriteStar")),
        format!("rows={}", driver::row_count()),
    );
    check(
        "named pages show the shared header with no view switch",
        driver::named_text(&QString::from("pageHeading"), 0).to_string() == "My Project"
            && driver::visible(&QString::from("pageMenuButton"))
            && !driver::visible(&QString::from("outlineButton"))
            && !driver::visible(&QString::from("boardButton"))
            && !driver::visible(&QString::from("boardBlockButton")),
        format!(
            "heading={:?} menu={} outline={} board={} add={}",
            driver::named_text(&QString::from("pageHeading"), 0).to_string(),
            driver::visible(&QString::from("pageMenuButton")),
            driver::visible(&QString::from("outlineButton")),
            driver::visible(&QString::from("boardButton")),
            driver::visible(&QString::from("boardBlockButton"))
        ),
    );

    // Its reference panel: one linked reference, and the plain mention behind a collapsed group.
    let page_open = driver::row_count();
    check(
        "the page shows blocks and references",
        driver::visible(&QString::from("favouriteStar")) && page_open > 2,
        format!("rows={page_open}"),
    );
}

pub(super) fn run_sidebar_and_shell(
    root: &std::path::Path,
    check: &mut impl FnMut(&str, bool, String),
    shot: &impl Fn(&str),
) {
    // ---- the sidebar and the theme ---------------------------------------------------------
    // Opening the page put it in the sidebar's Recent list.
    let sidebar = driver::journal_property(&QString::from("sidebar")).to_string();
    check(
        "the page just opened is listed as recent",
        sidebar.contains("\"recent\":[\"My Project\"]"),
        format!("sidebar={sidebar}"),
    );

    // The star in the page header stars it, which fills Favourites.
    let starred = driver::click_named(&QString::from("favouriteStar"), 0);
    driver::settle();
    shot("16a-starred");
    let sidebar = driver::journal_property(&QString::from("sidebar")).to_string();
    check(
        "starring the page puts it in favourites",
        starred
            && driver::journal_property(&QString::from("page_favourite")).to_string() == "true"
            && sidebar.contains("\"favourites\":[\"My Project\"]"),
        format!(
            "starred={starred} page_favourite={} sidebar={sidebar}",
            driver::journal_property(&QString::from("page_favourite"))
        ),
    );

    // ---- accessibility: names, the keyboard route and the focus ring -------------------------
    // Tab inside a block indents, so the keyboard reaches the shell from Ctrl+K and then Tab. The
    // sidebar's Favourites and Recent are one station; the theme control and the page header follow.
    driver::press_key(key::K, modifier::CTRL);
    wait_until(|| driver::focus_name().to_string() == "searchField");
    // The pinned section is walked in visual order, and a disabled Forward is skipped.
    driver::press_key(key::TAB, modifier::NONE);
    driver::wait_ms(100);
    let first_pinned = driver::focus_name().to_string() == "journalButton";
    driver::press_key(key::TAB, modifier::NONE);
    driver::wait_ms(100);
    let second_pinned = driver::focus_name().to_string() == "backButton";
    driver::press_key(key::TAB, modifier::NONE);
    driver::wait_ms(100);
    let third_pinned = driver::focus_name().to_string() == "newBoardButton";
    check(
        "tab walks the pinned section in order and skips the disabled Forward",
        first_pinned && second_pinned && third_pinned,
        format!(
            "focus={} order={first_pinned}/{second_pinned}/{third_pinned}",
            driver::focus_name()
        ),
    );
    let reached_star = tab_until("favouriteStar", 16);
    driver::wait_ms(200);
    let star_focused = driver::focus_property(&QString::from("activeFocus")).to_string() == "true";
    let light_ring = driver::focus_property(&QString::from("focusRing")).to_string();
    shot("16b-star-focus");
    check(
        "tab from the search field reaches the star with the light theme's ring",
        reached_star && star_focused && light_ring.contains("3a6ea5"),
        format!(
            "focus={} reached={reached_star} ring={light_ring:?}",
            driver::focus_name()
        ),
    );

    let star_name =
        driver::accessible(&QString::from("favouriteStar"), 0, &QString::from("name")).to_string();
    let star_role =
        driver::accessible(&QString::from("favouriteStar"), 0, &QString::from("role")).to_string();
    let back_name =
        driver::accessible(&QString::from("backButton"), 0, &QString::from("name")).to_string();
    let back_disabled =
        driver::accessible(&QString::from("backButton"), 0, &QString::from("disabled")).to_string();
    let forward_disabled = driver::accessible(
        &QString::from("forwardButton"),
        0,
        &QString::from("disabled"),
    )
    .to_string();
    let can_back = driver::named_bool(&QString::from("mainWindow"), &QString::from("canGoBack"));
    let can_forward =
        driver::named_bool(&QString::from("mainWindow"), &QString::from("canGoForward"));
    check(
        "the star and Back announce their names, roles and real enabled state",
        star_name == "Unstar My Project"
            && star_role == "43"
            && back_name == "Back"
            && back_disabled == (!can_back).to_string()
            && forward_disabled == (!can_forward).to_string(),
        format!(
            "star={star_name:?}/{star_role} back={back_name:?} disabled={back_disabled}/{forward_disabled} stacks={can_back}/{can_forward}"
        ),
    );

    let row_name =
        driver::accessible(&QString::from("sidebarRow"), 0, &QString::from("name")).to_string();
    let search_name =
        driver::accessible(&QString::from("searchField"), 0, &QString::from("name")).to_string();
    let theme_name =
        driver::accessible(&QString::from("themeButton"), 0, &QString::from("name")).to_string();
    let toggle_name =
        driver::accessible(&QString::from("sidebarButton"), 0, &QString::from("name")).to_string();
    check(
        "the sidebar row, search field, theme and toggle carry written names",
        row_name == "My Project"
            && search_name == "Search pages and notes"
            && theme_name == "Theme: Light"
            && toggle_name == "Hide sidebar",
        format!(
            "row={row_name:?} search={search_name:?} theme={theme_name:?} toggle={toggle_name:?}"
        ),
    );

    let target_size = |name: &str| {
        let size = driver::named_size(&QString::from(name), 0).to_string();
        size.split_once('x').is_some_and(|(w, h)| {
            w.parse::<f64>().unwrap_or(0.0) >= 24.0 && h.parse::<f64>().unwrap_or(0.0) >= 24.0
        })
    };
    check(
        "the star and a sidebar row are at least 24 DIP tall",
        target_size("favouriteStar") && target_size("sidebarRow"),
        "favouriteStar / sidebarRow".to_string(),
    );

    // Space unstars, Enter stars, both with the same action as the click.
    driver::press_key(key::SPACE, modifier::NONE);
    driver::settle();
    let after_unstar = driver::journal_property(&QString::from("sidebar")).to_string();
    let unstarred = driver::journal_property(&QString::from("page_favourite")).to_string()
        == "false"
        && after_unstar.contains("\"favourites\":[]");
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    let after_star = driver::journal_property(&QString::from("sidebar")).to_string();
    shot("16c-star-keyboard");
    check(
        "space unstars and enter stars the page from the keyboard",
        unstarred
            && driver::journal_property(&QString::from("page_favourite")).to_string() == "true"
            && after_star.contains("\"favourites\":[\"My Project\"]"),
        format!(
            "page_favourite={} sidebar={after_star}",
            driver::journal_property(&QString::from("page_favourite"))
        ),
    );

    // The ring follows the theme while the same control keeps focus.
    driver::call_journal(&QString::from("apply_theme"), &QString::from("dark"));
    driver::settle();
    if driver::focus_name().to_string() != "favouriteStar" {
        driver::press_key(key::K, modifier::CTRL);
        wait_until(|| driver::focus_name().to_string() == "searchField");
        tab_until("favouriteStar", 16);
    }
    let dark_ring = driver::focus_property(&QString::from("focusRing")).to_string();
    check(
        "the focused star paints the dark theme's accent ring",
        dark_ring.contains("8fb6e8"),
        format!("focus={} ring={dark_ring:?}", driver::focus_name()),
    );
    driver::call_journal(&QString::from("apply_theme"), &QString::from("light"));
    driver::settle();
    if driver::focus_name().to_string() != "favouriteStar" {
        driver::press_key(key::K, modifier::CTRL);
        wait_until(|| driver::focus_name().to_string() == "searchField");
        tab_until("favouriteStar", 16);
    }

    // The page menu opens from the keyboard, Escape backs out with no action, and focus returns.
    driver::press_key(key::TAB, modifier::NONE);
    driver::wait_ms(120);
    let on_page_menu = driver::focus_name().to_string() == "pageMenuButton";
    driver::press_key(key::RETURN, modifier::NONE);
    driver::wait_ms(300);
    let menu_open = driver::visible(&QString::from("renamePageMenuItem"))
        && driver::visible(&QString::from("deletePageMenuItem"));
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::wait_ms(300);
    check(
        "the page menu opens from the keyboard and escape closes it with focus back on its button",
        on_page_menu
            && menu_open
            && !driver::visible(&QString::from("renamePageDialog"))
            && driver::focus_name().to_string() == "pageMenuButton"
            && driver::named_text(&QString::from("pageHeading"), 0).to_string() == "My Project",
        format!(
            "on_menu={on_page_menu} open={menu_open} focus={} heading={:?}",
            driver::focus_name(),
            driver::named_text(&QString::from("pageHeading"), 0)
        ),
    );

    // A plain page opens in its outline and the shared header offers no view switch. A dedicated page
    // keeps the rest of the run's pages independent of this check.
    {
        let mut store =
            Store::open(root.join("lognotes.db")).expect("open the keyboard page store");
        let page = store
            .ensure_page("Keyboard View")
            .expect("create the keyboard page");
        store
            .insert_block(page, None, "keyboard view block")
            .expect("a keyboard view block");
    }
    driver::call_journal(&QString::from("open_page"), &QString::from("Keyboard View"));
    wait_until(|| {
        driver::named_text(&QString::from("pageHeading"), 0).to_string() == "Keyboard View"
    });
    check(
        "a page opens in its outline and shows no view switch",
        driver::journal_property(&QString::from("view")).to_string() == "page"
            && driver::named_text(&QString::from("pageHeading"), 0).to_string() == "Keyboard View"
            && !driver::visible(&QString::from("outlineButton"))
            && !driver::visible(&QString::from("boardButton"))
            && !driver::visible(&QString::from("boardBlockButton")),
        format!(
            "view={} heading={:?} outline={} board={} add={}",
            driver::journal_property(&QString::from("view")),
            driver::named_text(&QString::from("pageHeading"), 0).to_string(),
            driver::visible(&QString::from("outlineButton")),
            driver::visible(&QString::from("boardButton")),
            driver::visible(&QString::from("boardBlockButton"))
        ),
    );

    // Back to the page the rest of the run expects.
    driver::call_journal(&QString::from("open_page"), &QString::from("My Project"));
    wait_until(|| driver::named_text(&QString::from("pageHeading"), 0).to_string() == "My Project");

    // A pinned destination opens with Enter, and the collection is one station with Up/Down.
    driver::press_key(key::K, modifier::CTRL);
    wait_until(|| driver::focus_name().to_string() == "searchField");
    let on_journal = tab_until("journalButton", 1);
    driver::press_key(key::RETURN, modifier::NONE);
    wait_until(|| driver::journal_property(&QString::from("view")).to_string() == "journal");
    let journal_opened = driver::journal_property(&QString::from("view")).to_string() == "journal";
    driver::click_named(&QString::from("backButton"), 0);
    wait_until(|| driver::named_text(&QString::from("pageHeading"), 0).to_string() == "My Project");
    let back_to_page =
        driver::named_text(&QString::from("pageHeading"), 0).to_string() == "My Project";
    driver::press_key(key::K, modifier::CTRL);
    wait_until(|| driver::focus_name().to_string() == "searchField");
    let in_collection = tab_until("sidebarRow", 20);
    let station_page = driver::focus_property(&QString::from("rowPage")).to_string();
    driver::press_key(key::DOWN, modifier::NONE);
    driver::wait_ms(80);
    driver::press_key(key::DOWN, modifier::NONE);
    driver::wait_ms(80);
    let arrow_page = driver::focus_property(&QString::from("rowPage")).to_string();
    driver::press_key(key::TAB, modifier::NONE);
    driver::wait_ms(120);
    let left_to_theme = driver::focus_name().to_string() == "themeButton";
    check(
        "a pinned destination opens with Enter and the collections are one station",
        on_journal
            && journal_opened
            && back_to_page
            && in_collection
            && station_page == "My Project"
            && arrow_page == "Keyboard View"
            && left_to_theme,
        format!(
            "journal={on_journal}/{journal_opened} back={back_to_page} collection={in_collection} station={station_page:?} arrow={arrow_page:?} tab={left_to_theme} focus={}",
            driver::focus_name()
        ),
    );

    // Back to the search field the next steps expect.
    driver::press_key(key::K, modifier::CTRL);
    wait_until(|| driver::focus_name().to_string() == "searchField");
    driver::press_key(key::ESCAPE, modifier::NONE);
    // Let the one-press shortcut claim clear before the next shortcut in this script.
    driver::wait_ms(200);

    // Ctrl+B hides the sidebar and brings it back.
    driver::press_key(key::B, modifier::CTRL);
    driver::wait_ms(400);
    check(
        "ctrl+b hides the sidebar",
        !driver::visible(&QString::from("sidebar"))
            && !driver::visible(&QString::from("sidebarRow")),
        "sidebar rows are gone".to_string(),
    );
    driver::press_key(key::B, modifier::CTRL);
    driver::wait_ms(400);
    check(
        "and shows it again",
        driver::visible(&QString::from("sidebar")) && driver::visible(&QString::from("sidebarRow")),
        "sidebar rows are back".to_string(),
    );

    // Outside the editor: clicking the toggle hides the sidebar, blurs the editor, and leaves
    // focus on the toggle — the window shortcut still toggles.
    let blurred_to_toggle = driver::click_named(&QString::from("sidebarButton"), 0);
    driver::wait_ms(400);
    check(
        "outside the editor the toggle holds focus and the sidebar is hidden",
        blurred_to_toggle
            && driver::focus_name().to_string() == "sidebarButton"
            && !driver::visible(&QString::from("sidebar")),
        format!(
            "focus={} sidebar={}",
            driver::focus_name(),
            driver::visible(&QString::from("sidebar"))
        ),
    );
    driver::press_key(key::B, modifier::CTRL);
    driver::wait_ms(400);
    check(
        "ctrl+b outside the editor shows the sidebar again",
        driver::visible(&QString::from("sidebar"))
            && driver::focus_name().to_string() == "sidebarButton",
        format!(
            "sidebar={} focus={}",
            driver::visible(&QString::from("sidebar")),
            driver::focus_name()
        ),
    );

    driver::press_key(key::K, modifier::CTRL);
    driver::wait_ms(400);
    shot("16c-search-from-toggle");
    check(
        "ctrl+k with focus on the sidebar toggle focuses search",
        driver::focus_name().to_string() == "searchField",
        format!("focus={}", driver::focus_name()),
    );
    // In a text entry `?` must not open help: the shortcut is disabled there, not merely ignored.
    driver::press_key(key::QUESTION, modifier::SHIFT);
    driver::wait_ms(300);
    check(
        "? in the search field does not open help",
        !driver::visible(&QString::from("shortcutsContent"))
            && driver::focus_name().to_string() == "searchField",
        format!(
            "help={} focus={}",
            driver::visible(&QString::from("shortcutsContent")),
            driver::focus_name()
        ),
    );
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::wait_ms(300);
    driver::click_block(0);
    driver::wait_ms(300);
    check(
        "the caret is back in a block editor after search",
        driver::focus_name().to_string() == "blockEditor",
        format!("focus={}", driver::focus_name()),
    );

    driver::press_key(key::SLASH, modifier::CTRL);
    driver::wait_ms(500);
    shot("16d-shortcuts-help");
    let group_first = driver::named_text(&QString::from("shortcutsGroup"), 0).to_string();
    let group_second = driver::named_text(&QString::from("shortcutsGroup"), 1).to_string();
    let group_third = driver::named_text(&QString::from("shortcutsGroup"), 2).to_string();
    let group_fourth = driver::named_text(&QString::from("shortcutsGroup"), 3).to_string();
    let first_key = driver::named_text(&QString::from("shortcutsKey"), 0).to_string();
    let focus_key = driver::named_text(&QString::from("shortcutsKey"), 7).to_string();
    let focus_text = driver::named_text(&QString::from("shortcutsText"), 7).to_string();
    let activate_key = driver::named_text(&QString::from("shortcutsKey"), 8).to_string();
    let schedule_key = driver::named_text(&QString::from("shortcutsKey"), 12).to_string();
    let schedule_text = driver::named_text(&QString::from("shortcutsText"), 12).to_string();
    let task_key = driver::named_text(&QString::from("shortcutsKey"), 11).to_string();
    let task_text = driver::named_text(&QString::from("shortcutsText"), 11).to_string();
    let fold_key = driver::named_text(&QString::from("shortcutsKey"), 18).to_string();
    let search_key = driver::named_text(&QString::from("shortcutsKey"), 19).to_string();
    let slash_key = driver::named_text(&QString::from("shortcutsKey"), 20).to_string();
    let link_key = driver::named_text(&QString::from("shortcutsKey"), 21).to_string();
    let tag_key = driver::named_text(&QString::from("shortcutsKey"), 22).to_string();
    let fold_menu_key = driver::named_text(&QString::from("shortcutsKey"), 23).to_string();
    let delete_menu_key = driver::named_text(&QString::from("shortcutsKey"), 24).to_string();
    let indent_menu_key = driver::named_text(&QString::from("shortcutsKey"), 25).to_string();
    check(
        "ctrl+/ opens the grouped shortcuts help from a block",
        driver::visible(&QString::from("shortcutsContent"))
            && driver::focus_name().to_string() == "shortcutsContent"
            && group_first == "Global"
            && group_second == "Editor"
            && group_third == "Search"
            && group_fourth == "Menus"
            && first_key == "Ctrl+K"
            && focus_key == "Tab / Shift+Tab"
            && focus_text.contains("sidebar")
            && activate_key == "Enter / Space"
            && schedule_key == "Ctrl+Shift+S"
            && schedule_text.contains("current block")
            && task_key == "Ctrl+Enter"
            && task_text == "Make the block a task, or mark it done"
            && fold_key == "Ctrl+."
            && search_key == "Ctrl+Enter in the search field"
            && slash_key == "/"
            && link_key == "[["
            && tag_key == "#"
            && fold_menu_key == "/fold"
            && delete_menu_key == "/delete"
            && indent_menu_key == "/indent /outdent",
        format!(
            "focus={} groups={group_first:?}/{group_second:?}/{group_third:?}/{group_fourth:?} first={first_key:?} schedule={schedule_key:?} text={schedule_text:?} task={task_key:?}/{task_text:?} fold={fold_key:?} search={search_key:?} menus={slash_key:?}/{link_key:?}/{tag_key:?}/{fold_menu_key:?}/{delete_menu_key:?}/{indent_menu_key:?}",
            driver::focus_name()
        ),
    );
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::wait_ms(500);
    check(
        "escape closes help and returns focus to the block editor",
        !driver::visible(&QString::from("shortcutsContent"))
            && driver::focus_name().to_string() == "blockEditor",
        format!(
            "help={} focus={}",
            driver::visible(&QString::from("shortcutsContent")),
            driver::focus_name()
        ),
    );

    let toggle_focus_again = driver::click_named(&QString::from("sidebarButton"), 0);
    driver::wait_ms(400);
    driver::press_key(key::QUESTION, modifier::SHIFT);
    driver::wait_ms(500);
    shot("16e-shortcuts-help-question");
    check(
        "? outside a text entry opens help",
        toggle_focus_again
            && driver::visible(&QString::from("shortcutsContent"))
            && driver::focus_name().to_string() == "shortcutsContent",
        format!(
            "focus={} help={}",
            driver::focus_name(),
            driver::visible(&QString::from("shortcutsContent"))
        ),
    );
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::wait_ms(500);
    check(
        "escape from question-mark help returns focus to the toggle",
        !driver::visible(&QString::from("shortcutsContent"))
            && driver::focus_name().to_string() == "sidebarButton",
        format!(
            "help={} focus={}",
            driver::visible(&QString::from("shortcutsContent")),
            driver::focus_name()
        ),
    );
    driver::click_named(&QString::from("sidebarButton"), 0);
    driver::wait_ms(400);
    driver::click_block(0);
    driver::wait_ms(300);

    let hidden_by_toggle = driver::click_named(&QString::from("sidebarButton"), 0);
    driver::wait_ms(400);
    let hidden = hidden_by_toggle
        && !driver::visible(&QString::from("sidebar"))
        && !driver::visible(&QString::from("sidebarRow"));
    let shown_by_toggle = driver::click_named(&QString::from("sidebarButton"), 0);
    driver::wait_ms(400);
    check(
        "the top-bar toggle hides and restores the sidebar",
        hidden
            && shown_by_toggle
            && driver::visible(&QString::from("sidebar"))
            && driver::visible(&QString::from("sidebarRow")),
        format!(
            "hidden={hidden} shown={shown_by_toggle} sidebar={} rows={}",
            driver::visible(&QString::from("sidebar")),
            driver::visible(&QString::from("sidebarRow"))
        ),
    );

    // The theme button opens the picker, and picking a theme switches the whole window and
    // remembers it.
    let toggled = driver::click_named(&QString::from("themeButton"), 0);
    driver::wait_ms(300);
    let picker_shown = driver::visible(&QString::from("themePickerPanel"));
    let picked_dark = driver::click_named(&QString::from("themeRow"), 1);
    driver::settle();
    shot("16b-dark-theme");
    let stored_theme = Store::open(root.join("lognotes.db"))
        .expect("open the theme setting")
        .setting("theme")
        .expect("read the theme setting");
    check(
        "the theme button switches to dark",
        toggled
            && picker_shown
            && picked_dark
            && driver::journal_property(&QString::from("theme")).to_string() == "dark"
            && stored_theme.as_deref() == Some("dark"),
        format!(
            "theme={} stored={stored_theme:?}",
            driver::journal_property(&QString::from("theme")),
        ),
    );
    driver::click_named(&QString::from("themeButton"), 0);
    driver::wait_ms(300);
    driver::click_named(&QString::from("themeRow"), 0);
    driver::settle();
    check(
        "and back to light",
        driver::journal_property(&QString::from("theme")).to_string() == "light",
        format!(
            "theme={}",
            driver::journal_property(&QString::from("theme"))
        ),
    );

    driver::click_block(0);
    driver::wait_ms(300);
    driver::press_key(key::T, modifier::CTRL | modifier::SHIFT);
    driver::wait_ms(400);
    check(
        "ctrl+shift+t opens the theme picker from a block editor",
        driver::visible(&QString::from("themePickerPanel"))
            && driver::focus_name().to_string() == "themeFilter",
        format!(
            "focus={} panel={}",
            driver::focus_name(),
            driver::visible(&QString::from("themePickerPanel"))
        ),
    );
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::wait_ms(300);
    check(
        "escape closes the quick picker",
        !driver::visible(&QString::from("themePickerPanel")),
        "ctrl+shift+t then escape".to_string(),
    );

    // A named source page gives the reference jump a destination outside the page already open.
    driver::call_journal(
        &QString::from("open_page"),
        &QString::from("Project Source"),
    );
    wait_until(|| {
        driver::journal_property(&QString::from("view")).to_string() == "page"
            && driver::named_text(&QString::from("pageHeading"), 0).to_string() == "Project Source"
    });
    driver::click_block(0);
    driver::wait_ms(100);
    driver::type_text(&QString::from("LivetestSourceAnchor note [[My Project]]"));
    driver::settle();
    driver::call_journal(&QString::from("open_page"), &QString::from("My Project"));
    wait_until(|| driver::named_text(&QString::from("pageHeading"), 0).to_string() == "My Project");

    let expanded = driver::click_named(&QString::from("unlinkedToggle"), 0);
    driver::wait_ms(500);
    shot("17-unlinked-expanded");
    check(
        "the unlinked mentions group expands",
        expanded,
        "clicked the unlinked mentions heading".to_string(),
    );

    // A reference row is a summary: no syntax marks, and its page link is live.
    let summary = driver::named_text(&QString::from("summaryRow"), 0).to_string();
    check(
        "a summary row renders its markdown with a live page link",
        summary.contains("href=\"page:My Project\"") && !summary.contains("[["),
        format!("html={summary:?}"),
    );

    let source_label = (0..4)
        .find(|index| {
            driver::named_text(&QString::from("sourceLabel"), *index)
                .to_string()
                .contains("Project Source")
        })
        .unwrap_or(0);
    let followed = driver::click_named(&QString::from("sourceLabel"), source_label);
    driver::settle();
    shot("17a-from-label");
    check(
        "the from-label opens its named source under the shared header",
        followed
            && driver::named_text(&QString::from("pageHeading"), 0).to_string() == "Project Source"
            && driver::visible(&QString::from("favouriteStar"))
            && driver::visible(&QString::from("activeSidebarRow")),
        format!(
            "heading={:?} active={} rows={}",
            driver::named_text(&QString::from("pageHeading"), 0).to_string(),
            driver::visible(&QString::from("activeSidebarRow")),
            driver::row_count()
        ),
    );
    driver::type_text(&QString::from("Z"));
    driver::settle();
    check(
        "and the caret lands in that block",
        page_blocks(&root, "Project Source")
            .iter()
            .any(|block| block.contains('Z')),
        format!("blocks={:?}", page_blocks(&root, "Project Source")),
    );

    driver::call_journal(&QString::from("open_page"), &QString::from("My Project"));
    wait_until(|| driver::named_text(&QString::from("pageHeading"), 0).to_string() == "My Project");
    driver::press_key(key::K, modifier::CTRL);
    driver::wait_ms(300);
    driver::type_text(&QString::from("ZLivetestSourceAnchor"));
    driver::settle();
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    wait_until(|| {
        driver::named_text(&QString::from("pageHeading"), 0).to_string() == "Project Source"
    });
    shot("17aa-search-named-block");
    check(
        "a search block hit shows its named header and active sidebar row",
        driver::named_text(&QString::from("pageHeading"), 0).to_string() == "Project Source"
            && driver::visible(&QString::from("activeSidebarRow")),
        format!(
            "heading={:?} active={}",
            driver::named_text(&QString::from("pageHeading"), 0).to_string(),
            driver::visible(&QString::from("activeSidebarRow"))
        ),
    );

    let mut sidebar_fixtures =
        Store::open(root.join("lognotes.db")).expect("open the sidebar fixture store");
    let mut sidebar_fixture_ids = Vec::new();
    for index in 0..60 {
        let name = format!("Sidebar page {index}");
        let page_id = sidebar_fixtures
            .ensure_page(&name)
            .expect("create a sidebar fixture page");
        sidebar_fixtures
            .set_favourite(page_id, true)
            .expect("star a sidebar fixture page");
        sidebar_fixture_ids.push(page_id);
    }
    drop(sidebar_fixtures);
    driver::call_journal(
        &QString::from("open_page"),
        &QString::from("Project Source"),
    );
    driver::settle();
    let collection_height = driver::named_string(
        &QString::from("sidebarCollections"),
        &QString::from("height"),
    )
    .to_string()
    .parse::<f64>()
    .unwrap_or(0.0);
    let collection_content_height = driver::named_string(
        &QString::from("sidebarCollections"),
        &QString::from("contentHeight"),
    )
    .to_string()
    .parse::<f64>()
    .unwrap_or(0.0);
    let scrolled = driver::click_named(&QString::from("sidebarScrollBar"), 0);
    driver::wait_ms(100);
    let collection_y = driver::scroll_y(&QString::from("sidebarCollections"));
    shot("17b-sidebar-scroll");
    check(
        "sidebar destinations and theme stay pinned while collections scroll",
        collection_content_height > collection_height
            && scrolled
            && collection_y > 0.0
            && driver::visible(&QString::from("journalButton"))
            && driver::visible(&QString::from("newBoardButton"))
            && driver::visible(&QString::from("dateButton"))
            && driver::visible(&QString::from("settingsButton"))
            && driver::visible(&QString::from("themeButton"))
            && driver::visible(&QString::from("sidebarScrollBar")),
        format!(
            "collections={collection_content_height}/{collection_height} scroll={collection_y} moved={scrolled} journal={} board={} date={} settings={} theme={} scrollbar={}",
            driver::visible(&QString::from("journalButton")),
            driver::visible(&QString::from("newBoardButton")),
            driver::visible(&QString::from("dateButton")),
            driver::visible(&QString::from("settingsButton")),
            driver::visible(&QString::from("themeButton")),
            driver::visible(&QString::from("sidebarScrollBar"))
        ),
    );

    // The fixtures existed only to make the collections scroll; leaving them would inflate every
    // later export, import, and rebuild in the run.
    let mut sidebar_fixtures =
        Store::open(root.join("lognotes.db")).expect("open the sidebar fixture store");
    for id in sidebar_fixture_ids {
        sidebar_fixtures
            .delete_page(id)
            .expect("delete a sidebar fixture page");
    }
    drop(sidebar_fixtures);
    driver::call_journal(
        &QString::from("open_page"),
        &QString::from("Project Source"),
    );
    driver::settle();

    let switched_back = driver::click_named(&QString::from("journalButton"), 0);
    driver::settle();
    check(
        "the Journal destination opens and shows its active state",
        switched_back
            && driver::journal_property(&QString::from("view")).to_string() == "journal"
            && driver::named_string(&QString::from("journalButton"), &QString::from("variant"))
                .to_string()
                == "active",
        format!(
            "clicked={switched_back} view={} active={}",
            driver::journal_property(&QString::from("view")),
            driver::named_string(&QString::from("journalButton"), &QString::from("variant"),)
        ),
    );
}

pub(super) fn run_markdown_and_search(
    root: &std::path::Path,
    check: &mut impl FnMut(&str, bool, String),
    shot: &impl Fn(&str),
) {
    // ---- markdown -------------------------------------------------------------------------
    // The stored text stays markdown; what changes is how the editor draws it, so every check here
    // reads the *formats* a character ended up with, not just the picture.
    driver::click_block(0);
    driver::wait_ms(300);
    driver::press_key(key::END, modifier::NONE);
    driver::wait_ms(100);
    driver::type_text(&QString::from(" **bold** and `code`"));
    driver::settle();
    shot("18-markdown-typed");

    // Which row is at which index is the view's business, and it moves as rows come and go; every step
    // below finds its block by what is in it.
    let marked = row_with("**bold**");
    let typed = driver::editor_text(marked).to_string();
    check(
        "the editor shows plain text, marks and all",
        typed.contains("**bold**") && typed.contains("`code`"),
        format!("text={typed:?}"),
    );

    // ---- a block at rest renders its markdown ----------------------------------------------
    // Focus another row so this one renders, then read *this* row's HTML.
    let elsewhere = if marked == 0 { 1 } else { 0 };
    // Past the text, away from any link in that row: this click only has to move the caret out.
    driver::click_block_at(elsewhere, 0.98);
    driver::settle();
    shot("19-block-at-rest");
    wait_until(|| !driver::row_html(marked).to_string().is_empty());
    let shown = driver::row_html(marked).to_string();
    // Qt's rich-text HTML resolves CSS `monospace` to the platform's fixed-width family (Courier New
    // on the Windows desktop; the offscreen plugin leaves it literal); accept both while still
    // requiring the styled code span and the bold run, with no markdown marks left in the text.
    let code_is_monospace = shown.contains("monospace")
        || (cfg!(windows) && shown.contains("font-family:'Courier New'"));
    check(
        "a block that is not being edited shows the finished text",
        shown.contains("font-weight:700")
            && code_is_monospace
            && !shown.contains("**")
            && !shown.contains('`'),
        format!("html={shown:?}"),
    );

    // With the editor blurred onto the sidebar toggle, every block is at rest: Ctrl+K still
    // has to reach the search field from the rendered blocks.
    let toggle_blurred_all = driver::click_named(&QString::from("sidebarButton"), 0);
    driver::wait_ms(400);
    let rendered_before_search = driver::visible(&QString::from("blockRendered"))
        && driver::focus_name().to_string() == "sidebarButton";
    driver::press_key(key::K, modifier::CTRL);
    driver::wait_ms(400);
    shot("19b-search-from-rendered");
    check(
        "ctrl+k from a rendered block focuses search",
        toggle_blurred_all
            && rendered_before_search
            && driver::focus_name().to_string() == "searchField"
            && driver::visible(&QString::from("blockRendered")),
        format!(
            "before={rendered_before_search} focus={}",
            driver::focus_name()
        ),
    );
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::wait_ms(300);
    driver::click_named(&QString::from("sidebarButton"), 0);
    driver::wait_ms(400);
    driver::click_block_at(elsewhere, 0.98);
    driver::wait_ms(300);

    // And clicking it edits it again, at the caret the click landed on, marks intact.
    let raw_before = driver::editor_text(marked).to_string();
    driver::click_block_at(marked, 0.95);
    driver::wait_ms(300);
    driver::type_text(&QString::from("~"));
    driver::settle();
    shot("20-click-to-edit");
    let raw_after = driver::editor_text(marked).to_string();
    check(
        "clicking a rendered block edits it again with its marks intact",
        raw_after.chars().count() == raw_before.chars().count() + 1
            && raw_after.contains("**bold**"),
        format!("{raw_before:?} -> {raw_after:?}"),
    );

    // Typing the instant a rendered block is clicked: a person does not wait for the next frame, so the
    // keystrokes have to land rather than go nowhere. Aimed past the text, away from the row's link.
    let linked = row_with("second");
    let before_instant = driver::editor_text(linked).to_string();
    driver::click_block_at(linked, 0.95);
    driver::type_text(&QString::from("xyz"));
    driver::settle();
    let after_instant = driver::editor_text(linked).to_string();
    check(
        "typing straight after clicking a rendered block is not lost",
        after_instant.contains("xyz") && after_instant.len() == before_instant.len() + 3,
        format!("{before_instant:?} -> {after_instant:?}"),
    );

    // The same hazard one step earlier: Enter starts a new block asynchronously, so the next keystroke
    // has to land in it. 60 ms is a fast typist's gap; the split's own round trip is shorter than that.
    driver::press_key(key::RETURN, modifier::NONE);
    driver::wait_ms(60);
    driver::type_text(&QString::from("qp"));
    driver::settle();
    let landed = (0..10).find(|index| driver::editor_text(*index).to_string() == "qp");
    check(
        "typing straight after Enter is not lost",
        landed.is_some(),
        format!(
            "rows={:?}",
            (0..4)
                .map(|i| driver::editor_text(i).to_string())
                .collect::<Vec<_>>()
        ),
    );

    // ---- starting a code block by typing ``` -----------------------------------------------
    // A new block, then the three backticks typed quickly — each keystroke landing inside the debounce
    // window, which is what a person does.
    driver::click_block_at(linked, 0.98);
    driver::wait_ms(300);
    driver::press_key(key::END, modifier::CTRL);
    driver::wait_ms(100);
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    for _ in 0..3 {
        driver::type_text(&QString::from("`"));
        driver::wait_ms(90);
    }
    driver::settle();
    shot("21-typing-backticks");
    let backticks = row_with("```");
    let started = driver::editor_text(backticks).to_string();
    check(
        "typing ``` in a new block keeps the caret in it",
        driver::focus_name().to_string() == "blockEditor" && started == "```",
        format!("focus={} text={started:?}", driver::focus_name()),
    );

    // ---- a fence that spans lines, and the diagram it draws ---------------------------------
    let first = row_with("hello world");
    let blocks_before_fence = blocks(&root).len();
    driver::click_block(first);
    driver::wait_ms(300);
    driver::press_key(key::END, modifier::CTRL);
    driver::wait_ms(100);
    // Shift+Enter starts the fence on a line of its own; from the moment the ``` is open, plain Enter
    // continues it — which is what typing a code block has to feel like.
    driver::press_key(key::RETURN, modifier::SHIFT);
    driver::wait_ms(150);
    driver::type_text(&QString::from("```mermaid"));
    driver::press_key(key::RETURN, modifier::NONE);
    driver::wait_ms(150);
    driver::type_text(&QString::from("graph TD"));
    driver::press_key(key::RETURN, modifier::NONE);
    driver::wait_ms(150);
    driver::type_text(&QString::from("  A --> B"));
    driver::press_key(key::RETURN, modifier::NONE);
    driver::wait_ms(150);
    driver::type_text(&QString::from("```"));
    driver::settle();
    shot("22-diagram");

    let fenced = blocks(&root);
    check(
        "enter inside a fence kept the whole of it in one block",
        blocks_before_fence == fenced.len()
            && fenced
                .iter()
                .any(|block| block.contains("```mermaid") && block.contains('\n')),
        format!("blocks={fenced:?}"),
    );
    // The save that carries the finished fence runs on the worker thread; on a slow runner the frame
    // photographed above can still be the one from before it landed. Wait for the model to answer
    // before judging whether the diagram was drawn.
    let mut diagram = String::new();
    let mut diagram_error = String::new();
    for _ in 0..50 {
        diagram = driver::named_text(&QString::from("diagram"), 0).to_string();
        diagram_error = driver::named_text(&QString::from("diagramError"), 0).to_string();
        if !diagram.is_empty() || !diagram_error.is_empty() {
            break;
        }
        driver::wait_ms(100);
    }
    // Let Qt decode the file URL to a local path; a Windows drive path is `file:///C:/...`, whose
    // leading slash is part of the URL, not the path.
    let drawn = QUrl::from(diagram.as_str())
        .to_local_file()
        .is_some_and(|path| std::path::PathBuf::from(path.to_string()).exists());
    check(
        "the mermaid fence drew a diagram next to itself",
        drawn,
        format!("source={diagram} error={diagram_error}"),
    );

    // ---- a fence that does not parse -------------------------------------------------------
    // Appended to the block that holds the link rather than split into a third: this check is about the
    // message, not about splitting. Aimed left of the row's link.
    driver::click_block_at(linked, 0.98);
    driver::wait_ms(300);
    driver::press_key(key::END, modifier::CTRL);
    driver::wait_ms(100);
    driver::press_key(key::RETURN, modifier::SHIFT);
    driver::wait_ms(150);
    driver::type_text(&QString::from("```mermaid"));
    driver::press_key(key::RETURN, modifier::SHIFT);
    driver::wait_ms(150);
    driver::type_text(&QString::from("this is not a diagram"));
    driver::settle();

    let error = || driver::named_text(&QString::from("diagramError"), 0).to_string();
    wait_until(|| error().starts_with("diagram error: "));
    let error = error();
    shot("23-diagram-error");
    check(
        "a fence that does not parse says so in one quiet line",
        error.starts_with("diagram error: ") && !error.contains('\n'),
        format!("error={error:?}"),
    );

    // ---- a python fence is coloured ---------------------------------------------------------
    // A free block gets a fence whose language is known, then what it renders is read back.
    let free = row_with("qp");
    driver::click_block(free);
    driver::wait_ms(300);
    driver::press_key(key::END, modifier::CTRL);
    driver::wait_ms(100);
    driver::press_key(key::RETURN, modifier::SHIFT);
    driver::wait_ms(150);
    driver::type_text(&QString::from("```python"));
    driver::press_key(key::RETURN, modifier::NONE);
    driver::wait_ms(150);
    driver::type_text(&QString::from("def f():"));
    driver::press_key(key::RETURN, modifier::NONE);
    driver::wait_ms(150);
    driver::type_text(&QString::from("    return 1"));
    driver::press_key(key::RETURN, modifier::NONE);
    driver::wait_ms(150);
    driver::type_text(&QString::from("```"));
    driver::settle();

    // Leave the block so it renders, then read its HTML.
    let python = row_with("```python");
    driver::click_block(first);
    driver::settle();
    shot("24-python-fence");
    wait_until(|| !driver::row_html(python).to_string().is_empty());
    let code_html = driver::row_html(python).to_string();
    check(
        "a python fence renders its keywords and numbers coloured",
        code_html.contains("def") && code_html.contains("#3a6ea5") && code_html.contains("#a4443c"),
        format!("html={code_html:?}"),
    );

    // ---- search -----------------------------------------------------------------------------
    // Ctrl+K over the whole graph: pages by name first, then blocks by their text.
    driver::press_key(key::K, modifier::CTRL);
    driver::wait_ms(500);
    check(
        "ctrl+k opens the search field",
        driver::focus_name().to_string() == "searchField",
        format!("focus={}", driver::focus_name()),
    );

    driver::type_text(&QString::from("Project"));
    driver::settle();
    shot("25-search");
    check(
        "typing finds the page and the blocks that mention it",
        driver::search_count() >= 2,
        format!("hits={}", driver::search_count()),
    );

    // The page ranks first, so Enter opens it.
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    shot("26-search-opened-page");
    let opened_page_rows = driver::row_count();
    check(
        "enter opens the page the first hit names",
        opened_page_rows > 0 && opened_page_rows < 20,
        format!("rows={opened_page_rows}"),
    );

    // A block hit opens the block itself, with the caret in it.
    driver::press_key(key::K, modifier::CTRL);
    driver::wait_ms(400);
    // "world" appears only in block text, so the first hit is a block — and it is still one word, unlike
    // "matters", which an earlier step of this run split with a ~.
    driver::type_text(&QString::from("world"));
    driver::settle();
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::type_text(&QString::from("Q"));
    driver::settle();
    shot("27-search-opened-block");
    check(
        "a block hit opens that block with the caret on the match",
        blocks(&root).iter().any(|block| block.contains("Qworld")),
        format!("blocks={:?}", blocks(&root)),
    );

    // ---- the full results view ---------------------------------------------------------------
    // The preview is capped; Ctrl+Enter in the field asks for everything, in the column area.
    driver::press_key(key::K, modifier::CTRL);
    driver::wait_ms(400);
    driver::type_text(&QString::from("My Project"));
    driver::settle();
    driver::press_key(key::RETURN, modifier::CTRL);
    driver::settle();
    shot("26a-all-results");
    check(
        "ctrl+enter in the field opens the full results",
        driver::journal_property(&QString::from("view")).to_string() == "search",
        format!(
            "view={} rows={}",
            driver::journal_property(&QString::from("view")),
            driver::row_count()
        ),
    );
    let result_rows = driver::row_count();
    check(
        "the results view lists headings and matches",
        result_rows > 2,
        format!("rows={result_rows}"),
    );
    check(
        "the results view hides the page star and menu button",
        !driver::visible(&QString::from("favouriteStar"))
            && !driver::visible(&QString::from("pageMenuButton")),
        format!(
            "star={} menu={}",
            driver::visible(&QString::from("favouriteStar")),
            driver::visible(&QString::from("pageMenuButton"))
        ),
    );
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    check(
        "escape leaves the results and returns to the column",
        driver::journal_property(&QString::from("view")).to_string() == "journal",
        format!("view={}", driver::journal_property(&QString::from("view"))),
    );

    // ---- a link in a block at rest opens its page --------------------------------------------
    // Nothing is editing block 1, so its [[My Project]] is a real anchor. Find its pixels with the
    // view's own hit test and click it.
    driver::click_block(0);
    driver::wait_ms(400);
    // Point at the link before clicking it: the pointer shape comes from a HoverHandler, and this is
    // the path where the read-only view used to try to set a `cursorShape` it does not have.
    check(
        "a link in a block at rest takes the pointer",
        driver::hover_link(1),
        "moved the mouse over the link".to_string(),
    );
    driver::wait_ms(120);
    check(
        "a link in a block at rest can be clicked",
        driver::click_link(1),
        "found a link under the pointer and clicked it".to_string(),
    );
    driver::settle();
    shot("28-link-opened");
    let linked_rows = driver::row_count();
    check(
        "clicking a link opens that page",
        linked_rows > 0 && linked_rows < 20,
        format!("rows={linked_rows}"),
    );

    // And the page it opened takes a keystroke — a page with no blocks used to fail here.
    driver::type_text(&QString::from("R"));
    driver::settle();
    shot("29-link-typed");
    let on_page = page_blocks(&root, "My Project");
    check(
        "the page a link opened takes a keystroke",
        on_page.iter().any(|block| block.contains('R')),
        format!(
            "page blocks={on_page:?} journal={:?} focus={}",
            blocks(&root),
            driver::focus_name()
        ),
    );
}

pub(super) fn run_page_actions(
    root: &std::path::Path,
    check: &mut impl FnMut(&str, bool, String),
    shot: &impl Fn(&str),
) {
    // ---- page actions ---------------------------------------------------------------------
    // The link that led here names My Project, so a rename must follow it in the journal too.
    let action_note = || driver::journal_property(&QString::from("note")).to_string();
    driver::click_named(&QString::from("pageMenuButton"), 0);
    driver::settle();
    check(
        "a named page opens its own header menu",
        driver::visible(&QString::from("renamePageMenuItem")),
        format!("focus={}", driver::focus_name()),
    );
    driver::click_named(&QString::from("renamePageMenuItem"), 0);
    driver::settle();
    shot("29a-rename-dialog-light");
    check(
        "the rename dialog opens in the light theme",
        driver::visible(&QString::from("renamePageField"))
            && driver::journal_property(&QString::from("theme")).to_string() == "light",
        format!(
            "theme={}",
            driver::journal_property(&QString::from("theme"))
        ),
    );
    driver::call_journal(&QString::from("apply_theme"), &QString::from("dark"));
    driver::settle();
    shot("29a-rename-dialog-dark");
    check(
        "the rename dialog follows the theme switch",
        driver::visible(&QString::from("renamePageField"))
            && driver::journal_property(&QString::from("theme")).to_string() == "dark",
        format!(
            "theme={}",
            driver::journal_property(&QString::from("theme"))
        ),
    );
    driver::call_journal(&QString::from("apply_theme"), &QString::from("light"));
    driver::settle();
    driver::click_named(&QString::from("renamePageField"), 0);
    driver::settle();
    driver::press_key(key::A, modifier::CTRL);
    driver::type_text(&QString::from("Renamed Project"));
    driver::press_key(key::RETURN, modifier::NONE);
    // Not a bare "could not": an earlier refusal (the fold leaf note) still sits in the note line.
    wait_until(|| {
        action_note().starts_with("Renamed") || action_note().starts_with("could not rename")
    });
    check(
        "a page rename keeps the page and its block",
        page_blocks(&root, "Renamed Project")
            .iter()
            .any(|block| block.contains('R')),
        format!("note={:?}", action_note()),
    );
    shot("29a-page-renamed");

    driver::click_named(&QString::from("journalButton"), 0);
    driver::settle();
    check(
        "the journal link follows the rename",
        blocks(&root)
            .iter()
            .any(|block| block.contains("Renamed Project")),
        format!("blocks={:?}", blocks(&root)),
    );

    driver::click_block_at(0, 0.05);
    driver::settle();
    driver::press_key(key::Z, modifier::CTRL);
    driver::settle();
    wait_until(|| {
        blocks(&root)
            .iter()
            .any(|block| block.contains("[[My Project]]"))
    });
    let after_undo = lognotes_core::Store::open(root.join("lognotes.db")).expect("the store");
    check(
        "one undo restores the old page and the link text",
        blocks(&root)
            .iter()
            .any(|block| block.contains("[[My Project]]"))
            && after_undo
                .page_by_name("renamed project")
                .expect("a lookup")
                .is_none()
            && after_undo
                .page_by_name("my project")
                .expect("a lookup")
                .is_some(),
        format!("blocks={:?}", blocks(&root)),
    );
    // Close every inspection connection before the restore swap below: Windows cannot remove a
    // SQLite file that another open connection still holds, unlike POSIX unlink.
    drop(after_undo);

    // A page that is still linked refuses deletion; the dialog disables the button and the page stays.
    driver::call_journal(&QString::from("open_page"), &QString::from("My Project"));
    wait_until(|| driver::named_text(&QString::from("pageHeading"), 0).to_string() == "My Project");
    let linked = driver::journal_property(&QString::from("page_linked"))
        .to_string()
        .parse::<i32>()
        .unwrap_or(0);
    check(
        "a linked page reports how many links it has",
        linked > 0,
        format!("page_linked={linked}"),
    );
    driver::click_named(&QString::from("pageMenuButton"), 0);
    driver::settle();
    driver::click_named(&QString::from("deletePageMenuItem"), 0);
    driver::settle();
    driver::click_named(&QString::from("confirmDeletePage"), 0);
    driver::settle();
    let still_there = lognotes_core::Store::open(root.join("lognotes.db")).expect("the store");
    check(
        "a linked page is not deleted",
        still_there
            .page_by_name("my project")
            .expect("a lookup")
            .is_some(),
        format!("page_linked={linked}"),
    );
    drop(still_there);
    driver::click_named(&QString::from("cancelDeletePage"), 0);
    driver::settle();

    // An unlinked page goes through the same menu and returns to the journal.
    driver::call_journal(&QString::from("open_page"), &QString::from("Solo"));
    wait_until(|| driver::named_text(&QString::from("pageHeading"), 0).to_string() == "Solo");
    driver::click_named(&QString::from("pageMenuButton"), 0);
    driver::settle();
    driver::click_named(&QString::from("deletePageMenuItem"), 0);
    driver::settle();
    driver::click_named(&QString::from("confirmDeletePage"), 0);
    wait_until(|| action_note().starts_with("Deleted"));
    let after_delete = lognotes_core::Store::open(root.join("lognotes.db")).expect("the store");
    check(
        "an unlinked page is deleted and the journal returns",
        after_delete
            .page_by_name("solo")
            .expect("a lookup")
            .is_none()
            && !driver::visible(&QString::from("pageMenuButton")),
        format!("note={:?}", action_note()),
    );
    drop(after_delete);
    shot("29b-page-deleted");

    shot("29c-sidebar-destinations");
    check(
        "the sidebar offers board and date destinations",
        driver::visible(&QString::from("newBoardButton"))
            && driver::visible(&QString::from("dateButton")),
        format!(
            "board={} date={}",
            driver::visible(&QString::from("newBoardButton")),
            driver::visible(&QString::from("dateButton"))
        ),
    );
    driver::click_named(&QString::from("newBoardButton"), 0);
    driver::settle();
    check(
        "the sidebar's new-board destination opens its dialog",
        driver::visible(&QString::from("boardNameField")),
        format!("focus={}", driver::focus_name()),
    );
    driver::click_named(&QString::from("cancelNewBoard"), 0);
    driver::settle();
    // Date navigation: the control opens, and an unwritten day is a page without a database row
    // until the first keystroke.
    driver::click_named(&QString::from("dateButton"), 0);
    driver::settle();
    check(
        "the journal has a date control",
        driver::visible(&QString::from("datePopupContent")),
        format!("focus={}", driver::focus_name()),
    );
    driver::click_named(&QString::from("dateCancel"), 0);
    driver::settle();
    check(
        "the date control closes without opening a day",
        !driver::visible(&QString::from("datePopupContent")),
        format!("focus={}", driver::focus_name()),
    );
    driver::click_named(&QString::from("dateButton"), 0);
    driver::settle();
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    let selected_day = chrono::Local::now().format("%A, %B %-d, %Y").to_string();
    wait_until(|| driver::named_text(&QString::from("pageHeading"), 0).to_string() == selected_day);
    check(
        "the sidebar's Go to date opens the selected day",
        driver::journal_property(&QString::from("view")).to_string() == "page"
            && driver::named_text(&QString::from("pageHeading"), 0).to_string() == selected_day,
        format!(
            "view={} heading={:?}",
            driver::journal_property(&QString::from("view")),
            driver::named_text(&QString::from("pageHeading"), 0).to_string()
        ),
    );
    driver::click_named(&QString::from("journalButton"), 0);
    driver::settle();

    driver::call_journal(&QString::from("open_page"), &QString::from("2027-01-01"));
    wait_until(|| {
        driver::named_text(&QString::from("pageHeading"), 0)
            .to_string()
            .contains("2027")
    });
    let unwritten = lognotes_core::Store::open(root.join("lognotes.db")).expect("the store");
    check(
        "an unwritten day opens without a row",
        unwritten
            .journal_page("2027-01-01")
            .expect("a lookup")
            .is_none(),
        format!(
            "heading={}",
            driver::named_text(&QString::from("pageHeading"), 0)
        ),
    );
    drop(unwritten);
    driver::click_block_at(0, 0.25);
    driver::settle();
    driver::type_text(&QString::from("future day"));
    driver::settle();
    let written = lognotes_core::Store::open(root.join("lognotes.db")).expect("the store");
    check(
        "the first keystroke creates the day and its block",
        written
            .journal_page("2027-01-01")
            .expect("a lookup")
            .is_some()
            && written
                .day("2027-01-01")
                .expect("the day")
                .blocks
                .iter()
                .any(|block| block.content == "future day"),
        "2027-01-01".to_string(),
    );
    drop(written);
    driver::click_named(&QString::from("journalButton"), 0);
    driver::settle();
}

pub(super) fn run_slash_commands(
    root: &std::path::Path,
    check: &mut impl FnMut(&str, bool, String),
    shot: &impl Fn(&str),
) {
    // ---- slash commands at block level --------------------------------------------------------
    // Back in the journal column: the search steps above left the window on a page, and a slash command
    // belongs to whatever block the caret is in, so start from the column the rest of the run is about.
    driver::click_named(&QString::from("journalButton"), 0);
    driver::settle();

    // Nothing below assumes a row: this scenario follows the app, reading the store once per step and
    // finding what it looks for by content, because *which* block holds the caret is the view's
    // business. Typing "/" opens the menu; Enter then picks the highlighted command rather than
    // splitting the block, and the token does not survive it.
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let todo_before = markers(&root)
        .into_iter()
        .filter(|marker| *marker == Some(Marker::Todo))
        .count();
    driver::type_text(&QString::from("/"));
    driver::settle();
    shot("30-slash-menu");
    check(
        "typing a slash opens the command menu",
        driver::visible(&QString::from("slashMenu")),
        format!("focus={}", driver::focus_name()),
    );
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    shot("31-slash-todo");
    let after_menu = blocks(&root);
    let todos_now = markers(&root)
        .into_iter()
        .filter(|marker| *marker == Some(Marker::Todo))
        .count();
    check(
        "a slash command marks the block and eats the token it replaced",
        todos_now == todo_before + 1 && !after_menu.iter().any(|text| text.contains('/')),
        format!("blocks={after_menu:?} todos {todo_before} -> {todos_now}"),
    );

    // Typing after the "/" narrows the list; Down moves the highlight to today's date command, which
    // writes a link to the journal day instead of setting anything on the block.
    let today_link = format!("[[{today}]]");
    driver::type_text(&QString::from("/to"));
    driver::settle();
    shot("32-slash-filtered");
    check(
        "the menu follows what is typed after the slash",
        driver::visible(&QString::from("slashMenu")),
        format!("focus={}", driver::focus_name()),
    );
    driver::press_key(key::DOWN, modifier::NONE);
    driver::wait_ms(200);
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    let after_date = blocks(&root);
    let target = after_date
        .iter()
        .position(|text| text.contains(&today_link));
    check(
        "down then enter picks the next match, and a date command writes a link to the day",
        target.is_some(),
        format!("blocks={after_date:?}"),
    );
    let target = target.expect("the block the date command wrote into");

    // Esc is the way out that changes nothing: the token stays as ordinary text, and is written.
    driver::press_key(key::END, modifier::CTRL);
    driver::wait_ms(200);
    driver::type_text(&QString::from("/tod"));
    driver::settle();
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    let after_esc = blocks(&root);
    check(
        "esc leaves the token as typed instead of running a command",
        after_esc
            .get(target)
            .map(|text| text.contains(&today_link) && text.ends_with("/tod"))
            .unwrap_or(false),
        format!("blocks={after_esc:?}"),
    );

    // The scheduled command goes through the same calendar Ctrl+Shift+S opens — Right, then Enter, is
    // tomorrow — and the date plus the token's removal are one write: one Ctrl+Z takes the whole
    // command back, date and text together. Saving is held while the menu is open, so the text the
    // undo returns to is the block as it stood before the token was typed.
    let text_before = after_esc.get(target).cloned().unwrap_or_default();
    let dates_before = scheduled(&root);
    let tomorrow = (chrono::Local::now() + chrono::Days::new(1))
        .format("%Y-%m-%d")
        .to_string();
    driver::type_text(&QString::from(" /sch"));
    driver::settle();
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    shot("34-slash-scheduled");
    driver::press_key(key::RIGHT, modifier::NONE);
    driver::wait_ms(300);
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    let after_scheduled = blocks(&root);
    let dates = scheduled(&root);
    check(
        "the scheduled command opens the calendar, and accepting it dates the block",
        dates.get(target) == Some(&Some(tomorrow.clone()))
            && after_scheduled
                .get(target)
                .map(|text| !text.contains("/sch"))
                .unwrap_or(false),
        format!("scheduled={dates:?} blocks={after_scheduled:?}"),
    );

    let dated = after_scheduled.get(target).cloned().unwrap_or_default();
    driver::press_key(key::Z, modifier::CTRL);
    driver::settle();
    let after_undo = blocks(&root);
    let dates_undone = scheduled(&root);
    check(
        "one undo takes back the command's date and the token it replaced",
        after_undo.get(target) == Some(&text_before)
            && after_undo.get(target) != Some(&dated)
            && dates_undone.get(target) == dates_before.get(target),
        format!("blocks={after_undo:?} scheduled={dates_undone:?} was {dates_before:?}"),
    );
    driver::press_key(key::Z, modifier::CTRL | modifier::SHIFT);
    driver::settle();

    // ---- slash fold, delete, indent and outdent, on pages of their own -----------------------
    // Each command gets a fresh named page, so its blocks are known exactly and nothing here can
    // disturb the date-link step below, which reads today's blocks by index.
    let page_all = |name: &str| -> Vec<BlockRow> {
        let store = Store::open(root.join("lognotes.db")).expect("open a slash page");
        let Some(page) = store.page_by_name(name).expect("read a slash page") else {
            return Vec::new();
        };
        store
            .page_blocks_all(page.id)
            .expect("read a slash page's blocks")
    };
    let page_contents = |name: &str| -> Vec<String> {
        page_all(name)
            .into_iter()
            .map(|block| block.content)
            .collect()
    };

    let page_depths = |name: &str| -> Vec<u32> {
        page_all(name)
            .into_iter()
            .map(|block| block.depth)
            .collect()
    };
    let open_fold_page = |name: &str| {
        driver::call_journal(&QString::from("open_page"), &QString::from(name));
        wait_until(|| driver::named_text(&QString::from("pageHeading"), 0).to_string() == name);
        driver::click_block(0);
        driver::wait_ms(200);
        driver::settle();
    };

    // /fold and /unfold on a parent, then /fold refused on its leaf child.
    open_fold_page("Fold Slash Test");
    driver::type_text(&QString::from("slice parent"));
    driver::settle();
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::type_text(&QString::from("slice child"));
    driver::settle();
    driver::press_key(key::TAB, modifier::NONE);
    driver::settle();
    driver::click_block_at(row_with("slice parent"), 0.25);
    driver::settle();
    driver::press_key(key::END, modifier::NONE);
    driver::type_text(&QString::from(" /fold"));
    driver::settle();
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    shot("34a-slash-fold");
    let fold_rows = page_all("Fold Slash Test");
    check(
        "slash fold folds the block and eats its token",
        fold_rows.first().map(|row| row.collapsed).unwrap_or(false)
            && fold_rows.iter().all(|row| !row.content.contains("/fold")),
        format!("blocks={fold_rows:?}"),
    );
    driver::press_key(key::END, modifier::NONE);
    driver::type_text(&QString::from(" /unfold"));
    driver::settle();
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    let unfold_rows = page_all("Fold Slash Test");
    check(
        "slash unfold brings the children back and eats its token",
        unfold_rows
            .first()
            .map(|row| !row.collapsed)
            .unwrap_or(false)
            && unfold_rows
                .iter()
                .all(|row| !row.content.contains("/unfold")),
        format!("blocks={unfold_rows:?}"),
    );
    driver::click_block_at(row_with("slice child"), 0.25);
    driver::settle();
    driver::press_key(key::END, modifier::NONE);
    driver::type_text(&QString::from(" /fold"));
    driver::settle();
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    let leaf_rows = page_all("Fold Slash Test");
    check(
        "slash fold on a leaf keeps its text and leaves a note",
        leaf_rows
            .get(1)
            .map(|row| row.content.contains("/fold") && !row.collapsed)
            .unwrap_or(false)
            && !leaf_rows[0].collapsed
            && driver::journal_property(&QString::from("note"))
                .to_string()
                .contains("could not fold"),
        format!(
            "note={:?} blocks={:?}",
            driver::journal_property(&QString::from("note")).to_string(),
            page_contents("Fold Slash Test")
        ),
    );

    // /delete takes a parent and its child with it, one Ctrl+Z brings both back. The parent is
    // the page's first block, which is what makes the restore the first-block case too.
    open_fold_page("Delete Slash Test");
    driver::type_text(&QString::from("slice delete parent"));
    driver::settle();
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::type_text(&QString::from("slice delete child"));
    driver::settle();
    driver::press_key(key::TAB, modifier::NONE);
    driver::settle();
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::press_key(key::BACKTAB, modifier::SHIFT);
    driver::settle();
    driver::type_text(&QString::from("slice after"));
    driver::settle();
    driver::click_block_at(row_with("slice delete parent"), 0.25);
    driver::settle();
    driver::press_key(key::END, modifier::NONE);
    driver::type_text(&QString::from(" /delete"));
    driver::settle();
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    shot("34b-slash-delete");
    check(
        "slash delete removes the block, its child and its token",
        page_contents("Delete Slash Test") == ["slice after"],
        format!("blocks={:?}", page_contents("Delete Slash Test")),
    );
    driver::press_key(key::Z, modifier::CTRL);
    driver::settle();
    check(
        "one ctrl+z restores the deleted subtree and its text",
        page_contents("Delete Slash Test")
            == ["slice delete parent", "slice delete child", "slice after"]
            && page_depths("Delete Slash Test") == [0, 1, 0],
        format!(
            "blocks={:?} depths={:?}",
            page_contents("Delete Slash Test"),
            page_depths("Delete Slash Test")
        ),
    );
    // Deleting again and typing proves where the caret went: the keystroke lands at the start of
    // the next editable block, not in the page's first block.
    driver::click_block_at(row_with("slice delete parent"), 0.25);
    driver::settle();
    driver::press_key(key::END, modifier::NONE);
    driver::type_text(&QString::from(" /delete"));
    driver::settle();
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::type_text(&QString::from("!"));
    driver::settle();
    let caret_probe = page_contents("Delete Slash Test") == ["!slice after"];
    driver::press_key(key::Z, modifier::CTRL);
    driver::settle();
    driver::press_key(key::Z, modifier::CTRL);
    driver::settle();
    check(
        "after slash delete the caret is in the next editable block",
        caret_probe
            && page_contents("Delete Slash Test")
                == ["slice delete parent", "slice delete child", "slice after"],
        format!("blocks={:?}", page_contents("Delete Slash Test")),
    );

    // /indent and /outdent move the block and strip the token, one undo step for both halves.
    open_fold_page("Indent Slash Test");
    driver::type_text(&QString::from("slice first"));
    driver::settle();
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::type_text(&QString::from("slice second"));
    driver::settle();
    let second_before = page_contents("Indent Slash Test")[1].clone();
    driver::press_key(key::END, modifier::NONE);
    driver::type_text(&QString::from(" /indent"));
    driver::settle();
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    shot("34c-slash-indent");
    check(
        "slash indent deepens the block and eats its token",
        page_depths("Indent Slash Test") == [0, 1]
            && page_contents("Indent Slash Test")[1] == format!("{second_before} "),
        format!(
            "depths={:?} blocks={:?}",
            page_depths("Indent Slash Test"),
            page_contents("Indent Slash Test")
        ),
    );
    driver::press_key(key::Z, modifier::CTRL);
    driver::settle();
    check(
        "one ctrl+z after slash indent restores the text and the level together",
        page_depths("Indent Slash Test") == [0, 0]
            && page_contents("Indent Slash Test")[1] == second_before,
        format!(
            "depths={:?} blocks={:?}",
            page_depths("Indent Slash Test"),
            page_contents("Indent Slash Test")
        ),
    );
    driver::press_key(key::Z, modifier::CTRL | modifier::SHIFT);
    driver::settle();
    driver::type_text(&QString::from("?"));
    driver::settle();
    let caret_stayed = page_contents("Indent Slash Test")[0] == "slice first"
        && page_contents("Indent Slash Test")[1].contains('?');
    driver::press_key(key::Z, modifier::CTRL);
    driver::settle();
    check(
        "the caret stayed in the indented block",
        caret_stayed && page_depths("Indent Slash Test") == [0, 1],
        format!("blocks={:?}", page_contents("Indent Slash Test")),
    );
    let second_before_out = page_contents("Indent Slash Test")[1].clone();
    driver::press_key(key::END, modifier::NONE);
    driver::type_text(&QString::from(" /outdent"));
    driver::settle();
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    check(
        "slash outdent shallows the block and eats its token",
        page_depths("Indent Slash Test") == [0, 0]
            && page_contents("Indent Slash Test")[1] == format!("{second_before_out} "),
        format!(
            "depths={:?} blocks={:?}",
            page_depths("Indent Slash Test"),
            page_contents("Indent Slash Test")
        ),
    );
    driver::press_key(key::Z, modifier::CTRL);
    driver::settle();
    check(
        "one ctrl+z after slash outdent restores the text and the level together",
        page_depths("Indent Slash Test") == [0, 1]
            && page_contents("Indent Slash Test")[1] == second_before_out,
        format!(
            "depths={:?} blocks={:?}",
            page_depths("Indent Slash Test"),
            page_contents("Indent Slash Test")
        ),
    );

    // /delete on an untouched page's placeholder refuses, and the typed token is kept as text.
    open_fold_page("Empty Slash Test");
    driver::type_text(&QString::from("/delete"));
    driver::settle();
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    check(
        "slash delete on the placeholder keeps its text and leaves a note",
        page_contents("Empty Slash Test") == ["/delete"]
            && driver::journal_property(&QString::from("note"))
                .to_string()
                .contains("could not delete")
            && driver::journal_error().to_string().is_empty(),
        format!(
            "note={:?} error={:?} blocks={:?}",
            driver::journal_property(&QString::from("note")).to_string(),
            driver::journal_error().to_string(),
            page_contents("Empty Slash Test")
        ),
    );

    // Back to the journal with the caret at the end of the date-link block, where the next step
    // expects it: its Down then leaves the block and renders it, link and all.
    driver::click_named(&QString::from("journalButton"), 0);
    driver::settle();
    driver::click_block_at(target as i32, 0.25);
    driver::settle();
    driver::press_key(key::END, modifier::CTRL);
    driver::wait_ms(200);

    // A date link really is a link to the day: clicking it opens that day as a page, under the same day
    // heading the column uses and without the star a named page carries. Down leaves the block first,
    // so it is rendered and its link can be clicked.
    driver::press_key(key::DOWN, modifier::NONE);
    driver::settle();
    check(
        "the date link in a block at rest can be clicked",
        driver::click_link(target as i32),
        format!("row {target} of {:?}", blocks(&root)),
    );
    driver::settle();
    shot("33-day-page");
    let heading = chrono::Local::now().format("%A, %B %-d, %Y").to_string();
    let shown = driver::named_text(&QString::from("pageHeading"), 0).to_string();
    check(
        "clicking a date link opens that day as a page under its day heading",
        shown == heading && !driver::visible(&QString::from("favouriteStar")),
        format!("heading={shown:?} expected {heading:?}"),
    );
}

/// A real PNG the view can decode: solid rows, stored (uncompressed) zlib blocks.
pub(super) fn png_file(width: u32, height: u32, rgb: [u8; 3]) -> Vec<u8> {
    pub(super) fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = 0xffff_ffffu32;
        for byte in bytes {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = if crc & 1 != 0 {
                    (crc >> 1) ^ 0xedb8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }
    pub(super) fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let mut crc_data = kind.to_vec();
        crc_data.extend_from_slice(data);
        out.extend_from_slice(&crc32(&crc_data).to_be_bytes());
    }
    let mut raw = Vec::new();
    for _ in 0..height {
        raw.push(0);
        for _ in 0..width {
            raw.extend_from_slice(&rgb);
        }
    }
    let mut zlib = vec![0x78, 0x01];
    let mut adler_a = 1u32;
    let mut adler_b = 0u32;
    for byte in &raw {
        adler_a = (adler_a + u32::from(*byte)) % 65521;
        adler_b = (adler_b + adler_a) % 65521;
    }
    let blocks: Vec<&[u8]> = raw.chunks(65535).collect();
    for (index, block) in blocks.iter().enumerate() {
        zlib.push(u8::from(index + 1 == blocks.len()));
        let len = block.len() as u16;
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(block);
    }
    zlib.extend_from_slice(&((adler_b << 16) | adler_a).to_be_bytes());

    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(&mut png, b"IHDR", &ihdr);
    chunk(&mut png, b"IDAT", &zlib);
    chunk(&mut png, b"IEND", &[]);
    png
}

pub(super) fn run_images(
    root: &std::path::Path,
    check: &mut impl FnMut(&str, bool, String),
    shot: &impl Fn(&str),
) {
    // ---- images: paste, drop, /Image ----------------------------------------------------------
    // A page of its own, so the blocks are known exactly. The native picker and the drag are
    // the two halves no harness can perform; the steps drive what follows them through the
    // host functions those halves call.
    driver::call_journal(&QString::from("open_page"), &QString::from("Images Test"));
    wait_until(|| {
        driver::named_text(&QString::from("pageHeading"), 0).to_string() == "Images Test"
    });
    driver::click_block(0);
    driver::wait_ms(200);
    driver::settle();
    let page_contents = |root: &std::path::Path| -> Vec<String> {
        // Read-only: a normal open sweeps orphaned assets, and after the undo check
        // below the pasted image is exactly that — the app's redo must still find it.
        let store = Store::open_read_only(root.join("lognotes.db")).expect("open the images page");
        let Some(page) = store.page_by_name("Images Test").expect("read the page") else {
            return Vec::new();
        };
        store
            .page_blocks_all(page.id)
            .expect("read the blocks")
            .into_iter()
            .map(|block| block.content)
            .collect()
    };

    // The drawn size of the image whose alt is `alt`, found by its accessible name —
    // never the first blockImage in the model, which is some other row's picture.
    let image_size_by_alt = |alt: &str| -> Option<(f64, f64)> {
        (0..16).find_map(|index| {
            if driver::accessible(&QString::from("blockImage"), index, &QString::from("name"))
                .to_string()
                != alt
            {
                return None;
            }
            let size = driver::named_size(&QString::from("blockImage"), index).to_string();
            let (width, height) = size.split_once('x')?;
            Some((width.parse().ok()?, height.parse().ok()?))
        })
    };

    // Paste a screenshot: an image-only clipboard inserts the reference at the caret and the
    // picture draws under the block; one undo removes the reference.
    driver::type_text(&QString::from("the dialog "));
    driver::settle();
    driver::set_clipboard_image(320, 200);
    driver::press_key(key::V, modifier::CTRL);
    driver::settle();
    shot("34i-image-paste");
    let pasted = page_contents(root);
    check(
        "pasting a screenshot inserts the reference and draws the image",
        pasted
            .first()
            .is_some_and(|text| text.contains("![Pasted image ") && text.contains("](asset:"))
            && driver::visible(&QString::from("blockImage")),
        format!("blocks={pasted:?}"),
    );
    // The requirement's accessible element (role Graphic in Qt QML, which has no Image
    // role), named by the alt and outside the Tab chain.
    check(
        "the drawn image is one accessible element named by its alt",
        driver::accessible(&QString::from("blockImage"), 0, &QString::from("name"))
            .to_string()
            .starts_with("Pasted image")
            && driver::accessible(&QString::from("blockImage"), 0, &QString::from("focusable"))
                .to_string()
                == "false",
        format!(
            "name={} role={}",
            driver::accessible(&QString::from("blockImage"), 0, &QString::from("name")),
            driver::accessible(&QString::from("blockImage"), 0, &QString::from("role"))
        ),
    );
    check(
        "the image stays drawn while its block is being edited",
        driver::visible(&QString::from("blockImage"))
            && driver::editor_text(row_with("the dialog"))
                .to_string()
                .contains("](asset:"),
        format!("editor={:?}", driver::editor_text(row_with("the dialog"))),
    );
    driver::press_key(key::Z, modifier::CTRL);
    driver::settle();
    check(
        "one undo removes the pasted reference",
        page_contents(root)
            .first()
            .is_some_and(|text| !text.contains("asset:")),
        format!("blocks={:?}", page_contents(root)),
    );
    driver::press_key(key::Z, modifier::CTRL | modifier::SHIFT);
    driver::settle();
    // Undo/redo leave the caret before the reference; go to the block's end before splitting it.
    driver::press_key(key::END, modifier::CTRL);

    // Text paste is unchanged, and an image-plus-text clipboard pastes the text.
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::set_clipboard_text(&QString::from("plain words"));
    driver::press_key(key::V, modifier::CTRL);
    driver::settle();
    check(
        "a text clipboard pastes the text and stores no image",
        page_contents(root).iter().any(|text| text == "plain words"),
        format!("blocks={:?}", page_contents(root)),
    );
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::set_clipboard_image_and_text(&QString::from("from the browser"));
    driver::press_key(key::V, modifier::CTRL);
    driver::settle();
    check(
        "an image-plus-text clipboard pastes the text",
        page_contents(root)
            .iter()
            .any(|text| text == "from the browser"),
        format!("blocks={:?}", page_contents(root)),
    );

    // Drop several files, one of them not an image, on a resting block; and a drop on the
    // heading does nothing.
    let files = root.join("drop-files");
    std::fs::create_dir_all(&files).expect("a drop folder");
    let first = files.join("first shot.png");
    let second = files.join("quixotic-tall.png");
    let notes = files.join("notes.txt");
    std::fs::write(&first, png_file(200, 120, [200, 60, 60])).expect("first png");
    std::fs::write(&second, png_file(400, 1200, [60, 60, 200])).expect("tall png");
    std::fs::write(&notes, b"not an image").expect("notes");
    // dropImages takes a model row (the heading is row 0); row_with counts block rows only.
    let resting = row_with("plain words") + 1;
    let paths = json!([
        first.to_string_lossy(),
        notes.to_string_lossy(),
        second.to_string_lossy()
    ]);
    driver::call_host(
        &QString::from("dropImages"),
        &QString::from(json!([resting, "plain words", paths]).to_string().as_str()),
    );
    driver::settle();
    shot("34j-image-drop");
    let dropped = page_contents(root);
    check(
        "dropping files appends the images in order and refuses the text file by name",
        dropped.iter().any(|text| {
            text.starts_with("plain words ![first shot](asset:")
                && text.contains("![quixotic-tall](asset:")
        }) && note().contains("notes.txt"),
        format!("blocks={dropped:?} note={}", note()),
    );
    let tall_size = image_size_by_alt("quixotic-tall");
    check(
        "a tall image is capped at 420 DIP",
        tall_size.is_some_and(|(width, height)| {
            height <= 420.5 && (width - height * 400.0 / 1200.0).abs() < 1.5
        }),
        format!("tall image size={tall_size:?}"),
    );

    // A wide screenshot on the same resting block: column width, aspect kept, under the
    // cap, and the same size once loading has had its chance to jump the column.
    let wide = files.join("wide-shot.png");
    std::fs::write(&wide, png_file(2560, 1440, [60, 160, 60])).expect("wide png");
    let resting_text = page_contents(root)
        .into_iter()
        .find(|text| text.starts_with("plain words"))
        .unwrap_or_default();
    driver::call_host(
        &QString::from("dropImages"),
        &QString::from(
            json!([resting, resting_text, [wide.to_string_lossy()]])
                .to_string()
                .as_str(),
        ),
    );
    driver::settle();
    wait_until(|| image_size_by_alt("wide-shot").is_some());
    let wide_first = image_size_by_alt("wide-shot");
    driver::wait_ms(500);
    driver::settle();
    let wide_size = image_size_by_alt("wide-shot");
    let column_width = (0..16)
        .filter_map(|index| {
            let size = driver::named_size(&QString::from("imageArea"), index).to_string();
            size.split_once('x')?.0.parse::<f64>().ok()
        })
        .fold(0.0f64, f64::max);
    check(
        "a wide screenshot draws at the column width with its aspect kept",
        wide_size.is_some_and(|(width, height)| {
            (width - column_width).abs() < 2.0
                && (height - width * 1440.0 / 2560.0).abs() < 1.5
                && height <= 420.5
        }) && wide_first == wide_size,
        format!("wide size={wide_size:?} first={wide_first:?} column={column_width}"),
    );
    let dropped = page_contents(root);
    driver::call_host(
        &QString::from("dropImages"),
        &QString::from(json!([0, "", paths]).to_string().as_str()),
    );
    driver::settle();
    check(
        "dropping on the heading changes nothing",
        page_contents(root) == dropped,
        format!("blocks={:?}", page_contents(root)),
    );

    // /Image picks a JPEG: the token is replaced by the reference in the same undo step.
    // The picker itself is native and modal, so the step drives the pick half directly.
    driver::click_block(row_with("from the browser"));
    driver::settle();
    driver::press_key(key::END, modifier::CTRL);
    driver::type_text(&QString::from(" /image"));
    driver::settle();
    check(
        "the slash menu offers Image",
        driver::visible(&QString::from("slashMenu"))
            && driver::accessible(&QString::from("slashRow"), 0, &QString::from("name"))
                .to_string()
                .contains("Image"),
        format!(
            "first row={}",
            driver::accessible(&QString::from("slashRow"), 0, &QString::from("name"))
        ),
    );
    driver::call_host(&QString::from("beginImagePick"), &QString::from("[false]"));
    driver::settle();
    let jpeg = files.join("photo.jpg");
    // A real JPEG the view can decode: a header-only file would draw a QML decode warning.
    assert!(driver::write_jpeg(
        &QString::from(jpeg.to_string_lossy().as_ref()),
        320,
        240
    ));
    driver::call_host(
        &QString::from("pickImageFile"),
        &QString::from(json!([jpeg.to_string_lossy()]).to_string().as_str()),
    );
    driver::settle();
    shot("34k-image-slash");
    let picked = page_contents(root);
    check(
        "/Image replaces the token with the reference",
        picked
            .iter()
            .any(|text| text.contains("![photo](asset:") && !text.contains("/image")),
        format!("blocks={picked:?}"),
    );

    // A renamed file picked through /Image is refused by name and the token stays as text.
    driver::press_key(key::END, modifier::CTRL);
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::type_text(&QString::from("/image"));
    driver::settle();
    driver::call_host(&QString::from("beginImagePick"), &QString::from("[false]"));
    driver::settle();
    let renamed = files.join("renamed.png");
    std::fs::write(&renamed, b"plain text in a png coat").expect("renamed");
    driver::call_host(
        &QString::from("pickImageFile"),
        &QString::from(json!([renamed.to_string_lossy()]).to_string().as_str()),
    );
    driver::settle();
    check(
        "a renamed file is refused by name and the token stays",
        note().contains("renamed.png") && page_contents(root).iter().any(|text| text == "/image"),
        format!("blocks={:?} note={}", page_contents(root), note()),
    );

    // A block that is only an image: empty text line, picture below, still editable.
    // The token block is the fourth block (model row 4, under the heading); beginEdit
    // scrolls it into view and focuses it, where a click would land on the quiet note
    // overlaying the bottom of the window.
    driver::call_host(&QString::from("beginEdit"), &QString::from("[4, 999]"));
    driver::settle();
    driver::press_key(key::END, modifier::CTRL);
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::set_clipboard_image(160, 90);
    driver::press_key(key::V, modifier::CTRL);
    driver::settle();
    shot("34l-image-only-block");
    check(
        "an image-only block draws its picture and keeps its reference editable",
        page_contents(root)
            .iter()
            .any(|text| text.starts_with("![Pasted image ") && text.ends_with(')'))
            && driver::visible(&QString::from("blockImage")),
        format!(
            "blocks={:?} focus={}",
            page_contents(root),
            driver::focus_name()
        ),
    );

    // A reference whose bytes are not stored: quiet missing note, no picture, and the
    // export later counts it missing. Hand-typed onto the token block (model row 4),
    // as a reference copied from another graph would arrive. A snapshot still in
    // flight from the attach commands may land under this typing; the shell preserves
    // unsaved text across a rebuild, so one typing is enough.
    driver::call_host(&QString::from("beginEdit"), &QString::from("[4, 999]"));
    driver::settle();
    driver::press_key(key::END, modifier::CTRL);
    driver::type_text(&QString::from(format!(
        " ![gone](asset:{})",
        "0".repeat(64)
    )));
    driver::settle();
    wait_until(|| page_contents(root).iter().any(|text| text.contains("gone")));
    wait_until(|| driver::visible(&QString::from("missingImage")));
    shot("34n-image-missing");
    check(
        "a dangling reference shows the missing note naming its alt",
        driver::visible(&QString::from("missingImage"))
            && driver::named_text(&QString::from("missingImage"), 0)
                .to_string()
                .contains("gone"),
        format!(
            "note={:?} blocks={:?} focus={}",
            driver::named_text(&QString::from("missingImage"), 0),
            page_contents(root),
            driver::focus_name()
        ),
    );

    // A click after the omitted reference lands on the word clicked, against the real
    // RichText: the two spaces around the reference collapse to one shown space, and the
    // caret mapping must not come up one short.
    driver::call_journal(&QString::from("open_page"), &QString::from("Images Test"));
    driver::settle();
    driver::call_host(&QString::from("beginEdit"), &QString::from("[1, 999]"));
    driver::settle();
    driver::press_key(key::END, modifier::CTRL);
    driver::type_text(&QString::from(" from Tuesday"));
    driver::settle();
    driver::call_host(&QString::from("beginEdit"), &QString::from("[2, 0]"));
    driver::settle();
    let _ = driver::scroll_named(&QString::from("column"), 0.0);
    driver::settle();
    let dialog_row = row_with("the dialog");
    wait_until(|| {
        driver::rendered_text(dialog_row)
            .to_string()
            .contains("Tuesday")
    });
    let shown = driver::rendered_text(dialog_row).to_string();
    shot("34o-image-click-caret");
    let shown_tuesday = shown.find("Tuesday").unwrap_or(usize::MAX);
    driver::click_rendered_position(dialog_row, shown_tuesday as i32);
    driver::settle();
    let raw = driver::editor_text(dialog_row).to_string();
    check(
        "clicking a word after an omitted image puts the caret on that word",
        shown == "the dialog from Tuesday"
            && driver::editor_cursor(dialog_row) as usize
                == raw.find("Tuesday").unwrap_or(usize::MAX),
        format!(
            "shown={shown:?} cursor={} raw={raw:?} focus={} html={:?}",
            driver::editor_cursor(dialog_row),
            driver::focus_name(),
            driver::row_html(dialog_row)
        ),
    );

    // Searching a word that only lives in alt text finds the block, and the full-results
    // snippet highlights the word inside the bracketed alt.
    driver::press_key(key::K, modifier::CTRL);
    driver::wait_ms(400);
    driver::type_text(&QString::from("quixotic"));
    driver::settle();
    wait_until(|| driver::search_count() > 0);
    driver::click_named(&QString::from("searchField"), 0);
    driver::settle();
    driver::press_key(key::RETURN, modifier::CTRL);
    driver::settle();
    shot("34m-image-search-alt");
    let snippet = driver::named_text(&QString::from("summaryRow"), 0).to_string();
    check(
        "a search match in alt text is highlighted in the snippet",
        snippet.contains("background-color") && snippet.contains(">quixotic</span>"),
        format!("snippet={snippet:?}"),
    );

    // Back to the journal for the scenarios that follow.
    driver::click_named(&QString::from("journalButton"), 0);
    driver::settle();
}

pub(super) fn run_settings_and_themes(
    root: &std::path::Path,
    check: &mut impl FnMut(&str, bool, String),
    shot: &impl Fn(&str),
) {
    // ---- the settings page: what it shows, and the three things it does ----------------------
    driver::click_named(&QString::from("settingsButton"), 0);
    driver::settle();
    shot("30-settings");
    check(
        "the gear opens the settings page",
        driver::visible(&QString::from("settingsPage"))
            && driver::named_string(&QString::from("settingsButton"), &QString::from("variant"))
                .to_string()
                == "active",
        format!("focus={}", driver::focus_name()),
    );

    driver::press_key(key::K, modifier::CTRL);
    driver::wait_ms(400);
    shot("30-settings-ctrlk");
    check(
        "ctrl+k in settings focuses search",
        driver::visible(&QString::from("settingsPage"))
            && driver::focus_name().to_string() == "searchField",
        format!("focus={}", driver::focus_name()),
    );
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::wait_ms(300);

    driver::press_key(key::S, modifier::CTRL | modifier::SHIFT);
    driver::wait_ms(400);
    check(
        "ctrl+shift+s in settings opens no schedule picker",
        !driver::visible(&QString::from("datePopupContent")),
        format!("focus={}", driver::focus_name()),
    );

    let folds_before_settings = rows(&root)
        .into_iter()
        .map(|row| row.collapsed)
        .collect::<Vec<bool>>();
    driver::press_key(key::PERIOD, modifier::CTRL);
    driver::wait_ms(400);
    check(
        "ctrl+. in settings folds nothing and says so in the note line",
        rows(&root)
            .into_iter()
            .map(|row| row.collapsed)
            .collect::<Vec<bool>>()
            == folds_before_settings
            && driver::named_text(&QString::from("settingsNote"), 0)
                .to_string()
                .contains("could not fold"),
        format!(
            "note={:?} focus={}",
            driver::named_text(&QString::from("settingsNote"), 0).to_string(),
            driver::focus_name()
        ),
    );
    driver::click_named(&QString::from("settingsButton"), 0);
    driver::wait_ms(300);

    let data_path = driver::journal_property(&QString::from("data_path")).to_string();
    check(
        "it names the database file",
        data_path.ends_with("lognotes.db") && !data_path.is_empty(),
        data_path.clone(),
    );
    let backup_path = driver::journal_property(&QString::from("backup_path")).to_string();
    check(
        "it names the backups folder",
        backup_path.ends_with("backups"),
        backup_path.clone(),
    );

    wait_until(|| {
        driver::journal_property(&QString::from("storage_loading")).to_string() == "false"
    });
    let image_count = driver::journal_property(&QString::from("image_count")).to_string();
    let image_bytes = driver::journal_property(&QString::from("image_bytes")).to_string();
    let cache_bytes = driver::journal_property(&QString::from("cache_bytes")).to_string();
    let backup_count = driver::journal_property(&QString::from("backup_count")).to_string();
    let backup_bytes = driver::journal_property(&QString::from("backup_bytes")).to_string();
    let images_text = driver::named_text(&QString::from("imagesUsage"), 0).to_string();
    let cache_text = driver::named_text(&QString::from("cacheUsage"), 0).to_string();
    let backup_text = driver::named_text(&QString::from("backupUsage"), 0).to_string();
    let retention_hint = driver::named_text(&QString::from("backupRetentionHint"), 0).to_string();
    check(
        "Settings shows stored image and cache use with the regenerable hint",
        image_count != "0"
            && image_count != "-1"
            && image_bytes != "0"
            && cache_bytes != "0"
            && images_text.starts_with(&format!("{image_count} \u{00b7} "))
            && cache_text.ends_with("B")
            && driver::named_text(&QString::from("cacheHint"), 0)
                .to_string()
                .contains("rebuilt when needed"),
        format!(
            "images={image_count}/{image_bytes} cache={cache_bytes} text={images_text:?}/{cache_text:?}"
        ),
    );
    let expected_copies = if backup_count == "1" {
        "1 copy".to_string()
    } else {
        format!("{backup_count} copies")
    };
    check(
        "Settings shows the backup total and what retention keeps",
        backup_count != "0"
            && backup_count != "-1"
            && backup_bytes != "0"
            && backup_text.starts_with(&expected_copies)
            && backup_text.contains(" \u{00b7} ")
            && retention_hint.contains("daily and weekly copies")
            && retention_hint.contains("manual and safety copies are kept"),
        format!(
            "backups={backup_count}/{backup_bytes} text={backup_text:?} hint={retention_hint:?}"
        ),
    );
    let about = driver::named_text(&QString::from("aboutVersion"), 0).to_string();
    check(
        "the About section names the build and the version is the package version",
        about == format!("LogNotes {}", env!("CARGO_PKG_VERSION"))
            && driver::journal_property(&QString::from("version")).to_string()
                == env!("CARGO_PKG_VERSION"),
        about,
    );
    check(
        "the app can offer a restore",
        driver::journal_property(&QString::from("can_restore")).to_string() == "true",
        driver::journal_property(&QString::from("can_restore")).to_string(),
    );

    // ---- the note font: the picker, the theme it follows, and a family from another machine ------
    let default_font = driver::note_font().to_string();
    driver::click_named(&QString::from("chooseFont"), 0);
    driver::settle();
    shot("30a-font-dialog-light");
    check(
        "the font picker opens with the filter focused",
        driver::visible(&QString::from("fontFilter"))
            && driver::focus_name().to_string() == "fontFilter",
        format!("focus={}", driver::focus_name()),
    );

    driver::type_text(&QString::from("mono"));
    driver::settle();
    let picked = driver::named_text(&QString::from("fontFamilyItem"), 0).to_string();
    check(
        "typing in the font filter lists matches",
        !picked.is_empty() && picked.to_lowercase().contains("mono"),
        format!("first={picked:?}"),
    );

    driver::call_journal(&QString::from("apply_theme"), &QString::from("dark"));
    driver::settle();
    shot("30b-font-dialog-dark");
    check(
        "the font picker follows the theme switch",
        driver::visible(&QString::from("fontFilter"))
            && driver::journal_property(&QString::from("theme")).to_string() == "dark",
        format!(
            "theme={}",
            driver::journal_property(&QString::from("theme"))
        ),
    );
    driver::call_journal(&QString::from("apply_theme"), &QString::from("light"));
    driver::settle();

    driver::click_named(&QString::from("fontFamilyItem"), 0);
    driver::settle();
    shot("30a-font-selected");
    check(
        "selecting a font previews it without applying",
        driver::journal_property(&QString::from("font_family"))
            .to_string()
            .is_empty()
            && driver::visible(&QString::from("fontFilter")),
        format!(
            "stored={:?}",
            driver::journal_property(&QString::from("font_family")).to_string()
        ),
    );
    driver::click_named(&QString::from("applyFont"), 0);
    driver::settle();
    // The setting lands through the worker; on a slow machine the snapshot that
    // carries it back can trail the click by more than a settle.
    wait_until(|| driver::journal_property(&QString::from("font_family")).to_string() == picked);
    let stored = Store::open(root.join("lognotes.db"))
        .expect("the store")
        .setting("font_family")
        .expect("read the font setting");
    let rendered_shows = || {
        driver::row_html(0)
            .to_string()
            .contains(&format!("font-family:'{picked}'"))
    };
    wait_until(rendered_shows);
    check(
        "applying a font sets the notes and is remembered",
        picked != default_font
            && driver::journal_property(&QString::from("font_family")).to_string() == picked
            && driver::note_font().to_string() == picked
            && stored.as_deref() == Some(picked.as_str())
            && rendered_shows(),
        format!(
            "picked={picked:?} default={default_font:?} note={:?} stored={stored:?} rendered={}",
            driver::note_font().to_string(),
            rendered_shows()
        ),
    );

    driver::close_settings();
    driver::settle();
    shot("30c-font-applied");
    driver::click_named(&QString::from("settingsButton"), 0);
    driver::settle();

    driver::click_named(&QString::from("chooseFont"), 0);
    driver::settle();
    driver::click_named(&QString::from("fontFamilyItem"), 0);
    driver::settle();
    driver::click_named(&QString::from("applyFont"), 0);
    driver::settle();
    check(
        "the Default entry restores the app font",
        driver::journal_property(&QString::from("font_family"))
            .to_string()
            .is_empty()
            && driver::note_font().to_string() == default_font,
        format!(
            "note={:?} default={default_font:?}",
            driver::note_font().to_string()
        ),
    );

    // A family stored on another machine is kept, but the notes use the app font rather than an
    // arbitrary substitute.
    driver::call_journal(
        &QString::from("apply_font_family"),
        &QString::from("No Such Font 12345"),
    );
    driver::settle();
    let missing_row = driver::named_text(&QString::from("noteFontLabel"), 0).to_string();
    let missing_stored = Store::open(root.join("lognotes.db"))
        .expect("the store")
        .setting("font_family")
        .expect("read the font setting");
    check(
        "an unavailable font falls back to the app font",
        driver::note_font().to_string() == default_font
            && missing_stored.as_deref() == Some("No Such Font 12345"),
        format!(
            "note={:?} default={default_font:?} stored={missing_stored:?}",
            driver::note_font().to_string()
        ),
    );
    check(
        "the settings row says the font is not installed",
        missing_row.ends_with("(not installed)"),
        missing_row.clone(),
    );
    shot("30d-font-missing");

    driver::click_named(&QString::from("chooseFont"), 0);
    driver::settle();
    driver::click_named(&QString::from("fontFamilyItem"), 0);
    driver::settle();
    driver::click_named(&QString::from("applyFont"), 0);
    driver::settle();
    check(
        "picking Default clears an unavailable font",
        driver::journal_property(&QString::from("font_family"))
            .to_string()
            .is_empty()
            && driver::note_font().to_string() == default_font,
        format!("note={:?}", driver::note_font().to_string()),
    );

    // ---- the note text size: the buttons, the delegates, and the store ----------------------
    let size_value = || driver::named_text(&QString::from("noteSizeValue"), 0).to_string();
    let stored_size = || {
        Store::open(root.join("lognotes.db"))
            .expect("the store")
            .setting("note_size")
            .expect("read the note size")
    };
    check(
        "the note size starts at 16",
        size_value() == "16" && stored_size().as_deref().is_none_or(|stored| stored == "16"),
        format!("shown={:?} stored={:?}", size_value(), stored_size()),
    );

    driver::click_named(&QString::from("noteSizeUp"), 0);
    driver::settle();
    let raised = size_value() == "17"
        && driver::journal_property(&QString::from("note_size")).to_string() == "17";
    driver::close_settings();
    driver::settle();
    let editor_raised = driver::block_font_size(0);
    let rendered_raised = driver::rendered_font_size(0);
    shot("30e-size-17");
    check(
        "raising the size from Settings reaches the editor and the rendered note",
        raised
            && editor_raised == 17
            && rendered_raised == 17
            && stored_size().as_deref() == Some("17"),
        format!(
            "shown={:?} stored={:?} editor={editor_raised} rendered={rendered_raised}",
            size_value(),
            stored_size()
        ),
    );

    driver::click_named(&QString::from("settingsButton"), 0);
    driver::settle();
    for _ in 0..7 {
        driver::click_named(&QString::from("noteSizeUp"), 0);
        driver::wait_ms(30);
    }
    driver::settle();
    let at_top = size_value() == "24"
        && !driver::named_bool(&QString::from("noteSizeUp"), &QString::from("enabled"))
        && driver::named_bool(&QString::from("noteSizeDown"), &QString::from("enabled"));

    driver::click_named(&QString::from("chooseFont"), 0);
    driver::settle();
    let preview_size = driver::named_font_size(&QString::from("fontPreview"), 0);
    let reached_dialog_button = tab_until("cancelFont", 6);
    let dialog_ring = driver::focus_property(&QString::from("focusRing")).to_string();
    driver::call_journal(&QString::from("apply_theme"), &QString::from("dark"));
    driver::settle();
    if driver::focus_name().to_string() != "cancelFont" {
        tab_until("cancelFont", 6);
    }
    let dialog_focus_dark = driver::focus_name().to_string() == "cancelFont";
    let dialog_ring_dark = driver::focus_property(&QString::from("focusRing")).to_string();
    driver::call_journal(&QString::from("apply_theme"), &QString::from("light"));
    driver::settle();
    if driver::focus_name().to_string() != "cancelFont" {
        tab_until("cancelFont", 6);
    }
    driver::click_named(&QString::from("cancelFont"), 0);
    driver::settle();
    shot("30f-size-24");
    check(
        "the size stops at 24 and the font sample follows it",
        at_top && preview_size == 24,
        format!("shown={:?} preview={preview_size}", size_value()),
    );
    check(
        "a focused button in a dialog paints the theme ring in both themes",
        reached_dialog_button
            && dialog_ring.contains("3a6ea5")
            && dialog_focus_dark
            && dialog_ring_dark.contains("8fb6e8"),
        format!(
            "focus={} reached={reached_dialog_button} light={dialog_ring:?} dark={dialog_ring_dark:?}/{dialog_focus_dark}",
            driver::focus_name()
        ),
    );

    for _ in 0..12 {
        driver::click_named(&QString::from("noteSizeDown"), 0);
        driver::wait_ms(40);
    }
    driver::settle();
    let at_bottom = size_value() == "12"
        && !driver::named_bool(&QString::from("noteSizeDown"), &QString::from("enabled"))
        && driver::named_bool(&QString::from("noteSizeUp"), &QString::from("enabled"));
    for _ in 0..4 {
        driver::click_named(&QString::from("noteSizeUp"), 0);
        driver::wait_ms(40);
    }
    driver::settle();
    let back_to_default = size_value() == "16"
        && driver::named_bool(&QString::from("noteSizeDown"), &QString::from("enabled"))
        && driver::named_bool(&QString::from("noteSizeUp"), &QString::from("enabled"));
    driver::close_settings();
    driver::settle();
    let editor_back = driver::block_font_size(0);
    let rendered_back = driver::rendered_font_size(0);
    shot("30g-size-16");
    check(
        "the size stops at 12 and lowering it restores the editor and the store",
        at_bottom
            && back_to_default
            && editor_back == 16
            && rendered_back == 16
            && stored_size().as_deref() == Some("16"),
        format!(
            "at_bottom={at_bottom} shown={:?} stored={:?} editor={editor_back} rendered={rendered_back}",
            size_value(),
            stored_size()
        ),
    );
    driver::click_named(&QString::from("settingsButton"), 0);
    driver::settle();

    // ---- custom themes: create in the editor, apply from the picker, denser, fallbacks -------
    shot("30i-theme-light");
    let set_hex = |index: i32, hex: &str| {
        // States and Code rows sit below the fold; scroll them into reach first. The Text rows
        // sit below the ten-button base selector, so they need a small scroll of their own.
        let _ = driver::scroll_named(
            &QString::from("settingsFlickable"),
            if index >= 11 {
                650.0
            } else if index >= 7 {
                300.0
            } else {
                0.0
            },
        );
        driver::wait_ms(200);
        driver::click_named(&QString::from("themeTokenHex"), index);
        driver::wait_ms(200);
        driver::press_key(key::A, modifier::CTRL);
        driver::type_text(&QString::from(hex));
        driver::press_key(key::RETURN, modifier::NONE);
        driver::settle();
    };
    let set_name = |name: &str| {
        // The name field sits at the top of the editor; token edits may have scrolled away.
        let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
        driver::wait_ms(200);
        driver::click_named(&QString::from("themeNameField"), 0);
        driver::wait_ms(200);
        driver::press_key(key::A, modifier::CTRL);
        driver::type_text(&QString::from(name));
        driver::settle();
    };

    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("newTheme"), 0);
    driver::settle();
    shot("30l-theme-editor");
    check(
        "new theme opens the editor sub-view in settings",
        driver::visible(&QString::from("themeNameField"))
            && driver::visible(&QString::from("settingsPage")),
        "the editor replaced the settings list".to_string(),
    );
    check(
        "the theme preview draws open and done task boxes instead of marker chips",
        driver::visible(&QString::from("themePreviewOpenTask"))
            && driver::visible(&QString::from("themePreviewDoneTask")),
        format!(
            "open={} done={}",
            driver::visible(&QString::from("themePreviewOpenTask")),
            driver::visible(&QString::from("themePreviewDoneTask"))
        ),
    );
    set_name("Livetest Theme");

    // Token rows, in group order: Surfaces 0..6, Text 7..10, States 11..21 (accent is 11),
    // Code 22..26. Editing the accent shows in the preview at once; reset returns it to the
    // inherited Light value.
    set_hex(11, "#7a3a9c");
    let preview = driver::named_text(&QString::from("themePreviewBody"), 0).to_string();
    check(
        "the preview follows a token edit",
        preview.contains("#7a3a9c"),
        format!("preview={preview:?}"),
    );
    // Only the overridden row's Reset is in the tree's visible set, so it is the first match.
    driver::click_named(&QString::from("themeTokenReset"), 0);
    driver::settle();
    let reset_hex = driver::named_text(&QString::from("themeTokenHex"), 11).to_string();
    check(
        "reset returns the token to its inherited value",
        reset_hex == "#3a6ea5",
        format!("accent hex after reset={reset_hex:?}"),
    );
    set_hex(11, "#7a3a9c");

    // Text at #8a857c on the light page is weak (warned) but readable (save stays open); text at
    // the page colour itself blocks the save.
    set_hex(7, "#8a857c");
    check(
        "a weak pair warns and save stays available",
        driver::visible(&QString::from("themeContrastWarning"))
            && driver::named_bool(&QString::from("themeEditorSave"), &QString::from("enabled")),
        format!(
            "warning={} enabled={}",
            driver::visible(&QString::from("themeContrastWarning")),
            driver::named_bool(&QString::from("themeEditorSave"), &QString::from("enabled"))
        ),
    );
    set_hex(7, "#faf9f7");
    check(
        "text at the page colour blocks the save",
        !driver::named_bool(&QString::from("themeEditorSave"), &QString::from("enabled"))
            && driver::visible(&QString::from("themeContrastBlocked")),
        format!(
            "enabled={} blocked={}",
            driver::named_bool(&QString::from("themeEditorSave"), &QString::from("enabled")),
            driver::visible(&QString::from("themeContrastBlocked"))
        ),
    );
    set_hex(7, "#242424");

    // Esc with changes asks first; confirming discards the draft.
    set_name("Discarded Theme");
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::wait_ms(400);
    check(
        "escape with changes asks before discarding",
        driver::visible(&QString::from("themeDiscardConfirm")),
        "edited the name, then escape".to_string(),
    );
    driver::click_named(&QString::from("themeDiscardConfirm"), 0);
    driver::settle();
    check(
        "confirming discards the draft and leaves the editor",
        !driver::visible(&QString::from("themeNameField")),
        "the editor sub-view closed".to_string(),
    );

    // Save a real custom theme and apply it.
    driver::click_named(&QString::from("newTheme"), 0);
    driver::settle();
    set_name("Livetest Theme");
    set_hex(11, "#7a3a9c");
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 100000.0);
    driver::wait_ms(300);
    driver::click_named(&QString::from("themeEditorSave"), 0);
    driver::settle();
    let custom_id = driver::journal_property(&QString::from("theme")).to_string();
    let stored_custom = Store::open(root.join("lognotes.db"))
        .expect("the store")
        .setting("theme")
        .expect("read the theme setting");
    let theme_label = driver::named_text(&QString::from("themeNameLabel"), 0).to_string();
    check(
        "saving and applying a custom theme switches the window and is remembered",
        custom_id.starts_with("custom-")
            && stored_custom.as_deref() == Some(custom_id.as_str())
            && theme_label.contains("Livetest Theme"),
        format!("id={custom_id:?} stored={stored_custom:?} label={theme_label:?}"),
    );
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    shot("30j-theme-custom");

    // A family the theme names but this machine lacks: the row says so, legacy stays untouched.
    driver::call_journal(
        &QString::from("apply_font_family"),
        &QString::from("No Such Font 12345"),
    );
    driver::settle();
    let theme_font_row = driver::named_text(&QString::from("noteFontLabel"), 0).to_string();
    let legacy_font = Store::open(root.join("lognotes.db"))
        .expect("the store")
        .setting("font_family")
        .expect("read the legacy font setting");
    check(
        "a missing theme font falls back and the row says so",
        theme_font_row.ends_with("(not installed)")
            && legacy_font.as_deref().unwrap_or("").is_empty(),
        format!("row={theme_font_row:?} legacy={legacy_font:?}"),
    );
    driver::call_journal(&QString::from("apply_font_family"), &QString::from(""));
    driver::settle();

    // Density is part of the theme: edit it from the picker's Edit button and re-save.
    driver::click_named(&QString::from("themeButton"), 0);
    driver::wait_ms(300);
    // Only the custom row carries a visible Edit button, so it is the first match.
    driver::click_named(&QString::from("themeEditButton"), 0);
    driver::settle();
    driver::click_named(&QString::from("themeDensitySpacious"), 0);
    driver::settle();
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 100000.0);
    driver::wait_ms(300);
    driver::click_named(&QString::from("themeEditorSave"), 0);
    driver::settle();
    let themes_json = driver::journal_property(&QString::from("themes")).to_string();
    check(
        "changing density to spacious reaches the window scale",
        themes_json.contains("\"density\":\"spacious\"")
            && themes_json.contains("\"densityFactor\":1.15"),
        "the saved theme carries spacious at factor 1.15".to_string(),
    );
    driver::close_settings();
    driver::settle();
    shot("30k-theme-spacious");
    driver::click_named(&QString::from("settingsButton"), 0);
    driver::settle();

    // An unknown active id falls back to Light in memory, with a notice, and the journal opens.
    driver::call_journal(
        &QString::from("apply_theme"),
        &QString::from("no-such-theme"),
    );
    driver::settle();
    check(
        "an unknown theme id falls back to light with a notice and the journal open",
        driver::journal_property(&QString::from("theme")).to_string() == "light"
            && driver::journal_property(&QString::from("note"))
                .to_string()
                .contains("not available")
            && driver::journal_property(&QString::from("error"))
                .to_string()
                .is_empty()
            && driver::journal_property(&QString::from("ready")).to_string() == "true",
        format!(
            "theme={} note={:?} error={:?}",
            driver::journal_property(&QString::from("theme")),
            driver::journal_property(&QString::from("note")).to_string(),
            driver::journal_property(&QString::from("error")).to_string()
        ),
    );
    driver::call_journal(&QString::from("apply_theme"), &QString::from("light"));
    driver::settle();

    // ---- fancy built-ins: picker order, applying each from Settings, preset fonts, a Nord custom -
    let stored_setting = |key: &str| {
        Store::open(root.join("lognotes.db"))
            .expect("the store")
            .setting(key)
            .expect("read the setting")
    };
    let apply_theme_from_settings = |filter: &str| {
        let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
        driver::settle();
        driver::click_named(&QString::from("chooseTheme"), 0);
        driver::wait_ms(300);
        driver::type_text(&QString::from(filter));
        driver::wait_ms(200);
        driver::press_key(key::RETURN, modifier::NONE);
        driver::settle();
    };

    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("chooseTheme"), 0);
    driver::wait_ms(300);
    shot("30m-theme-picker-order");
    let picker_row_names: Vec<String> = (0..3)
        .map(|index| driver::named_text(&QString::from("themeRowName"), index).to_string())
        .collect();
    let custom_row_detail = driver::named_text(&QString::from("themeRowDetail"), 2).to_string();
    let picker_themes: Value =
        serde_json::from_str(&driver::journal_property(&QString::from("themes")).to_string())
            .unwrap_or(Value::Null);
    let picker_ids: Vec<String> = picker_themes
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("id").and_then(Value::as_str).map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    check(
        "the picker lists the custom theme before the fancy built-ins",
        picker_ids.len() == 11
            && picker_ids[0] == "light"
            && picker_ids[1] == "dark"
            && picker_ids[2].starts_with("custom-")
            && picker_ids[3..]
                == [
                    "catppuccin",
                    "forest",
                    "leonida-sunset",
                    "nord",
                    "rose-pine",
                    "sakura",
                    "sepia",
                    "tokyo-night",
                ]
            && picker_row_names[0] == "Light"
            && picker_row_names[1] == "Dark"
            && custom_row_detail.contains("Light based"),
        format!("ids={picker_ids:?} rows={picker_row_names:?} custom_detail={custom_row_detail:?}"),
    );
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::wait_ms(300);

    let fancy_themes: [(&str, &str, &str); 8] = [
        ("sepia", "Sepia", "Liberation Serif"),
        ("sakura", "Sakura", "iA Writer Duospace"),
        ("nord", "Nord", "Liberation Sans"),
        ("forest", "Forest", "Noto Serif"),
        ("tokyo-night", "Tokyo Night", "JetBrainsMono Nerd Font"),
        ("catppuccin", "Catppuccin", "iA Writer Mono S"),
        ("rose-pine", "Rose Pine", "iA Writer Quattro S"),
        ("leonida-sunset", "Leonida Sunset", "Adwaita Sans"),
    ];
    for (id, name, preset) in fancy_themes {
        apply_theme_from_settings(id);
        let label = driver::named_text(&QString::from("themeNameLabel"), 0).to_string();
        shot(&format!("30m-theme-{id}-settings"));
        check(
            &format!("applying {name} from Settings takes its colours and preset font"),
            driver::journal_property(&QString::from("theme")).to_string() == id
                && stored_setting("theme").as_deref() == Some(id)
                && stored_setting("font_family").as_deref() == Some(preset)
                && driver::journal_property(&QString::from("font_family")).to_string() == preset
                && label.contains(name),
            format!(
                "theme={} stored_theme={:?} stored_font={:?} label={label:?}",
                driver::journal_property(&QString::from("theme")),
                stored_setting("theme"),
                stored_setting("font_family")
            ),
        );
        driver::close_settings();
        driver::settle();
        shot(&format!("30m-theme-{id}-journal"));
        driver::click_named(&QString::from("settingsButton"), 0);
        driver::settle();
    }

    apply_theme_from_settings("tokyo-night");
    check(
        "activating Tokyo Night writes JetBrainsMono Nerd Font to the legacy setting",
        stored_setting("font_family").as_deref() == Some("JetBrainsMono Nerd Font")
            && driver::journal_property(&QString::from("font_family")).to_string()
                == "JetBrainsMono Nerd Font",
        format!("stored_font={:?}", stored_setting("font_family")),
    );
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("chooseFont"), 0);
    driver::settle();
    driver::type_text(&QString::from("mono"));
    driver::settle();
    let picked_after_activation =
        driver::named_text(&QString::from("fontFamilyItem"), 0).to_string();
    driver::click_named(&QString::from("fontFamilyItem"), 0);
    driver::settle();
    driver::click_named(&QString::from("applyFont"), 0);
    driver::settle();
    check(
        "the font picker can change the font after activation without reactivating",
        !picked_after_activation.is_empty()
            && picked_after_activation != "JetBrainsMono Nerd Font"
            && stored_setting("font_family").as_deref() == Some(picked_after_activation.as_str())
            && driver::journal_property(&QString::from("theme")).to_string() == "tokyo-night",
        format!(
            "picked={picked_after_activation:?} stored_font={:?}",
            stored_setting("font_family")
        ),
    );
    apply_theme_from_settings("tokyo-night");
    check(
        "reactivating Tokyo Night reapplies its preset font",
        stored_setting("font_family").as_deref() == Some("JetBrainsMono Nerd Font"),
        format!("stored_font={:?}", stored_setting("font_family")),
    );
    apply_theme_from_settings("light");
    check(
        "activating Light does not erase the font Tokyo Night wrote",
        driver::journal_property(&QString::from("theme")).to_string() == "light"
            && stored_setting("font_family").as_deref() == Some("JetBrainsMono Nerd Font"),
        format!(
            "theme={} stored_font={:?}",
            driver::journal_property(&QString::from("theme")),
            stored_setting("font_family")
        ),
    );

    // A Nord-based custom theme, made in the editor: a typed override survives a base change,
    // reset returns it to the Nord value, and saving applies the new theme.
    driver::click_named(&QString::from("newTheme"), 0);
    driver::settle();
    set_name("Nord Based");
    set_hex(11, "#ff0000");
    wait_until(|| driver::named_text(&QString::from("themeTokenHex"), 11).to_string() == "#ff0000");
    // The base selector sits at the top of the editor; go back there before clicking it.
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("themeBaseNord"), 0);
    driver::settle();
    wait_until(|| {
        driver::named_text(&QString::from("themeTokenHex"), 0).to_string() == "#2e3440"
            && driver::named_text(&QString::from("themeTokenHex"), 11).to_string() == "#ff0000"
    });
    shot("30m-theme-nord-editor");
    let kept_accent = driver::named_text(&QString::from("themeTokenHex"), 11).to_string();
    let inherited_page = driver::named_text(&QString::from("themeTokenHex"), 0).to_string();
    check(
        "changing the base keeps typed overrides and inherits the new base",
        kept_accent == "#ff0000" && inherited_page == "#2e3440",
        format!("accent={kept_accent:?} page={inherited_page:?}"),
    );
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 650.0);
    driver::wait_ms(200);
    driver::click_named(&QString::from("themeTokenReset"), 0);
    driver::settle();
    wait_until(|| driver::named_text(&QString::from("themeTokenHex"), 11).to_string() == "#81a1c1");
    let reset_accent = driver::named_text(&QString::from("themeTokenHex"), 11).to_string();
    check(
        "reset returns the accent to the Nord value",
        reset_accent == "#81a1c1",
        format!("accent after reset={reset_accent:?}"),
    );
    set_hex(11, "#ff0000");
    wait_until(|| driver::named_text(&QString::from("themeTokenHex"), 11).to_string() == "#ff0000");
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 100000.0);
    driver::wait_ms(300);
    driver::click_named(&QString::from("themeEditorSave"), 0);
    driver::settle();
    let nord_custom_id = driver::journal_property(&QString::from("theme")).to_string();
    let stored_nord_theme = stored_setting("theme");
    let nord_label = driver::named_text(&QString::from("themeNameLabel"), 0).to_string();
    let footer_name = driver::named_text(&QString::from("themeButton"), 0).to_string();
    let nord_themes: Value =
        serde_json::from_str(&driver::journal_property(&QString::from("themes")).to_string())
            .unwrap_or(Value::Null);
    let nord_entry = nord_themes
        .as_array()
        .and_then(|items| {
            items.iter().find(|item| {
                item.get("id").and_then(Value::as_str) == Some(nord_custom_id.as_str())
            })
        })
        .cloned()
        .unwrap_or(Value::Null);
    check(
        "the Nord-based custom theme is applied, named, and remembered",
        nord_custom_id.starts_with("custom-")
            && stored_nord_theme.as_deref() == Some(nord_custom_id.as_str())
            && nord_label.contains("Nord Based")
            && footer_name.contains("Nord Based")
            && nord_entry.get("base").and_then(Value::as_str) == Some("nord")
            && nord_entry
                .get("tokens")
                .and_then(|tokens| tokens.get("page"))
                .and_then(Value::as_str)
                == Some("#2e3440")
            && nord_entry
                .get("tokens")
                .and_then(|tokens| tokens.get("accent"))
                .and_then(Value::as_str)
                == Some("#ff0000"),
        format!(
            "id={nord_custom_id:?} stored={stored_nord_theme:?} label={nord_label:?} footer={footer_name:?} entry={nord_entry}"
        ),
    );
    shot("30m-theme-nord-custom");
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 0.0);
    driver::settle();
    driver::click_named(&QString::from("chooseTheme"), 0);
    driver::wait_ms(300);
    let nord_row_detail = driver::named_text(&QString::from("themeRowDetail"), 3).to_string();
    check(
        "the Nord-based custom row names Nord as its base",
        nord_row_detail.contains("Nord based"),
        format!("detail={nord_row_detail:?}"),
    );
    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::wait_ms(300);
    apply_theme_from_settings("light");
    check(
        "the fancy section returns to Light for the steps that follow",
        driver::journal_property(&QString::from("theme")).to_string() == "light",
        format!(
            "theme={}",
            driver::journal_property(&QString::from("theme"))
        ),
    );
}

pub(super) fn run_backup_export_import_and_restore(
    root: &std::path::Path,
    check: &mut impl FnMut(&str, bool, String),
    shot: &impl Fn(&str),
) {
    // The day's copy was written as the store opened; "Back up now" adds one beside it.
    let count_backups = || {
        driver::journal_property(&QString::from("backups"))
            .to_string()
            .matches("\"name\"")
            .count()
    };
    let before_backup = count_backups();
    // Scroll the BACKUPS section into view first: where Settings was left scrolled depends on
    // the steps above, and a click outside the viewport reaches nothing.
    let _ = driver::scroll_named(&QString::from("settingsFlickable"), 400.0);
    driver::settle();
    shot("31a-before-backup-click");
    driver::click_named(&QString::from("backupNow"), 0);
    wait_until(|| count_backups() > before_backup);
    check(
        "back up now writes a copy and lists it",
        count_backups() > before_backup,
        format!("before={before_backup} after={}", count_backups()),
    );

    // The folder picker cannot be driven headlessly, so the invokable it calls once it returns is
    // driven directly: everything after the dialog is the real path.
    let export_dir = root.join("exported");
    driver::call_journal(
        &QString::from("export_to"),
        &QString::from(export_dir.to_string_lossy().as_ref()),
    );
    // Wait for the export's own note, not the backup one still in the property.
    wait_until(|| note().starts_with("Exported") || note().starts_with("could not export"));
    // A day file with bullets in it, and one file per page.
    let markdown_in = |folder: &str| -> Vec<std::path::PathBuf> {
        std::fs::read_dir(export_dir.join(folder))
            .map(|entries| {
                entries
                    .filter_map(|entry| entry.ok())
                    .map(|entry| entry.path())
                    .filter(|path| path.extension().is_some_and(|ext| ext == "md"))
                    .collect()
            })
            .unwrap_or_default()
    };
    let days = markdown_in("journals");
    let wrote_a_day = days
        .iter()
        .any(|path| std::fs::read_to_string(path).is_ok_and(|text| text.starts_with("- ")));
    let day_file = wrote_a_day.then(|| days[0].clone());
    let export_no_doing = ["journals", "pages"].iter().all(|folder| {
        markdown_in(folder)
            .iter()
            .filter_map(|path| std::fs::read_to_string(path).ok())
            .all(|text| !text.contains("DOING"))
    });
    shot("31-exported");
    check(
        "export writes bullets into journals/ and a file per page, never DOING",
        day_file.is_some() && !markdown_in("pages").is_empty() && export_no_doing,
        format!(
            "note={:?} days={} pages={} no_doing={export_no_doing}",
            note(),
            days.len(),
            markdown_in("pages").len()
        ),
    );

    // The images scenario ran before this export: assets land beside the pages, the note
    // counts them, and the dangling reference is counted missing.
    let asset_files = std::fs::read_dir(export_dir.join("assets"))
        .map(|entries| entries.filter_map(|entry| entry.ok()).count())
        .unwrap_or(0);
    check(
        "export writes the assets folder and counts images and the missing one",
        asset_files > 0 && note().contains("image") && note().contains("1 image missing"),
        format!("assets={asset_files} note={:?}", note()),
    );

    // Re-import the exported folder into an empty store and compare every block's marker and date.
    let source = Store::open(root.join("lognotes.db")).expect("the live store");
    let mut round_trip = Store::open_in_memory().expect("an empty store");
    lognotes_core::import_markdown(
        &mut round_trip,
        &export_dir,
        lognotes_core::ImportMode::Merge,
    )
    .expect("re-import the export");
    let block_states = |store: &Store| {
        let mut rows = Vec::new();
        for page in store.pages().expect("pages") {
            for block in store.page_blocks(page.id).expect("blocks") {
                rows.push((
                    page.name.clone(),
                    block.content.trim_end().to_string(),
                    block.marker,
                    block.scheduled_date,
                ));
            }
        }
        rows.sort_by(|left, right| {
            left.0
                .cmp(&right.0)
                .then_with(|| left.1.cmp(&right.1))
                .then_with(|| left.2.map(Marker::label).cmp(&right.2.map(Marker::label)))
                .then_with(|| left.3.cmp(&right.3))
        });
        rows
    };
    let live_states = block_states(&source);
    let restored_states = block_states(&round_trip);
    let live_tasks = live_states.iter().filter(|row| row.2.is_some()).count();
    let live_scheduled = live_states.iter().filter(|row| row.3.is_some()).count();
    check(
        "re-importing the exported folder restores every block's marker and schedule",
        live_states == restored_states && live_tasks > 0 && live_scheduled > 0,
        format!(
            "blocks={} -> {} tasks={live_tasks} scheduled={live_scheduled}",
            live_states.len(),
            restored_states.len()
        ),
    );
    drop(source);

    // The page has to hold up in the other theme too.
    driver::click_named(&QString::from("themeButton"), 0);
    driver::wait_ms(300);
    driver::click_named(&QString::from("themeRow"), 1);
    driver::settle();
    shot("31b-settings-dark");
    check(
        "the settings page survives the theme switch",
        driver::visible(&QString::from("settingsPage")),
        format!(
            "theme={}",
            driver::journal_property(&QString::from("theme"))
        ),
    );
    driver::click_named(&QString::from("themeButton"), 0);
    driver::wait_ms(300);
    driver::click_named(&QString::from("themeRow"), 0);
    driver::settle();

    // The import-mode and export-confirmation dialogs normally follow a native file picker, which
    // cannot be driven headlessly; open them through their own dialog objects to check their surface
    // in both themes, then cancel without writing.
    let opened_import = driver::open_named(&QString::from("importModeChooser"));
    driver::settle();
    shot("31c-import-dialog-light");
    check(
        "the import mode dialog opens in the light theme",
        opened_import
            && driver::visible(&QString::from("importMerge"))
            && driver::journal_property(&QString::from("theme")).to_string() == "light",
        format!(
            "theme={}",
            driver::journal_property(&QString::from("theme"))
        ),
    );
    driver::call_journal(&QString::from("apply_theme"), &QString::from("dark"));
    driver::settle();
    shot("31d-import-dialog-dark");
    check(
        "the import mode dialog follows the theme switch",
        driver::visible(&QString::from("importMerge"))
            && driver::journal_property(&QString::from("theme")).to_string() == "dark",
        format!(
            "theme={}",
            driver::journal_property(&QString::from("theme"))
        ),
    );
    driver::click_named(&QString::from("importCancel"), 0);
    driver::settle();
    driver::call_journal(&QString::from("apply_theme"), &QString::from("light"));
    driver::settle();

    let opened_export = driver::open_named(&QString::from("confirmReplace"));
    driver::settle();
    shot("31e-export-dialog-light");
    check(
        "the export confirmation opens in the light theme",
        opened_export
            && driver::visible(&QString::from("confirmExport"))
            && driver::journal_property(&QString::from("theme")).to_string() == "light",
        format!(
            "theme={}",
            driver::journal_property(&QString::from("theme"))
        ),
    );
    driver::call_journal(&QString::from("apply_theme"), &QString::from("dark"));
    driver::settle();
    shot("31f-export-dialog-dark");
    check(
        "the export confirmation follows the theme switch",
        driver::visible(&QString::from("confirmExport"))
            && driver::journal_property(&QString::from("theme")).to_string() == "dark",
        format!(
            "theme={}",
            driver::journal_property(&QString::from("theme"))
        ),
    );
    driver::click_named(&QString::from("cancelExport"), 0);
    driver::settle();
    driver::call_journal(&QString::from("apply_theme"), &QString::from("light"));
    driver::settle();

    // ---- the local agent bridge --------------------------------------------------------------
    // Leave Settings, open a project with journal links, and exercise the same loopback endpoint
    // the MCP adapter uses.
    driver::close_settings();
    driver::settle();
    driver::call_journal(&QString::from("open_page"), &QString::from("My Project"));
    wait_until(|| driver::named_text(&QString::from("pageHeading"), 0).to_string() == "My Project");
    wait_until(|| root.join("lognotes-agent.json").exists());
    shot("31g-agent-project");
    let context = bridge_call(
        &root,
        "project_context",
        json!({"page": "My Project", "full": true}),
    )
    .expect("the bridge answers project context");
    let source_count = context["sources"]
        .as_array()
        .map(|items| items.len())
        .unwrap_or(0);
    check(
        "the agent bridge returns project context with journal sources",
        source_count > 0
            && context["digest"]["exists"] == false
            && context["agent_tasks"]
                .as_array()
                .is_some_and(|items| items.is_empty()),
        format!("context={context}"),
    );

    driver::set_agent_busy(true);
    let busy = bridge_call(
        &root,
        "project_consolidation",
        json!({"page": "My Project", "through": chrono::Local::now().format("%Y-%m-%d").to_string()}),
    );
    check(
        "the agent bridge refuses a write while the editor is busy",
        busy.as_ref()
            .err()
            .is_some_and(|error| error.contains("editor_busy")),
        format!("answer={busy:?}"),
    );
    driver::set_agent_busy(false);

    let source_day = context["sources"]
        .as_array()
        .and_then(|items| items.first())
        .and_then(|source| source["day"].as_str())
        .expect("a source day")
        .to_string();
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let applied = bridge_call(
        &root,
        "project_consolidation",
        json!({
            "page": "My Project",
            "through": today,
            "brief": {
                "current_state": [
                    {"text": "The project has a linked journal record", "sources": [source_day]}
                ],
                "decisions": [],
                "open_questions": []
            },
            "timeline_entries": [
                {"date": source_day, "text": "Agent consolidation arrived"}
            ],
            "tasks_to_create": [
                {"text": "Review the agent digest", "source_day": source_day}
            ],
            "task_updates": []
        }),
    )
    .expect("the bridge applies a consolidation");
    driver::settle();
    check(
        "the agent bridge applies a digest and a task",
        applied["applied"] == true && applied["tasks_created"] == 1 && applied["tasks_closed"] == 0,
        format!("result={applied}"),
    );

    let after_apply = bridge_call(
        &root,
        "project_context",
        json!({"page": "My Project", "full": true}),
    )
    .expect("the digest is readable");
    let digest_blocks = after_apply["digest"]["blocks"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    check(
        "the digest, timeline, and marked task are readable through the bridge",
        after_apply["digest"]["exists"] == true
            && digest_blocks.iter().any(|block| {
                block["content"]
                    .as_str()
                    .is_some_and(|text| text.contains("The project has a linked journal record"))
            })
            && digest_blocks.iter().any(|block| {
                block["content"].as_str().is_some_and(|text| {
                    text.starts_with(&format!("{source_day}: Agent consolidation arrived"))
                })
            })
            && after_apply["agent_tasks"].as_array().is_some_and(|tasks| {
                tasks.iter().any(|task| {
                    task["text"]
                        .as_str()
                        .is_some_and(|text| text.contains("Review the agent digest"))
                })
            }),
        format!("context={after_apply}"),
    );
    shot("31h-agent-digest");
    let agent_day = bridge_call(&root, "get_day", json!({"date": today})).expect("the day reads");
    let agent_block = agent_day["blocks"].as_array().and_then(|blocks| {
        blocks.iter().find(|block| {
            block["content"]
                .as_str()
                .is_some_and(|text| text.contains("Review the agent digest"))
        })
    });
    let agenda_after_agent = bridge_call(&root, "get_agenda", json!({})).expect("the agenda reads");
    check(
        "an agent task is an undated open task outside the agenda",
        agent_block
            .is_some_and(|block| block["marker"] == "TODO" && block["scheduled_date"].is_null())
            && agenda_after_agent["rows"].as_array().is_some_and(|rows| {
                rows.iter().all(|row| {
                    !row["block"]["content"]
                        .as_str()
                        .is_some_and(|text| text.contains("Review the agent digest"))
                })
            }),
        format!("block={agent_block:?} agenda={agenda_after_agent}"),
    );

    driver::set_agent_busy(false);
    driver::press_key(key::Z, modifier::CTRL);
    driver::settle();
    let after_undo = bridge_call(
        &root,
        "project_context",
        json!({"page": "My Project", "full": true}),
    )
    .expect("the context is readable after undo");
    check(
        "one undo removes the digest and the agent task",
        after_undo["digest"]["exists"] == false
            && after_undo["agent_tasks"]
                .as_array()
                .is_some_and(|tasks| tasks.is_empty()),
        format!("context={after_undo}"),
    );
    shot("31i-agent-undone");

    // The v7 graph seeded before launch migrated on open: its DOING row is an open task and the
    // window reads it as the same task CheckBox.
    driver::call_journal(&QString::from("open_page"), &QString::from("Legacy Doing"));
    wait_until(|| {
        driver::named_text(&QString::from("pageHeading"), 0).to_string() == "Legacy Doing"
    });
    let legacy_role =
        driver::accessible(&QString::from("blockCheck"), 0, &QString::from("role")).to_string();
    let legacy_name =
        driver::accessible(&QString::from("blockCheck"), 0, &QString::from("name")).to_string();
    let legacy_checked =
        driver::accessible(&QString::from("blockCheck"), 0, &QString::from("checked")).to_string();
    let legacy_store = Store::open(root.join("lognotes.db")).expect("the store");
    let legacy_page = legacy_store
        .page_by_name("Legacy Doing")
        .expect("a lookup")
        .expect("the seeded page");
    let legacy_blocks = legacy_store.page_blocks(legacy_page.id).expect("blocks");
    check(
        "a pre-change v7 DOING row migrates to open and reads as a task box in the window",
        legacy_blocks.len() == 1
            && legacy_blocks[0].content == "legacy doing block"
            && legacy_blocks[0].marker == Some(Marker::Todo)
            && legacy_role == "44"
            && legacy_name == "Task: legacy doing block"
            && legacy_checked == "false",
        format!(
            "blocks={legacy_blocks:?} role={legacy_role} name={legacy_name:?} checked={legacy_checked}"
        ),
    );
    shot("31j-legacy-doing-open");
    drop(legacy_store);

    driver::click_named(&QString::from("journalButton"), 0);
    driver::settle();
    driver::click_named(&QString::from("settingsButton"), 0);
    driver::settle();

    // Import: a small Logseq folder, written by hand the way Logseq writes one.
    let logseq = root.join("logseq-in");
    std::fs::create_dir_all(logseq.join("journals")).expect("the import folder");
    std::fs::write(
        logseq.join("journals").join("2026_11_05.md"),
        "- TODO imported from logseq\n  SCHEDULED: <2026-11-09>\n  id:: 65f01234\n  - a child\n- DOING imported open\n- DONE imported done\n- SCHEDULED: <2026-11-10> imported dated\n",
    )
    .expect("an imported day");
    driver::call_journal(
        &QString::from("import_from"),
        &QString::from(logseq.to_string_lossy().as_ref()),
    );
    wait_until(|| note().starts_with("Imported"));
    let imported = lognotes_core::Store::open(root.join("lognotes.db"))
        .expect("the store")
        .day("2026-11-05")
        .expect("the imported day")
        .blocks;
    check(
        "import maps Logseq markers to open/done and a dated unmarked bullet to an open task",
        imported.len() == 5
            && imported[0].content == "imported from logseq"
            && imported[0].marker == Some(lognotes_core::Marker::Todo)
            && imported[0].scheduled_date.as_deref() == Some("2026-11-09")
            && imported[1].depth == 1
            && imported[2].content == "imported open"
            && imported[2].marker == Some(lognotes_core::Marker::Todo)
            && imported[3].content == "imported done"
            && imported[3].marker == Some(lognotes_core::Marker::Done)
            && imported[4].content == "imported dated"
            && imported[4].marker == Some(lognotes_core::Marker::Todo)
            && imported[4].scheduled_date.as_deref() == Some("2026-11-10"),
        format!("{imported:?}"),
    );
    shot("32-imported");

    // Replace all: a folder with one day clears every other block first.
    let replace_dir = root.join("logseq-replace");
    std::fs::create_dir_all(replace_dir.join("journals")).expect("the replace folder");
    std::fs::write(
        replace_dir.join("journals").join("2026_11_06.md"),
        "- replaced graph\n",
    )
    .expect("a replacement day");
    driver::call_journal(
        &QString::from("import_replace_all"),
        &QString::from(replace_dir.to_string_lossy().as_ref()),
    );
    wait_until(|| note().contains("logseq-replace") || note().starts_with("could not import"));
    let replaced = lognotes_core::Store::open(root.join("lognotes.db")).expect("the store");
    let replaced_day = replaced
        .day("2026-11-06")
        .expect("the replacement day")
        .blocks;
    let old_day = replaced.day("2026-11-05").expect("the old day").blocks;
    check(
        "replace all clears the old blocks and writes the folder's",
        replaced_day.len() == 1
            && replaced_day[0].content == "replaced graph"
            && old_day.is_empty(),
        format!("new={replaced_day:?} old={old_day:?} note={:?}", note()),
    );
    drop(replaced);
    shot("32b-replaced");

    // A restore is driven through the invokable the confirmation dialog calls. The live graph at this
    // point has the imported day; the chosen file has one named page instead.
    let restore_source = root.join("restore-source.db");
    {
        let mut source = lognotes_core::Store::open(&restore_source).expect("the restore source");
        let page = source.ensure_page("Restored Page").expect("a page");
        source
            .insert_block(page, None, "restored from backup")
            .expect("a block");
        // The close test needs a block in today's journal after the swap; give the source one.
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        let day = source.ensure_journal_page(&today).expect("a day");
        source
            .insert_block(day, None, "restored day")
            .expect("a day block");
    }
    driver::call_journal(
        &QString::from("restore_backup"),
        &QString::from(restore_source.to_string_lossy().as_ref()),
    );
    wait_until(|| note().starts_with("Restored") || note().starts_with("could not restore"));
    let restored =
        lognotes_core::Store::open(root.join("lognotes.db")).expect("the restored store");
    check(
        "restore swaps in the chosen graph",
        restored
            .page_by_name("Restored Page")
            .expect("a lookup")
            .is_some(),
        format!("note={:?}", note()),
    );
    drop(restored);
    check(
        "the previous database was saved as a pre-restore copy",
        driver::journal_property(&QString::from("backups"))
            .to_string()
            .contains("pre-restore"),
        driver::journal_property(&QString::from("backups"))
            .to_string()
            .chars()
            .take(180)
            .collect(),
    );
    shot("33-restored");

    // A failed check warns persistently, disables Restore on the failed copy, and refuses a
    // restore check before the confirmation offers a red button.
    let backups_dir = root.join("backups");
    let failed_name = format!(
        "lognotes-{}T999999.db",
        chrono::Local::now().format("%Y-%m-%d")
    );
    let failed_copy = backups_dir.join(&failed_name);
    let mut bytes = std::fs::read(root.join("lognotes.db")).expect("the live bytes");
    let start = 100.min(bytes.len().saturating_sub(64));
    for byte in &mut bytes[start..start + 64] {
        *byte ^= 0xFF;
    }
    std::fs::write(&failed_copy, bytes).expect("a damaged backup copy");
    std::fs::write(
        backups_dir.join(lognotes_qt::backup::CHECK_FAILURE_MARKER),
        format!("{failed_name}\n"),
    )
    .expect("the failure marker");
    std::fs::write(
        backups_dir.join(lognotes_qt::backup::FAILED_COPIES_FILE),
        format!("{failed_name}\n"),
    )
    .expect("the failed-copies list");
    driver::close_settings();
    driver::click_named(&QString::from("settingsButton"), 0);
    wait_until(|| {
        driver::journal_property(&QString::from("backup_warning"))
            .to_string()
            .contains(&failed_name)
    });
    driver::settle();
    check(
        "Settings shows the persistent backup check warning",
        driver::visible(&QString::from("backupWarning"))
            && driver::named_text(&QString::from("backupWarningTitle"), 0).to_string()
                == "A backup copy failed its check"
            && driver::named_text(&QString::from("backupWarningBody"), 0)
                .to_string()
                .contains(&failed_name[9..19]),
        format!(
            "title={:?} body={:?}",
            driver::named_text(&QString::from("backupWarningTitle"), 0).to_string(),
            driver::named_text(&QString::from("backupWarningBody"), 0).to_string()
        ),
    );
    check(
        "the failed copy is labelled and its Restore disabled",
        driver::named_text(&QString::from("backupFailedCheck"), 0).to_string() == "failed check"
            && !driver::named_bool(&QString::from("restoreBackup"), &QString::from("enabled")),
        format!(
            "label={:?} enabled={}",
            driver::named_text(&QString::from("backupFailedCheck"), 0).to_string(),
            driver::named_bool(&QString::from("restoreBackup"), &QString::from("enabled"))
        ),
    );
    check(
        "a marker sits beside the Settings control",
        driver::visible(&QString::from("settingsWarningMarker"))
            && driver::named_text(&QString::from("settingsWarningMarker"), 0)
                .to_string()
                .contains("Backup check failed"),
        driver::named_text(&QString::from("settingsWarningMarker"), 0).to_string(),
    );
    shot("34-check-warning");

    driver::call_journal(
        &QString::from("check_backup"),
        &QString::from(failed_copy.to_string_lossy().as_ref()),
    );
    wait_until(|| {
        driver::journal_property(&QString::from("restore_check")).to_string() == "failed"
    });
    check(
        "a corrupt copy is refused before the restore confirmation",
        driver::journal_property(&QString::from("restore_error")).to_string() == failed_name,
        format!(
            "state={:?} error={:?}",
            driver::journal_property(&QString::from("restore_check")),
            driver::journal_property(&QString::from("restore_error"))
        ),
    );
    shot("35-restore-refused");

    let _ = std::fs::remove_file(backups_dir.join(lognotes_qt::backup::CHECK_FAILURE_MARKER));
    let _ = std::fs::remove_file(backups_dir.join(lognotes_qt::backup::FAILED_COPIES_FILE));
    let _ = std::fs::remove_file(&failed_copy);
    driver::close_settings();
    driver::click_named(&QString::from("settingsButton"), 0);
    wait_until(|| {
        driver::journal_property(&QString::from("backup_warning"))
            .to_string()
            .is_empty()
    });
    driver::settle();
    check(
        "clearing the marker clears the warning",
        !driver::visible(&QString::from("backupWarning")),
        driver::journal_property(&QString::from("backup_warning")).to_string(),
    );
}

pub(super) fn run_completion_code_and_dump(
    root: &std::path::Path,
    check: &mut impl FnMut(&str, bool, String),
    shot: &impl Fn(&str),
    dump_stub: &DumpStub,
) {
    // Settings is a view over the column, not a transparent overlay: close it before typing in the
    // restored journal.
    driver::close_settings();
    driver::settle();

    // `[[` completion over the pages in the restored graph, in a fresh block so the close test's
    // first block keeps its plain text.
    driver::click_block_at(0, 0.25);
    driver::settle();
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::type_text(&QString::from("[[Rest"));
    driver::settle();
    check(
        "typing [[ offers the pages in the graph",
        driver::visible(&QString::from("linkRow")),
        format!("focus={}", driver::focus_name()),
    );
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    check(
        "completion inserts a complete link",
        blocks(&root)
            .iter()
            .any(|block| block.contains("[[Restored Page]]")),
        format!("blocks={:?}", blocks(&root)),
    );
    shot("33b-link-complete");

    // With no matching page, Enter still closes the token and saving creates the page.
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::type_text(&QString::from("[[Fresh"));
    driver::settle();
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    wait_until(|| {
        lognotes_core::Store::open(root.join("lognotes.db"))
            .ok()
            .and_then(|store| store.page_by_name("fresh").ok().flatten())
            .is_some()
    });
    check(
        "a new name commits and creates its page",
        lognotes_core::Store::open(root.join("lognotes.db"))
            .expect("the store")
            .page_by_name("fresh")
            .expect("a lookup")
            .is_some(),
        format!("blocks={:?}", blocks(&root)),
    );

    // Back to the journal for the close test.
    driver::click_named(&QString::from("journalButton"), 0);
    driver::settle();

    // Leave the caret where the close test expects it: at the end of the first block. The click goes to
    // the row's left edge, because that block now starts with a date link and a click on a link in a
    // block at rest follows it instead of putting the caret anywhere.
    driver::click_block_at(0, 0.05);
    driver::settle();
    // Ctrl+End, not End: a block can hold several lines now, and End stops at the end of the line.
    driver::press_key(key::END, modifier::CTRL);
    driver::wait_ms(200);

    check(
        "the journal is reachable again from the switcher",
        !driver::visible(&QString::from("favouriteStar")),
        format!("rows={}", driver::row_count()),
    );

    // A code block can be started without the grave key. On a Spanish layout the grave key is dead:
    // three presses yield two backticks, so the fence never opens. This is the last set of edits in the
    // run so the extra rows cannot move a later step's target.
    let seed = row_with("restored day");
    driver::click_block(seed);
    driver::wait_ms(300);
    driver::press_key(key::END, modifier::CTRL);
    driver::wait_ms(100);
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::type_text(&QString::from("/code"));
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    shot("33c-code-command");
    let command = row_with("```\n\n```");
    let fenced = driver::editor_text(command).to_string();
    check(
        "the Code block command starts a closed fence with the caret in its body",
        driver::focus_name().to_string() == "blockEditor" && fenced == "```\n\n```",
        format!("text={fenced:?}"),
    );

    driver::type_text(&QString::from("x"));
    driver::settle();
    let body = driver::editor_text(command).to_string();
    check(
        "the caret the command leaves is inside the fence body",
        body == "```\nx\n```",
        format!("text={body:?}"),
    );

    // An empty fence renders as nothing. It still has to be clickable, or the block disappears the
    // moment the caret leaves it and the code can never be written.
    driver::click_block(seed);
    driver::wait_ms(300);
    driver::press_key(key::END, modifier::CTRL);
    driver::wait_ms(100);
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::type_text(&QString::from("/code"));
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    let empty_fence = row_with("```\n\n```");
    driver::click_block(seed);
    driver::settle();
    driver::click_block(empty_fence);
    driver::settle();
    let reopened = driver::editor_text(empty_fence).to_string();
    check(
        "an empty fence can be clicked open again",
        driver::focus_name().to_string() == "blockEditor" && reopened == "```\n\n```",
        format!("focus={} text={reopened:?}", driver::focus_name()),
    );

    let dump_source = "dentist monday milk eggs ";
    driver::click_block(0);
    driver::settle();
    driver::press_key(key::END, modifier::CTRL);
    driver::wait_ms(100);
    driver::press_key(key::RETURN, modifier::NONE);
    driver::settle();
    driver::type_text(&QString::from("dentist monday milk eggs /dump"));
    driver::settle();
    driver::press_key(key::RETURN, modifier::NONE);
    wait_until(|| driver::visible(&QString::from("dumpList")));
    driver::settle();
    shot("33d-dump-sheet");
    check(
        "the sheet owns the keyboard",
        driver::focus_name().to_string() != "blockEditor",
        format!("focus={}", driver::focus_name()),
    );

    driver::press_key(key::DOWN, modifier::NONE);
    driver::press_key(0x20, modifier::NONE);
    driver::settle();
    check(
        "Space clears the focused row",
        driver::named_text(&QString::from("dumpCount"), 0).to_string() == "1 of 2 selected",
        driver::named_text(&QString::from("dumpCount"), 0).to_string(),
    );
    driver::press_key(0x20, modifier::NONE);
    driver::settle();
    check(
        "Space puts the row back",
        driver::named_text(&QString::from("dumpCount"), 0).to_string() == "2 of 2 selected",
        driver::named_text(&QString::from("dumpCount"), 0).to_string(),
    );

    match dump_stub
        .seen
        .recv_timeout(std::time::Duration::from_secs(5))
    {
        Ok(request) => {
            let head = request.split("\r\n\r\n").next().unwrap_or("");
            let lowered = head.to_lowercase();
            check(
                "the dump request went to the configured endpoint",
                head.starts_with("POST /chat/completions HTTP/1.1"),
                head.lines().next().unwrap_or("").to_string(),
            );
            check(
                "the dump request carried the configured headers",
                lowered.contains("authorization: bearer livetest")
                    && lowered.contains("x-opencode-session: livetest"),
                head.lines()
                    .filter(|line| {
                        line.to_lowercase().starts_with("authorization:")
                            || line.to_lowercase().starts_with("x-opencode-session:")
                    })
                    .collect::<Vec<_>>()
                    .join(" · "),
            );
        }
        Err(_) => check(
            "the dump request went to the configured endpoint",
            false,
            "no request reached the stub".to_string(),
        ),
    }

    let dump_state: Value =
        serde_json::from_str(&driver::journal_property(&QString::from("dump_state")).to_string())
            .unwrap_or(Value::Null);
    let dump_lines = dump_state.pointer("/sheet/lines").and_then(Value::as_array);
    check(
        "the sheet shows the proposed tree",
        dump_lines.is_some_and(|lines| {
            lines.len() == 2
                && lines[0]["text"] == "call the dentist"
                && lines[0]["marker"] == "TODO"
                && lines[0]["scheduled"] == "2026-12-01"
                && lines[1]["text"] == "book the appointment"
                && lines[1]["depth"] == 1
        }),
        dump_state.to_string(),
    );
    let dump_hit = driver::named_size(&QString::from("dumpCheckHit"), 0).to_string();
    let dump_hit_ok = dump_hit.split_once('x').is_some_and(|(w, h)| {
        w.parse::<f64>().unwrap_or(0.0) >= 24.0 && h.parse::<f64>().unwrap_or(0.0) >= 24.0
    });
    let dump_role =
        driver::accessible(&QString::from("dumpCheck"), 0, &QString::from("role")).to_string();
    let dump_checked =
        driver::accessible(&QString::from("dumpCheck"), 0, &QString::from("checked")).to_string();
    check(
        "the dump selection icon has a 24x24 target and reports its checked state",
        dump_hit_ok && dump_role == "44" && dump_checked == "true",
        format!("hit={dump_hit} role={dump_role} checked={dump_checked}"),
    );
    check(
        "the source block still has the typed text",
        blocks(&root).iter().any(|block| block == dump_source),
        format!("blocks={:?}", blocks(&root)),
    );

    driver::press_key(key::ESCAPE, modifier::NONE);
    driver::settle();
    check(
        "Escape rejects the sheet and leaves the source alone",
        !driver::visible(&QString::from("dumpList"))
            && blocks(&root).iter().any(|block| block == dump_source)
            && !blocks(&root)
                .iter()
                .any(|block| block == "call the dentist"),
        format!("blocks={:?}", blocks(&root)),
    );

    let source_row = row_with("dentist monday");
    driver::click_block(source_row);
    driver::settle();
    driver::press_key(key::END, modifier::CTRL);
    driver::wait_ms(100);
    driver::type_text(&QString::from("/dump"));
    driver::settle();
    driver::press_key(key::RETURN, modifier::NONE);
    wait_until(|| driver::visible(&QString::from("dumpList")));
    driver::settle();
    let _ = dump_stub
        .seen
        .recv_timeout(std::time::Duration::from_secs(5));
    check(
        "the sheet opens again for the accept pass",
        driver::visible(&QString::from("dumpList")),
        format!("focus={}", driver::focus_name()),
    );

    driver::press_key(key::RETURN, modifier::NONE);
    wait_until(|| {
        blocks(&root)
            .iter()
            .any(|block| block == "call the dentist")
    });
    driver::settle();
    shot("33e-dump-accepted");
    check(
        "accept wrote the tree and kept its child",
        {
            let page = rows(&root);
            let parent = page
                .iter()
                .position(|row| row.content == "call the dentist");
            let child = page
                .iter()
                .position(|row| row.content == "book the appointment");
            parent
                .zip(child)
                .is_some_and(|(parent, child)| page[child].depth == page[parent].depth + 1)
        },
        format!(
            "rows={:?}",
            rows(&root)
                .iter()
                .map(|row| (row.content.clone(), row.depth))
                .collect::<Vec<_>>()
        ),
    );
    check(
        "the marker and scheduled date survived the write",
        rows(&root)
            .iter()
            .find(|row| row.content == "call the dentist")
            .is_some_and(|row| {
                row.marker == Some(Marker::Todo)
                    && row.scheduled_date.as_deref() == Some("2026-12-01")
            }),
        format!("markers={:?}", markers(&root)),
    );

    let inserted_before_undo = blocks(&root)
        .iter()
        .any(|block| block == "call the dentist");
    driver::press_key(key::Z, modifier::CTRL);
    wait_until(|| blocks(&root).iter().any(|block| block == dump_source));
    driver::settle();
    shot("33f-dump-undone");
    check(
        "Ctrl+Z put the source block back byte for byte",
        inserted_before_undo
            && blocks(&root).iter().any(|block| block == dump_source)
            && !blocks(&root)
                .iter()
                .any(|block| block == "call the dentist"),
        format!("blocks={:?}", blocks(&root)),
    );

    // ---- a board: document, block map, export, import, and the theme -------------------------
}

pub(super) fn ai_state() -> Value {
    serde_json::from_str(&driver::journal_property(&QString::from("ai_state")).to_string())
        .unwrap_or(Value::Null)
}

pub(super) fn ai_feature(id: &str) -> Value {
    ai_state()
        .get("features")
        .and_then(Value::as_array)
        .and_then(|features| {
            features
                .iter()
                .find(|feature| feature.get("id").and_then(Value::as_str) == Some(id))
        })
        .cloned()
        .unwrap_or(Value::Null)
}

pub(super) fn ai_setting(feature_id: &str, key: &str) -> Value {
    ai_feature(feature_id)
        .get("settings")
        .and_then(Value::as_array)
        .and_then(|settings| {
            settings
                .iter()
                .find(|setting| setting.get("key").and_then(Value::as_str) == Some(key))
        })
        .map(|setting| setting.get("value").cloned().unwrap_or(Value::Null))
        .unwrap_or(Value::Null)
}

pub(super) struct AiProbeStub {
    pub(super) port: u16,
    pub(super) seen: std::sync::mpsc::Receiver<String>,
}

pub(super) fn start_ai_probe_stub() -> AiProbeStub {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind the AI stub");
    let port = listener.local_addr().expect("the AI stub address").port();
    let (tx, seen) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for attempt in 0..2 {
            let (mut stream, _) = listener.accept().expect("the AI request");
            stream
                .set_read_timeout(Some(std::time::Duration::from_secs(10)))
                .expect("a read timeout");
            let request = read_http_request(&mut stream);
            if attempt == 0 {
                let body = json!({
                    "choices": [{"message": {"content": "{\"ok\":true}"}}]
                })
                .to_string();
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .expect("the AI reply");
            } else {
                let body = json!({"error": {"message": "bad key"}}).to_string();
                write!(
                    stream,
                    "HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .expect("the AI refusal");
            }
            stream.flush().expect("flush");
            let _ = tx.send(request);
        }
    });
    AiProbeStub { port, seen }
}

pub(super) fn write_ai_config(root: &std::path::Path, port: u16, model: &str, session: bool) {
    let mut config = json!({
        "base_url": format!("http://127.0.0.1:{port}"),
        "model": model,
        "headers": {"Authorization": "Bearer livetest-secret"},
    });
    if session {
        config["session"] = json!({"header": "x-ai-session", "id": "shared"});
    }
    std::fs::write(root.join("lognotes-ai.json"), config.to_string())
        .expect("write the AI settings");
}
